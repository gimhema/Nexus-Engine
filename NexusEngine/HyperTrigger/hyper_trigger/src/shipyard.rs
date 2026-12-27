//! 함선 확장 — 자원과 기계 코어로 함선의 시설을 한 단계씩 올린다. 설계는 `NEST_DESIGN.md` 8장, 표는 `nest.json` 의 `upgrades`.
//!
//! 올린 단계는 [`Nest`] 에 남고 되돌리지 않는다. 수치는 단계가 아니라 **표에서 다시 읽으므로** 표를 고치면 바로 바뀐다.

use std::collections::BTreeMap;

use nexus_ui::{Row, Value, ValueMap};
use serde::Deserialize;

use crate::game_ui::{has_image, image};
use crate::nest::{Nest, NestTable, Resource, View, icon};

/// 화면이 보여 주는 비용의 줄 수.
const COSTS: usize = 3;

/// 시설이 늘리는 것.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gain {
    /// 한 맵에 펼 수 있는 모듈 — 더하는 수.
    Modules,
    /// 자원 창고 — 배. 보스가 주는 자원은 그대로다.
    Store,
    /// 제조 비서가 만드는 시간 — 배.
    Craft,
    /// 전투 비서의 회복량과 사격 피해 — 배.
    Companion,
}

impl Gain {
    /// 하나도 올리지 않았을 때.
    fn base(self) -> f32 {
        match self {
            Self::Modules => 0.0,
            Self::Store | Self::Craft | Self::Companion => 1.0,
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub value: f32,
    pub cost: BTreeMap<String, u32>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Upgrade {
    pub id: String,
    pub name: String,
    pub gain: Gain,
    /// 단계마다 — 값은 그 단계에서의 값이다 (앞 단계에 쌓지 않는다).
    pub steps: Vec<Step>,
}

impl Upgrade {
    /// `table` 의 처음 창고로 모을 수 있는 값인지까지 본다.
    ///
    /// # Errors
    /// 표가 맞지 않으면.
    pub fn check(&self, table: &NestTable) -> Result<(), String> {
        let bad = |why: &str| Err(format!("{} — {why}", self.name));
        if self.steps.is_empty() {
            return bad("단계가 없다");
        }
        let mut last = self.gain.base();
        for s in &self.steps {
            let better = match self.gain {
                Gain::Craft => s.value < last && s.value > 0.0,
                _ => s.value > last,
            };
            if !(better && s.value.is_finite()) {
                return bad("단계가 오를수록 나아져야 한다");
            }
            last = s.value;
            if s.cost.is_empty() || s.cost.len() > COSTS {
                return bad("비용은 한 가지에서 세 가지까지");
            }
            for (id, n) in &s.cost {
                match table.resource(id) {
                    None => return bad(&format!("없는 자원 {id}")),
                    Some(r) if *n > r.cap => return bad("창고에 다 담을 수 없는 값"),
                    Some(_) => {}
                }
            }
        }
        Ok(())
    }

    fn value(&self, level: usize) -> f32 {
        match level.checked_sub(1).and_then(|i| self.steps.get(i)) {
            Some(s) => s.value,
            None => self.gain.base(),
        }
    }
}

impl Nest {
    /// 올린 단계 (0 = 처음).
    #[must_use]
    pub fn level(&self, up: &Upgrade) -> usize {
        let n = self.ship.get(&up.id).copied().unwrap_or(0);
        (n as usize).min(up.steps.len())
    }

    /// 다음 단계.
    #[must_use]
    pub fn next_step<'a>(&self, up: &'a Upgrade) -> Option<&'a Step> {
        up.steps.get(self.level(up))
    }

    #[must_use]
    pub fn can_upgrade(&self, up: &Upgrade) -> bool {
        self.next_step(up).is_some_and(|s| self.affords(&s.cost))
    }

    /// 값을 치르고 한 단계 올린다.
    pub fn upgrade(&mut self, up: &Upgrade) -> bool {
        let Some(step) = self.next_step(up).filter(|s| self.affords(&s.cost)) else {
            return false;
        };
        self.pay(&step.cost);
        let to = self.level(up) as u32 + 1;
        self.ship.insert(up.id.clone(), to);
        true
    }

    /// 지금 단계의 값.
    #[must_use]
    pub fn gain(&self, table: &NestTable, gain: Gain) -> f32 {
        let up = table.upgrades.iter().find(|u| u.gain == gain);
        up.map_or(gain.base(), |u| u.value(self.level(u)))
    }

    /// 한 맵에 펼 수 있는 모듈 수.
    #[must_use]
    pub fn limit(&self, table: &NestTable) -> u32 {
        table.limit + self.gain(table, Gain::Modules) as u32
    }

    /// 창고에 담을 수 있는 양.
    #[must_use]
    pub fn cap(&self, table: &NestTable, r: &Resource) -> u32 {
        if r.id == table.boss_drop {
            r.cap
        } else {
            (r.cap as f32 * self.gain(table, Gain::Store)).round() as u32
        }
    }
}

/// 지금 → 다음. 끝까지 올렸으면 지금만.
fn change(table: &NestTable, up: &Upgrade, level: usize) -> String {
    let show = |v: f32| match up.gain {
        Gain::Modules => (table.limit + v as u32).to_string(),
        Gain::Store => {
            let r = table.resources.iter().find(|r| r.id != table.boss_drop);
            format!("{:.0}", r.map_or(0.0, |r| r.cap as f32 * v))
        }
        Gain::Craft | Gain::Companion => format!("{:.0}%", v * 100.0),
    };
    let what = match up.gain {
        Gain::Modules => "펼칠 수 있는 모듈",
        Gain::Store => "자원마다 담는 양",
        Gain::Craft => "비서가 만드는 시간",
        Gain::Companion => "전투 비서의 회복과 사격",
    };
    let now = show(up.value(level));
    if level < up.steps.len() {
        format!("{what} {now} → {}", show(up.value(level + 1)))
    } else {
        format!("{what} {now}")
    }
}

fn row(f: Vec<(&str, Value)>) -> Row {
    f.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
}

fn text(v: &str) -> Value {
    Value::Text(v.to_owned())
}

/// 함선 확장 화면의 값.
pub fn fill(m: &mut ValueMap, view: &View, nest: &Nest) {
    let table = view.table.as_deref();
    let ups = table.map_or(&[][..], |t| &t.upgrades);
    let rows = ups.iter().enumerate().map(|(n, u)| {
        let level = nest.level(u);
        let art = format!("up_{}", u.id);
        // 비서 시설은 전용 그림이 없어 비서 그림을 쓴다
        let art = if has_image(&art) { &art } else { "comp_combat" };
        row(vec![
            ("id", Value::Int(n as i64 + 1)),
            ("name", text(&u.name)),
            ("icon", image(art)),
            (
                "level",
                Value::Text(format!("{} / {}", level + 1, u.steps.len() + 1)),
            ),
            ("done", Value::Bool(level == u.steps.len())),
            ("selected", Value::Bool(view.upgrade == Some(n))),
        ])
    });
    m.set_list("upgrades", rows.collect());

    let picked = view.upgrade.and_then(|n| ups.get(n));
    m.set("upgrade_picked", Value::Bool(picked.is_some()));
    m.set("upgrade_name", text(picked.map_or("", |u| &u.name)));
    let line = table.zip(picked);
    m.set(
        "upgrade_text",
        Value::Text(line.map_or_else(String::new, |(t, u)| change(t, u, nest.level(u)))),
    );
    m.set(
        "upgrade_ready",
        Value::Bool(picked.is_some_and(|u| nest.can_upgrade(u))),
    );
    let costs = picked.and_then(|u| nest.next_step(u)).map(|s| &s.cost);
    let rows = costs.into_iter().flatten().map(|(id, need)| {
        let have = nest.amount(id);
        let name = table.and_then(|t| t.resource(id)).map_or("", |r| &r.name);
        row(vec![
            ("name", text(name)),
            ("icon", icon("res", id)),
            ("need", Value::Int(i64::from(*need))),
            ("have", Value::Int(i64::from(have))),
            ("enough", Value::Bool(have >= *need)),
        ])
    });
    m.set_list("upgrade_costs", rows.collect());
}

/// 이 화면에 나올 수 있는 글자.
pub const LETTERS: &str = "펼칠수있는모듈자원마다담는양비서가만드는시간전투의회복과사격→%/";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nest::tests::table;

    fn up(t: &NestTable, gain: Gain) -> &Upgrade {
        t.upgrades.iter().find(|u| u.gain == gain).unwrap()
    }

    /// 자원이 넉넉한 함선.
    fn rich(t: &NestTable) -> Nest {
        let mut n = Nest::default();
        n.settle(t);
        n.grant(t, 9999);
        n
    }

    #[test]
    fn upgrades_cost_resources_go_up_one_by_one_and_stop_at_the_top() {
        let t = table();
        for u in &t.upgrades {
            let mut n = Nest::default();
            n.settle(&t);
            assert!(!n.upgrade(u), "빈손으로는 못 올린다");
            for level in 0..u.steps.len() {
                assert_eq!(n.level(u), level);
                n.grant(&t, 9999);
                let (id, need) = u.steps[level].cost.iter().next().unwrap();
                let had = n.amount(id);
                assert!(n.upgrade(u), "{} {level}", u.name);
                assert_eq!(n.amount(id), had - need);
            }
            n.grant(&t, 9999);
            assert!(!n.can_upgrade(u) && !n.upgrade(u));
            assert_eq!(n.level(u), u.steps.len());
        }
    }

    #[test]
    fn a_bigger_hangar_holds_more_modules_and_survives_a_save() {
        let t = table();
        let mut n = rich(&t);
        let site = &t.sites["wasteland"];
        for m in &t.modules {
            for _ in 0..8 {
                n.grant(&t, 9999);
                n.build(m);
            }
        }
        let fill = |n: &mut Nest| {
            for p in &site.pads {
                let m = t.modules.iter().find(|m| m.fits.contains(&p.kind)).unwrap();
                let _ = n.place(&t, "wasteland", &p.id, &m.id);
            }
            n.count("wasteland")
        };
        assert_eq!(fill(&mut n), t.limit);
        n.grant(&t, 9999);
        assert!(n.upgrade(up(&t, Gain::Modules)));
        assert_eq!(fill(&mut n), t.limit + 1);
        let mut back: Nest = serde_json::from_str(&serde_json::to_string(&n).unwrap()).unwrap();
        back.settle(&t);
        assert_eq!(back, n, "늘린 자리의 모듈이 거둬지지 않는다");
        // 끝까지 늘려도 자리보다 많지 않다
        let top = up(&t, Gain::Modules).steps.last().unwrap().value as usize;
        assert!(t.limit as usize + top <= site.pads.len());
    }

    #[test]
    fn a_bigger_store_and_foundry_change_what_the_ship_does() {
        let t = table();
        let mut n = rich(&t);
        let iron = t.resource("iron").unwrap();
        let core = t.resource(&t.boss_drop).unwrap();
        assert_eq!((n.amount("iron"), n.cap(&t, iron)), (iron.cap, iron.cap));
        assert!(n.upgrade(up(&t, Gain::Store)));
        assert!(n.cap(&t, iron) > iron.cap && n.cap(&t, core) == core.cap);
        n.grant(&t, 9999);
        assert_eq!(n.amount("iron"), n.cap(&t, iron));

        // 제작대를 넓히면 같은 주문이 먼저 끝난다
        let i = &t.items[0];
        let seconds = |n: &Nest| {
            let mut n = n.clone();
            n.shop.order(&i.id, false);
            (1..=600).find(|_| n.work(&t, 0.1).finished.is_some())
        };
        let before = seconds(&n).unwrap();
        assert!(n.upgrade(up(&t, Gain::Craft)));
        assert!(seconds(&n).unwrap() < before);
    }
}
