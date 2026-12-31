//! 특수전 특전이 싸움에 하는 일 — 상태와 전투 비서. 값은 [`super::perks::Perks`], 찍는 규칙은 `traits.rs`.
//!
//! | 때 | 자리 | 특전 |
//! |---|---|---|
//! | 상태를 건다 | [`World::status_life`] | 상태이상 효과 증가 |
//! | 비서의 탄이 맞음 | [`World::seed`] | 속성 탄창 |
//! | 비서가 쏠 적을 고름 | [`World::partner`] · [`World::assist`] | 드론 어시스트 |
//! | 비서가 곁에 있음 | [`World::scouted`] | 정찰 신호 |
//! | 상태가 다시 쌓임 | `World::stacks` (`sim/firepower.rs`) | 중첩 감염 |
//! | 상태에 걸린 적을 처치 | [`World::pay`] · [`World::spend_bonus`] | 성과급 |
//! | 비서가 회복 · 보호를 시작함 | [`World::first_aid`] | 응급 프로토콜 |
//!
//! **비서가 건 상태와 일으킨 반응은 내 것이 아니다** — 피해의 출처가 `Source::Smolder` · `Source::Assist` 라
//! 처치로 치지 않고 다른 특전이나 옵션을 일으키지 않는다. 비서가 건 상태를 내가 터뜨리면 그것은 내 반응이다.

use super::element::{Reaction, Source};
use super::shots::ImpactKind;
use super::{World, next_f32};
use crate::spec::Element;
use nexus_core::Vec3;

/// 「성과급」 을 다시 받기까지 (초).
const PAY_WAIT: f32 = 5.0;

/// 「성과급」 의 보너스 탄 — 무기를 바꿔도 남는다.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Bonus {
    /// 속성, 남은 발, 사라지는 시각.
    shots: Option<(Element, u32, f32)>,
    ready: f32,
}

/// 비서에게 고를 수 있는 속성 — 물리는 상태를 걸지 않는다.
const CHOICES: [Element; 4] = [Element::Fire, Element::Cold, Element::Shock, Element::Virus];

/// 고르지 않았을 때는 불.
#[must_use]
pub fn chosen(element: Option<Element>) -> Element {
    element.unwrap_or(CHOICES[0])
}

/// 다음 속성.
#[must_use]
pub fn next(element: Option<Element>) -> Element {
    let now = chosen(element);
    let at = CHOICES.iter().position(|e| *e == now).unwrap_or(0);
    CHOICES[(at + 1) % CHOICES.len()]
}

impl World {
    /// 비서가 쌓는 속성.
    pub(super) fn helper_element(&self) -> Element {
        chosen(self.perks.helper_element)
    }

    /// 상태가 이어지는 시간 (배).
    pub(super) fn status_life(&self) -> f32 {
        1.0 + self.perks.embers + self.perks.linger
    }

    /// 비서가 `i` 번 적에게 상태를 쌓는다. 내가 걸어 둔 상태를 밀어내거나 바꾸지 않는다.
    pub(super) fn seed(&mut self, i: usize, amount: impl FnOnce(f32) -> f32) {
        self.soak_with(i, self.helper_element(), true, amount);
    }

    /// 지금 비서가 `i` 번 적에게 쏘면 반응이 일어나는 속성.
    pub(super) fn partner(&self, i: usize) -> Option<Element> {
        if self.perks.assist <= 0.0 || self.time < self.assist_ready {
            return None;
        }
        let e = &self.enemies[i];
        e.afflict.statuses.iter().find_map(|s| match s.element {
            Element::Fire => Some(Element::Physical),
            // 방사능은 생체류에게 세고, 전자전은 기계를 멈춘다
            Element::Shock if e.organic => Some(Element::Fire),
            Element::Shock => Some(Element::Virus),
            Element::Virus => Some(Element::Shock),
            Element::Cold | Element::Physical => None,
        })
    }

    /// 「드론 어시스트」 — 비서의 탄이 맞은 다음 짝 속성의 반응을 일으킨다.
    pub(super) fn assist(&mut self, i: usize, with: Element) {
        self.assist_ready = self.time + self.perks.assist;
        if let Some(r) = self.enemies[i].afflict.spend(with) {
            self.react(r, i, (1.0, 1.0), None, false);
        }
    }

    /// 비서가 벽 너머로 알려 주는 적의 자리 — 보이는 적은 뺀다.
    #[must_use]
    pub fn scouted(&self) -> Vec<Vec3> {
        if self.perks.scout <= 0.0 || self.helper().is_none() {
            return Vec::new();
        }
        let eye = self.player.eye();
        (self.enemies.iter())
            .filter(|e| e.alive() && !e.turned(self.time))
            .map(|e| e.bounds().center())
            .filter(|at| at.distance(eye) <= self.perks.scout && !self.clear_line(eye, *at))
            .collect()
    }

    /// 「성과급」 — 상태에 걸린 적이나 반응으로 처치했다. 보너스 탄으로 처치한 것은 치지 않는다.
    pub(super) fn pay(&mut self, i: usize, source: Source) {
        let (chance, shots, seconds) = self.perks.pay;
        let now = self.time;
        let free = matches!(source, Source::Gun(g) if g.grant.is_some());
        if chance <= 0.0 || free || now < self.bonus.ready {
            return;
        }
        let on = self.enemies[i].afflict.statuses.last().map(|s| s.element);
        let by = self
            .reacted
            .filter(|(_, at)| source == Source::Reaction && *at >= now)
            .map(|(r, _)| match r {
                Reaction::Explosion => Element::Fire,
                Reaction::Emp | Reaction::Radiation => Element::Shock,
            });
        let Some(element) = on.or(by) else { return };
        if next_f32(&mut self.rng) < chance {
            self.bonus = Bonus {
                shots: Some((element, shots as u32, now + seconds)),
                ready: now + PAY_WAIT,
            };
            self.say(format!("성과급 — {} 탄", element.label()));
        }
    }

    /// 남은 보너스 탄.
    #[must_use]
    pub fn bonus_shots(&self) -> Option<(Element, u32)> {
        let left = self.bonus.shots.filter(|b| self.time < b.2);
        left.map(|(element, n, _)| (element, n))
    }

    /// 방아쇠 한 번에 보너스 탄 하나를 쓴다.
    pub(super) fn spend_bonus(&mut self) -> Option<Element> {
        let (element, n) = self.bonus_shots()?;
        self.bonus.shots = self
            .bonus
            .shots
            .filter(|_| n > 1)
            .map(|b| (element, n - 1, b.2));
        Some(element)
    }

    /// 「응급 프로토콜」 — 둘레의 깨어 있는 적에게 상태를 쌓는다.
    pub(super) fn first_aid(&mut self) {
        let (radius, share) = self.perks.aid;
        if radius <= 0.0 {
            return;
        }
        let at = self.player.bounds().center();
        self.add_impact(
            self.player.pos + Vec3::Z * 0.2,
            Vec3::Z,
            ImpactKind::Quake(radius),
        );
        for i in self.near_enemies(at, radius, &[], u32::MAX) {
            let e = &self.enemies[i];
            if e.alert && self.clear_line(at, e.bounds().center()) {
                self.seed(i, |full| full * share);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Controls;
    use super::super::element::Reaction;
    use super::super::element::Status;
    use super::super::firepower::tests::{hit, run, world};
    use super::super::helper::{GuardSpec, GunSpec, HealSpec, HelperSpec};
    use super::super::perks::Perks;
    use super::*;
    use crate::options::Gear;

    const FAR: [f32; 3] = [12.0, 0.0, 0.0];

    /// 깨어 있는 적들과 비서. `damage` 는 비서의 한 발.
    fn squad(perks: Perks, foes: &[[f32; 3]], damage: f32) -> World {
        let mut w = world(perks, foes);
        w.set_helper(Some(HelperSpec {
            heal: HealSpec {
                at: 0.5,
                amount: 0.2,
                seconds: 1.0,
                wait: 20.0,
            },
            guard: GuardSpec {
                cut: 0.25,
                foes: 1,
                seconds: 6.0,
                wait: 30.0,
            },
            gun: GunSpec {
                damage,
                rate: 2.0,
                range: 30.0,
            },
        }));
        for e in &mut w.enemies {
            e.alert = true;
            e.alerted_at = w.time;
        }
        w
    }

    fn infect(w: &mut World, i: usize, element: Element) {
        let status = Status::new(element, &Gear::default());
        w.enemies[i].afflict.infect(status);
    }

    fn has(w: &World, i: usize, element: Element) -> bool {
        w.enemies[i].afflict.has(element)
    }

    fn wait(w: &mut World, n: u32) {
        run(w, n, Controls::default());
    }

    #[test]
    fn the_choice_goes_around_without_physical() {
        let mut now = None;
        let mut seen = vec![chosen(now)];
        for _ in 0..3 {
            now = Some(next(now));
            seen.push(chosen(now));
        }
        assert_eq!(seen, CHOICES);
        assert_eq!(next(now), CHOICES[0]);
        assert!(CHOICES.iter().all(|e| e.status_seconds() > 0.0));
    }

    #[test]
    fn statuses_last_longer_and_reactions_reach_further() {
        let perks = Perks {
            linger: 0.6,
            wide: 0.3,
            ..Perks::default()
        };
        for (perks, left, reached) in [(Perks::default(), 5.0, false), (perks, 8.0, true)] {
            let mut w = world(perks, &[[20.0, 0.0, 0.0], [20.0, 3.7, 0.0]]);
            hit(&mut w, 0, 0, 200.0);
            assert!((w.enemies[0].afflict.statuses[0].left - left).abs() < 1e-3);
            hit(&mut w, 0, 1, 1.0);
            assert_eq!(w.enemies[1].health < 400, reached);
        }
    }

    #[test]
    fn the_helper_builds_the_chosen_status_faster_with_rank() {
        let ticks = |rounds: f32, element: Option<Element>| {
            let perks = Perks {
                rounds,
                helper_element: element,
                ..Perks::default()
            };
            let mut w = squad(perks, &[FAR], 4.0);
            let want = chosen(element);
            let n = (0..1200).find(|_| {
                wait(&mut w, 1);
                has(&w, 0, want)
            });
            (n, w)
        };
        assert!(ticks(0.0, None).0.is_none(), "특전이 없으면 쌓지 않는다");
        let (slow, fast) = (ticks(4.0, None).0, ticks(16.0, None).0);
        assert!(slow.unwrap() > fast.unwrap() * 2, "{slow:?} {fast:?}");
        let (n, w) = ticks(16.0, Some(Element::Virus));
        assert!(n.is_some() && !has(&w, 0, Element::Fire));
        assert!(w.enemies[0].angry <= w.time, "화를 돋우지 않는다");
    }

    #[test]
    fn the_helper_leaves_my_statuses_alone() {
        let perks = Perks {
            rounds: 1000.0,
            ..Perks::default()
        };
        // 자리가 다 찼으면 밀어내지 않는다
        let mut w = squad(perks, &[FAR], 1.0);
        infect(&mut w, 0, Element::Cold);
        infect(&mut w, 0, Element::Virus);
        w.seed(0, |full| full);
        assert!(has(&w, 0, Element::Cold) && has(&w, 0, Element::Virus));
        assert!(!has(&w, 0, Element::Fire));
        // 짝이 되는 상태가 있어도 스스로 터뜨리지 않는다
        let mut w = squad(perks, &[FAR], 1.0);
        infect(&mut w, 0, Element::Shock);
        w.seed(0, |full| full);
        assert!(has(&w, 0, Element::Shock) && has(&w, 0, Element::Fire));
        assert!(w.reaction().is_none());
        // 내가 건 화상은 내 것으로 남고 시간만 는다
        let mut w = squad(perks, &[FAR], 1.0);
        infect(&mut w, 0, Element::Fire);
        w.enemies[0].afflict.statuses[0].left = 1.0;
        w.seed(0, |full| full);
        let s = w.enemies[0].afflict.statuses[0];
        assert!(s.left > 4.0 && !s.helped);
    }

    #[test]
    fn the_helper_sets_off_reactions_after_a_wait() {
        let perks = Perks {
            assist: 4.0,
            ..Perks::default()
        };
        for (status, organic, want) in [
            (Element::Fire, false, Some(Reaction::Explosion)),
            (Element::Shock, false, Some(Reaction::Emp)),
            (Element::Shock, true, Some(Reaction::Radiation)),
            (Element::Virus, false, Some(Reaction::Emp)),
            (Element::Cold, false, None),
        ] {
            let mut w = squad(perks, &[FAR], 1.0);
            w.enemies[0].organic = organic;
            infect(&mut w, 0, status);
            wait(&mut w, 40);
            assert_eq!(w.reaction(), want, "{status:?}");
            assert_eq!(has(&w, 0, status), want.is_none());
        }
        // 대기 시간 — 그동안은 상태를 남겨 둔다
        let mut w = squad(perks, &[FAR], 1.0);
        infect(&mut w, 0, Element::Fire);
        wait(&mut w, 40);
        infect(&mut w, 0, Element::Fire);
        wait(&mut w, 120);
        assert!(has(&w, 0, Element::Fire));
        wait(&mut w, 120);
        assert!(!has(&w, 0, Element::Fire));
        // 없으면 일으키지 않는다
        let mut w = squad(Perks::default(), &[FAR], 1.0);
        infect(&mut w, 0, Element::Fire);
        wait(&mut w, 120);
        assert!(has(&w, 0, Element::Fire));
    }

    /// 상한 1번 — 비서가 한 것은 처치로 치지 않고 다른 특전을 일으키지 않는다.
    #[test]
    fn what_the_helper_does_never_counts_as_mine() {
        let perks = Perks {
            assist: 4.0,
            leech: 0.5,
            chain_blast: 1.0,
            crack: 3.0,
            combo: 1.0,
            ..Perks::default()
        };
        let mut w = squad(perks, &[FAR, [12.0, 2.0, 0.0]], 1.0);
        w.player.health = 60;
        w.enemies[1].guard = 0.5;
        w.enemies[0].health = 20;
        infect(&mut w, 0, Element::Fire);
        wait(&mut w, 40);
        assert!(!w.enemies[0].alive() && w.enemies[1].health < 400);
        assert_eq!(w.player.health, 60, "처치 회복이 없다");
        assert!(!has(&w, 1, Element::Fire), "연쇄 폭발이 없다");
        assert!(w.enemies[1].afflict.open_until <= w.time, "파쇄가 없다");
        assert_eq!(w.reaction_width(), 1.0);
        // 비서가 건 화상으로 쓰러져도
        for (helped, healed) in [(true, 60), (false, 100)] {
            let mut w = world(perks, &[FAR]);
            w.player.health = 60;
            w.enemies[0].health = 3;
            infect(&mut w, 0, Element::Fire);
            w.enemies[0].afflict.statuses[0].helped = helped;
            wait(&mut w, 40);
            assert!(!w.enemies[0].alive());
            assert_eq!(w.player.health, healed);
        }
    }

    #[test]
    fn my_own_shot_on_a_helper_status_is_my_reaction() {
        let perks = Perks {
            rounds: 1.0,
            leech: 0.5,
            ..Perks::default()
        };
        let mut w = squad(perks, &[FAR, [12.0, 2.0, 0.0]], 1.0);
        w.player.health = 60;
        w.seed(0, |full| full);
        assert!(w.enemies[0].afflict.statuses[0].helped);
        w.enemies[1].health = 5;
        hit(&mut w, 0, 1, 1.0);
        assert!(!w.enemies[1].alive());
        assert_eq!(w.player.health, 100);
    }

    #[test]
    fn helping_spreads_the_status_to_awake_enemies_nearby() {
        let foes = [[5.0, 0.0, 0.0], [0.0, 5.0, 0.0], [15.0, 0.0, 0.0]];
        for (share, applied) in [(0.5, false), (1.0, true)] {
            let perks = Perks {
                aid: (8.0, share),
                helper_element: Some(Element::Shock),
                ..Perks::default()
            };
            let mut w = squad(perks, &foes, 0.001);
            // 피해 0 인 탄도 맞은 것이라, 보호는 마지막에만 켠다
            let guarded = w.helper.unwrap().spec;
            let mut alone = guarded;
            alone.guard.foes = 99;
            w.set_helper(Some(alone));
            w.enemies[1].alert = false;
            w.enemies[1].yaw = std::f32::consts::FRAC_PI_2;
            w.enemies[1].sight_timer = 1e9;
            wait(&mut w, 200);
            assert!(!has(&w, 0, Element::Shock), "아직 돕지 않았다");
            w.player.health = 30;
            wait(&mut w, 2);
            assert_eq!(has(&w, 0, Element::Shock), applied);
            assert!(!has(&w, 1, Element::Shock), "자는 적");
            assert!(!has(&w, 2, Element::Shock), "먼 적");
            assert!(!w.enemies[1].alert);
            // 회복에 이어 보호를 시작하면 한 번 더 — 반씩 두 번이면 걸린다
            w.set_helper(Some(guarded));
            w.player.hurt = 0.5;
            wait(&mut w, 2);
            assert!(has(&w, 0, Element::Shock));
        }
    }

    /// 「집중」 — 비서가 내가 겨눈 적만 쏘고 상태가 빨리 쌓인다.
    #[test]
    fn focus_points_the_helper_where_i_aim() {
        let side = [4.0, 6.0, 0.0];
        let mut w = squad(Perks::default(), &[side, [20.0, 0.0, 0.0]], 10.0);
        let loot = crate::loot::tests::table();
        let mut a = crate::loot::Arsenal::new(&loot);
        a.traits.insert(String::from("focus"), 1);
        a.actives.push(String::from("focus"));
        w.set_skills(a.skills(&loot.traits));
        assert!(w.use_slot(0));
        wait(&mut w, 240);
        assert_eq!(w.enemies[0].health, 400);
        assert!(w.enemies[1].health < 400);
        assert!(has(&w, 1, Element::Fire));
    }

    #[test]
    fn the_helper_marks_enemies_behind_walls() {
        let perks = Perks {
            scout: 30.0,
            ..Perks::default()
        };
        let foes = [[12.0, 0.0, 0.0], [12.0, 12.0, 0.0], [45.0, 0.0, 0.0]];
        let mut w = squad(perks, &foes, 1.0);
        w.add_block_for_test(&crate::spec::BlockSpec {
            center: [8.0, 0.0, 2.0],
            size: [0.5, 6.0, 8.0],
            ..crate::spec::GameSpec::starter().blocks[0].clone()
        });
        let seen = w.scouted();
        assert_eq!(seen.len(), 1, "가려진 가까운 적만");
        assert!(seen[0].y.abs() < 0.1);
        w.set_helper(None);
        assert!(w.scouted().is_empty());
    }

    #[test]
    fn every_status_piles_up_three_times_and_reacts_harder() {
        let perks = Perks {
            stack: (3.0, 0.3),
            ..Perks::default()
        };
        let dealt = |perks: Perks, hits: u32| {
            let mut w = world(perks, &[FAR]);
            w.enemies[0].grow_for_test(100_000);
            for _ in 0..hits {
                hit(&mut w, 0, 0, 200.0);
            }
            let stacks = w.enemies[0].afflict.statuses[0].stacks;
            let before = w.enemies[0].health;
            hit(&mut w, 0, 1, 1.0);
            (stacks, before - w.enemies[0].health)
        };
        let (one, plain) = dealt(Perks::default(), 5);
        let (three, hard) = dealt(perks, 5);
        assert_eq!((one, three), (1, 3));
        assert!((f64::from(hard) / f64::from(plain) - 1.6).abs() < 0.03);
        // 한기는 깊어지고, 비서가 쌓는 것은 겹치지 않는다
        let mut w = world(perks, &[FAR]);
        let mut s = Status::new(Element::Cold, &Gear::default());
        w.enemies[0].afflict.infect(s);
        let slow = w.enemies[0].pace(w.time, 0.0);
        s.stacks = 3;
        w.enemies[0].afflict.infect(s);
        assert!(w.enemies[0].pace(w.time, 0.0) < slow);
        for _ in 0..5 {
            w.seed(0, |full| full);
        }
        let fire = |s: &&Status| s.element == Element::Fire;
        let statuses = &w.enemies[0].afflict.statuses;
        assert_eq!(statuses.iter().find(fire).unwrap().stacks, 1);
    }

    #[test]
    fn a_status_kill_pays_with_shots_that_infect() {
        let perks = Perks {
            pay: (1.0, 2.0, 10.0),
            ..Perks::default()
        };
        let foes = [FAR, [20.0, 8.0, 0.0], [20.0, -8.0, 0.0]];
        let mut w = world(perks, &foes);
        hit(&mut w, 1, 1, 5000.0);
        assert_eq!(w.bonus_shots(), None, "상태 없이");
        infect(&mut w, 0, Element::Cold);
        hit(&mut w, 0, 1, 5000.0);
        assert_eq!(w.bonus_shots(), Some((Element::Cold, 2)));
        // 다른 무기로 쏴도 그 상태가 걸린다
        let to = w.enemies[2].bounds().center() - w.player.eye();
        w.player.yaw = to.y.atan2(to.x);
        w.player.pitch = to.z.atan2(to.truncate().length());
        w.player.weapon = 0;
        let gun = crate::spec::WeaponSpec {
            damage: 1,
            spread_deg: 0.0,
            shot: crate::spec::ShotSpec::hitscan(),
            ..w.weapons[0].clone()
        };
        w.fire_player(&gun, false, 1.0);
        assert!(has(&w, 2, Element::Cold));
        assert_eq!(w.bonus_shots(), Some((Element::Cold, 1)));
        wait(&mut w, 610);
        assert_eq!(w.bonus_shots(), None);
    }

    #[test]
    fn bonus_shots_do_not_pay_again() {
        let perks = Perks {
            pay: (1.0, 1.0, 10.0),
            ..Perks::default()
        };
        let mut w = world(perks, &[FAR]);
        infect(&mut w, 0, Element::Cold);
        let gear = w.gear[1];
        let gun = super::super::gear::Gun::new(1, Element::Physical, 1, &gear);
        let mut blow = gun.hit(5000.0, Vec3::ZERO, false);
        if let Source::Gun(pull) = &mut blow.source {
            pull.grant = Some(Element::Cold);
        }
        w.strike(0, blow);
        assert!(!w.enemies[0].alive());
        assert_eq!(w.bonus_shots(), None);
    }
}
