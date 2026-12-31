//! 파쿠르 — 난간 오르기(낮으면 뛰어넘기), 벽 오르기, 벽 달리기, 벽 차고 뛰기.
//!
//! | 동작 | 언제 | 하는 일 |
//! |---|---|---|
//! | 난간 | 공중에서 앞으로 가며 벽을 볼 때, 윗면이 `mantle_height` 안 | 정해진 길로 올라선다 ([`Mantle`]). 그동안 다른 이동은 없다 |
//! | 벽 오르기 | 공중에서 앞 + 점프를 누르고 벽을 볼 때 | `climb_height` 만큼 오른다. 땅을 밟아야 다시 찬다 |
//! | 벽에 매달리기 | 다 오른 뒤에도 그대로 누르고 있을 때 (「벽 붙기」) | 그 높이에서 버티며 옆으로 움직인다 |
//! | 벽 달리기 | 공중에서 달리며 옆에 벽이 있을 때 | `wall_run_seconds` 동안 벽을 따라간다. 같은 벽은 땅을 밟기 전까지 한 번 |
//! | 벽 차기 | 벽에 붙어 있거나 막 떨어졌을 때 점프를 새로 누름 | 벽 반대쪽 위로. 공중 점프를 쓰지 않는다 |
//!
//! 상자(지형 블록·막히는 소품)에서만 된다 — 언덕은 걸어서 오르거나 미끄러진다(`place.rs`).

use nexus_core::Vec3;

use super::{Aabb, Controls, EPS, PLAYER_HALF, PLAYER_HEIGHT, STEP_HEIGHT, World};

/// 벽을 오르는 속도 (m/s).
const CLIMB_SPEED: f32 = 4.2;
/// 벽을 타며 옆으로 가는 속도와 「벽 붙기」 의 것 (m/s).
const CLIMB_SIDE: f32 = 1.5;
const GRIP_SIDE: f32 = 3.0;
/// 벽에서 이만큼 안이면 닿은 것으로 본다 (m, 몸 가장자리에서).
const REACH: f32 = 0.35;
/// 이보다 낮은 턱은 뛰어넘기 — 짧고 빠르다 (m).
pub const VAULT_HEIGHT: f32 = 1.1;
/// 벽을 타는 중에 난간으로 더 닿는 높이 (m).
const CLIMB_REACH: f32 = 0.45;
/// 벽을 찬 뒤 다시 붙지 못하는 시간 (초).
pub(super) const KICK_LOCK: f32 = 0.3;
/// 벽에서 떨어지고도 찰 수 있는 시간 (초).
const KICK_GRACE: f32 = 0.2;
/// 벽 차기로 벽에서 멀어지는 속도 (m/s).
pub(super) const KICK_AWAY: f32 = 5.5;
/// 벽 달리기를 시작할 수 있는 최소 속도 (m/s).
const RUN_MIN_SPEED: f32 = 4.0;
/// 벽 달리기 중 고개 기울기 (라디안).
const LEAN: f32 = 0.2;
/// 미끄러지는 동안의 고개 기울기 (라디안).
const SLIDE_LEAN: f32 = 0.05;

/// 난간을 오르는 중.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mantle {
    pub from: Vec3,
    pub to: Vec3,
    /// 지난 시간과 전체 길이 (초).
    pub time: f32,
    pub total: f32,
    /// 벽 바깥쪽.
    normal: Vec3,
}

impl Mantle {
    /// 얼마나 했나 (0..1).
    #[must_use]
    pub fn progress(&self) -> f32 {
        (self.time / self.total).clamp(0.0, 1.0)
    }

    /// 낮은 턱을 넘는 중인가.
    #[must_use]
    pub fn is_vault(&self) -> bool {
        self.to.z - self.from.z <= VAULT_HEIGHT
    }
}

/// 벽에 붙어 있는 방식.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hold {
    Climb,
    /// 벽 달리기 — 벽이 왼쪽인가.
    Run {
        left: bool,
    },
}

/// 플레이어의 파쿠르 상태.
#[derive(Clone, Debug)]
pub struct Parkour {
    pub mantle: Option<Mantle>,
    pub hold: Option<Hold>,
    /// 난간에 매달린 것 (`sim/hang.rs`)과 마지막으로 놓은 시각.
    pub hang: Option<super::hang::Hang>,
    pub(super) let_go_at: f32,
    /// 지금 붙은(또는 마지막으로 붙었던) 벽의 바깥쪽과 떨어진 시각.
    normal: Vec3,
    left_at: f32,
    /// 붙은 시각·벽을 찬 시각 (월드 시간) — 1인칭 손 동작용.
    pub held_at: f32,
    pub kicked_at: f32,
    /// 남은 벽 오르기 (m)와 벽 달리기 (초).
    climb_left: f32,
    run_left: f32,
    /// 다 오른 뒤 매달려 있을 수 있는 시간 (초, 「벽 붙기」).
    grip_left: f32,
    /// 이번에 땅을 떠난 뒤 마지막으로 달린 벽 — `(바깥쪽, 면의 자리)`.
    last_run: Option<(Vec3, f32)>,
    /// 고개 기울기 (라디안, + 가 오른쪽)와 앞 tick 의 값.
    pub roll: f32,
    pub prev_roll: f32,
}

impl Default for Parkour {
    fn default() -> Self {
        Self {
            mantle: None,
            hold: None,
            hang: None,
            let_go_at: f32::NEG_INFINITY,
            normal: Vec3::ZERO,
            left_at: f32::NEG_INFINITY,
            held_at: f32::NEG_INFINITY,
            kicked_at: f32::NEG_INFINITY,
            climb_left: 0.0,
            run_left: 0.0,
            grip_left: 0.0,
            last_run: None,
            roll: 0.0,
            prev_roll: 0.0,
        }
    }
}

impl Parkour {
    /// 오르기 힘이 가득 찬 처음 상태.
    #[must_use]
    pub fn new(climb_height: f32) -> Self {
        Self {
            climb_left: climb_height,
            ..Self::default()
        }
    }

    /// 다 오른 뒤 벽에 매달려 있는가 (「벽 붙기」).
    #[must_use]
    pub fn gripping(&self) -> bool {
        self.hold == Some(Hold::Climb) && self.climb_left <= 0.0
    }

    /// 두 손을 다 쓰는 중 — 쏘거나 조준하지 못한다.
    #[must_use]
    pub fn hands_busy(&self) -> bool {
        self.mantle.is_some() || self.hold == Some(Hold::Climb)
    }
}

/// 몸에 닿은 벽면.
#[derive(Clone, Copy, Debug)]
struct Wall {
    block: Aabb,
    /// 바깥쪽 (±X 또는 ±Y).
    normal: Vec3,
    /// 면의 자리 — `normal` 방향으로 잰 거리.
    plane: f32,
}

/// 몸이 상자의 어느 옆면 앞에 있나. 상자 위·아래이거나 겹쳐 있으면 `None`.
fn wall_of(feet: Vec3, block: &Aabb) -> Option<Wall> {
    let mut best: Option<(f32, Wall)> = None;
    for (axis, unit) in [(0, Vec3::X), (1, Vec3::Y)] {
        for (normal, plane) in [(unit, block.max[axis]), (-unit, -block.min[axis])] {
            let gap = feet.dot(normal) - PLAYER_HALF - plane;
            if gap >= -0.01 && best.as_ref().is_none_or(|(g, _)| gap > *g) {
                let wall = Wall {
                    block: *block,
                    normal,
                    plane,
                };
                best = Some((gap, wall));
            }
        }
    }
    best.map(|(_, w)| w)
}

impl World {
    /// `dir` 쪽으로 손이 닿는 벽들.
    fn walls(&mut self, dir: Vec3) -> Vec<Wall> {
        let feet = self.player.pos;
        let body = Aabb::body(
            feet + dir * REACH + Vec3::Z * EPS,
            PLAYER_HALF,
            PLAYER_HEIGHT,
        );
        self.grid.near(&body, &mut self.scratch);
        self.scratch
            .iter()
            .map(|&i| self.blocks[i as usize])
            .filter(|b| b.overlaps(&body))
            .filter_map(|b| wall_of(feet, &b))
            .filter(|w| dir.dot(-w.normal) > 0.5)
            .collect()
    }

    /// `dir` 쪽으로 손이 닿는 벽 — `(상자, 바깥쪽)`.
    pub(super) fn faces(&mut self, dir: Vec3) -> Vec<(Aabb, Vec3)> {
        let walls = self.walls(dir);
        walls.into_iter().map(|w| (w.block, w.normal)).collect()
    }

    /// 그 자리에 (선) 몸이 들어가나.
    pub(super) fn fits(&mut self, feet: Vec3) -> bool {
        let body = Aabb::body(feet, PLAYER_HALF, PLAYER_HEIGHT);
        self.grid.near(&body, &mut self.scratch);
        let blocks = &self.blocks;
        self.scratch
            .iter()
            .all(|&i| !blocks[i as usize].overlaps(&body))
            && self
                .place
                .floor(feet.x, feet.y)
                .is_none_or(|h| h <= feet.z + 0.05)
    }

    /// 앞쪽에서 올라설 수 있는 난간 — 낮은 것부터.
    pub(super) fn find_ledge(&mut self, ahead: Vec3, limit: f32) -> Option<(Vec3, Vec3)> {
        let feet = self.player.pos;
        let mut walls = self.walls(ahead);
        walls.sort_by(|a, b| a.block.max.z.total_cmp(&b.block.max.z));
        for w in walls {
            let top = w.block.max.z + EPS * 2.0;
            if !(STEP_HEIGHT..=limit).contains(&(top - feet.z)) {
                continue;
            }
            // 면에서 조금 안쪽, 옆으로는 상자 위에 몸이 걸치게
            let mut to = feet.clamp(w.block.min, w.block.max);
            to = to - w.normal * to.dot(w.normal) + w.normal * (w.plane - 0.25);
            // 얇은 난간은 그 가운데
            if w.block.size().dot(w.normal.abs()) < 0.5 {
                let c = w.block.center();
                to = to - w.normal * to.dot(w.normal) + w.normal * c.dot(w.normal);
            }
            to.z = top;
            let above = Vec3::new(feet.x, feet.y, top);
            if self.fits(to) && self.fits(above) {
                return Some((to, w.normal));
            }
        }
        None
    }

    /// 난간 오르기 — 하는 중이면 이어 가고, 할 수 있으면 시작한다. `true` 면 이번 tick 의 이동은 끝.
    pub(super) fn step_mantle(&mut self, dt: f32, c: &Controls) -> bool {
        let p = &mut self.player;
        if let Some(mut m) = p.parkour.mantle {
            m.time += dt;
            let k = m.progress();
            let smooth = |a: f32, b: f32| {
                let t = ((k - a) / (b - a)).clamp(0.0, 1.0);
                t * t * (3.0 - 2.0 * t)
            };
            // 먼저 끌어올리고, 다 오를 즈음 앞으로 넘어간다
            let mut pos = m.from.lerp(m.to, smooth(0.45, 1.0));
            pos.z = m.from.z + (m.to.z - m.from.z) * smooth(0.0, 0.7);
            p.pos = pos;
            p.parkour.mantle = Some(m);
            if k >= 1.0 {
                p.pos = m.to;
                p.on_ground = true;
                p.vel = -m.normal * p.speed * c.walk.x.clamp(0.0, 1.0);
                p.parkour.mantle = None;
            }
            return true;
        }
        if p.on_ground
            || p.parkour.hang.is_some()
            || p.health <= 0
            || p.grapple.is_some()
            || p.dodge > 0.0
            || p.moves.mantle_height <= 0.0
            || c.walk.x < 0.3
            || self.time - p.parkour.kicked_at < KICK_LOCK
        {
            return false;
        }
        let (sy, cy) = p.yaw.sin_cos();
        // 벽을 타는 중에는 튀어나온 갓돌에 머리가 걸려도 손이 닿게
        let limit = p.moves.mantle_height
            + if p.parkour.hold == Some(Hold::Climb) {
                CLIMB_REACH
            } else {
                0.0
            };
        let Some((to, normal)) = self.find_ledge(Vec3::new(cy, sy, 0.0), limit) else {
            return false;
        };
        self.begin_mantle(to, normal);
        true
    }

    /// `to` 로 올라서기 시작한다.
    pub(super) fn begin_mantle(&mut self, to: Vec3, normal: Vec3) {
        let p = &mut self.player;
        let rise = to.z - p.pos.z;
        p.vel = Vec3::ZERO;
        p.hovering = false;
        p.parkour.hold = None;
        p.parkour.mantle = Some(Mantle {
            from: p.pos,
            to,
            time: 0.0,
            total: if rise <= VAULT_HEIGHT {
                0.28
            } else {
                0.4 + 0.12 * (rise - VAULT_HEIGHT)
            },
            normal,
        });
        self.sound(if rise <= VAULT_HEIGHT {
            super::SoundEvent::ParkourVault
        } else {
            super::SoundEvent::ParkourMantle
        });
    }

    /// 벽 차기 — 찼으면 `true` (그 점프 입력은 다 쓴 것).
    pub(super) fn step_wall_kick(&mut self, c: &Controls) -> bool {
        let now = self.time;
        let p = &mut self.player;
        let near = p.parkour.hold.is_some() || now - p.parkour.left_at < KICK_GRACE;
        if !c.jump_pressed || p.on_ground || !near || p.jump <= 0.0 || p.grapple.is_some() {
            return false;
        }
        let n = p.parkour.normal;
        // 벽을 따라가던 속도는 지키고, 벽에서 밀어낸다
        p.vel = p.vel - n * p.vel.dot(n) + n * KICK_AWAY;
        p.vel.z = p.jump;
        p.parkour.hold = None;
        p.parkour.left_at = f32::NEG_INFINITY;
        p.parkour.kicked_at = now;
        self.sound(super::SoundEvent::ParkourWallKick);
        true
    }

    /// 벽 오르기·달리기 — 속도를 정한 뒤, 몸을 옮기기 전에.
    pub(super) fn step_hold(&mut self, dt: f32, c: &Controls) {
        let now = self.time;
        let (sy, cy) = self.player.yaw.sin_cos();
        let fwd = Vec3::new(cy, sy, 0.0);
        let left = Vec3::new(-sy, cy, 0.0);

        let grip = self.perks.grip.1;
        let p = &mut self.player;
        if p.on_ground {
            p.parkour.climb_left = p.moves.climb_height;
            p.parkour.grip_left = grip;
            p.parkour.last_run = None;
        }
        let was = p.parkour.hold;
        let free = !p.on_ground
            && p.health > 0
            && p.grapple.is_none()
            && p.dodge <= 0.0
            && c.walk.x > 0.3
            && now - p.parkour.kicked_at >= KICK_LOCK;
        let feet = p.pos;
        let vel = p.vel;
        let run_seconds = p.moves.wall_run_seconds;
        let can_climb = free
            && c.jump
            && p.moves.climb_height > 0.0
            && (p.parkour.climb_left > 0.0 || p.parkour.grip_left > 0.0)
            // 뛰어오르는 힘이 남아 있으면 그대로, 많이 떨어지고 있으면 잡지 못한다
            && (-5.0..=CLIMB_SPEED).contains(&vel.z);
        let running = matches!(was, Some(Hold::Run { .. }));
        let can_run = free
            && c.sprint
            && run_seconds > 0.0
            && vel.z > -7.0
            && (!running || p.parkour.run_left > 0.0);
        let last_run = p.parkour.last_run;
        let run_normal = p.parkour.normal;

        let mut hold: Option<(Hold, Wall)> = None;
        if can_climb {
            hold = self
                .walls(fwd)
                .into_iter()
                // 몸통을 받칠 만큼 높고 넓은 면만 — 기둥·나무는 못 오른다
                .find(|w| {
                    fwd.dot(-w.normal) > 0.75
                        && w.block.max.z > feet.z + 1.2
                        && w.block.min.z < feet.z + 0.8
                        && w.block.size().dot(w.normal.cross(Vec3::Z).abs()) >= 0.8
                })
                .map(|w| (Hold::Climb, w));
        }
        if hold.is_none() && can_run {
            for (side, is_left) in [(left, true), (-left, false)] {
                let found = self.walls(side).into_iter().find(|w| {
                    let along = vel - w.normal * vel.dot(w.normal);
                    let same = |(n, plane): (Vec3, f32)| {
                        n.dot(w.normal) > 0.9 && (plane - w.plane).abs() < 0.3
                    };
                    let allowed = if running {
                        run_normal.dot(w.normal) > 0.9
                    } else {
                        !last_run.is_some_and(same)
                    };
                    allowed
                        && along.truncate().length() >= RUN_MIN_SPEED
                        && w.block.max.z > feet.z + 1.4
                        && w.block.min.z < feet.z + 0.5
                        && w.block.size().dot(w.normal.cross(Vec3::Z).abs()) >= 2.0
                });
                if let Some(w) = found {
                    hold = Some((Hold::Run { left: is_left }, w));
                    break;
                }
            }
        }

        let mut climbed_now = false;
        let p = &mut self.player;
        let k = &mut p.parkour;
        if let Some((kind, w)) = hold {
            if was != Some(kind) {
                k.held_at = now;
                k.run_left = run_seconds;
                if kind == Hold::Climb {
                    climbed_now = true;
                }
            }
            k.normal = w.normal;
            p.hovering = false;
            match kind {
                Hold::Climb => {
                    let step = (CLIMB_SPEED * dt).min(k.climb_left);
                    k.climb_left -= step;
                    if step <= 0.0 {
                        k.grip_left -= dt;
                    }
                    let side = if grip > 0.0 { GRIP_SIDE } else { CLIMB_SIDE };
                    p.vel = left * (c.walk.y * side) - w.normal * 0.5;
                    p.vel.z = step / dt;
                }
                Hold::Run { .. } => {
                    k.last_run = Some((w.normal, w.plane));
                    k.run_left -= dt;
                    let done = 1.0 - (k.run_left / run_seconds).clamp(0.0, 1.0);
                    let along = fwd - w.normal * fwd.dot(w.normal);
                    let speed = p.moves.sprint_speed.max(p.speed);
                    p.vel = along.normalize_or(fwd) * speed - w.normal * 0.5;
                    // 살짝 떠올랐다가 내려오는 호. 뛰어오르던 힘이 더 크면 그것부터 쓴다
                    p.vel.z = vel.z.max(1.8 * (1.0 - 2.0 * done));
                }
            }
        } else if was.is_some() {
            k.left_at = now;
        }
        k.hold = hold.map(|(kind, _)| kind);
        if climbed_now {
            self.sound(super::SoundEvent::ParkourWallClimb);
        }
    }

    /// 고개 기울기 — 벽 달리기 중 벽 반대쪽으로.
    pub(super) fn step_lean(&mut self, dt: f32) {
        self.player.parkour.prev_roll = self.player.parkour.roll;
        let target = match self.player.parkour.hold {
            Some(Hold::Run { left: true }) => LEAN,
            Some(Hold::Run { left: false }) => -LEAN,
            _ if self.player.stance.slide > 0.0 => SLIDE_LEAN,
            _ => 0.0,
        };
        let k = &mut self.player.parkour;
        k.roll += (target - k.roll) * (dt * 10.0).min(1.0);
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
        spec.blocks = std::iter::once(&([0.0, 0.0, -0.5], [80.0, 80.0, 1.0]))
            .chain(blocks)
            .map(|&(center, size)| BlockSpec {
                center,
                size,
                color: [0.5; 3],
                texture: String::new(),
            })
            .collect();
        spec.player.spawn = [0.0, 0.0, 0.0];
        spec.player.yaw_deg = 0.0;
        spec.player.moves.hover_seconds = 0.0;
        let mut w = World::from_spec(&spec, 1);
        for _ in 0..5 {
            w.step(DT, &Controls::default());
        }
        w
    }

    const RUN: Controls = Controls {
        skill: false,
        pick_skill: false,
        tool: false,
        walk: Vec2::new(1.0, 0.0),
        jump: true,
        fire: false,
        turn: Vec2::ZERO,
        select: None,
        reload: false,
        aim: false,
        jump_pressed: false,
        sprint: true,
        dodge: false,
        grapple: false,
        crouch: false,
    };

    /// 앞으로 가며 점프를 누르고 있을 때 닿는 가장 높은 발 높이와 끝난 자리.
    fn reach(w: &mut World, ticks: usize, c: &Controls) -> f32 {
        let mut top = 0.0f32;
        for _ in 0..ticks {
            w.step(DT, c);
            top = top.max(w.player.pos.z);
        }
        top
    }

    #[test]
    fn a_ledge_in_reach_is_climbed_and_a_taller_wall_needs_wall_climbing() {
        // 2.4m — 점프만으로는 못 오르는 높이
        let wall = |h: f32| [([6.0, 0.0, h * 0.5], [4.0, 10.0, h])];
        let mut w = world(&wall(2.4));
        let mut stood = false;
        for _ in 0..80 {
            w.step(DT, &RUN);
            stood |= w.player.on_ground && w.player.pos.z >= 2.39;
        }
        assert!(stood, "올라섰다");

        let mut w = world(&wall(2.4));
        w.player.moves.mantle_height = 0.0;
        w.player.moves.climb_height = 0.0;
        assert!(reach(&mut w, 80, &RUN) < 1.2, "능력이 없으면 못 오른다");

        // 4.5m — 벽을 타고 올라 난간을 잡는다
        let mut w = world(&wall(4.5));
        let (mut climbed, mut stood) = (false, false);
        for _ in 0..150 {
            w.step(DT, &RUN);
            climbed |= w.player.parkour.hold == Some(Hold::Climb);
            stood |= w.player.on_ground && w.player.pos.z >= 4.49;
        }
        assert!(climbed && stood, "{climbed} {stood}");

        // 3m 벽에 튀어나온 갓돌 — 머리가 걸려도 잡고 올라선다
        let mut w = world(&[
            ([6.0, 0.0, 1.5], [1.0, 10.0, 3.0]),
            ([5.4, 0.0, 2.8], [0.3, 10.0, 0.4]),
        ]);
        let mut stood = false;
        for _ in 0..120 {
            w.step(DT, &RUN);
            stood |= w.player.on_ground && w.player.pos.z >= 2.99;
        }
        assert!(stood, "갓돌");

        // 12m — 힘이 다하면 떨어진다
        let mut w = world(&wall(12.0));
        let top = reach(&mut w, 400, &RUN);
        assert!((2.0..5.0).contains(&top), "{top}");
    }

    #[test]
    fn a_low_rail_is_vaulted_but_not_when_looking_away_or_without_room() {
        let mut w = world(&[([4.0, 0.0, 0.5], [0.3, 10.0, 1.0])]);
        let mut vaulted = false;
        for _ in 0..90 {
            w.step(DT, &RUN);
            vaulted |= w.player.parkour.mantle.is_some_and(|m| m.is_vault());
        }
        assert!(vaulted && w.player.pos.x > 5.0, "{}", w.player.pos);

        // 위가 막힌 턱 — 끼지 않는다
        let mut w = world(&[
            ([6.0, 0.0, 1.0], [4.0, 10.0, 2.0]),
            ([6.0, 0.0, 3.5], [4.0, 10.0, 2.0]),
        ]);
        for _ in 0..120 {
            w.step(DT, &RUN);
            assert!(w.player.parkour.mantle.is_none());
        }

        // 벽을 등지면 아무 일도 없다
        let mut w = world(&[([6.0, 0.0, 1.0], [4.0, 10.0, 2.0])]);
        w.player.pos.x = 3.5;
        w.player.yaw = std::f32::consts::PI;
        w.step(DT, &RUN);
        w.step(DT, &RUN);
        assert!(w.player.parkour.mantle.is_none());
    }

    /// 벽을 왼쪽에 두고 뛰어 벽 달리기를 시작한 월드.
    fn wall_running() -> World {
        let mut w = world(&[([20.0, 1.4, 3.0], [40.0, 1.0, 6.0])]);
        let go = Controls { jump: false, ..RUN };
        w.player.yaw = 0.12;
        for _ in 0..40 {
            w.step(DT, &go);
        }
        w.step(DT, &RUN);
        for _ in 0..12 {
            w.step(DT, &go);
        }
        w
    }

    #[test]
    fn a_wall_run_carries_further_than_a_jump_and_only_once_per_wall() {
        let go = Controls { jump: false, ..RUN };
        let mut w = wall_running();
        assert_eq!(w.player.parkour.hold, Some(Hold::Run { left: true }));
        // 뛴 뒤 13 tick 이 지났다. 그냥 뛰면 0.6초
        let (mut held, mut runs, mut was) = (13, 1, true);
        while !w.player.on_ground && held < 400 {
            w.step(DT, &go);
            let on = w.player.parkour.hold.is_some();
            runs += i32::from(on && !was);
            was = on;
            held += 1;
        }
        assert!(held as f32 * DT > w.player.moves.wall_run_seconds, "{held}");
        assert_eq!(runs, 1, "같은 벽을 이어서 다시 타지 않는다");
        assert!(w.player.parkour.roll.abs() < 0.15);
    }

    #[test]
    fn kicking_off_a_wall_pushes_away_and_keeps_the_air_jump() {
        let mut w = wall_running();
        let jumps = w.player.air_jumps;
        let y = w.player.pos.y;
        w.step(
            DT,
            &Controls {
                jump_pressed: true,
                ..RUN
            },
        );
        assert!(w.player.vel.z > 4.0 && w.player.vel.y < -3.0);
        for _ in 0..15 {
            w.step(DT, &Controls { jump: false, ..RUN });
        }
        assert!(w.player.pos.y < y - 0.5);
        assert_eq!(w.player.air_jumps, jumps);
    }

    #[test]
    fn hands_are_busy_while_climbing_but_not_on_a_wall_run() {
        let fire = Controls { fire: true, ..RUN };
        let mut w = world(&[([6.0, 0.0, 6.0], [4.0, 10.0, 12.0])]);
        w.player.pos.x = 3.5;
        for _ in 0..60 {
            w.step(DT, &RUN);
            if w.player.parkour.hold == Some(Hold::Climb) {
                break;
            }
        }
        let ammo = w.player.ammo[0];
        w.step(DT, &fire);
        assert_eq!(
            (w.player.parkour.hold, w.player.ammo[0]),
            (Some(Hold::Climb), ammo)
        );

        let mut w = wall_running();
        w.step(
            DT,
            &Controls {
                jump: false,
                ..fire
            },
        );
        assert!(w.player.ammo[0] < ammo);
    }
}
