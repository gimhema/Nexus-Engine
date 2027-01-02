//! wgpu 기반 [`Renderer`] 구현.
//!
//! Windows / Linux 에서 wgpu 는 기본적으로 **Vulkan 백엔드**로 동작한다.
//! 즉 Vulkan 을 쓰되 인스턴스·디바이스·스왑체인·동기화 보일러플레이트를
//! 직접 작성하지 않는 것이다. 서피스 생성의 플랫폼 분기도 wgpu 내부에 있으므로
//! 이 크레이트에는 `#[cfg(target_os)]` 가 하나도 없다.
//!
//! # 파이프라인
//!
//! 인스턴스 기반 텍스처 쿼드다. 그리드 선·오브젝트·스프라이트를 전부 이것으로 그린다 —
//! 선은 얇은 쿼드다. 정점 버퍼는 없고 `vertex_index` 로 쿼드를 만든다.
//!
//! 셰이더는 하나이고, **블렌드 상태와 프래그먼트 진입점만 다른 파이프라인 두 개**가 있다:
//!
//! | | 용도 | 알파 |
//! |---|---|---|
//! | `pipeline_blend` | 그리드·에디터 표시 | 알파 블렌딩 |
//! | `pipeline_cutout` | 스프라이트 | `discard` 컷아웃, 블렌딩 없음 |
//! | `pipeline_fx_alpha` · `pipeline_fx_add` | 이펙트 (`SetBlend`) | 알파 블렌딩 · 더하기, 깊이 읽기만 |
//!
//! 스프라이트에 블렌딩을 쓰지 않는 이유는 **블렌딩이 뒤→앞 정렬을 요구하기 때문**이다.
//! 이 렌더러는 깊이 버퍼로 정렬하므로 그 순서를 보장할 수 없다. 컷아웃은 깊이 쓰기를
//! 켠 채로도 결과가 맞는다. 진짜 반투명(그림자·이펙트)은 나중에 별도 패스로 분리한다.
//!
//! 단색 쿼드는 1×1 흰색 텍스처([`nexus_render::TextureId::WHITE`])를 샘플링한다.
//! 덕분에 "텍스처 있음/없음"으로 셰이더가 갈리지 않는다.
//!
//! 드로우 콜은 **파이프라인이나 텍스처가 바뀌는 지점에서만** 나뉜다. 제출 순서를
//! 유지해야 블렌딩이 맞으므로 정렬하지 않는다 — 같은 아틀라스를 연속 제출할수록 싸다.
//!
//! **깊이 버퍼를 2D 단계에서도 켜 둔다.** 스프라이트를 실제 3D 위치에 세우면
//! Y-정렬을 CPU 에서 할 필요가 없어진다(S3).

#![forbid(unsafe_code)]

mod capture;
mod mesh;
mod scale;
#[cfg(feature = "ui")]
mod ui;

#[cfg(feature = "ui")]
pub use ui::{TextureCarry, UiFrame, egui};

use bytemuck::{Pod, Zeroable};
use nexus_core::{Mat4, Vec2, Vec3};
use nexus_render::{
    Capture, DrawLayer, FrameStatus, Lighting, MAX_LIGHTS, MeshDesc, MeshId, PointLight, QuadBlend,
    RenderBackend, RenderCommand, RenderDeviceInfo, RenderError, Renderer, Space, TextureDesc,
    TextureId, UvRect,
};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

/// 씬을 그릴 화면 사각형 (물리 픽셀).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ViewportRect {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

impl ViewportRect {
    /// 서피스 범위 안으로 자른다. 벗어난 스시저 사각형은 wgpu 검증 오류가 된다.
    fn clamped(self, surface_w: u32, surface_h: u32) -> Self {
        let x = self.x.min(surface_w);
        let y = self.y.min(surface_h);
        Self {
            x,
            y,
            width: self.width.min(surface_w - x),
            height: self.height.min(surface_h - y),
        }
    }

    fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }
}

/// GPU 로 넘어가는 카메라 유니폼. WGSL `Camera` 구조체와 레이아웃이 일치해야 한다.
///
/// `right` / `up` 은 빌보드 축이다. 유니폼 버퍼는 16바이트 정렬이라 `vec3` 를 그대로
/// 넣을 수 없어 `vec4` 로 맞춘다 — w 는 쓰이지 않는다.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct CameraUniform {
    view_proj: [[f32; 4]; 4],
    right: [f32; 4],
    up: [f32; 4],
}

const _: () = {
    assert!(core::mem::size_of::<CameraUniform>() == 96);
};

/// 깊이 버퍼 포맷. 스텐실 없이 32bit float — 데스크톱 어디서나 지원된다.
/// 점광원 하나 (셰이더 `Light`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct LightUniform {
    pos_radius: [f32; 4],
    color: [f32; 4],
}

/// 장면 조명 (셰이더 `Lighting`). `ambient.w` 가 1 이면 켜짐.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct LightingUniform {
    ambient: [f32; 4],
    params: [f32; 4],
    /// 반구 주변광의 땅 쪽 (선형), w = 1 이면 반구.
    ground: [f32; 4],
    /// 안개 색 (선형), w = 1 이면 켜짐.
    fog: [f32; 4],
    /// x = 시작, y = 끝 (m).
    fog_range: [f32; 4],
    /// 셀 셰이딩 — x = 단계 수, y = 빗금 진하기, z = 빗금 간격 (m), w = 1 이면 켜짐.
    cel: [f32; 4],
    /// 가장 어두운 단계의 그늘색 (선형).
    cel_shade: [f32; 4],
    lights: [LightUniform; MAX_LIGHTS],
}

const _: () = {
    assert!(core::mem::size_of::<LightingUniform>() == 112 + 32 * MAX_LIGHTS);
};

impl LightingUniform {
    /// 이번 프레임 조명 — 꺼졌으면 모두 0 (셰이더가 그림 색 그대로 낸다).
    /// `post` 면 합성 패스(잉크·번짐)가 이번 프레임에 돈다 — 메쉬가 색 알파에 표시를 남긴다(mesh.wgsl `post_flag`).
    fn new(lighting: Option<Lighting>, lights: &[PointLight], post: bool) -> Self {
        let mut u = Self::zeroed();
        let Some(l) = lighting else {
            return u;
        };
        let [r, g, b, _] = linear_rgba([l.ambient[0], l.ambient[1], l.ambient[2], 1.0]);
        u.ambient = [r, g, b, 1.0];
        // 굽지 않은 빛을 앞에 몰아 담는다 — 구운 표면은 앞쪽 `params.w` 개만 훑는다(반복문이 짧다).
        let ordered: Vec<&PointLight> = lights
            .iter()
            .filter(|p| !p.baked)
            .chain(lights.iter().filter(|p| p.baked))
            .take(MAX_LIGHTS)
            .collect();
        let n = ordered.len();
        let live = ordered.iter().filter(|p| !p.baked).count();
        u.params = [
            l.steps as f32,
            n as f32,
            if l.dither { 1.0 } else { 0.0 },
            live as f32,
        ];
        if let Some(g) = l.ground {
            let [r, g, b, _] = linear_rgba([g[0], g[1], g[2], 1.0]);
            u.ground = [r, g, b, 1.0];
        }
        if let Some(f) = l.fog {
            let [r, g, b, _] = linear_rgba([f.color[0], f.color[1], f.color[2], 1.0]);
            u.fog = [r, g, b, 1.0];
            u.fog_range = [f.start, f.end.max(f.start + 1e-3), 0.0, 0.0];
        }
        if let Some(c) = l.cel {
            u.cel = [
                c.bands.clamp(2, 8) as f32,
                c.hatch.clamp(0.0, 1.0),
                c.hatch_spacing.max(0.01),
                1.0,
            ];
            u.cel_shade = linear_rgba([c.shade[0], c.shade[1], c.shade[2], 1.0]);
        }
        u.cel_shade[3] = if post { 1.0 } else { 0.0 };
        for (slot, p) in u.lights.iter_mut().zip(ordered) {
            let [r, g, b, _] = linear_rgba([p.color[0], p.color[1], p.color[2], 1.0]);
            slot.pos_radius = [p.pos.x, p.pos.y, p.pos.z, p.radius.max(1e-3)];
            slot.color = [
                r * p.intensity,
                g * p.intensity,
                b * p.intensity,
                if p.baked { 1.0 } else { 0.0 },
            ];
        }
        u
    }
}

const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// 인스턴스 버퍼 초기 용량 (쿼드 개수).
const INITIAL_INSTANCE_CAPACITY: usize = 4096;

/// 메쉬 조각 인스턴스 버퍼 초기 용량.
const INITIAL_MESH_INSTANCES: usize = 256;

/// 화면 좌표 메쉬의 깊이 구간 — 화면 공간 기준(`SCREEN_DEPTH`)보다 앞.
const SCREEN_MESH_DEPTH: (f32, f32) = (0.01, 0.2);

/// 메쉬 외곽선 두께 (화면 픽셀).
const OUTLINE_PX: f32 = 1.0;

/// 관절 묶음 초기 용량 (행렬 수).
const INITIAL_JOINTS: usize = 256;

/// 관절 묶음 저장 버퍼와 그 묶음을 만든다.
fn joints_storage(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    capacity: usize,
) -> (wgpu::Buffer, wgpu::BindGroup) {
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("nexus-joints"),
        size: (capacity.max(1) * 64) as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("nexus-joints"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: buffer.as_entire_binding(),
        }],
    });
    (buffer, group)
}

/// GPU 로 넘어가는 쿼드 인스턴스. WGSL `Instance` 구조체와 레이아웃이 일치해야 한다.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct QuadInstance {
    center: [f32; 2],
    size: [f32; 2],
    z: f32,
    /// Z 축 회전 (라디안, 반시계 +).
    rotation: f32,
    // 패딩을 넣지 않는다. 정점 버퍼에는 유니폼 버퍼(std140) 같은 정렬 규칙이 없고,
    // `vertex_attr_array!` 는 필드를 빈틈 없이 이어 붙인 오프셋(0, 8, 16, 20, 24)으로 읽는다.
    // 여기에 패딩을 넣으면 color 를 엉뚱한 위치에서 읽는다 — 실제로 겪은 버그다.
    /// 선형 색 공간 RGBA (sRGB 입력을 변환해 넣는다).
    color: [f32; 4],
    /// 아틀라스 영역 좌상단 (정규화 UV).
    uv_min: [f32; 2],
    /// 아틀라스 영역 우하단 (정규화 UV).
    uv_max: [f32; 2],
    /// NDC 깊이 편향. 양수가 앞. 화면 위치에는 영향이 없다.
    depth_bias: f32,
    /// `0.0` = 지면에 눕는 쿼드, `1.0` = 카메라를 향해 서는 빌보드.
    ///
    /// 파이프라인(블렌드/컷아웃)과 **독립**이다 — 텍스처 지면 타일(S5)처럼
    /// 컷아웃이면서 눕는 조합이 생긴다.
    billboard: f32,
    /// 빌보드 전용 앵커 오프셋. 지면 쿼드에서는 쓰이지 않는다.
    anchor: f32,
    /// 층이 쓰는 NDC 깊이 구간 `(시작, 크기)`.
    depth_span: [f32; 2],
    /// `1.0` = 장면 조명을 받는다 (지면·오브젝트 층의 월드 그림). 표시 층·HUD 는 `0.0`.
    lit: f32,
}

/// 레이아웃이 셰이더 속성 오프셋과 맞는지 컴파일 타임에 확인한다.
const _: () = {
    assert!(core::mem::size_of::<QuadInstance>() == 80);
    assert!(core::mem::offset_of!(QuadInstance, lit) == 76);
    assert!(core::mem::offset_of!(QuadInstance, center) == 0);
    assert!(core::mem::offset_of!(QuadInstance, size) == 8);
    assert!(core::mem::offset_of!(QuadInstance, z) == 16);
    assert!(core::mem::offset_of!(QuadInstance, rotation) == 20);
    assert!(core::mem::offset_of!(QuadInstance, color) == 24);
    assert!(core::mem::offset_of!(QuadInstance, uv_min) == 40);
    assert!(core::mem::offset_of!(QuadInstance, uv_max) == 48);
    assert!(core::mem::offset_of!(QuadInstance, depth_bias) == 56);
    assert!(core::mem::offset_of!(QuadInstance, billboard) == 60);
    assert!(core::mem::offset_of!(QuadInstance, anchor) == 64);
    assert!(core::mem::offset_of!(QuadInstance, depth_span) == 68);
};

/// 인스턴스를 어느 파이프라인으로 그릴지.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PipelineKind {
    /// 알파 블렌딩 — 그리드·에디터 표시.
    Blend,
    /// 알파 컷아웃 — 스프라이트.
    Cutout,
    /// 3D 메쉬 — 배치의 `start` 가 `Frame::meshes` 번호다. 재질 하나인 같은 메쉬가 이어지면 `count` 개를 묶는다.
    Mesh,
    /// 이펙트 — 알파 블렌딩, 깊이 안 씀 ([`QuadBlend::Alpha`]).
    FxAlpha,
    /// 이펙트 — 더하기, 깊이 안 씀 ([`QuadBlend::Additive`]).
    FxAdd,
}

/// 파이프라인과 텍스처가 같아 한 번에 그릴 수 있는 인스턴스 구간.
///
/// 제출 순서를 유지해야 블렌딩 결과가 맞으므로, 정렬하지 않고
/// **바뀌는 지점에서만** 끊는다.
#[derive(Clone, Copy, Debug)]
struct Batch {
    kind: PipelineKind,
    texture: TextureId,
    /// 이 배치가 쓰는 좌표 공간 — 유니폼(카메라 / 화면)이 달라진다 (P5).
    space: Space,
    /// `Frame::quads` 안의 시작 인덱스.
    start: u32,
    count: u32,
}

/// GPU 에 올라간 텍스처 하나. `bind_group` 이 실제로 쓰이고,
/// 나머지 둘은 수명을 붙잡아 두기 위해 보관한다.
#[derive(Debug)]
struct TextureEntry {
    _texture: wgpu::Texture,
    _view: wgpu::TextureView,
    /// 발광 마스크 (있으면).
    _glow: Option<(wgpu::Texture, wgpu::TextureView)>,
    bind_group: wgpu::BindGroup,
}

/// 이미지를 GPU 에 올리고 바인드 그룹까지 만든다.
///
/// 포맷은 `Rgba8UnormSrgb` 다 — 입력이 sRGB 이므로 GPU 가 샘플링할 때 선형으로 바꿔 준다.
/// 인스턴스 색도 이미 선형이라, 셰이더의 곱셈이 선형 공간에서 일어난다.
/// GPU 텍스처 하나를 만들어 올린다 (sRGB RGBA8).
fn upload_rgba(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    (width, height): (u32, u32),
    rgba: &[u8],
    mips: bool,
) -> (wgpu::Texture, wgpu::TextureView) {
    let chain = if mips {
        mip_chain((width, height), rgba)
    } else {
        Vec::new()
    };
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size,
        mip_level_count: 1 + chain.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        texture.as_image_copy(),
        rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        size,
    );
    for (level, (w, h, data)) in (1u32..).zip(&chain) {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                mip_level: level,
                ..texture.as_image_copy()
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(*h),
            },
            wgpu::Extent3d {
                width: *w,
                height: *h,
                depth_or_array_layers: 1,
            },
        );
    }
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
}

/// 텍스처를 읽는 방식.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sampling {
    /// 도트 — 픽셀 경계 그대로.
    Pixel,
    /// 되풀이 + 밉맵 (지형 표면).
    Tiled,
    /// 가장자리에서 멈춤 + 밉맵 (3D 모델).
    Smooth,
}

/// 텍스처 묶음을 만드는 데 필요한 것 — 렌더러가 들고 있다.
struct TextureContext<'a> {
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    layout: &'a wgpu::BindGroupLayout,
    sampler: &'a wgpu::Sampler,
    /// 발광 마스크가 없는 텍스처가 쓰는 1×1 투명.
    no_emissive: &'a wgpu::TextureView,
}

/// 밉맵 사슬 (원본 제외) — 선형 빛으로 2×2 를 섞는다. 홀수 변은 마지막 줄을 한 번 더 쓴다.
fn mip_chain((mut w, mut h): (u32, u32), rgba: &[u8]) -> Vec<(u32, u32, Vec<u8>)> {
    let table: Vec<f32> = (0..=255u8)
        .map(|v| srgb_to_linear(f32::from(v) / 255.0))
        .collect();
    let encode = |l: f32| {
        let s = if l <= 0.003_130_8 {
            l * 12.92
        } else {
            1.055 * l.powf(1.0 / 2.4) - 0.055
        };
        (s * 255.0).round() as u8
    };
    let mut chain: Vec<(u32, u32, Vec<u8>)> = Vec::new();
    while w > 1 || h > 1 {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let src = chain.last().map_or(rgba, |c| c.2.as_slice());
        let mut out = Vec::with_capacity((nw * nh * 4) as usize);
        for y in 0..nh {
            for x in 0..nw {
                let at = |dx: u32, dy: u32, c: usize| {
                    let (sx, sy) = ((x * 2 + dx).min(w - 1), (y * 2 + dy).min(h - 1));
                    src[((sy * w + sx) * 4) as usize + c]
                };
                for c in 0..3 {
                    let sum: f32 = [(0, 0), (1, 0), (0, 1), (1, 1)]
                        .iter()
                        .map(|&(dx, dy)| table[usize::from(at(dx, dy, c))])
                        .sum();
                    out.push(encode(sum * 0.25));
                }
                let alpha: u32 = [(0, 0), (1, 0), (0, 1), (1, 1)]
                    .iter()
                    .map(|&(dx, dy)| u32::from(at(dx, dy, 3)))
                    .sum();
                out.push((alpha / 4) as u8);
            }
        }
        chain.push((nw, nh, out));
        (w, h) = (nw, nh);
    }
    chain
}

fn create_texture_entry(
    ctx: &TextureContext<'_>,
    desc: &TextureDesc<'_>,
    emissive: Option<&[u8]>,
    mips: bool,
) -> Result<TextureEntry, RenderError> {
    if desc.width == 0 || desc.height == 0 {
        return Err(RenderError::TextureFailed(format!(
            "'{}': 크기가 0 ({}x{})",
            desc.label, desc.width, desc.height
        )));
    }

    let expected = desc.width as usize * desc.height as usize * 4;
    if desc.rgba.len() != expected {
        return Err(RenderError::TextureFailed(format!(
            "'{}': 바이트 수가 맞지 않음 — {}x{} 이면 {expected} 이어야 하는데 {} 임",
            desc.label,
            desc.width,
            desc.height,
            desc.rgba.len()
        )));
    }
    // 발광 마스크는 같은 크기여야 같은 UV 로 읽힌다
    if let Some(e) = emissive
        && e.len() != expected
    {
        return Err(RenderError::TextureFailed(format!(
            "'{}': 발광 마스크 바이트 수가 그림과 다름 ({} / {expected})",
            desc.label,
            e.len()
        )));
    }

    let dims = (desc.width, desc.height);
    let (texture, view) = upload_rgba(ctx.device, ctx.queue, desc.label, dims, desc.rgba, mips);
    let glow = emissive.map(|e| upload_rgba(ctx.device, ctx.queue, desc.label, dims, e, mips));
    let glow_view = glow.as_ref().map_or(ctx.no_emissive, |(_, v)| v);
    let bind_group = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(desc.label),
        layout: ctx.layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(ctx.sampler),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(glow_view),
            },
        ],
    });

    Ok(TextureEntry {
        _texture: texture,
        _view: view,
        _glow: glow,
        bind_group,
    })
}

/// sRGB 한 채널을 선형으로 변환한다.
///
/// 스왑체인이 sRGB 포맷이면 GPU 가 출력 시 선형 → sRGB 변환을 한다. 따라서 셰이더에는
/// 선형 값을 넘겨야 화면에 의도한 색이 나온다. egui 도 같은 규약을 따르므로
/// 씬과 UI 의 색이 일치한다.
fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// sRGB RGBA(알파는 선형 그대로)를 선형 RGBA 로.
fn linear_rgba(srgb: [f32; 4]) -> [f32; 4] {
    [
        srgb_to_linear(srgb[0]),
        srgb_to_linear(srgb[1]),
        srgb_to_linear(srgb[2]),
        srgb[3],
    ]
}

/// 화면 공간은 투영이 위아래로 뒤집혀 있다 (좌상단 원점을 만들기 위해) — 그대로 두면
/// 텍스처도 함께 뒤집혀 글자가 거꾸로 나온다. 그래서 화면 공간 쿼드만 V 를 맞바꾼다.
/// 부르는 쪽은 늘 "위 = min.y" 로 UV 를 주면 된다.
fn flip_v_for(space: Space, uv: UvRect) -> UvRect {
    match space {
        Space::World => uv,
        Space::Screen => UvRect {
            min: Vec2::new(uv.min.x, uv.max.y),
            max: Vec2::new(uv.max.x, uv.min.y),
        },
    }
}

/// 프레임 중간 상태 — `begin_frame` 과 `end_frame` 사이에만 존재한다.
struct Frame {
    surface_texture: wgpu::SurfaceTexture,
    view: wgpu::TextureView,
    encoder: wgpu::CommandEncoder,
    clear: wgpu::Color,
    view_proj: Mat4,
    /// 빌보드 축. `SetCamera` 로 갱신된다.
    right: Vec3,
    up: Vec3,
    /// 현재 층. `SetLayer` 로 갱신된다.
    layer: DrawLayer,
    /// 이후 쿼드를 섞는 방식 — 이펙트면 이펙트 파이프라인 (`SetBlend`).
    blend: QuadBlend,
    /// 현재 좌표 공간. `SetSpace` 로 갱신된다 (P5).
    space: Space,
    viewport: Option<ViewportRect>,
    quads: Vec<QuadInstance>,
    batches: Vec<Batch>,
    /// 이번 프레임에 그릴 메쉬 — 제출 순서대로 배치 사이에 끼어 그려진다.
    meshes: Vec<mesh::MeshDraw>,
    /// 이번 프레임 관절 묶음 (`set_joints`).
    joints: Vec<Mat4>,
    /// 이번 프레임 조명 — `SetLighting` 이 없으면 꺼짐.
    lighting: Option<Lighting>,
    lights: Vec<PointLight>,
    /// 이번 프레임 잉크 외곽선 — `SetInk` 가 없으면 없음.
    ink: Option<nexus_render::Ink>,
    /// 이번 프레임 번짐 — `SetBloom` 이 없으면 없음.
    bloom: Option<nexus_render::Bloom>,
    #[cfg(feature = "ui")]
    ui: Option<UiFrame>,
}

/// `draw_batches` 가 읽는 것 — 인코더를 빌린 채로도 넘길 수 있게 프레임에서 따로 뗀다.
struct Batches<'a> {
    batches: &'a [Batch],
    meshes: &'a [mesh::MeshDraw],
    /// 메쉬마다 (조각, 그리는 법, 인스턴스 번호).
    plans: &'a [Vec<(usize, mesh::Pass, u32)>],
    /// 쿼드 인스턴스 수.
    quads: usize,
}

impl Frame {
    /// 지금 내는 그림이 장면 조명을 받는가 — 월드 좌표의 지면·오브젝트 층만.
    fn lit(&self) -> f32 {
        let lit =
            !self.space.is_screen() && matches!(self.layer, DrawLayer::Ground | DrawLayer::Object);
        if lit { 1.0 } else { 0.0 }
    }

    /// 쿼드가 쓸 파이프라인과 조명 여부 — 이펙트 방식이면 이펙트 파이프라인·조명 없음.
    fn quad_kind(&self, normal: PipelineKind) -> (PipelineKind, f32) {
        match self.blend {
            QuadBlend::Normal => (normal, self.lit()),
            QuadBlend::Alpha => (PipelineKind::FxAlpha, 0.0),
            QuadBlend::Additive => (PipelineKind::FxAdd, 0.0),
        }
    }

    /// 인스턴스를 쌓으면서 배치를 잇는다.
    ///
    /// 직전과 파이프라인·텍스처가 같으면 배치를 늘리고, 다르면 새로 연다.
    fn push(&mut self, kind: PipelineKind, texture: TextureId, instance: QuadInstance) {
        let start = u32::try_from(self.quads.len()).unwrap_or(u32::MAX);
        self.quads.push(instance);

        let space = self.space;
        match self.batches.last_mut() {
            Some(last) if last.kind == kind && last.texture == texture && last.space == space => {
                last.count += 1;
            }
            _ => self.batches.push(Batch {
                kind,
                texture,
                space,
                start,
                count: 1,
            }),
        }
    }

    /// 메쉬 하나를 배치 사이에 끼운다 — 제출 순서를 지킨다.
    ///
    /// `single`(재질 하나) 메쉬가 이어지면 한 배치로 늘린다 — 인스턴스가 나란해 드로우 콜 하나로 그린다.
    fn push_mesh(&mut self, draw: mesh::MeshDraw, single: bool) {
        if single
            && let Some(last) = self.batches.last_mut()
            && last.kind == PipelineKind::Mesh
            && last.space == self.space
            && self.meshes.last().is_some_and(|m| m.mesh == draw.mesh)
        {
            last.count += 1;
            self.meshes.push(draw);
            return;
        }
        let start = u32::try_from(self.meshes.len()).unwrap_or(u32::MAX);
        self.meshes.push(draw);
        self.batches.push(Batch {
            kind: PipelineKind::Mesh,
            texture: TextureId::WHITE,
            space: self.space,
            start,
            count: 1,
        });
    }
}

impl core::fmt::Debug for Frame {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Frame")
            .field("clear", &self.clear)
            .field("quads", &self.quads.len())
            .finish()
    }
}

/// wgpu 렌더러.
#[derive(Debug)]
pub struct WgpuRenderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    info: RenderDeviceInfo,

    /// 알파 블렌딩 — 그리드·에디터 표시용.
    pipeline_blend: wgpu::RenderPipeline,
    /// 알파 컷아웃 — 스프라이트용. 블렌딩과 깊이 정렬은 같이 갈 수 없어 나눴다.
    pipeline_cutout: wgpu::RenderPipeline,
    /// 이펙트 쿼드 — 알파 블렌딩 / 더하기, 둘 다 깊이를 쓰지 않는다 (`QuadBlend`).
    pipeline_fx_alpha: wgpu::RenderPipeline,
    pipeline_fx_add: wgpu::RenderPipeline,
    camera_buffer: wgpu::Buffer,
    camera_bind_group: wgpu::BindGroup,
    /// 장면 조명 유니폼 — 카메라 그룹의 binding 1 (월드·화면 그룹이 같은 버퍼를 본다).
    lighting_buffer: wgpu::Buffer,
    /// 발광 마스크 없는 텍스처가 쓰는 1×1 투명.
    no_emissive: (wgpu::Texture, wgpu::TextureView),
    /// 화면 좌표(HUD)용 유니폼 — 뷰포트 픽셀을 NDC 로 옮기는 정사영 (P5).
    screen_buffer: wgpu::Buffer,
    screen_bind_group: wgpu::BindGroup,
    /// 텍스처 + 샘플러 바인드 그룹 레이아웃. 올릴 때마다 이것으로 그룹을 만든다.
    texture_layout: wgpu::BindGroupLayout,
    /// 픽셀아트용 Nearest 샘플러. 모든 텍스처가 공유한다.
    sampler: wgpu::Sampler,
    /// 되풀이해 까는 표면용 — 이어지고, 멀리서는 밉맵으로 부드럽게.
    tiled_sampler: wgpu::Sampler,
    /// 3D 모델용 — 밉맵은 같고 되풀이하지 않는다(가장자리끼리 섞이지 않게).
    smooth_sampler: wgpu::Sampler,
    /// [`TextureId`] 의 인덱스로 찾는다. 0 번은 항상 1×1 흰색.
    /// 푼 자리는 `None` — 번호를 다시 쓰지 않는다 (`unload_texture`).
    textures: Vec<Option<TextureEntry>>,
    instance_buffer: wgpu::Buffer,
    instance_capacity: usize,
    /// 메쉬 파이프라인 (불투명·양면·반투명·외곽선).
    mesh_pipelines: mesh::MeshPipelines,
    /// [`MeshId`] 의 인덱스로 찾는다. 푼 자리는 `None`.
    meshes: Vec<Option<mesh::GpuMesh>>,
    /// 메쉬 조각 인스턴스 — 프레임마다 다시 채운다.
    mesh_instance_buffer: wgpu::Buffer,
    mesh_instance_capacity: usize,
    /// 스킨 관절 묶음 (저장 버퍼, 그룹 2) — 프레임마다 다시 채운다.
    joints_layout: wgpu::BindGroupLayout,
    joints_buffer: wgpu::Buffer,
    joints_bind_group: wgpu::BindGroup,
    joints_capacity: usize,
    depth_view: wgpu::TextureView,
    /// 렌더 배율 — 1 미만이면 3D 를 축소 대상에 그리고 늘여 붙인다 ([`scale`]).
    render_scale: f32,
    downscale: scale::Downscale,

    frame: Option<Frame>,
    /// 직전 프레임에 그린 쿼드 수 (디버그용).
    last_quad_count: usize,
    last_draw_calls: usize,

    /// 서피스가 `COPY_SRC` 를 지원해 화면 캡처가 가능한가.
    capture_supported: bool,
    capture_requested: bool,
    capture_result: Option<Result<Capture, RenderError>>,

    #[cfg(feature = "ui")]
    ui: ui::UiLayer,
}

impl WgpuRenderer {
    /// 창 핸들로부터 렌더러를 만든다.
    ///
    /// `target` 은 `nexus_platform::WindowTarget` 처럼 `raw-window-handle` 을 구현하고
    /// `'static` 수명을 갖는 타입이어야 한다.
    ///
    /// # Errors
    /// 서피스·어댑터·디바이스 획득에 실패하면 [`RenderError::InitializationFailed`].
    pub fn new<T>(target: T, width: u32, height: u32) -> Result<Self, RenderError>
    where
        T: HasWindowHandle + HasDisplayHandle + Send + Sync + 'static,
    {
        // PRIMARY = Vulkan / DX12 / Metal. GL 백엔드는 제외하므로 display 핸들이 필요 없다.
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::PRIMARY;
        let instance = wgpu::Instance::new(desc);

        let surface = instance
            .create_surface(target)
            .map_err(|e| RenderError::InitializationFailed(format!("서피스 생성: {e}")))?;

        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .map_err(|e| {
            RenderError::InitializationFailed(format!(
                "적합한 GPU 어댑터 없음 ({e}) — 그래픽 드라이버 또는 Vulkan 로더를 확인하세요"
            ))
        })?;

        let adapter_info = adapter.get_info();

        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("nexus-device"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            experimental_features: wgpu::ExperimentalFeatures::default(),
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
        }))
        .map_err(|e| RenderError::InitializationFailed(format!("디바이스 생성: {e}")))?;

        let mut config = surface
            .get_default_config(&adapter, width.max(1), height.max(1))
            .ok_or_else(|| {
                RenderError::InitializationFailed(String::from(
                    "어댑터가 이 서피스를 지원하지 않음",
                ))
            })?;

        // sRGB 포맷을 우선한다. 색 공간이 어긋나면 화면 전체 톤이 뜨거나 어두워진다.
        let caps = surface.get_capabilities(&adapter);
        if let Some(srgb) = caps
            .formats
            .iter()
            .copied()
            .find(wgpu::TextureFormat::is_srgb)
        {
            config.format = srgb;
        }
        // vsync. 모든 플랫폼에서 항상 지원되는 유일한 모드다.
        config.present_mode = wgpu::PresentMode::Fifo;

        // 화면 캡처를 위해 스왑체인 이미지를 읽을 수 있게 한다.
        // 지원하지 않는 플랫폼에서는 캡처만 비활성화되고 렌더링은 그대로 동작한다.
        let capture_supported = caps.usages.contains(wgpu::TextureUsages::COPY_SRC)
            && capture::supported_format(config.format).is_some();
        if capture_supported {
            config.usage |= wgpu::TextureUsages::COPY_SRC;
        }

        surface.configure(&device, &config);

        // ── 카메라 유니폼 ────────────────────────────────────────────────────
        let camera_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("nexus-camera"),
            size: core::mem::size_of::<CameraUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let camera_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("nexus-camera-layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                // 장면 조명 — 프래그먼트가 읽는다
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let lighting_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("nexus-lighting"),
            size: core::mem::size_of::<LightingUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let screen_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("nexus-screen"),
            size: core::mem::size_of::<CameraUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let camera_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("nexus-camera-bind-group"),
            layout: &camera_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: camera_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: lighting_buffer.as_entire_binding(),
                },
            ],
        });

        let screen_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("nexus-screen-bind-group"),
            layout: &camera_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: screen_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: lighting_buffer.as_entire_binding(),
                },
            ],
        });

        // ── 파이프라인 ───────────────────────────────────────────────────────
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("nexus-quad-shader"),
            // wgpu 는 WGSL 을 naga 로 런타임 컴파일한다.
            // shaderc / SPIR-V 사전 컴파일 단계가 필요 없다.
            source: wgpu::ShaderSource::Wgsl(include_str!("quad.wgsl").into()),
        });

        // ── 텍스처 바인딩 ────────────────────────────────────────────────────
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("nexus-texture-layout"),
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
                // 발광 마스크
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });

        // 픽셀아트는 확대해도 픽셀 경계가 또렷해야 한다.
        // Linear 로 두면 스프라이트가 뿌옇게 뭉개진다 — 이 장르에서 가장 눈에 띄는 실수다.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("nexus-sampler-nearest"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        let mipped = |label: &str, address: wgpu::AddressMode| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some(label),
                address_mode_u: address,
                address_mode_v: address,
                address_mode_w: address,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                // 비스듬히 본 바닥이 흐려지지 않게 — 내장 그래픽은 대역폭이 좁아 적게
                anisotropy_clamp: if adapter_info.device_type == wgpu::DeviceType::IntegratedGpu {
                    2
                } else {
                    8
                },
                ..Default::default()
            })
        };
        let tiled_sampler = mipped("nexus-sampler-tiled", wgpu::AddressMode::Repeat);
        let smooth_sampler = mipped("nexus-sampler-smooth", wgpu::AddressMode::ClampToEdge);

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("nexus-quad-layout"),
            bind_group_layouts: &[Some(&camera_layout), Some(&texture_layout)],
            immediate_size: 0,
        });

        // 두 파이프라인은 프래그먼트 진입점과 블렌드 상태만 다르다.
        let make_pipeline_depth =
            |label: &str, entry: &str, blend: Option<wgpu::BlendState>, depth_write: bool| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some("vs_main"),
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                        buffers: &[Some(wgpu::VertexBufferLayout {
                            array_stride: core::mem::size_of::<QuadInstance>() as u64,
                            step_mode: wgpu::VertexStepMode::Instance,
                            attributes: &wgpu::vertex_attr_array![
                                0 => Float32x2,  // center
                                1 => Float32x2,  // size
                                2 => Float32,    // z
                                3 => Float32,    // rotation
                                4 => Float32x4,  // color  — 오프셋 24 (위 const 단언으로 검증)
                                5 => Float32x2,  // uv_min — 오프셋 40
                                6 => Float32x2,  // uv_max — 오프셋 48
                                7 => Float32,    // depth_bias — 오프셋 56
                                8 => Float32,    // billboard  — 오프셋 60
                                9 => Float32,    // anchor     — 오프셋 64
                                10 => Float32x2, // depth_span — 오프셋 68
                                11 => Float32,   // lit        — 오프셋 76
                            ],
                        })],
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some(entry),
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: config.format,
                            blend,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        // 2D 쿼드는 양면이 다 보여야 한다. 빌보드가 들어오는 S3 에서 다시 본다.
                        cull_mode: None,
                        ..Default::default()
                    },
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: DEPTH_FORMAT,
                        depth_write_enabled: Some(depth_write),
                        // 일반 Z 투영: 카메라에서 멀수록 깊이 값이 크다. 월드 Z 가 큰(= 카메라에 가까운)
                        // 쪽이 작은 깊이를 가지므로 LessEqual 로 위에 그려진다.
                        // (GreaterEqual 은 reverse-Z 투영용이다 — 섞어 쓰면 먼 것이 이긴다. 실제로 겪은 버그)
                        depth_compare: Some(wgpu::CompareFunction::LessEqual),
                        stencil: wgpu::StencilState::default(),
                        bias: wgpu::DepthBiasState::default(),
                    }),
                    multisample: wgpu::MultisampleState::default(),
                    multiview_mask: None,
                    cache: None,
                })
            };

        let make_pipeline = |label: &str, entry: &str, blend: Option<wgpu::BlendState>| {
            make_pipeline_depth(label, entry, blend, true)
        };
        // 이펙트 — 깊이를 읽어 앞의 것에 가리되 쓰지 않는다(이펙트끼리·뒤를 가리지 않게).
        let pipeline_fx_alpha = make_pipeline_depth(
            "nexus-quad-fx-alpha",
            "fs_blend",
            Some(wgpu::BlendState::ALPHA_BLENDING),
            false,
        );
        let additive = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::SrcAlpha,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let pipeline_fx_add = make_pipeline_depth(
            "nexus-quad-fx-add",
            "fs_blend",
            Some(wgpu::BlendState {
                color: additive,
                alpha: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::Zero,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                },
            }),
            false,
        );
        let pipeline_blend = make_pipeline(
            "nexus-quad-blend",
            "fs_blend",
            Some(wgpu::BlendState::ALPHA_BLENDING),
        );
        // 컷아웃은 블렌딩을 끈다 — discard 로 이미 구멍을 뚫었으므로 섞을 것이 없다.
        let pipeline_cutout = make_pipeline("nexus-quad-cutout", "fs_cutout", None);
        let joints_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("nexus-joints-layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let (joints_buffer, joints_bind_group) =
            joints_storage(&device, &joints_layout, INITIAL_JOINTS);
        let mesh_pipelines = mesh::MeshPipelines::new(
            &device,
            config.format,
            DEPTH_FORMAT,
            &camera_layout,
            &texture_layout,
            &joints_layout,
        );
        let mesh_instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("nexus-mesh-instances"),
            size: (INITIAL_MESH_INSTANCES * core::mem::size_of::<mesh::MeshInstance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // TextureId::WHITE — 단색 쿼드가 샘플링할 1×1 흰색.
        // 이것이 있어야 DrawRect 와 DrawSprite 가 같은 셰이더를 지난다.
        let no_emissive = upload_rgba(&device, &queue, "nexus-no-emissive", (1, 1), &[0; 4], false);
        let white = create_texture_entry(
            &TextureContext {
                device: &device,
                queue: &queue,
                layout: &texture_layout,
                sampler: &sampler,
                no_emissive: &no_emissive.1,
            },
            &TextureDesc {
                label: "nexus-white",
                width: 1,
                height: 1,
                rgba: &[0xFF; 4],
            },
            None,
            false,
        )?;

        let instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("nexus-instances"),
            size: (INITIAL_INSTANCE_CAPACITY * core::mem::size_of::<QuadInstance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let depth_view = create_depth_view(&device, config.width, config.height);
        let downscale = scale::Downscale::new(&device, config.format);

        let info = RenderDeviceInfo {
            name: adapter_info.name.clone(),
            backend: map_backend(adapter_info.backend),
            is_integrated: adapter_info.device_type == wgpu::DeviceType::IntegratedGpu,
        };

        #[cfg(feature = "ui")]
        let ui = ui::UiLayer::new(&device, config.format);

        Ok(Self {
            surface,
            device,
            queue,
            config,
            info,
            pipeline_blend,
            pipeline_cutout,
            pipeline_fx_alpha,
            pipeline_fx_add,
            camera_buffer,
            camera_bind_group,
            lighting_buffer,
            no_emissive,
            screen_buffer,
            screen_bind_group,
            texture_layout,
            sampler,
            tiled_sampler,
            smooth_sampler,
            textures: vec![Some(white)],
            instance_buffer,
            instance_capacity: INITIAL_INSTANCE_CAPACITY,
            mesh_pipelines,
            meshes: Vec::new(),
            mesh_instance_buffer,
            mesh_instance_capacity: INITIAL_MESH_INSTANCES,
            joints_layout,
            joints_buffer,
            joints_bind_group,
            joints_capacity: INITIAL_JOINTS,
            downscale,
            render_scale: 1.0,
            depth_view,
            frame: None,
            last_quad_count: 0,
            last_draw_calls: 0,
            capture_supported,
            capture_requested: false,
            capture_result: None,
            #[cfg(feature = "ui")]
            ui,
        })
    }

    /// 3D 장면(UI 제외)의 렌더 배율 — 뷰포트 한 변에 곱한다. `0.25..=1.0` 로 잘린다.
    /// 1 미만이면 화면 밖 텍스처에 그리고 선형 필터로 늘인다. 픽셀 셰이더 비용이 배율의 제곱으로 준다.
    pub fn set_render_scale(&mut self, scale: f32) {
        self.render_scale = if scale.is_finite() {
            scale.clamp(0.25, 1.0)
        } else {
            1.0
        };
    }

    /// 지금 렌더 배율.
    #[must_use]
    pub fn render_scale(&self) -> f32 {
        self.render_scale
    }

    /// 이번 프레임에 합성할 egui 출력을 넘긴다. `begin_frame` 과 `end_frame` 사이에 호출한다.
    ///
    /// # Errors
    /// 프레임이 열려 있지 않으면 [`RenderError::InvalidFrameState`].
    #[cfg(feature = "ui")]
    pub fn submit_ui(&mut self, ui: UiFrame) -> Result<(), RenderError> {
        let frame = self
            .frame
            .as_mut()
            .ok_or(RenderError::InvalidFrameState("프레임이 열려 있지 않음"))?;
        frame.ui = Some(ui);
        Ok(())
    }

    /// 현재 서피스 크기.
    #[must_use]
    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    /// 직전 프레임에 그린 쿼드 수.
    #[must_use]
    pub fn last_quad_count(&self) -> usize {
        self.last_quad_count
    }

    /// 직전 프레임의 장면 드로우 콜 수 (에디터 UI 와 합성 패스는 빼고).
    #[must_use]
    pub fn last_draw_calls(&self) -> usize {
        self.last_draw_calls
    }

    /// 디바이스가 허용하는 최대 2D 텍스처 한 변 길이. UI 폰트 아틀라스 크기 제한에 쓴다.
    #[must_use]
    pub fn max_texture_side(&self) -> usize {
        self.device.limits().max_texture_dimension_2d as usize
    }

    fn reconfigure(&mut self) {
        self.surface.configure(&self.device, &self.config);
        self.depth_view = create_depth_view(&self.device, self.config.width, self.config.height);
    }

    /// 인스턴스 버퍼가 모자라면 2배씩 키운다.
    fn ensure_instance_capacity(&mut self, needed: usize) {
        if needed <= self.instance_capacity {
            return;
        }
        let mut cap = self.instance_capacity.max(1);
        while cap < needed {
            cap *= 2;
        }
        self.instance_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("nexus-instances"),
            size: (cap * core::mem::size_of::<QuadInstance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.instance_capacity = cap;
    }

    /// 스왑체인 이미지를 획득한다. 재구성이 필요하면 한 번 재시도한다.
    fn acquire(&mut self) -> Result<Option<wgpu::SurfaceTexture>, RenderError> {
        use wgpu::CurrentSurfaceTexture as Cst;

        match self.surface.get_current_texture() {
            Cst::Success(t) => Ok(Some(t)),

            // 획득은 됐지만 서피스 속성과 어긋난다 — 이번 프레임은 그대로 쓰고
            // 다음 프레임을 위해 재구성한다.
            Cst::Suboptimal(t) => {
                self.reconfigure();
                Ok(Some(t))
            }

            // 창 크기 변경·모니터 전환 등으로 무효화됨 — 재구성 후 한 번 더 시도.
            Cst::Outdated | Cst::Lost => {
                self.reconfigure();
                match self.surface.get_current_texture() {
                    Cst::Success(t) | Cst::Suboptimal(t) => Ok(Some(t)),
                    other => Err(RenderError::FrameFailed(format!(
                        "재구성 후에도 서피스 획득 실패: {other:?}"
                    ))),
                }
            }

            // 오류가 아니다 — 최소화되었거나 가려졌거나 일시적으로 늦은 것뿐.
            Cst::Timeout | Cst::Occluded => Ok(None),

            Cst::Validation => Err(RenderError::FrameFailed(String::from(
                "서피스 획득 중 검증 오류",
            ))),
        }
    }
}

impl WgpuRenderer {
    /// 모은 배치 중 `keep` 이 고른 공간의 것을 제출 순서대로 그린다.
    fn draw_batches(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        b: &Batches<'_>,
        keep: impl Fn(Space) -> bool,
    ) {
        let used = (b.quads * core::mem::size_of::<QuadInstance>()) as u64;
        // 쿼드 인스턴스 버퍼가 0번 자리에 묶여 있는가 — 메쉬를 그리면 풀린다.
        let mut quads_bound = false;

        // 배치마다 드로우 콜 하나. 같은 파이프라인·텍스처가 이어지는 동안은
        // 인스턴싱으로 묶이므로, 단색만 그리던 때와 드로우 콜 수가 같다.
        let mut bound: Option<(PipelineKind, TextureId)> = None;
        let mut bound_space: Option<Space> = None;
        for batch in b.batches.iter().filter(|x| keep(x.space)) {
            if bound_space != Some(batch.space) {
                pass.set_bind_group(
                    0,
                    match batch.space {
                        Space::World => &self.camera_bind_group,
                        Space::Screen => &self.screen_bind_group,
                    },
                    &[],
                );
                bound_space = Some(batch.space);
            }
            if batch.kind == PipelineKind::Mesh {
                let plan = &b.plans[batch.start as usize];
                let draw = &b.meshes[batch.start as usize];
                if let Some(Some(gpu)) = self.meshes.get(draw.mesh as usize) {
                    pass.set_bind_group(2, &self.joints_bind_group, &[]);
                    pass.set_vertex_buffer(0, gpu.vertex_slice());
                    pass.set_vertex_buffer(1, self.mesh_instance_buffer.slice(..));
                    pass.set_index_buffer(gpu.index_slice(), wgpu::IndexFormat::Uint32);
                    let mut current: Option<mesh::Pass> = None;
                    for &(i, kind, inst) in plan {
                        let part = &gpu.parts()[i];
                        if current != Some(kind) {
                            let p = &self.mesh_pipelines;
                            pass.set_pipeline(match kind {
                                mesh::Pass::Opaque => &p.opaque,
                                mesh::Pass::Double => &p.double,
                                mesh::Pass::Outline => &p.outline,
                                mesh::Pass::Blend => &p.blend,
                            });
                            current = Some(kind);
                        }
                        let entry = self
                            .textures
                            .get(part.texture.index() as usize)
                            .and_then(Option::as_ref)
                            .or(self.textures[0].as_ref())
                            .expect("흰색 텍스처는 풀지 않는다");
                        pass.set_bind_group(1, &entry.bind_group, &[]);
                        pass.draw_indexed(
                            part.first..part.first + part.count,
                            0,
                            inst..inst + batch.count,
                        );
                    }
                }
                bound = None;
                quads_bound = false;
                continue;
            }
            if !quads_bound {
                pass.set_vertex_buffer(0, self.instance_buffer.slice(..used));
                quads_bound = true;
            }
            if bound != Some((batch.kind, batch.texture)) {
                pass.set_pipeline(match batch.kind {
                    PipelineKind::Blend => &self.pipeline_blend,
                    PipelineKind::Cutout => &self.pipeline_cutout,
                    PipelineKind::FxAlpha => &self.pipeline_fx_alpha,
                    PipelineKind::FxAdd => &self.pipeline_fx_add,
                    PipelineKind::Mesh => unreachable!("메쉬 배치는 위에서 그렸다"),
                });
                // submit 이 살아 있는 텍스처만 배치에 넣고, 프레임 도중에는 풀 수 없다.
                // 그래도 비어 있으면 흰색으로 — 프레임을 버리는 것보다 낫다.
                let entry = self.textures[batch.texture.index() as usize]
                    .as_ref()
                    .or(self.textures[0].as_ref())
                    .expect("흰색 텍스처는 풀지 않는다");
                pass.set_bind_group(1, &entry.bind_group, &[]);
                bound = Some((batch.kind, batch.texture));
            }
            // 정점 6개(쿼드 2삼각형) × 인스턴스 N개.
            pass.draw(0..6, batch.start..batch.start + batch.count);
        }
    }

    fn upload_texture(
        &mut self,
        desc: &TextureDesc<'_>,
        emissive: Option<&[u8]>,
        kind: Sampling,
    ) -> Result<TextureId, RenderError> {
        let entry = create_texture_entry(
            &TextureContext {
                device: &self.device,
                queue: &self.queue,
                layout: &self.texture_layout,
                sampler: match kind {
                    Sampling::Pixel => &self.sampler,
                    Sampling::Tiled => &self.tiled_sampler,
                    Sampling::Smooth => &self.smooth_sampler,
                },
                no_emissive: &self.no_emissive.1,
            },
            desc,
            emissive,
            kind != Sampling::Pixel,
        )?;

        let index = u32::try_from(self.textures.len())
            .map_err(|_| RenderError::TextureFailed(String::from("텍스처 수가 u32 를 넘음")))?;
        self.textures.push(Some(entry));
        Ok(TextureId::from_index(index))
    }

    fn release_texture(&mut self, texture: TextureId) -> Result<(), RenderError> {
        if self.frame.is_some() {
            return Err(RenderError::TextureFailed(String::from(
                "프레임 도중에는 텍스처를 풀 수 없음",
            )));
        }
        // 흰색은 단색 쿼드가 늘 쓴다 — 풀지 않는다. 자리는 None 으로 남겨 번호를 다시 쓰지 않는다.
        if texture != TextureId::WHITE
            && let Some(slot) = self.textures.get_mut(texture.index() as usize)
        {
            *slot = None;
        }
        Ok(())
    }
}

impl Renderer for WgpuRenderer {
    fn backend(&self) -> RenderBackend {
        self.info.backend
    }

    fn device_info(&self) -> &RenderDeviceInfo {
        &self.info
    }

    fn resize(&mut self, width: u32, height: u32) {
        // 최소화 시 0 이 들어온다. 0 크기 스왑체인은 만들 수 없다.
        if width == 0 || height == 0 {
            return;
        }
        if self.config.width == width && self.config.height == height {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.reconfigure();
    }

    fn begin_frame(&mut self) -> Result<FrameStatus, RenderError> {
        if self.frame.is_some() {
            return Err(RenderError::InvalidFrameState("이미 프레임이 열려 있음"));
        }

        let Some(surface_texture) = self.acquire()? else {
            return Ok(FrameStatus::Skipped);
        };

        let view = surface_texture
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("nexus-frame-encoder"),
            });

        self.frame = Some(Frame {
            surface_texture,
            view,
            encoder,
            clear: wgpu::Color::BLACK,
            view_proj: Mat4::IDENTITY,
            right: Vec3::X,
            up: Vec3::Y,
            layer: DrawLayer::default(),
            blend: QuadBlend::Normal,
            space: Space::default(),
            viewport: None,
            quads: Vec::new(),
            batches: Vec::new(),
            meshes: Vec::new(),
            joints: Vec::new(),
            lighting: None,
            ink: None,
            bloom: None,
            lights: Vec::new(),
            #[cfg(feature = "ui")]
            ui: None,
        });

        Ok(FrameStatus::Acquired)
    }

    fn load_texture(&mut self, desc: &TextureDesc<'_>) -> Result<TextureId, RenderError> {
        self.upload_texture(desc, None, Sampling::Pixel)
    }

    fn load_tiled_texture(&mut self, desc: &TextureDesc<'_>) -> Result<TextureId, RenderError> {
        self.upload_texture(desc, None, Sampling::Tiled)
    }

    fn load_smooth_texture(&mut self, desc: &TextureDesc<'_>) -> Result<TextureId, RenderError> {
        self.upload_texture(desc, None, Sampling::Smooth)
    }

    fn load_texture_emissive(
        &mut self,
        desc: &TextureDesc<'_>,
        emissive: &[u8],
    ) -> Result<TextureId, RenderError> {
        self.upload_texture(desc, Some(emissive), Sampling::Pixel)
    }

    fn unload_texture(&mut self, texture: TextureId) -> Result<(), RenderError> {
        self.release_texture(texture)
    }

    fn load_mesh(&mut self, desc: &MeshDesc<'_>) -> Result<MeshId, RenderError> {
        let gpu = mesh::upload(&self.device, desc)?;
        let index = u32::try_from(self.meshes.len())
            .map_err(|_| RenderError::MeshFailed(String::from("메쉬 수가 u32 를 넘음")))?;
        self.meshes.push(Some(gpu));
        Ok(MeshId::from_index(index))
    }

    fn set_joints(&mut self, joints: &[Mat4]) -> Result<(), RenderError> {
        let frame = self
            .frame
            .as_mut()
            .ok_or(RenderError::InvalidFrameState("프레임이 열려 있지 않음"))?;
        frame.joints.clear();
        frame.joints.extend_from_slice(joints);
        Ok(())
    }

    fn unload_mesh(&mut self, mesh: MeshId) -> Result<(), RenderError> {
        if self.frame.is_some() {
            return Err(RenderError::MeshFailed(String::from(
                "프레임 도중에는 메쉬를 풀 수 없음",
            )));
        }
        if let Some(slot) = self.meshes.get_mut(mesh.index() as usize) {
            *slot = None;
        }
        Ok(())
    }

    fn submit(&mut self, command: RenderCommand) -> Result<(), RenderError> {
        // frame 을 빌리기 전에 읽어 둔다 — 아래에서 self 를 다시 빌릴 수 없다.
        let textures = &self.textures;
        let alive = |t: TextureId| {
            textures
                .get(t.index() as usize)
                .is_some_and(Option::is_some)
        };
        let meshes = &self.meshes;
        let mesh_alive = |m: MeshId| meshes.get(m.index() as usize).is_some_and(Option::is_some);
        let frame = self
            .frame
            .as_mut()
            .ok_or(RenderError::InvalidFrameState("프레임이 열려 있지 않음"))?;

        match command {
            RenderCommand::Clear { color } => {
                let [r, g, b, a] = linear_rgba(color);
                frame.clear = wgpu::Color {
                    r: f64::from(r),
                    g: f64::from(g),
                    b: f64::from(b),
                    a: f64::from(a),
                };
            }
            RenderCommand::SetViewport {
                x,
                y,
                width,
                height,
            } => {
                frame.viewport = Some(ViewportRect {
                    x,
                    y,
                    width,
                    height,
                });
            }
            RenderCommand::SetLayer(layer) => {
                frame.layer = layer;
            }
            RenderCommand::SetBlend(blend) => {
                frame.blend = blend;
            }
            RenderCommand::SetInk(ink) => {
                frame.ink = Some(ink);
            }
            RenderCommand::SetBloom(bloom) => {
                frame.bloom = Some(bloom);
            }
            RenderCommand::SetLighting(lighting) => {
                frame.lighting = Some(lighting);
            }
            RenderCommand::AddLight(light) => {
                if frame.lights.len() < MAX_LIGHTS {
                    frame.lights.push(light);
                }
            }
            RenderCommand::SetSpace(space) => {
                frame.space = space;
            }
            RenderCommand::SetCamera {
                view_proj,
                right,
                up,
            } => {
                frame.view_proj = view_proj;
                frame.right = right;
                frame.up = up;
            }
            RenderCommand::DrawRect {
                center,
                size,
                rotation,
                z,
                depth_bias,
                color,
                uv,
                texture,
            } => {
                // 없는 텍스처는 흰색으로 떨어뜨린다 — 스프라이트와 같은 이유(아래 참고).
                let texture = if alive(texture) {
                    texture
                } else {
                    TextureId::WHITE
                };
                let (o, s) = frame.space.depth_span(frame.layer);
                let span = [o, s];
                let uv = flip_v_for(frame.space, uv);
                let (kind, lit) = frame.quad_kind(PipelineKind::Blend);
                frame.push(
                    kind,
                    texture,
                    QuadInstance {
                        center: center.to_array(),
                        size: size.to_array(),
                        z,
                        rotation,
                        color: linear_rgba(color),
                        uv_min: uv.min.to_array(),
                        uv_max: uv.max.to_array(),
                        depth_bias,
                        billboard: 0.0,
                        anchor: 0.0,
                        depth_span: span,
                        lit,
                    },
                );
            }
            RenderCommand::DrawSprite {
                pos,
                size,
                anchor,
                depth_bias,
                uv,
                texture,
                tint,
            } => {
                // 없는 텍스처는 흰색으로 떨어뜨린다. 프레임 도중이라 오류를 반환할 수 없고,
                // 화면이 통째로 사라지는 것보다 단색으로 눈에 띄는 편이 낫다.
                let texture = if alive(texture) {
                    texture
                } else {
                    TextureId::WHITE
                };
                let (o, s) = frame.space.depth_span(frame.layer);
                let span = [o, s];
                let uv = flip_v_for(frame.space, uv);
                let (kind, lit) = frame.quad_kind(PipelineKind::Cutout);
                frame.push(
                    kind,
                    texture,
                    QuadInstance {
                        center: [pos.x, pos.y],
                        size: size.to_array(),
                        z: pos.z,
                        // 빌보드는 화면에 대해 항상 똑바로 선다.
                        rotation: 0.0,
                        color: linear_rgba(tint),
                        uv_min: uv.min.to_array(),
                        uv_max: uv.max.to_array(),
                        depth_bias,
                        billboard: 1.0,
                        anchor: anchor.offset(),
                        depth_span: span,
                        lit,
                    },
                );
            }
            RenderCommand::DrawMesh {
                mesh,
                transform,
                tint,
                joints,
                dye,
            } => {
                // 푼(없는) 메쉬는 그리지 않는다 — 텍스처처럼 대신 그릴 것이 없다.
                // 화면 좌표(HUD)에는 메쉬를 그리지 않는다.
                if mesh_alive(mesh) {
                    let single = meshes[mesh.index() as usize]
                        .as_ref()
                        .is_some_and(mesh::GpuMesh::is_single);
                    // 화면 좌표(UI 미리보기) 메쉬는 HUD 보다 앞의 자기 구간에서 실제 깊이로 가린다
                    let screen = frame.space.is_screen();
                    let (o, s) = if screen {
                        SCREEN_MESH_DEPTH
                    } else {
                        frame.space.depth_span(frame.layer)
                    };
                    let lit = frame.lit();
                    frame.push_mesh(
                        mesh::MeshDraw {
                            mesh: mesh.index(),
                            transform,
                            tint: linear_rgba(tint),
                            dye: linear_rgba(dye),
                            span: [o, s],
                            lit,
                            joints,
                            screen,
                        },
                        single,
                    );
                }
            }
        }

        Ok(())
    }

    fn end_frame(&mut self) -> Result<(), RenderError> {
        let mut frame = self
            .frame
            .take()
            .ok_or(RenderError::InvalidFrameState("프레임이 열려 있지 않음"))?;

        self.last_quad_count = frame.quads.len();

        // ── GPU 로 올리기 ────────────────────────────────────────────────────
        let camera = CameraUniform {
            view_proj: frame.view_proj.to_cols_array_2d(),
            right: frame.right.extend(0.0).to_array(),
            up: frame.up.extend(0.0).to_array(),
        };
        self.queue
            .write_buffer(&self.camera_buffer, 0, bytemuck::bytes_of(&camera));

        // HUD 용 정사영 — 기준은 창 전체가 아니라 **뷰포트**다 (에디터에서는 패널 사이 영역).
        // y 는 아래로 증가하고(좌상단 원점), 빌보드 축도 화면 축으로 바꾼다.
        let (vw, vh) = frame
            .viewport
            .map_or((self.config.width as f32, self.config.height as f32), |r| {
                (r.width as f32, r.height as f32)
            });
        let screen = CameraUniform {
            // 카메라와 같은 규약(NDC Y-up · 깊이 0..1)을 쓰되, 위아래를 뒤집어 좌상단 원점으로 만든다.
            view_proj: nexus_core::glam::camera::rh::proj::directx::orthographic(
                0.0,
                vw.max(1.0),
                vh.max(1.0),
                0.0,
                -1.0,
                1.0,
            )
            .to_cols_array_2d(),
            right: Vec3::X.extend(0.0).to_array(),
            up: Vec3::NEG_Y.extend(0.0).to_array(),
        };
        self.queue
            .write_buffer(&self.screen_buffer, 0, bytemuck::bytes_of(&screen));
        let post = frame.ink.is_some() || frame.bloom.is_some();
        let lighting = LightingUniform::new(frame.lighting, &frame.lights, post);
        self.queue
            .write_buffer(&self.lighting_buffer, 0, bytemuck::bytes_of(&lighting));

        if !frame.quads.is_empty() {
            self.ensure_instance_capacity(frame.quads.len());
            self.queue
                .write_buffer(&self.instance_buffer, 0, bytemuck::cast_slice(&frame.quads));
        }

        // ── 스킨 관절 묶음 ───────────────────────────────────────────────────
        if !frame.joints.is_empty() {
            if frame.joints.len() > self.joints_capacity {
                let mut cap = self.joints_capacity.max(1);
                while cap < frame.joints.len() {
                    cap *= 2;
                }
                let (buffer, group) = joints_storage(&self.device, &self.joints_layout, cap);
                self.joints_buffer = buffer;
                self.joints_bind_group = group;
                self.joints_capacity = cap;
            }
            let cols: Vec<[[f32; 4]; 4]> =
                frame.joints.iter().map(Mat4::to_cols_array_2d).collect();
            self.queue
                .write_buffer(&self.joints_buffer, 0, bytemuck::cast_slice(&cols));
        }

        // ── 메쉬 조각 인스턴스 ───────────────────────────────────────────────
        // 외곽선 두께: 화면 1픽셀이 몇 m 인가 — 정사영의 첫 행 길이가 1m 당 NDC 폭이다.
        let row0 = Vec3::new(
            frame.view_proj.x_axis.x,
            frame.view_proj.y_axis.x,
            frame.view_proj.z_axis.x,
        );
        let px_per_m = row0.length() * vw * 0.5;
        let outline_m = if px_per_m > 0.0 {
            OUTLINE_PX / px_per_m
        } else {
            0.0
        };
        // 메쉬마다 (조각, 그리는 법, 인스턴스 번호)
        let mut mesh_plans: Vec<Vec<(usize, mesh::Pass, u32)>> =
            Vec::with_capacity(frame.meshes.len());
        let mut mesh_instances: Vec<mesh::MeshInstance> = Vec::new();
        for draw in &frame.meshes {
            let Some(Some(gpu)) = self.meshes.get(draw.mesh as usize) else {
                mesh_plans.push(Vec::new());
                continue;
            };
            let parts = gpu.parts();
            let first = mesh_instances.len();
            mesh_instances.extend(
                parts
                    .iter()
                    .map(|p| mesh::instance(draw, p, outline_m, linear_rgba)),
            );
            mesh_plans.push(
                mesh::plan(parts)
                    .into_iter()
                    .map(|(i, pass)| (i, pass, (first + i) as u32))
                    .collect(),
            );
        }
        self.last_draw_calls = (frame.batches.iter())
            .map(|b| match b.kind {
                PipelineKind::Mesh => mesh_plans[b.start as usize].len(),
                _ => 1,
            })
            .sum();
        if !mesh_instances.is_empty() {
            if mesh_instances.len() > self.mesh_instance_capacity {
                let mut cap = self.mesh_instance_capacity.max(1);
                while cap < mesh_instances.len() {
                    cap *= 2;
                }
                self.mesh_instance_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("nexus-mesh-instances"),
                    size: (cap * core::mem::size_of::<mesh::MeshInstance>()) as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.mesh_instance_capacity = cap;
            }
            self.queue.write_buffer(
                &self.mesh_instance_buffer,
                0,
                bytemuck::cast_slice(&mesh_instances),
            );
        }

        let full = ViewportRect {
            x: 0,
            y: 0,
            width: self.config.width,
            height: self.config.height,
        };
        let target_rect = frame
            .viewport
            .unwrap_or(full)
            .clamped(self.config.width, self.config.height);
        // 렌더 배율 — 1 미만이면 축소 대상에 그리고 아래에서 늘여 붙인다.
        // 잉크 외곽선도 깊이를 읽어야 해서 화면 밖에 그린다 (배율 1 이면 같은 크기).
        let inked = post && !target_rect.is_empty();
        let scale_now = if self.render_scale < 0.999 {
            self.render_scale
        } else {
            1.0
        };
        let scaled = (scale_now < 1.0 || inked) && !target_rect.is_empty();
        let draw_rect = if scaled {
            let w = scale::scaled(target_rect.width, scale_now);
            let h = scale::scaled(target_rect.height, scale_now);
            self.downscale.ensure(&self.device, w, h);
            ViewportRect {
                x: 0,
                y: 0,
                width: w,
                height: h,
            }
        } else {
            target_rect
        };

        let scene = Batches {
            batches: &frame.batches,
            meshes: &frame.meshes,
            plans: &mesh_plans,
            quads: frame.quads.len(),
        };

        {
            let (color_view, depth_view) = match (scaled, self.downscale.views()) {
                (true, Some((color, depth))) => (color, depth),
                _ => (&frame.view, &self.depth_view),
            };
            let mut pass = frame
                .encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("nexus-main-pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: color_view,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(frame.clear),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: depth_view,
                        depth_ops: Some(wgpu::Operations {
                            // LessEqual 비교이므로 "가장 먼" 값인 1.0 으로 초기화한다.
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });

            let rect = draw_rect;

            let nothing = frame.quads.is_empty() && mesh_instances.is_empty();
            if !nothing && !rect.is_empty() {
                // 씬은 뷰포트 사각형 안에만 그린다. 카메라 투영은 이 사각형의 종횡비 기준이다.
                pass.set_viewport(
                    rect.x as f32,
                    rect.y as f32,
                    rect.width as f32,
                    rect.height as f32,
                    0.0,
                    1.0,
                );
                pass.set_scissor_rect(rect.x, rect.y, rect.width, rect.height);

                self.draw_batches(&mut pass, &scene, |space| !scaled || !space.is_screen());
            }
        }

        // ── 번짐: 빛나는 픽셀만 4분의 1 에서 흐린다 ───────────────────────
        if scaled && frame.bloom.is_some() {
            self.downscale.bloom(&self.queue, &mut frame.encoder);
        }

        // ── 렌더 배율: 축소해 그린 장면을 뷰포트에 늘여 붙인다 ──────────────
        if scaled {
            let mut pass = frame
                .encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("nexus-upscale-pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &frame.view,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(frame.clear),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
            pass.set_viewport(
                target_rect.x as f32,
                target_rect.y as f32,
                target_rect.width as f32,
                target_rect.height as f32,
                0.0,
                1.0,
            );
            pass.set_scissor_rect(
                target_rect.x,
                target_rect.y,
                target_rect.width,
                target_rect.height,
            );
            let compose = self
                .downscale
                .size()
                .filter(|_| inked)
                .map(|size| ink_uniform(frame.ink.as_ref(), frame.bloom, size, scale_now));
            self.downscale
                .draw(&self.queue, &mut pass, compose.as_ref());
        }

        // ── 화면 공간(HUD): 합성 뒤에 원래 해상도로 ─────────────────────────
        // 장면과 같이 그리면 렌더 배율에 흐려지고, 잉크 선과 번짐이 글자 위에 덧씌워진다.
        if scaled && frame.batches.iter().any(|b| b.space.is_screen()) {
            let mut pass = frame
                .encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("nexus-screen-pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &frame.view,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.depth_view,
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
            pass.set_viewport(
                target_rect.x as f32,
                target_rect.y as f32,
                target_rect.width as f32,
                target_rect.height as f32,
                0.0,
                1.0,
            );
            pass.set_scissor_rect(
                target_rect.x,
                target_rect.y,
                target_rect.width,
                target_rect.height,
            );
            self.draw_batches(&mut pass, &scene, Space::is_screen);
        }

        // ── UI 합성 (에디터) ─────────────────────────────────────────────────
        #[cfg(feature = "ui")]
        let prepared = match frame.ui.take() {
            Some(ui_frame) => self.ui.paint(
                &self.device,
                &self.queue,
                &mut frame.encoder,
                &frame.view,
                [self.config.width, self.config.height],
                ui_frame,
            ),
            None => Vec::new(),
        };
        #[cfg(not(feature = "ui"))]
        let prepared: Vec<wgpu::CommandBuffer> = Vec::new();

        // ── 캡처 (present 전에 복사 명령을 기록해야 한다) ────────────────────
        let pending = if self.capture_requested {
            self.capture_requested = false;
            match capture::record(
                &self.device,
                &mut frame.encoder,
                &frame.surface_texture.texture,
                self.config.format,
            ) {
                Ok(p) => Some(p),
                Err(e) => {
                    self.capture_result = Some(Err(e));
                    None
                }
            }
        } else {
            None
        };

        // UI 준비 단계의 커맨드 버퍼가 메인 인코더보다 먼저 실행돼야 한다.
        self.queue.submit(
            prepared
                .into_iter()
                .chain(core::iter::once(frame.encoder.finish())),
        );
        // wgpu 30 부터 present 는 Queue 의 메서드다 (SurfaceTexture::present 아님).
        self.queue.present(frame.surface_texture);

        if let Some(p) = pending {
            self.capture_result = Some(p.finish(&self.device));
        }

        Ok(())
    }

    fn request_capture(&mut self) -> Result<(), RenderError> {
        if !self.capture_supported {
            return Err(RenderError::FrameFailed(format!(
                "이 서피스는 화면 캡처를 지원하지 않음 (포맷 {:?})",
                self.config.format
            )));
        }
        self.capture_requested = true;
        Ok(())
    }

    fn take_capture(&mut self) -> Option<Result<Capture, RenderError>> {
        self.capture_result.take()
    }
}

fn create_depth_view(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("nexus-depth"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: DEPTH_FORMAT,
        // 잉크 패스가 읽는다 (scale.rs)
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

/// 합성 패스 유니폼 — 잉크(없으면 선 없음)와 번짐(없으면 0). `size` 는 화면 밖 대상 크기(렌더 픽셀), `scale` 은 렌더 배율.
fn ink_uniform(
    ink: Option<&nexus_render::Ink>,
    bloom: Option<nexus_render::Bloom>,
    size: (u32, u32),
    scale: f32,
) -> scale::InkUniform {
    let (overlay, object, ground, backdrop) = (
        DrawLayer::Overlay.depth_range(),
        DrawLayer::Object.depth_range(),
        DrawLayer::Ground.depth_range(),
        DrawLayer::Backdrop.depth_range(),
    );
    let glow = bloom.map_or(0.0, |b| b.strength.clamp(0.0, 4.0));
    let mut u = scale::InkUniform {
        // 잉크가 없으면 선 진하기 0 — 셰이더가 번짐·채도만 하고 끝낸다
        params: [1.0, 1.0, 0.0, 1.0],
        proj: [0.1, 100.0, 1.0, 1.0],
        fade: [50.0, 100.0, size.0 as f32, size.1 as f32],
        spans: [overlay.0, overlay.1, object.0, object.1],
        spans2: [ground.0, ground.1, backdrop.0, 0.0],
        up: [0.0, 0.0, 1.0, glow],
        ..scale::InkUniform::default()
    };
    let Some(ink) = ink else {
        return u;
    };
    let [r, g, b, _] = linear_rgba([ink.color[0], ink.color[1], ink.color[2], 1.0]);
    // 선 굵기(화면 픽셀) → 표본 간격(렌더 픽셀). 선은 앞 물체 쪽에 간격만큼 앉는다.
    let offset = (ink.width * scale).round().max(1.0);
    let near = ink.near.max(1e-4);
    u.color = [r, g, b, 1.0];
    u.params = [
        offset,
        ink.silhouette.max(1e-4),
        ink.crease_deg.clamp(1.0, 179.0).to_radians().cos(),
        ink.saturation.clamp(0.0, 3.0),
    ];
    u.proj = [
        near,
        ink.far.max(near * 2.0),
        ink.half_fov_y.tan(),
        size.0 as f32 / size.1.max(1) as f32,
    ];
    u.fade = [
        ink.fade_start,
        ink.fade_end.max(ink.fade_start + 1e-3),
        size.0 as f32,
        size.1 as f32,
    ];
    u.eye = [ink.eye.x, ink.eye.y, ink.eye.z, ink.wobble.clamp(0.0, 1.0)];
    u.right = [
        ink.right.x,
        ink.right.y,
        ink.right.z,
        ink.inner.clamp(0.0, 1.0),
    ];
    u.up = [ink.up.x, ink.up.y, ink.up.z, glow];
    u
}

fn map_backend(backend: wgpu::Backend) -> RenderBackend {
    match backend {
        wgpu::Backend::Vulkan => RenderBackend::Vulkan,
        wgpu::Backend::Dx12 => RenderBackend::Dx12,
        wgpu::Backend::Metal => RenderBackend::Metal,
        wgpu::Backend::Gl => RenderBackend::Gl,
        _ => RenderBackend::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 셰이더는 실행할 때 파이프라인을 만들며 컴파일된다 — 창 없이도 문법·검증 오류를 잡는다.
    #[test]
    fn quad_shader_parses_and_validates() {
        use wgpu::naga;
        let module = naga::front::wgsl::parse_str(include_str!("quad.wgsl")).expect("WGSL 문법");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .expect("WGSL 검증");
    }

    #[test]
    fn lighting_is_off_without_set_lighting_and_caps_lights() {
        let off = LightingUniform::new(None, &[], false);
        assert_eq!(off.ambient[3], 0.0, "조명을 켜지 않은 프레임은 꺼짐");
        let light = PointLight {
            pos: Vec3::ZERO,
            color: [1.0; 3],
            radius: 2.0,
            intensity: 0.5,
            baked: false,
        };
        let baked = PointLight {
            baked: true,
            ..light
        };
        let on = LightingUniform::new(
            Some(Lighting {
                ambient: [0.5; 3],
                steps: 4,
                dither: true,
                ground: None,
                fog: None,
                cel: None,
            }),
            // 구운 빛을 앞에 줘도 굽지 않은 빛이 앞으로 간다
            &[baked, light, light],
            false,
        );
        assert_eq!(on.ground[3], 0.0, "반구 주변광은 켜야 켜진다");
        assert_eq!(on.fog[3], 0.0);
        assert_eq!(on.lights[2].color[3], 1.0, "구운 빛은 뒤로");
        assert_eq!(on.lights[0].color[3], 0.0);
        let hemi = LightingUniform::new(
            Some(Lighting {
                ambient: [1.0; 3],
                steps: 0,
                dither: false,
                ground: Some([0.0; 3]),
                fog: Some(nexus_render::Fog {
                    color: [1.0; 3],
                    start: 30.0,
                    end: 10.0,
                }),
                cel: None,
            }),
            &[],
            true,
        );
        assert_eq!(hemi.ground[3], 1.0);
        assert_eq!(hemi.cel_shade[3], 1.0, "합성 패스 표시");
        assert_eq!(on.cel_shade[3], 0.0);
        assert_eq!(hemi.fog[3], 1.0);
        assert!(hemi.fog_range[1] > hemi.fog_range[0], "끝이 시작보다 뒤");
        assert_eq!(on.ambient[3], 1.0);
        assert_eq!(on.params, [4.0, 3.0, 1.0, 2.0], "w = 굽지 않은 빛 수");
        assert!((on.lights[0].color[0] - 0.5).abs() < 1e-6, "흰색 × 세기");
        assert!(
            on.ambient[0] < 0.5,
            "주변광은 선형으로 — sRGB 0.5 는 선형 0.21"
        );
    }

    #[test]
    fn srgb_endpoints_are_preserved() {
        assert!(srgb_to_linear(0.0).abs() < 1e-6);
        assert!((srgb_to_linear(1.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn srgb_mid_gray_is_darker_in_linear() {
        // sRGB 0.5 ≈ 선형 0.214 — 이 변환이 빠지면 화면이 전체적으로 밝게 뜬다
        assert!((srgb_to_linear(0.5) - 0.214).abs() < 1e-3);
    }

    #[test]
    fn alpha_is_not_converted() {
        let c = linear_rgba([0.5, 0.5, 0.5, 0.5]);
        assert!((c[3] - 0.5).abs() < 1e-6, "알파는 이미 선형이다");
    }

    #[test]
    fn viewport_is_clamped_to_surface() {
        let r = ViewportRect {
            x: 1000,
            y: 50,
            width: 500,
            height: 900,
        }
        .clamped(1280, 720);
        assert_eq!((r.x, r.y, r.width, r.height), (1000, 50, 280, 670));

        let outside = ViewportRect {
            x: 2000,
            y: 0,
            width: 10,
            height: 10,
        }
        .clamped(1280, 720);
        assert!(outside.is_empty());
    }
}
