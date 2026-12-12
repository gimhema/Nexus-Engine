//! 3D 렌더러 — egui-wgpu 콜백으로 모델을 그린다.
//!
//! `prepare` 에서 화면 밖 텍스처(4x MSAA + 깊이)에 그리고, `paint` 에서 egui 렌더 패스에
//! 그 결과를 사각형으로 옮긴다. egui 패스에는 깊이 버퍼가 없어서 이렇게 나눈다.
//!
//! 그리기마다 동적 오프셋 유니폼(모델 행렬·관절 시작 번호·스킨 여부)을 두고, 관절 행렬은
//! 스토리지 버퍼 하나에 모든 스킨 것을 이어 붙인다 — 스킨 메시는 정점 셰이더에서 4관절 가중합.

use std::sync::Arc;

use eframe::egui;
use eframe::egui_wgpu::{self, CallbackResources, CallbackTrait, ScreenDescriptor, wgpu};
use glam::{Mat4, Vec3};
use wgpu::util::DeviceExt;

use crate::model3d::{Model, Vertex};

const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;

const SHADER: &str = r"
struct U { view_proj: mat4x4<f32>, light: vec4<f32> };
struct D { model: mat4x4<f32>, joint_base: u32, skinned: u32, p0: u32, p1: u32 };
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var<uniform> d: D;
@group(0) @binding(2) var<storage, read> joint_mats: array<mat4x4<f32>>;
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

struct VIn { @location(0) pos: vec3<f32>, @location(1) normal: vec3<f32>,
             @location(2) uv: vec2<f32>, @location(3) color: vec4<f32>,
             @location(4) joints: vec4<u32>, @location(5) weights: vec4<f32> };
struct VOut { @builtin(position) clip: vec4<f32>, @location(0) normal: vec3<f32>,
              @location(1) uv: vec2<f32>, @location(2) color: vec4<f32> };

@vertex fn vs(v: VIn) -> VOut {
    var m = d.model;
    if (d.skinned == 1u) {
        let b = d.joint_base;
        m = joint_mats[b + v.joints.x] * v.weights.x + joint_mats[b + v.joints.y] * v.weights.y
          + joint_mats[b + v.joints.z] * v.weights.z + joint_mats[b + v.joints.w] * v.weights.w;
    }
    var o: VOut;
    o.clip = u.view_proj * m * vec4<f32>(v.pos, 1.0);
    o.normal = (m * vec4<f32>(v.normal, 0.0)).xyz;
    o.uv = v.uv; o.color = v.color;
    return o;
}

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

@fragment fn fs(i: VOut) -> @location(0) vec4<f32> {
    let base = i.color * textureSample(tex, samp, i.uv);
    var lit = base.rgb;
    if (length(i.normal) > 0.01) {
        let n = normalize(i.normal);
        let l = normalize(u.light.xyz);
        let sky = mix(0.18, 0.35, n.y * 0.5 + 0.5);
        lit = base.rgb * (sky + 0.65 * max(dot(n, l), 0.0));
    }
    return vec4<f32>(to_srgb(clamp(lit, vec3<f32>(0.0), vec3<f32>(1.0))), base.a);
}
";

const BLIT: &str = r"
@group(0) @binding(0) var tex: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
struct VOut { @builtin(position) clip: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex fn vs(@builtin(vertex_index) i: u32) -> VOut {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var o: VOut;
    o.clip = vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
    o.uv = uv;
    return o;
}
@fragment fn fs(i: VOut) -> @location(0) vec4<f32> { return textureSample(tex, samp, i.uv); }
fn lin(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}
@fragment fn fs_linear(i: VOut) -> @location(0) vec4<f32> {
    let c = textureSample(tex, samp, i.uv);
    return vec4<f32>(lin(c.rgb), c.a);
}
";

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    view_proj: [f32; 16],
    light: [f32; 4],
}

/// 그리기 하나의 유니폼 — 동적 오프셋으로 고른다.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct DrawUniform {
    model: [f32; 16],
    joint_base: u32,
    skinned: u32,
    pad: [u32; 2],
}

/// 동적 오프셋 간격 (wgpu 기본 제한 256).
const DRAW_STRIDE: u64 = 256;

struct Target {
    size: (u32, u32),
    msaa: wgpu::TextureView,
    resolve: wgpu::TextureView,
    depth: wgpu::TextureView,
    blit_bg: wgpu::BindGroup,
}

struct GpuMesh {
    vbuf: wgpu::Buffer,
    ibuf: wgpu::Buffer,
    count: u32,
    texture: Option<usize>,
    node: usize,
    skin: Option<usize>,
}

struct GpuModel {
    generation: u64,
    meshes: Vec<GpuMesh>,
    textures: Vec<wgpu::BindGroup>,
    grid: Option<(wgpu::Buffer, u32)>,
}

/// GPU 쪽 상태 — egui-wgpu 의 `callback_resources` 에 하나 둔다.
pub struct Gpu {
    mesh_pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,
    blit_pipeline: wgpu::RenderPipeline,
    bone_pipeline: wgpu::RenderPipeline,
    uniform_buf: wgpu::Buffer,
    uniform_layout: wgpu::BindGroupLayout,
    /// 그리기별 유니폼과 관절 행렬 — 모자라면 키워서 다시 만든다 (바인드 그룹도).
    draw_buf: wgpu::Buffer,
    joint_buf: wgpu::Buffer,
    uniform_bg: wgpu::BindGroup,
    tex_layout: wgpu::BindGroupLayout,
    blit_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    white: wgpu::BindGroup,
    target: Option<Target>,
    model: Option<GpuModel>,
}

/// 앱 시작 시 한 번 — 파이프라인을 만들어 등록한다.
pub fn install(rs: &egui_wgpu::RenderState) {
    let gpu = Gpu::new(&rs.device, &rs.queue, rs.target_format);
    rs.renderer.write().callback_resources.insert(gpu);
}

fn texture_layout(device: &wgpu::Device, label: &str) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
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
    })
}

impl Gpu {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, target_format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("wc3d"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let blit_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("wc3d-blit"),
            source: wgpu::ShaderSource::Wgsl(BLIT.into()),
        });
        let uniform_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("wc3d-uniform"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: wgpu::BufferSize::new(
                            std::mem::size_of::<DrawUniform>() as u64
                        ),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let tex_layout = texture_layout(device, "wc3d-tex");
        let blit_layout = texture_layout(device, "wc3d-blit");
        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("wc3d-uniform"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let draw_buf = draw_buffer(device, 8);
        let joint_buf = joint_buffer(device, 64);
        let uniform_bg =
            uniform_group(device, &uniform_layout, &uniform_buf, &draw_buf, &joint_buf);
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("wc3d"),
            bind_group_layouts: &[Some(&uniform_layout), Some(&tex_layout)],
            immediate_size: 0,
        });
        let attrs = wgpu::vertex_attr_array![
            0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Float32x4, 4 => Uint32x4, 5 => Float32x4
        ];
        let scene_pipeline = |topology, label, depth_test: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &attrs,
                    })],
                },
                primitive: wgpu::PrimitiveState {
                    topology,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(depth_test),
                    depth_compare: Some(if depth_test {
                        wgpu::CompareFunction::Less
                    } else {
                        wgpu::CompareFunction::Always
                    }),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: SAMPLES,
                    ..Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: COLOR,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let mesh_pipeline =
            scene_pipeline(wgpu::PrimitiveTopology::TriangleList, "wc3d-mesh", true);
        let line_pipeline = scene_pipeline(wgpu::PrimitiveTopology::LineList, "wc3d-line", true);
        // 뼈대선은 메시에 가려지지 않게 깊이 검사 없이 맨 위에.
        let bone_pipeline = scene_pipeline(wgpu::PrimitiveTopology::LineList, "wc3d-bone", false);

        let blit_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("wc3d-blit"),
            bind_group_layouts: &[Some(&blit_layout)],
            immediate_size: 0,
        });
        let blit_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("wc3d-blit"),
            layout: Some(&blit_pl),
            vertex: wgpu::VertexState {
                module: &blit_shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &blit_shader,
                // 화면 형식이 sRGB 면 GPU 가 다시 감마를 입히므로 선형으로 되돌려 넘긴다.
                entry_point: Some(if target_format.is_srgb() {
                    "fs_linear"
                } else {
                    "fs"
                }),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("wc3d"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let white_tex = upload_texture(device, queue, 1, 1, &[255; 4]);
        let white = tex_bind_group(device, &tex_layout, &white_tex, &sampler);
        Self {
            mesh_pipeline,
            line_pipeline,
            blit_pipeline,
            bone_pipeline,
            uniform_buf,
            uniform_layout,
            draw_buf,
            joint_buf,
            uniform_bg,
            tex_layout,
            blit_layout,
            sampler,
            white,
            target: None,
            model: None,
        }
    }

    fn ensure_target(&mut self, device: &wgpu::Device, size: (u32, u32)) {
        if self.target.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let make = |format, samples, usage| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("wc3d-target"),
                    size: wgpu::Extent3d {
                        width: size.0,
                        height: size.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let msaa = make(COLOR, SAMPLES, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let resolve = make(
            COLOR,
            1,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let depth = make(DEPTH, SAMPLES, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let blit_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("wc3d-blit"),
            layout: &self.blit_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&resolve),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        self.target = Some(Target {
            size,
            msaa,
            resolve,
            depth,
            blit_bg,
        });
    }

    fn ensure_model(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        model: &Model,
        generation: u64,
    ) {
        if self
            .model
            .as_ref()
            .is_some_and(|m| m.generation == generation)
        {
            return;
        }
        let meshes = model
            .meshes
            .iter()
            .filter(|m| !m.indices.is_empty())
            .map(|m| GpuMesh {
                vbuf: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("wc3d-v"),
                    contents: bytemuck::cast_slice(&m.vertices),
                    usage: wgpu::BufferUsages::VERTEX,
                }),
                ibuf: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("wc3d-i"),
                    contents: bytemuck::cast_slice(&m.indices),
                    usage: wgpu::BufferUsages::INDEX,
                }),
                count: m.indices.len() as u32,
                texture: m.texture,
                node: m.node,
                skin: m.skin,
            })
            .collect();
        let textures = model
            .textures
            .iter()
            .map(|t| {
                let tex = upload_texture(device, queue, t.width, t.height, &t.rgba);
                tex_bind_group(device, &self.tex_layout, &tex, &self.sampler)
            })
            .collect();
        let grid_lines = grid(model);
        let grid = (!grid_lines.is_empty()).then(|| {
            (
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("wc3d-grid"),
                    contents: bytemuck::cast_slice(&grid_lines),
                    usage: wgpu::BufferUsages::VERTEX,
                }),
                grid_lines.len() as u32,
            )
        });
        self.model = Some(GpuModel {
            generation,
            meshes,
            textures,
            grid,
        });
    }
}

fn upload_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    w: u32,
    h: u32,
    rgba: &[u8],
) -> wgpu::Texture {
    device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some("wc3d-tex"),
            size: wgpu::Extent3d {
                width: w.max(1),
                height: h.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            // glTF 기본색 텍스처는 sRGB.
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        rgba,
    )
}

fn tex_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    tex: &wgpu::Texture,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    let view = tex.create_view(&Default::default());
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("wc3d-tex"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

/// 모델 바닥 높이의 XZ 격자 — 간격은 모델 크기에 맞춘 10의 거듭제곱.
fn grid(model: &Model) -> Vec<Vertex> {
    let r = model.radius();
    // 반경의 3배 범위를 20칸 안팎으로 — 간격은 1·2·5 × 10^n.
    let raw = r * 6.0 / 20.0;
    let mag = 10f32.powf(raw.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|k| k * mag)
        .find(|&s| s >= raw)
        .unwrap_or(raw);
    let half = (r * 3.0 / step).ceil() as i32;
    let c = model.center();
    let (cx, cz) = ((c.x / step).round() * step, (c.z / step).round() * step);
    let y = model.min.y;
    let mut out = Vec::new();
    let ext = half as f32 * step;
    for i in -half..=half {
        let t = i as f32 * step;
        let color = if i == 0 {
            [0.09, 0.09, 0.11, 1.0]
        } else {
            [0.035, 0.035, 0.045, 1.0]
        };
        let v = |x: f32, z: f32| Vertex {
            pos: [x, y, z],
            normal: [0.0; 3],
            uv: [0.0; 2],
            color,
            ..Default::default()
        };
        out.extend([
            v(cx + t, cz - ext),
            v(cx + t, cz + ext),
            v(cx - ext, cz + t),
            v(cx + ext, cz + t),
        ]);
    }
    out
}

/// 한 프레임 그리기 요청.
pub struct Paint {
    pub model: Arc<Model>,
    pub generation: u64,
    pub view_proj: Mat4,
    pub light: Vec3,
    pub rect: egui::Rect,
    pub background: [f32; 4],
    pub grid: bool,
    /// 이번 프레임 자세 — 노드 전역 행렬과 스킨별 관절 행렬.
    pub pose: crate::model3d::Pose,
    /// 뼈대선 (전역 좌표, 선분 쌍). 비어 있으면 그리지 않는다.
    pub bones: Vec<Vertex>,
}

fn draw_buffer(device: &wgpu::Device, draws: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("wc3d-draw"),
        size: draws.max(1) * DRAW_STRIDE,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn joint_buffer(device: &wgpu::Device, mats: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("wc3d-joints"),
        size: mats.max(1) * 64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn uniform_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniform: &wgpu::Buffer,
    draw: &wgpu::Buffer,
    joints: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("wc3d-uniform"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: draw,
                    offset: 0,
                    size: wgpu::BufferSize::new(std::mem::size_of::<DrawUniform>() as u64),
                }),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: joints.as_entire_binding(),
            },
        ],
    })
}

impl CallbackTrait for Paint {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen: &ScreenDescriptor,
        encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(gpu) = resources.get_mut::<Gpu>() else {
            return Vec::new();
        };
        let ppp = screen.pixels_per_point;
        let size = (
            ((self.rect.width() * ppp).round() as u32).clamp(1, 8192),
            ((self.rect.height() * ppp).round() as u32).clamp(1, 8192),
        );
        gpu.ensure_target(device, size);
        gpu.ensure_model(device, queue, &self.model, self.generation);
        let u = Uniforms {
            view_proj: self.view_proj.to_cols_array(),
            light: self.light.extend(0.0).to_array(),
        };
        queue.write_buffer(&gpu.uniform_buf, 0, bytemuck::bytes_of(&u));

        // 관절 행렬을 이어 붙이고, 스킨마다 시작 번호를 기억한다.
        let mut joint_mats: Vec<[f32; 16]> = Vec::new();
        let mut skin_base = Vec::new();
        for js in &self.pose.joints {
            skin_base.push(joint_mats.len() as u32);
            joint_mats.extend(js.iter().map(Mat4::to_cols_array));
        }
        // 그리기 목록: 0 = 단위 행렬(격자·뼈대), 이후 메시 순서대로.
        let mesh_count = gpu.model.as_ref().map_or(0, |m| m.meshes.len());
        let mut draws = vec![DrawUniform {
            model: Mat4::IDENTITY.to_cols_array(),
            joint_base: 0,
            skinned: 0,
            pad: [0; 2],
        }];
        if let Some(model) = &gpu.model {
            for m in &model.meshes {
                let skinned = m.skin.and_then(|s| skin_base.get(s).copied());
                draws.push(DrawUniform {
                    model: self
                        .pose
                        .global
                        .get(m.node)
                        .copied()
                        .unwrap_or(Mat4::IDENTITY)
                        .to_cols_array(),
                    joint_base: skinned.unwrap_or(0),
                    skinned: u32::from(skinned.is_some()),
                    pad: [0; 2],
                });
            }
        }
        let need_draw = (mesh_count as u64 + 1) * DRAW_STRIDE;
        let need_joint = (joint_mats.len().max(1) * 64) as u64;
        if gpu.draw_buf.size() < need_draw || gpu.joint_buf.size() < need_joint {
            if gpu.draw_buf.size() < need_draw {
                gpu.draw_buf = draw_buffer(device, (mesh_count as u64 + 1).next_power_of_two());
            }
            if gpu.joint_buf.size() < need_joint {
                gpu.joint_buf = joint_buffer(device, (joint_mats.len() as u64).next_power_of_two());
            }
            gpu.uniform_bg = uniform_group(
                device,
                &gpu.uniform_layout,
                &gpu.uniform_buf,
                &gpu.draw_buf,
                &gpu.joint_buf,
            );
        }
        let mut bytes = vec![0u8; draws.len() * DRAW_STRIDE as usize];
        for (k, d) in draws.iter().enumerate() {
            let off = k * DRAW_STRIDE as usize;
            bytes[off..off + std::mem::size_of::<DrawUniform>()]
                .copy_from_slice(bytemuck::bytes_of(d));
        }
        queue.write_buffer(&gpu.draw_buf, 0, &bytes);
        if !joint_mats.is_empty() {
            queue.write_buffer(&gpu.joint_buf, 0, bytemuck::cast_slice(&joint_mats));
        }
        let bone_buf = (!self.bones.is_empty()).then(|| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("wc3d-bones"),
                contents: bytemuck::cast_slice(&self.bones),
                usage: wgpu::BufferUsages::VERTEX,
            })
        });

        let (Some(target), Some(model)) = (&gpu.target, &gpu.model) else {
            return Vec::new();
        };
        let [r, g, b, a] = self.background.map(f64::from);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("wc3d"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target.msaa,
                depth_slice: None,
                resolve_target: Some(&target.resolve),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a }),
                    store: wgpu::StoreOp::Discard,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &target.depth,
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
        pass.set_bind_group(0, &gpu.uniform_bg, &[0]);
        if self.grid
            && let Some((buf, n)) = &model.grid
        {
            pass.set_pipeline(&gpu.line_pipeline);
            pass.set_bind_group(1, &gpu.white, &[]);
            pass.set_vertex_buffer(0, buf.slice(..));
            pass.draw(0..*n, 0..1);
        }
        pass.set_pipeline(&gpu.mesh_pipeline);
        for (k, m) in model.meshes.iter().enumerate() {
            pass.set_bind_group(0, &gpu.uniform_bg, &[(k as u32 + 1) * DRAW_STRIDE as u32]);
            let bg = m
                .texture
                .and_then(|t| model.textures.get(t))
                .unwrap_or(&gpu.white);
            pass.set_bind_group(1, bg, &[]);
            pass.set_vertex_buffer(0, m.vbuf.slice(..));
            pass.set_index_buffer(m.ibuf.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..m.count, 0, 0..1);
        }
        if let Some(buf) = &bone_buf {
            pass.set_pipeline(&gpu.bone_pipeline);
            pass.set_bind_group(0, &gpu.uniform_bg, &[0]);
            pass.set_bind_group(1, &gpu.white, &[]);
            pass.set_vertex_buffer(0, buf.slice(..));
            pass.draw(0..self.bones.len() as u32, 0..1);
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &CallbackResources,
    ) {
        let Some(gpu) = resources.get::<Gpu>() else {
            return;
        };
        let Some(target) = &gpu.target else {
            return;
        };
        pass.set_pipeline(&gpu.blit_pipeline);
        pass.set_bind_group(0, &target.blit_bg, &[]);
        pass.draw(0..3, 0..1);
    }
}
