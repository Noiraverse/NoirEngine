//! Post effects for 3D scenes that ask for them: the scene renders into a
//! 4x multisampled HDR target, gets bloom, and is tone mapped to the screen.

/// The HDR format scenes with post effects render into.
pub(crate) const HDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
pub(crate) const SAMPLES: u32 = 4;

/// Post-effect settings for a frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Post {
    /// Multiplies the image before tone mapping.
    pub exposure: f32,
    /// How much of the blurred bright parts is added back; 0 is no bloom.
    pub bloom: f32,
    /// Brightness (linear, 1 is white) above which pixels bloom.
    pub threshold: f32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Params {
    exposure: f32,
    bloom: f32,
    threshold: f32,
    pad: f32,
}

/// Textures and bind groups for one output size.
pub(crate) struct Targets {
    size: [u32; 2],
    pub(crate) msaa: wgpu::TextureView,
    pub(crate) hdr: wgpu::TextureView,
    a: wgpu::TextureView,
    b: wgpu::TextureView,
    /// bright (hdr to a), blur x (a to b), blur y (b to a), tonemap (hdr and a).
    groups: [wgpu::BindGroup; 4],
}

pub(crate) struct PostPass {
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    params: wgpu::Buffer,
    bright: wgpu::RenderPipeline,
    blur_x: wgpu::RenderPipeline,
    blur_y: wgpu::RenderPipeline,
    tonemap: wgpu::RenderPipeline,
    targets: Option<Targets>,
}

impl PostPass {
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("post.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("post.wgsl").into()),
        });
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture(1),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                texture(3),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("post"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |entry: &str, format: wgpu::TextureFormat| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        PostPass {
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("post"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            params: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("post params"),
                size: size_of::<Params>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            bright: pipeline("fs_bright", HDR),
            blur_x: pipeline("fs_blur_x", HDR),
            blur_y: pipeline("fs_blur_y", HDR),
            tonemap: pipeline("fs_tonemap", format),
            layout,
            targets: None,
        }
    }

    /// The targets for an output of `size`, made again when it changes.
    pub(crate) fn targets(&mut self, device: &wgpu::Device, size: [u32; 2]) -> &Targets {
        if self.targets.as_ref().is_none_or(|t| t.size != size) {
            let make = |size: [u32; 2], samples, usage| {
                device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some("post"),
                        size: wgpu::Extent3d {
                            width: size[0],
                            height: size[1],
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: samples,
                        dimension: wgpu::TextureDimension::D2,
                        format: HDR,
                        usage,
                        view_formats: &[],
                        texture_binding_view_dimension: None,
                    })
                    .create_view(&Default::default())
            };
            let sampled =
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
            let quarter = size.map(|v| (v / 4).max(1));
            let msaa = make(size, SAMPLES, wgpu::TextureUsages::RENDER_ATTACHMENT);
            let hdr = make(size, 1, sampled);
            let (a, b) = (make(quarter, 1, sampled), make(quarter, 1, sampled));
            let group = |src: &wgpu::TextureView, glow: &wgpu::TextureView| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("post"),
                    layout: &self.layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: self.params.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(src),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Sampler(&self.sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(glow),
                        },
                    ],
                })
            };
            // `glow` is unused before tone mapping; hdr fills it, since a pass may not read what it writes.
            let groups = [
                group(&hdr, &hdr),
                group(&a, &hdr),
                group(&b, &hdr),
                group(&hdr, &a),
            ];
            self.targets = Some(Targets {
                size,
                msaa,
                hdr,
                a,
                b,
                groups,
            });
        }
        self.targets.as_ref().expect("made above")
    }

    /// Blooms and tone maps the resolved HDR image into `target`.
    pub(crate) fn finish(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        post: &Post,
    ) {
        let Some(t) = &self.targets else {
            return;
        };
        queue.write_buffer(
            &self.params,
            0,
            bytemuck::bytes_of(&Params {
                exposure: post.exposure,
                bloom: post.bloom,
                threshold: post.threshold,
                pad: 0.0,
            }),
        );
        let steps: [(&wgpu::RenderPipeline, &wgpu::BindGroup, &wgpu::TextureView); 6] = [
            (&self.bright, &t.groups[0], &t.a),
            (&self.blur_x, &t.groups[1], &t.b),
            (&self.blur_y, &t.groups[2], &t.a),
            (&self.blur_x, &t.groups[1], &t.b),
            (&self.blur_y, &t.groups[2], &t.a),
            (&self.tonemap, &t.groups[3], target),
        ];
        for (pipeline, group, view) in steps {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("post"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}
