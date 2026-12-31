//! 화력전 특전이 싸움에 하는 일 — 폭발과 장갑. 값은 [`super::perks::Perks`], 찍는 규칙은 `traits.rs`.
//!
//! | 때 | 자리 | 특전 |
//! |---|---|---|
//! | 내 폭발이 터짐 | [`World::blasted`] | 요격 |
//! | 내 폭발이 적에게 닿음 | [`World::blast_hit`] | 장갑 파쇄 |
//! | 폭발 반응이 적에게 닿음 | [`World::spread_burn`] | 연쇄 폭발 |
//! | 실드가 받음 | [`World::brace`] | 반응형 장갑 |
//! | 실드가 깨짐 | [`World::shield_broke`] | 적응형 장갑, 폭발 반응 장갑 |
//! | 처치 | [`World::rally`] | 불굴의 의지, 흡수형 장갑 |
//! | 매 tick | [`World::step_firepower`] | 수복형 장갑, 불굴의 의지의 끝 |
//!
//! 내 폭발은 터지는 탄, 폭발 반응, 폭발 옵션, 폭발 반응 장갑이다.

use super::element::{Hit, Source, Status};
use super::shots::{ImpactKind, Projectile};
use super::{Controls, SoundEvent, World, next_f32};
use crate::options::Gear;
use crate::spec::Element;
use nexus_core::{Vec2, Vec3};

/// 「예열」 — 반동이 다 줄어드는 데 걸리는 시간과, 멈춘 것으로 치는 간격 (초).
const HEAT_TIME: f32 = 1.5;
const HEAT_GAP: f32 = 0.4;
/// 「연쇄 폭발」 — 화상이 이어서 옮는 횟수.
const SPREAD_MAX: u8 = 3;
/// 다시 일어나기까지 (초).
const ADAPT_WAIT: f32 = 20.0;
const NOVA_WAIT: f32 = 5.0;
/// 「불굴의 의지」 로 살아났을 때의 체력 비율.
const REVIVE: f32 = 0.3;

/// 싸우는 동안 변하는 것 — 시각은 월드 시간.
#[derive(Clone, Debug, Default)]
pub(super) struct Forge {
    /// 쏘고 있는 무기, 쏘기 시작한 시각, 마지막으로 쏜 시각.
    heat: Option<(usize, f32, f32)>,
    /// 끝나는 시각과 다시 일어날 수 있는 시각.
    adapt: (f32, f32),
    nova_ready: f32,
    /// 「불굴의 의지」 가 끝나는 시각.
    stand: Option<f32>,
    /// 아직 1 이 안 된 회복.
    mend: f32,
    /// 적의 투사체를 지울 자리와 반경.
    sweeps: Vec<(Vec3, f32)>,
}

impl World {
    /// 이어 쏠수록 줄어드는 반동 (배). 쏠 때마다 부른다.
    pub(super) fn heat(&mut self, fire_rate: f32) -> f32 {
        let (now, slot) = (self.time, self.player.weapon);
        // 느린 총도 쉬지 않고 쏘면 이어진다
        let gap = HEAT_GAP.max(1.5 / fire_rate.max(0.01));
        let since = match self.forge.heat {
            Some((s, since, last)) if s == slot && now - last <= gap => since,
            _ => now,
        };
        self.forge.heat = Some((slot, since, now));
        1.0 - self.perks.warm_up * ((now - since) / HEAT_TIME).min(1.0)
    }

    /// 내 폭발이 터졌다.
    pub(super) fn blasted(&mut self, at: Vec3, radius: f32) {
        if self.perks.intercept > 0.0 {
            self.forge.sweeps.push((at, radius * self.perks.intercept));
        }
    }

    /// 내 폭발이 `i` 번 적에게 닿았다 — 피해를 준 다음에 부른다.
    pub(super) fn blast_hit(&mut self, i: usize) {
        let until = self.time + self.perks.crack;
        if self.perks.crack > 0.0 && self.enemies[i].guard > 0.0 {
            self.enemies[i].afflict.open_until = until;
        }
    }

    /// 요격 — 내 폭발에 닿은 적의 투사체를 지운다. 지워진 것은 터지지 않는다.
    pub(super) fn sweep(&mut self, flying: &mut Vec<Projectile>) {
        for (at, radius) in std::mem::take(&mut self.forge.sweeps) {
            flying.retain(|p| {
                let gone = p.owner.is_some() && p.pos.distance(at) <= radius + p.shot.size;
                if gone {
                    self.add_impact(p.pos, Vec3::Z, ImpactKind::Enemy);
                }
                !gone
            });
        }
    }

    /// 폭발 반응에 맞은 `i` 번 적에게 화상이 옮는다. `hops` 는 반응한 화상이 옮아온 횟수.
    pub(super) fn spread_burn(&mut self, i: usize, hops: u8) {
        if self.perks.chain_blast <= 0.0
            || hops >= SPREAD_MAX
            || !self.enemies[i].alive()
            || self.enemies[i].afflict.has(Element::Fire)
            || next_f32(&mut self.rng) >= self.perks.chain_blast
        {
            return;
        }
        let mut status = Status::new(Element::Fire, &Gear::default());
        status.left *= self.status_life();
        status.hops = hops + 1;
        self.enemies[i].afflict.infect(status);
        let at = self.enemies[i].bounds().center();
        self.sound_at(SoundEvent::StatusApplied(Element::Fire), at);
    }

    /// 실드가 받기 전의 피해 — 큰 피해는 절반만.
    pub(super) fn brace(&self, damage: i32) -> i32 {
        let over = self.perks.reactive * self.player.max_health as f32;
        if over > 0.0 && self.shield.now > 0.0 && damage as f32 > over {
            damage / 2
        } else {
            damage
        }
    }

    /// 실드가 막 깨졌다. 깨뜨린 피해의 나머지는 그대로 들어온다.
    pub(super) fn shield_broke(&mut self) {
        let now = self.time;
        if self.perks.adapt > 0.0 && now >= self.forge.adapt.1 {
            self.forge.adapt = (now + self.perks.adapt, now + ADAPT_WAIT);
            self.say(String::from("적응형 장갑 — 잠시 무적"));
        }
        let (damage, radius) = self.perks.nova;
        if radius <= 0.0 || now < self.forge.nova_ready {
            return;
        }
        self.forge.nova_ready = now + NOVA_WAIT;
        let radius = radius * (1.0 + self.perks.blast);
        let at = self.player.bounds().center();
        // 이펙트는 발밑에서 — 눈앞을 가리지 않는다
        let feet = self.player.pos + Vec3::Z * 0.2;
        self.add_impact(feet, Vec3::Z, ImpactKind::Quake(radius));
        self.sound_at(SoundEvent::ExplosionHeavy, at);
        self.blasted(at, radius);
        for i in self.near_enemies(at, radius, &[], u32::MAX) {
            // 벽 뒤는 막힌다
            if !self.clear_line(at, self.enemies[i].bounds().center()) {
                continue;
            }
            let d = self.enemies[i].pos.distance(at);
            self.strike(
                i,
                Hit {
                    damage: damage * (1.0 - 0.5 * (d / radius).min(1.0)),
                    from: at,
                    head: false,
                    source: Source::Reaction,
                },
            );
            self.blast_hit(i);
        }
    }

    /// 화력전 특전으로 다치지 않는 동안인가.
    pub(super) fn armored(&self) -> bool {
        self.time < self.forge.adapt.0 || self.forge.stand.is_some()
    }

    /// 쓰러지는 대신 버티고 선다.
    pub(super) fn make_stand(&mut self) {
        self.forge.stand = Some(self.time + self.perks.unyielding);
        let p = &mut self.player;
        p.health = 1;
        p.grapple = None;
        p.dodge = 0.0;
        p.vel = Vec3::ZERO;
        self.say(String::from("불굴의 의지 — 처치하면 살아난다"));
        self.sound(SoundEvent::ShieldBreak);
    }

    /// 「불굴의 의지」 로 버티는 남은 시간 (초).
    #[must_use]
    pub fn last_stand(&self) -> Option<f32> {
        self.forge.stand.map(|until| (until - self.time).max(0.0))
    }

    /// 버티는 동안에는 제자리에서 쏘기만 한다.
    pub(super) fn hold_ground(&self, c: &mut Controls) {
        if self.forge.stand.is_some() {
            c.walk = Vec2::ZERO;
            c.jump = false;
            c.jump_pressed = false;
            c.sprint = false;
            c.dodge = false;
            c.grapple = false;
        }
    }

    /// 적을 쓰러뜨렸다 ([`World::felled`]).
    pub(super) fn rally(&mut self) {
        if self.forge.stand.take().is_some() {
            let p = &mut self.player;
            let back = (p.max_health as f32 * REVIVE).round() as i32;
            p.health = p.health.max(back).max(1);
            self.say(String::from("불굴의 의지 — 다시 일어섰다"));
        }
        let (chance, share) = self.perks.siphon;
        if chance > 0.0 && self.shield.now < self.shield.max && next_f32(&mut self.rng) < chance {
            self.shield.now = (self.shield.now + self.shield.max * share).min(self.shield.max);
        }
    }

    pub(super) fn step_firepower(&mut self, dt: f32) {
        if self.last_stand() == Some(0.0) {
            self.forge.stand = None;
            self.fall(String::from("끝내 쓰러졌다"));
            return;
        }
        let p = &mut self.player;
        if self.forge.stand.is_some() {
            // 비서가 회복시켜도 처치해야만 살아난다
            p.health = 1;
        }
        if self.perks.mending <= 0.0
            || self.shield.now <= 0.0
            || p.health <= 0
            || p.health >= p.max_health
            || self.forge.stand.is_some()
        {
            self.forge.mend = 0.0;
            return;
        }
        self.forge.mend += p.max_health as f32 * self.perks.mending * dt;
        let whole = self.forge.mend.floor();
        self.forge.mend -= whole;
        p.health = (p.health + whole as i32).min(p.max_health);
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::sim::State;
    use crate::sim::gear::Gun;
    use crate::sim::perks::Perks;
    use crate::sim::rig::ShieldSpec;
    use crate::spec::{BlockSpec, EnemySpec, GameSpec, ShotSpec};

    const DT: f32 = 1.0 / 60.0;

    /// 열린 바닥, 소총 둘(불 · 물리), 체력 100 의 플레이어, `foes` 자리마다 가만히 있는 체력 400 의 적.
    pub(in crate::sim) fn world(perks: Perks, foes: &[[f32; 3]]) -> World {
        let mut spec = GameSpec::starter();
        spec.blocks.truncate(1);
        spec.player.spawn = [0.0; 3];
        spec.player.yaw_deg = 0.0;
        spec.player.health = 100;
        spec.weapons.truncate(2);
        for (w, element) in spec
            .weapons
            .iter_mut()
            .zip([Element::Fire, Element::Physical])
        {
            w.element = element;
            w.magazine = 100;
            w.pellets = 1;
        }
        let base = EnemySpec {
            health: 400,
            speed: 0.0,
            damage: 0,
            ..spec.enemies[0].clone()
        };
        spec.enemies = foes
            .iter()
            .map(|pos| EnemySpec {
                pos: *pos,
                ..base.clone()
            })
            .collect();
        let mut w = World::from_spec(&spec, 7);
        w.place.open = true;
        w.set_perks(perks);
        w.fill_shield();
        run(&mut w, 5, Controls::default());
        w
    }

    pub(in crate::sim) fn run(w: &mut World, n: u32, c: Controls) {
        for _ in 0..n {
            w.step(DT, &c);
        }
    }

    pub(in crate::sim) fn hit(w: &mut World, i: usize, weapon: usize, damage: f32) {
        let gear = w.gear[weapon];
        let gun = Gun::new(weapon, w.weapons[weapon].element, 1, &gear);
        w.strike(i, gun.hit(damage, Vec3::ZERO, false));
    }

    fn ward(amount: f32) -> Option<ShieldSpec> {
        Some(ShieldSpec {
            amount,
            wait: 60.0,
            fill: 1.0,
        })
    }

    fn grenade(w: &mut World, at: Vec3, radius: f32, owner: Option<usize>) {
        let shot = ShotSpec {
            speed: 10.0,
            blast_radius: radius,
            ..ShotSpec::hitscan()
        };
        let from = at + Vec3::Z * 0.5;
        let gun = owner.is_none().then(|| {
            let gear = w.gear[1];
            Gun::new(1, Element::Physical, 1, &gear)
        });
        w.launch((from, from), Vec3::NEG_Z, &shot, (40, 50.0), owner, gun);
    }

    #[test]
    fn blasts_grow_and_so_does_the_reaction() {
        for (blast, reached) in [(0.0, false), (0.3, true)] {
            let perks = Perks {
                blast,
                ..Perks::default()
            };
            let mut w = world(perks, &[[20.0, 0.0, 0.0], [20.0, 3.7, 0.0]]);
            hit(&mut w, 0, 0, 200.0);
            hit(&mut w, 0, 1, 1.0);
            assert_eq!(w.enemies[1].health < 400, reached, "반응");
            let mut w = world(perks, &[[20.0, 3.7, 0.0]]);
            grenade(&mut w, Vec3::new(20.0, 0.0, 0.0), 3.0, None);
            run(&mut w, 10, Controls::default());
            assert_eq!(w.enemies[0].health < 400, reached, "탄");
        }
    }

    /// 찍어도 되돌려도 남은 체력의 비율은 그대로다.
    #[test]
    fn more_health_and_shield_keep_the_share_that_was_left() {
        let mut w = world(Perks::default(), &[]);
        w.player.health = 50;
        let perks = Perks {
            health: 0.24,
            ward: ward(0.5),
            ward_boost: 0.6,
            ..Perks::default()
        };
        w.set_perks(perks);
        assert_eq!((w.player.health, w.player.max_health), (62, 124));
        assert_eq!(w.shield.max, (124.0_f32 * 0.8).round());
        assert_eq!(w.shield.now, 0.0);
        w.set_perks(perks);
        assert_eq!(w.player.health, 62);
        w.set_perks(Perks::default());
        assert_eq!((w.player.health, w.player.max_health), (50, 100));
    }

    #[test]
    fn steady_fire_settles_the_recoil_until_it_stops() {
        let mut w = world(
            Perks {
                warm_up: 0.6,
                ..Perks::default()
            },
            &[],
        );
        assert_eq!(w.heat(10.0), 1.0);
        for _ in 0..20 {
            w.time += 0.1;
            w.heat(10.0);
        }
        assert!((w.heat(10.0) - 0.4).abs() < 1e-5);
        w.player.weapon = 1;
        assert_eq!(w.heat(10.0), 1.0, "다른 무기");
        w.time += 1.0;
        assert_eq!(w.heat(10.0), 1.0, "멈췄다");
        w.time += 1.4;
        assert!(w.heat(1.0) < 0.5, "느린 총은 간격이 길어도 이어진다");
        // 실제로 쏠 때도 듣는다
        let kick = |warm_up: f32| {
            let perks = Perks {
                warm_up,
                ..Perks::default()
            };
            let mut w = world(perks, &[]);
            let fire = Controls {
                fire: true,
                ..Controls::default()
            };
            run(&mut w, 180, fire);
            w.player.kick
        };
        assert!(kick(0.6) < kick(0.0) * 0.6);
    }

    #[test]
    fn burning_spreads_through_explosions_but_not_forever() {
        let perks = Perks {
            chain_blast: 1.0,
            ..Perks::default()
        };
        let mut w = world(perks, &[[20.0, 0.0, 0.0], [20.0, 2.0, 0.0]]);
        let burning = |w: &World, i: usize| w.enemies[i].afflict.has(Element::Fire);
        hit(&mut w, 0, 0, 200.0);
        let mut hops = 0;
        let mut on = 0;
        while burning(&w, on) {
            w.enemies[0].health = 400;
            w.enemies[1].health = 400;
            hit(&mut w, on, 1, 1.0);
            assert!(!burning(&w, on), "반응한 화상은 사라진다");
            on = 1 - on;
            hops += 1;
        }
        assert_eq!(hops, 1 + u32::from(SPREAD_MAX));
        let mut plain = world(Perks::default(), &[[20.0, 0.0, 0.0], [20.0, 2.0, 0.0]]);
        hit(&mut plain, 0, 0, 200.0);
        hit(&mut plain, 0, 1, 1.0);
        assert!(!burning(&plain, 1));
    }

    #[test]
    fn the_reactive_armor_halves_only_big_hits_on_the_shield() {
        let perks = Perks {
            ward: ward(0.5),
            reactive: 0.15,
            ..Perks::default()
        };
        let mut w = world(perks, &[]);
        w.hit_for_test(15);
        assert_eq!(w.shield.now, 35.0, "넘지 않았다");
        w.hit_for_test(20);
        assert_eq!(w.shield.now, 25.0);
        w.shield.now = 0.0;
        w.hit_for_test(20);
        assert_eq!(w.player.health, 80, "실드가 없으면 그대로");
    }

    #[test]
    fn a_broken_shield_gives_a_short_invulnerability_once_in_a_while() {
        let perks = Perks {
            ward: ward(0.2),
            adapt: 1.5,
            ..Perks::default()
        };
        let mut w = world(perks, &[]);
        w.hit_for_test(30);
        assert_eq!((w.shield.now, w.player.health), (0.0, 90));
        w.hit_for_test(30);
        assert_eq!(w.player.health, 90);
        run(&mut w, 100, Controls::default());
        w.hit_for_test(10);
        assert_eq!(w.player.health, 80);
        w.fill_shield();
        w.hit_for_test(30);
        w.hit_for_test(10);
        assert_eq!(w.player.health, 60, "아직 다시 못 한다");
    }

    #[test]
    fn a_last_stand_ends_with_a_kill_or_with_death() {
        let perks = Perks {
            unyielding: 4.0,
            ..Perks::default()
        };
        let walk = Controls {
            walk: Vec2::new(1.0, 0.0),
            jump: true,
            jump_pressed: true,
            dodge: true,
            ..Controls::default()
        };
        for saved in [true, false] {
            let mut w = world(perks, &[[20.0, 0.0, 0.0]]);
            w.hit_for_test(9999);
            assert!(w.last_stand().is_some() && w.state == State::Playing);
            w.hit_for_test(9999);
            let at = w.player.pos;
            run(&mut w, 200, walk);
            assert!(w.player.pos.distance(at) < 0.05, "움직이지 못한다");
            assert!(w.inject(0.5, 1.0).is_err());
            w.player.health = 60;
            run(&mut w, 1, walk);
            assert_eq!(w.player.health, 1);
            if saved {
                hit(&mut w, 0, 1, 9999.0);
                assert_eq!((w.player.health, w.last_stand()), (30, None));
                run(&mut w, 60, walk);
                assert!(w.player.pos.distance(at) > 0.5);
                w.hit_for_test(9999);
            } else {
                run(&mut w, 60, walk);
            }
            assert_eq!((w.player.health, w.state), (0, State::Lost));
        }
        // 「아직이다」 와 대기 시간을 나눠 쓴다
        let both = Perks { defy: 0.3, ..perks };
        let mut w = world(both, &[]);
        w.hit_for_test(9999);
        assert_eq!((w.player.health, w.last_stand()), (30, None));
        run(&mut w, 150, Controls::default());
        w.hit_for_test(9999);
        assert_eq!(w.state, State::Lost);
    }

    #[test]
    fn my_own_blast_only_pushes() {
        for (blast_proof, safe) in [(0.0, false), (1.0, true)] {
            let perks = Perks {
                blast_proof,
                ..Perks::default()
            };
            let mut w = world(perks, &[[20.0, 0.0, 0.0]]);
            grenade(&mut w, Vec3::new(0.8, 0.0, 0.0), 3.0, None);
            run(&mut w, 6, Controls::default());
            assert_eq!(w.player.health == 100, safe);
            assert_eq!(w.player.threats.is_empty(), safe);
            assert!(w.player.vel.length() > 2.0, "밀려난다");
            // 적의 폭발은 그대로 아프다
            let before = w.player.health;
            let at = w.player.pos;
            grenade(&mut w, at + Vec3::X * 0.8, 3.0, Some(0));
            run(&mut w, 20, Controls::default());
            assert!(w.player.health < before);
        }
    }

    #[test]
    fn an_explosion_opens_a_guard_for_a_while() {
        let perks = Perks {
            crack: 3.0,
            ..Perks::default()
        };
        let mut w = world(perks, &[[20.0, 0.0, 0.0]]);
        w.enemies[0].guard = 0.9;
        w.enemies[0].yaw = std::f32::consts::PI;
        let took = |w: &mut World| {
            w.enemies[0].yaw = std::f32::consts::PI;
            let before = w.enemies[0].health;
            hit(w, 0, 1, 50.0);
            before - w.enemies[0].health
        };
        assert_eq!(took(&mut w), 5);
        grenade(&mut w, Vec3::new(18.5, 0.0, 0.0), 3.0, None);
        run(&mut w, 10, Controls::default());
        assert_eq!(took(&mut w), 50);
        run(&mut w, 190, Controls::default());
        assert_eq!(took(&mut w), 5);
    }

    #[test]
    fn my_blast_wipes_enemy_projectiles_nearby() {
        for (intercept, left) in [(0.0, 2), (1.0, 1)] {
            let perks = Perks {
                intercept,
                ..Perks::default()
            };
            let mut w = world(perks, &[[40.0, 0.0, 0.0]]);
            let slow = ShotSpec {
                speed: 0.5,
                ..ShotSpec::hitscan()
            };
            for x in [12.0, 18.0] {
                let at = Vec3::new(x, 0.0, 1.5);
                w.launch((at, at), Vec3::X, &slow, (5, 50.0), Some(0), None);
            }
            grenade(&mut w, Vec3::new(11.0, 0.0, 0.0), 3.0, None);
            run(&mut w, 10, Controls::default());
            assert_eq!(w.projectiles.len(), left, "{intercept}");
        }
    }

    #[test]
    fn a_kill_refills_part_of_the_shield() {
        let perks = Perks {
            ward: ward(0.5),
            siphon: (1.0, 0.3),
            ..Perks::default()
        };
        let mut w = world(perks, &[[20.0, 0.0, 0.0], [20.0, 9.0, 0.0]]);
        w.hit_for_test(30);
        hit(&mut w, 0, 1, 9999.0);
        assert_eq!(w.shield.now, 35.0);
        w.shield.now = 45.0;
        hit(&mut w, 1, 1, 9999.0);
        assert_eq!(w.shield.now, 50.0, "넘치지 않는다");
    }

    #[test]
    fn the_shield_mends_health_while_it_lasts() {
        let perks = Perks {
            ward: ward(0.2),
            mending: 0.05,
            ..Perks::default()
        };
        let mut w = world(perks, &[]);
        w.player.health = 50;
        run(&mut w, 121, Controls::default());
        assert_eq!(w.player.health, 60);
        w.shield.now = 0.0;
        run(&mut w, 120, Controls::default());
        assert_eq!(w.player.health, 60);
    }

    #[test]
    fn a_breaking_shield_bursts_around_the_player_but_not_through_walls() {
        let perks = Perks {
            ward: ward(0.2),
            nova: (80.0, 5.0),
            ..Perks::default()
        };
        let foes = [[3.0, 0.0, 0.0], [-3.0, 0.0, 0.0], [12.0, 0.0, 0.0]];
        let mut w = world(perks, &foes);
        w.add_block_for_test(&BlockSpec {
            center: [-1.5, 0.0, 2.0],
            size: [0.3, 8.0, 4.0],
            ..GameSpec::starter().blocks[0].clone()
        });
        w.hit_for_test(10);
        assert_eq!(w.enemies[0].health, 400, "아직 깨지지 않았다");
        w.hit_for_test(15);
        assert!(w.enemies[0].health < 370);
        assert_eq!((w.enemies[1].health, w.enemies[2].health), (400, 400));
        assert_eq!(w.player.health, 95);
        let left = w.enemies[0].health;
        w.fill_shield();
        w.hit_for_test(25);
        assert_eq!(w.enemies[0].health, left, "5초에 한 번");
    }
}
