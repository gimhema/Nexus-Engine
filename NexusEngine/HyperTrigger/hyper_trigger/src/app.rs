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
//! | 플레이 | F5. 처음 상태로 다시 세우고 1인칭으로 들어간다. 커서를 잠근다. Esc 로 관찰, 끝나면 R 로 다시 |
//! | 프롬프트 | 보내면 지금 게임을 고친 명세가 돌아온다 — 한 번이 되돌리기 한 단계([`crate::project::Project`]) |
//! | 입력 | 게임 조작은 플랫폼 입력(`Input`)으로만 받는다. 글자를 치는 중(egui 가 키보드를 쓰는 중)이면 받지 않는다 |
//!
//! 창 없이 확인하기 (환경변수):
//!
//! | 변수 | |
//! |---|---|
//! | `HT_PROJECT=<폴더>` | 이 프로젝트를 연다 (`--project` 와 같다) |
//! | `HT_PLAY=1` | 열자마자 플레이 |
//! | `HT_TURN=<도>` | 플레이 시작 시 시점을 이만큼 돌린다 (+ 가 왼쪽) |
//! | `HT_FIRE=1` · `HT_AIM=1` | 플레이 중 계속 쏜다 · 계속 정조준 |
//! | `HT_SPRINT=1` · `HT_GRAPPLE=1` | 계속 앞으로 달린다 · 플레이 시작에 그래플을 한 번 건다 |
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

use crate::bake::{self, BakeInput, ProbeGrid};
use crate::generate::{GenEvent, Generator};
use crate::launcher::Launcher;
use crate::models::ModelLibrary;
use crate::perf::{self, DynamicResolution, FrameMeter, FrameStats, Quality};
use crate::project::{self, Project, Turn};
use crate::render::{self, Meshes};
use crate::sim::{Controls, EYE_HEIGHT, State, World};
use crate::spec::GoalKind;

/// 오른쪽 프롬프트 창 폭 (논리 포인트).
const PROMPT_WIDTH: f32 = 360.0;
/// 마우스 감도 (라디안 / 픽셀).
const LOOK_SENSITIVITY: f32 = 0.0022;
/// 관찰 카메라 속도 (m/s).
const FLY_SPEED: f32 = 12.0;

/// 한글 폰트 후보 — WorldEditor 와 같다. `HT_UI_FONT` 로 직접 지정할 수 있다.
const KOREAN_FONT_CANDIDATES: &[&str] = &[
    "C:/Windows/Fonts/malgun.ttf",
    "/usr/share/fonts/truetype/nanum/NanumGothic.ttf",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/google-noto-sans-cjk-fonts/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/nanum/NanumGothic.ttf",
    "/System/Library/Fonts/AppleSDGothicNeo.ttc",
];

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
    auto_turn: f32,
    auto_fire: bool,
    /// `HT_AIM` — 플레이 중 늘 정조준 (창 없이 확인용).
    auto_aim: bool,
    /// `HT_SPRINT` — 플레이 중 늘 앞으로 달린다 · `HT_GRAPPLE` — 플레이를 시작하면 그래플을 한 번 건다 (창 없이 확인용).
    auto_sprint: bool,
    auto_grapple: bool,
    /// 굽는 중인 일.
    baking: Option<BakeJob>,
    /// 올려 둔 구운 지형과 그 입력 열쇠.
    baked: Option<(MeshId, String, ProbeGrid)>,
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
}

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
        app.auto_aim = std::env::var_os("HT_AIM").is_some();
        app.auto_sprint = std::env::var_os("HT_SPRINT").is_some();
        app.auto_grapple = std::env::var_os("HT_GRAPPLE").is_some();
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
                self.project = Some(project);
                self.launcher = None;
                self.rebuild_world();
                self.reset_view();
                self.mode = Some(Mode::Observe);
                if !notes.is_empty() {
                    self.notify(notes.join(" · "), false);
                }
                if std::env::var_os("HT_PLAY").is_some() {
                    self.set_mode(Mode::Play);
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
        if let Some(p) = &self.project {
            self.seed = self.seed.wrapping_add(1);
            self.world = Some(World::from_spec(&p.spec, self.seed));
        }
        self.ensure_bake();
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
        let input = BakeInput::from_spec(&p.spec, self.quality.bake()).with_occluders(occluders);
        self.bake_key.clone_from(&input.key);
        let done = self
            .baked
            .as_ref()
            .is_some_and(|(_, key, _)| *key == input.key);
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
        match uploaded {
            Ok(mesh) => {
                let probes = baked.probes.count();
                if let Some((old, ..)) = self.baked.replace((mesh, job.key, baked.probes))
                    && let Err(e) = renderer.unload_mesh(old)
                {
                    eprintln!("옛 지형 메쉬를 풀지 못함 — {e}");
                }
                let line = format!(
                    "라이팅 구움 — 면 {} · 정점 {} · 프로브 {probes} · {:.2}초 (품질 {})",
                    baked.faces,
                    baked.vertices.len(),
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
        let mut notes = Vec::new();
        let names = world
            .enemies
            .iter()
            .map(|e| e.model.as_str())
            .chain(world.props.iter().map(|p| p.model.as_str()))
            .chain(project.spec.weapons.iter().map(|w| w.model.as_str()))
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
        let key = crate::sky::key(&project.spec);
        if self.sky.as_ref().is_some_and(|(_, k)| *k == key) {
            return;
        }
        if let Some((old, _)) = self.sky.take() {
            let _ = renderer.unload_mesh(old);
        }
        let (v, i) = crate::sky::geometry(&project.spec);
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
                let (min, max) = m.world_bounds(p.pos, p.yaw, p.height);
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
        let spawn = Vec3::from(p.spec.player.spawn);
        let yaw = p.spec.player.yaw_deg.to_radians();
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
        self.mode = Some(mode);
        self.lock_cursor(mode == Mode::Play);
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
            let next = if self.mode == Some(Mode::Play) {
                Mode::Observe
            } else {
                Mode::Play
            };
            self.set_mode(next);
        }
        if a.restart {
            self.rebuild_world();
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
            locked: self.cursor_locked,
            baking: self.baking.is_some(),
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
    locked: bool,
    /// 라이팅을 굽는 중인가.
    baking: bool,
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
                    "관찰로   Esc"
                } else {
                    "플레이   F5"
                };
                if ui.button(label).clicked() {
                    a.toggle_play = true;
                }
                if ui.button("처음부터 다시   R").clicked() {
                    a.restart = true;
                }
                if ui.button("시점 초기화").clicked() {
                    a.reset_view = true;
                }
            });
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
            });
            if let Some(p) = v.project {
                ui.separator();
                ui.strong(&p.name);
                ui.weak(&p.spec.title);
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
        hud(ui, rect, v);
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
            ui.weak("만들고 싶은 게임을 말로 설명하세요. 보낼 때마다 지금 게임을 고칩니다.");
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

/// 뷰 위에 그리는 HUD.
fn hud(ui: &egui::Ui, rect: egui::Rect, v: &UiView<'_>) {
    let painter = ui.painter_at(rect);
    let (Some(w), Some(p)) = (v.world, v.project) else {
        return;
    };
    let text = egui::Color32::from_gray(240);
    let shadow = egui::Color32::from_black_alpha(160);
    let label = |pos: egui::Pos2, align: egui::Align2, s: &str, size: f32, color: egui::Color32| {
        let font = egui::FontId::proportional(size);
        painter.text(pos + egui::vec2(1.0, 1.0), align, s, font.clone(), shadow);
        painter.text(pos, align, s, font, color);
    };

    // 성능 표시 (F3) — 오른쪽 위
    if let Some(lines) = &v.perf {
        label(
            rect.right_top() + egui::vec2(-10.0, 10.0),
            egui::Align2::RIGHT_TOP,
            &lines.join("\n"),
            13.0,
            egui::Color32::from_rgb(170, 240, 170),
        );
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
        let card = format!(
            "{}\n{}\n목표: {}",
            p.spec.title, p.spec.description, p.spec.goal.text
        );
        label(
            rect.left_bottom() + egui::vec2(10.0, -10.0),
            egui::Align2::LEFT_BOTTOM,
            &card,
            15.0,
            text,
        );
        return;
    }

    // ── 플레이 ──
    if w.player.hurt > 0.0 {
        let a = (w.player.hurt / 0.25 * 90.0) as u8;
        painter.rect_filled(
            rect,
            0.0,
            egui::Color32::from_rgba_unmultiplied(200, 20, 20, a),
        );
    }
    let c = rect.center();
    // 저격 조준경 — 깊이 조준하면 총 대신 둥근 시야
    let scoped = scope_on(w);
    if scoped {
        let r = rect.height().min(rect.width()) * 0.46;
        let dark = egui::Color32::from_black_alpha(250);
        // 원 밖을 검게 — 원에서 화면 끝 너머까지 이어지는 고리 메쉬 (선 굵기 기능은 이만큼 두꺼우면 틈이 생긴다)
        let far = rect.width().hypot(rect.height());
        let mut ring = egui::Mesh::default();
        let segs = 96u32;
        for i in 0..=segs {
            let t = i as f32 / segs as f32 * std::f32::consts::TAU;
            let d = egui::vec2(t.cos(), t.sin());
            ring.colored_vertex(c + d * r, dark);
            ring.colored_vertex(c + d * far, dark);
        }
        for i in 0..segs {
            let k = i * 2;
            ring.add_triangle(k, k + 1, k + 3);
            ring.add_triangle(k, k + 3, k + 2);
        }
        painter.add(egui::Shape::mesh(ring));
        painter.circle_stroke(c, r, egui::Stroke::new(3.0, egui::Color32::BLACK));
        let line = egui::Stroke::new(1.5, egui::Color32::from_black_alpha(230));
        painter.line_segment([c - egui::vec2(r, 0.0), c + egui::vec2(r, 0.0)], line);
        painter.line_segment([c - egui::vec2(0.0, r), c + egui::vec2(0.0, r)], line);
        painter.circle_filled(c, 2.0, egui::Color32::from_rgb(230, 40, 40));
    }
    let cross = if w.player.hit_marker > 0.0 {
        egui::Color32::from_rgb(255, 90, 80)
    } else {
        egui::Color32::from_white_alpha(220)
    };
    // 정조준하면 조준점이 점으로 오므라든다
    let open = 1.0 - w.player.aim;
    if !scoped {
        for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            let d = egui::vec2(dx, dy);
            painter.line_segment(
                [c + d * (1.0 + 3.0 * open), c + d * (2.0 + 9.0 * open)],
                egui::Stroke::new(2.0, cross),
            );
        }
    }

    // 그래플 — 사거리 안에 걸 곳이 있으면 조준점 둘레에 고리
    if !scoped && w.grapple_target().is_some() {
        painter.circle_stroke(
            c,
            16.0,
            egui::Stroke::new(1.5, egui::Color32::from_rgb(120, 220, 255)),
        );
    }
    // 이동 능력 — 체력 막대 위: 회피 준비, 공중 점프, 그래플, 호버 연료
    {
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
                rect.left_bottom() + egui::vec2(16.0, -64.0),
                egui::Align2::LEFT_BOTTOM,
                &parts.join("   "),
                14.0,
                egui::Color32::from_rgb(170, 210, 240),
            );
        }
        if m.hover_seconds > 0.0 && w.player.hover_fuel < m.hover_seconds - 1e-3 {
            let f = (w.player.hover_fuel / m.hover_seconds).clamp(0.0, 1.0);
            let bar = egui::Rect::from_min_size(
                rect.left_bottom() + egui::vec2(16.0, -46.0),
                egui::vec2(220.0, 5.0),
            );
            painter.rect_filled(bar, 2.0, egui::Color32::from_black_alpha(150));
            painter.rect_filled(
                egui::Rect::from_min_size(bar.min, egui::vec2(bar.width() * f, bar.height())),
                2.0,
                egui::Color32::from_rgb(120, 220, 255),
            );
        }
    }

    // 체력
    let hp = w.player.health.max(0) as f32 / w.player.max_health.max(1) as f32;
    let bar = egui::Rect::from_min_size(
        rect.left_bottom() + egui::vec2(16.0, -38.0),
        egui::vec2(220.0, 16.0),
    );
    painter.rect_filled(bar, 3.0, egui::Color32::from_black_alpha(150));
    painter.rect_filled(
        egui::Rect::from_min_size(bar.min, egui::vec2(bar.width() * hp, bar.height())),
        3.0,
        egui::Color32::from_rgb(220, 70, 60),
    );
    label(
        bar.left_top() + egui::vec2(0.0, -4.0),
        egui::Align2::LEFT_BOTTOM,
        &format!("체력 {} / {}", w.player.health.max(0), w.player.max_health),
        15.0,
        text,
    );

    // 무기
    let mut list = String::new();
    for (i, wpn) in w.weapons.iter().enumerate() {
        let mark = if i == w.player.weapon { "▶ " } else { "   " };
        list.push_str(&format!("{mark}{} {}\n", i + 1, wpn.name));
    }
    label(
        rect.right_bottom() + egui::vec2(-16.0, -16.0),
        egui::Align2::RIGHT_BOTTOM,
        list.trim_end(),
        15.0,
        text,
    );
    // 탄 — 탄창이 있는 무기만
    if let Some(wpn) = w.weapon()
        && wpn.magazine > 0
    {
        let ammo = w.player.ammo.get(w.player.weapon).copied().unwrap_or(0);
        let line = if w.player.reload > 0.0 {
            String::from("재장전…")
        } else {
            format!("{ammo} / {}", wpn.magazine)
        };
        let color = if ammo == 0 || w.player.reload > 0.0 {
            egui::Color32::from_rgb(240, 190, 80)
        } else {
            text
        };
        let rows = w.weapons.len() as f32;
        label(
            rect.right_bottom() + egui::vec2(-16.0, -22.0 - rows * 19.0),
            egui::Align2::RIGHT_BOTTOM,
            &line,
            24.0,
            color,
        );
    }

    // 목표
    let progress = match w.goal.kind {
        GoalKind::KillAll => format!("남은 적 {}", w.enemies_left()),
        GoalKind::Survive => format!("남은 시간 {:.0}초", (w.goal.seconds - w.time).max(0.0)),
        GoalKind::Reach => {
            let d = w.player.pos.distance(Vec3::from(w.goal.center));
            format!("목표까지 {d:.0}m")
        }
    };
    label(
        rect.center_top() + egui::vec2(0.0, 12.0),
        egui::Align2::CENTER_TOP,
        &format!("{} — {progress}", w.goal.text),
        16.0,
        text,
    );

    // 기록
    label(
        rect.left_top() + egui::vec2(12.0, 12.0),
        egui::Align2::LEFT_TOP,
        &w.log.join("\n"),
        14.0,
        text,
    );

    let banner = match w.state {
        State::Won => Some(("승리!", egui::Color32::from_rgb(255, 215, 90))),
        State::Lost => Some(("패배", egui::Color32::from_rgb(255, 110, 100))),
        State::Playing => None,
    };
    if let Some((title, color)) = banner {
        label(
            c + egui::vec2(0.0, -30.0),
            egui::Align2::CENTER_CENTER,
            title,
            48.0,
            color,
        );
        label(
            c + egui::vec2(0.0, 20.0),
            egui::Align2::CENTER_CENTER,
            "R 다시 · Esc 관찰",
            18.0,
            text,
        );
    } else if !v.locked {
        label(
            c + egui::vec2(0.0, 40.0),
            egui::Align2::CENTER_CENTER,
            "뷰를 누르면 마우스로 조준합니다",
            14.0,
            text,
        );
    }
}

fn install_korean_font(ctx: &egui::Context) -> String {
    let override_path = std::env::var_os("HT_UI_FONT").map(PathBuf::from);
    let candidates = override_path
        .iter()
        .cloned()
        .chain(KOREAN_FONT_CANDIDATES.iter().map(PathBuf::from));
    for path in candidates {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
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
        return format!("한글 폰트 — {}", path.display());
    }
    String::from("한글 폰트를 찾지 못함 — 한글이 네모로 표시됩니다 (HT_UI_FONT 로 지정 가능)")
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
        self.meshes = Some(Meshes { lit, glow, shadow });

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
        if self.mode == Some(Mode::Play) {
            self.lock_cursor(true);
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
        self.ui
            .as_mut()
            .is_some_and(|ui| ui.state.on_window_event(target.window(), event).consumed)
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
            let next = if self.mode == Some(Mode::Play) {
                Mode::Observe
            } else {
                Mode::Play
            };
            self.set_mode(next);
        }
        match self.mode {
            Some(Mode::Play) => {
                if pressed(KeyCode::Escape) {
                    self.set_mode(Mode::Observe);
                    return;
                }
                // R — 게임이 끝났으면 처음부터, 진행 중이면 재장전
                let over = self
                    .world
                    .as_ref()
                    .is_some_and(|w| w.state != crate::sim::State::Playing);
                if over && pressed(KeyCode::KeyR) {
                    self.rebuild_world();
                    return;
                }
                // 커서가 풀렸으면(창 밖으로 포커스를 잃었다 돌아옴) 뷰를 눌러 다시 잠근다
                if !self.cursor_locked && input.button_pressed(MouseButton::Left) {
                    self.lock_cursor(true);
                    return;
                }
                let axis = |pos, neg| f32::from(u8::from(key(pos))) - f32::from(u8::from(key(neg)));
                let (mx, my) = input.mouse_motion();
                let look = if self.cursor_locked {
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
                    jump: key(KeyCode::Space),
                    jump_pressed: pressed(KeyCode::Space),
                    sprint: key(KeyCode::ShiftLeft) || key(KeyCode::ShiftRight) || self.auto_sprint,
                    dodge: pressed(KeyCode::ControlLeft) || pressed(KeyCode::KeyC),
                    grapple: pressed(KeyCode::KeyE) || grapple_once,
                    fire: (self.cursor_locked && input.button_held(MouseButton::Left))
                        || self.auto_fire,
                    turn: -look * LOOK_SENSITIVITY,
                    select: digits.iter().position(|&d| pressed(d)),
                    reload: pressed(KeyCode::KeyR),
                    aim: (self.cursor_locked && input.button_held(MouseButton::Right))
                        || self.auto_aim,
                };
                if let Some(w) = self.world.as_mut() {
                    w.step(dt, &controls);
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
        self.view_cam = self.frame_camera(alpha);
        self.ensure_models();
        self.ensure_sky();
        self.joints.clear();
        // 필드 단위로 빌린다 — 아래에서 self.commands 를 고쳐 쓰므로
        let (baked, probes) = match &self.baked {
            Some((mesh, key, probes)) if *key == self.bake_key => (Some(*mesh), Some(probes)),
            _ => (None, None),
        };
        if let (Some(world), Some(project), Some(meshes)) =
            (self.world.as_ref(), self.project.as_ref(), self.meshes)
        {
            render::build(
                &render::Frame {
                    world,
                    spec: &project.spec,
                    camera: &self.view_cam,
                    playing: self.mode == Some(Mode::Play),
                    alpha,
                    viewport: self.viewport,
                    baked,
                    probes,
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
