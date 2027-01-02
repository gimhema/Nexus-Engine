//! HyperTrigger — 프롬프트로 FPS 를 만드는 엔진.
//!
//! 프로젝트를 열면 **3D 뷰와 프롬프트 창**만 있다. 원하는 게임을 말로 설명하면 Claude 가 게임 명세를
//! 만들고([`generate`]), 엔진이 그것을 세워([`sim`]) 그 자리에서 플레이한다([`render`]).

#![forbid(unsafe_code)]

mod app;
mod armory;
mod audio;
mod bake;
mod difficulty;
mod dungeons;
mod field;
mod fx;
mod game_ui;
mod generate;
mod launcher;
mod level;
mod loot;
mod models;
mod nest;
mod options;
mod particles;
mod parts;
mod perf;
mod progress;
mod project;
mod render;
mod saves;
mod settings;
mod sfx_gen;
mod shipyard;
mod sim;
mod sky;
mod slots;
mod spec;
mod surface;
mod traits;
mod workshop;

use nexus_platform::WindowConfig;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = WindowConfig {
        title: String::from("HyperTrigger"),
        width: 1600,
        height: 900,
        // FPS 는 20Hz 로는 조작이 끊겨 보인다 — 시뮬레이션을 60Hz 로
        sim_hz: 60,
        // build.rs 가 만든다 — `ui/app_icon.png` 가 있으면 그것, 없으면 `icon_art.rs`
        icon: Some((
            include_bytes!(concat!(env!("OUT_DIR"), "/icon_64.rgba")).to_vec(),
            64,
        )),
    };
    nexus_platform::run(config, app::HyperApp::new())?;
    Ok(())
}
