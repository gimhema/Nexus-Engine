//! 특성 — 레벨마다 받는 포인트로 찍는다. 설계는 `TRAIT_DESIGN.md`.
//!
//! | | |
//! |---|---|
//! | 표 | `<프로젝트>/tables/traits.json`. 없으면 특성이 없는 게임이다 |
//! | 포인트 | `레벨 - 1`. 저장하는 것은 찍은 단계뿐이다 ([`Arsenal::traits`]) |
//! | 줄 | 같은 계열의 윗줄에 쓴 포인트로 열린다. 맨 아랫줄(핵심)은 계열마다 하나만 |
//! | 장비 칸 | 기본 3 + 찍은 칸, 최대 5. 줄면 넘친 무기는 보관함으로 — 가득 차 있어도 잃지 않는다 |
//!
//! 효과의 규칙은 `sim/perks.rs`. `effect` 가 없는 특성은 화면에 「준비 중」으로 나온다.

use std::path::Path;

use nexus_ui::{Row, Value, ValueMap};
use serde::Deserialize;

use crate::loot::{Arsenal, BASE_SLOTS};
use crate::sim::perks::Perks;

const TABLE: &str = "tables/traits.json";
/// 장비 칸의 상한.
pub const SLOTS_MAX: usize = 5;
const ROWS: usize = 4;

/// 코드가 아는 효과.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    /// 장비 칸 +N.
    Slots,
    Switch,
    Holster,
    Embers,
    Warm,
    Steady,
    Cross,
    Sprint,
    Dodge,
    Ghost,
    AirAim,
    Rope,
    AirMoves,
    Leech,
    Venom,
    Quiet,
    Wounds,
    Scrap,
    Stun,
    Combo,
    Frenzy,
    Pulse,
    Meteor,
    Defy,
    Decoy,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Line {
    pub id: String,
    pub name: String,
    pub text: String,
}

/// 특성 하나.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Trait {
    pub id: String,
    pub name: String,
    pub line: String,
    /// 1~4. 4 는 핵심 특성.
    pub row: usize,
    #[serde(default = "one")]
    pub cost: u32,
    /// 단계마다의 값.
    pub by: Vec<f32>,
    /// `{%}` 는 값을 백분율로, `{n}` 은 그대로 넣는다.
    pub text: String,
    /// 마지막 단계에 더 붙는 글과 그 값.
    #[serde(default)]
    pub top: String,
    #[serde(default)]
    pub top_by: f32,
    #[serde(default)]
    pub effect: Option<Effect>,
}

fn one() -> u32 {
    1
}

impl Trait {
    #[must_use]
    pub fn max(&self) -> u32 {
        self.by.len() as u32
    }

    /// `rank` 단계(1 부터)의 설명.
    #[must_use]
    pub fn describe(&self, rank: u32) -> String {
        let put = |text: &str, v: f32| {
            text.replace("{%}", &format!("{}%", (v * 100.0).round()))
                .replace("{n}", &format!("{v}"))
        };
        let v = self.by.get(rank as usize - 1).copied().unwrap_or(0.0);
        let mut text = put(&self.text, v);
        if rank == self.max() {
            text += &put(&self.top, self.top_by);
        }
        text
    }
}

/// 특성 표.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TraitTable {
    /// 줄마다 여는 데 필요한 포인트.
    pub need: [u32; ROWS],
    pub lines: Vec<Line>,
    pub traits: Vec<Trait>,
}

/// 찍을 수 없는 까닭.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Full,
    /// 같은 계열의 다른 핵심 특성을 찍었다.
    Taken,
    /// 윗줄에 포인트가 이만큼 모자란다.
    Row(u32),
    Points,
}

impl TraitTable {
    /// # Errors
    /// 파일이 있는데 읽을 수 없으면.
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
        for (i, t) in self.traits.iter().enumerate() {
            let bad = |why: &str| Err(format!("{} — {why}", t.name));
            if !self.lines.iter().any(|l| l.id == t.line) {
                return bad("없는 계열");
            }
            if !(1..=ROWS).contains(&t.row) {
                return bad("줄은 1~4");
            }
            if t.by.is_empty() || t.cost == 0 {
                return bad("단계와 포인트는 1 이상");
            }
            if self.traits[..i].iter().any(|o| o.id == t.id) {
                return bad("같은 id 가 둘");
            }
        }
        Ok(())
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.traits.is_empty()
    }
}

impl Arsenal {
    #[must_use]
    pub fn trait_rank(&self, id: &str) -> u32 {
        self.traits.get(id).copied().unwrap_or(0)
    }

    fn spent(&self, table: &TraitTable, keep: impl Fn(&Trait) -> bool) -> u32 {
        let rows = table.traits.iter().filter(|t| keep(t));
        rows.map(|t| t.cost * self.trait_rank(&t.id)).sum()
    }

    /// 아직 쓰지 않은 포인트.
    #[must_use]
    pub fn trait_points(&self, table: &TraitTable) -> u32 {
        (self.rank.level - 1).saturating_sub(self.spent(table, |_| true))
    }

    /// 윗줄들에 모자라는 포인트.
    fn short(&self, table: &TraitTable, t: &Trait) -> u32 {
        let above = self.spent(table, |o| o.line == t.line && o.row < t.row);
        table.need[t.row - 1].saturating_sub(above)
    }

    fn rival(&self, table: &TraitTable, t: &Trait) -> bool {
        t.row == ROWS
            && table.traits.iter().any(|o| {
                o.row == ROWS && o.line == t.line && o.id != t.id && self.trait_rank(&o.id) > 0
            })
    }

    /// 한 단계 더 찍을 수 있나.
    ///
    /// # Errors
    /// 찍을 수 없는 까닭.
    pub fn can_invest(&self, table: &TraitTable, t: &Trait) -> Result<(), Refusal> {
        let short = self.short(table, t);
        if self.trait_rank(&t.id) >= t.max() {
            Err(Refusal::Full)
        } else if self.rival(table, t) {
            Err(Refusal::Taken)
        } else if short > 0 {
            Err(Refusal::Row(short))
        } else if self.trait_points(table) < t.cost {
            Err(Refusal::Points)
        } else {
            Ok(())
        }
    }

    /// 표의 `i` 번 특성을 한 단계 찍는다.
    pub fn invest(&mut self, table: &TraitTable, i: usize) -> bool {
        let Some(t) = table.traits.get(i) else {
            return false;
        };
        if self.can_invest(table, t).is_err() {
            return false;
        }
        *self.traits.entry(t.id.clone()).or_insert(0) += 1;
        self.fit_slots(table);
        true
    }

    /// 모두 되돌린다. 찍은 것이 없으면 `false`.
    pub fn respec(&mut self, table: &TraitTable) -> bool {
        let any = !self.traits.is_empty();
        self.traits.clear();
        self.fit_slots(table);
        any
    }

    /// 표나 저장 파일이 바뀌어 규칙에 맞지 않으면 모두 되돌려 준다. 표를 못 읽었으면 찍은 것을 건드리지 않는다.
    pub fn settle_traits(&mut self, table: &TraitTable) {
        if !table.is_empty() {
            let known = |id: &String| table.traits.iter().any(|t| t.id == *id);
            let fits = |t: &Trait| {
                let rank = self.trait_rank(&t.id);
                rank == 0 || (rank <= t.max() && self.short(table, t) == 0 && !self.rival(table, t))
            };
            let legal = self.traits.keys().all(known)
                && table.traits.iter().all(fits)
                && self.spent(table, |_| true) < self.rank.level;
            if !legal {
                self.traits.clear();
            }
        }
        self.fit_slots(table);
    }

    /// 찍은 특성의 값 — 월드가 쓴다.
    #[must_use]
    pub fn perks(&self, table: &TraitTable) -> Perks {
        let mut p = Perks::default();
        for t in &table.traits {
            let rank = self.trait_rank(&t.id);
            let (Some(effect), Some(v)) = (t.effect, self.value(t)) else {
                continue;
            };
            let top = if rank == t.max() { t.top_by } else { 0.0 };
            match effect {
                Effect::Slots => {}
                Effect::Switch => p.switch = v,
                Effect::Holster => p.holster = v,
                Effect::Embers => p.embers = v,
                Effect::Warm => p.warm = v,
                Effect::Steady => p.steady = v.max(top),
                Effect::Cross => p.cross = v,
                Effect::Sprint => p.sprint = v,
                Effect::Dodge => p.dodge = v,
                Effect::Ghost => p.ghost = v,
                Effect::AirAim => p.air_aim = v,
                Effect::Rope => p.rope = v,
                Effect::AirMoves => (p.air_jumps, p.hover) = (v, top),
                Effect::Leech => p.leech = v,
                Effect::Venom => p.venom = v,
                Effect::Quiet => p.quiet = v,
                Effect::Wounds => p.wounds = v,
                Effect::Scrap => p.scrap = v,
                Effect::Stun => p.stun = v,
                Effect::Combo => p.combo = v,
                Effect::Frenzy => p.frenzy = v,
                Effect::Pulse => p.pulse = v,
                Effect::Meteor => p.meteor = v,
                Effect::Defy => p.defy = v,
                Effect::Decoy => p.decoy = v,
            }
        }
        p
    }

    /// 찍은 단계의 값.
    fn value(&self, t: &Trait) -> Option<f32> {
        let i = (self.trait_rank(&t.id) as usize).checked_sub(1)?;
        t.by.get(i).copied()
    }

    /// 장비 칸을 찍은 특성에 맞춘다.
    fn fit_slots(&mut self, table: &TraitTable) {
        let more: f32 = table
            .traits
            .iter()
            .filter(|t| t.effect == Some(Effect::Slots))
            .filter_map(|t| self.value(t))
            .sum();
        self.capacity = (BASE_SLOTS + more as usize).min(SLOTS_MAX);
        let extra = self
            .equipped
            .split_off(self.equipped.len().min(self.capacity));
        self.stash.extend(extra);
    }
}

/// 특성 화면의 값. `home` 은 되돌릴 수 있는 곳(대기실)인가.
pub fn fill(m: &mut ValueMap, a: &Arsenal, table: &TraitTable, home: bool) {
    let int = |v: u32| Value::Int(i64::from(v));
    let left = a.trait_points(table);
    m.set("trait_points", int(left));
    m.set("trait_total", int(a.rank.level - 1));
    m.set("trait_slots", int(a.capacity as u32));
    m.set(
        "trait_respec_ready",
        Value::Bool(home && !a.traits.is_empty()),
    );
    let note = if home {
        "되돌리기는 언제든 무료입니다"
    } else {
        "되돌리기는 대기실에서 할 수 있습니다"
    };
    m.set("trait_note", Value::Text(note.to_owned()));
    for (n, line) in table.lines.iter().enumerate() {
        let spent = a.spent(table, |t| t.line == line.id);
        let head = format!("{} · {spent}", line.name);
        m.set(format!("trait_line_{}", n + 1).as_str(), Value::Text(head));
        m.set(
            format!("trait_line_text_{}", n + 1).as_str(),
            Value::Text(line.text.clone()),
        );
        let mut rows: Vec<(usize, &Trait)> = table
            .traits
            .iter()
            .enumerate()
            .filter(|(_, t)| t.line == line.id)
            .collect();
        rows.sort_by_key(|(_, t)| t.row);
        let rows = rows.into_iter().map(|(i, t)| {
            let rank = a.trait_rank(&t.id);
            let state = a.can_invest(table, t);
            let note = match state {
                Ok(()) => format!("{}포인트", t.cost),
                Err(Refusal::Full) => String::from("완료"),
                Err(Refusal::Taken) => String::from("하나만 선택"),
                Err(Refusal::Row(n)) => format!("윗줄에 {n} 더"),
                Err(Refusal::Points) => String::from("포인트 부족"),
            };
            let ready = if t.effect.is_some() {
                ""
            } else {
                "준비 중 · "
            };
            let text = t.describe((rank + 1).min(t.max()));
            Row::from([
                (String::from("id"), Value::Int(i as i64)),
                (String::from("name"), Value::Text(t.name.clone())),
                (
                    String::from("rank"),
                    Value::Text(format!("{rank}/{}", t.max())),
                ),
                (String::from("text"), Value::Text(format!("{ready}{text}"))),
                (String::from("note"), Value::Text(note)),
                (String::from("open"), Value::Bool(state.is_ok())),
                (String::from("taken"), Value::Bool(rank > 0)),
                (
                    String::from("locked"),
                    Value::Bool(matches!(state, Err(Refusal::Taken | Refusal::Row(_)))),
                ),
                (String::from("core"), Value::Bool(t.row == ROWS)),
            ])
        });
        m.set_list(format!("traits_{}", n + 1).as_str(), rows.collect());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loot::tests::table;

    fn at(t: &TraitTable, id: &str) -> usize {
        t.traits.iter().position(|x| x.id == id).unwrap()
    }

    fn hero(level: u32) -> (crate::loot::LootTable, Arsenal) {
        let loot = table();
        let mut a = Arsenal::new(&loot);
        a.rank.level = level;
        (loot, a)
    }

    /// 한 계열의 세 줄을 다 찍는다 (장비 칸까지 16포인트).
    fn fill_line(a: &mut Arsenal, t: &TraitTable, line: &str) {
        for row in 1..ROWS {
            for (i, x) in t.traits.iter().enumerate() {
                if x.line == line && x.row == row {
                    while a.trait_rank(&x.id) < x.max() {
                        assert!(a.invest(t, i), "{}", x.name);
                    }
                }
            }
        }
    }

    #[test]
    fn the_table_matches_the_design() {
        let t = table().traits;
        assert_eq!((t.lines.len(), t.traits.len()), (3, 27));
        for line in &t.lines {
            let cost = |row: usize| -> u32 {
                let rows = t
                    .traits
                    .iter()
                    .filter(|x| x.line == line.id && x.row == row);
                rows.map(|x| x.cost * x.max()).sum()
            };
            assert_eq!([cost(1), cost(2), cost(3), cost(4)], [6, 6, 4, 2]);
            let slots = |x: &&Trait| x.line == line.id && x.effect == Some(Effect::Slots);
            assert_eq!(t.traits.iter().filter(slots).count(), 1);
        }
        for x in &t.traits {
            for rank in 1..=x.max() {
                assert!(!x.describe(rank).contains('{'), "{}", x.name);
            }
        }
    }

    #[test]
    fn rows_open_with_points_and_only_one_core_is_taken() {
        let (loot, mut a) = hero(1);
        let t = &loot.traits;
        assert!(!a.invest(t, at(t, "quick_hands")), "1레벨은 포인트가 없다");
        a.rank.level = 30;
        let slot = &t.traits[at(t, "extra_belt")];
        assert_eq!(a.can_invest(t, slot), Err(Refusal::Row(8)));
        fill_line(&mut a, t, "firepower");
        assert_eq!(a.trait_points(t), 13);
        assert!(a.invest(t, at(t, "fire_play")));
        let other = &t.traits[at(t, "while_hot")];
        assert_eq!(a.can_invest(t, other), Err(Refusal::Taken));
        // 남은 12 로 둘째 장비 칸까지는 닿고 핵심은 못 찍는다
        for id in ["light_feet", "once_more"] {
            for _ in 0..3 {
                assert!(a.invest(t, at(t, id)));
            }
        }
        assert!(a.invest(t, at(t, "afterimage")) && a.invest(t, at(t, "afterimage")));
        assert!(a.invest(t, at(t, "light_load")));
        assert_eq!((a.capacity, a.trait_points(t)), (5, 2));
        assert_eq!(
            a.can_invest(t, &t.traits[at(t, "keep_moving")]),
            Err(Refusal::Row(3))
        );
    }

    /// 표의 값이 단계마다 그대로 효과가 된다. 효과가 없는 특성은 없다.
    #[test]
    fn ranks_turn_into_perks() {
        let (loot, mut a) = hero(30);
        let t = &loot.traits;
        assert_eq!(a.perks(t), Perks::default());
        for x in &t.traits {
            assert!(x.effect.is_some(), "{}", x.name);
            if x.effect == Some(Effect::Slots) {
                continue;
            }
            let mut last = Perks::default();
            for rank in 1..=x.max() {
                a.traits = [(x.id.clone(), rank)].into();
                let p = a.perks(t);
                assert_ne!(p, last, "{} {rank}단계", x.name);
                last = p;
            }
        }
        a.traits = [("quick_hands", 3), ("steady_breath", 2), ("hot_floor", 2)]
            .map(|(id, n)| (id.to_owned(), n))
            .into();
        let p = a.perks(t);
        assert_eq!(
            (p.switch, p.steady, p.air_jumps, p.hover),
            (0.36, 2.0, 1.0, 0.5)
        );
        // 고물상 — 분해하면 재료가 절반 더
        let item = loot.roll(crate::spec::Rarity::Epic, &mut || 0.5);
        let plain = a.salvage(&item, &loot).0;
        a.traits = [(String::from("scrapper"), 2)].into();
        assert_eq!(
            a.salvage(&item, &loot).0,
            (plain as f32 * 1.5).round() as u32
        );
    }

    /// 칸이 줄 때 무기도 끼운 부품도 잃지 않는다 — 보관함이 가득 차 있어도.
    #[test]
    fn respec_moves_extra_weapons_to_the_stash() {
        let (loot, mut a) = hero(30);
        let t = &loot.traits;
        fill_line(&mut a, t, "firepower");
        assert_eq!(a.capacity, 4);
        let mut seed = 5;
        while !a.stash_full() {
            let item = loot.roll(crate::spec::Rarity::Common, &mut || {
                crate::sim::next_f32(&mut seed)
            });
            a.take(item).unwrap();
        }
        assert_eq!(a.equipped.len(), 4);
        let all = |a: &Arsenal| {
            let mut ids: Vec<u64> = a.equipped.iter().chain(&a.stash).map(|i| i.uid).collect();
            ids.sort_unstable();
            ids
        };
        let before = all(&a);
        assert!(a.respec(t) && !a.respec(t));
        assert_eq!((a.capacity, a.equipped.len()), (3, 3));
        assert_eq!(all(&a), before);
        assert_eq!(a.trait_points(t), 29);
    }

    #[test]
    fn a_save_that_breaks_the_rules_gives_the_points_back() {
        let (loot, mut a) = hero(12);
        let t = &loot.traits;
        for id in ["quick_hands", "holster_reload"] {
            for _ in 0..3 {
                assert!(a.invest(t, at(t, id)));
            }
        }
        let good = a.clone();
        a.settle_traits(t);
        assert_eq!(a, good);
        // 표를 못 읽은 동안에는 그대로 둔다
        a.settle_traits(&TraitTable::default());
        assert_eq!(a.traits, good.traits);
        // 레벨이 모자라거나, 윗줄 없이 아랫줄을 찍었거나, 없는 특성이면
        let mut low = good.clone();
        low.rank.level = 3;
        low.settle_traits(t);
        assert!(low.traits.is_empty());
        for id in ["fire_play", "gone"] {
            let mut bad = good.clone();
            bad.traits.clear();
            bad.traits.insert(id.to_owned(), 1);
            bad.settle_traits(t);
            assert!(bad.traits.is_empty(), "{id}");
        }
    }
}
