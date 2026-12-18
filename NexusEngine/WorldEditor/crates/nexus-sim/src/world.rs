//! 시뮬레이션 월드 — 타일맵 + 유닛·땅의 아이템 저장소 + 이동·전투·아이템 규칙.
//!
//! # 컴포넌트 저장소는 직접 구현이다
//!
//! 핸들 발급은 [`nexus_core::World`] 가 하고, 이 모듈은 **엔티티 슬롯 번호로 색인하는
//! 벡터**에 유닛을 둔다. 컴포넌트 종류가 [`Unit`] 하나뿐인 지금은 범용 ECS(`hecs` 등)가
//! 줄 이득이 없다. 종류가 늘어 조회 패턴이 복잡해지면 그때 바꾸되, 바뀌는 범위는
//! 이 크레이트 안으로 한정된다.
//!
//! # 바꾸는 길은 Authority 뿐
//!
//! 게임플레이 변경 메서드는 `pub(crate)` 다. 밖에서는 [`Intent`](crate::Intent) 를
//! [`Authority`](crate::Authority) 에 넘기는 길만 있다. 예외는 스폰/디스폰 — 존을 읽어
//! 초기 상태를 만드는 **설정 작업**이라 공개한다.

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use nexus_core::units::dir_to_heading;
use nexus_core::{Entity, Vec2, World};

use crate::authority::{Event, Rejection};
use crate::buff::{ActiveBuff, BuffDef, BuffId};
use crate::combat::{self, SkillDef, SkillId};
use crate::dungeon::{ClearDef, ClearState};
use crate::faction::{FactionId, FactionTable, Relation};
use crate::item::{
    AccessoryKind, BAG_SLOTS, BagKind, EquipPos, EquipSlot, GroundItem, Inventory, ItemDef, ItemId,
    ItemKind, ItemStack,
};
use crate::loot::{self, LootEntry, LootTableId, Rng};
use crate::platformer::Platformer;
use crate::portal::PortalDef;
use crate::progress::Progress;
use crate::quest::{Active, Objective, QuestDef, QuestId, QuestState};
use crate::skills::{SkillRules, to_u32};
use crate::stats::{ClassDef, ClassId, EquipRules, EquipTotals, Formula, StatRules};
use crate::tilemap::TileMap;
use crate::trade::{
    self, CraftDef, CraftId, CurrencyId, DEFAULT_INTERACT_RANGE, Price, Service, ShopDef, ShopId,
    TeleportDef, TeleportId,
};
use crate::trigger::{
    Condition, Effect, FlagId, FlagScope, Flags, Happening, MAX_ROUNDS, TriggerDef, TriggerId,
};
use crate::unit::{ActorType, AiKind, AiState, Unit, UnitDef};

/// 도착 판정 거리 (m). 부동소수 오차로 경유점 바로 앞에서 멈추지 않게 한다.
const ARRIVE_EPSILON: f32 = 1e-4;

/// 스킬샷 판정 폭을 적지 않았을 때 (m) — `Area::Line` 이 아닌 방향 투사체.
const STRAIGHT_WIDTH: f32 = 0.6;
/// 논타겟 근거리 기본 공격의 부채꼴 전체 각 (라디안, 120°) — [`Intent::Swing`](crate::Intent::Swing).
pub const SWING_ANGLE: f32 = std::f32::consts::TAU / 3.0;
/// 논타겟 근거리 기본 공격이 사거리에 더하는 몸 반경 (m) — 붙어 선 적의 몸이 사거리 끝에 걸쳐도 맞게.
pub const SWING_REACH: f32 = 0.5;
/// 스킬샷이 유닛에 닿는 몸 반지름 (m) — 길에서 폭의 반 + 이만큼 안이면 닿는다.
const STRAIGHT_BODY: f32 = 0.4;

/// 줍기 사거리 기본값 (m). RO 처럼 거의 발밑까지 가야 한다. [`SimWorld::set_pickup_range`] 로 바꾼다.
pub const DEFAULT_PICKUP_RANGE: f32 = 1.5;

/// 시뮬레이션 상태 전체.
///
/// 유닛과 땅의 아이템은 **같은 핸들 공간**([`nexus_core::World`])을 쓴다 — 같은 `Entity` 값이
/// 두 가지를 가리키는 일이 없게. 저장소만 따로다.
#[derive(Debug)]
pub struct SimWorld {
    tiles: TileMap,
    entities: World,
    /// 엔티티 슬롯 번호로 색인. 핸들을 함께 두어 순회 시 되돌려 준다.
    units: Vec<Option<(Entity, Unit)>>,
    /// 땅에 떨어진 아이템. `units` 와 같은 방식으로 색인.
    ground: Vec<Option<(Entity, GroundItem)>>,
    /// 스킬 정적 데이터. 존을 읽을 때 채운다.
    skills: HashMap<SkillId, SkillDef>,
    items: HashMap<ItemId, ItemDef>,
    pub(crate) loot_tables: HashMap<LootTableId, Vec<LootEntry>>,
    factions: FactionTable,
    pub(crate) rng: Rng,
    /// 블록 규칙과 바뀐 칸 (`crate::block`).
    pub(crate) blocks: crate::block::Blocks,
    /// 채집 — 캐는 중인 일과 캔 칸 (`crate::gather`).
    pub(crate) harvests: crate::gather::Harvests,
    /// 장비 — 고유효과·인챈트·강화 표 (`crate::gear`).
    pub(crate) gear: crate::gear::Gear,
    /// NPC 없이 어디서나 쓰는 제작 표 — `Intent::Craft` 의 `npc` 가 자기 자신일 때.
    hand_crafts: Vec<CraftId>,
    /// 날씨·바이옴 (`crate::weather`).
    pub(crate) weathers: HashMap<crate::weather::WeatherId, crate::weather::WeatherDef>,
    pub(crate) biomes: HashMap<crate::weather::BiomeId, crate::weather::BiomeDef>,
    pub(crate) biome: Option<crate::weather::BiomeId>,
    pub(crate) weather: Option<crate::weather::WeatherState>,
    /// 스폰 규칙 — 번호 순으로 본다 (`crate::spawn`).
    pub(crate) spawn_rules:
        BTreeMap<crate::spawn::SpawnRuleId, (crate::spawn::SpawnRuleDef, crate::spawn::SpawnState)>,
    /// 특성 (`crate::traits`).
    pub(crate) traits: BTreeMap<crate::traits::TraitId, crate::traits::TraitDef>,
    /// 스킬 조합 (`crate::fusion`).
    pub(crate) fusions: BTreeMap<crate::fusion::FusionId, crate::fusion::FusionDef>,
    /// 생존 모드 (`crate::dungeon`).
    pub(crate) survival: Option<(crate::dungeon::SurvivalDef, crate::dungeon::SurvivalState)>,
    pickup_range: f32,
    /// 땅의 아이템이 사라지기까지. `None` 이면 사라지지 않는다.
    ground_item_lifetime: Option<Duration>,
    /// 시뮬레이션 시계 — tick 마다 `dt` 만큼 정확히 늘어난다. 쿨타임의 기준.
    now: Duration,
    /// 월드 범위 진행 플래그 (R1).
    world_flags: Flags,
    /// 트리거 — 번호 순으로 판정한다 (R1).
    triggers: BTreeMap<TriggerId, TriggerDef>,
    /// 스탯 체계와 직업 (R2). 체계가 없으면 직업이 있는 유닛도 수치를 그대로 쓴다.
    stat_rules: Option<StatRules>,
    classes: HashMap<ClassId, ClassDef>,
    /// 종족 (스탯 보너스).
    races: HashMap<crate::RaceId, crate::RaceDef>,
    /// 장비의 기본 스탯 보너스·직업 제한. 없는 장비는 보너스도 제한도 없다.
    equip_rules: HashMap<ItemId, EquipRules>,
    /// 장신구 종류별 칸 수. 없는 종류는 0칸이라 입을 수 없다.
    accessory_slots: BTreeMap<AccessoryKind, u8>,
    /// 버프 정의와, 그것을 거는 스킬·소모품 (R2b).
    buffs: HashMap<BuffId, BuffDef>,
    /// 날아가는 스킬의 속도 (m/s, T8)와 지금 날아가는 것들 (쏜 순서).
    skill_projectiles: HashMap<SkillId, f32>,
    projectiles: Vec<combat::Projectile>,
    item_buffs: HashMap<ItemId, BuffId>,
    /// 경험치 곡선 (R3) — 변수는 `level`. 없으면 서버와 같은 `level² × 100`.
    exp_curve: Option<Formula>,
    /// 스킬 부착 규칙·레벨 수식 (R3). 없는 스킬은 "누구나, 1레벨, 숫자 그대로".
    skill_rules: HashMap<SkillId, SkillRules>,
    /// 상점 (R4).
    shops: HashMap<ShopId, ShopDef>,
    /// 액터 타입별 NPC 기능 (R4) — 순서가 기능 번호다.
    services: HashMap<ActorType, Vec<Service>>,
    /// 아이템 기본 값 (R4) — 상점이 사들일 때의 기준. 없으면 팔 수 없다.
    item_prices: HashMap<ItemId, Price>,
    interact_range: f32,
    /// 제작 표 (R4-2).
    crafts: HashMap<CraftId, CraftDef>,
    /// 텔레포트 목적지 표 (R4-2).
    teleports: HashMap<TeleportId, TeleportDef>,
    /// 퀘스트 (R5).
    quests: HashMap<QuestId, QuestDef>,
    /// 포털 (R6) — 등록 순서가 번호다.
    portals: Vec<PortalDef>,
    /// 인스턴스 범위 플래그 (R6-2) — 저장하지 않는다.
    instance_flags: Flags,
    /// 던전 클리어 정의와 진행 (R6-2). 없으면 클리어가 없는 존.
    clear: Option<(ClearDef, ClearState)>,
    /// 횡스크롤 물리 ([`crate::platformer`]). `None` 이면 쿼터뷰 존 — 지면을 걷는다.
    platformer: Option<Platformer>,
    /// 월드 시계 ([`crate::clock`]). `None` 이면 시각이 흐르지 않는 존(집 안·던전).
    clock: Option<crate::clock::Clock>,
}

impl SimWorld {
    #[must_use]
    pub fn new(tiles: TileMap) -> Self {
        Self {
            tiles,
            entities: World::default(),
            units: Vec::new(),
            ground: Vec::new(),
            skills: HashMap::new(),
            items: HashMap::new(),
            loot_tables: HashMap::new(),
            factions: FactionTable::default(),
            rng: Rng::new(0),
            blocks: crate::block::Blocks::default(),
            harvests: crate::gather::Harvests::default(),
            gear: crate::gear::Gear::default(),
            hand_crafts: Vec::new(),
            weathers: HashMap::new(),
            biomes: HashMap::new(),
            biome: None,
            weather: None,
            spawn_rules: BTreeMap::new(),
            traits: BTreeMap::new(),
            fusions: BTreeMap::new(),
            survival: None,
            pickup_range: DEFAULT_PICKUP_RANGE,
            ground_item_lifetime: None,
            now: Duration::ZERO,
            world_flags: Flags::default(),
            triggers: BTreeMap::new(),
            stat_rules: None,
            classes: HashMap::new(),
            races: HashMap::new(),
            equip_rules: HashMap::new(),
            accessory_slots: BTreeMap::new(),
            buffs: HashMap::new(),
            skill_projectiles: HashMap::new(),
            projectiles: Vec::new(),
            item_buffs: HashMap::new(),
            exp_curve: None,
            skill_rules: HashMap::new(),
            shops: HashMap::new(),
            services: HashMap::new(),
            item_prices: HashMap::new(),
            interact_range: DEFAULT_INTERACT_RANGE,
            crafts: HashMap::new(),
            teleports: HashMap::new(),
            quests: HashMap::new(),
            portals: Vec::new(),
            instance_flags: Flags::default(),
            clear: None,
            platformer: None,
            clock: None,
        }
    }

    /// 이 존의 클리어 목표를 등록한다 (설정 작업, R6-2). 목표가 비면 클리어가 없는 존이다.
    pub fn set_clear(&mut self, def: ClearDef) {
        self.clear = (!def.objectives.is_empty()).then(|| {
            let counts = vec![0; def.objectives.len()];
            (
                def,
                ClearState {
                    counts,
                    done: false,
                },
            )
        });
    }

    #[must_use]
    pub fn clear_def(&self) -> Option<&ClearDef> {
        self.clear.as_ref().map(|(d, _)| d)
    }

    /// 클리어 목표별 센 수 (R6-2) — 상태 목표 자리는 0. 클리어가 없는 존이면 `None`.
    #[must_use]
    pub fn clear_counts(&self) -> Option<&[u32]> {
        self.clear.as_ref().map(|(_, s)| s.counts.as_slice())
    }

    /// 클리어 목표 하나를 **지금** 채우고 있는가 — UI 가 목표 줄에 체크를 그릴 때도 쓴다.
    #[must_use]
    pub fn clear_objective_done(&self, index: usize) -> bool {
        let Some((def, state)) = &self.clear else {
            return false;
        };
        if state.done {
            return true;
        }
        let Some(o) = def.objectives.get(index) else {
            return false;
        };
        let count = state.counts.get(index).copied().unwrap_or(0);
        match o.target() {
            Some(target) => count >= target,
            None => self.player_units().any(|p| self.objective_done(p, o, 0)),
        }
    }

    /// 지금 존을 클리어했는가 (R6-2).
    #[must_use]
    pub fn is_cleared(&self) -> bool {
        self.clear.as_ref().is_some_and(|(_, s)| s.done) || self.survival_cleared()
    }

    /// 인스턴스 범위 플래그 전부 (R6-2).
    #[must_use]
    pub fn instance_flags(&self) -> &Flags {
        &self.instance_flags
    }

    /// 플레이어(직업이 있는 유닛) — 포털·클리어 판정의 "사람".
    fn player_units(&self) -> impl Iterator<Item = Entity> + '_ {
        self.units()
            .filter(|(_, u)| u.def.class.is_some())
            .map(|(e, _)| e)
    }

    /// 이번 tick 의 일로 클리어 목표를 세고, 다 채웠으면 보상을 준다 (R6-2) — 퀘스트 뒤, 포털 앞.
    /// 규칙은 `dungeon` 모듈 doc.
    pub(crate) fn run_clear(&mut self, events: &mut Vec<Event>) {
        let Some((def, state)) = &self.clear else {
            return;
        };
        if state.done {
            return;
        }
        let objectives = def.objectives.clone();
        let players: Vec<Entity> = self.player_units().collect();
        // 1. 세는 목표 — 처치(누가 쓰러뜨렸든)·도달·대화(플레이어만).
        let mut happenings: Vec<Happening> = players
            .iter()
            .filter_map(|e| {
                let u = self.unit(*e)?;
                (u.prev_pos != u.pos).then_some(Happening::Moved {
                    unit: *e,
                    from: u.prev_pos,
                    to: u.pos,
                })
            })
            .collect();
        let snapshot = events.clone();
        happenings.extend(snapshot.iter().filter_map(|e| self.happening(e, &snapshot)));
        let mut bumps = Vec::new();
        for h in happenings {
            for (i, o) in objectives.iter().enumerate() {
                let hit = match (o, h) {
                    (Objective::Kill { actor, .. }, Happening::Killed { victim, .. }) => {
                        actor.is_none_or(|a| victim == Some(a))
                    }
                    (Objective::Reach { center, radius }, Happening::Moved { from, to, .. }) => {
                        let r2 = radius * radius;
                        from.distance_squared(*center) > r2 && to.distance_squared(*center) <= r2
                    }
                    (Objective::Talk { actor }, Happening::Talked { unit, actor: met }) => {
                        *actor == met && players.contains(&unit)
                    }
                    _ => false,
                };
                if hit {
                    bumps.push(i);
                }
            }
        }
        if let Some((_, state)) = self.clear.as_mut() {
            for i in bumps {
                let Some(target) = objectives[i].target() else {
                    continue;
                };
                if let Some(c) = state.counts.get_mut(i)
                    && *c < target
                {
                    *c += 1;
                    events.push(Event::ClearProgressed {
                        objective: u16::try_from(i).unwrap_or(u16::MAX),
                        count: *c,
                    });
                }
            }
        }
        // 2. 전부 채웠나 — 상태 목표(수집·조건)는 플레이어 중 하나라도.
        let done = (0..objectives.len()).all(|i| self.clear_objective_done(i));
        if !done {
            return;
        }
        let rewards = match self.clear.as_mut() {
            Some((def, state)) => {
                state.done = true;
                def.rewards.clone()
            }
            None => return,
        };
        events.push(Event::DungeonCleared);
        for player in players {
            for effect in &rewards {
                self.apply_effect(*effect, player, events);
            }
        }
    }

    /// 퀘스트를 등록한다 (설정 작업, R5).
    pub fn define_quest(&mut self, id: QuestId, def: QuestDef) {
        self.quests.insert(id, def);
    }

    #[must_use]
    pub fn quest_def(&self, id: QuestId) -> Option<&QuestDef> {
        self.quests.get(&id)
    }

    /// 그 유닛의 퀘스트 상태 (R5).
    #[must_use]
    pub fn quest_state(&self, unit: Entity, quest: QuestId) -> QuestState {
        let stages = self.quests.get(&quest).map_or(0, |d| d.stages.len());
        self.unit(unit)
            .map_or(QuestState::NotStarted, |u| u.quests.state(quest, stages))
    }

    /// 퀘스트 기록을 그대로 심는다 (설정 작업 — 저장 파일에서 되살릴 때, R5). 없는 퀘스트는 무시한다.
    pub fn set_quest(
        &mut self,
        unit: Entity,
        quest: QuestId,
        active: Option<(u16, Vec<u32>)>,
        completed: u32,
    ) {
        let Some(def) = self.quests.get(&quest) else {
            return;
        };
        let active = active.map(|(stage, mut counts)| {
            let stage = stage.min(u16::try_from(def.stages.len()).unwrap_or(u16::MAX));
            let n = def
                .stages
                .get(usize::from(stage))
                .map_or(0, |s| s.objectives.len());
            counts.resize(n, 0);
            Active { stage, counts }
        });
        if let Some(u) = self.unit_mut(unit) {
            u.quests
                .0
                .insert(quest, crate::quest::QuestEntry { active, completed });
        }
    }

    /// 지금 받을 수 있는가 (R5) — UI 가 "받기" 단추를 켤 때도 쓴다.
    #[must_use]
    pub fn can_start_quest(&self, unit: Entity, quest: QuestId) -> bool {
        self.quest_startable(unit, quest).is_ok()
    }

    fn quest_startable(&self, unit: Entity, quest: QuestId) -> Result<(), Rejection> {
        let def = self.quests.get(&quest).ok_or(Rejection::QuestUnavailable)?;
        let u = self.unit(unit).ok_or(Rejection::UnknownEntity)?;
        if let Some(e) = u.quests.entry(quest)
            && (e.active.is_some() || (e.completed > 0 && !def.repeatable))
        {
            return Err(Rejection::QuestUnavailable);
        }
        if !self.check(&def.requires, unit) {
            return Err(Rejection::QuestUnavailable);
        }
        Ok(())
    }

    /// 퀘스트를 시작한다 — NPC 에게 받든 트리거가 주든 **같은 문** (R5).
    fn start_quest(
        &mut self,
        unit: Entity,
        quest: QuestId,
        events: &mut Vec<Event>,
    ) -> Result<(), Rejection> {
        self.quest_startable(unit, quest)?;
        let n = self.quests[&quest]
            .stages
            .first()
            .map_or(0, |s| s.objectives.len());
        if let Some(u) = self.unit_mut(unit) {
            let entry = u.quests.0.entry(quest).or_default();
            entry.active = Some(Active {
                stage: 0,
                counts: vec![0; n],
            });
        }
        events.push(Event::QuestAccepted { unit, quest });
        Ok(())
    }

    pub(crate) fn accept_quest(
        &mut self,
        unit: Entity,
        npc: Entity,
        quest: QuestId,
        events: &mut Vec<Event>,
    ) -> Result<(), Rejection> {
        self.near_npc(unit, npc)?;
        if !self.services_of(npc).contains(&Service::Quest(quest)) {
            return Err(Rejection::NoService);
        }
        self.start_quest(unit, quest, events)
    }

    pub(crate) fn turn_in_quest(
        &mut self,
        unit: Entity,
        npc: Entity,
        quest: QuestId,
        events: &mut Vec<Event>,
    ) -> Result<(), Rejection> {
        self.near_npc(unit, npc)?;
        if !self.services_of(npc).contains(&Service::Quest(quest)) {
            return Err(Rejection::NoService);
        }
        if self.quest_state(unit, quest) != QuestState::Ready || !self.final_items_ok(unit, quest) {
            return Err(Rejection::QuestNotReady);
        }
        self.complete_quest(unit, quest, events);
        Ok(())
    }

    pub(crate) fn abandon_quest(
        &mut self,
        unit: Entity,
        quest: QuestId,
        events: &mut Vec<Event>,
    ) -> Result<(), Rejection> {
        let u = self.unit_mut(unit).ok_or(Rejection::UnknownEntity)?;
        let entry = u.quests.0.get_mut(&quest).ok_or(Rejection::QuestNotReady)?;
        if entry.active.take().is_none() {
            return Err(Rejection::QuestNotReady);
        }
        events.push(Event::QuestAbandoned { unit, quest });
        Ok(())
    }

    /// 마지막 단계의 수집 목표를 **지금도** 채우고 있는가 — 보고 사이에 팔았을 수 있다.
    fn final_items_ok(&self, unit: Entity, quest: QuestId) -> bool {
        let Some(u) = self.unit(unit) else {
            return false;
        };
        self.quests
            .get(&quest)
            .and_then(|d| d.stages.last())
            .is_none_or(|s| {
                s.objectives.iter().all(|o| match o {
                    Objective::Collect { item, count, .. } => Self::carried(u, *item) >= *count,
                    _ => true,
                })
            })
    }

    /// 끝낸다 — 마지막 단계의 `take` 수집 아이템을 가져가고 보상을 준다.
    fn complete_quest(&mut self, unit: Entity, quest: QuestId, events: &mut Vec<Event>) {
        let Some(def) = self.quests.get(&quest).cloned() else {
            return;
        };
        if let Some(last) = def.stages.last() {
            for o in &last.objectives {
                if let Objective::Collect {
                    item,
                    count,
                    take: true,
                } = *o
                {
                    self.apply_effect(Effect::TakeItem { item, count }, unit, events);
                }
            }
        }
        if let Some(u) = self.unit_mut(unit) {
            let entry = u.quests.0.entry(quest).or_default();
            entry.active = None;
            entry.completed = entry.completed.saturating_add(1);
        }
        events.push(Event::QuestCompleted { unit, quest });
        for effect in def.rewards {
            self.apply_effect(effect, unit, events);
        }
    }

    /// 목표 하나를 지금 채우고 있는가.
    fn objective_done(&self, unit: Entity, o: &Objective, count: u32) -> bool {
        match o {
            Objective::Collect { item, count: n, .. } => self
                .unit(unit)
                .is_some_and(|u| Self::carried(u, *item) >= *n),
            Objective::Check(c) => self.check(c, unit),
            counted => counted.target().is_some_and(|t| count >= t),
        }
    }

    /// 이번 tick 의 일로 퀘스트 목표를 세고, 채운 단계를 넘긴다 (R5) — `step`·트리거 뒤에 부른다.
    pub(crate) fn run_quests(&mut self, events: &mut Vec<Event>) {
        let holders: Vec<Entity> = self
            .units()
            .filter(|(_, u)| u.quests.0.values().any(|e| e.active.is_some()))
            .map(|(e, _)| e)
            .collect();
        if holders.is_empty() {
            return;
        }
        // 1. 세는 목표 — 처치·도달·대화.
        let mut happenings: Vec<Happening> = holders
            .iter()
            .filter_map(|e| {
                let u = self.unit(*e)?;
                (u.prev_pos != u.pos).then_some(Happening::Moved {
                    unit: *e,
                    from: u.prev_pos,
                    to: u.pos,
                })
            })
            .collect();
        let snapshot = events.clone();
        happenings.extend(snapshot.iter().filter_map(|e| self.happening(e, &snapshot)));
        for h in happenings {
            let who = match h {
                Happening::Killed { killer, .. } => killer,
                Happening::Moved { unit, .. } | Happening::Talked { unit, .. } => unit,
                _ => continue,
            };
            if !holders.contains(&who) {
                continue;
            }
            let active: Vec<(QuestId, u16)> = self.unit(who).map_or_else(Vec::new, |u| {
                u.quests
                    .iter()
                    .filter_map(|(q, e)| Some((q, e.active.as_ref()?.stage)))
                    .collect()
            });
            for (quest, stage) in active {
                let Some(objectives) = self
                    .quests
                    .get(&quest)
                    .and_then(|d| d.stages.get(usize::from(stage)))
                    .map(|s| s.objectives.clone())
                else {
                    continue;
                };
                for (i, o) in objectives.iter().enumerate() {
                    let hit = match (o, h) {
                        (Objective::Kill { actor, .. }, Happening::Killed { victim, .. }) => {
                            actor.is_none_or(|a| victim == Some(a))
                        }
                        (
                            Objective::Reach { center, radius },
                            Happening::Moved { from, to, .. },
                        ) => {
                            let r2 = radius * radius;
                            from.distance_squared(*center) > r2
                                && to.distance_squared(*center) <= r2
                        }
                        (Objective::Talk { actor }, Happening::Talked { actor: met, .. }) => {
                            *actor == met
                        }
                        _ => false,
                    };
                    let Some(target) = o.target().filter(|_| hit) else {
                        continue;
                    };
                    let Some(u) = self.unit_mut(who) else {
                        continue;
                    };
                    let Some(a) = u.quests.0.get_mut(&quest).and_then(|e| e.active.as_mut()) else {
                        continue;
                    };
                    if let Some(c) = a.counts.get_mut(i)
                        && *c < target
                    {
                        *c += 1;
                        events.push(Event::QuestProgressed {
                            unit: who,
                            quest,
                            objective: u16::try_from(i).unwrap_or(u16::MAX),
                            count: *c,
                        });
                    }
                }
            }
        }
        // 2. 채운 단계를 넘긴다 — 상태 목표(수집·조건)도 여기서 본다.
        for who in holders {
            let quests: Vec<QuestId> = self.unit(who).map_or_else(Vec::new, |u| {
                u.quests
                    .iter()
                    .filter(|(_, e)| e.active.is_some())
                    .map(|(q, _)| q)
                    .collect()
            });
            for quest in quests {
                let Some(def) = self.quests.get(&quest).cloned() else {
                    continue;
                };
                while let Some(a) = self
                    .unit(who)
                    .and_then(|u| u.quests.entry(quest))
                    .and_then(|e| e.active.clone())
                {
                    let Some(stage) = def.stages.get(usize::from(a.stage)) else {
                        break; // 이미 보고 가능
                    };
                    let done = stage.objectives.iter().enumerate().all(|(i, o)| {
                        self.objective_done(who, o, a.counts.get(i).copied().unwrap_or(0))
                    });
                    if !done {
                        break;
                    }
                    let next = a.stage + 1;
                    let n = def
                        .stages
                        .get(usize::from(next))
                        .map_or(0, |s| s.objectives.len());
                    if let Some(u) = self.unit_mut(who)
                        && let Some(active) =
                            u.quests.0.get_mut(&quest).and_then(|e| e.active.as_mut())
                    {
                        active.stage = next;
                        active.counts = vec![0; n];
                    }
                    events.push(Event::QuestStageDone {
                        unit: who,
                        quest,
                        stage: a.stage,
                    });
                    for effect in &stage.then {
                        self.apply_effect(*effect, who, events);
                    }
                    if usize::from(next) >= def.stages.len() {
                        if def.auto_complete {
                            self.complete_quest(who, quest, events);
                        } else {
                            events.push(Event::QuestReady { unit: who, quest });
                        }
                        break;
                    }
                }
            }
        }
    }

    /// 제작 표를 등록한다 (설정 작업, R4-2).
    pub fn define_craft(&mut self, id: CraftId, def: CraftDef) {
        self.crafts.insert(id, def);
    }

    /// NPC 없이 쓰는 제작 표 (설정 작업) — 플레이어가 `Intent::Craft { npc: 자기 자신 }` 으로 쓴다.
    pub fn set_hand_crafts(&mut self, crafts: Vec<CraftId>) {
        self.hand_crafts = crafts;
    }

    /// NPC 없이 쓰는 제작 표.
    #[must_use]
    pub fn hand_crafts(&self) -> &[CraftId] {
        &self.hand_crafts
    }

    #[must_use]
    pub fn craft_def(&self, id: CraftId) -> Option<&CraftDef> {
        self.crafts.get(&id)
    }

    /// 포털을 놓는다 (R6, 설정 작업). 번호는 놓은 순서 — `Event::PortalBlocked` 가 가리킨다.
    pub fn add_portal(&mut self, def: PortalDef) {
        self.portals.push(def);
    }

    #[must_use]
    pub fn portals(&self) -> &[PortalDef] {
        &self.portals
    }

    /// 이번 tick 에 포털 구역에 들어온 플레이어를 넘긴다 (R6) — 트리거·퀘스트 뒤에 부른다.
    /// 규칙은 `portal` 모듈 doc.
    pub(crate) fn run_portals(&mut self, events: &mut Vec<Event>) {
        if self.portals.is_empty() {
            return;
        }
        let movers: Vec<(Entity, Vec2, Vec2)> = self
            .units()
            .filter(|(_, u)| u.def.class.is_some() && u.is_alive() && u.prev_pos != u.pos)
            .map(|(e, u)| (e, u.prev_pos, u.pos))
            .collect();
        for (unit, from, to) in movers {
            let Some((index, portal)) = self
                .portals
                .iter()
                .enumerate()
                .find(|(_, p)| p.entered(from, to))
            else {
                continue;
            };
            let portal = portal.clone();
            let index = u16::try_from(index).unwrap_or(u16::MAX);
            if !self.check(&portal.requires, unit) {
                events.push(Event::PortalBlocked {
                    unit,
                    portal: index,
                });
            } else if portal.travel == 0 {
                self.set_position(unit, portal.pos);
                events.push(Event::Teleported {
                    unit,
                    pos: portal.pos,
                });
            } else {
                if let Some(u) = self.unit_mut(unit) {
                    u.waypoints.clear();
                }
                events.push(Event::Traveled {
                    unit,
                    travel: portal.travel,
                    pos: portal.pos,
                });
            }
        }
    }

    /// 텔레포트 목적지 표를 등록한다 (설정 작업, R4-2).
    pub fn define_teleport(&mut self, id: TeleportId, def: TeleportDef) {
        self.teleports.insert(id, def);
    }

    #[must_use]
    pub fn teleport_def(&self, id: TeleportId) -> Option<&TeleportDef> {
        self.teleports.get(&id)
    }

    /// 창고의 그 칸에 그대로 넣는다 (설정 작업 — 저장 파일에서 되살릴 때, R4-2).
    pub fn place_in_storage(&mut self, unit: Entity, slot: u16, stack: ItemStack) -> bool {
        let Some(def) = self.items.get(&stack.item).copied() else {
            return false;
        };
        let slot = usize::from(slot);
        if slot >= BAG_SLOTS || stack.count == 0 || stack.count > def.stack_limit() {
            return false;
        }
        let Some(u) = self.unit_mut(unit) else {
            return false;
        };
        u.storage.put(slot, Some(stack));
        true
    }

    /// 두 가방을 합친 개수.
    pub(crate) fn carried(u: &Unit, item: ItemId) -> u32 {
        u.inventory.bag(BagKind::Consumable).count_of(item)
            + u.inventory.bag(BagKind::Equipment).count_of(item)
    }

    pub(crate) fn craft(
        &mut self,
        unit: Entity,
        npc: Entity,
        craft: CraftId,
        recipe: u16,
        times: u32,
        events: &mut Vec<Event>,
    ) -> Result<(), Rejection> {
        // 손 제작 — `npc` 가 자기 자신이면 NPC 없이, 손 제작 표(`set_hand_crafts`)만.
        if npc == unit {
            if !self.hand_crafts.contains(&craft) {
                return Err(Rejection::NoService);
            }
            if !self.unit(unit).is_some_and(Unit::is_alive) {
                return Err(Rejection::Dead);
            }
        } else {
            self.near_npc(unit, npc)?;
            if !self.services_of(npc).contains(&Service::Craft(craft)) {
                return Err(Rejection::NoService);
            }
        }
        let r = self
            .crafts
            .get(&craft)
            .and_then(|c| c.recipes.get(usize::from(recipe)))
            .cloned()
            .ok_or(Rejection::UnknownItem)?;
        let times = times.max(1);
        let out_def = *self.items.get(&r.output).ok_or(Rejection::UnknownItem)?;
        if !self.check(&r.requires, unit) {
            return Err(Rejection::RequirementNotMet);
        }
        let u = self.unit(unit).ok_or(Rejection::UnknownEntity)?;
        for &(item, count) in &r.inputs {
            if u64::from(Self::carried(u, item)) < u64::from(count) * u64::from(times) {
                return Err(Rejection::MissingMaterials);
            }
        }
        let fee = r
            .fee
            .map(|p| (p.currency, trade::total(p, times).unwrap_or(u64::MAX)));
        if let Some((c, cost)) = fee
            && u.wallet.get(c) < cost
        {
            return Err(Rejection::NotEnoughCurrency);
        }
        let made = r.count.max(1).saturating_mul(times);
        // 재료를 빼기 **전에** 자리를 본다 — 재료가 빠지며 생길 자리는 세지 않는다(보수적으로).
        if !u
            .inventory
            .bag(out_def.bag())
            .fits(r.output, made, out_def.stack_limit())
        {
            return Err(Rejection::InventoryFull);
        }
        for &(item, count) in &r.inputs {
            let Some(def) = self.items.get(&item).copied() else {
                continue;
            };
            if let Some(u) = self.unit_mut(unit) {
                u.inventory
                    .bag_mut(def.bag())
                    .remove(item, count.saturating_mul(times));
            }
        }
        if let Some((c, cost)) = fee {
            self.pay_out(unit, c, cost, events);
        }
        if let Some(u) = self.unit_mut(unit) {
            u.inventory
                .bag_mut(out_def.bag())
                .add(r.output, made, out_def.stack_limit());
        }
        events.push(Event::Crafted {
            unit,
            item: r.output,
            count: made,
        });
        Ok(())
    }

    pub(crate) fn teleport(
        &mut self,
        unit: Entity,
        npc: Entity,
        teleport: TeleportId,
        dest: u16,
        events: &mut Vec<Event>,
    ) -> Result<(), Rejection> {
        self.near_npc(unit, npc)?;
        if !self.services_of(npc).contains(&Service::Teleport(teleport)) {
            return Err(Rejection::NoService);
        }
        let d = *self
            .teleports
            .get(&teleport)
            .and_then(|t| t.destinations.get(usize::from(dest)))
            .ok_or(Rejection::NoService)?;
        if d.travel == 0
            && !self
                .tiles
                .get(self.tiles.world_to_tile(d.pos))
                .is_some_and(|t| t.walkable)
        {
            return Err(Rejection::NoPath);
        }
        if let Some(p) = d.price
            && !self.pay_out(unit, p.currency, u64::from(p.amount), events)
        {
            return Err(Rejection::NotEnoughCurrency);
        }
        if d.travel == 0 {
            self.set_position(unit, d.pos);
            events.push(Event::Teleported { unit, pos: d.pos });
        } else {
            events.push(Event::Traveled {
                unit,
                travel: d.travel,
                pos: d.pos,
            });
        }
        Ok(())
    }

    pub(crate) fn deposit(
        &mut self,
        unit: Entity,
        npc: Entity,
        bag: BagKind,
        slot: u16,
        count: u32,
        events: &mut Vec<Event>,
    ) -> Result<(), Rejection> {
        self.near_npc(unit, npc)?;
        if !self.services_of(npc).contains(&Service::Storage) {
            return Err(Rejection::NoService);
        }
        let u = self.unit(unit).ok_or(Rejection::UnknownEntity)?;
        let stack = u
            .inventory
            .bag(bag)
            .get(usize::from(slot))
            .ok_or(Rejection::EmptySlot)?;
        let def = *self.items.get(&stack.item).ok_or(Rejection::UnknownItem)?;
        let count = count.clamp(1, stack.count);
        if !u.storage.fits_like(stack, count, def.stack_limit()) {
            return Err(Rejection::InventoryFull);
        }
        if let Some(u) = self.unit_mut(unit) {
            let left = stack.count - count;
            u.inventory.bag_mut(bag).put(
                usize::from(slot),
                (left > 0).then_some(ItemStack {
                    count: left,
                    ..stack
                }),
            );
            u.storage.add_like(stack, count, def.stack_limit());
        }
        events.push(Event::Deposited {
            unit,
            item: stack.item,
            count,
        });
        Ok(())
    }

    pub(crate) fn withdraw(
        &mut self,
        unit: Entity,
        npc: Entity,
        slot: u16,
        count: u32,
        events: &mut Vec<Event>,
    ) -> Result<(), Rejection> {
        self.near_npc(unit, npc)?;
        if !self.services_of(npc).contains(&Service::Storage) {
            return Err(Rejection::NoService);
        }
        let u = self.unit(unit).ok_or(Rejection::UnknownEntity)?;
        let stack = u
            .storage
            .get(usize::from(slot))
            .ok_or(Rejection::EmptySlot)?;
        let def = *self.items.get(&stack.item).ok_or(Rejection::UnknownItem)?;
        let count = count.clamp(1, stack.count);
        if !u
            .inventory
            .bag(def.bag())
            .fits_like(stack, count, def.stack_limit())
        {
            return Err(Rejection::InventoryFull);
        }
        if let Some(u) = self.unit_mut(unit) {
            let left = stack.count - count;
            u.storage.put(
                usize::from(slot),
                (left > 0).then_some(ItemStack {
                    count: left,
                    ..stack
                }),
            );
            u.inventory
                .bag_mut(def.bag())
                .add_like(stack, count, def.stack_limit());
        }
        events.push(Event::Withdrew {
            unit,
            item: stack.item,
            count,
        });
        Ok(())
    }

    /// 상점을 등록한다 (설정 작업, R4).
    pub fn define_shop(&mut self, id: ShopId, def: ShopDef) {
        self.shops.insert(id, def);
    }

    #[must_use]
    pub fn shop(&self, id: ShopId) -> Option<&ShopDef> {
        self.shops.get(&id)
    }

    /// 액터 타입의 NPC 기능을 정한다 (설정 작업, R4). 순서가 기능 번호다.
    pub fn define_services(&mut self, actor: ActorType, services: Vec<Service>) {
        self.services.insert(actor, services);
    }

    /// 그 유닛의 기능 목록 (없으면 빈 목록) — 앱이 기능 메뉴를 그릴 때.
    #[must_use]
    pub fn services_of(&self, npc: Entity) -> &[Service] {
        self.unit(npc)
            .and_then(|u| self.services.get(&u.def.actor))
            .map_or(&[], Vec::as_slice)
    }

    /// 아이템의 기본 값 (설정 작업, R4) — 상점이 사들일 때의 기준.
    pub fn define_item_price(&mut self, item: ItemId, price: Price) {
        self.item_prices.insert(item, price);
    }

    /// 장신구 칸 배치 (설정 작업) — 종류마다 몇 칸인지. 0칸인 종류는 적지 않은 것과 같다.
    ///
    /// 칸 수를 줄여도 이미 입은 장신구를 벗기지는 않는다 — 플레이를 시작할 때 정하는 값이다.
    pub fn set_accessory_slots(&mut self, slots: impl IntoIterator<Item = (AccessoryKind, u8)>) {
        self.accessory_slots = slots.into_iter().filter(|(_, n)| *n > 0).collect();
    }

    /// 이 자리 종류의 칸 수 — 고정 자리는 1, 장신구는 데이터가 정한 수.
    #[must_use]
    pub fn slot_count(&self, slot: EquipSlot) -> u8 {
        match slot {
            EquipSlot::Accessory(kind) => self.accessory_slots.get(&kind).copied().unwrap_or(0),
            _ => 1,
        }
    }

    /// 유닛이 가진 장착 칸 전부 — 고정 다섯 곳, 그다음 장신구 종류 번호 순 × 칸 순.
    #[must_use]
    pub fn equip_positions(&self) -> Vec<EquipPos> {
        let accessories = self.accessory_slots.iter().flat_map(|(kind, n)| {
            (0..*n).map(move |index| EquipPos {
                slot: EquipSlot::Accessory(*kind),
                index,
            })
        });
        EquipSlot::FIXED
            .into_iter()
            .map(EquipPos::from)
            .chain(accessories)
            .collect()
    }

    /// `slot` 종류의 아이템을 입힐 칸 — 빈 칸 중 첫째, 다 찼으면 첫 칸(맞바꿈). 칸이 없으면 `None`.
    fn place_for(&self, inventory: &Inventory, slot: EquipSlot) -> Option<EquipPos> {
        let positions = (0..self.slot_count(slot)).map(|index| EquipPos { slot, index });
        positions
            .clone()
            .find(|p| inventory.equipped(*p).is_none())
            .or_else(|| positions.into_iter().next())
    }

    #[must_use]
    pub fn item_price(&self, item: ItemId) -> Option<Price> {
        self.item_prices.get(&item).copied()
    }

    /// 상점이 이 아이템 한 개를 사들이는 값 — 사지 않으면 `None`.
    #[must_use]
    pub fn sell_price(&self, shop: ShopId, item: ItemId) -> Option<Price> {
        let rate = self.shops.get(&shop)?.buy_rate_per_mille;
        let base = self.item_prices.get(&item)?;
        let amount = u64::from(base.amount) * u64::from(rate) / 1000;
        (rate > 0).then_some(Price {
            currency: base.currency,
            amount: u32::try_from(amount).unwrap_or(u32::MAX),
        })
    }

    pub fn set_interact_range(&mut self, meters: f32) {
        self.interact_range = if meters.is_finite() && meters > 0.0 {
            meters
        } else {
            DEFAULT_INTERACT_RANGE
        };
    }

    #[must_use]
    pub fn interact_range(&self) -> f32 {
        self.interact_range
    }

    /// 지갑을 그대로 심는다 (설정 작업 — 시작 재화, 저장 파일에서 되살릴 때).
    pub fn set_currency(&mut self, unit: Entity, currency: CurrencyId, amount: u64) {
        if let Some(u) = self.unit_mut(unit) {
            u.wallet.set(currency, amount);
        }
    }

    /// 지갑에 더하고 이벤트를 낸다.
    fn pay_in(&mut self, unit: Entity, currency: CurrencyId, amount: u64, events: &mut Vec<Event>) {
        if amount == 0 {
            return;
        }
        if let Some(u) = self.unit_mut(unit) {
            let total = u.wallet.add(currency, amount);
            events.push(Event::CurrencyChanged {
                unit,
                currency,
                delta: i64::try_from(amount).unwrap_or(i64::MAX),
                total,
            });
        }
    }

    /// 지갑에서 빼고 이벤트를 낸다 — 모자라면 아무것도 빼지 않고 `false`.
    pub(crate) fn pay_out(
        &mut self,
        unit: Entity,
        currency: CurrencyId,
        amount: u64,
        events: &mut Vec<Event>,
    ) -> bool {
        let Some(u) = self.unit_mut(unit) else {
            return false;
        };
        let Some(total) = u.wallet.take(currency, amount) else {
            return false;
        };
        if amount > 0 {
            events.push(Event::CurrencyChanged {
                unit,
                currency,
                delta: -i64::try_from(amount).unwrap_or(i64::MAX),
                total,
            });
        }
        true
    }

    /// `unit` 이 `npc` 와 거래할 수 있는가 — 둘 다 있고, 살아 있고, 거리 안이고, 적대가 아니다.
    pub(crate) fn near_npc(&self, unit: Entity, npc: Entity) -> Result<(), Rejection> {
        let u = self.living(unit)?;
        let n = self.unit(npc).ok_or(Rejection::UnknownEntity)?;
        if !n.is_alive() {
            return Err(Rejection::TargetDead);
        }
        if unit == npc || self.factions.get(u.def.faction, n.def.faction) == Relation::Hostile {
            return Err(Rejection::InvalidTarget);
        }
        if u.pos.distance_squared(n.pos) > self.interact_range * self.interact_range {
            return Err(Rejection::OutOfRange);
        }
        Ok(())
    }

    /// 그 NPC 가 `shop` 을 여는가.
    fn has_shop(&self, npc: Entity, shop: ShopId) -> bool {
        self.services_of(npc).contains(&Service::Shop(shop)) && self.shops.contains_key(&shop)
    }

    pub(crate) fn interact(
        &mut self,
        unit: Entity,
        npc: Entity,
        events: &mut Vec<Event>,
    ) -> Result<(), Rejection> {
        self.near_npc(unit, npc)?;
        if self.services_of(npc).is_empty() {
            return Err(Rejection::NoService);
        }
        events.push(Event::Interacted { unit, npc });
        Ok(())
    }

    pub(crate) fn buy(
        &mut self,
        unit: Entity,
        npc: Entity,
        shop: ShopId,
        goods: u16,
        count: u32,
        events: &mut Vec<Event>,
    ) -> Result<(), Rejection> {
        self.near_npc(unit, npc)?;
        if !self.has_shop(npc, shop) {
            return Err(Rejection::NoService);
        }
        let g = *self.shops[&shop]
            .goods
            .get(usize::from(goods))
            .ok_or(Rejection::UnknownItem)?;
        let def = *self.items.get(&g.item).ok_or(Rejection::UnknownItem)?;
        let count = count.max(1);
        let cost = trade::total(g.price, count).ok_or(Rejection::NotEnoughCurrency)?;
        let u = self.unit(unit).ok_or(Rejection::UnknownEntity)?;
        if u.wallet.get(g.price.currency) < cost {
            return Err(Rejection::NotEnoughCurrency);
        }
        if !u
            .inventory
            .bag(def.bag())
            .fits(g.item, count, def.stack_limit())
        {
            return Err(Rejection::InventoryFull);
        }
        self.pay_out(unit, g.price.currency, cost, events);
        if let Some(u) = self.unit_mut(unit) {
            u.inventory
                .bag_mut(def.bag())
                .add(g.item, count, def.stack_limit());
        }
        events.push(Event::Bought {
            unit,
            item: g.item,
            count,
        });
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn sell(
        &mut self,
        unit: Entity,
        npc: Entity,
        shop: ShopId,
        bag: BagKind,
        slot: u16,
        count: u32,
        events: &mut Vec<Event>,
    ) -> Result<(), Rejection> {
        self.near_npc(unit, npc)?;
        if !self.has_shop(npc, shop) {
            return Err(Rejection::NoService);
        }
        let u = self.unit(unit).ok_or(Rejection::UnknownEntity)?;
        let stack = u
            .inventory
            .bag(bag)
            .get(usize::from(slot))
            .ok_or(Rejection::EmptySlot)?;
        let price = self
            .sell_price(shop, stack.item)
            .ok_or(Rejection::NotSellable)?;
        // 칸에 있는 것보다 많이 팔지 않는다.
        let count = count.clamp(1, stack.count);
        if let Some(u) = self.unit_mut(unit) {
            let left = stack.count - count;
            u.inventory.bag_mut(bag).put(
                usize::from(slot),
                (left > 0).then_some(ItemStack {
                    count: left,
                    ..stack
                }),
            );
        }
        events.push(Event::Sold {
            unit,
            item: stack.item,
            count,
        });
        let earned = trade::total(price, count).unwrap_or(u64::MAX);
        self.pay_in(unit, price.currency, earned, events);
        Ok(())
    }

    pub(crate) fn use_service(
        &mut self,
        unit: Entity,
        npc: Entity,
        index: u16,
        events: &mut Vec<Event>,
    ) -> Result<(), Rejection> {
        self.near_npc(unit, npc)?;
        let service = *self
            .services_of(npc)
            .get(usize::from(index))
            .ok_or(Rejection::NoService)?;
        match service {
            // 상점·제작·텔레포트·창고·퀘스트는 각자의 Intent 로 쓴다.
            Service::Shop(_)
            | Service::Craft(_)
            | Service::Teleport(_)
            | Service::Storage
            | Service::Quest(_)
            | Service::Enhance => Err(Rejection::NoService),
            Service::Heal { price } => {
                let cost = u64::from(price.amount);
                if !self.pay_out(unit, price.currency, cost, events) {
                    return Err(Rejection::NotEnoughCurrency);
                }
                let Some(u) = self.unit_mut(unit) else {
                    return Ok(());
                };
                let (hp, mp) = (u.hp, u.mp);
                u.hp = u.max_hp();
                u.mp = u.max_mp();
                let (now_hp, now_mp) = (u.hp, u.mp);
                events.push(Event::Healed {
                    unit,
                    amount: now_hp - hp,
                    remaining_hp: now_hp,
                });
                if now_mp > mp {
                    events.push(Event::ManaRestored {
                        unit,
                        amount: now_mp - mp,
                        remaining_mp: now_mp,
                    });
                }
                Ok(())
            }
        }
    }

    /// 스킬의 부착 규칙·레벨 수식을 등록한다 (설정 작업).
    pub fn define_skill_rules(&mut self, skill: SkillId, rules: SkillRules) {
        self.skill_rules.insert(skill, rules);
    }

    #[must_use]
    pub fn skill_rules(&self, skill: SkillId) -> Option<&SkillRules> {
        self.skill_rules.get(&skill)
    }

    /// 스킬을 가졌는지 그대로 심는다 (설정 작업 — 직업의 시작 스킬, 저장 파일에서 되살릴 때).
    /// 조건은 보지 않는다. 없는 스킬은 무시한다.
    pub fn set_known(&mut self, unit: Entity, skill: SkillId, known: bool) {
        if !self.skills.contains_key(&skill) {
            return;
        }
        if let Some(u) = self.unit_mut(unit) {
            if known {
                u.skills.insert(skill);
            } else {
                u.skills.remove(&skill);
            }
        }
    }

    /// 이 유닛이 쓸 때의 스킬 — 공식을 그 유닛의 스탯·레벨·장비로 계산해 덮은 값 (R3·K1).
    /// 배우지 않은 스킬(몬스터의 스킬)도 같다. UI 가 툴팁에 쓸 수 있다.
    #[must_use]
    pub fn effective_skill(&self, unit: Entity, skill: SkillId) -> Option<SkillDef> {
        let mut def = self.skills.get(&skill)?.clone();
        let Some(rules) = self.skill_rules.get(&skill) else {
            return Some(def);
        };
        let u = self.unit(unit)?;
        // 변수 순서는 skills::skill_variables 와 같다: 기본 스탯 · level · equip_attack · equip_defense.
        let n = self.stat_rules.as_ref().map_or(0, |r| r.stats().len());
        let mut vals: Vec<i64> = (0..n)
            .map(|i| {
                u.sheet
                    .as_ref()
                    .and_then(|s| s.base.get(i).copied())
                    .unwrap_or(0)
            })
            .collect();
        vals.extend([
            i64::from(u.progress.level()),
            i64::from(u.bonus_attack),
            i64::from(u.bonus_defense),
        ]);
        // 효과마다 공식 (K1) — 피해는 위력 천분율, 회복은 양. 버프 효과에는 공식이 없다.
        for (i, f) in &rules.amounts {
            let v = to_u32(f.eval(&vals));
            match def.effects.get_mut(*i).map(|e| &mut e.kind) {
                Some(combat::EffectKind::Damage { power_per_mille }) => *power_per_mille = v,
                Some(combat::EffectKind::Heal { amount }) => *amount = v,
                _ => {}
            }
        }
        if let Some(f) = &rules.cooldown_ms {
            def.cooldown_ms = to_u32(f.eval(&vals));
        }
        if let Some(f) = &rules.mp_cost {
            def.mp_cost = to_u32(f.eval(&vals));
        }
        Some(def)
    }

    /// 스킬을 배운다 — **모든 습득 경로가 지나는 문** (R3). 스킬 레벨은 없다 (K1) — 한 번 가지면 끝이다.
    pub(crate) fn learn(
        &mut self,
        unit: Entity,
        skill: SkillId,
        events: &mut Vec<Event>,
    ) -> Result<(), Rejection> {
        if !self.skills.contains_key(&skill) {
            return Err(Rejection::UnknownSkill);
        }
        let u = self.unit(unit).ok_or(Rejection::UnknownEntity)?;
        if u.knows(skill) {
            return Err(Rejection::SkillKnown);
        }
        if let Some(rules) = self.skill_rules.get(&skill)
            && (!rules.allows(u.def.class) || !self.check(&rules.requires, unit))
        {
            return Err(Rejection::SkillRequirement);
        }
        if let Some(u) = self.unit_mut(unit) {
            u.skills.insert(skill);
        }
        events.push(Event::SkillLearned { unit, skill });
        Ok(())
    }

    /// 스킬을 뗀다 (R3). 배우지 않았으면 아무 일도 없다.
    pub(crate) fn forget(&mut self, unit: Entity, skill: SkillId, events: &mut Vec<Event>) {
        if let Some(u) = self.unit_mut(unit)
            && u.skills.remove(&skill)
        {
            events.push(Event::SkillForgotten { unit, skill });
        }
    }

    /// 경험치 곡선을 정한다 (설정 작업 — 스폰보다 먼저). 수식의 변수는 `level` 하나다.
    pub fn set_exp_curve(&mut self, curve: Formula) {
        self.exp_curve = Some(curve);
    }

    /// `level` 에서 다음 레벨까지 필요한 경험치 (1 이상).
    #[must_use]
    pub fn exp_needed(&self, level: u32) -> u32 {
        exp_needed(self.exp_curve.as_ref(), level)
    }

    /// 스탯 체계를 정한다 (설정 작업 — **스폰보다 먼저**. 이미 선 유닛은 다시 계산하지 않는다).
    pub fn set_stat_rules(&mut self, rules: StatRules) {
        self.stat_rules = Some(rules);
    }

    #[must_use]
    pub fn stat_rules(&self) -> Option<&StatRules> {
        self.stat_rules.as_ref()
    }

    /// 직업을 등록한다 (설정 작업 — 스폰보다 먼저).
    pub fn define_class(&mut self, id: ClassId, def: ClassDef) {
        self.classes.insert(id, def);
    }

    #[must_use]
    pub fn class(&self, id: ClassId) -> Option<&ClassDef> {
        self.classes.get(&id)
    }

    /// 종족을 정의한다 — 설정 작업이다 (스폰보다 먼저).
    pub fn define_race(&mut self, id: crate::RaceId, def: crate::RaceDef) {
        self.races.insert(id, def);
    }

    #[must_use]
    pub fn race(&self, id: crate::RaceId) -> Option<&crate::RaceDef> {
        self.races.get(&id)
    }

    /// 장비의 스탯 보너스·직업 제한을 등록한다 (설정 작업).
    pub fn define_buff(&mut self, id: BuffId, def: BuffDef) {
        self.buffs.insert(id, def);
    }

    /// 이 스킬이 맞은 유닛마다 건다 (R2b) — 예전 방식. 첫 효과와 **같은 대상**에게 거는 버프 효과를
    /// 효과 목록 끝에 더한다 (K1). 스킬을 먼저 등록해야 한다.
    pub fn define_skill_buff(&mut self, skill: SkillId, buff: BuffId) {
        if let Some(def) = self.skills.get_mut(&skill) {
            let to = def
                .effects
                .first()
                .map_or(combat::Affects::Target, |e| e.to);
            def.effects.push(combat::SkillEffect {
                to,
                kind: combat::EffectKind::Buff(buff),
            });
        }
    }

    /// 이 스킬은 `speed`(m/s)로 날아가 닿을 때 들어간다 (T8). 회복 스킬에는 쓰이지 않는다.
    pub fn define_skill_projectile(&mut self, skill: SkillId, speed: f32) {
        if speed.is_finite() && speed > 0.0 {
            self.skill_projectiles.insert(skill, speed);
        }
    }

    /// 지금 날아가는 것들 (T8).
    #[must_use]
    pub fn projectiles(&self) -> &[combat::Projectile] {
        &self.projectiles
    }

    /// 날아가는 것을 옮기고, 닿은 것의 피해를 낸다 (T8) — 쏜 순서대로라 결정적이다.
    fn step_projectiles(&mut self, dt: f32, events: &mut Vec<Event>) {
        let flying = std::mem::take(&mut self.projectiles);
        let mut still = Vec::with_capacity(flying.len());
        for mut p in flying {
            if let Some(line) = p.line {
                if let Some(p) = self.step_straight(p, line, dt, events) {
                    still.push(p);
                }
                continue;
            }
            let Some(t) = self.unit(p.target).filter(|t| t.is_alive()) else {
                continue;
            };
            let aim = t.pos();
            p.prev_pos = p.pos;
            let budget = p.speed * dt;
            if p.pos.distance_squared(aim) > budget * budget {
                p.pos += (aim - p.pos).normalize_or_zero() * budget;
                still.push(p);
                continue;
            }
            // 날아오는 사이에 보호가 걸렸으면 들어가지 않는다.
            if t.is_protected(self.now) {
                continue;
            }
            for kind in p.effects {
                self.apply_skill_effect(p.attacker, p.target, p.skill, kind, events);
            }
        }
        self.projectiles = still;
    }

    /// 이 소모품을 쓰면 쓴 쪽에게 건다 (R2b).
    pub fn define_item_buff(&mut self, item: ItemId, buff: BuffId) {
        self.item_buffs.insert(item, buff);
    }

    #[must_use]
    pub fn buff(&self, id: BuffId) -> Option<&BuffDef> {
        self.buffs.get(&id)
    }

    /// 버프를 건다 (R2b, 모듈 `buff`). 없는 번호·죽은 유닛·지속 시간 0 이면 아무 일도 없다.
    pub(crate) fn apply_buff(
        &mut self,
        unit: Entity,
        buff: BuffId,
        source: Option<Entity>,
        events: &mut Vec<Event>,
    ) {
        let now = self.now;
        let Some(def) = self.buffs.get(&buff).copied().filter(|d| d.duration_ms > 0) else {
            return;
        };
        let Some(u) = self.unit_mut(unit).filter(|u| u.is_alive()) else {
            return;
        };
        let until = now + Duration::from_millis(u64::from(def.duration_ms));
        if let Some(active) = u.buffs.iter_mut().find(|b| b.id == buff) {
            active.until = until;
            active.source = source;
        } else {
            u.buffs.push(ActiveBuff {
                id: buff,
                def,
                until,
                next_tick: now + Duration::from_millis(u64::from(def.tick_ms)),
                source,
            });
        }
        u.clamp_to_max();
        events.push(Event::BuffApplied { unit, buff });
    }

    /// 버프를 푼다 (R2b). 걸려 있지 않으면 아무 일도 없다.
    fn remove_buff(&mut self, unit: Entity, buff: BuffId, events: &mut Vec<Event>) {
        let Some(u) = self.unit_mut(unit).filter(|u| u.has_buff(buff)) else {
            return;
        };
        u.buffs.retain(|b| b.id != buff);
        u.clamp_to_max();
        events.push(Event::BuffEnded { unit, buff });
    }

    /// 주기 효과를 내고 끝난 버프를 지운다 (R2b) — 슬롯 순서·걸린 순서대로라 결정적이다.
    fn run_buffs(&mut self, events: &mut Vec<Event>) {
        let now = self.now;
        let buffed: Vec<Entity> = self
            .units()
            .filter(|(_, u)| u.is_alive() && !u.buffs.is_empty())
            .map(|(e, _)| e)
            .collect();
        for unit in buffed {
            let ids: Vec<BuffId> = self
                .unit(unit)
                .map(|u| u.buffs.iter().map(|b| b.id).collect())
                .unwrap_or_default();
            for buff in ids {
                self.tick_buff(unit, buff, events);
                let ended = self
                    .unit(unit)
                    .is_some_and(|u| u.buffs.iter().any(|b| b.id == buff && b.until <= now));
                if ended {
                    self.remove_buff(unit, buff, events);
                }
            }
        }
    }

    /// 밀린 주기 효과 — 쓰러지면 멈춘다.
    fn tick_buff(&mut self, unit: Entity, buff: BuffId, events: &mut Vec<Event>) {
        let now = self.now;
        loop {
            let Some(u) = self.unit_mut(unit).filter(|u| u.is_alive()) else {
                return;
            };
            let immune = u.def.immortal || u.is_protected(now);
            let Some(b) = u.buffs.iter_mut().find(|b| b.id == buff) else {
                return;
            };
            if b.def.tick_ms == 0 || b.def.tick_hp == 0 || b.next_tick > now.min(b.until) {
                return;
            }
            b.next_tick += Duration::from_millis(u64::from(b.def.tick_ms));
            let (delta, source) = (b.def.tick_hp, b.source);
            if delta < 0 && immune {
                continue;
            }
            u.hp = if delta < 0 {
                u.hp.saturating_sub(delta.unsigned_abs())
            } else {
                u.hp.saturating_add(delta.unsigned_abs()).min(u.max_hp())
            };
            let remaining_hp = u.hp;
            events.push(Event::BuffTicked {
                unit,
                buff,
                hp_delta: delta,
                remaining_hp,
            });
            if remaining_hp == 0 {
                self.kill(unit, source.unwrap_or(unit), events);
                return;
            }
        }
    }

    pub fn define_equip_rules(&mut self, item: ItemId, rules: EquipRules) {
        self.equip_rules.insert(item, rules);
    }

    #[must_use]
    pub fn equip_rules(&self, item: ItemId) -> Option<&EquipRules> {
        self.equip_rules.get(&item)
    }

    /// 트리거를 등록한다 (설정 작업). 같은 번호면 갈아 끼운다.
    pub fn define_trigger(&mut self, id: TriggerId, def: TriggerDef) {
        self.triggers.insert(id, def);
    }

    /// 등록된 트리거 — 번호 순.
    pub fn triggers(&self) -> impl Iterator<Item = (TriggerId, &TriggerDef)> {
        self.triggers.iter().map(|(id, t)| (*id, t))
    }

    /// 월드 범위 플래그 하나 (없으면 0).
    #[must_use]
    pub fn world_flag(&self, flag: FlagId) -> i32 {
        self.world_flags.get(flag)
    }

    /// 월드 범위 플래그 전부 — 저장할 때.
    #[must_use]
    pub fn world_flags(&self) -> &Flags {
        &self.world_flags
    }

    /// 월드 플래그를 그대로 심는다 (설정 작업 — 저장 파일에서 되살릴 때).
    pub fn set_world_flag(&mut self, flag: FlagId, value: i32) {
        self.world_flags.set(flag, value);
    }

    /// 캐릭터 플래그를 그대로 심는다 (설정 작업 — 저장 파일에서 되살릴 때).
    pub fn set_unit_flag(&mut self, unit: Entity, flag: FlagId, value: i32) {
        if let Some(u) = self.unit_mut(unit) {
            u.flags.set(flag, value);
        }
    }

    /// 조건을 판정한다 — `subject` 는 대상 유닛. 상태를 바꾸지 않으므로 UI 도 쓸 수 있다
    /// (이 NPC 기능을 보여 줄지 등).
    ///
    /// 대상이 없으면(디스폰) **유닛을 보는 조건은 거짓**이다. 월드 플래그는 그대로 판정한다.
    #[must_use]
    pub fn check(&self, condition: &Condition, subject: Entity) -> bool {
        let unit = self.unit(subject);
        match condition {
            Condition::Always => true,
            Condition::Flag {
                scope,
                flag,
                cmp,
                value,
            } => {
                let have = match scope {
                    FlagScope::Character => match unit {
                        Some(u) => u.flags.get(*flag),
                        None => return false,
                    },
                    FlagScope::World => self.world_flags.get(*flag),
                    FlagScope::Instance => self.instance_flags.get(*flag),
                };
                cmp.test(i64::from(have), i64::from(*value))
            }
            Condition::Level { cmp, value } => {
                unit.is_some_and(|u| cmp.test(i64::from(u.progress.level()), i64::from(*value)))
            }
            Condition::HasItem { item, count } => unit.is_some_and(|u| {
                let inv = &u.inventory;
                inv.bag(BagKind::Consumable).count_of(*item)
                    + inv.bag(BagKind::Equipment).count_of(*item)
                    >= *count
            }),
            Condition::Actor(actor) => unit.is_some_and(|u| u.def.actor == *actor),
            Condition::Faction(faction) => unit.is_some_and(|u| u.def.faction == *faction),
            Condition::All(all) => all.iter().all(|c| self.check(c, subject)),
            Condition::Any(any) => any.iter().any(|c| self.check(c, subject)),
            Condition::Not(c) => !self.check(c, subject),
            Condition::Quest { quest, state } => self.quest_state(subject, *quest) == *state,
            Condition::HasCurrency { currency, amount } => {
                unit.is_some_and(|u| u.wallet.get(*currency) >= *amount)
            }
            Condition::HasSkill(skill) => unit.is_some_and(|u| u.knows(*skill)),
            Condition::Cleared => self.is_cleared(),
            Condition::HasBuff(buff) => unit.is_some_and(|u| u.has_buff(*buff)),
            Condition::Night => self.is_night(),
            Condition::Weather(w) => self.weather() == Some(*w),
            Condition::Biome(b) => self.biome() == Some(*b),
            Condition::BuiltNear { radius, count } => {
                unit.is_some_and(|u| self.built_near(u.pos, *radius) >= *count)
            }
        }
    }

    /// 난수 시드 (설정 작업). 같은 시드·같은 입력이면 드롭까지 같은 결과가 나온다.
    pub fn set_seed(&mut self, seed: u64) {
        self.rng = Rng::new(seed);
    }

    /// 아이템을 등록한다 (설정 작업).
    pub fn define_item(&mut self, id: ItemId, def: ItemDef) {
        self.items.insert(id, def);
    }

    #[must_use]
    pub fn item_def(&self, id: ItemId) -> Option<&ItemDef> {
        self.items.get(&id)
    }

    /// 드롭 테이블을 등록한다 (설정 작업). `UnitDef::loot` 가 이 번호를 가리킨다.
    pub fn define_loot(&mut self, id: LootTableId, entries: Vec<LootEntry>) {
        self.loot_tables.insert(id, entries);
    }

    /// 레벨·경험치를 그대로 심는다 (설정 작업 — 저장 파일에서 되살릴 때).
    /// 성장치만큼 최대 HP 가 달라지므로 현재 HP 도 상한으로 자른다.
    pub fn set_progress(&mut self, unit: Entity, progress: Progress) {
        let curve = self.exp_curve.clone();
        if let Some(u) = self.unit_mut(unit) {
            u.progress = Progress::with_curve(progress.level(), progress.exp(), |lv| {
                exp_needed(curve.as_ref(), lv)
            });
        }
        self.refresh_stats(unit);
        if let Some(u) = self.unit_mut(unit) {
            let cap = u.max_hp();
            u.hp = u.hp.min(cap);
            u.mp = u.mp.min(u.max_mp());
        }
    }

    /// 위치를 그대로 심는다 (설정 작업 — 저장한 자리에서 이어 하기).
    /// 보간이 튀지 않게 직전 위치도 맞추고, AI 의 귀환 기준(집)도 여기로 옮긴다.
    pub fn set_position(&mut self, unit: Entity, pos: Vec2) {
        if let Some(u) = self.unit_mut(unit) {
            u.pos = pos;
            u.prev_pos = pos;
            u.home = pos;
            u.spawn_pos = pos;
            u.waypoints.clear();
            u.body = crate::platformer::Body::default();
        }
    }

    /// 현재 HP 를 그대로 심는다 (설정 작업). 0 은 시체를 만드므로 최소 1.
    pub fn set_hp(&mut self, unit: Entity, hp: u32) {
        if let Some(u) = self.unit_mut(unit) {
            let cap = u.max_hp();
            u.hp = hp.clamp(1, cap);
        }
    }

    /// 현재 MP 를 그대로 심는다 (설정 작업). 상한으로 자른다.
    pub fn set_mp(&mut self, unit: Entity, mp: u32) {
        if let Some(u) = self.unit_mut(unit) {
            u.mp = mp.min(u.max_mp());
            u.mp_carry = 0;
        }
    }

    /// 가방의 **그 칸에** 아이템을 놓는다 (설정 작업 — 저장한 칸 번호를 그대로 되살린다).
    /// 정의되지 않은 아이템이나 범위 밖 칸은 무시한다.
    pub fn place_item(&mut self, unit: Entity, slot: u16, stack: ItemStack) -> bool {
        let Some(def) = self.items.get(&stack.item).copied() else {
            return false;
        };
        let slot = usize::from(slot);
        if slot >= BAG_SLOTS || stack.count == 0 || stack.count > def.stack_limit() {
            return false;
        }
        let Some(u) = self.unit_mut(unit) else {
            return false;
        };
        u.inventory.bag_mut(def.bag()).put(slot, Some(stack));
        true
    }

    /// 장비를 가방을 거치지 않고 바로 **빈 칸에** 장착한다 (설정 작업).
    /// 장비가 아니거나 그 종류의 빈 칸이 없으면 `false` — 부른 쪽이 가방에 넣을지 정한다.
    pub fn force_equip(&mut self, unit: Entity, item: ItemId) -> bool {
        self.force_equip_gear(unit, item, crate::item::ItemExtra::default())
    }

    /// [`force_equip`](Self::force_equip) 에 장비 상태(강화·인챈트)까지 — 저장을 되살릴 때.
    pub fn force_equip_gear(
        &mut self,
        unit: Entity,
        item: ItemId,
        extra: crate::item::ItemExtra,
    ) -> bool {
        let Some(def) = self.items.get(&item).copied() else {
            return false;
        };
        let ItemKind::Equipment { slot, .. } = def.kind else {
            return false;
        };
        let Some(inventory) = self.unit(unit).map(|u| &u.inventory) else {
            return false;
        };
        let Some(pos) = self
            .place_for(inventory, slot)
            .filter(|p| inventory.equipped(*p).is_none())
        else {
            return false;
        };
        let Some(u) = self.unit_mut(unit) else {
            return false;
        };
        u.inventory.set_equipped(pos, Some((item, extra)));
        self.refresh_stats(unit);
        true
    }

    pub fn set_pickup_range(&mut self, meters: f32) {
        self.pickup_range = if meters.is_finite() {
            meters.max(0.0)
        } else {
            0.0
        };
    }

    /// 횡스크롤 물리를 켜거나 끈다 (설정 작업). 켜면 Y 가 높이가 되고 유닛이 중력을 받는다
    /// ([`crate::platformer`] 모듈 doc).
    pub fn set_platformer(&mut self, platformer: Option<Platformer>) {
        self.platformer = platformer.map(Platformer::sanitized);
    }

    /// 횡스크롤 물리 수치. 쿼터뷰 존이면 `None`.
    #[must_use]
    pub fn platformer(&self) -> Option<Platformer> {
        self.platformer
    }

    /// 월드 시계를 켜거나 끈다 (설정 작업). `hour` 는 시작 시각 (0~24) — 이어 하기면 저장한 시각.
    pub fn set_day_cycle(&mut self, cycle: Option<crate::DayCycle>, hour: f32) {
        self.clock = cycle.map(|c| crate::clock::Clock::new(c, hour));
    }

    /// 시각을 옮긴다 (설정 작업 — 에디터의 시각 맞추기·시험). 낮·밤 이벤트는 내지 않는다.
    pub fn set_time_of_day(&mut self, hour: f32) {
        if let Some(c) = &mut self.clock {
            c.set_hour(hour);
        }
    }

    /// 지금 시각 (0~24). 시계가 없는 존이면 `None`.
    #[must_use]
    pub fn time_of_day(&self) -> Option<f32> {
        self.clock.as_ref().map(crate::clock::Clock::hour)
    }

    /// 밤인가. 시계가 없는 존은 늘 낮이다.
    #[must_use]
    pub fn is_night(&self) -> bool {
        self.clock
            .as_ref()
            .is_some_and(crate::clock::Clock::is_night)
    }

    /// 하루 정의 — 화면이 해 질 녘·새벽의 밝기를 잇는 데 쓴다.
    #[must_use]
    pub fn day_cycle(&self) -> Option<crate::DayCycle> {
        self.clock.as_ref().map(|c| c.cycle)
    }

    /// 땅의 아이템이 사라지기까지의 시간 (설정 작업). `None`·0 이면 영영 남는다 (기본).
    /// 떨어진 뒤 이 시간이 지나면 그 tick 에 치워지고 [`Event::ItemDespawned`] 가 난다.
    pub fn set_ground_item_lifetime(&mut self, lifetime: Option<Duration>) {
        self.ground_item_lifetime = lifetime.filter(|d| !d.is_zero());
    }

    /// 땅 아이템이 사라지기까지 남은 시간. 소멸 시간이 없으면 `None`.
    #[must_use]
    pub fn ground_item_time_left(&self, item: &GroundItem) -> Option<Duration> {
        self.ground_item_lifetime
            .map(|life| (item.dropped_at + life).saturating_sub(self.now))
    }

    #[must_use]
    pub fn pickup_range(&self) -> f32 {
        self.pickup_range
    }

    /// 스킬을 등록한다 (설정 작업). 같은 번호는 덮어쓴다.
    pub fn define_skill(&mut self, id: SkillId, def: SkillDef) {
        self.skills.insert(id, def);
    }

    #[must_use]
    pub fn skill(&self, id: SkillId) -> Option<&SkillDef> {
        self.skills.get(&id)
    }

    /// 시뮬레이션 시작 후 흐른 시간.
    #[must_use]
    pub fn now(&self) -> Duration {
        self.now
    }

    /// 두 진영의 관계를 정한다 (설정 작업). 대칭이다.
    pub fn set_relation(&mut self, a: FactionId, b: FactionId, relation: Relation) {
        self.factions.set(a, b, relation);
    }

    #[must_use]
    pub fn relation(&self, a: FactionId, b: FactionId) -> Relation {
        self.factions.get(a, b)
    }

    #[must_use]
    pub fn tiles(&self) -> &TileMap {
        &self.tiles
    }

    /// 타일맵 수정 — 에디터가 칠한 결과를 반영할 때.
    /// 이동 중인 유닛은 다음 tick 에 막힌 걸음을 발견하면 [`Event::Blocked`] 로 멈춘다.
    pub fn tiles_mut(&mut self) -> &mut TileMap {
        &mut self.tiles
    }

    /// 유닛을 만든다. 위치는 타일맵 밖이어도 되지만, 그러면 움직일 수 없다.
    pub fn spawn_unit(&mut self, pos: Vec2, heading: f32, def: UnitDef) -> Entity {
        let entity = self.entities.spawn();
        let slot = entity.index() as usize;
        if self.units.len() <= slot {
            self.units.resize_with(slot + 1, || None);
        }
        let mut unit = Unit::new(pos, heading, def);
        unit.progress = Progress::with_curve(1, 0, |lv| self.exp_needed(lv));
        self.units[slot] = Some((entity, unit));
        // 직업이 있으면 수식으로 계산한 값으로 가득 채운 채 선다.
        self.refresh_stats(entity);
        if let Some(u) = self.unit_mut(entity) {
            u.hp = u.max_hp();
            u.mp = u.max_mp();
        }
        entity
    }

    /// 유닛이나 땅의 아이템을 제거한다. 이미 없거나 낡은 핸들이면 `false`.
    pub fn despawn(&mut self, entity: Entity) -> bool {
        if !self.entities.despawn(entity) {
            return false;
        }
        let slot = entity.index() as usize;
        if let Some(s) = self.units.get_mut(slot) {
            *s = None;
        }
        if let Some(s) = self.ground.get_mut(slot) {
            *s = None;
        }
        true
    }

    /// 땅에 아이템을 놓는다 (설정 작업 — 게임 중에는 드롭·버리기가 놓는다).
    pub fn spawn_ground_item(&mut self, pos: Vec2, stack: ItemStack) -> Entity {
        let entity = self.entities.spawn();
        let slot = entity.index() as usize;
        if self.ground.len() <= slot {
            self.ground.resize_with(slot + 1, || None);
        }
        let dropped_at = self.now;
        self.ground[slot] = Some((
            entity,
            GroundItem {
                pos,
                stack,
                dropped_at,
            },
        ));
        entity
    }

    #[must_use]
    pub fn ground_item(&self, entity: Entity) -> Option<&GroundItem> {
        if !self.entities.is_alive(entity) {
            return None;
        }
        self.ground
            .get(entity.index() as usize)?
            .as_ref()
            .map(|(_, g)| g)
    }

    /// 땅의 아이템 전부 (슬롯 순서).
    pub fn ground_items(&self) -> impl Iterator<Item = (Entity, &GroundItem)> {
        self.ground.iter().flatten().map(|(e, g)| (*e, g))
    }

    /// 유닛 가방에 아이템을 넣는다 (설정 작업 — 시작 소지품). 다 들어가지 않으면 아무것도 넣지 않고 `false`.
    pub fn give_item(&mut self, unit: Entity, item: ItemId, count: u32) -> bool {
        let Some(def) = self.items.get(&item).copied() else {
            return false;
        };
        let Some(u) = self.unit_mut(unit) else {
            return false;
        };
        let bag = u.inventory.bag_mut(def.bag());
        if count == 0 || !bag.fits(item, count, def.stack_limit()) {
            return false;
        }
        bag.add(item, count, def.stack_limit());
        true
    }

    #[must_use]
    pub fn unit(&self, entity: Entity) -> Option<&Unit> {
        if !self.entities.is_alive(entity) {
            return None;
        }
        self.units
            .get(entity.index() as usize)?
            .as_ref()
            .map(|(_, unit)| unit)
    }

    pub(crate) fn unit_mut(&mut self, entity: Entity) -> Option<&mut Unit> {
        if !self.entities.is_alive(entity) {
            return None;
        }
        self.units
            .get_mut(entity.index() as usize)?
            .as_mut()
            .map(|(_, unit)| unit)
    }

    /// 살아 있는 유닛 전부 (슬롯 순서).
    pub fn units(&self) -> impl Iterator<Item = (Entity, &Unit)> {
        self.units.iter().flatten().map(|(e, u)| (*e, u))
    }

    /// 유닛 수 (시체 포함, 땅의 아이템 제외).
    #[must_use]
    pub fn unit_count(&self) -> u32 {
        self.units.iter().flatten().count() as u32
    }

    /// `target` 까지 경로를 잡는다. 이전 경로는 버린다.
    ///
    /// 경유점은 경로 타일의 중심이고 마지막만 `target` 그 자체다. 출발 타일 중심은 넣지
    /// 않는다 — 돌아갔다 오는 걸음이 생긴다. 직교 이웃이면 두 칸의 합집합이, 대각
    /// 이웃이면 (양옆까지 통과 가능하다는 [`TileMap::can_step`] 조건 덕에) 2×2 칸이
    /// 볼록하므로 경유점 사이 직선이 금지된 칸을 지나지 않는다.
    pub(crate) fn plan_move(&mut self, entity: Entity, target: Vec2) -> Result<(), Rejection> {
        let unit = self.unit(entity).ok_or(Rejection::UnknownEntity)?;
        if !unit.is_alive() {
            return Err(Rejection::Dead);
        }
        if unit.def.move_speed <= 0.0 {
            // 경로를 잡아 두면 영원히 "이동 중" 으로 남는다.
            return Err(Rejection::Immobile);
        }
        if self.platformer.is_some() {
            // 횡스크롤은 길찾기가 없다 — 목표의 X 로 걸어가고 높이는 중력이 정한다.
            let unit = self.unit_mut(entity).ok_or(Rejection::UnknownEntity)?;
            unit.waypoints.clear();
            unit.waypoints.push_back(target);
            unit.body.walk = 0;
            return Ok(());
        }
        let from = self.tiles.world_to_tile(unit.pos);
        let to = self.tiles.world_to_tile(target);
        let path = self.tiles.find_path(from, to).ok_or(Rejection::NoPath)?;

        let mut waypoints: std::collections::VecDeque<Vec2> = path
            .iter()
            .skip(1)
            .map(|&c| self.tiles.tile_center(c))
            .collect();
        waypoints.pop_back();
        waypoints.push_back(target);

        let unit = self.unit_mut(entity).ok_or(Rejection::UnknownEntity)?;
        unit.waypoints = waypoints;
        Ok(())
    }

    pub(crate) fn stop(&mut self, entity: Entity) -> Result<(), Rejection> {
        let unit = self.unit_mut(entity).ok_or(Rejection::UnknownEntity)?;
        unit.waypoints.clear();
        unit.body.walk = 0;
        Ok(())
    }

    /// 횡스크롤 Intent 를 받을 수 있는 유닛 — 살아 있고 기절하지 않았다.
    fn side_unit(&mut self, entity: Entity) -> Result<(Platformer, &mut Unit), Rejection> {
        let cfg = self.platformer.ok_or(Rejection::NotPlatformer)?;
        let unit = self.unit_mut(entity).ok_or(Rejection::UnknownEntity)?;
        if !unit.is_alive() {
            return Err(Rejection::Dead);
        }
        if unit.is_stunned() {
            return Err(Rejection::Stunned);
        }
        Ok((cfg, unit))
    }

    /// 키보드 걷기 (횡스크롤). `dir` 의 부호만 본다 — 0 이면 멈춘다. 걷던 `MoveTo` 는 취소된다.
    pub(crate) fn walk(&mut self, entity: Entity, dir: i8) -> Result<(), Rejection> {
        let (_, unit) = self.side_unit(entity)?;
        if dir != 0 && unit.def.move_speed <= 0.0 {
            return Err(Rejection::Immobile);
        }
        unit.waypoints.clear();
        unit.body.walk = dir.signum();
        Ok(())
    }

    /// 점프 (횡스크롤) — 땅·발판 위, 또는 사다리에서 뛰어내리기.
    pub(crate) fn jump(&mut self, entity: Entity) -> Result<(), Rejection> {
        let (cfg, unit) = self.side_unit(entity)?;
        let b = &mut unit.body;
        if b.climbing {
            b.climbing = false;
            b.vy = cfg.jump_speed * 0.5;
        } else if b.grounded {
            b.vy = cfg.jump_speed;
            b.grounded = false;
        } else {
            return Err(Rejection::NotOnGround);
        }
        Ok(())
    }

    /// 사다리 오르내리기 (횡스크롤). `dir` 1 = 위, -1 = 아래, 0 = 매달려 멈춤.
    /// 사다리가 없는데 발판 위에서 아래(-1)면 발판에서 내려선다.
    pub(crate) fn climb(&mut self, entity: Entity, dir: i8) -> Result<(), Rejection> {
        let (cfg, unit) = self.side_unit(entity)?;
        let (pos, climbing, grounded) = (unit.pos, unit.body.climbing, unit.body.grounded);
        let dir = dir.signum();
        if climbing || dir == 0 {
            unit.body.climb = if climbing { dir } else { 0 };
            return Ok(());
        }
        if let Some(x) = crate::platformer::grab_ladder(&self.tiles, pos, cfg.body, dir) {
            let unit = self.unit_mut(entity).ok_or(Rejection::UnknownEntity)?;
            unit.pos.x = x;
            unit.waypoints.clear();
            unit.body.walk = 0;
            unit.body.vy = 0.0;
            unit.body.climbing = true;
            unit.body.climb = dir;
            return Ok(());
        }
        if dir < 0
            && grounded
            && let Some(y) = crate::platformer::on_platform(&self.tiles, pos, cfg.body)
        {
            let unit = self.unit_mut(entity).ok_or(Rejection::UnknownEntity)?;
            unit.body.drop_from = Some(y);
            unit.body.grounded = false;
            return Ok(());
        }
        Err(Rejection::NoLadder)
    }

    /// `attacker` 가 `skill` 로 `target` 을 친다. 판정 순서는 서버와 같다 ([`combat`] 모듈).
    ///
    /// 성공하면 [`Event::Damaged`] 를, 그 공격으로 죽으면 [`Event::Died`] 를 더 낸다.
    /// 공격해도 이동은 멈추지 않는다 — 멈출지는 Intent 를 내는 쪽이 정한다.
    pub(crate) fn attack(
        &mut self,
        attacker: Entity,
        target: Entity,
        skill: SkillId,
        events: &mut Vec<Event>,
    ) -> Result<(), Rejection> {
        let def = self
            .effective_skill(attacker, skill)
            .ok_or(Rejection::UnknownSkill)?;
        // 지점·방향 조준은 K2 의 `Intent::Cast` 로만 쓴다 — 유닛을 고르는 이 길로는 겨눌 곳이 없다.
        if matches!(def.aim, combat::Aim::Point | combat::Aim::Direction) {
            return Err(Rejection::NeedsAim);
        }
        // 자신 조준이면 대상은 늘 시전자다.
        let on_self = def.aim == combat::Aim::Caster;
        let target = if on_self { attacker } else { target };
        let harmful = def.is_harmful();
        // 회복은 자신에게도 쓴다. 피해는 자신에게 쓸 수 없다.
        if attacker == target && harmful && !on_self {
            return Err(Rejection::InvalidTarget);
        }
        let a = self.unit(attacker).ok_or(Rejection::UnknownEntity)?;
        let t = self.unit(target).ok_or(Rejection::UnknownEntity)?;

        // 서버 CombatProcessor 와 같은 순서.
        if !a.is_alive() {
            return Err(Rejection::Dead);
        }
        if !t.is_alive() {
            return Err(Rejection::TargetDead);
        }
        if !a.is_ready(skill, self.now) {
            return Err(Rejection::OnCooldown);
        }
        if !a.has_mp(def.mp_cost) {
            return Err(Rejection::NotEnoughMp);
        }
        if !on_self && a.pos.distance_squared(t.pos) > def.range * def.range {
            return Err(Rejection::OutOfRange);
        }
        let relation = self.factions.get(a.def.faction, t.def.faction);
        if on_self {
            // 자신 조준은 대상 판정이 없다 — 효과가 판정 모양 안에서 고른다.
        } else if !harmful {
            if attacker != target && relation == Relation::Hostile {
                return Err(Rejection::InvalidTarget);
            }
        } else {
            if t.def.immortal || t.is_protected(self.now) {
                return Err(Rejection::Invulnerable);
            }
            if relation == Relation::Friendly {
                return Err(Rejection::Friendly);
            }
        }
        // 서버와 겹치는 판정 뒤에 붙인 것 (R3) — 직업이 있는 유닛은 배운 스킬과 기본 공격만 쓴다.
        if a.def.class.is_some() && a.def.basic_attack != Some(skill) && !a.knows(skill) {
            return Err(Rejection::SkillNotLearned);
        }
        // 상태이상도 서버와 겹치는 판정 뒤에 (R2b).
        if a.is_stunned() {
            return Err(Rejection::Stunned);
        }
        if a.is_silenced() && a.def.basic_attack != Some(skill) {
            return Err(Rejection::Silenced);
        }

        // 판정 모양 안의 유닛 — 고른 대상이 먼저, 그다음 슬롯 순서대로 (결정적).
        let (origin, anchor) = (a.pos, t.pos);
        let dir = if on_self {
            nexus_core::units::heading_to_dir(a.heading)
        } else {
            t.pos - a.pos
        };
        let mut inside = vec![target];
        for (e, u) in self.units() {
            if e != target
                && u.is_alive()
                && combat::in_area(def.area, origin, anchor, dir, def.range, u.pos)
            {
                inside.push(e);
            }
        }
        // 맞는 유닛마다 그 유닛에 해당하는 효과 — 효과 목록 순서대로.
        let mut hits: Vec<(Entity, Vec<combat::EffectKind>)> = Vec::new();
        let add = |hits: &mut Vec<(Entity, Vec<combat::EffectKind>)>, e: Entity, k| match hits
            .iter_mut()
            .find(|(h, _)| *h == e)
        {
            Some((_, ks)) => ks.push(k),
            None => hits.push((e, vec![k])),
        };
        for effect in &def.effects {
            if effect.to == combat::Affects::Caster {
                add(&mut hits, attacker, effect.kind);
                continue;
            }
            for &e in &inside {
                if self.affected(effect.to, attacker, target, e) {
                    add(&mut hits, e, effect.kind);
                }
            }
        }

        let facing = t.pos - a.pos;
        let aimed = t.pos;
        let now = self.now;
        let a = self.unit_mut(attacker).ok_or(Rejection::UnknownEntity)?;
        a.cooldowns.insert(skill, now + def.cooldown());
        a.mp -= def.mp_cost;
        if facing.length_squared() > ARRIVE_EPSILON * ARRIVE_EPSILON {
            a.heading = dir_to_heading(facing);
        }
        events.push(Event::SkillUsed {
            unit: attacker,
            skill,
            at: aimed,
        });

        // 날아가는 스킬 (T8) — 시전자 아닌 유닛에게는 투사체가 날라 가 닿을 때 들어간다.
        let flies = self.skill_projectiles.get(&skill).copied();
        let from = self.unit(attacker).map_or(Vec2::ZERO, Unit::pos);
        for (unit, kinds) in hits {
            if let Some(speed) = flies.filter(|_| unit != attacker) {
                self.projectiles.push(combat::Projectile {
                    attacker,
                    target: unit,
                    skill,
                    effects: kinds,
                    speed,
                    pos: from,
                    prev_pos: from,
                    line: None,
                });
                continue;
            }
            for kind in kinds {
                self.apply_skill_effect(attacker, unit, skill, kind, events);
            }
        }
        Ok(())
    }

    /// `caster` 가 땅을 겨눠 `skill` 을 쓴다 (K2) — [`Intent::Cast`](crate::Intent::Cast).
    ///
    /// - 지점(`Aim::Point`): `at` 이 사거리 안이어야 한다. 판정 모양은 `at` 둘레.
    /// - 방향(`Aim::Direction`): 시전자에서 `at` 쪽으로 사거리만큼. 투사체 스킬이면 **곧게 날아가
    ///   처음 닿는 적대 유닛**에게 들어가고(스킬샷), 아니면 그 길의 판정 모양 안에 곧바로.
    /// - 자신(`Aim::Caster`): [`attack`](Self::attack) 과 같다. 유닛 조준(`Aim::Unit`)은 `NeedsAim`.
    ///
    /// 고른 대상이 없으므로 효과의 `to: Target` 은 `Enemies` 로 읽는다. 판정 순서는 `attack` 과 같다.
    pub(crate) fn cast(
        &mut self,
        caster: Entity,
        skill: SkillId,
        at: Vec2,
        events: &mut Vec<Event>,
    ) -> Result<(), Rejection> {
        let def = self
            .effective_skill(caster, skill)
            .ok_or(Rejection::UnknownSkill)?;
        match def.aim {
            combat::Aim::Caster => return self.attack(caster, caster, skill, events),
            combat::Aim::Unit => return Err(Rejection::NeedsAim),
            combat::Aim::Point | combat::Aim::Direction => {}
        }
        self.cast_def(caster, skill, at, def, events)
    }

    /// 논타겟 기본 공격 — [`Intent::Swing`](crate::Intent::Swing). 기본 공격 스킬을 방향 조준으로 바꿔 쓴다:
    /// 날아가는 스킬이면 직선 투사체, 아니면 앞 부채꼴. 효과는 그 스킬의 것 그대로(대상 → 판정 안의 적).
    pub(crate) fn swing(
        &mut self,
        caster: Entity,
        toward: Vec2,
        events: &mut Vec<Event>,
    ) -> Result<(), Rejection> {
        let skill = self
            .unit(caster)
            .ok_or(Rejection::UnknownEntity)?
            .def
            .basic_attack
            .ok_or(Rejection::UnknownSkill)?;
        let mut def = self
            .effective_skill(caster, skill)
            .ok_or(Rejection::UnknownSkill)?;
        def.aim = combat::Aim::Direction;
        if !self.skill_projectiles.contains_key(&skill) {
            def.area = combat::Area::Cone {
                radius: def.range + SWING_REACH,
                angle: SWING_ANGLE,
            };
        } else if !matches!(def.area, combat::Area::Line { .. }) {
            def.area = combat::Area::Line {
                width: STRAIGHT_WIDTH,
            };
        }
        self.cast_def(caster, skill, toward, def, events)
    }

    /// 겨눈 스킬의 판정과 발동 — [`cast`](Self::cast)·[`swing`](Self::swing) 이 같이 쓴다. `def` 는 방향·지점 조준이다.
    fn cast_def(
        &mut self,
        caster: Entity,
        skill: SkillId,
        at: Vec2,
        def: combat::SkillDef,
        events: &mut Vec<Event>,
    ) -> Result<(), Rejection> {
        let a = self.unit(caster).ok_or(Rejection::UnknownEntity)?;
        if !a.is_alive() {
            return Err(Rejection::Dead);
        }
        if !a.is_ready(skill, self.now) {
            return Err(Rejection::OnCooldown);
        }
        if !a.has_mp(def.mp_cost) {
            return Err(Rejection::NotEnoughMp);
        }
        let origin = a.pos;
        if def.aim == combat::Aim::Point
            && origin.distance_squared(at) > def.range * def.range + 1e-4
        {
            return Err(Rejection::OutOfRange);
        }
        if a.def.class.is_some() && a.def.basic_attack != Some(skill) && !a.knows(skill) {
            return Err(Rejection::SkillNotLearned);
        }
        if a.is_stunned() {
            return Err(Rejection::Stunned);
        }
        if a.is_silenced() && a.def.basic_attack != Some(skill) {
            return Err(Rejection::Silenced);
        }
        let toward = (at - origin).normalize_or_zero();
        let dir = if toward == Vec2::ZERO {
            nexus_core::units::heading_to_dir(a.heading)
        } else {
            toward
        };
        let anchor = if def.aim == combat::Aim::Point {
            at
        } else {
            origin + dir * def.range
        };

        let now = self.now;
        let a = self.unit_mut(caster).ok_or(Rejection::UnknownEntity)?;
        a.cooldowns.insert(skill, now + def.cooldown());
        a.mp -= def.mp_cost;
        a.heading = dir_to_heading(dir);
        events.push(Event::SkillUsed {
            unit: caster,
            skill,
            at: anchor,
        });

        // 시전자에게 들어가는 효과는 곧바로
        let mut on_hit = Vec::new();
        for effect in &def.effects {
            if effect.to == combat::Affects::Caster {
                self.apply_skill_effect(caster, caster, skill, effect.kind, events);
            } else {
                on_hit.push(*effect);
            }
        }
        // 스킬샷 — 곧게 날아가 처음 닿는 적에게
        if def.aim == combat::Aim::Direction
            && let Some(speed) = self.skill_projectiles.get(&skill).copied()
        {
            let width = match def.area {
                combat::Area::Line { width } => width,
                _ => STRAIGHT_WIDTH,
            };
            self.projectiles.push(combat::Projectile {
                attacker: caster,
                target: caster,
                skill,
                effects: on_hit.iter().map(|e| e.kind).collect(),
                speed,
                pos: origin,
                prev_pos: origin,
                line: Some(combat::StraightPath {
                    dir,
                    left: def.range,
                    width,
                }),
            });
            return Ok(());
        }
        // 곧바로 판정 모양 안에 — 슬롯 순서대로 (결정적)
        let inside: Vec<Entity> = self
            .units()
            .filter(|(_, u)| {
                u.is_alive() && combat::in_area(def.area, origin, anchor, dir, def.range, u.pos)
            })
            .map(|(e, _)| e)
            .collect();
        let mut hits: Vec<(Entity, combat::EffectKind)> = Vec::new();
        for effect in &on_hit {
            let to = if effect.to == combat::Affects::Target {
                combat::Affects::Enemies
            } else {
                effect.to
            };
            for &e in &inside {
                if self.affected(to, caster, caster, e) {
                    hits.push((e, effect.kind));
                }
            }
        }
        for (e, kind) in hits {
            self.apply_skill_effect(caster, e, skill, kind, events);
        }
        Ok(())
    }

    /// 곧게 날아가는 투사체 한 tick (K2) — 이번에 지나는 길에서 가장 먼저 닿는 적대 유닛에게 들어가고 사라진다.
    /// 아무도 없으면 앞으로 가고, 사거리를 다 가면 사라진다.
    fn step_straight(
        &mut self,
        mut p: combat::Projectile,
        line: combat::StraightPath,
        dt: f32,
        events: &mut Vec<Event>,
    ) -> Option<combat::Projectile> {
        p.prev_pos = p.pos;
        let step = (p.speed * dt).min(line.left);
        let from = p.pos;
        let faction = self
            .unit(p.attacker)
            .map_or(FactionId::NONE, |u| u.def.faction);
        let mut first: Option<(f32, Entity)> = None;
        for (e, u) in self.units() {
            if e == p.attacker || !u.is_alive() || u.def.immortal || u.is_protected(self.now) {
                continue;
            }
            if self.factions.get(faction, u.def.faction) != Relation::Hostile {
                continue;
            }
            let d = u.pos - from;
            let along = d.dot(line.dir).clamp(0.0, step);
            let across = (d - line.dir * along).length();
            if across <= line.width * 0.5 + STRAIGHT_BODY && first.is_none_or(|(b, _)| along < b) {
                first = Some((along, e));
            }
        }
        if let Some((_, e)) = first {
            for kind in p.effects {
                self.apply_skill_effect(p.attacker, e, p.skill, kind, events);
            }
            return None;
        }
        p.pos = from + line.dir * step;
        let left = line.left - step;
        if left <= 1e-4 {
            return None;
        }
        p.line = Some(combat::StraightPath { left, ..line });
        Some(p)
    }

    /// 효과의 대상 필터 (K1, [`combat::Affects`]) — `e` 가 판정 모양 안의 유닛일 때.
    fn affected(&self, to: combat::Affects, attacker: Entity, target: Entity, e: Entity) -> bool {
        use combat::Affects;
        let Some(u) = self.unit(e).filter(|u| u.is_alive()) else {
            return false;
        };
        let faction = self
            .unit(attacker)
            .map_or(FactionId::NONE, |a| a.def.faction);
        let rel = self.factions.get(faction, u.def.faction);
        // 고른 대상은 조준 판정을 이미 통과했다 — 자신 조준이면 시전자다.
        let chosen = e == target && e != attacker;
        match to {
            Affects::Target => e == target,
            Affects::Caster => e == attacker,
            Affects::Enemies => {
                chosen
                    || (e != attacker
                        && rel == Relation::Hostile
                        && !u.def.immortal
                        && !u.is_protected(self.now))
            }
            Affects::Allies => chosen || (e != attacker && rel == Relation::Friendly),
            Affects::AlliesAndCaster => e == attacker || chosen || rel == Relation::Friendly,
        }
    }

    /// 스킬 효과 하나를 들어가게 한다 (K1) — 판정을 마친 뒤에. 투사체는 닿을 때 부른다.
    pub(crate) fn apply_skill_effect(
        &mut self,
        attacker: Entity,
        target: Entity,
        skill: SkillId,
        kind: combat::EffectKind,
        events: &mut Vec<Event>,
    ) {
        match kind {
            combat::EffectKind::Damage { power_per_mille } => {
                self.strike(attacker, target, skill, power_per_mille, events);
            }
            combat::EffectKind::Heal { amount } => {
                if let Some(t) = self.unit_mut(target).filter(|t| t.is_alive()) {
                    let before = t.hp;
                    t.hp = t.hp.saturating_add(amount).min(t.max_hp());
                    events.push(Event::Healed {
                        unit: target,
                        amount: t.hp - before,
                        remaining_hp: t.hp,
                    });
                }
            }
            combat::EffectKind::Buff(buff) => self.apply_buff(target, buff, Some(attacker), events),
        }
    }

    /// 피해 한 번 — 판정을 마친 뒤에 부른다. 범위 스킬이면 맞는 유닛마다 한 번씩.
    fn strike(
        &mut self,
        attacker: Entity,
        target: Entity,
        skill: SkillId,
        power_per_mille: u32,
        events: &mut Vec<Event>,
    ) {
        // 장비가 더해진 수치로 계산한다.
        let Some(attack) = self.unit(attacker).map(Unit::attack) else {
            return;
        };
        let Some(t) = self.unit_mut(target) else {
            return;
        };
        // 죽은 유닛에게는 들어가지 않는다 (같은 공격의 앞 효과로 쓰러졌을 수 있다).
        if !t.is_alive() {
            return;
        }
        // 천분율 → 배율. 전투 공식은 서버와 같은 f32 배율을 그대로 쓴다.
        let amount = combat::damage(attack, power_per_mille as f32 / 1000.0, t.defense());
        t.hp = t.hp.saturating_sub(amount);
        let remaining_hp = t.hp;
        events.push(Event::Damaged {
            attacker,
            target,
            skill,
            amount,
            remaining_hp,
        });
        if remaining_hp == 0 {
            self.kill(target, attacker, events);
        } else if t.def.ai != AiKind::Passive && t.ai.target.is_none() && !t.ai.returning {
            // 반격 — 싸우는 상대가 없을 때만 갈아탄다. 귀환 중에는 받지 않는다.
            t.ai.target = Some(attacker);
            events.push(Event::Engaged {
                unit: target,
                target: attacker,
            });
        }
        // 장비의 발동 효과 (`crate::gear`)
        self.run_procs(attacker, target, skill, events);
    }

    /// HP 가 0 이 된 유닛의 죽음 — 피해든 독이든 여기를 지난다. 죽은 쪽이 받는 보상은 `alive` 검사에 걸린다.
    fn kill(&mut self, target: Entity, killer: Entity, events: &mut Vec<Event>) {
        let now = self.now;
        let Some(t) = self.unit_mut(target) else {
            return;
        };
        t.waypoints.clear();
        t.ai = AiState::default();
        t.died_at = Some(now);
        t.buffs.clear();
        let (corpse, table, reward, bounty) = (t.pos, t.def.loot, t.def.exp_reward, t.def.bounty);
        if let Some(rule) = t.spawned_by {
            self.note_spawned_death(rule);
        }
        events.push(Event::Died {
            unit: target,
            killer,
        });
        self.drop_loot(table, corpse, events);
        self.grant_exp(killer, reward, events);
        // 처치 보상 재화 (R4) — 경험치처럼 바로 지갑으로.
        if let Some(b) = bounty
            && self.unit(killer).is_some_and(Unit::is_alive)
        {
            self.pay_in(killer, b.currency, u64::from(b.amount), events);
        }
    }

    /// 죽인 쪽에 경험치를 준다 (P3). 레벨이 오르면 **HP·MP 가 가득 찬다** — 상한이 올라가므로.
    fn grant_exp(&mut self, unit: Entity, amount: u32, events: &mut Vec<Event>) {
        if amount == 0 {
            return;
        }
        let Some(from) = self
            .unit(unit)
            .filter(|u| u.is_alive())
            .map(|u| u.progress.level())
        else {
            return;
        };
        let curve = self.exp_curve.clone();
        let Some(u) = self.unit_mut(unit) else {
            return;
        };
        let levels = u
            .progress
            .add_with(amount, |lv| exp_needed(curve.as_ref(), lv));
        let progress = u.progress;
        events.push(Event::ExperienceGained {
            unit,
            amount,
            progress,
        });
        if levels > 0 {
            self.refresh_stats(unit);
            let Some(u) = self.unit_mut(unit) else {
                return;
            };
            let full = u.max_hp();
            u.hp = full;
            u.mp = u.max_mp();
            u.mp_carry = 0;
            events.push(Event::LeveledUp {
                unit,
                from,
                level: progress.level(),
            });
        }
    }

    /// 드롭 테이블을 굴려 시체 자리에 떨어뜨린다.
    fn drop_loot(&mut self, table: Option<LootTableId>, at: Vec2, events: &mut Vec<Event>) {
        let Some(entries) = table.and_then(|id| self.loot_tables.get(&id)) else {
            return;
        };
        for (item, count) in loot::roll(entries, &mut self.rng) {
            let stack = ItemStack::new(item, count);
            let spawned = self.spawn_ground_item(at, stack);
            events.push(Event::ItemSpawned {
                item: spawned,
                stack,
                pos: at,
            });
        }
    }

    // ── 아이템 Intent ────────────────────────────────────────────────────────

    /// 살아 있는 유닛을 찾는다 — 아이템 Intent 공통 전제.
    pub(crate) fn living(&self, unit: Entity) -> Result<&Unit, Rejection> {
        let u = self.unit(unit).ok_or(Rejection::UnknownEntity)?;
        if u.is_alive() {
            Ok(u)
        } else {
            Err(Rejection::Dead)
        }
    }

    pub(crate) fn pick_up(
        &mut self,
        unit: Entity,
        item: Entity,
        events: &mut Vec<Event>,
    ) -> Result<(), Rejection> {
        let u = self.living(unit)?;
        let ground = *self.ground_item(item).ok_or(Rejection::UnknownItem)?;
        let def = *self
            .items
            .get(&ground.stack.item)
            .ok_or(Rejection::UnknownItem)?;
        if u.pos.distance_squared(ground.pos) > self.pickup_range * self.pickup_range {
            return Err(Rejection::OutOfRange);
        }
        let bag = u.inventory.bag(def.bag());
        if !bag.fits_like(ground.stack, ground.stack.count, def.stack_limit()) {
            // 일부만 줍지 않는다 — 땅의 더미가 쪼개지면 서버와 맞추기 어렵다.
            return Err(Rejection::InventoryFull);
        }

        self.despawn(item);
        let u = self.unit_mut(unit).ok_or(Rejection::UnknownEntity)?;
        u.inventory.bag_mut(def.bag()).add_like(
            ground.stack,
            ground.stack.count,
            def.stack_limit(),
        );
        events.push(Event::PickedUp {
            unit,
            item,
            stack: ground.stack,
        });
        Ok(())
    }

    /// 가방 한 칸을 통째로 발밑에 버린다.
    pub(crate) fn drop_item(
        &mut self,
        unit: Entity,
        bag: BagKind,
        slot: u16,
        events: &mut Vec<Event>,
    ) -> Result<(), Rejection> {
        let u = self.living(unit)?;
        let slot = usize::from(slot);
        let stack = u.inventory.bag(bag).get(slot).ok_or(Rejection::EmptySlot)?;
        let pos = u.pos;

        let u = self.unit_mut(unit).ok_or(Rejection::UnknownEntity)?;
        u.inventory.bag_mut(bag).put(slot, None);
        let spawned = self.spawn_ground_item(pos, stack);
        events.push(Event::ItemSpawned {
            item: spawned,
            stack,
            pos,
        });
        Ok(())
    }

    /// 소모품 가방의 `slot` 에서 하나를 쓴다. HP·MP 가 가득이어도 쓰인다 (RO 와 같다).
    ///
    /// 회복하는 쪽마다 이벤트를 낸다 — MP 만 채우는 물약은 [`Event::ManaRestored`] 만,
    /// 아무것도 채우지 않는 소모품은 [`Event::Healed`] (양 0) 를 낸다.
    pub(crate) fn use_item(
        &mut self,
        unit: Entity,
        slot: u16,
        events: &mut Vec<Event>,
    ) -> Result<(), Rejection> {
        let u = self.living(unit)?;
        let slot = usize::from(slot);
        let stack = u
            .inventory
            .consumables
            .get(slot)
            .ok_or(Rejection::EmptySlot)?;
        let def = self.items.get(&stack.item).ok_or(Rejection::UnknownItem)?;
        let buff = self.item_buffs.get(&stack.item).copied();
        let (heal, mana) = match def.kind {
            ItemKind::Consumable { heal, mana } => (heal, mana),
            // 스킬북 (R3) — 배울 수 있을 때만 사라진다.
            ItemKind::SkillBook { skill } => {
                self.learn(unit, skill, events)?;
                if let Some(u) = self.unit_mut(unit) {
                    u.inventory.consumables.take_one(slot);
                }
                return Ok(());
            }
            ItemKind::Equipment { .. } | ItemKind::Material | ItemKind::Block { .. } => {
                return Err(Rejection::NotUsable);
            }
        };

        let u = self.unit_mut(unit).ok_or(Rejection::UnknownEntity)?;
        u.inventory.consumables.take_one(slot);
        if heal > 0 || (mana == 0 && buff.is_none()) {
            let before = u.hp;
            let cap = u.max_hp();
            u.hp = u.hp.saturating_add(heal).min(cap);
            events.push(Event::Healed {
                unit,
                amount: u.hp - before,
                remaining_hp: u.hp,
            });
        }
        if mana > 0 {
            let before = u.mp;
            let cap = u.max_mp();
            u.mp = u.mp.saturating_add(mana).min(cap);
            events.push(Event::ManaRestored {
                unit,
                amount: u.mp - before,
                remaining_mp: u.mp,
            });
        }
        if let Some(buff) = buff {
            self.apply_buff(unit, buff, Some(unit), events);
        }
        Ok(())
    }

    /// 장비 가방의 `slot` 을 장착한다. 그 종류의 빈 칸이 있으면 거기에, 다 찼으면 첫 칸에 입히고
    /// 있던 장비는 **같은 가방 칸**으로 돌아온다 (맞바꿈).
    pub(crate) fn equip(
        &mut self,
        unit: Entity,
        slot: u16,
        events: &mut Vec<Event>,
    ) -> Result<(), Rejection> {
        let u = self.living(unit)?;
        let bag_slot = usize::from(slot);
        let stack = u
            .inventory
            .equipment
            .get(bag_slot)
            .ok_or(Rejection::EmptySlot)?;
        let def = self.items.get(&stack.item).ok_or(Rejection::UnknownItem)?;
        let ItemKind::Equipment { slot: place, .. } = def.kind else {
            return Err(Rejection::NotUsable);
        };
        if self
            .equip_rules
            .get(&stack.item)
            .is_some_and(|r| !r.allows(u.def.class))
        {
            return Err(Rejection::ClassRestricted);
        }

        let place = self
            .place_for(&u.inventory, place)
            .ok_or(Rejection::NoEquipSlot)?;
        let u = self.unit_mut(unit).ok_or(Rejection::UnknownEntity)?;
        let previous = u.inventory.equipped.get(&place).copied();
        u.inventory
            .set_equipped(place, Some((stack.item, stack.extra)));
        u.inventory.equipment.put(
            bag_slot,
            previous.map(|(item, extra)| ItemStack {
                item,
                count: 1,
                extra,
            }),
        );
        self.refresh_stats(unit);
        events.push(Event::EquipmentChanged { unit, slot: place });
        Ok(())
    }

    /// `place` 의 장비를 벗어 장비 가방 빈칸에 넣는다.
    pub(crate) fn unequip(
        &mut self,
        unit: Entity,
        place: EquipPos,
        events: &mut Vec<Event>,
    ) -> Result<(), Rejection> {
        let u = self.living(unit)?;
        let (item, extra) = *u
            .inventory
            .equipped
            .get(&place)
            .ok_or(Rejection::EmptySlot)?;
        if !u.inventory.equipment.has_room() {
            return Err(Rejection::InventoryFull);
        }

        let u = self.unit_mut(unit).ok_or(Rejection::UnknownEntity)?;
        u.inventory.set_equipped(place, None);
        u.inventory.equipment.add_stack(ItemStack {
            item,
            count: 1,
            extra,
        });
        self.refresh_stats(unit);
        events.push(Event::EquipmentChanged { unit, slot: place });
        Ok(())
    }

    /// 장착 장비의 수치 합을 유닛에 다시 적는다. 전투는 매번 정의를 찾지 않고 이 값을 쓴다.
    /// 장비 합계와 (직업이 있으면) 스탯 시트를 다시 계산한다 — 스폰·레벨·장착이 바뀔 때.
    /// 현재 HP·MP 는 건드리지 않는다 (상한을 넘으면 부른 쪽이 자른다).
    pub(crate) fn refresh_stats(&mut self, unit: Entity) {
        let Some(u) = self.unit(unit) else { return };
        let mut equip = EquipTotals::default();
        for (_, item) in u.inventory.worn() {
            if let Some(ItemKind::Equipment {
                attack: a,
                defense: d,
                ..
            }) = self.items.get(&item).map(|d| d.kind)
            {
                equip.attack = equip.attack.saturating_add(a);
                equip.defense = equip.defense.saturating_add(d);
            }
            for &(stat, add) in self.equip_rules.get(&item).map_or(&[][..], |r| &r.stats) {
                if equip.stats.len() <= stat {
                    equip.stats.resize(stat + 1, 0);
                }
                equip.stats[stat] = equip.stats[stat].saturating_add(add);
            }
        }
        // 강화·고유효과·인챈트 (`crate::gear`)
        let worn: Vec<_> = u
            .inventory
            .worn_gear()
            .map(|(_, item, extra)| (item, extra))
            .collect();
        let gear = self.gear_totals(&worn);
        equip.attack = equip.attack.saturating_add(gear.attack);
        equip.defense = equip.defense.saturating_add(gear.defense);
        for &(stat, add) in &gear.stats {
            if equip.stats.len() <= stat {
                equip.stats.resize(stat + 1, 0);
            }
            equip.stats[stat] = equip.stats[stat].saturating_add(add);
        }
        // 종족 보너스 — 장비가 더하는 기본 스탯과 같은 자리에 더한다 (레벨에 따라 늘지 않는다).
        if let Some(race) = u.def.race.and_then(|r| self.races.get(&r)) {
            for (stat, add) in race.stats.iter().enumerate() {
                if equip.stats.len() <= stat {
                    equip.stats.resize(stat + 1, 0);
                }
                equip.stats[stat] = equip.stats[stat].saturating_add(*add);
            }
        }
        let sheet = match (&self.stat_rules, u.def.class) {
            (Some(rules), Some(class)) => self
                .classes
                .get(&class)
                .map(|c| rules.sheet(c, u.progress.level(), &equip)),
            _ => None,
        };
        if let Some(u) = self.unit_mut(unit) {
            u.bonus_attack = equip.attack;
            u.bonus_defense = equip.defense;
            u.sheet = sheet;
            u.gear_bonus = gear.bonus;
        }
    }

    /// 소멸 시간이 지난 땅의 아이템을 치운다 — 슬롯 순서대로 (결정적).
    fn expire_ground_items(&mut self, events: &mut Vec<Event>) {
        let Some(life) = self.ground_item_lifetime else {
            return;
        };
        let now = self.now;
        let due: Vec<Entity> = self
            .ground_items()
            .filter(|(_, g)| now >= g.dropped_at + life)
            .map(|(e, _)| e)
            .collect();
        for item in due {
            self.despawn(item);
            events.push(Event::ItemDespawned { item });
        }
    }

    /// 쓰러진 유닛을 `at` 에서 일으킨다 ([`Intent::Revive`](crate::Intent::Revive)).
    ///
    /// 핸들은 그대로다(리스폰은 새 핸들) — 레벨·소지품·장비가 남는다. HP·MP 는 최대치의 천분율,
    /// 최소 1. 걷던 길·AI 상대·쿨타임·리스폰 예약은 지운다. 자리는 검사하지 않는다 —
    /// 막힌 칸이면 움직일 때 [`Event::Blocked`] 로 멈출 뿐이다 (스크립트의 책임).
    pub(crate) fn revive(
        &mut self,
        unit: Entity,
        at: Vec2,
        hp_per_mille: u32,
        exp_loss_per_mille: u32,
        protect: Duration,
        events: &mut Vec<Event>,
    ) -> Result<(), Rejection> {
        let now = self.now;
        if !at.is_finite() {
            return Err(Rejection::NoPath);
        }
        let u = self.unit_mut(unit).ok_or(Rejection::UnknownEntity)?;
        if u.is_alive() {
            return Err(Rejection::NotDead);
        }
        let ratio = u64::from(hp_per_mille.min(1000));
        let part = |max: u32| u32::try_from(u64::from(max) * ratio / 1000).unwrap_or(max);
        u.hp = part(u.max_hp()).max(1);
        u.mp = part(u.max_mp());
        u.mp_carry = 0;
        u.pos = at;
        u.prev_pos = at;
        u.home = at;
        u.waypoints.clear();
        u.body = crate::platformer::Body::default();
        u.ai = AiState::default();
        u.cooldowns.clear();
        u.died_at = None;
        u.protected_until = (!protect.is_zero()).then(|| now + protect);
        let exp_lost = u.progress.lose(exp_loss_per_mille);
        let hp = u.hp;
        events.push(Event::Revived {
            unit,
            pos: at,
            hp,
            exp_lost,
        });
        Ok(())
    }

    /// 리스폰 시각이 된 시체를 치우고 스폰 지점에 새로 세운다 — 슬롯 순서대로 (결정적).
    ///
    /// 새 유닛은 **처음 스폰과 같은 수치**(마커별 덮어쓰기가 얹힌 `UnitDef`)로 가득 찬 채 나타나고,
    /// 레벨·소지품·쿨타임은 없다. 핸들이 새로 나오므로 [`Event::Respawned`] 로 알린다.
    fn respawn_due(&mut self, events: &mut Vec<Event>) {
        let now = self.now;
        let due: Vec<(Entity, UnitDef, Vec2, f32)> = self
            .units()
            .filter(|(_, u)| {
                !u.is_alive()
                    && u.def.respawn_ms > 0
                    && u.died_at.is_some_and(|t| {
                        now >= t + Duration::from_millis(u64::from(u.def.respawn_ms))
                    })
            })
            .map(|(e, u)| (e, u.def, u.spawn_pos, u.spawn_heading))
            .collect();
        for (old, def, pos, heading) in due {
            self.despawn(old);
            let unit = self.spawn_unit(pos, heading, def);
            events.push(Event::Respawned {
                unit,
                replaces: old,
            });
        }
    }

    /// 이번 tick 의 일에 트리거를 맞춰 본다 (R1) — `step` 뒤에 부른다. 판정 순서는 `trigger` 모듈 doc.
    ///
    /// 첫 라운드는 이 tick 에 움직인 유닛(들어옴 판정) → 이벤트 순이고, 효과가 낸 이벤트는
    /// 다음 라운드에서 본다 ([`MAX_ROUNDS`] 까지).
    pub(crate) fn run_triggers(&mut self, events: &mut Vec<Event>) {
        if self.triggers.is_empty() {
            return;
        }
        let ids: Vec<TriggerId> = self.triggers.keys().copied().collect();
        let mut happenings: Vec<Happening> = self
            .units()
            .filter(|(_, u)| u.prev_pos != u.pos)
            .map(|(unit, u)| Happening::Moved {
                unit,
                from: u.prev_pos,
                to: u.pos,
            })
            .collect();
        let sight = self
            .triggers
            .values()
            .filter_map(|t| match t.on {
                crate::trigger::On::Sighted { radius, .. } => Some(radius),
                _ => None,
            })
            .fold(None, |m: Option<f32>, r| Some(m.map_or(r, |m| m.max(r))));
        if let Some(r) = sight {
            let fresh: Vec<Entity> = events
                .iter()
                .filter_map(|e| match *e {
                    Event::Spawned { unit, .. } | Event::Respawned { unit, .. } => Some(unit),
                    _ => None,
                })
                .collect();
            happenings.extend(self.sightings(r, &fresh));
        }
        let mut seen = 0;
        for _ in 0..MAX_ROUNDS {
            let end = events.len();
            for e in &events[seen..end] {
                if let Some(h) = self.happening(e, &events[..end]) {
                    happenings.push(h);
                }
                self.shared_happenings(e, &mut happenings);
            }
            seen = end;
            if happenings.is_empty() {
                break;
            }
            for happened in std::mem::take(&mut happenings) {
                for &id in &ids {
                    let Some(def) = self.triggers.get(&id) else {
                        continue;
                    };
                    let Some(subject) = happened.matches(def.on) else {
                        continue;
                    };
                    if !self.check(&def.when, subject) {
                        continue;
                    }
                    let effects = def.then.clone();
                    events.push(Event::TriggerFired {
                        trigger: id,
                        subject,
                    });
                    for effect in effects {
                        self.apply_effect(effect, subject, events);
                    }
                }
            }
        }
    }

    /// 트리거가 반응할 수 있는 이벤트면 그 일. `batch` 는 같은 tick 의 이벤트 — 쓰러진 쪽이 같은 tick 에
    /// 리스폰해 핸들이 바뀌었으면 거기서 새 유닛을 찾아 타입을 읽는다.
    fn happening(&self, event: &Event, batch: &[Event]) -> Option<Happening> {
        match *event {
            Event::Died { unit, killer } => {
                let victim = self
                    .unit(unit)
                    .or_else(|| {
                        batch.iter().find_map(|e| match *e {
                            Event::Respawned {
                                unit: new,
                                replaces,
                            } if replaces == unit => self.unit(new),
                            _ => None,
                        })
                    })
                    .map(|u| u.def.actor);
                Some(Happening::Killed { killer, victim })
            }
            Event::LeveledUp { unit, from, level } => Some(Happening::Leveled {
                unit,
                from,
                to: level,
            }),
            Event::PickedUp { unit, stack, .. } => Some(Happening::PickedUp {
                unit,
                item: stack.item,
            }),
            Event::Interacted { unit, npc } => Some(Happening::Talked {
                unit,
                actor: self.unit(npc)?.def.actor,
            }),
            Event::BlockBroken { unit, block, .. } => Some(Happening::Broke { unit, block }),
            Event::BlockPlaced { unit, block, .. } => Some(Happening::Placed { unit, block }),
            _ => None,
        }
    }

    /// 한 이벤트에서 여러 대상이 나오는 일 — 해 뜸·짐은 플레이어마다, 주고받기는 플레이어 쪽마다.
    /// 트리거만 본다.
    fn shared_happenings(&self, event: &Event, out: &mut Vec<Happening>) {
        let is_player = |e: Entity| self.unit(e).is_some_and(|u| u.def.class.is_some());
        match *event {
            Event::NightBegan | Event::DayBegan => {
                let night = matches!(event, Event::NightBegan);
                out.extend(
                    self.player_units()
                        .map(|unit| Happening::Turned { unit, night }),
                );
            }
            Event::Damaged {
                attacker, target, ..
            } => {
                for (me, other) in [(attacker, target), (target, attacker)] {
                    if me != other
                        && is_player(me)
                        && let Some(o) = self.unit(other)
                    {
                        out.push(Happening::Fought {
                            unit: me,
                            actor: o.def.actor,
                        });
                    }
                }
            }
            _ => {}
        }
    }

    /// 플레이어마다 보이는 유닛과의 거리 변화 — `On::Sighted` 트리거가 있을 때만, `max_radius` 안쪽만.
    fn sightings(&self, max_radius: f32, fresh: &[Entity]) -> Vec<Happening> {
        let mut out = Vec::new();
        let tiles = &self.tiles;
        for p in self.player_units() {
            let Some(pu) = self.unit(p).filter(|u| u.is_alive()) else {
                continue;
            };
            let eye = tiles.world_to_tile(pu.pos);
            for (other, o) in self.units() {
                if other == p || !o.is_alive() || o.def.class.is_some() {
                    continue;
                }
                let to = pu.pos.distance(o.pos);
                if to > max_radius || !tiles.can_see(eye, tiles.world_to_tile(o.pos)) {
                    continue;
                }
                // 이번 tick 에 나타난 유닛은 "멀리 있다가 들어온" 것으로 본다.
                let from = if fresh.contains(&other) || fresh.contains(&p) {
                    f32::INFINITY
                } else {
                    pu.prev_pos.distance(o.prev_pos)
                };
                out.push(Happening::Saw {
                    unit: p,
                    actor: o.def.actor,
                    from,
                    to,
                });
            }
        }
        out
    }

    /// 효과 하나를 적용한다. 바뀐 것만 이벤트로 알린다 (같은 값으로 `SetFlag` 하면 조용하다).
    pub(crate) fn apply_effect(
        &mut self,
        effect: Effect,
        subject: Entity,
        events: &mut Vec<Event>,
    ) {
        match effect {
            Effect::SetFlag { scope, flag, value } => {
                self.write_flag(scope, flag, subject, |_| value, events);
            }
            Effect::AddFlag { scope, flag, delta } => {
                self.write_flag(scope, flag, subject, |v| v.saturating_add(delta), events);
            }
            Effect::GiveItem { item, count } => {
                let Some(def) = self.items.get(&item).copied() else {
                    return;
                };
                let Some(u) = self.unit_mut(subject).filter(|_| count > 0) else {
                    return;
                };
                let stack = ItemStack::new(item, count);
                let bag = u.inventory.bag_mut(def.bag());
                if bag.fits(item, count, def.stack_limit()) {
                    bag.add(item, count, def.stack_limit());
                    events.push(Event::ItemReceived {
                        unit: subject,
                        stack,
                    });
                } else {
                    // 가방이 차도 보상을 잃지 않는다 — 발밑에 떨어뜨려 비운 뒤 줍게 한다.
                    let pos = u.pos;
                    let ground = self.spawn_ground_item(pos, stack);
                    events.push(Event::ItemSpawned {
                        item: ground,
                        stack,
                        pos,
                    });
                }
            }
            Effect::TakeItem { item, count } => {
                let Some(def) = self.items.get(&item).copied() else {
                    return;
                };
                let Some(u) = self.unit_mut(subject) else {
                    return;
                };
                let taken = u.inventory.bag_mut(def.bag()).remove(item, count);
                if taken > 0 {
                    events.push(Event::ItemTaken {
                        unit: subject,
                        item,
                        count: taken,
                    });
                }
            }
            Effect::Script(call) => events.push(Event::ScriptCalled { call, subject }),
            Effect::ApplyBuff(buff) => self.apply_buff(subject, buff, None, events),
            Effect::RemoveBuff(buff) => self.remove_buff(subject, buff, events),
            Effect::GiveExp(amount) => self.grant_exp(subject, amount, events),
            Effect::GrantSkill { skill } => {
                let _ = self.learn(subject, skill, events);
            }
            Effect::RemoveSkill { skill } => self.forget(subject, skill, events),
            Effect::StartQuest(quest) => {
                let _ = self.start_quest(subject, quest, events);
            }
            Effect::GiveLoot(table) => {
                let rolled = self
                    .loot_tables
                    .get(&table)
                    .map(|entries| loot::roll(entries, &mut self.rng))
                    .unwrap_or_default();
                for (item, count) in rolled {
                    self.apply_effect(Effect::GiveItem { item, count }, subject, events);
                }
            }
            Effect::GiveCurrency { currency, amount } => {
                self.pay_in(subject, currency, u64::from(amount), events);
            }
            Effect::TakeCurrency { currency, amount } => {
                self.pay_out(subject, currency, u64::from(amount), events);
            }
        }
    }

    fn write_flag(
        &mut self,
        scope: FlagScope,
        flag: FlagId,
        subject: Entity,
        f: impl FnOnce(i32) -> i32,
        events: &mut Vec<Event>,
    ) {
        let (flags, unit) = match scope {
            FlagScope::Character => match self.unit_mut(subject) {
                Some(u) => (&mut u.flags, Some(subject)),
                None => return,
            },
            FlagScope::World => (&mut self.world_flags, None),
            FlagScope::Instance => (&mut self.instance_flags, None),
        };
        let old = flags.get(flag);
        let value = f(old);
        if value != old {
            flags.set(flag, value);
            events.push(Event::FlagChanged {
                scope,
                unit,
                flag,
                value,
            });
        }
    }

    /// 한 tick 진행.
    pub(crate) fn step(&mut self, dt: Duration, events: &mut Vec<Event>) {
        self.now += dt;
        if let Some(clock) = &mut self.clock {
            match clock.advance(dt) {
                crate::clock::Turn::Night => events.push(Event::NightBegan),
                crate::clock::Turn::Day => events.push(Event::DayBegan),
                crate::clock::Turn::None => {}
            }
        }
        self.step_weather(events);
        self.respawn_due(events);
        self.run_spawns(events);
        self.expire_ground_items(events);
        self.run_buffs(events);
        let tick = dt;
        let dt = dt.as_secs_f32();
        self.step_projectiles(dt, events);
        self.step_gathering(events);
        let tiles = &self.tiles;
        let platformer = self.platformer;
        for (entity, unit) in self.units.iter_mut().flatten() {
            unit.prev_pos = unit.pos;
            if unit.is_alive() {
                unit.regen_mp(tick);
            }
            if let Some(cfg) = &platformer {
                step_side(cfg, tiles, *entity, unit, dt, events);
                continue;
            }
            if unit.waypoints.is_empty() || !unit.is_alive() {
                continue;
            }
            let speed = unit.move_speed();
            match advance(tiles, unit, speed * dt) {
                Step::Moving => {}
                Step::Arrived => events.push(Event::Arrived { unit: *entity }),
                Step::Blocked => events.push(Event::Blocked { unit: *entity }),
            }
        }
    }
}

/// 곡선(없으면 기본 곡선)으로 `level` 의 필요 경험치. 결과는 1 이상.
fn exp_needed(curve: Option<&Formula>, level: u32) -> u32 {
    curve.map_or_else(
        || crate::progress::exp_to_next(level),
        |f| u32::try_from(f.eval(&[i64::from(level)]).max(1)).unwrap_or(u32::MAX),
    )
}

/// 횡스크롤 유닛 하나의 tick — 중력은 시체에도 든다 (공중에서 쓰러지면 떨어진다).
fn step_side(
    cfg: &Platformer,
    tiles: &TileMap,
    entity: Entity,
    unit: &mut Unit,
    dt: f32,
    events: &mut Vec<Event>,
) {
    use crate::platformer::Outcome;
    let alive = unit.is_alive();
    if !alive || unit.is_stunned() {
        unit.waypoints.clear();
        unit.body.walk = 0;
        unit.body.climb = 0;
    }
    let goal = unit.waypoints.front().map(|w| w.x);
    let speed = if alive { unit.move_speed() } else { 0.0 };
    // 직업이 없는 유닛(몬스터·NPC)은 자기 발판을 벗어나지 않는다.
    let ledge_stop = unit.def.class.is_none();
    let outcome = crate::platformer::step(
        cfg,
        tiles,
        &mut unit.pos,
        &mut unit.heading,
        &mut unit.body,
        goal,
        speed,
        ledge_stop,
        dt,
    );
    match outcome {
        Outcome::Arrived => {
            unit.waypoints.clear();
            events.push(Event::Arrived { unit: entity });
        }
        Outcome::Blocked => {
            unit.waypoints.clear();
            events.push(Event::Blocked { unit: entity });
        }
        Outcome::Idle | Outcome::Moving => {}
    }
}

enum Step {
    Moving,
    Arrived,
    Blocked,
}

/// 유닛을 경유점을 따라 `budget` 미터만큼 움직인다.
///
/// 한 tick 에 경유점 여러 개를 지날 수 있다 — 남은 거리를 다음 구간으로 넘긴다.
/// 다른 타일로 넘어가는 구간은 **매번 규칙을 다시 확인한다.** 경로를 잡은 뒤에
/// 타일이 바뀌었을 수 있기 때문이다.
fn advance(tiles: &TileMap, unit: &mut Unit, mut budget: f32) -> Step {
    while let Some(&next) = unit.waypoints.front() {
        let here = tiles.world_to_tile(unit.pos);
        let there = tiles.world_to_tile(next);
        if here != there && !tiles.can_step(here, there) {
            unit.waypoints.clear();
            return Step::Blocked;
        }

        let delta = next - unit.pos;
        let dist = delta.length();
        if dist > ARRIVE_EPSILON {
            unit.heading = dir_to_heading(delta);
        }
        if dist <= budget + ARRIVE_EPSILON {
            unit.pos = next;
            budget = (budget - dist).max(0.0);
            unit.waypoints.pop_front();
        } else {
            unit.pos += delta / dist * budget;
            return Step::Moving;
        }
    }
    Step::Arrived
}
