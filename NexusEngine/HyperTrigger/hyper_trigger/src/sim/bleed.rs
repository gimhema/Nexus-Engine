//! 출혈 — 물리 피해가 내는 상처와, 그것을 남기며 뚫고 가는 「칼바람」. 설계는 `TRAIT_DESIGN.md` 4장.
//!
//! | 특전 | 자리 |
//! |---|---|
//! | 출혈 | [`World::wound`] — 내 물리 탄이 맞을 때, [`Bleed::edge`] — 치명타 |
//! | 후벼파기 | [`Bleed::stacks`] |
//! | 칼바람 | [`World::rush`] · [`World::step_rush`] |
//!
//! **속성 상태가 아니다** — 상태 두 자리를 차지하지 않고, 반응하지 않고, 상태를 보는 옵션과 특전도 세지 않는다.
//! 스스로 피해를 주지도 않는다. 출혈한 적은 내 치명타를 더 잘 맞고 더 아프게 맞을 뿐이다.

use super::element::{Hit, Source};
use super::gear::Pull;
use super::shots::ImpactKind;
use super::sound::EnemyFireKind;
use super::{PLAYER_HALF, SoundEvent, World, move_body, next_f32};
use crate::spec::Element;
use nexus_core::Vec3;

/// 이어지는 시간 (초). 다시 걸리면 처음부터.
pub const BLEED_TIME: f32 = 6.0;
/// 겹치는 간격 (초) — 산탄 한 번에 다 겹치지 않게.
const STACK_GAP: f32 = 0.25;
/// 「칼바람」 — 빠르기 (m/s)와 몸 둘레로 닿는 거리 (m).
const RUSH_SPEED: f32 = 45.0;
const RUSH_REACH: f32 = 0.8;
/// 돌진이 끝난 뒤 맞지 않는 시간과 바람 줄이 남는 시간 (초).
const RUSH_GRACE: f32 = 0.1;
const RUSH_SHOW: f32 = 0.25;

/// 적에게 난 상처.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bleed {
    until: f32,
    cut_at: f32,
    pub stacks: u8,
    /// 치명타 확률과 치명타 피해에 더하는 비율.
    crit: f32,
    power: f32,
    /// 겹친 하나가 더하는 몫.
    share: f32,
}

impl Bleed {
    /// 남은 비율 — 다 나았으면 `None`.
    #[must_use]
    pub fn left(&self, now: f32) -> Option<f32> {
        (self.stacks > 0 && now < self.until).then(|| (self.until - now) / BLEED_TIME)
    }

    /// 치명타 확률과 피해에 더하는 비율.
    pub(super) fn edge(&self, now: f32) -> (f32, f32) {
        if self.left(now).is_none() {
            return (0.0, 0.0);
        }
        let k = 1.0 + f32::from(self.stacks - 1) * self.share;
        (self.crit * k, self.power * k)
    }
}

/// 돌진하는 동안.
#[derive(Clone, Debug, Default)]
pub(super) struct Rush {
    dir: Vec3,
    left: f32,
    damage: f32,
    cut: (f32, f32),
    /// 이미 벤 적.
    hit: Vec<usize>,
    ended_at: Option<f32>,
}

impl World {
    /// 내 총이 `i` 번 적을 맞혔다 — 물리 피해는 가끔 출혈을 낸다.
    pub(super) fn wound(&mut self, i: usize, gun: &Pull) {
        let (chance, crit, power) = self.perks.bleed;
        if gun.element != Element::Physical || chance <= 0.0 {
            return;
        }
        if next_f32(&mut self.rng) < chance {
            self.bleed(i, crit, power);
        }
    }

    /// 출혈을 낸다. 이미 났으면 시간을 되돌리고, 「후벼파기」 가 있으면 겹친다.
    fn bleed(&mut self, i: usize, crit: f32, power: f32) {
        let (now, (most, share)) = (self.time, self.perks.gash);
        let e = &mut self.enemies[i];
        if !e.alive() {
            return;
        }
        let b = &mut e.afflict.bleed;
        let fresh = b.left(now).is_none();
        if fresh {
            *b = Bleed::default();
        }
        let grows = fresh || now >= b.cut_at + STACK_GAP;
        if grows && b.stacks < (most as u8).max(1) {
            b.stacks += 1;
            b.cut_at = now;
        }
        b.until = now + BLEED_TIME;
        b.crit = b.crit.max(crit);
        b.power = b.power.max(power);
        b.share = share;
        let at = e.bounds().center();
        if fresh {
            // 전용 소리가 올 때까지 칼날 소리 (RESOURCE_REQUIREMENTS S-16)
            self.sound_at(SoundEvent::EnemyFire(EnemyFireKind::Assassin), at);
        }
    }

    /// 「칼바람」 — 보는 쪽으로 곧게 돌진한다.
    pub(super) fn rush(&mut self, v: [f32; 4]) -> Result<(), &'static str> {
        let [range, damage, crit, power] = v;
        let dir = Vec3::new(self.player.yaw.cos(), self.player.yaw.sin(), 0.0);
        let from = self.player.pos;
        if self.glide(from, dir * 0.5).distance(from) < 0.25 {
            return Err("막혀 있다");
        }
        self.cut_loose();
        self.shield_dodge(range / RUSH_SPEED + RUSH_GRACE);
        let (_, own_crit, own_power) = self.perks.bleed;
        self.rush = Rush {
            dir,
            left: range,
            damage,
            cut: (crit.max(own_crit), power.max(own_power)),
            hit: Vec::new(),
            ended_at: None,
        };
        self.cue(super::cues::Cue::Dash, [0.95, 0.25, 0.25]);
        // 전용 소리가 올 때까지 (RESOURCE_REQUIREMENTS S-15)
        self.sound(SoundEvent::Dodge);
        self.sound(SoundEvent::EnemyFire(EnemyFireKind::Assassin));
        Ok(())
    }

    /// 돌진을 이어 가며 지나는 적을 벤다. 벽에 막히면 멈춘다.
    pub(super) fn step_rush(&mut self, dt: f32) {
        if self.rush.left <= 0.0 {
            return;
        }
        let (from, dir) = (self.player.pos, self.rush.dir);
        let step = (RUSH_SPEED * dt).min(self.rush.left);
        let to = self.glide(from, dir * step);
        let moved = (to - from).truncate().length();
        self.player.pos = to;
        self.player.vel = Vec3::ZERO;
        self.rush.left -= step;
        if moved < step * 0.3 {
            self.rush.left = 0.0;
        }
        if self.rush.left <= 0.0 {
            self.rush.ended_at = Some(self.time);
        }
        let mid = Vec3::Z * (self.player.height() * 0.5);
        for i in 0..self.enemies.len() {
            let e = &self.enemies[i];
            if !e.alive() || e.turned(self.time) || self.rush.hit.contains(&i) {
                continue;
            }
            let body = e.bounds().grown(RUSH_REACH);
            let passed = body
                .ray(from + mid, dir)
                .is_some_and(|t| t <= moved + PLAYER_HALF);
            let at = e.bounds().center();
            if !passed || !self.clear_line(from + mid, at) {
                continue;
            }
            self.rush.hit.push(i);
            let hit = Hit {
                damage: self.rush.damage,
                from,
                head: false,
                source: Source::Reaction,
            };
            let kind = self.strike(i, hit);
            self.add_impact(at, -dir, kind);
            if kind != ImpactKind::Wall {
                let (crit, power) = self.rush.cut;
                self.bleed(i, crit, power);
            }
        }
    }

    /// 돌진의 바람 줄 — 1 에서 0 으로 옅어진다.
    #[must_use]
    pub fn rush_wind(&self) -> f32 {
        if self.rush.left > 0.0 {
            return 1.0;
        }
        let since = self.rush.ended_at.map_or(RUSH_SHOW, |at| self.time - at);
        (1.0 - since / RUSH_SHOW).clamp(0.0, 1.0)
    }

    /// 플레이어의 몸을 `delta` 만큼 밀어 본 자리 — 벽은 지나지 못한다.
    pub(super) fn glide(&mut self, from: Vec3, delta: Vec3) -> Vec3 {
        let height = self.player.height();
        move_body(
            &self.blocks,
            &self.grid,
            self.place.terrain.as_deref(),
            &mut self.scratch,
            from,
            PLAYER_HALF,
            height,
            delta,
            true,
        )
        .pos
    }
}

#[cfg(test)]
mod tests {
    use super::super::Aabb;
    use super::super::Controls;
    use super::super::firepower::tests::{hit, run, world};
    use super::super::perks::Perks;
    use super::*;

    fn perks(chance: f32, most: f32) -> Perks {
        Perks {
            bleed: (chance, 0.2, 0.5),
            gash: (most, 0.5),
            ..Perks::default()
        }
    }

    fn tough(p: Perks, foes: &[[f32; 3]]) -> World {
        let mut w = world(p, foes);
        for e in &mut w.enemies {
            e.health = 100_000;
            e.max_health = 100_000;
        }
        w
    }

    fn wait(w: &mut World, seconds: f32) {
        run(w, (seconds * 60.0).round() as u32, Controls::default());
    }

    fn stacks(w: &World, i: usize) -> u8 {
        let b = w.enemies[i].afflict.bleed;
        b.left(w.time).map_or(0, |_| b.stacks)
    }

    #[test]
    fn only_physical_rounds_open_a_wound_and_it_closes() {
        let mut w = tough(perks(1.0, 0.0), &[[8.0, 0.0, 0.0]]);
        hit(&mut w, 0, 0, 10.0);
        assert_eq!(stacks(&w, 0), 0, "불 소총");
        hit(&mut w, 0, 1, 10.0);
        assert_eq!(stacks(&w, 0), 1);
        // 겹치지 않고 시간만 되돌린다
        wait(&mut w, 4.0);
        hit(&mut w, 0, 1, 10.0);
        assert_eq!(stacks(&w, 0), 1);
        wait(&mut w, 4.0);
        assert_eq!(stacks(&w, 0), 1);
        wait(&mut w, 2.1);
        assert_eq!(stacks(&w, 0), 0);
        let mut w = tough(Perks::default(), &[[8.0, 0.0, 0.0]]);
        hit(&mut w, 0, 1, 10.0);
        assert_eq!(stacks(&w, 0), 0, "특전이 없으면");
    }

    #[test]
    fn a_wound_takes_no_status_slot_and_sets_off_nothing() {
        let mut w = tough(perks(1.0, 0.0), &[[8.0, 0.0, 0.0]]);
        hit(&mut w, 0, 1, 1.0);
        assert!(w.enemies[0].afflict.statuses.is_empty() && w.reacted.is_none());
        let left = w.enemies[0].health;
        wait(&mut w, 3.0);
        assert_eq!(w.enemies[0].health, left, "스스로 피해를 주지 않는다");
    }

    #[test]
    fn wounds_make_criticals_likelier_and_harder() {
        let crits = |chance: f32| {
            let mut w = tough(perks(chance, 0.0), &[[8.0, 0.0, 0.0]]);
            hit(&mut w, 0, 1, 100.0);
            let mut most = 0;
            let n = (0..400)
                .filter(|_| {
                    // 상태가 쌓여 피해가 달라지지 않게
                    w.enemies[0].afflict.statuses.clear();
                    let was = w.enemies[0].health;
                    w.enemies[0].max_health = was;
                    hit(&mut w, 0, 1, 100.0);
                    let dealt = was - w.enemies[0].health;
                    most = most.max(dealt);
                    dealt > 100
                })
                .count();
            (n, most)
        };
        assert_eq!(crits(0.0).0, 0);
        let (n, most) = crits(1.0);
        assert!((50..115).contains(&n), "{n}");
        assert_eq!(most, 225, "1.5배에 절반 더");
    }

    #[test]
    fn deep_cuts_stack_one_at_a_time() {
        let mut w = tough(perks(1.0, 3.0), &[[8.0, 0.0, 0.0]]);
        for _ in 0..8 {
            hit(&mut w, 0, 1, 1.0);
        }
        assert_eq!(stacks(&w, 0), 1, "산탄 한 번은 하나");
        for want in [2, 3, 3] {
            wait(&mut w, 0.3);
            hit(&mut w, 0, 1, 1.0);
            assert_eq!(stacks(&w, 0), want);
        }
        let (crit, power) = w.enemies[0].afflict.bleed.edge(w.time);
        assert!((crit - 0.4).abs() < 1e-4 && (power - 1.0).abs() < 1e-4);
        wait(&mut w, 6.1);
        hit(&mut w, 0, 1, 1.0);
        assert_eq!(stacks(&w, 0), 1, "나으면 처음부터");
    }

    #[test]
    fn the_rush_cuts_through_everyone_once_and_nothing_hits_me() {
        let foes = [[4.0, 0.0, 0.0], [7.0, 0.5, 0.0], [5.0, 4.0, 0.0]];
        let mut w = tough(Perks::default(), &foes);
        let from = w.player.pos;
        w.rush([9.0, 60.0, 0.15, 0.2]).unwrap();
        run(&mut w, 1, Controls::default());
        assert!(w.evading(), "적의 공격은 이것을 본다");
        assert_eq!(w.cues()[0].0, crate::sim::cues::Cue::Dash);
        wait(&mut w, 0.5);
        assert!((w.player.pos.x - from.x - 9.0).abs() < 0.4);
        let lost = |i: usize| 100_000 - w.enemies[i].health;
        assert_eq!((lost(0), lost(1), lost(2)), (60, 60, 0));
        assert_eq!((stacks(&w, 0), stacks(&w, 1), stacks(&w, 2)), (1, 1, 0));
        assert!(!w.evading(), "멈춘 뒤에는 맞는다");
    }

    #[test]
    fn the_rush_stops_at_walls() {
        let mut w = tough(Perks::default(), &[[6.0, 0.0, 0.0]]);
        let x = w.player.pos.x;
        w.blocks.push(Aabb {
            min: Vec3::new(x + 3.0, -20.0, -1.0),
            max: Vec3::new(x + 3.2, 20.0, 20.0),
        });
        w.grid = super::super::Grid::build(&w.blocks);
        w.rush([9.0, 60.0, 0.15, 0.2]).unwrap();
        wait(&mut w, 0.5);
        assert!(w.player.pos.x < x + 3.0);
        assert_eq!(w.enemies[0].health, 100_000, "벽 너머는 베지 못한다");
        assert!(w.rush([9.0, 60.0, 0.15, 0.2]).is_err(), "막혀 있다");
    }
}
