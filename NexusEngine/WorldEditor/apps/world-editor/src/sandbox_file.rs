//! `rules.ron`·`display.ron` 의 샌드박스 표 — 블록·날씨·바이옴·스폰 규칙·필드보스·특성·스킬 조합.
//!
//! 규칙은 `nexus_sim` 의 `block`·`weather`·`spawn`·`traits`·`fusion` 모듈에 있다 — 여기는 그 **파일 모양**과
//! 검사, 시뮬레이션 타입으로 옮기기뿐이다(`trade_file`·`quest_file` 과 같은 방식). 표는 규칙/표시로 반씩 나눈다.
//!
//! ```ron
//! // rules.ron
//! blocks: { 1: (allowed: [Solid, Platform, Background], hits: 2, item: Some(4001)) },
//! natural_block: 1,               // 번호 없는 막힌 칸을 흙으로 본다 — 저작한 땅을 팔 수 있다
//! weather: { 1: (min_ms: 60000, max_ms: 120000, next: [(2, 1)]) },
//! biomes: { 1: (weathers: [(1, 3), (2, 1)]) },
//! spawn_rules: {
//!     1: (actor: 100, when: Night, max_alive: 3, period_ms: 5000, anchor: AroundPlayer(min: 6.0, max: 10.0)),
//! },
//! field_bosses: { 104: (spawn_rule: 2, trace_flag: 30104, stages: [1, 5, 20]) },
//! traits: { 1: (tracks: [(Kill(), 1)], curve: "5 + level * 5", max_level: 10, per_level: (attack: 1)) },
//! skill_fusions: { 1: (inputs: [5, 8], output: 10) },
//! ```
//!
//! **플래그 번호 대역** — 레시피 해금·업적 카운터·보스 흔적치가 모두 캐릭터 플래그를 쓰므로 섞이지 않게 나눈다:
//!
//! | 대역 | 용도 |
//! |---|---|
//! | 1 ~ 9999 | 퀘스트·트리거의 일반 플래그 |
//! | 10000 + 제작표 × 100 + 레시피 | 레시피 해금 (레시피 `requires` 가 읽는다) |
//! | 20000 + 업적 | 업적 달성 표시 (0/1) — `achievements` 표가 켠다 (`trigger_file::achievement_flag`) |
//! | [`TRACE_FLAG_BASE`] + 보스 액터 | 보스 흔적치 — 필드보스 표의 `trace_flag` 는 이 대역이어야 한다(검사가 지킨다) |

use std::collections::BTreeMap;

use nexus_core::Vec2;
use nexus_sim::{
    ActorType, Anchor, BiomeDef, BiomeId, BlockDef, BlockId, Collision, Condition, FusionDef,
    FusionId, ItemId, LootTableId, SkillId, SpawnRuleDef, SpawnRuleId, Track, TraitBonus, TraitDef,
    TraitId, UnitDef, WeatherDef, WeatherId,
};
use serde::{Deserialize, Serialize};

use crate::trigger_file::{self, ConditionFile, EffectFile, Known};

/// 보스 흔적치 플래그 대역의 시작 — `30000 + 보스 액터 번호` 를 권한다.
pub(crate) const TRACE_FLAG_BASE: u32 = 30_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) enum CollisionFile {
    Solid,
    Platform,
    Background,
}

impl From<CollisionFile> for Collision {
    fn from(c: CollisionFile) -> Self {
        match c {
            CollisionFile::Solid => Self::Solid,
            CollisionFile::Platform => Self::Platform,
            CollisionFile::Background => Self::Background,
        }
    }
}

fn yes() -> bool {
    true
}

fn one() -> u32 {
    1
}

fn solid_only() -> Vec<CollisionFile> {
    vec![CollisionFile::Solid]
}

/// 블록 한 종류 (규칙 반쪽).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BlockFile {
    /// 놓을 때 고를 수 있는 통과 속성. 적지 않으면 `[Solid]`.
    #[serde(default = "solid_only")]
    allowed: Vec<CollisionFile>,
    #[serde(default = "yes")]
    breakable: bool,
    #[serde(default = "one")]
    hits: u32,
    /// 부수면 떨어지는 블록 아이템.
    #[serde(default)]
    item: Option<u32>,
    #[serde(default)]
    loot: Option<u32>,
    /// 채집물 — 붙으면 부수지 않고 캔다(칸은 그대로). `loot` 를 캘 때마다 굴린다.
    #[serde(default)]
    gather: Option<GatherFile>,
}

/// 채집물의 성질 (`nexus_sim::GatherDef`).
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GatherFile {
    /// 한 번 캐는 데 걸리는 시간 (ms).
    #[serde(default = "gather_time")]
    time_ms: u32,
    /// 시든 뒤 다시 자라기까지 (ms).
    #[serde(default = "gather_regrow")]
    regrow_ms: u32,
    /// 시들기 전에 캘 수 있는 횟수.
    #[serde(default = "one")]
    uses: u32,
    /// 캐려면 지녀야 하는 도구 아이템 번호 (가방에 있거나 입고 있으면 된다).
    #[serde(default)]
    tool: Option<u32>,
}

fn gather_time() -> u32 {
    nexus_sim::GatherDef::default().time_ms
}

fn gather_regrow() -> u32 {
    nexus_sim::GatherDef::default().regrow_ms
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WeatherFile {
    min_ms: u32,
    max_ms: u32,
    #[serde(default)]
    next: Vec<(u16, u32)>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BiomeFile {
    #[serde(default)]
    weathers: Vec<(u16, u32)>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub(crate) enum AnchorFile {
    Area { center: (f32, f32), radius: f32 },
    AroundPlayer { min: f32, max: f32 },
}

fn five_seconds() -> u32 {
    5000
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SpawnRuleFile {
    actor: u32,
    #[serde(default)]
    biome: Option<u16>,
    #[serde(default = "trigger_file::always")]
    when: ConditionFile,
    #[serde(default = "one")]
    max_alive: u32,
    period_ms: u32,
    anchor: AnchorFile,
    #[serde(default)]
    unique: bool,
    #[serde(default)]
    cooldown_ms: u32,
    #[serde(default = "five_seconds")]
    corpse_ms: u32,
}

/// 필드보스 — 키는 보스 액터 번호. 도감 단계는 흔적치 플래그가 `stages` 의 임계값을 몇 개 넘었는가.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FieldBossFile {
    spawn_rule: u32,
    trace_flag: u32,
    stages: Vec<i32>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub(crate) enum TrackFile {
    Kill {
        #[serde(default)]
        actor: Option<u32>,
    },
    PickUp {
        #[serde(default)]
        item: Option<u32>,
    },
    Craft {
        #[serde(default)]
        item: Option<u32>,
    },
    Break {
        #[serde(default)]
        block: Option<u16>,
    },
    Place {
        #[serde(default)]
        block: Option<u16>,
    },
    /// 채집 — 다 캔 한 번이 1.
    Gather {
        #[serde(default)]
        block: Option<u16>,
    },
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct TraitBonusFile {
    max_hp: i32,
    max_mp: i32,
    attack: i32,
    defense: i32,
    move_pct: i32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TraitFile {
    tracks: Vec<(TrackFile, u32)>,
    /// 다음 레벨까지 필요한 경험치 — 변수 `level`(0 부터).
    curve: String,
    max_level: u32,
    #[serde(default)]
    per_level: TraitBonusFile,
    #[serde(default)]
    hidden: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FusionFile {
    inputs: Vec<u32>,
    output: u32,
    #[serde(default)]
    consume: bool,
    #[serde(default = "trigger_file::always")]
    requires: ConditionFile,
}

/// 레벨의 게임 모드 — `levels/*.level.ron` 의 `mode`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub(crate) enum ModeFile {
    /// 목표 없음 — 기본.
    #[default]
    Free,
    /// 보스레이드 — 던전 클리어(`clear`)가 곧 목표다. 레벨에 `clear` 가 있어야 한다.
    Raid,
    /// 버티기 — `duration_ms` 동안 쓰러지지 않으면 클리어.
    Survival {
        duration_ms: u32,
        #[serde(default)]
        rewards: Vec<EffectFile>,
    },
}

impl ModeFile {
    pub(crate) fn is_free(&self) -> bool {
        *self == Self::Free
    }

    pub(crate) fn survival(&self) -> Option<nexus_sim::SurvivalDef> {
        match self {
            Self::Survival {
                duration_ms,
                rewards,
            } => Some(nexus_sim::SurvivalDef {
                duration_ms: *duration_ms,
                rewards: rewards.iter().map(|e| (*e).into()).collect(),
            }),
            _ => None,
        }
    }

    pub(crate) fn label(&self) -> &'static str {
        match self {
            Self::Free => "자유",
            Self::Raid => "보스레이드",
            Self::Survival { .. } => "생존",
        }
    }
}

// ── 표시 반쪽 ────────────────────────────────────────────────────────────────

fn white() -> (f32, f32, f32) {
    (1.0, 1.0, 1.0)
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BlockLookFile {
    pub(crate) name: String,
    pub(crate) color: (f32, f32, f32),
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WeatherLookFile {
    pub(crate) name: String,
    /// 하늘·주변에 곱할 색 (sRGB).
    #[serde(default = "white")]
    pub(crate) tint: (f32, f32, f32),
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NameFile {
    pub(crate) name: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TraitLookFile {
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) description: String,
    /// 특성창 칸 그림 — 없으면 색 네모.
    #[serde(default)]
    pub(crate) icon: Option<crate::game_data::IconFile>,
}

/// 도감 단계마다 드러나는 글 — `stages[k]` 는 임계값 k+1 개를 넘으면 보인다.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FieldBossLookFile {
    pub(crate) stages: Vec<String>,
}

// ── 묶음 ─────────────────────────────────────────────────────────────────────

/// 규칙 파일의 샌드박스 표 묶음 — `RulesFile` 이 들고 있는 필드를 빌려 와 한 번에 검사·변환한다.
pub(crate) struct Tables<'a> {
    pub(crate) blocks: &'a BTreeMap<u16, BlockFile>,
    pub(crate) natural_block: u16,
    pub(crate) weather: &'a BTreeMap<u16, WeatherFile>,
    pub(crate) biomes: &'a BTreeMap<u16, BiomeFile>,
    pub(crate) spawn_rules: &'a BTreeMap<u32, SpawnRuleFile>,
    pub(crate) field_bosses: &'a BTreeMap<u32, FieldBossFile>,
    pub(crate) traits: &'a BTreeMap<u16, TraitFile>,
    pub(crate) fusions: &'a BTreeMap<u32, FusionFile>,
}

/// 표시 파일의 샌드박스 표 묶음.
pub(crate) struct Looks<'a> {
    pub(crate) blocks: &'a BTreeMap<u16, BlockLookFile>,
    pub(crate) weather: &'a BTreeMap<u16, WeatherLookFile>,
    pub(crate) biomes: &'a BTreeMap<u16, NameFile>,
    pub(crate) traits: &'a BTreeMap<u16, TraitLookFile>,
    pub(crate) field_bosses: &'a BTreeMap<u32, FieldBossLookFile>,
}

/// 스폰 규칙이 세우는 유닛의 수치 — 액터 표에서 푼다.
pub(crate) type ActorDefs<'a> = &'a dyn Fn(u32) -> Option<UnitDef>;

/// 블록 아이템이 가리키는 블록이 있는지 등, 다른 표와의 연결까지 본다.
pub(crate) fn validate(
    t: &Tables<'_>,
    l: &Looks<'_>,
    known: &Known<'_>,
    block_items: &[(u32, u16)],
) -> Vec<String> {
    let mut errors = Vec::new();
    let mut err = |m: String| errors.push(m);
    for (id, b) in t.blocks {
        if *id == 0 {
            err(String::from("블록 0 은 '없음' 예약 번호"));
        }
        if b.hits == 0 {
            err(format!("블록 {id}: hits 는 1 이상"));
        }
        if b.allowed.is_empty() {
            err(format!("블록 {id}: allowed 가 비어 있음"));
        }
        if let Some(i) = b.item
            && !(known.item)(i)
        {
            err(format!("블록 {id}: 없는 아이템 {i}"));
        }
        if let Some(x) = b.loot
            && !(known.loot)(x)
        {
            err(format!("블록 {id}: 없는 드롭 표 {x}"));
        }
        if !l.blocks.contains_key(id) {
            err(format!("블록 {id}: display.ron 에 이름이 없음"));
        }
    }
    if t.natural_block != 0 && !t.blocks.contains_key(&t.natural_block) {
        err(format!("natural_block: 없는 블록 {}", t.natural_block));
    }
    for (item, block) in block_items {
        if !t.blocks.contains_key(block) {
            err(format!("아이템 {item}: 없는 블록 {block}"));
        }
    }
    for (id, w) in t.weather {
        if *id == 0 {
            err(String::from("날씨 0 은 '없음' 예약 번호"));
        }
        if w.max_ms == 0 || w.min_ms > w.max_ms {
            err(format!("날씨 {id}: min_ms ≤ max_ms, max_ms > 0"));
        }
        for (n, _) in &w.next {
            if !t.weather.contains_key(n) {
                err(format!("날씨 {id}: next 에 없는 날씨 {n}"));
            }
        }
        if !l.weather.contains_key(id) {
            err(format!("날씨 {id}: display.ron 에 이름이 없음"));
        }
    }
    for (id, b) in t.biomes {
        for (w, _) in &b.weathers {
            if !t.weather.contains_key(w) {
                err(format!("바이옴 {id}: 없는 날씨 {w}"));
            }
        }
    }
    for (id, s) in t.spawn_rules {
        let mut e = |m: String| err(format!("스폰 규칙 {id}: {m}"));
        if !(known.actor)(s.actor) {
            e(format!("없는 액터 {}", s.actor));
        }
        if let Some(b) = s.biome
            && !t.biomes.contains_key(&b)
        {
            e(format!("없는 바이옴 {b}"));
        }
        if s.period_ms < 50 {
            e(String::from("period_ms 는 50 이상"));
        }
        let ok = match s.anchor {
            AnchorFile::Area { center, radius } => {
                center.0.is_finite() && center.1.is_finite() && radius.is_finite() && radius >= 0.0
            }
            AnchorFile::AroundPlayer { min, max } => {
                min.is_finite() && max.is_finite() && min >= 0.0 && max >= min
            }
        };
        if !ok {
            e(String::from("anchor 의 값이 잘못됨 (0 이상, min ≤ max)"));
        }
        trigger_file::check_condition(&s.when, 0, known, &mut e);
    }
    for (actor, f) in t.field_bosses {
        let mut e = |m: String| err(format!("필드보스 {actor}: {m}"));
        if !(known.actor)(*actor) {
            e(String::from("없는 액터"));
        }
        match t.spawn_rules.get(&f.spawn_rule) {
            None => e(format!("없는 스폰 규칙 {}", f.spawn_rule)),
            Some(s) if s.actor != *actor => e(format!(
                "스폰 규칙 {} 은(는) 다른 액터 {} 를 세운다",
                f.spawn_rule, s.actor
            )),
            Some(s) if !s.unique => e(format!("스폰 규칙 {} 이 unique 가 아님", f.spawn_rule)),
            Some(_) => {}
        }
        if f.trace_flag < TRACE_FLAG_BASE {
            e(format!(
                "trace_flag 는 보스 흔적치 대역 {TRACE_FLAG_BASE}~ 에 둔다"
            ));
        }
        if f.stages.is_empty() || f.stages.windows(2).any(|w| w[0] >= w[1]) {
            e(String::from("stages 는 비지 않고 커지는 순서"));
        }
        if let Some(look) = l.field_bosses.get(actor)
            && look.stages.len() != f.stages.len()
        {
            e(String::from("display.ron 의 stages 글 수가 단계 수와 다름"));
        }
    }
    let vars = [String::from("level")];
    for (id, tr) in t.traits {
        let mut e = |m: String| err(format!("특성 {id}: {m}"));
        if tr.tracks.is_empty() {
            e(String::from("tracks 가 비어 있음"));
        }
        if tr.max_level == 0 {
            e(String::from("max_level 은 1 이상"));
        }
        if let Err(x) = nexus_sim::Formula::parse(&tr.curve, &vars) {
            e(format!("curve — {x:?}"));
        }
        for (track, _) in &tr.tracks {
            match *track {
                TrackFile::Kill { actor: Some(a) } if !(known.actor)(a) => {
                    e(format!("없는 액터 {a}"));
                }
                TrackFile::PickUp { item: Some(i) } | TrackFile::Craft { item: Some(i) }
                    if !(known.item)(i) =>
                {
                    e(format!("없는 아이템 {i}"));
                }
                TrackFile::Break { block: Some(b) }
                | TrackFile::Place { block: Some(b) }
                | TrackFile::Gather { block: Some(b) }
                    if !t.blocks.contains_key(&b) =>
                {
                    e(format!("없는 블록 {b}"));
                }
                _ => {}
            }
        }
        if !l.traits.contains_key(id) {
            e(String::from("display.ron 에 이름이 없음"));
        }
    }
    for (id, f) in t.fusions {
        let mut e = |m: String| err(format!("스킬 조합 {id}: {m}"));
        if f.inputs.len() < 2 {
            e(String::from("재료 스킬은 둘 이상"));
        }
        for s in f.inputs.iter().chain([&f.output]) {
            if !(known.skill)(*s) {
                e(format!("없는 스킬 {s}"));
            }
        }
        if f.inputs.contains(&f.output) {
            e(String::from("결과 스킬이 재료에 있음"));
        }
        trigger_file::check_condition(&f.requires, 0, known, &mut e);
    }
    for id in l.blocks.keys().filter(|b| !t.blocks.contains_key(b)) {
        err(format!("표시 블록 {id}: rules.ron 에 없는 블록"));
    }
    for id in l.traits.keys().filter(|b| !t.traits.contains_key(b)) {
        err(format!("표시 특성 {id}: rules.ron 에 없는 특성"));
    }
    for id in l.biomes.keys().filter(|b| !t.biomes.contains_key(b)) {
        err(format!("표시 바이옴 {id}: rules.ron 에 없는 바이옴"));
    }
    errors
}

/// 검사를 마친 표를 시뮬레이션 타입으로.
#[derive(Clone, Debug, Default)]
pub(crate) struct Built {
    pub(crate) blocks: Vec<(BlockId, BlockDef)>,
    pub(crate) natural_block: Option<BlockId>,
    pub(crate) weathers: Vec<(WeatherId, WeatherDef)>,
    pub(crate) biomes: Vec<(BiomeId, BiomeDef)>,
    pub(crate) spawn_rules: Vec<(SpawnRuleId, SpawnRuleDef)>,
    pub(crate) traits: Vec<(TraitId, TraitDef)>,
    pub(crate) fusions: Vec<(FusionId, FusionDef)>,
    /// `(보스 액터, 흔적 플래그, 임계값)`.
    pub(crate) field_bosses: Vec<(ActorType, nexus_sim::FlagId, Vec<i32>)>,
}

pub(crate) fn build(t: &Tables<'_>, actors: ActorDefs<'_>) -> Built {
    let vars = [String::from("level")];
    Built {
        blocks: t
            .blocks
            .iter()
            .map(|(id, b)| {
                let has = |c| b.allowed.contains(&c);
                (
                    BlockId(*id),
                    BlockDef {
                        allowed: [
                            has(CollisionFile::Solid),
                            has(CollisionFile::Platform),
                            has(CollisionFile::Background),
                        ],
                        breakable: b.breakable,
                        hits: b.hits.max(1),
                        item: b.item.map(ItemId),
                        loot: b.loot.map(LootTableId),
                        gather: b.gather.map(|g| nexus_sim::GatherDef {
                            time_ms: g.time_ms,
                            regrow_ms: g.regrow_ms,
                            uses: g.uses.max(1),
                            tool: g.tool.map(ItemId),
                        }),
                    },
                )
            })
            .collect(),
        natural_block: (t.natural_block != 0).then_some(BlockId(t.natural_block)),
        weathers: t
            .weather
            .iter()
            .map(|(id, w)| {
                (
                    WeatherId(*id),
                    WeatherDef {
                        min_ms: w.min_ms,
                        max_ms: w.max_ms,
                        next: w.next.iter().map(|(n, k)| (WeatherId(*n), *k)).collect(),
                    },
                )
            })
            .collect(),
        biomes: t
            .biomes
            .iter()
            .map(|(id, b)| {
                (
                    BiomeId(*id),
                    BiomeDef {
                        weathers: b
                            .weathers
                            .iter()
                            .map(|(n, k)| (WeatherId(*n), *k))
                            .collect(),
                    },
                )
            })
            .collect(),
        spawn_rules: t
            .spawn_rules
            .iter()
            .filter_map(|(id, s)| {
                Some((
                    SpawnRuleId(*id),
                    SpawnRuleDef {
                        unit: actors(s.actor)?,
                        biome: s.biome.map(BiomeId),
                        when: Condition::from(&s.when),
                        max_alive: s.max_alive,
                        period_ms: s.period_ms,
                        anchor: match s.anchor {
                            AnchorFile::Area { center, radius } => Anchor::Area {
                                center: Vec2::new(center.0, center.1),
                                radius,
                            },
                            AnchorFile::AroundPlayer { min, max } => {
                                Anchor::AroundPlayer { min, max }
                            }
                        },
                        unique: s.unique,
                        cooldown_ms: s.cooldown_ms,
                        corpse_ms: s.corpse_ms,
                    },
                ))
            })
            .collect(),
        traits: t
            .traits
            .iter()
            .filter_map(|(id, tr)| {
                let p = tr.per_level;
                Some((
                    TraitId(*id),
                    TraitDef {
                        tracks: tr
                            .tracks
                            .iter()
                            .map(|(track, exp)| {
                                let track = match *track {
                                    TrackFile::Kill { actor } => Track::Kill {
                                        actor: actor.map(ActorType),
                                    },
                                    TrackFile::PickUp { item } => Track::PickUp {
                                        item: item.map(ItemId),
                                    },
                                    TrackFile::Craft { item } => Track::Craft {
                                        item: item.map(ItemId),
                                    },
                                    TrackFile::Break { block } => Track::Break {
                                        block: block.map(BlockId),
                                    },
                                    TrackFile::Place { block } => Track::Place {
                                        block: block.map(BlockId),
                                    },
                                    TrackFile::Gather { block } => Track::Gather {
                                        block: block.map(BlockId),
                                    },
                                };
                                (track, *exp)
                            })
                            .collect(),
                        curve: nexus_sim::Formula::parse(&tr.curve, &vars).ok()?,
                        max_level: tr.max_level,
                        per_level: TraitBonus {
                            max_hp: p.max_hp,
                            max_mp: p.max_mp,
                            attack: p.attack,
                            defense: p.defense,
                            move_pct: p.move_pct,
                        },
                        hidden: tr.hidden,
                    },
                ))
            })
            .collect(),
        fusions: t
            .fusions
            .iter()
            .map(|(id, f)| {
                (
                    FusionId(*id),
                    FusionDef {
                        inputs: f.inputs.iter().map(|s| SkillId(*s)).collect(),
                        output: SkillId(f.output),
                        consume: f.consume,
                        requires: Condition::from(&f.requires),
                    },
                )
            })
            .collect(),
        field_bosses: t
            .field_bosses
            .iter()
            .map(|(actor, f)| {
                (
                    ActorType(*actor),
                    nexus_sim::FlagId(f.trace_flag),
                    f.stages.clone(),
                )
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known_all() -> (impl Fn(u32) -> bool, impl Fn(u32) -> bool) {
        (|_| true, |_| true)
    }

    #[test]
    fn a_small_sandbox_reads_checks_and_builds() {
        let blocks: BTreeMap<u16, BlockFile> =
            ron::from_str("{ 1: (allowed: [Solid, Background], hits: 2, item: Some(4001)) }")
                .unwrap();
        let weather: BTreeMap<u16, WeatherFile> =
            ron::from_str("{ 1: (min_ms: 10, max_ms: 20, next: [(1, 1)]) }").unwrap();
        let biomes: BTreeMap<u16, BiomeFile> =
            ron::from_str("{ 1: (weathers: [(1, 1)]) }").unwrap();
        let spawn_rules: BTreeMap<u32, SpawnRuleFile> = ron::from_str(
            "{ 1: (actor: 104, when: Night, period_ms: 500, anchor: Area(center: (0.0, 0.0), radius: 3.0), unique: true, cooldown_ms: 1000) }",
        )
        .unwrap();
        let field_bosses: BTreeMap<u32, FieldBossFile> =
            ron::from_str("{ 104: (spawn_rule: 1, trace_flag: 30104, stages: [1, 5]) }").unwrap();
        let traits: BTreeMap<u16, TraitFile> = ron::from_str(
            r#"{ 1: (tracks: [(Kill(), 1), (Break(block: Some(1)), 2)], curve: "5 + level", max_level: 3, per_level: (attack: 1)) }"#,
        )
        .unwrap();
        let fusions: BTreeMap<u32, FusionFile> =
            ron::from_str("{ 1: (inputs: [5, 8], output: 9) }").unwrap();
        let t = Tables {
            blocks: &blocks,
            natural_block: 1,
            weather: &weather,
            biomes: &biomes,
            spawn_rules: &spawn_rules,
            field_bosses: &field_bosses,
            traits: &traits,
            fusions: &fusions,
        };
        let block_looks: BTreeMap<u16, BlockLookFile> =
            ron::from_str(r#"{ 1: (name: "흙", color: (0.5, 0.3, 0.2)) }"#).unwrap();
        let weather_looks: BTreeMap<u16, WeatherLookFile> =
            ron::from_str(r#"{ 1: (name: "맑음") }"#).unwrap();
        let trait_looks: BTreeMap<u16, TraitLookFile> =
            ron::from_str(r#"{ 1: (name: "광부") }"#).unwrap();
        let none_names = BTreeMap::new();
        let none_bosses = BTreeMap::new();
        let l = Looks {
            blocks: &block_looks,
            weather: &weather_looks,
            biomes: &none_names,
            traits: &trait_looks,
            field_bosses: &none_bosses,
        };
        let (yes, yes2) = known_all();
        let f = |_| true;
        let known = Known {
            item: &yes,
            actor: &yes2,
            skill: &f,
            quest: &f,
            loot: &f,
            buff: &f,
            script: &f,
        };
        assert_eq!(validate(&t, &l, &known, &[(4001, 1)]), Vec::<String>::new());
        let built = build(&t, &|_| Some(UnitDef::default()));
        assert_eq!(built.blocks[0].1.allowed, [true, false, true]);
        assert_eq!(built.natural_block, Some(BlockId(1)));
        assert_eq!(built.spawn_rules.len(), 1);
        assert_eq!(built.traits[0].1.tracks.len(), 2);
        assert_eq!(built.field_bosses[0].2, [1, 5]);

        // 흔적 플래그가 일반 대역이면 거부.
        let bad: BTreeMap<u32, FieldBossFile> =
            ron::from_str("{ 104: (spawn_rule: 1, trace_flag: 7, stages: [5, 1]) }").unwrap();
        let errs = validate(
            &Tables {
                field_bosses: &bad,
                ..t
            },
            &l,
            &known,
            &[(4001, 2)],
        );
        assert!(errs.iter().any(|e| e.contains("흔적치 대역")));
        assert!(errs.iter().any(|e| e.contains("커지는 순서")));
        assert!(errs.iter().any(|e| e.contains("없는 블록 2")));
    }

    #[test]
    fn game_modes_read_from_the_level_shape() {
        let m: ModeFile =
            ron::from_str("Survival(duration_ms: 60000, rewards: [GiveExp(10)])").unwrap();
        assert_eq!(m.survival().unwrap().duration_ms, 60000);
        assert_eq!(m.label(), "생존");
        assert!(ron::from_str::<ModeFile>("Free").unwrap().is_free());
    }
}
