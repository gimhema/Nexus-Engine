//! 속성 · 상태이상 · 반응 — 설계는 `WEAPON_DESIGN.md` 2장.
//!
//! | | |
//! |---|---|
//! | 쌓기 | 속성 무기로 준 피해만큼 게이지가 찬다. 최대 체력의 30%(많아야 120)면 상태가 걸린다 |
//! | 반응 | 상태가 걸린 적을 짝 속성으로 맞히면 일어나고, 재료가 된 상태는 사라진다 |
//! | 연쇄 없음 | 반응과 화상의 피해는 게이지를 채우지 않고 다른 반응·옵션도 일으키지 않는다 |
//! | 플레이어 | 반응 피해를 입지 않는다 |

use super::gear::Pull;
use super::{Aabb, Enemy, ImpactKind, Side, World, next_f32};
use crate::options::Gear;
use crate::spec::Element;
use nexus_core::{Vec2, Vec3};

/// 머리를 맞혔을 때의 피해 (배).
pub const HEAD_DAMAGE: f32 = 1.5;
/// 최대 체력이 이 이상이면 보스 — 기절하지 않고 느려진다.
pub const BOSS_HEALTH: i32 = 500;
/// 이 이상이면 센 적 (레벨을 뺀 체력).
const BIG_HEALTH: i32 = 80;
/// 함께 걸리는 상태 수.
const MAX_STATUS: usize = 2;
/// 상태가 걸리는 데 필요한 피해 — 최대 체력의 비율과 상한.
const GAUGE_RATIO: f32 = 0.3;
const GAUGE_MAX: f32 = 120.0;
/// 맞지 않으면 이만큼 뒤부터 (초) 게이지가 줄어드는 빠르기 (1초에 가득의 몇 배).
const GAUGE_HOLD: f32 = 3.0;
const GAUGE_DECAY: f32 = 0.35;
/// 화상의 초당 피해와 한 번에 들어가는 간격 (초).
const BURN: f32 = 8.0;
const BURN_TICK: f32 = 0.5;
/// 상태가 한 번 겹칠 때마다 깊어지는 정도와, 아무리 겹쳐도 남는 빠르기 (배).
const STACK_DEPTH: f32 = 0.5;
const PACE_MIN: f32 = 0.2;
/// 한기에 걸린 적의 빠르기, 감염된 적이 주는 피해, 감전된 실드가 받는 피해 (배).
const COLD_SPEED: f32 = 0.65;
const VIRUS_DAMAGE: f32 = 0.85;
const SHOCK_SHIELD: f32 = 1.5;
/// 전자전 — 실드 피해, 기절 확률과 시간 (초), 더 받는 피해 (배)와 시간 (초).
const EMP_SHIELD: f32 = 200.0;
const STUN_CHANCE: f32 = 0.35;
const STUN_TIME: f32 = 1.5;
const WEAK: f32 = 1.25;
const WEAK_TIME: f32 = 5.0;
/// 방사능이 생체류에게 주는 피해 (배).
const RADIATION_ORGANIC: f32 = 2.5;
/// 반응 이름을 화면에 띄우는 시간 (초).
pub const REACTION_SHOW: f32 = 1.2;

/// 두 속성이 만나 일어나는 일.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reaction {
    /// 화상 + 물리.
    Explosion,
    /// 감전 + 바이러스.
    Emp,
    /// 감전 + 불.
    Radiation,
}

impl Reaction {
    /// 순서와 상관없는 짝.
    #[must_use]
    pub fn of(a: Element, b: Element) -> Option<Self> {
        let is = |x, y| (a, b) == (x, y) || (a, b) == (y, x);
        if is(Element::Fire, Element::Physical) {
            Some(Self::Explosion)
        } else if is(Element::Shock, Element::Virus) {
            Some(Self::Emp)
        } else if is(Element::Shock, Element::Fire) {
            Some(Self::Radiation)
        } else {
            None
        }
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Explosion => "폭발",
            Self::Emp => "전자전",
            Self::Radiation => "방사능",
        }
    }

    /// 화면 그림 이름 (`ui/images/<이름>.png`).
    #[must_use]
    pub fn icon(self) -> &'static str {
        match self {
            Self::Explosion => "re_explosion",
            Self::Emp => "re_emp",
            Self::Radiation => "re_radiation",
        }
    }

    /// (반경 m, 피해).
    fn power(self) -> (f32, f32) {
        match self {
            Self::Explosion => (3.0, 80.0),
            Self::Emp => (6.0, 0.0),
            Self::Radiation => (4.0, 60.0),
        }
    }
}

/// 걸린 상태 하나.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Status {
    pub element: Element,
    /// 남은 시간 (초).
    pub left: f32,
    /// 반응해도 남을 확률 · 반응의 피해와 범위에 더하는 비율 — 건 무기의 옵션.
    keep: f32,
    power: (f32, f32),
    /// 「연쇄 폭발」 로 옮아온 횟수.
    pub(super) hops: u8,
    /// 겹친 횟수 (1 부터) — 특전이 있을 때만 는다.
    pub stacks: u8,
    /// 전투 비서가 건 것 — 그 화상은 내 처치로 치지 않는다.
    pub(super) helped: bool,
}

impl Status {
    #[must_use]
    pub fn new(element: Element, gear: &Gear) -> Self {
        Self {
            element,
            left: element.status_seconds(),
            keep: gear.keep,
            power: gear.power,
            hops: 0,
            stacks: 1,
            helped: false,
        }
    }
}

/// 적 하나의 상태이상.
#[derive(Clone, Debug, Default)]
pub struct Afflict {
    /// 오래된 것부터.
    pub statuses: Vec<Status>,
    /// 쌓이는 중인 것 (속성, 쌓인 피해, 마지막으로 쌓인 시각).
    gauges: Vec<(Element, f32, f32)>,
    burn: f32,
    stun_until: f32,
    slow_until: f32,
    weak_until: f32,
    /// 「속박」 — 묶여 있는 때와, 보스가 다시 묶일 수 있는 시각.
    pub(super) bound_until: f32,
    pub(super) bind_ready: f32,
    /// 「장갑 파쇄」 — 방패가 열려 있는 때.
    pub(super) open_until: f32,
    /// 「갈고리 사냥」 — 어디를 맞아도 약점인 때.
    pub(super) bare_until: f32,
    /// 「밀어내기」 — 밀려나는 속도 (m/s).
    pub(super) shove: Vec2,
    /// 「해킹」 — 아군인 때와 노리는 적.
    pub(super) turned_until: f32,
    pub(super) foe: Option<usize>,
    /// 밀려나기 시작한 때와 해킹당한 때 — 몸짓용.
    pub knocked_at: Option<f32>,
    pub hacked_at: Option<f32>,
    /// 「과녁」 — 더 받는 피해 비율과 끝나는 시각.
    pub(super) mark: (f32, f32),
    /// 출혈 — 상태 자리를 차지하지 않는다.
    pub bleed: super::bleed::Bleed,
    /// 「한 꼬치」 — 묶음 번호, 끝나는 시각, 나누는 비율.
    pub(super) link: Option<(u32, f32, f32)>,
}

impl Afflict {
    #[must_use]
    pub fn has(&self, element: Element) -> bool {
        self.statuses.iter().any(|s| s.element == element)
    }

    /// 상태가 깊은 정도 — 없으면 0, 걸리면 1, 겹칠 때마다 조금 더.
    fn depth(&self, element: Element) -> f32 {
        let s = self.statuses.iter().find(|s| s.element == element);
        s.map_or(0.0, |s| 1.0 + STACK_DEPTH * f32::from(s.stacks - 1))
    }

    /// 짝이 되는 상태가 있으면 그 상태를 써 버리고 반응과 상태를 돌려준다. 먼저 걸린 것부터.
    fn react(
        &mut self,
        with: Element,
        rand: &mut dyn FnMut() -> f32,
    ) -> Option<(Reaction, Status)> {
        let (i, r) = self
            .statuses
            .iter()
            .enumerate()
            .find_map(|(i, s)| Reaction::of(s.element, with).map(|r| (i, r)))?;
        let s = self.statuses[i];
        if s.keep <= 0.0 || rand() >= s.keep {
            self.statuses.remove(i);
        } else {
            self.statuses[i].stacks = 1; // 남더라도 겹친 것은 다 쓴다
        }
        Some((r, s))
    }

    /// 짝이 되는 상태를 써 버리고 반응을 돌려준다 — 비서의 것이라 옵션은 보지 않는다.
    pub(super) fn spend(&mut self, with: Element) -> Option<Reaction> {
        let of = |s: &Status| Reaction::of(s.element, with);
        let i = self.statuses.iter().position(|s| of(s).is_some())?;
        of(&self.statuses.remove(i))
    }

    /// 비서가 게이지를 쌓는다 — 걸려 있는 것은 시간만 늘리고, 자리가 없으면 걸지 않는다. 막 걸렸으면 `true`.
    pub(super) fn seed(&mut self, status: Status, amount: f32, full: f32, now: f32) -> bool {
        let same = |s: &&mut Status| s.element == status.element;
        if let Some(s) = self.statuses.iter_mut().find(same) {
            s.left = s.left.max(status.left);
            return false;
        }
        self.statuses.len() < MAX_STATUS && self.build(status, amount, full, now, 1)
    }

    /// 상태를 건다 — 이미 있으면 새로 고치고, 자리가 없으면 가장 오래된 것을 밀어낸다.
    pub(super) fn infect(&mut self, status: Status) {
        if let Some(s) = self
            .statuses
            .iter_mut()
            .find(|s| s.element == status.element)
        {
            *s = Status {
                left: s.left.max(status.left),
                stacks: s.stacks.max(status.stacks),
                ..status
            };
            return;
        }
        if self.statuses.len() >= MAX_STATUS {
            self.statuses.remove(0);
        }
        self.statuses.push(status);
    }

    /// 게이지를 쌓는다 — 새 상태가 막 걸리거나 (`most` 까지) 겹쳤으면 `true`.
    fn build(&mut self, status: Status, amount: f32, full: f32, now: f32, most: u8) -> bool {
        let element = status.element;
        if status.left <= 0.0 {
            return false;
        }
        if self.has(element) {
            self.infect(status);
        }
        let same = |s: &Status| s.element == element;
        let old = self.statuses.iter().position(same);
        if old.is_some_and(|k| self.statuses[k].stacks >= most) {
            return false;
        }
        let i = self
            .gauges
            .iter()
            .position(|g| g.0 == element)
            .unwrap_or_else(|| {
                self.gauges.push((element, 0.0, now));
                self.gauges.len() - 1
            });
        self.gauges[i].1 += amount;
        self.gauges[i].2 = now;
        if self.gauges[i].1 >= full {
            self.gauges.remove(i);
            match old {
                Some(k) => self.statuses[k].stacks += 1,
                None => self.infect(status),
            }
            return true;
        }
        false
    }
}

/// 피해를 준 것.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Source {
    /// 플레이어의 탄 — 옵션이 발동한다.
    Gun(Pull),
    /// 반응.
    Reaction,
    /// 화상 — 움찔하지 않는다.
    Burn,
    /// 이어진 적에게서 넘어온 것 — 다시 넘어가지 않는다.
    Link,
    /// 수비 포탑.
    Turret,
    /// 전투 비서.
    Helper,
    /// 비서가 일으킨 반응 · 비서가 건 화상.
    Assist,
    Smolder,
}

impl Source {
    /// 플레이어가 한 것인가 — 처치가 조건인 특전과 옵션은 이것만 본다.
    pub(super) fn mine(self) -> bool {
        !matches!(
            self,
            Self::Turret | Self::Helper | Self::Assist | Self::Smolder
        )
    }

    fn burns(self) -> bool {
        matches!(self, Self::Burn | Self::Smolder)
    }
}

/// 적에게 들어가는 피해 하나.
#[derive(Clone, Copy, Debug)]
pub(super) struct Hit {
    pub damage: f32,
    /// 피해가 온 쪽 — 정면이면 방패가 막는다.
    pub from: Vec3,
    pub head: bool,
    pub source: Source,
}

impl Enemy {
    #[cfg(test)]
    pub fn grow_for_test(&mut self, health: i32) {
        self.max_health = health;
        self.health = health;
        self.tough = 1.0;
    }

    /// 이어져 있으면 묶음 번호와 나누는 비율.
    #[must_use]
    pub fn linked(&self, now: f32) -> Option<(u32, f32)> {
        self.afflict.link.filter(|l| now < l.1).map(|l| (l.0, l.2))
    }

    #[must_use]
    pub fn boss(&self) -> bool {
        self.base_health() >= BOSS_HEALTH
    }

    #[must_use]
    pub fn health_ratio(&self) -> f32 {
        self.health.max(0) as f32 / self.max_health.max(1) as f32
    }

    /// 상태가 걸리는 데 필요한 피해.
    pub(super) fn gauge_full(&self) -> f32 {
        (self.max_health as f32 * GAUGE_RATIO)
            .round()
            .clamp(1.0, GAUGE_MAX * self.tough)
    }

    /// 센 적인가 — 튼튼하거나 방패를 들었다. 끌려오거나 밀려나지 않고, 약점이 표시된다.
    #[must_use]
    pub fn big(&self) -> bool {
        self.base_health() >= BIG_HEALTH || self.guard > 0.0
    }

    /// 가장 많이 쌓인 속성과 그 비율.
    #[must_use]
    pub fn building(&self) -> Option<(Element, f32)> {
        self.afflict
            .gauges
            .iter()
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|g| (g.0, (g.1 / self.gauge_full()).min(1.0)))
    }

    /// `until` 까지 기절한다 — 보스는 느려진다.
    pub(super) fn daze(&mut self, until: f32) {
        let boss = self.boss();
        let a = &mut self.afflict;
        let end = if boss {
            &mut a.slow_until
        } else {
            &mut a.stun_until
        };
        *end = end.max(until);
    }

    /// `until` 까지 느려진다.
    pub(super) fn slow(&mut self, until: f32) {
        self.afflict.slow_until = self.afflict.slow_until.max(until);
    }

    #[must_use]
    pub fn stunned(&self, now: f32) -> bool {
        now < self.afflict.stun_until
    }

    /// 움직이고 쏘는 빠르기 (배).
    /// `wounds` 는 「깊은 상처」.
    pub(super) fn pace(&self, now: f32, wounds: f32) -> f32 {
        if self.stunned(now) {
            0.0
        } else if self.afflict.has(Element::Cold) {
            let slow = (1.0 - COLD_SPEED) * self.afflict.depth(Element::Cold);
            (1.0 - slow - wounds).max(PACE_MIN)
        } else if now < self.afflict.slow_until {
            COLD_SPEED
        } else {
            1.0
        }
    }

    /// 한 발에 주는 피해.
    pub(super) fn might(&self, wounds: f32) -> u32 {
        if self.afflict.has(Element::Virus) {
            let less = (1.0 - VIRUS_DAMAGE) * self.afflict.depth(Element::Virus);
            (self.damage as f32 * (1.0 - less - wounds).max(0.0)).round() as u32
        } else {
            self.damage
        }
    }

    /// 머리 판정 상자 — 몸 상자의 위쪽 가운데.
    #[must_use]
    pub fn head(&self) -> Aabb {
        let half = (self.height * 0.13).min(self.half());
        Aabb {
            min: self.pos + Vec3::new(-half, -half, self.height * self.head_from),
            max: self.pos + Vec3::new(half, half, self.height),
        }
    }

    /// 머리가 시작되는 높이 (키의 비율)를 모델에 맞춘다.
    pub fn fit_head(&mut self, from: f32) {
        if from.is_finite() {
            self.head_from = from.clamp(0.5, 0.92);
        }
    }
}

impl World {
    /// 적이 다쳤다. 맞은 자리에 낼 이펙트를 돌려준다.
    pub(super) fn strike(&mut self, i: usize, mut hit: Hit) -> ImpactKind {
        let now = self.time;
        let (raw, from) = (hit.damage, hit.from);
        let gun = match hit.source {
            Source::Gun(g) => Some(g),
            _ => None,
        };
        let gear = gun.and_then(|g| self.gear.get(g.weapon)).copied();
        // 옵션이 만든 탄은 처치·머리·반응 옵션을 일으키지 않는다
        let trigger = gun.filter(|g| !g.made);
        let might = self.might();
        let (soak, life) = (self.soak(), self.status_life());
        let (crit, crit_power) = (self.crit_chance(), self.crit_power());
        let mine = hit.source.mine();
        let more = 1.0 + self.boost().damage;
        let most = gun.map_or(1, |g| self.stacks(g.element));
        let rng = &mut self.rng;
        let Some(e) = self.enemies.get_mut(i).filter(|e| e.alive()) else {
            return ImpactKind::Enemy;
        };
        let side = e.side_of(hit.from);
        let blocked = e.guard > 0.0
            && now >= e.afflict.open_until
            && !hit.source.burns()
            && e.faces(hit.from);
        // 이어진 적에게서 넘어온 피해에는 이미 레벨과 특전이 들어 있다
        let mut damage = match hit.source {
            Source::Link => hit.damage,
            _ if mine => hit.damage * might * super::agility::cull(e, self.perks.cull) * more,
            _ => hit.damage * might,
        };
        // 몸에 맞은 탄도 치명타가 될 수 있다
        let bare = now < e.afflict.bare_until;
        let cut = e.afflict.bleed.edge(now);
        let (crit, crit_power) = (crit + cut.0, crit_power + cut.1);
        let weakness = gun.is_some() && !blocked && (hit.head || bare) && e.big();
        if gun.is_some_and(|g| g.sure) && !blocked {
            hit.head = true;
        }
        if gun.is_some() && !blocked && !hit.head {
            hit.head = bare || (crit > 0.0 && next_f32(rng) < crit);
        }
        if hit.head && !blocked {
            damage *= HEAD_DAMAGE * (1.0 + gear.map_or(0.0, |g| g.head) + crit_power);
        }
        if now < e.afflict.weak_until {
            damage *= WEAK;
        }
        if now < e.afflict.mark.1 {
            damage *= 1.0 + e.afflict.mark.0;
        }
        if !e.afflict.statuses.is_empty() {
            damage *= 1.0 + gear.map_or(0.0, |g| g.execute);
        }
        let damage = if blocked {
            (damage * (1.0 - e.guard)).round().max(1.0)
        } else {
            damage.round()
        };
        // 실드가 먼저 받는다
        let mut left = damage;
        let had_shield = e.shield > 0.0;
        let mut shield_broke = false;
        if had_shield {
            let k = 1.0 + (SHOCK_SHIELD - 1.0) * e.afflict.depth(Element::Shock);
            let taken = (damage * k).min(e.shield);
            e.shield -= taken;
            left -= taken / k;
            shield_broke = e.shield <= 0.0;
        }
        let tenths = |e: &Enemy| (e.max_health - e.health) * 10 / e.max_health.max(1);
        let before = tenths(e);
        let dealt = damage - left + left.min(e.health as f32);
        e.health -= left.round() as i32;
        // 보스는 체력이 10% 깎일 때마다 처치 한 번으로 친다. 쓰러뜨린 것은 아래에서
        let bites = if e.boss() && e.health > 0 {
            tenths(e) - before
        } else {
            0
        };
        if !blocked && !hit.source.burns() {
            e.flash = 0.08;
            // 큰 적은 웬만한 탄에 움찔하지 않는다 — 연사에 묶여 공격 동작이 안 보이지 않게
            if damage as i32 * 12 >= e.max_health {
                e.hit_at = now;
                e.hit_side = side;
            }
        }
        if !e.alert {
            e.alert = true;
            e.alerted_at = now;
        }
        if mine && !hit.source.burns() {
            e.angry = now + super::posts::ANGRY;
        }
        let mut reaction = None;
        let mut applied_status = None;
        if let Some(gun) = gun {
            let gear = gear.unwrap_or_default();
            reaction = e.afflict.react(gun.element, &mut || next_f32(rng));
            if reaction.is_none() {
                let full = e.gauge_full();
                let amount = damage * (1.0 + gear.buildup) * soak * gun.soak;
                let mut status = Status::new(gun.element, &gear);
                status.left *= life;
                if e.afflict.build(status, amount, full, now, most) {
                    applied_status = Some(gun.element);
                }
            }
            // 「성과급」 — 보너스 탄은 상태를 바로 건다
            if let Some(element) = gun.grant.filter(|_| !blocked) {
                let mut status = Status::new(element, &gear);
                status.left *= life;
                e.afflict.infect(status);
                applied_status = Some(element);
            }
            self.last_hit = Some((i, now));
        }
        if gun.is_some() {
            if blocked {
                self.sound(super::SoundEvent::HitGuardBlock);
            } else if shield_broke {
                self.sound(super::SoundEvent::ShieldBreak);
            } else if had_shield {
                self.sound(super::SoundEvent::HitShield);
            } else if hit.head {
                self.sound(super::SoundEvent::HitHeadshot);
            } else {
                self.sound(super::SoundEvent::HitBody);
            }
            if let Some(v) = self.enemies[i].beast_voice().filter(|_| !blocked) {
                let at = self.enemies[i].bounds().center();
                self.sound_at(super::SoundEvent::Nest(v.hit), at);
            }
        }
        if let Some(el) = applied_status {
            self.sound(super::SoundEvent::StatusApplied(el));
        }
        if mine {
            self.skill_event(super::actives::Event::Dealt(dealt));
            for _ in 0..bites {
                self.felled();
            }
        }
        if weakness {
            self.found_weakness();
        }
        let e = &mut self.enemies[i];
        // 산탄 여러 알이 같은 tick 에 맞아도 처치는 한 번
        if e.health <= 0 && e.died_at.is_none() {
            e.died_at = Some(now);
            e.fell_back = side == Side::Front;
            let boss = e.boss();
            let xp = e.xp();
            let line = match self.rank {
                Some(_) => format!("{} 처치 · 경험치 {xp}", e.name),
                None => format!("{} 처치", e.name),
            };
            self.say(line);
            let body = self.enemies[i].bounds().center();
            let cry = match self.enemies[i].beast_voice().filter(|_| !boss) {
                Some(v) => super::SoundEvent::Nest(v.die),
                None => super::SoundEvent::EnemyDie { boss },
            };
            self.sound_at(cry, body);
            self.sound(super::SoundEvent::KillConfirm);
            self.earn(xp);
            if let Some(g) = &trigger {
                self.on_kill(g, i);
            }
            if boss {
                self.cores += 1;
            }
            if mine {
                self.felled();
                if self.enemies[i].big() {
                    self.scavenge(); // 튼튼한 적은 한 번 더
                }
                self.pay(i, hit.source);
            }
            self.drop_loot(i);
            self.drop_parts(i);
        }
        if let Some(g) = &trigger {
            self.call_support(i);
            if !blocked {
                self.wound(i, g);
            }
        }
        if let Some(g) = trigger.filter(|_| hit.head && !blocked) {
            self.on_headshot(&g, i);
        }
        if !matches!(hit.source, Source::Link | Source::Assist | Source::Smolder) {
            self.share_damage(i, damage);
        }
        if let Some((r, s)) = reaction {
            self.reacted();
            let blast = r == Reaction::Explosion;
            let (scale, wide) = self.stacked(&s, blast);
            let dive = gun.filter(|_| blast).map_or(1.0, |g| g.dive);
            let size = (1.0 + s.power.0 + scale, (1.0 + s.power.1 + wide) * dive);
            self.react(r, i, size, Some(s.hops), true);
            self.warmed();
            if trigger.is_some() {
                self.chain(i, gear.map_or((0.0, 0, 0.0), |g| g.chain));
            }
        }
        if let Some(g) = &trigger {
            self.coat(i, g, raw, from);
        }
        if blocked {
            ImpactKind::Wall
        } else if hit.head {
            ImpactKind::Crit
        } else {
            ImpactKind::Enemy
        }
    }

    /// 무기와 상관없는 피해.
    #[cfg(test)]
    pub(crate) fn hurt_enemy(&mut self, i: usize, damage: i32, from: Vec3) -> ImpactKind {
        self.strike(
            i,
            Hit {
                damage: damage as f32,
                from,
                head: false,
                source: Source::Reaction,
            },
        )
    }

    /// 「도미노」 — 둘레의 상태에 걸린 적들도 그 상태의 반응을 일으킨다. 거기서 더 옮지는 않는다.
    fn chain(&mut self, from: usize, (radius, count, scale): (f32, u32, f32)) {
        if count == 0 {
            return;
        }
        let at = self.enemies[from].pos;
        let mut near: Vec<(usize, f32)> = self
            .enemies
            .iter()
            .enumerate()
            .filter(|(i, e)| *i != from && e.alive())
            .map(|(i, e)| (i, e.pos.distance(at)))
            .filter(|(_, d)| *d <= radius)
            .collect();
        near.sort_by(|a, b| a.1.total_cmp(&b.1));
        let mut left = count;
        for (i, _) in near {
            if left == 0 {
                break;
            }
            let e = &mut self.enemies[i];
            let found = e.afflict.statuses.iter().position(|s| {
                e.health > 0
                    && Element::ALL
                        .iter()
                        .any(|b| Reaction::of(s.element, *b).is_some())
            });
            let Some(k) = found else { continue };
            let element = e.afflict.statuses.remove(k).element;
            let r = Element::ALL.iter().find_map(|b| Reaction::of(element, *b));
            if let Some(r) = r {
                left -= 1;
                self.react(r, i, (scale, 1.0), None, true);
            }
        }
    }

    /// `i` 번 적의 자리에서 반응이 일어난다. `scale` 은 피해와 범위 (배), `hops` 는 반응한 화상이 옮아온 횟수
    /// (`None` 이면 더 옮지 않는다). `mine` 이 아니면 비서가 일으킨 것 — 다른 특전을 일으키지 않는다.
    pub(super) fn react(
        &mut self,
        r: Reaction,
        i: usize,
        (scale, wide): (f32, f32),
        hops: Option<u8>,
        mine: bool,
    ) {
        let now = self.time;
        let at = self.enemies[i].bounds().center();
        let (radius, power) = r.power();
        let might = self.might();
        let stun = self.perks.stun;
        let blast = r == Reaction::Explosion;
        let grow = if blast { 1.0 + self.perks.blast } else { 1.0 };
        let combo = if mine { self.reaction_width() } else { 1.0 };
        let radius = radius * wide * combo * (1.0 + self.perks.wide) * grow;
        let blast = blast && mine;
        if blast {
            self.blasted(at, radius);
        }
        self.reacted = Some((r, now));
        self.sound_at(super::SoundEvent::Reaction(r), at);
        self.add_impact(
            at,
            Vec3::Z,
            match r {
                Reaction::Explosion => ImpactKind::Blast(radius),
                Reaction::Emp => ImpactKind::Emp(radius),
                Reaction::Radiation => ImpactKind::Radiation(radius),
            },
        );
        for k in 0..self.enemies.len() {
            if !self.enemies[k].alive() {
                continue;
            }
            let body = self.enemies[k].bounds();
            let near = at.clamp(body.min, body.max);
            let d = near.distance(at);
            if d > radius || !(self.clear_line(at, body.center()) || self.clear_line(at, near)) {
                continue;
            }
            let roll = if r == Reaction::Emp {
                next_f32(&mut self.rng)
            } else {
                1.0
            };
            let e = &mut self.enemies[k];
            if r == Reaction::Emp {
                e.shield = (e.shield - EMP_SHIELD * might).max(0.0);
                e.afflict.weak_until = now + WEAK_TIME;
                if e.boss() {
                    e.afflict.slow_until = now + STUN_TIME;
                } else if !e.organic && roll < STUN_CHANCE + stun {
                    e.afflict.stun_until = now + STUN_TIME;
                }
                continue;
            }
            let organic = if r == Reaction::Radiation && e.organic {
                RADIATION_ORGANIC
            } else {
                1.0
            };
            self.strike(
                k,
                Hit {
                    damage: power * scale * organic * (1.0 - 0.5 * d / radius),
                    from: at,
                    head: false,
                    source: if mine {
                        Source::Reaction
                    } else {
                        Source::Assist
                    },
                },
            );
            if blast {
                self.blast_hit(k, at);
                if let Some(hops) = hops.filter(|_| k != i) {
                    self.spread_burn(k, hops);
                }
            }
        }
    }

    /// 걸린 상태의 시간을 먹이고 화상 피해를 준다.
    pub(super) fn step_afflictions(&mut self, dt: f32) {
        let now = self.time;
        let hold = GAUGE_HOLD + self.perks.venom;
        for i in 0..self.enemies.len() {
            let e = &mut self.enemies[i];
            if !e.alive() {
                e.afflict = Afflict::default();
                continue;
            }
            let full = e.gauge_full();
            let a = &mut e.afflict;
            a.statuses.retain_mut(|s| {
                s.left -= dt;
                s.left > 0.0
            });
            a.gauges.retain_mut(|g| {
                if now - g.2 > hold {
                    g.1 -= full * GAUGE_DECAY * dt;
                }
                g.1 > 0.0
            });
            let Some(fire) = a.statuses.iter().find(|s| s.element == Element::Fire) else {
                a.burn = 0.0;
                continue;
            };
            let source = if fire.helped {
                Source::Smolder
            } else {
                Source::Burn
            };
            let depth = 1.0 + STACK_DEPTH * f32::from(fire.stacks - 1);
            a.burn += dt;
            if a.burn >= BURN_TICK {
                a.burn -= BURN_TICK;
                let from = e.pos;
                self.strike(
                    i,
                    Hit {
                        damage: BURN * BURN_TICK * depth,
                        from,
                        head: false,
                        source,
                    },
                );
            }
        }
    }

    /// 화면에 정보를 띄울 적 — 조준한 적, 없으면 방금 맞힌 적.
    #[must_use]
    pub fn focus(&self) -> Option<&Enemy> {
        if self.place.peaceful {
            return None;
        }
        let p = &self.player;
        self.trace(p.eye(), p.forward(), 150.0, &[])
            .1
            .or_else(|| {
                self.last_hit
                    .filter(|(_, at)| self.time - at < 2.0)
                    .map(|(i, _)| i)
            })
            .and_then(|i| self.enemies.get(i))
            .filter(|e| e.alive())
    }

    /// 싸우는 중인 보스.
    #[must_use]
    pub fn boss(&self) -> Option<&Enemy> {
        self.enemies
            .iter()
            .find(|e| e.boss() && e.alive() && e.alert && e.pos.distance(self.player.pos) < 90.0)
    }

    /// 막 일어난 반응.
    #[must_use]
    pub fn reaction(&self) -> Option<Reaction> {
        self.reacted
            .filter(|(_, at)| self.time - at < REACTION_SHOW)
            .map(|(r, _)| r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::Controls;
    use crate::sim::gear::Gun;
    use crate::spec::{EnemySpec, GameSpec, WeaponSpec};

    const DT: f32 = 1.0 / 60.0;

    /// 앞 10m 에 서 있는 적들과, 속성 하나씩 가진 소총들.
    fn range(elements: &[Element], at: &[[f32; 3]]) -> World {
        let mut spec = GameSpec::starter();
        spec.player.spawn = [0.0, 0.0, 0.0];
        spec.player.yaw_deg = 0.0;
        spec.blocks.truncate(1); // 바닥
        spec.enemies = at
            .iter()
            .map(|p| EnemySpec {
                pos: *p,
                health: 200,
                speed: 0.0,
                damage: 0,
                ..GameSpec::starter().enemies[0].clone()
            })
            .collect();
        let gun = spec.weapons[0].clone();
        spec.weapons = elements
            .iter()
            .map(|e| WeaponSpec {
                element: *e,
                spread_deg: 0.0,
                ..gun.clone()
            })
            .collect();
        World::from_spec(&spec, 1)
    }

    fn shoot(w: &mut World, i: usize, gun: usize, damage: f32) {
        let gun = Gun::new(gun, w.weapons[gun].element, 1, &w.gear[gun]);
        w.strike(i, gun.hit(damage, Vec3::ZERO, false));
    }

    #[test]
    fn pairs_react_in_either_order_and_only_three_exist() {
        let mut found = 0;
        for a in Element::ALL {
            for b in Element::ALL {
                assert_eq!(Reaction::of(a, b), Reaction::of(b, a));
                found += usize::from(a as u8 <= b as u8 && Reaction::of(a, b).is_some());
            }
        }
        assert_eq!(found, 3);
    }

    #[test]
    fn damage_fills_the_gauge_and_fire_burns() {
        let mut w = range(&[Element::Fire], &[[10.0, 0.0, 0.0]]);
        shoot(&mut w, 0, 0, 40.0);
        assert!(!w.enemies[0].afflict.has(Element::Fire));
        let (el, ratio) = w.enemies[0].building().unwrap();
        assert!(el == Element::Fire && (ratio - 40.0 / 60.0).abs() < 0.01);
        shoot(&mut w, 0, 0, 25.0);
        assert!(w.enemies[0].afflict.has(Element::Fire));
        assert!(w.enemies[0].building().is_none());
        let before = w.enemies[0].health;
        for _ in 0..360 {
            w.step(DT, &Controls::default());
        }
        let burnt = before - w.enemies[0].health;
        assert!((36..=40).contains(&burnt), "5초 × 8 ≈ {burnt}");
        assert!(w.enemies[0].afflict.statuses.is_empty(), "꺼진다");
    }

    #[test]
    fn an_idle_gauge_drains() {
        let mut w = range(&[Element::Cold], &[[10.0, 0.0, 0.0]]);
        shoot(&mut w, 0, 0, 50.0);
        for _ in 0..400 {
            w.step(DT, &Controls::default());
        }
        assert!(w.enemies[0].building().is_none());
        assert!(!w.enemies[0].afflict.has(Element::Cold));
    }

    /// 불붙은 적을 물리로 — 둘레까지 터지고, 불은 꺼지고, 연쇄하지 않는다.
    #[test]
    fn physical_detonates_fire_once() {
        let mut w = range(
            &[Element::Fire, Element::Physical],
            &[[10.0, 0.0, 0.0], [10.0, 2.0, 0.0], [10.0, 9.0, 0.0]],
        );
        for i in 0..2 {
            shoot(&mut w, i, 0, 60.0);
            assert!(w.enemies[i].afflict.has(Element::Fire));
        }
        let hp = |w: &World| w.enemies.iter().map(|e| e.health).collect::<Vec<_>>();
        let before = hp(&w);
        shoot(&mut w, 0, 1, 10.0);
        let after = hp(&w);
        assert_eq!(before[0] - after[0], 90, "탄 10 + 폭발 80");
        assert!((45..80).contains(&(before[1] - after[1])), "{after:?}");
        assert_eq!(before[2], after[2], "3m 밖");
        assert!(!w.enemies[0].afflict.has(Element::Fire), "소모");
        assert!(
            w.enemies[1].afflict.has(Element::Fire),
            "반응 피해는 다른 반응을 일으키지 않는다"
        );
        assert_eq!(w.reaction(), Some(Reaction::Explosion));
        shoot(&mut w, 0, 1, 10.0);
        assert_eq!(hp(&w)[0], after[0] - 10, "다시 걸어야 터진다");
    }

    #[test]
    fn emp_strips_shields_and_weakens() {
        let at: Vec<[f32; 3]> = (0..40)
            .map(|i| [10.0 + (i % 8) as f32, (i / 8) as f32 - 2.0, 0.0])
            .collect();
        let mut w = range(&[Element::Shock, Element::Virus], &at);
        w.enemies.iter_mut().for_each(|e| e.shield = 150.0);
        shoot(&mut w, 0, 0, 60.0);
        assert!(w.enemies[0].afflict.has(Element::Shock));
        assert!(w.enemies[0].health == 200, "실드가 먼저 받는다");
        w.enemies[1].organic = true;
        shoot(&mut w, 0, 1, 1.0);
        let near: Vec<&Enemy> = w.enemies.iter().filter(|e| e.shield <= 0.0).collect();
        assert!(near.len() > 10);
        let stunned = near.iter().filter(|e| e.stunned(w.time)).count();
        assert!(stunned > 0 && stunned < near.len(), "일부만 기절 {stunned}");
        assert!(!w.enemies[1].stunned(w.time), "생체류는 기절하지 않는다");
        let before = w.enemies[0].health;
        shoot(&mut w, 0, 1, 40.0);
        assert_eq!(before - w.enemies[0].health, 50, "25% 더");
    }

    #[test]
    fn radiation_is_deadly_to_flesh() {
        let mut w = range(
            &[Element::Shock, Element::Fire],
            &[[10.0, 0.0, 0.0], [30.0, 0.0, 0.0]],
        );
        w.enemies[1].organic = true;
        for i in 0..2 {
            shoot(&mut w, i, 0, 60.0);
            shoot(&mut w, i, 1, 10.0);
        }
        assert_eq!(w.enemies[0].health, 200 - 60 - 10 - 60);
        assert!(!w.enemies[1].alive(), "2.5배");
    }

    #[test]
    fn domino_spreads_the_reaction_once() {
        let at = [[10.0, 0.0, 0.0], [10.0, 4.5, 0.0], [10.0, 9.0, 0.0]];
        for chained in [false, true] {
            let mut w = range(&[Element::Fire, Element::Physical], &at);
            for i in 0..3 {
                shoot(&mut w, i, 0, 60.0);
            }
            if chained {
                w.gear[1].chain = (5.0, 3, 0.5);
            }
            shoot(&mut w, 0, 1, 10.0);
            let want = if chained { 140 - 40 } else { 140 };
            assert_eq!(w.enemies[1].health, want);
            assert_eq!(w.enemies[2].health, 140, "두 다리는 건너지 않는다");
        }
    }

    #[test]
    fn bosses_always_drop_two_good_weapons_and_they_can_be_picked_up() {
        let mut w = range(&[Element::Physical], &[[2.0, 0.0, 0.0]]);
        w.loot = Some(std::sync::Arc::new(crate::loot::tests::table()));
        w.enemies[0].max_health = 1500;
        shoot(&mut w, 0, 0, 5000.0);
        assert_eq!(w.drops.len(), 2);
        assert!(
            w.drops
                .iter()
                .all(|d| d.item.rarity >= crate::spec::Rarity::Rare)
        );
        w.player.pitch = -0.5;
        let i = w.pickup().expect("앞에 있다");
        w.player.yaw = std::f32::consts::PI;
        assert!(w.pickup().is_none(), "등지면 뜨지 않는다");
        let new = w.drops.remove(i).weapon;
        assert_eq!(w.found.len(), 3, "보스는 부품도 준다");
        w.rearm(vec![new.clone()], &[None]);
        assert_eq!(w.weapon(), Some(&new));
        assert_eq!(w.player.ammo[0], new.magazine);
    }

    /// 재기 — 타이탄(1500)을 전부 맞힐 때 걸리는 시간. `cargo test -- --ignored time_to_kill --nocapture`
    #[test]
    #[ignore = "밸런스 재기용"]
    fn time_to_kill_a_titan() {
        for (name, guns) in [
            ("소총만", &[0][..]),
            ("소총 → 산탄총 (폭발)", &[0, 1]),
            ("플라즈마 → 소총 (방사능)", &[4, 0]),
        ] {
            let mut spec = GameSpec::starter();
            spec.player.spawn = [0.0; 3];
            spec.player.yaw_deg = 0.0;
            spec.blocks.truncate(1);
            spec.enemies = vec![EnemySpec {
                pos: [8.0, 0.0, 0.0],
                health: 1500,
                speed: 0.0,
                damage: 0,
                height: 2.86,
                ..spec.enemies[0].clone()
            }];
            let mut w = World::from_spec(&spec, 1);
            let mut reactions = 0;
            let mut last = None;
            while w.enemies[0].alive() && w.time < 60.0 {
                // 걸리면 짝으로 바꾸고, 터지면 돌아온다
                let lit = !w.enemies[0].afflict.statuses.is_empty();
                let at = usize::from(guns.len() > 1 && lit);
                let select = (w.player.weapon != guns[at]).then_some(guns[at]);
                w.step(
                    DT,
                    &Controls {
                        fire: true,
                        select,
                        ..Controls::default()
                    },
                );
                if w.reacted.map(|r| r.1) != last {
                    last = w.reacted.map(|r| r.1);
                    reactions += 1;
                }
            }
            println!("{name}: {:.1}초, 반응 {reactions}번", w.time);
        }
    }

    #[test]
    fn cold_slows_and_a_boss_is_only_slowed() {
        let mut w = range(&[Element::Cold], &[[10.0, 0.0, 0.0]]);
        shoot(&mut w, 0, 0, 60.0);
        assert!((w.enemies[0].pace(w.time, 0.0) - COLD_SPEED).abs() < 1e-6);
        let mut w = range(&[Element::Shock, Element::Virus], &[[10.0, 0.0, 0.0]]);
        w.enemies[0].max_health = 1500;
        w.enemies[0].health = 1500;
        shoot(&mut w, 0, 0, 120.0);
        shoot(&mut w, 0, 1, 1.0);
        assert!(!w.enemies[0].stunned(w.time));
        assert!(w.enemies[0].pace(w.time, 0.0) < 1.0);
    }
}
