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

use glam::{Mat3, Mat4, Quat, Vec3, Vec4};
use gltf::accessor::Item;

use crate::mesh::{SkinVertex, Vertex};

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
}

#[derive(Debug, Clone)]
struct Channel {
    node: usize,
    prop: Prop,
    step: bool,
    times: Vec<f32>,
    /// xyz for translation and scale, xyzw for rotation.
    values: Vec<Vec4>,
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
}

impl Skin {
    /// Appends one matrix per joint for `clip` (by name; empty is the
    /// first) at `time` seconds, looped or held at the end. An unknown
    /// clip gives the rest pose.
    pub(crate) fn pose(&self, clip: &str, time: f32, looping: bool, out: &mut Vec<[[f32; 4]; 4]>) {
        self.posed(Some(clip), time, looping, out);
    }

    /// Appends the joint matrices of the rest pose, with no animation.
    pub(crate) fn rest_pose(&self, out: &mut Vec<[[f32; 4]; 4]>) {
        self.posed(None, 0.0, false, out);
    }

    fn posed(&self, clip: Option<&str>, time: f32, looping: bool, out: &mut Vec<[[f32; 4]; 4]>) {
        let mut nodes = self.nodes.clone();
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
                let v = sample(ch, t);
                let n = &mut nodes[ch.node];
                match ch.prop {
                    Prop::Translation => n.t = v.truncate(),
                    Prop::Rotation => n.r = Quat::from_vec4(v).normalize(),
                    Prop::Scale => n.s = v.truncate(),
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
    }

    pub(crate) fn joint_count(&self) -> usize {
        self.joints.len()
    }
}

fn sample(ch: &Channel, t: f32) -> Vec4 {
    let i = ch.times.partition_point(|&k| k <= t);
    if i == 0 {
        return ch.values[0];
    }
    if i >= ch.times.len() || ch.step {
        return ch.values[(i - 1).min(ch.values.len() - 1)];
    }
    let (t0, t1) = (ch.times[i - 1], ch.times[i]);
    let f = if t1 > t0 { (t - t0) / (t1 - t0) } else { 0.0 };
    let (a, b) = (ch.values[i - 1], ch.values[i]);
    if ch.prop == Prop::Rotation {
        Quat::from_vec4(a).slerp(Quat::from_vec4(b), f).into()
    } else {
        a.lerp(b, f)
    }
}

/// The model's triangles, and its skeleton and per-vertex joints if it has one.
pub(crate) struct Model {
    pub(crate) vertices: Vec<Vertex>,
    pub(crate) indices: Vec<u32>,
    pub(crate) skin: Option<(Skin, Vec<SkinVertex>)>,
    /// Runs of vertices and triangles that share a base color texture.
    pub(crate) parts: Vec<Part>,
    /// The file's images by glTF index; `None` for one unused or unreadable.
    pub(crate) images: Vec<Option<Pixels>>,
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
    /// Drawn from behind too.
    pub(crate) double_sided: bool,
    /// See-through, so drawn after everything solid.
    pub(crate) blend: bool,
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
            parts,
            images: Vec::new(),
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
    let gltf::Gltf { document, blob } =
        gltf::Gltf::from_slice_without_validation(bytes).map_err(|e| e.to_string())?;
    // Compression and texture formats we can't decode would load as garbage or nothing.
    let mut json = document.into_json();
    if let Some(ext) = json
        .extensions_required
        .iter()
        .find(|e| !SUPPORTED.contains(&e.as_str()))
    {
        return Err(format!(
            "it needs the glTF extension {ext}, which NoirEngine doesn't read. Export it without that extension."
        ));
    }
    // The gltf crate refuses the ones we do read ourselves, so they go before it checks the file.
    json.extensions_required.clear();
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
    // An image that says too little is one we can't read, not a reason to stop.
    for image in &mut json.images {
        image.uri.get_or_insert_default();
        image
            .mime_type
            .get_or_insert_with(|| gltf::json::image::MimeType(String::new()));
    }
    let doc = gltf::Document::from_json(json).map_err(|e| e.to_string())?;
    let buffers = doc
        .buffers()
        .map(|b| match b.source() {
            gltf::buffer::Source::Bin => blob
                .clone()
                .ok_or_else(|| "the .glb has no binary chunk".to_string()),
            gltf::buffer::Source::Uri(uri) => match uri.strip_prefix("data:") {
                Some(data) => base64(data.split_once(";base64,").map_or("", |(_, d)| d)),
                None => noir_core::scene::inside_folder(uri).and_then(|()| {
                    noir_core::files::read(&dir.join(uri))
                        .map_err(|e| format!("buffer `{uri}`: {e}"))
                }),
            },
        })
        .collect::<Result<Vec<_>, _>>()?;
    let parents = parents(&doc)?;
    // Each image decoded on first use; the inner `None` marks one we can't read.
    let mut images: Vec<Option<Option<Pixels>>> = vec![None; doc.images().len()];
    let scene = doc
        .default_scene()
        .or_else(|| doc.scenes().next())
        .ok_or("the file has no scene")?;
    let mut skin = doc
        .nodes()
        .any(|n| n.skin().is_some() && n.mesh().is_some())
        .then(|| read_skin(&doc, &buffers, &parents))
        .flatten();
    let skin_joints = skin.as_ref().map_or(0, Skin::joint_count);
    let (mut vertices, mut indices, mut skin_vertices) = (Vec::new(), Vec::new(), Vec::new());
    let mut parts: Vec<Part> = Vec::new();
    let mut stack: Vec<(gltf::Node, Mat4)> = scene.nodes().map(|n| (n, Mat4::IDENTITY)).collect();
    while let Some((node, parent)) = stack.pop() {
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
        let normal_m = normal_matrix(Mat3::from_mat4(world_m));
        // A mirrored node turns its triangles inside out; swapping two corners turns them back.
        let mirrored = !skinned && world.determinant() < 0.0;
        for prim in mesh.primitives() {
            if prim.mode() != gltf::mesh::Mode::Triangles {
                continue;
            }
            let get = |b: gltf::Buffer| buffers.get(b.index()).map(Vec::as_slice);
            let reader = prim.reader(get);
            let Some(positions) = prim
                .get(&gltf::Semantic::Positions)
                .and_then(|a| vectors::<3>(a, &buffers))
            else {
                continue;
            };
            let count = positions.len();
            let mut corners: Vec<u32> = match reader.read_indices() {
                Some(i) => i.into_u32().collect(),
                None => (0..count as u32).collect(),
            };
            if let Some(i) = corners.iter().find(|i| **i as usize >= count) {
                return Err(format!(
                    "a triangle uses vertex {i}, but its mesh has only {count}. Export it again."
                ));
            }
            corners.truncate(corners.len() / 3 * 3);
            if mirrored {
                for t in corners.as_chunks_mut::<3>().0 {
                    t.swap(1, 2);
                }
            }
            let normals = prim
                .get(&gltf::Semantic::Normals)
                .and_then(|a| vectors::<3>(a, &buffers))
                .filter(|n| n.len() == count);
            let material = prim.material();
            let pbr = material.pbr_metallic_roughness();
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
            // The gltf crate doesn't say how the last two are moved, so they go along with the rest.
            let wanted = [
                pbr.base_color_texture().map(mapped),
                pbr.metallic_roughness_texture().map(mapped),
                normal.map(|n| (n.texture(), n.tex_coord(), None)),
                material.emissive_texture().map(mapped),
                occlusion.map(|o| (o.texture(), o.tex_coord(), None)),
            ];
            // A vertex has one place in its textures: the first one's. A map laid out
            // some other way, such as baked light with its own, is left out.
            let mut layout = None;
            let mut uvs = Vec::new();
            for (map, wanted) in wanted.into_iter().enumerate() {
                let Some((texture, set, moved)) = wanted else {
                    continue;
                };
                if layout.is_some_and(|(s, m)| s != set || moved.is_some_and(|t| t != m)) {
                    continue;
                }
                let image = texture.source();
                let slot = &mut images[image.index()];
                if slot
                    .get_or_insert_with(|| image_pixels(&image, &buffers, dir))
                    .is_none()
                {
                    continue;
                }
                if layout.is_none() {
                    let read = prim
                        .get(&gltf::Semantic::TexCoords(set))
                        .and_then(|a| vectors::<2>(a, &buffers));
                    let Some(read) = read else { continue };
                    uvs = read;
                    if let Some(([sx, sy], [dx, dy], turn)) = moved.flatten() {
                        let (sin, cos) = turn.sin_cos();
                        for uv in &mut uvs {
                            let (u, v) = (uv[0] * sx, uv[1] * sy);
                            *uv = [cos * u + sin * v + dx, cos * v - sin * u + dy];
                        }
                    }
                    layout = Some((set, moved.flatten()));
                    look.sampler = Sampler::read(&texture.sampler());
                }
                look.maps[map] = Some(image.index());
            }
            let tint = pbr.base_color_factor();
            let colors: Vec<[f32; 4]> = reader
                .read_colors(0)
                .map_or_else(Vec::new, |c| c.into_rgba_f32().collect());
            let mr = [pbr.metallic_factor(), pbr.roughness_factor()];
            let cutoff = match material.alpha_mode() {
                gltf::material::AlphaMode::Opaque => -1.0,
                // A cutoff of 0 keeps everything, so it is as good as opaque.
                gltf::material::AlphaMode::Mask => match material.alpha_cutoff() {
                    Some(c) if c <= 0.0 => -1.0,
                    c => c.unwrap_or(0.5),
                },
                gltf::material::AlphaMode::Blend => 0.0,
            };
            let joints: Vec<[u32; 4]> = match reader.read_joints(0).filter(|_| skinned) {
                Some(j) => j.into_u16().map(|j| j.map(u32::from)).collect(),
                None => vec![[rigid.unwrap_or(0), 0, 0, 0]; count],
            };
            let weights: Vec<[f32; 4]> = match reader.read_weights(0).filter(|_| skinned) {
                Some(w) => w.into_f32().collect(),
                None => vec![[f32::from(u8::from(rigid.is_some())), 0.0, 0.0, 0.0]; count],
            };
            let bones = |k: usize| SkinVertex {
                joints: joints.get(k).copied().unwrap_or_default(),
                weights: weights.get(k).copied().unwrap_or_default(),
            };
            // Any weight but 0 counts, so a damaged one (NaN) does too.
            let past = |b: SkinVertex| {
                (0..4).any(|i| b.weights[i] != 0.0 && b.joints[i] as usize >= skin_joints)
            };
            if skinned && (0..count).map(bones).any(past) {
                return Err(format!(
                    "a vertex names a joint past the first skin's {skin_joints}. Export it with one skin."
                ));
            }
            let vertex = |k: usize, normal: Vec3| {
                let c = colors.get(k).copied().unwrap_or([1.0; 4]);
                Vertex {
                    pos: world_m.transform_point3(Vec3::from(positions[k])).into(),
                    normal: (normal_m * normal).normalize_or_zero().into(),
                    color: std::array::from_fn(|i| tint[i] * c[i]),
                    mr,
                    uv: uvs.get(k).copied().unwrap_or_default(),
                    cutoff,
                }
            };
            let base = vertices.len() as u32;
            let first_index = indices.len() as u32;
            if let Some(normals) = &normals {
                vertices.extend((0..count).map(|k| vertex(k, normals[k].into())));
                skin_vertices.extend((0..count).map(bones));
                indices.extend(corners.iter().map(|i| base + i));
            } else {
                // Without normals glTF asks for flat faces, so each triangle gets corners of its own.
                for t in corners.as_chunks::<3>().0 {
                    let [a, b, c] = [0, 1, 2].map(|i| Vec3::from(positions[t[i] as usize]));
                    let n = (b - a).cross(c - a) * if mirrored { -1.0 } else { 1.0 };
                    vertices.extend(t.iter().map(|&k| vertex(k as usize, n)));
                    skin_vertices.extend(t.iter().map(|&k| bones(k as usize)));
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
    Ok(Model {
        vertices,
        indices,
        skin: skin.map(|s| (s, skin_vertices)),
        parts,
        images: images.into_iter().map(Option::flatten).collect(),
    })
}

/// A texture's scale, offset and turn, from `KHR_texture_transform`.
type Moved = ([f32; 2], [f32; 2], f32);

/// A material's texture, the set of coordinates it uses, and how they're moved.
fn mapped(info: gltf::texture::Info) -> (gltf::Texture, u32, Option<Option<Moved>>) {
    let t = info.texture_transform();
    let set = t
        .as_ref()
        .and_then(gltf::texture::TextureTransform::tex_coord)
        .unwrap_or(info.tex_coord());
    let t = t.map(|t| (t.scale(), t.offset(), t.rotation()));
    (info.texture(), set, Some(t))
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
    for start in 0..parents.len() {
        let mut up = parents[start];
        for _ in 0..parents.len() {
            up = up.and_then(|i| parents[i]);
        }
        if up.is_some() {
            return Err(format!("its node {start} is inside itself"));
        }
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
const SUPPORTED: [&str; 4] = [
    "KHR_materials_unlit",
    "KHR_materials_emissive_strength",
    "KHR_texture_transform",
    "KHR_mesh_quantization",
];

/// An image's RGBA pixels, or `None` if it isn't a PNG or JPEG we can read.
fn image_pixels(image: &gltf::Image, buffers: &[Vec<u8>], dir: &Path) -> Option<Pixels> {
    let bytes = match image.source() {
        gltf::image::Source::View { view, .. } => {
            let b = buffers.get(view.buffer().index())?;
            b.get(view.offset()..view.offset() + view.length())?
                .to_vec()
        }
        gltf::image::Source::Uri { uri, .. } => match uri.strip_prefix("data:") {
            Some(data) => base64(data.split_once(";base64,").map_or("", |(_, d)| d)).ok()?,
            None => {
                let file = percent_decode(uri);
                noir_core::scene::inside_folder(&file).ok()?;
                noir_core::files::read(&dir.join(file)).ok()?
            }
        },
    };
    // JPEG starts FF D8; anything else is tried as PNG.
    if bytes.starts_with(&[0xFF, 0xD8]) {
        decode_jpeg(&bytes)
    } else {
        crate::decode_png(&bytes).ok()
    }
}

/// A JPEG as RGBA bytes. One over [`crate::MAX_IMAGE_SIZE`] is refused from its
/// header, before any memory is set aside for it, as a PNG is.
pub(crate) fn decode_jpeg(bytes: &[u8]) -> Option<Pixels> {
    use zune_jpeg::zune_core::{
        bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions,
    };
    let limit = crate::MAX_IMAGE_SIZE as usize;
    let options = DecoderOptions::default()
        .set_max_width(limit)
        .set_max_height(limit)
        .jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut d = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    let rgba = d.decode().ok()?;
    let info = d.info()?;
    let (w, h) = (u32::from(info.width), u32::from(info.height));
    (rgba.len() == (w * h * 4) as usize).then_some((w, h, rgba))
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

// shortcut: only the file's first skin is played; give each skinned mesh its own when a model needs several.
fn read_skin(doc: &gltf::Document, buffers: &[Vec<u8>], parents: &[Option<usize>]) -> Option<Skin> {
    let skin = doc.skins().next()?;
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
    let joints: Vec<usize> = skin.joints().map(|j| j.index()).collect();
    let mut inverse_bind: Vec<Mat4> = skin
        .reader(get)
        .read_inverse_bind_matrices()
        .map_or_else(Vec::new, |m| {
            m.map(|m| Mat4::from_cols_array_2d(&m)).collect()
        });
    // One per joint, whatever the file has.
    inverse_bind.resize(joints.len(), Mat4::IDENTITY);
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
                    let (prop, values): (Prop, Vec<Vec4>) = match reader.read_outputs()? {
                        ReadOutputs::Translations(v) => (
                            Prop::Translation,
                            v.map(|v| Vec3::from(v).extend(0.0)).collect(),
                        ),
                        ReadOutputs::Rotations(v) => {
                            (Prop::Rotation, v.into_f32().map(Vec4::from).collect())
                        }
                        ReadOutputs::Scales(v) => {
                            (Prop::Scale, v.map(|v| Vec3::from(v).extend(0.0)).collect())
                        }
                        ReadOutputs::MorphTargetWeights(_) => return None,
                    };
                    let interpolation = ch.sampler().interpolation();
                    // Cubic splines store in-tangent, value, out-tangent per key.
                    // shortcut: they play as linear between their values; use the tangents if curves look off.
                    let values = if interpolation == gltf::animation::Interpolation::CubicSpline {
                        values.into_iter().skip(1).step_by(3).collect()
                    } else {
                        values
                    };
                    (!times.is_empty() && values.len() >= times.len()).then_some(Channel {
                        node: ch.target().node().index(),
                        prop,
                        step: interpolation == gltf::animation::Interpolation::Step,
                        times,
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
    Some(Skin {
        nodes,
        joints,
        inverse_bind,
        clips,
    })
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
            super::decode_jpeg(&b).is_some()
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
