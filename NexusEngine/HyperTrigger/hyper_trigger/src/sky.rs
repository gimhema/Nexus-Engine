//! 하늘 그림 — 위아래 그라데이션 돔, 해(원판 + 둘레 빛), 코믹풍 납작 구름, 밤이면 별.
//!
//! 메쉬 하나로 굽는다(정점 색, 조명 없음, 양면). 명세의 하늘·안개·해·주변광이 바뀔 때만 다시 만든다(`key`).
//! 그릴 때는 카메라 자리로 옮겨 **배경 층**에 그린다 — 늘 모든 것 뒤이고, 배경 층은 안개를 받지 않는다(mesh.wgsl).
//! 잉크 외곽선도 배경 층은 "아주 먼 곳" 으로 보므로 하늘에는 선이 생기지 않는다.

use nexus_core::Vec3;
use nexus_render::{MeshAlpha, MeshPart, MeshVertex, TextureId};

use crate::bake::linear;
use crate::spec::GameSpec;

/// 돔 반지름 (m) — 카메라 먼 평면(800)보다 안쪽.
pub const RADIUS: f32 = 600.0;

/// 다시 만들지 가르는 열쇠 — 하늘에 영향을 주는 명세 값만.
#[must_use]
pub fn key(spec: &GameSpec) -> String {
    let e = &spec.environment;
    format!(
        "{:?}{:?}{:?}{:?}{:?}{}{}",
        e.sky_color,
        e.ambient,
        e.fog.color,
        e.sun.color,
        e.sun.intensity,
        e.sun.elevation_deg,
        e.sun.azimuth_deg
    ) + &format!("{}{}", e.fog.end, spec.title)
}

/// 하늘 메쉬 — `(정점, 인덱스)`. 조각은 [`part`] 하나.
#[must_use]
pub fn geometry(spec: &GameSpec) -> (Vec<MeshVertex>, Vec<u32>) {
    let e = &spec.environment;
    let zenith = linear(e.sky_color);
    // 지평선은 안개 색(있으면) 또는 하늘을 밝게 — 멀리 안개와 이어진다
    let horizon = if e.fog.enabled() {
        linear(e.fog.color)
    } else {
        zenith.lerp(Vec3::ONE, 0.35)
    };
    let sun_dir = Vec3::from(e.sun.direction()).normalize_or(Vec3::Z);
    let sun = linear(e.sun.color) * e.sun.intensity.clamp(0.0, 3.0);
    let night = lum(linear(e.ambient)) < 0.25 && e.sun.intensity < 0.2;

    let mut b = Builder::default();
    dome(&mut b, zenith, horizon, sun_dir, sun);
    if e.sun.intensity > 0.05 && sun_dir.z > -0.1 {
        let core = (sun * 1.2)
            .min(Vec3::splat(1.6))
            .max(Vec3::splat(0.9) * sun.max_element().min(1.0));
        disc(
            &mut b,
            sun_dir,
            0.975,
            0.075,
            zenith.lerp(core, 0.45),
            0.0,
            24,
        );
        disc(&mut b, sun_dir, 0.97, 0.045, core, 0.0, 24);
    }
    let mut rng = seed(&spec.title);
    if night {
        for _ in 0..140 {
            let dir = random_dir(&mut rng, 0.08, 1.0);
            let s = 0.6 + next(&mut rng) * 0.4;
            disc(
                &mut b,
                dir,
                0.985,
                0.0016 + next(&mut rng) * 0.0016,
                Vec3::splat(s),
                0.0,
                4,
            );
        }
    }
    // 구름 — 밤에는 어둡게
    let light = (lum(linear(e.ambient)) * 1.1 + 0.15).clamp(0.2, 1.0);
    let top = Vec3::ONE.lerp(zenith, 0.08) * light;
    let bottom = top * Vec3::new(0.78, 0.8, 0.9);
    for i in 0..9 {
        let az = (i as f32 + next(&mut rng) * 0.7) / 9.0 * std::f32::consts::TAU;
        let el = (5.0 + next(&mut rng) * 16.0).to_radians();
        let dir = Vec3::new(el.cos() * az.cos(), el.cos() * az.sin(), el.sin());
        cloud(&mut b, &mut rng, dir, 0.9 - i as f32 * 0.004, top, bottom);
    }
    (b.vertices, b.indices)
}

/// 하늘 재질 — 정점 색 그대로, 양면, 외곽선 없음.
#[must_use]
pub fn part(count: u32) -> MeshPart {
    MeshPart {
        first: 0,
        count,
        texture: TextureId::WHITE,
        color: [1.0; 4],
        shade: [1.0; 3],
        alpha: MeshAlpha::Opaque,
        unlit: true,
        double_sided: true,
        outline: None,
        dyed: false,
    }
}

#[derive(Default)]
struct Builder {
    vertices: Vec<MeshVertex>,
    indices: Vec<u32>,
}

impl Builder {
    fn vertex(&mut self, pos: Vec3, color: Vec3) -> u32 {
        let i = self.vertices.len() as u32;
        let c = color.max(Vec3::ZERO);
        self.vertices.push(MeshVertex {
            pos: pos.to_array(),
            normal: (-pos.normalize_or(Vec3::Z)).to_array(),
            color: [c.x, c.y, c.z, 1.0],
            ..MeshVertex::default()
        });
        i
    }
}

fn dome(b: &mut Builder, zenith: Vec3, horizon: Vec3, sun_dir: Vec3, sun: Vec3) {
    const SEGS: u32 = 48;
    // 고도 -30° ~ 90°, 지평선 근처를 촘촘하게
    let rings: [f32; 12] = [
        -30.0, -8.0, 0.0, 3.0, 7.0, 12.0, 20.0, 30.0, 45.0, 60.0, 75.0, 90.0,
    ];
    let start = b.vertices.len() as u32;
    for el in rings {
        let el = el.to_radians();
        for s in 0..=SEGS {
            let az = s as f32 / SEGS as f32 * std::f32::consts::TAU;
            let dir = Vec3::new(el.cos() * az.cos(), el.cos() * az.sin(), el.sin());
            let up = el.sin();
            let mut color = if up >= 0.0 {
                let t = (up / 0.6).clamp(0.0, 1.0);
                horizon.lerp(zenith, t * t * (3.0 - 2.0 * t))
            } else {
                horizon * 0.85
            };
            // 해 둘레가 밝게
            let toward = dir.dot(sun_dir).max(0.0);
            color += sun * (toward.powi(16) * 0.35 + toward.powi(4) * 0.08);
            b.vertex(dir * RADIUS, color);
        }
    }
    let row = SEGS + 1;
    for r in 0..rings.len() as u32 - 1 {
        for s in 0..SEGS {
            let a = start + r * row + s;
            let c = a + row;
            b.indices.extend([a, a + 1, c + 1, a, c + 1, c]);
        }
    }
}

/// 중심을 향한 원판 — 방향 `dir`, 거리 `dist`·반지름 `radius` 는 돔 반지름 비율. `fade` 만큼 아래쪽이 어두워진다.
fn disc(b: &mut Builder, dir: Vec3, dist: f32, radius: f32, color: Vec3, fade: f32, segs: u32) {
    let dir = dir.normalize_or(Vec3::Z);
    let right = Vec3::Z.cross(dir).normalize_or(Vec3::X);
    let up = dir.cross(right);
    let center = dir * (RADIUS * dist);
    let r = RADIUS * radius;
    let c = b.vertex(center, color);
    let first = b.vertices.len() as u32;
    for s in 0..segs {
        let a = s as f32 / segs as f32 * std::f32::consts::TAU;
        let (y, x) = a.sin_cos();
        let shade = 1.0 - fade * (0.5 - y * 0.5);
        b.vertex(center + (right * x + up * y) * r, color * shade);
    }
    for s in 0..segs {
        b.indices.extend([c, first + s, first + (s + 1) % segs]);
    }
}

/// 납작한 코믹 구름 — 아래가 고르고 위가 둥근 원판 묶음, 아래쪽은 그늘색.
fn cloud(b: &mut Builder, rng: &mut u64, dir: Vec3, dist: f32, top: Vec3, bottom: Vec3) {
    let right = Vec3::Z.cross(dir).normalize_or(Vec3::X);
    let up = dir.cross(right);
    let width = 0.07 + next(rng) * 0.07;
    let puffs = 4 + (next(rng) * 3.0) as usize;
    for k in 0..puffs {
        let t = k as f32 / (puffs - 1) as f32 - 0.5;
        // 가운데가 크고 양 끝이 작다
        let size = width * (0.32 + 0.22 * (1.0 - (t * 2.0).abs()) + next(rng) * 0.08);
        let offset = right * (t * width * 1.6) + up * (size * 0.55);
        let d = (dir + offset).normalize();
        // 원판끼리 겹치는 곳이 깜빡이지 않게 거리를 조금씩 다르게
        let near = dist - k as f32 * 0.002;
        let first = b.vertices.len();
        disc(b, d, near, size, top, 0.0, 18);
        // 아래쪽 정점일수록 그늘색
        for v in &mut b.vertices[first..] {
            let p = Vec3::from(v.pos);
            let h = (p.normalize().dot(up) - dir.dot(up)) * 30.0;
            let w = (h / (width * 30.0) + 0.5).clamp(0.0, 1.0);
            let c = bottom.lerp(top, w);
            v.color = [c.x, c.y, c.z, 1.0];
        }
    }
}

fn lum(c: Vec3) -> f32 {
    c.dot(Vec3::new(0.2126, 0.7152, 0.0722))
}

fn seed(text: &str) -> u64 {
    text.bytes().fold(0x9E37_79B9_7F4A_7C15, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3)
    })
}

fn next(state: &mut u64) -> f32 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
}

fn random_dir(rng: &mut u64, min_up: f32, max_up: f32) -> Vec3 {
    let z = min_up + next(rng) * (max_up - min_up);
    let a = next(rng) * std::f32::consts::TAU;
    let r = (1.0 - z * z).max(0.0).sqrt();
    Vec3::new(r * a.cos(), r * a.sin(), z)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sky_is_brighter_at_the_horizon_and_has_a_sun_and_clouds() {
        let spec = GameSpec::starter();
        let (v, idx) = geometry(&spec);
        assert!(idx.len() % 3 == 0 && idx.iter().all(|&i| (i as usize) < v.len()));
        assert!(v.iter().all(|p| Vec3::from(p.pos).length() <= RADIUS + 1.0));
        // 천정(맨 위)과 지평선 정점의 색 — 지평선이 더 밝다(안개 색)
        let top = v
            .iter()
            .max_by(|a, b| a.pos[2].total_cmp(&b.pos[2]))
            .unwrap();
        let horizon = v
            .iter()
            .find(|p| p.pos[2].abs() < 1.0 && Vec3::from(p.pos).length() > RADIUS - 1.0)
            .unwrap();
        assert!(horizon.color[0] > top.color[0]);
        // 같은 명세는 같은 하늘
        assert_eq!(geometry(&spec).0.len(), v.len());
        assert_eq!(key(&spec), key(&spec.clone()));
    }

    #[test]
    fn night_has_stars_and_no_sun() {
        let mut spec = GameSpec::starter();
        let day = geometry(&spec).0.len();
        spec.environment.sun.intensity = 0.0;
        spec.environment.ambient = [0.1, 0.1, 0.15];
        let night = geometry(&spec).0.len();
        assert!(night > day, "별이 더해진다 ({day} → {night})");
        assert_ne!(key(&spec), key(&GameSpec::starter()));
    }
}
