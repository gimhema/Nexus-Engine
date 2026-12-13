//! 3D 렌더러 — egui-wgpu 콜백으로 모델을 그린다.
//!
//! `prepare` 에서 화면 밖 텍스처(4x MSAA + 깊이)에 그리고, `paint` 에서 egui 렌더 패스에
//! 그 결과를 사각형으로 옮긴다. egui 패스에는 깊이 버퍼가 없어서 이렇게 나눈다.
//!
//! 그리는 순서: 격자 → 불투명·알파 마스크 → 외곽선(뒷면을 법선 방향으로 부풀림) →
//! 반투명(먼 것부터) → 뼈대선.
//!
//! - 그리기마다 동적 오프셋 유니폼(모델 행렬·관절 시작 번호·스킨 여부), 관절 행렬은 스토리지 버퍼 하나.
//! - 재질마다 유니폼 + 텍스처 4장(기본색·노멀·그늘·발광) 바인드 그룹.
//! - 셰이딩: 조명(기본) · 툰(MToon 식 명암 경계·그늘색·림) · 조명 없음.
//! - 텍스처는 밉맵을 CPU 에서 만들어 올린다. 한 그림을 sRGB(색)·선형(노멀) 두 방식으로 본다.
//! - 모프는 가중치가 바뀐 메시만 정점을 다시 계산해 올린다.

use std::sync::Arc;

use eframe::egui;
use eframe::egui_wgpu::{self, CallbackResources, CallbackTrait, ScreenDescriptor, wgpu};
use glam::{Mat4, Vec3};
use wgpu::util::DeviceExt;

use crate::model3d::{AlphaMode, Material, Model, OutlineMode, Vertex};

const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const ND: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;
const SAMPLES: u32 = 4;

const SHADER: &str = r"
struct U {
    view_proj: mat4x4<f32>,
    light: vec4<f32>,
    eye: vec4<f32>,
    viewport: vec4<f32>,
    hair_shadow: vec4<f32>,
    cam_fwd: vec4<f32>,
};
struct D { model: mat4x4<f32>, joint_base: u32, skinned: u32, p0: u32, p1: u32 };
struct M {
    base: vec4<f32>, emissive: vec4<f32>, shade: vec4<f32>, rim: vec4<f32>,
    outline: vec4<f32>, hair_shine: vec4<f32>, params: vec4<f32>, extra: vec4<f32>, flags: vec4<u32>,
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var<uniform> d: D;
@group(0) @binding(2) var<storage, read> joint_mats: array<mat4x4<f32>>;
@group(1) @binding(0) var t_base: texture_2d<f32>;
@group(1) @binding(1) var t_normal: texture_2d<f32>;
@group(1) @binding(2) var t_shade: texture_2d<f32>;
@group(1) @binding(3) var t_emissive: texture_2d<f32>;
@group(1) @binding(4) var samp: sampler;
@group(1) @binding(5) var<uniform> m: M;

struct VIn {
    @location(0) pos: vec3<f32>, @location(1) normal: vec3<f32>, @location(2) tangent: vec4<f32>,
    @location(3) uv: vec2<f32>, @location(4) color: vec4<f32>,
    @location(5) joints: vec4<u32>, @location(6) weights: vec4<f32>,
};
struct VOut {
    @builtin(position) clip: vec4<f32>, @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>, @location(2) tangent: vec4<f32>,
    @location(3) uv: vec2<f32>, @location(4) color: vec4<f32>,
    @location(5) head_dir: vec2<f32>,
};
struct FOut {
    @location(0) color: vec4<f32>,
    @location(1) nd: vec4<f32>,
};

fn skin(v: VIn) -> mat4x4<f32> {
    if (d.skinned == 1u) {
        let b = d.joint_base;
        return joint_mats[b + v.joints.x] * v.weights.x + joint_mats[b + v.joints.y] * v.weights.y
             + joint_mats[b + v.joints.z] * v.weights.z + joint_mats[b + v.joints.w] * v.weights.w;
    }
    return d.model;
}

@vertex fn vs(v: VIn) -> VOut {
    let mm = skin(v);
    let w = mm * vec4<f32>(v.pos, 1.0);
    let l_xz = normalize(vec2<f32>(u.light.x, u.light.z) + vec2<f32>(1e-5, 0.0));
    let hr = normalize((mm * vec4<f32>(1.0, 0.0, 0.0, 0.0)).xyz + vec3<f32>(1e-6));
    let hf = normalize((mm * vec4<f32>(0.0, 0.0, 1.0, 0.0)).xyz + vec3<f32>(1e-6));
    var o: VOut;
    o.clip = u.view_proj * w;
    o.world = w.xyz;
    o.normal = (mm * vec4<f32>(v.normal, 0.0)).xyz;
    o.tangent = vec4<f32>((mm * vec4<f32>(v.tangent.xyz, 0.0)).xyz, v.tangent.w);
    o.uv = v.uv;
    o.color = v.color;
    o.head_dir = vec2<f32>(dot(normalize(hr.xz + vec2<f32>(1e-5, 0.0)), l_xz), dot(normalize(hf.xz + vec2<f32>(1e-5, 0.0)), l_xz));
    return o;
}

// 앞머리 실시간 스텐실 그림자 — 빛 반대(아래·옆)로 1cm 남짓 이동시켜 얼굴(stencil=1) 위에만 투사한다.
@vertex fn vs_hair_shadow(v: VIn) -> VOut {
    let mm = skin(v);
    let l = normalize(u.light.xyz);
    let shift = normalize(vec3<f32>(-l.x * 0.50, -1.0, 0.0)) * 0.011;
    let w = mm * vec4<f32>(v.pos, 1.0) + vec4<f32>(shift, 0.0);
    var o: VOut;
    o.clip = u.view_proj * w;
    o.world = w.xyz;
    o.normal = vec3<f32>(0.0, 0.0, 1.0);
    o.tangent = vec4<f32>(0.0);
    o.uv = v.uv;
    o.color = v.color;
    o.head_dir = vec2<f32>(0.0);
    return o;
}

// 외곽선 — 뒷면만 그리면서 법선 방향으로 부풀린다.
// flags.z: 0 없음 · 1 월드(미터) · 2 화면(높이 비율). 툰 재질이 아니면 viewport.z 두께(월드)를 쓴다.
@vertex fn vs_outline(v: VIn) -> VOut {
    let mm = skin(v);
    var w = mm * vec4<f32>(v.pos, 1.0);
    let n = normalize((mm * vec4<f32>(v.normal, 0.0)).xyz + vec3<f32>(1e-6));
    var mode = m.flags.z;
    var width = m.outline.w;
    if (m.flags.x == 0u) { mode = 1u; width = u.viewport.z; }
    if (m.extra.x > 0.0) {
        let fade = smoothstep(m.extra.x, min(m.extra.x + 0.35, 1.0), v.uv.y);
        width = width * fade;
    }
    var o: VOut;
    if (width <= 1e-6) {
        o.clip = vec4<f32>(0.0, 0.0, 2.0, 1.0);
        o.world = w.xyz;
        o.normal = n;
        o.tangent = vec4<f32>(0.0);
        o.uv = v.uv;
        o.color = v.color;
        o.head_dir = vec2<f32>(0.0);
        return o;
    }
    if (mode == 1u) {
        w = vec4<f32>(w.xyz + n * width, 1.0);
        o.clip = u.view_proj * w;
    } else {
        o.clip = u.view_proj * w;
        let cn = (u.view_proj * vec4<f32>(n, 0.0)).xy;
        let dir = normalize(cn + vec2<f32>(1e-6));
        let aspect = u.viewport.y / max(u.viewport.x, 1.0);
        o.clip = vec4<f32>(o.clip.xy + dir * vec2<f32>(aspect, 1.0) * width * 2.0 * o.clip.w, o.clip.zw);
    }
    o.world = w.xyz;
    o.normal = n;
    o.tangent = vec4<f32>(0.0);
    o.uv = v.uv;
    o.color = v.color;
    o.head_dir = vec2<f32>(0.0);
    return o;
}

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

fn base_color(i: VOut) -> vec4<f32> {
    let c = m.base * i.color * textureSample(t_base, samp, i.uv);
    if (m.emissive.w >= 0.0 && c.a < m.emissive.w) { discard; }
    return c;
}

fn out_alpha(a: f32) -> f32 { return select(1.0, a, m.params.w > 0.5); }

@fragment fn fs(i: VOut, @builtin(front_facing) front: bool) -> FOut {
    let base = base_color(i);
    // 법선 0 = 격자·뼈대선: 색 그대로.
    if (length(i.normal) < 0.01) {
        return FOut(
            vec4<f32>(to_srgb(clamp(base.rgb, vec3<f32>(0.0), vec3<f32>(1.0))), out_alpha(base.a)),
            vec4<f32>(0.0, 0.0, 0.0, 1000.0),
        );
    }
    var n = normalize(i.normal);
    if (!front) { n = -n; }
    if (m.flags.w == 1u && length(i.tangent.xyz) > 0.01) {
        var tn = textureSample(t_normal, samp, i.uv).xyz * 2.0 - 1.0;
        tn = vec3<f32>(tn.xy * m.params.y, tn.z);
        let t = normalize(i.tangent.xyz - n * dot(n, i.tangent.xyz));
        let b = cross(n, t) * i.tangent.w;
        n = normalize(t * tn.x + b * tn.y + n * tn.z);
    }
    let l = normalize(u.light.xyz);
    let ndl = dot(n, l);
    let emis = m.emissive.rgb * textureSample(t_emissive, samp, i.uv).rgb;
    let mode = u32(u.eye.w + 0.5);
    var col: vec3<f32>;
    if (mode == 2u || m.flags.y == 1u) {
        col = base.rgb;
    } else if (mode == 1u) {
        var shade = base.rgb * vec3<f32>(0.62, 0.56, 0.72);
        var toony = 0.9;
        var shift = 0.0;
        var rim = vec3<f32>(0.0);
        var rim_pow = 5.0;
        if (m.flags.x == 1u) {
            if (m.extra.y > 0.5) {
                shade = m.shade.rgb;
            } else {
                shade = m.shade.rgb * textureSample(t_shade, samp, i.uv).rgb;
            }
            toony = m.shade.w;
            shift = m.params.x;
            rim = m.rim.rgb;
            rim_pow = m.rim.w;
        }
        var t: f32;
        if (m.extra.y > 0.5) {
            // 2D SDF 얼굴 그림자 맵 — 정면·3/4뿐 아니라 측면(E/W)에서도 카메라 쪽 볼이 어둡게 꺾이지 않도록 측면광 바이어스 적용.
            let flip = select(1.0 - i.uv.x, i.uv.x, i.head_dir.x >= 0.0);
            let sdf = textureSample(t_shade, samp, vec2<f32>(flip, i.uv.y)).r;
            let front_bias = max(i.head_dir.y, abs(i.head_dir.x) * 0.58);
            let ang_t = 1.0 - (front_bias * 0.5 + 0.5);
            let thresh = clamp(ang_t + shift * 0.45, 0.0, 1.0);
            t = smoothstep(thresh - 0.04, thresh + 0.04, sdf);
        } else {
            let lo = -1.0 + toony;
            let hi = 1.0 - toony;
            t = clamp((ndl + shift - lo) / max(hi - lo, 1e-3), 0.0, 1.0);
        }
        col = mix(shade, base.rgb, t);
        let v = normalize(u.eye.xyz - i.world);
        col += rim * pow(clamp(1.0 - dot(n, v), 0.0, 1.0), max(rim_pow, 1e-3));
        if (m.hair_shine.w > 0.0) {
            let h = normalize(l + v);
            let ty = normalize(vec3<f32>(0.0, 1.0, 0.0) - n * n.y + vec3<f32>(0.0, 1e-5, 0.0));
            let th = dot(ty, h);
            // 선명한 애니 일러스트 지그재그 엔젤링 — 360° 전 방향(정면·측면·뒷모습)에서 균일한 광택 띠 형성
            let ang = atan2(n.x, n.z);
            let tooth = sin(ang * 14.0) * 0.58 + sin(ang * 27.0 + 1.1) * 0.28 + sin(ang * 7.0 - 0.5) * 0.14;
            let th_s = clamp(th + tooth * 0.068, -1.0, 1.0);
            let sin_th = sqrt(max(1.0 - th_s * th_s, 0.0));
            let band = pow(sin_th, max(m.hair_shine.w, 1.0));
            let elev = smoothstep(0.04, 0.22, n.y) * smoothstep(0.76, 0.34, n.y);
            // 또렷한 2단 셀 셰이딩 엔젤링 하이라이트
            let ring1 = smoothstep(0.42, 0.50, band) * elev;
            let ring2 = smoothstep(0.72, 0.80, band) * elev;
            let groove = sin(ang * 18.0 + sin(ang * 5.0) * 0.7) * 0.5 + 0.5;
            let strand_shade = mix(0.96, 1.03, smoothstep(0.25, 0.75, groove));
            col = col * strand_shade + m.hair_shine.rgb * (ring1 * 0.64 + ring2 * 0.52) * (0.62 + 0.38 * t);
        }
    } else {
        let sky = mix(0.18, 0.35, n.y * 0.5 + 0.5);
        col = base.rgb * (sky + 0.65 * max(ndl, 0.0));
    }
    col += emis;
    let lin_depth = dot(i.world, u.cam_fwd.xyz) - u.cam_fwd.w;
    return FOut(
        vec4<f32>(to_srgb(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0))), out_alpha(base.a)),
        vec4<f32>(n, lin_depth),
    );
}

@fragment fn fs_outline(i: VOut) -> FOut {
    let base = base_color(i);
    var c = base.rgb * 0.22;
    if (m.flags.x == 1u) { c = m.outline.rgb; }
    return FOut(vec4<f32>(to_srgb(clamp(c, vec3<f32>(0.0), vec3<f32>(1.0))), 1.0), vec4<f32>(0.0));
}

@fragment fn fs_hair_shadow(i: VOut) -> FOut {
    let c = u.hair_shadow;
    if (c.a <= 0.005) { discard; }
    return FOut(vec4<f32>(to_srgb(clamp(c.rgb, vec3<f32>(0.0), vec3<f32>(1.0))), c.a), vec4<f32>(0.0));
}

// 앞머리 뒤에 가려진 눈썹·속눈썹을 은은하게 비쳐 그린다 (정면·측면에서만, 뒤통수에서는 버린다).
@fragment fn fs_over_hair(i: VOut, @builtin(front_facing) front: bool) -> FOut {
    let n = normalize(i.normal);
    let v = normalize(u.eye.xyz - i.world);
    if (!front || dot(n, v) < 0.2) { discard; }
    let base = base_color(i);
    let a = base.a * m.params.z;
    if (a <= 0.005) { discard; }
    return FOut(vec4<f32>(to_srgb(clamp(base.rgb, vec3<f32>(0.0), vec3<f32>(1.0))), a), vec4<f32>(0.0));
}
";

const BLIT: &str = r"
struct BlitU { texel: vec2<f32>, crease: f32, pad: f32 };
@group(0) @binding(0) var tex: texture_2d<f32>;
@group(0) @binding(1) var nd_tex: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;
@group(0) @binding(3) var<uniform> bu: BlitU;
struct VOut { @builtin(position) clip: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex fn vs(@builtin(vertex_index) i: u32) -> VOut {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var o: VOut;
    o.clip = vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
    o.uv = uv;
    return o;
}
fn apply_crease(c: vec4<f32>, uv: vec2<f32>) -> vec4<f32> {
    if (bu.crease <= 0.001) { return c; }
    let nd0 = textureSample(nd_tex, samp, uv);
    if (length(nd0.xyz) < 0.1) { return c; }
    let dx = vec2<f32>(bu.texel.x, 0.0);
    let dy = vec2<f32>(0.0, bu.texel.y);
    let ndL = textureSample(nd_tex, samp, uv - dx);
    let ndR = textureSample(nd_tex, samp, uv + dx);
    let ndU = textureSample(nd_tex, samp, uv - dy);
    let ndD = textureSample(nd_tex, samp, uv + dy);
    // 깊이 점프(겹치는 가닥·턱과 목·옷깃 경계)는 전경 픽셀에만 1px 선을 긋는다.
    let ddL = select(0.0, ndL.w - nd0.w, length(ndL.xyz) > 0.1);
    let ddR = select(0.0, ndR.w - nd0.w, length(ndR.xyz) > 0.1);
    let ddU = select(0.0, ndU.w - nd0.w, length(ndU.xyz) > 0.1);
    let ddD = select(0.0, ndD.w - nd0.w, length(ndD.xyz) > 0.1);
    let d_jump = max(max(ddL, ddR), max(ddU, ddD));
    let edge_d = smoothstep(0.022, 0.056, d_jump);
    // 법선 꺾임(다이아몬드 헤어 능선·치마 주름·리본·책 모서리) 내부 선화.
    let dnL = select(0.0, length(nd0.xyz - ndL.xyz), length(ndL.xyz) > 0.1);
    let dnR = select(0.0, length(nd0.xyz - ndR.xyz), length(ndR.xyz) > 0.1);
    let dnU = select(0.0, length(nd0.xyz - ndU.xyz), length(ndU.xyz) > 0.1);
    let dnD = select(0.0, length(nd0.xyz - ndD.xyz), length(ndD.xyz) > 0.1);
    let n_jump = max(max(dnL, dnR), max(dnU, dnD));
    let edge_n = smoothstep(0.60, 1.15, n_jump);
    let edge = clamp(max(edge_d, edge_n * 0.66), 0.0, 1.0) * bu.crease;
    // 표면 색에 맞춘 웜-플럼 색선(colored lineart)으로 자연스럽게 블렌딩.
    let ink = c.rgb * vec3<f32>(0.32, 0.20, 0.26);
    return vec4<f32>(mix(c.rgb, ink, edge * 0.72), c.a);
}
@fragment fn fs(i: VOut) -> @location(0) vec4<f32> {
    return apply_crease(textureSample(tex, samp, i.uv), i.uv);
}
fn lin(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}
@fragment fn fs_linear(i: VOut) -> @location(0) vec4<f32> {
    let c = apply_crease(textureSample(tex, samp, i.uv), i.uv);
    return vec4<f32>(lin(c.rgb), c.a);
}
";

/// 셰이딩 방식.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shading {
    Lit,
    Toon,
    Unlit,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    view_proj: [f32; 16],
    light: [f32; 4],
    /// xyz 카메라 위치, w 셰이딩 (0 조명 · 1 툰 · 2 조명 없음).
    eye: [f32; 4],
    /// 화면 너비·높이, 기본 외곽선 두께(월드), 예비.
    viewport: [f32; 4],
    /// 앞머리 투사 스텐실 그림자 색 (선형 RGBA).
    hair_shadow: [f32; 4],
    /// xyz 카메라 시선 단위벡터, w dot(target, cam_fwd) — 선형 깊이 기준.
    cam_fwd: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct BlitUniform {
    texel: [f32; 2],
    crease: f32,
    pad: f32,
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

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct MaterialUniform {
    base: [f32; 4],
    /// rgb 발광, w 알파 마스크 기준 (음수 = 마스크 없음).
    emissive: [f32; 4],
    /// rgb 그늘색, w 경계 날카로움.
    shade: [f32; 4],
    /// rgb 림색, w 림 지수.
    rim: [f32; 4],
    /// rgb 외곽선 색, w 두께.
    outline: [f32; 4],
    /// rgb 머리카락 엔젤링 광택 색, w 날카로움 (0 이면 끔).
    hair_shine: [f32; 4],
    /// x 명암 경계 이동, y 노멀 세기, z 앞머리 위 비침 투명도, w 반투명이면 1.
    params: [f32; 4],
    /// x 외곽선 뿌리→끝 페이드 시작 UV.y (0 이면 전체 균일), 나머지 예비.
    extra: [f32; 4],
    /// x 툰 재질, y 조명 없음, z 외곽선 방식, w 노멀맵 있음.
    flags: [u32; 4],
}

/// 동적 오프셋 간격 (wgpu 기본 제한 256).
const DRAW_STRIDE: u64 = 256;

struct Target {
    size: (u32, u32),
    msaa: wgpu::TextureView,
    resolve: wgpu::TextureView,
    nd_msaa: wgpu::TextureView,
    nd_resolve: wgpu::TextureView,
    depth: wgpu::TextureView,
    blit_bg: wgpu::BindGroup,
}

struct GpuMesh {
    vbuf: wgpu::Buffer,
    ibuf: wgpu::Buffer,
    count: u32,
    material: usize,
    node: usize,
    gltf_mesh: usize,
    skin: Option<usize>,
    /// 기본 자세 중심 (반투명 정렬용, 메시 공간).
    center: Vec3,
    /// 마지막으로 올린 모프 가중치.
    weights: Vec<f32>,
}

struct GpuMaterial {
    bind: wgpu::BindGroup,
    alpha: AlphaMode,
    double_sided: bool,
    /// 툰 재질의 외곽선 방식 (툰이 아니면 `None` = 기본 외곽선 대상).
    toon_outline: Option<OutlineMode>,
    render_order: i32,
    over_hair: f32,
    cast_hair_shadow: bool,
    hair_shadow_color: Option<[f32; 4]>,
}

struct GpuModel {
    generation: u64,
    meshes: Vec<GpuMesh>,
    materials: Vec<GpuMaterial>,
    grid: Option<(wgpu::Buffer, u32)>,
}

struct Pipelines {
    opaque_cull: wgpu::RenderPipeline,
    opaque_both: wgpu::RenderPipeline,
    opaque_face_stencil: wgpu::RenderPipeline,
    hair_shadow: wgpu::RenderPipeline,
    blend: wgpu::RenderPipeline,
    over_hair: wgpu::RenderPipeline,
    outline: wgpu::RenderPipeline,
    line: wgpu::RenderPipeline,
    bone: wgpu::RenderPipeline,
    blit: wgpu::RenderPipeline,
}

/// GPU 쪽 상태 — egui-wgpu 의 `callback_resources` 에 하나 둔다.
pub struct Gpu {
    pipes: Pipelines,
    uniform_buf: wgpu::Buffer,
    blit_buf: wgpu::Buffer,
    uniform_layout: wgpu::BindGroupLayout,
    /// 그리기별 유니폼과 관절 행렬 — 모자라면 키워서 다시 만든다 (바인드 그룹도).
    draw_buf: wgpu::Buffer,
    joint_buf: wgpu::Buffer,
    uniform_bg: wgpu::BindGroup,
    material_layout: wgpu::BindGroupLayout,
    blit_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// 데칼·얼굴 SDF용 — UV 가장자리가 반대쪽으로 되감기지 않는다.
    clamp_sampler: wgpu::Sampler,
    /// 도트 텍스처용 — 확대해도 뭉개지 않는다.
    nearest: wgpu::Sampler,
    /// 대체 텍스처 — 흰색(색·그늘·발광 자리), 평평한 노멀.
    white: wgpu::TextureView,
    flat_normal: wgpu::TextureView,
    /// 격자·뼈대선용 재질 (모든 값 기본).
    line_material: wgpu::BindGroup,
    target: Option<Target>,
    model: Option<GpuModel>,
}

/// 앱 시작 시 한 번 — 파이프라인을 만들어 등록한다.
pub fn install(rs: &egui_wgpu::RenderState) {
    let gpu = Gpu::new(&rs.device, &rs.queue, rs.target_format);
    rs.renderer.write().callback_resources.insert(gpu);
}

fn tex_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

fn buffer_entry(
    binding: u32,
    visibility: wgpu::ShaderStages,
    ty: wgpu::BufferBindingType,
    dynamic: bool,
    min: Option<u64>,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: dynamic,
            min_binding_size: min.and_then(wgpu::BufferSize::new),
        },
        count: None,
    }
}

/// 그림 하나 — 밉맵을 만들어 올린다. 선형 형식으로 만들고 sRGB 로도 볼 수 있게 둔다.
fn upload_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    w: u32,
    h: u32,
    rgba: &[u8],
) -> wgpu::Texture {
    let (w, h) = (w.max(1), h.max(1));
    let levels = 32 - w.max(h).leading_zeros();
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("wc3d-tex"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: levels,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[wgpu::TextureFormat::Rgba8UnormSrgb],
    });
    let mut level = rgba.to_vec();
    level.resize((w * h * 4) as usize, 255);
    let (mut lw, mut lh) = (w, h);
    for mip in 0..levels {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: mip,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &level,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(lw * 4),
                rows_per_image: Some(lh),
            },
            wgpu::Extent3d {
                width: lw,
                height: lh,
                depth_or_array_layers: 1,
            },
        );
        if mip + 1 < levels {
            let (nw, nh) = ((lw / 2).max(1), (lh / 2).max(1));
            let mut next = vec![0u8; (nw * nh * 4) as usize];
            for y in 0..nh {
                for x in 0..nw {
                    for c in 0..4 {
                        let mut sum = 0u32;
                        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                            let sx = (x * 2 + dx).min(lw - 1);
                            let sy = (y * 2 + dy).min(lh - 1);
                            sum += u32::from(level[((sy * lw + sx) * 4 + c) as usize]);
                        }
                        next[((y * nw + x) * 4 + c) as usize] = (sum / 4) as u8;
                    }
                }
            }
            level = next;
            (lw, lh) = (nw, nh);
        }
    }
    tex
}

fn view(tex: &wgpu::Texture, srgb: bool) -> wgpu::TextureView {
    tex.create_view(&wgpu::TextureViewDescriptor {
        format: Some(if srgb {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        }),
        ..Default::default()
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
        let vf = wgpu::ShaderStages::VERTEX_FRAGMENT;
        let uniform_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("wc3d-uniform"),
            entries: &[
                buffer_entry(0, vf, wgpu::BufferBindingType::Uniform, false, None),
                buffer_entry(
                    1,
                    wgpu::ShaderStages::VERTEX,
                    wgpu::BufferBindingType::Uniform,
                    true,
                    Some(std::mem::size_of::<DrawUniform>() as u64),
                ),
                buffer_entry(
                    2,
                    wgpu::ShaderStages::VERTEX,
                    wgpu::BufferBindingType::Storage { read_only: true },
                    false,
                    None,
                ),
            ],
        });
        let material_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("wc3d-material"),
            entries: &[
                tex_entry(0),
                tex_entry(1),
                tex_entry(2),
                tex_entry(3),
                sampler_entry(4),
                buffer_entry(5, vf, wgpu::BufferBindingType::Uniform, false, None),
            ],
        });
        let blit_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("wc3d-blit"),
            entries: &[
                tex_entry(0),
                tex_entry(1),
                sampler_entry(2),
                buffer_entry(
                    3,
                    wgpu::ShaderStages::FRAGMENT,
                    wgpu::BufferBindingType::Uniform,
                    false,
                    None,
                ),
            ],
        });
        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("wc3d-uniform"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let blit_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("wc3d-blit-u"),
            size: std::mem::size_of::<BlitUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let draw_buf = draw_buffer(device, 8);
        let joint_buf = joint_buffer(device, 64);
        let uniform_bg =
            uniform_group(device, &uniform_layout, &uniform_buf, &draw_buf, &joint_buf);
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("wc3d"),
            bind_group_layouts: &[Some(&uniform_layout), Some(&material_layout)],
            immediate_size: 0,
        });
        let attrs = wgpu::vertex_attr_array![
            0 => Float32x3, 1 => Float32x3, 2 => Float32x4, 3 => Float32x2,
            4 => Float32x4, 5 => Uint32x4, 6 => Float32x4
        ];
        struct P<'a> {
            label: &'a str,
            vs: &'a str,
            fs: &'a str,
            topology: wgpu::PrimitiveTopology,
            cull: Option<wgpu::Face>,
            depth_write: bool,
            depth_compare: wgpu::CompareFunction,
            blend: bool,
            write_nd: bool,
            stencil: wgpu::StencilState,
        }
        let make = |p: P| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(p.label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(p.vs),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &attrs,
                    })],
                },
                primitive: wgpu::PrimitiveState {
                    topology: p.topology,
                    cull_mode: p.cull,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(p.depth_write),
                    depth_compare: Some(p.depth_compare),
                    stencil: p.stencil,
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: SAMPLES,
                    ..Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(p.fs),
                    compilation_options: Default::default(),
                    targets: &[
                        Some(wgpu::ColorTargetState {
                            format: COLOR,
                            blend: p.blend.then_some(wgpu::BlendState::ALPHA_BLENDING),
                            write_mask: wgpu::ColorWrites::ALL,
                        }),
                        Some(wgpu::ColorTargetState {
                            format: ND,
                            blend: None,
                            write_mask: if p.write_nd {
                                wgpu::ColorWrites::ALL
                            } else {
                                wgpu::ColorWrites::empty()
                            },
                        }),
                    ],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let tri = wgpu::PrimitiveTopology::TriangleList;
        let lines = wgpu::PrimitiveTopology::LineList;
        let le = wgpu::CompareFunction::LessEqual;
        let no_stencil = wgpu::StencilState::default();
        let face_write_stencil = wgpu::StencilState {
            front: wgpu::StencilFaceState {
                compare: wgpu::CompareFunction::Always,
                fail_op: wgpu::StencilOperation::Keep,
                depth_fail_op: wgpu::StencilOperation::Keep,
                pass_op: wgpu::StencilOperation::Replace,
            },
            back: wgpu::StencilFaceState {
                compare: wgpu::CompareFunction::Always,
                fail_op: wgpu::StencilOperation::Keep,
                depth_fail_op: wgpu::StencilOperation::Keep,
                pass_op: wgpu::StencilOperation::Replace,
            },
            read_mask: 0xff,
            write_mask: 0xff,
        };
        let hair_shadow_stencil = wgpu::StencilState {
            front: wgpu::StencilFaceState {
                compare: wgpu::CompareFunction::Equal,
                fail_op: wgpu::StencilOperation::Keep,
                depth_fail_op: wgpu::StencilOperation::Keep,
                pass_op: wgpu::StencilOperation::Zero,
            },
            back: wgpu::StencilFaceState {
                compare: wgpu::CompareFunction::Equal,
                fail_op: wgpu::StencilOperation::Keep,
                depth_fail_op: wgpu::StencilOperation::Keep,
                pass_op: wgpu::StencilOperation::Zero,
            },
            read_mask: 0xff,
            write_mask: 0xff,
        };
        let opaque_cull = make(P {
            label: "wc3d-opaque",
            vs: "vs",
            fs: "fs",
            topology: tri,
            cull: Some(wgpu::Face::Back),
            depth_write: true,
            depth_compare: le,
            blend: false,
            write_nd: true,
            stencil: no_stencil.clone(),
        });
        let opaque_both = make(P {
            label: "wc3d-opaque2",
            vs: "vs",
            fs: "fs",
            topology: tri,
            cull: None,
            depth_write: true,
            depth_compare: le,
            blend: false,
            write_nd: true,
            stencil: no_stencil.clone(),
        });
        // 얼굴 피부 — 깊이·G-버퍼 기록과 동시에 스텐실=1 을 남겨 앞머리 그림자 마스크로 쓴다.
        let opaque_face_stencil = make(P {
            label: "wc3d-face-stencil",
            vs: "vs",
            fs: "fs",
            topology: tri,
            cull: Some(wgpu::Face::Back),
            depth_write: true,
            depth_compare: le,
            blend: false,
            write_nd: true,
            stencil: face_write_stencil,
        });
        // 앞머리 실시간 스텐실 그림자 — 스텐실==1 인 얼굴에만 한 번(pass→0) 균일한 2D 셀 그림자를 칠한다.
        let hair_shadow = make(P {
            label: "wc3d-hair-shadow",
            vs: "vs_hair_shadow",
            fs: "fs_hair_shadow",
            topology: tri,
            cull: None,
            depth_write: false,
            depth_compare: le,
            blend: true,
            write_nd: false,
            stencil: hair_shadow_stencil,
        });
        let blend = make(P {
            label: "wc3d-blend",
            vs: "vs",
            fs: "fs",
            topology: tri,
            cull: None,
            depth_write: false,
            depth_compare: le,
            blend: true,
            write_nd: false,
            stencil: no_stencil.clone(),
        });
        // 앞머리 뒤에 가려진 눈썹·속눈썹만(Greater) 반투명으로 한 번 더 그린다.
        let over_hair = make(P {
            label: "wc3d-over-hair",
            vs: "vs",
            fs: "fs_over_hair",
            topology: tri,
            cull: None,
            depth_write: false,
            depth_compare: wgpu::CompareFunction::Greater,
            blend: true,
            write_nd: false,
            stencil: no_stencil.clone(),
        });
        // 외곽선: 앞면을 버리고 부풀린 뒷면만 — 몸 둘레에 테두리로 남는다.
        let outline = make(P {
            label: "wc3d-outline",
            vs: "vs_outline",
            fs: "fs_outline",
            topology: tri,
            cull: Some(wgpu::Face::Front),
            depth_write: true,
            depth_compare: le,
            blend: false,
            write_nd: false,
            stencil: no_stencil.clone(),
        });
        let line = make(P {
            label: "wc3d-line",
            vs: "vs",
            fs: "fs",
            topology: lines,
            cull: None,
            depth_write: true,
            depth_compare: le,
            blend: false,
            write_nd: false,
            stencil: no_stencil.clone(),
        });
        // 뼈대선은 메시에 가려지지 않게 깊이 검사 없이 맨 위에.
        let bone = make(P {
            label: "wc3d-bone",
            vs: "vs",
            fs: "fs",
            topology: lines,
            cull: None,
            depth_write: false,
            depth_compare: wgpu::CompareFunction::Always,
            blend: false,
            write_nd: false,
            stencil: no_stencil,
        });

        let blit_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("wc3d-blit"),
            bind_group_layouts: &[Some(&blit_layout)],
            immediate_size: 0,
        });
        let blit = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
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
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        let clamp_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("wc3d-clamp"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        let nearest = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("wc3d-nearest"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        let white = view(&upload_texture(device, queue, 1, 1, &[255; 4]), false);
        let flat_normal = view(
            &upload_texture(device, queue, 1, 1, &[128, 128, 255, 255]),
            false,
        );
        let line_material = material_group(
            device,
            &material_layout,
            &sampler,
            [&white, &flat_normal, &white, &white],
            &material_uniform(&Material::default()),
        );
        Self {
            pipes: Pipelines {
                opaque_cull,
                opaque_both,
                opaque_face_stencil,
                hair_shadow,
                blend,
                over_hair,
                outline,
                line,
                bone,
                blit,
            },
            uniform_buf,
            blit_buf,
            uniform_layout,
            draw_buf,
            joint_buf,
            uniform_bg,
            material_layout,
            blit_layout,
            sampler,
            clamp_sampler,
            nearest,
            white,
            flat_normal,
            line_material,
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
        let nd_msaa = make(ND, SAMPLES, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let nd_resolve = make(
            ND,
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
                    resource: wgpu::BindingResource::TextureView(&nd_resolve),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: self.blit_buf.as_entire_binding(),
                },
            ],
        });
        self.target = Some(Target {
            size,
            msaa,
            resolve,
            nd_msaa,
            nd_resolve,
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
            .map(|m| {
                let (lo, hi) = m.vertices.iter().fold(
                    (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
                    |(lo, hi), v| (lo.min(Vec3::from(v.pos)), hi.max(Vec3::from(v.pos))),
                );
                GpuMesh {
                    vbuf: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("wc3d-v"),
                        contents: bytemuck::cast_slice(&m.vertices),
                        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    }),
                    ibuf: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("wc3d-i"),
                        contents: bytemuck::cast_slice(&m.indices),
                        usage: wgpu::BufferUsages::INDEX,
                    }),
                    count: m.indices.len() as u32,
                    material: m.material,
                    node: m.node,
                    gltf_mesh: m.gltf_mesh,
                    skin: m.skin,
                    center: (lo + hi) * 0.5,
                    weights: vec![0.0; m.morphs.len()],
                }
            })
            .collect();
        let textures: Vec<wgpu::Texture> = model
            .textures
            .iter()
            .map(|t| upload_texture(device, queue, t.width, t.height, &t.rgba))
            .collect();
        let pick = |i: Option<usize>, srgb: bool, fallback: &wgpu::TextureView| {
            i.and_then(|i| textures.get(i))
                .map_or_else(|| fallback.clone(), |t| view(t, srgb))
        };
        let materials = model
            .materials
            .iter()
            .map(|mat| {
                let base = pick(mat.base_tex, true, &self.white);
                let normal = pick(mat.normal_tex, false, &self.flat_normal);
                let shade = pick(mat.toon.and_then(|t| t.shade_tex), !mat.face_sdf, &self.white);
                let emis = pick(mat.emissive_tex, true, &self.white);
                GpuMaterial {
                    bind: material_group(
                        device,
                        &self.material_layout,
                        if mat.nearest {
                            &self.nearest
                        } else if mat.alpha == AlphaMode::Blend || mat.face_sdf {
                            &self.clamp_sampler
                        } else {
                            &self.sampler
                        },
                        [&base, &normal, &shade, &emis],
                        &material_uniform(mat),
                    ),
                    alpha: mat.alpha,
                    double_sided: mat.double_sided,
                    toon_outline: mat.toon.map(|t| t.outline),
                    render_order: mat.render_order,
                    over_hair: mat.over_hair,
                    cast_hair_shadow: mat.cast_hair_shadow,
                    hair_shadow_color: mat.hair_shadow_color,
                }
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
            materials,
            grid,
        });
    }
}

fn material_uniform(mat: &Material) -> MaterialUniform {
    let cutoff = match mat.alpha {
        AlphaMode::Mask(c) => c,
        _ => -1.0,
    };
    let toon = mat.toon;
    let outline_mode = match toon.map(|t| t.outline) {
        Some(OutlineMode::World) => 1,
        Some(OutlineMode::Screen) => 2,
        _ => 0,
    };
    let e = mat.emissive;
    MaterialUniform {
        base: mat.base,
        emissive: [e[0], e[1], e[2], cutoff],
        shade: toon.map_or([0.0; 4], |t| [t.shade[0], t.shade[1], t.shade[2], t.toony]),
        rim: toon.map_or([0.0, 0.0, 0.0, 5.0], |t| {
            [t.rim[0], t.rim[1], t.rim[2], t.rim_power]
        }),
        outline: toon.map_or([0.0; 4], |t| {
            let c = t.outline_color;
            [c[0], c[1], c[2], t.outline_width]
        }),
        hair_shine: mat.hair_shine,
        params: [
            toon.map_or(0.0, |t| t.shift),
            mat.normal_scale,
            mat.over_hair,
            if mat.alpha == AlphaMode::Blend {
                1.0
            } else {
                0.0
            },
        ],
        extra: [mat.outline_fade, if mat.face_sdf { 1.0 } else { 0.0 }, 0.0, 0.0],
        flags: [
            u32::from(toon.is_some()),
            u32::from(mat.unlit),
            outline_mode,
            u32::from(mat.normal_tex.is_some()),
        ],
    }
}

fn material_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    views: [&wgpu::TextureView; 4],
    uniform: &MaterialUniform,
) -> wgpu::BindGroup {
    let buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("wc3d-material"),
        contents: bytemuck::bytes_of(uniform),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let mut entries: Vec<wgpu::BindGroupEntry> = views
        .iter()
        .enumerate()
        .map(|(i, v)| wgpu::BindGroupEntry {
            binding: i as u32,
            resource: wgpu::BindingResource::TextureView(v),
        })
        .collect();
    entries.push(wgpu::BindGroupEntry {
        binding: 4,
        resource: wgpu::BindingResource::Sampler(sampler),
    });
    entries.push(wgpu::BindGroupEntry {
        binding: 5,
        resource: buf.as_entire_binding(),
    });
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("wc3d-material"),
        layout,
        entries: &entries,
    })
}

/// 모델 바닥 높이의 XZ 격자 — 간격은 모델 크기에 맞춘 1·2·5 × 10^n.
fn grid(model: &Model) -> Vec<Vertex> {
    let r = model.radius();
    // 반경의 3배 범위를 20칸 안팎으로.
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
    pub eye: Vec3,
    pub target: Vec3,
    pub light: Vec3,
    pub rect: egui::Rect,
    pub background: [f32; 4],
    pub grid: bool,
    pub shading: Shading,
    /// 외곽선 그리기. 툰 재질은 자기 설정, 나머지는 `default_outline` 두께(월드).
    pub outline: bool,
    /// 화면 공간 깊이·법선 내부 선화(색선) 세기 (0 끔 .. 1).
    pub crease: f32,
    pub default_outline: f32,
    /// 이번 프레임 자세 — 노드 전역 행렬과 스킨별 관절 행렬.
    pub pose: crate::model3d::Pose,
    /// glTF mesh 번호 → 최종 모프 가중치.
    pub morph: Vec<(usize, Vec<f32>)>,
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

impl Paint {
    fn upload_frame(&self, device: &wgpu::Device, queue: &wgpu::Queue, gpu: &mut Gpu) {
        let (w, h) = gpu.target.as_ref().map_or((1, 1), |t| t.size);
        let shading = match self.shading {
            Shading::Lit => 0.0,
            Shading::Toon => 1.0,
            Shading::Unlit => 2.0,
        };
        let hair_shadow = gpu
            .model
            .as_ref()
            .and_then(|m| m.materials.iter().find_map(|mat| mat.hair_shadow_color))
            .unwrap_or([0.0; 4]);
        let fwd = (self.target - self.eye).normalize_or(Vec3::NEG_Z);
        let u = Uniforms {
            view_proj: self.view_proj.to_cols_array(),
            light: self.light.extend(0.0).to_array(),
            eye: self.eye.extend(shading).to_array(),
            viewport: [w as f32, h as f32, self.default_outline, 0.0],
            hair_shadow,
            cam_fwd: [fwd.x, fwd.y, fwd.z, self.target.dot(fwd)],
        };
        queue.write_buffer(&gpu.uniform_buf, 0, bytemuck::bytes_of(&u));
        let bu = BlitUniform {
            texel: [1.0 / (w.max(1) as f32), 1.0 / (h.max(1) as f32)],
            crease: if self.outline { self.crease } else { 0.0 },
            pad: 0.0,
        };
        queue.write_buffer(&gpu.blit_buf, 0, bytemuck::bytes_of(&bu));

        // 관절 행렬을 이어 붙이고, 스킨마다 시작 번호를 기억한다.
        let mut joint_mats: Vec<[f32; 16]> = Vec::new();
        let mut skin_base = Vec::new();
        for js in &self.pose.joints {
            skin_base.push(joint_mats.len() as u32);
            joint_mats.extend(js.iter().map(Mat4::to_cols_array));
        }
        // 그리기 목록: 0 = 단위 행렬(격자·뼈대), 이후 메시 순서대로.
        let mut draws = vec![DrawUniform {
            model: Mat4::IDENTITY.to_cols_array(),
            joint_base: 0,
            skinned: 0,
            pad: [0; 2],
        }];
        if let Some(model) = &mut gpu.model {
            for m in &mut model.meshes {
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
            // 모프 — 가중치가 바뀐 메시만 정점을 다시 올린다.
            for (gm, src) in model.meshes.iter_mut().zip(&self.model.meshes) {
                if src.morphs.is_empty() {
                    continue;
                }
                let want: Vec<f32> = self
                    .morph
                    .iter()
                    .find(|(id, _)| *id == gm.gltf_mesh)
                    .map_or_else(|| vec![0.0; src.morphs.len()], |(_, w)| w.clone());
                if want != gm.weights {
                    let verts = self.model.morphed_vertices(src, &want);
                    queue.write_buffer(&gm.vbuf, 0, bytemuck::cast_slice(&verts));
                    gm.weights = want;
                }
            }
        }
        let n_draws = draws.len() as u64;
        let need_draw = n_draws * DRAW_STRIDE;
        let need_joint = (joint_mats.len().max(1) * 64) as u64;
        if gpu.draw_buf.size() < need_draw || gpu.joint_buf.size() < need_joint {
            if gpu.draw_buf.size() < need_draw {
                gpu.draw_buf = draw_buffer(device, n_draws.next_power_of_two());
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
    }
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
        self.upload_frame(device, queue, gpu);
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
            color_attachments: &[
                Some(wgpu::RenderPassColorAttachment {
                    view: &target.msaa,
                    depth_slice: None,
                    resolve_target: Some(&target.resolve),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a }),
                        store: wgpu::StoreOp::Discard,
                    },
                }),
                Some(wgpu::RenderPassColorAttachment {
                    view: &target.nd_msaa,
                    depth_slice: None,
                    resolve_target: Some(&target.nd_resolve),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.0,
                            g: 0.0,
                            b: 0.0,
                            a: 1000.0,
                        }),
                        store: wgpu::StoreOp::Discard,
                    },
                }),
            ],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &target.depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0),
                    store: wgpu::StoreOp::Discard,
                }),
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let offset = |k: usize| [(k as u32 + 1) * DRAW_STRIDE as u32];
        if self.grid
            && let Some((buf, n)) = &model.grid
        {
            pass.set_pipeline(&gpu.pipes.line);
            pass.set_bind_group(0, &gpu.uniform_bg, &[0]);
            pass.set_bind_group(1, &gpu.line_material, &[]);
            pass.set_vertex_buffer(0, buf.slice(..));
            pass.draw(0..*n, 0..1);
        }
        let material = |m: &GpuMesh| model.materials.get(m.material);
        let draw = |pass: &mut wgpu::RenderPass, k: usize, m: &GpuMesh| {
            pass.set_bind_group(0, &gpu.uniform_bg, &offset(k));
            if let Some(mat) = material(m) {
                pass.set_bind_group(1, &mat.bind, &[]);
            }
            pass.set_vertex_buffer(0, m.vbuf.slice(..));
            pass.set_index_buffer(m.ibuf.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..m.count, 0, 0..1);
        };

        // 1. 앞머리 그림자를 받는 얼굴 피부 먼저 그려 스텐실=1 마스크를 남긴다.
        let mut has_receiver = false;
        for (k, m) in model.meshes.iter().enumerate() {
            let Some(mat) = material(m) else { continue };
            if mat.alpha == AlphaMode::Blend || mat.hair_shadow_color.is_none() {
                continue;
            }
            if !has_receiver {
                pass.set_pipeline(&gpu.pipes.opaque_face_stencil);
                pass.set_stencil_reference(1);
                has_receiver = true;
            }
            draw(&mut pass, k, m);
        }
        // 2. 앞머리 실시간 스텐실 그림자 (스텐실==1 인 얼굴에만 1회 균일 투사 → 겹침 암화 없음!).
        if has_receiver && self.shading == Shading::Toon {
            let mut started = false;
            for (k, m) in model.meshes.iter().enumerate() {
                let Some(mat) = material(m) else { continue };
                if !mat.cast_hair_shadow {
                    continue;
                }
                if !started {
                    pass.set_pipeline(&gpu.pipes.hair_shadow);
                    pass.set_stencil_reference(1);
                    started = true;
                }
                draw(&mut pass, k, m);
            }
        }
        // 3. 나머지 불투명·마스크 메시.
        for (k, m) in model.meshes.iter().enumerate() {
            let Some(mat) = material(m) else { continue };
            if mat.alpha == AlphaMode::Blend || mat.hair_shadow_color.is_some() {
                continue;
            }
            pass.set_pipeline(if mat.double_sided {
                &gpu.pipes.opaque_both
            } else {
                &gpu.pipes.opaque_cull
            });
            draw(&mut pass, k, m);
        }
        // 외곽선 — 툰 재질은 자기 설정, 나머지는 기본 두께.
        // 반투명과 양면(머리카락 카드 같은 얇은 판)은 제외 — 뒷면 부풀리기는 닫힌 메시에서만 테두리가 된다.
        if self.outline {
            pass.set_pipeline(&gpu.pipes.outline);
            for (k, m) in model.meshes.iter().enumerate() {
                let Some(mat) = material(m) else { continue };
                let wants = match mat.toon_outline {
                    Some(mode) => mode != OutlineMode::None,
                    None => self.default_outline > 0.0,
                };
                if wants && mat.alpha != AlphaMode::Blend && !mat.double_sided {
                    draw(&mut pass, k, m);
                }
            }
        }
        // 반투명 — render_order 오름차순, 같은 순서는 카메라에서 먼 것부터.
        let mut blended: Vec<(i32, f32, usize)> = model
            .meshes
            .iter()
            .enumerate()
            .filter_map(|(k, m)| {
                let mat = material(m)?;
                if mat.alpha != AlphaMode::Blend {
                    return None;
                }
                let c = if m.skin.is_some() {
                    m.center
                } else {
                    self.pose
                        .global
                        .get(m.node)
                        .map_or(m.center, |g| g.transform_point3(m.center))
                };
                Some((mat.render_order, c.distance_squared(self.eye), k))
            })
            .collect();
        blended.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.total_cmp(&a.1)));
        if !blended.is_empty() {
            pass.set_pipeline(&gpu.pipes.blend);
            for (_, _, k) in blended {
                draw(&mut pass, k, &model.meshes[k]);
            }
        }
        // 앞머리 위 비침(눈썹·속눈썹) — 가려진 픽셀(Greater)만 반투명으로 덮는다.
        let mut over: Vec<(i32, usize)> = model
            .meshes
            .iter()
            .enumerate()
            .filter_map(|(k, m)| {
                let mat = material(m)?;
                (mat.over_hair > 0.0).then_some((mat.render_order, k))
            })
            .collect();
        over.sort_by_key(|&(ro, k)| (ro, k));
        if !over.is_empty() {
            pass.set_pipeline(&gpu.pipes.over_hair);
            for (_, k) in over {
                draw(&mut pass, k, &model.meshes[k]);
            }
        }
        if let Some(buf) = &bone_buf {
            pass.set_pipeline(&gpu.pipes.bone);
            pass.set_bind_group(0, &gpu.uniform_bg, &[0]);
            pass.set_bind_group(1, &gpu.line_material, &[]);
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
        pass.set_pipeline(&gpu.pipes.blit);
        pass.set_bind_group(0, &target.blit_bg, &[]);
        pass.draw(0..3, 0..1);
    }
}
