//! 프로젝트 — 게임 하나의 데이터 폴더 (언리얼의 `.uproject` 가 든 폴더).
//!
//! 엔진(이 앱)은 게임 내용을 품지 않는 것이 목표다. 게임 데이터·레벨·존·화면·애셋은 **프로젝트 폴더**에 있고,
//! 에디터와 게임은 프로젝트 폴더를 **작업 디렉터리로 삼아** 연다. 그래서 데이터 경로(`data/rules.ron`·`zones/` …)는
//! 지금처럼 프로젝트 루트 기준 상대 경로 그대로다.
//!
//! | | |
//! |---|---|
//! | 표지 | `data/project.ron` 이 있는 폴더가 프로젝트다 ([`MARKER`]) |
//! | 여는 순서 | `--project <폴더>` 인자 → `NEXUS_PROJECT` → 작업 디렉터리 → (게임만) 실행 파일 옆 → (에디터만) 프로젝트 브라우저 |
//! | 새 프로젝트 | 엔진에 든 템플릿(`apps/world-editor/template/`)을 빈 폴더에 쓴다 ([`create`]) |
//! | 최근 목록 | 사용자 설정 폴더의 `recent_projects.ron` — Linux `$XDG_CONFIG_HOME/nexus` (`~/.config/nexus`), Windows `%APPDATA%\Nexus` |
//!
//! **프로젝트를 바꿀 때는 프로세스를 다시 띄운다** ([`relaunch`]). winit 이벤트 루프는 프로세스당 하나이고,
//! 에디터 상태(씬·플레이·편집기 창이 들고 있는 캐시)를 하나도 남기지 않고 비우는 것보다 확실하다.
//! 언리얼도 프로젝트를 바꾸면 에디터를 다시 연다. 시작할 때 브라우저에서 고르는 것은 아직 아무것도
//! 읽지 않은 상태라 같은 프로세스에서 이어 간다.

use std::path::{Path, PathBuf};

/// 프로젝트 폴더를 알아보는 표지 파일 — 프로젝트 루트 기준.
pub(crate) const MARKER: &str = crate::level::PROJECT_PATH;

/// 열 프로젝트 폴더 (`--project` 인자와 같다).
pub(crate) const ENV_PROJECT: &str = "NEXUS_PROJECT";

/// 최근 프로젝트를 몇 개까지 기억하나.
const MAX_RECENT: usize = 12;

/// 최근 목록 파일 이름 — 사용자 설정 폴더 안.
const RECENT_FILE: &str = "recent_projects.ron";

/// 새 프로젝트 템플릿 — `(프로젝트 루트 기준 경로, 본문)`. 데모 애셋을 하나도 가리키지 않아서
/// 엔진 내장 마커 그림만으로 열리고 플레이된다.
///
/// `data/project.ron` 의 `"{{name}}"` 은 만들 때 프로젝트 이름(RON 문자열)으로 바뀐다.
const TEMPLATE: &[(&str, &str)] = &[
    (
        "data/project.ron",
        include_str!("../template/data/project.ron"),
    ),
    ("data/rules.ron", include_str!("../template/data/rules.ron")),
    (
        "data/display.ron",
        include_str!("../template/data/display.ron"),
    ),
    (
        "data/terrain.ron",
        include_str!("../template/data/terrain.ron"),
    ),
    (
        "levels/main.level.ron",
        include_str!("../template/levels/main.level.ron"),
    ),
    (
        "zones/main.zone.ron",
        include_str!("../template/zones/main.zone.ron"),
    ),
    (".gitignore", include_str!("../template/gitignore")),
];

/// 템플릿의 이름 자리.
const NAME_SLOT: &str = "\"{{name}}\"";

/// 템플릿이 만드는 빈 폴더 — 사용자가 어디에 무엇을 두는지 바로 보이게.
const TEMPLATE_DIRS: &[&str] = &["assets", "ui", "data/scripts"];

/// 이 폴더가 프로젝트인가.
pub(crate) fn is_project(dir: &Path) -> bool {
    dir.join(MARKER).is_file()
}

/// 명령줄 인자에서 `--project <폴더>` / `--project=<폴더>` 를 찾는다.
fn project_arg(args: impl IntoIterator<Item = String>) -> Option<PathBuf> {
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == "--project" {
            return args.next().map(PathBuf::from);
        }
        if let Some(path) = arg.strip_prefix("--project=") {
            return Some(PathBuf::from(path));
        }
    }
    None
}

/// 실행할 때 지정된 프로젝트 — 인자가 환경변수보다 이긴다. 지정했는데 프로젝트가 아니면 오류
/// (엉뚱한 폴더를 조용히 브라우저로 넘기지 않는다).
pub(crate) fn from_launch() -> Result<Option<PathBuf>, String> {
    let given = project_arg(std::env::args().skip(1))
        .or_else(|| std::env::var_os(ENV_PROJECT).map(PathBuf::from));
    match given {
        Some(dir) if is_project(&dir) => Ok(Some(dir)),
        Some(dir) => Err(format!(
            "{} 은(는) 프로젝트 폴더가 아닙니다 ({MARKER} 가 없음)",
            dir.display()
        )),
        None => Ok(None),
    }
}

/// 에디터가 시작할 때 열 프로젝트 — 지정된 것, 아니면 작업 디렉터리가 프로젝트일 때 그곳.
/// `None` 이면 프로젝트 브라우저를 띄운다.
pub(crate) fn for_editor() -> Result<Option<PathBuf>, String> {
    if let Some(dir) = from_launch()? {
        return Ok(Some(dir));
    }
    Ok(Path::new(".").canonicalize().ok().filter(|d| is_project(d)))
}

/// 게임이 열 프로젝트 — 지정된 것 → 작업 디렉터리 → 실행 파일 옆(배포한 게임은 실행 파일과 데이터가 함께 있다).
pub(crate) fn for_game() -> Result<PathBuf, String> {
    if let Some(dir) = for_editor()? {
        return Ok(dir);
    }
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .filter(|d| is_project(d))
    {
        return Ok(dir);
    }
    Err(format!(
        "열 프로젝트가 없습니다 — `--project <폴더>` 나 {ENV_PROJECT} 로 지정하거나, \
         프로젝트 폴더({MARKER} 가 있는 곳)에서 실행하세요"
    ))
}

/// 프로젝트를 연다 — 그 폴더를 작업 디렉터리로 삼고 최근 목록 맨 앞에 둔다. 절대 경로를 돌려준다.
pub(crate) fn enter(dir: &Path) -> Result<PathBuf, String> {
    let dir = dir
        .canonicalize()
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    if !is_project(&dir) {
        return Err(format!(
            "{} 은(는) 프로젝트 폴더가 아닙니다 ({MARKER} 가 없음)",
            dir.display()
        ));
    }
    std::env::set_current_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    // 최근 목록은 편의다 — 못 써도 프로젝트는 열린다.
    if let Err(e) = remember(&dir) {
        eprintln!("최근 프로젝트 목록을 쓰지 못함 — {e}");
    }
    Ok(dir)
}

/// 프로젝트 이름 — `project.ron` 의 `name`, 비었거나 못 읽으면 폴더 이름.
pub(crate) fn name_of(dir: &Path) -> String {
    std::fs::read_to_string(dir.join(MARKER))
        .ok()
        .and_then(|text| crate::level::read_project(&text).ok())
        .map(|p| p.name)
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| folder_name(dir))
}

fn folder_name(dir: &Path) -> String {
    dir.file_name().map_or_else(
        || dir.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// 프로젝트를 바꾸려고 에디터를 다시 띄운다 — `dir` 이 `None` 이면 프로젝트 브라우저로.
/// 성공하면 부른 쪽이 창을 닫아야 한다.
pub(crate) fn relaunch(dir: Option<&Path>) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("실행 파일 위치: {e}"))?;
    let mut cmd = std::process::Command::new(exe);
    // 지금 프로젝트를 가리키는 환경변수가 새 프로세스로 따라가면 브라우저가 뜨지 않는다.
    cmd.env_remove(ENV_PROJECT);
    match dir {
        Some(dir) => {
            cmd.arg("--project").arg(dir);
        }
        // 작업 디렉터리가 지금 프로젝트라 그대로 두면 다시 그 프로젝트가 열린다.
        None => {
            if let Some(home) = home_dir() {
                cmd.current_dir(home);
            }
        }
    }
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("에디터를 다시 띄우지 못함 — {e}"))
}

// ─────────────────────────────────────────────────────────────────────────────
// 새 프로젝트
// ─────────────────────────────────────────────────────────────────────────────

/// 새 프로젝트 폴더 이름으로 쓸 수 있는가 — 경로 구분자·`..`·앞뒤 공백 없이.
pub(crate) fn folder_ok(folder: &str) -> bool {
    !folder.is_empty()
        && folder.trim() == folder
        && folder != "."
        && folder != ".."
        && !folder.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
}

/// `parent/folder` 에 템플릿으로 새 프로젝트를 만든다. 폴더가 이미 있으면 **비어 있을 때만** 쓴다
/// (남의 파일을 덮어쓰지 않는다). 만든 폴더의 절대 경로를 돌려준다.
pub(crate) fn create(parent: &Path, folder: &str, name: &str) -> Result<PathBuf, String> {
    if !folder_ok(folder) {
        return Err(format!("폴더 이름으로 쓸 수 없음: {folder:?}"));
    }
    let name = if name.trim().is_empty() {
        folder
    } else {
        name.trim()
    };
    let dir = parent.join(folder);
    if dir.exists() {
        let mut entries = std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        if entries.next().is_some() {
            return Err(format!("{} 이(가) 비어 있지 않습니다", dir.display()));
        }
    }
    let quoted = ron::to_string(name).map_err(|e| format!("프로젝트 이름: {e}"))?;
    for (rel, text) in TEMPLATE {
        let path = dir.join(rel);
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        }
        let text = if *rel == MARKER {
            text.replace(NAME_SLOT, &quoted)
        } else {
            (*text).to_owned()
        };
        std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    for rel in TEMPLATE_DIRS {
        let path = dir.join(rel);
        std::fs::create_dir_all(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    dir.canonicalize()
        .map_err(|e| format!("{}: {e}", dir.display()))
}

/// 새 프로젝트를 만들 기본 위치 — 홈 폴더 아래 `NexusProjects`.
pub(crate) fn default_parent() -> PathBuf {
    home_dir().map_or_else(|| PathBuf::from("."), |home| home.join("NexusProjects"))
}

// ─────────────────────────────────────────────────────────────────────────────
// 최근 프로젝트
// ─────────────────────────────────────────────────────────────────────────────

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// 사용자 설정 폴더 — 의존성을 늘리지 않으려고 OS 규약을 직접 따른다.
pub(crate) fn config_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("Nexus"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|d| d.is_absolute())
            .or_else(|| home_dir().map(|h| h.join(".config")))
            .map(|d| d.join("nexus"))
    }
}

/// 최근에 연 프로젝트 — 최근 것부터. 지금은 없는 폴더도 그대로 돌려준다(브라우저가 흐리게 보인다).
pub(crate) fn recent() -> Vec<PathBuf> {
    config_dir().map_or_else(Vec::new, |d| read_recent(&d.join(RECENT_FILE)))
}

fn read_recent(path: &Path) -> Vec<PathBuf> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| ron::from_str::<Vec<String>>(&text).ok())
        .unwrap_or_default()
        .into_iter()
        .map(PathBuf::from)
        .collect()
}

fn remember(dir: &Path) -> Result<(), String> {
    let Some(config) = config_dir() else {
        return Ok(());
    };
    remember_in(&config.join(RECENT_FILE), dir)
}

fn remember_in(file: &Path, dir: &Path) -> Result<(), String> {
    let mut list = read_recent(file);
    list.retain(|p| p != dir);
    list.insert(0, dir.to_path_buf());
    list.truncate(MAX_RECENT);
    let strings: Vec<String> = list.iter().map(|p| p.display().to_string()).collect();
    let text =
        ron::ser::to_string_pretty(&strings, ron::ser::PrettyConfig::default().new_line("\n"))
            .map_err(|e| e.to_string())?;
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    }
    std::fs::write(file, text).map_err(|e| format!("{}: {e}", file.display()))
}

/// 최근 목록에서 뺀다 — 브라우저의 「목록에서 빼기」. 폴더는 건드리지 않는다.
pub(crate) fn forget(dir: &Path) -> Result<(), String> {
    let Some(config) = config_dir() else {
        return Ok(());
    };
    let file = config.join(RECENT_FILE);
    let mut list = read_recent(&file);
    list.retain(|p| p != dir);
    let strings: Vec<String> = list.iter().map(|p| p.display().to_string()).collect();
    let text =
        ron::ser::to_string_pretty(&strings, ron::ser::PrettyConfig::default().new_line("\n"))
            .map_err(|e| e.to_string())?;
    std::fs::write(&file, text).map_err(|e| format!("{}: {e}", file.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nexus-project-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn template(rel: &str) -> &'static str {
        TEMPLATE.iter().find(|(p, _)| *p == rel).unwrap().1
    }

    #[test]
    fn the_project_flag_takes_both_spellings() {
        let args = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            project_arg(args(&["--project", "games/rpg"])),
            Some(PathBuf::from("games/rpg"))
        );
        assert_eq!(
            project_arg(args(&["-x", "--project=games/rpg"])),
            Some(PathBuf::from("games/rpg"))
        );
        assert_eq!(project_arg(args(&["games/rpg"])), None);
        assert_eq!(project_arg(args(&["--project"])), None);
    }

    #[test]
    fn the_template_is_a_valid_project() {
        // 엔진이 읽는 검사 그대로 — 새 프로젝트가 열리자마자 오류를 내면 안 된다.
        let project =
            crate::level::read_project(&template(MARKER).replace(NAME_SLOT, "\"새 게임\""))
                .expect("project.ron");
        assert_eq!(project.name, "새 게임");
        let level = crate::level::read_level(template("levels/main.level.ron")).expect("레벨");
        assert_eq!(project.startup_level, "main");
        assert_eq!(level.zone.as_deref(), Some("zones/main.zone.ron"));
        crate::zone_file::from_ron(template("zones/main.zone.ron")).expect("존");
        crate::game_data::GameData::parse(template("data/rules.ron"), template("data/display.ron"))
            .expect("게임 데이터");
    }

    #[test]
    fn the_template_does_not_point_at_any_asset() {
        // 템플릿은 엔진에 든다 — 프로젝트에 없는 그림을 가리키면 새 프로젝트가 경고부터 낸다.
        for (rel, text) in TEMPLATE {
            assert!(!text.contains("assets/"), "{rel} 이(가) 애셋을 가리킨다");
        }
    }

    #[test]
    fn create_writes_the_template_and_names_the_project() {
        let parent = scratch("create");
        let dir = create(&parent, "my_game", "내 \"첫\" 게임").unwrap();
        assert!(is_project(&dir));
        assert_eq!(name_of(&dir), "내 \"첫\" 게임");
        for (rel, _) in TEMPLATE {
            assert!(dir.join(rel).is_file(), "{rel}");
        }
        for rel in TEMPLATE_DIRS {
            assert!(dir.join(rel).is_dir(), "{rel}");
        }
        // 이름을 비우면 폴더 이름.
        let other = create(&parent, "other", "  ").unwrap();
        assert_eq!(name_of(&other), "other");
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn create_refuses_a_folder_with_files_but_accepts_an_empty_one() {
        let parent = scratch("refuse");
        std::fs::create_dir_all(parent.join("used")).unwrap();
        std::fs::write(parent.join("used/notes.txt"), "내 파일").unwrap();
        assert!(create(&parent, "used", "x").is_err());
        assert_eq!(
            std::fs::read_to_string(parent.join("used/notes.txt")).unwrap(),
            "내 파일"
        );
        std::fs::create_dir_all(parent.join("empty")).unwrap();
        assert!(create(&parent, "empty", "x").is_ok());
        for bad in ["", " a", "a/b", "..", "a\\b", "c:"] {
            assert!(create(&parent, bad, "x").is_err(), "{bad:?}");
        }
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn recent_puts_the_latest_first_without_duplicates() {
        let dir = scratch("recent");
        let file = dir.join(RECENT_FILE);
        remember_in(&file, Path::new("/a")).unwrap();
        remember_in(&file, Path::new("/b")).unwrap();
        remember_in(&file, Path::new("/a")).unwrap();
        assert_eq!(
            read_recent(&file),
            [PathBuf::from("/a"), PathBuf::from("/b")]
        );
        for i in 0..20 {
            remember_in(&file, &PathBuf::from(format!("/p{i}"))).unwrap();
        }
        assert_eq!(read_recent(&file).len(), MAX_RECENT);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_demo_project_is_a_project() {
        let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../projects/demo");
        if demo.exists() {
            assert!(is_project(&demo));
            assert_eq!(name_of(&demo), "Nexus 데모 RPG");
        }
    }
}
