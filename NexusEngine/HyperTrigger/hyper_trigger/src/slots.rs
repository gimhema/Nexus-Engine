//! 전투 화면의 칸 — 고른 액티브, 고른 도구, 다음 공격에 실리는 것.
//!
//! | | |
//! |---|---|
//! | 지금 | 부품 파일이 없어 `app.rs` 의 `overlay` 가 상자와 글자로 그린다 |
//! | 부품이 오면 | 프로젝트의 `ui/parts/<이름>.ui.ron` 이 있으면 [`attach`] 가 전투 화면에 끼우고, 코드로 그리던 것은 쉰다 |
//! | 다른 자리 | 프로젝트의 `hud.ui.ron` 이 그 부품을 스스로 놓았으면 그대로 둔다 |
//! | 값 | [`fill`] — 이름은 `ui/weapon_catalog.json` 의 「액티브 칸」「도구 칸」「다음 공격」 |
//!
//! 칸을 더하려면 [`SLOTS`] 에 한 줄, 값은 카탈로그와 [`fill`] 에.

use std::collections::BTreeMap;

use nexus_ui::{Anchor, Screen, Value, ValueMap, Widget, WidgetKind};

use crate::game_ui::{has_image, image};
use crate::sim::World;
use crate::sim::tools::MOST;

/// 전투 화면에 끼우는 부품 하나.
struct Slot {
    part: &'static str,
    anchor: Anchor,
    pos: (i32, i32),
    /// 부품의 첫 위젯에 크기가 없을 때.
    size: (u32, u32),
    /// 앞 칸의 위에 얹는가 (왼쪽 아래에서 쌓아 올린다).
    above: bool,
}

const SLOTS: [Slot; 3] = [
    Slot {
        part: "skill_slot",
        anchor: Anchor::BottomLeft,
        pos: (20, -248),
        size: (220, 56),
        above: false,
    },
    Slot {
        part: "tool_slot",
        anchor: Anchor::BottomLeft,
        pos: (20, -310),
        size: (220, 48),
        above: true,
    },
    Slot {
        part: "next_shot",
        anchor: Anchor::Center,
        pos: (0, 60),
        size: (220, 28),
        above: false,
    },
];

/// 부품이 끼워진 칸들 — 코드로 그리는 쪽이 쉰다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Drawn {
    pub skill: bool,
    pub tool: bool,
    pub next: bool,
}

/// 전투와 상관없는 곳에서 빼는 위젯인가.
#[must_use]
pub fn is_slot(id: &str) -> bool {
    SLOTS.iter().any(|s| s.part == id)
}

fn uses(widgets: &[Widget], part: &str) -> bool {
    widgets.iter().any(|w| {
        matches!(&w.kind, WidgetKind::Part { name } if name == part) || uses(&w.children, part)
    })
}

/// 와 있는 부품을 전투 화면에 끼운다.
pub fn attach(hud: &mut Screen, parts: &BTreeMap<String, Screen>) {
    let mut top = 0;
    for s in &SLOTS {
        let Some(part) = parts.get(s.part) else {
            continue;
        };
        if uses(&hud.widgets, s.part) {
            continue;
        }
        let size = part.widgets.first().and_then(|w| w.size).unwrap_or(s.size);
        let mut w = Widget::new(
            s.part,
            WidgetKind::Part {
                name: s.part.to_owned(),
            },
        );
        w.anchor = s.anchor;
        w.pos = s.pos;
        if s.above {
            // 아래 칸이 크면 그만큼 올린다
            w.pos.1 = w.pos.1.min(top - 8);
        }
        w.size = Some(size);
        top = w.pos.1 - size.1 as i32;
        hud.widgets.push(w);
    }
}

/// 전투 화면에 들어 있는 칸들.
#[must_use]
pub fn drawn(hud: Option<&Screen>) -> Drawn {
    let has = |part: &str| hud.is_some_and(|h| uses(&h.widgets, part));
    Drawn {
        skill: has("skill_slot"),
        tool: has("tool_slot"),
        next: has("next_shot"),
    }
}

/// 그림이 와 있는 첫 이름 — 하나도 없으면 빈 그림.
#[must_use]
pub fn art<'a>(names: &[&'a str]) -> &'a str {
    let there = names.iter().copied().find(|n| has_image(n));
    there.unwrap_or("blank")
}

fn seconds(wait: f32) -> Value {
    Value::Text(if wait > 0.0 {
        format!("{:.0}", wait.ceil())
    } else {
        String::new()
    })
}

/// 칸들의 값.
pub fn fill(m: &mut ValueMap, w: &World) {
    let text = |s: &str| Value::Text(s.to_owned());
    let fight = !w.place.peaceful;

    let skills = w.skills().filter(|_| fight);
    let (now, next) = skills.map_or((None, None), |(a, b)| (Some(a), b));
    let icon = |s: Option<&crate::sim::actives::SkillView>| {
        let name = s.map_or(String::new(), |s| format!("skill_{}", s.art));
        image(art(&[&name]))
    };
    m.set("skill_show", Value::Bool(now.is_some()));
    m.set("skill_icon", icon(now.as_ref()));
    m.set("skill_next_show", Value::Bool(next.is_some()));
    m.set("skill_next_icon", icon(next.as_ref()));
    let name = |s: Option<&crate::sim::actives::SkillView>| text(s.map_or("", |s| &s.name));
    m.set("skill_name", name(now.as_ref()));
    m.set("skill_next_name", name(next.as_ref()));
    let on = now.as_ref().and_then(|s| s.on);
    let wait = now.as_ref().map_or(0.0, |s| s.wait);
    m.set("skill_ready", Value::Bool(now.is_some() && wait <= 0.0));
    m.set("skill_on", Value::Bool(on.is_some()));
    m.set("skill_on_ratio", Value::ratio(on.unwrap_or(0.0)));
    m.set(
        "skill_charge",
        Value::ratio(now.as_ref().map_or(0.0, |s| 1.0 - s.wait_ratio)),
    );
    // 켜져 있는 동안은 대기 시간 대신 남은 막대를 본다
    m.set("skill_wait", seconds(if on.is_some() { 0.0 } else { wait }));
    m.set(
        "skill_next_wait",
        seconds(next.as_ref().map_or(0.0, |s| s.wait)),
    );

    let tool = w.tool().filter(|_| fight);
    let t = tool.as_ref();
    m.set("tool_show", Value::Bool(tool.is_some()));
    let pictures = t.map(|t| [format!("mode_{}", t.mode_id), format!("tool_{}", t.id)]);
    let picture = pictures.as_ref().map_or("blank", |[a, b]| art(&[a, b]));
    m.set("tool_icon", image(picture));
    m.set(
        "tool_name",
        text(t.map_or("", |t| t.mode.unwrap_or(&t.name))),
    );
    m.set(
        "tool_ready",
        Value::Bool(t.is_some_and(|t| t.wait <= 0.0 && t.junk >= t.cost)),
    );
    m.set(
        "tool_charge",
        Value::ratio(t.map_or(0.0, |t| 1.0 - t.wait_ratio)),
    );
    m.set("tool_wait", seconds(t.map_or(0.0, |t| t.wait)));
    m.set("tool_costs", Value::Bool(t.is_some_and(|t| t.cost > 0)));
    m.set("tool_cost", Value::Int(t.map_or(0, |t| i64::from(t.cost))));
    let placed = t.and_then(|t| t.placed);
    m.set(
        "tool_placed",
        Value::Text(placed.map_or_else(String::new, |n| format!("{n}/{MOST}"))),
    );
    m.set("junk", Value::Int(i64::from(w.junk())));
    m.set("junk_most", Value::Int(i64::from(w.junk_most())));
    let next = t.and_then(|t| t.next.as_deref());
    m.set("tool_next_show", Value::Bool(next.is_some()));
    m.set("tool_next_name", text(next.unwrap_or("")));

    let steps = w.stored_steps().filter(|_| fight);
    m.set("steps_show", Value::Bool(steps.is_some()));
    m.set("steps_ratio", Value::ratio(steps.unwrap_or(0.0)));
    m.set("steps_full", Value::Bool(steps.is_some_and(|k| k >= 0.999)));
    let bonus = w.bonus_shots().filter(|_| fight);
    m.set("grant_show", Value::Bool(bonus.is_some()));
    m.set(
        "grant_icon",
        image(bonus.map_or("blank", |(element, _)| element.icon())),
    );
    m.set(
        "grant_count",
        Value::Int(bonus.map_or(0, |(_, n)| i64::from(n))),
    );
}
