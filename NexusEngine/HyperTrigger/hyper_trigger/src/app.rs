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
//! | `HT_TURN=<도>` | 플레이 시작 시 시점을 이만큼 돌린다 (+ 가 왼쪽) |
//! | `HT_FIRE=1` · `HT_AIM=1` | 플레이 중 계속 쏜다 · 계속 정조준 |
//! | `HT_WEAPON=3` | 플레이 시작에 그 번호의 무기를 든다 |
//! | `HT_SPRINT=1` · `HT_JUMP=1` · `HT_GRAPPLE=1` | 계속 앞으로 달린다 · 점프를 누르고 있는다 · 플레이 시작에 그래플을 한 번 건다 |
//! | `HT_MAP=<맵>` · `HT_SPAWN=<스폰>` · `HT_AT=x,y,방향` | 월드맵 프로젝트에서 여는 맵 · 스폰 · 세울 자리(도) |
//! | `HT_SCREENSHOT=out.png` · `HT_SCREENSHOT_FRAME=30` | 그 프레임을 PNG 로 저장하고 끝낸다 |
//! | `HT_PERF=1` · `HT_PERF_LOG=perf.csv` | 성능 표시를 켜고 시작 · 1초마다 CSV 한 줄 (저사양 기계 측정용) |
//! | `HT_QUALITY=low\|high` · `HT_DYNRES=0` · `HT_SCALE=0.6` | 품질 강제 · 동적 해상도 끔 · 렌더 배율 고정 |
//! | `HT_STYLE=0` | 명세가 코믹이어도 부드러운 명암으로 (비교용 — 보기 메뉴의 「코믹 화풍」과 같다) |

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use nexus_core::{Camera3d, Vec2, Vec3};
use nexus_platform::winit::window::CursorGrabMode;
use nexus_platform::{App, Input, KeyCode, MouseButton, WindowEvent, WindowTarget};
use nexus_render::{FrameStatus, MeshId, RenderCommand, RenderError, Renderer};
use nexus_render_wgpu::{TextureCarry, UiFrame, WgpuRenderer, egui};
use nexus_ui::UiInput;

use crate::bake::{self, BakeInput, ProbeGrid};
use crate::game_ui::{self, Command, GameUi};
use crate::generate::{GenEvent, Generator};
use crate::launcher::Launcher;
use crate::level::{Level, WorldSet};
use crate::models::ModelLibrary;
use crate::perf::{self, DynamicResolution, FrameMeter, FrameStats, Quality};
use crate::project::{self, Project, Turn};
use crate::render::{self, Meshes};
use crate::settings::Settings;
use crate::sim::{Controls, EYE_HEIGHT, State, World};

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
    /// `HT_AIM` — 플레이 중 늘 정조준 (창 없이 확인용).
    auto_aim: bool,
    /// `HT_SPRINT` — 플레이 중 늘 앞으로 달린다 · `HT_GRAPPLE` — 플레이를 시작하면 그래플을 한 번 건다 (창 없이 확인용).
    auto_sprint: bool,
    auto_grapple: bool,
    /// `HT_JUMP` — 플레이 중 점프를 누르고 있는다 (창 없이 벽 타기 확인용).
    auto_jump: bool,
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
    joints: Vec<nexus_core::Mat4>,
    // ── 게임 UI ──
    game_ui: Option<GameUi>,
    pointer: Pointer,
    settings: Settings,
    /// 설정 화면에서 고치는 중인 사본 — 적용하면 `settings` 가 되고, 닫으면 버린다.
    draft: Option<Settings>,
    /// 저장된 설정을 읽었나 — 그때만 시작할 때 창을 바꾼다.
    settings_saved: bool,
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
        app.pick_weapon = std::env::var("HT_WEAPON")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .and_then(|n| n.checked_sub(1));
        app.auto_aim = std::env::var_os("HT_AIM").is_some();
        app.auto_sprint = std::env::var_os("HT_SPRINT").is_some();
        app.auto_grapple = std::env::var_os("HT_GRAPPLE").is_some();
        app.auto_jump = std::env::var_os("HT_JUMP").is_some();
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
            self.world = Some(world);
        }
        self.ensure_bake();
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
        let old = self.world.as_ref().map(|w| w.player.clone());
        if !self.load_level(id, spawn) {
            return;
        }
        self.rebuild_world();
        if let (Some(w), Some(old)) = (self.world.as_mut(), old) {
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
        }
        let name = self.level.as_ref().map_or("", |l| l.name.as_str());
        self.notify(format!("맵 — {name}"), false);
    }

    /// 지금 맵의 구운 것.
    fn current_baked(&self) -> Option<&BakedMap> {
        self.baked.iter().find(|b| b.key == self.bake_key)
    }

    /// 지형이 있는 맵을 아직 굽는 중 — 발밑이 보이지 않으니 기다린다.
    fn loading(&self) -> bool {
        self.level.as_ref().is_some_and(|l| l.terrain.is_some()) && self.current_baked().is_none()
    }

    /// 상호작용 키 — 맵에 적힌 이벤트 이름을 한다.
    fn interact(&mut self) {
        let Some(event) = self
            .world
            .as_ref()
            .and_then(World::nearby)
            .map(|i| i.event.clone())
        else {
            return;
        };
        match event.as_str() {
            "open_mission_select" => self.open_screen("mission"),
            "open_loadout" => self.open_screen("loadout"),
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
            .filter_map(|p| p.bounds)
            .map(|b| {
                let c = (b.min + b.max) * 0.5;
                let half = (b.max - b.min) * 0.5 * Vec3::new(0.8, 0.8, 1.0);
                crate::sim::Aabb {
                    min: c - half,
                    max: c + half,
                }
            })
            .collect();
        let spec = self.level.as_ref().map_or(&p.spec, |l| &l.spec);
        let terrain = self
            .level
            .as_ref()
            .and_then(|l| Some((l.place.terrain.clone()?, l.terrain.clone()?)));
        let input = BakeInput::from_spec(spec, self.quality.bake())
            .with_terrain(terrain)
            .with_occluders(occluders);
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
        let parts = [render::baked_part(baked.indices.len() as u32)];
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
                for m in &c.lods {
                    let parts = [render::baked_part(m.indices.len() as u32)];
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
                            .map(|c| c.lods[0].vertices.len())
                            .sum::<usize>(),
                    baked.elapsed.as_secs_f32(),
                    self.quality.label()
                );
                println!("{line}");
                self.bake_note = line;
            }
            Err(e) => self.notify(format!("구운 지형을 올리지 못함 — {e}"), true),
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
        let names = world
            .enemies
            .iter()
            .map(|e| e.model.as_str())
            .chain(world.props.iter().map(|p| p.model.as_str()))
            .chain(spec.weapons.iter().map(|w| w.model.as_str()))
            .chain(spec.weapons.iter().map(|w| w.shot.model.as_str()))
            .chain(spec.enemies.iter().map(|e| e.shot.model.as_str()))
            .chain([
                render::VIEWMODEL_HANDS,
                render::GRAPPLE_LAUNCHER,
                render::GRAPPLE_HOOK,
            ]);
        for name in names {
            if let Some(note) = self.models.ensure(renderer, &project.dir, name) {
                notes.push(note);
            }
        }
        for note in notes {
            self.notify(note, true);
        }
        self.fit_to_models();
    }

    /// 하늘 메쉬 — 하늘에 영향을 주는 명세 값이 바뀌면 다시 만든다.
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
                new_props = true;
            }
        }
        // 소품 상자를 새로 알았으면 그림자를 다시 굽는다 (같은 상자면 열쇠가 같아 그대로)
        if new_props {
            self.ensure_bake();
        }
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
        }
        self.set_mode(Mode::Play);
        self.show_hud();
    }

    fn show_hud(&mut self) {
        if let Some(ui) = self.game_ui.as_mut() {
            ui.show_only("hud");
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
        if !self.game_ui.as_mut().is_some_and(|ui| ui.open(name)) {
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
        match cmd {
            Command::StartGame => self.show_hud(),
            Command::LoadGame => {
                // 진행 저장이 아직 없다 — 알리고 새로 시작한다
                let line = "저장된 진행이 없어 새로 시작";
                self.notify(line.to_owned(), false);
                if let Some(w) = self.world.as_mut() {
                    w.say(line.to_owned());
                }
                self.show_hud();
            }
            Command::QuitGame => self.exit = true,
            Command::Restart => self.play_now(),
            Command::Pause => self.open_screen("pause"),
            Command::Resume | Command::CloseScreen => self.close_screen(),
            Command::Observe => self.set_mode(Mode::Observe),
            Command::OpenScreen(name) => self.open_screen(&name),
            Command::SelectWeapon(i) => self.pick_weapon = Some(i),
            Command::Travel(i) => {
                let to = self
                    .world
                    .as_ref()
                    .and_then(|w| w.place.missions.get(i))
                    .map(|m| m.map.clone());
                if let Some(map) = to {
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
            && let (Some(ui), Some(world), Some(renderer)) = (
                self.game_ui.as_mut(),
                self.world.as_ref(),
                self.renderer.as_mut(),
            )
        {
            let scoped = scope_on(world);
            let settings = self.draft.as_ref().unwrap_or(&self.settings);
            ui.sync(world.state, scoped);
            ui.set_reticle(settings);
            let values = game_ui::values(&game_ui::Source {
                world,
                settings,
                stats: self.meter.last(),
                playing,
                scoped,
                rows: ui.hud_rows(),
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
        if self
            .generator
            .start(&project.spec, &history, &text, self.fresh)
        {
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
                            - (w.player.prev_dip + (w.player.dip - w.player.prev_dip) * alpha)),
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
        cam.viewport = (self.viewport[2].max(1), self.viewport[3].max(1));
        cam
    }

    fn run_ui(&mut self) -> Option<(UiFrame, Actions)> {
        let perf_lines = self.show_perf.then(|| self.perf_lines());
        let loading = self.loading();
        let (ui, target) = (self.ui.as_mut()?, self.target.as_ref()?);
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
    /// 라이팅을 굽는 중인가.
    baking: bool,
    /// 맵이 준비되지 않아 게임이 기다리는 중인가.
    loading: bool,
    maps: Option<&'a nexus_world::WorldManifest>,
    level: Option<&'a Level>,
    quality: Quality,
    dynres: bool,
    style: bool,
    /// 성능 표시 — 켜져 있으면 줄들.
    perf: Option<Vec<String>>,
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
                if ui.button("성능 표시   F3").clicked() {
                    a.toggle_perf = true;
                }
                if ui.button("게임 UI 다시 읽기   F6").clicked() {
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

/// 뷰 위에 덧그리는 것 — 관찰 안내·성능 표시와, 게임 UI([`crate::game_ui`])에 아직 자리가 없는
/// 이동 능력 표시(회피·공중 점프·그래플·호버).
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

    // ── 플레이 — 전투 화면이 맨 위일 때만 ──
    if v.hud.is_none() {
        return;
    }
    let c = rect.center();
    // 누를 수 있는 것
    if let Some(i) = w.nearby() {
        let at = c + egui::vec2(0.0, 90.0) * px;
        let line = format!("F   {}", i.label);
        let font = egui::FontId::proportional(18.0 * px);
        let size = painter.layout_no_wrap(line.clone(), font, text).size();
        let back = egui::Rect::from_center_size(at, size + egui::vec2(28.0, 14.0) * px);
        painter.rect_filled(back, 5.0, egui::Color32::from_black_alpha(190));
        painter.rect_filled(
            egui::Rect::from_min_size(back.min, egui::vec2(4.0 * px, back.height())),
            0.0,
            egui::Color32::from_rgb(255, 204, 36),
        );
        label(at, egui::Align2::CENTER_CENTER, &line, 18.0 * px, text);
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
    // 그래플 — 사거리 안에 걸 곳이 있으면 조준점 둘레에 고리
    if w.grapple_target().is_some() {
        painter.circle_stroke(
            c,
            30.0 * px,
            egui::Stroke::new(1.5, egui::Color32::from_rgb(120, 220, 255)),
        );
    }
    // 이동 능력 — 체력 판(왼쪽 18, 아래 22, 높이 102) 위: 회피 준비, 공중 점프, 그래플, 호버 연료
    {
        let base = rect.left_bottom() + egui::vec2(20.0, -(22.0 + 102.0)) * px;
        let m = &w.player.moves;
        let mut parts = Vec::new();
        if m.dodge_distance > 0.0 {
            parts.push(if w.player.dodge_cooldown <= 0.0 {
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
        if m.grapple_range > 0.0 {
            parts.push(String::from(if w.player.grapple.is_some() {
                "그래플 ◆"
            } else {
                "그래플 E"
            }));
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
        self.meshes = Some(Meshes {
            lit,
            glow,
            shadow,
            ball,
            ball_glow,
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
                let grapple_once = std::mem::take(&mut self.auto_grapple);
                let controls = Controls {
                    walk: Vec2::new(
                        if self.auto_sprint {
                            1.0
                        } else {
                            axis(KeyCode::KeyW, KeyCode::KeyS)
                        },
                        axis(KeyCode::KeyA, KeyCode::KeyD),
                    ),
                    jump: key(KeyCode::Space) || self.auto_jump,
                    jump_pressed: pressed(KeyCode::Space),
                    sprint: key(KeyCode::ShiftLeft) || key(KeyCode::ShiftRight) || self.auto_sprint,
                    dodge: pressed(KeyCode::ControlLeft) || pressed(KeyCode::KeyC),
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
                        .or(self.pick_weapon.take()),
                    reload: pressed(KeyCode::KeyR),
                    aim: (self.cursor_locked && input.button_held(MouseButton::Right))
                        || self.auto_aim,
                };
                let travel = self.world.as_mut().and_then(|w| {
                    w.step(dt, &controls);
                    w.travel.take()
                });
                if let Some((map, spawn)) = travel {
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
                    roll: match &self.world {
                        Some(w) if self.mode == Some(Mode::Play) => {
                            let k = &w.player.parkour;
                            k.prev_roll + (k.roll - k.prev_roll) * alpha
                        }
                        _ => 0.0,
                    },
                    playing: self.mode == Some(Mode::Play),
                    alpha,
                    viewport: self.viewport,
                    baked: baked.map(|b| b.mesh),
                    chunks: baked.map_or(&[], |b| &b.chunks),
                    probes: baked.map(|b| &b.probes),
                    live_lights: self.quality.live_lights(),
                    models: &self.models,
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
        if self.project.is_some() && self.generator.busy_since().is_some() {
            println!("생성 중이던 요청은 버림");
        }
    }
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
