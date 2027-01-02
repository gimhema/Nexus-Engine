//! 바깥에서 쓰는 화면의 값 — 출격 화면, 나침반, 무기 옵션 발동 표시. 이름은 `FIELD_UI_REQUIREMENTS.md`.
//!
//! 나침반의 틀과 가운데 안내는 UI 화면이, 띠 위의 표시와 눈금은 `app.rs` 의 `draw_compass` 가 그린다.

use std::f32::consts::{PI, TAU};

use nexus_core::Vec3;
use nexus_ui::{Row, Value, ValueMap};

use crate::armory::Armory;
use crate::game_ui::{has_image, image};
use crate::loot::{Arsenal, LootTable};
use crate::nest::{PadKind, WARP, icon};
use crate::sim::World;
use crate::sim::gear::ProcState;
use crate::sim::helper::Duty;
use crate::sim::place::Mission;

/// 띠의 끝이 가리키는 방향 — 정면에서 이만큼 (라디안).
pub const REACH: f32 = 75.0 * PI / 180.0;
/// 정면에서 이 안에 든 표시만 가운데에 이름을 알린다.
const FOCUS: f32 = 7.0 * PI / 180.0;

/// 지역 이벤트와 길잡이의 표시 이름 — 그림이 없으면 `app.rs` 가 도형으로 그린다.
pub const EVENT: &str = "cmp_event";
pub const WAY: &str = "cmp_way";
/// 던전 입구와 나가는 문.
pub const DUNGEON: &str = "cmp_dungeon";

/// 나침반의 표시.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub picture: &'static str,
    pub name: String,
    pub pos: Vec3,
    /// 정면에서 오른쪽으로 벌어진 각 (라디안).
    pub turn: f32,
    pub distance: f32,
    /// 이미 정리한 거점.
    pub faded: bool,
    /// 공격받는 모듈.
    pub urgent: bool,
}

/// 정면에서 `to` 까지 오른쪽으로 벌어진 각.
fn turn_to(w: &World, to: Vec3) -> f32 {
    let d = to - w.player.pos;
    let left = d.y.atan2(d.x) - w.player.yaw;
    -((left + PI).rem_euclid(TAU) - PI)
}

/// 나침반을 보이는 곳인가 — 월드맵의 싸우는 땅.
#[must_use]
pub fn has_compass(w: &World) -> bool {
    w.place.open && !w.place.peaceful
}

/// 나침반에 나올 것들, 먼 것부터 (가까운 것이 위에 그려지게).
#[must_use]
pub fn marks(w: &World, own: Option<(&Arsenal, &Armory)>) -> Vec<Mark> {
    if !has_compass(w) {
        return Vec::new();
    }
    let at = |picture, name: String, pos: Vec3| Mark {
        picture,
        name,
        pos,
        turn: turn_to(w, pos),
        distance: (pos - w.player.pos).truncate().length(),
        faded: false,
        urgent: false,
    };
    let mut out: Vec<Mark> = Vec::new();
    for c in &w.place.camps {
        let members = w.enemies.get(c.members.clone()).unwrap_or(&[]);
        let boss = members.iter().any(crate::sim::Enemy::boss);
        let name = format!("{} · 레벨 {}", c.name, c.level);
        out.push(Mark {
            faded: c.cleared_at.is_some(),
            ..at(if boss { "cmp_boss" } else { "cmp_camp" }, name, c.pos)
        });
    }
    let site = own.and_then(|(a, v)| Some((a, v, v.nest.site()?)));
    for e in &w.place.exits {
        let name = if site.is_some() { "함선" } else { "출구" };
        let pos = (e.bounds.min + e.bounds.max) * 0.5;
        out.push(at("cmp_ship", String::from(name), pos));
    }
    if let Some((a, v, site)) = site {
        let map = v.nest.map.as_str();
        let alarm = w.alarm().map(|p| p.id.as_str());
        for p in &site.pads {
            let on = a.nest.placed(map, &p.id);
            let hit = alarm == Some(p.id.as_str());
            let picture = match on {
                _ if a.nest.is_broken(map, &p.id) || hit => "cmp_broken",
                Some(WARP) => "cmp_warp",
                Some(_) => "cmp_module",
                // 빈 자리는 발견한 자원만
                None if p.kind == PadKind::Node && a.nest.knows(map, p) => "cmp_node",
                None => continue,
            };
            let [x, y] = p.pos;
            let z = w.place.floor(x, y).unwrap_or(0.0);
            out.push(Mark {
                urgent: hit,
                ..at(picture, p.name.clone(), Vec3::new(x, y, z))
            });
        }
    }
    for g in &w.gates {
        let name = match (&g.shut, g.beaten) {
            (Some(_), _) => format!("{} · 잠겨 있다", g.name),
            (None, true) => format!("{} · 클리어", g.name),
            (None, false) => g.name.clone(),
        };
        let at = at(DUNGEON, name, w.door_floor(g.at));
        out.push(Mark {
            faded: g.shut.is_some(),
            ..at
        });
    }
    for e in w.dungeon.iter().flat_map(|r| &r.exits) {
        out.push(at(DUNGEON, String::from("나가는 문"), *e));
    }
    if let Some(l) = &w.incident {
        out.push(at(EVENT, l.what.name.clone(), l.at));
    }
    if let Some((a, v)) = own
        && let Some(way) = a.progress.way(&v.nest.map)
    {
        let z = w.place.floor(way.x, way.y).unwrap_or(0.0);
        out.push(at(WAY, String::from("길잡이"), way.extend(z)));
    }
    out.sort_by(|a, b| b.distance.total_cmp(&a.distance));
    out
}

/// 정면의 표시 — 거의 같은 쪽에 여럿이면 가까운 것.
#[must_use]
pub fn focus(marks: &[Mark]) -> Option<&Mark> {
    // 100m 를 1도쯤으로 친다
    let score = |m: &Mark| m.turn.abs() + m.distance * 2e-4;
    marks
        .iter()
        .filter(|m| m.turn.abs() <= FOCUS)
        .min_by(|a, b| score(a).total_cmp(&score(b)))
}

fn row(f: Vec<(&str, Value)>) -> Row {
    f.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
}

fn text(v: &str) -> Value {
    Value::Text(v.to_owned())
}

/// 전투 화면의 값 — 나침반의 가운데 안내와 옵션 발동.
pub fn fill_hud(m: &mut ValueMap, w: &World, own: Option<(&Arsenal, &Armory)>) {
    m.set("compass_show", Value::Bool(has_compass(w)));
    let marks = marks(w, own);
    let near = focus(&marks);
    m.set("compass_focus_show", Value::Bool(near.is_some()));
    m.set(
        "compass_focus_icon",
        image(near.map_or("blank", |n| {
            if has_image(n.picture) {
                n.picture
            } else {
                "blank"
            }
        })),
    );
    m.set(
        "compass_focus_text",
        Value::Text(near.map_or_else(String::new, |n| format!("{} · {:.0}m", n.name, n.distance))),
    );
    m.set_list("procs", procs(w));
    let duty = w.helper_duty();
    let (line, ratio) = match duty {
        Some(Duty::Healing) => (String::from("회복하는 중"), 1.0),
        Some(Duty::Guarding(left, ratio)) => (format!("보호 {:.0}초", left.ceil()), ratio),
        Some(Duty::Ready) => (String::from("회복 준비됨"), 1.0),
        Some(Duty::Resting(left, ratio)) => (format!("회복까지 {:.0}초", left.ceil()), ratio),
        None => (String::new(), 0.0),
    };
    m.set("companion_show", Value::Bool(duty.is_some()));
    m.set("companion_icon", image("comp_combat"));
    m.set("companion_text", Value::Text(line));
    m.set("companion_ratio", Value::ratio(ratio));
}

fn procs(w: &World) -> Vec<Row> {
    let name = |id: &str| {
        let found = w
            .loot
            .as_deref()
            .and_then(|t: &LootTable| t.options.name(id));
        text(found.unwrap_or(""))
    };
    let mut list = w.procs();
    list.sort_by_key(|p| !p.1.ready());
    list.into_iter()
        .take(3)
        .map(|(id, state)| {
            let picture = match id {
                "headshot_chain" => "proc_streak",
                "multishot_first" => "proc_first",
                "multishot_last" => "proc_last",
                _ => "proc_baton",
            };
            let line = match (id, state) {
                (_, ProcState::Count(n, of)) => format!("머리 {n} / {of}"),
                ("headshot_chain", _) => String::from("다음 탄 폭발"),
                ("multishot_first", _) => String::from("첫 발에 탄 추가"),
                ("multishot_last", _) => String::from("마지막 발에 탄 추가"),
                (_, ProcState::Window(_)) => String::from("지금 무기 교체"),
                _ => String::from("이번 탄창 피해 증가"),
            };
            let left = match state {
                ProcState::Window(r) => Some(r),
                _ => None,
            };
            row(vec![
                ("icon", image(picture)),
                ("name", name(id)),
                ("text", Value::Text(line)),
                ("ready", Value::Bool(state.ready())),
                ("timed", Value::Bool(left.is_some())),
                ("ratio", Value::ratio(left.unwrap_or(0.0))),
            ])
        })
        .collect()
}

/// 출격 화면의 값.
pub fn fill_missions(m: &mut ValueMap, w: &World, a: &Arsenal, view: &Armory) {
    let list = &w.place.missions;
    let table = view.nest.table.as_deref();
    // 그 지역에 펼친 모듈 수와 고장 난 수
    let modules = |map: &str| {
        let pads = table.and_then(|t| t.sites.get(map)).map(|s| &s.pads);
        let broken = pads
            .into_iter()
            .flatten()
            .filter(|p| a.nest.is_broken(map, &p.id))
            .count();
        (a.nest.count(map), broken)
    };
    // 아직 해방하지 않아 길을 막고 있는 곳들
    let blocked = |to: &Mission| -> Vec<&str> {
        let left = to.needs.iter().filter(|n| !a.progress.is_free(n));
        let name = |n: &String| list.iter().find(|x| x.map == *n).map(|x| x.name.as_str());
        left.map(|n| name(n).unwrap_or("?")).collect()
    };
    let detail = |to: &Mission| match blocked(to)[..] {
        _ if !to.readable => to.detail.clone(),
        [] if to.freed => format!("{} · 해방", to.detail),
        [] => to.detail.clone(),
        [one] => format!("먼저 해방 · {one}"),
        [one, two] => format!("먼저 해방 · {one}, {two}"),
        _ => format!("다른 지역 {}곳을 먼저 해방", blocked(to).len()),
    };
    let rows = list.iter().enumerate().map(|(i, to)| {
        row(vec![
            ("slot", Value::Int(i as i64 + 1)),
            ("name", text(&to.name)),
            ("detail", Value::Text(detail(to))),
            ("selected", Value::Bool(view.mission == Some(i))),
            ("open", Value::Bool(to.open)),
            ("alert", Value::Bool(modules(&to.map).1 > 0)),
        ])
    });
    m.set_list("missions", rows.collect());

    let to = view.mission.and_then(|i| list.get(i));
    m.set("mission_picked", Value::Bool(to.is_some()));
    m.set("mission_name", text(to.map_or("", |t| &t.name)));
    let about = to.map_or_else(String::new, |t| {
        let mut todo = Vec::new();
        if !t.free_when.is_empty() {
            todo.push(format!("{} 제압", t.free_when.join(", ")));
        }
        if !t.dungeons.is_empty() {
            let names: Vec<&str> = t.dungeons.iter().map(|d| d.1.as_str()).collect();
            todo.push(format!("{} 클리어", names.join(", ")));
        }
        if t.freed || todo.is_empty() {
            return t.about.clone();
        }
        format!("{} 해방 조건 · {}", t.about, todo.join(" · "))
    });
    m.set("mission_text", Value::Text(about));
    // 그림이 없는 지역은 월드를 세울 때 이름을 비워 둔다
    let art = to.map(|t| t.art.as_str()).filter(|a| !a.is_empty());
    m.set("mission_art", image(art.unwrap_or("blank")));
    let (lo, hi) = to.map_or((1, 1), |t| t.levels);
    m.set("mission_levels", Value::Text(format!("레벨 {lo} ~ {hi}")));
    m.set(
        "mission_hard",
        Value::Bool(to.is_some() && lo > a.rank.level),
    );
    m.set("mission_open", Value::Bool(to.is_some_and(|t| t.open)));
    let (placed, broken) = to.map_or((0, 0), |t| modules(&t.map));
    m.set("mission_nest_broken", Value::Bool(broken > 0));
    m.set(
        "mission_nest_text",
        Value::Text(match (placed, broken) {
            (0, _) => String::from("펴 둔 모듈 없음"),
            (n, 0) => format!("모듈 {n}개 작동 중"),
            (n, b) => format!("모듈 {n}개 · 고장 {b}개"),
        }),
    );
    let camps = to.map_or(&[][..], |t| &t.camps).iter().map(|c| {
        row(vec![
            ("name", text(&c.name)),
            ("level", {
                let done = to.is_some_and(|t| a.progress.is_cleared(&t.map, &c.name));
                let state = if done { " · 제압" } else { "" };
                Value::Text(format!("Lv {}{state}", c.level))
            }),
            ("boss", Value::Bool(c.boss)),
        ])
    });
    m.set_list("mission_camps", camps.collect());
    // 자원 자리에서 나는 것과, 보스가 있으면 보스가 주는 것
    let site = to.and_then(|t| table?.sites.get(&t.map));
    let boss = to.is_some_and(|t| t.camps.iter().any(|c| c.boss));
    let yields = |id: &str| {
        site.is_some_and(|s| {
            s.pads.iter().any(|p| p.resource == id)
                || boss && table.is_some_and(|t| t.boss_drop == id)
        })
    };
    let resources = table
        .map_or(&[][..], |t| &t.resources)
        .iter()
        .filter(|r| yields(&r.id))
        .map(|r| row(vec![("name", text(&r.name)), ("icon", icon("res", &r.id))]));
    m.set_list("mission_resources", resources.collect());
}

/// 이 화면들에 나올 수 있는 글자.
pub const LETTERS: &str = "회복하는보호초준비됨까머리다음탄폭발첫에추가마지막지금무기교체이번창피해증가함선출구레벨펴둔모듈없음개작동중고장Lv~먼저해방조건제압른지역곳을,?";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::place::Camp;
    use crate::spec::GameSpec;

    #[test]
    fn marks_turn_with_the_view_and_the_one_ahead_is_named() {
        let mut w = World::from_spec(&GameSpec::starter(), 1);
        let at = w.player.pos;
        let camp = |name: &str, x: f32, y: f32| Camp {
            name: name.to_owned(),
            pos: at + Vec3::new(x, y, 0.0),
            respawn: 0.0,
            members: 0..0,
            level: 3,
            cleared_at: None,
        };
        w.place.camps = vec![camp("앞", 50.0, 0.0), camp("왼쪽", 0.0, 20.0)];
        w.player.yaw = 0.0;
        assert!(marks(&w, None).is_empty(), "월드맵이 아니면 없다");
        w.place.open = true;
        let m = marks(&w, None);
        assert_eq!(m[0].name, "앞 · 레벨 3", "먼 것부터");
        assert!(m[0].turn.abs() < 1e-4 && (m[1].turn + PI / 2.0).abs() < 1e-4);
        assert_eq!(focus(&m).unwrap().distance.round(), 50.0);
        // 같은 쪽에 둘이면 가까운 것
        w.place.camps.push(camp("코앞", 9.0, 0.02));
        assert!(focus(&marks(&w, None)).unwrap().name.starts_with("코앞"));
        w.place.camps.pop();
        // 왼쪽으로 돌면 그쪽 것이 정면에 온다. 몇 바퀴를 돌아도 같다
        w.player.yaw = PI / 2.0 + TAU * 3.0;
        let m = marks(&w, None);
        assert!(focus(&m).unwrap().name.starts_with("왼쪽"));
        w.player.yaw = PI;
        assert!(focus(&marks(&w, None)).is_none());
        w.place.peaceful = true;
        assert!(marks(&w, None).is_empty());
    }
}
