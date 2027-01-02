//! 살아 있는 조각들.
//!
//! 난수는 부르는 쪽이 준 씨앗으로만 정해진다 — 같은 씨앗이면 늘 같은 모습이다(툴에서 되감아 보기 좋게).

use std::sync::Arc;

use nexus_core::{Mat4, Quat, Vec3};

use crate::spec::{Effect, Emitter, Look};

/// 품질에 따른 한도.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Budget {
    /// 한꺼번에 살아 있는 수.
    pub max: usize,
    /// 뿌리는 수에 곱한다 (0 ~ 1).
    pub density: f32,
}

/// 뿌리는 자리.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub pos: Vec3,
    /// 나가는 쪽 (벽이면 법선).
    pub dir: Vec3,
    /// `scaled` 방출기에 곱하는 반경.
    pub radius: f32,
    /// 그 자리의 빛 (선형 배율).
    pub light: Vec3,
    /// 튕길 바닥의 높이.
    pub floor: Option<f32>,
    pub seed: u32,
}

/// 조각 하나.
#[derive(Clone, Debug)]
pub struct Particle {
    effect: Arc<Effect>,
    emitter: usize,
    pos: Vec3,
    vel: Vec3,
    age: f32,
    life: f32,
    /// 지름에 곱하는 값 — 흩기와 반경.
    scale: f32,
    /// 도는 축.
    axis: Vec3,
    floor: Option<f32>,
    pub light: Vec3,
}

/// 씨앗을 섞어 가며 내는 난수 (splitmix 계열 32비트).
struct Dice(u32);

impl Dice {
    fn roll(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9);
        let mut h = self.0;
        h = (h ^ (h >> 16)).wrapping_mul(0x21F0_AAAD);
        h = (h ^ (h >> 15)).wrapping_mul(0x735A_2D97);
        (h ^ (h >> 15)) as f32 / u32::MAX as f32
    }

    fn between(&mut self, (a, b): (f32, f32)) -> f32 {
        a + (b - a) * self.roll()
    }

    /// 공 겉면의 고른 방향.
    fn direction(&mut self) -> Vec3 {
        let z = self.roll() * 2.0 - 1.0;
        let (sin, cos) = (self.roll() * std::f32::consts::TAU).sin_cos();
        let r = (1.0 - z * z).max(0.0).sqrt();
        Vec3::new(r * cos, r * sin, z)
    }
}

/// 고르게 나눈 길에서 `k`(0 ~ 1) 자리의 값.
fn along<T: Copy>(keys: &[T], k: f32, mix: impl Fn(T, T, f32) -> T) -> T {
    let last = keys.len() - 1;
    let at = k.clamp(0.0, 1.0) * last as f32;
    let i = (at as usize).min(last);
    mix(keys[i], keys[(i + 1).min(last)], at - i as f32)
}

impl Particle {
    fn born(effect: &Arc<Effect>, emitter: usize, spot: &Spot, dice: &mut Dice) -> Self {
        let e = &effect.emitters[emitter];
        let grow = if e.scaled { spot.radius } else { 1.0 };
        let dir = spot.dir.normalize_or(Vec3::Z);
        // 반구 — 뒤로 향한 것은 면 앞으로 되돌린다
        let any = dice.direction();
        let any = any - dir * (2.0 * any.dot(dir).min(0.0));
        let toward = dir.lerp(any, e.spread).normalize_or(dir);
        let offset = dice.direction() * (e.around * grow * dice.roll().cbrt());
        Self {
            effect: Arc::clone(effect),
            emitter,
            pos: spot.pos + offset,
            vel: toward * (dice.between(e.speed) * grow),
            age: 0.0,
            life: dice.between(e.life),
            scale: grow * (1.0 - e.vary * dice.roll()),
            axis: dice.direction(),
            floor: spot.floor.filter(|_| e.bounce > 0.0),
            light: spot.light,
        }
    }

    fn emitter(&self) -> &Emitter {
        &self.effect.emitters[self.emitter]
    }

    #[must_use]
    pub fn look(&self) -> Look {
        self.emitter().look
    }

    fn step(&mut self, dt: f32) -> bool {
        self.age += dt;
        if self.age >= self.life {
            return false;
        }
        let e = &self.effect.emitters[self.emitter];
        self.vel.z -= e.gravity * dt;
        self.vel *= (-e.drag * dt).exp();
        self.pos += self.vel * dt;
        if let Some(floor) = self.floor
            && self.pos.z < floor
            && self.vel.z < 0.0
        {
            self.pos.z = floor;
            self.vel *= e.bounce;
            self.vel.z = -self.vel.z;
        }
        true
    }

    /// 지금의 색 (sRGB) — 빛은 곱하지 않았다.
    #[must_use]
    pub fn color(&self) -> [f32; 3] {
        along(&self.emitter().color, self.age / self.life, |a, b, t| {
            std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
        })
    }

    /// 지름 1m 모양을 놓을 변환 — 보이지 않으면 `None`. `back` 은 마지막 계산에서 되돌릴 시간(초, 보간).
    #[must_use]
    pub fn transform(&self, eye: Vec3, back: f32) -> Option<Mat4> {
        let e = self.emitter();
        let pos = self.pos - self.vel * back.min(self.age);
        let far = pos.distance(eye);
        let size = along(&e.size, self.age / self.life, |a, b, t| a + (b - a) * t) * self.scale;
        let size = size.min(far * e.cover);
        if size < 1e-3 || far < e.near {
            return None;
        }
        // 멀어서 점도 안 되는 것은 내지 않는다 (1080p 에서 반 픽셀 남짓)
        let long = size.max(self.vel.length() * e.stretch);
        if long < far * 6e-4 || size < far * e.look.smallest() {
            return None;
        }
        let rot = if e.stretch > 0.0 {
            Quat::from_rotation_arc(Vec3::X, self.vel.normalize_or(Vec3::X))
        } else if e.spin != 0.0 {
            Quat::from_axis_angle(self.axis, e.spin * self.age)
        } else {
            Quat::IDENTITY
        };
        Some(Mat4::from_scale_rotation_translation(
            Vec3::new(long, size, size),
            rot,
            pos,
        ))
    }
}

/// 살아 있는 조각 모두.
#[derive(Debug)]
pub struct Pool {
    budget: Budget,
    list: Vec<Particle>,
}

impl Pool {
    #[must_use]
    pub fn new(budget: Budget) -> Self {
        Self {
            budget,
            list: Vec::with_capacity(budget.max),
        }
    }

    pub fn set_budget(&mut self, budget: Budget) {
        self.budget = budget;
        self.trim();
    }

    /// 오래된 것부터 차례로.
    #[must_use]
    pub fn particles(&self) -> &[Particle] {
        &self.list
    }

    pub fn clear(&mut self) {
        self.list.clear();
    }

    pub fn step(&mut self, dt: f32) {
        self.list.retain_mut(|p| p.step(dt));
    }

    /// 한자리에서 한 번 뿌린다.
    pub fn burst(&mut self, effect: &Arc<Effect>, spot: &Spot) {
        let mut dice = Dice(spot.seed);
        for (i, e) in effect.emitters.iter().enumerate() {
            if e.every > 0.0 || e.count == 0 {
                continue;
            }
            let count = (e.count as f32 * self.budget.density).ceil().max(1.0) as u32;
            for _ in 0..count {
                self.list.push(Particle::born(effect, i, spot, &mut dice));
            }
        }
        self.trim();
    }

    /// 길을 따라 뿌린다 — `spot.pos` 는 지금 자리, `from` 은 직전 자리.
    /// `flown` 은 지금까지 난 거리. 길에 고정된 자리마다 하나라, tick 을 어떻게 나눠도 같은 간격이다.
    pub fn trail(&mut self, effect: &Arc<Effect>, spot: &Spot, from: Vec3, flown: f32) {
        let len = spot.pos.distance(from);
        if len < 1e-4 {
            return;
        }
        for (i, e) in effect.emitters.iter().enumerate() {
            if e.every <= 0.0 {
                continue;
            }
            let gap = e.every / self.budget.density.max(0.1);
            let first = ((flown - len).max(0.0) / gap).floor() as u32 + 1;
            let last = (flown / gap).floor() as u32;
            // 순간이동처럼 긴 구간도 상한까지만
            for n in first..=last.min(first.saturating_add(crate::spec::MAX_COUNT)) {
                let behind = (flown - n as f32 * gap).clamp(0.0, len);
                let mut dice = Dice(spot.seed ^ n.wrapping_mul(0x45D9_F3B5) ^ i as u32);
                let at = Spot {
                    pos: spot.pos.lerp(from, behind / len),
                    ..*spot
                };
                self.list.push(Particle::born(effect, i, &at, &mut dice));
            }
        }
        self.trim();
    }

    /// 상한을 넘으면 오래된 것부터 버린다.
    fn trim(&mut self) {
        let over = self.list.len().saturating_sub(self.budget.max);
        self.list.drain(..over);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: Budget = Budget {
        max: 100,
        density: 1.0,
    };

    fn effect(text: &str) -> Arc<Effect> {
        Arc::new(Effect::parse(text).unwrap())
    }

    fn spot() -> Spot {
        Spot {
            pos: Vec3::ZERO,
            dir: Vec3::Z,
            radius: 1.0,
            light: Vec3::ONE,
            floor: None,
            seed: 7,
        }
    }

    #[test]
    fn the_budget_is_never_exceeded_and_the_newest_survive() {
        let fx = effect("(emitters: [(count: 30, life: (1, 1))])");
        let mut pool = Pool::new(FULL);
        for _ in 0..10 {
            pool.step(0.01);
            pool.burst(&fx, &spot());
            assert!(pool.particles().len() <= FULL.max);
        }
        assert!(pool.particles().iter().rev().take(30).all(|p| p.age == 0.0));
        pool.set_budget(Budget {
            max: 12,
            density: 0.5,
        });
        assert_eq!(pool.particles().len(), 12);
        pool.clear();
        pool.burst(&fx, &spot());
        assert_eq!(pool.particles().len(), 12, "15개를 뿌려도 상한까지");
    }

    #[test]
    fn low_density_thins_out_but_keeps_single_pieces() {
        let fx = effect("(emitters: [(count: 8), (count: 1)])");
        let mut pool = Pool::new(Budget {
            max: 100,
            density: 0.5,
        });
        pool.burst(&fx, &spot());
        assert_eq!(pool.particles().len(), 5);
    }

    #[test]
    fn the_same_seed_gives_the_same_shape() {
        let fx = effect("(emitters: [(count: 6, speed: (1, 5), around: 0.5)])");
        let run = |seed| {
            let mut pool = Pool::new(FULL);
            pool.burst(&fx, &Spot { seed, ..spot() });
            pool.step(0.1);
            pool.particles().iter().map(|p| p.pos).collect::<Vec<_>>()
        };
        assert_eq!(run(3), run(3));
        assert_ne!(run(3), run(4));
    }

    #[test]
    fn nothing_flies_into_the_wall() {
        let fx = effect("(emitters: [(count: 60, speed: (1, 5))])");
        let mut pool = Pool::new(FULL);
        let dir = Vec3::new(1.0, -2.0, 0.5).normalize();
        pool.burst(&fx, &Spot { dir, ..spot() });
        assert!(pool.particles().iter().all(|p| p.vel.dot(dir) >= -1e-4));
    }

    #[test]
    fn debris_stays_above_the_floor_and_dies_in_time() {
        let fx = effect(
            "(emitters: [(count: 20, life: (0.5, 2), speed: (3, 6), gravity: 18, bounce: 0.4)])",
        );
        let mut pool = Pool::new(FULL);
        pool.burst(
            &fx,
            &Spot {
                floor: Some(-1.0),
                ..spot()
            },
        );
        for _ in 0..125 {
            pool.step(1.0 / 60.0);
            assert!(pool.particles().iter().all(|p| p.pos.z >= -1.0));
        }
        assert!(pool.particles().is_empty());
    }

    #[test]
    fn a_trail_has_the_same_spacing_however_the_path_is_cut() {
        let fx = effect("(emitters: [(every: 0.5)])");
        let places = |steps: u32| {
            let mut pool = Pool::new(FULL);
            let at = |n: u32| Vec3::X * (10.0 * n as f32 / steps as f32);
            for n in 1..=steps {
                let now = Spot {
                    pos: at(n),
                    ..spot()
                };
                pool.trail(&fx, &now, at(n - 1), now.pos.x);
            }
            pool.particles().iter().map(|p| p.pos.x).collect::<Vec<_>>()
        };
        let (a, b) = (places(3), places(47));
        assert!((19..=20).contains(&a.len()), "{}", a.len());
        for (x, y) in a.iter().zip(&b) {
            assert!((x - y).abs() < 1e-3, "{x} {y}");
        }
    }

    #[test]
    fn pieces_near_the_eye_are_hidden_or_shrunk() {
        let fx = effect("(emitters: [(size: [1], near: 2, cover: 0.1)])");
        let mut pool = Pool::new(FULL);
        pool.burst(&fx, &spot());
        let p = &pool.particles()[0];
        assert!(p.transform(Vec3::X, 0.0).is_none());
        let m = p.transform(Vec3::X * 5.0, 0.0).unwrap();
        assert!((m.x_axis.length() - 0.5).abs() < 1e-4);
        let m = p.transform(Vec3::X * 50.0, 0.0).unwrap();
        assert!((m.x_axis.length() - 1.0).abs() < 1e-4);
    }

    #[test]
    fn broken_files_are_refused() {
        for bad in [
            "(emitters: [])",
            "(emitters: [(count: 9999)])",
            "(emitters: [(size: [])])",
            "(emitters: [(life: (0, 1))])",
            "(emitters: [(every: 0.001)])",
            "(emitters: [(gravity: inf)])",
            "(emitters: [(cuont: 3)])",
        ] {
            assert!(Effect::parse(bad).is_err(), "{bad}");
        }
    }
}
