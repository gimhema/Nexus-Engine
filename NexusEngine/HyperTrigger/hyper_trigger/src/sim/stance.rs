//! 앉기와 슬라이딩.
//!
//! | 동작 | 언제 | 하는 일 |
//! |---|---|---|
//! | 앉기 | C 를 누르고 있는 동안 | 몸이 낮아져([`LOW_HEIGHT`]) 낮은 엄폐물에 숨고 낮은 틈을 지난다. 걸음은 절반 |
//! | 슬라이딩 | 달리다가 C | 달리던 쪽으로 `slide_distance` 만큼 미끄러진다. 내리막에서는 덜 느려진다. 점프하면 그 속도로 뛴다 |
//!
//! 머리 위가 막혀 있으면 C 를 떼도 앉아 있는다.

use nexus_core::Vec3;

use super::{Controls, PLAYER_HEIGHT, Player, World};

/// 앉은 키와 앉으면 내려가는 눈높이 (m).
pub const LOW_HEIGHT: f32 = 1.15;
pub const LOW_DROP: f32 = 0.62;
/// 앉은 걸음 (걷는 속도의 배수).
const LOW_SPEED: f32 = 0.5;
/// 슬라이딩이 시작하는 빠르기 (달리는 속도의 배수).
const SLIDE_BOOST: f32 = 1.25;
/// 다시 미끄러지기까지 (초).
const SLIDE_WAIT: f32 = 0.6;
/// 내리막에서 느려지는 정도 (평지의 배수).
const DOWNHILL: f32 = 0.25;

/// 자세.
#[derive(Clone, Copy, Debug)]
pub struct Stance {
    /// 몸이 낮은가.
    pub low: bool,
    /// 눈이 내려간 정도 (0..1)와 앞 tick 의 값.
    pub crouch: f32,
    pub prev_crouch: f32,
    /// 미끄러지는 빠르기 (m/s, 0 = 안 함)와 방향, 시작한 시각.
    pub slide: f32,
    pub dir: Vec3,
    pub slid_at: f32,
    /// 앞 tick 에 키를 누르고 있었다.
    held: bool,
    /// 앞 tick 에 있던 자리.
    was: Vec3,
}

impl Default for Stance {
    fn default() -> Self {
        Self {
            low: false,
            crouch: 0.0,
            prev_crouch: 0.0,
            slide: 0.0,
            dir: Vec3::X,
            slid_at: f32::NEG_INFINITY,
            held: false,
            was: Vec3::ZERO,
        }
    }
}

impl Stance {
    /// 앉아서 내려간 눈높이 (m) — 두 tick 사이.
    #[must_use]
    pub fn drop(&self, alpha: f32) -> f32 {
        LOW_DROP * (self.prev_crouch + (self.crouch - self.prev_crouch) * alpha)
    }
}

impl Player {
    /// 지금 몸의 높이.
    #[must_use]
    pub fn height(&self) -> f32 {
        if self.stance.low {
            LOW_HEIGHT
        } else {
            PLAYER_HEIGHT
        }
    }

    /// 앉은 걸음의 배수.
    pub(super) fn low_pace(&self) -> f32 {
        if self.stance.low && self.on_ground {
            LOW_SPEED
        } else {
            1.0
        }
    }
}

impl World {
    /// 앉고 일어서고 미끄러지기 시작한다 — 걷는 속도를 정하기 전에.
    pub(super) fn step_stance(&mut self, dt: f32, c: &Controls) {
        let now = self.time;
        let p = &self.player;
        // 달리다가 새로 누르거나, 누른 채 달려와 내려선 순간
        let landed = now - p.landed_at < 0.1;
        let start = c.crouch
            && (!p.stance.held || landed)
            && p.on_ground
            && p.sprint > 0.5
            && p.moves.slide_distance > 0.0
            && p.moves.sprint_speed > p.speed
            && p.grapple.is_none()
            && p.dodge <= 0.0
            && now - p.stance.slid_at >= SLIDE_WAIT;
        let stand = p.stance.low && !c.crouch;
        let room = !stand || self.fits(p.pos);
        let p = &mut self.player;
        if start {
            let ahead = Vec3::new(p.yaw.cos(), p.yaw.sin(), 0.0);
            p.stance.dir = p.vel.with_z(0.0).normalize_or(ahead);
            p.stance.slide = p.moves.sprint_speed * SLIDE_BOOST;
            p.stance.slid_at = now;
        }
        let s = &mut p.stance;
        s.held = c.crouch;
        s.low = c.crouch || !room;
        if !c.crouch || p.dodge > 0.0 || p.grapple.is_some() || p.parkour.hold.is_some() {
            s.slide = 0.0;
        }
        s.prev_crouch = s.crouch;
        let to = if s.low { 1.0 } else { 0.0 };
        s.crouch += (to - s.crouch) * (dt * 14.0).min(1.0);
        if start {
            self.sound(super::SoundEvent::Slide);
        }
    }

    /// 미끄러지는 동안의 속도 — 걷는 속도를 정한 뒤에. 땅을 떠나면 그 속도로 날아간다.
    pub(super) fn step_slide(&mut self, dt: f32) {
        let p = &mut self.player;
        let s = &mut p.stance;
        let moved = p.pos - std::mem::replace(&mut s.was, p.pos);
        if s.slide <= 0.0 {
            return;
        }
        if !p.on_ground {
            s.slide = 0.0;
            return;
        }
        let first = p.moves.sprint_speed * SLIDE_BOOST;
        // `slide_distance` 에서 딱 멈추는 감속
        let brake = first * first / (2.0 * p.moves.slide_distance.max(0.5));
        let downhill = moved.z < -0.01;
        s.slide -= brake * if downhill { DOWNHILL } else { 1.0 } * dt;
        // 막혔거나 앉은 걸음만큼 느려졌으면 끝
        let pace = moved.truncate().length() / dt.max(1e-6);
        let stuck = self.time - s.slid_at > 0.1 && pace < s.slide * 0.3;
        if stuck || s.slide <= p.speed * LOW_SPEED {
            s.slide = 0.0;
            return;
        }
        p.vel.x = s.dir.x * s.slide;
        p.vel.y = s.dir.y * s.slide;
    }
}

#[cfg(test)]
mod tests {
    use nexus_core::Vec2;

    use super::*;
    use crate::spec::{BlockSpec, GameSpec};

    const DT: f32 = 1.0 / 60.0;

    fn world(blocks: &[([f32; 3], [f32; 3])]) -> World {
        let mut spec = GameSpec::starter();
        spec.enemies.clear();
        spec.props.clear();
        spec.goal.kind = crate::spec::GoalKind::Survive;
        spec.goal.seconds = 999.0;
        spec.blocks = std::iter::once(&([0.0, 0.0, -0.5], [120.0, 80.0, 1.0]))
            .chain(blocks)
            .map(|&(center, size)| BlockSpec {
                center,
                size,
                color: [0.5; 3],
                texture: String::new(),
            })
            .collect();
        spec.player.spawn = [0.0; 3];
        spec.player.yaw_deg = 0.0;
        let mut w = World::from_spec(&spec, 1);
        run(&mut w, 5, &Controls::default());
        w
    }

    fn run(w: &mut World, ticks: usize, c: &Controls) {
        for _ in 0..ticks {
            w.step(DT, c);
        }
    }

    fn ahead(sprint: bool, crouch: bool) -> Controls {
        Controls {
            walk: Vec2::new(1.0, 0.0),
            sprint,
            crouch,
            ..Controls::default()
        }
    }

    #[test]
    fn crouching_fits_under_a_low_beam_and_cannot_stand_there() {
        let beam = [([4.0, 0.0, 2.0], [3.0, 20.0, 1.2])]; // 아래 1.4m 틈
        let mut w = world(&beam);
        run(&mut w, 120, &ahead(false, false));
        assert!(w.player.pos.x < 2.5, "서서는 못 지난다");
        run(&mut w, 60, &ahead(false, true));
        let x = w.player.pos.x;
        assert!((2.5..5.5).contains(&x), "{x}");
        assert!(w.player.eye().z < 1.1);
        // 틈 안에서는 떼도 앉아 있는다
        run(&mut w, 30, &Controls::default());
        assert!(w.player.stance.low);
        run(&mut w, 200, &ahead(false, false));
        assert!(w.player.pos.x > 5.8 && !w.player.stance.low);
        assert!(w.player.eye().z > 1.6);
    }

    #[test]
    fn a_slide_goes_its_distance_and_a_jump_keeps_the_speed() {
        let slide = |jump: bool| {
            let mut w = world(&[]);
            run(&mut w, 40, &ahead(true, false));
            let from = w.player.pos.x;
            let c = Controls {
                walk: Vec2::ZERO,
                ..ahead(false, true)
            };
            w.step(DT, &c);
            assert!(w.player.stance.slide > w.player.moves.sprint_speed);
            run(&mut w, 8, &c);
            if jump {
                w.step(
                    DT,
                    &Controls {
                        jump: true,
                        jump_pressed: true,
                        ..c
                    },
                );
                assert!(w.player.vel.truncate().length() > w.player.moves.sprint_speed);
                return 0.0;
            }
            run(&mut w, 200, &c);
            assert_eq!(w.player.stance.slide, 0.0);
            w.player.pos.x - from
        };
        let d = slide(false);
        let want = GameSpec::starter().player.moves.slide_distance;
        assert!((want * 0.75..want + 0.5).contains(&d), "{d} / {want}");
        slide(true);
    }

    #[test]
    fn walking_and_crouching_does_not_slide_and_is_slower() {
        let mut w = world(&[]);
        run(&mut w, 30, &ahead(false, false));
        run(&mut w, 1, &ahead(false, true));
        assert_eq!(w.player.stance.slide, 0.0);
        let x = w.player.pos.x;
        run(&mut w, 60, &ahead(true, true));
        let d = w.player.pos.x - x;
        assert!(
            (d - GameSpec::starter().player.move_speed * 0.5).abs() < 0.3,
            "{d}"
        );
    }
}
