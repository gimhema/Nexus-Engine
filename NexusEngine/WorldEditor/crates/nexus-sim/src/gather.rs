//! 채집 — 나무·덤불·바위 같은 칸에서 재료를 캐고, 다 캔 칸은 시간이 지나면 다시 자란다.
//!
//! # 블록의 한 종류다
//!
//! 채집물은 블록 표([`BlockDef`](crate::BlockDef))에 `gather` 가 붙은 블록이다. 칸 번호([`Tile::block`])가
//! 그 블록이면 채집물이고, 칸 자체(걸을 수 있나·그림)는 **바뀌지 않는다** — 부수기([`Intent::Dig`])와 다른 점.
//! 캐면 그 블록의 드롭 표(`loot`)를 굴려 **가방에** 넣고(가득 차면 발밑에), `uses` 번 캐면 그 칸은
//! `regrow_ms` 동안 비어 있다(시든 상태). 다시 자라면 처음처럼 캘 수 있다.
//!
//! # 판정 (권한자 안에서)
//!
//! [`Intent::Gather`] — 살아 있음·기절 아님 → 손 닿는 거리(부수기와 같은 `reach`) → 채집 블록 →
//! 시들지 않음 → 이미 캐는 중이 아님. 통과하면 **캐기 시작**한다(`Event::GatherStarted`).
//! `time_ms` 동안 제자리에 있어야 한다 — 움직이거나(0.1m 넘게) 쓰러지거나 기절하면 그만둔다
//! (`Event::GatherInterrupted`). 다 채우면 `Event::Gathered` 와 얻은 것마다 `Event::GatherGot`.
//!
//! 특성은 [`Track::Gather`](crate::Track::Gather) 로 센다. 시든 칸은 저장하지 않는다 — 레벨을 다시 열면 다 자라 있다.
//!
//! [`Tile::block`]: crate::Tile::block
//! [`Intent::Dig`]: crate::Intent::Dig
//! [`Intent::Gather`]: crate::Intent::Gather

use std::collections::BTreeMap;
use std::time::Duration;

use nexus_core::{Entity, Vec2};

use crate::authority::{Event, Rejection};
use crate::block::BlockId;
use crate::item::ItemStack;
use crate::loot;
use crate::tilemap::TileCoord;
use crate::world::SimWorld;

/// 캐는 동안 이만큼(m) 넘게 움직이면 그만둔다.
const GATHER_STILL: f32 = 0.1;

/// 채집물의 성질 — 블록 표 항목의 `gather`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GatherDef {
    /// 한 번 캐는 데 걸리는 시간 (ms).
    pub time_ms: u32,
    /// 시든 뒤 다시 자라기까지 (ms).
    pub regrow_ms: u32,
    /// 시들기 전에 캘 수 있는 횟수 (1 이상).
    pub uses: u32,
    /// 캐려면 지녀야 하는 도구 — 가방(소모품·장비)에 있거나 입고 있으면 된다. `None` 이면 맨손.
    pub tool: Option<crate::item::ItemId>,
}

impl Default for GatherDef {
    fn default() -> Self {
        Self {
            time_ms: 1500,
            regrow_ms: 60_000,
            uses: 1,
            tool: None,
        }
    }
}

/// 캐는 중인 일 하나.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Gathering {
    pub(crate) at: TileCoord,
    pub(crate) block: BlockId,
    pub(crate) from: Vec2,
    pub(crate) started: Duration,
    pub(crate) done: Duration,
}

/// 칸마다 남은 횟수와 시든 상태.
#[derive(Clone, Debug, Default)]
pub(crate) struct Harvests {
    /// 캐는 중 — 유닛마다 하나, 시작한 순서 (결정적).
    pub(crate) active: Vec<(Entity, Gathering)>,
    /// 캔 칸 — (남은 횟수, 다 자라는 시각). 남은 횟수가 0 이면 시든 칸.
    pub(crate) nodes: BTreeMap<TileCoord, (u32, Duration)>,
}

impl SimWorld {
    /// 그 칸의 채집물 — 채집 블록이 아니면 `None`.
    #[must_use]
    pub fn gather_node(&self, at: TileCoord) -> Option<(BlockId, GatherDef)> {
        let block = self.tiles().get(at).map(|t| t.block)?;
        let gather = self.block(block)?.gather?;
        Some((block, gather))
    }

    /// 그 칸이 시들어 있나 — 다시 자라는 시각까지.
    #[must_use]
    pub fn is_depleted(&self, at: TileCoord) -> bool {
        self.harvests
            .nodes
            .get(&at)
            .is_some_and(|&(left, until)| left == 0 && self.now() < until)
    }

    /// 시든 칸이 하나라도 있나 — 화면이 그림을 나눌지 고를 때.
    #[must_use]
    pub fn any_depleted(&self) -> bool {
        let now = self.now();
        self.harvests
            .nodes
            .values()
            .any(|&(left, until)| left == 0 && now < until)
    }

    /// 지금 캘 수 있는 채집 칸 — 화면이 표시를 붙일 때 쓴다 (`lo..=hi` 범위만 훑는다).
    pub fn gather_nodes_in(
        &self,
        lo: TileCoord,
        hi: TileCoord,
    ) -> impl Iterator<Item = (TileCoord, bool)> + '_ {
        (lo.y..=hi.y)
            .flat_map(move |y| (lo.x..=hi.x).map(move |x| TileCoord { x, y }))
            .filter(|c| self.gather_node(*c).is_some())
            .map(|c| (c, self.is_depleted(c)))
    }

    /// 이 유닛이 캐는 중이면 그 칸과 진행 정도(0~1).
    #[must_use]
    pub fn gathering_of(&self, unit: Entity) -> Option<(TileCoord, f32)> {
        let (_, g) = self.harvests.active.iter().find(|(e, _)| *e == unit)?;
        let total = (g.done - g.started).as_secs_f32().max(1e-3);
        let spent = self.now().saturating_sub(g.started).as_secs_f32();
        Some((g.at, (spent / total).clamp(0.0, 1.0)))
    }

    /// `Intent::Gather` — 캐기 시작한다. 결과는 다 캔 tick 에 온다.
    pub(crate) fn gather(
        &mut self,
        unit: Entity,
        at: TileCoord,
        events: &mut Vec<Event>,
    ) -> Result<(), Rejection> {
        let (block, def) = self.gather_node(at).ok_or(Rejection::NotGatherable)?;
        let u = self.unit(unit).ok_or(Rejection::UnknownEntity)?;
        if !u.is_alive() {
            return Err(Rejection::Dead);
        }
        if u.is_stunned() {
            return Err(Rejection::Stunned);
        }
        let reach = self.blocks.reach + self.tiles().tile_size() * 0.5;
        let from = u.pos();
        if self.hand_of(from).distance(self.tiles().tile_center(at)) > reach {
            return Err(Rejection::OutOfRange);
        }
        if self.is_depleted(at) {
            return Err(Rejection::Depleted);
        }
        if let Some(tool) = def.tool {
            let inv = &u.inventory;
            let held = inv.bag(crate::item::BagKind::Consumable).count_of(tool)
                + inv.bag(crate::item::BagKind::Equipment).count_of(tool)
                > 0
                || inv.worn().any(|(_, item)| item == tool);
            if !held {
                return Err(Rejection::NeedTool(tool));
            }
        }
        if self
            .harvests
            .active
            .iter()
            .any(|(e, g)| *e == unit && g.at == at)
        {
            return Err(Rejection::OnCooldown);
        }
        let now = self.now();
        let done = now + Duration::from_millis(u64::from(def.time_ms.max(1)));
        self.harvests.active.retain(|(e, _)| *e != unit);
        self.harvests.active.push((
            unit,
            Gathering {
                at,
                block,
                from,
                started: now,
                done,
            },
        ));
        events.push(Event::GatherStarted { unit, at, block });
        Ok(())
    }

    /// 캐는 일을 한 tick 진행한다 — 이동·사망·기절이면 그만두고, 시간이 차면 캔다. `step` 이 부른다.
    pub(crate) fn step_gathering(&mut self, events: &mut Vec<Event>) {
        if self.harvests.active.is_empty() {
            return;
        }
        let now = self.now();
        let active = self.harvests.active.clone();
        for (unit, g) in active {
            let still = self.unit(unit).is_some_and(|u| {
                u.is_alive() && !u.is_stunned() && u.pos().distance(g.from) <= GATHER_STILL
            });
            if !still || self.gather_node(g.at).is_none_or(|(b, _)| b != g.block) {
                self.harvests.active.retain(|(e, _)| *e != unit);
                events.push(Event::GatherInterrupted { unit });
                continue;
            }
            if now < g.done {
                continue;
            }
            self.harvests.active.retain(|(e, _)| *e != unit);
            self.harvest(unit, g.at, g.block, events);
        }
    }

    fn harvest(&mut self, unit: Entity, at: TileCoord, block: BlockId, events: &mut Vec<Event>) {
        let Some((_, def)) = self.gather_node(at) else {
            return;
        };
        let now = self.now();
        let uses = def.uses.max(1);
        let entry = self.harvests.nodes.entry(at).or_insert((uses, now));
        // 다 자란 칸은 처음 횟수부터
        if entry.0 == 0 {
            *entry = (uses, now);
        }
        entry.0 -= 1;
        if entry.0 == 0 {
            entry.1 = now + Duration::from_millis(u64::from(def.regrow_ms));
        }
        events.push(Event::Gathered { unit, at, block });
        let mut drops: Vec<(crate::ItemId, u32)> = self
            .block(block)
            .and_then(|b| b.item)
            .map(|i| (i, 1))
            .into_iter()
            .collect();
        if let Some(table) = self.block(block).and_then(|b| b.loot)
            && let Some(entries) = self.loot_tables.get(&table)
        {
            drops.extend(loot::roll(entries, &mut self.rng));
        }
        for (item, count) in drops {
            if self.item_def(item).is_none() || count == 0 {
                continue;
            }
            if !self.give_item(unit, item, count) {
                // 가방이 차면 발밑에
                let pos = self.unit(unit).map_or(Vec2::ZERO, crate::Unit::pos);
                let stack = ItemStack::new(item, count);
                let e = self.spawn_ground_item(pos, stack);
                events.push(Event::ItemSpawned {
                    item: e,
                    stack,
                    pos,
                });
            }
            events.push(Event::GatherGot { unit, item, count });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authority::{Authority, Intent, LocalAuthority};
    use crate::block::BlockDef;
    use crate::item::{ItemDef, ItemId, ItemKind};
    use crate::loot::{LootEntry, LootTableId};
    use crate::tilemap::{Tile, TileMap};
    use crate::unit::UnitDef;
    use crate::{ClassId, Track, TraitDef, TraitId};

    const DT: Duration = Duration::from_millis(50);
    const TREE: BlockId = BlockId(3);
    const LOG: ItemId = ItemId(920);

    fn grove() -> (LocalAuthority, Entity, TileCoord) {
        grove_with(None)
    }

    fn grove_with(tool: Option<ItemId>) -> (LocalAuthority, Entity, TileCoord) {
        let mut w = SimWorld::new(TileMap::new(10, 10, 1.0, Vec2::ZERO, Tile::default()));
        w.define_item(
            LOG,
            ItemDef {
                kind: ItemKind::Material,
                max_stack: 99,
            },
        );
        w.define_loot(
            LootTableId(1),
            vec![LootEntry {
                item: LOG,
                count: 2,
                chance_per_mille: 1000,
            }],
        );
        w.define_block(
            TREE,
            BlockDef {
                breakable: false,
                loot: Some(LootTableId(1)),
                gather: Some(GatherDef {
                    time_ms: 1000,
                    regrow_ms: 5000,
                    uses: 2,
                    tool,
                }),
                ..BlockDef::default()
            },
        );
        let at = TileCoord { x: 5, y: 5 };
        w.tiles_mut().set(
            at,
            Tile {
                walkable: false,
                block: TREE,
                ..Tile::default()
            },
        );
        let me = w.spawn_unit(
            Vec2::new(4.5, 5.5),
            0.0,
            UnitDef {
                class: Some(ClassId(1)),
                max_hp: 100,
                move_speed: 3.0,
                ..UnitDef::default()
            },
        );
        (LocalAuthority::new(w), me, at)
    }

    fn run(auth: &mut LocalAuthority, ticks: usize) -> Vec<Event> {
        (0..ticks).flat_map(|_| auth.tick(DT)).collect()
    }

    fn logs(auth: &LocalAuthority, me: Entity) -> u32 {
        auth.world()
            .unit(me)
            .unwrap()
            .inventory()
            .bag(crate::BagKind::Consumable)
            .count_of(LOG)
    }

    /// 1초 서 있으면 캔다 — 통나무가 가방에, 칸은 그대로(막힌 나무). 두 번 캐면 시들고, 5초 뒤 다시 자란다.
    #[test]
    fn gathering_fills_the_bag_then_the_node_withers_and_regrows() {
        let (mut auth, me, at) = grove();
        auth.submit(Intent::Gather { unit: me, at });
        let ev = run(&mut auth, 10);
        assert!(ev.contains(&Event::GatherStarted {
            unit: me,
            at,
            block: TREE
        }));
        assert!(
            !ev.iter().any(|e| matches!(e, Event::Gathered { .. })),
            "아직 1초가 안 됐다"
        );
        let ev = run(&mut auth, 11);
        assert!(ev.contains(&Event::Gathered {
            unit: me,
            at,
            block: TREE
        }));
        assert_eq!(logs(&auth, me), 2);
        assert!(
            !auth.world().tiles().get(at).unwrap().walkable,
            "칸은 그대로"
        );
        assert!(!auth.world().is_depleted(at), "두 번까지 캔다");

        auth.submit(Intent::Gather { unit: me, at });
        run(&mut auth, 25);
        assert_eq!(logs(&auth, me), 4);
        assert!(auth.world().is_depleted(at));
        auth.submit(Intent::Gather { unit: me, at });
        let ev = auth.tick(DT);
        assert!(ev.iter().any(|e| matches!(
            e,
            Event::Rejected {
                reason: Rejection::Depleted,
                ..
            }
        )));
        run(&mut auth, 100);
        assert!(!auth.world().is_depleted(at), "5초 뒤 다시 자랐다");
    }

    /// 캐는 중에 움직이면 그만둔다 — 아무것도 얻지 못한다.
    #[test]
    fn moving_interrupts_gathering() {
        let (mut auth, me, at) = grove();
        auth.submit(Intent::Gather { unit: me, at });
        run(&mut auth, 5);
        assert!(auth.world().gathering_of(me).is_some());
        auth.submit(Intent::MoveTo {
            unit: me,
            target: Vec2::new(1.5, 1.5),
        });
        let ev = run(&mut auth, 30);
        assert!(ev.contains(&Event::GatherInterrupted { unit: me }));
        assert_eq!(logs(&auth, me), 0);
    }

    /// 도구가 정해진 채집물은 그 도구를 지녀야 캔다.
    #[test]
    fn a_node_with_a_tool_needs_that_tool() {
        const AXE: ItemId = ItemId(77);
        let (mut auth, me, at) = grove_with(Some(AXE));
        auth.world_mut().define_item(
            AXE,
            ItemDef {
                kind: ItemKind::Material,
                max_stack: 1,
            },
        );
        auth.submit(Intent::Gather { unit: me, at });
        let ev = run(&mut auth, 1);
        assert!(ev.iter().any(|e| matches!(
            e,
            Event::Rejected {
                reason: Rejection::NeedTool(AXE),
                ..
            }
        )));
        assert!(auth.world_mut().give_item(me, AXE, 1));
        auth.submit(Intent::Gather { unit: me, at });
        run(&mut auth, 25);
        assert_eq!(logs(&auth, me), 2, "도구를 지니면 캔다");
    }

    /// 멀거나 채집 블록이 아니면 거절. 채집은 특성으로 센다.
    #[test]
    fn gathering_needs_reach_and_counts_for_traits() {
        let (mut auth, me, at) = grove();
        auth.world_mut().define_trait(
            TraitId(1),
            TraitDef {
                tracks: vec![(Track::Gather { block: None }, 10)],
                curve: crate::Formula::parse("1000", &[String::from("level")]).unwrap(),
                max_level: 5,
                per_level: crate::TraitBonus::default(),
                hidden: false,
            },
        );
        auth.submit(Intent::Gather {
            unit: me,
            at: TileCoord { x: 1, y: 1 },
        });
        let ev = auth.tick(DT);
        assert!(ev.iter().any(|e| matches!(
            e,
            Event::Rejected {
                reason: Rejection::NotGatherable,
                ..
            }
        )));
        auth.world_mut().set_position(me, Vec2::new(0.5, 0.5));
        auth.submit(Intent::Gather { unit: me, at });
        let ev = auth.tick(DT);
        assert!(ev.iter().any(|e| matches!(
            e,
            Event::Rejected {
                reason: Rejection::OutOfRange,
                ..
            }
        )));
        auth.world_mut().set_position(me, Vec2::new(4.5, 5.5));
        auth.submit(Intent::Gather { unit: me, at });
        run(&mut auth, 25);
        let state = auth.world().unit(me).unwrap().trait_state(TraitId(1));
        assert_eq!(state.map(|s| s.exp), Some(10));
    }
}
