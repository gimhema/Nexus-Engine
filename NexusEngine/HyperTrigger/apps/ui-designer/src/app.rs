//! 독립 UI 디자이너 앱 — `nexus-ui` + `nexus-render-wgpu` 미리보기와 egui 편집 도구.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use nexus_assets::Image;
use nexus_core::Vec2;
use nexus_platform::{App, Input, KeyCode, WindowEvent, WindowTarget};
use nexus_render::{
    DEPTH_LAYER, DrawLayer, FrameStatus, QuadBlend, RenderCommand, RenderError, Renderer, Space,
    TextureId, UvRect,
};
use nexus_render_wgpu::{TextureCarry, UiFrame, WgpuRenderer, egui};
use nexus_ui::{
    CheckReport, DrawOptions, FallbackMetrics, GenSpec, LayoutEngine, Rect, Screen, SkinRole,
    Theme, Ui, UiEvent, UiInput, Value, ValueMap, ValueSource, Widget, check_layout_for_resolution,
    check_project, count_draw_calls, skin_from_picture,
};

use crate::file_dialog::{DialogKind, FileDialog};
use crate::panels;
use crate::tree_ops::{self, AlignOp, History, Snapshot};
use crate::workspace::{self, ImageGenJob, UiWorkspace};

/// 해상도 프리셋 (요구사항 7.1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ResolutionPreset {
    P1080,
    #[default]
    P720,
    P1440,
    UltraWide,
    Portrait,
    FitWindow,
}

impl ResolutionPreset {
    pub const ALL: [Self; 6] = [
        Self::P720,
        Self::P1080,
        Self::P1440,
        Self::UltraWide,
        Self::Portrait,
        Self::FitWindow,
    ];

    /// 레이아웃 검사에 쓰는 5가지 고정 해상도 프리셋.
    pub const CHECK_PRESETS: [(&'static str, (f32, f32)); 5] = [
        ("720p", (1280.0, 720.0)),
        ("1080p", (1920.0, 1080.0)),
        ("1440p", (2560.0, 1440.0)),
        ("21:9", (2560.0, 1080.0)),
        ("세로 창", (720.0, 1280.0)),
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::P720 => "720p (1280×720)",
            Self::P1080 => "1080p (1920×1080)",
            Self::P1440 => "1440p (2560×1440)",
            Self::UltraWide => "울트라와이드 21:9 (2560×1080)",
            Self::Portrait => "세로 창 (720×1280)",
            Self::FitWindow => "창 맞춤",
        }
    }

    #[must_use]
    pub fn size(self, fit: (f32, f32)) -> (f32, f32) {
        match self {
            Self::P720 => (1280.0, 720.0),
            Self::P1080 => (1920.0, 1080.0),
            Self::P1440 => (2560.0, 1440.0),
            Self::UltraWide => (2560.0, 1080.0),
            Self::Portrait => (720.0, 1280.0),
            Self::FitWindow => (fit.0.max(320.0), fit.1.max(240.0)),
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "720p" => Some(Self::P720),
            "1080p" => Some(Self::P1080),
            "1440p" => Some(Self::P1440),
            "21:9" | "ultrawide" => Some(Self::UltraWide),
            "portrait" | "세로" => Some(Self::Portrait),
            "fit" => Some(Self::FitWindow),
            _ => None,
        }
    }
}

/// 왼쪽 패널 탭.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LeftTab {
    #[default]
    Screens,
    Parts,
}

/// 오른쪽 패널 탭.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RightTab {
    #[default]
    Inspector,
    ThemeSkins,
    PreviewTest,
}

/// 검사 창 필터.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CheckFilter {
    #[default]
    All,
    Errors,
    Warnings,
}

/// 캔버스 끌어 옮기기 / 크기 바꾸기 상태.
#[derive(Clone, Debug)]
pub struct CanvasDrag {
    pub id: String,
    pub resize: bool,
    pub from_virtual: Vec2,
    pub start_pos: (i32, i32),
    pub start_size: (u32, u32),
}

/// 눌러 보기 모드 이벤트 기록 한 줄.
#[derive(Clone, Debug)]
pub struct EventRecord {
    pub seq: u64,
    pub screen: String,
    pub widget_id: String,
    pub call: String,
}

/// 캔버스 영역 정보 (물리 픽셀 및 가상 해상도).
#[derive(Clone, Copy, Debug, Default)]
pub struct CanvasLayout {
    /// 실제 UI 가 그려지는 fitted 물리 뷰포트 `[x, y, w, h]`.
    pub viewport_px: [u32; 4],
    /// 가상 UI 해상도 `(w, h)`.
    pub virtual_size: (f32, f32),
    /// `viewport_px.w / virtual_size.0`.
    pub fit_scale: f32,
}

/// 편집 도구에서 요청하는 사이드 이펙트.
#[derive(Debug, Default)]
pub struct PendingOps {
    pub open_dialog: Option<DialogKind>,
    pub clear_bg: bool,
    pub save_current: bool,
    pub export_all: bool,
    pub replay_transition: bool,
    pub reload_textures: bool,
    pub quit: bool,
}

/// 디자이너 앱의 편집 상태 전체 (`panels.rs` 와 공유).
#[derive(Debug)]
pub struct DesignerState {
    pub workspace: UiWorkspace,
    /// 현재 편집 중인 대상 (`(id, is_part)`).
    pub current_id: String,
    pub editing_part: bool,
    /// 마지막 저장 상태 비교용.
    pub saved_screens: BTreeMap<String, Screen>,
    pub saved_parts: BTreeMap<String, Screen>,
    pub saved_theme: Theme,
    /// 선택된 위젯 목록 (다중 선택 지원, 주 선택은 `primary_selected`).
    pub selected: BTreeSet<String>,
    pub primary_selected: Option<String>,
    /// 편집기 전용 숨김·잠금 위젯 (파일에 저장하지 않는다).
    pub hidden_widgets: BTreeSet<String>,
    pub locked_widgets: BTreeSet<String>,
    /// 클립보드 (복사·붙여넣기).
    pub clipboard: Option<Widget>,
    /// 되돌리기 / 다시 스택.
    pub history: History,
    /// 미리보기 모드 (`false` = 편집, `true` = 눌러 보기).
    pub play_mode: bool,
    /// 눌러 보기 모드의 화면 스택 id 기록 (표시용).
    pub preview_stack: Vec<String>,
    /// 해상도 프리셋 · 스냅 격자(0 = 끔).
    pub preset: ResolutionPreset,
    pub snap_grid: u32,
    pub show_grid: bool,
    /// 탭 상태.
    pub left_tab: LeftTab,
    pub right_tab: RightTab,
    pub check_filter: CheckFilter,
    /// 미리보기 값과 현재 고른 상태 프리셋 인덱스.
    pub values: ValueMap,
    pub active_state: Option<usize>,
    /// 눌러 보기 이벤트 기록.
    pub event_log: Vec<EventRecord>,
    pub event_seq: u64,
    /// 검사 창 결과.
    pub report: CheckReport,
    pub check_dirty: bool,
    /// 배경 스크린샷 경로 표시용.
    pub bg_path: Option<PathBuf>,
    /// 새 화면·새 부품·부품 묶기 입력칸.
    pub new_screen_name: String,
    pub new_part_name: String,
    pub extract_part_name: String,
    /// 스킨 편집기 상태.
    pub skin_pick: Option<String>,
    pub gen_name: String,
    pub gen_spec: GenSpec,
    pub ai_name: String,
    pub ai_prompt: String,
    pub ai_role: SkinRole,
    pub ai_job: Option<ImageGenJob>,
    /// 상태 메시지 `(is_error, text)`.
    pub status: Option<(bool, String)>,
    /// 파일 창 모달.
    pub dialog: Option<FileDialog>,
    /// 캔버스 드래그 상태.
    pub drag: Option<CanvasDrag>,
    /// 마지막 캔버스 배치.
    pub canvas: CanvasLayout,
    /// 직전 프레임 HUD 성능 통계 (드로우 콜, CPU ms).
    pub last_draw_calls: usize,
    pub last_cpu_ms: f32,
    /// 다음 프레임에 처리할 작업.
    pub ops: PendingOps,
}

impl DesignerState {
    #[must_use]
    pub fn new(
        project: Option<PathBuf>,
        catalog: Option<PathBuf>,
        initial_screen: Option<String>,
    ) -> Self {
        let workspace = match project {
            Some(dir) => UiWorkspace::open(&dir, catalog.as_deref()),
            None => {
                let mut ws = UiWorkspace::builtin_only();
                if let Some(cpath) = catalog
                    && let Err(e) = ws.load_catalog(&cpath)
                {
                    ws.warnings.push(e);
                }
                ws
            }
        };
        let current_id = initial_screen
            .filter(|id| workspace.screens.contains_key(id))
            .or_else(|| {
                workspace
                    .screens
                    .contains_key("hud")
                    .then(|| String::from("hud"))
            })
            .or_else(|| workspace.screens.keys().next().cloned())
            .unwrap_or_else(|| String::from("hud"));

        let saved_screens = workspace.screens.clone();
        let saved_parts = workspace.parts.clone();
        let saved_theme = workspace.theme.clone();
        let mut values = workspace.catalog.sample_values();
        let mut active_state = Some(0);

        // scope / result 를 바로 열었을 때 해당 UI 가 바로 보이도록 어울리는 상태 적용
        if current_id == "scope" {
            if let Some(idx) = workspace
                .catalog
                .states
                .iter()
                .position(|s| s.name.contains("조준경"))
            {
                values = workspace.catalog.state_values(idx);
                active_state = Some(idx);
            }
        } else if current_id == "result"
            && let Some(idx) = workspace
                .catalog
                .states
                .iter()
                .position(|s| s.name.contains("승리"))
        {
            values = workspace.catalog.state_values(idx);
            active_state = Some(idx);
        }

        // 환경 변수로 상태·프리셋·모드 덮어쓰기 (자동 검증용)
        if let Ok(state_arg) = std::env::var("HT_DESIGNER_STATE") {
            let trimmed = state_arg.trim();
            let idx = trimmed.parse::<usize>().ok().or_else(|| {
                workspace
                    .catalog
                    .states
                    .iter()
                    .position(|s| s.name == trimmed || s.name.contains(trimmed))
            });
            if let Some(i) = idx {
                values = workspace.catalog.state_values(i);
                active_state = Some(i);
            }
        }
        let preset = std::env::var("HT_DESIGNER_PRESET")
            .ok()
            .and_then(|s| ResolutionPreset::parse(&s))
            .unwrap_or(ResolutionPreset::P720);
        let play_mode = std::env::var_os("HT_DESIGNER_PLAY").is_some();

        let status = if !workspace.warnings.is_empty() {
            Some((true, workspace.warnings.join(" · ")))
        } else if let Some(root) = &workspace.root {
            Some((false, format!("프로젝트 열림: {}", root.display())))
        } else {
            Some((
                false,
                String::from("기본 내장 화면으로 시작했습니다 (파일 → 프로젝트 폴더 열기)"),
            ))
        };

        Self {
            workspace,
            current_id: current_id.clone(),
            editing_part: false,
            saved_screens,
            saved_parts,
            saved_theme,
            selected: BTreeSet::new(),
            primary_selected: None,
            hidden_widgets: BTreeSet::new(),
            locked_widgets: BTreeSet::new(),
            clipboard: None,
            history: History::default(),
            play_mode,
            preview_stack: vec![current_id],
            preset,
            snap_grid: 8,
            show_grid: false,
            left_tab: LeftTab::Screens,
            right_tab: RightTab::Inspector,
            check_filter: CheckFilter::All,
            values,
            active_state,
            event_log: Vec::new(),
            event_seq: 0,
            report: CheckReport::default(),
            check_dirty: true,
            bg_path: None,
            new_screen_name: String::new(),
            new_part_name: String::new(),
            extract_part_name: String::new(),
            skin_pick: None,
            gen_name: String::from("comic_btn"),
            gen_spec: GenSpec::default(),
            ai_name: String::from("gen_skin"),
            ai_prompt: String::new(),
            ai_role: SkinRole::Button,
            ai_job: None,
            status,
            dialog: None,
            drag: None,
            canvas: CanvasLayout::default(),
            last_draw_calls: 0,
            last_cpu_ms: 0.0,
            ops: PendingOps::default(),
        }
    }

    /// 현재 편집 중인 화면(또는 부품) 참조.
    #[must_use]
    pub fn current_screen(&self) -> Option<&Screen> {
        if self.editing_part {
            self.workspace.parts.get(&self.current_id)
        } else {
            self.workspace.screens.get(&self.current_id)
        }
    }

    /// 현재 편집 중인 화면(또는 부품) 가변 참조.
    pub fn current_screen_mut(&mut self) -> Option<&mut Screen> {
        if self.editing_part {
            self.workspace.parts.get_mut(&self.current_id)
        } else {
            self.workspace.screens.get_mut(&self.current_id)
        }
    }

    /// 저장하지 않은 변경이 있는가.
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        self.workspace.theme != self.saved_theme
            || self.workspace.screens != self.saved_screens
            || self.workspace.parts != self.saved_parts
    }

    /// 변경 전에 되돌리기 스냅샷을 남긴다.
    pub fn push_undo(&mut self) {
        if let Some(screen) = self.current_screen().cloned() {
            self.history.push(Snapshot {
                screen,
                theme: self.workspace.theme.clone(),
            });
        }
    }

    pub fn undo(&mut self) {
        let Some(cur) = self.current_screen().cloned() else {
            return;
        };
        if let Some(prev) = self.history.undo(Snapshot {
            screen: cur,
            theme: self.workspace.theme.clone(),
        }) {
            if let Some(s) = self.current_screen_mut() {
                *s = prev.screen;
            }
            self.workspace.theme = prev.theme;
            self.check_dirty = true;
            self.status = Some((false, String::from("되돌리기 완료")));
        }
    }

    pub fn redo(&mut self) {
        let Some(cur) = self.current_screen().cloned() else {
            return;
        };
        if let Some(next) = self.history.redo(Snapshot {
            screen: cur,
            theme: self.workspace.theme.clone(),
        }) {
            if let Some(s) = self.current_screen_mut() {
                *s = next.screen;
            }
            self.workspace.theme = next.theme;
            self.check_dirty = true;
            self.status = Some((false, String::from("다시 하기 완료")));
        }
    }

    /// 편집 대상을 화면 또는 부품으로 전환한다.
    pub fn open_target(&mut self, id: &str, is_part: bool) {
        self.current_id = id.to_owned();
        self.editing_part = is_part;
        self.left_tab = if is_part {
            LeftTab::Parts
        } else {
            LeftTab::Screens
        };
        self.selected.clear();
        self.primary_selected = None;
        self.hidden_widgets.clear();
        self.locked_widgets.clear();
        self.history.clear();
        self.drag = None;
        self.preview_stack = vec![id.to_owned()];

        // 화면 전환 시 관련 프리셋으로 자연스럽게 맞춰 준다
        if !is_part {
            if id == "scope"
                && let Some(i) = self
                    .workspace
                    .catalog
                    .states
                    .iter()
                    .position(|s| s.name.contains("조준경"))
            {
                self.apply_state(i);
            } else if id == "result"
                && self.values.value("won") != Some(Value::Bool(true))
                && self.values.value("lost") != Some(Value::Bool(true))
                && let Some(i) = self
                    .workspace
                    .catalog
                    .states
                    .iter()
                    .position(|s| s.name.contains("승리"))
            {
                self.apply_state(i);
            }
        }
        self.check_dirty = true;
    }

    pub fn apply_state(&mut self, idx: usize) {
        self.values = self.workspace.catalog.state_values(idx);
        self.active_state = Some(idx);
    }

    pub fn select_single(&mut self, id: Option<String>) {
        self.selected.clear();
        if let Some(ref wid) = id {
            self.selected.insert(wid.clone());
        }
        self.primary_selected = id;
    }

    pub fn toggle_select(&mut self, id: String) {
        if self.selected.contains(&id) {
            self.selected.remove(&id);
            if self.primary_selected.as_deref() == Some(id.as_str()) {
                self.primary_selected = self.selected.iter().next().cloned();
            }
        } else {
            self.selected.insert(id.clone());
            self.primary_selected = Some(id);
        }
    }

    pub fn copy_selected(&mut self) {
        let Some(id) = self.primary_selected.clone() else {
            return;
        };
        if let Some(screen) = self.current_screen()
            && let Some(w) = tree_ops::find(&screen.widgets, &id)
        {
            self.clipboard = Some(w.clone());
            self.status = Some((false, format!("'{id}' 복사됨")));
        }
    }

    pub fn paste_clipboard(&mut self) {
        let Some(mut item) = self.clipboard.clone() else {
            return;
        };
        self.push_undo();
        let parent = self.primary_selected.as_deref().and_then(|id| {
            self.current_screen()
                .and_then(|s| tree_ops::parent_of(&s.widgets, id))
        });
        if let Some(screen) = self.current_screen_mut() {
            tree_ops::freshen_ids(&screen.widgets, &mut item);
            item.pos = (item.pos.0 + 12, item.pos.1 + 12);
            let new_id = item.id.clone();
            tree_ops::insert_into(&mut screen.widgets, parent.as_deref(), item);
            self.select_single(Some(new_id.clone()));
            self.check_dirty = true;
            self.status = Some((false, format!("'{new_id}' 붙여넣음")));
        }
    }

    pub fn duplicate_selected(&mut self) {
        self.copy_selected();
        self.paste_clipboard();
    }

    pub fn delete_selected(&mut self) {
        if self.selected.is_empty() {
            return;
        }
        self.push_undo();
        let ids: Vec<String> = self.selected.iter().cloned().collect();
        if let Some(screen) = self.current_screen_mut() {
            for id in &ids {
                tree_ops::take(&mut screen.widgets, id);
            }
        }
        self.select_single(None);
        self.check_dirty = true;
    }

    pub fn nudge_selected(&mut self, dx: i32, dy: i32) {
        if self.selected.is_empty() {
            return;
        }
        let ids: Vec<String> = self
            .selected
            .iter()
            .filter(|id| !self.locked_widgets.contains(*id))
            .cloned()
            .collect();
        if ids.is_empty() {
            return;
        }
        self.push_undo();
        if let Some(screen) = self.current_screen_mut() {
            for id in &ids {
                if let Some(w) = tree_ops::find_mut(&mut screen.widgets, id) {
                    w.pos = (w.pos.0 + dx, w.pos.1 + dy);
                }
            }
        }
        self.check_dirty = true;
    }

    pub fn align_selected(&mut self, op: AlignOp) {
        if self.selected.len() < 2 {
            return;
        }
        self.push_undo();
        let sel = self.selected.clone();
        if let Some(screen) = self.current_screen_mut()
            && tree_ops::align_widgets(&mut screen.widgets, &sel, op)
        {
            self.check_dirty = true;
        }
    }

    /// 부품을 사용하는 화면 목록을 찾는다 (요구사항 7.1).
    #[must_use]
    pub fn part_usages(&self, part_name: &str) -> Vec<String> {
        let mut out = Vec::new();
        for (sid, screen) in &self.workspace.screens {
            if screen.used_parts().iter().any(|p| p == part_name) {
                out.push(sid.clone());
            }
        }
        for (pid, part) in &self.workspace.parts {
            if pid != part_name && part.used_parts().iter().any(|p| p == part_name) {
                out.push(format!("parts/{pid}"));
            }
        }
        out
    }

    /// 프로젝트 전체 + 해상도 프리셋 5종 레이아웃 검사를 다시 실행한다.
    pub fn run_checks(&mut self) {
        let images = self.workspace.image_paths();
        let mut report = check_project(
            &self.workspace.screens,
            &self.workspace.parts,
            &self.workspace.catalog,
            &self.workspace.theme,
            &images,
        );
        let metrics = FallbackMetrics::from_theme(&self.workspace.theme);
        if !self.editing_part
            && let Some(screen) = self.workspace.screens.get(&self.current_id)
        {
            for &preset in &ResolutionPreset::CHECK_PRESETS {
                report.extend(check_layout_for_resolution(
                    &self.current_id,
                    preset,
                    screen,
                    &self.workspace.theme,
                    &self.workspace.parts,
                    &self.values,
                    &metrics,
                ));
            }
        }
        self.report = report;
        self.check_dirty = false;
    }

    /// 스킨 이름 중복 방지.
    #[must_use]
    pub fn unique_skin_name(&self, base: &str) -> String {
        let clean: String = base
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '_' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let base = if clean.trim_matches('_').is_empty() {
            String::from("skin")
        } else {
            clean
        };
        if !self.workspace.theme.skins.contains_key(&base) {
            return base;
        }
        (2..)
            .map(|n| format!("{base}_{n}"))
            .find(|n| !self.workspace.theme.skins.contains_key(n))
            .unwrap_or(base)
    }

    /// 스킨을 추가하고, 고른 위젯의 역할이 맞으면 즉시 입힌다.
    pub fn add_generated_skin(&mut self, name: String, skin: nexus_ui::Skin, role: SkinRole) {
        self.push_undo();
        self.workspace.theme.skins.insert(name.clone(), skin);
        self.skin_pick = Some(name.clone());
        let mut applied = false;
        if let Some(wid) = self.primary_selected.clone()
            && let Some(screen) = self.current_screen_mut()
            && let Some(w) = tree_ops::find_mut(&mut screen.widgets, &wid)
            && w.kind.skin_role() == Some(role)
        {
            w.skin = Some(name.clone());
            applied = true;
        }
        self.ops.reload_textures = true;
        self.check_dirty = true;
        self.status = Some((
            false,
            if applied {
                format!("스킨 '{name}' 생성 및 선택 위젯에 적용됨")
            } else {
                format!("스킨 '{name}' 생성됨")
            },
        ));
    }
}

/// 자동 스크린샷 계획.
#[derive(Debug)]
struct Shot {
    path: PathBuf,
    frame: u64,
    requested: bool,
}

/// egui 상태.
struct EguiWrap {
    ctx: egui::Context,
    state: egui_winit::State,
}

impl std::fmt::Debug for EguiWrap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EguiWrap").finish_non_exhaustive()
    }
}

/// 독립 UI 디자이너 앱.
#[derive(Debug)]
pub struct DesignerApp {
    renderer: Option<WgpuRenderer>,
    target: Option<WindowTarget>,
    egui: Option<EguiWrap>,
    carry: TextureCarry,
    ui_runtime: Ui,
    state: DesignerState,
    commands: Vec<RenderCommand>,
    bg_texture: Option<(TextureId, (u32, u32))>,
    uploaded_images: BTreeMap<String, (TextureId, (u32, u32))>,
    font_bytes: Option<Vec<u8>>,
    last_frame_time: Instant,
    typing: bool,
    frame: u64,
    shot: Option<Shot>,
    exit: bool,
}

impl DesignerApp {
    #[must_use]
    pub fn new(project: Option<PathBuf>, catalog: Option<PathBuf>, screen: Option<String>) -> Self {
        let state = DesignerState::new(project, catalog, screen);
        let mut ui_runtime = Ui::new(state.workspace.theme.clone());
        ui_runtime.set_parts(state.workspace.parts.clone());
        if let Some(s) = state.current_screen() {
            ui_runtime.push(state.current_id.clone(), s.clone());
        }
        let shot = std::env::var_os("HT_SCREENSHOT").map(|path| Shot {
            path: PathBuf::from(path),
            frame: std::env::var("HT_SCREENSHOT_FRAME")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(20),
            requested: false,
        });
        Self {
            renderer: None,
            target: None,
            egui: None,
            carry: TextureCarry::default(),
            ui_runtime,
            state,
            commands: Vec::with_capacity(512),
            bg_texture: None,
            uploaded_images: BTreeMap::new(),
            font_bytes: None,
            last_frame_time: Instant::now(),
            typing: false,
            frame: 0,
            shot,
            exit: false,
        }
    }

    fn sync_textures(&mut self) {
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        for (path, img) in &self.state.workspace.images {
            if self.uploaded_images.contains_key(path) {
                continue;
            }
            if let Ok(tex) = renderer.load_texture(&img.desc(path)) {
                let size = (img.width(), img.height());
                self.uploaded_images.insert(path.clone(), (tex, size));
                self.ui_runtime.register_texture(path.clone(), tex, size);
            }
        }
    }

    fn reload_all_textures(&mut self) {
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        for (_, (tex, _)) in std::mem::take(&mut self.uploaded_images) {
            let _ = renderer.unload_texture(tex);
        }
        self.sync_textures();
    }

    fn load_background_image(&mut self, path: &Path) {
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        let loaded = std::fs::read(path)
            .map_err(|e| e.to_string())
            .and_then(|b| Image::decode_png(&b).map_err(|e| e.to_string()))
            .and_then(|img| {
                let size = (img.width(), img.height());
                renderer
                    .load_texture(&img.desc("designer-bg"))
                    .map(|t| (t, size))
                    .map_err(|e| e.to_string())
            });
        match loaded {
            Ok((tex, size)) => {
                if let Some((old, _)) = self.bg_texture.replace((tex, size)) {
                    let _ = renderer.unload_texture(old);
                }
                self.state.bg_path = Some(path.to_path_buf());
                self.state.status = Some((false, format!("배경 그림 열림: {}", path.display())));
            }
            Err(e) => {
                self.state.status = Some((true, format!("배경 그림 열기 실패: {e}")));
            }
        }
    }

    fn clear_background_image(&mut self) {
        if let (Some(renderer), Some((old, _))) = (self.renderer.as_mut(), self.bg_texture.take()) {
            let _ = renderer.unload_texture(old);
        }
        self.state.bg_path = None;
    }

    fn handle_dialog_result(&mut self, kind: DialogKind, path: PathBuf) {
        match kind {
            DialogKind::ProjectFolder => {
                let ws = UiWorkspace::open(&path, None);
                self.state.workspace = ws;
                self.state.saved_screens = self.state.workspace.screens.clone();
                self.state.saved_parts = self.state.workspace.parts.clone();
                self.state.saved_theme = self.state.workspace.theme.clone();
                self.state.values = self.state.workspace.catalog.sample_values();
                self.state.active_state = Some(0);
                let first = self
                    .state
                    .workspace
                    .screens
                    .contains_key("hud")
                    .then(|| String::from("hud"))
                    .or_else(|| self.state.workspace.screens.keys().next().cloned())
                    .unwrap_or_else(|| String::from("hud"));
                self.state.open_target(&first, false);
                self.reload_all_textures();
                self.state.status = Some((false, format!("프로젝트 열림: {}", path.display())));
                if let Some(target) = &self.target {
                    target.set_title(&format!("HyperTrigger UI 디자이너 — {}", path.display()));
                }
            }
            DialogKind::CatalogJson => match self.state.workspace.load_catalog(&path) {
                Ok(()) => {
                    self.state.values = self.state.workspace.catalog.sample_values();
                    self.state.active_state = Some(0);
                    self.state.check_dirty = true;
                    self.state.status = Some((
                        false,
                        format!(
                            "카탈로그 열림: {} (값 {}, 목록 {}, 이벤트 {})",
                            path.display(),
                            self.state.workspace.catalog.values.len(),
                            self.state.workspace.catalog.lists.len(),
                            self.state.workspace.catalog.events.len()
                        ),
                    ));
                }
                Err(e) => self.state.status = Some((true, format!("카탈로그 열기 실패: {e}"))),
            },
            DialogKind::BackgroundPng => {
                self.load_background_image(&path);
            }
        }
    }

    fn poll_imagegen(&mut self) {
        let Some(job) = &self.state.ai_job else {
            return;
        };
        let Some(result) = job.poll() else {
            return;
        };
        let job = self.state.ai_job.take().expect("위에서 확인");
        match result.and_then(|()| {
            let bytes = std::fs::read(&job.out_abs).map_err(|e| e.to_string())?;
            let img = Image::decode_png(&bytes).map_err(|e| e.to_string())?;
            Ok(img)
        }) {
            Ok(img) => {
                let size = (img.width(), img.height());
                self.state.workspace.images.insert(job.out_rel.clone(), img);
                let skin = skin_from_picture(job.role, &job.out_rel, size);
                self.state.add_generated_skin(job.name, skin, job.role);
            }
            Err(e) => {
                self.state.status = Some((true, format!("생성형 스킨 실패: {e}")));
            }
        }
    }

    fn apply_ops(&mut self) {
        let ops = std::mem::take(&mut self.state.ops);
        if let Some(kind) = ops.open_dialog {
            self.state.dialog = Some(FileDialog::open(kind, self.state.workspace.root.as_deref()));
        }
        if ops.clear_bg {
            self.clear_background_image();
        }
        if ops.save_current {
            if self.state.workspace.root.is_none() {
                self.state.dialog = Some(FileDialog::open(DialogKind::ProjectFolder, None));
                self.state.status =
                    Some((true, String::from("먼저 저장할 프로젝트 폴더를 여세요")));
            } else if let Some(screen) = self.state.current_screen().cloned() {
                let id = self.state.current_id.clone();
                let is_part = self.state.editing_part;
                let res = self
                    .state
                    .workspace
                    .save_screen(&id, is_part, &screen)
                    .and_then(|p| self.state.workspace.save_theme().map(|_| p));
                match res {
                    Ok(path) => {
                        self.state.saved_screens = self.state.workspace.screens.clone();
                        self.state.saved_parts = self.state.workspace.parts.clone();
                        self.state.saved_theme = self.state.workspace.theme.clone();
                        self.state.status =
                            Some((false, format!("저장 및 검증 완료: {}", path.display())));
                    }
                    Err(e) => self.state.status = Some((true, e)),
                }
            }
        }
        if ops.export_all {
            match self.state.workspace.export_all() {
                Ok(n) => {
                    self.state.saved_screens = self.state.workspace.screens.clone();
                    self.state.saved_parts = self.state.workspace.parts.clone();
                    self.state.saved_theme = self.state.workspace.theme.clone();
                    self.state.status = Some((false, format!("전체 내보내기 완료 ({n}개 파일)")));
                }
                Err(e) => self.state.status = Some((true, e)),
            }
        }
        if ops.replay_transition {
            let id = self.state.current_id.clone();
            self.ui_runtime.replay_transition(&id);
        }
        if ops.reload_textures {
            self.reload_all_textures();
        }
        if ops.quit {
            self.exit = true;
        }
    }

    fn sync_runtime(&mut self) {
        self.ui_runtime
            .set_theme(self.state.workspace.theme.clone());
        self.ui_runtime
            .set_parts(self.state.workspace.parts.clone());
        if self.state.play_mode {
            // 눌러 보기 모드에서는 preview_stack 의 화면들을 그대로 유지/갱신한다
            let stack_ids = self.state.preview_stack.clone();
            let current_ids: Vec<String> = self
                .ui_runtime
                .stack_ids()
                .into_iter()
                .map(str::to_owned)
                .collect();
            if current_ids != stack_ids {
                self.ui_runtime.clear();
                for sid in &stack_ids {
                    if let Some(s) = self.state.workspace.screens.get(sid) {
                        self.ui_runtime.push(sid.clone(), s.clone());
                    }
                }
            } else {
                for sid in &stack_ids {
                    if let Some(s) = self.state.workspace.screens.get(sid) {
                        self.ui_runtime.replace_screen(sid, s.clone());
                    }
                }
            }
        } else {
            // 편집 모드에서는 현재 편집 중인 화면/부품 한 장만 띄운다
            let id = self.state.current_id.clone();
            if let Some(screen) = self.state.current_screen().cloned() {
                let top_matches = self.ui_runtime.top().is_some_and(|(tid, _)| tid == id)
                    && self.ui_runtime.stack_ids().len() == 1;
                if top_matches {
                    self.ui_runtime.replace_screen(&id, screen);
                } else {
                    self.ui_runtime.clear();
                    self.ui_runtime.push(id, screen);
                }
            }
        }
        self.ui_runtime
            .note_catalog_values(&self.state.workspace.catalog, &self.state.values);
        if let Some(renderer) = self.renderer.as_mut()
            && let Err(e) = self.ui_runtime.ensure_glyphs(renderer)
        {
            self.state.status = Some((true, e.to_string()));
        }
    }

    fn handle_preview_events(&mut self, events: Vec<UiEvent>) {
        for ev in events {
            let args_str = ev
                .args
                .iter()
                .map(std::string::ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            let call = format!("{}({args_str})", ev.name);
            self.state.event_seq += 1;
            self.state.event_log.push(EventRecord {
                seq: self.state.event_seq,
                screen: ev.screen.clone(),
                widget_id: ev.widget_id.clone(),
                call: call.clone(),
            });
            if self.state.event_log.len() > 64 {
                self.state.event_log.remove(0);
            }
            // open_screen / close_screen 은 디자이너 안에서 실제로 화면 흐름을 열고 닫는다 (요구사항 7.2)
            match ev.name.as_str() {
                "open_screen" => {
                    if let Some(target) = ev.args.first().and_then(Value::as_str)
                        && self.state.workspace.screens.contains_key(target)
                    {
                        self.state.preview_stack.retain(|s| s != target);
                        self.state.preview_stack.push(target.to_owned());
                    }
                }
                "close_screen" | "resume" if self.state.preview_stack.len() > 1 => {
                    self.state.preview_stack.pop();
                }
                "cycle_display_mode" => {
                    let modes = ["창 모드", "전체 창 모드", "전체 화면"];
                    let step = ev
                        .args
                        .first()
                        .and_then(|v| match v {
                            Value::Int(n) => Some(*n),
                            _ => None,
                        })
                        .unwrap_or(1);
                    let cur = self
                        .state
                        .values
                        .value("display_mode")
                        .and_then(|v| v.as_str().map(str::to_owned))
                        .unwrap_or_default();
                    let idx = modes.iter().position(|&m| m == cur).unwrap_or(1) as isize;
                    let next = (idx + step as isize).rem_euclid(modes.len() as isize) as usize;
                    self.state
                        .values
                        .set("display_mode", Value::Text(modes[next].to_owned()));
                }
                "cycle_resolution" => {
                    let presets = [
                        "1280 × 720",
                        "1600 × 900",
                        "1920 × 1080",
                        "2560 × 1440",
                        "2560 × 1080",
                    ];
                    let step = ev
                        .args
                        .first()
                        .and_then(|v| match v {
                            Value::Int(n) => Some(*n),
                            _ => None,
                        })
                        .unwrap_or(1);
                    let cur = self
                        .state
                        .values
                        .value("resolution_label")
                        .and_then(|v| v.as_str().map(str::to_owned))
                        .unwrap_or_default();
                    let idx = presets.iter().position(|&p| p == cur).unwrap_or(2) as isize;
                    let next = (idx + step as isize).rem_euclid(presets.len() as isize) as usize;
                    self.state
                        .values
                        .set("resolution_label", Value::Text(presets[next].to_owned()));
                }
                "step_mouse_sens" => {
                    let delta = ev.args.first().and_then(Value::as_f64).unwrap_or(0.0);
                    let cur = self
                        .state
                        .values
                        .value("mouse_sens")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(1.2);
                    let next = ((cur + delta).clamp(0.2, 3.0) * 100.0).round() / 100.0;
                    let ratio = ((next - 0.2) / 2.8).clamp(0.0, 1.0);
                    self.state.values.set("mouse_sens", Value::Float(next));
                    self.state
                        .values
                        .set("mouse_sens_ratio", Value::Float(ratio));
                }
                "step_ads_sens" => {
                    let delta = ev.args.first().and_then(Value::as_f64).unwrap_or(0.0);
                    let cur = self
                        .state
                        .values
                        .value("ads_sens")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.75);
                    let next = ((cur + delta).clamp(0.2, 1.5) * 100.0).round() / 100.0;
                    let ratio = ((next - 0.2) / 1.3).clamp(0.0, 1.0);
                    self.state.values.set("ads_sens", Value::Float(next));
                    self.state.values.set("ads_sens_ratio", Value::Float(ratio));
                }
                "cycle_crosshair_color" => {
                    let colors = [
                        "네온 시안",
                        "일렉트릭 앰버",
                        "크림슨 레드",
                        "라임 그린",
                        "퓨어 화이트",
                    ];
                    let step = ev
                        .args
                        .first()
                        .and_then(|v| match v {
                            Value::Int(n) => Some(*n),
                            _ => None,
                        })
                        .unwrap_or(1);
                    let cur = self
                        .state
                        .values
                        .value("crosshair_color_name")
                        .and_then(|v| v.as_str().map(str::to_owned))
                        .unwrap_or_default();
                    let idx = colors.iter().position(|&c| c == cur).unwrap_or(0) as isize;
                    let next = (idx + step as isize).rem_euclid(colors.len() as isize) as usize;
                    self.state
                        .values
                        .set("crosshair_color_name", Value::Text(colors[next].to_owned()));
                }
                "step_crosshair_gap" => {
                    let delta = ev.args.first().and_then(Value::as_f64).unwrap_or(0.0);
                    let cur = self
                        .state
                        .values
                        .value("crosshair_gap_ratio")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.4);
                    let next = ((cur + delta).clamp(0.0, 1.0) * 100.0).round() / 100.0;
                    let px = (2.0 + next * 10.0).round() as i64;
                    self.state
                        .values
                        .set("crosshair_gap_ratio", Value::Float(next));
                    self.state.values.set("crosshair_gap_px", Value::Int(px));
                }
                "toggle_crosshair_dot" => {
                    let cur = self
                        .state
                        .values
                        .value("crosshair_dot")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(true);
                    let next = !cur;
                    self.state.values.set("crosshair_dot", Value::Bool(next));
                    self.state.values.set(
                        "crosshair_dot_label",
                        Value::Text(String::from(if next { "켜짐" } else { "꺼짐" })),
                    );
                }
                "reset_settings" => {
                    let defaults = self.state.workspace.catalog.sample_values();
                    for key in [
                        "display_mode",
                        "resolution_label",
                        "mouse_sens",
                        "mouse_sens_ratio",
                        "ads_sens",
                        "ads_sens_ratio",
                        "crosshair_color_name",
                        "crosshair_gap_px",
                        "crosshair_gap_ratio",
                        "crosshair_dot",
                        "crosshair_dot_label",
                    ] {
                        if let Some(val) = defaults.value(key) {
                            self.state.values.set(key, val);
                        }
                    }
                    self.state.status =
                        Some((false, String::from("설정을 기본값으로 복원했습니다")));
                }
                "apply_settings" => {
                    self.state.status =
                        Some((false, String::from("설정이 적용되었습니다 (미리보기)")));
                    if self.state.preview_stack.len() > 1 {
                        self.state.preview_stack.pop();
                    }
                }
                _ => {}
            }
        }
    }

    fn run_egui(&mut self) -> Option<(UiFrame, UiInput)> {
        let (egui_wrap, target) = (self.egui.as_mut()?, self.target.as_ref()?);
        let raw = egui_wrap.state.take_egui_input(target.window());
        let mut dialog_done: Option<(DialogKind, Option<PathBuf>)> = None;
        let mut ui_input = UiInput::default();

        // 현재 레이아웃 정보(편집 캔버스 선택/드래그/오버레이용)를 미리 계산
        let edit_laid = if !self.state.play_mode
            && let Some(screen) = self.state.current_screen()
            && self.state.canvas.virtual_size.0 > 0.0
        {
            self.ui_runtime.layout_screen(
                screen,
                &self.state.values,
                self.state.canvas.virtual_size,
                Some(&self.state.hidden_widgets),
            )
        } else {
            Vec::new()
        };

        let output = egui_wrap.ctx.run_ui(raw, |ui| {
            let ctx = ui.ctx().clone();
            if let Some(dlg) = self.state.dialog.as_mut()
                && let Some(picked) = dlg.show(&ctx)
            {
                dialog_done = Some((dlg.kind, picked));
            }
            ui_input = panels::show_all(ui, &mut self.state, &edit_laid);
        });

        self.typing = egui_wrap.ctx.egui_wants_keyboard_input();
        egui_wrap
            .state
            .handle_platform_output(target.window(), output.platform_output);
        let primitives = egui_wrap
            .ctx
            .tessellate(output.shapes, output.pixels_per_point);

        if let Some((kind, picked)) = dialog_done {
            self.state.dialog = None;
            if let Some(path) = picked {
                self.handle_dialog_result(kind, path);
            }
        }

        Some((
            UiFrame {
                primitives,
                textures_delta: output.textures_delta,
                pixels_per_point: output.pixels_per_point,
            },
            ui_input,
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
            match result.map_err(|e| e.to_string()).and_then(|c| {
                workspace::save_capture_png(&shot.path, &c).map_err(|e| e.to_string())
            }) {
                Ok(()) => println!("스크린샷 저장 — {}", shot.path.display()),
                Err(e) => eprintln!("스크린샷 실패 — {e}"),
            }
            self.exit = true;
        }
    }
}

impl App for DesignerApp {
    fn init(&mut self, target: &WindowTarget) -> Result<(), String> {
        let (width, height) = target.size();
        let renderer =
            WgpuRenderer::new(target.clone(), width, height).map_err(|e| e.to_string())?;
        let info = renderer.device_info();
        println!(
            "HyperTrigger UI 디자이너 — {} | {:?} | {width}x{height}",
            info.name, info.backend
        );

        let ctx = egui::Context::default();
        if let Some((font_path, bytes)) =
            workspace::load_korean_font_bytes(&self.state.workspace.theme.font.candidates)
        {
            println!("UI 디자이너 한글 폰트 — {font_path}");
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert(
                "korean".to_owned(),
                Arc::new(egui::FontData::from_owned(bytes.clone())),
            );
            for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                fonts
                    .families
                    .entry(family)
                    .or_default()
                    .push("korean".to_owned());
            }
            ctx.set_fonts(fonts);
            self.ui_runtime.set_font_bytes(bytes.clone());
            self.font_bytes = Some(bytes);
        } else {
            eprintln!("한글 폰트를 찾지 못했습니다 (HT_UI_FONT 로 지정 가능)");
        }

        let state = egui_winit::State::new(
            ctx.clone(),
            egui::ViewportId::ROOT,
            target,
            Some(target.scale_factor() as f32),
            None,
            Some(renderer.max_texture_side()),
        );
        self.egui = Some(EguiWrap { ctx, state });
        self.renderer = Some(renderer);
        self.target = Some(target.clone());
        self.sync_textures();
        self.sync_runtime();
        Ok(())
    }

    fn window_event(&mut self, target: &WindowTarget, event: &WindowEvent) -> bool {
        self.egui
            .as_mut()
            .is_some_and(|e| e.state.on_window_event(target.window(), event).consumed)
    }

    fn fixed_update(&mut self, _dt: std::time::Duration, input: &Input) {
        if self.typing || self.state.dialog.is_some() || self.state.play_mode {
            return;
        }
        let step = if input.key_held(KeyCode::ShiftLeft) || input.key_held(KeyCode::ShiftRight) {
            8
        } else {
            1
        };
        if input.key_pressed(KeyCode::ArrowLeft) {
            self.state.nudge_selected(-step, 0);
        }
        if input.key_pressed(KeyCode::ArrowRight) {
            self.state.nudge_selected(step, 0);
        }
        if input.key_pressed(KeyCode::ArrowUp) {
            self.state.nudge_selected(0, -step);
        }
        if input.key_pressed(KeyCode::ArrowDown) {
            self.state.nudge_selected(0, step);
        }
        if input.key_pressed(KeyCode::Delete) {
            self.state.delete_selected();
        }
    }

    fn render(&mut self, _alpha: f32) {
        self.frame += 1;
        let now = Instant::now();
        let dt = (now - self.last_frame_time).as_secs_f32().min(0.1);
        self.last_frame_time = now;

        self.poll_imagegen();
        if self.state.check_dirty {
            self.state.run_checks();
        }

        let Some((mut ui_frame, ui_input)) = self.run_egui() else {
            return;
        };
        self.apply_ops();
        self.sync_textures();
        self.sync_runtime();
        self.carry.apply_to(&mut ui_frame);

        self.commands.clear();
        self.commands.push(RenderCommand::Clear {
            color: [0.09, 0.10, 0.12, 1.0],
        });

        let vp = self.state.canvas.viewport_px;
        let virtual_size = self.state.canvas.virtual_size;
        let fit_scale = self.state.canvas.fit_scale;

        if vp[2] > 0 && vp[3] > 0 && virtual_size.0 > 0.0 {
            self.commands.push(RenderCommand::SetViewport {
                x: vp[0],
                y: vp[1],
                width: vp[2],
                height: vp[3],
            });
            // 배경 스크린샷 또는 FPS 분위기 기본 배경
            emit_canvas_backdrop(
                self.bg_texture,
                (vp[2] as f32, vp[3] as f32),
                &mut self.commands,
            );

            // 실제 게임과 동일한 `nexus-ui` 렌더 명령 생성
            let ui_start = Instant::now();
            let cmd_before = self.commands.len();
            let options = DrawOptions {
                selected: if self.state.play_mode {
                    None
                } else {
                    self.state.primary_selected.as_deref()
                },
                editing: !self.state.play_mode,
                hidden_ids: if self.state.play_mode {
                    None
                } else {
                    Some(&self.state.hidden_widgets)
                },
            };
            self.ui_runtime.frame_with_options(
                virtual_size,
                &self.state.values,
                &ui_input,
                dt,
                &options,
                &mut self.commands,
            );
            self.state.last_cpu_ms = ui_start.elapsed().as_secs_f32() * 1000.0;
            self.state.last_draw_calls = count_draw_calls(&self.commands[cmd_before..]);

            // 프리셋 축소/확대 비율에 맞춰 화면 좌표 명령을 뷰포트 물리 크기로 맞춤
            if (fit_scale - 1.0).abs() > 1e-4 {
                scale_screen_commands(&mut self.commands[cmd_before..], fit_scale);
            }

            if self.state.play_mode {
                let events = self.ui_runtime.drain_events();
                if !events.is_empty() {
                    self.handle_preview_events(events);
                }
            } else {
                let _ = self.ui_runtime.drain_events();
            }
        }

        self.capture_if_planned(true);
        let mut frame_opt = Some(ui_frame);
        if let Some(renderer) = self.renderer.as_mut()
            && let Err(e) = draw_frame(renderer, &self.commands, &mut frame_opt)
        {
            eprintln!("프레임 건너뜀 — {e}");
        }
        if let Some(stashed) = frame_opt {
            self.carry.stash(stashed);
        }
        self.capture_if_planned(false);
    }

    fn resize(&mut self, width: u32, height: u32) {
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.resize(width, height);
        }
    }

    fn should_exit(&self) -> bool {
        self.exit
    }
}

fn draw_frame(
    renderer: &mut WgpuRenderer,
    commands: &[RenderCommand],
    ui: &mut Option<UiFrame>,
) -> Result<(), RenderError> {
    if renderer.begin_frame()? == FrameStatus::Skipped {
        return Ok(());
    }
    for &cmd in commands {
        renderer.submit(cmd)?;
    }
    if let Some(frame) = ui.take() {
        renderer.submit_ui(frame)?;
    }
    renderer.end_frame()
}

/// 캔버스 배경(스크린샷 또는 FPS 느낌의 기본 하늘·지평선·바닥)을 `nexus-render` 로 그린다.
fn emit_canvas_backdrop(
    bg: Option<(TextureId, (u32, u32))>,
    vp: (f32, f32),
    out: &mut Vec<RenderCommand>,
) {
    out.push(RenderCommand::SetSpace(Space::Screen));
    out.push(RenderCommand::SetLayer(DrawLayer::Overlay));
    out.push(RenderCommand::SetBlend(QuadBlend::Alpha));
    let bg_bias = -10.0 * DEPTH_LAYER;
    if let Some((tex, _)) = bg {
        out.push(RenderCommand::DrawRect {
            center: Vec2::new(vp.0 * 0.5, vp.1 * 0.5),
            size: Vec2::new(vp.0, vp.1),
            rotation: 0.0,
            z: 0.0,
            depth_bias: bg_bias,
            color: [1.0, 1.0, 1.0, 1.0],
            uv: UvRect::FULL,
            texture: tex,
        });
    } else {
        // 빈 배경이면 HUD 가 잘 안 보이므로 차분한 FPS 연습장 색감(하늘·원경 벽·바닥)을 깐다
        let horizon = vp.1 * 0.52;
        let rect = |r: Rect, color: [f32; 4], bias: f32, out: &mut Vec<RenderCommand>| {
            out.push(RenderCommand::DrawRect {
                center: r.center(),
                size: r.size(),
                rotation: 0.0,
                z: 0.0,
                depth_bias: bias,
                color,
                uv: UvRect::FULL,
                texture: TextureId::WHITE,
            });
        };
        rect(
            Rect::new(0.0, 0.0, vp.0, horizon),
            [0.22, 0.30, 0.42, 1.0],
            bg_bias,
            out,
        );
        rect(
            Rect::new(0.0, horizon - vp.1 * 0.14, vp.0, vp.1 * 0.14),
            [0.32, 0.40, 0.50, 1.0],
            bg_bias + DEPTH_LAYER,
            out,
        );
        rect(
            Rect::new(0.0, horizon, vp.0, vp.1 - horizon),
            [0.18, 0.20, 0.22, 1.0],
            bg_bias + DEPTH_LAYER,
            out,
        );
        // 먼 구조물 실루엣 몇 개
        rect(
            Rect::new(vp.0 * 0.12, horizon - vp.1 * 0.16, vp.0 * 0.16, vp.1 * 0.16),
            [0.14, 0.16, 0.20, 1.0],
            bg_bias + 2.0 * DEPTH_LAYER,
            out,
        );
        rect(
            Rect::new(vp.0 * 0.68, horizon - vp.1 * 0.22, vp.0 * 0.18, vp.1 * 0.22),
            [0.13, 0.15, 0.19, 1.0],
            bg_bias + 2.0 * DEPTH_LAYER,
            out,
        );
    }
    out.push(RenderCommand::SetBlend(QuadBlend::Normal));
    out.push(RenderCommand::SetSpace(Space::World));
}

fn scale_screen_commands(cmds: &mut [RenderCommand], scale: f32) {
    for cmd in cmds {
        if let RenderCommand::DrawRect { center, size, .. } = cmd {
            *center *= scale;
            *size *= scale;
        }
    }
}

/// 레이아웃 검사에서 재사용하는 헬퍼 (현재 화면의 레이아웃).
#[allow(dead_code)]
pub fn layout_preview(state: &DesignerState, viewport: (f32, f32)) -> Vec<nexus_ui::LaidWidget> {
    let Some(screen) = state.current_screen() else {
        return Vec::new();
    };
    let metrics = FallbackMetrics::from_theme(&state.workspace.theme);
    LayoutEngine::new(&state.workspace.theme, &state.workspace.parts, &metrics)
        .with_hidden(Some(&state.hidden_widgets))
        .layout(screen, &state.values, viewport)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_mode_records_events_and_navigates_screens() {
        let mut app = DesignerApp::new(None, None, Some(String::from("hud")));
        app.state.play_mode = true;
        app.handle_preview_events(vec![
            UiEvent {
                name: String::from("select_weapon"),
                args: vec![Value::Int(2)],
                screen: String::from("hud"),
                widget_id: String::from("weapon_list"),
            },
            UiEvent {
                name: String::from("open_screen"),
                args: vec![Value::Text(String::from("pause"))],
                screen: String::from("hud"),
                widget_id: String::from("btn_pause"),
            },
        ]);
        assert_eq!(app.state.event_log.len(), 2);
        assert_eq!(app.state.event_log[0].call, "select_weapon(2)");
        assert_eq!(app.state.event_log[1].call, "open_screen(\"pause\")");
        assert_eq!(
            app.state.preview_stack,
            vec![String::from("hud"), String::from("pause")]
        );

        app.handle_preview_events(vec![UiEvent {
            name: String::from("close_screen"),
            args: Vec::new(),
            screen: String::from("pause"),
            widget_id: String::from("btn_resume"),
        }]);
        assert_eq!(app.state.event_log[2].call, "close_screen()");
        assert_eq!(app.state.preview_stack, vec![String::from("hud")]);
    }
}
