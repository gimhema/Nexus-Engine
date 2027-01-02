//! 전투 비서 — 어깨 앞에 떠서 따라다니며 돕는다. 수치는 `nest.json` 의 `companion`, 설계는 `NEST_DESIGN.md` 6장.
//!
//! | | |
//! |---|---|
//! | 회복 | 체력이 `heal.at` 아래로 내려가면 조금씩 채운다. 소모품의 회복과 따로 돈다 |
//! | 보호 | 여럿이나 보스에게 맞으면 한동안 받는 피해를 줄인다 |
//! | 사격 | 약하다. **이미 깨어 있는 적만** 쏜다 — 몰래 다가가는 것을 망치지 않게. 적의 화를 돋우지도 않는다 |
//!
//! 상태를 쌓고 반응을 일으키는 것은 특수전 특전이다 (`sim/tactics.rs`).
//!
//! 적은 비서를 노리지 않고, 비서는 다치지 않는다. 대기실에는 나오지 않는다.

use nexus_core::Vec3;
use serde::Deserialize;

use super::element::{Hit, Source};
use super::{SoundEvent, State, TRACER_LIFE, Tracer, World, next_f32};
use crate::spec::Element;

/// 이보다 멀어지면 (다시 시작·쉼터) 날아오지 않고 곁에 나타난다 (m).
const SNAP: f32 = 14.0;
/// 곁의 자리로 다가가는 빠르기 (1/초).
const FOLLOW: f32 = 7.0;
/// 싸우고 있는 적으로 치는 거리 (m).
const FIGHT: f32 = 40.0;
/// 처음 도울 수 있을 때까지 (초).
const WARM_UP: f32 = 3.0;
const HIT_CHANCE: f32 = 0.8;
/// 플레이어가 맞힌 적을 이만큼 같이 쏜다 (초).
const FOLLOW_FIRE: f32 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HealSpec {
    /// 체력이 이 비율 아래로 내려가면.
    pub at: f32,
    /// 최대 체력의 이만큼을.
    pub amount: f32,
    pub seconds: f32,
    /// 다음까지 (초).
    pub wait: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuardSpec {
    /// 받는 피해를 이만큼 덜어 준다.
    pub cut: f32,
    /// 깨어 있는 적이 이만큼 있거나 보스가 있을 때.
    pub foes: usize,
    pub seconds: f32,
    pub wait: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GunSpec {
    pub damage: f32,
    /// 초당 발수.
    pub rate: f32,
    pub range: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HelperSpec {
    pub heal: HealSpec,
    pub guard: GuardSpec,
    pub gun: GunSpec,
}

impl HelperSpec {
    /// 회복량과 사격 피해를 `by` 배로.
    #[must_use]
    pub fn grown(mut self, by: f32) -> Self {
        self.heal.amount = (self.heal.amount * by).min(1.0);
        self.gun.damage *= by;
        self
    }

    /// # Errors
    /// 수치가 말이 되지 않으면.
    pub fn check(&self) -> Result<(), String> {
        let (h, g, s) = (&self.heal, &self.guard, &self.gun);
        let part = |v: f32| v > 0.0 && v < 1.0;
        let plus = |v: f32| v > 0.0 && v.is_finite();
        let good = part(h.at)
            && plus(h.amount)
            && h.amount <= 1.0
            && part(g.cut)
            && [
                h.seconds, h.wait, g.seconds, g.wait, s.damage, s.rate, s.range,
            ]
            .into_iter()
            .all(plus);
        good.then_some(())
            .ok_or_else(|| String::from("전투 비서의 수치가 맞지 않는다"))
    }
}

/// 떠 있는 비서.
#[derive(Clone, Copy, Debug)]
pub struct Helper {
    pub spec: HelperSpec,
    pub pos: Vec3,
    pub prev_pos: Vec3,
    pub fired_at: f32,
    cooldown: f32,
    /// 회복 — 끝나는 시각과 아직 1 이 안 된 체력, 다시 할 수 있는 시각.
    heal_until: f32,
    rest: f32,
    heal_ready: f32,
    guard_until: f32,
    guard_ready: f32,
}

/// 지금 하는 일 — 화면에 알릴 것.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Duty {
    Healing,
    /// 보호가 남은 초와 비율.
    Guarding(f32, f32),
    Ready,
    /// 다음 회복까지 남은 초와, 차오른 비율.
    Resting(f32, f32),
}

impl World {
    /// 비서를 데려온다. 이미 있으면 수치만 바꾼다.
    pub fn set_helper(&mut self, spec: Option<HelperSpec>) {
        let at = self.beside();
        self.helper = spec.map(|spec| match self.helper {
            Some(h) => Helper { spec, ..h },
            None => Helper {
                spec,
                pos: at,
                prev_pos: at,
                fired_at: f32::NEG_INFINITY,
                cooldown: 0.0,
                heal_until: f32::NEG_INFINITY,
                rest: 0.0,
                heal_ready: self.time + WARM_UP,
                guard_until: f32::NEG_INFINITY,
                guard_ready: self.time + WARM_UP,
            },
        });
    }

    /// 비서가 있는 게임인가.
    pub(super) fn companion(&self) -> bool {
        self.helper.is_some()
    }

    /// 곁에 있는 비서 — 대기실에서는 없다.
    #[must_use]
    pub fn helper(&self) -> Option<&Helper> {
        self.helper.as_ref().filter(|_| !self.place.peaceful)
    }

    #[must_use]
    pub fn helper_duty(&self) -> Option<Duty> {
        let h = self.helper()?;
        let now = self.time;
        Some(if now < h.heal_until {
            Duty::Healing
        } else if now < h.guard_until {
            let left = h.guard_until - now;
            Duty::Guarding(left, left / h.spec.guard.seconds)
        } else if now < h.heal_ready {
            let left = h.heal_ready - now;
            Duty::Resting(left, (1.0 - left / h.spec.heal.wait).clamp(0.0, 1.0))
        } else {
            Duty::Ready
        })
    }

    /// 비서가 막아 주는 동안 받는 피해 (배).
    pub(super) fn sheltered(&self) -> f32 {
        self.helper()
            .filter(|h| self.time < h.guard_until)
            .map_or(1.0, |h| 1.0 - h.spec.guard.cut)
    }

    /// 비서가 있을 자리 — 왼쪽 어깨 앞. 벽이 있으면 그 앞까지.
    fn beside(&self) -> Vec3 {
        let p = &self.player;
        let (sin, cos) = p.yaw.sin_cos();
        let (ahead, left) = (Vec3::new(cos, sin, 0.0), Vec3::new(-sin, cos, 0.0));
        let off = ahead * 2.8 + left * 1.05 + Vec3::Z * 0.75;
        let dir = off.normalize();
        let eye = p.eye();
        let (t, _) = self.trace(eye, dir, off.length() + 0.3, &[]);
        eye + dir * (t - 0.3).clamp(0.2, off.length())
    }

    pub(super) fn step_helper(&mut self, dt: f32) {
        let now = self.time;
        let want = self.beside();
        let Some(mut h) = self.helper else { return };
        h.prev_pos = h.pos;
        if h.pos.distance(want) > SNAP {
            h.pos = want;
            h.prev_pos = want;
        } else {
            h.pos = want + (h.pos - want) * (-FOLLOW * dt).exp();
        }
        h.cooldown -= dt;
        if self.player.health <= 0 || self.state != State::Playing {
            h.heal_until = f32::NEG_INFINITY;
            self.helper = Some(h);
            return;
        }

        let HelperSpec { heal, guard, gun } = h.spec;
        let p = &mut self.player;
        if now < h.heal_until {
            h.rest += p.max_health as f32 * heal.amount / heal.seconds * dt;
            let more = h.rest.floor();
            h.rest -= more;
            p.health = (p.health + more as i32).min(p.max_health);
        } else if now >= h.heal_ready && (p.health as f32) < p.max_health as f32 * heal.at {
            h.heal_until = now + heal.seconds;
            h.heal_ready = now + heal.wait;
            h.rest = 0.0;
            self.sound(SoundEvent::Nest("companion_heal"));
            self.first_aid();
        }

        let from = h.pos;
        let me = self.player.pos;
        let mut foes: Vec<(f32, usize)> = (self.enemies.iter().enumerate())
            .filter(|(_, e)| e.alive() && e.alert && !e.turned(now))
            .map(|(i, e)| (e.pos.distance(me), i))
            .filter(|(d, _)| *d <= FIGHT)
            .collect();
        foes.sort_by(|a, b| a.0.total_cmp(&b.0));
        let boss = foes.iter().any(|(_, i)| self.enemies[*i].boss());
        if now >= h.guard_ready && self.player.hurt > 0.0 && (boss || foes.len() >= guard.foes) {
            h.guard_until = now + guard.seconds;
            h.guard_ready = now + guard.wait;
            self.sound(SoundEvent::Nest("companion_buff"));
            self.first_aid();
        }

        if h.cooldown <= 0.0 {
            // 플레이어가 쏘던 적부터, 없으면 가까운 적
            let shared = self
                .last_hit
                .filter(|(_, at)| now - at < FOLLOW_FIRE)
                .map(|l| l.0);
            let first = foes.iter().position(|(_, i)| Some(*i) == shared);
            if let Some(k) = first {
                let one = foes.remove(k);
                foes.insert(0, one);
            }
            // 「집중」 — 내 조준점의 적만
            let focus = self.boost().focus > 0.0;
            if let Some(i) = self.aimed_enemy(gun.range + 10.0).filter(|_| focus) {
                foes = vec![(0.0, i)];
            }
            let seen = |i: &usize| {
                let to = self.enemies[*i].bounds().center();
                to.distance(from) <= gun.range && self.clear_line(from, to)
            };
            // 반응을 일으킬 수 있는 적이 먼저
            let ready = (foes.iter())
                .filter_map(|(_, i)| Some((*i, self.partner(*i)?)))
                .find(|(i, _)| seen(i))
                .map(|(i, with)| (i, Some(with)));
            let target = ready.or_else(|| {
                let any = foes.iter().map(|f| f.1).find(seen)?;
                Some((any, None))
            });
            if let Some((i, with)) = target {
                h.cooldown = 1.0 / gun.rate;
                h.fired_at = now;
                self.helper_shot(i, from, gun.damage, with);
            } else {
                // 볼 것이 없으면 잠시 쉰다 — 매 tick 훑지 않게
                h.cooldown = 0.2;
            }
        }
        self.helper = Some(h);
    }

    /// `with` 는 「드론 어시스트」 의 속성 — 그 탄은 빗나가지 않는다.
    fn helper_shot(&mut self, i: usize, from: Vec3, damage: f32, with: Option<Element>) {
        let to = self.enemies[i].bounds().center();
        let dir = (to - from).normalize_or(Vec3::X);
        let hit = next_f32(&mut self.rng) < HIT_CHANCE || with.is_some();
        let rounds = self.perks.rounds + self.boost().focus;
        let element = with.or_else(|| (rounds > 0.0).then(|| self.helper_element()));
        let mut wide = || (next_f32(&mut self.rng) - 0.5) * 1.6;
        let miss = Vec3::new(wide(), wide(), wide());
        let end = if hit { to } else { to + miss };
        self.tracers.push(Tracer {
            from: from + dir * 0.2,
            to: end,
            life: TRACER_LIFE,
            mine: false,
            color: element.map_or([0.6, 1.0, 0.8], Element::color),
            shooter: None,
        });
        self.sound_at(SoundEvent::Nest("companion_fire"), from);
        if hit {
            // 총처럼 플레이어 레벨을 따라간다 — 안 그러면 뒤로 갈수록 쓸모없다
            let grown = self.might();
            let hit = Hit {
                damage: damage * grown,
                from,
                head: false,
                source: Source::Helper,
            };
            let kind = self.strike(i, hit);
            self.add_impact(end, -dir, kind);
            self.mark_foe(i);
            if let Some(with) = with {
                self.assist(i, with);
            } else if rounds > 0.0 {
                self.seed(i, |_| damage * grown * rounds);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Controls;
    use super::*;
    use crate::spec::GameSpec;

    const DT: f32 = 1.0 / 60.0;

    fn spec() -> HelperSpec {
        HelperSpec {
            heal: HealSpec {
                at: 0.5,
                amount: 0.2,
                seconds: 2.0,
                wait: 20.0,
            },
            guard: GuardSpec {
                cut: 0.25,
                foes: 1,
                seconds: 6.0,
                wait: 30.0,
            },
            gun: GunSpec {
                damage: 4.0,
                rate: 2.0,
                range: 30.0,
            },
        }
    }

    /// 탁 트인 곳에 서로 보이는 적 하나 — 적은 움직이지도 쏘지도 않는다.
    fn world() -> World {
        let mut g = GameSpec::starter();
        g.blocks.retain(|b| b.center[2] + b.size[2] * 0.5 < 0.2);
        g.props.clear();
        g.enemies.truncate(1);
        g.enemies[0].speed = 0.0;
        g.enemies[0].damage = 0;
        let mut w = World::from_spec(&g, 3);
        w.place.open = true;
        w.enemies[0].pos = w.player.pos + Vec3::new(12.0, 0.0, 0.0);
        w.enemies[0].grow_for_test(500);
        w.player.yaw = 0.0;
        w.set_helper(Some(spec()));
        w
    }

    fn run(w: &mut World, seconds: f32) {
        for _ in 0..(seconds / DT).round() as u32 {
            w.step(DT, &Controls::default());
        }
    }

    #[test]
    fn it_heals_once_when_health_runs_low_then_rests() {
        let mut w = world();
        w.enemies.clear();
        run(&mut w, WARM_UP + 0.1);
        let max = w.player.max_health;
        assert_eq!(w.helper_duty(), Some(Duty::Ready));
        w.player.health = max * 6 / 10;
        run(&mut w, 1.0);
        assert_eq!(w.player.health, max * 6 / 10, "아직 넉넉하다");
        w.player.health = max * 3 / 10;
        run(&mut w, 0.5);
        assert_eq!(w.helper_duty(), Some(Duty::Healing));
        run(&mut w, 3.0);
        let healed = w.player.health - max * 3 / 10;
        assert!((healed - max / 5).abs() <= 1, "{healed}");
        assert!(matches!(w.helper_duty(), Some(Duty::Resting(..))));
        let now = w.player.health;
        run(&mut w, 5.0);
        assert_eq!(w.player.health, now.min(max), "쉬는 동안에는 돕지 못한다");
        // 쓰러진 사람을 일으키지는 못한다
        w.player.health = 0;
        run(&mut w, 20.0);
        assert_eq!(w.player.health, 0);
    }

    #[test]
    fn it_shoots_only_what_is_already_awake_and_never_draws_anger() {
        let mut w = world();
        w.enemies[0].yaw = 0.0;
        w.enemies[0].sight_timer = 1e9;
        run(&mut w, 2.0);
        assert!(!w.enemies[0].alert && w.enemies[0].health == 500);
        w.enemies[0].alert = true;
        w.enemies[0].alerted_at = w.time;
        run(&mut w, 5.0);
        let hurt = 500 - w.enemies[0].health;
        assert!((4..=44).contains(&hurt), "약하게: {hurt}");
        assert!(w.enemies[0].angry <= w.time);
        // 대기실에서는 나오지 않는다
        w.place.peaceful = true;
        assert!(w.helper().is_none() && w.helper_duty().is_none());
    }

    #[test]
    fn it_shelters_for_a_while_after_a_hit() {
        let mut w = world();
        run(&mut w, WARM_UP + 0.1);
        w.enemies[0].alert = true;
        w.enemies[0].alerted_at = w.time;
        let hit = |w: &mut World| {
            w.player.health = w.player.max_health;
            w.hurt_player(20, Some(0), Vec3::ZERO);
            w.player.max_health - w.player.health
        };
        assert_eq!(hit(&mut w), 20);
        run(&mut w, 0.1);
        assert!(matches!(w.helper_duty(), Some(Duty::Guarding(..))));
        assert_eq!(hit(&mut w), 15);
        run(&mut w, 6.5);
        assert_eq!(hit(&mut w), 20, "끝났다");
        run(&mut w, 0.1);
        assert_eq!(hit(&mut w), 20, "쉬는 중");
    }

    #[test]
    fn it_keeps_beside_the_player_and_out_of_walls() {
        let mut w = world();
        run(&mut w, 1.0);
        let near = |w: &World| w.helper().unwrap().pos.distance(w.player.eye());
        assert!((2.0..4.0).contains(&near(&w)), "{}", near(&w));
        w.player.pos += Vec3::X * 30.0;
        run(&mut w, 0.1);
        assert!(near(&w) < 4.0, "멀어지면 곁에 나타난다");
        // 수치만 바꾸면 기다리던 시간은 그대로다
        w.helper.as_mut().unwrap().heal_ready = w.time + 9.0;
        w.set_helper(Some(spec()));
        assert!(matches!(w.helper_duty(), Some(Duty::Resting(..))));
    }
}
