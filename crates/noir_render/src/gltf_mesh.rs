//! Loads a glTF 2.0 file (`.gltf` with embedded or side-by-side buffers, or
//! `.glb`) into one triangle mesh: every primitive of every node in the
//! default scene, with node transforms baked in and each material's base
//! color stored per vertex. Textures and animation are not read yet.

use std::path::Path;

use glam::{Mat3, Mat4, Vec3};

use crate::mesh::Vertex;

pub(crate) fn load(path: &Path) -> Result<(Vec<Vertex>, Vec<u32>), String> {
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
    let (mut vertices, mut indices) = (Vec::new(), Vec::new());
    let mut stack: Vec<(gltf::Node, Mat4)> = scene.nodes().map(|n| (n, Mat4::IDENTITY)).collect();
    while let Some((node, parent)) = stack.pop() {
        let world = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
        let normal_m = Mat3::from_mat4(world).inverse().transpose();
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
                for (p, n) in positions.iter().zip(&normals) {
                    vertices.push(Vertex {
                        pos: world.transform_point3(Vec3::from(*p)).into(),
                        normal: (normal_m * Vec3::from(*n)).normalize_or_zero().into(),
                        color: [r, g, b],
                        mr,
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
    Ok((vertices, indices))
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
