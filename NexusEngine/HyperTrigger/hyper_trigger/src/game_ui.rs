//! 게임 UI — UI 디자이너가 만든 화면(`<프로젝트>/ui/`)을 `nexus-ui` 로 띄운다.
//!
//! | | |
//! |---|---|
//! | 파일 | 프로젝트의 `ui/` 가 먼저, 없는 파일만 `nexus_ui::builtin` |
//! | 값 | [`values`] 가 월드·설정을 카탈로그 이름으로 옮긴다 — UI 는 읽기만 한다 |
//! | 이벤트 | [`Command::parse`] 로 뜻을 읽고 `app.rs` 가 처리한다 |
//! | 화면 스택 | `main_menu` → `hud` (+ `scope` · `pause` · `settings` · `result`) |
//! | 크기 | 물리 픽셀 그대로. 4K 는 테마 배율 2, 아주 작은 뷰는 줄여 그린다 ([`fit`]) |
//!
//! 아직 게임에 없는 것(실드·레벨·경험치·크레딧·무기 등급)은 빈 값(0 · 1 · 「일반」)을 준다 — 지어내지 않는다.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use nexus_assets::Image;
use nexus_core::Vec3;
use nexus_render::{RenderCommand, Renderer, TextureId};
use nexus_ui::{
    Catalog, IMAGES_SUBDIR, PARTS_SUBDIR, Row, SCREEN_EXT, Screen, THEME_FILE, Theme, UI_DIR, Ui,
    UiEvent, UiInput, Value, ValueMap, Widget, WidgetKind, builtin, check_project,
    count_draw_calls,
};

use crate::perf::FrameStats;
use crate::settings::{CROSSHAIR_COLORS, Rgba, Settings};
use crate::sim::{State, World};
use crate::spec::{GameSpec, GoalKind};

/// 기록 문장에 쓰이는 글자 — 플레이 중에 글자판을 다시 굽지 않게 미리 넣는다.
const LOG_CHARS: &str =
    "처치 에게 쓰러졌다 자기 폭발에 추락했다 승리! 저장된 진행이 없어 새로 시작 초 m";

/// 월드맵용 기본 화면 — `(이름, 내용, 부품인가)`.
const WORLD_SCREENS: [(&str, &str, bool); 3] = [
    ("mission", include_str!("../ui/mission.ui.ron"), false),
    ("loadout", include_str!("../ui/loadout.ui.ron"), false),
    (
        "mission_row",
        include_str!("../ui/parts/mission_row.ui.ron"),
        true,
    ),
];

/// 월드맵이 더한 목록과 이벤트 — 예전 카탈로그 파일에 없으면 채운다.
fn extend_catalog(c: &mut Catalog) {
    use nexus_ui::ValueType::{Bool, Int, Text};
    let field = |(name, ty): (&str, nexus_ui::ValueType)| nexus_ui::FieldDef {
        name: name.to_owned(),
        ty,
        label: String::new(),
    };
    type Fields = &'static [(&'static str, nexus_ui::ValueType)];
    let lists: [(&str, &str, Fields); 2] = [
        (
            "missions",
            "출격할 수 있는 지역",
            &[("slot", Int), ("name", Text), ("detail", Text)],
        ),
        (
            "arsenal",
            "가진 무기 전부",
            &[
                ("slot", Int),
                ("name", Text),
                ("selected", Bool),
                ("ammo", Int),
                ("magazine", Int),
            ],
        ),
    ];
    for (name, label, fields) in lists {
        if c.list_def(name).is_none() {
            c.lists.push(nexus_ui::ListDef {
                name: name.to_owned(),
                label: label.to_owned(),
                fields: fields.iter().copied().map(field).collect(),
                sample: Vec::new(),
            });
        }
    }
    if c.event_def("travel").is_none() {
        c.events.push(nexus_ui::EventDef {
            name: String::from("travel"),
            label: String::from("출격"),
            args: vec![nexus_ui::ArgDef {
                name: String::from("slot"),
                ty: Int,
                label: String::new(),
            }],
        });
    }
}

/// 디스크(또는 내장)에서 읽은 UI 한 벌.
struct Assets {
    theme: Theme,
    catalog: Catalog,
    screens: BTreeMap<String, Screen>,
    parts: BTreeMap<String, Screen>,
    images: BTreeMap<String, Image>,
    /// 못 읽은 파일과 바인딩 검사 결과.
    problems: Vec<String>,
}

/// `dir` 안에서 이름이 `ext` 로 끝나는 파일 — `(ext 를 뺀 이름, 경로)`.
fn files(dir: &Path, ext: &str) -> Vec<(String, PathBuf)> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let id = path.file_name()?.to_str()?.strip_suffix(ext)?.to_owned();
            Some((id, path))
        })
        .collect()
}

impl Assets {
    fn load(project: &Path) -> Self {
        let mut a = Self {
            theme: builtin::default_theme(),
            catalog: Catalog::hypertrigger_default(),
            screens: builtin::default_screens(),
            parts: builtin::default_parts(),
            images: builtin::default_images(),
            problems: Vec::new(),
        };
        // 월드맵용 화면 — 프로젝트에 같은 이름이 있으면 아래에서 덮인다
        for (id, text, part) in WORLD_SCREENS {
            let screen = Screen::from_ron(text).expect("내장 화면");
            if part { &mut a.parts } else { &mut a.screens }.insert(id.to_owned(), screen);
        }
        let dir = project.join(UI_DIR);
        let mut problems = Vec::new();
        let mut fail = |path: &Path, e: String| problems.push(format!("{}: {e}", path.display()));

        let path = dir.join(THEME_FILE);
        if let Ok(text) = std::fs::read_to_string(&path) {
            match Theme::from_ron(&text) {
                Ok(t) => a.theme = t,
                Err(e) => fail(&path, e.to_string()),
            }
        }
        let path = dir.join("catalog.json");
        if let Ok(text) = std::fs::read_to_string(&path) {
            match Catalog::from_json(&text) {
                Ok(c) => a.catalog = c,
                Err(e) => fail(&path, e.to_string()),
            }
        }
        for (from, into) in [
            (dir.clone(), &mut a.screens),
            (dir.join(PARTS_SUBDIR), &mut a.parts),
        ] {
            for (id, path) in files(&from, SCREEN_EXT) {
                let read = std::fs::read_to_string(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|t| Screen::from_ron(&t).map_err(|e| e.to_string()));
                match read {
                    Ok(s) => {
                        into.insert(id, s);
                    }
                    Err(e) => fail(&path, e),
                }
            }
        }
        for (id, path) in files(&dir.join(IMAGES_SUBDIR), ".png") {
            let read = std::fs::read(&path)
                .map_err(|e| e.to_string())
                .and_then(|b| Image::decode_png(&b).map_err(|e| e.to_string()));
            match read {
                Ok(img) => {
                    a.images
                        .insert(format!("{UI_DIR}/{IMAGES_SUBDIR}/{id}.png"), img);
                }
                Err(e) => fail(&path, e),
            }
        }

        extend_catalog(&mut a.catalog);
        let keys: BTreeSet<String> = a.images.keys().cloned().collect();
        let report = check_project(&a.screens, &a.parts, &a.catalog, &a.theme, &keys);
        problems.extend(
            report
                .issues
                .iter()
                .map(|i| format!("[{:?}] {}: {}", i.severity, i.screen, i.message)),
        );
        a.problems = problems;
        a
    }
}

/// UI 이벤트의 뜻.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    StartGame,
    LoadGame,
    QuitGame,
    Resume,
    Restart,
    Pause,
    Observe,
    /// 0 부터.
    SelectWeapon(usize),
    /// 출격 화면의 몇째 지역 (0 부터).
    Travel(usize),
    /// 다음(1)·이전(-1) 무기.
    StepWeapon(i64),
    OpenScreen(String),
    CloseScreen,
    CycleDisplayMode(i64),
    CycleResolution(i64),
    StepMouseSens(f32),
    StepAdsSens(f32),
    CycleCrosshairColor(i64),
    StepCrosshairGap(f32),
    ToggleCrosshairDot,
    ResetSettings,
    ApplySettings,
}

impl Command {
    /// 이름과 인자를 읽는다. 모르는 이름이거나 인자가 틀리면 `None`.
    #[must_use]
    pub fn parse(ev: &UiEvent) -> Option<Self> {
        let number = || ev.args.first().and_then(Value::as_f64);
        let int = || number().map(|v| v as i64);
        let float = || number().map(|v| v as f32);
        Some(match ev.name.as_str() {
            "start_game" => Self::StartGame,
            "load_game" => Self::LoadGame,
            "quit_game" => Self::QuitGame,
            "resume" => Self::Resume,
            "restart" => Self::Restart,
            "pause" => Self::Pause,
            "quit_to_observe" => Self::Observe,
            "select_weapon" => Self::SelectWeapon(usize::try_from(int()? - 1).ok()?),
            "travel" => Self::Travel(usize::try_from(int()? - 1).ok()?),
            "next_weapon" => Self::StepWeapon(1),
            "prev_weapon" => Self::StepWeapon(-1),
            "open_screen" => Self::OpenScreen(ev.args.first()?.as_str()?.to_owned()),
            "close_screen" => Self::CloseScreen,
            "cycle_display_mode" => Self::CycleDisplayMode(int()?),
            "cycle_resolution" => Self::CycleResolution(int()?),
            "step_mouse_sens" => Self::StepMouseSens(float()?),
            "step_ads_sens" => Self::StepAdsSens(float()?),
            "cycle_crosshair_color" => Self::CycleCrosshairColor(int()?),
            "step_crosshair_gap" => Self::StepCrosshairGap(float()?),
            "toggle_crosshair_dot" => Self::ToggleCrosshairDot,
            "reset_settings" => Self::ResetSettings,
            "apply_settings" => Self::ApplySettings,
            _ => return None,
        })
    }
}

/// 조준점 모양 — 설정에서 온다.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Reticle {
    color: Rgba,
    gap: f32,
    dot: bool,
}

impl Reticle {
    fn of(s: &Settings) -> Self {
        Self {
            color: CROSSHAIR_COLORS[s.crosshair_color].1,
            gap: s.crosshair_gap as f32,
            dot: s.crosshair_dot,
        }
    }

    /// 화면의 조준점 위젯에 입힌다. 설정 화면 미리보기의 벌어짐은 `crosshair_gap_ratio` 에 묶여 있어 색만 바꾼다.
    fn paint(self, widgets: &mut [Widget]) {
        for w in widgets {
            match (w.id.as_str(), &mut w.kind) {
                (
                    "crosshair",
                    WidgetKind::Crosshair {
                        color, gap, dot, ..
                    },
                ) => {
                    *color = self.color;
                    *gap = self.gap;
                    *dot = self.dot;
                }
                ("xhair_preview_reticle", WidgetKind::Crosshair { color, .. })
                | ("xhair_preview_dot", WidgetKind::Fill { color, .. }) => *color = self.color,
                _ => {}
            }
            self.paint(&mut w.children);
        }
    }
}

/// `source` 를 보여 주는 목록의 최대 줄 수 (없으면 `None`).
fn list_rows(widgets: &[Widget], source: &str) -> Option<usize> {
    widgets.iter().find_map(|w| match &w.kind {
        WidgetKind::List {
            source: s,
            max_items: Some(n),
            ..
        } if s == source => Some(*n as usize),
        _ => list_rows(&w.children, source),
    })
}

/// 뷰 크기에 맞는 `(테마에 곱할 정수 배율, 그린 뒤 줄이는 배율)`.
///
/// 렌더러가 텍스처를 최근접으로 읽어 소수 배율은 글자가 깨진다 — 키우는 것은 정수 배율로 글자를 다시
/// 굽고, 줄이는 것은 설정 화면(640×564)이 안 들어가는 작은 뷰에서만 한다.
#[must_use]
pub fn fit(w: f32, h: f32) -> (u32, f32) {
    let up = (w / 1920.0).min(h / 1080.0).round().max(1.0);
    let down = (w / 680.0).min(h / 580.0).clamp(0.3, 1.0);
    (up as u32, down)
}

/// 게임 UI — 화면 스택과 그 재료.
#[derive(Debug)]
pub struct GameUi {
    ui: Ui,
    catalog: Catalog,
    screens: BTreeMap<String, Screen>,
    /// 아직 GPU 에 올리지 않은 그림.
    pending: BTreeMap<String, Image>,
    textures: BTreeMap<String, TextureId>,
    base_scale: u32,
    reticle: Reticle,
    glyphs_failed: bool,
    /// 마지막 프레임의 드로우 콜과 CPU 시간 (ms) — 성능 표시용 (예산: 20 · 0.30).
    pub cost: (usize, f32),
}

impl GameUi {
    /// 프로젝트의 UI 를 읽는다. 둘째 값은 알릴 문제들. GPU 에는 [`prepare`](Self::prepare) 가 올린다.
    #[must_use]
    pub fn load(project: &Path, spec: &GameSpec, settings: &Settings) -> (Self, Vec<String>) {
        let a = Assets::load(project);
        let mut ui = Ui::new(a.theme);
        match korean_font(&ui.theme().font.candidates) {
            Some((_, bytes)) => ui.set_font_bytes(bytes),
            None => eprintln!("게임 UI 글꼴을 찾지 못함 (HT_UI_FONT 로 지정 가능)"),
        }
        ui.set_parts(a.parts);
        ui.note_text(LOG_CHARS);
        let mut this = Self {
            base_scale: ui.theme().scale.max(1),
            ui,
            catalog: a.catalog,
            screens: a.screens,
            pending: a.images,
            textures: BTreeMap::new(),
            reticle: Reticle::of(settings),
            glyphs_failed: false,
            cost: (0, 0.0),
        };
        this.note_spec(spec);
        (this, a.problems)
    }

    /// 디자이너가 고친 파일을 다시 읽는다 — 열려 있는 화면은 그대로 두고 내용만 바꾼다.
    pub fn reload(&mut self, project: &Path, spec: &GameSpec, settings: &Settings) -> Vec<String> {
        let (next, problems) = Self::load(project, spec, settings);
        // 글자판은 `Ui` 안에 있어 밖에서 풀 수 없다 — 옛 `Ui` 를 살려 재료만 갈아 끼운다
        self.ui.set_theme(next.ui.theme().clone());
        self.ui.set_parts(next.ui.parts().clone());
        self.base_scale = next.base_scale;
        self.catalog = next.catalog;
        self.screens = next.screens;
        self.pending = next.pending;
        self.reticle = next.reticle;
        self.glyphs_failed = false;
        self.refresh_open();
        problems
    }

    /// 명세의 글자를 미리 글자판에 넣는다 — 플레이 중 처음 보는 이름으로 끊기지 않게.
    pub fn note_spec(&mut self, spec: &GameSpec) {
        self.ui.note_text(&spec.goal.text);
        for w in &spec.weapons {
            self.ui.note_text(&w.name);
        }
        for e in &spec.enemies {
            self.ui.note_text(&e.name);
        }
    }

    /// 맵에 적힌 글자를 미리 글자판에 넣는다.
    pub fn note_place(&mut self, place: &crate::sim::Place) {
        self.ui
            .note_text("0123456789/ × m · 거점 진입 제압 출격 콘솔에서 지역을 고른다 준비 중");
        self.ui.note_text(&place.objective);
        for text in place
            .camps
            .iter()
            .map(|c| &c.name)
            .chain(place.regions.iter().map(|r| &r.name))
            .chain(place.interacts.iter().map(|i| &i.label))
            .chain(place.missions.iter().flat_map(|m| [&m.name, &m.detail]))
        {
            self.ui.note_text(text);
        }
    }

    fn styled(&self, id: &str) -> Option<Screen> {
        let mut screen = self.screens.get(id)?.clone();
        self.reticle.paint(&mut screen.widgets);
        Some(screen)
    }

    fn refresh_open(&mut self) {
        let ids: Vec<String> = self.ui.stack_ids().into_iter().map(str::to_owned).collect();
        for id in ids {
            if let Some(screen) = self.styled(&id) {
                self.ui.replace_screen(&id, screen);
            }
        }
    }

    /// 조준점 설정을 입힌다 (바뀌었을 때만 열린 화면을 고친다).
    pub fn set_reticle(&mut self, settings: &Settings) {
        let next = Reticle::of(settings);
        if next != self.reticle {
            self.reticle = next;
            self.refresh_open();
        }
    }

    /// 화면을 맨 위에 연다. 없는 화면이면 `false`.
    pub fn open(&mut self, id: &str) -> bool {
        let Some(screen) = self.styled(id) else {
            return false;
        };
        self.ui.push(id, screen);
        true
    }

    /// 이 화면만 남긴다.
    pub fn show_only(&mut self, id: &str) {
        self.ui.clear();
        self.open(id);
    }

    pub fn close_top(&mut self) {
        self.ui.pop();
    }

    pub fn clear(&mut self) {
        self.ui.clear();
    }

    /// 맨 위 화면.
    #[must_use]
    pub fn top(&self) -> Option<&str> {
        self.ui.top().map(|(id, _)| id)
    }

    #[must_use]
    pub fn is_open(&self, id: &str) -> bool {
        self.ui.stack_ids().contains(&id)
    }

    /// 전투 위에 얹는 화면(조준경·결과)을 월드 상태에 맞춘다.
    pub fn sync(&mut self, state: State, scoped: bool) {
        match self.top() {
            // 결과를 보는 중에 게임이 다시 세워졌다 (되돌리기·생성 완료)
            Some("result") if state == State::Playing => self.close_top(),
            Some("scope") if !scoped || state != State::Playing => self.close_top(),
            _ => {}
        }
        if self.top() == Some("hud") {
            if state != State::Playing {
                self.open("result");
            } else if scoped {
                self.open("scope");
            }
        }
    }

    #[must_use]
    pub fn wants_pause(&self) -> bool {
        self.ui.wants_pause()
    }

    #[must_use]
    pub fn wants_cursor(&self) -> bool {
        self.ui.wants_cursor()
    }

    /// 전투 화면의 목록 줄 수 — `(무기, 기록)`.
    #[must_use]
    pub fn hud_rows(&self) -> (usize, usize) {
        let rows = |source| {
            self.screens
                .get("hud")
                .and_then(|s| list_rows(&s.widgets, source))
                .unwrap_or(usize::MAX)
        };
        (rows("weapons"), rows("log"))
    }

    /// 그림을 올리고 글자판을 맞춘다. **프레임 바깥에서** 부른다.
    pub fn prepare(&mut self, renderer: &mut dyn Renderer, view: (f32, f32), values: &ValueMap) {
        for (path, img) in std::mem::take(&mut self.pending) {
            match renderer.load_texture(&img.desc(&path)) {
                Ok(tex) => {
                    self.ui
                        .register_texture(path.clone(), tex, (img.width(), img.height()));
                    if let Some(old) = self.textures.insert(path, tex) {
                        let _ = renderer.unload_texture(old);
                    }
                }
                Err(e) => eprintln!("UI 그림 {path} 을 올리지 못함 — {e}"),
            }
        }
        if self.ui.top().is_none() {
            return;
        }
        let scale = self.base_scale * fit(view.0, view.1).0;
        if self.ui.theme().scale != scale {
            let mut theme = self.ui.theme().clone();
            theme.scale = scale;
            self.ui.set_theme(theme);
        }
        self.ui.note_catalog_values(&self.catalog, values);
        if !self.glyphs_failed
            && let Err(e) = self.ui.ensure_glyphs(renderer)
        {
            // 매 프레임 되풀이해 실패하지 않게 한 번만
            self.glyphs_failed = true;
            eprintln!("UI 글자를 굽지 못함 — {e}");
        }
    }

    /// 한 프레임 — 그리기 명령을 덧붙이고 눌린 버튼들을 돌려준다. `input` 의 커서는 뷰 기준 물리 픽셀.
    pub fn frame(
        &mut self,
        view: (f32, f32),
        values: &ValueMap,
        mut input: UiInput,
        dt: f32,
        out: &mut Vec<RenderCommand>,
    ) -> Vec<Command> {
        let shrink = fit(view.0, view.1).1;
        input.cursor = input.cursor.map(|c| c / shrink);
        let from = out.len();
        let started = Instant::now();
        self.ui
            .frame((view.0 / shrink, view.1 / shrink), values, &input, dt, out);
        if shrink < 1.0 {
            for cmd in &mut out[from..] {
                if let RenderCommand::DrawRect { center, size, .. } = cmd {
                    *center *= shrink;
                    *size *= shrink;
                }
            }
        }
        self.cost = (
            count_draw_calls(&out[from..]),
            started.elapsed().as_secs_f32() * 1000.0,
        );
        self.ui
            .drain_events()
            .iter()
            .filter_map(|ev| {
                let cmd = Command::parse(ev);
                if cmd.is_none() {
                    eprintln!(
                        "모르는 UI 이벤트 — {} {:?} ({})",
                        ev.name, ev.args, ev.screen
                    );
                }
                cmd
            })
            .collect()
    }
}

/// 한글 글꼴 파일 — `HT_UI_FONT` → `extra`(테마가 지정) → 흔한 자리.
#[must_use]
pub fn korean_font(extra: &[String]) -> Option<(PathBuf, Vec<u8>)> {
    /// WorldEditor 와 같다.
    const CANDIDATES: &[&str] = &[
        "C:/Windows/Fonts/malgun.ttf",
        "/usr/share/fonts/truetype/nanum/NanumGothic.ttf",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/google-noto-sans-cjk-fonts/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/nanum/NanumGothic.ttf",
        "/System/Library/Fonts/AppleSDGothicNeo.ttc",
    ];
    std::env::var_os("HT_UI_FONT")
        .map(PathBuf::from)
        .into_iter()
        .chain(extra.iter().map(PathBuf::from))
        .chain(CANDIDATES.iter().map(PathBuf::from))
        .find_map(|path| std::fs::read(&path).ok().map(|bytes| (path, bytes)))
}

/// 값을 만드는 재료.
#[derive(Clone, Copy, Debug)]
pub struct Source<'a> {
    pub world: &'a World,
    /// 설정 화면에서는 고치는 중인 사본.
    pub settings: &'a Settings,
    pub stats: Option<FrameStats>,
    pub playing: bool,
    pub scoped: bool,
    /// [`GameUi::hud_rows`].
    pub rows: (usize, usize),
}

/// 카탈로그의 값·목록을 채운다.
#[must_use]
pub fn values(s: &Source<'_>) -> ValueMap {
    let mut m = ValueMap::default();
    let w = s.world;
    let p = &w.player;
    let int = |v: usize| Value::Int(v as i64);
    let float = |v: f32| Value::Float(f64::from(v));
    let text = |v: &str| Value::Text(v.to_owned());

    let health = p.health.max(0);
    m.set("health", Value::Int(i64::from(health)));
    m.set("max_health", Value::Int(i64::from(p.max_health)));
    m.set(
        "health_ratio",
        Value::ratio(health as f32 / p.max_health.max(1) as f32),
    );
    // 아직 게임에 없는 것들
    for (name, v) in [
        ("shield", 0),
        ("max_shield", 0),
        ("level", 1),
        ("credits", 0),
    ] {
        m.set(name, Value::Int(v));
    }
    m.set("shield_ratio", Value::ratio(0.0));
    m.set("xp_ratio", Value::ratio(0.0));
    m.set("weapon_rarity", text("일반"));

    let weapon = w.weapon();
    let magazine = weapon.map_or(0, |wp| wp.magazine);
    let ammo = |i: usize| p.ammo.get(i).copied().unwrap_or(0);
    let reloading = p.reload > 0.0;
    m.set("ammo", Value::Int(i64::from(ammo(p.weapon))));
    m.set("magazine", Value::Int(i64::from(magazine)));
    m.set("has_magazine", Value::Bool(magazine > 0));
    m.set("reloading", Value::Bool(reloading));
    m.set(
        "reload_ratio",
        Value::ratio(if reloading {
            1.0 - p.reload / p.reload_total.max(1e-3)
        } else {
            0.0
        }),
    );
    m.set("weapon_name", text(weapon.map_or("", |wp| &wp.name)));
    m.set("weapon_slot", int(p.weapon + 1));

    let time_left = match w.goal.kind {
        GoalKind::Survive => (w.goal.seconds - w.time).max(0.0),
        _ => 0.0,
    };
    let distance = match w.goal.kind {
        GoalKind::Reach => p.pos.distance(Vec3::from(w.goal.center)),
        _ => 0.0,
    };
    // 전투 화면에는 남은 적 수 자리만 있다 — 시간·거리 목표는 임무 문구에 붙인다
    let objective = match w.goal.kind {
        GoalKind::KillAll => w.goal.text.clone(),
        GoalKind::Survive => format!("{} · {time_left:.0}초", w.goal.text),
        GoalKind::Reach => format!("{} · {distance:.0}m", w.goal.text),
    };
    m.set("objective_text", Value::Text(objective));
    m.set("enemies_left", int(w.enemies_left()));
    m.set("time_left", float(time_left));
    m.set("distance_left", float(distance));
    m.set("hit_marker", Value::Bool(p.hit_marker > 0.0));
    m.set("hurt_ratio", Value::ratio(p.hurt / crate::sim::HURT_TIME));
    m.set("aim_ratio", Value::ratio(p.aim));
    m.set("scoped", Value::Bool(s.scoped));
    m.set(
        "game_state",
        text(match w.state {
            State::Playing => "playing",
            State::Won => "won",
            State::Lost => "lost",
        }),
    );
    m.set("won", Value::Bool(w.state == State::Won));
    m.set("lost", Value::Bool(w.state == State::Lost));
    m.set("mode", text(if s.playing { "play" } else { "observe" }));
    m.set("fps", float(s.stats.map_or(0.0, |f| f.fps)));
    m.set("frame_ms", float(s.stats.map_or(0.0, |f| f.avg_ms)));

    let c = s.settings;
    let (rw, rh) = c.resolution;
    m.set("display_mode", text(c.display_mode.label()));
    m.set("resolution_label", Value::Text(format!("{rw} × {rh}")));
    m.set("mouse_sens", float(c.mouse_sens));
    m.set("mouse_sens_ratio", Value::ratio(c.mouse_ratio()));
    m.set("ads_sens", float(c.ads_sens));
    m.set("ads_sens_ratio", Value::ratio(c.ads_ratio()));
    m.set(
        "crosshair_color_name",
        text(CROSSHAIR_COLORS[c.crosshair_color].0),
    );
    m.set("crosshair_gap_px", Value::Int(i64::from(c.crosshair_gap)));
    m.set("crosshair_gap_ratio", Value::ratio(c.gap_ratio()));
    m.set("crosshair_dot", Value::Bool(c.crosshair_dot));
    m.set(
        "crosshair_dot_label",
        text(if c.crosshair_dot { "켜짐" } else { "꺼짐" }),
    );

    let row = |fields: Vec<(&str, Value)>| -> Row {
        fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
    };
    // 목록은 앞에서부터 줄 수만큼만 보인다 — 든 무기가 늘 들어오게 창을 옮긴다
    let first = window_start(p.weapon, s.rows.0, w.weapons.len());
    let arsenal: Vec<Row> = w
        .weapons
        .iter()
        .enumerate()
        .map(|(i, wp)| {
            row(vec![
                ("name", text(&wp.name)),
                ("slot", int(i + 1)),
                ("selected", Value::Bool(i == p.weapon)),
                ("ammo", Value::Int(i64::from(ammo(i)))),
                ("magazine", Value::Int(i64::from(wp.magazine))),
            ])
        })
        .collect();
    let weapons = arsenal.iter().skip(first).take(s.rows.0).cloned().collect();
    m.set_list("weapons", weapons);
    m.set_list("arsenal", arsenal);
    let missions = w
        .place
        .missions
        .iter()
        .enumerate()
        .map(|(i, to)| {
            row(vec![
                ("slot", int(i + 1)),
                ("name", text(&to.name)),
                ("detail", text(&to.detail)),
            ])
        })
        .collect();
    m.set_list("missions", missions);
    let log = w
        .log
        .iter()
        .skip(w.log.len().saturating_sub(s.rows.1))
        .map(|l| {
            row(vec![
                ("text", text(&l.text)),
                ("age", float((w.time - l.at).max(0.0))),
            ])
        })
        .collect();
    m.set_list("log", log);
    m
}

/// `rows` 줄짜리 창이 `selected` 를 담도록 하는 첫 번호.
fn window_start(selected: usize, rows: usize, len: usize) -> usize {
    selected
        .saturating_sub(rows / 2)
        .min(len.saturating_sub(rows))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_core::Vec2;
    use nexus_ui::ValueSource as _;

    fn sample() -> PathBuf {
        crate::project::sample().expect("projects/sample 이 저장소에 있다")
    }

    fn ui() -> (GameUi, World, Settings) {
        let (spec, settings) = (GameSpec::starter(), Settings::default());
        let (ui, problems) = GameUi::load(&sample(), &spec, &settings);
        assert!(problems.is_empty(), "{problems:#?}");
        (ui, World::from_spec(&spec, 1), settings)
    }

    fn source<'a>(world: &'a World, settings: &'a Settings, rows: (usize, usize)) -> Source<'a> {
        Source {
            world,
            settings,
            stats: None,
            playing: true,
            scoped: false,
            rows,
        }
    }

    #[test]
    fn the_sample_ui_loads_clean_and_every_event_has_a_handler() {
        let (ui, ..) = ui();
        for screen in ui.screens.values() {
            for name in screen.events() {
                assert!(ui.catalog.event_def(&name).is_some(), "{name}");
            }
        }
        for def in &ui.catalog.events {
            let ev = UiEvent {
                name: def.name.clone(),
                args: def
                    .args
                    .iter()
                    .map(|a| match a.ty {
                        nexus_ui::ValueType::Text => Value::Text(String::from("settings")),
                        _ => Value::Int(1),
                    })
                    .collect(),
                screen: String::new(),
                widget_id: String::new(),
            };
            assert!(Command::parse(&ev).is_some(), "{}", def.name);
        }
    }

    #[test]
    fn every_catalog_value_and_field_is_supplied_with_the_right_type() {
        let (ui, mut world, settings) = ui();
        world.say(String::from("기록"));
        world.place.missions.push(crate::sim::place::Mission {
            map: String::from("wasteland"),
            name: String::from("황무지"),
            detail: String::from("384 × 384m"),
        });
        let m = values(&source(&world, &settings, ui.hud_rows()));
        for def in &ui.catalog.values {
            let v = m.value(&def.name).unwrap_or_else(|| panic!("{}", def.name));
            assert!(v.matches_type(def.ty), "{}", def.name);
        }
        for def in &ui.catalog.lists {
            let row = &m.list(&def.name).expect("목록")[0];
            for f in &def.fields {
                assert!(row[&f.name].matches_type(f.ty), "{}.{}", def.name, f.name);
            }
        }
    }

    #[test]
    fn the_weapon_list_follows_the_selected_weapon() {
        assert_eq!(window_start(0, 3, 5), 0);
        assert_eq!(window_start(2, 3, 5), 1);
        assert_eq!(window_start(4, 3, 5), 2);
        assert_eq!(window_start(1, 3, 2), 0);
        assert_eq!(window_start(4, usize::MAX, 5), 0);
        let (ui, mut world, settings) = ui();
        world.player.weapon = world.weapons.len() - 1;
        let m = values(&source(&world, &settings, ui.hud_rows()));
        let rows = m.list("weapons").unwrap();
        assert_eq!(rows.len(), ui.hud_rows().0);
        assert_eq!(rows.last().unwrap()["selected"], Value::Bool(true));
    }

    /// `id` 위젯을 누르고 뗀다.
    fn click(ui: &mut GameUi, m: &ValueMap, id: &str) -> Vec<Command> {
        let view = (1280.0, 720.0);
        let screen = ui.ui.top().unwrap().1.clone();
        let laid = ui.ui.layout_screen(&screen, m, view, None);
        let at = laid
            .iter()
            .find(|l| l.widget_id == id)
            .unwrap()
            .rect
            .center();
        let input = UiInput {
            cursor: Some(Vec2::new(at.x, at.y)),
            left_pressed: true,
            left_released: true,
            ..UiInput::default()
        };
        ui.frame(view, m, input, 0.016, &mut Vec::new())
    }

    #[test]
    fn buttons_on_the_real_screens_give_commands() {
        let (mut ui, world, settings) = ui();
        let m = values(&source(&world, &settings, ui.hud_rows()));
        for (screen, widget, want) in [
            ("main_menu", "btn_start_game", Command::StartGame),
            (
                "main_menu",
                "btn_menu_settings",
                Command::OpenScreen(String::from("settings")),
            ),
            ("main_menu", "btn_quit_game", Command::QuitGame),
            ("pause", "btn_resume", Command::Resume),
            (
                "pause",
                "btn_open_settings",
                Command::OpenScreen(String::from("settings")),
            ),
            ("settings", "btn_sens_down", Command::StepMouseSens(-0.1)),
            ("settings", "btn_mode_prev", Command::CycleDisplayMode(-1)),
            ("settings", "btn_settings_apply", Command::ApplySettings),
        ] {
            ui.show_only("hud");
            assert!(!ui.wants_pause() && !ui.wants_cursor());
            ui.open(screen);
            assert!(ui.wants_pause() && ui.wants_cursor());
            assert_eq!(click(&mut ui, &m, widget), [want], "{widget}");
        }
    }

    #[test]
    fn scope_and_result_follow_the_world() {
        let (mut ui, ..) = ui();
        ui.show_only("hud");
        ui.sync(State::Playing, true);
        assert_eq!(ui.top(), Some("scope"));
        ui.sync(State::Playing, false);
        assert_eq!(ui.top(), Some("hud"));
        ui.sync(State::Playing, true);
        ui.sync(State::Won, true);
        assert_eq!(ui.ui.stack_ids(), ["hud", "result"]);
        ui.sync(State::Playing, false);
        assert_eq!(ui.ui.stack_ids(), ["hud"]);
        // 메뉴가 떠 있으면 그대로
        ui.show_only("main_menu");
        ui.sync(State::Won, true);
        assert_eq!(ui.top(), Some("main_menu"));
    }

    #[test]
    fn crosshair_settings_reach_open_screens() {
        fn look(widgets: &[Widget], id: &str) -> Option<(Rgba, f32, bool)> {
            widgets.iter().find_map(|w| match &w.kind {
                WidgetKind::Crosshair {
                    color, gap, dot, ..
                } if w.id == id => Some((*color, *gap, *dot)),
                _ => look(&w.children, id),
            })
        }
        let (mut ui, _, mut settings) = ui();
        ui.show_only("hud");
        settings.cycle_crosshair_color(2);
        settings.crosshair_gap = 9;
        settings.crosshair_dot = false;
        ui.set_reticle(&settings);
        let red = CROSSHAIR_COLORS[2].1;
        let hud = &ui.ui.top().unwrap().1.widgets;
        assert_eq!(look(hud, "crosshair"), Some((red, 9.0, false)));
        ui.open("settings");
        let preview = look(&ui.ui.top().unwrap().1.widgets, "xhair_preview_reticle");
        assert_eq!(preview.unwrap().0, red);
    }

    #[test]
    fn scale_grows_in_whole_steps_and_shrinks_only_when_tight() {
        assert_eq!(fit(1230.0, 870.0), (1, 1.0));
        assert_eq!(fit(1920.0, 1080.0), (1, 1.0));
        assert_eq!(fit(3840.0, 2160.0), (2, 1.0));
        assert!(fit(500.0, 400.0).1 < 1.0);
    }
}
