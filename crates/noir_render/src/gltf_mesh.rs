//! Loads a glTF 2.0 file (`.gltf` with embedded or side-by-side buffers, or
//! `.glb`) into one triangle mesh: every primitive of every node in the
//! default scene, with node transforms baked in and each material's base
//! color and metallic-roughness stored per vertex. The first skin and all
//! animations are kept for skinned playback. Textures are not read yet.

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
        let mut nodes = self.nodes.clone();
        let found = if clip.is_empty() {
            self.clips.first()
        } else {
            self.clips.iter().find(|c| c.name == clip)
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
pub(crate) type Model = (Vec<Vertex>, Vec<u32>, Option<(Skin, Vec<SkinVertex>)>);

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
                None => std::fs::read(dir.join(uri)).map_err(|e| format!("buffer `{uri}`: {e}")),
            },
        })
        .collect::<Result<Vec<_>, _>>()?;
    let scene = doc
        .default_scene()
        .or_else(|| doc.scenes().next())
        .ok_or("the file has no scene")?;
    let (mut vertices, mut indices, mut skin_vertices) = (Vec::new(), Vec::new(), Vec::new());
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
                let mr = [pbr.metallic_factor(), pbr.roughness_factor()];
                let base = vertices.len() as u32;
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
            }
        }
        stack.extend(node.children().map(|c| (c, world)));
    }
    if indices.is_empty() {
        return Err("the file has no triangles".into());
    }
    let skin =
        read_skin(&doc, &buffers).filter(|_| skin_vertices.iter().any(|s| s.weights != [0.0; 4]));
    Ok((vertices, indices, skin.map(|s| (s, skin_vertices))))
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
    fn base64_decodes() {
        assert_eq!(super::base64("aGVsbG8gd29ybGQ=").unwrap(), b"hello world");
        assert_eq!(super::base64("AAECAw==").unwrap(), [0, 1, 2, 3]);
        assert!(super::base64("a$b").is_err());
    }
}
