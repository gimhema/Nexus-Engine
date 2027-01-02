//! 불러오기 화면 — 지금 저장과, 새 게임을 시작하며 따로 보관한 저장(`loot::set_aside`)의 목록.
//!
//! 저장을 고르면 지금 것과 **자리를 바꾼다**(`loot::bring_back`) — 지우는 저장은 없다.
//! 목록을 볼 때는 파일을 읽기만 한다. 읽을 수 없는 것도 보이지만 고를 수 없다.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use nexus_ui::{Row, Value, ValueMap};

use crate::difficulty::Difficulties;
use crate::loot::Arsenal;

/// 한 쪽의 줄 수.
const PAGE: usize = 6;
/// 값으로 들어오는 글자.
pub const LETTERS: &str = "0123456789/·, 레벨해방한대륙곳방금분시간일전저장읽을수없는파일지하던게임없음따로보관된으이어서작";

/// 저장 하나.
#[derive(Clone, Debug)]
pub struct Save {
    pub path: PathBuf,
    /// 지금 하던 게임.
    pub now: bool,
    at: Option<SystemTime>,
    /// 읽지 못하면 `None`.
    what: Option<Summary>,
}

#[derive(Clone, Debug)]
struct Summary {
    level: u32,
    difficulty: String,
    weapons: Vec<String>,
    freed: usize,
}

impl Save {
    fn read(path: PathBuf, now: bool) -> Self {
        let at = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        let what = Arsenal::peek(&path).ok().map(|a| Summary {
            level: a.rank.level,
            weapons: a.equipped.iter().map(|i| i.base.clone()).collect(),
            freed: a.progress.freed_count(),
            difficulty: a.difficulty,
        });
        Self {
            path,
            now,
            at,
            what,
        }
    }

    #[must_use]
    pub fn readable(&self) -> bool {
        self.what.is_some()
    }
}

/// 저장들 — 지금 하던 것이 맨 앞, 나머지는 마지막으로 한 차례.
#[must_use]
pub fn list(current: &Path) -> Vec<Save> {
    let mut old: Vec<Save> = (crate::loot::shelved(current).into_iter())
        .map(|p| Save::read(p, false))
        .collect();
    old.sort_by_key(|s| std::cmp::Reverse(s.at));
    if current.is_file() {
        old.insert(0, Save::read(current.to_owned(), true));
    }
    old
}

/// 얼마나 지났나.
fn ago(past: Duration) -> String {
    let m = past.as_secs() / 60;
    match m {
        0 => String::from("방금 저장"),
        1..60 => format!("{m}분 전 저장"),
        60..1440 => format!("{}시간 전 저장", m / 60),
        _ => format!("{}일 전 저장", m / 1440),
    }
}

/// 화면에서 고른 것.
#[derive(Clone, Debug, Default)]
pub struct View {
    list: Vec<Save>,
    picked: Option<usize>,
    page: usize,
}

impl View {
    #[must_use]
    pub fn new(list: Vec<Save>) -> Self {
        let picked = list.iter().position(Save::readable);
        Self {
            list,
            picked,
            page: 0,
        }
    }

    /// 시험용 — 읽을 수 없는 저장 한 줄.
    #[cfg(test)]
    pub fn for_test() -> Self {
        Self::new(vec![Save::read(PathBuf::from("없음.json"), false)])
    }

    /// `i` 는 화면에 보이는 줄 (0 부터). 고를 수 없으면 `false`.
    pub fn pick(&mut self, i: usize) -> bool {
        let at = self.page * PAGE + i;
        let ok = i < PAGE && self.list.get(at).is_some_and(Save::readable);
        if ok {
            self.picked = Some(at);
        }
        ok
    }

    pub fn turn(&mut self, by: i64) {
        let last = self.list.len().div_ceil(PAGE).max(1) as i64 - 1;
        self.page = (self.page as i64 + by).clamp(0, last) as usize;
    }

    #[must_use]
    pub fn picked(&self) -> Option<&Save> {
        self.list.get(self.picked?)
    }

    pub fn fill(&self, m: &mut ValueMap, levels: &Difficulties) {
        let now = SystemTime::now();
        let text = |s: &str| Value::Text(s.to_owned());
        let rows = self.list.iter().enumerate().skip(self.page * PAGE);
        let rows = rows.take(PAGE).map(|(i, s)| {
            let (name, line) = match &s.what {
                Some(w) => {
                    let mut name = format!("레벨 {}", w.level);
                    if let Some(l) = levels.of(&w.difficulty) {
                        name = format!("{name} · {}", l.name);
                    }
                    let mut line = w.weapons.join(", ");
                    if w.freed > 0 {
                        line = format!("해방한 대륙 {}곳 · {line}", w.freed);
                    }
                    (name, line)
                }
                None => (
                    String::from("읽을 수 없는 저장"),
                    (s.path.file_name()).map_or_else(String::new, |n| n.to_string_lossy().into()),
                ),
            };
            let when = (s.at).map(|at| ago(now.duration_since(at).unwrap_or_default()));
            let fields = [
                ("slot", Value::Int((i % PAGE) as i64 + 1)),
                ("name", Value::Text(name)),
                ("text", Value::Text(line)),
                ("when", text(when.as_deref().unwrap_or(""))),
                ("now", Value::Bool(s.now)),
                ("selected", Value::Bool(self.picked == Some(i))),
                ("broken", Value::Bool(!s.readable())),
            ];
            Row::from(fields.map(|(k, v)| (k.to_owned(), v)))
        });
        m.set_list("saves", rows.collect());
        let pages = self.list.len().div_ceil(PAGE).max(1);
        m.set("saves_many", Value::Bool(pages > 1));
        m.set(
            "saves_page",
            Value::Text(format!("{} / {pages}", self.page + 1)),
        );
        m.set("save_ready", Value::Bool(self.picked().is_some()));
        // 보관된 것을 고르면 지금 것이 대신 보관된다
        let swaps = self.picked().is_some_and(|s| !s.now) && self.list.iter().any(|s| s.now);
        m.set("save_swaps", Value::Bool(swaps));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_since_the_save_reads_naturally() {
        let at = |s: u64| ago(Duration::from_secs(s));
        assert_eq!(at(30), "방금 저장");
        assert_eq!(at(59 * 60), "59분 전 저장");
        assert_eq!(at(3 * 3600), "3시간 전 저장");
        assert_eq!(at(50 * 3600), "2일 전 저장");
    }

    /// 읽을 수 없는 저장은 보이기만 하고, 들여다봐도 파일은 그대로다. 많으면 쪽을 넘긴다.
    #[test]
    fn broken_saves_are_listed_untouched_and_pages_turn() {
        let dir = std::env::temp_dir().join(format!("ht_saves_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("game-1234.json");
        assert!(list(&path).is_empty());
        let good = Arsenal::new(&crate::loot::tests::table());
        for n in 1..=7 {
            good.save(&dir.join(format!("game-1234.old{n}.json")))
                .unwrap();
        }
        std::fs::write(dir.join("game-1234.old12.json"), "깨짐").unwrap();
        // 다른 프로젝트와 다른 파일은 섞이지 않는다
        for other in [
            "game-9999.old1.json",
            "game-1234.oldx.json",
            "game-1234.bad",
        ] {
            std::fs::write(dir.join(other), "{}").unwrap();
        }
        let all = list(&path);
        assert_eq!(all.len(), 8);
        let broken: Vec<_> = all.iter().filter(|s| !s.readable()).collect();
        assert_eq!(broken.len(), 1);
        let text = std::fs::read_to_string(&broken[0].path).unwrap();
        assert_eq!(text, "깨짐");

        let bad = all.iter().position(|s| !s.readable()).unwrap();
        let mut v = View::new(all);
        v.page = bad / PAGE;
        assert!(!v.pick(bad % PAGE));
        v.page = 0;
        v.turn(-1);
        assert_eq!(v.page, 0);
        v.turn(1);
        v.turn(1);
        assert_eq!(v.page, 1);
        assert!(!v.pick(2), "빈 줄");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
