//! 월드 진행 — 정리한 거점과 길잡이의 저장, 지역 이벤트 표, 전체 지도.
//!
//! | | |
//! |---|---|
//! | 거점 | 정리하면 저장된다. 다시 차는 시간은 다른 맵에 있을 때도 흐르고, 게임을 끄면 멈춘다. 쓰러져도 남고, 쉬면 모두 되돌아온다(`World::rest`) |
//! | 이벤트 | `<프로젝트>/tables/events.json` → [`EventTable`]. 규칙은 `sim/incidents.rs` |
//! | 지도 | 지형을 위에서 본 그림([`draw`]) 위에 `app.rs` 가 나침반과 같은 표시를 얹는다. 누르면 길잡이가 선다 |

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use nexus_core::{Vec2, Vec3};
use nexus_ui::{Row, Value, ValueMap};
use serde::{Deserialize, Serialize};

use crate::level::{Level, WorldSet};
use crate::sim::World;
use crate::sim::incidents::{Incident, Plan};
use crate::sim::place::Mission;
use crate::spec::{GameSpec, Rarity};

const TABLE: &str = "tables/events.json";
/// 길잡이에 이만큼 가까이 가면 지운다 (m).
const ARRIVED: f32 = 8.0;

/// 저장되는 것.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Progress {
    /// 맵 → 정리한 거점 → 다시 차기까지 남은 시간 (초). 다시 차지 않는 거점은 음수.
    cleared: BTreeMap<String, BTreeMap<String, f32>>,
    /// 한 번이라도 정리한 거점.
    known: BTreeMap<String, BTreeSet<String>>,
    /// 해방한 맵 — 조건을 나중에 바꿔도 그대로 남는다.
    freed: BTreeSet<String>,
    /// 한 번이라도 클리어한 던전.
    conquered: BTreeSet<String>,
    /// 맵 → 지도에 찍은 자리.
    way: BTreeMap<String, [f32; 2]>,
}

impl Progress {
    #[must_use]
    pub fn is_cleared(&self, map: &str, camp: &str) -> bool {
        self.cleared.get(map).is_some_and(|c| c.contains_key(camp))
    }

    #[must_use]
    pub fn beaten(&self, map: &str, camp: &str) -> bool {
        self.known.get(map).is_some_and(|c| c.contains(camp))
    }

    #[must_use]
    pub fn is_free(&self, map: &str) -> bool {
        self.freed.contains(map)
    }

    #[must_use]
    pub fn conquered(&self, dungeon: &str) -> bool {
        self.conquered.contains(dungeon)
    }

    /// 던전을 클리어했다.
    pub fn conquer(&mut self, dungeon: String) {
        self.conquered.insert(dungeon);
    }

    /// 이 맵을 처음부터 다시 — 던전에 새로 들어갈 때.
    pub fn start_over(&mut self, map: &str) {
        self.cleared.remove(map);
    }

    /// 해방한 맵의 수.
    #[must_use]
    pub fn freed_count(&self) -> usize {
        self.freed.len()
    }

    /// 조건이 찬 맵을 해방하고, 갈 수 있는 곳을 다시 정한다. 새로 해방한 맵 id 들을 돌려준다.
    pub fn liberate(&mut self, missions: &mut [Mission]) -> Vec<String> {
        let mut new = Vec::new();
        for m in missions.iter() {
            let asked = !m.free_when.is_empty() || !m.dungeons.is_empty();
            let done = asked
                && m.free_when.iter().all(|c| self.beaten(&m.map, c))
                && m.dungeons.iter().all(|(id, _)| self.conquered(id));
            if done && self.freed.insert(m.map.clone()) {
                new.push(m.map.clone());
            }
        }
        for m in missions {
            m.freed = self.is_free(&m.map);
            m.open = m.readable && m.needs.iter().all(|n| self.is_free(n));
        }
        new
    }

    #[must_use]
    pub fn way(&self, map: &str) -> Option<Vec2> {
        self.way.get(map).copied().map(Vec2::from)
    }

    /// 길잡이를 세운다 — 이미 그 둘레(`near` m)에 있으면 지운다.
    pub fn set_way(&mut self, map: &str, at: Vec2, near: f32) {
        if self.way(map).is_some_and(|w| w.distance(at) < near) {
            self.way.remove(map);
        } else {
            self.way.insert(map.to_owned(), at.to_array());
        }
    }

    /// 새로 세운 월드에 정리한 거점을 되살린다.
    pub fn restore(&self, map: &str, w: &mut World) {
        let Some(done) = self.cleared.get(map) else {
            return;
        };
        for c in 0..w.place.camps.len() {
            let camp = &w.place.camps[c];
            if let Some(left) = done.get(&camp.name) {
                let passed = camp.respawn - left.clamp(0.0, camp.respawn);
                w.clear_camp(c, passed);
            }
        }
    }

    /// 지금 맵의 거점을 받아 적는다. 저장할 일이 생겼으면 `true`.
    pub fn follow(&mut self, map: &str, w: &World) -> bool {
        let mut changed = false;
        for c in &w.place.camps {
            match c.cleared_at {
                Some(at) => {
                    let left = if c.respawn > 0.0 {
                        (c.respawn - (w.time - at)).max(0.0)
                    } else {
                        -1.0
                    };
                    let here = self.cleared.entry(map.to_owned()).or_default();
                    changed |= here.insert(c.name.clone(), left).is_none();
                    if !self.beaten(map, &c.name) {
                        let known = self.known.entry(map.to_owned()).or_default();
                        changed |= known.insert(c.name.clone());
                    }
                }
                None if self.is_cleared(map, &c.name) => {
                    self.cleared.get_mut(map).and_then(|m| m.remove(&c.name));
                    changed = true;
                }
                None => {}
            }
        }
        if let Some(way) = self.way(map)
            && way.distance(w.player.pos.truncate()) < ARRIVED
        {
            self.way.remove(map);
            changed = true;
        }
        changed
    }

    /// 다른 맵의 거점도 시간이 흐른다.
    pub fn pass(&mut self, here: &str, dt: f32) {
        for camps in self
            .cleared
            .iter_mut()
            .filter(|(m, _)| *m != here)
            .map(|m| m.1)
        {
            camps.retain(|_, left| {
                let forever = *left < 0.0;
                if !forever {
                    *left -= dt;
                }
                forever || *left > 0.0
            });
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct EventRow {
    id: String,
    name: String,
    text: String,
    /// 지키는 적 — `level.rs` 의 이름.
    squad: Vec<String>,
    #[serde(default)]
    leader: Option<String>,
    #[serde(default)]
    raise: u32,
    #[serde(default)]
    chest: bool,
    /// 자리를 알리는 모델의 이름.
    #[serde(default)]
    landmark: Option<String>,
    seconds: f32,
    #[serde(default)]
    weapons: u32,
    floor: Rarity,
    #[serde(default)]
    resources: BTreeMap<String, u32>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SiteRow {
    first: f32,
    every: (f32, f32),
    events: Vec<String>,
    /// 해방한 뒤에는 이것으로 바뀐다.
    #[serde(default)]
    freed: Option<Box<SiteRow>>,
}

/// 지역 이벤트 표.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventTable {
    #[serde(default, rename = "note")]
    _note: String,
    events: Vec<EventRow>,
    sites: BTreeMap<String, SiteRow>,
}

impl EventTable {
    /// 표를 읽는다. 파일이 없으면 `None`.
    ///
    /// # Errors
    /// 읽지 못하거나 앞뒤가 맞지 않으면.
    pub fn load(project: &Path) -> Result<Option<Self>, String> {
        let path = project.join(TABLE);
        if !path.is_file() {
            return Ok(None);
        }
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{TABLE}: {e}"))?;
        let table: Self = serde_json::from_str(&text).map_err(|e| format!("{TABLE}: {e}"))?;
        table.check().map_err(|e| format!("{TABLE}: {e}"))?;
        Ok(Some(table))
    }

    fn check(&self) -> Result<(), String> {
        for e in &self.events {
            if e.squad.is_empty() || !(e.seconds.is_finite() && e.seconds > 0.0) {
                return Err(format!("{} — 적과 시간을 적어야 한다", e.name));
            }
        }
        let after = (self.sites.iter()).filter_map(|(map, s)| Some((map, s.freed.as_deref()?)));
        for (map, s) in self.sites.iter().chain(after) {
            if !(s.first >= 0.0 && s.every.0 >= 1.0 && s.every.1 >= s.every.0) {
                return Err(format!("{map} — 시간이 맞지 않는다"));
            }
            if let Some(id) = s.events.iter().find(|id| self.event(id).is_none()) {
                return Err(format!("{map} — 없는 이벤트 {id}"));
            }
        }
        Ok(())
    }

    fn event(&self, id: &str) -> Option<&EventRow> {
        self.events.iter().find(|e| e.id == id)
    }

    /// 그 맵에서 일어날 일 — 해방한 뒤의 것이 따로 없으면 앞의 것이 이어진다.
    #[must_use]
    pub fn plan(&self, map: &str, freed: bool, base: &GameSpec) -> Option<Plan> {
        let s = self.sites.get(map)?;
        let s = s.freed.as_deref().filter(|_| freed).unwrap_or(s);
        let one = |e: &EventRow| Incident {
            name: e.name.clone(),
            text: e.text.clone(),
            squad: e.squad.iter().map(|k| WorldSet::raider(k, base)).collect(),
            leader: e.leader.clone(),
            raise: e.raise,
            chest: e.chest,
            landmark: e.landmark.clone(),
            seconds: e.seconds,
            weapons: e.weapons,
            floor: e.floor,
            resources: e.resources.iter().map(|(k, n)| (k.clone(), *n)).collect(),
        };
        Some(Plan {
            first: s.first,
            every: s.every,
            events: s
                .events
                .iter()
                .filter_map(|id| self.event(id))
                .map(one)
                .collect(),
        })
    }
}

/// 맵 목록의 해방·잠금 조건이 가리키는 거점과 맵이 있는지 — 없으면 영영 열리지 않는다.
#[must_use]
pub fn check(missions: &[Mission]) -> Vec<String> {
    let mut out = Vec::new();
    for m in missions.iter().filter(|m| m.readable) {
        for c in &m.free_when {
            if !m.camps.iter().any(|x| x.name == *c) {
                out.push(format!("{} — 해방 조건의 거점 '{c}' 이 없습니다", m.name));
            }
        }
        for n in &m.needs {
            let can = |x: &Mission| x.map == *n && x.map != m.map && !x.free_when.is_empty();
            if !missions.iter().any(can) {
                out.push(format!("{} — 먼저 해방할 맵 '{n}' 이 없습니다", m.name));
            }
        }
    }
    out
}

/// 지도 화면의 값.
pub fn fill_map(m: &mut ValueMap, w: &World, own: Option<(&Progress, &str)>, name: &str) {
    let text = |v: &str| Value::Text(v.to_owned());
    let camps = &w.place.camps;
    let done = camps.iter().filter(|c| c.cleared_at.is_some()).count();
    m.set("map_name", text(name));
    m.set(
        "map_done",
        Value::Text(format!("제압한 거점 {done} / {}", camps.len())),
    );
    let mut order: Vec<usize> = (0..camps.len()).collect();
    order.sort_by_key(|i| camps[*i].level);
    let rows = order.into_iter().map(|i| {
        let c = &camps[i];
        let members = w.enemies.get(c.members.clone()).unwrap_or(&[]);
        let state = match c.cleared_at {
            Some(at) if c.respawn > 0.0 => {
                let left = (c.respawn - (w.time - at)).max(0.0);
                if left < 1.0 {
                    String::from("곧 다시 참")
                } else {
                    format!("제압 · {}분", (left / 60.0).ceil())
                }
            }
            Some(_) => String::from("제압"),
            None => format!("Lv {}", c.level),
        };
        let row: Row = [
            ("name", text(&c.name)),
            ("level", Value::Text(state)),
            (
                "boss",
                Value::Bool(members.iter().any(crate::sim::Enemy::boss)),
            ),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect();
        row
    });
    m.set_list("map_camps", rows.collect());
    let live = w.incident.as_ref();
    m.set("map_event_on", Value::Bool(live.is_some()));
    m.set("map_event", text(live.map_or("", |l| &l.what.name)));
    m.set("map_event_text", text(live.map_or("", |l| &l.what.text)));
    let left = live.map_or(String::new(), |l| match w.incident_guards() {
        0 => String::from("열 수 있다"),
        n => format!("남은 적 {n} · {}분 안에", (l.left / 60.0).ceil()),
    });
    m.set("map_event_left", Value::Text(left));
    let way = own.and_then(|(p, map)| p.way(map));
    let note = match way {
        Some(at) => {
            let d = at.distance(w.player.pos.truncate());
            format!("길잡이까지 {d:.0}m · 다시 누르면 지웁니다")
        }
        None => String::from("지도를 누르면 길잡이를 세웁니다"),
    };
    m.set("map_way", Value::Text(note));
}

/// 지도 화면에 나올 수 있는 글자.
pub const LETTERS: &str = "제압한거점곧다시참분남은적안에열수있길잡이까지누르면지웁니를세지역이벤트놓쳤완료동북서쪽제기 해방 지도 [M] / · — Lv 0123456789m";

/// 맵의 땅 자리 → 지도에서의 자리 (0..1, 왼쪽 위가 북서).
#[must_use]
pub fn on_map(half: Vec2, at: Vec2) -> Vec2 {
    Vec2::new(at.x / half.x, -at.y / half.y) * 0.5 + Vec2::splat(0.5)
}

/// [`on_map`] 의 거꾸로.
#[must_use]
pub fn from_map(half: Vec2, uv: Vec2) -> Vec2 {
    let c = (uv - Vec2::splat(0.5)) * 2.0;
    Vec2::new(c.x * half.x, -c.y * half.y)
}

/// 위에서 본 땅 — `(한 변의 점 수, RGBA)`. 북쪽이 위.
#[must_use]
pub fn draw(level: &Level, w: &World) -> Option<(usize, Vec<u8>)> {
    const SIDE: usize = 512;
    let half = w.place.half?;
    let terrain = w.place.terrain.as_ref();
    let mut out = vec![0u8; SIDE * SIDE * 4];
    let light = Vec3::new(-0.5, 0.55, 0.68).normalize();
    let tone = |lin: f32| (lin.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8;
    for (i, px) in out.chunks_exact_mut(4).enumerate() {
        let uv = Vec2::new((i % SIDE) as f32 + 0.5, (i / SIDE) as f32 + 0.5) / SIDE as f32;
        let at = from_map(half, uv);
        let mut color = [0.1, 0.1, 0.12];
        if let (Some(t), Some(spec)) = (terrain, &level.terrain) {
            let gx = ((at.x + half.x) / t.cell).round().max(0.0) as u32;
            let gy = ((half.y - at.y) / t.cell).round().max(0.0) as u32;
            let [r, g, b, _] = t.vertex_linear_albedo(gx, gy, spec);
            let n = t.normal_at(at.x, at.y).unwrap_or(Vec3::Z);
            // 비탈이 도드라지게 기울기를 키운다
            let n = Vec3::new(n.x * 1.6, n.y * 1.6, n.z).normalize();
            let shade = 0.25 + 0.75 * n.dot(light).max(0.0);
            let high = t.height_at(at.x, at.y).unwrap_or(0.0);
            // 여덟 미터마다 옅은 등고선
            let line = if (high / 8.0).fract().abs() < 0.035 {
                0.8
            } else {
                1.0
            };
            color = [r, g, b].map(|c| c * shade * line * 0.8);
        }
        px.copy_from_slice(&[tone(color[0]), tone(color[1]), tone(color[2]), 255]);
    }
    // 건물 — 위에서 본 상자, 높은 것이 위에
    let mut order: Vec<usize> = (0..w.block_colors.len()).collect();
    order.sort_by(|a, b| w.blocks[*a].max.z.total_cmp(&w.blocks[*b].max.z));
    for i in order {
        let b = &w.blocks[i];
        let a = on_map(half, Vec2::new(b.min.x, b.max.y)) * SIDE as f32;
        let z = on_map(half, Vec2::new(b.max.x, b.min.y)) * SIDE as f32;
        let (x0, y0) = (a.x.max(0.0) as usize, a.y.max(0.0) as usize);
        let (x1, y1) = (z.x.ceil() as usize, z.y.ceil() as usize);
        let c = w.block_colors[i].map(|c| (c * 0.55 + 0.32).clamp(0.0, 1.0));
        for y in y0..y1.min(SIDE) {
            for x in x0..x1.min(SIDE) {
                let edge = x == x0 || y == y0 || x + 1 == x1 || y + 1 == y1;
                let k = if edge { 0.45 } else { 1.0 };
                let at = (y * SIDE + x) * 4;
                for n in 0..3 {
                    out[at + n] = (c[n] * k * 255.0) as u8;
                }
            }
        }
    }
    Some((SIDE, out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::place::MissionCamp;

    fn mission(map: &str, free_when: &[&str], needs: &[&str]) -> Mission {
        let own = |v: &[&str]| v.iter().map(|s| String::from(*s)).collect::<Vec<_>>();
        Mission {
            map: map.to_owned(),
            name: map.to_owned(),
            detail: String::new(),
            about: String::new(),
            levels: (1, 1),
            camps: vec![MissionCamp {
                name: String::from("요새"),
                level: 1,
                boss: true,
            }],
            art: String::new(),
            free_when: own(free_when),
            dungeons: Vec::new(),
            needs: own(needs),
            readable: true,
            freed: false,
            open: true,
        }
    }

    /// 마지막 대륙은 나머지를 모두 해방해야 열리고, 해방은 조건이 바뀌어도 남는다.
    #[test]
    fn the_last_region_opens_when_the_others_are_free() {
        let mut p = Progress::default();
        let mut all = vec![
            mission("a", &["요새"], &[]),
            mission("b", &["요새"], &[]),
            mission("core", &["요새"], &["a", "b"]),
        ];
        assert!(check(&all).is_empty());
        assert!(p.liberate(&mut all).is_empty());
        assert_eq!([all[0].open, all[1].open, all[2].open], [true, true, false]);
        let beat = |p: &mut Progress, map: &str| {
            let camps = p.known.entry(map.to_owned()).or_default();
            camps.insert(String::from("요새"));
        };
        beat(&mut p, "a");
        assert_eq!(p.liberate(&mut all), ["a"]);
        assert!(all[0].freed && !all[2].open);
        beat(&mut p, "b");
        assert_eq!(p.liberate(&mut all), ["b"]);
        assert!(
            all[2].open && p.liberate(&mut all).is_empty(),
            "한 번만 알린다"
        );
        all[0].free_when = vec![String::from("던전")];
        p.liberate(&mut all);
        assert!(all[0].freed && all[2].open);
        assert_eq!(check(&all).len(), 1);
        all[2].needs.push(String::from("없는 맵"));
        assert_eq!(check(&all).len(), 2);
    }

    #[test]
    fn map_places_go_both_ways_with_north_up() {
        let half = Vec2::new(100.0, 50.0);
        assert_eq!(on_map(half, Vec2::new(-100.0, 50.0)), Vec2::ZERO);
        let at = Vec2::new(30.0, -20.0);
        assert!(from_map(half, on_map(half, at)).distance(at) < 1e-3);
    }

    #[test]
    fn time_passes_in_other_maps_only_and_the_marker_toggles() {
        let mut p = Progress::default();
        let camps = [(String::from("a"), 10.0), (String::from("b"), -1.0)];
        p.cleared
            .insert(String::from("m"), camps.into_iter().collect());
        p.pass("m", 60.0);
        assert!(p.is_cleared("m", "a"));
        p.pass("lobby", 6.0);
        assert!(p.is_cleared("m", "a"));
        p.pass("lobby", 6.0);
        assert!(!p.is_cleared("m", "a") && p.is_cleared("m", "b"));
        p.set_way("m", Vec2::new(5.0, 5.0), 3.0);
        assert!(p.way("m").is_some());
        p.set_way("m", Vec2::new(6.0, 5.0), 3.0);
        assert!(p.way("m").is_none());
    }
}
