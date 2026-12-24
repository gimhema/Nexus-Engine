//! 렌더 배율 — 3D 장면을 뷰포트보다 작은 화면 밖 텍스처에 그리고, 선형 필터로 늘여 붙인다.
//!
//! 내장 그래픽에서 프레임을 지키는 가장 확실한 손잡이다: 픽셀 셰이더 비용이 배율의 제곱으로 준다.
//! UI(egui)도 이 뒤에 원래 해상도로 합성되므로 글자는 늘 또렷하다.
//!
//! 배율이 1 이면 이 경로를 타지 않는다(바로 스왑체인에 그린다) — 비용 0.
//! 잉크 외곽선([`nexus_render::Ink`])이 켜진 프레임은 배율 1 이어도 이 경로를 탄다 — 붙이는 패스가 선을 긋는다(ink.wgsl).
//! 화면 좌표(`Space::Screen`) 쿼드(HUD)는 장면에서 빼 두었다가 붙인 뒤에 원래 해상도로 그린다 — 배율·잉크·번짐을 받지 않는다.

/// 화면 밖 대상 하나 — 색 + 깊이 + 확대용 묶음.
#[derive(Debug)]
struct Target {
    size: (u32, u32),
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    bind: wgpu::BindGroup,
    ink_bind: wgpu::BindGroup,
    /// 번짐 — 4분의 1 해상도 두 장 (고르기 → A, 가로 A → B, 세로 B → A).
    bloom_size: (u32, u32),
    bloom_a: wgpu::TextureView,
    bloom_b: wgpu::TextureView,
    bloom_binds: [wgpu::BindGroup; 3],
}

/// 잉크 패스 유니폼 — ink.wgsl 의 `Ink` 와 같은 모양.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct InkUniform {
    pub color: [f32; 4],
    pub params: [f32; 4],
    pub proj: [f32; 4],
    pub fade: [f32; 4],
    pub spans: [f32; 4],
    pub spans2: [f32; 4],
    pub eye: [f32; 4],
    pub right: [f32; 4],
    pub up: [f32; 4],
}

/// 축소 그리기 + 확대 붙이기.
#[derive(Debug)]
pub(crate) struct Downscale {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    format: wgpu::TextureFormat,
    target: Option<Target>,
    ink_pipeline: wgpu::RenderPipeline,
    ink_layout: wgpu::BindGroupLayout,
    ink_buffer: wgpu::Buffer,
    bloom_bright: wgpu::RenderPipeline,
    bloom_blur: wgpu::RenderPipeline,
    bloom_layout: wgpu::BindGroupLayout,
    /// 고르기·가로·세로 패스마다 유니폼 하나 (텍셀 크기·방향).
    bloom_buffers: [wgpu::Buffer; 3],
}

impl Downscale {
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("nexus-upscale"),
            source: wgpu::ShaderSource::Wgsl(include_str!("upscale.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("nexus-upscale-layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("nexus-upscale-pipeline-layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("nexus-upscale"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let ink_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("nexus-ink"),
            source: wgpu::ShaderSource::Wgsl(include_str!("ink.wgsl").into()),
        });
        let fragment_entry = |binding: u32, ty: wgpu::BindingType| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let ink_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("nexus-ink-layout"),
            entries: &[
                fragment_entry(
                    0,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                fragment_entry(
                    1,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
                fragment_entry(
                    2,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                fragment_entry(
                    3,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                fragment_entry(
                    4,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
            ],
        });
        let bloom_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("nexus-bloom"),
            source: wgpu::ShaderSource::Wgsl(include_str!("bloom.wgsl").into()),
        });
        let bloom_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("nexus-bloom-layout"),
            entries: &[
                fragment_entry(
                    0,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                fragment_entry(
                    1,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
                fragment_entry(
                    2,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
            ],
        });
        let bloom_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("nexus-bloom-pipeline-layout"),
                bind_group_layouts: &[Some(&bloom_layout)],
                immediate_size: 0,
            });
        let bloom_pipeline = |entry: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("nexus-bloom"),
                layout: Some(&bloom_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &bloom_module,
                    entry_point: Some("vs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &bloom_module,
                    entry_point: Some(entry),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let bloom_bright = bloom_pipeline("fs_bright");
        let bloom_blur = bloom_pipeline("fs_blur");
        let bloom_buffers = std::array::from_fn(|_| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("nexus-bloom-uniform"),
                size: 16,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });
        let ink_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("nexus-ink-pipeline-layout"),
            bind_group_layouts: &[Some(&ink_layout)],
            immediate_size: 0,
        });
        let ink_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("nexus-ink"),
            layout: Some(&ink_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &ink_module,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &ink_module,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let ink_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("nexus-ink-uniform"),
            size: core::mem::size_of::<InkUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("nexus-upscale-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..wgpu::SamplerDescriptor::default()
        });
        Self {
            pipeline,
            layout,
            sampler,
            format,
            target: None,
            ink_pipeline,
            ink_layout,
            ink_buffer,
            bloom_bright,
            bloom_blur,
            bloom_layout,
            bloom_buffers,
        }
    }

    /// `width × height` 대상을 준비한다 — 크기가 같으면 그대로 쓴다.
    pub(crate) fn ensure(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        let size = (width.max(1), height.max(1));
        if self.target.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let extent = wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        };
        let color = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("nexus-scaled-color"),
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());
        let depth = crate::create_depth_view(device, size.0, size.1);
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("nexus-upscale-bind"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&color),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        // 번짐 대상 — 4분의 1
        let bloom_size = ((size.0 / 4).max(1), (size.1 / 4).max(1));
        let quarter = |label: &str| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: bloom_size.0,
                        height: bloom_size.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: self.format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let bloom_a = quarter("nexus-bloom-a");
        let bloom_b = quarter("nexus-bloom-b");
        let bloom_bind = |src: &wgpu::TextureView, buffer: &wgpu::Buffer| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("nexus-bloom-bind"),
                layout: &self.bloom_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(src),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: buffer.as_entire_binding(),
                    },
                ],
            })
        };
        let bloom_binds = [
            bloom_bind(&color, &self.bloom_buffers[0]),
            bloom_bind(&bloom_a, &self.bloom_buffers[1]),
            bloom_bind(&bloom_b, &self.bloom_buffers[2]),
        ];
        let ink_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("nexus-ink-bind"),
            layout: &self.ink_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&color),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&depth),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: self.ink_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&bloom_a),
                },
            ],
        });
        self.target = Some(Target {
            size,
            color,
            depth,
            bind,
            ink_bind,
            bloom_size,
            bloom_a,
            bloom_b,
            bloom_binds,
        });
    }

    /// 준비된 대상의 (색, 깊이) — [`ensure`](Self::ensure) 뒤에만.
    pub(crate) fn views(&self) -> Option<(&wgpu::TextureView, &wgpu::TextureView)> {
        self.target.as_ref().map(|t| (&t.color, &t.depth))
    }

    /// 번짐 — 장면 색에서 빛나는 픽셀을 골라 4분의 1 로 줄이고 가로·세로로 흐린다 (결과는 A).
    pub(crate) fn bloom(&self, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder) {
        let Some(t) = &self.target else {
            return;
        };
        let src = [1.0 / t.size.0 as f32, 1.0 / t.size.1 as f32];
        let q = [1.0 / t.bloom_size.0 as f32, 1.0 / t.bloom_size.1 as f32];
        let infos: [[f32; 4]; 3] = [
            [src[0], src[1], 0.0, 0.0],
            [q[0], q[1], 1.0, 0.0],
            [q[0], q[1], 0.0, 1.0],
        ];
        for (buffer, info) in self.bloom_buffers.iter().zip(infos) {
            queue.write_buffer(buffer, 0, bytemuck::cast_slice(&info));
        }
        let steps = [
            (&self.bloom_bright, &t.bloom_binds[0], &t.bloom_a),
            (&self.bloom_blur, &t.bloom_binds[1], &t.bloom_b),
            (&self.bloom_blur, &t.bloom_binds[2], &t.bloom_a),
        ];
        for (pipeline, bind, out) in steps {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("nexus-bloom-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: out,
                    resolve_target: None,
                    depth_slice: None,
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
            pass.set_bind_group(0, bind, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    /// 준비된 대상의 크기 (픽셀).
    pub(crate) fn size(&self) -> Option<(u32, u32)> {
        self.target.as_ref().map(|t| t.size)
    }

    /// 대상을 지금 패스의 뷰포트에 늘여 붙인다. `ink` 가 있으면 붙이면서 잉크 선을 긋는다.
    pub(crate) fn draw(
        &self,
        queue: &wgpu::Queue,
        pass: &mut wgpu::RenderPass<'_>,
        ink: Option<&InkUniform>,
    ) {
        let Some(t) = &self.target else {
            return;
        };
        if let Some(u) = ink {
            queue.write_buffer(&self.ink_buffer, 0, bytemuck::bytes_of(u));
            pass.set_pipeline(&self.ink_pipeline);
            pass.set_bind_group(0, &t.ink_bind, &[]);
        } else {
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &t.bind, &[]);
        }
        pass.draw(0..3, 0..1);
    }
}

/// 뷰포트 한 변을 배율로 줄인 크기 (최소 1).
pub(crate) fn scaled(len: u32, scale: f32) -> u32 {
    ((len as f32 * scale).round() as u32).clamp(1, len.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upscale_shader_parses_and_validates() {
        use wgpu::naga;
        let module = naga::front::wgsl::parse_str(include_str!("upscale.wgsl")).expect("WGSL 문법");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .expect("WGSL 검증");
    }

    #[test]
    fn ink_shader_parses_and_validates() {
        use wgpu::naga;
        let module = naga::front::wgsl::parse_str(include_str!("ink.wgsl")).expect("WGSL 문법");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .expect("WGSL 검증");
    }

    #[test]
    fn bloom_shader_parses_and_validates() {
        use wgpu::naga;
        let module = naga::front::wgsl::parse_str(include_str!("bloom.wgsl")).expect("WGSL 문법");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .expect("WGSL 검증");
    }

    #[test]
    fn ink_uniform_matches_the_shader_size() {
        assert_eq!(core::mem::size_of::<InkUniform>(), 144);
    }

    #[test]
    fn scaled_sizes_never_vanish_or_grow() {
        assert_eq!(scaled(1920, 0.5), 960);
        assert_eq!(scaled(3, 0.1), 1);
        assert_eq!(scaled(100, 1.5), 100);
        assert_eq!(scaled(0, 0.5), 1);
    }
}
