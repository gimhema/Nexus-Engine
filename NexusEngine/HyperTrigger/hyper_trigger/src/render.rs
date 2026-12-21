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
    Cel, DrawLayer, Fog, Ink, Lighting, MeshAlpha, MeshDesc, MeshId, MeshPart, MeshVertex,
    PointLight, RenderCommand, TextureId,
};

use crate::bake::ProbeGrid;
use crate::models::ModelLibrary;
use crate::sim::{State, World};
use crate::spec::{FogSpec, GameSpec, GoalKind, StyleSpec};

/// 올려 둔 메쉬.
#[derive(Clone, Copy, Debug)]
pub struct Meshes {
    pub lit: MeshId,
    pub glow: MeshId,
    /// 블롭 그림자 판.
    pub shadow: MeshId,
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
pub fn baked_part(count: u32) -> MeshPart {
    MeshPart {
        first: 0,
        count,
        texture: TextureId::WHITE,
        color: [1.0; 4],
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

/// 그릴 때 필요한 것들.
#[derive(Debug)]
pub struct Frame<'a> {
    pub world: &'a World,
    pub spec: &'a GameSpec,
    pub camera: &'a Camera3d,
    /// 1인칭 플레이 중인가 (총을 그리고, 플레이어 자리 표시는 그리지 않는다).
    pub playing: bool,
    pub alpha: f32,
    pub viewport: [u32; 4],
    /// 구운 정적 지형 — 아직 없으면(굽는 중) 큐브로 그린다.
    pub baked: Option<MeshId>,
    /// 구운 라이트 프로브 — 있으면 캐릭터가 그림자·광원을 이것으로 받고, 명세 광원은 보내지 않는다.
    pub probes: Option<&'a ProbeGrid>,
    /// 실시간 점광원 상한 (품질 단계).
    pub live_lights: usize,
    /// 올라간 3D 모델 (적의 겉모습).
    pub models: &'a ModelLibrary,
    /// 명세의 화풍을 따른다 — 끄면(비교용) 코믹이어도 부드러운 명암.
    pub style: bool,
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

/// 화풍 → 잉크 외곽선. 굵기는 1080p 기준이라 뷰포트 높이에 맞춰 늘이고 줄인다.
fn ink_of(style: &StyleSpec, fog: &FogSpec, camera: &Camera3d, view_height: u32) -> Ink {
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
        view_proj: f.camera.view_proj(),
        right,
        up,
    });

    let w = f.world;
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
            &env.style, &env.fog, f.camera, height,
        )));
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

    // 블롭 그림자 — 지형 뒤, 적 앞에 낸다(반투명이라 아래 지형이 먼저 그려져 있어야 한다)
    for e in w.enemies.iter().filter(|e| e.alive()) {
        let pos = e.prev_pos.lerp(e.pos, f.alpha);
        let Some(ground) = w.ground_below(pos + Vec3::Z * 0.1, 6.0) else {
            continue;
        };
        let lift = (pos.z - ground).max(0.0);
        // 높이 뜰수록 작고 옅게 (점프·낙하)
        let size = e.half() * 5.5 * (1.0 - lift / 8.0).max(0.4);
        out.push(RenderCommand::DrawMesh {
            mesh: meshes.shadow,
            transform: boxed(
                Vec3::new(pos.x, pos.y, ground + 0.015),
                Vec3::new(size, size, 1.0),
            ),
            tint: [1.0, 1.0, 1.0, (1.0 - lift / 6.0).clamp(0.2, 1.0)],
            joints: None,
            dye: [1.0; 4],
        });
    }

    // 적 — 모델이 있으면 스킨 메쉬(상태별 클립), 없으면 상자(몸통 + 머리, 쓰러지면 눕는다).
    // 밝기는 그 자리의 프로브를 따른다.
    for (index, e) in w.enemies.iter().enumerate() {
        let pos = e.prev_pos.lerp(e.pos, f.alpha);
        let half = e.half();
        let factor = probe_factor(f.probes, pos + Vec3::Z * (e.height * 0.6), character);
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
                    },
                );
                let at = joints.len() as u32;
                joints.extend(model.pose(clip, time));
                Some(at)
            } else {
                None
            };
            out.push(RenderCommand::DrawMesh {
                mesh: model.mesh,
                transform: model.transform(pos, e.yaw, e.height),
                tint: [r, g, b, 1.0],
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
    if f.spec.goal.kind == GoalKind::Reach {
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
    let holding = f.playing && w.state != State::Lost;
    let kick = if w.player.muzzle > 0.0 { 0.04 } else { 0.0 };
    let gun_model = w
        .weapon()
        .filter(|_| holding)
        .and_then(|wp| f.models.get(&wp.model));
    let gun_view = gun_model.map(|model| {
        let (right, up, fwd) = f.camera.basis();
        let rot = Quat::from_mat3(&Mat3::from_cols(fwd, -right, up));
        // 손잡이 자리 — 화면 오른쪽 아래. 긴 총은 개머리가 눈 뒤로 빠져 화면 밖이 된다
        let grip = f.camera.pos + right * 0.17 - up * 0.2 + fwd * (0.36 - kick);
        let transform = Mat4::from_rotation_translation(rot, grip);
        (model, transform, transform.transform_point3(model.tip()))
    });

    // 탄 궤적
    for t in &w.tracers {
        let color = if t.mine {
            [1.0, 0.92, 0.55]
        } else {
            [1.0, 0.35, 0.25]
        };
        let from = match gun_view {
            Some((_, _, tip)) if t.mine => tip,
            _ => t.from,
        };
        if let Some(m) = beam(from, t.to, 0.012) {
            out.push(draw(meshes.glow, m, color));
        }
    }

    // 1인칭 총 — 표시 층이라 늘 앞
    if holding {
        out.push(RenderCommand::SetLayer(DrawLayer::Overlay));
        let (right, up, fwd) = f.camera.basis();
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
        if let Some((model, transform, tip)) = gun_view {
            // 모델 총 — 그림 색 그대로, 눈 자리 밝기만 곱한다
            out.push(draw_tinted(
                model.mesh,
                transform,
                tint(lit_color([1.0; 3], eye)),
            ));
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
    fn a_frame_draws_every_block_and_enemy() {
        let spec = GameSpec::starter();
        let world = World::from_spec(&spec, 1);
        let cam = Camera3d::default();
        let meshes = Meshes {
            lit: MeshId::from_index(0),
            glow: MeshId::from_index(1),
            shadow: MeshId::from_index(3),
        };
        let count = |baked: Option<MeshId>| {
            let mut out = Vec::new();
            build(
                &Frame {
                    world: &world,
                    spec: &spec,
                    camera: &cam,
                    playing: true,
                    alpha: 0.5,
                    viewport: [0, 0, 800, 600],
                    baked,
                    probes: None,
                    live_lights: 4,
                    models: &ModelLibrary::default(),
                    style: true,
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
                    playing: false,
                    alpha: 0.0,
                    viewport: [0, 0, 1920, 1080],
                    baked: None,
                    probes: None,
                    live_lights: 4,
                    models: &ModelLibrary::default(),
                    style,
                },
                Meshes {
                    lit: MeshId::from_index(0),
                    glow: MeshId::from_index(1),
                    shadow: MeshId::from_index(3),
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
                playing: false,
                alpha: 0.0,
                viewport: [0, 0, 800, 600],
                baked: Some(MeshId::from_index(9)),
                probes: None,
                live_lights: 4,
                models: &ModelLibrary::default(),
                style: true,
            },
            Meshes {
                lit: MeshId::from_index(0),
                glow: MeshId::from_index(1),
                shadow: MeshId::from_index(3),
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
