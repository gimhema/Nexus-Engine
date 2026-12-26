//! 월드맵 디자이너 앱 — `nexus_platform::App` 구현, 3D 뷰 입력, 기즈모 드래그, 자동 스크린샷.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use nexus_core::{Vec2, Vec3};
use nexus_platform::winit::event::{
    ElementState, MouseButton as WinitMouseButton, MouseScrollDelta,
};
use nexus_platform::{App, Input, KeyCode, MouseButton, WindowEvent, WindowTarget};
use nexus_render::{FrameStatus, RenderCommand, RenderError, Renderer};
use nexus_render_wgpu::{TextureCarry, UiFrame, WgpuRenderer, egui};
use nexus_world::{
    CheckContext, CheckIssue, EditorCameraBookmark, EditorMeta, Map, MapKind, PerfEstimate,
    TerrainSpec, estimate_perf,
};

use crate::file_dialog::{DialogKind, FileDialog};
use crate::history::{History, Snapshot};
use crate::models::ModelLibrary;
use crate::ops::{self, AlignOp, EntityKind, RoomSpec};
use crate::panels;
use crate::scene::{
    self, GizmoHandle, GizmoMode, OverlayVisibility, SceneLabel, SceneMeshes, ViewCamera,
};
use crate::workspace::{FileStamp, WorldWorkspace, load_korean_font_bytes, save_capture_png};

/// 관찰 자유 시점 회전 감도 (라디안/픽셀).
const LOOK_SENS: f32 = 0.0028;
/// 관찰 자유 시점 기본 이동 속도 (m/s).
const FLY_SPEED: f32 = 14.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RightTab {
    #[default]
    Inspector,
    Environment,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BottomTab {
    #[default]
    ModelDrawer,
    Checks,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CheckFilter {
    #[default]
    All,
    Errors,
    Warnings,
    Perf,
}

/// 이번 프레임 UI 에서 예약된 작업.
#[derive(Debug, Default)]
pub struct PendingOps {
    pub open_dialog: Option<DialogKind>,
    pub save: bool,
    pub focus_selected: bool,
    pub reload_external: bool,
    pub quit: bool,
}

/// 기즈모 드래그 상태 (드래그 한 번 = 되돌리기 한 단계).
#[derive(Clone, Debug)]
pub struct GizmoDrag {
    pub handle: GizmoHandle,
    pub mode: GizmoMode,
    pub primary_id: String,
    pub start_origin: Vec3,
    pub start_param: f32,
    pub start_angle: f32,
    pub start_snapshot: Snapshot,
}

/// 디자이너 편집 상태 전체 (`panels.rs` 와 공유).
#[derive(Debug)]
pub struct DesignerState {
    pub workspace: WorldWorkspace,
    pub current_map_id: String,
    /// 마지막 저장 상태 비교용.
    pub saved_maps: BTreeMap<String, Map>,
    pub saved_editors: BTreeMap<String, EditorMeta>,
    /// 선택 집합 & 주 선택.
    pub selected: BTreeSet<String>,
    pub primary_selected: Option<String>,
    /// 복사 클립보드 (선택된 id 목록 기준 스냅샷 대신 원본 id 세트 + 맵 스냅샷).
    pub clipboard: Option<(Map, BTreeSet<String>)>,
    pub history: History,
    pub camera: ViewCamera,
    pub overlays: OverlayVisibility,
    pub gizmo_mode: GizmoMode,
    pub snap_grid: f32,
    pub snap_angle: f32,
    /// 패널 접기/펴기.
    pub show_left: bool,
    pub show_right: bool,
    pub show_bottom: bool,
    pub right_tab: RightTab,
    pub bottom_tab: BottomTab,
    pub check_filter: CheckFilter,
    /// 목록 검색 · 필터.
    pub entity_search: String,
    pub entity_filter: Option<EntityKind>,
    pub new_group_name: String,
    pub model_search: String,
    pub show_all_models: bool,
    /// 모델 서랍에서 3D 뷰로 끌어다 놓는 중인 모델 이름.
    pub dragging_model: Option<String>,
    /// 검사 결과 및 성능 추정.
    pub issues: Vec<CheckIssue>,
    pub perf: PerfEstimate,
    pub checks_dirty: bool,
    /// 모달 상태.
    pub dialog: Option<FileDialog>,
    pub room_modal: bool,
    pub room_draft: RoomSpec,
    pub new_map_modal: bool,
    pub new_map_id: String,
    pub new_map_name: String,
    pub new_map_kind: MapKind,
    pub rename_map_modal: bool,
    pub rename_map_input: String,
    pub delete_map_modal: bool,
    /// 외부 파일 변경 감지 경고.
    pub external_change_alert: bool,
    /// 오른쪽 버튼 자유 비행 중인가.
    pub rmb_flying: bool,
    /// 상태 메시지 `(오류 여부, 문장)`.
    pub status: Option<(bool, String)>,
    pub pending: PendingOps,
}

impl DesignerState {
    #[must_use]
    pub fn new(
        worlds_dir: Option<PathBuf>,
        catalog_path: Option<PathBuf>,
        initial_map: Option<String>,
    ) -> Self {
        let workspace = match worlds_dir {
            Some(dir) => WorldWorkspace::open(&dir, catalog_path.as_deref()),
            None => {
                let mut ws = WorldWorkspace::builtin_sample();
                if let Some(cpath) = catalog_path
                    && let Err(e) = ws.load_catalog(&cpath)
                {
                    ws.warnings.push(e);
                }
                ws
            }
        };

        let current_map_id = initial_map
            .filter(|id| workspace.maps.contains_key(id))
            .or_else(|| {
                workspace
                    .maps
                    .contains_key(&workspace.manifest.start_map)
                    .then(|| workspace.manifest.start_map.clone())
            })
            .or_else(|| workspace.maps.keys().next().cloned())
            .unwrap_or_else(|| String::from("lobby"));

        let saved_maps = workspace.maps.clone();
        let saved_editors = workspace.editors.clone();

        let mut camera = ViewCamera::default();
        if let Some(bm) = workspace
            .editors
            .get(&current_map_id)
            .and_then(|e| e.camera)
        {
            camera.persp.pos = Vec3::from(bm.pos);
            camera.persp.yaw = bm.yaw;
            camera.persp.pitch = bm.pitch;
        }

        let status = if !workspace.warnings.is_empty() {
            Some((true, workspace.warnings.join(" · ")))
        } else if let Some(dir) = &workspace.worlds_dir {
            Some((false, format!("월드 폴더 열림: {}", dir.display())))
        } else {
            Some((
                false,
                String::from("견본 거점(lobby)으로 시작했습니다 (파일 → 폴더 열기)"),
            ))
        };

        Self {
            workspace,
            current_map_id,
            saved_maps,
            saved_editors,
            selected: BTreeSet::new(),
            primary_selected: None,
            clipboard: None,
            history: History::default(),
            camera,
            overlays: OverlayVisibility::default(),
            gizmo_mode: GizmoMode::Move,
            snap_grid: 0.5,
            snap_angle: 15.0,
            show_left: true,
            show_right: true,
            show_bottom: true,
            right_tab: RightTab::Inspector,
            bottom_tab: BottomTab::ModelDrawer,
            check_filter: CheckFilter::All,
            entity_search: String::new(),
            entity_filter: None,
            new_group_name: String::new(),
            model_search: String::new(),
            show_all_models: false,
            dragging_model: None,
            issues: Vec::new(),
            perf: PerfEstimate::default(),
            checks_dirty: true,
            dialog: None,
            room_modal: false,
            room_draft: RoomSpec::default(),
            new_map_modal: false,
            new_map_id: String::new(),
            new_map_name: String::from("새 구역"),
            new_map_kind: MapKind::Lobby,
            rename_map_modal: false,
            rename_map_input: String::new(),
            delete_map_modal: false,
            external_change_alert: false,
            rmb_flying: false,
            status,
            pending: PendingOps::default(),
        }
    }

    #[must_use]
    pub fn current_map(&self) -> Option<&Map> {
        self.workspace.maps.get(&self.current_map_id)
    }

    pub fn current_map_mut(&mut self) -> Option<&mut Map> {
        self.workspace.maps.get_mut(&self.current_map_id)
    }

    #[must_use]
    pub fn current_editor(&self) -> &EditorMeta {
        static EMPTY: std::sync::OnceLock<EditorMeta> = std::sync::OnceLock::new();
        self.workspace
            .editors
            .get(&self.current_map_id)
            .unwrap_or_else(|| EMPTY.get_or_init(EditorMeta::default))
    }

    pub fn current_editor_mut(&mut self) -> &mut EditorMeta {
        self.workspace
            .editors
            .entry(self.current_map_id.clone())
            .or_default()
    }

    #[must_use]
    pub fn is_dirty(&self) -> bool {
        self.workspace.maps.get(&self.current_map_id) != self.saved_maps.get(&self.current_map_id)
    }

    #[must_use]
    pub fn snapshot(&self) -> Option<Snapshot> {
        Some(Snapshot {
            map: self.current_map()?.clone(),
            editor: self.current_editor().clone(),
        })
    }

    pub fn push_undo(&mut self) {
        if let Some(snap) = self.snapshot() {
            self.history.push(snap);
        }
    }

    pub fn undo(&mut self) {
        let Some(cur) = self.snapshot() else {
            return;
        };
        if let Some(prev) = self.history.undo(cur) {
            if let Some(m) = self.current_map_mut() {
                *m = prev.map;
            }
            *self.current_editor_mut() = prev.editor;
            self.checks_dirty = true;
            self.status = Some((false, String::from("되돌리기 완료")));
        }
    }

    pub fn redo(&mut self) {
        let Some(cur) = self.snapshot() else {
            return;
        };
        if let Some(next) = self.history.redo(cur) {
            if let Some(m) = self.current_map_mut() {
                *m = next.map;
            }
            *self.current_editor_mut() = next.editor;
            self.checks_dirty = true;
            self.status = Some((false, String::from("다시 하기 완료")));
        }
    }

    pub fn select_single(&mut self, id: Option<String>) {
        self.selected.clear();
        if let Some(ref x) = id {
            self.selected.insert(x.clone());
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

    pub fn duplicate_selected(&mut self) {
        if self.selected.is_empty() {
            return;
        }
        self.push_undo();
        let ids = self.selected.clone();
        let created = if let Some(m) = self.current_map_mut() {
            ops::duplicate_entities(m, &ids, Vec3::new(1.0, 0.0, 0.0))
        } else {
            Vec::new()
        };
        if !created.is_empty() {
            self.selected = created.iter().cloned().collect();
            self.primary_selected = created.first().cloned();
            self.checks_dirty = true;
            self.status = Some((false, format!("{}개 복제됨", created.len())));
        }
    }

    pub fn copy_selected(&mut self) {
        if self.selected.is_empty() {
            return;
        }
        if let Some(m) = self.current_map().cloned() {
            let n = self.selected.len();
            self.clipboard = Some((m, self.selected.clone()));
            self.status = Some((false, format!("{n}개 복사됨")));
        }
    }

    pub fn paste_clipboard(&mut self) {
        let Some((src_map, ids)) = self.clipboard.clone() else {
            return;
        };
        self.push_undo();
        // 복사 시점 맵에서 대상만 임시로 복제해 현재 맵에 붙인다
        let mut created = Vec::new();
        if let Some(dst) = self.current_map_mut() {
            let offset = Vec3::new(1.5, 0.0, 0.0);
            for id in &ids {
                if let Some(mut b) = src_map.blocks.iter().find(|v| v.id == *id).cloned() {
                    b.id = dst.fresh_id("block");
                    b.center[0] += offset.x;
                    created.push(b.id.clone());
                    dst.blocks.push(b);
                } else if let Some(mut p) = src_map.props.iter().find(|v| v.id == *id).cloned() {
                    p.id = dst.fresh_id("prop");
                    p.pos[0] += offset.x;
                    created.push(p.id.clone());
                    dst.props.push(p);
                } else if let Some(mut l) = src_map.lights.iter().find(|v| v.id == *id).cloned() {
                    l.id = dst.fresh_id("light");
                    l.pos[0] += offset.x;
                    created.push(l.id.clone());
                    dst.lights.push(l);
                } else if let Some(mut s) = src_map.spawns.iter().find(|v| v.id == *id).cloned() {
                    s.id = dst.fresh_id("spawn");
                    s.pos[0] += offset.x;
                    created.push(s.id.clone());
                    dst.spawns.push(s);
                }
            }
        }
        if !created.is_empty() {
            self.selected = created.iter().cloned().collect();
            self.primary_selected = created.first().cloned();
            self.checks_dirty = true;
            self.status = Some((false, format!("{}개 붙여넣음", created.len())));
        }
    }

    pub fn delete_selected(&mut self) {
        if self.selected.is_empty() {
            return;
        }
        self.push_undo();
        let ids = self.selected.clone();
        let mut editor = self.current_editor().clone();
        if let Some(m) = self.current_map_mut() {
            ops::delete_entities(m, &mut editor, &ids);
        }
        *self.current_editor_mut() = editor;
        self.select_single(None);
        self.checks_dirty = true;
    }

    pub fn align_selected(&mut self, op: AlignOp) {
        if self.selected.is_empty() {
            return;
        }
        self.push_undo();
        let ids = self.selected.clone();
        if let Some(m) = self.current_map_mut() {
            ops::align_entities(m, &ids, op);
        }
        self.checks_dirty = true;
    }

    pub fn toggle_hidden(&mut self, id: &str) {
        let ed = self.current_editor_mut();
        if let Some(pos) = ed.hidden.iter().position(|x| x == id) {
            ed.hidden.remove(pos);
        } else {
            ed.hidden.push(id.to_owned());
        }
    }

    pub fn toggle_locked(&mut self, id: &str) {
        let ed = self.current_editor_mut();
        if let Some(pos) = ed.locked.iter().position(|x| x == id) {
            ed.locked.remove(pos);
        } else {
            ed.locked.push(id.to_owned());
        }
    }

    pub fn group_selected(&mut self, name: String) {
        if self.selected.is_empty() {
            return;
        }
        self.push_undo();
        let ids: Vec<String> = self.selected.iter().cloned().collect();
        let ed = self.current_editor_mut();
        for members in ed.groups.values_mut() {
            members.retain(|x| !ids.contains(x));
        }
        ed.groups.entry(name.clone()).or_default().extend(ids);
        ed.groups.retain(|_, v| !v.is_empty());
        self.status = Some((false, format!("묶음 '{name}' 에 넣었습니다")));
    }

    pub fn ungroup_selected(&mut self) {
        if self.selected.is_empty() {
            return;
        }
        self.push_undo();
        let sel = self.selected.clone();
        let ed = self.current_editor_mut();
        for members in ed.groups.values_mut() {
            members.retain(|x| !sel.contains(x));
        }
        ed.groups.retain(|_, v| !v.is_empty());
    }

    pub fn switch_map(&mut self, id: &str) {
        if !self.workspace.maps.contains_key(id) {
            return;
        }
        // 현재 맵 카메라 자리 기억
        let cam = EditorCameraBookmark {
            pos: self.camera.persp.pos.to_array(),
            yaw: self.camera.persp.yaw,
            pitch: self.camera.persp.pitch,
        };
        self.current_editor_mut().camera = Some(cam);

        self.current_map_id = id.to_owned();
        self.selected.clear();
        self.primary_selected = None;
        self.history.clear();
        self.external_change_alert = false;
        self.checks_dirty = true;
        if let Some(bm) = self.current_editor().camera {
            self.camera.persp.pos = Vec3::from(bm.pos);
            self.camera.persp.yaw = bm.yaw;
            self.camera.persp.pitch = bm.pitch;
        } else {
            self.camera = ViewCamera::default();
        }
    }

    pub fn create_new_map(&mut self) {
        let id = self.new_map_id.trim().to_owned();
        let name = if self.new_map_name.trim().is_empty() {
            id.clone()
        } else {
            self.new_map_name.trim().to_owned()
        };
        let map = match self.new_map_kind {
            MapKind::Lobby => Map::new_lobby(name),
            MapKind::Zone => Map::new_zone(name, [512.0, 512.0], TerrainSpec::default()),
            MapKind::Arena => {
                let mut m = Map::new_lobby(name);
                m.kind = MapKind::Arena;
                m
            }
        };
        self.workspace
            .manifest
            .maps
            .push(nexus_world::WorldMapEntry {
                id: id.clone(),
                name: map.name.clone(),
                kind: map.kind,
                extra: nexus_world::ExtraFields::new(),
            });
        self.workspace.maps.insert(id.clone(), map);
        self.workspace
            .editors
            .insert(id.clone(), EditorMeta::default());
        self.switch_map(&id);
        self.status = Some((false, format!("새 맵 '{id}' 을 만들었습니다")));
    }

    /// 카메라 앞쪽 배치 기준점.
    #[must_use]
    pub fn placement_point_ahead(&self) -> Vec3 {
        if self.camera.top_down {
            Vec3::new(self.camera.ortho.center.x, self.camera.ortho.center.y, 0.0)
        } else {
            let p = self.camera.persp.pos + self.camera.persp.forward() * 8.0;
            Vec3::new(p.x, p.y, p.z.max(0.0))
        }
    }

    pub fn run_checks(&mut self, models: &ModelLibrary) {
        let Some(map) = self.current_map() else {
            return;
        };
        let file_bytes = self
            .workspace
            .file_bytes
            .get(&self.current_map_id)
            .copied()
            .unwrap_or_else(|| map.to_parts().map_or(0, |p| p.total_bytes()));
        let ctx = CheckContext {
            map_spawns: self.workspace.all_map_spawns(),
            available_models: Some(models.available_names.clone()),
            file_bytes: Some(file_bytes),
            ..CheckContext::default()
        };
        let mut perf = estimate_perf(map, file_bytes);
        // 실제로 올라간 .glb 모델이 있으면 소품의 삼각형·드로우 콜을 실측치로 보정
        let mut real_prop_tris = 0usize;
        let mut real_prop_draws = 0usize;
        for p in &map.props {
            if let Some(m) = models.get(&p.model) {
                real_prop_tris += m.triangle_count;
                real_prop_draws += m.part_count;
            } else {
                real_prop_tris += 12;
                real_prop_draws += 6;
            }
        }
        perf.triangles = perf.triangles.saturating_sub(map.props.len() * 400) + real_prop_tris;
        perf.draw_calls = perf.draw_calls.saturating_sub(map.props.len() * 2) + real_prop_draws;
        let issues = map.check(&self.workspace.catalog, &ctx);
        self.perf = perf;
        self.issues = issues;
        self.checks_dirty = false;
    }

    pub fn acknowledge_external_stamp(&mut self) {
        if let Some(dir) = &self.workspace.worlds_dir {
            let stamp = FileStamp::read(&dir.join(&self.current_map_id));
            self.workspace
                .stamps
                .insert(self.current_map_id.clone(), stamp);
        }
    }
}

/// 자동 스크린샷 계획.
#[derive(Debug)]
struct Shot {
    path: PathBuf,
    frame: u64,
    requested: bool,
}

struct EguiWrap {
    ctx: egui::Context,
    state: egui_winit::State,
}

impl std::fmt::Debug for EguiWrap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EguiWrap").finish_non_exhaustive()
    }
}

/// 창 포인터가 에디터 패널·팝업 위에 있는지 판단한다 (`CentralPanel` 제외).
fn editor_takes_pointer(ctx: &egui::Context, pos: Option<Vec2>, [x, y, w, h]: [u32; 4]) -> bool {
    if ctx.egui_is_using_pointer() {
        return true;
    }
    let Some(p) = pos else {
        return false;
    };
    let ppp = ctx.pixels_per_point();
    let in_view =
        p.x >= x as f32 && p.y >= y as f32 && p.x < (x + w) as f32 && p.y < (y + h) as f32;
    !in_view
        || ctx
            .layer_id_at(egui::pos2(p.x / ppp, p.y / ppp))
            .is_some_and(|l| l.order != egui::Order::Background)
}

/// 독립 월드맵 디자이너 앱.
#[derive(Debug)]
pub struct WorldDesignerApp {
    renderer: Option<WgpuRenderer>,
    target: Option<WindowTarget>,
    egui: Option<EguiWrap>,
    carry: TextureCarry,
    meshes: Option<SceneMeshes>,
    models: ModelLibrary,
    state: DesignerState,
    commands: Vec<RenderCommand>,
    labels: Vec<SceneLabel>,
    viewport_px: [u32; 4],
    cursor_px: Option<Vec2>,
    last_cursor_px: Option<Vec2>,
    hovered_handle: Option<GizmoHandle>,
    gizmo_drag: Option<GizmoDrag>,
    ortho_panning: bool,
    last_poll_disk: Instant,
    typing: bool,
    frame: u64,
    shot: Option<Shot>,
    exit: bool,
}

impl WorldDesignerApp {
    #[must_use]
    pub fn new(
        worlds_dir: Option<PathBuf>,
        catalog_path: Option<PathBuf>,
        initial_map: Option<String>,
    ) -> Self {
        let state = DesignerState::new(worlds_dir, catalog_path, initial_map);
        let mut models = ModelLibrary::default();
        models.scan(state.workspace.project_root.as_deref());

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
            meshes: None,
            models,
            state,
            commands: Vec::with_capacity(1024),
            labels: Vec::with_capacity(64),
            viewport_px: [0, 0, 1280, 720],
            cursor_px: None,
            last_cursor_px: None,
            hovered_handle: None,
            gizmo_drag: None,
            ortho_panning: false,
            last_poll_disk: Instant::now(),
            typing: false,
            frame: 0,
            shot,
            exit: false,
        }
    }

    fn ensure_map_models(&mut self) {
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        let Some(map) = self.state.current_map() else {
            return;
        };
        let names: Vec<String> = map
            .props
            .iter()
            .map(|p| p.model.clone())
            .chain(map.interactables.iter().map(|i| i.model.clone()))
            .filter(|n| !n.is_empty())
            .collect();
        let proj = self.state.workspace.project_root.as_deref();
        for name in names {
            if let Some(warn) = self.models.ensure(renderer, proj, &name) {
                eprintln!("{warn}");
            }
        }
    }

    fn apply_pending_ops(&mut self) {
        let ops = std::mem::take(&mut self.state.pending);
        if let Some(kind) = ops.open_dialog {
            let start = self.state.workspace.worlds_dir.as_deref().or(self
                .state
                .workspace
                .project_root
                .as_deref());
            self.state.dialog = Some(FileDialog::open(kind, start));
        }
        if ops.save {
            self.save_current_map();
        }
        if ops.focus_selected {
            self.focus_on_selected();
        }
        if ops.reload_external {
            let id = self.state.current_map_id.clone();
            match self.state.workspace.reload_map(&id) {
                Ok(()) => {
                    if let Some(m) = self.state.workspace.maps.get(&id).cloned() {
                        self.state.saved_maps.insert(id.clone(), m);
                    }
                    if let Some(e) = self.state.workspace.editors.get(&id).cloned() {
                        self.state.saved_editors.insert(id, e);
                    }
                    self.state.external_change_alert = false;
                    self.state.history.clear();
                    self.state.checks_dirty = true;
                    if let (Some(meshes), Some(r)) = (self.meshes.as_mut(), self.renderer.as_mut())
                    {
                        meshes.clear_terrain(r);
                    }
                    self.state.status = Some((false, String::from("디스크에서 다시 불러왔습니다")));
                }
                Err(e) => self.state.status = Some((true, e)),
            }
        }
        if ops.quit {
            self.exit = true;
        }
    }

    fn save_current_map(&mut self) {
        if self.state.workspace.worlds_dir.is_none() {
            self.state.dialog = Some(FileDialog::open(DialogKind::WorldsFolder, None));
            self.state.status = Some((false, String::from("저장할 폴더를 선택해 주세요")));
            return;
        }
        // 카메라 북마크 기록
        self.state.current_editor_mut().camera = Some(EditorCameraBookmark {
            pos: self.state.camera.persp.pos.to_array(),
            yaw: self.state.camera.persp.yaw,
            pitch: self.state.camera.persp.pitch,
        });
        let id = self.state.current_map_id.clone();
        match self.state.workspace.save_map(&id) {
            Ok(bytes) => {
                if let Some(m) = self.state.workspace.maps.get(&id).cloned() {
                    self.state.saved_maps.insert(id.clone(), m);
                }
                if let Some(e) = self.state.workspace.editors.get(&id).cloned() {
                    self.state.saved_editors.insert(id.clone(), e);
                }
                self.state.external_change_alert = false;
                self.state.checks_dirty = true;
                self.state.status = Some((
                    false,
                    format!("저장 완료: '{id}' ({:.1} KB)", bytes as f64 / 1024.0),
                ));
            }
            Err(e) => self.state.status = Some((true, e)),
        }
    }

    fn focus_on_selected(&mut self) {
        let Some(map) = self.state.current_map() else {
            return;
        };
        if let Some(pid) = self.state.primary_selected.as_deref()
            && let Some((lo, hi)) = ops::entity_bounds(map, &self.models, pid)
        {
            let center = (lo + hi) * 0.5;
            let radius = ((hi - lo) * 0.5).length().max(1.5);
            self.state.camera.focus_on(center, radius);
            return;
        }
        self.state.camera.focus_on(Vec3::ZERO, 10.0);
    }

    fn handle_dialog_result(&mut self, kind: DialogKind, path: PathBuf) {
        match kind {
            DialogKind::WorldsFolder => {
                let ws = WorldWorkspace::open(&path, self.state.workspace.catalog_path.as_deref());
                self.models.scan(ws.project_root.as_deref());
                let start = ws.manifest.start_map.clone();
                self.state.workspace = ws;
                self.state.saved_maps = self.state.workspace.maps.clone();
                self.state.saved_editors = self.state.workspace.editors.clone();
                self.state.switch_map(&start);
                if let (Some(meshes), Some(r)) = (self.meshes.as_mut(), self.renderer.as_mut()) {
                    meshes.clear_terrain(r);
                }
                self.state.status = Some((false, format!("월드 폴더 열림: {}", path.display())));
            }
            DialogKind::CatalogJson => match self.state.workspace.load_catalog(&path) {
                Ok(()) => {
                    self.state.checks_dirty = true;
                    self.state.status = Some((false, format!("카탈로그 읽음: {}", path.display())));
                }
                Err(e) => self.state.status = Some((true, e)),
            },
        }
    }

    fn viewport_local(&self, pos: Vec2) -> Option<Vec2> {
        let [x, y, w, h] = self.viewport_px;
        let lx = pos.x - x as f32;
        let ly = pos.y - y as f32;
        (lx >= 0.0 && ly >= 0.0 && lx < w as f32 && ly < h as f32).then_some(Vec2::new(lx, ly))
    }

    fn update_gizmo_drag(&mut self, local_px: Vec2) {
        let Some(drag) = self.gizmo_drag.clone() else {
            return;
        };
        let (ray_o, ray_d) = self.state.camera.screen_ray(local_px);
        let mut next_map = drag.start_snapshot.map.clone();

        match drag.mode {
            GizmoMode::Move => {
                let axis = drag.handle.axis_dir();
                let s = scene::closest_axis_param(ray_o, ray_d, drag.start_origin, axis);
                let raw_delta = s - drag.start_param;
                let snapped = ops::snap(raw_delta, self.state.snap_grid);
                let delta = axis * snapped;
                for id in &self.state.selected {
                    if !self.state.current_editor().locked.iter().any(|l| l == id) {
                        ops::translate_entity(&mut next_map, id, delta);
                    }
                }
            }
            GizmoMode::Rotate => {
                if let Some(t) = scene::intersect_plane_z(ray_o, ray_d, drag.start_origin.z) {
                    let hit = ray_o + ray_d * t;
                    let v = hit.truncate() - drag.start_origin.truncate();
                    let cur_angle = v.y.atan2(v.x);
                    let raw_deg = (cur_angle - drag.start_angle).to_degrees();
                    let deg = ops::snap(raw_deg, self.state.snap_angle);
                    for id in &self.state.selected {
                        if !self.state.current_editor().locked.iter().any(|l| l == id) {
                            ops::rotate_entity_yaw(&mut next_map, id, deg);
                        }
                    }
                }
            }
            GizmoMode::Scale => {
                let axis = drag.handle.axis_dir();
                let s = scene::closest_axis_param(ray_o, ray_d, drag.start_origin, axis);
                let delta = ops::snap(s - drag.start_param, self.state.snap_grid);
                ops::scale_entity(&mut next_map, &drag.primary_id, axis, delta);
            }
            GizmoMode::FaceResize => {
                let normal = drag.handle.axis_dir();
                let s = scene::closest_axis_param(ray_o, ray_d, drag.start_origin, normal);
                let delta = ops::snap(s - drag.start_param, self.state.snap_grid);
                ops::resize_block_face(&mut next_map, &drag.primary_id, normal, delta);
            }
        }

        if let Some(m) = self.state.current_map_mut() {
            *m = next_map;
        }
        self.state.checks_dirty = true;
    }

    fn run_egui(&mut self) -> Option<(UiFrame, panels::PanelOutput)> {
        let (egui_wrap, target) = (self.egui.as_mut()?, self.target.as_ref()?);
        let raw = egui_wrap.state.take_egui_input(target.window());
        let mut dialog_done: Option<(DialogKind, Option<PathBuf>)> = None;
        let mut panel_out = panels::PanelOutput::default();

        let output = egui_wrap.ctx.run_ui(raw, |ui| {
            let ctx = ui.ctx().clone();
            if let Some(dlg) = self.state.dialog.as_mut()
                && let Some(picked) = dlg.show(&ctx)
            {
                dialog_done = Some((dlg.kind, picked));
            }
            panel_out = panels::show_all(ui, &mut self.state, &self.models, &self.labels);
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
            panel_out,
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
                .and_then(|c| save_capture_png(&shot.path, &c))
            {
                Ok(()) => println!("스크린샷 저장 — {}", shot.path.display()),
                Err(e) => eprintln!("스크린샷 실패 — {e}"),
            }
            self.exit = true;
        }
    }
}

impl App for WorldDesignerApp {
    fn init(&mut self, target: &WindowTarget) -> Result<(), String> {
        let (width, height) = target.size();
        let mut renderer =
            WgpuRenderer::new(target.clone(), width, height).map_err(|e| e.to_string())?;
        let info = renderer.device_info();
        println!(
            "HyperTrigger 월드맵 디자이너 — {} | {:?} | {width}x{height}",
            info.name, info.backend
        );

        let meshes = SceneMeshes::init(&mut renderer)?;

        let ctx = egui::Context::default();
        if let Some((font_path, bytes)) = load_korean_font_bytes() {
            println!("월드맵 디자이너 한글 폰트 — {font_path}");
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
        self.meshes = Some(meshes);
        self.target = Some(target.clone());
        self.ensure_map_models();
        Ok(())
    }

    fn window_event(&mut self, target: &WindowTarget, event: &WindowEvent) -> bool {
        let mut egui_consumed = false;
        if let Some(e) = self.egui.as_mut() {
            egui_consumed = e.state.on_window_event(target.window(), event).consumed;
        }
        let ui_blocks = self
            .egui
            .as_ref()
            .is_some_and(|e| editor_takes_pointer(&e.ctx, self.cursor_px, self.viewport_px));

        match event {
            WindowEvent::CursorMoved { position, .. } => {
                let p = Vec2::new(position.x as f32, position.y as f32);
                let delta = self.last_cursor_px.map_or(Vec2::ZERO, |prev| p - prev);
                self.last_cursor_px = Some(p);
                self.cursor_px = Some(p);

                if self.ortho_panning && self.state.camera.top_down {
                    self.state.camera.ortho.pan_by_pixels(delta);
                } else if self.gizmo_drag.is_some()
                    && let Some(local) = self.viewport_local(p)
                {
                    self.update_gizmo_drag(local);
                } else if !ui_blocks
                    && let Some(local) = self.viewport_local(p)
                    && let Some(pid) = self.state.primary_selected.as_deref()
                    && let Some(map) = self.state.current_map()
                {
                    self.hovered_handle = scene::pick_gizmo(
                        &self.state.camera,
                        local,
                        map,
                        &self.models,
                        pid,
                        self.state.gizmo_mode,
                    );
                } else {
                    self.hovered_handle = None;
                }
            }
            WindowEvent::MouseWheel { delta, .. } if !ui_blocks => {
                let steps = match delta {
                    MouseScrollDelta::LineDelta(_, y) => *y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 32.0,
                };
                if self.state.camera.top_down {
                    let cursor = self
                        .cursor_px
                        .and_then(|p| self.viewport_local(p))
                        .unwrap_or(Vec2::new(
                            self.viewport_px[2] as f32 * 0.5,
                            self.viewport_px[3] as f32 * 0.5,
                        ));
                    self.state.camera.ortho.zoom_at(steps, cursor);
                } else {
                    let fwd = self.state.camera.persp.forward();
                    self.state.camera.persp.pos += fwd * (steps * 2.0);
                }
            }
            WindowEvent::MouseInput { state, button, .. } => match (button, state) {
                (WinitMouseButton::Right, ElementState::Pressed) if !ui_blocks => {
                    if self.state.camera.top_down {
                        self.ortho_panning = true;
                    } else {
                        self.state.rmb_flying = true;
                    }
                }
                (WinitMouseButton::Right, ElementState::Released) => {
                    self.state.rmb_flying = false;
                    self.ortho_panning = false;
                }
                (WinitMouseButton::Middle, ElementState::Pressed)
                    if !ui_blocks && self.state.camera.top_down =>
                {
                    self.ortho_panning = true;
                }
                (WinitMouseButton::Middle, ElementState::Released) => {
                    self.ortho_panning = false;
                }
                (WinitMouseButton::Left, ElementState::Pressed) if !ui_blocks => {
                    if let Some(p) = self.cursor_px
                        && let Some(local) = self.viewport_local(p)
                    {
                        // 1) 먼저 기즈모 손잡이 확인
                        let gizmo_hit = self
                            .state
                            .primary_selected
                            .clone()
                            .filter(|pid| {
                                !self.state.current_editor().locked.iter().any(|l| l == pid)
                            })
                            .and_then(|pid| {
                                let map = self.state.current_map()?;
                                let h = scene::pick_gizmo(
                                    &self.state.camera,
                                    local,
                                    map,
                                    &self.models,
                                    &pid,
                                    self.state.gizmo_mode,
                                )?;
                                Some((pid, h))
                            });

                        if let Some((pid, handle)) = gizmo_hit {
                            if let (Some(map), Some(snap)) =
                                (self.state.current_map(), self.state.snapshot())
                                && let Some(origin) = ops::entity_position(map, &pid)
                            {
                                let (ray_o, ray_d) = self.state.camera.screen_ray(local);
                                let start_param = scene::closest_axis_param(
                                    ray_o,
                                    ray_d,
                                    origin,
                                    handle.axis_dir(),
                                );
                                let start_angle = scene::intersect_plane_z(ray_o, ray_d, origin.z)
                                    .map_or(0.0, |t| {
                                        let hit = ray_o + ray_d * t;
                                        let v = hit.truncate() - origin.truncate();
                                        v.y.atan2(v.x)
                                    });
                                self.gizmo_drag = Some(GizmoDrag {
                                    handle,
                                    mode: self.state.gizmo_mode,
                                    primary_id: pid,
                                    start_origin: origin,
                                    start_param,
                                    start_angle,
                                    start_snapshot: snap,
                                });
                            }
                        } else if let Some(map) = self.state.current_map() {
                            // 2) 배치물 피킹
                            let hit = scene::pick_entity(
                                &self.state.camera,
                                local,
                                map,
                                self.state.current_editor(),
                                &self.models,
                                &self.state.overlays,
                            );
                            let multi = self.egui.as_ref().is_some_and(|e| {
                                e.ctx.input(|i| i.modifiers.command || i.modifiers.shift)
                            });
                            match (hit, multi) {
                                (Some(id), true) => self.state.toggle_select(id),
                                (Some(id), false) => self.state.select_single(Some(id)),
                                (None, false) => self.state.select_single(None),
                                (None, true) => {}
                            }
                        }
                    }
                }
                (WinitMouseButton::Left, ElementState::Released) => {
                    if let Some(drag) = self.gizmo_drag.take() {
                        // 실제로 바뀌었으면 시작 스냅샷을 한 단계로 undo 스택에 넣는다
                        if self.state.current_map() != Some(&drag.start_snapshot.map) {
                            self.state.history.push(drag.start_snapshot);
                        }
                    }
                }
                _ => {}
            },
            _ => {}
        }

        // CentralPanel 위 마우스 조작은 앱이 소비하도록 반환
        egui_consumed && ui_blocks
    }

    fn fixed_update(&mut self, dt: Duration, input: &Input) {
        if self.typing || self.state.dialog.is_some() {
            return;
        }
        let dt_s = dt.as_secs_f32();
        let fast = input.key_held(KeyCode::ShiftLeft) || input.key_held(KeyCode::ShiftRight);
        let speed = if fast { FLY_SPEED * 2.8 } else { FLY_SPEED };

        if self.state.camera.top_down {
            // 탑다운 WASD 팬
            let mut mv = Vec2::ZERO;
            if input.key_held(KeyCode::KeyW) {
                mv.y += 1.0;
            }
            if input.key_held(KeyCode::KeyS) {
                mv.y -= 1.0;
            }
            if input.key_held(KeyCode::KeyD) {
                mv.x += 1.0;
            }
            if input.key_held(KeyCode::KeyA) {
                mv.x -= 1.0;
            }
            if mv.length_squared() > 0.0 {
                let scale = (self.state.camera.ortho.view_height * 0.5).max(8.0);
                self.state.camera.ortho.center += mv.normalize() * (scale * dt_s);
            }
            return;
        }

        // 자유 3D 시점 (HyperTrigger 관찰 모드와 동일: 오른쪽 버튼 끌기 + WASD·QE)
        if self.state.rmb_flying || input.button_held(MouseButton::Right) {
            let (mx, my) = input.mouse_motion();
            if mx * mx + my * my > 0.0 {
                self.state.camera.persp.look(mx, my, LOOK_SENS);
            }
            let (right, _, fwd) = self.state.camera.persp.basis();
            let mut dir = Vec3::ZERO;
            if input.key_held(KeyCode::KeyW) {
                dir += fwd;
            }
            if input.key_held(KeyCode::KeyS) {
                dir -= fwd;
            }
            if input.key_held(KeyCode::KeyD) {
                dir += right;
            }
            if input.key_held(KeyCode::KeyA) {
                dir -= right;
            }
            if input.key_held(KeyCode::KeyE) {
                dir += Vec3::Z;
            }
            if input.key_held(KeyCode::KeyQ) {
                dir -= Vec3::Z;
            }
            if dir.length_squared() > 0.0 {
                self.state.camera.persp.pos += dir.normalize() * (speed * dt_s);
            }
        }
    }

    fn render(&mut self, _alpha: f32) {
        self.frame += 1;

        // 1.5초마다 디스크 외부 변경 확인 (요구사항 7.6)
        if self.last_poll_disk.elapsed() >= Duration::from_millis(1500) {
            self.last_poll_disk = Instant::now();
            if !self.state.external_change_alert
                && self
                    .state
                    .workspace
                    .is_modified_externally(&self.state.current_map_id)
            {
                self.state.external_change_alert = true;
            }
        }

        if self.state.checks_dirty {
            self.state.run_checks(&self.models);
        }

        let Some((mut ui_frame, panel_out)) = self.run_egui() else {
            return;
        };
        self.viewport_px = panel_out.viewport_px;
        self.state
            .camera
            .set_viewport(self.viewport_px[2], self.viewport_px[3]);

        // 모델 서랍 미리보기 썸네일 지연 생성 (프레임당 최대 4개)
        if let Some(e) = self.egui.as_ref()
            && !panel_out.visible_drawer_models.is_empty()
        {
            self.models
                .ensure_thumbnails(&e.ctx, &panel_out.visible_drawer_models, 4);
        }

        // 모델 서랍에서 3D 뷰로 끌어다 놓기 처리
        if let Some((model_name, local_px)) = panel_out.dropped_model
            && let Some(map) = self.state.current_map()
            && let Some(pos) = scene::pick_placement_point(&self.state.camera, local_px, map)
        {
            self.state.add_prop_at(&model_name, pos);
        }

        self.apply_pending_ops();
        self.ensure_map_models();
        self.carry.apply_to(&mut ui_frame);

        // 하늘 · 지형 메쉬 동기화
        if let (Some(renderer), Some(meshes), Some(map)) = (
            self.renderer.as_mut(),
            self.meshes.as_mut(),
            self.state.current_map(),
        ) {
            meshes.ensure_sky(renderer, &map.environment, &map.name);
            meshes.sync_terrain(renderer, map, self.state.camera.eye_pos());
        }

        // 렌더 명령 구성
        self.commands.clear();
        self.labels.clear();
        let clear_col = self
            .state
            .current_map()
            .map_or([0.12, 0.14, 0.18], |m| m.environment.sky_color);
        self.commands.push(RenderCommand::Clear {
            color: [clear_col[0], clear_col[1], clear_col[2], 1.0],
        });

        if let (Some(meshes), Some(map)) = (self.meshes.as_ref(), self.state.current_map()) {
            scene::build_scene(
                map,
                self.state.current_editor(),
                &self.models,
                meshes,
                &self.state.camera,
                self.viewport_px,
                &self.state.overlays,
                &self.state.selected,
                self.state.primary_selected.as_deref(),
                self.state.gizmo_mode,
                self.hovered_handle,
                &mut self.commands,
                &mut self.labels,
            );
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
