//! Rasterized letters on the graphics card. They are kept in pages, and a full page never makes
//! the others go through the graphics card again.
//!
//! A letter that grows or shrinks needs another picture for nearly every frame. A game in a
//! window doesn't wait for all of those: letters that change their size are drawn from a few
//! larger pictures, and get their own once they keep a size. A single picture, such as a
//! screenshot, always has the exact ones.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use crate::ttf::{self, Bitmap, Glyph};
use crate::{Shelf, bind_texture, blank_texture, bordered, write_part};

/// Width and height of a page, in pixels.
const SIDE: u32 = 1024;
/// The longest side of a letter's picture. The rest is for its edges.
const ROOM: u32 = SIDE - 4;
/// With this many pages, one that is still in use may be cleared for new letters.
const MOST_PAGES: usize = 16;
/// A page that nothing used for this many frames makes room for new letters.
const IDLE: u64 = 60;

/// The sizes that letters are drawn from while they change, in pixels for each em. None is
/// shrunk to less than two thirds, so that it stays smooth.
const STEPS: [u32; 14] = [8, 12, 16, 24, 32, 48, 64, 96, 128, 192, 256, 341, 426, 512];
/// A letter gets this many pictures of its own in [`SOON`] frames. If it needs more, its size is
/// changing.
const SIZES: usize = 4;
const SOON: u64 = 30;
/// How much is rasterized in one frame, as [`cost`] counts it. That takes about a millisecond.
const PER_FRAME: u32 = 200_000;
/// What a letter is drawn from first when there is no time left for more.
const SMALL: u32 = 24;

/// About how long a letter takes to rasterize.
fn cost(px: u32) -> u32 {
    px * px / 2 + 2_000
}

/// One picture of a letter.
#[derive(Clone, Copy)]
struct Cut {
    /// Pixels for each em.
    px: u32,
    /// Stretched to other sizes, so it has a clear edge and is drawn smoothly.
    soft: bool,
    page: usize,
    at: [u32; 2],
    size: [u32; 2],
    /// Its left and bottom ends from where the letter stands, in its pixels.
    from: [i32; 2],
}

#[derive(Default)]
struct Letter {
    cuts: Vec<Cut>,
    /// When it last got pictures of its own size.
    own: [u64; SIZES],
}

struct Page {
    texture: wgpu::Texture,
    /// The page with sharp pixels, and with smooth ones.
    groups: [wgpu::BindGroup; 2],
    shelf: Shelf,
    /// The last frame that used it.
    drawn: u64,
}

/// Where a letter's picture is.
#[derive(Clone, Copy)]
pub(crate) struct Spot {
    pub page: usize,
    pub smooth: bool,
    pub uv: [f32; 4],
    /// Where to draw it, as parts of the box of the letter in its exact size: left, top, width
    /// and height. `None` is the box itself.
    fit: Option<[f32; 4]>,
}

impl Spot {
    /// The box to draw, for a letter whose exact picture would be at `pos` and as large as `size`.
    pub fn fit(&self, pos: [f32; 2], size: [f32; 2]) -> ([f32; 2], [f32; 2]) {
        let Some([x, y, w, h]) = self.fit else {
            return (pos, size);
        };
        let corner = [pos[0] + x * size[0], pos[1] + y * size[1]];
        (corner, [w * size[0], h * size[1]])
    }
}

/// What makes textures.
#[derive(Clone, Copy)]
pub(crate) struct Maker<'a> {
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub layout: &'a wgpu::BindGroupLayout,
    /// One that keeps pixels sharp, and a smooth one.
    pub samplers: [&'a wgpu::Sampler; 2],
}

#[derive(Default)]
pub(crate) struct Letters {
    pages: Vec<Page>,
    all: HashMap<(Arc<Path>, char), Letter>,
    frame: u64,
    /// What is left of [`PER_FRAME`].
    left: u32,
}

impl Letters {
    /// Where each of a frame's letters is. With `hurry`, some may come from a picture of another
    /// size.
    pub fn places(&mut self, make: Maker, glyphs: &[Glyph], hurry: bool) -> Vec<Option<Spot>> {
        self.frame += 1;
        self.left = PER_FRAME;
        // What has a picture first, so that its page isn't cleared for the others.
        let had: Vec<_> = glyphs.iter().map(|g| self.exact(g)).collect();
        let new = |(g, had): (&Glyph, Option<Spot>)| had.or_else(|| self.new_place(make, g, hurry));
        glyphs.iter().zip(had).map(new).collect()
    }

    pub fn group(&self, page: usize, smooth: bool) -> &wgpu::BindGroup {
        &self.pages[page].groups[usize::from(smooth)]
    }

    fn exact(&mut self, g: &Glyph) -> Option<Spot> {
        let letter = self.all.get(&(g.font.clone(), g.ch))?;
        let cut = *letter.cuts.iter().find(|c| c.px == g.px && !c.soft)?;
        Some(self.show(cut, None))
    }

    fn new_place(&mut self, make: Maker, g: &Glyph, hurry: bool) -> Option<Spot> {
        let font = ttf::load(&g.font).ok()?;
        let m = font.metrics(g.ch, g.px as f32);
        let fits = m.width.max(m.height) as u32 <= ROOM;
        if m.width == 0 || m.height == 0 {
            return None;
        }
        let now = self.frame;
        let letter = self.all.entry((g.font.clone(), g.ch)).or_default();
        let oldest = letter.own.iter_mut().min().expect("has some");
        // Its size keeps changing, or there is too much to do in this frame.
        let wait = hurry && (*oldest + SOON > now && *oldest > 0 || cost(g.px) > self.left);
        if fits && !wait {
            *oldest = now;
            let cut = self.rasterize(make, &font, g, g.px, false)?;
            return Some(self.show(cut, None));
        }
        let mut step = STEPS.into_iter().find(|s| *s >= g.px).unwrap_or(g.px);
        // Some characters are much wider than others.
        let long = |px: u32| {
            let m = font.metrics(g.ch, px as f32);
            m.width.max(m.height) as u32
        };
        while long(step) > ROOM {
            step = step * 3 / 4;
        }
        let cuts = &letter.cuts;
        let has = cuts.iter().find(|c| c.px == step && c.soft).copied();
        let cut = match has {
            Some(cut) => cut,
            None if !hurry || cost(step) <= self.left => {
                self.rasterize(make, &font, g, step, true)?
            }
            // The closest there is, for now.
            None => match cuts.iter().min_by_key(|c| c.px.abs_diff(g.px)) {
                Some(cut) => *cut,
                None => self.rasterize(make, &font, g, step.min(SMALL), true)?,
            },
        };
        // From the pixels of its picture to those of the exact one.
        let r = g.px as f32 / cut.px as f32;
        let [w, h] = [m.width as f32, m.height as f32];
        let top = (cut.from[1] + cut.size[1] as i32) as f32 * r;
        let fit = [
            (cut.from[0] as f32 * r - m.xmin as f32) / w,
            (m.ymin as f32 + h - top) / h,
            cut.size[0] as f32 * r / w,
            cut.size[1] as f32 * r / h,
        ];
        Some(self.show(cut, Some(fit)))
    }

    fn show(&mut self, cut: Cut, fit: Option<[f32; 4]>) -> Spot {
        self.pages[cut.page].drawn = self.frame;
        let end = [0, 1].map(|i| cut.at[i] + cut.size[i]);
        Spot {
            page: cut.page,
            smooth: fit.is_some(),
            uv: [cut.at[0], cut.at[1], end[0], end[1]].map(|v| v as f32 / SIDE as f32),
            fit,
        }
    }

    fn rasterize(
        &mut self,
        make: Maker,
        font: &fontdue::Font,
        g: &Glyph,
        px: u32,
        soft: bool,
    ) -> Option<Cut> {
        self.left = self.left.saturating_sub(cost(px));
        let mut map = ttf::rasterize(font, g.ch, px)?;
        if soft {
            map = clear_edge(&map);
        }
        let Bitmap { w, h, rgba, from } = map;
        let (page, at) = self.room(make, [w + 2, h + 2])?;
        let size = [w + 2, h + 2];
        write_part(
            make.queue,
            &self.pages[page].texture,
            at,
            size,
            &bordered(w, h, &rgba),
        );
        let cut = Cut {
            px,
            soft,
            page,
            at: [at[0] + 1, at[1] + 1],
            size: [w, h],
            from,
        };
        let letter = self.all.entry((g.font.clone(), g.ch)).or_default();
        letter.cuts.push(cut);
        Some(cut)
    }

    /// Room for a picture: its page and its place there.
    fn room(&mut self, make: Maker, size: [u32; 2]) -> Option<(usize, [u32; 2])> {
        for (i, p) in self.pages.iter_mut().enumerate() {
            if let Some(at) = p.shelf.add(size) {
                p.drawn = self.frame;
                return Some((i, at));
            }
        }
        // What this frame draws has to stay.
        let idle = |p: &Page, most: usize| match most < MOST_PAGES {
            true => p.drawn + IDLE < self.frame,
            false => p.drawn < self.frame,
        };
        let most = self.pages.len();
        let old = (0..most).min_by_key(|i| self.pages[*i].drawn);
        let page = match old.filter(|i| idle(&self.pages[*i], most)) {
            Some(i) => {
                for letter in self.all.values_mut() {
                    letter.cuts.retain(|c| c.page != i);
                }
                self.all.retain(|_, l| !l.cuts.is_empty());
                self.pages[i].shelf = Shelf::new([0, 0], SIDE);
                i
            }
            None => {
                let texture = blank_texture(make.device, [SIDE; 2]);
                let groups = make
                    .samplers
                    .map(|s| bind_texture(make.device, make.layout, s, &texture));
                self.pages.push(Page {
                    texture,
                    groups,
                    shelf: Shelf::new([0, 0], SIDE),
                    drawn: 0,
                });
                most
            }
        };
        self.pages[page].drawn = self.frame;
        Some((page, self.pages[page].shelf.add(size)?))
    }
}

/// The picture with a clear pixel all around, so that it ends softly when it's stretched.
fn clear_edge(map: &Bitmap) -> Bitmap {
    let (w, h) = (map.w + 2, map.h + 2);
    let mut rgba = [255, 255, 255, 0].repeat((w * h) as usize);
    let row = (map.w * 4) as usize;
    for (y, line) in map.rgba.chunks_exact(row).enumerate() {
        let at = ((y + 1) * w as usize + 1) * 4;
        rgba[at..at + row].copy_from_slice(line);
    }
    Bitmap {
        w,
        h,
        rgba,
        from: map.from.map(|v| v - 1),
    }
}
