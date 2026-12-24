//! HyperTrigger UI 디자이너 — 게임 UI 를 코드 없이 디자인하는 독립 애플리케이션.
//!
//! 사용 예:
//! - `cargo run -p ui-designer`
//! - `cargo run -p ui-designer -- --project <프로젝트 폴더> --catalog <카탈로그.json> --screen hud`
//! - 창 없이 확인: `HT_DESIGNER_OPEN=hud HT_SCREENSHOT=out.png HT_SCREENSHOT_FRAME=20 cargo run -p ui-designer`

#![forbid(unsafe_code)]

mod app;
mod file_dialog;
mod panels;
mod tree_ops;
mod workspace;

use std::path::PathBuf;

use nexus_platform::WindowConfig;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut project: Option<PathBuf> = std::env::var_os("HT_PROJECT").map(PathBuf::from);
    let mut catalog: Option<PathBuf> = std::env::var_os("HT_CATALOG").map(PathBuf::from);
    let mut screen: Option<String> = std::env::var("HT_DESIGNER_OPEN").ok();
    let mut export_dir: Option<PathBuf> = None;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--project" | "-p" => project = args.next().map(PathBuf::from),
            "--catalog" | "-c" => catalog = args.next().map(PathBuf::from),
            "--screen" | "-s" => screen = args.next(),
            "--export" => export_dir = args.next().map(PathBuf::from),
            other if !other.starts_with('-') && project.is_none() => {
                project = Some(PathBuf::from(other));
            }
            _ => {}
        }
    }

    if let Some(dir) = export_dir {
        let mut ws = workspace::UiWorkspace::builtin_only();
        ws.root = Some(dir.clone());
        let count = ws.export_all().map_err(std::io::Error::other)?;
        println!("UI 파일 내보내기 완료 — {} ({count}개 파일)", dir.display());
        return Ok(());
    }

    let config = WindowConfig {
        title: String::from("HyperTrigger UI 디자이너"),
        width: 1600,
        height: 940,
        sim_hz: 60,
        icon: None,
    };
    nexus_platform::run(config, app::DesignerApp::new(project, catalog, screen))?;
    Ok(())
}
