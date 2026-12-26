//! 무기 부품 — 표([`PartTable`]), 수치에 더하기, 합치기, 분해, 조합. 규칙은 `WEAPON_DESIGN.md` 4장.
//!
//! | | |
//! |---|---|
//! | 표 | `<프로젝트>/tables/weapon_parts.json`. 없으면 부품이 없는 게임이다 |
//! | 단계 | 1~5. 오르면 장점만 커지고 단점은 그대로 |
//! | 성장 | 무기가 아니라 부품에 쌓인다 — 떼어도 부서지지 않고, 분해하면 돌려받는다 |
//! | 같은 수치 | 부품끼리 **더한 뒤** 한 번 곱한다 |

use crate::loot::{Arsenal, Item, LootTable};
use crate::spec::{Rarity, WeaponSpec};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

const TABLE: &str = "tables/weapon_parts.json";
pub const MAX_TIER: u32 = 5;
/// 합치는 데 드는 같은 부품 수.
pub const FUSE: u32 = 3;
/// 저장할 수 있는 조합 수.
pub const PRESETS: usize = 5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartSlot {
    #[default]
    Barrel,
    Magazine,
    Sight,
    Stock,
}

impl PartSlot {
    pub const ALL: [Self; 4] = [Self::Barrel, Self::Magazine, Self::Sight, Self::Stock];

    #[must_use]
    pub fn label(self) -> &'static str {
        ["총열", "탄창", "조준기", "개머리판"][self as usize]
    }

    /// 칸 그림의 이름.
    #[must_use]
    pub fn icon(self) -> &'static str {
        ["part_barrel", "part_magazine", "part_sight", "part_stock"][self as usize]
    }
}

/// 부품이 바꾸는 수치.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Stat {
    Damage,
    FireRate,
    Range,
    Spread,
    Magazine,
    Reload,
    AimSpread,
    AimSpeed,
    Recoil,
    /// 무기를 바꿔 드는 시간 — 비율이 아니라 초.
    Switch,
}

impl Stat {
    fn label(self) -> &'static str {
        [
            "피해",
            "연사",
            "사거리",
            "퍼짐",
            "장탄",
            "장전 시간",
            "정조준 퍼짐",
            "정조준 속도",
            "반동",
            "교체",
        ][self as usize]
    }

    fn text(self, v: f32) -> String {
        match self {
            Self::Switch => format!("{} {v:+.2}초", self.label()),
            _ => format!("{} {:+.0}%", self.label(), v * 100.0),
        }
    }
}

/// 부품 하나 — 종류와 단계.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Part {
    pub id: String,
    pub tier: u32,
}

/// 가진 부품 — 같은 것끼리 센다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stack {
    #[serde(flatten)]
    pub part: Part,
    pub count: u32,
}

/// 무기에 끼운 부품.
pub type Fitted = BTreeMap<PartSlot, Part>;

/// 조합 — 무기마다 이름표와 끼운 부품.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preset {
    pub weapons: Vec<PresetWeapon>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresetWeapon {
    pub uid: u64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parts: Fitted,
}

/// 부품이 손맛에 주는 것 — [`WeaponSpec`] 의 다른 수치로는 나타낼 수 없는 것들.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tune {
    /// 정조준 때 퍼짐 · 정조준 빠르기 · 반동 (배).
    pub aim_spread: f32,
    pub aim_speed: f32,
    pub recoil: f32,
    /// 바꿔 드는 시간에 더하는 초.
    pub switch: f32,
    /// 끼운 부품 수.
    pub fitted: usize,
}

impl Default for Tune {
    fn default() -> Self {
        Self {
            aim_spread: 1.0,
            aim_speed: 1.0,
            recoil: 1.0,
            switch: 0.0,
            fitted: 0,
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct PartRow {
    id: String,
    pub name: String,
    pub slot: PartSlot,
    good: BTreeMap<Stat, f32>,
    bad: BTreeMap<Stat, f32>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
struct DropRule {
    normal: f32,
    tough: f32,
    boss: u32,
}

/// 읽은 표.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct PartTable {
    tier_bonus: Vec<f32>,
    drop: DropRule,
    materials: BTreeMap<Rarity, u32>,
    salvage_tier: BTreeMap<Rarity, u32>,
    /// 1단계 부품 하나를 만드는 공용 재료. 0 이면 만들 수 없는 게임이다.
    #[serde(default)]
    pub craft_cost: u32,
    pub parts: Vec<PartRow>,
}

impl PartTable {
    /// 프로젝트의 표 — 파일이 없으면 빈 표.
    ///
    /// # Errors
    /// 파일이 있는데 읽을 수 없으면.
    pub fn load(project: &Path) -> Result<Self, String> {
        let path = project.join(TABLE);
        if !path.is_file() {
            return Ok(Self::default());
        }
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{TABLE}: {e}"))?;
        serde_json::from_str(&text).map_err(|e| format!("{TABLE}: {e}"))
    }

    #[must_use]
    pub fn row(&self, part: &Part) -> Option<&PartRow> {
        self.parts.iter().find(|r| r.id == part.id)
    }

    fn bonus(&self, tier: u32) -> f32 {
        let i = tier.clamp(1, MAX_TIER) as usize - 1;
        self.tier_bonus.get(i).copied().unwrap_or(1.0)
    }

    /// 화면의 번호 — 표의 차례와 단계.
    #[must_use]
    pub fn number(&self, part: &Part) -> Option<i64> {
        let i = self.parts.iter().position(|r| r.id == part.id)?;
        Some(i as i64 * 10 + i64::from(part.tier))
    }

    #[must_use]
    pub fn by_number(&self, n: i64) -> Option<Part> {
        let row = self.parts.get(usize::try_from(n / 10).ok()?)?;
        let tier = u32::try_from(n % 10).ok()?;
        (1..=MAX_TIER).contains(&tier).then(|| Part {
            id: row.id.clone(),
            tier,
        })
    }

    /// `긴 총열 2단계`.
    #[must_use]
    pub fn name(&self, part: &Part) -> String {
        let name = self.row(part).map_or("?", |r| &r.name);
        format!("{name} {}단계", part.tier)
    }

    /// 좋아지는 것과 나빠지는 것.
    #[must_use]
    pub fn texts(&self, part: &Part) -> (String, String) {
        let Some(row) = self.row(part) else {
            return Default::default();
        };
        let join = |m: &BTreeMap<Stat, f32>, k: f32| {
            let all: Vec<String> = m.iter().map(|(s, v)| s.text(v * k)).collect();
            all.join(", ")
        };
        (join(&row.good, self.bonus(part.tier)), join(&row.bad, 1.0))
    }

    /// 끼운 부품을 수치에 더한다. `scale` 은 반올림하기 전 피해에 먼저 곱할 값.
    pub fn apply(&self, w: &mut WeaponSpec, parts: &Fitted, scale: f32) {
        let mut sum: BTreeMap<Stat, f32> = BTreeMap::new();
        for part in parts.values() {
            let Some(row) = self.row(part) else { continue };
            w.tune.fitted += 1;
            for (s, v) in &row.good {
                *sum.entry(*s).or_default() += v * self.bonus(part.tier);
            }
            for (s, v) in &row.bad {
                *sum.entry(*s).or_default() += v;
            }
        }
        let k = |s: Stat| (1.0 + sum.get(&s).copied().unwrap_or(0.0)).max(0.1);
        w.damage = (w.damage as f32 * scale * k(Stat::Damage)).round() as u32;
        w.fire_rate *= k(Stat::FireRate);
        w.range *= k(Stat::Range);
        w.spread_deg *= k(Stat::Spread);
        if w.magazine > 0 {
            w.magazine = ((w.magazine as f32 * k(Stat::Magazine)).round() as u32).max(1);
        }
        w.reload_seconds *= k(Stat::Reload);
        w.tune.aim_spread = k(Stat::AimSpread);
        w.tune.aim_speed = k(Stat::AimSpeed);
        w.tune.recoil = k(Stat::Recoil);
        w.tune.switch = sum.get(&Stat::Switch).copied().unwrap_or(0.0);
    }

    /// 쓰러진 적이 주는 부품 — 지역 레벨이 높을수록 높은 단계.
    pub fn roll(
        &self,
        boss: bool,
        tough: bool,
        level: u32,
        rand: &mut dyn FnMut() -> f32,
    ) -> Vec<Part> {
        if self.parts.is_empty() {
            return Vec::new();
        }
        let n = if boss {
            self.drop.boss
        } else {
            let chance = if tough {
                self.drop.tough
            } else {
                self.drop.normal
            };
            u32::from(rand() < chance)
        };
        (0..n)
            .map(|_| {
                // 7레벨마다 한 단계 — 사이의 레벨은 확률로
                let tier = 1.0 + level.saturating_sub(1) as f32 / 7.0;
                let up = u32::from(rand() < tier.fract());
                let i = (rand() * self.parts.len() as f32) as usize;
                Part {
                    id: self.parts[i.min(self.parts.len() - 1)].id.clone(),
                    tier: (tier as u32 + up).min(MAX_TIER),
                }
            })
            .collect()
    }

    /// 분해하면 얻는 공용 재료와 부품. 어떤 부품인지는 무기마다 정해져 있다 — 물어볼 때와 얻을 때가 같게.
    #[must_use]
    pub fn salvage(&self, item: &Item) -> (u32, Option<Part>) {
        let materials = self.materials.get(&item.rarity).copied().unwrap_or(0);
        let part = self
            .salvage_tier
            .get(&item.rarity)
            .filter(|_| !self.parts.is_empty())
            .map(|tier| {
                let i = item.uid.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32;
                Part {
                    id: self.parts[i as usize % self.parts.len()].id.clone(),
                    tier: (*tier).clamp(1, MAX_TIER),
                }
            });
        (materials, part)
    }
}

impl Arsenal {
    #[must_use]
    pub fn part_count(&self, part: &Part) -> u32 {
        self.parts
            .iter()
            .find(|s| s.part == *part)
            .map_or(0, |s| s.count)
    }

    pub fn add_part(&mut self, part: Part, count: u32) {
        match self.parts.iter_mut().find(|s| s.part == part) {
            Some(s) => s.count += count,
            None if count > 0 => self.parts.push(Stack { part, count }),
            None => {}
        }
    }

    /// 모자라면 빼지 않고 `false`.
    fn take_part(&mut self, part: &Part, count: u32) -> bool {
        let Some(s) = self.parts.iter_mut().find(|s| s.part == *part) else {
            return false;
        };
        if s.count < count {
            return false;
        }
        s.count -= count;
        self.parts.retain(|s| s.count > 0);
        true
    }

    /// 가진 부품을 끼운다. 있던 것은 돌려받는다.
    pub fn attach(&mut self, uid: u64, part: &Part, table: &PartTable) -> bool {
        let Some(slot) = table.row(part).map(|r| r.slot) else {
            return false;
        };
        if self
            .find(uid)
            .is_none_or(|i| i.parts.get(&slot) == Some(part))
            || !self.take_part(part, 1)
        {
            return false;
        }
        let old = self
            .find_mut(uid)
            .and_then(|i| i.parts.insert(slot, part.clone()));
        if let Some(old) = old {
            self.add_part(old, 1);
        }
        true
    }

    pub fn detach(&mut self, uid: u64, slot: PartSlot) -> bool {
        let old = self.find_mut(uid).and_then(|i| i.parts.remove(&slot));
        old.map(|p| self.add_part(p, 1)).is_some()
    }

    /// 셋을 합쳐 한 단계 위로. 끼운 것은 세지 않는다.
    pub fn fuse(&mut self, part: &Part) -> Option<Part> {
        if part.tier >= MAX_TIER || !self.take_part(part, FUSE) {
            return None;
        }
        let up = Part {
            id: part.id.clone(),
            tier: part.tier + 1,
        };
        self.add_part(up.clone(), 1);
        Some(up)
    }

    /// 공용 재료로 `part` 와 같은 종류의 1단계를 만든다.
    pub fn craft(&mut self, part: &Part, table: &PartTable) -> Option<Part> {
        let cost = table.craft_cost;
        if cost == 0 || self.materials < cost || table.row(part).is_none() {
            return None;
        }
        self.materials -= cost;
        let new = Part {
            id: part.id.clone(),
            tier: 1,
        };
        self.add_part(new.clone(), 1);
        Some(new)
    }

    /// 보관함의 무기를 분해한다. 들고 있거나 잠긴 것은 안 된다.
    pub fn dismantle(&mut self, uid: u64, table: &LootTable) -> bool {
        let at = self.stash.iter().position(|i| i.uid == uid && !i.locked);
        let Some(at) = at else { return false };
        let item = self.stash.remove(at);
        let (materials, part) = self.salvage(&item, table);
        self.materials += materials;
        for p in item.parts.into_values().chain(part) {
            self.add_part(p, 1);
        }
        true
    }

    #[must_use]
    pub fn preset(&self, i: usize) -> Option<&Preset> {
        self.presets.get(i)?.as_ref()
    }

    /// 분해하면 얻는 것 — 특성 「고물상」까지.
    #[must_use]
    pub fn salvage(&self, item: &Item, table: &LootTable) -> (u32, Option<Part>) {
        let (materials, part) = table.parts.salvage(item);
        let more = 1.0 + self.perks(&table.traits).scrap;
        ((materials as f32 * more).round() as u32, part)
    }

    /// 지금 든 무기와 부품을 조합으로.
    #[must_use]
    pub fn as_preset(&self) -> Preset {
        let weapons = self.equipped.iter().map(|i| PresetWeapon {
            uid: i.uid,
            parts: i.parts.clone(),
        });
        Preset {
            weapons: weapons.collect(),
        }
    }

    pub fn save_preset(&mut self, i: usize) {
        let now = self.as_preset();
        if let Some(p) = self.presets.get_mut(i) {
            *p = Some(now);
        }
    }

    /// 조합대로 들고 끼운다. 다른 무기에 끼워 둔 부품은 떼어 온다. 찾지 못한 부품 수를 돌려주고,
    /// 가진 무기가 하나도 없으면 아무것도 하지 않고 `None`.
    pub fn apply_preset(&mut self, i: usize) -> Option<u32> {
        let mut want = self.preset(i)?.weapons.clone();
        want.retain(|w| self.find(w.uid).is_some());
        want.truncate(self.capacity);
        if want.is_empty() {
            return None;
        }
        self.stash.append(&mut self.equipped);
        for w in &want {
            if let Some(at) = self.stash.iter().position(|i| i.uid == w.uid) {
                let mut item = self.stash.remove(at);
                for p in std::mem::take(&mut item.parts).into_values() {
                    self.add_part(p, 1);
                }
                self.equipped.push(item);
            }
        }
        let mut missing = 0;
        for (n, w) in want.into_iter().enumerate() {
            for (slot, part) in w.parts {
                let found = self.take_part(&part, 1)
                    || self
                        .stash
                        .iter_mut()
                        .find(|i| i.parts.get(&slot) == Some(&part))
                        .is_some_and(|i| i.parts.remove(&slot).is_some());
                if found {
                    self.equipped[n].parts.insert(slot, part);
                } else {
                    missing += 1;
                }
            }
        }
        Some(missing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loot::tests::table;

    fn part(id: &str, tier: u32) -> Part {
        Part {
            id: id.to_owned(),
            tier,
        }
    }

    #[test]
    fn tiers_grow_only_the_good_side() {
        let t = table();
        let mut item = t.starting()[0].clone();
        let base = t.build(&item).unwrap();
        for (tier, damage) in [(1, 1.12), (3, 1.24), (5, 1.36)] {
            item.parts
                .insert(PartSlot::Barrel, part("long_barrel", tier));
            let w = t.build(&item).unwrap();
            assert_eq!(w.damage, (base.damage as f32 * damage).round() as u32);
            assert!((w.fire_rate - base.fire_rate * 0.9).abs() < 1e-4);
            assert_eq!(w.tune.fitted, 1);
        }
        item.parts
            .insert(PartSlot::Magazine, part("big_magazine", 2));
        item.parts.insert(PartSlot::Stock, part("heavy_stock", 1));
        // 표에서 없어진 부품은 아무 일도 하지 않는다
        item.parts.insert(PartSlot::Sight, part("없는 것", 1));
        let w = t.build(&item).unwrap();
        assert_eq!(w.magazine, (base.magazine as f32 * 1.375).round() as u32);
        assert!((w.reload_seconds - base.reload_seconds * 1.3).abs() < 1e-4);
        assert!((w.tune.recoil - 0.85).abs() < 1e-5 && (w.tune.switch - 0.1).abs() < 1e-5);
        assert_eq!(w.tune.fitted, 3);
        assert_eq!(
            t.parts.texts(&part("short_barrel", 3)),
            (
                String::from("연사 +20%"),
                String::from("사거리 -30%, 퍼짐 +20%")
            )
        );
    }

    /// 가진 부품 + 끼운 부품의 수.
    fn total(a: &Arsenal) -> u32 {
        let fitted = a.equipped.iter().chain(&a.stash);
        a.parts.iter().map(|s| s.count).sum::<u32>()
            + fitted.map(|i| i.parts.len() as u32).sum::<u32>()
    }

    #[test]
    fn parts_move_between_weapons_and_fuse_without_loss() {
        let t = table();
        let mut a = Arsenal::new(&t);
        let (one, two) = (a.equipped[0].uid, a.equipped[1].uid);
        let long = part("long_barrel", 1);
        a.add_part(long.clone(), 4);
        a.add_part(part("short_barrel", 1), 1);
        assert!(a.attach(one, &long, &t.parts));
        assert!(!a.attach(one, &long, &t.parts), "이미 끼웠다");
        assert!(a.attach(one, &part("short_barrel", 1), &t.parts));
        assert_eq!((a.part_count(&long), total(&a)), (4, 5));
        assert!(a.detach(one, PartSlot::Barrel) && !a.detach(one, PartSlot::Barrel));
        assert!(a.attach(two, &long, &t.parts));
        assert_eq!(a.fuse(&long), Some(part("long_barrel", 2)));
        assert_eq!(a.fuse(&long), None, "끼운 것은 재료로 쓰지 않는다");
        assert_eq!(total(&a), 3);
        a.add_part(part("long_barrel", 5), 3);
        assert_eq!(a.fuse(&part("long_barrel", 5)), None);
    }

    #[test]
    fn materials_buy_the_first_tier_of_any_part() {
        let t = table();
        let mut a = Arsenal::new(&t);
        a.materials = 130;
        let want = part("dot_sight", 4);
        assert_eq!(a.craft(&part("없는 것", 1), &t.parts), None);
        assert_eq!(a.craft(&want, &t.parts), Some(part("dot_sight", 1)));
        assert_eq!(a.craft(&want, &t.parts), Some(part("dot_sight", 1)));
        assert_eq!(a.craft(&want, &t.parts), None, "재료가 모자란다");
        assert_eq!((a.materials, a.part_count(&part("dot_sight", 1))), (10, 2));
    }

    #[test]
    fn dismantling_returns_parts_and_spares_locked_or_held_weapons() {
        let t = table();
        let mut a = Arsenal::new(&t);
        let mut item = t.starting()[0].clone();
        item.rarity = Rarity::Epic;
        item.locked = true;
        a.take(item).unwrap();
        let uid = a.stash[0].uid;
        a.add_part(part("dot_sight", 1), 1);
        assert!(a.attach(uid, &part("dot_sight", 1), &t.parts));
        assert!(!a.dismantle(uid, &t), "잠겼다");
        assert!(!a.dismantle(a.equipped[0].uid, &t), "들고 있다");
        a.stash[0].locked = false;
        let (materials, extra) = t.parts.salvage(&a.stash[0]);
        let extra = extra.unwrap();
        assert_eq!((materials, extra.tier), (35, 2));
        assert!(a.dismantle(uid, &t));
        assert_eq!((a.materials, a.stash.len()), (35, 0));
        assert_eq!(total(&a), 2);
        assert!(a.part_count(&extra) >= 1);
    }

    #[test]
    fn presets_carry_parts_and_survive_a_missing_weapon() {
        let t = table();
        let mut a = Arsenal::new(&t);
        let held: Vec<u64> = a.equipped.iter().map(|i| i.uid).collect();
        let long = part("long_barrel", 2);
        a.add_part(long.clone(), 1);
        assert!(a.attach(held[0], &long, &t.parts));
        a.save_preset(0);
        // 새 무기를 첫 칸에 들고 그 부품을 옮겨 끼운 뒤 다른 조합으로
        a.take(t.starting()[0].clone()).unwrap();
        let new = a.stash[0].uid;
        assert!(a.equip_to(new, 0));
        a.detach(held[0], PartSlot::Barrel);
        a.attach(new, &long, &t.parts);
        a.save_preset(1);
        assert_eq!(a.apply_preset(0), Some(0));
        assert_eq!(a.preset(0), Some(&a.as_preset()));
        assert!(a.find(new).unwrap().parts.is_empty(), "부품은 하나뿐이다");
        assert_eq!(a.apply_preset(1), Some(0));
        assert_eq!(a.preset(1), Some(&a.as_preset()));
        // 조합에 든 무기를 분해하면 그 칸 없이 불러온다
        assert!(a.dismantle(held[0], &t));
        assert_eq!(a.apply_preset(0), Some(0));
        assert_eq!(a.equipped.len(), 2);
        assert!(a.apply_preset(3).is_none(), "빈 조합");
        assert_eq!(total(&a), 1);
    }

    #[test]
    fn bosses_give_more_and_higher_regions_give_better_parts() {
        let t = table().parts;
        let mut seed = 3;
        let mut rand = || crate::sim::next_f32(&mut seed);
        assert_eq!(t.roll(true, true, 1, &mut rand).len(), 3);
        let mut average = |level| {
            let got: Vec<Part> = (0..400)
                .flat_map(|_| t.roll(true, true, level, &mut rand))
                .collect();
            assert!(got.iter().all(|p| t.row(p).is_some()));
            got.iter().map(|p| p.tier as f32).sum::<f32>() / got.len() as f32
        };
        assert!((average(1) - 1.0).abs() < 1e-3);
        assert!((average(8) - 2.0).abs() < 1e-3);
        assert!((average(12) - 2.57).abs() < 0.1);
        assert!(average(30) <= 5.0);
    }
}
