//! 2D sprite renderer for NoirEngine, built on wgpu with WGSL shaders.
//!
//! Rendering only reads world state. The simulation never depends on this
//! crate, so drawing (or not drawing) can't change a run's state hashes.
//!
//! A frame is plain data: a clear color, a camera and a list of sprites.
//! [`Renderer`] draws one into any texture view; [`Offscreen`] draws into its
//! own texture and reads the pixels back, with no window.

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};

use bytemuck::{Pod, Zeroable};
use noir_core::World;
use noir_core::components::{Sprite as SpriteComponent, Text as TextComponent};
use noir_core::sample::{BOUNDS, Position};

pub mod font;
mod gltf_mesh;
mod mesh;
mod post;
mod sky;
pub use mesh::{Frame3d, GpuLight, MAX_LIGHTS, MeshInstance, MeshSource, Pose};
pub use post::Post;
pub use sky::Sky;
pub use wgpu;

/// Color format of offscreen renders and screenshots.
pub const OFFSCREEN_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// Handle to a texture made by [`Renderer::create_texture`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextureId(usize);

/// One textured quad. `pos` is its top-left corner in world units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sprite {
    pub pos: [f32; 2],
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
    pub camera: Camera2d,
    /// Drawn in order; later sprites cover earlier ones.
    pub sprites: Vec<Sprite>,
    /// PNG files the sprites use; [`image_texture`] makes their ids.
    pub images: Vec<PathBuf>,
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
}

/// The sprite pass's uniforms.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals2d {
    clip: [f32; 4],
    /// x: ambient, y: light count, z: 1 when lighting is on.
    ambient: [f32; 4],
    /// Per light: x, y, radius, then linear color.
    lights: [[f32; 8]; MAX_LIGHTS_2D],
}

/// Image ids start here so they never clash with [`Renderer::create_texture`].
const IMAGE_BASE: usize = 1 << 32;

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
        images: Vec::new(),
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

/// [`scene_frame`] for a scene in `dir`, which `Image` files are relative to.
pub fn scene_frame_in(world: &World, view: [f32; 2], clear: [u8; 4], dir: &Path) -> Frame {
    let mut images: Vec<PathBuf> = Vec::new();
    let camera = camera2d(world, view);
    let half = [camera.view_size[0] / 2.0, camera.view_size[1] / 2.0];
    let mut sprites = tiles(
        world,
        [
            camera.center[0] - half[0],
            camera.center[1] - half[1],
            camera.center[0] + half[0],
            camera.center[1] + half[1],
        ],
    );
    let layered = !world
        .entities_with::<noir_core::components::Layer>()
        .is_empty();
    // Draw-order keys, only when some entity has a Layer.
    let mut keys: Vec<(f32, f32)> = Vec::new();
    let first = sprites.len();
    for (e, s) in world.query::<SpriteComponent>() {
        let Some(p) = world.get::<Position>(e) else {
            continue;
        };
        let mut sprite = Sprite::rect(
            [p.x - s.w / 2.0, p.y - s.h / 2.0],
            [s.w, s.h],
            linear(s.color),
        );
        if let Some(img) = world
            .get::<noir_core::components::Image>(e)
            .filter(|i| !i.file.is_empty())
        {
            let path = dir.join(&img.file);
            let i = images.iter().position(|p| *p == path).unwrap_or_else(|| {
                images.push(path);
                images.len() - 1
            });
            sprite.texture = Some(image_texture(i));
            sprite.uv = img.uv();
        }
        if let Some(a) = world.get::<noir_core::components::Angle>(e) {
            sprite.angle = a.0;
        }
        sprite.lit = true;
        if layered {
            let l = world
                .get::<noir_core::components::Layer>(e)
                .copied()
                .unwrap_or_default();
            keys.push((
                l.order,
                if l.ysort {
                    p.y + s.h / 2.0
                } else {
                    f32::NEG_INFINITY
                },
            ));
        }
        sprites.push(sprite);
    }
    if layered {
        // Stable, so equal keys keep entity order.
        let mut order: Vec<usize> = (0..keys.len()).collect();
        order.sort_by(|&a, &b| {
            keys[a]
                .partial_cmp(&keys[b])
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let drawn: Vec<Sprite> = sprites.drain(first..).collect();
        sprites.extend(order.into_iter().map(|i| drawn[i]));
    }
    // Particles draw over sprites, centred on their point.
    for (_, em) in world.query::<noir_core::particles::Emitter>() {
        let h = em.size / 2.0;
        sprites.extend(
            em.particles
                .iter()
                .map(|p| Sprite::rect([p.x - h, p.y - h], [em.size; 2], linear(em.color(p)))),
        );
    }
    // Text draws over sprites.
    for (e, t) in world.query::<TextComponent>() {
        if let Some(p) = world.get::<Position>(e) {
            sprites.extend(font::text_sprites(
                &t.text,
                [p.x, p.y],
                t.size,
                linear(t.color),
            ));
        }
    }
    Frame {
        clear: linear(clear),
        camera,
        sprites,
        images,
        scene3d: scene3d(world, view, dir),
        lights2d: lights2d(world, camera.center),
    }
}

/// The 3D part of a scene, if it has a `Camera3d`.
fn scene3d(world: &World, view: [f32; 2], dir: &Path) -> Option<Frame3d> {
    use glam::{Mat4, Vec3};
    use noir_core::space::{Camera3d, Light, Lod, Mesh, Post, Skeleton, Sky, Sun, Transform};
    let (_, cam) = world.query::<Camera3d>().into_iter().next()?;
    let proj = Mat4::perspective_rh(cam.fov.to_radians(), view[0] / view[1], cam.near, cam.far);
    let look = Mat4::look_at_rh(
        Vec3::new(cam.x, cam.y, cam.z),
        Vec3::new(cam.tx, cam.ty, cam.tz),
        Vec3::Y,
    );
    let sun = world
        .query::<Sun>()
        .into_iter()
        .next()
        .map(|(_, s)| *s)
        .unwrap_or_default();
    let toward = -Vec3::new(sun.x, sun.y, sun.z).normalize_or(Vec3::NEG_Y);
    let mut lights = Vec::new();
    world.join::<Light, Transform>(|_, l, t| {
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
        lights.push(GpuLight {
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
    // Frustum planes (Gribb-Hartmann; depth 0..1, so near is row 2 alone),
    // normalized so a plane test gives a distance.
    let view_proj = proj * look;
    let r = |i| view_proj.row(i);
    let planes = [
        r(3) + r(0),
        r(3) - r(0),
        r(3) + r(1),
        r(3) - r(1),
        r(2),
        r(3) - r(2),
    ]
    .map(|p| p / p.truncate().length());
    // Meshes by (shape, file), borrowed so 100,000 entities allocate nothing.
    let mut keys: Vec<(&str, &str)> = Vec::new();
    let mut instances = Vec::new();
    let mut poses = Vec::new();
    let eye = Vec3::new(cam.x, cam.y, cam.z);
    let lods = !world.entities_with::<Lod>().is_empty();
    let skeletons = !world.entities_with::<Skeleton>().is_empty();
    world.join::<Mesh, Transform>(|e, m, t| {
        let t = t.copied().unwrap_or_default();
        let (shape, file) = match lods.then(|| world.get::<Lod>(e)).flatten() {
            Some(l) if eye.distance_squared(Vec3::new(t.x, t.y, t.z)) > l.distance * l.distance => {
                (l.shape.as_str(), l.file.as_str())
            }
            _ => (m.shape.as_str(), m.file.as_str()),
        };
        // Bounding sphere of each built-in shape at scale 1.
        // shortcut: model files are never culled, since their size is known only once loaded; cull them too when that matters.
        // shortcut: shadow casters outside the view are culled too, so their shadows can pop in at the screen edge; cull per cascade when that shows.
        let radius = match (file.is_empty(), shape) {
            (true, "cube") => Some(0.867),
            (true, "sphere") => Some(0.5),
            (true, "plane") => Some(0.708),
            _ => None,
        };
        if let Some(radius) = radius {
            let c = Vec3::new(t.x, t.y, t.z).extend(1.0);
            if planes.iter().any(|p| p.dot(c) < -radius * t.scale.abs()) {
                return;
            }
        }
        let key = (shape, file);
        let mesh = match keys.iter().rposition(|k| *k == key) {
            Some(i) => i,
            None => {
                keys.push(key);
                keys.len() - 1
            }
        };
        let pose = match skeletons.then(|| world.get::<Skeleton>(e)).flatten() {
            Some(s) => {
                poses.push(Pose {
                    clip: s.clip.clone(),
                    time: s.time,
                    looping: s.looping,
                });
                poses.len() as u32 - 1
            }
            None => u32::MAX,
        };
        instances.push(MeshInstance {
            mesh,
            at: [t.x, t.y, t.z, t.scale],
            rot: [t.yaw, t.pitch, t.roll].map(f32::to_radians),
            color: linear(m.color),
            pbr: [m.metallic.unwrap_or(-1.0), m.roughness.unwrap_or(-1.0)],
            pose,
        });
    });
    let meshes = keys
        .into_iter()
        .map(|(shape, file)| {
            if file.is_empty() {
                MeshSource::Shape(shape.into())
            } else {
                MeshSource::File(dir.join(file))
            }
        })
        .collect();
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
    let shadows = sun
        .shadows
        .then(|| shadow_cascades(cam, view[0] / view[1], look, -toward));
    Some(Frame3d {
        view_proj: view_proj.to_cols_array_2d(),
        light: [toward.x, toward.y, toward.z, sun.ambient],
        lights,
        shadows,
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

/// Fits each shadow cascade around a slice of the camera's view: from the
/// near plane out to that cascade's split, so it covers every point whose
/// distance from the camera picks it.
fn shadow_cascades(
    cam: &noir_core::space::Camera3d,
    aspect: f32,
    look: glam::Mat4,
    shine: glam::Vec3,
) -> mesh::Shadows {
    use glam::{Mat4, Vec3};
    use mesh::{CASCADES, SHADOW_SIZE};
    let reach = cam.far.min(100.0);
    let splits = [reach * 0.1, reach * 0.3, reach];
    let to_world = look.inverse();
    let tan_y = (cam.fov.to_radians() / 2.0).tan();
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
        let view = Mat4::look_at_rh(center - shine * back, center, up);
        let mut proj = Mat4::orthographic_rh(-radius, radius, -radius, radius, 0.0, back + radius);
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
fn lights2d(world: &World, center: [f32; 2]) -> Option<Lights2d> {
    let mut lights: Vec<([f32; 2], f32, [f32; 3])> = world
        .query::<noir_core::components::Light2d>()
        .into_iter()
        .filter_map(|(e, l)| {
            let p = world.get::<Position>(e)?;
            let c = linear(l.color);
            Some((
                [p.x, p.y],
                l.radius,
                [c[0], c[1], c[2]].map(|v| v * l.intensity),
            ))
        })
        .collect();
    if lights.is_empty() {
        return None;
    }
    let d =
        |l: &([f32; 2], f32, [f32; 3])| (l.0[0] - center[0]).powi(2) + (l.0[1] - center[1]).powi(2);
    lights.sort_by(|a, b| d(a).total_cmp(&d(b)));
    lights.truncate(MAX_LIGHTS_2D);
    let ambient = world
        .query::<noir_core::components::Lighting2d>()
        .into_iter()
        .next()
        .map_or(0.15, |(_, l)| l.ambient);
    Some(Lights2d { ambient, lights })
}

/// The view: the scene's `Camera2d` if it has one, else `view` from the origin.
fn camera2d(world: &World, view: [f32; 2]) -> Camera2d {
    let Some((_, c)) = world
        .query::<noir_core::components::Camera2d>()
        .into_iter()
        .next()
    else {
        return Camera2d {
            center: [view[0] / 2.0, view[1] / 2.0],
            view_size: view,
        };
    };
    let size = view.map(|v| v / c.zoom.max(1e-3));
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

/// Tile sprites inside the visible rectangle `[left, top, right, bottom]`.
fn tiles(world: &World, view: [f32; 4]) -> Vec<Sprite> {
    let mut out = Vec::new();
    for (e, t) in world.query::<noir_core::tilemap::Tilemap>() {
        let o = world
            .get::<Position>(e)
            .copied()
            .unwrap_or(Position { x: 0.0, y: 0.0 });
        let range = |origin: f32, lo: f32, hi: f32, n: usize| {
            let first = ((lo - origin) / t.tile).floor().max(0.0) as usize;
            let last = (((hi - origin) / t.tile).ceil().max(0.0) as usize).min(n);
            first..last
        };
        for r in range(o.y, view[1], view[3], t.rows.len()) {
            let row = &t.rows[r];
            for c in range(o.x, view[0], view[2], row.len()) {
                if let Some(color) = t.color(row[c]) {
                    let at = [o.x + c as f32 * t.tile, o.y + r as f32 * t.tile];
                    out.push(Sprite {
                        lit: true,
                        ..Sprite::rect(at, [t.tile, t.tile], linear(color))
                    });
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
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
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
        Ok(Gpu {
            instance,
            adapter,
            device,
            queue,
        })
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
    camera_buffer: wgpu::Buffer,
    camera_group: wgpu::BindGroup,
    texture_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    white: wgpu::BindGroup,
    textures: Vec<wgpu::BindGroup>,
    format: wgpu::TextureFormat,
    /// Made on the first frame with 3D content.
    meshes: Option<mesh::MeshPass>,
    /// Made when a 3D scene first asks for post effects.
    post: Option<post::PostPass>,
    /// Loaded PNGs by path; `None` if the file could not be read.
    /// Each image file's texture (`None` if it failed), with the file's
    /// modified time when it was read, so an edited file is read again.
    images: HashMap<PathBuf, (Option<std::time::SystemTime>, Option<wgpu::BindGroup>)>,
    instances: wgpu::Buffer,
    capacity: u64,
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
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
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
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sprite"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<Instance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Float32x4, 4 => Float32, 5 => Float32
                    ],
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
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
        });
        let camera_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("camera"),
            size: size_of::<Globals2d>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let camera_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("camera"),
            layout: &camera_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buffer.as_entire_binding(),
            }],
        });
        // Nearest filtering keeps pixel art crisp.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sprite"),
            ..Default::default()
        });
        let capacity = 256;
        Renderer {
            pipeline,
            camera_buffer,
            camera_group,
            white: texture_group(device, queue, &texture_layout, &sampler, 1, 1, &[255; 4]),
            texture_layout,
            sampler,
            textures: Vec::new(),
            format,
            meshes: None,
            post: None,
            images: HashMap::new(),
            instances: instance_buffer(device, capacity),
            capacity,
        }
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
                *slot = [at[0], at[1], *r, 0.0, c[0], c[1], c[2], 0.0];
            }
        }
        queue.write_buffer(&self.camera_buffer, 0, bytemuck::bytes_of(&g));
        let data: Vec<Instance> = frame
            .sprites
            .iter()
            .map(|s| Instance {
                pos: s.pos,
                size: s.size,
                color: s.color,
                uv: s.uv,
                angle: s.angle,
                lit: f32::from(u8::from(s.lit)),
            })
            .collect();
        let needed = data.len() as u64;
        if needed > self.capacity {
            self.capacity = needed.next_power_of_two();
            self.instances = instance_buffer(device, self.capacity);
        }
        if !data.is_empty() {
            queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(&data));
        }

        for path in &frame.images {
            // shortcut: one file stat per image per frame; fine for dozens of images, cache by folder if games use thousands.
            let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
            if self
                .images
                .get(path)
                .is_none_or(|(seen, _)| *seen != modified)
            {
                let group = std::fs::read(path)
                    .map_err(|e| RenderError(e.to_string()))
                    .and_then(|bytes| decode_png(&bytes))
                    .map(|(w, h, rgba)| {
                        texture_group(
                            device,
                            queue,
                            &self.texture_layout,
                            &self.sampler,
                            w,
                            h,
                            &rgba,
                        )
                    })
                    .inspect_err(|e| {
                        eprintln!(
                            "cannot draw image `{}`: {e}. Drawing a plain sprite instead.",
                            path.display()
                        )
                    })
                    .ok();
                self.images.insert(path.clone(), (modified, group));
            }
        }

        let [r, g, b, a] = frame.clear.map(f64::from);
        let mut load = wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a });
        if let Some(f3) = &frame.scene3d {
            let format = self.format;
            let meshes = self
                .meshes
                .get_or_insert_with(|| mesh::MeshPass::new(device, queue, format));
            match &f3.post {
                Some(settings) => {
                    let size = target.texture().size();
                    let post = self
                        .post
                        .get_or_insert_with(|| post::PostPass::new(device, format));
                    let t = post.targets(device, [size.width, size.height]);
                    meshes.draw(
                        device,
                        queue,
                        encoder,
                        &t.msaa,
                        Some(&t.hdr),
                        frame.clear,
                        f3,
                    );
                    post.finish(queue, encoder, target, settings);
                }
                None => meshes.draw(device, queue, encoder, target, None, frame.clear, f3),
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
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.camera_group, &[]);
        pass.set_vertex_buffer(0, self.instances.slice(..));
        for (texture, range) in batches(&frame.sprites) {
            let group = match texture {
                None => &self.white,
                Some(t) if t.0 >= IMAGE_BASE => self.images[&frame.images[t.0 - IMAGE_BASE]]
                    .1
                    .as_ref()
                    .unwrap_or(&self.white),
                Some(t) => &self.textures[t.0],
            };
            pass.set_bind_group(1, group, &[]);
            pass.draw(0..4, range);
        }
    }
}

/// Splits sprites into runs that share a texture, keeping draw order.
fn batches(sprites: &[Sprite]) -> Vec<(Option<TextureId>, std::ops::Range<u32>)> {
    let mut out: Vec<(Option<TextureId>, std::ops::Range<u32>)> = Vec::new();
    for (i, s) in sprites.iter().enumerate() {
        let i = i as u32;
        match out.last_mut() {
            Some((t, range)) if *t == s.texture => range.end = i + 1,
            _ => out.push((s.texture, i..i + 1)),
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
    assert_eq!(rgba.len(), (width * height * 4) as usize, "texture size");
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("sprite"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    queue.write_texture(
        texture.as_image_copy(),
        rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        size,
    );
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

fn instance_buffer(device: &wgpu::Device, capacity: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("sprite instances"),
        size: capacity * size_of::<Instance>() as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// Renders frames into a texture with no window and reads the pixels back.
pub struct Offscreen {
    pub gpu: Gpu,
    pub renderer: Renderer,
    width: u32,
    height: u32,
    target: wgpu::Texture,
    readback: wgpu::Buffer,
    padded_row: u32,
}

impl Offscreen {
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

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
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
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return Err(RenderError("cannot read PNG: expected 8-bit color".into()));
    }
    rgba.truncate(info.buffer_size());
    Ok((info.width, info.height, rgba))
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
        let t = Some(TextureId(0));
        let s = |texture| Sprite {
            texture,
            ..Sprite::rect([0.0; 2], [1.0; 2], [1.0; 4])
        };
        let got = batches(&[s(None), s(None), s(t), s(None)]);
        assert_eq!(got, vec![(None, 0..2), (t, 2..3), (None, 3..4)]);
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
