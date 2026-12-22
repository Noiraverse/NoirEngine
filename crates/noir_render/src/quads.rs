//! A scene's sprites in the compact form that goes to the GPU as it is: 28
//! bytes each, written straight from the world's storage.

use crate::TextureId;
use bytemuck::{Pod, Zeroable};
use std::ops::Range;

/// One sprite of a scene. The 2D lights shade every one of them.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct Quad {
    /// Top-left corner, in world units.
    pub pos: [f32; 2],
    /// Width and height, in world units.
    pub size: [f32; 2],
    /// Multiplies the texture color, sRGB with straight alpha.
    pub color: [u8; 4],
    /// Radians about the center, turning +x toward +y.
    pub angle: f32,
    /// Which of [`Quads::looks`] it shows.
    pub look: u32,
}

/// An image, or `None` for a solid color, and the rectangle of it to show as
/// `[u_min, v_min, u_max, v_max]`.
pub type Look = (Option<TextureId>, [f32; 4]);

/// The scene's sprites of one frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Quads {
    /// How many of the frame's `sprites` draw before (under) these.
    pub at: usize,
    /// Drawn in order; later ones cover earlier ones.
    pub list: Vec<Quad>,
    /// What the sprites show. Many sprites share one.
    pub looks: Vec<Look>,
}

/// An image file and the cell of it that a sprite shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Shown<'w> {
    pub cell: [u32; 3],
    pub file: &'w str,
}

// A scene with mixed images looks one of these up for every sprite, so the
// hash is one step. It reads the ends of the name, where files differ most.
impl std::hash::Hash for Shown<'_> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        let name = self.file.as_bytes();
        let ends = match (name.first_chunk::<8>(), name.last_chunk::<8>()) {
            (Some(a), Some(b)) => u64::from_le_bytes(*a) ^ u64::from_le_bytes(*b).rotate_left(29),
            _ => name.iter().fold(0, |n, b| n << 8 | u64::from(*b)),
        };
        let [cols, rows, cell] = self.cell.map(u64::from);
        let sheet = (cols << 32 | rows).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        state.write_u64(ends ^ sheet ^ cell << 17 ^ (name.len() as u64) << 50);
    }
}

/// Spreads the one number that [`Shown`] hashes to.
#[derive(Default)]
pub(crate) struct ShownHasher(u64);

impl std::hash::Hasher for ShownHasher {
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.write_u64(u64::from(*b));
        }
    }
    fn write_u64(&mut self, n: u64) {
        let n = (self.0 ^ n).wrapping_mul(0x517c_c1b7_2722_0a95);
        self.0 = n ^ n >> 32;
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

/// Texels in a row of the table texture.
const WIDTH: u32 = 256;

/// The GPU side: a pipeline that reads [`Quad`]s, and a table texture. The
/// table's first row turns a color byte into linear light (x) and alpha (y);
/// each texel after it is the rectangle of one look.
pub(crate) struct QuadPass {
    pub pipeline: wgpu::RenderPipeline,
    pub table: wgpu::BindGroup,
    pub buffer: wgpu::Buffer,
    capacity: u64,
    layout: wgpu::BindGroupLayout,
    texture: wgpu::Texture,
    /// What the table holds after its first row, to skip equal uploads.
    rects: Vec<[f32; 4]>,
    /// Memory that sprites go to the graphics card through, used again once
    /// it's done with it. A browser has no such memory to share.
    #[cfg(not(target_arch = "wasm32"))]
    belt: wgpu::util::StagingBelt,
}

impl QuadPass {
    /// `groups` are the layouts of the camera and the sprite texture.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        shader: &wgpu::ShaderModule,
        groups: [&wgpu::BindGroupLayout; 2],
        format: wgpu::TextureFormat,
    ) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("quad table"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("quads"),
            bind_group_layouts: &[Some(groups[0]), Some(groups[1]), Some(&layout)],
            immediate_size: 0,
        });
        let attributes = wgpu::vertex_attr_array![
            0 => Float32x2, 1 => Float32x2, 2 => Uint8x4, 3 => Float32, 4 => Uint32
        ];
        let pipeline = crate::sprite_pipeline(
            device,
            shader,
            &pipeline_layout,
            "vs_quad",
            wgpu::VertexBufferLayout {
                array_stride: size_of::<Quad>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &attributes,
            },
            format,
        );
        let (texture, table) = table(device, queue, &layout, 2);
        let capacity = 256;
        QuadPass {
            pipeline,
            table,
            buffer: crate::instance_buffer(device, capacity * size_of::<Quad>() as u64),
            capacity,
            layout,
            texture,
            rects: Vec::new(),
            #[cfg(not(target_arch = "wasm32"))]
            belt: belt(device, capacity),
        }
    }

    /// Sends the sprites and the rectangle of each look, if it changed.
    pub fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        list: &[Quad],
        rects: Vec<[f32; 4]>,
    ) {
        let needed = list.len() as u64;
        if needed > self.capacity {
            self.capacity = needed.next_power_of_two();
            self.buffer = crate::instance_buffer(device, self.capacity * size_of::<Quad>() as u64);
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.belt = belt(device, self.capacity);
            }
        }
        let bytes: &[u8] = bytemuck::cast_slice(list);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(size) = wgpu::BufferSize::new(bytes.len() as u64) {
            self.belt
                .write_buffer(encoder, &self.buffer, 0, size)
                .copy_from_slice(bytes);
            self.belt.finish_and_recall_on_submit(encoder);
        }
        #[cfg(target_arch = "wasm32")]
        if !bytes.is_empty() {
            let _ = encoder;
            queue.write_buffer(&self.buffer, 0, bytes);
        }
        if rects == self.rects {
            return;
        }
        // shortcut: past about 500,000 different looks in one frame the rest draw as one texel.
        let most = device.limits().max_texture_dimension_2d;
        let rows = (rects.len() as u32).div_ceil(WIDTH).min(most - 1);
        if rows + 1 > self.texture.height() {
            let height = (rows + 1).next_power_of_two().min(most);
            (self.texture, self.table) = table(device, queue, &self.layout, height);
        }
        let mut texels = rects.clone();
        texels.resize((rows * WIDTH) as usize, [0.0; 4]);
        write_rows(queue, &self.texture, 1, &texels);
        self.rects = rects;
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn belt(device: &wgpu::Device, sprites: u64) -> wgpu::util::StagingBelt {
    wgpu::util::StagingBelt::new(device.clone(), sprites * size_of::<Quad>() as u64)
}

/// A table texture with its first row filled in.
fn table(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    height: u32,
) -> (wgpu::Texture, wgpu::BindGroup) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("quad table"),
        size: wgpu::Extent3d {
            width: WIDTH,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let colors: Vec<[f32; 4]> = (0..=255)
        .map(|i| {
            let c = crate::linear([i; 4]);
            [c[0], c[3], 0.0, 0.0]
        })
        .collect();
    write_rows(queue, &texture, 0, &colors);
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("quad table"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::TextureView(&texture.create_view(&Default::default())),
        }],
    });
    (texture, group)
}

/// Writes whole rows of texels, the first at row `y`.
fn write_rows(queue: &wgpu::Queue, texture: &wgpu::Texture, y: u32, texels: &[[f32; 4]]) {
    let rows = texels.len() as u32 / WIDTH;
    if rows == 0 {
        return;
    }
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            origin: wgpu::Origin3d { x: 0, y, z: 0 },
            ..texture.as_image_copy()
        },
        bytemuck::cast_slice(texels),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(WIDTH * 16),
            rows_per_image: Some(rows),
        },
        wgpu::Extent3d {
            width: WIDTH,
            height: rows,
            depth_or_array_layers: 1,
        },
    );
}

impl Quads {
    /// The sprites in runs that share a texture, given each look's texture.
    pub(crate) fn runs<K: PartialEq + Copy>(&self, binds: &[K]) -> Vec<(K, Range<u32>)> {
        match binds {
            [] => Vec::new(),
            // Usually everything is in the atlas, and no sprite needs a look.
            [first, rest @ ..] if rest.iter().all(|b| b == first) => {
                vec![(*first, 0..self.list.len() as u32)]
            }
            _ => crate::batches(self.list.iter().map(|q| binds[q.look as usize])),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_split_only_where_the_texture_changes() {
        let quad = |look| Quad {
            look,
            ..Quad::zeroed()
        };
        let quads = Quads {
            at: 0,
            list: [0, 1, 2, 1, 0].map(quad).to_vec(),
            looks: vec![(None, [0.0; 4]); 3],
        };
        assert_eq!(quads.runs(&['a', 'a', 'a']), [('a', 0..5)]);
        assert_eq!(
            quads.runs(&['a', 'a', 'b']),
            [('a', 0..2), ('b', 2..3), ('a', 3..5)]
        );
    }
}
