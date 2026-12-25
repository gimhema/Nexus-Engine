//! 프로젝트 — 게임 하나의 폴더. WorldEditor 의 프로젝트 규칙을 그대로 따른다.
//!
//! | | |
//! |---|---|
//! | 표지 | `hypertrigger.json` 이 있는 폴더가 프로젝트다 ([`MARKER`]) |
//! | 게임 | `game.json` — 지금 게임 명세 ([`crate::spec::GameSpec`]) |
//! | 기록 | `prompts.json` — 지금까지의 요청과 Claude 의 요약 (다음 요청의 맥락이 된다) |
//! | 여는 순서 | `--project <폴더>` 인자 → `HT_PROJECT` → 작업 디렉터리 → 프로젝트 브라우저 |
//! | 최근 목록 | 사용자 설정 폴더의 `recent_projects.json` — Windows `%APPDATA%\HyperTrigger`, Linux `~/.config/hypertrigger` |
//!
//! **프로젝트를 바꿀 때는 프로세스를 다시 띄운다** ([`relaunch`]) — WorldEditor 와 같은 이유.
//! 되돌리기 기록은 메모리에만 있다(파일은 늘 지금 게임 하나).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::spec::GameSpec;

/// 프로젝트 표지 파일.
pub const MARKER: &str = "hypertrigger.json";
/// 게임 명세 파일.
pub const GAME_FILE: &str = "game.json";
/// 요청 기록 파일.
pub const PROMPTS_FILE: &str = "prompts.json";
/// 열 프로젝트 (`--project` 와 같다).
pub const ENV_PROJECT: &str = "HT_PROJECT";
/// 되돌리기 최대 단계.
const MAX_UNDO: usize = 50;
const MAX_RECENT: usize = 12;
const RECENT_FILE: &str = "recent_projects.json";

/// 표지 파일 내용.
#[derive(Debug, Serialize, Deserialize)]
struct Marker {
    name: String,
    /// 형식 번호 — 바뀌면 옛 파일을 알아보려고.
    version: u32,
}

/// 요청 하나와 그 결과.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Turn {
    pub prompt: String,
    pub summary: String,
}

/// 연 프로젝트.
#[derive(Debug)]
pub struct Project {
    pub dir: PathBuf,
    pub name: String,
    pub spec: GameSpec,
    pub turns: Vec<Turn>,
    undo: Vec<GameSpec>,
    redo: Vec<GameSpec>,
}

impl Project {
    /// 폴더를 연다. 게임 파일이 없거나 깨졌으면 시작 게임으로 열고 그 사실을 알린다.
    ///
    /// # Errors
    /// 프로젝트 폴더가 아니면.
    pub fn open(dir: &Path) -> Result<(Self, Vec<String>), String> {
        if !is_project(dir) {
            return Err(not_a_project(dir));
        }
        let mut notes = Vec::new();
        let spec = match std::fs::read_to_string(dir.join(GAME_FILE)) {
            Ok(text) => match GameSpec::from_json(&text) {
                Ok((spec, fixed)) => {
                    notes.extend(fixed);
                    spec
                }
                Err(e) => {
                    notes.push(format!("{GAME_FILE}: {e} — 시작 게임으로 엶"));
                    GameSpec::starter()
                }
            },
            Err(_) => {
                notes.push(format!("{GAME_FILE} 이 없어 시작 게임으로 엶"));
                GameSpec::starter()
            }
        };
        let turns = std::fs::read_to_string(dir.join(PROMPTS_FILE))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        Ok((
            Self {
                dir: dir.to_path_buf(),
                name: name_of(dir),
                spec,
                turns,
                undo: Vec::new(),
                redo: Vec::new(),
            },
            notes,
        ))
    }

    /// 새 명세로 바꾼다 — 한 번이 되돌리기 한 단계. 요청에서 왔으면 기록에 남긴다.
    pub fn replace(&mut self, spec: GameSpec, turn: Option<Turn>) {
        let old = std::mem::replace(&mut self.spec, spec);
        self.undo.push(old);
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
        if let Some(turn) = turn {
            self.turns.push(turn);
        }
    }

    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// 되돌린다. 되돌렸으면 `true`.
    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo.pop() else {
            return false;
        };
        let now = std::mem::replace(&mut self.spec, prev);
        self.redo.push(now);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        let now = std::mem::replace(&mut self.spec, next);
        self.undo.push(now);
        true
    }

    /// 게임과 기록을 쓴다 — 임시 파일에 쓰고 이름을 바꾼다(쓰다 끊겨도 옛 파일이 남게).
    ///
    /// # Errors
    /// 쓸 수 없으면.
    pub fn save(&self) -> Result<(), String> {
        write_atomic(&self.dir.join(GAME_FILE), &self.spec.to_json())?;
        let mut turns = serde_json::to_string_pretty(&self.turns).map_err(|e| e.to_string())?;
        turns.push('\n');
        write_atomic(&self.dir.join(PROMPTS_FILE), &turns)
    }
}

pub fn write_atomic(path: &Path, text: &str) -> Result<(), String> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
}

fn not_a_project(dir: &Path) -> String {
    format!(
        "{} 은(는) 프로젝트 폴더가 아닙니다 ({MARKER} 가 없음)",
        dir.display()
    )
}

/// 이 폴더가 프로젝트인가.
#[must_use]
pub fn is_project(dir: &Path) -> bool {
    dir.join(MARKER).is_file()
}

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

/// 시작할 때 열 프로젝트 — 인자 → 환경변수 → 작업 디렉터리. `None` 이면 프로젝트 브라우저.
///
/// # Errors
/// 지정했는데 프로젝트가 아니면 (엉뚱한 폴더를 조용히 브라우저로 넘기지 않는다).
pub fn from_launch() -> Result<Option<PathBuf>, String> {
    let given = project_arg(std::env::args().skip(1))
        .or_else(|| std::env::var_os(ENV_PROJECT).map(PathBuf::from));
    match given {
        Some(dir) if is_project(&dir) => Ok(Some(dir)),
        Some(dir) => Err(not_a_project(&dir)),
        None => Ok(Path::new(".").canonicalize().ok().filter(|d| is_project(d))),
    }
}

/// 프로젝트에 들어간다 — 절대 경로로 바꾸고 최근 목록 맨 앞에 둔다.
///
/// # Errors
/// 폴더가 없거나 프로젝트가 아니면.
pub fn enter(dir: &Path) -> Result<PathBuf, String> {
    let dir = dir
        .canonicalize()
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    if !is_project(&dir) {
        return Err(not_a_project(&dir));
    }
    if let Err(e) = remember(&dir) {
        eprintln!("최근 프로젝트 목록을 쓰지 못함 — {e}");
    }
    Ok(dir)
}

/// 프로젝트 이름 — 표지의 `name`, 없으면 폴더 이름.
#[must_use]
pub fn name_of(dir: &Path) -> String {
    std::fs::read_to_string(dir.join(MARKER))
        .ok()
        .and_then(|t| serde_json::from_str::<Marker>(&t).ok())
        .map(|m| m.name)
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| {
            dir.file_name().map_or_else(
                || dir.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            )
        })
}

/// 프로젝트를 바꾸려고 다시 띄운다 — `None` 이면 프로젝트 브라우저로. 성공하면 부른 쪽이 창을 닫는다.
///
/// # Errors
/// 실행 파일을 띄우지 못하면.
pub fn relaunch(dir: Option<&Path>) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("실행 파일 위치: {e}"))?;
    let mut cmd = std::process::Command::new(exe);
    cmd.env_remove(ENV_PROJECT);
    match dir {
        Some(dir) => {
            cmd.arg("--project").arg(dir);
        }
        None => {
            if let Some(home) = home_dir() {
                cmd.current_dir(home);
            }
        }
    }
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("다시 띄우지 못함 — {e}"))
}

/// 새 프로젝트 폴더 이름으로 쓸 수 있는가.
#[must_use]
pub fn folder_ok(folder: &str) -> bool {
    !folder.is_empty()
        && folder.trim() == folder
        && folder != "."
        && folder != ".."
        && !folder.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
}

/// `parent/folder` 에 새 프로젝트를 만든다 — 폴더가 있으면 **비어 있을 때만**.
///
/// # Errors
/// 이름이 잘못됐거나, 폴더가 비어 있지 않거나, 쓸 수 없으면.
pub fn create(parent: &Path, folder: &str, name: &str) -> Result<PathBuf, String> {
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
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let marker = Marker {
        name: name.to_owned(),
        version: 1,
    };
    let mut text = serde_json::to_string_pretty(&marker).map_err(|e| e.to_string())?;
    text.push('\n');
    write_atomic(&dir.join(MARKER), &text)?;
    write_atomic(&dir.join(GAME_FILE), &GameSpec::starter().to_json())?;
    write_atomic(&dir.join(PROMPTS_FILE), "[]\n")?;
    // 적 모델(.glb)을 두는 곳 — `EnemySpec::model` 이름 = 파일 이름
    let models = dir.join("assets").join("models");
    std::fs::create_dir_all(&models).map_err(|e| format!("{}: {e}", models.display()))?;
    dir.canonicalize()
        .map_err(|e| format!("{}: {e}", dir.display()))
}

/// 엔진에 딸린 샘플 — 연습장과 월드맵.
#[must_use]
pub fn samples() -> Vec<PathBuf> {
    sample().into_iter().chain(bundled("frontier")).collect()
}

/// 엔진에 딸린 샘플 프로젝트(`projects/sample`).
#[must_use]
pub fn sample() -> Option<PathBuf> {
    bundled("sample")
}

/// `projects/<이름>` — 실행 파일에서 위로 올라가며 찾고, 없으면 빌드한 저장소의 것.
fn bundled(name: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok();
    exe.iter()
        .flat_map(|p| p.ancestors())
        .chain(std::iter::once(
            Path::new(env!("CARGO_MANIFEST_DIR")).parent()?,
        ))
        .map(|p| p.join("projects").join(name))
        .find(|p| is_project(p))
}

/// 새 프로젝트를 만들 기본 위치.
#[must_use]
pub fn default_parent() -> PathBuf {
    home_dir().map_or_else(
        || PathBuf::from("."),
        |home| home.join("HyperTriggerProjects"),
    )
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// 사용자 설정 폴더.
pub fn config_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("HyperTrigger"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|d| d.is_absolute())
            .or_else(|| home_dir().map(|h| h.join(".config")))
            .map(|d| d.join("hypertrigger"))
    }
}

/// 최근에 연 프로젝트 — 최근 것부터.
#[must_use]
pub fn recent() -> Vec<PathBuf> {
    config_dir().map_or_else(Vec::new, |d| read_recent(&d.join(RECENT_FILE)))
}

fn read_recent(path: &Path) -> Vec<PathBuf> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<Vec<String>>(&t).ok())
        .unwrap_or_default()
        .into_iter()
        .map(PathBuf::from)
        .collect()
}

fn write_recent(file: &Path, list: &[PathBuf]) -> Result<(), String> {
    let strings: Vec<String> = list.iter().map(|p| p.display().to_string()).collect();
    let text = serde_json::to_string_pretty(&strings).map_err(|e| e.to_string())?;
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    }
    std::fs::write(file, text).map_err(|e| format!("{}: {e}", file.display()))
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
    write_recent(file, &list)
}

/// 최근 목록에서 뺀다 — 폴더는 건드리지 않는다.
///
/// # Errors
/// 목록 파일을 쓸 수 없으면.
pub fn forget(dir: &Path) -> Result<(), String> {
    let Some(config) = config_dir() else {
        return Ok(());
    };
    let file = config.join(RECENT_FILE);
    let mut list = read_recent(&file);
    list.retain(|p| p != dir);
    write_recent(&file, &list)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ht-project-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_project_flag_takes_both_spellings() {
        let args = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            project_arg(args(&["--project", "games/fps"])),
            Some(PathBuf::from("games/fps"))
        );
        assert_eq!(
            project_arg(args(&["--project=games/fps"])),
            Some(PathBuf::from("games/fps"))
        );
        assert_eq!(project_arg(args(&["games/fps"])), None);
    }

    #[test]
    fn a_new_project_opens_with_the_starter_game_and_saves_changes() {
        let parent = scratch("create");
        let dir = create(&parent, "arena", "내 \"첫\" 게임").unwrap();
        assert!(is_project(&dir));
        assert_eq!(name_of(&dir), "내 \"첫\" 게임");
        let (mut project, notes) = Project::open(&dir).unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(project.spec, GameSpec::starter());

        let mut changed = project.spec.clone();
        changed.title = String::from("바뀐 게임");
        project.replace(
            changed,
            Some(Turn {
                prompt: String::from("제목을 바꿔"),
                summary: String::from("바꿨다"),
            }),
        );
        project.save().unwrap();
        let (again, _) = Project::open(&dir).unwrap();
        assert_eq!(again.spec.title, "바뀐 게임");
        assert_eq!(again.turns.len(), 1);
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn undo_and_redo_walk_the_history() {
        let parent = scratch("undo");
        let dir = create(&parent, "u", "u").unwrap();
        let (mut p, _) = Project::open(&dir).unwrap();
        for title in ["a", "b"] {
            let mut s = p.spec.clone();
            s.title = title.to_owned();
            p.replace(s, None);
        }
        assert!(p.undo());
        assert_eq!(p.spec.title, "a");
        assert!(p.undo());
        assert_eq!(p.spec.title, "연습장");
        assert!(!p.undo());
        assert!(p.redo());
        assert_eq!(p.spec.title, "a");
        let mut s = p.spec.clone();
        s.title = String::from("c");
        p.replace(s, None);
        assert!(!p.can_redo(), "새로 바꾸면 다시 하기는 사라진다");
        let _ = std::fs::remove_dir_all(&parent);
    }

    /// 샘플 프로젝트를 시작 게임으로 만든다 — 이미 있으면 거절한다(고친 샘플을 덮지 않게).
    #[test]
    #[ignore = "projects/sample 을 새로 쓸 때만"]
    fn create_sample_project() {
        let parent = Path::new(env!("CARGO_MANIFEST_DIR")).join("../projects");
        create(&parent, "sample", "샘플 — 연습장").unwrap();
    }

    #[test]
    fn the_sample_project_opens() {
        let dir = sample().expect("projects/sample 이 저장소에 있다");
        let text = std::fs::read_to_string(dir.join(GAME_FILE)).unwrap();
        assert!(GameSpec::from_json(&text).is_ok());
    }

    #[test]
    fn create_refuses_a_folder_with_files() {
        let parent = scratch("refuse");
        std::fs::create_dir_all(parent.join("used")).unwrap();
        std::fs::write(parent.join("used/notes.txt"), "내 파일").unwrap();
        assert!(create(&parent, "used", "x").is_err());
        for bad in ["", " a", "a/b", "..", "c:"] {
            assert!(create(&parent, bad, "x").is_err(), "{bad:?}");
        }
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn a_broken_game_file_opens_as_the_starter_with_a_note() {
        let parent = scratch("broken");
        let dir = create(&parent, "b", "b").unwrap();
        std::fs::write(dir.join(GAME_FILE), "{ 깨짐").unwrap();
        let (p, notes) = Project::open(&dir).unwrap();
        assert_eq!(p.spec, GameSpec::starter());
        assert_eq!(notes.len(), 1);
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
        let _ = std::fs::remove_dir_all(&dir);
    }
}
