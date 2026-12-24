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
use gltf::json::Value;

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
    let gltf::Gltf { document, mut blob } = match gltf::Gltf::from_slice_without_validation(bytes) {
        Ok(g) => g,
        Err(e) => without_pointers(bytes).ok_or_else(|| e.to_string())?,
    };
    // Compression and texture formats we can't decode would load as garbage or nothing.
    let mut json = document.into_json();
    if let Some(ext) = json
        .extensions_required
        .iter()
        .find(|e| !(SUPPORTED.contains(&e.as_str()) || e.starts_with("KHR_materials_")))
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
    // Files that need WebP name the image only in the extension.
    let images = json.images.len();
    for t in &mut json.textures {
        let webp = t.extensions.as_ref().and_then(|e| {
            let source = e.others.get("EXT_texture_webp")?.get("source")?.as_u64()?;
            u32::try_from(source).ok()
        });
        if let Some(i) = webp.filter(|i| (*i as usize) < images) {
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
    let buffers = doc
        .buffers()
        .map(|b| match b.source() {
            // Only the first buffer is the file's own. A copy for each of thousands would fill the memory.
            gltf::buffer::Source::Bin if b.index() > 0 => Ok(Vec::new()),
            gltf::buffer::Source::Bin => blob
                .take()
                .ok_or_else(|| "the .glb has no binary chunk".to_string()),
            gltf::buffer::Source::Uri(uri) => match uri.strip_prefix("data:") {
                Some(data) => base64(data.split_once(";base64,").map_or("", |(_, d)| d)),
                None => {
                    let file = percent_decode(uri);
                    noir_core::scene::inside_folder(&file)?;
                    noir_core::files::read(&dir.join(&file))
                        .map_err(|e| format!("buffer `{file}`: {e}"))
                }
            },
        })
        .collect::<Result<Vec<_>, _>>()?;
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
    let moves = moves || {
        use gltf::animation::Property;
        let mut channels = doc.animations().flat_map(|a| a.channels());
        channels.any(|c| c.target().property() != Property::MorphTargetWeights)
    };
    // The skins' joints one after the other, and where each skin's begin.
    let (mut skin, firsts) = if moves {
        let (skin, firsts) = read_skins(&doc, &buffers, &parents);
        (Some(skin), firsts)
    } else {
        (None, Vec::new())
    };
    let (mut vertices, mut indices, mut skin_vertices) = (Vec::new(), Vec::new(), Vec::new());
    let mut parts: Vec<Part> = Vec::new();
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
        let morphs = node.weights().or(mesh.weights()).unwrap_or_default();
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
            // shortcut: a mesh keeps the shape its file starts with; move it on the GPU to play morph animations.
            for (target, weight) in prim.morph_targets().zip(morphs) {
                let add = |to: &mut Vec<[f32; 3]>, by: Option<gltf::Accessor>| {
                    let by = by
                        .and_then(|a| vectors::<3>(a, &buffers))
                        .unwrap_or_default();
                    for (to, by) in to.iter_mut().zip(by) {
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
                    .get_or_insert_with(|| image_pixels(&image, &buffers, dir))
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
            };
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
        .get_or_insert_with(|| image_pixels(&image, buffers, dir))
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
const SUPPORTED: [&str; 7] = [
    "KHR_texture_transform",
    "KHR_mesh_quantization",
    "KHR_node_visibility",
    "KHR_lights_punctual",
    "KHR_animation_pointer",
    "EXT_mesh_gpu_instancing",
    "EXT_texture_webp",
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
            done.push((i.index(), image_pixels(i, buffers, dir)));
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

/// An image's RGBA pixels, or `None` if it isn't a PNG, JPEG or WebP we can read.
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
    // JPEG starts FF D8 and WebP RIFF; anything else is tried as PNG.
    if bytes.starts_with(&[0xFF, 0xD8]) {
        decode_jpeg(&bytes)
    } else if bytes.starts_with(b"RIFF") {
        decode_webp(&bytes)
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

/// A WebP as RGBA bytes, with the same limit as [`decode_jpeg`].
fn decode_webp(bytes: &[u8]) -> Option<Pixels> {
    let mut d = image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).ok()?;
    let (w, h) = d.dimensions();
    if w.max(h) > crate::MAX_IMAGE_SIZE {
        return None;
    }
    let mut px = vec![0; d.output_buffer_size()?];
    d.read_image(&mut px).ok()?;
    if !d.has_alpha() {
        px = (px.as_chunks::<3>().0.iter())
            .flat_map(|[r, g, b]| [*r, *g, *b, 255])
            .collect();
    }
    Some((w, h, px))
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
    let skin = Skin {
        nodes,
        joints,
        inverse_bind,
        clips,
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
