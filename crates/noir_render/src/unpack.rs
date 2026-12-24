//! Unpacks the compressed parts of a glTF file, before anything else reads them: meshes packed by
//! Draco (`KHR_draco_mesh_compression`), and any numbers packed by meshoptimizer
//! (`EXT_meshopt_compression` and its successor `KHR_meshopt_compression`). What comes out goes
//! into buffers of its own, and the file is changed to use those.

use draco_core::{DataType, DecodeLimits, FaceIndex, Mesh, MeshDecoder, PointAttribute};
use gltf::json::accessor::{Accessor, ComponentType as C, GenericComponentType};
use gltf::json::buffer::{Buffer, View};
use gltf::json::mesh::Mode;
use gltf::json::validation::Checked::Valid;
use gltf::json::validation::USize64;
use gltf::json::{Index, Root, Value};
use meshoptimizer as meshopt;

/// Compressed parts of a file that [`unpack`] reads.
pub(crate) const PACKED: [&str; 3] = [DRACO, "EXT_meshopt_compression", "KHR_meshopt_compression"];
const DRACO: &str = "KHR_draco_mesh_compression";

/// The most bytes that a file's compressed parts may have, all together. A few bytes can say that
/// they are billions.
const MOST: usize = 1 << 29;

/// Unpacks everything that is compressed, into new `buffers`.
pub(crate) fn unpack(root: &mut Root, buffers: &mut Vec<Vec<u8>>) -> Result<(), String> {
    let mut out = Unpack {
        root,
        buffers,
        left: MOST,
    };
    out.views()?;
    out.meshes()
}

struct Unpack<'a> {
    root: &'a mut Root,
    buffers: &'a mut Vec<Vec<u8>>,
    /// How many more bytes may come out.
    left: usize,
}

impl Unpack<'_> {
    fn take(&mut self, bytes: Option<usize>) -> Result<usize, String> {
        let bytes = bytes.filter(|b| *b <= self.left).ok_or_else(|| {
            let most = MOST >> 20;
            format!(
                "its compressed parts are larger than {most} MB unpacked. Split it into several models."
            )
        })?;
        self.left -= bytes;
        Ok(bytes)
    }

    /// Adds a buffer that has `bytes`, and returns its place.
    fn add(&mut self, bytes: Vec<u8>) -> Index<Buffer> {
        self.root.buffers.push(Buffer {
            byte_length: USize64::from(bytes.len()),
            name: None,
            uri: None,
            extensions: None,
            extras: Default::default(),
        });
        self.buffers.push(bytes);
        Index::new(self.buffers.len() as u32 - 1)
    }

    /// The bytes of a buffer from `at` on, if it has as many.
    fn bytes(&self, buffer: Option<usize>, at: usize, long: usize) -> Option<&[u8]> {
        self.buffers.get(buffer?)?.get(at..at.checked_add(long)?)
    }

    /// Unpacks what meshoptimizer packed.
    fn views(&mut self) -> Result<(), String> {
        for i in 0..self.root.buffer_views.len() {
            let view = &self.root.buffer_views[i];
            let others = view.extensions.as_ref().map(|e| &e.others);
            let packed = others.and_then(|o| PACKED[1..].iter().find_map(|name| o.get(*name)));
            let Some(packed) = packed.cloned() else {
                continue;
            };
            let damaged = |e: &str| format!("its compressed part {i} is damaged ({e})");
            let number = |key: &str| usize::try_from(packed[key].as_u64()?).ok();
            let (count, stride) = number("count")
                .zip(number("byteStride"))
                .ok_or_else(|| damaged("it doesn't say how long it is"))?;
            let long = self.take(count.checked_mul(stride))?;
            let (at, size) = (number("byteOffset").unwrap_or(0), number("byteLength"));
            let from = self
                .bytes(number("buffer"), at, size.unwrap_or(usize::MAX))
                .ok_or_else(|| damaged("it ends past the end of the file"))?;
            let bytes = meshopt_bytes(&packed, from, count, stride, long)
                .map_err(|e| damaged(&e.to_string()))?;
            let buffer = self.add(bytes);
            let view = &mut self.root.buffer_views[i];
            view.buffer = buffer;
            view.byte_offset = None;
            view.byte_length = USize64::from(long);
        }
        Ok(())
    }

    /// Unpacks the meshes that Draco packed. One that is also there as it is stays that way.
    fn meshes(&mut self) -> Result<(), String> {
        for m in 0..self.root.meshes.len() {
            for p in 0..self.root.meshes[m].primitives.len() {
                let prim = &self.root.meshes[m].primitives[p];
                let others = prim.extensions.as_ref().map(|e| &e.others);
                let Some(packed) = others.and_then(|o| o.get(DRACO)) else {
                    continue;
                };
                let plain = |i: &Index<Accessor>| {
                    let accessor = self.root.accessors.get(i.value());
                    accessor.is_some_and(|a| a.buffer_view.is_some())
                };
                if prim.attributes.values().all(plain) {
                    continue;
                }
                let name = self.root.meshes[m].name.clone().unwrap_or_default();
                let packed = packed.clone();
                self.mesh(m, p, &packed)
                    .map_err(|e| format!("its compressed mesh `{name}` is damaged: {e}"))?;
            }
        }
        Ok(())
    }

    fn mesh(&mut self, m: usize, p: usize, packed: &Value) -> Result<(), String> {
        let view = packed["bufferView"].as_u64();
        let view = view.and_then(|v| self.root.buffer_views.get(usize::try_from(v).ok()?));
        let from = view.and_then(|v| {
            let at = usize::try_from(v.byte_offset.unwrap_or_default().0).ok()?;
            self.bytes(
                Some(v.buffer.value()),
                at,
                usize::try_from(v.byte_length.0).ok()?,
            )
        });
        let from = from.ok_or("it ends past the end of the file")?;
        let limits = DecodeLimits::default()
            .with_max_points(self.left as u64 / 12)
            .with_max_faces(self.left as u64 / 12)
            .with_max_decoded_bytes(self.left as u64);
        let mesh = MeshDecoder::new()
            .decode_bytes(from, limits)
            .map_err(|e| e.to_string())?;
        let corners = self.take(mesh.num_faces().checked_mul(12))?;
        let mut bytes = Vec::with_capacity(corners);
        for f in 0..mesh.num_faces() {
            for corner in mesh.face(FaceIndex(f as u32)) {
                bytes.extend(corner.0.to_le_bytes());
            }
        }
        let prim = &self.root.meshes[m].primitives[p];
        let indices = prim.indices.ok_or("it has no indices")?;
        let wanted: Vec<(String, Index<Accessor>)> = (prim.attributes.iter())
            .map(|(semantic, i)| (semantic.to_string(), *i))
            .collect();
        self.place(indices, bytes, mesh.num_faces() * 3, Some(C::U32))?;
        for (name, i) in wanted {
            // One that isn't packed is where its accessor says.
            let Some(id) = packed["attributes"][&name].as_u64() else {
                continue;
            };
            let from = u32::try_from(id).ok();
            let from = from.and_then(|id| mesh.attribute_by_unique_id(id));
            let from = from.ok_or_else(|| format!("it has no {name}"))?;
            let accessor = self.accessor(i)?;
            let (Valid(t), Valid(c)) = (accessor.type_, accessor.component_type) else {
                return Err(format!("its {name} has an unknown type"));
            };
            if t.multiplicity() != from.num_components() as usize {
                return Err(format!("its {name} has the wrong type"));
            }
            let size = t.multiplicity() * c.0.size();
            self.take(mesh.num_points().checked_mul(size))?;
            let bytes = values(&mesh, from, c.0)?;
            self.place(i, bytes, mesh.num_points(), None)?;
        }
        // Whatever it was, it is triangles now.
        self.root.meshes[m].primitives[p].mode = Valid(Mode::Triangles);
        Ok(())
    }

    fn accessor(&mut self, i: Index<Accessor>) -> Result<&mut Accessor, String> {
        let i = i.value();
        let missing = || format!("it uses accessor {i}, which the file doesn't have");
        self.root.accessors.get_mut(i).ok_or_else(missing)
    }

    /// Gives an accessor `count` values, which are `bytes`.
    fn place(
        &mut self,
        i: Index<Accessor>,
        bytes: Vec<u8>,
        count: usize,
        component: Option<C>,
    ) -> Result<(), String> {
        let long = bytes.len();
        let buffer = self.add(bytes);
        let view = Index::new(self.root.buffer_views.len() as u32);
        self.root.buffer_views.push(View {
            buffer,
            byte_length: USize64::from(long),
            byte_offset: None,
            byte_stride: None,
            name: None,
            target: None,
            extensions: None,
            extras: Default::default(),
        });
        let accessor = self.accessor(i)?;
        accessor.buffer_view = Some(view);
        accessor.byte_offset = None;
        accessor.sparse = None;
        accessor.count = USize64::from(count);
        if let Some(c) = component {
            accessor.component_type = Valid(GenericComponentType(c));
        }
        Ok(())
    }
}

/// What meshoptimizer packed into `from`: `count` values of `stride` bytes, `long` altogether.
fn meshopt_bytes(
    packed: &Value,
    from: &[u8],
    count: usize,
    stride: usize,
    long: usize,
) -> meshopt::Result<Vec<u8>> {
    // The smallest that `long` bytes can be, so that memory for them isn't set aside in vain.
    if long / 1024 > from.len() {
        return Err(meshopt::Error::BufferTooSmall("it ends too early"));
    }
    let mode = packed["mode"].as_str().unwrap_or_default();
    if mode == "ATTRIBUTES" {
        let mut out = vec![0; long];
        meshopt::decode_vertex_buffer(&mut out, count, stride, from, from.len())?;
        match packed["filter"].as_str().unwrap_or("NONE") {
            "NONE" => {}
            "OCTAHEDRAL" => meshopt::decode_filter_oct(&mut out, count, stride)?,
            "QUATERNION" => meshopt::decode_filter_quat(&mut out, count, stride)?,
            "EXPONENTIAL" => meshopt::decode_filter_exp(&mut out, count, stride)?,
            "COLOR" => meshopt::decode_filter_color(&mut out, count, stride)?,
            _ => return Err(meshopt::Error::InvalidArgument("an unknown filter")),
        }
        return Ok(out);
    }
    let mut out = vec![0u32; count];
    match mode {
        "TRIANGLES" => meshopt::decode_index_buffer(&mut out, count, from, from.len())?,
        "INDICES" => meshopt::decode_index_sequence(&mut out, count, from, from.len())?,
        _ => return Err(meshopt::Error::InvalidArgument("an unknown mode")),
    }
    Ok(match stride {
        2 => out.iter().flat_map(|i| (*i as u16).to_le_bytes()).collect(),
        4 => out.iter().flat_map(|i| i.to_le_bytes()).collect(),
        _ => {
            return Err(meshopt::Error::InvalidArgument(
                "its indices have an odd size",
            ));
        }
    })
}

/// The values of a mesh's points, as bytes of the type that the file asks for.
fn values(mesh: &Mesh, from: &PointAttribute, to: C) -> Result<Vec<u8>, String> {
    macro_rules! read {
        ($t:ty) => {{
            let values = from.read_values_strict::<$t>(mesh.num_points());
            let values = values.map_err(|e| e.to_string())?.into_iter();
            // Rust's casts stay in range.
            match to {
                C::I8 => values.flat_map(|v| (v as i8).to_le_bytes()).collect(),
                C::U8 => values.flat_map(|v| (v as u8).to_le_bytes()).collect(),
                C::I16 => values.flat_map(|v| (v as i16).to_le_bytes()).collect(),
                C::U16 => values.flat_map(|v| (v as u16).to_le_bytes()).collect(),
                C::U32 => values.flat_map(|v| (v as u32).to_le_bytes()).collect(),
                C::F32 => values.flat_map(|v| (v as f32).to_le_bytes()).collect(),
            }
        }};
    }
    Ok(match from.data_type() {
        DataType::Int8 => read!(i8),
        DataType::Uint8 => read!(u8),
        DataType::Int16 => read!(i16),
        DataType::Uint16 => read!(u16),
        DataType::Int32 => read!(i32),
        DataType::Uint32 => read!(u32),
        DataType::Float32 => read!(f32),
        _ => return Err("it has numbers of an unknown type".into()),
    })
}
