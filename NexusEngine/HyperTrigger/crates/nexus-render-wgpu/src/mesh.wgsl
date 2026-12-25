// 3D 메쉬 — 툰 셰이딩 + 외곽선(뒤집은 껍질).
//
// 카메라·조명 유니폼은 쿼드 셰이더(quad.wgsl)와 같은 묶음을 쓴다 — 레이아웃이 같아야 한다.
// 재질은 조각(part)마다 인스턴스 값으로 들어온다: 같은 메쉬의 조각 하나가 드로우 콜 하나다.

struct Camera {
    view_proj: mat4x4<f32>,
    right: vec4<f32>,
    up:    vec4<f32>,
};

@group(0) @binding(0) var<uniform> camera: Camera;

const MAX_LIGHTS: u32 = 64u;

struct Light {
    pos_radius: vec4<f32>,
    color: vec4<f32>,
};

struct Lighting {
    ambient: vec4<f32>,   // 선형 주변광(반구면 하늘 쪽), w = 1 이면 켜짐
    params: vec4<f32>,    // x = 밝기 단계 수, y = 광원 수, z = 디더, w = 앞쪽의 굽지 않은 빛 수
    ground: vec4<f32>,    // 반구 주변광의 땅 쪽, w = 1 이면 반구
    fog: vec4<f32>,       // 안개 색, w = 1 이면 켜짐
    fog_range: vec4<f32>, // x = 시작, y = 끝 (m)
    cel: vec4<f32>,       // x = 단계 수, y = 빗금 진하기, z = 빗금 간격 (m), w = 1 이면 켜짐 (메쉬만)
    cel_shade: vec4<f32>, // 가장 어두운 단계의 그늘색 (선형)
    lights: array<Light, MAX_LIGHTS>,
};

@group(0) @binding(1) var<uniform> lighting: Lighting;

@group(1) @binding(0) var t_color: texture_2d<f32>;
@group(1) @binding(1) var s_color: sampler;

// 이번 프레임의 관절 묶음 (모델 공간 행렬, 묶기 자세 → 지금 자세). 스킨 없는 프레임은 단위 행렬 하나.
@group(2) @binding(0) var<storage, read> joints: array<mat4x4<f32>>;

struct Vertex {
    @location(0) pos:    vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv:     vec2<f32>,
    @location(11) joint: vec4<u32>,   // 영향을 주는 관절 넷 (메쉬 관절 번호)
    @location(12) weight: vec4<f32>,  // 가중치 — 합이 0 이면 스킨 없음
    @location(14) color: vec4<f32>,   // 선형 알베도 (보통 1)
    @location(15) light: vec4<f32>,   // 구운 빛 (선형), w = 1 이면 구운 정점
};

struct Instance {
    @location(3) m0: vec4<f32>,
    @location(4) m1: vec4<f32>,
    @location(5) m2: vec4<f32>,
    @location(6) m3: vec4<f32>,
    @location(7) base: vec4<f32>,    // 선형 색 (재질 × tint)
    @location(8) shade: vec4<f32>,   // 선형 그늘색, a = 1 이면 조명 없음(unlit)
    @location(9) outline: vec4<f32>, // 선형 외곽선 색, a = 두께 (m)
    @location(10) params: vec4<f32>, // x,y = 층의 깊이 구간, z = 장면 조명 받음, w = 컷아웃 기준 (0 = 없음)
    @location(13) skin: vec4<f32>,   // x = 관절 묶음 안 시작, y = 1 이면 스킨, z = 깊이 배율, w = 1 이면 화면 좌표(UI)
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) @interpolate(flat) base: vec4<f32>,
    @location(4) @interpolate(flat) shade: vec4<f32>,
    @location(5) @interpolate(flat) params: vec4<f32>,
    @location(6) @interpolate(flat) sun: vec3<f32>,
    @location(7) color: vec4<f32>,
    @location(8) light: vec4<f32>,
    @location(9) view_w: f32,
};

fn model_of(inst: Instance) -> mat4x4<f32> {
    return mat4x4<f32>(inst.m0, inst.m1, inst.m2, inst.m3);
}

// 모델 행렬 × 이 정점의 스킨 행렬 (가중 합). 스킨이 없으면 모델 행렬 그대로.
fn placed(v: Vertex, inst: Instance) -> mat4x4<f32> {
    let model = model_of(inst);
    let total = v.weight.x + v.weight.y + v.weight.z + v.weight.w;
    if (inst.skin.y < 0.5 || total <= 0.0) {
        return model;
    }
    let base = u32(inst.skin.x);
    let s = joints[base + v.joint.x] * v.weight.x
          + joints[base + v.joint.y] * v.weight.y
          + joints[base + v.joint.z] * v.weight.z
          + joints[base + v.joint.w] * v.weight.w;
    return model * s * (1.0 / total);
}

// 층 구간으로 깊이를 눌러 넣는다 — 쿼드와 같은 식이라 같은 층의 스프라이트와 실제 깊이로 섞인다.
fn to_clip(world: vec3<f32>, span: vec2<f32>, depth: f32) -> vec4<f32> {
    // 화면 좌표 메쉬는 z 가 픽셀이라 투영의 깊이 범위(±1)에 맞게 줄인다 (월드는 1)
    var clip = camera.view_proj * vec4<f32>(world.xy, world.z * depth, 1.0);
    // 원근이면 w != 1 이라 NDC 깊이(z/w)를 구간에 눌러 넣은 뒤 w 를 다시 곱한다 (정사영은 w = 1 이라 같다).
    // w 로 나누지 않는다 — 눈과 같은 평면의 정점(w = 0)에서 삼각형이 통째로 사라진다
    clip.z = span.x * clip.w + clip.z * span.y;
    return clip;
}

@vertex
fn vs_mesh(v: Vertex, inst: Instance) -> VsOut {
    let model = placed(v, inst);
    let world = (model * vec4<f32>(v.pos, 1.0)).xyz;
    var out: VsOut;
    out.clip = to_clip(world, inst.params.xy, inst.skin.z);
    out.world = world;
    // 균일 배율만 쓴다 — 법선을 모델 행렬로 돌리고 다시 단위로.
    out.normal = normalize((model * vec4<f32>(v.normal, 0.0)).xyz);
    out.uv = v.uv;
    out.base = inst.base;
    out.shade = inst.shade;
    out.params = inst.params;
    out.sun = sun_dir(inst.skin.w);
    out.color = v.color;
    out.light = v.light;
    out.view_w = out.clip.w;
    return out;
}

// 외곽선: 법선 방향으로 부풀린 껍질의 뒷면만 그린다 (파이프라인이 앞면을 버린다).
@vertex
fn vs_outline(v: Vertex, inst: Instance) -> VsOut {
    let model = placed(v, inst);
    let n = normalize((model * vec4<f32>(v.normal, 0.0)).xyz);
    let world = (model * vec4<f32>(v.pos, 1.0)).xyz + n * inst.outline.a;
    var out: VsOut;
    out.clip = to_clip(world, inst.params.xy, inst.skin.z);
    out.world = world;
    out.normal = n;
    out.uv = v.uv;
    out.base = vec4<f32>(inst.outline.rgb, 1.0);
    out.shade = inst.shade;
    out.params = inst.params;
    out.sun = sun_dir(inst.skin.w);
    out.color = v.color;
    out.light = v.light;
    out.view_w = out.clip.w;
    return out;
}

// 햇빛 방향 (정점 단계에서 — 카메라 유니폼은 정점 단계만 본다) — 화면 기준 왼쪽 위 앞에서. 카메라 축으로 만들어 시점이 바뀌어도 같은 쪽이 밝다.
fn sun_dir(screen: f32) -> vec3<f32> {
    let right = camera.right.xyz;
    let up = camera.up.xyz;
    // 화면 좌표는 위아래가 뒤집혀 있어 보는 쪽이 +z 다
    let toward_viewer = cross(right, up) * select(1.0, -1.0, screen > 0.5);
    return normalize(up * 0.65 + toward_viewer * 0.55 - right * 0.45);
}

// 점광원 합. `skip_baked` 면 구운 표면이 이미 품은 빛은 뺀다 — 두 번 더하지 않게.
// 렌더러가 굽지 않은 빛을 앞쪽 params.w 개에 몰아 두므로, 구운 표면은 그만큼만 훑는다 (픽셀당 반복이 짧다).
fn point_lights(p: vec3<f32>, skip_baked: bool) -> vec3<f32> {
    var add = vec3<f32>(0.0);
    var count = min(u32(lighting.params.y), MAX_LIGHTS);
    if (skip_baked) {
        count = min(u32(lighting.params.w), count);
    }
    for (var i = 0u; i < count; i = i + 1u) {
        let light = lighting.lights[i];
        let r = light.pos_radius.w;
        let dist = distance(p, light.pos_radius.xyz);
        if (dist < r) {
            let t = 1.0 - dist / r;
            add = add + light.color.rgb * (t * t);
        }
    }
    return add;
}

// 주변광 — 반구 주변광이 켜져 있으면 위(하늘)와 아래(땅) 사이를 법선으로 섞는다.
fn ambient_light(n: vec3<f32>) -> vec3<f32> {
    if (lighting.ground.w > 0.5) {
        return mix(lighting.ground.rgb, lighting.ambient.rgb, n.z * 0.5 + 0.5);
    }
    return lighting.ambient.rgb;
}

// 합성 패스(잉크·번짐)가 도는 프레임에 색 알파로 남기는 표시 — 1 = 모델(안쪽 선을 긋는다),
// 0.5 = 스스로 빛남(번진다), 0 = 구운 지형·하늘(어느 쪽도 아님). 합성 패스가 없으면 늘 1.
fn post_flag(in: VsOut) -> f32 {
    if (lighting.cel_shade.w < 0.5) {
        return 1.0;
    }
    if (in.params.x >= 0.98) {
        return 0.0;
    }
    if (in.shade.a > 0.5) {
        return 0.5;
    }
    if (in.light.w > 0.5) {
        return 0.0;
    }
    return 1.0;
}

// 배경 층(하늘 — 깊이 구간이 0.98 뒤)은 안개를 받지 않는다: 하늘 자체가 안개 너머다.
fn fogged_in(in: VsOut, rgb: vec3<f32>) -> vec3<f32> {
    if (in.params.x >= 0.98) {
        return rgb;
    }
    return fogged(rgb, in.view_w);
}

// 거리 안개 — 꺼졌으면 그대로. `w` 는 보는 쪽 깊이(원근의 clip.w = 눈에서의 거리).
fn fogged(rgb: vec3<f32>, w: f32) -> vec3<f32> {
    if (lighting.fog.w < 0.5) {
        return rgb;
    }
    let range = max(lighting.fog_range.y - lighting.fog_range.x, 1e-3);
    let f = clamp((w - lighting.fog_range.x) / range, 0.0, 1.0);
    return mix(rgb, lighting.fog.rgb, f);
}

// 장면 조명 (주변광 + 점광원) — 꺼졌으면 1. 쿼드 셰이더와 같은 감쇠·단계 끊기.
fn scene_light(p: vec3<f32>, n: vec3<f32>, lit: f32) -> vec3<f32> {
    if (lighting.ambient.w < 0.5 || lit < 0.5) {
        return vec3<f32>(1.0);
    }
    var add = point_lights(p, false);
    let steps = lighting.params.x;
    let k = max(max(add.r, add.g), add.b);
    if (steps > 0.5 && k > 1e-4) {
        let kp = pow(min(k, 2.0), 1.0 / 2.2);
        let q = max(floor(kp * steps + 0.5), 0.0) / steps;
        add = add * (pow(q, 2.2) / k);
    }
    return min(ambient_light(n) + add, vec3<f32>(2.0));
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

// 빗금 (0..1) — 월드 대각선 좌표 `h`(주기 1)의 선. `hw` 는 픽셀당 `h` 변화량: 화면에서 촘촘해지면 옅어진다(무아레 방지).
fn hatch_mask(h: f32, hw: f32) -> f32 {
    let d = abs(fract(h) - 0.5);
    let half = 0.16;
    let line = 1.0 - smoothstep(half - hw, half + hw, d);
    return line * (1.0 - smoothstep(0.2, 0.45, hw));
}

// 셀 단계 — 선형 빛을 지각 명도 `bands` 단계로 끊는다. 돌려주는 x = 빛 배수, y = 가장 어두운 단계 정도(0..1).
// `tw` 는 단계 좌표의 픽셀당 변화량 — 경계를 한 픽셀 폭으로 부드럽게(계단 깨짐 없이).
fn cel_band(light: vec3<f32>, tw: f32) -> vec2<f32> {
    let bands = lighting.cel.x;
    let lum = max(luma(light), 1e-4);
    let p = pow(lum, 1.0 / 2.2);
    let t = p * bands;
    let i = floor(t);
    let up = clamp((t - i - (1.0 - tw)) / max(tw, 1e-4), 0.0, 1.0);
    var level = min((i + 1.0 + up) / bands, 1.0);
    if (p >= 1.0) {
        level = p; // 등불 옆처럼 1 을 넘는 밝음은 그대로
    }
    let dark = select(0.0, 1.0 - up, i < 0.5);
    return vec2<f32>(pow(level, 2.2) / lum, dark);
}

fn shaded(in: VsOut, front: bool) -> vec4<f32> {
    let tex = textureSample(t_color, s_color, in.uv);
    // 미분은 갈림길 앞에서 (WGSL 균일 흐름 규칙) — 셀 단계 경계 폭과 빗금 좌표
    let cel_on = lighting.cel.w > 0.5;
    let tb = pow(min(max(luma(in.light.rgb), 1e-4), 1.0), 1.0 / 2.2) * lighting.cel.x;
    let tw = fwidth(tb);
    let h = dot(in.world, vec3<f32>(1.0)) / max(lighting.cel.z, 0.01);
    let hw = fwidth(h);
    // 정점 색(알베도)도 곱한다 — 보통 메쉬는 1
    var c = tex * in.base * in.color;
    if (in.shade.a > 0.5) {
        return c; // 조명 없음 — 눈·입 그림
    }
    // 뒷면(양면 재질)은 법선을 뒤집어 본다
    var n = normalize(in.normal);
    if (!front) {
        n = -n;
    }
    // 구운 빛 — 정점에 미리 계산한 빛(그림자·AO 포함) + 구워지지 않은 점광원(총구 섬광 등)
    if (in.light.w > 0.5) {
        var dynamic_light = vec3<f32>(0.0);
        if (lighting.ambient.w > 0.5 && in.params.z > 0.5) {
            dynamic_light = point_lights(in.world, true);
        }
        let light = min(in.light.rgb + dynamic_light, vec3<f32>(3.0));
        if (cel_on) {
            let band = cel_band(light, tw);
            let tint = mix(vec3<f32>(1.0), lighting.cel_shade.rgb, band.y);
            let hat = hatch_mask(h, hw) * lighting.cel.y * band.y;
            return vec4<f32>(c.rgb * light * band.x * tint * (1.0 - 0.55 * hat), c.a);
        }
        return vec4<f32>(c.rgb * light, c.a);
    }
    let ndl = dot(n, in.sun);
    // 툰 — 명암 경계를 좁게 (두 단계)
    let f = smoothstep(-0.04, 0.04, ndl + 0.1);
    var rgb = mix(in.shade.rgb * tex.rgb * in.color.rgb, c.rgb, f)
        * scene_light(in.world, n, in.params.z);
    if (cel_on) {
        // 툰 그늘 쪽에만 빗금
        rgb = rgb * (1.0 - 0.5 * hatch_mask(h, hw) * lighting.cel.y * (1.0 - f));
    }
    return vec4<f32>(rgb, c.a);
}

@fragment
fn fs_mesh(in: VsOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let c = shaded(in, front);
    if (in.params.w > 0.0 && c.a < in.params.w) {
        discard;
    }
    return vec4<f32>(fogged_in(in, c.rgb), post_flag(in));
}

@fragment
fn fs_mesh_blend(in: VsOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let c = shaded(in, front);
    if (c.a <= 0.003) {
        discard;
    }
    return vec4<f32>(fogged_in(in, c.rgb), c.a);
}

@fragment
fn fs_outline(in: VsOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    return vec4<f32>(fogged(in.base.rgb * scene_light(in.world, n, in.params.z), in.view_w), 1.0);
}
