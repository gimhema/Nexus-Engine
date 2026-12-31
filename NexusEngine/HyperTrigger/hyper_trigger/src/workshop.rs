//! 제작 — 자원으로 소모품과 입는 장비를 만든다. 직접 만들거나(함선의 제작대) 제조 비서에게 맡긴다. 설계는 `NEST_DESIGN.md` 6·7장.
//!
//! | | |
//! |---|---|
//! | 표 | `tables/nest.json` 의 `items` → [`Item`] |
//! | 주문 | 위에서부터. 자원이 모자라거나 더 지닐 수 없으면 그 줄은 기다리고 다음 줄을 만든다. 시작한 것은 끝까지 |
//! | 값 | 시작할 때 치른다. 시작한 주문을 취소하면 돌려준다 |
//! | 시간 | 함선 안에서도 밖에서도 흐른다. 게임을 끄면 멈춘다 |
//! | 장비 | 점프팩·그래플·실드. 하나씩만 만들고, 갈래마다 하나를 입는다. 처음 만든 것은 저절로 입는다 |
//! | 효과 | 소모품 `sim/items.rs` · 장비 `sim/rig.rs` |

use std::collections::BTreeMap;

use nexus_ui::{Row, Value, ValueMap};
use serde::{Deserialize, Serialize};

use crate::game_ui::image;
use crate::nest::{Nest, NestTable, View, icon};
use crate::sim::rig::{Rig, ShieldSpec};

/// 맡겨 둘 수 있는 주문 수.
pub const ORDERS: usize = 6;
/// 주문 하나에 모을 수 있는 수.
const BATCH: u32 = 99;

/// 쓰면 일어나는 일.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Use {
    /// 최대 체력의 `amount` 를 `seconds` 동안.
    Heal {
        amount: f32,
        seconds: f32,
    },
    /// 탄창을 채우고, `radius` 안에서 `seconds` 동안 탄이 줄지 않는다.
    Ammo {
        radius: f32,
        seconds: f32,
    },
    /// 점프팩 — 공중 점프를 더하고, 떠 있는 시간에 곱한다.
    JumpPack {
        jumps: i32,
        hover: f32,
    },
    /// 그래플 — 사거리와 당기는 힘에 곱한다.
    Grapple {
        range: f32,
        pull: f32,
    },
    Shield(ShieldSpec),
}

impl Use {
    /// 입는 장비의 갈래. 소모품이면 `None`.
    #[must_use]
    pub fn slot(&self) -> Option<&'static str> {
        match self {
            Self::JumpPack { .. } => Some("jump_pack"),
            Self::Grapple { .. } => Some("grapple"),
            Self::Shield(_) => Some("shield"),
            Self::Heal { .. } | Self::Ammo { .. } => None,
        }
    }

    fn label(&self) -> &'static str {
        match self {
            Self::JumpPack { .. } => "점프팩",
            Self::Grapple { .. } => "그래플",
            Self::Shield(_) => "실드",
            Self::Heal { .. } | Self::Ammo { .. } => "소모품",
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub id: String,
    pub name: String,
    /// `{amount%}`·`{radius}`·`{seconds}` 는 효과의 값으로 바뀐다.
    pub text: String,
    /// 처음 가진 수와 지닐 수 있는 수.
    pub start: u32,
    pub carry: u32,
    pub cost: BTreeMap<String, u32>,
    /// 비서가 만드는 시간 (초).
    pub time: f32,
    pub effect: Use,
}

impl Item {
    #[must_use]
    pub fn about(&self) -> String {
        let pct = |v: f32| format!("{:.0}%", v * 100.0);
        let sec = |v: f32| format!("{v:.0}초");
        let words = match self.effect {
            Use::Heal { amount, seconds } => {
                vec![("{amount%}", pct(amount)), ("{seconds}", sec(seconds))]
            }
            Use::Ammo { radius, seconds } => vec![
                ("{radius}", format!("{radius:.0}m")),
                ("{seconds}", sec(seconds)),
            ],
            Use::JumpPack { jumps, hover } => {
                vec![("{jumps}", format!("{jumps:+}")), ("{hover%}", pct(hover))]
            }
            Use::Grapple { range, pull } => {
                vec![("{range%}", pct(range)), ("{pull%}", pct(pull))]
            }
            Use::Shield(v) => vec![
                ("{amount%}", pct(v.amount)),
                ("{wait}", sec(v.wait)),
                ("{fill}", sec(v.fill)),
            ],
        };
        words
            .into_iter()
            .fold(self.text.clone(), |t, (k, v)| t.replace(k, &v))
    }

    /// 그림 이름 — 제 그림이 없는 장비는 갈래의 그림.
    fn picture(&self) -> Value {
        let own = crate::game_ui::has_image(&format!("item_{}", self.id));
        let id = if own {
            self.id.as_str()
        } else {
            self.effect.slot().unwrap_or(&self.id)
        };
        icon("item", id)
    }

    pub(crate) fn check(&self) -> Result<(), String> {
        let good = |v: f32| v.is_finite() && v > 0.0;
        let fine = match self.effect {
            Use::Heal { amount, seconds } => good(amount) && good(seconds),
            Use::Ammo { radius, seconds } => good(radius) && good(seconds),
            Use::JumpPack { hover, .. } => hover.is_finite() && hover >= 0.0,
            Use::Grapple { range, pull } => good(range) && good(pull),
            Use::Shield(v) => good(v.amount) && good(v.fill) && v.wait.is_finite() && v.wait >= 0.0,
        };
        let most = if self.effect.slot().is_some() {
            1
        } else {
            u32::MAX
        };
        if !(1..=most).contains(&self.carry) || self.start > self.carry {
            return Err(format!("{} — 지닐 수 있는 수가 맞지 않는다", self.name));
        }
        if !(good(self.time) && fine) || self.cost.is_empty() {
            return Err(format!("{} — 값·시간·효과를 적어야 한다", self.name));
        }
        if self.about().contains('{') {
            return Err(format!("{} — 설명에 모르는 칸이 있다", self.name));
        }
        Ok(())
    }
}

/// 비서에게 맡긴 것.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Order {
    pub item: String,
    /// 남은 수 — `None` 이면 계속.
    pub left: Option<u32>,
    /// 값을 치르고 만들기 시작한 뒤 흐른 시간 (초).
    #[serde(default)]
    pub done: Option<f32>,
}

/// 저장되는 것.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Workshop {
    stock: BTreeMap<String, u32>,
    pub orders: Vec<Order>,
    /// 입은 장비 — 갈래 → 물건.
    worn: BTreeMap<String, String>,
}

/// 비서가 한 tick 에 한 일.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Made {
    pub started: bool,
    /// 다 만든 것의 이름.
    pub finished: Option<String>,
}

impl Workshop {
    /// 표에 맞춘다 — 처음이면 시작 물건을 주고, 표에 없는 주문은 지운다.
    pub fn settle(&mut self, table: &NestTable) {
        for i in &table.items {
            let have = self.stock.entry(i.id.clone()).or_insert(i.start);
            *have = (*have).min(i.carry);
        }
        self.orders.retain(|o| {
            table.item(&o.item).is_some()
                && o.left != Some(0)
                && o.done.is_none_or(|d| d.is_finite() && d >= 0.0)
        });
        let gear = |id: &str| table.item(id).filter(|i| i.effect.slot().is_some());
        for o in &mut self.orders {
            if gear(&o.item).is_some() {
                o.left = Some(1);
            }
        }
        let stock = &self.stock;
        self.worn.retain(|slot, id| {
            let fits = gear(id).is_some_and(|i| i.effect.slot() == Some(slot.as_str()));
            fits && stock.get(id).is_some_and(|n| *n > 0)
        });
        self.orders.truncate(ORDERS);
        // 한 번에 하나만 만든다
        let mut busy = false;
        for o in &mut self.orders {
            if o.done.is_some() && std::mem::replace(&mut busy, true) {
                o.done = None;
            }
        }
    }

    #[must_use]
    pub fn count(&self, item: &str) -> u32 {
        self.stock.get(item).copied().unwrap_or(0)
    }

    /// 하나 더 지닐 수 있는가 — 만들고 있는 것도 센다.
    #[must_use]
    pub fn room(&self, item: &Item) -> bool {
        let coming = self
            .orders
            .iter()
            .any(|o| o.item == item.id && o.done.is_some());
        self.count(&item.id) + u32::from(coming) < item.carry
    }

    /// 하나 쓴다.
    pub fn take(&mut self, item: &str) -> bool {
        match self.stock.get_mut(item) {
            Some(n) if *n > 0 => {
                *n -= 1;
                true
            }
            _ => false,
        }
    }

    /// 다 만든 것을 넣는다 — 그 갈래에 입은 것이 없으면 바로 입는다.
    fn give(&mut self, item: &Item) {
        *self.stock.entry(item.id.clone()).or_default() += 1;
        if let Some(slot) = item.effect.slot() {
            self.worn
                .entry(slot.to_owned())
                .or_insert_with(|| item.id.clone());
        }
    }

    #[must_use]
    pub fn wears(&self, item: &Item) -> bool {
        let slot = item.effect.slot().and_then(|s| self.worn.get(s));
        slot == Some(&item.id)
    }

    /// 입거나, 입고 있던 것이면 벗는다. 가진 장비가 아니면 `false`.
    pub fn wear(&mut self, item: &Item) -> bool {
        let Some(slot) = item.effect.slot().filter(|_| self.count(&item.id) > 0) else {
            return false;
        };
        if self.wears(item) {
            self.worn.remove(slot);
        } else {
            self.worn.insert(slot.to_owned(), item.id.clone());
        }
        true
    }

    /// 입은 장비가 싸움에서 바꾸는 것.
    #[must_use]
    pub fn rig(&self, table: &NestTable) -> Rig {
        let mut rig = Rig::default();
        for i in self.worn.values().filter_map(|id| table.item(id)) {
            match i.effect {
                Use::JumpPack { jumps, hover } => (rig.jumps, rig.hover) = (jumps, hover),
                Use::Grapple { range, pull } => (rig.range, rig.pull) = (range, pull),
                Use::Shield(v) => rig.shield = Some(v),
                Use::Heal { .. } | Use::Ammo { .. } => {}
            }
        }
        rig
    }

    /// 장비를 맡긴다 — 이미 있거나 맡긴 것은 받지 않는다.
    pub fn order_gear(&mut self, item: &Item) -> bool {
        let queued = self.orders.iter().any(|o| o.item == item.id);
        !queued && self.count(&item.id) < item.carry && self.order(&item.id, false)
    }

    /// 맡긴다 — 같은 것이 있으면 수를 더한다.
    pub fn order(&mut self, item: &str, repeat: bool) -> bool {
        let same = |o: &&mut Order| o.item == item && o.left.is_none() == repeat;
        if let Some(o) = self.orders.iter_mut().find(same) {
            return match &mut o.left {
                Some(n) if *n < BATCH => {
                    *n += 1;
                    true
                }
                _ => false,
            };
        }
        if self.orders.len() >= ORDERS {
            return false;
        }
        self.orders.push(Order {
            item: item.to_owned(),
            left: (!repeat).then_some(1),
            done: None,
        });
        true
    }
}

impl Nest {
    #[must_use]
    pub fn can_make(&self, item: &Item) -> bool {
        self.affords(&item.cost) && self.shop.room(item)
    }

    /// 비서가 만드는 시간 — 제작대를 넓히면 준다.
    #[must_use]
    pub fn making_time(&self, table: &NestTable, item: &Item) -> f32 {
        item.time * self.gain(table, crate::shipyard::Gain::Craft)
    }

    /// 직접 하나 만든다.
    pub fn make(&mut self, item: &Item) -> bool {
        if !self.can_make(item) {
            return false;
        }
        self.pay(&item.cost);
        self.shop.give(item);
        true
    }

    /// 주문을 지운다. 만들던 것이면 값을 돌려준다.
    pub fn cancel(&mut self, table: &NestTable, order: usize) -> bool {
        if order >= self.shop.orders.len() {
            return false;
        }
        let o = self.shop.orders.remove(order);
        if o.done.is_some()
            && let Some(i) = table.item(&o.item)
        {
            self.refund(&i.cost);
        }
        true
    }

    /// 제조 비서가 `dt` 초 동안 일한다.
    pub fn work(&mut self, table: &NestTable, dt: f32) -> Made {
        let mut out = Made::default();
        let going = self.shop.orders.iter().position(|o| o.done.is_some());
        let next = || {
            let can = |o: &Order| table.item(&o.item).is_some_and(|i| self.can_make(i));
            self.shop.orders.iter().position(can)
        };
        let Some(at) = going.or_else(next) else {
            return out;
        };
        let Some(item) = table.item(&self.shop.orders[at].item) else {
            return out;
        };
        if going.is_none() {
            self.pay(&item.cost);
            out.started = true;
        }
        let time = self.making_time(table, item);
        let o = &mut self.shop.orders[at];
        let done = o.done.unwrap_or(0.0) + dt;
        if done < time {
            o.done = Some(done);
            return out;
        }
        o.done = None;
        if let Some(n) = &mut o.left {
            *n -= 1;
            if *n == 0 {
                self.shop.orders.remove(at);
            }
        }
        self.shop.give(item);
        out.finished = Some(item.name.clone());
        out
    }
}

/// 소모품을 쓰는 키 — 표의 차례.
pub const KEYS: [&str; 2] = ["H", "J"];

fn row(f: Vec<(&str, Value)>) -> Row {
    f.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
}

fn text(v: &str) -> Value {
    Value::Text(v.to_owned())
}

fn int(v: u32) -> Value {
    Value::Int(i64::from(v))
}

/// 전투 화면의 소모품 칸 — 대기실에서는 비운다.
pub fn fill_quick(m: &mut ValueMap, table: Option<&NestTable>, nest: &Nest, hide: bool) {
    let items = table.filter(|_| !hide).map_or(&[][..], |t| &t.items);
    let rows = KEYS.iter().zip(items).map(|(key, i)| {
        let have = nest.shop.count(&i.id);
        row(vec![
            ("key", text(key)),
            ("name", text(&i.name)),
            ("icon", icon("item", &i.id)),
            ("count", int(have)),
            ("empty", Value::Bool(have == 0)),
        ])
    });
    m.set_list("quick_items", rows.collect());
}

/// 제작 화면의 값.
pub fn fill(m: &mut ValueMap, view: &View, nest: &Nest) {
    let table = view.table.as_deref();
    let items = table.map_or(&[][..], |t| &t.items);
    let shop = &nest.shop;
    let time = |i: &Item| table.map_or(i.time, |t| nest.making_time(t, i));
    let rows = items.iter().enumerate().map(|(n, i)| {
        row(vec![
            ("id", int(n as u32 + 1)),
            ("name", text(&i.name)),
            ("icon", i.picture()),
            ("kind", {
                let worn = if shop.wears(i) { " · 장착 중" } else { "" };
                Value::Text(format!("{}{worn}", i.effect.label()))
            }),
            ("owned", int(shop.count(&i.id))),
            ("ready", Value::Bool(nest.affords(&i.cost))),
            (
                "note",
                text(match (shop.room(i), nest.affords(&i.cost)) {
                    (false, _) if i.effect.slot().is_some() => "보유 중",
                    (false, _) => "가득 참",
                    (true, true) => "제작 가능",
                    (true, false) => "자원 모자람",
                }),
            ),
            ("selected", Value::Bool(view.recipe == Some(n))),
        ])
    });
    m.set_list("recipes", rows.collect());

    let picked = view.recipe.and_then(|n| items.get(n));
    m.set("craft_picked", Value::Bool(picked.is_some()));
    m.set("craft_item", text(picked.map_or("", |i| &i.name)));
    m.set(
        "craft_item_icon",
        picked.map_or_else(|| image("blank"), Item::picture),
    );
    m.set(
        "craft_item_text",
        Value::Text(picked.map_or_else(String::new, Item::about)),
    );
    m.set(
        "craft_can",
        Value::Bool(picked.is_some_and(|i| nest.can_make(i))),
    );
    // 가진 장비면 만드는 자리에서 입고 벗는다
    let mine = picked.filter(|i| i.effect.slot().is_some() && shop.count(&i.id) > 0);
    let on = mine.is_some_and(|i| shop.wears(i));
    m.set("craft_wear", Value::Bool(mine.is_some() && !on));
    m.set("craft_worn", Value::Bool(on));
    m.set("craft_new", Value::Bool(picked.is_some() && mine.is_none()));
    m.set(
        "craft_blocked",
        Value::Bool(mine.is_none() && !picked.is_some_and(|i| nest.can_make(i))),
    );
    m.set(
        "craft_repeat",
        Value::Bool(picked.is_some_and(|i| i.effect.slot().is_none())),
    );
    m.set(
        "craft_time",
        Value::Text(picked.map_or_else(String::new, |i| format!("{:.0}초", time(i)))),
    );
    m.set(
        "craft_note",
        Value::Text(picked.map_or_else(String::new, |i| {
            let have = shop.count(&i.id);
            let why = if !shop.room(i) {
                " · 더 지닐 수 없습니다"
            } else if !nest.affords(&i.cost) {
                " · 자원이 모자랍니다"
            } else {
                ""
            };
            if i.effect.slot().is_some() && have == 0 {
                return why.trim_start_matches(" · ").to_owned();
            }
            format!("가진 수 {have} / {}{why}", i.carry)
        })),
    );
    let costs = picked.into_iter().flat_map(|i| &i.cost).map(|(id, need)| {
        let have = nest.amount(id);
        let name = table.and_then(|t| t.resource(id)).map_or("", |r| &r.name);
        row(vec![
            ("name", text(name)),
            ("icon", icon("res", id)),
            ("need", int(*need)),
            ("have", int(have)),
            ("enough", Value::Bool(have >= *need)),
        ])
    });
    m.set_list("craft_costs", costs.collect());

    let mut now = None;
    let rows = shop.orders.iter().enumerate().filter_map(|(n, o)| {
        let i = table?.item(&o.item)?;
        let working = o.done.is_some();
        if working {
            now = Some(i.name.as_str());
        }
        Some(row(vec![
            ("id", int(n as u32 + 1)),
            ("name", text(&i.name)),
            ("icon", i.picture()),
            (
                "left",
                Value::Text(o.left.map_or(String::from("계속"), |n| format!("{n}개"))),
            ),
            ("ratio", Value::ratio(o.done.unwrap_or(0.0) / time(i))),
            ("working", Value::Bool(working)),
            ("waiting", Value::Bool(!working && !nest.can_make(i))),
            ("selected", Value::Bool(view.order == Some(n))),
        ]))
    });
    m.set_list("craft_queue", rows.collect());
    m.set("queue_count", int(shop.orders.len() as u32));
    m.set("queue_limit", int(ORDERS as u32));
    m.set("maker_name", text("제조 비서"));
    m.set("maker_icon", image("comp_maker"));
    let waiting = now.is_none() && !shop.orders.is_empty();
    // 자원이 있는데도 멈췄으면 가진 것이 가득 찬 것이다
    let poor = shop.orders.iter().any(|o| {
        let i = table.and_then(|t| t.item(&o.item));
        i.is_some_and(|i| shop.room(i))
    });
    m.set(
        "maker_text",
        Value::Text(match now {
            Some(name) => format!("{name} 만드는 중"),
            None if waiting && poor => String::from("자원을 기다리는 중"),
            None if waiting => String::from("다 채워 두었습니다"),
            None => String::from("맡긴 일이 없습니다"),
        }),
    );
    m.set("maker_waiting", Value::Bool(waiting));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nest::tests::table;

    fn nest(t: &NestTable, stock: u32) -> Nest {
        let mut n = Nest::default();
        n.settle(t);
        n.grant(t, stock);
        n
    }

    #[test]
    fn making_costs_resources_and_stops_at_what_you_can_carry() {
        let t = table();
        let i = &t.items[0];
        assert!(!nest(&t, 0).make(i));
        let mut n = nest(&t, 200);
        let (res, cost) = i.cost.iter().next().unwrap();
        let mut made = 0;
        while n.make(i) {
            made += 1;
        }
        assert_eq!((made, n.shop.count(&i.id)), (i.carry - i.start, i.carry));
        assert_eq!(n.amount(res), 200 - cost * made);
        assert!(n.shop.take(&i.id) && n.can_make(i));
    }

    /// 장비는 하나만 만들고, 처음 것은 저절로 입고, 벗으면 기본으로 돌아간다.
    #[test]
    fn gear_is_made_once_worn_by_slot_and_kept_in_a_save() {
        let t = table();
        let of = |slot: &str| -> Vec<&Item> {
            let fits = |i: &&Item| i.effect.slot() == Some(slot);
            t.items.iter().filter(fits).collect()
        };
        let mut n = nest(&t, 0);
        assert_eq!(n.shop.rig(&t), Rig::default());
        assert!(!n.shop.wear(of("shield")[0]), "없는 것은 못 입는다");
        for slot in ["jump_pack", "grapple", "shield"] {
            let pair = of(slot);
            assert!(pair.len() >= 2, "{slot}");
            n.grant(&t, 200);
            assert!(n.make(pair[0]) && !n.make(pair[0]));
            assert!(n.shop.wears(pair[0]));
            // 비서도 만든다 — 입고 있던 것은 그대로
            assert!(n.shop.order_gear(pair[1]) && !n.shop.order_gear(pair[1]));
            n.grant(&t, 200);
            n.work(&t, 0.1);
            n.work(&t, pair[1].time);
            assert!(n.shop.count(&pair[1].id) == 1 && n.shop.wears(pair[0]));
            assert!(!n.shop.order_gear(pair[1]), "이미 있다");
            assert!(n.shop.wear(pair[1]) && !n.shop.wears(pair[0]));
        }
        let rig = n.shop.rig(&t);
        assert!(rig.shield.is_some() && rig.jumps != 0 && rig.range != 1.0);
        let mut back: Nest = serde_json::from_str(&serde_json::to_string(&n).unwrap()).unwrap();
        back.settle(&t);
        assert_eq!(back.shop.rig(&t), rig);
        assert!(back.shop.wear(of("shield")[1]));
        assert!(back.shop.rig(&t).shield.is_none());
    }

    #[test]
    fn the_maker_goes_down_the_list_and_skips_what_must_wait() {
        let t = table();
        let (a, b) = (&t.items[0], &t.items[1]);
        let mut n = nest(&t, 0);
        assert!(n.shop.order(&a.id, false) && n.shop.order(&b.id, true));
        assert!(n.shop.order(&a.id, false), "같은 것은 수가 는다");
        assert!(!n.shop.order(&b.id, true), "계속은 한 번만");
        assert_eq!((n.shop.orders.len(), n.shop.orders[0].left), (2, Some(2)));
        assert_eq!(n.work(&t, 1.0), Made::default(), "자원이 없으면 기다린다");
        // 둘째 것의 자원만 있다
        for (id, c) in &b.cost {
            n.fund(id, *c);
        }
        assert!(b.cost.keys().any(|k| !a.cost.contains_key(k)));
        assert!(!n.affords(&a.cost));
        let first = n.work(&t, 0.5);
        assert!(first.started && n.shop.orders[1].done == Some(0.5));
        assert_eq!(
            n.amount(b.cost.keys().next().unwrap()),
            0,
            "시작할 때 치른다"
        );
        // 그 사이 첫째 것의 자원이 와도 시작한 것을 끝낸다
        n.grant(&t, 100);
        assert_eq!(n.work(&t, b.time).finished.as_deref(), Some(&*b.name));
        assert_eq!(n.shop.count(&b.id), b.start + 1);
        n.work(&t, 0.1);
        assert!(n.shop.orders[0].done.is_some());
        // 다 만들면 줄이 사라지고, 계속은 가득 찰 때까지 만든 뒤 기다린다
        for _ in 0..600 {
            n.work(&t, 1.0);
        }
        assert_eq!(n.shop.orders.len(), 1);
        assert_eq!(n.shop.count(&b.id), b.carry);
        assert_eq!(n.shop.count(&a.id), (a.start + 2).min(a.carry));
        assert!(
            n.shop.take(&b.id) && n.work(&t, 0.1).started,
            "쓰면 다시 채운다"
        );
    }

    #[test]
    fn cancelling_gives_the_price_back_and_orders_survive_a_save() {
        let t = table();
        let i = &t.items[0];
        let mut n = nest(&t, 50);
        n.shop.order(&i.id, false);
        n.work(&t, 1.0);
        let mut back: Nest = serde_json::from_str(&serde_json::to_string(&n).unwrap()).unwrap();
        back.settle(&t);
        assert_eq!(back, n);
        assert!(back.cancel(&t, 0) && !back.cancel(&t, 0));
        assert!(i.cost.keys().all(|k| back.amount(k) == 50));
        // 표에서 사라진 물건의 주문은 지운다. 예전 저장에는 제작이 없다
        let mut less = NestTable::clone(&t);
        less.items.remove(0);
        n.settle(&less);
        assert!(n.shop.orders.is_empty());
        let mut old: Nest = serde_json::from_str("{}").unwrap();
        old.settle(&t);
        assert_eq!(old.shop.count(&i.id), i.start);
    }
}
