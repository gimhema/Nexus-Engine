//! 시험 전용 — 엔진 시험 프로젝트(`apps/world-editor/testdata/fixture`)의 파일을 읽는다.
//!
//! 엔진은 게임 내용을 품지 않는다(`project` 모듈 doc). 규칙·편집 시험은 풍부한 실제 데이터가 있어야 해서,
//! 데모 프로젝트의 **텍스트 데이터**(규칙·표시·레벨·존·화면·스크립트, 맵 조각 `*.map.ron`)를 이 폴더에
//! 스냅샷으로 떠 두었다(2026-12-11). **엔진 시험 전용이다** — 데모를 고쳐도 여기는 따라가지 않고,
//! 시험이 데모 리포에 기대지 않는다. 그림(PNG·시트)은 없다.
//!
//! 그림이 꼭 필요한 시험(시트·종이 인형·타일셋·폰트 그림)은 [`demo_assets`] 로 데모 프로젝트를 찾고,
//! 없으면 **건너뛴다** — 데모는 별도 리포라 엔진 CI 에는 없다.
//!
//! 읽은 본문은 시험 프로세스가 끝날 때까지 남겨 `&'static str` 로 돌려준다 — 예전 `include_str!` 상수와
//! 같은 모양이라 시험 코드를 덜 고친다.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// 시험 프로젝트 루트.
pub(crate) fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/fixture")
}

/// 데모 프로젝트 — **그림까지 있을 때만** (`assets/` 아래 받아온 팩·WorldCanvas 결과). 없으면 `None` 이고
/// 시험은 건너뛴다(이유를 찍는다). 엔진 리포만 받은 곳·CI 에서는 늘 `None` 이다.
pub(crate) fn demo_assets(test: &str) -> Option<PathBuf> {
    let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../projects/demo");
    let ok = demo.join("assets/worldcanvas").is_dir() && demo.join("assets/third_party").is_dir();
    if !ok {
        eprintln!(
            "{test}: 건너뜀 — 데모 프로젝트의 그림이 없다 ({})",
            demo.display()
        );
    }
    ok.then_some(demo)
}

fn cache() -> &'static Mutex<HashMap<String, &'static str>> {
    static CACHE: OnceLock<Mutex<HashMap<String, &'static str>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 시험 프로젝트 파일 본문 — 프로젝트 루트 기준 경로. 없으면 `None`.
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

/// 시험 프로젝트 파일 본문 — 없으면 시험 실패.
pub(crate) fn text(rel: &str) -> &'static str {
    try_text(rel)
        .unwrap_or_else(|| panic!("시험 프로젝트 파일이 없음: {}", root().join(rel).display()))
}

/// 폴더 안의 `ext` 로 끝나는 파일 — `(번호, 본문)`, 번호 순. 번호는 파일 이름에서 `ext` 를 뗀 것
/// (`ui/hud.ui.ron` → `"hud"`).
pub(crate) fn files(dir: &str, ext: &str) -> Vec<(&'static str, &'static str)> {
    let Ok(entries) = std::fs::read_dir(root().join(dir)) else {
        panic!("시험 프로젝트 폴더가 없음: {}", root().join(dir).display());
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

/// 시험 프로젝트의 게임 데이터 스크립트 (`data/` 기준 경로) — 예전 내장 스크립트 자리.
pub(crate) fn script(path: &str) -> Option<&'static str> {
    try_text(&format!("data/{path}"))
}
