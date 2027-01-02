//! 소모품 — 회복 주사와 탄약 상자가 싸움에서 하는 일. 만들기와 가진 수는 `workshop.rs`.
//!
//! | | |
//! |---|---|
//! | 회복 주사 | 찌르는 동안([`INJECT_TIME`]) 쏘지 못하고, 찌른 순간([`STING`])부터 조금씩 찬다 |
//! | 탄약 상자 | 든 무기의 탄창을 모두 채우고, 상자 곁에서는 탄이 줄지 않는다. 한 번에 하나만 |

use super::World;
use nexus_core::Vec3;

/// 주사를 놓는 동작의 길이 — 손 클립 `use_injector` 와 같다.
pub const INJECT_TIME: f32 = 0.7;
/// 바늘이 들어가는 때.
const STING: f32 = 0.35;

/// 땅에 놓인 탄약 상자.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SupplyBox {
    pub pos: Vec3,
    pub yaw: f32,
    pub radius: f32,
    pub until: f32,
}

/// 걸려 있는 소모품 효과.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Aid {
    /// 이때까지 손이 바쁘다.
    busy_until: f32,
    /// 회복 — 시작, 끝, 초당 체력.
    heal: Option<(f32, f32, f32)>,
    /// 아직 1 이 안 된 체력.
    rest: f32,
    supply: Option<SupplyBox>,
}

impl World {
    /// 소모품을 쓸 수 없는 까닭 — 쓸 수 있으면 `None`.
    pub(super) fn hands_full(&self) -> Option<&'static str> {
        let p = &self.player;
        if self.place.peaceful || self.state != super::State::Playing || p.health <= 0 {
            Some("지금은 쓸 수 없다")
        } else if self.last_stand().is_some() {
            Some("처치해야 살아난다")
        } else if self.time < self.aid.busy_until
            || p.reload > 0.0
            || p.parkour.hands_busy()
            || p.parkour.hang.is_some()
            || p.grapple.is_some()
        {
            Some("손이 바쁘다")
        } else {
            None
        }
    }

    /// 회복 주사 — 최대 체력의 `amount` 를 `seconds` 동안 채운다.
    ///
    /// # Errors
    /// 쓰지 못하는 까닭.
    pub fn inject(&mut self, amount: f32, seconds: f32) -> Result<(), &'static str> {
        if let Some(why) = self.hands_full() {
            return Err(why);
        }
        let p = &mut self.player;
        if p.health >= p.max_health {
            return Err("체력이 가득하다");
        }
        if self.aid.heal.is_some() {
            return Err("이미 회복하고 있다");
        }
        let from = self.time + STING;
        let rate = p.max_health as f32 * amount / seconds.max(0.1);
        self.aid.heal = Some((from, from + seconds.max(0.1), rate));
        self.aid.rest = 0.0;
        self.aid.busy_until = self.time + INJECT_TIME;
        p.using = Some(("use_injector", self.time));
        Ok(())
    }

    /// 탄약 상자를 앞에 놓는다.
    ///
    /// # Errors
    /// 쓰지 못하는 까닭.
    pub fn resupply(&mut self, radius: f32, seconds: f32) -> Result<(), &'static str> {
        if let Some(why) = self.hands_full() {
            return Err(why);
        }
        if !self.player.on_ground {
            return Err("땅에 서서 놓아야 한다");
        }
        let pos = self.spot_ahead();
        self.aid.supply = Some(SupplyBox {
            pos,
            yaw: self.player.yaw,
            radius,
            until: self.time + seconds,
        });
        self.reach_out("place", 0.4);
        let p = &mut self.player;
        for (ammo, w) in p.ammo.iter_mut().zip(&self.weapons) {
            *ammo = w.magazine.max(*ammo);
        }
        Ok(())
    }

    /// 왼손을 뻗는다 — `busy` 초 동안 손이 바쁘다. `clip` 은 손동작의 이름.
    pub(super) fn reach_out(&mut self, clip: &'static str, busy: f32) {
        self.aid.busy_until = self.time + busy;
        self.player.using = Some((clip, self.time));
    }

    /// 손을 묶지 않는 짧은 손짓 — 다른 일을 하던 손은 건드리지 않는다.
    pub(super) fn gesture(&mut self, clip: &'static str) {
        if !clip.is_empty() && !self.hands_in_use() {
            self.player.using = Some((clip, self.time));
        }
    }

    /// 앞의 땅에 무언가를 놓을 자리.
    pub(super) fn spot_ahead(&self) -> Vec3 {
        let p = &self.player;
        // 앞이 막혔거나 허공이면 발밑에
        let ahead = p.pos + Vec3::new(p.yaw.cos(), p.yaw.sin(), 0.0) * 2.4;
        let open = self.clear_line(p.eye(), ahead + Vec3::Z * 0.4);
        let floor = |at: Vec3| {
            let block = self.ground_below(at + Vec3::Z * 0.8, 1.6);
            let ground = self.place.floor(at.x, at.y);
            let ground = ground.filter(|z| (z - at.z).abs() < 0.8);
            block.into_iter().chain(ground).reduce(f32::max)
        };
        floor(ahead)
            .filter(|_| open)
            .map_or(p.pos, |z| ahead.with_z(z))
    }

    #[must_use]
    pub fn supply(&self) -> Option<&SupplyBox> {
        self.aid.supply.as_ref()
    }

    /// 주사를 놓는 중인가 — 시작한 뒤 흐른 시간.
    #[must_use]
    pub fn injecting(&self) -> Option<f32> {
        let (name, at) = self.player.using?;
        let t = self.time - at;
        (name == "use_injector" && t < INJECT_TIME).then_some(t)
    }

    pub(super) fn hands_in_use(&self) -> bool {
        self.time < self.aid.busy_until || self.boost().hold
    }

    /// 상자 곁이라 탄이 줄지 않는가.
    pub(super) fn supplied(&self) -> bool {
        self.aid
            .supply
            .is_some_and(|b| b.pos.distance(self.player.pos) <= b.radius)
    }

    pub(super) fn step_items(&mut self, dt: f32) {
        let now = self.time;
        self.aid.supply = self.aid.supply.filter(|b| now < b.until);
        let Some((from, until, rate)) = self.aid.heal else {
            return;
        };
        let p = &mut self.player;
        if p.health <= 0 {
            self.aid.heal = None;
            return;
        }
        // 이번 tick 에서 바늘이 들어가 있던 만큼만
        let span = (now.min(until) - (now - dt).max(from)).max(0.0);
        self.aid.rest += rate * span;
        let more = self.aid.rest.floor();
        self.aid.rest -= more;
        if now >= until {
            // 소수를 버리지 않는다
            p.health += self.aid.rest.round() as i32;
            self.aid.heal = None;
        }
        p.health = (p.health + more as i32).min(p.max_health);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Controls, State};
    use super::*;
    use crate::spec::GameSpec;

    fn world() -> World {
        let mut w = World::from_spec(&GameSpec::starter(), 3);
        w.enemies.clear();
        w.place.open = true;
        for _ in 0..30 {
            w.step(1.0 / 60.0, &Controls::default());
        }
        assert!(w.player.on_ground && w.state == State::Playing);
        w
    }

    fn run(w: &mut World, seconds: f32, c: &Controls) {
        for _ in 0..(seconds * 60.0).round() as u32 {
            w.step(1.0 / 60.0, c);
        }
    }

    #[test]
    fn an_injector_heals_over_time_and_keeps_the_hands_busy() {
        let mut w = world();
        assert_eq!(w.inject(0.4, 2.0), Err("체력이 가득하다"));
        let max = w.player.max_health;
        w.player.health = max / 5;
        let (before, ammo) = (w.player.health, w.player.ammo.clone());
        w.inject(0.4, 2.0).unwrap();
        assert!(w.inject(0.4, 2.0).is_err(), "겹쳐 쓰지 못한다");
        let fire = Controls {
            fire: true,
            ..Controls::default()
        };
        run(&mut w, 0.3, &fire);
        assert_eq!((w.player.health, &w.player.ammo), (before, &ammo));
        run(&mut w, 1.0, &Controls::default());
        let half = w.player.health;
        assert!(half > before && half < before + max * 2 / 5);
        run(&mut w, 1.5, &fire);
        let healed = w.player.health - before;
        assert!((healed - max * 2 / 5).abs() <= 1, "{healed}");
        assert_ne!(w.player.ammo, ammo, "다 놓으면 다시 쏜다");
        // 넘치지 않는다
        w.player.health = max - 1;
        run(&mut w, 2.0, &Controls::default());
        w.inject(0.4, 2.0).unwrap();
        run(&mut w, 3.0, &Controls::default());
        assert_eq!(w.player.health, max);
    }

    #[test]
    fn ammo_is_free_only_beside_the_box_while_it_lasts() {
        let mut w = world();
        let slot = w.player.weapon;
        w.player.ammo.fill(0);
        w.resupply(4.0, 5.0).unwrap();
        let full: Vec<u32> = w.weapons.iter().map(|g| g.magazine).collect();
        assert_eq!(w.player.ammo, full);
        let at = w.supply().unwrap().pos;
        assert!(at.distance(w.player.pos) < 2.7);
        run(&mut w, 0.5, &Controls::default());
        let fire = Controls {
            fire: true,
            ..Controls::default()
        };
        run(&mut w, 1.0, &fire);
        assert_eq!(w.player.ammo, full, "곁에서는 줄지 않는다");
        let home = w.player.pos;
        w.aid.supply.as_mut().unwrap().pos += Vec3::X * 9.0;
        run(&mut w, 0.5, &fire);
        assert!(w.player.ammo[slot] < full[slot], "떨어지면 준다");
        assert!(home.distance(w.player.pos) < 1.0);
        run(&mut w, 5.0, &Controls::default());
        assert!(w.supply().is_none());
        // 대기실에서는 쓰지 못한다
        w.place.peaceful = true;
        assert!(w.resupply(4.0, 5.0).is_err());
    }
}
