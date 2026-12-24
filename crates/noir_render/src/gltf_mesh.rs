//! Loads a glTF 2.0 file (`.gltf` with embedded or side-by-side buffers, or
//! `.glb`) into one triangle mesh: every primitive of every node in the
//! default scene, with node transforms baked in and each material's base
//! color and metallic-roughness stored per vertex. The first skin and all
//! animations are kept for skinned playback; a mesh without a skin in such a
//! file rides on its node. Each primitive's PNG or JPEG base color texture,
//! its sampler and its material's sides and alpha mode are kept with the run
//! of triangles that uses them, along with its metallic-roughness, normal,
//! emissive and occlusion textures.

use std::ops::Range;
use std::path::Path;

use glam::{Mat3, Mat4, Quat, Vec3};
use gltf::accessor::Item;
use gltf::animation::{Interpolation, Property};
use gltf::json::Value;

use crate::mesh::{SkinVertex, Vertex};
use crate::morph::Shapes;
use crate::unpack::PACKED;

/// A node's rest transform and its parent, for posing a skeleton.
#[derive(Debug, Clone)]
struct Node {
    parent: Option<usize>,
    t: Vec3,
    r: Quat,
    s: Vec3,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Prop {
    Translation,
    Rotation,
    Scale,
    /// How much of each morph target.
    Weights,
}

#[derive(Debug, Clone)]
struct Channel {
    node: usize,
    prop: Prop,
    how: Interpolation,
    times: Vec<f32>,
    /// How many numbers a value has: xyz for translation and scale, xyzw for rotation.
    width: usize,
    /// One value for each time. With cubic splines, each has a tangent before and after it.
    values: Vec<f32>,
}

#[derive(Debug, Clone)]
struct Clip {
    name: String,
    duration: f32,
    channels: Vec<Channel>,
}

/// A model's skeleton and animations.
#[derive(Debug, Clone)]
pub(crate) struct Skin {
    nodes: Vec<Node>,
    /// The node behind each joint, in the order vertices name them.
    joints: Vec<usize>,
    inverse_bind: Vec<Mat4>,
    clips: Vec<Clip>,
    /// The nodes whose mesh has moving morph targets, and where their weights begin.
    morphs: Vec<(usize, usize)>,
    /// How much of each morph target there is at rest.
    weights: Vec<f32>,
}

impl Skin {
    /// The animations by name, and how many seconds each takes.
    pub(crate) fn clips(&self) -> Vec<(String, f32)> {
        let clips = self.clips.iter();
        clips.map(|c| (c.name.clone(), c.duration)).collect()
    }

    /// Appends one matrix per joint for `clip` (by name; empty is the
    /// first) at `time` seconds, looped or held at the end. An unknown
    /// clip gives the rest pose. The weights of the morph targets follow, 16 to a matrix.
    pub(crate) fn pose(&self, clip: &str, time: f32, looping: bool, out: &mut Vec<[[f32; 4]; 4]>) {
        self.posed(Some(clip), time, looping, out);
    }

    /// Appends the joint matrices of the rest pose, with no animation.
    pub(crate) fn rest_pose(&self, out: &mut Vec<[[f32; 4]; 4]>) {
        self.posed(None, 0.0, false, out);
    }

    fn posed(&self, clip: Option<&str>, time: f32, looping: bool, out: &mut Vec<[[f32; 4]; 4]>) {
        let mut nodes = self.nodes.clone();
        let mut weights = self.weights.clone();
        let found = match clip {
            None => None,
            Some("") => self.clips.first(),
            Some(clip) => self.clips.iter().find(|c| c.name == clip),
        };
        if let Some(c) = found {
            let t = match (looping, c.duration > 0.0) {
                (true, true) => time.rem_euclid(c.duration),
                _ => time.clamp(0.0, c.duration),
            };
            for ch in &c.channels {
                let now = ch.at(t);
                let n = &mut nodes[ch.node];
                let v = |i| ch.part(now, i);
                match ch.prop {
                    Prop::Translation => n.t = Vec3::from_array([0, 1, 2].map(v)),
                    Prop::Rotation => n.r = ch.turn(now),
                    Prop::Scale => n.s = Vec3::from_array([0, 1, 2].map(v)),
                    Prop::Weights => {
                        for (_, first) in self.morphs.iter().filter(|(n, _)| *n == ch.node) {
                            for i in 0..ch.width {
                                weights[first + i] = v(i);
                            }
                        }
                    }
                }
            }
        }
        let global = |mut i: usize| {
            let mut m = Mat4::IDENTITY;
            loop {
                let n = &nodes[i];
                m = Mat4::from_scale_rotation_translation(n.s, n.r, n.t) * m;
                match n.parent {
                    Some(p) => i = p,
                    None => return m,
                }
            }
        };
        out.extend(
            self.joints
                .iter()
                .zip(&self.inverse_bind)
                .map(|(&j, ib)| (global(j) * *ib).to_cols_array_2d()),
        );
        out.extend(weights.chunks(16).map(|w| {
            let mut m = [0.0; 16];
            m[..w.len()].copy_from_slice(w);
            Mat4::from_cols_array(&m).to_cols_array_2d()
        }));
    }

    /// Whether nothing moves its vertices.
    pub(crate) fn still(&self) -> bool {
        self.joints.is_empty() && self.weights.is_empty()
    }
}

/// Between which two keys a moment is, how far from the first to the second, and how many seconds
/// are between them.
type Moment = (usize, usize, f32, f32);

impl Channel {
    fn at(&self, t: f32) -> Moment {
        let i = self.times.partition_point(|&k| k <= t);
        if i == 0 || i >= self.times.len() || self.how == Interpolation::Step {
            let i = i.saturating_sub(1);
            return (i, i, 0.0, 0.0);
        }
        let between = self.times[i] - self.times[i - 1];
        let f = (t - self.times[i - 1]) / between;
        (i - 1, i, if between > 0.0 { f } else { 0.0 }, between)
    }

    /// The `i`th number of a key's value.
    fn key(&self, key: usize, i: usize) -> f32 {
        self.values[match self.how {
            Interpolation::CubicSpline => (key * 3 + 1) * self.width + i,
            _ => key * self.width + i,
        }]
    }

    /// The `i`th number of the value at a moment.
    fn part(&self, (a, b, f, between): Moment, i: usize) -> f32 {
        let (from, to) = (self.key(a, i), self.key(b, i));
        if self.how != Interpolation::CubicSpline || a == b {
            return from + (to - from) * f;
        }
        let out = self.values[(a * 3 + 2) * self.width + i] * between;
        let into = self.values[b * 3 * self.width + i] * between;
        let (f2, f3) = (f * f, f * f * f);
        (2.0 * f3 - 3.0 * f2 + 1.0) * from
            + (f3 - 2.0 * f2 + f) * out
            + (3.0 * f2 - 2.0 * f3) * to
            + (f3 - f2) * into
    }

    fn turn(&self, now: Moment) -> Quat {
        if self.how == Interpolation::CubicSpline {
            return Quat::from_array([0, 1, 2, 3].map(|i| self.part(now, i))).normalize();
        }
        let key = |k| Quat::from_array([0, 1, 2, 3].map(|i| self.key(k, i)));
        key(now.0).slerp(key(now.1), now.2).normalize()
    }
}

/// The model's triangles, and its skeleton and per-vertex joints if it has one.
pub(crate) struct Model {
    pub(crate) vertices: Vec<Vertex>,
    pub(crate) indices: Vec<u32>,
    pub(crate) skin: Option<(Skin, Vec<SkinVertex>)>,
    /// What the morph targets do to each vertex ([`crate::morph`]).
    pub(crate) morphs: Vec<[f32; 4]>,
    /// Runs of vertices and triangles that share a base color texture.
    pub(crate) parts: Vec<Part>,
    /// The file's images by glTF index; `None` for one unused or unreadable.
    pub(crate) images: Vec<Option<Pixels>>,
    /// Which images it is drawn without, and why.
    pub(crate) unread: Vec<String>,
}

pub(crate) struct Part {
    pub(crate) vertices: Range<u32>,
    pub(crate) indices: Range<u32>,
    pub(crate) look: Look,
    /// Middle of the part's bounding box, for sorting see-through parts.
    pub(crate) center: Vec3,
}

/// What a part needs from the renderer besides its vertices.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Look {
    /// Indices into [`Model::images`]: base color, roughness (green) and
    /// metallic (blue), normals, emitted light, and occlusion (red).
    pub(crate) maps: [Option<usize>; 5],
    /// Which maps lie on the mesh by its second coordinates, `uv2`.
    pub(crate) second: [bool; 5],
    /// How to sample them all.
    // shortcut: the first map's sampler; one each if a model ever mixes pixel art with smooth maps.
    pub(crate) sampler: Sampler,
    /// Linear light the surface gives off, multiplied by its map.
    pub(crate) emissive: [f32; 3],
    /// How far the normal map bends the surface.
    pub(crate) bump: f32,
    /// How much of the occlusion map counts, 0 to 1.
    pub(crate) occlusion: f32,
    /// Drawn in its flat color, whatever the light.
    pub(crate) unlit: bool,
    /// Glass, whose color dims what is behind it.
    pub(crate) glass: bool,
    /// Drawn from behind too.
    pub(crate) double_sided: bool,
    /// See-through, so drawn after everything solid.
    pub(crate) blend: bool,
    /// Has holes where its alpha is low, so its shadow has them too.
    pub(crate) cut: bool,
}

impl Look {
    /// Whether it needs the parts of the shader that few materials do.
    pub(crate) fn rare(&self) -> bool {
        self.glass || self.second.contains(&true)
    }
}

/// Places in [`Look::maps`].
pub(crate) const BASE_MAP: usize = 0;
/// Which way the surface leans, as bytes of x, y and z.
pub(crate) const NORMAL_MAP: usize = 2;
pub(crate) const EMISSIVE_MAP: usize = 3;

/// A glTF sampler: how a texture repeats and filters. The default is
/// glTF's: repeat, linear, mipmapped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Sampler {
    pub(crate) wrap: [wgpu::AddressMode; 2],
    /// Square texels up close, and from afar.
    pub(crate) nearest: [bool; 2],
    pub(crate) mipmaps: bool,
}

impl Default for Sampler {
    fn default() -> Self {
        Sampler {
            wrap: [wgpu::AddressMode::Repeat; 2],
            nearest: [false; 2],
            mipmaps: true,
        }
    }
}

impl Sampler {
    fn read(s: &gltf::texture::Sampler) -> Sampler {
        use gltf::texture::{MagFilter, MinFilter, WrappingMode};
        let wrap = |w| match w {
            WrappingMode::ClampToEdge => wgpu::AddressMode::ClampToEdge,
            WrappingMode::MirroredRepeat => wgpu::AddressMode::MirrorRepeat,
            WrappingMode::Repeat => wgpu::AddressMode::Repeat,
        };
        let min = s.min_filter().unwrap_or(MinFilter::LinearMipmapLinear);
        Sampler {
            wrap: [wrap(s.wrap_s()), wrap(s.wrap_t())],
            nearest: [
                s.mag_filter() == Some(MagFilter::Nearest),
                matches!(
                    min,
                    MinFilter::Nearest
                        | MinFilter::NearestMipmapNearest
                        | MinFilter::NearestMipmapLinear
                ),
            ],
            mipmaps: !matches!(min, MinFilter::Nearest | MinFilter::Linear),
        }
    }
}

impl Model {
    /// One untextured part, for the built-in shapes.
    pub(crate) fn plain(vertices: Vec<Vertex>, indices: Vec<u32>) -> Model {
        let parts = vec![Part {
            vertices: 0..vertices.len() as u32,
            indices: 0..indices.len() as u32,
            look: Look::default(),
            center: Vec3::ZERO,
        }];
        Model {
            vertices,
            indices,
            skin: None,
            morphs: Vec::new(),
            parts,
            images: Vec::new(),
            unread: Vec::new(),
        }
    }

    /// Checks what the renderer takes for granted, for the fuzzer.
    #[cfg(fuzzing)]
    pub(crate) fn check(&self) {
        let (v, i) = (self.vertices.len(), self.indices.len());
        assert!(self.indices.iter().all(|&k| (k as usize) < v));
        assert!(i.is_multiple_of(3));
        for p in &self.parts {
            assert!(p.vertices.end as usize <= v && p.indices.end as usize <= i);
            for image in p.look.maps.into_iter().flatten() {
                assert!(self.images[image].is_some());
            }
        }
        let Some((skin, bones)) = &self.skin else {
            return;
        };
        assert_eq!(bones.len(), v);
        let joints = skin.joint_count();
        for b in bones {
            assert!((0..4).all(|k| b.weights[k] == 0.0 || (b.joints[k] as usize) < joints));
        }
        let mut out = Vec::new();
        skin.rest_pose(&mut out);
        for time in [0.0, 0.3, 1e9] {
            skin.pose("", time, true, &mut out);
            skin.pose("", time, false, &mut out);
        }
        assert_eq!(out.len(), joints * 7);
    }
}

pub(crate) fn load(path: &Path) -> Result<Model, String> {
    let bytes = noir_core::files::read(path).map_err(|e| e.to_string())?;
    parse(&bytes, path.parent().unwrap_or(Path::new(".")))
}

/// The model in a file's `bytes`; the files it names are in `dir`.
pub(crate) fn parse(bytes: &[u8], dir: &Path) -> Result<Model, String> {
    // A .glb says its own length at byte 8; the gltf crate subtracts its 12-byte header from it.
    if let Some((b"glTF", [_, _, _, _, a, b, c, d, ..])) = bytes.split_first_chunk::<4>()
        && u32::from_le_bytes([*a, *b, *c, *d]) < 12
    {
        return Err("the .glb file is damaged".into());
    }
    let gltf::Gltf { document, blob } = match gltf::Gltf::from_slice_without_validation(bytes) {
        Ok(g) => g,
        Err(e) => without_pointers(bytes).ok_or_else(|| e.to_string())?,
    };
    // What we can't decode would load as garbage or nothing.
    let mut json = document.into_json();
    if let Some(ext) = json.extensions_required.iter().find(|e| {
        let known = SUPPORTED.contains(&e.as_str()) || PACKED.contains(&e.as_str());
        !known && !e.starts_with("KHR_materials_")
    }) {
        return Err(format!(
            "it needs the glTF extension {ext}, which NoirEngine doesn't read. Export it without that extension."
        ));
    }
    // The gltf crate refuses the ones we do read ourselves, so they go before it checks the file.
    json.extensions_required.clear();
    let mut buffers = read_buffers(&json, blob, dir)?;
    crate::unpack::unpack(&mut json, &mut buffers)?;
    crate::gltf_check::check(&json)?;
    // Animations of things we don't move, such as an extension's material colors, are left out.
    // The gltf crate checks no part of a channel's target.
    let nodes = json.nodes.len();
    for a in &mut json.animations {
        let samplers = a.samplers.len();
        a.channels.retain(|c| {
            matches!(c.target.path, gltf::json::validation::Checked::Valid(_))
                && c.target.node.value() < nodes
                && c.sampler.value() < samplers
        });
    }
    // Files that need WebP or KTX2 name the image only in the extension.
    let images = json.images.len();
    for t in &mut json.textures {
        let named = t.extensions.as_ref().and_then(|e| {
            let named = ["EXT_texture_webp", "KHR_texture_basisu"];
            let e = named.iter().find_map(|name| e.others.get(*name))?;
            u32::try_from(e.get("source")?.as_u64()?).ok()
        });
        if let Some(i) = named.filter(|i| (*i as usize) < images) {
            t.source = gltf::json::Index::new(i);
        }
    }
    // An image that says too little is one we can't read, not a reason to stop.
    for image in &mut json.images {
        image.uri.get_or_insert_default();
        image
            .mime_type
            .get_or_insert_with(|| gltf::json::image::MimeType(String::new()));
    }
    let doc = gltf::Document::from_json(json).map_err(|e| e.to_string())?;
    let parents = parents(&doc)?;
    // Each image decoded on first use; the inner `None` marks one we can't read.
    let mut images: Vec<Option<Option<Pixels>>> = vec![None; doc.images().len()];
    read_images(&doc, &buffers, dir, &mut images);
    let scene = doc
        .default_scene()
        .or_else(|| doc.scenes().next())
        .ok_or("the file has no scene")?;
    // A model without a skin moves too when its nodes have an animation.
    let moves = doc
        .nodes()
        .any(|n| n.skin().is_some() && n.mesh().is_some());
    let mut channels = doc.animations().flat_map(|a| a.channels());
    let moves = moves
        || channels.any(|c| {
            let t = c.target();
            t.property() != Property::MorphTargetWeights || shapes(&t.node()) > 0
        });
    // The nodes whose mesh blends into other shapes in an animation. The rest keep one shape.
    let mut blends = vec![false; doc.nodes().len()];
    for c in doc.animations().flat_map(|a| a.channels()) {
        let t = c.target();
        blends[t.node().index()] |= t.property() == Property::MorphTargetWeights;
    }
    // The skins' joints one after the other, and where each skin's begin.
    let (mut skin, firsts) = if moves {
        let (skin, firsts) = read_skins(&doc, &buffers, &parents);
        (Some(skin), firsts)
    } else {
        (None, Vec::new())
    };
    let (mut vertices, mut indices, mut skin_vertices) = (Vec::new(), Vec::new(), Vec::new());
    let mut parts: Vec<Part> = Vec::new();
    let mut morphs: Vec<[f32; 4]> = Vec::new();
    let mut stack: Vec<(gltf::Node, Mat4)> = scene.nodes().map(|n| (n, Mat4::IDENTITY)).collect();
    while let Some((node, parent)) = stack.pop() {
        let hidden = node.extension_value("KHR_node_visibility");
        if hidden.is_some_and(|v| v["visible"] == false) {
            continue;
        }
        let world = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
        stack.extend(node.children().map(|c| (c, world)));
        let Some(mesh) = node.mesh() else {
            continue;
        };
        // A skinned mesh's own node transform is ignored (glTF 2.0, 3.7.3): its joints place it.
        let skinned = node.skin().is_some();
        // Beside a skin, any other mesh gets a joint of its own that follows its node,
        // so a sword held by a hand moves with it.
        let rigid = match &mut skin {
            Some(s) if !skinned => {
                s.joints.push(node.index());
                s.inverse_bind.push(Mat4::IDENTITY);
                Some(s.joints.len() as u32 - 1)
            }
            _ => None,
        };
        let world_m = if skinned || rigid.is_some() {
            Mat4::IDENTITY
        } else {
            world
        };
        let skin_joints = |s: gltf::Skin| (firsts[s.index()], s.joints().count());
        let (first_joint, skin_joints) = node.skin().map_or((0, 0), skin_joints);
        let weights = node.weights().or(mesh.weights()).unwrap_or_default();
        let shapes = shapes(&node);
        let first_shape = match &mut skin {
            Some(s) if blends[node.index()] && shapes > 0 => {
                let first = s.weights.len();
                s.morphs.push((node.index(), first));
                s.weights.extend(weights.iter().take(shapes));
                s.weights.resize(first + shapes, 0.0);
                Some(first)
            }
            _ => None,
        };
        let copies = copies(&node, &doc, &buffers);
        for (prim, copy) in mesh
            .primitives()
            .flat_map(|p| copies.iter().map(move |c| (p.clone(), c)))
        {
            let world_m = world_m * *copy;
            let world = world * *copy;
            let normal_m = normal_matrix(Mat3::from_mat4(world_m));
            // A mirrored node turns its triangles inside out; swapping two corners turns them back.
            let mirrored = !skinned && world.determinant() < 0.0;
            let get = |b: gltf::Buffer| buffers.get(b.index()).map(Vec::as_slice);
            let reader = prim.reader(get);
            let Some(mut positions) = prim
                .get(&gltf::Semantic::Positions)
                .and_then(|a| vectors::<3>(a, &buffers))
            else {
                continue;
            };
            let count = positions.len();
            let corners: Vec<u32> = match reader.read_indices() {
                Some(i) => i.into_u32().collect(),
                None => (0..count as u32).collect(),
            };
            if let Some(i) = corners.iter().find(|i| **i as usize >= count) {
                return Err(format!(
                    "a triangle uses vertex {i}, but its mesh has only {count}. Export it again."
                ));
            }
            let Some(mut corners) = triangles(prim.mode(), corners) else {
                continue; // Points and lines aren't drawn.
            };
            if mirrored {
                for t in corners.as_chunks_mut::<3>().0 {
                    t.swap(1, 2);
                }
            }
            let mut normals = prim
                .get(&gltf::Semantic::Normals)
                .and_then(|a| vectors::<3>(a, &buffers))
                .filter(|n| n.len() == count);
            let moves = |a: Option<gltf::Accessor>| {
                a.and_then(|a| vectors::<3>(a, &buffers))
                    .unwrap_or_default()
            };
            let moving = first_shape
                .map(|first| {
                    let targets = prim.morph_targets();
                    let targets = targets.map(|t| [moves(t.positions()), moves(t.normals())]);
                    Shapes::new(targets, first)
                })
                .transpose()?;
            // Without an animation the mesh has one shape for good.
            let fixed = weights.iter().filter(|_| moving.is_none());
            for (target, weight) in prim.morph_targets().zip(fixed) {
                let add = |to: &mut Vec<[f32; 3]>, by: Option<gltf::Accessor>| {
                    for (to, by) in to.iter_mut().zip(moves(by)) {
                        *to = std::array::from_fn(|i| to[i] + by[i] * weight);
                    }
                };
                if *weight != 0.0 {
                    add(&mut positions, target.positions());
                    if let Some(n) = &mut normals {
                        add(n, target.normals());
                    }
                }
            }
            let material = prim.material();
            let pbr = material.pbr_metallic_roughness();
            // The older way to describe a surface. Its shine becomes roughness.
            // shortcut: its metals keep their dark base color; work the metal out of the specular color if old models look too dark.
            let gloss = material.pbr_specular_glossiness();
            let (normal, occlusion) = (material.normal_texture(), material.occlusion_texture());
            let mut look = Look {
                double_sided: material.double_sided(),
                blend: material.alpha_mode() == gltf::material::AlphaMode::Blend,
                emissive: material
                    .emissive_factor()
                    .map(|c| c * material.emissive_strength().unwrap_or(1.0)),
                bump: normal.as_ref().map_or(1.0, |n| n.scale()),
                occlusion: occlusion.as_ref().map_or(1.0, |o| o.strength()),
                unlit: material.unlit(),
                ..Look::default()
            };
            let base = match &gloss {
                Some(g) => g.diffuse_texture(),
                None => pbr.base_color_texture(),
            };
            let wanted = [
                base.map(mapped),
                pbr.metallic_roughness_texture()
                    .filter(|_| gloss.is_none())
                    .map(mapped),
                normal.map(|n| {
                    let set = n.tex_coord();
                    moved_by(n.texture(), set, n.extension_value(MOVED))
                }),
                material.emissive_texture().map(mapped),
                occlusion.map(|o| {
                    let set = o.tex_coord();
                    moved_by(o.texture(), set, o.extension_value(MOVED))
                }),
            ];
            // A vertex has two places in its textures. A map laid out in a third way is left out.
            let mut layouts: Vec<(u32, Option<Moved>)> = Vec::new();
            let mut uvs: [Vec<[f32; 2]>; 2] = Default::default();
            for (map, wanted) in wanted.into_iter().enumerate() {
                let Some((texture, set, moved)) = wanted else {
                    continue;
                };
                let known = layouts.iter().position(|l| *l == (set, moved));
                if known.is_none() && layouts.len() == 2 {
                    continue;
                }
                let image = texture.source();
                let slot = &mut images[image.index()];
                if slot
                    .get_or_insert_with(|| image_pixels(&image, &buffers, dir).ok())
                    .is_none()
                {
                    continue;
                }
                let place = match known {
                    Some(place) => place,
                    None => {
                        let read = prim
                            .get(&gltf::Semantic::TexCoords(set))
                            .and_then(|a| vectors::<2>(a, &buffers));
                        let Some(read) = read else { continue };
                        uvs[layouts.len()] = moved_uvs(read, moved);
                        if layouts.is_empty() {
                            look.sampler = Sampler::read(&texture.sampler());
                        }
                        layouts.push((set, moved));
                        layouts.len() - 1
                    }
                };
                look.second[map] = place == 1;
                look.maps[map] = Some(image.index());
            }
            // A glow without the picture that says where would cover everything.
            if material.emissive_texture().is_some() && look.maps[EMISSIVE_MAP].is_none() {
                look.emissive = [0.0; 3];
            }
            let tint = match &gloss {
                Some(g) => g.diffuse_factor(),
                None => pbr.base_color_factor(),
            };
            let clear = clearness(&prim, &material, &doc, &buffers, &mut images, dir);
            look.blend |= clear.is_some();
            look.glass = clear.is_some();
            let tint = if look.glass {
                stained(tint, &material)
            } else {
                tint
            };
            let colors: Vec<[f32; 4]> = reader
                .read_colors(0)
                .map_or_else(Vec::new, |c| c.into_rgba_f32().collect());
            let mr = match &gloss {
                Some(g) => [0.0, 1.0 - g.glossiness_factor()],
                None => [pbr.metallic_factor(), pbr.roughness_factor()],
            };
            let cutoff = match material.alpha_mode() {
                _ if clear.is_some() => 0.0,
                gltf::material::AlphaMode::Opaque => -1.0,
                // A cutoff of 0 keeps everything, so it is as good as opaque.
                gltf::material::AlphaMode::Mask => match material.alpha_cutoff() {
                    Some(c) if c <= 0.0 => -1.0,
                    c => c.unwrap_or(0.5),
                },
                gltf::material::AlphaMode::Blend => 0.0,
            };
            look.cut = cutoff > 0.0;
            let joints: Vec<[u32; 4]> = match reader.read_joints(0).filter(|_| skinned) {
                Some(j) => {
                    let first = first_joint as u32;
                    j.into_u16()
                        .map(|j| j.map(|j| first + u32::from(j)))
                        .collect()
                }
                None => vec![[rigid.unwrap_or(0), 0, 0, 0]; count],
            };
            let weights: Vec<[f32; 4]> = match reader.read_weights(0).filter(|_| skinned) {
                Some(w) => w.into_f32().collect(),
                None => vec![[f32::from(u8::from(rigid.is_some())), 0.0, 0.0, 0.0]; count],
            };
            let bones = |k: usize| SkinVertex {
                joints: joints.get(k).copied().unwrap_or_default(),
                weights: weights.get(k).copied().unwrap_or_default(),
                morph: [0; 2],
            };
            let place = (world_m, normal_m);
            // Any weight but 0 counts, so a damaged one (NaN) does too.
            let past = |b: SkinVertex| {
                (0..4).any(|i| {
                    b.weights[i] != 0.0 && b.joints[i] as usize >= first_joint + skin_joints
                })
            };
            if skinned && (0..count).map(bones).any(past) {
                return Err(format!(
                    "a vertex names a joint past its skin's {skin_joints}. Export it again."
                ));
            }
            let vertex = |k: usize, normal: Vec3| {
                let mut c = colors.get(k).copied().unwrap_or([1.0; 4]);
                if let Some(clear) = &clear {
                    c[3] *= clear.get(k).copied().unwrap_or(1.0);
                }
                Vertex {
                    pos: world_m.transform_point3(Vec3::from(positions[k])).into(),
                    normal: (normal_m * normal).normalize_or_zero().into(),
                    color: std::array::from_fn(|i| tint[i] * c[i]),
                    mr,
                    uv: uvs[0].get(k).copied().unwrap_or_default(),
                    uv2: uvs[1].get(k).copied().unwrap_or_default(),
                    cutoff,
                }
            };
            let base = vertices.len() as u32;
            let first_index = indices.len() as u32;
            if let Some(normals) = &normals {
                vertices.extend((0..count).map(|k| vertex(k, normals[k].into())));
                for (k, n) in normals.iter().enumerate() {
                    let mut v = bones(k);
                    if let Some(m) = &moving {
                        v.morph = m.add(k, None, place, Vec3::from(*n), &mut morphs)?;
                    }
                    skin_vertices.push(v);
                }
                indices.extend(corners.iter().map(|i| base + i));
            } else {
                // Without normals glTF asks for flat faces, so each triangle gets corners of its own.
                for t in corners.as_chunks::<3>().0 {
                    let [a, b, c] = [0, 1, 2].map(|i| Vec3::from(positions[t[i] as usize]));
                    let n = (b - a).cross(c - a) * if mirrored { -1.0 } else { 1.0 };
                    vertices.extend(t.iter().map(|&k| vertex(k as usize, n)));
                    for k in t.iter().map(|k| *k as usize) {
                        let mut v = bones(k);
                        if let Some(m) = &moving {
                            v.morph = m.add(k, Some((*t, &positions)), place, n, &mut morphs)?;
                        }
                        skin_vertices.push(v);
                    }
                }
                indices.extend(base..vertices.len() as u32);
            }
            let (v_end, i_end) = (vertices.len() as u32, indices.len() as u32);
            match parts.last_mut() {
                // Neighbors that look the same draw as one, except see-through ones, which sort one by one.
                Some(p) if p.look == look && !look.blend => {
                    p.vertices.end = v_end;
                    p.indices.end = i_end;
                }
                _ => {
                    // Joints move a part, so its node's place at rest stands in for where it is.
                    let place = if skinned { Mat4::IDENTITY } else { world };
                    let (lo, hi) = positions
                        .iter()
                        .fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), p| {
                            (lo.min(Vec3::from(*p)), hi.max(Vec3::from(*p)))
                        });
                    parts.push(Part {
                        vertices: base..v_end,
                        indices: first_index..i_end,
                        look,
                        center: place.transform_point3((lo + hi) / 2.0),
                    });
                }
            }
        }
    }
    if indices.is_empty() {
        return Err("the file has no triangles".into());
    }
    // The weights come after all the joints, which are known now.
    let joints = skin.as_ref().map_or(0, |s| s.joints.len());
    for m in morphs.iter_mut().step_by(2) {
        m[3] += (joints * 16) as f32;
    }
    // There are few of those, so reading them again to say why takes no time.
    let unread = doc.images().zip(&images).filter(|(_, i)| **i == Some(None));
    let unread = unread.filter_map(|(image, _)| {
        let why = image_pixels(&image, &buffers, dir).err()?;
        Some(format!("its image {}: {why}", image.index()))
    });
    let unread = unread.collect();
    Ok(Model {
        unread,
        vertices,
        morphs,
        indices,
        skin: skin.map(|s| (s, skin_vertices)),
        parts,
        images: images.into_iter().map(Option::flatten).collect(),
    })
}

/// A texture's scale, offset and turn, from `KHR_texture_transform`.
type Moved = ([f32; 2], [f32; 2], f32);

/// The glTF extension for [`Moved`].
const MOVED: &str = "KHR_texture_transform";

/// A material's texture, the set of coordinates it uses, and how they're moved.
fn mapped(info: gltf::texture::Info) -> (gltf::Texture, u32, Option<Moved>) {
    let t = info.texture_transform();
    let set = t
        .as_ref()
        .and_then(gltf::texture::TextureTransform::tex_coord)
        .unwrap_or(info.tex_coord());
    let t = t.map(|t| (t.scale(), t.offset(), t.rotation()));
    (info.texture(), set, t)
}

/// [`mapped`] for the textures whose extension the gltf crate leaves as JSON.
fn moved_by<'a>(
    texture: gltf::Texture<'a>,
    set: u32,
    by: Option<&Value>,
) -> (gltf::Texture<'a>, u32, Option<Moved>) {
    let Some(by) = by else {
        return (texture, set, None);
    };
    let number = |v: &Value| v.as_f64().map(|v| v as f32);
    let pair = |key: &str, or: f32| [0, 1].map(|i| number(&by[key][i]).unwrap_or(or));
    let set = by["texCoord"].as_u64().map_or(set, |s| s as u32);
    let turn = number(&by["rotation"]).unwrap_or(0.0);
    (
        texture,
        set,
        Some((pair("scale", 1.0), pair("offset", 0.0), turn)),
    )
}

fn moved_uvs(mut uvs: Vec<[f32; 2]>, moved: Option<Moved>) -> Vec<[f32; 2]> {
    if let Some(([sx, sy], [dx, dy], turn)) = moved {
        let (sin, cos) = turn.sin_cos();
        for uv in &mut uvs {
            let (u, v) = (uv[0] * sx, uv[1] * sy);
            *uv = [cos * u + sin * v + dx, cos * v - sin * u + dy];
        }
    }
    uvs
}

/// The triangles of a mesh part, three corners each; `None` for points and lines.
fn triangles(mode: gltf::mesh::Mode, mut corners: Vec<u32>) -> Option<Vec<u32>> {
    use gltf::mesh::Mode;
    match mode {
        Mode::Triangles => {
            corners.truncate(corners.len() / 3 * 3);
            Some(corners)
        }
        // Every other triangle of a strip has its corners the other way around.
        Mode::TriangleStrip => Some(
            (corners.windows(3).enumerate())
                .flat_map(|(i, t)| match i % 2 {
                    0 => [t[0], t[1], t[2]],
                    _ => [t[0], t[2], t[1]],
                })
                .collect(),
        ),
        Mode::TriangleFan => Some(
            (corners.windows(2).skip(1))
                .flat_map(|t| [corners[0], t[0], t[1]])
                .collect(),
        ),
        _ => None,
    }
}

/// Where the copies of a node's mesh stand, from `EXT_mesh_gpu_instancing`,
/// or just the one it has.
fn copies(node: &gltf::Node, doc: &gltf::Document, buffers: &[Vec<u8>]) -> Vec<Mat4> {
    let accessor = |key: &str| {
        let e = node.extension_value("EXT_mesh_gpu_instancing")?;
        let i = usize::try_from(e["attributes"][key].as_u64()?).ok()?;
        doc.accessors().nth(i)
    };
    let three = |key| accessor(key).and_then(|a| vectors::<3>(a, buffers));
    let (at, scale) = (three("TRANSLATION"), three("SCALE"));
    let turn = accessor("ROTATION").and_then(|a| vectors::<4>(a, buffers));
    let count = [
        at.as_ref().map(Vec::len),
        scale.as_ref().map(Vec::len),
        turn.as_ref().map(Vec::len),
    ];
    let Some(count) = count.into_iter().flatten().min() else {
        return vec![Mat4::IDENTITY];
    };
    let part = |v: &Option<Vec<[f32; 3]>>, i: usize, or| v.as_ref().map_or(or, |v| v[i].into());
    (0..count)
        .map(|i| {
            let turn = turn
                .as_ref()
                .map_or(Quat::IDENTITY, |t| Quat::from_array(t[i]));
            let (at, scale) = (part(&at, i, Vec3::ZERO), part(&scale, i, Vec3::ONE));
            Mat4::from_scale_rotation_translation(scale, turn.normalize(), at)
        })
        .collect()
}

/// The color of glass that takes some of the light on its way through
/// (`KHR_materials_volume`).
fn stained(tint: [f32; 4], material: &gltf::Material) -> [f32; 4] {
    let Some(e) = material.extension_value("KHR_materials_volume") else {
        return tint;
    };
    let number = |v: &Value| v.as_f64().map(|v| v as f32);
    let far = number(&e["attenuationDistance"]).filter(|d| *d > 0.0);
    // Real glass is mostly thinner than its file says at the thickest, and has no end to how dark it gets.
    let deep = number(&e["thicknessFactor"]).unwrap_or(0.0) / far.unwrap_or(f32::INFINITY);
    let deep = deep.min(1.0) / 2.0;
    let left = |i: usize| {
        number(&e["attenuationColor"][i])
            .unwrap_or(1.0)
            .max(0.0)
            .powf(deep)
    };
    [
        tint[0] * left(0),
        tint[1] * left(1),
        tint[2] * left(2),
        tint[3],
    ]
}

/// How solid each corner of glass is (`KHR_materials_transmission`), or
/// `None` if the material isn't glass. A real one bends and tints what is
/// behind it; here it is see-through and no more.
fn clearness(
    prim: &gltf::Primitive,
    material: &gltf::Material,
    doc: &gltf::Document,
    buffers: &[Vec<u8>],
    images: &mut [Option<Option<Pixels>>],
    dir: &Path,
) -> Option<Vec<f32>> {
    /// What stays of the glass itself, so that it can be seen.
    const LEFT: f32 = 0.25;
    let e = material.extension_value("KHR_materials_transmission")?;
    let through = e["transmissionFactor"].as_f64().unwrap_or(0.0) as f32;
    if through <= 0.0 {
        return None;
    }
    let count = prim.get(&gltf::Semantic::Positions)?.count();
    let solid = |t: f32| 1.0 - through * t * (1.0 - LEFT);
    let info = &e["transmissionTexture"];
    let texture = info["index"]
        .as_u64()
        .and_then(|i| doc.textures().nth(i as usize));
    let Some(texture) = texture else {
        return Some(vec![solid(1.0); count]);
    };
    let set = info["texCoord"].as_u64().unwrap_or(0) as u32;
    let (texture, set, moved) = moved_by(texture, set, info["extensions"].get(MOVED));
    let uvs = prim
        .get(&gltf::Semantic::TexCoords(set))
        .and_then(|a| vectors::<2>(a, buffers))?;
    let image = texture.source();
    let slot = &mut images[image.index()];
    let (w, h, rgba) = slot
        .get_or_insert_with(|| image_pixels(&image, buffers, dir).ok())
        .as_ref()?;
    // shortcut: read at the corners only, so fine patterns blur; use a texture if frosted patterns matter.
    let red = |uv: [f32; 2]| {
        let at = |v: f32, n: u32| ((v.rem_euclid(1.0) * n as f32) as u32).min(n - 1);
        rgba[((at(uv[1], *h) * w + at(uv[0], *w)) * 4) as usize]
    };
    let uvs = moved_uvs(uvs, moved);
    Some(
        uvs.into_iter()
            .map(|uv| solid(f32::from(red(uv)) / 255.0))
            .collect(),
    )
}

/// The bytes of a file's buffers. `blob` is the one in a `.glb`.
fn read_buffers(
    json: &gltf::json::Root,
    mut blob: Option<Vec<u8>>,
    dir: &Path,
) -> Result<Vec<Vec<u8>>, String> {
    // Holds the same as a compressed one, for those who can't read that, and may have no bytes.
    let spare = |b: &gltf::json::Buffer| {
        let e = b.extensions.as_ref();
        e.is_some_and(|e| {
            let packed = PACKED.iter().filter_map(|name| e.others.get(*name));
            packed.into_iter().any(|e| e["fallback"] == true)
        })
    };
    let read = |(i, b): (usize, &gltf::json::Buffer)| match &b.uri {
        // Only the first buffer is the file's own. A copy for each of thousands would fill the memory.
        None if i == 0 && blob.is_some() => Ok(blob.take().unwrap_or_default()),
        None if i > 0 || spare(b) => Ok(Vec::new()),
        None => Err("the .glb has no binary chunk".to_string()),
        Some(uri) => match uri.strip_prefix("data:") {
            Some(data) => base64(data.split_once(";base64,").map_or("", |(_, d)| d)),
            None => {
                let file = percent_decode(uri);
                noir_core::scene::inside_folder(&file)?;
                noir_core::files::read(&dir.join(&file))
                    .map_err(|e| format!("buffer `{file}`: {e}"))
            }
        },
    };
    json.buffers.iter().enumerate().map(read).collect()
}

/// Reads a file whose animations also move things that aren't nodes
/// (`KHR_animation_pointer`), which the gltf crate stops at, without those.
fn without_pointers(bytes: &[u8]) -> Option<gltf::Gltf> {
    let glb = bytes
        .starts_with(b"glTF")
        .then(|| gltf::Glb::from_slice(bytes).ok());
    let (text, blob) = match glb {
        Some(glb) => {
            let glb = glb?;
            (glb.json.into_owned(), glb.bin.map(|b| b.into_owned()))
        }
        None => (bytes.to_vec(), None),
    };
    let mut json: Value = gltf::json::deserialize::from_slice(&text).ok()?;
    for a in json["animations"].as_array_mut()? {
        let channels = a["channels"].as_array_mut()?;
        channels.retain(|c| c["target"]["node"].is_u64());
    }
    // One without channels isn't allowed.
    let some = |a: &Value| a["channels"].as_array().is_some_and(|c| !c.is_empty());
    json["animations"].as_array_mut()?.retain(some);
    let root = gltf::json::deserialize::from_value(json).ok()?;
    let document = gltf::Document::from_json_without_validation(root);
    Some(gltf::Gltf { document, blob })
}

/// How many morph targets a node's mesh has.
fn shapes(node: &gltf::Node) -> usize {
    let mesh = node.mesh();
    let primitives = mesh.iter().flat_map(gltf::Mesh::primitives);
    primitives
        .map(|p| p.morph_targets().len())
        .max()
        .unwrap_or(0)
}

/// Each node's parent. A node that is its own ancestor, or has two parents,
/// is an error: walking such a file would never end.
fn parents(doc: &gltf::Document) -> Result<Vec<Option<usize>>, String> {
    let mut parents = vec![None; doc.nodes().len()];
    for n in doc.nodes() {
        for c in n.children() {
            if parents[c.index()].replace(n.index()).is_some() {
                return Err(format!("its node {} has two parents", c.index()));
            }
        }
    }
    // With one parent each, only the nodes in a ring can't be reached from the top.
    let mut reached = vec![false; parents.len()];
    let mut stack: Vec<gltf::Node> = (doc.nodes())
        .filter(|n| parents[n.index()].is_none())
        .collect();
    while let Some(n) = stack.pop() {
        reached[n.index()] = true;
        stack.extend(n.children());
    }
    if let Some(i) = reached.iter().position(|r| !r) {
        return Err(format!("its node {i} is inside itself"));
    }
    Ok(parents)
}

/// Turns normals the way `m` turns surfaces: the inverse transpose, scaled
/// by the determinant's size, so a flattened axis gives no infinities.
fn normal_matrix(m: Mat3) -> Mat3 {
    let c = Mat3::from_cols(
        m.y_axis.cross(m.z_axis),
        m.z_axis.cross(m.x_axis),
        m.x_axis.cross(m.y_axis),
    );
    if m.determinant() < 0.0 { -c } else { c }
}

/// An accessor's vectors, from floats or `KHR_mesh_quantization` integers.
fn vectors<const N: usize>(a: gltf::Accessor, buffers: &[Vec<u8>]) -> Option<Vec<[f32; N]>>
where
    [f32; N]: Item,
    [i8; N]: Item,
    [u8; N]: Item,
    [i16; N]: Item,
    [u16; N]: Item,
{
    use gltf::accessor::DataType;
    if a.dimensions().multiplicity() != N || a.count() == 0 {
        return None;
    }
    match a.data_type() {
        DataType::F32 => scaled::<f32, N>(a, buffers, 1.0),
        DataType::I8 => scaled::<i8, N>(a, buffers, 127.0),
        DataType::U8 => scaled::<u8, N>(a, buffers, 255.0),
        DataType::I16 => scaled::<i16, N>(a, buffers, 32767.0),
        DataType::U16 => scaled::<u16, N>(a, buffers, 65535.0),
        DataType::U32 => None,
    }
}

/// The accessor's values, divided by `max` if it says they are normalized.
fn scaled<T: Into<f32>, const N: usize>(
    a: gltf::Accessor,
    buffers: &[Vec<u8>],
    max: f32,
) -> Option<Vec<[f32; N]>>
where
    [T; N]: Item,
{
    let normalized = a.normalized();
    let values =
        gltf::accessor::Iter::<[T; N]>::new(a, |b| buffers.get(b.index()).map(Vec::as_slice))?;
    let value = |c: T| {
        let c: f32 = c.into();
        // The lowest signed value is one past -max.
        if normalized { (c / max).max(-1.0) } else { c }
    };
    Some(values.map(|v| v.map(value)).collect())
}

/// Width, height and RGBA bytes.
pub(crate) type Pixels = (u32, u32, Vec<u8>);

/// Required glTF extensions a model still draws right with, or close to it.
/// Those that begin with `KHR_materials_` are fine too: they refine a surface
/// that has its color and roughness without them.
const SUPPORTED: [&str; 8] = [
    "KHR_texture_transform",
    "KHR_mesh_quantization",
    "KHR_node_visibility",
    "KHR_lights_punctual",
    "KHR_animation_pointer",
    "EXT_mesh_gpu_instancing",
    "EXT_texture_webp",
    "KHR_texture_basisu",
];

/// Decodes the images that the meshes' materials use, on every core. The web
/// has one, and reads them later, one by one.
fn read_images(
    doc: &gltf::Document,
    buffers: &[Vec<u8>],
    dir: &Path,
    images: &mut [Option<Option<Pixels>>],
) {
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    if cfg!(target_family = "wasm") || cores == 1 {
        return;
    }
    let mut used: Vec<gltf::Image> = (doc.meshes().flat_map(|m| m.primitives()))
        .flat_map(|p| {
            let m = p.material();
            let pbr = m.pbr_metallic_roughness();
            [
                pbr.base_color_texture().map(|t| t.texture()),
                pbr.metallic_roughness_texture().map(|t| t.texture()),
                m.normal_texture().map(|t| t.texture()),
                m.emissive_texture().map(|t| t.texture()),
                m.occlusion_texture().map(|t| t.texture()),
            ]
        })
        .flatten()
        .map(|t| t.source())
        .collect();
    used.sort_by_key(gltf::Image::index);
    used.dedup_by_key(|i| i.index());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let work = || {
        let mut done = Vec::new();
        while let Some(i) = used.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
            done.push((i.index(), image_pixels(i, buffers, dir).ok()));
        }
        done
    };
    std::thread::scope(|s| {
        let threads: Vec<_> = (1..cores.min(used.len())).map(|_| s.spawn(work)).collect();
        let mine = work();
        // A thread that a damaged image ended leaves its images for later.
        let rest = threads.into_iter().filter_map(|t| t.join().ok());
        for (i, pixels) in rest.flatten().chain(mine) {
            images[i] = Some(pixels);
        }
    });
}

/// An image's RGBA pixels, from a PNG, JPEG, WebP or KTX2 file.
fn image_pixels(image: &gltf::Image, buffers: &[Vec<u8>], dir: &Path) -> Result<Pixels, String> {
    let bytes = match image.source() {
        gltf::image::Source::View { view, .. } => {
            let b = buffers.get(view.buffer().index());
            let b = b.and_then(|b| b.get(view.offset()..view.offset() + view.length()));
            b.ok_or("it ends past the end of the file")?.to_vec()
        }
        gltf::image::Source::Uri { uri, .. } => match uri.strip_prefix("data:") {
            Some(data) => base64(data.split_once(";base64,").map_or("", |(_, d)| d))?,
            None => {
                let file = percent_decode(uri);
                noir_core::scene::inside_folder(&file)?;
                noir_core::files::read(&dir.join(&file)).map_err(|e| format!("`{file}`: {e}"))?
            }
        },
    };
    // JPEG starts FF D8 and WebP RIFF; anything else is tried as PNG.
    if bytes.starts_with(&[0xFF, 0xD8]) {
        decode_jpeg(&bytes)
    } else if bytes.starts_with(b"RIFF") {
        decode_webp(&bytes)
    } else if bytes.starts_with(b"\xABKTX 20\xBB") {
        decode_ktx2(&bytes)
    } else {
        crate::decode_png(&bytes).map_err(|e| e.0)
    }
}

/// Refuses an image over [`crate::MAX_IMAGE_SIZE`], before any memory is set aside for it.
fn small_enough(w: u32, h: u32) -> Result<(), String> {
    let most = crate::MAX_IMAGE_SIZE;
    if w.max(h) <= most {
        return Ok(());
    }
    Err(format!(
        "it is {w}x{h}; the limit is {most} on a side, so scale it down"
    ))
}

/// A JPEG as RGBA bytes.
pub(crate) fn decode_jpeg(bytes: &[u8]) -> Result<Pixels, String> {
    use zune_jpeg::zune_core::{
        bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions,
    };
    let options = DecoderOptions::default()
        .set_max_width(usize::from(u16::MAX))
        .set_max_height(usize::from(u16::MAX))
        .jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut d = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    let damaged = |e: &dyn std::fmt::Debug| format!("cannot read JPEG: {e:?}");
    d.decode_headers().map_err(|e| damaged(&e))?;
    let info = d.info().ok_or("cannot read JPEG: it has no size")?;
    let (w, h) = (u32::from(info.width), u32::from(info.height));
    small_enough(w, h)?;
    let rgba = d.decode().map_err(|e| damaged(&e))?;
    match rgba.len() == (w * h * 4) as usize {
        true => Ok((w, h, rgba)),
        false => Err("cannot read JPEG: it ends too early".into()),
    }
}

/// A WebP as RGBA bytes.
fn decode_webp(bytes: &[u8]) -> Result<Pixels, String> {
    let damaged = |e: image_webp::DecodingError| format!("cannot read WebP: {e}");
    let mut d = image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).map_err(damaged)?;
    let (w, h) = d.dimensions();
    small_enough(w, h)?;
    let mut px = vec![
        0;
        d.output_buffer_size()
            .ok_or("cannot read WebP: too large")?
    ];
    d.read_image(&mut px).map_err(damaged)?;
    if !d.has_alpha() {
        px = (px.as_chunks::<3>().0.iter())
            .flat_map(|[r, g, b]| [*r, *g, *b, 255])
            .collect();
    }
    Ok((w, h, px))
}

/// The largest level of a KTX2 texture packed by Basis Universal, as RGBA bytes.
// shortcut: takes 4 times the graphics memory that BC7 would; ask for that if textures fill it up.
pub(crate) fn decode_ktx2(bytes: &[u8]) -> Result<Pixels, String> {
    let damaged = |e: basisu::Error| match e {
        basisu::Error::InvalidData => {
            "cannot read KTX2: it is damaged, or not packed by Basis Universal (ETC1S or UASTC)"
                .into()
        }
        e => format!("cannot read KTX2: {e:?}"),
    };
    let t = basisu::Transcoder::new(bytes).map_err(damaged)?;
    let (w, h) = t.base_dimensions();
    small_enough(w, h)?;
    let as_is = basisu::DecodeFlags::NONE;
    let rgba = t.transcode(0, basisu::TargetFormat::Rgba32, as_is);
    Ok((w, h, rgba.map_err(damaged)?))
}

/// `%20` and friends in a relative URI.
fn percent_decode(uri: &str) -> String {
    let b = uri.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = b
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok());
        match (b[i], hex.and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(v)) => {
                out.push(v);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The linear RGB of the texel at `uv`, wrapping like glTF's default sampler.
pub(crate) fn texel((w, h, rgba): &Pixels, uv: [f32; 2]) -> [f32; 3] {
    let x = ((uv[0].rem_euclid(1.0) * *w as f32) as u32).min(w - 1);
    let y = ((uv[1].rem_euclid(1.0) * *h as f32) as u32).min(h - 1);
    let i = ((y * w + x) * 4) as usize;
    let lin = |c: u8| {
        let c = f32::from(c) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    [lin(rgba[i]), lin(rgba[i + 1]), lin(rgba[i + 2])]
}

fn read_skins(
    doc: &gltf::Document,
    buffers: &[Vec<u8>],
    parents: &[Option<usize>],
) -> (Skin, Vec<usize>) {
    let get = |b: gltf::Buffer| buffers.get(b.index()).map(Vec::as_slice);
    let nodes: Vec<Node> = doc
        .nodes()
        .map(|n| {
            let (t, r, s) = n.transform().decomposed();
            Node {
                parent: parents[n.index()],
                t: t.into(),
                r: Quat::from_array(r),
                s: s.into(),
            }
        })
        .collect();
    let (mut joints, mut inverse_bind, mut firsts) = (Vec::new(), Vec::new(), Vec::new());
    for skin in doc.skins() {
        firsts.push(joints.len());
        joints.extend(skin.joints().map(|j| j.index()));
        if let Some(m) = skin.reader(get).read_inverse_bind_matrices() {
            inverse_bind.extend(m.map(|m| Mat4::from_cols_array_2d(&m)));
        }
        // One per joint, whatever the file has.
        inverse_bind.resize(joints.len(), Mat4::IDENTITY);
    }
    let clips = doc
        .animations()
        .enumerate()
        .map(|(i, a)| {
            let channels: Vec<Channel> = a
                .channels()
                .filter_map(|ch| {
                    use gltf::animation::util::ReadOutputs;
                    let reader = ch.reader(get);
                    let times: Vec<f32> = reader.read_inputs()?.collect();
                    let node = ch.target().node();
                    let (prop, width, values): (Prop, usize, Vec<f32>) =
                        match reader.read_outputs()? {
                            ReadOutputs::Translations(v) => {
                                (Prop::Translation, 3, v.flatten().collect())
                            }
                            ReadOutputs::Rotations(v) => {
                                (Prop::Rotation, 4, v.into_f32().flatten().collect())
                            }
                            ReadOutputs::Scales(v) => (Prop::Scale, 3, v.flatten().collect()),
                            ReadOutputs::MorphTargetWeights(v) => {
                                (Prop::Weights, shapes(&node), v.into_f32().collect())
                            }
                        };
                    let how = ch.sampler().interpolation();
                    let each = match how {
                        Interpolation::CubicSpline => 3 * width,
                        _ => width,
                    };
                    let enough = values.len() / each.max(1) >= times.len();
                    (width > 0 && !times.is_empty() && enough).then_some(Channel {
                        node: node.index(),
                        prop,
                        how,
                        times,
                        width,
                        values,
                    })
                })
                .collect();
            Clip {
                name: a.name().map_or_else(|| format!("clip{i}"), str::to_string),
                duration: channels
                    .iter()
                    .filter_map(|c| c.times.last())
                    .fold(0.0, |a, &b| f32::max(a, b)),
                channels,
            }
        })
        .collect();
    let skin = Skin {
        nodes,
        joints,
        inverse_bind,
        clips,
        morphs: Vec::new(),
        weights: Vec::new(),
    };
    (skin, firsts)
}

/// Standard base64, as glTF data URIs use.
fn base64(text: &str) -> Result<Vec<u8>, String> {
    let value = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0);
    for c in text.bytes().filter(|&c| c != b'=') {
        acc = (acc << 6) | u32::from(value(c).ok_or("bad base64 in a data URI")?);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::{Channel, Interpolation, Prop};
    #[test]
    fn values_between_keys_follow_the_interpolation() {
        // From 0 to 4 in 2 seconds, with a slope of 1 at the start and none at the end.
        let mut c = Channel {
            node: 0,
            prop: Prop::Translation,
            how: Interpolation::CubicSpline,
            times: vec![1.0, 3.0],
            width: 1,
            values: vec![9.0, 0.0, 1.0, 0.0, 4.0, 9.0],
        };
        let at = |c: &Channel, t| c.part(c.at(t), 0);
        assert_eq!(
            [0.0, 1.0, 3.0, 9.0].map(|t| at(&c, t)),
            [0.0, 0.0, 4.0, 4.0]
        );
        // Halfway: half of the way, and an eighth of the slope times the two seconds.
        assert_eq!(at(&c, 2.0), 2.25);
        c.values = vec![0.0, 4.0];
        c.how = Interpolation::Linear;
        assert_eq!([0.0, 2.0, 2.5].map(|t| at(&c, t)), [0.0, 2.0, 3.0]);
        c.how = Interpolation::Step;
        assert_eq!([0.0, 2.9, 3.0].map(|t| at(&c, t)), [0.0, 0.0, 4.0]);
    }

    #[test]
    fn texels_wrap_and_turn_linear() {
        // 2x1: white then black.
        let img = (2, 1, vec![255, 255, 255, 255, 0, 0, 0, 255]);
        assert_eq!(super::texel(&img, [0.25, 0.5]), [1.0; 3]);
        assert_eq!(super::texel(&img, [0.75, 0.5]), [0.0; 3]);
        assert_eq!(super::texel(&img, [1.25, -0.5]), [1.0; 3]);
        assert_eq!(super::percent_decode("my%20tex.png"), "my tex.png");
    }

    #[test]
    fn an_oversized_jpeg_is_refused_from_its_header() {
        let red = include_bytes!("../tests/data/red.jpg");
        assert_eq!(super::decode_jpeg(red).unwrap().0, 8);
        // The size is after the start-of-frame marker: 2 bytes each for height and width.
        let at = red.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap() + 5;
        let sized = |h: u16, w: u16| {
            let mut b = red.to_vec();
            b[at..at + 2].copy_from_slice(&h.to_be_bytes());
            b[at + 2..at + 4].copy_from_slice(&w.to_be_bytes());
            super::decode_jpeg(&b).is_ok()
        };
        assert!(sized(4096, 8), "4096 is allowed");
        assert!(!sized(4097, 8) && !sized(8, 4097));
    }

    #[test]
    fn base64_decodes() {
        assert_eq!(super::base64("aGVsbG8gd29ybGQ=").unwrap(), b"hello world");
        assert_eq!(super::base64("AAECAw==").unwrap(), [0, 1, 2, 3]);
        assert!(super::base64("a$b").is_err());
    }
}
