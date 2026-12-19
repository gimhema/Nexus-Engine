//! 게임 규칙 — **I/O 가 없는 순수 로직**.
//!
//! 렌더·플랫폼·파일·네트워크를 전혀 모른다. 이유는 두 가지다:
//!
//! 1. 전부 단위 테스트가 된다.
//! 2. 단계 2 에서 C++ 서버와 규칙을 대조하거나 교체할 때 **범위가 이 크레이트로 한정된다**.
//!    같은 규칙이 두 곳(여기와 서버)에 존재하는 것은 피할 수 없으므로, 갈라지는 비용을
//!    줄이려면 한곳에 모아 두어야 한다.
//!
//! **수치는 코드가 아니라 데이터로 둔다.**

#![forbid(unsafe_code)]

mod ai;
mod authority;
mod block;
mod buff;
mod clock;
mod combat;
mod dungeon;
mod faction;
mod fusion;
mod gather;
mod gear;
mod item;
mod loot;
mod platformer;
mod portal;
mod progress;
mod quest;
mod script;
mod skills;
mod spawn;
mod stats;
mod tilemap;
mod trade;
mod traits;
mod trigger;
mod unit;
mod weather;
mod world;

pub use authority::{Authority, Event, Intent, LocalAuthority, Rejection};
pub use block::{BlockDef, BlockId, Collision, DEFAULT_REACH, DEFAULT_WORK_MS};
pub use buff::{ActiveBuff, BuffDef, BuffId};
pub use clock::DayCycle;
pub use combat::{
    Affects, Aim, Area, EffectKind, Projectile, SkillDef, SkillEffect, SkillId, damage, in_area,
    per_mille,
};
pub use dungeon::{ClearDef, SurvivalDef};
pub use faction::{FactionId, FactionTable, Relation};
pub use fusion::{FusionDef, FusionId};
pub use gather::GatherDef;
pub use gear::{
    EnchantDef, EnhanceDef, EnhanceFail, EnhanceOutcome, EnhanceStep, GearPower, GearRef, Proc,
    SocketRule,
};
pub use item::{
    AccessoryKind, BAG_SLOTS, Bag, BagKind, EnchantId, EquipPos, EquipSlot, GroundItem, Inventory,
    ItemDef, ItemExtra, ItemId, ItemKind, ItemStack, MAX_SOCKETS,
};
pub use loot::{LootEntry, LootTableId};
pub use platformer::Platformer;
pub use portal::PortalDef;
pub use progress::{Growth, Progress, exp_to_next};
pub use quest::{Active, Objective, QuestDef, QuestEntry, QuestId, QuestLog, QuestState, Stage};
pub use script::{ScriptCallId, ScriptHost, ScriptLog};
pub use skills::{SkillRules, skill_variables};
pub use spawn::{Anchor, SpawnRuleDef, SpawnRuleId};
pub use stats::{
    ClassDef, ClassId, Derived, DerivedStat, EquipRules, EquipTotals, Formula, FormulaError,
    MAX_STATS, RESERVED, RaceDef, RaceId, StatRules, StatSheet,
};
pub use tilemap::{Tile, TileCoord, TileMap};
pub use trade::{
    CraftDef, CraftId, CurrencyId, DEFAULT_INTERACT_RANGE, Destination, Goods, Price, Recipe,
    Service, ShopDef, ShopId, TeleportDef, TeleportId, Wallet,
};
pub use traits::{Track, TraitBonus, TraitDef, TraitId, TraitState};
pub use trigger::{
    Cmp, Condition, Effect, FlagId, FlagScope, Flags, MAX_ROUNDS, On, TriggerDef, TriggerId,
};
pub use unit::{ActorType, AiKind, Unit, UnitDef};
pub use weather::{BiomeDef, BiomeId, WeatherDef, WeatherId};
pub use world::{DEFAULT_PICKUP_RANGE, SWING_ANGLE, SWING_REACH, SimWorld};
