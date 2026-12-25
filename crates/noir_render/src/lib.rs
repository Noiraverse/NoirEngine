//! 2D sprite renderer for NoirEngine, built on wgpu with WGSL shaders.
//!
//! Rendering only reads world state. The simulation never depends on this
//! crate, so drawing (or not drawing) can't change a run's state hashes.
//!
//! A frame is plain data: a clear color, a camera and a list of sprites.
//! [`Renderer`] draws one into any texture view; [`Offscreen`] draws into its
//! own texture and reads the pixels back, with no window.

#![deny(missing_docs)]
// What is shared with other threads on the desktop stays on the only one there is in a browser.
#![cfg_attr(target_arch = "wasm32", allow(clippy::arc_with_non_send_sync))]

use std::collections::HashMap;
use std::fmt;
use std::hash::BuildHasherDefault;
use std::path::{Path, PathBuf};

use ahead::{Budget, Queue, Slot, Workers};
use bytemuck::{Pod, Zeroable};
use noir_core::World;
use noir_core::components::{Sprite as SpriteComponent, Text as TextComponent};
use noir_core::sample::{BOUNDS, Position};
use noir_core::space::Transform;

mod ahead;
pub mod font;
mod gltf_check;
mod gltf_mesh;
mod letters;
mod mesh;
mod morph;
mod post;
mod quads;
mod shadow2d;
mod sky;
mod strokes;
pub mod ttf;
mod unpack;
pub use mesh::{Frame3d, GpuLight, Instances, MAX_LIGHTS, MeshInstance, MeshSource, MeshUse, Pose};
pub use post::Post;
use quads::Shown;
pub use quads::{Look, Quad, Quads};
pub use sky::Sky;
pub use wgpu;

/// What a glTF model holds once loaded, without a GPU.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelSummary {
    /// Corner of the bounding box with the smallest coordinates.
    pub min: [f32; 3],
    /// Corner with the largest.
    pub max: [f32; 3],
    /// Triangles drawn.
    pub triangles: usize,
    /// Mean linear RGB of the vertices: base colors times textures.
    pub color: [f32; 3],
    /// Whether it has a skeleton that animations move.
    pub skinned: bool,
    /// Its animations by name, and how many seconds each takes.
    pub clips: Vec<(String, f32)>,
    /// The pictures it is drawn without, because they can't be read, and why.
    pub unread: Vec<String>,
}

/// Loads a glTF model the way `Mesh file=` does and sums it up. The error
/// says why the file can't be drawn.
pub fn model_summary(path: &Path) -> Result<ModelSummary, String> {
    let model = gltf_mesh::load(path)?;
    let (vertices, indices, skin) = (&model.vertices, &model.indices, &model.skin);
    // Each vertex's texel, so the mean color includes the textures.
    let mut texels = vec![[1.0; 3]; vertices.len()];
    for p in &model.parts {
        if let Some(img) = p.look.maps[gltf_mesh::BASE_MAP].and_then(|i| model.images[i].as_ref()) {
            for k in p.vertices.clone() {
                texels[k as usize] = gltf_mesh::texel(img, vertices[k as usize].uv);
            }
        }
    }
    // A skinned model is measured in its rest pose, as it is drawn.
    let mut palette = Vec::new();
    if let Some((s, _)) = &skin {
        s.rest_pose(&mut palette);
    }
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    let mut color = [0.0; 3];
    for (k, v) in vertices.iter().enumerate() {
        let pos = match skin {
            Some((_, sv)) if !palette.is_empty() => {
                let sv = sv[k];
                let p = glam::Vec4::from((glam::Vec3::from(v.pos), 1.0));
                let m = (0..4).fold(glam::Mat4::ZERO, |m, j| {
                    let joint = palette
                        .get(sv.joints[j] as usize)
                        .copied()
                        .unwrap_or_default();
                    m + glam::Mat4::from_cols_array_2d(&joint) * sv.weights[j]
                });
                (m * p).truncate().to_array()
            }
            _ => v.pos,
        };
        for i in 0..3 {
            min[i] = min[i].min(pos[i]);
            max[i] = max[i].max(pos[i]);
            color[i] += v.color[i] * texels[k][i] / vertices.len() as f32;
        }
    }
    Ok(ModelSummary {
        min,
        max,
        triangles: indices.len() / 3,
        color,
        skinned: skin.is_some(),
        clips: skin.as_ref().map_or(Vec::new(), |(s, _)| s.clips()),
        unread: model.unread,
    })
}

/// Color format of offscreen renders and screenshots.
pub const OFFSCREEN_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// Handle to a texture made by [`Renderer::create_texture`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextureId(usize);

/// One textured quad. `pos` is its top-left corner in world units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sprite {
    /// Top-left corner, in world units.
    pub pos: [f32; 2],
    /// Width and height, in world units.
    pub size: [f32; 2],
    /// Multiplies the texture color, linear RGBA.
    pub color: [f32; 4],
    /// Texture rectangle as `[u_min, v_min, u_max, v_max]`.
    pub uv: [f32; 4],
    /// `None` draws with a plain white texture, so the sprite is a solid color.
    pub texture: Option<TextureId>,
    /// Radians about the sprite's center, turning +x toward +y.
    pub angle: f32,
    /// Shaded by the frame's 2D lights, if it has any.
    pub lit: bool,
}

impl Sprite {
    /// A solid-color rectangle.
    pub fn rect(pos: [f32; 2], size: [f32; 2], color: [f32; 4]) -> Self {
        Sprite {
            pos,
            size,
            color,
            uv: [0.0, 0.0, 1.0, 1.0],
            texture: None,
            angle: 0.0,
            lit: false,
        }
    }
}

/// Orthographic 2D camera. World y grows downward, like screen pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera2d {
    /// World point at the middle of the view.
    pub center: [f32; 2],
    /// Width and height of the view, in world units.
    pub view_size: [f32; 2],
}

impl Camera2d {
    /// `[scale.x, scale.y, offset.x, offset.y]`, mapping world to clip space.
    fn to_clip(self) -> [f32; 4] {
        let sx = 2.0 / self.view_size[0];
        let sy = -2.0 / self.view_size[1];
        [sx, sy, -self.center[0] * sx, -self.center[1] * sy]
    }
}

/// Everything needed to draw one frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    /// Background, linear RGBA.
    pub clear: [f32; 4],
    /// What part of the world is visible.
    pub camera: Camera2d,
    /// Drawn in order; later sprites cover earlier ones.
    pub sprites: Vec<Sprite>,
    /// The scene's own sprites, drawn between two of `sprites`.
    pub quads: Quads,
    /// PNG files the sprites use; [`image_texture`] makes their ids.
    pub images: Vec<PathBuf>,
    /// TrueType glyphs the sprites use; see [`ttf::text_sprites`].
    pub glyphs: Vec<ttf::Glyph>,
    /// 3D meshes drawn before (under) the sprites.
    pub scene3d: Option<Frame3d>,
    /// 2D point lights; `None` draws every sprite fully lit.
    pub lights2d: Option<Lights2d>,
}

/// Most 2D lights a frame uses; the nearest to the view's center win.
pub const MAX_LIGHTS_2D: usize = 16;

/// The 2D lights of a frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Lights2d {
    /// Share of a lit sprite's color kept away from every light.
    pub ambient: f32,
    /// Position, radius and linear color times intensity, at most [`MAX_LIGHTS_2D`].
    pub lights: Vec<([f32; 2], f32, [f32; 3])>,
    /// What stops each light, `shadow2d::STEPS` directions for each. Empty when nothing casts a
    /// shadow.
    pub shadows: Vec<[f32; 4]>,
}

/// The sprite pass's uniforms.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals2d {
    clip: [f32; 4],
    /// x: ambient, y: light count, z: 1 when lighting is on.
    ambient: [f32; 4],
    /// Per light: x, y, radius, 1 with shadows, then linear color.
    lights: [[f32; 8]; MAX_LIGHTS_2D],
}

/// Image ids start here so they never clash with [`Renderer::create_texture`].
// 1 << 30, not higher: usize is 32 bits on the web.
pub(crate) const IMAGE_BASE: usize = 1 << 30;

/// The id a sprite uses to draw `frame.images[i]`.
pub fn image_texture(i: usize) -> TextureId {
    TextureId(IMAGE_BASE + i)
}

/// Size of one sample box, in world units.
pub const BOX_SIZE: f32 = 8.0;

/// Builds the frame for the built-in bouncing-boxes sample: one colored
/// square per entity with a [`Position`], colored by entity index.
pub fn sample_frame(world: &World) -> Frame {
    const PALETTE: [[f32; 4]; 8] = [
        [0.90, 0.30, 0.30, 1.0],
        [0.95, 0.65, 0.20, 1.0],
        [0.95, 0.90, 0.30, 1.0],
        [0.40, 0.85, 0.40, 1.0],
        [0.30, 0.80, 0.85, 1.0],
        [0.35, 0.50, 0.95, 1.0],
        [0.65, 0.40, 0.90, 1.0],
        [0.90, 0.45, 0.75, 1.0],
    ];
    let half = BOX_SIZE / 2.0;
    let sprites = world
        .query::<Position>()
        .into_iter()
        .map(|(e, p)| {
            Sprite::rect(
                [p.x - half, p.y - half],
                [BOX_SIZE, BOX_SIZE],
                PALETTE[e.index() as usize % PALETTE.len()],
            )
        })
        .collect();
    Frame {
        clear: [0.02, 0.02, 0.04, 1.0],
        camera: Camera2d {
            center: [BOUNDS.0 / 2.0, BOUNDS.1 / 2.0],
            view_size: [BOUNDS.0, BOUNDS.1],
        },
        sprites,
        quads: Quads::default(),
        images: Vec::new(),
        glyphs: Vec::new(),
        scene3d: None,
        lights2d: None,
    }
}

/// sRGB 0..255 to the linear 0..1 the renderer blends in.
pub fn linear(c: [u8; 4]) -> [f32; 4] {
    // A table, because powf per channel was a third of building a 100,000-mesh frame.
    static TABLE: std::sync::OnceLock<[f32; 256]> = std::sync::OnceLock::new();
    let t = TABLE.get_or_init(|| {
        std::array::from_fn(|i| {
            let v = i as f32 / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        })
    });
    [
        t[c[0] as usize],
        t[c[1] as usize],
        t[c[2] as usize],
        f32::from(c[3]) / 255.0,
    ]
}

/// Builds the frame for a scene: every entity with a [`Position`] and a
/// [`Sprite`], in entity order, centered on its position.
pub fn scene_frame(world: &World, view: [f32; 2], clear: [u8; 4]) -> Frame {
    scene_frame_in(world, view, clear, Path::new("."))
}

/// `view` widened or made taller until its width over height is `aspect`,
/// so it fills a screen of that shape without stretching or cutting.
pub fn fit(view: [f32; 2], aspect: f32) -> [f32; 2] {
    if !(aspect.is_finite() && aspect > 0.0) || view[1] <= 0.0 {
        return view;
    }
    if aspect > view[0] / view[1] {
        [view[1] * aspect, view[1]]
    } else {
        [view[0], view[0] / aspect]
    }
}

/// Draws touch controls over a frame meant for a screen `size` pixels big.
/// The ones a finger holds are brighter.
pub fn draw_touch_controls(
    frame: &mut Frame,
    controls: &[noir_core::touch::Control],
    touches: &noir_core::touch::Touches,
    size: [f32; 2],
) {
    use noir_core::touch::Press;
    let Camera2d { center, view_size } = frame.camera;
    let unit = view_size[0] / size[0].max(1.0);
    let place = |p: [f32; 2]| {
        [0, 1].map(|i| center[i] - view_size[i] / 2.0 + p[i] * view_size[i] / size[i].max(1.0))
    };
    let tint = |held: bool| [1.0, 1.0, 1.0, if held { 0.5 } else { 0.18 }];
    for c in controls {
        let [x, y] = place(c.center);
        let r = c.r * unit;
        let mut square = |x: f32, y: f32, r: f32, held| {
            let s = Sprite::rect([x - r, y - r], [2.0 * r; 2], tint(held));
            frame.sprites.push(s);
        };
        match &c.press {
            Press::Pad(ways) => {
                // A cross: one square for each way it goes, a third of the pad wide.
                let r = r / 3.0;
                for (action, [dx, dy]) in
                    ways.iter()
                        .zip([[-1.0, 0.0], [1.0, 0.0], [0.0, -1.0], [0.0, 1.0]])
                {
                    if !action.is_empty() {
                        square(
                            x + dx * r * 2.0,
                            y + dy * r * 2.0,
                            r * 0.94,
                            touches.holds(action),
                        );
                    }
                }
                square(x, y, r * 0.4, false);
            }
            Press::Button(action, label) => {
                square(x, y, r, touches.holds(action));
                let label = label.replace('_', " ");
                let wide = font::measure(&label).0.max(12) as f32;
                let text = font::text_sprites(&label, [x, y], r * 1.6 / wide, [1.0, 1.0, 1.0, 0.8]);
                frame.sprites.extend(text);
            }
        }
    }
}

/// Draws a line of `text` on a dark band across the middle of the view, over
/// everything else.
pub fn draw_notice(frame: &mut Frame, text: &str) {
    let Camera2d { center, view_size } = frame.camera;
    let scale = view_size[0] * 0.6 / font::measure(text).0.max(1) as f32;
    let tall = scale * 16.0;
    let corner = [center[0] - view_size[0] / 2.0, center[1] - tall / 2.0];
    let band = Sprite::rect(corner, [view_size[0], tall], [0.0, 0.0, 0.0, 0.75]);
    frame.sprites.push(band);
    let letters = font::text_sprites(text, center, scale, [1.0; 4]);
    frame.sprites.extend(letters);
}

/// The world point under pixel `at` of a screen `size` pixels big, for a
/// scene with this `view`: the inverse of how [`scene_frame_fit`] draws,
/// with the widened or taller view, the camera and its zoom.
pub fn screen_to_world(world: &World, view: [f32; 2], size: [f32; 2], at: [f32; 2]) -> [f32; 2] {
    let view = world
        .resource::<noir_core::scene::ViewSize>()
        .map_or(view, |v| v.0);
    let size = size.map(|s| s.max(1.0));
    let c = camera2d(world, view, size[0] / size[1]);
    [0, 1].map(|i| c.center[i] + (at[i] / size[i] - 0.5) * c.view_size[i])
}

/// The action that says where the mouse is, at pixel `at` of a screen `size` pixels big.
pub fn pointer_action(world: &World, view: [f32; 2], size: [f32; 2], at: [f32; 2]) -> String {
    let [x, y] = screen_to_world(world, view, size, at);
    format!("pointer:{x:.2},{y:.2}{}", on_screen(world, view, size, at))
}

/// The end of a `pointer:` action, which says where on the screen the mouse is. It's empty unless
/// something with an `Anchor` can be under the mouse.
pub fn on_screen(world: &World, view: [f32; 2], size: [f32; 2], at: [f32; 2]) -> String {
    let anchors = world.view::<noir_core::components::Anchor>();
    let widgets = noir_core::ui::widgets(world).into_iter();
    let pointers = world.entities_with::<noir_core::aim::Pointer>();
    if !widgets.chain(pointers).any(|e| anchors.get(e).is_some()) {
        return String::new();
    }
    let view = world
        .resource::<noir_core::scene::ViewSize>()
        .map_or(view, |v| v.0);
    let size = size.map(|s| s.max(1.0));
    let [w, h] = fit(view, size[0] / size[1]);
    let [x, y] = [at[0] / size[0] * w, at[1] / size[1] * h];
    format!("@{x:.2},{y:.2},{w:.2},{h:.2}")
}

/// The inverse of [`screen_to_world`].
pub fn world_to_screen(world: &World, view: [f32; 2], size: [f32; 2], at: [f32; 2]) -> [f32; 2] {
    let view = world
        .resource::<noir_core::scene::ViewSize>()
        .map_or(view, |v| v.0);
    let size = size.map(|s| s.max(1.0));
    let c = camera2d(world, view, size[0] / size[1]);
    [0, 1].map(|i| ((at[i] - c.center[i]) / c.view_size[i] + 0.5) * size[i])
}

/// [`scene_frame`] for a scene in `dir`, which `Image` files are relative to.
pub fn scene_frame_in(world: &World, view: [f32; 2], clear: [u8; 4], dir: &Path) -> Frame {
    scene_frame_fit(world, view, clear, dir, view[0] / view[1])
}

/// [`scene_frame_in`] for a screen whose width over height is `aspect`:
/// the view is widened or made taller to fit (see [`fit`]), and anchored
/// entities are placed against the screen's edges.
pub fn scene_frame_fit(
    world: &World,
    view: [f32; 2],
    clear: [u8; 4],
    dir: &Path,
    aspect: f32,
) -> Frame {
    use noir_core::components::{Anchor, Line, Margin, Ring};
    use noir_core::scene::{ClearColor, ViewSize};
    // A game that switched scenes shows the new one's view and background.
    let view = world.resource::<ViewSize>().map_or(view, |v| v.0);
    let clear = world.resource::<ClearColor>().map_or(clear, |c| c.0);
    let mut images: Vec<PathBuf> = Vec::new();
    let mut glyphs: Vec<ttf::Glyph> = Vec::new();
    let camera = camera2d(world, view, aspect);
    // The view fitted to the screen's shape, and how much of it the camera shows.
    let screen = fit(view, aspect);
    let scale = camera.view_size[0] / screen[0];
    // A Text's sprites, `size` times its own size: its font if it names one
    // that can be read, else the pixel font.
    let text = |e, t: &TextComponent, at: [f32; 2], size: f32, glyphs: &mut Vec<ttf::Glyph>| {
        let block = block_of(world, e, size);
        let shown = noir_core::input::with_keys(world, &t.text);
        let color = linear(t.color);
        (!t.font.is_empty())
            .then(|| {
                ttf::text_sprites(
                    &dir.join(&t.font),
                    &shown,
                    &block,
                    at,
                    t.size * size,
                    1.0 / scale,
                    color,
                    glyphs,
                )
            })
            .flatten()
            .unwrap_or_else(|| font::block_sprites(&shown, &block, at, t.size * size, color))
    };
    // Those on a page of the menus that isn't open, and a bit for each of their slots.
    let away = noir_core::ui::on_other_pages(world);
    let is_away = |e: &noir_core::Entity| away.binary_search(e).is_ok();
    let mut away_words = Vec::new();
    for e in &away {
        let (word, bit) = (e.index() as usize / 64, e.index() % 64);
        away_words.resize(away_words.len().max(word + 1), 0);
        away_words[word] |= 1 << bit;
    }
    let half = [camera.view_size[0] / 2.0, camera.view_size[1] / 2.0];
    let mut sprites = tiles(
        world,
        [
            camera.center[0] - half[0],
            camera.center[1] - half[1],
            camera.center[0] + half[0],
            camera.center[1] + half[1],
        ],
        dir,
        &mut images,
    );
    let layers = world.view::<noir_core::components::Layer>();
    let layered = !layers.is_empty();
    // Where an entity draws among its kind, given its sprite's bottom edge.
    let key = |e, bottom: f32| {
        let l = layers.get(e).copied().unwrap_or_default();
        (l.order, if l.ysort { bottom } else { f32::NEG_INFINITY })
    };
    let by_key =
        |a: &(f32, f32), b: &(f32, f32)| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal);
    // Draw-order keys, only when some entity has a Layer.
    let mut keys: Vec<(u64, u32)> = Vec::new();
    let positions = world.view::<Position>();
    let anchors = world.view::<Anchor>();
    let pictures = world.view::<noir_core::components::Image>();
    let angles = world.view::<noir_core::components::Angle>();
    // What each sprite shows: an image file and a cell of it. Each is worked
    // out once, and the last one is kept, since neighbors often share it.
    let mut looks: Vec<Look> = vec![(None, [0.0, 0.0, 1.0, 1.0])];
    let mut seen: HashMap<Shown, u32, BuildHasherDefault<quads::ShownHasher>> = HashMap::default();
    let mut last = (
        Shown {
            file: "",
            cell: [0; 3],
        },
        0,
    );
    let plain = pictures.is_empty();
    let mut look = |looks: &mut Vec<Look>, e| {
        let Some(img) = (!plain)
            .then(|| pictures.get(e))
            .flatten()
            .filter(|i| !i.file.is_empty())
        else {
            return 0;
        };
        let key = Shown {
            file: &img.file,
            cell: [img.cols, img.rows, img.cell],
        };
        if last.0 != key {
            let at = *seen.entry(key).or_insert_with(|| {
                let texture = image_in(&mut images, dir.join(&img.file));
                looks.push((Some(texture), img.uv()));
                looks.len() as u32 - 1
            });
            last = (key, at);
        }
        last.1
    };
    let drawn = world.view::<SpriteComponent>();
    let mut list: Vec<Quad> = Vec::with_capacity(drawn.len());
    let quad = |p: &Position, s: &SpriteComponent| Quad {
        pos: [p.x - s.w / 2.0, p.y - s.h / 2.0],
        size: [s.w, s.h],
        color: s.color,
        angle: 0.0,
        look: 0,
    };
    if let (Some(at), Some(sprites)) = (positions.rows(), drawn.rows()) {
        // Whether a sprite can reach the screen at any angle, with some room
        // for rounding. The rest aren't sent to the graphics card.
        let reach = [0, 1].map(|i| half[i] * 1.001 + camera.center[i].abs() * 1e-6);
        let on_screen = |p: &Position, s: &SpriteComponent| {
            let r = (s.w.abs() + s.h.abs()) * 0.501;
            let off = |at: f32, i: usize| (at - camera.center[i]).abs() > reach[i] + r;
            !(off(p.x, 0) | off(p.y, 1))
        };
        // By words of 64 slots. Most words hold only plain sprites, and a full
        // one of those is a straight loop over the rows.
        for (i, (s, p)) in drawn.has().iter().zip(positions.has()).enumerate() {
            let has = |words: &[u64]| words.get(i).copied().unwrap_or(0);
            let shown = s & p & !has(anchors.has()) & !has(&away_words);
            let extra = shown & (has(angles.has()) | has(pictures.has()));
            if shown == u64::MAX && extra == 0 && !layered {
                let rows = i * 64..i * 64 + 64;
                let pairs = at[rows.clone()].iter().zip(&sprites[rows]);
                if pairs
                    .clone()
                    .fold(true, |all, (p, s)| all & on_screen(p, s))
                {
                    list.extend(pairs.map(|(p, s)| quad(p, s)));
                } else {
                    let seen = pairs.filter(|(p, s)| on_screen(p, s));
                    list.extend(seen.map(|(p, s)| quad(p, s)));
                }
                continue;
            }
            for slot in noir_core::storage::ones(i, shown) {
                let (p, s) = (&at[slot], &sprites[slot]);
                let mut q = quad(p, s);
                let special = layered || extra >> (slot % 64) & 1 == 1;
                let e = special.then(|| drawn.entity(slot)).flatten();
                if let Some(e) = e {
                    q.angle = angles.get(e).map_or(0.0, |a| a.0);
                    // Also off screen, so that its image is ready when it shows.
                    q.look = look(&mut looks, e);
                }
                if !on_screen(p, s) {
                    continue;
                }
                if let Some(e) = e.filter(|_| layered) {
                    keys.push((sort_key(key(e, p.y + s.h / 2.0)), list.len() as u32));
                }
                list.push(q);
            }
        }
    }
    // Lines and rings come after the sprites of their layer.
    let dot = camera.view_size[1] / 720.0;
    let shapes = |e, at: [f32; 2], scale: f32| {
        let mut out = Vec::new();
        let angle = angles.get(e).map_or(0.0, |a| a.0);
        if let Some(r) = world.get::<Ring>(e) {
            strokes::ring(r, at, angle, scale, dot, &mut out);
        }
        if let Some(l) = world.get::<Line>(e) {
            out.extend(strokes::line(l, at, angle, scale));
        }
        out
    };
    let mut shaped: Vec<_> = Vec::new();
    if world.knows::<Line>() || world.knows::<Ring>() {
        shaped = world.entities_with::<Line>();
        shaped.extend(world.entities_with::<Ring>());
        shaped.sort_unstable();
        shaped.dedup();
        shaped.retain(|e| !is_away(e));
    }
    for e in shaped.iter().copied() {
        let Some(p) = positions.get(e).filter(|_| anchors.get(e).is_none()) else {
            continue;
        };
        for q in shapes(e, [p.x, p.y], 1.0) {
            let middle = [0, 1].map(|i| q.pos[i] + q.size[i] / 2.0 - camera.center[i]);
            let long = q.size[0].hypot(q.size[1]) / 2.0;
            if (0..2).any(|i| middle[i].abs() > half[i] + long) {
                continue;
            }
            if layered {
                keys.push((sort_key(key(e, p.y)), list.len() as u32));
            }
            list.push(q);
        }
    }
    // Equal keys keep entity order, because the sort is stable.
    if !keys.is_sorted_by_key(|k| k.0) {
        keys.sort_by_key(|k| k.0);
        list = keys.iter().map(|k| list[k.1 as usize]).collect();
    }
    let at = sprites.len();
    // Particles draw over sprites, centred on their point.
    for (_, em) in world.query::<noir_core::particles::Emitter>() {
        let h = em.size / 2.0;
        sprites.extend(
            em.particles
                .iter()
                .map(|p| Sprite::rect([p.x - h, p.y - h], [em.size; 2], linear(em.color(p)))),
        );
    }
    let widgets = noir_core::ui::widgets(world);
    for e in widgets
        .iter()
        .copied()
        .filter(|e| anchors.get(*e).is_none())
    {
        if let (Some(p), Some([w, h])) = (positions.get(e), noir_core::ui::size(world, e)) {
            let r = [p.x - w / 2.0, p.y - h / 2.0, p.x + w / 2.0, p.y + h / 2.0];
            sprites.extend(widget_sprites(world, e, r, 1.0));
        }
    }
    // Text draws over sprites.
    for (e, t) in world.query::<TextComponent>() {
        if anchors.get(e).is_some() || is_away(&e) {
            continue;
        }
        if let Some(p) = positions.get(e) {
            sprites.extend(text(e, t, [p.x, p.y], 1.0, &mut glyphs));
        }
    }
    // Anchored entities draw last, over everything, placed on the screen.
    let origin = [
        camera.center[0] - camera.view_size[0] / 2.0,
        camera.center[1] - camera.view_size[1] / 2.0,
    ];
    let mut anchored: Vec<_> = world
        .query::<Anchor>()
        .into_iter()
        .filter(|(e, _)| !is_away(e))
        .map(|(e, a)| {
            let at = [
                origin[0] + (a.x * screen[0] + a.dx) * scale,
                origin[1] + (a.y * screen[1] + a.dy) * scale,
            ];
            let Some(margin) = world.get::<Margin>(e) else {
                return (e, at);
            };
            let mut size = world
                .get::<SpriteComponent>(e)
                .map_or([0.0; 2], |s| [s.w * scale, s.h * scale]);
            if let Some(widget) = noir_core::ui::size(world, e) {
                size = [0, 1].map(|i| size[i].max(widget[i] * scale));
            }
            if let Some(r) = world.get::<Ring>(e) {
                size = size.map(|s| s.max(2.0 * r.r * scale));
            }
            if let Some(t) = world.get::<TextComponent>(e) {
                let shown = noir_core::input::with_keys(world, &t.text);
                let text = text_size(t, &shown, &block_of(world, e, scale), scale, dir);
                size = [0, 1].map(|i| size[i].max(text[i]));
            }
            let at = [0, 1].map(|i| {
                let near = size[i] / 2.0 + margin.size * scale;
                let far = screen[i] * scale - near;
                origin[i]
                    + if near < far {
                        (at[i] - origin[i]).clamp(near, far)
                    } else {
                        screen[i] * scale / 2.0
                    }
            });
            (e, at)
        })
        .collect();
    if layered {
        let bottom = |e, at: [f32; 2]| {
            at[1]
                + world
                    .get::<SpriteComponent>(e)
                    .map_or(0.0, |s| s.h * scale / 2.0)
        };
        anchored.sort_by(|a, b| by_key(&key(a.0, bottom(a.0, a.1)), &key(b.0, bottom(b.0, b.1))));
    }
    for (e, at) in anchored {
        if let Some(s) = world.get::<SpriteComponent>(e) {
            let (w, h) = (s.w * scale, s.h * scale);
            let shown = look(&mut looks, e);
            let (texture, uv) = looks[shown as usize];
            sprites.push(Sprite {
                texture,
                uv,
                angle: angles.get(e).map_or(0.0, |a| a.0),
                ..Sprite::rect([at[0] - w / 2.0, at[1] - h / 2.0], [w, h], linear(s.color))
            });
        }
        if !shaped.is_empty() {
            sprites.extend(shapes(e, at, scale).into_iter().map(|q| Sprite {
                angle: q.angle,
                ..Sprite::rect(q.pos, q.size, linear(q.color))
            }));
        }
        if let Some(t) = world.get::<TextComponent>(e) {
            sprites.extend(text(e, t, at, scale, &mut glyphs));
        }
        if let Some(size) = noir_core::ui::size(world, e) {
            let [w, h] = size.map(|s| s * scale / 2.0);
            let r = [at[0] - w, at[1] - h, at[0] + w, at[1] + h];
            sprites.extend(widget_sprites(world, e, r, scale));
        }
    }
    // A fade between two levels covers everything.
    if world.knows::<noir_core::levels::Fade>() {
        for (_, f) in world.query::<noir_core::levels::Fade>() {
            if f.dark > 0.0 {
                let mut color = linear(f.color);
                color[3] *= f.dark;
                // A bit larger, because the camera's edges are rounded.
                let [w, h] = camera.view_size.map(|s| s * 1.1);
                let corner = [camera.center[0] - w / 2.0, camera.center[1] - h / 2.0];
                sprites.push(Sprite::rect(corner, [w, h], color));
            }
        }
    }
    Frame {
        clear: linear(clear),
        camera,
        sprites,
        quads: Quads { at, list, looks },
        images,
        glyphs,
        scene3d: scene3d(world, view, aspect, dir),
        lights2d: lights2d(world, camera.center, camera.view_size),
    }
}

/// How wide and high an anchored text is, in world units.
fn text_size(
    t: &TextComponent,
    shown: &str,
    block: &font::Block,
    scale: f32,
    dir: &Path,
) -> [f32; 2] {
    let own = (!t.font.is_empty())
        .then(|| {
            ttf::measure(
                &dir.join(&t.font),
                shown,
                block,
                t.size * scale,
                1.0 / scale,
            )
        })
        .flatten();
    own.unwrap_or_else(|| font::measure_block(shown, block, t.size * scale))
}

/// How the lines of a thing's text lie, drawn `scale` times as large.
fn block_of(world: &World, e: noir_core::Entity, scale: f32) -> font::Block {
    let p = world.get::<noir_core::components::Paragraph>(e);
    p.map_or(font::Block::default(), |p| font::Block {
        width: p.width * scale,
        align: p.align,
        letters: p.letters(),
    })
}

/// A number that sorts like the pair does.
fn sort_key((a, b): (f32, f32)) -> u64 {
    // Adding 0 makes -0 the same as 0. Then a float's bits sort like the
    // float, once the sign bit is flipped, or every bit of a negative one.
    let bits = |f: f32| {
        let n = (f + 0.0).to_bits();
        n ^ if n >> 31 == 1 { u32::MAX } else { 1 << 31 }
    };
    u64::from(bits(a)) << 32 | u64::from(bits(b))
}

/// `a == b`, without comparing the bytes of two empty strings.
///
/// Most file names are empty. An empty `String` points at no real memory, and
/// some C libraries read there with every byte masked out. That is allowed, but
/// can take over 100 ns each time on processors with AVX-512.
pub(crate) fn same_text(a: &str, b: &str) -> bool {
    a.len() == b.len() && (a.is_empty() || a == b)
}

/// The 3D part of a scene, if it has a `Camera3d`, for a screen whose width
/// over height is `aspect`. A screen wider than `view` shows more at the
/// sides, a narrower one more above and below, so nothing is cut or stretched.
fn scene3d(world: &World, view: [f32; 2], aspect: f32, dir: &Path) -> Option<Frame3d> {
    use glam::Vec3;
    use glam::camera::rh::{proj::directx, view};
    use noir_core::space::{Camera3d, Light, Post, Sky, Sun, Transform};
    let (_, cam) = world.query::<Camera3d>().into_iter().next()?;
    let screen = fit(view, aspect);
    let aspect = screen[0] / screen[1];
    let fov = 2.0 * ((cam.fov.to_radians() / 2.0).tan() * screen[1] / view[1]).atan();
    let proj = directx::perspective(fov, aspect, cam.near, cam.far);
    let look = {
        let eye = Vec3::new(cam.x, cam.y, cam.z);
        let ahead = (Vec3::new(cam.tx, cam.ty, cam.tz) - eye).normalize_or(Vec3::NEG_Z);
        // Straight down or up, the top of the screen is where a camera tilted there from facing -Z has it.
        let up = if ahead.x.hypot(ahead.z) < 1e-5 {
            Vec3::Z * ahead.y.signum()
        } else {
            Vec3::Y
        };
        view::look_to_mat4(eye, ahead, up)
    };
    let sun = world
        .query::<Sun>()
        .into_iter()
        .next()
        .map(|(_, s)| *s)
        .unwrap_or_default();
    let toward = -Vec3::new(sun.x, sun.y, sun.z).normalize_or(Vec3::NEG_Y);
    let shine = linear(sun.color);
    let sunshine = [shine[0], shine[1], shine[2]].map(|c| c * sun.intensity);
    let mut lights = Vec::new();
    // Which of `lights` ask for shadows: the entity and the angle of a spot.
    let mut shaded = Vec::new();
    world.join::<Light, Transform>(|e, l, t| {
        let t = t.copied().unwrap_or_default();
        let c = linear(l.color);
        let (yaw, pitch) = (t.yaw.to_radians(), t.pitch.to_radians());
        let dir = [
            -yaw.sin() * pitch.cos(),
            pitch.sin(),
            -yaw.cos() * pitch.cos(),
        ];
        // The cone softens over its outer fifth.
        let (outer, inner) = if l.spot {
            (
                l.angle.to_radians().cos(),
                (l.angle * 0.8).to_radians().cos(),
            )
        } else {
            (-2.0, 0.0)
        };
        if l.shadows && lights.len() < mesh::MAX_LIGHTS {
            shaded.push((lights.len(), e, l.spot.then_some(l.angle)));
        }
        lights.push(GpuLight {
            shadow: [-1.0, 0.0, 0.0, 0.0],
            at: [t.x, t.y, t.z, l.range.max(1e-3)],
            color: [
                c[0] * l.intensity,
                c[1] * l.intensity,
                c[2] * l.intensity,
                outer,
            ],
            dir: [dir[0], dir[1], dir[2], inner],
        });
    });
    let view_proj = proj * look;
    let planes = planes_of(view_proj);
    let shadows = (sun.shadows && sun.intensity > 0.0)
        .then(|| shadow_cascades(cam, fov, aspect, look, -toward));
    let eye = Vec3::new(cam.x, cam.y, cam.z);
    let lamps = lamps(&mut lights, shaded, &planes, eye);
    let seen = Seen {
        planes,
        shadows,
        lamps,
        toward,
        eye,
        dir: dir.into(),
    };
    let (instances, meshes, poses, lamps) = LAST_MESHES.with_borrow_mut(|last| {
        let (instances, meshes, poses) = last.update(world, &seen);
        let views = seen.lamps.iter().flat_map(|l| {
            let own = last.index.get(l.entity.index() as usize);
            let own = own.copied().unwrap_or(HIDDEN);
            l.views.iter().map(move |v| mesh::LampView {
                view_proj: v.to_cols_array_2d(),
                own,
            })
        });
        (instances, meshes, poses, views.collect())
    });
    let sky = world.query::<Sky>().into_iter().next().map(|(_, k)| {
        let rgb = |c| {
            let l = linear(c);
            [l[0], l[1], l[2]]
        };
        sky::Sky {
            top: rgb(k.top),
            horizon: rgb(k.horizon),
            ground: rgb(k.ground),
            image: (!k.file.is_empty()).then(|| dir.join(&k.file)),
        }
    });
    Some(Frame3d {
        view_proj: view_proj.to_cols_array_2d(),
        light: [toward.x, toward.y, toward.z, sun.ambient],
        sun: sunshine,
        lights,
        shadows,
        lamps,
        eye: [cam.x, cam.y, cam.z],
        poses,
        sky,
        post: world
            .query::<Post>()
            .into_iter()
            .next()
            .map(|(_, p)| post::Post {
                exposure: p.exposure,
                bloom: p.bloom,
                threshold: p.threshold,
            }),
        meshes,
        instances,
    })
}

/// A light with shadows.
#[derive(Debug, Clone, PartialEq)]
struct Lamp {
    /// Its own mesh isn't in its way.
    entity: noir_core::Entity,
    at: glam::Vec3,
    range: f32,
    /// Its first place in [`Frame3d::lamps`].
    first: usize,
    /// Projection times view, one for a spot and six for a point light.
    views: Vec<glam::Mat4>,
    /// The planes around each of `views`.
    planes: Vec<[glam::Vec4; 6]>,
}

/// The planes around what `view_proj` sees (Gribb-Hartmann; depth 0..1, so near is row 2 alone),
/// normalized so a plane test gives a distance.
fn planes_of(view_proj: glam::Mat4) -> [glam::Vec4; 6] {
    let r = |i| view_proj.row(i);
    [
        r(3) + r(0),
        r(3) - r(0),
        r(3) + r(1),
        r(3) - r(1),
        r(2),
        r(3) - r(2),
    ]
    .map(|p| p / p.truncate().length())
}

/// Gives shadows to the lights that asked for them, the nearest to the camera first, until
/// [`mesh::LAMP_VIEWS`] are used. Those that light nothing on the screen go without.
fn lamps(
    lights: &mut [GpuLight],
    asked: Vec<(usize, noir_core::Entity, Option<f32>)>,
    screen: &[glam::Vec4; 6],
    eye: glam::Vec3,
) -> Vec<Lamp> {
    use glam::Vec3;
    use glam::camera::rh::{proj::directx, view};
    let mut near = Vec::new();
    for (i, entity, spot) in asked {
        let [x, y, z, range] = lights[i].at;
        let at = Vec3::new(x, y, z);
        if screen.iter().all(|p| p.dot(at.extend(1.0)) >= -range) {
            near.push((at.distance_squared(eye), i, entity, spot, at, range));
        }
    }
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<Lamp> = Vec::new();
    let mut first = 0;
    for (_, i, entity, spot, at, range) in near {
        let [x, y, z, _] = lights[i].dir;
        // A bit wider than the light, because the edges of a shadow are blurred.
        let (angle, ways) = match spot {
            Some(a) => ((a * 2.0 + 1.0).clamp(1.0, 170.0), vec![Vec3::new(x, y, z)]),
            None => (
                90.5,
                [Vec3::X, Vec3::Y, Vec3::Z]
                    .into_iter()
                    .flat_map(|a| [a, -a])
                    .collect(),
            ),
        };
        if first + ways.len() > mesh::LAMP_VIEWS {
            continue;
        }
        let angle = f32::to_radians(angle);
        let proj = directx::perspective(angle, 1.0, (range * 0.005).max(0.01), range.max(0.02));
        let views: Vec<_> = ways
            .into_iter()
            .map(|way| {
                let up = if way.y.abs() > 0.99 { Vec3::Z } else { Vec3::Y };
                proj * view::look_to_mat4(at, way, up)
            })
            .collect();
        let texel = 2.0 * (angle / 2.0).tan() / mesh::LAMP_SIZE as f32;
        lights[i].shadow = [first as f32, texel, 0.0, 0.0];
        let count = views.len();
        out.push(Lamp {
            entity,
            at,
            range,
            first,
            planes: views.iter().map(|v| planes_of(*v)).collect(),
            views,
        });
        first += count;
    }
    out
}

impl Lamp {
    /// Which places in [`Frame3d::lamps`] see a sphere, one bit each.
    fn sees(&self, c: glam::Vec3, r: f32) -> u16 {
        let reach = self.range + r;
        if self.at.distance_squared(c) > reach * reach {
            return 0;
        }
        let c = c.extend(1.0);
        let inside = |planes: &[glam::Vec4; 6]| planes.iter().all(|p| p.dot(c) >= -r);
        let bits = self.planes.iter().enumerate();
        bits.fold(0, |b, (i, p)| b | u16::from(inside(p)) << (self.first + i))
    }
}

/// What decides which meshes a camera draws, besides the meshes.
#[derive(Debug, Clone, PartialEq)]
struct Seen {
    planes: [glam::Vec4; 6],
    shadows: Option<mesh::Shadows>,
    lamps: Vec<Lamp>,
    /// The way to the sun.
    toward: glam::Vec3,
    eye: glam::Vec3,
    dir: PathBuf,
}

/// What the 3D pass needs of one `Mesh`.
#[derive(Debug, Clone, Copy)]
struct MeshLook {
    /// Index into [`LastMeshes::keys`].
    mesh: u32,
    /// Of the bounding sphere at scale 1, or below 0 when nobody knows it.
    radius: f32,
    color: [u8; 4],
    pbr: [i16; 2],
}

/// The meshes of the last frame, so that what didn't change isn't worked out again.
#[derive(Default)]
struct LastMeshes {
    /// The [`World::stamp`] of `Mesh` that `looks` and `keys` are from.
    stamp: u64,
    /// The [`mesh::sizes_stamp`] that `looks` is from.
    sizes: u64,
    /// By slot. Those without a `Mesh` hold nothing useful.
    looks: Vec<MeshLook>,
    /// Shape and file of each different mesh.
    keys: Vec<Key>,
    /// The stamps and the view that `instances` and the rest are from.
    from: Option<([u64; 5], Seen)>,
    /// Every `Transform` that `instances` is from, by slot, and which slots have one.
    places: Vec<Transform>,
    placed: Vec<u64>,
    /// Everything with a `Skeleton`.
    skeletal: Vec<noir_core::Entity>,
    /// Where the mesh of each slot is in `instances`, or [`HIDDEN`].
    index: Vec<u32>,
    /// The slots whose look [`LastMeshes::look`] changed without looking at the others.
    relooked: Vec<u32>,
    /// `keys`, then those that only an `Lod` has.
    all_keys: Vec<Key>,
    instances: mesh::Instances,
    meshes: Vec<MeshSource>,
    poses: Vec<Pose>,
}

thread_local! {
    static LAST_MESHES: std::cell::RefCell<LastMeshes> = Default::default();
}

/// A mesh's shape, its file, and whether light falls on it.
type Key = (String, String, bool);

/// The camera doesn't see this one.
const HIDDEN: u32 = u32::MAX;

/// Whether both are the same to the last bit.
fn same_place(a: &Transform, b: &Transform) -> bool {
    let bits = |t: &Transform| [t.x, t.y, t.z, t.yaw, t.pitch, t.roll, t.scale].map(f32::to_bits);
    let (a, b) = (bits(a), bits(b));
    (0..7).fold(0, |all, i| all | (a[i] ^ b[i])) == 0
}

/// Radius of the bounding sphere of a mesh at scale 1, or below 0 for a model that isn't loaded
/// yet or that joints move.
fn radius_of(shape: &str, file: &str, dir: &Path) -> f32 {
    if !file.is_empty() {
        return mesh::size_of_model(&dir.join(file));
    }
    match shape {
        "cube" => 0.867,
        "sphere" => 0.5,
        "plane" => 0.708,
        _ => -1.0,
    }
}

/// The place of this mesh in `keys`, where it's added if it's new.
fn key_of(keys: &mut Vec<Key>, shape: &str, file: &str, lit: bool) -> u32 {
    let same = |(s, f, l): &Key| *l == lit && same_text(s, shape) && same_text(f, file);
    keys.iter().rposition(same).unwrap_or_else(|| {
        keys.push((shape.into(), file.into(), lit));
        keys.len() - 1
    }) as u32
}

impl LastMeshes {
    /// Looks at every `Mesh` again if one may have changed.
    fn look(&mut self, world: &World, dir: &Path) {
        use noir_core::space::Mesh;
        let (stamp, sizes) = (world.stamp::<Mesh>(), mesh::sizes_stamp());
        if stamp == self.stamp && sizes == self.sizes {
            return;
        }
        let changed = world.changed_since::<Mesh>(self.stamp);
        let known = sizes == self.sizes;
        (self.stamp, self.sizes) = (stamp, sizes);
        // One that has the same mesh as before, such as in another color, is only drawn again.
        if let Some(changed) = changed.filter(|c| known && c.len() <= self.looks.len() / 8 + 64) {
            let meshes = world.view::<Mesh>();
            let fits = changed.iter().all(|slot| {
                let Some(m) = meshes.entity(*slot as usize).and_then(|e| meshes.get(e)) else {
                    return true;
                };
                let look = &mut self.looks[*slot as usize];
                (look.color, look.pbr) = (m.color, [m.metallic, m.roughness].map(mesh::pbr_bits));
                let (shape, file, lit) = &self.keys[look.mesh as usize];
                *lit == m.lit && same_text(shape, &m.shape) && same_text(file, &m.file)
            });
            if fits {
                self.relooked = changed;
                return;
            }
        }
        // What was worked out before may leave out other ones.
        self.from = None;
        self.keys.clear();
        self.looks.clear();
        // Neighbors often share a mesh, so the last one is kept.
        let mut last: Option<(&Mesh, u32, f32)> = None;
        world.view::<Mesh>().for_each(|e, m| {
            let same = |o: &Mesh| {
                o.lit == m.lit && same_text(&o.shape, &m.shape) && same_text(&o.file, &m.file)
            };
            let (_, mesh, radius) = match last {
                Some(l) if same(l.0) => l,
                _ => *last.insert((
                    m,
                    key_of(&mut self.keys, &m.shape, &m.file, m.lit),
                    radius_of(&m.shape, &m.file, dir),
                )),
            };
            let look = MeshLook {
                mesh,
                radius,
                color: m.color,
                pbr: [m.metallic, m.roughness].map(mesh::pbr_bits),
            };
            // Slots come lowest first. Those in between have no mesh.
            self.looks.resize(e.index() as usize + 1, look);
            self.looks[e.index() as usize] = look;
        });
    }

    /// The meshes to draw, their shapes and files, and their poses.
    fn update(
        &mut self,
        world: &World,
        seen: &Seen,
    ) -> (mesh::Instances, Vec<MeshSource>, Vec<Pose>) {
        use glam::{Mat4, Vec3, Vec4};
        use noir_core::space::{Lod, Mesh, Scale, Skeleton};
        self.relooked.clear();
        self.look(world, &seen.dir);
        let relooked = std::mem::take(&mut self.relooked);
        let stamps = [
            self.stamp,
            world.stamp::<Transform>(),
            world.stamp::<Lod>(),
            world.stamp::<Skeleton>(),
            world.stamp::<Scale>(),
        ];
        if (self.from.as_ref()).is_some_and(|(s, v)| *s == stamps && v == seen) {
            return (
                self.instances.clone(),
                self.meshes.clone(),
                self.poses.clone(),
            );
        }
        let Seen {
            planes,
            shadows,
            lamps,
            toward,
            eye,
            dir,
        } = seen;
        // The planes by column, so that four are tested at once. The last two come twice.
        let [near, far] = [[0, 1, 2, 3], [4, 5, 4, 5]]
            .map(|four| Mat4::from_cols_array_2d(&four.map(|i| planes[i].to_array())).transpose());
        let outside = |c: Vec3, r: f32| {
            let c = c.extend(1.0);
            let low = Vec4::splat(-r);
            ((near * c).cmplt(low) | (far * c).cmplt(low)).any()
        };
        // One plane per light-space axis, x, y and depth, for all cascades at once:
        // each has its four numbers, then the length of the first three.
        let axes_of = |s: &mesh::Shadows| {
            [0, 1, 2].map(|axis| {
                let rows = s.view_proj.map(|m| Mat4::from_cols_array_2d(&m).row(axis));
                let part = |f: fn(glam::Vec4) -> f32| Vec3::from(rows.map(f));
                [
                    part(|r| r.x),
                    part(|r| r.y),
                    part(|r| r.z),
                    part(|r| r.w),
                    part(|r| r.truncate().length()),
                ]
                .map(glam::Vec3A::from)
            })
        };
        let boxes = shadows.as_ref().map(axes_of);
        // The cascades whose light-space box a sphere at `c` of radius `r` touches,
        // one bit each: x and y in -1..1, depth in 0..1, each widened by the radius.
        let casts_into = |c: Vec3, r: f32| {
            let Some(boxes) = &boxes else { return 0 };
            let mut bits = mesh::ALL_CASCADES;
            for ([x, y, z, w, len], low) in boxes.iter().zip([-1.0, -1.0, 0.0]) {
                let (d, pad) = (*x * c.x + *y * c.y + *z * c.z + *w, *len * r);
                let inside = d.cmpge(low - pad) & d.cmple(1.0 + pad);
                bits &= inside.bitmask() as u8;
                if bits == 0 {
                    break;
                }
            }
            bits
        };
        // Whether sunlight carries a shadow inward through each plane.
        let inward = planes.map(|p| p.truncate().dot(-*toward) > 0.0);
        let lods = !world.entities_with::<Lod>().is_empty();
        let skeletal = world.entities_with::<Skeleton>();
        let skeletons = !skeletal.is_empty();
        let scales = !world.entities_with::<Scale>().is_empty();
        let places = world.view::<Transform>();
        let (has, rows) = (places.has(), places.rows().unwrap_or(&[]));
        // When only a few things moved, only those are looked at again.
        let only_moved = (self.from.as_ref())
            .is_some_and(|(s, v)| s[2] == stamps[2] && s[4] == stamps[4] && v == seen)
            && self.skeletal == skeletal
            && self.places.len() == rows.len()
            && self.placed == has;
        let mut moved = Vec::new();
        let few = only_moved && {
            // What is animated changes in every frame.
            if stamps[3] != self.from.as_ref().map_or(0, |(s, _)| s[3]) {
                moved.extend(skeletal.iter().map(|e| e.index() as usize));
            }
            moved.extend(relooked.iter().map(|slot| *slot as usize));
            let most = 64 + self.index.len() / 8;
            // The world often knows which ones they are.
            let since = self.from.as_ref().map_or(0, |(s, _)| s[1]);
            let known = world.changed_since::<Transform>(since);
            let all = if known.is_some() { 0 } else { rows.len() };
            moved.extend(known.iter().flatten().map(|slot| *slot as usize));
            let blocks = rows[..all].chunks(64).zip(self.places.chunks(64));
            for (block, (new, old)) in blocks.enumerate() {
                if new
                    .iter()
                    .zip(old)
                    .fold(true, |s, (a, b)| s & same_place(a, b))
                {
                    continue;
                }
                let differ = (0..new.len()).filter(|i| !same_place(&new[*i], &old[*i]));
                moved.extend(differ.map(|i| block * 64 + i));
                if moved.len() > most {
                    break;
                }
            }
            moved.sort_unstable();
            moved.dedup();
            moved.len() <= most
        };
        let (mut keys, mut poses) = match few {
            true => (
                std::mem::take(&mut self.all_keys),
                std::mem::take(&mut self.poses),
            ),
            false => (self.keys.clone(), Vec::new()),
        };
        let meshes = world.view::<Mesh>();
        // `had` is where its pose is, for one that is looked at again.
        let mut place = |e: noir_core::Entity, had: Option<u32>| {
            let t = if noir_core::storage::has(has, e.index() as usize) {
                rows[e.index() as usize]
            } else {
                Transform::default()
            };
            let mut look = self.looks[e.index() as usize];
            let at = Vec3::new(t.x, t.y, t.z);
            if let Some(l) = lods.then(|| world.get::<Lod>(e)).flatten()
                && eye.distance_squared(at) > l.distance * l.distance
            {
                let lit = meshes.get(e).is_none_or(|m| m.lit);
                look.mesh = key_of(&mut keys, &l.shape, &l.file, lit);
                look.radius = radius_of(&l.shape, &l.file, dir);
            }
            let axes = match scales.then(|| world.get::<Scale>(e)).flatten() {
                Some(s) => [s.x, s.y, s.z],
                None => [1.0; 3],
            };
            let mut shadow_only = false;
            // Without a size, it may be anywhere.
            let mut casts = mesh::ALL_CASCADES;
            let mut lit = 0;
            if !lamps.is_empty() {
                for l in lamps.iter().filter(|l| l.entity != e) {
                    lit |= ((1 << l.views.len()) - 1) << l.first;
                }
            }
            if look.radius >= 0.0 {
                let long = axes.iter().fold(0.0f32, |m, a| m.max(a.abs()));
                let r = look.radius * t.scale.abs() * long;
                casts = casts_into(at, r);
                if lit != 0 {
                    lit &= lamps.iter().fold(0, |b, l| b | l.sees(at, r));
                }
                if outside(at, r) {
                    // Off screen: still a caster if, swept along the sunlight,
                    // it can reach the view, and it lies in a cascade's box.
                    let c = at.extend(1.0);
                    let reaches = casts != 0
                        && (planes.iter().zip(inward)).all(|(p, inward)| inward || p.dot(c) >= -r);
                    if !reaches {
                        if lit == 0 {
                            return None;
                        }
                        casts = 0;
                    }
                    shadow_only = true;
                }
            }
            let pose = match skeletons.then(|| world.get::<Skeleton>(e)).flatten() {
                Some(s) => {
                    let pose = Pose {
                        clip: s.clip.clone(),
                        time: s.time,
                        looping: s.looping,
                    };
                    match had {
                        Some(i) => {
                            poses[i as usize] = pose;
                            i
                        }
                        None => {
                            poses.push(pose);
                            poses.len() as u32 - 1
                        }
                    }
                }
                None => u32::MAX,
            };
            let instance = MeshInstance {
                at: [t.x, t.y, t.z],
                scale: axes.map(|a| a * t.scale),
                rot: [t.yaw, t.pitch, t.roll].map(f32::to_radians),
                color: look.color,
                pbr: look.pbr,
                pose,
            };
            Some((
                instance,
                mesh::MeshUse::new(&instance, look.mesh, shadow_only, casts, lit),
            ))
        };
        let mut patch = Vec::new();
        let mut crossed = Vec::new();
        let patched = few
            && moved.iter().all(|&slot| {
                let index = self.index.get(slot).copied().unwrap_or(HIDDEN);
                let mesh = noir_core::storage::has(meshes.has(), slot);
                let old = self.instances.nth(index);
                let had = old.map(|(i, _)| i.pose).filter(|p| *p != u32::MAX);
                let e = meshes.entity(slot).filter(|_| mesh);
                match e.and_then(|e| place(e, had)) {
                    // Another mesh or way to draw it would belong elsewhere.
                    Some((instance, how)) if old.is_some_and(|(_, u)| u.group() == how.group()) => {
                        patch.push((index, instance, how));
                        true
                    }
                    // One that comes into view or leaves it moves all that come after it, so with
                    // many of them it's faster to start over. So it is with poses, which have a list
                    // of their own.
                    now => {
                        let posed = now.as_ref().is_some_and(|(i, _)| i.pose != u32::MAX);
                        if now.is_some() || index != HIDDEN {
                            crossed.push(mesh::Crossed { slot, now });
                        }
                        crossed.len() <= 8 && had.is_none() && !posed
                    }
                }
            });
        if patched {
            for slot in moved.into_iter().filter(|s| *s < rows.len()) {
                self.places[slot] = rows[slot];
            }
            let index = &mut self.index;
            self.instances.patch(&patch, &crossed, index, HIDDEN);
        } else if few {
            // One of them belongs elsewhere now, so everything is looked at again.
            self.from = None;
            return self.update(world, seen);
        } else {
            // The last frame's memory is used again, unless someone still has it.
            let mut kept = std::mem::take(&mut self.instances);
            let mut instances = kept.start();
            self.index.clear();
            for slot in noir_core::storage::slots(meshes.has()) {
                if let Some((instance, how)) = meshes.entity(slot).and_then(|e| place(e, None)) {
                    self.index.resize(slot + 1, HIDDEN);
                    self.index[slot] = instances.push(instance, how);
                }
            }
            if let Some(to) = kept.group() {
                for i in self.index.iter_mut().filter(|i| **i != HIDDEN) {
                    *i = to[*i as usize];
                }
            }
            self.instances = kept;
            self.places.clear();
            self.places.extend_from_slice(rows);
            self.placed.clear();
            self.placed.extend_from_slice(has);
        }
        self.meshes = keys
            .iter()
            .map(|(shape, file, lit)| {
                let source = if file.is_empty() {
                    MeshSource::Shape(shape.clone())
                } else {
                    MeshSource::File(dir.join(file))
                };
                match lit {
                    true => source,
                    false => MeshSource::Unlit(Box::new(source)),
                }
            })
            .collect();
        self.all_keys = keys;
        self.skeletal = skeletal;
        self.poses = poses;
        self.from = Some((stamps, seen.clone()));
        (
            self.instances.clone(),
            self.meshes.clone(),
            self.poses.clone(),
        )
    }
}

/// Fits each shadow cascade around a slice of the camera's view: from the
/// near plane out to that cascade's split, so it covers every point whose
/// distance from the camera picks it.
fn shadow_cascades(
    cam: &noir_core::space::Camera3d,
    fov: f32,
    aspect: f32,
    look: glam::Mat4,
    shine: glam::Vec3,
) -> mesh::Shadows {
    use glam::Vec3;
    use glam::camera::rh::{proj::directx, view};
    use mesh::{CASCADES, SHADOW_SIZE};
    let reach = cam.far.min(100.0);
    let splits = [reach * 0.1, reach * 0.3, reach];
    let to_world = look.inverse();
    let tan_y = (fov / 2.0).tan();
    let tan_x = tan_y * aspect;
    let up = if shine.y.abs() > 0.99 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    let mut out = mesh::Shadows {
        view_proj: [[[0.0; 4]; 4]; CASCADES],
        splits,
        texel: [0.0; CASCADES],
        eye: [cam.x, cam.y, cam.z],
    };
    for (i, &far) in splits.iter().enumerate() {
        let corners: Vec<Vec3> = [cam.near, far]
            .into_iter()
            .flat_map(|z| {
                [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)].map(|(sx, sy)| {
                    to_world.transform_point3(Vec3::new(sx * tan_x * z, sy * tan_y * z, -z))
                })
            })
            .collect();
        let center = corners.iter().sum::<Vec3>() / corners.len() as f32;
        // Rounded up so the cascade's size, and so its texel grid, holds still as the camera turns.
        let radius = (corners
            .iter()
            .map(|c| c.distance(center))
            .fold(0.0, f32::max)
            * 16.0)
            .ceil()
            / 16.0;
        // Starts well behind the slice, so casters between it and the sun still cast.
        let back = radius + 100.0;
        let view = view::look_at_mat4(center - shine * back, center, up);
        let mut proj = directx::orthographic(-radius, radius, -radius, radius, 0.0, back + radius);
        // Snap to whole texels so shadow edges don't shimmer as the camera moves.
        let half = SHADOW_SIZE as f32 / 2.0;
        let origin = (proj * view).w_axis.truncate().truncate() * half;
        let snap = (origin.round() - origin) / half;
        proj.w_axis.x += snap.x;
        proj.w_axis.y += snap.y;
        out.view_proj[i] = (proj * view).to_cols_array_2d();
        out.texel[i] = 2.0 * radius / SHADOW_SIZE as f32;
    }
    out
}

/// One sprite per drawn tile of every tilemap, skipping tiles outside the view.
/// The scene's 2D lights, nearest to `center` first, if it has any.
fn lights2d(world: &World, center: [f32; 2], view: [f32; 2]) -> Option<Lights2d> {
    let mut lights: Vec<_> = world
        .query::<noir_core::components::Light2d>()
        .into_iter()
        .filter_map(|(e, l)| {
            let p = world.get::<Position>(e)?;
            let c = linear(l.color);
            let color = [c[0], c[1], c[2]].map(|v| v * l.intensity);
            Some((([p.x, p.y], l.radius, color), l.shadows))
        })
        .collect();
    if lights.is_empty() {
        return None;
    }
    let d = |at: [f32; 2]| (at[0] - center[0]).powi(2) + (at[1] - center[1]).powi(2);
    lights.sort_by(|(a, _), (b, _)| d(a.0).total_cmp(&d(b.0)));
    lights.truncate(MAX_LIGHTS_2D);
    let ambient = world
        .query::<noir_core::components::Lighting2d>()
        .into_iter()
        .next()
        .map_or(0.15, |(_, l)| l.ambient);
    let mut shadows = Vec::new();
    if let Some(mut casters) = shadow2d::Casters::of(world) {
        for ((at, radius, _), on) in &lights {
            // One that can't be seen needs no shadows either.
            let seen = (0..2).all(|k| (at[k] - center[k]).abs() < view[k] * 0.501 + radius);
            casters.look(*at, if *on && seen { *radius } else { 0.0 }, &mut shadows);
        }
    }
    let lights = lights.into_iter().map(|(l, _)| l).collect();
    Some(Lights2d {
        ambient,
        lights,
        shadows,
    })
}

/// The view: the scene's `Camera2d` if it has one, else `view` from the origin.
/// Menu widgets as plain boxes and text; the focused one has a white
/// outline. This is `e` in the box `r`, drawn `scale` times as large.
fn widget_sprites(world: &World, e: noir_core::Entity, r: [f32; 4], scale: f32) -> Vec<Sprite> {
    use noir_core::ui;
    const FACE: [u8; 4] = [0x3a, 0x44, 0x66, 255];
    const LIT: [u8; 4] = [0x5a, 0x69, 0x88, 255];
    const KNOB: [u8; 4] = [0xe8, 0xec, 0xf5, 255];
    const WHITE: [f32; 4] = [1.0; 4];
    let focus = world.resource::<ui::Focus>().and_then(|f| f.entity);
    let boxed =
        |r: [f32; 4], c: [u8; 4]| Sprite::rect([r[0], r[1]], [r[2] - r[0], r[3] - r[1]], linear(c));
    let mut out = Vec::new();
    if let Some(on) = ui::switches(world, e).filter(|on| !on.hidden) {
        let center = [(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0];
        let focused = focus == Some(e);
        if let Some(b) = world.get::<ui::Button>(e) {
            out.push(boxed(r, if focused { LIT } else { FACE }));
            let text = noir_core::input::with_keys(world, &b.text);
            out.extend(font::text_sprites(&text, center, b.size * scale, WHITE));
        } else if let Some(s) = world.get::<ui::Slider>(e) {
            let mid = center[1];
            out.push(boxed([r[0], mid - scale, r[2], mid + scale], FACE));
            let span = s.max - s.min;
            let t = if span == 0.0 {
                0.0
            } else {
                ((s.value - s.min) / span).clamp(0.0, 1.0)
            };
            let x = r[0] + t * (r[2] - r[0]);
            let k = (r[3] - r[1]) / 2.0;
            out.push(boxed([x - k / 2.0, r[1], x + k / 2.0, r[3]], KNOB));
        } else if let Some(l) = world.get::<ui::List>(e) {
            for (i, row) in l.rows().iter().enumerate() {
                let top = r[1] + i as f32 * l.h * scale;
                let rr = [r[0], top, r[2], top + l.h * scale];
                out.push(boxed(rr, if i as u32 == l.selected { LIT } else { FACE }));
                out.extend(font::text_sprites(
                    row,
                    [center[0], top + l.h * scale / 2.0],
                    l.size * scale,
                    WHITE,
                ));
            }
        }
        if let Some(f) = world.get::<ui::Field>(e) {
            out.push(boxed(r, FACE));
            let block = font::Block {
                align: noir_core::components::Align::Left,
                ..font::Block::default()
            };
            let hint = f.text.is_empty() && !focused;
            let text = if hint {
                f.hint.clone()
            } else {
                f.visible(focused && (world.frame() / 30).is_multiple_of(2))
            };
            let from = r[0] + 3.0 * scale + font::measure(&text).0 as f32 * f.size * scale / 2.0;
            let color = WHITE.map(|c| if hint { c * 0.4 } else { c });
            out.extend(font::block_sprites(
                &text,
                &block,
                [from, center[1]],
                f.size * scale,
                color,
            ));
        }
        if on.off {
            for s in &mut out {
                for c in &mut s.color[..3] {
                    *c *= 0.25;
                }
            }
        }
        if focused {
            let t = scale;
            for side in [
                [r[0] - t, r[1] - t, r[2] + t, r[1]],
                [r[0] - t, r[3], r[2] + t, r[3] + t],
                [r[0] - t, r[1], r[0], r[3]],
                [r[2], r[1], r[2] + t, r[3]],
            ] {
                out.push(boxed(side, [255; 4]));
            }
        }
    }
    out
}

fn camera2d(world: &World, view: [f32; 2], aspect: f32) -> Camera2d {
    let Some((_, c)) = world
        .query::<noir_core::components::Camera2d>()
        .into_iter()
        .next()
    else {
        return Camera2d {
            center: [view[0] / 2.0, view[1] / 2.0],
            view_size: fit(view, aspect),
        };
    };
    let size = fit(view, aspect).map(|v| v / c.zoom.max(1e-3));
    // Keep the view inside the bounds, or centered on them when it is bigger.
    let clamp = |at: f32, lo: f32, hi: f32, len: f32| {
        if hi <= lo {
            at
        } else if hi - lo <= len {
            (lo + hi) / 2.0
        } else {
            at.clamp(lo + len / 2.0, hi - len / 2.0)
        }
    };
    Camera2d {
        center: [
            clamp(c.x, c.left, c.right, size[0]) + c.ox,
            clamp(c.y, c.top, c.bottom, size[1]) + c.oy,
        ],
        view_size: size,
    }
}

/// The texture of the image at `path`, added to the frame's list if it's new.
fn image_in(images: &mut Vec<PathBuf>, path: PathBuf) -> TextureId {
    let i = images.iter().position(|p| *p == path).unwrap_or_else(|| {
        images.push(path);
        images.len() - 1
    });
    image_texture(i)
}

/// Tile sprites inside the visible rectangle `[left, top, right, bottom]`.
fn tiles(world: &World, view: [f32; 4], dir: &Path, images: &mut Vec<PathBuf>) -> Vec<Sprite> {
    let mut out = Vec::new();
    for (e, t) in world.query::<noir_core::tilemap::Tilemap>() {
        let o = world
            .get::<Position>(e)
            .copied()
            .unwrap_or(Position { x: 0.0, y: 0.0 });
        let texture = (!t.image.is_empty()).then(|| image_in(images, dir.join(&t.image)));
        // Pictures from Tiled can be larger than their tile, and then they reach up and to the right.
        let tiled = t.tiled.as_deref();
        let reach = tiled.map_or(0.0, |m| m.reach() * t.tile);
        let sheets: Vec<(&str, TextureId)> = tiled.map_or(vec![], |m| {
            m.images()
                .iter()
                .map(|file| (file.as_str(), image_in(images, dir.join(file))))
                .collect()
        });
        let range = |origin: f32, lo: f32, hi: f32, n: usize| {
            let first = ((lo - origin) / t.tile).floor().max(0.0) as usize;
            let last = (((hi - origin) / t.tile).ceil().max(0.0) as usize).min(n);
            first..last
        };
        for r in range(o.y, view[1], view[3] + reach, t.rows.len()) {
            let row = &t.rows[r];
            for c in range(o.x, view[0] - reach, view[2], row.len()) {
                if let (Some(m), Some(look)) = (tiled, t.look(r, c)) {
                    let size = look.size.map(|v| v * t.tile);
                    // The room it takes when it's turned.
                    let [wide, high] = if look.turned {
                        [size[1], size[0]]
                    } else {
                        size
                    };
                    let left = o.x + c as f32 * t.tile;
                    let bottom = o.y + (r + 1) as f32 * t.tile;
                    let middle = [left + wide / 2.0, bottom - high / 2.0];
                    let at = [middle[0] - size[0] / 2.0, middle[1] - size[1] / 2.0];
                    let mut tile = Sprite::rect(at, size, linear(m.tint));
                    tile.lit = true;
                    tile.uv = look.uv;
                    tile.angle = if look.turned {
                        std::f32::consts::FRAC_PI_2
                    } else {
                        0.0
                    };
                    let sheet = sheets.iter().find(|(file, _)| *file == look.image);
                    tile.texture = sheet.map(|(_, texture)| *texture);
                    out.push(tile);
                    continue;
                }
                if let Some(color) = t.color(row[c]) {
                    let at = [o.x + c as f32 * t.tile, o.y + r as f32 * t.tile];
                    let mut tile = Sprite::rect(at, [t.tile, t.tile], linear(color));
                    tile.lit = true;
                    if let (Some(texture), Some(cell)) = (texture, t.cell(row[c])) {
                        tile.texture = Some(texture);
                        tile.uv = noir_core::components::Image {
                            file: String::new(),
                            cols: t.cols,
                            rows: t.sheet_rows,
                            cell,
                        }
                        .uv();
                    }
                    out.push(tile);
                }
            }
        }
    }
    out
}

/// A rendering failure, worded so the reader knows what to do next.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderError(pub String);

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for RenderError {}

const NO_ADAPTER_HELP: &str = "no GPU adapter found, not even a software one. \
On Windows, WARP (the software Direct3D 12 driver) ships with Windows; update the \
graphics driver or Windows. On Linux, install Mesa's lavapipe Vulkan driver \
(e.g. `sudo apt install mesa-vulkan-drivers`). To try one backend, set \
WGPU_BACKEND to dx12, vulkan, metal or gl.";

/// A wgpu instance, adapter, device and queue.
pub struct Gpu {
    /// The wgpu instance.
    pub instance: wgpu::Instance,
    /// The GPU in use.
    pub adapter: wgpu::Adapter,
    /// Creates GPU resources.
    pub device: wgpu::Device,
    /// Runs GPU commands.
    pub queue: wgpu::Queue,
    lost: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

/// Instance options; honors `WGPU_BACKEND` and the other `WGPU_*` variables.
pub fn instance() -> wgpu::Instance {
    // shortcut: no display handle, which Windows and X11 don't need; pass one for Wayland/GLES.
    wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env())
}

/// Like [`instance`], but with only the backend that opens fastest here:
/// Vulkan, or Metal on macOS. Asking DX12 and GL too adds about 0.4 s to
/// opening a window on Windows. `WGPU_BACKEND` still wins when it is set.
pub fn fast_instance() -> wgpu::Instance {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
    if std::env::var_os("WGPU_BACKEND").is_none() {
        desc.backends = if cfg!(target_os = "macos") {
            wgpu::Backends::METAL
        } else {
            wgpu::Backends::VULKAN
        };
    }
    wgpu::Instance::new(desc)
}

impl Gpu {
    /// Picks a GPU, falling back to a software adapter (WARP, lavapipe) when
    /// there is no hardware one, as on many CI machines.
    pub fn new(
        instance: wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<Self, RenderError> {
        pollster::block_on(Self::request(instance, surface))
    }

    /// [`Gpu::new`] without blocking, for the browser, where nothing may block.
    pub async fn request(
        instance: wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<Self, RenderError> {
        let mut options = wgpu::RequestAdapterOptions {
            compatible_surface: surface,
            ..Default::default()
        };
        let adapter = match instance.request_adapter(&options).await {
            Ok(a) => a,
            Err(_) => {
                options.force_fallback_adapter = true;
                instance
                    .request_adapter(&options)
                    .await
                    .map_err(|e| RenderError(format!("{NO_ADAPTER_HELP} ({e})")))?
            }
        };
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("noir"),
                required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                    .using_resolution(adapter.limits()),
                ..Default::default()
            })
            .await
            .map_err(|e| {
                RenderError(format!(
                    "the GPU adapter refused to open a device: {e}. \
                         Update the graphics driver, or set WGPU_BACKEND to another backend."
                ))
            })?;
        // A lost device (driver reset, GPU unplugged, `destroy`) is flagged so
        // callers can make a new one; its later errors are expected, not bugs.
        let lost = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = lost.clone();
        device.set_device_lost_callback(move |_, _| {
            flag.store(true, std::sync::atomic::Ordering::Relaxed)
        });
        let flag = lost.clone();
        device.on_uncaptured_error(std::sync::Arc::new(move |e| {
            if !flag.load(std::sync::atomic::Ordering::Relaxed) {
                panic!("wgpu error: {e}");
            }
        }));
        Ok(Gpu {
            instance,
            adapter,
            device,
            queue,
            lost,
        })
    }

    /// Whether the device was lost. Nothing it draws shows up any more;
    /// make a new [`Gpu`] and [`Renderer`].
    pub fn is_lost(&self) -> bool {
        self.lost.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Name and backend of the adapter, for logs.
    pub fn adapter_name(&self) -> String {
        let info = self.adapter.get_info();
        format!("{} ({:?})", info.name, info.backend)
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Instance {
    pos: [f32; 2],
    size: [f32; 2],
    color: [f32; 4],
    uv: [f32; 4],
    angle: f32,
    lit: f32,
}

/// Draws [`Frame`]s with one instanced draw call per run of sprites that
/// share a texture.
pub struct Renderer {
    pipeline: wgpu::RenderPipeline,
    quads: quads::QuadPass,
    camera_buffer: wgpu::Buffer,
    camera_group: wgpu::BindGroup,
    /// A row for each 2D light, with what stops it in each direction.
    shadows: wgpu::Texture,
    texture_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    white: wgpu::BindGroup,
    /// The font sheet on its own, for when the atlas has no room for it.
    font: wgpu::BindGroup,
    textures: Vec<wgpu::BindGroup>,
    format: wgpu::TextureFormat,
    /// Made on the first frame with 3D content.
    meshes: Option<mesh::MeshPass>,
    /// Made when a 3D scene first asks for post effects.
    post: Option<post::PostPass>,
    /// Image files read so far, by path.
    images: HashMap<PathBuf, LoadedImage>,
    /// Every image that fits, plus a white texel for plain sprites, in one
    /// texture, so sprites draw in few batches whatever their order.
    atlas: Atlas,
    letters: letters::Letters,
    /// For letters that are drawn from a picture of another size.
    smooth: wgpu::Sampler,
    /// For a game in a window: what gets things ready while it plays.
    ahead: Option<Ahead>,
    /// Whether a frame has been drawn.
    began: bool,
    /// How many pixels of images the atlas has made room for.
    expected: u64,
    batches_drawn: usize,
    /// Last frame's sprite binds and instance data, kept so each frame reuses the memory.
    scratch: (Vec<Bind>, Vec<Instance>),
    instances: wgpu::Buffer,
    capacity: u64,
}

/// What a game in a window has besides.
struct Ahead {
    /// For jobs that need the graphics card. With OpenGL only one thread can use that at a time,
    /// so there they are done at once.
    gpu: Queue,
    meshes: Option<Coming<mesh::MeshPass>>,
    post: Option<Coming<post::PostPass>>,
    /// How many pixels all the game's images have.
    pixels: Slot<u64>,
    workers: Workers,
}

/// Something large that is being made. Whoever needs it first may also make it.
struct Coming<T> {
    slot: Slot<std::sync::Mutex<Option<T>>>,
    make: std::sync::Arc<Make<T>>,
}

#[cfg(not(target_arch = "wasm32"))]
type Make<T> = dyn Fn() -> T + Send + Sync;
#[cfg(target_arch = "wasm32")]
type Make<T> = dyn Fn() -> T;

#[cfg(not(target_arch = "wasm32"))]
trait Movable: Send + Sync {}
#[cfg(not(target_arch = "wasm32"))]
impl<T: Send + Sync> Movable for T {}
/// In a browser nothing goes to another thread.
#[cfg(target_arch = "wasm32")]
trait Movable {}
#[cfg(target_arch = "wasm32")]
impl<T> Movable for T {}

impl<T: Movable + 'static> Coming<T> {
    fn new(jobs: &Queue, make: impl Fn() -> T + Movable + 'static) -> Coming<T> {
        let coming = Coming {
            slot: Slot::default(),
            make: std::sync::Arc::new(make),
        };
        let (slot, make) = (coming.slot.clone(), coming.make.clone());
        jobs.later(Box::new(move || {
            slot.get_or_init(|| std::sync::Mutex::new(Some(make())));
        }));
        coming
    }

    fn take(self) -> Option<T> {
        let made = self
            .slot
            .get_or_init(|| std::sync::Mutex::new(Some((self.make)())));
        made.lock().ok()?.take()
    }
}

/// Width, height and RGBA pixels, or why the file could not be read.
type Pixels = Result<(u32, u32, Vec<u8>), String>;

struct LoadedImage {
    /// The file's modified time when it was read, so an edited file is read again.
    modified: Option<std::time::SystemTime>,
    pixels: Slot<Pixels>,
    /// Whether a frame has asked for it, and whether it is on the graphics card.
    asked: bool,
    placed: bool,
    /// Its own texture, for an image the atlas has no room for.
    own: Option<wgpu::BindGroup>,
}

impl LoadedImage {
    fn new(modified: Option<std::time::SystemTime>) -> LoadedImage {
        LoadedImage {
            modified,
            pixels: Slot::default(),
            asked: false,
            placed: false,
            own: None,
        }
    }

    /// Its pixels, once it is on the graphics card.
    fn shown(&self) -> Option<&(u32, u32, Vec<u8>)> {
        self.pixels.get().filter(|_| self.placed)?.as_ref().ok()
    }
}

fn read_image(path: &Path) -> Pixels {
    let bytes = noir_core::files::read(path).map_err(|e| e.to_string())?;
    decode_png(&bytes).map_err(|e| e.0)
}

/// How wide and high a PNG file says it is.
fn image_size(path: &Path) -> Option<[u32; 2]> {
    use std::io::Read;
    let mut head = [0; 24];
    match noir_core::files::find(noir_core::files::built_in(), path) {
        Some(bytes) => head.copy_from_slice(bytes.get(..24)?),
        None => std::fs::File::open(path).ok()?.read_exact(&mut head).ok()?,
    }
    let number = |at: usize| Some(u32::from_be_bytes(head[at..at + 4].try_into().ok()?));
    Some([number(16)?, number(20)?])
}

struct Atlas {
    group: wgpu::BindGroup,
    texture: wgpu::Texture,
    side: u32,
    /// The room that is left.
    room: Vec<Shelf>,
    /// Each packed image's `[left, top, right, bottom]`, in pixels.
    rects: HashMap<PathBuf, [f32; 4]>,
    /// The white texel's center, as a zero-size rectangle; `None` if a
    /// full atlas had no room for it.
    white: Option<[f32; 4]>,
    /// The same for a clear texel.
    clear: Option<[f32; 4]>,
    /// The font sheet's rectangle; `None` if a full atlas had no room.
    font: Option<[f32; 4]>,
}

/// How an image is drawn, and its rectangle if it's in the atlas.
type Place = (Bind, Option<[f32; 4]>);

/// Which texture a sprite draws with; sprites in a row with the same one
/// draw in one batch.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Bind {
    Atlas,
    /// The plain white texture, when the atlas is full.
    White,
    /// The font sheet's own texture, when the atlas is full.
    Font,
    /// A page of letters, with sharp or smooth pixels.
    Letters(usize, bool),
    /// An image too big for the atlas: `frame.images[i]`.
    Own(usize),
    /// A texture from [`Renderer::create_texture`].
    Texture(usize),
}

/// Fills a square with rows of boxes, left to right and top to bottom.
#[derive(Debug, Clone, Copy)]
struct Shelf {
    /// The square's top-left corner, and how wide and high it is.
    from: [u32; 2],
    side: u32,
    /// Where the next box goes, from that corner.
    x: u32,
    y: u32,
    /// Height of the row being filled.
    row: u32,
}

impl Shelf {
    fn new(from: [u32; 2], side: u32) -> Shelf {
        let (x, y, row) = (0, 0, 0);
        Shelf {
            from,
            side,
            x,
            y,
            row,
        }
    }

    /// The top-left corner of a new `w` by `h` box, or `None` if it doesn't fit.
    fn add(&mut self, [w, h]: [u32; 2]) -> Option<[u32; 2]> {
        let (mut x, mut y, mut row) = (self.x, self.y, self.row);
        if x + w > self.side {
            (x, y, row) = (0, y + row, 0);
        }
        // Nothing changes for a box that doesn't fit, so that smaller ones still do.
        if w > self.side || y + h > self.side {
            return None;
        }
        (self.x, self.y, self.row) = (x + w, y, row.max(h));
        Some([self.from[0] + x, self.from[1] + y])
    }
}

/// Packs boxes of `sizes` into a `side` x `side` square, tallest first.
/// Gives each box's top-left corner, or `None` where it didn't fit, and the
/// room left over.
fn pack(sizes: &[[u32; 2]], side: u32) -> (Vec<Option<[u32; 2]>>, Shelf) {
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(sizes[i][1]));
    let mut out = vec![None; sizes.len()];
    let mut shelf = Shelf::new([0, 0], side);
    for i in order {
        out[i] = shelf.add(sizes[i]);
    }
    (out, shelf)
}

/// The image with a one-pixel border copied from its edge.
fn bordered(w: u32, h: u32, src: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(((w + 2) * (h + 2) * 4) as usize);
    let row = (w * 4) as usize;
    for y in 0..h + 2 {
        let y = y.saturating_sub(1).min(h - 1) as usize;
        let line = &src[y * row..(y + 1) * row];
        out.extend_from_slice(&line[..4]);
        out.extend_from_slice(line);
        out.extend_from_slice(&line[row - 4..]);
    }
    out
}

impl Atlas {
    /// Packs `images` (path, width, height, RGBA) and a white texel into the
    /// smallest square that holds them all, up to `max_side`. Each image gets a one-pixel border copied from its edge,
    /// so nearest sampling at a sprite's edge never picks up a neighbour.
    /// Returns the atlas and the images that didn't fit.
    fn build<'a>(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        images: &[(&'a PathBuf, u32, u32, &[u8])],
        max_side: u32,
    ) -> (Atlas, Vec<&'a PathBuf>) {
        const WHITE: [u8; 4] = [255; 4];
        let (fw, fh, font_px) = font::sheet();
        let mut sizes: Vec<[u32; 2]> = images.iter().map(|(_, w, h, _)| [w + 2, h + 2]).collect();
        sizes.push([fw + 2, fh + 2]);
        sizes.extend([[3, 3]; 2]);
        let mut side = 64;
        let (mut spots, mut shelf) = pack(&sizes, side);
        while spots.iter().any(Option::is_none) && side < max_side {
            side = (side * 2).min(max_side);
            (spots, shelf) = pack(&sizes, side);
        }
        let mut pixels = vec![0u8; (side * side * 4) as usize];
        let mut blit = |[x, y]: [u32; 2], w: u32, h: u32, src: &[u8]| {
            let row = ((w + 2) * 4) as usize;
            for (line, y) in bordered(w, h, src).chunks_exact(row).zip(y..) {
                let d = ((y * side + x) * 4) as usize;
                pixels[d..d + row].copy_from_slice(line);
            }
        };
        let mut rects = HashMap::new();
        let mut left = Vec::new();
        for (spot, (path, w, h, src)) in spots.iter().zip(images) {
            match spot {
                Some(at) => {
                    blit(*at, *w, *h, src);
                    rects.insert((*path).clone(), Atlas::rect(*at, *w, *h));
                }
                None => left.push(*path),
            }
        }
        let font = spots[images.len()].map(|at| {
            blit(at, fw, fh, &font_px);
            Atlas::rect(at, fw, fh)
        });
        let mut texel = |i: usize, color: [u8; 4]| {
            let at = spots[images.len() + i]?;
            blit(at, 1, 1, &color);
            let [x, y] = at.map(|v| v as f32 + 1.5);
            Some([x, y, x, y])
        };
        let (white, clear) = (texel(1, WHITE), texel(2, [0; 4]));
        let texture = sprite_texture(device, queue, side, side, &pixels);
        (
            Atlas {
                group: bind_texture(device, layout, sampler, &texture),
                texture,
                side,
                room: vec![shelf],
                rects,
                white,
                clear,
                font,
            },
            left,
        )
    }

    /// Adds one image to the room left over; `false` if there isn't enough. The atlas doubles up
    /// to `max_side` for it. The graphics card copies what is there already, so that takes no time
    /// from the game.
    fn add(
        &mut self,
        make: letters::Maker,
        path: &Path,
        (w, h, src): (u32, u32, &[u8]),
        max_side: u32,
    ) -> bool {
        let size = [w + 2, h + 2];
        if size.iter().any(|v| *v > max_side) {
            return false;
        }
        let mut at = self.room.iter_mut().find_map(|r| r.add(size));
        let old = self.side;
        while at.is_none() && self.side * 2 <= max_side {
            let new = self.double();
            at = self.room[new..].iter_mut().find_map(|r| r.add(size));
        }
        if self.side > old {
            self.grow(make, old);
        }
        let Some(at) = at else {
            return false;
        };
        write_part(make.queue, &self.texture, at, size, &bordered(w, h, src));
        self.rects.insert(path.to_path_buf(), Atlas::rect(at, w, h));
        true
    }

    /// Makes room for this many more pixels, up to `max_side`.
    fn expect(&mut self, make: letters::Maker, pixels: u64, max_side: u32) {
        let old = self.side;
        // Packing leaves some gaps.
        let needed = u64::from(old).pow(2) + pixels / 4 * 5;
        while u64::from(self.side).pow(2) < needed && self.side * 2 <= max_side {
            self.double();
        }
        if self.side > old {
            self.grow(make, old);
        }
    }

    /// Twice as wide and high, with three new squares of room. Says where in `room` they begin.
    fn double(&mut self) -> usize {
        let (s, new) = (self.side, self.room.len());
        let squares = [[s, 0], [0, s], [s, s]].map(|from| Shelf::new(from, s));
        self.room.extend(squares);
        self.side = s * 2;
        new
    }

    /// Moves everything to a texture as large as `side` is now; it was `old` before.
    fn grow(&mut self, make: letters::Maker, old: u32) {
        let new = blank_texture(make.device, [self.side; 2]);
        let mut encoder = make.device.create_command_encoder(&Default::default());
        let all = wgpu::Extent3d {
            width: old,
            height: old,
            depth_or_array_layers: 1,
        };
        encoder.copy_texture_to_texture(self.texture.as_image_copy(), new.as_image_copy(), all);
        // Now, because images that are written later in this frame go to the new one.
        make.queue.submit([encoder.finish()]);
        self.group = bind_texture(make.device, make.layout, make.samplers[0], &new);
        self.texture = new;
    }

    /// Where an image packed at `at` is, inside its border.
    fn rect(at: [u32; 2], w: u32, h: u32) -> [f32; 4] {
        let [x, y] = at.map(|v| v as f32 + 1.0);
        [x, y, x + w as f32, y + h as f32]
    }

    /// `uv` within an image, moved to where that image sits in the atlas.
    fn remap(&self, rect: [f32; 4], uv: [f32; 4]) -> [f32; 4] {
        let rect = rect.map(|v| v / self.side as f32);
        let (w, h) = (rect[2] - rect[0], rect[3] - rect[1]);
        [
            rect[0] + uv[0] * w,
            rect[1] + uv[1] * h,
            rect[0] + uv[2] * w,
            rect[1] + uv[3] * h,
        ]
    }
}

impl Renderer {
    /// Builds the sprite pipeline for render targets of `format`.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sprite.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("sprite.wgsl").into()),
        });
        let camera_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("camera"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sprite texture"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sprite"),
            bind_group_layouts: &[Some(&camera_layout), Some(&texture_layout)],
            immediate_size: 0,
        });
        let attributes = wgpu::vertex_attr_array![
            0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Float32x4, 4 => Float32, 5 => Float32
        ];
        let pipeline = sprite_pipeline(
            device,
            &shader,
            &layout,
            "vs_main",
            wgpu::VertexBufferLayout {
                array_stride: size_of::<Instance>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &attributes,
            },
            format,
        );
        let groups = [&camera_layout, &texture_layout];
        let quads = quads::QuadPass::new(device, queue, &shader, groups, format);
        let camera_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("camera"),
            size: size_of::<Globals2d>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shadows = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("2D shadows"),
            size: wgpu::Extent3d {
                width: shadow2d::STEPS as u32,
                height: MAX_LIGHTS_2D as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let shadow_view = shadows.create_view(&Default::default());
        let camera_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("camera"),
            layout: &camera_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: camera_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&shadow_view),
                },
            ],
        });
        // Nearest filtering keeps pixel art crisp.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sprite"),
            ..Default::default()
        });
        let smooth = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("smooth letters"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let capacity = 256;
        let (atlas, _) = Atlas::build(device, queue, &texture_layout, &sampler, &[], 1024);
        let (fw, fh, font_px) = font::sheet();
        let font = texture_group(device, queue, &texture_layout, &sampler, fw, fh, &font_px);
        Renderer {
            atlas,
            letters: Default::default(),
            smooth,
            ahead: None,
            began: false,
            expected: 0,
            batches_drawn: 0,
            scratch: Default::default(),
            pipeline,
            quads,
            camera_buffer,
            camera_group,
            shadows,
            white: texture_group(device, queue, &texture_layout, &sampler, 1, 1, &[255; 4]),
            font,
            texture_layout,
            sampler,
            textures: Vec::new(),
            format,
            meshes: None,
            post: None,
            images: HashMap::new(),
            instances: instance_buffer(device, capacity * size_of::<Instance>() as u64),
            capacity,
        }
    }

    /// For a game in a window: no frame waits for something new. Other threads read the fonts,
    /// images and models in the game's folder `dir` and compile its shaders, before they are
    /// needed. What still comes too late shows a few frames later. When letters change their
    /// size, a frame may draw them from a picture of another size, a little softer.
    ///
    /// The first frame is complete. In a browser and with OpenGL, some or all of this happens
    /// before this function returns.
    pub fn hurry(&mut self, gpu: &Gpu, dir: Option<&Path>) {
        let found = dir.map(ahead::Found::in_folder).unwrap_or_default();
        let workers = Workers::start();
        let one_thread = gpu.adapter.get_info().backend == wgpu::Backend::Gl;
        let jobs = match one_thread {
            true => Queue::at_once(),
            false => workers.queue.clone(),
        };
        let (mut meshes, mut post) = (None, None);
        if found.space {
            let (device, queue, format) = (gpu.device.clone(), gpu.queue.clone(), self.format);
            let (next, models, hdr) = (jobs.clone(), found.models, found.post);
            meshes = Some(Coming::new(&jobs, move || {
                let mut pass = mesh::MeshPass::new(&device, &queue, format);
                pass.prepare(&next, &models, hdr);
                pass
            }));
            if hdr {
                let device = gpu.device.clone();
                let make = move || post::PostPass::new(&device, format);
                post = Some(Coming::new(&jobs, make));
            }
        }
        for path in found.fonts {
            workers
                .queue
                .later(Box::new(move || drop(ttf::load(&path))));
        }
        let (pixels, images) = (Slot::default(), found.images.clone());
        let count = pixels.clone();
        workers.queue.now(Box::new(move || {
            let sizes = images.iter().filter_map(|p| image_size(p));
            let all = sizes.map(|[w, h]| u64::from(w) * u64::from(h)).sum();
            let _ = count.set(all);
        }));
        let budget = Budget::new();
        for path in found.images {
            let img = LoadedImage::new(noir_core::files::modified(&path));
            let (pixels, budget) = (img.pixels.clone(), budget.clone());
            self.images.insert(path.clone(), img);
            workers.queue.later(Box::new(move || {
                let large = image_size(&path);
                if large.is_some_and(|[w, h]| budget.take(u64::from(w) * u64::from(h) * 4)) {
                    pixels.get_or_init(|| read_image(&path));
                }
            }));
        }
        self.ahead = Some(Ahead {
            gpu: jobs,
            meshes,
            post,
            pixels,
            workers,
        });
    }

    /// Ends what [`Renderer::hurry`] started. A program that ends without dropping this has to
    /// call it, because graphics drivers don't like to be used while they are unloaded.
    pub fn rest(&mut self) {
        self.ahead = None;
    }

    /// Uploads an sRGB RGBA8 image (`width * height * 4` bytes) for sprites.
    ///
    /// # Panics
    /// If `rgba` has the wrong length.
    pub fn create_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> TextureId {
        let group = texture_group(
            device,
            queue,
            &self.texture_layout,
            &self.sampler,
            width,
            height,
            rgba,
        );
        self.textures.push(group);
        TextureId(self.textures.len() - 1)
    }

    /// Records a render pass that clears `target` and draws `frame` into it.
    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        frame: &Frame,
    ) {
        let mut g = Globals2d {
            clip: frame.camera.to_clip(),
            ambient: [1.0, 0.0, 0.0, 0.0],
            lights: [[0.0; 8]; MAX_LIGHTS_2D],
        };
        if let Some(l) = &frame.lights2d {
            let n = l.lights.len().min(MAX_LIGHTS_2D);
            g.ambient = [l.ambient, n as f32, 1.0, 0.0];
            for (slot, (at, r, c)) in g.lights.iter_mut().zip(&l.lights) {
                let shaded = f32::from(u8::from(!l.shadows.is_empty()));
                *slot = [at[0], at[1], *r, shaded, c[0], c[1], c[2], 0.0];
            }
            let rows = l.shadows.len() / shadow2d::STEPS;
            if rows > 0 {
                queue.write_texture(
                    self.shadows.as_image_copy(),
                    bytemuck::cast_slice(&l.shadows),
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(shadow2d::STEPS as u32 * 16),
                        rows_per_image: None,
                    },
                    wgpu::Extent3d {
                        width: shadow2d::STEPS as u32,
                        height: rows as u32,
                        depth_or_array_layers: 1,
                    },
                );
            }
        }
        queue.write_buffer(&self.camera_buffer, 0, bytemuck::bytes_of(&g));
        self.load_images(device, queue, &frame.images);
        let make = letters::Maker {
            device,
            queue,
            layout: &self.texture_layout,
            samplers: [&self.sampler, &self.smooth],
        };
        let letters = self
            .letters
            .places(make, &frame.glyphs, self.ahead.is_some());
        let (mut binds, mut data) = std::mem::take(&mut self.scratch);
        binds.clear();
        data.clear();
        // Where each of the frame's images is, found once for all its sprites.
        let places: Vec<_> = (0..frame.images.len())
            .map(|i| self.place(frame, i))
            .collect();
        for s in &frame.sprites {
            let glyph = s
                .texture
                .and_then(|t| letters.get(t.0.wrapping_sub(ttf::GLYPH_BASE)));
            let (mut pos, mut size) = (s.pos, s.size);
            let (bind, uv) = match glyph {
                Some(Some(spot)) => {
                    (pos, size) = spot.fit(pos, size);
                    (Bind::Letters(spot.page, spot.smooth), spot.uv)
                }
                Some(None) => self.plain(),
                None => self.bind(&places, s.texture, s.uv),
            };
            binds.push(bind);
            data.push(Instance {
                pos,
                size,
                color: s.color,
                uv,
                angle: s.angle,
                lit: f32::from(u8::from(s.lit)),
            });
        }
        let needed = data.len() as u64;
        if needed > self.capacity {
            self.capacity = needed.next_power_of_two();
            self.instances = instance_buffer(device, self.capacity * size_of::<Instance>() as u64);
        }
        if !data.is_empty() {
            queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(&data));
        }

        let (looks, rects): (Vec<Bind>, Vec<[f32; 4]>) = frame
            .quads
            .looks
            .iter()
            .map(|(texture, uv)| self.bind(&places, *texture, *uv))
            .unzip();
        self.quads.upload(device, queue, &frame.quads.list, rects);

        let [r, g, b, a] = frame.clear.map(f64::from);
        let mut load = wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a });
        if let Some(f3) = &frame.scene3d {
            let format = self.format;
            // The first frame is complete, and so is each one when there are no threads.
            let later = self.ahead.as_ref().map(|a| a.gpu.clone());
            let later = later.filter(|q| self.began && !q.waits());
            let later = later.as_ref();
            let ahead = &mut self.ahead;
            let meshes = self.meshes.get_or_insert_with(|| {
                let coming = ahead.as_mut().and_then(|a| a.meshes.take());
                let made = coming.and_then(Coming::take);
                made.unwrap_or_else(|| mesh::MeshPass::new(device, queue, format))
            });
            match &f3.post {
                Some(settings) => {
                    let size = target.texture().size();
                    let post = self.post.get_or_insert_with(|| {
                        let coming = ahead.as_mut().and_then(|a| a.post.take());
                        let made = coming.and_then(Coming::take);
                        made.unwrap_or_else(|| post::PostPass::new(device, format))
                    });
                    let t = post.targets(device, [size.width, size.height]);
                    meshes.draw(
                        device,
                        queue,
                        encoder,
                        &t.msaa,
                        Some(&t.hdr),
                        frame.clear,
                        f3,
                        later,
                    );
                    post.finish(queue, encoder, target, settings);
                }
                None => meshes.draw(device, queue, encoder, target, None, frame.clear, f3, later),
            }
            // Sprites then draw over the 3D image as a HUD.
            load = wgpu::LoadOp::Load;
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("sprites"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, &self.camera_group, &[]);
        let group = |bind| match bind {
            Bind::Atlas => &self.atlas.group,
            Bind::White => &self.white,
            Bind::Font => &self.font,
            Bind::Letters(page, smooth) => self.letters.group(page, smooth),
            Bind::Own(i) => self.images[&frame.images[i]]
                .own
                .as_ref()
                .unwrap_or(&self.white),
            Bind::Texture(i) => &self.textures[i],
        };
        // The scene's sprites draw between the sprites under and over them.
        let (under, over) = binds.split_at(frame.quads.at.min(binds.len()));
        let middle = under.len() as u32;
        let scene = if frame.quads.list.is_empty() {
            Vec::new()
        } else {
            frame.quads.runs(&looks)
        };
        let mut drawn = 0;
        for (runs, first, quads) in [
            (batches(under.iter().copied()), 0, false),
            (scene, 0, true),
            (batches(over.iter().copied()), middle, false),
        ] {
            if runs.is_empty() {
                continue;
            }
            if quads {
                pass.set_pipeline(&self.quads.pipeline);
                pass.set_vertex_buffer(0, self.quads.buffer.slice(..));
                pass.set_bind_group(2, &self.quads.table, &[]);
            } else {
                pass.set_pipeline(&self.pipeline);
                pass.set_vertex_buffer(0, self.instances.slice(..));
            }
            drawn += runs.len();
            for (bind, range) in runs {
                pass.set_bind_group(1, group(bind), &[]);
                pass.draw(0..4, first + range.start..first + range.end);
            }
        }
        drop(pass);
        self.batches_drawn = drawn;
        self.began = true;
        self.scratch = (binds, data);
    }

    /// How many sprite batches (draw calls) the last frame took.
    pub fn sprite_batches(&self) -> usize {
        self.batches_drawn
    }

    /// Reads new or edited image files. New ones go into the room the atlas has left. Only an
    /// edited one makes a new atlas.
    fn load_images(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, paths: &[PathBuf]) {
        /// How many bytes of new images a frame sends to the graphics card, give or take one.
        const PER_FRAME: usize = 16 << 20;
        let later = self.ahead.as_ref().map(|a| &a.workers.queue);
        let later = later.filter(|q| self.began && !q.waits());
        let first = !self.images.values().any(|i| i.placed);
        let max_side = device.limits().max_texture_dimension_2d.min(4096);
        // Growing later could take the graphics card a while, so it happens early in the game.
        let pixels = self.ahead.as_ref().and_then(|a| a.pixels.get().copied());
        if let Some(pixels) = pixels.filter(|p| self.began && *p != self.expected) {
            self.expected = pixels;
            let make = letters::Maker {
                device,
                queue,
                layout: &self.texture_layout,
                samplers: [&self.sampler, &self.smooth],
            };
            self.atlas.expect(make, pixels, max_side);
        }
        let (mut new, mut edited, mut sent) = (Vec::new(), false, 0);
        for path in paths {
            // shortcut: one file stat per image per frame; fine for dozens of images, cache by folder if games use thousands.
            let modified = noir_core::files::modified(path);
            let had = self.images.get(path).map(|i| (i.modified, i.placed));
            let changed = had.is_some_and(|(at, placed)| at != modified && placed);
            if had.is_none_or(|(at, _)| at != modified) {
                self.images.insert(path.clone(), LoadedImage::new(modified));
            }
            let img = self.images.get_mut(path).expect("just added");
            if img.placed {
                continue;
            }
            edited |= changed;
            if let Some(jobs) = later.filter(|_| !changed) {
                if img.pixels.get().is_none() {
                    if !std::mem::replace(&mut img.asked, true) {
                        let (pixels, path) = (img.pixels.clone(), path.clone());
                        jobs.now(Box::new(move || {
                            pixels.get_or_init(|| read_image(&path));
                        }));
                    }
                    continue;
                }
                if sent > PER_FRAME {
                    continue;
                }
            }
            match img.pixels.get_or_init(|| read_image(path)) {
                Ok((_, _, px)) => sent += px.len(),
                Err(e) => eprintln!(
                    "cannot draw image `{}`: {e}. Drawing a plain sprite instead.",
                    path.display()
                ),
            }
            img.placed = true;
            new.push(path.clone());
        }
        if new.is_empty() {
            return;
        }
        let left = if first && self.expected == 0 || edited {
            // Sorted, they take less room than one by one.
            let packed: Vec<(&PathBuf, u32, u32, &[u8])> = self
                .images
                .iter()
                .filter_map(|(p, img)| img.shown().map(|(w, h, px)| (p, *w, *h, &px[..])))
                .collect();
            let (layout, sampler) = (&self.texture_layout, &self.sampler);
            let (atlas, left) = Atlas::build(device, queue, layout, sampler, &packed, max_side);
            let left: Vec<PathBuf> = left.into_iter().cloned().collect();
            self.atlas = atlas;
            for img in self.images.values_mut() {
                img.own = None;
            }
            left
        } else {
            let make = letters::Maker {
                device,
                queue,
                layout: &self.texture_layout,
                samplers: [&self.sampler, &self.smooth],
            };
            let atlas = &mut self.atlas;
            new.retain(|path| match self.images[path].shown() {
                Some((w, h, px)) => !atlas.add(make, path, (*w, *h, px), max_side),
                None => false,
            });
            new
        };
        for path in left {
            let img = self.images.get_mut(&path).expect("listed");
            let (w, h, px) = img.shown().expect("packed only loaded images");
            let own = texture_group(
                device,
                queue,
                &self.texture_layout,
                &self.sampler,
                *w,
                *h,
                px,
            );
            img.own = Some(own);
        }
    }

    /// How `frame.images[i]` is drawn, and its rectangle if it's in the
    /// atlas. `None` if the file couldn't be read. One that is on its way is clear.
    fn place(&self, frame: &Frame, i: usize) -> Option<Place> {
        let path = &frame.images[i];
        if let Some(rect) = self.atlas.rects.get(path) {
            return Some((Bind::Atlas, Some(*rect)));
        }
        let img = self.images.get(path)?;
        if !img.placed {
            return Some((Bind::Atlas, Some(self.atlas.clear?)));
        }
        let own = img.own.is_some();
        own.then_some((Bind::Own(i), None))
    }

    /// A sprite in one color.
    fn plain(&self) -> (Bind, [f32; 4]) {
        match self.atlas.white {
            Some(w) => (Bind::Atlas, w.map(|v| v / self.atlas.side as f32)),
            None => (Bind::White, [0.0, 0.0, 1.0, 1.0]),
        }
    }

    /// The texture a sprite draws with and its uv in that texture.
    fn bind(
        &self,
        places: &[Option<Place>],
        texture: Option<TextureId>,
        uv: [f32; 4],
    ) -> (Bind, [f32; 4]) {
        match texture {
            None => self.plain(),
            Some(font::FONT_TEXTURE) => match self.atlas.font {
                Some(rect) => (Bind::Atlas, self.atlas.remap(rect, uv)),
                None => (Bind::Font, uv),
            },
            Some(t) if t.0 >= IMAGE_BASE => {
                match places[t.0 - IMAGE_BASE] {
                    Some((bind, Some(rect))) => (bind, self.atlas.remap(rect, uv)),
                    Some((bind, None)) => (bind, uv),
                    // The file could not be read: a plain sprite.
                    None => self.plain(),
                }
            }
            Some(t) => (Bind::Texture(t.0), uv),
        }
    }
}

/// Splits a list into runs of equal keys, keeping order.
fn batches<K: PartialEq + Copy>(
    keys: impl IntoIterator<Item = K>,
) -> Vec<(K, std::ops::Range<u32>)> {
    let mut out: Vec<(K, std::ops::Range<u32>)> = Vec::new();
    for (i, k) in keys.into_iter().enumerate() {
        let i = i as u32;
        match out.last_mut() {
            Some((t, range)) if *t == k => range.end = i + 1,
            _ => out.push((k, i..i + 1)),
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn texture_group(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> wgpu::BindGroup {
    let texture = sprite_texture(device, queue, width, height, rgba);
    bind_texture(device, layout, sampler, &texture)
}

fn sprite_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> wgpu::Texture {
    assert_eq!(rgba.len(), (width * height * 4) as usize, "texture size");
    let texture = blank_texture(device, [width, height]);
    write_part(queue, &texture, [0, 0], [width, height], rgba);
    texture
}

/// A texture that is clear so far.
fn blank_texture(device: &wgpu::Device, [width, height]: [u32; 2]) -> wgpu::Texture {
    use wgpu::TextureUsages as Use;
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("sprite"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        // wgpu clears one that can be drawn into much faster.
        usage: Use::TEXTURE_BINDING | Use::COPY_DST | Use::COPY_SRC | Use::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

/// Writes a rectangle of a texture.
fn write_part(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    [x, y]: [u32; 2],
    [width, height]: [u32; 2],
    rgba: &[u8],
) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            origin: wgpu::Origin3d { x, y, z: 0 },
            ..texture.as_image_copy()
        },
        rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
}

fn bind_texture(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    texture: &wgpu::Texture,
) -> wgpu::BindGroup {
    let view = texture.create_view(&Default::default());
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("sprite texture"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

/// A pipeline that draws one quad per instance with `sprite.wgsl`.
fn sprite_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
    vertex: &str,
    instances: wgpu::VertexBufferLayout,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(vertex),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(vertex),
            compilation_options: Default::default(),
            buffers: &[Some(instances)],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn instance_buffer(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("sprite instances"),
        size,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// What [`Offscreen`] returns once the GPU is lost.
const LOST: &str = "the GPU device was lost (driver reset or GPU removed); call `recover` to start over on a new one";

/// Renders frames into a texture with no window and reads the pixels back.
pub struct Offscreen {
    /// The GPU it renders on.
    pub gpu: Gpu,
    /// The renderer, with its loaded images and meshes.
    pub renderer: Renderer,
    width: u32,
    height: u32,
    target: wgpu::Texture,
    readback: wgpu::Buffer,
    padded_row: u32,
}

impl Offscreen {
    /// An offscreen target of `width` by `height` pixels.
    pub fn new(width: u32, height: u32) -> Result<Self, RenderError> {
        let gpu = Gpu::new(instance(), None)?;
        let renderer = Renderer::new(&gpu.device, &gpu.queue, OFFSCREEN_FORMAT);
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("offscreen"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: OFFSCREEN_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let padded_row = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let readback = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: u64::from(padded_row) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Ok(Offscreen {
            gpu,
            renderer,
            width,
            height,
            target,
            readback,
            padded_row,
        })
    }

    /// Draws `frame` and waits for the GPU to finish, without reading the
    /// pixels back. For timing.
    pub fn draw(&mut self, frame: &Frame) -> Result<(), RenderError> {
        if self.gpu.is_lost() {
            return Err(RenderError(LOST.into()));
        }
        let Gpu { device, queue, .. } = &self.gpu;
        let view = self.target.create_view(&Default::default());
        let mut encoder = device.create_command_encoder(&Default::default());
        self.renderer
            .draw(device, queue, &mut encoder, &view, frame);
        queue.submit([encoder.finish()]);
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .map(drop)
            .map_err(|e| {
                RenderError(format!(
                    "the GPU stopped responding: {e}. Update the graphics driver."
                ))
            })
    }

    /// Draws `frame` and returns its pixels as tightly packed sRGB RGBA8.
    pub fn render(&mut self, frame: &Frame) -> Result<Vec<u8>, RenderError> {
        if self.gpu.is_lost() {
            return Err(RenderError(LOST.into()));
        }
        let Gpu { device, queue, .. } = &self.gpu;
        let view = self.target.create_view(&Default::default());
        let mut encoder = device.create_command_encoder(&Default::default());
        self.renderer
            .draw(device, queue, &mut encoder, &view, frame);
        encoder.copy_texture_to_buffer(
            self.target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.padded_row),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([encoder.finish()]);

        let (tx, rx) = std::sync::mpsc::channel();
        self.readback
            .map_async(wgpu::MapMode::Read, .., move |r| drop(tx.send(r)));
        let gpu_err = |e: &dyn fmt::Display| {
            RenderError(format!(
                "reading the frame back from the GPU failed: {e}. \
                 Update the graphics driver, or set WGPU_BACKEND to another backend."
            ))
        };
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| gpu_err(&e))?;
        if self.gpu.is_lost() {
            return Err(RenderError(LOST.into()));
        }
        rx.recv()
            .map_err(|e| gpu_err(&e))?
            .map_err(|e| gpu_err(&e))?;

        let row = (self.width * 4) as usize;
        let mut pixels = Vec::with_capacity(row * self.height as usize);
        {
            let mapped = self
                .readback
                .get_mapped_range(..)
                .map_err(|e| gpu_err(&e))?;
            for chunk in mapped.chunks(self.padded_row as usize) {
                pixels.extend_from_slice(&chunk[..row]);
            }
        }
        self.readback.unmap();
        Ok(pixels)
    }

    /// What it draws into.
    pub fn target(&self) -> &wgpu::Texture {
        &self.target
    }

    /// Width and height in pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// After the GPU is lost, starts over on a new device. Images and
    /// meshes load again on the next frame.
    pub fn recover(&mut self) -> Result<(), RenderError> {
        *self = Offscreen::new(self.width, self.height)?;
        Ok(())
    }
}

/// Writes tightly packed RGBA8 pixels as a PNG file.
pub fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), RenderError> {
    let err = |e: &dyn fmt::Display| {
        RenderError(format!(
            "cannot write screenshot `{}`: {e}. Check the folder exists and is writable.",
            path.display()
        ))
    };
    let file = std::fs::File::create(path).map_err(|e| err(&e))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let mut writer = encoder.write_header().map_err(|e| err(&e))?;
    writer.write_image_data(rgba).map_err(|e| err(&e))?;
    writer.finish().map_err(|e| err(&e))
}

/// The widest or tallest image [`decode_png`] accepts: what WebGL2 GPUs
/// are sure to support, so a game that loads here loads in a browser too.
pub const MAX_IMAGE_SIZE: u32 = 4096;

/// Decodes a PNG into 8-bit RGBA: `(width, height, pixels)`. Any PNG color
/// type and bit depth works; errors say what is wrong with the file.
pub fn decode_png(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), RenderError> {
    let err = |e: &dyn fmt::Display| RenderError(format!("cannot read PNG: {e}"));
    if bytes.is_empty() {
        return Err(RenderError("the file is empty".into()));
    }
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        let kind = if bytes.starts_with(b"\xff\xd8") {
            "a JPEG"
        } else if bytes.starts_with(b"GIF8") {
            "a GIF"
        } else if bytes.starts_with(b"BM") {
            "a BMP"
        } else {
            "not a PNG"
        };
        return Err(RenderError(format!("the file is {kind}; save it as a PNG")));
    }
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(
        png::Transformations::EXPAND | png::Transformations::ALPHA | png::Transformations::STRIP_16,
    );
    let mut reader = decoder
        .read_info()
        .map_err(|e| err(&format!("{e} (the file may be cut short or damaged)")))?;
    let (w, h) = (reader.info().width, reader.info().height);
    if w > MAX_IMAGE_SIZE || h > MAX_IMAGE_SIZE {
        return Err(RenderError(format!(
            "the image is {w}x{h}; the limit is {MAX_IMAGE_SIZE} on a side, so split it or scale it down"
        )));
    }
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| RenderError("cannot read PNG: image too large".into()))?;
    let mut rgba = vec![0; size];
    let info = reader
        .next_frame(&mut rgba)
        .map_err(|e| err(&format!("{e} (the file may be cut short or damaged)")))?;
    rgba.truncate(info.buffer_size());
    match (info.color_type, info.bit_depth) {
        (png::ColorType::Rgba, png::BitDepth::Eight) => {}
        // Black-and-white files, whatever their bit depth, expand to this.
        (png::ColorType::GrayscaleAlpha, png::BitDepth::Eight) => {
            rgba = rgba
                .chunks(2)
                .flat_map(|c| [c[0], c[0], c[0], c[1]])
                .collect();
        }
        (color, depth) => {
            return Err(RenderError(format!(
                "cannot read PNG: {color:?} at {depth:?} bits isn't supported"
            )));
        }
    }
    Ok((info.width, info.height, rgba))
}

/// Ways into the private loaders for the fuzz targets in `fuzz/`.
#[cfg(fuzzing)]
pub mod fuzzing {
    use crate::gltf_mesh;

    /// Loads a model and checks that everything it names exists.
    pub fn model(bytes: &[u8]) {
        let Ok(m) = gltf_mesh::parse(bytes, std::path::Path::new("no-such-folder")) else {
            return;
        };
        m.check();
    }

    /// Decodes a JPEG.
    pub fn jpeg(bytes: &[u8]) {
        if let Ok((w, h, rgba)) = gltf_mesh::decode_jpeg(bytes) {
            assert!(w <= crate::MAX_IMAGE_SIZE && h <= crate::MAX_IMAGE_SIZE);
            assert_eq!(rgba.len(), (w * h * 4) as usize);
        }
    }
}

/// FNV-1a over raw pixels, for checking that two renders match.
pub fn pixel_hash(rgba: &[u8]) -> u64 {
    rgba.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batches_keep_order_and_split_on_texture_change() {
        let (a, t) = (Bind::Atlas, Bind::Texture(0));
        let got = batches([a, a, t, a]);
        assert_eq!(got, vec![(a, 0..2), (t, 2..3), (a, 3..4)]);
    }

    #[test]
    fn pack_places_tallest_first_without_overlap() {
        let sizes = [[10, 4], [30, 20], [40, 12], [3, 3]];
        let (spots, _) = pack(&sizes, 64);
        assert_eq!(spots[1], Some([0, 0]));
        assert_eq!(
            spots[2],
            Some([0, 20]),
            "a 40-wide box wraps to the next shelf"
        );
        let boxes: Vec<[u32; 4]> = spots
            .iter()
            .zip(&sizes)
            .map(|(s, [w, h])| {
                let [x, y] = s.expect("fits");
                [x, y, x + w, y + h]
            })
            .collect();
        for (i, a) in boxes.iter().enumerate() {
            assert!(a[2] <= 64 && a[3] <= 64);
            for b in &boxes[i + 1..] {
                assert!(a[2] <= b[0] || b[2] <= a[0] || a[3] <= b[1] || b[3] <= a[1]);
            }
        }
        assert_eq!(pack(&[[65, 1]], 64).0, vec![None]);
    }

    #[test]
    fn sprites_off_the_screen_are_left_out() {
        use noir_core::components::{Angle, Image};
        let mut w = World::new(1);
        let mut add = |x: f32, y: f32, width: f32| {
            let e = w.spawn();
            w.insert(e, Position { x, y });
            let color = [255; 4];
            w.insert(
                e,
                SpriteComponent {
                    w: width,
                    h: 2.0,
                    color,
                },
            );
            e
        };
        // Two full words of slots: one all on screen, one half on it.
        for i in 0..64 {
            add(i as f32, 5.0, 2.0);
        }
        for i in 0..64 {
            add(if i % 2 == 0 { 50.0 } else { 500.0 }, 5.0, 2.0);
        }
        // Its middle is off screen, but turned upright it reaches in.
        let long = add(50.0, -20.0, 60.0);
        let far = add(-900.0, 5.0, 2.0);
        w.insert(long, Angle(std::f32::consts::FRAC_PI_2));
        w.insert(
            far,
            Image {
                file: "a.png".into(),
                cols: 1,
                rows: 1,
                cell: 0,
            },
        );
        let f = scene_frame(&w, [100.0, 100.0], [0; 4]);
        assert_eq!(f.quads.list.len(), 64 + 32 + 1);
        assert_eq!(f.images.len(), 1, "an image loads before it is on screen");
    }

    #[test]
    fn sort_keys_sort_like_the_numbers() {
        let n = [
            f32::NEG_INFINITY,
            -7.5,
            -1.0,
            -0.0,
            0.0,
            1e-9,
            2.0,
            f32::INFINITY,
        ];
        for a in n.iter().flat_map(|a| n.map(|b| (*a, b))) {
            for b in n.iter().flat_map(|a| n.map(|b| (*a, b))) {
                let keys = sort_key(a).cmp(&sort_key(b));
                assert_eq!(Some(keys), a.partial_cmp(&b), "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn camera_maps_corners_to_clip_space() {
        let cam = Camera2d {
            center: [160.0, 90.0],
            view_size: [320.0, 180.0],
        };
        let [sx, sy, ox, oy] = cam.to_clip();
        // Top-left of the world is the top-left of the screen.
        assert_eq!((0.0 * sx + ox, 0.0 * sy + oy), (-1.0, 1.0));
        assert_eq!((320.0 * sx + ox, 180.0 * sy + oy), (1.0, -1.0));
    }
}
