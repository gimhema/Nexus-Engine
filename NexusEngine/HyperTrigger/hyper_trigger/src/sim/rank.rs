//! 플레이어 레벨과 지역 레벨 — 설계는 `WEAPON_DESIGN.md` 5장.
//!
//! | | |
//! |---|---|
//! | 플레이어 | 적을 쓰러뜨려 경험치를 얻는다. 레벨마다 모든 무기의 피해와 최대 체력이 5% 오른다 |
//! | 적 | 플레이어를 따라 강해지지 않는다 — 거점마다 레벨이 정해져 있다 (`map.json` 의 `level`) |
//! | 난이도 | 적의 체력·피해와 드랍 확률에 한 번 더 곱한다 ([`World::set_challenge`], 표는 `difficulty.rs`) |
//! | 켜지는 곳 | 전리품이 있는 게임만 ([`World::rank`] 가 `Some`) |

use super::{Enemy, World};
use serde::{Deserialize, Serialize};

pub const MAX_LEVEL: u32 = 30;
/// 레벨업 알림이 떠 있는 시간 (초).
const SHOW: f32 = 3.0;
/// 레벨마다 오르는 비율.
const STEP: f32 = 0.05;
/// 30레벨 지역에서 기대하는 부품·옵션의 몫 — 적 체력에만 더한다.
const GEAR_AT_MAX: f32 = 0.8;

/// 레벨이 피해와 체력에 곱하는 값.
#[must_use]
pub fn power(level: u32) -> f32 {
    1.0 + STEP * (level.clamp(1, MAX_LEVEL) - 1) as f32
}

/// 지역 레벨이 적의 체력에 곱하는 값 — 그 레벨의 플레이어가 기대만큼 갖췄을 때 같은 시간에 쓰러진다.
#[must_use]
pub fn toughness(level: u32) -> f32 {
    let step = (level.clamp(1, MAX_LEVEL) - 1) as f32;
    power(level) * (1.0 + GEAR_AT_MAX * step / (MAX_LEVEL - 1) as f32)
}

/// `level` 에서 다음 레벨까지 필요한 경험치.
#[must_use]
pub fn needed(level: u32) -> u32 {
    (100.0 * (level.max(1) as f32).powf(1.5)).round() as u32
}

/// 플레이어의 레벨과 그 안에서 모은 경험치.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rank {
    pub level: u32,
    pub xp: u32,
}

impl Default for Rank {
    fn default() -> Self {
        Self { level: 1, xp: 0 }
    }
}

impl Rank {
    /// 손으로 고친 저장 파일의 값을 다듬는다.
    #[must_use]
    pub fn sanitized(self) -> Self {
        let level = self.level.clamp(1, MAX_LEVEL);
        Self {
            level,
            xp: if level == MAX_LEVEL {
                0
            } else {
                self.xp.min(needed(level) - 1)
            },
        }
    }

    /// 경험치를 더한다 — 오른 레벨 수를 돌려준다.
    pub fn gain(&mut self, xp: u32) -> u32 {
        let before = self.level;
        self.xp = self.xp.saturating_add(xp);
        while self.level < MAX_LEVEL && self.xp >= needed(self.level) {
            self.xp -= needed(self.level);
            self.level += 1;
        }
        if self.level == MAX_LEVEL {
            self.xp = 0;
        }
        self.level - before
    }

    /// 다음 레벨까지 찬 비율. 끝까지 올랐으면 가득.
    #[must_use]
    pub fn ratio(&self) -> f32 {
        if self.level >= MAX_LEVEL {
            1.0
        } else {
            self.xp as f32 / needed(self.level) as f32
        }
    }
}

/// 난이도가 곱하는 값 — 적의 체력(실드도), 적이 주는 피해, 무기가 떨어질 확률.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Challenge {
    pub health: f32,
    pub damage: f32,
    pub drop: f32,
}

impl Default for Challenge {
    fn default() -> Self {
        Self {
            health: 1.0,
            damage: 1.0,
            drop: 1.0,
        }
    }
}

impl Enemy {
    /// 난이도를 입힌다. 남은 체력의 비율은 그대로다.
    pub(super) fn harden(&mut self, health: f32, damage: f32) {
        // 급이 밀리지 않게 레벨과 난이도를 뺀 체력에서 다시 셈한다
        let base = self.base_health();
        let left = self.health as f32 / self.max_health.max(1) as f32;
        self.tough *= health;
        self.max_health = (base as f32 * self.tough).round() as i32;
        let now = (self.max_health as f32 * left).round() as i32;
        self.health = now.max(i32::from(self.health > 0));
        self.max_shield *= health;
        self.shield *= health;
        if self.damage > 0 {
            self.damage = ((self.damage as f32 * damage).round() as u32).max(1);
        }
    }

    /// 지역 레벨을 입힌다 — 스폰할 때 한 번.
    pub(super) fn set_level(&mut self, level: u32) {
        self.level = level.clamp(1, MAX_LEVEL);
        self.tough = toughness(self.level);
        self.max_health = (self.max_health as f32 * self.tough).round() as i32;
        self.health = self.max_health;
        self.max_shield *= self.tough;
        self.shield = self.max_shield;
        self.damage = (self.damage as f32 * power(self.level)).round() as u32;
    }

    /// 지역 레벨과 난이도를 뺀 체력 — 적의 급(보스·센 적)과 경험치를 가른다.
    #[must_use]
    pub fn base_health(&self) -> i32 {
        (self.max_health as f32 / self.tough).round() as i32
    }

    /// 쓰러뜨리면 주는 경험치.
    #[must_use]
    pub fn xp(&self) -> u32 {
        (self.base_health() as f32 * (1.0 + 0.1 * (self.level - 1) as f32)).round() as u32
    }
}

impl World {
    /// 플레이어 레벨이 피해에 곱하는 값.
    #[must_use]
    pub fn might(&self) -> f32 {
        self.rank.map_or(1.0, |r| power(r.level))
    }

    /// 난이도를 정한다 — 이미 있는 적에게도, 뒤에 나타날 적에게도.
    pub fn set_challenge(&mut self, to: Challenge) {
        let was = std::mem::replace(&mut self.challenge, to);
        let (health, damage) = (to.health / was.health, to.damage / was.damage);
        for e in self.enemies.iter_mut().chain(&mut self.fresh) {
            e.harden(health, damage);
        }
    }

    /// 저장된 레벨로 시작한다 (체력은 가득).
    pub fn set_rank(&mut self, rank: Rank) {
        self.rank = Some(rank.sanitized());
        self.fit_health();
    }

    /// 최대 체력을 레벨과 특전에 맞추고 가득 채운다.
    fn fit_health(&mut self) {
        let grow = self.might() * (1.0 + self.perks.health);
        let p = &mut self.player;
        p.max_health = (p.base_health as f32 * grow).round() as i32;
        p.health = p.max_health;
    }

    /// 최대 체력만 다시 맞춘다 — 남은 비율은 그대로라, 특전을 찍어 싸움 중에 회복할 수는 없다.
    pub(super) fn refit_health(&mut self) {
        let left = self.player.health as f32 / self.player.max_health.max(1) as f32;
        self.fit_health();
        let p = &mut self.player;
        p.health = (p.max_health as f32 * left).round() as i32;
        if left > 0.0 {
            p.health = p.health.max(1);
        }
    }

    /// 경험치를 얻는다. 레벨이 오르면 체력이 가득 찬다.
    pub(super) fn earn(&mut self, xp: u32) {
        let Some(rank) = &mut self.rank else { return };
        let up = rank.gain(xp);
        if up == 0 {
            return;
        }
        let mut line = format!("레벨 {} 달성", rank.level);
        if self.loot.as_ref().is_some_and(|t| !t.traits.is_empty()) {
            line += &format!(" · 특성 포인트 +{up} [K]");
        }
        self.ranked_at = Some(self.time);
        self.fit_health();
        self.say(line);
        self.sound(super::SoundEvent::LevelUp);
    }

    #[cfg(test)]
    pub fn earn_for_test(&mut self, xp: u32) {
        self.earn(xp);
    }

    /// 방금 레벨이 올랐나.
    #[must_use]
    pub fn just_ranked(&self) -> bool {
        self.ranked_at.is_some_and(|at| self.time - at < SHOW)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::GameSpec;

    #[test]
    fn the_design_tables_hold() {
        assert!((power(30) - 2.45).abs() < 1e-5);
        for (level, want) in [(1, 1.0), (8, 1.62), (15, 2.38), (22, 3.28), (30, 4.41)] {
            assert!((toughness(level) - want).abs() < 0.05, "{level}");
        }
    }

    #[test]
    fn xp_carries_over_and_stops_at_the_top() {
        let mut r = Rank::default();
        assert_eq!(r.gain(99), 0);
        assert_eq!(r.gain(1 + needed(2) + 7), 2);
        assert_eq!(r, Rank { level: 3, xp: 7 });
        r.gain(u32::MAX);
        assert_eq!(r, Rank { level: 30, xp: 0 });
        assert!((r.ratio() - 1.0).abs() < 1e-6);
        let bad = Rank { level: 0, xp: 5000 }.sanitized();
        assert_eq!(bad, Rank { level: 1, xp: 99 });
    }

    fn world(rank: Option<Rank>) -> World {
        let mut w = World::from_spec(&GameSpec::starter(), 1);
        if let Some(r) = rank {
            w.set_rank(r);
        }
        w
    }

    #[test]
    fn levels_raise_damage_and_health_and_kills_give_xp() {
        let mut w = world(Some(Rank { level: 11, xp: 0 }));
        assert_eq!(w.player.max_health, 150);
        w.enemies[0].grow_for_test(1000);
        w.hurt_enemy(0, 100, nexus_core::Vec3::ZERO);
        assert_eq!(w.enemies[0].health, 850);
        // 레벨이 없는 게임은 그대로
        let mut plain = world(None);
        plain.enemies[0].grow_for_test(1000);
        plain.hurt_enemy(0, 100, nexus_core::Vec3::ZERO);
        assert_eq!(plain.enemies[0].health, 900);
        plain.hurt_enemy(0, 5000, nexus_core::Vec3::ZERO);
        assert!(plain.rank.is_none() && !plain.just_ranked());

        let mut w = world(Some(Rank::default()));
        w.player.health = 10;
        w.enemies[0].grow_for_test(120);
        w.hurt_enemy(0, 5000, nexus_core::Vec3::ZERO);
        assert_eq!(w.rank, Some(Rank { level: 2, xp: 20 }));
        assert_eq!((w.player.health, w.player.max_health), (105, 105));
        assert!(w.just_ranked());
    }

    #[test]
    fn region_levels_strengthen_enemies_without_changing_their_kind() {
        let mut w = world(None);
        let e = &mut w.enemies[0];
        e.grow_for_test(150);
        e.damage = 10;
        e.set_level(30);
        assert!(
            e.max_health() > 600 && !e.boss(),
            "체력이 늘어도 보스가 되지 않는다"
        );
        assert_eq!((e.base_health(), e.damage), (150, 25));
    }

    const HARD: Challenge = Challenge {
        health: 1.4,
        damage: 1.5,
        drop: 1.25,
    };
    const EASY: Challenge = Challenge {
        health: 0.75,
        damage: 0.6,
        drop: 1.0,
    };

    #[test]
    fn difficulty_changes_enemies_but_not_their_kind_or_worth() {
        for by in [EASY, Challenge::default(), HARD] {
            // 급이 갈리는 체력에서 어느 레벨이든 그대로다
            for (base, level) in [80, 500]
                .iter()
                .flat_map(|b| (1..=30).map(move |l| (*b, l)))
            {
                let mut w = world(None);
                let e = &mut w.enemies[0];
                e.grow_for_test(base);
                e.damage = 10;
                e.set_level(level);
                let (health, damage, xp) = (e.max_health(), e.damage, e.xp());
                w.set_challenge(by);
                let e = &w.enemies[0];
                assert_eq!((e.base_health(), e.boss()), (base, base == 500), "{level}");
                assert_eq!(e.xp(), xp);
                assert!((e.max_health() as f32 - health as f32 * by.health).abs() <= 1.3);
                assert!((e.damage as f32 - damage as f32 * by.damage).abs() <= 0.51);
                assert_eq!(e.health, e.max_health());
            }
        }
    }

    #[test]
    fn changing_the_difficulty_keeps_the_share_of_health_left() {
        let mut w = world(None);
        w.enemies[0].grow_for_test(200);
        w.enemies[0].health = 100;
        w.set_challenge(HARD);
        assert_eq!((w.enemies[0].health, w.enemies[0].max_health()), (140, 280));
        w.set_challenge(Challenge::default());
        assert_eq!((w.enemies[0].health, w.enemies[0].max_health()), (100, 200));
        // 쓰러진 적은 살아나지 않는다
        w.enemies[0].health = 0;
        w.set_challenge(HARD);
        assert_eq!(w.enemies[0].health, 0);
    }
}
