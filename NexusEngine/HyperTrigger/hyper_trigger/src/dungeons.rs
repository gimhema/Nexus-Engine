//! 던전 표 — `<프로젝트>/tables/dungeons.json`. 규칙은 `sim/dungeon.rs`, 저장은 `progress.rs`.
//!
//! 던전 하나 = 월드맵 도구로 만든 맵 하나 + 이 표의 한 줄. 표가 비었거나 없으면 던전이 없는 게임이다.
//! **대륙마다의 던전은 사용자가 정한다 — 먼저 채우지 말 것.**
//!
//! ```json
//! { "id": "mine", "name": "이름", "map": "던전 맵 id", "of": "대륙 맵 id", "main": true,
//!   "opens_when": ["대륙의 거점"],
//!   "gate": { "pos": [10, 20], "yaw_deg": 90 },
//!   "stages": [
//!     { "camp": "던전 맵의 거점", "door": { "center": [0, 30, 2], "size": [6, 0.5, 4] } },
//!     { "camp": "마지막 거점" } ],
//!   "first": { "weapons": 3, "floor": "epic", "resources": { "core": 5 } },
//!   "again": { "weapons": 1, "floor": "rare" } }
//! ```
//!
//! | 이름 | 뜻 |
//! |---|---|
//! | `main` | 그 대륙의 해방 조건에 든다 (맵 목록의 `free_when` 과 함께 모두 차야 한다) |
//! | `opens_when` | 한 번씩 제압해야 입구가 열리는 대륙의 거점들. 없으면 처음부터 열려 있다 |
//! | `gate` | 대륙에서 입구가 서는 자리와 나왔을 때 보는 방향 |
//! | `stages` | 차례로 제압할 던전 맵의 거점. `door` 는 그 거점을 제압하면 사라지는 벽 |
//! | `first` · `again` | 처음 클리어한 보상과 그 뒤의 보상. 없으면 주지 않는다 |
//!
//! 음악과 이름은 다른 맵처럼 `worlds/world.json` 에 적는다. 던전 맵은 출격 화면에 나오지 않는다.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use nexus_core::{Vec2, Vec3};
use serde::Deserialize;

use crate::progress::Progress;
use crate::sim::Aabb;
use crate::sim::dungeon::{Gate, Plan, Reward, Stage};
use crate::sim::place::{Mission, Place};
use crate::spec::Rarity;

const TABLE: &str = "tables/dungeons.json";
/// 화면에 나오는 글자.
pub const LETTERS: &str = "들어가기잠겨있다먼저제압던전에서나는문클리어으로돌아간길이열렸처음을";

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GateRow {
    pos: [f32; 2],
    #[serde(default)]
    yaw_deg: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DoorRow {
    center: [f32; 3],
    size: [f32; 3],
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct StageRow {
    camp: String,
    #[serde(default)]
    door: Option<DoorRow>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RewardRow {
    #[serde(default)]
    weapons: u32,
    #[serde(default)]
    floor: Rarity,
    #[serde(default)]
    resources: BTreeMap<String, u32>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dungeon {
    pub id: String,
    pub name: String,
    pub map: String,
    /// 입구가 있는 대륙의 맵.
    pub of: String,
    #[serde(default)]
    main: bool,
    #[serde(default)]
    opens_when: Vec<String>,
    gate: GateRow,
    stages: Vec<StageRow>,
    #[serde(default)]
    first: RewardRow,
    #[serde(default)]
    again: RewardRow,
}

impl Dungeon {
    /// 입구의 자리와 나왔을 때 보는 방향 (라디안).
    #[must_use]
    pub fn gate(&self) -> (Vec2, f32) {
        (Vec2::from(self.gate.pos), self.gate.yaw_deg.to_radians())
    }

    /// 아직 제압하지 않아 입구를 막고 있는 거점들.
    fn missing<'a>(&'a self, p: &'a Progress) -> impl Iterator<Item = &'a str> {
        let left = self.opens_when.iter().filter(|c| !p.beaten(&self.of, c));
        left.map(String::as_str)
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dungeons {
    #[serde(default, rename = "note")]
    _note: String,
    list: Vec<Dungeon>,
}

impl Dungeons {
    /// 표를 읽는다. 파일이 없으면 빈 표.
    ///
    /// # Errors
    /// 읽지 못하거나 앞뒤가 맞지 않으면.
    pub fn load(project: &Path) -> Result<Self, String> {
        match std::fs::read_to_string(project.join(TABLE)) {
            Ok(text) => Self::read(&text).map_err(|e| format!("{TABLE}: {e}")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("{TABLE}: {e}")),
        }
    }

    fn read(text: &str) -> Result<Self, String> {
        let t: Self = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let (mut ids, mut maps) = (BTreeSet::new(), BTreeSet::new());
        for d in &t.list {
            if !ids.insert(&d.id) || !maps.insert(&d.map) {
                return Err(format!("{} — id 나 맵이 다른 던전과 겹친다", d.name));
            }
            if d.stages.is_empty() {
                return Err(format!("{} — stages 가 비었다", d.name));
            }
            let camps: BTreeSet<_> = d.stages.iter().map(|s| &s.camp).collect();
            if camps.len() < d.stages.len() {
                return Err(format!("{} — 같은 거점이 두 번 나온다", d.name));
            }
            let doors = d.stages.iter().filter_map(|s| s.door.as_ref());
            let flat = |r: &DoorRow| !r.size.iter().all(|v| v.is_finite() && *v > 0.0);
            if doors.clone().any(flat) {
                return Err(format!("{} — 문의 크기가 0 보다 커야 한다", d.name));
            }
        }
        if let Some(d) = t.list.iter().find(|d| maps.contains(&d.of)) {
            return Err(format!("{} — 던전 안에는 던전 입구를 둘 수 없다", d.name));
        }
        Ok(t)
    }

    /// 표가 가리키는 맵 · 거점 · 자원이 있는지. `missions` 는 던전 맵까지 든 전체 목록.
    #[must_use]
    pub fn check(&self, missions: &[Mission], known: impl Fn(&str) -> bool) -> Vec<String> {
        let mut out = Vec::new();
        for d in &self.list {
            let map = |id: &str| missions.iter().find(|m| m.map == id && m.readable);
            let mut look = |id: &str, camps: Vec<&String>| {
                let Some(m) = map(id) else {
                    out.push(format!("던전 {} — 맵 '{id}' 을 열 수 없습니다", d.name));
                    return;
                };
                for c in camps {
                    if !m.camps.iter().any(|x| x.name == *c) {
                        out.push(format!(
                            "던전 {} — '{}' 에 거점 '{c}' 이 없습니다",
                            d.name, m.name
                        ));
                    }
                }
            };
            look(&d.of, d.opens_when.iter().collect());
            look(&d.map, d.stages.iter().map(|s| &s.camp).collect());
            let paid = [&d.first, &d.again];
            let paid: BTreeSet<_> = paid.iter().flat_map(|r| r.resources.keys()).collect();
            for id in paid.into_iter().filter(|id| !known(id)) {
                out.push(format!("던전 {} — 없는 자원 '{id}'", d.name));
            }
        }
        out
    }

    /// 그 맵이 던전이면.
    #[must_use]
    pub fn on(&self, map: &str) -> Option<&Dungeon> {
        self.list.iter().find(|d| d.map == map)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.list.iter().map(|d| d.name.as_str())
    }

    #[must_use]
    pub fn get(&self, id: &str) -> Option<&Dungeon> {
        self.list.iter().find(|d| d.id == id)
    }

    /// 출격 목록에서 던전 맵을 빼고, 대륙마다 해방에 필요한 던전을 적는다.
    pub fn sort(&self, missions: &mut Vec<Mission>) {
        missions.retain(|m| self.on(&m.map).is_none());
        for m in missions {
            let mains = self.list.iter().filter(|d| d.main && d.of == m.map);
            m.dungeons = mains.map(|d| (d.id.clone(), d.name.clone())).collect();
        }
    }

    /// 대륙 `map` 에 서는 입구들.
    #[must_use]
    pub fn gates(&self, map: &str, p: &Progress) -> Vec<Gate> {
        let here = self.list.iter().filter(|d| d.of == map);
        let one = |d: &Dungeon| {
            let left: Vec<&str> = d.missing(p).collect();
            Gate {
                id: d.id.clone(),
                name: d.name.clone(),
                at: d.gate().0,
                shut: (!left.is_empty()).then(|| format!("먼저 제압 · {}", left.join(", "))),
                beaten: p.conquered(&d.id),
            }
        };
        here.map(one).collect()
    }

    /// 던전 맵 `map` 에서 할 일. 맵에 없는 거점은 건너뛴다 ([`Self::check`] 가 알린다).
    #[must_use]
    pub fn plan(&self, map: &str, place: &Place, p: &Progress) -> Option<Plan> {
        let d = self.on(map)?;
        let stage = |s: &StageRow| {
            Some(Stage {
                camp: place.camps.iter().position(|c| c.name == s.camp)?,
                door: (s.door.as_ref())
                    .map(|r| Aabb::from_center(Vec3::from(r.center), Vec3::from(r.size))),
            })
        };
        let pay = if p.conquered(&d.id) {
            &d.again
        } else {
            &d.first
        };
        Some(Plan {
            id: d.id.clone(),
            name: d.name.clone(),
            stages: d.stages.iter().filter_map(stage).collect(),
            reward: Reward {
                weapons: pay.weapons,
                floor: pay.floor,
                resources: pay.resources.iter().map(|(k, n)| (k.clone(), *n)).collect(),
            },
        })
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// 시험용 던전 — 황무지 맵의 거점을 빌린다. 실제 내용이 아니다.
    pub const SAMPLE: &str = r#"{ "list": [
        { "id": "test", "name": "시험 던전", "map": "deep", "of": "wasteland", "main": true,
          "opens_when": ["검문소"], "gate": { "pos": [0, -150], "yaw_deg": 90 },
          "stages": [
            { "camp": "검문소", "door": { "center": [0, -60, 2], "size": [8, 1, 6] } },
            { "camp": "폐공장" } ],
          "first": { "weapons": 2, "floor": "rare", "resources": { "core": 3 } },
          "again": { "weapons": 1 } } ] }"#;

    #[test]
    fn mistakes_in_the_table_are_told() {
        assert!(Dungeons::read(SAMPLE).is_ok());
        assert!(
            Dungeons::read(r#"{"list":[]}"#)
                .unwrap()
                .on("deep")
                .is_none()
        );
        for (from, to) in [
            (r#""of": "wasteland""#, r#""of": "deep""#),
            (r#""camp": "폐공장""#, r#""camp": "검문소""#),
            ("[8, 1, 6]", "[8, 0, 6]"),
            (r#""main": true"#, r#""mian": true"#),
        ] {
            let bad = SAMPLE.replace(from, to);
            assert_ne!(bad, SAMPLE);
            assert!(Dungeons::read(&bad).is_err(), "{to}");
        }
        let t = Dungeons::read(SAMPLE).unwrap();
        let told = t.check(&[], |_| false);
        assert_eq!(told.len(), 3, "{told:?}");
    }
}
