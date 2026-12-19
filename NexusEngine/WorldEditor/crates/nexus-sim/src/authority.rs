//! Intent → Authority → World — 게임플레이 상태를 바꾸는 유일한 경로.
//!
//! ```text
//! 입력  →  Intent  →  [ Authority ]  →  SimWorld  →  렌더
//!                          │
//!             단계 1: LocalAuthority  (즉시 처리)
//!             단계 2: ServerAuthority (전송 + 로컬 예측)
//! ```
//!
//! 입력이 월드를 직접 고치면 서버를 붙일 때 게임플레이 코드를 전부 다시 써야 한다.
//! 호출하는 쪽은 Authority 가 로컬인지 원격인지 모른다 — 그래서 [`Authority::submit`] 은
//! 결과를 바로 돌려주지 않고, 결과는 [`Authority::tick`] 이 [`Event`] 로 알린다
//! (원격이면 응답이 몇 tick 뒤에 온다).

use std::time::Duration;

use nexus_core::{Entity, Vec2};

use crate::ai;
use crate::combat::SkillId;
use crate::item::{BagKind, EquipPos, ItemId, ItemStack};
use crate::progress::Progress;
use crate::quest::QuestId;
use crate::script::ScriptHost;
use crate::trade::{CraftId, CurrencyId, ShopId, TeleportId};
use crate::trigger::{FlagId, TriggerId};
use crate::world::SimWorld;

/// 플레이어(또는 AI)가 하려는 일. **요청일 뿐** — 받아들일지는 Authority 가 정한다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Intent {
    /// `target`(월드 m) 으로 걸어간다. 이전 이동은 취소된다.
    MoveTo { unit: Entity, target: Vec2 },
    /// 제자리에 멈춘다.
    Stop { unit: Entity },
    /// 횡스크롤 — 키보드로 걷는다. `dir` 의 부호만 본다(-1 왼쪽 · 0 멈춤 · 1 오른쪽).
    /// 방향을 바꿀 때만 내면 된다. 쿼터뷰 존이면 `NotPlatformer` 로 거절된다.
    Walk { unit: Entity, dir: i8 },
    /// 횡스크롤 — 뛴다. 땅·발판 위나 사다리에서만.
    Jump { unit: Entity },
    /// 횡스크롤 — 사다리를 오르내린다(1 위 · -1 아래 · 0 매달려 멈춤). 사다리가 없는 발판 위에서
    /// 아래면 발판에서 내려선다.
    Climb { unit: Entity, dir: i8 },
    /// `skill` 로 `target` 유닛을 공격한다. 사거리 밖이면 거절된다 —
    /// 다가가는 것은 Intent 를 내는 쪽(입력·AI)의 일이다.
    Attack {
        unit: Entity,
        target: Entity,
        skill: SkillId,
    },
    /// 땅을 겨눠 쓰는 스킬 (K2) — 지점 조준(`Aim::Point`)이면 `at` 둘레, 방향 조준(`Aim::Direction`)이면
    /// 시전자에서 `at` 쪽으로. 자신 조준(`Aim::Caster`)도 받는다(`at` 은 보지 않는다).
    /// 지점이 사거리 밖이면 거절된다 — 다가가는 것은 내는 쪽의 일.
    Cast {
        unit: Entity,
        skill: SkillId,
        at: Vec2,
    },
    /// 논타겟 기본 공격 — 대상을 고르지 않고 `toward` 쪽으로 기본 공격을 쓴다.
    /// 기본 공격이 날아가는 스킬(`projectile_speed`)이면 그쪽으로 곧게 날아가 처음 닿는 적에게,
    /// 아니면 시전자 앞 부채꼴(사거리 + 몸 반경, [`SWING_ANGLE`](crate::SWING_ANGLE)) 안의 적 모두에게.
    /// 쿨타임·MP·배움 판정은 [`Cast`](Self::Cast) 와 같다.
    Swing { unit: Entity, toward: Vec2 },
    /// `npc` 에게 장비를 강화받는다 (`crate::gear`) — 기능 `Service::Enhance`.
    Enhance {
        unit: Entity,
        npc: Entity,
        target: crate::gear::GearRef,
    },
    /// 소모품 가방 `scroll` 칸의 인챈트 주문서를 장비에 바른다 (`crate::gear`). NPC 가 필요 없다.
    Enchant {
        unit: Entity,
        scroll: u16,
        target: crate::gear::GearRef,
    },
    /// 그 칸의 채집물을 캔다 (`crate::gather`) — 손 닿는 거리에서, 다 캘 때까지 제자리에 있어야 한다.
    Gather {
        unit: Entity,
        at: crate::tilemap::TileCoord,
    },
    /// 땅의 아이템을 줍는다. 줍기 사거리 안이어야 한다 — 다가가는 것은 내는 쪽의 일.
    PickUp { unit: Entity, item: Entity },
    /// 가방 한 칸을 통째로 발밑에 버린다.
    DropItem {
        unit: Entity,
        bag: BagKind,
        slot: u16,
    },
    /// 소모품 가방의 `slot` 에서 하나를 쓴다.
    UseItem { unit: Entity, slot: u16 },
    /// 장비 가방의 `slot` 을 장착한다 (그 자리의 장비와 맞바꿈).
    Equip { unit: Entity, slot: u16 },
    /// `slot` 자리의 장비를 벗는다.
    Unequip { unit: Entity, slot: EquipPos },
    /// NPC 에게 말을 건다 (R4) — 상호작용 거리 안이어야 하고 그 NPC 에게 기능이 있어야 한다.
    /// 받아들이면 `Event::Interacted` — 기능 메뉴를 여는 것은 앱의 일이다. 다가가는 것은 내는 쪽의 일.
    Interact { unit: Entity, npc: Entity },
    /// `npc` 의 상점 `shop` 에서 `goods` 번째 물건을 `count` 개 산다 (R4).
    Buy {
        unit: Entity,
        npc: Entity,
        shop: ShopId,
        goods: u16,
        count: u32,
    },
    /// `npc` 의 상점 `shop` 에 가방 `bag` 의 `slot` 에서 `count` 개를 판다 (R4).
    Sell {
        unit: Entity,
        npc: Entity,
        shop: ShopId,
        bag: BagKind,
        slot: u16,
        count: u32,
    },
    /// `npc` 의 `index` 번째 기능을 쓴다 — 상점이 아닌 것(치료 등, R4).
    UseService {
        unit: Entity,
        npc: Entity,
        index: u16,
    },
    /// `npc` 의 제작 표 `craft` 에서 `recipe` 번째 레시피를 `times` 번 만든다 (R4-2).
    /// `npc` 가 `unit` 자신이면 **손 제작** — NPC 없이 손 제작 표(`SimWorld::set_hand_crafts`)의 것만.
    Craft {
        unit: Entity,
        npc: Entity,
        craft: CraftId,
        recipe: u16,
        times: u32,
    },
    /// `npc` 의 목적지 표 `teleport` 의 `dest` 번째로 간다 (R4-2).
    Teleport {
        unit: Entity,
        npc: Entity,
        teleport: TeleportId,
        dest: u16,
    },
    /// 가방 `bag` 의 `slot` 에서 `count` 개를 창고에 맡긴다 (R4-2) — 창고 기능이 있는 NPC 곁에서.
    Deposit {
        unit: Entity,
        npc: Entity,
        bag: BagKind,
        slot: u16,
        count: u32,
    },
    /// `npc` 에게서 퀘스트를 받는다 (R5).
    AcceptQuest {
        unit: Entity,
        npc: Entity,
        quest: QuestId,
    },
    /// `npc` 에게 퀘스트를 보고한다 — 마지막 단계까지 채웠어야 한다 (R5).
    TurnInQuest {
        unit: Entity,
        npc: Entity,
        quest: QuestId,
    },
    /// 진행 중인 퀘스트를 포기한다 (R5). 어디서나 된다.
    AbandonQuest { unit: Entity, quest: QuestId },
    /// 창고의 `slot` 에서 `count` 개를 찾는다 (R4-2).
    Withdraw {
        unit: Entity,
        npc: Entity,
        slot: u16,
        count: u32,
    },
    /// `at` 칸의 블록을 한 번 친다 — 쌓이면 부서진다 (`crate::block`). 손 닿는 거리 안이어야 한다.
    Dig {
        unit: Entity,
        at: crate::tilemap::TileCoord,
    },
    /// 소모품 가방 `slot` 의 블록 아이템 하나를 `at` 칸에 `collision` 으로 놓는다 (`crate::block`).
    Place {
        unit: Entity,
        at: crate::tilemap::TileCoord,
        slot: u16,
        collision: crate::block::Collision,
    },
    /// 스킬 조합 표 `fusion` 으로 재료 스킬을 합쳐 새 스킬을 배운다 (`crate::fusion`).
    FuseSkills {
        unit: Entity,
        fusion: crate::fusion::FusionId,
    },
    /// 쓰러진 유닛을 `at` 에서 일으킨다 — HP·MP 를 최대치의 `hp_per_mille`(천분율)만큼 채우고,
    /// 지금 레벨에서 모은 경험치의 `exp_loss_per_mille` 를 잃는다 (레벨은 내려가지 않는다).
    /// 기본 부활은 입력 쪽(플레이)이, 맞춤 부활은 액터 스크립트(`on_dead`)가 낸다.
    Revive {
        unit: Entity,
        at: Vec2,
        hp_per_mille: u32,
        exp_loss_per_mille: u32,
        /// 일어난 뒤 공격받지 않는 시간 (ms, 0 = 없음). 보호 중인 유닛은 AI 도 노리지 않는다.
        protect_ms: u32,
    },
}

impl Intent {
    /// Intent 를 낸 유닛.
    #[must_use]
    pub fn unit(&self) -> Entity {
        match *self {
            Self::MoveTo { unit, .. }
            | Self::Stop { unit }
            | Self::Walk { unit, .. }
            | Self::Jump { unit }
            | Self::Climb { unit, .. }
            | Self::Attack { unit, .. }
            | Self::Cast { unit, .. }
            | Self::Swing { unit, .. }
            | Self::Gather { unit, .. }
            | Self::Enhance { unit, .. }
            | Self::Enchant { unit, .. }
            | Self::PickUp { unit, .. }
            | Self::DropItem { unit, .. }
            | Self::UseItem { unit, .. }
            | Self::Equip { unit, .. }
            | Self::Unequip { unit, .. }
            | Self::Revive { unit, .. }
            | Self::Interact { unit, .. }
            | Self::Buy { unit, .. }
            | Self::Sell { unit, .. }
            | Self::UseService { unit, .. }
            | Self::Craft { unit, .. }
            | Self::Teleport { unit, .. }
            | Self::Deposit { unit, .. }
            | Self::Withdraw { unit, .. }
            | Self::AcceptQuest { unit, .. }
            | Self::TurnInQuest { unit, .. }
            | Self::AbandonQuest { unit, .. }
            | Self::Dig { unit, .. }
            | Self::Place { unit, .. }
            | Self::FuseSkills { unit, .. } => unit,
        }
    }
}

/// Intent 를 거절한 이유.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Rejection {
    /// 없는 유닛 (디스폰됐거나 낡은 핸들). 공격 대상이 없을 때도.
    UnknownEntity,
    /// 목적지까지 걸어서 갈 길이 없다 (벽·레벨·맵 밖).
    NoPath,
    /// 횡스크롤 존이 아니다 — 걷기·점프·사다리 Intent 는 횡스크롤 존에서만.
    NotPlatformer,
    /// 공중에서는 뛸 수 없다.
    NotOnGround,
    /// 잡을 사다리가 없다 (내려설 발판도 없다).
    NoLadder,
    /// 이동 속도가 0 인 유닛.
    Immobile,
    /// Intent 를 낸 유닛이 죽어 있다.
    Dead,
    /// 공격 대상이 이미 죽었다.
    TargetDead,
    /// 등록되지 않은 스킬.
    UnknownSkill,
    /// 스킬 쿨타임 중.
    OnCooldown,
    /// 스킬에 드는 MP 가 모자란다.
    NotEnoughMp,
    /// 대상이 스킬 사거리 밖.
    OutOfRange,
    /// 자기 자신은 대상이 될 수 없다.
    InvalidTarget,
    /// 대상이 피해를 받지 않는다 (`UnitDef::immortal`).
    Invulnerable,
    /// 우호 진영은 공격할 수 없다.
    Friendly,
    /// 없는 땅의 아이템, 또는 정의되지 않은 아이템.
    UnknownItem,
    /// 빈 칸.
    EmptySlot,
    /// 이 장신구 종류의 칸이 하나도 없다 — `rules.ron` 의 `accessory_slots` 에 없는 종류.
    NoEquipSlot,
    /// 가방에 다 들어가지 않는다. 일부만 줍지 않는다.
    InventoryFull,
    /// 그 방식으로 쓸 수 없는 아이템 (장비를 "사용" 등).
    NotUsable,
    /// 살아 있는 유닛은 부활할 수 없다.
    NotDead,
    /// 이 직업은 입을 수 없는 장비 (R2).
    ClassRestricted,
    /// 배우지 않은 스킬 — 직업이 있는 유닛은 배운 스킬과 기본 공격만 쓴다 (R3).
    SkillNotLearned,
    /// 기절 중이라 스킬을 쓸 수 없다 (R2b).
    Stunned,
    /// 침묵 중이라 기본 공격 말고는 쓸 수 없다 (R2b).
    Silenced,
    /// 이미 가진 스킬 (K1 — 스킬 레벨이 없으므로 두 번 배울 수 없다).
    SkillKnown,
    /// 지점·방향을 겨눠야 하는 스킬을 유닛 대상으로 썼다 (K1) — `Intent::Cast`(K2)로 쓴다.
    /// 거꾸로 유닛을 골라야 하는 스킬을 `Cast` 로 써도 이것이다.
    NeedsAim,
    /// 배울 수 없는 스킬 — 직업이 맞지 않거나 습득 조건이 맞지 않는다 (R3).
    SkillRequirement,
    /// 그 NPC 에게 그런 기능이 없다 (기능이 없는 유닛에게 말 걸기 포함, R4).
    NoService,
    /// 재화가 모자란다 (R4).
    NotEnoughCurrency,
    /// 그 상점이 사지 않는 아이템 — 값이 없거나 상점이 사들이지 않는다 (R4).
    NotSellable,
    /// 제작 재료가 모자란다 (R4-2).
    MissingMaterials,
    /// 조건이 맞지 않는다 — 레시피의 `requires` 등 (R4-2).
    RequirementNotMet,
    /// 받을 수 없는 퀘스트 — 없거나, 진행 중이거나, 다시 받을 수 없거나, 조건이 맞지 않는다 (R5).
    QuestUnavailable,
    /// 아직 보고할 수 없다 — 진행 중이 아니거나 목표를 다 채우지 않았다 (R5).
    QuestNotReady,
    /// 부술 수 없는 칸 — 빈 칸·발판·기반암.
    NotBreakable,
    /// 몬스터는 플레이어가 놓은 칸만 부순다.
    NotBuilt,
    /// 칸이 차 있거나, 그 자리에 몸이 걸친 유닛이 있다.
    Occupied,
    /// 조합 재료 스킬을 다 갖고 있지 않다.
    MissingSkills,
    /// 채집물이 아닌 칸 (`crate::gather`).
    NotGatherable,
    /// 다 캐서 시든 채집물 — 다시 자랄 때까지.
    Depleted,
    /// 이 채집물을 캐는 데 필요한 도구가 없다 (`GatherDef::tool`).
    NeedTool(crate::item::ItemId),
    /// 더 강화할 수 없다 — 강화 표의 마지막 단계 (`crate::gear`).
    MaxEnhance,
    /// 그 장비 자리에는 바를 수 없는 인챈트.
    NotEnchantable,
}

/// tick 동안 일어난 일.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// 최종 목적지에 도착했다.
    Arrived { unit: Entity },
    /// 이동 도중 길이 막혀 멈췄다 (경로를 잡은 뒤 타일이 바뀜).
    Blocked { unit: Entity },
    /// Intent 가 거절됐다. 상태는 바뀌지 않았다.
    Rejected { intent: Intent, reason: Rejection },
    /// 버프가 걸렸다 — 이미 걸려 있었으면 시간을 다시 잰 것이다 (R2b).
    BuffApplied {
        unit: Entity,
        buff: crate::buff::BuffId,
    },
    /// 버프가 끝났거나 풀렸다 (R2b). 죽어서 사라질 때는 내지 않는다.
    BuffEnded {
        unit: Entity,
        buff: crate::buff::BuffId,
    },
    /// 주기 효과 — 음수면 피해, 양수면 회복 (R2b).
    BuffTicked {
        unit: Entity,
        buff: crate::buff::BuffId,
        hp_delta: i32,
        remaining_hp: u32,
    },
    /// 효과가 스크립트를 불렀다 (T5) — 호스트가 다음 tick 에 돌린다.
    ScriptCalled {
        call: crate::script::ScriptCallId,
        subject: Entity,
    },
    /// 공격이 맞았다.
    Damaged {
        attacker: Entity,
        target: Entity,
        skill: SkillId,
        amount: u32,
        remaining_hp: u32,
    },
    /// 스킬이 발동했다 — 쿨타임·MP 를 치르고 효과가 나가기 직전 (서버의 "주문 발동" 알림 자리).
    /// `at` 은 그 스킬이 겨눈 곳: 대상 스킬이면 대상 위치, 지점 스킬이면 그 땅, 방향 스킬이면 사거리 끝.
    /// 판정 결과(맞음·빗나감)는 따로 `Damaged`·`Healed` 로 온다. 화면은 이것으로 시전 이펙트를 띄운다.
    SkillUsed {
        unit: Entity,
        skill: SkillId,
        at: Vec2,
    },
    /// 유닛이 죽었다. 월드에는 시체로 남는다 — 치울지는 스폰한 쪽이 정한다.
    Died { unit: Entity, killer: Entity },
    /// 죽은 유닛이 리스폰했다 (`UnitDef::respawn_ms`). 시체(`replaces`)는 치워져 핸들이 무효이고,
    /// 스폰 지점에 **새 핸들**(`unit`)로 가득 찬 채 나타났다 — 이름·스크립트를 붙여 둔 쪽은 옮겨야 한다.
    Respawned { unit: Entity, replaces: Entity },
    /// AI 가 싸울 상대를 정했다 (먼저 발견했거나 반격).
    Engaged { unit: Entity, target: Entity },
    /// AI 가 추격 한계를 넘어 포기하고 스폰 지점으로 돌아간다.
    Evading { unit: Entity },
    /// 땅에 아이템이 생겼다 (몬스터 드롭 또는 버리기).
    ItemSpawned {
        item: Entity,
        stack: ItemStack,
        pos: Vec2,
    },
    /// 땅의 아이템이 소멸 시간이 지나 사라졌다. `item` 핸들은 이제 무효다.
    ItemDespawned { item: Entity },
    /// 땅의 아이템을 주웠다. `item` 핸들은 이제 무효다.
    PickedUp {
        unit: Entity,
        item: Entity,
        stack: ItemStack,
    },
    /// 소모품으로 HP 가 올랐다. `amount` 는 실제로 오른 양 (가득이면 0).
    Healed {
        unit: Entity,
        amount: u32,
        remaining_hp: u32,
    },
    /// 소모품으로 MP 가 올랐다. `amount` 는 실제로 오른 양 (가득이면 0).
    ManaRestored {
        unit: Entity,
        amount: u32,
        remaining_mp: u32,
    },
    /// 장착 상태가 바뀌었다. 공격력·방어력이 달라졌을 수 있다.
    EquipmentChanged { unit: Entity, slot: EquipPos },
    /// 경험치를 얻었다 (P3). `progress` 는 더한 뒤의 상태다.
    ExperienceGained {
        unit: Entity,
        amount: u32,
        progress: Progress,
    },
    /// 레벨이 올랐다 — HP·MP 가 가득 찬다. 한 번에 여러 레벨이 오르면 `from` 이 `level - 1` 보다 작다.
    LeveledUp { unit: Entity, from: u32, level: u32 },
    /// 스킬을 배웠다 (R3).
    SkillLearned { unit: Entity, skill: SkillId },
    /// 스킬을 잊었다 (R3).
    SkillForgotten { unit: Entity, skill: SkillId },
    /// NPC 에게 말을 걸었다 (R4) — 앱이 그 NPC 의 기능 메뉴를 연다.
    Interacted { unit: Entity, npc: Entity },
    /// 지갑이 바뀌었다 (R4). `total` 은 바뀐 뒤의 금액.
    CurrencyChanged {
        unit: Entity,
        currency: CurrencyId,
        delta: i64,
        total: u64,
    },
    /// 상점에서 샀다 (R4).
    Bought {
        unit: Entity,
        item: ItemId,
        count: u32,
    },
    /// 상점에 팔았다 (R4).
    Sold {
        unit: Entity,
        item: ItemId,
        count: u32,
    },
    /// 만들었다 (R4-2).
    Crafted {
        unit: Entity,
        item: ItemId,
        count: u32,
    },
    /// 같은 존 안에서 순간이동했다 (R4-2).
    Teleported { unit: Entity, pos: Vec2 },
    /// 다른 레벨로 가는 텔레포트 (R4-2) — 비용은 받았고, 레벨을 열어 `pos` 에 세우는 것은 앱의 일.
    Traveled {
        unit: Entity,
        travel: u32,
        pos: Vec2,
    },
    /// 포털에 들어왔지만 입장 조건이 맞지 않았다 (R6). `portal` 은 놓은 순서.
    PortalBlocked { unit: Entity, portal: u16 },
    /// 해가 졌다 — 월드 시계가 밤으로 넘어갔다 (서버 `WorldEventId::NightBegin` 자리).
    NightBegan,
    /// 해가 떴다 (서버 `WorldEventId::DayBegin` 자리).
    DayBegan,
    /// 클리어 목표 하나가 늘었다 (R6-2) — 세는 목표만. `count` 는 늘어난 뒤의 수.
    ClearProgressed { objective: u16, count: u32 },
    /// 지금 존의 클리어 목표를 다 채웠다 (R6-2) — 보상을 적용했다. 존마다 한 번.
    DungeonCleared,
    /// 창고에 맡겼다 (R4-2).
    Deposited {
        unit: Entity,
        item: ItemId,
        count: u32,
    },
    /// 퀘스트를 받았다 (R5).
    QuestAccepted { unit: Entity, quest: QuestId },
    /// 목표 하나가 늘었다 (R5) — 세는 목표만. `count` 는 늘어난 뒤의 수.
    QuestProgressed {
        unit: Entity,
        quest: QuestId,
        objective: u16,
        count: u32,
    },
    /// 단계 하나를 채웠다 (R5) — 그 단계의 효과를 적용했다.
    QuestStageDone {
        unit: Entity,
        quest: QuestId,
        stage: u16,
    },
    /// 마지막 단계까지 채웠다 — 보고만 남았다 (R5).
    QuestReady { unit: Entity, quest: QuestId },
    /// 퀘스트를 끝냈다 — 보상을 적용했다 (R5).
    QuestCompleted { unit: Entity, quest: QuestId },
    /// 퀘스트를 포기했다 (R5).
    QuestAbandoned { unit: Entity, quest: QuestId },
    /// 창고에서 찾았다 (R4-2).
    Withdrew {
        unit: Entity,
        item: ItemId,
        count: u32,
    },
    /// 트리거가 일어났다 (R1) — 조건이 맞아 효과를 적용했다. `subject` 는 대상 유닛.
    TriggerFired { trigger: TriggerId, subject: Entity },
    /// 진행 플래그가 바뀌었다 (R1). `unit` 은 캐릭터 플래그일 때만 있다.
    FlagChanged {
        scope: crate::FlagScope,
        unit: Option<Entity>,
        flag: FlagId,
        value: i32,
    },
    /// 트리거 효과로 아이템을 받았다 (R1). 가방에 다 들어가지 않은 것은 `ItemSpawned` 로 발밑에 떨어졌다.
    ItemReceived { unit: Entity, stack: ItemStack },
    /// 트리거 효과로 아이템을 내주었다 (R1). `count` 는 실제로 뺀 개수.
    ItemTaken {
        unit: Entity,
        item: ItemId,
        count: u32,
    },
    /// 블록을 쳤지만 아직 부서지지 않았다.
    TileDamaged {
        unit: Entity,
        at: crate::tilemap::TileCoord,
        hits: u32,
        needed: u32,
    },
    /// 블록이 부서졌다 — 칸은 빈 칸이 됐다.
    BlockBroken {
        unit: Entity,
        at: crate::tilemap::TileCoord,
        block: crate::block::BlockId,
    },
    /// 블록을 놓았다.
    BlockPlaced {
        unit: Entity,
        at: crate::tilemap::TileCoord,
        block: crate::block::BlockId,
    },
    /// 채집을 시작했다 (`crate::gather`) — 제자리에서 `time_ms` 를 채우면 `Gathered`.
    GatherStarted {
        unit: Entity,
        at: crate::tilemap::TileCoord,
        block: crate::block::BlockId,
    },
    /// 움직이거나 쓰러져 채집을 그만뒀다.
    GatherInterrupted { unit: Entity },
    /// 다 캤다 — 얻은 것은 뒤따르는 `GatherGot`.
    Gathered {
        unit: Entity,
        at: crate::tilemap::TileCoord,
        block: crate::block::BlockId,
    },
    /// 강화했다 (`crate::gear`) — 결과와 그 뒤의 강화 수치 (부서졌으면 0).
    Enhanced {
        unit: Entity,
        item: crate::item::ItemId,
        level: u8,
        outcome: crate::gear::EnhanceOutcome,
    },
    /// 인챈트를 발랐다.
    Enchanted {
        unit: Entity,
        item: crate::item::ItemId,
        enchant: crate::item::EnchantId,
    },
    /// 장비의 발동 효과가 터졌다 — `target` 에게 (자신일 수도).
    GearProc {
        unit: Entity,
        item: crate::item::ItemId,
        target: Entity,
    },
    /// 채집으로 얻었다 (가방에, 가득 차면 발밑에).
    GatherGot {
        unit: Entity,
        item: crate::item::ItemId,
        count: u32,
    },
    /// 날씨가 바뀌었다 (`crate::weather`).
    WeatherChanged { weather: crate::weather::WeatherId },
    /// 스폰 규칙이 유닛을 세웠다 (`crate::spawn`) — 이름·그림을 붙이는 것은 앱의 일.
    Spawned {
        unit: Entity,
        rule: crate::spawn::SpawnRuleId,
    },
    /// 스폰 규칙이 세운 유닛의 시체를 치웠다. `unit` 핸들은 이제 무효다.
    Despawned { unit: Entity },
    /// 특성을 처음 얻었다 — 숨은 특성이 드러나는 순간 (`crate::traits`).
    TraitDiscovered {
        unit: Entity,
        id: crate::traits::TraitId,
    },
    /// 특성 레벨이 올랐다.
    TraitLeveled {
        unit: Entity,
        id: crate::traits::TraitId,
        level: u32,
    },
    /// 스킬을 조합했다 — 새 스킬을 배웠다 (`crate::fusion`).
    SkillsFused {
        unit: Entity,
        fusion: crate::fusion::FusionId,
        skill: SkillId,
    },
    /// 생존 모드 — 버티기 전에 플레이어가 쓰러졌다 (`crate::dungeon`). 존마다 한 번.
    SurvivalFailed,
    /// 생존 모드 — 끝까지 버텼다. 보상을 적용했고 `Condition::Cleared` 가 참이 된다.
    SurvivalCleared,
    /// 쓰러진 유닛이 일어났다 (`Intent::Revive`). 핸들은 그대로다 — 리스폰과 다르다.
    Revived {
        unit: Entity,
        pos: Vec2,
        hp: u32,
        exp_lost: u32,
    },
}

/// 게임플레이 상태의 권한자.
pub trait Authority {
    /// Intent 를 낸다. **다음 [`tick`](Self::tick) 에서** 처리된다.
    fn submit(&mut self, intent: Intent);

    /// 시뮬레이션을 한 tick 진행하고 그동안의 이벤트를 돌려준다.
    fn tick(&mut self, dt: Duration) -> Vec<Event>;

    /// 렌더·UI 가 읽는 현재 상태.
    fn world(&self) -> &SimWorld;
}

/// 오프라인 권한자 — Intent 를 그 자리에서 받아들인다.
#[derive(Debug)]
pub struct LocalAuthority {
    world: SimWorld,
    pending: Vec<Intent>,
    ticks: u64,
    /// 액터 스크립트 (P2). 없으면 스크립트 단계를 건너뛴다.
    scripts: Option<Box<dyn ScriptHost>>,
    /// 이전 tick 의 이벤트 — 스크립트 훅(피격·사망 등)의 재료.
    last_events: Vec<Event>,
}

impl LocalAuthority {
    #[must_use]
    pub fn new(world: SimWorld) -> Self {
        Self {
            world,
            pending: Vec::new(),
            ticks: 0,
            scripts: None,
            last_events: Vec::new(),
        }
    }

    /// 설정용 접근 — 존을 읽어 유닛을 스폰하거나 타일을 반영할 때.
    /// 게임플레이 중 상태 변경에는 쓰지 말고 [`submit`](Authority::submit) 을 쓸 것.
    pub fn world_mut(&mut self) -> &mut SimWorld {
        &mut self.world
    }

    /// 액터 스크립트 호스트를 붙인다 — 설정 작업이다 (스폰과 같은 때).
    pub fn set_script_host(&mut self, host: Box<dyn ScriptHost>) {
        self.scripts = Some(host);
    }

    /// 붙인 스크립트 호스트 — 호출한 쪽이 로그·오류를 꺼내 갈 때.
    pub fn script_host_mut(&mut self) -> Option<&mut (dyn ScriptHost + 'static)> {
        self.scripts.as_deref_mut()
    }

    /// 지금까지 진행한 tick 수.
    #[must_use]
    pub fn ticks(&self) -> u64 {
        self.ticks
    }
}

impl Authority for LocalAuthority {
    fn submit(&mut self, intent: Intent) {
        self.pending.push(intent);
    }

    fn tick(&mut self, dt: Duration) -> Vec<Event> {
        let mut events = Vec::new();
        // 낸 순서대로 처리한다 — 같은 유닛에 두 번 내면 나중 것이 이긴다.
        for intent in std::mem::take(&mut self.pending) {
            if let Err(reason) = apply(&mut self.world, intent, &mut events) {
                events.push(Event::Rejected { intent, reason });
            }
        }
        // AI 는 플레이어 Intent 가 반영된 상태를 보고 판단한다. 같은 규칙으로 판정받지만,
        // 거절은 호출한 쪽에 알리지 않는다 (호출한 쪽이 낸 Intent 가 아니므로).
        for intent in ai::think(&mut self.world, &mut events) {
            if let Err(reason) = apply(&mut self.world, intent, &mut events) {
                ai::on_rejected(&mut self.world, intent, reason);
            }
        }
        // 스크립트는 AI 뒤에 돈다 — 같은 유닛이면 나중 Intent 가 이기므로 AI 의 결정을 덮을 수 있다.
        // 거절은 AI 처럼 알리지 않는다.
        if let Some(host) = self.scripts.as_mut() {
            let mut intents = Vec::new();
            host.run(&self.world, dt, &self.last_events, &mut intents);
            for intent in intents {
                let _ = apply(&mut self.world, intent, &mut events);
            }
        }
        self.world.step(dt, &mut events);
        // 트리거는 맨 끝 — 이번 tick 에 일어난 일이 전부 모인 뒤에 본다 (R1). 이동은 step 이
        // 위치를 바꾼 뒤라야 "들어왔다" 를 판정할 수 있다.
        self.world.run_triggers(&mut events);
        // 퀘스트 목표도 같은 tick 끝의 같은 이벤트로 센다 (R5).
        self.world.run_quests(&mut events);
        // 던전 클리어도 같은 이벤트로 센다 — 포털보다 먼저라야 깬 그 tick 에 나가는 문이 열린다 (R6-2).
        self.world.run_clear(&mut events);
        self.world.run_survival(&mut events);
        // 특성은 이번 tick 의 일이 다 모인 뒤 — 트리거 효과로 받은 아이템·제작도 센다.
        self.world.run_traits(&mut events);
        // 포털은 맨 마지막 — 포털 자리의 도달 목표를 먼저 센 뒤에 넘긴다 (R6).
        self.world.run_portals(&mut events);
        self.ticks += 1;
        if self.scripts.is_some() {
            self.last_events.clone_from(&events);
        }
        events
    }

    fn world(&self) -> &SimWorld {
        &self.world
    }
}

/// Intent 하나를 월드 규칙으로 판정·적용한다.
fn apply(world: &mut SimWorld, intent: Intent, events: &mut Vec<Event>) -> Result<(), Rejection> {
    match intent {
        Intent::MoveTo { unit, target } => world.plan_move(unit, target),
        Intent::Stop { unit } => world.stop(unit),
        Intent::Walk { unit, dir } => world.walk(unit, dir),
        Intent::Jump { unit } => world.jump(unit),
        Intent::Climb { unit, dir } => world.climb(unit, dir),
        Intent::Attack {
            unit,
            target,
            skill,
        } => world.attack(unit, target, skill, events),
        Intent::Cast { unit, skill, at } => world.cast(unit, skill, at, events),
        Intent::Swing { unit, toward } => world.swing(unit, toward, events),
        Intent::Gather { unit, at } => world.gather(unit, at, events),
        Intent::Enhance { unit, npc, target } => world.enhance(unit, npc, target, events),
        Intent::Enchant {
            unit,
            scroll,
            target,
        } => world.enchant(unit, scroll, target, events),
        Intent::PickUp { unit, item } => world.pick_up(unit, item, events),
        Intent::DropItem { unit, bag, slot } => world.drop_item(unit, bag, slot, events),
        Intent::UseItem { unit, slot } => world.use_item(unit, slot, events),
        Intent::Equip { unit, slot } => world.equip(unit, slot, events),
        Intent::Unequip { unit, slot } => world.unequip(unit, slot, events),
        Intent::Interact { unit, npc } => world.interact(unit, npc, events),
        Intent::Buy {
            unit,
            npc,
            shop,
            goods,
            count,
        } => world.buy(unit, npc, shop, goods, count, events),
        Intent::Sell {
            unit,
            npc,
            shop,
            bag,
            slot,
            count,
        } => world.sell(unit, npc, shop, bag, slot, count, events),
        Intent::UseService { unit, npc, index } => world.use_service(unit, npc, index, events),
        Intent::Craft {
            unit,
            npc,
            craft,
            recipe,
            times,
        } => world.craft(unit, npc, craft, recipe, times, events),
        Intent::Teleport {
            unit,
            npc,
            teleport,
            dest,
        } => world.teleport(unit, npc, teleport, dest, events),
        Intent::Deposit {
            unit,
            npc,
            bag,
            slot,
            count,
        } => world.deposit(unit, npc, bag, slot, count, events),
        Intent::Withdraw {
            unit,
            npc,
            slot,
            count,
        } => world.withdraw(unit, npc, slot, count, events),
        Intent::AcceptQuest { unit, npc, quest } => world.accept_quest(unit, npc, quest, events),
        Intent::TurnInQuest { unit, npc, quest } => world.turn_in_quest(unit, npc, quest, events),
        Intent::AbandonQuest { unit, quest } => world.abandon_quest(unit, quest, events),
        Intent::Dig { unit, at } => world.dig(unit, at, events),
        Intent::Place {
            unit,
            at,
            slot,
            collision,
        } => world.place(unit, at, slot, collision, events),
        Intent::FuseSkills { unit, fusion } => world.fuse_skills(unit, fusion, events),
        Intent::Revive {
            unit,
            at,
            hp_per_mille,
            exp_loss_per_mille,
            protect_ms,
        } => world.revive(
            unit,
            at,
            hp_per_mille,
            exp_loss_per_mille,
            Duration::from_millis(u64::from(protect_ms)),
            events,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Tile, TileCoord, TileMap, UnitDef};

    /// 서버 ZoneActor 와 같은 50ms.
    const DT: Duration = Duration::from_millis(50);
    const SPEED: f32 = 2.0;

    fn flat(w: u32, h: u32) -> TileMap {
        TileMap::new(w, h, 1.0, Vec2::ZERO, Tile::default())
    }

    fn wall() -> Tile {
        Tile {
            walkable: false,
            ..Tile::default()
        }
    }

    fn setup(map: TileMap, at: Vec2) -> (LocalAuthority, Entity) {
        let mut auth = LocalAuthority::new(SimWorld::new(map));
        let unit = auth.world_mut().spawn_unit(
            at,
            0.0,
            UnitDef {
                move_speed: SPEED,
                ..UnitDef::default()
            },
        );
        (auth, unit)
    }

    fn pos(auth: &LocalAuthority, unit: Entity) -> Vec2 {
        auth.world().unit(unit).unwrap().pos()
    }

    /// 도착하거나 막힐 때까지 돌리고, 매 tick 위치를 모은다.
    fn run(auth: &mut LocalAuthority, unit: Entity, max_ticks: u32) -> (Vec<Vec2>, Vec<Event>) {
        let mut trail = vec![pos(auth, unit)];
        let mut all = Vec::new();
        for _ in 0..max_ticks {
            let events = auth.tick(DT);
            trail.push(pos(auth, unit));
            let done = events
                .iter()
                .any(|e| matches!(e, Event::Arrived { .. } | Event::Blocked { .. }));
            all.extend(events);
            if done {
                break;
            }
        }
        (trail, all)
    }

    // ── 기본 이동 ────────────────────────────────────────────────────────────

    #[test]
    fn intent_is_applied_on_tick_not_on_submit() {
        let (mut auth, unit) = setup(flat(10, 10), Vec2::new(0.5, 0.5));
        auth.submit(Intent::MoveTo {
            unit,
            target: Vec2::new(8.5, 0.5),
        });
        assert!(
            !auth.world().unit(unit).unwrap().is_moving(),
            "submit 만으로 상태가 바뀌었다"
        );
        auth.tick(DT);
        assert!(auth.world().unit(unit).unwrap().is_moving());
    }

    #[test]
    fn moves_at_def_speed_and_arrives_exactly() {
        let (mut auth, unit) = setup(flat(10, 10), Vec2::new(0.5, 0.5));
        let target = Vec2::new(8.3, 0.7);
        auth.submit(Intent::MoveTo { unit, target });

        let (trail, events) = run(&mut auth, unit, 200);
        let per_tick = SPEED * DT.as_secs_f32();
        for w in trail.windows(2) {
            assert!(
                w[0].distance(w[1]) <= per_tick + 1e-4,
                "한 tick 에 속도보다 멀리 갔다: {w:?}"
            );
        }
        assert_eq!(*trail.last().unwrap(), target, "목적지에 정확히 서야 한다");
        let arrivals = events
            .iter()
            .filter(|e| **e == Event::Arrived { unit })
            .count();
        assert_eq!(arrivals, 1);
        assert!(!auth.world().unit(unit).unwrap().is_moving());
    }

    #[test]
    fn heading_follows_movement() {
        let (mut auth, unit) = setup(flat(10, 10), Vec2::new(5.5, 5.5));
        auth.submit(Intent::MoveTo {
            unit,
            target: Vec2::new(5.5, 9.5),
        });
        auth.tick(DT);
        let heading = auth.world().unit(unit).unwrap().heading();
        assert!(
            (heading - std::f32::consts::FRAC_PI_2).abs() < 1e-4,
            "북쪽(+Y)으로 가면 π/2: {heading}"
        );
    }

    #[test]
    fn large_dt_crosses_several_waypoints_without_overshoot() {
        let (mut auth, unit) = setup(flat(10, 10), Vec2::new(0.5, 0.5));
        let target = Vec2::new(6.5, 6.5);
        auth.submit(Intent::MoveTo { unit, target });
        // 창 최소화 복귀처럼 긴 dt 가 한 번에 와도 목적지를 지나치지 않는다.
        let events = auth.tick(Duration::from_secs(60));
        assert_eq!(pos(&auth, unit), target);
        assert!(events.contains(&Event::Arrived { unit }));
    }

    #[test]
    fn prev_pos_tracks_last_tick_for_interpolation() {
        let (mut auth, unit) = setup(flat(10, 10), Vec2::new(0.5, 0.5));
        auth.submit(Intent::MoveTo {
            unit,
            target: Vec2::new(9.5, 0.5),
        });
        auth.tick(DT);
        let before = pos(&auth, unit);
        auth.tick(DT);
        let u = auth.world().unit(unit).unwrap();
        assert_eq!(u.prev_pos(), before);
        assert_ne!(u.pos(), before);

        // 멈춘 유닛은 prev == pos 여야 보간이 떨리지 않는다.
        auth.submit(Intent::Stop { unit });
        auth.tick(DT);
        auth.tick(DT);
        let u = auth.world().unit(unit).unwrap();
        assert_eq!(u.prev_pos(), u.pos());
    }

    #[test]
    fn later_intent_replaces_earlier_path() {
        let (mut auth, unit) = setup(flat(10, 10), Vec2::new(5.5, 5.5));
        auth.submit(Intent::MoveTo {
            unit,
            target: Vec2::new(9.5, 5.5),
        });
        auth.submit(Intent::MoveTo {
            unit,
            target: Vec2::new(1.5, 5.5),
        });
        let (trail, _) = run(&mut auth, unit, 200);
        assert_eq!(*trail.last().unwrap(), Vec2::new(1.5, 5.5));
        assert!(
            trail.iter().all(|p| p.x <= 5.5 + 1e-4),
            "동쪽으로 간 적이 있다"
        );
    }

    #[test]
    fn stop_halts_in_place() {
        let (mut auth, unit) = setup(flat(10, 10), Vec2::new(0.5, 0.5));
        auth.submit(Intent::MoveTo {
            unit,
            target: Vec2::new(9.5, 0.5),
        });
        auth.tick(DT);
        auth.submit(Intent::Stop { unit });
        auth.tick(DT);
        let stopped = pos(&auth, unit);
        let events = auth.tick(DT);
        assert_eq!(pos(&auth, unit), stopped);
        assert!(
            events.is_empty(),
            "멈춘 뒤 도착 이벤트가 나왔다: {events:?}"
        );
    }

    // ── 타일 규칙 ────────────────────────────────────────────────────────────

    /// 궤적의 모든 연속 위치가 타일 규칙을 지켰는지 — 같은 칸이거나 한 걸음 가능한 이웃.
    fn assert_legal(map: &TileMap, trail: &[Vec2]) {
        for w in trail.windows(2) {
            let (a, b) = (map.world_to_tile(w[0]), map.world_to_tile(w[1]));
            assert!(
                map.get(b).is_some_and(|t| t.walkable),
                "못 걷는 칸 {b:?} 에 들어갔다"
            );
            assert!(a == b || map.can_step(a, b), "{a:?} → {b:?} 는 불법 걸음");
        }
    }

    #[test]
    fn walks_around_a_wall() {
        let mut map = flat(10, 10);
        for y in 0..8 {
            map.set(TileCoord::new(5, y), wall());
        }
        let (mut auth, unit) = setup(map.clone(), Vec2::new(1.5, 1.5));
        let target = Vec2::new(8.5, 1.5);
        auth.submit(Intent::MoveTo { unit, target });

        let (trail, _) = run(&mut auth, unit, 400);
        assert_eq!(*trail.last().unwrap(), target);
        assert_legal(&map, &trail);
        assert!(
            trail.iter().any(|p| p.y >= 8.0),
            "벽 끝(y=8)을 돌아가야 한다"
        );
    }

    #[test]
    fn climbs_to_high_ground_only_by_ramp() {
        // 동쪽 절반이 레벨 1, 경사로는 (5, 7) 한 칸.
        let mut map = flat(10, 10);
        for y in 0..10 {
            for x in 5..10 {
                map.set(
                    TileCoord::new(x, y),
                    Tile {
                        walkable: true,
                        level: 1,
                        ramp: x == 5 && y == 7,
                        ..Tile::default()
                    },
                );
            }
        }
        let (mut auth, unit) = setup(map.clone(), Vec2::new(1.5, 1.5));
        let target = Vec2::new(8.5, 1.5);
        auth.submit(Intent::MoveTo { unit, target });

        let (trail, _) = run(&mut auth, unit, 400);
        assert_eq!(*trail.last().unwrap(), target);
        assert_legal(&map, &trail);
        assert!(
            trail
                .iter()
                .any(|p| map.world_to_tile(*p) == TileCoord::new(5, 7)),
            "경사로를 지나지 않았다"
        );
    }

    #[test]
    fn unreachable_target_is_rejected_and_unit_stays() {
        let mut map = flat(10, 10);
        for y in 0..10 {
            map.set(TileCoord::new(5, y), wall());
        }
        let start = Vec2::new(1.5, 1.5);
        let (mut auth, unit) = setup(map, start);
        let intent = Intent::MoveTo {
            unit,
            target: Vec2::new(8.5, 1.5),
        };
        auth.submit(intent);
        let events = auth.tick(DT);
        assert_eq!(
            events,
            vec![Event::Rejected {
                intent,
                reason: Rejection::NoPath
            }]
        );
        assert_eq!(pos(&auth, unit), start);
    }

    #[test]
    fn target_off_the_map_is_rejected() {
        let (mut auth, unit) = setup(flat(10, 10), Vec2::new(1.5, 1.5));
        auth.submit(Intent::MoveTo {
            unit,
            target: Vec2::new(-30.0, 4.0),
        });
        let events = auth.tick(DT);
        assert!(matches!(
            events[..],
            [Event::Rejected {
                reason: Rejection::NoPath,
                ..
            }]
        ));
    }

    #[test]
    fn tile_changed_mid_route_blocks_instead_of_walking_through() {
        let (mut auth, unit) = setup(flat(10, 3), Vec2::new(0.5, 1.5));
        auth.submit(Intent::MoveTo {
            unit,
            target: Vec2::new(9.5, 1.5),
        });
        auth.tick(DT);
        // 경로를 잡은 뒤 길 전체를 벽으로 막는다 (에디터에서 칠한 상황).
        for y in 0..3 {
            auth.world_mut()
                .tiles_mut()
                .set(TileCoord::new(4, y), wall());
        }
        let (trail, events) = run(&mut auth, unit, 400);
        assert!(events.contains(&Event::Blocked { unit }));
        assert!(!events.contains(&Event::Arrived { unit }));
        assert!(trail.iter().all(|p| p.x < 4.0), "벽을 통과했다");
        assert!(!auth.world().unit(unit).unwrap().is_moving());
    }

    // ── 거절 ─────────────────────────────────────────────────────────────────

    #[test]
    fn despawned_unit_is_rejected() {
        let (mut auth, unit) = setup(flat(4, 4), Vec2::new(0.5, 0.5));
        assert!(auth.world_mut().despawn(unit));
        // 같은 슬롯을 재사용한 새 유닛이 낡은 핸들의 명령을 받으면 안 된다.
        let newcomer = auth.world_mut().spawn_unit(
            Vec2::new(0.5, 0.5),
            0.0,
            UnitDef {
                move_speed: SPEED,
                ..UnitDef::default()
            },
        );
        assert_eq!(newcomer.index(), unit.index());

        auth.submit(Intent::Stop { unit });
        let events = auth.tick(DT);
        assert!(matches!(
            events[..],
            [Event::Rejected {
                reason: Rejection::UnknownEntity,
                ..
            }]
        ));
        assert!(auth.world().unit(unit).is_none());
        assert!(auth.world().unit(newcomer).is_some());
    }

    #[test]
    fn immobile_unit_rejects_move() {
        let mut auth = LocalAuthority::new(SimWorld::new(flat(4, 4)));
        let rock = auth.world_mut().spawn_unit(
            Vec2::new(0.5, 0.5),
            0.0,
            UnitDef {
                move_speed: 0.0,
                ..UnitDef::default()
            },
        );
        auth.submit(Intent::MoveTo {
            unit: rock,
            target: Vec2::new(3.5, 0.5),
        });
        let events = auth.tick(DT);
        assert!(matches!(
            events[..],
            [Event::Rejected {
                reason: Rejection::Immobile,
                ..
            }]
        ));
    }

    #[test]
    fn units_iterates_live_units_only() {
        let mut world = SimWorld::new(flat(4, 4));
        let def = UnitDef {
            move_speed: 1.0,
            ..UnitDef::default()
        };
        let a = world.spawn_unit(Vec2::ZERO, 0.0, def);
        let b = world.spawn_unit(Vec2::ONE, 0.0, def);
        world.despawn(a);
        let live: Vec<Entity> = world.units().map(|(e, _)| e).collect();
        assert_eq!(live, vec![b]);
        assert_eq!(world.unit_count(), 1);
    }
}
