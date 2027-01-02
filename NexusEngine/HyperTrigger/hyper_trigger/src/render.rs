//! 월드 → 렌더 명령.
//!
//! | | |
//! |---|---|
//! | 지형 | 구운 정적 메쉬([`crate::bake`]) 하나 — 그림자·AO·광원이 정점에 들어 있다. 굽기 전에는 단위 큐브를 늘여 그린다 |
//! | 적·1인칭 총 | 단위 큐브 — 툰 두 단계 + 반구 주변광 + 실시간 점광원 |
//! | 탄 궤적·목표·총구 섬광 | 빛 받지 않는 큐브 |
//! | 햇빛 방향 | 렌더러는 툰 햇빛을 `SetCamera` 의 `right`/`up` 으로 정한다 — 카메라 축이 아니라 **명세의 해 방향이 나오게 만든 축**을 넘긴다([`sun_basis`]). 그래야 캐릭터의 밝은 쪽이 구운 그림자와 맞는다 |
//! | 점광원 | 명세의 광원은 이미 구웠으므로 `baked` 로 보낸다 — 구운 지형은 건너뛰고 캐릭터만 받는다. 카메라에 가까운 [`MAX_LIVE_LIGHTS`] 개만 |
//! | 안개 | 명세의 거리 안개 — 메쉬 셰이더가 깊이로 섞는다 |
//! | 1인칭 총 | 표시 층(`Overlay`) — 벽에 파묻혀도 늘 앞에 보인다 |

use nexus_core::glam::Mat3;
use nexus_core::{Camera3d, Mat4, Quat, Vec3};
use nexus_render::{
    Bloom, Cel, DrawLayer, Fog, Ink, Lighting, MeshAlpha, MeshDesc, MeshId, MeshPart, MeshVertex,
    PointLight, RenderCommand, TextureId,
};

use crate::bake::ProbeGrid;
use crate::fx::{Play, Stage};
use crate::models::LoadedModel;
use crate::models::ModelLibrary;
use crate::sim::cues::{Cue, When};
use crate::sim::helper::Duty;
use crate::sim::parkour::Hold;
use crate::sim::posts::{Post, PostKind, TURRET_EYE};
use crate::sim::tools::{Device, MINI_EYE};
use crate::sim::{ImpactKind, JOIN_TIME, MARK_LIFE, Projectile, State, World};
use crate::spec::{Element, FogSpec, GameSpec, GoalKind, StyleSpec};

/// 올려 둔 메쉬.
#[derive(Clone, Copy, Debug)]
pub struct Meshes {
    pub lit: MeshId,
    pub glow: MeshId,
    /// 블롭 그림자 판.
    pub shadow: MeshId,
    /// 공 — 이펙트 조각·투사체. 재질 하나라 큐브(면마다 하나, 여섯)보다 싸다.
    pub ball: MeshId,
    pub ball_glow: MeshId,
}

/// 단위 큐브(중심 원점, 한 변 1m) — 면마다 정점 넷(법선이 면마다 달라야 한다).
#[must_use]
pub fn cube_geometry() -> (Vec<MeshVertex>, Vec<u32>) {
    let faces: [([f32; 3], [f32; 3], [f32; 3]); 6] = [
        // (법선, u 축, v 축)
        ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        ([-1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ];
    let mut vertices = Vec::with_capacity(24);
    let mut indices = Vec::with_capacity(36);
    for (n, u, v) in faces {
        let (n, u, v) = (Vec3::from(n), Vec3::from(u), Vec3::from(v));
        let base = vertices.len() as u32;
        for (su, sv) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let p = (n + u * su + v * sv) * 0.5;
            vertices.push(MeshVertex {
                pos: p.to_array(),
                normal: n.to_array(),
                uv: [(su + 1.0) * 0.5, (1.0 - sv) * 0.5],
                ..MeshVertex::default()
            });
        }
        // u × v = n 이라 (0,1,2) 가 바깥에서 볼 때 반시계
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    (vertices, indices)
}

/// 면마다 밝기 — [`cube_geometry`] 의 면 순서(+X, -X, +Y, -Y, +Z, -Z).
///
/// 툰 두 단계만으로는 햇빛 쪽 면이 모두 같은 밝기라 상자 모서리가 사라진다. 윗면을 가장 밝게, 옆면을 조금씩
/// 어둡게 깔아 두면 어느 쪽에서 봐도 면이 갈린다.
pub const FACE_SHADE: [f32; 6] = [0.84, 0.78, 0.9, 0.72, 1.0, 0.55];

/// 큐브의 재질 — 면 하나가 조각 하나. `glow` 면 빛을 받지 않고 면 밝기도 같다(스스로 빛나는 것).
#[must_use]
pub fn cube_parts(glow: bool) -> [MeshPart; 6] {
    std::array::from_fn(|face| {
        let k = if glow { 1.0 } else { FACE_SHADE[face] };
        cube_part(face, k, glow)
    })
}

fn cube_part(face: usize, k: f32, glow: bool) -> MeshPart {
    MeshPart {
        first: face as u32 * 6,
        count: 6,
        texture: TextureId::WHITE,
        color: [k, k, k, 1.0],
        // 그늘은 살짝 푸르게 — 틴트(블록 색)가 곱해진다
        shade: [0.6 * k, 0.62 * k, 0.72 * k],
        alpha: MeshAlpha::Opaque,
        unlit: glow,
        double_sided: false,
        outline: None,
        dyed: false,
    }
}

/// 구운 지형의 재질 — 색과 빛은 정점에 있다(알베도 × 구운 빛). 외곽선 없음.
#[must_use]
pub fn baked_part(first: u32, count: u32, (texture, gain): (TextureId, f32)) -> MeshPart {
    let [r, g, b] = encode(Vec3::splat(gain));
    MeshPart {
        first,
        count,
        texture,
        color: [r, g, b, 1.0],
        shade: [1.0; 3],
        alpha: MeshAlpha::Opaque,
        unlit: false,
        double_sided: false,
        outline: None,
        dyed: false,
    }
}

#[must_use]
pub fn cube_desc<'a>(
    label: &'a str,
    vertices: &'a [MeshVertex],
    indices: &'a [u32],
    parts: &'a [MeshPart],
) -> MeshDesc<'a> {
    MeshDesc {
        label,
        vertices,
        indices,
        parts,
    }
}

/// 틴트는 **sRGB** 다 — 렌더러가 선형으로 바꿔 재질 색에 곱한다(구운 정점 색은 처음부터 선형).
fn tint(c: [f32; 3]) -> [f32; 4] {
    [c[0], c[1], c[2], 1.0]
}

fn draw(mesh: MeshId, transform: Mat4, color: [f32; 3]) -> RenderCommand {
    draw_tinted(mesh, transform, tint(color))
}

fn draw_tinted(mesh: MeshId, transform: Mat4, tint: [f32; 4]) -> RenderCommand {
    RenderCommand::DrawMesh {
        mesh,
        transform,
        tint,
        joints: None,
        dye: [1.0; 4],
    }
}

/// 캐릭터(굽지 않는 메쉬)가 받는 주변광 (선형) — 구운 지형과 밝기가 맞게 굽기와 같은 비율을 쓴다.
///
/// 툰 셰이딩은 해의 세기를 모르고 밝은 쪽/그늘 쪽만 가른다. 그래서 해 몫(그림자 없이, 평균적인 기울기 0.7)을
/// 주변광에 미리 더해 둔다 — 낮에 캐릭터만 어두워 보이지 않게.
fn character_ambient(spec: &GameSpec) -> Vec3 {
    let env = &spec.environment;
    let mut light = crate::bake::linear(env.ambient) * crate::bake::SKY_GAIN * 1.4;
    if env.sun.intensity > 0.0 && env.sun.elevation_deg > 0.0 {
        light +=
            crate::bake::linear(env.sun.color) * (env.sun.intensity * crate::bake::SUN_GAIN * 0.7);
    }
    light
}

/// 선형 → sRGB (렌더러의 조명 값은 sRGB 로 받는다). 0..1 로 자른다 — 조명 색용.
fn srgb(l: Vec3) -> [f32; 3] {
    encode(l.clamp(Vec3::ZERO, Vec3::ONE))
}

/// 선형 → sRGB 식, **자르지 않는다** — 틴트는 렌더러가 자르지 않고 선형으로 되돌리므로 1 을 넘는 값이
/// 그대로 배율이 된다(어두운 장면의 밝은 등불 아래 캐릭터).
fn encode(l: Vec3) -> [f32; 3] {
    let f = |v: f32| {
        let v = v.max(0.0);
        if v <= 0.003_130_8 {
            v * 12.92
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        }
    };
    [f(l.x), f(l.y), f(l.z)]
}

/// 눈 자리의 대략적인 밝기 (선형) — 표시 층은 장면 조명을 받지 않으므로 1인칭 총에 직접 곱한다.
/// 캐릭터 주변광 + 가까운 광원(그림자 없이). 정확할 필요는 없다 — 어두운 장면에서 총만 밝지 않으면 된다.
fn light_at_eye(spec: &GameSpec, eye: Vec3) -> Vec3 {
    let mut light = character_ambient(spec);
    for l in &spec.lights {
        let d = Vec3::from(l.pos).distance(eye);
        if d < l.radius {
            let t = 1.0 - d / l.radius;
            light += crate::bake::linear(l.color) * (l.intensity * t * t);
        }
    }
    light.min(Vec3::splat(1.5))
}

fn boxed(center: Vec3, size: Vec3) -> Mat4 {
    Mat4::from_scale_rotation_translation(size, Quat::IDENTITY, center)
}

/// 두 점을 잇는 가는 막대.
fn beam(from: Vec3, to: Vec3, width: f32) -> Option<Mat4> {
    let d = to - from;
    let len = d.length();
    if len < 1e-3 {
        return None;
    }
    let rot = Quat::from_rotation_arc(Vec3::X, d / len);
    Some(Mat4::from_scale_rotation_translation(
        Vec3::new(len, width, width),
        rot,
        (from + to) * 0.5,
    ))
}

/// 공 (중심 원점, 지름 1m) — 각이 보이는 낮은 조각 수.
#[must_use]
pub fn ball_geometry() -> (Vec<MeshVertex>, Vec<u32>) {
    const RINGS: u32 = 6;
    const SEGMENTS: u32 = 10;
    let (template, _) = cube_geometry();
    let mut vertices = Vec::new();
    for ring in 0..=RINGS {
        let (sin, cos) = (std::f32::consts::PI * ring as f32 / RINGS as f32).sin_cos();
        for seg in 0..=SEGMENTS {
            let (sa, ca) = (std::f32::consts::TAU * seg as f32 / SEGMENTS as f32).sin_cos();
            let n = Vec3::new(sin * ca, sin * sa, cos);
            let mut v = template[0];
            v.pos = (n * 0.5).to_array();
            v.normal = n.to_array();
            vertices.push(v);
        }
    }
    let mut indices = Vec::new();
    for ring in 0..RINGS {
        for seg in 0..SEGMENTS {
            let a = ring * (SEGMENTS + 1) + seg;
            let b = a + SEGMENTS + 1;
            indices.extend([a, b, b + 1, a, b + 1, a + 1]);
        }
    }
    (vertices, indices)
}

/// 공의 재질.
#[must_use]
pub fn ball_part(count: u32, glow: bool) -> MeshPart {
    MeshPart {
        count,
        ..cube_part(0, 1.0, glow)
    }
}

/// 늘인 공 — `dir` 쪽 길이 `len`, 굵기 `width`.
fn streak(center: Vec3, dir: Vec3, len: f32, width: f32) -> Mat4 {
    Mat4::from_scale_rotation_translation(
        Vec3::new(len, width, width),
        Quat::from_rotation_arc(Vec3::X, dir.normalize_or(Vec3::X)),
        center,
    )
}

#[allow(clippy::too_many_arguments)]
/// 모델이 있는 탄 — 중력을 받는 탄은 구르고, 곧은 탄은 날아가는 쪽을 본다.
fn draw_projectile(
    f: &Frame<'_>,
    meshes: Meshes,
    character: Vec3,
    p: &Projectile,
    (pos, dir): (Vec3, Vec3),
    model: &crate::models::LoadedModel,
    eye: Vec3,
    out: &mut Vec<RenderCommand>,
) {
    let age = (p.age - (1.0 - f.alpha) * (p.pos - p.prev_pos).length() / p.vel.length().max(1.0))
        .max(0.0);
    let facing = Quat::from_rotation_arc(Vec3::X, dir);
    let rolls = p.shot.gravity > 0.0;
    let rot = if rolls {
        // 앞으로 구르기 — 가로축은 나는 쪽과 위의 수직 (튕겨도 가로축은 그대로라 뒤집히지 않는다)
        let side = Vec3::Z.cross(dir).normalize_or(Vec3::Y);
        let flat = side.cross(Vec3::Z).normalize_or(Vec3::X);
        Quat::from_axis_angle(side, age * 14.0) * Quat::from_rotation_arc(Vec3::X, flat)
    } else {
        facing
    };
    let transform = Mat4::from_rotation_translation(rot, pos);
    let light = probe_factor(f.probes, pos, character);
    let c = p.shot.color;
    out.push(RenderCommand::DrawMesh {
        mesh: model.mesh,
        transform,
        tint: tint(lit_color([1.0; 3], light)),
        joints: None,
        dye: tint(c),
    });
    let back = model
        .node("trail", None, 0.0)
        .map_or(pos, |t| pos + facing * t.w_axis.truncate());
    let flown = p.vel.length() * age;
    // 빛 꼬리 — 로켓은 분사 불꽃처럼 깜빡인다
    let rocket = !rolls && p.shot.blast_radius > 0.0;
    let flicker = if rocket {
        0.8 + 0.3 * (age * 90.0).sin()
    } else {
        1.0
    };
    let (len, width) = if rolls {
        (0.5, 0.025)
    } else if rocket {
        (0.5 * flicker, 0.09)
    } else {
        (0.7, 0.1)
    };
    let len = len.min(flown);
    if len > 0.02 {
        out.push(draw(
            meshes.ball_glow,
            streak(back - dir * (len * 0.5), dir, len, width),
            if rocket { c } else { c.map(|v| v * 0.7) },
        ));
    }
    // 로켓 연기 — 지나온 길에 부풀며 옅어지는(작아지는) 덩어리
    if rocket {
        let puffs = if f.high { 6 } else { 3 };
        let lit = lit_color([0.7, 0.69, 0.72], light);
        // 길에 고정된 자리마다 하나 — 탄과 함께 미끄러지지 않게
        let gap = 0.55;
        let newest = ((flown - 0.6) / gap).floor();
        for n in 0..puffs {
            let at = (newest - n as f32) * gap;
            if at < 0.0 {
                break;
            }
            let behind = flown - at;
            let k = behind / (gap * (puffs + 1) as f32);
            let size = (0.1 + 0.16 * k) * (1.0 - k * k).max(0.0);
            // 눈앞의 연기는 조준점을 가린다 — 가까우면 그리지 않는다
            if size > 0.01 && (pos - dir * behind).distance(eye) > 4.0 {
                out.push(draw(
                    meshes.ball,
                    boxed(pos - dir * behind, Vec3::splat(size)),
                    lit,
                ));
            }
        }
    }
}

/// 3인칭 몸 — 대기와 걷기를 걷는 정도만큼 섞는다. 모델이 없으면 상자 둘.
fn draw_body(
    f: &Frame<'_>,
    meshes: Meshes,
    character: Vec3,
    out: &mut Vec<RenderCommand>,
    joints: &mut Vec<Mat4>,
) {
    let w = f.world;
    let Some(b) = w.body_pose(f.alpha) else {
        return;
    };
    // 벽에 밀려 카메라가 머리에 붙으면 몸속이 보인다 — 그리지 않는다
    let head = b.feet + Vec3::Z * crate::sim::EYE_HEIGHT;
    if f.camera.pos.distance(head) < 0.8 {
        return;
    }
    let factor = probe_factor(f.probes, b.feet + Vec3::Z, character);
    let tint = lit_color([1.0; 3], factor);
    out.push(RenderCommand::DrawMesh {
        mesh: meshes.shadow,
        transform: on_ground(w, b.feet, 1.5),
        tint: [1.0; 4],
        joints: None,
        dye: [1.0; 4],
    });
    let Some(model) = f.models.get(PLAYER_BODY) else {
        let rot = Quat::from_rotation_z(b.yaw);
        for (z, size) in [
            (0.72, Vec3::new(0.35, 0.5, 1.44)),
            (1.62, Vec3::splat(0.32)),
        ] {
            out.push(draw(
                meshes.lit,
                Mat4::from_scale_rotation_translation(size, rot, b.feet + Vec3::Z * z),
                lit_color([0.6, 0.25, 0.2], factor),
            ));
        }
        return;
    };
    let joints_at = model.skinned().then(|| {
        let looped = |name: &str, turns: f32| {
            let d = model.clip_duration(name).unwrap_or(1.0);
            model.pose(Some(name), turns.rem_euclid(1.0) * d)
        };
        let rest = model.clip_duration("idle").unwrap_or(1.0).max(1e-3);
        let idle = looped("idle", w.time / rest);
        let walk = looped("walk", b.stride / BODY_STRIDE);
        let at = joints.len() as u32;
        // 콘솔을 누르는 동안은 그 클립만
        if let Some((_, since)) = w.player.using.map(|(n, t)| (n, w.time - t))
            && let Some(d) = model.clip_duration("interact")
            && since < d
        {
            joints.extend(model.pose(Some("interact"), since));
            return at;
        }
        // 뛰고 떨어지고 내려앉는 클립이 있으면 그것만
        if let Some((clip, t)) = air_clip(&|n| model.clip_duration(n), &w.player, w.time) {
            joints.extend(model.pose(Some(clip), t));
            return at;
        }
        // 달리기 클립도 달린 거리로 넘긴다
        let walk: Vec<Mat4> = match model.clip_duration("run") {
            Some(d) if w.player.sprint > 0.0 => {
                let run = looped("run", b.stride / (crate::sim::body::BRISK_SPEED * d));
                let k = w.player.sprint.clamp(0.0, 1.0);
                (walk.iter().zip(&run))
                    .map(|(a, z)| *a * (1.0 - k) + *z * k)
                    .collect()
            }
            _ => walk,
        };
        joints.extend(
            idle.iter()
                .zip(&walk)
                .map(|(i, k)| *i * (1.0 - b.walk) + *k * b.walk),
        );
        at
    });
    out.push(RenderCommand::DrawMesh {
        mesh: model.mesh,
        transform: model.transform(b.feet, b.yaw, model.height()),
        tint: [tint[0], tint[1], tint[2], 1.0],
        joints: joints_at,
        dye: [1.0; 4],
    });
}

/// 3인칭 몸이 공중에 있을 때의 클립 — 뛰기 → 떨어지기 되풀이 → 내려앉기. 없는 클립은 건너뛴다.
fn air_clip(
    duration: &dyn Fn(&str) -> Option<f32>,
    p: &crate::sim::Player,
    now: f32,
) -> Option<(&'static str, f32)> {
    let once = |name: &'static str, since: f32| {
        let d = duration(name)?;
        (0.0..d).contains(&since).then_some((name, since))
    };
    if p.on_ground {
        // 걸어 나가면 바로 걷는다
        let still = p.vel.truncate().length() < 0.5;
        return once("land", now - p.landed_at).filter(|_| still);
    }
    let jumped = p.jumped_at > p.landed_at;
    once("jump", now - p.jumped_at).or_else(|| {
        // 턱을 내려설 때마다 떨어지는 자세가 되지 않게
        let falling = jumped || p.vel.z < -3.0;
        let d = duration("fall").filter(|_| falling)?.max(1e-3);
        Some(("fall", now.rem_euclid(d)))
    })
}

/// 「허수아비」 의 미끼 — 비치는 전신. 사라질 때 옅어진다. 모델이 없으면 빛나는 기둥.
/// 함선 모듈의 자세 — 대기·작업·발사·고장 클립. 포탑은 그 위에 `yaw`·`pitch` 뼈를 겨눈 쪽으로 돌린다.
fn module_pose(model: &LoadedModel, q: &Post, yaw: f32, now: f32) -> Vec<Mat4> {
    let long = |clip: &str| model.clip_duration(clip).filter(|d| *d > 0.0);
    let since = now - q.deployed_at;
    if !q.broken
        && let Some(d) = long("deploy")
        && since < d
    {
        return model.pose(Some("deploy"), since.max(0.0));
    }
    let shot = now - q.turret.fired_at;
    let (clip, time) = match (long("broken"), long("fire"), long("work")) {
        // 무너진 채로 멈춘다. 불러왔을 때부터 고장이면 이미 무너져 있다
        (Some(d), ..) if q.broken => ("broken", (now - q.hit_at).min(d - 1e-3)),
        (_, Some(d), _) if shot < d => ("fire", shot),
        (_, _, Some(d)) => ("work", now.rem_euclid(d)),
        _ => ("idle", now.rem_euclid(long("idle").unwrap_or(1.0))),
    };
    let mut pose = model.pose(Some(clip), time);
    if !matches!(q.kind, PostKind::Turret | PostKind::Gadget) || q.broken {
        return pose;
    }
    let pivot = |name: &str| {
        let at = model.node(name, Some(clip), time)?;
        Some(at.transform_point3(Vec3::ZERO))
    };
    let around = |p: Vec3, r: Quat| {
        Mat4::from_translation(p) * Mat4::from_quat(r) * Mat4::from_translation(-p)
    };
    let (Some(neck), Some(axle)) = (pivot("yaw"), pivot("pitch")) else {
        return pose;
    };
    let turn = around(neck, Quat::from_rotation_z(q.turret.yaw - yaw));
    let lift = turn * around(axle, Quat::from_rotation_y(-q.turret.pitch));
    for (name, by) in [("yaw", turn), ("pitch", lift), ("barrels", lift)] {
        if let Some(m) = model.joint_index(name).and_then(|i| pose.get_mut(i)) {
            *m = by * *m;
        }
    }
    pose
}

/// 주사를 드는 자리와 찌르는 자리 — 총 손잡이에서 (앞, 왼쪽, 위) m.
/// 손 모델의 `use_injector` 클립은 왼손이 화면 밖으로 나가서, 자세 대신 길이만 쓴다. 이 시각(초)에 왼손이 찌르는 자리
/// 가까이(m) 오는 클립이 오면 저절로 클립대로 한다 (RESOURCE_REQUIREMENTS A-10).
const INJECT_CHECK: f32 = 0.35;
const INJECT_NEAR: f32 = 0.1;
const INJECT_HOLD: Vec3 = Vec3::new(0.12, 0.2, 0.05);
const INJECT_AT: Vec3 = Vec3::new(0.03, 0.1, 0.0);

/// 주사를 쥔 왼손의 자리 — 총을 놓고(`from`) 들었다가, 가운데(0.5)에 찌르고 잠깐 멈춘 뒤 돌아간다.
fn jab_path(t: f32, from: Vec3) -> Vec3 {
    let ease = |a: f32, b: f32| {
        let x = ((t - a) / (b - a)).clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    let held = from.lerp(INJECT_HOLD, ease(0.0, 0.3));
    let stung = held.lerp(INJECT_AT, ease(0.36, 0.5));
    stung.lerp(from, ease(0.72, 1.0))
}

/// 전투 비서 — 모습이 정해지지 않아 얼굴 없는 빛나는 구슬과 도는 조각으로 그린다.
fn draw_helper(f: &Frame<'_>, meshes: Meshes, out: &mut Vec<RenderCommand>) {
    let w = f.world;
    let (Some(h), Some(duty)) = (w.helper(), w.helper_duty()) else {
        return;
    };
    let bob = (w.time * 2.1).sin() * 0.05;
    let at = h.prev_pos.lerp(h.pos, f.alpha) + Vec3::Z * bob;
    let color = match duty {
        Duty::Healing => [0.35, 1.0, 0.5],
        Duty::Guarding(..) => [1.0, 0.78, 0.25],
        Duty::Ready | Duty::Resting(..) => [0.45, 0.92, 1.0],
    };
    let shot = (1.0 - (w.time - h.fired_at) / 0.12).clamp(0.0, 1.0);
    out.push(draw(
        meshes.ball_glow,
        boxed(at, Vec3::splat(0.13 + shot * 0.05)),
        color.map(|c| c + (1.0 - c) * (0.35 + shot * 0.5)),
    ));
    // 돕는 동안 조각이 벌어져 빨리 돈다
    let busy = matches!(duty, Duty::Healing | Duty::Guarding(..));
    let (wide, fast) = if busy { (0.24, 5.0) } else { (0.17, 1.4) };
    for i in 0..3 {
        let turn = w.time * fast + i as f32 * std::f32::consts::TAU / 3.0;
        let off = Vec3::new(turn.cos(), turn.sin(), 0.0) * wide;
        out.push(draw(
            meshes.lit,
            Mat4::from_scale_rotation_translation(
                Vec3::new(0.035, 0.12, 0.15),
                Quat::from_rotation_z(turn),
                at + off,
            ),
            [0.2, 0.24, 0.34],
        ));
        out.push(draw(
            meshes.glow,
            boxed(at + off * 1.18, Vec3::splat(0.028)),
            color,
        ));
    }
}

/// 제 크기로 서 있는 모델 하나 — 스킨이 있으면 그 클립의 자세로.
fn draw_standing(
    f: &Frame<'_>,
    m: &LoadedModel,
    (at, yaw): (Vec3, f32),
    (clip, time): (&str, f32),
    out: &mut Vec<RenderCommand>,
    joints: &mut Vec<Mat4>,
) {
    let joints_at = m.skinned().then(|| {
        let first = joints.len() as u32;
        joints.extend(m.pose(Some(clip), time));
        first
    });
    let light = probe_factor(f.probes, at + Vec3::Z * 0.5, Vec3::ONE);
    out.push(RenderCommand::DrawMesh {
        mesh: m.mesh,
        transform: m.transform(at, yaw, m.height()),
        tint: tint(lit_color([1.0; 3], light)),
        joints: joints_at,
        dye: [1.0; 4],
    });
}

/// 지역 이벤트의 자리 — 멀리서 보이는 빛기둥과 표식, 열 상자.
/// 던전의 입구와 나가는 문, 닫힌 길 — 전용 모델(`OWN_GATE`)이 없으면 빛나는 문틀로.
fn draw_dungeon(
    f: &Frame<'_>,
    meshes: Meshes,
    out: &mut Vec<RenderCommand>,
    joints: &mut Vec<Mat4>,
) {
    const OPEN: [f32; 3] = [0.6, 0.3, 1.0];
    const SHUT: [f32; 3] = [0.4, 0.12, 0.1];
    const OUT: [f32; 3] = [0.3, 0.9, 1.0];
    let w = f.world;
    let gates = w.gates.iter().map(|g| {
        let color = if g.shut.is_some() { SHUT } else { OPEN };
        (w.door_floor(g.at), color)
    });
    let ways = w.dungeon.iter().flat_map(|r| &r.exits).map(|e| (*e, OUT));
    for (at, color) in gates.chain(ways) {
        if !in_view(f.camera, at + Vec3::Z * 1.5, 2.5, 200.0) {
            continue;
        }
        // 어디서 봐도 문으로 보이게 플레이어를 향한다
        let to = (f.camera.pos - at)
            .truncate()
            .normalize_or(nexus_core::Vec2::X);
        if let Some(m) = f.models.get(OWN_GATE) {
            let d = m.clip_duration("idle").unwrap_or(1.0).max(1e-3);
            let clip = ("idle", w.time.rem_euclid(d));
            draw_standing(f, m, (at, to.to_angle()), clip, out, joints);
            continue;
        }
        let side = to.perp().extend(0.0);
        for s in [-1.0, 1.0] {
            let post = at + side * s + Vec3::Z * 1.4;
            out.push(draw(
                meshes.glow,
                boxed(post, Vec3::new(0.16, 0.16, 2.8)),
                color,
            ));
        }
        for n in 0..7 {
            let p = at + side * (n as f32 / 3.0 - 1.0) + Vec3::Z * 2.8;
            out.push(draw(
                meshes.glow,
                boxed(p, Vec3::new(0.34, 0.34, 0.16)),
                color,
            ));
        }
    }
    for b in w.dungeon.iter().flat_map(crate::sim::dungeon::Run::doors) {
        let (mid, size) = ((b.min + b.max) * 0.5, b.max - b.min);
        if !in_view(f.camera, mid, size.length() * 0.5, 200.0) {
            continue;
        }
        // 창살 — 긴 쪽을 따라
        let long = if size.x > size.y { Vec3::X } else { Vec3::Y };
        let length = size.dot(long);
        let bars = (length / 0.6).ceil().clamp(2.0, 24.0) as u32;
        for n in 0..bars {
            let t = (n as f32 + 0.5) / bars as f32 - 0.5;
            let bar = Vec3::new(0.12, 0.12, size.z);
            out.push(draw(
                meshes.glow,
                boxed(mid + long * (t * length), bar),
                SHUT,
            ));
        }
    }
}

fn draw_incident(
    f: &Frame<'_>,
    meshes: Meshes,
    out: &mut Vec<RenderCommand>,
    joints: &mut Vec<Mat4>,
) {
    let w = f.world;
    // 막 연 상자의 뚜껑 — 전용 모델에 여는 동작이 있을 때만
    if let Some((e, m)) = w.emptied.zip(f.models.get(OWN_CHEST))
        && let Some(d) = m.clip_duration("open")
        && w.time - e.since < d + 2.0
    {
        let t = (w.time - e.since).clamp(0.0, d);
        draw_standing(f, m, (e.at, e.yaw), ("open", t), out, joints);
    }
    let Some(l) = &w.incident else { return };
    if let Some(m) = (l.what.landmark.as_deref()).and_then(|n| f.models.get(n)) {
        // 상자와 지키는 적의 뒤에
        let (s, c) = l.yaw.sin_cos();
        let back = m.half_width(m.height()) + 2.0;
        let at = l.at - Vec3::new(c, s, 0.0) * back;
        let at = at.with_z(w.place.floor(at.x, at.y).unwrap_or(at.z));
        let d = m.clip_duration("idle").unwrap_or(1.0).max(1e-3);
        draw_standing(
            f,
            m,
            (at, l.yaw),
            ("idle", w.time.rem_euclid(d)),
            out,
            joints,
        );
    }
    let color = if l.open {
        [0.5, 1.0, 0.6]
    } else {
        [1.0, 0.55, 0.16]
    };
    let sway = 1.0 + 0.2 * (w.time * 2.2).sin();
    // 가까이서는 눈앞을 가리지 않게 가늘고 높이서 시작한다
    let near = l.at.distance(w.player.pos) < 12.0;
    let (from, wide) = if near { (4.0, 0.05) } else { (0.0, 0.16) };
    let tall = 26.0;
    out.push(draw(
        meshes.glow,
        boxed(
            l.at + Vec3::Z * (from + tall * 0.5),
            Vec3::new(wide * sway, wide * sway, tall),
        ),
        color,
    ));
    if !l.what.chest {
        return;
    }
    if let Some(m) = f.models.get(OWN_CHEST) {
        let d = m.clip_duration("idle").unwrap_or(1.0).max(1e-3);
        draw_standing(
            f,
            m,
            (l.at, l.yaw),
            ("idle", w.time.rem_euclid(d)),
            out,
            joints,
        );
        return;
    }
    match f.models.get(EVENT_CHEST) {
        Some(m) => {
            let light = probe_factor(f.probes, l.at + Vec3::Z * 0.5, Vec3::ONE);
            let [r, g, b] = lit_color([1.0; 3], light);
            out.push(RenderCommand::DrawMesh {
                mesh: m.mesh,
                transform: m.transform(l.at, l.yaw, 1.15),
                tint: [r, g, b, 1.0],
                joints: None,
                dye: [1.0; 4],
            });
        }
        None => out.push(draw(
            meshes.lit,
            boxed(l.at + Vec3::Z * 0.5, Vec3::new(1.4, 1.0, 1.0)),
            [0.8, 0.45, 0.2],
        )),
    }
}

/// 땅에 놓인 탄약 상자와 닿는 범위. 끝나기 전에 가라앉듯 작아진다.
fn draw_supply(f: &Frame<'_>, meshes: Meshes, out: &mut Vec<RenderCommand>) {
    let w = f.world;
    let Some(b) = w.supply() else { return };
    let left = b.until - w.time;
    let size = (left / 0.3).clamp(0.05, 1.0);
    match f.models.get(AMMO_BOX) {
        Some(m) => out.push(RenderCommand::DrawMesh {
            mesh: m.mesh,
            transform: m.transform(b.pos, b.yaw, m.height() * size),
            tint: [1.0; 4],
            joints: None,
            dye: [1.0; 4],
        }),
        None => out.push(draw(
            meshes.lit,
            boxed(b.pos + Vec3::Z * 0.15, Vec3::new(0.35, 0.5, 0.3) * size),
            [0.32, 0.4, 0.22],
        )),
    }
    // 남은 시간만큼 켜진 둘레의 점들
    const DOTS: usize = 20;
    for i in 0..DOTS {
        let turn = i as f32 / DOTS as f32 * std::f32::consts::TAU + w.time * 0.3;
        let at = b.pos + Vec3::new(turn.cos(), turn.sin(), 0.0) * b.radius;
        let z = w.place.floor(at.x, at.y).unwrap_or(at.z).max(b.pos.z - 1.0);
        out.push(draw(
            meshes.glow,
            boxed(at.with_z(z + 0.04), Vec3::new(0.16, 0.16, 0.05) * size),
            [1.0, 0.72, 0.2],
        ));
    }
}

/// 둘레를 도는 빛 점들 — 바닥에 붙는다.
fn ring(
    f: &Frame<'_>,
    meshes: Meshes,
    at: Vec3,
    radius: f32,
    color: [f32; 3],
) -> Vec<RenderCommand> {
    const DOTS: usize = 20;
    let w = f.world;
    let dot = |i: usize| {
        let turn = i as f32 / DOTS as f32 * std::f32::consts::TAU + w.time * 0.6;
        let p = at + Vec3::new(turn.cos(), turn.sin(), 0.0) * radius;
        // 건물 바닥과 지형 가운데 위에 있는 것
        let z = w.ground_below(p + Vec3::Z, 3.0).unwrap_or(p.z);
        draw(
            meshes.glow,
            boxed(p.with_z(z + 0.05), Vec3::new(0.14, 0.14, 0.05)),
            color,
        )
    };
    (0..DOTS).map(dot).collect()
}

/// 걸린 상태의 이펙트 이름. 물리는 상태가 없다.
fn status_fx(element: Element) -> &'static str {
    match element {
        Element::Physical => "",
        Element::Fire => "fx_status_fire",
        Element::Cold => "fx_status_cold",
        Element::Shock => "fx_status_shock",
        Element::Virus => "fx_status_virus",
    }
}

/// 바닥 그림을 띄우는 한도 (m).
const MAX_LIFT: f32 = 0.5;

/// 바닥에 눕힐 그림의 자리와 기울기 — 둘레 네 곳의 바닥 높이로 재고, 볼록한 땅에 묻히지 않게 띄운다.
fn lying(w: &World, at: Vec3, radius: f32) -> (Vec3, Vec3) {
    let z = |p: Vec3| w.ground_below(p + Vec3::Z, 3.0).unwrap_or(at.z);
    let r = (radius * 0.6).max(0.2);
    // 턱이나 낭떠러지에 걸치면 45° 까지만 기운다
    let slope = |d: Vec3| ((z(at + d * r) - z(at - d * r)) / (r * 2.0)).clamp(-1.0, 1.0);
    let normal = Vec3::new(-slope(Vec3::X), -slope(Vec3::Y), 1.0).normalize();
    let flat = at.with_z(z(at));
    let sunk = (0..8)
        .map(|n| {
            let (s, c) = (n as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
            let p = flat + Vec3::new(c, s, 0.0) * (radius * 0.95);
            // 그 자리에서 땅이 판보다 솟은 높이. 상자나 벽 위까지 따라 올라가지는 않는다
            let rise = (Vec3::new(p.x, p.y, z(p)) - flat).dot(normal);
            if rise < MAX_LIFT { rise } else { 0.0 }
        })
        .fold(0.0, f32::max);
    (flat + normal * (0.06 + sunk), normal)
}

/// 「화력 지원 요청」 과 네이팜 — 바닥의 예고와 하늘에서 떨어지는 포탄 (RESOURCE_REQUIREMENTS E-04).
fn draw_support(
    f: &Frame<'_>,
    meshes: Meshes,
    character: Vec3,
    out: &mut Vec<RenderCommand>,
    fx: &mut Stage<'_>,
) {
    let w = f.world;
    for s in w.incoming() {
        // 우리 편의 것 — 보스의 붉은 예고와 헷갈리지 않는 색. 차오르는 안쪽이 둘레에 닿으면 떨어진다
        let color = [0.25, 0.85, 1.0];
        for r in [s.radius, s.radius * s.ready] {
            let now = Play::Loop(w.time);
            if !fx.floor("fx_support", now, lying(w, s.at, r), r * 2.0, color) {
                out.extend(ring(f, meshes, s.at, r, color));
            }
        }
        // tick 사이를 잇는다
        let Some(shell) = s.shell else { continue };
        let head = shell + Vec3::Z * (s.speed * (1.0 - f.alpha) / 60.0);
        let flame = [1.0, 0.55, 0.15];
        let tail = head + Vec3::Z * 7.0;
        if !fx.line(
            "fx_shell",
            Play::Loop(w.time),
            (tail, head),
            (1.6, false),
            flame,
        ) {
            let long = 6.0 + (w.time * 90.0).sin();
            let mid = head + Vec3::Z * (long * 0.5);
            out.push(draw(
                meshes.ball_glow,
                streak(mid, -Vec3::Z, long, 0.35),
                flame,
            ));
        }
        let own = f.models.get(OWN_SHELL).map(|m| (m, 1.0));
        match own.or_else(|| f.models.get(SHELL).map(|m| (m, SHELL_SCALE))) {
            Some((model, scale)) => out.push(RenderCommand::DrawMesh {
                mesh: model.mesh,
                transform: Mat4::from_scale_rotation_translation(
                    Vec3::splat(scale),
                    Quat::from_rotation_arc(Vec3::X, -Vec3::Z),
                    head,
                ),
                tint: tint(lit_color([1.0; 3], probe_factor(f.probes, head, character))),
                joints: None,
                dye: tint(flame),
            }),
            None => out.push(draw(
                meshes.ball,
                boxed(head, Vec3::splat(0.6)),
                [0.3, 0.3, 0.33],
            )),
        }
    }
}

/// 네이팜이 남긴 불바다 — 바닥에서 일렁이는 불길.
fn draw_pools(f: &Frame<'_>, meshes: Meshes, out: &mut Vec<RenderCommand>, fx: &mut Stage<'_>) {
    const FIRE: [f32; 3] = [1.0, 0.42, 0.1];
    let w = f.world;
    let drawn = f.fx.has("fx_napalm");
    let flames = match (drawn, f.high) {
        (true, true) => 7,
        (true, false) => 4,
        (false, true) => 14,
        (false, false) => 7,
    };
    for (i, p) in w.pools().iter().enumerate() {
        // 0.3초 번지고 마지막 1초에 사그라든다
        let k = ((w.time - p.from) / 0.3)
            .min(p.until - w.time)
            .clamp(0.0, 1.0);
        for n in 0..flames {
            // 해바라기 씨처럼 고르게 흩는다
            let turn = n as f32 * 2.4 + i as f32;
            let away = p.radius * ((n as f32 + 0.5) / flames as f32).sqrt();
            let at = p.at + Vec3::new(turn.cos(), turn.sin(), 0.0) * away;
            let Some(z) = w.ground_below(at + Vec3::Z * 1.5, 4.0) else {
                continue;
            };
            let own = n as f32 * 0.37 + i as f32 * 0.21;
            let beat = 0.8 + 0.2 * (w.time * 9.0 + own * 20.0).sin();
            if drawn {
                let size = 1.7 * beat * k;
                let at = at.with_z(z + size * 0.45);
                fx.face("fx_napalm", Play::Loop(w.time + own), at, (size, 0.0), FIRE);
                continue;
            }
            // 피어올랐다가 가늘어지는 불꽃
            let life = (w.time * 1.4 + own).fract();
            let wide = 0.45 * (1.0 - life) * k;
            let size = Vec3::new(wide, wide, wide * 1.8);
            let color = if n % 3 == 0 { [1.0, 0.8, 0.3] } else { FIRE };
            let at = at.with_z(z + 0.1 + life * 1.1);
            out.push(draw(meshes.ball_glow, boxed(at, size), color));
        }
    }
}

/// 도구 — 붙은 수류탄, 간이포탑, 트랩. 전용 모델이 없어 있는 것을 줄여 쓴다.
fn draw_tools(
    f: &Frame<'_>,
    meshes: Meshes,
    character: Vec3,
    out: &mut Vec<RenderCommand>,
    joints: &mut Vec<Mat4>,
    fx: &mut Stage<'_>,
) {
    let w = f.world;
    let now = Play::Loop(w.time);
    for s in w.stuck() {
        // 터질 때가 가까울수록 빨리 깜빡인다
        let beat = (s.left(w.time) + 0.15).recip() * 5.0;
        let lit = (w.time * beat.min(30.0)).sin() > 0.0;
        let c = if lit { [1.0; 3] } else { s.color() };
        if let Some(m) = s.grenade().and_then(|n| f.models.first(&[n, OWN_GRENADE])) {
            let light = probe_factor(f.probes, s.pos(), character);
            out.push(RenderCommand::DrawMesh {
                mesh: m.mesh,
                transform: Mat4::from_rotation_translation(
                    Quat::from_rotation_arc(Vec3::Z, s.normal()),
                    s.pos(),
                ),
                tint: tint(lit_color([1.0; 3], light)),
                joints: None,
                dye: tint(c),
            });
            continue;
        }
        out.push(draw(meshes.ball_glow, boxed(s.pos(), Vec3::splat(0.2)), c));
    }
    // 보스의 예고 — 터질 자리의 둘레와, 가운데서 차오르는 고리 (RESOURCE_REQUIREMENTS E-17)
    for q in w.warnings() {
        let color = [1.0, 0.16, 0.08];
        for r in [q.radius, q.radius * q.ready] {
            if !fx.floor("fx_warning", now, lying(w, q.at, r), r * 2.0, color) {
                out.extend(ring(f, meshes, q.at, r, color));
            }
        }
    }
    draw_support(f, meshes, character, out, fx);
    // 「전기 울타리」 — 떨리는 줄
    for (a, b) in w.fences() {
        let color = w.fence_element().color();
        if fx.line("fx_fence", now, (a, b), (0.7, true), color) {
            continue;
        }
        let (dir, len) = ((b - a).normalize_or(Vec3::X), a.distance(b));
        let side = Vec3::new(-dir.y, dir.x, 0.0);
        const PARTS: usize = 8;
        let at = |n: usize| {
            let k = n as f32 / PARTS as f32;
            let edge = (k * std::f32::consts::PI).sin();
            let jolt = (n as f32 * 4.7 + (w.time * 18.0).floor() * 2.3).sin();
            a + dir * (len * k) + (side * 0.12 + Vec3::Z * 0.16) * (jolt * edge)
        };
        for n in 0..PARTS {
            let (from, to) = (at(n), at(n + 1));
            if let Some(m) = beam(from, to, 0.03) {
                out.push(draw(meshes.glow, m, color));
            }
        }
    }
    for q in &w.posts {
        let Some(g) = q.gadget.filter(|_| !q.broken) else {
            continue;
        };
        if !in_view(f.camera, q.pos + Vec3::Z * 0.5, 2.0 + g.radius, 160.0) {
            continue;
        }
        let light = probe_factor(f.probes, q.pos + Vec3::Z, character);
        let [r, gr, b] = lit_color([1.0; 3], light);
        let color = match g.device {
            Device::Sprayer => g.element.color(),
            Device::Mortar => [1.0, 0.62, 0.2],
            Device::Bind => [0.75, 0.45, 1.0],
            Device::Field => [0.3, 0.85, 1.0],
            Device::Mine => [1.0, 0.3, 0.2],
            Device::Minigun | Device::Sniper => [0.45, 0.95, 1.0],
        };
        let trap = g.device.trap();
        let pulse = 0.7 + 0.3 * (w.time * if g.sprung.is_some() { 14.0 } else { 3.0 }).sin();
        let own = f.models.first(own_gadget(g.device));
        if let Some(m) = own {
            let joints_at = m.skinned().then(|| {
                let at = joints.len() as u32;
                joints.extend(if trap {
                    let sprung = g.sprung.map(|t| w.time - t);
                    let since = w.time - q.deployed_at;
                    let (clip, t) = trap_clip(&|n| m.clip_duration(n), since, sprung);
                    m.pose(Some(clip), t)
                } else {
                    module_pose(m, q, g.yaw, w.time)
                });
                at
            });
            out.push(RenderCommand::DrawMesh {
                mesh: m.mesh,
                transform: m.transform(q.pos, g.yaw, m.height()),
                tint: [r, gr, b, 1.0],
                joints: joints_at,
                dye: tint(color.map(|c| c * pulse)),
            });
        }
        let borrowed = f.models.get(if trap { TRAP } else { MINI_TURRET });
        match borrowed.filter(|_| own.is_none()) {
            _ if own.is_some() => {}
            Some(m) => {
                let transform = if trap {
                    // 넓은 판을 발판만 하게
                    let span = m.half_width(m.height()).max(0.1);
                    m.transform(q.pos, g.yaw, m.height() * (0.35 / span))
                } else {
                    m.transform(q.pos, g.yaw, m.height() * MINI_SCALE)
                };
                let joints_at = m.skinned().then(|| {
                    let at = joints.len() as u32;
                    joints.extend(if trap {
                        m.pose(None, 0.0)
                    } else {
                        module_pose(m, q, g.yaw, w.time)
                    });
                    at
                });
                out.push(RenderCommand::DrawMesh {
                    mesh: m.mesh,
                    transform,
                    tint: [r, gr, b, 1.0],
                    joints: joints_at,
                    dye: [1.0; 4],
                });
            }
            None => {
                let size = if trap {
                    Vec3::new(0.7, 0.7, 0.12)
                } else {
                    Vec3::new(0.5, 0.5, 0.9)
                };
                let shade = lit_color([0.4, 0.44, 0.5], light);
                let at = q.pos + Vec3::Z * (size.z * 0.5);
                out.push(draw(meshes.lit, boxed(at, size), shade));
            }
        }
        // 무엇인지 알리는 불빛 — 전용 모델은 제 빛나는 곳이 알린다
        let lamp = q.pos + Vec3::Z * if trap { 0.2 } else { 1.05 };
        if own.is_none() {
            out.push(draw(
                meshes.ball_glow,
                boxed(lamp, Vec3::splat(0.12)),
                color.map(|c| c * pulse),
            ));
        }
        if g.device == Device::Field || g.sprung.is_some() {
            let field = g.device == Device::Field && {
                let lie = lying(w, q.pos, g.radius);
                fx.floor("fx_field", now, lie, g.radius * 2.0, color)
            };
            if !field {
                out.extend(ring(f, meshes, q.pos, g.radius, color));
            }
        }
        // 뿜는 줄기
        let shot = w.time - q.turret.fired_at;
        if g.device == Device::Sprayer && shot < 0.25 {
            let (s, c) = q.turret.yaw.sin_cos();
            let lift = q.turret.pitch.sin();
            let dir = Vec3::new(c, s, lift).normalize_or(Vec3::X);
            let from = q.muzzle() + dir * 0.4;
            let line = (from, from + dir * 7.0);
            if fx.line("fx_sprayer", now, line, (2.2, false), color) {
                continue;
            }
            for n in 0..if f.high { 12u32 } else { 6 } {
                let k = (w.time * 2.4 + n as f32 * 0.381).fract();
                let sway = (n as f32 * 2.4 + w.time * 9.0).sin() * 0.9 * k;
                let at = q.muzzle() + dir * (0.6 + 6.8 * k) + Vec3::new(-s, c, 0.3) * sway;
                let size = 0.12 + 0.35 * k;
                out.push(draw(meshes.ball_glow, boxed(at, Vec3::splat(size)), color));
            }
        }
    }
}

/// 「용의 지팡이」 — 총구에서 모이는 불과 불줄기. 지팡이 모델은 아직 없다 (RESOURCE_REQUIREMENTS M-10).
fn draw_staff(
    f: &Frame<'_>,
    meshes: Meshes,
    tip: Option<Vec3>,
    out: &mut Vec<RenderCommand>,
    fx: &mut Stage<'_>,
) {
    const FIRE: [f32; 3] = [1.0, 0.42, 0.1];
    const CORE: [f32; 3] = [1.0, 0.85, 0.45];
    let w = f.world;
    let Some((charge, end)) = w.staff() else {
        return;
    };
    let from = tip.unwrap_or_else(|| f.camera.pos + w.player.forward() * 0.8);
    let flicker = 0.85 + 0.15 * (w.time * 40.0).sin();
    let Some(end) = end else {
        let size = Vec3::splat(0.05 + 0.13 * charge * flicker);
        out.push(draw(meshes.ball_glow, boxed(from, size), CORE));
        return;
    };
    // 눈앞이 가려지지 않게 멀어질수록 굵어진다
    const PARTS: usize = 6;
    let at = |i: usize| from.lerp(end, (i as f32 / PARTS as f32).powi(2));
    for i in 0..PARTS {
        let wide = (0.05 + 0.06 * i as f32) * flicker;
        out.extend(beam(at(i), at(i + 1), wide).map(|m| draw(meshes.glow, m, FIRE)));
        // 속줄기는 겉보다 조금 앞에 비치도록 위아래로 삐져나온다
        let lift = Vec3::Z * (wide * 0.5);
        let core = beam(at(i) + lift, at(i + 1) + lift, wide * 0.4);
        out.extend(core.map(|m| draw(meshes.glow, m, CORE)));
    }
    // 닿은 곳의 불꽃 — 줄기는 거의 정면으로 보여 그림을 늘이면 찌그러진다
    let size = crate::fx::seen_from(1.6, f.camera.pos.distance(end));
    if !fx.face("fx_staff", Play::Loop(w.time), end, (size, 0.3), FIRE) {
        out.push(draw(
            meshes.ball_glow,
            boxed(end, Vec3::splat(0.7 * flicker)),
            CORE,
        ));
    }
}

/// 「연막」 — 둘레에서 피어오르는 뭉치. 안에서 보이도록 가운데는 비운다.
fn draw_smoke(f: &Frame<'_>, meshes: Meshes, out: &mut Vec<RenderCommand>, fx: &mut Stage<'_>) {
    const GRAY: [f32; 3] = [0.62, 0.66, 0.72];
    let w = f.world;
    let Some(s) = w.smoke() else { return };
    // 피어나고 걷히는 0.5초
    let k = ((w.time - s.from).min(s.until - w.time) / 0.5).clamp(0.0, 1.0);
    let drawn = f.fx.has("fx_smoke");
    // 안에 서면 조준점 아래로 낮게 깔아 앞이 보이게 한다
    let away = f.camera.pos.truncate().distance(s.pos.truncate());
    let low = 1.0 - ((away - s.radius) / 2.0).clamp(0.0, 1.0);
    let puffs = match (drawn, f.high) {
        (true, true) => 14,
        (true, false) => 9,
        (false, true) => 48,
        (false, false) => 24,
    };
    for n in 0..puffs {
        let turn = (n as f32 / puffs as f32) * std::f32::consts::TAU + w.time * 0.12;
        let sway = (w.time * 0.9 + n as f32 * 2.1).sin();
        let p = s.pos + Vec3::new(turn.cos(), turn.sin(), 0.0) * (s.radius * (0.93 + 0.06 * sway));
        let z = w.ground_below(p + Vec3::Z * 1.5, 4.0).unwrap_or(s.pos.z);
        if drawn {
            let play = Play::Loop(w.time + n as f32 * 0.17);
            let at = p.with_z(z + (0.9 - 0.3 * low) * k);
            let size = (2.7 + 0.6 * sway) * (1.0 - 0.4 * low) * k;
            fx.face("fx_smoke", play, at, (size, 0.0), GRAY);
            continue;
        }
        // 작은 뭉치가 피어오르며 부풀었다가 사그라든다
        let life = (w.time * 0.45 + n as f32 * 0.618).fract();
        let size = (0.25 + 0.75 * (life * std::f32::consts::PI).sin()) * k;
        let at = p.with_z(z + 0.1 + life * 1.5);
        let shade = GRAY.map(|c| c + 0.25 * life);
        out.push(draw(meshes.ball, boxed(at, Vec3::splat(size)), shade));
    }
}

fn draw_decoy(f: &Frame<'_>, meshes: Meshes, out: &mut Vec<RenderCommand>, joints: &mut Vec<Mat4>) {
    let w = f.world;
    let Some(d) = w.decoy() else { return };
    let Some((model, ghost)) = f.models.get(PLAYER_BODY).and_then(|m| Some((m, m.ghost?))) else {
        out.push(draw(
            meshes.glow,
            boxed(d.pos + Vec3::Z * 0.9, Vec3::new(0.4, 0.4, 1.8)),
            [0.25, 0.85, 1.0],
        ));
        return;
    };
    let joints_at = model.skinned().then(|| {
        let at = joints.len() as u32;
        let rest = model.clip_duration("idle").unwrap_or(1.0).max(1e-3);
        joints.extend(model.pose(Some("idle"), w.time.rem_euclid(rest)));
        at
    });
    let fade = ((d.until - w.time) / 0.4).clamp(0.0, 1.0);
    let flicker = 0.85 + 0.15 * (w.time * 23.0).sin();
    out.push(RenderCommand::DrawMesh {
        mesh: ghost,
        transform: model.transform(d.pos, d.yaw, model.height()),
        tint: [1.0, 1.0, 1.0, fade * flicker],
        joints: joints_at,
        dye: [1.0; 4],
    });
}

/// 자국·투사체·맞은 자리 이펙트.
///
/// 이펙트는 상태를 들지 않는다 — 조각의 자리와 크기는 씨앗과 나이로만 정해진다. 낮음 품질은 조각을 절반만 낸다.
fn build_shots(
    f: &Frame<'_>,
    meshes: Meshes,
    character: Vec3,
    out: &mut Vec<RenderCommand>,
    fx: &mut Stage<'_>,
) {
    let w = f.world;
    for m in &w.marks {
        let fade = ((MARK_LIFE - m.age) / 2.0).clamp(0.0, 1.0);
        out.push(RenderCommand::DrawMesh {
            mesh: meshes.shadow,
            transform: Mat4::from_scale_rotation_translation(
                Vec3::new(m.size, m.size, 1.0),
                Quat::from_rotation_arc(Vec3::Z, m.normal),
                m.pos + m.normal * 0.012,
            ),
            tint: [1.0, 1.0, 1.0, 0.85 * fade],
            joints: None,
            dye: [1.0; 4],
        });
    }
    for p in &w.projectiles {
        let join = (1.0 - p.age / JOIN_TIME).clamp(0.0, 1.0);
        let pos = p.prev_pos.lerp(p.pos, f.alpha) + p.offset * join;
        let d = p.shot.size * 2.0;
        let dir = p.vel.normalize_or(Vec3::X);
        let own = p.grenade().and_then(|n| f.models.first(&[n, OWN_GRENADE]));
        if let Some(model) = own.or_else(|| f.models.get(&p.shot.model)) {
            draw_projectile(
                f,
                meshes,
                character,
                p,
                (pos, dir),
                model,
                w.player.eye(),
                out,
            );
            continue;
        }
        // 꼬리 — 날아온 만큼만 길게, 그 앞에 밝은 알맹이
        let tail = (p.vel.length() * p.age.min(0.05)).clamp(d, 1.6);
        out.push(draw(
            meshes.ball_glow,
            streak(pos - dir * (tail * 0.5), dir, tail + d, d * 0.8),
            p.shot.color,
        ));
        out.push(draw(
            meshes.ball_glow,
            streak(pos, dir, d * 1.1, d),
            p.shot.color.map(|c| c * 0.4 + 0.6),
        ));
    }
    for i in &w.impacts {
        let k = (i.age / i.kind.life()).clamp(0.0, 1.0);
        let rand = |n: u32| {
            // 씨앗과 조각 번호를 섞은 0..1
            let mut h = i.seed ^ n.wrapping_mul(0x9E37_79B9);
            h = (h ^ (h >> 16)).wrapping_mul(0x45D9_F3B5);
            h = (h ^ (h >> 16)).wrapping_mul(0x45D9_F3B5);
            (h ^ (h >> 16)) as f32 / u32::MAX as f32
        };
        // 면에서 바깥으로 퍼지는 방향
        let scatter = |n: u32| {
            let v = Vec3::new(rand(n) - 0.5, rand(n + 50) - 0.5, rand(n + 100) - 0.5);
            (v.normalize_or(i.normal) + i.normal).normalize_or(i.normal)
        };
        let half = |n: u32| if f.high { n } else { n.div_ceil(2) };
        // 눈앞에서 터져도 화면을 덮지 않게 — 조각 지름을 눈까지 거리의 `k` 배까지만
        let fit = |at: Vec3, size: f32, k: f32| {
            if f.playing {
                size.min(at.distance(f.camera.pos) * k)
            } else {
                size
            }
        };
        let lit = |color: [f32; 3]| lit_color(color, probe_factor(f.probes, i.pos, character));
        let sparks = |count: u32, speed: f32, size: f32, color, out: &mut Vec<_>| {
            for n in 0..half(count) {
                let dir = scatter(n);
                let v = dir * (speed * (0.5 + rand(n + 150))) - Vec3::Z * (6.0 * i.age);
                let s = size * (1.0 - k);
                out.push(draw(
                    meshes.ball_glow,
                    streak(i.pos + v * i.age, v, s * 6.0, s),
                    color,
                ));
            }
        };
        let play = Play::Once(k);
        let drawn = match i.kind {
            ImpactKind::Crit => {
                let size = crate::fx::seen_from(0.5, i.pos.distance(f.camera.pos));
                fx.face("fx_crit", play, i.pos, (size, 0.1), [1.0; 3])
            }
            ImpactKind::Intercept => {
                let size = crate::fx::seen_from(0.8, i.pos.distance(f.camera.pos));
                fx.face("fx_intercept", play, i.pos, (size, 0.0), [1.0, 0.8, 0.45])
            }
            ImpactKind::Bind(r) => fx.floor(
                "fx_bind",
                play,
                lying(w, i.pos, r),
                r * 2.0,
                [0.75, 0.45, 1.0],
            ),
            _ => false,
        };
        if drawn {
            continue;
        }
        match i.kind {
            ImpactKind::Wall => {
                sparks(4, 5.0, 0.03, [1.0, 0.85, 0.45], out);
                for n in 0..half(4) {
                    let at = i.pos + scatter(n + 200) * (0.3 * k.sqrt());
                    let size = (0.06 + 0.06 * rand(n + 250)) * (1.0 - k) * (0.6 + k);
                    out.push(draw(
                        meshes.ball,
                        boxed(at, Vec3::splat(size)),
                        lit([0.72, 0.7, 0.66]),
                    ));
                }
            }
            ImpactKind::Enemy | ImpactKind::Crit | ImpactKind::Intercept => {
                let crit = i.kind == ImpactKind::Crit;
                let flash = if crit { 0.4 } else { 0.22 } * (1.0 - k * 3.0).max(0.0);
                if flash > 0.0 {
                    out.push(draw(
                        meshes.ball_glow,
                        boxed(i.pos, Vec3::splat(flash)),
                        [1.0, 0.95, 0.8],
                    ));
                }
                if crit {
                    sparks(14, 9.0, 0.06, [1.0, 0.95, 0.7], out);
                } else {
                    sparks(8, 6.0, 0.05, [1.0, 0.6, 0.2], out);
                }
            }
            ImpactKind::Emp(r)
            | ImpactKind::Bind(r)
            | ImpactKind::Radiation(r)
            | ImpactKind::Quake(r) => {
                // 바닥을 따라 퍼지는 고리와 튀는 불똥 — 둘은 색으로 가른다
                let emp = matches!(i.kind, ImpactKind::Emp(_) | ImpactKind::Bind(_));
                let quake = matches!(i.kind, ImpactKind::Quake(_));
                let color = if emp {
                    [0.35, 0.75, 1.0]
                } else if quake {
                    [1.0, 0.72, 0.35]
                } else {
                    [0.7, 1.0, 0.2]
                };
                let grow = r * (1.0 - (1.0 - k).powi(3));
                let count = half(28);
                for n in 0..count {
                    let a = n as f32 / count as f32 * std::f32::consts::TAU;
                    let dir = Vec3::new(a.cos(), a.sin(), 0.0);
                    let wave = if emp { (rand(n) - 0.5) * 0.5 } else { 0.0 };
                    let at = i.pos + dir * grow + Vec3::Z * wave;
                    let s = r * 0.05 * (1.0 - k);
                    out.push(draw(
                        meshes.ball_glow,
                        streak(
                            at,
                            Vec3::new(-a.sin(), a.cos(), wave),
                            r * 0.2,
                            fit(at, s, 0.1),
                        ),
                        color,
                    ));
                }
                let core = r * 0.35 * (1.0 - k * 2.5).max(0.0);
                if core > 0.0 && !quake {
                    out.push(draw(
                        meshes.ball_glow,
                        boxed(i.pos, Vec3::splat(fit(i.pos, core, 0.3))),
                        color.map(|c| c * 0.5 + 0.5),
                    ));
                }
                sparks(10, r * 2.5, 0.06, color, out);
            }
            ImpactKind::Blast(r) => {
                // 흰 불덩이가 부풀었다 꺼지고, 주황 불꽃이 퍼지고, 회색 연기가 남는다
                let grow = 1.0 - (1.0 - k).powi(3);
                let core = r * 0.9 * grow * (1.0 - k * 2.2).max(0.0);
                if core > 0.0 {
                    out.push(draw(
                        meshes.ball_glow,
                        boxed(i.pos, Vec3::splat(fit(i.pos, core, 0.5))),
                        [1.0, 0.95, 0.75],
                    ));
                }
                for n in 0..half(8) {
                    let at = i.pos + scatter(n) * (r * (0.25 + 0.4 * rand(n + 150)) * grow);
                    let fire = r * (0.3 + 0.2 * rand(n + 200)) * (1.0 - k * 1.5).max(0.0);
                    if fire > 0.0 {
                        out.push(draw(
                            meshes.ball_glow,
                            boxed(at, Vec3::splat(fit(at, fire, 0.22))),
                            [1.0, 0.45 + 0.25 * rand(n + 250), 0.12],
                        ));
                    }
                    let up = Vec3::Z * (r * 0.25 * k);
                    let smoke = r * (0.28 + 0.15 * rand(n + 300)) * (k * 4.0).min(1.0) * (1.0 - k);
                    let at = at + up + scatter(n + 350) * (r * 0.15);
                    out.push(draw(
                        meshes.ball,
                        boxed(at, Vec3::splat(fit(at, smoke, 0.18).max(1e-3))),
                        // 벽 속 프로브는 어두워 연기가 새까매진다 — 바닥 밝기를 둔다
                        lit(SMOKE).map(|c| c.max(0.42)),
                    ));
                }
                sparks(8, r * 4.0, 0.06, [1.0, 0.8, 0.4], out);
            }
        }
    }
}

/// 폭발 연기 색.
const SMOKE: [f32; 3] = [0.66, 0.62, 0.6];

/// GPU 에 올린 지형 조각.
#[derive(Clone, Debug)]
pub struct TerrainChunk {
    pub center: Vec3,
    pub radius: f32,
    /// 거리별 단계 — 0 이 가장 촘촘하다.
    pub lods: Vec<MeshId>,
}

/// 지형 단계를 바꾸는 거리 (m) — 조각 가장자리까지.
const LOD_STEP: f32 = 90.0;

/// 공이 화면에 들어오는가 — 시야를 감싼 원뿔로 넉넉하게 본다. `limit` 보다 멀면 안 보이는 것으로 친다.
fn in_view(camera: &Camera3d, center: Vec3, radius: f32, limit: f32) -> bool {
    let d = center - camera.pos;
    let dist = d.length();
    if dist <= radius {
        return true;
    }
    if dist - radius > limit {
        return false;
    }
    let tan = (camera.fov_y * 0.5).tan();
    let (sin, cos) = (tan * camera.aspect().hypot(1.0)).atan().sin_cos();
    let along = d.dot(camera.forward());
    let across = (d - camera.forward() * along).length();
    across * cos - along * sin <= radius
}

/// 땅에 붙는 판의 변환 — 비탈이면 기울인다.
fn on_ground(w: &World, at: Vec3, size: f32) -> Mat4 {
    let normal = w
        .place
        .terrain
        .as_ref()
        .filter(|t| {
            t.height_at(at.x, at.y)
                .is_some_and(|h| (h - at.z).abs() < 0.1)
        })
        .and_then(|t| t.normal_at(at.x, at.y))
        .unwrap_or(Vec3::Z);
    // 비탈에서는 판이 옆 삼각형에 묻히지 않게 조금 더 띄운다
    let lift = 0.015 + (1.0 - normal.z) * size * 0.4;
    Mat4::from_scale_rotation_translation(
        Vec3::new(size, size, 1.0),
        Quat::from_rotation_arc(Vec3::Z, normal),
        at + normal * lift,
    )
}

/// 그릴 때 필요한 것들.
#[derive(Debug)]
pub struct Frame<'a> {
    pub world: &'a World,
    pub spec: &'a GameSpec,
    pub camera: &'a Camera3d,
    /// 고개 기울기 (라디안, 오른쪽이 +) — 벽 달리기. 시선 방향은 그대로다.
    pub roll: f32,
    /// 1인칭 플레이 중인가 (총을 그리고, 플레이어 자리 표시는 그리지 않는다).
    pub playing: bool,
    pub alpha: f32,
    pub viewport: [u32; 4],
    /// 구운 정적 지형 — 아직 없으면(굽는 중) 큐브로 그린다.
    pub baked: Option<MeshId>,
    /// 구운 지형 조각 (맵에 지형이 있으면).
    pub chunks: &'a [TerrainChunk],
    /// 구운 라이트 프로브 — 있으면 캐릭터가 그림자·광원을 이것으로 받고, 명세 광원은 보내지 않는다.
    pub probes: Option<&'a ProbeGrid>,
    /// 실시간 점광원 상한 (품질 단계).
    pub live_lights: usize,
    /// 올라간 3D 모델 (적의 겉모습).
    pub models: &'a ModelLibrary,
    /// 올라간 이펙트 그림 — 없는 것은 코드로 그린다.
    pub fx: &'a crate::fx::Library,
    /// 명세의 화풍을 따른다 — 끄면(비교용) 코믹이어도 부드러운 명암.
    pub style: bool,
    /// 하늘 메쉬 (`sky.rs`) — 없으면 배경색만.
    pub sky: Option<MeshId>,
    /// 높음 품질 — 잉크 흔들림·번짐을 켠다 (낮음은 끈다).
    pub high: bool,
}

/// 1인칭 손 모델 — 엔진 모델 폴더의 이 이름이 있으면 총을 쥔 손을 그린다.
pub const VIEWMODEL_HANDS: &str = "fps_dragonkin_hands";
/// 대기실에서 3인칭으로 보이는 전신 모델과, 걷기 클립 한 바퀴에 나아가는 거리 (m).
pub const PLAYER_BODY: &str = "hero_dragonkin";
pub const BODY_STRIDE: f32 = 1.34;
/// 왼 손목 그래플 장치와 갈고리 모델 (그래플 능력이 있을 때).
pub const GRAPPLE_LAUNCHER: &str = "fps_grapple_launcher";
/// 소모품 — 왼손에 쥐는 주사와 땅에 놓는 상자.
pub const INJECTOR: &str = "item_injector";
pub const AMMO_BOX: &str = "item_ammo_box";
/// 도구 — 전용 모델이 올 때까지 빌려 쓰는 것들.
/// 필요한 것은 RESOURCE_REQUIREMENTS M-01 ~ M-04.
const GRENADE: &str = "projectile_grenade";
const MINI_TURRET: &str = "module_turret";
const TRAP: &str = "module_pad";
/// 지원 사격의 포탄 — 로켓을 키워 쓴다 (RESOURCE_REQUIREMENTS M-12).
pub const SHELL: &str = "projectile_rocket";
const SHELL_SCALE: f32 = 3.0;
/// 수비 포탑을 줄인 크기 — 총열이 판정 높이에 오게.
const MINI_SCALE: f32 = MINI_EYE / TURRET_EYE;
pub const TOOL_MODELS: [&str; 3] = [GRENADE, MINI_TURRET, TRAP];
/// 전용 모델 — 파일이 오면 위의 것 대신 제 크기로 선다.
pub const OWN_GADGETS: [&str; 12] = [
    "gadget_turret",
    "gadget_turret_sprayer",
    "gadget_turret_mortar",
    "gadget_turret_sniper",
    "gadget_trap_mine",
    "gadget_trap_bind",
    "gadget_trap_field",
    OWN_GRENADE,
    "gadget_grenade_split",
    "gadget_grenade_bounce",
    "gadget_grenade_sticky",
    "gadget_grenade_buster",
];
const OWN_GRENADE: &str = "gadget_grenade";
pub const OWN_SHELL: &str = "support_shell";
pub const OWN_CHEST: &str = "event_capsule";
/// 던전의 입구와 나가는 문.
pub const OWN_GATE: &str = "dungeon_portal";

/// 설치물의 전용 모델 — 변형의 것이 없으면 기본 포탑.
fn own_gadget(device: Device) -> &'static [&'static str] {
    match device {
        Device::Minigun => &["gadget_turret"],
        Device::Sprayer => &["gadget_turret_sprayer", "gadget_turret"],
        Device::Mortar => &["gadget_turret_mortar", "gadget_turret"],
        Device::Sniper => &["gadget_turret_sniper", "gadget_turret"],
        Device::Mine => &["gadget_trap_mine"],
        Device::Bind => &["gadget_trap_bind"],
        Device::Field => &["gadget_trap_field"],
    }
}

/// 전용 트랩의 자세 — 펴지고, 기다리고, 밟히면 그 자세로 남는다.
fn trap_clip(
    duration: &dyn Fn(&str) -> Option<f32>,
    since: f32,
    sprung: Option<f32>,
) -> (&'static str, f32) {
    if let Some((t, d)) = sprung.zip(duration("sprung")) {
        return ("sprung", t.clamp(0.0, d));
    }
    match duration("deploy") {
        Some(d) if since < d => ("deploy", since.max(0.0)),
        _ => (
            "idle",
            since.rem_euclid(duration("idle").unwrap_or(1.0).max(1e-3)),
        ),
    }
}

/// 지역 이벤트의 상자 — 전용 모델이 올 때까지 로비의 보급 상자.
pub const EVENT_CHEST: &str = "prop_lobby_crate";
pub const GRAPPLE_HOOK: &str = "grapple_hook";

/// 1인칭 한 장면 — 손이 재생할 `(클립, 시각)`과, 넣는 중이라 바꾸기 전 총을 그려야 하는지.
/// 어느 팔을 총 소켓에 IK 로 붙일지는 클립이 그 팔 뼈를 움직이는지로 정한다 (움직이면 클립대로).
#[derive(Clone, Copy, Debug, PartialEq)]
struct ViewmodelFrame {
    hands: (Option<&'static str>, f32),
    holstering: bool,
}

/// 1인칭 손 동작 고르기 — 그래플 → 회피(방향별) → 재장전(방식별, 늘임) → 넣기·꺼내기 → 사격(정조준이면 fire_ads, 볼트식은 이어서 볼트)
/// → 착지 → 점프·공중 점프 → 호버·낙하 → 달리기 → 걷기 → 대기. 없는 클립은 건너뛴다.
fn viewmodel_frame(
    duration: &dyn Fn(&str) -> Option<f32>,
    p: &crate::sim::Player,
    style: crate::spec::ReloadStyle,
    now: f32,
) -> ViewmodelFrame {
    use crate::spec::ReloadStyle;
    let play = |hands: (Option<&'static str>, f32)| ViewmodelFrame {
        hands,
        holstering: false,
    };
    let once = |name: &'static str, since: f32| -> Option<ViewmodelFrame> {
        let d = duration(name)?;
        (0.0..d).contains(&since).then(|| play((Some(name), since)))
    };
    let looped = |name: &'static str, t: f32| -> Option<ViewmodelFrame> {
        let d = duration(name)?.max(1e-3);
        Some(play((Some(name), t.rem_euclid(d))))
    };
    // 그래플 — 쏘기 → 버티기, 놓은 뒤 거두기
    if p.grapple.is_some() {
        let since = now - p.grapple_fired_at;
        if let Some(f) = once("grapple_fire", since) {
            return f;
        }
        let fire = duration("grapple_fire").unwrap_or(0.0);
        if let Some(f) = looped("grapple_hold", since - fire) {
            return f;
        }
    } else if let Some(f) = once("grapple_release", now - p.grapple_released_at) {
        return f;
    }
    // 난간·벽 오르기·벽 차기 — 두 손을 쓴다
    let k = &p.parkour;
    if let Some(m) = k.mantle {
        let name = if m.is_vault() && duration("vault").is_some() {
            "vault"
        } else {
            "mantle"
        };
        if let Some(d) = duration(name) {
            return play((Some(name), m.progress() * d));
        }
    }
    if k.gripping()
        && let Some(f) = looped("wall_grip", now - k.held_at)
    {
        return f;
    }
    if k.hold == Some(Hold::Climb)
        && let Some(f) = looped("wall_climb", now - k.held_at)
    {
        return f;
    }
    if let Some(f) = once("wall_kick", now - k.kicked_at) {
        return f;
    }
    // 회피 — 몸 기준 왼쪽·오른쪽·뒤 (앞은 뒤 동작)
    if p.dodge > 0.0 {
        let (s, c) = p.yaw.sin_cos();
        let side = p.dodge_dir.dot(Vec3::new(-s, c, 0.0));
        let ahead = p.dodge_dir.dot(Vec3::new(c, s, 0.0));
        let name = if side.abs() > ahead.abs() {
            if side > 0.0 {
                "dodge_left"
            } else {
                "dodge_right"
            }
        } else {
            "dodge_back"
        };
        if let Some(d) = duration(name) {
            let t = (1.0 - p.dodge / crate::sim::DODGE_TIME).clamp(0.0, 1.0);
            return play((Some(name), t * d));
        }
    }
    // 재장전 — 방식별, 재장전 시간에 맞춰 늘인다
    if p.reload > 0.0 && p.reload_total > 0.0 {
        let t = (1.0 - p.reload / p.reload_total).clamp(0.0, 1.0);
        let stretch = |name: &'static str| duration(name).map(|d| play((Some(name), t * d)));
        let frame = match style {
            ReloadStyle::Mag => stretch("reload_mag"),
            ReloadStyle::Pistol => stretch("reload_pistol"),
            ReloadStyle::Bolt => stretch("reload_bolt"),
            ReloadStyle::Pump => {
                // 시작 → 한 발 넣기 × 넣을 탄 수 → 펌프 당기기, 전체를 재장전 시간에 맞춘다
                match (
                    duration("reload_pump_start"),
                    duration("reload_pump_insert"),
                    duration("reload_pump_end"),
                ) {
                    (Some(ds), Some(di), Some(de)) => {
                        let n = p.reload_shells.max(1) as f32;
                        let mut at = t * (ds + n * di + de);
                        Some(if at < ds {
                            play((Some("reload_pump_start"), at))
                        } else {
                            at -= ds;
                            if at < n * di {
                                play((Some("reload_pump_insert"), at % di))
                            } else {
                                play((Some("reload_pump_end"), (at - n * di).min(de)))
                            }
                        })
                    }
                    _ => None,
                }
            }
        };
        if let Some(f) = frame {
            return f;
        }
    }
    // 무기 바꾸기 — 바꾸기 전 총을 넣고(holster), 새 총을 꺼낸다(equip)
    if p.equip_at > 0.0 {
        let since = now - p.equip_at;
        let holster = duration("holster").unwrap_or(0.0);
        if (0.0..holster).contains(&since) {
            return ViewmodelFrame {
                hands: (Some("holster"), since),
                holstering: true,
            };
        }
        if let Some(f) = once("equip", since - holster) {
            return f;
        }
    }
    // 난간에 매달림 — 왼손만 쓴다. 쏘는 반동은 코드가 얹는다
    if let Some(h) = k.hang {
        let side = p.shimmy();
        let along = if side > 0.0 {
            looped("ledge_shimmy_left", now)
        } else if side < 0.0 {
            looped("ledge_shimmy_right", now)
        } else {
            None
        };
        if let Some(f) = along.or_else(|| looped("ledge_hang", now - h.at)) {
            return f;
        }
    }
    // 마지막 사격보다 뒤에 한 손짓
    if let Some((name, at)) = p.using
        && GESTURES.contains(&name)
        && at >= p.fired_at
        && let Some(f) = once(name, now - at)
    {
        return f;
    }
    // 사격 — 정조준이면 작은 반동, 볼트식은 이어서 볼트 당기기
    let shot = now - p.fired_at;
    let fire_name = if p.aim > 0.5 && duration("fire_ads").is_some() {
        "fire_ads"
    } else {
        "fire"
    };
    if let Some(f) = once(fire_name, shot) {
        return f;
    }
    if style == ReloadStyle::Bolt {
        let d = duration(fire_name).unwrap_or(0.0);
        if let Some(f) = once("bolt_cycle", shot - d) {
            return f;
        }
    }
    // 앞의 것을 누르거나 고친다. 던지고 놓고 거두는 클립이 없으면 손을 뻗는 것으로 대신한다
    if let Some((name, at)) = p.using {
        let reach = matches!(name, "throw" | "place" | "pick_up");
        let name = if reach && duration(name).is_none() {
            "interact"
        } else {
            name
        };
        if let Some(f) = once(name, now - at) {
            return f;
        }
    }
    // 벽 달리기 — 한 손은 총을 든 채라 재장전·사격 다음
    if let Some(Hold::Run { left }) = k.hold {
        let name = if left {
            "wall_run_left"
        } else {
            "wall_run_right"
        };
        if let Some(f) = looped(name, now - k.held_at) {
            return f;
        }
    }
    // 착지 → 점프 → 호버·낙하 → 달리기 → 걷기 → 대기
    // 착지는 세게 떨어질수록 느리게 (최대 1.8배 길게)
    let since_land = (now - p.landed_at) / (1.0 + 0.8 * p.land_strength());
    if let Some(f) = once("land", since_land) {
        return f;
    }
    if let Some(f) =
        once("air_jump", now - p.air_jumped_at).or_else(|| once("jump", now - p.jumped_at))
    {
        return f;
    }
    if p.hovering
        && let Some(f) = looped("hover", now)
    {
        return f;
    }
    if !p.on_ground
        && p.vel.z < -1.5
        && let Some(f) = looped("fall", now)
    {
        return f;
    }
    if p.stance.slide > 0.0
        && let Some(f) = looped("slide", now - p.stance.slid_at)
    {
        return f;
    }
    // 달리기 — 들어가기 → 되풀이, 멈추면 나오기
    if p.sprinting {
        let since = now - p.sprint_at;
        if let Some(f) = once("sprint_in", since) {
            return f;
        }
        if let Some(f) = looped("sprint", since - duration("sprint_in").unwrap_or(0.0)) {
            return f;
        }
    } else if let Some(f) = once("sprint_out", now - p.sprint_ended_at) {
        return f;
    }
    let walking = p.on_ground && Vec3::new(p.vel.x, p.vel.y, 0.0).length() > 0.5;
    for name in [if walking { "walk" } else { "idle" }, "idle"] {
        if let Some(f) = looped(name, now) {
            return f;
        }
    }
    play((None, 0.0))
}

/// 1인칭 손의 팔 사슬 — (위팔, 아래팔, 손, 손바닥 소켓, 총 소켓).
const ARMS: [(&str, &str, &str, &str, &str); 2] = [
    ("upper_arm_r", "forearm_r", "hand_r", "palm_r", "grip_r"),
    ("upper_arm_l", "forearm_l", "hand_l", "palm_l", "grip_l"),
];

/// 1인칭 총의 움직임 — 총 공간 회전과 (앞, 옆, 위) 밀림 (m).
/// 반동: 뒤로 밀리며 총구가 들린다. 재장전: 아래로 내려가며 총구가 숙여졌다가 돌아온다.
fn gun_motion(p: &crate::sim::Player) -> (Quat, Vec3) {
    let kick = p.recoil.clamp(0.0, 1.0);
    let mut pitch = kick * 0.12; // 총 공간 -Y 축 회전 = 총구가 위로
    let mut offset = Vec3::new(-kick * 0.05, 0.0, kick * 0.01);
    if p.reload > 0.0 && p.reload_total > 0.0 {
        let t = 1.0 - p.reload / p.reload_total;
        let dip = (t * std::f32::consts::PI).sin();
        pitch -= dip * 0.7;
        offset += Vec3::new(-dip * 0.05, 0.0, -dip * 0.16);
    }
    (Quat::from_rotation_y(-pitch), offset)
}

/// 도구와 액티브의 손짓 — 막 쏜 뒤라도 바로 보인다. 손 모델에 없으면 하던 동작 그대로.
const GESTURES: [&str; 7] = [
    "throw",
    "place",
    "pick_up",
    "trigger",
    "cast",
    "dash",
    "rapid_fire",
];

/// 손 모델에 있으면 코드로 만든 자세([`parkour_motion`])를 쉬게 하는 클립 — 매달리기와 슬라이딩.
fn stance_clip(p: &crate::sim::Player) -> Option<&'static str> {
    if p.parkour.hang.is_some() {
        Some("ledge_hang")
    } else {
        (p.stance.slide > 0.0).then_some("slide")
    }
}

/// 난간·벽 타기 클립 이름 — 손 모델에 있으면 [`parkour_motion`] 대신 쓴다.
const PARKOUR_CLIPS: [&str; 10] = [
    "wall_grip",
    "ledge_shimmy_left",
    "ledge_shimmy_right",
    "ledge_hang",
    "vault",
    "mantle",
    "wall_climb",
    "wall_kick",
    "wall_run_left",
    "wall_run_right",
];

/// 손 클립이 없을 때의 난간·벽 타기 총 자세 — 두 손을 쓰는 동안 총을 내리고, 벽을 달리면 기울인다.
fn parkour_motion(p: &crate::sim::Player, now: f32) -> (Quat, Vec3) {
    let k = &p.parkour;
    let lowered = |s: f32| {
        (
            Quat::from_rotation_y(0.5 * s),
            Vec3::new(-0.06 * s, 0.0, -0.26 * s),
        )
    };
    if let Some(m) = k.mantle {
        return lowered((m.progress() * std::f32::consts::PI).sin());
    }
    // 한 손으로 매달려 있다 — 총을 옆으로 뉘어 든다
    if let Some(h) = k.hang {
        let s = ((now - h.at) * 8.0).clamp(0.0, 1.0);
        return (
            Quat::from_rotation_x(0.35 * s),
            Vec3::new(0.0, -0.04 * s, 0.02 * s),
        );
    }
    let since = now - k.held_at;
    let ease = (since * 8.0).clamp(0.0, 1.0);
    match k.hold {
        Some(Hold::Climb) => {
            let (turn, mut offset) = lowered(ease);
            // 손을 번갈아 짚는 흔들림
            offset.z += 0.03 * (since * 11.0).sin() * ease;
            (turn, offset)
        }
        Some(Hold::Run { left }) => {
            let side = if left { 1.0 } else { -1.0 };
            (
                Quat::from_rotation_x(0.25 * side * ease),
                Vec3::Z * (0.012 * (since * 16.0).sin() * ease),
            )
        }
        None => (Quat::IDENTITY, Vec3::ZERO),
    }
}

/// 화풍 → 셀 셰이딩.
fn cel_of(style: &StyleSpec) -> Cel {
    Cel {
        bands: style.bands,
        hatch: style.hatching,
        hatch_spacing: 0.14,
        shade: style.shade_tint,
    }
}

/// 고개를 기울인 카메라의 `(right, up, forward)`.
pub fn tilted(camera: &Camera3d, roll: f32) -> (Vec3, Vec3, Vec3) {
    let (right, up, fwd) = camera.basis();
    let (s, c) = roll.sin_cos();
    (right * c - up * s, up * c + right * s, fwd)
}

/// 고개를 기울인 카메라의 월드 → 클립 행렬 — 고개가 오른쪽으로 기울면 그림은 왼쪽으로 돈다.
pub fn tilted_view_proj(camera: &Camera3d, roll: f32) -> Mat4 {
    camera.projection() * Mat4::from_rotation_z(roll) * camera.view()
}

/// 화풍 → 잉크 외곽선. 굵기는 1080p 기준이라 뷰포트 높이에 맞춰 늘이고 줄인다.
fn ink_of(
    style: &StyleSpec,
    fog: &FogSpec,
    camera: &Camera3d,
    roll: f32,
    view_height: u32,
    high: bool,
) -> Ink {
    let (right, up, _) = tilted(camera, roll);
    // 먼 곳은 깊이 잡음이 커서 옅게 — 안개가 있으면 안개보다 먼저 사라진다
    let end = if fog.enabled() {
        fog.end.min(90.0)
    } else {
        90.0
    };
    Ink {
        color: style.ink_color,
        width: style.ink_width * view_height as f32 / 1080.0,
        silhouette: 0.02,
        crease_deg: 38.0,
        fade_start: (end * 0.45).min(40.0),
        fade_end: end,
        saturation: style.saturation,
        near: camera.near,
        far: camera.far,
        half_fov_y: camera.fov_y * 0.5,
        eye: camera.pos,
        right,
        up,
        wobble: if high { 1.0 } else { 0.0 },
        inner: 0.8,
    }
}

/// 굽기 전에 캐릭터를 비추려고 보내는 명세 광원 수 상한 — 렌더러 한도(64)에서 총구 섬광 등의 자리를 남긴다.
pub const MAX_LIVE_LIGHTS: usize = 56;

/// 블롭 그림자 — 발밑 둥근 그림자 메쉬(납작한 판, 반투명).
#[must_use]
pub fn shadow_geometry() -> (Vec<MeshVertex>, Vec<u32>) {
    let vertices = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)]
        .iter()
        .map(|&(x, y)| MeshVertex {
            pos: [x, y, 0.0],
            normal: [0.0, 0.0, 1.0],
            uv: [x + 0.5, 0.5 - y],
            ..MeshVertex::default()
        })
        .collect();
    (vertices, vec![0, 1, 2, 0, 2, 3])
}

/// 블롭 그림자의 재질 — 검정 × 둥근 알파 그림. 빛을 받지 않고 깊이를 쓰지 않는다.
#[must_use]
pub fn shadow_part(texture: TextureId) -> MeshPart {
    MeshPart {
        first: 0,
        count: 6,
        texture,
        color: [0.0, 0.0, 0.0, 1.0],
        shade: [0.0; 3],
        alpha: MeshAlpha::Blend { order: 0 },
        unlit: true,
        double_sided: false,
        outline: None,
        dyed: false,
    }
}

/// 블롭 그림자 그림 — 가운데가 진하고 가장자리로 부드럽게 사라지는 원 (RGBA, 한 변 `size`).
#[must_use]
pub fn shadow_texture(size: u32) -> Vec<u8> {
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    let c = (size as f32 - 1.0) * 0.5;
    for y in 0..size {
        for x in 0..size {
            let d = ((x as f32 - c).hypot(y as f32 - c) / c).min(1.0);
            // 가운데 절반은 고르게 진하고(몸에 가려도 바깥 고리가 보이게), 바깥 절반에서 부드럽게 사라진다
            let t = ((1.0 - d) / 0.55).clamp(0.0, 1.0);
            let a = (t * t * (3.0 - 2.0 * t) * 0.6 * 255.0).round() as u8;
            rgba.extend_from_slice(&[0, 0, 0, a]);
        }
    }
    rgba
}

/// 캐릭터 자리의 밝기 비율 — 프로브 ÷ 캐릭터 주변광. 틴트에 곱하면 그 자리의 그늘·불빛을 따른다.
fn probe_factor(probes: Option<&ProbeGrid>, at: Vec3, character: Vec3) -> Vec3 {
    let Some(light) = probes.and_then(|p| p.sample(at)) else {
        return Vec3::ONE;
    };
    // 어두운 밤의 등불 아래는 주변광의 수십 배가 될 수 있다 — 넉넉히
    (light / character.max(Vec3::splat(1e-3))).clamp(Vec3::splat(0.02), Vec3::splat(64.0))
}

/// sRGB 색에 선형 배율을 곱한 틴트 (1 을 넘을 수 있다).
fn lit_color(color: [f32; 3], factor: Vec3) -> [f32; 3] {
    encode(crate::bake::linear(color) * factor)
}

/// 셰이더 툰 햇빛이 `sun` 방향이 되는 `(right, up)`.
///
/// 셰이더는 `normalize(up·0.65 + (right×up)·0.55 − right·0.45)` 를 햇빛으로 쓴다(`mesh.wgsl` `sun_dir`).
/// 그 고정 조합을 원하는 방향으로 돌리는 회전을 찾아 두 축에 건다.
#[must_use]
pub fn sun_basis(sun: Vec3) -> (Vec3, Vec3) {
    let local = Vec3::new(-0.45, 0.65, 0.55).normalize();
    let rot = Quat::from_rotation_arc(local, sun.normalize_or(Vec3::Z));
    (rot * Vec3::X, rot * Vec3::Y)
}

/// 한 프레임의 명령을 `out` 에 쌓는다.
/// 스킨 모델의 관절 행렬은 `joints` 에 이어 붙인다 — 그리기 전에 `Renderer::set_joints` 로 넘긴다.
pub fn build(f: &Frame<'_>, meshes: Meshes, out: &mut Vec<RenderCommand>, joints: &mut Vec<Mat4>) {
    build_scene(f, meshes, out, joints);
    build_screen(f, out);
}

/// 신호마다의 그림.
fn cue_fx(cue: Cue) -> &'static str {
    match cue {
        Cue::Dash => "fx_dash",
        Cue::ShieldUp => "fx_shield_up",
        Cue::ShieldBreak => "fx_shield_break",
        Cue::Rewind => "fx_rewind",
        Cue::Taunt => "fx_taunt",
        Cue::Rage => "fx_rage",
        Cue::Jet => "fx_jet",
    }
}

/// 화면에 붙는 그림 — 손과 총까지 다 낸 뒤 맨 앞에.
fn build_screen(f: &Frame<'_>, out: &mut Vec<RenderCommand>) {
    let w = f.world;
    if !f.playing || w.third_person() {
        return;
    }
    let (right, up, _) = tilted(f.camera, f.roll);
    let mut fx = Stage::new(f.fx, f.camera.pos, right, up);
    // 한 장이 화면 전체를 칠한다 — 겹치는 수를 막고 중요한 것부터
    let mut left = if f.high { 2 } else { 1 };
    let mut plates = Vec::new();
    for (cue, when, color) in w.cues() {
        let play = match when {
            When::Once(k) => Play::Once(k),
            When::Held => Play::Loop(w.time),
        };
        // 제트모드의 그림이 올 때까지 (RESOURCE_REQUIREMENTS E-16)
        let name = match cue {
            Cue::Jet if !f.fx.has("fx_jet") => "fx_rage",
            _ => cue_fx(cue),
        };
        if left > 0 && fx.screen(name, play, f.camera, color) {
            fx.finish(&mut plates);
            left -= 1;
        }
    }
    if !plates.is_empty() {
        out.push(RenderCommand::SetLayer(DrawLayer::Overlay));
        // 중요한 것이 위로
        out.extend(plates.into_iter().rev());
    }
}

fn build_scene(
    f: &Frame<'_>,
    meshes: Meshes,
    out: &mut Vec<RenderCommand>,
    joints: &mut Vec<Mat4>,
) {
    let env = &f.spec.environment;
    let sky = env.sky_color;
    out.push(RenderCommand::Clear {
        color: [sky[0], sky[1], sky[2], 1.0],
    });
    let [x, y, width, height] = f.viewport;
    out.push(RenderCommand::SetViewport {
        x,
        y,
        width,
        height,
    });
    let (right, up) = sun_basis(Vec3::from(env.sun.direction()));
    out.push(RenderCommand::SetCamera {
        view_proj: tilted_view_proj(f.camera, f.roll),
        right,
        up,
    });

    // 하늘 — 카메라를 따라다니는 돔, 배경 층(늘 뒤, 안개 없음)
    if let Some(sky) = f.sky {
        out.push(RenderCommand::SetLayer(DrawLayer::Backdrop));
        out.push(draw_tinted(
            sky,
            Mat4::from_translation(f.camera.pos),
            [1.0; 4],
        ));
    }

    let w = f.world;
    let (fx_right, fx_up, _) = tilted(f.camera, f.roll);
    let mut fx = Stage::new(f.fx, f.camera.pos, fx_right, fx_up);
    // 안개가 다 덮는 곳은 그리지 않는다
    let limit = if env.fog.enabled() {
        env.fog.end
    } else {
        f.camera.far
    };
    // 조명은 늘 켠다 — 반구 주변광(하늘 ↔ 땅)과 안개가 여기 실린다.
    // 주변광은 캐릭터용이다 — 구운 지형은 정점의 빛을 쓰고 이 값을 보지 않는다.
    let character = character_ambient(f.spec);
    let fog = env.fog.enabled().then_some(Fog {
        color: env.fog.color,
        start: env.fog.start,
        end: env.fog.end,
    });
    let comic = f.style && env.style.comic_on();
    out.push(RenderCommand::SetLighting(Lighting {
        ambient: srgb(character),
        steps: 0,
        dither: false,
        ground: Some(srgb(character * 0.45)),
        fog,
        cel: comic.then(|| cel_of(&env.style)),
    }));
    if comic {
        out.push(RenderCommand::SetInk(ink_of(
            &env.style, &env.fog, f.camera, f.roll, height, f.high,
        )));
    }
    // 번짐 — 높음 품질만 (총구 섬광·궤적·바이저처럼 스스로 빛나는 것)
    if f.high {
        out.push(RenderCommand::SetBloom(Bloom { strength: 0.9 }));
    }
    // 명세 광원 — 구운 뒤에는 지형(정점)과 캐릭터(프로브) 모두 이미 품고 있으니 보내지 않는다.
    // 굽기 전에만 캐릭터·큐브용으로 가까운 것을 실시간으로.
    if f.probes.is_none() {
        let mut near: Vec<_> = f.spec.lights.iter().collect();
        let eye = f.camera.pos;
        near.sort_by(|a, b| {
            let d = |l: &&crate::spec::LightSpec| Vec3::from(l.pos).distance_squared(eye);
            d(a).total_cmp(&d(b))
        });
        near.truncate(MAX_LIVE_LIGHTS);
        for l in near {
            out.push(RenderCommand::AddLight(PointLight {
                pos: Vec3::from(l.pos),
                color: l.color,
                radius: l.radius,
                intensity: l.intensity,
                baked: f.baked.is_some(),
            }));
        }
    }
    if f.playing && w.player.muzzle > 0.0 && f.live_lights > 0 {
        out.push(RenderCommand::AddLight(PointLight {
            pos: f.camera.pos + f.camera.forward() * 0.8,
            color: [1.0, 0.8, 0.45],
            radius: 7.0,
            intensity: 1.5,
            baked: false,
        }));
    }
    // 폭발·투사체의 빛 — 총구 섬광을 뺀 남은 자리만큼, 새 폭발부터
    let glows = w
        .impacts
        .iter()
        .rev()
        .filter_map(|i| match i.kind {
            ImpactKind::Blast(r) => Some((
                i.pos + i.normal * 0.5,
                [1.0, 0.65, 0.3],
                r * 2.5,
                2.5 * (1.0 - i.age / i.kind.life()),
            )),
            _ => None,
        })
        .chain(
            w.projectiles
                .iter()
                .map(|p| (p.prev_pos.lerp(p.pos, f.alpha), p.shot.color, 4.0, 0.9)),
        );
    for (pos, color, radius, intensity) in glows.take(f.live_lights.saturating_sub(1).min(8)) {
        out.push(RenderCommand::AddLight(PointLight {
            pos,
            color,
            radius,
            intensity,
            baked: false,
        }));
    }
    let muzzle_on = f.playing && w.player.muzzle > 0.0;

    out.push(RenderCommand::SetLayer(DrawLayer::Object));
    match f.baked {
        Some(mesh) => out.push(RenderCommand::DrawMesh {
            mesh,
            transform: Mat4::IDENTITY,
            tint: [1.0; 4],
            joints: None,
            dye: [1.0; 4],
        }),
        None => {
            for (b, color) in w.blocks.iter().zip(&w.block_colors) {
                out.push(draw(meshes.lit, boxed(b.center(), b.size()), *color));
            }
        }
    }

    for c in f.chunks {
        if !in_view(f.camera, c.center, c.radius, limit) {
            continue;
        }
        // 낮음 품질은 한 단계 일찍 성기게
        let near = (c.center.distance(f.camera.pos) - c.radius).max(0.0);
        let lod = (near / if f.high { LOD_STEP } else { LOD_STEP * 0.6 }) as usize;
        if let Some(&mesh) = c.lods.get(lod.min(c.lods.len().saturating_sub(1))) {
            out.push(draw_tinted(mesh, Mat4::IDENTITY, [1.0; 4]));
        }
    }

    // 블롭 그림자 — 지형 뒤, 적 앞에 낸다(반투명이라 아래 지형이 먼저 그려져 있어야 한다)
    for e in w.enemies.iter().filter(|e| e.alive()) {
        let pos = e.prev_pos.lerp(e.pos, f.alpha);
        // 그림자는 가까운 것만 보인다
        if !in_view(f.camera, pos, 2.0, limit.min(90.0)) {
            continue;
        }
        let Some(ground) = w.ground_below(pos + Vec3::Z * 0.1, 6.0) else {
            continue;
        };
        let lift = (pos.z - ground).max(0.0);
        // 높이 뜰수록 작고 옅게 (점프·낙하)
        let size = e.half() * 5.5 * (1.0 - lift / 8.0).max(0.4);
        out.push(RenderCommand::DrawMesh {
            mesh: meshes.shadow,
            transform: on_ground(w, Vec3::new(pos.x, pos.y, ground), size),
            tint: [1.0, 1.0, 1.0, (1.0 - lift / 6.0).clamp(0.2, 1.0)],
            joints: None,
            dye: [1.0; 4],
        });
    }

    // 「한 꼬치」로 이어진 적들 사이의 끈
    let mut last: Option<(u32, Vec3)> = None;
    for e in w.enemies.iter().filter(|e| e.alive()) {
        let Some((group, _)) = e.linked(w.time) else {
            continue;
        };
        let at = e.bounds().center();
        if let Some(m) = last
            .filter(|l| l.0 == group)
            .and_then(|l| beam(l.1, at, 0.02))
        {
            out.push(draw(meshes.glow, m, [1.0, 0.45, 0.6]));
        }
        last = Some((group, at));
    }

    // 떨어진 무기 — 도는 모델과 등급 색 빛기둥 (등급이 높을수록 높다)
    // 함선 모듈 — 포탑의 총열(전용 모델이 올 때까지)과 고장 연기
    for q in &w.posts {
        if !in_view(f.camera, q.pos + Vec3::Z, 3.0, limit.min(160.0)) {
            continue;
        }
        if q.broken {
            // 모델에 연기 구멍이 있으면 거기서
            let body = (w.props.iter())
                .find(|p| p.fixture && p.solid && p.pos.distance_squared(q.pos) < 1e-4);
            let vent = body.and_then(|p| {
                let m = f.models.get(&p.model)?;
                let clip = m.clip_duration("broken").map(|d| ("broken", d - 1e-3));
                let at = m.node("vent", clip.map(|c| c.0), clip.map_or(0.0, |c| c.1))?;
                let place = m.transform(p.pos, p.yaw, p.height);
                Some(place.transform_point3(at.transform_point3(Vec3::ZERO)))
            });
            let base = vent.unwrap_or(q.pos + Vec3::Z);
            // 겹치는 회색 덩어리 — 아래는 짙고 위로 갈수록 옅고 크다
            let light = probe_factor(f.probes, q.pos + Vec3::Z * 2.0, character);
            let puffs = if f.high { 12u32 } else { 7 };
            for n in 0..puffs {
                let rise = (w.time * 0.22 + n as f32 / puffs as f32).fract();
                let lean = Vec3::new(0.6, 0.3, 0.0) * rise * rise;
                let sway = (n as f32 * 2.4 + w.time * 0.8).sin() * 0.1;
                let at = base + Vec3::Z * (1.9 * rise) + lean + Vec3::X * sway;
                let size = (0.2 + 0.5 * rise) * (1.0 - rise.powi(4));
                let shade = lit_color([0.42 + 0.3 * rise; 3], light);
                out.push(draw(meshes.ball, boxed(at, Vec3::splat(size)), shade));
            }
        } else if q.kind == PostKind::Turret
            // 전용 모델은 제 총열이 돈다
            && !(w.props.iter().filter(|p| p.fixture && p.pos.distance_squared(q.pos) < 1e-4))
                .any(|p| f.models.get(&p.model).is_some_and(|m| m.joint_index("yaw").is_some()))
        {
            let light = probe_factor(f.probes, q.muzzle(), character);
            let t = &q.turret;
            let turn = Quat::from_rotation_z(t.yaw);
            let aim = turn * Quat::from_rotation_y(-t.pitch);
            let body = |rot: Quat, off: Vec3, size: Vec3| {
                Mat4::from_scale_rotation_translation(size, rot, q.muzzle() + rot * off)
            };
            let shell = lit_color([0.86, 0.88, 0.9], light);
            let dark = lit_color([0.2, 0.22, 0.27], light);
            let post = Vec3::new(0.0, 0.0, -0.48);
            out.push(draw(
                meshes.lit,
                body(turn, post, Vec3::new(0.22, 0.22, 0.7)),
                dark,
            ));
            out.push(draw(
                meshes.lit,
                body(aim, Vec3::ZERO, Vec3::new(0.62, 0.5, 0.36)),
                shell,
            ));
            let kick = 0.12 * (1.0 - (w.time - t.fired_at) * 9.0).clamp(0.0, 1.0);
            for y in [-0.13, 0.13] {
                let at = Vec3::new(0.6 - kick, y, 0.0);
                out.push(draw(
                    meshes.lit,
                    body(aim, at, Vec3::new(0.62, 0.09, 0.09)),
                    dark,
                ));
            }
            let eye = Vec3::new(0.3, 0.0, 0.14);
            out.push(draw(
                meshes.glow,
                body(aim, eye, Vec3::new(0.06, 0.24, 0.05)),
                [0.45, 0.95, 1.0],
            ));
        }
    }

    // 배치 자리 — 빈 자리는 네 귀의 표시등, 워프 지원기는 멀리서 보이는 빛기둥
    for pad in &w.place.pads {
        if pad.beacon && in_view(f.camera, pad.pos + Vec3::Z * 9.0, 12.0, limit.min(320.0)) {
            let sway = 1.0 + 0.12 * (w.time * 1.6).sin();
            out.push(draw(
                meshes.glow,
                boxed(
                    pad.pos + Vec3::Z * 10.0,
                    Vec3::new(0.09 * sway, 0.09 * sway, 16.0),
                ),
                pad.color,
            ));
        }
        if pad.filled || !in_view(f.camera, pad.pos + Vec3::Z, 2.5, limit.min(120.0)) {
            continue;
        }
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            let mut corner = pad.pos + Vec3::new(x, y, 0.0) * 1.2;
            corner.z = w.place.floor(corner.x, corner.y).unwrap_or(corner.z);
            out.push(draw(
                meshes.glow,
                boxed(corner + Vec3::Z * 0.12, Vec3::new(0.1, 0.1, 0.24)),
                pad.color,
            ));
        }
    }

    draw_dungeon(f, meshes, out, joints);
    draw_incident(f, meshes, out, joints);
    for d in &w.drops {
        if !in_view(f.camera, d.pos + Vec3::Z, 2.5, limit.min(120.0)) {
            continue;
        }
        let color = d.item.rarity.color();
        let pop = ((w.time - d.born) * 4.0).clamp(0.0, 1.0);
        // 줍는 거리에서는 기둥을 낮춘다 — 조준점을 가리지 않게
        let near = f.playing && d.pos.distance(w.player.pos) < 3.5;
        let tall = if near {
            0.4
        } else {
            1.0 + 0.7 * f32::from(d.item.rarity as u8)
        } * pop;
        out.push(draw(
            meshes.glow,
            boxed(
                d.pos + Vec3::Z * (tall * 0.5),
                Vec3::new(0.035, 0.035, tall),
            ),
            color,
        ));
        out.push(draw(
            meshes.glow,
            boxed(d.pos + Vec3::Z * 0.02, Vec3::new(0.5, 0.5, 0.02) * pop),
            color,
        ));
        if let Some(model) = f.models.get(&d.weapon.model) {
            let at = d.pos + Vec3::Z * (0.55 + 0.06 * (w.time * 2.0 + d.born).sin());
            let light = probe_factor(f.probes, at, character);
            let [r, g, b] = lit_color([1.0; 3], light);
            let joints_at = model.skinned().then(|| {
                let at = joints.len() as u32;
                joints.extend(model.pose(None, 0.0));
                at
            });
            out.push(RenderCommand::DrawMesh {
                mesh: model.mesh,
                transform: model.transform(at, w.time * 1.2 + d.born, model.height()),
                tint: [r, g, b, 1.0],
                joints: joints_at,
                dye: [1.0; 4],
            });
        }
    }

    // 소품 — 모델만 (없으면 그리지 않는다). 밝기는 그 자리의 프로브, 발밑에 둥근 그림자
    for p in &w.props {
        let Some(model) = f.models.get(&p.model) else {
            continue;
        };
        let reach = p
            .bounds
            .map_or(p.height.max(1.0), |b| b.size().length() * 0.5);
        let middle = p.pos + Vec3::Z * (p.height * 0.5);
        // 멀어서 몇 픽셀밖에 안 되는 것도 뺀다
        if !in_view(f.camera, middle, reach, limit.min(reach * 130.0)) {
            continue;
        }
        // 함선만 한 것은 한가운데(입구 조명 속)가 아니라 지붕 위의 밝기로
        let lit_at = match p.bounds {
            Some(b) if reach > 8.0 => b.center().with_z(b.max.z + 2.0),
            _ => middle,
        };
        let factor = probe_factor(f.probes, lit_at, character);
        // 고장 난 모듈 — 기울고 그을린다
        let post =
            (w.posts.iter()).find(|q| p.fixture && p.solid && q.pos.distance_squared(p.pos) < 1e-4);
        let broken = post.is_some_and(|q| q.broken);
        let falls = model.clip_duration("broken").is_some();
        let [r, g, b] = lit_color([if broken { 0.42 } else { 1.0 }; 3], factor);
        let mut place = model.transform(p.pos, p.yaw, p.height);
        if broken && !falls {
            let tilt = Quat::from_rotation_x(0.2);
            place = Mat4::from_translation(p.pos)
                * Mat4::from_quat(tilt)
                * Mat4::from_translation(-p.pos)
                * place;
        }
        let joints_at = model.skinned().then(|| {
            let at = joints.len() as u32;
            joints.extend(match post {
                Some(q) => module_pose(model, q, p.yaw, w.time),
                // 함선 — 맵에 들어온 때부터 내려앉아 발판을 편다
                None => match model.clip_duration("land") {
                    Some(d) => model.pose(Some("land"), w.time.min(d - 1e-3)),
                    None => model.pose(None, 0.0),
                },
            });
            at
        });
        out.push(RenderCommand::DrawMesh {
            mesh: model.mesh,
            transform: place,
            tint: [r, g, b, 1.0],
            joints: joints_at,
            dye: [1.0; 4],
        });
        // 함선만 한 것은 구운 그림자가 있다
        let size = model.half_width(p.height) * 4.5;
        if size < 16.0 {
            out.push(RenderCommand::DrawMesh {
                mesh: meshes.shadow,
                transform: on_ground(w, p.pos, size),
                tint: [1.0; 4],
                joints: None,
                dye: [1.0; 4],
            });
        }
    }
    // 거두는 모듈 — 펼치기를 거꾸로
    for p in &w.packing {
        let Some(model) = f.models.get(&p.model) else {
            continue;
        };
        let Some(d) = model.clip_duration("deploy").filter(|_| model.skinned()) else {
            continue;
        };
        let light = probe_factor(f.probes, p.pos + Vec3::Z, character);
        let [r, g, b] = lit_color([1.0; 3], light);
        let at = joints.len() as u32;
        joints.extend(model.pose(Some("deploy"), (d - (w.time - p.at)).clamp(0.0, d - 1e-3)));
        out.push(RenderCommand::DrawMesh {
            mesh: model.mesh,
            transform: model.transform(p.pos, p.yaw, 0.0),
            tint: [r, g, b, 1.0],
            joints: Some(at),
            dye: [1.0; 4],
        });
    }

    // 적 — 모델이 있으면 스킨 메쉬(상태별 클립), 없으면 상자(몸통 + 머리, 쓰러지면 눕는다).
    // 밝기는 그 자리의 프로브를 따른다. 모델의 총구 소켓 자리를 모아 두었다가 적 궤적을 거기서 낸다.
    let mut enemy_muzzles: Vec<Option<Vec3>> = vec![None; w.enemies.len()];
    for (index, e) in w.enemies.iter().enumerate() {
        let pos = e.prev_pos.lerp(e.pos, f.alpha);
        if !in_view(f.camera, pos + Vec3::Z, e.height, limit.min(260.0)) {
            continue;
        }
        let half = e.half();
        let factor = probe_factor(f.probes, pos + Vec3::Z * (e.height * 0.6), character);
        // 상태이상 — 몸이 그 색으로 물들고 둘레에 빛 조각이 돈다
        let mut wash = [1.0f32; 3];
        for (k, s) in e.afflict.statuses.iter().enumerate() {
            let c = s.element.color();
            wash = std::array::from_fn(|n| wash[n] * (0.45 + 0.65 * c[n]));
            let place = pos + Vec3::Z * (e.height * 0.5);
            // 적마다 다른 칸에서 시작한다
            let play = Play::Loop(w.time + index as f32 * 0.37);
            let span = (e.height * 1.15, half);
            if fx.face(status_fx(s.element), play, place, span, c) {
                continue;
            }
            for n in 0..if f.high { 5u32 } else { 3 } {
                let turn = w.time * 2.6 + n as f32 * 2.4 + k as f32;
                let rise = (w.time * 0.7 + n as f32 * 0.37).fract();
                let at = pos
                    + Vec3::new(turn.cos(), turn.sin(), 0.0) * (half * 1.25)
                    + Vec3::Z * (e.height * (0.15 + 0.85 * rise));
                let size = e.height * 0.045 * (1.0 - rise * 0.6);
                out.push(draw(meshes.ball_glow, boxed(at, Vec3::splat(size)), c));
            }
        }
        // 출혈 — 몸에서 떨어지는 붉은 방울. 겹칠수록 많다
        let bleeding = e.alive() && e.afflict.bleed.left(w.time).is_some();
        let stacks = f32::from(e.afflict.bleed.stacks);
        let bled = bleeding
            && fx.face(
                "fx_bleed",
                Play::Loop(w.time + index as f32 * 0.29),
                pos + Vec3::Z * (e.height * 0.55),
                (e.height * (0.6 + 0.15 * stacks), half),
                // 짐승은 피, 기계는 붉은 유압유 — 검은 기름은 어두운 몸에 묻힌다
                if e.organic {
                    [0.85, 0.04, 0.06]
                } else {
                    [1.0, 0.24, 0.1]
                },
            );
        if bleeding && !bled {
            for n in 0..u32::from(e.afflict.bleed.stacks) * 2 {
                let turn = n as f32 * 2.4 + index as f32;
                let fall = (w.time * 1.3 + n as f32 * 0.29).fract();
                let side = Vec3::new(turn.cos(), turn.sin(), 0.0) * (half * 1.05);
                let at = pos + side + Vec3::Z * (e.height * 0.6 * (1.0 - fall * fall));
                let size = Vec3::new(0.035, 0.035, 0.09) * (1.0 - fall * 0.4);
                out.push(draw(meshes.ball_glow, boxed(at, size), [0.85, 0.04, 0.06]));
            }
        }
        // 기절은 별, 해킹당한 아군은 청록 고리
        let turned = e.alive() && e.turned(w.time);
        let head = pos + Vec3::Z * (e.height * 1.05);
        let span = (e.height * 0.6, half);
        if turned
            && !fx.face(
                "fx_hacked",
                Play::Loop(w.time),
                head,
                span,
                [0.2, 1.0, 0.85],
            )
        {
            for n in 0..6 {
                let a = w.time * 3.0 + n as f32 * std::f32::consts::FRAC_PI_3;
                let ring = Vec3::new(a.cos(), a.sin(), 0.0) * (half + 0.3);
                out.push(draw(
                    meshes.ball_glow,
                    boxed(pos + ring + Vec3::Z * (e.height * 1.05), Vec3::splat(0.1)),
                    [0.2, 1.0, 0.85],
                ));
            }
        }
        let acts_dizzy =
            (f.models.get(&e.model)).is_some_and(|m| m.clip_duration("stunned").is_some());
        if e.stunned(w.time) && !acts_dizzy {
            for n in 0..3 {
                let a = w.time * 7.0 + n as f32 * 2.1;
                let at = pos
                    + Vec3::new(a.cos(), a.sin(), 0.0) * (e.height * 0.16)
                    + Vec3::Z * (e.height * 1.08);
                out.push(draw(
                    meshes.ball_glow,
                    boxed(at, Vec3::splat(e.height * 0.05)),
                    [0.55, 0.85, 1.0],
                ));
            }
        }
        if let Some(model) = f.models.get(&e.model) {
            // 맞은 순간은 하얗게 번쩍
            let light = if e.flash > 0.0 { factor * 2.5 } else { factor };
            let [r, g, b] = lit_color([1.0; 3], light);
            let joints_at = if model.skinned() {
                let (clip, time) = crate::models::choose_clip(
                    &|name| model.clip_duration(name),
                    crate::models::AnimInput {
                        now: w.time,
                        moving: e.moving,
                        shot_at: e.shot_at,
                        hit_at: e.hit_at,
                        died_at: e.died_at,
                        phase: index as f32 * 0.37,
                        alerted_at: e.alerted_at,
                        reload_until: e.reload_until,
                        chasing: e.alert,
                        strafe: e.strafe,
                        act: w.boss_clip(index),
                        dragged: w.dragged(index),
                        stunned: e.stunned(w.time),
                        knocked_at: e.afflict.knocked_at,
                        hacked_at: e.afflict.hacked_at,
                        hit_side: e.hit_side,
                        fell_back: e.fell_back,
                    },
                );
                let at = joints.len() as u32;
                joints.extend(model.pose(clip, time));
                enemy_muzzles[index] = model.node("muzzle", clip, time).map(|m| {
                    model
                        .transform(pos, e.yaw, e.height)
                        .transform_point3(m.w_axis.truncate())
                });
                Some(at)
            } else {
                None
            };
            out.push(RenderCommand::DrawMesh {
                mesh: model.mesh,
                transform: model.transform(pos, e.yaw, e.height),
                tint: [r * wash[0], g * wash[1], b * wash[2], 1.0],
                joints: joints_at,
                dye: [1.0; 4],
            });
            continue;
        }
        if e.alive() {
            let color = if e.flash > 0.0 {
                [1.0; 3]
            } else {
                lit_color(e.color, factor)
            };
            let body_h = e.height * 0.78;
            let rot = Quat::from_rotation_z(e.yaw);
            out.push(draw(
                meshes.lit,
                Mat4::from_scale_rotation_translation(
                    Vec3::new(half * 1.6, half * 2.0, body_h),
                    rot,
                    pos + Vec3::Z * (body_h * 0.5),
                ),
                color,
            ));
            let head = e.height - body_h;
            out.push(draw(
                meshes.lit,
                Mat4::from_scale_rotation_translation(
                    Vec3::splat(head * 0.9),
                    rot,
                    pos + Vec3::Z * (body_h + head * 0.5),
                ),
                color.map(|c| (c * 1.15).min(1.0)),
            ));
            // 눈 — 보는 쪽을 알게
            let (s, c) = e.yaw.sin_cos();
            let eye = pos + Vec3::new(c, s, 0.0) * (head * 0.46) + Vec3::Z * (body_h + head * 0.6);
            out.push(draw(
                meshes.glow,
                Mat4::from_scale_rotation_translation(
                    Vec3::new(0.02, head * 0.6, head * 0.12),
                    rot,
                    eye,
                ),
                [1.0, 0.95, 0.4],
            ));
        } else {
            out.push(draw(
                meshes.lit,
                Mat4::from_scale_rotation_translation(
                    Vec3::new(e.height * 0.8, half * 2.0, half * 0.8),
                    Quat::from_rotation_z(e.yaw),
                    pos + Vec3::Z * (half * 0.4),
                ),
                lit_color(e.color.map(|c| c * 0.35), factor),
            ));
        }
    }

    // 목표 지점
    if f.spec.goal.kind == GoalKind::Reach && !w.place.open {
        let c = Vec3::from(f.spec.goal.center);
        let r = f.spec.goal.radius;
        let pulse = 0.75 + 0.25 * (w.time * 4.0).sin();
        out.push(draw(
            meshes.glow,
            boxed(c + Vec3::Z * 0.03, Vec3::new(r * 2.0, r * 2.0, 0.04)),
            [1.0 * pulse, 0.85 * pulse, 0.2],
        ));
        out.push(draw(
            meshes.glow,
            boxed(c + Vec3::Z * 4.0, Vec3::new(0.12, 0.12, 8.0)),
            [1.0, 0.9, 0.35],
        ));
    }

    // 출구 — 빛나는 문틀
    for e in &w.place.exits {
        let (b, c) = (e.bounds.size(), e.bounds.center());
        if !in_view(f.camera, c, b.length(), limit) {
            continue;
        }
        let wide = b.x.max(b.y);
        let side = if b.x >= b.y { Vec3::X } else { Vec3::Y };
        let pulse = 0.75 + 0.25 * (w.time * 3.0).sin();
        let color = [0.3 * pulse, 0.85 * pulse, pulse];
        let post = Vec3::new(0.16, 0.16, b.z);
        for k in [-0.5, 0.5] {
            out.push(draw(meshes.glow, boxed(c + side * (wide * k), post), color));
        }
        let bar = side * wide + (Vec3::ONE - side) * 0.16;
        out.push(draw(
            meshes.glow,
            boxed(c + Vec3::Z * (b.z * 0.5), bar),
            color,
        ));
    }

    // 관찰 중에는 플레이어 시작 자리를 보여 준다
    if !f.playing {
        let p = w.player.prev_pos.lerp(w.player.pos, f.alpha);
        out.push(draw(
            meshes.glow,
            boxed(p + Vec3::Z * 0.9, Vec3::new(0.5, 0.5, 1.8)),
            [0.25, 0.85, 1.0],
        ));
        let (s, c) = w.player.yaw.sin_cos();
        if let Some(t) = beam(
            p + Vec3::Z * 1.5,
            p + Vec3::Z * 1.5 + Vec3::new(c, s, 0.0) * 1.2,
            0.08,
        ) {
            out.push(draw(meshes.glow, t, [0.25, 0.85, 1.0]));
        }
    }

    // 1인칭 총 모델과 그 총구 (월드) — 내 궤적도 총구에서 나간다
    if f.playing {
        draw_body(f, meshes, character, out, joints);
        draw_decoy(f, meshes, out, joints);
        draw_supply(f, meshes, out);
        draw_helper(f, meshes, out);
        draw_tools(f, meshes, character, out, joints, &mut fx);
    }
    let holding =
        f.playing && w.state != State::Lost && w.hands_visible() && w.player.body.settled();
    let kick = if w.player.muzzle > 0.0 { 0.04 } else { 0.0 };
    let gun_model = w
        .weapon()
        .filter(|_| holding)
        .and_then(|wp| f.models.get(&wp.model));
    // 1인칭 손 — 총과 원점(손잡이)이 같다. 손 애니메이션의 뿌리 관절이 총도 움직인다(대기·걷기·사격·재장전).
    let hands = f
        .models
        .get(VIEWMODEL_HANDS)
        .filter(|m| holding && m.skinned());
    let style = w
        .weapon()
        .map_or(crate::spec::ReloadStyle::Mag, |wp| wp.reload_style);
    let vm = hands.map(|m| viewmodel_frame(&|n| m.clip_duration(n), &w.player, style, w.time));
    // 넣는 중이면 바꾸기 전 총을 그린다
    let gun_model = match vm {
        Some(v) if v.holstering => w
            .weapons
            .get(w.player.prev_weapon)
            .and_then(|wp| f.models.get(&wp.model))
            .filter(|_| holding),
        _ => gun_model,
    };
    // 손의 뿌리 관절(vm_root) — 대기·걷기·반동이 총도 움직인다
    let hands_root = match (hands, vm) {
        (Some(m), Some(v)) => m
            .node("vm_root", v.hands.0, v.hands.1)
            .unwrap_or(Mat4::IDENTITY),
        _ => Mat4::IDENTITY,
    };
    // 총의 부품 클립 — 손 클립과 같은 이름이 총에도 있으면 같은 시각으로 (정조준 반동은 총의 fire)
    let gun_clip = match (gun_model, vm) {
        (Some(g), Some(v)) => match v.hands.0 {
            Some(name) if g.clip_duration(name).is_some() => (Some(name), v.hands.1),
            Some("fire_ads") if g.clip_duration("fire").is_some() => (Some("fire"), v.hands.1),
            // 매달린 동안은 손이 총을 따르지 않는다 — 노리쇠만 움직인다
            Some(name) if name.starts_with("ledge_") => {
                let since = w.time - w.player.fired_at;
                match g.clip_duration("fire") {
                    Some(d) if (0.0..d).contains(&since) => (Some("fire"), since),
                    _ => (None, 0.0),
                }
            }
            _ => (None, 0.0),
        },
        _ => (None, 0.0),
    };
    // 총 소켓 (총 공간) — 펌프·볼트에 붙은 소켓은 총 클립을 따라 움직인다
    let socket = |name: &str| {
        gun_model
            .and_then(|g| g.node(name, gun_clip.0, gun_clip.1))
            .map(|m| m.w_axis.truncate())
    };
    let (right, up, fwd) = tilted(f.camera, f.roll);
    // 손이 없으면 반동·재장전을 코드로 흉내 낸다
    let hanging = vm
        .and_then(|v| v.hands.0)
        .is_some_and(|c| c.starts_with("ledge_"));
    let (pose, offset) = if hands.is_some() && !hanging {
        (Quat::IDENTITY, Vec3::ZERO)
    } else {
        gun_motion(&w.player)
    };
    let (pose, offset) = if vm
        .and_then(|v| v.hands.0)
        .is_some_and(|c| PARKOUR_CLIPS.contains(&c))
        || stance_clip(&w.player)
            .zip(hands)
            .is_some_and(|(c, m)| m.clip_duration(c).is_some())
    {
        (pose, offset)
    } else {
        let (turn, shift) = parkour_motion(&w.player, w.time);
        (pose * turn, offset + shift)
    };
    // 손잡이 자리 — 허리 사격은 화면 오른쪽 아래(긴 총은 개머리가 눈 뒤로 빠져 화면 밖이 된다).
    // 정조준하면 총의 조준선 소켓(sight)이 시선 한가운데에 온다 — 소켓이 없으면 총의 가장 높은 곳이 시선 바로 아래.
    let a = w.player.aim.clamp(0.0, 1.0);
    // 권총은 짧아서 더 내밀고 올려야 쥔 손이 보인다. 긴 총을 그만큼 내밀면 개머리가 화면을 가린다
    let (down, ahead) = if style == crate::spec::ReloadStyle::Pistol {
        (0.15, 0.44)
    } else {
        (0.165, 0.38)
    };
    // 착지 충격 — 눈이 내려앉는 만큼 총도 조금 더 처진다
    let hip = f.camera.pos + right * 0.17 - up * (down + w.player.dip * 0.25) + fwd * ahead;
    let aimed = match socket("sight") {
        // 총 공간 (앞 x, 왼쪽 y, 위 z) → 조준선이 눈 앞 `relief` m 에 오게. 손잡이는 눈보다 0.2m 앞 이상
        Some(s) => {
            let relief = (s.x + 0.2).max(0.16);
            f.camera.pos + fwd * (relief - s.x) + right * s.y - up * s.z
        }
        None => {
            let top = gun_model.map_or(0.06, |m| m.top());
            f.camera.pos - up * (top + 0.012) + fwd * 0.32
        }
    };
    // 달리기 — 총을 아래·안쪽으로 비껴 든다 (손 모델에 sprint 클립이 있으면 그것이 한다)
    let run = if hands.is_some_and(|m| m.clip_duration("sprint").is_some()) {
        0.0
    } else {
        w.player.sprint.clamp(0.0, 1.0)
    };
    let grip = hip.lerp(aimed, a) + up * (offset.z - 0.06 * run) + fwd * (offset.x - 0.04 * run)
        - right * (0.04 * run);
    let sprint_pose = Quat::from_rotation_z(0.55 * run) * Quat::from_rotation_y(0.3 * run);
    let view_base = Mat4::from_rotation_translation(
        Quat::from_mat3(&Mat3::from_cols(fwd, -right, up)) * pose * sprint_pose,
        grip,
    );
    let gun_view = gun_model.map(|model| {
        let transform = view_base * hands_root;
        let muzzle = socket("muzzle").unwrap_or_else(|| model.tip());
        (model, transform, transform.transform_point3(muzzle))
    });
    // 손 관절 — 총 소켓(grip_r·grip_l)에 손바닥이 닿게 IK (손 모델 공간 = view_base, 총 = view_base × 뿌리)
    // 클립의 왼손이 찌르는 자리에 오면(고친 클립) 클립대로, 아니면 코드가 이끈다
    let stab = w.injecting().zip(hands).map(|(t, m)| {
        let palm = |t| m.node("palm_l", Some("use_injector"), t);
        let hits = palm(INJECT_CHECK)
            .is_some_and(|p| p.w_axis.truncate().distance(INJECT_AT) < INJECT_NEAR);
        (t, palm(t).filter(|_| hits))
    });
    let own_stab = stab.and_then(|s| s.1).map(|p| p.w_axis.truncate());
    let jab = stab.filter(|_| own_stab.is_none()).map(|(t, _)| {
        let from = socket("grip_l").map_or(INJECT_HOLD, |s| hands_root.transform_point3(s));
        jab_path(t / crate::sim::items::INJECT_TIME, from)
    });
    let hands_pose = match (hands, vm) {
        (Some(m), Some(v)) => {
            let target = |name: &str| socket(name).map(|s| hands_root.transform_point3(s));
            let mut chains = Vec::new();
            // 주사를 놓는 동안은 대기 자세에서 왼손만 이끈다
            let (clip, at) = if jab.is_some() {
                (Some("idle"), 0.0)
            } else {
                v.hands
            };
            for (upper, fore, hand, palm, grip) in ARMS {
                // 클립이 이 팔을 움직이면(재장전·그래플…) 클립대로, 아니면 총 손잡이에 붙인다
                let animated = jab.is_none()
                    && clip.is_some_and(|c| [upper, fore, hand].iter().any(|b| m.clip_moves(c, b)));
                let to = match jab {
                    Some(at) if grip == "grip_l" => Some(at),
                    _ => target(grip),
                };
                if !animated && let Some(t) = to {
                    chains.push(nexus_assets::IkChain {
                        root: upper,
                        mid: fore,
                        effector: palm,
                        target: t,
                    });
                }
            }
            Some(m.pose_ik(clip, at, &chains))
        }
        _ => None,
    };

    // 회복 주사 — 왼손바닥에. 바늘(모델의 아래쪽)이 오른팔을 향한다
    if let (Some(at), Some(item)) = (own_stab.or(jab), f.models.get(INJECTOR)) {
        let aim = Quat::from_rotation_arc(Vec3::NEG_Z, (INJECT_AT - INJECT_HOLD).normalize());
        out.push(RenderCommand::DrawMesh {
            mesh: item.mesh,
            transform: view_base * Mat4::from_rotation_translation(aim, at),
            tint: [1.0; 4],
            joints: None,
            dye: [1.0; 4],
        });
    }

    // 손목 그래플 장치 — 손의 forearm_l 을 따라간다 (장치 원점 = forearm_l 머리, 손 모델 공간 = view_base)
    let launcher = f
        .models
        .get(GRAPPLE_LAUNCHER)
        .filter(|_| holding && w.player.moves.grapple_range > 0.0);
    let launcher_tf = match (launcher, hands, &hands_pose) {
        (Some(_), Some(h), Some(pose)) => h
            .joint_index("forearm_l")
            .and_then(|j| pose.get(j))
            .zip(h.node("forearm_l", None, 0.0))
            .map(|(skin, bind)| view_base * *skin * Mat4::from_translation(bind.w_axis.truncate())),
        _ => None,
    };
    let hook_origin = launcher_tf.zip(launcher).and_then(|(tf, l)| {
        l.node("hook_origin", None, 0.0)
            .map(|o| tf.transform_point3(o.w_axis.truncate()))
    });

    // 그래플 — 갈고리가 날아가 박히고, 줄은 날아가는 동안 출렁이다 당기면 팽팽해진다
    if let Some(anchor) = w.player.grapple.filter(|_| f.playing) {
        let p = &w.player;
        let from = hook_origin
            .or(gun_view.map(|(_, _, tip)| tip))
            .unwrap_or(f.camera.pos - up * 0.25 + right * 0.15);
        let fly_total = (anchor.distance(from) / crate::sim::HOOK_SPEED).max(0.05);
        let progress = if p.grapple_fly > 0.0 {
            (1.0 - p.grapple_fly / fly_total).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let hook_at = from.lerp(anchor, progress);
        let tension = if p.grapple_fly > 0.0 {
            0.0
        } else {
            (p.grapple_time * 4.0).min(1.0)
        };
        let slack = 1.0 - tension;
        let len = hook_at.distance(from);
        let wave = (w.time * 28.0).sin();
        let side = (hook_at - from).cross(Vec3::Z).normalize_or_zero();
        const SEGS: usize = 10;
        let point = |i: usize| {
            let t = i as f32 / SEGS as f32;
            let bow = 4.0 * t * (1.0 - t);
            from.lerp(hook_at, t) - Vec3::Z * (slack * len * 0.07 * bow)
                + side * (slack * len * 0.02 * bow * wave)
        };
        for i in 0..SEGS {
            if let Some(m) = beam(point(i), point(i + 1), 0.014) {
                out.push(draw(meshes.lit, m, [0.1, 0.1, 0.12]));
            }
        }
        let dir = (hook_at - from).normalize_or(fwd);
        let rot = Quat::from_rotation_arc(Vec3::X, dir);
        match f.models.get(GRAPPLE_HOOK) {
            // 갈고리 원점은 줄이 묶이는 뒤끝 — 박힌 뒤에는 앞쪽이 벽 속으로 들어가게
            Some(hook) => out.push(draw_tinted(
                hook.mesh,
                Mat4::from_rotation_translation(rot, hook_at - dir * (0.1 * progress)),
                [1.0; 4],
            )),
            None => out.push(draw(
                meshes.glow,
                Mat4::from_scale_rotation_translation(Vec3::splat(0.12), rot, hook_at),
                [0.5, 0.85, 1.0],
            )),
        }
        // 박히는 순간 번쩍
        if p.grapple_fly <= 0.0 && p.grapple_time < 0.15 {
            let k = 1.0 - p.grapple_time / 0.15;
            out.push(draw(
                meshes.glow,
                Mat4::from_scale_rotation_translation(Vec3::splat(0.35 * k), rot, anchor),
                [1.0, 0.9, 0.6],
            ));
        }
    }

    // 탄 궤적
    for t in &w.tracers {
        let from = match (gun_view, t.shooter) {
            (Some((_, _, tip)), _) if t.mine => tip,
            (_, Some(i)) => enemy_muzzles.get(i).copied().flatten().unwrap_or(t.from),
            _ => t.from,
        };
        if let Some(m) = beam(from, t.to, 0.012) {
            out.push(draw(meshes.glow, m, t.color));
        }
    }

    draw_staff(f, meshes, gun_view.map(|g| g.2), out, &mut fx);
    draw_smoke(f, meshes, out, &mut fx);
    draw_pools(f, meshes, out, &mut fx);
    build_shots(f, meshes, character, out, &mut fx);
    // 이펙트 그림은 깊이를 쓰지 않는다 — 월드의 불투명한 것을 다 낸 뒤에
    // 상태가 옮아가는 줄
    for (a, b, element, k) in w.links() {
        let ends = (a.lerp(b, 0.05), b);
        fx.line(
            "fx_spread",
            Play::Once(k),
            ends,
            (0.8, false),
            element.color(),
        );
    }
    fx.finish(out);

    // 1인칭 총 — 표시 층이라 늘 앞
    // 저격 조준경을 들여다보는 동안은 총·손을 그리지 않는다 (HUD 가 둥근 시야를 그린다)
    let scoped = w.player.aim > 0.85 && w.weapon().is_some_and(|wp| crate::sim::aim_zoom(wp) < 0.5);
    if holding && !scoped {
        out.push(RenderCommand::SetLayer(DrawLayer::Overlay));
        let (right, up, fwd) = tilted(f.camera, f.roll);
        let rot = Quat::from_mat3(&Mat3::from_cols(fwd, -right, up));
        let base = f.camera.pos + right * 0.16 - up * 0.15 + fwd * (0.62 - kick);
        // 눈 자리 밝기 — 구웠으면 프로브(그림자·지붕·광원 반영), 아니면 대략
        let mut eye = match f.probes.and_then(|p| p.sample(f.camera.pos)) {
            Some(light) => light,
            None => light_at_eye(f.spec, f.camera.pos),
        };
        if muzzle_on {
            eye += Vec3::new(1.0, 0.8, 0.45);
        }
        if let (Some(model), Some(pose)) = (hands, hands_pose) {
            let at = joints.len() as u32;
            joints.extend(pose);
            out.push(RenderCommand::DrawMesh {
                mesh: model.mesh,
                transform: view_base,
                tint: tint(lit_color([1.0; 3], eye)),
                joints: Some(at),
                dye: [1.0; 4],
            });
        }
        if let (Some(l), Some(tf)) = (launcher, launcher_tf) {
            out.push(draw_tinted(l.mesh, tf, tint(lit_color([1.0; 3], eye))));
        }
        if let Some((model, transform, tip)) = gun_view {
            // 모델 총 — 그림 색 그대로, 눈 자리 밝기만 곱한다. 펌프·볼트가 있는 총은 그 클립 자세로
            let gun_joints = model.skinned().then(|| {
                let at = joints.len() as u32;
                joints.extend(model.pose(gun_clip.0, gun_clip.1));
                at
            });
            out.push(RenderCommand::DrawMesh {
                mesh: model.mesh,
                transform,
                tint: tint(lit_color([1.0; 3], eye)),
                joints: gun_joints,
                dye: [1.0; 4],
            });
            // 「환급」 이 덧입힌 속성의 빛
            if let Some(element) = w.coating() {
                let play = Play::Loop(w.time);
                fx.glow("fx_coat", play, tip, 0.16, element.color());
                fx.finish(out);
            }
            if muzzle_on {
                out.push(draw(
                    meshes.glow,
                    Mat4::from_scale_rotation_translation(Vec3::splat(0.035), rot, tip),
                    [1.0, 0.85, 0.4],
                ));
            }
            return;
        }
        // 모델이 없는 총 — 상자 둘. 총 색이 아주 어두워도 모양은 보이게 바닥값을 둔다
        let gun = w.weapon().map_or([0.2; 3], |w| w.color).map(|c| c.max(0.3));
        // 밝기는 선형에서 곱하고 sRGB 틴트로 되돌린다
        let lit = crate::bake::linear(gun) * eye;
        let body = tint(encode(lit));
        let grip = tint(encode(lit * 0.6));
        out.push(draw_tinted(
            meshes.lit,
            Mat4::from_scale_rotation_translation(Vec3::new(0.34, 0.045, 0.06), rot, base),
            body,
        ));
        out.push(draw_tinted(
            meshes.lit,
            Mat4::from_scale_rotation_translation(
                Vec3::new(0.06, 0.04, 0.11),
                rot,
                base - fwd * 0.1 - up * 0.07,
            ),
            grip,
        ));
        if muzzle_on {
            out.push(draw(
                meshes.glow,
                Mat4::from_scale_rotation_translation(Vec3::splat(0.06), rot, base + fwd * 0.2),
                [1.0, 0.85, 0.4],
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 고개를 오른쪽으로 기울이면 오른쪽에 있던 것이 화면 위로 올라가고, 한가운데는 그대로다.
    #[test]
    fn a_tilted_head_turns_the_picture_around_its_center() {
        let cam = Camera3d::default();
        let vp = tilted_view_proj(&cam, 0.3);
        let (right, up, fwd) = tilted(&cam, 0.3);
        let ahead = vp.project_point3(cam.pos + fwd * 10.0);
        assert!(ahead.truncate().length() < 1e-4);
        let (level, ..) = cam.basis();
        let side = vp.project_point3(cam.pos + fwd * 10.0 + level * 2.0);
        assert!(side.x > 0.0 && side.y > 0.01, "{side}");
        // 빌보드·총이 쓰는 축은 화면의 가로·세로와 나란하다
        let a = vp.project_point3(cam.pos + fwd * 10.0 + right);
        let b = vp.project_point3(cam.pos + fwd * 10.0 + up);
        assert!(a.y.abs() < 1e-4 && b.x.abs() < 1e-4);
    }

    #[test]
    fn parkour_picks_its_own_hand_clips() {
        let spec = crate::spec::GameSpec::starter();
        let mut p = World::from_spec(&spec, 1).player;
        p.on_ground = false;
        let all = |n: &str| PARKOUR_CLIPS.contains(&n).then_some(0.5);
        let at = |p: &crate::sim::Player| {
            viewmodel_frame(&all, p, crate::spec::ReloadStyle::Mag, 100.0)
                .hands
                .0
        };
        p.parkour.hold = Some(Hold::Climb);
        assert_eq!(at(&p), Some("wall_climb"));
        p.parkour.hold = Some(Hold::Run { left: false });
        assert_eq!(at(&p), Some("wall_run_right"));
        p.parkour.hold = None;
        p.parkour.kicked_at = 99.9;
        assert_eq!(at(&p), Some("wall_kick"));
        // 클립이 없으면 코드 자세
        p.parkour.hold = Some(Hold::Climb);
        p.parkour.held_at = 99.0;
        assert!(parkour_motion(&p, 100.0).1.z < -0.15);
    }

    #[test]
    fn the_cube_faces_point_outward_and_wind_counter_clockwise() {
        let (v, idx) = cube_geometry();
        assert_eq!((v.len(), idx.len()), (24, 36));
        for tri in idx.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|i| Vec3::from(v[tri[i] as usize].pos));
            let n = Vec3::from(v[tri[0] as usize].normal);
            assert!((b - a).cross(c - a).dot(n) > 0.0, "반시계가 앞면");
            assert!(a.dot(n) > 0.49, "면이 법선 쪽 0.5 에 있다");
        }
    }

    #[test]
    fn the_ball_faces_point_outward() {
        let (v, idx) = ball_geometry();
        for tri in idx.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|i| Vec3::from(v[tri[i] as usize].pos));
            // 극의 납작한 삼각형은 넓이가 0
            assert!((b - a).cross(c - a).dot(a + b + c) > -1e-6);
        }
    }

    /// 전용 트랩 — 펴지고, 기다리고, 밟히면 그 자세로 남는다.
    #[test]
    fn a_trap_unfolds_waits_and_stays_sprung() {
        let all = |n: &str| match n {
            "deploy" => Some(0.5),
            "idle" => Some(2.0),
            "sprung" => Some(0.3),
            _ => None,
        };
        assert_eq!(trap_clip(&all, 0.2, None), ("deploy", 0.2));
        assert_eq!(trap_clip(&all, 3.0, None), ("idle", 1.0));
        assert_eq!(trap_clip(&all, 3.0, Some(9.0)), ("sprung", 0.3));
        let only_idle = |n: &str| (n == "idle").then_some(1.0);
        assert_eq!(trap_clip(&only_idle, 0.2, Some(0.1)).0, "idle");
    }

    #[test]
    fn the_third_person_body_leaves_the_ground_only_with_clips() {
        let mut p = World::from_spec(&GameSpec::starter(), 1).player;
        p.on_ground = false;
        (p.jumped_at, p.landed_at) = (10.0, 5.0);
        let all = |_: &str| Some(0.5);
        assert_eq!(air_clip(&all, &p, 10.2).map(|c| c.0), Some("jump"));
        assert_eq!(air_clip(&all, &p, 11.0).map(|c| c.0), Some("fall"));
        assert_eq!(air_clip(&|_| None, &p, 10.2), None);
        p.on_ground = true;
        p.vel = Vec3::ZERO;
        p.landed_at = 11.0;
        assert_eq!(air_clip(&all, &p, 11.1).map(|c| c.0), Some("land"));
    }

    #[test]
    fn a_frame_draws_every_block_and_enemy() {
        let spec = GameSpec::starter();
        let world = World::from_spec(&spec, 1);
        let cam = Camera3d::default();
        let meshes = Meshes {
            lit: MeshId::from_index(0),
            glow: MeshId::from_index(1),
            shadow: MeshId::from_index(3),
            ball: MeshId::from_index(4),
            ball_glow: MeshId::from_index(5),
        };
        let count = |baked: Option<MeshId>| {
            let mut out = Vec::new();
            build(
                &Frame {
                    world: &world,
                    spec: &spec,
                    camera: &cam,
                    roll: 0.0,
                    playing: true,
                    alpha: 0.5,
                    viewport: [0, 0, 800, 600],
                    baked,
                    chunks: &[],
                    probes: None,
                    live_lights: 4,
                    models: &ModelLibrary::default(),
                    fx: &crate::fx::Library::default(),
                    style: true,
                    sky: None,
                    high: true,
                },
                meshes,
                &mut out,
                &mut Vec::new(),
            );
            assert!(matches!(out[0], RenderCommand::Clear { .. }));
            out.iter()
                .filter(|c| matches!(c, RenderCommand::DrawMesh { .. }))
                .count()
        };
        // 굽기 전: 블록 + 적 셋 × (그림자·몸·머리·눈) + 총 둘
        assert_eq!(count(None), spec.blocks.len() + 3 * 4 + 2);
        // 구운 뒤: 지형은 메쉬 하나
        assert_eq!(count(Some(MeshId::from_index(2))), 1 + 3 * 4 + 2);
    }

    #[test]
    fn the_comic_look_sends_ink_and_cel_and_the_switch_turns_them_off() {
        let world_spec = GameSpec::starter();
        let world = World::from_spec(&world_spec, 1);
        let cam = Camera3d::default();
        let run = |spec: &GameSpec, style: bool| {
            let mut out = Vec::new();
            build(
                &Frame {
                    world: &world,
                    spec,
                    camera: &cam,
                    roll: 0.0,
                    playing: false,
                    alpha: 0.0,
                    viewport: [0, 0, 1920, 1080],
                    baked: None,
                    chunks: &[],
                    probes: None,
                    live_lights: 4,
                    models: &ModelLibrary::default(),
                    fx: &crate::fx::Library::default(),
                    style,
                    sky: None,
                    high: true,
                },
                Meshes {
                    lit: MeshId::from_index(0),
                    glow: MeshId::from_index(1),
                    shadow: MeshId::from_index(3),
                    ball: MeshId::from_index(4),
                    ball_glow: MeshId::from_index(5),
                },
                &mut out,
                &mut Vec::new(),
            );
            let ink = out.iter().find_map(|c| match c {
                RenderCommand::SetInk(i) => Some(*i),
                _ => None,
            });
            let cel = out.iter().find_map(|c| match c {
                RenderCommand::SetLighting(l) => Some(l.cel),
                _ => None,
            });
            (ink, cel.flatten())
        };
        let (ink, cel) = run(&world_spec, true);
        let ink = ink.expect("코믹이면 잉크");
        assert!(
            (ink.width - 3.0).abs() < 1e-5,
            "1080p 에서는 명세 굵기 그대로"
        );
        assert_eq!(ink.near, cam.near);
        assert!(ink.fade_end <= world_spec.environment.fog.end);
        assert_eq!(cel.map(|c| c.bands), Some(3));
        assert_eq!(
            run(&world_spec, false),
            (None, None),
            "보기 메뉴에서 끄면 없음"
        );
        let mut clean = world_spec.clone();
        clean.environment.style = crate::spec::StyleSpec::clean();
        assert_eq!(run(&clean, true), (None, None));
    }

    #[test]
    fn the_viewmodel_picks_clips_for_every_state() {
        use crate::spec::ReloadStyle;
        let clips = |n: &str| match n {
            "idle" => Some(2.0),
            "walk" | "sprint" => Some(0.6),
            "fire" => Some(0.2),
            "fire_ads" => Some(0.15),
            "equip" => Some(0.5),
            "holster" => Some(0.3),
            "reload_mag" | "reload_pistol" | "reload_bolt" => Some(2.0),
            "reload_pump_start" | "reload_pump_end" => Some(0.5),
            "reload_pump_insert" => Some(0.4),
            "bolt_cycle" => Some(0.6),
            "grapple_fire" => Some(0.25),
            "grapple_hold" => Some(0.6),
            "grapple_release" => Some(0.3),
            "dodge_left" | "dodge_right" | "dodge_back" => Some(0.22),
            "jump" | "air_jump" => Some(0.3),
            "sprint_in" | "sprint_out" => Some(0.15),
            "land" => Some(0.25),
            "hover" => Some(1.0),
            "fall" => Some(0.8),
            _ => None,
        };
        let spec = GameSpec::starter();
        let fresh = World::from_spec(&spec, 1).player;
        let mut p = fresh.clone();
        let at = |p: &crate::sim::Player, style| viewmodel_frame(&clips, p, style, 5.0).hands;
        assert_eq!(at(&p, ReloadStyle::Mag).0, Some("idle"));

        // 탄창 재장전 절반 → 클립 절반
        p.reload = 1.0;
        p.reload_total = 2.0;
        assert_eq!(at(&p, ReloadStyle::Mag), (Some("reload_mag"), 1.0));
        // 펌프 3발 — 시작 0.5 + 넣기 0.4×3 + 끝 0.5 를 재장전 시간에 맞춘다
        p.reload_shells = 3;
        p.reload = 0.1;
        assert_eq!(at(&p, ReloadStyle::Pump).0, Some("reload_pump_end"));
        p.reload = 1.0;
        let insert = at(&p, ReloadStyle::Pump);
        assert_eq!(insert.0, Some("reload_pump_insert"));
        assert!((insert.1 - 0.2).abs() < 1e-4, "{insert:?}");

        // 볼트식 — 쏜 뒤 볼트, 정조준이면 작은 반동
        let mut p = fresh.clone();
        p.fired_at = 4.7;
        assert_eq!(at(&p, ReloadStyle::Bolt).0, Some("bolt_cycle"));
        p.fired_at = 4.95;
        p.aim = 1.0;
        assert_eq!(at(&p, ReloadStyle::Mag).0, Some("fire_ads"));

        // 무기 바꾸기 — 넣기(바꾸기 전 총) → 꺼내기
        let mut p = fresh.clone();
        p.equip_at = 4.9;
        let f = viewmodel_frame(&clips, &p, ReloadStyle::Mag, 5.0);
        assert!(f.holstering && f.hands.0 == Some("holster"));
        p.equip_at = 4.6;
        assert_eq!(at(&p, ReloadStyle::Mag).0, Some("equip"));

        // 그래플 — 쏘기 → 버티기, 놓으면 거두기
        let mut p = fresh.clone();
        p.grapple = Some(Vec3::X);
        p.grapple_fired_at = 4.9;
        assert_eq!(at(&p, ReloadStyle::Mag).0, Some("grapple_fire"));
        p.grapple_fired_at = 4.0;
        assert_eq!(at(&p, ReloadStyle::Mag).0, Some("grapple_hold"));
        p.grapple = None;
        p.grapple_released_at = 4.9;
        assert_eq!(at(&p, ReloadStyle::Mag).0, Some("grapple_release"));

        // 회피 — 몸 기준 왼쪽(yaw 0 이면 +Y)
        let mut p = fresh.clone();
        p.yaw = 0.0;
        p.dodge = 0.1;
        p.dodge_dir = Vec3::Y;
        assert_eq!(at(&p, ReloadStyle::Mag).0, Some("dodge_left"));
        p.dodge_dir = -Vec3::X;
        assert_eq!(at(&p, ReloadStyle::Mag).0, Some("dodge_back"));

        // 착지 → 공중 점프 → 호버 → 낙하 → 달리기
        let mut p = fresh.clone();
        p.landed_at = 4.9;
        assert_eq!(at(&p, ReloadStyle::Mag).0, Some("land"));
        let mut p = fresh.clone();
        p.on_ground = false;
        p.air_jumped_at = 4.9;
        assert_eq!(at(&p, ReloadStyle::Mag).0, Some("air_jump"));
        p.air_jumped_at = f32::NEG_INFINITY;
        p.hovering = true;
        assert_eq!(at(&p, ReloadStyle::Mag).0, Some("hover"));
        p.hovering = false;
        p.vel.z = -5.0;
        assert_eq!(at(&p, ReloadStyle::Mag).0, Some("fall"));
        let mut p = fresh.clone();
        p.on_ground = true;
        p.sprinting = true;
        p.sprint_at = 4.9;
        assert_eq!(at(&p, ReloadStyle::Mag).0, Some("sprint_in"));
        p.sprint_at = 4.0;
        assert_eq!(at(&p, ReloadStyle::Mag).0, Some("sprint"));
        p.sprinting = false;
        p.sprint_ended_at = 4.9;
        assert_eq!(at(&p, ReloadStyle::Mag).0, Some("sprint_out"));

        // 세게 떨어지면 착지 동작이 길어진다
        let mut p = fresh.clone();
        p.landed_at = 4.7;
        p.land_speed = 5.0;
        assert_eq!(at(&p, ReloadStyle::Mag).0, Some("idle"));
        p.land_speed = 30.0;
        assert_eq!(at(&p, ReloadStyle::Mag).0, Some("land"));
    }

    #[test]
    fn the_sun_basis_steers_the_shader_sun() {
        for sun in [
            Vec3::Z,
            Vec3::new(1.0, 0.0, 0.3),
            Vec3::new(-0.2, -0.7, 0.6),
        ] {
            let (right, up) = sun_basis(sun);
            // mesh.wgsl sun_dir 와 같은 식
            let shader = (up * 0.65 + right.cross(up) * 0.55 - right * 0.45).normalize();
            assert!(shader.distance(sun.normalize()) < 1e-4, "{sun} → {shader}");
            assert!(right.dot(up).abs() < 1e-5);
        }
    }

    #[test]
    fn far_lights_are_left_out_and_baked_lights_are_marked() {
        let mut spec = GameSpec::starter();
        for i in 0..80 {
            spec.lights.push(crate::spec::LightSpec {
                pos: [i as f32 * 5.0, 0.0, 2.0],
                color: [1.0; 3],
                radius: 6.0,
                intensity: 1.0,
            });
        }
        let world = World::from_spec(&spec, 1);
        let cam = Camera3d::default();
        let mut out = Vec::new();
        build(
            &Frame {
                world: &world,
                spec: &spec,
                camera: &cam,
                roll: 0.0,
                playing: false,
                alpha: 0.0,
                viewport: [0, 0, 800, 600],
                chunks: &[],
                baked: Some(MeshId::from_index(9)),
                probes: None,
                live_lights: 4,
                models: &ModelLibrary::default(),
                fx: &crate::fx::Library::default(),
                style: true,
                sky: None,
                high: true,
            },
            Meshes {
                lit: MeshId::from_index(0),
                glow: MeshId::from_index(1),
                shadow: MeshId::from_index(3),
                ball: MeshId::from_index(4),
                ball_glow: MeshId::from_index(5),
            },
            &mut out,
            &mut Vec::new(),
        );
        let lights: Vec<&PointLight> = out
            .iter()
            .filter_map(|c| match c {
                RenderCommand::AddLight(l) => Some(l),
                _ => None,
            })
            .collect();
        assert_eq!(lights.len(), MAX_LIVE_LIGHTS);
        assert!(lights.iter().all(|l| l.baked));
        assert!(lights.iter().all(|l| l.pos.x < 300.0), "가까운 것만");
    }

    #[test]
    fn a_bright_tint_survives_the_renderers_srgb_decode() {
        // 밤 등불 아래 — 주변광의 20배. 렌더러가 틴트를 선형으로 되돌렸을 때 배율이 그대로여야 한다
        let lit = lit_color([0.78, 0.24, 0.22], Vec3::splat(20.0));
        let back = crate::bake::linear(lit);
        let expect = crate::bake::linear([0.78, 0.24, 0.22]) * 20.0;
        assert!(
            (back - expect).length() < 1e-3 * expect.length(),
            "{back} / {expect}"
        );
        assert!(lit[0] > 1.0, "1 을 넘는다");
    }

    #[test]
    fn a_beam_spans_its_two_ends() {
        let m = beam(Vec3::ZERO, Vec3::new(0.0, 4.0, 0.0), 0.1).unwrap();
        let a = m.transform_point3(Vec3::new(-0.5, 0.0, 0.0));
        let b = m.transform_point3(Vec3::new(0.5, 0.0, 0.0));
        assert!(a.distance(Vec3::ZERO) < 1e-4 && b.distance(Vec3::new(0.0, 4.0, 0.0)) < 1e-4);
        assert!(beam(Vec3::ONE, Vec3::ONE, 0.1).is_none());
    }
}
