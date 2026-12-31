//! 3인칭 몸과 카메라 — 대기실에서만.
//!
//! 대기실([`World::third_person`])에서는 어깨 뒤에서 전신을 보고, 손이 보이는 곳(전투 지역·훈련장)에서는 1인칭이다.
//! 규칙이 달라지는 것은 걸음뿐이다: 걷기 모션에 맞춰 느리게 걷고, 회피·공중 점프·호버·벽 타기는 쉰다.
//!
//! - 몸은 **움직이는 쪽**을 본다. 서 있으면 그대로라 카메라를 돌려 앞모습을 볼 수 있다.
//! - 걷기 클립은 시간이 아니라 **걸은 거리**로 넘긴다 — 발이 미끄러지지 않는다.
//! - 카메라는 벽·천장·바닥에 닿기 전까지만 물러난다. 당겨질 때는 바로, 물러날 때는 천천히.

use super::{Controls, Player, World};
use nexus_core::Vec3;

/// 대기실 걸음과 빠른 걸음 (m/s).
const WALK_SPEED: f32 = 2.4;
pub const BRISK_SPEED: f32 = 4.2;
/// 1인칭 ↔ 3인칭으로 넘어가는 시간 (초).
const SWITCH: f32 = 0.45;
/// 눈에서 본 카메라 자리 — 뒤, 오른쪽, 위 (m).
const BEHIND: f32 = 3.0;
const SHOULDER: f32 = 0.5;
const ABOVE: f32 = 0.2;
/// 벽과 카메라 사이의 여유 (m).
const MARGIN: f32 = 0.2;
/// 카메라가 다시 물러나는 빠르기 (1초에 전체 길이의 몇 배).
const EASE_OUT: f32 = 1.5;

/// 3인칭으로 보이는 몸의 상태. `prev_*` 는 화면 보간용 앞 tick 값.
#[derive(Clone, Copy, Debug, Default)]
pub struct Body {
    pub yaw: f32,
    prev_yaw: f32,
    /// 걸은 거리 (m) — 걷기 클립의 시각.
    stride: f32,
    prev_stride: f32,
    /// 걷는 정도 (0 = 대기, 1 = 걷기).
    walk: f32,
    prev_walk: f32,
    /// 카메라가 물러난 정도 (0 = 1인칭, 1 = 3인칭).
    back: f32,
    prev_back: f32,
    /// 벽 때문에 줄어든 비율 (1 = 다 물러남).
    boom: f32,
    prev_boom: f32,
    ready: bool,
}

/// 그릴 몸 — 보간한 값.
#[derive(Clone, Copy, Debug)]
pub struct BodyPose {
    pub feet: Vec3,
    pub yaw: f32,
    pub stride: f32,
    pub walk: f32,
}

fn turn(from: f32, to: f32) -> f32 {
    let d = to - from;
    d.sin().atan2(d.cos())
}

impl Body {
    pub(super) fn remember(&mut self) {
        self.prev_yaw = self.yaw;
        self.prev_stride = self.stride;
        self.prev_walk = self.walk;
        self.prev_back = self.back;
        self.prev_boom = self.boom;
    }

    /// 카메라가 완전히 눈으로 돌아왔나 — 그때부터 1인칭 손을 그린다.
    #[must_use]
    pub fn settled(&self) -> bool {
        self.back <= 0.0
    }
}

impl World {
    /// 3인칭으로 보이는 곳인가 — 대기실에서 손이 보이지 않는 곳.
    #[must_use]
    pub fn third_person(&self) -> bool {
        !self.hands_visible()
    }

    /// 대기실에서는 걷기만 — 능력과 속도를 잠깐 바꿔 끼우고 한 tick 을 돈다.
    pub(super) fn step_calm(&mut self, dt: f32, c: &Controls) {
        let p = &mut self.player;
        let mut calm = p.moves.clone();
        calm.sprint_speed = p.moves.sprint_speed.min(BRISK_SPEED);
        calm.dodge_distance = 0.0;
        calm.air_jumps = 0;
        calm.hover_seconds = 0.0;
        calm.grapple_range = 0.0;
        calm.mantle_height = 0.0;
        calm.climb_height = 0.0;
        calm.wall_run_seconds = 0.0;
        let moves = std::mem::replace(&mut p.moves, calm);
        let speed = p.speed;
        p.speed = speed.min(WALK_SPEED);
        p.air_jumps = 0;
        let c = &Controls {
            crouch: false,
            ..*c
        };
        self.step_player(dt, c);
        let p = &mut self.player;
        p.moves = moves;
        p.speed = speed;
        // 바로 위·아래에서는 몸이 화면을 다 덮는다
        p.pitch = p.pitch.clamp(-1.1, 0.7);
    }

    /// 몸의 방향·걸음과 카메라 거리를 한 tick 나아간다.
    pub(super) fn step_body(&mut self, dt: f32) {
        let third = self.third_person();
        let p = &mut self.player;
        let moved = (p.pos - p.prev_pos).truncate();
        let speed = moved.length() / dt.max(1e-6);
        let was_settled = p.body.settled();
        let b = &mut p.body;
        if !b.ready {
            *b = Body {
                yaw: p.yaw,
                back: f32::from(u8::from(third)),
                boom: 1.0,
                ready: true,
                ..Body::default()
            };
            b.remember();
        }
        let walking = speed > 0.3 && p.on_ground;
        if speed > 0.3 {
            let want = moved.y.atan2(moved.x);
            b.yaw += turn(b.yaw, want) * (dt * 12.0).min(1.0);
        }
        // 공중에서는 발을 멈춘 채 둔다
        if walking {
            b.stride += moved.length();
        }
        if p.on_ground {
            let to = if walking { 1.0 } else { 0.0 };
            b.walk += (to - b.walk) * (dt * 9.0).min(1.0);
        }
        let step = dt / SWITCH;
        b.back = if third {
            (b.back + step).min(1.0)
        } else {
            (b.back - step).max(0.0)
        };
        if !was_settled && b.settled() {
            // 막 1인칭이 됐다 — 총을 꺼내는 동작부터
            p.prev_weapon = p.weapon;
            p.equip_at = self.time - super::SWITCH_TIME * 0.5;
        }
        let eye = self.player.eye();
        let free = self.room(eye, eye + self.player.orbit());
        let b = &mut self.player.body;
        b.boom = free.min(b.boom + EASE_OUT * dt);
        if b.prev_boom > free {
            b.prev_boom = free;
        }
    }

    /// `from` 에서 `to` 까지 카메라가 막히지 않고 갈 수 있는 비율 (0..1).
    fn room(&self, from: Vec3, to: Vec3) -> f32 {
        let along = to - from;
        let len = along.length();
        if len < 1e-3 {
            return 1.0;
        }
        let dir = along / len;
        let side = dir.cross(Vec3::Z).normalize_or(Vec3::Y);
        let up = side.cross(dir);
        // 화면 네 귀퉁이도 벽 속에 들어가지 않게 조금 벌려서 잰다
        let free = [
            (0.0, 0.0),
            (1.0, 1.0),
            (1.0, -1.0),
            (-1.0, 1.0),
            (-1.0, -1.0),
        ]
        .into_iter()
        .map(|(x, y)| {
            let d = (along + (side * x + up * y) * MARGIN).normalize();
            self.trace(from, d, len + MARGIN, &[]).0
        })
        .fold(len + MARGIN, f32::min);
        (free - MARGIN).max(0.0) / len
    }

    /// 이번 프레임의 카메라 자리 — `eye` 는 보간한 눈.
    #[must_use]
    pub fn camera_from(&self, eye: Vec3, alpha: f32) -> Vec3 {
        let b = &self.player.body;
        let back = b.prev_back + (b.back - b.prev_back) * alpha;
        if back <= 0.0 {
            return eye;
        }
        let boom = b.prev_boom + (b.boom - b.prev_boom) * alpha;
        let arm = self.player.orbit();
        let k = back * back * (3.0 - 2.0 * back) * boom;
        eye + arm * k.min(self.room(eye, eye + arm))
    }

    /// 3인칭 몸 — 1인칭이면 `None`.
    #[must_use]
    pub fn body_pose(&self, alpha: f32) -> Option<BodyPose> {
        let p = &self.player;
        let b = &p.body;
        let mix = |a: f32, z: f32| a + (z - a) * alpha;
        (b.back > 0.0).then(|| BodyPose {
            feet: p.prev_pos.lerp(p.pos, alpha),
            yaw: b.prev_yaw + turn(b.prev_yaw, b.yaw) * alpha,
            stride: mix(b.prev_stride, b.stride),
            walk: mix(b.prev_walk, b.walk),
        })
    }
}

impl Player {
    /// 눈에서 3인칭 카메라 자리까지.
    fn orbit(&self) -> Vec3 {
        let f = self.forward();
        let right = Vec3::new(self.yaw.sin(), -self.yaw.cos(), 0.0);
        right * SHOULDER + Vec3::Z * ABOVE - f * BEHIND
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::Aabb;
    use crate::sim::place::Place;
    use crate::spec::{BlockSpec, GameSpec};
    use nexus_core::Vec2;

    const DT: f32 = 1.0 / 60.0;

    fn lobby(walls: &[([f32; 3], [f32; 3])]) -> World {
        let mut spec = GameSpec::starter();
        spec.enemies.clear();
        spec.props.clear();
        spec.blocks = [([0.0, 0.0, -0.5], [80.0, 80.0, 1.0])]
            .iter()
            .chain(walls)
            .map(|(center, size)| BlockSpec {
                center: *center,
                size: *size,
                color: [0.5; 3],
                texture: String::new(),
            })
            .collect();
        spec.player.spawn = [0.0, 0.0, 0.01];
        spec.player.yaw_deg = 0.0;
        World::from_spec(&spec, 1).with_place(Place {
            open: true,
            peaceful: true,
            ..Place::default()
        })
    }

    fn run(w: &mut World, ticks: usize, c: Controls) {
        for _ in 0..ticks {
            w.step(DT, &c);
        }
    }

    fn camera(w: &World) -> Vec3 {
        w.camera_from(w.player.eye(), 1.0)
    }

    #[test]
    fn the_lobby_is_seen_from_behind_and_fights_from_the_eye() {
        let mut w = lobby(&[]);
        run(&mut w, 1, Controls::default());
        let arm = camera(&w) - w.player.eye();
        assert!(arm.x < -2.5 && arm.y < -0.3, "뒤·오른쪽 어깨 {arm}");
        assert!(w.body_pose(1.0).is_some());

        let mut fight = lobby(&[]);
        fight.place.peaceful = false;
        run(&mut fight, 1, Controls::default());
        assert_eq!(camera(&fight), fight.player.eye());
        assert!(fight.body_pose(1.0).is_none() && fight.player.body.settled());
    }

    #[test]
    fn walls_pull_the_camera_in() {
        // 등 뒤 1.5m 의 벽
        let wall = ([-2.0, 0.0, 2.0], [1.0, 20.0, 4.0]);
        let mut w = lobby(&[wall]);
        run(&mut w, 30, Controls::default());
        let c = camera(&w);
        assert!(c.x > -1.5 && c.x < -0.8, "{c}");
        // 어느 쪽을 봐도 벽·바닥 속으로 들어가지 않는다
        let solid = [
            Aabb::from_center(Vec3::from(wall.0), Vec3::from(wall.1)),
            Aabb::from_center(Vec3::new(0.0, 0.0, -0.5), Vec3::new(80.0, 80.0, 1.0)),
        ];
        for i in 0..400 {
            let t = Vec2::new(0.05, if i % 80 < 40 { 0.06 } else { -0.06 });
            run(
                &mut w,
                1,
                Controls {
                    turn: t,
                    ..Controls::default()
                },
            );
            let c = camera(&w);
            assert!(
                solid
                    .iter()
                    .all(|b| !(c.cmpgt(b.min).all() && c.cmplt(b.max).all())),
                "{c}"
            );
        }
    }

    #[test]
    fn the_body_walks_where_it_goes_and_stays_when_the_camera_turns() {
        let mut w = lobby(&[]);
        // 왼쪽으로 걸으면 왼쪽을 본다
        run(
            &mut w,
            60,
            Controls {
                walk: Vec2::Y,
                dodge: true,
                ..Controls::default()
            },
        );
        let left = std::f32::consts::FRAC_PI_2;
        assert!(turn(w.player.body.yaw, left).abs() < 0.05);
        let pose = w.body_pose(1.0).unwrap();
        assert!(pose.walk > 0.95, "{pose:?}");
        assert!((pose.stride - w.player.pos.y).abs() < 0.1);
        assert!(
            (2.0..2.6).contains(&w.player.pos.y),
            "회피 없이 걷는 속도 {}",
            w.player.pos.y
        );
        // 멈춰서 둘러봐도 몸은 그대로
        run(
            &mut w,
            60,
            Controls {
                turn: Vec2::new(0.03, 0.0),
                ..Controls::default()
            },
        );
        let pose = w.body_pose(1.0).unwrap();
        assert!(turn(pose.yaw, left).abs() < 0.05 && pose.walk < 0.05);
        // 능력은 돌려받는다
        assert!(w.player.moves.dodge_distance > 0.0 && w.player.speed > 5.0);
    }
}
