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

// 이번 프레임의 관절 묶음 (모델 공간 행렬, 묶기 자세 → 지금 자세). 스킨 없는 프레임은 단위 행렬 하나.
@group(2) @binding(0) var<storage, read> joints: array<mat4x4<f32>>;

struct Vertex {
    @location(0) pos:    vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv:     vec2<f32>,
    @location(11) joint: vec4<u32>,   // 영향을 주는 관절 넷 (메쉬 관절 번호)
    @location(12) weight: vec4<f32>,  // 가중치 — 합이 0 이면 스킨 없음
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
    clip.z = span.x + clip.z * span.y;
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
