//! 월드 카탈로그 — 게임과 디자이너 사이의 계약.
//!
//! 게임이 `hyper_trigger --export-world-catalog <파일>` 로 내보내고 디자이너가 읽는다.
//! 파일이 없으면 내장 초안([`WorldCatalog::draft`])을 쓴다.
//! 도구는 카탈로그를 **읽기만** 한다.

use serde::{Deserialize, Serialize};

use crate::types::ExtraFields;

/// 월드 카탈로그 형식 버전.
pub const CATALOG_VERSION: u32 = 1;

/// 카탈로그의 적 종류 한 항목.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EnemyDef {
    /// 맵의 `encounters[].enemies[].kind` 에 적는 이름.
    pub kind: String,
    /// 화면에 보일 한국어 이름.
    pub label: String,
    /// 겉모습 `.glb` 모델 이름.
    pub model: String,
    /// 키 (m).
    pub height: f32,
    #[serde(flatten)]
    pub extra: ExtraFields,
}

/// 이벤트 인자 정의.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EventArgDef {
    pub name: String,
    /// 값 종류 (`"int"`, `"float"`, `"string"`, `"bool"` 등).
    #[serde(rename = "type")]
    pub arg_type: String,
    #[serde(flatten)]
    pub extra: ExtraFields,
}

/// 상호작용 이벤트 한 항목.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EventDef {
    /// 맵의 `interactables[].event` 에 적는 이름.
    pub name: String,
    /// 한국어 설명.
    pub label: String,
    #[serde(default)]
    pub args: Vec<EventArgDef>,
    #[serde(flatten)]
    pub extra: ExtraFields,
}

/// 엔진이 허용하는 배치물 상한 (도구 코드에 박지 않고 카탈로그에서 읽는다).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorldLimits {
    pub blocks: usize,
    pub props: usize,
    pub lights: usize,
    pub enemies: usize,
    /// 좌표 한계 (±m).
    pub coordinate: f32,
    #[serde(flatten)]
    pub extra: ExtraFields,
}

impl Default for WorldLimits {
    fn default() -> Self {
        Self {
            blocks: 3000,
            props: 200,
            lights: 256,
            enemies: 150,
            coordinate: 1000.0,
            extra: ExtraFields::new(),
        }
    }
}

/// 걸어 보기(7.5)와 스폰·계단 검사에 쓰는 플레이어 신체·이동 수치.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlayerMetrics {
    pub height: f32,
    pub half_width: f32,
    pub eye: f32,
    pub step: f32,
    pub max_slope_deg: f32,
    pub jump_speed: f32,
    pub move_speed: f32,
    #[serde(flatten)]
    pub extra: ExtraFields,
}

impl Default for PlayerMetrics {
    fn default() -> Self {
        Self {
            height: 1.8,
            half_width: 0.3,
            eye: 1.62,
            step: 0.45,
            max_slope_deg: 45.0,
            jump_speed: 6.0,
            move_speed: 6.0,
            extra: ExtraFields::new(),
        }
    }
}

/// 월드 카탈로그 전체.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorldCatalog {
    pub version: u32,
    pub enemies: Vec<EnemyDef>,
    pub events: Vec<EventDef>,
    pub limits: WorldLimits,
    pub player: PlayerMetrics,
    #[serde(flatten)]
    pub extra: ExtraFields,
}

impl Default for WorldCatalog {
    fn default() -> Self {
        Self::draft()
    }
}

impl WorldCatalog {
    /// 요구사항 5장의 내장 카탈로그 초안.
    #[must_use]
    pub fn draft() -> Self {
        Self {
            version: CATALOG_VERSION,
            enemies: vec![
                EnemyDef {
                    kind: String::from("training"),
                    label: String::from("연습 봇"),
                    model: String::from("bot_training"),
                    height: 1.76,
                    extra: ExtraFields::new(),
                },
                EnemyDef {
                    kind: String::from("trooper"),
                    label: String::from("경비 봇"),
                    model: String::from("bot_trooper"),
                    height: 1.82,
                    extra: ExtraFields::new(),
                },
                EnemyDef {
                    kind: String::from("heavy"),
                    label: String::from("헤비 봇"),
                    model: String::from("bot_heavy"),
                    height: 1.94,
                    extra: ExtraFields::new(),
                },
                EnemyDef {
                    kind: String::from("assassin"),
                    label: String::from("암살자 봇 (근접)"),
                    model: String::from("bot_assassin"),
                    height: 1.89,
                    extra: ExtraFields::new(),
                },
                EnemyDef {
                    kind: String::from("shield"),
                    label: String::from("방패 봇"),
                    model: String::from("bot_shield"),
                    height: 2.08,
                    extra: ExtraFields::new(),
                },
                EnemyDef {
                    kind: String::from("sniper"),
                    label: String::from("저격 봇"),
                    model: String::from("bot_sniper"),
                    height: 1.95,
                    extra: ExtraFields::new(),
                },
                EnemyDef {
                    kind: String::from("boss_spider"),
                    label: String::from("거미 워커 (보스)"),
                    model: String::from("bot_boss_spider"),
                    height: 2.19,
                    extra: ExtraFields::new(),
                },
                EnemyDef {
                    kind: String::from("boss_titan"),
                    label: String::from("타이탄 메크 (보스)"),
                    model: String::from("bot_boss_titan"),
                    height: 2.86,
                    extra: ExtraFields::new(),
                },
            ],
            events: vec![
                EventDef {
                    name: String::from("open_mission_select"),
                    label: String::from("출격 화면 열기"),
                    args: Vec::new(),
                    extra: ExtraFields::new(),
                },
                EventDef {
                    name: String::from("open_loadout"),
                    label: String::from("무기고 열기"),
                    args: Vec::new(),
                    extra: ExtraFields::new(),
                },
                EventDef {
                    name: String::from("open_shop"),
                    label: String::from("상점 열기"),
                    args: vec![EventArgDef {
                        name: String::from("shop"),
                        arg_type: String::from("int"),
                        extra: ExtraFields::new(),
                    }],
                    extra: ExtraFields::new(),
                },
                EventDef {
                    name: String::from("talk"),
                    label: String::from("대화하기"),
                    args: vec![EventArgDef {
                        name: String::from("npc"),
                        arg_type: String::from("string"),
                        extra: ExtraFields::new(),
                    }],
                    extra: ExtraFields::new(),
                },
                EventDef {
                    name: String::from("start_event"),
                    label: String::from("지역 이벤트 시작"),
                    args: vec![EventArgDef {
                        name: String::from("id"),
                        arg_type: String::from("string"),
                        extra: ExtraFields::new(),
                    }],
                    extra: ExtraFields::new(),
                },
            ],
            limits: WorldLimits::default(),
            player: PlayerMetrics::default(),
            extra: ExtraFields::new(),
        }
    }

    /// JSON 문자열에서 카탈로그를 읽는다.
    ///
    /// # Errors
    /// JSON 형식이나 버전이 잘못되면 한국어 이유를 돌려준다.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let cat: Self =
            serde_json::from_str(text).map_err(|e| format!("월드 카탈로그를 읽지 못함 — {e}"))?;
        if cat.version == 0 || cat.version > CATALOG_VERSION {
            return Err(format!(
                "월드 카탈로그 버전 {} 은 지원하지 않습니다 (지원: 1..={CATALOG_VERSION})",
                cat.version
            ));
        }
        Ok(cat)
    }

    /// 결정적 JSON 문자열로 직렬화한다.
    ///
    /// # Errors
    /// 직렬화 실패 시 한국어 이유.
    pub fn to_json(&self) -> Result<String, String> {
        let mut s = serde_json::to_string_pretty(self)
            .map_err(|e| format!("월드 카탈로그 직렬화 실패 — {e}"))?;
        s.push('\n');
        Ok(s)
    }

    /// 적 종류가 카탈로그에 있는지 조회한다.
    #[must_use]
    pub fn find_enemy(&self, kind: &str) -> Option<&EnemyDef> {
        self.enemies.iter().find(|e| e.kind == kind)
    }

    /// 이벤트가 카탈로그에 있는지 조회한다.
    #[must_use]
    pub fn find_event(&self, name: &str) -> Option<&EventDef> {
        self.events.iter().find(|e| e.name == name)
    }
}
