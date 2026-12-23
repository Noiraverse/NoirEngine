//! Checks a glTF file before it is read. The `gltf` crate takes these things
//! for granted, and a damaged file that broke one of them ended the game
//! instead of giving an error.

use gltf::json::accessor::{Accessor, ComponentType as C, Type};
use gltf::json::animation::Property;
use gltf::json::mesh::Semantic;
use gltf::json::validation::Checked::Valid;
use gltf::json::{Index, Root};

/// The most zeros an accessor without data of its own may stand for.
const MAX_ZEROS: u64 = 65_536;

/// An error if reading what the engine uses from the file could go wrong.
/// Anything the `gltf` crate itself checks is left to it.
pub(crate) fn check(root: &Root) -> Result<(), String> {
    for (i, v) in root.buffer_views.iter().enumerate() {
        let start = v.byte_offset.unwrap_or_default().0;
        // Offsets are added as `usize`, which is 32 bits on the web.
        if end(start, 1, 1, v.byte_length.0).is_none() {
            return Err(format!("its buffer view {i} ends past 4 GB"));
        }
    }
    let uses = Uses { root };
    for p in root.meshes.iter().flat_map(|m| &m.primitives) {
        if let Some(i) = p.indices {
            uses.typed(i, &[Type::Scalar], &[C::U8, C::U16, C::U32])?;
        }
        for (semantic, &i) in &p.attributes {
            let Valid(semantic) = semantic else { continue };
            match semantic {
                Semantic::Positions | Semantic::Normals | Semantic::TexCoords(_) => {
                    uses.layout(i)?;
                }
                Semantic::Colors(0) => {
                    uses.typed(i, &[Type::Vec3, Type::Vec4], &[C::U8, C::U16, C::F32])?;
                }
                Semantic::Joints(0) => uses.typed(i, &[Type::Vec4], &[C::U8, C::U16])?,
                Semantic::Weights(0) => {
                    uses.typed(i, &[Type::Vec4], &[C::U8, C::U16, C::F32])?;
                }
                _ => {}
            }
        }
    }
    let targets = root.meshes.iter().flat_map(|m| &m.primitives);
    for t in targets.flat_map(|p| p.targets.iter().flatten()) {
        for i in [t.positions, t.normals].into_iter().flatten() {
            uses.layout(i)?;
        }
    }
    // The copies of a mesh, which the gltf crate knows nothing about.
    for e in root.nodes.iter().filter_map(|n| n.extensions.as_ref()) {
        let copies = e.others.get("EXT_mesh_gpu_instancing");
        let attributes = copies.and_then(|e| e["attributes"].as_object());
        for i in attributes.into_iter().flat_map(|a| a.values()) {
            let i = i.as_u64().and_then(|i| u32::try_from(i).ok());
            uses.layout(Index::new(i.unwrap_or(u32::MAX)))?;
        }
    }
    for i in root.skins.iter().filter_map(|s| s.inverse_bind_matrices) {
        uses.typed(i, &[Type::Mat4], &[C::F32])?;
    }
    for a in &root.animations {
        for channel in &a.channels {
            let Some(sampler) = a.samplers.get(channel.sampler.value()) else {
                continue;
            };
            uses.typed(sampler.input, &[Type::Scalar], &[C::F32])?;
            let any = [C::I8, C::U8, C::I16, C::U16, C::F32];
            match channel.target.path {
                Valid(Property::Translation | Property::Scale) => {
                    uses.typed(sampler.output, &[Type::Vec3], &[C::F32])?;
                }
                Valid(Property::Rotation) => uses.typed(sampler.output, &[Type::Vec4], &any)?,
                Valid(Property::MorphTargetWeights) => {
                    uses.typed(sampler.output, &[Type::Scalar], &any)?;
                }
                _ => {}
            }
        }
    }
    Ok(())
}

struct Uses<'a> {
    root: &'a Root,
}

impl Uses<'_> {
    fn get(&self, i: Index<Accessor>) -> Result<&Accessor, String> {
        let i = i.value();
        self.root
            .accessors
            .get(i)
            .ok_or_else(|| format!("it uses accessor {i}, which it doesn't have"))
    }

    /// The accessor must have values, of one of these types.
    fn typed(&self, i: Index<Accessor>, types: &[Type], parts: &[C]) -> Result<(), String> {
        let a = self.get(i)?;
        let ok = matches!(a.type_, Valid(t) if types.contains(&t))
            && matches!(a.component_type, Valid(c) if parts.contains(&c.0))
            && a.count.0 > 0;
        if !ok {
            return Err(format!(
                "its accessor {} is empty or has the wrong type for what uses it",
                i.value()
            ));
        }
        self.layout(i)
    }

    /// The accessor's values must not overlap or end past what can be counted.
    /// Values past the end of the file are fine here: they are read as missing.
    fn layout(&self, i: Index<Accessor>) -> Result<(), String> {
        let a = self.get(i)?;
        let (Valid(t), Valid(c)) = (a.type_, a.component_type) else {
            return Ok(());
        };
        let size = (t.multiplicity() * c.0.size()) as u64;
        let fits = |view: Index<gltf::json::buffer::View>, offset: u64, count: u64, size: u64| {
            let Some(view) = self.root.buffer_views.get(view.value()) else {
                return true; // The gltf crate reports it.
            };
            let stride = match view.byte_stride {
                Some(s) if s.0 > 0 => s.0 as u64,
                _ => size,
            };
            stride >= size && end(offset, stride, count, size).is_some()
        };
        let base = a
            .buffer_view
            .is_none_or(|v| fits(v, a.byte_offset.unwrap_or_default().0, a.count.0, size));
        let sparse = a.sparse.as_ref().is_none_or(|s| {
            let index = match s.indices.component_type {
                Valid(c) => c.0.size() as u64,
                _ => 1,
            };
            s.count.0 > 0
                && (a.buffer_view.is_some() || a.count.0 <= MAX_ZEROS)
                && fits(
                    s.indices.buffer_view,
                    s.indices.byte_offset.0,
                    s.count.0,
                    index,
                )
                && fits(
                    s.values.buffer_view,
                    s.values.byte_offset.0,
                    s.count.0,
                    size,
                )
        });
        if base && sparse {
            Ok(())
        } else {
            Err(format!("its accessor {} is damaged", i.value()))
        }
    }
}

/// Where `count` values of `size` bytes, `stride` apart, end; `None` past 4 GB.
fn end(start: u64, stride: u64, count: u64, size: u64) -> Option<u32> {
    let last = stride.checked_mul(count.saturating_sub(1))?;
    let end = start.checked_add(last)?.checked_add(size)?;
    u32::try_from(end).ok()
}

#[cfg(test)]
mod tests {
    /// A triangle with colors, whose `from` text is replaced with `to`.
    fn load(from: &str, to: &str) -> Result<(), String> {
        let json = r#"{"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0,"COLOR_0":1},"indices":2}]}],
            "buffers":[{"byteLength":80,"uri":"data:;base64,DATA"}],
            "bufferViews":[{"buffer":0,"byteLength":36},{"buffer":0,"byteOffset":36,"byteLength":36},
                {"buffer":0,"byteOffset":72,"byteLength":6}],
            "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,1]},
                {"bufferView":1,"componentType":5126,"count":3,"type":"VEC3"},
                {"bufferView":2,"componentType":5123,"count":3,"type":"SCALAR"}]}"#;
        assert!(json.contains(from));
        let json = json.replacen(from, to, 1).replace("DATA", &"A".repeat(108));
        crate::gltf_mesh::parse(json.as_bytes(), std::path::Path::new(".")).map(|_| ())
    }

    #[test]
    fn a_damaged_model_is_an_error_not_a_crash() {
        load("DATA", "DATA").unwrap();
        let short = b"glTF\x02\0\0\0\x03\0\0\0";
        assert!(crate::gltf_mesh::parse(short, std::path::Path::new(".")).is_err());
        for (from, to) in [
            (r#""POSITION":0"#, r#""POSITION":9"#),
            (r#"5123,"count":3"#, r#"5126,"count":3"#),
            (r#"5123,"count":3"#, r#"5123,"count":0"#),
            (r#""COLOR_0":1"#, r#""COLOR_0":2"#),
            (
                r#""byteOffset":36,"#,
                r#""byteOffset":18446744073709551615,"#,
            ),
            (r#""byteLength":36}"#, r#""byteLength":36,"byteStride":4}"#),
            // Four billion zeros, from a few bytes.
            (
                r#"{"bufferView":0,"componentType":5126,"count":3"#,
                r#"{"sparse":{"count":1,"indices":{"bufferView":2,"componentType":5123},"values":{"bufferView":1}},"componentType":5126,"count":4000000000"#,
            ),
        ] {
            assert!(load(from, to).is_err(), "{to} loaded");
        }
    }
}
