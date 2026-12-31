//! 난간에 매달리기.
//!
//! 공중에서 난간을 마주 보고 손이 닿으면 잡는다 — 앞으로 가고 있고 올라설 수 있으면 매달리지 않고 바로 오른다(`parkour.rs`).
//!
//! | 키 | |
//! |---|---|
//! | W · Space | 올라선다 (위가 막혔으면 그대로) |
//! | A · D | 난간을 따라 옆으로 |
//! | S + Space | 벽을 차고 뒤로 뛴다 |
//! | C | 놓는다 |
//!
//! 한 손으로 매달려 있어 쏠 수 있지만, 정조준과 재장전은 못 한다.

use nexus_core::Vec3;

use super::parkour::{KICK_AWAY, KICK_LOCK};
use super::{Aabb, Controls, EPS, PLAYER_HALF, World};

/// 매달린 발에서 난간 윗면까지 (m) — 눈이 난간 위로 조금 나온다.
const DROP: f32 = 1.42;
/// 손이 닿는 난간의 높이 (m, 발에서).
const CATCH: std::ops::RangeInclusive<f32> = 1.15..=2.1;
/// 옆으로 가는 속도 (m/s).
const SHIMMY: f32 = 1.7;
/// 놓은 뒤 다시 잡지 못하는 시간 (초).
const REGRAB: f32 = 0.7;
/// 발밑에 이만큼 빈 곳이 있어야 매달린다 (m) — 설 수 있는데 매달리지 않게.
const CLEAR_BELOW: f32 = 0.6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hang {
    /// 잡은 상자와 벽의 바깥쪽.
    block: Aabb,
    pub normal: Vec3,
    /// 잡은 시각 — 1인칭 손 동작용.
    pub at: f32,
}

impl Hang {
    /// 벽을 볼 때의 왼쪽.
    fn left(&self) -> Vec3 {
        Vec3::Z.cross(-self.normal)
    }
}

/// 벽면의 자리 — 바깥쪽으로 잰 거리.
fn plane(block: &Aabb, normal: Vec3) -> f32 {
    block.min.dot(normal).max(block.max.dot(normal))
}

/// 벽에 붙어 매달린 발 자리.
fn feet_at(block: &Aabb, normal: Vec3, near: Vec3) -> Vec3 {
    let out = plane(block, normal) + PLAYER_HALF + 0.03;
    (near + normal * (out - near.dot(normal))).with_z(block.max.z - DROP)
}

impl super::Player {
    /// 매달린 채 옆으로 가는 쪽 — 왼쪽 1, 오른쪽 -1, 멈췄으면 0.
    #[must_use]
    pub fn shimmy(&self) -> f32 {
        let along = |h: Hang| (self.pos - self.prev_pos).dot(h.left());
        let moved = self.parkour.hang.map_or(0.0, along);
        if moved.abs() > 1e-3 {
            moved.signum()
        } else {
            0.0
        }
    }
}

impl World {
    /// 그 난간에 손을 걸 틈이 있고, 몸이 벽 앞에 늘어질 수 있나.
    fn can_hang(&mut self, feet: Vec3, block: &Aabb, normal: Vec3) -> bool {
        let edge = (feet - normal * (PLAYER_HALF + 0.12)).with_z(block.max.z + EPS);
        let hand = Aabb::body(edge, 0.08, 0.22);
        self.grid.near(&hand, &mut self.scratch);
        let open = (self.scratch.iter()).all(|&i| !self.blocks[i as usize].overlaps(&hand));
        open && self.fits(feet)
            && self
                .ground_below(feet + Vec3::Z * EPS, CLEAR_BELOW)
                .is_none()
    }

    fn catch_ledge(&mut self, c: &Controls) -> Option<Hang> {
        let p = &self.player;
        if p.on_ground
            || p.health <= 0
            || p.vel.z > 1.0
            || p.moves.mantle_height <= 0.0
            || p.grapple.is_some()
            || p.dodge > 0.0
            || p.parkour.hold.is_some()
            || c.crouch
            || c.walk.x < -0.3
            // 떠 있으려고 점프를 누르고 있다
            || (c.jump && c.walk.x < 0.3)
            || self.time - p.parkour.kicked_at < KICK_LOCK
            || self.time - p.parkour.let_go_at < REGRAB
        {
            return None;
        }
        let ahead = Vec3::new(p.yaw.cos(), p.yaw.sin(), 0.0);
        let from = p.pos;
        for (block, normal) in self.faces(ahead) {
            let wide = block.size().dot(normal.cross(Vec3::Z).abs()) >= 0.6;
            if !wide || ahead.dot(-normal) < 0.7 || !CATCH.contains(&(block.max.z - from.z)) {
                continue;
            }
            let feet = feet_at(&block, normal, from);
            if self.can_hang(feet, &block, normal) {
                return Some(Hang {
                    block,
                    normal,
                    at: self.time,
                });
            }
        }
        None
    }

    /// 매달려 있거나 막 잡았으면 `true` — 이번 tick 의 이동은 끝.
    pub(super) fn step_hang(&mut self, dt: f32, c: &Controls) -> bool {
        let now = self.time;
        let Some(h) = self.player.parkour.hang else {
            let Some(h) = self.catch_ledge(c) else {
                return false;
            };
            let p = &mut self.player;
            p.vel = Vec3::ZERO;
            p.hovering = false;
            p.sprint = 0.0;
            p.sprinting = false;
            p.parkour.hang = Some(h);
            self.sound(super::SoundEvent::ParkourMantle);
            return true;
        };
        let p = &mut self.player;
        p.aim = (p.aim - dt * 8.0).max(0.0);
        p.dodge_cooldown = (p.dodge_cooldown - dt).max(0.0);
        p.vel = Vec3::ZERO;
        let back = c.jump_pressed && c.walk.x < -0.3;
        if p.health <= 0 || p.grapple.is_some() || c.crouch || back {
            p.parkour.hang = None;
            p.parkour.let_go_at = now;
            if back {
                p.vel = (h.normal * KICK_AWAY).with_z(p.jump);
                p.parkour.kicked_at = now;
                self.sound(super::SoundEvent::ParkourWallKick);
            }
            return false;
        }
        if (c.walk.x > 0.3 || c.jump_pressed) && now - h.at > 0.15 && self.climb_up(&h) {
            return true;
        }
        // 옆으로 — 상자의 끝에서 멈춘다
        let left = h.left();
        let from = self.player.pos;
        let side = from + left * (c.walk.y * SHIMMY * dt);
        let along = |v: Vec3| v.dot(left);
        let (a, b) = (along(h.block.min), along(h.block.max));
        let side = feet_at(&h.block, h.normal, side);
        let on = (a.min(b) + 0.15..=a.max(b) - 0.15).contains(&along(side));
        if c.walk.y != 0.0 && on && self.can_hang(side, &h.block, h.normal) {
            self.player.pos += left * (c.walk.y * SHIMMY * dt);
        }
        // 잡은 자리로 부드럽게 당겨진다
        let p = &mut self.player;
        let want = feet_at(&h.block, h.normal, p.pos);
        p.pos += (want - p.pos).clamp_length_max(4.0 * dt);
        true
    }

    /// 매달린 데서 올라선다.
    fn climb_up(&mut self, h: &Hang) -> bool {
        let Some((to, normal)) = self.find_ledge(-h.normal, DROP + 0.8) else {
            return false;
        };
        self.player.parkour.hang = None;
        self.begin_mantle(to, normal);
        true
    }
}

#[cfg(test)]
mod tests {
    use nexus_core::Vec2;

    use super::*;
    use crate::spec::{BlockSpec, GameSpec};

    const DT: f32 = 1.0 / 60.0;

    /// 윗면이 5m 인 벽 앞, 난간 바로 아래에서 떨어지기 시작한다.
    fn hanging(more: &[([f32; 3], [f32; 3])]) -> World {
        let mut spec = GameSpec::starter();
        spec.enemies.clear();
        spec.props.clear();
        spec.goal.kind = crate::spec::GoalKind::Survive;
        spec.goal.seconds = 999.0;
        let wall = [
            ([0.0, 0.0, -0.5], [80.0, 80.0, 1.0]),
            ([4.0, 0.0, 2.5], [4.0, 6.0, 5.0]),
        ];
        spec.blocks = wall
            .iter()
            .chain(more)
            .map(|&(center, size)| BlockSpec {
                center,
                size,
                color: [0.5; 3],
                texture: String::new(),
            })
            .collect();
        spec.player.spawn = [1.6, 0.0, 3.2];
        spec.player.yaw_deg = 0.0;
        let mut w = World::from_spec(&spec, 1);
        run(&mut w, 60, &Controls::default());
        assert!(w.player.parkour.hang.is_some(), "{}", w.player.pos);
        assert!((w.player.pos.z - (5.0 - DROP)).abs() < 0.01);
        w
    }

    fn run(w: &mut World, ticks: usize, c: &Controls) {
        for _ in 0..ticks {
            w.step(DT, c);
        }
    }

    fn walk(x: f32, y: f32) -> Controls {
        Controls {
            walk: Vec2::new(x, y),
            ..Controls::default()
        }
    }

    #[test]
    fn a_falling_player_catches_the_edge_and_climbs_or_drops() {
        let mut w = hanging(&[]);
        assert!(w.player.eye().z > 5.0, "난간 너머가 보인다");
        run(&mut w, 60, &walk(1.0, 0.0));
        assert!(w.player.on_ground && w.player.pos.z > 4.9);

        let mut w = hanging(&[]);
        let drop = Controls {
            crouch: true,
            ..Controls::default()
        };
        run(&mut w, 2, &drop);
        run(&mut w, 90, &Controls::default());
        assert!(
            w.player.on_ground && w.player.pos.z < 0.1,
            "{}",
            w.player.pos
        );

        let mut w = hanging(&[]);
        let kick = Controls {
            jump: true,
            jump_pressed: true,
            ..walk(-1.0, 0.0)
        };
        w.step(DT, &kick);
        run(&mut w, 20, &walk(-1.0, 0.0));
        assert!(w.player.pos.x < 0.5 && w.player.parkour.hang.is_none());
    }

    #[test]
    fn it_moves_along_the_edge_to_its_end_and_stays_when_blocked_above() {
        let mut w = hanging(&[]);
        run(&mut w, 300, &walk(0.0, 1.0));
        assert!((2.6..3.0).contains(&w.player.pos.y), "{}", w.player.pos);
        assert!(w.player.parkour.hang.is_some());
        // 위에 설 자리가 없는 난간
        let mut w = hanging(&[([4.0, 0.0, 6.0], [4.0, 6.0, 1.4])]);
        run(&mut w, 60, &walk(1.0, 0.0));
        assert!(w.player.parkour.hang.is_some() && w.player.parkour.mantle.is_none());
    }

    #[test]
    fn one_hand_still_shoots_but_does_not_reload_and_low_boxes_are_not_hung_from() {
        let mut w = hanging(&[]);
        let ammo = w.player.ammo[0];
        let fire = Controls {
            fire: true,
            ..Controls::default()
        };
        run(&mut w, 30, &fire);
        assert!(w.player.ammo[0] < ammo);
        let c = Controls {
            reload: true,
            ..Controls::default()
        };
        run(&mut w, 2, &c);
        assert_eq!(w.player.reload, 0.0);

        // 1.6m 상자 앞에서 제자리 점프 — 매달릴 데가 아니다
        let mut spec = GameSpec::starter();
        spec.enemies.clear();
        spec.props.clear();
        spec.blocks = [
            ([0.0, 0.0, -0.5], [40.0, 40.0, 1.0]),
            ([3.0, 0.0, 0.8], [2.0, 6.0, 1.6]),
        ]
        .map(|(center, size)| BlockSpec {
            center,
            size,
            color: [0.5; 3],
            texture: String::new(),
        })
        .to_vec();
        spec.player.spawn = [1.6, 0.0, 0.0];
        spec.player.yaw_deg = 0.0;
        let mut w = World::from_spec(&spec, 1);
        for n in 0..90 {
            let c = Controls {
                jump: n == 10,
                ..Controls::default()
            };
            w.step(DT, &c);
            assert!(w.player.parkour.hang.is_none());
        }
    }
}
