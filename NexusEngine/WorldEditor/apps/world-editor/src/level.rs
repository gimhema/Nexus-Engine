//! 레벨 — 무엇을 열고 어떤 화면을 띄울지 (단계 2 P7).
//!
//! **언리얼의 레벨 관리에 맞춘 구조다.**
//!
//! | 언리얼 | 여기 |
//! |---|---|
//! | Level (`.umap`) | `levels/<번호>.level.ron` — 쓸 존 파일 + 띄울 화면 |
//! | World Settings | 위 레벨 파일 안 (존 파일은 지형·마커만 담는다) |
//! | UI 만 있는 맵 | `zone: None` 인 레벨 — 메인 화면·설정 화면이 여기 붙는다 |
//! | Project Settings 의 시작 맵 | `data/project.ron` 의 `startup_level` |
//! | `Open Level` | 버튼 동작 [`crate::screen::Action::OpenLevel`] |
//! | Add to Viewport / 화면 겹치기 | [`Shell`] 의 화면 스택 |
//!
//! 레벨 파일이 **존 파일과 따로인 이유**: 존 파일(`zones/*.zone.ron`)은 지형과 마커만 담는
//! 저작 데이터이고 테스트가 바이트 단위로 대조한다. 또 메인 화면처럼 **존이 없는 레벨**도
//! 있어야 한다 — 존 파일에 UI 설정을 넣으면 그 경우를 표현할 수 없다.
//!
//! 다른 데이터 파일과 같은 규칙: 실행 파일에 **내장**되어 있고, 같은 경로에 디스크 파일이
//! 있으면 그것이 우선한다. 잘못된 파일은 경고로 남기고 그 레벨만 빠진다.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use nexus_core::Camera2d;
use serde::{Deserialize, Serialize};

use crate::quest_file::{self, ObjectiveFile};
use crate::trigger_file::{self, ConditionFile, EffectFile, Known};

/// 프로젝트 설정 (작업 디렉터리 기준).
pub(crate) const PROJECT_PATH: &str = "data/project.ron";
/// 엔진 기본 프로젝트 설정 — 새 프로젝트 템플릿과 같은 파일. 프로젝트에는 늘 이 파일이 있으므로(표지)
/// 실제로는 거의 쓰이지 않는다.
const EMBEDDED_PROJECT: &str = include_str!("../template/data/project.ron");

/// 레벨 파일이 있는 폴더. 파일 이름이 곧 레벨 번호다 (`levels/village.level.ron` → `"village"`).
pub(crate) const LEVEL_DIR: &str = "levels";
const LEVEL_EXT: &str = ".level.ron";

/// 내장 레벨 — **엔진은 레벨을 품지 않는다**(레벨은 프로젝트 내용). 자리만 남긴다.
const EMBEDDED_LEVELS: &[(&str, &str)] = &[];

const FORMAT_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProjectFile {
    pub(crate) version: u32,
    /// 프로젝트 이름 — 창 제목·프로젝트 브라우저에 보인다. 비면 폴더 이름.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) name: String,
    /// 게임을 시작할 때 여는 레벨 — 보통 메인 화면.
    pub(crate) startup_level: String,
    /// 캐릭터 컨셉 — 캐릭터 만들기에서 고를 수 있는 체형(템플릿). 적지 않으면 전부.
    #[serde(default, skip_serializing_if = "is_any_character")]
    pub(crate) characters: CharacterConcept,
    /// 애셋 드라이브의 루트 폴더 이름 — 구글 드라이브에서 이 이름의 폴더 아래만 다룬다. 적지 않으면 `WorldAssets`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) drive_root: Option<String>,
    /// 애셋 드라이브 링크 — 루트 바로 아래 폴더 이름 → 짝인 로컬 폴더(프로젝트 루트 기준). 이 이름은 `assets/` 대신 그 폴더와 맞춘다.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) drive_links: BTreeMap<String, String>,
}

/// 게임의 캐릭터 컨셉 — 캐릭터 만들기가 보여 줄 종이 인형 템플릿을 고른다 (`appearance::Catalog`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum CharacterConcept {
    /// 카탈로그의 템플릿 전부.
    #[default]
    Any,
    /// **오브젝트헤드만** — 머리가 사물(등불·새장·종·촛대 …)인 템플릿. 머리 사물(`head`) 파츠가 있는 템플릿이다.
    ObjectHead,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde 가 참조로 넘긴다
fn is_any_character(c: &CharacterConcept) -> bool {
    *c == CharacterConcept::Any
}

/// 인스턴스 정책 (R6) — 이 레벨에 들어온 사람들이 같은 세계를 보는가.
///
/// **단계 1 에서는 동작이 같다** — 레벨을 열 때마다 존을 새로 만든다(몬스터·땅의 아이템이 처음 상태).
/// 단계 2(MMO)에서 서버가 이 값으로 존 인스턴스를 나눈다. 갈아엎지 않도록 필드만 미리 둔다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum InstancePolicy {
    /// 모두가 같은 존 — 마을·필드.
    #[default]
    Shared,
    /// 들어올 때마다 혼자만의 존 — 개인 던전·집 안.
    Personal,
    /// 파티마다 하나 — 파티 던전.
    Party,
}

impl InstancePolicy {
    pub(crate) const ALL: [Self; 3] = [Self::Shared, Self::Personal, Self::Party];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Shared => "공유 (마을·필드)",
            Self::Personal => "개인 (혼자만의 존)",
            Self::Party => "파티 (파티마다 하나)",
        }
    }
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde 가 참조로 넘긴다
fn is_shared(p: &InstancePolicy) -> bool {
    *p == InstancePolicy::Shared
}

/// 플레이 시점 — 이 레벨을 **어느 각도에서 보는가**.
///
/// 쿼터뷰·벨트·아이소는 보는 방식만 다르고 게임 규칙(`nexus-sim`)은 같다. 레벨마다 고를 수 있다
/// (마을은 쿼터뷰, 던전은 벨트스크롤).
///
/// **횡스크롤(`Side`)만은 규칙도 바뀐다** — 지면(XY)을 옆에서 자른 단면으로 읽어 Y 가 높이가 되고
/// 중력·점프·발판·사다리가 켜진다 (`nexus_sim::Platformer`). 화면은 탑다운 카메라로 그 단면을 정면에서 본다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum ViewMode {
    /// 쿼터뷰 (45°) — 기본.
    #[default]
    Quarter,
    /// 벨트스크롤 (25°) — 옆에서 낮게 본다. 캐릭터는 왼쪽·오른쪽만 바라본다.
    Belt,
    /// 아이소메트릭 (yaw 45°, pitch 30°) — 지면을 돌려 2:1 마름모로 본다. 아트는 그대로 쓴다.
    Iso,
    /// 횡스크롤 — 단면을 정면에서 본다. 중력·점프·발판·사다리 (위 설명).
    Side,
}

impl ViewMode {
    pub(crate) const ALL: [Self; 4] = [Self::Quarter, Self::Belt, Self::Iso, Self::Side];

    /// 칸의 높이 레벨을 실제 높이로 그리는가 — 아이소만 (terrain.rs 「높이」).
    pub(crate) fn elevated(self) -> bool {
        matches!(self, Self::Iso)
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Quarter => "쿼터뷰 (45°)",
            Self::Belt => "벨트스크롤 (25°)",
            Self::Iso => "아이소메트릭 (45°·30°)",
            Self::Side => "횡스크롤 (중력)",
        }
    }

    /// 카메라 pitch (라디안). 횡스크롤은 단면을 정면에서 보므로 탑다운과 같다.
    pub(crate) fn pitch(self) -> f32 {
        match self {
            Self::Quarter => Camera2d::PITCH_QUARTER,
            Self::Belt => Camera2d::PITCH_BELT,
            Self::Iso => Camera2d::PITCH_ISO,
            Self::Side => Camera2d::PITCH_TOPDOWN,
        }
    }

    /// 카메라 yaw (라디안).
    pub(crate) fn yaw(self) -> f32 {
        match self {
            Self::Quarter | Self::Belt | Self::Side => 0.0,
            Self::Iso => Camera2d::YAW_ISO,
        }
    }

    /// 횡스크롤 규칙(중력)을 켜는 시점인가.
    pub(crate) fn platformer(self) -> bool {
        self == Self::Side
    }

    /// 이 시점으로 카메라를 돌린다 (위치·줌은 그대로).
    pub(crate) fn apply(self, camera: &mut Camera2d) {
        camera.pitch = self.pitch();
        camera.yaw = self.yaw();
    }

    /// 카메라가 이 시점인가 — 보기 메뉴 표시용.
    pub(crate) fn matches(self, camera: &Camera2d) -> bool {
        (camera.pitch - self.pitch()).abs() < 1e-3 && (camera.yaw - self.yaw()).abs() < 1e-3
    }

    /// 스프라이트가 왼쪽·오른쪽만 바라보는가 — 옆에서 보면 등·정면 그림이 어색하다.
    pub(crate) fn side_facing(self) -> bool {
        matches!(self, Self::Belt | Self::Side)
    }
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde 가 참조로 넘긴다
fn is_quarter(v: &ViewMode) -> bool {
    *v == ViewMode::Quarter
}

/// 레벨 한 개.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LevelFile {
    pub(crate) version: u32,
    /// 사람이 읽는 이름.
    pub(crate) name: String,
    /// 쓸 존 파일. **없으면 UI 만 있는 레벨**이다 (시뮬레이션을 돌리지 않는다).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) zone: Option<String>,
    /// 플레이 중 바탕에 띄울 화면 (보통 `"hud"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) hud: Option<String>,
    /// 레벨에 들어갈 때 띄울 화면 — 메인 화면·설정 화면 레벨이 쓴다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) on_enter: Option<String>,
    /// Esc 로 띄울 화면 (일시정지).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) pause: Option<String>,
    /// 이 레벨을 **여는 동안** 띄울 화면 (로딩 화면). 없으면 곧바로 연다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) loading: Option<String>,
    /// 로딩 화면을 최소 이만큼(ms) 보여 준다 — 여는 일이 금방 끝나도 화면이 번쩍이고 사라지지 않게.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub(crate) loading_ms: u32,
    /// 배경음악 파일 (T8) — 작업 디렉터리 기준 `.ogg`·`.wav`. 없으면 음악이 멈춘다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) bgm: Option<String>,
    /// 인스턴스 정책 (R6). 단계 1 에서는 기록만 한다.
    #[serde(default, skip_serializing_if = "is_shared")]
    pub(crate) instance: InstancePolicy,
    /// 플레이 시점. 없으면 쿼터뷰.
    #[serde(default, skip_serializing_if = "is_quarter")]
    pub(crate) view: ViewMode,
    /// 들어올 수 있는 조건 (R6) — **이 레벨로 가는 포털**이 본다. 던전 입장 레벨·선행 퀘스트·열쇠 등.
    /// 트리거의 `when` 과 같은 형식이다. 없으면 누구나.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) requires: Option<ConditionFile>,
    /// 던전 클리어 (R6-2) — 목표를 다 채우면 보상을 주고 `Cleared` 조건이 참이 된다
    /// (나가는 문 포털의 `requires: Some(Cleared)`). 없으면 클리어가 없는 레벨.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) clear: Option<ClearFile>,
    /// 장면 조명 — 플레이 화면에 GPU 조명을 켠다 (주변광·고정 광원). 없으면 그림 색 그대로.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) lighting: Option<LightingFile>,
    /// 낮과 밤 — 월드 시계가 흐르고 시각에 따라 밝기가 바뀐다(밤에는 플레이어 주변만 밝다). 바깥 레벨에 켠다.
    /// `lighting` 이 있으면 그쪽이 이긴다(동굴처럼 늘 같은 빛). 시계는 꺼진 레벨에서 멈춰 있다가 이어 흐른다.
    #[serde(default, skip_serializing_if = "is_false")]
    pub(crate) day_night: bool,
    /// 바이옴 번호 (`rules.ron` 의 `biomes`) — 날씨와 바이옴 스폰 규칙이 본다. 0 이면 없음.
    #[serde(default, skip_serializing_if = "is_zero_u16")]
    pub(crate) biome: u16,
    /// 게임 모드 — 자유 · 보스레이드(`clear` 가 목표) · 생존(버티기).
    #[serde(
        default,
        skip_serializing_if = "crate::sandbox_file::ModeFile::is_free"
    )]
    pub(crate) mode: crate::sandbox_file::ModeFile,
    /// 월드 생성 — 존 파일의 칸 대신 `data/worldgen.ron` 의 리전·노드 조각을 플레이어 둘레에 이어 붙인다
    /// (`worldgen` 모듈). 존 파일은 칸 크기만 준다. **명시적으로 저장할 때만** 저장된다(테스트 단계).
    #[serde(default, skip_serializing_if = "is_false")]
    pub(crate) worldgen: bool,
    /// 맵 밖 배경 — 카메라가 맵 가장자리에 가도 검은 바깥이 보이지 않게, 맵 밖 칸을 바다·산·숲 그림으로 채우고
    /// 멀어질수록 안개로 덮는다 (`backdrop` 모듈). 없으면 맵 밖은 검다. 아이소·쿼터뷰 같은 평면 시점에서 쓴다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) backdrop: Option<BackdropFile>,
}

/// 맵 밖 배경 — 그림은 칸마다 고정된 난수로 고른다(카메라가 움직여도 깜빡이지 않는다).
///
/// ```ron
/// backdrop: Some((ground: [27], fog: Some((color: (0.62, 0.74, 0.86), near: 0.0, depth: 14.0)))),   // 바다
/// backdrop: Some((ground: [21], props: [121, 125], density: 0.7, fog: Some((color: (0.7, 0.74, 0.78), depth: 10.0)))),  // 산·숲
/// backdrop: Some((fog: Some((color: (0.78, 0.8, 0.84), near: 1.0)))),   // 안개만
/// ```
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BackdropFile {
    /// 맵 밖 칸의 지면 그림 (`terrain.ron` 번호) — 여럿이면 칸마다 하나를 고른다. 비면 지면 없음(안개만).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) ground: Vec<u16>,
    /// 맵 밖 칸에 세울 오브젝트 (나무·바위) — 여럿이면 칸마다 하나.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) props: Vec<u16>,
    /// 오브젝트를 세울 칸의 비율 (0~1). 산·숲은 0.6~0.9.
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub(crate) density: f32,
    /// 안개 — 맵 가장자리에서 멀어질수록 짙어진다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) fog: Option<FogFile>,
}

/// 맵 밖 안개. 색은 sRGB (0~1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FogFile {
    pub(crate) color: (f32, f32, f32),
    /// 맵 가장자리에서의 짙기 (0 = 투명 ~ 1 = 꽉 참).
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub(crate) near: f32,
    /// 이만큼(m) 멀어지면 꽉 찬다.
    #[serde(default = "default_fog_depth")]
    pub(crate) depth: f32,
}

fn default_fog_depth() -> f32 {
    12.0
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero_f32(n: &f32) -> bool {
    *n == 0.0
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero_u16(n: &u16) -> bool {
    *n == 0
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde 가 참조로 넘긴다
fn is_false(b: &bool) -> bool {
    !*b
}

/// 레벨 조명. 색은 sRGB (0~1).
///
/// 스프라이트가 지닌 광원(시트 정의의 `lights`)은 여기 적지 않아도 함께 비춘다.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LightingFile {
    /// 주변광 — 밤이면 짙은 남색 `(0.32, 0.36, 0.5)`, 낮이면 `(1, 1, 1)`.
    pub(crate) ambient: (f32, f32, f32),
    /// 밝기 단계 수 — 빛이 픽셀아트처럼 띠지게 끊는다. 0 이면 매끈하게.
    #[serde(default = "default_light_steps")]
    pub(crate) steps: u32,
    /// 단계 경계를 4×4 베이어 디더로 섞는다.
    #[serde(default)]
    pub(crate) dither: bool,
    /// 고정 광원 — 벽 횃불·화톳불. 월드 좌표 (m).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) lights: Vec<LevelLightFile>,
}

fn default_light_steps() -> u32 {
    5
}

/// 레벨의 고정 광원 하나.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LevelLightFile {
    /// 월드 위치 (m) — z 는 높이.
    pub(crate) pos: (f32, f32, f32),
    pub(crate) color: (f32, f32, f32),
    pub(crate) radius: f32,
    #[serde(default = "default_light_intensity")]
    pub(crate) intensity: f32,
}

fn default_light_intensity() -> f32 {
    1.0
}

impl LightingFile {
    /// 렌더 명령 — `SetLighting` 과 고정 광원들.
    pub(crate) fn commands(&self) -> impl Iterator<Item = nexus_render::RenderCommand> + '_ {
        use nexus_render::{Lighting, PointLight, RenderCommand};
        let (r, g, b) = self.ambient;
        std::iter::once(RenderCommand::SetLighting(Lighting {
            ambient: [r, g, b],
            steps: self.steps,
            dither: self.dither,
        }))
        .chain(self.lights.iter().map(|l| {
            RenderCommand::AddLight(PointLight {
                pos: nexus_core::Vec3::new(l.pos.0, l.pos.1, l.pos.2),
                color: [l.color.0, l.color.1, l.color.2],
                radius: l.radius,
                intensity: l.intensity,
            })
        }))
    }
}

/// 던전 클리어 (R6-2). 목표는 퀘스트 목표, 보상은 트리거 효과와 **같은 형식**이다.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ClearFile {
    pub(crate) objectives: Vec<ObjectiveFile>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) rewards: Vec<EffectFile>,
}

impl ClearFile {
    /// 시뮬레이션 타입으로.
    pub(crate) fn to_sim(&self) -> nexus_sim::ClearDef {
        nexus_sim::ClearDef {
            objectives: self.objectives.iter().map(quest_file::objective).collect(),
            rewards: self.rewards.iter().map(|e| (*e).into()).collect(),
        }
    }

    /// 다른 표를 보지 않는 검사 — 레벨 파일을 읽을 때. 번호가 있는지는 [`Self::check_refs`].
    fn check_shape(&self) -> Result<(), String> {
        if self.objectives.is_empty() {
            return Err(String::from(
                "clear: 목표가 없음 — 클리어가 없는 레벨이면 clear 를 지운다",
            ));
        }
        for (i, o) in self.objectives.iter().enumerate() {
            let bad = match o {
                ObjectiveFile::Kill { count, .. } | ObjectiveFile::Collect { count, .. } => {
                    *count == 0
                }
                ObjectiveFile::Reach { center, radius } => {
                    !(center.0.is_finite()
                        && center.1.is_finite()
                        && radius.is_finite()
                        && *radius > 0.0)
                }
                ObjectiveFile::Talk { .. } | ObjectiveFile::Check(_) => false,
            };
            if bad {
                return Err(format!(
                    "clear: 목표 {i} — 개수는 1 이상, 도달 반경은 0 보다 커야 함"
                ));
            }
        }
        Ok(())
    }

    /// 다른 표의 번호 검사 — 게임 데이터를 읽은 쪽이 부른다. 오류는 `목표 N: …` / `보상: …` 꼴.
    pub(crate) fn check_refs(&self, known: &Known<'_>) -> Vec<String> {
        let mut errors = Vec::new();
        for (i, o) in self.objectives.iter().enumerate() {
            let mut err = |m: String| errors.push(format!("목표 {i}: {m}"));
            match o {
                ObjectiveFile::Kill { actor, .. } if *actor != 0 && !(known.actor)(*actor) => {
                    err(format!("없는 액터 {actor}"));
                }
                ObjectiveFile::Talk { actor } if !(known.actor)(*actor) => {
                    err(format!("없는 액터 {actor}"));
                }
                ObjectiveFile::Collect { item, .. } if !(known.item)(*item) => {
                    err(format!("없는 아이템 {item}"));
                }
                ObjectiveFile::Check(c) => trigger_file::check_condition(c, 0, known, &mut err),
                _ => {}
            }
        }
        for e in &self.rewards {
            trigger_file::check_effect(e, known, &mut |m| errors.push(format!("보상: {m}")));
        }
        errors
    }

    /// 액터 번호를 바꾼다 — 액터 번호 바꾸기가 레벨 파일을 따라 고쳐 쓸 때 (P21). 바꾼 곳이 있으면 `true`.
    pub(crate) fn renumber_actor(&mut self, from: u32, to: u32) -> bool {
        fn cond(c: &mut ConditionFile, from: u32, to: u32) -> bool {
            match c {
                ConditionFile::Actor(a) if *a == from => {
                    *a = to;
                    true
                }
                ConditionFile::All(list) | ConditionFile::Any(list) => list
                    .iter_mut()
                    .fold(false, |hit, c| cond(c, from, to) | hit),
                ConditionFile::Not(c) => cond(c, from, to),
                _ => false,
            }
        }
        let mut hit = false;
        for o in &mut self.objectives {
            match o {
                ObjectiveFile::Kill { actor, .. } | ObjectiveFile::Talk { actor }
                    if *actor == from =>
                {
                    *actor = to;
                    hit = true;
                }
                ObjectiveFile::Check(c) => hit |= cond(c, from, to),
                _ => {}
            }
        }
        hit
    }

    /// 가리키는 다른 표의 번호 — 지우기 거부용.
    pub(crate) fn refs(&self) -> trigger_file::Refs {
        let quest = crate::quest_file::QuestFile {
            requires: ConditionFile::Always,
            stages: vec![crate::quest_file::StageFile {
                objectives: self.objectives.clone(),
                then: self.rewards.clone(),
            }],
            rewards: Vec::new(),
            repeatable: false,
            auto_complete: false,
        };
        quest_file::refs(&quest)
    }
}

fn is_zero(v: &u32) -> bool {
    *v == 0
}

/// 로딩 화면 최소 시간의 상한 — 데이터 실수로 한참 멈춰 있지 않게.
pub(crate) const MAX_LOADING_MS: u32 = 10_000;

impl LevelFile {
    /// 바탕 화면 — 존이 있으면 HUD, 없으면 들어갈 때 띄우는 화면.
    pub(crate) fn base_screen(&self) -> Option<&str> {
        if self.zone.is_some() {
            self.hud.as_deref().or(self.on_enter.as_deref())
        } else {
            self.on_enter.as_deref()
        }
    }
}

/// 프로젝트 설정과 레벨 목록.
#[derive(Debug)]
pub(crate) struct Levels {
    project: ProjectFile,
    levels: BTreeMap<String, LevelFile>,
}

impl Default for Levels {
    fn default() -> Self {
        Self {
            project: ProjectFile {
                version: FORMAT_VERSION,
                name: String::new(),
                startup_level: String::new(),
                characters: CharacterConcept::Any,
                drive_root: None,
                drive_links: BTreeMap::new(),
            },
            levels: BTreeMap::new(),
        }
    }
}

impl Levels {
    /// 설정과 레벨을 읽는다. 못 읽은 것은 경고로 돌려준다 (레벨이 없다고 에디터를 막지 않는다).
    pub(crate) fn load() -> (Self, Vec<String>) {
        Self::load_in(Path::new(""))
    }

    /// `root` 프로젝트에서 읽는다 — 실행 중에는 작업 디렉터리가 프로젝트 루트라 `load` 를 쓰고,
    /// 시험은 프로젝트 폴더를 직접 넘긴다.
    pub(crate) fn load_in(root: &Path) -> (Self, Vec<String>) {
        let mut warnings = Vec::new();
        let text = match std::fs::read_to_string(root.join(PROJECT_PATH)) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => EMBEDDED_PROJECT.to_owned(),
            Err(e) => {
                warnings.push(format!("{PROJECT_PATH}: {e}"));
                EMBEDDED_PROJECT.to_owned()
            }
        };
        let project = match read_project(&text) {
            Ok(project) => project,
            Err(e) => {
                warnings.push(format!("{PROJECT_PATH}: {e}"));
                match read_project(EMBEDDED_PROJECT) {
                    Ok(project) => project,
                    Err(e) => {
                        warnings.push(format!("내장 프로젝트 설정: {e}"));
                        return (Self::default(), warnings);
                    }
                }
            }
        };
        let levels = load_levels(root, &mut warnings);
        if !levels.contains_key(&project.startup_level) {
            warnings.push(format!(
                "{PROJECT_PATH}: 시작 레벨 '{}' 이 없습니다",
                project.startup_level
            ));
        }
        (Self { project, levels }, warnings)
    }

    pub(crate) fn level(&self, id: &str) -> Option<&LevelFile> {
        self.levels.get(id)
    }

    /// 시작 레벨 번호 — 언리얼의 Game Default Map.
    pub(crate) fn startup(&self) -> &str {
        &self.project.startup_level
    }

    /// 게임의 캐릭터 컨셉 (`data/project.ron` 의 `characters`).
    pub(crate) fn characters(&self) -> CharacterConcept {
        self.project.characters
    }

    /// `(번호, 이름)` 목록 (사전 순) — 메뉴에 쓴다.
    pub(crate) fn list(&self) -> Vec<(String, String)> {
        self.levels
            .iter()
            .map(|(id, level)| (id.clone(), level.name.clone()))
            .collect()
    }

    /// 레벨별 입장 조건 (R6) — 포털을 놓을 때 쓴다. 조건이 없는 레벨은 빠진다.
    pub(crate) fn entry_conditions(&self) -> HashMap<String, nexus_sim::Condition> {
        self.levels
            .iter()
            .filter_map(|(id, l)| Some((id.clone(), l.requires.as_ref()?.into())))
            .collect()
    }

    /// 그 레벨의 던전 클리어 (R6-2) — 존을 열 때 sim 에 등록한다.
    /// 이 레벨의 플레이 시점. 레벨이 없으면 쿼터뷰.
    pub(crate) fn view_of(&self, id: &str) -> ViewMode {
        self.levels.get(id).map(|l| l.view).unwrap_or_default()
    }

    /// 낮과 밤이 흐르는 레벨인가 (`day_night`). 고정 조명(`lighting`)이 있으면 그쪽이 이긴다.
    pub(crate) fn day_night_of(&self, id: &str) -> bool {
        self.levels
            .get(id)
            .is_some_and(|l| l.day_night && l.lighting.is_none())
    }

    /// 그 레벨의 맵 밖 배경 (`backdrop`).
    pub(crate) fn backdrop_of(&self, id: &str) -> Option<&BackdropFile> {
        self.levels.get(id).and_then(|l| l.backdrop.as_ref())
    }

    /// 월드를 생성하는 레벨인가 (`worldgen`).
    pub(crate) fn worldgen_of(&self, id: &str) -> bool {
        self.levels.get(id).is_some_and(|l| l.worldgen)
    }

    /// 그 레벨의 바이옴 (0 이면 없음).
    pub(crate) fn biome_of(&self, id: &str) -> Option<nexus_sim::BiomeId> {
        self.levels
            .get(id)
            .map(|l| l.biome)
            .filter(|b| *b != 0)
            .map(nexus_sim::BiomeId)
    }

    /// 그 레벨의 게임 모드 (레벨이 없으면 자유).
    pub(crate) fn mode_of(&self, id: &str) -> crate::sandbox_file::ModeFile {
        self.levels
            .get(id)
            .map(|l| l.mode.clone())
            .unwrap_or_default()
    }

    pub(crate) fn clear_of(&self, id: &str) -> Option<nexus_sim::ClearDef> {
        self.levels
            .get(id)
            .and_then(|l| l.clear.as_ref())
            .map(ClearFile::to_sim)
    }

    /// 이 존 파일을 쓰는 레벨 — F5(지금 레벨 플레이)가 어느 레벨인지 알아내는 데 쓴다.
    pub(crate) fn find_by_zone(&self, zone: Option<&Path>) -> Option<&str> {
        let zone = zone?;
        let zone = normalize(zone);
        self.levels
            .iter()
            .find(|(_, level)| {
                level.zone.as_deref().map(str::to_ascii_lowercase) == Some(zone.clone())
            })
            .map(|(id, _)| id.as_str())
    }
}

/// 경로 비교용 — 소문자 + `/`. Windows 와 리눅스에서 같은 결과가 나오게.
fn normalize(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase()
}

pub(crate) fn read_project(text: &str) -> Result<ProjectFile, String> {
    let file: ProjectFile = ron::from_str(text).map_err(|e| format!("읽을 수 없음 — {e}"))?;
    if file.version != FORMAT_VERSION {
        return Err(format!(
            "형식 {} 은(는) 읽을 수 없음 (이 에디터는 {FORMAT_VERSION})",
            file.version
        ));
    }
    if file.startup_level.trim().is_empty() {
        return Err(String::from("startup_level 이 비어 있음"));
    }
    Ok(file)
}

pub(crate) fn read_level(text: &str) -> Result<LevelFile, String> {
    let file: LevelFile = ron::from_str(text).map_err(|e| format!("읽을 수 없음 — {e}"))?;
    if file.version != FORMAT_VERSION {
        return Err(format!(
            "형식 {} 은(는) 읽을 수 없음 (이 에디터는 {FORMAT_VERSION})",
            file.version
        ));
    }
    if file.name.trim().is_empty() {
        return Err(String::from("레벨 이름이 비어 있음"));
    }
    if let Some(zone) = &file.zone {
        // 경로 규칙은 에셋·스크립트와 같다 — 리눅스에서 "파일 없음" 이 되는 것을 미리 막는다.
        if zone != &zone.to_ascii_lowercase() || zone.contains('\\') || !zone.ends_with(".zone.ron")
        {
            return Err(format!(
                "zone '{zone}' — 소문자·'/'·'.zone.ron' 으로 끝나는 상대 경로여야 함"
            ));
        }
    }
    if let Some(bgm) = &file.bgm
        && !crate::sound::sound_path_ok(bgm)
    {
        return Err(format!(
            "bgm '{bgm}' — 소문자·'/'·.ogg 또는 .wav 상대 경로여야 함"
        ));
    }
    if file.loading_ms > MAX_LOADING_MS {
        return Err(format!("loading_ms 는 {MAX_LOADING_MS} 이하여야 함"));
    }
    if file.loading.as_deref().is_some_and(|s| s.trim().is_empty()) {
        return Err(String::from("loading 화면 번호가 비어 있음"));
    }
    if let Some(b) = &file.backdrop {
        if !(0.0..=1.0).contains(&b.density) {
            return Err(format!("backdrop.density 는 0~1 (지금 {})", b.density));
        }
        if b.ground.is_empty() && b.fog.is_none() {
            return Err(String::from(
                "backdrop 에는 ground 나 fog 중 하나는 있어야 함 — 둘 다 없으면 바깥이 그대로 검다",
            ));
        }
        if let Some(fog) = &b.fog {
            let unit = |v: f32| (0.0..=1.0).contains(&v);
            let (r, g, bl) = fog.color;
            let ok = unit(r)
                && unit(g)
                && unit(bl)
                && unit(fog.near)
                && fog.depth.is_finite()
                && fog.depth > 0.0;
            if !ok {
                return Err(String::from(
                    "backdrop.fog — color·near 는 0~1, depth 는 양수(m)",
                ));
            }
        }
    }
    if let Some(clear) = &file.clear {
        if file.zone.is_none() {
            return Err(String::from("clear 는 존이 있는 레벨에만 둘 수 있음"));
        }
        clear.check_shape()?;
    }
    match &file.mode {
        crate::sandbox_file::ModeFile::Raid if file.clear.is_none() => {
            return Err(String::from(
                "보스레이드 모드는 clear(지정 보스 처치) 가 있어야 함",
            ));
        }
        crate::sandbox_file::ModeFile::Survival { duration_ms, .. } if *duration_ms == 0 => {
            return Err(String::from("생존 모드의 duration_ms 는 0 보다 커야 함"));
        }
        crate::sandbox_file::ModeFile::Survival { .. } if file.zone.is_none() => {
            return Err(String::from("생존 모드는 존이 있는 레벨에만"));
        }
        _ => {}
    }
    if file.zone.is_none() && file.on_enter.is_none() {
        return Err(String::from(
            "존도 화면도 없는 레벨입니다 — zone 이나 on_enter 중 하나는 있어야 합니다",
        ));
    }
    Ok(file)
}

/// `levels/` 를 읽는다. 디스크가 우선이고, 없는 것은 내장본으로 채운다.
fn load_levels(root: &Path, warnings: &mut Vec<String>) -> BTreeMap<String, LevelFile> {
    let mut out = BTreeMap::new();
    for (id, text) in EMBEDDED_LEVELS {
        match read_level(text) {
            Ok(level) => {
                out.insert((*id).to_owned(), level);
            }
            Err(e) => warnings.push(format!("내장 레벨 '{id}': {e}")),
        }
    }
    let Ok(dir) = std::fs::read_dir(root.join(LEVEL_DIR)) else {
        return out; // 폴더가 없으면 내장본만
    };
    let mut paths: Vec<PathBuf> = dir
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(LEVEL_EXT))
        })
        .collect();
    paths.sort(); // 실행마다 같은 순서
    for path in paths {
        let Some(id) = level_id(&path) else { continue };
        match std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|t| read_level(&t))
        {
            Ok(level) => {
                out.insert(id, level);
            }
            Err(e) => warnings.push(format!("{}: {e}", path.display())),
        }
    }
    out
}

fn level_id(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    Some(name.strip_suffix(LEVEL_EXT)?.to_ascii_lowercase())
}

/// 실행 파일에 내장된 레벨인가 — 디스크 파일을 지워도 내장본으로 되살아난다 (P9).
pub(crate) fn is_builtin(id: &str) -> bool {
    EMBEDDED_LEVELS.iter().any(|(i, _)| *i == id)
}

/// 레벨 번호 → 파일 경로. 이름은 **소문자**로 고정한다 (ext4 는 대소문자를 구분한다).
pub(crate) fn level_path(id: &str) -> PathBuf {
    Path::new(LEVEL_DIR).join(format!("{}{LEVEL_EXT}", id.to_ascii_lowercase()))
}

/// 레벨을 RON 으로 — 레벨 편집기가 저장할 때 쓴다 (P8). 줄바꿈은 LF 고정.
///
/// 화면 파일처럼 **편집기가 파일을 소유한다** — 통째로 다시 쓰므로 손으로 쓴 주석은 남지 않는다
/// (머리 주석만 늘 새로 붙는다). 레벨 파일은 몇 줄뿐이라 설명은 이 머리 주석으로 충분하다.
pub(crate) fn to_ron(level: &LevelFile) -> String {
    let config = ron::ser::PrettyConfig::new()
        .new_line("\n")
        .indentor("    ")
        .struct_names(false);
    let body = ron::ser::to_string_pretty(level, config).expect("레벨 직렬화 실패");
    let header = "\
// 레벨 — 언리얼의 레벨(.umap)에 대응한다. 쓸 존 파일과 띄울 화면을 적는다.
// **에디터의 레벨 편집기가 이 파일을 다시 써낸다** (콘텐츠 브라우저 → 레벨 두 번 누르기).
//
// zone 이 없으면 UI 만 있는 레벨이다 (메인 화면). hud = 플레이 중 바탕 화면,
// on_enter = 들어갈 때 띄울 화면, pause = Esc 로 띄울 화면, loading = 여는 동안 띄울 화면
// (전부 ui/<번호>.ui.ron). loading_ms = 로딩 화면을 최소로 보여 줄 시간(ms).
// instance = 인스턴스 정책(Shared·Personal·Party — 단계 1 에서는 기록만),
// view = 플레이 시점(Quarter = 쿼터뷰·Belt = 벨트스크롤·Iso = 아이소메트릭·Side = 횡스크롤(중력), 없으면 쿼터뷰),
// requires = 들어올 수 있는 조건(이 레벨로 가는 포털이 본다, 트리거의 when 과 같은 형식).
// clear = 던전 클리어 — objectives(퀘스트 목표 형식)를 다 채우면 rewards(트리거 효과 형식)를 주고
// Cleared 조건이 참이 된다(나가는 문 포털의 requires: Some(Cleared)).
// bgm = 배경음악 파일(.ogg·.wav, 작업 디렉터리 기준 상대 경로).
// day_night = 낮과 밤(월드 시계가 흐르고 밤에는 플레이어 주변만 밝다 — 바깥 레벨에 켠다, lighting 이 있으면 그쪽이 이긴다).
// biome = 바이옴 번호(rules.ron 의 biomes — 날씨와 바이옴 스폰 규칙이 본다).
// mode = 게임 모드(Free 자유 · Raid 보스레이드 — clear 가 목표 · Survival(duration_ms, rewards) 버티기).
";
    format!("{header}{body}\n")
}

/// 프로젝트 설정의 시작 레벨만 바꾼다 — 주석은 그대로 둔다 (`startup_level:` 줄만).
pub(crate) fn patch_startup(project: &str, id: &str) -> Result<String, String> {
    let text =
        crate::ron_patch::replace_field(project, "startup_level", &crate::ron_patch::quote(id))?;
    read_project(&text)?;
    Ok(text)
}

// ─────────────────────────────────────────────────────────────────────────────
// 실행 중 상태
// ─────────────────────────────────────────────────────────────────────────────

/// 지금 열려 있는 레벨과 그 위에 뜬 화면들 — **게임 셸**.
///
/// 화면은 **스택**이다: `[0]` 이 바탕(HUD 또는 메뉴)이고 뒤로 갈수록 위에 뜬다
/// (일시정지 → 설정처럼 겹친다). 바탕은 닫히지 않는다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Shell {
    pub(crate) level: String,
    pub(crate) screens: Vec<String>,
    /// 일시정지 — 시뮬레이션 tick 을 멈춘다.
    pub(crate) paused: bool,
}

impl Shell {
    pub(crate) fn new(level: &str, base: Option<&str>) -> Self {
        Self {
            level: level.to_owned(),
            screens: base.map(|b| vec![b.to_owned()]).unwrap_or_default(),
            paused: false,
        }
    }

    /// 맨 위 화면 — 버튼을 찾는 곳이다 (아래 화면의 버튼은 가려진 것으로 본다).
    pub(crate) fn top(&self) -> Option<&str> {
        self.screens.last().map(String::as_str)
    }

    /// 바탕 위에 화면을 겹친다. 이미 맨 위면 아무것도 하지 않는다.
    pub(crate) fn push(&mut self, id: &str) {
        if self.top() != Some(id) {
            self.screens.push(id.to_owned());
        }
    }

    /// 맨 위 화면을 닫는다. **바탕은 닫히지 않는다.**
    pub(crate) fn pop(&mut self) -> bool {
        if self.screens.len() > 1 {
            self.screens.pop();
            true
        } else {
            false
        }
    }

    /// 바탕만 남았는가 — 게임 클릭을 받아도 되는 상태다.
    pub(crate) fn is_base(&self) -> bool {
        self.screens.len() <= 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_levels_and_project_are_valid() {
        let project = read_project(crate::fixture::text(PROJECT_PATH)).expect("프로젝트 설정");
        let mut ids = Vec::new();
        for (id, text) in &crate::fixture::files(LEVEL_DIR, LEVEL_EXT) {
            read_level(text).unwrap_or_else(|e| panic!("내장 레벨 '{id}': {e}"));
            ids.push((*id).to_owned());
        }
        assert!(
            ids.contains(&project.startup_level),
            "시작 레벨 '{}' 이 레벨 목록에 없다",
            project.startup_level
        );
    }

    /// 레벨이 가리키는 존 파일과 화면이 실제로 있는지 — 저장소에 들어가는 조합을 지킨다.
    #[test]
    fn levels_point_at_files_that_exist() {
        let root = crate::fixture::root();
        for (id, text) in &crate::fixture::files(LEVEL_DIR, LEVEL_EXT) {
            let level = read_level(text).unwrap();
            if let Some(zone) = &level.zone {
                assert!(
                    root.join(zone).exists(),
                    "레벨 '{id}' 의 존 파일 {zone} 이 없다"
                );
            }
            for screen in [&level.hud, &level.on_enter, &level.pause, &level.loading]
                .into_iter()
                .flatten()
            {
                assert!(
                    root.join(crate::screen::screen_path(screen)).exists(),
                    "레벨 '{id}' 의 화면 {screen} 이 없다"
                );
            }
        }
    }

    /// 저장소의 레벨 파일은 **레벨 편집기가 저장하는 모양 그대로**다 — 열어서 그냥 저장만 해도
    /// 바이트가 달라지면 diff 가 지저분해진다 (화면 파일·존 샘플과 같은 규칙).
    #[test]
    fn shipped_levels_are_already_in_editor_format() {
        for (id, text) in &crate::fixture::files(LEVEL_DIR, LEVEL_EXT) {
            let level = read_level(text).unwrap();
            assert_eq!(
                to_ron(&level),
                *text,
                "levels/{id}.level.ron 을 편집기로 저장하면 바이트가 바뀐다 — \
                 `cargo test -p world-editor -- --ignored regenerate_shipped_levels` 로 갱신하라"
            );
            assert_eq!(read_level(&to_ron(&level)).unwrap(), level, "왕복");
        }
    }

    #[test]
    #[ignore = "저장소의 레벨 파일을 덮어쓴다 — 필요할 때만 직접 실행"]
    fn regenerate_shipped_levels() {
        let root = crate::fixture::root();
        for (id, text) in &crate::fixture::files(LEVEL_DIR, LEVEL_EXT) {
            let level = read_level(text).unwrap();
            std::fs::write(root.join(level_path(id)), to_ron(&level)).unwrap();
        }
    }

    /// 시점은 적은 레벨만 바뀌고, 쿼터뷰(기본)는 파일에 적지 않는다 — 예전 레벨 파일이 그대로 읽힌다.
    #[test]
    fn the_view_is_written_only_when_it_is_not_the_quarter_view() {
        // 메인 화면 레벨 — 시점을 적지 않은 레벨.
        let text = crate::fixture::text("levels/main.level.ron");
        let mut level = read_level(text).unwrap();
        assert_eq!(level.view, ViewMode::Quarter);
        assert!(!to_ron(&level).contains("view:"));

        level.view = ViewMode::Belt;
        let out = to_ron(&level);
        assert!(out.contains("view: Belt"));
        assert_eq!(read_level(&out).unwrap().view, ViewMode::Belt);
    }

    #[test]
    fn the_startup_level_line_is_patched_in_place() {
        let out = patch_startup(EMBEDDED_PROJECT, "village").unwrap();
        assert_eq!(read_project(&out).unwrap().startup_level, "village");
        assert!(out.contains("// 프로젝트 설정"), "머리 주석이 남는다");
        assert!(
            patch_startup(EMBEDDED_PROJECT, " ").is_err(),
            "빈 이름은 거부"
        );
    }

    #[test]
    fn a_bad_level_says_why() {
        let cases = [
            ("(version: 9, name: \"x\", on_enter: Some(\"m\"))", "형식"),
            (
                "(version: 1, name: \" \", on_enter: Some(\"m\"))",
                "이름이 비어",
            ),
            ("(version: 1, name: \"x\")", "존도 화면도 없는"),
            (
                "(version: 1, name: \"x\", zone: Some(\"zones/Village.zone.ron\"))",
                "소문자",
            ),
            (
                "(version: 1, name: \"x\", zone: Some(\"zones/village.ron\"))",
                "소문자",
            ),
            (
                "(version: 1, name: \"x\", zne: Some(\"a\"))",
                "읽을 수 없음",
            ),
        ];
        for (text, want) in cases {
            let err = read_level(text).expect_err(text);
            assert!(err.contains(want), "'{err}' 에 '{want}' 가 없다");
        }
    }

    #[test]
    fn a_level_without_a_zone_is_a_ui_level() {
        let level =
            read_level("(version: 1, name: \"메뉴\", on_enter: Some(\"main_menu\"))").unwrap();
        assert_eq!(level.zone, None);
        assert_eq!(level.base_screen(), Some("main_menu"));

        let level = read_level(
            "(version: 1, name: \"마을\", zone: Some(\"zones/village.zone.ron\"), hud: Some(\"hud\"))",
        )
        .unwrap();
        assert_eq!(level.base_screen(), Some("hud"));
    }

    #[test]
    fn level_ids_come_from_file_names() {
        assert_eq!(
            level_id(Path::new("levels/village.level.ron")).as_deref(),
            Some("village")
        );
        assert_eq!(level_id(Path::new("levels/village.ron")), None);
    }

    #[test]
    fn the_screen_stack_keeps_its_base() {
        let mut shell = Shell::new("village", Some("hud"));
        assert_eq!(shell.top(), Some("hud"));
        assert!(shell.is_base());
        assert!(!shell.pop(), "바탕은 닫히지 않는다");

        shell.push("pause");
        shell.push("pause"); // 같은 화면을 두 번 겹치지 않는다
        assert_eq!(shell.screens, vec!["hud", "pause"]);
        assert!(!shell.is_base(), "겹친 창이 있으면 게임 클릭을 받지 않는다");

        shell.push("settings");
        assert_eq!(shell.top(), Some("settings"));
        assert!(shell.pop());
        assert_eq!(shell.top(), Some("pause"));
        assert!(shell.pop());
        assert!(shell.is_base());
    }

    #[test]
    fn a_zone_path_finds_its_level_on_both_systems() {
        let (levels, _) = Levels::load_in(&crate::fixture::root());
        // 윈도우 구분자·대문자여도 같은 레벨을 찾는다.
        assert_eq!(
            levels.find_by_zone(Some(Path::new("zones\\Village.zone.ron"))),
            Some("village")
        );
        assert_eq!(
            levels.find_by_zone(Some(Path::new("zones/none.zone.ron"))),
            None
        );
        assert_eq!(levels.find_by_zone(None), None);
    }

    #[test]
    fn a_level_can_name_a_loading_screen() {
        let level = read_level(
            "(version: 1, name: \"숲\", zone: Some(\"zones/forest.zone.ron\"), loading: Some(\"loading\"), loading_ms: 500)",
        )
        .unwrap();
        assert_eq!(level.loading.as_deref(), Some("loading"));
        assert_eq!(level.loading_ms, 500);
        // 로딩 화면이 없는 레벨은 두 필드를 쓰지 않는다 (옛 파일과 바이트가 같다).
        let plain =
            read_level("(version: 1, name: \"메뉴\", on_enter: Some(\"main_menu\"))").unwrap();
        let text = to_ron(&plain);
        assert!(
            !text.contains("loading: ") && !text.contains("loading_ms: "),
            "{text}"
        );
        assert!(
            read_level("(version: 1, name: \"x\", on_enter: Some(\"m\"), loading_ms: 60000)")
                .unwrap_err()
                .contains("loading_ms")
        );
        assert!(
            read_level("(version: 1, name: \"x\", on_enter: Some(\"m\"), loading: Some(\" \"))")
                .unwrap_err()
                .contains("loading")
        );
    }
}
