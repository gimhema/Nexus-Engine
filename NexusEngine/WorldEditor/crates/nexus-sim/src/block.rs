//! 블록 — 플레이 중에 부수고 놓는 지형 (샌드박스 1단계).
//!
//! # 타일은 규칙, 블록은 그 칸을 이룬 재료
//!
//! 칸의 규칙(걸을 수 있나·발판인가)은 여전히 [`Tile`] 의 `walkable`·`level`·`ramp` 가 정한다.
//! 블록 번호([`Tile::block`])는 "무엇으로 만들어졌나" 이고, 부술 수 있는지·몇 번 쳐야 하는지·무엇이
//! 떨어지는지는 블록 표([`BlockDef`])가 정한다. 그래서 길찾기·횡스크롤 물리는 블록을 모른다.
//!
//! 저작한 지형은 대개 블록 번호가 0 이다. 그런 **막힌 칸**은 [`SimWorld::set_natural_block`] 이 정한
//! 블록으로 본다 — 존을 다시 칠하지 않아도 땅을 팔 수 있게. 발판·사다리·빈 칸(번호 0)은 부술 수 없다.
//!
//! # 통과 속성 — 새 충돌 규칙이 없다
//!
//! 놓을 때 [`Collision`] 셋 중 하나를 고른다. 각각 이미 있는 타일 뜻으로 옮겨질 뿐이다:
//!
//! | | 타일 | 횡스크롤 | 쿼터뷰 |
//! |---|---|---|---|
//! | `Solid` | `walkable: false` | 블록 | 벽 |
//! | `Platform` | `level: 1` | 위에서만 밟힘 | 고지대 |
//! | `Background` | 빈 칸 + 블록 번호 | 지나감 (그림만) | 지나감 |
//!
//! # 판정 (권한자 안에서)
//!
//! - **부수기**(`Intent::Dig`): 살아 있음 → 손 닿는 거리([`SimWorld::set_reach`]) → 부술 수 있는 블록 →
//!   **직업이 없는 유닛(몬스터)은 플레이어가 놓은 칸만** → 쿨타임. 한 번에 1 씩 쌓여 `hits` 에 이르면 부서진다.
//!   부서진 칸은 빈 칸이 되고, 블록 아이템(`item`)과 드롭 표(`loot`)가 칸 가운데 떨어진다.
//! - **놓기**(`Intent::Place`): 살아 있음 → 거리 → 소모품 가방 칸이 블록 아이템 → 그 통과 속성을 허용 →
//!   빈 칸 → (`Solid` 면) 그 칸에 몸이 걸친 유닛이 없음 → 쿨타임. 아이템 하나를 쓴다.
//!
//! 바뀐 칸은 [`SimWorld::tile_changes`] 로 모인다 — 앱이 저장 파일에 레벨마다 차분으로 적는다.

use std::time::Duration;

use nexus_core::{Entity, Vec2};

use crate::authority::{Event, Rejection};
use crate::item::{BagKind, ItemId, ItemKind, ItemStack};
use crate::loot::{self, LootTableId};
use crate::tilemap::{Tile, TileCoord};
use crate::world::SimWorld;

/// 블록 번호 — 서버와 같은 ID 공간이다. 0 = 없음.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct BlockId(pub u16);

impl BlockId {
    pub const NONE: Self = Self(0);

    #[must_use]
    pub fn is_none(self) -> bool {
        self.0 == 0
    }
}

/// 놓은 블록이 몸을 어떻게 막는가 (모듈 doc 「통과 속성」).
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Collision {
    Solid,
    Platform,
    Background,
}

impl Collision {
    pub const ALL: [Self; 3] = [Self::Solid, Self::Platform, Self::Background];

    fn bit(self) -> u8 {
        match self {
            Self::Solid => 1,
            Self::Platform => 2,
            Self::Background => 4,
        }
    }

    /// 이 통과 속성으로 놓인 칸.
    #[must_use]
    pub fn tile(self, block: BlockId, built: bool) -> Tile {
        let base = Tile {
            block,
            built,
            ..Tile::default()
        };
        match self {
            Self::Solid => Tile {
                walkable: false,
                ..base
            },
            Self::Platform => Tile { level: 1, ..base },
            Self::Background => base,
        }
    }
}

/// 블록 한 종류의 규칙 (`rules.ron` 의 `blocks`). 이름·그림은 표시 데이터.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockDef {
    /// 놓을 때 고를 수 있는 통과 속성 — [`Collision::ALL`] 의 부분집합. 비면 `Solid` 만.
    pub allowed: [bool; 3],
    /// 부술 수 있는가. 거짓이면 기반암.
    pub breakable: bool,
    /// 부수는 데 드는 타격 수 (1 이상).
    pub hits: u32,
    /// 부수면 떨어지는 블록 아이템 (1개) — 다시 놓을 수 있게.
    pub item: Option<ItemId>,
    /// 부수면 더 굴리는 드롭 표. 채집물이면 캘 때마다 굴린다.
    pub loot: Option<LootTableId>,
    /// 채집물 (`crate::gather`) — 붙으면 `Intent::Gather` 로 캔다. 칸은 바뀌지 않는다.
    pub gather: Option<crate::gather::GatherDef>,
}

impl Default for BlockDef {
    fn default() -> Self {
        Self {
            allowed: [true, false, false],
            breakable: true,
            hits: 1,
            item: None,
            loot: None,
            gather: None,
        }
    }
}

impl BlockDef {
    #[must_use]
    pub fn allows(&self, c: Collision) -> bool {
        let i = Collision::ALL.iter().position(|x| *x == c).unwrap_or(0);
        self.allowed[i] || (c == Collision::Solid && !self.allowed.iter().any(|a| *a))
    }

    /// 허용 비트 — 표 편집기·검사용.
    #[must_use]
    pub fn allowed_bits(&self) -> u8 {
        Collision::ALL
            .iter()
            .filter(|c| self.allows(**c))
            .fold(0, |b, c| b | c.bit())
    }
}

/// 손 닿는 거리 기본값 (m) — 몸 가운데에서 칸 가운데까지.
pub const DEFAULT_REACH: f32 = 2.5;
/// 부수기·놓기 사이 기본 간격.
pub const DEFAULT_WORK_MS: u32 = 250;

/// 블록 규칙 묶음 — `SimWorld` 가 들고 있다.
#[derive(Clone, Debug)]
pub(crate) struct Blocks {
    pub(crate) defs: std::collections::HashMap<BlockId, BlockDef>,
    /// 번호가 없는 막힌 칸이 무엇인가.
    pub(crate) natural: Option<BlockId>,
    pub(crate) reach: f32,
    pub(crate) work: Duration,
    /// 부수는 중인 칸의 누적 타격.
    pub(crate) damage: std::collections::BTreeMap<TileCoord, u32>,
    /// 처음 상태와 달라진 칸 — 지금 값. 같아지면 지운다.
    pub(crate) changes: std::collections::BTreeMap<TileCoord, Tile>,
    /// 바뀐 칸의 처음 값.
    pub(crate) original: std::collections::BTreeMap<TileCoord, Tile>,
}

impl Default for Blocks {
    fn default() -> Self {
        Self {
            defs: std::collections::HashMap::new(),
            natural: None,
            reach: DEFAULT_REACH,
            work: Duration::from_millis(u64::from(DEFAULT_WORK_MS)),
            damage: std::collections::BTreeMap::new(),
            changes: std::collections::BTreeMap::new(),
            original: std::collections::BTreeMap::new(),
        }
    }
}

impl SimWorld {
    /// 블록을 등록한다 (설정 작업).
    pub fn define_block(&mut self, id: BlockId, def: BlockDef) {
        if !id.is_none() {
            let hits = def.hits.max(1);
            self.blocks.defs.insert(id, BlockDef { hits, ..def });
        }
    }

    #[must_use]
    pub fn block(&self, id: BlockId) -> Option<&BlockDef> {
        self.blocks.defs.get(&id)
    }

    /// 번호 없는 막힌 칸을 이 블록으로 본다 (설정 작업). `None` 이면 저작한 지형은 부술 수 없다.
    pub fn set_natural_block(&mut self, block: Option<BlockId>) {
        self.blocks.natural = block.filter(|b| !b.is_none());
    }

    /// 손 닿는 거리 (m) 와 작업 간격 (ms) (설정 작업).
    pub fn set_reach(&mut self, reach: f32, work_ms: u32) {
        self.blocks.reach = if reach.is_finite() && reach > 0.0 {
            reach
        } else {
            DEFAULT_REACH
        };
        self.blocks.work = Duration::from_millis(u64::from(work_ms));
    }

    #[must_use]
    pub fn reach(&self) -> f32 {
        self.blocks.reach
    }

    /// 그 칸이 어떤 블록인가 — 번호가 없는 막힌 칸은 자연 블록. 빈 칸·발판·사다리면 `None`.
    #[must_use]
    pub fn block_at(&self, at: TileCoord) -> Option<BlockId> {
        let t = self.tiles().get(at)?;
        if !t.block.is_none() {
            Some(t.block)
        } else if !t.walkable {
            self.blocks.natural
        } else {
            None
        }
    }

    /// 부수는 중인 칸의 `(누적, 필요)` — 화면이 금을 그릴 때.
    #[must_use]
    pub fn dig_progress(&self, at: TileCoord) -> Option<(u32, u32)> {
        let hits = *self.blocks.damage.get(&at)?;
        let needed = self.block(self.block_at(at)?)?.hits;
        Some((hits, needed))
    }

    /// 처음 상태와 달라진 칸 전부 — 좌표 순 (저장용).
    pub fn tile_changes(&self) -> impl Iterator<Item = (TileCoord, Tile)> + '_ {
        self.blocks.changes.iter().map(|(c, t)| (*c, *t))
    }

    /// 저장해 둔 칸을 그대로 되돌린다 (설정 작업 — 레벨을 열 때). 맵 밖 칸은 버린다.
    pub fn restore_tile(&mut self, at: TileCoord, tile: Tile) {
        if let Some(old) = self.tiles().get(at) {
            self.record_change(at, old, tile);
            self.tiles_mut().set(at, tile);
        }
    }

    /// `center` 에서 `radius` 안의, 플레이어가 놓은 칸 수 — 건축물 밀도 조건.
    #[must_use]
    pub fn built_near(&self, center: Vec2, radius: f32) -> u32 {
        let r2 = radius * radius;
        let n = self
            .blocks
            .changes
            .iter()
            .filter(|(c, t)| {
                t.built && self.tiles().tile_center(**c).distance_squared(center) <= r2
            })
            .count();
        u32::try_from(n).unwrap_or(u32::MAX)
    }

    fn record_change(&mut self, at: TileCoord, old: Tile, new: Tile) {
        let first = *self.blocks.original.entry(at).or_insert(old);
        if first == new {
            self.blocks.changes.remove(&at);
            self.blocks.original.remove(&at);
        } else {
            self.blocks.changes.insert(at, new);
        }
    }

    /// 손이 나오는 자리 — 횡스크롤이면 몸 가운데, 쿼터뷰면 발밑.
    pub(crate) fn hand_of(&self, pos: Vec2) -> Vec2 {
        match self.platformer() {
            Some(p) => pos + Vec2::new(0.0, p.body.y * 0.5),
            None => pos,
        }
    }

    fn work_check(&self, unit: Entity, at: TileCoord) -> Result<(), Rejection> {
        let u = self.unit(unit).ok_or(Rejection::UnknownEntity)?;
        if !u.is_alive() {
            return Err(Rejection::Dead);
        }
        if u.is_stunned() {
            return Err(Rejection::Stunned);
        }
        if !self.tiles().contains(at) {
            return Err(Rejection::OutOfRange);
        }
        let reach = self.blocks.reach + self.tiles().tile_size() * 0.5;
        if self.hand_of(u.pos()).distance(self.tiles().tile_center(at)) > reach {
            return Err(Rejection::OutOfRange);
        }
        if self.now() < u.work_ready {
            return Err(Rejection::OnCooldown);
        }
        Ok(())
    }

    pub(crate) fn dig(
        &mut self,
        unit: Entity,
        at: TileCoord,
        events: &mut Vec<Event>,
    ) -> Result<(), Rejection> {
        self.work_check(unit, at)?;
        let block = self.block_at(at).ok_or(Rejection::NotBreakable)?;
        let def = *self.block(block).ok_or(Rejection::NotBreakable)?;
        if !def.breakable {
            return Err(Rejection::NotBreakable);
        }
        let tile = self.tiles().get(at).ok_or(Rejection::OutOfRange)?;
        let player = self.unit(unit).is_some_and(|u| u.def.class.is_some());
        // 몬스터는 자연 지형을 부수지 못한다 — 플레이어가 놓은 것만 (모듈 doc).
        if !player && !tile.built {
            return Err(Rejection::NotBuilt);
        }
        let now = self.now();
        let work = self.blocks.work;
        if let Some(u) = self.unit_mut(unit) {
            u.work_ready = now + work;
        }
        let hits = {
            let h = self.blocks.damage.entry(at).or_insert(0);
            *h += 1;
            *h
        };
        if hits < def.hits {
            events.push(Event::TileDamaged {
                unit,
                at,
                hits,
                needed: def.hits,
            });
            return Ok(());
        }
        self.blocks.damage.remove(&at);
        self.record_change(at, tile, Tile::default());
        self.tiles_mut().set(at, Tile::default());
        events.push(Event::BlockBroken { unit, at, block });
        let center = self.tiles().tile_center(at);
        let mut drops: Vec<(ItemId, u32)> = def.item.map(|i| (i, 1)).into_iter().collect();
        if let Some(table) = def.loot
            && let Some(entries) = self.loot_tables.get(&table)
        {
            drops.extend(loot::roll(entries, &mut self.rng));
        }
        for (item, count) in drops {
            if self.item_def(item).is_none() {
                continue;
            }
            let stack = ItemStack::new(item, count);
            let e = self.spawn_ground_item(center, stack);
            events.push(Event::ItemSpawned {
                item: e,
                stack,
                pos: center,
            });
        }
        Ok(())
    }

    pub(crate) fn place(
        &mut self,
        unit: Entity,
        at: TileCoord,
        slot: u16,
        collision: Collision,
        events: &mut Vec<Event>,
    ) -> Result<(), Rejection> {
        self.work_check(unit, at)?;
        let u = self.unit(unit).ok_or(Rejection::UnknownEntity)?;
        let stack = u
            .inventory
            .bag(BagKind::Consumable)
            .get(usize::from(slot))
            .ok_or(Rejection::EmptySlot)?;
        let Some(ItemKind::Block { block }) = self.item_def(stack.item).map(|d| d.kind) else {
            return Err(Rejection::NotUsable);
        };
        let def = *self.block(block).ok_or(Rejection::NotUsable)?;
        if !def.allows(collision) {
            return Err(Rejection::NotUsable);
        }
        let old = self.tiles().get(at).ok_or(Rejection::OutOfRange)?;
        if !old.is_empty() {
            return Err(Rejection::Occupied);
        }
        if collision == Collision::Solid && self.body_in(at) {
            return Err(Rejection::Occupied);
        }
        let now = self.now();
        let work = self.blocks.work;
        if let Some(u) = self.unit_mut(unit) {
            u.work_ready = now + work;
            u.inventory.consumables.take_one(usize::from(slot));
        }
        let tile = collision.tile(block, true);
        self.record_change(at, old, tile);
        self.tiles_mut().set(at, tile);
        self.blocks.damage.remove(&at);
        events.push(Event::BlockPlaced { unit, at, block });
        Ok(())
    }

    /// 그 칸에 몸이 걸친 살아 있는 유닛이 있는가.
    fn body_in(&self, at: TileCoord) -> bool {
        let (lo, hi) = self.tiles().tile_bounds(at);
        let platformer = self.platformer();
        self.units().filter(|(_, u)| u.is_alive()).any(|(_, u)| {
            let p = u.pos();
            match platformer {
                Some(cfg) => {
                    let (bmin, bmax) = (
                        Vec2::new(p.x - cfg.body.x * 0.5, p.y),
                        Vec2::new(p.x + cfg.body.x * 0.5, p.y + cfg.body.y),
                    );
                    bmin.x < hi.x && bmax.x > lo.x && bmin.y < hi.y && bmax.y > lo.y
                }
                None => self.tiles().world_to_tile(p) == at,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Authority, Intent, ItemDef, LocalAuthority, Platformer, SimWorld, TileMap, UnitDef,
    };

    const DT: Duration = Duration::from_millis(50);
    const DIRT: BlockId = BlockId(1);
    const STONE: BlockId = BlockId(2);
    const DIRT_ITEM: ItemId = ItemId(4001);

    fn solid() -> Tile {
        Tile {
            walkable: false,
            ..Tile::default()
        }
    }

    /// 6칸 땅 위에 선 플레이어 — 횡스크롤.
    fn ground() -> (LocalAuthority, Entity) {
        let mut map = TileMap::new(20, 12, 1.0, Vec2::ZERO, Tile::default());
        for x in 0..20 {
            for y in 0..3 {
                map.set(TileCoord::new(x, y), solid());
            }
        }
        let mut w = SimWorld::new(map);
        w.set_platformer(Some(Platformer::default()));
        w.define_block(
            DIRT,
            BlockDef {
                allowed: [true, true, true],
                hits: 2,
                item: Some(DIRT_ITEM),
                ..BlockDef::default()
            },
        );
        w.define_block(
            STONE,
            BlockDef {
                breakable: false,
                ..BlockDef::default()
            },
        );
        w.set_natural_block(Some(DIRT));
        w.define_item(
            DIRT_ITEM,
            ItemDef {
                kind: ItemKind::Block { block: DIRT },
                max_stack: 99,
            },
        );
        let hero = w.spawn_unit(
            Vec2::new(5.5, 3.0),
            0.0,
            UnitDef {
                class: Some(crate::ClassId(1)),
                move_speed: 3.0,
                ..UnitDef::default()
            },
        );
        (LocalAuthority::new(w), hero)
    }

    fn send(auth: &mut LocalAuthority, intent: Intent) -> Vec<Event> {
        auth.submit(intent);
        auth.tick(DT)
    }

    fn wait_work(auth: &mut LocalAuthority) {
        for _ in 0..6 {
            auth.tick(DT);
        }
    }

    fn rejected(events: &[Event]) -> Option<Rejection> {
        events.iter().find_map(|e| match e {
            Event::Rejected { reason, .. } => Some(*reason),
            _ => None,
        })
    }

    #[test]
    fn digging_takes_hits_drops_the_block_and_is_remembered() {
        let (mut auth, hero) = ground();
        let at = TileCoord::new(6, 2);
        let first = send(&mut auth, Intent::Dig { unit: hero, at });
        assert!(first.contains(&Event::TileDamaged {
            unit: hero,
            at,
            hits: 1,
            needed: 2
        }));
        // 쿨타임 안에 다시 치면 거절.
        let early = send(&mut auth, Intent::Dig { unit: hero, at });
        assert_eq!(rejected(&early), Some(Rejection::OnCooldown));
        wait_work(&mut auth);
        let second = send(&mut auth, Intent::Dig { unit: hero, at });
        assert!(second.contains(&Event::BlockBroken {
            unit: hero,
            at,
            block: DIRT
        }));
        assert!(second.iter().any(|e| matches!(
            e,
            Event::ItemSpawned { stack, .. } if stack.item == DIRT_ITEM
        )));
        let w = auth.world();
        assert!(w.tiles().get(at).unwrap().is_empty());
        assert_eq!(
            w.tile_changes().collect::<Vec<_>>(),
            [(at, Tile::default())]
        );
    }

    #[test]
    fn far_empty_and_bedrock_tiles_are_refused() {
        let (mut auth, hero) = ground();
        auth.world_mut()
            .restore_tile(TileCoord::new(4, 2), Collision::Solid.tile(STONE, false));
        let far = send(
            &mut auth,
            Intent::Dig {
                unit: hero,
                at: TileCoord::new(15, 2),
            },
        );
        assert_eq!(rejected(&far), Some(Rejection::OutOfRange));
        let air = send(
            &mut auth,
            Intent::Dig {
                unit: hero,
                at: TileCoord::new(6, 4),
            },
        );
        assert_eq!(rejected(&air), Some(Rejection::NotBreakable));
        let rock = send(
            &mut auth,
            Intent::Dig {
                unit: hero,
                at: TileCoord::new(4, 2),
            },
        );
        assert_eq!(rejected(&rock), Some(Rejection::NotBreakable));
    }

    #[test]
    fn placing_uses_an_item_picks_a_collision_and_never_traps_a_body() {
        let (mut auth, hero) = ground();
        assert!(auth.world_mut().give_item(hero, DIRT_ITEM, 3));
        // 몸이 선 칸에는 단단한 블록을 놓을 수 없다.
        let on_me = send(
            &mut auth,
            Intent::Place {
                unit: hero,
                at: TileCoord::new(5, 3),
                slot: 0,
                collision: Collision::Solid,
            },
        );
        assert_eq!(rejected(&on_me), Some(Rejection::Occupied));
        // 하지만 배경 블록은 된다.
        let back = send(
            &mut auth,
            Intent::Place {
                unit: hero,
                at: TileCoord::new(5, 3),
                slot: 0,
                collision: Collision::Background,
            },
        );
        assert!(back.iter().any(|e| matches!(e, Event::BlockPlaced { .. })));
        let t = auth.world().tiles().get(TileCoord::new(5, 3)).unwrap();
        assert!(t.walkable && t.built && t.block == DIRT);
        wait_work(&mut auth);
        // 이미 찬 칸·땅 칸은 안 된다.
        let full = send(
            &mut auth,
            Intent::Place {
                unit: hero,
                at: TileCoord::new(6, 2),
                slot: 0,
                collision: Collision::Solid,
            },
        );
        assert_eq!(rejected(&full), Some(Rejection::Occupied));
        let ok = send(
            &mut auth,
            Intent::Place {
                unit: hero,
                at: TileCoord::new(7, 3),
                slot: 0,
                collision: Collision::Solid,
            },
        );
        assert!(ok.iter().any(|e| matches!(e, Event::BlockPlaced { .. })));
        assert!(
            !auth
                .world()
                .tiles()
                .get(TileCoord::new(7, 3))
                .unwrap()
                .walkable
        );
        assert_eq!(
            auth.world()
                .unit(hero)
                .unwrap()
                .inventory()
                .bag(BagKind::Consumable)
                .count_of(DIRT_ITEM),
            1
        );
        assert_eq!(auth.world().built_near(Vec2::new(6.0, 3.5), 3.0), 2);
    }

    #[test]
    fn monsters_may_only_break_what_players_built() {
        let (mut auth, hero) = ground();
        let mole = auth.world_mut().spawn_unit(
            Vec2::new(8.5, 3.0),
            0.0,
            UnitDef {
                move_speed: 1.0,
                ..UnitDef::default()
            },
        );
        let natural = send(
            &mut auth,
            Intent::Dig {
                unit: mole,
                at: TileCoord::new(8, 2),
            },
        );
        assert_eq!(rejected(&natural), Some(Rejection::NotBuilt));
        assert!(auth.world_mut().give_item(hero, DIRT_ITEM, 1));
        send(
            &mut auth,
            Intent::Place {
                unit: hero,
                at: TileCoord::new(7, 3),
                slot: 0,
                collision: Collision::Solid,
            },
        );
        let mut broke = false;
        for _ in 0..4 {
            let ev = send(
                &mut auth,
                Intent::Dig {
                    unit: mole,
                    at: TileCoord::new(7, 3),
                },
            );
            broke |= ev.iter().any(|e| matches!(e, Event::BlockBroken { .. }));
            wait_work(&mut auth);
        }
        assert!(broke, "플레이어가 놓은 블록은 부순다");
    }

    #[test]
    fn restoring_a_change_reproduces_the_map_and_undoing_it_forgets_it() {
        let (mut auth, _) = ground();
        let at = TileCoord::new(3, 5);
        let built = Collision::Platform.tile(DIRT, true);
        auth.world_mut().restore_tile(at, built);
        assert_eq!(auth.world().tile_changes().count(), 1);
        assert_eq!(auth.world().tiles().get(at), Some(built));
        auth.world_mut().restore_tile(at, Tile::default());
        assert_eq!(
            auth.world().tile_changes().count(),
            0,
            "처음과 같아지면 지운다"
        );
    }
}
