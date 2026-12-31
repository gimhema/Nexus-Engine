//! 지역 이벤트 — 열린 땅을 돌아다니는 동안 거점 밖에서 일어나는 일. 표는 `tables/events.json`(`progress.rs` 가 읽는다).
//!
//! | | |
//! |---|---|
//! | 때 | 습격도 다른 이벤트도 없을 때. 끝나면 한동안 쉰다 |
//! | 자리 | 플레이어에게서 75~140m, 거점과 모듈에서 떨어진 트인 땅 |
//! | 끝내기 | 지키는 적을 모두 쓰러뜨린다. 상자가 있는 이벤트는 그 뒤에 열어야 보상이 나온다 |
//! | 놓치기 | `seconds` 안에 가지 않으면 사라진다. 가까이 있는 동안은 시간이 멈춘다 |

use nexus_core::{Vec2, Vec3};

use super::place::Interact;
use super::{Enemy, SoundEvent, State, World, next_f32};
use crate::spec::{EnemySpec, Rarity};

/// 나타나는 거리 (m, 플레이어에게서).
const NEAR: f32 = 75.0;
const FAR: f32 = 140.0;
/// 거점·모듈에서 떨어지는 거리 (m).
const CAMP_CLEAR: f32 = 36.0;
const POST_CLEAR: f32 = 30.0;
/// 이 안에 있으면 시간이 멈춘다 (m).
const STAY: f32 = 60.0;
/// 지키는 적을 쓰러뜨린 뒤 상자를 열 때까지 (초).
const OPEN_TIME: f32 = 240.0;
/// 상자를 여는 상호작용.
pub const OPEN_EVENT: &str = "incident:open";

/// 이벤트 하나의 내용.
#[derive(Clone, Debug)]
pub struct Incident {
    pub name: String,
    pub text: String,
    pub squad: Vec<EnemySpec>,
    /// 첫째 적의 이름과, 가까운 거점보다 높은 레벨.
    pub leader: Option<String>,
    pub raise: u32,
    pub chest: bool,
    /// 자리를 알리는 모델 — 상자 뒤에 선다. 파일이 없으면 그리지 않는다.
    pub landmark: Option<String>,
    pub seconds: f32,
    /// 보상 — 무기 수와 가장 낮은 등급, 자원.
    pub weapons: u32,
    pub floor: Rarity,
    pub resources: Vec<(String, u32)>,
}

/// 이 맵에서 일어날 수 있는 것.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub first: f32,
    pub every: (f32, f32),
    pub events: Vec<Incident>,
}

/// 일어나고 있는 이벤트.
#[derive(Clone, Debug)]
pub struct Live {
    pub what: Incident,
    pub at: Vec3,
    pub yaw: f32,
    pub left: f32,
    members: Vec<usize>,
    /// 지키는 적이 없다.
    pub open: bool,
}

/// 막 열린 상자 — 잠깐 남아 뚜껑이 열리는 것을 보인다.
#[derive(Clone, Copy, Debug)]
pub struct Emptied {
    pub at: Vec3,
    pub yaw: f32,
    pub since: f32,
}

/// 진행.
#[derive(Debug, Default)]
pub(super) struct Calendar {
    wait: Option<f32>,
}

impl World {
    /// 맵에 없던 적(습격대·이벤트)이 쓸 자리 — 쓰러진 지 오래된 자리는 다시 쓴다.
    pub(super) fn guest_slot(&mut self, guest: Enemy) -> usize {
        let now = self.time;
        let gone = |e: &Enemy| !e.alive() && e.died_at.is_some_and(|t| now - t > 12.0);
        let from = self.fresh.len().min(self.enemies.len());
        match self.enemies[from..].iter().position(gone) {
            Some(k) => {
                self.enemies[from + k] = guest;
                from + k
            }
            None => {
                self.enemies.push(guest);
                self.enemies.len() - 1
            }
        }
    }

    /// 지키는 적이 몇 남았나.
    #[must_use]
    pub fn incident_guards(&self) -> usize {
        self.incident.as_ref().map_or(0, |l| {
            let alive = |i: &&usize| self.enemies.get(**i).is_some_and(Enemy::alive);
            l.members.iter().filter(alive).count()
        })
    }

    pub(super) fn step_incidents(&mut self, dt: f32) {
        if self.incident.is_some() {
            self.follow_incident(dt);
            return;
        }
        let Some(plan) = self
            .place
            .incidents
            .as_ref()
            .filter(|p| !p.events.is_empty())
        else {
            return;
        };
        if self.raid.on || self.state != State::Playing {
            return;
        }
        let first = plan.first;
        let n = plan.events.len();
        let wait = self.calendar.wait.get_or_insert(first);
        *wait -= dt;
        if *wait > 0.0 {
            return;
        }
        let k = (next_f32(&mut self.rng) * n as f32) as usize % n;
        if !self.start_incident(k) {
            self.calendar.wait = Some(10.0);
        }
    }

    fn follow_incident(&mut self, dt: f32) {
        let guards = self.incident_guards();
        let me = self.player.pos;
        let Some(l) = &mut self.incident else { return };
        if me.distance(l.at) > STAY {
            l.left -= dt;
        }
        let (name, at) = (l.what.name.clone(), l.at);
        if l.left <= 0.0 {
            let members = std::mem::take(&mut l.members);
            for i in members {
                let e = &mut self.enemies[i];
                if e.alive() {
                    e.health = 0;
                    e.died_at = Some(f32::NEG_INFINITY);
                }
            }
            self.say(format!("{name} — 놓쳤다"));
            self.end_incident();
            return;
        }
        if l.open || guards > 0 {
            return;
        }
        l.open = true;
        if l.what.chest {
            l.left = OPEN_TIME;
            self.place.interacts.push(Interact {
                pos: at,
                radius: 3.0,
                label: format!("{name} 열기"),
                event: OPEN_EVENT.to_owned(),
            });
            self.say(format!("{name} — 이제 열 수 있다"));
            self.sound(SoundEvent::Nest("node_found"));
        } else {
            let last = l.members.last().and_then(|i| self.enemies.get(*i));
            let at = last.map_or(at, |e| e.pos);
            self.reward_incident(at);
        }
    }

    /// 상자를 연다.
    pub fn open_incident(&mut self) {
        if let Some(at) = self.incident.as_ref().filter(|l| l.open).map(|l| l.at) {
            self.reward_incident(at);
        }
    }

    fn reward_incident(&mut self, at: Vec3) {
        let Some(l) = &self.incident else { return };
        let what = l.what.clone();
        if what.chest {
            self.emptied = Some(Emptied {
                at: l.at,
                yaw: l.yaw,
                since: self.time,
            });
        }
        if let Some(table) = self.loot.clone() {
            for n in 0..what.weapons {
                let rng = &mut self.rng;
                let item = table.roll(what.floor, &mut || next_f32(rng));
                let rarity = item.rarity;
                let side = Vec2::from_angle(l_turn(n)) * 1.6;
                self.add_drop(item, at + side.extend(0.0));
                self.sound_at(SoundEvent::LootDrop(rarity), at);
            }
        }
        self.spoils.extend(what.resources);
        self.say(format!("{} 완료", what.name));
        self.sound(SoundEvent::CampClear);
        self.end_incident();
    }

    fn end_incident(&mut self) {
        self.incident = None;
        self.place.interacts.retain(|i| i.event != OPEN_EVENT);
        let (lo, hi) = self
            .place
            .incidents
            .as_ref()
            .map_or((60.0, 60.0), |p| p.every);
        self.calendar.wait = Some(lo + (hi - lo) * next_f32(&mut self.rng));
    }

    /// 표의 `k` 번 이벤트를 일으킨다. 자리를 못 찾으면 `false`.
    pub fn start_incident(&mut self, k: usize) -> bool {
        let what = (self.place.incidents.as_ref())
            .and_then(|p| p.events.get(k))
            .cloned();
        let (Some(what), Some(at)) = (what, self.incident_spot()) else {
            return false;
        };
        let near = |c: &&super::place::Camp| c.pos.distance(at);
        let camps = self.place.camps.iter();
        let level = camps
            .min_by(|a, b| near(a).total_cmp(&near(b)))
            .map_or(1, |c| c.level);
        let mut members = Vec::new();
        for (n, spec) in what.squad.iter().enumerate() {
            let ring = Vec2::from_angle(l_turn(n as u32)) * (2.6 + 0.7 * n as f32);
            let pos = self.open_floor(at.truncate() + ring).unwrap_or(at);
            let mut e = Enemy::new(spec, self.fresh.len() + n);
            let lead = n == 0 && what.leader.is_some();
            e.set_level(level + if lead { what.raise } else { 0 });
            e.harden(self.challenge.health, self.challenge.damage);
            if let Some(name) = what.leader.as_ref().filter(|_| lead) {
                e.name.clone_from(name);
            }
            e.pos = pos;
            e.prev_pos = pos;
            members.push(self.guest_slot(e));
        }
        let away = (at - self.player.pos).truncate();
        self.say(format!(
            "{} · {} {:.0}m",
            what.name,
            compass(away),
            away.length()
        ));
        self.sound(SoundEvent::Nest("module_alarm"));
        self.incident = Some(Live {
            left: what.seconds,
            what,
            at,
            yaw: next_f32(&mut self.rng) * std::f32::consts::TAU,
            members,
            open: false,
        });
        true
    }

    fn incident_spot(&mut self) -> Option<Vec3> {
        let me = self.player.pos.truncate();
        let turn = next_f32(&mut self.rng) * std::f32::consts::TAU;
        for n in 0..60 {
            let far = NEAR + (FAR - NEAR) * next_f32(&mut self.rng);
            let Some(p) = self.open_floor(me + Vec2::from_angle(turn + n as f32 * 2.4) * far)
            else {
                continue;
            };
            let from = |q: Vec3| (q - p).truncate().length();
            let camp = self.place.camps.iter().any(|c| from(c.pos) < CAMP_CLEAR);
            let post = self.place.pads.iter().any(|q| from(q.pos) < POST_CLEAR);
            let exit = self
                .place
                .exits
                .iter()
                .any(|e| from(e.bounds.center()) < CAMP_CLEAR);
            // 둘레까지 평평해야 무리가 선다
            let round = (0..6).all(|k| {
                let at = p.truncate() + Vec2::from_angle(k as f32 * 1.05) * 4.0;
                self.open_floor(at).is_some_and(|q| (q.z - p.z).abs() < 1.6)
            });
            if !camp && !post && !exit && round {
                return Some(p);
            }
        }
        None
    }
}

/// 둘레에 고르게 세우는 각.
fn l_turn(n: u32) -> f32 {
    n as f32 * 2.4
}

/// 여덟 방위 — +X 가 동쪽.
fn compass(d: Vec2) -> &'static str {
    let k = (d.y.atan2(d.x) / std::f32::consts::FRAC_PI_4).round() as i32;
    [
        "동쪽",
        "북동쪽",
        "북쪽",
        "북서쪽",
        "서쪽",
        "남서쪽",
        "남쪽",
        "남동쪽",
    ][k.rem_euclid(8) as usize]
}

#[cfg(test)]
mod tests {
    use super::super::{Controls, place};
    use super::*;
    use crate::spec::GameSpec;
    use std::sync::Arc;

    const DT: f32 = 1.0 / 60.0;

    fn field(chest: bool) -> World {
        let mut spec = GameSpec::starter();
        let guard = EnemySpec {
            damage: 0,
            ..spec.enemies[0].clone()
        };
        spec.blocks.clear();
        spec.props.clear();
        spec.enemies.clear();
        spec.player.spawn = [0.0; 3];
        let t = nexus_world::TerrainSpec {
            cell: 2.0,
            min_height: -20.0,
            max_height: 60.0,
            ..nexus_world::TerrainSpec::default()
        };
        let flat = nexus_world::TerrainData::flat([400.0, 400.0], &t, 0.0);
        let event = Incident {
            name: String::from("보급 캡슐"),
            text: String::new(),
            squad: vec![guard.clone(), guard],
            leader: Some(String::from("대장")),
            raise: 2,
            chest,
            landmark: None,
            seconds: 20.0,
            weapons: 2,
            floor: Rarity::Rare,
            resources: vec![(String::from("iron"), 7)],
        };
        let place = place::Place {
            terrain: Some(Arc::new(flat)),
            half: Some(Vec2::splat(200.0)),
            open: true,
            incidents: Some(Plan {
                first: 2.0,
                every: (5.0, 5.0),
                events: vec![event],
            }),
            ..place::Place::default()
        };
        let mut w = World::from_spec(&spec, 3).with_place(place);
        w.loot = Some(Arc::new(crate::loot::tests::table()));
        run(&mut w, 2.2);
        w
    }

    fn run(w: &mut World, seconds: f32) {
        for _ in 0..(seconds * 60.0) as usize {
            w.step(DT, &Controls::default());
        }
    }

    #[test]
    fn guards_fall_then_the_chest_opens_once_with_its_reward() {
        let mut w = field(true);
        let at = w.incident.as_ref().expect("일어났다").at;
        assert!((NEAR..=FAR).contains(&at.distance(w.player.pos)));
        assert_eq!(
            (w.incident_guards(), w.enemies[0].name.as_str()),
            (2, "대장")
        );
        assert_eq!((w.enemies[0].level, w.enemies[1].level), (3, 1));
        w.open_incident();
        assert!(
            w.incident.is_some() && w.drops.is_empty(),
            "지키는 적이 있다"
        );
        for i in 0..2 {
            w.hurt_enemy(i, 100_000, Vec3::ZERO);
        }
        run(&mut w, 0.1);
        w.drops.clear();
        w.stand_at(at.truncate() + Vec2::X * 2.0, at.truncate());
        assert_eq!(w.nearby().unwrap().event, OPEN_EVENT);
        w.open_incident();
        assert_eq!(w.drops.len(), 2);
        assert!(w.drops.iter().all(|d| d.item.rarity >= Rarity::Rare));
        assert_eq!(w.spoils, [(String::from("iron"), 7)]);
        assert!(w.incident.is_none() && w.nearby().is_none());
        // 다음 것은 쉬었다가 — 쓰러진 자리를 다시 쓴다
        run(&mut w, 4.0);
        assert!(w.incident.is_none());
        run(&mut w, 20.0);
        assert!(w.enemies.len() <= 4);
    }

    #[test]
    fn it_is_missed_when_ignored_but_waits_while_the_player_is_there() {
        let mut w = field(false);
        run(&mut w, 21.0);
        assert!(w.incident.is_none() && w.enemies_left() == 0);
        assert!(w.log.iter().any(|l| l.text.contains("놓쳤다")));
        let mut w = field(false);
        let at = w.incident.as_ref().unwrap().at.truncate();
        w.player.health = 1_000_000;
        w.stand_at(at + Vec2::X * 40.0, at);
        run(&mut w, 25.0);
        assert!(w.incident.is_some());
        for i in 0..2 {
            w.hurt_enemy(i, 100_000, Vec3::ZERO);
        }
        run(&mut w, 0.1);
        assert!(
            w.incident.is_none() && w.spoils.len() == 1,
            "상자가 없으면 바로"
        );
    }
}
