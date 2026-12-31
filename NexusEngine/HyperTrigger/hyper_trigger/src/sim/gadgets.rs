//! 도구 연계 — 설치물을 거두고, 잇고, 터뜨리는 특전들. 도구 자체는 `sim/tools.rs`, 설계는 `TRAIT_DESIGN.md` 5장.
//!
//! | 특전 | 자리 |
//! |---|---|
//! | 빠른 조립 | [`World::handy`] — 놓기 · 펼쳐지기 · 거두기의 시간 |
//! | 재활용 | [`World::recall`] · [`World::salvage`] |
//! | 고철 방패 | [`World::scrap_cover`] (받는 피해, `frailty` 가 곱한다) |
//! | 전기 울타리 | [`World::fences`] · [`World::step_fence`] |
//! | 원격 기폭 | [`World::remote_target`] · [`World::remote`] |
//! | 환급 | [`World::coat`] — 명중마다 다른 속성의 덤 |
//! | 꾀주머니 뒤집기 | [`World::turn_out`] |
//! | 치고 빠지기 | [`World::leave_trap`] |
//!
//! 여기의 설치물은 도구로 세운 것뿐이다 — 함선 모듈은 거두거나 터뜨리지 않는다.
//! **울타리와 뒤집기의 피해는 내 처치가 아니다.** 뒤집기가 건 상태는 내가 건 것으로, 울타리가 쌓은 것은 도움으로 친다.

use super::element::{Hit, Reaction, Source, Status};
use super::gear::Pull;
use super::posts::Post;
use super::tools::{Device, Loaded, MOST, TOOLS};
use super::{SoundEvent, World};
use crate::options::Gear;
use crate::spec::Element;
use nexus_core::Vec3;

/// 거둘 수 있는 거리 (m)와 걸리는 시간 (초).
const RECALL_REACH: f32 = 3.0;
const RECALL_TIME: f32 = 0.6;
/// 울타리가 상태를 쌓는 간격 (초)과 줄의 높이 · 굵기 (m).
const FENCE_STEP: f32 = 0.25;
const FENCE_HEIGHT: f32 = 0.5;
const FENCE_WIDTH: f32 = 0.3;
/// 원격 기폭 — 닿는 거리 (m), 조준점에서 벗어나도 되는 각도 (라디안).
const REMOTE_RANGE: f32 = 60.0;
const REMOTE_CONE: f32 = 0.06;

/// 싸우는 동안 변하는 것 — 시각은 월드 시간.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Links {
    fence_at: f32,
    trap_ready: f32,
}

impl World {
    /// 손과 설치물이 일하는 시간 (배) — 「빠른 조립」.
    pub(super) fn handy(&self) -> f32 {
        1.0 - self.perks.quick
    }

    /// 서 있는 설치물의 `posts` 자리.
    fn gadgets(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.posts.len()).filter(|k| !self.posts[*k].broken && self.posts[*k].mine())
    }

    /// 앞에 있는 거둘 수 있는 설치물 — 「재활용」 이 있어야 거둘 까닭이 있다.
    #[must_use]
    pub fn recallable(&self) -> Option<&Post> {
        self.recall_target().map(|k| &self.posts[k])
    }

    fn recall_target(&self) -> Option<usize> {
        if self.perks.recycle <= 0.0 {
            return None;
        }
        let p = &self.player;
        let ahead = p.forward().truncate().normalize_or_zero();
        let far = |k: &usize| self.posts[*k].pos.distance(p.pos);
        self.gadgets()
            .filter(|k| far(k) <= RECALL_REACH)
            .filter(|k| {
                // 밟힌 트랩은 거두지 못한다. 등 뒤의 것도
                let to = (self.posts[*k].pos - p.pos).truncate();
                let idle = self.posts[*k].gadget.is_some_and(|g| g.sprung.is_none());
                idle && (to.length() < 0.6 || to.normalize_or_zero().dot(ahead) > 0.4)
            })
            .min_by(|a, b| far(a).total_cmp(&far(b)))
    }

    /// 앞의 설치물을 거둔다. 거둘 것이 있었으면 `true`.
    pub fn recall(&mut self) -> bool {
        let Some(k) = self.recall_target() else {
            return false;
        };
        if let Some(why) = self.hands_full() {
            self.say(format!("{} — {why}", self.posts[k].name));
            return true;
        }
        self.posts[k].broken = true;
        self.salvage(k);
        self.reach_out("pick_up", RECALL_TIME * self.handy());
        let at = self.posts[k].pos;
        self.sound_at(SoundEvent::Nest("gadget_recall"), at);
        true
    }

    /// `k` 번 설치물에 든 잡동사니의 일부를 돌려받는다 — 거두었거나 적이 부쉈다.
    pub(super) fn salvage(&mut self, k: usize) {
        let paid = self.posts[k].gadget.map_or(0.0, |g| g.paid);
        self.gain_junk(paid * self.perks.recycle);
    }

    /// 「고철 방패」 — 설치물 곁에서 받는 피해 (배).
    pub(super) fn scrap_cover(&self) -> f32 {
        let (cut, radius) = self.perks.scrap_shield;
        let at = self.player.pos;
        let near = cut > 0.0
            && self
                .gadgets()
                .any(|k| self.posts[k].pos.distance(at) <= radius);
        if near { 1.0 - cut } else { 1.0 }
    }

    /// 「전기 울타리」 의 줄들 — 가깝고 사이가 트인 설치물끼리.
    #[must_use]
    pub fn fences(&self) -> Vec<(Vec3, Vec3)> {
        let range = self.perks.fence.0;
        if range <= 0.0 {
            return Vec::new();
        }
        let at: Vec<Vec3> = self
            .gadgets()
            .map(|k| self.posts[k].pos + Vec3::Z * FENCE_HEIGHT)
            .collect();
        let pairs = (0..at.len()).flat_map(|a| (a + 1..at.len()).map(move |b| (a, b)));
        pairs
            .map(|(a, b)| (at[a], at[b]))
            .filter(|(a, b)| a.distance(*b) <= range && self.clear_line(*a, *b))
            .collect()
    }

    /// 울타리의 속성 — 도구에 고른 것, 없으면 전기.
    #[must_use]
    pub fn fence_element(&self) -> Element {
        self.kit.element.unwrap_or(Element::Shock)
    }

    /// 줄에 닿은 적에게 상태를 쌓는다.
    pub(super) fn step_fence(&mut self) {
        let now = self.time;
        if self.perks.fence.0 <= 0.0 || now < self.links.fence_at {
            return;
        }
        self.links.fence_at = now + FENCE_STEP;
        let lines = self.fences();
        if lines.is_empty() {
            return;
        }
        let (element, fill) = (self.fence_element(), self.perks.fence.1);
        for i in 0..self.enemies.len() {
            let e = &self.enemies[i];
            if !e.alive() || e.turned(now) {
                continue;
            }
            let body = e.bounds().grown(FENCE_WIDTH);
            let touched = lines.iter().any(|(a, b)| {
                let len = a.distance(*b);
                let dir = (*b - *a).normalize_or(Vec3::X);
                body.ray(*a, dir).is_some_and(|t| t <= len)
            });
            if touched {
                self.soak_with(i, element, true, |full| full * fill);
            }
        }
    }

    /// 원격으로 터뜨릴 수 있는 트랩들의 자리와, 조준한 것인가.
    #[must_use]
    pub fn remote_marks(&self) -> Vec<(Vec3, bool)> {
        let aimed = self.remote_target();
        self.remotes()
            .map(|k| (self.posts[k].pos + Vec3::Z * 0.2, aimed == Some(k)))
            .collect()
    }

    fn remotes(&self) -> impl Iterator<Item = usize> + '_ {
        self.gadgets().filter(|k| {
            let ready = |g: super::tools::Gadget| {
                g.device.trap() && !(g.device == Device::Field && g.sprung.is_some())
            };
            self.perks.remote
                && self.trap_awake(*k)
                && self.posts[*k].gadget.is_some_and(ready)
                && self.posts[*k].pos.distance(self.player.pos) <= REMOTE_RANGE
        })
    }

    /// 조준한 트랩 — 벽 너머라도 된다.
    fn remote_target(&self) -> Option<usize> {
        let (eye, dir) = (self.player.eye(), self.player.forward());
        let off = |k: &usize| {
            let to = self.posts[*k].pos + Vec3::Z * 0.2 - eye;
            // 가까운 것은 몸집만큼 너그럽게
            let slack = (0.5 / to.length().max(0.5)).atan().max(REMOTE_CONE);
            let angle = to.normalize_or(dir).dot(dir).clamp(-1.0, 1.0).acos();
            (angle <= slack).then_some(angle)
        };
        self.remotes()
            .filter_map(|k| off(&k).map(|a| (k, a)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(k, _)| k)
    }

    /// 「원격 기폭」 — 조준한 트랩을 터뜨린다 (속박은 묶고, 한 번 더 하면 터진다. 역장은 켠다).
    pub(super) fn remote(&mut self) -> bool {
        let Some(k) = self.remote_target() else {
            return false;
        };
        self.gesture("trigger");
        let g = self.posts[k].gadget;
        if g.is_some_and(|g| g.device == Device::Mine || g.sprung.is_some()) {
            self.blow(k);
        } else {
            self.spring(k);
        }
        true
    }

    /// 「환급」 — 잡동사니를 내고 켠다.
    pub(super) fn spend_junk(&mut self, cost: f32) -> Result<(), &'static str> {
        if self.kit.junk < cost {
            return Err("잡동사니가 모자란다");
        }
        self.kit.junk -= cost;
        Ok(())
    }

    /// 보조 탄의 속성 — 도구에 고른 것이 무기와 다르면 그것, 아니면 무기와 짝이 되는 것.
    fn second_element(&self, first: Element) -> Element {
        let pair = || {
            Element::ALL
                .into_iter()
                .find(|b| Reaction::of(first, *b).is_some())
        };
        let picked = self.kit.element.filter(|e| *e != first);
        picked.or_else(pair).unwrap_or(Element::Fire)
    }

    /// 「환급」 이 켜져 있으면 든 무기의 탄에 덧입는 속성.
    #[must_use]
    pub fn coating(&self) -> Option<Element> {
        let w = self.weapon()?;
        (self.boost().second > 0.0).then(|| self.second_element(w.element))
    }

    /// 「환급」 — 든 무기의 탄이 맞을 때마다 다른 속성의 덤이 따라 맞는다. 덤은 옵션을 일으키지 않는다.
    pub(super) fn coat(&mut self, i: usize, gun: &Pull, damage: f32, from: Vec3) {
        let share = self.boost().second;
        if share <= 0.0 || gun.weapon != self.player.weapon {
            return;
        }
        let side = gun.aside(self.second_element(gun.element));
        let hit = Hit {
            damage: damage * share,
            from,
            head: false,
            source: Source::Gun(side),
        };
        self.strike(i, hit);
    }

    /// 「꾀주머니 뒤집기」 — 설치물을 모두 터뜨려 저마다의 속성을 건다.
    pub(super) fn turn_out(&mut self, damage: f32, radius: f32) -> Result<(), &'static str> {
        let all: Vec<usize> = self.gadgets().collect();
        if all.is_empty() {
            return Err("설치물이 없다");
        }
        let life = self.status_life();
        for k in all {
            self.posts[k].broken = true;
            let Some(g) = self.posts[k].gadget else {
                continue;
            };
            let at = self.posts[k].pos + Vec3::Z * 0.4;
            for i in self.near_enemies(at, radius, &[], u32::MAX) {
                let e = &self.enemies[i];
                if e.turned(self.time) || !self.clear_line(at, e.bounds().center()) {
                    continue;
                }
                let mut status = Status::new(g.element, &Gear::default());
                status.left *= life;
                self.enemies[i].afflict.infect(status);
            }
            self.sound_at(SoundEvent::ExplosionHeavy, at);
            self.detonate(at, Vec3::Z, damage, radius, Source::Turret);
        }
        Ok(())
    }

    /// 「치고 빠지기」 — 회피한 자리에 트랩을 남긴다. 놓아 둔 트랩을 밀어내지는 않는다.
    pub(super) fn leave_trap(&mut self) {
        let (wait, cost, damage, radius) = self.perks.hit_run;
        let now = self.time;
        if wait <= 0.0 || now < self.links.trap_ready || self.placed(true).count() >= MOST {
            return;
        }
        // 트랩을 찍었으면 고른 종류로, 아니면 기본 지뢰
        let own = self.kit.slots.iter().find(|l| l.tool.id == "trap").cloned();
        let Some(l) = own.or_else(|| {
            let tool = TOOLS.iter().find(|t| t.id == "trap")?;
            Some(Loaded {
                tool,
                name: String::from("트랩"),
                values: [cost, damage, radius, 0.0],
                mode: 0,
            })
        }) else {
            return;
        };
        let at = self.player.pos;
        let Some(z) = self.ground_below(at + Vec3::Z * 0.1, 3.0) else {
            return;
        };
        if self.spend_junk(l.values[0]).is_ok() {
            self.links.trap_ready = now + wait;
            let device = Device::TRAPS[l.mode.min(Device::TRAPS.len() - 1)];
            self.raise(device, &l, at.with_z(z));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Controls;
    use super::super::firepower::tests::{hit, run, world};
    use super::super::perks::Perks;
    use super::super::tools::tests::arm;
    use super::*;

    /// 표의 특전 `ids` 를 `rank` 단계로 찍은 값.
    fn perks(ids: &[&str], rank: u32) -> Perks {
        let loot = crate::loot::tests::table();
        let mut a = crate::loot::Arsenal::new(&loot);
        for id in ids {
            a.traits.insert((*id).to_owned(), rank);
        }
        let mut p = a.perks(&loot.traits);
        p.junk = (2.0, 40.0);
        p
    }

    fn ready(ids: &[&str], tools: &[(&str, &str)], foes: &[[f32; 3]]) -> World {
        let mut w = world(perks(ids, 1), foes);
        arm(&mut w, tools, None);
        w.set_junk(40);
        wait(&mut w, 0.5);
        w
    }

    fn wait(w: &mut World, seconds: f32) {
        run(w, (seconds * 60.0).round() as u32, Controls::default());
    }

    fn tap(w: &mut World) {
        let c = Controls {
            tool: true,
            ..Controls::default()
        };
        run(w, 3, c);
        run(w, 1, Controls::default());
    }

    fn place(w: &mut World, at: Vec3) {
        w.player.pos = at;
        w.player.prev_pos = at;
        wait(w, 0.5);
        tap(w);
    }

    fn skill(w: &mut World, id: &str) {
        let loot = crate::loot::tests::table();
        let mut a = crate::loot::Arsenal::new(&loot);
        a.traits.insert(id.to_owned(), 1);
        a.actives.push(id.to_owned());
        w.set_skills(a.skills(&loot.traits));
    }

    #[test]
    fn quick_hands_build_and_recall_sooner() {
        let first_hit = |ids: &[&str]| {
            let mut w = ready(ids, &[("mini_turret", "sniper")], &[[15.0, 0.0, 0.0]]);
            tap(&mut w);
            (0..300)
                .find(|_| {
                    run(&mut w, 1, Controls::default());
                    w.enemies[0].health < 400
                })
                .unwrap()
        };
        let (slow, fast) = (first_hit(&[]), first_hit(&["quick_build"]));
        assert!((15..30).contains(&(slow - fast)), "{slow} {fast}");
    }

    #[test]
    fn recycling_pays_back_for_recalled_and_broken_ones_only() {
        let mut w = ready(&[], &[("mini_turret", "minigun")], &[]);
        tap(&mut w);
        assert!(!w.recall(), "특전이 없으면 거두지 않는다");
        let mut w = ready(&["recycling"], &[("mini_turret", "minigun")], &[]);
        tap(&mut w);
        assert_eq!(w.junk(), 30);
        w.player.yaw = std::f32::consts::PI;
        assert!(w.recallable().is_none(), "등 뒤의 것");
        w.player.yaw = 0.0;
        wait(&mut w, 0.6);
        assert!(w.recall());
        assert_eq!(w.junk(), 34);
        assert!(!w.recall(), "한 번만");
        wait(&mut w, 0.7);
        assert!(w.posts.is_empty());
        tap(&mut w);
        assert_eq!(w.junk(), 24);
        w.hurt_post(0, 500.0);
        w.hurt_post(0, 500.0);
        assert_eq!(w.junk(), 28);
        // 시간이 다한 것은 돌려주지 않는다
        wait(&mut w, 0.6);
        tap(&mut w);
        let left = w.junk();
        wait(&mut w, 31.0);
        assert_eq!((w.posts.len(), w.junk()), (0, left));
    }

    #[test]
    fn scrap_covers_only_nearby() {
        let mut w = ready(&["scrap_shield"], &[("trap", "mine")], &[]);
        assert_eq!(w.scrap_cover(), 1.0);
        tap(&mut w);
        w.hurt_player(50, None, Vec3::X);
        assert_eq!(w.player.health, 60);
        w.player.pos.x -= 10.0;
        w.hurt_player(50, None, Vec3::X);
        assert_eq!(w.player.health, 10);
    }

    #[test]
    fn a_fence_soaks_only_those_who_touch_it() {
        let foes = [[1.4, 3.0, 0.0], [6.0, 3.0, 0.0]];
        let mut w = ready(&["electric_fence"], &[("mini_turret", "sprayer")], &foes);
        // 포탑이 쏘지 않게 막 세운 채로 본다
        place(&mut w, Vec3::ZERO);
        assert!(w.fences().is_empty(), "하나로는 잇지 못한다");
        place(&mut w, Vec3::Y * 6.0);
        assert_eq!(w.fences().len(), 1);
        for q in &mut w.posts {
            q.deployed_at = 1e9;
        }
        w.enemies[0].pos.x = w.posts[0].pos.x;
        wait(&mut w, 1.5);
        let shock = |i: usize| w.enemies[i].afflict.has(Element::Shock);
        assert!(shock(0) && !shock(1));
        assert!(w.enemies[0].afflict.statuses[0].helped);
        // 너무 멀면 끊긴다
        w.posts[1].pos.y += 4.0;
        assert!(w.fences().is_empty());
    }

    #[test]
    fn a_trap_goes_off_when_aimed_at() {
        let foe = [[5.0, 0.0, 0.0]];
        let mut w = ready(&["remote_trigger"], &[("trap", "mine")], &foe);
        tap(&mut w);
        w.player.pos.x = -8.0;
        w.player.prev_pos = w.player.pos;
        let look = |w: &mut World| {
            let to = w.posts[0].pos - w.player.eye();
            w.player.pitch = to.z.atan2(to.truncate().length());
        };
        look(&mut w);
        assert!(!w.remote(), "아직 깨어나지 않았다");
        wait(&mut w, 1.2);
        look(&mut w);
        assert!(w.remote_marks()[0].1);
        tap(&mut w);
        assert_eq!(w.junk(), 34, "새로 놓지 않는다");
        wait(&mut w, 0.1);
        assert!(w.posts.is_empty() && w.enemies[0].health < 400);
        // 조준하지 않으면 평소대로 놓는다
        w.player.pitch = 0.0;
        tap(&mut w);
        assert_eq!((w.posts.len(), w.junk()), (1, 28));
    }

    #[test]
    fn a_binding_trap_binds_first_and_blows_on_the_second_press() {
        let foe = [[5.0, 0.0, 0.0]];
        let mut w = ready(&["remote_trigger"], &[("trap", "bind")], &foe);
        tap(&mut w);
        wait(&mut w, 1.2);
        let to = w.posts[0].pos - w.player.eye();
        w.player.pitch = to.z.atan2(to.truncate().length());
        assert!(w.remote());
        assert!(w.enemies[0].bound(w.time) && w.enemies[0].health == 400);
        assert!(w.remote());
        assert!(w.enemies[0].health < 400);
    }

    #[test]
    fn a_coated_gun_reacts_with_itself_until_it_is_swapped() {
        let foe = [[8.0, 0.0, 0.0]];
        let mut w = ready(&[], &[], &foe);
        w.enemies[0].max_health = 4000;
        w.enemies[0].health = 4000;
        skill(&mut w, "refund");
        w.set_junk(5);
        assert!(!w.use_slot(0), "잡동사니가 모자란다");
        w.set_junk(20);
        assert!(w.use_slot(0));
        assert_eq!(w.junk(), 12);
        // 물리 소총에 불이 붙는다
        w.player.weapon = 1;
        let mut reacted = false;
        for _ in 0..60 {
            hit(&mut w, 0, 1, 40.0);
            reacted |= w.reacted.is_some();
        }
        assert!(reacted, "무기 하나로 반응한다");
        assert!(w.boost().second > 0.0);
        assert_eq!(w.coating(), Some(Element::Fire));
        w.stowed(1);
        assert_eq!(w.coating(), None);
        assert_eq!(w.boost().second, 0.0, "무기를 바꾸면 사라진다");
        let before = w.enemies[0].health;
        w.enemies[0].afflict = super::super::element::Afflict::default();
        hit(&mut w, 0, 1, 40.0);
        assert_eq!(before - w.enemies[0].health, 40);
    }

    #[test]
    fn turning_out_the_pouch_blows_everything_with_its_element() {
        let foe = [[4.0, 0.0, 0.0], [18.0, 0.0, 0.0]];
        let mut w = ready(&[], &[("mini_turret", "sniper")], &foe);
        skill(&mut w, "empty_pouch");
        assert!(!w.use_slot(0), "설치물이 없다");
        arm(&mut w, &[("mini_turret", "sniper")], Some(Element::Virus));
        tap(&mut w);
        wait(&mut w, 0.5);
        let left = w.junk();
        w.enemies[1].health = 400;
        assert!(w.use_slot(0));
        assert!(w.enemies[0].health < 400 && w.enemies[1].health == 400);
        let s = w.enemies[0].afflict.statuses[0];
        assert!(s.element == Element::Virus && !s.helped);
        run(&mut w, 1, Controls::default());
        assert!(w.posts.is_empty() && w.junk() == left);
    }

    #[test]
    fn a_dodge_leaves_a_trap_but_never_replaces_one() {
        let mut w = ready(&["hit_and_run"], &[], &[]);
        let dodge = |w: &mut World| {
            w.player.dodge_cooldown = 0.0;
            let c = Controls {
                dodge: true,
                ..Controls::default()
            };
            run(w, 1, c);
            wait(w, 0.6);
        };
        let from = w.player.pos;
        dodge(&mut w);
        assert_eq!((w.posts.len(), w.junk()), (1, 34));
        assert!(w.posts[0].pos.distance(from) < 0.2);
        dodge(&mut w);
        assert_eq!(w.posts.len(), 1, "대기 시간");
        wait(&mut w, 5.0);
        dodge(&mut w);
        wait(&mut w, 5.0);
        dodge(&mut w);
        assert_eq!((w.posts.len(), w.junk()), (2, 28), "셋째는 남기지 않는다");
        // 트랩을 찍었으면 고른 종류로
        let mut w = ready(&["hit_and_run"], &[("trap", "field")], &[]);
        dodge(&mut w);
        assert_eq!(w.posts[0].gadget.unwrap().device, Device::Field);
        // 모자라면 조용히 넘어간다
        let mut w = ready(&["hit_and_run"], &[], &[]);
        w.set_junk(3);
        dodge(&mut w);
        assert_eq!((w.posts.len(), w.junk()), (0, 3));
    }

    /// 울타리와 뒤집기로 쓰러뜨린 것은 내 처치가 아니다.
    #[test]
    fn none_of_it_counts_as_my_kill() {
        let mut w = ready(&[], &[("trap", "mine")], &[[3.0, 0.0, 0.0]]);
        skill(&mut w, "empty_pouch");
        tap(&mut w);
        wait(&mut w, 0.5);
        w.enemies[0].health = 5;
        let left = w.junk();
        assert!(w.use_slot(0));
        assert!(!w.enemies[0].alive());
        assert_eq!(w.junk(), left);
    }
}
