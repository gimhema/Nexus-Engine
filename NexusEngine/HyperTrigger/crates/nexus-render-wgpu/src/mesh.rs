//! 3D 메쉬 — [`RenderCommand::DrawMesh`](nexus_render::RenderCommand::DrawMesh).
//!
//! 메쉬는 정점·인덱스 버퍼 한 벌과 조각(재질) 목록이다. 그릴 때는 **조각마다 인스턴스 하나**를 만들고
//! (모델 행렬 + 재질 값) 조각마다 드로우 콜 하나를 낸다 — 캐릭터 하나가 수십 콜이지만, 지금 장면의
//! 캐릭터 수에서는 문제가 되지 않는다. **조각이 하나뿐인 메쉬**(이펙트 조각)는 이어서 내면 한 콜로 묶인다.
//!
//! 한 메쉬의 순서: 불투명 조각(앞면만 / 양면) → 외곽선(뒤집은 껍질) → 반투명 조각(`order` 순, 깊이 안 씀).
//!
//! 깊이는 쿼드와 같은 **층 구간**으로 눌러 넣는다 — 같은 층의 스프라이트와 실제 깊이로 섞인다.

use bytemuck::{Pod, Zeroable};
use nexus_core::Mat4;
use nexus_render::{MeshAlpha, MeshDesc, MeshPart, RenderError};
use wgpu::util::DeviceExt;

/// GPU 정점 — `MeshVertex` 와 같은 값, 셰이더 `Vertex` 와 같은 레이아웃.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct GpuVertex {
    pos: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
    joint: [u32; 4],
    weight: [f32; 4],
    color: [f32; 4],
    light: [f32; 4],
}

const _: () = {
    assert!(core::mem::size_of::<GpuVertex>() == 96);
};

/// 조각 하나의 인스턴스 값 — 셰이더 `Instance`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct MeshInstance {
    model: [[f32; 4]; 4],
    base: [f32; 4],
    shade: [f32; 4],
    outline: [f32; 4],
    params: [f32; 4],
    /// x = 관절 묶음 안 시작, y = 1 이면 스킨.
    skin: [f32; 4],
}

const _: () = {
    assert!(core::mem::size_of::<MeshInstance>() == 144);
};

/// 올라간 메쉬.
#[derive(Debug)]
pub(crate) struct GpuMesh {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    parts: Vec<MeshPart>,
}

impl GpuMesh {
    pub(crate) fn parts(&self) -> &[MeshPart] {
        &self.parts
    }

    /// 드로우 콜 하나로 끝나는가 — 같은 메쉬가 이어지면 묶어 그릴 수 있다.
    pub(crate) fn is_single(&self) -> bool {
        is_single(&self.parts)
    }
}

fn is_single(parts: &[MeshPart]) -> bool {
    parts.len() == 1 && plan(parts).len() == 1
}

/// 이번 프레임에 그릴 메쉬 하나 — 인스턴스는 `end_frame` 에서 조각마다 편다.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MeshDraw {
    pub(crate) mesh: u32,
    pub(crate) transform: Mat4,
    /// 선형 tint.
    pub(crate) tint: [f32; 4],
    /// 층의 깊이 구간.
    pub(crate) span: [f32; 2],
    pub(crate) lit: f32,
    /// 선형 물감 색 — 물들이는 조각에만.
    pub(crate) dye: [f32; 4],
    /// 관절 묶음 안 시작 (스킨 메쉬).
    pub(crate) joints: Option<u32>,
    /// 화면 좌표(UI) 메쉬인가.
    pub(crate) screen: bool,
}

/// 메쉬를 검사하고 올린다.
pub(crate) fn upload(device: &wgpu::Device, desc: &MeshDesc<'_>) -> Result<GpuMesh, RenderError> {
    let fail = |m: String| RenderError::MeshFailed(format!("'{}': {m}", desc.label));
    if desc.vertices.is_empty() || desc.indices.is_empty() {
        return Err(fail(String::from("정점이나 인덱스가 비었다")));
    }
    let n = desc.vertices.len();
    if let Some(i) = desc.indices.iter().find(|&&i| i as usize >= n) {
        return Err(fail(format!("인덱스 {i} 가 정점 수 {n} 를 넘는다")));
    }
    for p in desc.parts {
        let end = p.first as usize + p.count as usize;
        if end > desc.indices.len() || p.count % 3 != 0 {
            return Err(fail(format!(
                "조각 구간 {}..{end} 이 인덱스({}개)를 벗어나거나 삼각형이 아니다",
                p.first,
                desc.indices.len()
            )));
        }
    }
    let vertices: Vec<GpuVertex> = desc
        .vertices
        .iter()
        .map(|v| GpuVertex {
            pos: v.pos,
            normal: v.normal,
            uv: v.uv,
            joint: v.joints.map(u32::from),
            weight: v.weights,
            color: v.color,
            light: v.light,
        })
        .collect();
    let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(desc.label),
        contents: bytemuck::cast_slice(&vertices),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let indices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(desc.label),
        contents: bytemuck::cast_slice(desc.indices),
        usage: wgpu::BufferUsages::INDEX,
    });
    Ok(GpuMesh {
        vertices,
        indices,
        parts: desc.parts.to_vec(),
    })
}

/// 조각 하나의 인스턴스 값.
pub(crate) fn instance(
    draw: &MeshDraw,
    part: &MeshPart,
    outline_m: f32,
    linear: impl Fn([f32; 4]) -> [f32; 4],
) -> MeshInstance {
    let tint = if part.dyed {
        let (a, b) = (draw.tint, draw.dye);
        [a[0] * b[0], a[1] * b[1], a[2] * b[2], a[3] * b[3]]
    } else {
        draw.tint
    };
    let mul = |a: [f32; 4], b: [f32; 4]| [a[0] * b[0], a[1] * b[1], a[2] * b[2], a[3] * b[3]];
    let base = mul(linear(part.color), tint);
    let [sr, sg, sb, _] = mul(
        linear([part.shade[0], part.shade[1], part.shade[2], 1.0]),
        tint,
    );
    let [or, og, ob, _] = part
        .outline
        .map_or([0.0; 4], |c| linear([c[0], c[1], c[2], 1.0]));
    let cutoff = match part.alpha {
        MeshAlpha::Cutout(c) => c.max(1e-3),
        _ => 0.0,
    };
    MeshInstance {
        model: draw.transform.to_cols_array_2d(),
        base,
        shade: [sr, sg, sb, if part.unlit { 1.0 } else { 0.0 }],
        outline: [or, og, ob, outline_m],
        params: [draw.span[0], draw.span[1], draw.lit, cutoff],
        skin: {
            let depth = if draw.screen { SCREEN_DEPTH_SCALE } else { 1.0 };
            let screen = if draw.screen { 1.0 } else { 0.0 };
            match draw.joints {
                Some(first) => [first as f32, 1.0, depth, screen],
                None => [0.0, 0.0, depth, screen],
            }
        },
    }
}

/// 화면 좌표 메쉬의 z(픽셀)를 투영 깊이 범위(±1)에 넣는 배율 — 깊이 ±1000 픽셀까지.
const SCREEN_DEPTH_SCALE: f32 = 1.0 / 1024.0;

/// 메쉬 파이프라인 넷.
#[derive(Debug)]
pub(crate) struct MeshPipelines {
    pub(crate) opaque: wgpu::RenderPipeline,
    pub(crate) double: wgpu::RenderPipeline,
    pub(crate) blend: wgpu::RenderPipeline,
    pub(crate) outline: wgpu::RenderPipeline,
}

impl MeshPipelines {
    pub(crate) fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        depth: wgpu::TextureFormat,
        camera_layout: &wgpu::BindGroupLayout,
        texture_layout: &wgpu::BindGroupLayout,
        joints_layout: &wgpu::BindGroupLayout,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("nexus-mesh-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("mesh.wgsl").into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("nexus-mesh-layout"),
            bind_group_layouts: &[
                Some(camera_layout),
                Some(texture_layout),
                Some(joints_layout),
            ],
            immediate_size: 0,
        });
        let vertex_attrs = wgpu::vertex_attr_array![
            0 => Float32x3, // pos
            1 => Float32x3, // normal
            2 => Float32x2, // uv
            11 => Uint32x4,  // joint
            12 => Float32x4, // weight
            14 => Float32x4, // color (선형 알베도)
            15 => Float32x4, // light (구운 빛) — 정점+인스턴스 속성이 16개로 기본 한도 끝까지 쓴다
        ];
        let instance_attrs = wgpu::vertex_attr_array![
            3 => Float32x4, 4 => Float32x4, 5 => Float32x4, 6 => Float32x4, // model
            7 => Float32x4,  // base
            8 => Float32x4,  // shade
            9 => Float32x4,  // outline
            10 => Float32x4, // params
            13 => Float32x4, // skin
        ];
        let buffers = [
            Some(wgpu::VertexBufferLayout {
                array_stride: core::mem::size_of::<GpuVertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &vertex_attrs,
            }),
            Some(wgpu::VertexBufferLayout {
                array_stride: core::mem::size_of::<MeshInstance>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &instance_attrs,
            }),
        ];
        let make = |label: &str,
                    vs: &str,
                    fs: &str,
                    cull: Option<wgpu::Face>,
                    blend: Option<wgpu::BlendState>,
                    write_depth: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &buffers,
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        // 반투명은 색만 — 알파는 뒤 패스의 표시(`post_flag`)라, 덮으면 흐린 가장자리가 번진다
                        write_mask: if blend.is_some() {
                            wgpu::ColorWrites::COLOR
                        } else {
                            wgpu::ColorWrites::ALL
                        },
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: cull,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: depth,
                    depth_write_enabled: Some(write_depth),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        Self {
            opaque: make(
                "nexus-mesh-opaque",
                "vs_mesh",
                "fs_mesh",
                Some(wgpu::Face::Back),
                None,
                true,
            ),
            double: make("nexus-mesh-double", "vs_mesh", "fs_mesh", None, None, true),
            blend: make(
                "nexus-mesh-blend",
                "vs_mesh",
                "fs_mesh_blend",
                None,
                Some(wgpu::BlendState::ALPHA_BLENDING),
                false,
            ),
            outline: make(
                "nexus-mesh-outline",
                "vs_outline",
                "fs_outline",
                Some(wgpu::Face::Front),
                None,
                true,
            ),
        }
    }
}

/// 한 메쉬를 그리는 순서 — `(조각 번호, 파이프라인)`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Pass {
    Opaque,
    Double,
    Outline,
    Blend,
}

/// 조각을 그릴 순서로 편다: 불투명 → 외곽선 → 반투명(`order` 순, 같으면 적은 순).
pub(crate) fn plan(parts: &[MeshPart]) -> Vec<(usize, Pass)> {
    let mut out: Vec<(usize, Pass)> = parts
        .iter()
        .enumerate()
        .filter(|(_, p)| !matches!(p.alpha, MeshAlpha::Blend { .. }))
        .map(|(i, p)| {
            (
                i,
                if p.double_sided {
                    Pass::Double
                } else {
                    Pass::Opaque
                },
            )
        })
        .collect();
    out.extend(
        parts
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                p.outline.is_some()
                    && !p.double_sided
                    && !matches!(p.alpha, MeshAlpha::Blend { .. })
            })
            .map(|(i, _)| (i, Pass::Outline)),
    );
    let mut blend: Vec<(i32, usize)> = parts
        .iter()
        .enumerate()
        .filter_map(|(i, p)| match p.alpha {
            MeshAlpha::Blend { order } => Some((order, i)),
            _ => None,
        })
        .collect();
    blend.sort_by_key(|&(order, i)| (order, i));
    out.extend(blend.into_iter().map(|(_, i)| (i, Pass::Blend)));
    out
}

impl GpuMesh {
    pub(crate) fn vertex_slice(&self) -> wgpu::BufferSlice<'_> {
        self.vertices.slice(..)
    }

    pub(crate) fn index_slice(&self) -> wgpu::BufferSlice<'_> {
        self.indices.slice(..)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_render::TextureId;

    fn part(alpha: MeshAlpha, double_sided: bool, outline: bool) -> MeshPart {
        MeshPart {
            first: 0,
            count: 3,
            texture: TextureId::WHITE,
            color: [1.0; 4],
            shade: [0.5; 3],
            alpha,
            unlit: false,
            double_sided,
            outline: outline.then_some([0.0; 3]),
            dyed: false,
        }
    }

    #[test]
    fn mesh_shader_parses_and_validates() {
        use wgpu::naga;
        let module = naga::front::wgsl::parse_str(include_str!("mesh.wgsl")).expect("WGSL 문법");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .expect("WGSL 검증");
    }

    #[test]
    fn only_one_call_meshes_are_grouped() {
        assert!(is_single(&[part(MeshAlpha::Opaque, false, false)]));
        assert!(is_single(&[part(
            MeshAlpha::Blend { order: 0 },
            true,
            true
        )]));
        // 외곽선은 콜을 하나 더 쓴다
        assert!(!is_single(&[part(MeshAlpha::Opaque, false, true)]));
        assert!(!is_single(&[part(MeshAlpha::Opaque, false, false); 2]));
        assert!(!is_single(&[]));
    }

    #[test]
    fn parts_draw_opaque_then_outlines_then_blend_in_order() {
        let parts = [
            part(MeshAlpha::Blend { order: 4 }, true, false),
            part(MeshAlpha::Opaque, false, true),
            part(MeshAlpha::Cutout(0.5), true, true),
            part(MeshAlpha::Blend { order: 1 }, false, true),
        ];
        assert_eq!(
            plan(&parts),
            vec![
                (1, Pass::Opaque),
                (2, Pass::Double),
                (1, Pass::Outline), // 양면(2)·반투명(3)은 외곽선이 없다
                (3, Pass::Blend),
                (0, Pass::Blend),
            ]
        );
    }
}
