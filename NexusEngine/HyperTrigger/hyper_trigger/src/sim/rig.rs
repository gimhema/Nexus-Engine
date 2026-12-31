//! 만들어 입는 장비 — 점프팩, 그래플, 실드가 싸움에서 하는 일. 만들기와 입기는 `workshop.rs`.
//!
//! | | |
//! |---|---|
//! | 점프팩 | 공중 점프 수와 떠 있는 시간을 바꾼다 |
//! | 그래플 | 사거리와 당기는 힘을 바꾼다 |
//! | 실드 | 체력보다 먼저 깎인다. 한동안 맞지 않으면 저절로 찬다. 양은 최대 체력의 비율이라 레벨을 따라 는다 |
//!
//! 실드를 입지 않아도 화력전에 포인트를 쓰면 작은 기본 실드가 있다(`traits.rs`). 둘을 더하지 않고 입은 것을 쓴다.
//!
//! 점프팩과 그래플은 입지 않으면 게임의 기본 이동 능력 그대로다. 특성은 이보다 먼저 듣는다(`sim/perks.rs`).

use serde::Deserialize;

use super::World;
use crate::spec::MoveSpec;

/// 실드 — 양 (최대 체력의 비율), 다시 차기 시작할 때까지와 다 찰 때까지 (초).
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShieldSpec {
    pub amount: f32,
    pub wait: f32,
    pub fill: f32,
}

/// 입은 장비가 바꾸는 것.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rig {
    pub jumps: i32,
    /// 떠 있는 시간·그래플 사거리·당기는 힘의 배수.
    pub hover: f32,
    pub range: f32,
    pub pull: f32,
    pub shield: Option<ShieldSpec>,
}

impl Default for Rig {
    fn default() -> Self {
        Self {
            jumps: 0,
            hover: 1.0,
            range: 1.0,
            pull: 1.0,
            shield: None,
        }
    }
}

impl Rig {
    /// 이동 능력에 입힌다.
    #[must_use]
    pub fn fit(&self, mut m: MoveSpec) -> MoveSpec {
        m.air_jumps = m.air_jumps.saturating_add_signed(self.jumps);
        m.hover_seconds *= self.hover;
        m.grapple_range *= self.range;
        m
    }
}

/// 실드의 지금 상태.
#[derive(Clone, Copy, Debug, Default)]
pub struct Shield {
    pub now: f32,
    pub max: f32,
    /// 마지막으로 맞은 시각.
    hit_at: f32,
}

impl World {
    /// 입은 장비를 바꾼다. 새로 입은 실드는 비어 있다가 찬다 — 싸우다 갈아입어 채우지 못하게.
    pub fn set_rig(&mut self, rig: Rig) {
        let ward = self.ward();
        self.rig = rig;
        self.set_perks(self.perks);
        self.change_ward(ward);
    }

    /// 지금 쓰는 실드 — 입은 것, 없으면 화력전의 기본 실드.
    pub(super) fn ward(&self) -> Option<ShieldSpec> {
        self.rig.shield.or(self.perks.ward)
    }

    /// 실드가 `before` 에서 다른 것으로 바뀌었으면 비운다.
    pub(super) fn change_ward(&mut self, before: Option<ShieldSpec>) {
        if self.ward() != before {
            self.shield.now = 0.0;
            self.shield.hit_at = self.time;
        }
        self.fit_shield();
    }

    /// 최대치를 체력에 맞춘다.
    fn fit_shield(&mut self) {
        let share = self.ward().map_or(0.0, |s| s.amount) * (1.0 + self.perks.ward_boost);
        self.shield.max = (self.player.max_health as f32 * share).round();
        self.shield.now = self.shield.now.min(self.shield.max);
    }

    /// 가득 채운다 — 맵에 들어올 때와 쉴 때.
    pub fn fill_shield(&mut self) {
        self.fit_shield();
        self.shield.now = self.shield.max;
    }

    pub(super) fn step_shield(&mut self, dt: f32) {
        let Some(s) = self.ward() else { return };
        self.fit_shield(); // 레벨이 올랐을 수 있다
        let calm = self.time - self.shield.hit_at >= s.wait;
        if calm && self.shield.now < self.shield.max {
            let before = self.shield.now;
            self.shield.now = (before + self.shield.max * dt / s.fill).min(self.shield.max);
            if before <= 0.0 {
                self.sound(super::SoundEvent::Nest("shield_up"));
                self.shield_cue(true);
            }
        }
    }

    /// 맞았다 — 실드를 뚫고 들어온 피해.
    pub(super) fn absorb(&mut self, damage: i32) -> i32 {
        self.shield.hit_at = self.time;
        let damage = self.brace(damage);
        if self.shield.now <= 0.0 || damage <= 0 {
            return damage;
        }
        let took = (damage as f32).min(self.shield.now);
        self.shield.now -= took;
        if self.shield.now <= 0.0 {
            self.sound(super::SoundEvent::Nest("player_shield_break"));
            self.shield_cue(false);
            self.shield_broke();
        } else {
            self.sound(super::SoundEvent::HitShield);
        }
        damage - took.round() as i32
    }

    /// 그래플이 당기는 힘의 배수.
    pub(super) fn pull(&self) -> f32 {
        // 빠르기는 힘의 제곱근이라 특전은 제곱으로
        self.rig.pull * (1.0 + self.perks.reel).powi(2)
    }

    #[cfg(test)]
    pub fn hit_for_test(&mut self, damage: i32) {
        self.hurt_player(damage, None, nexus_core::Vec3::X);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::Controls;
    use crate::spec::GameSpec;

    fn world(rig: Rig) -> World {
        let mut spec = GameSpec::starter();
        spec.enemies.clear();
        spec.goal.kind = crate::spec::GoalKind::Survive;
        spec.goal.seconds = 999.0;
        spec.player.health = 100;
        let mut w = World::from_spec(&spec, 1);
        w.set_rig(rig);
        w.fill_shield();
        w
    }

    fn run(w: &mut World, seconds: f32) {
        for _ in 0..(seconds * 60.0) as usize {
            w.step(1.0 / 60.0, &Controls::default());
        }
    }

    #[test]
    fn the_shield_takes_the_hit_first_and_refills_after_a_quiet_while() {
        let mut w = world(Rig {
            shield: Some(ShieldSpec {
                amount: 0.3,
                wait: 2.0,
                fill: 1.0,
            }),
            ..Rig::default()
        });
        assert_eq!((w.shield.now, w.shield.max), (30.0, 30.0));
        w.hit_for_test(20);
        assert_eq!((w.shield.now, w.player.health), (10.0, 100));
        w.hit_for_test(25);
        assert_eq!((w.shield.now, w.player.health), (0.0, 85));
        run(&mut w, 1.8);
        assert_eq!(w.shield.now, 0.0);
        w.hit_for_test(1);
        run(&mut w, 1.8);
        assert_eq!(w.shield.now, 0.0, "맞을 때마다 처음부터 센다");
        run(&mut w, 0.4);
        assert_eq!(w.cues()[0].0, crate::sim::cues::Cue::ShieldUp);
        run(&mut w, 1.0);
        assert_eq!((w.shield.now, w.player.health), (30.0, 84));
        // 싸우다 갈아입어도 채워지지 않는다
        w.set_rig(Rig::default());
        assert_eq!(w.shield.max, 0.0);
        w.hit_for_test(10);
        assert_eq!(w.player.health, 74);
    }

    /// 화력전의 기본 실드 — 만든 실드를 입으면 그것만 쓰고, 벗거나 되돌리면 돌아온다.
    #[test]
    fn the_basic_shield_gives_way_to_a_crafted_one() {
        use crate::sim::perks::Perks;
        let spec = |amount| ShieldSpec {
            amount,
            wait: 2.0,
            fill: 1.0,
        };
        let mut w = world(Rig::default());
        w.hit_for_test(10);
        assert_eq!((w.shield.max, w.player.health), (0.0, 90));
        let perks = Perks {
            ward: Some(spec(0.12)),
            ..Perks::default()
        };
        w.set_perks(perks);
        assert_eq!((w.shield.now, w.shield.max), (0.0, 12.0));
        run(&mut w, 3.2);
        assert_eq!(w.shield.now, 12.0);
        w.set_perks(perks);
        assert_eq!(w.shield.now, 12.0, "같은 실드면 비우지 않는다");
        w.set_rig(Rig {
            shield: Some(spec(0.3)),
            ..Rig::default()
        });
        assert_eq!((w.shield.now, w.shield.max), (0.0, 30.0));
        w.set_rig(Rig::default());
        assert_eq!(w.shield.max, 12.0);
        w.set_perks(Perks::default());
        assert_eq!(w.shield.max, 0.0);
    }

    #[test]
    fn packs_change_the_moves_and_taking_them_off_gives_the_base_back() {
        let mut w = world(Rig::default());
        let base = w.player.moves.clone();
        w.set_rig(Rig {
            jumps: 1,
            hover: 0.5,
            range: 1.5,
            ..Rig::default()
        });
        let m = &w.player.moves;
        assert_eq!(m.air_jumps, base.air_jumps + 1);
        assert!((m.hover_seconds - base.hover_seconds * 0.5).abs() < 1e-4);
        assert!((m.grapple_range - base.grapple_range * 1.5).abs() < 1e-3);
        w.set_rig(Rig {
            jumps: -9,
            ..Rig::default()
        });
        assert_eq!(w.player.moves.air_jumps, 0);
        w.set_rig(Rig::default());
        assert_eq!(w.player.moves, base);
    }
}
