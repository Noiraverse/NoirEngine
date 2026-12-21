//! The 3D pass: instanced meshes with depth testing, a perspective camera,
//! a sun with cascaded shadow maps, and point and spot lights.

use std::collections::HashMap;
use std::path::PathBuf;

use bytemuck::{Pod, Zeroable};

/// Which mesh an instance draws.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum MeshSource {
    /// A built-in shape: `cube`, `sphere` or `plane`, each 1 unit across.
    Shape(String),
    /// A mesh file, by path.
    File(PathBuf),
}

/// One drawn mesh: where it is, its rotation and scale, and its color.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeshInstance {
    /// Index into [`Frame3d::meshes`].
    pub mesh: usize,
    /// Position, then uniform scale.
    pub at: [f32; 4],
    /// Yaw, pitch and roll in radians, applied in that order.
    pub rot: [f32; 3],
    /// Linear RGBA.
    pub color: [f32; 4],
}

/// What the 3D pass draws, under the frame's sprites.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame3d {
    /// Projection times view, column-major.
    pub view_proj: [[f32; 4]; 4],
    /// Direction toward the light (normalized) and the ambient share.
    pub light: [f32; 4],
    /// Point and spot lights; past [`MAX_LIGHTS`] they are ignored.
    pub lights: Vec<GpuLight>,
    pub meshes: Vec<MeshSource>,
    pub instances: Vec<MeshInstance>,
    /// The sun's shadow cascades, or `None` with shadows off.
    pub shadows: Option<Shadows>,
}

/// How many cascades the sun's shadow map has.
pub const CASCADES: usize = 3;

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

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct Vertex {
    pub(crate) pos: [f32; 3],
    pub(crate) normal: [f32; 3],
    /// Linear RGB, multiplied by the instance color: a glTF material's base color.
    pub(crate) color: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Instance {
    at: [f32; 4],
    rot: [f32; 3],
    color: [f32; 4],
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
}

struct GpuMesh {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
}

pub(crate) const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

pub(crate) struct MeshPass {
    pipeline: wgpu::RenderPipeline,
    shadow_pipeline: wgpu::RenderPipeline,
    /// One layer view, uniform buffer and bind group per cascade.
    cascades: Vec<(wgpu::TextureView, wgpu::Buffer, wgpu::BindGroup)>,
    globals: wgpu::Buffer,
    group: wgpu::BindGroup,
    instances: wgpu::Buffer,
    capacity: u64,
    meshes: HashMap<MeshSource, Option<GpuMesh>>,
    depth: Option<(wgpu::TextureView, [u32; 2])>,
}

impl MeshPass {
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mesh.wgsl"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(include_str!("transform.wgsl"), include_str!("mesh.wgsl")).into(),
            ),
        });
        let vertex_buffers = [
            Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<Vertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 7 => Float32x3],
            }),
            Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<Instance>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![2 => Float32x4, 3 => Float32x3, 4 => Float32x4],
            }),
        ];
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
        let shadow_map = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shadow map"),
            size: wgpu::Extent3d {
                width: SHADOW_SIZE,
                height: SHADOW_SIZE,
                depth_or_array_layers: CASCADES as u32,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let shadow_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow cascade"),
            entries: &[uniform(0)],
        });
        let cascades = (0..CASCADES as u32)
            .map(|layer| {
                let view = shadow_map.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::D2),
                    base_array_layer: layer,
                    array_layer_count: Some(1),
                    ..Default::default()
                });
                let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("shadow cascade"),
                    size: 64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("shadow cascade"),
                    layout: &shadow_layout,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: buffer.as_entire_binding(),
                    }],
                });
                (view, buffer, group)
            })
            .collect();
        let shadow_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shadow.wgsl"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(include_str!("transform.wgsl"), include_str!("shadow.wgsl")).into(),
            ),
        });
        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shadow"),
            layout: Some(
                &device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("shadow"),
                    bind_group_layouts: &[Some(&shadow_layout)],
                    immediate_size: 0,
                }),
            ),
            vertex: wgpu::VertexState {
                module: &shadow_shader,
                entry_point: Some("vs_shadow"),
                compilation_options: Default::default(),
                buffers: &vertex_buffers,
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
            fragment: None,
            multiview_mask: None,
            cache: None,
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
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mesh"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mesh"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &vertex_buffers,
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: Some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mesh globals"),
            size: size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mesh globals"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: globals.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&shadow_map.create_view(
                        &wgpu::TextureViewDescriptor {
                            dimension: Some(wgpu::TextureViewDimension::D2Array),
                            ..Default::default()
                        },
                    )),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&device.create_sampler(
                        &wgpu::SamplerDescriptor {
                            label: Some("shadow"),
                            mag_filter: wgpu::FilterMode::Linear,
                            min_filter: wgpu::FilterMode::Linear,
                            compare: Some(wgpu::CompareFunction::LessEqual),
                            ..Default::default()
                        },
                    )),
                },
            ],
        });
        MeshPass {
            pipeline,
            shadow_pipeline,
            cascades,
            globals,
            group,
            instances: instance_buffer(device, 256),
            capacity: 256,
            meshes: HashMap::new(),
            depth: None,
        }
    }

    /// Records a pass that clears color and depth and draws `frame`.
    pub(crate) fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        clear: [f32; 4],
        frame: &Frame3d,
    ) {
        let size = target.texture().size();
        let size = [size.width, size.height];
        if self.depth.as_ref().is_none_or(|(_, s)| *s != size) {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("depth"),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            self.depth = Some((texture.create_view(&Default::default()), size));
        }
        for source in &frame.meshes {
            if !self.meshes.contains_key(source) {
                let mesh = load(source)
                    .inspect_err(|e| eprintln!("cannot draw mesh {source:?}: {e}. Skipping it."))
                    .ok()
                    .map(|(v, i)| upload(device, &v, &i));
                self.meshes.insert(source.clone(), mesh);
            }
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
                    eye: s.map_or([0.0; 4], |s| [s.eye[0], s.eye[1], s.eye[2], 1.0]),
                };
                for (slot, l) in g.lights.iter_mut().zip(&frame.lights) {
                    *slot = *l;
                }
                g
            }),
        );
        // Group instances by mesh so each mesh is one draw call.
        let mut order: Vec<&MeshInstance> = frame.instances.iter().collect();
        order.sort_by_key(|i| i.mesh);
        let data: Vec<Instance> = order
            .iter()
            .map(|i| Instance {
                at: i.at,
                rot: i.rot,
                color: i.color,
            })
            .collect();
        if data.len() as u64 > self.capacity {
            self.capacity = (data.len() as u64).next_power_of_two();
            self.instances = instance_buffer(device, self.capacity);
        }
        if !data.is_empty() {
            queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(&data));
        }

        if let Some(s) = &frame.shadows {
            for ((view, buffer, group), m) in self.cascades.iter().zip(&s.view_proj) {
                queue.write_buffer(buffer, 0, bytemuck::cast_slice(m));
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("shadow cascade"),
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
                pass.set_pipeline(&self.shadow_pipeline);
                pass.set_bind_group(0, group, &[]);
                self.draw_instances(&mut pass, frame, &order);
            }
        }

        let [r, g, b, a] = clear.map(f64::from);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("meshes"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a }),
                    store: wgpu::StoreOp::Store,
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
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        self.draw_instances(&mut pass, frame, &order);
    }

    /// One draw call per mesh, over the instance buffer sorted by mesh.
    fn draw_instances(
        &self,
        pass: &mut wgpu::RenderPass,
        frame: &Frame3d,
        order: &[&MeshInstance],
    ) {
        pass.set_vertex_buffer(1, self.instances.slice(..));
        let mut start = 0;
        while start < order.len() {
            let mesh = order[start].mesh;
            let end = start + order[start..].iter().take_while(|i| i.mesh == mesh).count();
            if let Some(Some(m)) = frame.meshes.get(mesh).and_then(|s| self.meshes.get(s)) {
                pass.set_vertex_buffer(0, m.vertices.slice(..));
                pass.set_index_buffer(m.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..m.count, 0, start as u32..end as u32);
            }
            start = end;
        }
    }
}

fn instance_buffer(device: &wgpu::Device, capacity: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("mesh instances"),
        size: capacity * size_of::<Instance>() as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn upload(device: &wgpu::Device, vertices: &[Vertex], indices: &[u32]) -> GpuMesh {
    use wgpu::util::DeviceExt;
    GpuMesh {
        vertices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mesh vertices"),
            contents: bytemuck::cast_slice(vertices),
            usage: wgpu::BufferUsages::VERTEX,
        }),
        indices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mesh indices"),
            contents: bytemuck::cast_slice(indices),
            usage: wgpu::BufferUsages::INDEX,
        }),
        count: indices.len() as u32,
    }
}

fn load(source: &MeshSource) -> Result<(Vec<Vertex>, Vec<u32>), String> {
    match source {
        MeshSource::Shape(s) => {
            shape(s).ok_or_else(|| format!("no built-in shape `{s}`; use cube, sphere or plane"))
        }
        MeshSource::File(p) => crate::gltf_mesh::load(p),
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
                        color: [1.0; 3],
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
                    color: [1.0; 3],
                });
            }
            i.extend([0, 1, 2, 0, 2, 3]);
        }
        "sphere" => {
            let (rings, segs) = (12u32, 24u32);
            for r in 0..=rings {
                let phi = std::f32::consts::PI * r as f32 / rings as f32;
                for s in 0..=segs {
                    let theta = std::f32::consts::TAU * s as f32 / segs as f32;
                    let n = [phi.sin() * theta.cos(), phi.cos(), -phi.sin() * theta.sin()];
                    v.push(Vertex {
                        pos: n.map(|c| c * 0.5),
                        normal: n,
                        color: [1.0; 3],
                    });
                }
            }
            for r in 0..rings {
                for s in 0..segs {
                    let a = r * (segs + 1) + s;
                    let b = a + segs + 1;
                    i.extend([a, b, a + 1, a + 1, b, b + 1]);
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
        for name in ["cube", "sphere", "plane"] {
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
                // Sphere poles make zero-area triangles; skip those.
                let area = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                assert!(area < 1e-6 || dot > 0.0, "{name} has an inward triangle");
            }
        }
    }
}
