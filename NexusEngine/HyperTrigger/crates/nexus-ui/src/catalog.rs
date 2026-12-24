//! 바인딩 카탈로그 — 게임이 보여 줄 수 있는 값·목록과 받을 수 있는 이벤트 계약.
//!
//! 엔진이 JSON 으로 내보내고, UI 디자이너와 런타임 검사기가 읽는다.
//! UI 파일에는 바인딩 이름(`{health}`, `reloading`, `restart`)만 적고,
//! 이 카탈로그가 이름·타입·설명·미리보기 견본·상태 묶음을 정의한다.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::error::UiError;

/// 카탈로그 파일 버전.
pub const CATALOG_VERSION: u32 = 1;

/// 바인딩 값의 의미 타입.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum ValueType {
    /// 정수 (`health`, `ammo`, `slot`).
    Int,
    /// 실수 (`time_left`, `frame_ms`).
    Float,
    /// 0..1 비율 (`health_ratio`, `reload_ratio`, `aim_ratio`).
    Ratio,
    /// 참/거짓 (`reloading`, `scoped`, `hit_marker`).
    Bool,
    /// 문자열 (`weapon_name`, `objective_text`).
    #[default]
    Text,
    /// 그림 경로 (`ui/images/...`).
    Image,
}

impl ValueType {
    /// 모든 값 타입.
    pub const ALL: [Self; 6] = [
        Self::Int,
        Self::Float,
        Self::Ratio,
        Self::Bool,
        Self::Text,
        Self::Image,
    ];

    /// 화면 표시용 한국어 이름.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Int => "정수",
            Self::Float => "실수",
            Self::Ratio => "비율 (0..1)",
            Self::Bool => "참/거짓",
            Self::Text => "글자",
            Self::Image => "그림 경로",
        }
    }

    /// 이 타입의 기본값.
    #[must_use]
    pub fn default_value(self) -> Value {
        match self {
            Self::Int => Value::Int(0),
            Self::Float | Self::Ratio => Value::Float(0.0),
            Self::Bool => Value::Bool(false),
            Self::Text | Self::Image => Value::Text(String::new()),
        }
    }
}

/// 런타임·카탈로그·이벤트 인자에서 주고받는 동적 값.
///
/// JSON 과 RON 모두 자연스러운 리터럴(`72`, `0.72`, `false`, `"소총"`)로 직렬화된다.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
}

impl Value {
    /// 0..1 비율 값 생성 편의 함수.
    #[must_use]
    pub fn ratio(v: f32) -> Self {
        Self::Float(f64::from(v.clamp(0.0, 1.0)))
    }

    /// 그림 경로 값 생성 편의 함수.
    #[must_use]
    pub fn image(path: impl Into<String>) -> Self {
        Self::Text(path.into())
    }

    /// 주어진 카탈로그 타입과 호환되는지 확인한다.
    #[must_use]
    pub fn matches_type(&self, ty: ValueType) -> bool {
        match ty {
            ValueType::Bool => matches!(self, Self::Bool(_)),
            ValueType::Int => matches!(self, Self::Int(_)),
            ValueType::Float | ValueType::Ratio => matches!(self, Self::Float(_) | Self::Int(_)),
            ValueType::Text | ValueType::Image => matches!(self, Self::Text(_)),
        }
    }

    /// 불리언 값으로 읽는다 (보이기 조건 평가용).
    #[must_use]
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// 실수 값으로 읽는다 (정수도 실수로 승격).
    #[must_use]
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Float(v) => Some(*v),
            Self::Int(v) => Some(*v as f64),
            _ => None,
        }
    }

    /// 0..1 비율로 읽는다.
    #[must_use]
    pub fn as_ratio(&self) -> Option<f32> {
        self.as_f64().map(|v| (v as f32).clamp(0.0, 1.0))
    }

    /// 문자열로 읽는다.
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Text(s) => Some(s.as_str()),
            _ => None,
        }
    }

    /// 글자 형식(`{name}` 또는 `{name:.0}`)에 맞춰 문자열로 바꾼다.
    #[must_use]
    pub fn format_with(&self, precision: Option<usize>) -> String {
        match (self, precision) {
            (Self::Float(v), Some(p)) => format!("{v:.p$}"),
            (Self::Int(v), Some(p)) => {
                let f = *v as f64;
                format!("{f:.p$}")
            }
            (Self::Float(v), None) => {
                // 소수점 뒤 불필요한 0 은 줄여서 깔끔하게 보인다.
                if (v.fract()).abs() < 1e-6 {
                    format!("{v:.0}")
                } else {
                    format!("{v:.2}")
                        .trim_end_matches('0')
                        .trim_end_matches('.')
                        .to_owned()
                }
            }
            (Self::Int(v), None) => v.to_string(),
            (Self::Bool(b), _) => if *b { "예" } else { "아니오" }.to_owned(),
            (Self::Text(s), _) => s.clone(),
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bool(b) => write!(f, "{b}"),
            Self::Int(v) => write!(f, "{v}"),
            Self::Float(v) => write!(f, "{v}"),
            Self::Text(s) => write!(f, "{s:?}"),
        }
    }
}

/// 목록 한 줄(항목)의 필드 맵.
pub type Row = BTreeMap<String, Value>;

/// 카탈로그의 단일 값 정의.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ValueDef {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: ValueType,
    #[serde(default)]
    pub label: String,
    /// 디자이너 드롭다운 묶음 이름 (예: "체력", "무기", "목표"). 비면 "기본".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub group: String,
    pub sample: Value,
}

/// 목록 항목의 필드 정의.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldDef {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: ValueType,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
}

/// 카탈로그의 목록 정의.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ListDef {
    pub name: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub fields: Vec<FieldDef>,
    #[serde(default)]
    pub sample: Vec<Row>,
}

/// 이벤트 인자 정의.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArgDef {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: ValueType,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
}

/// 카탈로그의 이벤트 정의.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventDef {
    pub name: String,
    #[serde(default)]
    pub label: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<ArgDef>,
}

/// 디자이너 미리보기 상태 묶음 (예: "재장전 중 · 체력 낮음", "승리").
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StatePreset {
    pub name: String,
    #[serde(default)]
    pub values: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub lists: BTreeMap<String, Vec<Row>>,
}

/// 게임 바인딩 카탈로그.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Catalog {
    pub version: u32,
    pub game: String,
    #[serde(default)]
    pub values: Vec<ValueDef>,
    #[serde(default)]
    pub lists: Vec<ListDef>,
    #[serde(default)]
    pub events: Vec<EventDef>,
    #[serde(default)]
    pub states: Vec<StatePreset>,
}

impl Catalog {
    /// JSON 문자열에서 카탈로그를 읽고 검사한다.
    pub fn from_json(text: &str) -> Result<Self, UiError> {
        let catalog: Self = serde_json::from_str(text)
            .map_err(|e| UiError::Format(format!("카탈로그 JSON: {e}")))?;
        if catalog.version != CATALOG_VERSION {
            return Err(UiError::UnsupportedVersion {
                found: catalog.version,
                expected: CATALOG_VERSION,
            });
        }
        Ok(catalog)
    }

    /// 결정적 JSON 문자열(LF)로 내보낸다.
    #[must_use]
    pub fn to_json(&self) -> String {
        let mut out = serde_json::to_string_pretty(self).expect("카탈로그 직렬화 실패");
        out.push('\n');
        out
    }

    /// 이름으로 값 정의를 찾는다.
    #[must_use]
    pub fn value_def(&self, name: &str) -> Option<&ValueDef> {
        self.values.iter().find(|v| v.name == name)
    }

    /// 이름으로 목록 정의를 찾는다.
    #[must_use]
    pub fn list_def(&self, name: &str) -> Option<&ListDef> {
        self.lists.iter().find(|l| l.name == name)
    }

    /// 이름으로 이벤트 정의를 찾는다.
    #[must_use]
    pub fn event_def(&self, name: &str) -> Option<&EventDef> {
        self.events.iter().find(|e| e.name == name)
    }

    /// 카탈로그의 기본 `sample` 값으로 [`ValueMap`] 을 채운다.
    #[must_use]
    pub fn sample_values(&self) -> ValueMap {
        let mut map = ValueMap::default();
        for v in &self.values {
            map.values.insert(v.name.clone(), v.sample.clone());
        }
        for l in &self.lists {
            map.lists.insert(l.name.clone(), l.sample.clone());
        }
        map
    }

    /// 기본 `sample` 위에 지정한 상태 묶음(`states[index]`)을 덮어씌운 [`ValueMap`] 을 만든다.
    #[must_use]
    pub fn state_values(&self, index: usize) -> ValueMap {
        let mut map = self.sample_values();
        if let Some(state) = self.states.get(index) {
            for (k, v) in &state.values {
                map.values.insert(k.clone(), v.clone());
            }
            for (k, rows) in &state.lists {
                map.lists.insert(k.clone(), rows.clone());
            }
        }
        map
    }

    /// HyperTrigger 첫 바인딩 카탈로그 초안 (요구사항 5.1).
    #[must_use]
    pub fn hypertrigger_default() -> Self {
        let val = |name: &str, ty: ValueType, group: &str, label: &str, sample: Value| ValueDef {
            name: name.to_owned(),
            ty,
            label: label.to_owned(),
            group: group.to_owned(),
            sample,
        };
        let field = |name: &str, ty: ValueType, label: &str| FieldDef {
            name: name.to_owned(),
            ty,
            label: label.to_owned(),
        };
        let row = |pairs: &[(&str, Value)]| -> Row {
            pairs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), v.clone()))
                .collect()
        };

        let weapons_sample = vec![
            row(&[
                ("name", Value::Text(String::from("볼트 소총"))),
                ("slot", Value::Int(1)),
                ("selected", Value::Bool(true)),
                ("ammo", Value::Int(24)),
                ("magazine", Value::Int(30)),
            ]),
            row(&[
                ("name", Value::Text(String::from("브레이커 산탄총"))),
                ("slot", Value::Int(2)),
                ("selected", Value::Bool(false)),
                ("ammo", Value::Int(6)),
                ("magazine", Value::Int(8)),
            ]),
            row(&[
                ("name", Value::Text(String::from("이클립스 저격총"))),
                ("slot", Value::Int(3)),
                ("selected", Value::Bool(false)),
                ("ammo", Value::Int(5)),
                ("magazine", Value::Int(5)),
            ]),
        ];

        let log_sample = vec![
            row(&[
                ("text", Value::Text(String::from("[전설] 볼트 소총 획득"))),
                ("age", Value::Float(1.0)),
            ]),
            row(&[
                ("text", Value::Text(String::from("경비 봇 처치 · +120 XP"))),
                ("age", Value::Float(2.6)),
            ]),
            row(&[
                ("text", Value::Text(String::from("크레딧 +250 CR"))),
                ("age", Value::Float(4.5)),
            ]),
        ];

        let state = |name: &str, pairs: &[(&str, Value)]| StatePreset {
            name: name.to_owned(),
            values: pairs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), v.clone()))
                .collect(),
            lists: BTreeMap::new(),
        };

        Self {
            version: CATALOG_VERSION,
            game: String::from("HyperTrigger"),
            values: vec![
                // 체력 · 실드 (루트슈터)
                val(
                    "health",
                    ValueType::Int,
                    "체력",
                    "현재 체력",
                    Value::Int(84),
                ),
                val(
                    "max_health",
                    ValueType::Int,
                    "체력",
                    "최대 체력",
                    Value::Int(100),
                ),
                val(
                    "health_ratio",
                    ValueType::Ratio,
                    "체력",
                    "체력 비율 (0..1)",
                    Value::Float(0.84),
                ),
                val(
                    "shield",
                    ValueType::Int,
                    "체력",
                    "현재 실드",
                    Value::Int(110),
                ),
                val(
                    "max_shield",
                    ValueType::Int,
                    "체력",
                    "최대 실드",
                    Value::Int(150),
                ),
                val(
                    "shield_ratio",
                    ValueType::Ratio,
                    "체력",
                    "실드 비율 (0..1)",
                    Value::Float(0.73),
                ),
                // 성장 · 전리품
                val(
                    "level",
                    ValueType::Int,
                    "전리품",
                    "요원 레벨",
                    Value::Int(12),
                ),
                val(
                    "xp_ratio",
                    ValueType::Ratio,
                    "전리품",
                    "경험치 비율 (0..1)",
                    Value::Float(0.64),
                ),
                val(
                    "credits",
                    ValueType::Int,
                    "전리품",
                    "보유 크레딧",
                    Value::Int(4850),
                ),
                // 탄약·무기
                val("ammo", ValueType::Int, "무기", "남은 탄약", Value::Int(24)),
                val(
                    "magazine",
                    ValueType::Int,
                    "무기",
                    "탄창 크기",
                    Value::Int(30),
                ),
                val(
                    "has_magazine",
                    ValueType::Bool,
                    "무기",
                    "탄창 있는 무기",
                    Value::Bool(true),
                ),
                val(
                    "reloading",
                    ValueType::Bool,
                    "무기",
                    "재장전 중",
                    Value::Bool(false),
                ),
                val(
                    "reload_ratio",
                    ValueType::Ratio,
                    "무기",
                    "재장전 진행 (0..1)",
                    Value::Float(0.0),
                ),
                val(
                    "weapon_name",
                    ValueType::Text,
                    "무기",
                    "든 무기 이름",
                    Value::Text(String::from("볼트 소총")),
                ),
                val(
                    "weapon_rarity",
                    ValueType::Text,
                    "무기",
                    "무기 등급 (일반·희귀·영웅·전설)",
                    Value::Text(String::from("전설")),
                ),
                val(
                    "weapon_slot",
                    ValueType::Int,
                    "무기",
                    "무기 슬롯 번호",
                    Value::Int(1),
                ),
                // 목표
                val(
                    "objective_text",
                    ValueType::Text,
                    "목표",
                    "현재 목표 문구",
                    Value::Text(String::from("연습장 적 모두 처치")),
                ),
                val(
                    "enemies_left",
                    ValueType::Int,
                    "목표",
                    "남은 적 수",
                    Value::Int(3),
                ),
                val(
                    "time_left",
                    ValueType::Float,
                    "목표",
                    "남은 시간 (초)",
                    Value::Float(42.5),
                ),
                val(
                    "distance_left",
                    ValueType::Float,
                    "목표",
                    "목표까지 거리 (m)",
                    Value::Float(18.0),
                ),
                // 전투 피드백·조준
                val(
                    "hit_marker",
                    ValueType::Bool,
                    "전투",
                    "명중 표시",
                    Value::Bool(false),
                ),
                val(
                    "hurt_ratio",
                    ValueType::Ratio,
                    "전투",
                    "피격 붉은 화면 세기 (0..1)",
                    Value::Float(0.0),
                ),
                val(
                    "aim_ratio",
                    ValueType::Ratio,
                    "전투",
                    "정조준 비율 (0..1)",
                    Value::Float(0.0),
                ),
                val(
                    "scoped",
                    ValueType::Bool,
                    "전투",
                    "저격 조준경 켬",
                    Value::Bool(false),
                ),
                // 게임 상태·모드
                val(
                    "game_state",
                    ValueType::Text,
                    "상태",
                    "진행 상태 (playing·won·lost)",
                    Value::Text(String::from("playing")),
                ),
                val(
                    "won",
                    ValueType::Bool,
                    "상태",
                    "승리 여부",
                    Value::Bool(false),
                ),
                val(
                    "lost",
                    ValueType::Bool,
                    "상태",
                    "패배 여부",
                    Value::Bool(false),
                ),
                val(
                    "mode",
                    ValueType::Text,
                    "상태",
                    "모드 (observe·play)",
                    Value::Text(String::from("play")),
                ),
                // 성능
                val(
                    "fps",
                    ValueType::Float,
                    "성능",
                    "초당 프레임",
                    Value::Float(60.0),
                ),
                val(
                    "frame_ms",
                    ValueType::Float,
                    "성능",
                    "프레임 시간 (ms)",
                    Value::Float(16.6),
                ),
                // 환경 설정 (화면 크기 · 마우스 감도 · 크로스헤어)
                val(
                    "display_mode",
                    ValueType::Text,
                    "설정",
                    "화면 모드 (창·전체 창·전체 화면)",
                    Value::Text(String::from("전체 창 모드")),
                ),
                val(
                    "resolution_label",
                    ValueType::Text,
                    "설정",
                    "화면 해상도 표기",
                    Value::Text(String::from("1920 × 1080")),
                ),
                val(
                    "mouse_sens",
                    ValueType::Float,
                    "설정",
                    "일반 마우스 감도",
                    Value::Float(1.2),
                ),
                val(
                    "mouse_sens_ratio",
                    ValueType::Ratio,
                    "설정",
                    "일반 마우스 감도 비율 (0..1)",
                    Value::Float(0.40),
                ),
                val(
                    "ads_sens",
                    ValueType::Float,
                    "설정",
                    "정조준(ADS) 감도 배율",
                    Value::Float(0.75),
                ),
                val(
                    "ads_sens_ratio",
                    ValueType::Ratio,
                    "설정",
                    "정조준(ADS) 감도 비율 (0..1)",
                    Value::Float(0.50),
                ),
                val(
                    "crosshair_color_name",
                    ValueType::Text,
                    "설정",
                    "크로스헤어 색상 이름",
                    Value::Text(String::from("네온 시안")),
                ),
                val(
                    "crosshair_gap_px",
                    ValueType::Int,
                    "설정",
                    "크로스헤어 간격 (px)",
                    Value::Int(6),
                ),
                val(
                    "crosshair_gap_ratio",
                    ValueType::Ratio,
                    "설정",
                    "크로스헤어 간격 비율 (0..1)",
                    Value::Float(0.40),
                ),
                val(
                    "crosshair_dot",
                    ValueType::Bool,
                    "설정",
                    "크로스헤어 중앙 점 표시",
                    Value::Bool(true),
                ),
                val(
                    "crosshair_dot_label",
                    ValueType::Text,
                    "설정",
                    "크로스헤어 중앙 점 상태 문구",
                    Value::Text(String::from("켜짐")),
                ),
            ],
            lists: vec![
                ListDef {
                    name: String::from("weapons"),
                    label: String::from("무기 목록"),
                    fields: vec![
                        field("name", ValueType::Text, "무기 이름"),
                        field("slot", ValueType::Int, "슬롯 번호"),
                        field("selected", ValueType::Bool, "선택 여부"),
                        field("ammo", ValueType::Int, "남은 탄"),
                        field("magazine", ValueType::Int, "탄창 크기"),
                    ],
                    sample: weapons_sample,
                },
                ListDef {
                    name: String::from("log"),
                    label: String::from("전투 기록"),
                    fields: vec![
                        field("text", ValueType::Text, "기록 문구"),
                        field("age", ValueType::Float, "경과 초"),
                    ],
                    sample: log_sample,
                },
            ],
            events: vec![
                EventDef {
                    name: String::from("start_game"),
                    label: String::from("게임 시작"),
                    args: Vec::new(),
                },
                EventDef {
                    name: String::from("load_game"),
                    label: String::from("불러오기"),
                    args: Vec::new(),
                },
                EventDef {
                    name: String::from("quit_game"),
                    label: String::from("게임 종료"),
                    args: Vec::new(),
                },
                EventDef {
                    name: String::from("resume"),
                    label: String::from("계속하기"),
                    args: Vec::new(),
                },
                EventDef {
                    name: String::from("restart"),
                    label: String::from("처음부터 다시"),
                    args: Vec::new(),
                },
                EventDef {
                    name: String::from("pause"),
                    label: String::from("일시정지"),
                    args: Vec::new(),
                },
                EventDef {
                    name: String::from("quit_to_observe"),
                    label: String::from("관찰 모드로"),
                    args: Vec::new(),
                },
                EventDef {
                    name: String::from("select_weapon"),
                    label: String::from("무기 고르기"),
                    args: vec![ArgDef {
                        name: String::from("slot"),
                        ty: ValueType::Int,
                        label: String::from("슬롯 번호"),
                    }],
                },
                EventDef {
                    name: String::from("next_weapon"),
                    label: String::from("다음 무기"),
                    args: Vec::new(),
                },
                EventDef {
                    name: String::from("prev_weapon"),
                    label: String::from("이전 무기"),
                    args: Vec::new(),
                },
                EventDef {
                    name: String::from("close_screen"),
                    label: String::from("현재 화면 닫기"),
                    args: Vec::new(),
                },
                EventDef {
                    name: String::from("open_screen"),
                    label: String::from("화면 열기"),
                    args: vec![ArgDef {
                        name: String::from("name"),
                        ty: ValueType::Text,
                        label: String::from("화면 이름"),
                    }],
                },
                EventDef {
                    name: String::from("cycle_display_mode"),
                    label: String::from("화면 모드 전환"),
                    args: vec![ArgDef {
                        name: String::from("step"),
                        ty: ValueType::Int,
                        label: String::from("방향 (-1 / 1)"),
                    }],
                },
                EventDef {
                    name: String::from("cycle_resolution"),
                    label: String::from("해상도 전환"),
                    args: vec![ArgDef {
                        name: String::from("step"),
                        ty: ValueType::Int,
                        label: String::from("방향 (-1 / 1)"),
                    }],
                },
                EventDef {
                    name: String::from("step_mouse_sens"),
                    label: String::from("일반 감도 조절"),
                    args: vec![ArgDef {
                        name: String::from("delta"),
                        ty: ValueType::Float,
                        label: String::from("증감량"),
                    }],
                },
                EventDef {
                    name: String::from("step_ads_sens"),
                    label: String::from("정조준 감도 조절"),
                    args: vec![ArgDef {
                        name: String::from("delta"),
                        ty: ValueType::Float,
                        label: String::from("증감량"),
                    }],
                },
                EventDef {
                    name: String::from("cycle_crosshair_color"),
                    label: String::from("크로스헤어 색상 전환"),
                    args: vec![ArgDef {
                        name: String::from("step"),
                        ty: ValueType::Int,
                        label: String::from("방향 (-1 / 1)"),
                    }],
                },
                EventDef {
                    name: String::from("step_crosshair_gap"),
                    label: String::from("크로스헤어 간격 조절"),
                    args: vec![ArgDef {
                        name: String::from("delta"),
                        ty: ValueType::Float,
                        label: String::from("증감량"),
                    }],
                },
                EventDef {
                    name: String::from("toggle_crosshair_dot"),
                    label: String::from("크로스헤어 중앙 점 토글"),
                    args: Vec::new(),
                },
                EventDef {
                    name: String::from("reset_settings"),
                    label: String::from("설정 기본값 복원"),
                    args: Vec::new(),
                },
                EventDef {
                    name: String::from("apply_settings"),
                    label: String::from("설정 적용 및 저장"),
                    args: Vec::new(),
                },
            ],
            states: vec![
                state("기본 전투", &[]),
                state(
                    "재장전 중 · 체력 낮음",
                    &[
                        ("health", Value::Int(14)),
                        ("health_ratio", Value::Float(0.14)),
                        ("shield", Value::Int(0)),
                        ("shield_ratio", Value::Float(0.0)),
                        ("ammo", Value::Int(0)),
                        ("reloading", Value::Bool(true)),
                        ("reload_ratio", Value::Float(0.62)),
                        ("hurt_ratio", Value::Float(0.55)),
                        ("hit_marker", Value::Bool(true)),
                        ("enemies_left", Value::Int(2)),
                    ],
                ),
                state(
                    "정조준 · 명중",
                    &[
                        ("aim_ratio", Value::Float(0.9)),
                        ("hit_marker", Value::Bool(true)),
                        ("ammo", Value::Int(11)),
                    ],
                ),
                state(
                    "저격 조준경",
                    &[
                        ("weapon_name", Value::Text(String::from("저격총"))),
                        ("weapon_slot", Value::Int(3)),
                        ("ammo", Value::Int(4)),
                        ("magazine", Value::Int(5)),
                        ("aim_ratio", Value::Float(1.0)),
                        ("scoped", Value::Bool(true)),
                    ],
                ),
                state(
                    "승리",
                    &[
                        ("game_state", Value::Text(String::from("won"))),
                        ("won", Value::Bool(true)),
                        ("lost", Value::Bool(false)),
                        ("enemies_left", Value::Int(0)),
                    ],
                ),
                state(
                    "패배",
                    &[
                        ("health", Value::Int(0)),
                        ("health_ratio", Value::Float(0.0)),
                        ("hurt_ratio", Value::Float(0.75)),
                        ("game_state", Value::Text(String::from("lost"))),
                        ("won", Value::Bool(false)),
                        ("lost", Value::Bool(true)),
                    ],
                ),
            ],
        }
    }
}

/// 런타임에 게임이 UI 에 값을 공급하는 트레이트 (요구사항 6).
///
/// UI 는 이 트레이트를 읽기만 하며, 게임 상태를 직접 바꾸지 않는다.
pub trait ValueSource {
    /// 이름으로 단일 값을 읽는다.
    fn value(&self, name: &str) -> Option<Value>;

    /// 이름으로 목록의 줄들을 읽는다.
    fn list(&self, name: &str) -> Option<&[Row]>;
}

/// 메모리 기반 [`ValueSource`] 구현 — 디자이너 미리보기와 단위 테스트용.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ValueMap {
    pub values: BTreeMap<String, Value>,
    pub lists: BTreeMap<String, Vec<Row>>,
}

impl ValueMap {
    /// 값을 넣는다.
    pub fn set(&mut self, name: impl Into<String>, value: Value) {
        self.values.insert(name.into(), value);
    }

    /// 목록을 넣는다.
    pub fn set_list(&mut self, name: impl Into<String>, rows: Vec<Row>) {
        self.lists.insert(name.into(), rows);
    }

    /// 들어 있는 모든 문자열 값을 순회한다 (글자 아틀라스 굽기용).
    pub fn all_strings(&self) -> impl Iterator<Item = &str> {
        let scalar = self.values.values().filter_map(Value::as_str);
        let list_strs = self
            .lists
            .values()
            .flat_map(|rows| rows.iter())
            .flat_map(|row| row.values())
            .filter_map(Value::as_str);
        scalar.chain(list_strs)
    }
}

impl ValueSource for ValueMap {
    fn value(&self, name: &str) -> Option<Value> {
        self.values.get(name).cloned()
    }

    fn list(&self, name: &str) -> Option<&[Row]> {
        self.lists.get(name).map(Vec::as_slice)
    }
}
