//! 월드 → 렌더 명령. 상자 메쉬 두 개(빛 받는 것·스스로 빛나는 것)로 전부 그린다.
//!
//! | | |
//! |---|---|
//! | 지형·적 | 단위 큐브 하나를 크기·색으로 늘여 그린다 — 툰 두 단계 + 장면 조명 |
//! | 탄 궤적·목표·총구 섬광 | 빛 받지 않는 큐브 |
//! | 햇빛 | 렌더러는 햇빛을 `SetCamera` 의 `right`/`up` 으로 정한다 — 원근 카메라 축을 넘기면 고개를 돌릴 때마다 면 밝기가 바뀌므로 **고정 축**을 넘긴다(빌보드를 쓰지 않으니 문제없다) |
//! | 1인칭 총 | 표시 층(`Overlay`) — 벽에 파묻혀도 늘 앞에 보인다 |

use nexus_core::glam::Mat3;
use nexus_core::{Camera3d, Mat4, Quat, Vec3};
use nexus_render::{
    DrawLayer, Lighting, MeshAlpha, MeshDesc, MeshId, MeshPart, MeshVertex, PointLight,
    RenderCommand, TextureId,
};

use crate::sim::{State, World};
use crate::spec::{GameSpec, GoalKind};

/// 올려 둔 메쉬.
#[derive(Clone, Copy, Debug)]
pub struct Meshes {
    pub lit: MeshId,
    pub glow: MeshId,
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
                joints: [0; 4],
                weights: [0.0; 4],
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

fn tint(c: [f32; 3]) -> [f32; 4] {
    [c[0], c[1], c[2], 1.0]
}

fn draw(mesh: MeshId, transform: Mat4, color: [f32; 3]) -> RenderCommand {
    RenderCommand::DrawMesh {
        mesh,
        transform,
        tint: tint(color),
        joints: None,
        dye: [1.0; 4],
    }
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
}

/// 한 프레임의 명령을 `out` 에 쌓는다.
pub fn build(f: &Frame<'_>, meshes: Meshes, out: &mut Vec<RenderCommand>) {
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
    out.push(RenderCommand::SetCamera {
        view_proj: f.camera.view_proj(),
        // 고정 햇빛 축 — 해가 -X·-Y 쪽 하늘에서 비춘다 (모듈 문서)
        right: Vec3::X,
        up: Vec3::Z,
    });

    let w = f.world;
    let muzzle_on = f.playing && w.player.muzzle > 0.0;
    let lit_scene = env.ambient.iter().any(|c| *c < 0.999) || !f.spec.lights.is_empty();
    if lit_scene || muzzle_on {
        out.push(RenderCommand::SetLighting(Lighting {
            ambient: if lit_scene { env.ambient } else { [1.0; 3] },
            steps: 0,
            dither: false,
        }));
        for l in &f.spec.lights {
            out.push(RenderCommand::AddLight(PointLight {
                pos: Vec3::from(l.pos),
                color: l.color,
                radius: l.radius,
                intensity: l.intensity,
            }));
        }
        if muzzle_on {
            out.push(RenderCommand::AddLight(PointLight {
                pos: f.camera.pos + f.camera.forward() * 0.8,
                color: [1.0, 0.8, 0.45],
                radius: 7.0,
                intensity: 1.5,
            }));
        }
    }

    out.push(RenderCommand::SetLayer(DrawLayer::Object));
    for (b, color) in w.blocks.iter().zip(&w.block_colors) {
        out.push(draw(meshes.lit, boxed(b.center(), b.size()), *color));
    }

    // 적 — 몸통 + 머리. 쓰러지면 바닥에 눕는다.
    for e in &w.enemies {
        let pos = e.prev_pos.lerp(e.pos, f.alpha);
        let half = e.half();
        if e.alive() {
            let color = if e.flash > 0.0 { [1.0; 3] } else { e.color };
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
                e.color.map(|c| c * 0.35),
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

    // 탄 궤적
    for t in &w.tracers {
        let color = if t.mine {
            [1.0, 0.92, 0.55]
        } else {
            [1.0, 0.35, 0.25]
        };
        if let Some(m) = beam(t.from, t.to, 0.012) {
            out.push(draw(meshes.glow, m, color));
        }
    }

    // 1인칭 총 — 표시 층이라 늘 앞
    if f.playing && w.state != State::Lost {
        out.push(RenderCommand::SetLayer(DrawLayer::Overlay));
        let (right, up, fwd) = f.camera.basis();
        let rot = Quat::from_mat3(&Mat3::from_cols(fwd, -right, up));
        let kick = if w.player.muzzle > 0.0 { 0.04 } else { 0.0 };
        let base = f.camera.pos + right * 0.16 - up * 0.15 + fwd * (0.62 - kick);
        let color = w.weapon().map_or([0.2; 3], |w| w.color);
        out.push(draw(
            meshes.lit,
            Mat4::from_scale_rotation_translation(Vec3::new(0.34, 0.045, 0.06), rot, base),
            color,
        ));
        out.push(draw(
            meshes.lit,
            Mat4::from_scale_rotation_translation(
                Vec3::new(0.06, 0.04, 0.11),
                rot,
                base - fwd * 0.1 - up * 0.07,
            ),
            color.map(|c| c * 0.7),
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
        };
        let mut out = Vec::new();
        build(
            &Frame {
                world: &world,
                spec: &spec,
                camera: &cam,
                playing: true,
                alpha: 0.5,
                viewport: [0, 0, 800, 600],
            },
            meshes,
            &mut out,
        );
        let meshes_drawn = out
            .iter()
            .filter(|c| matches!(c, RenderCommand::DrawMesh { .. }))
            .count();
        // 블록 + 적 셋 × (몸·머리·눈) + 총 둘
        assert_eq!(meshes_drawn, spec.blocks.len() + 3 * 3 + 2);
        assert!(matches!(out[0], RenderCommand::Clear { .. }));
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
