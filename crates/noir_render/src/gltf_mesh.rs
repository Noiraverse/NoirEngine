//! Loads a glTF 2.0 file (`.gltf` with embedded or side-by-side buffers, or
//! `.glb`) into one triangle mesh: every primitive of every node in the
//! default scene, with node transforms baked in and each material's base
//! color and metallic-roughness stored per vertex. The first skin and all
//! animations are kept for skinned playback. Each primitive's PNG or JPEG
//! base color texture is kept with the run of triangles that uses it.

use std::ops::Range;
use std::path::Path;

use glam::{Mat3, Mat4, Quat, Vec3, Vec4};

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
    /// Index into [`Model::images`], or `None` for untextured.
    pub(crate) image: Option<usize>,
}

impl Model {
    /// One untextured part, for the built-in shapes.
    pub(crate) fn plain(vertices: Vec<Vertex>, indices: Vec<u32>) -> Model {
        let parts = vec![Part {
            vertices: 0..vertices.len() as u32,
            indices: 0..indices.len() as u32,
            image: None,
        }];
        Model {
            vertices,
            indices,
            skin: None,
            parts,
            images: Vec::new(),
        }
    }
}

pub(crate) fn load(path: &Path) -> Result<Model, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let doc = gltf::Gltf::from_slice(&bytes).map_err(|e| e.to_string())?;
    let dir = path.parent().unwrap_or(Path::new("."));
    let buffers = doc
        .buffers()
        .map(|b| match b.source() {
            gltf::buffer::Source::Bin => doc
                .blob
                .clone()
                .ok_or_else(|| "the .glb has no binary chunk".to_string()),
            gltf::buffer::Source::Uri(uri) => match uri.strip_prefix("data:") {
                Some(data) => base64(data.split_once(";base64,").map_or("", |(_, d)| d)),
                None => noir_core::scene::inside_folder(uri).and_then(|()| {
                    std::fs::read(dir.join(uri)).map_err(|e| format!("buffer `{uri}`: {e}"))
                }),
            },
        })
        .collect::<Result<Vec<_>, _>>()?;
    // Compression and texture formats we can't decode would load as garbage or nothing.
    if let Some(ext) = doc.extensions_required().find(|e| !SUPPORTED.contains(e)) {
        return Err(format!(
            "it needs the glTF extension {ext}, which NoirEngine doesn't read. Export it without that extension."
        ));
    }
    // Each image decoded on first use; the inner `None` marks one we can't read.
    let mut images: Vec<Option<Option<Pixels>>> = vec![None; doc.images().len()];
    let scene = doc
        .default_scene()
        .or_else(|| doc.scenes().next())
        .ok_or("the file has no scene")?;
    let (mut vertices, mut indices, mut skin_vertices) = (Vec::new(), Vec::new(), Vec::new());
    let mut parts: Vec<Part> = Vec::new();
    let mut stack: Vec<(gltf::Node, Mat4)> = scene.nodes().map(|n| (n, Mat4::IDENTITY)).collect();
    while let Some((node, parent)) = stack.pop() {
        let world = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
        // A skinned mesh's own node transform is ignored (glTF 2.0, 3.7.3): its joints place it.
        let skinned = node.skin().is_some();
        let world_m = if skinned { Mat4::IDENTITY } else { world };
        let normal_m = Mat3::from_mat4(world_m).inverse().transpose();
        if let Some(mesh) = node.mesh() {
            for prim in mesh.primitives() {
                if prim.mode() != gltf::mesh::Mode::Triangles {
                    continue;
                }
                let reader = prim.reader(|b| buffers.get(b.index()).map(Vec::as_slice));
                let Some(positions) = reader.read_positions() else {
                    continue;
                };
                let positions: Vec<[f32; 3]> = positions.collect();
                let normals: Vec<[f32; 3]> = reader
                    .read_normals()
                    .map_or_else(|| vec![[0.0, 1.0, 0.0]; positions.len()], Iterator::collect);
                let pbr = prim.material().pbr_metallic_roughness();
                let [r, g, b, _] = pbr.base_color_factor();
                let texture = pbr.base_color_texture().and_then(|info| {
                    let uvs: Vec<[f32; 2]> = reader
                        .read_tex_coords(info.tex_coord())?
                        .into_f32()
                        .collect();
                    let image = info.texture().source();
                    let slot = &mut images[image.index()];
                    slot.get_or_insert_with(|| image_pixels(&image, &buffers, dir))
                        .as_ref()?;
                    Some((image.index(), uvs))
                });
                let mr = [pbr.metallic_factor(), pbr.roughness_factor()];
                let base = vertices.len() as u32;
                let first_index = indices.len() as u32;
                let joints: Vec<[u32; 4]> = match reader.read_joints(0).filter(|_| skinned) {
                    Some(j) => j.into_u16().map(|j| j.map(u32::from)).collect(),
                    None => vec![[0; 4]; positions.len()],
                };
                let weights: Vec<[f32; 4]> = match reader.read_weights(0).filter(|_| skinned) {
                    Some(w) => w.into_f32().collect(),
                    None => vec![[0.0; 4]; positions.len()],
                };
                for (k, (p, n)) in positions.iter().zip(&normals).enumerate() {
                    vertices.push(Vertex {
                        pos: world_m.transform_point3(Vec3::from(*p)).into(),
                        normal: (normal_m * Vec3::from(*n)).normalize_or_zero().into(),
                        color: [r, g, b],
                        mr,
                        uv: texture
                            .as_ref()
                            .and_then(|(_, uvs)| uvs.get(k).copied())
                            .unwrap_or_default(),
                    });
                    skin_vertices.push(SkinVertex {
                        joints: joints.get(k).copied().unwrap_or_default(),
                        weights: weights.get(k).copied().unwrap_or_default(),
                    });
                }
                match reader.read_indices() {
                    Some(i) => indices.extend(i.into_u32().map(|i| base + i)),
                    None => indices.extend(base..base + positions.len() as u32),
                }
                let image = texture.map(|(i, _)| i);
                let (v_end, i_end) = (vertices.len() as u32, indices.len() as u32);
                match parts.last_mut() {
                    // Neighbors with the same texture draw as one.
                    Some(p) if p.image == image => {
                        p.vertices.end = v_end;
                        p.indices.end = i_end;
                    }
                    _ => parts.push(Part {
                        vertices: base..v_end,
                        indices: first_index..i_end,
                        image,
                    }),
                }
            }
        }
        stack.extend(node.children().map(|c| (c, world)));
    }
    if indices.is_empty() {
        return Err("the file has no triangles".into());
    }
    let skin =
        read_skin(&doc, &buffers).filter(|_| skin_vertices.iter().any(|s| s.weights != [0.0; 4]));
    Ok(Model {
        vertices,
        indices,
        skin: skin.map(|s| (s, skin_vertices)),
        parts,
        images: images.into_iter().map(Option::flatten).collect(),
    })
}

/// Width, height and RGBA bytes.
pub(crate) type Pixels = (u32, u32, Vec<u8>);

/// Required glTF extensions that change nothing we read.
const SUPPORTED: [&str; 3] = [
    "KHR_materials_unlit",
    "KHR_texture_transform",
    "KHR_mesh_quantization",
];

/// An image's RGBA pixels, or `None` if it isn't a PNG we can read.
// shortcut: PNG only, and sampled per vertex, so detail between vertices is lost; add UVs and per-material textures to the mesh pass when a game needs sharp model textures.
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
                std::fs::read(dir.join(file)).ok()?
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

/// A JPEG as RGBA bytes.
fn decode_jpeg(bytes: &[u8]) -> Option<Pixels> {
    use zune_jpeg::zune_core::{
        bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions,
    };
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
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
fn read_skin(doc: &gltf::Gltf, buffers: &[Vec<u8>]) -> Option<Skin> {
    let skin = doc.skins().next()?;
    let get = |b: gltf::Buffer| buffers.get(b.index()).map(Vec::as_slice);
    let mut nodes: Vec<Node> = doc
        .nodes()
        .map(|n| {
            let (t, r, s) = n.transform().decomposed();
            Node {
                parent: None,
                t: t.into(),
                r: Quat::from_array(r),
                s: s.into(),
            }
        })
        .collect();
    for n in doc.nodes() {
        for c in n.children() {
            nodes[c.index()].parent = Some(n.index());
        }
    }
    let joints: Vec<usize> = skin.joints().map(|j| j.index()).collect();
    let inverse_bind = match skin.reader(get).read_inverse_bind_matrices() {
        Some(m) => m.map(|m| Mat4::from_cols_array_2d(&m)).collect(),
        None => vec![Mat4::IDENTITY; joints.len()],
    };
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
    fn base64_decodes() {
        assert_eq!(super::base64("aGVsbG8gd29ybGQ=").unwrap(), b"hello world");
        assert_eq!(super::base64("AAECAw==").unwrap(), [0, 1, 2, 3]);
        assert!(super::base64("a$b").is_err());
    }
}
