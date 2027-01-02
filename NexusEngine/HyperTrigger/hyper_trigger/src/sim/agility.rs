//! 기동전 특전이 싸움에 하는 일 — 회피와 그래플과 치명타. 값은 [`super::perks::Perks`], 찍는 규칙은 `traits.rs`.
//!
//! | 때 | 자리 | 특전 |
//! |---|---|---|
//! | 적의 공격이 빗나가는가 | [`World::evading`] | 회피 강화 |
//! | 회피로 공격을 흘림 | [`World::slipped`] | 종이 한 장 |
//! | 내 탄이 맞음 | [`World::crit_chance`] · [`World::crit_power`] | 치명타 확률, 진짜 쎄게 때린다 |
//! | 내가 준 피해 | [`cull`] | 처형 |
//! | 공중에서 속도가 바뀜 | [`Coast::keep`] | 관성 |
//! | 센 적의 약점을 맞힘 | [`World::found_weakness`] · [`World::sharp`] | 약점 발견 |
//! | 움직임 · 쏘기 | [`World::count_steps`] · [`World::spend_steps`] | 적립식 발걸음 |
//! | 적의 머리 위로 떨어짐 | [`World::step_stomp`] | 밟고 가기 |
//! | 그래플에서 놓임 | [`World::posing`] | 폼잡기 |
//! | 갈고리가 적에게 걸림 | [`World::hooked`] · [`World::step_hook`] | 갈고리 사냥 |
//!
//! 치명타는 약점(머리) 명중과 같다 — 확률은 몸에 맞은 탄을 약점 명중으로 친다.
//! 수치만 바꾸는 것(이동속도 · 점프팩 · 그래플 · 벽 붙기)은 `Perks::moves` 와 그 능력의 코드에 있다.

use super::{DODGE_TIME, Enemy, World, move_body};
use nexus_core::{Vec2, Vec3};

/// 작은 적을 끌어오는 빠르기 (m/s), 놓는 거리 (m), 가장 오래 끄는 시간 (초).
const REEL_SPEED: f32 = 20.0;
const REEL_STOP: f32 = 2.2;
const REEL_TIME: f32 = 2.5;
/// 큰 적의 약점을 다시 열 수 있을 때까지 (초).
const BARE_WAIT: f32 = 8.0;
/// 「밟고 가기」 — 뛰어오르는 세기 (점프의 배)와 같은 적을 다시 기절시킬 수 있을 때까지 (초).
const STOMP_JUMP: f32 = 1.1;
const STOMP_WAIT: f32 = 3.0;
/// 「약점 발견」 — 약점을 표시하는 거리 (m).
const WEAK_SIGHT: f32 = 60.0;

/// 싸우는 동안 변하는 것 — 시각은 월드 시간.
#[derive(Clone, Debug, Default)]
pub(super) struct Agility {
    /// 회피의 무적이 끝나는 시각.
    evade_until: f32,
    /// 이번 회피로 이미 하나를 흘렸다.
    slipped: bool,
    pub(super) coast: Coast,
    hook: Option<Hook>,
    bare_ready: f32,
    /// 「약점 발견」 이 끝나는 시각.
    sharp_until: f32,
    /// 쌓인 걸음 (m).
    steps: f32,
    /// 마지막으로 밟은 적과 다시 기절시킬 수 있는 시각.
    stomped: Option<(usize, f32)>,
    /// 마지막으로 그래플에 끌려가던 시각.
    towed_at: Option<f32>,
}

/// 「관성」 — 그래플에 끌려간 뒤 땅을 밟을 때까지.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Coast(pub(super) bool);

impl Coast {
    /// 공중에서 `before` 가 `after` 로 바뀔 때 잃는 빠르기의 `share` 만큼을 되찾는다. 뒤로 버티면 그대로 줄어든다.
    pub(super) fn keep(self, before: Vec2, after: Vec2, wish: Vec2, share: f32) -> Vec2 {
        let lost = before.length() - after.length();
        if !self.0 || lost <= 0.0 || wish.dot(before) < 0.0 {
            return after;
        }
        after.normalize_or_zero() * (after.length() + lost * share)
    }
}

/// 적에게 걸린 갈고리.
#[derive(Clone, Copy, Debug)]
struct Hook {
    enemy: usize,
    /// 걸린 자리 — 적의 발에서.
    offset: Vec3,
    /// 끌려오는 작은 적인가.
    small: bool,
    /// 박힌 뒤 지난 시간 (초).
    time: f32,
}

/// 「처형」 — 잃은 체력에 비례해 늘어나는 피해 (배). 보스는 `cap` 까지.
pub(super) fn cull(e: &Enemy, (share, cap): (f32, f32)) -> f32 {
    let more = (1.0 - e.health_ratio()) * share;
    1.0 + if e.boss() { more.min(cap) } else { more }
}

impl Agility {
    /// `until` 까지 이어지는 공격도 이미 흘린 것으로 친다.
    pub(super) fn cover(&mut self, until: f32) {
        self.evade_until = self.evade_until.max(until);
        self.slipped = true;
    }
}

impl World {
    /// 회피로 적의 공격이 빗나가는 동안인가.
    pub(super) fn evading(&self) -> bool {
        self.dodging() || self.jet_guards()
    }

    /// 회피 동작이나 그 무적으로 흘리는 동안인가.
    fn dodging(&self) -> bool {
        self.player.dodge > 0.0 || self.time < self.agility.evade_until
    }

    /// `seconds` 동안 회피처럼 공격을 흘린다.
    pub(super) fn shield_dodge(&mut self, seconds: f32) {
        let until = self.time + seconds;
        self.agility.evade_until = self.agility.evade_until.max(until);
        self.agility.slipped = false;
        self.agility.coast.0 = false;
    }

    /// 회피를 시작했다 ([`World::dodged`]).
    pub(super) fn begin_evade(&mut self) {
        self.agility.evade_until = self.time + DODGE_TIME + self.perks.evade + self.boost().evade;
        self.agility.slipped = false;
        self.agility.coast.0 = false;
    }

    /// 맞을 공격을 회피로 흘렸다 — 회피 한 번에 한 번만 친다.
    pub(super) fn slipped(&mut self) {
        if !self.dodging() {
            self.jet_slip();
            return;
        }
        if std::mem::replace(&mut self.agility.slipped, true) {
            return;
        }
        self.skill_event(super::actives::Event::Slipped);
        if self.perks.paper > 0.0 {
            let p = &mut self.player;
            let back = p.moves.dodge_cooldown * self.perks.paper;
            p.dodge_cooldown = (p.dodge_cooldown - back).max(0.0);
        }
    }

    /// 지금 쓸 수 있는 회피 횟수와 최대.
    ///
    /// `Player::dodge_cooldown` 은 쓴 만큼 쌓이고 시간이 흐르면 줄어드는 하나의 값이다.
    #[must_use]
    pub fn dodges(&self) -> (u32, u32) {
        let most = 1 + self.perks.dodges as u32;
        let wait = self.player.moves.dodge_cooldown;
        if wait <= 0.0 {
            return (most, most);
        }
        let used = (self.player.dodge_cooldown / wait - 1e-3).ceil().max(0.0) as u32;
        (most.saturating_sub(used), most)
    }

    /// 몸에 맞은 탄이 약점 명중이 될 확률.
    pub(super) fn crit_chance(&self) -> f32 {
        let pose = if self.posing() {
            self.perks.pose.0
        } else {
            0.0
        };
        self.perks.crit + self.boost().crit + self.sharp().1 + pose
    }

    /// 치명타가 더 아픈 비율.
    pub(super) fn crit_power(&self) -> f32 {
        let p = &self.player;
        let heavy = if !p.on_ground || p.grapple.is_some() {
            self.perks.heavy_blow
        } else {
            0.0
        };
        // 「폼잡기」 — 100% 를 넘은 확률은 피해로
        let over = if self.posing() {
            (self.crit_chance() - 1.0).clamp(0.0, self.perks.pose.2)
        } else {
            0.0
        };
        heavy + self.boost().crit_power + over
    }

    /// 그래플에서 놓인 지 얼마 안 됐는가 — 갈고리가 박혀 끌려간 것만 친다.
    fn posing(&self) -> bool {
        let since = self.agility.towed_at.map(|at| self.time - at);
        self.player.grapple.is_none() && since.is_some_and(|t| t < self.perks.pose.1)
    }

    /// 센 적의 약점을 맞혔다.
    pub(super) fn found_weakness(&mut self) {
        if self.perks.weakness.0 > 0.0 {
            self.agility.sharp_until = self.time + self.perks.weakness.0;
        }
    }

    /// 약점을 맞힌 뒤의 장전 · 연사와 치명타 확률 (더하는 비율).
    pub(super) fn sharp(&self) -> (f32, f32) {
        if self.time < self.agility.sharp_until {
            (self.perks.weakness.1, self.perks.weakness.2)
        } else {
            (0.0, 0.0)
        }
    }

    /// 움직인 거리를 쌓는다. 그래플에 끌려간 시각도 여기서 잰다.
    pub(super) fn count_steps(&mut self) {
        let p = &self.player;
        if p.grapple.is_some() && p.grapple_fly <= 0.0 {
            self.agility.towed_at = Some(self.time);
        }
        let moved = (p.pos - p.prev_pos).truncate().length();
        self.agility.steps = (self.agility.steps + moved).min(self.perks.steps.0);
    }

    /// 쌓인 걸음의 비율 — 특전이 없으면 `None`.
    #[must_use]
    pub fn stored_steps(&self) -> Option<f32> {
        let full = self.perks.steps.0;
        (full > 0.0).then(|| self.agility.steps / full)
    }

    /// 쌓인 걸음을 모두 쓴다 — 더해지는 피해 비율과, 반드시 치명타인가.
    pub(super) fn spend_steps(&mut self) -> (f32, bool) {
        let share = self.stored_steps().unwrap_or(0.0);
        self.agility.steps = 0.0;
        (share * self.perks.steps.1, share >= 0.999)
    }

    /// 떨어지며 적의 머리를 밟으면 뛰어오르고 그 적은 기절한다. 보스는 느려진다.
    pub(super) fn step_stomp(&mut self) {
        let p = &self.player;
        let falling = !p.on_ground && !p.hovering && p.grapple.is_none() && p.vel.z < -1.0;
        if self.perks.stomp <= 0.0 || !falling || p.jump <= 0.0 {
            return;
        }
        let (was, at, now) = (p.prev_pos.z, p.pos, self.time);
        let under = self.enemies.iter().position(|e| {
            let top = e.pos.z + e.height;
            let reach = e.half() + super::PLAYER_HALF;
            e.alive()
                && was >= top - 0.1
                && at.z <= top + 0.1
                && (at - e.pos).truncate().abs().max_element() <= reach
        });
        let Some(i) = under else { return };
        let p = &mut self.player;
        p.vel.z = p.jump * STOMP_JUMP;
        p.air_jumps = p.moves.air_jumps;
        p.jumped_at = now;
        self.forget_fall();
        self.sound(super::SoundEvent::Nest("stomp"));
        self.add_impact(at, Vec3::Z, super::shots::ImpactKind::Enemy);
        let rested = self
            .agility
            .stomped
            .is_none_or(|(k, until)| k != i || now >= until);
        if rested {
            self.agility.stomped = Some((i, now + STOMP_WAIT));
            self.enemies[i].daze(now + self.perks.stomp);
        }
    }

    /// 약점을 표시할 적의 머리 — 센 적 가운데 보이는 것.
    #[must_use]
    pub fn weak_spots(&self) -> Vec<Vec3> {
        if self.perks.weakness.0 <= 0.0 || self.place.peaceful {
            return Vec::new();
        }
        let eye = self.player.eye();
        (self.enemies.iter())
            .filter(|e| e.alive() && e.big() && !e.turned(self.time))
            .map(|e| e.head().center())
            .filter(|at| at.distance(eye) <= WEAK_SIGHT && self.clear_line(eye, *at))
            .collect()
    }

    /// 달리는 중 — 달리기 · 슬라이딩 · 벽 달리기.
    pub(super) fn rushing(&self) -> bool {
        let p = &self.player;
        let on_wall = matches!(p.parkour.hold, Some(super::parkour::Hold::Run { .. }));
        p.sprint > 0.5 || p.stance.slide > 0.0 || on_wall
    }

    /// 벽에 막힌 쪽의 속도를 버린다 — 관성으로 벽에 붙어 있지 않게.
    pub(super) fn step_coast(&mut self, dt: f32) {
        let p = &mut self.player;
        if !self.agility.coast.0 || p.grapple.is_some() {
            return;
        }
        let real = (p.pos - p.prev_pos) / dt.max(1e-6);
        if real.x.abs() < p.vel.x.abs() * 0.5 {
            p.vel.x = real.x;
        }
        if real.y.abs() < p.vel.y.abs() * 0.5 {
            p.vel.y = real.y;
        }
    }

    /// 갈고리를 쏘았다 — `who` 는 맞은 적.
    pub(super) fn hooked(&mut self, who: Option<usize>, anchor: Vec3) {
        self.agility.hook = who.filter(|_| self.perks.hook.0 > 0.0).map(|i| {
            let e = &self.enemies[i];
            Hook {
                enemy: i,
                offset: anchor - e.pos,
                small: !e.big(),
                time: 0.0,
            }
        });
    }

    /// 내가 끌려가는 대신 적을 끌어오는 중인가.
    pub(super) fn reeling(&self) -> bool {
        self.player.grapple.is_some() && self.agility.hook.is_some_and(|h| h.small)
    }

    /// `i` 번 적이 갈고리에 끌려오는 중인가.
    #[must_use]
    pub fn dragged(&self, i: usize) -> bool {
        self.player.grapple_fly <= 0.0
            && self.reeling()
            && self.agility.hook.is_some_and(|h| h.enemy == i)
    }

    /// 걸린 적을 따라가고, 박히면 작은 적은 끌어오고 큰 적은 약점을 연다.
    pub(super) fn step_hook(&mut self, dt: f32) {
        let Some(mut h) = self.agility.hook else {
            return;
        };
        let now = self.time;
        let caught = self.enemies.get(h.enemy).is_some_and(Enemy::alive);
        if self.player.grapple.is_none() || !caught {
            self.let_go();
            return;
        }
        let e = &mut self.enemies[h.enemy];
        self.player.grapple = Some(e.pos + h.offset);
        if self.player.grapple_fly > 0.0 {
            return; // 아직 날아가는 중
        }
        let first = h.time <= 0.0;
        h.time += dt;
        self.agility.hook = Some(h);
        let (daze, bare) = self.perks.hook;
        if first && !e.alert {
            e.alert = true;
            e.alerted_at = now;
        }
        if !h.small {
            if first && now >= self.agility.bare_ready {
                self.agility.bare_ready = now + BARE_WAIT;
                e.afflict.bare_until = now + bare;
                e.afflict.open_until = e.afflict.open_until.max(now + bare);
                self.say(String::from("갈고리 사냥 — 약점이 열렸다"));
            }
            return;
        }
        e.daze(now + daze);
        let to = self.player.pos - e.pos;
        let d = to.length();
        let step = (REEL_SPEED * dt).min((d - REEL_STOP).max(0.0));
        // 끄는 동안은 떨어지지 않는다
        e.vel_z = 0.0;
        let (half, height) = (e.half(), e.height);
        let moved = move_body(
            &self.blocks,
            &self.grid,
            self.place.terrain.as_deref(),
            &mut self.scratch,
            e.pos,
            half,
            height,
            to.normalize_or_zero() * step,
            true,
        );
        let gone = moved.pos.distance(e.pos);
        e.pos = moved.pos;
        if d <= REEL_STOP + 0.1 || gone < step * 0.2 || h.time > REEL_TIME {
            self.let_go();
        }
    }

    /// 적에게 건 갈고리를 놓는다.
    fn let_go(&mut self) {
        self.agility.hook = None;
        if self.player.grapple.take().is_some() {
            self.player.grapple_released_at = self.time;
            self.sound(super::SoundEvent::GrappleRelease);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::firepower::tests::{hit, run, world};
    use super::super::parkour::Hold;
    use super::super::perks::Perks;
    use super::super::{Controls, State};
    use super::*;
    use crate::spec::{BlockSpec, GameSpec, ShotSpec};

    const DT: f32 = 1.0 / 60.0;
    const FAR: [f32; 3] = [20.0, 0.0, 0.0];

    fn forward() -> Controls {
        Controls {
            walk: Vec2::new(1.0, 0.0),
            ..Controls::default()
        }
    }

    fn dodge() -> Controls {
        Controls {
            dodge: true,
            ..Controls::default()
        }
    }

    fn wall(w: &mut World, center: [f32; 3], size: [f32; 3]) {
        w.add_block_for_test(&BlockSpec {
            center,
            size,
            ..GameSpec::starter().blocks[0].clone()
        });
    }

    /// 적 하나를 끌려올 만큼 가볍게.
    fn small(w: &mut World, i: usize) {
        w.enemies[i].health = 60;
        w.enemies[i].max_health = 60;
    }

    #[test]
    fn walking_and_running_get_faster_and_come_back() {
        let gone = |pace: f32, sprint: bool| {
            let perks = Perks {
                pace,
                ..Perks::default()
            };
            let mut w = world(perks, &[]);
            let c = Controls {
                sprint,
                ..forward()
            };
            run(&mut w, 60, c);
            let x = w.player.pos.x;
            run(&mut w, 60, c);
            w.player.pos.x - x
        };
        for sprint in [false, true] {
            let (slow, fast) = (gone(0.0, sprint), gone(0.15, sprint));
            assert!((fast / slow - 1.15).abs() < 0.01, "{slow} {fast}");
        }
        let mut w = world(Perks::default(), &[]);
        let speed = w.player.speed;
        for _ in 0..3 {
            w.set_perks(Perks {
                pace: 0.15,
                ..Perks::default()
            });
        }
        assert!(
            (w.player.speed - speed * 1.15).abs() < 1e-4,
            "겹치지 않는다"
        );
        w.set_perks(Perks::default());
        assert_eq!(w.player.speed, speed);
    }

    #[test]
    fn the_jump_pack_holds_more_and_fills_faster() {
        let filled = |hover: f32, refuel: f32| {
            let perks = Perks {
                hover,
                refuel,
                ..Perks::default()
            };
            let mut w = world(perks, &[]);
            w.player.hover_fuel = 0.0;
            run(&mut w, 15, Controls::default());
            (w.player.hover_fuel, w.player.moves.hover_seconds)
        };
        let (base, full) = filled(0.0, 0.0);
        assert!((filled(0.0, 1.0).0 - base * 2.0).abs() < 1e-3);
        assert!((filled(0.6, 0.0).1 - full * 1.6).abs() < 1e-4);
    }

    #[test]
    fn the_grapple_pulls_faster_and_reaches_further() {
        let top = |reel: f32| {
            let perks = Perks {
                reel,
                rope: 40.0,
                ..Perks::default()
            };
            let mut w = world(perks, &[]);
            wall(&mut w, [62.0, 0.0, 5.0], [1.0, 20.0, 30.0]);
            let shoot = Controls {
                grapple: true,
                ..Controls::default()
            };
            run(&mut w, 1, shoot);
            assert!(w.player.grapple.is_some(), "사거리");
            let mut best = 0.0_f32;
            for _ in 0..140 {
                run(&mut w, 1, Controls::default());
                best = best.max(w.player.vel.length());
            }
            best
        };
        let ratio = top(0.3) / top(0.0);
        assert!((1.2..1.4).contains(&ratio), "{ratio}");
    }

    #[test]
    fn extra_dodges_are_spent_and_refilled_one_by_one() {
        let perks = Perks {
            dodges: 1.0,
            ..Perks::default()
        };
        let mut w = world(perks, &[]);
        let wait = w.player.moves.dodge_cooldown;
        assert_eq!(w.dodges(), (2, 2));
        run(&mut w, 1, dodge());
        assert_eq!(w.dodges(), (1, 2));
        run(&mut w, 15, Controls::default());
        run(&mut w, 1, dodge());
        assert!(w.player.dodge > 0.0);
        assert_eq!(w.dodges(), (0, 2));
        run(&mut w, 15, Controls::default());
        run(&mut w, 1, dodge());
        assert!(w.player.dodge <= 0.0, "다 썼다");
        run(&mut w, (wait / DT) as u32, Controls::default());
        assert_eq!(w.dodges(), (1, 2));
        // 되돌리면 한 번으로
        w.set_perks(Perks::default());
        assert!(w.player.dodge_cooldown <= wait);
        assert_eq!(w.dodges().1, 1);
    }

    #[test]
    fn a_dodge_slips_attacks_a_little_longer() {
        for (evade, safe) in [(0.0, false), (0.15, true)] {
            let perks = Perks {
                evade,
                ..Perks::default()
            };
            let mut w = world(perks, &[]);
            run(&mut w, 1, dodge());
            assert_eq!(w.cues()[0].0, crate::sim::cues::Cue::Dash);
            while w.player.dodge > 0.0 {
                assert!(w.evading());
                run(&mut w, 1, Controls::default());
            }
            run(&mut w, 3, Controls::default());
            assert_eq!(w.evading(), safe);
            run(&mut w, 10, Controls::default());
            assert!(!w.evading());
        }
    }

    #[test]
    fn slipping_an_attack_gives_the_dodge_back_once() {
        for (paper, ready) in [(0.0, 0), (1.0, 1)] {
            let perks = Perks {
                paper,
                ..Perks::default()
            };
            let mut w = world(perks, &[FAR]);
            run(&mut w, 1, dodge());
            assert_eq!(w.dodges().0, 0);
            // 뒤로 미끄러지는 몸 안으로 날아드는 탄 둘
            let shot = ShotSpec {
                speed: 60.0,
                ..ShotSpec::hitscan()
            };
            let at = w.player.pos + Vec3::new(1.5, 0.0, 1.0);
            for _ in 0..2 {
                w.launch((at, at), Vec3::NEG_X, &shot, (20, 30.0), Some(0), None);
            }
            run(&mut w, 5, Controls::default());
            assert_eq!(w.player.health, w.player.max_health);
            assert_eq!(w.dodges().0, ready);
            if ready == 1 {
                run(&mut w, 12, Controls::default());
                run(&mut w, 1, dodge());
                assert!(w.player.dodge > 0.0, "바로 다시");
                assert_eq!(w.dodges().0, 0, "흘린 것이 없으면 돌아오지 않는다");
            }
        }
    }

    #[test]
    fn body_shots_become_weak_point_hits_by_chance() {
        let took = |perks: Perks| {
            let mut w = world(perks, &[FAR]);
            hit(&mut w, 0, 1, 100.0);
            400 - w.enemies[0].health
        };
        let crit = |crit: f32| Perks {
            crit,
            ..Perks::default()
        };
        assert_eq!((took(crit(0.0)), took(crit(1.0))), (100, 150));
        // 확률대로
        let mut w = world(crit(0.15), &[FAR]);
        let mut n = 0;
        for _ in 0..2000 {
            w.enemies[0].health = 400;
            hit(&mut w, 0, 1, 10.0);
            n += i32::from(w.enemies[0].health == 385);
        }
        assert!((230..370).contains(&n), "{n}");
        // 방패에 막힌 탄은 치명타가 아니다
        let mut w = world(crit(1.0), &[FAR]);
        w.enemies[0].guard = 0.5;
        w.enemies[0].yaw = std::f32::consts::PI;
        hit(&mut w, 0, 1, 100.0);
        assert_eq!(w.enemies[0].health, 350);
    }

    #[test]
    fn weak_point_hits_are_heavier_off_the_ground() {
        let perks = Perks {
            crit: 1.0,
            heavy_blow: 0.5,
            ..Perks::default()
        };
        for (on_ground, took) in [(true, 150), (false, 225)] {
            let mut w = world(perks, &[FAR]);
            w.player.on_ground = on_ground;
            hit(&mut w, 0, 1, 100.0);
            assert_eq!(400 - w.enemies[0].health, took);
        }
        let mut w = world(Perks { crit: 0.0, ..perks }, &[FAR]);
        w.player.on_ground = false;
        hit(&mut w, 0, 1, 100.0);
        assert_eq!(w.enemies[0].health, 300, "몸에 맞은 탄은 그대로");
    }

    #[test]
    fn wounded_enemies_take_more_but_a_boss_only_a_little() {
        let perks = Perks {
            cull: (0.5, 0.15),
            ..Perks::default()
        };
        let took = |max: i32, left: i32| {
            let mut w = world(perks, &[FAR]);
            w.enemies[0].max_health = max;
            w.enemies[0].health = left;
            hit(&mut w, 0, 1, 40.0);
            left - w.enemies[0].health
        };
        assert_eq!(took(400, 400), 40);
        assert_eq!(took(400, 200), 50);
        assert_eq!(took(1000, 900), 42);
        assert_eq!(took(1000, 100), 46);
    }

    #[test]
    fn inertia_keeps_the_grapple_speed_until_landing() {
        let after = |inertia: f32, walk: f32| {
            let perks = Perks {
                inertia,
                ..Perks::default()
            };
            let mut w = world(perks, &[]);
            w.player.pos.z = 30.0;
            w.player.on_ground = false;
            w.player.vel = Vec3::new(20.0, 0.0, 0.0);
            w.agility.coast.0 = true;
            let c = Controls {
                walk: Vec2::new(walk, 0.0),
                ..Controls::default()
            };
            run(&mut w, 40, c);
            w.player.vel.x
        };
        assert!(after(0.0, 0.0) < 3.0);
        assert!((after(1.0, 0.0) - 20.0).abs() < 0.1);
        assert!((after(1.0, 1.0) - 20.0).abs() < 0.1);
        let half = after(0.5, 0.0);
        assert!(half > 4.0 && half < 15.0, "{half}");
        assert!(after(1.0, -1.0) < 3.0, "뒤로 버티면 멈춘다");
    }

    /// 진짜 그래플로 — 끌려간 뒤에 놓으면 이어지고, 벽에 막히거나 땅을 밟으면 끝난다.
    #[test]
    fn inertia_starts_with_a_real_pull_and_stops_at_walls_and_ground() {
        let perks = Perks {
            inertia: 1.0,
            ..Perks::default()
        };
        let mut w = world(perks, &[]);
        wall(&mut w, [30.0, 0.0, 10.0], [1.0, 20.0, 30.0]);
        w.player.pitch = 0.5;
        let grapple = Controls {
            grapple: true,
            ..Controls::default()
        };
        run(&mut w, 1, grapple);
        run(&mut w, 45, Controls::default());
        assert!(w.agility.coast.0);
        run(&mut w, 1, grapple);
        let speed = w.player.vel.x;
        assert!(speed > 10.0, "{speed}");
        run(&mut w, 10, Controls::default());
        assert!((w.player.vel.x - speed).abs() < 0.5);
        run(&mut w, 60, Controls::default());
        assert!(w.player.vel.x.abs() < 0.5, "벽에 막혔다 {}", w.player.vel.x);
        run(&mut w, 240, Controls::default());
        assert!(w.player.on_ground && !w.agility.coast.0);
    }

    #[test]
    fn reloading_is_faster_only_while_running() {
        let perks = Perks {
            run_reload: 0.5,
            ..Perks::default()
        };
        let mut w = world(perks, &[]);
        assert_eq!(w.reload_pace(), 1.0);
        let c = Controls {
            sprint: true,
            ..forward()
        };
        run(&mut w, 30, c);
        assert_eq!(w.reload_pace(), 1.5);
        run(&mut w, 30, forward());
        assert_eq!(w.reload_pace(), 1.0);
        w.player.stance.slide = 5.0;
        assert_eq!(w.reload_pace(), 1.5);
        w.player.stance.slide = 0.0;
        w.player.parkour.hold = Some(Hold::Run { left: true });
        assert_eq!(w.reload_pace(), 1.5);
    }

    #[test]
    fn the_wall_can_be_held_after_climbing() {
        let climb = Controls {
            jump: true,
            ..forward()
        };
        let ride = |grip: (f32, f32)| {
            let perks = Perks {
                grip,
                ..Perks::default()
            };
            let mut w = world(perks, &[]);
            wall(&mut w, [2.0, 0.0, 15.0], [1.0, 40.0, 30.0]);
            let (mut top, mut held) = (0.0_f32, 0);
            for n in 0..400 {
                run(&mut w, 1, climb);
                top = top.max(w.player.pos.z);
                if w.player.parkour.hold == Some(Hold::Climb) {
                    held += 1;
                } else if n > 60 {
                    break;
                }
            }
            (top, held as f32 * DT, w)
        };
        let (low, short, _) = ride((0.0, 0.0));
        let (high, long, mut w) = ride((0.5, 2.0));
        assert!(high > low + 0.8, "{low} {high}");
        assert!((long - short - 2.0).abs() < 0.4, "{short} {long}");
        // 떨어진 뒤에는 땅을 밟기 전까지 다시 붙지 못한다
        run(&mut w, 10, climb);
        assert!(w.player.parkour.hold.is_none());
        // 매달린 채 옆으로
        let perks = Perks {
            grip: (0.0, 4.0),
            ..Perks::default()
        };
        let mut w = world(perks, &[]);
        wall(&mut w, [2.0, 0.0, 15.0], [1.0, 40.0, 30.0]);
        run(&mut w, 90, climb);
        let at = w.player.pos;
        let side = Controls {
            walk: Vec2::new(0.7, 0.7),
            ..climb
        };
        run(&mut w, 60, side);
        assert_eq!(w.player.parkour.hold, Some(Hold::Climb));
        assert!((w.player.pos.z - at.z).abs() < 0.1);
        assert!(w.player.pos.y > at.y + 1.5);
    }

    fn hook_perks() -> Perks {
        Perks {
            hook: (1.5, 4.0),
            ..Perks::default()
        }
    }

    fn throw(w: &mut World) {
        let c = Controls {
            grapple: true,
            ..Controls::default()
        };
        run(w, 1, c);
        assert!(w.player.grapple.is_some());
    }

    #[test]
    fn the_hook_drags_a_small_enemy_over() {
        for perks in [Perks::default(), hook_perks()] {
            let mut w = world(perks, &[FAR]);
            small(&mut w, 0);
            throw(&mut w);
            run(&mut w, 90, Controls::default());
            let (me, foe) = (w.player.pos, w.enemies[0].pos);
            if perks.hook.0 > 0.0 {
                assert!(me.distance(Vec3::ZERO) < 0.1, "나는 그대로 {me}");
                assert!(foe.distance(me) < 2.5, "{foe}");
                assert!(w.enemies[0].stunned(w.time));
                assert!(w.player.grapple.is_none());
                run(&mut w, 100, Controls::default());
                assert!(!w.enemies[0].stunned(w.time));
                assert!(w.enemies[0].pos.z.abs() < 0.05);
            } else {
                assert!(me.x > 5.0 && foe.x > 19.0);
            }
        }
    }

    #[test]
    fn a_dragged_enemy_does_not_pass_through_walls() {
        let mut w = world(hook_perks(), &[FAR]);
        small(&mut w, 0);
        throw(&mut w);
        run(&mut w, 15, Controls::default());
        wall(&mut w, [8.0, 0.0, 5.0], [1.0, 40.0, 10.0]);
        run(&mut w, 120, Controls::default());
        assert!(w.enemies[0].pos.x > 8.0);
        assert!(w.player.grapple.is_none(), "막히면 놓는다");
        // 쓰러진 적도 놓는다
        let mut w = world(hook_perks(), &[FAR]);
        small(&mut w, 0);
        throw(&mut w);
        hit(&mut w, 0, 1, 999.0);
        run(&mut w, 2, Controls::default());
        assert!(w.player.grapple.is_none() && w.state == State::Playing);
    }

    #[test]
    fn a_big_enemy_stays_and_shows_its_weak_point() {
        let mut w = world(hook_perks(), &[FAR]);
        w.enemies[0].guard = 0.9;
        w.enemies[0].yaw = std::f32::consts::PI;
        throw(&mut w);
        run(&mut w, 40, Controls::default());
        assert!(w.enemies[0].pos.x > 19.0 && w.player.pos.x > 1.0);
        let took = |w: &mut World| {
            w.enemies[0].health = 400;
            w.enemies[0].yaw = std::f32::consts::PI;
            hit(w, 0, 1, 100.0);
            400 - w.enemies[0].health
        };
        assert_eq!(took(&mut w), 150, "방패가 열리고 몸도 약점");
        run(&mut w, 260, Controls::default());
        // 내가 뒤로 넘어가지 않았으면 다시 막는다
        w.player.pos = Vec3::ZERO;
        assert_eq!(took(&mut w), 10);
    }

    #[test]
    fn the_weak_spot_of_a_big_enemy_sharpens_me() {
        let perks = Perks {
            weakness: (4.0, 0.2, 0.1),
            ..Perks::default()
        };
        let mut w = world(perks, &[FAR]);
        assert_eq!(w.weak_spots().len(), 1);
        hit(&mut w, 0, 1, 1.0);
        assert_eq!(w.sharp(), (0.0, 0.0), "몸");
        let head = |w: &mut World| {
            let gear = w.gear[1];
            let gun = super::super::gear::Gun::new(1, crate::spec::Element::Physical, 1, &gear);
            w.strike(0, gun.hit(1.0, Vec3::ZERO, true));
        };
        head(&mut w);
        assert_eq!(w.sharp(), (0.2, 0.1));
        assert!((w.reload_pace() - 1.2).abs() < 1e-5);
        assert!((w.crit_chance() - 0.1).abs() < 1e-5);
        assert!((w.boost().rate - 0.2).abs() < 1e-5);
        run(&mut w, 250, Controls::default());
        assert_eq!(w.sharp(), (0.0, 0.0));
        small(&mut w, 0);
        assert!(w.weak_spots().is_empty());
        head(&mut w);
        assert_eq!(w.sharp(), (0.0, 0.0), "작은 적");
    }

    #[test]
    fn stored_steps_go_into_one_attack() {
        let perks = Perks {
            steps: (30.0, 1.0),
            ..Perks::default()
        };
        let mut w = world(perks, &[]);
        run(&mut w, 120, forward());
        let half = w.stored_steps().unwrap();
        assert!(half > 0.1 && half < 1.0);
        run(&mut w, 600, forward());
        assert_eq!(w.stored_steps(), Some(1.0));
        assert_eq!(w.spend_steps(), (1.0, true));
        assert_eq!(w.spend_steps(), (0.0, false));
        // 특전이 없으면 아무 일도 없다
        let mut w = world(Perks::default(), &[]);
        run(&mut w, 60, forward());
        assert_eq!((w.stored_steps(), w.spend_steps()), (None, (0.0, false)));
    }

    #[test]
    fn the_full_step_shot_is_a_crit_and_twice_as_strong() {
        let dealt = |steps: f32| {
            let perks = Perks {
                steps: (30.0, 1.0),
                ..Perks::default()
            };
            let mut w = world(perks, &[FAR]);
            w.enemies[0].grow_for_test(100_000);
            let to = w.enemies[0].bounds().center() - w.player.eye();
            w.player.pitch = to.z.atan2(to.x);
            w.agility.steps = steps;
            let gun = crate::spec::WeaponSpec {
                damage: 100,
                spread_deg: 0.0,
                shot: ShotSpec::hitscan(),
                ..w.weapons[1].clone()
            };
            w.fire_player(&gun, false, 1.0);
            100_000 - w.enemies[0].health
        };
        assert_eq!((dealt(0.0), dealt(15.0), dealt(30.0)), (100, 150, 300));
    }

    #[test]
    fn stepping_on_a_head_bounces_and_stuns() {
        let perks = Perks {
            stomp: 1.0,
            ..Perks::default()
        };
        for (perks, bounced) in [(Perks::default(), false), (perks, true)] {
            let mut w = world(perks, &[[0.5, 0.0, 0.0]]);
            w.player.pos.z = 4.0;
            w.player.prev_pos.z = 4.0;
            w.player.on_ground = false;
            let mut up = false;
            for _ in 0..40 {
                run(&mut w, 1, Controls::default());
                up |= w.player.vel.z > 3.0;
            }
            assert_eq!(up, bounced);
            assert_eq!(w.enemies[0].stunned(w.time), bounced);
        }
    }

    #[test]
    fn showing_off_only_counts_after_a_real_pull() {
        let perks = Perks {
            crit: 0.6,
            pose: (0.6, 3.0, 0.5),
            ..Perks::default()
        };
        let mut w = world(perks, &[]);
        let base = w.crit_chance();
        // 박히기 전에 놓으면 치지 않는다
        w.player.grapple = Some(Vec3::new(30.0, 0.0, 10.0));
        w.player.grapple_fly = 1.0;
        run(&mut w, 3, Controls::default());
        w.player.grapple = None;
        run(&mut w, 1, Controls::default());
        assert_eq!(w.crit_chance(), base);
        w.player.grapple = Some(Vec3::new(30.0, 0.0, 10.0));
        w.player.grapple_fly = 0.0;
        w.player.grapple_time = 0.0;
        run(&mut w, 3, Controls::default());
        w.player.grapple = None;
        run(&mut w, 1, Controls::default());
        assert!((w.crit_chance() - 1.2).abs() < 1e-5);
        assert!((w.crit_power() - 0.2).abs() < 1e-5, "넘친 만큼 피해로");
        run(&mut w, 200, Controls::default());
        assert_eq!((w.crit_chance(), w.crit_power()), (base, 0.0));
    }
}
