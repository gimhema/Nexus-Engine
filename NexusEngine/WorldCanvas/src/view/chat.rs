//! 대화 패널 — 우측 대화 내역 + View 아래 프롬프트 입력창.
//!
//! 프롬프트를 보내면 고른 에이전트가 작업 폴더에서 일하고, 진행 내역이 우측에 쌓인다.
//! 대화는 백엔드마다 `.session/` 에 저장되어 다시 켜도 이어서 피드백할 수 있다.

use std::path::PathBuf;

use eframe::egui::{self, Color32, RichText};

use crate::agent::{self, Backend, Entry, Event, Role, Run};

pub struct Chat {
    workdir: PathBuf,
    backends: Vec<Backend>,
    backend: usize,
    entries: Vec<Entry>,
    session: Option<String>,
    input: String,
    run: Option<Run>,
    /// 새 내역이 오면 맨 아래로 스크롤.
    stick_bottom: bool,
}

impl std::fmt::Debug for Chat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Chat")
            .field("entries", &self.entries.len())
            .finish()
    }
}

impl Chat {
    pub fn new() -> Self {
        let workdir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let backends = Backend::available();
        let mut c = Self {
            workdir,
            backends,
            backend: 0,
            entries: Vec::new(),
            session: None,
            input: std::env::var("WORLDCANVAS_PROMPT").unwrap_or_default(),
            run: None,
            stick_bottom: true,
        };
        c.load();
        c
    }

    fn current(&self) -> &Backend {
        &self.backends[self.backend]
    }

    fn load(&mut self) {
        let (entries, session) =
            agent::load_history(&agent::history_path(&self.workdir, self.current()));
        self.entries = entries;
        self.session = session;
        self.stick_bottom = true;
    }

    fn save(&self) {
        let path = agent::history_path(&self.workdir, self.current());
        if let Err(e) = agent::save_history(&path, &self.entries, self.session.as_deref()) {
            eprintln!("대화 내역 저장 실패 — {}: {e}", path.display());
        }
    }

    fn push(&mut self, role: Role, text: impl Into<String>) {
        self.entries.push(Entry {
            role,
            text: text.into(),
        });
        self.stick_bottom = true;
    }

    /// 실행 중인 에이전트 소식을 받아 내역에 붙인다. 실행 중이면 true (계속 다시 그려야 함).
    pub fn poll(&mut self) -> bool {
        let Some(run) = &self.run else {
            return false;
        };
        let events: Vec<Event> = run.rx.try_iter().collect();
        let mut finished = None;
        for ev in events {
            match ev {
                Event::Entry(e) => self.push(e.role, e.text),
                Event::Session(id) => self.session = Some(id),
                Event::Done(ok) => finished = Some(ok),
            }
        }
        if let Some(ok) = finished {
            self.run = None;
            if !ok {
                self.push(Role::System, "작업이 실패로 끝남");
            }
            self.save();
            return false;
        }
        true
    }

    fn send(&mut self) {
        let prompt = self.input.trim().to_owned();
        if prompt.is_empty() || self.run.is_some() {
            return;
        }
        self.push(Role::User, prompt.clone());
        self.input.clear();
        let session = self
            .current()
            .resumes()
            .then(|| self.session.clone())
            .flatten();
        match agent::start(self.current(), &self.workdir, &prompt, session.as_deref()) {
            Ok(run) => self.run = Some(run),
            Err(e) => self.push(Role::System, e),
        }
        self.save();
    }

    /// 작업 폴더 — 에이전트가 읽을 파일(주석 스크린샷 등)을 여기 기준으로 둔다.
    pub fn workdir(&self) -> &std::path::Path {
        &self.workdir
    }

    /// `mark` 번째 내역 이후 마지막으로 보낸 요청과, 다음에 쓸 표시 (변경 기록이 "이 버전을 만든 요청"으로 붙인다).
    pub fn last_prompt_since(&self, mark: usize) -> (String, usize) {
        let text = self
            .entries
            .iter()
            .skip(mark)
            .rev()
            .find(|e| e.role == Role::User)
            .map(|e| e.text.clone())
            .unwrap_or_default();
        (text, self.entries.len())
    }

    /// 프롬프트 입력창 끝에 붙인다 (3D 주석 보내기). 보내기는 사용자가 한다.
    pub fn append_input(&mut self, text: &str) {
        if !self.input.trim().is_empty() && !self.input.ends_with('\n') {
            self.input.push('\n');
        }
        self.input.push_str(text);
    }

    /// 우측 패널 — 백엔드 선택, 대화 내역.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("에이전트");
            let mut pick = self.backend;
            egui::ComboBox::from_id_salt("backend")
                .selected_text(self.current().label().to_owned())
                .show_ui(ui, |ui| {
                    for (i, b) in self.backends.iter().enumerate() {
                        ui.selectable_value(&mut pick, i, b.label());
                    }
                });
            if pick != self.backend && self.run.is_none() {
                self.backend = pick;
                self.load();
            }
            if ui
                .add_enabled(self.run.is_none(), egui::Button::new("새 대화"))
                .on_hover_text("내역을 비우고 새 세션으로 시작")
                .clicked()
            {
                self.entries.clear();
                self.session = None;
                self.save();
            }
        });
        if *self.current() == Backend::Antigravity {
            ui.label(
                RichText::new("Antigravity CLI(agy) 필요 — 처음 한 번 터미널에서 agy 로 로그인")
                    .small()
                    .weak(),
            );
        }
        ui.separator();

        let stick = std::mem::take(&mut self.stick_bottom);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .stick_to_bottom(stick)
            .show(ui, |ui| {
                if self.entries.is_empty() {
                    ui.label(RichText::new("아래 입력창에 요청을 적으면 에이전트가 작업하고, 결과는 View 에 바로 보인다.").weak());
                }
                for e in &self.entries {
                    entry_ui(ui, e);
                }
                if self.run.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new("작업 중…").weak());
                    });
                }
                if stick {
                    ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
                }
            });
    }

    /// View 아래 프롬프트 입력창. Ctrl+Enter 또는 [전송].
    pub fn input_ui(&mut self, ui: &mut egui::Ui) {
        let running = self.run.is_some();
        let hint = format!(
            "{} 에게 요청 / 피드백 — Ctrl+Enter 로 전송",
            self.current().label()
        );
        ui.horizontal(|ui| {
            let w = ui.available_width() - 80.0;
            let edit = egui::TextEdit::multiline(&mut self.input)
                .desired_rows(3)
                .desired_width(w.max(100.0))
                .hint_text(hint);
            let resp = ui.add_enabled(!running, edit);
            let ctrl_enter = resp.has_focus()
                && ui.input(|i| i.key_pressed(egui::Key::Enter) && i.modifiers.command);
            ui.vertical(|ui| {
                if running {
                    if ui.button("■ 중지").clicked()
                        && let Some(run) = &mut self.run
                    {
                        run.stop();
                    }
                } else if ui.button("전송").clicked() || ctrl_enter {
                    self.send();
                }
            });
        });
    }
}

fn entry_ui(ui: &mut egui::Ui, e: &Entry) {
    match e.role {
        Role::User => {
            egui::Frame::new()
                .fill(Color32::from_rgb(0x2a, 0x3a, 0x55))
                .corner_radius(6.0)
                .inner_margin(6.0)
                .show(ui, |ui| {
                    ui.label(RichText::new(&e.text).color(Color32::WHITE));
                });
        }
        Role::Agent => {
            ui.label(&e.text);
        }
        Role::Tool => {
            ui.label(
                RichText::new(format!("⚙ {}", e.text))
                    .small()
                    .weak()
                    .monospace(),
            );
        }
        Role::System => {
            ui.label(
                RichText::new(&e.text)
                    .small()
                    .color(Color32::from_rgb(0xe0, 0xa0, 0x50)),
            );
        }
    }
    ui.add_space(4.0);
}
