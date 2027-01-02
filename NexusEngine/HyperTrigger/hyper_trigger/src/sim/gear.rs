//! 무기 옵션이 사격에 하는 일 — 옵션의 숫자는 [`Gear`], 여기는 그 규칙.
//!
//! | | |
//! |---|---|
//! | [`Gun`] | 탄 하나에 실려 가는 것 — 남은 관통·도탄, 첫 닿은 곳의 폭발 |
//! | [`Trig`] | 무기마다 이어지는 것 — 재장전 뒤 첫 발, 잇단 머리, 바통 터치 |
//! | 폭주 막기 | 옵션이 만든 탄([`Gun::made`])과 폭발은 처치·머리·반응 옵션을 일으키지 않는다. 뚫고 튕기는 것은 합쳐 [`MAX_CHAIN`] |

use super::element::{Hit, Source};
use super::shots::ImpactKind;
use super::{State, TRACER_LIFE, Tracer, World, next_f32};
use crate::options::Gear;
use crate::spec::{Element, WeaponSpec};
use nexus_core::Vec3;

/// 탄 하나가 뚫고 튕기는 횟수의 합 상한.
const MAX_CHAIN: u32 = 5;

/// 피해가 어느 방아쇠에서 왔나 — [`Gun`] 에서 옮겨 적는다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pull {
    pub weapon: usize,
    pub element: Element,
    pub made: bool,
    pub volley: u32,
    /// 상태를 쌓는 양 (배) — 「숨 고르기」.
    pub soak: f32,
    /// 반드시 치명타 (「적립식 발걸음」).
    pub sure: bool,
    /// 바로 거는 상태 (「성과급」).
    pub grant: Option<Element>,
    /// 이 탄이 일으킨 폭발의 반경 (배) — 「급강하 폭격」.
    pub dive: f32,
}

impl Pull {
    /// 같은 방아쇠에 딸린 `element` 의 덤 — 옵션을 일으키지 않는다.
    pub(super) fn aside(&self, element: Element) -> Self {
        Self {
            element,
            made: true,
            sure: false,
            grant: None,
            ..*self
        }
    }
}

/// 플레이어 탄에 실리는 것.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gun {
    pub(super) weapon: usize,
    pub(super) element: Element,
    /// 옵션이 덤으로 만든 탄인가.
    pub(super) made: bool,
    /// 방아쇠 한 번의 번호 — 산탄 여러 알을 한 번으로 센다.
    pub(super) volley: u32,
    /// 처음 닿는 곳에서 터진다 (피해, 반경) — 「삼세번」.
    pub(super) burst: Option<(f32, f32)>,
    soak: f32,
    sure: bool,
    grant: Option<Element>,
    dive: f32,
    gear: Gear,
    left: u32,
}

impl Gun {
    pub(super) fn new(weapon: usize, element: Element, volley: u32, gear: &Gear) -> Self {
        Self {
            weapon,
            element,
            made: false,
            volley,
            burst: None,
            soak: 1.0,
            sure: false,
            grant: None,
            dive: 1.0,
            gear: *gear,
            left: MAX_CHAIN,
        }
    }

    /// `n` 이 남았으면 하나 쓴다.
    fn spend(n: &mut u32, left: &mut u32) -> bool {
        if *n == 0 || *left == 0 {
            return false;
        }
        *n -= 1;
        *left -= 1;
        true
    }

    /// 적을 뚫고 지나가면 그 뒤의 피해 (배).
    pub(super) fn pierce(&mut self) -> Option<f32> {
        let g = &mut self.gear;
        if Self::spend(&mut g.pierce.0, &mut self.left) {
            Some(1.0 - g.pierce.1)
        } else {
            Self::spend(&mut g.either.0, &mut self.left).then_some(1.0 + g.either.1)
        }
    }

    /// 벽에서 튕기면 그 뒤의 피해 (배).
    pub(super) fn bounce(&mut self) -> Option<f32> {
        let g = &mut self.gear;
        if Self::spend(&mut g.bounce.0, &mut self.left) {
            Some(g.bounce.1)
        } else {
            Self::spend(&mut g.either.0, &mut self.left).then_some(1.0 + g.either.1)
        }
    }

    /// 스스로 튕기는 탄(유탄)이 튕길 때의 피해 (배) — 커지는 옵션만.
    pub(super) fn growth(&self) -> f32 {
        self.gear.bounce.1.max(1.0)
    }

    pub(super) fn hit(&self, damage: f32, from: Vec3, head: bool) -> Hit {
        Hit {
            damage,
            from,
            head,
            source: Source::Gun(Pull {
                weapon: self.weapon,
                element: self.element,
                made: self.made,
                volley: self.volley,
                soak: self.soak,
                sure: self.sure,
                grant: self.grant,
                dive: self.dive,
            }),
        }
    }
}

/// 무기 한 자루에 이어지는 것.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Trig {
    /// 재장전한 뒤 아직 쏘지 않았다.
    pub fresh: bool,
    /// 잇달아 머리를 맞힌 횟수.
    pub streak: u32,
    /// 다음 탄이 터진다.
    pub armed: bool,
    /// 이 탄창 동안 더해지는 피해 비율.
    pub buff: f32,
    /// 마지막으로 머리·처치를 센 방아쇠.
    head_volley: u32,
    kill_volley: u32,
}

/// 옵션이 지금 어떤 상태인가 — 다음에 쏘거나 바꾸면 달라지는 것만.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ProcState {
    /// 세는 중 (지금, 필요한 수).
    Count(u32, u32),
    Ready,
    /// 이 안에 해야 한다 — 남은 비율.
    Window(f32),
    /// 이 탄창 동안 걸려 있다.
    Active,
}

impl ProcState {
    #[must_use]
    pub fn ready(self) -> bool {
        !matches!(self, Self::Count(..))
    }
}

impl World {
    /// 든 무기에 걸려 있는 옵션 효과 — (옵션 표의 id, 상태).
    #[must_use]
    pub fn procs(&self) -> Vec<(&'static str, ProcState)> {
        let slot = self.player.weapon;
        if self.place.peaceful || self.weapons.get(slot).is_none() {
            return Vec::new();
        }
        let gear = self.gear_of(slot);
        let trig = self.trigs.get(slot).copied().unwrap_or_default();
        let ammo = self.player.ammo.get(slot).copied().unwrap_or(0);
        let mut out = Vec::new();
        if gear.streak.0 > 0 && trig.armed {
            out.push(("headshot_chain", ProcState::Ready));
        } else if gear.streak.0 > 0 && trig.streak > 0 {
            let state = ProcState::Count(trig.streak, gear.streak.0);
            out.push(("headshot_chain", state));
        }
        if let Some((_, until)) = self.baton
            && self.time < until
        {
            let whole = self.gear.iter().map(|g| g.baton.1).fold(0.1, f32::max);
            let left = ((until - self.time) / whole).min(1.0);
            out.push(("kill_swap", ProcState::Window(left)));
        } else if trig.buff > 0.0 {
            out.push(("kill_swap", ProcState::Active));
        }
        // 재장전하는 동안에는 아직 없는 탄이다
        if self.player.reload <= 0.0 {
            if gear.extra_last > 0 && ammo == 1 {
                out.push(("multishot_last", ProcState::Ready));
            }
            if gear.extra_first > 0 && trig.fresh {
                out.push(("multishot_first", ProcState::Ready));
            }
        }
        out
    }

    /// 시험용 — 잇단 머리를 하나 센 상태.
    #[cfg(test)]
    pub fn streak_for_test(&mut self) {
        let slot = self.player.weapon;
        self.gear.resize(self.weapons.len(), Gear::default());
        self.gear[slot].streak = (3, 60.0, 3.0);
        self.trig(slot).streak = 1;
    }

    pub(super) fn trig(&mut self, weapon: usize) -> &mut Trig {
        if self.trigs.len() <= weapon {
            self.trigs.resize(weapon + 1, Trig::default());
        }
        &mut self.trigs[weapon]
    }

    fn gear_of(&self, weapon: usize) -> Gear {
        self.gear.get(weapon).copied().unwrap_or_default()
    }

    /// 재장전이 끝났다 — 첫 발 준비, 바통은 끝, 「두 얼굴」은 속성을 바꾼다.
    pub(super) fn reloaded(&mut self, weapon: usize) {
        let t = self.trig(weapon);
        t.fresh = true;
        t.buff = 0.0;
        if let (Some(w), Some(g)) = (self.weapons.get_mut(weapon), self.gear.get_mut(weapon))
            && let Some(second) = &mut g.second
        {
            std::mem::swap(second, &mut w.element);
        }
    }

    /// 무기를 바꿔 들었다 — 처치한 직후면 「바통 터치」를 받는다.
    pub(super) fn switched(&mut self, from: usize, to: usize) {
        if self.weapons.get(from).is_some_and(|w| w.magazine == 0) {
            self.trig(from).buff = 0.0;
        }
        if let Some((damage, until)) = self.baton.take()
            && self.time < until
        {
            self.trig(to).buff = damage;
        }
    }

    /// 방아쇠 한 번 — `last` 는 탄창의 마지막 발인가, `soak` 은 상태를 쌓는 양 (배).
    pub(super) fn fire_player(&mut self, w: &WeaponSpec, last: bool, soak: f32) {
        let slot = self.player.weapon;
        let eye = self.player.eye();
        let fwd = self.player.forward();
        let gear = self.gear_of(slot);
        self.volley += 1;
        let mut gun = Gun::new(slot, w.element, self.volley, &gear);
        gun.soak = soak;
        gun.grant = self.spend_bonus();
        gun.dive = self.dive();
        let (stored, sure) = self.spend_steps();
        gun.sure = sure;
        let damage = (w.damage as f32 * (1.0 + stored)).round() as u32;
        let mut shot = w.shot.clone();
        shot.blast_radius *= gun.dive;
        let w = &WeaponSpec {
            damage,
            shot,
            ..w.clone()
        };
        let trig = self.trig(slot);
        let fresh = std::mem::take(&mut trig.fresh);
        if std::mem::take(&mut trig.armed) {
            gun.burst = Some((gear.streak.1, gear.streak.2));
        }
        // 덤으로 나가는 탄 — 방아쇠 한 번에 한 번만 굴린다
        let mut extra = 0;
        if gear.extra.0 > 0.0 && next_f32(&mut self.rng) < gear.extra.0 {
            extra += gear.extra.1;
        }
        if fresh {
            extra += gear.extra_first;
        }
        if last {
            extra += gear.extra_last;
        }
        // 이끌린 탄은 덜 퍼진다
        let guided = self.guided(eye, fwd, w);
        let (heading, tight) = guided.map_or((fwd, 1.0), |d| (d, 0.25));
        let mut hit_any = false;
        for n in 0..w.pellets * (1 + extra) {
            // 정조준하면 덜 퍼진다. 덤 탄은 조금 옆으로
            let aimed = 1.0 + (0.25 * w.tune.aim_spread - 1.0) * self.player.aim;
            let mut cone = w.spread_deg.to_radians() * aimed * tight;
            let mut gun = gun;
            if n >= w.pellets {
                cone += 1.2f32.to_radians();
                gun.made = true;
                gun.burst = None;
                gun.sure = false;
                gun.grant = None;
                if gear.extra_random {
                    let all = Element::ALL;
                    let k = (next_f32(&mut self.rng) * all.len() as f32) as usize;
                    gun.element = all[k.min(all.len() - 1)];
                }
            } else if n > 0 {
                gun.burst = None; // 산탄은 한 알만 터진다
            }
            let dir = super::spread(heading, cone, &mut self.rng);
            // 궤적은 총구(눈 조금 아래 오른쪽, 1인칭 총 끝 — render.rs 와 맞춘다)에서
            let (sy, cy) = self.player.yaw.sin_cos();
            let muzzle = eye + Vec3::new(sy, -cy, 0.0) * 0.16 - Vec3::Z * 0.15 + fwd * 0.8;
            if w.shot.flies() {
                self.launch(
                    (eye, muzzle),
                    dir,
                    &w.shot,
                    (w.damage, w.range),
                    None,
                    Some(gun),
                );
            } else {
                hit_any |= self.shoot((eye, muzzle), dir, w, gun);
            }
        }
        if hit_any {
            self.player.hit_marker = 0.12;
        }
        if !w.shot.flies() {
            self.volley_over(&gun);
        }
    }

    /// 탄이 다 닿았다 — 머리를 못 맞혔으면 잇단 머리가 끊긴다.
    pub(super) fn volley_over(&mut self, gun: &Gun) {
        let t = self.trig(gun.weapon);
        if !gun.made && t.head_volley != gun.volley {
            t.streak = 0;
        }
    }

    /// 머리를 맞혔다 (덤 탄은 세지 않는다).
    pub(super) fn on_headshot(&mut self, gun: &Pull, i: usize) {
        let gear = self.gear_of(gun.weapon);
        let now = self.time;
        if gear.mark.0 > 0.0 {
            self.enemies[i].afflict.mark = (gear.mark.0, now + gear.mark.1);
        }
        let t = self.trig(gun.weapon);
        if t.head_volley == gun.volley {
            return;
        }
        t.head_volley = gun.volley;
        if gear.streak.0 > 0 {
            t.streak += 1;
            if t.streak >= gear.streak.0 {
                t.streak = 0;
                t.armed = true;
            }
        }
        if gear.refund.0 > 0.0 && next_f32(&mut self.rng) < gear.refund.0 {
            self.give_ammo(gun.weapon, gear.refund.1);
        }
    }

    /// 처치했다 (덤 탄은 세지 않는다). 시체에 남은 상태는 아직 그대로다.
    pub(super) fn on_kill(&mut self, gun: &Pull, i: usize) {
        let gear = self.gear_of(gun.weapon);
        let now = self.time;
        if gear.spread.1 > 0 {
            let statuses = self.enemies[i].afflict.statuses.clone();
            let at = self.enemies[i].pos;
            for k in self.near_enemies(at, gear.spread.0, &[i], gear.spread.1) {
                for s in &statuses {
                    self.enemies[k].afflict.infect(*s);
                }
            }
        }
        let t = self.trig(gun.weapon);
        if std::mem::replace(&mut t.kill_volley, gun.volley) == gun.volley {
            return;
        }
        let magazine = self.weapons.get(gun.weapon).map_or(0, |w| w.magazine);
        self.give_ammo(gun.weapon, (magazine as f32 * gear.refill).ceil() as u32);
        if gear.baton.0 > 0.0 {
            self.baton = Some((gear.baton.0, now + gear.baton.1));
        }
        if gear.moves > 0.0 {
            let p = &mut self.player;
            p.dodge_cooldown = 0.0;
            p.air_jumps = p.moves.air_jumps;
            let full = p.moves.hover_seconds;
            p.hover_fuel = (p.hover_fuel + full * gear.moves).min(full);
        }
    }

    /// 탄을 돌려준다 (가득까지).
    fn give_ammo(&mut self, weapon: usize, n: u32) {
        // 「식기 전에」 동안에는 겹치지 않는다
        if self.frenzied() {
            return;
        }
        let magazine = self.weapons.get(weapon).map_or(0, |w| w.magazine);
        if let Some(a) = self.player.ammo.get_mut(weapon) {
            *a = (*a + n).min(magazine.max(*a));
        }
    }

    /// `at` 둘레의 살아 있는 적 — 가까운 차례로 `count` 까지.
    pub(super) fn near_enemies(
        &self,
        at: Vec3,
        radius: f32,
        skip: &[usize],
        count: u32,
    ) -> Vec<usize> {
        let mut near: Vec<(usize, f32)> = self
            .enemies
            .iter()
            .enumerate()
            .filter(|(i, e)| e.alive() && !skip.contains(i))
            .map(|(i, e)| (i, e.pos.distance(at)))
            .filter(|(_, d)| *d <= radius)
            .collect();
        near.sort_by(|a, b| a.1.total_cmp(&b.1));
        near.truncate(count as usize);
        near.into_iter().map(|(i, _)| i).collect()
    }

    /// `at` 에서 보이는 가장 가까운 적 (몸 가운데까지 `radius` 안).
    fn nearest_seen(&self, at: Vec3, radius: f32, skip: &[usize]) -> Option<usize> {
        self.near_enemies(at, radius + 2.0, skip, u32::MAX)
            .into_iter()
            .map(|i| (i, self.enemies[i].bounds().center()))
            .filter(|(_, c)| c.distance(at) <= radius && self.clear_line(at, *c))
            .min_by(|a, b| a.1.distance(at).total_cmp(&b.1.distance(at)))
            .map(|(i, _)| i)
    }

    /// 벽에서 튕긴 뒤의 방향 — 「길 묻는 탄」은 가까운 적을 향한다.
    pub(super) fn bounce_dir(
        &self,
        gun: &Gun,
        at: Vec3,
        dir: Vec3,
        normal: Vec3,
        skip: &[usize],
    ) -> Vec3 {
        let mirror = (dir - normal * (2.0 * dir.dot(normal))).normalize_or(normal);
        if gun.gear.seek <= 0.0 {
            return mirror;
        }
        self.nearest_seen(at, gun.gear.seek, skip)
            .map_or(mirror, |i| {
                (self.enemies[i].bounds().center() - at).normalize_or(mirror)
            })
    }

    /// 얇은 벽을 뚫는다 — 나가는 자리와 남는 피해 (배). 지형은 뚫지 못한다.
    pub(super) fn through_wall(&self, gun: &mut Gun, at: Vec3, dir: Vec3) -> Option<(Vec3, f32)> {
        let (depth, falloff) = gun.gear.wall;
        if depth <= 0.0 || gun.left == 0 {
            return None;
        }
        let p = at + dir * (depth + 0.01);
        if self.place.floor(p.x, p.y).is_some_and(|h| h >= p.z) {
            return None;
        }
        // 반대쪽에서 되짚어 본다 — 첫 면이 나가는 자리다. 0 이면 아직 벽 속
        let back = self
            .blocks
            .iter()
            .filter_map(|b| b.ray(p, -dir))
            .fold(f32::INFINITY, f32::min);
        if !(1e-4..=depth + 0.02).contains(&back) {
            return None;
        }
        gun.left -= 1;
        Some((p - dir * back + dir * 0.01, 1.0 - falloff))
    }

    /// 적에게 닿은 뒤 — 「삼세번」 폭발과 「떠넘기기」.
    pub(super) fn after_hit(&mut self, gun: &mut Gun, i: usize, at: Vec3, damage: f32) {
        self.burst(gun, at, Vec3::Z);
        let (count, radius, ratio) = gun.gear.hop;
        let mut skip = vec![i];
        let mut from = at;
        for _ in 0..count.min(gun.left) {
            let Some(k) = self.nearest_seen(from, radius, &skip) else {
                return;
            };
            let to = self.enemies[k].bounds().center();
            self.tracers.push(Tracer {
                from,
                to,
                life: TRACER_LIFE * 2.0,
                mine: false,
                color: gun.element.color(),
                shooter: None,
            });
            let side = Gun {
                made: true,
                sure: false,
                grant: None,
                ..*gun
            };
            let kind = self.strike(k, side.hit(damage * ratio, from, false));
            self.add_impact(to, (from - to).normalize_or(Vec3::Z), kind);
            skip.push(k);
            from = to;
        }
    }

    /// 다음 탄 폭발 — 한 번뿐이고, 플레이어는 다치지 않는다.
    pub(super) fn burst(&mut self, gun: &mut Gun, at: Vec3, normal: Vec3) {
        let Some((damage, radius)) = gun.burst.take() else {
            return;
        };
        self.detonate(
            at + normal * 0.05,
            normal,
            damage,
            radius * gun.dive,
            Source::Reaction,
        );
    }

    /// 탄이 아닌 우리 편의 폭발 — 적만 다친다. 내가 낸 것이 아니면 (`source`) 내 폭발의 특전도 일하지 않는다.
    pub(super) fn detonate(
        &mut self,
        at: Vec3,
        normal: Vec3,
        damage: f32,
        radius: f32,
        source: Source,
    ) {
        self.detonate_past(at, normal, (damage, radius), source, &[]);
    }

    /// `skip` 은 다치지 않는다. 다친 적을 돌려준다.
    pub(super) fn detonate_past(
        &mut self,
        at: Vec3,
        normal: Vec3,
        (damage, radius): (f32, f32),
        source: Source,
        skip: &[usize],
    ) -> Vec<usize> {
        let mut hit = Vec::new();
        self.add_impact(at, normal, ImpactKind::Blast(radius));
        if source.mine() {
            self.blasted(at, radius);
        }
        for k in 0..self.enemies.len() {
            if self.state != State::Playing || !self.enemies[k].alive() || skip.contains(&k) {
                continue;
            }
            let body = self.enemies[k].bounds();
            let near = at.clamp(body.min, body.max);
            let d = near.distance(at);
            if d <= radius && (self.clear_line(at, body.center()) || self.clear_line(at, near)) {
                hit.push(k);
                self.strike(
                    k,
                    Hit {
                        damage: damage * (1.0 - 0.5 * d / radius),
                        from: at,
                        head: false,
                        source,
                    },
                );
                if source.mine() {
                    self.blast_hit(k, at);
                }
            }
        }
        hit
    }

    /// 「한 꼬치」 — 한 발에 꿰인 적들을 잇는다.
    pub(super) fn link(&mut self, gun: &Gun, passed: &[usize]) {
        let (share, seconds) = gun.gear.link;
        if share <= 0.0 || passed.len() < 2 {
            return;
        }
        let until = self.time + seconds;
        for &i in passed {
            self.enemies[i].afflict.link = Some((gun.volley, until, share));
        }
    }

    /// 이어진 적들이 함께 다친다.
    pub(super) fn share_damage(&mut self, i: usize, damage: f32) {
        let now = self.time;
        let link = |w: &Self, k: usize| w.enemies[k].linked(now);
        let Some((group, share)) = link(self, i) else {
            return;
        };
        let from = self.enemies[i].bounds().center();
        for k in 0..self.enemies.len() {
            if k != i && self.enemies[k].alive() && link(self, k).is_some_and(|l| l.0 == group) {
                self.strike(
                    k,
                    Hit {
                        damage: damage * share,
                        from,
                        head: false,
                        source: Source::Link,
                    },
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Controls, Player};
    use super::*;
    use crate::sim::element::Status;
    use crate::spec::{BlockSpec, EnemySpec, GameSpec, ShotSpec};

    const DT: f32 = 1.0 / 60.0;

    /// 열린 바닥, 피해 20 짜리 물리 소총 둘. 적은 체력 1000, 눈높이가 가슴(`tall`)이거나 머리다.
    fn arena(at: &[[f32; 3]], tall: bool, gear: Gear) -> World {
        let mut spec = GameSpec::starter();
        spec.blocks.truncate(1);
        spec.player.spawn = [0.0; 3];
        spec.player.yaw_deg = 0.0;
        let gun = &mut spec.weapons[0];
        gun.damage = 20;
        gun.spread_deg = 0.0;
        gun.magazine = 10;
        gun.reload_seconds = 0.2;
        gun.element = Element::Physical;
        spec.weapons = vec![spec.weapons[0].clone(); 2];
        spec.enemies = at
            .iter()
            .map(|p| EnemySpec {
                pos: *p,
                health: 1000,
                speed: 0.0,
                damage: 0,
                height: if tall { 2.4 } else { 1.8 },
                ..spec.enemies[0].clone()
            })
            .collect();
        let mut w = World::from_spec(&spec, 5);
        w.gear[0] = gear;
        w
    }

    fn wait(w: &mut World, n: u32, c: &Controls) {
        for _ in 0..n {
            w.step(DT, c);
        }
    }

    fn fire(w: &mut World) {
        w.player.cooldown = 0.0;
        w.step(
            DT,
            &Controls {
                fire: true,
                ..Controls::default()
            },
        );
        // 반동이 쌓이지 않게
        w.player.kick = 0.0;
    }

    fn hurt(w: &World, i: usize) -> i32 {
        w.enemies[i].max_health() - w.enemies[i].health
    }

    const FRONT: [f32; 3] = [5.0, 0.0, 0.0];

    #[test]
    fn first_and_last_shots_bring_more() {
        let gear = Gear {
            extra_first: 2,
            extra_last: 4,
            ..Gear::default()
        };
        let mut w = arena(&[FRONT], true, gear);
        fire(&mut w);
        assert_eq!(hurt(&w, 0), 20, "재장전한 적이 없다");
        w.player.ammo[0] = 1;
        fire(&mut w);
        assert_eq!(hurt(&w, 0), 20 + 100, "마지막 발");
        let reload = Controls {
            reload: true,
            ..Controls::default()
        };
        wait(&mut w, 20, &reload);
        assert_eq!(w.player.ammo[0], 10);
        fire(&mut w);
        assert_eq!(hurt(&w, 0), 120 + 60, "재장전 뒤 첫 발");
        fire(&mut w);
        assert_eq!(hurt(&w, 0), 200, "둘째 발은 보통");
    }

    #[test]
    fn the_uninvited_shot_has_its_own_element() {
        let gear = Gear {
            extra: (1.0, 1),
            extra_random: true,
            ..Gear::default()
        };
        let mut w = arena(&[FRONT], true, gear);
        w.enemies[0].grow_for_test(100_000);
        let mut seen = Vec::new();
        for _ in 0..200 {
            w.player.ammo[0] = 10;
            fire(&mut w);
            for s in &w.enemies[0].afflict.statuses {
                if !seen.contains(&s.element) {
                    seen.push(s.element);
                }
            }
        }
        assert!(seen.len() >= 3, "물리 총인데 {seen:?}");
    }

    #[test]
    fn kills_spread_status_hand_over_and_refresh_moves() {
        let gear = Gear {
            spread: (5.0, 1),
            baton: (0.5, 4.0),
            moves: 0.5,
            ..Gear::default()
        };
        let mut w = arena(
            &[FRONT, [5.0, 3.0, 0.0], [5.0, 4.0, 0.0], [5.0, -9.0, 0.0]],
            true,
            gear,
        );
        w.enemies[0]
            .afflict
            .infect(Status::new(Element::Cold, &gear));
        w.enemies[0].health = 5;
        w.player.moves.hover_seconds = 2.0;
        w.player.hover_fuel = 0.0;
        w.player.dodge_cooldown = 3.0;
        w.player.air_jumps = 0;
        w.player.on_ground = true;
        let gun = Gun::new(0, Element::Physical, 1, &gear);
        w.strike(0, gun.hit(20.0, Vec3::ZERO, false));
        assert!(!w.enemies[0].alive());
        let cold: Vec<bool> = w
            .enemies
            .iter()
            .skip(1)
            .map(|e| e.afflict.has(Element::Cold))
            .collect();
        assert_eq!(cold, [true, false, false], "가까운 하나에게만");
        let p: &Player = &w.player;
        assert!(p.dodge_cooldown == 0.0 && p.air_jumps == p.moves.air_jumps);
        assert!((p.hover_fuel - 1.0).abs() < 1e-5);
        // 바통 — 바꿔 든 무기만, 재장전하면 끝
        let pick = Controls {
            select: Some(1),
            ..Controls::default()
        };
        w.step(DT, &pick);
        w.enemies[1].pos = Vec3::from(FRONT);
        fire(&mut w);
        assert_eq!(hurt(&w, 1), 30);
        w.reloaded(1);
        fire(&mut w);
        assert_eq!(hurt(&w, 1), 50);
    }

    #[test]
    fn three_heads_in_a_row_arm_a_blast_and_a_miss_breaks_it() {
        let gear = Gear {
            streak: (3, 60.0, 2.5),
            ..Gear::default()
        };
        let mut w = arena(&[FRONT, [5.0, 2.0, 0.0]], false, gear);
        fire(&mut w);
        fire(&mut w);
        w.player.pitch = 0.8;
        fire(&mut w);
        w.player.pitch = 0.0;
        fire(&mut w);
        fire(&mut w);
        assert_eq!(hurt(&w, 1), 0, "빗나가면 처음부터");
        fire(&mut w);
        assert_eq!(hurt(&w, 1), 0, "셋째까지는 보통 탄");
        fire(&mut w);
        assert!(hurt(&w, 1) >= 30, "넷째가 터진다 {}", hurt(&w, 1));
        let after = hurt(&w, 1);
        fire(&mut w);
        assert_eq!(hurt(&w, 1), after, "한 발만");
    }

    #[test]
    fn heads_give_rounds_back_and_mark() {
        let gear = Gear {
            refund: (1.0, 1),
            mark: (0.5, 5.0),
            ..Gear::default()
        };
        let mut w = arena(&[FRONT], false, gear);
        fire(&mut w);
        assert_eq!((hurt(&w, 0), w.player.ammo[0]), (30, 10));
        fire(&mut w);
        assert_eq!(hurt(&w, 0), 30 + 45, "표식이 붙은 뒤로 더 아프다");
        wait(&mut w, 310, &Controls::default());
        fire(&mut w);
        assert_eq!(hurt(&w, 0), 75 + 30, "5초 뒤 풀린다");
    }

    #[test]
    fn statuses_can_survive_and_strengthen_reactions() {
        let base = |keep, power| {
            let gear = Gear {
                keep,
                power,
                ..Gear::default()
            };
            let mut w = arena(&[FRONT, [5.0, 4.0, 0.0]], true, Gear::default());
            w.enemies[0]
                .afflict
                .infect(Status::new(Element::Fire, &gear));
            fire(&mut w);
            (
                hurt(&w, 0),
                hurt(&w, 1),
                w.enemies[0].afflict.has(Element::Fire),
            )
        };
        assert_eq!(base(0.0, (0.0, 0.0)), (100, 0, false));
        assert_eq!(base(1.0, (0.0, 0.0)), (100, 0, true));
        let (near, far, _) = base(0.0, (0.5, 0.5));
        assert_eq!(near, 20 + 120);
        assert!(far > 0, "넓어져 옆까지 닿는다");
    }

    #[test]
    fn afflicted_enemies_take_more() {
        let gear = Gear {
            execute: 0.5,
            ..Gear::default()
        };
        let mut w = arena(&[FRONT], true, gear);
        fire(&mut w);
        w.enemies[0]
            .afflict
            .infect(Status::new(Element::Cold, &gear));
        fire(&mut w);
        assert_eq!(hurt(&w, 0), 20 + 30);
    }

    fn slab(x: f32, thick: f32) -> BlockSpec {
        BlockSpec {
            center: [x, 0.0, 2.0],
            size: [thick, 30.0, 4.0],
            ..GameSpec::starter().blocks[0].clone()
        }
    }

    fn with_wall(at: &[[f32; 3]], wall: BlockSpec, gear: Gear, shot: ShotSpec) -> World {
        let mut w = arena(at, true, gear);
        w.add_block_for_test(&wall);
        w.weapons[0].shot = shot;
        w
    }

    #[test]
    fn thin_walls_are_shot_through_and_thick_ones_are_not() {
        let gear = Gear {
            wall: (0.5, 0.4),
            ..Gear::default()
        };
        for shot in [ShotSpec::hitscan(), ShotSpec::bolt(40.0)] {
            for (thick, want) in [(0.4, 12), (0.6, 0)] {
                let mut w = with_wall(&[[8.0, 0.0, 0.0]], slab(4.0, thick), gear, shot.clone());
                fire(&mut w);
                wait(&mut w, 40, &Controls::default());
                assert_eq!(hurt(&w, 0), want, "{thick}");
            }
        }
    }

    #[test]
    fn skewered_enemies_share_their_pain() {
        let gear = Gear {
            pierce: (1, 0.0),
            link: (0.5, 4.0),
            ..Gear::default()
        };
        for shot in [ShotSpec::hitscan(), ShotSpec::bolt(60.0)] {
            let mut w = arena(&[FRONT, [8.0, 0.0, 0.0], [11.0, 0.0, 0.0]], true, gear);
            w.weapons[0].shot = shot;
            fire(&mut w);
            wait(&mut w, 20, &Controls::default());
            assert_eq!([hurt(&w, 0), hurt(&w, 1), hurt(&w, 2)], [20, 20, 0]);
            w.hurt_enemy(0, 100, Vec3::ZERO);
            assert_eq!([hurt(&w, 0), hurt(&w, 1), hurt(&w, 2)], [120, 70, 0]);
            wait(&mut w, 250, &Controls::default());
            w.hurt_enemy(0, 100, Vec3::ZERO);
            assert_eq!(hurt(&w, 1), 70, "4초 뒤 풀린다");
        }
    }

    #[test]
    fn bounced_shots_seek_and_grow() {
        // 정면 벽 — 그대로면 되돌아오지만, 길 묻는 탄은 옆의 적을 찾는다
        let at = [[4.0, 5.0, 0.0]];
        for shot in [ShotSpec::hitscan(), ShotSpec::bolt(40.0)] {
            for (seek, want) in [(0.0, 0), (8.0, 12)] {
                let gear = Gear {
                    bounce: (1, 0.6),
                    seek,
                    ..Gear::default()
                };
                let mut w = with_wall(&at, slab(7.0, 1.0), gear, shot.clone());
                fire(&mut w);
                wait(&mut w, 40, &Controls::default());
                assert_eq!(hurt(&w, 0), want);
            }
        }
        // 벽 사이에서 두 번 튕겨 돌아온 탄은 두 번 커진다
        let gear = Gear {
            bounce: (2, 1.5),
            ..Gear::default()
        };
        let mut w = with_wall(&[], slab(7.0, 1.0), gear, ShotSpec::hitscan());
        let mut gun = Gun::new(0, Element::Physical, 1, &gear);
        assert_eq!(
            (gun.bounce(), gun.bounce(), gun.bounce()),
            (Some(1.5), Some(1.5), None)
        );
        fire(&mut w);
        assert!(w.tracers.len() >= 2);
    }

    #[test]
    fn a_hit_is_passed_on_to_a_neighbour_once() {
        let gear = Gear {
            hop: (1, 6.0, 0.5),
            ..Gear::default()
        };
        let mut w = arena(&[FRONT, [5.0, 4.0, 0.0], [5.0, -5.0, 0.0]], true, gear);
        fire(&mut w);
        assert_eq!([hurt(&w, 0), hurt(&w, 1), hurt(&w, 2)], [20, 10, 0]);
    }

    #[test]
    fn two_faces_swap_on_reload() {
        let gear = Gear {
            second: Some(Element::Fire),
            ..Gear::default()
        };
        let mut w = arena(&[], true, gear);
        w.reloaded(0);
        assert_eq!(w.weapons[0].element, Element::Fire);
        w.reloaded(0);
        assert_eq!(w.weapons[0].element, Element::Physical);
    }

    #[test]
    fn the_endless_skewer_mixes_pierce_and_bounce_up_to_its_count() {
        let gear = Gear {
            either: (3, 0.5),
            ..Gear::default()
        };
        let mut gun = Gun::new(0, Element::Physical, 1, &gear);
        assert_eq!(gun.pierce(), Some(1.5));
        assert_eq!(gun.bounce(), Some(1.5));
        assert_eq!(gun.pierce(), Some(1.5));
        assert_eq!(gun.pierce(), None);
        // 무엇을 섞어도 다섯 번까지
        let gear = Gear {
            pierce: (4, 0.0),
            either: (3, 0.0),
            bounce: (3, 1.0),
            ..Gear::default()
        };
        let mut gun = Gun::new(0, Element::Physical, 1, &gear);
        let n = std::iter::from_fn(|| gun.pierce().or_else(|| gun.bounce())).count();
        assert_eq!(n, 5);
    }

    /// 영웅·전설 무기를 마구 뽑아 무리에 쏜다 — 멈추지 않고, 같은 본체의 맨 무기보다 터무니없이 세지지 않는다. `--nocapture` 로 배수를 본다.
    #[test]
    fn no_roll_runs_away() {
        let table = std::sync::Arc::new(crate::loot::tests::table());
        let crowd: Vec<[f32; 3]> = (0..12)
            .map(|i| [6.0 + (i / 4) as f32 * 2.0, (i % 4) as f32 * 2.0 - 2.0, 0.0])
            .collect();
        // 4초 동안 무리 전체에 준 피해
        let run = |weapon: WeaponSpec| {
            let mut w = arena(&crowd, false, Gear::default());
            w.add_block_for_test(&slab(14.0, 0.5));
            w.loot = Some(table.clone());
            w.player.max_health = 1_000_000;
            w.player.health = 1_000_000;
            w.enemies.iter_mut().for_each(|e| e.grow_for_test(5000));
            w.set_weapons(vec![weapon]);
            for _ in 0..240 {
                w.step(
                    DT,
                    &Controls {
                        fire: true,
                        ..Controls::default()
                    },
                );
                w.player.kick = 0.0;
                w.player.pos = Vec3::ZERO;
            }
            (0..crowd.len()).map(|i| hurt(&w, i)).sum::<i32>() as f32
        };
        let mut seed = 99;
        let mut rows = Vec::new();
        let mut plain = std::collections::HashMap::new();
        for n in 0..240 {
            let floor = if n % 2 == 0 {
                crate::spec::Rarity::Epic
            } else {
                crate::spec::Rarity::Legendary
            };
            let item = table.roll(floor, &mut || next_f32(&mut seed));
            let bare = crate::loot::Item {
                options: Vec::new(),
                ..item.clone()
            };
            let base = *plain
                .entry((item.base.clone(), item.element as u8))
                .or_insert_with(|| run(table.build(&bare).unwrap()));
            let w = table.build(&item).unwrap();
            let ids: Vec<String> = item.options.iter().map(|o| o.id.clone()).collect();
            rows.push((run(w) / base.max(1.0), item.base, ids));
        }
        rows.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mid = rows[rows.len() / 2].0;
        println!("가운데 {mid:.2}배");
        for r in rows.iter().take(8).chain(rows.iter().rev().take(3)) {
            println!("{:.2}배 {} {:?}", r.0, r.1, r.2);
        }
        // 셋씩 줄지어 선 무리라 관통에 가장 유리하다 — 2026-12-26 에 잰 최고가 7.5배
        assert!(rows[0].0 < 12.0, "{:?}", rows[0]);
        assert!((0.9..2.5).contains(&mid), "{mid}");
    }

    /// 덤 탄은 처치·머리 옵션을 일으키지 않는다.
    #[test]
    fn made_shots_do_not_trigger_options() {
        let gear = Gear {
            refund: (1.0, 1),
            baton: (0.5, 4.0),
            ..Gear::default()
        };
        let mut w = arena(&[FRONT], false, gear);
        w.player.ammo[0] = 5;
        let gun = Gun {
            made: true,
            ..Gun::new(0, Element::Physical, 1, &gear)
        };
        w.strike(0, gun.hit(5000.0, Vec3::ZERO, true));
        assert!(!w.enemies[0].alive());
        assert!(w.player.ammo[0] == 5 && w.baton.is_none());
    }

    #[test]
    fn procs_tell_what_the_next_shot_or_swap_will_do() {
        let mut w = World::from_spec(&crate::spec::GameSpec::starter(), 1);
        w.gear = vec![Gear::default(); w.weapons.len()];
        assert!(w.procs().is_empty(), "옵션이 없으면 조용하다");
        w.gear[0] = Gear {
            streak: (3, 60.0, 3.0),
            extra_first: 1,
            extra_last: 1,
            baton: (0.5, 4.0),
            ..Gear::default()
        };
        assert!(w.procs().is_empty(), "준비된 것이 없으면 조용하다");
        w.trig(0).streak = 2;
        w.trig(0).fresh = true;
        let count = ("headshot_chain", ProcState::Count(2, 3));
        let first = ("multishot_first", ProcState::Ready);
        assert_eq!(w.procs(), [count, first]);
        w.trig(0).armed = true;
        w.trig(0).fresh = false;
        w.player.ammo[0] = 1;
        w.baton = Some((0.5, w.time + 2.0));
        let armed = ("headshot_chain", ProcState::Ready);
        let swap = ("kill_swap", ProcState::Window(0.5));
        let last = ("multishot_last", ProcState::Ready);
        assert_eq!(w.procs(), [armed, swap, last]);
        // 재장전하는 동안 마지막 발은 알리지 않는다
        w.player.reload = 1.0;
        assert_eq!(w.procs(), [armed, swap]);
        // 바꿔 들면 그 무기의 탄창 동안
        w.switched(0, 1);
        w.player.weapon = 1;
        w.player.reload = 0.0;
        assert_eq!(w.procs(), [("kill_swap", ProcState::Active)]);
        w.place.peaceful = true;
        assert!(w.procs().is_empty());
    }
}
