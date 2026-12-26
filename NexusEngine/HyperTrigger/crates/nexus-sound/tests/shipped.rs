//! 저장소의 `sounds/` 가 모두 읽히고, 그대로 내보낼 수 있다.

use std::path::Path;

use nexus_sound::{Library, check, check_set, measure, render};

#[test]
fn every_shipped_source_renders_cleanly() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let lib = Library::open(&root.join("sounds"));
    assert!(lib.errors.is_empty(), "{:?}", lib.errors);
    assert!(lib.sounds.len() >= 72, "{}", lib.sounds.len());
    assert!(!lib.templates.is_empty());
    for s in lib.sounds.values().chain(lib.templates.values()) {
        for v in 0..s.variants {
            let clip = render(s, v, &lib.samples).unwrap();
            let mut issues = check_set(s);
            issues.extend(check(s, &measure(&clip)));
            assert!(!issues.iter().any(|i| i.error), "{} {issues:?}", s.name);
        }
    }
}
