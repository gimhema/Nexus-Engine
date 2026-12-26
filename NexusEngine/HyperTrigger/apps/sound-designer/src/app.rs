//! 창과 egui 를 잇는 껍데기. 일은 `state`, 모양은 `panels` 가 한다.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use nexus_platform::{App, Input, WindowConfig, WindowEvent, WindowTarget};
use nexus_render::{FrameStatus, RenderCommand, RenderError, Renderer};
use nexus_render_wgpu::{TextureCarry, UiFrame, WgpuRenderer, egui};

use crate::Dirs;
use crate::panels::{self, View};
use crate::picture::save_png;
use crate::state::State;

/// 한글 시스템 폰트 후보 (다른 디자이너 앱과 같다).
const FONTS: &[&str] = &[
    "C:/Windows/Fonts/malgun.ttf",
    "/usr/share/fonts/truetype/nanum/NanumGothic.ttf",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/google-noto-sans-cjk-fonts/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/nanum/NanumGothic.ttf",
    "/System/Library/Fonts/AppleSDGothicNeo.ttc",
];

/// 편집 화면을 연다.
pub fn run(dirs: Dirs, open: Option<String>) -> Result<(), String> {
    let config = WindowConfig {
        title: String::from("HyperTrigger 사운드 디자이너"),
        width: 1500,
        height: 920,
        sim_hz: 60,
        icon: None,
    };
    let shot = std::env::var_os("HT_SCREENSHOT").map(PathBuf::from);
    let frame = std::env::var("HT_SCREENSHOT_FRAME")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(20);
    let app = Designer {
        state: State::new(dirs, open.as_deref(), shot.is_some()),
        view: View::default(),
        renderer: None,
        target: None,
        egui: None,
        carry: TextureCarry::default(),
        frame: 0,
        shot: shot.map(|path| (path, frame)),
        exit: false,
    };
    nexus_platform::run(config, app).map_err(|e| e.to_string())
}

struct Designer {
    state: State,
    view: View,
    renderer: Option<WgpuRenderer>,
    target: Option<WindowTarget>,
    egui: Option<(egui::Context, egui_winit::State)>,
    carry: TextureCarry,
    frame: u64,
    /// 이 프레임을 저장하고 끝낸다 (`HT_SCREENSHOT`).
    shot: Option<(PathBuf, u64)>,
    exit: bool,
}

impl std::fmt::Debug for Designer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Designer").finish_non_exhaustive()
    }
}

impl App for Designer {
    fn init(&mut self, target: &WindowTarget) -> Result<(), String> {
        let (width, height) = target.size();
        let renderer =
            WgpuRenderer::new(target.clone(), width, height).map_err(|e| e.to_string())?;
        let ctx = egui::Context::default();
        let own = std::env::var("HT_UI_FONT").ok();
        let font = own
            .as_deref()
            .into_iter()
            .chain(FONTS.iter().copied())
            .find_map(|p| std::fs::read(p).ok());
        if let Some(bytes) = font {
            let mut fonts = egui::FontDefinitions::default();
            fonts
                .font_data
                .insert("korean".into(), Arc::new(egui::FontData::from_owned(bytes)));
            for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                fonts
                    .families
                    .entry(family)
                    .or_default()
                    .push("korean".into());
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
        self.egui = Some((ctx, state));
        self.renderer = Some(renderer);
        self.target = Some(target.clone());
        Ok(())
    }

    fn window_event(&mut self, target: &WindowTarget, event: &WindowEvent) -> bool {
        self.egui
            .as_mut()
            .is_some_and(|(_, s)| s.on_window_event(target.window(), event).consumed)
    }

    fn fixed_update(&mut self, _dt: Duration, _input: &Input) {}

    fn render(&mut self, _alpha: f32) {
        self.frame += 1;
        self.state.tick();
        let (Some((ctx, winit_state)), Some(target), Some(renderer)) = (
            self.egui.as_mut(),
            self.target.as_ref(),
            self.renderer.as_mut(),
        ) else {
            return;
        };
        let raw = winit_state.take_egui_input(target.window());
        let output = ctx.run_ui(raw, |ui| panels::show(ui, &mut self.state, &mut self.view));
        winit_state.handle_platform_output(target.window(), output.platform_output);
        let mut frame = UiFrame {
            primitives: ctx.tessellate(output.shapes, output.pixels_per_point),
            textures_delta: output.textures_delta,
            pixels_per_point: output.pixels_per_point,
        };
        self.carry.apply_to(&mut frame);

        let capture = self.shot.as_ref().is_some_and(|(_, at)| self.frame == *at);
        if capture && let Err(e) = renderer.request_capture() {
            eprintln!("스크린샷 불가 — {e}");
            self.exit = true;
        }
        let mut frame = Some(frame);
        if let Err(e) = draw(renderer, &mut frame) {
            eprintln!("프레임 건너뜀 — {e}");
        }
        if let Some(rest) = frame {
            self.carry.stash(rest);
        }
        if let Some((path, _)) = &self.shot
            && let Some(result) = renderer.take_capture()
        {
            let saved = result
                .map_err(|e| e.to_string())
                .and_then(|c| save_png(path, c.width, c.height, &c.rgba));
            match saved {
                Ok(()) => println!("스크린샷 저장 — {}", path.display()),
                Err(e) => eprintln!("스크린샷 실패 — {e}"),
            }
            self.exit = true;
        }
    }

    fn resize(&mut self, width: u32, height: u32) {
        if let Some(r) = self.renderer.as_mut() {
            r.resize(width, height);
        }
    }

    fn should_exit(&self) -> bool {
        self.exit
    }

    fn shutdown(&mut self) {
        self.state.keep_drafts();
    }
}

fn draw(renderer: &mut WgpuRenderer, ui: &mut Option<UiFrame>) -> Result<(), RenderError> {
    if renderer.begin_frame()? == FrameStatus::Skipped {
        return Ok(());
    }
    renderer.submit(RenderCommand::Clear {
        color: [0.1, 0.1, 0.12, 1.0],
    })?;
    if let Some(frame) = ui.take() {
        renderer.submit_ui(frame)?;
    }
    renderer.end_frame()
}
