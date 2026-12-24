// 번짐 (scale.rs, nexus_render::Bloom) — 4분의 1 해상도에서 빛나는 픽셀만 골라 가로·세로로 흐린다.
// 빛남 표시는 장면 색의 알파 0.5 (메쉬 셰이더 post_flag). 알파 1(모델)·0(지형·하늘)은 고르지 않는다.

@group(0) @binding(0) var t_src: texture_2d<f32>;
@group(0) @binding(1) var s_src: sampler;

struct Pass {
    texel: vec4<f32>, // xy = 원본 한 텍셀 (uv), zw = 흐림 방향 (1,0) / (0,1)
};

@group(0) @binding(2) var<uniform> pass_info: Pass;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> VsOut {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var out: VsOut;
    out.pos = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    out.uv = uv;
    return out;
}

fn glow(c: vec4<f32>) -> vec3<f32> {
    let mark = 1.0 - clamp(abs(c.a - 0.5) * 4.0, 0.0, 1.0);
    return c.rgb * mark;
}

// 고르기 + 줄이기 — 원본 4×4 를 네 표본(쌍선형)으로 평균
@fragment
fn fs_bright(in: VsOut) -> @location(0) vec4<f32> {
    let t = pass_info.texel.xy;
    var sum = vec3<f32>(0.0);
    sum += glow(textureSample(t_src, s_src, in.uv + vec2<f32>(-t.x, -t.y)));
    sum += glow(textureSample(t_src, s_src, in.uv + vec2<f32>(t.x, -t.y)));
    sum += glow(textureSample(t_src, s_src, in.uv + vec2<f32>(-t.x, t.y)));
    sum += glow(textureSample(t_src, s_src, in.uv + vec2<f32>(t.x, t.y)));
    return vec4<f32>(sum * 0.25, 1.0);
}

// 9탭 가우스 (쌍선형으로 5표본)
@fragment
fn fs_blur(in: VsOut) -> @location(0) vec4<f32> {
    let d = pass_info.texel.xy * pass_info.texel.zw;
    var sum = textureSample(t_src, s_src, in.uv).rgb * 0.227;
    sum += textureSample(t_src, s_src, in.uv + d * 1.385).rgb * 0.316;
    sum += textureSample(t_src, s_src, in.uv - d * 1.385).rgb * 0.316;
    sum += textureSample(t_src, s_src, in.uv + d * 3.231).rgb * 0.070;
    sum += textureSample(t_src, s_src, in.uv - d * 3.231).rgb * 0.070;
    return vec4<f32>(sum, 1.0);
}
