//! 대형 액티브의 규칙 — 「용의 지팡이」 · 「연막」 · 「제트모드」. 틀은 `actives.rs`, 숫자는 `traits.json`.
//!
//! | 액티브 | 규칙 |
//! |---|---|
//! | 용의 지팡이 | 잠깐 모은 뒤 조준한 직선을 태운다. 적은 꿰뚫고 벽은 못 뚫는다. 그동안 느리고 총을 쏘지 못한다 |
//! | 연막 | 발밑에 남는다. 안에 있으면 적이 나를 잊는다. 코앞의 적과, 안에서 쏜 직후는 예외 |
//! | 제트모드 | 점프로 오르고 앉기로 내린다. 땅에서 정한 높이까지. 맞을 공격을 정한 횟수만큼 흘린다 |

use nexus_core::Vec3;

use super::cues::Cue;
use super::element::{Hit, Source};
use super::shots::ImpactKind;
use super::{Controls, SoundEvent, World};

/// 불줄기가 태우는 간격 (초).
const BURN_EVERY: f32 = 0.1;
/// 연막 안에서도 들키는 거리 (m)와, 쏜 뒤 들켜 있는 시간 (초).
const SMOKE_NOTICE: f32 = 3.0;
const SMOKE_REVEAL: f32 = 1.5;
/// 한 번 흘리면 이만큼은 이어지는 공격도 함께 흘린다 (초) — 산탄이 횟수를 다 쓰지 않게.
const JET_GRACE: f32 = 0.3;

/// 깔아 둔 연막.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Smoke {
    pub pos: Vec3,
    pub radius: f32,
    pub from: f32,
    pub until: f32,
}

impl World {
    /// 지팡이를 쓰는 중 — 모은 정도(0 ~ 1)와, 뿜고 있으면 줄기의 끝.
    #[must_use]
    pub fn staff(&self) -> Option<(f32, Option<Vec3>)> {
        let ([charge, _, range, _], gone, _) = self.running("dragon_staff")?;
        let end = (gone >= charge).then(|| {
            let (eye, dir) = (self.player.eye(), self.player.forward());
            eye + dir * self.wall_ahead(eye, dir, range)
        });
        Some(((gone / charge.max(0.01)).min(1.0), end))
    }

    /// 적을 뺀 첫 벽까지의 거리.
    fn wall_ahead(&self, eye: Vec3, dir: Vec3, range: f32) -> f32 {
        let all: Vec<usize> = (0..self.enemies.len()).collect();
        self.trace(eye, dir, range, &all).0
    }

    /// 지팡이의 한 tick.
    pub(super) fn burn_line(&mut self, v: [f32; 4], gone: f32, seconds: f32, dt: f32) {
        const WIDTH: f32 = 0.35;
        let [charge, damage, range, _] = v;
        let (now, before) = (gone - charge, gone - charge - dt);
        if now < 0.0 {
            return;
        }
        if before < 0.0 {
            self.sound(SoundEvent::Nest("skill_staff"));
        }
        // 때리는 횟수를 정해 두어 모두 맞으면 표의 피해가 된다
        let times = ((seconds - charge) / BURN_EVERY).round().max(1.0);
        let count = |t: f32| ((t / BURN_EVERY).floor() + 1.0).clamp(0.0, times);
        let due = count(now) - if before < 0.0 { 0.0 } else { count(before) };
        if due <= 0.0 {
            return;
        }
        let (eye, dir) = (self.player.eye(), self.player.forward());
        let reach = self.wall_ahead(eye, dir, range);
        for i in 0..self.enemies.len() {
            let e = &self.enemies[i];
            if !e.alive() || e.turned(self.time) {
                continue;
            }
            let Some(t) = e.bounds().grown(WIDTH).ray(eye, dir).filter(|t| *t < reach) else {
                continue;
            };
            let hit = Hit {
                damage: damage / times * due,
                from: eye,
                head: false,
                source: Source::Reaction,
            };
            let kind = self.strike(i, hit);
            self.add_impact(eye + dir * t, -dir, kind);
        }
        if reach < range {
            self.add_impact(eye + dir * reach, -dir, ImpactKind::Wall);
        }
    }

    /// 발밑에 연막을 깐다. 하나만 남는다.
    pub(super) fn lay_smoke(&mut self, radius: f32, seconds: f32) {
        let pos = self.player.pos;
        let floor = self.ground_below(pos + Vec3::Z * 0.5, 30.0);
        self.smoke = Some(Smoke {
            pos: pos.with_z(floor.unwrap_or(pos.z)),
            radius,
            from: self.time,
            until: self.time + seconds,
        });
        self.sound(SoundEvent::Nest("skill_smoke"));
    }

    /// 지금 남아 있는 연막.
    #[must_use]
    pub fn smoke(&self) -> Option<Smoke> {
        self.smoke.filter(|s| self.time < s.until)
    }

    /// 연막에 숨어 `from` 에 있는 적이 나를 볼 수 없는가.
    pub(super) fn unseen(&self, from: Vec3) -> bool {
        let p = &self.player;
        self.smoke()
            .is_some_and(|s| p.pos.distance(s.pos) <= s.radius)
            && from.distance(p.pos) > SMOKE_NOTICE
            && self.time - p.fired_at >= SMOKE_REVEAL
            && self.staff().is_none()
    }

    /// 제트모드로 떠오른다.
    pub(super) fn take_off(&mut self) {
        self.cut_loose();
        self.player.vel.z = self.player.vel.z.max(5.0);
        self.cue(Cue::Dash, [0.4, 0.8, 1.0]);
        self.sound(SoundEvent::AirJump);
    }

    /// 제트모드가 아직 공격을 흘려 주는가.
    pub(super) fn jet_guards(&self) -> bool {
        self.running("jet_mode").is_some() && self.skill_count() < self.boost().slips
    }

    /// 제트모드로 한 번 흘렸다.
    pub(super) fn jet_slip(&mut self) {
        self.tally(1.0, f32::MAX);
        self.agility.cover(self.time + JET_GRACE);
        if !self.jet_guards() {
            self.say(String::from("제트모드 — 이제 맞는다"));
        }
    }

    /// 나는 동안의 위아래 속도. 날고 있지 않으면 `None`.
    pub(super) fn lift(&self, c: &Controls) -> Option<f32> {
        let top = self.boost().ceiling;
        if top <= 0.0 || self.player.grapple.is_some() {
            return None;
        }
        let want = f32::from(u8::from(c.jump)) - f32::from(u8::from(c.crouch));
        let at = self.player.pos;
        // 발밑에 땅이 없으면 더 오르지 못한다
        let floor = self.ground_below(at + Vec3::Z * 0.5, top + 0.5);
        let room = floor.map_or(0.0, |z| top - (at.z - z));
        let speed = self.player.speed * 1.4;
        // 천장에 가까워지면 천천히 멈춘다
        Some((want * speed).min(room.max(0.0) * 4.0))
    }
}

#[cfg(test)]
mod tests {
    use super::super::actives::tests::{fire, load, press, wait};
    use super::super::firepower::tests::{run, world};
    use super::super::perks::Perks;
    use super::*;

    const FAR: [f32; 3] = [12.0, 0.0, 0.0];

    fn ready(id: &str, foes: &[[f32; 3]]) -> World {
        let mut w = world(Perks::default(), foes);
        load(&mut w, &[id]);
        for e in &mut w.enemies {
            e.health = 100_000;
            e.max_health = 100_000;
        }
        w
    }

    fn lost(w: &World, i: usize) -> i32 {
        w.enemies[i].max_health - w.enemies[i].health
    }

    #[test]
    fn the_staff_charges_then_burns_everything_on_the_line() {
        let mut w = ready("dragon_staff", &[FAR, [20.0, 0.0, 0.0], [12.0, 5.0, 0.0]]);
        press(&mut w);
        assert!(matches!(w.staff(), Some((k, None)) if k < 0.2));
        wait(&mut w, 0.4);
        assert_eq!(lost(&w, 0), 0, "모으는 동안");
        assert_eq!(fire(&mut w, 0.3), 0, "총은 쏘지 못한다");
        wait(&mut w, 1.0);
        assert!(matches!(w.staff(), Some((_, Some(_)))));
        wait(&mut w, 2.0);
        assert!(w.staff().is_none());
        // 표의 피해 700 — 정수로 깎이며 조금 달라질 수 있다
        for i in [0, 1] {
            assert!((650..=750).contains(&lost(&w, i)), "{i}: {}", lost(&w, i));
        }
        assert_eq!(lost(&w, 2), 0, "옆에 선 적");
        assert!(fire(&mut w, 0.5) > 0);
    }

    #[test]
    fn the_staff_stops_at_walls_and_slows_the_walk() {
        let mut w = ready("dragon_staff", &[FAR]);
        let wall = super::super::Aabb {
            min: Vec3::new(6.0, -3.0, 0.0),
            max: Vec3::new(6.5, 3.0, 4.0),
        };
        w.blocks.push(wall);
        press(&mut w);
        assert!(w.boost().pace < 0.0);
        wait(&mut w, 3.2);
        assert_eq!(lost(&w, 0), 0);
    }

    #[test]
    fn enemies_forget_the_player_inside_smoke() {
        let mut w = ready("smoke", &[FAR]);
        assert!(w.enemies[0].alert);
        press(&mut w);
        wait(&mut w, 0.5);
        assert!(!w.enemies[0].alert && !w.enemies[0].sees_player);
        // 쏘면 잠깐 들킨다
        fire(&mut w, 0.2);
        wait(&mut w, 0.5);
        assert!(w.enemies[0].alert, "쏜 직후");
        wait(&mut w, 2.0);
        assert!(!w.enemies[0].alert, "다시 숨었다");
        // 밖으로 나오면 보인다
        w.player.pos.y = 8.0;
        wait(&mut w, 0.5);
        assert!(w.enemies[0].alert);
        w.player.pos.y = 0.0;
        wait(&mut w, 0.5);
        assert!(!w.enemies[0].alert);
        wait(&mut w, 8.0);
        assert!(w.smoke().is_none() && w.enemies[0].alert, "걷혔다");
    }

    #[test]
    fn smoke_does_not_hide_from_an_enemy_right_beside() {
        let mut w = ready("smoke", &[[2.0, 0.0, 0.0]]);
        press(&mut w);
        wait(&mut w, 0.5);
        assert!(w.enemies[0].alert);
    }

    #[test]
    fn jet_mode_flies_up_and_down_but_not_past_its_ceiling() {
        let mut w = ready("jet_mode", &[]);
        press(&mut w);
        let up = Controls {
            jump: true,
            ..Controls::default()
        };
        run(&mut w, 240, up);
        let z = w.player.pos.z;
        assert!((10.0..=12.3).contains(&z), "{z}");
        wait(&mut w, 0.5);
        assert!((w.player.pos.z - z).abs() < 0.6, "손을 떼면 그 자리에 뜬다");
        let down = Controls {
            crouch: true,
            ..Controls::default()
        };
        run(&mut w, 30, down);
        assert!(w.player.pos.z < z - 1.5);
        assert!(!w.player.stance.low, "내려가는 것이지 앉는 것이 아니다");
        wait(&mut w, 6.0);
        assert!(w.player.on_ground, "끝나면 떨어진다");
    }

    #[test]
    fn jet_mode_slips_only_so_many_hits() {
        let mut w = ready("jet_mode", &[]);
        press(&mut w);
        for n in 0..5 {
            assert!(w.evading(), "{n}");
            w.slipped();
            w.slipped(); // 같은 순간의 다른 탄
            wait(&mut w, 0.4);
        }
        assert!(!w.evading(), "다 쓰면 맞는다");
    }
}
