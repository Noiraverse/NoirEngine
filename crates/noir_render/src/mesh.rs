//! The 3D pass: instanced meshes with depth testing, a perspective camera,
//! a sun with cascaded shadow maps, and point and spot lights.

use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use bytemuck::{Pod, Zeroable};

use glam::{Mat3, Vec3};

use crate::ahead::{Budget, Queue, Slot};
use crate::gltf_mesh::{BASE_MAP, EMISSIVE_MAP, Look, NORMAL_MAP};
use crate::sky::{Sky, SkyImage};

/// Which mesh an instance draws.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum MeshSource {
    /// A built-in shape: `cube`, `sphere` or `plane`, each 1 unit across.
    Shape(String),
    /// A mesh file, by path.
    File(PathBuf),
    /// One of the others in its plain color, whatever the light.
    Unlit(Box<MeshSource>),
}

impl MeshSource {
    fn file(&self) -> Option<&PathBuf> {
        match self {
            MeshSource::Shape(_) => None,
            MeshSource::File(p) => Some(p),
            MeshSource::Unlit(source) => source.file(),
        }
    }
}

/// One drawn mesh: where it is, its rotation and scale, and its color. The GPU reads it as it is.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct MeshInstance {
    /// Position.
    pub at: [f32; 3],
    /// Scale along the mesh's own x, y and z.
    pub scale: [f32; 3],
    /// Yaw, pitch and roll in radians, applied in that order.
    pub rot: [f32; 3],
    /// sRGB with straight alpha. The shader looks it up in [`Globals::tones`].
    pub color: [u8; 4],
    /// Metallic and roughness, -32767 to 32767 for -1 to 1; below 0 uses the mesh's own.
    pub pbr: [i16; 2],
    /// Index into [`Frame3d::poses`] for a skinned model, or `u32::MAX`. In what the GPU gets, the
    /// first of its joint matrices.
    pub pose: u32,
}

const SHADOW_ONLY: u8 = 4;
const SEE_THROUGH: u8 = 2;
const MIRRORED: u8 = 1;

/// How a [`MeshInstance`] is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeshUse {
    /// Index into [`Frame3d::meshes`].
    pub mesh: u32,
    /// Which of [`Frame3d::lamps`] can see it, one bit each.
    pub lamps: u16,
    /// The shadow cascades it can cast into, one bit each.
    pub casts: u8,
    /// Three answers in one byte, so that 100,000 of these stay small.
    how: u8,
}

/// The instances of a frame, and how each is drawn. Two frames of a scene where nothing moved
/// share them, and then they aren't sent to the GPU again.
#[derive(Debug, Clone, Default)]
pub struct Instances {
    lists: std::sync::Arc<(Vec<MeshInstance>, Vec<MeshUse>)>,
    /// Another one for each new or changed list. 0 is only for an empty one.
    id: u64,
    /// When only a part differs from the lists that had another `id`.
    before: Option<Before>,
    /// Whether [`Instances::group`] put them in order.
    grouped: bool,
}

/// How [`Instances`] differ from earlier ones.
#[derive(Debug, Clone)]
struct Before {
    id: u64,
    /// Which ones are different, in order.
    which: std::sync::Arc<Vec<u32>>,
    /// All from this one on may be, too.
    rest: usize,
}

/// A mesh that came into view or left it.
pub(crate) struct Crossed {
    pub(crate) slot: usize,
    pub(crate) now: Option<(MeshInstance, MeshUse)>,
}

impl Instances {
    /// Both lists, to change them. They are copied first if another frame has them too.
    fn change(&mut self) -> &mut (Vec<MeshInstance>, Vec<MeshUse>) {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        self.id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.before = None;
        self.grouped = false;
        std::sync::Arc::make_mut(&mut self.lists)
    }

    /// Both lists, emptied: their own memory if no other frame has it anymore.
    pub(crate) fn start(&mut self) -> NewInstances<'_> {
        if std::sync::Arc::get_mut(&mut self.lists).is_none() {
            self.lists = Default::default();
        }
        let (data, uses) = self.change();
        data.clear();
        uses.clear();
        NewInstances { data, uses }
    }

    /// Puts others in the place of these. Then it takes those out that left the view and puts those
    /// in that came, where [`Instances::group`] would have them. `index` says where the mesh of each
    /// slot is, or `hidden`.
    pub(crate) fn patch(
        &mut self,
        new: &[(u32, MeshInstance, MeshUse)],
        crossed: &[Crossed],
        index: &mut Vec<u32>,
        hidden: u32,
    ) {
        if new.is_empty() && crossed.is_empty() {
            return;
        }
        let (id, grouped) = (self.id, self.grouped);
        let (data, uses) = self.change();
        let mut rest = usize::MAX;
        for (i, instance, how) in new {
            data[*i as usize] = *instance;
            uses[*i as usize] = *how;
        }
        // The renderer joins neighbors, and those of one mesh lie elsewhere than in the scene.
        let mut which: Vec<u32> = new.iter().map(|(i, ..)| *i).collect();
        which.sort_unstable();
        for Crossed { slot, now } in crossed {
            index.resize(index.len().max(slot + 1), hidden);
            let was = std::mem::replace(&mut index[*slot], hidden);
            if was != hidden {
                data.remove(was as usize);
                uses.remove(was as usize);
                for i in index.iter_mut() {
                    *i -= u32::from(*i > was && *i != hidden);
                }
                rest = rest.min(was as usize);
            }
            let Some((instance, how)) = now else {
                continue;
            };
            // Behind the one of the same group that comes before it in the scene, if there is one.
            let group = how.group();
            let from = uses.partition_point(|u| u.group() < group) as u32;
            let to = uses.partition_point(|u| u.group() <= group) as u32;
            let last = index[..*slot].iter().rfind(|i| (from..to).contains(i));
            let at = last.map_or(from, |i| i + 1);
            data.insert(at as usize, *instance);
            uses.insert(at as usize, *how);
            for i in index.iter_mut() {
                *i += u32::from(*i >= at && *i != hidden);
            }
            index[*slot] = at;
            rest = rest.min(at as usize);
        }
        let which = std::sync::Arc::new(which);
        self.before = Some(Before { id, which, rest });
        self.grouped = grouped;
    }

    /// Puts those that draw together next to each other, so that the renderer can take them as they
    /// are, frame after frame. Gives where each of them went, or `None` if all stay.
    pub(crate) fn group(&mut self) -> Option<Vec<u32>> {
        let uses = &self.lists.1;
        let (runs, sorted) = runs(uses.len(), |i| uses[i].group());
        if sorted {
            self.grouped = true;
            return None;
        }
        let mut to = vec![0; uses.len()];
        let (data, uses) = &*self.lists;
        let mut new = (Vec::with_capacity(to.len()), Vec::with_capacity(to.len()));
        for run in runs {
            let from = new.0.len() as u32;
            for (to, i) in to[run.clone()].iter_mut().zip(from..) {
                *to = i;
            }
            new.0.extend_from_slice(&data[run.clone()]);
            new.1.extend_from_slice(&uses[run]);
        }
        *self.change() = new;
        self.grouped = true;
        Some(to)
    }

    /// Every instance with how it's drawn.
    pub fn iter(&self) -> impl Iterator<Item = (&MeshInstance, &MeshUse)> {
        self.lists.0.iter().zip(&self.lists.1)
    }

    /// The `i`th, if there is one.
    pub(crate) fn nth(&self, i: u32) -> Option<(&MeshInstance, &MeshUse)> {
        let i = i as usize;
        Some((self.lists.0.get(i)?, self.lists.1.get(i)?))
    }

    /// How each instance is drawn.
    pub fn uses(&self) -> &[MeshUse] {
        &self.lists.1
    }

    /// How each instance is drawn, to change it.
    pub fn uses_mut(&mut self) -> &mut [MeshUse] {
        &mut self.change().1
    }
}

impl PartialEq for Instances {
    fn eq(&self, other: &Self) -> bool {
        self.lists == other.lists
    }
}

/// Neighbors of the same group as runs, in the order of their groups, and whether they came in
/// that order. Runs of one group keep theirs.
fn runs(count: usize, group: impl Fn(usize) -> usize) -> (Vec<Range<usize>>, bool) {
    let mut runs: Vec<Range<usize>> = Vec::new();
    let (mut now, mut sorted) = (0, true);
    for k in 0..count {
        let g = group(k);
        match runs.last_mut() {
            Some(run) if g == now => run.end = k + 1,
            last => {
                sorted &= last.is_none() || g > now;
                now = g;
                runs.push(k..k + 1);
            }
        }
    }
    if !sorted {
        runs.sort_by_key(|r| group(r.start));
    }
    (runs, sorted)
}

/// [`runs`] of what [`Instances::group`] put in order, without looking at each one.
fn grouped_runs(uses: &[MeshUse]) -> Vec<Range<usize>> {
    let (mut runs, mut from) = (Vec::new(), 0);
    while let Some(first) = uses.get(from) {
        let to = from + uses[from..].partition_point(|u| u.group() <= first.group());
        runs.push(from..to);
        from = to;
    }
    runs
}

/// The lists of an [`Instances`] that is being filled.
pub(crate) struct NewInstances<'a> {
    data: &'a mut Vec<MeshInstance>,
    uses: &'a mut Vec<MeshUse>,
}

impl NewInstances<'_> {
    /// Adds one and says where it is.
    #[inline]
    pub(crate) fn push(&mut self, i: MeshInstance, how: MeshUse) -> u32 {
        self.uses.push(how);
        self.data.push(i);
        self.data.len() as u32 - 1
    }
}

impl MeshUse {
    /// Off screen, but where a shadow may come from, so it is drawn only into the shadow maps and
    /// its shadow can still fall on screen.
    pub fn shadow_only(&self) -> bool {
        self.how & SHADOW_ONLY != 0
    }

    /// The same for all that draw together.
    pub(crate) fn group(&self) -> usize {
        (self.mesh as usize) << 3 | usize::from(self.how)
    }

    /// Whether it draws in the sorted, blended pass.
    fn see_through(&self) -> bool {
        self.how & SEE_THROUGH != 0
    }

    /// Whether an odd number of its scales is negative.
    fn mirrored(&self) -> bool {
        self.how & MIRRORED != 0
    }

    #[inline]
    pub(crate) fn new(
        i: &MeshInstance,
        mesh: u32,
        shadow_only: bool,
        casts: u8,
        lamps: u16,
    ) -> MeshUse {
        MeshUse {
            mesh,
            lamps,
            casts,
            how: (u8::from(shadow_only) * SHADOW_ONLY)
                | (u8::from(i.color[3] < 255) * SEE_THROUGH)
                | (u8::from(i.scale[0] * i.scale[1] * i.scale[2] < 0.0) * MIRRORED),
        }
    }
}

/// How far each loaded model reaches from its middle, for those that no joints move. The renderer
/// finds out when it loads one, and the next frame leaves out those that nobody sees.
static SIZES: std::sync::RwLock<std::collections::BTreeMap<PathBuf, f32>> =
    std::sync::RwLock::new(std::collections::BTreeMap::new());
static SIZES_STAMP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Another one whenever [`size_of_model`] may give something else.
pub(crate) fn sizes_stamp() -> u64 {
    SIZES_STAMP.load(std::sync::atomic::Ordering::Acquire)
}

/// Below 0 when the model isn't loaded or has joints.
pub(crate) fn size_of_model(path: &std::path::Path) -> f32 {
    SIZES.read().unwrap().get(path).copied().unwrap_or(-1.0)
}

fn note_size(path: &std::path::Path, model: &crate::gltf_mesh::Model) {
    let far = |v: &Vertex| Vec3::from(v.pos).length_squared();
    let size = match model.skin {
        Some(_) => -1.0,
        // A little more, because the numbers are rounded.
        None => model.vertices.iter().map(far).fold(0.0, f32::max).sqrt() * 1.0001,
    };
    if size_of_model(path) != size {
        SIZES.write().unwrap().insert(path.into(), size);
        SIZES_STAMP.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    }
}

/// Metallic or roughness as the GPU gets it.
pub(crate) fn pbr_bits(v: Option<f32>) -> i16 {
    v.map_or(-32767, |v| (v.clamp(-1.0, 1.0) * 32767.0).round() as i16)
}

/// Which animation a skinned model plays, and how far in.
#[derive(Debug, Clone, PartialEq)]
pub struct Pose {
    /// The glTF animation's name; empty plays the first.
    pub clip: String,
    /// Seconds into the animation.
    pub time: f32,
    /// Whether the animation wraps around after its end.
    pub looping: bool,
}

/// What the 3D pass draws, under the frame's sprites.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame3d {
    /// Projection times view, column-major.
    pub view_proj: [[f32; 4]; 4],
    /// Direction toward the light (normalized) and the ambient share.
    pub light: [f32; 4],
    /// The sun's color in linear light, times its brightness.
    pub sun: [f32; 3],
    /// Point and spot lights; past [`MAX_LIGHTS`] they are ignored.
    pub lights: Vec<GpuLight>,
    /// The meshes the instances draw, indexed by [`MeshInstance`].
    pub meshes: Vec<MeshSource>,
    /// What to draw: one entry per entity.
    pub instances: Instances,
    /// The sun's shadow cascades, or `None` with shadows off.
    pub shadows: Option<Shadows>,
    /// Where the lights with shadows look: one view for a spot, six for a point light. At most
    /// [`LAMP_VIEWS`].
    pub lamps: Vec<LampView>,
    /// What shows behind the meshes and lights them; `None` keeps the
    /// frame's clear color and white ambient light.
    pub sky: Option<Sky>,
    /// The camera position, for specular light.
    pub eye: [f32; 3],
    /// Animation states that skinned instances point at.
    pub poses: Vec<Pose>,
    /// HDR, bloom, tone mapping and MSAA, when the scene asks for them.
    pub post: Option<crate::post::Post>,
}

/// How many cascades the sun's shadow map has.
pub const CASCADES: usize = 3;

/// [`MeshUse::casts`] of a mesh that can cast into every cascade.
pub(crate) const ALL_CASCADES: u8 = (1 << CASCADES) - 1;

/// The sun's shadow cascades: near ones are sharp, far ones cover more.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadows {
    /// Light-space projection times view for each cascade, column-major.
    pub view_proj: [[[f32; 4]; 4]; CASCADES],
    /// How far from the camera each cascade reaches.
    pub splits: [f32; CASCADES],
    /// One shadow-map texel's size in world units, per cascade.
    pub texel: [f32; CASCADES],
    /// The camera position the splits are measured from.
    pub eye: [f32; 3],
}

/// Width and height of each cascade's shadow map.
pub const SHADOW_SIZE: u32 = 2048;

/// The most views that the lights with shadows have together, as mesh.wgsl has it.
pub const LAMP_VIEWS: usize = 16;

/// What a light with shadows sees in one direction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LampView {
    /// Projection times view, column-major.
    pub view_proj: [[f32; 4]; 4],
    /// The instance that belongs to the light, which casts no shadow in it. `u32::MAX` for none.
    pub own: u32,
}

/// Width and height of the shadow map of each view of a light.
pub const LAMP_SIZE: u32 = 1024;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct Vertex {
    pub(crate) pos: [f32; 3],
    pub(crate) normal: [f32; 3],
    /// Linear RGBA, multiplied by the instance color: a glTF material's base color times its vertex color.
    pub(crate) color: [f32; 4],
    /// Metallic and roughness, unless the instance sets its own.
    pub(crate) mr: [f32; 2],
    /// Where the textures are sampled: most of them, and those in [`Look::second`].
    pub(crate) uv: [f32; 2],
    pub(crate) uv2: [f32; 2],
    /// Below 0: alpha is ignored. 0: it blends. Above: pixels under it are cut out.
    pub(crate) cutoff: f32,
}

/// Skinned models only: the four joints that move a vertex, and how much.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct SkinVertex {
    pub(crate) joints: [u32; 4],
    pub(crate) weights: [f32; 4],
    /// Where its moves by morph targets begin, and how many there are.
    pub(crate) morph: [u32; 2],
}

/// The most point and spot lights a frame draws with.
pub const MAX_LIGHTS: usize = 8;

/// A point or spot light, ready for the GPU (linear color, radians).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default, Pod, Zeroable)]
pub struct GpuLight {
    /// Position, then range.
    pub at: [f32; 4],
    /// Linear RGB times intensity, then the cosine of the spot's outer
    /// angle (below -1 for a point light).
    pub color: [f32; 4],
    /// Direction the spot shines in, then the cosine of its inner angle.
    pub dir: [f32; 4],
    /// Its first place in [`Frame3d::lamps`], or below 0 without shadows, then how large a texel
    /// of its shadow map is 1 meter away.
    pub shadow: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    light: [f32; 4],
    /// x: how many of `lights` are used.
    count: [u32; 4],
    lights: [GpuLight; MAX_LIGHTS],
    cascades: [[[f32; 4]; 4]; CASCADES],
    /// Split distances, then 1 when shadows are on.
    splits: [f32; 4],
    texel: [f32; 4],
    eye: [f32; 4],
    inv_view_proj: [[f32; 4]; 4],
    /// w: 0 no sky, 1 gradient, 2 image.
    sky_top: [f32; 4],
    sky_horizon: [f32; 4],
    sky_ground: [f32; 4],
    sh: [[f32; 4]; 9],
    /// What each color byte is in linear light, 4 to a row, then as alpha.
    tones: [[[f32; 4]; 64]; 2],
    lamps: [[[f32; 4]; 4]; LAMP_VIEWS],
    sun: [f32; 4],
}

struct GpuMesh {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
    parts: Vec<GpuPart>,
    skin: Option<(crate::gltf_mesh::Skin, wgpu::Buffer)>,
    /// What its morph targets do to its vertices.
    moves: Option<wgpu::TextureView>,
}

struct GpuPart {
    indices: std::ops::Range<u32>,
    look: Look,
    center: Vec3,
    /// Its textures and material; `None` draws in its vertex colors alone.
    material: Option<wgpu::BindGroup>,
}

/// What sets one mesh pipeline apart from another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Kind {
    skinned: bool,
    /// An odd number of negative scales, which turns front faces clockwise.
    mirrored: bool,
    double_sided: bool,
    blend: bool,
    /// See [`Look::rare`].
    rare: bool,
    /// For the HDR target with 4x MSAA.
    hdr: bool,
}

/// One draw call: a mesh part and a run of the instance buffer.
struct Batch {
    kind: Kind,
    mesh: usize,
    part: usize,
    instances: Range<u32>,
}

/// A mesh, as an index into the sources, and a run of the instance buffer.
type Run = (usize, Range<u32>);

/// All draw calls of a frame. When the next one has the same in it, they and what they need on the
/// graphics card are used again.
struct Plan {
    batches: Vec<Batch>,
    /// What each cascade of the sun draws, and each light with shadows.
    shadows: [Vec<Run>; CASCADES],
    lit: Vec<Vec<Run>>,
    /// What it is for: the [`Instances::id`], everything else in the frame, and the target.
    of: (u64, Frame3d, [u32; 2], u32),
}

/// When a file was last saved; `None` for a built-in shape or a missing file.
type Saved = Option<std::time::SystemTime>;

fn saved(path: &std::path::Path) -> Saved {
    noir_core::files::modified(path)
}

pub(crate) const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// A layer of a shadow map, and what the vertex shader needs to draw into it.
type ShadowTarget = (wgpu::TextureView, wgpu::Buffer, wgpu::BindGroup);

/// A shadow map with this many layers: all of it, and each layer to draw into.
fn shadow_map(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    size: u32,
    layers: u32,
) -> (wgpu::TextureView, Vec<ShadowTarget>) {
    let map = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("shadow map"),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: layers,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: DEPTH,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
        // With one layer, WebGL would take it for a plain picture, which the shader can't read.
        texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2Array),
    });
    let targets = (0..layers)
        .map(|layer| {
            let view = map.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: layer,
                array_layer_count: Some(1),
                ..Default::default()
            });
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("shadow view"),
                size: 64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("shadow view"),
                layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                }],
            });
            (view, buffer, group)
        })
        .collect();
    let all = map.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    });
    (all, targets)
}

/// What it takes to make meshes and pipelines, on any thread.
struct Kit {
    device: wgpu::Device,
    queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    shader: wgpu::ShaderModule,
    pipeline_layout: wgpu::PipelineLayout,
    /// Group 2: a mesh part's textures, their sampler and its [`Material`].
    material_layout: wgpu::BindGroupLayout,
    /// Stands in for a texture a part doesn't have.
    white: wgpu::TextureView,
    pipelines: Mutex<HashMap<Kind, Slot<wgpu::RenderPipeline>>>,
    /// For the plain target, and for the HDR one.
    skies: [OnceLock<wgpu::RenderPipeline>; 2],
    /// Which of those two the game draws into.
    targets: [AtomicBool; 2],
}

impl Kit {
    /// The color format and sample count of a target.
    fn target(&self, hdr: bool) -> (wgpu::TextureFormat, u32) {
        match hdr {
            true => (crate::post::HDR, crate::post::SAMPLES),
            false => (self.format, 1),
        }
    }

    /// Made now if it isn't there yet. If another thread is at it, this waits for that.
    fn pipeline(&self, kind: Kind) -> wgpu::RenderPipeline {
        let mut all = self.pipelines.lock().unwrap_or_else(|e| e.into_inner());
        let slot = all.entry(kind).or_default().clone();
        drop(all);
        let (format, samples) = self.target(kind.hdr);
        let (shader, layout) = (&self.shader, &self.pipeline_layout);
        let make = || mesh_pipeline(&self.device, shader, layout, format, samples, kind);
        slot.get_or_init(make).clone()
    }

    fn sky(&self, hdr: bool) -> wgpu::RenderPipeline {
        let (format, samples) = self.target(hdr);
        let (shader, layout) = (&self.shader, &self.pipeline_layout);
        let make = || sky_pipeline(&self.device, shader, layout, format, samples);
        self.skies[usize::from(hdr)].get_or_init(make).clone()
    }

    /// The pipelines that things with such a surface may need, now or once they turn see-through
    /// or are mirrored.
    fn kinds(&self, skinned: bool, look: &Look) -> impl Iterator<Item = Kind> {
        let look = *look;
        let targets = [false, true].map(|hdr| {
            self.targets[usize::from(hdr)]
                .load(Ordering::Relaxed)
                .then_some(hdr)
        });
        let ways = [(false, false), (true, false), (false, true), (true, true)];
        targets.into_iter().flatten().flat_map(move |hdr| {
            ways.map(|(blend, mirrored)| Kind {
                skinned,
                mirrored,
                double_sided: look.double_sided,
                blend: blend || look.blend,
                rare: look.rare(),
                hdr,
            })
        })
    }

    /// Reads a mesh and puts it on the graphics card.
    fn load(&self, source: &MeshSource) -> Loaded {
        let model = load(source)?;
        if let Some(p) = source.file() {
            note_size(p, &model);
        }
        let unread = model.unread.clone();
        let (layout, white) = (&self.material_layout, &self.white);
        let mesh = upload(&self.device, &self.queue, layout, white, model);
        Ok((mesh, unread))
    }

    /// [`Kit::load`], and all that is needed to draw it.
    fn load_ahead(&self, source: &MeshSource) -> Loaded {
        let loaded = self.load(source);
        if let Ok((mesh, _)) = &loaded {
            for part in &mesh.parts {
                for kind in self.kinds(mesh.skin.is_some(), &part.look) {
                    self.pipeline(kind);
                }
            }
        }
        loaded
    }
}

/// A mesh and which of its images can't be read, or why there is none.
type Loaded = Result<(GpuMesh, Vec<String>), String>;

/// A mesh that something wants to draw, or may later.
struct Held {
    saved: Saved,
    mesh: Slot<Loaded>,
    /// Whether a frame has asked for it, and whether it has been drawn.
    asked: bool,
    shown: bool,
}

impl Held {
    fn new(saved: Saved) -> Held {
        Held {
            saved,
            mesh: Slot::default(),
            asked: false,
            shown: false,
        }
    }

    fn get(&self) -> Option<&GpuMesh> {
        self.mesh.get()?.as_ref().ok().map(|(mesh, _)| mesh)
    }
}

/// A sky's picture on the graphics card, and the light it gives.
type LoadedSky = Result<(wgpu::TextureView, SkyLight), String>;

/// See [`crate::sky::irradiance`].
type SkyLight = [[f32; 4]; 9];

fn load_sky(device: &wgpu::Device, queue: &wgpu::Queue, path: &std::path::Path) -> LoadedSky {
    let png = noir_core::files::read(path).map_err(|e| e.to_string())?;
    let (w, h, px) = crate::decode_png(&png).map_err(|e| e.0)?;
    let light = |c: &[u8]| {
        let l = crate::linear([c[0], c[1], c[2], 255]);
        [l[0], l[1], l[2]]
    };
    let image = SkyImage {
        width: w as usize,
        height: h as usize,
        pixels: px.chunks(4).map(light).collect(),
    };
    let sh = crate::sky::irradiance(|d| crate::sky::sample(&image, d));
    Ok((sky_texture(device, queue, w, h, &px), sh))
}

/// A sky's picture that is on its way, by path and when it was saved.
type ComingSky = (PathBuf, Saved, Slot<LoadedSky>);

pub(crate) struct MeshPass {
    kit: Arc<Kit>,
    /// The pipelines that frames have used.
    pipelines: HashMap<Kind, wgpu::RenderPipeline>,
    /// Plain and skinned.
    /// Plain and skinned, then the same for parts with holes.
    shadow_pipeline: [wgpu::RenderPipeline; 4],
    /// Joint matrices of this frame's skinned instances, bound as group 1.
    /// One matrix per 4 texels, [`JOINTS_PER_ROW`] to a row (WebGL2 has no storage buffers).
    joints: wgpu::Texture,
    joint_rows: u32,
    joint_layout: wgpu::BindGroupLayout,
    joint_group: wgpu::BindGroup,
    /// For meshes without morph targets.
    no_moves: wgpu::TextureView,
    plain: wgpu::BindGroup,
    layout: wgpu::BindGroupLayout,
    shadow_view: wgpu::TextureView,
    shadow_sampler: wgpu::Sampler,
    sky_sampler: wgpu::Sampler,
    sky_view: wgpu::TextureView,
    /// The sky image now bound, by path and when it was saved: its light, or `None` if it failed to load.
    sky_image: Option<(PathBuf, Saved, Option<SkyLight>)>,
    sky_coming: Option<ComingSky>,
    /// The last sky's irradiance coefficients, kept while the sky is unchanged.
    sky_light: Option<(Sky, SkyLight)>,
    /// One layer view, uniform buffer and bind group per cascade.
    cascades: Vec<ShadowTarget>,
    /// The same for the views of lights, as many as a frame needed so far.
    lamps: Vec<ShadowTarget>,
    lamp_view: wgpu::TextureView,
    shadow_layout: wgpu::BindGroupLayout,
    globals: wgpu::Buffer,
    /// See [`Globals::tones`].
    tones: [[[f32; 4]; 64]; 2],
    group: wgpu::BindGroup,
    instances: wgpu::Buffer,
    capacity: u64,
    /// Last frame's instance data, kept so each frame reuses the memory.
    data: Vec<MeshInstance>,
    /// The [`Instances::id`] of what is in `instances`, or 0.
    sent: u64,
    /// The last frame's draw calls.
    plan: Option<Plan>,
    /// Every mesh read so far or on its way.
    meshes: HashMap<MeshSource, Held>,
    /// The depth buffer, with the size and sample count it was made for.
    depth: Option<(wgpu::TextureView, [u32; 2], u32)>,
}

impl MeshPass {
    pub(crate) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mesh.wgsl"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(include_str!("transform.wgsl"), include_str!("mesh.wgsl")).into(),
            ),
        });
        let uniform = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let joint_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("joints"),
            // The joints, and how morph targets move the mesh.
            entries: &[0, 1].map(|binding| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }),
        });
        let joints = numbers_texture(device, "joints", JOINTS_PER_ROW * 4, 1);
        let no_moves = view(&numbers_texture(device, "no morph targets", 1, 1));
        let joint_group = joint_group(device, &joint_layout, &view(&joints), &no_moves);
        let shadow_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow cascade"),
            entries: &[uniform(0)],
        });
        let (shadow_view, cascades) =
            shadow_map(device, &shadow_layout, SHADOW_SIZE, CASCADES as u32);
        // Few scenes need it, so it grows with the first frame that does.
        let (lamp_view, _) = shadow_map(device, &shadow_layout, 1, 1);
        let shadow_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shadow.wgsl"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(include_str!("transform.wgsl"), include_str!("shadow.wgsl")).into(),
            ),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mesh globals"),
            entries: &[
                uniform(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let map = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let material_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mesh material"),
            entries: &[
                entry(0, map),
                entry(1, map),
                entry(2, map),
                entry(3, map),
                entry(4, map),
                entry(
                    5,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
                entry(
                    6,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
            ],
        });
        let white = texture_view(device, queue, &(1, 1, vec![255; 4]), false);
        let shadow_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("shadow"),
                bind_group_layouts: &[
                    Some(&shadow_layout),
                    Some(&joint_layout),
                    Some(&material_layout),
                ],
                immediate_size: 0,
            });
        let kinds = [(false, false), (true, false), (false, true), (true, true)];
        let shadow_pipeline = kinds.map(|(skinned, cut)| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("shadow"),
                layout: Some(&shadow_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shadow_shader,
                    entry_point: Some(match (skinned, cut) {
                        (false, false) => "vs_shadow",
                        (true, false) => "vs_shadow_skinned",
                        (false, true) => "vs_cut",
                        (true, true) => "vs_cut_skinned",
                    }),
                    compilation_options: Default::default(),
                    buffers: &vertex_layouts(skinned),
                },
                // Both faces cast, so planes and open models shadow from either side.
                primitive: Default::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: Default::default(),
                    bias: wgpu::DepthBiasState {
                        constant: 2,
                        slope_scale: 2.0,
                        clamp: 0.0,
                    },
                }),
                multisample: Default::default(),
                fragment: cut.then(|| wgpu::FragmentState {
                    module: &shadow_shader,
                    entry_point: Some("fs_cut"),
                    compilation_options: Default::default(),
                    targets: &[],
                }),
                multiview_mask: None,
                cache: None,
            })
        });
        let plain = material_group(device, &material_layout, [&white; 5], &Look::default());
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mesh"),
            bind_group_layouts: &[Some(&layout), Some(&joint_layout), Some(&material_layout)],
            immediate_size: 0,
        });
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mesh globals"),
            size: size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let sky_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sky"),
            address_mode_u: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let blank = sky_texture(device, queue, 1, 1, &[0; 4]);
        let group = bind(
            device,
            &layout,
            &globals,
            &shadow_view,
            &shadow_sampler,
            &blank,
            &sky_sampler,
            &lamp_view,
        );
        MeshPass {
            kit: Arc::new(Kit {
                device: device.clone(),
                queue: queue.clone(),
                format,
                shader,
                pipeline_layout,
                material_layout,
                white,
                pipelines: Default::default(),
                skies: Default::default(),
                targets: Default::default(),
            }),
            pipelines: HashMap::new(),
            shadow_pipeline,
            joints,
            joint_rows: 1,
            joint_layout,
            joint_group,
            no_moves,
            plain,
            cascades,
            lamps: Vec::new(),
            lamp_view,
            shadow_layout,
            layout,
            shadow_view,
            shadow_sampler,
            sky_sampler,
            sky_view: blank,
            sky_image: None,
            sky_coming: None,
            sky_light: None,
            globals,
            tones: {
                let tones = |channel: usize| {
                    std::array::from_fn(|row| {
                        std::array::from_fn(|i| crate::linear([(row * 4 + i) as u8; 4])[channel])
                    })
                };
                [tones(0), tones(3)]
            },
            group,
            instances: instance_buffer(device, 256),
            capacity: 256,
            data: Vec::new(),
            sent: 0,
            plan: None,
            meshes: HashMap::new(),
            depth: None,
        }
    }

    /// Has `queue` make what the game may draw later: `models`, the built-in shapes and the sky,
    /// with post effects or without.
    pub(crate) fn prepare(&mut self, queue: &Queue, models: &[PathBuf], post: bool) {
        // A game with post effects may have levels without them.
        for hdr in [false, post] {
            self.kit.targets[usize::from(hdr)].store(true, Ordering::Relaxed);
            let kit = self.kit.clone();
            queue.later(Box::new(move || drop(kit.sky(hdr))));
        }
        for kind in self.kit.kinds(false, &Look::default()) {
            let kit = self.kit.clone();
            queue.later(Box::new(move || drop(kit.pipeline(kind))));
        }
        let budget = Budget::new();
        for path in models {
            let held = Held::new(saved(path));
            let source = MeshSource::File(path.clone());
            let (kit, mesh, budget) = (self.kit.clone(), held.mesh.clone(), budget.clone());
            self.meshes.insert(source.clone(), held);
            queue.later(Box::new(move || {
                let MeshSource::File(path) = &source else {
                    return;
                };
                let built_in = noir_core::files::find(noir_core::files::built_in(), path);
                let bytes = match built_in {
                    Some(b) => b.len() as u64,
                    None => std::fs::metadata(path).map_or(0, |m| m.len()),
                };
                if budget.take(bytes) {
                    mesh.get_or_init(|| kit.load_ahead(&source));
                }
            }));
        }
    }

    /// Records a pass that clears color and depth and draws `frame`. With
    /// `resolve`, `target` is a 4x multisampled HDR texture resolved into it.
    /// With a `later`, that makes new meshes, and they show once they are there.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        resolve: Option<&wgpu::TextureView>,
        clear: [f32; 4],
        frame: &Frame3d,
        later: Option<&Queue>,
    ) {
        let size = target.texture().size();
        let size = [size.width, size.height];
        let samples = target.texture().sample_count();
        let hdr = resolve.is_some();
        self.kit.targets[usize::from(hdr)].store(true, Ordering::Relaxed);
        let sky_pipeline = frame.sky.as_ref().map(|_| self.kit.sky(hdr));
        if self
            .depth
            .as_ref()
            .is_none_or(|(_, s, n)| *s != size || *n != samples)
        {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("depth"),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            self.depth = Some((texture.create_view(&Default::default()), size, samples));
        }
        // Spheres also come with less detail, for small ones on screen.
        let sphere = MeshSource::Shape("sphere".into());
        let sphere = frame.meshes.iter().position(|m| *m == sphere);
        let mut sources: Vec<&MeshSource> = frame.meshes.iter().collect();
        let coarse = COARSE.map(|(name, _)| MeshSource::Shape(name.into()));
        if sphere.is_some() {
            sources.extend(&coarse);
        }
        for &source in &sources {
            // shortcut: one file stat per model per frame, and only of the model itself; an edited texture or .bin beside it shows once the model is saved too.
            let now = source.file().and_then(|p| saved(p));
            let had = self.meshes.get(source).map(|h| (h.saved, h.shown));
            let edited = had.is_some_and(|(at, shown)| at != now && shown);
            if had.is_none_or(|(at, _)| at != now) {
                self.meshes.insert(source.clone(), Held::new(now));
            }
            let held = self.meshes.get_mut(source).expect("just added");
            if held.shown {
                continue;
            }
            // Built-in shapes take no time.
            match later.filter(|_| !edited && source.file().is_some()) {
                Some(queue) if held.mesh.get().is_none() => {
                    if !std::mem::replace(&mut held.asked, true) {
                        let (kit, mesh) = (self.kit.clone(), held.mesh.clone());
                        let source = source.clone();
                        queue.now(Box::new(move || {
                            mesh.get_or_init(|| kit.load_ahead(&source));
                        }));
                    }
                    continue;
                }
                _ => {}
            }
            match held.mesh.get_or_init(|| self.kit.load(source)) {
                Ok((_, unread)) => {
                    for why in unread {
                        eprintln!("mesh {source:?} is drawn without {why}.");
                    }
                }
                Err(e) => eprintln!("cannot draw mesh {source:?}: {e}. Skipping it."),
            }
            held.shown = true;
            self.plan = None;
        }

        self.prepare_sky(device, queue, frame.sky.as_ref(), later);
        let lamps = &frame.lamps[..frame.lamps.len().min(LAMP_VIEWS)];
        if lamps.len() > self.lamps.len() {
            (self.lamp_view, self.lamps) =
                shadow_map(device, &self.shadow_layout, LAMP_SIZE, lamps.len() as u32);
            self.group = bind(
                device,
                &self.layout,
                &self.globals,
                &self.shadow_view,
                &self.shadow_sampler,
                &self.sky_view,
                &self.sky_sampler,
                &self.lamp_view,
            );
        }
        queue.write_buffer(
            &self.globals,
            0,
            bytemuck::bytes_of(&{
                let s = frame.shadows;
                let mut g = Globals {
                    view_proj: frame.view_proj,
                    light: frame.light,
                    count: [frame.lights.len().min(MAX_LIGHTS) as u32, 0, 0, 0],
                    lights: [GpuLight::default(); MAX_LIGHTS],
                    cascades: s.map_or([[[0.0; 4]; 4]; CASCADES], |s| s.view_proj),
                    splits: s.map_or([0.0; 4], |s| [s.splits[0], s.splits[1], s.splits[2], 1.0]),
                    texel: s.map_or([0.0; 4], |s| [s.texel[0], s.texel[1], s.texel[2], 0.0]),
                    eye: [frame.eye[0], frame.eye[1], frame.eye[2], 1.0],
                    inv_view_proj: glam::Mat4::from_cols_array_2d(&frame.view_proj)
                        .inverse()
                        .to_cols_array_2d(),
                    sky_top: [0.0; 4],
                    sky_horizon: [0.0; 4],
                    sky_ground: [0.0; 4],
                    sh: [[0.0; 4]; 9],
                    tones: self.tones,
                    lamps: [[[0.0; 4]; 4]; LAMP_VIEWS],
                    sun: [frame.sun[0], frame.sun[1], frame.sun[2], 0.0],
                };
                for (slot, l) in g.lamps.iter_mut().zip(lamps) {
                    *slot = l.view_proj;
                }
                if let Some(sky) = &frame.sky {
                    let mode = if self.sky_image.as_ref().is_some_and(|(_, _, i)| i.is_some()) {
                        2.0
                    } else {
                        1.0
                    };
                    let [t, h, gr] =
                        [sky.top, sky.horizon, sky.ground].map(|c| [c[0], c[1], c[2], 0.0]);
                    (g.sky_top, g.sky_horizon, g.sky_ground) = ([t[0], t[1], t[2], mode], h, gr);
                    g.sh = self.sky_light.as_ref().map_or([[0.0; 4]; 9], |(_, sh)| *sh);
                }
                for (slot, l) in g.lights.iter_mut().zip(&frame.lights) {
                    *slot = *l;
                }
                g
            }),
        );
        let models: Vec<Option<&GpuMesh>> =
            sources.iter().map(|k| self.meshes.get(*k)?.get()).collect();
        let rest = Frame3d {
            instances: Default::default(),
            ..frame.clone()
        };
        let of = (frame.instances.id, rest, size, samples);
        let last = self.plan.take().filter(|p| p.of.0 != 0 && p.of == of);
        let plan = last.unwrap_or_else(|| {
            // Which of `sources` each instance draws, if that isn't always its own mesh.
            let (all, uses) = &*frame.instances.lists;
            let drawn: Vec<u32> = sphere.map_or(Vec::new(), |sphere| {
                let radius = radius_on_screen(frame, size[1] as f32);
                let pick = |(i, u): (&MeshInstance, &MeshUse)| {
                    if u.mesh as usize != sphere {
                        return u.mesh;
                    }
                    match coarser(radius(i, u.shadow_only())) {
                        0 => sphere as u32,
                        n => (frame.meshes.len() + n - 1) as u32,
                    }
                };
                all.iter().zip(uses).map(pick).collect()
            });
            let mesh = |i: usize| drawn.get(i).copied().unwrap_or(uses[i].mesh) as usize;
            // Group instances by mesh and by how they draw, so each group is one draw call per part.
            let group = |i: usize| mesh(i) << 3 | usize::from(uses[i].how);
            // They came in order, but spheres of different detail may be mixed now.
            let mut order: Vec<u32> = Vec::new();
            let (mut runs, sorted) = match frame.instances.grouped && drawn.is_empty() {
                true => (grouped_runs(uses), true),
                false => runs(all.len(), group),
            };
            if !sorted {
                order.reserve(all.len());
                let mut joined: Vec<Range<usize>> = Vec::new();
                for r in runs {
                    let (from, g) = (order.len(), group(r.start));
                    order.extend(r.start as u32..r.end as u32);
                    match joined.last_mut() {
                        Some(run) if group(order[run.start] as usize) == g => run.end = order.len(),
                        _ => joined.push(from..order.len()),
                    }
                }
                runs = joined;
            }
            let at = |k: usize| order.get(k).map_or(k, |i| *i as usize);
            let nth = |k: usize| &all[at(k)];
            let mesh = |k: usize| mesh(at(k));
            let mut palette: Vec<[[f32; 4]; 4]> = Vec::new();
            let mut data = std::mem::take(&mut self.data);
            data.clear();
            let skin_of = |run: &Range<usize>| {
                let model = models.get(mesh(run.start)).copied().flatten()?;
                Some(&model.skin.as_ref()?.0)
            };
            // In order, they go to the GPU as they are, and stay there while nothing changes. Copies come
            // after them, and so do those with joints, because their joints are elsewhere in every frame.
            let as_is = order.is_empty();
            // How many there are before the first in `data`.
            let before = if as_is { all.len() } else { 0 };
            // The runs that `data` has, and where they start in it.
            let mut copied: Vec<(Range<usize>, usize)> = Vec::new();
            for run in &runs {
                let skin = skin_of(run);
                if as_is && skin.is_none() {
                    continue;
                }
                let skin = skin.filter(|s| !s.still());
                if as_is {
                    copied.push((run.clone(), data.len()));
                }
                // All that stand still share the same joints.
                let mut rest = None;
                data.extend(run.clone().map(|k| {
                    let i = nth(k);
                    // Without an animation a skinned model stands in its rest pose, not its raw bind-space vertices.
                    let pose = skin.map_or(u32::MAX, |skin| {
                        let base = palette.len() as u32;
                        match frame.poses.get(i.pose as usize) {
                            Some(p) => skin.pose(&p.clip, p.time, p.looping, &mut palette),
                            None if rest.is_some() => return rest.unwrap_or(base),
                            None => {
                                skin.rest_pose(&mut palette);
                                rest = Some(base);
                            }
                        }
                        base
                    });
                    MeshInstance { pose, ..*i }
                }));
            }
            // Where the `k`th is in the buffer. Runs that go together there are together here, too.
            let slot = |k: usize| match copied.iter().find(|(run, _)| run.contains(&k)) {
                Some((run, at)) => before + at + k - run.start,
                None => k,
            };
            let row = |data: &[MeshInstance], k: usize| match slot(k) {
                k if k < before => all[k],
                k => data[k - before],
            };
            let how = |k: usize| &uses[at(k)];
            let kind = |i: &MeshUse, m: &GpuMesh, p: &GpuPart, blend| Kind {
                skinned: m.skin.is_some(),
                mirrored: i.mirrored(),
                double_sided: p.look.double_sided,
                blend,
                rare: p.look.rare(),
                hdr,
            };
            // Solid parts draw first, in any order, since depth sorts them out.
            let mut batches: Vec<Batch> = Vec::new();
            // Then see-through ones from the farthest to the nearest: distance, instance, part.
            let mut glass: Vec<(f32, usize, usize)> = Vec::new();
            let eye = Vec3::from(frame.eye);
            for instances in runs.iter().cloned() {
                let first = how(instances.start);
                let Some(m) = models.get(mesh(instances.start)).copied().flatten() else {
                    continue;
                };
                if first.shadow_only() {
                    continue;
                }
                for (part, p) in m.parts.iter().enumerate() {
                    if first.see_through() || p.look.blend {
                        glass.extend(
                            instances
                                .clone()
                                .map(|k| (nth(k).place(p.center).distance_squared(eye), k, part)),
                        );
                    } else {
                        batches.push(Batch {
                            kind: kind(first, m, p, false),
                            mesh: mesh(instances.start),
                            part,
                            instances: {
                                let from = slot(instances.start) as u32;
                                from..from + instances.len() as u32
                            },
                        });
                    }
                }
            }
            // shortcut: sorted by each part's middle, so see-through parts that cross or surround each other can still blend in the wrong order.
            glass.sort_by(|a, b| b.0.total_cmp(&a.0));
            let solid = batches.len();
            for (_, k, part) in glass {
                let (i, mesh, at) = (how(k), mesh(k), (before + data.len()) as u32);
                let Some(m) = models[mesh] else {
                    continue;
                };
                data.push(row(&data, k));
                let kind = kind(i, m, &m.parts[part], true);
                match batches[solid..].last_mut() {
                    Some(b) if (b.kind, b.mesh, b.part) == (kind, mesh, part) => {
                        b.instances.end = at + 1;
                    }
                    _ => batches.push(Batch {
                        kind,
                        mesh,
                        part,
                        instances: at..at + 1,
                    }),
                }
            }
            // Every sphere there is, from fine to coarse, as indices into `sources`.
            let spheres: Vec<usize> = sphere
                .into_iter()
                .chain(frame.meshes.len()..sources.len())
                .collect();
            let texel = frame.shadows.map_or([1.0; CASCADES], |s| s.texel);
            // What each cascade draws: a mesh and a run of the instance buffer.
            let mut shadows: [Vec<Run>; CASCADES] = Default::default();
            for runs in runs.chunk_by(|a, b| mesh(a.start) == mesh(b.start)) {
                let (start, end) = (runs[0].start, runs[runs.len() - 1].end);
                let own = mesh(start);
                let on_screen = spheres.iter().position(|s| *s == own);
                let cascades = if frame.shadows.is_some() { CASCADES } else { 0 };
                for (cascade, draws) in shadows.iter_mut().enumerate().take(cascades) {
                    let casts = |k: usize| how(k).casts >> cascade & 1 == 1;
                    let Some(on_screen) = on_screen else {
                        let chosen = start..end;
                        draws.extend(
                            few(chosen, casts, before, slot, &mut data, row).map(|r| (own, r)),
                        );
                        continue;
                    };
                    // A sphere can be coarser here, by how many texels of the shadow map it covers.
                    let shape = |i: &MeshInstance| {
                        let r = 0.5 * i.scale.iter().fold(0.0f32, |m, a| m.max(a.abs()));
                        coarser(r / texel[cascade]).max(on_screen)
                    };
                    for (level, mesh) in spheres.iter().enumerate().skip(on_screen) {
                        let fits = |k: usize| casts(k) && shape(nth(k)) == level;
                        let drawn = few(start..end, fits, before, slot, &mut data, row);
                        draws.extend(drawn.map(|r| (*mesh, r)));
                    }
                }
            }
            // And what each light with shadows sees.
            let mut lit: Vec<Vec<Run>> = vec![Vec::new(); lamps.len()];
            for (view, (lamp, draws)) in lamps.iter().zip(&mut lit).enumerate() {
                let own = lamp.own as usize;
                let own = match order.is_empty() {
                    true => own,
                    false => order
                        .iter()
                        .position(|i| *i as usize == own)
                        .unwrap_or(usize::MAX),
                };
                let casts = |k: usize| how(k).lamps >> view & 1 == 1;
                for run in &runs {
                    // `few` may add some that aren't needed, but never the light's own.
                    let parts = match run.contains(&own) {
                        true => [run.start..own, own + 1..run.end],
                        false => [run.clone(), 0..0],
                    };
                    for part in parts {
                        let drawn = few(part, casts, before, slot, &mut data, row);
                        draws.extend(drawn.map(|r| (mesh(run.start), r)));
                    }
                }
            }
            for b in &batches {
                let made = self.pipelines.entry(b.kind);
                made.or_insert_with(|| self.kit.pipeline(b.kind));
            }
            let rows = (palette.len() as u32).div_ceil(JOINTS_PER_ROW);
            if rows > self.joint_rows {
                self.joint_rows = rows.next_power_of_two();
                self.joints =
                    numbers_texture(device, "joints", JOINTS_PER_ROW * 4, self.joint_rows);
                let joints = view(&self.joints);
                self.joint_group = joint_group(device, &self.joint_layout, &joints, &self.no_moves);
            }
            if rows > 0 {
                palette.resize((rows * JOINTS_PER_ROW) as usize, [[0.0; 4]; 4]);
                write_numbers(
                    queue,
                    &self.joints,
                    bytemuck::cast_slice(palette.as_flattened()),
                );
            }
            let count = (before + data.len()) as u64;
            if count > self.capacity {
                self.capacity = count.next_power_of_two();
                self.instances = instance_buffer(device, self.capacity);
                self.sent = 0;
            }
            let sent = if as_is { frame.instances.id } else { 0 };
            if as_is && !all.is_empty() && (sent == 0 || sent != self.sent) {
                let before = frame.instances.before.as_ref();
                let before = before.filter(|b| b.id == self.sent);
                let rest = before.map_or(0, |b| b.rest.min(all.len()));
                // Only what changed, if the rest is there already. Those near each other go together,
                // since each write takes a while.
                let mut parts: Vec<Range<usize>> = Vec::new();
                let which = before.iter().flat_map(|b| b.which.iter());
                for i in which.map(|i| *i as usize).take_while(|i| *i < rest) {
                    match parts.last_mut() {
                        Some(last) if i < last.end + 64 => last.end = i + 1,
                        _ => parts.push(i..i + 1),
                    }
                }
                if parts.len() > 64 {
                    parts.clear();
                    parts.push(0..rest);
                }
                if rest < all.len() {
                    parts.push(rest..all.len());
                }
                for part in parts {
                    let from = (part.start * size_of::<MeshInstance>()) as u64;
                    queue.write_buffer(&self.instances, from, bytemuck::cast_slice(&all[part]));
                }
            }
            self.sent = sent;
            if !data.is_empty() {
                let from = (before * size_of::<MeshInstance>()) as u64;
                queue.write_buffer(&self.instances, from, bytemuck::cast_slice(&data));
            }
            self.data = data;
            Plan {
                batches,
                shadows,
                lit,
                of,
            }
        });
        // Meshes with morph targets bring those along with the joints.
        let joints: Vec<Option<wgpu::BindGroup>> = models
            .iter()
            .map(|m| {
                let moves = m.as_ref()?.moves.as_ref()?;
                let joints = view(&self.joints);
                Some(joint_group(device, &self.joint_layout, &joints, moves))
            })
            .collect();
        let joints = |mesh: usize| joints[mesh].as_ref().unwrap_or(&self.joint_group);
        let suns = frame.shadows.iter().flat_map(|s| &s.view_proj);
        let suns = self.cascades.iter().zip(suns).zip(&plan.shadows);
        let views = lamps.iter().map(|l| &l.view_proj);
        let lit = self.lamps.iter().zip(views).zip(&plan.lit);
        for (((view, buffer, group), m), draws) in suns.chain(lit) {
            queue.write_buffer(buffer, 0, bytemuck::cast_slice(m));
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, group, &[]);
            pass.set_bind_group(1, &self.joint_group, &[]);
            pass.set_bind_group(2, &self.plain, &[]);
            pass.set_vertex_buffer(1, self.instances.slice(..));
            for (mesh, instances) in draws {
                if let Some(m) = models.get(*mesh).copied().flatten() {
                    let skinned = usize::from(m.skin.is_some());
                    m.bind(&mut pass, joints(*mesh));
                    if !m.parts.iter().any(|p| p.look.cut) {
                        pass.set_pipeline(&self.shadow_pipeline[skinned]);
                        pass.draw_indexed(0..m.count, 0, instances.clone());
                        continue;
                    }
                    for p in &m.parts {
                        let cut = usize::from(p.look.cut);
                        pass.set_pipeline(&self.shadow_pipeline[skinned + 2 * cut]);
                        if p.look.cut {
                            pass.set_bind_group(2, p.material.as_ref().unwrap_or(&self.plain), &[]);
                        }
                        pass.draw_indexed(p.indices.clone(), 0, instances.clone());
                    }
                }
            }
        }

        let [r, g, b, a] = clear.map(f64::from);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("meshes"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: resolve,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a }),
                    store: if resolve.is_some() {
                        wgpu::StoreOp::Discard
                    } else {
                        wgpu::StoreOp::Store
                    },
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.depth.as_ref().unwrap().0,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, &self.group, &[]);
        pass.set_bind_group(1, &self.joint_group, &[]);
        pass.set_bind_group(2, &self.plain, &[]);
        if let Some(sky) = &sky_pipeline {
            pass.set_pipeline(sky);
            pass.draw(0..3, 0..1);
        }
        pass.set_vertex_buffer(1, self.instances.slice(..));
        let (mut pipeline, mut mesh) = (None, None);
        for b in &plan.batches {
            let Some(m) = models[b.mesh] else {
                continue;
            };
            if pipeline.replace(b.kind) != Some(b.kind) {
                pass.set_pipeline(&self.pipelines[&b.kind]);
            }
            if mesh.replace(b.mesh) != Some(b.mesh) {
                m.bind(&mut pass, joints(b.mesh));
            }
            let p = &m.parts[b.part];
            pass.set_bind_group(2, p.material.as_ref().unwrap_or(&self.plain), &[]);
            pass.draw_indexed(p.indices.clone(), 0, b.instances.clone());
        }
        drop(pass);
        self.plan = Some(plan);
    }

    /// Loads a new or edited sky image and rebinds it, and recomputes the sky's light
    /// when the sky changed.
    fn prepare_sky(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        sky: Option<&Sky>,
        later: Option<&Queue>,
    ) {
        let Some(sky) = sky else {
            return;
        };
        let path = sky.image.clone();
        let now = path.as_deref().and_then(saved);
        if self.sky_image.as_ref().map(|(p, at, _)| (p, *at)) != path.as_ref().map(|p| (p, now)) {
            let coming = path.as_ref().map(|p| {
                let same = |c: &ComingSky| c.0 == *p && c.1 == now;
                if let Some(c) = self.sky_coming.as_ref().filter(|c| same(c)) {
                    return c.2.clone();
                }
                let slot = Slot::<LoadedSky>::default();
                self.sky_coming = Some((p.clone(), now, slot.clone()));
                if let Some(jobs) = later {
                    let (kit, path, slot) = (self.kit.clone(), p.clone(), slot.clone());
                    jobs.now(Box::new(move || {
                        slot.get_or_init(|| load_sky(&kit.device, &kit.queue, &path));
                    }));
                }
                slot
            });
            // The last one stays until the new one is there.
            let there = later.is_none() || coming.as_ref().is_none_or(|c| c.get().is_some());
            if there {
                let loaded = path.as_ref().zip(coming.as_ref()).and_then(|(p, slot)| {
                    let load = || load_sky(device, queue, p);
                    let loaded = slot.get_or_init(load).as_ref();
                    let failed = |e: &&String| {
                        eprintln!(
                            "cannot load sky `{}`: {e}. Using the gradient.",
                            p.display()
                        )
                    };
                    loaded.inspect_err(failed).ok().cloned()
                });
                let (view, light) = match loaded {
                    Some((view, sh)) => (view, Some(sh)),
                    None => (sky_texture(device, queue, 1, 1, &[0; 4]), None),
                };
                self.group = bind(
                    device,
                    &self.layout,
                    &self.globals,
                    &self.shadow_view,
                    &self.shadow_sampler,
                    &view,
                    &self.sky_sampler,
                    &self.lamp_view,
                );
                self.sky_view = view;
                self.sky_image = path.map(|p| (p, now, light));
                self.sky_coming = None;
                self.sky_light = None;
            }
        }
        if self.sky_light.as_ref().is_none_or(|(s, _)| s != sky) {
            let light = self.sky_image.as_ref().and_then(|(_, _, light)| *light);
            let gradient = || crate::sky::irradiance(|d| crate::sky::gradient(sky, d));
            self.sky_light = Some((sky.clone(), light.unwrap_or_else(gradient)));
        }
    }
}

impl MeshInstance {
    /// Where a point of its mesh is in the world, as transform.wgsl has it.
    fn place(&self, p: Vec3) -> Vec3 {
        let [yaw, pitch, roll] = self.rot;
        let turn = Mat3::from_euler(glam::EulerRot::YXZ, yaw, pitch, roll);
        turn * (p * Vec3::from(self.scale)) + Vec3::from(self.at)
    }
}

impl GpuMesh {
    /// Binds its vertices, joints and indices, for drawing instances of it.
    fn bind(&self, pass: &mut wgpu::RenderPass, joints: &wgpu::BindGroup) {
        if let Some((_, s)) = &self.skin {
            pass.set_vertex_buffer(2, s.slice(..));
            pass.set_bind_group(1, joints, &[]);
        }
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
    }
}

/// A mesh pipeline for one color format and sample count.
fn mesh_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
    format: wgpu::TextureFormat,
    samples: u32,
    kind: Kind,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("mesh"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(if kind.skinned {
                "vs_skinned"
            } else {
                "vs_main"
            }),
            compilation_options: Default::default(),
            buffers: &vertex_layouts(kind.skinned),
        },
        primitive: wgpu::PrimitiveState {
            front_face: if kind.mirrored {
                wgpu::FrontFace::Cw
            } else {
                wgpu::FrontFace::Ccw
            },
            cull_mode: (!kind.double_sided).then_some(wgpu::Face::Back),
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH,
            // See-through surfaces don't hide what is behind them.
            depth_write_enabled: Some(!kind.blend),
            depth_compare: Some(wgpu::CompareFunction::Less),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: samples,
            ..Default::default()
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: &[("RARE", f64::from(u8::from(kind.rare)))],
                ..Default::default()
            },
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: kind.blend.then_some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// The pipeline that fills the background with the sky.
fn sky_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
    format: wgpu::TextureFormat,
    samples: u32,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("sky"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_sky"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: samples,
            ..Default::default()
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_sky"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

const VERTEX_ATTRS: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![
    0 => Float32x3, 1 => Float32x3, 7 => Float32x4, 8 => Float32x2, 11 => Float32x2, 14 => Float32x2, 13 => Float32
];
const SKIN_ATTRS: [wgpu::VertexAttribute; 3] =
    wgpu::vertex_attr_array![9 => Uint32x4, 10 => Float32x4, 15 => Uint32x2];
// Color and pbr are packed into one number each, which the shader takes apart:
// a Radeon Pro WX 2100 reads Uint8x4 and Snorm16x2 slowly for every vertex.
const INSTANCE_ATTRS: [wgpu::VertexAttribute; 6] = wgpu::vertex_attr_array![
    2 => Float32x3, 12 => Float32x3, 3 => Float32x3, 4 => Uint32, 5 => Uint32, 6 => Uint32
];

/// Mesh vertices, instances, and for skinned pipelines the joints and weights.
fn vertex_layouts(skinned: bool) -> Vec<Option<wgpu::VertexBufferLayout<'static>>> {
    let mut v = vec![
        Some(wgpu::VertexBufferLayout {
            array_stride: size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &VERTEX_ATTRS,
        }),
        Some(wgpu::VertexBufferLayout {
            array_stride: size_of::<MeshInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &INSTANCE_ATTRS,
        }),
    ];
    if skinned {
        v.push(Some(wgpu::VertexBufferLayout {
            array_stride: size_of::<SkinVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &SKIN_ATTRS,
        }));
    }
    v
}

#[allow(clippy::too_many_arguments)]
fn bind(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    globals: &wgpu::Buffer,
    shadow: &wgpu::TextureView,
    shadow_sampler: &wgpu::Sampler,
    sky: &wgpu::TextureView,
    sky_sampler: &wgpu::Sampler,
    lamps: &wgpu::TextureView,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("mesh globals"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: globals.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(shadow),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(shadow_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(sky),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::Sampler(sky_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::TextureView(lamps),
            },
        ],
    })
}

/// An sRGB texture from RGBA8 pixels, for the sky.
fn sky_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> wgpu::TextureView {
    use wgpu::util::DeviceExt;
    device
        .create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("sky"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            rgba,
        )
        .create_view(&Default::default())
}

const JOINTS_PER_ROW: u32 = 256;

/// A texture that the vertex shader reads numbers from, four to a texel.
fn numbers_texture(device: &wgpu::Device, label: &str, wide: u32, rows: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: wide,
            height: rows,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

/// Fills the first rows of a [`numbers_texture`].
fn write_numbers(queue: &wgpu::Queue, texture: &wgpu::Texture, numbers: &[[f32; 4]]) {
    let wide = texture.width();
    let rows = numbers.len() as u32 / wide;
    queue.write_texture(
        texture.as_image_copy(),
        bytemuck::cast_slice(numbers),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(wide * 16),
            rows_per_image: Some(rows),
        },
        wgpu::Extent3d {
            width: wide,
            height: rows,
            depth_or_array_layers: 1,
        },
    );
}

fn view(texture: &wgpu::Texture) -> wgpu::TextureView {
    texture.create_view(&Default::default())
}

fn joint_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    joints: &wgpu::TextureView,
    moves: &wgpu::TextureView,
) -> wgpu::BindGroup {
    let entry = |(binding, view)| wgpu::BindGroupEntry {
        binding,
        resource: wgpu::BindingResource::TextureView(view),
    };
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("joints"),
        layout,
        entries: &[(0, joints), (1, moves)].map(entry),
    })
}

fn instance_buffer(device: &wgpu::Device, capacity: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("mesh instances"),
        size: capacity * size_of::<MeshInstance>() as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// A mesh texture with its mip chain. Levels over the device's size limit are
/// left out. `srgb` for colors, not for numbers such as roughness.
fn texture_view(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    image: &crate::gltf_mesh::Pixels,
    srgb: bool,
) -> wgpu::TextureView {
    let max = device.limits().max_texture_dimension_2d;
    let levels: Vec<_> = mips(image.clone())
        .into_iter()
        .skip_while(|(w, h, _)| *w > max || *h > max)
        .collect();
    let (w, h, _) = levels[0];
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("mesh texture"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: levels.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: if srgb {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        },
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    for (level, (w, h, px)) in levels.iter().enumerate() {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: level as u32,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            px,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(*h),
            },
            wgpu::Extent3d {
                width: *w,
                height: *h,
                depth_or_array_layers: 1,
            },
        );
    }
    texture.create_view(&Default::default())
}

/// What a part's surface is like, as mesh.wgsl has it.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Material {
    /// Linear RGB, then how far the normal map bends the surface.
    emissive: [f32; 4],
    /// Occlusion strength, then 1 for a normal map, then 1 for unlit, then a bit for each map on `uv2` and one for glass.
    more: [f32; 4],
}

/// A part's textures, bound with the sampler its glTF asks for.
fn material_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    maps: [&wgpu::TextureView; 5],
    look: &Look,
) -> wgpu::BindGroup {
    use wgpu::util::DeviceExt;
    let sampler = look.sampler;
    let [r, g, b] = look.emissive;
    let flag = |on: bool| f32::from(u8::from(on));
    let material = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("mesh material"),
        contents: bytemuck::bytes_of(&Material {
            emissive: [r, g, b, look.bump],
            more: [
                look.occlusion,
                flag(look.maps[NORMAL_MAP].is_some()),
                flag(look.unlit),
                (0..5)
                    .map(|i| flag(look.second[i]) * (1 << i) as f32)
                    .sum::<f32>()
                    + flag(look.glass) * 32.0,
            ],
        }),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let filter = |nearest| {
        if nearest {
            wgpu::FilterMode::Nearest
        } else {
            wgpu::FilterMode::Linear
        }
    };
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("mesh texture"),
        address_mode_u: sampler.wrap[0],
        address_mode_v: sampler.wrap[1],
        mag_filter: filter(sampler.nearest[0]),
        min_filter: filter(sampler.nearest[1]),
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        lod_max_clamp: if sampler.mipmaps { 32.0 } else { 0.0 },
        ..Default::default()
    });
    let mut entries: Vec<_> = maps
        .iter()
        .zip(0..)
        .map(|(view, binding)| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(view),
        })
        .collect();
    entries.extend([
        wgpu::BindGroupEntry {
            binding: 5,
            resource: wgpu::BindingResource::Sampler(&sampler),
        },
        wgpu::BindGroupEntry {
            binding: 6,
            resource: material.as_entire_binding(),
        },
    ]);
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("mesh material"),
        layout,
        entries: &entries,
    })
}

/// The image and each half-size level below it, down to 1x1.
// shortcut: averages the sRGB bytes rather than linear light, so distant texture detail comes out slightly dark; average in linear if that shows.
fn mips(image: crate::gltf_mesh::Pixels) -> Vec<crate::gltf_mesh::Pixels> {
    let mut out = vec![image];
    loop {
        let (w, h, px) = out.last().unwrap();
        let (w, h) = (*w, *h);
        if w == 1 && h == 1 {
            return out;
        }
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut next = vec![0u8; (nw * nh * 4) as usize];
        for y in 0..nh {
            for x in 0..nw {
                for c in 0..4 {
                    let sum: u32 = [(0, 0), (1, 0), (0, 1), (1, 1)]
                        .iter()
                        .map(|(dx, dy)| {
                            let (sx, sy) = ((x * 2 + dx).min(w - 1), (y * 2 + dy).min(h - 1));
                            u32::from(px[((sy * w + sx) * 4 + c) as usize])
                        })
                        .sum();
                    next[((y * nw + x) * 4 + c) as usize] = (sum / 4) as u8;
                }
            }
        }
        out.push((nw, nh, next));
    }
}

fn upload(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    white: &wgpu::TextureView,
    model: crate::gltf_mesh::Model,
) -> GpuMesh {
    use wgpu::util::DeviceExt;
    let crate::gltf_mesh::Model {
        vertices,
        indices,
        skin,
        parts,
        images,
        mut morphs,
        unread: _,
    } = model;
    // Each image is uploaded once as colors and once as numbers, however many parts use it.
    let mut views: HashMap<(usize, bool), wgpu::TextureView> = HashMap::new();
    for p in &parts {
        for (map, i) in p.look.maps.iter().enumerate() {
            let srgb = matches!(map, BASE_MAP | EMISSIVE_MAP);
            if let Some(i) = *i
                && let Some(Some(img)) = images.get(i)
            {
                views
                    .entry((i, srgb))
                    .or_insert_with(|| texture_view(device, queue, img, srgb));
            }
        }
    }
    let parts = parts
        .into_iter()
        .map(|p| GpuPart {
            material: (p.look
                != Look {
                    double_sided: p.look.double_sided,
                    blend: p.look.blend,
                    cut: p.look.cut,
                    ..Look::default()
                })
            .then(|| {
                let maps = std::array::from_fn(|map| {
                    let srgb = matches!(map, BASE_MAP | EMISSIVE_MAP);
                    p.look.maps[map]
                        .and_then(|i| views.get(&(i, srgb)))
                        .unwrap_or(white)
                });
                material_group(device, layout, maps, &p.look)
            }),
            indices: p.indices,
            look: p.look,
            center: p.center,
        })
        .collect();
    let moves = (!morphs.is_empty()).then(|| {
        let rows = (morphs.len() as u32).div_ceil(crate::morph::ROW);
        // A browser may have room for less. What is past the end doesn't move.
        let rows = rows.min(device.limits().max_texture_dimension_2d);
        let texture = numbers_texture(device, "morph targets", crate::morph::ROW, rows);
        morphs.resize((rows * crate::morph::ROW) as usize, [0.0; 4]);
        write_numbers(queue, &texture, &morphs);
        view(&texture)
    });
    GpuMesh {
        parts,
        moves,
        vertices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mesh vertices"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        }),
        indices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mesh indices"),
            contents: bytemuck::cast_slice(&indices),
            usage: wgpu::BufferUsages::INDEX,
        }),
        count: indices.len() as u32,
        skin: skin.map(|(skin, v)| {
            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("mesh skin"),
                contents: bytemuck::cast_slice(&v),
                usage: wgpu::BufferUsages::VERTEX,
            });
            (skin, buffer)
        }),
    }
}

/// Built-in spheres with fewer triangles, and the radius on screen in pixels
/// below which each stands in for the full one. There its outline is less
/// than a tenth of a pixel off.
const COARSE: [(&str, f32); 3] = [("sphere 16", 12.0), ("sphere 8", 3.0), ("sphere 4", 1.5)];

/// Which sphere stands in for one of `radius` pixels: 0 for the full one, then
/// those of [`COARSE`].
fn coarser(radius: f32) -> usize {
    COARSE
        .iter()
        .rposition(|(_, below)| radius < *below)
        .map_or(0, |l| l + 1)
}

/// Which rows of the instance buffer to draw for the ones of `all` that `casts` picks. `data` has
/// the rows from `before` on, and `row` finds any of them. When few
/// of them do, copying those to the end of `data` costs less than drawing all. One too many does
/// no harm: it is outside, or a sphere that's also drawn as another of its shapes.
fn few(
    all: Range<usize>,
    casts: impl Fn(usize) -> bool,
    before: usize,
    slot: impl Fn(usize) -> usize,
    data: &mut Vec<MeshInstance>,
    row: impl Fn(&[MeshInstance], usize) -> MeshInstance,
) -> Option<Range<u32>> {
    let count = all.clone().filter(|k| casts(*k)).count();
    if count == 0 {
        return None;
    }
    if count * 2 > all.len() {
        let from = slot(all.start);
        return Some(from as u32..(from + all.len()) as u32);
    }
    let from = before + data.len();
    for k in all.filter(|k| casts(*k)) {
        let i = row(data, k);
        data.push(i);
    }
    Some(from as u32..(before + data.len()) as u32)
}

/// Gives how many pixels wide a sphere's radius is, on a screen `height`
/// pixels high. A stretched one counts as its longest side.
fn radius_on_screen(frame: &Frame3d, height: f32) -> impl Fn(&MeshInstance, bool) -> f32 {
    let view_proj = glam::Mat4::from_cols_array_2d(&frame.view_proj);
    let ahead = view_proj.row(3);
    let zoom = view_proj.row(1).truncate().length() * height / 2.0;
    let eye = Vec3::from(frame.eye);
    move |i, shadow_only| {
        let c = Vec3::from(i.at);
        let r = 0.5 * i.scale.iter().fold(0.0f32, |m, a| m.max(a.abs()));
        // What only casts a shadow can be behind the camera.
        let far = match shadow_only {
            true => c.distance(eye),
            false => ahead.dot(c.extend(1.0)),
        };
        if far > r {
            r * zoom / (far - r)
        } else {
            f32::INFINITY
        }
    }
}

fn load(source: &MeshSource) -> Result<crate::gltf_mesh::Model, String> {
    match source {
        MeshSource::Shape(s) => shape(s)
            .map(|(v, i)| crate::gltf_mesh::Model::plain(v, i))
            .ok_or_else(|| format!("no built-in shape `{s}`; use cube, sphere or plane")),
        MeshSource::File(p) => crate::gltf_mesh::load(p),
        MeshSource::Unlit(source) => {
            let mut model = load(source)?;
            for part in &mut model.parts {
                part.look.unlit = true;
            }
            Ok(model)
        }
    }
}

/// A built-in shape, centred on the origin, 1 unit across, counter-clockwise
/// front faces.
pub(crate) fn shape(name: &str) -> Option<(Vec<Vertex>, Vec<u32>)> {
    let mut v = Vec::new();
    let mut i = Vec::new();
    match name {
        "cube" => {
            // Each face: normal, and two axes spanning it (u x w = normal).
            let faces: [([f32; 3], [f32; 3], [f32; 3]); 6] = [
                ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
                ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
                ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
                ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
                ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
                ([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            ];
            for (n, u, w) in faces {
                let base = v.len() as u32;
                for (a, b) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                    let pos = std::array::from_fn(|k| 0.5 * (n[k] + a * u[k] + b * w[k]));
                    v.push(Vertex {
                        pos,
                        normal: n,
                        color: [1.0; 4],
                        mr: [0.0, 1.0],
                        uv: [0.0; 2],
                        uv2: [0.0; 2],
                        cutoff: -1.0,
                    });
                }
                i.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
            }
        }
        "plane" => {
            for (x, z) in [(-0.5, 0.5), (0.5, 0.5), (0.5, -0.5), (-0.5, -0.5)] {
                v.push(Vertex {
                    pos: [x, 0.0, z],
                    normal: [0.0, 1.0, 0.0],
                    color: [1.0; 4],
                    mr: [0.0, 1.0],
                    uv: [0.0; 2],
                    uv2: [0.0; 2],
                    cutoff: -1.0,
                });
            }
            i.extend([0, 1, 2, 0, 2, 3]);
        }
        "sphere" | "sphere 16" | "sphere 8" | "sphere 4" => {
            let rings = match name {
                "sphere" => 32u32,
                "sphere 16" => 16,
                "sphere 4" => 4,
                _ => 8,
            };
            let segs = rings * 2;
            // Seen from the side the coarsest is about an octagon, which covers a
            // tenth less than its circle. So it's made that much larger.
            let radius = if rings == 4 { 0.5 * 1.054 } else { 0.5 };
            for r in 0..=rings {
                let phi = std::f32::consts::PI * r as f32 / rings as f32;
                for s in 0..=segs {
                    let theta = std::f32::consts::TAU * s as f32 / segs as f32;
                    let n = [phi.sin() * theta.cos(), phi.cos(), -phi.sin() * theta.sin()];
                    v.push(Vertex {
                        pos: n.map(|c| c * radius),
                        normal: n,
                        color: [1.0; 4],
                        mr: [0.0, 1.0],
                        uv: [0.0; 2],
                        uv2: [0.0; 2],
                        cutoff: -1.0,
                    });
                }
            }
            for r in 0..rings {
                for s in 0..segs {
                    let a = r * (segs + 1) + s;
                    let b = a + segs + 1;
                    // At a pole one of the two has no area.
                    if r > 0 {
                        i.extend([a, b, a + 1]);
                    }
                    if r + 1 < rings {
                        i.extend([a + 1, b, b + 1]);
                    }
                }
            }
        }
        _ => return None,
    }
    Some((v, i))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every triangle of every shape faces outward: its winding normal points
    /// away from the centre.
    #[test]
    fn shapes_wind_outward() {
        for name in [
            "cube",
            "sphere",
            "sphere 16",
            "sphere 8",
            "sphere 4",
            "plane",
        ] {
            let (v, i) = shape(name).unwrap();
            for t in i.chunks(3) {
                let [a, b, c] = [t[0], t[1], t[2]].map(|k| v[k as usize].pos);
                let (e1, e2) = (
                    [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
                    [c[0] - a[0], c[1] - a[1], c[2] - a[2]],
                );
                let n = [
                    e1[1] * e2[2] - e1[2] * e2[1],
                    e1[2] * e2[0] - e1[0] * e2[2],
                    e1[0] * e2[1] - e1[1] * e2[0],
                ];
                let centre = [
                    (a[0] + b[0] + c[0]) / 3.0,
                    (a[1] + b[1] + c[1]) / 3.0,
                    (a[2] + b[2] + c[2]) / 3.0,
                ];
                let out = if name == "plane" {
                    [0.0, 1.0, 0.0]
                } else {
                    centre
                };
                let dot = n[0] * out[0] + n[1] * out[1] + n[2] * out[2];
                assert!(dot > 0.0, "{name} has an inward or empty triangle");
            }
        }
    }
}
