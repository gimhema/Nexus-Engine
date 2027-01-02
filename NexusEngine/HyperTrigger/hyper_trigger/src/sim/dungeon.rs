//! 던전 — 입장 → 진행 → 클리어 → 보상 → 귀환. 내용은 표(`dungeons.rs`)와 맵이 정하고 여기는 차례만 안다.
//!
//! | | |
//! |---|---|
//! | 입장 | 대륙의 입구([`Gate`]) 앞에서 F. 들어갈 때마다 처음부터다 (앱이 저장된 거점 기록을 지운다) |
//! | 진행 | 표에 적은 거점([`Stage`])을 차례로 제압한다. 제압하면 그 단계의 문이 사라진다. 앞 단계를 비워 두고 뒤를 먼저 제압해도 문은 차례대로 열린다 |
//! | 쓰러짐 | 던전의 처음 자리에서 다시. 제압한 단계는 남는다 |
//! | 클리어 | 마지막 단계를 제압하는 순간. 보상이 그 자리에 떨어지고 앱이 기록한다([`World::conquered`]) |
//! | 귀환 | 처음 자리와, 클리어한 뒤에는 마지막 자리에도 나가는 문이 선다. 언제든 나갈 수 있고, 다시 들어오면 처음부터다 |
//!
//! 던전의 거점은 다시 차지 않는다. 보스의 싸움은 `bosses.rs` 가 맡는다.
//! 단계의 새 조건(장치 켜기, 버티기 같은 것)은 [`Stage`] 에 더하고 [`World::stage_done`] 에서 살핀다.

use nexus_core::{Vec2, Vec3};

use super::place::Interact;
use super::{Aabb, SoundEvent, World, next_f32};
use crate::spec::Rarity;

/// 상호작용의 이름 — 들어가기는 뒤에 던전 id 가 붙는다.
pub const ENTER: &str = "dungeon:enter:";
pub const LEAVE: &str = "dungeon:leave";
/// 누를 수 있는 거리 (m).
const REACH: f32 = 2.2;
/// 나가는 문이 서는 거리 — 처음 자리에서, 보상에서 (m). 보상을 줍는 키와 겹치지 않게 떨어뜨린다.
const START_OFF: f32 = 3.0;
const REWARD_OFF: f32 = 6.5;

/// 대륙에 선 던전 입구.
#[derive(Clone, Debug, PartialEq)]
pub struct Gate {
    pub id: String,
    pub name: String,
    pub at: Vec2,
    /// 잠겨 있는 까닭.
    pub shut: Option<String>,
    /// 한 번이라도 클리어했다.
    pub beaten: bool,
}

/// 진행의 한 단계.
#[derive(Clone, Debug, PartialEq)]
pub struct Stage {
    /// 제압할 거점 — `Place::camps` 의 번호.
    pub camp: usize,
    /// 제압하면 사라지는 벽.
    pub door: Option<Aabb>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reward {
    pub weapons: u32,
    pub floor: Rarity,
    pub resources: Vec<(String, u32)>,
}

/// 던전 하나의 내용.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub id: String,
    pub name: String,
    pub stages: Vec<Stage>,
    pub reward: Reward,
}

/// 들어와 있는 던전.
#[derive(Clone, Debug)]
pub struct Run {
    pub plan: Plan,
    /// 끝낸 단계 수.
    pub done: usize,
    /// 나가는 문들.
    pub exits: Vec<Vec3>,
}

impl Run {
    /// 아직 닫혀 있는 문.
    pub fn doors(&self) -> impl Iterator<Item = Aabb> + '_ {
        self.plan.stages[self.done..].iter().filter_map(|s| s.door)
    }

    #[must_use]
    pub fn cleared(&self) -> bool {
        self.done >= self.plan.stages.len()
    }
}

impl World {
    /// 대륙의 입구를 세운다 — 진행이 바뀔 때마다 통째로.
    pub fn set_gates(&mut self, gates: Vec<Gate>) {
        let (place, mut interacts) = (&mut self.place, Vec::new());
        place.interacts.retain(|i| !i.event.starts_with(ENTER));
        for g in &gates {
            interacts.push(Interact {
                pos: g.at.extend(0.0),
                radius: REACH,
                label: match &g.shut {
                    Some(_) => format!("{} — 잠겨 있다", g.name),
                    None => format!("{} 들어가기", g.name),
                },
                event: format!("{ENTER}{}", g.id),
            });
        }
        for i in &mut interacts {
            i.pos = self.door_floor(i.pos.truncate());
        }
        self.place.interacts.extend(interacts);
        self.gates = gates;
    }

    /// 입구가 선 바닥.
    #[must_use]
    pub fn door_floor(&self, at: Vec2) -> Vec3 {
        let ground = self.place.floor(at.x, at.y);
        let from = ground.unwrap_or(self.player.pos.z) + 1.5;
        let top = self.ground_below(at.extend(from), 6.0);
        at.extend(top.or(ground).unwrap_or(self.player.pos.z))
    }

    /// 던전에 들어섰다. 이미 제압한 거점(쓰러진 뒤)은 지나간 단계로 친다.
    pub fn set_dungeon(&mut self, plan: Plan) {
        for c in &mut self.place.camps {
            c.respawn = 0.0;
        }
        let mut run = Run {
            plan,
            done: 0,
            exits: Vec::new(),
        };
        while !run.cleared() && self.stage_done(&run.plan.stages[run.done]) {
            run.done += 1;
        }
        let back = Vec2::from_angle(self.player.yaw + std::f32::consts::PI);
        let start = self.player.pos;
        let mut from = vec![self.clear_spot(start, back, START_OFF)];
        if run.cleared() {
            from.extend(
                self.last_stage(&run)
                    .map(|at| self.clear_spot(at, back, REWARD_OFF)),
            );
        }
        self.dungeon = Some(run);
        for at in from {
            self.add_way_out(at);
        }
        self.rebuild_props();
        self.tell_goal();
    }

    fn stage_done(&self, s: &Stage) -> bool {
        (self.place.camps.get(s.camp)).is_some_and(|c| c.cleared_at.is_some())
    }

    fn last_stage(&self, run: &Run) -> Option<Vec3> {
        let s = run.plan.stages.last()?;
        self.place.camps.get(s.camp).map(|c| c.pos)
    }

    /// `at` 에서 `off` 떨어진, 막히지 않은 바닥 — `toward` 쪽부터 돌아가며 찾는다. 없으면 그 자리.
    fn clear_spot(&self, at: Vec3, toward: Vec2, off: f32) -> Vec3 {
        let turn = toward.to_angle();
        for n in 0..16 {
            // 오른쪽 · 왼쪽으로 번갈아 벌어진다
            let side = (n as f32 / 2.0).ceil() * if n % 2 == 0 { 0.4 } else { -0.4 };
            let p = at + (Vec2::from_angle(turn + side) * off).extend(0.0);
            let Some(z) = self.ground_below(p + Vec3::Z * 1.5, 4.0) else {
                continue;
            };
            let body = Aabb::body(p.with_z(z + 0.05), 0.8, 2.2);
            let free = !self.blocks.iter().any(|b| b.overlaps(&body));
            if free && self.clear_line(at + Vec3::Z, p.with_z(z + 1.0)) {
                return p.with_z(z);
            }
        }
        at
    }

    fn add_way_out(&mut self, at: Vec3) {
        let Some(run) = self.dungeon.as_mut() else {
            return;
        };
        run.exits.push(at);
        self.place.interacts.push(Interact {
            pos: at,
            radius: REACH,
            label: String::from("던전에서 나가기"),
            event: LEAVE.to_owned(),
        });
    }

    /// 한 tick — 끝난 단계를 넘긴다.
    pub(super) fn step_dungeon(&mut self) {
        let Some(run) = &self.dungeon else { return };
        let before = run.done;
        let mut done = before;
        while (run.plan.stages.get(done)).is_some_and(|s| self.stage_done(s)) {
            done += 1;
        }
        if done == before {
            return;
        }
        let opened = run.plan.stages[before..done]
            .iter()
            .any(|s| s.door.is_some());
        if let Some(run) = self.dungeon.as_mut() {
            run.done = done;
        }
        if opened {
            self.rebuild_props();
            self.say(String::from("길이 열렸다"));
            self.sound(SoundEvent::Nest("dungeon_door"));
        }
        if self.dungeon.as_ref().is_some_and(Run::cleared) {
            self.conquer();
        }
        self.tell_goal();
    }

    /// 클리어 — 보상이 떨어지고 나가는 문이 선다.
    fn conquer(&mut self) {
        let Some(run) = &self.dungeon else { return };
        let (plan, at) = (run.plan.clone(), self.last_stage(run));
        let at = at.unwrap_or(self.player.pos);
        self.say(format!("{} 클리어", plan.name));
        self.sound(SoundEvent::Nest("dungeon_clear"));
        if let Some(table) = self.loot.clone() {
            for n in 0..plan.reward.weapons {
                let rng = &mut self.rng;
                let item = table.roll(plan.reward.floor, &mut || next_f32(rng));
                let rarity = item.rarity;
                let to = self.clear_spot(at, Vec2::from_angle(n as f32 * 2.4), 1.6);
                self.add_drop(item, to);
                self.sound_at(SoundEvent::LootDrop(rarity), to);
            }
        }
        self.spoils.extend(plan.reward.resources);
        self.conquered = Some(plan.id);
        let way = self.clear_spot(at, Vec2::X, REWARD_OFF);
        self.add_way_out(way);
    }

    /// 목표 문구.
    pub(super) fn tell_goal(&mut self) {
        let Some(run) = &self.dungeon else { return };
        let (name, all) = (&run.plan.name, run.plan.stages.len());
        let next = run.plan.stages.get(run.done);
        let camp = next.and_then(|s| self.place.camps.get(s.camp));
        self.goal.text = match camp {
            Some(c) => format!("{name} — {} 제압 {}/{all}", c.name, run.done),
            None => format!("{name} — 클리어. 나가는 문으로 돌아간다"),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::place::{Camp, Place};
    use crate::sim::{Controls, State};
    use crate::spec::{EnemySpec, GameSpec};

    fn world() -> World {
        let mut spec = GameSpec::starter();
        spec.blocks.truncate(1);
        let foe = spec.enemies[0].clone();
        let at = |x: f32, y: f32| EnemySpec {
            pos: [x, y, 0.0],
            ..foe.clone()
        };
        spec.enemies = vec![at(10.0, 0.0), at(-10.0, 12.0)];
        spec.player.spawn = [0.0, 0.0, 0.0];
        let camp = |name: &str, x: f32, y: f32, i: usize| Camp {
            name: name.to_owned(),
            pos: Vec3::new(x, y, 0.0),
            respawn: 5.0,
            members: i..i + 1,
            level: 1,
            cleared_at: None,
        };
        World::from_spec(&spec, 1).with_place(Place {
            open: true,
            camps: vec![camp("앞", 10.0, 0.0, 0), camp("뒤", -10.0, 12.0, 1)],
            ..Place::default()
        })
    }

    fn plan() -> Plan {
        Plan {
            id: String::from("d"),
            name: String::from("시험"),
            stages: vec![
                Stage {
                    camp: 0,
                    door: Some(Aabb::from_center(
                        Vec3::new(0.0, 6.0, 2.0),
                        Vec3::new(30.0, 0.5, 4.0),
                    )),
                },
                Stage {
                    camp: 1,
                    door: None,
                },
            ],
            reward: Reward {
                resources: vec![(String::from("core"), 3)],
                ..Reward::default()
            },
        }
    }

    fn step(w: &mut World) {
        w.player.health = w.player.max_health;
        w.step(1.0 / 60.0, &Controls::default());
    }

    fn kill(w: &mut World, i: usize) {
        w.hurt_enemy(i, 1_000_000, Vec3::ZERO);
        step(w);
    }

    #[test]
    fn stages_open_doors_in_order_and_the_last_one_pays_once() {
        let mut w = world();
        w.set_dungeon(plan());
        let (this, that) = (Vec3::new(0.0, 4.0, 1.0), Vec3::new(0.0, 8.0, 1.0));
        assert!(!w.clear_line(this, that), "문이 막는다");
        assert!(w.goal.text.contains("앞") && w.goal.text.contains("0/2"));
        kill(&mut w, 0);
        assert!(w.clear_line(this, that), "문이 사라진다");
        assert!(w.goal.text.contains("뒤") && w.conquered.is_none());
        assert_eq!(w.dungeon.as_ref().unwrap().exits.len(), 1);
        kill(&mut w, 1);
        assert_eq!(w.conquered.take().as_deref(), Some("d"));
        assert_eq!(w.spoils.len(), 1);
        let exits = w.dungeon.as_ref().unwrap().exits.clone();
        assert_eq!(exits.len(), 2);
        assert!(exits[1].distance(Vec3::new(-10.0, 12.0, 0.0)) > 4.0);
        for _ in 0..600 {
            step(&mut w);
        }
        assert!(w.conquered.is_none() && w.spoils.len() == 1, "한 번만");
        assert!(w.enemies.iter().all(|e| !e.alive()), "다시 차지 않는다");
        assert_eq!(w.state, State::Playing);
    }

    #[test]
    fn the_door_waits_for_its_own_stage() {
        let mut w = world();
        w.set_dungeon(plan());
        kill(&mut w, 1);
        assert_eq!(w.dungeon.as_ref().unwrap().doors().count(), 1);
        assert!(w.conquered.is_none());
        kill(&mut w, 0);
        assert!(w.conquered.is_some());
    }

    /// 쓰러진 뒤 다시 세우면 제압한 단계는 지나 있고, 다 끝낸 던전이 또 주지 않는다.
    #[test]
    fn finished_stages_are_skipped_when_the_world_is_built_again() {
        let mut w = world();
        w.clear_camp(0, 0.0);
        w.set_dungeon(plan());
        assert_eq!(w.dungeon.as_ref().unwrap().done, 1);
        let mut w = world();
        w.clear_camp(0, 0.0);
        w.clear_camp(1, 0.0);
        w.set_dungeon(plan());
        step(&mut w);
        assert!(w.conquered.is_none() && w.spoils.is_empty());
        assert_eq!(w.dungeon.as_ref().unwrap().exits.len(), 2);
    }
}
