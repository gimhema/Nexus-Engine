//! HyperTrigger 사운드 디자이너 — 효과음을 듣고 고르며 만드는 독립 애플리케이션.
//!
//! 인자 없이 켜면 편집 화면, 명령을 주면 창 없이 일한다 ([`cli::USAGE`]).
//! 쓰는 법은 `SOUND_DESIGNER_GUIDE.md`.

#![forbid(unsafe_code)]

mod app;
mod cli;
mod panels;
mod picture;
mod state;

use std::path::PathBuf;
use std::process::ExitCode;

/// 원본 폴더와 게임 소리 폴더.
#[derive(Clone, Debug)]
pub struct Dirs {
    pub sounds: PathBuf,
    pub audio: PathBuf,
}

impl Dirs {
    /// 실행 파일이나 지금 폴더에서 위로 올라가며 `sounds/` 를 찾는다.
    fn find() -> Self {
        let starts = [std::env::current_dir().ok(), std::env::current_exe().ok()];
        let root = starts
            .iter()
            .flatten()
            .flat_map(|p| p.ancestors().take(6))
            .find(|p| p.join("sounds").is_dir())
            .map_or_else(|| PathBuf::from("."), PathBuf::from);
        Self {
            sounds: root.join("sounds"),
            audio: root.join("assets").join("audio"),
        }
    }
}

fn main() -> ExitCode {
    let mut dirs = Dirs::find();
    let mut rest = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--sounds" => dirs.sounds = args.next().map_or(dirs.sounds, PathBuf::from),
            "--audio" => dirs.audio = args.next().map_or(dirs.audio, PathBuf::from),
            _ => rest.push(arg),
        }
    }
    let result = match rest.first().map(String::as_str) {
        None | Some("open") => app::run(dirs, rest.get(1).cloned()),
        Some(command) => cli::run(command, &rest[1..], &dirs),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("오류: {e}");
            ExitCode::FAILURE
        }
    }
}
