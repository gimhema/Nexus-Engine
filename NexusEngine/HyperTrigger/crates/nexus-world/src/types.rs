//! 맵·환경·배치물 데이터 타입.
//!
//! `Environment`·`BlockSpec`·`PropSpec`·`LightSpec` 는 `hyper_trigger/src/spec.rs` 와
//! 필드 이름과 뜻이 완전히 같다. 나중에 엔진이 자기 타입을 이 크레이트로 바꿔 끼울 수 있게
//! 맞춘 계약이다.
//!
//! 모든 구조체는 `#[serde(flatten)] pub extra: BTreeMap<String, serde_json::Value>` 를 품어
//! 엔진이 먼저 추가한 모르는 필드를 지우지 않고 그대로 다시 쓴다. `BTreeMap` 을 쓰므로
//! JSON 키 순서가 항상 일정하다.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 모르는 필드를 보존하기 위한 정렬 맵.
pub type ExtraFields = BTreeMap<String, Value>;

/// 맵 종류.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MapKind {
    /// 대기실(거점) — 전투 없음, 무기를 내린다.
    Lobby,
    /// 오픈월드 구역 — 지형 + 건물 + 적 무리·지역 이벤트.
    #[default]
    Zone,
    /// 한 판 경기장(기존 `game.json` 과 같은 용도).
    Arena,
}

impl MapKind {
    /// 한국어 표시 이름.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Lobby => "대기실(로비)",
            Self::Zone => "오픈월드 구역",
            Self::Arena => "경기장(아레나)",
        }
    }
}

/// 화풍 (`spec.rs` 의 `Look` 과 동일).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Look {
    /// 코믹 잉크 — 굵은 외곽선, 끊긴 명암 단계, 그늘의 빗금 (기본).
    #[default]
    Comic,
    /// 부드러운 명암, 외곽선 없음.
    Clean,
}

/// 코믹 잉크 화풍 설정 (`spec.rs` 의 `StyleSpec` 과 동일).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StyleSpec {
    pub look: Look,
    /// 외곽선 색, sRGB 0..1.
    pub ink_color: [f32; 3],
    /// 외곽선 굵기 (1080p 기준 px, 1~6).
    pub ink_width: f32,
    /// 밝기 단계 수 (2~5).
    pub bands: u32,
    /// 가장 어두운 그늘의 빗금 진하기 (0~1).
    pub hatching: f32,
    /// 가장 어두운 그늘에 곱하는 색, sRGB 0..1.
    pub shade_tint: [f32; 3],
    /// 채도 배수 (0.5~1.8).
    pub saturation: f32,
    #[serde(flatten)]
    pub extra: ExtraFields,
}

impl Default for StyleSpec {
    fn default() -> Self {
        Self::comic()
    }
}

impl StyleSpec {
    /// 코믹 잉크 기본값.
    #[must_use]
    pub fn comic() -> Self {
        Self {
            look: Look::Comic,
            ink_color: [0.06, 0.05, 0.08],
            ink_width: 3.0,
            bands: 3,
            hatching: 0.7,
            shade_tint: [0.72, 0.7, 0.92],
            saturation: 1.15,
            extra: ExtraFields::new(),
        }
    }

    /// 부드러운 명암 기본값.
    #[must_use]
    pub fn clean() -> Self {
        Self {
            look: Look::Clean,
            ..Self::comic()
        }
    }

    #[must_use]
    pub fn comic_on(&self) -> bool {
        self.look == Look::Comic
    }
}

/// 해(또는 달) — 방향성 빛 (`spec.rs` 의 `SunSpec` 과 동일).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SunSpec {
    /// 지평선에서 올려다본 높이 (도, 0~90).
    pub elevation_deg: f32,
    /// 해가 있는 방향 (도, 0 = +X, 반시계가 +).
    pub azimuth_deg: f32,
    /// 색, sRGB 0..1.
    pub color: [f32; 3],
    /// 세기 (0 = 해 없음, 1 = 맑은 낮, 최대 3).
    pub intensity: f32,
    #[serde(flatten)]
    pub extra: ExtraFields,
}

impl Default for SunSpec {
    fn default() -> Self {
        Self::day()
    }
}

impl SunSpec {
    /// 맑은 낮 기본값.
    #[must_use]
    pub fn day() -> Self {
        Self {
            elevation_deg: 52.0,
            azimuth_deg: 220.0,
            color: [1.0, 0.96, 0.88],
            intensity: 1.0,
            extra: ExtraFields::new(),
        }
    }

    /// 해 쪽을 가리키는 단위 벡터 (월드, Z-up).
    #[must_use]
    pub fn direction(&self) -> [f32; 3] {
        let (se, ce) = self.elevation_deg.to_radians().sin_cos();
        let (sa, ca) = self.azimuth_deg.to_radians().sin_cos();
        [ce * ca, ce * sa, se]
    }
}

/// 거리 안개 (`spec.rs` 의 `FogSpec` 과 동일).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FogSpec {
    /// 색, sRGB 0..1.
    pub color: [f32; 3],
    /// 안개가 시작하는 거리 (m).
    pub start: f32,
    /// 완전히 덮이는 거리 (m). 0 이면 안개 없음.
    pub end: f32,
    #[serde(flatten)]
    pub extra: ExtraFields,
}

impl Default for FogSpec {
    fn default() -> Self {
        Self {
            color: [0.62, 0.74, 0.88],
            start: 30.0,
            end: 140.0,
            extra: ExtraFields::new(),
        }
    }
}

impl FogSpec {
    /// 안개 없음.
    #[must_use]
    pub fn none(color: [f32; 3]) -> Self {
        Self {
            color,
            start: 0.0,
            end: 0.0,
            extra: ExtraFields::new(),
        }
    }

    /// 안개가 켜져 있는가.
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.end > 0.0 && self.end > self.start
    }
}

/// 하늘·조명·안개·화풍 (`spec.rs` 의 `Environment` 와 동일).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Environment {
    /// 하늘(배경) 색, sRGB 0..1.
    pub sky_color: [f32; 3],
    /// 하늘에서 오는 주변광 색, sRGB 0..1.
    pub ambient: [f32; 3],
    pub sun: SunSpec,
    pub fog: FogSpec,
    pub style: StyleSpec,
    #[serde(flatten)]
    pub extra: ExtraFields,
}

impl Default for Environment {
    fn default() -> Self {
        Self {
            sky_color: [0.52, 0.68, 0.86],
            ambient: [1.0, 1.0, 1.0],
            sun: SunSpec::day(),
            fog: FogSpec::default(),
            style: StyleSpec::comic(),
            extra: ExtraFields::new(),
        }
    }
}

/// 지형 재질 한 겹 (최대 4겹, `layers.png` 의 RGBA 채널에 대응).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TerrainLayer {
    /// 재질 표시 이름 (예: "모래", "바위").
    pub name: String,
    /// 기본 색, sRGB 0..1. 정점 알베도로 섞인다.
    pub color: [f32; 3],
    /// 급한 비탈을 자동으로 이 겹으로 칠할지 여부.
    #[serde(default, skip_serializing_if = "is_false")]
    pub auto_slope: bool,
    #[serde(flatten)]
    pub extra: ExtraFields,
}

fn is_false(v: &bool) -> bool {
    !*v
}

/// 지형 설정 (`map.json` 의 `terrain` 필드).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TerrainSpec {
    /// 격자 한 칸 간격 (m). 기본 2.0 (1.0 · 2.0 · 4.0 선택).
    pub cell: f32,
    /// `height.png` 값 `0` 의 높이 (m).
    pub min_height: f32,
    /// `height.png` 값 `65535` 의 높이 (m).
    pub max_height: f32,
    /// 지면 재질 겹 목록 (최대 4개).
    pub layers: Vec<TerrainLayer>,
    /// 급경사 자동 바위 칠하기 기준 각도 (도). 0 이면 꺼짐.
    #[serde(
        default = "default_auto_slope_deg",
        skip_serializing_if = "is_default_slope"
    )]
    pub auto_slope_deg: f32,
    /// 구멍 칸 목록 — `[열(x), 행(y)]` 셀 좌표. 동굴·지하 입구용.
    /// 저장 시 정렬·중복 제거되어 결정적이다.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub holes: Vec<[u32; 2]>,
    #[serde(flatten)]
    pub extra: ExtraFields,
}

fn default_auto_slope_deg() -> f32 {
    35.0
}

fn is_default_slope(v: &f32) -> bool {
    (*v - default_auto_slope_deg()).abs() < 1e-4
}

impl Default for TerrainSpec {
    fn default() -> Self {
        Self {
            cell: 2.0,
            min_height: -20.0,
            max_height: 80.0,
            layers: vec![
                TerrainLayer {
                    name: String::from("모래"),
                    color: [0.76, 0.6, 0.38],
                    auto_slope: false,
                    extra: ExtraFields::new(),
                },
                TerrainLayer {
                    name: String::from("바위"),
                    color: [0.45, 0.4, 0.38],
                    auto_slope: true,
                    extra: ExtraFields::new(),
                },
                TerrainLayer {
                    name: String::from("흙"),
                    color: [0.48, 0.38, 0.28],
                    auto_slope: false,
                    extra: ExtraFields::new(),
                },
                TerrainLayer {
                    name: String::from("마른 풀"),
                    color: [0.56, 0.54, 0.32],
                    auto_slope: false,
                    extra: ExtraFields::new(),
                },
            ],
            auto_slope_deg: default_auto_slope_deg(),
            holes: Vec::new(),
            extra: ExtraFields::new(),
        }
    }
}

/// 축 정렬 상자 블록 (`spec.rs` 의 `BlockSpec` 과 필드 이름·뜻이 같다).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlockSpec {
    /// 맵 안 고유 식별자 (`game.json` 호환을 위해 비어 있으면 생략 가능).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    /// 상자 중심 `[x, y, z]` (m).
    pub center: [f32; 3],
    /// 크기 `[가로 x, 세로 y, 높이 z]` (m).
    pub size: [f32; 3],
    /// 색, sRGB 0..1.
    pub color: [f32; 3],
    #[serde(flatten)]
    pub extra: ExtraFields,
}

impl BlockSpec {
    /// AABB 최소·최대 모서리 `(min, max)`.
    #[must_use]
    pub fn bounds(&self) -> ([f32; 3], [f32; 3]) {
        let hx = self.size[0] * 0.5;
        let hy = self.size[1] * 0.5;
        let hz = self.size[2] * 0.5;
        (
            [
                self.center[0] - hx,
                self.center[1] - hy,
                self.center[2] - hz,
            ],
            [
                self.center[0] + hx,
                self.center[1] + hy,
                self.center[2] + hz,
            ],
        )
    }
}

/// 소품 하나 (`spec.rs` 의 `PropSpec` 과 필드 이름·뜻이 같다).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PropSpec {
    /// 맵 안 고유 식별자 (`game.json` 호환을 위해 비어 있으면 생략 가능).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    /// 모델 이름 (확장자 `.glb` 제외).
    pub model: String,
    /// 발밑 `[x, y, z]` (m).
    pub pos: [f32; 3],
    /// 돌린 방향 (도, 0 = +X, 반시계 +).
    pub yaw_deg: f32,
    /// 키 (m). 0 이면 모델 원래 키를 그대로 쓴다.
    pub height: f32,
    /// 막힘 — true 면 이동과 탄을 막는다.
    pub solid: bool,
    #[serde(flatten)]
    pub extra: ExtraFields,
}

/// 점광원 하나 (`spec.rs` 의 `LightSpec` 과 필드 이름·뜻이 같다).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LightSpec {
    /// 맵 안 고유 식별자 (`game.json` 호환을 위해 비어 있으면 생략 가능).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    /// 위치 `[x, y, z]` (m).
    pub pos: [f32; 3],
    /// 색, sRGB 0..1.
    pub color: [f32; 3],
    /// 빛이 닿는 반지름 (m).
    pub radius: f32,
    /// 세기 (보통 1~3).
    pub intensity: f32,
    #[serde(flatten)]
    pub extra: ExtraFields,
}

/// 플레이어 시작 지점(스폰).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpawnSpec {
    pub id: String,
    /// 발밑 `[x, y, z]` (m).
    pub pos: [f32; 3],
    /// 바라보는 방향 (도, 0 = +X, 반시계 +).
    pub yaw_deg: f32,
    #[serde(flatten)]
    pub extra: ExtraFields,
}

/// 적 무리 안의 적 구성 한 줄.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EncounterEnemy {
    /// 월드 카탈로그의 적 종류 이름 (예: `"trooper"`).
    pub kind: String,
    /// 마릿수.
    pub count: u32,
    #[serde(flatten)]
    pub extra: ExtraFields,
}

/// 적 무리(인카운터).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EncounterSpec {
    pub id: String,
    /// 무리 중심 `[x, y, z]` (m).
    pub pos: [f32; 3],
    /// 배치 반경 (m).
    pub radius: f32,
    /// 재등장 대기 시간 (초). 0 이면 다시 나오지 않는다.
    pub respawn_seconds: f32,
    /// 등장하는 적 목록.
    pub enemies: Vec<EncounterEnemy>,
    #[serde(flatten)]
    pub extra: ExtraFields,
}

/// 다른 맵으로 이어지는 출구.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExitSpec {
    pub id: String,
    /// 출구 중심 `[x, y, z]` (m).
    pub pos: [f32; 3],
    /// 출구 영역 크기 `[가로 x, 세로 y, 높이 z]` (m).
    pub size: [f32; 3],
    /// 이동할 대상 맵 id.
    pub map: String,
    /// 대상 맵의 스폰 id.
    pub spawn: String,
    #[serde(flatten)]
    pub extra: ExtraFields,
}

/// 다가가서 상호작용하는 장치(콘솔·상점·무기고·NPC).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InteractableSpec {
    pub id: String,
    /// 겉모습 모델 이름 (빈 문자열이면 눈에 보이는 모델 없이 영역만).
    #[serde(default)]
    pub model: String,
    /// 발밑 `[x, y, z]` (m).
    pub pos: [f32; 3],
    /// 바라보는 방향 (도, 0 = +X, 반시계 +).
    pub yaw_deg: f32,
    /// 상호작용 가능 반경 (m).
    pub radius: f32,
    /// 화면에 띄울 안내 문구 (예: `"출격"`).
    pub label: String,
    /// 월드 카탈로그에 등록된 이벤트 이름 (예: `"open_mission_select"`).
    pub event: String,
    /// 이벤트 인자 (키 정렬 보장).
    #[serde(default)]
    pub args: BTreeMap<String, Value>,
    #[serde(flatten)]
    pub extra: ExtraFields,
}

/// 이름 있는 지역 구역 (화면 이름 표시 · 지역 이벤트용).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RegionSpec {
    pub id: String,
    /// 플레이어에게 보일 지역 이름 (예: `"폐공장"`).
    pub name: String,
    /// 구역 중심 `[x, y, z]` (m).
    pub center: [f32; 3],
    /// 구역 크기 `[가로 x, 세로 y, 높이 z]` (m).
    pub size: [f32; 3],
    #[serde(flatten)]
    pub extra: ExtraFields,
}

/// `worlds/world.json` 안의 맵 항목 하나.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorldMapEntry {
    /// 폴더 이름이자 맵 id (`worlds/<id>/map.json`).
    pub id: String,
    /// 표시 이름.
    pub name: String,
    pub kind: MapKind,
    #[serde(flatten)]
    pub extra: ExtraFields,
}

/// `worlds/world.json` — 월드 전체의 맵 목록과 시작 맵.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorldManifest {
    pub version: u32,
    /// 처음 여는 맵 id.
    pub start_map: String,
    /// 월드에 속한 맵 목록.
    pub maps: Vec<WorldMapEntry>,
    #[serde(flatten)]
    pub extra: ExtraFields,
}

impl Default for WorldManifest {
    fn default() -> Self {
        Self {
            version: crate::FORMAT_VERSION,
            start_map: String::from("lobby"),
            maps: Vec::new(),
            extra: ExtraFields::new(),
        }
    }
}

impl WorldManifest {
    /// 결정적 JSON 문자열로 직렬화한다 (2칸 들여쓰기, `\n`).
    ///
    /// # Errors
    /// 직렬화에 실패하면 한국어 이유를 돌려준다.
    pub fn to_json(&self) -> Result<String, String> {
        let mut s = serde_json::to_string_pretty(self)
            .map_err(|e| format!("world.json 직렬화 실패 — {e}"))?;
        s.push('\n');
        Ok(s)
    }

    /// JSON 문자열에서 읽는다.
    ///
    /// # Errors
    /// 문법 오류나 지원하지 않는 버전이면 한국어 이유를 돌려준다.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let manifest: Self =
            serde_json::from_str(text).map_err(|e| format!("world.json 을 읽지 못함 — {e}"))?;
        if manifest.version == 0 || manifest.version > crate::FORMAT_VERSION {
            return Err(format!(
                "world.json 버전 {} 은 지원하지 않습니다 (지원: 1..={})",
                manifest.version,
                crate::FORMAT_VERSION
            ));
        }
        Ok(manifest)
    }
}

/// 도구 전용 메타데이터 (`worlds/<id>/editor.json` — 게임 파일 `map.json` 과 분리).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EditorMeta {
    /// 묶음(그룹) — `그룹 이름 → 소속 객체 id 목록`.
    #[serde(default)]
    pub groups: BTreeMap<String, Vec<String>>,
    /// 잠금 객체 id 목록 (뷰에서 선택·이동 금지).
    #[serde(default)]
    pub locked: Vec<String>,
    /// 숨김 객체 id 목록 (뷰에서 그리지 않음).
    #[serde(default)]
    pub hidden: Vec<String>,
    /// 마지막 카메라 자리 `(pos, yaw_rad, pitch_rad)`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<EditorCameraBookmark>,
    #[serde(flatten)]
    pub extra: ExtraFields,
}

/// 편집기 카메라 자리 저장용.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct EditorCameraBookmark {
    pub pos: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
}

impl EditorMeta {
    /// 결정적 JSON 문자열로 직렬화한다.
    ///
    /// # Errors
    /// 직렬화 실패 시 한국어 오류.
    pub fn to_json(&self) -> Result<String, String> {
        let mut clean = self.clone();
        clean.locked.sort();
        clean.locked.dedup();
        clean.hidden.sort();
        clean.hidden.dedup();
        for ids in clean.groups.values_mut() {
            ids.sort();
            ids.dedup();
        }
        let mut s = serde_json::to_string_pretty(&clean)
            .map_err(|e| format!("editor.json 직렬화 실패 — {e}"))?;
        s.push('\n');
        Ok(s)
    }

    /// JSON 문자열에서 읽는다.
    ///
    /// # Errors
    /// 문법 오류 시 한국어 오류.
    pub fn from_json(text: &str) -> Result<Self, String> {
        serde_json::from_str(text).map_err(|e| format!("editor.json 을 읽지 못함 — {e}"))
    }
}
