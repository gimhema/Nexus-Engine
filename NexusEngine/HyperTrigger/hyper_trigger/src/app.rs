//! 앱 — 프로젝트 브라우저, 그리고 **뷰 + 프롬프트 창**.
//!
//! ```text
//! ┌ 파일 · 편집 · 플레이 ──────────────────────────────┐
//! │                                   │ 프롬프트       │
//! │            3D 뷰                  │  요청·요약 기록 │
//! │   관찰(자유 카메라) ⇄ 플레이(F5)  │                │
//! │                                   │ [입력칸] 보내기 │
//! └───────────────────────────────────┴────────────────┘
//! ```
//!
//! | | |
//! |---|---|
//! | 관찰 | 시뮬레이션이 멈춘 월드를 자유 카메라로 본다 — 오른쪽 버튼 끌기로 둘러보기, WASD·QE 이동, Shift 빠르게 |
//! | 플레이 | F5 — 게임의 메인 화면부터, Shift+F5 — 바로 전투. 처음 상태로 다시 세운다. Esc 로 일시정지, 끝나면 R 로 다시 |
//! | 게임 UI | [`crate::game_ui`] — 프로젝트 `ui/` 의 화면. 커서 잠금과 멈춤은 열린 화면이 정한다. F6 으로 다시 읽기 |
//! | 프롬프트 | 보내면 지금 게임을 고친 명세가 돌아온다 — 한 번이 되돌리기 한 단계([`crate::project::Project`]) |
//! | 입력 | 게임 조작은 플랫폼 입력(`Input`)으로만 받는다. 글자를 치는 중(egui 가 키보드를 쓰는 중)이면 받지 않는다 |
//!
//! 창 없이 확인하기 (환경변수):
//!
//! | 변수 | |
//! |---|---|
//! | `HT_PROJECT=<폴더>` | 이 프로젝트를 연다 (`--project` 와 같다) |
//! | `HT_PLAY=1` | 열자마자 플레이 (메인 화면 없이) |
//! | `HT_UI_SCREEN=<이름>` | `HT_PLAY` 와 함께 — 이 게임 화면을 띄운다 (main_menu·pause·settings·result) |
//! | `HT_PICK=w50,s1,p2,c1` | `HT_UI_SCREEN` 이 보관함 화면일 때 — 무기 · 부품 칸 · 부품 · 조합을 고른다 |
//! | `HT_TURN=<도>` | 플레이 시작 시 시점을 이만큼 돌린다 (+ 가 왼쪽) |
//! | `HT_FIRE=1` · `HT_AIM=1` | 플레이 중 계속 쏜다 · 계속 정조준 |
//! | `HT_WEAPON=3` · `HT_WEAPON=1,2` | 플레이 시작에 그 번호의 무기를 든다 · 1.5초마다 번갈아 든다 (반응 확인용) |
//! | `HT_LEVEL=8` | 전리품이 있는 게임을 그 레벨로 시작한다 (저장되니 시험용 설정 폴더로) |
//! | `HT_LOOT=1` | 전리품이 있는 게임에서 플레이를 시작하면 앞에 전설 무기를 하나 놓는다 |
//! | `HT_SPRINT=1` · `HT_JUMP=1` · `HT_GRAPPLE=1` | 계속 앞으로 달린다 · 점프를 누르고 있는다 · 플레이 시작에 그래플을 한 번 건다 (`HT_DODGE=1` 은 뒤로 한 번 회피) |
//! | `HT_CROUCH=1` · `HT_JUMP=tap` | 앉아 있는다(`HT_SPRINT` 와 함께면 달리다가 미끄러진다) · 한 번만 짧게 뛴다(난간 앞이면 매달린다) |
//! | `HT_MAP=<맵>` · `HT_SPAWN=<스폰>` · `HT_AT=x,y,방향` | 월드맵 프로젝트에서 여는 맵 · 스폰 · 세울 자리(도) |
//! | `HT_SCREENSHOT=out.png` · `HT_SCREENSHOT_FRAME=30` | 그 프레임을 PNG 로 저장하고 끝낸다 |
//! | `HT_PERF=1` · `HT_PERF_LOG=perf.csv` | 성능 표시를 켜고 시작 · 1초마다 CSV 한 줄 (저사양 기계 측정용) |
//! | `HT_QUALITY=low\|high` · `HT_DYNRES=0` · `HT_SCALE=0.6` | 품질 강제 · 동적 해상도 끔 · 렌더 배율 고정 |
//! | `HT_TEXTURE=0` | 표면 텍스처 없이 단색으로 (비교용 — 보기 메뉴의 「표면 텍스처」와 같다) |
//! | `HT_MUTE=1` · `HT_SOUND_LOG=1` | 소리 없이 · 낸 소리의 이름과 좌우 크기를 콘솔에 적는다(스크린샷 자동 실행처럼 소리가 꺼져 있어도) |
//! | `HT_STYLE=0` | 명세가 코믹이어도 부드러운 명암으로 (비교용 — 보기 메뉴의 「코믹 화풍」과 같다) |

use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use nexus_core::{Camera3d, Vec2, Vec3};
use nexus_platform::winit::window::CursorGrabMode;
use nexus_platform::{App, Input, KeyCode, MouseButton, WindowEvent, WindowTarget};
use nexus_render::{FrameStatus, MeshId, RenderCommand, RenderError, Renderer, TextureId};
use nexus_render_wgpu::{TextureCarry, UiFrame, WgpuRenderer, egui};
use nexus_ui::UiInput;

use crate::armory::{Act, Armory};
use crate::audio::SoundBank;
use crate::bake::{self, BakeInput, ProbeGrid};
use crate::difficulty::Difficulties;
use crate::dungeons::Dungeons;
use crate::field::{Mark, REACH};
use crate::game_ui::{self, Command, GameUi};
use crate::generate::{GenEvent, Generator};
use crate::launcher::Launcher;
use crate::level::{Level, WorldSet};
use crate::loot::{Arsenal, LootTable};
use crate::models::ModelLibrary;
use crate::nest::{self, NestTable};
use crate::options::OptionTable;
use crate::parts::PartTable;
use crate::perf::{self, DynamicResolution, FrameMeter, FrameStats, Quality};
use crate::progress::EventTable;
use crate::project::{self, Project, Turn};
use crate::render::{self, Meshes};
use crate::settings::Settings;
use crate::sim::bosses::BossTable;
use crate::sim::dungeon;
use crate::sim::posts::{Post, PostKind};
use crate::sim::tools::Device;
use crate::sim::tools::MOST;
use crate::sim::{Controls, EYE_HEIGHT, State, World};
use crate::spec::{Rarity, WeaponSpec};
use crate::surface;
use crate::traits::TraitTable;
use crate::workshop::Use;

/// 오른쪽 프롬프트 창 폭 (논리 포인트).
const PROMPT_WIDTH: f32 = 360.0;
/// 마우스 감도 (라디안 / 픽셀) — 플레이 중에는 설정의 배율을 곱한다.
const LOOK_SENSITIVITY: f32 = 0.0022;
/// 관찰 카메라 속도 (m/s).
const FLY_SPEED: f32 = 12.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Observe,
    Play,
}

/// egui 상태.
struct Ui {
    ctx: egui::Context,
    state: egui_winit::State,
}

impl std::fmt::Debug for Ui {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ui").finish_non_exhaustive()
    }
}

/// UI 가 돌려주는 요청.
#[derive(Debug, Default)]
struct Actions {
    send: bool,
    toggle_play: bool,
    /// 메인 화면 없이 바로 전투로.
    play_now: bool,
    reload_ui: bool,
    restart: bool,
    undo: bool,
    redo: bool,
    save: bool,
    reset_view: bool,
    switch_project: bool,
    quit: bool,
    set_quality: Option<Quality>,
    toggle_dynres: bool,
    toggle_perf: bool,
    toggle_style: bool,
    toggle_texture: bool,
    /// 효과음·배경음악 음량.
    set_volumes: Option<(f32, f32)>,
    save_volumes: bool,
    /// 이 맵을 연다 (맵 메뉴).
    open_map: Option<String>,
    viewport: Option<[u32; 4]>,
}

/// 상태 바 한 줄.
#[derive(Debug, Clone)]
struct Status {
    text: String,
    error: bool,
}

/// 자동 스크린샷 계획.
#[derive(Debug)]
struct Shot {
    path: PathBuf,
    frame: u64,
    requested: bool,
}

/// 게임 UI 가 볼 마우스 — 창 이벤트에서 모아 프레임마다 한 번 넘긴다 (빠른 클릭도 놓치지 않게).
#[derive(Clone, Copy, Debug, Default)]
struct Pointer {
    /// 창 기준 물리 픽셀. 커서가 잠겨 있거나 창 밖이면 `None`.
    pos: Option<Vec2>,
    down: bool,
    pressed: bool,
    released: bool,
}

impl Pointer {
    /// 뷰(`[x, y, 폭, 높이]`) 기준 입력으로 바꾸고 누름·뗌을 비운다.
    fn take(&mut self, [x, y, w, h]: [u32; 4]) -> UiInput {
        UiInput {
            cursor: self
                .pos
                .map(|p| p - Vec2::new(x as f32, y as f32))
                .filter(|p| p.x >= 0.0 && p.y >= 0.0 && p.x < w as f32 && p.y < h as f32),
            left_down: self.down,
            left_pressed: std::mem::take(&mut self.pressed),
            left_released: std::mem::take(&mut self.released),
            wheel: 0.0,
        }
    }
}

/// 창 기준 물리 픽셀 `pos` 의 누름·휠을 에디터 창(메뉴·패널·펼친 메뉴)이 가져가는가.
///
/// egui 의 `egui_wants_pointer_input` 은 쓰지 않는다 — `CentralPanel` 이 남은 자리를 모두 차지해
/// 3D 뷰 위도 "egui 위" 라고 답하고, 그러면 게임 화면의 버튼이 하나도 눌리지 않는다.
fn editor_takes_pointer(ctx: &egui::Context, pos: Option<Vec2>, [x, y, w, h]: [u32; 4]) -> bool {
    if ctx.egui_is_using_pointer() {
        return true;
    }
    let Some(p) = pos else { return false };
    let ppp = ctx.pixels_per_point();
    let in_view =
        p.x >= x as f32 && p.y >= y as f32 && p.x < (x + w) as f32 && p.y < (y + h) as f32;
    !in_view
        || ctx
            .layer_id_at(egui::pos2(p.x / ppp, p.y / ppp))
            .is_some_and(|l| l.order != egui::Order::Background)
}

/// 앱 전체.
#[derive(Debug, Default)]
pub struct HyperApp {
    renderer: Option<WgpuRenderer>,
    target: Option<WindowTarget>,
    ui: Option<Ui>,
    carry: TextureCarry,
    launcher: Option<Launcher>,
    project: Option<Project>,
    world: Option<World>,
    mode: Option<Mode>,
    observe_cam: Camera3d,
    view_cam: Camera3d,
    meshes: Option<Meshes>,
    generator: Generator,
    prompt: String,
    /// 보낸 요청 — 답이 오면 기록에 남긴다.
    pending_prompt: Option<String>,
    fresh: bool,
    status: Option<Status>,
    commands: Vec<RenderCommand>,
    viewport: [u32; 4],
    typing: bool,
    frame: u64,
    shot: Option<Shot>,
    exit: bool,
    seed: u64,
    cursor_locked: bool,
    /// 커서를 막 잠갔다 — 잠그기 전에 쌓인 마우스 이동량을 한 번 버린다 (시점이 튀지 않게).
    drop_look: bool,
    auto_turn: f32,
    auto_fire: bool,
    /// 다음 tick 에 이 무기를 든다 (0 부터) — UI 에서 골랐거나 `HT_WEAPON`(1 부터).
    pick_weapon: Option<usize>,
    /// `HT_WEAPON` 에 여럿을 적었으면 번갈아 들 무기들.
    weapon_cycle: Vec<usize>,
    /// `HT_AIM` — 플레이 중 늘 정조준 (창 없이 확인용).
    auto_aim: bool,
    /// `HT_SPRINT` — 플레이 중 늘 앞으로 달린다 · `HT_GRAPPLE` — 플레이를 시작하면 그래플을 한 번 건다 (창 없이 확인용).
    auto_sprint: bool,
    auto_grapple: bool,
    auto_item: Option<usize>,
    /// 확인용 — 쓸 액티브 칸.
    auto_skill: Option<usize>,
    /// 확인용 — 쓸 도구.
    auto_tool: Option<usize>,
    auto_dodge: bool,
    /// `HT_JUMP` — 플레이 중 점프를 누르고 있는다 (창 없이 벽 타기 확인용).
    auto_jump: bool,
    /// `HT_JUMP=tap` — 한 번만 짧게 뛴다 (난간 매달리기 확인용).
    auto_tap: bool,
    /// `HT_CROUCH` — 플레이 중 앉아 있는다 (창 없이 확인용).
    auto_crouch: bool,
    /// 가진 무기 (전리품이 있는 게임만)와 저장 파일. 보관함은 화면에 보일 모양으로도 들고 있는다.
    arsenal: Option<Arsenal>,
    /// 지역 이벤트 표 — 해방하면 그 자리에서 바꾼다.
    events: Option<EventTable>,
    dungeons: Dungeons,
    arsenal_path: Option<PathBuf>,
    /// 월드의 무기 칸마다 든 무기의 이름표.
    held: Vec<u64>,
    armory: Armory,
    /// `HT_LOOT` — 플레이를 시작하면 앞에 전설 무기를 하나 놓는다 (창 없이 확인용).
    auto_loot: bool,
    /// `HT_LEVEL` — 이 레벨로 시작한다 (창 없이 확인용).
    auto_level: Option<u32>,
    /// 저장하지 않은 경험치가 있으면 마지막으로 저장한 때.
    saved_at: Option<Instant>,
    /// 굽는 중인 일.
    baking: Option<BakeJob>,
    /// 올려 둔 구운 지형과 그 입력 열쇠.
    baked: Vec<BakedMap>,
    // ── 월드맵 ──
    /// 프로젝트에 `worlds/` 가 있으면 그 목록.
    worlds: Option<WorldSet>,
    /// 지금 맵 — 없으면 `game.json` 의 맵 하나.
    level: Option<Level>,
    /// 지금 명세의 굽기 열쇠.
    bake_key: String,
    /// 마지막 굽기 결과 한 줄 (성능 표시).
    bake_note: String,
    // ── 성능 ──
    quality: Quality,
    dynres: DynamicResolution,
    meter: FrameMeter,
    last_frame: Option<Instant>,
    started: Option<Instant>,
    /// `HT_PERF_LOG` — 1초마다 CSV 한 줄.
    perf_log: Option<std::fs::File>,
    /// 성능 표시 (F3).
    show_perf: bool,
    /// 명세의 화풍을 따른다 (보기 메뉴 — 끄면 비교용 부드러운 명암).
    style_on: bool,
    adapter: String,
    /// 하늘 메쉬와 그것을 만든 명세 열쇠 (`sky::key`).
    sky: Option<(MeshId, String)>,
    /// 올라간 3D 모델과 이번 프레임의 관절 행렬.
    models: ModelLibrary,
    /// 올라간 이펙트 그림.
    fx: crate::fx::Library,
    /// 흩어지는 조각들 — 불티·연기·파편.
    particles: crate::particles::Particles,
    joints: Vec<nexus_core::Mat4>,
    // ── 게임 UI ──
    game_ui: Option<GameUi>,
    pointer: Pointer,
    settings: Settings,
    /// 설정 화면에서 고치는 중인 사본 — 적용하면 `settings` 가 되고, 닫으면 버린다.
    draft: Option<Settings>,
    /// 저장된 설정을 읽었나 — 그때만 시작할 때 창을 바꾼다.
    settings_saved: bool,
    /// 올라간 표면 텍스처 — (파일 경로 또는 내장 이름) → (텍스처, 밝기 배율). 못 읽은 것은 단색으로 남긴다.
    surfaces: HashMap<PathBuf, (TextureId, f32)>,
    /// 표면 텍스처를 그린다 (보기 메뉴 — 끄면 비교용 단색, `HT_TEXTURE=0`).
    texture_off: bool,
    /// 전체 지도의 땅 그림과 그 맵.
    map_art: Option<(String, MapArt)>,
    /// 오디오 재생기 (`nexus-audio` + 디스크 덮어쓰기 + 내장 합성).
    sound: SoundBank,
}

/// 전체 지도의 땅 그림.
struct MapArt(egui::TextureHandle);

impl std::fmt::Debug for MapArt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MapArt")
    }
}

/// 올려 둔 구운 맵 하나.
#[derive(Debug)]
struct BakedMap {
    key: String,
    mesh: MeshId,
    chunks: Vec<render::TerrainChunk>,
    probes: ProbeGrid,
}

/// 구운 맵을 몇 장까지 들고 있을까 — 대기실과 구역을 오갈 때 다시 굽지 않게.
const KEEP_BAKED: usize = 3;

/// 백그라운드 굽기 하나.
#[derive(Debug)]
struct BakeJob {
    rx: Receiver<Option<bake::Baked>>,
    cancel: Arc<AtomicBool>,
    key: String,
}

impl HyperApp {
    /// 시작할 때 열 프로젝트를 정한다 — 없으면 프로젝트 브라우저.
    #[must_use]
    pub fn new() -> Self {
        let mut app = Self {
            seed: 1,
            ..Self::default()
        };
        app.shot = std::env::var_os("HT_SCREENSHOT").map(|path| Shot {
            path: PathBuf::from(path),
            frame: std::env::var("HT_SCREENSHOT_FRAME")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(30),
            requested: false,
        });
        app.auto_turn = std::env::var("HT_TURN")
            .ok()
            .and_then(|v| v.parse::<f32>().ok())
            .unwrap_or(0.0)
            .to_radians();
        app.auto_fire = std::env::var_os("HT_FIRE").is_some();
        app.weapon_cycle = std::env::var("HT_WEAPON")
            .unwrap_or_default()
            .split(',')
            .filter_map(|v| v.trim().parse::<usize>().ok()?.checked_sub(1))
            .collect();
        app.pick_weapon = app.weapon_cycle.first().copied();
        app.auto_aim = std::env::var_os("HT_AIM").is_some();
        app.auto_sprint = std::env::var_os("HT_SPRINT").is_some();
        app.auto_level = std::env::var("HT_LEVEL").ok().and_then(|v| v.parse().ok());
        app.auto_loot = std::env::var_os("HT_LOOT").is_some();
        app.auto_grapple = std::env::var_os("HT_GRAPPLE").is_some();
        app.auto_dodge = std::env::var_os("HT_DODGE").is_some();
        app.auto_jump = std::env::var_os("HT_JUMP").is_some();
        app.auto_tap = std::env::var("HT_JUMP").is_ok_and(|v| v == "tap");
        app.auto_crouch = std::env::var_os("HT_CROUCH").is_some();
        if let Some(saved) = Settings::load() {
            app.settings = saved;
            app.settings_saved = true;
        }
        match project::from_launch() {
            Ok(Some(dir)) => app.open_project(&dir),
            Ok(None) => app.launcher = Some(Launcher::new(None)),
            Err(e) => app.launcher = Some(Launcher::new(Some(e))),
        }
        app
    }

    fn open_project(&mut self, dir: &Path) {
        let opened = project::enter(dir).and_then(|dir| Project::open(&dir));
        match opened {
            Ok((project, notes)) => {
                println!("프로젝트 — {}", project.dir.display());
                if let Some(target) = &self.target {
                    target.set_title(&format!("HyperTrigger — {}", project.name));
                }
                let (game_ui, problems) = GameUi::load(&project.dir, &project.spec, &self.settings);
                self.game_ui = Some(game_ui);
                self.arsenal = None;
                self.arsenal_path = crate::loot::save_path(&project.dir);
                self.sound.set_project(Some(project.dir.clone()));
                match WorldSet::open(&project.dir) {
                    Ok(set) => self.worlds = set,
                    Err(e) => self.notify(e, true),
                }
                self.project = Some(project);
                self.launcher = None;
                let start = self.worlds.as_ref().map(|w| {
                    std::env::var("HT_MAP").unwrap_or_else(|_| w.manifest.start_map.clone())
                });
                if let Some(id) = start {
                    let spawn = std::env::var("HT_SPAWN").unwrap_or_default();
                    self.load_level(&id, &spawn);
                }
                self.rebuild_world();
                let missions = self.level.iter().flat_map(|l| &l.place.missions);
                for e in crate::progress::check(&missions.cloned().collect::<Vec<_>>()) {
                    self.notify(e, true);
                }
                let nest = self.armory.nest.table.clone();
                let known = |id: &str| nest.as_ref().is_some_and(|t| t.resource(id).is_some());
                let all = self.level.as_ref().map_or(&[][..], |l| &l.place.missions);
                for e in self.dungeons.check(all, known) {
                    self.notify(e, true);
                }
                self.reset_view();
                self.mode = Some(Mode::Observe);
                if !notes.is_empty() {
                    self.notify(notes.join(" · "), false);
                }
                self.report_ui(&problems);
                if std::env::var_os("HT_PLAY").is_some() {
                    self.play_now();
                    // 창 없이 볼 때 — `HT_AT=x,y,방향` 의 땅 위에 세운다
                    if let (Ok(at), Some(w)) = (std::env::var("HT_AT"), self.world.as_mut()) {
                        let n: Vec<f32> = at
                            .split(',')
                            .filter_map(|v| v.trim().parse().ok())
                            .collect();
                        if let [x, y, yaw] = n[..] {
                            let ground = w
                                .place
                                .terrain
                                .as_ref()
                                .and_then(|t| t.height_at(x, y))
                                .unwrap_or(0.0);
                            w.player.pos = Vec3::new(x, y, ground + 0.4);
                            w.player.prev_pos = w.player.pos;
                            w.player.yaw = yaw.to_radians();
                        }
                    }
                    if let Ok(screen) = std::env::var("HT_UI_SCREEN") {
                        self.show_for_check(&screen);
                        if let Ok(pick) = std::env::var("HT_PICK") {
                            self.pick_for_check(&pick);
                        }
                    }
                }
            }
            Err(e) => match self.launcher.as_mut() {
                Some(l) => l.fail(e),
                None => self.launcher = Some(Launcher::new(Some(e))),
            },
        }
    }

    fn notify(&mut self, text: String, error: bool) {
        if error {
            eprintln!("{text}");
        } else {
            println!("{text}");
        }
        self.status = Some(Status { text, error });
    }

    /// 명세로 월드를 처음 상태로 다시 세운다. 정적 지형·빛이 바뀌었으면 다시 굽기 시작한다.
    fn rebuild_world(&mut self) {
        self.keep_rank(true);
        // 무기·적 수치는 `game.json` 에서 온다 — 프롬프트로 바뀌었을 수 있으니 다시 합친다
        if let Some((id, spawn)) = self.level.as_ref().map(|l| (l.id.clone(), l.spawn.clone())) {
            self.load_level(&id, &spawn);
        }
        if let Some(p) = &self.project {
            self.seed = self.seed.wrapping_add(1);
            let spec = self.level.as_ref().map_or(&p.spec, |l| &l.spec);
            let mut world = World::from_spec(spec, self.seed);
            if let Some(ui) = self.game_ui.as_mut() {
                ui.note_spec(spec);
            }
            if let Some(l) = &self.level {
                if let Some(ui) = self.game_ui.as_mut() {
                    ui.note_place(&l.place);
                }
                world = world.with_place(l.place.clone());
            }
            // 무기 옵션 — 표를 고치고 다시 시작하면 바로 바뀐다
            let mut notes = Vec::new();
            world.set_bosses(boss_table(&p.dir).unwrap_or_else(|e| {
                notes.push(e);
                BossTable::default()
            }));
            self.dungeons = Dungeons::load(&p.dir).unwrap_or_else(|e| {
                notes.push(e);
                Dungeons::default()
            });
            self.dungeons.sort(&mut world.place.missions);
            if let Some(ui) = self.game_ui.as_mut() {
                ui.note_dungeons(&self.dungeons);
            }
            match OptionTable::load(&p.dir) {
                // 월드맵이 있는 게임은 가진 무기를 들고 시작한다 (`loot.rs`)
                Ok(table) if self.level.is_some() && table.can_roll() => {
                    let parts = PartTable::load(&p.dir).unwrap_or_else(|e| {
                        notes.push(e);
                        PartTable::default()
                    });
                    let traits = TraitTable::load(&p.dir).unwrap_or_else(|e| {
                        notes.push(e);
                        TraitTable::default()
                    });
                    self.events = EventTable::load(&p.dir).unwrap_or_else(|e| {
                        notes.push(e);
                        None
                    });
                    self.armory.difficulties = Difficulties::load(&p.dir).unwrap_or_else(|e| {
                        notes.push(e);
                        Difficulties::default()
                    });
                    self.armory.nest.table = NestTable::load(&p.dir)
                        .unwrap_or_else(|e| {
                            notes.push(e);
                            None
                        })
                        .map(Arc::new);
                    if let (Some(ui), Some(t)) = (self.game_ui.as_mut(), &self.armory.nest.table) {
                        ui.note_nest(t);
                    }
                    if let Some(table) =
                        LootTable::new(&spec.weapons, table, parts, traits).map(Arc::new)
                    {
                        let arsenal = self.arsenal.get_or_insert_with(|| {
                            let saved = match &self.arsenal_path {
                                Some(path) => Arsenal::load(path, &table),
                                None => Ok(None),
                            };
                            saved
                                .unwrap_or_else(|e| {
                                    notes.push(e);
                                    None
                                })
                                .unwrap_or_else(|| Arsenal::new(&table))
                        });
                        if let Some(level) = self.auto_level {
                            arsenal.rank.level = level;
                        }
                        // 표를 고치고 다시 시작했을 수도 있다
                        arsenal.settle_traits(&table.traits);
                        if let Some(t) = &self.armory.nest.table {
                            arsenal.nest.settle(t);
                        }
                        if let Some(ui) = self.game_ui.as_mut() {
                            ui.note_loot(&table);
                        }
                        let held;
                        (self.held, held) = arsenal
                            .equipped
                            .iter()
                            .filter_map(|i| Some((i.uid, table.build(i)?)))
                            .unzip();
                        world.loot = Some(table);
                        world.set_weapons(held);
                        world.set_rank(arsenal.rank);
                        if let Some(l) = self.armory.difficulties.of(&arsenal.difficulty) {
                            world.set_challenge(l.by);
                        }
                        // 조건이 이미 찬 예전 저장은 여기서 조용히 해방된다
                        arsenal.progress.liberate(&mut world.place.missions);
                        if let Some(l) = &self.level {
                            arsenal.progress.restore(&l.id, &mut world);
                        }
                        if let Some(t) = world.loot.clone() {
                            let skills = arsenal.skills(&t.traits);
                            world.set_perks(arsenal.perks(&t.traits));
                            world.set_skills(skills);
                            world.set_tools(arsenal.tools(&t.traits), arsenal.tool_element);
                        }
                    }
                }
                Ok(table) => {
                    for (gear, w) in world.gear.iter_mut().zip(&spec.weapons) {
                        let (g, n) = table.gear(w);
                        *gear = g;
                        notes.extend(n);
                    }
                }
                Err(e) => notes.push(e),
            }
            if let Some(ui) = &self.game_ui {
                for m in &mut world.place.missions {
                    if !ui.has_picture(&m.art) {
                        m.art.clear();
                    }
                }
            }
            self.world = Some(world);
            self.particles.restart();
            self.stage_events();
            for n in notes {
                self.notify(n, true);
            }
        }
        self.land();
        self.refit();
        self.set_gates();
        if let (Some(w), Some(a), Some(l)) = (&mut self.world, &self.arsenal, &self.level)
            && let Some(plan) = self.dungeons.plan(&l.id, &l.place, &a.progress)
        {
            w.set_dungeon(plan);
        }
        if let Some(w) = self.world.as_mut() {
            w.fill_shield();
        }
        self.ensure_bake();
    }

    /// 이 땅의 던전 입구를 다시 세운다 — 거점을 제압하면 열린다.
    fn set_gates(&mut self) {
        if let (Some(w), Some(a), Some(l)) = (&mut self.world, &self.arsenal, &self.level) {
            let gates = self.dungeons.gates(&l.id, &a.progress);
            for g in &gates {
                let shut = w.gates.iter().any(|o| o.id == g.id && o.shut.is_some());
                if shut && g.shut.is_none() {
                    w.say(format!("{} — 입구가 열렸다", g.name));
                }
            }
            w.set_gates(gates);
        }
    }

    /// 던전에 들어간다 — 늘 처음부터.
    fn enter_dungeon(&mut self, id: &str) {
        let gate = self
            .world
            .as_ref()
            .and_then(|w| w.gates.iter().find(|g| g.id == id));
        if let Some(why) = gate.and_then(|g| g.shut.clone()) {
            if let Some(w) = self.world.as_mut() {
                w.say(why);
            }
            return self.sound.play("ui_error");
        }
        let (Some(d), Some(a)) = (self.dungeons.get(id), self.arsenal.as_mut()) else {
            return;
        };
        a.progress.start_over(&d.map);
        let map = d.map.clone();
        self.enter_map(&map, "");
    }

    /// 던전에서 나가 들어온 입구 앞에 선다.
    fn leave_dungeon(&mut self) {
        let here = self.level.as_ref().and_then(|l| self.dungeons.on(&l.id));
        let Some((to, (at, yaw))) = here.map(|d| (d.of.clone(), d.gate())) else {
            return;
        };
        self.enter_map(&to, "");
        // 맵을 읽지 못했으면 던전에 그대로 있다
        if self.level.as_ref().is_some_and(|l| l.id == to)
            && let Some(w) = self.world.as_mut()
        {
            let out = Vec2::from_angle(yaw);
            w.stand_at(at + out * 3.0, at + out * 6.0);
        }
    }

    /// 이 맵에서 일어날 지역 이벤트를 정한다 — 해방하기 전과 뒤가 다르다.
    fn stage_events(&mut self) {
        let (Some(w), Some(a), Some(l), Some(p), Some(t)) = (
            self.world.as_mut(),
            &self.arsenal,
            &self.level,
            &self.project,
            &self.events,
        ) else {
            return;
        };
        w.place.incidents = t.plan(&l.id, a.progress.is_free(&l.id), &p.spec);
        if let Some(ui) = self.game_ui.as_mut() {
            ui.note_place(&w.place);
        }
    }

    /// 해방 조건을 살핀다. 새로 해방한 곳을 알리고, 지금 맵이면 이벤트와 습격을 바꾼다.
    fn liberate(&mut self) {
        let (Some(w), Some(a), Some(l)) = (&mut self.world, &mut self.arsenal, &self.level) else {
            return;
        };
        let new = a.progress.liberate(&mut w.place.missions);
        for map in &new {
            if let Some(m) = w.place.missions.iter().find(|m| m.map == *map) {
                let line = format!("{} 해방", m.name);
                w.say(line);
            }
        }
        if new.contains(&l.id) {
            w.place.raids = None;
            self.stage_events();
            self.deploy_nest();
            self.ensure_models();
        }
    }

    /// 아직 열리지 않은 곳이면 알리고 `false`. 대기실처럼 출격 목록에 없는 맵은 늘 갈 수 있다.
    fn may_enter(&mut self, map: &str) -> bool {
        let Some(w) = self.world.as_mut() else {
            return true;
        };
        let shut = (w.place.missions.iter()).find(|m| m.map == map && !m.open);
        let Some(line) = shut.map(|m| format!("{} — 아직 열리지 않은 구역", m.name))
        else {
            return true;
        };
        w.say(line);
        self.sound.play("ui_error");
        false
    }

    /// 새 게임 — 예전 저장은 옆에 남기고, 고른 무기로 처음 맵에서 시작한다.
    fn begin_game(&mut self) {
        let table = self.world.as_ref().and_then(|w| w.loot.clone());
        let (Some(table), Some(set), Some(p)) = (table, &self.worlds, &self.project) else {
            return self.show_hud();
        };
        if self.armory.starters.len() != table.picks() {
            return self.sound.play("ui_error");
        }
        let level = match set.load(&set.manifest.start_map, "", &p.spec) {
            Ok(level) => level,
            Err(e) => return self.notify(e, true),
        };
        self.keep_rank(true);
        if let Some(path) = &self.arsenal_path {
            match crate::loot::set_aside(path) {
                Ok(Some(old)) => println!("예전 저장 — {}", old.display()),
                Ok(None) => {}
                Err(e) => {
                    let line = format!("예전 저장을 옮기지 못해 새로 시작하지 않음 — {e}");
                    return self.notify(line, true);
                }
            }
        }
        let mut arsenal = Arsenal::chosen(&table, &self.armory.starters);
        let levels = &self.armory.difficulties.levels;
        if let Some(l) = levels.get(self.armory.difficulty) {
            arsenal.difficulty.clone_from(&l.id);
        }
        self.arsenal = Some(arsenal);
        self.start_from(level);
        self.save_arsenal();
        self.show_hud();
    }

    /// 화면과 월드를 비우고 `level` 에서 다시 시작한다. `arsenal` 이 비었으면 저장 파일에서 읽는다.
    fn start_from(&mut self, level: Level) {
        self.armory = Armory::default();
        // 예전 월드의 경험치가 새 저장에 섞이지 않게 먼저 치운다
        self.world = None;
        self.saved_at = None;
        self.pick_weapon = None;
        self.level = Some(level);
        self.rebuild_world();
    }

    /// 불러오기 화면에서 고른 저장으로 이어 한다. 지금 하던 저장은 대신 따로 보관한다.
    fn resume_save(&mut self) {
        let Some(save) = self.armory.saves.picked().cloned() else {
            return self.sound.play("ui_error");
        };
        if save.now {
            return self.continue_game();
        }
        let (Some(path), Some(set), Some(p)) =
            (self.arsenal_path.clone(), &self.worlds, &self.project)
        else {
            return;
        };
        let level = match set.load(&set.manifest.start_map, "", &p.spec) {
            Ok(level) => level,
            Err(e) => return self.notify(e, true),
        };
        // 화면을 연 사이에 파일이 바뀌었을 수 있다 — 옮기기 전에 다시 본다
        if let Err(e) = Arsenal::peek(&save.path) {
            self.open_screen("saves");
            return self.notify(format!("저장을 읽지 못함 — {e}"), true);
        }
        self.keep_rank(true);
        if let Err(e) = crate::loot::bring_back(&path, &save.path) {
            return self.notify(format!("저장을 바꾸지 못함 — {e}"), true);
        }
        self.arsenal = None;
        self.start_from(level);
        self.tell("보관된 저장으로 이어서 시작");
        self.show_hud();
    }

    /// 하던 게임을 그대로 이어 한다.
    fn continue_game(&mut self) {
        self.tell(if self.arsenal_path.as_ref().is_some_and(|p| p.is_file()) {
            "저장된 게임을 이어서 시작"
        } else {
            "저장된 게임이 없어 새로 시작"
        });
        self.show_hud();
    }

    /// 상태 줄과 게임 기록에 함께 알린다.
    fn tell(&mut self, line: &str) {
        self.notify(line.to_owned(), false);
        if let Some(w) = self.world.as_mut() {
            w.say(line.to_owned());
        }
    }

    /// 맵을 읽어 지금 맵으로 삼는다. 못 읽으면 알리고 있던 맵에 머문다.
    fn load_level(&mut self, id: &str, spawn: &str) -> bool {
        let (Some(set), Some(p)) = (&self.worlds, &self.project) else {
            return false;
        };
        match set.load(id, spawn, &p.spec) {
            Ok(level) => {
                self.level = Some(level);
                true
            }
            Err(e) => {
                self.notify(e, true);
                false
            }
        }
    }

    /// 다른 맵으로 넘어간다 — 체력·탄·든 무기는 그대로 가져간다(대기실에서는 회복).
    fn enter_map(&mut self, id: &str, spawn: &str) {
        let old = self.world.as_ref().map(|w| (w.player.clone(), w.junk()));
        let site = |a: &Self| {
            let t = a.armory.nest.table.as_ref();
            (a.level.as_ref()).is_some_and(|l| t.is_some_and(|t| t.sites.contains_key(&l.id)))
        };
        let aboard = site(self);
        let deep = |a: &Self| (a.level.as_ref()).is_some_and(|l| a.dungeons.on(&l.id).is_some());
        let from_deep = deep(self);
        if !self.load_level(id, spawn) {
            return;
        }
        self.rebuild_world();
        if let (Some(w), Some((old, junk))) = (self.world.as_mut(), old) {
            w.set_junk(junk);
            if w.place.peaceful {
                w.player.weapon = old.weapon;
            } else {
                w.player.health = old.health.clamp(1, w.player.max_health);
                w.player.weapon = old.weapon;
                if old.ammo.len() == w.player.ammo.len() {
                    w.player.ammo = old.ammo;
                }
            }
        }
        if self.mode != Some(Mode::Play) {
            self.reset_view();
        } else {
            if from_deep || deep(self) {
                self.sound.play("travel_warp");
            } else if site(self) {
                self.nest_sound("ship_land");
            } else if aboard {
                self.sound.play("ship_takeoff");
            } else {
                self.sound.play("travel_warp");
            }
        }
        let name = self.level.as_ref().map_or("", |l| l.name.as_str());
        self.notify(format!("맵 — {name}"), false);
    }

    /// 이 맵에 함선이 내릴 자리가 있으면 내리고, 기억해 둔 배치대로 모듈을 편다.
    fn land(&mut self) {
        let (Some(level), Some(a), Some(t)) =
            (&self.level, &mut self.arsenal, &self.armory.nest.table)
        else {
            return;
        };
        let here = t.sites.contains_key(&level.id);
        if here {
            a.nest.landed = Some(level.id.clone());
        }
        // 대기실에서는 내려 있는 대륙의 배치를 고친다. 아직 내린 적이 없으면 첫 대륙
        let map = a
            .nest
            .landed
            .clone()
            .or_else(|| t.sites.keys().next().cloned());
        let view = &mut self.armory.nest;
        if let Some(map) = map
            && view.map != map
        {
            view.map_name = self
                .worlds
                .as_ref()
                .and_then(|w| w.name_of(&map))
                .unwrap_or_else(|| map.clone());
            view.map = map;
            view.pad = None;
            view.module = None;
        }
        view.at = None;
        self.deploy_nest();
    }

    /// 놓인 모듈과 자리를 월드에 세운다 — 배치나 발견이 바뀔 때마다 통째로.
    fn deploy_nest(&mut self) {
        let (Some(w), Some(a), Some(level), Some(p)) =
            (&mut self.world, &self.arsenal, &self.level, &self.project)
        else {
            return;
        };
        let Some(t) = &self.armory.nest.table else {
            return;
        };
        let (mut props, mut interacts, mut marks) = (Vec::new(), Vec::new(), Vec::new());
        let mut posts = Vec::new();
        let plate = crate::models::or_stand_in(&p.dir, "module_pad", "");
        // 함선 — 모습은 막지 않고, 보이지 않는 상자들이 막는다 (입구로 걸어 들어가야 한다)
        if let Some(ship) = t.sites.get(&level.id).and_then(|s| s.ship.as_ref()) {
            let [x, y] = ship.pos;
            let pos = Vec3::new(x, y, w.place.floor(x, y).unwrap_or(0.0));
            let part = |model: &str, body: Option<crate::sim::Aabb>| crate::sim::Prop {
                model: model.to_owned(),
                pos,
                yaw: ship.yaw_deg.to_radians(),
                height: 0.0,
                solid: body.is_some(),
                bounds: None,
                body,
                fixture: true,
            };
            props.push(part(&ship.model, None));
            props.extend(ship.boxes(pos).into_iter().map(|b| part("", Some(b))));
        }
        for pad in t.sites.get(&level.id).iter().flat_map(|s| &s.pads) {
            let [x, y] = pad.pos;
            let pos = Vec3::new(x, y, w.place.floor(x, y).unwrap_or(0.0));
            let yaw = pad.yaw_deg.to_radians();
            let mut stand = |model: &str, pos: Vec3, solid: bool| {
                if !model.is_empty() {
                    props.push(crate::sim::Prop {
                        model: model.to_owned(),
                        pos,
                        yaw,
                        height: 0.0,
                        solid,
                        bounds: None,
                        body: None,
                        fixture: true,
                    });
                }
            };
            if let Some(r) = t.resource(&pad.resource) {
                let model = crate::models::or_stand_in(&p.dir, &r.model, &r.stand_in);
                // 대신 세우는 소품은 가운데가 솟아 있어 채취기 자리를 비켜 세운다
                let aside = if model == r.model {
                    Vec2::ZERO
                } else {
                    Vec2::from_angle(yaw) * 2.6
                };
                let at = pos.truncate() + aside;
                let z = w.place.floor(at.x, at.y).unwrap_or(pos.z);
                stand(model, at.extend(z), false);
            }
            let known = a.nest.knows(&level.id, pad);
            let module = a
                .nest
                .placed(&level.id, &pad.id)
                .and_then(|id| t.module(id));
            if let Some(m) = module {
                stand(
                    crate::models::or_stand_in(&p.dir, &m.model, &m.stand_in),
                    pos,
                    true,
                );
                let kind = match m.id.as_str() {
                    nest::WARP => PostKind::Warp,
                    "turret" => PostKind::Turret,
                    _ => PostKind::Harvester,
                };
                // 포탑은 처음에 함선 바깥쪽을 본다
                let mut post = Post::new(&pad.id, &m.name, kind, pos, yaw, m.health);
                post.broken = a.nest.is_broken(&level.id, &pad.id);
                posts.push(post);
            }
            if !known {
                continue;
            }
            // 빈 자리의 받침 — 자원 자리는 광맥이 표시다
            let plated = module.is_none() && pad.kind != nest::PadKind::Node && !plate.is_empty();
            if plated {
                stand(plate, pos, false);
            }
            let broken = a.nest.is_broken(&level.id, &pad.id);
            let warp = !broken && module.is_some_and(|m| m.id == nest::WARP);
            interacts.push(crate::sim::place::Interact {
                pos,
                radius: 3.2,
                label: match module {
                    _ if warp => format!("쉬기 · {}", pad.name),
                    Some(m) if broken => {
                        format!("{} 수리 · {}", m.name, t.price(&m.repair))
                    }
                    Some(m) => format!("{} · {}", m.name, pad.name),
                    None => format!("모듈 배치 · {}", pad.name),
                },
                event: format!("{}{}", nest::PAD_EVENT, pad.id),
            });
            marks.push(crate::sim::place::PadMark {
                pos,
                color: if warp {
                    [1.0, 0.72, 0.32]
                } else {
                    [0.36, 0.9, 1.0]
                },
                filled: module.is_some() || plated,
                beacon: warp,
            });
        }
        w.set_fixtures(nest::PAD_EVENT, props, interacts, marks);
        w.set_posts(posts);
        let grown = a.nest.gain(t, crate::shipyard::Gain::Companion);
        w.set_helper(t.companion.map(|c| c.grown(grown)));
        if w.place.raids.is_none()
            && let Some(plan) = t.sites.get(&level.id).and_then(|s| s.raids.as_ref())
        {
            let stage = plan.stage(a.progress.is_free(&level.id));
            let team = |kinds: &Vec<String>| {
                let one = |k: &String| WorldSet::raider(k, &p.spec);
                kinds.iter().map(one).collect()
            };
            w.place.raids = Some(crate::sim::posts::Raids {
                first: stage.first,
                every: stage.every,
                waves: stage.waves.iter().map(team).collect(),
            });
        }
    }

    /// 한 tick 의 채취와 자리 발견, 고장.
    fn step_nest(&mut self, dt: f32) {
        let mut changed = false;
        let (Some(w), Some(a), Some(level), Some(t)) = (
            self.world.as_mut(),
            self.arsenal.as_mut(),
            &self.level,
            self.armory.nest.table.clone(),
        ) else {
            return;
        };
        let t = &*t;
        for id in std::mem::take(&mut w.broke) {
            a.nest.break_down(&level.id, &id);
            changed = true;
        }
        let cores = std::mem::take(&mut w.cores);
        if cores > 0
            && let Some(name) = a.nest.loot(t, cores)
        {
            w.say(format!("{name} +{cores}"));
            self.saved_at.get_or_insert_with(Instant::now);
        }
        let made = a.nest.work(t, dt);
        // 싸우는 동안에는 시작 소리를 내지 않는다
        if made.started && w.place.peaceful {
            self.sound.play("craft_start");
        }
        if let Some(name) = &made.finished {
            w.say(format!("비서가 만들었다 · {name}"));
            self.sound.play("craft_done");
        }
        if made.finished.is_some() {
            self.armory.nest.order = None;
            w.set_rig(a.nest.shop.rig(t));
        }
        if made.started || made.finished.is_some() {
            self.saved_at.get_or_insert_with(Instant::now);
        }
        let view = &mut self.armory.nest;
        let tick = a.nest.tick(t, dt);
        view.gain_left = (view.gain_left - dt).max(0.0);
        if cores > 0 {
            view.gain(t, &t.boss_drop, cores);
        }
        for (id, n) in &tick.gained {
            view.gain(t, id, *n);
        }
        let gained = !tick.gained.is_empty();
        let found = a.nest.discover(t, &level.id, w.player.pos.truncate());
        if let Some(pad) = found {
            w.say(format!("{} 발견 · {}", pad.kind.label(), pad.name));
        }
        for name in &tick.full {
            w.say(format!("창고가 찼다 · {name}"));
        }
        if tick.changed || found.is_some() {
            self.saved_at.get_or_insert_with(Instant::now);
        }
        if changed {
            self.saved_at.get_or_insert_with(Instant::now);
        }
        let found = found.is_some();
        if gained {
            self.sound.play("harvest_gain");
        }
        if !tick.full.is_empty() {
            self.nest_sound("storage_full");
        }
        if found {
            self.nest_sound("node_found");
        }
        if found || changed {
            self.deploy_nest();
        }
    }

    /// 거점 진행을 받아 적고, 지역 이벤트의 보상을 창고에 넣는다.
    fn step_progress(&mut self, dt: f32) {
        let (Some(w), Some(a), Some(l)) = (&mut self.world, &mut self.arsenal, &self.level) else {
            return;
        };
        let mut changed = a.progress.follow(&l.id, w);
        a.progress.pass(&l.id, dt);
        let spoils = std::mem::take(&mut w.spoils);
        if let Some(t) = self.armory.nest.table.clone() {
            for (id, n) in &spoils {
                let got = a.nest.receive(&t, id, *n);
                if got > 0 {
                    self.armory.nest.gain(&t, id, got);
                }
            }
        }
        if let Some(id) = w.conquered.take() {
            a.progress.conquer(id);
            changed = true;
        }
        let progressed = changed;
        changed |= !spoils.is_empty();
        if changed {
            self.saved_at.get_or_insert_with(Instant::now);
        }
        if progressed {
            self.set_gates();
            self.liberate();
        }
    }

    /// 전체 지도 — 대기실에서는 볼 땅이 없다.
    fn toggle_map(&mut self) {
        match self.game_ui.as_ref().and_then(GameUi::top) {
            Some("map") => self.close_screen(),
            Some("hud") if self.world.as_ref().is_some_and(crate::field::has_compass) => {
                self.open_screen("map");
            }
            Some("hud") => self.sound.play("ui_error"),
            _ => {}
        }
    }

    /// 지도를 눌렀다 — 그 자리에 길잡이를 세우거나 지운다.
    fn click_map(&mut self, cursor: Vec2) {
        let view = (self.viewport[2] as f32, self.viewport[3] as f32);
        let rect = (self.game_ui.as_ref()).and_then(|u| u.widget_rect("map", "map_view", view));
        let half = self.world.as_ref().and_then(|w| w.place.half);
        let (Some([x, y, wide, tall]), Some(half), Some(a), Some(l)) =
            (rect, half, self.arsenal.as_mut(), &self.level)
        else {
            return;
        };
        let uv = (cursor - Vec2::new(x, y)) / Vec2::new(wide, tall);
        if uv.cmplt(Vec2::ZERO).any() || uv.cmpgt(Vec2::ONE).any() {
            return;
        }
        let at = crate::progress::from_map(half, uv);
        a.progress.set_way(&l.id, at, half.x * 0.05);
        self.sound.play("ui_click");
        self.save_arsenal();
    }

    /// 함선 쪽 소리 — 파일이 아직 없으면 비슷한 것으로.
    fn nest_sound(&mut self, key: &'static str) {
        self.sound.play_nest(key);
    }

    /// 자리 앞에서 F — 워프 지원기면 쉼터, 아니면 그 자리를 고른 배치 화면.
    fn use_pad(&mut self, id: &str) {
        let (Some(a), Some(level)) = (&self.arsenal, &self.level) else {
            return;
        };
        let view = &mut self.armory.nest;
        let index = view
            .site()
            .and_then(|s| s.pads.iter().position(|p| p.id == id));
        if let Some(i) = index {
            view.pick_pad(i);
        }
        // 고장 — 자원이 있으면 바로 고치고, 모자라면 화면에서 값을 보여 준다
        if a.nest.is_broken(&level.id, id) {
            let ready = view
                .table
                .as_ref()
                .is_some_and(|t| a.nest.can_repair(t, &level.id, id));
            if ready {
                self.armory_act(Act::RepairModule);
            } else {
                self.sound.play("ui_error");
                self.open_screen("nest");
            }
            return;
        }
        if a.nest.placed(&level.id, id) == Some(nest::WARP) {
            view.at = Some(id.to_owned());
            self.open_screen("rest");
        } else {
            self.open_screen("nest");
        }
    }

    /// 제작 화면에서 누른 것을 한다. 제작 것이 아니면 `false`.
    fn craft_act(&mut self, act: &Act) -> bool {
        let view = &mut self.armory.nest;
        let picked = view.recipe;
        let (Some(a), Some(t)) = (self.arsenal.as_mut(), view.table.clone()) else {
            return false;
        };
        let item = picked.and_then(|n| t.items.get(n));
        let shop = &mut a.nest.shop;
        let sfx = match *act {
            Act::Recipe(n) => {
                view.recipe = Some(n);
                Some("ui_click")
            }
            Act::Order(n) => {
                view.order = Some(n);
                Some("ui_click")
            }
            Act::MakeItem => item.is_some_and(|i| a.nest.make(i)).then_some("craft_done"),
            Act::Queue | Act::QueueRepeat => item
                .is_some_and(|i| match i.effect.slot() {
                    Some(_) => *act == Act::Queue && shop.order_gear(i),
                    None => shop.order(&i.id, *act == Act::QueueRepeat),
                })
                .then_some("ui_click"),
            Act::Wear => item.is_some_and(|i| shop.wear(i)).then_some("mod_attach"),
            Act::OrderUp => view
                .order
                .filter(|&n| n > 0 && n < shop.orders.len())
                .map(|n| {
                    shop.orders.swap(n, n - 1);
                    view.order = Some(n - 1);
                    "ui_click"
                }),
            Act::OrderCancel => view.order.filter(|&n| a.nest.cancel(&t, n)).map(|_| {
                view.order = None;
                "ui_click"
            }),
            Act::Upgrade(n) => {
                view.upgrade = Some(n);
                Some("ui_click")
            }
            Act::BuyUpgrade => view
                .upgrade
                .and_then(|n| t.upgrades.get(n))
                .is_some_and(|u| a.nest.upgrade(u))
                .then_some("ship_upgrade"),
            _ => return false,
        };
        self.sound.play(sfx.unwrap_or("ui_error"));
        if matches!(act, Act::MakeItem | Act::Wear) {
            self.refit();
        }
        if sfx.is_some() && !matches!(act, Act::Recipe(_) | Act::Order(_) | Act::Upgrade(_)) {
            self.save_arsenal();
        }
        true
    }

    /// 입은 장비를 월드에 입힌다.
    fn refit(&mut self) {
        if let (Some(w), Some(a), Some(t)) =
            (&mut self.world, &self.arsenal, &self.armory.nest.table)
        {
            w.set_rig(a.nest.shop.rig(t));
        }
    }

    /// 소모품을 쓴다 — 표의 차례. 쓰지 못하면 까닭을 알리고 줄지 않는다.
    fn use_item(&mut self, n: usize) {
        let (Some(w), Some(a), Some(t)) = (
            self.world.as_mut(),
            self.arsenal.as_mut(),
            &self.armory.nest.table,
        ) else {
            return;
        };
        let Some(i) = t.items.get(n).filter(|_| !w.place.peaceful) else {
            return;
        };
        let used = if a.nest.shop.count(&i.id) == 0 {
            Err("없다")
        } else {
            match i.effect {
                Use::Heal { amount, seconds } => w.inject(amount, seconds).map(|()| "use_injector"),
                Use::Ammo { radius, seconds } => {
                    w.resupply(radius, seconds).map(|()| "use_ammo_box")
                }
                _ => return,
            }
        };
        match used {
            Ok(sfx) => {
                a.nest.shop.take(&i.id);
                self.sound.play(sfx);
                self.saved_at.get_or_insert_with(Instant::now);
            }
            Err(why) => {
                w.say(format!("{} — {why}", i.name));
                self.sound.play("ui_error");
            }
        }
    }

    /// 함선 화면에서 누른 것을 한다. 함선 것이 아니면 `false`.
    fn nest_act(&mut self, act: Act) -> bool {
        let view = &mut self.armory.nest;
        match act {
            Act::Pad(i) => {
                view.pick_pad(i);
                self.sound.play("ui_click");
                return true;
            }
            Act::Module(i) => {
                view.module = Some(i);
                self.sound.play("ui_click");
                return true;
            }
            Act::PlaceModule
            | Act::RemoveModule
            | Act::RepairModule
            | Act::BuildModule
            | Act::Rest
            | Act::Warp(_) => {}
            _ => return false,
        }
        let (Some(w), Some(a), Some(t)) = (
            self.world.as_mut(),
            self.arsenal.as_mut(),
            view.table.clone(),
        ) else {
            return true;
        };
        let here = self.level.as_ref().is_some_and(|l| l.id == view.map);
        let map = view.map.clone();
        let pad = view.picked().map(|(p, _)| p.clone());
        let module = view.picked_module().map(|m| m.id.clone());
        let near = |w: &World, p: &nest::Pad| Vec2::from(p.pos) - w.player.pos.truncate();
        let sfx = match act {
            Act::PlaceModule => pad.zip(module).and_then(|(p, m)| {
                a.nest.place(&t, &map, &p.id, &m).ok()?;
                // 딛고 선 자리에 세우면 갇힌다 — 한 걸음 물린다
                if here && near(w, &p).length() < 2.4 {
                    let back = (-near(w, &p)).try_normalize().unwrap_or(Vec2::X);
                    let at = Vec2::from(p.pos);
                    w.stand_at(at + back * 2.6, at);
                }
                Some("module_deploy")
            }),
            Act::RemoveModule => pad.filter(|p| a.nest.remove(&map, &p.id)).map(|p| {
                if here {
                    w.pack(&p.id);
                }
                "module_pack"
            }),
            Act::RepairModule => pad
                .is_some_and(|p| a.nest.repair(&t, &map, &p.id))
                .then(|| {
                    w.player.using = Some(("repair", w.time));
                    "module_repair"
                }),
            Act::BuildModule => module
                .and_then(|m| t.module(&m))
                .is_some_and(|m| a.nest.build(m))
                .then_some("craft_done"),
            Act::Rest => {
                let at = view.at.clone().filter(|_| here);
                if w.threatened() {
                    w.say(String::from("적이 쫓아와 쉴 수 없다"));
                    None
                } else if let Some(at) = at {
                    w.rest();
                    w.say(String::from("쉬었다 · 쓰러지면 여기서 다시 시작한다"));
                    a.nest.rest = Some((map, at));
                    self.close_screen();
                    Some("warp_rest")
                } else {
                    None
                }
            }
            Act::Warp(i) => {
                let to = a.nest.warps(&t, &map).get(i).map(|p| (*p).clone());
                let to = to.filter(|p| here && view.at.as_ref() != Some(&p.id));
                if w.threatened() {
                    w.say(String::from("적이 쫓아와 이동할 수 없다"));
                    None
                } else if let Some(p) = to {
                    beside(w, &p);
                    self.close_screen();
                    self.sound.play("travel_warp");
                    return true;
                } else {
                    None
                }
            }
            _ => None,
        };
        match sfx {
            Some(key) => {
                self.nest_sound(key);
                self.deploy_nest();
                self.save_arsenal();
            }
            None => self.sound.play("ui_error"),
        }
        true
    }

    /// 지금 맵의 구운 것.
    fn current_baked(&self) -> Option<&BakedMap> {
        self.baked.iter().find(|b| b.key == self.bake_key)
    }

    /// 지형이 있는 맵을 아직 굽는 중 — 발밑이 보이지 않으니 기다린다.
    fn loading(&self) -> bool {
        self.level.as_ref().is_some_and(|l| l.terrain.is_some()) && self.current_baked().is_none()
    }

    /// 가진 무기가 바뀌었다 — 월드의 무기를 맞추고 저장한다.
    fn rearm(&mut self) {
        if let (Some(w), Some(a)) = (self.world.as_mut(), self.arsenal.as_ref())
            && let Some(table) = w.loot.clone()
        {
            let (ids, specs): (Vec<u64>, Vec<WeaponSpec>) = a
                .equipped
                .iter()
                .filter_map(|i| Some((i.uid, table.build(i)?)))
                .unzip();
            let from: Vec<_> = ids
                .iter()
                .map(|id| self.held.iter().position(|h| h == id))
                .collect();
            w.rearm(specs, &from);
            w.set_perks(a.perks(&table.traits));
            w.set_skills(a.skills(&table.traits));
            w.set_tools(a.tools(&table.traits), a.tool_element);
            self.held = ids;
        }
        self.save_arsenal();
    }

    /// 쓰러뜨려 얻은 부품을 넣고 저장한다.
    fn keep_parts(&mut self) {
        let (Some(w), Some(a)) = (self.world.as_mut(), self.arsenal.as_mut()) else {
            return;
        };
        if w.found.is_empty() {
            return;
        }
        for part in w.found.drain(..) {
            a.add_part(part, 1);
        }
        self.save_arsenal();
    }

    /// 보관함·부품·조합 화면에서 누른 것을 한다.
    fn armory_act(&mut self, act: Act) {
        if self.craft_act(&act) || self.nest_act(act) {
            return;
        }
        let (Some(w), Some(a)) = (self.world.as_mut(), self.arsenal.as_mut()) else {
            return;
        };
        let Some(table) = w.loot.clone() else { return };
        let v = &mut self.armory;
        let sfx = match &act {
            Act::EquipTo(_) | Act::ApplyPreset | Act::SavePreset => "ui_click",
            Act::Craft => "craft_done",
            Act::Lock => "ui_lock",
            Act::Dismantle => "weapon_dismantle",
            Act::Attach => "mod_attach",
            Act::Detach => "mod_detach",
            Act::Fuse => "mod_fuse",
            Act::AskDismantle | Act::OpenMod => "ui_click",
            _ => "ui_click",
        };
        let done = match act {
            Act::EquipTo(slot) => a.equip_to(v.picked, slot),
            Act::Lock => {
                if let Some(i) = a.find_mut(v.picked) {
                    i.locked = !i.locked;
                }
                true
            }
            Act::AskDismantle => {
                self.sound.play("ui_click");
                self.open_screen("dismantle");
                return;
            }
            Act::Dismantle => {
                let done = a.dismantle(v.picked, &table);
                self.close_screen();
                done
            }
            Act::OpenMod => {
                self.sound.play("ui_click");
                self.open_screen("weapon_mod");
                return;
            }
            Act::Attach => match v.part.clone() {
                Some(p) => a.attach(v.picked, &p, &table.parts),
                None => false,
            },
            Act::Detach => a.detach(v.picked, v.slot),
            Act::Fuse => match v.part.as_ref().and_then(|p| a.fuse(p)) {
                Some(up) => {
                    v.part = Some(up);
                    true
                }
                None => false,
            },
            Act::Craft => match v.part.as_ref().and_then(|p| a.craft(p, &table.parts)) {
                Some(new) => {
                    v.part = Some(new);
                    true
                }
                None => false,
            },
            // 찍은 액티브를 누르면 칸에 담거나 뺀다
            Act::Invest(i) if table.traits.traits.get(i).is_some_and(|t| a.has_active(t)) => {
                v.active = None;
                w.place.peaceful && a.toggle_active(&table.traits, i)
            }
            Act::ActiveSlot(i) => match v.active.take() {
                _ if !w.place.peaceful || i >= a.actives.len() => false,
                Some(from) if from == i => true,
                Some(from) => a.swap_actives(from, i),
                None => {
                    v.active = Some(i);
                    true
                }
            },
            Act::Invest(i) => {
                let slots = a.capacity;
                let done = a.invest(&table.traits, i);
                if a.capacity > slots {
                    w.say(format!(
                        "장비 칸 {}개 — 보관함에서 무기를 고르세요",
                        a.capacity
                    ));
                }
                done
            }
            Act::HelperElement => {
                a.helper_element = Some(crate::sim::tactics::next(a.helper_element));
                true
            }
            Act::ToolMode(i) => a.cycle_tool(&table.traits, i),
            Act::ToolElement => {
                a.tool_element = crate::sim::tools::next_element(a.tool_element);
                true
            }
            // 화면의 단추는 대기실에서만 보인다
            Act::Respec => w.place.peaceful && a.respec(&table.traits),
            Act::ApplyPreset => match v.preset.and_then(|i| a.apply_preset(i)) {
                Some(missing) => {
                    if missing > 0 {
                        self.notify(format!("찾지 못한 부품 {missing}개는 비워 둠"), false);
                    }
                    true
                }
                None => false,
            },
            Act::SavePreset => {
                if let Some(i) = v.preset {
                    a.save_preset(i);
                }
                true
            }
            pick => {
                v.browse(pick, a, &table);
                self.sound.play("ui_click");
                return;
            }
        };
        if done {
            self.sound.play(sfx);
            self.rearm();
        } else {
            self.sound.play("ui_error");
        }
    }

    /// 월드에서 얻은 경험치를 옮겨 적는다 — 레벨이 올랐거나 `now` 면 바로, 아니면 5초에 한 번 저장한다.
    fn keep_rank(&mut self, now: bool) {
        let (Some(a), Some(rank)) = (
            self.arsenal.as_mut(),
            self.world.as_ref().and_then(|w| w.rank),
        ) else {
            return;
        };
        let up = rank.level != a.rank.level;
        if rank != a.rank {
            a.rank = rank;
            self.saved_at.get_or_insert_with(Instant::now);
        }
        let due = |at: Instant| now || up || at.elapsed().as_secs_f32() > 5.0;
        if self.saved_at.is_some_and(due) {
            self.saved_at = None;
            self.save_arsenal();
        }
    }

    fn save_arsenal(&mut self) {
        let (Some(a), Some(path)) = (&self.arsenal, &self.arsenal_path) else {
            return;
        };
        if let Err(e) = a.save(path) {
            self.notify(format!("무기를 저장하지 못함 — {e}"), true);
        }
    }

    /// 앞에 떨어진 무기를 줍는다. `hold` 면 지금 든 무기와 바꿔 든다. 주울 것이 없으면 `false`.
    fn pick_up(&mut self, hold: bool) -> bool {
        let (Some(w), Some(a)) = (self.world.as_mut(), self.arsenal.as_mut()) else {
            return false;
        };
        let Some(i) = w.pickup() else { return false };
        if !hold && a.stash_full() && a.equipped.len() >= a.capacity {
            self.sound.play("ui_error");
            return true; // 화면이 가득 찼다고 알리고 있다
        }
        let drop = w.drops.remove(i);
        let back = if hold {
            a.swap_in(w.player.weapon, drop.item)
        } else {
            a.take(drop.item).err()
        };
        if let Some(item) = back {
            w.add_drop(item, drop.pos);
        }
        w.say(format!(
            "{} {} 획득",
            drop.weapon.rarity.label(),
            drop.weapon.name
        ));
        self.sound.play("loot_pickup");
        self.rearm();
        true
    }

    /// 상호작용 키 — 맵에 적힌 이벤트 이름을 한다. 없으면 앞에 떨어진 무기를 줍는다.
    fn interact(&mut self) {
        if self.world.as_ref().is_some_and(|w| w.nearby().is_none()) && self.pick_up(false) {
            return;
        }
        if let Some(w) = self.world.as_mut().filter(|w| w.nearby().is_none())
            && w.recall()
        {
            return;
        }
        let Some(event) = self
            .world
            .as_ref()
            .and_then(World::nearby)
            .map(|i| i.event.clone())
        else {
            return;
        };
        if let Some(w) = self.world.as_mut() {
            w.player.using = Some(("interact", w.time));
        }
        if let Some(id) = event.strip_prefix(nest::PAD_EVENT) {
            self.use_pad(id);
            return;
        }
        if event == crate::sim::incidents::OPEN_EVENT {
            if let Some(w) = self.world.as_mut() {
                w.open_incident();
            }
            return;
        }
        if let Some(id) = event.strip_prefix(dungeon::ENTER) {
            return self.enter_dungeon(id);
        }
        match event.as_str() {
            dungeon::LEAVE => self.leave_dungeon(),
            "open_mission_select" => self.open_screen("mission"),
            "open_loadout" => self.open_screen("inventory"),
            "open_craft" if self.armory.nest.table.is_some() => {
                self.armory.nest.recipe.get_or_insert(0);
                self.open_screen("craft");
            }
            "open_ship" if self.armory.nest.table.is_some() => {
                self.armory.nest.upgrade.get_or_insert(0);
                self.open_screen("ship");
            }
            _ => {
                if let Some(w) = self.world.as_mut() {
                    w.say(String::from("준비 중"));
                }
            }
        }
    }

    /// 지금 명세의 구운 지형이 없고 굽는 중도 아니면 굽기 시작한다 — 돌던 것이 다른 명세면 그만두게 한다.
    fn ensure_bake(&mut self) {
        let Some(p) = &self.project else { return };
        // 소품 그림자 — 모델을 읽어 상자를 안 소품만 (가로는 조금 줄여 둥근 소품이 네모 그림자를 덜 드리우게)
        let occluders = self
            .world
            .iter()
            .flat_map(|w| &w.props)
            .filter(|p| !p.fixture)
            .filter_map(|p| p.bounds)
            .map(|b| {
                let c = (b.min + b.max) * 0.5;
                let half = (b.max - b.min) * 0.5 * Vec3::new(0.8, 0.8, 1.0);
                crate::sim::Aabb {
                    min: c - half,
                    max: c + half,
                }
            })
            // 함선은 모듈과 달리 늘 그 자리에 있다
            .chain(
                (self.world.iter().flat_map(|w| &w.props))
                    .filter(|p| p.fixture && p.model.is_empty())
                    .filter_map(|p| p.body),
            )
            .collect();
        let spec = self.level.as_ref().map_or(&p.spec, |l| &l.spec);
        let terrain = self
            .level
            .as_ref()
            .and_then(|l| Some((l.place.terrain.clone()?, l.terrain.clone()?)));
        let mut input = BakeInput::from_spec(spec, self.quality.bake())
            .with_terrain(terrain)
            .with_occluders(occluders);
        // 같은 이름이라도 프로젝트마다 그림이 다를 수 있다
        input.key.push_str(&p.dir.to_string_lossy());
        if self.texture_off {
            input.key.push_str("단색");
        }
        self.bake_key.clone_from(&input.key);
        let done = self.current_baked().is_some();
        let running = self.baking.as_ref().is_some_and(|job| job.key == input.key);
        if done || running {
            return;
        }
        if let Some(old) = self.baking.take() {
            old.cancel.store(true, Ordering::Relaxed);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = channel();
        let key = input.key.clone();
        let flag = Arc::clone(&cancel);
        let spawned = std::thread::Builder::new()
            .name(String::from("hyper-bake"))
            .spawn(move || {
                // 받을 쪽이 먼저 사라졌으면(다른 명세로 바뀜) 버린다
                let _ = tx.send(bake::bake(&input, &flag));
            });
        match spawned {
            Ok(_) => self.baking = Some(BakeJob { rx, cancel, key }),
            Err(e) => self.notify(format!("라이팅을 굽지 못함 — {e}"), true),
        }
    }

    /// 굽기가 끝났으면 GPU 에 올리고 옛 것을 푼다. **프레임 바깥에서** 부른다.
    fn poll_bake(&mut self) {
        let Some(job) = &self.baking else { return };
        let result = match job.rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => None,
        };
        let job = self.baking.take();
        let (Some(job), Some(baked), Some(renderer)) = (job, result, self.renderer.as_mut()) else {
            return;
        };
        // 쓰는 표면을 먼저 올린다 — 못 읽으면 단색으로 그리고 한 번 알린다
        let dir = self
            .project
            .as_ref()
            .map(|p| p.dir.clone())
            .unwrap_or_default();
        let mut missing = Vec::new();
        let mut parts_of = |renderer: &mut WgpuRenderer, groups: &[bake::Group]| {
            groups
                .iter()
                .map(|g| {
                    let look = if g.texture.is_empty() || self.texture_off {
                        (TextureId::WHITE, 1.0)
                    } else {
                        let key = surface::file(&dir, &g.texture)
                            .unwrap_or_else(|| PathBuf::from(&g.texture));
                        *self.surfaces.entry(key).or_insert_with(|| {
                            let loaded = surface::load(&dir, &g.texture).and_then(|s| {
                                let id = renderer
                                    .load_tiled_texture(&nexus_render::TextureDesc {
                                        label: &g.texture,
                                        width: s.width,
                                        height: s.height,
                                        rgba: &s.rgba,
                                    })
                                    .map_err(|e| e.to_string())?;
                                Ok((id, s.gain))
                            });
                            loaded.unwrap_or_else(|e| {
                                missing.push(e);
                                (TextureId::WHITE, 1.0)
                            })
                        })
                    };
                    render::baked_part(g.first, g.count, look)
                })
                .collect::<Vec<_>>()
        };
        let parts = parts_of(renderer, &baked.groups);
        let uploaded = renderer.load_mesh(&render::cube_desc(
            "baked-terrain",
            &baked.vertices,
            &baked.indices,
            &parts,
        ));
        let uploaded = uploaded.and_then(|mesh| {
            let mut chunks = Vec::with_capacity(baked.chunks.len());
            for c in &baked.chunks {
                let mut lods = Vec::with_capacity(c.lods.len());
                for (m, groups) in &c.lods {
                    let parts = parts_of(renderer, groups);
                    lods.push(renderer.load_mesh(&render::cube_desc(
                        "terrain",
                        &m.vertices,
                        &m.indices,
                        &parts,
                    ))?);
                }
                chunks.push(render::TerrainChunk {
                    center: c.center,
                    radius: c.radius,
                    lods,
                });
            }
            Ok((mesh, chunks))
        });
        match uploaded {
            Ok((mesh, chunks)) => {
                let probes = baked.probes.count();
                self.baked.push(BakedMap {
                    key: job.key,
                    mesh,
                    chunks,
                    probes: baked.probes,
                });
                while self.baked.len() > KEEP_BAKED {
                    let old = self.baked.remove(0);
                    let meshes = old.chunks.iter().flat_map(|c| &c.lods).copied();
                    for id in std::iter::once(old.mesh).chain(meshes) {
                        if let Err(e) = renderer.unload_mesh(id) {
                            eprintln!("옛 지형 메쉬를 풀지 못함 — {e}");
                        }
                    }
                }
                let line = format!(
                    "라이팅 구움 — 면 {} · 정점 {} · 프로브 {probes} · {:.2}초 (품질 {})",
                    baked.faces,
                    baked.vertices.len()
                        + baked
                            .chunks
                            .iter()
                            .map(|c| c.lods[0].0.vertices.len())
                            .sum::<usize>(),
                    baked.elapsed.as_secs_f32(),
                    self.quality.label()
                );
                println!("{line}");
                self.bake_note = line;
            }
            Err(e) => self.notify(format!("구운 지형을 올리지 못함 — {e}"), true),
        }
        for e in missing {
            self.notify(format!("텍스처를 입히지 못함 — {e}"), true);
        }
    }

    /// 월드의 적이 쓰는 모델을 올린다 (처음 보는 이름만 — 프레임 바깥에서). 못 읽으면 한 번 알린다.
    fn ensure_models(&mut self) {
        let (Some(renderer), Some(world), Some(project)) = (
            self.renderer.as_mut(),
            self.world.as_ref(),
            self.project.as_ref(),
        ) else {
            return;
        };
        let spec = self.level.as_ref().map_or(&project.spec, |l| &l.spec);
        let mut notes = Vec::new();
        // 「치고 빠지기」 는 도구 없이도 트랩을 남긴다
        let bombs = world.perks.support.0 > 0.0 || world.has_skill("napalm");
        let gadgets = world.has_tools() || world.perks.hit_run.0 > 0.0;
        let names = world
            .enemies
            .iter()
            .map(|e| e.model.as_str())
            .chain(world.props.iter().map(|p| p.model.as_str()))
            // 습격대 — 나타나는 순간 끊기지 않게 미리
            .chain(
                (world.place.raids.iter())
                    .flat_map(|r| r.waves.iter().flatten())
                    .map(|e| e.model.as_str()),
            )
            .chain(
                (world.place.incidents.iter())
                    .flat_map(|p| p.events.iter().flat_map(|e| &e.squad))
                    .map(|e| e.model.as_str()),
            )
            .chain((world.place.incidents.is_some()).then_some(render::EVENT_CHEST))
            .chain(spec.weapons.iter().map(|w| w.model.as_str()))
            .chain(spec.weapons.iter().map(|w| w.shot.model.as_str()))
            .chain(spec.enemies.iter().map(|e| e.shot.model.as_str()))
            .chain([
                render::VIEWMODEL_HANDS,
                render::GRAPPLE_LAUNCHER,
                render::GRAPPLE_HOOK,
            ])
            // 소모품이 있는 게임만
            .chain(
                (self.armory.nest.table.iter())
                    .filter(|t| !t.items.is_empty())
                    .flat_map(|_| [render::INJECTOR, render::AMMO_BOX]),
            )
            .chain(
                (gadgets.then_some(render::TOOL_MODELS))
                    .into_iter()
                    .flatten(),
            )
            .chain(bombs.then_some(render::SHELL))
            // 전신은 3인칭으로 보는 곳과 미끼를 세울 때만 읽는다
            .chain(
                (world.place.peaceful || world.perks.decoy > 0.0).then_some(render::PLAYER_BODY),
            );
        for name in names {
            if let Some(note) = self.models.ensure(renderer, &project.dir, name) {
                notes.push(note);
            }
        }
        // 전용 모델 — 없으면 조용히 임시 모습으로
        let landmarks = (world.place.incidents.iter())
            .flat_map(|p| p.events.iter().filter_map(|e| e.landmark.as_deref()));
        let own = gadgets
            .then_some(render::OWN_GADGETS)
            .into_iter()
            .flatten()
            .chain(bombs.then_some(render::OWN_SHELL))
            .chain((world.place.incidents.is_some()).then_some(render::OWN_CHEST))
            .chain((!world.gates.is_empty() || world.dungeon.is_some()).then_some(render::OWN_GATE))
            .chain(landmarks);
        for name in own {
            notes.extend(self.models.ensure_own(renderer, &project.dir, name));
        }
        for note in notes {
            self.notify(note, true);
        }
        self.fit_to_models();
    }

    /// 하늘 메쉬 — 하늘에 영향을 주는 명세 값이 바뀌면 다시 만든다.
    fn ensure_fx(&mut self) {
        let (Some(renderer), Some(project)) = (self.renderer.as_mut(), self.project.as_ref())
        else {
            return;
        };
        let mut notes = self.fx.ensure(renderer, &project.dir);
        notes.extend(self.particles.ensure(&project.dir));
        for note in notes {
            self.notify(note, true);
        }
    }

    fn ensure_sky(&mut self) {
        let (Some(renderer), Some(project)) = (self.renderer.as_mut(), self.project.as_ref())
        else {
            return;
        };
        let spec = self.level.as_ref().map_or(&project.spec, |l| &l.spec);
        let key = crate::sky::key(spec);
        if self.sky.as_ref().is_some_and(|(_, k)| *k == key) {
            return;
        }
        if let Some((old, _)) = self.sky.take() {
            let _ = renderer.unload_mesh(old);
        }
        let (v, i) = crate::sky::geometry(spec);
        let part = crate::sky::part(i.len() as u32);
        match renderer.load_mesh(&render::cube_desc("sky", &v, &i, &[part])) {
            Ok(mesh) => self.sky = Some((mesh, key)),
            Err(e) => self.notify(format!("하늘을 올리지 못함 — {e}"), true),
        }
    }

    /// 판정을 모델 크기에 맞춘다 — 적의 몸 폭, 소품의 상자. 월드를 다시 세우면 다시 맞춘다(싸다).
    fn fit_to_models(&mut self) {
        let Some(world) = self.world.as_mut() else {
            return;
        };
        let mut new_props = false;
        for e in &mut world.enemies {
            if let Some(m) = self.models.get(&e.model) {
                e.fit_width(m.half_width(e.height));
                if let Some(from) = m.head_from() {
                    e.fit_head(from);
                }
            }
        }
        for i in 0..world.props.len() {
            let p = &world.props[i];
            if p.bounds.is_some() {
                continue;
            }
            if let Some(m) = self.models.get(&p.model) {
                // 맵의 키 0 은 모델 그대로
                let height = if p.height > 0.0 { p.height } else { m.height() };
                let (min, max) = m.world_bounds(p.pos, p.yaw, height);
                world.props[i].height = height;
                world.set_prop_box(i, crate::sim::Aabb { min, max });
                new_props |= !world.props[i].fixture;
            }
        }
        // 소품 상자를 새로 알았으면 그림자를 다시 굽는다 (같은 상자면 열쇠가 같아 그대로)
        if new_props {
            self.ensure_bake();
        }
    }

    /// 월드를 한 tick 돌린 뒤 — 새로 생긴 일에 조각을 뿌리고 있던 것을 움직인다.
    fn step_particles(&mut self, dt: f32) {
        let (Some(w), Some(p)) = (&self.world, &self.project) else {
            return;
        };
        let spec = self.level.as_ref().map_or(&p.spec, |l| &l.spec);
        let baked = self.baked.iter().find(|b| b.key == self.bake_key);
        let ambient = render::character_ambient(spec);
        self.particles
            .follow(w, dt, baked.map(|b| &b.probes), ambient);
    }

    /// 성능 표시 줄들 (F3).
    fn perf_lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        match self.meter.last() {
            Some(s) => lines.push(format!(
                "{:.0} fps · 평균 {:.1}ms · 최악 {:.1}ms · CPU {:.1}ms",
                s.fps, s.avg_ms, s.worst_ms, s.cpu_ms
            )),
            None => lines.push(String::from("재는 중…")),
        }
        let scale = self
            .renderer
            .as_ref()
            .map_or(1.0, WgpuRenderer::render_scale);
        lines.push(format!(
            "품질 {} · 렌더 배율 {:.0}% {}",
            self.quality.label(),
            scale * 100.0,
            if self.dynres.enabled {
                "(동적)"
            } else {
                "(고정)"
            }
        ));
        if self.mode == Some(Mode::Play)
            && let Some(ui) = &self.game_ui
        {
            let (calls, ms) = ui.cost;
            lines.push(format!("게임 UI 드로우 콜 {calls} · CPU {ms:.2}ms"));
        }
        let calls = (self.renderer.as_ref()).map_or(0, WgpuRenderer::last_draw_calls);
        lines.push(format!("드로우 콜 {calls} · 입자 {}", self.particles.len()));
        lines.push(self.adapter.clone());
        if !self.bake_note.is_empty() {
            lines.push(self.bake_note.clone());
        }
        lines
    }

    /// 한 프레임의 시간을 넣는다 — 1초가 차면 동적 해상도를 고치고 로그를 쓴다.
    fn record_frame(&mut self, now: Instant, cpu_ms: f32) {
        let started = *self.started.get_or_insert(now);
        let Some(last) = self.last_frame.replace(now) else {
            return;
        };
        let frame_ms = (now - last).as_secs_f32() * 1000.0;
        let Some(stats) = self.meter.record(frame_ms, cpu_ms) else {
            return;
        };
        // 굽는 중에는 CPU 가 바빠 프레임이 흔들린다 — 해상도 판단에서 뺀다
        if self.baking.is_none() {
            self.dynres.update(&stats);
        }
        if self.dynres.enabled
            && let Some(r) = self.renderer.as_mut()
        {
            r.set_render_scale(self.dynres.scale());
        }
        let scale = self
            .renderer
            .as_ref()
            .map_or(1.0, WgpuRenderer::render_scale);
        self.write_perf_log(now - started, &stats, scale);
    }

    fn write_perf_log(&mut self, since: Duration, stats: &FrameStats, scale: f32) {
        let quality = self.quality;
        if let Some(file) = self.perf_log.as_mut()
            && let Err(e) = file
                .write_all(perf::csv_line(since.as_secs_f32(), stats, scale, quality).as_bytes())
        {
            eprintln!("성능 로그를 쓰지 못함 — {e}");
            self.perf_log = None;
        }
    }

    fn set_quality(&mut self, quality: Quality) {
        if self.quality == quality {
            return;
        }
        self.quality = quality;
        self.dynres.set_quality(quality);
        self.particles.set_quality(quality);
        if let Some(r) = self.renderer.as_mut() {
            r.set_render_scale(self.dynres.scale());
        }
        // 굽기 설정이 달라진다 — 다시 굽는다
        self.ensure_bake();
        self.notify(format!("품질 {}", quality.label()), false);
    }

    /// 관찰 카메라를 시작 자리 뒤 위로.
    fn reset_view(&mut self) {
        let Some(p) = &self.project else { return };
        let spec = self.level.as_ref().map_or(&p.spec, |l| &l.spec);
        let player = &spec.player;
        let spawn = Vec3::from(player.spawn);
        let yaw = player.yaw_deg.to_radians();
        let back = Vec3::new(yaw.cos(), yaw.sin(), 0.0);
        // 시작 자리 조금 뒤 위에서 — 너무 멀리 빼면 둘레 벽 밖으로 나간다
        self.observe_cam.pos = spawn - back * 3.0 + Vec3::Z * 5.0;
        self.observe_cam.yaw = yaw;
        self.observe_cam.pitch = -0.42;
    }

    fn set_mode(&mut self, mode: Mode) {
        if self.mode == Some(mode) {
            return;
        }
        self.keep_rank(true);
        if mode == Mode::Play {
            self.rebuild_world();
            if let Some(w) = self.world.as_mut() {
                w.player.yaw += self.auto_turn;
            }
            if let Some(ui) = &self.ui {
                ui.ctx.memory_mut(|m| m.stop_text_input());
            }
        }
        if let Some(ui) = self.game_ui.as_mut() {
            match mode {
                Mode::Play => ui.show_only("main_menu"),
                Mode::Observe => ui.clear(),
            }
        }
        self.mode = Some(mode);
    }

    fn toggle_play(&mut self) {
        self.set_mode(if self.mode == Some(Mode::Play) {
            Mode::Observe
        } else {
            Mode::Play
        });
    }

    /// 메인 화면 없이 바로 전투로. 이미 플레이 중이면 처음부터 다시.
    fn play_now(&mut self) {
        if self.mode == Some(Mode::Play) {
            self.rebuild_world();
            // 쓰러졌다 다시 시작 — 이 맵에서 쉰 곳이 있으면 거기서
            if let (Some(w), Some(a), Some(l), Some(t)) = (
                self.world.as_mut(),
                &self.arsenal,
                &self.level,
                &self.armory.nest.table,
            ) && let Some((map, pad)) = &a.nest.rest
                && *map == l.id
                && !a.nest.is_broken(map, pad)
                && let Some(pad) = t.sites.get(map).and_then(|s| s.pad(pad))
            {
                beside(w, pad);
            }
        }
        self.set_mode(Mode::Play);
        self.show_hud();
    }

    fn show_hud(&mut self) {
        if let Some(ui) = self.game_ui.as_mut() {
            ui.show_only("hud");
        }
    }

    /// `HT_PICK` — 보관함 화면에서 차례로 누른 셈 친다: `w50`(무기) · `s1`(부품 칸) · `p2`(부품) · `c1`(조합) ·
    /// `x30`(0 번 모듈로 3 번 습격대) · `t6`(특성, 0 부터) · `r0`(특성 되돌리기) · `T2`(특성 계열) · `E0`(비서 속성) · `Q1`(액티브 칸 쓰기) · `d1`(배치 자리) · `m2`(모듈) · `g0`(놓기) ·
    /// `n1`(만들 것) · `h0`(직접) · `a0`(맡기기) · `l0`(계속) · `o1`(주문) · `i1`(소모품 쓰기) · `q30`(체력) · `z50`(자원) ·
    /// `v4`(시작 무기) · `V2`(저장) · `D3`(난이도).
    fn pick_for_check(&mut self, picks: &str) {
        for pick in picks.split(',') {
            let Some((kind, n)) = pick.split_at_checked(1) else {
                continue;
            };
            let Ok(n) = n.parse::<u32>() else { continue };
            let index = (n as usize).saturating_sub(1);
            match kind {
                "w" => self.armory_act(Act::Select(u64::from(n))),
                "s" => self.armory_act(Act::Slot(index)),
                "p" => self.armory_act(Act::Part(i64::from(n))),
                "c" => self.armory_act(Act::Preset(index)),
                "t" => self.armory_act(Act::Invest(n as usize)),
                "r" => self.armory_act(Act::Respec),
                "T" => self.armory_act(Act::TraitLine(index)),
                "E" => self.armory_act(Act::HelperElement),
                "d" => self.armory_act(Act::Pad(index)),
                "m" => self.armory_act(Act::Module(index)),
                "g" => self.armory_act(Act::PlaceModule),
                "y" => self.armory_act(Act::RepairModule),
                "k" => self.armory_act(Act::RemoveModule),
                "n" => self.armory_act(Act::Recipe(index)),
                "h" => self.armory_act(Act::MakeItem),
                "a" => self.armory_act(Act::Queue),
                "f" => self.armory_act(Act::Wear),
                "l" => self.armory_act(Act::QueueRepeat),
                "o" => self.armory_act(Act::Order(index)),
                "u" => self.armory_act(Act::Upgrade(index)),
                "b" => self.armory_act(Act::BuyUpgrade),
                "v" => self.handle(Command::PickStarter(index)),
                "V" => self.handle(Command::PickSave(index)),
                "D" => self.handle(Command::PickDifficulty(index)),
                "i" => self.auto_item = Some(index),
                "Q" => self.auto_skill = Some(index),
                "X" => self.auto_tool = Some(index),
                "M" => self.armory_act(Act::ToolMode(index)),
                "N" => self.armory_act(Act::ToolElement),
                "J" => {
                    if let Some(w) = self.world.as_mut() {
                        w.set_junk(n);
                    }
                }
                "j" => {
                    if let Some(w) = self.world.as_mut() {
                        w.shield.now = (n as f32).min(w.shield.max);
                    }
                }
                "q" => {
                    if let Some(w) = self.world.as_mut() {
                        w.player.health = n as i32;
                    }
                }
                "z" => {
                    if let (Some(a), Some(t)) = (self.arsenal.as_mut(), &self.armory.nest.table) {
                        a.nest.grant(t, n);
                    }
                }
                "e" => {
                    if let Some(w) = self.world.as_mut() {
                        w.start_incident(index);
                    }
                }
                "x" => {
                    if let Some(w) = self.world.as_mut() {
                        w.raid_for_check((n % 10) as usize, (n / 10) as usize);
                    }
                }
                _ => {}
            }
        }
    }

    /// `HT_UI_SCREEN` — 창 없이 화면 모양을 확인한다.
    fn show_for_check(&mut self, screen: &str) {
        match screen {
            "main_menu" => {
                if let Some(ui) = self.game_ui.as_mut() {
                    ui.show_only(screen);
                }
            }
            // 결과 화면은 월드 상태를 따라 저절로 열린다
            "result" => {
                if let Some(w) = self.world.as_mut() {
                    w.state = State::Won;
                }
            }
            "settings" => {
                self.open_screen("pause");
                self.open_screen(screen);
            }
            _ => self.open_screen(screen),
        }
    }

    fn open_screen(&mut self, name: &str) {
        if name == "settings" {
            self.draft = Some(self.settings.clone());
        }
        if crate::armory::SCREENS.contains(&name)
            && let (Some(a), Some(w)) = (&self.arsenal, &self.world)
        {
            self.armory.open(a, w.player.weapon);
        }
        if name == "mission" {
            self.armory.mission.get_or_insert(0);
        }
        if name == "saves" {
            self.keep_rank(true);
            let all = self.arsenal_path.as_deref().map(crate::saves::list);
            self.armory.saves = crate::saves::View::new(all.unwrap_or_default());
        }
        if name == "new_game" {
            let table = self.world.as_ref().and_then(|w| w.loot.as_ref());
            self.armory.starters = (0..table.map_or(0, |t| t.picks())).collect();
            self.armory.difficulty = self.armory.difficulties.first();
            self.armory.saved = self.arsenal_path.as_ref().is_some_and(|p| p.is_file());
        }
        if !self
            .game_ui
            .as_mut()
            .is_some_and(|ui| ui.back_to(name) || ui.open(name))
        {
            self.notify(format!("게임 화면 '{name}' 이 없습니다"), true);
        }
    }

    fn close_screen(&mut self) {
        if let Some(ui) = self.game_ui.as_mut() {
            ui.close_top();
        }
    }

    /// Esc — 전투 중이면 일시정지, 얹은 화면이면 닫기, 메인·결과 화면이면 관찰로.
    fn escape(&mut self) {
        match self.game_ui.as_ref().and_then(GameUi::top) {
            Some("hud" | "scope") => self.open_screen("pause"),
            None | Some("main_menu" | "result") => self.set_mode(Mode::Observe),
            Some(_) => self.close_screen(),
        }
    }

    /// UI 파일의 문제를 알린다 — 콘솔에 모두, 화면에 첫 줄.
    fn report_ui(&mut self, problems: &[String]) {
        for p in problems {
            eprintln!("게임 UI — {p}");
        }
        if let Some(first) = problems.first() {
            self.status = Some(Status {
                text: format!("게임 UI 문제 {}건 — {first}", problems.len()),
                error: true,
            });
        }
    }

    fn reload_ui(&mut self) {
        self.fx.reload();
        self.particles.reload();
        let (Some(ui), Some(p)) = (self.game_ui.as_mut(), self.project.as_ref()) else {
            return;
        };
        let problems = ui.reload(
            &p.dir,
            &p.spec,
            self.draft.as_ref().unwrap_or(&self.settings),
        );
        self.notify(String::from("게임 UI 를 다시 읽음"), false);
        self.report_ui(&problems);
    }

    /// 게임 UI 의 버튼 하나를 처리한다.
    fn handle(&mut self, cmd: Command) {
        match &cmd {
            Command::Armory(_) => {}
            Command::Resume | Command::CloseScreen => self.sound.play("ui_back"),
            _ => self.sound.play("ui_click"),
        }
        match cmd {
            // 가진 무기가 이어지는 게임만 고를 것이 있다
            Command::StartGame if self.world.as_ref().is_some_and(|w| w.loot.is_some()) => {
                self.open_screen("new_game");
            }
            Command::StartGame => self.show_hud(),
            Command::PickStarter(i) => {
                let table = self.world.as_ref().and_then(|w| w.loot.clone());
                if table.is_some_and(|t| !self.armory.pick_starter(i, &t)) {
                    self.sound.play("ui_error");
                }
            }
            Command::PickDifficulty(i) if i < self.armory.difficulties.levels.len() => {
                self.armory.difficulty = i;
            }
            Command::PickDifficulty(_) => {}
            Command::BeginGame => self.begin_game(),
            Command::LoadGame => {
                // 따로 보관한 저장이 있을 때만 고를 것이 있다
                let old = (self.arsenal_path.as_ref())
                    .is_some_and(|p| !crate::loot::shelved(p).is_empty());
                if old && self.arsenal.is_some() {
                    self.open_screen("saves");
                } else {
                    self.continue_game();
                }
            }
            Command::PickSave(i) => {
                if !self.armory.saves.pick(i) {
                    self.sound.play("ui_error");
                }
            }
            Command::SavesPage(by) => self.armory.saves.turn(by),
            Command::ResumeSave => self.resume_save(),
            Command::QuitGame => {
                self.keep_rank(true);
                self.exit = true;
            }
            Command::Restart => self.play_now(),
            Command::Pause => self.open_screen("pause"),
            Command::Resume | Command::CloseScreen => self.close_screen(),
            Command::Observe => self.set_mode(Mode::Observe),
            Command::OpenScreen(name) => self.open_screen(&name),
            Command::SelectWeapon(i) => {
                self.pick_weapon = Some(i);
            }
            Command::PickMission(i) => {
                self.armory.mission = Some(i);
                self.sound.play("ui_click");
            }
            Command::Depart => {
                let to = self.armory.mission;
                let open = |i: &usize| {
                    let w = self.world.as_ref()?;
                    Some(w.place.missions.get(*i)?.open)
                };
                match to.filter(|i| open(i) == Some(true)) {
                    Some(i) => self.handle(Command::Travel(i)),
                    None => self.sound.play("ui_error"),
                }
            }
            Command::Travel(i) => {
                let to = self
                    .world
                    .as_ref()
                    .and_then(|w| w.place.missions.get(i))
                    .map(|m| m.map.clone());
                if let Some(map) = to.filter(|m| self.may_enter(m)) {
                    self.show_hud();
                    self.enter_map(&map, "");
                }
            }
            Command::StepWeapon(step) => {
                if let Some(w) = self.world.as_ref().filter(|w| !w.weapons.is_empty()) {
                    let next = (w.player.weapon as i64 + step).rem_euclid(w.weapons.len() as i64);
                    self.pick_weapon = Some(next as usize);
                }
            }
            Command::Armory(act) => self.armory_act(act),
            Command::ApplySettings => self.apply_settings(),
            edit => {
                let Some(d) = self.draft.as_mut() else { return };
                match edit {
                    Command::CycleDisplayMode(n) => d.cycle_display_mode(n),
                    Command::CycleResolution(n) => d.cycle_resolution(n),
                    Command::StepMouseSens(v) => d.step_mouse_sens(v),
                    Command::StepAdsSens(v) => d.step_ads_sens(v),
                    Command::CycleCrosshairColor(n) => d.cycle_crosshair_color(n),
                    Command::StepCrosshairGap(v) => d.step_crosshair_gap(v),
                    Command::ToggleCrosshairDot => d.crosshair_dot = !d.crosshair_dot,
                    Command::ResetSettings => *d = Settings::default(),
                    _ => {}
                }
            }
        }
    }

    /// 고친 설정을 창·파일에 반영하고 설정 화면을 닫는다.
    fn apply_settings(&mut self) {
        let Some(next) = self.draft.take() else {
            return;
        };
        let old = std::mem::replace(&mut self.settings, next);
        let note = match &self.target {
            Some(target) if self.settings.window_differs(&old) => {
                self.settings.apply_window(target)
            }
            _ => None,
        };
        match (self.settings.save(), note) {
            (Err(e), _) => self.notify(format!("설정을 저장하지 못함 — {e}"), true),
            (Ok(()), Some(note)) => self.notify(note, true),
            (Ok(()), None) => self.notify(String::from("설정을 적용하고 저장함"), false),
        }
        self.close_screen();
    }

    /// 열린 화면이 게임을 멈추는가.
    fn paused(&self) -> bool {
        self.mode == Some(Mode::Play) && self.game_ui.as_ref().is_some_and(GameUi::wants_pause)
    }

    /// 게임 UI 한 프레임 — 3D 명령 뒤에 그리기 명령을 덧붙이고, 버튼을 처리하고, 커서 잠금을 맞춘다.
    /// **렌더 프레임 바깥에서** 부른다 (그림·글자판을 올린다).
    fn run_game_ui(&mut self, dt: f32) {
        let playing = self.mode == Some(Mode::Play);
        let input = self.pointer.take(self.viewport);
        if playing
            && input.left_pressed
            && self.game_ui.as_ref().and_then(GameUi::top) == Some("map")
            && let Some(at) = input.cursor
        {
            self.click_map(at);
        }
        if playing
            && let (Some(ui), Some(world), Some(renderer)) = (
                self.game_ui.as_mut(),
                self.world.as_ref(),
                self.renderer.as_mut(),
            )
        {
            let scoped = scope_on(world);
            let settings = self.draft.as_ref().unwrap_or(&self.settings);
            ui.sync(world.state, scoped);
            ui.set_calm(world.third_person());
            ui.set_reticle(settings);
            let values = game_ui::values(&game_ui::Source {
                world,
                settings,
                stats: self.meter.last(),
                playing,
                scoped,
                rows: ui.hud_rows(),
                armory: self.arsenal.as_ref().map(|a| (a, &self.armory)),
                browsing: ui.browsing(),
            });
            let view = (self.viewport[2] as f32, self.viewport[3] as f32);
            ui.prepare(renderer, view, &values);
            for cmd in ui.frame(view, &values, input, dt, &mut self.commands) {
                self.handle(cmd);
            }
        }
        if !self
            .game_ui
            .as_ref()
            .is_some_and(|ui| ui.is_open("settings"))
        {
            self.draft = None;
        }
        // 커서는 화면이 정한다 — 마우스를 쓰는 화면이 없을 때만 잠근다
        let lock = self.mode == Some(Mode::Play)
            && !self.game_ui.as_ref().is_some_and(GameUi::wants_cursor);
        if lock != self.cursor_locked {
            self.lock_cursor(lock);
        }
    }

    fn lock_cursor(&mut self, lock: bool) {
        let Some(target) = &self.target else { return };
        let window = target.window();
        if lock {
            let grabbed = window
                .set_cursor_grab(CursorGrabMode::Locked)
                .or_else(|_| window.set_cursor_grab(CursorGrabMode::Confined));
            if let Err(e) = grabbed {
                eprintln!("커서를 잠그지 못함 — {e}");
            }
            window.set_cursor_visible(false);
        } else {
            let _ = window.set_cursor_grab(CursorGrabMode::None);
            window.set_cursor_visible(true);
        }
        self.cursor_locked = lock;
        self.drop_look = lock;
        // 잠겨 있던 동안의 자리·누름은 화면과 상관없다
        self.pointer = Pointer::default();
    }

    fn send_prompt(&mut self) {
        let Some(project) = &self.project else { return };
        let text = self.prompt.trim().to_owned();
        if text.is_empty() {
            return;
        }
        let history: Vec<(String, String)> = project
            .turns
            .iter()
            .map(|t| (t.prompt.clone(), t.summary.clone()))
            .collect();
        if self.generator.start(
            &project.spec,
            &history,
            &text,
            self.fresh,
            &surface::project_names(&project.dir),
        ) {
            self.status = Some(Status {
                text: format!("생성 중 — {text}"),
                error: false,
            });
            self.pending_prompt = Some(text);
            self.prompt.clear();
        }
    }

    fn poll_generator(&mut self) {
        let Some(event) = self.generator.poll() else {
            return;
        };
        let prompt = self.pending_prompt.take().unwrap_or_default();
        match event {
            GenEvent::Done {
                spec,
                summary,
                notes,
                elapsed,
            } => {
                let Some(project) = self.project.as_mut() else {
                    return;
                };
                let mut spec = spec;
                spec.keep_options(&project.spec);
                project.replace(
                    *spec,
                    Some(Turn {
                        prompt,
                        summary: summary.clone(),
                    }),
                );
                let saved = project.save();
                let was_playing = self.mode == Some(Mode::Play);
                self.rebuild_world();
                if !was_playing {
                    self.reset_view();
                }
                let mut line = format!("{summary} ({:.0}초)", elapsed.as_secs_f32());
                if !notes.is_empty() {
                    line.push_str(&format!(" — 엔진이 다듬음: {}", notes.join(", ")));
                }
                match saved {
                    Ok(()) => self.notify(line, false),
                    Err(e) => self.notify(format!("{line} — 저장 실패: {e}"), true),
                }
            }
            GenEvent::Failed(e) => {
                // 못 보낸 요청은 입력칸에 되돌려 고쳐 보내게
                if self.prompt.is_empty() {
                    self.prompt = prompt;
                }
                self.notify(e, true);
            }
        }
    }

    fn apply(&mut self, a: Actions) {
        if let Some(v) = a.viewport {
            self.viewport = v;
        }
        if a.send {
            self.send_prompt();
        }
        if a.toggle_play {
            self.toggle_play();
        }
        if a.play_now {
            self.play_now();
        }
        if a.reload_ui {
            self.reload_ui();
        }
        if a.restart {
            if self.mode == Some(Mode::Play) {
                self.play_now();
            } else {
                self.rebuild_world();
            }
        }
        if a.reset_view {
            self.reset_view();
        }
        let mut changed = false;
        if let Some(p) = self.project.as_mut() {
            if a.undo && p.undo() {
                changed = true;
            }
            if a.redo && p.redo() {
                changed = true;
            }
        }
        if changed {
            self.rebuild_world();
            self.save_project();
        }
        if a.save {
            self.save_project();
        }
        if a.switch_project {
            match project::relaunch(None) {
                Ok(()) => self.exit = true,
                Err(e) => self.notify(e, true),
            }
        }
        if a.quit {
            self.exit = true;
        }
        if let Some(q) = a.set_quality {
            self.set_quality(q);
        }
        if a.toggle_dynres {
            self.dynres.enabled = !self.dynres.enabled;
            if let Some(r) = self.renderer.as_mut() {
                r.set_render_scale(self.dynres.scale());
            }
        }
        if a.toggle_perf {
            self.show_perf = !self.show_perf;
        }
        if let Some(id) = a.open_map {
            self.enter_map(&id, "");
        }
        if a.toggle_style {
            self.style_on = !self.style_on;
        }
        if let Some((sfx, music)) = a.set_volumes {
            for s in [Some(&mut self.settings), self.draft.as_mut()]
                .into_iter()
                .flatten()
            {
                (s.sfx_volume, s.music_volume) = (sfx, music);
            }
            self.sound.set_volumes(sfx, music);
        }
        if a.save_volumes
            && let Err(e) = self.settings.save()
        {
            self.notify(format!("음량을 저장하지 못함 — {e}"), true);
        }
        if a.toggle_texture {
            self.texture_off = !self.texture_off;
            self.ensure_bake();
        }
    }

    fn save_project(&mut self) {
        if let Some(p) = &self.project {
            match p.save() {
                Ok(()) => self.notify(String::from("저장함"), false),
                Err(e) => self.notify(format!("저장 실패 — {e}"), true),
            }
        }
    }

    /// 이번 프레임의 카메라 — 플레이면 플레이어 눈, 아니면 관찰 카메라.
    fn frame_camera(&self, alpha: f32) -> Camera3d {
        let mut cam = match (self.mode, &self.world) {
            (Some(Mode::Play), Some(w)) => Camera3d {
                pos: w.player.prev_pos.lerp(w.player.pos, alpha)
                    + Vec3::Z
                        * (EYE_HEIGHT
                            - (w.player.prev_dip + (w.player.dip - w.player.prev_dip) * alpha)
                            - w.player.stance.drop(alpha)),
                yaw: w.player.yaw,
                pitch: w.player.view_pitch(),
                // 정조준 — 시야를 당긴다 (저격은 크게)
                fov_y: self.observe_cam.fov_y
                    * (1.0 + (w.weapon().map_or(1.0, crate::sim::aim_zoom) - 1.0) * w.player.aim)
                    * (1.0 + 0.08 * w.player.sprint)
                    // 그래플에 끌려가는 동안 시야를 넓혀 속도감
                    * (1.0
                        + if w.player.grapple.is_some() && w.player.grapple_fly <= 0.0 {
                            0.12 * (w.player.grapple_time * 4.0).min(1.0)
                        } else {
                            0.0
                        }),
                ..self.observe_cam
            },
            _ => self.observe_cam,
        };
        // 대기실은 어깨 뒤에서 본다
        if let (Some(Mode::Play), Some(w)) = (self.mode, &self.world) {
            cam.pos = w.camera_from(cam.pos, alpha);
        }
        cam.viewport = (self.viewport[2].max(1), self.viewport[3].max(1));
        cam
    }

    fn run_ui(&mut self) -> Option<(UiFrame, Actions)> {
        let perf_lines = self.show_perf.then(|| self.perf_lines());
        let loading = self.loading();
        let size = (self.viewport[2] as f32, self.viewport[3] as f32);
        let compass = (self.world.as_ref().zip(self.game_ui.as_mut()))
            .filter(|(w, _)| self.mode == Some(Mode::Play) && crate::field::has_compass(w))
            .and_then(|(w, ui)| {
                let strip = ui.compass_rect(size)?;
                let own = self.arsenal.as_ref().map(|a| (a, &self.armory));
                Some((strip, crate::field::marks(w, own)))
            });
        let map = (self.world.as_ref().zip(self.game_ui.as_ref()))
            .filter(|(_, ui)| self.mode == Some(Mode::Play) && ui.top() == Some("map"))
            .and_then(|(w, ui)| {
                let own = self.arsenal.as_ref().map(|a| (a, &self.armory));
                let rect = ui.widget_rect("map", "map_view", size)?;
                Some((rect, crate::field::marks(w, own)))
            });
        let roll = view_roll(self.mode, &self.world, 1.0);
        let view_proj = render::tilted_view_proj(&self.frame_camera(1.0), roll);
        let (ui, target) = (self.ui.as_mut()?, self.target.as_ref()?);
        // 땅 그림은 맵마다 한 번만 만든다
        if map.is_some()
            && let (Some(l), Some(w)) = (&self.level, &self.world)
            && self.map_art.as_ref().is_none_or(|(id, _)| *id != l.id)
            && let Some((side, rgba)) = crate::progress::draw(l, w)
        {
            let art = egui::ColorImage::from_rgba_unmultiplied([side, side], &rgba);
            let art = ui
                .ctx
                .load_texture("map", art, egui::TextureOptions::LINEAR);
            self.map_art = Some((l.id.clone(), MapArt(art)));
        }
        let raw = ui.state.take_egui_input(target.window());
        let mut actions = Actions::default();
        let mut chosen = None;
        let view = UiView {
            project: self.project.as_ref(),
            world: self.world.as_ref(),
            mode: self.mode.unwrap_or(Mode::Observe),
            busy: self
                .generator
                .busy_since()
                .map(|at| at.elapsed().as_secs_f32()),
            status: self.status.as_ref(),
            hud: (self.mode == Some(Mode::Play)
                && self.game_ui.as_ref().and_then(GameUi::top) == Some("hud"))
            .then(|| {
                let (up, down) = game_ui::fit(self.viewport[2] as f32, self.viewport[3] as f32);
                up as f32 * down
            }),
            view_proj,
            compass,
            map: map
                .zip(self.map_art.as_ref())
                .map(|(m, art)| (m.0, m.1, art.1.0.id())),
            threats: self.mode == Some(Mode::Play)
                && matches!(
                    self.game_ui.as_ref().and_then(GameUi::top),
                    Some("hud" | "scope")
                ),
            texture: !self.texture_off,
            volumes: self.settings.volumes(),
            dash_art: self.fx.has("fx_dash"),
            slots: (self.game_ui.as_ref()).map_or_else(Default::default, GameUi::slots),
            baking: self.baking.is_some(),
            loading,
            maps: self.worlds.as_ref().map(|w| &w.manifest),
            level: self.level.as_ref(),
            quality: self.quality,
            dynres: self.dynres.enabled,
            style: self.style_on,
            perf: perf_lines,
        };
        let launcher = &mut self.launcher;
        let prompt = &mut self.prompt;
        let fresh = &mut self.fresh;
        let output = ui.ctx.run_ui(raw, |ui| {
            if let Some(l) = launcher.as_mut() {
                chosen = l.show(ui);
                return;
            }
            main_ui(ui, &view, prompt, fresh, &mut actions);
        });
        self.typing = ui.ctx.egui_wants_keyboard_input();
        ui.state
            .handle_platform_output(target.window(), output.platform_output);
        let primitives = ui.ctx.tessellate(output.shapes, output.pixels_per_point);
        if let Some(dir) = chosen {
            self.open_project(&dir);
        }
        Some((
            UiFrame {
                primitives,
                textures_delta: output.textures_delta,
                pixels_per_point: output.pixels_per_point,
            },
            actions,
        ))
    }

    fn capture_if_planned(&mut self, before_draw: bool) {
        let Some(shot) = self.shot.as_mut() else {
            return;
        };
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        if before_draw {
            if !shot.requested && self.frame >= shot.frame {
                match renderer.request_capture() {
                    Ok(()) => shot.requested = true,
                    Err(e) => {
                        eprintln!("스크린샷 불가 — {e}");
                        self.exit = true;
                    }
                }
            }
            return;
        }
        if let Some(result) = renderer.take_capture() {
            match result
                .map_err(|e| e.to_string())
                .and_then(|c| save_png(&shot.path, &c).map_err(|e| e.to_string()))
            {
                Ok(()) => println!("스크린샷 — {}", shot.path.display()),
                Err(e) => eprintln!("스크린샷 실패 — {e}"),
            }
            self.exit = true;
        }
    }

    /// 지금 화면·맵·전투 상태에 맞는 배경음악을 튼다 (파일이 없으면 조용히 넘어간다).
    fn sync_music(&mut self) {
        let track = if self.mode != Some(Mode::Play) {
            None
        } else if (self.game_ui.as_ref()).is_some_and(|ui| ui.is_open("main_menu")) {
            Some("bgm_main_menu")
        } else if let Some(w) = &self.world {
            let foe = |boss: bool| {
                (w.enemies.iter()).any(|e| e.alive() && e.alert && (!boss || e.boss()))
            };
            match self.level.as_ref().map(|l| &l.music) {
                _ if w.place.peaceful => Some("bgm_lobby"),
                Some(m) if foe(true) => Some(m.boss.as_str()),
                Some(m) if foe(false) => Some(m.combat.as_str()),
                Some(m) => Some(m.explore.as_str()),
                None => None,
            }
        } else {
            None
        };
        self.sound.play_music(track);
        self.sync_loops();
    }

    /// 이어지는 소리 — 종류마다 가장 가까운 것 하나. 함선 안에서는 낮은 울림. 파일이 없는 것은 조용하다.
    fn sync_loops(&mut self) {
        let mut loops = Loops::default();
        let live = self.mode == Some(Mode::Play) && !self.paused();
        if let (true, Some(w), Some(l)) = (live, &self.world, &self.level) {
            let nest = self.arsenal.as_ref().map(|a| &a.nest);
            let table = self.armory.nest.table.as_ref();
            for p in &w.posts {
                let key = match p.kind {
                    PostKind::Gadget => {
                        let field = (p.gadget)
                            .is_some_and(|g| g.device == Device::Field && g.sprung.is_some());
                        if !field || p.broken {
                            continue;
                        }
                        "trap_field_loop"
                    }
                    _ if p.broken => "module_broken_loop",
                    PostKind::Harvester => {
                        let digs = nest
                            .zip(table)
                            .is_some_and(|(n, t)| n.digging(t, &l.id, &p.id));
                        if !digs {
                            continue;
                        }
                        "harvester_loop"
                    }
                    PostKind::Warp => "warp_loop",
                    PostKind::Turret => continue,
                };
                loops.near(w, key, p.pos + Vec3::Z);
            }
            for (a, b) in w.fences() {
                loops.near(w, "fence_loop", a.lerp(b, 0.5));
            }
            for p in w.pools() {
                loops.near(w, "napalm_loop", p.at);
            }
            if w.place.peaceful && table.is_some() {
                loops.mine("ship_hum_loop");
            }
            if w.last_stand().is_some() {
                loops.mine("last_stand_loop");
            }
            if w.player.hovering {
                loops.mine("move_hover_loop");
            }
            if w.player.grapple.is_some() && w.player.grapple_fly <= 0.0 {
                loops.mine("grapple_reel_loop");
            }
        }
        self.sound.set_loops(&loops.0);
    }
}

/// 이어지는 소리의 이름과 지금 크기 — 크기가 없으면 멈춘다.
struct Loops([(&'static str, Option<(f32, f32)>); 10]);

impl Default for Loops {
    fn default() -> Self {
        Self(
            [
                "harvester_loop",
                "warp_loop",
                "module_broken_loop",
                "ship_hum_loop",
                "trap_field_loop",
                "fence_loop",
                "last_stand_loop",
                "move_hover_loop",
                "grapple_reel_loop",
                "napalm_loop",
            ]
            .map(|key| (key, None)),
        )
    }
}

impl Loops {
    fn set(&mut self, key: &str, gain: (f32, f32)) {
        let louder = |old: (f32, f32)| gain.0 + gain.1 > old.0 + old.1;
        if let Some(slot) = self.0.iter_mut().find(|l| l.0 == key)
            && slot.1.is_none_or(louder)
        {
            slot.1 = Some(gain);
        }
    }

    /// 내게서 나는 소리.
    fn mine(&mut self, key: &str) {
        self.set(key, (1.0, 1.0));
    }

    /// `at` 에서 나는 소리 — 45m 밖에서는 들리지 않는다.
    fn near(&mut self, w: &World, key: &str, at: Vec3) {
        let eye = w.player.eye();
        let near = 1.0 - eye.distance(at) / 45.0;
        if near > 0.0
            && let Some((a, b)) = crate::sim::sound::hear(eye, w.player.yaw, at)
        {
            self.set(key, (a * near, b * near));
        }
    }
}

/// UI 가 읽는 것.
struct UiView<'a> {
    project: Option<&'a Project>,
    world: Option<&'a World>,
    mode: Mode,
    /// 생성 중이면 몇 초째인지.
    busy: Option<f32>,
    status: Option<&'a Status>,
    /// 전투 화면이 맨 위면 그 배율 (물리 픽셀 / UI 픽셀).
    hud: Option<f32>,
    /// 돌진의 그림이 있는가.
    dash_art: bool,
    /// 부품으로 그리는 전투 화면의 칸.
    slots: crate::slots::Drawn,
    /// 라이팅을 굽는 중인가.
    baking: bool,
    /// 맵이 준비되지 않아 게임이 기다리는 중인가.
    loading: bool,
    maps: Option<&'a nexus_world::WorldManifest>,
    level: Option<&'a Level>,
    quality: Quality,
    dynres: bool,
    style: bool,
    texture: bool,
    volumes: (f32, f32),
    /// 맞은 방향을 그린다 (전투 화면·조준경).
    threats: bool,
    /// 월드 → 클립 행렬 — 적 위에 표시를 그린다.
    view_proj: nexus_core::Mat4,
    /// 나침반 띠의 자리(물리 픽셀, 뷰 안)와 표시들.
    compass: Option<([f32; 4], Vec<crate::field::Mark>)>,
    /// 전체 지도 — 자리(물리 픽셀, 뷰 안), 표시들, 땅 그림.
    map: Option<([f32; 4], Vec<Mark>, egui::TextureId)>,
    /// 성능 표시 — 켜져 있으면 줄들.
    perf: Option<Vec<String>>,
}

/// 고개 기울기 — 플레이 중 벽을 달릴 때만.
fn view_roll(mode: Option<Mode>, world: &Option<World>, alpha: f32) -> f32 {
    match world {
        Some(w) if mode == Some(Mode::Play) => {
            let k = &w.player.parkour;
            k.prev_roll + (k.roll - k.prev_roll) * alpha
        }
        _ => 0.0,
    }
}

/// 저격 조준경을 띄우는가 — 저격 배율 무기로 깊이 조준했을 때.
fn scope_on(w: &World) -> bool {
    w.player.aim > 0.85 && w.weapon().is_some_and(|wp| crate::sim::aim_zoom(wp) < 0.5)
}

fn main_ui(
    ui: &mut egui::Ui,
    v: &UiView<'_>,
    prompt: &mut String,
    fresh: &mut bool,
    a: &mut Actions,
) {
    let ctx = ui.ctx().clone();
    // 단축키 — 글자를 치는 중이 아니면
    if !ctx.egui_wants_keyboard_input() {
        use egui::{Key, KeyboardShortcut, Modifiers};
        ctx.input_mut(|i| {
            a.redo |= i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::Y));
            a.undo |= i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::Z));
            a.save |= i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::S));
        });
    }

    egui::Panel::top("menu_bar").show(ui, |ui| {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("파일", |ui| {
                if ui.button("저장   Ctrl+S").clicked() {
                    a.save = true;
                }
                if ui.button("다른 프로젝트…").clicked() {
                    a.switch_project = true;
                }
                ui.separator();
                if ui.button("끝내기").clicked() {
                    a.quit = true;
                }
            });
            ui.menu_button("편집", |ui| {
                let (can_undo, can_redo) = v
                    .project
                    .map_or((false, false), |p| (p.can_undo(), p.can_redo()));
                if ui
                    .add_enabled(can_undo, egui::Button::new("되돌리기   Ctrl+Z"))
                    .clicked()
                {
                    a.undo = true;
                }
                if ui
                    .add_enabled(can_redo, egui::Button::new("다시 하기   Ctrl+Y"))
                    .clicked()
                {
                    a.redo = true;
                }
            });
            ui.menu_button("플레이", |ui| {
                let label = if v.mode == Mode::Play {
                    "관찰로   F5"
                } else {
                    "플레이   F5"
                };
                if ui.button(label).clicked() {
                    a.toggle_play = true;
                }
                if ui.button("메인 화면 없이 바로 플레이   Shift+F5").clicked() {
                    a.play_now = true;
                }
                if ui.button("처음부터 다시").clicked() {
                    a.restart = true;
                }
                if ui.button("시점 초기화").clicked() {
                    a.reset_view = true;
                }
            });
            if let Some(maps) = v.maps {
                ui.menu_button("맵", |ui| {
                    for m in &maps.maps {
                        let here = v.level.is_some_and(|l| l.id == m.id);
                        if ui.radio(here, &m.name).clicked() {
                            a.open_map = Some(m.id.clone());
                        }
                    }
                });
            }
            ui.menu_button("보기", |ui| {
                ui.label("품질");
                for q in [Quality::Low, Quality::High] {
                    let hint = match q {
                        Quality::Low => "낮음 — 내장 그래픽",
                        Quality::High => "높음 — 외장 (GTX 1060 급)",
                    };
                    if ui.radio(v.quality == q, hint).clicked() {
                        a.set_quality = Some(q);
                    }
                }
                ui.separator();
                let (mut sfx, mut music) = v.volumes;
                let bars = [("효과음", &mut sfx), ("배경음악", &mut music)].map(|(name, at)| {
                    let bar = egui::Slider::new(at, 0.0..=1.0)
                        .text(name)
                        .custom_formatter(|x, _| format!("{:.0}%", x * 100.0));
                    ui.add(bar)
                });
                if bars.iter().any(egui::Response::changed) {
                    a.set_volumes = Some((sfx, music));
                }
                // 끄는 동안에는 소리만 바꾸고, 놓으면 저장한다
                a.save_volumes = bars.iter().any(|b| b.drag_stopped() || b.lost_focus());
                ui.separator();
                if ui
                    .checkbox(&mut v.dynres.clone(), "동적 해상도 (60fps 지키기)")
                    .clicked()
                {
                    a.toggle_dynres = true;
                }
                if ui
                    .checkbox(&mut v.style.clone(), "코믹 화풍 (명세가 Comic 일 때)")
                    .clicked()
                {
                    a.toggle_style = true;
                }
                if ui.checkbox(&mut v.texture.clone(), "표면 텍스처").clicked() {
                    a.toggle_texture = true;
                }
                if ui.button("성능 표시   F3").clicked() {
                    a.toggle_perf = true;
                }
                if ui.button("게임 UI · 이펙트 그림 다시 읽기   F6").clicked() {
                    a.reload_ui = true;
                }
            });
            if let Some(p) = v.project {
                ui.separator();
                ui.strong(&p.name);
                ui.weak(v.level.map_or(&p.spec.title, |l| &l.name));
            }
        });
    });

    prompt_panel(ui, v, prompt, fresh, a);

    egui::CentralPanel::no_frame().show(ui, |ui| {
        let rect = ui.max_rect();
        let ppp = ui.ctx().pixels_per_point();
        a.viewport = Some([
            (rect.min.x * ppp).round().max(0.0) as u32,
            (rect.min.y * ppp).round().max(0.0) as u32,
            (rect.width() * ppp).round().max(1.0) as u32,
            (rect.height() * ppp).round().max(1.0) as u32,
        ]);
        // 빈 자리를 누르면 입력칸에서 포커스를 뺀다 (게임 키가 먹게)
        let response = ui.allocate_rect(rect, egui::Sense::hover());
        if response.hovered() && ui.input(|i| i.pointer.any_pressed()) {
            ui.ctx().memory_mut(|m| m.stop_text_input());
        }
        overlay(ui, rect, v);
    });
}

fn prompt_panel(
    ui: &mut egui::Ui,
    v: &UiView<'_>,
    prompt: &mut String,
    fresh: &mut bool,
    a: &mut Actions,
) {
    egui::Panel::right("prompt")
        .resizable(true)
        .default_size(PROMPT_WIDTH)
        .show(ui, |ui| {
            ui.add_space(4.0);
            ui.heading("프롬프트");
            ui.weak(if v.maps.is_some() {
                "월드맵 프로젝트 — 요청은 무기·이동 능력·적 수치를 고칩니다. 맵은 월드맵 디자이너로 고칩니다."
            } else {
                "만들고 싶은 게임을 말로 설명하세요. 보낼 때마다 지금 게임을 고칩니다."
            });
            ui.separator();

            let input_h = 150.0;
            egui::ScrollArea::vertical()
                .id_salt("turns")
                .stick_to_bottom(true)
                .auto_shrink([false, false])
                .max_height((ui.available_height() - input_h).max(80.0))
                .show(ui, |ui| {
                    let Some(p) = v.project else { return };
                    if p.turns.is_empty() {
                        ui.weak(
                            "예) \"밤의 창고 단지. 컨테이너 사이로 적 8명, 손전등 같은 불빛.\"",
                        );
                        ui.weak("예) \"적을 두 배로 늘리고 저격수 둘을 지붕에 올려 줘\"");
                    }
                    for t in &p.turns {
                        egui::Frame::new()
                            .fill(ui.visuals().faint_bg_color)
                            .corner_radius(4.0)
                            .inner_margin(6.0)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(egui::RichText::new(&t.prompt).strong());
                            });
                        ui.label(&t.summary);
                        ui.add_space(8.0);
                    }
                    if let Some(secs) = v.busy {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(format!("Claude 가 만드는 중… {secs:.0}초"));
                        });
                    }
                });

            ui.separator();
            if let Some(s) = v.status {
                let color = if s.error {
                    egui::Color32::from_rgb(235, 110, 100)
                } else {
                    ui.visuals().weak_text_color()
                };
                ui.colored_label(color, &s.text);
            }
            let busy = v.busy.is_some();
            let edit = ui.add_enabled(
                !busy,
                egui::TextEdit::multiline(prompt)
                    .desired_rows(4)
                    .desired_width(f32::INFINITY)
                    .hint_text("요청을 입력 — Ctrl+Enter 로 보내기"),
            );
            let ctrl_enter = edit.has_focus()
                && ui.input(|i| i.key_pressed(egui::Key::Enter) && i.modifiers.command);
            ui.horizontal(|ui| {
                let can_send = !busy && !prompt.trim().is_empty() && v.project.is_some();
                if ui
                    .add_enabled(can_send, egui::Button::new("보내기"))
                    .clicked()
                    || (ctrl_enter && can_send)
                {
                    a.send = true;
                }
                ui.checkbox(fresh, "처음부터 새로 만들기");
            });
        });
}

/// 적 위의 표시 — 벽 너머의 적(「정찰 신호」)은 마름모, 센 적의 약점(「약점 발견」)은 과녁.
fn draw_signals(
    painter: &egui::Painter,
    rect: egui::Rect,
    w: &World,
    view_proj: &nexus_core::Mat4,
) {
    let on_screen = |at: Vec3| {
        let clip = *view_proj * at.extend(1.0);
        let (x, y) = (clip.x / clip.w, clip.y / clip.w);
        (clip.w > 0.1 && x.abs() < 1.0 && y.abs() < 1.0)
            .then(|| rect.center() + egui::vec2(x * rect.width() * 0.5, -y * rect.height() * 0.5))
    };
    let unit = rect.height() / 900.0;
    let ink = egui::Stroke::new(4.0 * unit, egui::Color32::from_black_alpha(170));
    // 그림은 32px, 1080p 기준
    let art = |at: egui::Pos2, name: &str, size: f32| {
        let place = egui::Rect::from_center_size(
            at,
            egui::Vec2::splat(32.0 * size * rect.height() / 1080.0),
        );
        paint_picture(painter, place, name, 1.0)
    };
    for at in w.scouted().into_iter().filter_map(on_screen) {
        if art(at, "mark_scout", 1.0) {
            continue;
        }
        let r = 9.0 * unit;
        let points = [(0.0, -r), (r, 0.0), (0.0, r), (-r, 0.0)].map(|(x, y)| at + egui::vec2(x, y));
        let color = egui::Color32::from_rgb(120, 230, 255);
        for stroke in [ink, egui::Stroke::new(2.0 * unit, color)] {
            painter.add(egui::Shape::closed_line(points.to_vec(), stroke));
        }
    }
    // 「포격 유도」 — 폭격이 따라갈 적
    for at in w.guide_marks().into_iter().filter_map(on_screen) {
        if art(at, "mark_guided", 1.0) {
            continue;
        }
        let r = 8.0 * unit;
        let points = [(-r, -r), (r, -r), (0.0, r * 0.7)].map(|(x, y)| at + egui::vec2(x, y));
        let color = egui::Color32::from_rgb(255, 150, 50);
        for stroke in [ink, egui::Stroke::new(2.0 * unit, color)] {
            painter.add(egui::Shape::closed_line(points.to_vec(), stroke));
        }
    }
    for (at, aimed) in w.remote_marks() {
        let Some(at) = on_screen(at) else { continue };
        if art(at, "mark_trap", if aimed { 1.4 } else { 1.0 }) {
            continue;
        }
        let r = if aimed { 11.0 } else { 7.0 } * unit;
        let color = egui::Color32::from_rgb(255, if aimed { 220 } else { 130 }, 50);
        for stroke in [ink, egui::Stroke::new(2.0 * unit, color)] {
            painter.circle_stroke(at, r, stroke);
        }
        painter.circle_filled(at, 2.5 * unit, color);
    }
    for at in w.weak_spots().into_iter().filter_map(on_screen) {
        if art(at, "mark_weak", 1.0) {
            continue;
        }
        let color = egui::Color32::from_rgb(255, 90, 60);
        for stroke in [ink, egui::Stroke::new(2.0 * unit, color)] {
            painter.circle_stroke(at, 11.0 * unit, stroke);
            for (x, y) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                let d = egui::vec2(x, y) * unit;
                painter.line_segment([at + d * 11.0, at + d * 17.0], stroke);
            }
        }
    }
}

/// 뷰 위에 덧그리는 것 — 관찰 안내·성능 표시와, 게임 UI([`crate::game_ui`])에 아직 자리가 없는
/// 이동 능력 표시(회피·공중 점프·그래플·호버).
/// 맞은 방향 — 쏜 쪽 화면 가장자리가 붉어지고, 조준점 둘레에 그쪽을 가리키는 쐐기가 뜬다.
/// 고개를 돌리면 따라 돌아서, 쐐기를 위로 맞추면 쏜 적이 정면이다. 세게 맞을수록 넓고 굵다.
fn draw_threats(painter: &egui::Painter, rect: egui::Rect, w: &World) {
    let p = &w.player;
    let c = rect.center();
    let radius = rect.height() * 0.2;
    let tint = |rgb: (u8, u8, u8), a: f32| {
        egui::Color32::from_rgba_unmultiplied(rgb.0, rgb.1, rgb.2, (a * 255.0) as u8)
    };
    for t in &p.threats {
        let Some(a) = t.bearing(p.eye(), p.yaw) else {
            continue;
        };
        let k = (t.age / crate::sim::THREAT_TIME).clamp(0.0, 1.0);
        let fade = 1.0 - (k * 1.6 - 0.6).max(0.0);
        let power = (t.weight * 5.0).clamp(0.25, 1.0);
        let dir = |a: f32| egui::vec2(a.sin(), -a.cos());

        // 가장자리 — 가운데에서 그 방향으로 쏜 선이 화면 끝에 닿는 곳을 중심으로 번진다
        let glow = (0.5 + 0.4 * power) * (1.0 - k).powf(1.5);
        let d = dir(a);
        let reach = (rect.width() * 0.5 / d.x.abs().max(1e-4))
            .min(rect.height() * 0.5 / d.y.abs().max(1e-4));
        let at = c + d * reach;
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(at, tint((200, 16, 20), glow));
        let size = egui::vec2(0.45, 0.55) * rect.height();
        const STEPS: u32 = 24;
        for i in 0..=STEPS {
            let s = i as f32 / STEPS as f32 * std::f32::consts::TAU;
            mesh.colored_vertex(
                at + egui::vec2(s.cos() * size.x, s.sin() * size.y),
                egui::Color32::TRANSPARENT,
            );
            if i > 0 {
                mesh.add_triangle(0, i, i + 1);
            }
        }
        painter.add(egui::Shape::mesh(mesh));

        // 쐐기 — 바깥으로 튀어나왔다 제자리로, 검은 잉크 테두리
        let r = radius * (1.0 + 0.18 * (1.0 - (t.age / 0.12).min(1.0)));
        let half = 0.16 + 0.2 * power;
        let thick = radius * (0.11 + 0.1 * power);
        let wedge = |grow: f32, color: egui::Color32| {
            let mut mesh = egui::Mesh::default();
            let half = half + grow / r;
            const N: u32 = 16;
            for i in 0..=N {
                let s = i as f32 / N as f32 * 2.0 - 1.0;
                let d = dir(a + s * half);
                // 가운데가 굵고 끝이 뾰족하다
                let body = thick * (1.0 - s * s);
                mesh.colored_vertex(c + d * (r - grow), color);
                mesh.colored_vertex(c + d * (r + body + grow), color);
                if i > 0 {
                    let b = i * 2;
                    mesh.add_triangle(b - 2, b - 1, b);
                    mesh.add_triangle(b - 1, b + 1, b);
                }
            }
            painter.add(egui::Shape::mesh(mesh));
        };
        let line = (rect.height() * 0.003).max(1.5);
        wedge(line, tint((20, 6, 10), 0.85 * fade));
        wedge(0.0, tint((255, 62, 48), 0.95 * fade));
    }
}

/// 나침반 띠 — 15도마다 눈금, 네 방위, 거점·함선·모듈의 표시. 틀은 전투 화면이 그린다.
fn draw_compass(ui: &egui::Ui, view: egui::Rect, strip: [f32; 4], marks: &[Mark], w: &World) {
    let ppp = ui.ctx().pixels_per_point();
    let [x, y, wide, tall] = strip.map(|v| v / ppp);
    let rect = egui::Rect::from_min_size(view.min + egui::vec2(x, y), egui::vec2(wide, tall));
    let painter = ui.painter_at(rect.intersect(view));
    let at = |turn: f32| rect.center().x + turn / REACH * rect.width() * 0.5;
    // 끝으로 갈수록 옅게
    let fade = |turn: f32| ((1.0 - turn.abs() / REACH) * 5.0).clamp(0.0, 1.0);
    let k = rect.height() / 30.0;
    for step in 0..24 {
        let around = (step as f32 * 15.0).to_radians();
        let off = w.player.yaw - around;
        let turn =
            (off + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        if turn.abs() >= REACH {
            continue;
        }
        let tint = |a: f32| egui::Color32::from_white_alpha((a * fade(turn) * 255.0) as u8);
        // +X 가 동쪽, 반시계로
        if step % 6 == 0 {
            painter.text(
                egui::pos2(at(turn), rect.center().y),
                egui::Align2::CENTER_CENTER,
                ["동", "북", "서", "남"][step / 6],
                egui::FontId::proportional(13.0 * k),
                tint(0.9),
            );
        } else {
            let long = if step % 3 == 0 { 7.0 } else { 4.0 } * k;
            painter.vline(
                at(turn),
                rect.bottom() - long..=rect.bottom(),
                egui::Stroke::new(1.5, tint(0.7)),
            );
        }
    }
    for m in marks.iter().filter(|m| m.turn.abs() < REACH) {
        let mut alpha = fade(m.turn) * if m.faded { 0.35 } else { 1.0 };
        if m.urgent {
            alpha *= 0.55 + 0.45 * (w.time * 9.0).sin();
        }
        // 점으로 그린 그림이라 물리 픽셀에 맞춘다
        let snap = |v: f32| (v * ppp).round() / ppp;
        let size = 20.0 * k;
        let corner = egui::pos2(
            snap(at(m.turn) - size * 0.5),
            snap(rect.center().y - size * 0.5),
        );
        let place = egui::Rect::from_min_size(corner, egui::Vec2::splat(size));
        draw_mark(&painter, place, m.picture, alpha);
    }
    let corner = egui::pos2(rect.right() + 10.0 * k, rect.center().y);
    ui.painter_at(view).text(
        corner,
        egui::Align2::LEFT_CENTER,
        "[M] 지도",
        egui::FontId::proportional(12.0 * k),
        egui::Color32::from_white_alpha(235),
    );
}

/// 나침반·지도의 표시 하나 — 그림이 없는 것(이벤트·길잡이)은 도형으로.
fn draw_mark(painter: &egui::Painter, at: egui::Rect, name: &str, alpha: f32) {
    let a = (alpha.clamp(0.0, 1.0) * 255.0) as u8;
    if paint_picture(painter, at, name, alpha) {
        return;
    }
    let (c, r) = (at.center(), at.width() * 0.42);
    let edge = egui::Stroke::new(1.5, egui::Color32::from_black_alpha(a));
    if name == crate::field::EVENT {
        let fill = egui::Color32::from_rgba_unmultiplied(255, 150, 40, a);
        painter.circle(c, r, fill, edge);
        painter.text(
            c,
            egui::Align2::CENTER_CENTER,
            "!",
            egui::FontId::proportional(r * 1.8),
            egui::Color32::from_black_alpha(a),
        );
    } else if name == crate::field::DUNGEON {
        // 문 모양
        let door = egui::Rect::from_center_size(c, egui::vec2(r * 1.3, r * 1.9));
        let fill = egui::Color32::from_rgba_unmultiplied(190, 120, 255, a);
        painter.rect_filled(door.expand(1.5), 2.0, egui::Color32::from_black_alpha(a));
        painter.rect_filled(door, 1.0, fill);
        let inner = door
            .shrink2(egui::vec2(r * 0.3, r * 0.35))
            .translate(egui::vec2(0.0, r * 0.35));
        painter.rect_filled(inner, 0.0, egui::Color32::from_black_alpha(a));
    } else {
        let tips = [(0.0, -r), (r * 0.75, 0.0), (0.0, r), (-r * 0.75, 0.0)];
        let tips = tips.map(|(x, y)| c + egui::vec2(x, y)).to_vec();
        let fill = egui::Color32::from_rgba_unmultiplied(110, 235, 255, a);
        painter.add(egui::Shape::convex_polygon(tips, fill, edge));
    }
}

/// 전체 지도 — 땅 그림, 표시와 거점 이름, 플레이어.
fn draw_map(
    ui: &egui::Ui,
    view: egui::Rect,
    at: [f32; 4],
    marks: &[Mark],
    art: egui::TextureId,
    w: &World,
) {
    let Some(half) = w.place.half else { return };
    let ppp = ui.ctx().pixels_per_point();
    let [x, y, wide, tall] = at.map(|v| v / ppp);
    let rect = egui::Rect::from_min_size(view.min + egui::vec2(x, y), egui::vec2(wide, tall));
    let painter = ui.painter_at(rect.intersect(view));
    let whole = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
    painter.image(art, rect, whole, egui::Color32::WHITE);
    let spot = |p: Vec3| {
        let uv = crate::progress::on_map(half, p.truncate());
        rect.min + egui::vec2(uv.x * wide, uv.y * tall)
    };
    let k = wide / 600.0;
    for m in marks {
        let c = spot(m.pos);
        let place = egui::Rect::from_center_size(c, egui::Vec2::splat(22.0 * k));
        let blink = if m.urgent {
            0.55 + 0.45 * (w.time * 9.0).sin()
        } else {
            1.0
        };
        // 밝은 땅에서도 보이게 바탕을 깐다
        painter.circle_filled(c, 14.0 * k, egui::Color32::from_black_alpha(120));
        draw_mark(
            &painter,
            place,
            m.picture,
            if m.faded { 0.45 } else { blink },
        );
        if matches!(
            m.picture,
            "cmp_camp" | "cmp_boss" | crate::field::EVENT | crate::field::DUNGEON
        ) {
            let font = egui::FontId::proportional(12.5 * k);
            let under = c + egui::vec2(0.0, 15.0 * k);
            let tint = if m.faded { 150 } else { 245 };
            for (dx, dy) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
                painter.text(
                    under + egui::vec2(dx, dy),
                    egui::Align2::CENTER_TOP,
                    &m.name,
                    font.clone(),
                    egui::Color32::from_black_alpha(200),
                );
            }
            painter.text(
                under,
                egui::Align2::CENTER_TOP,
                &m.name,
                font,
                egui::Color32::from_gray(tint),
            );
        }
    }
    // 플레이어 — 보는 쪽을 가리키는 화살
    let c = spot(w.player.pos);
    let (s, co) = w.player.yaw.sin_cos();
    let turn = |f: f32, l: f32| c + egui::vec2(f * co - l * s, -(f * s + l * co)) * k;
    let tips = vec![
        turn(13.0, 0.0),
        turn(-8.0, 8.0),
        turn(-4.0, 0.0),
        turn(-8.0, -8.0),
    ];
    painter.add(egui::Shape::Path(egui::epaint::PathShape {
        points: tips,
        closed: true,
        fill: egui::Color32::from_rgb(255, 240, 120),
        stroke: egui::Stroke::new(2.0, egui::Color32::BLACK).into(),
    }));
}

/// 이름의 그림이 있으면 `at` 에 그리고 `true`.
fn paint_picture(painter: &egui::Painter, at: egui::Rect, name: &str, alpha: f32) -> bool {
    let Some(art) = small_picture(painter.ctx(), name) else {
        return false;
    };
    let whole = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
    let tint = egui::Color32::from_white_alpha((alpha.clamp(0.0, 1.0) * 255.0) as u8);
    painter.image(art.id(), at, whole, tint);
    true
}

/// 게임 UI 의 그림을 egui 에 한 번만 올린다.
fn small_picture(ctx: &egui::Context, name: &str) -> Option<egui::TextureHandle> {
    if !game_ui::has_image(name) {
        return None;
    }
    // 화면을 다시 읽으면(F6) 그림도 새로 올린다
    let id = egui::Id::new(("game_picture", name, game_ui::pictures_read()));
    if let Some(art) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(art);
    }
    let img = nexus_assets::Image::decode_png(&game_ui::picture_bytes(name)?).ok()?;
    let size = [img.width() as usize, img.height() as usize];
    let pixels = egui::ColorImage::from_rgba_unmultiplied(size, img.pixels());
    let art = ctx.load_texture(name, pixels, egui::TextureOptions::NEAREST);
    ctx.data_mut(|d| d.insert_temp(id, art.clone()));
    Some(art)
}

/// 보스전 표 — 없으면 모든 보스가 보통 적처럼 싸운다.
fn boss_table(project: &std::path::Path) -> Result<BossTable, String> {
    const TABLE: &str = "tables/bosses.json";
    match std::fs::read_to_string(project.join(TABLE)) {
        Ok(text) => BossTable::read(&text).map_err(|e| format!("{TABLE}: {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BossTable::default()),
        Err(e) => Err(format!("{TABLE}: {e}")),
    }
}

fn overlay(ui: &egui::Ui, rect: egui::Rect, v: &UiView<'_>) {
    let painter = ui.painter_at(rect);
    let (Some(w), Some(p)) = (v.world, v.project) else {
        return;
    };
    let text = egui::Color32::from_gray(240);
    let shadow = egui::Color32::from_black_alpha(160);
    let label = |pos: egui::Pos2, align: egui::Align2, s: &str, size: f32, color: egui::Color32| {
        let font = egui::FontId::proportional(size);
        // 네 귀퉁이 그림자 — 흰 총 위에서도 읽힌다
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            painter.text(pos + egui::vec2(x, y), align, s, font.clone(), shadow);
        }
        painter.text(pos, align, s, font, color);
    };

    // UI 픽셀 → egui 포인트
    let px = v.hud.unwrap_or(0.0) / ui.ctx().pixels_per_point();
    // 성능 표시 (F3) — 오른쪽 위 (전투 화면에서는 크레딧·FPS 판 아래)
    if let Some(lines) = &v.perf {
        label(
            rect.right_top() + egui::vec2(-10.0, 10.0 + 66.0 * px),
            egui::Align2::RIGHT_TOP,
            &lines.join("\n"),
            13.0,
            egui::Color32::from_rgb(170, 240, 170),
        );
    }

    if v.loading {
        painter.rect_filled(rect, 0.0, egui::Color32::from_rgb(16, 18, 24));
        label(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            &format!("{} — 들어가는 중…", v.level.map_or("", |l| l.name.as_str())),
            24.0 * px.max(1.0),
            text,
        );
        return;
    }
    if v.mode == Mode::Observe {
        let mut hint = String::from(
            "관찰 — 오른쪽 버튼 끌기: 둘러보기 · WASD/QE 이동 · Shift 빠르게 · F5 플레이",
        );
        if v.baking {
            hint.push_str("\n라이팅 굽는 중…");
        }
        label(
            rect.left_top() + egui::vec2(10.0, 10.0),
            egui::Align2::LEFT_TOP,
            &hint,
            14.0,
            text,
        );
        let card = match v.level {
            Some(l) => format!("{}\n목표: {}", l.name, w.goal.text),
            None => format!(
                "{}\n{}\n목표: {}",
                p.spec.title, p.spec.description, p.spec.goal.text
            ),
        };
        label(
            rect.left_bottom() + egui::vec2(10.0, -10.0),
            egui::Align2::LEFT_BOTTOM,
            &card,
            15.0,
            text,
        );
        return;
    }

    // 맞은 방향 — 조준경을 보는 중에도 보인다
    if v.threats {
        draw_threats(&painter, rect, w);
        draw_signals(&painter, rect, w, &v.view_proj);
    }
    if let Some(left) = w.last_stand() {
        label(
            rect.center() + egui::vec2(0.0, 70.0 * px.max(1.0)),
            egui::Align2::CENTER_CENTER,
            &format!("불굴의 의지 — 처치하면 살아난다  {left:.1}"),
            20.0 * px.max(1.0),
            egui::Color32::from_rgb(255, 170, 70),
        );
    }

    if let Some((at, marks, art)) = &v.map {
        draw_map(ui, rect, *at, marks, *art, w);
    }

    // ── 플레이 — 전투 화면이 맨 위일 때만 ──
    if v.hud.is_none() {
        return;
    }
    if let Some((strip, marks)) = &v.compass {
        draw_compass(ui, rect, *strip, marks, w);
        // 나침반이 있는 곳에는 목표 칸이 없다 — 던전의 진행은 그 아래에 한 줄로
        if w.dungeon.is_some() {
            let [x, y, wide, tall] = strip.map(|v| v / ui.ctx().pixels_per_point());
            let k = tall / 30.0;
            let at = rect.min + egui::vec2(x + wide * 0.5, y + tall + 36.0 * k);
            let font = egui::FontId::proportional(14.0 * k);
            let white = egui::Color32::from_gray(245);
            let line = (ui.painter()).layout_no_wrap(w.goal.text.clone(), font, white);
            let room =
                egui::Rect::from_center_size(at, line.size()).expand2(egui::vec2(10.0, 4.0) * k);
            let back = egui::Color32::from_black_alpha(150);
            ui.painter().rect_filled(room, 3.0, back);
            let corner = at - line.size() * 0.5;
            ui.painter().galley(corner, line, white);
        }
    }
    let c = rect.center();
    let hint = |line: &str| {
        let at = c + egui::vec2(0.0, 90.0) * px;
        let font = egui::FontId::proportional(18.0 * px);
        let size = painter.layout_no_wrap(line.to_owned(), font, text).size();
        let back = egui::Rect::from_center_size(at, size + egui::vec2(28.0, 14.0) * px);
        painter.rect_filled(back, 5.0, egui::Color32::from_black_alpha(190));
        painter.rect_filled(
            egui::Rect::from_min_size(back.min, egui::vec2(4.0 * px, back.height())),
            0.0,
            egui::Color32::from_rgb(255, 204, 36),
        );
        label(at, egui::Align2::CENTER_CENTER, line, 18.0 * px, text);
    };
    // 누를 수 있는 것 — 모듈 자리는 전투 화면이 안내한다
    if let Some(i) = w.nearby().filter(|i| !i.event.starts_with(nest::PAD_EVENT)) {
        hint(&format!("F   {}", i.label));
    } else if w.remote_marks().iter().any(|m| m.1) {
        hint("X   기폭");
    } else if let Some(q) = w.recallable().filter(|_| w.pickup().is_none()) {
        hint(&format!("F   {} 거두기", q.name));
    }
    // 벽에 붙어 있으면 다음에 할 수 있는 것
    if w.player.parkour.hold.is_some() {
        label(
            c + egui::vec2(0.0, 60.0) * px,
            egui::Align2::CENTER_CENTER,
            "Space  벽 차기",
            15.0 * px,
            egui::Color32::from_rgb(170, 210, 240),
        );
    }
    if w.player.parkour.hang.is_some() {
        label(
            c + egui::vec2(0.0, 60.0) * px,
            egui::Align2::CENTER_CENTER,
            "W  올라서기    A · D  옆으로    C  놓기",
            15.0 * px,
            egui::Color32::from_rgb(170, 210, 240),
        );
    }
    // 그래플 — 사거리 안에 걸 곳이 있으면 조준점 둘레에 고리
    if w.grapple_target().is_some() {
        painter.circle_stroke(
            c,
            30.0 * px,
            egui::Stroke::new(1.5, egui::Color32::from_rgb(120, 220, 255)),
        );
    }
    // 부품이 와 있는 칸은 게임 UI 가 그린다 (`slots.rs`)
    // 칸의 그림이 있으면 글자 앞에 놓고 그만큼 비킨다
    let slot_art = |back: egui::Rect, names: &[&str], ready: bool| {
        let side = back.height();
        let at = egui::Rect::from_min_size(back.min, egui::Vec2::splat(side));
        let name = crate::slots::art(names);
        if name != "blank" && paint_picture(&painter, at, name, if ready { 1.0 } else { 0.45 }) {
            side
        } else {
            0.0
        }
    };
    if let Some(t) = w.tool().filter(|_| !w.place.peaceful && !v.slots.tool) {
        // 도구 — 액티브 칸 위에. 쓰는 만큼의 잡동사니가 없으면 흐리다
        let size = egui::vec2(220.0, 30.0) * px;
        let min = rect.left_bottom() + egui::vec2(20.0, -340.0) * px;
        let back = egui::Rect::from_min_size(min, size);
        let gold = egui::Color32::from_rgb(255, 204, 36);
        let grey = egui::Color32::from_gray(150);
        let ready = t.wait <= 0.0 && t.junk >= t.cost;
        painter.rect_filled(back, 4.0 * px, egui::Color32::from_black_alpha(170));
        painter.rect_filled(
            egui::Rect::from_min_size(
                back.left_bottom() - egui::vec2(0.0, 3.0 * px),
                egui::vec2(size.x * (1.0 - t.wait_ratio), 3.0 * px),
            ),
            0.0,
            if ready { gold } else { grey },
        );
        let name = t.mode.map_or(t.name.clone(), str::to_owned);
        let placed = t
            .placed
            .map_or_else(String::new, |n| format!("  {n}/{MOST}"));
        let icons = [format!("mode_{}", t.mode_id), format!("tool_{}", t.id)];
        let aside = slot_art(back, &icons.each_ref().map(String::as_str), ready);
        label(
            back.left_center() + egui::vec2(8.0, -1.0) * px + egui::vec2(aside, 0.0),
            egui::Align2::LEFT_CENTER,
            &format!("X  {name}{placed}"),
            14.0 * px,
            if ready { text } else { grey },
        );
        let side = if t.wait > 0.0 {
            format!("{:.0}", t.wait.ceil())
        } else if t.cost > 0 {
            format!("-{}", t.cost)
        } else {
            String::new()
        };
        label(
            back.right_center() + egui::vec2(-8.0, -1.0) * px,
            egui::Align2::RIGHT_CENTER,
            &side,
            14.0 * px,
            gold,
        );
        let next = t
            .next
            .map_or_else(String::new, |n| format!("   길게 X  {n}"));
        let mut at = back.right_center() + egui::vec2(10.0, 0.0) * px;
        let place = egui::Rect::from_center_size(
            at + egui::vec2(9.0, 0.0) * px,
            egui::Vec2::splat(18.0 * px),
        );
        if paint_picture(&painter, place, "res_junk", 1.0) {
            at.x += 22.0 * px;
        }
        label(
            at,
            egui::Align2::LEFT_CENTER,
            &format!("잡동사니 {}/{}{next}", t.junk, t.junk_most),
            12.0 * px,
            text,
        );
    }
    if w.tool().is_none() && w.junk_most() > 0 && !w.place.peaceful {
        let at = rect.left_bottom() + egui::vec2(28.0, -325.0) * px;
        let line = format!("잡동사니 {}/{}", w.junk(), w.junk_most());
        label(at, egui::Align2::LEFT_CENTER, &line, 12.0 * px, text);
    }
    // 「칼바람」 — 가장자리에서 안으로 뻗는 바람 줄
    // 그림(fx_dash)이 있으면 그쪽이 대신한다
    let rush = w.rush_wind();
    if rush > 0.0 && !v.dash_art {
        let (c, r) = (rect.center(), rect.size().length() * 0.5);
        let color = egui::Color32::from_rgba_unmultiplied(225, 40, 45, (rush * 170.0) as u8);
        for n in 0..18 {
            let a = n as f32 * std::f32::consts::TAU / 18.0 + (n as f32 * 1.7).sin() * 0.12;
            let dir = egui::vec2(a.cos(), a.sin());
            let near = r * (0.55 + 0.12 * (n as f32 * 2.3).sin());
            let stroke = egui::Stroke::new((2.0 + (n % 3) as f32 * 1.5) * px.max(0.5), color);
            painter.line_segment([c + dir * near, c + dir * r], stroke);
        }
    }
    let bonus = w.bonus_shield();
    if bonus > 0.0 && !w.place.peaceful {
        // 액티브 칸 바로 위 왼쪽
        label(
            rect.left_bottom() + egui::vec2(22.0, -288.0) * px,
            egui::Align2::LEFT_BOTTOM,
            &format!("보너스 실드 {bonus:.0}"),
            13.0 * px,
            egui::Color32::from_rgb(120, 220, 255),
        );
    }
    if let Some((now, next)) = w.skills().filter(|_| !w.place.peaceful && !v.slots.skill) {
        // 액티브 — 비서가 하는 일(아래 236) 위에. 고른 것은 크게, 다음 것은 작게
        let size = egui::vec2(220.0, 36.0) * px;
        let min = rect.left_bottom() + egui::vec2(20.0, -284.0) * px;
        let back = egui::Rect::from_min_size(min, size);
        let gold = egui::Color32::from_rgb(255, 204, 36);
        let grey = egui::Color32::from_gray(150);
        painter.rect_filled(back, 4.0 * px, egui::Color32::from_black_alpha(170));
        let (part, color) = match now.on {
            Some(left) => (left, egui::Color32::from_rgb(255, 140, 50)),
            None => (1.0 - now.wait_ratio, gold),
        };
        painter.rect_filled(
            egui::Rect::from_min_size(
                back.left_bottom() - egui::vec2(0.0, 4.0 * px),
                egui::vec2(size.x * part, 4.0 * px),
            ),
            0.0,
            color,
        );
        let ready = now.wait <= 0.0 || now.on.is_some();
        let aside = slot_art(back, &[&format!("skill_{}", now.art)], ready);
        label(
            back.left_center() + egui::vec2(8.0, -1.0) * px + egui::vec2(aside, 0.0),
            egui::Align2::LEFT_CENTER,
            &format!("Q  {}", now.name),
            15.0 * px,
            if ready { text } else { grey },
        );
        if now.wait > 0.0 && now.on.is_none() {
            label(
                back.right_center() + egui::vec2(-8.0, -1.0) * px,
                egui::Align2::RIGHT_CENTER,
                &format!("{:.0}", now.wait.ceil()),
                15.0 * px,
                gold,
            );
        }
        if let Some(next) = next {
            let wait = if next.wait > 0.0 {
                format!("  {:.0}", next.wait.ceil())
            } else {
                String::new()
            };
            label(
                back.right_center() + egui::vec2(10.0, 0.0) * px,
                egui::Align2::LEFT_CENTER,
                &format!("V  {}{wait}", next.name),
                12.0 * px,
                if next.wait > 0.0 { grey } else { text },
            );
        }
    }
    // 이동 능력 — 체력 판(왼쪽 18, 아래 22, 높이 102) 위: 회피 준비, 공중 점프, 그래플, 호버 연료.
    // 3인칭 대기실에서는 쓰지 않으니 감춘다
    if !w.third_person() {
        let base = rect.left_bottom() + egui::vec2(20.0, -(22.0 + 102.0)) * px;
        let m = &w.player.moves;
        let mut parts = Vec::new();
        if m.dodge_distance > 0.0 {
            let (ready, most) = w.dodges();
            parts.push(if most > 1 {
                format!("회피 {ready}")
            } else if w.player.dodge_cooldown <= 0.0 {
                String::from("회피 ●")
            } else {
                format!("회피 {:.1}", w.player.dodge_cooldown)
            });
        }
        if m.air_jumps > 0 {
            let left = if w.player.on_ground {
                m.air_jumps
            } else {
                w.player.air_jumps
            };
            parts.push(format!("공중 점프 {left}"));
        }
        if m.grapple_range > 0.0 && !w.place.peaceful {
            parts.push(String::from(if w.player.grapple.is_some() {
                "그래플 ◆"
            } else {
                "그래플 E"
            }));
        }
        // 다음 공격에 실리는 것 — 조준점 아래
        let mut next = Vec::new();
        if let Some(k) = w.stored_steps() {
            next.push(if k >= 0.999 {
                String::from("발걸음 ●")
            } else {
                format!("발걸음 {:.0}%", k * 100.0)
            });
        }
        if let Some((element, n)) = w.bonus_shots() {
            next.push(format!("{} 탄 {n}", element.label()));
        }
        if !next.is_empty() && !w.place.peaceful && !v.slots.next {
            label(
                rect.center() + egui::vec2(0.0, 60.0) * px,
                egui::Align2::CENTER_CENTER,
                &next.join("   "),
                13.0 * px,
                egui::Color32::from_rgb(170, 210, 240),
            );
        }
        if !parts.is_empty() {
            label(
                base + egui::vec2(0.0, -16.0),
                egui::Align2::LEFT_BOTTOM,
                &parts.join("   "),
                14.0,
                egui::Color32::from_rgb(170, 210, 240),
            );
        }
        if m.hover_seconds > 0.0 && w.player.hover_fuel < m.hover_seconds - 1e-3 {
            let f = (w.player.hover_fuel / m.hover_seconds).clamp(0.0, 1.0);
            let bar =
                egui::Rect::from_min_size(base + egui::vec2(0.0, -12.0), egui::vec2(220.0, 5.0));
            painter.rect_filled(bar, 2.0, egui::Color32::from_black_alpha(150));
            painter.rect_filled(
                egui::Rect::from_min_size(bar.min, egui::vec2(bar.width() * f, bar.height())),
                2.0,
                egui::Color32::from_rgb(120, 220, 255),
            );
        }
    }
}

fn install_korean_font(ctx: &egui::Context) -> String {
    let Some((path, bytes)) = game_ui::korean_font(&[]) else {
        return String::from(
            "한글 폰트를 찾지 못함 — 한글이 네모로 표시됩니다 (HT_UI_FONT 로 지정 가능)",
        );
    };
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "korean".to_owned(),
        Arc::new(egui::FontData::from_owned(bytes)),
    );
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .push("korean".to_owned());
    }
    ctx.set_fonts(fonts);
    format!("한글 폰트 — {}", path.display())
}

fn save_png(path: &Path, capture: &nexus_render::Capture) -> std::io::Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut encoder = png::Encoder::new(file, capture.width, capture.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(std::io::Error::other)?;
    writer
        .write_image_data(&capture.rgba)
        .map_err(std::io::Error::other)
}

/// 한 프레임을 그린다 — 건너뛴 프레임이면 UI 텍스처 변경분을 남겨 둔다.
fn draw(
    renderer: &mut WgpuRenderer,
    commands: &[RenderCommand],
    joints: &[nexus_core::Mat4],
    ui: &mut Option<UiFrame>,
) -> Result<(), RenderError> {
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

impl App for HyperApp {
    fn init(&mut self, target: &WindowTarget) -> Result<(), String> {
        let (width, height) = target.size();
        let mut renderer =
            WgpuRenderer::new(target.clone(), width, height).map_err(|e| e.to_string())?;
        let info = renderer.device_info();
        println!(
            "렌더러 — {} | {:?} | {width}x{height}",
            info.name, info.backend
        );
        let (vertices, indices) = render::cube_geometry();
        let mut load = |label: &str, glow: bool| {
            let parts = render::cube_parts(glow);
            renderer.load_mesh(&render::cube_desc(label, &vertices, &indices, &parts))
        };
        let lit = load("cube", false).map_err(|e| e.to_string())?;
        let glow = load("cube-glow", true).map_err(|e| e.to_string())?;
        // 블롭 그림자 — 둥근 알파 그림 + 납작한 판
        const SHADOW_PX: u32 = 128;
        let shadow_rgba = render::shadow_texture(SHADOW_PX);
        let shadow_tex = renderer
            .load_texture(&nexus_render::TextureDesc {
                label: "blob-shadow",
                width: SHADOW_PX,
                height: SHADOW_PX,
                rgba: &shadow_rgba,
            })
            .map_err(|e| e.to_string())?;
        let (sv, si) = render::shadow_geometry();
        let shadow = renderer
            .load_mesh(&render::cube_desc(
                "blob-shadow",
                &sv,
                &si,
                &[render::shadow_part(shadow_tex)],
            ))
            .map_err(|e| e.to_string())?;
        let (bv, bi) = render::ball_geometry();
        let mut load_ball = |label: &str, glow: bool| {
            let parts = [render::ball_part(bi.len() as u32, glow)];
            renderer
                .load_mesh(&render::cube_desc(label, &bv, &bi, &parts))
                .map_err(|e| e.to_string())
        };
        let ball = load_ball("ball", false)?;
        let ball_glow = load_ball("ball-glow", true)?;
        // 입자의 모난 조각 — 면 밝기를 나누지 않아 재질이 하나다
        let mut load_bit = |label: &str, glow: bool| {
            let parts = [render::ball_part(indices.len() as u32, glow)];
            renderer
                .load_mesh(&render::cube_desc(label, &vertices, &indices, &parts))
                .map_err(|e| e.to_string())
        };
        let chip = load_bit("chip", false)?;
        let spark = load_bit("spark", true)?;
        self.meshes = Some(Meshes {
            lit,
            glow,
            shadow,
            ball,
            ball_glow,
            chip,
            spark,
        });

        // 품질 — 내장 그래픽이면 낮음 (HT_QUALITY 로 덮어쓴다)
        let info = renderer.device_info();
        self.adapter = format!(
            "{} · {:?}{}",
            info.name,
            info.backend,
            if info.is_integrated { " · 내장" } else { "" }
        );
        self.quality = Quality::detect(
            info.is_integrated,
            std::env::var("HT_QUALITY").ok().as_deref(),
        );
        self.dynres = DynamicResolution::new(self.quality);
        self.particles.set_quality(self.quality);
        self.dynres.enabled = std::env::var("HT_DYNRES").map_or(true, |v| v != "0");
        renderer.set_render_scale(self.dynres.scale());
        // HT_SCALE=0.5 — 렌더 배율을 고정한다 (동적 해상도 끔, 확인용)
        if let Some(scale) = std::env::var("HT_SCALE")
            .ok()
            .and_then(|v| v.parse::<f32>().ok())
        {
            self.dynres.enabled = false;
            renderer.set_render_scale(scale);
        }
        self.show_perf = std::env::var_os("HT_PERF").is_some();
        self.style_on = std::env::var("HT_STYLE").map_or(true, |v| v != "0");
        self.texture_off = std::env::var("HT_TEXTURE").is_ok_and(|v| v == "0");
        if let Some(path) = std::env::var_os("HT_PERF_LOG") {
            match std::fs::File::create(&path) {
                Ok(mut file) => {
                    let _ = file.write_all(perf::CSV_HEADER.as_bytes());
                    self.perf_log = Some(file);
                }
                Err(e) => eprintln!("성능 로그를 만들지 못함 — {e}"),
            }
        }
        println!("품질 {} — {}", self.quality.label(), self.adapter);

        let ctx = egui::Context::default();
        println!("{}", install_korean_font(&ctx));
        let state = egui_winit::State::new(
            ctx.clone(),
            egui::ViewportId::ROOT,
            target,
            Some(target.scale_factor() as f32),
            None,
            Some(renderer.max_texture_side()),
        );
        self.ui = Some(Ui { ctx, state });
        self.renderer = Some(renderer);
        self.target = Some(target.clone());
        let muted = self.shot.is_some()
            || std::env::var("HT_MUTE").is_ok_and(|v| v != "0" && !v.is_empty());
        self.sound = SoundBank::open(muted, self.settings.volumes());
        if let Some(p) = &self.project {
            self.sound.set_project(Some(p.dir.clone()));
        }
        self.viewport = [0, 0, width, height];
        if let Some(p) = &self.project {
            target.set_title(&format!("HyperTrigger — {}", p.name));
        }
        if self.settings_saved
            && let Some(note) = self.settings.apply_window(target)
        {
            self.notify(note, true);
        }
        // 프로젝트는 창보다 먼저 열려 기본 품질로 굽기 시작했을 수 있다 — 고른 품질로 다시 맞춘다
        self.ensure_bake();
        Ok(())
    }

    fn window_event(&mut self, target: &WindowTarget, event: &WindowEvent) -> bool {
        // 플레이 중(커서 잠금)에는 egui 에 마우스를 주지 않는다 — 클릭이 전부 사격이다.
        if self.cursor_locked
            && matches!(
                event,
                WindowEvent::MouseInput { .. } | WindowEvent::CursorMoved { .. }
            )
        {
            return false;
        }
        let consumed = self.ui.as_mut().is_some_and(|ui| {
            let consumed = ui.state.on_window_event(target.window(), event).consumed;
            match event {
                WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. }
                    if self.project.is_some() =>
                {
                    editor_takes_pointer(&ui.ctx, self.pointer.pos, self.viewport)
                }
                _ => consumed,
            }
        });
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                self.pointer.pos = Some(Vec2::new(position.x as f32, position.y as f32));
            }
            WindowEvent::CursorLeft { .. } => self.pointer.pos = None,
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                // 메뉴·패널이 가져간 누름은 게임 UI 에 넘기지 않는다 (뗌은 늘 넘긴다)
                if state.is_pressed() {
                    if !consumed {
                        self.pointer.down = true;
                        self.pointer.pressed = true;
                    }
                } else {
                    self.pointer.down = false;
                    self.pointer.released = true;
                }
            }
            _ => {}
        }
        consumed
    }

    fn fixed_update(&mut self, dt: Duration, input: &Input) {
        if self.project.is_none() {
            return;
        }
        let dt = dt.as_secs_f32();
        let typing = self.typing;
        let key = |k| !typing && input.key_held(k);
        let pressed = |k| !typing && input.key_pressed(k);

        if pressed(KeyCode::F3) {
            self.show_perf = !self.show_perf;
        }
        if pressed(KeyCode::F5) {
            if key(KeyCode::ShiftLeft) || key(KeyCode::ShiftRight) {
                self.play_now();
            } else {
                self.toggle_play();
            }
        }
        if pressed(KeyCode::F6) {
            self.reload_ui();
        }
        match self.mode {
            Some(Mode::Play) => {
                if pressed(KeyCode::Escape) {
                    self.escape();
                    return;
                }
                // R — 게임이 끝났으면 처음부터, 진행 중이면 재장전
                let over = self
                    .world
                    .as_ref()
                    .is_some_and(|w| w.state != crate::sim::State::Playing);
                if over && pressed(KeyCode::KeyR) {
                    self.play_now();
                    return;
                }
                if self.paused() || self.loading() {
                    return;
                }
                if pressed(KeyCode::KeyF)
                    && self.game_ui.as_ref().and_then(GameUi::top) == Some("hud")
                {
                    self.interact();
                    return;
                }
                if pressed(KeyCode::KeyG)
                    && self.game_ui.as_ref().and_then(GameUi::top) == Some("hud")
                {
                    self.pick_up(true);
                }
                // H · J — 소모품
                if self.game_ui.as_ref().and_then(GameUi::top) == Some("hud") {
                    for (n, k) in [KeyCode::KeyH, KeyCode::KeyJ].into_iter().enumerate() {
                        if pressed(k) {
                            self.use_item(n);
                        }
                    }
                }
                // I — 보관함 (게임은 멈추지 않는다)
                if pressed(KeyCode::KeyI) && self.arsenal.is_some() {
                    match self.game_ui.as_ref().and_then(GameUi::top) {
                        Some("hud") => self.open_screen("inventory"),
                        Some("inventory") => self.close_screen(),
                        _ => {}
                    }
                }
                // M — 전체 지도
                if pressed(KeyCode::KeyM) {
                    self.toggle_map();
                }
                // K — 특성
                if pressed(KeyCode::KeyK)
                    && self
                        .world
                        .as_ref()
                        .and_then(|w| w.loot.as_ref())
                        .is_some_and(|t| !t.traits.is_empty())
                {
                    match self.game_ui.as_ref().and_then(GameUi::top) {
                        Some("hud") => self.open_screen("traits"),
                        Some("traits") => self.close_screen(),
                        _ => {}
                    }
                }
                let axis = |pos, neg| f32::from(u8::from(key(pos))) - f32::from(u8::from(key(neg)));
                let (mx, my) = input.mouse_motion();
                let look = if self.cursor_locked && !std::mem::take(&mut self.drop_look) {
                    Vec2::new(mx, my)
                } else {
                    Vec2::ZERO
                };
                let digits = [
                    KeyCode::Digit1,
                    KeyCode::Digit2,
                    KeyCode::Digit3,
                    KeyCode::Digit4,
                    KeyCode::Digit5,
                    KeyCode::Digit6,
                    KeyCode::Digit7,
                    KeyCode::Digit8,
                    KeyCode::Digit9,
                ];
                if let Some(w) = self.world.as_mut()
                    && std::mem::take(&mut self.auto_loot)
                    && let Some(table) = w.loot.clone()
                {
                    let mut seed = 11;
                    let mut rand = || crate::sim::next_f32(&mut seed);
                    let item = table.roll(Rarity::Legendary, &mut rand);
                    let ahead = w.player.forward().with_z(0.0) * 2.4;
                    w.add_drop(item, w.player.pos + ahead);
                }
                // 확인용 소모품은 땅에 내려선 다음에
                if self.world.as_ref().is_some_and(|w| w.time > 0.5)
                    && let Some(n) = self.auto_item.take()
                {
                    self.use_item(n);
                }
                if let Some(w) = self.world.as_mut().filter(|w| w.time > 0.5)
                    && let Some(n) = self.auto_skill.take()
                {
                    w.use_slot(n);
                }
                if let Some(w) = self.world.as_mut().filter(|w| w.time > 0.5)
                    && let Some(n) = self.auto_tool.take()
                {
                    w.use_tool_slot(n);
                }
                let grapple_once = std::mem::take(&mut self.auto_grapple);
                let cycled = match (self.weapon_cycle.len(), &self.world) {
                    (0 | 1, _) | (_, None) => None,
                    (n, Some(w)) => Some(self.weapon_cycle[(w.time / 1.5) as usize % n])
                        .filter(|&i| i != w.player.weapon),
                };
                let played = self.world.as_ref().map_or(0.0, |w| w.time);
                let controls = Controls {
                    walk: Vec2::new(
                        if self.auto_sprint {
                            1.0
                        } else {
                            axis(KeyCode::KeyW, KeyCode::KeyS)
                        },
                        axis(KeyCode::KeyA, KeyCode::KeyD),
                    ),
                    jump: key(KeyCode::Space)
                        || (self.auto_jump && (!self.auto_tap || (0.8..0.95).contains(&played))),
                    jump_pressed: pressed(KeyCode::Space),
                    sprint: key(KeyCode::ShiftLeft) || key(KeyCode::ShiftRight) || self.auto_sprint,
                    crouch: key(KeyCode::KeyC)
                        || (self.auto_crouch && (!self.auto_sprint || played > 1.2)),
                    dodge: pressed(KeyCode::ControlLeft) || std::mem::take(&mut self.auto_dodge),
                    grapple: pressed(KeyCode::KeyE) || grapple_once,
                    fire: (self.cursor_locked && input.button_held(MouseButton::Left))
                        || self.auto_fire,
                    turn: -look
                        * LOOK_SENSITIVITY
                        * self
                            .settings
                            .look_scale(self.world.as_ref().map_or(0.0, |w| w.player.aim)),
                    select: digits
                        .iter()
                        .position(|&d| pressed(d))
                        .or(self.pick_weapon.take())
                        .or(cycled),
                    reload: pressed(KeyCode::KeyR),
                    skill: pressed(KeyCode::KeyQ),
                    pick_skill: key(KeyCode::KeyV),
                    tool: key(KeyCode::KeyX),
                    aim: (self.cursor_locked && input.button_held(MouseButton::Right))
                        || self.auto_aim,
                };
                let (travel, events) = self
                    .world
                    .as_mut()
                    .map(|w| {
                        w.step(dt, &controls);
                        (w.travel.take(), w.take_sounds())
                    })
                    .unwrap_or_default();
                let (eye, yaw) = self
                    .world
                    .as_ref()
                    .map_or((Vec3::ZERO, 0.0), |w| (w.player.eye(), w.player.yaw));
                self.step_particles(dt);
                for ev in &events {
                    self.sound.play_event(ev, eye, yaw);
                }
                self.step_nest(dt);
                self.step_progress(dt);
                self.keep_rank(false);
                self.keep_parts();
                if let Some((map, spawn)) = travel.filter(|(m, _)| self.may_enter(m)) {
                    self.enter_map(&map, &spawn);
                }
            }
            _ => {
                let cam = &mut self.observe_cam;
                if input.button_held(MouseButton::Right) {
                    let (mx, my) = input.mouse_motion();
                    cam.look(mx, my, LOOK_SENSITIVITY);
                }
                let (right, _, fwd) = cam.basis();
                let mut dir = Vec3::ZERO;
                for (k, d) in [
                    (KeyCode::KeyW, fwd),
                    (KeyCode::KeyS, -fwd),
                    (KeyCode::KeyD, right),
                    (KeyCode::KeyA, -right),
                    (KeyCode::KeyE, Vec3::Z),
                    (KeyCode::KeyQ, -Vec3::Z),
                ] {
                    if key(k) {
                        dir += d;
                    }
                }
                let speed = if key(KeyCode::ShiftLeft) {
                    FLY_SPEED * 3.0
                } else {
                    FLY_SPEED
                };
                cam.pos += dir.normalize_or_zero() * speed * dt;
            }
        }
    }

    fn render(&mut self, alpha: f32) {
        let frame_start = Instant::now();
        self.frame += 1;
        self.poll_generator();
        self.poll_bake();
        self.sync_music();
        let Some((mut frame, actions)) = self.run_ui() else {
            return;
        };
        self.apply(actions);
        self.carry.apply_to(&mut frame);

        self.commands.clear();
        // 멈춰 있으면 마지막 상태 그대로 — 보간 계수는 계속 돌아 화면이 떨린다
        let alpha = if self.paused() { 1.0 } else { alpha };
        self.view_cam = self.frame_camera(alpha);
        self.ensure_models();
        self.ensure_fx();
        self.ensure_sky();
        self.joints.clear();
        // 필드 단위로 빌린다 — 아래에서 self.commands 를 고쳐 쓰므로
        let baked = self.baked.iter().find(|b| b.key == self.bake_key);
        if let (Some(world), Some(project), Some(meshes)) =
            (self.world.as_ref(), self.project.as_ref(), self.meshes)
        {
            render::build(
                &render::Frame {
                    world,
                    spec: self.level.as_ref().map_or(&project.spec, |l| &l.spec),
                    camera: &self.view_cam,
                    roll: view_roll(self.mode, &self.world, alpha),
                    playing: self.mode == Some(Mode::Play),
                    alpha,
                    viewport: self.viewport,
                    baked: baked.map(|b| b.mesh),
                    chunks: baked.map_or(&[], |b| &b.chunks),
                    probes: baked.map(|b| &b.probes),
                    live_lights: self.quality.live_lights(),
                    models: &self.models,
                    fx: &self.fx,
                    particles: &self.particles,
                    style: self.style_on,
                    sky: self.sky.as_ref().map(|(m, _)| *m),
                    high: self.quality == Quality::High,
                },
                meshes,
                &mut self.commands,
                &mut self.joints,
            );
        } else {
            self.commands.push(RenderCommand::Clear {
                color: [0.08, 0.09, 0.11, 1.0],
            });
        }

        let since_last = self
            .last_frame
            .map_or(0.0, |at| (frame_start - at).as_secs_f32().min(0.1));
        self.run_game_ui(since_last);

        // CPU 시간 — 명령을 다 만든 데까지 (그리기·수직 동기화 대기는 프레임 간격에 들어간다)
        let cpu_ms = frame_start.elapsed().as_secs_f32() * 1000.0;
        self.capture_if_planned(true);
        let mut ui_frame = Some(frame);
        if let Some(renderer) = self.renderer.as_mut()
            && let Err(e) = draw(renderer, &self.commands, &self.joints, &mut ui_frame)
        {
            eprintln!("프레임 건너뜀 — {e}");
        }
        if let Some(frame) = ui_frame {
            self.carry.stash(frame);
        }
        self.capture_if_planned(false);
        self.record_frame(frame_start, cpu_ms);
    }

    fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        if let Some(r) = self.renderer.as_mut() {
            r.resize(width, height);
        }
    }

    fn should_exit(&self) -> bool {
        self.exit
    }

    fn shutdown(&mut self) {
        self.keep_rank(true);
        if self.project.is_some() && self.generator.busy_since().is_some() {
            println!("생성 중이던 요청은 버림");
        }
    }
}

/// 워프 지원기 옆에 세운다.
fn beside(w: &mut World, pad: &nest::Pad) {
    let at = Vec2::from(pad.pos);
    w.stand_at(at + Vec2::from_angle(pad.yaw_deg.to_radians()) * 2.6, at);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 창·렌더러 없이 샘플 프로젝트를 연 앱 (최근 목록·설정 파일은 건드리지 않는다).
    fn app() -> HyperApp {
        let (project, _) = Project::open(&project::sample().unwrap()).unwrap();
        let settings = Settings::default();
        let (game_ui, _) = GameUi::load(&project.dir, &project.spec, &settings);
        let world = World::from_spec(&project.spec, 1);
        HyperApp {
            world: Some(world),
            game_ui: Some(game_ui),
            project: Some(project),
            settings,
            mode: Some(Mode::Observe),
            ..HyperApp::default()
        }
    }

    fn frontier(map: &str) -> HyperApp {
        let dir = project::sample().unwrap().with_file_name("frontier");
        let (project, _) = Project::open(&dir).unwrap();
        let mut app = HyperApp {
            worlds: WorldSet::open(&project.dir).unwrap(),
            project: Some(project),
            mode: Some(Mode::Observe),
            ..HyperApp::default()
        };
        assert!(app.load_level(map, ""));
        app.rebuild_world();
        app
    }

    /// 새 게임은 고른 무기로 처음부터 — 예전 저장은 옆에 남는다.
    #[test]
    fn a_new_game_resets_everything_but_keeps_the_old_save() {
        let dir = std::env::temp_dir().join(format!("ht_new_game_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("save.json");
        let mut app = frontier("wasteland");
        app.arsenal_path = Some(path.clone());
        app.world.as_mut().unwrap().earn_for_test(150);
        app.arsenal.as_mut().unwrap().materials = 77;
        app.keep_rank(true);
        let before = std::fs::read_to_string(&path).unwrap();
        assert!(before.contains("77"));

        app.handle(Command::StartGame);
        app.open_screen("new_game");
        assert!(app.armory.saved && app.armory.starters == [0, 1, 2]);
        app.handle(Command::PickStarter(7));
        assert_eq!(app.armory.starters, [0, 1, 2], "이미 셋을 골랐다");
        app.handle(Command::PickStarter(0));
        app.handle(Command::BeginGame);
        assert_eq!(app.arsenal.as_ref().unwrap().materials, 77, "하나 모자란다");
        app.handle(Command::PickStarter(7));
        assert_eq!(app.armory.difficulty, 1, "보통이 골라져 있다");
        app.handle(Command::PickDifficulty(2));
        app.handle(Command::PickDifficulty(9));
        app.handle(Command::BeginGame);

        let a = app.arsenal.as_ref().unwrap();
        assert_eq!(a.difficulty, "hard");
        let held: Vec<_> = a.equipped.iter().map(|i| i.base.as_str()).collect();
        assert_eq!(held, ["산탄총", "플라즈마 소총", "저격총"]);
        assert_eq!((a.materials, a.rank.level, a.rank.xp), (0, 1, 0));
        assert_eq!(app.level.as_ref().unwrap().id, "lobby");
        assert_eq!(app.world.as_ref().unwrap().weapons.len(), 3);
        let kept = std::fs::read_to_string(dir.join("save.old1.json")).unwrap();
        assert_eq!(kept, before);
        let table = app.world.as_ref().unwrap().loot.clone().unwrap();
        let saved = Arsenal::load(&path, &table).unwrap().unwrap();
        assert_eq!(&saved, app.arsenal.as_ref().unwrap());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// 보관된 저장과 지금 저장이 자리를 바꾸고, 아무것도 사라지지 않는다.
    #[test]
    fn a_shelved_save_is_resumed_and_the_current_one_is_kept() {
        let dir = std::env::temp_dir().join(format!("ht_load_game_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("save.json");
        let mut app = frontier("wasteland");
        let fuller = project::sample().unwrap().with_file_name("frontier");
        let (spec, settings) = (crate::spec::GameSpec::starter(), Settings::default());
        app.game_ui = Some(GameUi::load(&fuller, &spec, &settings).0);
        app.arsenal_path = Some(path.clone());
        let top = |a: &HyperApp| a.game_ui.as_ref().unwrap().top().map(str::to_owned);
        // 첫 게임 — 재료 77, 어려움
        let a = app.arsenal.as_mut().unwrap();
        a.materials = 77;
        a.difficulty = String::from("hard");
        app.save_arsenal();
        app.handle(Command::LoadGame);
        assert_eq!(
            top(&app).as_deref(),
            Some("hud"),
            "보관된 것이 없으면 바로 잇는다"
        );
        // 새 게임 — 첫 게임이 보관된다
        app.open_screen("new_game");
        app.handle(Command::BeginGame);
        app.arsenal.as_mut().unwrap().materials = 5;
        app.world.as_mut().unwrap().earn_for_test(150);

        app.handle(Command::LoadGame);
        assert_eq!(top(&app).as_deref(), Some("saves"));
        assert!(app.armory.saves.picked().unwrap().now);
        app.handle(Command::PickSave(1));
        app.handle(Command::ResumeSave);
        let a = app.arsenal.as_ref().unwrap();
        assert_eq!((a.materials, a.difficulty.as_str()), (77, "hard"));
        assert_eq!(app.level.as_ref().unwrap().id, "lobby");
        assert_eq!(top(&app).as_deref(), Some("hud"));
        // 방금까지의 게임도 얻은 경험치까지 남아 있고, 되돌아갈 수 있다
        app.handle(Command::LoadGame);
        app.handle(Command::PickSave(1));
        app.handle(Command::ResumeSave);
        let a = app.arsenal.as_ref().unwrap();
        assert!(a.materials == 5 && (a.rank.level, a.rank.xp) != (1, 0));
        assert_eq!(crate::saves::list(&path).len(), 2);

        // 그 사이 파일이 깨졌으면 지금 게임을 그대로 둔다
        app.handle(Command::LoadGame);
        app.handle(Command::PickSave(1));
        let old = app.armory.saves.picked().unwrap().path.clone();
        std::fs::write(&old, "깨짐").unwrap();
        app.handle(Command::ResumeSave);
        assert_eq!(app.arsenal.as_ref().unwrap().materials, 5);
        assert!(path.is_file() && old.is_file());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// 난이도는 저장을 따라 맵을 옮겨도 이어지고, 난이도가 없던 예전 저장은 보통이다.
    #[test]
    fn the_saved_difficulty_hardens_every_map() {
        let first = |difficulty: &str| {
            let mut app = frontier("lobby");
            app.arsenal.as_mut().unwrap().difficulty = difficulty.to_owned();
            app.enter_map("wasteland", "");
            app.world.as_ref().unwrap().enemies[0].max_health() as f32
        };
        let normal = first("normal");
        assert_eq!(first(""), normal);
        let hard = first("hard");
        assert!((hard / normal - 1.4).abs() < 0.02);
        assert!((first("easy") / normal - 0.75).abs() < 0.02);
    }

    /// 지휘 요새를 제압하면 황무지가 해방되고, 그 자리에서 이벤트와 습격이 바뀐다. 맵을 옮겨도 남는다.
    #[test]
    fn taking_the_fortress_frees_the_wasteland_and_changes_what_comes() {
        let mut app = frontier("wasteland");
        let missions = &app.level.as_ref().unwrap().place.missions;
        assert_eq!(crate::progress::check(missions), Vec::<String>::new());
        let events = |a: &HyperApp| -> Vec<String> {
            let p = &a.world.as_ref().unwrap().place;
            let plan = p.incidents.as_ref().unwrap();
            plan.events.iter().map(|e| e.name.clone()).collect()
        };
        let waves = |a: &HyperApp| {
            let r = a.world.as_ref().unwrap().place.raids.clone();
            r.unwrap().waves
        };
        let (old, calm) = (events(&app), waves(&app));
        let clear = |a: &mut HyperApp, name: &str| {
            let w = a.world.as_mut().unwrap();
            let c = w.place.camps.iter().position(|c| c.name == name).unwrap();
            w.clear_camp(c, 0.0);
            a.step_progress(1.0 / 60.0);
        };
        clear(&mut app, "검문소");
        assert_eq!(events(&app), old);
        clear(&mut app, "지휘 요새");
        let new = events(&app);
        assert!(new != old && waves(&app) != calm, "{new:?}");
        assert!(app.world.as_ref().unwrap().place.missions[0].freed);
        app.enter_map("lobby", "");
        assert!(app.world.as_ref().unwrap().place.missions[0].freed);
        app.enter_map("wasteland", "");
        assert_eq!(events(&app), new);
    }

    /// 던전 하나를 넣은 프로젝트 — 황무지 맵을 던전으로 빌린다.
    fn with_dungeon(tag: &str) -> (HyperApp, PathBuf) {
        fn copy(from: &Path, to: &Path) {
            std::fs::create_dir_all(to).unwrap();
            for f in std::fs::read_dir(from).unwrap().flatten() {
                let (from, to) = (f.path(), to.join(f.file_name()));
                if from.is_file() {
                    std::fs::copy(from, to).unwrap();
                } else {
                    copy(&from, &to);
                }
            }
        }
        let src = project::sample().unwrap().with_file_name("frontier");
        let dir = std::env::temp_dir().join(format!("ht_dungeon_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["hypertrigger.json", "game.json"] {
            std::fs::copy(src.join(name), dir.join(name)).unwrap();
        }
        copy(&src.join("tables"), &dir.join("tables"));
        copy(&src.join("worlds"), &dir.join("worlds"));
        copy(&src.join("worlds/wasteland"), &dir.join("worlds/deep"));
        let list = dir.join("worlds/world.json");
        let mut json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&list).unwrap()).unwrap();
        let maps = json["maps"].as_array_mut().unwrap();
        maps.push(serde_json::json!({ "id": "deep", "name": "깊은 곳", "kind": maps[1]["kind"] }));
        std::fs::write(&list, json.to_string()).unwrap();
        let table = crate::dungeons::tests::SAMPLE;
        std::fs::write(dir.join("tables/dungeons.json"), table).unwrap();
        let (project, _) = Project::open(&dir).unwrap();
        let mut app = HyperApp {
            worlds: WorldSet::open(&project.dir).unwrap(),
            project: Some(project),
            mode: Some(Mode::Observe),
            ..HyperApp::default()
        };
        assert!(app.load_level("wasteland", ""));
        app.rebuild_world();
        (app, dir)
    }

    /// 입장 → 진행 → 클리어 → 보상 → 귀환.
    #[test]
    fn a_dungeon_runs_from_the_gate_to_the_way_back() {
        let (mut app, dir) = with_dungeon("run");
        let all = app.level.as_ref().unwrap().place.missions.clone();
        let t = app.armory.nest.table.clone().unwrap();
        let known = |id: &str| t.resource(id).is_some();
        assert_eq!(app.dungeons.check(&all, known), Vec::<String>::new());
        let clear = |a: &mut HyperApp, name: &str| {
            let w = a.world.as_mut().unwrap();
            let c = w.place.camps.iter().position(|c| c.name == name).unwrap();
            w.clear_camp(c, 0.0);
            w.step(1.0 / 60.0, &Controls::default());
            a.step_progress(1.0 / 60.0);
        };
        let here = |a: &HyperApp| a.level.as_ref().unwrap().id.clone();
        let press = |a: &mut HyperApp, event: &str| {
            let w = a.world.as_mut().unwrap();
            let way = w.place.interacts.iter().find(|i| i.event == event);
            let at = way.expect("누를 것").pos;
            w.player.pos = at;
            a.interact();
        };
        let missions = |a: &HyperApp| a.world.as_ref().unwrap().place.missions.clone();
        assert_eq!(missions(&app).len(), 1, "던전은 출격 목록에 없다");
        press(&mut app, "dungeon:enter:test");
        assert_eq!(here(&app), "wasteland", "아직 잠겨 있다");
        clear(&mut app, "검문소");
        press(&mut app, "dungeon:enter:test");
        assert_eq!(here(&app), "deep");

        clear(&mut app, "검문소");
        // 쓰러져 다시 세워도 지난 단계는 남는다
        app.rebuild_world();
        let run = |a: &HyperApp| a.world.as_ref().unwrap().dungeon.clone().unwrap();
        assert_eq!(run(&app).done, 1);
        // 나갔다 들어오면 처음부터
        press(&mut app, "dungeon:leave");
        assert_eq!(here(&app), "wasteland");
        let at = app.world.as_ref().unwrap().player.pos.truncate();
        assert!(at.distance(Vec2::new(0.0, -150.0)) < 4.0, "{at}");
        press(&mut app, "dungeon:enter:test");
        assert_eq!(run(&app).done, 0);
        assert_eq!(run(&app).plan.reward.weapons, 2);

        let drops = app.world.as_ref().unwrap().drops.len();
        clear(&mut app, "검문소");
        clear(&mut app, "폐공장");
        assert!(run(&app).cleared());
        assert_eq!(app.world.as_ref().unwrap().drops.len(), drops + 2);
        let a = app.arsenal.as_ref().unwrap();
        assert!(a.progress.conquered("test"));
        assert_eq!(a.nest.amount("core"), 3);

        // 주 던전이라 거점만으로는 해방되지 않고, 둘 다 차야 한다
        press(&mut app, "dungeon:leave");
        assert!(!missions(&app)[0].freed);
        clear(&mut app, "지휘 요새");
        assert!(missions(&app)[0].freed);
        press(&mut app, "dungeon:enter:test");
        assert_eq!(run(&app).plan.reward.weapons, 1, "다시 깰 때의 보상");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// 실제 프로젝트의 던전 표는 비어 있고, 입구도 없다.
    #[test]
    fn the_frontier_has_no_dungeons_yet() {
        let app = frontier("wasteland");
        let w = app.world.as_ref().unwrap();
        assert!(w.gates.is_empty() && w.dungeon.is_none());
        assert!(w.place.missions[0].dungeons.is_empty());
    }

    /// 잠긴 곳으로는 출격 화면으로도 문으로도 갈 수 없다.
    #[test]
    fn locked_regions_cannot_be_entered() {
        let mut app = frontier("lobby");
        app.world.as_mut().unwrap().place.missions[0].open = false;
        app.handle(Command::PickMission(0));
        app.handle(Command::Depart);
        app.handle(Command::Travel(0));
        assert_eq!(app.level.as_ref().unwrap().id, "lobby");
        assert!(!app.may_enter("wasteland") && app.may_enter("lobby"));
    }

    /// 전투 비서는 밖에서만 함께 있고, 모듈을 놓아 월드를 다시 세워도 그대로다.
    #[test]
    fn the_companion_comes_along_only_outside() {
        let mut app = frontier("lobby");
        assert!(app.world.as_ref().unwrap().helper().is_none());
        app.handle(Command::Travel(0));
        let at = |a: &HyperApp| a.world.as_ref().unwrap().helper().map(|h| h.pos);
        let first = at(&app).expect("비서");
        let t = app.armory.nest.table.clone().unwrap();
        let nest = &mut app.arsenal.as_mut().unwrap().nest;
        nest.place(&t, "wasteland", "base_west", "turret").unwrap();
        app.deploy_nest();
        assert_eq!(at(&app), Some(first));
    }

    /// 출격 화면은 고르고 떠난다. 나침반은 밖에서만, 배치한 것까지 가리킨다.
    #[test]
    fn the_sortie_screen_knows_the_region_and_the_compass_points_around_it() {
        let mut app = frontier("lobby");
        let to = app.world.as_ref().unwrap().place.missions[0].clone();
        assert!(to.open && !to.about.is_empty() && to.levels == (1, 8));
        assert_eq!((to.camps.len(), to.camps[0].level), (6, 1));
        assert_eq!(to.camps.iter().filter(|c| c.boss).count(), 2);
        let marks = |a: &HyperApp| {
            let own = a.arsenal.as_ref().map(|s| (s, &a.armory));
            crate::field::marks(a.world.as_ref().unwrap(), own)
        };
        assert!(marks(&app).is_empty());
        app.handle(Command::Depart);
        assert_eq!(app.level.as_ref().unwrap().id, "lobby", "고르지 않았다");
        app.handle(Command::PickMission(0));
        app.handle(Command::Depart);
        assert_eq!(app.level.as_ref().unwrap().id, "wasteland");
        let count = |a: &HyperApp, p: &str| marks(a).iter().filter(|m| m.picture == p).count();
        let seen = ["cmp_camp", "cmp_boss", "cmp_ship", "cmp_node", "cmp_warp"];
        assert_eq!(seen.map(|p| count(&app, p)), [4, 2, 1, 0, 0]);
        let t = app.armory.nest.table.clone().unwrap();
        let nest = &mut app.arsenal.as_mut().unwrap().nest;
        nest.place(&t, "wasteland", "base_west", "warp").unwrap();
        let iron = t.sites["wasteland"].pad("iron_gate").unwrap();
        nest.discover(&t, "wasteland", Vec2::from(iron.pos));
        assert_eq!(seen.map(|p| count(&app, p)), [4, 2, 1, 1, 1]);
        app.arsenal
            .as_mut()
            .unwrap()
            .nest
            .break_down("wasteland", "base_west");
        assert_eq!((count(&app, "cmp_warp"), count(&app, "cmp_broken")), (0, 1));
    }

    /// 정리한 거점은 쓰러지거나 다른 맵에 다녀와도 남고, 시간이 지나거나 쉬면 돌아온다.
    #[test]
    fn cleared_camps_stay_cleared_until_time_passes_or_the_player_rests() {
        let mut app = frontier("wasteland");
        let foes = |a: &HyperApp, c: usize| {
            let w = a.world.as_ref().unwrap();
            let m = w.place.camps[c].members.clone();
            w.enemies[m].iter().filter(|e| e.alive()).count()
        };
        let clear = |a: &mut HyperApp, c: usize| {
            let w = a.world.as_mut().unwrap();
            for i in w.place.camps[c].members.clone() {
                w.hurt_enemy(i, 1_000_000, Vec3::ZERO);
            }
            w.step(1.0 / 60.0, &Controls::default());
            a.step_progress(1.0 / 60.0);
        };
        let full = foes(&app, 0);
        clear(&mut app, 0);
        clear(&mut app, 1);
        app.mode = Some(Mode::Play);
        app.play_now();
        assert_eq!((foes(&app, 0), foes(&app, 1)), (0, 0), "쓰러져도 남는다");
        assert!(app.world.as_ref().unwrap().goal.text.contains("2/6"));
        app.enter_map("lobby", "");
        app.step_progress(100.0);
        app.enter_map("wasteland", "");
        assert_eq!(foes(&app, 0), 0);
        app.enter_map("lobby", "");
        app.step_progress(200.0);
        app.enter_map("wasteland", "");
        assert_eq!(foes(&app, 0), full, "시간이 지나면 다시 찬다");
        clear(&mut app, 0);
        app.world.as_mut().unwrap().rest();
        app.step_progress(1.0 / 60.0);
        app.play_now();
        assert_eq!(foes(&app, 0), full, "쉬면 돌아온다");
        let p = &app.arsenal.as_ref().unwrap().progress;
        assert!(p.beaten("wasteland", "검문소") && !p.is_cleared("wasteland", "검문소"));
    }

    /// 황무지의 이벤트는 실제로 설 자리가 있고, 보상 자원이 창고로 들어온다.
    #[test]
    fn regional_events_find_room_in_the_wasteland_and_pay_into_the_store() {
        let mut app = frontier("wasteland");
        let w = app.world.as_mut().unwrap();
        let n = w.place.incidents.as_ref().expect("표").events.len();
        for from in [[0.0, -150.0], [90.0, 0.0], [-90.0, 60.0], [0.0, 100.0]] {
            w.stand_at(Vec2::from(from), Vec2::ZERO);
            for k in 0..n {
                assert!(w.start_incident(k), "{from:?} {k}");
                let l = w.incident.take().unwrap();
                assert!(w.place.camps.iter().all(|c| c.pos.distance(l.at) > 30.0));
            }
        }
        w.spoils.push((String::from("iron"), 9));
        app.step_progress(1.0 / 60.0);
        assert_eq!(app.arsenal.as_ref().unwrap().nest.amount("iron"), 9);
        let t = app.armory.nest.table.clone().unwrap();
        let text = std::fs::read_to_string(
            project::sample()
                .unwrap()
                .with_file_name("frontier")
                .join("tables/events.json"),
        );
        for r in ["iron", "crystal", "resin"] {
            assert!(t.resource(r).is_some() && text.as_ref().unwrap().contains(r));
        }
    }

    /// 확장 단말기 앞에 설 수 있고, 올리면 밖의 비서까지 나아진다.
    #[test]
    fn the_ship_terminal_opens_upgrades_that_reach_the_field() {
        let mut app = frontier("lobby");
        let at = {
            let w = app.world.as_mut().unwrap();
            let find = |i: &&crate::sim::place::Interact| i.event == "open_ship";
            let at = w.place.interacts.iter().find(find).unwrap().pos;
            w.stand_at(at.truncate() - Vec2::X * 2.0, at.truncate());
            for _ in 0..30 {
                w.step(1.0 / 60.0, &Controls::default());
            }
            w.nearby().map(|i| i.event.clone())
        };
        assert_eq!(at.as_deref(), Some("open_ship"));
        let t = app.armory.nest.table.clone().unwrap();
        let n = (t.upgrades.iter())
            .position(|u| u.gain == crate::shipyard::Gain::Companion)
            .unwrap();
        app.armory_act(Act::Upgrade(n));
        app.armory_act(Act::BuyUpgrade);
        let level = |a: &HyperApp| a.arsenal.as_ref().unwrap().nest.level(&t.upgrades[n]);
        assert_eq!(level(&app), 0, "자원이 없다");
        app.arsenal.as_mut().unwrap().nest.grant(&t, 9999);
        app.armory_act(Act::BuyUpgrade);
        assert_eq!(level(&app), 1);
        app.enter_map("wasteland", "");
        let heal = app.world.as_ref().unwrap().helper().unwrap().spec.heal;
        assert!(heal.amount > t.companion.unwrap().heal.amount);
    }

    /// 제작대 앞에 설 수 있고, 맡긴 것은 밖에서 싸우는 동안 만들어져 바로 쓸 수 있다.
    #[test]
    fn orders_from_the_workbench_are_made_while_out_fighting() {
        let mut app = frontier("lobby");
        let bench = {
            let w = app.world.as_mut().unwrap();
            let find = |i: &&crate::sim::place::Interact| i.event == "open_craft";
            let at = w.place.interacts.iter().find(find).unwrap().pos;
            w.stand_at(at.truncate() - Vec2::X * 2.2, at.truncate());
            for _ in 0..30 {
                w.step(1.0 / 60.0, &Controls::default());
            }
            w.nearby().map(|i| i.event.clone())
        };
        assert_eq!(bench.as_deref(), Some("open_craft"));
        let table = app.armory.nest.table.clone().unwrap();
        let injector = table.items[0].id.clone();
        app.use_item(0);
        let count = |a: &HyperApp| a.arsenal.as_ref().unwrap().nest.shop.count(&injector);
        let start = count(&app);
        assert_eq!(start, table.items[0].start, "대기실에서는 쓰지 않는다");
        app.arsenal.as_mut().unwrap().nest.grant(&table, 60);
        app.armory_act(Act::Recipe(0));
        app.armory_act(Act::MakeItem);
        app.armory_act(Act::Queue);
        assert_eq!(count(&app), start + 1);
        app.enter_map("wasteland", "");
        for _ in 0..(table.items[0].time * 60.0) as u32 + 5 {
            app.step_nest(1.0 / 60.0);
        }
        assert_eq!(count(&app), start + 2);
        assert!(app.arsenal.as_ref().unwrap().nest.shop.orders.is_empty());
        app.use_item(0);
        assert_eq!(count(&app), start + 2, "체력이 가득하면 줄지 않는다");
        app.world.as_mut().unwrap().player.health = 10;
        app.use_item(0);
        assert_eq!(count(&app), start + 1);
        assert!(app.world.as_ref().unwrap().injecting().is_some());
    }

    /// 만든 실드는 바로 입고, 다른 맵으로 가도 가득 찬 채 따라온다.
    #[test]
    fn crafted_gear_reaches_the_field() {
        let mut app = frontier("lobby");
        let t = app.armory.nest.table.clone().unwrap();
        let at = |slot: &str| t.items.iter().position(|i| i.effect.slot() == Some(slot));
        app.arsenal.as_mut().unwrap().nest.grant(&t, 200);
        let base = app.world.as_ref().unwrap().player.moves.clone();
        for slot in ["shield", "jump_pack"] {
            app.armory_act(Act::Recipe(at(slot).unwrap()));
            app.armory_act(Act::MakeItem);
        }
        app.enter_map("wasteland", "");
        let w = app.world.as_ref().unwrap();
        assert!(w.shield.max > 0.0 && w.shield.now == w.shield.max);
        assert_ne!(w.player.moves.air_jumps, base.air_jumps);
        // 벗으면 기본으로
        app.armory_act(Act::Wear);
        let w = app.world.as_ref().unwrap();
        assert_eq!(w.player.moves, base);
        assert!(w.shield.max > 0.0);
    }

    /// 배치 자리는 평평하고 트인 땅에 있고, 전초 자리는 거점에서 떨어져 있다.
    #[test]
    fn nest_pads_stand_on_flat_open_ground_away_from_camps() {
        let app = frontier("wasteland");
        let w = app.world.as_ref().unwrap();
        let t = w.place.terrain.as_ref().unwrap();
        let site = &app.armory.nest.table.as_ref().unwrap().sites["wasteland"];
        // 자리가 얼마나 나쁜가 — 0 이면 좋다
        let bad = |at: Vec2| {
            let Some(h) = t.height_at(at.x, at.y) else {
                return 99.0;
            };
            let mut worst = 0.0f32;
            for i in 0..8 {
                let q = at + Vec2::from_angle(i as f32 * 0.785) * 2.0;
                worst = worst.max((t.height_at(q.x, q.y).unwrap_or(99.0) - h).abs() - 0.35);
            }
            let clear = |c: Vec2, r: f32| (r - c.distance(at)).max(0.0);
            for b in &w.blocks {
                let q = at.clamp(b.min.truncate(), b.max.truncate());
                worst = worst.max(clear(q, 2.4));
            }
            for p in w.props.iter().filter(|p| !p.fixture) {
                worst = worst.max(clear(p.pos.truncate(), 4.0));
            }
            for c in &w.place.camps {
                worst = worst.max(clear(c.pos.truncate(), 32.0));
            }
            worst.max(0.0)
        };
        let mut wrong = Vec::new();
        for p in &site.pads {
            let at = Vec2::from(p.pos);
            if bad(at) > 0.0 {
                let near = (0..900)
                    .map(|i| at + Vec2::new((i % 30) as f32 - 15.0, (i / 30) as f32 - 15.0))
                    .filter(|q| bad(*q) == 0.0)
                    .min_by(|a, b| a.distance(at).total_cmp(&b.distance(at)));
                wrong.push(format!("{} {at} ({:.2}) → {near:?}", p.id, bad(at)));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// 함선은 땅에 파묻히거나 뜨지 않고, 막는 상자가 입구는 비워 두어 걸어 들어갈 수 있다.
    #[test]
    fn the_ship_sits_on_the_ground_and_its_gate_is_open() {
        let app = frontier("wasteland");
        let w = app.world.as_ref().unwrap();
        let ship = w.props.iter().find(|p| p.model == "nest_ship").unwrap();
        for (x, y) in [
            (-10.0, -166.0),
            (10.0, -166.0),
            (-10.0, -182.0),
            (10.0, -182.0),
            (0.0, -186.0),
        ] {
            let z = w.place.terrain.as_ref().unwrap().height_at(x, y).unwrap();
            assert!(
                (z - ship.pos.z).abs() < 0.6,
                "({x}, {y}) 땅 {z}, 함선 {}",
                ship.pos.z
            );
        }
        let mut w = app.world.unwrap();
        w.stand_at(Vec2::new(0.0, -152.0), Vec2::new(0.0, -160.0));
        let walk = crate::sim::Controls {
            walk: Vec2::X,
            ..Default::default()
        };
        for _ in 0..60 * 4 {
            w.step(1.0 / 60.0, &walk);
            if w.travel.is_some() {
                break;
            }
        }
        assert!(w.travel.is_some(), "{}", w.player.pos);
    }

    /// 걸어가 자리를 찾고, 모듈을 놓고, 자원이 쌓이고, 쉰 곳에서 다시 시작한다.
    #[test]
    fn the_ship_lands_modules_deploy_and_resting_sets_the_restart() {
        let mut app = frontier("wasteland");
        app.mode = Some(Mode::Play);
        let site = app.armory.nest.table.as_ref().unwrap().sites["wasteland"].clone();
        let nth = |id: &str| site.pads.iter().position(|p| p.id == id).unwrap();
        let fixtures = |a: &HyperApp| a.world.as_ref().unwrap().posts.len();
        assert_eq!(fixtures(&app), 0);
        let stand = |app: &mut HyperApp, id: &str| {
            let at = Vec2::from(site.pad(id).unwrap().pos);
            app.world.as_mut().unwrap().stand_at(at, at);
            app.step_nest(1.0 / 60.0);
        };

        // 자원 자리 — 다가가면 알아보고, F 로 놓는다. 딛고 있던 자리에서는 물러난다
        stand(&mut app, "iron_gate");
        let label = |app: &HyperApp| {
            let i = app.world.as_ref().unwrap().nearby();
            i.map(|i| i.label.clone()).unwrap_or_default()
        };
        assert_eq!(label(&app), "모듈 배치 · 입구 철광맥");
        app.interact();
        assert_eq!(app.armory.nest.picked().unwrap().0.id, "iron_gate");
        app.armory_act(Act::PlaceModule);
        assert_eq!(fixtures(&app), 1);
        let gap = app.world.as_ref().unwrap().player.pos.truncate()
            - Vec2::from(site.pad("iron_gate").unwrap().pos);
        assert!(gap.length() > 2.0, "{gap}");
        for _ in 0..60 * 60 {
            app.step_nest(1.0 / 60.0);
        }
        assert_eq!(app.arsenal.as_ref().unwrap().nest.amount("iron"), 6);

        // 워프 지원기 — 쉬면 회복하고 거점이 다시 찬다. 적이 쫓아오면 못 쉰다
        app.armory_act(Act::Pad(nth("base_west")));
        app.armory_act(Act::PlaceModule);
        assert_eq!(fixtures(&app), 2);
        stand(&mut app, "base_west");
        app.interact();
        let w = app.world.as_mut().unwrap();
        w.player.health = 7;
        for i in w.place.camps[0].members.clone() {
            w.enemies[i].health = 0;
        }
        let left = w.enemies_left();
        let far = w.place.camps[1].members.start;
        let home = w.enemies[far].pos;
        w.enemies[far].alert = true;
        w.enemies[far].pos = w.player.pos;
        app.armory_act(Act::Rest);
        let w = app.world.as_mut().unwrap();
        assert_eq!(w.player.health, 7, "쫓기는 중");
        w.enemies[far].alert = false;
        w.enemies[far].pos = home;
        app.armory_act(Act::Rest);
        let w = app.world.as_ref().unwrap();
        assert_eq!(w.player.health, w.player.max_health);
        assert!(w.enemies_left() > left);

        // 쓰러지면 쉰 곳에서 — 배치도 그대로
        let w = app.world.as_mut().unwrap();
        w.player.pos = Vec3::ZERO;
        w.state = State::Lost;
        app.play_now();
        let w = app.world.as_ref().unwrap();
        let at = Vec2::from(site.pad("base_west").unwrap().pos);
        assert!(w.player.pos.truncate().distance(at) < 3.5);
        assert_eq!((w.state, fixtures(&app)), (State::Playing, 2));

        // 대기실에서도 캐고, 내린 대륙의 배치를 고친다
        app.enter_map("lobby", "");
        assert_eq!(fixtures(&app), 0);
        assert_eq!(app.armory.nest.map, "wasteland");
        for _ in 0..60 * 60 {
            app.step_nest(1.0 / 60.0);
        }
        assert_eq!(app.arsenal.as_ref().unwrap().nest.amount("iron"), 12);
        app.armory_act(Act::Pad(nth("base_west")));
        app.armory_act(Act::RemoveModule);
        app.enter_map("wasteland", "gate");
        assert_eq!(fixtures(&app), 1);
        assert_eq!(app.arsenal.as_ref().unwrap().nest.rest, None);
    }

    /// 특성으로 칸을 늘려 네 자루를 들고, 대기실에서만 되돌린다 — 줄어든 칸의 무기는 보관함에.
    #[test]
    fn trait_slots_add_a_weapon_and_respec_only_at_home() {
        let dir = project::sample().unwrap().with_file_name("frontier");
        let (project, _) = Project::open(&dir).unwrap();
        let mut app = HyperApp {
            worlds: WorldSet::open(&project.dir).unwrap(),
            project: Some(project),
            mode: Some(Mode::Observe),
            auto_level: Some(12),
            ..HyperApp::default()
        };
        let enter = |app: &mut HyperApp, map: &str| {
            assert!(app.load_level(map, ""));
            app.rebuild_world();
            app.world.as_ref().unwrap().weapons.len()
        };
        assert_eq!(enter(&mut app, "wasteland"), 3);
        let table = app.world.as_ref().unwrap().loot.clone().unwrap();
        let at = |id: &str| table.traits.traits.iter().position(|t| t.id == id).unwrap();
        assert_eq!(app.world.as_ref().unwrap().shield.max, 0.0);
        for (id, ranks) in [
            ("holster_reload", 3),
            ("shield_boost", 2),
            ("extra_belt", 1),
        ] {
            for _ in 0..ranks {
                app.armory_act(Act::Invest(at(id)));
            }
        }
        assert!(
            app.world.as_ref().unwrap().shield.max > 0.0,
            "화력전의 기본 실드"
        );
        let a = app.arsenal.as_mut().unwrap();
        assert_eq!((a.capacity, a.trait_points(&table.traits)), (4, 4));
        let mut seed = 3;
        let item = table.roll(Rarity::Rare, &mut || crate::sim::next_f32(&mut seed));
        a.take(item).unwrap();
        app.rearm();
        assert_eq!(app.world.as_ref().unwrap().weapons.len(), 4);
        app.world.as_mut().unwrap().player.weapon = 3;
        app.armory_act(Act::Respec);
        assert_eq!(app.arsenal.as_ref().unwrap().capacity, 4, "대기실이 아니다");
        assert_eq!(enter(&mut app, "lobby"), 4, "맵을 옮겨도 이어진다");
        app.world.as_mut().unwrap().player.weapon = 3;
        app.armory_act(Act::Respec);
        let (a, w) = (app.arsenal.as_ref().unwrap(), app.world.as_ref().unwrap());
        assert_eq!((a.capacity, a.equipped.len(), a.stash.len()), (3, 3, 1));
        assert_eq!((w.weapons.len(), w.player.weapon), (3, 2));
        assert_eq!(w.shield.max, 0.0);
    }

    /// 줍기 · 바로 들기 · 무기고에서 바꾸기 — 다시 시작해도 가진 무기가 이어진다.
    #[test]
    fn picked_up_weapons_are_kept_across_maps() {
        let dir = project::sample().unwrap().with_file_name("frontier");
        let (project, _) = Project::open(&dir).unwrap();
        let mut app = HyperApp {
            worlds: WorldSet::open(&project.dir).unwrap(),
            project: Some(project),
            mode: Some(Mode::Observe),
            ..HyperApp::default()
        };
        assert!(app.load_level("wasteland", ""));
        app.rebuild_world();
        let names = |app: &HyperApp| -> Vec<String> {
            let w = app.world.as_ref().unwrap();
            w.weapons.iter().map(|w| w.name.clone()).collect()
        };
        assert_eq!(names(&app).len(), 3, "장비 칸은 셋");
        let put = |app: &mut HyperApp, seed: u64| {
            let w = app.world.as_mut().unwrap();
            let mut seed = seed;
            let table = w.loot.clone().unwrap();
            let item = table.roll(Rarity::Epic, &mut || crate::sim::next_f32(&mut seed));
            let at = w.player.pos + w.player.forward().with_z(0.0) * 1.5;
            w.add_drop(item.clone(), at);
            table.build(&item).unwrap().name
        };
        assert!(!app.pick_up(false), "떨어진 것이 없다");
        let first = put(&mut app, 1);
        assert!(app.pick_up(false));
        let stored = |app: &HyperApp, i: usize| {
            let table = app.world.as_ref().unwrap().loot.clone().unwrap();
            table
                .build(&app.arsenal.as_ref().unwrap().stash[i])
                .unwrap()
                .name
        };
        assert_eq!(stored(&app, 0), first);
        let second = put(&mut app, 2);
        let old = names(&app)[0].clone();
        assert!(app.pick_up(true));
        assert_eq!(names(&app)[0], second);
        assert_eq!(stored(&app, 1), old, "들고 있던 것은 보관함으로");
        // 보관함에서 먼저 주운 것을 골라 첫 칸에
        let uid = app.arsenal.as_ref().unwrap().stash[0].uid;
        app.armory_act(Act::Select(uid));
        app.world.as_mut().unwrap().player.ammo[1] = 1;
        app.armory_act(Act::EquipTo(0));
        assert_eq!(
            app.world.as_ref().unwrap().player.ammo[1],
            1,
            "다른 칸의 탄은 그대로"
        );
        assert_eq!(names(&app)[0], first);
        // 경험치도 맵을 넘어 이어진다
        let w = app.world.as_mut().unwrap();
        w.earn_for_test(150);
        app.enter_map("lobby", "");
        let rank = app.world.as_ref().unwrap().rank.unwrap();
        assert_eq!((rank.level, rank.xp), (2, 50));
        assert_eq!(app.arsenal.as_ref().unwrap().rank, rank);
        assert_eq!(names(&app)[0], first);
        assert_eq!(app.arsenal.as_ref().unwrap().stash.len(), 2);
        // 부품을 끼우면 든 무기의 수치가 바로 바뀐다
        let long = crate::parts::Part {
            id: String::from("long_barrel"),
            tier: 5,
        };
        app.world.as_mut().unwrap().found.push(long.clone());
        app.keep_parts();
        let before = app.world.as_ref().unwrap().weapons[0].damage;
        let number = app
            .world
            .as_ref()
            .unwrap()
            .loot
            .as_ref()
            .unwrap()
            .parts
            .number(&long);
        app.armory_act(Act::Part(number.unwrap()));
        app.armory_act(Act::Attach);
        assert!(app.world.as_ref().unwrap().weapons[0].damage > before);
        app.armory_act(Act::Detach);
        assert_eq!(app.world.as_ref().unwrap().weapons[0].damage, before);
    }

    fn top(app: &HyperApp) -> Option<&str> {
        app.game_ui.as_ref().and_then(GameUi::top)
    }

    #[test]
    fn the_screens_flow_from_the_menu_to_observing() {
        let mut a = app();
        a.toggle_play();
        assert_eq!((top(&a), a.paused()), (Some("main_menu"), true));
        // 메인 화면의 「환경 설정」 — 취소·적용 뒤에는 메인 화면으로 돌아온다
        a.handle(Command::OpenScreen(String::from("settings")));
        assert_eq!(top(&a), Some("settings"));
        assert!(a.draft.is_some());
        a.handle(Command::CloseScreen);
        assert_eq!((top(&a), a.paused()), (Some("main_menu"), true));
        a.handle(Command::StartGame);
        assert_eq!((top(&a), a.paused()), (Some("hud"), false));
        a.escape();
        assert_eq!((top(&a), a.paused()), (Some("pause"), true));
        a.handle(Command::OpenScreen(String::from("settings")));
        a.escape();
        assert_eq!(top(&a), Some("pause"));
        a.handle(Command::Resume);
        assert_eq!(top(&a), Some("hud"));

        a.world.as_mut().unwrap().player.health = 1;
        a.handle(Command::Restart);
        assert_eq!(a.world.as_ref().unwrap().player.health, 100);
        assert_eq!((a.mode, top(&a)), (Some(Mode::Play), Some("hud")));
        a.handle(Command::Observe);
        assert_eq!((a.mode, top(&a)), (Some(Mode::Observe), None));
    }

    #[test]
    fn edited_settings_stay_in_the_draft_until_applied() {
        let mut a = app();
        a.play_now();
        a.handle(Command::StepMouseSens(0.5)); // 설정 화면이 아니면 아무 일도 없다
        a.open_screen("settings");
        a.handle(Command::StepMouseSens(0.5));
        a.handle(Command::ToggleCrosshairDot);
        let draft = a.draft.as_ref().unwrap();
        assert!((draft.mouse_sens - 1.7).abs() < 1e-6 && !draft.crosshair_dot);
        assert_eq!(a.settings, Settings::default());
        a.handle(Command::ResetSettings);
        assert_eq!(a.draft, Some(Settings::default()));
    }

    #[test]
    fn the_pointer_is_relative_to_the_view_and_clicks_are_taken_once() {
        let mut p = Pointer {
            pos: Some(Vec2::new(110.0, 60.0)),
            down: false,
            pressed: true,
            released: true,
        };
        let view = [100, 50, 200, 100];
        let i = p.take(view);
        assert_eq!(i.cursor, Some(Vec2::new(10.0, 10.0)));
        assert!(i.left_pressed && i.left_released);
        assert!(!p.take(view).left_pressed);
        p.pos = Some(Vec2::new(90.0, 60.0));
        assert_eq!(p.take(view).cursor, None);
    }

    /// 에디터 창을 실제로 한 번 그려 놓고 — 뷰 위 누름은 게임으로, 메뉴·프롬프트 창 위 누름은 에디터로.
    #[test]
    fn clicks_on_the_view_reach_the_game_but_clicks_on_panels_do_not() {
        let a = app();
        let ctx = egui::Context::default();
        let mut view = [0; 4];
        let mut show = |events: Vec<egui::Event>, popup: Option<Vec2>| {
            let mut actions = Actions::default();
            let v = UiView {
                volumes: (0.75, 0.45),
                texture: true,
                dash_art: false,
                slots: crate::slots::Drawn::default(),
                threats: true,
                view_proj: nexus_core::Mat4::IDENTITY,
                compass: None,
                map: None,
                project: a.project.as_ref(),
                world: a.world.as_ref(),
                mode: Mode::Play,
                busy: None,
                status: None,
                hud: None,
                loading: false,
                maps: None,
                level: None,
                baking: false,
                quality: Quality::High,
                dynres: true,
                style: true,
                perf: None,
            };
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1600.0, 900.0),
                )),
                events,
                ..egui::RawInput::default()
            };
            let mut prompt = String::new();
            let mut out = ctx.run_ui(raw, |ui| {
                main_ui(ui, &v, &mut prompt, &mut false, &mut actions);
                if let Some(p) = popup {
                    egui::Area::new(egui::Id::new("popup"))
                        .order(egui::Order::Foreground)
                        .fixed_pos(egui::pos2(p.x - 20.0, p.y - 20.0))
                        .show(ui.ctx(), |ui| ui.allocate_space(egui::vec2(40.0, 40.0)));
                }
            });
            out.textures_delta.clear();
            view = actions.viewport.unwrap();
            view
        };
        let [x, y, w, h] = show(Vec::new(), None);
        let middle = Vec2::new((x + w / 2) as f32, (y + h / 2) as f32);
        let view = show(
            vec![egui::Event::PointerMoved(egui::pos2(middle.x, middle.y))],
            None,
        );
        // egui 는 뷰 한가운데도 제 것이라고 한다 — 그래서 직접 판단한다
        assert!(ctx.egui_wants_pointer_input());
        assert!(!editor_takes_pointer(&ctx, Some(middle), view));
        assert!(editor_takes_pointer(&ctx, Some(Vec2::new(20.0, 5.0)), view));
        let panel = if x > 0 {
            Vec2::new(5.0, middle.y)
        } else if x + w < 1600 {
            Vec2::new(1595.0, middle.y)
        } else {
            Vec2::new(middle.x, 895.0)
        };
        assert!(editor_takes_pointer(&ctx, Some(panel), view));

        // 뷰 위로 펼친 메뉴는 에디터 것
        show(Vec::new(), Some(middle));
        show(Vec::new(), Some(middle));
        assert!(editor_takes_pointer(&ctx, Some(middle), view));
    }
}
