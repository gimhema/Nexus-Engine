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

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use eframe::egui::{self, Color32, RichText, Sense};
use eframe::egui_wgpu;
use glam::{Mat4, Vec3};

use crate::model3d::{self, Model};
use crate::render3d::{Paint, Shading};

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
        };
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
            }
            self.camera_for = Some(path);
        }
        self.clip = self.clip.filter(|&c| c < model.clips.len());
        if !clean {
            self.animation_bar(ui, &model);
            ui.separator();
            if !model.morph_groups.is_empty() {
                egui::Panel::right("morphs")
                    .default_size(220.0)
                    .show(ui, |ui| self.morph_panel(ui, &model));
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
        if resp.double_clicked() {
            *cam = Camera::fit(&model);
        }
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
    }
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
