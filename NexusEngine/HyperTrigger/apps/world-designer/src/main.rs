//! HyperTrigger 월드맵 디자이너 — 맵을 눈으로 보며 제작하는 독립 애플리케이션.
//!
//! 사용 예:
//! - `cargo run -p world-designer`
//! - `cargo run -p world-designer -- --worlds world_samples/worlds --map lobby`
//! - `cargo run -p world-designer -- --export-sample world_samples/worlds`
//! - 창 없이 확인:
//!   `HT_WORLD_OPEN=lobby HT_SCREENSHOT=out.png HT_SCREENSHOT_FRAME=20 cargo run -p world-designer -- --worlds world_samples/worlds`

#![forbid(unsafe_code)]

mod app;
mod file_dialog;
mod history;
mod models;
mod ops;
mod panels;
mod scene;
mod sky;
mod workspace;

use std::path::PathBuf;

use nexus_platform::WindowConfig;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut worlds_dir: Option<PathBuf> = std::env::var_os("HT_WORLDS")
        .or_else(|| std::env::var_os("HT_PROJECT"))
        .map(PathBuf::from);
    let mut catalog: Option<PathBuf> = std::env::var_os("HT_CATALOG").map(PathBuf::from);
    let mut initial_map: Option<String> = std::env::var("HT_WORLD_OPEN").ok();
    let mut export_sample: Option<PathBuf> = None;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--worlds" | "--project" | "-p" => worlds_dir = args.next().map(PathBuf::from),
            "--catalog" | "-c" => catalog = args.next().map(PathBuf::from),
            "--map" | "-m" => initial_map = args.next(),
            "--export-sample" => export_sample = args.next().map(PathBuf::from),
            other if !other.starts_with('-') && worlds_dir.is_none() => {
                worlds_dir = Some(PathBuf::from(other));
            }
            _ => {}
        }
    }

    if let Some(dir) = export_sample {
        workspace::export_stage1_sample(&dir).map_err(std::io::Error::other)?;
        println!("1단계 견본 맵(lobby) 내보내기 완료 — {}", dir.display());
        return Ok(());
    }

    let config = WindowConfig {
        title: String::from("HyperTrigger 월드맵 디자이너"),
        width: 1600,
        height: 940,
        sim_hz: 60,
        icon: None,
    };
    nexus_platform::run(
        config,
        app::WorldDesignerApp::new(worlds_dir, catalog, initial_map),
    )?;
    Ok(())
}
