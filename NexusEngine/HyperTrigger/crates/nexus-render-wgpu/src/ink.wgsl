// 합성 — 화면 밖에 그린 장면(색 + 깊이)을 뷰포트에 붙이면서 잉크 선·번짐을 더한다 (scale.rs, nexus_render::Ink·Bloom).
//
// 잉크는 깊이만 본다 (법선 버퍼 없음). 픽셀마다 깊이 표본 다섯 개(가운데 + 상하좌우 `offset` 픽셀),
// 흔들림이 켜져 있으면 한 픽셀 바깥 넷을 더 본다.
// - 실루엣: 역깊이(1/거리)는 평면 위에서 화면 좌표에 선형이다 → 2차 차분이 0. 가운데가 앞쪽일 때만 선 —
//   선이 앞 물체 가장자리 안쪽에 앉아, 비스듬한 바닥에 헛선이 생기지 않는다.
// - 꺾인 모서리: 깊이로 뷰 공간 점을 되살려 왼쪽·오른쪽 기울기 방향이 꺾인 각도를 본다 (거리와 무관).
// - 안쪽 선: 색의 결(크로마)이 크게 바뀌는 곳. 장면 색의 알파가 1 인 픽셀(모델)끼리만 — 메쉬 셰이더가 남긴 표시.
// 번짐은 알파 0.5(스스로 빛남) 픽셀을 4분의 1 해상도에서 흐린 것(bloom.wgsl)을 더한다.

@group(0) @binding(0) var t_scene: texture_2d<f32>;
@group(0) @binding(1) var s_scene: sampler;
@group(0) @binding(2) var t_depth: texture_depth_2d;

struct Ink {
    color: vec4<f32>,  // 선형 선 색, a = 진하기 (0 이면 선 없음)
    params: vec4<f32>, // x = 표본 간격 (렌더 픽셀), y = 실루엣 민감도, z = 꺾임 코사인, w = 채도 배수
    proj: vec4<f32>,   // near, far, tan(세로 시야 / 2), 종횡비
    fade: vec4<f32>,   // 시작, 끝 (m), 렌더 대상 너비, 높이 (픽셀)
    spans: vec4<f32>,  // 표시 층 (시작, 크기), 오브젝트 층 (시작, 크기)
    spans2: vec4<f32>, // 지면 층 (시작, 크기), 이보다 크면 하늘(배경)
    eye: vec4<f32>,    // 카메라 자리 (월드), w = 흔들림
    right: vec4<f32>,  // 카메라 오른쪽, w = 안쪽 선 진하기
    up: vec4<f32>,     // 카메라 위, w = 번짐 세기
};

@group(0) @binding(3) var<uniform> ink: Ink;
@group(0) @binding(4) var t_bloom: texture_2d<f32>;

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

// 깊이 버퍼 값 → 눈에서의 거리 (m). 층 구간을 풀고 원근(DirectX 깊이 0..1)을 되돌린다.
fn distance_of(d: f32) -> f32 {
    let near = ink.proj.x;
    let far = ink.proj.y;
    if (d >= ink.spans2.z) {
        return far; // 하늘·배경
    }
    var span = ink.spans2.xy;
    if (d < ink.spans.z) {
        span = ink.spans.xy;
    } else if (d < ink.spans2.x) {
        span = ink.spans.zw;
    }
    let ndc = clamp((d - span.x) / max(span.y, 1e-6), 0.0, 1.0);
    return near * far / max(far - ndc * (far - near), 1e-6);
}

fn clamp_px(px: vec2<i32>) -> vec2<i32> {
    return clamp(px, vec2<i32>(0), vec2<i32>(ink.fade.zw) - vec2<i32>(1));
}

// 렌더 픽셀 → 뷰 공간 점 (오른손, -z 가 앞).
fn view_point(px: vec2<i32>) -> vec3<f32> {
    let p = clamp_px(px);
    let dist = distance_of(textureLoad(t_depth, p, 0));
    let uv = (vec2<f32>(p) + 0.5) / ink.fade.zw;
    let t = ink.proj.z;
    return vec3<f32>((uv.x * 2.0 - 1.0) * dist * t * ink.proj.w, (1.0 - uv.y * 2.0) * dist * t, -dist);
}

// 한 축(a — 가운데 — b)의 선 세기.
fn edge(a: vec3<f32>, c: vec3<f32>, b: vec3<f32>) -> f32 {
    let dc = -c.z;
    // 역깊이 2차 차분 (가운데 기준 상대값). 음수 = 가운데가 앞쪽으로 튀어나옴
    let lap = dc / -a.z + dc / -b.z - 2.0;
    let th = ink.params.y;
    let silhouette = smoothstep(th, th * 2.0, -lap);
    // 큰 단차에서는 꺾임을 보지 않는다 (기울기가 의미 없다). 들어간 모서리(벽과 바닥)도 역깊이 차분이
    // 조금 생기므로 문턱을 실루엣보다 훨씬 높게 둔다 — 낮으면 그 선이 점선으로 끊긴다.
    let planar = 1.0 - smoothstep(0.15, 0.3, abs(lap));
    // 화면 가장자리에서는 표본이 가운데와 겹친다 (좌표를 잘라서) — 그 축은 꺾임 없음으로
    let da = c - a;
    let db = b - c;
    let la = length(da);
    let lb = length(db);
    let cosine = select(1.0, dot(da, db) / max(la * lb, 1e-12), la > 1e-6 && lb > 1e-6);
    let crease = (1.0 - smoothstep(ink.params.z - 0.08, ink.params.z, cosine)) * planar;
    return max(silhouette, crease);
}

// 상하좌우 `o` 픽셀 떨어진 표본으로 본 선 세기.
fn edges_at(px: vec2<i32>, c: vec3<f32>, o: i32) -> f32 {
    let l = view_point(px - vec2<i32>(o, 0));
    let r = view_point(px + vec2<i32>(o, 0));
    let u = view_point(px - vec2<i32>(0, o));
    let d = view_point(px + vec2<i32>(0, o));
    return max(edge(l, c, r), edge(u, c, d));
}

// 월드 값 잡음 (0..1) — 격자 꼭짓점 해시를 부드럽게 섞는다.
fn hash3(p: vec3<f32>) -> f32 {
    return fract(sin(dot(p, vec3<f32>(127.1, 311.7, 74.7))) * 43758.5453);
}

fn noise3(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(mix(hash3(i), hash3(i + vec3<f32>(1.0, 0.0, 0.0)), u.x),
                mix(hash3(i + vec3<f32>(0.0, 1.0, 0.0)), hash3(i + vec3<f32>(1.0, 1.0, 0.0)), u.x), u.y);
    let b = mix(mix(hash3(i + vec3<f32>(0.0, 0.0, 1.0)), hash3(i + vec3<f32>(1.0, 0.0, 1.0)), u.x),
                mix(hash3(i + vec3<f32>(0.0, 1.0, 1.0)), hash3(i + vec3<f32>(1.0, 1.0, 1.0)), u.x), u.y);
    return mix(a, b, u.z);
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

// 색의 결 — 밝기로 나눈 색 (그늘·빛 단계는 결을 거의 바꾸지 않는다)
fn chroma(c: vec3<f32>) -> vec3<f32> {
    return c / max(luma(c), 0.04);
}

fn inner_edge(px: vec2<i32>, center: vec4<f32>, o: i32) -> f32 {
    if (center.a < 0.75) {
        return 0.0;
    }
    let k = chroma(center.rgb);
    let lc = log2(max(luma(center.rgb), 0.01));
    var best = 0.0;
    for (var i = 0; i < 2; i = i + 1) {
        let step = select(vec2<i32>(0, o), vec2<i32>(o, 0), i == 0);
        let n = textureLoad(t_scene, clamp_px(px + step), 0);
        if (n.a > 0.75) {
            let dk = length(chroma(n.rgb) - k);
            let dl = abs(log2(max(luma(n.rgb), 0.01)) - lc);
            best = max(best, max(smoothstep(0.6, 1.0, dk), smoothstep(2.0, 2.6, dl)));
        }
    }
    return best;
}

// 스스로 빛나는 픽셀인가 (알파 0.5).
fn glows(px: vec2<i32>) -> bool {
    return abs(textureLoad(t_scene, clamp_px(px), 0).a - 0.5) < 0.2;
}

// 불똥·궤적처럼 선 굵기보다 가는 빛 — 선을 그으면 통째로 검게 덮인다.
fn thin_glow(px: vec2<i32>, o: i32) -> bool {
    if (!glows(px)) {
        return false;
    }
    let x = vec2<i32>(o, 0);
    let y = vec2<i32>(0, o);
    return !(glows(px - x) || glows(px + x)) || !(glows(px - y) || glows(px + y));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let px = vec2<i32>(in.uv * ink.fade.zw);
    var rgb = textureSample(t_scene, s_scene, in.uv).rgb;
    // 번짐 — 스스로 빛나는 것만 (알파 표시로 골라 흐린 것)
    rgb = rgb + textureSample(t_bloom, s_scene, in.uv).rgb * ink.up.w;
    // 채도
    let lum = luma(rgb);
    rgb = max(mix(vec3<f32>(lum), rgb, ink.params.w), vec3<f32>(0.0));
    if (ink.color.a <= 0.0) {
        return vec4<f32>(rgb, 1.0);
    }

    let o = i32(ink.params.x);
    let c = view_point(px);
    var line = edges_at(px, c, o);
    // 손그림 흔들림 — 월드에 붙은 잡음으로 굵어지는 구간에서 한 픽셀 더 바깥까지 본다
    if (ink.eye.w > 0.0) {
        let fwd = cross(ink.up.xyz, ink.right.xyz);
        let world = ink.eye.xyz + ink.right.xyz * c.x + ink.up.xyz * c.y + fwd * (-c.z);
        let n = noise3(world * 1.7);
        let wide = smoothstep(0.45, 0.7, n) * ink.eye.w;
        if (wide > 0.0) {
            line = max(line, edges_at(px, c, o + 1) * wide);
        }
        // 잉크가 고르게 묻지 않은 듯 진하기도 살짝
        line = line * (1.0 - 0.25 * ink.eye.w * (1.0 - noise3(world * 4.0)));
    }
    // 모델 안쪽 선 (색 경계)
    if (ink.right.w > 0.0) {
        let center = textureLoad(t_scene, clamp_px(px), 0);
        line = max(line, inner_edge(px, center, max(o - 1, 1)) * ink.right.w);
    }
    if (line > 0.0 && thin_glow(px, o + 1)) {
        line = 0.0;
    }
    // 먼 곳은 깊이 잡음이 커서 옅게
    line = line * (1.0 - smoothstep(ink.fade.x, ink.fade.y, -c.z)) * ink.color.a;
    return vec4<f32>(mix(rgb, ink.color.rgb, clamp(line, 0.0, 1.0)), 1.0);
}
