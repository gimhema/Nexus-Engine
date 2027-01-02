//! 보관함 · 분해 · 부품 · 조합 화면 — 고른 것([`Armory`])과 화면에 줄 값.
//!
//! 화면은 UI 디자이너가 그렸고(`ui_samples/weapon_system`) 값의 이름은 `WEAPON_UI_REQUIREMENTS.md` 에 있다.
//! 규칙은 `loot.rs`·`parts.rs`, 이벤트를 받아 규칙을 부르는 것은 `app.rs`.

use crate::game_ui::{card, image, picture};
use crate::loot::{Arsenal, BASE_SLOTS, Item, LootTable, STASH_MAX};
use crate::parts::{FUSE, MAX_TIER, PRESETS, Part, PartSlot};
use crate::sim::tools;
use crate::spec::{Element, Rarity, WeaponSpec};
use crate::traits::SLOTS_MAX;
use nexus_ui::{Row, UiEvent, Value, ValueMap};

/// 이 화면들이 열려 있을 때만 값을 채운다.
pub const SCREENS: [&str; 14] = [
    "saves",
    "tools",
    "new_game",
    "map",
    "inventory",
    "dismantle",
    "weapon_mod",
    "loadout",
    "traits",
    "mission",
    "nest",
    "craft",
    "rest",
    "ship",
];
/// 보관함 한 쪽의 칸 수 (8 × 5).
const PAGE: usize = 40;
/// 부품 한 쪽의 줄 수.
const PARTS_PAGE: usize = 8;
/// 달라지는 수치의 줄 수.
const STATS: usize = 6;
const SORTS: [&str; 3] = ["최근 순", "등급 순", "종류 순"];

/// 화면에서 누른 것.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Select(u64),
    /// 0 부터.
    EquipTo(usize),
    Page(i64),
    Filter(i64),
    Sort(i64),
    Lock,
    AskDismantle,
    Dismantle,
    OpenMod,
    Slot(usize),
    Part(i64),
    PartsPage(i64),
    Attach,
    Detach,
    Fuse,
    Craft,
    Preset(usize),
    ApplyPreset,
    SavePreset,
    /// 특성 표의 몇째 (0 부터).
    Invest(usize),
    Respec,
    /// 특성 화면에서 펼칠 계열 (0 부터).
    TraitLine(usize),
    /// 액티브 칸 (0 부터) — 둘을 이어 누르면 차례를 바꾼다.
    ActiveSlot(usize),
    /// 전투 비서의 속성을 다음 것으로.
    HelperElement,
    /// 도구 — `TOOLS` 의 몇째(0 부터)의 종류, 그리고 속성을 다음 것으로.
    ToolMode(usize),
    ToolElement,
    /// 함선 — 자리·모듈·워프 지원기는 0 부터.
    Pad(usize),
    Module(usize),
    PlaceModule,
    RemoveModule,
    RepairModule,
    BuildModule,
    Rest,
    Warp(usize),
    /// 제작 — 물건·주문은 0 부터.
    Recipe(usize),
    MakeItem,
    Queue,
    QueueRepeat,
    /// 만든 장비를 입거나 벗는다.
    Wear,
    Order(usize),
    OrderUp,
    OrderCancel,
    /// 함선 확장 — 0 부터.
    Upgrade(usize),
    BuyUpgrade,
}

impl Act {
    #[must_use]
    pub fn parse(ev: &UiEvent) -> Option<Self> {
        let int = || ev.args.first().and_then(Value::as_f64).map(|v| v as i64);
        let index = || usize::try_from(int()? - 1).ok();
        Some(match ev.name.as_str() {
            "select_stash" => Self::Select(u64::try_from(int()?).ok()?),
            "equip_to_slot" => Self::EquipTo(index()?),
            "stash_page_step" => Self::Page(int()?),
            "cycle_stash_filter" => Self::Filter(int()?),
            "cycle_stash_sort" => Self::Sort(int()?),
            "toggle_lock" => Self::Lock,
            "dismantle_ask" => Self::AskDismantle,
            "dismantle_confirm" => Self::Dismantle,
            "open_mod" => Self::OpenMod,
            "select_mod_slot" => Self::Slot(index()?),
            "select_part" => Self::Part(int()?),
            "parts_page_step" => Self::PartsPage(int()?),
            "attach_part" => Self::Attach,
            "detach_part" => Self::Detach,
            "fuse_parts" => Self::Fuse,
            "craft_part" => Self::Craft,
            "select_preset" => Self::Preset(index()?),
            "apply_preset" => Self::ApplyPreset,
            "save_preset" => Self::SavePreset,
            "invest_trait" => Self::Invest(usize::try_from(int()?).ok()?),
            "respec_traits" => Self::Respec,
            "select_trait_line" => Self::TraitLine(index()?),
            "select_active" => Self::ActiveSlot(index()?),
            "cycle_helper_element" => Self::HelperElement,
            "cycle_tool" => Self::ToolMode(index()?),
            "cycle_tool_element" => Self::ToolElement,
            "select_pad" => Self::Pad(index()?),
            "select_module" => Self::Module(index()?),
            "place_module" => Self::PlaceModule,
            "remove_module" => Self::RemoveModule,
            "repair_module" => Self::RepairModule,
            "build_module" => Self::BuildModule,
            "select_recipe" => Self::Recipe(index()?),
            "craft_now" => Self::MakeItem,
            "queue_add" => Self::Queue,
            "queue_repeat" => Self::QueueRepeat,
            "wear_gear" => Self::Wear,
            "select_order" => Self::Order(index()?),
            "order_up" => Self::OrderUp,
            "order_cancel" => Self::OrderCancel,
            "select_upgrade" => Self::Upgrade(index()?),
            "buy_upgrade" => Self::BuyUpgrade,
            "rest" => Self::Rest,
            "warp_to" => Self::Warp(index()?),
            _ => return None,
        })
    }
}

/// 화면에서 고른 것.
#[derive(Clone, Debug, Default)]
pub struct Armory {
    /// 고른 무기의 이름표 (0 = 없음).
    pub picked: u64,
    page: usize,
    filter: Option<Element>,
    sort: usize,
    pub slot: PartSlot,
    pub part: Option<Part>,
    parts_page: usize,
    pub preset: Option<usize>,
    /// 특성 화면에서 펼친 계열.
    pub trait_line: usize,
    /// 차례를 바꾸려고 고른 액티브 칸.
    pub active: Option<usize>,
    pub nest: crate::nest::View,
    /// 출격 화면에서 고른 지역.
    pub mission: Option<usize>,
    /// 새 게임 화면에서 고른 무기 — `LootTable::bodies` 의 번호, 고른 차례.
    pub starters: Vec<usize>,
    /// 고를 수 있는 난이도와 새 게임 화면에서 고른 것.
    pub difficulties: crate::difficulty::Difficulties,
    pub difficulty: usize,
    /// 이어 할 수 있는 저장이 있다.
    pub saved: bool,
    /// 불러오기 화면의 목록과 고른 것.
    pub saves: crate::saves::View,
}

fn step(at: usize, by: i64, len: usize) -> usize {
    (at as i64 + by).rem_euclid(len.max(1) as i64) as usize
}

fn turn(at: usize, by: i64, pages: usize) -> usize {
    (at as i64 + by).clamp(0, pages.max(1) as i64 - 1) as usize
}

fn pages(n: usize, per: usize) -> usize {
    n.div_ceil(per).max(1)
}

fn text(v: &str) -> Value {
    Value::Text(v.to_owned())
}

fn int(v: usize) -> Value {
    Value::Int(v as i64)
}

fn row<const N: usize>(fields: [(&str, Value); N]) -> Row {
    fields.map(|(k, v)| (k.to_owned(), v)).into()
}

impl Armory {
    /// 거르고 줄 세운 무기 — `(무기, 들고 있음)`.
    fn listed<'a>(&self, a: &'a Arsenal, table: &LootTable) -> Vec<(&'a Item, bool)> {
        let mut all: Vec<_> = a
            .equipped
            .iter()
            .map(|i| (i, true))
            .chain(a.stash.iter().map(|i| (i, false)))
            .filter(|(i, _)| self.filter.is_none_or(|e| e == i.element))
            .filter_map(|(i, held)| Some((table.order(&i.base)?, i, held)))
            .collect();
        all.sort_by_key(|(kind, i, _)| {
            use std::cmp::Reverse;
            match self.sort {
                1 => (Reverse(i.rarity as u64), 0, Reverse(i.uid)),
                2 => (Reverse(0), *kind, Reverse(i.uid)),
                _ => (Reverse(0), 0, Reverse(i.uid)),
            }
        });
        all.into_iter().map(|(_, i, held)| (i, held)).collect()
    }

    /// 고른 칸에 맞는 부품 — `(부품, 가진 수, 끼워짐)`. 높은 단계부터.
    fn fitting(&self, a: &Arsenal, table: &LootTable) -> Vec<(Part, u32, bool)> {
        let on = a.find(self.picked).and_then(|i| i.parts.get(&self.slot));
        let mut all: Vec<Part> = a.parts.iter().map(|s| s.part.clone()).collect();
        // 만들 수 있는 1단계는 가진 것이 없어도 보인다
        let craftable = (0..table.parts.parts.len()).filter(|_| table.parts.craft_cost > 0);
        all.extend(craftable.filter_map(|i| table.parts.by_number(i as i64 * 10 + 1)));
        all.extend(on.cloned());
        all.retain(|p| table.parts.row(p).is_some_and(|r| r.slot == self.slot));
        all.sort_by_key(|p| {
            let n = table.parts.number(p).unwrap_or(0);
            (n / 10, std::cmp::Reverse(p.tier))
        });
        all.dedup();
        all.into_iter()
            .map(|p| (a.part_count(&p), on == Some(&p), p))
            .map(|(n, on, p)| (p, n, on))
            .collect()
    }

    /// 보관함을 연다 — 고른 것이 없으면 `held` 를 고른다.
    pub fn open(&mut self, a: &Arsenal, held: usize) {
        if a.find(self.picked).is_none() {
            self.picked = a.equipped.get(held).map_or(0, |i| i.uid);
        }
    }

    /// 시작 무기를 고르거나 뺀다. 이미 다 골랐으면 `false`.
    pub fn pick_starter(&mut self, i: usize, table: &LootTable) -> bool {
        if let Some(at) = self.starters.iter().position(|p| *p == i) {
            self.starters.remove(at);
            return true;
        }
        let room = i < table.bodies().len() && self.starters.len() < table.picks();
        if room {
            self.starters.push(i);
        }
        room
    }

    fn fill_starters(&self, m: &mut ValueMap, table: &LootTable) {
        let rows = table.bodies().iter().enumerate().map(|(i, w)| {
            let shots = if w.pellets > 1 {
                format!("{}×{}", w.damage, w.pellets)
            } else {
                w.damage.to_string()
            };
            let line = format!(
                "피해 {shots} · 초당 {}발 · 탄창 {} · {:.0}m",
                w.fire_rate, w.magazine, w.range
            );
            let at = self.starters.iter().position(|p| *p == i);
            row([
                ("slot", int(i + 1)),
                ("name", text(&w.name)),
                ("text", Value::Text(line)),
                ("icon", image(picture(&w.model))),
                ("element_icon", image(w.element.icon())),
                ("selected", Value::Bool(at.is_some())),
                (
                    "order",
                    Value::Text(at.map_or_else(String::new, |n| format!("{}번 칸", n + 1))),
                ),
            ])
        });
        m.set_list("starters", rows.collect());
        let (n, need) = (self.starters.len(), table.picks());
        m.set(
            "starter_count",
            Value::Text(format!("고른 무기 {n} / {need}")),
        );
        m.set("starter_ready", Value::Bool(n == need));
        m.set("new_game_saved", Value::Bool(self.saved));
    }

    /// 도구 화면 — 찍지 않은 도구도 보이되 고를 수 없다.
    fn fill_tools(m: &mut ValueMap, a: &Arsenal, table: &LootTable) {
        let mine = a.tools(&table.traits);
        let rows = tools::TOOLS.iter().enumerate().map(|(i, t)| {
            let own = mine.iter().find(|l| l.tool.id == t.id);
            let mode = &t.modes[own.map_or(0, |l| l.mode)];
            let known = |x: &&crate::traits::Trait| x.effect.as_deref() == Some(t.id);
            let name = table.traits.traits.iter().find(known);
            row([
                ("id", int(i + 1)),
                ("name", text(name.map_or(t.id, |x| &x.name))),
                (
                    "icon",
                    image(crate::slots::art(&[
                        &format!("mode_{}", mode.id),
                        &format!("tool_{}", t.id),
                    ])),
                ),
                ("mode", text(if own.is_some() { mode.label } else { "" })),
                (
                    "text",
                    text(if own.is_some() {
                        mode.text
                    } else {
                        "특성에서 찍으면 쓸 수 있습니다"
                    }),
                ),
                ("on", Value::Bool(own.is_some())),
            ])
        });
        m.set_list("tools", rows.collect());
        m.set("tools_on", Value::Bool(!mine.is_empty()));
        m.set(
            "tool_element_label",
            text(tools::element_label(a.tool_element)),
        );
        let note = if a.perks(&table.traits).blueprints {
            "도구를 누르면 종류가 바뀝니다"
        } else {
            "「개조 도면」을 찍으면 종류를 바꿀 수 있습니다"
        };
        m.set("tools_note", text(note));
    }

    /// 고르기만 하는 것들. 가진 것을 바꾸는 것은 `app.rs` 가 한다.
    pub fn browse(&mut self, act: Act, a: &mut Arsenal, table: &LootTable) {
        match act {
            Act::Select(uid) => {
                if let Some(i) = a.find_mut(uid) {
                    i.fresh = false;
                    self.picked = uid;
                    self.part = None;
                }
            }
            Act::Page(by) => {
                self.page = turn(self.page, by, pages(self.listed(a, table).len(), PAGE));
            }
            Act::Filter(by) => {
                let at = self
                    .filter
                    .and_then(|e| Element::ALL.iter().position(|x| *x == e))
                    .map_or(0, |i| i + 1);
                self.filter = step(at, by, Element::ALL.len() + 1)
                    .checked_sub(1)
                    .map(|i| Element::ALL[i]);
                self.page = 0;
            }
            Act::Sort(by) => {
                self.sort = step(self.sort, by, SORTS.len());
                self.page = 0;
            }
            Act::Slot(i) => {
                if let Some(slot) = PartSlot::ALL.get(i) {
                    self.slot = *slot;
                    self.part = None;
                    self.parts_page = 0;
                }
            }
            Act::Part(n) => self.part = table.parts.by_number(n),
            Act::PartsPage(by) => {
                let n = pages(self.fitting(a, table).len(), PARTS_PAGE);
                self.parts_page = turn(self.parts_page, by, n);
            }
            Act::TraitLine(i) if i < table.traits.lines.len() => self.trait_line = i,
            Act::Preset(i) => self.preset = Some(i).filter(|i| *i < PRESETS),
            _ => {}
        }
    }

    /// 화면의 값을 채운다. `held` 는 손에 든 칸.
    pub fn fill(&self, m: &mut ValueMap, a: &Arsenal, table: &LootTable, held: usize, might: f32) {
        let picked = a.find(self.picked).filter(|i| table.build(i).is_some());
        let spec = picked.and_then(|i| table.build(i));
        let is_held = |i: &Item| a.equipped.iter().any(|e| e.uid == i.uid);
        self.fill_stash(m, a, table, held);
        self.fill_starters(m, table);
        self.difficulties.fill(m, self.difficulty, &a.difficulty);
        self.saves.fill(m, &self.difficulties);
        Self::fill_tools(m, a, table);
        // 비서의 속성 — 쓰는 특전을 찍었을 때만 고른다
        let perks = a.perks(&table.traits);
        m.set(
            "helper_element_on",
            Value::Bool(perks.rounds > 0.0 || perks.aid.0 > 0.0 || a.trait_rank("focus") > 0),
        );
        m.set(
            "helper_element_label",
            text(crate::sim::tactics::chosen(a.helper_element).label()),
        );
        m.set("stash_selected", Value::Bool(picked.is_some()));
        m.set(
            "stash_locked",
            Value::Bool(picked.is_some_and(|i| i.locked)),
        );
        m.set(
            "stash_can_dismantle",
            Value::Bool(picked.is_some_and(|i| !i.locked && !is_held(i))),
        );

        let mine = a.equipped.get(held).and_then(|i| table.build(i));
        let full = |i: &Item, w: &WeaponSpec, than: Option<&WeaponSpec>| {
            let mut c = card(w, than, Some(table), might);
            c.insert(String::from("locked"), Value::Bool(i.locked));
            c.insert(String::from("equipped"), Value::Bool(is_held(i)));
            c
        };
        let new = picked.zip(spec.as_ref());
        m.set_list(
            "card_new",
            new.map(|(i, w)| full(i, w, mine.as_ref()))
                .into_iter()
                .collect(),
        );
        let own = a.equipped.get(held).zip(mine.as_ref());
        m.set_list(
            "card_mine",
            own.map(|(i, w)| full(i, w, None)).into_iter().collect(),
        );

        let name = spec.as_ref().map_or("", |w| &w.name);
        let rarity = picked.map_or(Rarity::Common, |i| i.rarity);
        m.set(
            "dismantle_name",
            Value::Text(format!("[{}] {name}", rarity.label())),
        );
        m.set("dismantle_warn", Value::Bool(rarity == Rarity::Legendary));
        let (materials, part) = picked.map_or((0, None), |i| a.salvage(i, table));
        let mut rewards = vec![row([
            ("name", text("공용 재료")),
            ("icon", image("mat_common")),
            ("count", int(materials as usize)),
        ])];
        rewards.extend(part.map(|p| {
            row([
                ("name", Value::Text(table.parts.name(&p))),
                ("icon", image(slot_icon(table, &p))),
                ("count", Value::Int(1)),
            ])
        }));
        m.set_list("dismantle_rewards", rewards);

        m.set("mod_weapon_name", text(name));
        self.fill_parts(m, a, table, picked, might);
        self.fill_presets(m, a, table);
    }

    fn fill_stash(&self, m: &mut ValueMap, a: &Arsenal, table: &LootTable, held: usize) {
        let listed = self.listed(a, table);
        let count = pages(listed.len(), PAGE);
        let page = self.page.min(count - 1);
        m.set("materials", int(a.materials as usize));
        m.set("stash_count", int(a.stash.len()));
        m.set("stash_max", int(STASH_MAX));
        m.set("stash_page", int(page + 1));
        m.set("stash_pages", int(count));
        m.set(
            "stash_filter_label",
            text(self.filter.map_or("모든 속성", Element::label)),
        );
        m.set("stash_sort_label", text(SORTS[self.sort]));
        let cells = listed.iter().skip(page * PAGE).take(PAGE);
        m.set_list(
            "stash",
            cells
                .map(|(i, held)| {
                    row([
                        ("id", Value::Int(i.uid as i64)),
                        ("icon", image(picture(table.model(&i.base)))),
                        ("element_icon", image(i.element.icon())),
                        ("rarity_strip", image(i.rarity.strip())),
                        ("selected", Value::Bool(i.uid == self.picked)),
                        ("locked", Value::Bool(i.locked)),
                        ("equipped", Value::Bool(*held)),
                        ("fresh", Value::Bool(i.fresh)),
                    ])
                })
                .collect(),
        );
        let slots = (0..SLOTS_MAX).map(|n| {
            let item = a.equipped.get(n);
            let w = item.and_then(|i| table.build(i));
            let locked = n >= a.capacity;
            let empty = if locked && n >= BASE_SLOTS {
                "특성으로 열림"
            } else {
                "빈 칸"
            };
            row([
                ("slot", int(n + 1)),
                ("name", text(w.as_ref().map_or(empty, |w| &w.name))),
                ("filled", Value::Bool(w.is_some())),
                ("locked", Value::Bool(locked)),
                ("selected", Value::Bool(n == held && w.is_some())),
                (
                    "icon",
                    image(w.as_ref().map_or("blank", |w| picture(&w.model))),
                ),
                (
                    "element_icon",
                    image(item.map_or("blank", |i| i.element.icon())),
                ),
                (
                    "rarity_strip",
                    image(item.map_or("blank", |i| i.rarity.strip())),
                ),
            ])
        });
        m.set_list("equip_slots", slots.collect());
    }

    fn fill_parts(
        &self,
        m: &mut ValueMap,
        a: &Arsenal,
        table: &LootTable,
        picked: Option<&Item>,
        might: f32,
    ) {
        let none = crate::parts::Fitted::new();
        let on = picked.map_or(&none, |i| &i.parts);
        let slots = PartSlot::ALL.iter().enumerate().map(|(n, s)| {
            let p = on.get(s);
            let name = p.and_then(|p| table.parts.row(p)).map(|r| r.name.as_str());
            row([
                ("slot", int(n + 1)),
                ("slot_name", text(s.label())),
                ("slot_icon", image(s.icon())),
                ("part_name", text(name.unwrap_or("비어 있음"))),
                ("tier", int(p.map_or(0, |p| p.tier as usize))),
                ("filled", Value::Bool(p.is_some())),
                ("tier2", Value::Bool(p.is_some_and(|p| p.tier >= 2))),
                ("tier3", Value::Bool(p.is_some_and(|p| p.tier >= 3))),
                ("tier4", Value::Bool(p.is_some_and(|p| p.tier >= 4))),
                ("tier5", Value::Bool(p.is_some_and(|p| p.tier >= 5))),
                ("selected", Value::Bool(*s == self.slot)),
            ])
        });
        m.set_list("mod_slots", slots.collect());

        let fitting = self.fitting(a, table);
        let count = pages(fitting.len(), PARTS_PAGE);
        let page = self.parts_page.min(count - 1);
        m.set("parts_page", int(page + 1));
        m.set("parts_pages", int(count));
        let rows = fitting.iter().skip(page * PARTS_PAGE).take(PARTS_PAGE);
        m.set_list(
            "parts",
            rows.map(|(p, n, on)| {
                let (good, bad) = table.parts.texts(p);
                row([
                    ("id", Value::Int(table.parts.number(p).unwrap_or(0))),
                    ("name", text(table.parts.row(p).map_or("", |r| &r.name))),
                    ("icon", image(slot_icon(table, p))),
                    ("tier", int(p.tier as usize)),
                    ("good", Value::Text(good)),
                    ("bad", Value::Text(bad)),
                    ("count", int(*n as usize)),
                    ("selected", Value::Bool(self.part.as_ref() == Some(p))),
                    ("equipped", Value::Bool(*on)),
                ])
            })
            .collect(),
        );

        let part = self.part.as_ref();
        let have = part.map_or(0, |p| a.part_count(p));
        let can = part.is_some_and(|p| have > 0 && on.get(&self.slot) != Some(p));
        m.set("part_selected", Value::Bool(part.is_some()));
        m.set("part_can_attach", Value::Bool(picked.is_some() && can));
        m.set("part_can_detach", Value::Bool(on.contains_key(&self.slot)));
        let cost = table.parts.craft_cost;
        m.set(
            "craft_name",
            Value::Text(
                match part.and_then(|p| table.parts.row(p)).filter(|_| cost > 0) {
                    Some(r) => format!("{} 1단계", r.name),
                    None => String::from("만들 부품을 고르세요"),
                },
            ),
        );
        m.set(
            "craft_text",
            Value::Text(format!("공용 재료 {cost} · 보유 {}", a.materials)),
        );
        let craft = part.is_some() && cost > 0 && a.materials >= cost;
        m.set("craft_ready", Value::Bool(craft));
        let ready = part.is_some_and(|p| p.tier < MAX_TIER) && have >= FUSE;
        m.set("fuse_ready", Value::Bool(ready));
        m.set("fuse_have", int(have as usize));
        m.set("fuse_two", Value::Bool(have >= 2));
        m.set(
            "fuse_text",
            Value::Text(match part {
                None => String::from("합칠 부품을 고르세요"),
                Some(p) if p.tier >= MAX_TIER => String::from("가장 높은 단계입니다"),
                Some(p) => format!("{} {FUSE}개 → {}단계 1개", table.parts.name(p), p.tier + 1),
            }),
        );
        // 아직 없는 부품도 만들기 전에 견줘 볼 수 있다
        let now = picked.and_then(|i| table.build(i));
        let then = picked.zip(part).and_then(|(i, p)| {
            let mut i = i.clone();
            i.parts.insert(self.slot, p.clone());
            table.build(&i)
        });
        let rows = now.map(|n| changes(&n, then.as_ref().unwrap_or(&n), might));
        m.set_list("mod_stats", rows.unwrap_or_default());
    }

    fn fill_presets(&self, m: &mut ValueMap, a: &Arsenal, table: &LootTable) {
        let now = a.as_preset();
        let rows = (0..PRESETS).map(|n| {
            let p = a.preset(n);
            let names: Vec<String> = p
                .iter()
                .flat_map(|p| &p.weapons)
                .map(|w| {
                    let item = a.find(w.uid).and_then(|i| table.build(i));
                    item.map_or_else(|| String::from("(없음)"), |w| w.name)
                })
                .collect();
            row([
                ("id", int(n + 1)),
                ("name", Value::Text(format!("조합 {}", n + 1))),
                (
                    "summary",
                    Value::Text(if p.is_some() {
                        names.join(" · ")
                    } else {
                        String::from("비어 있음")
                    }),
                ),
                ("filled", Value::Bool(p.is_some())),
                ("selected", Value::Bool(self.preset == Some(n))),
                ("active", Value::Bool(p == Some(&now))),
            ])
        });
        m.set_list("presets", rows.collect());
        m.set("preset_selected", Value::Bool(self.preset.is_some()));
        let missing = self
            .preset
            .and_then(|n| a.preset(n))
            .is_some_and(|p| p.weapons.iter().any(|w| a.find(w.uid).is_none()));
        m.set("preset_missing", Value::Bool(missing));
    }
}

fn slot_icon(table: &LootTable, p: &Part) -> &'static str {
    table.parts.row(p).map_or("blank", |r| r.slot.icon())
}

/// 지금과 바꾼 뒤의 수치 — 앞의 넷은 늘, 나머지는 달라진 것부터.
fn changes(now: &WeaponSpec, then: &WeaponSpec, might: f32) -> Vec<Row> {
    type Read = fn(&WeaponSpec) -> f32;
    /// 이름 · 값 · 커지면 좋은가 · 적는 법.
    type Line = (&'static str, Read, bool, fn(f32) -> String);
    let percent: fn(f32) -> String = |v| format!("{:.0}%", v * 100.0);
    let lines: [Line; 10] = [
        ("피해", |w| w.damage as f32, true, |v| format!("{v:.0}")),
        ("연사", |w| w.fire_rate, true, |v| format!("{v:.1} /초")),
        (
            "장탄",
            |w| w.magazine as f32,
            true,
            |v| match v as u32 {
                0 => String::from("무한"),
                n => n.to_string(),
            },
        ),
        ("장전", |w| w.reload_seconds, false, |v| format!("{v:.1}초")),
        ("사거리", |w| w.range, true, |v| format!("{v:.0}m")),
        ("퍼짐", |w| w.spread_deg, false, |v| format!("{v:.1}도")),
        ("정조준 퍼짐", |w| w.tune.aim_spread, false, percent),
        ("정조준 속도", |w| w.tune.aim_speed, true, percent),
        ("반동", |w| w.tune.recoil, false, percent),
        (
            "교체",
            |w| crate::sim::SWITCH_TIME + w.tune.switch,
            false,
            |v| format!("{v:.2}초"),
        ),
    ];
    let moved = |l: &Line| (l.1(now) - l.1(then)).abs() > 1e-4;
    let mut order: Vec<&Line> = lines.iter().collect();
    order[4..].sort_by_key(|l| !moved(l));
    order
        .into_iter()
        .take(STATS)
        .map(|l| {
            let (name, read, up, show) = l;
            // 피해는 지금 레벨로 실제 들어가는 값
            let k = if *name == "피해" { might } else { 1.0 };
            let better = (read(then) > read(now)) == *up;
            row([
                ("name", text(name)),
                ("before", Value::Text(show(read(now) * k))),
                ("after", Value::Text(show(read(then) * k))),
                (
                    "mark",
                    image(match (moved(l), better) {
                        (false, _) => "mark_same",
                        (true, true) => "mark_up",
                        (true, false) => "mark_down",
                    }),
                ),
            ])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loot::tests::table;

    #[test]
    fn filters_sorts_and_pages_cover_every_weapon_once() {
        let t = table();
        let mut a = Arsenal::new(&t);
        let mut seed = 5;
        for _ in 0..90 {
            let item = t.roll(Rarity::Common, &mut || crate::sim::next_f32(&mut seed));
            a.take(item).unwrap();
        }
        let mut s = Armory::default();
        assert_eq!(s.listed(&a, &t).len(), 93);
        s.browse(Act::Sort(1), &mut a, &t);
        let by_rarity = s.listed(&a, &t);
        assert!(by_rarity.windows(2).all(|w| w[0].0.rarity >= w[1].0.rarity));
        let mut seen = 0;
        for _ in 0..5 {
            s.browse(Act::Filter(1), &mut a, &t);
            seen += s.listed(&a, &t).len();
        }
        assert_eq!(seen, 93);
        s.browse(Act::Filter(1), &mut a, &t);
        assert_eq!(s.filter, None);
        for want in [1, 2, 2] {
            s.browse(Act::Page(1), &mut a, &t);
            assert_eq!(s.page, want);
        }
        let mut m = ValueMap::default();
        s.fill(&mut m, &a, &t, 0, 1.0);
        use nexus_ui::ValueSource as _;
        assert_eq!(m.list("stash").unwrap().len(), 13);
    }
}
