//! 무기 옵션 표 읽기 — `<프로젝트>/tables/weapon_options.json`. 규칙은 `WEAPON_DESIGN.md` 3장.
//!
//! 표의 모든 낱말을 안다 — 새 낱말은 [`Row::known`] 과 [`OptionTable::gear`] 에 함께 더한다. 무기에 붙은 옵션(`WeaponSpec::options`)을 표에서 찾아
//! 시뮬레이션이 쓰는 숫자 묶음([`Gear`])으로 바꾼다. 모르는 낱말과 없는 번호는 알리고 넘어간다.

use crate::spec::{Element, Rarity, WeaponOption, WeaponSpec};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

/// 옵션 표의 자리 (프로젝트 폴더에서).
pub const TABLE: &str = "tables/weapon_options.json";

/// 무기 하나의 옵션을 모은 것. 없으면 모두 0.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gear {
    /// 쏠 때 한 번 더 나갈 확률과 그 횟수 (산탄은 한 번이 알 전부).
    pub extra: (f32, u32),
    /// 처치하면 채우는 탄창 비율.
    pub refill: f32,
    /// 머리 피해에 더하는 비율.
    pub head: f32,
    /// 상태가 더 빨리 쌓이는 비율.
    pub buildup: f32,
    /// 뚫는 적 수와 뚫을 때마다 줄어드는 피해 비율.
    pub pierce: (u32, f32),
    /// 벽에서 튕기는 횟수와 튕긴 탄에 남는 피해 비율.
    pub bounce: (u32, f32),
    /// 공중에 있는 동안 더해지는 피해 비율과 탄을 쓰지 않을 확률.
    pub airborne: (f32, f32),
    /// 반응이 옮겨 가는 거리 (m), 적 수, 피해 비율.
    pub chain: (f32, u32, f32),
    /// 덤 탄이 무작위 속성인가 · 재장전 뒤 첫 발 · 탄창 마지막 발에 더 나가는 횟수.
    pub extra_random: bool,
    pub extra_first: u32,
    pub extra_last: u32,
    /// 처치 — 상태가 옮는 거리와 적 수 · 바꿔 든 무기의 피해 비율과 시간 · 채우는 호버 연료 비율.
    pub spread: (f32, u32),
    pub baton: (f32, f32),
    pub moves: f32,
    /// 머리 — 잇단 횟수와 폭발의 피해·반경 · 탄이 돌아올 확률과 수 · 더 받는 피해 비율과 시간.
    pub streak: (u32, f32, f32),
    pub refund: (f32, u32),
    pub mark: (f32, f32),
    /// 이 무기가 건 상태 — 반응해도 남을 확률 · 반응의 피해와 범위에 더하는 비율.
    pub keep: f32,
    pub power: (f32, f32),
    /// 상태에 걸린 적에게 더하는 피해 비율.
    pub execute: f32,
    /// 뚫는 벽 두께 (m)와 줄어드는 피해 비율.
    pub wall: (f32, f32),
    /// 함께 꿰인 적들이 나누는 피해 비율과 시간.
    pub link: (f32, f32),
    /// 튕긴 탄이 적을 찾는 거리 · 맞은 적에게서 옮겨 가는 횟수, 거리, 피해 비율.
    pub seek: f32,
    pub hop: (u32, f32, f32),
    /// 재장전할 때 바꿔 쓰는 다른 속성.
    pub second: Option<Element>,
    /// 뚫거나 튕기는 횟수와 그때마다 더해지는 피해 비율.
    pub either: (u32, f32),
}

#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
enum Amount {
    Fixed(f32),
    Range([f32; 2]),
}

#[derive(Clone, Debug, Deserialize)]
struct Row {
    id: String,
    name: String,
    when: String,
    #[serde(rename = "do")]
    act: String,
    values: BTreeMap<String, Amount>,
    #[serde(default)]
    family: String,
    #[serde(default)]
    tier: String,
    #[serde(default)]
    weight: f32,
    #[serde(default)]
    text: String,
}

impl Row {
    /// 엔진이 아는 효과인가 — [`OptionTable::gear`] 의 낱말과 짝이다(시험이 지킨다).
    fn known(&self) -> bool {
        matches!(
            (self.when.as_str(), self.act.as_str()),
            ("fire", "extra_shot")
                | ("kill", "refill_magazine")
                | ("headshot", "bonus_damage")
                | ("always", "status_buildup" | "pierce")
                | ("hit_wall", "bounce")
                | ("airborne", "bonus_damage_and_free_ammo")
                | (
                    "reaction",
                    "chain_reaction" | "keep_status" | "reaction_power"
                )
                | ("fire", "extra_shot_random_element")
                | (
                    "first_shot_after_reload" | "last_shot_in_magazine",
                    "extra_shot"
                )
                | ("kill", "spread_status" | "buff_next_weapon" | "reset_moves")
                | ("headshot_streak", "explode_next")
                | ("headshot", "refund_round" | "mark")
                | ("hit_afflicted", "bonus_damage")
                | (
                    "always",
                    "pierce_growing" | "pierce_wall" | "pierce_then_bounce"
                )
                | ("pierce", "link_targets")
                | ("hit_wall", "bounce_seek" | "bounce_growing")
                | ("hit", "bounce_enemy")
                | ("reload", "cycle_element")
        )
    }

    /// 값을 굴린다 — 고정값은 적지 않는다.
    fn roll(&self, rand: &mut dyn FnMut() -> f32) -> WeaponOption {
        let mut values: BTreeMap<String, f32> = self
            .values
            .iter()
            .filter_map(|(key, a)| {
                let Amount::Range([lo, hi]) = a else {
                    return None;
                };
                let r = rand();
                let v = if key == "count" {
                    (lo + (r * (hi - lo + 1.0)).floor()).min(*hi)
                } else {
                    ((lo + (hi - lo) * r) * 1000.0).round() / 1000.0
                };
                Some((key.clone(), v))
            })
            .collect();
        if self.act == "cycle_element" {
            let step = (rand() * (Element::ALL.len() - 1) as f32).floor();
            values.insert(SECOND.to_owned(), step);
        }
        WeaponOption {
            id: self.id.clone(),
            values,
        }
    }

    fn value(&self, o: &WeaponOption, key: &str) -> f32 {
        // 굴린 값 → 고정값 → 범위의 가운데
        let v = o.values.get(key).copied().or_else(|| {
            self.values.get(key).map(|a| match a {
                Amount::Fixed(v) => *v,
                Amount::Range([lo, hi]) => (lo + hi) * 0.5,
            })
        });
        v.filter(|v| v.is_finite()).unwrap_or(0.0).max(0.0)
    }

    /// 「이름 — 효과」. `{값}` 과 `{값%}` 를 채운다.
    fn line(&self, o: &WeaponOption) -> String {
        let mut out = format!("{} — ", self.name);
        let mut rest = self.text.as_str();
        while let Some((before, after)) = rest.split_once('{') {
            out.push_str(before);
            let Some((key, tail)) = after.split_once('}') else {
                break;
            };
            match key.strip_suffix('%') {
                Some(k) => out.push_str(&format!("{:.0}%", self.value(o, k) * 100.0)),
                None => {
                    let v = (self.value(o, key) * 10.0).round() / 10.0;
                    out.push_str(&format!("{v}"));
                }
            }
            rest = tail;
        }
        out.push_str(rest);
        out
    }
}

#[derive(Clone, Debug, Deserialize)]
struct RarityRow {
    id: Rarity,
    drop_weight: f32,
    options: usize,
    twist_chance: f32,
    min_twists: usize,
    signature: bool,
}

#[derive(Clone, Debug, Deserialize)]
struct Family {
    id: String,
    weight: f32,
    modes: Vec<String>,
    needs_status: bool,
}

impl Family {
    fn fits(&self, mode: &str, element: Element) -> bool {
        self.modes.iter().any(|m| m == mode) && (!self.needs_status || element != Element::Physical)
    }
}

/// 무게대로 하나 고른다.
fn pick<'a, T>(from: &[&'a T], weight: impl Fn(&T) -> f32, r: f32) -> Option<&'a T> {
    let total: f32 = from.iter().map(|t| weight(t)).sum();
    let mut left = r * total;
    from.iter()
        .find(|t| {
            left -= weight(t);
            left < 0.0
        })
        .or(from.last())
        .copied()
}

/// 「두 얼굴」의 둘째 속성 — 제 속성에서 몇 칸 뒤인지 (0~3). 표에는 없고 뽑을 때 붙는다.
const SECOND: &str = "second";

/// 읽은 표.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct OptionTable {
    #[serde(default)]
    rarities: Vec<RarityRow>,
    #[serde(default)]
    families: Vec<Family>,
    options: Vec<Row>,
}

impl OptionTable {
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

    /// 옵션의 이름.
    #[must_use]
    pub fn name(&self, id: &str) -> Option<&str> {
        self.options.iter().find(|o| o.id == id).map(|o| &*o.name)
    }

    /// 뽑기에 쓸 만한 표인가.
    #[must_use]
    pub fn can_roll(&self) -> bool {
        self.rarities.iter().any(|r| r.drop_weight > 0.0) && !self.families.is_empty()
    }

    /// 등급을 뽑는다 — `floor` 아래는 빼고.
    #[must_use]
    pub fn roll_rarity(&self, floor: Rarity, r: f32) -> Rarity {
        let from: Vec<_> = self.rarities.iter().filter(|x| x.id >= floor).collect();
        pick(&from, |x| x.drop_weight, r).map_or(floor, |x| x.id)
    }

    /// 등급에 맞춰 옵션을 뽑는다. 비튼 것을 뽑을 차례인데 아는 효과가 없으면 기본형으로.
    pub fn roll_options(
        &self,
        rarity: Rarity,
        mode: &str,
        element: Element,
        rand: &mut dyn FnMut() -> f32,
    ) -> Vec<WeaponOption> {
        let Some(rule) = self.rarities.iter().find(|r| r.id == rarity) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut families: Vec<&Family> = self
            .families
            .iter()
            .filter(|f| f.fits(mode, element))
            .collect();
        let rows = |family: &Family, tier: &str| -> Vec<&Row> {
            self.options
                .iter()
                .filter(|o| o.family == family.id && o.tier == tier && o.known() && o.weight > 0.0)
                .collect()
        };
        if rule.signature {
            let from: Vec<&Row> = families.iter().flat_map(|f| rows(f, "signature")).collect();
            if let Some(row) = pick(&from, |o| o.weight, rand()) {
                out.push(row.roll(rand));
            }
        }
        let mut twists = 0;
        for n in 0..rule.options {
            let Some(family) = pick(&families, |f| f.weight, rand()) else {
                break;
            };
            families.retain(|f| f.id != family.id);
            let short = rule.min_twists.saturating_sub(twists) >= rule.options - n;
            let twist = rand() < rule.twist_chance || short;
            let mut from = rows(family, if twist { "twist" } else { "base" });
            if from.is_empty() {
                from = rows(family, "base");
            }
            if let Some(row) = pick(&from, |o| o.weight, rand()) {
                twists += usize::from(row.tier == "twist");
                out.push(row.roll(rand));
            }
        }
        out
    }

    fn row(&self, o: &WeaponOption) -> Option<&Row> {
        self.options.iter().find(|r| r.id == o.id)
    }

    /// 전설 전용 기믹의 이름.
    #[must_use]
    pub fn signature(&self, w: &WeaponSpec) -> Option<&str> {
        w.options
            .iter()
            .filter_map(|o| self.row(o))
            .find(|r| r.tier == "signature")
            .map(|r| r.name.as_str())
    }

    /// 카드에 적을 옵션 글 — (글, 구분 `base`·`twist`·`signature`).
    #[must_use]
    pub fn lines(&self, w: &WeaponSpec) -> Vec<(String, &str)> {
        w.options
            .iter()
            .filter_map(|o| self.row(o).map(|r| (r.line(o), r.tier.as_str())))
            .collect()
    }

    /// 표에 있는 모든 글 — 글자판을 미리 굽는 데 쓴다.
    pub fn texts(&self) -> impl Iterator<Item = &str> {
        self.options
            .iter()
            .flat_map(|o| [o.name.as_str(), o.text.as_str()])
    }

    /// 무기에 붙은 옵션을 숫자로. 둘째는 알릴 것들.
    #[must_use]
    pub fn gear(&self, weapon: &WeaponSpec) -> (Gear, Vec<String>) {
        let mut g = Gear::default();
        let mut notes = Vec::new();
        for o in &weapon.options {
            let Some(row) = self.options.iter().find(|r| r.id == o.id) else {
                notes.push(format!("{}: 옵션 {:?} 이 표에 없음", weapon.name, o.id));
                continue;
            };
            let v = |key: &str| row.value(o, key);
            let count = |key: &str| v(key).round().min(5.0) as u32;
            let many = |key: &str| v(key).round().min(8.0) as u32;
            match (row.when.as_str(), row.act.as_str()) {
                ("fire", "extra_shot") => g.extra = (v("chance"), count("count")),
                ("kill", "refill_magazine") => g.refill += v("ratio"),
                ("headshot", "bonus_damage") => g.head += v("damage"),
                ("always", "status_buildup") => g.buildup += v("amount"),
                ("always", "pierce") => g.pierce = (count("count"), v("falloff").min(1.0)),
                ("hit_wall", "bounce") => g.bounce = (count("count"), v("damage")),
                ("airborne", "bonus_damage_and_free_ammo") => {
                    g.airborne = (v("damage"), v("chance"));
                }
                ("fire", "extra_shot_random_element") => {
                    g.extra = (v("chance"), count("count"));
                    g.extra_random = true;
                }
                ("first_shot_after_reload", "extra_shot") => g.extra_first = many("count"),
                ("last_shot_in_magazine", "extra_shot") => g.extra_last = many("count"),
                ("kill", "spread_status") => g.spread = (v("radius"), count("count")),
                ("kill", "buff_next_weapon") => g.baton = (v("damage"), v("seconds")),
                ("kill", "reset_moves") => g.moves = v("hover"),
                ("headshot_streak", "explode_next") => {
                    g.streak = (many("streak"), v("damage"), v("radius"));
                }
                ("headshot", "refund_round") => g.refund = (v("chance"), count("count")),
                ("headshot", "mark") => g.mark = (v("damage"), v("seconds")),
                ("reaction", "keep_status") => g.keep = v("chance"),
                ("reaction", "reaction_power") => g.power = (v("damage"), v("radius")),
                ("hit_afflicted", "bonus_damage") => g.execute = v("damage"),
                ("always", "pierce_growing") => g.pierce = (count("count"), -v("damage")),
                ("always", "pierce_wall") => g.wall = (v("depth"), v("falloff").min(1.0)),
                ("always", "pierce_then_bounce") => g.either = (count("count"), v("damage")),
                ("pierce", "link_targets") => {
                    g.pierce = (count("count"), 0.0);
                    g.link = (v("share"), v("seconds"));
                }
                ("hit_wall", "bounce_seek") => {
                    g.bounce = (count("count"), v("damage"));
                    g.seek = v("radius");
                }
                ("hit_wall", "bounce_growing") => {
                    g.bounce = (count("count"), 1.0 + v("damage"));
                }
                ("hit", "bounce_enemy") => {
                    g.hop = (count("count"), v("radius"), v("damage"));
                }
                ("reload", "cycle_element") => {
                    // 뽑을 때 정한 둘째 속성 — 없으면 다음 속성
                    let all = Element::ALL;
                    let own = all.iter().position(|e| *e == weapon.element).unwrap_or(0);
                    let step =
                        (o.values.get(SECOND).copied().unwrap_or(0.0) as usize).min(all.len() - 2);
                    g.second = Some(all[(own + 1 + step) % all.len()]);
                }
                ("reaction", "chain_reaction") => {
                    g.chain = (v("radius"), count("count"), v("damage"));
                }
                _ => notes.push(format!(
                    "{}: 「{}」 옵션은 아직 만들지 않은 효과",
                    weapon.name, row.name
                )),
            }
        }
        (g, notes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::GameSpec;

    fn frontier() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../projects/frontier")
    }

    fn gun(ids: &[&str]) -> WeaponSpec {
        let mut w = GameSpec::starter().weapons[0].clone();
        w.options = ids
            .iter()
            .map(|id| WeaponOption {
                id: (*id).to_owned(),
                values: BTreeMap::new(),
            })
            .collect();
        w
    }

    #[test]
    fn the_six_base_options_of_the_frontier_table_work() {
        let table = OptionTable::load(&frontier()).unwrap();
        let (g, notes) = table.gear(&gun(&[
            "multishot_base",
            "kill_base",
            "headshot_base",
            "status_base",
            "pierce_base",
            "ricochet_base",
        ]));
        assert!(notes.is_empty(), "{notes:?}");
        assert!((g.extra.0 - 0.225).abs() < 1e-5 && g.extra.1 == 1);
        assert!(g.refill > 0.0 && g.head > 0.0 && g.buildup > 0.0);
        assert!(g.pierce.0 >= 1 && g.pierce.1 > 0.0 && g.bounce == (1, 0.75));
    }

    #[test]
    fn every_known_effect_is_handled_and_every_handled_effect_is_known() {
        let table = OptionTable::load(&frontier()).unwrap();
        for row in &table.options {
            let notes = table.gear(&gun(&[row.id.as_str()])).1;
            assert_eq!(notes.is_empty(), row.known(), "{}", row.id);
        }
    }

    #[test]
    fn rolled_values_win_and_unknown_ones_are_reported() {
        let table = OptionTable::load(&frontier()).unwrap();
        let mut table = table;
        table.options[1].act = String::from("모르는 일");
        let unknown = table.options[1].id.clone();
        let mut w = gun(&["kill_base", unknown.as_str(), "nope"]);
        w.options[0].values.insert(String::from("ratio"), 0.5);
        let (g, notes) = table.gear(&w);
        assert!((g.refill - 0.5).abs() < 1e-6);
        assert_eq!(notes.len(), 2, "{notes:?}");
    }

    #[test]
    fn a_project_without_a_table_has_no_options() {
        let t = OptionTable::load(Path::new("없는 폴더")).unwrap();
        assert_eq!(t.gear(&gun(&[])).0, Gear::default());
    }
}
