//! TrueType and OpenType text. A `Text` with `font=fonts/title.ttf` lays
//! its line out with that font; each glyph is rasterized once and kept on
//! the graphics card. A character the font lacks falls back to the
//! built-in pixel font, so text never comes out with gaps.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, OnceLock, RwLock};

use crate::font::Block;
use crate::{Sprite, TextureId, font};

/// The em size in world units is `size` times this, so `size=1` gives
/// text about the height of the pixel font's.
pub const EM_PER_SIZE: f32 = 8.0;
/// Glyphs are rasterized at this many pixels per world unit, times the camera's zoom.
// shortcut: assumes about 2 screen pixels per world unit (a 320x180 view in a 640x360 window); rasterize per output size if text looks soft or blocky.
pub const PX_PER_UNIT: f32 = 2.0;

/// The largest em, in pixels, a glyph is rasterized at; bigger text is stretched.
const MAX_PX: f32 = 512.0;

/// Glyph ids start here, below the font sheet and image ids.
pub(crate) const GLYPH_BASE: usize = 1 << 29;

/// One rasterized glyph: a font file, a character and a pixel size.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Glyph {
    /// The font file.
    pub font: Arc<Path>,
    /// The character.
    pub ch: char,
    /// Size in pixels per em.
    pub px: u32,
}

type Font = Arc<fontdue::Font>;

/// A font that is being read, or what came out. Whoever needs it meanwhile waits for it.
type Coming = Arc<OnceLock<Result<Font, String>>>;

// shortcut: fonts are read once per run and not reloaded when the file changes; restart to see an edited font.
static FONTS: LazyLock<RwLock<HashMap<PathBuf, Coming>>> = LazyLock::new(Default::default);

/// Reads and parses a font file, once per path.
pub fn load(path: &Path) -> Result<Font, String> {
    let known = FONTS.read().unwrap().get(path).cloned();
    let coming = known.unwrap_or_else(|| {
        let mut fonts = FONTS.write().unwrap();
        fonts.entry(path.to_path_buf()).or_default().clone()
    });
    let read = || {
        let bytes = noir_core::files::read(path).map_err(|e| format!("cannot read it: {e}"))?;
        fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default())
            .map(Arc::new)
            .map_err(|e| format!("not a TrueType or OpenType font we can read ({e})"))
    };
    coming.get_or_init(read).clone()
}

/// A rasterized glyph.
pub(crate) struct Bitmap {
    pub w: u32,
    pub h: u32,
    /// White, with the font's coverage as alpha.
    pub rgba: Vec<u8>,
    /// Its left and bottom ends from where the glyph stands.
    pub from: [i32; 2],
}

/// `None` for a glyph without pixels.
pub(crate) fn rasterize(font: &fontdue::Font, ch: char, px: u32) -> Option<Bitmap> {
    let (m, cover) = font.rasterize(ch, px as f32);
    (m.width > 0 && m.height > 0).then(|| Bitmap {
        w: m.width as u32,
        h: m.height as u32,
        rgba: cover.iter().flat_map(|a| [255, 255, 255, *a]).collect(),
        from: [m.xmin, m.ymin],
    })
}

/// How wide and high [`text_sprites`] draws `text`, in world units.
pub fn measure(
    font_path: &Path,
    text: &str,
    block: &Block,
    size: f32,
    zoom: f32,
) -> Option<[f32; 2]> {
    let font = load(font_path).ok()?;
    let s = Setting::new(&font, size, zoom);
    let rows = block.rows(text, |c| s.advance(&font, c) * s.unit);
    let below = (rows.len() - 1) as f32 * s.line;
    let high = (s.ascent - s.descent + below) * s.unit;
    Some([block.wide(&rows), high])
}

/// What all letters of a line share.
struct Setting {
    /// The raster size.
    px: u32,
    /// World units for each raster pixel.
    unit: f32,
    ascent: f32,
    descent: f32,
    /// From one line to the next.
    line: f32,
    /// The size of the pixel font's letters, which stand in for missing ones.
    fallback: f32,
}

impl Setting {
    fn new(font: &fontdue::Font, size: f32, zoom: f32) -> Setting {
        let em = size * EM_PER_SIZE;
        let px = (em * zoom * PX_PER_UNIT).round().clamp(4.0, MAX_PX) as u32;
        let line = font.horizontal_line_metrics(px as f32);
        let (ascent, descent, line) = line.map_or(
            (px as f32 * 0.8, -(px as f32) * 0.2, px as f32 * 1.2),
            |l| (l.ascent, l.descent, l.new_line_size),
        );
        Setting {
            px,
            unit: em / px as f32,
            ascent,
            descent,
            line,
            // Cap height 0.7 em.
            fallback: 0.7 * px as f32 / font::GLYPH_H as f32,
        }
    }

    fn advance(&self, font: &fontdue::Font, c: char) -> f32 {
        if font.lookup_glyph_index(c) == 0 {
            self.fallback * font::ADVANCE as f32
        } else {
            font.metrics(c, self.px as f32).advance_width
        }
    }
}

/// Sprites for `text` in `font`, centered on `center`, `size` as in
/// `Text`, for a camera zoomed in `zoom` times. Each glyph is pushed to `glyphs`; a sprite's texture is
/// `GLYPH_BASE` plus its index there. `None` if the font can't be read.
#[allow(clippy::too_many_arguments)]
pub fn text_sprites(
    font_path: &Path,
    text: &str,
    block: &Block,
    center: [f32; 2],
    size: f32,
    zoom: f32,
    color: [f32; 4],
    glyphs: &mut Vec<Glyph>,
) -> Option<Vec<Sprite>> {
    let font = load(font_path).ok()?;
    let setting = Setting::new(&font, size, zoom);
    let Setting {
        px,
        unit,
        ascent,
        descent,
        line,
        fallback,
    } = setting;
    let advance = |c: char| setting.advance(&font, c);
    let rows = block.rows(text, |c| advance(c) * unit);
    let most = block.wide(&rows);
    let middles = font::middles(rows.len(), center[1], line * unit);
    let mut out = Vec::new();
    let path: Arc<Path> = font_path.into();
    for (row, y) in rows.iter().zip(middles) {
        let left = block.left(center[0], most, row.wide);
        // The line box, ascent above the baseline and descent below, centers on the middle.
        let baseline = y - (ascent - descent) * unit / 2.0 + ascent * unit;
        let mut pen = 0.0;
        for c in row.text.chars().take(row.letters) {
            if font.lookup_glyph_index(c) == 0 {
                if c != ' ' {
                    let s = fallback * unit;
                    let w = (font::measure(&c.to_string()).0) as f32 * s;
                    let h = font::GLYPH_H as f32 * s;
                    out.extend(font::text_sprites(
                        &c.to_string(),
                        [left + pen * unit + w / 2.0, baseline - h / 2.0],
                        s,
                        color,
                    ));
                }
                pen += advance(c);
                continue;
            }
            let m = font.metrics(c, px as f32);
            if m.width > 0 && m.height > 0 {
                let same = |k: &Glyph| k.ch == c && k.px == px && k.font == path;
                let i = glyphs.iter().position(same).unwrap_or_else(|| {
                    glyphs.push(Glyph {
                        font: path.clone(),
                        ch: c,
                        px,
                    });
                    glyphs.len() - 1
                });
                let x = left + (pen + m.xmin as f32) * unit;
                let y = baseline - (m.ymin as f32 + m.height as f32) * unit;
                out.push(Sprite {
                    texture: Some(TextureId(GLYPH_BASE + i)),
                    ..Sprite::rect(
                        [x, y],
                        [m.width as f32 * unit, m.height as f32 * unit],
                        color,
                    )
                });
            }
            pen += m.advance_width;
        }
    }
    Some(out)
}
