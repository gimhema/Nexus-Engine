//! 특성이 싸움에 하는 일 — 찍는 규칙과 표는 `traits.rs`, 설계는 `TRAIT_DESIGN.md` 3장.
//!
//! [`Perks`] 는 찍은 특성의 값(없으면 0), [`Edge`] 는 싸우는 동안 변하는 것이다.
//! 이동 능력은 [`World::set_perks`] 가 더한 사본을 플레이어에게 주고, 나머지는 쓰는 자리에서 읽는다.

use super::shots::ImpactKind;
use super::{SWITCH_TIME, World};
use crate::spec::MoveSpec;
use nexus_core::Vec3;

/// 무기 교체는 아무리 줄여도 이보다 빠르지 않다 (초).
const SWITCH_MIN: f32 = 0.15;
/// 「달아오른 손」 「교차 사격」 「잔상」 이 이어지는 시간 (초).
const WARM_TIME: f32 = 4.0;
const CROSS_TIME: f32 = 3.0;
const GHOST_TIME: f32 = 1.5;
/// 「숨 고르기」 — 이만큼 조준하고 있어야 한다 (초).
const STEADY_TIME: f32 = 1.0;

/// 「불놀이」 — 반응이 이어지는 간격 (초)과 커지는 횟수.
const COMBO_GAP: f32 = 5.0;
const COMBO_MAX: u32 = 3;
/// 다시 일어나기까지 (초).
const FRENZY_WAIT: f32 = 10.0;
const METEOR_WAIT: f32 = 8.0;
const DEFY_WAIT: f32 = 120.0;
const DECOY_WAIT: f32 = 12.0;
/// 「멈추면 죽는다」 — 이보다 빠르면 (m/s) 1초마다 회복.
const PULSE_SPEED: f32 = 8.0;
/// 「운석」 — 떨어진 높이와 충격파 반경 (m).
const METEOR_DROP: f32 = 6.0;
const METEOR_RADIUS: f32 = 5.0;
/// 「아직이다」 — 다치지 않는 시간 (초).
const DEFY_TIME: f32 = 2.0;

/// 찍은 특성의 값.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Perks {
    // ── 화력전 ──
    /// 교체 시간을 줄이는 비율.
    pub switch: f32,
    /// 넣어 둔 무기가 장전되기까지 (초, 0 = 없음).
    pub holster: f32,
    /// 상태가 더 오래 남는 비율.
    pub embers: f32,
    /// 반응 뒤 장전이 빨라지는 비율.
    pub warm: f32,
    /// 숨 고른 한 발이 상태를 쌓는 배수 (0 = 없음).
    pub steady: f32,
    /// 교체 직후 상태가 더 쌓이는 비율.
    pub cross: f32,
    // ── 기동전 ──
    pub sprint: f32,
    /// 회피 대기를 줄이는 비율.
    pub dodge: f32,
    /// 회피 뒤 덜 받는 피해 비율.
    pub ghost: f32,
    /// 공중에서 줄어드는 반동·퍼짐 비율.
    pub air_aim: f32,
    /// 그래플 사거리에 더하는 값 (m).
    pub rope: f32,
    pub air_jumps: f32,
    pub hover: f32,
    // ── 특수전 ──
    /// 처치하면 회복하는 체력 비율.
    pub leech: f32,
    /// 게이지가 줄기 시작하는 때를 늦추는 시간 (초).
    pub venom: f32,
    /// 적이 알아채는 거리를 줄이는 비율.
    pub quiet: f32,
    /// 한기·감염이 더 세지는 몫.
    pub wounds: f32,
    /// 분해할 때 더 얻는 재료 비율.
    pub scrap: f32,
    /// 전자전의 기절 확률에 더하는 값.
    pub stun: f32,
    // ── 핵심 ──
    /// 「불놀이」 — 잇단 반응마다 넓어지는 비율.
    pub combo: f32,
    /// 「식기 전에」 — 탄이 줄지 않는 시간 (초).
    pub frenzy: f32,
    /// 「멈추면 죽는다」 — 1초마다 회복하는 체력 비율.
    pub pulse: f32,
    /// 「운석」 — 기절시키는 시간 (초).
    pub meteor: f32,
    /// 「아직이다」 — 버틴 뒤의 체력 비율.
    pub defy: f32,
    /// 「허수아비」 — 미끼가 남는 시간 (초).
    pub decoy: f32,
}

impl Perks {
    /// 이동 능력에 더한다.
    fn moves(&self, base: &MoveSpec) -> MoveSpec {
        let mut m = base.clone();
        m.sprint_speed *= 1.0 + self.sprint;
        m.dodge_cooldown *= 1.0 - self.dodge;
        if m.grapple_range > 0.0 {
            m.grapple_range += self.rope;
        }
        m.air_jumps += self.air_jumps as u32;
        m.hover_seconds *= 1.0 + self.hover;
        m
    }
}

/// 싸우는 동안 변하는 것 — 시각은 월드 시간.
#[derive(Clone, Debug, Default)]
pub(super) struct Edge {
    /// 무기마다 넣은 시각.
    stowed: Vec<f32>,
    warm_until: f32,
    cross_until: f32,
    ghost_until: f32,
    /// 정조준하고 있은 시간 (초).
    aimed: f32,
    /// 잇단 반응 — 커진 횟수와 마지막 시각.
    combo: (u32, Option<f32>),
    /// 끝나는 시각과 다시 일어날 수 있는 시각.
    frenzy: (f32, f32),
    defy: (f32, f32),
    meteor_ready: f32,
    decoy_ready: f32,
    decoy: Option<Decoy>,
    /// 빠르게 움직인 시간 (초).
    moved: f32,
    /// 떨어지기 시작한 높이.
    peak: Option<f32>,
}

/// 「허수아비」 의 미끼.
#[derive(Clone, Copy, Debug)]
pub struct Decoy {
    /// 발 자리.
    pub pos: Vec3,
    pub yaw: f32,
    pub until: f32,
}

impl World {
    /// 찍은 특성을 입힌다. 찍거나 되돌릴 때마다.
    pub fn set_perks(&mut self, perks: Perks) {
        self.perks = perks;
        let p = &mut self.player;
        p.moves = perks.moves(&self.base_moves);
        p.air_jumps = p.air_jumps.min(p.moves.air_jumps);
        p.hover_fuel = p.hover_fuel.min(p.moves.hover_seconds);
    }

    /// `slot` 무기를 꺼내는 데 걸리는 시간.
    pub(super) fn switch_time(&self, slot: usize) -> f32 {
        let part = self.weapons.get(slot).map_or(0.0, |w| w.tune.switch);
        ((SWITCH_TIME + part) * (1.0 - self.perks.switch)).max(SWITCH_MIN)
    }

    /// 든 무기가 통째로 바뀌었다 — 넣은 시각을 지금부터 센다.
    pub(super) fn stow_all(&mut self) {
        self.edge.stowed = vec![self.time; self.weapons.len()];
    }

    pub(super) fn stowed(&mut self, from: usize) {
        let (now, n) = (self.time, self.weapons.len());
        self.edge.stowed.resize(n, now);
        if let Some(at) = self.edge.stowed.get_mut(from) {
            *at = now;
        }
        self.edge.cross_until = self.time + CROSS_TIME;
        self.edge.aimed = 0.0;
    }

    /// 회피를 시작했다 — 「잔상」 과 「허수아비」.
    pub(super) fn dodged(&mut self, seconds: f32) {
        let now = self.time;
        self.edge.ghost_until = now + seconds + GHOST_TIME;
        if self.perks.decoy > 0.0 && now >= self.edge.decoy_ready {
            let p = &self.player;
            let floor = self.ground_below(p.pos + Vec3::Z * 0.1, 30.0);
            self.edge.decoy_ready = now + DECOY_WAIT;
            self.edge.decoy = Some(Decoy {
                pos: p.pos.with_z(floor.unwrap_or(p.pos.z)),
                yaw: p.yaw,
                until: now + self.perks.decoy,
            });
        }
    }

    /// 서 있는 미끼.
    #[must_use]
    pub fn decoy(&self) -> Option<Decoy> {
        self.edge.decoy.filter(|d| self.time < d.until)
    }

    /// 플레이어가 반응을 일으켰다 — 잇달아 일으킬수록 넓어진다.
    pub(super) fn reacted(&mut self) {
        let now = self.time;
        let (n, last) = self.edge.combo;
        let n = if last.is_some_and(|at| now - at <= COMBO_GAP) {
            (n + 1).min(COMBO_MAX)
        } else {
            0
        };
        self.edge.combo = (n, Some(now));
    }

    /// 반응의 범위 (배).
    pub(super) fn reaction_width(&self) -> f32 {
        1.0 + self.perks.combo * self.edge.combo.0 as f32
    }

    /// 탄이 줄지 않는 동안인가.
    pub(super) fn frenzied(&self) -> bool {
        self.time < self.edge.frenzy.0
    }

    /// 다치지 않는 동안인가.
    pub(super) fn untouchable(&self) -> bool {
        self.time < self.edge.defy.0
    }

    /// 쓰러질 피해를 버틴다 — 버텼으면 `true`.
    pub(super) fn defy(&mut self) -> bool {
        let now = self.time;
        if self.perks.defy <= 0.0 || now < self.edge.defy.1 {
            return false;
        }
        self.edge.defy = (now + DEFY_TIME, now + DEFY_WAIT);
        let p = &mut self.player;
        p.health = ((p.max_health as f32 * self.perks.defy).round() as i32).max(1);
        self.say(String::from("아직이다 — 버텼다"));
        self.sound(super::SoundEvent::ShieldBreak);
        true
    }

    /// 움직인 뒤 — 빠르게 움직인 시간과 떨어진 높이를 잰다. `was_grounded` 는 움직이기 전.
    pub(super) fn step_momentum(&mut self, dt: f32, was_grounded: bool) {
        let p = &self.player;
        let moved = p.pos - p.prev_pos;
        // 떨어지는 빠르기는 치지 않는다 — 그래플만 위아래도
        let speed = if p.grapple.is_some() {
            moved.length()
        } else {
            moved.truncate().length()
        } / dt.max(1e-6);
        if speed >= PULSE_SPEED && self.perks.pulse > 0.0 {
            self.edge.moved += dt;
            if self.edge.moved >= 1.0 {
                self.edge.moved -= 1.0;
                self.heal(self.perks.pulse);
            }
        }
        // 매달리거나 떠 있던 만큼은 떨어진 것이 아니다
        let p = &self.player;
        let z = p.pos.z;
        if p.on_ground {
            let drop = self.edge.peak.take().map_or(0.0, |top| top - z);
            if !was_grounded && drop > METEOR_DROP {
                self.meteor();
            }
        } else if p.hovering || p.grapple.is_some() || p.parkour.hold.is_some() {
            self.edge.peak = Some(z);
        } else {
            self.edge.peak = Some(self.edge.peak.map_or(z, |top| top.max(z)));
        }
    }

    /// 「운석」 — 둘레의 적이 기절한다. 보스는 느려진다.
    fn meteor(&mut self) {
        let now = self.time;
        if self.perks.meteor <= 0.0 || now < self.edge.meteor_ready {
            return;
        }
        self.edge.meteor_ready = now + METEOR_WAIT;
        let at = self.player.pos + Vec3::Z * 0.2;
        self.add_impact(at, Vec3::Z, ImpactKind::Quake(METEOR_RADIUS));
        self.sound_at(super::SoundEvent::ExplosionHeavy, at);
        for i in self.near_enemies(at, METEOR_RADIUS, &[], u32::MAX) {
            self.enemies[i].daze(now + self.perks.meteor);
        }
    }

    fn heal(&mut self, ratio: f32) {
        let p = &mut self.player;
        if p.health > 0 {
            let more = (p.max_health as f32 * ratio).round() as i32;
            p.health = (p.health + more).min(p.max_health);
        }
    }

    pub(super) fn warmed(&mut self) {
        self.edge.warm_until = self.time + WARM_TIME;
    }

    /// 장전이 흐르는 빠르기 (배).
    pub(super) fn reload_pace(&self) -> f32 {
        if self.time < self.edge.warm_until {
            1.0 + self.perks.warm
        } else {
            1.0
        }
    }

    /// 상태가 쌓이는 양 (배).
    pub(super) fn soak(&self) -> f32 {
        if self.time < self.edge.cross_until {
            1.0 + self.perks.cross
        } else {
            1.0
        }
    }

    /// 플레이어가 받는 피해 (배).
    pub(super) fn frailty(&self) -> f32 {
        if self.time < self.edge.ghost_until {
            1.0 - self.perks.ghost
        } else {
            1.0
        }
    }

    /// 땅을 밟지 않을 때의 반동·퍼짐 (배).
    pub(super) fn sway(&self) -> f32 {
        if self.player.on_ground {
            1.0
        } else {
            1.0 - self.perks.air_aim
        }
    }

    /// 숨을 고른 한 발인가 — 물으면 처음부터 다시 센다. 상태를 쌓는 배수를 돌려준다.
    pub(super) fn take_breath(&mut self) -> Option<f32> {
        let ready = self.edge.aimed >= STEADY_TIME && self.perks.steady > 0.0;
        self.edge.aimed = 0.0;
        ready.then_some(self.perks.steady)
    }

    /// 조준한 시간을 세고, 넣어 둔 무기를 장전한다.
    pub(super) fn step_perks(&mut self, dt: f32) {
        if self.player.aim > 0.9 {
            self.edge.aimed += dt;
        } else {
            self.edge.aimed = 0.0;
        }
        if self.perks.holster <= 0.0 {
            return;
        }
        for slot in 0..self.weapons.len() {
            let full = self.weapons[slot].magazine;
            let since = self.edge.stowed.get(slot).map_or(0.0, |at| self.time - at);
            if slot != self.player.weapon
                && since >= self.perks.holster
                && self.player.ammo.get(slot).is_some_and(|a| *a < full)
            {
                self.player.ammo[slot] = full;
                self.reloaded(slot);
            }
        }
    }

    /// 적을 쓰러뜨렸다 — 「뺏은 숨」 과 「식기 전에」. 탄을 돌려주는 옵션 다음에 부른다.
    pub(super) fn breathe(&mut self) {
        self.heal(self.perks.leech);
        let now = self.time;
        if self.perks.frenzy > 0.0 && now >= self.edge.frenzy.1 {
            self.edge.frenzy = (now + self.perks.frenzy, now + FRENZY_WAIT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::Controls;
    use crate::sim::element::Hit;
    use crate::sim::gear::Gun;
    use crate::spec::{Element, EnemySpec, GameSpec};
    use nexus_core::{Vec2, Vec3};

    const DT: f32 = 1.0 / 60.0;

    /// 열린 바닥, 소총 둘(불 · 물리), 10m 앞에 가만히 있는 체력 200 의 적.
    fn world(perks: Perks) -> World {
        let mut spec = GameSpec::starter();
        spec.blocks.truncate(1);
        spec.player.spawn = [0.0; 3];
        spec.player.yaw_deg = 0.0;
        spec.weapons.truncate(2);
        for (w, element) in spec
            .weapons
            .iter_mut()
            .zip([Element::Fire, Element::Physical])
        {
            w.element = element;
            w.magazine = 10;
            w.reload_seconds = 1.0;
            w.pellets = 1;
            w.spread_deg = 6.0;
        }
        spec.enemies = vec![EnemySpec {
            pos: [10.0, 0.0, 0.0],
            health: 200,
            speed: 0.0,
            damage: 0,
            ..spec.enemies[0].clone()
        }];
        let mut w = World::from_spec(&spec, 7);
        w.set_perks(perks);
        run(&mut w, 5, Controls::default());
        w
    }

    fn run(w: &mut World, n: u32, c: Controls) {
        for _ in 0..n {
            w.step(DT, &c);
        }
    }

    fn hit(w: &mut World, weapon: usize, damage: f32) {
        let gun = Gun::new(weapon, w.weapons[weapon].element, 1, &w.gear[weapon]);
        let hit: Hit = gun.hit(damage, Vec3::ZERO, false);
        w.strike(0, hit);
    }

    fn pick(slot: usize) -> Controls {
        Controls {
            select: Some(slot),
            ..Controls::default()
        }
    }

    #[test]
    fn quick_hands_shorten_the_switch_down_to_a_floor() {
        let w = world(Perks {
            switch: 0.36,
            ..Perks::default()
        });
        assert!((w.switch_time(1) - 0.224).abs() < 1e-4);
        let mut w = world(Perks {
            switch: 0.36,
            ..Perks::default()
        });
        w.weapons[1].tune.switch = -0.15;
        assert!((w.switch_time(1) - SWITCH_MIN).abs() < 1e-6);
        run(&mut w, 1, pick(1));
        assert!(w.player.cooldown <= SWITCH_MIN);
    }

    #[test]
    fn a_holstered_gun_reloads_itself_after_a_while() {
        let mut w = world(Perks {
            holster: 4.0,
            ..Perks::default()
        });
        w.player.ammo = vec![2, 3];
        run(&mut w, 1, pick(1));
        run(&mut w, 230, Controls::default());
        assert_eq!(w.player.ammo, [2, 3]);
        run(&mut w, 15, Controls::default());
        assert_eq!(w.player.ammo, [10, 3], "든 총은 그대로");
        let mut plain = world(Perks::default());
        plain.player.ammo = vec![2, 3];
        run(&mut plain, 1, pick(1));
        run(&mut plain, 600, Controls::default());
        assert_eq!(plain.player.ammo, [2, 3]);
    }

    #[test]
    fn embers_last_longer() {
        let left = |embers: f32| {
            let mut w = world(Perks {
                embers,
                ..Perks::default()
            });
            hit(&mut w, 0, 100.0);
            w.enemies[0].afflict.statuses[0].left
        };
        assert!((left(0.4) - left(0.0) * 1.4).abs() < 1e-4);
    }

    #[test]
    fn a_reaction_warms_the_hands() {
        let ticks = |react: bool| {
            let mut w = world(Perks {
                warm: 0.4,
                ..Perks::default()
            });
            if react {
                hit(&mut w, 0, 100.0);
                hit(&mut w, 1, 1.0);
                assert!(w.reaction().is_some());
            }
            w.player.ammo[0] = 1;
            run(
                &mut w,
                1,
                Controls {
                    reload: true,
                    ..Controls::default()
                },
            );
            let mut n = 1;
            while w.player.reload > 0.0 {
                run(&mut w, 1, Controls::default());
                n += 1;
            }
            n as f32
        };
        let ratio = ticks(false) / ticks(true);
        assert!((ratio - 1.4).abs() < 0.06, "{ratio}");
    }

    #[test]
    fn a_steady_breath_makes_one_clean_shot() {
        let aim = Controls {
            aim: true,
            ..Controls::default()
        };
        let mut w = world(Perks {
            steady: 2.0,
            ..Perks::default()
        });
        w.weapons[0].spread_deg = 40.0;
        run(&mut w, 100, aim);
        let fire = Controls { fire: true, ..aim };
        let shot = |w: &mut World| {
            w.player.cooldown = 0.0;
            w.player.kick = 0.0;
            w.tracers.clear();
            w.step(DT, &fire);
            let to = w.tracers[0].to - w.player.eye();
            (to.normalize().dot(w.player.forward()), w.player.kick)
        };
        let (dot, kick) = shot(&mut w);
        assert!(dot > 0.99999 && kick == 0.0, "{dot} {kick}");
        let first = w.enemies[0].building().unwrap().1;
        assert!(shot(&mut w).1 > 0.0, "다음 발은 여느 때와 같다");
        // 두 배로 쌓였다
        let mut plain = world(Perks::default());
        let damage = plain.weapons[0].damage as f32;
        let gun = Gun::new(0, Element::Fire, 1, &plain.gear[0]);
        let head = w.enemies[0].health < 200 - damage as i32;
        plain.strike(0, gun.hit(damage, Vec3::ZERO, head));
        let once = plain.enemies[0].building().unwrap().1;
        assert!((first / once - 2.0).abs() < 0.05, "{first} {once}");
    }

    #[test]
    fn a_fresh_switch_builds_status_faster() {
        let built = |cross: f32, wait: u32| {
            let mut w = world(Perks {
                cross,
                ..Perks::default()
            });
            run(&mut w, 1, pick(1));
            run(&mut w, 1, pick(0));
            run(&mut w, wait, Controls::default());
            hit(&mut w, 0, 20.0);
            w.enemies[0].building().unwrap().1
        };
        assert!((built(0.6, 0) - built(0.0, 0) * 1.6).abs() < 1e-3);
        assert!((built(0.6, 200) - built(0.0, 0)).abs() < 1e-3);
    }

    #[test]
    fn mobility_adds_to_the_base_and_goes_back() {
        let perks = Perks {
            sprint: 0.12,
            dodge: 0.3,
            rope: 12.0,
            air_jumps: 1.0,
            hover: 0.5,
            ..Perks::default()
        };
        let mut w = world(perks);
        let base = w.base_moves.clone();
        w.set_perks(perks); // 두 번 입혀도 겹치지 않는다
        let m = w.player.moves.clone();
        assert!((m.sprint_speed - base.sprint_speed * 1.12).abs() < 1e-4);
        assert!((m.dodge_cooldown - base.dodge_cooldown * 0.7).abs() < 1e-4);
        assert!((m.grapple_range - base.grapple_range - 12.0).abs() < 1e-4);
        assert!((m.hover_seconds - base.hover_seconds * 1.5).abs() < 1e-4);
        assert_eq!(m.air_jumps, base.air_jumps + 1);
        run(&mut w, 2, Controls::default());
        assert_eq!(w.player.air_jumps, m.air_jumps, "땅에서 다시 찬다");
        w.set_perks(Perks::default());
        assert_eq!(w.player.moves, base);
        assert_eq!(w.player.air_jumps, base.air_jumps);
    }

    #[test]
    fn the_afterimage_softens_hits_for_a_moment() {
        let mut w = world(Perks {
            ghost: 0.3,
            ..Perks::default()
        });
        let took = |w: &mut World| {
            let before = w.player.health;
            w.hurt_player(20, None, Vec3::ZERO);
            before - w.player.health
        };
        assert_eq!(took(&mut w), 20);
        run(
            &mut w,
            1,
            Controls {
                dodge: true,
                walk: Vec2::new(0.0, 1.0),
                ..Controls::default()
            },
        );
        run(&mut w, 60, Controls::default());
        assert_eq!(took(&mut w), 14);
        run(&mut w, 60, Controls::default());
        assert_eq!(took(&mut w), 20);
    }

    #[test]
    fn the_steady_eye_works_only_off_the_ground() {
        let mut w = world(Perks {
            air_aim: 0.5,
            ..Perks::default()
        });
        assert!((w.sway() - 1.0).abs() < 1e-6);
        let kick = |w: &mut World| {
            w.player.cooldown = 0.0;
            w.player.kick = 0.0;
            w.step(
                DT,
                &Controls {
                    fire: true,
                    ..Controls::default()
                },
            );
            w.player.kick
        };
        let ground = kick(&mut w);
        w.player.pos.z = 5.0;
        w.player.on_ground = false;
        let air = kick(&mut w);
        assert!((air - ground * 0.5).abs() < 1e-5, "{air} {ground}");
    }

    #[test]
    fn a_kill_gives_breath_but_not_past_full() {
        let mut w = world(Perks {
            leech: 0.09,
            ..Perks::default()
        });
        let full = w.player.max_health;
        w.player.health = full / 2;
        hit(&mut w, 1, 9999.0);
        assert_eq!(
            w.player.health,
            full / 2 + (full as f32 * 0.09).round() as i32
        );
        w.player.health = full - 1;
        w.breathe();
        assert_eq!(w.player.health, full);
    }

    #[test]
    fn venom_holds_the_gauge() {
        let kept = |venom: f32| {
            let mut w = world(Perks {
                venom,
                ..Perks::default()
            });
            hit(&mut w, 0, 30.0);
            run(&mut w, 330, Controls::default());
            w.enemies[0].building().map_or(0.0, |b| b.1)
        };
        assert!(kept(3.0) > 0.49 && kept(0.0) < 0.01);
    }

    #[test]
    fn soft_steps_only_matter_before_they_notice() {
        let sees = |quiet: f32, alert: bool| {
            let mut w = world(Perks {
                quiet,
                ..Perks::default()
            });
            w.enemies[0].pos.x = crate::sim::SIGHT_RANGE * 0.8;
            w.enemies[0].alert = alert;
            w.enemies[0].sees_player = false;
            run(&mut w, 40, Controls::default());
            w.enemies[0].sees_player
        };
        assert!(sees(0.0, false) && !sees(0.3, false) && sees(0.3, true));
    }

    #[test]
    fn deep_wounds_and_overload_strengthen_the_afflictions() {
        let mut w = world(Perks::default());
        let e = &mut w.enemies[0];
        e.damage = 100;
        for el in [Element::Cold, Element::Virus] {
            e.afflict.infect(crate::sim::element::Status::new(
                el,
                &crate::options::Gear::default(),
            ));
        }
        assert!((e.pace(0.0, 0.0) - e.pace(0.0, 0.1) - 0.1).abs() < 1e-5);
        assert_eq!((e.might(0.0), e.might(0.1)), (85, 75));

        let stuns = |stun: f32| {
            let mut w = world(Perks {
                stun,
                ..Perks::default()
            });
            w.weapons[0].element = Element::Shock;
            w.weapons[1].element = Element::Virus;
            (0..400)
                .filter(|_| {
                    w.enemies[0].afflict = Default::default();
                    w.enemies[0].health = 200;
                    hit(&mut w, 0, 100.0);
                    hit(&mut w, 1, 1.0);
                    w.enemies[0].stunned(w.time)
                })
                .count()
        };
        let (plain, over) = (stuns(0.0), stuns(0.2));
        assert!(
            plain.abs_diff(140) < 30 && over.abs_diff(220) < 30,
            "{plain} {over}"
        );
    }

    #[test]
    fn reactions_in_a_row_grow_wider() {
        let mut w = world(Perks {
            combo: 0.25,
            ..Perks::default()
        });
        let mut react = |wait: u32| {
            run(&mut w, wait, Controls::default());
            w.enemies[0].health = 200;
            hit(&mut w, 0, 100.0);
            hit(&mut w, 1, 1.0);
            w.reaction_width()
        };
        let widths = [
            react(0),
            react(60),
            react(60),
            react(60),
            react(60),
            react(320),
        ];
        assert_eq!(widths, [1.0, 1.25, 1.5, 1.75, 1.75, 1.0]);
        // 넓어진 폭발은 이펙트도 그만큼 크다
        react(10);
        assert!(w.impacts.iter().any(|i| i.kind == ImpactKind::Blast(3.75)));
    }

    #[test]
    fn a_kill_keeps_the_magazine_full_for_a_moment() {
        let mut w = world(Perks {
            frenzy: 3.0,
            ..Perks::default()
        });
        w.place.open = true; // 다 잡아도 판이 끝나지 않는다
        let fire = Controls {
            fire: true,
            ..Controls::default()
        };
        run(&mut w, 1, fire);
        assert_eq!(w.player.ammo[0], 9);
        hit(&mut w, 1, 9999.0);
        run(&mut w, 60, fire);
        assert_eq!(w.player.ammo[0], 9);
        run(&mut w, 130, Controls::default());
        // 끝난 뒤 바로 또 쓰러뜨려도 10초가 지나기 전에는 일어나지 않는다
        w.breathe();
        run(&mut w, 10, fire);
        assert!(w.player.ammo[0] < 9);
        run(&mut w, 420, Controls::default());
        w.breathe();
        assert!(w.frenzied());
    }

    #[test]
    fn running_heals_and_standing_does_not() {
        let healed = |walk: f32| {
            let mut w = world(Perks {
                pulse: 0.02,
                ..Perks::default()
            });
            w.player.yaw = std::f32::consts::FRAC_PI_2;
            w.player.health = 50;
            let c = Controls {
                sprint: true,
                walk: Vec2::new(walk, 0.0),
                ..Controls::default()
            };
            run(&mut w, 135, c);
            (w.player.health - 50, w.player.max_health)
        };
        let (more, full) = healed(1.0);
        assert_eq!(more, 2 * (full as f32 * 0.02).round() as i32);
        assert_eq!(healed(0.0).0, 0);
    }

    #[test]
    fn a_long_fall_stuns_nearby_enemies_once() {
        let mut w = world(Perks {
            meteor: 1.0,
            ..Perks::default()
        });
        w.enemies[0].pos = Vec3::new(3.0, 0.0, 0.0);
        let mut fall = |from: f32| {
            w.player.pos.z = from;
            w.player.on_ground = false;
            w.player.vel = Vec3::ZERO;
            for _ in 0..200 {
                run(&mut w, 1, Controls::default());
                if w.player.on_ground {
                    break;
                }
            }
            let hit = w.enemies[0].stunned(w.time);
            run(&mut w, 70, Controls::default());
            assert!(!w.enemies[0].stunned(w.time));
            hit
        };
        assert!(!fall(5.0), "낮다");
        assert!(fall(8.0));
        assert!(!fall(8.0), "아직 다시 못 한다");
        run(&mut w, 480, Controls::default());
        w.player.pos.z = 8.0;
        w.player.on_ground = false;
        w.enemies[0].grow_for_test(1500);
        run(&mut w, 80, Controls::default());
        assert!(w.player.on_ground && !w.enemies[0].stunned(w.time));
        assert!(w.enemies[0].pace(w.time, 0.0) < 1.0, "보스는 느려진다");
    }

    #[test]
    fn a_fatal_hit_is_survived_once() {
        let mut w = world(Perks {
            defy: 0.3,
            ..Perks::default()
        });
        let full = w.player.max_health;
        w.hurt_player(9999, None, Vec3::ZERO);
        let left = (full as f32 * 0.3).round() as i32;
        assert_eq!(
            (w.player.health, w.state),
            (left, crate::sim::State::Playing)
        );
        run(&mut w, 60, Controls::default());
        w.hurt_player(9999, None, Vec3::ZERO);
        assert_eq!(w.player.health, left, "2초 동안 다치지 않는다");
        run(&mut w, 70, Controls::default());
        w.hurt_player(9999, None, Vec3::ZERO);
        assert_eq!((w.player.health, w.state), (0, crate::sim::State::Lost));
    }

    /// 총 · 투사체 · 칼 모두 미끼를 노리고, 사라지면 다시 플레이어를 노린다.
    #[test]
    fn enemies_attack_the_decoy_while_it_stands() {
        for kind in 0..3 {
            let mut w = world(Perks {
                decoy: 2.0,
                ..Perks::default()
            });
            let e = &mut w.enemies[0];
            (e.alert, e.damage, e.accuracy, e.fire_rate) = (true, 5, 1.0, 8.0);
            match kind {
                1 => (e.shot.speed, e.shot.size) = (60.0, 0.1),
                2 => {
                    e.pos.x = 1.5;
                    e.attack_range = 2.0;
                }
                _ => {}
            }
            let side = Controls {
                dodge: true,
                walk: Vec2::new(0.0, 1.0),
                ..Controls::default()
            };
            run(&mut w, 1, side);
            let decoy = w.decoy().expect("미끼");
            assert!(decoy.pos.truncate().length() < 0.2 && decoy.pos.z.abs() < 0.05);
            let full = w.player.max_health;
            run(&mut w, 110, Controls::default());
            assert!(w.enemies[0].shot_at > 0.0, "{kind}: 쏘기는 한다");
            assert_eq!(w.player.health, full, "{kind}");
            w.enemies[0].attack_range = 30.0;
            run(&mut w, 200, Controls::default());
            assert!(w.decoy().is_none() && w.player.health < full, "{kind}");
            run(&mut w, 1, side);
            assert!(w.decoy().is_none(), "12초에 한 번");
        }
    }
}
