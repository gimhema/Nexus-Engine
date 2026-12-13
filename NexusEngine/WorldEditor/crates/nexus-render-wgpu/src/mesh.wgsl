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
    ambient: vec4<f32>,
    params: vec4<f32>,
    lights: array<Light, MAX_LIGHTS>,
};

@group(0) @binding(1) var<uniform> lighting: Lighting;

@group(1) @binding(0) var t_color: texture_2d<f32>;
@group(1) @binding(1) var s_color: sampler;

struct Vertex {
    @location(0) pos:    vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv:     vec2<f32>,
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
};

fn model_of(inst: Instance) -> mat4x4<f32> {
    return mat4x4<f32>(inst.m0, inst.m1, inst.m2, inst.m3);
}

// 층 구간으로 깊이를 눌러 넣는다 — 쿼드와 같은 식이라 같은 층의 스프라이트와 실제 깊이로 섞인다.
fn to_clip(world: vec3<f32>, span: vec2<f32>) -> vec4<f32> {
    var clip = camera.view_proj * vec4<f32>(world, 1.0);
    clip.z = span.x + clip.z * span.y;
    return clip;
}

@vertex
fn vs_mesh(v: Vertex, inst: Instance) -> VsOut {
    let model = model_of(inst);
    let world = (model * vec4<f32>(v.pos, 1.0)).xyz;
    var out: VsOut;
    out.clip = to_clip(world, inst.params.xy);
    out.world = world;
    // 균일 배율만 쓴다 — 법선을 모델 행렬로 돌리고 다시 단위로.
    out.normal = normalize((model * vec4<f32>(v.normal, 0.0)).xyz);
    out.uv = v.uv;
    out.base = inst.base;
    out.shade = inst.shade;
    out.params = inst.params;
    out.sun = sun_dir();
    return out;
}

// 외곽선: 법선 방향으로 부풀린 껍질의 뒷면만 그린다 (파이프라인이 앞면을 버린다).
@vertex
fn vs_outline(v: Vertex, inst: Instance) -> VsOut {
    let model = model_of(inst);
    let n = normalize((model * vec4<f32>(v.normal, 0.0)).xyz);
    let world = (model * vec4<f32>(v.pos, 1.0)).xyz + n * inst.outline.a;
    var out: VsOut;
    out.clip = to_clip(world, inst.params.xy);
    out.world = world;
    out.normal = n;
    out.uv = v.uv;
    out.base = vec4<f32>(inst.outline.rgb, 1.0);
    out.shade = inst.shade;
    out.params = inst.params;
    out.sun = sun_dir();
    return out;
}

// 햇빛 방향 (정점 단계에서 — 카메라 유니폼은 정점 단계만 본다) — 화면 기준 왼쪽 위 앞에서. 카메라 축으로 만들어 시점이 바뀌어도 같은 쪽이 밝다.
fn sun_dir() -> vec3<f32> {
    let right = camera.right.xyz;
    let up = camera.up.xyz;
    let toward_viewer = cross(right, up);
    return normalize(up * 0.65 + toward_viewer * 0.55 - right * 0.45);
}

// 장면 조명 (주변광 + 점광원) — 꺼졌으면 1. 쿼드 셰이더와 같은 감쇠·단계 끊기.
fn scene_light(p: vec3<f32>, lit: f32) -> vec3<f32> {
    if (lighting.ambient.w < 0.5 || lit < 0.5) {
        return vec3<f32>(1.0);
    }
    var add = vec3<f32>(0.0);
    let count = min(u32(lighting.params.y), MAX_LIGHTS);
    for (var i = 0u; i < count; i = i + 1u) {
        let light = lighting.lights[i];
        let r = light.pos_radius.w;
        let dist = distance(p, light.pos_radius.xyz);
        if (dist < r) {
            let t = 1.0 - dist / r;
            add = add + light.color.rgb * (t * t);
        }
    }
    let steps = lighting.params.x;
    let k = max(max(add.r, add.g), add.b);
    if (steps > 0.5 && k > 1e-4) {
        let kp = pow(min(k, 2.0), 1.0 / 2.2);
        let q = max(floor(kp * steps + 0.5), 0.0) / steps;
        add = add * (pow(q, 2.2) / k);
    }
    return min(lighting.ambient.rgb + add, vec3<f32>(2.0));
}

fn shaded(in: VsOut, front: bool) -> vec4<f32> {
    let tex = textureSample(t_color, s_color, in.uv);
    var c = tex * in.base;
    if (in.shade.a > 0.5) {
        return c; // 조명 없음 — 눈·입 그림
    }
    // 뒷면(양면 재질)은 법선을 뒤집어 본다
    var n = normalize(in.normal);
    if (!front) {
        n = -n;
    }
    let ndl = dot(n, in.sun);
    // 툰 — 명암 경계를 좁게 (두 단계)
    let f = smoothstep(-0.04, 0.04, ndl + 0.1);
    let rgb = mix(in.shade.rgb * tex.rgb, c.rgb, f) * scene_light(in.world, in.params.z);
    return vec4<f32>(rgb, c.a);
}

@fragment
fn fs_mesh(in: VsOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let c = shaded(in, front);
    if (in.params.w > 0.0 && c.a < in.params.w) {
        discard;
    }
    return vec4<f32>(c.rgb, 1.0);
}

@fragment
fn fs_mesh_blend(in: VsOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let c = shaded(in, front);
    if (c.a <= 0.003) {
        discard;
    }
    return c;
}

@fragment
fn fs_outline(in: VsOut) -> @location(0) vec4<f32> {
    return vec4<f32>(in.base.rgb * scene_light(in.world, in.params.z), 1.0);
}
