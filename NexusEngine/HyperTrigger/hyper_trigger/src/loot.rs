//! 전리품 — 무기 한 자루([`Item`]), 뽑기([`LootTable`]), 가진 무기와 저장([`Arsenal`]).
//! 규칙은 `WEAPON_DESIGN.md` 1·3·6장.
//!
//! | | |
//! |---|---|
//! | 켜지는 곳 | 옵션 표(`tables/weapon_options.json`)와 월드맵이 있는 프로젝트. 나머지는 `game.json` 의 무기를 모두 든다 |
//! | 본체 | `game.json` 의 무기 이름 + 속성. 수치는 저장하지 않는다 — 표를 고치면 가진 무기도 바뀐다 |
//! | 뽑기 | 등급 → 전용 기믹 → 계열 → 비틀기 → 값. **엔진이 아직 모르는 효과는 뽑지 않는다** |
//! | 저장 | 사용자 설정 폴더의 `saves/<프로젝트>-<길>.json`. 읽지 못하는 파일은 덮지 않고 옆으로 치운다 |

use crate::options::{Gear, OptionTable};
use crate::parts::{Fitted, PRESETS, PartTable, Preset, Stack};
use crate::sim::rank::Rank;
use crate::spec::{Element, Rarity, WeaponOption, WeaponSpec};
use crate::traits::TraitTable;
use nexus_core::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// 기본 장비 칸. 특성이 늘린다 (`traits.rs`).
pub const BASE_SLOTS: usize = 3;
/// 보관함 크기.
pub const STASH_MAX: usize = 120;
const VERSION: u32 = 1;
/// 물리 무기의 피해 (배) — 상태가 없는 대신.
const PHYSICAL_DAMAGE: f32 = 1.1;

/// 무기 한 자루.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    /// 이름표 — 가질 때 붙고 다시 쓰지 않는다 (0 = 아직 없음).
    #[serde(default)]
    pub uid: u64,
    /// 본체 — `game.json` 의 무기 이름.
    pub base: String,
    pub element: Element,
    #[serde(default)]
    pub rarity: Rarity,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<WeaponOption>,
    #[serde(default, skip_serializing_if = "Fitted::is_empty")]
    pub parts: Fitted,
    #[serde(default)]
    pub locked: bool,
    /// 얻고 나서 아직 골라 보지 않았다.
    #[serde(default)]
    pub fresh: bool,
}

/// 땅에 떨어진 무기.
#[derive(Clone, Debug)]
pub struct Drop {
    pub item: Item,
    /// 수치까지 채운 것 — 화면과 그림이 쓴다.
    pub weapon: WeaponSpec,
    pub pos: Vec3,
    pub born: f32,
}

/// 뽑기에 쓰는 것 — 본체 목록과 옵션 표.
#[derive(Clone, Debug)]
pub struct LootTable {
    pool: Vec<WeaponSpec>,
    pub options: OptionTable,
    pub parts: PartTable,
    pub traits: TraitTable,
}

impl LootTable {
    /// 표가 비었거나 무기가 없으면 전리품이 없는 게임이다.
    #[must_use]
    pub fn new(
        pool: &[WeaponSpec],
        options: OptionTable,
        parts: PartTable,
        traits: TraitTable,
    ) -> Option<Self> {
        (!pool.is_empty() && options.can_roll()).then(|| Self {
            pool: pool.to_vec(),
            options,
            parts,
            traits,
        })
    }

    /// 시작 무기 — 앞의 셋, 옵션 없이.
    #[must_use]
    pub fn starting(&self) -> Vec<Item> {
        self.pool.iter().take(BASE_SLOTS).map(plain).collect()
    }

    /// 고를 수 있는 본체 — `game.json` 의 차례.
    #[must_use]
    pub fn bodies(&self) -> &[WeaponSpec] {
        &self.pool
    }

    /// 새 게임에서 고르는 무기 수.
    #[must_use]
    pub fn picks(&self) -> usize {
        BASE_SLOTS.min(self.pool.len())
    }

    /// 하나 뽑는다. `floor` 보다 낮은 등급은 나오지 않는다. `rand` 는 `[0, 1)`.
    pub fn roll(&self, floor: Rarity, rand: &mut dyn FnMut() -> f32) -> Item {
        let pick = |n: usize, r: f32| ((r * n as f32) as usize).min(n - 1);
        let body = &self.pool[pick(self.pool.len(), rand())];
        let element = Element::ALL[pick(Element::ALL.len(), rand())];
        let rarity = self.options.roll_rarity(floor, rand());
        Item {
            uid: 0,
            parts: Fitted::new(),
            fresh: true,
            base: body.name.clone(),
            element,
            rarity,
            options: self.options.roll_options(rarity, mode(body), element, rand),
            locked: false,
        }
    }

    /// 본체의 차례. 없어졌으면 `None`.
    #[must_use]
    pub fn order(&self, base: &str) -> Option<usize> {
        self.pool.iter().position(|w| w.name == base)
    }

    /// 본체의 모델 이름.
    #[must_use]
    pub fn model(&self, base: &str) -> &str {
        self.order(base).map_or("", |i| &self.pool[i].model)
    }

    /// 수치를 채운 무기. 본체가 없어졌으면 `None`.
    #[must_use]
    pub fn build(&self, item: &Item) -> Option<WeaponSpec> {
        let mut w = self.pool.iter().find(|w| w.name == item.base)?.clone();
        w.element = item.element;
        w.rarity = item.rarity;
        w.options.clone_from(&item.options);
        let scale = if item.element == Element::Physical {
            PHYSICAL_DAMAGE
        } else {
            1.0
        };
        self.parts.apply(&mut w, &item.parts, scale);
        let first = match self.options.signature(&w) {
            Some(name) => name,
            None => match item.element {
                Element::Physical => "",
                Element::Fire => "화염",
                Element::Cold => "빙결",
                Element::Shock => "전격",
                Element::Virus => "맹독",
            },
        };
        w.name = format!("{first} {}", item.base).trim().to_owned();
        Some(w)
    }

    /// 무기의 옵션을 시뮬레이션이 쓰는 숫자로.
    #[must_use]
    pub fn gear(&self, w: &WeaponSpec) -> Gear {
        self.options.gear(w).0
    }
}

fn plain(w: &WeaponSpec) -> Item {
    Item {
        uid: 0,
        parts: Fitted::new(),
        fresh: false,
        base: w.name.clone(),
        element: w.element,
        rarity: Rarity::Common,
        options: Vec::new(),
        locked: false,
    }
}

/// 옵션 표가 쓰는 공격 타입 이름.
#[must_use]
pub fn mode(w: &WeaponSpec) -> &'static str {
    match (w.shot.flies(), w.shot.blast_radius > 0.0, w.pellets > 1) {
        (true, true, _) => "explosive",
        (true, false, _) => "projectile",
        (false, _, true) => "pellet",
        (false, _, false) => "hitscan",
    }
}

/// 가진 무기.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Arsenal {
    version: u32,
    /// 장비 칸 수 — 찍은 특성에서 나온다 ([`Arsenal::settle_traits`]).
    pub capacity: usize,
    /// 든 무기 — 칸 차례.
    pub equipped: Vec<Item>,
    /// 보관함 — 얻은 차례.
    pub stash: Vec<Item>,
    /// 플레이어 레벨과 경험치.
    #[serde(default)]
    pub rank: Rank,
    /// 끼우지 않은 부품.
    #[serde(default)]
    pub parts: Vec<Stack>,
    /// 공용 재료 — 분해해서 얻는다.
    #[serde(default)]
    pub materials: u32,
    /// 찍은 특성 — id → 단계 (`traits.rs`).
    #[serde(default)]
    pub traits: BTreeMap<String, u32>,
    /// 담은 액티브 — 칸 차례, id (`traits.rs`).
    #[serde(default)]
    pub actives: Vec<String>,
    /// 전투 비서가 쌓을 속성 — 없으면 불 (`sim/tactics.rs`).
    #[serde(default)]
    pub helper_element: Option<Element>,
    /// 도구의 속성과 고른 종류 — 도구 → 종류의 id (`sim/tools.rs`).
    #[serde(default)]
    pub tool_element: Option<Element>,
    #[serde(default)]
    pub tool_modes: BTreeMap<String, String>,
    /// 난이도의 id — 비었으면 표의 기본 (`difficulty.rs`).
    #[serde(default)]
    pub difficulty: String,
    /// 함선 — 자원·모듈·배치 (`nest.rs`).
    #[serde(default)]
    pub nest: crate::nest::Nest,
    /// 정리한 거점과 지도의 길잡이 (`progress.rs`).
    #[serde(default)]
    pub progress: crate::progress::Progress,
    #[serde(default)]
    pub presets: Vec<Option<Preset>>,
    /// 다음에 붙일 이름표.
    #[serde(default)]
    next_uid: u64,
}

impl Arsenal {
    #[must_use]
    pub fn new(table: &LootTable) -> Self {
        Self::armed(table.starting())
    }

    /// 새 게임 — 본체 목록에서 고른 것들을 들고 시작한다.
    #[must_use]
    pub fn chosen(table: &LootTable, picks: &[usize]) -> Self {
        let bodies = picks.iter().filter_map(|i| table.pool.get(*i));
        Self::armed(bodies.map(plain).collect())
    }

    fn armed(equipped: Vec<Item>) -> Self {
        let mut a = Self {
            version: VERSION,
            capacity: BASE_SLOTS,
            equipped,
            stash: Vec::new(),
            rank: Rank::default(),
            parts: Vec::new(),
            materials: 0,
            progress: crate::progress::Progress::default(),
            traits: BTreeMap::new(),
            actives: Vec::new(),
            helper_element: None,
            tool_element: None,
            tool_modes: BTreeMap::new(),
            difficulty: String::new(),
            nest: crate::nest::Nest::default(),
            presets: Vec::new(),
            next_uid: 1,
        };
        a.label();
        a
    }

    /// 이름표가 없는 무기에 붙이고 조합 칸을 맞춘다.
    fn label(&mut self) {
        let top = self.equipped.iter().chain(&self.stash).map(|i| i.uid).max();
        self.next_uid = self.next_uid.max(top.unwrap_or(0) + 1);
        for i in self.equipped.iter_mut().chain(&mut self.stash) {
            if i.uid == 0 {
                i.uid = self.next_uid;
                self.next_uid += 1;
            }
        }
        self.presets.resize(PRESETS, None);
    }

    #[must_use]
    pub fn find(&self, uid: u64) -> Option<&Item> {
        self.equipped
            .iter()
            .chain(&self.stash)
            .find(|i| i.uid == uid)
    }

    pub fn find_mut(&mut self, uid: u64) -> Option<&mut Item> {
        self.equipped
            .iter_mut()
            .chain(&mut self.stash)
            .find(|i| i.uid == uid)
    }

    #[must_use]
    pub fn stash_full(&self) -> bool {
        self.stash.len() >= STASH_MAX
    }

    /// 보관함에 넣는다. 빈 장비 칸이 있으면 바로 든다. 자리가 없으면 돌려준다.
    pub fn take(&mut self, item: Item) -> Result<(), Item> {
        if self.equipped.len() < self.capacity {
            self.equipped.push(item);
        } else if self.stash_full() {
            return Err(item);
        } else {
            self.stash.push(item);
        }
        self.label();
        Ok(())
    }

    /// `slot` 칸에 들고, 들고 있던 것은 보관함으로. 보관함이 가득 찼으면 돌려준다(버려야 한다).
    pub fn swap_in(&mut self, slot: usize, item: Item) -> Option<Item> {
        let Some(held) = self.equipped.get_mut(slot) else {
            return self.take(item).err();
        };
        let old = std::mem::replace(held, item);
        self.label();
        // 땅에 둔 무기는 맵을 나가면 사라진다 — 키운 부품은 떼어 남긴다
        self.take(old).err().map(|mut old| {
            for p in std::mem::take(&mut old.parts).into_values() {
                self.add_part(p, 1);
            }
            old
        })
    }

    /// 가진 무기를 `slot` 칸에 든다. 다른 칸에 있던 것이면 두 칸을 바꾸고, 빈 칸이면 채운다.
    pub fn equip_to(&mut self, uid: u64, slot: usize) -> bool {
        if slot >= self.capacity {
            return false;
        }
        if let Some(from) = self.equipped.iter().position(|i| i.uid == uid) {
            if slot >= self.equipped.len() || slot == from {
                return false;
            }
            self.equipped.swap(from, slot);
            return true;
        }
        let Some(at) = self.stash.iter().position(|i| i.uid == uid) else {
            return false;
        };
        match self.equipped.get_mut(slot) {
            Some(held) => std::mem::swap(held, &mut self.stash[at]),
            None => self.equipped.push(self.stash.remove(at)),
        }
        true
    }

    /// 본체가 없어진 무기를 들고 있으면 보관함으로 치우고 (없애지 않는다) 빈 칸을 시작 무기로 채운다.
    fn repair(&mut self, table: &LootTable) {
        self.rank = self.rank.sanitized();
        let (mut keep, lost): (Vec<_>, Vec<_>) = std::mem::take(&mut self.equipped)
            .into_iter()
            .partition(|i| table.build(i).is_some());
        self.stash.extend(lost);
        for item in table.starting() {
            if keep.len() < BASE_SLOTS && !keep.iter().any(|k| k.base == item.base) {
                keep.push(item);
            }
        }
        self.equipped = keep;
        self.settle_traits(&table.traits);
        self.label();
    }

    /// 저장 파일을 들여다보기만 한다 — 파일도 내용도 고치지 않는다.
    ///
    /// # Errors
    /// 읽을 수 없으면.
    pub fn peek(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let a: Self = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        if a.version == VERSION {
            Ok(a)
        } else {
            Err(format!("모르는 형식 {}", a.version))
        }
    }

    /// 저장 파일을 읽는다. 없으면 `None`.
    ///
    /// # Errors
    /// 파일이 망가졌으면 — 그 파일은 `.bad` 로 치워 둔다.
    pub fn load(path: &Path, table: &LootTable) -> Result<Option<Self>, String> {
        if !path.is_file() {
            return Ok(None);
        }
        match Self::peek(path) {
            Ok(mut a) => {
                a.repair(table);
                Ok(Some(a))
            }
            Err(e) => {
                let bad = path.with_extension("bad");
                let _ = std::fs::rename(path, &bad);
                Err(format!(
                    "저장한 무기를 읽지 못해 새로 시작 — {e} ({})",
                    bad.display()
                ))
            }
        }
    }

    /// # Errors
    /// 쓰지 못하면.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let mut text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        text.push('\n');
        crate::project::write_atomic(path, &text)
    }
}

/// 저장 파일을 지우지 않고 옆으로 치운다 — `<이름>.old1.json` 부터 빈 번호로. 저장이 없으면 `None`.
///
/// # Errors
/// 이름을 바꾸지 못하면 (저장은 그대로 있다).
pub fn set_aside(path: &Path) -> Result<Option<PathBuf>, String> {
    if !path.is_file() {
        return Ok(None);
    }
    let to = (1u32..)
        .map(|n| path.with_extension(format!("old{n}.json")))
        .find(|p| !p.exists())
        .ok_or("빈 이름이 없음")?;
    std::fs::rename(path, &to).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Some(to))
}

/// [`set_aside`] 로 치워 둔 저장들.
#[must_use]
pub fn shelved(path: &Path) -> Vec<PathBuf> {
    let (Some(dir), Some(stem)) = (path.parent(), path.file_stem()) else {
        return Vec::new();
    };
    let head = format!("{}.old", stem.to_string_lossy());
    let mine = |p: &PathBuf| {
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned());
        let number = name
            .as_deref()
            .and_then(|n| n.strip_prefix(&head)?.strip_suffix(".json"));
        number.is_some_and(|n| n.parse::<u32>().is_ok())
    };
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten();
    files.map(|f| f.path()).filter(mine).collect()
}

/// 치워 둔 저장 `old` 를 지금 저장 자리로 — 지금 것은 대신 치워 둔다.
///
/// # Errors
/// 이름을 바꾸지 못하면 (모두 원래대로 둔다).
pub fn bring_back(path: &Path, old: &Path) -> Result<(), String> {
    let aside = set_aside(path)?;
    std::fs::rename(old, path).map_err(|e| {
        if let Some(aside) = aside {
            let _ = std::fs::rename(aside, path);
        }
        format!("{}: {e}", old.display())
    })
}

/// 프로젝트의 저장 파일 자리 — 같은 이름의 프로젝트가 섞이지 않게 길의 해시를 붙인다.
#[must_use]
pub fn save_path(project: &Path) -> Option<PathBuf> {
    let full = std::fs::canonicalize(project).unwrap_or_else(|_| project.to_owned());
    let hash = full
        .to_string_lossy()
        .bytes()
        .fold(0xCBF2_9CE4_8422_2325u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3)
        });
    let name = full.file_name()?.to_string_lossy().into_owned();
    let file = format!("{name}-{:08x}.json", hash as u32);
    Some(crate::project::config_dir()?.join("saves").join(file))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::spec::GameSpec;

    pub(crate) fn table() -> LootTable {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../projects/frontier");
        LootTable::new(
            &GameSpec::starter().weapons,
            OptionTable::load(&dir).unwrap(),
            PartTable::load(&dir).unwrap(),
            TraitTable::load(&dir).unwrap(),
        )
        .unwrap()
    }

    fn dice(mut seed: u64) -> impl FnMut() -> f32 {
        move || crate::sim::next_f32(&mut seed)
    }

    #[test]
    fn rolls_follow_the_rarity_rules() {
        let t = table();
        let mut rand = dice(7);
        let mut seen = [0usize; 5];
        for _ in 0..20_000 {
            let item = t.roll(Rarity::Common, &mut rand);
            seen[item.rarity as usize] += 1;
            let w = t.build(&item).unwrap();
            let want = match item.rarity {
                Rarity::Common => 0,
                Rarity::Uncommon => 1,
                Rarity::Rare => 2,
                Rarity::Epic => 3,
                Rarity::Legendary => 4,
            };
            assert_eq!(item.options.len(), want, "{item:?}");
            assert!(t.options.gear(&w).1.is_empty(), "모르는 효과: {item:?}");
            assert_eq!(
                t.options.signature(&w).is_some(),
                item.rarity == Rarity::Legendary
            );
            let twists = t
                .options
                .lines(&w)
                .iter()
                .filter(|l| l.1 == "twist")
                .count();
            assert!(item.rarity < Rarity::Epic || twists >= 1, "{item:?}");
            assert!(item.rarity > Rarity::Uncommon || twists == 0);
            let mut ids: Vec<_> = item.options.iter().map(|o| &o.id).collect();
            ids.sort();
            ids.dedup();
            assert_eq!(ids.len(), item.options.len());
            for line in t.options.lines(&w).iter().map(|l| &l.0) {
                assert!(!line.contains(['{', '}']), "{line}");
            }
        }
        assert!((9_600..10_400).contains(&seen[0]), "{seen:?}");
        assert!((220..380).contains(&seen[4]), "{seen:?}");
        for _ in 0..200 {
            assert!(t.roll(Rarity::Rare, &mut rand).rarity >= Rarity::Rare);
        }
    }

    #[test]
    fn a_new_game_starts_with_the_chosen_weapons_and_keeps_the_old_save() {
        let t = table();
        let last = t.bodies().len() - 1;
        let a = Arsenal::chosen(&t, &[last, 0]);
        assert_eq!(a.equipped[0].base, t.bodies()[last].name);
        assert_eq!(a.equipped[1].base, t.bodies()[0].name);
        assert!(a.equipped.iter().all(|i| i.uid > 0));

        let dir = std::env::temp_dir().join(format!("ht_aside_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("game-1234.json");
        assert_eq!(set_aside(&path), Ok(None));
        for n in 1..=2 {
            std::fs::write(&path, n.to_string()).unwrap();
            let kept = set_aside(&path).unwrap().unwrap();
            assert!(!path.exists());
            assert_eq!(std::fs::read_to_string(&kept).unwrap(), n.to_string());
            assert!(kept.ends_with(format!("game-1234.old{n}.json")));
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn taking_and_swapping_never_loses_a_weapon() {
        let t = table();
        let mut a = Arsenal::new(&t);
        assert_eq!(a.equipped.len(), BASE_SLOTS);
        let new = Item {
            uid: 50,
            rarity: Rarity::Epic,
            ..plain(&t.pool[4])
        };
        let old = a.equipped[1].clone();
        assert!(a.swap_in(1, new.clone()).is_none());
        assert!(a.equipped[1] == new && a.stash == [old.clone()]);
        assert!(a.equip_to(old.uid, 1));
        assert!(a.equipped[1] == old && a.stash == [new.clone()]);
        let first = a.equipped[0].uid;
        assert!(a.equip_to(first, 1) && a.equipped[0] == old);
        assert!(a.equip_to(first, 0));
        assert!(!a.equip_to(new.uid, 3), "열리지 않은 칸");
        a.stash = vec![new.clone(); STASH_MAX];
        assert_eq!(a.take(old.clone()), Err(old.clone()));
        let long = crate::parts::Part {
            id: String::from("long_barrel"),
            tier: 3,
        };
        a.add_part(long.clone(), 1);
        assert!(a.attach(old.uid, &long, &t.parts));
        assert_eq!(a.swap_in(1, new), Some(old));
        assert_eq!(a.part_count(&long), 1, "버린 무기의 부품은 남는다");
    }

    #[test]
    fn a_save_round_trips_and_a_broken_one_is_set_aside() {
        let t = table();
        let dir = std::env::temp_dir().join(format!("ht_loot_{}", std::process::id()));
        let path = dir.join("a.json");
        assert_eq!(Arsenal::load(&path, &t), Ok(None));
        let mut a = Arsenal::new(&t);
        a.take(t.roll(Rarity::Legendary, &mut dice(3))).unwrap();
        a.save_preset(2);
        a.rank = Rank { level: 7, xp: 40 };
        a.save(&path).unwrap();
        assert_eq!(Arsenal::load(&path, &t).unwrap().as_ref(), Some(&a));
        // 레벨이 생기기 전의 저장도 읽는다
        let mut old = serde_json::to_value(&a).unwrap();
        for key in ["rank", "parts", "materials", "presets", "next_uid"] {
            old.as_object_mut().unwrap().remove(key);
        }
        for list in ["equipped", "stash"] {
            for i in old[list].as_array_mut().unwrap() {
                i.as_object_mut().unwrap().remove("uid");
            }
        }
        std::fs::write(&path, old.to_string()).unwrap();
        let b = Arsenal::load(&path, &t).unwrap().unwrap();
        assert!(b.rank == Rank::default() && b.stash[0].options == a.stash[0].options);
        assert!(b.equipped.iter().chain(&b.stash).all(|i| i.uid > 0));
        // 본체가 없어진 무기는 보관함으로
        a.equipped[0].base = String::from("없는 총");
        a.save(&path).unwrap();
        let b = Arsenal::load(&path, &t).unwrap().unwrap();
        assert!(b.equipped.len() == 3 && b.stash.len() == 2);
        std::fs::write(&path, "{ 망가짐").unwrap();
        assert!(Arsenal::load(&path, &t).is_err());
        assert!(!path.exists() && path.with_extension("bad").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
