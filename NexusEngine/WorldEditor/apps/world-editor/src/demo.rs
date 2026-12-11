//! 시험 전용 — 데모 프로젝트(`projects/demo`) 파일을 디스크에서 읽는다.
//!
//! 엔진은 데모 데이터를 실행 파일에 품지 않는다(`project` 모듈 doc). 그런데 지금 시험 상당수가 데모의
//! 실제 콘텐츠(마을 존·샘플 RPG 규칙)로 규칙을 검증하므로, 예전 `include_str!` 자리를 이 모듈이 대신한다.
//! **임시 다리다** — 엔진 시험은 리포 안의 작은 시험 프로젝트로, 데모 통과 시험은 데모 쪽으로 옮긴다
//! (CLAUDE.md 「프로젝트」의 남은 단계).
//!
//! 읽은 본문은 시험 프로세스가 끝날 때까지 남겨 `&'static str` 로 돌려준다 — 예전 상수와 같은 모양이라
//! 시험 코드를 덜 고친다.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// 데모 프로젝트 루트.
pub(crate) fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../projects/demo")
}

fn cache() -> &'static Mutex<HashMap<String, &'static str>> {
    static CACHE: OnceLock<Mutex<HashMap<String, &'static str>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 데모 파일 본문 — 프로젝트 루트 기준 경로. 없으면 `None`.
pub(crate) fn try_text(rel: &str) -> Option<&'static str> {
    let mut cache = cache()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(text) = cache.get(rel) {
        return Some(text);
    }
    let text: &'static str = std::fs::read_to_string(root().join(rel)).ok()?.leak();
    cache.insert(rel.to_owned(), text);
    Some(text)
}

/// 데모 파일 본문 — 없으면 시험 실패.
pub(crate) fn text(rel: &str) -> &'static str {
    try_text(rel).unwrap_or_else(|| panic!("데모 파일이 없음: {}", root().join(rel).display()))
}

/// 폴더 안의 `ext` 로 끝나는 파일 — `(번호, 본문)`, 번호 순. 번호는 파일 이름에서 `ext` 를 뗀 것
/// (`ui/hud.ui.ron` → `"hud"`).
pub(crate) fn files(dir: &str, ext: &str) -> Vec<(&'static str, &'static str)> {
    let Ok(entries) = std::fs::read_dir(root().join(dir)) else {
        panic!("데모 폴더가 없음: {}", root().join(dir).display());
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|e| e.file_name().to_str().map(str::to_owned))
        .filter(|n| n.ends_with(ext))
        .collect();
    names.sort();
    names
        .into_iter()
        .map(|name| {
            let text = text(&format!("{dir}/{name}"));
            let id: &'static str = name[..name.len() - ext.len()].to_owned().leak();
            (id, text)
        })
        .collect()
}

/// 데모의 게임 데이터 스크립트 (`data/` 기준 경로) — 예전 내장 스크립트 자리.
pub(crate) fn script(path: &str) -> Option<&'static str> {
    try_text(&format!("data/{path}"))
}
