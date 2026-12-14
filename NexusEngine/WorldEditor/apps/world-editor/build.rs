//! 빌드 스크립트 — Windows(MSVC) 실행 파일에 아이콘을 넣는다.
//!
//! 그림은 앱과 같은 `src/icon_art.rs` 가 만든다(지금은 내장 마커 그림으로 만든 임시 아이콘).
//! `.ico` → 리소스 스크립트(`.rc`) → Windows SDK 의 `rc.exe` 로 `.res` → 링커에 실행 파일별로 넘긴다.
//! 새 크레이트 없이 SDK 만 쓴다. `rc.exe` 를 못 찾으면 경고만 내고 아이콘 없이 빌드한다 —
//! 빌드가 깨질 일은 아니다. 리눅스·다른 대상은 아무것도 하지 않는다(창 아이콘은 실행 중에 따로 붙는다).

use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "src/icon_art.rs"]
#[allow(dead_code)]
mod icon_art;

fn main() {
    println!("cargo:rerun-if-changed=src/icon_art.rs");
    println!("cargo:rerun-if-changed=../../assets/sprites/markers.png");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if os != "windows" || env != "msvc" {
        return;
    }
    let Some(rc) = find_rc() else {
        println!("cargo:warning=rc.exe(Windows SDK)를 찾지 못해 실행 파일 아이콘 없이 빌드합니다");
        return;
    };
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    for (bin, kind) in [
        ("world-editor", icon_art::IconKind::Editor),
        ("nexus-game", icon_art::IconKind::Game),
    ] {
        let ico = out.join(format!("{bin}.ico"));
        let rc_file = out.join(format!("{bin}.rc"));
        let res = out.join(format!("{bin}.res"));
        std::fs::write(&ico, icon_art::ico(kind)).expect("아이콘 쓰기");
        // 리소스 스크립트의 경로는 '/' 로 — '\' 는 이스케이프로 읽힌다
        let path = ico.display().to_string().replace('\\', "/");
        std::fs::write(&rc_file, format!("1 ICON \"{path}\"\n")).expect("리소스 스크립트 쓰기");
        let ok = Command::new(&rc)
            .arg("/nologo")
            .arg("/fo")
            .arg(&res)
            .arg(&rc_file)
            .status()
            .is_ok_and(|s| s.success());
        if ok {
            println!("cargo:rustc-link-arg-bin={bin}={}", res.display());
        } else {
            println!("cargo:warning={bin}: rc.exe 가 실패해 실행 파일 아이콘 없이 빌드합니다");
        }
    }
}

/// `rc.exe` — PATH(개발자 명령 프롬프트), 없으면 Windows SDK 설치 폴더의 가장 새 버전.
fn find_rc() -> Option<PathBuf> {
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let p = dir.join("rc.exe");
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let kits = Path::new("C:/Program Files (x86)/Windows Kits/10/bin");
    let mut found: Vec<PathBuf> = std::fs::read_dir(kits)
        .ok()?
        .flatten()
        .map(|e| e.path().join("x64").join("rc.exe"))
        .filter(|p| p.is_file())
        .collect();
    // 폴더 이름이 버전 (10.0.22621.0) — 이름순 마지막이 대개 가장 새 것
    found.sort();
    found.pop()
}
