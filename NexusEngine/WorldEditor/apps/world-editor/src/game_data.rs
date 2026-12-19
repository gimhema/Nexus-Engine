//! 게임 데이터 파일 — 규칙 수치(`data/rules.ron`)와 표시 데이터(`data/display.ron`) (S7-3).
//!
//! # 두 파일로 나누는 이유
//!
//! 패킷은 번호만 실어 나르므로 번호 → 내용 대응표가 필요하다. 이것이 서버와의 세 번째 결합선이
//! 되지 않도록 **절반씩** 나눈다 (CLAUDE.md 「정적 테이블은 반으로 쪼갠다」):
//!
//! | | 규칙 (`rules.ron`) | 표시 (`display.ron`) |
//! |---|---|---|
//! | 아이템 1101 | 공격력 12, 무기 자리 | "숏소드", 땅에 떨어진 색 |
//! | 대응하는 쪽 | 서버 테이블 | 클라이언트만 |
//!
//! 규칙 파일에는 이름·색이 없고, 표시 파일에는 수치가 없다.
//!
//! # 어디서 읽나
//!
//! 두 파일은 실행 파일에 **들어 있다** (`include_str!`) — 작업 디렉터리가 어디든 플레이할 수 있다.
//! 같은 경로(`data/…`)에 파일이 있으면 **그것을 먼저** 읽는다. 그래서 수치를 고치고 F5 만 다시 누르면
//! 적용되고, 다시 빌드할 필요가 없다. 디스크 파일이 잘못됐으면 조용히 내장본으로 넘어가지 않고
//! 오류를 낸다 — 고친 것이 적용되지 않은 채 모르고 지나가지 않게.
//!
//! `nexus-sim` 은 이 파일들을 모른다 — 여기서 `nexus-sim` 타입으로 바꿔 넘긴다.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Duration;

use nexus_core::Entity;
use nexus_sim::{
    AccessoryKind, ActorType, AiKind, BuffDef, BuffId, EquipPos, EquipSlot, FactionId, Growth,
    ItemDef, ItemId, ItemKind as SimItemKind, LootEntry, LootTableId, Relation, SimWorld, SkillDef,
    SkillId, TriggerDef, TriggerId, UnitDef,
};
use nexus_sim::{
    ClassDef, ClassId, CraftDef, CraftId, CurrencyId, EquipRules, Formula, Price, Service, ShopDef,
    ShopId, SkillRules, StatRules, TeleportDef, TeleportId,
};
use serde::Deserialize;

use crate::class_file::{self, ClassFile, ClassLookFile, EquipRef, StatsFile};
use crate::quest_file::{self, QuestFile, QuestLookFile};
use crate::scene::{ActorId, ItemKind};
use crate::skill_file::{self, NumOr, SkillRulesRef};
use crate::sprites::{PartRef, SpriteSources};
use crate::trade_file::{self, CraftFile, ServiceFile, ShopFile, TeleportFile, TradeRefs};
use crate::trigger_file::{self, ConditionFile, TriggerFile};

/// 지금 읽을 수 있는 형식 번호.
const FORMAT_VERSION: u32 = 1;

pub(crate) const RULES_PATH: &str = "data/rules.ron";
pub(crate) const DISPLAY_PATH: &str = "data/display.ron";
/// 리스폰 시간 상한 (ms) — 1시간. 오타(0 을 하나 더)로 영영 안 나오는 몬스터를 막는다.
const MAX_RESPAWN_MS: u32 = 3_600_000;
/// 범위 스킬의 반경 상한 (m).
const MAX_SKILL_RADIUS: f32 = 50.0;
/// 단축키 칸 수 — 숫자키 1~9.
pub(crate) const MAX_HOTBAR: usize = 9;

/// 엔진 기본 규칙·표시 — 새 프로젝트 템플릿과 같은 파일이다. 프로젝트에 파일이 없을 때만 쓴다.
/// **엔진은 게임 내용을 품지 않는다**(`project` 모듈 doc) — 데모 데이터는 데모 프로젝트에만 있다.
const EMBEDDED_RULES: &str = include_str!("../template/data/rules.ron");
const EMBEDDED_DISPLAY: &str = include_str!("../template/data/display.ron");

/// 스크립트 경로의 기준 폴더.
pub(crate) const DATA_DIR: &str = "data";

/// 내장 스크립트 — 경로는 `data/` 기준. **엔진은 스크립트를 품지 않는다** — 스크립트는 프로젝트 내용이다.
/// 자리는 남겨 둔다(엔진 기본 스크립트가 생기면 여기에, 디스크의 같은 경로가 우선한다).
const EMBEDDED_SCRIPTS: &[(&str, &str)] = &[];

// ─────────────────────────────────────────────────────────────────────────────
// 파일 형식
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RulesFile {
    version: u32,
    seed: u64,
    /// 장신구 종류 → 칸 수 — `{1: 1, 2: 2}` 면 목걸이 1칸·반지 2칸. 없는 종류는 입을 수 없다.
    #[serde(default)]
    accessory_slots: BTreeMap<u16, u8>,
    #[serde(default)]
    relations: Vec<RelationFile>,
    skills: BTreeMap<u32, SkillFile>,
    items: BTreeMap<u32, ItemFile>,
    #[serde(default)]
    loot: BTreeMap<u32, Vec<LootFile>>,
    /// 액터 타입별 수치. 마커가 이 번호를 가리킨다 (이름·시트는 `display.ron`).
    actors: BTreeMap<u32, UnitFile>,
    /// 마커 종류별 기본 액터 — 마커가 타입을 정하지 않았을 때.
    default_actors: BTreeMap<MarkerKindFile, u32>,
    player_attack: u32,
    #[serde(default)]
    starting_kit: Vec<StackFile>,
    /// 플레이어 기본 부활 — 적지 않으면 3초 뒤 저장 지점에서 HP 가득, 패널티 없음.
    /// 액터 스크립트가 `on_dead` 를 정의하면 그 액터에는 쓰이지 않는다 (스크립트가 맡는다).
    /// 땅에 떨어진 아이템이 사라지기까지 (ms). 0 이거나 적지 않으면 영영 남는다.
    #[serde(default)]
    ground_item_ms: u32,
    #[serde(default)]
    revive: ReviveFile,
    /// 횡스크롤 물리 — `view: Side` 레벨에서만 쓴다. 적지 않으면 `nexus_sim::Platformer` 기본값.
    #[serde(default)]
    platformer: PlatformerFile,
    /// 월드 시계 — 하루 길이·새벽·해 질 녘 (`day_night` 모듈 doc). 적지 않으면 서버와 같은 기본값.
    #[serde(default)]
    day_cycle: crate::day_night::DayCycleFile,
    /// 트리거 — 언제·만약·한다 (R1). 번호 순으로 판정한다. 형식은 `trigger_file` 모듈 doc.
    #[serde(default)]
    triggers: BTreeMap<u32, TriggerFile>,
    /// 기본 스탯과 파생 수식 (R2). 적지 않으면 직업도 없다. 형식은 `class_file` 모듈 doc.
    #[serde(default)]
    stats: StatsFile,
    /// 직업 (R2) — 새 게임에서 고른다.
    #[serde(default)]
    classes: BTreeMap<u32, ClassFile>,
    /// 종족 — 설 수 있는 진영과 기본 스탯 보너스. 새 게임에서 진영 → 종족 순으로 고른다.
    /// 이름·설명·외형 템플릿은 `display.ron` 의 `races`.
    #[serde(default)]
    races: BTreeMap<u32, RaceFile>,
    /// 경험치 곡선 (R3) — 변수 `level`. 적지 않으면 서버와 같은 `level * level * 100`.
    #[serde(default)]
    exp_curve: String,
    /// 쓰는 재화 번호 (R4). 이름은 `display.ron` 의 `currencies`.
    #[serde(default)]
    currencies: Vec<u32>,
    /// 값만 적은 곳(아이템 `value`·상점 `price`·처치 `bounty`·시작 재화)의 재화 (R4). 0 = 정하지 않음.
    #[serde(default)]
    default_currency: u32,
    /// 새 게임의 기본 재화 (R4).
    #[serde(default)]
    starting_currency: u32,
    /// 상점 (R4) — 형식은 `trade_file` 모듈 doc.
    #[serde(default)]
    shops: BTreeMap<u32, ShopFile>,
    /// 제작 표 (R4-2).
    #[serde(default)]
    crafts: BTreeMap<u32, CraftFile>,
    /// NPC 없이 어디서나 쓰는 제작 표 번호 — B 키(HUD 「제작」)로 연다.
    #[serde(default)]
    hand_crafts: Vec<u32>,
    /// 인챈트 표 (`nexus_sim::gear`) — 이름은 `display.ron` 의 `enchants`.
    #[serde(default)]
    enchants: BTreeMap<u16, EnchantFile>,
    /// 강화 표 — 강화 NPC(기능 `Enhance`)가 쓴다. 없으면 강화가 없다.
    #[serde(default)]
    enhance: Option<EnhanceFile>,
    /// 인챈트 소켓 수 — `(base: 1, every: 3)` = 한 칸에서 강화 3단계마다 한 칸 더 (최대 3). 없으면 늘 한 칸.
    #[serde(default)]
    enchant_sockets: Option<SocketFile>,
    /// 텔레포트 목적지 표 (R4-2).
    #[serde(default)]
    teleports: BTreeMap<u32, TeleportFile>,
    /// 퀘스트 (R5) — 형식은 `quest_file` 모듈 doc.
    #[serde(default)]
    quests: BTreeMap<u32, QuestFile>,
    /// 효과 `Script(N)` 이 부르는 함수 (T5).
    #[serde(default)]
    script_calls: BTreeMap<u32, ScriptCallFile>,
    /// 버프·상태이상 (R2b). 이름·아이콘 색은 `display.ron` 의 `buffs`.
    #[serde(default)]
    buffs: BTreeMap<u32, BuffFile>,
    // ── 샌드박스 (형식은 `sandbox_file` 모듈 doc) ──
    /// 블록 — 부수고 놓는 지형.
    #[serde(default)]
    blocks: BTreeMap<u16, crate::sandbox_file::BlockFile>,
    /// 번호 없는 막힌 칸을 이 블록으로 본다. 0 이면 저작한 지형은 부술 수 없다.
    #[serde(default)]
    natural_block: u16,
    /// 손 닿는 거리 (m) — 0 이면 기본값.
    #[serde(default)]
    reach: f32,
    /// 부수기·놓기 사이 간격 (ms) — 0 이면 기본값.
    #[serde(default)]
    work_ms: u32,
    #[serde(default)]
    weather: BTreeMap<u16, crate::sandbox_file::WeatherFile>,
    #[serde(default)]
    biomes: BTreeMap<u16, crate::sandbox_file::BiomeFile>,
    #[serde(default)]
    spawn_rules: BTreeMap<u32, crate::sandbox_file::SpawnRuleFile>,
    /// 필드보스 — 키는 보스 액터 번호.
    #[serde(default)]
    field_bosses: BTreeMap<u32, crate::sandbox_file::FieldBossFile>,
    #[serde(default)]
    traits: BTreeMap<u16, crate::sandbox_file::TraitFile>,
    #[serde(default)]
    skill_fusions: BTreeMap<u32, crate::sandbox_file::FusionFile>,
    /// 업적 — 트리거와 같은 `on`·`when` + `rewards`. 한 번만·달성 표시(캐릭터 플래그 20000+N)는 앱이 붙인다.
    #[serde(default)]
    achievements: BTreeMap<u32, trigger_file::AchievementFile>,
    /// 장비는 제작으로만 — 드롭 표·상점·시작 소지품에 장비가 있으면 오류.
    #[serde(default)]
    equipment_craft_only: bool,
}

/// 스크립트 호출 한 줄 (T5) — `data/` 기준 경로와 `fn 함수(me)`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ScriptCallFile {
    path: String,
    call: String,
}

/// 버프 한 줄 (R2b, 규칙은 `nexus_sim::buff`). 적지 않은 칸은 0·거짓.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct BuffFile {
    duration_ms: u32,
    attack: i32,
    defense: i32,
    max_hp: i32,
    max_mp: i32,
    mp_regen: i32,
    move_pct: i32,
    tick_ms: u32,
    tick_hp: i32,
    stun: bool,
    silence: bool,
}

impl From<BuffFile> for BuffDef {
    fn from(b: BuffFile) -> Self {
        Self {
            duration_ms: b.duration_ms,
            attack: b.attack,
            defense: b.defense,
            max_hp: b.max_hp,
            max_mp: b.max_mp,
            mp_regen: b.mp_regen,
            move_pct: b.move_pct,
            tick_ms: b.tick_ms,
            tick_hp: b.tick_hp,
            stun: b.stun,
            silence: b.silence,
        }
    }
}

/// 소리 표 (T8).
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct SoundFile {
    effect_volume: f32,
    music_volume: f32,
    events: BTreeMap<String, String>,
    skills: BTreeMap<u32, String>,
}

impl Default for SoundFile {
    fn default() -> Self {
        Self {
            effect_volume: 0.8,
            music_volume: 0.5,
            events: BTreeMap::new(),
            skills: BTreeMap::new(),
        }
    }
}

/// 버프의 표시 반쪽 (R2b) — 이름은 기록에, 색은 HUD 칸에.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct BuffLookFile {
    name: String,
    #[serde(default = "default_buff_color")]
    color: (f32, f32, f32),
    /// 걸려 있는 동안 유닛에게 되풀이해 띄울 이펙트 (FX) — `effects` 의 번호.
    #[serde(default)]
    aura_fx: Option<u32>,
}

fn default_buff_color() -> (f32, f32, f32) {
    (0.6, 0.6, 0.6)
}

/// 횡스크롤 물리 수치 (m, m/s, m/s²). 빠진 칸은 기본값.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct PlatformerFile {
    gravity: f32,
    jump_speed: f32,
    max_fall_speed: f32,
    climb_speed: f32,
    /// 몸 상자 `(폭, 키)`.
    body: (f32, f32),
}

impl Default for PlatformerFile {
    fn default() -> Self {
        let d = nexus_sim::Platformer::default();
        Self {
            gravity: d.gravity,
            jump_speed: d.jump_speed,
            max_fall_speed: d.max_fall_speed,
            climb_speed: d.climb_speed,
            body: (d.body.x, d.body.y),
        }
    }
}

impl PlatformerFile {
    fn to_sim(self) -> nexus_sim::Platformer {
        nexus_sim::Platformer {
            gravity: self.gravity,
            jump_speed: self.jump_speed,
            max_fall_speed: self.max_fall_speed,
            climb_speed: self.climb_speed,
            body: nexus_core::Vec2::new(self.body.0, self.body.1),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReviveFile {
    #[serde(default = "default_revive_delay")]
    delay_ms: u32,
    #[serde(default = "default_revive_hp")]
    hp_percent: u32,
    #[serde(default)]
    exp_loss_percent: u32,
    /// 일어난 뒤 공격받지 않는 시간 (ms). 0 이면 보호 없음.
    #[serde(default)]
    protect_ms: u32,
}

impl Default for ReviveFile {
    fn default() -> Self {
        Self {
            delay_ms: default_revive_delay(),
            hp_percent: default_revive_hp(),
            exp_loss_percent: 0,
            protect_ms: 0,
        }
    }
}

fn default_revive_delay() -> u32 {
    3000
}

fn default_revive_hp() -> u32 {
    100
}

/// 플레이어 기본 부활 규칙 (`rules.ron` 의 `revive`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RevivePolicy {
    /// 쓰러진 뒤 일어나기까지.
    pub(crate) delay: Duration,
    pub(crate) hp_per_mille: u32,
    pub(crate) exp_loss_per_mille: u32,
    /// 일어난 뒤 보호 시간 (ms).
    pub(crate) protect_ms: u32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RelationFile {
    a: u32,
    b: u32,
    relation: RelationKindFile,
}

#[derive(Clone, Copy, Debug, Deserialize)]
enum RelationKindFile {
    Hostile,
    Neutral,
    Friendly,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SkillFile {
    range: f32,
    /// 숫자 또는 공식 (R3 — 변수는 기본 스탯·`level`·장비).
    cooldown_ms: NumOr,
    /// 피해 배율. `power`(천분율 수식)를 적으면 그것이 이긴다.
    #[serde(default = "one_f32")]
    damage_mult: f32,
    /// 위력 천분율 공식 (R3) — `"1500 + level * 20"` 이면 레벨 1 에 1.52배.
    #[serde(default)]
    power: String,
    /// 쓸 때 드는 MP. 적지 않으면 0 — MP 를 보지 않는다. 숫자 또는 수식.
    #[serde(default)]
    mp_cost: NumOr,
    /// 범위 반경 (m). 0 이면 대상 하나.
    #[serde(default)]
    radius: f32,
    /// 회복량. 0 보다 크면 피해 대신 회복하는 스킬이다. 숫자 또는 수식.
    #[serde(default)]
    heal: NumOr,
    /// 배울 수 있는 직업 (R3). 비우면 누구나.
    #[serde(default)]
    classes: Vec<u32>,
    /// 습득 조건 (R3) — 트리거의 `when` 과 같은 형식. 적지 않으면 늘 참.
    #[serde(default = "trigger_file::always")]
    requires: ConditionFile,
    /// 맞은 유닛마다 거는 버프 (R2b).
    #[serde(default)]
    buff: Option<u32>,
    /// 날아가는 속도 (m/s, T8). 0 이면 바로 맞는다.
    #[serde(default)]
    projectile_speed: u32,
    /// 무엇을 겨누는가 (K1) — `Unit`(기본)·`Point`·`Direction`·`Caster`.
    #[serde(default)]
    aim: AimFile,
    /// 시전 시간 (ms, K1). 0 이면 바로 — 실제로 기다리는 것은 K2 부터.
    #[serde(default)]
    cast_ms: u32,
    /// 판정 모양 (K1) — `Circle(radius: 2.5)`·`Line(width: 0.8)`·`Cone(radius: 3.0, angle: 90)`(각은 도).
    /// 적지 않으면 대상 하나. 예전 `radius` 와 함께 쓰지 않는다.
    #[serde(default)]
    area: AreaFile,
    /// 효과 목록 (K1) — `Damage(to: Enemies, power: "1500 + int * 30")`·`Heal(to: Caster, amount: 20)`·
    /// `Buff(to: Enemies, id: 3)`. 적으면 예전 `damage_mult`·`power`·`heal`·`buff` 대신 이것을 쓴다.
    #[serde(default)]
    effects: Vec<EffectFile>,
    /// 표지 (K1) — 스킬 특성(K9)이 스킬을 고를 이름. 지금은 읽어 두기만 한다.
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, serde::Serialize)]
enum AimFile {
    #[default]
    Unit,
    Point,
    Direction,
    Caster,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
enum AreaFile {
    /// 대상 하나 — 적지 않은 것과 같다.
    #[default]
    Single,
    Circle {
        radius: f32,
    },
    Line {
        width: f32,
    },
    /// 각은 **도** — 파일은 사람이 쓰므로.
    Cone {
        radius: f32,
        angle: f32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, serde::Serialize)]
enum AffectsFile {
    Target,
    Enemies,
    Allies,
    AlliesAndCaster,
    Caster,
}

/// 장비가 주는 힘 — 아이템 고유효과·인챈트 공통 (`nexus_sim::GearPower`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PowerFile {
    /// 장비 합계에 더하는 공격·방어 (직업 수식의 `equip_attack`·`equip_defense`).
    #[serde(default, skip_serializing_if = "is_zero")]
    attack: u32,
    #[serde(default, skip_serializing_if = "is_zero")]
    defense: u32,
    /// 기본 스탯 보너스 `{"str": 2}`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    stats: BTreeMap<String, i64>,
    /// 파생값에 바로 더하는 것.
    #[serde(default, skip_serializing_if = "is_zero_i32")]
    max_hp: i32,
    #[serde(default, skip_serializing_if = "is_zero_i32")]
    max_mp: i32,
    /// 이동 속도 (%p).
    #[serde(default, skip_serializing_if = "is_zero_i32")]
    move_pct: i32,
    /// 적중 시 발동 — `(chance: 150, effect: Damage(to: Enemies, power: 1500))` (천분율).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    procs: Vec<ProcFile>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct ProcFile {
    /// 천분율.
    chance: u32,
    effect: EffectFile,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(n: &u32) -> bool {
    *n == 0
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero_i32(n: &i32) -> bool {
    *n == 0
}

impl PowerFile {
    fn to_sim(&self, stat_index: &dyn Fn(&str) -> Option<usize>) -> nexus_sim::GearPower {
        nexus_sim::GearPower {
            attack: self.attack,
            defense: self.defense,
            stats: self
                .stats
                .iter()
                .filter_map(|(k, v)| Some((stat_index(k)?, *v)))
                .collect(),
            bonus: nexus_sim::TraitBonus {
                max_hp: self.max_hp,
                max_mp: self.max_mp,
                move_pct: self.move_pct,
                ..nexus_sim::TraitBonus::default()
            },
            procs: self
                .procs
                .iter()
                .map(|p| nexus_sim::Proc {
                    chance_per_mille: p.chance.min(1000),
                    effect: p.effect.to_sim(),
                })
                .collect(),
        }
    }

    /// 사람이 읽는 한 줄씩 — 장비 정보 글.
    fn describe(&self, buff_name: &dyn Fn(u32) -> String) -> Vec<String> {
        let mut out = Vec::new();
        if self.attack > 0 {
            out.push(format!("공격 +{}", self.attack));
        }
        if self.defense > 0 {
            out.push(format!("방어 +{}", self.defense));
        }
        for (k, v) in &self.stats {
            out.push(format!("{k} {v:+}"));
        }
        if self.max_hp != 0 {
            out.push(format!("최대 HP {:+}", self.max_hp));
        }
        if self.max_mp != 0 {
            out.push(format!("최대 MP {:+}", self.max_mp));
        }
        if self.move_pct != 0 {
            out.push(format!("이동 속도 {:+}%", self.move_pct));
        }
        for p in &self.procs {
            let what = match &p.effect {
                EffectFile::Damage { power, .. } => {
                    format!("추가 피해 {}%", power.base(1000) / 10)
                }
                EffectFile::Heal { amount, .. } => format!("HP {} 회복", amount.base(1)),
                EffectFile::Buff { id, .. } => buff_name(*id),
            };
            out.push(format!("적중 시 {}% — {what}", p.chance / 10));
        }
        out
    }
}

impl EffectFile {
    fn to_sim(&self) -> nexus_sim::SkillEffect {
        match self {
            Self::Damage { to, power } => nexus_sim::SkillEffect {
                to: (*to).into(),
                kind: nexus_sim::EffectKind::Damage {
                    power_per_mille: power.base(1000),
                },
            },
            Self::Heal { to, amount } => nexus_sim::SkillEffect {
                to: (*to).into(),
                kind: nexus_sim::EffectKind::Heal {
                    amount: amount.base(1),
                },
            },
            Self::Buff { to, id } => nexus_sim::SkillEffect {
                to: (*to).into(),
                kind: nexus_sim::EffectKind::Buff(BuffId(*id)),
            },
        }
    }
}

/// 인챈트 (`nexus_sim::EnchantDef`) — 이름은 `display.ron` 의 `enchants`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct EnchantFile {
    /// 바르는 주문서 아이템 (소모품 가방의 재료).
    scroll: Option<u32>,
    /// 바를 수 있는 장비 자리 — 비우면 어디든.
    #[serde(default)]
    slots: Vec<SlotFile>,
    power: PowerFile,
}

/// 인챈트 소켓 규칙 (`nexus_sim::SocketRule`).
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SocketFile {
    #[serde(default = "one_u8")]
    base: u8,
    #[serde(default)]
    every: u8,
}

fn one_u8() -> u8 {
    1
}

/// 강화 표 (`nexus_sim::EnhanceDef`).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct EnhanceFile {
    #[serde(default)]
    attack_per_level: u32,
    #[serde(default)]
    defense_per_level: u32,
    /// `steps[N]` = +N → +N+1.
    steps: Vec<EnhanceStepFile>,
    /// 보호 주문서 아이템 — 지니면 내려가거나 부서질 실패를 한 장으로 막는다.
    #[serde(default)]
    protect: Option<u32>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct EnhanceStepFile {
    /// 성공 확률 (천분율).
    chance: u32,
    /// 기본 재화 값. 0 이면 무료.
    #[serde(default)]
    price: u32,
    #[serde(default)]
    materials: Vec<(u32, u32)>,
    #[serde(default)]
    fail: EnhanceFailFile,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
enum EnhanceFailFile {
    #[default]
    Keep,
    Down,
    Destroy,
}

#[derive(Clone, Debug, PartialEq, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
enum EffectFile {
    /// 위력 천분율 — 숫자 또는 공식.
    Damage {
        to: AffectsFile,
        power: NumOr,
    },
    Heal {
        to: AffectsFile,
        amount: NumOr,
    },
    Buff {
        to: AffectsFile,
        id: u32,
    },
}

impl From<AimFile> for nexus_sim::Aim {
    fn from(a: AimFile) -> Self {
        match a {
            AimFile::Unit => Self::Unit,
            AimFile::Point => Self::Point,
            AimFile::Direction => Self::Direction,
            AimFile::Caster => Self::Caster,
        }
    }
}

impl From<AreaFile> for nexus_sim::Area {
    fn from(a: AreaFile) -> Self {
        match a {
            AreaFile::Single => Self::Single,
            AreaFile::Circle { radius } => Self::Circle { radius },
            AreaFile::Line { width } => Self::Line { width },
            AreaFile::Cone { radius, angle } => Self::Cone {
                radius,
                angle: angle.to_radians(),
            },
        }
    }
}

impl From<AffectsFile> for nexus_sim::Affects {
    fn from(a: AffectsFile) -> Self {
        match a {
            AffectsFile::Target => Self::Target,
            AffectsFile::Enemies => Self::Enemies,
            AffectsFile::Allies => Self::Allies,
            AffectsFile::AlliesAndCaster => Self::AlliesAndCaster,
            AffectsFile::Caster => Self::Caster,
        }
    }
}

/// 값을 RON 한 줄로 (표 편집기가 다시 쓰는 칸).
fn ron_text<T: serde::Serialize + ?Sized>(v: &T) -> String {
    ron::to_string(v).unwrap_or_default()
}

/// 0 보다 큰 수 (NaN 은 아니다).
fn positive(v: f32) -> bool {
    v.is_finite() && v > 0.0
}

fn one_f32() -> f32 {
    1.0
}

fn one_u32() -> u32 {
    1
}

impl SkillFile {
    fn level_ref(&self, id: u32) -> SkillRulesRef<'_> {
        // 효과 수치 공식 — 새 모양이면 효과마다, 예전 모양이면 `power`·`heal` 이 효과 0 번이다.
        let mut amounts = Vec::new();
        if self.effects.is_empty() {
            if !self.power.trim().is_empty() {
                amounts.push((0, String::from("power"), self.power.as_str()));
            }
            if let Some(f) = self.heal.formula() {
                amounts.push((0, String::from("heal"), f));
            }
        } else {
            for (i, e) in self.effects.iter().enumerate() {
                let f = match e {
                    EffectFile::Damage { power: n, .. } | EffectFile::Heal { amount: n, .. } => {
                        n.formula()
                    }
                    EffectFile::Buff { .. } => None,
                };
                if let Some(f) = f {
                    amounts.push((i, format!("effects[{i}]"), f));
                }
            }
        }
        SkillRulesRef {
            id,
            classes: &self.classes,
            requires: &self.requires,
            amounts,
            cooldown_ms: &self.cooldown_ms,
            mp_cost: &self.mp_cost,
        }
    }

    /// 규칙 정의 (K1). 공식 칸의 숫자 값은 자리만 채운다 — 쓸 때 `effective_skill` 이 공식으로 덮는다.
    fn to_def(&self) -> SkillDef {
        if self.effects.is_empty() {
            // 예전 한 줄 — 회복 공식이면 1 로 두어 "회복 스킬" 로 분류되게 한다.
            let mut def = SkillDef::legacy(
                self.range,
                self.cooldown_ms.base(0),
                self.damage_mult,
                self.mp_cost.base(0),
                self.radius,
                self.heal.base(1),
            );
            def.aim = self.aim.into();
            def.cast_ms = self.cast_ms;
            if self.area != AreaFile::Single {
                let area = self.area;
                // 예전 효과에 모양만 준 것 — 대상 하나가 아니므로 대상 필터를 넓힌다.
                def.area = area.into();
                let wide = if def.is_heal() {
                    nexus_sim::Affects::AlliesAndCaster
                } else {
                    nexus_sim::Affects::Enemies
                };
                for e in &mut def.effects {
                    e.to = wide;
                }
            }
            return def;
        }
        let effects = self
            .effects
            .iter()
            .map(|e| match e {
                EffectFile::Damage { to, power } => nexus_sim::SkillEffect {
                    to: (*to).into(),
                    kind: nexus_sim::EffectKind::Damage {
                        power_per_mille: power.base(1000),
                    },
                },
                EffectFile::Heal { to, amount } => nexus_sim::SkillEffect {
                    to: (*to).into(),
                    kind: nexus_sim::EffectKind::Heal {
                        amount: amount.base(1),
                    },
                },
                EffectFile::Buff { to, id } => nexus_sim::SkillEffect {
                    to: (*to).into(),
                    kind: nexus_sim::EffectKind::Buff(BuffId(*id)),
                },
            })
            .collect();
        SkillDef {
            range: self.range,
            cooldown_ms: self.cooldown_ms.base(0),
            mp_cost: self.mp_cost.base(0),
            cast_ms: self.cast_ms,
            aim: self.aim.into(),
            area: self.area.into(),
            effects,
        }
    }

    /// 새 모양(K1) 칸을 RON 한 줄로 — 표 편집기가 보존·편집한다. 기본값인 칸은 적지 않는다.
    fn shape_text(&self) -> String {
        let mut parts = Vec::new();
        if self.aim != AimFile::Unit {
            parts.push(format!("aim: {}", ron_text(&self.aim)));
        }
        if self.cast_ms > 0 {
            parts.push(format!("cast_ms: {}", self.cast_ms));
        }
        if self.area != AreaFile::Single {
            parts.push(format!("area: {}", ron_text(&self.area)));
        }
        if !self.effects.is_empty() {
            parts.push(format!("effects: {}", ron_text(&self.effects)));
        }
        if !self.tags.is_empty() {
            parts.push(format!("tags: {}", ron_text(&self.tags)));
        }
        parts.join(", ")
    }

    /// 새 모양(K1) 칸의 검사 — 예전 칸과 섞어 쓰지 않았는지, 수치가 말이 되는지.
    fn shape_errors(&self, id: u32, buff_exists: impl Fn(u32) -> bool) -> Vec<String> {
        let mut out = Vec::new();
        let new_style = !self.effects.is_empty();
        if new_style
            && (!self.power.trim().is_empty()
                || !self.heal.is_zero()
                || self.buff.is_some()
                || (self.damage_mult - 1.0).abs() > f32::EPSILON)
        {
            out.push(format!(
                "스킬 {id}: effects 를 쓰면 damage_mult·power·heal·buff 는 적지 않는다 (효과에 적는다)"
            ));
        }
        if self.area != AreaFile::Single && self.radius > 0.0 {
            out.push(format!("스킬 {id}: area 와 radius 를 함께 쓰지 않는다"));
        }
        match self.area {
            AreaFile::Circle { radius } if !positive(radius) => {
                out.push(format!("스킬 {id}: Circle 의 radius 는 0 보다 커야 함"));
            }
            AreaFile::Line { width } if !positive(width) => {
                out.push(format!("스킬 {id}: Line 의 width 는 0 보다 커야 함"));
            }
            AreaFile::Cone { radius, angle }
                if !positive(radius) || !(1.0..=360.0).contains(&angle) =>
            {
                out.push(format!("스킬 {id}: Cone 은 radius > 0, angle 1~360 (도)"));
            }
            _ => {}
        }
        if self.aim == AimFile::Unit
            && matches!(self.area, AreaFile::Line { .. } | AreaFile::Cone { .. })
            && self.range <= 0.0
        {
            out.push(format!("스킬 {id}: 직선·부채꼴은 range 가 있어야 함"));
        }
        for e in &self.effects {
            if let EffectFile::Buff { id: b, .. } = e
                && !buff_exists(*b)
            {
                out.push(format!("스킬 {id}: effects 의 없는 버프 {b}"));
            }
        }
        for t in &self.tags {
            if t.trim().is_empty() || t.chars().any(char::is_whitespace) {
                out.push(format!("스킬 {id}: 표지 '{t}' — 빈칸 없는 낱말"));
            }
        }
        out
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
enum ItemFile {
    Consumable {
        heal: u32,
        /// MP 회복량. 적지 않으면 0.
        #[serde(default)]
        mana: u32,
        max_stack: u32,
        /// 기본 값 (R4, 기본 재화) — 상점이 사들일 때의 기준. 0 이면 팔 수 없다.
        #[serde(default)]
        value: u32,
        /// 쓰면 쓴 쪽에게 거는 버프 (R2b).
        #[serde(default)]
        buff: Option<u32>,
    },
    Equipment {
        #[serde(default)]
        value: u32,
        slot: SlotFile,
        attack: u32,
        defense: u32,
        /// 기본 스탯 보너스 (R2) — `{"str": 2}`. 이름은 `stats.base`.
        #[serde(default)]
        stats: BTreeMap<String, i64>,
        /// 입을 수 있는 직업 (R2). 비우면 누구나.
        #[serde(default)]
        classes: Vec<u32>,
        /// 고유효과 (`nexus_sim::gear`) — 장착하면 더하는 힘과 적중 시 발동.
        #[serde(default)]
        power: Option<PowerFile>,
    },
    /// 쓰면 `skill` 을 배운다 / 한 레벨 올린다 (R3). 소모품 가방에 들어간다.
    SkillBook {
        skill: u32,
        #[serde(default = "one_u32")]
        max_stack: u32,
        #[serde(default)]
        value: u32,
    },
    /// 제작 재료 — 쓸 수 없다. 소모품 가방에 겹쳐 든다.
    Material {
        max_stack: u32,
        #[serde(default)]
        value: u32,
    },
    /// 놓을 수 있는 블록 (`blocks` 의 번호). 소모품 가방에 겹쳐 든다.
    Block {
        block: u16,
        max_stack: u32,
        #[serde(default)]
        value: u32,
    },
}

impl RulesFile {
    /// 샌드박스 표 묶음 (`sandbox_file`).
    fn sandbox(&self) -> crate::sandbox_file::Tables<'_> {
        crate::sandbox_file::Tables {
            blocks: &self.blocks,
            natural_block: self.natural_block,
            weather: &self.weather,
            biomes: &self.biomes,
            spawn_rules: &self.spawn_rules,
            field_bosses: &self.field_bosses,
            traits: &self.traits,
            fusions: &self.skill_fusions,
        }
    }

    /// 스탯 체계 — 블록을 적지 않았으면 `None`.
    fn stats_block(&self) -> Option<&StatsFile> {
        (!self.stats.is_absent()).then_some(&self.stats)
    }
}

impl ItemFile {
    /// 기본 값 (R4). 0 이면 팔 수 없다.
    fn value(&self) -> u32 {
        match self {
            Self::Consumable { value, .. }
            | Self::Equipment { value, .. }
            | Self::SkillBook { value, .. }
            | Self::Material { value, .. }
            | Self::Block { value, .. } => *value,
        }
    }

    fn equip_ref(&self, item: u32) -> Option<EquipRef<'_>> {
        match self {
            Self::Equipment { stats, classes, .. } => Some(EquipRef {
                item,
                stats,
                classes,
            }),
            Self::Consumable { .. }
            | Self::SkillBook { .. }
            | Self::Material { .. }
            | Self::Block { .. } => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
enum SlotFile {
    Weapon,
    Head,
    Body,
    Hand,
    Shoes,
    Legs,
    /// 장신구 종류 번호 — 칸 수는 `accessory_slots`, 이름은 `display.ron` 의 `accessories`.
    Accessory(u16),
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LootFile {
    item: u32,
    count: u32,
    chance_per_mille: u32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
enum MarkerKindFile {
    Player,
    Npc,
    Monster,
}

impl MarkerKindFile {
    /// 포털은 액터를 세우지 않으므로 기본 액터가 없다 (R6).
    fn of(kind: ItemKind) -> Option<Self> {
        match kind {
            ItemKind::PlayerSpawn => Some(Self::Player),
            ItemKind::Npc => Some(Self::Npc),
            ItemKind::Monster => Some(Self::Monster),
            ItemKind::Portal => None,
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct UnitFile {
    move_speed: f32,
    max_hp: u32,
    /// 최대 MP. 적지 않으면 0 — MP 가 없는 액터.
    #[serde(default)]
    max_mp: u32,
    /// 초당 MP 회복량.
    #[serde(default)]
    mp_regen: u32,
    attack: u32,
    defense: u32,
    #[serde(default)]
    immortal: bool,
    #[serde(default)]
    faction: u32,
    #[serde(default)]
    ai: AiFile,
    #[serde(default)]
    aggro_range: f32,
    #[serde(default)]
    leash_range: f32,
    #[serde(default)]
    basic_attack: Option<u32>,
    /// 단축키 스킬 (조작하는 액터만 쓴다) — 1번 키가 첫 스킬. 최대 [`MAX_HOTBAR`] 개.
    #[serde(default)]
    skills: Vec<u32>,
    #[serde(default)]
    loot: Option<u32>,
    /// 액터 스크립트 (P2) — `data/` 기준 경로. 예: `scripts/goblin.rhai`.
    #[serde(default)]
    script: Option<String>,
    /// 이 액터를 죽인 쪽이 받는 경험치 (P3).
    #[serde(default)]
    exp_reward: u32,
    /// 레벨이 오를 때마다 더해지는 수치 (P3). 적지 않으면 성장하지 않는다.
    #[serde(default)]
    growth: GrowthFile,
    /// 죽은 뒤 리스폰까지 (ms). 적지 않으면 0 — 리스폰하지 않고 시체로 남는다.
    #[serde(default)]
    respawn_ms: u32,
    /// 이 액터를 쓰러뜨린 쪽이 받는 재화 (R4, 기본 재화).
    #[serde(default)]
    bounty: u32,
    /// NPC 기능 (R4) — `[Shop(1), Heal(price: 20)]`. 이것이 붙으면 상호작용할 수 있다.
    #[serde(default)]
    services: Vec<ServiceFile>,
    /// 지능형 — 쫓는 길을 막은, 플레이어가 놓은 블록을 부순다.
    #[serde(default)]
    breaks_built: bool,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct GrowthFile {
    #[serde(default)]
    max_hp: u32,
    #[serde(default)]
    max_mp: u32,
    #[serde(default)]
    attack: u32,
    #[serde(default)]
    defense: u32,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
enum AiFile {
    #[default]
    Passive,
    Defensive,
    Aggressive,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct StackFile {
    item: u32,
    count: u32,
}

/// 종족 하나의 규칙 (`rules.ron` 의 `races`).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RaceFile {
    /// 설 수 있는 진영 — 새 게임에서 고른 진영이 여기 있어야 이 종족을 고를 수 있다.
    /// 비우면 진영과 무관하게 늘 고를 수 있고, 플레이어 액터의 진영을 그대로 쓴다.
    #[serde(default)]
    factions: Vec<u32>,
    /// 기본 스탯 보너스 — `{"str": 2, "int": -1}`. 직업 기본 스탯에 더한다(레벨이 올라도 그대로).
    #[serde(default)]
    stats: BTreeMap<String, i64>,
}

/// 종족 하나의 표시 (`display.ron` 의 `races`).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RaceLookFile {
    name: String,
    /// 종족 고르기 화면의 설명.
    #[serde(default)]
    description: String,
    /// 캐릭터 만들기에서 고를 수 있는 종이 인형 템플릿 키 (`assets/worldcanvas/paperdoll` 카탈로그).
    /// 비우면 `concept` 로 고르고, 둘 다 없으면 카탈로그 전부.
    #[serde(default)]
    templates: Vec<String>,
    /// 템플릿을 체형으로 고른다 — `Some(ObjectHead)` 면 머리 사물 템플릿만.
    #[serde(default)]
    concept: Option<crate::level::CharacterConcept>,
    /// 레벨 시점마다 3D 모델 — 이 종족을 고른 플레이어는 그 시점에서 액터 모델 대신 이것을 쓴다 (`models.rs`).
    #[serde(default)]
    models: BTreeMap<String, ModelLookFile>,
}

/// 아이템 아이콘 — 인벤토리·장비창·제작 창에 그린다. 그림은 작업 디렉터리 기준 PNG.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct IconFile {
    pub(crate) image: String,
    /// 그림의 일부만 — 픽셀 사각형 `(x, y, 너비, 높이)`. 아이콘 여러 개를 한 장에 모은 그림이면.
    #[serde(default)]
    pub(crate) region: Option<(u32, u32, u32, u32)>,
}

impl IconFile {
    /// 표 편집기가 다시 쓰는 모양 — 손으로 쓴 것과 같다.
    fn to_ron(&self) -> String {
        match self.region {
            Some((x, y, w, h)) => format!(
                "(image: {}, region: Some(({x}, {y}, {w}, {h})))",
                crate::ron_patch::quote(&self.image)
            ),
            None => format!("(image: {})", crate::ron_patch::quote(&self.image)),
        }
    }
}

/// 읽은 종족 하나 — 규칙 반쪽과 표시 반쪽을 합친 것.
#[derive(Clone, Debug)]
pub(crate) struct RaceInfo {
    pub(crate) id: nexus_sim::RaceId,
    pub(crate) name: String,
    pub(crate) description: String,
    /// 설 수 있는 진영. 비면 진영과 무관.
    pub(crate) factions: Vec<FactionId>,
    pub(crate) templates: Vec<String>,
    pub(crate) concept: Option<crate::level::CharacterConcept>,
    /// 시점 → 3D 모델.
    pub(crate) models: BTreeMap<String, ModelLookFile>,
    def: nexus_sim::RaceDef,
}

impl RaceInfo {
    /// 이 진영에서 고를 수 있나 — 진영을 고르지 않았거나(진영 없는 게임) 종족이 진영을 가리지 않으면 늘.
    pub(crate) fn allows(&self, faction: Option<FactionId>) -> bool {
        self.factions.is_empty() || faction.is_none_or(|f| self.factions.contains(&f))
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DisplayFile {
    version: u32,
    items: BTreeMap<u32, ItemLookFile>,
    /// 액터 타입의 표시 이름과 시트. 번호는 `rules.ron` 의 `actors` 와 같다.
    #[serde(default)]
    actors: BTreeMap<u32, ActorLookFile>,
    /// 스킬의 표시 이름 (P10). 없으면 번호로 보인다.
    #[serde(default)]
    skills: BTreeMap<u32, SkillDisplayFile>,
    /// 이펙트 (FX) — 캔버스가 구운 플립북을 띄우는 법. 번호는 스킬 `*_fx`·버프 `aura_fx` 가 가리킨다.
    #[serde(default)]
    effects: BTreeMap<u32, FxFile>,
    /// 스킬 밖 이벤트의 이펙트 번호 — 쓰러짐·레벨업·강화 성공/실패 (FX).
    #[serde(default)]
    event_fx: EventFx,
    /// 진영의 표시 이름 (P19). 번호는 `rules.ron` 의 진영 번호(서버 `EFactionId`)와 같다. 없으면 번호로 보인다.
    #[serde(default)]
    factions: BTreeMap<u32, SkillLookFile>,
    /// 장신구 종류 이름 — `{2: (name: "반지")}`. 번호는 `rules.ron` 의 `accessory_slots`.
    #[serde(default)]
    accessories: BTreeMap<u16, SkillLookFile>,
    /// 소리 (T8) — `sound.rs` 모듈 doc.
    #[serde(default)]
    sound: SoundFile,
    /// 낮·밤의 색과 플레이어 주변 빛 — `day_night` 모듈 doc.
    #[serde(default)]
    day_night: crate::day_night::DayNightLook,
    /// 트리거의 이름 (T5) — 편집기에서만 보인다.
    #[serde(default)]
    triggers: BTreeMap<u32, SkillLookFile>,
    /// 버프 이름·아이콘 색 (R2b). 없으면 번호로, 회색으로 보인다.
    #[serde(default)]
    buffs: BTreeMap<u32, BuffLookFile>,
    /// 직업 이름·설명 (R2). 번호는 `rules.ron` 의 `classes`.
    #[serde(default)]
    classes: BTreeMap<u32, ClassLookFile>,
    /// 종족 이름·설명·외형 템플릿. 번호는 `rules.ron` 의 `races`.
    #[serde(default)]
    races: BTreeMap<u32, RaceLookFile>,
    /// 기본 스탯의 화면 이름 (R2) — `{"str": (name: "힘")}`. 없으면 규칙 이름 그대로.
    #[serde(default)]
    stats: BTreeMap<String, SkillLookFile>,
    /// 재화 이름 (R4) — `{1: (name: "골드")}`. 번호는 `rules.ron` 의 `currencies`.
    #[serde(default)]
    currencies: BTreeMap<u32, SkillLookFile>,
    /// 인챈트 이름 — `{1: (name: "불꽃")}`. 번호는 `rules.ron` 의 `enchants`.
    #[serde(default)]
    enchants: BTreeMap<u16, SkillLookFile>,
    /// 텔레포트 목적지 이름 (R4-2) — `{1: ["광장", "샘플 존"]}`, `rules.ron` 의 목적지 순서대로.
    #[serde(default)]
    teleports: BTreeMap<u32, Vec<String>>,
    /// 퀘스트 제목·설명 (R5).
    #[serde(default)]
    quests: BTreeMap<u32, QuestLookFile>,
    /// 블록 이름·색 (`sandbox_file`).
    #[serde(default)]
    blocks: BTreeMap<u16, crate::sandbox_file::BlockLookFile>,
    /// 날씨 이름·하늘 색.
    #[serde(default)]
    weather: BTreeMap<u16, crate::sandbox_file::WeatherLookFile>,
    #[serde(default)]
    biomes: BTreeMap<u16, crate::sandbox_file::NameFile>,
    /// 특성 이름·설명.
    #[serde(default)]
    traits: BTreeMap<u16, crate::sandbox_file::TraitLookFile>,
    /// 필드보스 도감 — 단계마다 드러나는 글.
    #[serde(default)]
    field_bosses: BTreeMap<u32, crate::sandbox_file::FieldBossLookFile>,
    /// 업적 이름·설명. 번호는 `rules.ron` 의 `achievements`.
    #[serde(default)]
    achievements: BTreeMap<u32, crate::sandbox_file::TraitLookFile>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SkillLookFile {
    name: String,
}

/// 스킬의 표시 — 이름과 스킬창의 설명·아이콘.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SkillDisplayFile {
    name: String,
    /// 스킬창의 설명 (선택).
    #[serde(default)]
    description: String,
    /// 스킬창·단축키 칸 아이콘 (선택) — 없으면 조준 방식 색 네모.
    #[serde(default)]
    icon: Option<IconFile>,
    /// 시전할 때 시전자에게 (FX) — `effects` 의 번호.
    #[serde(default)]
    cast_fx: Option<u32>,
    /// 맞은 유닛에게 (FX).
    #[serde(default)]
    hit_fx: Option<u32>,
    /// 겨눈 곳(대상 위치·땅·직선 끝)에 — 장판 그림 (FX).
    #[serde(default)]
    area_fx: Option<u32>,
    /// 날아가는 동안 투사체 그림 (FX) — 없으면 빛나는 네모.
    #[serde(default)]
    projectile_fx: Option<u32>,
}

/// 스킬 밖 이벤트의 이펙트 — `display.ron` 의 `event_fx: (death: Some(N), level_up: …, enhanced: …, enhance_failed: …)`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EventFx {
    /// 유닛이 쓰러졌다 — 그 자리 바닥에.
    #[serde(default)]
    pub(crate) death: Option<u32>,
    /// 레벨이 올랐다 — 그 유닛을 따라간다.
    #[serde(default)]
    pub(crate) level_up: Option<u32>,
    /// 장비 강화 성공.
    #[serde(default)]
    pub(crate) enhanced: Option<u32>,
    /// 장비 강화 실패 (그대로·내려감·부서짐).
    #[serde(default)]
    pub(crate) enhance_failed: Option<u32>,
}

/// 스킬 하나가 쓰는 이펙트 번호 (FX) — `display.ron` 스킬 항목의 `*_fx`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SkillFx {
    pub(crate) cast: Option<u32>,
    pub(crate) hit: Option<u32>,
    pub(crate) area: Option<u32>,
    pub(crate) projectile: Option<u32>,
}

impl SkillFx {
    fn of(l: &SkillDisplayFile) -> Self {
        Self {
            cast: l.cast_fx,
            hit: l.hit_fx,
            area: l.area_fx,
            projectile: l.projectile_fx,
        }
    }

    fn ids(self) -> impl Iterator<Item = u32> {
        [self.cast, self.hit, self.area, self.projectile]
            .into_iter()
            .flatten()
    }

    /// 표 편집기가 다시 쓰는 모양 — `, cast_fx: Some(1)` …
    fn to_ron(self) -> String {
        let mut s = String::new();
        for (name, v) in [
            ("cast_fx", self.cast),
            ("hit_fx", self.hit),
            ("area_fx", self.area),
            ("projectile_fx", self.projectile),
        ] {
            if let Some(v) = v {
                s.push_str(&format!(", {name}: Some({v})"));
            }
        }
        s
    }
}

/// 이펙트가 놓이는 자리 (FX).
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub(crate) enum FxPlace {
    /// 바닥에 눕는다 — 장판·마법진·충격 고리. 캐릭터 밑에 깔리고 땅 높이를 따른다.
    Ground,
    /// 세상 속에 선다 — 앞의 벽·캐릭터에 가린다 (불기둥·연기).
    Stand,
    /// 늘 위에 선다 — 타격 섬광·시전 빛. 가리지 않는다.
    #[default]
    Top,
}

/// 이펙트를 섞는 방식 (FX) — 렌더러 `QuadBlend`.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub(crate) enum FxBlend {
    /// 더하기 — 빛·불꽃·섬광 (기본).
    #[default]
    Additive,
    /// 알파 — 연기·먼지·어두운 것.
    Alpha,
}

/// 유닛에 붙는 이펙트의 높이 기준 (FX). 서는 그림의 **가운데**가 이 높이에 온다.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub(crate) enum FxMount {
    /// 발밑 (0 m).
    Feet,
    /// 몸통 (0.8 m).
    #[default]
    Body,
    /// 머리 위 (1.8 m).
    Head,
}

impl FxMount {
    /// 땅에서 이 기준점까지의 높이 (m).
    pub(crate) fn height(self) -> f32 {
        match self {
            Self::Feet => 0.0,
            Self::Body => 0.8,
            Self::Head => 1.8,
        }
    }
}

/// 이펙트 하나 (FX) — `display.ron` 의 `effects`. **그림은 캔버스가 구운 플립북 시트**이고,
/// 이 항목은 그것을 언제·어디에·얼마나 크게 띄울지만 정한다 (`fx.rs` 머리말이 원본).
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct FxFile {
    /// 캔버스가 만든 `.sheet.ron` — 첫 클립을 재생한다. 방향이 여럿이면 이펙트 방향으로 행을 고른다.
    pub(crate) sheet: String,
    /// 크기 (m) — 서는 그림은 화면 높이, 바닥 그림은 지름. 너비는 칸 비율을 따른다.
    #[serde(default = "default_fx_size")]
    pub(crate) size: f32,
    #[serde(default)]
    pub(crate) place: FxPlace,
    #[serde(default)]
    pub(crate) blend: FxBlend,
    /// 유닛에 붙을 때의 높이 기준 (서는 그림만).
    #[serde(default)]
    pub(crate) mount: FxMount,
    /// 기준 높이에서 더 올리는 양 (m, 음수면 내림).
    #[serde(default)]
    pub(crate) lift: f32,
    /// 붙은 유닛을 따라가는가 — 시전 오라처럼. 아니면 생긴 자리에 남는다.
    #[serde(default)]
    pub(crate) follow: bool,
    /// 바닥 그림을 스킬 판정 크기(원 지름)에 맞추는가 — `size` 대신.
    #[serde(default)]
    pub(crate) fit_area: bool,
    /// 바닥 그림을 생길 때마다 무작위로 돌리는가 — 같은 그림의 반복감을 줄인다.
    #[serde(default)]
    pub(crate) spin: bool,
    /// 곱하는 색 (sRGB, 0~1) — 한 그림을 여러 색으로 쓴다.
    #[serde(default = "default_fx_color")]
    pub(crate) color: (f32, f32, f32),
    /// 불투명도 (0~1).
    #[serde(default = "default_fx_opacity")]
    pub(crate) opacity: f32,
    /// 주변을 비추는 빛 — 조명이 켜진 장면(밤·고정 조명 레벨)에서만 보인다.
    #[serde(default)]
    pub(crate) light: Option<FxLightFile>,
}

/// 이펙트가 내는 점광원 (FX) — 이펙트 자리에서 퍼진다.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct FxLightFile {
    /// sRGB 색 (0~1).
    pub(crate) color: (f32, f32, f32),
    /// 빛이 닿는 거리 (m).
    pub(crate) radius: f32,
    /// 세기 배수 — 1 이면 광원 바로 옆이 색만큼 밝아진다.
    #[serde(default = "default_fx_opacity")]
    pub(crate) intensity: f32,
    /// 깜빡임 (0~1) — 홀수 칸에서 세기가 이만큼 줄어든다 (불꽃).
    #[serde(default)]
    pub(crate) flicker: f32,
}

fn default_fx_size() -> f32 {
    1.0
}

fn default_fx_color() -> (f32, f32, f32) {
    (1.0, 1.0, 1.0)
}

fn default_fx_opacity() -> f32 {
    1.0
}

impl FxFile {
    /// 곱하는 색 (sRGB + 알파).
    pub(crate) fn tint(&self) -> [f32; 4] {
        let (r, g, b) = self.color;
        [r, g, b, self.opacity]
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ActorLookFile {
    /// 인스펙터 드롭다운에 나오는 이름.
    name: String,
    /// 스프라이트 시트 정의 파일 경로. **비우면** 내장 플레이스홀더를 쓴다.
    ///
    /// `Option` 이 아니라 빈 문자열인 이유: 손으로 쓰는 파일에서 `Some("...")` 은 번거롭고,
    /// RON 은 `Option` 에 반드시 `Some` 을 요구한다 (시트 정의의 `image` 와 같은 규칙).
    #[serde(default)]
    sheet: String,
    /// 시트에 곱할 색 (sRGB). 같은 시트를 색만 바꿔 재사용할 때 쓴다. 기본은 흰색(그림 그대로).
    #[serde(default = "white")]
    tint: (f32, f32, f32),
    /// NPC 프로필 — 설정 글 (R4-2). NPC 창 머리에 보인다. 표시 데이터라 여기에 있다.
    #[serde(default)]
    profile: String,
    /// 몸 위에 겹치는 기본 파츠(머리카락·옷·모자…), 적은 순서 = 같은 앞뒤일 때의 순서.
    /// 각 시트는 몸 시트와 격자가 같아야 한다 (`sprites` 모듈 doc 「파츠」).
    #[serde(default)]
    parts: Vec<PartLookFile>,
    /// 레벨 시점마다 다른 몸 시트 — `{"Iso": "assets/…/iso_obj_….sheet.ron"}`. 없는 시점은 `sheet`.
    #[serde(default)]
    views: BTreeMap<String, String>,
    /// 레벨 시점마다 3D 모델 — `{"Iso": (path: "assets/models/….glb")}`. 있는 시점에서는 시트 대신 이것을 그린다.
    #[serde(default)]
    models: BTreeMap<String, ModelLookFile>,
}

/// 3D 모델 하나 (`.glb`) — `models.rs` 가 읽는다.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct ModelLookFile {
    /// 작업 디렉터리 기준 경로.
    pub(crate) path: String,
    /// 대기 동작 클립 이름 (모델 안 애니메이션). 없는 이름이면 쉬는 자세로 선다.
    #[serde(default = "idle_pose")]
    pub(crate) pose: String,
    /// 키 (m) — 이 키로 늘이거나 줄인다. 0 이면 모델 크기 그대로.
    #[serde(default)]
    pub(crate) height: f32,
}

fn idle_pose() -> String {
    String::from("idle")
}

impl ModelLookFile {
    /// `(path: "…")` — 기본값인 필드는 적지 않는다.
    pub(crate) fn to_ron(&self) -> String {
        let mut s = format!("(path: {}", crate::ron_patch::quote(&self.path));
        if self.pose != idle_pose() {
            s.push_str(&format!(", pose: {}", crate::ron_patch::quote(&self.pose)));
        }
        if self.height != 0.0 {
            s.push_str(&format!(", height: {:?}", self.height));
        }
        s.push(')');
        s
    }
}

/// 파츠 한 장 — 시트 정의 경로와 곱할 색(머리색·옷 색).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PartLookFile {
    sheet: String,
    #[serde(default = "white")]
    tint: (f32, f32, f32),
    /// **템플릿 파츠만** — 이 자리에 외형이 있는 장비를 입으면 이 파츠가 빠진다
    /// (기본 옷 `Some(Body)` → 갑옷). 없으면 장비와 무관하게 늘 보인다(머리카락·얼굴).
    /// 아이템 파츠에는 적지 않는다 — 아이템의 자리는 `rules.ron` 이 정한다.
    #[serde(default)]
    slot: Option<SlotFile>,
    /// **아이템 파츠만** — 이 종족의 캐릭터에게만 그린다 (종족마다 체형이 달라 투구·갑옷 그림이 다르다).
    /// 없으면 어느 종족에게나 — 몸과 칸이 맞는 시트만 실제로 그려진다(`Sheet::fits`).
    #[serde(default)]
    race: Option<u32>,
}

impl PartLookFile {
    fn to_ref(&self) -> PartRef {
        let (r, g, b) = self.tint;
        PartRef {
            sheet: self.sheet.clone(),
            tint: [r, g, b, 1.0],
            slot: self.slot.map(EquipSlot::from),
            race: self.race,
        }
    }
}

/// 색을 적지 않았을 때 — 그림 그대로.
fn white() -> (f32, f32, f32) {
    (1.0, 1.0, 1.0)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ItemLookFile {
    name: String,
    /// sRGB.
    color: (f32, f32, f32),
    /// 입으면 겹치는 그림 — **있으면 외형이 바뀌는 장비**(갑옷·모자), 없으면 외형에 영향이 없다
    /// (목걸이·반지). 장비에만 적을 수 있다.
    #[serde(default)]
    parts: Vec<PartLookFile>,
    /// 아이콘 — 인벤토리·장비창·제작 창. 없으면 `color` 네모로 그린다.
    #[serde(default)]
    icon: Option<IconFile>,
}

// ─────────────────────────────────────────────────────────────────────────────
// 읽은 결과
// ─────────────────────────────────────────────────────────────────────────────

/// 아이템 하나의 표시 정보.
#[derive(Clone, Debug)]
struct ItemLook {
    name: String,
    color: [f32; 4],
    /// 입으면 겹치는 파츠. 비면 외형에 영향이 없다.
    parts: Vec<PartRef>,
    icon: Option<IconFile>,
}

/// 액터 타입 하나의 표시 정보.
#[derive(Clone, Debug)]
pub(crate) struct ActorLook {
    pub(crate) name: String,
    /// 시트 정의 파일 경로. 없으면 내장 플레이스홀더.
    pub(crate) sheet: Option<String>,
    /// 시트에 곱할 색 (sRGB). 흰색이면 **정하지 않음** — 무채색 시트는 마커 종류 색을 쓴다.
    tint: [f32; 4],
    /// NPC 프로필 글 (R4-2). 없으면 빈 문자열.
    pub(crate) profile: String,
    /// 템플릿 기본 파츠.
    parts: Vec<PartRef>,
    /// 레벨 시점(`Iso` 등) → 그 시점에서 쓸 몸 시트.
    pub(crate) views: BTreeMap<String, String>,
    /// 레벨 시점 → 3D 모델.
    pub(crate) models: BTreeMap<String, ModelLookFile>,
}

impl ActorLook {
    /// 이 타입이 **명시한** 색. 정하지 않았으면 `NO_TINT`(흰색).
    ///
    /// 여기서 마커 종류 색으로 채우지 않는다 — 그 판단은 시트가 무채색인지 아는 쪽
    /// (`sprites::tint_of`)이 한다.
    pub(crate) fn tint(&self) -> [f32; 4] {
        self.tint
    }
}

/// 검증을 마친 게임 데이터.
///
/// 플레이 한 판이 소유하고, **에디터도 하나 들고 있다** — 인스펙터가 액터 타입 목록을
/// 보여 줘야 하기 때문이다. 플레이를 시작할 때마다 새로 읽는다.
#[derive(Debug)]
pub(crate) struct GameData {
    seed: u64,
    relations: Vec<(FactionId, FactionId, Relation)>,
    skills: Vec<(SkillId, SkillDef)>,
    items: Vec<(ItemId, ItemDef)>,
    loot: Vec<(LootTableId, Vec<LootEntry>)>,
    /// 액터 타입별 수치.
    actors: BTreeMap<ActorId, UnitDef>,
    /// 마커 종류별 기본 액터.
    default_actors: BTreeMap<MarkerKindFile, ActorId>,
    player_attack: SkillId,
    starting_kit: Vec<(ItemId, u32)>,
    looks: BTreeMap<u32, ItemLook>,
    actor_looks: BTreeMap<ActorId, ActorLook>,
    /// 액터 타입별 스크립트 경로 (`data/` 기준).
    actor_scripts: BTreeMap<ActorId, String>,
    /// 효과가 부르는 함수 (T5) — 번호 → (경로, 함수).
    script_calls: BTreeMap<u32, (String, String)>,
    /// 액터 타입별 단축키 스킬 — 비어 있는 타입은 빠진다.
    actor_skills: BTreeMap<ActorId, Vec<SkillId>>,
    /// 스킬의 표시 이름 (`display.ron`).
    skill_names: BTreeMap<SkillId, String>,
    /// 스킬창 설명·아이콘.
    skill_looks: BTreeMap<SkillId, (String, Option<IconFile>)>,
    /// 이펙트 표와 스킬·버프가 쓰는 번호 (FX).
    effects: BTreeMap<u32, FxFile>,
    skill_fx: BTreeMap<SkillId, SkillFx>,
    event_fx: EventFx,
    buff_auras: BTreeMap<BuffId, u32>,
    /// 소리 (T8).
    sound: SoundFile,
    /// 버프 (R2b).
    buffs: Vec<(BuffId, BuffDef)>,
    buff_looks: BTreeMap<BuffId, (String, (f32, f32, f32))>,
    /// 버프를 거는 스킬·소모품 (R2b).
    skill_buffs: Vec<(SkillId, BuffId)>,
    /// 날아가는 스킬 (T8).
    skill_projectiles: Vec<(SkillId, f32)>,
    item_buffs: Vec<(ItemId, BuffId)>,
    /// 진영의 표시 이름 (`display.ron`).
    faction_names: BTreeMap<u32, String>,
    /// 땅의 아이템 소멸 시간 — `None` 이면 남는다.
    ground_item_lifetime: Option<Duration>,
    revive: RevivePolicy,
    /// 횡스크롤 물리 — `view: Side` 레벨에서 켠다.
    platformer: nexus_sim::Platformer,
    /// 월드 시계 (`rules.ron`) · 낮·밤 그리기 (`display.ron`).
    day_cycle: crate::day_night::DayCycleFile,
    day_night: crate::day_night::DayNightLook,
    /// 경로 → 스크립트 본문. 컴파일은 플레이를 시작할 때 한다.
    script_sources: BTreeMap<String, String>,
    /// 트리거 (R1) — 번호 순.
    triggers: Vec<(TriggerId, TriggerDef)>,
    /// 스탯 체계 (R2). 없으면 직업이 없는 게임이다.
    stat_rules: Option<StatRules>,
    /// 직업 — 번호 순.
    classes: Vec<(ClassId, ClassDef)>,
    class_skills: BTreeMap<ClassId, Vec<SkillId>>,
    /// 직업의 기본 공격 (적은 직업만).
    class_basic_attacks: BTreeMap<ClassId, SkillId>,
    /// 직업 `(이름, 설명)` (`display.ron`).
    class_looks: BTreeMap<ClassId, (String, String)>,
    /// 종족 — 번호 순.
    races: Vec<RaceInfo>,
    /// 기본 스탯 규칙 이름 → 화면 이름.
    stat_names: BTreeMap<String, String>,
    /// 장비의 스탯 보너스·직업 제한 — 둘 다 없는 장비는 빠진다.
    equip_rules: Vec<(ItemId, EquipRules)>,
    /// 장비 고유효과·인챈트·강화 (`nexus_sim::gear`).
    item_powers: Vec<(ItemId, nexus_sim::GearPower)>,
    enchants: Vec<(nexus_sim::EnchantId, nexus_sim::EnchantDef)>,
    enhance: Option<nexus_sim::EnhanceDef>,
    sockets: nexus_sim::SocketRule,
    /// 장비 정보 글 — 고유효과·인챈트의 효과 줄.
    power_lines: BTreeMap<u32, Vec<String>>,
    enchant_looks: BTreeMap<u16, (String, Vec<String>)>,
    /// 스킬 부착 규칙·레벨 수식 (R3) — 특별한 것이 없는 스킬은 빠진다.
    skill_rules: Vec<(SkillId, SkillRules)>,
    /// 경험치 곡선 (R3). `None` 이면 기본 곡선.
    exp_curve: Option<Formula>,
    /// 상점 (R4).
    shops: Vec<(ShopId, ShopDef)>,
    /// 액터 타입별 NPC 기능 (R4).
    services: BTreeMap<ActorId, Vec<Service>>,
    /// 아이템 기본 값 (R4).
    item_prices: Vec<(ItemId, Price)>,
    /// 새 게임의 시작 재화 (R4).
    starting_currency: Option<Price>,
    /// 기본 재화 (R4) — HUD `{gold}`·상점 표시.
    default_currency: Option<CurrencyId>,
    /// 재화 이름 (`display.ron`).
    currency_names: BTreeMap<u32, String>,
    /// 장신구 종류별 칸 수 (`rules.ron`)와 이름 (`display.ron`).
    accessory_slots: Vec<(AccessoryKind, u8)>,
    accessory_names: BTreeMap<u16, String>,
    /// 제작 표 (R4-2).
    crafts: Vec<(CraftId, CraftDef)>,
    /// NPC 없이 쓰는 제작 표.
    hand_crafts: Vec<CraftId>,
    /// 텔레포트 표 (R4-2).
    teleports: Vec<(TeleportId, TeleportDef)>,
    /// 다른 레벨로 가는 목적지의 레벨 이름 — `travel` 번호 - 1 이 색인이다 (R4-2).
    travel_levels: Vec<String>,
    /// 목적지 이름 (`display.ron`).
    destination_names: BTreeMap<u32, Vec<String>>,
    /// 퀘스트 (R5).
    quests: Vec<(nexus_sim::QuestId, nexus_sim::QuestDef)>,
    /// 퀘스트 제목·설명 (`display.ron`).
    quest_looks: BTreeMap<u32, QuestLookFile>,
    /// 샌드박스 표 — 블록·날씨·바이옴·스폰 규칙·특성·조합·필드보스 (`sandbox_file`).
    sandbox: crate::sandbox_file::Built,
    /// 손 닿는 거리 (m)·작업 간격 (ms) — 0 이면 기본값.
    reach: (f32, u32),
    /// 블록 이름·색, 날씨 이름·하늘 색, 바이옴 이름, 특성 이름·설명, 필드보스 도감 글 (`display.ron`).
    block_looks: BTreeMap<u16, (String, [f32; 4])>,
    weather_looks: BTreeMap<u16, (String, [f32; 3])>,
    biome_names: BTreeMap<u16, String>,
    trait_looks: BTreeMap<u16, (String, String)>,
    trait_icons: BTreeMap<u16, IconFile>,
    boss_texts: BTreeMap<u32, Vec<String>>,
    /// 업적 `(번호, 이름, 설명)` — 번호 순. 판정은 `triggers` 뒤쪽에 컴파일돼 들어 있다.
    achievements: Vec<(u32, String, String)>,
}

impl GameData {
    /// 레벨의 던전 클리어가 가리키는 번호를 이 데이터로 검사한다 (R6-2) — 레벨 파일은 게임 데이터와
    /// 따로 읽히므로, 플레이를 시작할 때·레벨 편집기가 저장할 때 이것으로 본다.
    pub(crate) fn check_clear(&self, clear: &crate::level::ClearFile) -> Vec<String> {
        let item = |i: u32| self.items.iter().any(|(id, _)| id.0 == i);
        let actor = |a: u32| self.actors.contains_key(&ActorId::new(a));
        let skill = |s: u32| self.skills.iter().any(|(id, _)| id.0 == s);
        let quest = |q: u32| self.quests.iter().any(|(id, _)| id.0 == q);
        let loot = |t: u32| self.loot.iter().any(|(id, _)| id.0 == t);
        let buff = |b: u32| self.buffs.iter().any(|(id, _)| id.0 == b);
        let script = |c: u32| self.script_calls.contains_key(&c);
        clear.check_refs(&trigger_file::Known {
            item: &item,
            actor: &actor,
            skill: &skill,
            quest: &quest,
            loot: &loot,
            buff: &buff,
            script: &script,
        })
    }

    /// `data/` 에 파일이 있으면 그것을, 없으면 실행 파일에 든 것을 읽는다.
    pub(crate) fn load() -> Result<Self, String> {
        Self::load_in(Path::new(""))
    }

    /// `root` 프로젝트에서 읽는다 — 시험은 프로젝트 폴더를 직접 넘긴다 (`Levels::load_in` 과 같다).
    pub(crate) fn load_in(root: &Path) -> Result<Self, String> {
        let (rules, display) = data_texts_in(root)?;
        Self::parse(&rules, &display)?.with_scripts(|path| read_script_in(root, path))
    }

    /// 시험용 — 규칙 텍스트를 고치고 스크립트 본문을 직접 넘긴다 (`(data/ 기준 경로, 본문)`).
    /// 목록에 없는 경로는 내장본에서 찾는다.
    #[cfg(test)]
    pub(crate) fn parse_with_scripts(
        rules: &str,
        scripts: &[(&str, &str)],
    ) -> Result<Self, String> {
        Self::parse(rules, crate::fixture::text("data/display.ron"))?.with_scripts(|path| {
            Ok(scripts
                .iter()
                .find(|(p, _)| *p == path)
                .map(|(_, s)| (*s).to_owned())
                .or_else(|| crate::fixture::script(path).map(str::to_owned)))
        })
    }

    /// 시험용 — 데모 프로젝트의 규칙 텍스트 (`crate::demo`).
    #[cfg(test)]
    pub(crate) fn embedded_rules() -> &'static str {
        crate::fixture::text("data/rules.ron")
    }

    /// 시험용 — 데모 프로젝트의 게임 데이터 (`crate::demo`). 시험들의 비교 기준.
    #[cfg(test)]
    pub(crate) fn embedded() -> Self {
        Self::parse(
            crate::fixture::text("data/rules.ron"),
            crate::fixture::text("data/display.ron"),
        )
        .and_then(|d| d.with_scripts(|path| Ok(crate::fixture::script(path).map(str::to_owned))))
        .expect("내장 게임 데이터가 잘못됐다")
    }

    /// 두 파일을 읽고 **서로 가리키는 번호가 다 있는지**까지 확인한다.
    pub(crate) fn parse(rules: &str, display: &str) -> Result<Self, String> {
        let r: RulesFile = ron::from_str(rules).map_err(|e| format!("{RULES_PATH}: {e}"))?;
        let d: DisplayFile = ron::from_str(display).map_err(|e| format!("{DISPLAY_PATH}: {e}"))?;
        if r.version != FORMAT_VERSION || d.version != FORMAT_VERSION {
            return Err(format!(
                "형식 번호가 맞지 않음 (규칙 {}, 표시 {} — 이 에디터는 {FORMAT_VERSION})",
                r.version, d.version
            ));
        }

        let mut errors = Vec::new();
        let mut check = |ok: bool, msg: String| {
            if !ok {
                errors.push(msg);
            }
        };

        for (id, s) in &r.skills {
            check(
                s.range.is_finite() && s.range >= 0.0 && s.damage_mult.is_finite(),
                format!("스킬 {id}: 사거리·배율은 유한한 수, 사거리는 0 이상"),
            );
            check(
                s.radius.is_finite() && (0.0..=MAX_SKILL_RADIUS).contains(&s.radius),
                format!("스킬 {id}: radius 는 0~{MAX_SKILL_RADIUS}m"),
            );
        }
        for (table, entries) in &r.loot {
            for e in entries {
                check(
                    r.items.contains_key(&e.item),
                    format!("드롭 테이블 {table}: 없는 아이템 {}", e.item),
                );
            }
        }
        for (id, u) in &r.actors {
            check(*id != 0, String::from("액터 번호 0 은 '기본값' 예약"));
            let finite = [u.move_speed, u.aggro_range, u.leash_range]
                .iter()
                .all(|v| v.is_finite() && *v >= 0.0);
            check(finite, format!("액터 {id}: 속도·거리는 0 이상의 수"));
            check(
                u.respawn_ms <= MAX_RESPAWN_MS,
                format!("액터 {id}: respawn_ms 는 {MAX_RESPAWN_MS} 이하 (1시간)"),
            );
            if let Some(skill) = u.basic_attack {
                check(
                    r.skills.contains_key(&skill),
                    format!("액터 {id}: 없는 스킬 {skill}"),
                );
                // 레벨이 올라도 MP 가 늘지 않는데 비용이 최대 MP 보다 크면 영영 칠 수 없다 —
                // AI 가 사거리 안에서 서서 기다리기만 한다.
                if let Some(s) = r.skills.get(&skill) {
                    // 회복 스킬을 기본 공격으로 두면 AI 가 적에게 쓰려다 매번 거절된다.
                    check(
                        s.heal.is_zero(),
                        format!("액터 {id}: 기본 공격 스킬 {skill} 이(가) 회복 스킬"),
                    );
                    // MP 가 수식이면 레벨마다 달라 미리 볼 수 없다 — 숫자일 때만 본다.
                    let mp = s.mp_cost.fixed().unwrap_or(0);
                    check(
                        mp <= u.max_mp || u.growth.max_mp > 0,
                        format!(
                            "액터 {id}: 기본 공격 스킬 {skill} 의 MP {mp} 이(가) 최대 MP {} 보다 커서 쓸 수 없음",
                            u.max_mp
                        ),
                    );
                }
            }
            check(
                u.skills.len() <= MAX_HOTBAR,
                format!("액터 {id}: 단축키 스킬은 {MAX_HOTBAR}개까지 (숫자키 1~9)"),
            );
            for (i, skill) in u.skills.iter().enumerate() {
                match r.skills.get(skill) {
                    None => check(
                        false,
                        format!("액터 {id}: 단축키 {}: 없는 스킬 {skill}", i + 1),
                    ),
                    // 기본 공격과 같은 이유 — 영영 못 쓰는 칸은 저작 실수다.
                    Some(s) => {
                        let mp = s.mp_cost.fixed().unwrap_or(0);
                        check(
                            mp <= u.max_mp || u.growth.max_mp > 0,
                            format!(
                                "액터 {id}: 단축키 {} 스킬 {skill} 의 MP {mp} 이(가) 최대 MP {} 보다 커서 쓸 수 없음",
                                i + 1,
                                u.max_mp
                            ),
                        );
                    }
                }
                check(
                    !u.skills[..i].contains(skill),
                    format!("액터 {id}: 단축키에 스킬 {skill} 이(가) 두 번 있음"),
                );
            }
            if let Some(table) = u.loot {
                check(
                    r.loot.contains_key(&table),
                    format!("액터 {id}: 없는 드롭 테이블 {table}"),
                );
            }
            if let Some(path) = &u.script {
                check(
                    script_path_ok(path),
                    format!(
                        "액터 {id}: 스크립트 경로 '{path}' — data/ 기준 상대 경로, 소문자, '/' 구분, .rhai"
                    ),
                );
            }
            // 이름이 없으면 인스펙터 드롭다운에 번호만 나온다 — 저작에 쓸 수 없다.
            check(
                d.actors.contains_key(id),
                format!("액터 {id}: display.ron 에 이름이 없음"),
            );
        }
        for kind in [
            MarkerKindFile::Player,
            MarkerKindFile::Npc,
            MarkerKindFile::Monster,
        ] {
            match r.default_actors.get(&kind) {
                Some(id) => check(
                    r.actors.contains_key(id),
                    format!("default_actors 의 {kind:?}: 없는 액터 {id}"),
                ),
                None => check(false, format!("default_actors 에 {kind:?} 가 없음")),
            }
        }
        for (id, look) in &d.actors {
            check(
                r.actors.contains_key(id),
                format!("표시 액터 {id}: rules.ron 에 수치가 없음"),
            );
            check(
                !look.name.trim().is_empty(),
                format!("표시 액터 {id}: 이름이 비어 있음"),
            );
            let (r_, g, b) = look.tint;
            check(
                [r_, g, b].iter().all(|c| (0.0..=1.0).contains(c)),
                format!("표시 액터 {id}: 색은 0~1"),
            );
        }
        check(
            r.skills.contains_key(&r.player_attack),
            format!("player_attack: 없는 스킬 {}", r.player_attack),
        );
        check(
            r.skills
                .get(&r.player_attack)
                .is_none_or(|s| s.heal.is_zero()),
            format!(
                "player_attack: 스킬 {} 이(가) 회복 스킬 — 클릭 공격에 쓸 수 없음",
                r.player_attack
            ),
        );
        for s in &r.starting_kit {
            check(
                r.items.contains_key(&s.item),
                format!("starting_kit: 없는 아이템 {}", s.item),
            );
        }
        for rel in &r.relations {
            check(
                rel.a != rel.b,
                format!("관계 ({}, {}): 같은 진영끼리는 정할 수 없음", rel.a, rel.b),
            );
        }
        for (id, item) in &r.items {
            if let ItemFile::Equipment {
                slot: SlotFile::Accessory(kind),
                ..
            } = item
            {
                check(
                    r.accessory_slots.get(kind).is_some_and(|n| *n > 0),
                    format!(
                        "아이템 {id}: 장신구 종류 {kind} 의 칸이 없음 (accessory_slots 에 칸 수를 적는다)"
                    ),
                );
            }
        }
        for kind in d.accessories.keys() {
            check(
                r.accessory_slots.contains_key(kind),
                format!("표시 장신구 {kind}: rules.ron 의 accessory_slots 에 없는 종류"),
            );
        }
        // 이펙트 (FX) — 가리키는 번호가 있어야 하고, 크기·색이 말이 되어야 한다.
        for (id, fx) in &d.effects {
            if let Some(l) = fx.light {
                let (r_, g, b) = l.color;
                check(
                    [r_, g, b, l.flicker]
                        .iter()
                        .all(|c| (0.0..=1.0).contains(c))
                        && l.radius > 0.0
                        && l.intensity >= 0.0,
                    format!("이펙트 {id}: light 의 색·flicker 는 0~1, radius 는 0 보다 크게"),
                );
            }
            check(
                !fx.sheet.trim().is_empty(),
                format!("이펙트 {id}: sheet 가 비었음"),
            );
            check(
                fx.size > 0.0,
                format!("이펙트 {id}: size 는 0 보다 커야 함"),
            );
            let (r_, g, b) = fx.color;
            check(
                [r_, g, b, fx.opacity]
                    .iter()
                    .all(|c| (0.0..=1.0).contains(c)),
                format!("이펙트 {id}: color·opacity 는 0~1"),
            );
        }
        for (id, look) in &d.skills {
            for fx in SkillFx::of(look).ids() {
                check(
                    d.effects.contains_key(&fx),
                    format!("표시 스킬 {id}: 이펙트 {fx} 가 effects 에 없음"),
                );
            }
        }
        let e = d.event_fx;
        for (what, fx) in [
            ("death", e.death),
            ("level_up", e.level_up),
            ("enhanced", e.enhanced),
            ("enhance_failed", e.enhance_failed),
        ] {
            if let Some(fx) = fx {
                check(
                    d.effects.contains_key(&fx),
                    format!("event_fx.{what}: 이펙트 {fx} 가 effects 에 없음"),
                );
            }
        }
        for (id, look) in &d.buffs {
            if let Some(fx) = look.aura_fx {
                check(
                    d.effects.contains_key(&fx),
                    format!("표시 버프 {id}: 이펙트 {fx} 가 effects 에 없음"),
                );
            }
        }
        for (id, look) in &d.items {
            let (r_, g, b) = look.color;
            check(
                [r_, g, b].iter().all(|c| (0.0..=1.0).contains(c)),
                format!("표시 아이템 {id}: 색은 0~1"),
            );
            // 외형 파츠는 입을 수 있는 것에만 — 소모품에 적으면 조용히 쓰이지 않는다.
            check(
                look.parts.is_empty()
                    || matches!(r.items.get(id), Some(ItemFile::Equipment { .. })),
                format!("표시 아이템 {id}: parts 는 장비에만 적을 수 있음"),
            );
            check(
                look.parts.iter().all(|p| p.slot.is_none()),
                format!(
                    "표시 아이템 {id}: 아이템 파츠에는 slot 을 적지 않음 (자리는 rules.ron 이 정한다)"
                ),
            );
        }
        for (id, look) in &d.skills {
            check(
                r.skills.contains_key(id),
                format!("표시 스킬 {id}: rules.ron 에 없는 스킬"),
            );
            check(
                !look.name.trim().is_empty(),
                format!("표시 스킬 {id}: 이름이 비어 있음"),
            );
        }
        for (id, look) in &d.factions {
            // 0 은 "진영 없음"(`FactionId::NONE`) — 이름을 붙이면 헷갈린다.
            check(*id != 0, String::from("표시 진영 0: '진영 없음' 예약 번호"));
            check(
                !look.name.trim().is_empty(),
                format!("표시 진영 {id}: 이름이 비어 있음"),
            );
        }
        // 스크립트 호출 (T5).
        for (id, c) in &r.script_calls {
            check(
                script_path_ok(&c.path) && !c.call.trim().is_empty(),
                format!(
                    "스크립트 호출 {id}: 경로 '{}' 또는 함수 이름이 잘못됨",
                    c.path
                ),
            );
        }
        // 버프 (R2b).
        for (id, b) in &r.buffs {
            check(
                (1..=MAX_RESPAWN_MS).contains(&b.duration_ms),
                format!("버프 {id}: duration_ms 는 1~1시간"),
            );
            check(
                (b.tick_hp == 0) == (b.tick_ms == 0),
                format!("버프 {id}: tick_ms 와 tick_hp 는 함께 적는다"),
            );
        }
        for (id, s) in &r.skills {
            if let Some(b) = s.buff {
                check(
                    r.buffs.contains_key(&b),
                    format!("스킬 {id}: 없는 버프 {b}"),
                );
            }
            for e in s.shape_errors(*id, |b| r.buffs.contains_key(&b)) {
                check(false, e);
            }
        }
        for (id, it) in &r.items {
            if let ItemFile::Consumable { buff: Some(b), .. } = it {
                check(
                    r.buffs.contains_key(b),
                    format!("아이템 {id}: 없는 버프 {b}"),
                );
            }
        }
        // 소리 (T8).
        check(
            (0.0..=1.0).contains(&d.sound.effect_volume)
                && (0.0..=1.0).contains(&d.sound.music_volume),
            String::from("sound: 음량은 0~1"),
        );
        for (key, path) in &d.sound.events {
            check(
                crate::sound::SoundEvent::ALL.iter().any(|e| e.key() == key),
                format!("sound: 모르는 일 '{key}'"),
            );
            check(
                crate::sound::sound_path_ok(path),
                format!("sound '{key}': 경로 '{path}' — 소문자·'/'·.ogg 또는 .wav"),
            );
        }
        for (id, path) in &d.sound.skills {
            check(r.skills.contains_key(id), format!("sound: 없는 스킬 {id}"));
            check(
                crate::sound::sound_path_ok(path),
                format!("sound 스킬 {id}: 경로 '{path}' — 소문자·'/'·.ogg 또는 .wav"),
            );
        }
        for (id, look) in &d.buffs {
            check(
                !look.name.trim().is_empty(),
                format!("표시 버프 {id}: 이름이 비어 있음"),
            );
        }
        check(
            (1..=100).contains(&r.revive.hp_percent)
                && r.revive.exp_loss_percent <= 100
                && r.revive.delay_ms <= MAX_RESPAWN_MS
                && r.revive.protect_ms <= MAX_RESPAWN_MS,
            String::from(
                "revive: hp_percent 는 1~100, exp_loss_percent 는 0~100, delay_ms·protect_ms 는 1시간 이하",
            ),
        );
        check(
            r.ground_item_ms <= MAX_RESPAWN_MS,
            String::from("ground_item_ms 는 1시간 이하"),
        );
        for e in [r.day_cycle.check(), d.day_night.check()] {
            check(e.is_ok(), e.err().unwrap_or_default());
        }
        let p = r.platformer;
        check(
            [
                p.gravity,
                p.jump_speed,
                p.max_fall_speed,
                p.climb_speed,
                p.body.0,
                p.body.1,
            ]
            .iter()
            .all(|v| v.is_finite() && *v > 0.0),
            String::from("platformer: 모든 값은 0 보다 커야 한다"),
        );
        let equipment: Vec<EquipRef<'_>> = r
            .items
            .iter()
            .filter_map(|(id, i)| i.equip_ref(*id))
            .collect();
        errors.extend(class_file::validate(
            r.stats_block(),
            &r.classes,
            &equipment,
            |s| r.skills.contains_key(&s),
        ));
        for id in d.classes.keys().filter(|id| !r.classes.contains_key(id)) {
            errors.push(format!("표시 직업 {id}: rules.ron 에 없는 직업"));
        }
        // 종족 — 진영은 이름이 있어야 고르기 화면에 나오고, 스탯은 stats.base 에 있어야 한다.
        for (id, race) in &r.races {
            for f in race.factions.iter().filter(|f| !d.factions.contains_key(f)) {
                errors.push(format!(
                    "종족 {id}: 진영 {f} 의 이름이 display.ron 의 factions 에 없음"
                ));
            }
            for name in race
                .stats
                .keys()
                .filter(|n| r.stats_block().is_none_or(|s| !s.base_has(n)))
            {
                errors.push(format!(
                    "종족 {id}: 스탯 '{name}' 이(가) rules.ron 의 stats.base 에 없음"
                ));
            }
        }
        for id in d.races.keys().filter(|id| !r.races.contains_key(id)) {
            errors.push(format!("표시 종족 {id}: rules.ron 에 없는 종족"));
        }
        for (id, look) in &d.items {
            for p in &look.parts {
                if let Some(race) = p.race.filter(|race| !r.races.contains_key(race)) {
                    errors.push(format!("아이템 {id} 파츠 {}: 없는 종족 {race}", p.sheet));
                }
            }
            if let Some(icon) = &look.icon
                && let Err(e) = crate::screen::check_image_path(&icon.image)
            {
                errors.push(format!("아이템 {id} 아이콘: {e}"));
            }
        }
        for name in d
            .stats
            .keys()
            .filter(|n| r.stats_block().is_none_or(|s| !s.base_has(n)))
        {
            errors.push(format!(
                "표시 스탯 '{name}': rules.ron 의 stats.base 에 없음"
            ));
        }
        // 조건·효과가 가리키는 번호 — 트리거·스킬·레시피·퀘스트가 함께 본다.
        let item_exists = |i: u32| r.items.contains_key(&i);
        let actor_exists = |a: u32| r.actors.contains_key(&a);
        let skill_exists = |s: u32| r.skills.contains_key(&s);
        let quest_exists = |q: u32| r.quests.contains_key(&q);
        let loot_exists = |t: u32| r.loot.contains_key(&t);
        let buff_exists = |b: u32| r.buffs.contains_key(&b);
        let script_exists = |c: u32| r.script_calls.contains_key(&c);
        let known = trigger_file::Known {
            item: &item_exists,
            actor: &actor_exists,
            skill: &skill_exists,
            quest: &quest_exists,
            loot: &loot_exists,
            buff: &buff_exists,
            script: &script_exists,
        };
        errors.extend(trigger_file::validate(&r.triggers, &known));
        errors.extend(trigger_file::validate_achievements(&r.achievements, &known));
        if let Some(id) = r
            .triggers
            .keys()
            .find(|id| **id >= trigger_file::ACHIEVEMENT_TRIGGER_BASE)
        {
            errors.push(format!(
                "트리거 {id}: 번호는 {} 미만 (그 위는 업적 자리)",
                trigger_file::ACHIEVEMENT_TRIGGER_BASE
            ));
        }
        for (id, look) in &d.achievements {
            if !r.achievements.contains_key(id) {
                errors.push(format!("표시 업적 {id}: rules.ron 에 없는 업적"));
            }
            if look.name.trim().is_empty() {
                errors.push(format!("표시 업적 {id}: 이름이 비어 있음"));
            }
        }
        errors.extend(quest_file::validate(&r.quests, &known));
        // 스킬의 R3 칸 — 레벨 수식·부착 규칙.
        let stat_names: Vec<String> = r
            .stats_block()
            .map(|s| s.names().to_vec())
            .unwrap_or_default();
        for (id, s) in &r.skills {
            errors.extend(skill_file::validate(
                &s.level_ref(*id),
                &stat_names,
                |c| r.classes.contains_key(&c),
                &known,
            ));
        }
        for (id, item) in &r.items {
            if let ItemFile::SkillBook { skill, .. } = item
                && !r.skills.contains_key(skill)
            {
                errors.push(format!("아이템 {id}: 스킬북이 없는 스킬 {skill} 을 가리킴"));
            }
        }
        let exp_curve = match skill_file::exp_curve(&r.exp_curve) {
            Ok(curve) => curve,
            Err(e) => {
                errors.push(e);
                None
            }
        };
        // 재화·상점·NPC 기능 (R4).
        let default_currency = (r.default_currency != 0).then_some(r.default_currency);
        let trade = TradeRefs {
            currencies: &r.currencies,
            default_currency,
            shops: &r.shops,
            crafts: &r.crafts,
            teleports: &r.teleports,
            quest_exists: &|q| r.quests.contains_key(&q),
        };
        for (id, craft) in &r.crafts {
            for (i, recipe) in craft.recipes.iter().enumerate() {
                let mut err =
                    |m: String| errors.push(format!("제작 {id}: 레시피 {i}: requires — {m}"));
                trigger_file::check_condition(&recipe.requires, 0, &known, &mut err);
            }
        }
        for id in r.hand_crafts.iter().filter(|c| !r.crafts.contains_key(c)) {
            errors.push(format!("hand_crafts: 없는 제작 표 {id}"));
        }
        let uses_default = r.starting_currency > 0
            || r.items.values().any(|i| i.value() > 0)
            || r.actors.values().any(|u| u.bounty > 0);
        errors.extend(trade_file::validate(&trade, uses_default, |i| {
            r.items.contains_key(&i)
        }));
        for (id, u) in &r.actors {
            errors.extend(trade_file::validate_services(*id, &u.services, &trade));
        }
        for id in d.quests.keys().filter(|q| !r.quests.contains_key(q)) {
            errors.push(format!("표시 퀘스트 {id}: rules.ron 에 없는 퀘스트"));
        }
        for id in d.currencies.keys().filter(|c| !r.currencies.contains(c)) {
            errors.push(format!("표시 재화 {id}: rules.ron 의 currencies 에 없음"));
        }
        // 샌드박스 표 — 블록·날씨·바이옴·스폰 규칙·필드보스·특성·스킬 조합.
        let block_items: Vec<(u32, u16)> = r
            .items
            .iter()
            .filter_map(|(id, i)| match i {
                ItemFile::Block { block, .. } => Some((*id, *block)),
                _ => None,
            })
            .collect();
        let looks = crate::sandbox_file::Looks {
            blocks: &d.blocks,
            weather: &d.weather,
            biomes: &d.biomes,
            traits: &d.traits,
            field_bosses: &d.field_bosses,
        };
        errors.extend(crate::sandbox_file::validate(
            &r.sandbox(),
            &looks,
            &known,
            &block_items,
        ));
        if !(r.reach == 0.0 || (r.reach.is_finite() && r.reach > 0.0)) {
            errors.push(String::from("reach 는 0(기본값) 또는 0 보다 큰 수"));
        }
        // 장비는 제작으로만 — 다른 경로로 장비가 들어오면 데이터 실수다.
        if r.equipment_craft_only {
            let equip = |i: &u32| matches!(r.items.get(i), Some(ItemFile::Equipment { .. }));
            for (table, entries) in &r.loot {
                for e in entries.iter().filter(|e| equip(&e.item)) {
                    errors.push(format!(
                        "장비는 제작으로만: 드롭 표 {table} 에 장비 {}",
                        e.item
                    ));
                }
            }
            for (shop, s) in &r.shops {
                for g in s.goods.iter().filter(|g| equip(&g.item)) {
                    errors.push(format!("장비는 제작으로만: 상점 {shop} 에 장비 {}", g.item));
                }
            }
            for s in r.starting_kit.iter().filter(|s| equip(&s.item)) {
                errors.push(format!("장비는 제작으로만: 시작 소지품에 장비 {}", s.item));
            }
        }
        if !errors.is_empty() {
            return Err(format!("게임 데이터 오류 — {}", errors.join(" / ")));
        }
        let built = class_file::build(r.stats_block(), &r.classes);
        let actor_def = |a: u32| {
            r.actors.get(&a).map(|u| UnitDef {
                actor: ActorType(a),
                bounty: (u.bounty > 0).then(|| trade_file::price(default_currency, u.bounty)),
                ..u.into()
            })
        };
        let sandbox = crate::sandbox_file::build(&r.sandbox(), &actor_def);
        // 다른 레벨로 가는 목적지의 레벨 이름 — 처음 나온 순서대로 1, 2, 3 … (R4-2).
        let mut travel_levels: Vec<String> = Vec::new();
        for t in r.teleports.values() {
            for d in &t.destinations {
                let level = d.level.trim();
                if !level.is_empty() && !travel_levels.iter().any(|l| l == level) {
                    travel_levels.push(level.to_owned());
                }
            }
        }

        // 장비 (`nexus_sim::gear`) — 스탯 이름 → 번호, 버프 번호 → 이름(정보 글).
        let stat_index = |name: &str| class_file::stat_index(r.stats_block(), name);
        let buff_label = |id: u32| {
            d.buffs
                .get(&id)
                .map_or_else(|| format!("버프 #{id}"), |b| format!("{} 걸기", b.name))
        };

        Ok(Self {
            seed: r.seed,
            relations: r
                .relations
                .iter()
                .map(|x| (FactionId(x.a), FactionId(x.b), x.relation.into()))
                .collect(),
            skills: r
                .skills
                .iter()
                .map(|(id, s)| (SkillId(*id), s.to_def()))
                .collect(),
            items: r
                .items
                .iter()
                .map(|(id, i)| (ItemId(*id), i.clone().into()))
                .collect(),
            loot: r
                .loot
                .iter()
                .map(|(id, entries)| {
                    (
                        LootTableId(*id),
                        entries
                            .iter()
                            .map(|e| LootEntry {
                                item: ItemId(e.item),
                                count: e.count,
                                chance_per_mille: e.chance_per_mille,
                            })
                            .collect(),
                    )
                })
                .collect(),
            actors: r
                .actors
                .iter()
                .map(|(id, u)| {
                    let def = UnitDef {
                        actor: ActorType(*id),
                        bounty: (u.bounty > 0)
                            .then(|| trade_file::price(default_currency, u.bounty)),
                        ..u.into()
                    };
                    (ActorId::new(*id), def)
                })
                .collect(),
            default_actors: r
                .default_actors
                .iter()
                .map(|(k, id)| (*k, ActorId::new(*id)))
                .collect(),
            player_attack: SkillId(r.player_attack),
            starting_kit: r
                .starting_kit
                .iter()
                .map(|s| (ItemId(s.item), s.count))
                .collect(),
            looks: d
                .items
                .into_iter()
                .map(|(id, l)| {
                    let (r_, g, b) = l.color;
                    (
                        id,
                        ItemLook {
                            parts: l.parts.iter().map(PartLookFile::to_ref).collect(),
                            name: l.name,
                            color: [r_, g, b, 1.0],
                            icon: l.icon,
                        },
                    )
                })
                .collect(),
            actor_looks: d
                .actors
                .into_iter()
                .map(|(id, l)| {
                    let (r_, g, b) = l.tint;
                    (
                        ActorId::new(id),
                        ActorLook {
                            name: l.name,
                            sheet: (!l.sheet.is_empty()).then_some(l.sheet),
                            tint: [r_, g, b, 1.0],
                            profile: l.profile,
                            parts: l.parts.iter().map(PartLookFile::to_ref).collect(),
                            views: l.views,
                            models: l.models,
                        },
                    )
                })
                .collect(),
            script_calls: r
                .script_calls
                .iter()
                .map(|(id, c)| (*id, (c.path.clone(), c.call.clone())))
                .collect(),
            actor_scripts: r
                .actors
                .iter()
                .filter_map(|(id, u)| Some((ActorId::new(*id), u.script.clone()?)))
                .collect(),
            actor_skills: r
                .actors
                .iter()
                .filter(|(_, u)| !u.skills.is_empty())
                .map(|(id, u)| {
                    (
                        ActorId::new(*id),
                        u.skills.iter().copied().map(SkillId).collect(),
                    )
                })
                .collect(),
            skill_names: d
                .skills
                .iter()
                .map(|(id, l)| (SkillId(*id), l.name.clone()))
                .collect(),
            skill_looks: d
                .skills
                .iter()
                .map(|(id, l)| (SkillId(*id), (l.description.clone(), l.icon.clone())))
                .collect(),
            effects: d.effects.clone(),
            event_fx: d.event_fx,
            skill_fx: d
                .skills
                .iter()
                .map(|(id, l)| (SkillId(*id), SkillFx::of(l)))
                .filter(|(_, fx)| *fx != SkillFx::default())
                .collect(),
            buff_auras: d
                .buffs
                .iter()
                .filter_map(|(id, l)| Some((BuffId(*id), l.aura_fx?)))
                .collect(),
            buffs: r
                .buffs
                .iter()
                .map(|(id, b)| (BuffId(*id), BuffDef::from(*b)))
                .collect(),
            sound: d.sound.clone(),
            buff_looks: d
                .buffs
                .iter()
                .map(|(id, l)| (BuffId(*id), (l.name.clone(), l.color)))
                .collect(),
            skill_buffs: r
                .skills
                .iter()
                .filter_map(|(id, s)| s.buff.map(|b| (SkillId(*id), BuffId(b))))
                .collect(),
            skill_projectiles: r
                .skills
                .iter()
                .filter(|(_, s)| s.projectile_speed > 0)
                .map(|(id, s)| (SkillId(*id), s.projectile_speed as f32))
                .collect(),
            item_buffs: r
                .items
                .iter()
                .filter_map(|(id, it)| match it {
                    ItemFile::Consumable { buff: Some(b), .. } => Some((ItemId(*id), BuffId(*b))),
                    _ => None,
                })
                .collect(),
            faction_names: d
                .factions
                .iter()
                .map(|(id, l)| (*id, l.name.clone()))
                .collect(),
            ground_item_lifetime: (r.ground_item_ms > 0)
                .then(|| Duration::from_millis(u64::from(r.ground_item_ms))),
            platformer: r.platformer.to_sim(),
            day_cycle: r.day_cycle,
            day_night: d.day_night,
            revive: RevivePolicy {
                delay: Duration::from_millis(u64::from(r.revive.delay_ms)),
                hp_per_mille: r.revive.hp_percent * 10,
                exp_loss_per_mille: r.revive.exp_loss_percent * 10,
                protect_ms: r.revive.protect_ms,
            },
            script_sources: BTreeMap::new(),
            triggers: {
                let player = r
                    .default_actors
                    .get(&MarkerKindFile::Player)
                    .copied()
                    .unwrap_or(1);
                let mut t = trigger_file::to_sim(&r.triggers);
                t.extend(trigger_file::achievements_to_sim(
                    &r.achievements,
                    ActorType(player),
                ));
                t
            },
            stat_rules: built.as_ref().map(|(rules, _)| rules.clone()),
            classes: built.map(|(_, c)| c).unwrap_or_default(),
            class_skills: r
                .classes
                .iter()
                .filter(|(_, c)| !c.skills.is_empty())
                .map(|(id, c)| (ClassId(*id), c.skills.iter().map(|s| SkillId(*s)).collect()))
                .collect(),
            class_basic_attacks: r
                .classes
                .iter()
                .filter_map(|(id, c)| Some((ClassId(*id), SkillId(c.basic_attack?))))
                .collect(),
            class_looks: d
                .classes
                .iter()
                .map(|(id, l)| (ClassId(*id), (l.name.clone(), l.description.clone())))
                .collect(),
            races: r
                .races
                .iter()
                .map(|(id, race)| {
                    let look = d.races.get(id);
                    let index = |name: &str| {
                        r.stats_block()
                            .and_then(|s| s.names().iter().position(|b| b == name))
                    };
                    let mut stats = Vec::new();
                    for (name, add) in &race.stats {
                        if let Some(i) = index(name) {
                            if stats.len() <= i {
                                stats.resize(i + 1, 0);
                            }
                            stats[i] = *add;
                        }
                    }
                    RaceInfo {
                        id: nexus_sim::RaceId(*id),
                        name: look.map_or_else(|| format!("종족 #{id}"), |l| l.name.clone()),
                        description: look.map(|l| l.description.clone()).unwrap_or_default(),
                        factions: race.factions.iter().map(|f| FactionId(*f)).collect(),
                        templates: look.map(|l| l.templates.clone()).unwrap_or_default(),
                        concept: look.and_then(|l| l.concept),
                        models: look.map(|l| l.models.clone()).unwrap_or_default(),
                        def: nexus_sim::RaceDef { stats },
                    }
                })
                .collect(),
            stat_names: d
                .stats
                .iter()
                .map(|(k, l)| (k.clone(), l.name.clone()))
                .collect(),
            skill_rules: r
                .skills
                .iter()
                .filter_map(|(id, s)| {
                    Some((
                        SkillId(*id),
                        skill_file::rules(&s.level_ref(*id), &stat_names)?,
                    ))
                })
                .collect(),
            exp_curve,
            shops: r
                .shops
                .iter()
                .map(|(id, s)| (ShopId(*id), trade_file::shop(s, default_currency)))
                .collect(),
            services: r
                .actors
                .iter()
                .filter(|(_, u)| !u.services.is_empty())
                .map(|(id, u)| {
                    (
                        ActorId::new(*id),
                        trade_file::services(&u.services, default_currency),
                    )
                })
                .collect(),
            item_prices: r
                .items
                .iter()
                .filter(|(_, i)| i.value() > 0)
                .map(|(id, i)| (ItemId(*id), trade_file::price(default_currency, i.value())))
                .collect(),
            starting_currency: (r.starting_currency > 0)
                .then(|| trade_file::price(default_currency, r.starting_currency)),
            default_currency: default_currency.map(CurrencyId),
            currency_names: d
                .currencies
                .iter()
                .map(|(id, l)| (*id, l.name.clone()))
                .collect(),
            accessory_slots: r
                .accessory_slots
                .iter()
                .map(|(k, n)| (AccessoryKind(*k), *n))
                .collect(),
            accessory_names: d
                .accessories
                .iter()
                .map(|(k, l)| (*k, l.name.clone()))
                .collect(),
            crafts: r
                .crafts
                .iter()
                .map(|(id, c)| (CraftId(*id), trade_file::craft(c, default_currency)))
                .collect(),
            hand_crafts: r.hand_crafts.iter().map(|c| CraftId(*c)).collect(),
            teleports: r
                .teleports
                .iter()
                .map(|(id, t)| {
                    (
                        TeleportId(*id),
                        trade_file::teleport(t, default_currency, |level| {
                            travel_levels
                                .iter()
                                .position(|l| l == level)
                                .map_or(0, |i| u32::try_from(i + 1).unwrap_or(0))
                        }),
                    )
                })
                .collect(),
            travel_levels: travel_levels.clone(),
            destination_names: d.teleports.clone(),
            quests: quest_file::to_sim(&r.quests),
            quest_looks: d.quests.clone(),
            sandbox,
            reach: (r.reach, r.work_ms),
            block_looks: d
                .blocks
                .iter()
                .map(|(id, l)| {
                    let (r_, g, b) = l.color;
                    (*id, (l.name.clone(), [r_, g, b, 1.0]))
                })
                .collect(),
            weather_looks: d
                .weather
                .iter()
                .map(|(id, l)| (*id, (l.name.clone(), [l.tint.0, l.tint.1, l.tint.2])))
                .collect(),
            biome_names: d
                .biomes
                .iter()
                .map(|(id, l)| (*id, l.name.clone()))
                .collect(),
            trait_looks: d
                .traits
                .iter()
                .map(|(id, l)| (*id, (l.name.clone(), l.description.clone())))
                .collect(),
            trait_icons: d
                .traits
                .iter()
                .filter_map(|(id, l)| Some((*id, l.icon.clone()?)))
                .collect(),
            boss_texts: d
                .field_bosses
                .iter()
                .map(|(id, l)| (*id, l.stages.clone()))
                .collect(),
            achievements: r
                .achievements
                .keys()
                .map(|id| {
                    let (name, desc) = d.achievements.get(id).map_or_else(
                        || (format!("업적 #{id}"), String::new()),
                        |l| (l.name.clone(), l.description.clone()),
                    );
                    (*id, name, desc)
                })
                .collect(),
            equip_rules: equipment
                .iter()
                .filter(|e| !e.stats.is_empty() || !e.classes.is_empty())
                .map(|e| (ItemId(e.item), class_file::equip_rules(r.stats_block(), e)))
                .collect(),
            item_powers: r
                .items
                .iter()
                .filter_map(|(id, i)| match i {
                    ItemFile::Equipment { power: Some(p), .. } => {
                        Some((ItemId(*id), p.to_sim(&stat_index)))
                    }
                    _ => None,
                })
                .collect(),
            enchants: r
                .enchants
                .iter()
                .map(|(id, e)| {
                    (
                        nexus_sim::EnchantId(*id),
                        nexus_sim::EnchantDef {
                            scroll: e.scroll.map(ItemId),
                            slots: e.slots.iter().map(|s| (*s).into()).collect(),
                            power: e.power.to_sim(&stat_index),
                        },
                    )
                })
                .collect(),
            sockets: r
                .enchant_sockets
                .map_or_else(nexus_sim::SocketRule::default, |s| nexus_sim::SocketRule {
                    base: s.base.max(1),
                    every: s.every,
                }),
            enhance: r.enhance.as_ref().map(|e| nexus_sim::EnhanceDef {
                attack_per_level: e.attack_per_level,
                defense_per_level: e.defense_per_level,
                protect: e.protect.map(ItemId),
                steps: e
                    .steps
                    .iter()
                    .map(|s| nexus_sim::EnhanceStep {
                        chance_per_mille: s.chance.min(1000),
                        price: (s.price > 0).then(|| trade_file::price(default_currency, s.price)),
                        materials: s.materials.iter().map(|&(i, n)| (ItemId(i), n)).collect(),
                        fail: match s.fail {
                            EnhanceFailFile::Keep => nexus_sim::EnhanceFail::Keep,
                            EnhanceFailFile::Down => nexus_sim::EnhanceFail::Down,
                            EnhanceFailFile::Destroy => nexus_sim::EnhanceFail::Destroy,
                        },
                    })
                    .collect(),
            }),
            power_lines: r
                .items
                .iter()
                .filter_map(|(id, i)| match i {
                    ItemFile::Equipment { power: Some(p), .. } => {
                        Some((*id, p.describe(&buff_label)))
                    }
                    _ => None,
                })
                .collect(),
            enchant_looks: r
                .enchants
                .iter()
                .map(|(id, e)| {
                    let name = d
                        .enchants
                        .get(id)
                        .map_or_else(|| format!("인챈트 #{id}"), |l| l.name.clone());
                    (*id, (name, e.power.describe(&buff_label)))
                })
                .collect(),
        })
    }

    /// 액터들이 가리키는 스크립트 본문을 읽어 둔다. `read` 는 경로(`data/` 기준)를 받아
    /// 본문을, 없으면 `None` 을 돌려준다 — 파일을 읽는 방법은 호출한 쪽이 정한다.
    fn with_scripts(
        mut self,
        read: impl Fn(&str) -> Result<Option<String>, String>,
    ) -> Result<Self, String> {
        let paths: BTreeSet<&String> = self
            .actor_scripts
            .values()
            .chain(self.script_calls.values().map(|(p, _)| p))
            .collect();
        let mut errors = Vec::new();
        let mut sources = BTreeMap::new();
        for path in paths {
            match read(path) {
                Ok(Some(text)) => {
                    sources.insert(path.clone(), text);
                }
                Ok(None) => errors.push(format!("스크립트 {DATA_DIR}/{path} 가 없음")),
                Err(e) => errors.push(e),
            }
        }
        if !errors.is_empty() {
            return Err(format!("게임 데이터 오류 — {}", errors.join(" / ")));
        }
        self.script_sources = sources;
        Ok(self)
    }

    /// 액터 타입의 스크립트 경로 (`data/` 기준). 없으면 스크립트 없는 액터.
    pub(crate) fn actor_script(&self, actor: ActorId) -> Option<&str> {
        self.actor_scripts.get(&actor).map(String::as_str)
    }

    /// 읽어 둔 스크립트 `(경로, 본문)` — 경로 순.
    /// 효과가 부르는 함수들 (T5) — `(번호, 경로, 함수)`.
    pub(crate) fn script_calls(&self) -> impl Iterator<Item = (u32, &str, &str)> {
        self.script_calls
            .iter()
            .map(|(id, (p, c))| (*id, p.as_str(), c.as_str()))
    }

    pub(crate) fn script_sources(&self) -> impl Iterator<Item = (&str, &str)> {
        self.script_sources
            .iter()
            .map(|(p, s)| (p.as_str(), s.as_str()))
    }

    /// 규칙을 시뮬레이션 월드에 등록한다 (설정 작업).
    pub(crate) fn install(&self, world: &mut SimWorld) {
        world.set_seed(self.seed);
        world.set_ground_item_lifetime(self.ground_item_lifetime);
        for &(a, b, relation) in &self.relations {
            world.set_relation(a, b, relation);
        }
        for (id, def) in &self.skills {
            world.define_skill(*id, def.clone());
        }
        for &(id, def) in &self.items {
            world.define_item(id, def);
        }
        world.set_accessory_slots(self.accessory_slots.iter().copied());
        for &(id, def) in &self.buffs {
            world.define_buff(id, def);
        }
        for &(skill, speed) in &self.skill_projectiles {
            world.define_skill_projectile(skill, speed);
        }
        for &(skill, buff) in &self.skill_buffs {
            world.define_skill_buff(skill, buff);
        }
        for &(item, buff) in &self.item_buffs {
            world.define_item_buff(item, buff);
        }
        for (id, entries) in &self.loot {
            world.define_loot(*id, entries.clone());
        }
        for (id, def) in &self.triggers {
            world.define_trigger(*id, def.clone());
        }
        if let Some(rules) = &self.stat_rules {
            world.set_stat_rules(rules.clone());
        }
        for (id, def) in &self.classes {
            world.define_class(*id, def.clone());
        }
        for race in &self.races {
            world.define_race(race.id, race.def.clone());
        }
        for (id, rules) in &self.equip_rules {
            world.define_equip_rules(*id, rules.clone());
        }
        for (id, p) in &self.item_powers {
            world.define_item_power(*id, p.clone());
        }
        for (id, e) in &self.enchants {
            world.define_enchant(*id, e.clone());
        }
        world.set_enhance(self.enhance.clone());
        world.set_sockets(self.sockets);
        for (id, rules) in &self.skill_rules {
            world.define_skill_rules(*id, rules.clone());
        }
        if let Some(curve) = &self.exp_curve {
            world.set_exp_curve(curve.clone());
        }
        for (id, shop) in &self.shops {
            world.define_shop(*id, shop.clone());
        }
        for (actor, list) in &self.services {
            world.define_services(ActorType(actor.raw()), list.clone());
        }
        for &(item, price) in &self.item_prices {
            world.define_item_price(item, price);
        }
        for (id, def) in &self.crafts {
            world.define_craft(*id, def.clone());
        }
        world.set_hand_crafts(self.hand_crafts.clone());
        for (id, def) in &self.teleports {
            world.define_teleport(*id, def.clone());
        }
        for (id, def) in &self.quests {
            world.define_quest(*id, def.clone());
        }
        // 샌드박스 — 블록·날씨·바이옴·스폰 규칙·특성·스킬 조합. 바이옴은 레벨이 고른다(`set_biome`).
        let s = &self.sandbox;
        for &(id, def) in &s.blocks {
            world.define_block(id, def);
        }
        world.set_natural_block(s.natural_block);
        let (reach, work) = self.reach;
        world.set_reach(
            if reach > 0.0 {
                reach
            } else {
                nexus_sim::DEFAULT_REACH
            },
            if work > 0 {
                work
            } else {
                nexus_sim::DEFAULT_WORK_MS
            },
        );
        for (id, def) in &s.weathers {
            world.define_weather(*id, def.clone());
        }
        for (id, def) in &s.biomes {
            world.define_biome(*id, def.clone());
        }
        for (id, def) in &s.traits {
            world.define_trait(*id, def.clone());
        }
        for (id, def) in &s.fusions {
            world.define_fusion(*id, def.clone());
        }
    }

    /// 스폰 규칙을 등록한다 — 플레이어를 세운 **뒤에** (첫 판정 시각이 등록 시각 기준이다).
    pub(crate) fn install_spawn_rules(&self, world: &mut SimWorld) {
        for (id, def) in &self.sandbox.spawn_rules {
            world.define_spawn_rule(*id, def.clone());
        }
    }

    // ── 샌드박스 표시 (sandbox_file) ──────────────────────────────────────────

    pub(crate) fn block_name(&self, id: nexus_sim::BlockId) -> String {
        self.block_looks
            .get(&id.0)
            .map_or_else(|| format!("블록 #{}", id.0), |l| l.0.clone())
    }

    /// 블록 색 — 표시 데이터에 없으면 회색.
    pub(crate) fn block_color(&self, id: nexus_sim::BlockId) -> Option<[f32; 4]> {
        self.block_looks.get(&id.0).map(|l| l.1)
    }

    pub(crate) fn weather_name(&self, id: nexus_sim::WeatherId) -> String {
        self.weather_looks
            .get(&id.0)
            .map_or_else(|| format!("날씨 #{}", id.0), |l| l.0.clone())
    }

    /// 날씨가 하늘에 곱하는 색 — 없으면 흰색.
    pub(crate) fn weather_tint(&self, id: nexus_sim::WeatherId) -> [f32; 3] {
        self.weather_looks.get(&id.0).map_or([1.0; 3], |l| l.1)
    }

    pub(crate) fn biome_name(&self, id: nexus_sim::BiomeId) -> String {
        self.biome_names
            .get(&id.0)
            .cloned()
            .unwrap_or_else(|| format!("바이옴 #{}", id.0))
    }

    /// 특성 `(이름, 설명)`.
    pub(crate) fn trait_look(&self, id: nexus_sim::TraitId) -> (String, String) {
        self.trait_looks
            .get(&id.0)
            .cloned()
            .unwrap_or_else(|| (format!("특성 #{}", id.0), String::new()))
    }

    /// 특성 아이콘 — 특성창 칸 그림.
    pub(crate) fn trait_icon(&self, id: nexus_sim::TraitId) -> Option<&IconFile> {
        self.trait_icons.get(&id.0)
    }

    /// 필드보스 `(보스 액터, 흔적 플래그, 임계값)`.
    pub(crate) fn field_bosses(&self) -> &[(ActorType, nexus_sim::FlagId, Vec<i32>)] {
        &self.sandbox.field_bosses
    }

    /// 업적 `(번호, 이름, 설명)` — 번호 순. 달성 여부는 캐릭터 플래그 [`trigger_file::achievement_flag`].
    pub(crate) fn achievements(&self) -> &[(u32, String, String)] {
        &self.achievements
    }

    /// 도감 단계마다 드러나는 글.
    pub(crate) fn boss_texts(&self, actor: ActorType) -> &[String] {
        self.boss_texts.get(&actor.0).map_or(&[], Vec::as_slice)
    }

    /// 블록 아이템이 놓는 블록 — 블록 아이템이 아니면 `None`.
    pub(crate) fn block_of_item(&self, item: ItemId) -> Option<nexus_sim::BlockId> {
        self.items.iter().find_map(|(id, d)| match d.kind {
            SimItemKind::Block { block } if *id == item => Some(block),
            _ => None,
        })
    }

    // ── 재화 매니저용 읽기 (R7) — 표를 고치지 않고 보기만 한다 ────────────────

    pub(crate) fn shops(&self) -> &[(ShopId, ShopDef)] {
        &self.shops
    }

    pub(crate) fn crafts(&self) -> &[(CraftId, CraftDef)] {
        &self.crafts
    }

    pub(crate) fn teleports(&self) -> &[(TeleportId, TeleportDef)] {
        &self.teleports
    }

    /// 액터 타입별 NPC 기능.
    pub(crate) fn services(&self) -> &BTreeMap<ActorId, Vec<Service>> {
        &self.services
    }

    pub(crate) fn quests(&self) -> &[(nexus_sim::QuestId, nexus_sim::QuestDef)] {
        &self.quests
    }

    pub(crate) fn triggers(&self) -> &[(TriggerId, TriggerDef)] {
        &self.triggers
    }

    /// 스킬 부착 규칙 — 스토리보드가 습득 조건을 읽는다 (R8).
    pub(crate) fn skill_rules(&self) -> &[(SkillId, SkillRules)] {
        &self.skill_rules
    }

    pub(crate) fn loot_table(&self, id: LootTableId) -> Option<&[LootEntry]> {
        self.loot
            .iter()
            .find(|(t, _)| *t == id)
            .map(|(_, rows)| rows.as_slice())
    }

    /// 아이템 기본 값 — 상점이 사들일 때의 기준. 없으면 팔 수 없다.
    pub(crate) fn item_price(&self, item: ItemId) -> Option<Price> {
        self.item_prices
            .iter()
            .find(|(i, _)| *i == item)
            .map(|(_, p)| *p)
    }

    /// 새 게임의 시작 재화.
    pub(crate) fn starting_currency(&self) -> Option<Price> {
        self.starting_currency
    }

    /// 퀘스트 제목 — 표시 파일에 없으면 `퀘스트 #N` (R5).
    pub(crate) fn quest_title(&self, id: nexus_sim::QuestId) -> String {
        self.quest_looks
            .get(&id.0)
            .map_or_else(|| format!("퀘스트 #{}", id.0), |l| l.title.clone())
    }

    /// 퀘스트 설명 (없으면 빈 문자열).
    pub(crate) fn quest_description(&self, id: nexus_sim::QuestId) -> &str {
        self.quest_looks
            .get(&id.0)
            .map_or("", |l| l.description.as_str())
    }

    /// 액터 타입 이름 — 목표 글("슬라임 처치")에 쓴다.
    pub(crate) fn actor_type_name(&self, actor: nexus_sim::ActorType) -> String {
        self.actor_looks
            .get(&ActorId::new(actor.0))
            .map_or_else(|| format!("액터 #{}", actor.0), |l| l.name.clone())
    }

    /// `Event::Traveled` 의 `travel` 번호가 가리키는 레벨 이름 (R4-2).
    pub(crate) fn travel_level(&self, travel: u32) -> Option<&str> {
        let i = usize::try_from(travel.checked_sub(1)?).ok()?;
        self.travel_levels.get(i).map(String::as_str)
    }

    /// 목적지 이름 — 표시 파일에 없으면 `목적지 N`.
    pub(crate) fn destination_name(&self, teleport: TeleportId, index: usize) -> String {
        self.destination_names
            .get(&teleport.0)
            .and_then(|names| names.get(index))
            .cloned()
            .unwrap_or_else(|| format!("목적지 {}", index + 1))
    }

    /// 기본 재화 (R4). 없으면 재화가 없는 게임.
    pub(crate) fn default_currency(&self) -> Option<CurrencyId> {
        self.default_currency
    }

    /// 장착 칸의 화면 이름 — `무기`, `반지 2`. 같은 종류가 한 칸뿐이면 번호를 붙이지 않는다.
    pub(crate) fn slot_label(&self, pos: EquipPos, count: u8) -> String {
        let name = match pos.slot {
            EquipSlot::Weapon => "무기".to_owned(),
            EquipSlot::Head => "머리".to_owned(),
            EquipSlot::Body => "몸".to_owned(),
            EquipSlot::Hand => "손".to_owned(),
            EquipSlot::Shoes => "신발".to_owned(),
            EquipSlot::Legs => "하의".to_owned(),
            EquipSlot::Accessory(kind) => self.accessory_name(kind.0),
        };
        if count > 1 {
            format!("{name} {}", pos.index + 1)
        } else {
            name
        }
    }

    /// 장신구 종류 이름 — 표시 파일에 없으면 번호로.
    pub(crate) fn accessory_name(&self, kind: u16) -> String {
        accessory_name(&self.accessory_names, kind)
    }

    /// 재화 이름 — 표시 파일에 없으면 번호로.
    pub(crate) fn currency_name(&self, id: CurrencyId) -> String {
        self.currency_names
            .get(&id.0)
            .cloned()
            .unwrap_or_else(|| format!("재화 #{}", id.0))
    }

    /// 값을 사람이 읽을 글로 — `30 골드`.
    pub(crate) fn price_text(&self, price: Price) -> String {
        format!("{} {}", price.amount, self.currency_name(price.currency))
    }

    /// 직업 번호 — 번호 순 (R2). 비어 있으면 직업이 없는 게임이다.
    pub(crate) fn class_ids(&self) -> impl Iterator<Item = ClassId> + '_ {
        self.classes.iter().map(|(id, _)| *id)
    }

    /// 새 게임에서 따로 고르지 않았을 때의 직업 — 가장 작은 번호.
    pub(crate) fn default_class(&self) -> Option<ClassId> {
        self.class_ids().next()
    }

    pub(crate) fn has_class(&self, id: ClassId) -> bool {
        self.classes.iter().any(|(c, _)| *c == id)
    }

    /// 직업 이름. 표시 파일에 없으면 번호로.
    pub(crate) fn class_name(&self, id: ClassId) -> String {
        self.class_looks
            .get(&id)
            .map_or_else(|| format!("직업 #{}", id.0), |(n, _)| n.clone())
    }

    /// 종족 — 번호 순. 비면 종족이 없는 게임이다 (종족 고르기를 건너뛴다).
    pub(crate) fn races(&self) -> &[RaceInfo] {
        &self.races
    }

    pub(crate) fn race(&self, id: nexus_sim::RaceId) -> Option<&RaceInfo> {
        self.races.iter().find(|r| r.id == id)
    }

    /// 새 게임에서 고를 수 있는 진영 — 종족이 가리키는 진영을 처음 나온 순서로.
    /// 비면 진영 고르기를 건너뛴다.
    pub(crate) fn playable_factions(&self) -> Vec<FactionId> {
        let mut out: Vec<FactionId> = Vec::new();
        for f in self.races.iter().flat_map(|r| r.factions.iter()) {
            if !out.contains(f) {
                out.push(*f);
            }
        }
        out
    }

    /// 진영 이름. 표시 파일에 없으면 번호로.
    pub(crate) fn faction_name(&self, id: FactionId) -> String {
        self.faction_names
            .get(&id.0)
            .map_or_else(|| format!("진영 #{}", id.0), Clone::clone)
    }

    /// 아이템 아이콘. 없으면 색 네모로 그린다.
    pub(crate) fn item_icon(&self, id: ItemId) -> Option<&IconFile> {
        self.looks.get(&id.0).and_then(|l| l.icon.as_ref())
    }

    /// 직업의 단축키 스킬. 비어 있으면 액터 타입의 것을 쓴다.
    /// 직업이 정한 기본 공격 — 없으면 액터 타입의 것을 그대로 쓴다.
    pub(crate) fn class_basic_attack(&self, id: ClassId) -> Option<SkillId> {
        self.class_basic_attacks.get(&id).copied()
    }

    pub(crate) fn class_skills(&self, id: ClassId) -> Option<&[SkillId]> {
        self.class_skills.get(&id).map(Vec::as_slice)
    }

    /// 기본 스탯의 화면 이름 — 표시 파일에 없으면 규칙 이름 그대로.
    pub(crate) fn stat_name<'a>(&'a self, key: &'a str) -> &'a str {
        self.stat_names.get(key).map_or(key, String::as_str)
    }

    /// 마커가 실제로 쓸 액터 타입.
    ///
    /// 마커가 타입을 정하지 않았으면(`ActorId::DEFAULT` — 예전 존 파일도 그렇다) 종류별 기본값,
    /// 정했는데 데이터에 **없는 번호**면 역시 기본값으로 떨어진다 — 데이터를 고치는 동안
    /// 존 파일이 못 열리면 곤란하기 때문이다.
    pub(crate) fn resolve_actor(&self, actor: ActorId, kind: ItemKind) -> ActorId {
        if !actor.is_default() && self.actors.contains_key(&actor) {
            return actor;
        }
        // parse() 가 세 종류의 기본값이 다 있는지 확인했다.
        MarkerKindFile::of(kind)
            .and_then(|k| self.default_actors.get(&k))
            .copied()
            .unwrap_or(ActorId::DEFAULT)
    }

    /// 액터 타입의 유닛 수치.
    pub(crate) fn unit_def(&self, actor: ActorId) -> UnitDef {
        self.actors.get(&actor).copied().unwrap_or_default()
    }

    /// 액터 타입의 표시 정보 (이름·시트·색).
    pub(crate) fn actor_look(&self, actor: ActorId) -> Option<&ActorLook> {
        self.actor_looks.get(&actor)
    }

    /// 인스펙터 드롭다운에 쓸 목록 — `(번호, 이름, 수치)`, 번호 오름차순.
    ///
    /// 수치는 인스펙터가 **타입 값**으로 보여 주고, 덮어쓰기(P1-4)의 시작값으로도 쓴다.
    pub(crate) fn actor_catalog(&self) -> Vec<(ActorId, &str, UnitDef)> {
        self.actors
            .iter()
            .map(|(&id, def)| {
                let name = self
                    .actor_looks
                    .get(&id)
                    .map_or("이름 없음", |l| l.name.as_str());
                (id, name, *def)
            })
            .collect()
    }

    /// 마커 종류의 기본 액터 — 새 마커를 만들 때 쓴다.
    pub(crate) fn default_actor(&self, kind: ItemKind) -> ActorId {
        self.resolve_actor(ActorId::DEFAULT, kind)
    }

    /// 플레이어에게 시작 소지품을 준다.
    pub(crate) fn give_starting_kit(&self, world: &mut SimWorld, player: Entity) {
        for &(item, count) in &self.starting_kit {
            if !world.give_item(player, item, count) {
                eprintln!("시작 소지품 {} ×{count} 가 가방에 들어가지 않음", item.0);
            }
        }
        self.give_starting_currency(world, player);
    }

    /// 시작 재화 (R4) — 새 게임, 그리고 재화가 생기기 전의 저장으로 이어 할 때.
    pub(crate) fn give_starting_currency(&self, world: &mut SimWorld, player: Entity) {
        if let Some(p) = self.starting_currency {
            world.set_currency(player, p.currency, u64::from(p.amount));
        }
    }

    pub(crate) fn player_attack(&self) -> SkillId {
        self.player_attack
    }

    /// 액터 타입의 단축키 스킬 — 1번 키가 맨 앞. 없으면 빈 목록.
    pub(crate) fn actor_skills(&self, actor: ActorId) -> &[SkillId] {
        self.actor_skills.get(&actor).map_or(&[], Vec::as_slice)
    }

    /// 플레이어 기본 부활 규칙.
    pub(crate) fn revive(&self) -> RevivePolicy {
        self.revive
    }

    /// 횡스크롤 물리 수치 (`rules.ron` 의 `platformer`).
    pub(crate) fn platformer(&self) -> nexus_sim::Platformer {
        self.platformer
    }

    /// 번호 없는 막힌 칸을 무슨 블록으로 보나 (`rules.ron` 의 `natural_block`).
    pub(crate) fn natural_block(&self) -> Option<nexus_sim::BlockId> {
        self.sandbox.natural_block
    }

    /// 월드 시계 (`rules.ron` 의 `day_cycle`).
    pub(crate) fn day_cycle(&self) -> crate::day_night::DayCycleFile {
        self.day_cycle
    }

    /// 낮·밤 그리기 (`display.ron` 의 `day_night`).
    pub(crate) fn day_night(&self) -> &crate::day_night::DayNightLook {
        &self.day_night
    }

    /// 이 액터 타입이 부활을 스크립트로 맡는가 — 스크립트가 `on_dead` 를 정의했으면.
    pub(crate) fn scripted_revive(&self, actor: ActorId) -> bool {
        self.actor_script(actor)
            .and_then(|path| self.script_sources.get(path))
            .and_then(|src| nexus_script::check(src).ok())
            .is_some_and(|c| c.hooks.contains(&nexus_script::DEAD_HOOK))
    }

    /// 진영 이름 `(번호, 이름)` — 번호 순. 인스펙터가 번호 옆에 보여 준다.
    pub(crate) fn faction_list(&self) -> Vec<(u32, &str)> {
        self.faction_names
            .iter()
            .map(|(id, name)| (*id, name.as_str()))
            .collect()
    }

    /// 스킬 이름. 표시 파일에 없으면 번호로.
    /// 이 일의 소리 파일 (T8).
    pub(crate) fn event_sound(&self, event: crate::sound::SoundEvent) -> Option<&str> {
        self.sound.events.get(event.key()).map(String::as_str)
    }

    /// 이 스킬만의 소리 파일 (T8).
    pub(crate) fn skill_sound(&self, skill: SkillId) -> Option<&str> {
        self.sound.skills.get(&skill.0).map(String::as_str)
    }

    /// `(효과음, 배경음악)` 음량 (T8).
    pub(crate) fn sound_volumes(&self) -> (f32, f32) {
        (self.sound.effect_volume, self.sound.music_volume)
    }

    /// 버프 이름 (R2b).
    pub(crate) fn buff_name(&self, id: BuffId) -> String {
        self.buff_looks
            .get(&id)
            .map_or_else(|| format!("버프 #{}", id.0), |l| l.0.clone())
    }

    /// 버프의 HUD 칸 색 (R2b).
    pub(crate) fn buff_color(&self, id: BuffId) -> (f32, f32, f32) {
        self.buff_looks
            .get(&id)
            .map_or_else(default_buff_color, |l| l.1)
    }

    /// 모든 스킬 번호 — 번호 순 (스킬 도감).
    pub(crate) fn skill_ids(&self) -> impl Iterator<Item = SkillId> + '_ {
        self.skills.iter().map(|(id, _)| *id)
    }

    /// 날아가는 스킬의 속도 (m/s) — 없으면 바로 맞는다.
    pub(crate) fn skill_projectile(&self, id: SkillId) -> Option<f32> {
        self.skill_projectiles
            .iter()
            .find(|(s, _)| *s == id)
            .map(|(_, v)| *v)
    }

    /// 이펙트 하나 (FX).
    pub(crate) fn effect(&self, id: u32) -> Option<&FxFile> {
        self.effects.get(&id)
    }

    /// 스킬이 쓰는 이펙트 번호 (FX) — 없으면 모두 `None`.
    /// 스킬 밖 이벤트의 이펙트 (FX).
    pub(crate) fn event_fx(&self) -> EventFx {
        self.event_fx
    }

    pub(crate) fn skill_fx(&self, skill: SkillId) -> SkillFx {
        self.skill_fx.get(&skill).copied().unwrap_or_default()
    }

    /// 버프가 걸려 있는 동안 띄울 이펙트 (FX).
    pub(crate) fn buff_aura(&self, buff: BuffId) -> Option<u32> {
        self.buff_auras.get(&buff).copied()
    }

    /// 이펙트 시트 경로 전부 (FX) — 플레이를 시작할 때 한 번에 올린다.
    pub(crate) fn effect_sheet_paths(&self) -> impl Iterator<Item = &str> {
        self.effects.values().map(|e| e.sheet.as_str())
    }

    /// 스킬창의 설명과 아이콘 (없으면 빈 글·없음).
    pub(crate) fn skill_look(&self, id: SkillId) -> (&str, Option<&IconFile>) {
        self.skill_looks
            .get(&id)
            .map_or(("", None), |(d, i)| (d.as_str(), i.as_ref()))
    }

    pub(crate) fn skill_name(&self, id: SkillId) -> String {
        self.skill_names
            .get(&id)
            .cloned()
            .unwrap_or_else(|| format!("스킬 #{}", id.0))
    }

    /// 난수 시드 — 드롭과 스크립트 난수가 같은 값에서 출발한다 (흐름은 따로).
    pub(crate) fn seed(&self) -> u64 {
        self.seed
    }

    /// 아이템 이름. 표시 파일에 없으면 번호로.
    /// 장비 한 개의 이름 — `+2 숏소드 [불꽃]`. 평범하면 아이템 이름 그대로.
    pub(crate) fn gear_name(&self, id: ItemId, extra: nexus_sim::ItemExtra) -> String {
        let mut name = self.item_name(id);
        if extra.enhance > 0 {
            name = format!("+{} {name}", extra.enhance);
        }
        let enchants: Vec<String> = extra.enchants().map(|e| self.enchant_name(e)).collect();
        if !enchants.is_empty() {
            name = format!("{name} [{}]", enchants.join("·"));
        }
        name
    }

    pub(crate) fn enchant_name(&self, id: nexus_sim::EnchantId) -> String {
        self.enchant_looks
            .get(&id.0)
            .map_or_else(|| format!("인챈트 #{}", id.0), |l| l.0.clone())
    }

    /// 장비 정보 글 — 고유효과와 인챈트의 효과 줄.
    pub(crate) fn gear_lines(&self, id: ItemId, extra: nexus_sim::ItemExtra) -> Vec<String> {
        let mut out: Vec<String> = self
            .power_lines
            .get(&id.0)
            .map(|l| l.iter().map(|s| format!("고유: {s}")).collect())
            .unwrap_or_default();
        for e in extra
            .enchants()
            .filter_map(|e| self.enchant_looks.get(&e.0))
        {
            out.extend(e.1.iter().map(|s| format!("{}: {s}", e.0)));
        }
        out
    }

    pub(crate) fn item_name(&self, id: ItemId) -> String {
        self.looks
            .get(&id.0)
            .map_or_else(|| format!("아이템 #{}", id.0), |l| l.name.clone())
    }

    /// 땅에 떨어졌을 때의 색 (sRGB).
    pub(crate) fn item_color(&self, id: ItemId) -> [f32; 4] {
        self.looks
            .get(&id.0)
            .map_or([0.8, 0.8, 0.8, 1.0], |l| l.color)
    }

    /// 액터 타입별 스프라이트 시트 정의 파일 — `(번호, 경로)`. 시트를 안 적은 타입은 빠진다.
    pub(crate) fn sprite_sheets(&self) -> Vec<(ActorId, String)> {
        self.actor_looks
            .iter()
            .filter_map(|(id, look)| look.sheet.clone().map(|path| (*id, path)))
            .collect()
    }

    /// 스프라이트 라이브러리가 읽을 것 — 몸 시트, 템플릿 파츠, 외형이 있는 장비의 파츠.
    pub(crate) fn sprite_sources(&self) -> SpriteSources {
        SpriteSources {
            sheets: self.sprite_sheets(),
            view_sheets: self
                .actor_looks
                .iter()
                .flat_map(|(id, look)| {
                    look.views
                        .iter()
                        .map(move |(view, path)| (*id, view.clone(), path.clone()))
                })
                .collect(),
            actor_parts: self
                .actor_looks
                .iter()
                .filter(|(_, look)| !look.parts.is_empty())
                .map(|(id, look)| (*id, look.parts.clone()))
                .collect(),
            // 3D 장비(`.glb`)는 시트가 아니다 — `models.rs` 가 올린다
            item_parts: self
                .looks
                .iter()
                .map(|(id, look)| {
                    let sheets: Vec<PartRef> = look
                        .parts
                        .iter()
                        .filter(|p| !is_mesh_path(&p.sheet))
                        .cloned()
                        .collect();
                    (ItemId(*id), sheets)
                })
                .filter(|(_, parts)| !parts.is_empty())
                .collect(),
        }
    }

    /// 입으면 붙는 3D 장비 메쉬 — 이 종족의 것 (`race` 를 적지 않은 것은 어느 종족에게나).
    pub(crate) fn item_meshes(&self, item: ItemId, race: Option<u32>) -> Vec<&str> {
        self.looks.get(&item.0).map_or_else(Vec::new, |look| {
            look.parts
                .iter()
                .filter(|p| is_mesh_path(&p.sheet) && p.race.is_none_or(|r| Some(r) == race))
                .map(|p| p.sheet.as_str())
                .collect()
        })
    }

    /// 데이터가 가리키는 3D 장비 파일 전부 — 미리 올린다.
    pub(crate) fn item_mesh_paths(&self) -> Vec<String> {
        self.looks
            .values()
            .flat_map(|l| l.parts.iter())
            .filter(|p| is_mesh_path(&p.sheet))
            .map(|p| p.sheet.clone())
            .collect()
    }

    /// 3D 모델을 쓰는 액터·종족 — `(누구, 시점 이름, 모델)`. `models.rs` 가 읽어 올린다.
    pub(crate) fn model_sources(&self) -> Vec<(crate::models::ModelOwner, String, ModelLookFile)> {
        use crate::models::ModelOwner;
        let actors = self.actor_looks.iter().flat_map(|(id, look)| {
            look.models
                .iter()
                .map(move |(view, m)| (ModelOwner::Actor(*id), view.clone(), m.clone()))
        });
        let races = self.races.iter().flat_map(|race| {
            race.models
                .iter()
                .map(move |(view, m)| (ModelOwner::Race(race.id.0), view.clone(), m.clone()))
        });
        actors.chain(races).collect()
    }
}

/// 내장 스크립트 본문.
fn embedded_script(path: &str) -> Option<&'static str> {
    EMBEDDED_SCRIPTS
        .iter()
        .find(|(p, _)| *p == path)
        .map(|(_, s)| *s)
}

/// 스크립트 본문 하나 — `data/` 기준 경로. 디스크가 우선, 없으면 내장본, 그것도 없으면 `None`.
/// 데이터 파일과 같은 규칙이다: 있는데 못 읽으면 오류 (조용히 내장본으로 넘어가지 않는다).
pub(crate) fn read_script(path: &str) -> Result<Option<String>, String> {
    read_script_in(Path::new(""), path)
}

/// [`read_script`] 를 `root` 프로젝트에서.
pub(crate) fn read_script_in(root: &Path, path: &str) -> Result<Option<String>, String> {
    match std::fs::read_to_string(root.join(DATA_DIR).join(path)) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Ok(embedded_script(path).map(str::to_owned))
        }
        Err(e) => Err(format!("{DATA_DIR}/{path}: {e}")),
    }
}

/// 스크립트 경로 규칙 — `data/` 기준 상대 경로, 소문자, `/` 구분, `.rhai`.
///
/// 대소문자·구분자를 강제하는 이유는 에셋 이름과 같다: Windows 에서 통하던 `Goblin.rhai` 나
/// `scripts\goblin.rhai` 가 리눅스에서는 "파일 없음" 이 된다.
pub(crate) fn script_path_ok(path: &str) -> bool {
    path.ends_with(".rhai")
        && !path.starts_with('/')
        && !path.contains('\\')
        && !path.contains(':')
        && !path.split('/').any(|part| part.is_empty() || part == "..")
        && !path.chars().any(char::is_uppercase)
}

/// 디스크에 있으면 그것을, 없으면 내장본을. 있는데 못 읽으면 오류 — 조용히 넘어가지 않는다.
fn read_or_embedded(path: &Path, embedded: &str) -> Result<String, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(embedded.to_owned()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

impl From<RelationKindFile> for Relation {
    fn from(r: RelationKindFile) -> Self {
        match r {
            RelationKindFile::Hostile => Self::Hostile,
            RelationKindFile::Neutral => Self::Neutral,
            RelationKindFile::Friendly => Self::Friendly,
        }
    }
}

impl From<SlotFile> for EquipSlot {
    fn from(s: SlotFile) -> Self {
        match s {
            SlotFile::Weapon => Self::Weapon,
            SlotFile::Head => Self::Head,
            SlotFile::Body => Self::Body,
            SlotFile::Hand => Self::Hand,
            SlotFile::Shoes => Self::Shoes,
            SlotFile::Legs => Self::Legs,
            SlotFile::Accessory(kind) => Self::Accessory(AccessoryKind(kind)),
        }
    }
}

impl From<ItemFile> for ItemDef {
    fn from(i: ItemFile) -> Self {
        match i {
            ItemFile::Consumable {
                heal,
                mana,
                max_stack,
                ..
            } => Self {
                kind: SimItemKind::Consumable { heal, mana },
                max_stack,
            },
            ItemFile::Equipment {
                slot,
                attack,
                defense,
                ..
            } => Self {
                kind: SimItemKind::Equipment {
                    slot: slot.into(),
                    attack,
                    defense,
                },
                max_stack: 1,
            },
            ItemFile::SkillBook {
                skill, max_stack, ..
            } => Self {
                kind: SimItemKind::SkillBook {
                    skill: SkillId(skill),
                },
                max_stack,
            },
            ItemFile::Material { max_stack, .. } => Self {
                kind: SimItemKind::Material,
                max_stack,
            },
            ItemFile::Block {
                block, max_stack, ..
            } => Self {
                kind: SimItemKind::Block {
                    block: nexus_sim::BlockId(block),
                },
                max_stack,
            },
        }
    }
}

impl From<&UnitFile> for UnitDef {
    /// 수치만 옮긴다 — 액터 번호는 표의 키라 파일 항목 안에 없다. 표를 읽는 쪽이 채운다.
    fn from(u: &UnitFile) -> Self {
        Self {
            actor: ActorType::default(),
            class: None,
            race: None,
            // 처치 보상은 기본 재화가 필요해 표를 읽는 쪽이 채운다.
            bounty: None,
            move_speed: u.move_speed,
            max_hp: u.max_hp,
            max_mp: u.max_mp,
            mp_regen: u.mp_regen,
            attack: u.attack,
            defense: u.defense,
            immortal: u.immortal,
            faction: FactionId(u.faction),
            ai: match u.ai {
                AiFile::Passive => AiKind::Passive,
                AiFile::Defensive => AiKind::Defensive,
                AiFile::Aggressive => AiKind::Aggressive,
            },
            aggro_range: u.aggro_range,
            leash_range: u.leash_range,
            basic_attack: u.basic_attack.map(SkillId),
            loot: u.loot.map(LootTableId),
            exp_reward: u.exp_reward,
            growth: Growth {
                max_hp: u.growth.max_hp,
                max_mp: u.growth.max_mp,
                attack: u.growth.attack,
                defense: u.growth.defense,
            },
            respawn_ms: u.respawn_ms,
            breaks_built: u.breaks_built,
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 액터 편집기용 — 표의 항목 하나를 폼으로 (P8)
// ─────────────────────────────────────────────────────────────────────────────

/// 액터 타입 하나의 **파일에 적힌 그대로의** 값 — 규칙 반쪽(`rules.ron`)과 표시 반쪽
/// (`display.ron`)을 한 폼에 모은다. 액터 편집기가 고치고 다시 두 파일에 나눠 쓴다.
///
/// `UnitDef` 가 아니라 이 타입을 쓰는 이유: `UnitDef` 는 **보정을 거친** 값이다
/// (귀환 거리를 어그로 범위까지 올리는 등). 그걸 다시 쓰면 파일이 조용히 바뀐다.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ActorForm {
    // 규칙 반쪽 (rules.ron)
    pub(crate) move_speed: f32,
    pub(crate) max_hp: u32,
    pub(crate) max_mp: u32,
    pub(crate) mp_regen: u32,
    pub(crate) attack: u32,
    pub(crate) defense: u32,
    pub(crate) immortal: bool,
    pub(crate) faction: u32,
    pub(crate) ai: AiChoice,
    pub(crate) aggro_range: f32,
    pub(crate) leash_range: f32,
    pub(crate) basic_attack: Option<u32>,
    /// 단축키 스킬 — 1번 키가 맨 앞.
    pub(crate) skills: Vec<u32>,
    pub(crate) loot: Option<u32>,
    pub(crate) script: Option<String>,
    pub(crate) exp_reward: u32,
    /// 레벨당 성장 — (HP, 공격, 방어).
    pub(crate) growth: (u32, u32, u32),
    /// 레벨당 최대 MP 성장. 튜플에 넣지 않았다 — 기존 편집기·테스트가 튜플 순서에 기대고 있다.
    pub(crate) growth_mp: u32,
    /// 리스폰까지 (ms). 0 = 리스폰하지 않음.
    pub(crate) respawn_ms: u32,
    /// 처치 보상 재화 (R4, 기본 재화).
    pub(crate) bounty: u32,
    /// NPC 기능 (R4) — 편집기가 고치지 않아도 저장할 때 그대로 다시 쓴다.
    pub(crate) services: Vec<ServiceFile>,
    // 표시 반쪽 (display.ron)
    pub(crate) name: String,
    pub(crate) sheet: String,
    pub(crate) tint: (f32, f32, f32),
    /// NPC 프로필 글 (R4-2) — 표시 반쪽.
    pub(crate) profile: String,
    /// 시점별 몸 시트 — 편집기가 고치지 않아도 저장할 때 그대로 다시 쓴다.
    pub(crate) views: BTreeMap<String, String>,
    /// 시점별 3D 모델 — 편집기가 고치지 않아도 그대로 다시 쓴다.
    pub(crate) models: BTreeMap<String, ModelLookFile>,
}

/// AI 종류 — 편집기 드롭다운용 (파일 형식 `AiFile` 과 같은 세 가지).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum AiChoice {
    #[default]
    Passive,
    Defensive,
    Aggressive,
}

impl AiChoice {
    pub(crate) const ALL: [Self; 3] = [Self::Passive, Self::Defensive, Self::Aggressive];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Passive => "수동 (먼저 덤비지도 반격하지도 않음)",
            Self::Defensive => "방어 (맞으면 반격)",
            Self::Aggressive => "공격 (보이는 적에게 먼저 덤빔)",
        }
    }

    fn file_name(self) -> &'static str {
        match self {
            Self::Passive => "Passive",
            Self::Defensive => "Defensive",
            Self::Aggressive => "Aggressive",
        }
    }
}

impl From<AiFile> for AiChoice {
    fn from(a: AiFile) -> Self {
        match a {
            AiFile::Passive => Self::Passive,
            AiFile::Defensive => Self::Defensive,
            AiFile::Aggressive => Self::Aggressive,
        }
    }
}

impl ActorForm {
    /// 새 액터의 처음 값 — 걷고 치는 최소 유닛.
    pub(crate) fn new(name: &str) -> Self {
        Self {
            move_speed: 2.0,
            max_hp: 50,
            max_mp: 0,
            mp_regen: 0,
            attack: 5,
            defense: 0,
            immortal: false,
            faction: 0,
            ai: AiChoice::Passive,
            aggro_range: 0.0,
            leash_range: 0.0,
            basic_attack: None,
            skills: Vec::new(),
            loot: None,
            script: None,
            exp_reward: 0,
            growth: (0, 0, 0),
            growth_mp: 0,
            respawn_ms: 0,
            bounty: 0,
            services: Vec::new(),
            name: name.to_owned(),
            sheet: String::new(),
            tint: (1.0, 1.0, 1.0),
            profile: String::new(),
            views: BTreeMap::new(),
            models: BTreeMap::new(),
        }
    }

    /// `rules.ron` 의 `actors` 항목 텍스트 (들여쓰기 없음). **기본값인 필드는 적지 않는다** —
    /// 손으로 쓴 항목과 같은 모양이 되게.
    pub(crate) fn rules_entry(&self, id: u32) -> String {
        let mut s = format!("{id}: (\n");
        let mut line = |text: String| {
            s.push_str("    ");
            s.push_str(&text);
            s.push_str(",\n");
        };
        line(format!("move_speed: {:?}", self.move_speed));
        line(format!("max_hp: {}", self.max_hp));
        if self.max_mp != 0 {
            line(format!("max_mp: {}", self.max_mp));
        }
        if self.mp_regen != 0 {
            line(format!("mp_regen: {}", self.mp_regen));
        }
        line(format!("attack: {}", self.attack));
        line(format!("defense: {}", self.defense));
        if self.immortal {
            line(String::from("immortal: true"));
        }
        if self.faction != 0 {
            line(format!("faction: {}", self.faction));
        }
        if self.ai != AiChoice::Passive {
            line(format!("ai: {}", self.ai.file_name()));
        }
        if self.aggro_range != 0.0 {
            line(format!("aggro_range: {:?}", self.aggro_range));
        }
        if self.leash_range != 0.0 {
            line(format!("leash_range: {:?}", self.leash_range));
        }
        if let Some(skill) = self.basic_attack {
            line(format!("basic_attack: Some({skill})"));
        }
        if !self.skills.is_empty() {
            let list: Vec<String> = self.skills.iter().map(u32::to_string).collect();
            line(format!("skills: [{}]", list.join(", ")));
        }
        if let Some(table) = self.loot {
            line(format!("loot: Some({table})"));
        }
        if let Some(script) = &self.script {
            line(format!("script: Some({})", crate::ron_patch::quote(script)));
        }
        if self.exp_reward != 0 {
            line(format!("exp_reward: {}", self.exp_reward));
        }
        if self.respawn_ms != 0 {
            line(format!("respawn_ms: {}", self.respawn_ms));
        }
        if self.bounty != 0 {
            line(format!("bounty: {}", self.bounty));
        }
        if !self.services.is_empty() {
            let list: Vec<String> = self.services.iter().map(ServiceFile::ron).collect();
            line(format!("services: [{}]", list.join(", ")));
        }
        let (hp, atk, def) = self.growth;
        let mp = self.growth_mp;
        if (hp, atk, def, mp) != (0, 0, 0, 0) {
            // MP 성장은 있을 때만 적는다 — MP 를 안 쓰는 액터의 줄이 예전 모양 그대로 남게.
            let mp = if mp == 0 {
                String::new()
            } else {
                format!("max_mp: {mp}, ")
            };
            line(format!(
                "growth: (max_hp: {hp}, {mp}attack: {atk}, defense: {def})"
            ));
        }
        s.push_str("),");
        s
    }

    /// `display.ron` 의 `actors` 항목 텍스트 (들여쓰기 없음).
    pub(crate) fn display_entry(&self, id: u32) -> String {
        let mut s = format!("{id}: (\n");
        s.push_str(&format!(
            "    name: {},\n",
            crate::ron_patch::quote(&self.name)
        ));
        if !self.sheet.is_empty() {
            s.push_str(&format!(
                "    sheet: {},\n",
                crate::ron_patch::quote(&self.sheet)
            ));
        }
        if self.tint != white() {
            let (r, g, b) = self.tint;
            s.push_str(&format!("    tint: ({r:?}, {g:?}, {b:?}),\n"));
        }
        if !self.profile.trim().is_empty() {
            s.push_str(&format!(
                "    profile: {},\n",
                crate::ron_patch::quote(self.profile.trim())
            ));
        }
        if !self.views.is_empty() {
            let list: Vec<String> = self
                .views
                .iter()
                .map(|(v, p)| {
                    format!(
                        "{}: {}",
                        crate::ron_patch::quote(v),
                        crate::ron_patch::quote(p)
                    )
                })
                .collect();
            s.push_str(&format!("    views: {{{}}},\n", list.join(", ")));
        }
        if !self.models.is_empty() {
            let list: Vec<String> = self
                .models
                .iter()
                .map(|(v, m)| format!("{}: {}", crate::ron_patch::quote(v), m.to_ron()))
                .collect();
            s.push_str(&format!("    models: {{{}}},\n", list.join(", ")));
        }
        s.push_str("),");
        s
    }
}

/// 두 파일에서 액터 항목을 **파일에 적힌 그대로** 읽는다 — 번호 → 폼.
///
/// 한쪽에만 있는 번호도 폼을 만든다 (빈 이름 / 기본 수치로) — 저장할 때 `GameData::parse`
/// 가 짝이 맞는지 검사하므로, 편집기에서 채워 넣고 저장하면 고쳐진다.
pub(crate) fn actor_forms(rules: &str, display: &str) -> Result<BTreeMap<u32, ActorForm>, String> {
    let r: RulesFile = ron::from_str(rules).map_err(|e| format!("{RULES_PATH}: {e}"))?;
    let d: DisplayFile = ron::from_str(display).map_err(|e| format!("{DISPLAY_PATH}: {e}"))?;
    let mut out: BTreeMap<u32, ActorForm> = BTreeMap::new();
    for (id, u) in &r.actors {
        out.insert(
            *id,
            ActorForm {
                move_speed: u.move_speed,
                max_hp: u.max_hp,
                max_mp: u.max_mp,
                mp_regen: u.mp_regen,
                attack: u.attack,
                defense: u.defense,
                immortal: u.immortal,
                faction: u.faction,
                ai: u.ai.into(),
                aggro_range: u.aggro_range,
                leash_range: u.leash_range,
                basic_attack: u.basic_attack,
                skills: u.skills.clone(),
                loot: u.loot,
                script: u.script.clone(),
                exp_reward: u.exp_reward,
                growth: (u.growth.max_hp, u.growth.attack, u.growth.defense),
                growth_mp: u.growth.max_mp,
                respawn_ms: u.respawn_ms,
                bounty: u.bounty,
                services: u.services.clone(),
                ..ActorForm::new("")
            },
        );
    }
    for (id, look) in d.actors {
        let form = out.entry(id).or_insert_with(|| ActorForm::new(""));
        form.name = look.name;
        form.sheet = look.sheet;
        form.tint = look.tint;
        form.profile = look.profile;
        form.views = look.views;
        form.models = look.models;
    }
    Ok(out)
}

/// 실행 파일에 내장된 스크립트인가 (`data/` 기준 경로) — 지워도 내장본으로 되살아난다 (P9).
pub(crate) fn is_builtin_script(path: &str) -> bool {
    embedded_script(path).is_some()
}

/// 마커 종류의 기본 액터 번호들 — 이 번호의 액터는 지울 수 없다 (P9).
pub(crate) fn default_actor_ids(rules: &str) -> Result<Vec<u32>, String> {
    let r: RulesFile = ron::from_str(rules).map_err(|e| format!("{RULES_PATH}: {e}"))?;
    Ok(r.default_actors.values().copied().collect())
}

// ─────────────────────────────────────────────────────────────────────────────
// 데이터 표 편집기용 — 아이템·스킬·드롭 표 (P10)
// ─────────────────────────────────────────────────────────────────────────────

/// 아이템 하나 — 규칙 반쪽(종류·수치)과 표시 반쪽(이름·색).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ItemForm {
    pub(crate) kind: ItemKindForm,
    pub(crate) name: String,
    /// 땅에 떨어졌을 때의 색 (sRGB).
    pub(crate) color: (f32, f32, f32),
    /// 기본 값 (R4, 기본 재화) — 상점이 사들일 때의 기준. 0 이면 팔 수 없다.
    pub(crate) value: u32,
    /// 입으면 겹치는 그림 — 장비만. 비우면 외형에 영향이 없다(목걸이·반지).
    pub(crate) parts: Vec<PartForm>,
    /// 아이콘 — 표 편집기는 고치지 않고 그대로 다시 쓴다.
    pub(crate) icon: Option<IconFile>,
}

/// 장비 외형 파츠 한 장 — 시트 정의 경로와 곱할 색 (sRGB).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PartForm {
    pub(crate) sheet: String,
    pub(crate) tint: (f32, f32, f32),
    /// 이 종족에게만 그린다 — 표 편집기는 고치지 않고 그대로 다시 쓴다.
    pub(crate) race: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ItemKindForm {
    Consumable {
        heal: u32,
        mana: u32,
        max_stack: u32,
        /// 쓰면 거는 버프 (R2b). 0 = 없음.
        buff: u32,
    },
    Equipment {
        slot: SlotChoice,
        attack: u32,
        defense: u32,
        /// 기본 스탯 보너스·직업 제한 (R2) — 표 편집기가 고치지 않아도 저장할 때 그대로 다시 쓴다.
        bonus: EquipBonusForm,
    },
    /// 스킬북 (R3) — 쓰면 그 스킬을 배운다 / 한 레벨 올린다.
    SkillBook { skill: u32, max_stack: u32 },
    /// 제작 재료 — 쓸 수 없다.
    Material { max_stack: u32 },
    /// 놓을 수 있는 블록.
    Block { block: u16, max_stack: u32 },
}

/// 장비의 스탯 보너스·직업 제한 (R2).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct EquipBonusForm {
    /// `(스탯 이름, 더하는 값)` — 이름 순.
    pub(crate) stats: Vec<(String, i64)>,
    /// 비우면 누구나.
    pub(crate) classes: Vec<u32>,
    /// 고유효과 (`power`) — 편집기가 고치지 않고 RON 그대로 지킨다.
    pub(crate) power: Option<String>,
}

impl EquipBonusForm {
    /// 항목 줄에 붙일 꼬리 — 비어 있으면 아무것도 없다 (예전 항목이 바이트 그대로 남게).
    fn file_tail(&self) -> String {
        let mut tail = String::new();
        if !self.stats.is_empty() {
            let list: Vec<String> = self
                .stats
                .iter()
                .map(|(k, v)| format!("\"{k}\": {v}"))
                .collect();
            tail.push_str(&format!(", stats: {{{}}}", list.join(", ")));
        }
        if !self.classes.is_empty() {
            let list: Vec<String> = self.classes.iter().map(u32::to_string).collect();
            tail.push_str(&format!(", classes: [{}]", list.join(", ")));
        }
        if let Some(p) = &self.power {
            tail.push_str(&format!(", power: Some({p})"));
        }
        tail
    }
}

/// 장착 자리 — 편집기 드롭다운용 (파일 형식 `SlotFile` 과 같다).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SlotChoice {
    Weapon,
    Head,
    Body,
    Hand,
    Shoes,
    Legs,
    /// 장신구 종류 번호.
    Accessory(u16),
}

impl SlotChoice {
    /// 칸 수가 하나로 고정된 자리. 장신구는 데이터의 종류 목록에서 고른다.
    pub(crate) const FIXED: [Self; 6] = [
        Self::Weapon,
        Self::Head,
        Self::Body,
        Self::Hand,
        Self::Shoes,
        Self::Legs,
    ];

    /// 화면 이름. 장신구는 `names`(`display.ron` 의 `accessories`)에서 찾는다.
    pub(crate) fn label(self, names: &BTreeMap<u16, String>) -> String {
        match self {
            Self::Weapon => "무기".to_owned(),
            Self::Head => "머리".to_owned(),
            Self::Body => "몸".to_owned(),
            Self::Hand => "손".to_owned(),
            Self::Shoes => "신발".to_owned(),
            Self::Legs => "하의".to_owned(),
            Self::Accessory(kind) => accessory_name(names, kind),
        }
    }

    fn file_name(self) -> String {
        match self {
            Self::Weapon => "Weapon".to_owned(),
            Self::Head => "Head".to_owned(),
            Self::Body => "Body".to_owned(),
            Self::Hand => "Hand".to_owned(),
            Self::Shoes => "Shoes".to_owned(),
            Self::Legs => "Legs".to_owned(),
            Self::Accessory(kind) => format!("Accessory({kind})"),
        }
    }
}

/// 장신구 종류 이름 — 없으면 `장신구 #번호`.
fn accessory_name(names: &BTreeMap<u16, String>, kind: u16) -> String {
    names
        .get(&kind)
        .cloned()
        .unwrap_or_else(|| format!("장신구 #{kind}"))
}

impl From<SlotFile> for SlotChoice {
    fn from(s: SlotFile) -> Self {
        match s {
            SlotFile::Weapon => Self::Weapon,
            SlotFile::Head => Self::Head,
            SlotFile::Body => Self::Body,
            SlotFile::Hand => Self::Hand,
            SlotFile::Shoes => Self::Shoes,
            SlotFile::Legs => Self::Legs,
            SlotFile::Accessory(kind) => Self::Accessory(kind),
        }
    }
}

impl ItemForm {
    pub(crate) fn new(name: &str) -> Self {
        Self {
            kind: ItemKindForm::Consumable {
                heal: 10,
                mana: 0,
                max_stack: 20,
                buff: 0,
            },
            name: name.to_owned(),
            color: (0.9, 0.9, 0.9),
            value: 0,
            parts: Vec::new(),
            icon: None,
        }
    }

    /// `rules.ron` 의 `items` 항목 — 손으로 쓴 것과 같은 한 줄.
    pub(crate) fn rules_entry(&self, id: u32) -> String {
        let line = self.kind_entry(id);
        // 값은 있을 때만 — 예전 항목이 바이트 그대로 남게 (R4).
        match line.strip_suffix("),") {
            Some(head) if self.value > 0 => format!("{head}, value: {}),", self.value),
            _ => line,
        }
    }

    fn kind_entry(&self, id: u32) -> String {
        match &self.kind {
            ItemKindForm::Consumable {
                heal,
                mana,
                max_stack,
                buff,
            } => {
                // MP 회복은 있을 때만 적는다 — 예전 항목이 바이트 그대로 남게.
                let mana = if *mana == 0 {
                    String::new()
                } else {
                    format!("mana: {mana}, ")
                };
                let buff = if *buff == 0 {
                    String::new()
                } else {
                    format!(", buff: Some({buff})")
                };
                format!("{id}: Consumable(heal: {heal}, {mana}max_stack: {max_stack}{buff}),")
            }
            ItemKindForm::Equipment {
                slot,
                attack,
                defense,
                bonus,
            } => format!(
                "{id}: Equipment(slot: {}, attack: {attack}, defense: {defense}{}),",
                slot.file_name(),
                bonus.file_tail()
            ),
            ItemKindForm::SkillBook { skill, max_stack } => {
                format!("{id}: SkillBook(skill: {skill}, max_stack: {max_stack}),")
            }
            ItemKindForm::Material { max_stack } => {
                format!("{id}: Material(max_stack: {max_stack}),")
            }
            ItemKindForm::Block { block, max_stack } => {
                format!("{id}: Block(block: {block}, max_stack: {max_stack}),")
            }
        }
    }

    /// `display.ron` 의 `items` 항목. 외형 파츠는 장비일 때만 적는다 — 종류를 바꾸면 따라 빠진다.
    pub(crate) fn display_entry(&self, id: u32) -> String {
        let (r, g, b) = self.color;
        let mut parts = String::new();
        if matches!(self.kind, ItemKindForm::Equipment { .. }) && !self.parts.is_empty() {
            let list: Vec<String> = self
                .parts
                .iter()
                .map(|p| {
                    let (r, g, b) = p.tint;
                    let race = p
                        .race
                        .map_or_else(String::new, |race| format!(", race: Some({race})"));
                    format!(
                        "(sheet: {}, tint: ({r:?}, {g:?}, {b:?}){race})",
                        crate::ron_patch::quote(&p.sheet)
                    )
                })
                .collect();
            parts = format!(", parts: [{}]", list.join(", "));
        }
        let icon = self
            .icon
            .as_ref()
            .map_or_else(String::new, |i| format!(", icon: Some({})", i.to_ron()));
        format!(
            "{id}: (name: {}, color: ({r:?}, {g:?}, {b:?}){parts}{icon}),",
            crate::ron_patch::quote(&self.name)
        )
    }
}

/// 스킬 하나 — 규칙 반쪽(사거리·쿨타임·배율)과 표시 반쪽(이름).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SkillForm {
    pub(crate) range: f32,
    pub(crate) cooldown_ms: u32,
    pub(crate) damage_mult: f32,
    pub(crate) mp_cost: u32,
    pub(crate) radius: f32,
    pub(crate) heal: u32,
    pub(crate) name: String,
    /// 스킬창 설명·아이콘 — 표 편집기가 고치지 않아도 그대로 다시 쓴다.
    pub(crate) description: String,
    pub(crate) icon: Option<IconFile>,
    /// 쓰는 이펙트 번호 (FX) — 표 편집기는 고치지 않고 그대로 보존한다.
    pub(crate) fx: SkillFx,
    /// 부착 규칙·공식·새 모양 칸 (R3·K1) — 고치지 않아도 저장할 때 그대로 다시 쓴다.
    pub(crate) level: SkillRulesForm,
}

/// 스킬의 R3 칸. **공식 칸이 비어 있지 않으면 같은 이름의 숫자 칸보다 이긴다.**
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SkillRulesForm {
    pub(crate) classes: Vec<u32>,
    /// 습득 조건 — RON 텍스트(`Level(cmp: Ge, value: 3)`). 비우면 늘 참.
    pub(crate) requires: String,
    pub(crate) power: String,
    pub(crate) cooldown: String,
    pub(crate) mp_cost: String,
    pub(crate) heal: String,
    /// 맞은 유닛마다 거는 버프 (R2b). 0 = 없음.
    pub(crate) buff: u32,
    /// 날아가는 속도 (m/s, T8). 0 = 바로 맞는다.
    pub(crate) projectile_speed: u32,
    /// 새 모양 칸 (K1) — `aim: Point, cast_ms: 250, area: Circle(radius: 2.0), effects: [...], tags: [...]`
    /// 를 RON 그대로. 표 편집기가 이 칸을 정식 폼으로 고치기 전까지(K8) **지우지 않고 다시 쓴다.**
    pub(crate) shape: String,
}

impl SkillForm {
    pub(crate) fn new(name: &str) -> Self {
        Self {
            range: 2.0,
            cooldown_ms: 1000,
            damage_mult: 1.0,
            mp_cost: 0,
            radius: 0.0,
            heal: 0,
            name: name.to_owned(),
            description: String::new(),
            icon: None,
            fx: SkillFx::default(),
            level: SkillRulesForm::default(),
        }
    }

    pub(crate) fn rules_entry(&self, id: u32) -> String {
        let q = crate::ron_patch::quote;
        let l = &self.level;
        let set = |s: &str| !s.trim().is_empty();
        // 숫자 칸 또는 그 칸의 수식.
        let num_or = |n: u32, f: &str| if set(f) { q(f.trim()) } else { n.to_string() };
        // MP 비용은 있을 때만 적는다 — 예전 항목이 바이트 그대로 남게.
        let mp = if self.mp_cost == 0 && !set(&l.mp_cost) {
            String::new()
        } else {
            format!(", mp_cost: {}", num_or(self.mp_cost, &l.mp_cost))
        };
        // 범위·회복도 있을 때만.
        let mut extra = String::new();
        if self.radius > 0.0 {
            extra.push_str(&format!(", radius: {:?}", self.radius));
        }
        if self.heal > 0 || set(&l.heal) {
            extra.push_str(&format!(", heal: {}", num_or(self.heal, &l.heal)));
        }
        // R3 칸 — 기본값이면 적지 않는다.
        if !l.classes.is_empty() {
            let list: Vec<String> = l.classes.iter().map(u32::to_string).collect();
            extra.push_str(&format!(", classes: [{}]", list.join(", ")));
        }
        if set(&l.requires) {
            extra.push_str(&format!(", requires: {}", l.requires.trim()));
        }
        if l.buff != 0 {
            extra.push_str(&format!(", buff: Some({})", l.buff));
        }
        if l.projectile_speed != 0 {
            extra.push_str(&format!(", projectile_speed: {}", l.projectile_speed));
        }
        if set(&l.shape) {
            extra.push_str(&format!(", {}", l.shape.trim().trim_matches(',')));
        }
        // 위력 수식이 있으면 배율 대신 그것을 적는다. 효과 목록(K1)이 있으면 둘 다 적지 않는다.
        let power = if l.shape.contains("effects") {
            String::new()
        } else if set(&l.power) {
            format!(", power: {}", q(l.power.trim()))
        } else {
            format!(", damage_mult: {:?}", self.damage_mult)
        };
        format!(
            "{id}: (range: {:?}, cooldown_ms: {}{power}{mp}{extra}),",
            self.range,
            num_or(self.cooldown_ms, &l.cooldown)
        )
    }

    pub(crate) fn display_entry(&self, id: u32) -> String {
        let mut s = format!("{id}: (name: {}", crate::ron_patch::quote(&self.name));
        if !self.description.trim().is_empty() {
            s.push_str(&format!(
                ", description: {}",
                crate::ron_patch::quote(self.description.trim())
            ));
        }
        if let Some(icon) = &self.icon {
            s.push_str(&format!(", icon: Some({})", icon.to_ron()));
        }
        s.push_str(&self.fx.to_ron());
        s.push_str("),");
        s
    }
}

/// 드롭 표 한 줄.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LootRow {
    pub(crate) item: u32,
    pub(crate) count: u32,
    /// 천분율 (1000 = 반드시).
    pub(crate) chance_per_mille: u32,
}

/// 드롭 표의 `rules.ron` 항목 — 목록이라 여러 줄이다. 드롭 표에는 표시 반쪽이 없다.
pub(crate) fn loot_entry(id: u32, rows: &[LootRow]) -> String {
    if rows.is_empty() {
        return format!("{id}: [],");
    }
    let mut s = format!("{id}: [\n");
    for r in rows {
        s.push_str(&format!(
            "    (item: {}, count: {}, chance_per_mille: {}),\n",
            r.item, r.count, r.chance_per_mille
        ));
    }
    s.push_str("],");
    s
}

/// 아이템·스킬·드롭 표의 **파일에 적힌 그대로의** 값 — 데이터 표 편집기와 브라우저가 쓴다.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct TableForms {
    pub(crate) items: BTreeMap<u32, ItemForm>,
    pub(crate) skills: BTreeMap<u32, SkillForm>,
    pub(crate) loot: BTreeMap<u32, Vec<LootRow>>,
    /// 상점·제작·텔레포트 표 (R4-2).
    pub(crate) shops: BTreeMap<u32, ShopForm>,
    pub(crate) crafts: BTreeMap<u32, CraftForm>,
    pub(crate) teleports: BTreeMap<u32, TeleportForm>,
    pub(crate) buffs: BTreeMap<u32, BuffForm>,
    /// 참조 찾기용 — 시작 소지품의 아이템, 플레이어 공격 스킬.
    pub(crate) starting_kit: Vec<u32>,
    pub(crate) player_attack: u32,
    /// 장신구 종류 이름 — 자리 드롭다운용. 종류는 `rules.ron` 의 `accessory_slots` 에 있는 것만.
    pub(crate) accessories: BTreeMap<u16, String>,
}

/// 상점 하나 — 표 편집기 폼 (R4-2).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ShopForm {
    /// `(아이템, 값, 재화 — 0 이면 기본 재화)`.
    pub(crate) goods: Vec<(u32, u32, u32)>,
    pub(crate) buy_rate: u32,
}

impl ShopForm {
    pub(crate) fn new() -> Self {
        Self {
            goods: Vec::new(),
            buy_rate: 500,
        }
    }

    pub(crate) fn rules_entry(&self, id: u32) -> String {
        let mut s = format!("{id}: (\n    goods: [\n");
        for &(item, price, currency) in &self.goods {
            let currency = if currency == 0 {
                String::new()
            } else {
                format!(", currency: {currency}")
            };
            s.push_str(&format!(
                "        (item: {item}, price: {price}{currency}),\n"
            ));
        }
        s.push_str(&format!("    ],\n    buy_rate: {},\n),", self.buy_rate));
        s
    }
}

/// 레시피 하나 — 표 편집기 폼 (R4-2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RecipeForm {
    /// `(아이템, 개수)`.
    pub(crate) inputs: Vec<(u32, u32)>,
    pub(crate) fee: u32,
    pub(crate) output: u32,
    pub(crate) count: u32,
    /// 만들 수 있는 조건 — RON 텍스트. 비우면 늘 참.
    pub(crate) requires: String,
}

/// 제작 표 하나 (R4-2).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct CraftForm {
    pub(crate) recipes: Vec<RecipeForm>,
}

impl CraftForm {
    pub(crate) fn rules_entry(&self, id: u32) -> String {
        let mut s = format!("{id}: (\n    recipes: [\n");
        for r in &self.recipes {
            let inputs: Vec<String> = r
                .inputs
                .iter()
                .map(|(i, n)| format!("(item: {i}, count: {n})"))
                .collect();
            let mut line = format!("        (inputs: [{}]", inputs.join(", "));
            if r.fee > 0 {
                line.push_str(&format!(", fee: {}", r.fee));
            }
            line.push_str(&format!(", output: {}", r.output));
            if r.count != 1 {
                line.push_str(&format!(", count: {}", r.count));
            }
            if !r.requires.trim().is_empty() {
                line.push_str(&format!(", requires: {}", r.requires.trim()));
            }
            line.push_str("),\n");
            s.push_str(&line);
        }
        s.push_str("    ],\n),");
        s
    }
}

/// 텔레포트 목적지 하나 (R4-2).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DestForm {
    /// 표시 이름 (`display.ron`).
    pub(crate) name: String,
    /// 비우면 지금 존 안.
    pub(crate) level: String,
    pub(crate) pos: (f32, f32),
    pub(crate) price: u32,
}

/// 텔레포트 목적지 표 하나 (R4-2).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct TeleportForm {
    pub(crate) destinations: Vec<DestForm>,
}

impl TeleportForm {
    pub(crate) fn rules_entry(&self, id: u32) -> String {
        let mut s = format!("{id}: (\n    destinations: [\n");
        for d in &self.destinations {
            let mut line = String::from("        (");
            if !d.level.trim().is_empty() {
                line.push_str(&format!(
                    "level: {}, ",
                    crate::ron_patch::quote(d.level.trim())
                ));
            }
            line.push_str(&format!("pos: ({:?}, {:?})", d.pos.0, d.pos.1));
            if d.price > 0 {
                line.push_str(&format!(", price: {}", d.price));
            }
            line.push_str("),\n");
            s.push_str(&line);
        }
        s.push_str("    ],\n),");
        s
    }

    /// `display.ron` 의 `teleports` 항목 — 목적지 이름 목록.
    pub(crate) fn display_entry(&self, id: u32) -> String {
        let names: Vec<String> = self
            .destinations
            .iter()
            .map(|d| crate::ron_patch::quote(d.name.trim()))
            .collect();
        format!("{id}: [{}],", names.join(", "))
    }
}

/// 버프 표 한 줄 (R2b).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BuffForm {
    pub(crate) name: String,
    pub(crate) color: (f32, f32, f32),
    pub(crate) duration_ms: u32,
    pub(crate) attack: i32,
    pub(crate) defense: i32,
    pub(crate) max_hp: i32,
    pub(crate) max_mp: i32,
    pub(crate) mp_regen: i32,
    pub(crate) move_pct: i32,
    pub(crate) tick_ms: u32,
    pub(crate) tick_hp: i32,
    pub(crate) stun: bool,
    pub(crate) silence: bool,
}

impl BuffForm {
    pub(crate) fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            color: default_buff_color(),
            duration_ms: 10_000,
            attack: 0,
            defense: 0,
            max_hp: 0,
            max_mp: 0,
            mp_regen: 0,
            move_pct: 0,
            tick_ms: 0,
            tick_hp: 0,
            stun: false,
            silence: false,
        }
    }

    /// `rules.ron` 의 `buffs` 항목 — 0·거짓은 적지 않는다.
    pub(crate) fn rules_entry(&self, id: u32) -> String {
        let mut s = format!("{id}: (duration_ms: {}", self.duration_ms);
        for (key, v) in [
            ("attack", self.attack),
            ("defense", self.defense),
            ("max_hp", self.max_hp),
            ("max_mp", self.max_mp),
            ("mp_regen", self.mp_regen),
            ("move_pct", self.move_pct),
        ] {
            if v != 0 {
                s.push_str(&format!(", {key}: {v}"));
            }
        }
        if self.tick_ms != 0 || self.tick_hp != 0 {
            s.push_str(&format!(
                ", tick_ms: {}, tick_hp: {}",
                self.tick_ms, self.tick_hp
            ));
        }
        if self.stun {
            s.push_str(", stun: true");
        }
        if self.silence {
            s.push_str(", silence: true");
        }
        s.push_str("),");
        s
    }

    /// `display.ron` 의 `buffs` 항목.
    pub(crate) fn display_entry(&self, id: u32) -> String {
        let (r, g, b) = self.color;
        format!(
            "{id}: (name: {}, color: ({r:?}, {g:?}, {b:?})),",
            crate::ron_patch::quote(&self.name)
        )
    }
}

/// 두 파일에서 아이템·스킬·드롭 표를 읽는다. 표시 반쪽이 없는 번호는 빈 이름으로 만든다.
/// 필드보스 표의 보스 액터 번호 — 액터 번호 바꾸기가 따라 옮긴다.
pub(crate) fn field_boss_ids(rules: &str) -> Result<Vec<u32>, String> {
    let r: RulesFile = ron::from_str(rules).map_err(|e| format!("{RULES_PATH}: {e}"))?;
    Ok(r.field_bosses.keys().copied().collect())
}

pub(crate) fn table_forms(rules: &str, display: &str) -> Result<TableForms, String> {
    let r: RulesFile = ron::from_str(rules).map_err(|e| format!("{RULES_PATH}: {e}"))?;
    let d: DisplayFile = ron::from_str(display).map_err(|e| format!("{DISPLAY_PATH}: {e}"))?;
    let items = r
        .items
        .iter()
        .map(|(id, it)| {
            let kind = match *it {
                ItemFile::Consumable {
                    heal,
                    mana,
                    max_stack,
                    buff,
                    ..
                } => ItemKindForm::Consumable {
                    buff: buff.unwrap_or(0),
                    heal,
                    mana,
                    max_stack,
                },
                ItemFile::Equipment {
                    slot,
                    attack,
                    defense,
                    ref stats,
                    ref classes,
                    ref power,
                    ..
                } => ItemKindForm::Equipment {
                    slot: slot.into(),
                    attack,
                    defense,
                    bonus: EquipBonusForm {
                        stats: stats.iter().map(|(k, v)| (k.clone(), *v)).collect(),
                        classes: classes.clone(),
                        power: power.as_ref().map(ron_text),
                    },
                },
                ItemFile::SkillBook {
                    skill, max_stack, ..
                } => ItemKindForm::SkillBook { skill, max_stack },
                ItemFile::Material { max_stack, .. } => ItemKindForm::Material { max_stack },
                ItemFile::Block {
                    block, max_stack, ..
                } => ItemKindForm::Block { block, max_stack },
            };
            let look = d.items.get(id);
            (
                *id,
                ItemForm {
                    kind,
                    name: look.map(|l| l.name.clone()).unwrap_or_default(),
                    color: look.map_or((0.9, 0.9, 0.9), |l| l.color),
                    value: it.value(),
                    parts: look
                        .map(|l| {
                            l.parts
                                .iter()
                                .map(|p| PartForm {
                                    sheet: p.sheet.clone(),
                                    tint: p.tint,
                                    race: p.race,
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                    icon: look.and_then(|l| l.icon.clone()),
                },
            )
        })
        .collect();
    let skills = r
        .skills
        .iter()
        .map(|(id, s)| {
            (
                *id,
                SkillForm {
                    range: s.range,
                    cooldown_ms: s.cooldown_ms.base(0),
                    damage_mult: s.damage_mult,
                    mp_cost: s.mp_cost.base(0),
                    radius: s.radius,
                    heal: s.heal.base(0),
                    name: d.skills.get(id).map(|l| l.name.clone()).unwrap_or_default(),
                    description: d
                        .skills
                        .get(id)
                        .map(|l| l.description.clone())
                        .unwrap_or_default(),
                    icon: d.skills.get(id).and_then(|l| l.icon.clone()),
                    fx: d.skills.get(id).map(SkillFx::of).unwrap_or_default(),
                    level: SkillRulesForm {
                        classes: s.classes.clone(),
                        requires: if s.requires == ConditionFile::Always {
                            String::new()
                        } else {
                            ron::to_string(&s.requires).unwrap_or_default()
                        },
                        power: s.power.clone(),
                        cooldown: s.cooldown_ms.formula().unwrap_or("").to_owned(),
                        mp_cost: s.mp_cost.formula().unwrap_or("").to_owned(),
                        heal: s.heal.formula().unwrap_or("").to_owned(),
                        buff: s.buff.unwrap_or(0),
                        projectile_speed: s.projectile_speed,
                        shape: s.shape_text(),
                    },
                },
            )
        })
        .collect();
    let loot = r
        .loot
        .iter()
        .map(|(id, rows)| {
            (
                *id,
                rows.iter()
                    .map(|l| LootRow {
                        item: l.item,
                        count: l.count,
                        chance_per_mille: l.chance_per_mille,
                    })
                    .collect(),
            )
        })
        .collect();
    let shops = r
        .shops
        .iter()
        .map(|(id, s)| {
            (
                *id,
                ShopForm {
                    goods: s
                        .goods
                        .iter()
                        .map(|g| (g.item, g.price, g.currency))
                        .collect(),
                    buy_rate: s.buy_rate,
                },
            )
        })
        .collect();
    let crafts = r
        .crafts
        .iter()
        .map(|(id, c)| {
            (
                *id,
                CraftForm {
                    recipes: c
                        .recipes
                        .iter()
                        .map(|rc| RecipeForm {
                            inputs: rc.inputs.iter().map(|i| (i.item, i.count)).collect(),
                            fee: rc.fee,
                            output: rc.output,
                            count: rc.count,
                            requires: if rc.requires == ConditionFile::Always {
                                String::new()
                            } else {
                                ron::to_string(&rc.requires).unwrap_or_default()
                            },
                        })
                        .collect(),
                },
            )
        })
        .collect();
    let teleports = r
        .teleports
        .iter()
        .map(|(id, t)| {
            let names = d.teleports.get(id);
            (
                *id,
                TeleportForm {
                    destinations: t
                        .destinations
                        .iter()
                        .enumerate()
                        .map(|(i, dest)| DestForm {
                            name: names.and_then(|n| n.get(i)).cloned().unwrap_or_default(),
                            level: dest.level.clone(),
                            pos: dest.pos,
                            price: dest.price,
                        })
                        .collect(),
                },
            )
        })
        .collect();
    let buffs = r
        .buffs
        .iter()
        .map(|(id, b)| {
            let look = d.buffs.get(id);
            (
                *id,
                BuffForm {
                    name: look.map(|l| l.name.clone()).unwrap_or_default(),
                    color: look.map_or_else(default_buff_color, |l| l.color),
                    duration_ms: b.duration_ms,
                    attack: b.attack,
                    defense: b.defense,
                    max_hp: b.max_hp,
                    max_mp: b.max_mp,
                    mp_regen: b.mp_regen,
                    move_pct: b.move_pct,
                    tick_ms: b.tick_ms,
                    tick_hp: b.tick_hp,
                    stun: b.stun,
                    silence: b.silence,
                },
            )
        })
        .collect();
    Ok(TableForms {
        buffs,
        items,
        skills,
        loot,
        shops,
        crafts,
        teleports,
        starting_kit: r.starting_kit.iter().map(|s| s.item).collect(),
        player_attack: r.player_attack,
        accessories: {
            let names: BTreeMap<u16, String> = d
                .accessories
                .iter()
                .map(|(k, l)| (*k, l.name.clone()))
                .collect();
            r.accessory_slots
                .keys()
                .map(|k| (*k, accessory_name(&names, *k)))
                .collect()
        },
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// 게임 규칙 설정 — 번호 표가 아닌 한 벌짜리 값들 (시드·플레이어 공격·기본 액터·진영·시작 소지품)
// ─────────────────────────────────────────────────────────────────────────────

/// 진영 관계 — 편집기용 (파일 형식 타입을 밖에 내보내지 않으려고 따로 둔다).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum RelationChoice {
    #[default]
    Hostile,
    Neutral,
    Friendly,
}

impl RelationChoice {
    pub(crate) const ALL: [Self; 3] = [Self::Hostile, Self::Neutral, Self::Friendly];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Hostile => "적대",
            Self::Neutral => "중립",
            Self::Friendly => "우호",
        }
    }

    /// 파일에 적는 이름.
    fn ron(self) -> &'static str {
        match self {
            Self::Hostile => "Hostile",
            Self::Neutral => "Neutral",
            Self::Friendly => "Friendly",
        }
    }
}

/// 진영 관계 한 줄 (대칭).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct RelationRow {
    pub(crate) a: u32,
    pub(crate) b: u32,
    pub(crate) relation: RelationChoice,
}

/// 마커 종류 — 기본 액터 칸의 순서 (파일의 `default_actors` 키와 같다).
pub(crate) const MARKER_KINDS: [(&str, &str); 3] = [
    ("Player", "플레이어 스폰"),
    ("Npc", "NPC"),
    ("Monster", "몬스터"),
];

/// `rules.ron` 의 한 벌짜리 값들 — 파일에 적힌 그대로.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct SettingsForm {
    pub(crate) seed: u64,
    /// 플레이어가 클릭으로 공격할 때 쓰는 스킬.
    pub(crate) player_attack: u32,
    /// [`MARKER_KINDS`] 순서의 기본 액터 번호.
    pub(crate) default_actors: [u32; 3],
    pub(crate) relations: Vec<RelationRow>,
    /// `(아이템, 개수)`.
    pub(crate) starting_kit: Vec<(u32, u32)>,
    /// 기본 부활 — `(대기 ms, HP %, 경험치 손실 %)`.
    pub(crate) revive: (u32, u32, u32),
    /// 부활 뒤 보호 (ms).
    pub(crate) revive_protect_ms: u32,
    /// 땅의 아이템 소멸 시간 (ms, 0 = 남음).
    pub(crate) ground_item_ms: u32,
}

pub(crate) fn settings_form(rules: &str) -> Result<SettingsForm, String> {
    let r: RulesFile = ron::from_str(rules).map_err(|e| format!("{RULES_PATH}: {e}"))?;
    let actor = |k: MarkerKindFile| r.default_actors.get(&k).copied().unwrap_or(0);
    Ok(SettingsForm {
        seed: r.seed,
        player_attack: r.player_attack,
        default_actors: [
            actor(MarkerKindFile::Player),
            actor(MarkerKindFile::Npc),
            actor(MarkerKindFile::Monster),
        ],
        relations: r
            .relations
            .iter()
            .map(|x| RelationRow {
                a: x.a,
                b: x.b,
                relation: match x.relation {
                    RelationKindFile::Hostile => RelationChoice::Hostile,
                    RelationKindFile::Neutral => RelationChoice::Neutral,
                    RelationKindFile::Friendly => RelationChoice::Friendly,
                },
            })
            .collect(),
        starting_kit: r.starting_kit.iter().map(|s| (s.item, s.count)).collect(),
        revive: (
            r.revive.delay_ms,
            r.revive.hp_percent,
            r.revive.exp_loss_percent,
        ),
        ground_item_ms: r.ground_item_ms,
        revive_protect_ms: r.revive.protect_ms,
    })
}

/// 설정을 `rules.ron` 텍스트에 끼운다 — 그 줄·그 블록만 바꾸고 나머지 주석은 둔다.
/// 결과는 **두 파일을 함께 다시 검증**한 뒤에만 돌려준다 (없는 스킬·액터·아이템을 가리키면 거부).
///
/// ⚠ `relations`·`starting_kit`·`default_actors` 블록 **안**의 주석은 남지 않는다 (블록을 다시 쓴다).
pub(crate) fn patch_settings(
    rules: &str,
    display: &str,
    f: &SettingsForm,
) -> Result<String, String> {
    use crate::ron_patch::{replace_block, replace_field};
    let mut text = replace_field(rules, "seed", &f.seed.to_string())?;
    text = replace_field(&text, "player_attack", &f.player_attack.to_string())?;
    let actors: Vec<String> = MARKER_KINDS
        .iter()
        .zip(f.default_actors)
        .map(|((key, _), id)| format!("{key}: {id},"))
        .collect();
    text = replace_block(&text, "default_actors", '{', &actors)?;
    let relations: Vec<String> = f
        .relations
        .iter()
        .map(|r| format!("(a: {}, b: {}, relation: {}),", r.a, r.b, r.relation.ron()))
        .collect();
    text = replace_block(&text, "relations", '[', &relations)?;
    let kit: Vec<String> = f
        .starting_kit
        .iter()
        .map(|(item, count)| format!("(item: {item}, count: {count}),"))
        .collect();
    text = replace_block(&text, "starting_kit", '[', &kit)?;
    let (delay, hp, loss) = f.revive;
    let protect = match f.revive_protect_ms {
        0 => String::new(),
        ms => format!(", protect_ms: {ms}"),
    };
    let revive =
        format!("(delay_ms: {delay}, hp_percent: {hp}, exp_loss_percent: {loss}{protect})");
    text = set_or_append(&text, "revive", &revive)?;
    text = set_or_append(&text, "ground_item_ms", &f.ground_item_ms.to_string())?;
    GameData::parse(&text, display)?;
    Ok(text)
}

/// 한 줄 필드를 바꾼다 — 예전 파일이라 줄이 없으면 맨 끝 `)` 앞에 넣는다.
fn set_or_append(text: &str, field: &str, value: &str) -> Result<String, String> {
    if let Ok(t) = crate::ron_patch::replace_field(text, field, value) {
        return Ok(t);
    }
    let end = text
        .rfind(')')
        .ok_or_else(|| String::from("rules.ron 의 끝 `)` 을 찾지 못함"))?;
    Ok(format!(
        "{}    {field}: {value},\n{}",
        &text[..end],
        &text[end..]
    ))
}

/// `rules.ron` 의 트리거 중 그 아이템(`item`)이나 액터(`actor`)를 가리키는 것의 번호 (R1).
/// 콘텐츠 브라우저가 지우기를 거부하거나 번호 바꾸기를 확인할 때 쓴다.
pub(crate) fn triggers_using(
    rules: &str,
    item: Option<u32>,
    actor: Option<u32>,
) -> Result<Vec<u32>, String> {
    let r: RulesFile = ron::from_str(rules).map_err(|e| format!("{RULES_PATH}: {e}"))?;
    Ok(r.triggers
        .iter()
        .filter(|(_, t)| {
            let refs = trigger_file::refs(t);
            item.is_some_and(|i| refs.items.contains(&i))
                || actor.is_some_and(|a| refs.actors.contains(&a))
        })
        .map(|(id, _)| *id)
        .collect())
}

/// `rules.ron` 의 퀘스트 중 그 아이템(`item`)이나 액터(`actor`)를 가리키는 것의 번호 (R5).
pub(crate) fn quests_using(
    rules: &str,
    item: Option<u32>,
    actor: Option<u32>,
) -> Result<Vec<u32>, String> {
    let r: RulesFile = ron::from_str(rules).map_err(|e| format!("{RULES_PATH}: {e}"))?;
    Ok(r.quests
        .iter()
        .filter(|(_, q)| {
            let refs = quest_file::refs(q);
            item.is_some_and(|i| refs.items.contains(&i))
                || actor.is_some_and(|a| refs.actors.contains(&a))
        })
        .map(|(id, _)| *id)
        .collect())
}

/// 스킬 `skill` 을 쓰는 곳 (R3) — 지우기 전에 사람이 읽을 이유로. 액터·플레이어 공격은 부르는 쪽이 따로 본다.
pub(crate) fn skill_users(rules: &str, skill: u32) -> Result<Vec<String>, String> {
    let r: RulesFile = ron::from_str(rules).map_err(|e| format!("{RULES_PATH}: {e}"))?;
    let mut out = Vec::new();
    for (id, c) in &r.classes {
        if c.skills.contains(&skill) {
            out.push(format!("직업 #{id} 시작 스킬"));
        }
    }
    for (id, item) in &r.items {
        if matches!(item, ItemFile::SkillBook { skill: s, .. } if *s == skill) {
            out.push(format!("스킬북 아이템 #{id}"));
        }
    }
    for (id, s) in &r.skills {
        if *id != skill
            && trigger_file::condition_refs_of(&s.requires)
                .skills
                .contains(&skill)
        {
            out.push(format!("스킬 #{id} 의 습득 조건"));
        }
    }
    let triggers: Vec<String> = r
        .triggers
        .iter()
        .filter(|(_, t)| trigger_file::refs(t).skills.contains(&skill))
        .map(|(id, _)| format!("#{id}"))
        .collect();
    if !triggers.is_empty() {
        out.push(format!("트리거 {}", triggers.join(", ")));
    }
    // 퀘스트의 보상·단계 효과·조건 (R5).
    for (id, q) in &r.quests {
        if quest_file::refs(q).skills.contains(&skill) {
            out.push(format!("퀘스트 #{id}"));
        }
    }
    Ok(out)
}

/// 장신구 칸 한 줄 — 종류 번호, 칸 수(`rules.ron`), 이름(`display.ron`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct AccessoryRow {
    pub(crate) kind: u16,
    pub(crate) count: u8,
    pub(crate) name: String,
}

/// 장신구 칸 표 — 두 파일에서 읽는다. 칸 수 번호 순.
pub(crate) fn accessory_rows(rules: &str, display: &str) -> Result<Vec<AccessoryRow>, String> {
    let r: RulesFile = ron::from_str(rules).map_err(|e| format!("{RULES_PATH}: {e}"))?;
    let d: DisplayFile = ron::from_str(display).map_err(|e| format!("{DISPLAY_PATH}: {e}"))?;
    Ok(r.accessory_slots
        .iter()
        .map(|(kind, count)| AccessoryRow {
            kind: *kind,
            count: *count,
            name: d
                .accessories
                .get(kind)
                .map(|l| l.name.clone())
                .unwrap_or_default(),
        })
        .collect())
}

/// 장신구 칸 표를 두 파일에 끼운다 — `accessory_slots`(규칙)·`accessories`(이름) 블록만 다시 쓴다.
/// 같은 종류가 두 번이면 거부한다. 검증은 부르는 쪽이 두 파일을 함께 한다.
pub(crate) fn patch_accessories(
    rules: &str,
    display: &str,
    rows: &[AccessoryRow],
) -> Result<(String, String), String> {
    let mut seen = std::collections::BTreeSet::new();
    let mut slots = Vec::new();
    let mut names = Vec::new();
    for row in rows {
        if !seen.insert(row.kind) {
            return Err(format!("장신구 종류 {} 가 두 번 있음", row.kind));
        }
        slots.push(format!("{}: {},", row.kind, row.count));
        if !row.name.trim().is_empty() {
            names.push(format!(
                "{}: (name: {}),",
                row.kind,
                crate::ron_patch::quote(row.name.trim())
            ));
        }
    }
    Ok((
        crate::ron_patch::replace_block(rules, "accessory_slots", '{', &slots)?,
        crate::ron_patch::replace_block(display, "accessories", '{', &names)?,
    ))
}

/// 진영 이름 표 — `display.ron` 의 `factions` (P19). 블록이 없으면 빈 표.
pub(crate) fn faction_names(display: &str) -> Result<BTreeMap<u32, String>, String> {
    let d: DisplayFile = ron::from_str(display).map_err(|e| format!("{DISPLAY_PATH}: {e}"))?;
    Ok(d.factions.into_iter().map(|(id, l)| (id, l.name)).collect())
}

/// 진영 이름 표를 `display.ron` 에 끼운다 — `factions` 블록만 통째로 바꾸고 나머지 주석은 둔다.
/// 블록이 없으면 끝 `)` 앞에 새로 넣는다. 검증은 부르는 쪽이 두 파일을 함께 한다.
///
/// ⚠ 블록 **안**의 주석은 남지 않는다 (블록 위 주석은 남는다).
pub(crate) fn patch_faction_names(
    display: &str,
    names: &BTreeMap<u32, String>,
) -> Result<String, String> {
    let entries: Vec<String> = names
        .iter()
        .map(|(id, name)| format!("{id}: (name: {}),", crate::ron_patch::quote(name)))
        .collect();
    crate::ron_patch::replace_block(display, "factions", '{', &entries)
}

/// 규칙·표시 두 파일을 쓴다 — **둘 다 임시 파일에 먼저** 쓴 뒤 이름을 바꾼다 (한쪽만 바뀐 채
/// 멈추는 창을 좁힌다). 부르는 쪽이 `GameData::parse` 로 검증을 마친 텍스트를 넘긴다.
pub(crate) fn write_tables(root: &Path, rules: &str, display: &str) -> Result<(), String> {
    let rules_path = root.join(RULES_PATH);
    let display_path = root.join(DISPLAY_PATH);
    let tmp_rules = rules_path.with_extension("ron.tmp");
    let tmp_display = display_path.with_extension("ron.tmp");
    let io = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
    std::fs::write(&tmp_rules, rules).map_err(|e| io(&tmp_rules, e))?;
    if let Err(e) = std::fs::write(&tmp_display, display) {
        let _ = std::fs::remove_file(&tmp_rules);
        return Err(io(&tmp_display, e));
    }
    std::fs::rename(&tmp_rules, &rules_path).map_err(|e| io(&rules_path, e))?;
    std::fs::rename(&tmp_display, &display_path).map_err(|e| io(&display_path, e))
}

/// 스탯 디자이너의 폼 (R2) — 두 파일의 `stats`·`classes` 블록에서.
pub(crate) fn stat_form(rules: &str, display: &str) -> Result<class_file::StatForm, String> {
    let r: RulesFile = ron::from_str(rules).map_err(|e| format!("{RULES_PATH}: {e}"))?;
    let d: DisplayFile = ron::from_str(display).map_err(|e| format!("{DISPLAY_PATH}: {e}"))?;
    let labels = d.stats.into_iter().map(|(k, l)| (k, l.name)).collect();
    Ok(class_file::StatForm::from_blocks(
        &r.stats, &r.classes, &d.classes, &labels,
    ))
}

/// 폼을 두 파일에 써 넣고 **게임과 같은 검사**로 다시 읽어 본다 (R2). 통과해야 결과를 돌려준다.
pub(crate) fn patch_stat_form(
    rules: &str,
    display: &str,
    form: &class_file::StatForm,
) -> Result<(String, String), String> {
    let (rules, display) = form.patch(rules, display)?;
    GameData::parse(&rules, &display)?;
    Ok((rules, display))
}

/// 퀘스트 디자이너의 폼 (R5) — 번호 → 폼.
pub(crate) fn quest_forms(
    rules: &str,
    display: &str,
) -> Result<BTreeMap<u32, quest_file::QuestForm>, String> {
    let r: RulesFile = ron::from_str(rules).map_err(|e| format!("{RULES_PATH}: {e}"))?;
    let d: DisplayFile = ron::from_str(display).map_err(|e| format!("{DISPLAY_PATH}: {e}"))?;
    Ok(r.quests
        .iter()
        .map(|(id, q)| (*id, quest_file::QuestForm::from_file(q, d.quests.get(id))))
        .collect())
}

/// 퀘스트 하나를 두 파일에 끼우고 **게임과 같은 검사**로 다시 읽어 본다 (R5).
pub(crate) fn patch_quest(
    rules: &str,
    display: &str,
    id: u32,
    form: &quest_file::QuestForm,
) -> Result<(String, String), String> {
    use crate::ron_patch::{ensure_map_block, upsert_entry};
    let rules = upsert_entry(
        &ensure_map_block(rules, "quests")?,
        "quests",
        id,
        &form.rules_entry(id)?,
    )?;
    let display = upsert_entry(
        &ensure_map_block(display, "quests")?,
        "quests",
        id,
        &form.display_entry(id),
    )?;
    GameData::parse(&rules, &display)?;
    Ok((rules, display))
}

/// 퀘스트 하나를 두 파일에서 뺀다 (R5) — 쓰는 곳(NPC 기능·조건·효과)이 있으면 검사가 막는다.
pub(crate) fn remove_quest(
    rules: &str,
    display: &str,
    id: u32,
) -> Result<(String, String), String> {
    let (rules, _) = crate::ron_patch::remove_entry(rules, "quests", id)?;
    let display = match crate::ron_patch::remove_entry(display, "quests", id) {
        Ok((text, _)) => text,
        Err(_) => display.to_owned(), // 제목이 없던 퀘스트
    };
    GameData::parse(&rules, &display)?;
    Ok((rules, display))
}

/// 트리거 폼들 (T5).
pub(crate) fn trigger_forms(
    rules: &str,
    display: &str,
) -> Result<BTreeMap<u32, trigger_file::TriggerForm>, String> {
    let r: RulesFile = ron::from_str(rules).map_err(|e| format!("{RULES_PATH}: {e}"))?;
    let d: DisplayFile = ron::from_str(display).map_err(|e| format!("{DISPLAY_PATH}: {e}"))?;
    Ok(r.triggers
        .iter()
        .map(|(id, t)| {
            let name = d
                .triggers
                .get(id)
                .map(|l| l.name.clone())
                .unwrap_or_default();
            (*id, trigger_file::TriggerForm::from_file(t, name))
        })
        .collect())
}

/// 트리거 하나를 두 파일에 끼운다 (T5) — 게임과 같은 검사를 통과해야 한다. 이름이 비면 표시 쪽은 비운다.
pub(crate) fn patch_trigger(
    rules: &str,
    display: &str,
    id: u32,
    form: &trigger_file::TriggerForm,
) -> Result<(String, String), String> {
    use crate::ron_patch::{ensure_map_block, remove_entry, upsert_entry};
    let rules = upsert_entry(
        &ensure_map_block(rules, "triggers")?,
        "triggers",
        id,
        &form.rules_entry(id),
    )?;
    let display = if form.name.trim().is_empty() {
        remove_entry(display, "triggers", id).map_or_else(|_| display.to_owned(), |(t, _)| t)
    } else {
        upsert_entry(
            &ensure_map_block(display, "triggers")?,
            "triggers",
            id,
            &form.display_entry(id),
        )?
    };
    GameData::parse(&rules, &display)?;
    Ok((rules, display))
}

/// 트리거 하나를 두 파일에서 뺀다 (T5).
pub(crate) fn remove_trigger(
    rules: &str,
    display: &str,
    id: u32,
) -> Result<(String, String), String> {
    let (rules, _) = crate::ron_patch::remove_entry(rules, "triggers", id)?;
    let display = crate::ron_patch::remove_entry(display, "triggers", id)
        .map_or_else(|_| display.to_owned(), |(t, _)| t);
    GameData::parse(&rules, &display)?;
    Ok((rules, display))
}

/// 규칙·표시 파일의 지금 텍스트 — 디스크가 있으면 그것, 없으면 내장본 (읽기 규칙과 같다).
pub(crate) fn data_texts() -> Result<(String, String), String> {
    data_texts_in(Path::new(""))
}

/// [`data_texts`] 를 `root` 프로젝트에서.
pub(crate) fn data_texts_in(root: &Path) -> Result<(String, String), String> {
    Ok((
        read_or_embedded(&root.join(RULES_PATH), EMBEDDED_RULES)?,
        read_or_embedded(&root.join(DISPLAY_PATH), EMBEDDED_DISPLAY)?,
    ))
}

/// 3D 모델 파일인가 (`.glb`) — 시트 자리에 적혀도 시트로 읽지 않는다.
pub(crate) fn is_mesh_path(path: &str) -> bool {
    path.ends_with(".glb")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_goblin_carries_its_script() {
        let data = GameData::embedded();
        assert_eq!(
            data.actor_script(ActorId::new(102)),
            Some("scripts/goblin.rhai")
        );
        assert_eq!(data.actor_script(ActorId::new(100)), None);
        let (path, source) = data.script_sources().next().unwrap();
        assert_eq!(path, "scripts/goblin.rhai");
        assert!(source.contains("fn on_tick(me, dt)"));
    }

    #[test]
    fn script_paths_must_work_on_both_operating_systems() {
        assert!(script_path_ok("scripts/goblin.rhai"));
        assert!(script_path_ok("boss.rhai"));
        for bad in [
            "scripts/Goblin.rhai",  // 리눅스에서는 다른 파일
            "scripts\\goblin.rhai", // 리눅스에서는 이름의 일부
            "/scripts/goblin.rhai", // 절대 경로
            "C:/goblin.rhai",
            "../goblin.rhai", // data/ 밖
            "scripts//goblin.rhai",
            "scripts/goblin.lua",
        ] {
            assert!(!script_path_ok(bad), "{bad} 를 받아들였다");
        }
    }

    #[test]
    fn only_equipment_with_parts_changes_the_look() {
        // 모자(2101)는 시트 외형이 있는 장비, 숏소드(1101)는 3D 장비(.glb)뿐이라 시트 외형이 없다.
        let display = crate::fixture::text("data/display.ron").replacen(
            "2101: (name: \"모자\", color: (0.95, 0.85, 0.40), parts: [",
            "2101: (name: \"모자\", color: (0.95, 0.85, 0.40), parts: [(sheet: \"hat.sheet.ron\", tint: (1.0, 0.5, 0.5)), ",
            1,
        );
        let data = GameData::parse(crate::fixture::text("data/rules.ron"), &display).unwrap();
        let items = data.sprite_sources().item_parts;
        // grim 장비(1201~2503)도 외형 파츠를 가진다 — 모자와 숏소드만 본다
        assert!(
            !items.iter().any(|(id, _)| *id == ItemId(1101)),
            "숏소드는 시트 외형이 없다 — 3D 장비는 시트로 읽지 않는다"
        );
        let hat = items
            .iter()
            .find(|(id, _)| *id == ItemId(2101))
            .expect("모자");
        assert_eq!(hat.1[0].tint, [1.0, 0.5, 0.5, 1.0]);
        assert_eq!(hat.1[0].slot, None);
        let plate = items
            .iter()
            .find(|(id, _)| *id == ItemId(2205))
            .expect("판금 갑옷");
        // 상의 + 망토 — 4방향(grim)·8방향(grim_iso)판이 함께 있고 몸과 맞는 쪽이 그려진다.
        assert_eq!(plate.1.len(), 4, "판금 = (상의 + 망토) × 두 시점");
    }

    /// 3D 장비 (.glb) 는 시트가 아니고, 종족마다 자기 메쉬를 고른다.
    #[test]
    fn three_d_gear_is_picked_per_race() {
        let data = GameData::parse(
            crate::fixture::text("data/rules.ron"),
            crate::fixture::text("data/display.ron"),
        )
        .unwrap();
        assert_eq!(
            data.item_meshes(ItemId(1201), Some(3)),
            vec!["assets/models/starters/troll/weapon_sword.glb"]
        );
        assert!(
            data.item_meshes(ItemId(1201), None).is_empty(),
            "종족이 없으면 종족 전용 메쉬도 없다"
        );
        assert!(data.item_mesh_paths().iter().all(|p| is_mesh_path(p)));
        assert!(
            data.sprite_sources()
                .item_parts
                .iter()
                .flat_map(|(_, parts)| parts)
                .all(|p| !is_mesh_path(&p.sheet))
        );
    }

    /// 새 모양 스킬 (K1) — 조준·범위·효과 목록이 읽히고, 표 편집기를 지나도 그대로 남는다.
    #[test]
    fn a_new_shape_skill_reads_and_survives_the_table_editor() {
        let entry = r#"
        90: (range: 8.0, cooldown_ms: 6000, mp_cost: 20, aim: Caster, cast_ms: 300,
             area: Cone(radius: 3.0, angle: 90.0),
             effects: [Damage(to: Enemies, power: "1200 + int * 10"), Buff(to: Enemies, id: 1), Heal(to: Caster, amount: 15)],
             tags: ["fire", "aoe"]),
        "#;
        let rules = crate::fixture::text("data/rules.ron").replacen(
            "    skills: {\n",
            &format!("    skills: {{\n{entry}"),
            1,
        );
        let data = GameData::parse(&rules, crate::fixture::text("data/display.ron")).unwrap();
        let def = data
            .skills
            .iter()
            .find(|(id, _)| *id == SkillId(90))
            .unwrap()
            .1
            .clone();
        assert_eq!(def.aim, nexus_sim::Aim::Caster);
        assert_eq!(def.cast_ms, 300);
        assert!(matches!(def.area, nexus_sim::Area::Cone { radius, .. } if radius == 3.0));
        assert_eq!(def.effects.len(), 3);
        assert_eq!(def.effects[2].to, nexus_sim::Affects::Caster);
        // 위력은 공식이라 부착 규칙에 효과 0 번으로 들어간다.
        assert!(
            data.skill_rules
                .iter()
                .any(|(id, r)| *id == SkillId(90) && r.amounts.len() == 1)
        );

        // 표 편집기 — 폼으로 읽고 다시 써도 새 칸이 남는다.
        let forms = table_forms(&rules, crate::fixture::text("data/display.ron")).unwrap();
        let line = forms.skills[&90].rules_entry(90);
        for want in [
            "aim: Caster",
            "cast_ms: 300",
            "Cone(radius:3.0,angle:90.0)",
            "Heal(to:Caster,amount:15)",
            "tags: [\"fire\",\"aoe\"]",
        ] {
            assert!(line.contains(want), "{want} 없음 — {line}");
        }
        let again = crate::fixture::text("data/rules.ron").replacen(
            "    skills: {\n",
            &format!("    skills: {{\n        {line}\n"),
            1,
        );
        let back = GameData::parse(&again, crate::fixture::text("data/display.ron")).unwrap();
        let def2 = back
            .skills
            .iter()
            .find(|(id, _)| *id == SkillId(90))
            .unwrap()
            .1
            .clone();
        assert_eq!(def2, def);
    }

    #[test]
    fn new_shape_fields_are_checked() {
        for (bad, why) in [
            (
                "90: (range: 2.0, cooldown_ms: 1, damage_mult: 2.0, effects: [Heal(to: Caster, amount: 1)]),",
                "effects 를 쓰면",
            ),
            (
                "90: (range: 2.0, cooldown_ms: 1, radius: 1.0, area: Circle(radius: 2.0)),",
                "area 와 radius",
            ),
            (
                "90: (range: 2.0, cooldown_ms: 1, area: Cone(radius: 2.0, angle: 0.0)),",
                "Cone 은",
            ),
            (
                "90: (range: 2.0, cooldown_ms: 1, effects: [Buff(to: Enemies, id: 99)]),",
                "없는 버프 99",
            ),
            ("90: (range: 2.0, cooldown_ms: 1, tags: [\"a b\"]),", "표지"),
        ] {
            let rules = crate::fixture::text("data/rules.ron").replacen(
                "    skills: {\n",
                &format!("    skills: {{\n        {bad}\n"),
                1,
            );
            let err =
                GameData::parse(&rules, crate::fixture::text("data/display.ron")).unwrap_err();
            assert!(err.contains(why), "{bad} → {err}");
        }
    }

    #[test]
    fn accessory_kinds_need_slots_and_name_their_positions() {
        let data = GameData::embedded();
        let ring = EquipSlot::Accessory(AccessoryKind(2));
        let second = EquipPos {
            slot: ring,
            index: 1,
        };
        assert_eq!(data.slot_label(second, 2), "반지 2");
        assert_eq!(data.slot_label(EquipSlot::Weapon.into(), 1), "무기");

        // 칸이 없는 종류를 끼는 아이템은 읽을 때 거절한다.
        let rules = crate::fixture::text("data/rules.ron").replacen(
            "2101: Equipment(slot: Head,",
            "2101: Equipment(slot: Accessory(9),",
            1,
        );
        let err = GameData::parse(&rules, crate::fixture::text("data/display.ron")).unwrap_err();
        assert!(err.contains("장신구 종류 9 의 칸이 없음"), "{err}");
    }

    #[test]
    fn the_table_editor_keeps_an_items_look_parts() {
        let mut form = ItemForm::new("판금 갑옷");
        form.kind = ItemKindForm::Equipment {
            slot: SlotChoice::Body,
            attack: 0,
            defense: 8,
            bonus: EquipBonusForm::default(),
        };
        form.parts.push(PartForm {
            sheet: String::from("assets/parts/plate.sheet.ron"),
            tint: (0.8, 0.8, 0.9),
            race: None,
        });
        let line = form.display_entry(2301);
        assert_eq!(
            line,
            "2301: (name: \"판금 갑옷\", color: (0.9, 0.9, 0.9), parts: [(sheet: \"assets/parts/plate.sheet.ron\", tint: (0.8, 0.8, 0.9))]),"
        );
        let entry = line.split_once(": ").unwrap().1.trim_end_matches(',');
        let file: ItemLookFile = ron::from_str(entry).unwrap();
        assert_eq!(file.parts.len(), 1, "표시 파일 형식으로 다시 읽힌다");

        // 장비가 아니게 바꾸면 파츠는 적지 않는다 — 소모품 파츠는 검사에서 거절되므로.
        form.kind = ItemForm::new("").kind;
        assert!(!form.display_entry(2301).contains("parts"));
    }

    #[test]
    fn item_parts_are_only_for_equipment_and_carry_no_slot() {
        let potion = crate::fixture::text("data/display.ron").replacen(
            "501: (name: \"빨간 포션\", color: (0.95, 0.30, 0.30), ",
            "501: (name: \"빨간 포션\", color: (0.95, 0.30, 0.30), parts: [(sheet: \"a.sheet.ron\")], ",
            1,
        );
        let err = GameData::parse(crate::fixture::text("data/rules.ron"), &potion).unwrap_err();
        assert!(err.contains("parts 는 장비에만"), "{err}");

        let slotted = crate::fixture::text("data/display.ron").replacen(
            "2101: (name: \"모자\", color: (0.95, 0.85, 0.40), parts: [",
            "2101: (name: \"모자\", color: (0.95, 0.85, 0.40), parts: [(sheet: \"a.sheet.ron\", slot: Some(Body)), ",
            1,
        );
        let err = GameData::parse(crate::fixture::text("data/rules.ron"), &slotted).unwrap_err();
        assert!(err.contains("slot 을 적지 않음"), "{err}");
    }

    #[test]
    fn a_script_that_is_nowhere_stops_play_with_its_path() {
        let rules = crate::fixture::text("data/rules.ron")
            .replace("scripts/goblin.rhai", "scripts/none.rhai");
        let err = GameData::parse(&rules, crate::fixture::text("data/display.ron"))
            .unwrap()
            .with_scripts(|_| Ok(None))
            .unwrap_err();
        assert!(err.contains("data/scripts/none.rhai 가 없음"), "{err}");

        let rules = crate::fixture::text("data/rules.ron")
            .replace("scripts/goblin.rhai", "Scripts/Goblin.rhai");
        let err = GameData::parse(&rules, crate::fixture::text("data/display.ron")).unwrap_err();
        assert!(err.contains("액터 102: 스크립트 경로"), "{err}");
    }

    #[test]
    fn embedded_data_is_valid() {
        let data = GameData::embedded();
        assert_eq!(data.player_attack(), SkillId(1));
        let monster = data.default_actor(ItemKind::Monster);
        assert_eq!(data.unit_def(monster).loot, Some(LootTableId(1)));
        let npc = data.default_actor(ItemKind::Npc);
        assert!(data.unit_def(npc).immortal);
    }

    #[test]
    fn a_marker_uses_its_actor_type_not_its_kind() {
        // P1 의 요점 — 같은 몬스터 마커라도 타입이 다르면 수치가 다르다.
        let data = GameData::embedded();
        let default_monster = data.default_actor(ItemKind::Monster);
        let other = data
            .actor_catalog()
            .into_iter()
            .map(|(id, _, _)| id)
            .find(|&id| id != default_monster && data.unit_def(id).max_hp > 0)
            .expect("액터 타입이 둘 이상이어야 이 기능에 의미가 있다");

        let resolved = data.resolve_actor(other, ItemKind::Monster);
        assert_eq!(resolved, other, "마커가 정한 타입이 무시됐다");
        assert_ne!(
            data.unit_def(resolved).max_hp,
            data.unit_def(default_monster).max_hp,
            "타입이 달라도 수치가 같으면 시험이 되지 않는다"
        );
    }

    #[test]
    fn an_unset_or_unknown_actor_falls_back_to_the_kind_default() {
        // 존 파일이 예전 것이거나(0), 데이터를 고치는 중에 번호가 사라져도 열려야 한다.
        let data = GameData::embedded();
        for kind in ItemKind::ALL {
            let fallback = data.default_actor(kind);
            assert_eq!(data.resolve_actor(ActorId::DEFAULT, kind), fallback);
            assert_eq!(data.resolve_actor(ActorId::new(9999), kind), fallback);
            assert!(!fallback.is_default(), "{kind:?} 의 기본 액터가 없다");
        }
    }

    #[test]
    fn every_actor_has_a_name_and_every_name_has_stats() {
        // 이름 없는 타입은 드롭다운에서 고를 수 없고, 수치 없는 이름은 스폰할 수 없다.
        let data = GameData::embedded();
        for (id, name, _) in data.actor_catalog() {
            assert!(!name.trim().is_empty(), "액터 {}", id.raw());
            assert!(data.actor_look(id).is_some(), "액터 {}", id.raw());
        }
    }

    #[test]
    fn every_rule_item_has_a_display_entry() {
        // 규칙에만 있고 이름이 없는 아이템은 화면에 "아이템 #번호" 로 나온다 — 데이터 누락이다.
        let data = GameData::embedded();
        for (id, _) in &data.items {
            assert!(
                data.looks.contains_key(&id.0),
                "아이템 {} 의 표시 정보가 없다",
                id.0
            );
        }
    }

    #[test]
    fn rules_file_has_no_display_fields_and_display_has_no_numbers() {
        // 두 파일이 서로의 일을 하지 않는지 — deny_unknown_fields 가 필드를 막고, 여기서는 반대쪽을 본다.
        assert!(
            !crate::fixture::text("data/rules.ron").contains("name:"),
            "규칙 파일에 이름이 들어갔다"
        );
        for field in ["heal", "attack", "range", "chance"] {
            assert!(
                !crate::fixture::text("data/display.ron").contains(field),
                "표시 파일에 수치({field})가 들어갔다"
            );
        }
    }

    #[test]
    fn broken_references_are_reported_together() {
        let rules = crate::fixture::text("data/rules.ron")
            .replacen("basic_attack: Some(2)", "basic_attack: Some(77)", 1)
            .replacen("(item: 909, count: 1", "(item: 4040, count: 1", 1)
            .replacen("player_attack: 1", "player_attack: 99", 1);
        let err = GameData::parse(&rules, crate::fixture::text("data/display.ron")).unwrap_err();
        for expected in [
            "없는 스킬 77",
            "없는 아이템 4040",
            "player_attack: 없는 스킬 99",
        ] {
            assert!(err.contains(expected), "'{expected}' 기대, 실제: {err}");
        }
    }

    #[test]
    fn a_basic_attack_that_costs_more_mp_than_the_actor_ever_has_is_refused() {
        // 슬라임 물기에 MP 를 매기면 MP 가 없는 슬라임은 영영 칠 수 없다.
        let rules = crate::fixture::text("data/rules.ron").replacen(
            "2: (range: 1.5, cooldown_ms: 1200, damage_mult: 1.0),",
            "2: (range: 1.5, cooldown_ms: 1200, damage_mult: 1.0, mp_cost: 5),",
            1,
        );
        assert_ne!(
            rules,
            crate::fixture::text("data/rules.ron"),
            "시험 전제: 스킬 2 줄을 찾았어야 한다"
        );
        let err = GameData::parse(&rules, crate::fixture::text("data/display.ron")).unwrap_err();
        assert!(err.contains("액터 100") && err.contains("MP 5"), "{err}");
    }

    #[test]
    fn hotbar_skills_must_exist_fit_and_not_repeat() {
        let data = GameData::embedded();
        assert_eq!(
            data.actor_skills(ActorId::new(1)),
            [SkillId(5), SkillId(6), SkillId(7), SkillId(8)]
        );
        assert!(data.actor_skills(ActorId::new(100)).is_empty());
        assert_eq!(data.skill_name(SkillId(5)), "강베기");
        assert_eq!(data.skill_name(SkillId(999)), "스킬 #999");

        for (bad, expect) in [
            ("skills: [5, 6, 7, 8],", "없는 스킬 77"),
            ("skills: [5, 6, 7, 8],", "두 번"),
            ("skills: [5, 6, 7, 8],", "9개까지"),
        ] {
            let replacement = match expect {
                "없는 스킬 77" => "skills: [5, 77],",
                "두 번" => "skills: [5, 5],",
                _ => "skills: [1, 2, 3, 4, 5, 6, 1, 2, 3, 4],",
            };
            let rules = crate::fixture::text("data/rules.ron").replacen(bad, replacement, 1);
            assert_ne!(rules, crate::fixture::text("data/rules.ron"), "시험 전제");
            let err =
                GameData::parse(&rules, crate::fixture::text("data/display.ron")).unwrap_err();
            assert!(err.contains(expect), "'{expect}' 기대: {err}");
        }
    }

    #[test]
    fn area_and_heal_skills_are_read_and_checked() {
        let data = GameData::embedded();
        let whirl = data
            .skills
            .iter()
            .find(|(id, _)| *id == SkillId(7))
            .unwrap()
            .1
            .clone();
        let mend = data
            .skills
            .iter()
            .find(|(id, _)| *id == SkillId(8))
            .unwrap()
            .1
            .clone();
        assert_eq!(whirl.area, nexus_sim::Area::Circle { radius: 2.5 });
        assert!(whirl.heal_amount().is_none());
        // 치유는 회복량이 수식이다 (R3) — 정의의 숫자는 "회복 스킬" 로 분류되게 하는 자리 값이고,
        // 실제 양은 쓸 때 수식으로 계산한다 (`play::tests::skill_formulas_scale_with_level_and_stats`).
        assert!(mend.is_heal());

        let wide =
            crate::fixture::text("data/rules.ron").replacen("radius: 2.5", "radius: 99.0", 1);
        let err = GameData::parse(&wide, crate::fixture::text("data/display.ron")).unwrap_err();
        assert!(err.contains("스킬 7") && err.contains("radius"), "{err}");
        // 회복 스킬을 기본 공격·클릭 공격으로 두면 쓸 수 없다.
        let basic = crate::fixture::text("data/rules.ron").replacen(
            "basic_attack: Some(2)",
            "basic_attack: Some(8)",
            1,
        );
        assert_ne!(basic, crate::fixture::text("data/rules.ron"), "시험 전제");
        let err = GameData::parse(&basic, crate::fixture::text("data/display.ron")).unwrap_err();
        assert!(err.contains("회복 스킬"), "{err}");
        let click = crate::fixture::text("data/rules.ron").replacen(
            "player_attack: 1,",
            "player_attack: 8,",
            1,
        );
        assert_ne!(click, crate::fixture::text("data/rules.ron"), "시험 전제");
        let err = GameData::parse(&click, crate::fixture::text("data/display.ron")).unwrap_err();
        assert!(
            err.contains("player_attack") && err.contains("회복"),
            "{err}"
        );
    }

    #[test]
    fn respawn_times_come_from_the_actor_and_are_capped() {
        let data = GameData::embedded();
        assert_eq!(
            data.unit_def(ActorId::new(100)).respawn_ms,
            10_000,
            "슬라임"
        );
        assert_eq!(
            data.unit_def(ActorId::new(1)).respawn_ms,
            0,
            "플레이어는 리스폰하지 않는다"
        );
        let rules = crate::fixture::text("data/rules.ron").replacen(
            "respawn_ms: 10000,",
            "respawn_ms: 36000000,",
            1,
        );
        assert_ne!(rules, crate::fixture::text("data/rules.ron"), "시험 전제");
        let err = GameData::parse(&rules, crate::fixture::text("data/display.ron")).unwrap_err();
        assert!(err.contains("respawn_ms"), "{err}");
    }

    #[test]
    fn the_revive_rule_is_checked_written_and_defaulted() {
        const LINE: &str =
            "revive: (delay_ms: 3000, hp_percent: 100, exp_loss_percent: 0, protect_ms: 3000),";
        let data = GameData::embedded();
        assert_eq!(
            data.revive(),
            RevivePolicy {
                delay: Duration::from_millis(3000),
                hp_per_mille: 1000,
                exp_loss_per_mille: 0,
                protect_ms: 3000,
            }
        );
        let bad =
            crate::fixture::text("data/rules.ron").replacen("hp_percent: 100", "hp_percent: 0", 1);
        assert!(
            GameData::parse(&bad, crate::fixture::text("data/display.ron"))
                .unwrap_err()
                .contains("revive")
        );

        // 줄이 없는 예전 파일도 읽히고(기본값), 설정 창이 저장하면 줄이 생긴다.
        let old = crate::fixture::text("data/rules.ron").replacen(LINE, "", 1);
        assert_ne!(old, crate::fixture::text("data/rules.ron"), "시험 전제");
        assert_eq!(
            GameData::parse(&old, crate::fixture::text("data/display.ron"))
                .unwrap()
                .revive(),
            RevivePolicy {
                protect_ms: 0,
                ..data.revive()
            },
            "예전 파일은 보호 없음"
        );
        let mut form = settings_form(&old).unwrap();
        form.revive = (500, 40, 10);
        let text = patch_settings(&old, crate::fixture::text("data/display.ron"), &form).unwrap();
        let back = GameData::parse(&text, crate::fixture::text("data/display.ron"))
            .unwrap()
            .revive();
        assert_eq!((back.hp_per_mille, back.exp_loss_per_mille), (400, 100));
        // 줄이 있으면 그 줄만 바뀐다.
        let text = patch_settings(
            crate::fixture::text("data/rules.ron"),
            crate::fixture::text("data/display.ron"),
            &form,
        )
        .unwrap();
        assert!(text.contains("revive: (delay_ms: 500, hp_percent: 40, exp_loss_percent: 10),"));
        assert_eq!(
            text.matches("revive:").count(),
            crate::fixture::text("data/rules.ron")
                .matches("revive:")
                .count()
        );
        // 보호 시간은 0 이 아닐 때만 적힌다.
        form.revive_protect_ms = 1500;
        let text = patch_settings(
            crate::fixture::text("data/rules.ron"),
            crate::fixture::text("data/display.ron"),
            &form,
        )
        .unwrap();
        assert!(text.contains("exp_loss_percent: 10, protect_ms: 1500),"));
        let back = GameData::parse(&text, crate::fixture::text("data/display.ron"))
            .unwrap()
            .revive();
        assert_eq!(back.protect_ms, 1500);
        let bad = crate::fixture::text("data/rules.ron").replacen(
            "protect_ms: 3000",
            "protect_ms: 9000000",
            1,
        );
        assert!(GameData::parse(&bad, crate::fixture::text("data/display.ron")).is_err());
    }

    #[test]
    fn ground_item_lifetime_is_checked_written_and_installed() {
        const LINE: &str = "ground_item_ms: 60000,";
        let data = GameData::embedded();
        assert_eq!(
            data.ground_item_lifetime,
            Some(Duration::from_secs(60)),
            "내장 데이터"
        );
        let too_long =
            crate::fixture::text("data/rules.ron").replacen(LINE, "ground_item_ms: 36000000,", 1);
        assert!(
            GameData::parse(&too_long, crate::fixture::text("data/display.ron"))
                .unwrap_err()
                .contains("ground_item_ms")
        );
        // 0 = 영영 남는다.
        let never = crate::fixture::text("data/rules.ron").replacen(LINE, "ground_item_ms: 0,", 1);
        assert_eq!(
            GameData::parse(&never, crate::fixture::text("data/display.ron"))
                .unwrap()
                .ground_item_lifetime,
            None
        );

        // 줄이 없는 예전 파일은 남는 쪽, 설정 창이 저장하면 줄이 생긴다.
        let old = crate::fixture::text("data/rules.ron").replacen(LINE, "", 1);
        assert_ne!(old, crate::fixture::text("data/rules.ron"), "시험 전제");
        assert_eq!(
            GameData::parse(&old, crate::fixture::text("data/display.ron"))
                .unwrap()
                .ground_item_lifetime,
            None
        );
        let mut form = settings_form(&old).unwrap();
        assert_eq!(form.ground_item_ms, 0);
        form.ground_item_ms = 5000;
        let text = patch_settings(&old, crate::fixture::text("data/display.ron"), &form).unwrap();
        assert_eq!(text.matches("ground_item_ms:").count(), 1);
        let back = GameData::parse(&text, crate::fixture::text("data/display.ron")).unwrap();
        assert_eq!(back.ground_item_lifetime, Some(Duration::from_secs(5)));

        // 월드에 들어간다 — 드롭이 5초 뒤 사라진다.
        use nexus_sim::Authority as _;
        let mut world = nexus_sim::SimWorld::new(nexus_sim::TileMap::new(
            4,
            4,
            1.0,
            nexus_core::Vec2::ZERO,
            nexus_sim::Tile::default(),
        ));
        back.install(&mut world);
        let mut auth = nexus_sim::LocalAuthority::new(world);
        let g = auth.world_mut().spawn_ground_item(
            nexus_core::Vec2::ZERO,
            nexus_sim::ItemStack::new(nexus_sim::ItemId(501), 1),
        );
        for _ in 0..99 {
            auth.tick(Duration::from_millis(50));
        }
        assert!(auth.world().ground_item(g).is_some(), "너무 일찍 사라짐");
        auth.tick(Duration::from_millis(50));
        assert!(auth.world().ground_item(g).is_none(), "5초가 지나도 남음");
    }

    #[test]
    fn faction_names_are_display_data_and_checked() {
        let data = GameData::embedded();
        assert_eq!(
            data.faction_list(),
            [(1, "플레이어"), (100, "마을"), (201, "야생 몬스터")]
        );
        let zero = crate::fixture::text("data/display.ron").replacen(
            "1: (name: \"플레이어\"),\n        100",
            "0: (name: \"없음\"),\n        100",
            1,
        );
        assert_ne!(zero, crate::fixture::text("data/display.ron"), "시험 전제");
        assert!(
            GameData::parse(crate::fixture::text("data/rules.ron"), &zero)
                .unwrap_err()
                .contains("표시 진영 0")
        );
        let empty = crate::fixture::text("data/display.ron").replacen(
            "201: (name: \"야생 몬스터\")",
            "201: (name: \" \")",
            1,
        );
        assert!(
            GameData::parse(crate::fixture::text("data/rules.ron"), &empty)
                .unwrap_err()
                .contains("이름이 비어")
        );
        // 규칙 파일에는 이름이 들어가지 않는다 — 반으로 나눈 표 규칙.
        assert!(!crate::fixture::text("data/rules.ron").contains("야생 몬스터\")"));
    }

    #[test]
    fn typos_are_errors_not_silent_defaults() {
        // 필드 이름을 틀리면 기본값으로 조용히 넘어가지 않는다.
        let rules = crate::fixture::text("data/rules.ron").replacen(
            "aggro_range: 6.0",
            "agro_range: 6.0",
            1,
        );
        assert!(GameData::parse(&rules, crate::fixture::text("data/display.ron")).is_err());
    }

    #[test]
    fn a_missing_kind_default_is_reported() {
        // 종류별 기본 액터가 없으면 그 종류의 마커를 스폰할 수 없다.
        let rules = crate::fixture::text("data/rules.ron").replacen("        Player: 1,\n", "", 1);
        let err = GameData::parse(&rules, crate::fixture::text("data/display.ron")).unwrap_err();
        assert!(err.contains("Player"), "{err}");
    }

    #[test]
    fn a_kind_default_pointing_at_nothing_is_reported() {
        let rules = crate::fixture::text("data/rules.ron").replacen(
            "        Monster: 100,",
            "        Monster: 777,",
            1,
        );
        let err = GameData::parse(&rules, crate::fixture::text("data/display.ron")).unwrap_err();
        assert!(err.contains("777"), "{err}");
    }

    #[test]
    fn an_actor_without_a_display_entry_is_reported() {
        // 이름이 없으면 인스펙터에서 고를 수 없다 — 데이터 누락이다.
        let display = crate::fixture::text("data/display.ron").replacen(
            "        101: (",
            "        999: (",
            1,
        );
        let err = GameData::parse(crate::fixture::text("data/rules.ron"), &display).unwrap_err();
        assert!(err.contains("101") && err.contains("999"), "{err}");
    }

    #[test]
    fn unknown_items_fall_back_to_a_number() {
        let data = GameData::embedded();
        assert_eq!(data.item_name(ItemId(501)), "빨간 포션");
        assert_eq!(data.item_name(ItemId(4242)), "아이템 #4242");
    }

    #[test]
    fn a_missing_file_uses_the_embedded_copy_but_a_broken_one_does_not() {
        let dir = std::env::temp_dir().join(format!("nexus-data-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let missing = dir.join("nope.ron");
        assert_eq!(read_or_embedded(&missing, "내장").unwrap(), "내장");

        // 디렉터리를 파일처럼 읽으면 "없음" 이 아닌 오류다 — 내장본으로 넘어가지 않는다.
        assert!(read_or_embedded(&dir, "내장").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
