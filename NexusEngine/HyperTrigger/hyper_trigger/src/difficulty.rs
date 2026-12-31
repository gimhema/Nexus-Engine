//! 난이도 — 새 게임에서 고르고 저장에 남는다 ([`crate::loot::Arsenal::difficulty`]).
//!
//! | | |
//! |---|---|
//! | 표 | `<프로젝트>/tables/difficulty.json`. 없으면 고를 것이 없는 게임이다 |
//! | 곱하는 곳 | [`crate::sim::World::set_challenge`] — 적의 체력·피해, 무기가 떨어질 확률 |
//! | 바뀌지 않는 것 | 적의 급(보스·센 적), 경험치, 보스와 이벤트의 확정 보상 |

use crate::sim::rank::Challenge;
use nexus_ui::{Value, ValueMap};
use serde::Deserialize;
use std::path::Path;

const TABLE: &str = "tables/difficulty.json";
/// 새 게임 화면에 있는 단추 수.
const SHOWN: usize = 3;
/// 배율로 쓸 수 있는 범위.
const RANGE: std::ops::RangeInclusive<f32> = 0.1..=10.0;

#[derive(Clone, Debug, Deserialize)]
pub struct Level {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub text: String,
    #[serde(flatten)]
    pub by: Challenge,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Difficulties {
    /// 처음 골라져 있는 것 — 저장에 적힌 것이 없거나 표에서 사라졌을 때도 이것이다.
    default: String,
    pub levels: Vec<Level>,
}

impl Difficulties {
    /// # Errors
    /// 파일이 있는데 읽을 수 없거나 값이 말이 안 되면.
    pub fn load(project: &Path) -> Result<Self, String> {
        let path = project.join(TABLE);
        if !path.is_file() {
            return Ok(Self::default());
        }
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{TABLE}: {e}"))?;
        let table: Self = serde_json::from_str(&text).map_err(|e| format!("{TABLE}: {e}"))?;
        table.check().map_err(|e| format!("{TABLE}: {e}"))?;
        Ok(table)
    }

    fn check(&self) -> Result<(), String> {
        if self.levels.is_empty() || self.levels.len() > SHOWN {
            return Err(format!("난이도는 1~{SHOWN}개"));
        }
        for (i, l) in self.levels.iter().enumerate() {
            if self.levels[..i].iter().any(|o| o.id == l.id) {
                return Err(format!("{} — 같은 id 가 둘", l.name));
            }
            if [l.by.health, l.by.damage, l.by.drop]
                .iter()
                .any(|v| !RANGE.contains(v))
            {
                return Err(format!("{} — 배율은 0.1~10", l.name));
            }
        }
        if !self.levels.iter().any(|l| l.id == self.default) {
            return Err(format!("default '{}' 가 목록에 없음", self.default));
        }
        Ok(())
    }

    /// 처음 골라져 있는 것의 번호.
    #[must_use]
    pub fn first(&self) -> usize {
        let at = self.levels.iter().position(|l| l.id == self.default);
        at.unwrap_or(0)
    }

    /// 저장에 적힌 난이도. 표가 없는 게임이면 `None`.
    #[must_use]
    pub fn of(&self, id: &str) -> Option<&Level> {
        let named = self.levels.iter().find(|l| l.id == id);
        named.or_else(|| self.levels.get(self.first()))
    }

    /// 화면 값 — `picked` 는 새 게임에서 고른 번호, `now` 는 지금 저장의 난이도.
    pub fn fill(&self, m: &mut ValueMap, picked: usize, now: &str) {
        for i in 0..SHOWN {
            let level = self.levels.get(i);
            let name = level.map_or_else(String::new, |l| l.name.clone());
            m.set(format!("difficulty_{}", i + 1).as_str(), Value::Text(name));
            let has = format!("difficulty_has_{}", i + 1);
            m.set(has.as_str(), Value::Bool(level.is_some()));
            let on = format!("difficulty_on_{}", i + 1);
            m.set(on.as_str(), Value::Bool(level.is_some() && i == picked));
        }
        let text = self.levels.get(picked).map_or_else(String::new, |l| {
            let Challenge {
                health,
                damage,
                drop,
            } = l.by;
            format!(
                "{} — 적 체력 {health}배 · 적 피해 {damage}배 · 무기 드랍 {drop}배",
                l.text
            )
        });
        m.set("difficulty_text", Value::Text(text));
        let now = self.of(now).map_or_else(String::new, |l| l.name.clone());
        m.set("difficulty_on", Value::Bool(!now.is_empty()));
        m.set("difficulty_now", Value::Text(now));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> Difficulties {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../projects/frontier");
        Difficulties::load(&dir).unwrap()
    }

    #[test]
    fn the_frontier_has_the_three_agreed_levels() {
        let t = table();
        let rows: Vec<_> = t
            .levels
            .iter()
            .map(|l| (l.name.as_str(), l.by.health, l.by.damage, l.by.drop))
            .collect();
        assert_eq!(
            rows,
            [
                ("쉬움", 0.75, 0.6, 1.0),
                ("보통", 1.0, 1.0, 1.0),
                ("어려움", 1.4, 1.5, 1.25)
            ]
        );
        // 예전 저장과 사라진 난이도는 보통
        for id in ["", "gone"] {
            assert_eq!(t.of(id).unwrap().id, "normal");
        }
        assert!(Difficulties::default().of("hard").is_none());
    }

    #[test]
    fn broken_tables_are_refused() {
        let mut t = table();
        t.levels[0].by.health = 0.0;
        assert!(t.check().is_err());
        let mut t = table();
        t.levels[1].id = String::from("easy");
        assert!(t.check().is_err());
        let mut t = table();
        t.default = String::from("gone");
        assert!(t.check().is_err());
    }
}
