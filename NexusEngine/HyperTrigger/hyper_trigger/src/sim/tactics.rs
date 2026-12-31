//! 특수전 특전이 싸움에 하는 일 — 상태와 전투 비서. 값은 [`super::perks::Perks`], 찍는 규칙은 `traits.rs`.
//!
//! | 때 | 자리 | 특전 |
//! |---|---|---|
//! | 상태를 건다 | [`World::status_life`] | 상태이상 효과 증가 |
//! | 비서의 탄이 맞음 | [`World::seed`] | 속성 탄창 |
//! | 비서가 쏠 적을 고름 | [`World::partner`] · [`World::assist`] | 드론 어시스트 |
//! | 비서가 회복 · 보호를 시작함 | [`World::first_aid`] | 응급 프로토콜 |
//!
//! **비서가 건 상태와 일으킨 반응은 내 것이 아니다** — 피해의 출처가 `Source::Smolder` · `Source::Assist` 라
//! 처치로 치지 않고 다른 특전이나 옵션을 일으키지 않는다. 비서가 건 상태를 내가 터뜨리면 그것은 내 반응이다.

use super::element::Status;
use super::shots::ImpactKind;
use super::{SoundEvent, World};
use crate::options::Gear;
use crate::spec::Element;
use nexus_core::Vec3;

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
        let (now, element, life) = (self.time, self.helper_element(), self.status_life());
        let e = &mut self.enemies[i];
        if !e.alive() {
            return;
        }
        let mut status = Status::new(element, &Gear::default());
        status.left *= life;
        status.helped = true;
        let full = e.gauge_full();
        if e.afflict.seed(status, amount(full), full, now) {
            let at = e.bounds().center();
            self.sound_at(SoundEvent::StatusApplied(element), at);
        }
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
    use super::super::firepower::tests::{hit, run, world};
    use super::super::helper::{GuardSpec, GunSpec, HealSpec, HelperSpec};
    use super::super::perks::Perks;
    use super::*;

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
}
