//! `rules.ron` 의 `triggers` 블록 — 파일 형식·검증·시뮬레이션 타입으로 옮기기 (R1).
//!
//! ```ron
//! triggers: {
//!     // 슬라임 처치 수를 센다
//!     1: (
//!         on: Killed(actor: Some(100)),
//!         when: Actor(1),
//!         then: [AddFlag(scope: Character, flag: 1, delta: 1)],
//!     ),
//!     // 다섯 마리째에 한 번만 보상
//!     2: (
//!         on: Killed(actor: Some(100)),
//!         when: All([
//!             Flag(scope: Character, flag: 1, cmp: Ge, value: 5),
//!             Not(Flag(scope: Character, flag: 2, cmp: Eq, value: 1)),
//!         ]),
//!         then: [GiveItem(item: 501, count: 3), SetFlag(scope: Character, flag: 2, value: 1)],
//!     ),
//! }
//! ```
//!
//! 규칙(언제·만약·한다)은 `nexus_sim::trigger` 에 있다 — 여기는 그 **파일 모양**뿐이다.
//! 다른 표와 같이 파일 타입을 따로 두는 이유는 `zone_file` 과 같다(시뮬레이션이 직렬화를 모르게).
//!
//! 트리거 이름·설명은 아직 없다 — 번호 위의 주석이 그 역할이다. 트리거 편집기가 생기면
//! 표시 이름을 `display.ron` 으로 뺀다(규칙/표시 분리).

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use nexus_core::Vec2;
use nexus_sim::{
    ActorType, Cmp, Condition, Effect, FactionId, FlagId, FlagScope, ItemId, On, SkillId,
    TriggerDef, TriggerId,
};
use serde::Deserialize;

/// 트리거 하나. `when` 을 적지 않으면 늘 참.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TriggerFile {
    on: OnFile,
    #[serde(default = "always")]
    when: ConditionFile,
    then: Vec<EffectFile>,
}

/// 트리거 편집기의 폼 (T5) — 칸마다 파일과 같은 RON 한 줄.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TriggerForm {
    pub(crate) name: String,
    pub(crate) on: String,
    pub(crate) when: String,
    pub(crate) then: Vec<String>,
}

impl TriggerForm {
    pub(crate) fn new() -> Self {
        Self {
            name: String::new(),
            on: String::from("LevelReached(2)"),
            when: String::from("Always"),
            then: vec![String::from("GiveExp(10)")],
        }
    }

    pub(crate) fn from_file(file: &TriggerFile, name: String) -> Self {
        let text = |r: Result<String, ron::Error>| r.unwrap_or_default();
        Self {
            name,
            on: text(ron::to_string(&file.on)),
            when: text(ron::to_string(&file.when)),
            then: file.then.iter().map(|e| text(ron::to_string(e))).collect(),
        }
    }

    /// `rules.ron` 의 `triggers` 항목.
    pub(crate) fn rules_entry(&self, id: u32) -> String {
        let mut s = format!(
            "{id}: (\n    on: {},\n    when: {},\n    then: [\n",
            self.on.trim(),
            self.when.trim()
        );
        for e in &self.then {
            s.push_str(&format!("        {},\n", e.trim()));
        }
        s.push_str("    ],\n),");
        s
    }

    pub(crate) fn display_entry(&self, id: u32) -> String {
        format!(
            "{id}: (name: {}),",
            crate::ron_patch::quote(self.name.trim())
        )
    }
}

pub(crate) fn always() -> ConditionFile {
    ConditionFile::Always
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) enum OnFile {
    Killed {
        #[serde(default)]
        actor: Option<u32>,
    },
    LevelReached(u32),
    PickedUp {
        #[serde(default)]
        item: Option<u32>,
    },
    Entered {
        center: (f32, f32),
        radius: f32,
    },
    /// 해가 졌다·떴다 — 대상은 플레이어마다.
    NightBegan,
    DayBegan,
    /// 플레이어가 그 액터를 `radius` 안에서 처음 보았다.
    Sighted {
        #[serde(default)]
        actor: Option<u32>,
        radius: f32,
    },
    /// 플레이어가 그 액터와 주고받았다 (때렸거나 맞았다).
    Engaged {
        #[serde(default)]
        actor: Option<u32>,
    },
    /// 블록을 부쉈다·놓았다.
    BlockBroken {
        #[serde(default)]
        block: Option<u16>,
    },
    BlockPlaced {
        #[serde(default)]
        block: Option<u16>,
    },
}

/// 조건 — 트리거의 `when` 과 스킬의 `requires` 가 같은 형식을 쓴다 (R3).
/// 표 편집기가 다시 써내야 해서 `Serialize` 도 붙어 있다.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) enum ConditionFile {
    Always,
    Flag {
        scope: ScopeFile,
        flag: u32,
        cmp: CmpFile,
        value: i32,
    },
    Level {
        cmp: CmpFile,
        value: u32,
    },
    HasItem {
        item: u32,
        count: u32,
    },
    Actor(u32),
    Faction(u32),
    All(Vec<ConditionFile>),
    Any(Vec<ConditionFile>),
    Not(Box<ConditionFile>),
    /// 대상이 그 스킬을 가졌다 (R3·K1) — `HasSkill(9)`.
    HasSkill(u32),
    /// 대상의 퀘스트 상태 (R5) — `Quest(quest: 1, state: Completed)`.
    Quest {
        quest: u32,
        state: QuestStateFile,
    },
    /// 대상의 지갑에 그 재화가 `amount` 이상 (R4).
    HasCurrency {
        currency: u32,
        amount: u64,
    },
    /// 지금 존의 클리어 목표를 다 채웠다 (R6-2) — 던전의 나가는 문 `requires: Some(Cleared)`.
    Cleared,
    /// 대상에게 그 버프가 걸려 있다 (R2b).
    HasBuff(u32),
    /// 지금 밤이다.
    Night,
    /// 지금 날씨 · 이 존의 바이옴 (`sandbox_file`).
    Weather(u16),
    Biome(u16),
    /// 대상 둘레 `radius`(m) 안에 플레이어가 놓은 칸이 `count` 개 이상.
    BuiltNear {
        radius: f32,
        count: u32,
    },
}

/// 퀘스트 상태 (R5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) enum QuestStateFile {
    NotStarted,
    Active,
    Ready,
    Completed,
}

impl From<QuestStateFile> for nexus_sim::QuestState {
    fn from(s: QuestStateFile) -> Self {
        match s {
            QuestStateFile::NotStarted => Self::NotStarted,
            QuestStateFile::Active => Self::Active,
            QuestStateFile::Ready => Self::Ready,
            QuestStateFile::Completed => Self::Completed,
        }
    }
}

/// 효과 — 트리거의 `then` 과 퀘스트의 단계 효과·보상이 같은 형식을 쓴다 (R5).
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) enum EffectFile {
    SetFlag {
        scope: ScopeFile,
        flag: u32,
        value: i32,
    },
    AddFlag {
        scope: ScopeFile,
        flag: u32,
        delta: i32,
    },
    GiveItem {
        item: u32,
        count: u32,
    },
    TakeItem {
        item: u32,
        count: u32,
    },
    GiveExp(u32),
    /// 스킬을 배운다 (R3) — `GrantSkill(skill: 9)`. 스킬 레벨은 없다 (K1).
    GrantSkill {
        skill: u32,
    },
    RemoveSkill {
        skill: u32,
    },
    /// 퀘스트를 시작한다 (R5) — 월드 퀘스트의 입구.
    StartQuest(u32),
    /// 드롭 표를 굴려 가방에 (R5) — 보상에 드롭 표를 다시 쓴다.
    GiveLoot(u32),
    /// `script_calls` 표의 함수를 대상 유닛과 함께 부른다 (T5).
    Script(u32),
    /// 버프를 건다 / 푼다 (R2b).
    ApplyBuff(u32),
    RemoveBuff(u32),
    /// 재화 (R4).
    GiveCurrency {
        currency: u32,
        amount: u32,
    },
    TakeCurrency {
        currency: u32,
        amount: u32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub(crate) enum ScopeFile {
    Character,
    World,
    /// 지금 존(인스턴스)의 것 — 저장하지 않는다 (R6-2).
    Instance,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub(crate) enum CmpFile {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

/// 조건 중첩 상한 — 손으로 쓰는 표에서 이보다 깊으면 실수다 (그리고 판정이 재귀다).
const MAX_DEPTH: u32 = 8;

/// "이 번호가 있나" — 같은 파일의 표들. 조건·효과를 검사하는 곳(트리거·스킬·레시피·퀘스트)이 함께 쓴다 (R5).
pub(crate) struct Known<'a> {
    pub(crate) item: &'a dyn Fn(u32) -> bool,
    pub(crate) actor: &'a dyn Fn(u32) -> bool,
    pub(crate) skill: &'a dyn Fn(u32) -> bool,
    pub(crate) quest: &'a dyn Fn(u32) -> bool,
    pub(crate) loot: &'a dyn Fn(u32) -> bool,
    pub(crate) buff: &'a dyn Fn(u32) -> bool,
    pub(crate) script: &'a dyn Fn(u32) -> bool,
}

/// 효과 하나를 검사한다 — 트리거의 `then` 과 퀘스트의 단계 효과·보상이 같은 것을 쓴다 (R5). 오류는 `then: …` 꼴.
pub(crate) fn check_effect(e: &EffectFile, known: &Known<'_>, err: &mut impl FnMut(String)) {
    match *e {
        EffectFile::GiveItem { item, count } | EffectFile::TakeItem { item, count } => {
            if !(known.item)(item) {
                err(format!("then: 없는 아이템 {item}"));
            }
            if count == 0 {
                err(String::from("then: 아이템 개수가 0"));
            }
        }
        EffectFile::GiveExp(0) => err(String::from("then: GiveExp 가 0")),
        EffectFile::GrantSkill { skill, .. } | EffectFile::RemoveSkill { skill }
            if !(known.skill)(skill) =>
        {
            err(format!("then: 없는 스킬 {skill}"));
        }
        EffectFile::StartQuest(q) if !(known.quest)(q) => err(format!("then: 없는 퀘스트 {q}")),
        EffectFile::GiveLoot(t) if !(known.loot)(t) => err(format!("then: 없는 드롭 표 {t}")),
        EffectFile::Script(c) if !(known.script)(c) => {
            err(format!("then: 없는 스크립트 호출 {c}"));
        }
        EffectFile::ApplyBuff(b) | EffectFile::RemoveBuff(b) if !(known.buff)(b) => {
            err(format!("then: 없는 버프 {b}"));
        }
        _ => {}
    }
}

/// 트리거 표를 검증한다. 번호는 같은 파일의 표(`known`)를 본다.
/// 오류는 `트리거 N: …` 꼴로 모아 돌려준다 — 다른 표의 검증과 같은 방식.
pub(crate) fn validate(triggers: &BTreeMap<u32, TriggerFile>, known: &Known<'_>) -> Vec<String> {
    let item_exists = known.item;
    let actor_exists = known.actor;
    let mut errors = Vec::new();
    for (id, t) in triggers {
        let mut err = |msg: String| errors.push(format!("트리거 {id}: {msg}"));
        match t.on {
            OnFile::Killed { actor: Some(a) } if !actor_exists(a) => {
                err(format!("on: 없는 액터 {a}"));
            }
            OnFile::PickedUp { item: Some(i) } if !item_exists(i) => {
                err(format!("on: 없는 아이템 {i}"));
            }
            OnFile::LevelReached(0) => err(String::from("on: LevelReached 는 1 이상")),
            OnFile::Entered { center, radius }
                if !(center.0.is_finite()
                    && center.1.is_finite()
                    && radius.is_finite()
                    && radius > 0.0) =>
            {
                err(String::from(
                    "on: Entered 의 중심은 유한한 수, 반경은 0 보다 커야 함",
                ));
            }
            OnFile::Sighted { actor, radius } => {
                if !(radius.is_finite() && radius > 0.0) {
                    err(String::from("on: Sighted 의 반경은 0 보다 커야 함"));
                }
                if let Some(a) = actor.filter(|a| !actor_exists(*a)) {
                    err(format!("on: 없는 액터 {a}"));
                }
            }
            OnFile::Engaged { actor: Some(a) } if !actor_exists(a) => {
                err(format!("on: 없는 액터 {a}"));
            }
            _ => {}
        }
        check_condition(&t.when, 0, known, &mut err);
        if t.then.is_empty() {
            err(String::from("then 이 비어 있음 — 하는 일이 없는 트리거"));
        }
        for e in &t.then {
            check_effect(e, known, &mut err);
        }
    }
    errors
}

/// 조건 하나를 검사한다 — 스킬의 `requires` 도 이것을 쓴다 (R3). 오류는 `when: …` 꼴.
pub(crate) fn check_condition(
    c: &ConditionFile,
    depth: u32,
    known: &Known<'_>,
    err: &mut impl FnMut(String),
) {
    if depth > MAX_DEPTH {
        err(format!("when: 조건이 {MAX_DEPTH} 겹보다 깊음"));
        return;
    }
    match c {
        ConditionFile::HasItem { item, .. } if !(known.item)(*item) => {
            err(format!("when: 없는 아이템 {item}"));
        }
        ConditionFile::Actor(a) if !(known.actor)(*a) => err(format!("when: 없는 액터 {a}")),
        ConditionFile::HasSkill(skill) if !(known.skill)(*skill) => {
            err(format!("when: 없는 스킬 {skill}"));
        }
        ConditionFile::Quest { quest, .. } if !(known.quest)(*quest) => {
            err(format!("when: 없는 퀘스트 {quest}"));
        }
        ConditionFile::All(list) | ConditionFile::Any(list) => {
            for c in list {
                check_condition(c, depth + 1, known, err);
            }
        }
        ConditionFile::Not(c) => check_condition(c, depth + 1, known, err),
        ConditionFile::BuiltNear { radius, .. } if !(radius.is_finite() && *radius > 0.0) => {
            err(String::from("when: BuiltNear 의 반경은 0 보다 커야 함"));
        }
        _ => {}
    }
}

/// 트리거 하나가 가리키는 다른 표의 번호 — 콘텐츠 브라우저의 "쓰는 곳"·지우기 거부·번호 바꾸기용.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Refs {
    pub(crate) items: BTreeSet<u32>,
    pub(crate) actors: BTreeSet<u32>,
    pub(crate) skills: BTreeSet<u32>,
}

pub(crate) fn refs(t: &TriggerFile) -> Refs {
    let mut r = Refs::default();
    match t.on {
        OnFile::Killed { actor: Some(a) } => {
            r.actors.insert(a);
        }
        OnFile::PickedUp { item: Some(i) } => {
            r.items.insert(i);
        }
        OnFile::Sighted { actor: Some(a), .. } | OnFile::Engaged { actor: Some(a) } => {
            r.actors.insert(a);
        }
        _ => {}
    }
    condition_refs(&t.when, &mut r);
    for e in &t.then {
        add_effect_refs(e, &mut r);
    }
    r
}

/// 효과 하나가 가리키는 번호를 더한다 — 퀘스트의 단계 효과·보상도 쓴다 (R5).
pub(crate) fn add_effect_refs(e: &EffectFile, r: &mut Refs) {
    match *e {
        EffectFile::GiveItem { item, .. } | EffectFile::TakeItem { item, .. } => {
            r.items.insert(item);
        }
        EffectFile::GrantSkill { skill, .. } | EffectFile::RemoveSkill { skill } => {
            r.skills.insert(skill);
        }
        _ => {}
    }
}

/// 조건 하나가 가리키는 번호를 더한다 (R5).
pub(crate) fn add_condition_refs(c: &ConditionFile, r: &mut Refs) {
    condition_refs(c, r);
}

/// 조건 하나가 가리키는 번호 (스킬의 `requires` 용, R3).
pub(crate) fn condition_refs_of(c: &ConditionFile) -> Refs {
    let mut r = Refs::default();
    condition_refs(c, &mut r);
    r
}

fn condition_refs(c: &ConditionFile, r: &mut Refs) {
    match c {
        ConditionFile::HasItem { item, .. } => {
            r.items.insert(*item);
        }
        ConditionFile::Actor(a) => {
            r.actors.insert(*a);
        }
        ConditionFile::All(list) | ConditionFile::Any(list) => {
            for c in list {
                condition_refs(c, r);
            }
        }
        ConditionFile::Not(c) => condition_refs(c, r),
        ConditionFile::HasSkill(skill) => {
            r.skills.insert(*skill);
        }
        _ => {}
    }
}

// ── 업적 ─────────────────────────────────────────────────────────────────────

/// 업적 N 의 달성 표시 — 캐릭터 플래그 `20000 + N` 이 1 이면 달성 (`sandbox_file` 의 플래그 대역 표).
pub(crate) const ACHIEVEMENT_FLAG_BASE: u32 = 20_000;
/// 업적 번호 상한 — 플래그 대역(20000~29999)을 넘지 않게.
pub(crate) const MAX_ACHIEVEMENT: u32 = 9_999;
/// 업적이 들어가는 트리거 번호의 시작 — 일반 트리거가 다 끝난 뒤에 판정된다(앞 트리거가 센 플래그를 같은 tick 에 본다).
pub(crate) const ACHIEVEMENT_TRIGGER_BASE: u32 = 1_000_000;

/// 업적 하나 — 트리거와 같은 어휘(`on`·`when`)에 보상(`rewards`)만 다르게 부른다.
///
/// "한 번만" 과 달성 표시는 적지 않는다 — [`achievements_to_sim`] 이 붙인다. 대상은 **플레이어 액터만**
/// (몬스터가 플레이어를 쓰러뜨려도 업적을 얻지 않게).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AchievementFile {
    on: OnFile,
    #[serde(default = "always")]
    when: ConditionFile,
    #[serde(default)]
    rewards: Vec<EffectFile>,
}

impl AchievementFile {
    fn as_trigger(&self) -> TriggerFile {
        TriggerFile {
            on: self.on,
            when: self.when.clone(),
            then: self.rewards.clone(),
        }
    }
}

/// 업적 N 의 달성 플래그.
pub(crate) fn achievement_flag(id: u32) -> FlagId {
    FlagId(ACHIEVEMENT_FLAG_BASE + id)
}

/// 업적 표 검사 — 번호 범위 + 트리거와 같은 번호 검사(오류는 `업적 N: …` 꼴).
pub(crate) fn validate_achievements(
    achievements: &BTreeMap<u32, AchievementFile>,
    known: &Known<'_>,
) -> Vec<String> {
    let mut errors: Vec<String> = achievements
        .keys()
        .filter(|id| !(1..=MAX_ACHIEVEMENT).contains(*id))
        .map(|id| format!("업적 {id}: 번호는 1~{MAX_ACHIEVEMENT} (달성 플래그 대역 20000~)"))
        .collect();
    let as_triggers: BTreeMap<u32, TriggerFile> = achievements
        .iter()
        .map(|(id, a)| (*id, a.as_trigger()))
        .collect();
    errors.extend(
        validate(&as_triggers, known)
            .into_iter()
            .map(|e| e.replacen("트리거 ", "업적 ", 1)),
    );
    errors
}

/// 업적을 트리거로 — 대상이 `player` 이고 아직 못 얻었을 때만, 달성 플래그를 켜고 보상을 준다.
pub(crate) fn achievements_to_sim(
    achievements: &BTreeMap<u32, AchievementFile>,
    player: ActorType,
) -> Vec<(TriggerId, TriggerDef)> {
    achievements
        .iter()
        .map(|(id, a)| {
            let flag = achievement_flag(*id);
            let done = Condition::Flag {
                scope: FlagScope::Character,
                flag,
                cmp: Cmp::Ge,
                value: 1,
            };
            let t = a.as_trigger();
            let mut then = vec![Effect::SetFlag {
                scope: FlagScope::Character,
                flag,
                value: 1,
            }];
            then.extend(t.then.iter().map(|e| Effect::from(*e)));
            (
                TriggerId(ACHIEVEMENT_TRIGGER_BASE + id),
                TriggerDef {
                    on: t.on.into(),
                    when: Condition::All(vec![
                        Condition::Actor(player),
                        Condition::Not(Box::new(done)),
                        (&t.when).into(),
                    ]),
                    then,
                },
            )
        })
        .collect()
}

/// 검증을 마친 표를 시뮬레이션 타입으로.
pub(crate) fn to_sim(triggers: &BTreeMap<u32, TriggerFile>) -> Vec<(TriggerId, TriggerDef)> {
    triggers
        .iter()
        .map(|(id, t)| {
            (
                TriggerId(*id),
                TriggerDef {
                    on: t.on.into(),
                    when: (&t.when).into(),
                    then: t.then.iter().map(|e| (*e).into()).collect(),
                },
            )
        })
        .collect()
}

impl From<OnFile> for On {
    fn from(o: OnFile) -> Self {
        match o {
            OnFile::Killed { actor } => On::Killed {
                actor: actor.map(ActorType),
            },
            OnFile::LevelReached(n) => On::LevelReached(n),
            OnFile::PickedUp { item } => On::PickedUp {
                item: item.map(ItemId),
            },
            OnFile::Entered { center, radius } => On::Entered {
                center: Vec2::new(center.0, center.1),
                radius,
            },
            OnFile::NightBegan => On::NightBegan,
            OnFile::DayBegan => On::DayBegan,
            OnFile::Sighted { actor, radius } => On::Sighted {
                actor: actor.map(ActorType),
                radius,
            },
            OnFile::Engaged { actor } => On::Engaged {
                actor: actor.map(ActorType),
            },
            OnFile::BlockBroken { block } => On::BlockBroken {
                block: block.map(nexus_sim::BlockId),
            },
            OnFile::BlockPlaced { block } => On::BlockPlaced {
                block: block.map(nexus_sim::BlockId),
            },
        }
    }
}

impl From<&ConditionFile> for Condition {
    fn from(c: &ConditionFile) -> Self {
        match c {
            ConditionFile::Always => Condition::Always,
            ConditionFile::Flag {
                scope,
                flag,
                cmp,
                value,
            } => Condition::Flag {
                scope: (*scope).into(),
                flag: FlagId(*flag),
                cmp: (*cmp).into(),
                value: *value,
            },
            ConditionFile::Level { cmp, value } => Condition::Level {
                cmp: (*cmp).into(),
                value: *value,
            },
            ConditionFile::HasItem { item, count } => Condition::HasItem {
                item: ItemId(*item),
                count: *count,
            },
            ConditionFile::Actor(a) => Condition::Actor(ActorType(*a)),
            ConditionFile::Faction(f) => Condition::Faction(FactionId(*f)),
            ConditionFile::All(list) => Condition::All(list.iter().map(Into::into).collect()),
            ConditionFile::Any(list) => Condition::Any(list.iter().map(Into::into).collect()),
            ConditionFile::Not(c) => Condition::Not(Box::new(c.as_ref().into())),
            ConditionFile::HasSkill(skill) => Condition::HasSkill(SkillId(*skill)),
            ConditionFile::Quest { quest, state } => Condition::Quest {
                quest: nexus_sim::QuestId(*quest),
                state: (*state).into(),
            },
            ConditionFile::HasCurrency { currency, amount } => Condition::HasCurrency {
                currency: nexus_sim::CurrencyId(*currency),
                amount: *amount,
            },
            ConditionFile::Cleared => Condition::Cleared,
            ConditionFile::HasBuff(b) => Condition::HasBuff(nexus_sim::BuffId(*b)),
            ConditionFile::Night => Condition::Night,
            ConditionFile::Weather(w) => Condition::Weather(nexus_sim::WeatherId(*w)),
            ConditionFile::Biome(b) => Condition::Biome(nexus_sim::BiomeId(*b)),
            ConditionFile::BuiltNear { radius, count } => Condition::BuiltNear {
                radius: *radius,
                count: *count,
            },
        }
    }
}

impl From<EffectFile> for Effect {
    fn from(e: EffectFile) -> Self {
        match e {
            EffectFile::SetFlag { scope, flag, value } => Effect::SetFlag {
                scope: scope.into(),
                flag: FlagId(flag),
                value,
            },
            EffectFile::AddFlag { scope, flag, delta } => Effect::AddFlag {
                scope: scope.into(),
                flag: FlagId(flag),
                delta,
            },
            EffectFile::GiveItem { item, count } => Effect::GiveItem {
                item: ItemId(item),
                count,
            },
            EffectFile::TakeItem { item, count } => Effect::TakeItem {
                item: ItemId(item),
                count,
            },
            EffectFile::GiveExp(n) => Effect::GiveExp(n),
            EffectFile::GrantSkill { skill } => Effect::GrantSkill {
                skill: SkillId(skill),
            },
            EffectFile::RemoveSkill { skill } => Effect::RemoveSkill {
                skill: SkillId(skill),
            },
            EffectFile::StartQuest(q) => Effect::StartQuest(nexus_sim::QuestId(q)),
            EffectFile::GiveLoot(t) => Effect::GiveLoot(nexus_sim::LootTableId(t)),
            EffectFile::Script(c) => Effect::Script(nexus_sim::ScriptCallId(c)),
            EffectFile::ApplyBuff(b) => Effect::ApplyBuff(nexus_sim::BuffId(b)),
            EffectFile::RemoveBuff(b) => Effect::RemoveBuff(nexus_sim::BuffId(b)),
            EffectFile::GiveCurrency { currency, amount } => Effect::GiveCurrency {
                currency: nexus_sim::CurrencyId(currency),
                amount,
            },
            EffectFile::TakeCurrency { currency, amount } => Effect::TakeCurrency {
                currency: nexus_sim::CurrencyId(currency),
                amount,
            },
        }
    }
}

impl From<ScopeFile> for FlagScope {
    fn from(s: ScopeFile) -> Self {
        match s {
            ScopeFile::Character => FlagScope::Character,
            ScopeFile::World => FlagScope::World,
            ScopeFile::Instance => FlagScope::Instance,
        }
    }
}

impl From<CmpFile> for Cmp {
    fn from(c: CmpFile) -> Self {
        match c {
            CmpFile::Eq => Cmp::Eq,
            CmpFile::Ne => Cmp::Ne,
            CmpFile::Lt => Cmp::Lt,
            CmpFile::Le => Cmp::Le,
            CmpFile::Gt => Cmp::Gt,
            CmpFile::Ge => Cmp::Ge,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> BTreeMap<u32, TriggerFile> {
        ron::from_str(text).unwrap()
    }

    fn errors(text: &str) -> Vec<String> {
        validate(
            &parse(text),
            &Known {
                item: &|i| i == 501,
                actor: &|a| a == 1 || a == 100,
                skill: &|s| s == 5,
                quest: &|q| q == 1,
                loot: &|t| t == 1,
                buff: &|b| b == 1,
                script: &|_| true,
            },
        )
    }

    #[test]
    fn the_module_example_reads_and_converts() {
        let text = "{
            1: (on: Killed(actor: Some(100)), when: Actor(1),
                then: [AddFlag(scope: Character, flag: 1, delta: 1)]),
            2: (on: Killed(actor: Some(100)),
                when: All([
                    Flag(scope: Character, flag: 1, cmp: Ge, value: 5),
                    Not(Flag(scope: Character, flag: 2, cmp: Eq, value: 1)),
                ]),
                then: [GiveItem(item: 501, count: 3), SetFlag(scope: Character, flag: 2, value: 1)]),
            3: (on: LevelReached(5), then: [GiveExp(10)]),
        }";
        assert!(errors(text).is_empty(), "{:?}", errors(text));
        let sim = to_sim(&parse(text));
        assert_eq!(sim.len(), 3);
        assert_eq!(
            sim[0].1.on,
            On::Killed {
                actor: Some(ActorType(100))
            }
        );
        assert_eq!(
            sim[2].1.when,
            Condition::Always,
            "when 을 적지 않으면 늘 참"
        );
        assert_eq!(
            sim[1].1.then[0],
            Effect::GiveItem {
                item: ItemId(501),
                count: 3
            }
        );
    }

    #[test]
    fn dangling_numbers_and_empty_triggers_are_errors() {
        let e = errors(
            "{
            1: (on: Killed(actor: Some(7)), then: [GiveExp(1)]),
            2: (on: PickedUp(item: Some(9)), when: Any([HasItem(item: 8, count: 1)]), then: []),
            3: (on: LevelReached(0), then: [TakeItem(item: 501, count: 0)]),
            4: (on: Entered(center: (0.0, 0.0), radius: 0.0), then: [GiveExp(0)]),
        }",
        );
        for want in [
            "트리거 1: on: 없는 액터 7",
            "트리거 2: on: 없는 아이템 9",
            "트리거 2: when: 없는 아이템 8",
            "트리거 2: then 이 비어 있음",
            "트리거 3: on: LevelReached 는 1 이상",
            "트리거 3: then: 아이템 개수가 0",
            "트리거 4: on: Entered",
            "트리거 4: then: GiveExp 가 0",
        ] {
            assert!(e.iter().any(|m| m.starts_with(want)), "{want} 없음 — {e:?}");
        }
    }

    #[test]
    fn refs_walk_every_part_of_a_trigger() {
        let t = parse(
            "{ 1: (on: Killed(actor: Some(100)),
                   when: Not(Any([Actor(1), HasItem(item: 7, count: 1)])),
                   then: [GiveItem(item: 501, count: 1), GiveExp(5)]) }",
        );
        let r = refs(&t[&1]);
        assert_eq!(r.actors, BTreeSet::from([1, 100]));
        assert_eq!(r.items, BTreeSet::from([7, 501]));
    }

    #[test]
    fn typos_are_errors() {
        let bad = "{ 1: (on: Killed(actor: Some(100)), then: [GiveExp(1)], whne: Always) }";
        assert!(ron::from_str::<BTreeMap<u32, TriggerFile>>(bad).is_err());
    }
}
