//! 자체 제작 파일·폴더 탐색 창 (요구사항 9 — `rfd` 등 OS 네이티브 대화 상자 의존 금지).

use std::path::{Path, PathBuf};

use nexus_render_wgpu::egui;

/// 파일 창 용도.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogKind {
    /// 프로젝트 폴더(또는 `ui/` 폴더) 열기.
    ProjectFolder,
    /// 바인딩 카탈로그 JSON 파일 열기.
    CatalogJson,
    /// 캔버스 배경 스크린샷 PNG 열기.
    BackgroundPng,
}

impl DialogKind {
    fn title(self) -> &'static str {
        match self {
            Self::ProjectFolder => "프로젝트 폴더 열기",
            Self::CatalogJson => "바인딩 카탈로그 JSON 열기",
            Self::BackgroundPng => "배경 스크린샷 PNG 열기",
        }
    }

    fn ext_filter(self) -> Option<&'static str> {
        match self {
            Self::ProjectFolder => None,
            Self::CatalogJson => Some(".json"),
            Self::BackgroundPng => Some(".png"),
        }
    }
}

/// 열린 파일 탐색 창 상태.
#[derive(Clone, Debug)]
pub struct FileDialog {
    pub kind: DialogKind,
    dir: PathBuf,
    path_input: String,
    entries: Vec<(String, PathBuf, bool)>,
    error: Option<String>,
}

impl FileDialog {
    /// 지정한 시작 폴더로 파일 창을 연다.
    #[must_use]
    pub fn open(kind: DialogKind, start: Option<&Path>) -> Self {
        let dir = start
            .filter(|p| p.is_dir())
            .map(Path::to_path_buf)
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."));
        let mut dlg = Self {
            kind,
            path_input: dir.display().to_string(),
            dir,
            entries: Vec::new(),
            error: None,
        };
        dlg.refresh();
        dlg
    }

    fn refresh(&mut self) {
        self.entries.clear();
        self.error = None;
        let Ok(rd) = std::fs::read_dir(&self.dir) else {
            self.error = Some(format!("폴더를 읽을 수 없습니다: {}", self.dir.display()));
            return;
        };
        let ext = self.kind.ext_filter();
        let mut dirs = Vec::new();
        let mut files = Vec::new();
        for entry in rd.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if path.is_dir() {
                dirs.push((name.to_owned(), path, true));
            } else if let Some(want) = ext
                && name.to_ascii_lowercase().ends_with(want)
            {
                files.push((name.to_owned(), path, false));
            }
        }
        dirs.sort_by(|a, b| a.0.cmp(&b.0));
        files.sort_by(|a, b| a.0.cmp(&b.0));
        self.entries.extend(dirs);
        self.entries.extend(files);
    }

    /// 창을 그린다. `Some(Some(path))` = 고름, `Some(None)` = 취소, `None` = 계속 열려 있음.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<Option<PathBuf>> {
        let mut result: Option<Option<PathBuf>> = None;
        let mut open = true;
        egui::Window::new(self.kind.title())
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([540.0, 420.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("⬆ 상위").clicked()
                        && let Some(parent) = self.dir.parent()
                    {
                        self.dir = parent.to_path_buf();
                        self.path_input = self.dir.display().to_string();
                        self.refresh();
                    }
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut self.path_input)
                            .desired_width(ui.available_width() - 62.0),
                    );
                    if ui.button("이동").clicked()
                        || (edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                    {
                        let p = PathBuf::from(self.path_input.trim());
                        if p.is_dir() {
                            self.dir = p;
                            self.refresh();
                        } else if p.is_file() && self.kind != DialogKind::ProjectFolder {
                            result = Some(Some(p));
                        } else {
                            self.error = Some(format!("경로를 찾을 수 없습니다: {}", p.display()));
                        }
                    }
                });

                ui.separator();
                let mut enter_dir: Option<PathBuf> = None;
                let mut pick_file: Option<PathBuf> = None;

                egui::ScrollArea::vertical()
                    .max_height(280.0)
                    .show(ui, |ui| {
                        for (name, path, is_dir) in &self.entries {
                            let label = if *is_dir {
                                format!("[폴더] {name}")
                            } else {
                                format!("[파일] {name}")
                            };
                            let resp = ui.selectable_label(false, label);
                            if resp.clicked() {
                                if *is_dir {
                                    enter_dir = Some(path.clone());
                                } else {
                                    pick_file = Some(path.clone());
                                }
                            }
                        }
                        if self.entries.is_empty() {
                            ui.weak("(항목이 없습니다)");
                        }
                    });

                if let Some(d) = enter_dir {
                    self.dir = d;
                    self.path_input = self.dir.display().to_string();
                    self.refresh();
                }
                if let Some(f) = pick_file {
                    self.path_input = f.display().to_string();
                    result = Some(Some(f));
                }

                if let Some(err) = &self.error {
                    ui.colored_label(egui::Color32::from_rgb(240, 110, 100), err);
                }

                ui.separator();
                ui.horizontal(|ui| {
                    if self.kind == DialogKind::ProjectFolder && ui.button("이 폴더 열기").clicked()
                    {
                        result = Some(Some(self.dir.clone()));
                    }
                    if ui.button("취소").clicked() {
                        result = Some(None);
                    }
                });
            });
        if !open && result.is_none() {
            return Some(None);
        }
        result
    }
}
