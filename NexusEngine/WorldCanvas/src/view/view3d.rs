//! 3D 탭 — `models/` 의 glTF(.glb/.gltf)와 3D 원본(.model.ron) 목록, 파일 감시, 궤도 카메라.
//! 원본은 고칠 때마다 그 자리에서 빌드해 보여 준다 (파일로 내보내기는 `worldcanvas model`).
//!
//! 조작: 왼쪽 드래그 = 회전 · 오른쪽/가운데 드래그 = 이동 · 휠 = 확대 · 더블클릭 = 초기화.
//! 애니메이션: 클립 선택 · 재생/멈춤 · 속도 · 시간 막대 · 뼈대 표시.
//!
//! `WORLDCANVAS_ANIM_TIME=0.5` — 멈춘 채 그 시각 자세로 시작 (스크린샷 확인용).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use eframe::egui::{self, Color32, RichText, Sense};
use eframe::egui_wgpu;
use glam::{Mat4, Vec3};

use crate::model3d::{self, Model};
use crate::render3d::Paint;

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
        Self {
            yaw: 0.6,
            pitch: 0.35,
            distance: model.radius() * 2.8,
            target: model.center(),
        }
    }

    fn eye(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        self.target + Vec3::new(cp * sy, sp, cp * cy) * self.distance
    }

    fn view_proj(&self, aspect: f32) -> Mat4 {
        let view = glam::camera::rh::view::look_at_mat4(self.eye(), self.target, Vec3::Y);
        let proj = glam::camera::rh::proj::directx::perspective(
            45f32.to_radians(),
            aspect.max(0.01),
            self.distance * 0.01,
            self.distance * 100.0,
        );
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
            grid: true,
            clip: None,
            playing: true,
            time: 0.0,
            speed: 1.0,
            bones: true,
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
                name.ends_with(".glb") || name.ends_with(".gltf") || name.ends_with(".model.ron")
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
        let modified = std::fs::metadata(&f.path).and_then(|m| m.modified()).ok();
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
                    "{} 에 .glb/.gltf/.model.ron 없음",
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

    pub fn content(&mut self, ui: &mut egui::Ui, background: [f32; 4]) {
        let Some(f) = self.selected.and_then(|i| self.files.get(i)) else {
            ui.label("왼쪽 3D 모델 목록에서 고른다");
            return;
        };
        ui.horizontal(|ui| {
            ui.heading(f.name());
            ui.label(RichText::new(f.path.display().to_string()).small().weak());
        });
        if let Some(err) = &f.error {
            ui.colored_label(Color32::from_rgb(0xe0, 0x60, 0x50), format!("오류: {err}"));
        }
        let Some(model) = f.model.clone() else {
            return;
        };
        let generation = f.generation;
        let path = f.path.clone();
        ui.horizontal(|ui| {
            ui.label(format!(
                "메시 {} · 정점 {} · 삼각형 {} · 노드 {} · 스킨 {} · 클립 {}",
                model.meshes.len(),
                model.vertex_count(),
                model.triangle_count(),
                model.nodes.len(),
                model.skins.len(),
                model.clips.len()
            ));
            ui.separator();
            ui.toggle_value(&mut self.grid, "격자");
            if !model.skins.is_empty() {
                ui.toggle_value(&mut self.bones, "뼈대");
            }
            if ui.button("시점 초기화").clicked() {
                self.camera = None;
            }
        });
        if self.camera.is_none() || self.camera_for.as_ref() != Some(&path) {
            self.camera = Some(Camera::fit(&model));
            if self.camera_for.as_ref() != Some(&path) {
                // 새 모델 — 첫 클립부터.
                self.clip = (!model.clips.is_empty()).then_some(0);
                self.time = 0.0;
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
        self.animation_bar(ui, &model);
        ui.separator();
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
        let pose = model.pose(self.clip, self.time);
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
        let paint = Paint {
            pose,
            bones,
            view_proj: cam.view_proj(rect.width() / rect.height().max(1.0)),
            light: Vec3::new(0.4, 0.8, 0.5),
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
