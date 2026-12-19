//! Nexus WorldEditor — 에디터와 게임 실행 파일이 함께 쓰는 라이브러리.
//!
//! 실행 파일은 둘이다 (T7): `world-editor`([`run_editor`]) · `nexus-game`([`run_game`]).
//! 게임은 같은 플레이 경로를 에디터 UI 없이 돌린다 — 메뉴·패널·편집 단축키가 없고 시작 레벨부터 연다.
//!
//! 현재 단계: S7-1 플레이 모드 (F5) — 편집 중인 씬을 그 자리에서 시뮬레이션으로 돌린다.
//! 편집 기능 (M5):
//!   - 왼쪽 클릭 선택 / Shift+클릭 추가·해제 / 끌어서 이동 / Ctrl+드래그 그리드 스냅
//!   - 빈 곳 드래그 박스 선택, 방향 화살표 + 회전 핸들(Ctrl 15°), 마커 추가 / Delete 삭제
//!   - 존 경계: 변·모서리 핸들을 끌어 크기 조절
//!   - 언두/리두 (Ctrl+Z / Ctrl+Y · Ctrl+Shift+Z), Esc 선택 해제
//!   - 인스펙터: 위치·방향·경계 값 편집 (나머지 필드는 패널 명세 대기)
//!   - 가운데·오른쪽 드래그 팬, 휠 줌, Home 존 전체, F 선택 항목 보기, F12 스크린샷
//!
//! 단위는 미터(m), 방향은 라디안 — `nexus_core::units`.
//!
//! 화면에 보이는 배치는 NexusEngine `Server.cpp` 의 기본 존 설정을 옮겨온 것이다.
//! 존 파일(`zones/*.zone.ron`)로 저장·로드한다 (S7-2). 서버 `ZoneConfig` 내보내기는 단계 2.

mod actor_editor;
mod appearance;
mod asset_drive;
mod asset_ops;
mod backdrop;
mod class_file;
mod content;
mod day_night;
mod economy;
mod edit;
#[cfg(test)]
mod fixture;
mod fx;
mod game_data;
mod grid;
pub mod icon_art;
mod launcher;
mod level;
mod level_editor;
mod map_piece;
mod models;
mod palette;
mod play;
mod project;
mod quest_designer;
mod quest_file;
mod ramp_tint;
mod ron_patch;
mod rules_editor;
mod sandbox_file;
mod save_file;
mod scene;
mod screen;
mod screen_editor;
mod screenshot;
mod script;
mod script_editor;
mod sheet_viewer;
mod skill_file;
mod sound;
mod sprites;
mod stat_designer;
mod storyboard;
mod table_editor;
mod terrain;
mod tiles;
mod trade_file;
mod trash;
mod trigger_editor;
mod trigger_file;
mod ui;
mod ui_script;
mod ui_skin;
mod worldgen;
mod zone_file;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use nexus_core::{Camera2d, Entity, Vec2, units};
use nexus_platform::{App, Input, WindowConfig, WindowEvent, WindowTarget};
use nexus_render::{
    DEPTH_LAYER, DrawLayer, FrameStatus, RenderCommand, RenderError, Renderer, TextureId, UvRect,
};
use nexus_render_wgpu::{TextureCarry, UiFrame, WgpuRenderer};
use nexus_sim::ClassId;

use edit::{Editing, PointerInput, Tool};
use game_data::GameData;
use level::{Levels, Shell};
use models::ModelLibrary;
use play::{PlayOptions, PlaySession};
use scene::{Handle, Pick, Scene, Target};
use screen::{Screens, Values};
use screen_editor::ScreenEditor;
use script::{Anchor, Button, Script, Step};
use sprites::{SpriteLibrary, SpriteSources};
use terrain::Terrain;
use ui::{EditorUi, FrameStats, Notice, UiActions, UiModel};

// 색은 모두 sRGB. 렌더러가 선형으로 변환한다.
const CLEAR_COLOR: [f32; 4] = [0.05, 0.06, 0.08, 1.0];
pub(crate) const ZONE_BOUNDS_COLOR: [f32; 4] = [0.35, 0.60, 0.95, 0.9];
const SELECT_COLOR: [f32; 4] = [1.0, 0.82, 0.25, 1.0];
const HOVER_COLOR: [f32; 4] = [1.0, 1.0, 1.0, 0.55];
const HANDLE_FILL: [f32; 4] = [0.95, 0.97, 1.0, 1.0];
const HANDLE_BORDER: [f32; 4] = [0.05, 0.06, 0.08, 1.0];
/// 마커 안쪽 화살표 — 마커 색 위에서 보이는 어두운 색.
const ARROW_INNER: [f32; 4] = [0.08, 0.09, 0.12, 0.9];
/// 박스 선택 채움. 블렌딩이 선형 공간이라 어두운 배경에서는 알파가 훨씬 진하게 보인다
/// (0.04 → sRGB 약 0.23, 스크린샷으로 확인). 그래서 아주 낮게 둔다.
const BOX_FILL: [f32; 4] = [1.0, 0.82, 0.25, 0.012];

// 겹침 순서 — **월드 Z 가 아니라 깊이 편향**이다. 클수록 앞에 그려진다.
//
// 이것들은 전부 지면에 깔리는 표시이므로 월드 Z 는 0 이다. 월드 Z 로 순서를 주면
// 쿼터뷰에서 화면 세로 위치가 밀려 선택 테두리가 마커에서 떨어져 나간다.
/// 지형 그림 — 지면 층 맨 아래. 규칙 색(`BIAS_TILE`)이 이 위에 얹힌다.
/// 플레이 중 띄우는 HUD 화면 번호 — 레벨마다 고를 수 있게 되기 전의 기본값이다.
const HUD_SCREEN: &str = "hud";
/// NPC 창 화면 (R4b) — 말을 걸면 띄운다. 위젯 편집기로 디자인한다 (`ui/npc.ui.ron`).
const NPC_SCREEN: &str = "npc";
/// 제작 창 — NPC 창에서 제작을 고르면 그 위에 뜬다. 없는 작업 폴더면 NPC 창의 목록 쪽으로 만든다.
const CRAFT_SCREEN: &str = "craft";
/// 캐릭터 창 (T2) — 스탯·장비·가방·스킬·퀘스트.
const CHARACTER_SCREEN: &str = "character";
/// 스킬창 (K) · 특성창 (T).
const SKILLS_SCREEN: &str = "skills";
const TRAITS_SCREEN: &str = "traits";
/// 캐릭터 만들기 화면 (C3) — `Customize` 버튼이 띄운다.
const CUSTOMIZE_SCREEN: &str = "customize";

const BIAS_ART: f32 = 0.25 * DEPTH_LAYER;
/// 타일 — 지면 층에서 그리드 바로 위.
const BIAS_TILE: f32 = 0.5 * DEPTH_LAYER;
const BIAS_ZONE: f32 = 1.0 * DEPTH_LAYER;
const BIAS_MARKER: f32 = 2.0 * DEPTH_LAYER;
/// 마커 스프라이트. 발밑 지면 표시 바로 위에 선다 — 빌보드는 발밑과 깊이가 같아
/// 편향 없이는 지면 표시와 z-파이팅이 난다.
const BIAS_SPRITE: f32 = 3.0 * DEPTH_LAYER;
/// 정적 오브젝트(건물). 캐릭터와 같은 층이라 **깊이(발밑 Y)로 앞뒤가 정해진다** —
/// 편향은 지면 표시와 겹치지 않을 만큼만 준다.
const BIAS_PROP: f32 = 3.0 * DEPTH_LAYER;
const BIAS_ARROW: f32 = 4.0 * DEPTH_LAYER;
const BIAS_HOVER: f32 = 5.0 * DEPTH_LAYER;
const BIAS_SELECT: f32 = 6.0 * DEPTH_LAYER;
const BIAS_HANDLE: f32 = 7.0 * DEPTH_LAYER;
const BIAS_BOX: f32 = 9.0 * DEPTH_LAYER;

/// 가는 선의 최소 굵기 (픽셀). 1px 쿼드는 픽셀 경계에 걸리면 어떤 픽셀 중심도 덮지 못해
/// 통째로 사라진다 (그리드 선 위에 놓인 박스 테두리에서 확인).
const THIN_LINE_PX: f32 = 1.5;

/// 시작 시 미리 선택할 대상 (쉼표 구분 이름). 스크린샷으로 선택 표시를 검증할 때 쓴다.
const ENV_SELECT: &str = "NEXUS_SELECT";

/// 카메라 pitch 를 도(°) 단위로 지정한다. 90 = 탑다운, 45 = 쿼터뷰(기본).
const ENV_PITCH: &str = "NEXUS_PITCH";
/// 카메라 yaw (도). 45 = 아이소메트릭. 기본 0.
const ENV_YAW: &str = "NEXUS_YAW";

/// 고정 줌 배율 (화면 px / 월드 m). 설정하면 자유 줌 대신 이 배율로 고정된다 — 게임 모드 확인용.
const ENV_PIXELS_PER_METER: &str = "NEXUS_PIXELS_PER_METER";

/// 다 캐서 시든 채집물의 색 — 거무스름하게 바래 다시 자랄 때까지 캘 수 없음을 보인다.
const WITHERED_TINT: [f32; 4] = [0.42, 0.36, 0.30, 1.0];

/// 플레이 줌 단계 (px/m) — 휠 · +/- 키가 이 사이를 오간다. 32 가 그림의 원래 배율(1:1)이고,
/// 16·64 는 정수배라 도트가 또렷하다. 24·48 은 3D 장면을 보기 좋게 끼운 중간 단계(도트 그림은 조금 거칠다).
const PLAY_ZOOM_STEPS: [f32; 5] = [16.0, 24.0, 32.0, 48.0, 64.0];
/// 처음 단계 — 32 px/m.
const PLAY_ZOOM_DEFAULT: usize = 2;

/// 시작할 때 열 존 파일 경로.
const ENV_ZONE: &str = "NEXUS_ZONE";

/// 카메라 시점 맞추기 요청.
///
/// 즉시 실행하지 않고 **UI 가 이번 프레임의 뷰포트를 확정한 뒤** 실행한다. 시작 직후에는
/// 뷰포트가 창 전체 크기였다가 패널이 자리 잡으며 좁아지므로, 그 전에 계산하면
/// 가로세로비가 어긋나 대상이 화면 밖으로 잘린다 (스크린샷으로 확인한 버그).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ViewRequest {
    /// 존 전체 (Home)
    Zone,
    /// 선택 항목, 없으면 모든 마커 (F)
    Selection,
}

/// 게임을 실행한다 (T7).
pub fn run_game() -> Result<(), Box<dyn std::error::Error>> {
    // 게임은 브라우저 없이 — 프로젝트를 못 찾으면 이유를 알리고 끝낸다.
    let dir = project::enter(&project::for_game()?)?;
    let config = WindowConfig {
        title: project::name_of(&dir),
        icon: Some((icon_art::rgba(icon_art::IconKind::Game, 64), 64)),
        ..WindowConfig::default()
    };
    let editor = Editor {
        game: true,
        game_start_pending: true,
        hide_panels: true,
        ..Editor::default()
    };
    nexus_platform::run(config, editor)?;
    Ok(())
}

/// 에디터를 실행한다.
pub fn run_editor() -> Result<(), Box<dyn std::error::Error>> {
    let mut config = WindowConfig {
        icon: Some((icon_art::rgba(icon_art::IconKind::Editor, 64), 64)),
        ..WindowConfig::default()
    };
    let mut editor = Editor::default();

    // 지정된 프로젝트(인자·환경변수·작업 디렉터리)를 열고, 없거나 못 열면 프로젝트 브라우저로.
    let opened = project::for_editor().and_then(|dir| dir.map(|d| project::enter(&d)).transpose());
    match opened {
        Ok(Some(dir)) => {
            println!("프로젝트 — {}", dir.display());
            config.title = format!("{} — {}", config.title, project::name_of(&dir));
        }
        Ok(None) => editor.launcher = Some(launcher::Launcher::new(None)),
        Err(e) => {
            eprintln!("{e}");
            editor.launcher = Some(launcher::Launcher::new(Some(e)));
        }
    }

    println!(
        "WorldEditor 시작 — {}x{}, 시뮬레이션 {}Hz",
        config.width, config.height, config.sim_hz
    );
    println!(
        "조작: 왼쪽 = 선택/이동/박스 (Shift 추가, Ctrl 스냅) | ◆ = 회전 | Delete = 삭제 \
         | 가운데·오른쪽 드래그 = 팬 | 휠 = 줌 \
         | Ctrl+Z/Y = 실행 취소/다시 | Esc = 선택 해제 | Home | F5 = 플레이 | F12"
    );

    nexus_platform::run(config, editor)?;

    println!("WorldEditor 종료");
    Ok(())
}

/// 새 게임의 진영·종족 고르기 — 종족 고르기 화면(`ui/race_select`)의 목록 두 개가 채운다.
/// 진영을 바꾸면 그 진영에 설 수 없는 종족은 풀린다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Creation {
    faction: Option<u32>,
    race: Option<u32>,
}

/// 로딩 화면을 띄워 두고 기다리는 레벨.
#[derive(Debug)]
struct PendingLevel {
    id: String,
    /// 로딩 화면이 떠 있던 시간 (시뮬레이션 시계).
    elapsed: Duration,
    /// 레벨 파일의 `loading_ms`.
    min: Duration,
    /// 로딩 화면을 그린 프레임 수.
    frames: u32,
}

#[derive(Debug)]
struct Editor {
    renderer: Option<WgpuRenderer>,
    ui: Option<EditorUi>,
    target: Option<WindowTarget>,
    /// 건너뛴 프레임에서 적용하지 못한 UI 텍스처 변경분.
    texture_carry: TextureCarry,

    scene: Scene,
    /// 씬이 WorldCanvas 맵 조각을 가리키면 그 칸 그림 (`map_piece`). 프레임마다 씬과 맞춘다.
    map_art: map_piece::MapArtSlot,
    editing: Editing,
    camera: Camera2d,
    /// 포인터 아래의 대상 — 직전 프레임 기준.
    hover: Option<Pick>,
    /// 다음 뷰포트 확정 후 실행할 시점 맞추기.
    pending_view: Option<ViewRequest>,
    /// 스크립트가 누르고 있는 횡스크롤 키 `(걷기, 사다리)` — `key` 단계가 바꾼다.
    script_keys: (i8, i8),
    /// 스크립트의 `jump` — 다음 프레임에 한 번.
    script_jump: bool,
    /// 프레임마다 재사용하는 명령 버퍼 — 매 프레임 할당을 피한다.
    commands: Vec<RenderCommand>,
    /// 마커 스프라이트 시트. 렌더러 초기화 후에 올라간다.
    sprites: Option<SpriteLibrary>,
    /// 3D 모델 — 시점마다 시트 대신 그리는 것 (`models.rs`). 렌더러 초기화 후에 올라간다.
    models: ModelLibrary,
    /// 발밑 둥근 그림자 그림 (흰 원, 가장자리로 갈수록 투명) — 처음 쓸 때 만든다.
    shadow_texture: Option<nexus_render::TextureId>,
    /// 이번 프레임 관절 묶음 — 스킨 모델의 자세. `commands` 와 함께 렌더러로 간다.
    joints: Vec<nexus_core::Mat4>,
    /// 지형 그림(타일 아트·건물). 렌더러 초기화 후에 올라간다. 실패하면 비어 있다.
    terrain: Terrain,
    /// 화면(UI) — 테마와 화면 파일들 (P5·P7). 렌더러 초기화 후에 올라간다.
    screens: Screens,
    /// HUD 인벤토리 창을 보여 준다 (I).
    show_items: bool,
    /// 에디터 패널을 숨긴다 (F9) — HUD 만으로 플레이되는지 확인하는 용도.
    hide_panels: bool,
    /// 소리 (T8).
    sounds: sound::Sounds,
    /// 게임 실행 파일인가 (T7).
    game: bool,
    /// 시작 레벨을 아직 열지 않았다 — 데이터가 다 읽힌 뒤 첫 tick 에 연다.
    game_start_pending: bool,
    /// 위젯 편집기 (P7) — 화면의 위젯 트리를 고친다.
    screen_editor: ScreenEditor,
    /// 레벨 목록과 프로젝트 설정 (P7) — 언리얼의 레벨 관리에 대응한다.
    levels: Levels,
    /// 게임 셸 — 열린 레벨과 화면 스택. `None` 이면 에디터 편집 중이다.
    shell: Option<Shell>,
    /// 로딩 화면을 띄워 두고 열기를 기다리는 레벨 (레벨 파일의 `loading`).
    pending_level: Option<PendingLevel>,
    /// 화면 버튼 상태 — 마우스가 올라간 것 / 누르고 있는 것.
    ui_hover: Option<String>,
    /// 화면 목록마다 휠로 내린 줄 수와, 그 값을 처음으로 되돌릴 기준(NPC 창의 쪽 — 쪽이 바뀌면 맨 위로).
    list_scroll: Vec<(screen::ListSource, usize)>,
    /// 지금 떠 있는 화면과 처음 뜬 시각 — 전환 효과 (UI 7단계).
    screen_opened: Vec<(String, std::time::Instant)>,
    list_scroll_page: String,
    ui_press: Option<String>,
    /// NPC 창 화면을 띄워 두었다 (R4b) — 사람이 닫은 것과 거래가 끝난 것을 가린다.
    npc_shown: bool,
    /// 제작 창을 띄웠다 — NPC 창에서 제작을 고르면 그 위에 뜬다.
    craft_shown: bool,
    /// 지난 프레임의 화면 스택 `(레벨, 화면들)` — 새로 뜬 화면의 `on_open` 을 부르려고.
    open_screens: (String, Vec<String>),
    /// 지금 쓰는 저장 칸 (1부터, 플레이 메뉴에서 바꾼다).
    save_slot: u8,
    /// 이어 할지 묻는 중이면 그 칸의 요약 — 창이 뜬다.
    continue_prompt: Option<String>,
    /// 새 게임 버튼이 고른 직업 (R2) — 다음 플레이 시작이 꺼내 쓴다.
    new_game: Option<ClassId>,
    /// 캐릭터 만들기에서 고른 외형 (C3) — 새 게임과 함께 다음 플레이 시작이 꺼내 쓴다.
    new_look: Option<appearance::Appearance>,
    /// 새 게임의 진영·종족 고르기 — 종족 고르기 화면이 채우고 다음 새 게임 시작이 꺼내 쓴다.
    creation: Creation,
    /// 캐릭터 만들기 창의 상태 (C3) — `(고르는 중인 외형, 직업, 시작할 레벨)`.
    making: Option<(appearance::Creator, ClassId, String)>,
    /// 다른 레벨로 떠나는 텔레포트의 도착지 `(존 파일, 위치)` (R4-2) — 다음 저장이 꺼내 쓴다.
    arrival: Option<(String, Vec2)>,
    /// 에디터가 보는 게임 데이터 — **액터 타입 목록**(인스펙터)과 마커 그림에 쓴다.
    ///
    /// 플레이는 시작할 때 자기 것을 새로 읽는다. 이쪽도 그때 함께 갱신해 에디터와 플레이가
    /// 같은 데이터를 본다. 못 읽으면 `None` — 마커는 종류 기본값으로 그려진다.
    data: Option<GameData>,
    /// 고정 줌 배율 (px/m). `Some` 이면 매 프레임 이 배율로 잠그고 픽셀 격자에 스냅한다.
    ///
    /// 게임 모드의 동작을 에디터에서 확인하기 위한 것이다 — S7 에서 플레이 모드의 기본이 된다.
    fixed_zoom: Option<f32>,
    /// 플레이 줌 단계 — [`PLAY_ZOOM_STEPS`] 의 색인 (휠 · +/- 키). 플레이를 새로 켜도 유지한다.
    play_zoom: usize,
    /// 휠 노치가 한 단계에 못 미친 나머지 — 터치패드의 잘게 나뉜 스크롤을 모은다.
    play_zoom_carry: f32,
    /// 진행 중인 플레이 (F5). 있으면 편집 대신 시뮬레이션을 보여 주고 조작한다.
    play: Option<PlaySession>,
    /// 버튼이 부르는 UI 스크립트 (P17) — 컴파일·상태 캐시.
    ui_scripts: ui_script::UiScripts,
    /// 열어 둔 존 파일. 새 씬이면 `None` — 저장할 때 경로를 묻는다.
    zone_path: Option<PathBuf>,
    /// 마지막으로 저장·연 시점의 편집 상태 번호 (`History::state_id`). 다르면 저장 안 됨.
    saved_state: u64,
    /// 상태 바에 띄울 마지막 알림 (저장·열기·플레이 실패 이유 등).
    notice: Option<Notice>,

    // ── 통계 ─────────────────────────────────────────────────────────────
    ticks: u64,
    last_frame: Option<Instant>,
    fps: f32,

    // ── 스크린샷 ─────────────────────────────────────────────────────────
    frame_index: u64,
    auto_shot: Option<screenshot::AutoPlan>,
    manual_shot_requested: bool,
    /// 캡처를 요청해 두고 결과를 기다리는 중인 저장 경로. `true` 면 저장 후 종료.
    pending_shot: Option<(PathBuf, bool)>,
    exit_requested: bool,

    // ── 자동 검증 ────────────────────────────────────────────────────────
    /// `NEXUS_SCRIPT` — 있으면 실제 포인터 대신 쓴다.
    script: Option<Script>,
    /// 스크립트 포인터의 현재 위치 (월드).
    script_cursor: Option<Vec2>,
    /// 스크립트가 누르고 있는 수식 키 (Shift, Ctrl) — 다음 포인터 단계까지 유지된다.
    script_mods: (bool, bool),

    // ── 프로젝트 ─────────────────────────────────────────────────────────
    /// 프로젝트를 아직 열지 않았으면 프로젝트 브라우저 — 이 동안은 데이터를 읽지 않고 브라우저만 그린다.
    launcher: Option<launcher::Launcher>,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            renderer: None,
            ui: None,
            target: None,
            texture_carry: TextureCarry::default(),
            scene: Scene::empty(),
            map_art: map_piece::MapArtSlot::default(),
            editing: Editing::default(),
            camera: Camera2d::default(),
            hover: None,
            pending_view: None,
            script_keys: (0, 0),
            script_jump: false,
            commands: Vec::new(),
            sprites: None,
            models: ModelLibrary::default(),
            shadow_texture: None,
            joints: Vec::new(),
            terrain: Terrain::default(),
            screens: Screens::default(),
            show_items: false,
            hide_panels: false,
            sounds: sound::Sounds::default(),
            game: false,
            game_start_pending: false,
            screen_editor: ScreenEditor::default(),
            levels: Levels::default(),
            shell: None,
            pending_level: None,
            ui_hover: None,
            list_scroll: Vec::new(),
            screen_opened: Vec::new(),
            list_scroll_page: String::new(),
            ui_press: None,
            npc_shown: false,
            craft_shown: false,
            open_screens: (String::new(), Vec::new()),
            save_slot: 1,
            continue_prompt: None,
            new_game: None,
            new_look: None,
            creation: Creation::default(),
            making: None,
            arrival: None,
            data: None,
            fixed_zoom: None,
            play_zoom: PLAY_ZOOM_DEFAULT,
            play_zoom_carry: 0.0,
            play: None,
            ui_scripts: ui_script::UiScripts::default(),
            zone_path: None,
            saved_state: 0,
            notice: None,
            ticks: 0,
            last_frame: None,
            fps: 0.0,
            frame_index: 0,
            auto_shot: None,
            manual_shot_requested: false,
            pending_shot: None,
            exit_requested: false,
            launcher: None,
            script: None,
            script_cursor: None,
            script_mods: (false, false),
        }
    }
}

impl Editor {
    /// 존 전체가 보이도록 (Home).
    fn reset_view(&mut self) {
        let zone = self.scene.zone;
        self.frame_rect(zone.min, zone.max);
    }

    /// 열려 있는 존을 쓰는 레벨의 시점. 레벨에 묶이지 않은 존이면 쿼터뷰.
    fn scene_view(&self) -> level::ViewMode {
        self.levels
            .find_by_zone(self.zone_path.as_deref())
            .map(|id| self.levels.view_of(id))
            .unwrap_or_default()
    }

    /// 선택 항목이 보이도록 (F). 선택이 없으면 모든 마커를 담는다.
    ///
    /// 미터 단위에서는 존(수 km)과 스폰 간격(수 m)의 차이가 커서, 존 전체 화면에서는
    /// 스폰들이 한 점에 모여 보인다. 편집하려면 이 기능으로 다가가야 한다.
    fn frame_selection(&mut self) {
        let targets: Vec<Target> = if self.editing.selection().is_empty() {
            self.scene
                .items
                .iter()
                .map(|i| Target::Item(i.entity))
                .collect()
        } else {
            self.editing.selection().to_vec()
        };

        let mut bounds: Option<(Vec2, Vec2)> = None;
        let mut include = |min: Vec2, max: Vec2| {
            bounds = Some(match bounds {
                Some((a, b)) => (a.min(min), b.max(max)),
                None => (min, max),
            });
        };
        for target in targets {
            match target {
                Target::Zone => include(self.scene.zone.min, self.scene.zone.max),
                Target::Item(e) => {
                    if let Some(item) = self.scene.item(e) {
                        let half = Vec2::splat(item.size * 0.5);
                        include(item.pos - half, item.pos + half);
                    }
                }
            }
        }
        if let Some((min, max)) = bounds {
            self.frame_rect(min, max);
        }
    }

    /// 사각형이 뷰포트에 여유 있게 들어오도록 카메라를 맞춘다.
    fn frame_rect(&mut self, min: Vec2, max: Vec2) {
        /// 너무 작은 대상(마커 하나)을 잡았을 때도 주변이 보이도록 하는 최소 시야 (m).
        const MIN_FRAME_HEIGHT: f32 = 20.0;
        /// 가장자리 여유.
        const MARGIN: f32 = 1.2;

        // 지면 사각형을 화면 축에 투영한 크기 — 돌아간 카메라(아이소)에서는 마름모가 되고,
        // 세로는 `sin(pitch)` 만큼 눌린다.
        let size = max - min;
        let (right, up) = self.camera.ground_axes();
        let wide = size.x * right.x.abs() + size.y * right.y.abs();
        let tall = (size.x * up.x.abs() + size.y * up.y.abs()) * self.camera.clamped_pitch().sin();
        let height = tall.max(wide / self.camera.aspect()) * MARGIN;
        self.camera.center = (min + max) * 0.5;
        self.camera.view_height = height
            .max(MIN_FRAME_HEIGHT)
            .clamp(Camera2d::MIN_VIEW_HEIGHT, Camera2d::MAX_VIEW_HEIGHT);
    }

    /// `NEXUS_SELECT` 로 지정된 대상을 미리 선택하고 그쪽으로 시점을 맞춘다.
    fn apply_env_selection(&mut self) {
        let Ok(list) = std::env::var(ENV_SELECT) else {
            return;
        };
        for name in list.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            match self.scene.find_by_label(name) {
                Some(target) => self.editing.select(target, true),
                None => eprintln!("{ENV_SELECT}: '{name}' 를 찾지 못함"),
            }
        }
        if !self.editing.selection().is_empty() {
            self.pending_view = Some(ViewRequest::Selection);
        }
    }

    /// `NEXUS_PITCH` / `NEXUS_YAW` / `NEXUS_PIXELS_PER_METER` 를 반영한다.
    fn apply_env_camera(&mut self) {
        if let Ok(v) = std::env::var(ENV_PITCH) {
            match v.parse::<f32>() {
                Ok(deg) => self.camera.pitch = deg.to_radians(),
                Err(_) => eprintln!("{ENV_PITCH}: '{v}' 는 숫자가 아님"),
            }
        }
        if let Ok(v) = std::env::var(ENV_YAW) {
            match v.parse::<f32>() {
                Ok(deg) => self.camera.yaw = deg.to_radians(),
                Err(_) => eprintln!("{ENV_YAW}: '{v}' 는 숫자가 아님"),
            }
        }
        if let Ok(v) = std::env::var(ENV_PIXELS_PER_METER) {
            match v.parse::<f32>() {
                Ok(ppm) => self.fixed_zoom = Some(ppm),
                Err(_) => eprintln!("{ENV_PIXELS_PER_METER}: '{v}' 는 숫자가 아님"),
            }
        }
    }

    fn update_fps(&mut self) {
        let now = Instant::now();
        if let Some(prev) = self.last_frame.replace(now) {
            let dt = (now - prev).as_secs_f32();
            if dt > 0.0 {
                // 지수 평균 — 숫자가 매 프레임 튀지 않게
                let instant = 1.0 / dt;
                self.fps = if self.fps == 0.0 {
                    instant
                } else {
                    self.fps * 0.9 + instant * 0.1
                };
            }
        }
    }

    /// UI 를 한 프레임 실행한다. 결과 액션은 [`Self::apply_actions`] 로 반영한다.
    fn run_ui(&mut self) -> Option<(UiFrame, UiActions)> {
        let elevated = self
            .play
            .as_ref()
            .map_or_else(|| self.scene_view(), PlaySession::view)
            .elevated();
        let (Some(ui), Some(target)) = (self.ui.as_mut(), self.target.as_ref()) else {
            return None;
        };

        let history = self.editing.history();
        let dirty = history.state_id() != self.saved_state;
        let mut model = UiModel {
            camera: &mut self.camera,
            scene: &self.scene,
            selection: self.editing.selection(),
            hover: self.hover,
            undo_label: history.undo_label(),
            redo_label: history.redo_label(),
            tool: self.editing.tool(),
            brush: self.editing.brush(),
            actor_catalog: self
                .data
                .as_ref()
                .map(GameData::actor_catalog)
                .unwrap_or_default(),
            faction_names: self
                .data
                .as_ref()
                .map(GameData::faction_list)
                .unwrap_or_default(),
            actor_defaults: scene::ItemKind::ALL.map(|kind| {
                self.data
                    .as_ref()
                    .map_or(scene::ActorId::DEFAULT, |d| d.default_actor(kind))
            }),
            actor_scripts: self.data.as_ref().map_or_else(Vec::new, |d| {
                d.actor_catalog()
                    .into_iter()
                    .filter_map(|(id, name, _)| {
                        let path = d.actor_script(id)?;
                        Some((path.to_owned(), format!("{name} (#{})", id.raw())))
                    })
                    .collect()
            }),
            art_brush: self.editing.art_brush(),
            art_layer: self.editing.art_layer(),
            brush_shape: self.editing.brush_shape(),
            brush_radius: self.editing.brush_radius(),
            eyedropper: self.editing.eyedropper(),
            art_palette: self.terrain.list(),
            play: self.play.as_ref(),
            elevated,
            hide_panels: self.hide_panels,
            game: self.game,
            levels: self.levels.list(),
            startup_level: self.levels.startup().to_owned(),
            level: self.shell.as_ref().map(|s| s.level.clone()),
            screens: &self.screens,
            screen_editor: &mut self.screen_editor,
            zone_path: self.zone_path.as_deref(),
            dirty,
            notice: self.notice.as_ref(),
            save_slot: self.save_slot,
            continue_prompt: self.continue_prompt.as_deref(),
            stats: FrameStats {
                fps: self.fps,
                quads: self
                    .renderer
                    .as_ref()
                    .map_or(0, WgpuRenderer::last_quad_count),
                ticks: self.ticks,
            },
        };

        let (mut frame, actions) = ui.run(target, &mut model);
        self.texture_carry.apply_to(&mut frame);
        Some((frame, actions))
    }

    /// 사용자에게 알릴 일 — 콘솔에 찍고 상태 바에도 남긴다. 창만 보는 사람도 실패 이유를 알 수 있게.
    fn notify(&mut self, message: String, error: bool) {
        if error {
            eprintln!("{message}");
        } else {
            println!("{message}");
        }
        self.notice = Some(Notice { message, error });
    }

    /// 존 파일로 저장한다. 성공하면 그 경로가 "열어 둔 파일" 이 되고 저장 안 됨 표시가 풀린다.
    ///
    /// 플레이 중에도 저장할 수 있다 — 저장하는 것은 편집 중인 씬이지 플레이 결과가 아니다.
    fn save_zone(&mut self, path: PathBuf) {
        match zone_file::save(&self.scene, &path) {
            Ok(()) => {
                self.notify(format!("존 저장 — {}", path.display()), false);
                self.saved_state = self.editing.history().state_id();
                self.zone_path = Some(path);
            }
            Err(e) => self.notify(format!("존 저장 실패: {e}"), true),
        }
    }

    /// 존 파일을 연다. 실패하면 지금 씬을 그대로 둔다.
    ///
    /// 여는 것은 편집이 아니라 **언두 기록을 비운다** — 다른 파일의 편집을 되돌리면 안 된다.
    /// 도구·붓은 유지한다.
    fn open_zone(&mut self, path: PathBuf) {
        let scene = match zone_file::load(&path) {
            Ok(scene) => scene,
            Err(e) => {
                self.notify(format!("존 열기 실패: {e}"), true);
                return;
            }
        };
        if self.play.is_some() {
            self.toggle_play();
        }
        let from_map = scene.map.as_ref().map_or_else(String::new, |m| {
            format!(" · 칸은 맵 조각 {} 에서 (칸 칠하기 꺼짐)", m.path)
        });
        self.notify(
            format!(
                "존 열기 — {} (마커 {}개){from_map}",
                path.display(),
                scene.items.len()
            ),
            false,
        );
        let (tool, brush) = (self.editing.tool(), self.editing.brush());
        self.editing = Editing::default();
        self.editing.set_tool(tool);
        self.editing.set_brush(brush);
        self.saved_state = self.editing.history().state_id();
        self.scene = scene;
        self.zone_path = Some(path);
        self.hover = None;
        // 횡스크롤 존은 단면을 정면에서 본다 — 쿼터뷰로 열면 위아래가 눌려 배치가 어렵다.
        if self.scene_view().platformer() {
            level::ViewMode::Side.apply(&mut self.camera);
        }
        // 선택이 없으면 모든 마커가 보이도록 맞춘다.
        self.pending_view = Some(ViewRequest::Selection);
    }

    /// 마커가 실제로 쓸 액터 타입과 그 타입이 **명시한** 색(없으면 `NO_TINT`).
    /// 데이터를 못 읽었으면 종류 기본 타입으로.
    fn actor_look_of(&self, item: &scene::Item) -> (scene::ActorId, [f32; 4]) {
        let Some(data) = &self.data else {
            return (scene::ActorId::DEFAULT, sprites::NO_TINT);
        };
        let actor = data.resolve_actor(item.actor, item.kind);
        let tint = data
            .actor_look(actor)
            .map_or(sprites::NO_TINT, game_data::ActorLook::tint);
        (actor, tint)
    }

    /// 열어 둔 존 파일 이름 (`zones/village.zone.ron`). 새 씬이면 빈 문자열.
    fn zone_name(&self) -> String {
        self.zone_path
            .as_ref()
            .map(|p| p.display().to_string().replace('\\', "/"))
            .unwrap_or_default()
    }

    /// 고른 플레이어 스폰 마커 — 여기서 시작한다 (P3-1). 하나만 골랐을 때만.
    fn selected_player_spawn(&self) -> Option<Entity> {
        match self.editing.selection() {
            [Target::Item(e)] => self
                .scene
                .item(*e)
                .filter(|i| i.kind == scene::ItemKind::PlayerSpawn)
                .map(|i| i.entity),
            _ => None,
        }
    }

    /// 진행 상황을 저장한다 (P3-4 — 수동 저장과 정상 종료).
    /// 다른 레벨로 가는 텔레포트 (R4-2). 그 레벨의 존과 도착 위치를 맡겨 두고 레벨을 연다 —
    /// 레벨을 열며 도는 정상 종료 저장이 **도착지로** 저장하고(`save_game`), 새 레벨이 그 저장으로 이어 한다.
    fn travel_to(&mut self, level: &str, pos: Vec2) {
        let Some(zone) = self.levels.level(level).and_then(|l| l.zone.clone()) else {
            self.notify(
                format!("'{level}' 레벨이 없거나 존이 없어 갈 수 없습니다"),
                true,
            );
            return;
        };
        self.arrival = Some((zone, pos));
        self.open_level(level);
    }

    /// 진행 상황을 저장한다. `explicit` = 플레이어가 저장 기능을 실행했다(저장 버튼·스크립트 `savegame`).
    ///
    /// **생성 월드 레벨은 명시적으로 저장할 때만** 저장한다 — 테스트 단계라 정지·종료·레벨 이동이 저장을 덮어쓰지 않게
    /// (프로젝트 단위 관리·저장 시스템은 나중에 엔진에서 다시 설계한다).
    fn save_game(&mut self, session: &PlaySession, explicit: bool) {
        if session.is_generated() && !explicit {
            self.notify(
                String::from("생성 월드 — 저장하지 않았습니다 (저장 기능을 실행할 때만 저장)"),
                false,
            );
            return;
        }
        let mut data = session.save_data(self.zone_name());
        // 다른 레벨로 떠나는 중이면 도착지로 저장한다 (R4-2).
        if let Some((zone, pos)) = self.arrival.take() {
            data.zone = zone;
            data.pos = Some(pos);
        }
        let path = save_file::slot_path(self.save_slot);
        match save_file::save(&path, &data) {
            Ok(()) => self.notify(
                format!("저장 — 레벨 {} ({}번 칸)", data.level, self.save_slot),
                false,
            ),
            Err(e) => self.notify(format!("저장하지 못했습니다 — {e}"), true),
        }
    }

    /// 플레이 시작 / 정지. 시작하면 씬을 복사해 시뮬레이션을 만들고, 정지하면 버린다 —
    /// 씬과 언두 기록은 건드리지 않는다.
    fn toggle_play(&mut self) {
        if self.play.is_some() || self.shell.is_some() {
            self.stop_play();
        } else {
            self.start_play(SaveChoice::Ask);
            // F5 — 이 존이 속한 레벨의 음악.
            let level = self
                .levels
                .find_by_zone(self.zone_path.as_deref())
                .and_then(|id| self.levels.level(id))
                .cloned();
            self.apply_level_music(level.as_ref());
        }
    }

    /// 이 레벨의 배경음악으로 바꾼다 (T8). 소리 음량은 지금 게임 데이터를 따른다.
    fn apply_level_music(&mut self, level: Option<&level::LevelFile>) {
        if let Ok(data) = GameData::load() {
            let (effect, music) = data.sound_volumes();
            self.sounds.set_volumes(effect, music);
        }
        if let Some(e) = self.sounds.music(level.and_then(|l| l.bgm.as_deref())) {
            self.notify(e, true);
        }
    }

    /// 플레이를 멈추고 에디터로 돌아온다. 진행 상황은 저장한다 (P3-4 정상 종료 경로).
    fn stop_play(&mut self) {
        self.shell = None;
        if self.play.is_some() && self.pending_level.is_none() {
            self.apply_level_music(None);
        }
        // 버튼 스크립트의 상태(this)는 한 판 단위다.
        self.ui_scripts.reset();
        self.pending_level = None;
        self.ui_hover = None;
        self.ui_press = None;
        if let Some(session) = self.play.take() {
            self.camera = *session.editor_camera();
            println!("플레이 정지 — {} tick 진행", session.ticks());
            self.save_game(&session, false);
        }
    }

    /// 지금 편집 중인 씬으로 플레이를 시작한다 (F5). 화면은 이 존이 속한 레벨이 정한다.
    fn start_play(&mut self, choice: SaveChoice) {
        // 새 게임 버튼이 맡겨 둔 직업이 있으면 저장을 쓰지 않는 새 시작이다 (R2).
        let new_game = self.new_game.take();
        // 캐릭터 만들기의 외형 (C3) — 새 게임일 때만 쓴다. 어느 쪽이든 꺼내 버려 다음 시작에 남지 않게.
        let new_look = self.new_look.take().filter(|_| new_game.is_some());
        // 새 게임에서 고른 진영·종족 — 외형과 같은 규칙(새 게임일 때만, 꺼내 버린다).
        let picked = std::mem::take(&mut self.creation);
        let (new_race, new_faction) = if new_game.is_some() {
            (picked.race, picked.faction)
        } else {
            (None, None)
        };
        let choice = if new_game.is_some() {
            SaveChoice::Fresh
        } else {
            choice
        };
        let slot_path = save_file::slot_path(self.save_slot);
        // 저장이 있으면 먼저 묻는다 — 답은 이어 하기 창이 준다 (`ContinueChoice`).
        if choice == SaveChoice::Ask && matches!(save_file::load(&slot_path), Ok(Some(_))) {
            self.continue_prompt = Some(save_file::summary(&slot_path));
            return;
        }
        self.continue_prompt = None;
        // 스크립트 편집기에 저장하지 않은 변경이 있으면 먼저 저장한다 — 플레이는 디스크의 파일로 돈다.
        // 고친 것이 적용되지 않은 채 옛 스크립트로 플레이하면 무엇이 문제인지 알기 어렵다.
        if let Some(saved) = self.ui.as_mut().and_then(EditorUi::save_dirty_script) {
            match saved {
                Ok(path) => self.notify(format!("플레이 전에 {path} 저장"), false),
                Err(e) => {
                    self.notify(
                        format!("스크립트를 저장하지 못해 플레이하지 않음 — {e}"),
                        true,
                    );
                    return;
                }
            }
        }
        // 데이터는 시작할 때마다 새로 읽는다 — `data/*.ron` 을 고치고 F5 만 다시 누르면 된다.
        let data = match GameData::load() {
            Ok(data) => data,
            Err(e) => {
                self.notify(format!("플레이할 수 없음: {e}"), true);
                return;
            }
        };
        // 에디터가 보는 목록도 같이 갱신한다 — 인스펙터와 플레이가 같은 데이터를 봐야 한다.
        // (시트 그림은 시작할 때 GPU 에 한 번 올리므로 교체하려면 다시 시작해야 한다.)
        match GameData::load() {
            Ok(fresh) => self.data = Some(fresh),
            Err(e) => self.notify(format!("액터 목록을 갱신하지 못했습니다 — {e}"), true),
        }
        // 저장 데이터가 있으면 이어서 한다. 다른 존이면 위치만 버리고 캐릭터는 이어진다.
        let loaded = match choice {
            SaveChoice::Fresh => Ok(None),
            SaveChoice::Ask | SaveChoice::Continue => save_file::load(&slot_path),
        };
        let save = match loaded {
            Ok(save) => save,
            Err(e) => {
                self.notify(format!("저장 파일을 읽지 못해 새로 시작합니다 — {e}"), true);
                None
            }
        };
        let save = save.map(|mut save| {
            let here = self.zone_name();
            if save.zone != here {
                save.pos = None;
            }
            save
        });
        if let Some(save) = &save {
            self.notify(
                format!("이어 하기 — 레벨 {} (저장: {})", save.level, save.zone),
                false,
            );
        }
        let here = self
            .levels
            .find_by_zone(self.zone_path.as_deref())
            .unwrap_or_default()
            .to_owned();
        // 던전 클리어가 없는 번호를 가리키면 플레이를 막는다 — 고친 것이 적용되지 않은 채 모르고
        // 지나가지 않게 (데이터 파일과 같은 규칙, R6-2).
        if let Some(clear) = self.levels.level(&here).and_then(|l| l.clear.as_ref()) {
            let errors = data.check_clear(clear);
            if !errors.is_empty() {
                self.notify(
                    format!(
                        "플레이할 수 없음: 레벨 '{here}' 의 던전 클리어 — {}",
                        errors.join(" · ")
                    ),
                    true,
                );
                return;
            }
        }
        // 외형은 새 게임이면 만든 것, 이어 하기면 저장한 것. 그릴 시트는 카탈로그로 푼다 —
        // 카탈로그가 없으면 외형은 저장해 두되 액터의 기본 그림으로 그린다.
        let appearance = new_look.or_else(|| save.as_ref().and_then(|s| s.appearance.clone()));
        let view = self.levels.view_of(&here);
        let look = appearance.map(|a| {
            let resolved = appearance::Catalog::load(std::path::Path::new("."))
                .ok()
                .and_then(|c| a.resolve(&c, view));
            (a, resolved)
        });
        let day_night = self.levels.day_night_of(&here);
        let biome = self.levels.biome_of(&here);
        let mode = self.levels.mode_of(&here);
        let worldgen = self.levels.worldgen_of(&here);
        let options = PlayOptions {
            look,
            spawn: self.selected_player_spawn(),
            save,
            class: new_game,
            race: new_race,
            faction: new_faction,
            links: play::LevelLinks {
                clear: self.levels.clear_of(&here),
                here,
                requires: self.levels.entry_conditions(),
                zone: self.zone_name(),
            },
        };
        // 월드 생성 레벨 — 존 파일의 칸 대신 조각을 이어 붙인 큰 맵으로 (저장에 생성 월드가 있으면 그대로 다시 놓는다).
        let mut generated = None;
        let gen_scene;
        let scene = if worldgen {
            match generated_world(
                self.scene.tiles.tile_size(),
                options.save.as_ref(),
                &options.links.zone,
            ) {
                Ok((world, scene)) => {
                    generated = Some(world);
                    gen_scene = scene;
                    &gen_scene
                }
                Err(e) => {
                    self.notify(format!("월드를 만들 수 없음: {e}"), true);
                    return;
                }
            }
        } else {
            &self.scene
        };
        match PlaySession::start(scene, self.camera, data, options) {
            Ok(mut session) => {
                println!("플레이 시작 — 유닛 {}명", session.world().unit_count());
                self.hover = None;
                // 플레이 중에는 카메라가 플레이어를 따라가므로 예약된 시점 맞추기는 의미가 없다.
                self.pending_view = None;
                view.apply(&mut self.camera);
                session.set_view(view);
                session.set_day_night(day_night);
                session.set_level_rules(biome, &mode);
                if let Some(world) = generated {
                    session.set_generated(world);
                    self.notify(
                        String::from(
                            "생성 월드 — 저장 기능을 실행할 때만 저장됩니다 (정지·종료·레벨 이동은 저장하지 않음)",
                        ),
                        false,
                    );
                }
                self.play = Some(session);
                self.shell = Some(self.shell_for_zone());
            }
            Err(e) => self.notify(format!("플레이할 수 없음: {e}"), true),
        }
    }

    /// 새로 뜬 화면의 `on_open` 스크립트를 부른다. 화면을 여는 길(레벨·일시정지·버튼·스크립트)이
    /// 여럿이라 그 자리마다 넣지 않고, **스택이 바뀐 것을 보고** 부른다. 레벨이 바뀌면 전부 새로 뜬 것이다.
    /// NPC 창 화면을 말 걸기 상태에 맞춘다 (R4b) — 말을 걸면 띄우고, 멀어지거나 쓰러지면 내리고,
    /// 사람이 창을 닫으면(닫기 버튼·Esc) 거래도 끝낸다. 화면을 여는 길이 여럿이라 매 프레임 맞춰 본다
    /// (`run_open_hooks` 와 같은 방식).
    fn sync_npc_screen(&mut self) {
        let trading = self.play.as_ref().is_some_and(PlaySession::is_trading);
        let Some(shell) = self.shell.as_mut() else {
            self.npc_shown = false;
            return;
        };
        let shown = shell.screens.iter().skip(1).any(|s| s == NPC_SCREEN);
        match (trading, self.npc_shown, shown) {
            (true, false, _) => {
                if self.screens.screen(NPC_SCREEN).is_some() {
                    shell.push(NPC_SCREEN);
                    self.npc_shown = true;
                } else {
                    self.notify(
                        format!("'{NPC_SCREEN}' 화면이 없어 NPC 창을 띄울 수 없습니다"),
                        true,
                    );
                    if let Some(play) = self.play.as_mut() {
                        play.trade(play::TradeAction::Close);
                    }
                }
            }
            // 사람이 창을 닫았다 — 거래도 끝낸다.
            (true, true, false) => {
                if let Some(play) = self.play.as_mut() {
                    play.trade(play::TradeAction::Close);
                }
                self.npc_shown = false;
            }
            // 거래가 끝났다(멀어짐·쓰러짐) — 창을 내린다. 바탕 화면은 건드리지 않는다.
            (false, _, true) => {
                let base = shell.screens.first().cloned();
                shell.screens.retain(|s| s != NPC_SCREEN);
                if shell.screens.is_empty() {
                    shell.screens.extend(base);
                }
                self.npc_shown = false;
            }
            (false, _, false) => self.npc_shown = false,
            (true, true, true) => {}
        }
    }

    /// 제작 창을 NPC 창의 쪽에 맞춘다 — 제작 쪽이면 NPC 창 위에 띄우고, 다른 쪽·거래 끝이면 내린다.
    /// 사람이 제작 창을 닫으면(닫기·Esc) NPC 창의 처음 메뉴로 돌아간다. `craft` 화면이 없으면 아무것도
    /// 하지 않는다 — NPC 창의 제작 목록 쪽이 그대로 쓰인다.
    fn sync_craft_screen(&mut self) {
        let open = self.play.as_ref().is_some_and(PlaySession::craft_open);
        let has_screen = self.screens.screen(CRAFT_SCREEN).is_some();
        let Some(shell) = self.shell.as_mut().filter(|_| has_screen) else {
            self.craft_shown = false;
            return;
        };
        let shown = shell.screens.iter().skip(1).any(|s| s == CRAFT_SCREEN);
        match (open, self.craft_shown, shown) {
            (true, false, _) => {
                if !shown {
                    shell.push(CRAFT_SCREEN);
                }
                self.craft_shown = true;
            }
            (true, true, false) => {
                if let Some(play) = self.play.as_mut()
                    && !play.close_hand_craft()
                {
                    play.npc_back();
                }
                self.craft_shown = false;
            }
            (false, _, true) => {
                shell.screens.retain(|s| s != CRAFT_SCREEN);
                self.craft_shown = false;
            }
            (false, _, false) => self.craft_shown = false,
            (true, true, true) => {}
        }
    }

    fn run_open_hooks(&mut self) {
        let (level, now) = match self.shell.as_ref() {
            Some(s) => (s.level.clone(), s.screens.clone()),
            None => (String::new(), Vec::new()),
        };
        let (old_level, old) =
            std::mem::replace(&mut self.open_screens, (level.clone(), now.clone()));
        let opened = now
            .into_iter()
            .filter(|id| old_level != level || !old.contains(id));
        let hooks: Vec<screen::ScriptCall> = opened
            .filter_map(|id| self.screens.screen(&id).and_then(|s| s.on_open.clone()))
            .collect();
        for h in hooks {
            self.run_ui_script(&h.path, &h.call);
        }
    }

    /// 이어 하기 창의 답.
    fn answer_continue(&mut self, choice: ui::ContinueChoice) {
        self.continue_prompt = None;
        match choice {
            ui::ContinueChoice::Continue => self.start_play(SaveChoice::Continue),
            ui::ContinueChoice::Fresh => {
                self.start_play(SaveChoice::Fresh);
                if self.play.is_some() {
                    self.notify(
                        format!(
                            "새로 시작 — 멈추거나 저장하면 {}번 칸을 덮어씁니다",
                            self.save_slot
                        ),
                        false,
                    );
                }
            }
            ui::ContinueChoice::Cancel => {}
        }
    }

    /// 지금 열린 존 파일이 속한 레벨로 셸을 만든다. 레벨을 못 찾으면 기본 HUD 만 띄운다 —
    /// 저장하지 않은 새 씬으로도 플레이할 수 있어야 한다.
    fn shell_for_zone(&self) -> Shell {
        match self.levels.find_by_zone(self.zone_path.as_deref()) {
            Some(id) => {
                let level = self.levels.level(id).expect("방금 찾은 레벨");
                Shell::new(id, level.base_screen())
            }
            None => Shell::new("", Some(HUD_SCREEN)),
        }
    }

    /// 레벨을 연다 — 언리얼의 `Open Level`. 존이 있으면 그 존 파일을 열고 플레이를 시작하고,
    /// 없으면 (메인 화면처럼) 시뮬레이션 없이 화면만 띄운다.
    ///
    /// **존이 있는 레벨은 에디터의 씬을 바꾼다** (언리얼의 PIE 가 맵을 여는 것과 같다).
    /// 그래서 저장하지 않은 편집이 있으면 열지 않고 알린다.
    fn open_level(&mut self, id: &str) {
        let Some(level) = self.levels.level(id).cloned() else {
            self.notify(format!("'{id}' 레벨이 없습니다"), true);
            return;
        };
        // 막을 일은 로딩 화면을 띄우기 **전에** 확인한다 — 로딩 화면이 뜬 뒤에 거절되면 헷갈린다.
        if level.zone.is_some() && self.is_dirty() {
            self.notify(
                format!(
                    "저장하지 않은 편집이 있어 '{}' 을 열지 않았습니다 — 먼저 저장하세요",
                    level.name
                ),
                true,
            );
            return;
        }
        // 로딩 화면이 있으면 그것만 띄워 두고, 몇 프레임 그린 뒤에 실제로 연다 (`finish_pending_level`).
        // 여는 일(존 파일 읽기·시뮬레이션 만들기)이 한 프레임을 멈추게 해도 그동안 로딩 화면이 보인다.
        if let Some(screen) = level.loading.clone() {
            self.stop_play();
            self.shell = Some(Shell::new(id, Some(&screen)));
            self.pending_level = Some(PendingLevel {
                id: id.to_owned(),
                elapsed: Duration::ZERO,
                min: Duration::from_millis(u64::from(level.loading_ms)),
                frames: 0,
            });
            return;
        }
        self.enter_level(id, &level);
    }

    /// 로딩 화면을 충분히 보여 줬으면 기다리던 레벨을 실제로 연다 — 그린 **뒤에** 부른다.
    ///
    /// 조건: 로딩 화면을 적어도 두 프레임 그렸고(한 번은 화면에 나갔다), 최소 시간이 지났다.
    fn finish_pending_level(&mut self) {
        let Some(p) = self.pending_level.as_mut() else {
            return;
        };
        p.frames += 1;
        if p.frames < 2 || p.elapsed < p.min {
            return;
        }
        let id = p.id.clone();
        self.pending_level = None;
        match self.levels.level(&id).cloned() {
            Some(level) => self.enter_level(&id, &level),
            None => {
                self.stop_play();
                self.notify(format!("'{id}' 레벨이 없습니다"), true);
            }
        }
    }

    /// 레벨에 실제로 들어간다 — 존이 있으면 열고 플레이를 시작하고, 없으면 화면만 띄운다.
    fn enter_level(&mut self, id: &str, level: &level::LevelFile) {
        match level.zone.as_deref() {
            Some(zone) => {
                let same = self
                    .levels
                    .find_by_zone(self.zone_path.as_deref())
                    .is_some_and(|here| here == id);
                if !same {
                    self.open_zone(PathBuf::from(zone));
                }
                self.stop_play();
                self.start_play(SaveChoice::Continue);
                self.apply_level_music(Some(level));
            }
            None => {
                self.stop_play();
                self.shell = Some(Shell::new(id, level.base_screen()));
                self.apply_level_music(Some(level));
                self.notify(format!("레벨 '{}' — {}", id, level.name), false);
            }
        }
    }

    /// 콘텐츠 브라우저·편집기가 에디터에 맡긴 일 (P8).
    fn apply_content_actions(&mut self, actions: &UiActions) {
        match &actions.content {
            Some(content::ContentAction::EditScreen(id)) => {
                if !self.screen_editor.is_open() {
                    self.screen_editor.toggle(&self.screens);
                }
                self.screen_editor.switch(&self.screens, id);
                if let Some((error, message)) = self.screen_editor.take_status() {
                    self.notify(message, error);
                }
            }
            Some(content::ContentAction::NewScreen) => {
                if !self.screen_editor.is_open() {
                    self.screen_editor.toggle(&self.screens);
                }
                self.notify(
                    String::from("위젯 편집기의 '+ 새 화면' 에서 번호를 적어 만드세요"),
                    false,
                );
            }
            Some(content::ContentAction::FileOp(op)) => self.apply_file_op(op),
            _ => {}
        }
        if actions.reload_data {
            match GameData::load() {
                Ok(data) => self.data = Some(data),
                Err(e) => self.notify(format!("게임 데이터를 다시 읽지 못했습니다 — {e}"), true),
            }
        }
        if actions.reload_levels {
            let (levels, warnings) = Levels::load();
            self.levels = levels;
            for w in warnings {
                self.notify(w, true);
            }
        }
        if actions.reload_screens {
            for w in self.screens.reload_files() {
                self.notify(w, true);
            }
        }
        if actions.reload_art {
            self.reload_art();
        }
        if let Some(text) = &actions.notice {
            self.notify(text.clone(), false);
        }
    }

    /// 그림을 디스크에서 다시 올린다 — 시트·타일셋은 새로 읽고, 그림 위젯은 다음 프레임에 다시 올라간다.
    /// 새 것을 다 올린 **뒤에** 옛 텍스처를 푼다 (실패한 쪽은 옛 것을 그대로 쓴다). 프레임 바깥에서 부른다.
    fn reload_art(&mut self) {
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        let mut old = Vec::new();
        let mut warnings = Vec::new();
        let sources = self
            .data
            .as_ref()
            .map(GameData::sprite_sources)
            .unwrap_or_default();
        match SpriteLibrary::load(renderer, &sources, &mut warnings) {
            Ok(fresh) => {
                if let Some(prev) = self.sprites.replace(fresh) {
                    old.extend(prev.textures());
                }
            }
            Err(e) => warnings.push(format!("스프라이트 시트 로드 실패: {e}")),
        }
        let model_sources = self
            .data
            .as_ref()
            .map(GameData::model_sources)
            .unwrap_or_default();
        let fresh = ModelLibrary::load(renderer, &model_sources, &mut warnings);
        std::mem::replace(&mut self.models, fresh).release(renderer);
        match Terrain::load(renderer) {
            Ok(fresh) => {
                warnings.extend(
                    fresh
                        .missing
                        .iter()
                        .map(|m| format!("지형 그림 일부를 빼고 읽었습니다 — {m}")),
                );
                old.extend(std::mem::replace(&mut self.terrain, fresh).textures());
            }
            Err(e) => warnings.push(format!("지형 그림을 읽지 못했습니다 — {e}")),
        }
        old.extend(self.screens.forget_images());
        let freed = old.len();
        for t in old {
            let _ = renderer.unload_texture(t);
        }
        for w in warnings {
            self.notify(w, true);
        }
        self.notify(
            format!("그림을 다시 읽었습니다 — 옛 텍스처 {freed}개를 풀었습니다"),
            false,
        );
    }

    /// 파일 작업 실행 (P9). 확인 창과 **같은 계획을 다시 세워** 실행한다 — 창을 띄운 뒤 디스크가
    /// 바뀌었어도 지금 상태로 검사하게.
    ///
    /// 막는 경우: 그 리소스를 편집기에서 저장하지 않은 채 고치고 있을 때(옛 내용을 옛 경로로 저장하면
    /// 되살아난다), 지금 열린 존을 지우려 할 때, 플레이 중일 때.
    fn apply_file_op(&mut self, op: &asset_ops::FileOp) {
        use content::AssetKind;
        let refuse = |why: String| format!("{} 하지 않았습니다 — {why}", op.kind.label());
        if self.play.is_some() || self.shell.is_some() {
            self.notify(refuse(String::from("플레이를 멈춘 뒤에 하세요")), true);
            return;
        }
        let key = op.asset.key.as_str();
        let open_zone = self
            .zone_path
            .as_deref()
            .map(|p| p.to_string_lossy().replace('\\', "/"));
        // 액터 번호 바꾸기는 존 파일의 마커를 고쳐 쓴다 — 열린 존에 저장 안 한 편집이 있으면 옛 번호로 되돌려 쓰게 된다.
        if op.asset.kind == AssetKind::Actor
            && op.kind == asset_ops::OpKind::Rename
            && self.is_dirty()
        {
            self.notify(
                refuse(String::from("저장하지 않은 편집이 있습니다 — 존의 마커 번호도 고쳐 써야 하므로 먼저 저장하세요")),
                true,
            );
            return;
        }
        if op.asset.kind == AssetKind::Zone && open_zone.as_deref() == Some(key) {
            if op.kind == asset_ops::OpKind::Delete {
                self.notify(refuse(String::from("지금 열려 있는 존입니다")), true);
                return;
            }
            if op.kind == asset_ops::OpKind::Rename && self.is_dirty() {
                self.notify(refuse(String::from("저장하지 않은 편집이 있습니다")), true);
                return;
            }
        }
        let screen_id = key
            .rsplit('/')
            .next()
            .and_then(|n| n.strip_suffix(".ui.ron"))
            .unwrap_or_default();
        if op.asset.kind == AssetKind::Screen && self.screen_editor.blocks(screen_id) {
            self.notify(
                refuse(String::from(
                    "위젯 편집기에서 고치는 중입니다 — 먼저 저장하세요",
                )),
                true,
            );
            return;
        }
        if let Some(why) = self
            .ui
            .as_ref()
            .and_then(|ui| ui.file_op_blocked(&op.asset))
        {
            self.notify(refuse(why), true);
            return;
        }

        let root = std::path::Path::new(".");
        let plan = match asset_ops::plan(root, op) {
            Ok(plan) => plan,
            Err(e) => {
                self.notify(refuse(e), true);
                return;
            }
        };
        let bin = match asset_ops::apply(root, &plan) {
            Ok(bin) => bin,
            Err(e) => {
                self.notify(format!("{} 도중에 멈췄습니다 — {e}", op.kind.label()), true);
                return;
            }
        };

        // 다시 읽기 — 계획이 알려 준 것만.
        if plan.touched.levels {
            let (levels, warnings) = Levels::load();
            self.levels = levels;
            for w in warnings {
                self.notify(w, true);
            }
        }
        if plan.touched.screens {
            if op.asset.kind == AssetKind::Screen && op.kind != asset_ops::OpKind::Duplicate {
                self.screen_editor.forget(screen_id);
            }
            for w in self.screens.reload_files() {
                self.notify(w, true);
            }
        }
        if plan.touched.data {
            match GameData::load() {
                Ok(data) => self.data = Some(data),
                Err(e) => self.notify(format!("게임 데이터를 다시 읽지 못했습니다 — {e}"), true),
            }
        }
        // 열어 둔 존을 고쳐 썼으면(액터 번호 바꾸기) 디스크에서 다시 연다 — 씬이 옛 번호를 들고 있지 않게.
        if let Some(open) = open_zone.as_deref()
            && plan.touched.zones.iter().any(|z| z == open)
        {
            self.open_zone(PathBuf::from(open));
        }
        // 열어 둔 존이 옮겨졌으면 경로를 따라간다 — 다음 Ctrl+S 가 옛 경로에 쓰지 않게.
        let moved_to = plan.touched.moved.as_ref().map(|(_, to)| to.clone());
        if let Some((from, to)) = &plan.touched.moved
            && open_zone.as_deref() == Some(from.as_str())
        {
            self.zone_path = Some(PathBuf::from(to));
        }
        if let Some(ui) = self.ui.as_mut() {
            ui.after_file_op(op, moved_to.as_deref());
        }
        let done = match bin {
            Some(bin) => format!("{} — {} (휴지통: {bin})", op.kind.label(), op.asset.name),
            None => format!(
                "{} — {} ({}가지 일)",
                op.kind.label(),
                op.asset.name,
                plan.steps.len()
            ),
        };
        self.notify(done, false);
    }

    /// 마지막 저장 이후 씬이 바뀌었는가 — 상태 바의 `*` 와 같은 판정.
    fn is_dirty(&self) -> bool {
        self.editing.history().state_id() != self.saved_state
    }

    /// 화면 버튼의 동작 — 데이터에 적힌 [`screen::Action`] 을 실행한다.
    fn run_action(&mut self, action: screen::Action) {
        use screen::Action;
        // 버튼 소리 (T8) — 단축키 칸과 빈 동작은 빼고.
        if !matches!(action, Action::Skill(_) | Action::None)
            && let Some(path) = GameData::load()
                .ok()
                .and_then(|d| d.event_sound(sound::SoundEvent::Click).map(str::to_owned))
            && let Some(e) = self.sounds.play(&path)
        {
            self.notify(e, true);
        }
        match action {
            Action::OpenScreen(id) => {
                if self.screens.screen(&id).is_none() {
                    self.notify(format!("'{id}' 화면이 없습니다"), true);
                } else if let Some(shell) = self.shell.as_mut() {
                    shell.push(&id);
                }
            }
            Action::Close => {
                if let Some(shell) = self.shell.as_mut()
                    && shell.pop()
                {
                    shell.paused = shell.screens.len() > 1;
                }
            }
            Action::Resume => {
                if let Some(shell) = self.shell.as_mut() {
                    while shell.pop() {}
                    shell.paused = false;
                }
            }
            Action::OpenLevel(id) => self.open_level(&id),
            // 새 게임 (R2) — 고른 직업을 맡겨 두고 레벨을 연다. 레벨이 존을 열며 플레이를 시작할 때
            // `start_play` 가 꺼내 쓴다 (저장 칸을 쓰지 않는 새 시작으로).
            Action::NewGame { class, level } => {
                self.settle_creation();
                self.new_game = Some(ClassId(class));
                self.open_level(&level);
            }
            Action::OpenStartLevel => {
                let id = self.levels.startup().to_owned();
                self.open_level(&id);
            }
            // 에디터에서는 창을 닫지 않고 플레이를 멈춘다 — 편집하던 씬으로 돌아온다.
            Action::Quit if self.game => self.exit_requested = true,
            Action::Quit => {
                self.stop_play();
                self.notify(
                    String::from("게임을 종료했습니다 — 에디터로 돌아왔습니다"),
                    false,
                );
            }
            Action::Script { path, call } => self.run_ui_script(&path, &call),
            // 스킬 칸·스킬 버튼 — 숫자키와 같은 경로 (P14).
            Action::Skill(key) => match self.play.as_mut() {
                Some(play) => play.use_skill(key as usize),
                None => self.notify(String::from("스킬은 플레이 중에만 쓸 수 있습니다"), false),
            },
            // NPC 창 (R4b) — 목록 줄·뒤로 버튼.
            Action::NpcRow(row) => {
                if let Some(play) = self.play.as_mut() {
                    play.npc_pick(row as usize);
                }
            }
            Action::NpcBack => {
                if let Some(play) = self.play.as_mut() {
                    play.npc_back();
                }
            }
            // 새 게임의 진영·종족 — 플레이 전이라 에디터가 든다.
            Action::ListRow {
                source: screen::ListSource::Factions,
                row,
            } => {
                if let Some(f) = self.faction_choices().get(row as usize) {
                    self.creation.faction = Some(f.0);
                    // 그 진영에 설 수 없는 종족은 풀린다.
                    let still = self
                        .creation
                        .race
                        .is_some_and(|r| self.race_choices().iter().any(|(id, ..)| *id == r));
                    if !still {
                        self.creation.race = None;
                    }
                }
            }
            Action::ListRow {
                source: screen::ListSource::Races,
                row,
            } => {
                if let Some((id, ..)) = self.race_choices().get(row as usize) {
                    self.creation.race = Some(*id);
                }
            }
            Action::ListRow { source, row } => {
                if let Some(play) = self.play.as_mut() {
                    play.list_pick(source, row as usize);
                }
            }
            // 인벤토리 칸 창 · 장비창 · 제작 창.
            Action::BagTab(tab) => {
                if let Some(play) = self.play.as_mut() {
                    play.set_bag_tab(tab);
                }
            }
            Action::ScrollBag(row) => {
                if let Some(play) = self.play.as_mut() {
                    play.scroll_bag_to(row);
                }
            }
            Action::BagCell(slot) => {
                if let Some(play) = self.play.as_mut() {
                    play.bag_click(slot);
                }
            }
            Action::EquipCell { slot, index } => {
                if let Some(play) = self.play.as_mut() {
                    play.unequip(slot.pos(index));
                }
            }
            Action::Craft => {
                if let Some(play) = self.play.as_mut() {
                    play.craft_selected(1);
                }
            }
            Action::CraftTimes(n) => {
                if let Some(play) = self.play.as_mut() {
                    play.craft_selected(n.max(1));
                }
            }
            Action::PickSkill(i) => {
                if let Some(play) = self.play.as_mut() {
                    play.pick_skill(i as usize);
                }
            }
            Action::PickTrait(i) => {
                if let Some(play) = self.play.as_mut() {
                    play.pick_trait(i as usize);
                }
            }
            Action::PickHotbar(i) => {
                if let Some(play) = self.play.as_mut() {
                    play.pick_hotbar(i as usize);
                }
            }
            Action::ScrollList { source, row } => {
                self.list_scroll.retain(|(s, _)| *s != source);
                self.list_scroll.push((source, row as usize));
            }
            Action::ScrollGrid { source, row } => {
                if let Some(play) = self.play.as_mut() {
                    play.scroll_grid(source, row);
                }
            }
            Action::EquipSkill => {
                if let Some(play) = self.play.as_mut() {
                    play.equip_picked_skill();
                }
            }
            Action::HandCraft => {
                if let Some(play) = self.play.as_mut() {
                    play.toggle_hand_craft();
                }
            }
            Action::Customize { class, level } => {
                self.settle_creation();
                let race = self
                    .creation
                    .race
                    .and_then(|r| self.data.as_ref()?.race(nexus_sim::RaceId(r)).cloned());
                // 종족의 외형 템플릿만 남긴다 — 없으면 `Ok(None)`.
                let loaded = appearance::Catalog::load(std::path::Path::new(".")).map(|mut c| {
                    let fits = race
                        .as_ref()
                        .is_none_or(|r| c.keep_race(&r.templates, r.concept));
                    fits.then_some(c)
                });
                match loaded {
                    // 종족을 골랐는데 그 종족의 외형 템플릿이 아직 없다 — 액터 기본 그림으로 바로 시작한다.
                    Ok(None) => {
                        // 3D 모델이 있는 종족은 꾸미기 없이 그 모델로 시작한다 (알릴 것이 없다)
                        if let Some(r) = race.filter(|r| r.models.is_empty()) {
                            self.notify(
                                format!(
                                    "{} — 외형 애셋이 아직 없어 기본 모습으로 시작합니다",
                                    r.name
                                ),
                                false,
                            );
                        }
                        self.new_game = Some(ClassId(class));
                        self.open_level(&level);
                    }
                    Ok(Some(mut catalog)) => {
                        // 종족이 없는 게임 — 게임의 캐릭터 컨셉 (data/project.ron) 으로 고른다.
                        if race.is_none() && !catalog.keep_concept(self.levels.characters()) {
                            self.notify(
                                String::from(
                                    "캐릭터 컨셉에 맞는 템플릿이 카탈로그에 없어 전부 보여 줍니다 — 생성기를 돌렸는지 확인하세요",
                                ),
                                true,
                            );
                        }
                        let seed = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map_or(1, |d| d.as_nanos() as u64);
                        let mut creator = appearance::Creator::new(catalog, seed);
                        creator.race = race.map(|r| r.id.0);
                        // 미리보기는 게임이 시작할 레벨의 시점 시트로 (아이소면 8방향판).
                        creator.view = self.levels.view_of(if level.trim().is_empty() {
                            self.levels.startup()
                        } else {
                            &level
                        });
                        self.making = Some((creator, ClassId(class), level));
                        if self.screens.screen(CUSTOMIZE_SCREEN).is_none() {
                            self.notify(format!("'{CUSTOMIZE_SCREEN}' 화면이 없습니다"), true);
                        } else if let Some(shell) = self.shell.as_mut() {
                            shell.push(CUSTOMIZE_SCREEN);
                        }
                    }
                    // 생성기를 돌리지 않은 작업 폴더 — 외형 없이 바로 시작한다.
                    Err(e) => {
                        self.notify(format!("캐릭터 만들기를 건너뜁니다 — {e}"), true);
                        self.new_game = Some(ClassId(class));
                        self.open_level(&level);
                    }
                }
            }
            Action::Look { part, step } => {
                if let Some((creator, ..)) = self.making.as_mut() {
                    creator.step(&part, step);
                }
            }
            Action::Begin => {
                if let Some((creator, class, level)) = self.making.take() {
                    self.new_game = Some(class);
                    self.new_look = Some(creator.appearance());
                    self.open_level(&level);
                }
            }
            Action::None => {}
        }
    }

    /// 화면이 읽는 값 — 플레이 값에 캐릭터 만들기 미리보기(C3)·진영/종족 고르기·장비창 그림을 얹는다.
    fn screen_values(&self, show_items: bool) -> Values {
        let mut values = Values::of(self.play.as_ref(), show_items);
        values.lists.scroll = self.list_scroll.clone();
        // 지금 레벨 이름 (HUD {zone_name})
        values.zone_name = self
            .shell
            .as_ref()
            .and_then(|s| self.levels.level(&s.level))
            .map_or_else(String::new, |l| l.name.clone());
        values.look = self.look_view();
        values.player = self
            .play
            .as_ref()
            .zip(self.sprites.as_ref())
            .and_then(|(p, s)| p.player_preview(s, &self.models));
        // 새 게임 — 진영·종족 목록과 고른 것의 글.
        let factions = self.faction_choices();
        let races = self.race_choices();
        values.lists.factions = factions
            .iter()
            .map(|(id, name)| screen::ListRow {
                selected: self.creation.faction == Some(*id),
                ..screen::ListRow::new(name.clone(), String::new(), true)
            })
            .collect();
        values.lists.races = races
            .iter()
            .map(|(id, name, _)| screen::ListRow {
                selected: self.creation.race == Some(*id),
                ..screen::ListRow::new(name.clone(), String::new(), true)
            })
            .collect();
        values.creation = screen::CreationValues {
            faction: factions
                .iter()
                .find(|(id, _)| self.creation.faction == Some(*id))
                .map(|(_, n)| n.clone())
                .unwrap_or_default(),
            race: races
                .iter()
                .find(|(id, ..)| self.creation.race == Some(*id))
                .map(|(_, n, _)| n.clone())
                .unwrap_or_default(),
            description: races
                .iter()
                .find(|(id, ..)| self.creation.race == Some(*id))
                .map(|(.., d)| d.clone())
                .unwrap_or_default(),
        };
        values
    }

    /// 새 게임에서 고를 수 있는 진영 `(번호, 이름)` — 종족이 가리키는 진영들.
    fn faction_choices(&self) -> Vec<(u32, String)> {
        self.data.as_ref().map_or_else(Vec::new, |d| {
            d.playable_factions()
                .into_iter()
                .map(|f| (f.0, d.faction_name(f)))
                .collect()
        })
    }

    /// 고른 진영에 설 수 있는 종족 `(번호, 이름, 설명)`. 진영을 고르지 않았으면 전부.
    fn race_choices(&self) -> Vec<(u32, String, String)> {
        let faction = self.creation.faction.map(nexus_sim::FactionId);
        self.data.as_ref().map_or_else(Vec::new, |d| {
            d.races()
                .iter()
                .filter(|r| r.allows(faction))
                .map(|r| (r.id.0, r.name.clone(), r.description.clone()))
                .collect()
        })
    }

    /// 새 게임을 시작하기 전에 빈 고르기를 채운다 — 종족 고르기 화면을 거치지 않은 길(직업 고르기 바로)이어도
    /// 종족이 있는 게임이면 첫 진영·그 진영의 첫 종족으로 시작한다.
    fn settle_creation(&mut self) {
        if self.creation.faction.is_none() {
            self.creation.faction = self.faction_choices().first().map(|(id, _)| *id);
        }
        let races = self.race_choices();
        if self
            .creation
            .race
            .is_none_or(|r| !races.iter().any(|(id, ..)| *id == r))
        {
            self.creation.race = races.first().map(|(id, ..)| *id);
        }
    }

    /// 캐릭터 만들기 창의 미리보기 — 남·동·북·서. 시트가 아직 올라가지 않았으면 문구만.
    fn look_view(&self) -> Option<screen::LookView> {
        use core::f32::consts::{FRAC_PI_2, PI};
        let (creator, ..) = self.making.as_ref()?;
        let mut view = screen::LookView {
            texts: creator.texts(),
            absent: creator.absent_categories(),
            ..Default::default()
        };
        let look = creator.resolved()?;
        // 3D 템플릿 — 몸·파츠 메쉬를 네 방향(정면·오른쪽·등·왼쪽)으로, 제자리 걷기
        if creator.is_mesh() {
            let Some(body) = self.models.path(&look.body) else {
                return Some(view);
            };
            view.meshes = std::iter::once((body.mesh, look.skin))
                .chain(
                    look.parts
                        .iter()
                        .filter_map(|p| Some((self.models.path(&p.sheet)?.mesh, p.tint))),
                )
                .collect();
            view.pose = body.pose_at(nexus_assets::AnimState::Walk, self.ticks as f32 * 0.05);
            view.height = body.height;
            view.headings = vec![0.0, FRAC_PI_2, PI, -FRAC_PI_2];
            return Some(view);
        }
        let sprites = self.sprites.as_ref()?;
        let Some((body, skin, parts)) = sprites.look_parts(&look, &[], None) else {
            return Some(view);
        };
        view.cell = body.cell();
        for heading in [-FRAC_PI_2, 0.0, FRAC_PI_2, PI] {
            let l = sprites::Look {
                heading,
                tint: skin,
                fallback: sprites::NO_TINT,
            };
            view.views.push(body.stack(l, &parts, &creator.animator));
        }
        Some(view)
    }

    /// 외형 시트를 올린다 (C3) — 만드는 중인 캐릭터와 플레이 중인 플레이어. 프레임 바깥에서.
    /// 둥근 그림자 그림을 올린다 (한 번). 64×64, 가운데 진하고 가장자리로 부드럽게 사라진다.
    fn shadow_texture(&mut self) -> Option<nexus_render::TextureId> {
        if self.shadow_texture.is_none()
            && let Some(renderer) = self.renderer.as_mut()
        {
            const N: u32 = 64;
            let mut rgba = Vec::with_capacity((N * N * 4) as usize);
            for y in 0..N {
                for x in 0..N {
                    let d = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) / N as f32 * 2.0 - Vec2::ONE;
                    let t = ((1.0 - d.length()) * 1.8).clamp(0.0, 1.0);
                    let a = (t * t * (3.0 - 2.0 * t) * 255.0) as u8;
                    rgba.extend_from_slice(&[255, 255, 255, a]);
                }
            }
            self.shadow_texture = renderer
                .load_texture(&nexus_render::TextureDesc {
                    label: "blob shadow",
                    width: N,
                    height: N,
                    rgba: &rgba,
                })
                .ok();
        }
        self.shadow_texture
    }

    fn prepare_looks(&mut self) {
        let mut paths: Vec<String> = Vec::new();
        if let Some(look) = self.making.as_ref().and_then(|(c, ..)| c.resolved()) {
            paths.extend(look.sheet_paths().map(str::to_owned));
        }
        if let Some(look) = self.play.as_ref().and_then(PlaySession::look) {
            paths.extend(look.sheet_paths().map(str::to_owned));
        }
        // 이펙트 시트 (FX) — 플레이 중에만, 이미 올린 것은 라이브러리가 건너뛴다
        if self.play.is_some()
            && let Some(data) = self.data.as_ref()
        {
            paths.extend(data.effect_sheet_paths().map(str::to_owned));
        }
        // 지형 오브젝트의 3D 모델 — 이미 올린(또는 실패한) 경로는 라이브러리가 건너뛴다
        paths.extend(self.terrain.model_paths().map(str::to_owned));
        if paths.is_empty() {
            return;
        }
        let (Some(renderer), Some(sprites)) = (self.renderer.as_mut(), self.sprites.as_mut())
        else {
            return;
        };
        let mut warnings = Vec::new();
        // 3D 외형(.glb)은 모델로, 나머지는 시트로. 3D 외형이면 입을 수 있는 3D 장비도 같이 올린다.
        let (meshes, sheets): (Vec<&String>, Vec<&String>) =
            paths.iter().partition(|p| game_data::is_mesh_path(p));
        if !meshes.is_empty() {
            let items = self
                .data
                .as_ref()
                .map(GameData::item_mesh_paths)
                .unwrap_or_default();
            self.models.ensure(
                renderer,
                meshes
                    .into_iter()
                    .map(String::as_str)
                    .chain(items.iter().map(String::as_str)),
                &mut warnings,
            );
        }
        sprites.ensure_sheets(
            renderer,
            sheets.into_iter().map(String::as_str),
            &mut warnings,
        );
        // 램프 시트는 고른 색으로 칠해 올린다 — 시트가 올라간 뒤에
        for look in [
            self.making.as_ref().and_then(|(c, ..)| c.resolved()),
            self.play.as_ref().and_then(PlaySession::look).cloned(),
        ]
        .into_iter()
        .flatten()
        {
            sprites.ensure_ramps(renderer, &look, &mut warnings);
        }
        for w in warnings {
            self.notify(w, true);
        }
    }

    /// 캐릭터 창을 열고 닫는다 (T2) — 플레이 중에만.
    fn toggle_character(&mut self) {
        self.toggle_screen(CHARACTER_SCREEN);
    }

    /// 플레이 중에 띄우는 창(캐릭터·스킬·특성)을 열고 닫는다.
    fn toggle_screen(&mut self, id: &str) {
        if self.play.is_none() {
            return;
        }
        let Some(shell) = self.shell.as_mut() else {
            return;
        };
        if shell.screens.iter().skip(1).any(|s| s == id) {
            shell.screens.retain(|s| s != id);
        } else {
            shell.push(id);
        }
    }

    /// 버튼의 스크립트 함수를 부르고, 낸 명령을 **고정 동작과 같은 경로로** 실행한다 (P17).
    /// 오류는 상태 바에 빨갛게 — 그 버튼만 아무 일도 하지 않는다.
    fn run_ui_script(&mut self, path: &str, call: &str) {
        use nexus_script::UiCommand;
        use screen::Action;
        let view = self.ui_view();
        let commands = match self.ui_scripts.run(path, call, view) {
            Ok(commands) => commands,
            Err(e) => {
                self.notify(format!("버튼 스크립트 — {e}"), true);
                return;
            }
        };
        for command in commands {
            match command {
                UiCommand::OpenScreen(id) => self.run_action(Action::OpenScreen(id)),
                UiCommand::Close => self.run_action(Action::Close),
                UiCommand::OpenLevel(id) => self.run_action(Action::OpenLevel(id)),
                UiCommand::OpenStartLevel => self.run_action(Action::OpenStartLevel),
                UiCommand::Resume => self.run_action(Action::Resume),
                UiCommand::Quit => self.run_action(Action::Quit),
                UiCommand::Notify(text) => self.notify(text, false),
                UiCommand::UseItem(item) => {
                    match self.play.as_mut().map(|p| p.use_item_by_id(item)) {
                        Some(true) => {}
                        Some(false) => {
                            self.notify(format!("아이템 #{item} 이(가) 가방에 없습니다"), true)
                        }
                        None => self.notify(
                            String::from("플레이 중이 아니라 아이템을 쓸 수 없습니다"),
                            true,
                        ),
                    }
                }
            }
        }
    }

    /// UI 스크립트가 읽는 값 — 플레이 중이 아니면 0 과 빈 가방.
    fn ui_view(&self) -> nexus_script::UiView {
        let level_id = self
            .shell
            .as_ref()
            .map(|s| s.level.clone())
            .unwrap_or_default();
        let Some(play) = self.play.as_ref() else {
            return nexus_script::UiView {
                level_id,
                ..nexus_script::UiView::default()
            };
        };
        let me = play.world().unit(play.player());
        nexus_script::UiView {
            playing: true,
            hp: me.map_or(0, |u| u.hp()),
            max_hp: me.map_or(0, |u| u.max_hp()),
            mp: me.map_or(0, |u| u.mp()),
            max_mp: me.map_or(0, |u| u.max_mp()),
            level: me.map_or(0, |u| u.progress().level()),
            items: play.consumable_counts(),
            level_id,
        }
    }

    /// 화면 버튼에 포인터를 넘긴다. **처리했으면 `true`** — 그러면 클릭이 게임 명령으로 가지 않는다.
    ///
    /// 버튼은 **맨 위 화면에서만** 찾는다. 겹친 창(일시정지·설정)이 떠 있으면 아래 화면의
    /// 버튼도, 게임 클릭도 받지 않는다 — 창이 모달로 동작한다.
    fn ui_pointer(&mut self, actions: &UiActions, pointer: Option<&PointerInput>) -> bool {
        self.ui_hover = None;
        let Some(shell) = self.shell.clone() else {
            return false;
        };
        let Some(p) = pointer else { return false };
        let Some(at) = p.screen else { return false };
        let Some(top) = shell.top() else { return false };

        let values = self.screen_values(self.show_items);
        let size = self.screen_size(actions.viewport_px);
        let hit = self.screens.button_at(top, &values, size, at);
        if p.over_viewport {
            self.ui_hover = hit.as_ref().map(|(id, _)| id.clone());
        }

        let modal = !shell.is_base();
        if p.pressed && p.over_viewport {
            self.ui_press = hit.as_ref().map(|(id, _)| id.clone());
            return hit.is_some() || modal;
        }
        if p.released {
            let pressed = self.ui_press.take();
            match (pressed, hit) {
                // 누른 버튼에서 뗐을 때만 동작한다 (누른 뒤 밖으로 끌면 취소).
                (Some(down), Some((up, action))) if down == up => {
                    self.run_action(action);
                    return true;
                }
                _ => return modal,
            }
        }
        modal
    }

    /// 플레이 중의 UI 요청. 편집 요청(언두·추가·삭제·인스펙터)은 받지 않는다 — 플레이는 씬을 바꾸지 않는다.
    /// 플레이 중 휠 — 포인터 아래 맨 위 화면에 넘치는 칸 격자·목록이 있으면 그것을, 아니면 줌을 굴린다.
    fn play_wheel(&mut self, actions: &UiActions, pointer: Option<&PointerInput>) {
        let notches = actions.play_wheel;
        let at = pointer.and_then(|p| p.screen);
        let top = self.shell.as_ref().and_then(|s| s.top().map(str::to_owned));
        if let (Some(at), Some(top)) = (at, top) {
            let values = self.screen_values(self.show_items);
            let size = self.screen_size(actions.viewport_px);
            let n = notches.round() as i32;
            let n = if n == 0 { notches.signum() as i32 } else { n };
            if let Some(action) = self.screens.wheel_at(&top, &values, size, at, n) {
                self.run_action(action);
                return;
            }
        }
        self.step_play_zoom(notches);
    }

    /// 플레이 줌을 `steps` 단계 옮긴다 (양수 = 확대). 한 단계에 못 미친 휠은 모아 둔다.
    fn step_play_zoom(&mut self, steps: f32) {
        self.play_zoom_carry += steps;
        let whole = self.play_zoom_carry.trunc();
        if whole == 0.0 {
            return;
        }
        self.play_zoom_carry -= whole;
        let max = (PLAY_ZOOM_STEPS.len() - 1) as f32;
        self.play_zoom = (self.play_zoom as f32 + whole).clamp(0.0, max) as usize;
    }

    fn apply_play_actions(&mut self, actions: &UiActions, pointer: Option<PointerInput>) {
        // 위젯 편집기가 열려 있으면 뷰포트 클릭은 위젯을 고르고 끄는 데 쓴다 (P7) —
        // 편집 중에 클릭이 게임 명령(이동·공격)으로 새면 위젯을 잡을 수 없다.
        let grabbed = self.screen_pointer(actions, pointer.as_ref())
            || self.ui_pointer(actions, pointer.as_ref());
        // Esc — 일시정지 화면을 열고 닫는다 (레벨이 정한 화면). 없으면 아무 일도 없다.
        if actions.deselect {
            self.toggle_pause();
        }
        if actions.play_zoom != 0.0 {
            self.step_play_zoom(actions.play_zoom);
        }
        // NPC 창의 쪽이 바뀌면 목록을 맨 위로.
        let page = self
            .play
            .as_ref()
            .and_then(|p| p.npc_screen())
            .map(|n| format!("{}/{}", n.name, n.page))
            .unwrap_or_default();
        if page != self.list_scroll_page {
            self.list_scroll_page = page;
            self.list_scroll.clear();
        }
        if actions.play_wheel != 0.0 {
            self.play_wheel(actions, pointer.as_ref());
        }
        let Some(session) = self.play.as_mut() else {
            return;
        };
        if let Some(action) = actions.inventory {
            session.inventory(action);
        }
        if let Some((skill, slot)) = actions.hotbar {
            session.assign_hotbar(skill, slot);
        }
        if let Some(quest) = actions.abandon_quest {
            session.abandon_quest(quest);
        }
        if let Some(key) = actions.skill_key {
            if actions.smart_cast {
                session.use_skill_now(key);
            } else {
                session.use_skill(key);
            }
        }
        // 횡스크롤 키보드 — 실제 키와 스크립트의 `key`·`jump` 를 합친다.
        let jump = actions.side_jump || std::mem::take(&mut self.script_jump);
        let walk = if actions.side_walk != 0 {
            actions.side_walk
        } else {
            self.script_keys.0
        };
        let climb = if actions.side_climb != 0 {
            actions.side_climb
        } else {
            self.script_keys.1
        };
        session.side_input(walk, climb, jump);
        if actions.cycle_collision {
            session.cycle_collision();
        }
        if let Some(fusion) = actions.fuse {
            session.fuse(fusion);
        }
        // 조준 마커가 따라갈 땅
        session.set_cursor(
            pointer
                .filter(|p| p.over_viewport && !grabbed)
                .and_then(|p| p.world),
        );
        if let Some(at) = pointer
            .filter(|p| p.over_viewport && !grabbed)
            .and_then(|p| p.world)
        {
            if actions.dig {
                session.dig_at(at);
            }
            if actions.basic_attack {
                session.swing(at);
            }
            if actions.place {
                session.place_at(at);
            }
        }
        if !grabbed
            && let Some(p) = pointer
            && p.pressed
            && p.over_viewport
            && let Some(at) = p.world
        {
            session.click(at, p.px);
        }
        self.hover = None;
    }

    /// 일시정지 — 레벨이 정한 화면을 열고 닫는다. 겹친 창이 있으면 그것부터 닫는다.
    fn toggle_pause(&mut self) {
        // 로딩 중에는 일시정지하지 않는다 — 아직 그 레벨에 들어가지 않았다.
        if self.pending_level.is_some() {
            return;
        }
        // 스킬을 겨누는 중이면 Esc 는 겨누기를 그만둔다
        if self.play.as_mut().is_some_and(PlaySession::cancel_aim) {
            return;
        }
        let pause = self
            .shell
            .as_ref()
            .and_then(|s| self.levels.level(&s.level))
            .and_then(|l| l.pause.clone());
        let Some(shell) = self.shell.as_mut() else {
            return;
        };
        if shell.pop() {
            shell.paused = shell.screens.len() > 1;
            return;
        }
        if let Some(pause) = pause {
            shell.push(&pause);
            shell.paused = true;
        }
    }

    /// 화면(UI)이 기준으로 삼는 크기 — **씬을 그리는 사각형**(패널 사이 영역)이다.
    /// 그리기와 피킹이 같은 값을 써야 한다 — 창 전체 크기를 쓰면 클릭이 어긋난다.
    fn screen_size(&self, viewport: Option<[u32; 4]>) -> (f32, f32) {
        viewport.map_or(
            (self.camera.viewport.0 as f32, self.camera.viewport.1 as f32),
            |[_, _, w, h]| (w as f32, h as f32),
        )
    }

    /// 위젯 편집기에 뷰포트 포인터를 넘긴다. **처리했으면 `true`** — 그러면 클릭이
    /// 게임 명령이나 씬 편집으로 가지 않는다. 플레이 중이 아닐 때도 편집한다 (메인 화면 등).
    fn screen_pointer(&mut self, actions: &UiActions, pointer: Option<&PointerInput>) -> bool {
        if !self.screen_editor.is_open() {
            return false;
        }
        let Some(p) = pointer else { return false };
        let values = self.screen_values(self.show_items);
        let size = self.screen_size(actions.viewport_px);
        let grabbed = self
            .screen_editor
            .handle_pointer(&self.screens, &values, size, p);
        if let Some((error, message)) = self.screen_editor.take_status() {
            self.notify(message, error);
        }
        grabbed
    }

    /// 플레이 중 카메라 — 게임과 같은 고정 줌으로 플레이어를 따라간다.
    /// 두 tick 사이 보간된 위치를 쓰므로 20Hz 시뮬레이션에서도 화면은 매 프레임 부드럽다.
    fn follow_player(&mut self, alpha: f32) {
        let Some(at) = self.play.as_ref().and_then(|s| s.player_render_pos(alpha)) else {
            return;
        };
        self.camera.center = at;
        self.camera.set_pixels_per_meter(
            self.fixed_zoom
                .unwrap_or(PLAY_ZOOM_STEPS[self.play_zoom.min(PLAY_ZOOM_STEPS.len() - 1)]),
        );
        if self.play.as_ref().is_some_and(|s| s.view().platformer()) {
            // 횡스크롤 — 존 경계(벽·바닥) 밖은 보여 주지 않는다. 땅 밑이 화면 절반을 먹지 않게.
            let (min, max) = self.camera.visible_bounds();
            let zone = self.scene.zone;
            self.camera.center = side_camera_center(at, (max - min) * 0.5, zone.min, zone.max);
        }
        self.camera.snap_to_pixel_grid();
    }

    /// UI 가 요청한 편집을 씬에 반영한다. 모든 씬 변경은 `Editing` 을 거친다.
    /// 팔레트 창에서 고른 그림 조각을 붓으로 삼는다 (P4).
    ///
    /// `data/terrain.ron` 에 같은 조각이 있으면 그 번호를, 없으면 **항목을 추가**하고 그 번호를 쓴다.
    /// 추가했으면 지형 그림을 다시 읽는다 (새 그림 파일만 GPU 에 올린다). 고르는 것은 편집이 아니라
    /// 언두에 남지 않는다 — 칠하는 것이 편집이다.
    fn apply_pick(&mut self, pick: &terrain::Pick) {
        let added = match terrain::add_to_disk(pick) {
            Ok(added) => added,
            Err(e) => {
                self.notify(format!("그림을 추가하지 못했습니다 — {e}"), true);
                return;
            }
        };
        if added.created
            && let Some(renderer) = self.renderer.as_mut()
            && let Err(e) = self.terrain.reload(renderer)
        {
            self.notify(format!("추가한 그림을 읽지 못했습니다 — {e}"), true);
            return;
        }
        self.editing.set_tool(Tool::PaintArt);
        self.editing.set_art_brush(added.id, pick.kind);
        let name = self
            .terrain
            .get(added.id)
            .map_or_else(String::new, |a| a.name.clone());
        let message = if added.created {
            format!(
                "그림 #{} \"{name}\" 을(를) terrain.ron 에 추가했습니다",
                added.id.raw()
            )
        } else {
            format!(
                "이미 있는 그림 #{} \"{name}\" 을(를) 붓으로",
                added.id.raw()
            )
        };
        self.notify(message, false);
    }

    fn apply_actions(&mut self, actions: &UiActions) {
        if let Some(path) = &actions.save_zone {
            self.save_zone(path.clone());
        }
        if actions.switch_project {
            self.switch_project();
        }
        if let Some(path) = &actions.open_zone {
            self.open_zone(path.clone());
        }
        self.apply_content_actions(actions);
        if actions.toggle_play {
            self.toggle_play();
        }
        if actions.save_game
            && let Some(session) = self.play.take()
        {
            self.save_game(&session, true);
            self.play = Some(session);
        }
        if let Some(id) = actions.open_level.clone() {
            self.open_level(&id);
        }
        if actions.open_screen_editor {
            self.screen_editor.toggle(&self.screens);
        }
        if actions.toggle_character {
            self.toggle_character();
        }
        if actions.toggle_skills {
            self.toggle_screen(SKILLS_SCREEN);
        }
        if actions.toggle_traits {
            self.toggle_screen(TRAITS_SCREEN);
        }
        if actions.toggle_craft
            && let Some(play) = self.play.as_mut()
        {
            play.toggle_hand_craft();
        }
        if actions.toggle_items {
            self.show_items = !self.show_items;
        }
        if actions.toggle_panels {
            self.hide_panels = !self.hide_panels;
            self.notify(
                if self.hide_panels {
                    String::from("에디터 패널을 숨겼습니다 — F9 로 되돌립니다")
                } else {
                    String::from("에디터 패널을 다시 켰습니다")
                },
                false,
            );
        }
        if let Some(slot) = actions.set_save_slot {
            self.save_slot = slot;
            self.notify(
                format!("저장 칸 {slot}번 — 다음 저장·이어 하기가 이 칸을 씁니다"),
                false,
            );
        }
        if let Some(choice) = actions.continue_choice {
            self.answer_continue(choice);
        }
        if actions.delete_save {
            match save_file::delete(&save_file::slot_path(self.save_slot)) {
                Ok(()) => self.notify(
                    String::from("저장 데이터를 지웠습니다 — 다음 플레이는 새로 시작합니다"),
                    false,
                ),
                Err(e) => self.notify(format!("저장 데이터를 지우지 못했습니다 — {e}"), true),
            }
        }
        self.manual_shot_requested |= actions.screenshot;
        // 셸이 떠 있으면(플레이 중이거나 UI 레벨) 뷰포트는 게임 화면이다 — 씬 편집을 받지 않는다.
        if self.play.is_some() || self.shell.is_some() {
            let pointer = match actions.pointer {
                Some(p) if self.script.is_some() => Some(self.scripted_pointer(p, actions)),
                other => other,
            };
            self.apply_play_actions(actions, pointer);
            return;
        }

        if actions.reset_view {
            self.pending_view = Some(ViewRequest::Zone);
        }
        if actions.frame_selection {
            self.pending_view = Some(ViewRequest::Selection);
        }

        if actions.undo {
            self.editing.undo(&mut self.scene);
        }
        if actions.redo {
            self.editing.redo(&mut self.scene);
        }
        if let Some((pitch, yaw)) = actions.set_view {
            self.camera.pitch = pitch;
            self.camera.yaw = yaw;
        }
        if let Some(tool) = actions.set_tool {
            self.editing.set_tool(tool);
        }
        if let Some(brush) = actions.set_brush {
            self.editing.set_brush(brush);
        }
        if let Some((id, kind)) = actions.set_art_brush {
            self.editing.set_art_brush(id, kind);
        }
        if let Some(pick) = &actions.pick_art {
            self.apply_pick(pick);
        }
        if let Some((shape, radius)) = actions.set_brush_shape {
            self.editing.set_brush_shape(shape, radius);
        }
        if let Some(on) = actions.set_eyedropper {
            self.editing.set_eyedropper(on);
        }
        if actions.deselect && !self.editing.is_dragging() && !self.editing.is_painting() {
            self.editing.clear_selection();
        }
        if let Some((target, additive)) = actions.list_select {
            self.editing.select(target, additive);
        }
        if let Some(edit) = actions.inspector {
            self.editing.apply_inspector(&mut self.scene, edit);
        }
        if let Some((portal, link, finished)) = actions.portal.clone() {
            self.editing
                .set_portal(&mut self.scene, portal, link, finished);
        }
        if let Some(kind) = actions.add_item {
            // 지금 보고 있는 곳 한가운데에 놓는다
            self.editing
                .add_item(&mut self.scene, kind, self.camera.center);
        }
        if actions.delete && !self.editing.is_dragging() && !self.editing.is_painting() {
            self.editing.delete_selected(&mut self.scene);
        }
        if actions.duplicate && !self.editing.is_dragging() && !self.editing.is_painting() {
            let n = self.editing.duplicate_selected(&mut self.scene);
            if n > 0 {
                self.notify(
                    format!("마커 {n}개를 복제했습니다 — 복사본이 선택돼 있습니다"),
                    false,
                );
            }
        }

        let pointer = match actions.pointer {
            Some(p) if self.script.is_some() => Some(self.scripted_pointer(p, actions)),
            other => other,
        };
        // 위젯 편집기가 먼저 포인터를 본다 — 플레이 중이 아니어도 화면을 편집하기 때문이다.
        let pointer = if self.screen_pointer(actions, pointer.as_ref()) {
            None
        } else {
            pointer
        };
        // 도구에 따라 포인터가 하는 일이 다르다. 칠하는 중에는 선택이 끼어들지 않는다.
        // 게임에는 편집이 없다 — 플레이가 아닐 때(메뉴·로딩) 포인터가 씬을 고치지 않게.
        let pointer = pointer.filter(|_| !self.game);
        self.hover = match (self.editing.tool(), pointer) {
            (Tool::PaintTile, Some(p)) => {
                self.editing.paint_pointer(&mut self.scene, &p);
                None
            }
            (Tool::PaintArt, Some(p)) => {
                self.editing.paint_art_pointer(&mut self.scene, &p);
                None
            }
            (Tool::Select, Some(p)) => self.editing.handle_pointer(&mut self.scene, &p),
            (_, None) => None,
        };

        // 고정 줌이면 자유 줌·시점 맞추기 결과를 덮어쓴다. 뷰포트가 확정된 뒤여야
        // 배율 계산이 맞는다. 게임 모드가 생기는 S7 에서는 이쪽이 기본이 된다.
        if let Some(ppm) = self.fixed_zoom
            && actions.viewport_px.is_some()
        {
            self.camera.set_pixels_per_meter(ppm);
            self.camera.snap_to_pixel_grid();
        }

        // UI 가 이번 프레임의 뷰포트 크기를 `camera.viewport` 에 이미 반영했다 — 이제 맞춘다.
        // 뷰포트가 없는 프레임(UI 미실행)에는 다음 프레임으로 미룬다.
        if actions.viewport_px.is_some()
            && let Some(request) = self.pending_view.take()
        {
            match request {
                ViewRequest::Zone => self.reset_view(),
                ViewRequest::Selection => self.frame_selection(),
            }
        }
    }

    /// `NEXUS_SCRIPT` 가 있으면 실제 포인터 대신 스크립트 단계를 포인터 입력으로 만든다.
    ///
    /// 수식 키는 실제 키보드처럼 다음 포인터 단계까지 눌린 채로 둔다 — 한 프레임만 적용하면
    /// 이어지는 프레임의 드래그 갱신이 스냅을 풀어 버린다 (스크린샷으로 확인).
    ///
    /// 스크립트가 끝난 뒤에도 실제 마우스는 계속 무시한다 — 창이 뜬 자리의 마우스가
    /// 끄는 중인 박스를 움직여 스크린샷이 흔들리지 않도록.
    fn scripted_pointer(&mut self, real: PointerInput, actions: &UiActions) -> PointerInput {
        let mut p = PointerInput {
            world: self.script_cursor,
            // 화면 좌표도 같이 채운다 — HUD(화면 공간) 피킹이 스크립트에서도 돌게 (P6).
            screen: self.script_cursor.map(|w| self.camera.world_to_screen(w)),
            over_viewport: self.script_cursor.is_some(),
            pressed: false,
            released: false,
            additive: self.script_mods.0,
            snap: self.script_mods.1,
            ..real
        };
        // 시점 맞추기가 끝난 뒤에 시작한다 — 핸들 위치가 배율에 따라 달라지므로.
        if actions.viewport_px.is_none() || self.pending_view.is_some() {
            return p;
        }
        let Some(step) = self.script.as_mut().and_then(Script::next) else {
            return p;
        };
        println!("{}: {step:?}", script::ENV_SCRIPT);

        match step {
            Step::Pointer {
                button,
                at,
                shift,
                ctrl,
            } => {
                let world = match at {
                    Anchor::World(w) => Some(w),
                    Anchor::RotateHandle => self
                        .editing
                        .rotatable()
                        .first()
                        .and_then(|e| self.scene.item(*e))
                        .map(|item| scene::rotate_handle_pos(item, real.px)),
                };
                self.script_cursor = world.or(self.script_cursor);
                p.world = self.script_cursor;
                p.over_viewport = true;
                p.pressed = button == Button::Press;
                p.released = button == Button::Release;
                self.script_mods = (shift, ctrl);
                p.additive = shift;
                p.snap = ctrl;
            }
            Step::Add(kind, pos) => {
                self.editing.add_item(&mut self.scene, kind, pos);
            }
            Step::SetTool(tool) => {
                self.editing.set_tool(tool);
            }
            Step::SetArtBrush(id, explicit) => {
                // 번호가 어느 층인지는 지형 데이터가 안다. 지우개(0)는 스크립트가 직접 고른다.
                let kind = explicit
                    .or_else(|| self.terrain.get(id).map(|art| art.kind))
                    .unwrap_or(terrain::ArtKind::Ground);
                self.editing.set_art_brush(id, kind);
            }
            Step::Delete => {
                self.editing.delete_selected(&mut self.scene);
            }
            Step::Duplicate => {
                self.editing.duplicate_selected(&mut self.scene);
            }
            Step::SpawnArea(count, radius) => {
                for edit in [
                    edit::SpawnEdit::Count(count),
                    edit::SpawnEdit::Radius(radius),
                ] {
                    self.editing.apply_inspector(
                        &mut self.scene,
                        edit::InspectorEdit::ItemSpawn {
                            edit,
                            finished: true,
                        },
                    );
                }
            }
            Step::Undo => {
                self.editing.undo(&mut self.scene);
            }
            Step::Redo => {
                self.editing.redo(&mut self.scene);
            }
            // 스크립트의 play 는 묻지 않고 이어 한다 — 자동 확인이 창에 막히지 않게.
            Step::TogglePlay => {
                if self.play.is_some() || self.shell.is_some() {
                    self.stop_play();
                } else {
                    self.start_play(SaveChoice::Continue);
                }
            }
            Step::SaveSlot(slot) => self.save_slot = slot,
            Step::AskPlay => self.start_play(SaveChoice::Ask),
            Step::Continue(choice) => self.answer_continue(choice),
            Step::Save(path) => {
                self.save_zone(path);
            }
            Step::Open(path) => {
                self.open_zone(path);
            }
            Step::Dialog(save) => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.show_file_dialog(save, self.zone_path.as_deref());
                }
            }
            Step::Palette(image) => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.show_palette(image);
                }
            }
            // 팔레트 창에서 고른 것과 같은 경로를 탄다 — 창의 마우스 조작만 빠진다.
            Step::Pick(pick) => self.apply_pick(&pick),
            Step::Scripts(path) => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.show_scripts(path.as_deref());
                }
            }
            Step::Compile => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.scripts_mut().compile();
                }
            }
            Step::SaveGame => {
                if let Some(session) = self.play.take() {
                    self.save_game(&session, true);
                    self.play = Some(session);
                }
            }
            Step::Equip(item) => {
                let done = self
                    .play
                    .as_mut()
                    .is_some_and(|p| p.equip_item(nexus_sim::ItemId(item)));
                if !done {
                    self.notify(
                        format!("NEXUS_SCRIPT: 장비 가방에 아이템 {item} 이 없습니다"),
                        true,
                    );
                }
            }
            Step::DeleteSave => {
                if let Err(e) = save_file::delete(&save_file::slot_path(self.save_slot)) {
                    self.notify(format!("저장 데이터를 지우지 못했습니다 — {e}"), true);
                }
            }
            Step::ToggleItems => self.show_items = !self.show_items,
            Step::Character => self.toggle_character(),
            Step::SkillWindow => self.toggle_screen(SKILLS_SCREEN),
            Step::TraitWindow => self.toggle_screen(TRAITS_SCREEN),
            Step::Skill(key) => {
                if let Some(play) = self.play.as_mut() {
                    play.use_skill(key);
                }
            }
            Step::Key { walk, climb } => self.script_keys = (walk, climb),
            Step::Jump => self.script_jump = true,
            Step::Time(hour) => {
                if let Some(play) = self.play.as_mut() {
                    play.set_hour(hour);
                }
            }
            Step::Dig(at) => {
                if let Some(play) = self.play.as_mut() {
                    play.dig_at(at);
                }
            }
            Step::Swing(at) => {
                if let Some(play) = self.play.as_mut() {
                    play.swing(at);
                }
            }
            Step::Zoom(steps) => self.step_play_zoom(steps),
            Step::NpcRow(i) => {
                if let Some(play) = self.play.as_mut() {
                    play.npc_pick(i);
                }
            }
            Step::Place(at, collision) => {
                if let Some(play) = self.play.as_mut() {
                    play.set_collision(collision);
                    play.place_at(at);
                }
            }
            Step::Fuse(fusion) => {
                if let Some(play) = self.play.as_mut() {
                    play.fuse(fusion);
                }
            }
            Step::Weather(w) => {
                if let Some(play) = self.play.as_mut() {
                    play.set_weather(w);
                }
            }
            Step::Give { item, count } => {
                if let Some(play) = self.play.as_mut() {
                    play.give(item, count);
                }
            }
            Step::Trade(action) => {
                if let Some(play) = self.play.as_mut() {
                    play.trade(action);
                }
            }
            Step::Hotbar { key, skill } => {
                if let Some(play) = self.play.as_mut() {
                    play.assign_hotbar(nexus_sim::SkillId(skill), key.checked_sub(1));
                }
            }
            Step::TogglePanels => self.hide_panels = !self.hide_panels,
            Step::ReloadArt => self.reload_art(),
            Step::UiEdit => self.screen_editor.toggle(&self.screens),
            Step::UiScreen(id) => self.screen_editor.switch(&self.screens, &id),
            Step::UiPick(id) => {
                self.screen_editor.select(&id);
            }
            Step::UiDrag(dx, dy) => self.screen_editor.nudge((dx, dy)),
            // 화면 좌표로 누르기·떼기 — 실제 마우스와 같은 경로로 버튼을 눌러 본다.
            Step::ScreenPointer { button, at } => {
                p.screen = Some(at);
                p.world = None;
                p.over_viewport = true;
                p.pressed = button == Button::Press;
                p.released = button == Button::Release;
            }
            Step::OpenLevel(id) => self.open_level(&id),
            Step::UiClick(widget) => {
                let action = self.shell.as_ref().and_then(|shell| {
                    shell
                        .screens
                        .iter()
                        .rev()
                        .find_map(|screen| self.screens.button_action(screen, &widget))
                });
                match action {
                    Some(action) => self.run_action(action),
                    None => self.notify(format!("떠 있는 화면에 '{widget}' 버튼이 없습니다"), true),
                }
            }
            Step::Escape => self.toggle_pause(),
            Step::ContentToggle => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.content_mut().toggle();
                }
            }
            Step::ContentFolder(path) => {
                let found = self
                    .ui
                    .as_mut()
                    .is_some_and(|ui| ui.content_mut().navigate(&path));
                if !found {
                    self.notify(format!("콘텐츠 브라우저에 '{path}' 폴더가 없습니다"), true);
                }
            }
            Step::ContentMenu => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.content_mut().open_menu();
                }
            }
            Step::ContentView(list) => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.content_mut().set_list_view(list);
                }
            }
            Step::ContentPick(key) => {
                let found = self
                    .ui
                    .as_mut()
                    .is_some_and(|ui| ui.content_mut().select_key(&key));
                if !found {
                    self.notify(format!("콘텐츠 브라우저에 '{key}' 가 없습니다"), true);
                }
            }
            Step::ContentOp(kind, target) => {
                let ok = self
                    .ui
                    .as_mut()
                    .is_some_and(|ui| ui.content_mut().begin_selected(kind, target.as_deref()));
                if !ok {
                    self.notify(
                        String::from("콘텐츠 브라우저에서 고른 항목이 없습니다"),
                        true,
                    );
                }
            }
            // 확인 창의 "실행" 과 같은 경로 — 계획이 서지 않으면 이유를 알린다.
            Step::ContentConfirm => {
                let result = self.ui.as_mut().map(|ui| ui.content_mut().confirm_op());
                match result {
                    Some(Ok(content::ContentAction::FileOp(op))) => self.apply_file_op(&op),
                    Some(Err(e)) => self.notify(e, true),
                    _ => {}
                }
            }
            // 두 번 누르기와 같은 경로 — UI 창은 UI 가 열고, 나머지는 에디터가 맡는다.
            Step::StatDesigner => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.stat_designer_mut().open();
                }
            }
            Step::TriggerEditor => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.trigger_editor_mut().open();
                }
            }
            Step::QuestDesigner => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.quest_designer_mut().open();
                }
            }
            Step::AssetDrive => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.asset_drive_mut().open();
                }
            }
            Step::Storyboard => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.storyboard_mut().open();
                }
            }
            Step::Economy { run } => {
                if let Some(ui) = self.ui.as_mut() {
                    if run {
                        ui.economy_mut().run_all();
                    } else {
                        ui.economy_mut().open();
                    }
                }
            }
            Step::Trash => {
                let dirty = self.is_dirty();
                if let Some(ui) = self.ui.as_mut() {
                    ui.open_content(content::ContentAction::OpenTrash, dirty);
                }
            }
            Step::ContentOpen => {
                let dirty = self.is_dirty();
                let acts = self.ui.as_mut().and_then(|ui| {
                    let action = ui.content_mut().open_selected()?;
                    Some(ui.open_content(action, dirty))
                });
                if let Some(acts) = acts {
                    if let Some(path) = &acts.open_zone {
                        self.open_zone(path.clone());
                    }
                    self.apply_content_actions(&acts);
                }
            }
            Step::StartLevel => {
                let id = self.levels.startup().to_owned();
                self.open_level(&id);
            }
            Step::UiSave => {
                self.screen_editor.save();
            }
            Step::Brush(shape, radius) => self.editing.set_brush_shape(shape, radius),
            Step::Eyedropper => self.editing.set_eyedropper(true),
            Step::Wait => {}
        }
        p
    }

    /// 이번 프레임에 그릴 씬 명령을 쌓는다. `alpha` 는 두 시뮬레이션 tick 사이의 보간 계수.
    fn build_commands(&mut self, viewport: Option<[u32; 4]>, alpha: f32) {
        self.commands.clear();
        self.joints.clear();
        self.commands
            .push(RenderCommand::Clear { color: CLEAR_COLOR });
        if let Some([x, y, width, height]) = viewport {
            self.commands.push(RenderCommand::SetViewport {
                x,
                y,
                width,
                height,
            });
        }
        let (right, up, _) = self.camera.basis();
        self.commands.push(RenderCommand::SetCamera {
            view_proj: self.camera.view_proj(),
            right,
            up,
        });

        // 화면 픽셀 → 월드 길이. 표시를 화면상 일정한 크기로 그리는 데 쓴다.
        let px = self.camera.view_height / self.camera.viewport.1.max(1) as f32;

        if self.play.is_some() {
            self.build_play_commands(alpha, px, viewport);
            return;
        }
        // 존이 없는 레벨(메인 화면 등) — 게임 화면만 그린다. 에디터 표시를 섞지 않는다.
        if self.shell.is_some() {
            self.build_screen_commands(viewport);
            return;
        }

        // 아이소는 칸의 높이 레벨을 실제 높이로 그린다 (terrain.rs 「높이」).
        let elevate = self.scene_view().elevated();

        // ── 지면 층 ──────────────────────────────────────────────────────────
        // 여기 있는 것은 오브젝트를 절대 가리지 않는다.
        self.commands
            .push(RenderCommand::SetLayer(DrawLayer::Ground));
        grid::build(&self.camera, &mut self.commands);
        // 지형 그림이 먼저, 규칙 색이 그 위에 — 저작 중에는 걷기 막힘이 그림에 가려선 안 된다.
        terrain::build_ground(
            &self.scene.art,
            &self.scene.tiles,
            &self.terrain,
            &self.camera,
            BIAS_ART,
            elevate,
            Some(&self.models),
            &mut self.commands,
        );
        // WorldCanvas 맵 조각의 칸 그림 — 규칙 도형보다 먼저(도형은 그림이 덮지 않는 칸만 그린다).
        if let Some(art) = self.map_art.get() {
            art.build(
                &self.scene.tiles,
                &self.camera,
                BIAS_TILE,
                &mut self.commands,
            );
        }
        if self.scene_view().platformer() {
            // 횡스크롤 존은 블록·발판·사다리 모양이 곧 규칙 표시다 — 게임과 같은 그림으로.
            tiles::build_side(
                &self.scene.tiles,
                &self.camera,
                BIAS_TILE,
                self.map_art.get(),
                &mut self.commands,
            );
        } else {
            tiles::build(
                &self.scene.tiles,
                &self.camera,
                BIAS_TILE,
                None,
                &mut self.commands,
            );
        }
        self.draw_zone_bounds();

        for item in &self.scene.items {
            // 발판 — 스폰 지점과 클릭 범위를 보여 준다. 스프라이트는 이 위에 선다.
            let half = Vec2::splat(scene::marker_half_extent(item, px));
            grid::build_outline(
                &self.camera,
                item.pos - half,
                item.pos + half,
                THIN_LINE_PX,
                BIAS_MARKER,
                item.kind.color(),
                &mut self.commands,
            );
            if item.kind == scene::ItemKind::Portal {
                draw_portal(item, px, &mut self.commands);
            } else {
                draw_arrow(item, px, &mut self.commands);
                draw_spawn_area(item, px, &mut self.commands);
            }
        }

        // ── 오브젝트 층 ──────────────────────────────────────────────────────
        // 같은 텍스처를 연달아 제출하므로 드로우 콜 하나로 묶인다.
        self.commands
            .push(RenderCommand::SetLayer(DrawLayer::Object));
        if elevate {
            terrain::build_raised(
                &self.scene.art,
                &self.scene.tiles,
                &self.terrain,
                &self.camera,
                BIAS_ART,
                BIAS_PROP,
                Some(&self.models),
                &mut self.commands,
            );
        }
        terrain::build_props(
            &self.scene.props,
            &self.scene.tiles,
            &self.terrain,
            &self.camera,
            BIAS_PROP,
            elevate,
            Some(&self.models),
            &mut self.commands,
        );
        if let Some(sprites) = &self.sprites {
            for item in self.scene.items.iter().filter(|i| i.kind.spawns_actor()) {
                // 그림은 마커 종류가 아니라 **액터 타입**이 정한다 (P1).
                let (actor, tint) = self.actor_look_of(item);
                let z = if elevate {
                    terrain::height_at(&self.scene.tiles, item.pos)
                } else {
                    0.0
                };
                sprites.build(
                    item,
                    actor,
                    tint,
                    px,
                    self.camera.yaw,
                    z,
                    BIAS_SPRITE,
                    &mut self.commands,
                );
            }
        }

        // ── 표시 층 ──────────────────────────────────────────────────────────
        // 스프라이트에 가리면 안 되는 것들.
        self.commands
            .push(RenderCommand::SetLayer(DrawLayer::Overlay));
        self.draw_zone_handles(px);
        for item in &self.scene.items {
            let target = Target::Item(item.entity);
            let (color, bias, pad, thick) = if self.editing.is_selected(target) {
                (SELECT_COLOR, BIAS_SELECT, 4.0, 2.0)
            } else if self.hover == Some(Pick::Item(item.entity)) {
                (HOVER_COLOR, BIAS_HOVER, 3.0, 1.5)
            } else {
                continue;
            };
            let half = Vec2::splat(scene::marker_half_extent(item, px) + pad * px);
            grid::build_outline(
                &self.camera,
                item.pos - half,
                item.pos + half,
                thick,
                bias,
                color,
                &mut self.commands,
            );
        }

        self.draw_rotate_handle(px);
        self.draw_box_selection();
        self.draw_brush_preview();

        // 위젯 편집기가 열려 있으면 편집 중인 화면을 씬 위에 얹어 보여 준다 (P7) —
        // 메인 화면·설정 화면은 플레이 중이 아닐 때 편집하기 때문이다.
        self.build_screen_commands(viewport);
    }

    /// 사각형 붓으로 끄는 중인 범위 — 뗄 때 이 칸들이 한 번에 칠해진다.
    fn draw_brush_preview(&mut self) {
        let Some((a, b)) = self.editing.brush_preview() else {
            return;
        };
        let tiles = &self.scene.tiles;
        let (min_a, max_a) = tiles.tile_bounds(a);
        let (min_b, max_b) = tiles.tile_bounds(b);
        grid::build_outline(
            &self.camera,
            min_a.min(min_b),
            max_a.max(max_b),
            THIN_LINE_PX,
            BIAS_BOX + DEPTH_LAYER,
            SELECT_COLOR,
            &mut self.commands,
        );
    }

    /// 플레이 화면 — 편집 표시(그리드·마커·핸들) 없이 게임에 보일 것만.
    /// 타일 레벨 색과 존 경계는 남긴다 — 아트가 생기기 전에는 지형을 알아볼 수단이 이것뿐이다.
    fn build_play_commands(&mut self, alpha: f32, px: f32, viewport: Option<[u32; 4]>) {
        let shadow = self.shadow_texture();
        let Some(play) = self.play.as_ref() else {
            return;
        };
        // 레벨 조명 — 주변광과 고정 광원. 스프라이트가 지닌 광원은 그릴 때 함께 나온다 (Sheet::push)
        if let Some(lighting) = self
            .levels
            .find_by_zone(self.zone_path.as_deref())
            .and_then(|id| self.levels.level(id))
            .and_then(|l| l.lighting.as_ref())
        {
            self.commands.extend(lighting.commands());
        } else {
            // 낮과 밤 (`day_night` 레벨) — 한낮이면 아무것도 내지 않아 그림 색 그대로다.
            self.commands.extend(play.day_night_commands(alpha));
        }
        let side = play.view().platformer();
        let elevate = play.view().elevated();
        if side {
            // 횡스크롤 — 하늘은 배경 층(조명을 받지 않는다 — 밤에 플레이어 둘레 빛이 하늘에 비치지 않게)에
            // 깔고, 밤의 어둠은 주변광 색을 직접 곱한다. 존 경계는 벽이라 따로 그리지 않는다.
            self.commands
                .push(RenderCommand::SetLayer(DrawLayer::Backdrop));
            tiles::build_side_sky(&self.camera, 0.0, play.sky_tint(), &mut self.commands);
        }
        // 아이소는 높이를 그리므로 **시뮬레이션의 맵**(부수고 놓은 칸이 든)으로 그린다. 그림 층은 씬 맵 좌표라
        // 두 맵의 칸 좌표가 같을 때만 — 플레이 맵이 존 전체로 늘면서 칸이 밀렸으면 씬 맵으로(놓은 칸은 안 보인다).
        let height_map = play.render_tiles().unwrap_or(&self.scene.tiles);
        // 생성 월드는 그림 층도 플레이가 든다(씬은 바꾸지 않는다). 부순 칸의 오브젝트는 빠진다.
        let generated = play.is_generated();
        let art_layer = play.generated_art().unwrap_or(&self.scene.art);
        let generated_props = play.generated_props();
        let props_layer = generated_props.as_ref().unwrap_or(&self.scene.props);
        // 맵 밖 배경 (`backdrop`) — 고정 크기 맵의 가장자리 너머를 바다·산·안개로. 생성 월드는 끝이 없어 쓰지 않는다.
        let backdrop = (!side && !generated)
            .then(|| {
                self.levels
                    .find_by_zone(self.zone_path.as_deref())
                    .and_then(|id| self.levels.backdrop_of(id))
            })
            .flatten()
            .cloned();
        let backdrop_layers = backdrop
            .as_ref()
            .map(|b| backdrop::layers(height_map, &self.camera, b));
        self.commands
            .push(RenderCommand::SetLayer(DrawLayer::Ground));
        if let Some((ground, _)) = &backdrop_layers {
            terrain::build_ground(
                ground,
                height_map,
                &self.terrain,
                &self.camera,
                BIAS_ART,
                elevate,
                Some(&self.models),
                &mut self.commands,
            );
        }
        terrain::build_ground(
            art_layer,
            height_map,
            &self.terrain,
            &self.camera,
            BIAS_ART,
            elevate,
            Some(&self.models),
            &mut self.commands,
        );
        if side {
            // 플레이 중에는 **시뮬레이션의 맵**을 그린다 — 부수고 놓은 칸이 바로 보인다.
            // 같은 월드 미터 좌표라 씬 맵보다 커도(존 전체) 그대로 그리면 된다.
            // 맵 조각 그림은 칸이 처음 그대로일 때만 — 부순 칸은 그림이 사라지고 도형(빈 칸)으로.
            if let Some(art) = self.map_art.get() {
                art.build(
                    play.world().tiles(),
                    &self.camera,
                    BIAS_TILE,
                    &mut self.commands,
                );
            }
            tiles::build_side(
                play.world().tiles(),
                &self.camera,
                BIAS_TILE,
                self.map_art.get(),
                &mut self.commands,
            );
        } else if !generated {
            // 그림이 있는 칸은 규칙 색을 덮지 않는다 — 플레이 중에는 게임 화면이어야 한다.
            // 그림 층은 씬 맵 좌표라, 시뮬레이션 맵이 같은 좌표일 때만 그쪽을 그린다.
            // (생성 월드는 칸마다 그림이 있고, 아직 없는 곳은 막힌 빈 땅이라 그리지 않는다 — 어둠으로 보인다.)
            tiles::build(
                play.render_tiles().unwrap_or(&self.scene.tiles),
                &self.camera,
                BIAS_TILE,
                Some(&self.scene.art),
                &mut self.commands,
            );
            let zone = self.scene.zone;
            // 배경이 있으면 존 경계선을 긋지 않는다 — 게임 화면에 편집 표시가 남지 않게.
            if backdrop.is_none() {
                grid::build_outline(
                    &self.camera,
                    zone.min,
                    zone.max,
                    2.0,
                    BIAS_ZONE,
                    ZONE_BOUNDS_COLOR,
                    &mut self.commands,
                );
            }
        }
        play.build_blocks(&self.camera, px, &mut self.commands);
        play.build_ground(&self.camera, alpha, px, &mut self.commands);
        if let Some(tex) = shadow {
            play.build_shadows(tex, alpha, &mut self.commands);
        }

        self.commands
            .push(RenderCommand::SetLayer(DrawLayer::Object));
        if elevate {
            terrain::build_raised(
                art_layer,
                height_map,
                &self.terrain,
                &self.camera,
                BIAS_ART,
                BIAS_PROP,
                Some(&self.models),
                &mut self.commands,
            );
            // 놓은 막힌 블록 — 한 레벨 높이의 상자, 부수는 중이면 윗면에 금.
            terrain::build_blocks_iso(
                height_map,
                &play.iso_blocks(),
                &play.dig_marks(),
                &self.terrain,
                &self.camera,
                BIAS_ART,
                BIAS_PROP,
                &mut self.commands,
            );
        }
        // 다 캐서 시든 채집물은 따로 어둡게 (`nexus_sim::gather`)
        let split = play.split_withered(props_layer);
        let props_layer = split.as_ref().map_or(props_layer, |(fresh, _)| fresh);
        terrain::build_props(
            props_layer,
            height_map,
            &self.terrain,
            &self.camera,
            BIAS_PROP,
            elevate,
            Some(&self.models),
            &mut self.commands,
        );
        if let Some((_, withered)) = &split {
            terrain::build_props_tinted(
                withered,
                height_map,
                &self.terrain,
                &self.camera,
                BIAS_PROP,
                elevate,
                WITHERED_TINT,
                Some(&self.models),
                &mut self.commands,
            );
        }
        if let Some((_, props)) = &backdrop_layers {
            terrain::build_props(
                props,
                height_map,
                &self.terrain,
                &self.camera,
                BIAS_PROP,
                elevate,
                Some(&self.models),
                &mut self.commands,
            );
        }
        play.build_raised_items(px, &mut self.commands);
        if let Some(sprites) = &self.sprites {
            play.build_objects(
                alpha,
                px,
                sprites,
                &self.models,
                &mut self.joints,
                &mut self.commands,
            );
        }

        self.commands
            .push(RenderCommand::SetLayer(DrawLayer::Overlay));
        // 맵 밖 안개 — 배경의 지면·나무 위에 (체력 막대·UI 보다는 아래).
        if let Some(b) = &backdrop {
            backdrop::fog(height_map, &self.camera, b, 0.0, &mut self.commands);
        }
        // 스킬 조준 마커 (K2) — 직선 띠·장판 원, 땅을 따라.
        play.build_aim_marker(px, &mut self.commands);
        // 시트가 없으면(로드 실패) 기본 칸 높이 48px 를 기준으로 막대를 띄운다.
        play.build_overlay(
            alpha,
            px,
            self.sprites.as_ref(),
            &self.models,
            &mut self.commands,
        );

        // 화면(UI)은 맨 마지막 — 화면 좌표라 카메라를 따라가지 않는다 (P5).
        self.build_screen_commands(viewport);
    }

    /// 화면(UI)을 그린다 — 플레이 중이면 HUD, 위젯 편집기가 열려 있으면 편집 중인 화면.
    ///
    /// 기준 크기는 **씬을 그리는 사각형**이다 (에디터에서는 패널 사이 영역).
    fn build_screen_commands(&mut self, viewport: Option<[u32; 4]>) {
        // 편집 중인 위젯 배치를 먼저 반영한다 — 고치는 즉시 화면에 보이게 (P7).
        self.screen_editor.apply(&mut self.screens);
        if !self.screens.ready() {
            return;
        }
        let editing = self.screen_editor.is_open();
        let mut ids: Vec<String> = Vec::new();
        match self.shell.as_ref() {
            // 레벨이 정한 화면 스택 — 바탕(HUD·메뉴) 위에 겹친 창들.
            Some(shell) => ids.extend(shell.screens.iter().cloned()),
            // 셸 없이 플레이하는 경우는 없지만, 있더라도 HUD 는 보여 준다.
            None if self.play.is_some() => ids.push(String::from(HUD_SCREEN)),
            None => {}
        }
        // 편집 중인 화면은 플레이 중이 아니어도 보여 준다 (메인 화면·설정 화면).
        if let Some(id) = self.screen_editor.preview_screen()
            && !ids.iter().any(|x| x == id)
        {
            ids.push(id.to_owned());
        }
        if ids.is_empty() {
            return;
        }
        let mut values = self.screen_values(self.show_items || editing);
        // 3D 미리보기의 자세를 이번 프레임 관절 묶음에 붙인다
        for look in [values.look.as_mut(), values.player.as_mut()]
            .into_iter()
            .flatten()
        {
            if !look.pose.is_empty() {
                look.joints = u32::try_from(self.joints.len()).ok();
                self.joints.append(&mut look.pose);
            }
        }
        if let Some(p) = &self.pending_level {
            values.loading = (p.elapsed.as_millis() as u32, p.min.as_millis() as u32);
        }
        let size = self.screen_size(viewport);
        // 화면마다 열린 시각 — 새로 뜬 화면만 전환 효과가 돈다 (UI 7단계)
        let now = std::time::Instant::now();
        self.screen_opened.retain(|(id, _)| ids.contains(id));
        for id in &ids {
            if !self.screen_opened.iter().any(|(s, _)| s == id) {
                self.screen_opened.push((id.clone(), now));
            }
        }
        let ages: Vec<(String, f32)> = self
            .screen_opened
            .iter()
            .map(|(id, at)| (id.clone(), now.duration_since(*at).as_secs_f32()))
            .collect();
        let state = screen::DrawState {
            hover: self.ui_hover.as_deref(),
            pressed: self.ui_press.as_deref(),
            selected: self.screen_editor.selected(),
            editing,
            ages: &ages,
        };
        self.screens
            .build_commands(&ids, &values, state, size, &mut self.commands);
    }

    /// 고른 마커마다 회전 핸들 — 화살표 끝에서 이어지는 가는 선 + 마름모. 아무것이나 끌면 고른 것 전부가 돈다.
    fn draw_rotate_handle(&mut self, px: f32) {
        for entity in self.editing.rotatable() {
            if let Some(item) = self
                .scene
                .item(entity)
                .filter(|i| i.kind != scene::ItemKind::Portal)
                .cloned()
            {
                self.draw_one_rotate_handle(&item, px);
            }
        }
    }

    fn draw_one_rotate_handle(&mut self, item: &scene::Item, px: f32) {
        let tip = scene::arrow_tip(item, px);
        let at = scene::rotate_handle_pos(item, px);
        push_segment(
            tip,
            at,
            THIN_LINE_PX * px,
            BIAS_HANDLE,
            SELECT_COLOR,
            &mut self.commands,
        );

        let hot = self.hover == Some(Pick::RotateHandle(item.entity));
        let diamond = std::f32::consts::FRAC_PI_4;
        self.commands.push(RenderCommand::DrawRect {
            center: at,
            size: Vec2::splat(scene::HANDLE_SIZE_PX * px),
            rotation: diamond,
            z: 0.0,
            depth_bias: BIAS_HANDLE,
            color: HANDLE_BORDER,
            uv: UvRect::FULL,
            texture: TextureId::WHITE,
        });
        self.commands.push(RenderCommand::DrawRect {
            center: at,
            size: Vec2::splat((scene::HANDLE_SIZE_PX - 3.0) * px),
            rotation: diamond,
            z: 0.0,
            depth_bias: BIAS_HANDLE + DEPTH_LAYER,
            color: if hot { SELECT_COLOR } else { HANDLE_FILL },
            uv: UvRect::FULL,
            texture: TextureId::WHITE,
        });
    }

    /// 진행 중인 박스 선택 — 반투명 채움 + 테두리. 모든 것 위에 그린다.
    fn draw_box_selection(&mut self) {
        let Some((min, max)) = self.editing.box_rect() else {
            return;
        };
        self.commands.push(RenderCommand::DrawRect {
            center: (min + max) * 0.5,
            size: max - min,
            rotation: 0.0,
            z: 0.0,
            depth_bias: BIAS_BOX,
            color: BOX_FILL,
            uv: UvRect::FULL,
            texture: TextureId::WHITE,
        });
        grid::build_outline(
            &self.camera,
            min,
            max,
            THIN_LINE_PX,
            BIAS_BOX + DEPTH_LAYER,
            SELECT_COLOR,
            &mut self.commands,
        );
    }

    /// 존 경계선 — 지면 층.
    fn draw_zone_bounds(&mut self) {
        let zone = self.scene.zone;
        let selected = self.editing.is_selected(Target::Zone);
        let hovered = matches!(self.hover, Some(Pick::ZoneHandle(_)));

        let (color, thick) = if selected {
            (SELECT_COLOR, 2.5)
        } else if hovered {
            ([0.55, 0.75, 1.0, 1.0], 2.5)
        } else {
            (ZONE_BOUNDS_COLOR, 2.0)
        };
        grid::build_outline(
            &self.camera,
            zone.min,
            zone.max,
            thick,
            BIAS_ZONE,
            color,
            &mut self.commands,
        );
    }

    /// 존 크기 조절 핸들 — 표시 층. 스프라이트에 가리면 잡을 수 없다.
    fn draw_zone_handles(&mut self, px: f32) {
        let zone = self.scene.zone;
        if !self.editing.is_selected(Target::Zone) {
            return;
        }
        // 핸들 8개 — 어두운 테두리 + 밝은 속. 호버 중인 핸들은 강조색.
        for handle in Handle::CORNERS.into_iter().chain(Handle::EDGES) {
            let at = zone.handle_pos(handle);
            let fill = if self.hover == Some(Pick::ZoneHandle(handle)) {
                SELECT_COLOR
            } else {
                HANDLE_FILL
            };
            self.commands.push(RenderCommand::DrawRect {
                rotation: 0.0,
                center: at,
                size: Vec2::splat(scene::HANDLE_SIZE_PX * px),
                z: 0.0,
                depth_bias: BIAS_HANDLE,
                color: HANDLE_BORDER,
                uv: UvRect::FULL,
                texture: TextureId::WHITE,
            });
            self.commands.push(RenderCommand::DrawRect {
                rotation: 0.0,
                center: at,
                size: Vec2::splat(8.0 * px),
                z: 0.0,
                depth_bias: BIAS_HANDLE + DEPTH_LAYER,
                color: fill,
                uv: UvRect::FULL,
                texture: TextureId::WHITE,
            });
        }
    }

    /// 이번 프레임에 캡처를 걸어야 하면 렌더러에 요청한다.
    fn schedule_capture(&mut self) {
        if self.pending_shot.is_some() {
            return;
        }

        let request = match &self.auto_shot {
            Some(plan) if self.frame_index >= plan.at_frame => Some((plan.path.clone(), true)),
            _ if self.manual_shot_requested => Some((screenshot::manual_path(), false)),
            _ => None,
        };
        let Some((path, exit_after)) = request else {
            return;
        };
        self.manual_shot_requested = false;
        if exit_after {
            self.auto_shot = None;
        }

        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        match renderer.request_capture() {
            Ok(()) => self.pending_shot = Some((path, exit_after)),
            Err(e) => {
                eprintln!("스크린샷 요청 실패: {e}");
                self.exit_requested |= exit_after;
            }
        }
    }

    /// 캡처 결과가 나왔으면 PNG 로 저장한다.
    fn collect_capture(&mut self) {
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        let Some(result) = renderer.take_capture() else {
            return;
        };
        let Some((path, exit_after)) = self.pending_shot.take() else {
            return;
        };

        match result.map_err(|e| e.to_string()).and_then(|capture| {
            screenshot::save_png(&path, &capture)
                .map(|()| capture)
                .map_err(|e| e.to_string())
        }) {
            Ok(capture) => println!(
                "스크린샷 저장 — {} ({}x{}, frame {})",
                path.display(),
                capture.width,
                capture.height,
                self.frame_index
            ),
            Err(e) => eprintln!("스크린샷 실패 ({}): {e}", path.display()),
        }

        self.exit_requested |= exit_after;
    }

    /// 프로젝트 데이터를 읽는다 — 작업 디렉터리가 프로젝트 루트여야 한다 (`project::enter`).
    /// 시작할 때 한 번, 또는 프로젝트 브라우저에서 고른 뒤 한 번.
    fn load_project(&mut self) {
        let Some(mut owned) = self.renderer.take() else {
            return;
        };
        let renderer = &mut owned;
        self.pending_view = Some(ViewRequest::Zone);
        // 선택(NEXUS_SELECT)은 이름으로 찾으므로 존을 먼저 읽는다.
        if let Some(path) = std::env::var_os(ENV_ZONE) {
            self.open_zone(PathBuf::from(path));
        }
        self.apply_env_camera();
        self.apply_env_selection();
        self.script = Script::from_env();

        // 게임 데이터 — 액터 타입 목록(인스펙터)과 타입별 시트 경로가 여기서 나온다.
        // 그림은 여기서 GPU 에 한 번 올린다 — 시트를 갈아끼우면 다시 시작해야 반영된다
        // (텍스처 해제 API 가 없어 매번 올리면 쌓인다).
        let mut warnings = Vec::new();
        let sources = match GameData::load() {
            Ok(data) => {
                let sources = data.sprite_sources();
                self.data = Some(data);
                sources
            }
            Err(e) => {
                warnings.push(format!("게임 데이터를 읽지 못해 기본값을 씁니다 — {e}"));
                SpriteSources::default()
            }
        };
        // 실패해도 에디터는 돌아간다 — 마커가 지면 사각형만 남을 뿐이다.
        match SpriteLibrary::load(renderer, &sources, &mut warnings) {
            Ok(s) => self.sprites = Some(s),
            Err(e) => warnings.push(format!("스프라이트 시트 로드 실패: {e}")),
        }
        // 3D 모델 — 시점마다 시트 대신 쓰는 것. 실패한 모델의 액터는 시트로 그려진다.
        let model_sources = self
            .data
            .as_ref()
            .map(GameData::model_sources)
            .unwrap_or_default();
        self.models = ModelLibrary::load(renderer, &model_sources, &mut warnings);
        // 지형 그림(타일 아트·건물). 실패하면 그림 없이 돈다 — 규칙 색만 보인다.
        match Terrain::load(renderer) {
            Ok(t) => {
                warnings.extend(
                    t.missing
                        .iter()
                        .map(|m| format!("지형 그림 일부를 빼고 읽었습니다 — {m}")),
                );
                self.terrain = t;
            }
            Err(e) => warnings.push(format!("지형 그림을 읽지 못했습니다 — {e}")),
        }
        // UI 테마·화면 파일. 실패하면 화면 없이 돈다 (에디터 패널은 그대로 보인다).
        let (screens, ui_warnings) = Screens::load(renderer);
        self.screens = screens;
        warnings.extend(ui_warnings);
        // 레벨 목록·프로젝트 설정 (P7). 없어도 F5 로 지금 씬을 플레이할 수 있다.
        let (levels, level_warnings) = Levels::load();
        self.levels = levels;
        warnings.extend(level_warnings);
        // 존을 따로 열지 않았으면 시작 레벨의 존을 연다 — 언리얼이 기본 에디터 맵을 여는 것처럼.
        // 시작 레벨이 존 없는 메뉴 레벨이면 빈 씬 그대로.
        if self.zone_path.is_none()
            && let Some(zone) = self
                .levels
                .level(self.levels.startup())
                .and_then(|l| l.zone.clone())
        {
            self.open_zone(PathBuf::from(zone));
        }
        for warning in warnings {
            self.notify(warning, true);
        }

        println!(
            "기본 존 로드 — 경계 {:?}~{:?} m, 마커 {}개",
            self.scene.zone.min.to_array(),
            self.scene.zone.max.to_array(),
            self.scene.items.len()
        );

        self.renderer = Some(owned);
    }

    /// 다른 프로젝트로 — 에디터를 프로젝트 브라우저로 다시 띄우고 이 창을 닫는다 (`project::relaunch`).
    /// 저장하지 않은 존이 있으면 막는다 — 다시 띄우면 사라진다.
    fn switch_project(&mut self) {
        if self.editing.history().state_id() != self.saved_state {
            self.notify(
                String::from("저장하지 않은 변경이 있습니다 — 존을 저장한 뒤 프로젝트를 바꾸세요"),
                true,
            );
            return;
        }
        match project::relaunch(None) {
            Ok(()) => self.exit_requested = true,
            Err(e) => self.notify(e, true),
        }
    }

    /// 프로젝트 브라우저 프레임 — 프로젝트를 고르면 그 자리에서 열고 에디터로 넘어간다.
    fn render_launcher(&mut self) {
        let (Some(ui), Some(target), Some(launcher)) = (
            self.ui.as_mut(),
            self.target.as_ref(),
            self.launcher.as_mut(),
        ) else {
            return;
        };
        let (mut frame, chosen) = ui.run_launcher(target, launcher);
        self.texture_carry.apply_to(&mut frame);
        let mut ui_frame = Some(frame);
        self.commands.clear();
        self.joints.clear();
        self.schedule_capture();
        if let Some(renderer) = self.renderer.as_mut()
            && let Err(e) = draw(renderer, &self.commands, &self.joints, &mut ui_frame)
        {
            eprintln!("프레임 스킵: {e}");
        }
        if let Some(frame) = ui_frame {
            self.texture_carry.stash(frame);
        }
        self.collect_capture();

        if let Some(dir) = chosen {
            match project::enter(&dir) {
                Ok(dir) => {
                    println!("프로젝트 — {}", dir.display());
                    self.launcher = None;
                    self.load_project();
                }
                Err(e) => {
                    if let Some(launcher) = self.launcher.as_mut() {
                        launcher.fail(e);
                    }
                }
            }
        }
    }
}

impl App for Editor {
    fn init(&mut self, target: &WindowTarget) -> Result<(), String> {
        let (sounds, note) = sound::Sounds::open();
        self.sounds = sounds;
        if let Some(note) = note {
            println!("{note}");
        }
        let (width, height) = target.size();

        // WindowTarget 은 Clone + Send + Sync + 'static 이므로 wgpu 서피스 타깃으로
        // 그대로 넘길 수 있다. 플랫폼 분기는 wgpu 내부에 있다.
        let renderer =
            WgpuRenderer::new(target.clone(), width, height).map_err(|e| e.to_string())?;

        let info = renderer.device_info();
        println!(
            "렌더러 초기화 — {} | {:?} | {} | {}x{} @ {:.2}x",
            info.name,
            info.backend,
            if info.is_integrated {
                "통합 GPU"
            } else {
                "외장 GPU"
            },
            width,
            height,
            target.scale_factor(),
        );

        let ui = EditorUi::new(target, renderer.max_texture_side());
        println!("{}", ui.font_note());

        self.camera.viewport = (width, height);
        self.renderer = Some(renderer);
        self.ui = Some(ui);
        self.target = Some(target.clone());

        // 프로젝트 브라우저가 떠 있으면 아직 읽을 데이터가 없다 — 고른 뒤에 `load_project`.
        if self.launcher.is_none() {
            self.load_project();
        }

        self.auto_shot = screenshot::plan_from_env();
        if let Some(plan) = &self.auto_shot {
            println!(
                "자동 스크린샷 — frame {} → {}",
                plan.at_frame,
                plan.path.display()
            );
        }
        Ok(())
    }

    fn window_event(&mut self, target: &WindowTarget, event: &WindowEvent) -> bool {
        self.ui
            .as_mut()
            .is_some_and(|ui| ui.on_window_event(target, event))
    }

    fn fixed_update(&mut self, dt: Duration, _input: &Input) {
        if std::mem::take(&mut self.game_start_pending) {
            let id = self.levels.startup().to_owned();
            self.open_level(&id);
        }
        self.ticks += 1;
        // 애니메이션은 여기서만 진행한다 — 렌더 프레임에서 진행하면
        // 프레임레이트에 따라 속도가 달라진다.
        if let Some(sprites) = self.sprites.as_mut() {
            sprites.advance(dt);
        }
        // 캐릭터 만들기·플레이어 외형 (C3) — 시트를 올리고 미리보기를 걷게 한다.
        self.prepare_looks();
        if let (Some((creator, ..)), Some(sprites)) = (self.making.as_mut(), self.sprites.as_ref())
            && let Some(look) = creator.resolved()
            && let Some((body, ..)) = sprites.look_parts(&look, &[], None)
        {
            creator.animator.advance(body.anim(), dt);
        }
        // 플레이 중이면 시뮬레이션이 여기서 돈다 — 게임 규칙은 20Hz 고정 timestep 에서만 진행한다.
        // 에디터 조작(카메라·선택·편집)은 뷰·저작 작업이므로 UI 프레임에서 처리한다.
        // 일시정지 화면이 떠 있으면 시뮬레이션을 멈춘다 (화면·애니메이션은 계속 돈다).
        // 로딩 화면의 시계도 시뮬레이션 시계로 잰다 (렌더 프레임과 무관하게 같은 속도로).
        if let Some(p) = self.pending_level.as_mut() {
            p.elapsed += dt;
        }
        let paused = self.shell.as_ref().is_some_and(|s| s.paused);
        let mut travel = None;
        if let Some(play) = self.play.as_mut().filter(|_| !paused) {
            play.tick(dt, self.sprites.as_ref());
            play.advance_models(dt, &self.models);
            travel = play.take_travel();
            // 스크립트 오류는 콘솔만이 아니라 상태 바에도 — 창만 보는 사람도 알 수 있게.
            let sounds = play.take_sounds();
            for alert in play.take_alerts() {
                self.notify(alert, true);
            }
            for path in sounds {
                if let Some(e) = self.sounds.play(&path) {
                    self.notify(e, true);
                }
            }
        }
        if let Some((level, pos)) = travel {
            self.travel_to(&level, pos);
        }
    }

    fn render(&mut self, alpha: f32) {
        self.frame_index += 1;
        self.update_fps();
        if self.launcher.is_some() {
            self.render_launcher();
            return;
        }

        let (mut ui_frame, viewport) = match self.run_ui() {
            Some((frame, actions)) => {
                self.apply_actions(&actions);
                (Some(frame), actions.viewport_px)
            }
            None => (None, None),
        };
        self.sync_npc_screen();
        self.sync_craft_screen();
        self.run_open_hooks();
        // 뷰포트가 확정된 뒤여야 배율이 맞는다.
        if viewport.is_some() {
            self.follow_player(alpha);
            // 생성 월드 — 카메라에 보이지 않는 슬롯만 붙인다(생기는 순간이 화면에 나오지 않게).
            let view = self.camera.visible_bounds();
            if let Some(play) = self.play.as_mut() {
                play.grow_world(view);
            }
        }

        // 값에서 오는 글(NPC 창·직업 이름)의 글자도 굽는다 (R4b).
        let values = self.screen_values(self.show_items);
        self.screens.note_values(&values);
        // 화면 문구에 새 글자(편집기에서 타이핑한 한글 등)가 생겼으면 글자 아틀라스를
        // 다시 굽는다 — 프레임 바깥에서 텍스처를 올려야 하므로 그리기 전에 한다.
        let (font_warning, image_warnings) = match self.renderer.as_mut() {
            Some(renderer) => (
                self.screens.ensure_text_glyphs(renderer),
                // 그림 위젯의 그림도 같은 이유로 여기서 — 처음 보는 경로만 올린다.
                self.screens.ensure_images(renderer),
            ),
            None => (None, Vec::new()),
        };
        if let Some(e) = font_warning {
            self.notify(e, true);
        }
        for e in image_warnings {
            self.notify(e, true);
        }
        // 맵 조각 칸 그림 — 다른 존을 열었으면 갈아 끼운다. 텍스처라 프레임 바깥에서.
        if let Some(renderer) = self.renderer.as_mut()
            && let Err(e) = self.map_art.sync(renderer, self.scene.map.as_ref())
        {
            self.notify(
                format!("맵 조각 그림을 읽지 못함 — 도형으로 그린다: {e}"),
                true,
            );
        }

        self.build_commands(viewport, alpha);
        self.schedule_capture();

        if let Some(renderer) = self.renderer.as_mut()
            && let Err(e) = draw(renderer, &self.commands, &self.joints, &mut ui_frame)
        {
            eprintln!("프레임 스킵: {e}");
        }
        // 로딩 화면이 화면에 나간 뒤에 레벨을 연다.
        self.finish_pending_level();

        // 그리지 못한 UI 프레임(최소화 등)의 텍스처 변경분은 다음 프레임으로 넘긴다.
        if let Some(frame) = ui_frame {
            self.texture_carry.stash(frame);
        }

        self.collect_capture();
    }

    fn resize(&mut self, width: u32, height: u32) {
        // 카메라 뷰포트는 UI 가 매 프레임 실제 씬 영역으로 다시 설정한다.
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.resize(width, height);
        }
    }

    fn should_exit(&self) -> bool {
        self.exit_requested
    }

    fn shutdown(&mut self) {
        // 창을 닫는 것도 정상 종료다 — 플레이 중이면 진행 상황을 저장한다 (P3-4). 생성 월드는 저장하지 않는다.
        if let Some(session) = self.play.take() {
            self.save_game(&session, false);
        }
        println!(
            "종료 — 총 {} tick, 마커 {}, 선택 {}, 마지막 프레임 쿼드 {}",
            self.ticks,
            self.scene.items.len(),
            self.editing.selection().len(),
            self.renderer
                .as_ref()
                .map_or(0, WgpuRenderer::last_quad_count),
        );
        // egui 텍스처가 렌더러보다 먼저 사라지도록 UI 부터 정리한다.
        self.ui = None;
        // wgpu 는 Drop 에서 GPU 유휴 대기 후 자원을 해제한다.
        self.renderer = None;
    }
}

/// 횡스크롤 카메라 중심 — 플레이어를 화면 아래쪽 1/3 쯤에 두고(위쪽 발판이 더 보이게),
/// 보이는 범위(`half` = 반 폭·반 높이)가 존 `[min, max]` 를 벗어나지 않게 민다.
/// 존이 화면보다 작은 축은 존 가운데에 둔다.
fn side_camera_center(at: Vec2, half: Vec2, min: Vec2, max: Vec2) -> Vec2 {
    let want = Vec2::new(at.x, at.y + half.y * 0.35);
    let axis = |v: f32, h: f32, lo: f32, hi: f32| {
        if hi - lo <= h * 2.0 {
            (lo + hi) * 0.5
        } else {
            v.clamp(lo + h, hi - h)
        }
    };
    Vec2::new(
        axis(want.x, half.x, min.x, max.x),
        axis(want.y, half.y, min.y, max.y),
    )
}

#[cfg(test)]
mod side_camera_tests {
    use super::*;

    #[test]
    fn the_side_camera_stays_inside_the_zone() {
        let (min, max) = (Vec2::new(-40.0, -4.0), Vec2::new(40.0, 24.0));
        let half = Vec2::new(17.0, 10.0);
        // 마을 왼쪽 끝 — 왼쪽 벽 밖·땅 밑을 보이지 않는다.
        let c = side_camera_center(Vec2::new(-38.0, 0.0), half, min, max);
        assert_eq!(c.x, -40.0 + 17.0);
        assert_eq!(c.y, -4.0 + 10.0);
        // 가운데·높은 곳은 따라간다 (위로 조금 더 보이게).
        let c = side_camera_center(Vec2::new(0.0, 7.0), half, min, max);
        assert_eq!(c, Vec2::new(0.0, 7.0 + 3.5));
        // 존이 화면보다 작은 축은 가운데.
        let c = side_camera_center(
            Vec2::ZERO,
            Vec2::new(30.0, 20.0),
            Vec2::splat(-8.0),
            Vec2::splat(8.0),
        );
        assert_eq!(c, Vec2::ZERO);
    }
}

/// 마커의 방향 화살표.
///
/// 마커 안쪽 구간은 어두운 색(마커 색 위에서 보이도록), 바깥 구간과 촉은 마커 색
/// (어두운 배경 위에서 보이도록)으로 그린다. 굵기·촉 크기는 화면 픽셀 기준이다.
fn draw_arrow(item: &scene::Item, px: f32, out: &mut Vec<RenderCommand>) {
    const THICK_PX: f32 = 2.0;
    const HEAD_PX: f32 = 6.0;
    /// 촉 날개가 화살표 반대쪽으로 벌어진 각도.
    const HEAD_SPREAD: f32 = 2.5;

    let dir = units::heading_to_dir(item.orientation);
    let edge = item.pos + dir * scene::marker_half_extent(item, px);
    let tip = scene::arrow_tip(item, px);
    let color = item.kind.color();

    push_segment(item.pos, edge, THICK_PX * px, BIAS_ARROW, ARROW_INNER, out);
    push_segment(edge, tip, THICK_PX * px, BIAS_ARROW, color, out);
    for side in [HEAD_SPREAD, -HEAD_SPREAD] {
        let wing = tip + units::heading_to_dir(item.orientation + side) * HEAD_PX * px;
        push_segment(tip, wing, THICK_PX * px, BIAS_ARROW, color, out);
    }
}

/// 스폰 영역 — 반경 원과 마리마다의 자리 (무리일 때만). 플레이 때 서는 자리 그대로다.
/// 포털 (R6) — 구역 원과, 같은 존 안으로 보내면 도착 자리까지의 선.
fn draw_portal(item: &scene::Item, px: f32, out: &mut Vec<RenderCommand>) {
    let color = item.kind.color();
    push_ring(item.pos, item.size * 0.5, 2.0 * px, BIAS_MARKER, color, out);
    if item.portal.level.is_empty() {
        let [r, g, b, _] = color;
        push_segment(
            item.pos,
            item.portal.to,
            THIN_LINE_PX * px,
            BIAS_MARKER,
            [r, g, b, 0.45],
            out,
        );
        push_ring(
            item.portal.to,
            0.3,
            THIN_LINE_PX * px,
            BIAS_MARKER,
            [r, g, b, 0.8],
            out,
        );
    }
}

/// 지면에 눕는 원 — 선분 여러 개.
pub(crate) fn push_ring(
    center: Vec2,
    radius: f32,
    thick: f32,
    depth_bias: f32,
    color: [f32; 4],
    out: &mut Vec<RenderCommand>,
) {
    push_ring_at(center, radius, thick, 0.0, depth_bias, color, out);
}

/// [`push_ring`] 을 높이 `z`(m) 의 땅에.
pub(crate) fn push_ring_at(
    center: Vec2,
    radius: f32,
    thick: f32,
    z: f32,
    depth_bias: f32,
    color: [f32; 4],
    out: &mut Vec<RenderCommand>,
) {
    const SEGMENTS: usize = 40;
    let at = |i: usize| {
        #[allow(clippy::cast_precision_loss)]
        let a = i as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
        center + Vec2::new(a.cos(), a.sin()) * radius
    };
    for i in 0..SEGMENTS {
        push_segment_at(at(i), at(i + 1), thick, z, depth_bias, color, out);
    }
}

fn draw_spawn_area(item: &scene::Item, px: f32, out: &mut Vec<RenderCommand>) {
    const SEGMENTS: usize = 48;
    let area = item.spawn;
    if item.kind == scene::ItemKind::PlayerSpawn || (area.count <= 1 && area.radius <= 0.0) {
        return;
    }
    let [r, g, b, _] = item.kind.color();
    let faint = [r, g, b, 0.45];
    if area.radius > 0.0 {
        let at = |i: usize| {
            #[allow(clippy::cast_precision_loss)]
            let a = i as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
            item.pos + Vec2::new(a.cos(), a.sin()) * area.radius
        };
        for i in 0..SEGMENTS {
            push_segment(at(i), at(i + 1), THIN_LINE_PX * px, BIAS_MARKER, faint, out);
        }
    }
    let dot = 7.0 * px;
    for p in area.points(item.pos) {
        out.push(RenderCommand::DrawRect {
            center: p,
            size: Vec2::splat(dot),
            rotation: std::f32::consts::FRAC_PI_4,
            z: 0.0,
            depth_bias: BIAS_MARKER,
            color: [r, g, b, 0.8],
            uv: UvRect::FULL,
            texture: TextureId::WHITE,
        });
    }
}

/// `a` 에서 `b` 까지 굵기 `thick` 의 선분 (회전된 사각형 하나).
pub(crate) fn push_segment(
    a: Vec2,
    b: Vec2,
    thick: f32,
    depth_bias: f32,
    color: [f32; 4],
    out: &mut Vec<RenderCommand>,
) {
    push_segment_at(a, b, thick, 0.0, depth_bias, color, out);
}

/// [`push_segment`] 을 높이 `z`(m) 의 땅에 — 아이소 언덕 위.
pub(crate) fn push_segment_at(
    a: Vec2,
    b: Vec2,
    thick: f32,
    z: f32,
    depth_bias: f32,
    color: [f32; 4],
    out: &mut Vec<RenderCommand>,
) {
    let d = b - a;
    let len = d.length();
    if len <= f32::EPSILON {
        return;
    }
    out.push(RenderCommand::DrawRect {
        center: (a + b) * 0.5,
        // 양 끝을 굵기의 절반씩 늘려 꺾이는 곳(촉)에 틈이 생기지 않게 한다
        size: Vec2::new(len + thick, thick),
        rotation: units::dir_to_heading(d),
        z,
        depth_bias,
        color,
        uv: UvRect::FULL,
        texture: TextureId::WHITE,
    });
}

/// 월드 생성 레벨의 플레이 씬 — `data/worldgen.ron` 의 규칙으로 처음 슬롯을 놓거나, 같은 존의 저장이
/// 생성 월드를 가졌으면 그 슬롯들을 그대로 다시 놓는다. 칸 크기는 레벨의 존 파일을 따른다.
fn generated_world(
    tile_size: f32,
    save: Option<&save_file::SaveData>,
    zone: &str,
) -> Result<(worldgen::GenWorld, Scene), String> {
    let rules = worldgen::load()?;
    let mut world = worldgen::GenWorld::new(rules, tile_size);
    let mut map = world.empty_map();
    match save
        .filter(|s| s.zone == zone)
        .and_then(|s| s.world.as_ref())
    {
        Some(saved) => world.restore(saved, &mut map)?,
        None => world.start(&mut map),
    }
    let scene = worldgen::scene(&world, map);
    Ok((world, scene))
}

/// 한 프레임을 그린다. 프레임 생명주기를 한 곳에 모아 중간 반환 시에도
/// `end_frame` 누락이 눈에 띄게 한다.
///
/// `ui` 는 실제로 렌더러에 넘겼을 때만 비워진다. 프레임을 건너뛰면 그대로 남아
/// 호출자가 텍스처 변경분을 보관할 수 있다.
fn draw(
    renderer: &mut WgpuRenderer,
    commands: &[RenderCommand],
    joints: &[nexus_core::Mat4],
    ui: &mut Option<UiFrame>,
) -> Result<(), RenderError> {
    // 최소화·가려짐 상태는 오류가 아니라 정상적인 건너뛰기다.
    if renderer.begin_frame()? == FrameStatus::Skipped {
        return Ok(());
    }
    renderer.set_joints(joints)?;
    for &cmd in commands {
        renderer.submit(cmd)?;
    }
    if let Some(frame) = ui.take() {
        renderer.submit_ui(frame)?;
    }
    renderer.end_frame()
}

/// 플레이를 시작할 때 저장 칸을 어떻게 쓸지.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SaveChoice {
    /// 저장이 있으면 이어 하기 창으로 묻는다 (F5).
    Ask,
    /// 저장이 있으면 이어 한다 (레벨 열기·스크립트).
    Continue,
    /// 저장을 쓰지 않는다.
    Fresh,
}
