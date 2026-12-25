//! 프로젝트 브라우저 — 프로젝트 없이 켰을 때 뜨는 첫 화면. WorldEditor 의 것을 그대로 옮겼다.
//!
//! 최근 프로젝트 열기 · 새 프로젝트 만들기 · 폴더 경로로 열기. 규칙(표지·최근 목록)은
//! [`crate::project`] 에 있고, 여기는 창 하나뿐이다. 고르면 그 폴더를 돌려주고, 여는 일은 앱이 한다.

use std::path::{Path, PathBuf};

use nexus_render_wgpu::egui;

use crate::project;

/// 최근 목록 한 줄.
#[derive(Debug)]
struct Recent {
    dir: PathBuf,
    name: String,
    /// 폴더가 지금도 프로젝트인가 — 아니면 흐리게, 열기 단추 없이.
    alive: bool,
}

#[derive(Debug)]
pub struct Launcher {
    recent: Vec<Recent>,
    /// 엔진에 딸린 샘플 — 최근 목록과 상관없이 늘 보인다.
    samples: Vec<PathBuf>,
    /// 새 프로젝트 — 화면 이름.
    new_name: String,
    /// 새 프로젝트 — 폴더 이름. 이름을 고치면 따라 바뀐다(직접 고치기 전까지).
    new_folder: String,
    folder_touched: bool,
    /// 새 프로젝트를 만들 상위 폴더.
    new_parent: String,
    /// 폴더 경로로 열기.
    open_path: String,
    /// 마지막 실패 — 창 아래에 빨갛게.
    error: Option<String>,
}

impl Launcher {
    /// `note` 는 시작할 때 생긴 문제(지정한 폴더가 프로젝트가 아님 등) — 창에 그대로 보여 준다.
    pub fn new(note: Option<String>) -> Self {
        let mut launcher = Self {
            recent: Vec::new(),
            samples: project::samples(),
            new_name: String::from("새 게임"),
            new_folder: String::from("new_game"),
            folder_touched: false,
            new_parent: project::default_parent().display().to_string(),
            open_path: String::new(),
            error: note,
        };
        launcher.refresh();
        launcher
    }

    fn refresh(&mut self) {
        self.recent = project::recent()
            .into_iter()
            .map(|dir| Recent {
                alive: project::is_project(&dir),
                name: project::name_of(&dir),
                dir,
            })
            .collect();
    }

    /// 한 프레임. 고른 프로젝트 폴더를 돌려준다.
    pub fn show(&mut self, ui: &mut egui::Ui) -> Option<PathBuf> {
        let mut chosen = None;
        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_space(8.0);
            ui.heading("HyperTrigger — 프로젝트");
            ui.weak("게임 하나가 프로젝트 폴더 하나다. 프로젝트를 열면 프롬프트로 게임을 만든다.");
            ui.add_space(12.0);
            ui.columns(2, |cols| {
                if let Some(dir) = self.recent_panel(&mut cols[0]) {
                    chosen = Some(dir);
                }
                if let Some(dir) = self.new_panel(&mut cols[1]) {
                    chosen = Some(dir);
                }
            });
            ui.add_space(12.0);
            ui.separator();
            if let Some(dir) = self.open_row(ui) {
                chosen = Some(dir);
            }
            if let Some(e) = &self.error {
                ui.add_space(8.0);
                ui.colored_label(egui::Color32::from_rgb(235, 110, 100), e);
            }
        });
        chosen
    }

    fn recent_panel(&mut self, ui: &mut egui::Ui) -> Option<PathBuf> {
        let mut chosen = None;
        let mut forget = None;
        if !self.samples.is_empty() {
            ui.strong("샘플 프로젝트");
        }
        for dir in &self.samples {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button("열기").clicked() {
                    chosen = Some(dir.clone());
                }
                ui.strong(project::name_of(dir));
            });
            ui.weak(dir.display().to_string());
        }
        ui.add_space(12.0);
        ui.strong("최근 프로젝트");
        ui.add_space(4.0);
        egui::ScrollArea::vertical()
            .id_salt("recent_projects")
            .max_height(360.0)
            .show(ui, |ui| {
                if self.recent.is_empty() {
                    ui.weak("(아직 없음 — 오른쪽에서 새로 만들거나 아래에서 폴더를 연다)");
                }
                for r in &self.recent {
                    ui.horizontal(|ui| {
                        if r.alive {
                            if ui.button("열기").clicked() {
                                chosen = Some(r.dir.clone());
                            }
                            ui.strong(&r.name);
                        } else {
                            ui.add_enabled(false, egui::Button::new("열기"));
                            ui.weak(format!("{} (폴더가 없음)", r.name));
                        }
                        if ui.small_button("목록에서 빼기").clicked() {
                            forget = Some(r.dir.clone());
                        }
                    });
                    ui.weak(r.dir.display().to_string());
                    ui.add_space(6.0);
                }
            });
        if let Some(dir) = forget {
            if let Err(e) = project::forget(&dir) {
                self.error = Some(e);
            }
            self.refresh();
        }
        chosen
    }

    fn new_panel(&mut self, ui: &mut egui::Ui) -> Option<PathBuf> {
        ui.strong("새 프로젝트");
        ui.add_space(4.0);
        egui::Grid::new("new_project")
            .num_columns(2)
            .show(ui, |ui| {
                ui.label("이름");
                if ui
                    .add(egui::TextEdit::singleline(&mut self.new_name).desired_width(260.0))
                    .changed()
                    && !self.folder_touched
                {
                    self.new_folder = folder_from_name(&self.new_name);
                }
                ui.end_row();
                ui.label("폴더 이름");
                if ui
                    .add(egui::TextEdit::singleline(&mut self.new_folder).desired_width(260.0))
                    .changed()
                {
                    self.folder_touched = true;
                }
                ui.end_row();
                ui.label("위치");
                ui.add(egui::TextEdit::singleline(&mut self.new_parent).desired_width(260.0));
                ui.end_row();
            });
        let target = Path::new(&self.new_parent).join(&self.new_folder);
        ui.weak(format!("→ {}", target.display()));
        ui.weak("시작 게임: 벽으로 둘러싼 작은 연습장 (적 3명)");
        ui.add_space(6.0);
        let ok = project::folder_ok(&self.new_folder) && !self.new_parent.trim().is_empty();
        if ui
            .add_enabled(ok, egui::Button::new("만들고 열기"))
            .clicked()
        {
            match project::create(
                Path::new(self.new_parent.trim()),
                &self.new_folder,
                &self.new_name,
            ) {
                Ok(dir) => return Some(dir),
                Err(e) => self.error = Some(e),
            }
        }
        None
    }

    fn open_row(&mut self, ui: &mut egui::Ui) -> Option<PathBuf> {
        let mut chosen = None;
        ui.horizontal(|ui| {
            ui.label("폴더 열기");
            let edit = ui.add(
                egui::TextEdit::singleline(&mut self.open_path)
                    .hint_text("프로젝트 폴더 경로 (hypertrigger.json 이 있는 곳)")
                    .desired_width(420.0),
            );
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button("열기").clicked() || enter {
                let dir = PathBuf::from(self.open_path.trim());
                if project::is_project(&dir) {
                    chosen = Some(dir);
                } else {
                    self.error = Some(format!(
                        "{} 은(는) 프로젝트 폴더가 아닙니다 ({} 가 없음)",
                        dir.display(),
                        project::MARKER
                    ));
                }
            }
        });
        chosen
    }

    /// 여는 데 실패했을 때 — 창에 남겨 다시 고르게 한다.
    pub fn fail(&mut self, error: String) {
        self.error = Some(error);
        self.refresh();
    }
}

/// 화면 이름 → 폴더 이름 초안. 영문·숫자는 소문자로, 나머지(공백·한글·기호)는 `_` 로 —
/// 리눅스가 대소문자를 가리고 셸에서 따옴표 없이 쓸 수 있게. 다 지워지면 `new_game`.
fn folder_from_name(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars() {
        if c.is_ascii_alphanumeric() || c == '-' {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let out = out.trim_matches('_').to_owned();
    if out.is_empty() {
        String::from("new_game")
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_names_are_drafted_from_the_title() {
        assert_eq!(folder_from_name("My FPS 2"), "my_fps_2");
        assert_eq!(folder_from_name("  Dark-Forest!! "), "dark-forest");
        assert_eq!(folder_from_name("새 게임"), "new_game");
        assert_eq!(folder_from_name("Hyper 데모"), "hyper");
        assert!(project::folder_ok(&folder_from_name("a/b\\c")));
    }
}
