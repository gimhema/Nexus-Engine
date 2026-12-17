//! 3D 탭 — `models/` 의 glTF(.glb/.gltf)와 3D 원본(.model.ron) 목록, 파일 감시, 궤도 카메라.
//! 원본은 고칠 때마다 그 자리에서 빌드해 보여 준다 (파일로 내보내기는 `worldcanvas model`).
//!
//! 조작: 왼쪽 드래그 = 회전 · 오른쪽/가운데 드래그 = 이동 · 휠 = 확대 · 더블클릭 = 초기화.
//! 애니메이션: 클립 선택 · 재생/멈춤 · 속도 · 시간 막대 · 뼈대 표시.
//!
//! `WORLDCANVAS_ANIM_TIME=0.5` — 멈춘 채 그 시각 자세로 시작 (스크린샷 확인용).
//! `WORLDCANVAS_ANGLE=20,10` — 처음 시점 (yaw°, pitch°, 0,0 = 정면).
//! `WORLDCANVAS_CLIP=walk` · `WORLDCANVAS_BONES=0` — 처음 클립, 뼈대 끄기.
//! `WORLDCANVAS_FOCUS=head` — 얼굴 확대로 시작.
//! `WORLDCANVAS_ORTHO=1` · `WORLDCANVAS_CREASE=0` — 정사영 아이소메트릭, 내부 선화 끄기.
//! `WORLDCANVAS_GRID=0` — 바닥 격자 숨기기.
//!
//! 주석: [주석] 을 켜고 모델 표면을 클릭하면 번호 핀이 꽂힌다. 핀은 그 표면 점(삼각형·무게중심)을
//! 따라 애니메이션·표정에도 붙어 다니고, 원본이 다시 빌드되면 같은 이름 부품의 가장 가까운 점으로
//! 옮겨 붙는다. [대화창으로 보내기] 는 핀이 보이는 뷰 스크린샷과 핀마다 부품·뼈·재질·좌표·메모를
//! 프롬프트 입력창에 붙인다.
//! `WORLDCANVAS_PINS=0.5,0.3:메모;0.4,0.6:메모` — 뷰 비율 좌표에 핀을 꽂고 시작 (스크린샷 확인용).
//! `WORLDCANVAS_PINS_SEND=1` — 그 핀들을 바로 대화창으로 보낸다.
//!
//! 레퍼런스: [레퍼런스] 를 켜고 `reference/`(`WORLDCANVAS_REFS`)의 그림을 고르면 같은 방향에서 본 모델 위에
//! 겹쳐 그린다. 8방향 시트는 방향 버튼이 카메라를 그 각도(정사영 30°)로 맞춘다. [차이] 는 레퍼런스에만
//! 있는 곳을 빨강, 모델에만 있는 곳을 파랑으로 칠하고 실루엣 일치율·구간별 폭 차이를 보여 준다.
//! `WORLDCANVAS_REF=reference/CharSheet/case1.webp` · `WORLDCANVAS_REF_DIR=SE` · `WORLDCANVAS_REF_MODE=diff`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, TextureHandle};
use eframe::egui_wgpu;
use glam::{Mat4, Vec2, Vec3};

use crate::model3d::{self, Model};
use crate::refimg::{self, Compare, Crop, Mask, RefImage};
use crate::render3d::{Paint, Shading};

/// 레퍼런스 겹쳐 보기 상태.
struct RefOverlay {
    on: bool,
    root: PathBuf,
    files: Vec<PathBuf>,
    path: Option<PathBuf>,
    img: Option<Arc<RefImage>>,
    error: Option<String>,
    /// 시트 칸 (`refimg::SHEET_DIRS` 번호).
    cell: usize,
    diff: bool,
    opacity: f32,
    /// 칸 그림·실루엣 (그림·칸이 바뀔 때만 다시 만든다).
    crop: Option<(PathBuf, usize, Crop, Mask)>,
    crop_tex: Option<TextureHandle>,
    /// 마지막 비교와 그 조건.
    cmp: Option<Compare>,
    cmp_key: String,
    diff_tex: Option<TextureHandle>,
    /// 비교한 시점의 화면 축 (yaw°, pitch°).
    cmp_view: (f32, f32),
}

impl RefOverlay {
    fn new() -> Self {
        let env = |k: &str| std::env::var(k).ok();
        let path = env("WORLDCANVAS_REF").map(PathBuf::from);
        let cell = env("WORLDCANVAS_REF_DIR")
            .and_then(|d| refimg::SHEET_DIRS.iter().position(|(n, _, _)| *n == d))
            .unwrap_or(0);
        let mut r = Self {
            on: path.is_some(),
            root: env("WORLDCANVAS_REFS").map_or_else(|| PathBuf::from("reference"), PathBuf::from),
            files: Vec::new(),
            path,
            img: None,
            error: None,
            cell,
            diff: env("WORLDCANVAS_REF_MODE").is_some_and(|m| m == "diff"),
            opacity: 0.5,
            crop: None,
            crop_tex: None,
            cmp: None,
            cmp_key: String::new(),
            diff_tex: None,
            cmp_view: (0.0, 0.0),
        };
        r.rescan();
        r
    }

    /// `reference/` 아래 그림 목록 (하위 폴더 포함).
    fn rescan(&mut self) {
        fn walk(dir: &Path, out: &mut Vec<PathBuf>, depth: u32) {
            let Ok(rd) = std::fs::read_dir(dir) else {
                return;
            };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    if depth < 3 {
                        walk(&p, out, depth + 1);
                    }
                } else if p.extension().is_some_and(|x| {
                    let x = x.to_string_lossy().to_lowercase();
                    matches!(x.as_str(), "png" | "jpg" | "jpeg" | "webp")
                }) {
                    out.push(p);
                }
            }
        }
        let mut files = Vec::new();
        walk(&self.root, &mut files, 0);
        files.sort();
        self.files = files;
    }

    /// 고른 그림을 읽는다 (바뀌었을 때만).
    fn ensure_image(&mut self) {
        let Some(path) = &self.path else {
            return;
        };
        if self.img.is_some() || self.error.is_some() {
            return;
        }
        match RefImage::load(path) {
            Ok(img) => self.img = Some(Arc::new(img)),
            Err(e) => self.error = Some(e),
        }
    }

    fn select(&mut self, path: PathBuf) {
        if self.path.as_ref() != Some(&path) {
            self.path = Some(path);
            self.img = None;
            self.error = None;
            self.crop = None;
            self.crop_tex = None;
            self.cmp = None;
            self.cmp_key.clear();
        }
    }

    /// 지금 비교 요약 (주석 보내기에 붙인다).
    fn summary(&self) -> Option<String> {
        let c = self.cmp.as_ref()?;
        let name = self
            .img
            .as_ref()
            .filter(|i| i.is_sheet())
            .map_or("지금 시점", |_| refimg::SHEET_DIRS[self.cell].0);
        Some(refimg::summary(name, c))
    }
}

/// 비교용 모프 가중치 — 기본값에 애니메이션이 건 값을 덮는다 (표정·직접 조절은 뺀다).
pub fn base_morph(model: &Model, pose: &model3d::Pose) -> Vec<(usize, Vec<f32>)> {
    model
        .morph_groups
        .iter()
        .map(|g| {
            let w = pose
                .morph
                .iter()
                .find(|(m, _)| *m == g.gltf_mesh)
                .map_or_else(|| g.defaults.clone(), |(_, w)| w.clone());
            (g.gltf_mesh, w)
        })
        .collect()
}

/// 모델 표면에 꽂은 주석 핀.
#[derive(Clone, Debug)]
struct Pin {
    /// 핀을 꽂은 모델 파일 — 다른 모델을 보는 동안은 숨긴다.
    path: PathBuf,
    mesh: usize,
    tri: usize,
    bary: [f32; 3],
    /// 삼각형 번호가 맞는 모델 세대.
    generation: u64,
    /// 마지막으로 계산한 월드 위치 (미터).
    pos: Vec3,
    part: String,
    bone: Option<String>,
    material: String,
    note: String,
    /// 다시 빌드된 모델에서 부품을 못 찾았다 — 마지막 위치에 그대로 둔다.
    lost: bool,
}

/// 주석 스크린샷 요청 표시 (`egui::UserData` 로 넘겨 다른 캡처와 구별한다).
#[derive(Debug)]
pub struct AnnotationShot;

/// 대화창에 붙일 주석 — 뷰 영역(포인트 단위)과 프롬프트 본문 (스크린샷 경로는 저장한 쪽이 채운다).
#[derive(Debug)]
pub struct AnnotationRequest {
    pub rect: Rect,
    pub model: PathBuf,
    /// `{shot}` 자리에 스크린샷 경로가 들어간다.
    pub text: String,
}

pub struct ModelFile {
    pub path: PathBuf,
    modified: Option<SystemTime>,
    model: Option<Arc<Model>>,
    error: Option<String>,
    generation: u64,
}

impl ModelFile {
    pub fn name(&self) -> String {
        self.path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }
}

#[derive(Clone, Copy, Debug)]
struct Camera {
    yaw: f32,
    pitch: f32,
    distance: f32,
    target: Vec3,
}

impl Camera {
    fn fit(model: &Model) -> Self {
        // WORLDCANVAS_ANGLE=yaw°,pitch° — 스크린샷 확인용 시점 (0,0 = 정면).
        let (yaw, pitch) = std::env::var("WORLDCANVAS_ANGLE")
            .ok()
            .and_then(|s| {
                let (a, b) = s.split_once(',')?;
                Some((
                    a.trim().parse::<f32>().ok()?.to_radians(),
                    b.trim().parse::<f32>().ok()?.to_radians(),
                ))
            })
            .unwrap_or((0.6, 0.35));
        let mut cam = Self {
            yaw,
            pitch,
            distance: model.radius() * 2.8,
            target: model.center(),
        };
        // WORLDCANVAS_FOCUS=head — 얼굴 확대로 시작.
        if std::env::var("WORLDCANVAS_FOCUS").is_ok_and(|f| f == "head") {
            cam.focus_head(model);
        }
        cam
    }

    /// 얼굴 확대 — 모델 위쪽(머리 높이)을 가까이.
    fn focus_head(&mut self, model: &Model) {
        let h = (model.max.y - model.min.y).max(1e-3);
        let c = model.center();
        self.target = Vec3::new(c.x, model.max.y - h * 0.24, c.z);
        self.distance = h * 0.8;
    }

    /// 고정 시점 (yaw°, pitch°) — 거리·초점은 그대로.
    fn set_angle(&mut self, yaw: f32, pitch: f32) {
        self.yaw = yaw.to_radians();
        self.pitch = pitch.to_radians();
    }

    fn eye(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        self.target + Vec3::new(cp * sy, sp, cp * cy) * self.distance
    }

    fn view_proj(&self, aspect: f32, ortho: bool) -> Mat4 {
        let view = glam::camera::rh::view::look_at_mat4(self.eye(), self.target, Vec3::Y);
        let proj = if ortho {
            let half_h = self.distance * (22.5f32.to_radians()).tan();
            let half_w = half_h * aspect.max(0.01);
            glam::camera::rh::proj::directx::orthographic(
                -half_w,
                half_w,
                -half_h,
                half_h,
                -self.distance * 10.0,
                self.distance * 10.0,
            )
        } else {
            glam::camera::rh::proj::directx::perspective(
                45f32.to_radians(),
                aspect.max(0.01),
                self.distance * 0.01,
                self.distance * 100.0,
            )
        };
        proj * view
    }
}

pub struct View3d {
    dir: PathBuf,
    pub files: Vec<ModelFile>,
    pub selected: Option<usize>,
    camera: Option<Camera>,
    /// 지금 카메라를 맞춘 파일 — 다른 파일을 고르면 카메라를 다시 맞춘다.
    camera_for: Option<PathBuf>,
    grid: bool,
    /// 재생할 클립 (`None` = 기본 자세).
    clip: Option<usize>,
    playing: bool,
    time: f32,
    speed: f32,
    bones: bool,
    shading: Shading,
    outline: bool,
    crease: bool,
    ortho: bool,
    cam_light: bool,
    /// 스프링 본 물리.
    physics: bool,
    spring: crate::model3d::SpringState,
    /// 시뮬레이션용 직전 프레임 시각.
    spring_clock: Option<f64>,
    /// 표정 가중치 (`Model::expressions` 순서).
    expr: Vec<f32>,
    /// 모프 직접 조절 (`Model::morph_groups` 순서, 타깃마다).
    morph: Vec<Vec<f32>>,
    last_input_time: Option<f64>,
    next_generation: u64,
    /// 주석 모드 — 클릭하면 핀을 꽂는다 (드래그 회전은 그대로).
    annotate: bool,
    pins: Vec<Pin>,
    /// 방금 꽂은 핀 — 메모 입력창에 초점을 준다.
    focus_pin: Option<usize>,
    /// `WORLDCANVAS_PINS` — 첫 프레임에 꽂을 (x비율, y비율, 메모).
    env_pins: Vec<(f32, f32, String)>,
    /// [대화창으로 보내기] 를 눌렀다 — 뷰어가 가져간다.
    request: Option<AnnotationRequest>,
    /// 지난 프레임의 뷰 영역과 시점 설명 (보내기용).
    last_rect: Option<Rect>,
    last_view: String,
    /// `WORLDCANVAS_PINS_SEND=1` — 환경 변수 핀을 꽂은 뒤 바로 대화창으로 보낸다 (확인용).
    auto_send: bool,
    reference: RefOverlay,
}

impl std::fmt::Debug for View3d {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("View3d").field("dir", &self.dir).finish()
    }
}

impl View3d {
    pub fn new() -> Self {
        let dir = std::env::var("WORLDCANVAS_MODELS")
            .map_or_else(|_| PathBuf::from("models"), PathBuf::from);
        let mut v = Self {
            dir,
            files: Vec::new(),
            selected: None,
            camera: None,
            camera_for: None,
            grid: !std::env::var("WORLDCANVAS_GRID").is_ok_and(|v| v == "0"),
            clip: None,
            playing: true,
            time: 0.0,
            speed: 1.0,
            bones: true,
            shading: Shading::Lit,
            outline: true,
            crease: !std::env::var("WORLDCANVAS_CREASE").is_ok_and(|v| v == "0"),
            ortho: std::env::var("WORLDCANVAS_ORTHO").is_ok_and(|v| v == "1"),
            cam_light: !std::env::var("WORLDCANVAS_CAM_LIGHT").is_ok_and(|v| v == "0"),
            physics: true,
            spring: crate::model3d::SpringState::default(),
            spring_clock: None,
            expr: Vec::new(),
            morph: Vec::new(),
            last_input_time: None,
            next_generation: 1,
            annotate: false,
            pins: Vec::new(),
            focus_pin: None,
            env_pins: std::env::var("WORLDCANVAS_PINS")
                .map(|s| parse_env_pins(&s))
                .unwrap_or_default(),
            request: None,
            last_rect: None,
            last_view: String::new(),
            auto_send: std::env::var("WORLDCANVAS_PINS_SEND").is_ok_and(|v| v == "1"),
            reference: RefOverlay::new(),
        };
        if !v.env_pins.is_empty() {
            v.annotate = true;
        }
        v.rescan();
        if let Ok(want) = std::env::var("WORLDCANVAS_SELECT_MODEL") {
            v.selected = v.files.iter().position(|f| {
                f.name() == want || f.path.file_stem().is_some_and(|s| s == want.as_str())
            });
        }
        v
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// 모델이 로드되어 준비되었는지 여부.
    pub fn has_model(&self) -> bool {
        self.selected
            .and_then(|i| self.files.get(i))
            .is_some_and(|f| f.model.is_some())
            && self.camera.is_some()
    }

    /// 전신 피팅 카메라로 맞춘 뒤 지정한 각도(yaw°, pitch°)로 전환한다.
    pub fn set_view_angle(&mut self, yaw_deg: f32, pitch_deg: f32) {
        if let Some(model) = self
            .selected
            .and_then(|i| self.files.get(i))
            .and_then(|f| f.model.as_ref())
        {
            let mut cam = Camera::fit(model);
            cam.set_angle(yaw_deg, pitch_deg);
            self.camera = Some(cam);
        }
    }

    /// 얼굴 확대 초점으로 맞춘 뒤 지정한 각도(yaw°, pitch°)로 전환한다.
    pub fn focus_head_angle(&mut self, yaw_deg: f32, pitch_deg: f32) {
        if let Some(model) = self
            .selected
            .and_then(|i| self.files.get(i))
            .and_then(|f| f.model.as_ref())
        {
            let mut cam = Camera::fit(model);
            cam.focus_head(model);
            cam.set_angle(yaw_deg, pitch_deg);
            self.camera = Some(cam);
        }
    }

    pub fn rescan(&mut self) {
        let mut paths: Vec<PathBuf> = std::fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                let name = p
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase();
                name.ends_with(".glb")
                    || name.ends_with(".gltf")
                    || name.ends_with(".vrm")
                    || name.ends_with(".model.ron")
            })
            .collect();
        paths.sort();
        let current = self
            .selected
            .and_then(|i| self.files.get(i))
            .map(|f| f.path.clone());
        let mut old = std::mem::take(&mut self.files);
        self.files = paths
            .into_iter()
            .map(|path| match old.iter().position(|f| f.path == path) {
                Some(i) => old.swap_remove(i),
                None => ModelFile {
                    path,
                    modified: None,
                    model: None,
                    error: None,
                    generation: 0,
                },
            })
            .collect();
        self.selected = current.and_then(|c| self.files.iter().position(|f| f.path == c));
    }

    /// 고른 모델이 바뀌었으면 다시 읽는다. 실패하면 마지막 모델을 그대로 두고 오류만 남긴다.
    pub fn refresh(&mut self) {
        let Some(f) = self.selected.and_then(|i| self.files.get_mut(i)) else {
            return;
        };
        // 원본(.model.ron)이면 텍스처·.canvas 가 바뀌어도 다시 읽는다.
        let mut files = vec![f.path.clone()];
        if f.path.to_string_lossy().ends_with(".model.ron")
            && let Ok(text) = std::fs::read_to_string(&f.path)
        {
            let dir = f.path.parent().unwrap_or(Path::new("."));
            files.extend(worldcanvas::mesh3d::dependencies(&text, dir));
        }
        let modified = files
            .iter()
            .filter_map(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())
            .max();
        if f.model.is_some() && modified.is_some() && modified == f.modified {
            return;
        }
        if f.error.is_some() && modified == f.modified {
            return;
        }
        f.modified = modified;
        match model3d::load(&f.path) {
            Ok(m) => {
                f.model = Some(Arc::new(m));
                f.error = None;
                f.generation = self.next_generation;
                self.next_generation += 1;
            }
            Err(e) => f.error = Some(e),
        }
    }

    /// 왼쪽 목록. 고르면 true.
    pub fn list_ui(&mut self, ui: &mut egui::Ui, active: bool) -> bool {
        let mut clicked = None;
        for (i, f) in self.files.iter().enumerate() {
            let mut text = RichText::new(f.name());
            if f.error.is_some() {
                text = text.color(Color32::from_rgb(0xe0, 0x60, 0x50));
            }
            if ui
                .selectable_label(active && self.selected == Some(i), text)
                .clicked()
            {
                clicked = Some(i);
            }
        }
        if self.files.is_empty() {
            ui.label(
                RichText::new(format!(
                    "{} 에 .glb/.gltf/.vrm/.model.ron 없음",
                    self.dir.display()
                ))
                .weak(),
            );
        }
        if let Some(i) = clicked {
            self.selected = Some(i);
            return true;
        }
        false
    }

    pub fn content(&mut self, ui: &mut egui::Ui, background: [f32; 4], clean: bool) {
        let Some(f) = self.selected.and_then(|i| self.files.get(i)) else {
            ui.label("왼쪽 3D 모델 목록에서 고른다");
            return;
        };
        if !clean {
            ui.horizontal(|ui| {
                ui.heading(f.name());
                ui.label(RichText::new(f.path.display().to_string()).small().weak());
            });
        }
        if let Some(err) = &f.error {
            ui.colored_label(Color32::from_rgb(0xe0, 0x60, 0x50), format!("오류: {err}"));
        }
        let Some(model) = f.model.clone() else {
            return;
        };
        let generation = f.generation;
        let path = f.path.clone();
        if !clean {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "{}메시 {} · 정점 {} · 삼각형 {} · 재질 {} · 스킨 {} · 클립 {} · 모프 {}",
                    if model.format.is_empty() {
                        String::new()
                    } else {
                        format!("{} · ", model.format)
                    },
                    model.meshes.len(),
                    model.vertex_count(),
                    model.triangle_count(),
                    model.materials.len().saturating_sub(1),
                    model.skins.len(),
                    model.clips.len(),
                    model
                        .morph_groups
                        .iter()
                        .map(|g| g.target_names.len())
                        .sum::<usize>()
                ));
                ui.separator();
                ui.toggle_value(&mut self.grid, "격자");
                ui.toggle_value(&mut self.ortho, "정사영")
                    .on_hover_text("원근 왜곡 없는 아이소메트릭 정사영 카메라");
                ui.toggle_value(&mut self.cam_light, "카메라광")
                    .on_hover_text("카메라 시점에 맞춰 상단 전면 광원을 유지해 8방향·뒷모습도 밝고 균일하게 표시");
                ui.separator();
                ui.selectable_value(&mut self.shading, Shading::Lit, "조명")
                    .on_hover_text("기본 조명 (램버트)");
                ui.selectable_value(&mut self.shading, Shading::Toon, "툰")
                    .on_hover_text("애니풍 — 명암 경계·그늘색·림. VRM MToon 재질은 그 설정을 쓴다");
                ui.selectable_value(&mut self.shading, Shading::Unlit, "색만")
                    .on_hover_text("조명 없이 기본색·텍스처 그대로");
                if !model.springs.is_empty() {
                    ui.toggle_value(&mut self.physics, format!("물리 ({})", model.springs.len()))
                        .on_hover_text("스프링 본 — 머리카락·꼬리가 관성·중력으로 흔들린다");
                }
                ui.toggle_value(&mut self.outline, "외곽선")
                    .on_hover_text("툰 재질은 자기 외곽선 설정, 나머지는 모델 크기에 맞춘 기본 두께");
                ui.toggle_value(&mut self.crease, "선화")
                    .on_hover_text("깊이·법선 경계 기반 내부 색선 (머리카락 가닥·턱선·주름)");
                ui.separator();
                if !model.skins.is_empty() {
                    ui.toggle_value(&mut self.bones, "뼈대");
                }
                if ui.button("시점 초기화").clicked() {
                    self.camera = None;
                }
                ui.separator();
                if let Some(cam) = &mut self.camera {
                    for (label, yaw, pitch) in [
                        ("정면", 0.0, 0.0),
                        ("측면", 90.0, 0.0),
                        ("3/4", 35.0, 10.0),
                        ("뒤", 180.0, 0.0),
                        ("위", 0.0, 80.0),
                    ] {
                        if ui.small_button(label).clicked() {
                            cam.set_angle(yaw, pitch);
                        }
                    }
                    if ui
                        .small_button("얼굴")
                        .on_hover_text("머리 높이를 가까이 — 얼굴형·표정 확인")
                        .clicked()
                    {
                        cam.focus_head(&model);
                    }
                }
                ui.separator();
                ui.toggle_value(&mut self.annotate, "◎ 주석")
                    .on_hover_text("모델 표면을 클릭해 번호 핀과 메모를 남기고, 스크린샷과 함께 대화창으로 보낸다");
            });
        }
        if self.camera.is_none() || self.camera_for.as_ref() != Some(&path) {
            self.camera = Some(Camera::fit(&model));
            if self.camera_for.as_ref() != Some(&path) {
                // 새 모델 — 첫 클립부터. 툰 재질이 있으면 툰으로 시작.
                self.clip = (!model.clips.is_empty()).then_some(0);
                self.time = 0.0;
                self.shading = match std::env::var("WORLDCANVAS_SHADING").as_deref() {
                    Ok("lit") => Shading::Lit,
                    Ok("toon") => Shading::Toon,
                    Ok("unlit") => Shading::Unlit,
                    _ if model.materials.iter().any(|m| m.toon.is_some()) => Shading::Toon,
                    _ => Shading::Lit,
                };
                if let Ok(name) = std::env::var("WORLDCANVAS_CLIP")
                    && let Some(i) = model.clips.iter().position(|c| c.name == name)
                {
                    self.clip = Some(i);
                }
                self.spring.reset();
                if std::env::var("WORLDCANVAS_PHYSICS").is_ok_and(|v| v == "0") {
                    self.physics = false;
                }
                if std::env::var("WORLDCANVAS_BONES").is_ok_and(|v| v == "0") {
                    self.bones = false;
                }
                self.expr = vec![0.0; model.expressions.len()];
                self.morph = model
                    .morph_groups
                    .iter()
                    .map(|g| vec![0.0; g.target_names.len()])
                    .collect();
                // WORLDCANVAS_EXPRESSION=blink:1,happy:0.5 — 스크린샷 확인용.
                if let Ok(spec) = std::env::var("WORLDCANVAS_EXPRESSION") {
                    for item in spec.split(',') {
                        let (name, w) = item.split_once(':').unwrap_or((item, "1"));
                        if let Some(i) = model.expressions.iter().position(|e| e.name == name) {
                            self.expr[i] = w.parse().unwrap_or(1.0);
                        }
                    }
                }
                if let Some(t) = std::env::var("WORLDCANVAS_ANIM_TIME")
                    .ok()
                    .and_then(|t| t.parse().ok())
                {
                    self.time = t;
                    self.playing = false;
                }
                // WORLDCANVAS_REF_DIR — 레퍼런스 칸 방향에서 정사영으로 시작.
                if self.reference.on && std::env::var("WORLDCANVAS_REF_DIR").is_ok() {
                    let (_, yaw, pitch) = refimg::SHEET_DIRS[self.reference.cell];
                    if let Some(cam) = &mut self.camera {
                        cam.set_angle(yaw, pitch);
                    }
                    self.ortho = true;
                }
            }
            self.camera_for = Some(path.clone());
        }
        self.clip = self.clip.filter(|&c| c < model.clips.len());
        if !clean {
            self.animation_bar(ui, &model);
            self.reference_bar(ui);
            ui.separator();
            if !model.morph_groups.is_empty() {
                egui::Panel::right("morphs")
                    .default_size(220.0)
                    .show(ui, |ui| self.morph_panel(ui, &model));
            }
            if self.annotate || self.pins.iter().any(|p| p.path == path) {
                egui::Panel::right("annotations")
                    .default_size(240.0)
                    .show(ui, |ui| self.pin_panel(ui, &path));
            }
        }
        let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let Some(cam) = &mut self.camera else {
            return;
        };
        if resp.dragged_by(egui::PointerButton::Primary) {
            let d = resp.drag_delta();
            cam.yaw -= d.x * 0.01;
            cam.pitch = (cam.pitch + d.y * 0.01).clamp(-1.55, 1.55);
        }
        if resp.dragged_by(egui::PointerButton::Secondary)
            || resp.dragged_by(egui::PointerButton::Middle)
        {
            let d = resp.drag_delta();
            let fwd = (cam.target - cam.eye()).normalize();
            let right = fwd.cross(Vec3::Y).normalize_or_zero();
            let up = right.cross(fwd);
            let k = cam.distance * 0.0015;
            cam.target += (-right * d.x + up * d.y) * k;
        }
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                cam.distance = (cam.distance * (-scroll * 0.002).exp()).max(model.radius() * 0.05);
            }
        }
        // 주석 모드에서는 더블클릭이 핀 두 개가 되므로 시점 초기화를 하지 않는다.
        if resp.double_clicked() && !self.annotate {
            *cam = Camera::fit(&model);
        }
        let (yaw_deg, pitch_deg) = (cam.yaw.to_degrees(), cam.pitch.to_degrees());
        let view_desc = format!(
            "yaw {:.0}°, pitch {:.0}° ({})",
            cam.yaw.to_degrees(),
            cam.pitch.to_degrees(),
            if self.ortho { "정사영" } else { "원근" }
        );
        let now = ui.input(|i| i.time);
        let dt = self.spring_clock.map_or(0.0, |t| (now - t) as f32);
        self.spring_clock = Some(now);
        let pose = if self.physics && !model.springs.is_empty() {
            ui.ctx().request_repaint();
            model.pose_spring(self.clip, self.time, &mut self.spring, dt)
        } else {
            model.pose(self.clip, self.time)
        };
        let bones = if self.bones {
            model
                .bone_lines(&pose)
                .into_iter()
                .flat_map(|(a, b)| {
                    let v = |p: glam::Vec3, c: [f32; 4]| crate::model3d::Vertex {
                        pos: p.into(),
                        color: c,
                        ..Default::default()
                    };
                    [v(a, [1.0, 0.85, 0.2, 1.0]), v(b, [1.0, 0.4, 0.2, 1.0])]
                })
                .collect()
        } else {
            Vec::new()
        };
        let target = cam.target;
        let raw_eye = cam.eye();
        let eye = if self.ortho {
            target + (raw_eye - target).normalize_or(Vec3::Z) * (cam.distance * 80.0)
        } else {
            raw_eye
        };
        let view_proj = cam.view_proj(rect.width() / rect.height().max(1.0), self.ortho);
        let morph = self.final_morph(&model, &pose);

        // 주석 — 클릭(또는 WORLDCANVAS_PINS)으로 핀을 꽂고, 핀 위치를 지금 자세로 갱신한다.
        let ray = |p: Pos2| -> (Vec3, Vec3) {
            let x = (p.x - rect.left()) / rect.width().max(1.0) * 2.0 - 1.0;
            let y = 1.0 - (p.y - rect.top()) / rect.height().max(1.0) * 2.0;
            let inv = view_proj.inverse();
            let near = inv.project_point3(Vec3::new(x, y, 0.0));
            let far = inv.project_point3(Vec3::new(x, y, 1.0));
            (near, (far - near).normalize_or(Vec3::NEG_Z))
        };
        let mut clicks: Vec<(Pos2, String)> = std::mem::take(&mut self.env_pins)
            .into_iter()
            .map(|(fx, fy, note)| {
                (
                    Pos2::new(
                        rect.left() + fx * rect.width(),
                        rect.top() + fy * rect.height(),
                    ),
                    note,
                )
            })
            .collect();
        if self.annotate
            && resp.clicked_by(egui::PointerButton::Primary)
            && let Some(p) = resp.interact_pointer_pos()
        {
            clicks.push((p, String::new()));
        }
        for (p, note) in clicks {
            let (o, d) = ray(p);
            if let Some(hit) = model.raycast(&pose, &morph, o, d) {
                let (part, bone) = model.part_at(hit.mesh, hit.tri);
                let material = model
                    .materials
                    .get(model.meshes[hit.mesh].material)
                    .map(|m| m.name.clone())
                    .unwrap_or_default();
                self.pins.push(Pin {
                    path: path.clone(),
                    mesh: hit.mesh,
                    tri: hit.tri,
                    bary: hit.bary,
                    generation,
                    pos: hit.pos,
                    part,
                    bone,
                    material,
                    note,
                    lost: false,
                });
                self.focus_pin = Some(self.pins.len() - 1);
            }
        }
        for pin in self.pins.iter_mut().filter(|p| p.path == path) {
            if pin.generation != generation {
                // 원본이 다시 빌드됨 — 같은 이름 부품의 가장 가까운 점으로 옮겨 붙인다.
                match model.reanchor(&pose, &morph, &pin.part, pin.pos) {
                    Some((mesh, tri, bary)) => {
                        pin.mesh = mesh;
                        pin.tri = tri;
                        pin.bary = bary;
                        pin.lost = false;
                    }
                    None => pin.lost = true,
                }
                pin.generation = generation;
            }
            if !pin.lost
                && let Some(p) = model.surface_point(&pose, &morph, pin.mesh, pin.tri, pin.bary)
            {
                pin.pos = p;
            }
        }
        let pin_marks: Vec<(Pos2, bool)> = self
            .pins
            .iter()
            .filter(|p| p.path == path)
            .filter_map(|pin| {
                let c = view_proj * pin.pos.extend(1.0);
                (c.w > 1e-6).then(|| {
                    let n = c.truncate() / c.w;
                    (
                        Pos2::new(
                            rect.left() + (n.x + 1.0) * 0.5 * rect.width(),
                            rect.top() + (1.0 - n.y) * 0.5 * rect.height(),
                        ),
                        pin.lost,
                    )
                })
            })
            .collect();
        let mut desc = view_desc;
        if let Some(c) = self.clip.and_then(|c| model.clips.get(c)) {
            desc.push_str(&format!(" · 클립 {} {:.2}초", c.name, self.time));
        }
        let expr: Vec<String> = model
            .expressions
            .iter()
            .zip(&self.expr)
            .filter(|(_, w)| **w > 0.0)
            .map(|(e, w)| format!("{}:{w:.2}", e.name))
            .collect();
        if !expr.is_empty() {
            desc.push_str(&format!(" · 표정 {}", expr.join(",")));
        }
        self.last_view = desc;
        self.last_rect = Some(rect);
        let ref_quad = self.update_reference(
            ui.ctx(),
            &model,
            &pose,
            &morph,
            generation,
            (yaw_deg, pitch_deg),
        );
        if self.auto_send && !pin_marks.is_empty() {
            self.auto_send = false;
            self.request = Some(AnnotationRequest {
                rect,
                model: path.clone(),
                text: self.prompt_text(&path),
            });
        }

        let light = if self.cam_light {
            let v = (raw_eye - target).normalize_or(Vec3::Z);
            let flat = Vec3::new(v.x, 0.0, v.z).normalize_or(Vec3::Z);
            let right = Vec3::Y.cross(flat).normalize_or(Vec3::X);
            (-0.24 * right + 0.78 * Vec3::Y + 0.58 * flat).normalize()
        } else {
            Vec3::new(0.4, 0.8, 0.5)
        };
        let paint = Paint {
            eye,
            target,
            shading: self.shading,
            outline: self.outline,
            crease: if self.crease { 1.0 } else { 0.0 },
            default_outline: model.radius() * 0.004,
            morph,
            pose,
            bones,
            view_proj,
            light,
            model,
            generation,
            rect,
            background,
            grid: self.grid,
        };
        ui.painter()
            .add(egui_wgpu::Callback::new_paint_callback(rect, paint));
        let painter = ui.painter_at(rect);
        // 레퍼런스 — 칸 네 귀퉁이를 화면 평면 → 화면 좌표로 옮겨 텍스처 사각형으로 그린다.
        if let Some((tex, corners, alpha)) = ref_quad {
            let proj = |p: Vec3| {
                let c = view_proj * p.extend(1.0);
                let n = c.truncate() / c.w.max(1e-6);
                Pos2::new(
                    rect.left() + (n.x + 1.0) * 0.5 * rect.width(),
                    rect.top() + (1.0 - n.y) * 0.5 * rect.height(),
                )
            };
            let tint = Color32::from_white_alpha((alpha * 255.0) as u8);
            let mut mesh = egui::Mesh::with_texture(tex);
            let uvs = [
                Pos2::new(0.0, 0.0),
                Pos2::new(1.0, 0.0),
                Pos2::new(1.0, 1.0),
                Pos2::new(0.0, 1.0),
            ];
            for (c, uv) in corners.iter().zip(uvs) {
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: proj(*c),
                    uv,
                    color: tint,
                });
            }
            mesh.indices.extend([0, 1, 2, 0, 2, 3]);
            painter.add(egui::Shape::mesh(mesh));
        }
        // 핀 — 번호는 주석 목록·보내는 프롬프트의 번호와 같다.
        for (i, (p, lost)) in pin_marks.iter().enumerate() {
            let fill = if *lost {
                Color32::from_rgb(0x90, 0x90, 0x90)
            } else {
                Color32::from_rgb(0xff, 0x4d, 0x6d)
            };
            painter.circle(*p, 9.0, fill, egui::Stroke::new(1.5, Color32::WHITE));
            painter.text(
                *p,
                egui::Align2::CENTER_CENTER,
                (i + 1).to_string(),
                egui::FontId::proportional(11.0),
                Color32::WHITE,
            );
        }
        if self.annotate && !clean {
            painter.text(
                rect.left_top() + egui::vec2(8.0, 8.0),
                egui::Align2::LEFT_TOP,
                "주석 모드 — 표면을 클릭해 핀을 꽂는다",
                egui::FontId::proportional(13.0),
                Color32::from_rgb(0xff, 0x9d, 0xb0),
            );
        }
    }

    /// [대화창으로 보내기] 요청을 가져간다.
    pub fn take_request(&mut self) -> Option<AnnotationRequest> {
        self.request.take()
    }

    /// 지난 프레임의 3D 뷰 영역 (포인트 단위) — 캡처를 자를 때 그 프레임 배치를 쓴다.
    pub fn view_rect(&self) -> Option<Rect> {
        self.last_rect
    }

    /// 레퍼런스 줄 — 켜기, 그림 고르기, 방향, 그림/차이, 투명도, 일치율.
    fn reference_bar(&mut self, ui: &mut egui::Ui) {
        let mut angle = None;
        let r = &mut self.reference;
        ui.horizontal_wrapped(|ui| {
            if ui
                .toggle_value(&mut r.on, "▣ 레퍼런스")
                .on_hover_text(
                    "캐릭터 시트를 같은 방향에서 본 모델 위에 겹쳐 비율·실루엣을 비교한다",
                )
                .changed()
                && r.on
            {
                r.rescan();
                if r.img.as_ref().is_some_and(|i| i.is_sheet()) {
                    let (_, yaw, pitch) = refimg::SHEET_DIRS[r.cell];
                    angle = Some((yaw, pitch));
                }
            }
            if !r.on {
                return;
            }
            let label = r.path.as_ref().map_or_else(
                || "그림 고르기".to_owned(),
                |p| p.strip_prefix(&r.root).unwrap_or(p).display().to_string(),
            );
            let mut pick = None;
            egui::ComboBox::from_id_salt("refimg")
                .selected_text(label)
                .width(220.0)
                .show_ui(ui, |ui| {
                    for f in &r.files {
                        let name = f.strip_prefix(&r.root).unwrap_or(f).display().to_string();
                        if ui
                            .selectable_label(r.path.as_ref() == Some(f), name)
                            .clicked()
                        {
                            pick = Some(f.clone());
                        }
                    }
                    if r.files.is_empty() {
                        ui.label(format!("{} 에 그림이 없음", r.root.display()));
                    }
                });
            if let Some(p) = pick {
                r.select(p);
                r.ensure_image();
                if r.img.as_ref().is_some_and(|i| i.is_sheet()) {
                    let (_, yaw, pitch) = refimg::SHEET_DIRS[r.cell];
                    angle = Some((yaw, pitch));
                }
            }
            if r.img.as_ref().is_some_and(|i| i.is_sheet()) {
                ui.separator();
                for (i, (name, yaw, pitch)) in refimg::SHEET_DIRS.iter().enumerate() {
                    if ui.selectable_label(r.cell == i, *name).clicked() {
                        r.cell = i;
                        angle = Some((*yaw, *pitch));
                    }
                }
            }
            ui.separator();
            ui.selectable_value(&mut r.diff, false, "그림");
            ui.selectable_value(&mut r.diff, true, "차이")
                .on_hover_text(
                    "빨강 = 레퍼런스에만 있음 (모델이 모자람) · 파랑 = 모델에만 있음 (모델이 넘침)",
                );
            ui.add(egui::Slider::new(&mut r.opacity, 0.0..=1.0).text("투명도"));
            if let Some(e) = &r.error {
                ui.colored_label(Color32::from_rgb(0xe0, 0x60, 0x50), e);
            }
            if let Some(c) = &r.cmp {
                let s = r.summary().unwrap_or_default();
                ui.label(RichText::new(format!("일치 {:.1}%", c.iou * 100.0)).strong())
                    .on_hover_text(s);
            }
        });
        if let Some((yaw, pitch)) = angle {
            if let Some(cam) = &mut self.camera {
                cam.set_angle(yaw, pitch);
            }
            self.ortho = true;
        }
    }

    /// 비교를 (조건이 바뀌었으면) 다시 하고, 그릴 사각형을 돌려준다 — (텍스처, 화면 평면 귀퉁이 4개, 알파).
    fn update_reference(
        &mut self,
        ctx: &egui::Context,
        model: &Model,
        pose: &model3d::Pose,
        morph: &[(usize, Vec<f32>)],
        generation: u64,
        (yaw, pitch): (f32, f32),
    ) -> Option<(egui::TextureId, [Vec3; 4], f32)> {
        let playing = self.playing && self.clip.is_some();
        let (clip, time) = (self.clip, self.time);
        let r = &mut self.reference;
        if !r.on {
            return None;
        }
        r.ensure_image();
        let img = r.img.clone()?;
        let path = r.path.clone()?;
        let cell = if img.is_sheet() { r.cell } else { 0 };
        if r.crop
            .as_ref()
            .is_none_or(|(p, c, _, _)| *p != path || *c != cell)
        {
            let crop = img.crop(img.cell(cell));
            let mask = refimg::silhouette(&crop);
            r.crop_tex = Some(ctx.load_texture(
                "ref_crop",
                egui::ColorImage::from_rgba_unmultiplied([crop.w, crop.h], &crop.rgba),
                egui::TextureOptions::LINEAR,
            ));
            r.crop = Some((path.clone(), cell, crop, mask));
            r.cmp_key.clear();
        }
        // 재생 중에는 시각을 키에서 빼서 매 프레임 다시 비교하지 않는다.
        let key = format!(
            "{generation}|{yaw:.1}|{pitch:.1}|{clip:?}|{}|{}|{cell}",
            if playing {
                "play".to_owned()
            } else {
                format!("{time:.2}")
            },
            path.display()
        );
        if key != r.cmp_key {
            let (_, _, _, mask) = r.crop.as_ref()?;
            let tris = refimg::project_model(model, pose, morph, yaw, pitch);
            r.cmp = refimg::compare(mask, &tris);
            r.cmp_view = (yaw, pitch);
            r.diff_tex = r.cmp.as_ref().map(|c| {
                ctx.load_texture(
                    "ref_diff",
                    egui::ColorImage::from_rgba_unmultiplied([c.w, c.h], &c.diff),
                    egui::TextureOptions::NEAREST,
                )
            });
            r.cmp_key = key;
        }
        let c = r.cmp.as_ref()?;
        let (right, up, _) = refimg::view_axes(r.cmp_view.0, r.cmp_view.1);
        let corner = |u: f32, v: f32| {
            let p: Vec2 = c.fit.to_view(u, v);
            right * p.x + up * p.y
        };
        let (w, h) = (c.w as f32, c.h as f32);
        let corners = [
            corner(0.0, 0.0),
            corner(w, 0.0),
            corner(w, h),
            corner(0.0, h),
        ];
        let tex = if r.diff {
            r.diff_tex.as_ref()?
        } else {
            r.crop_tex.as_ref()?
        };
        Some((tex.id(), corners, r.opacity))
    }

    /// 주석 목록 — 핀마다 부품·메모, 보내기·지우기.
    fn pin_panel(&mut self, ui: &mut egui::Ui, path: &Path) {
        ui.horizontal(|ui| {
            ui.strong("주석");
            ui.label(RichText::new("표면 클릭 = 핀").small().weak());
        });
        ui.separator();
        let mut remove = None;
        let focus = self.focus_pin.take();
        egui::ScrollArea::vertical()
            .max_height(ui.available_height() - 60.0)
            .show(ui, |ui| {
                let mut n = 0;
                for (i, pin) in self.pins.iter_mut().enumerate() {
                    if pin.path != path {
                        continue;
                    }
                    n += 1;
                    ui.horizontal(|ui| {
                        ui.strong(format!("{n}. {}", pin.part));
                        if pin.lost {
                            ui.label(RichText::new("(부품 없음)").small().weak());
                        }
                        if ui.small_button("지우기").clicked() {
                            remove = Some(i);
                        }
                    });
                    let mut info = Vec::new();
                    if let Some(b) = &pin.bone {
                        info.push(format!("뼈 {b}"));
                    }
                    if !pin.material.is_empty() {
                        info.push(format!("재질 {}", pin.material));
                    }
                    info.push(format!(
                        "({:.3}, {:.3}, {:.3})",
                        pin.pos.x, pin.pos.y, pin.pos.z
                    ));
                    ui.label(RichText::new(info.join(" · ")).small().weak());
                    let edit = ui.add(
                        egui::TextEdit::multiline(&mut pin.note)
                            .desired_rows(2)
                            .desired_width(f32::INFINITY)
                            .hint_text("무엇을 어떻게 고칠지"),
                    );
                    if focus == Some(i) {
                        edit.request_focus();
                    }
                    ui.add_space(6.0);
                }
                if n == 0 {
                    ui.label(RichText::new("아직 핀이 없음").weak());
                }
            });
        if let Some(i) = remove {
            self.pins.remove(i);
        }
        ui.separator();
        let count = self.pins.iter().filter(|p| p.path == path).count();
        ui.horizontal(|ui| {
            if ui
                .add_enabled(count > 0, egui::Button::new("대화창으로 보내기"))
                .on_hover_text("핀이 보이는 스크린샷과 핀 목록을 프롬프트 입력창에 붙인다")
                .clicked()
                && let Some(rect) = self.last_rect
            {
                self.request = Some(AnnotationRequest {
                    rect,
                    model: path.to_owned(),
                    text: self.prompt_text(path),
                });
            }
            if ui
                .add_enabled(count > 0, egui::Button::new("모두 지우기"))
                .clicked()
            {
                self.pins.retain(|p| p.path != path);
            }
        });
    }

    /// 에이전트에게 보낼 주석 본문. `{shot}` 은 스크린샷 경로로 바뀐다.
    fn prompt_text(&self, path: &Path) -> String {
        let mut s = format!(
            "[3D 주석] {}\n시점: {}\n스크린샷: {{shot}} (빨간 번호 핀 = 아래 번호)\n",
            path.display(),
            self.last_view
        );
        if self.reference.on
            && let (Some(p), Some(sum)) = (&self.reference.path, self.reference.summary())
        {
            s.push_str(&format!("레퍼런스 {} — {sum}\n", p.display()));
        }
        for (n, pin) in self.pins.iter().filter(|p| p.path == path).enumerate() {
            let mut where_ = format!("부품 {}", pin.part);
            if let Some(b) = &pin.bone {
                where_.push_str(&format!(", 뼈 {b}"));
            }
            if !pin.material.is_empty() {
                where_.push_str(&format!(", 재질 {}", pin.material));
            }
            s.push_str(&format!(
                "{}. {where_} — 위치 ({:.3}, {:.3}, {:.3}) m\n",
                n + 1,
                pin.pos.x,
                pin.pos.y,
                pin.pos.z
            ));
            let note = pin.note.trim();
            if !note.is_empty() {
                for (k, line) in note.lines().enumerate() {
                    s.push_str(if k == 0 { "   메모: " } else { "         " });
                    s.push_str(line);
                    s.push('\n');
                }
            }
        }
        s
    }
}

/// `0.5,0.3:메모;0.4,0.6:메모` → [(x비율, y비율, 메모)].
fn parse_env_pins(s: &str) -> Vec<(f32, f32, String)> {
    s.split(';')
        .filter_map(|item| {
            let (xy, note) = item.split_once(':').unwrap_or((item, ""));
            let (x, y) = xy.split_once(',')?;
            Some((
                x.trim().parse().ok()?,
                y.trim().parse().ok()?,
                note.trim().to_owned(),
            ))
        })
        .collect()
}

impl View3d {
    /// 클립 선택 · 재생 · 속도 · 시간 막대. 재생 중이면 시간을 흘린다.
    fn animation_bar(&mut self, ui: &mut egui::Ui, model: &Model) {
        let now = ui.input(|i| i.time);
        let dt = self.last_input_time.map_or(0.0, |t| (now - t) as f32);
        self.last_input_time = Some(now);
        if model.clips.is_empty() {
            return;
        }
        let duration = self.clip.map_or(0.0, |c| model.clips[c].duration);
        if self.playing && self.clip.is_some() {
            self.time += dt * self.speed;
            if duration > 0.0 {
                self.time = self.time.rem_euclid(duration);
            }
            ui.ctx().request_repaint();
        }
        ui.horizontal(|ui| {
            let label = self
                .clip
                .map_or_else(|| "기본 자세".to_owned(), |c| model.clips[c].name.clone());
            egui::ComboBox::from_id_salt("clip")
                .selected_text(label)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.clip, None, "기본 자세");
                    for (i, c) in model.clips.iter().enumerate() {
                        ui.selectable_value(
                            &mut self.clip,
                            Some(i),
                            format!("{} ({:.2}초)", c.name, c.duration),
                        );
                    }
                });
            let play = if self.playing { "⏸" } else { "▶" };
            if ui.button(play).clicked() {
                self.playing = !self.playing;
            }
            ui.label("속도");
            ui.add(egui::Slider::new(&mut self.speed, 0.1..=2.0).suffix("x"));
            ui.label("시간");
            if duration > 0.0 {
                ui.add(
                    egui::Slider::new(&mut self.time, 0.0..=duration)
                        .suffix("초")
                        .fixed_decimals(2),
                );
            }
        });
    }
}

impl View3d {
    /// 표정·모프 조절 패널.
    fn morph_panel(&mut self, ui: &mut egui::Ui, model: &Model) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            if !model.expressions.is_empty() {
                ui.horizontal(|ui| {
                    ui.strong("표정");
                    if ui.small_button("초기화").clicked() {
                        self.expr.iter_mut().for_each(|w| *w = 0.0);
                    }
                });
                for (e, w) in model.expressions.iter().zip(self.expr.iter_mut()) {
                    ui.add(egui::Slider::new(w, 0.0..=1.0).text(&e.name));
                }
                ui.separator();
            }
            ui.horizontal(|ui| {
                ui.strong("모프");
                if ui.small_button("초기화").clicked() {
                    self.morph.iter_mut().flatten().for_each(|w| *w = 0.0);
                }
            });
            for (g, ws) in model.morph_groups.iter().zip(self.morph.iter_mut()) {
                egui::CollapsingHeader::new(format!("{} ({})", g.name, g.target_names.len()))
                    .id_salt(("morph", g.gltf_mesh))
                    .show(ui, |ui| {
                        for (name, w) in g.target_names.iter().zip(ws.iter_mut()) {
                            ui.add(egui::Slider::new(w, 0.0..=1.0).text(name));
                        }
                    });
            }
        });
    }

    /// 모프 최종 가중치 — 기본값(또는 애니메이션) + 표정 + 직접 조절, 0..1 로 자른다.
    fn final_morph(&self, model: &Model, pose: &crate::model3d::Pose) -> Vec<(usize, Vec<f32>)> {
        model
            .morph_groups
            .iter()
            .enumerate()
            .map(|(gi, g)| {
                let mut w = pose
                    .morph
                    .iter()
                    .find(|(m, _)| *m == g.gltf_mesh)
                    .map_or_else(|| g.defaults.clone(), |(_, w)| w.clone());
                w.resize(g.target_names.len(), 0.0);
                if let Some(manual) = self.morph.get(gi) {
                    for (a, b) in w.iter_mut().zip(manual) {
                        *a += b;
                    }
                }
                for (e, &ew) in model.expressions.iter().zip(&self.expr) {
                    if ew <= 0.0 {
                        continue;
                    }
                    for &(mesh, idx, bw) in &e.binds {
                        if mesh == g.gltf_mesh
                            && let Some(x) = w.get_mut(idx)
                        {
                            *x += ew * bw;
                        }
                    }
                }
                w.iter_mut().for_each(|x| *x = x.clamp(0.0, 1.0));
                (g.gltf_mesh, w)
            })
            .collect()
    }
}
