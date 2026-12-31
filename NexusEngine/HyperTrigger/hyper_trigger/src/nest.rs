//! 용의 둥지 — 함선이 내린 대륙에 모듈을 펴고 자원을 모은다. 설계는 `NEST_DESIGN.md`.
//!
//! | | |
//! |---|---|
//! | 표 | `<프로젝트>/tables/nest.json` → [`NestTable`]. 파일이 없으면 이 기능이 없는 게임이다 |
//! | 저장 | [`Nest`] — `Arsenal` 안에 (`loot.rs`). 배치는 맵마다 따로 기억하고, 모듈은 함선이 들고 다녀 어느 맵에서나 같은 것이다 |
//! | 자원 | 채취기는 함선이 내린 맵에서만 돌고, 대기실에 있는 동안에도 쌓인다. 게임을 끄면 멈춘다 |
//! | 월드 | 놓인 모듈은 [`crate::sim::Prop::fixture`] 소품과 `pad:` 상호작용으로 선다 (`app.rs` 의 `deploy_nest`) |
//!
//! 특성과는 묶지 않는다 — 특성은 바뀔 수 있다.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use crate::game_ui::{has_image, image};
use crate::sim::posts::Post;
use crate::sim::{Aabb, World};
use crate::workshop::{self, Item, Workshop};
use nexus_core::Vec3;

use nexus_core::Vec2;
use nexus_ui::{Row, Value, ValueMap};
use serde::{Deserialize, Serialize};

const TABLE: &str = "tables/nest.json";
/// 자리를 알아보는 거리 (m).
pub const FIND_RANGE: f32 = 16.0;
/// 자리 상호작용의 이벤트 이름 앞머리 — 뒤에 자리 id 가 붙는다.
/// 들어온 자원을 띄우는 시간 (초).
const GAIN_SHOW: f32 = 2.5;
pub const PAD_EVENT: &str = "pad:";
/// 쉼터를 여는 모듈.
pub const WARP: &str = "warp";

/// 이 기능의 소리 — `(새 이름, 파일이 올 때까지 대신 내는 것)`. 목록은 `NEST_SOUND_REQUESTS.md`.
pub const SOUNDS: [(&str, &str); 16] = [
    ("shield_up", "mod_attach"),
    ("ship_land", "travel_warp"),
    ("module_deploy", "mod_attach"),
    ("module_pack", "mod_detach"),
    ("storage_full", "ui_lock"),
    ("node_found", "loot_pickup"),
    ("warp_rest", "camp_clear"),
    ("module_hit", "hit_guard_block"),
    ("module_alarm", "enemy_alert"),
    ("module_broken", "explosion_heavy"),
    ("module_repair", "mod_attach"),
    ("turret_fire", "enemy_fire_trooper"),
    ("turret_spot", "ui_click"),
    ("companion_heal", "camp_clear"),
    ("companion_buff", "mod_attach"),
    ("companion_fire", "enemy_fire_trooper"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PadKind {
    /// 착륙 지점 둘레.
    Base,
    /// 자원이 솟은 곳.
    Node,
    /// 거점 가까이.
    Outpost,
}

/// 표의 이름에 맞는 그림 — 없으면 빈 그림.
pub(crate) fn icon(kind: &str, id: &str) -> Value {
    let name = format!("{kind}_{id}");
    image(if has_image(&name) { &name } else { "blank" })
}

impl PadKind {
    fn picture(self) -> &'static str {
        match self {
            Self::Base => "pad_base",
            Self::Node => "pad_node",
            Self::Outpost => "pad_outpost",
        }
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Base => "기지 자리",
            Self::Node => "자원 자리",
            Self::Outpost => "전초 자리",
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Resource {
    pub id: String,
    pub name: String,
    pub cap: u32,
    /// 자원 자리에 세우는 모델과, 그 모델이 올 때까지 대신 세우는 것.
    pub model: String,
    pub stand_in: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Module {
    pub id: String,
    pub name: String,
    pub text: String,
    pub fits: Vec<PadKind>,
    /// 처음부터 가진 수.
    pub start: u32,
    pub cost: BTreeMap<String, u32>,
    /// 내구도와, 고장 났을 때 고치는 값.
    pub health: f32,
    pub repair: BTreeMap<String, u32>,
    pub model: String,
    pub stand_in: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pad {
    pub id: String,
    pub name: String,
    pub kind: PadKind,
    /// 땅 위의 자리 — 높이는 지형에서 잰다.
    pub pos: [f32; 2],
    pub yaw_deg: f32,
    #[serde(default)]
    pub resource: String,
    #[serde(default)]
    pub per_minute: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Site {
    pub pads: Vec<Pad>,
    /// 착륙한 함선의 겉모습.
    #[serde(default)]
    pub ship: Option<Ship>,
    /// 모듈을 노리는 습격.
    #[serde(default)]
    pub raids: Option<RaidPlan>,
}

/// 착륙한 함선 — 원점은 입구 문턱, 앞이 `yaw_deg`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ship {
    pub model: String,
    pub pos: [f32; 2],
    pub yaw_deg: f32,
    /// 막는 상자들 — 모델 하나를 통째로 막으면 입구까지 막힌다.
    pub solids: Vec<Solid>,
}

/// 함선의 막는 상자 — 자리와 크기 모두 [앞, 옆, 위] (m).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Solid {
    pub at: [f32; 3],
    pub size: [f32; 3],
}

impl Ship {
    /// 월드의 막는 상자들. 방향은 90도 단위여야 딱 맞는다.
    #[must_use]
    pub fn boxes(&self, base: Vec3) -> Vec<Aabb> {
        let (s, c) = self.yaw_deg.to_radians().sin_cos();
        let one = |b: &Solid| {
            let ([f, l, u], [df, dl, du]) = (b.at, b.size);
            let at = base + Vec3::new(f * c - l * s, f * s + l * c, u);
            let (c, s) = (c.abs(), s.abs());
            Aabb::from_center(at, Vec3::new(df * c + dl * s, df * s + dl * c, du))
        };
        self.solids.iter().map(one).collect()
    }
}

/// 습격 — 규칙은 `sim/posts.rs`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RaidPlan {
    /// 첫 습격까지, 그다음 습격까지 (초).
    pub first: f32,
    pub every: (f32, f32),
    /// 습격대 — 적 종류(`level.rs` 의 이름)의 목록들.
    pub waves: Vec<Vec<String>>,
    /// 해방한 뒤에는 이것으로 바뀐다.
    #[serde(default)]
    pub freed: Option<Box<RaidPlan>>,
}

impl RaidPlan {
    #[must_use]
    pub fn stage(&self, freed: bool) -> &Self {
        self.freed.as_deref().filter(|_| freed).unwrap_or(self)
    }
}

impl Site {
    #[must_use]
    pub fn pad(&self, id: &str) -> Option<&Pad> {
        self.pads.iter().find(|p| p.id == id)
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NestTable {
    #[serde(default, rename = "note")]
    _note: String,
    /// 한 맵에 펼 수 있는 모듈 수.
    pub limit: u32,
    pub resources: Vec<Resource>,
    /// 보스가 하나씩 떨어뜨리는 자원.
    pub boss_drop: String,
    pub modules: Vec<Module>,
    /// 만들 수 있는 소모품 — `workshop.rs`.
    #[serde(default)]
    pub items: Vec<Item>,
    /// 전투 비서 — 없으면 혼자 나간다.
    #[serde(default)]
    pub companion: Option<crate::sim::helper::HelperSpec>,
    /// 함선 확장 — `shipyard.rs`.
    #[serde(default)]
    pub upgrades: Vec<crate::shipyard::Upgrade>,
    /// 맵 이름 → 자리들.
    pub sites: BTreeMap<String, Site>,
}

impl NestTable {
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
        let known = |id: &str| self.resource(id).is_some();
        for m in &self.modules {
            if m.fits.is_empty() {
                return Err(format!("{} — 놓을 자리가 없다", m.name));
            }
            if m.health <= 0.0 {
                return Err(format!("{} — 내구도가 없다", m.name));
            }
            if let Some(id) = m.cost.keys().chain(m.repair.keys()).find(|id| !known(id)) {
                return Err(format!("{} — 없는 자원 {id}", m.name));
            }
        }
        for i in &self.items {
            i.check()?;
            if let Some(id) = i.cost.keys().find(|id| !known(id)) {
                return Err(format!("{} — 없는 자원 {id}", i.name));
            }
        }
        if let Some(c) = &self.companion {
            c.check()?;
        }
        for u in &self.upgrades {
            u.check(self)?;
        }
        if !known(&self.boss_drop) {
            return Err(format!("없는 자원 {}", self.boss_drop));
        }
        for site in self.sites.values() {
            for (i, p) in site.pads.iter().enumerate() {
                if site.pads[..i].iter().any(|q| q.id == p.id) {
                    return Err(format!("자리 {} 가 둘", p.id));
                }
                if p.kind == PadKind::Node && !(known(&p.resource) && p.per_minute > 0.0) {
                    return Err(format!("{} — 나오는 자원과 양을 적어야 한다", p.name));
                }
            }
        }
        Ok(())
    }

    #[must_use]
    pub fn resource(&self, id: &str) -> Option<&Resource> {
        self.resources.iter().find(|r| r.id == id)
    }

    #[must_use]
    pub fn module(&self, id: &str) -> Option<&Module> {
        self.modules.iter().find(|m| m.id == id)
    }

    #[must_use]
    pub fn item(&self, id: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }

    /// 값을 글로 — `붉은 철광 10 · 공명 결정 5`.
    #[must_use]
    pub fn price(&self, cost: &BTreeMap<String, u32>) -> String {
        let one = |(id, n): (&String, &u32)| {
            let name = self.resource(id).map_or(id.as_str(), |r| r.name.as_str());
            format!("{name} {n}")
        };
        cost.iter().map(one).collect::<Vec<_>>().join(" · ")
    }

    /// 화면에 나올 수 있는 글자들 — 미리 글자판에 넣는다.
    pub fn texts(&self) -> impl Iterator<Item = &str> {
        let modules = self.modules.iter().flat_map(|m| [&m.name, &m.text]);
        let pads = self.sites.values().flat_map(|s| &s.pads).map(|p| &p.name);
        let resources = self.resources.iter().map(|r| &r.name);
        let items = self.items.iter().flat_map(|i| [&i.name, &i.text]);
        let kinds = [
            "소모품",
            "점프팩",
            "그래플",
            "실드",
            "장착 중 벗기 장착하기",
        ];
        let ups = self.upgrades.iter().map(|u| &u.name);
        (modules.chain(pads).chain(resources).chain(items).chain(ups))
            .map(String::as_str)
            .chain(kinds)
    }
}

/// 놓지 못하는 까닭.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// 맞지 않는 자리.
    Unfit,
    /// 이미 그 모듈이 놓여 있다.
    Same,
    /// 남은 모듈이 없다.
    NoneLeft,
    /// 펼칠 수 있는 수가 찼다.
    Limit,
    /// 고장 난 모듈이 놓여 있다.
    Broken,
}

impl Refusal {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Unfit => "이 자리에는 놓을 수 없습니다",
            Self::Same => "이미 놓여 있습니다",
            Self::NoneLeft => "남은 모듈이 없습니다",
            Self::Limit => "더 펼칠 수 없습니다 · 하나를 거두세요",
            Self::Broken => "고장 난 모듈을 먼저 고치세요",
        }
    }
}

/// 가진 것 — 저장된다.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Nest {
    /// 창고 — 자원 → 양 (채취가 조금씩 쌓여 소수다).
    store: BTreeMap<String, f32>,
    /// 가진 모듈 수.
    owned: BTreeMap<String, u32>,
    /// 맵 → 자리 → 모듈.
    layouts: BTreeMap<String, BTreeMap<String, String>>,
    /// 발견한 자리 — 맵 → 자리들.
    found: BTreeMap<String, BTreeSet<String>>,
    /// 고장 난 자리 — 맵 → 자리들.
    broken: BTreeMap<String, BTreeSet<String>>,
    /// 함선 시설 → 올린 단계.
    pub(crate) ship: BTreeMap<String, u32>,
    /// 소모품과 제조 비서.
    pub shop: Workshop,
    /// 함선이 내려 있는 맵.
    pub landed: Option<String>,
    /// 마지막으로 쉰 곳 — `(맵, 자리)`.
    pub rest: Option<(String, String)>,
}

/// 한 tick 동안 일어난 일.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Tick {
    /// 창고의 정수 눈금이 바뀌었다 — 저장할 때가 됐다.
    pub changed: bool,
    /// 막 가득 찬 자원의 이름.
    pub full: Vec<String>,
    /// 들어온 자원과 양.
    pub gained: Vec<(String, u32)>,
}

impl Nest {
    /// 표에 맞춘다 — 처음이면 시작 모듈을 주고, 표에서 사라졌거나 맞지 않는 배치는 거둔다.
    pub fn settle(&mut self, table: &NestTable) {
        for m in &table.modules {
            self.owned.entry(m.id.clone()).or_insert(m.start);
        }
        self.shop.settle(table);
        // 고장 난 자리에는 놓을 수 없으므로 고장 표시를 먼저 걷어 두었다가 되돌린다
        let mut broken = std::mem::take(&mut self.broken);
        let layouts = std::mem::take(&mut self.layouts);
        for (map, pads) in layouts {
            for (pad, module) in pads {
                // 다시 놓아 본다 — 수와 자리 규칙을 한 곳에서만 본다
                let _ = self.place(table, &map, &pad, &module);
            }
        }
        for (map, pads) in &mut broken {
            pads.retain(|p| self.placed(map, p).is_some());
        }
        broken.retain(|_, pads| !pads.is_empty());
        self.broken = broken;
        for v in self.store.values_mut() {
            *v = if v.is_finite() { v.max(0.0) } else { 0.0 };
        }
        if self
            .rest
            .as_ref()
            .is_some_and(|(map, pad)| self.placed(map, pad) != Some(WARP))
        {
            self.rest = None;
        }
    }

    #[must_use]
    pub fn amount(&self, resource: &str) -> u32 {
        // 되풀이해 더한 소수가 6.9999 로 멈추지 않게 조금 올려 센다
        (self.store.get(resource).copied().unwrap_or(0.0) + 1e-3) as u32
    }

    #[must_use]
    pub fn owned(&self, module: &str) -> u32 {
        self.owned.get(module).copied().unwrap_or(0)
    }

    /// `map` 의 `pad` 에 놓인 모듈.
    #[must_use]
    pub fn placed(&self, map: &str, pad: &str) -> Option<&str> {
        self.layouts.get(map)?.get(pad).map(String::as_str)
    }

    /// `map` 에 펼친 수.
    #[must_use]
    pub fn count(&self, map: &str) -> u32 {
        self.layouts.get(map).map_or(0, |l| l.len() as u32)
    }

    fn used(&self, map: &str, module: &str) -> u32 {
        self.layouts.get(map).map_or(0, |l| {
            l.values().filter(|m| m.as_str() == module).count() as u32
        })
    }

    /// 이 맵에서 아직 놓지 않은 수.
    #[must_use]
    pub fn free(&self, map: &str, module: &str) -> u32 {
        self.owned(module).saturating_sub(self.used(map, module))
    }

    /// 놓을 수 있는가 — 다른 모듈이 놓인 자리면 바꿔 놓는 것으로 친다.
    ///
    /// # Errors
    /// 놓지 못하는 까닭.
    pub fn can_place(
        &self,
        table: &NestTable,
        map: &str,
        pad: &str,
        module: &str,
    ) -> Result<(), Refusal> {
        let at = table.sites.get(map).and_then(|s| s.pad(pad));
        let (Some(at), Some(m)) = (at, table.module(module)) else {
            return Err(Refusal::Unfit);
        };
        let now = self.placed(map, pad);
        if !m.fits.contains(&at.kind) {
            Err(Refusal::Unfit)
        } else if self.is_broken(map, pad) {
            Err(Refusal::Broken)
        } else if now == Some(module) {
            Err(Refusal::Same)
        } else if self.free(map, module) == 0 {
            Err(Refusal::NoneLeft)
        } else if now.is_none() && self.count(map) >= self.limit(table) {
            Err(Refusal::Limit)
        } else {
            Ok(())
        }
    }

    /// # Errors
    /// 놓지 못하는 까닭.
    pub fn place(
        &mut self,
        table: &NestTable,
        map: &str,
        pad: &str,
        module: &str,
    ) -> Result<(), Refusal> {
        self.can_place(table, map, pad, module)?;
        self.layouts
            .entry(map.to_owned())
            .or_default()
            .insert(pad.to_owned(), module.to_owned());
        Ok(())
    }

    #[must_use]
    pub fn is_broken(&self, map: &str, pad: &str) -> bool {
        self.broken.get(map).is_some_and(|b| b.contains(pad))
    }

    /// 모듈이 고장 났다.
    pub fn break_down(&mut self, map: &str, pad: &str) {
        if self.placed(map, pad).is_some() {
            self.broken
                .entry(map.to_owned())
                .or_default()
                .insert(pad.to_owned());
        }
    }

    /// 고치는 값을 치를 수 있는가. 고장 난 것이 없으면 `false`.
    #[must_use]
    pub fn can_repair(&self, table: &NestTable, map: &str, pad: &str) -> bool {
        self.is_broken(map, pad)
            && self
                .placed(map, pad)
                .and_then(|m| table.module(m))
                .is_some_and(|m| self.affords(&m.repair))
    }

    /// 자원을 치르고 고친다.
    pub fn repair(&mut self, table: &NestTable, map: &str, pad: &str) -> bool {
        if !self.can_repair(table, map, pad) {
            return false;
        }
        if let Some(m) = self.placed(map, pad).and_then(|m| table.module(m)) {
            self.pay(&m.repair);
        }
        self.broken.get_mut(map).is_some_and(|b| b.remove(pad))
    }

    pub(crate) fn affords(&self, cost: &BTreeMap<String, u32>) -> bool {
        cost.iter().all(|(id, n)| self.amount(id) >= *n)
    }

    /// 치렀던 값을 돌려받는다.
    pub(crate) fn refund(&mut self, cost: &BTreeMap<String, u32>) {
        for (id, n) in cost {
            *self.store.entry(id.clone()).or_default() += *n as f32;
        }
    }

    /// 시험용 — 모든 자원을 `n` 만큼 가진다.
    pub(crate) fn grant(&mut self, table: &NestTable, n: u32) {
        for r in &table.resources {
            let n = n.min(self.cap(table, r));
            self.store.insert(r.id.clone(), n as f32);
        }
    }

    #[cfg(test)]
    pub(crate) fn fund(&mut self, resource: &str, n: u32) {
        self.store.insert(resource.to_owned(), n as f32);
    }

    pub(crate) fn pay(&mut self, cost: &BTreeMap<String, u32>) {
        for (id, n) in cost {
            if let Some(v) = self.store.get_mut(id) {
                *v = (*v - *n as f32).max(0.0);
            }
        }
    }

    /// 자원을 넣는다 — 창고가 차면 넘치는 것은 버린다. 들어간 양.
    pub fn receive(&mut self, table: &NestTable, id: &str, n: u32) -> u32 {
        let Some(r) = table.resource(id) else {
            return 0;
        };
        let cap = self.cap(table, r) as f32;
        let v = self.store.entry(r.id.clone()).or_default();
        let next = (*v + n as f32).min(cap.max(*v));
        let got = next - *v;
        *v = next;
        got as u32
    }

    /// 보스가 떨어뜨린 자원을 넣는다. 넣은 것의 이름.
    pub fn loot<'a>(&mut self, table: &'a NestTable, n: u32) -> Option<&'a str> {
        let r = table.resource(&table.boss_drop)?;
        let cap = self.cap(table, r) as f32;
        let v = self.store.entry(r.id.clone()).or_default();
        *v = (*v + n as f32).min(cap);
        Some(&r.name)
    }

    /// 거둔다. 놓인 것이 없거나 고장 났으면 `false`.
    pub fn remove(&mut self, map: &str, pad: &str) -> bool {
        if self.is_broken(map, pad) {
            return false;
        }
        let done = self
            .layouts
            .get_mut(map)
            .is_some_and(|l| l.remove(pad).is_some());
        if self
            .rest
            .as_ref()
            .is_some_and(|(m, p)| m == map && p == pad)
        {
            self.rest = None;
        }
        done
    }

    #[must_use]
    pub fn can_build(&self, module: &Module) -> bool {
        self.affords(&module.cost)
    }

    /// 자원을 치르고 모듈 하나를 더 가진다.
    pub fn build(&mut self, module: &Module) -> bool {
        if !self.can_build(module) {
            return false;
        }
        self.pay(&module.cost);
        *self.owned.entry(module.id.clone()).or_default() += 1;
        true
    }

    /// 발견했는가 — 기지 자리는 처음부터 안다.
    #[must_use]
    pub fn knows(&self, map: &str, pad: &Pad) -> bool {
        pad.kind == PadKind::Base || self.found.get(map).is_some_and(|f| f.contains(&pad.id))
    }

    /// 가까이 있는 모르는 자리를 발견한다.
    pub fn discover<'a>(&mut self, table: &'a NestTable, map: &str, at: Vec2) -> Option<&'a Pad> {
        let site = table.sites.get(map)?;
        let pad = site
            .pads
            .iter()
            .find(|p| !self.knows(map, p) && Vec2::from(p.pos).distance(at) < FIND_RANGE)?;
        self.found
            .entry(map.to_owned())
            .or_default()
            .insert(pad.id.clone());
        Some(pad)
    }

    /// 함선이 내린 맵의 채취기가 `dt` 초만큼 캔다.
    pub fn tick(&mut self, table: &NestTable, dt: f32) -> Tick {
        let mut out = Tick::default();
        let Some(map) = &self.landed else { return out };
        let (Some(site), Some(layout)) = (table.sites.get(map), self.layouts.get(map)) else {
            return out;
        };
        let broken = self.broken.get(map);
        for pad in layout.keys().filter_map(|id| site.pad(id)) {
            if broken.is_some_and(|b| b.contains(&pad.id)) {
                continue;
            }
            let Some(r) = table.resource(&pad.resource) else {
                continue;
            };
            let cap = self.cap(table, r) as f32;
            let have = self.store.entry(r.id.clone()).or_default();
            if *have >= cap {
                continue;
            }
            let next = (*have + pad.per_minute * dt / 60.0).min(cap);
            let more = (next.floor() - have.floor()).max(0.0) as u32;
            if more > 0 {
                out.changed = true;
                out.gained.push((r.id.clone(), more));
            }
            if next >= cap {
                out.full.push(r.name.clone());
            }
            *have = next;
        }
        out
    }

    /// 이 자리의 채취기가 캐고 있는가 — 고장 났거나 창고가 찼으면 멈춘다.
    #[must_use]
    pub fn digging(&self, table: &NestTable, map: &str, pad: &str) -> bool {
        let r = (table.sites.get(map).and_then(|s| s.pad(pad)))
            .and_then(|p| table.resource(&p.resource));
        !self.is_broken(map, pad) && r.is_some_and(|r| self.amount(&r.id) < self.cap(table, r))
    }

    /// 자원이 분당 얼마나 들어오는가 (지금 내린 맵에서).
    #[must_use]
    pub fn income(&self, table: &NestTable, resource: &str) -> f32 {
        let of = |map: &String| {
            let (site, layout) = (table.sites.get(map)?, self.layouts.get(map)?);
            let pads = layout.keys().filter_map(|id| site.pad(id));
            Some(
                pads.filter(|p| p.resource == resource && !self.is_broken(map, &p.id))
                    .map(|p| p.per_minute)
                    .sum(),
            )
        };
        self.landed.as_ref().and_then(of).unwrap_or(0.0)
    }

    /// 갈 수 있는 워프 지원기 — 표의 차례.
    #[must_use]
    pub fn warps<'a>(&self, table: &'a NestTable, map: &str) -> Vec<&'a Pad> {
        table.sites.get(map).map_or_else(Vec::new, |s| {
            s.pads
                .iter()
                .filter(|p| self.placed(map, &p.id) == Some(WARP) && !self.is_broken(map, &p.id))
                .collect()
        })
    }
}

/// 화면에서 고른 것과 보고 있는 맵.
#[derive(Clone, Debug, Default)]
pub struct View {
    pub table: Option<Arc<NestTable>>,
    /// 배치를 고치는 맵과 그 이름.
    pub map: String,
    pub map_name: String,
    /// 고른 자리·모듈 (표의 차례).
    pub pad: Option<usize>,
    pub module: Option<usize>,
    /// 고른 물건과 주문 (차례).
    pub recipe: Option<usize>,
    pub order: Option<usize>,
    /// 고른 함선 시설.
    pub upgrade: Option<usize>,
    /// 쉬고 있는 워프 지원기.
    pub at: Option<String>,
    /// 방금 들어온 자원 — (id, 이름, 양) 과 화면에 남을 시간 (초).
    pub gains: Vec<(String, String, u32)>,
    pub gain_left: f32,
}

impl View {
    #[must_use]
    pub fn site(&self) -> Option<&Site> {
        self.table.as_ref()?.sites.get(&self.map)
    }

    #[must_use]
    pub fn picked(&self) -> Option<(&Pad, usize)> {
        let i = self.pad?;
        Some((self.site()?.pads.get(i)?, i))
    }

    #[must_use]
    pub fn picked_module(&self) -> Option<&Module> {
        self.table.as_ref()?.modules.get(self.module?)
    }

    /// 자리를 고른다 — 모듈은 그 자리에 맞는 것으로 따라 고른다.
    pub fn pick_pad(&mut self, i: usize) {
        let Some(kind) = self.site().and_then(|s| s.pads.get(i)).map(|p| p.kind) else {
            return;
        };
        self.pad = Some(i);
        let fits = |m: &Module| m.fits.contains(&kind);
        if !self.picked_module().is_some_and(fits) {
            self.module = self
                .table
                .as_ref()
                .and_then(|t| t.modules.iter().position(fits));
        }
    }

    /// 자리에 놓인 모듈의 상태 — 글과 그림의 이름.
    fn state(&self, nest: &Nest, pad: &Pad) -> (String, &'static str) {
        let Some(on) = nest.placed(&self.map, &pad.id) else {
            return (String::new(), "blank");
        };
        if nest.is_broken(&self.map, &pad.id) {
            return (String::from("고장"), "state_broken");
        }
        match on {
            "harvester" => {
                let table = self.table.as_deref();
                if table.is_none_or(|t| nest.digging(t, &self.map, &pad.id)) {
                    let text = format!("작동 중 · 분당 {:.0}", pad.per_minute);
                    (text, "state_work")
                } else {
                    (String::from("멈춤 · 창고 가득"), "state_idle")
                }
            }
            "turret" => (String::from("경계 중"), "state_work"),
            _ => (String::from("작동 중"), "state_work"),
        }
    }

    /// 자원이 들어왔다 — 잇달아 들어온 것은 한 줄에 모은다.
    pub fn gain(&mut self, table: &NestTable, id: &str, n: u32) {
        if self.gain_left <= 0.0 {
            self.gains.clear();
        }
        self.gain_left = GAIN_SHOW;
        if let Some(g) = self.gains.iter_mut().find(|g| g.0 == id) {
            g.2 += n;
        } else if let Some(r) = table.resource(id) {
            self.gains.push((r.id.clone(), r.name.clone(), n));
        }
    }

    /// 전투 화면에 늘 넣는 값 — 들어온 자원, 자리 안내, 모듈 경보.
    pub fn fill_hud(&self, m: &mut ValueMap, nest: &Nest, w: &World) {
        let hide = w.place.peaceful;
        workshop::fill_quick(m, self.table.as_deref(), nest, hide);
        let show = self.gain_left > 0.0 && !self.gains.is_empty();
        let line: Vec<String> = self
            .gains
            .iter()
            .map(|(_, name, n)| format!("{name} +{n}"))
            .collect();
        m.set("gain_show", Value::Bool(show));
        m.set("gain_text", Value::Text(line.join(" · ")));
        m.set(
            "gain_icon",
            icon("res", self.gains.first().map_or("", |g| &g.0)),
        );
        let near = w.nearby().filter(|i| i.event.starts_with(PAD_EVENT));
        m.set("pad_near", Value::Bool(near.is_some()));
        m.set(
            "pad_near_text",
            Value::Text(near.map_or(String::new(), |i| format!("[F] {}", i.label))),
        );
        let alarm = w.alarm();
        m.set("alarm_show", Value::Bool(alarm.is_some()));
        m.set(
            "alarm_text",
            Value::Text(alarm.map_or(String::new(), |p| {
                let d = p.pos - w.player.pos;
                let (s, c) = (d.y.atan2(d.x) - w.player.yaw).sin_cos();
                let side = match (c > 0.7, c < -0.7, s > 0.0) {
                    (true, ..) => "앞",
                    (_, true, _) => "뒤",
                    (.., true) => "왼쪽",
                    _ => "오른쪽",
                };
                format!("{} 공격받는 중 · {side} {:.0}m", p.name, d.length())
            })),
        );
        m.set("alarm_ratio", Value::ratio(alarm.map_or(0.0, Post::ratio)));
    }

    /// 배치·쉼터 화면의 값 (`ui/weapon_catalog.json` 의 「둥지」).
    pub fn fill(&self, m: &mut ValueMap, nest: &Nest, posts: &[Post]) {
        let text = |v: &str| Value::Text(v.to_owned());
        let int = |v: u32| Value::Int(i64::from(v));
        let row = |f: Vec<(&str, Value)>| -> Row {
            f.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
        };
        let table = self.table.as_deref();
        let landed = nest.landed.as_ref() == Some(&self.map);
        m.set("nest_ready", Value::Bool(self.site().is_some()));
        m.set("nest_continent", text(&self.map_name));
        m.set("nest_landed", Value::Bool(landed));
        let note = if landed {
            "착륙 중 · 고치면 바로 반영됩니다"
        } else {
            "착륙하면 이대로 펼쳐집니다"
        };
        m.set("nest_note", text(note));
        m.set("nest_placed", int(nest.count(&self.map)));
        m.set("nest_limit", int(table.map_or(0, |t| nest.limit(t))));

        let resources = table.map_or(&[][..], |t| &t.resources);
        let rows = resources.iter().map(|r| {
            let have = nest.amount(&r.id);
            let rate = table.map_or(0.0, |t| nest.income(t, &r.id));
            let cap = table.map_or(r.cap, |t| nest.cap(t, r));
            let full = have >= cap;
            let rate = if full {
                String::from("가득 참")
            } else if rate > 0.0 {
                format!("분당 +{rate:.0}")
            } else {
                String::new()
            };
            row(vec![
                ("name", text(&r.name)),
                ("icon", icon("res", &r.id)),
                ("count", int(have)),
                ("cap", int(cap)),
                ("ratio", Value::ratio(have as f32 / cap.max(1) as f32)),
                ("rate", Value::Text(rate)),
                ("full", Value::Bool(full)),
            ])
        });
        m.set_list("resources", rows.collect());

        let module_name = |id: &str| table.and_then(|t| t.module(id)).map_or("", |m| &m.name);
        let pads = self.site().map_or(&[][..], |s| &s.pads);
        let rows = pads
            .iter()
            .enumerate()
            .filter(|(_, p)| nest.knows(&self.map, p))
            .map(|(i, p)| {
                let on = nest.placed(&self.map, &p.id);
                let broken = nest.is_broken(&self.map, &p.id);
                row(vec![
                    ("id", Value::Int(i as i64 + 1)),
                    ("name", text(&p.name)),
                    ("kind", text(p.kind.label())),
                    ("kind_icon", image(p.kind.picture())),
                    ("icon", icon("mod", on.unwrap_or(""))),
                    ("module", text(on.map_or("비어 있음", module_name))),
                    ("state_icon", image(self.state(nest, p).1)),
                    ("filled", Value::Bool(on.is_some())),
                    ("broken", Value::Bool(broken)),
                    ("selected", Value::Bool(self.pad == Some(i))),
                ])
            });
        m.set_list("pads", rows.collect());

        let pad = self.picked().map(|(p, _)| p);
        let on = pad.and_then(|p| nest.placed(&self.map, &p.id));
        m.set("pad_picked", Value::Bool(pad.is_some()));
        m.set("pad_name", text(pad.map_or("", |p| &p.name)));
        m.set("pad_kind", text(pad.map_or("", |p| p.kind.label())));
        let about = pad.map_or(String::new(), |p| match p.kind {
            PadKind::Node => {
                let r = table.and_then(|t| t.resource(&p.resource));
                format!(
                    "{} 분당 {:.0}",
                    r.map_or("", |r| r.name.as_str()),
                    p.per_minute
                )
            }
            PadKind::Base => String::from("함선 곁의 자리"),
            PadKind::Outpost => String::from("거점으로 가는 길목"),
        });
        m.set("pad_text", Value::Text(about));
        let broken = pad.is_some_and(|p| nest.is_broken(&self.map, &p.id));
        m.set("pad_broken", Value::Bool(broken));
        m.set(
            "pad_repair_ready",
            Value::Bool(match (table, pad) {
                (Some(t), Some(p)) => nest.can_repair(t, &self.map, &p.id),
                _ => false,
            }),
        );
        let price = on.and_then(|id| table?.module(id)).filter(|_| broken);
        m.set(
            "pad_repair_text",
            Value::Text(match (price, table) {
                (Some(k), Some(t)) => t.price(&k.repair),
                _ => String::new(),
            }),
        );
        m.set("pad_filled", Value::Bool(on.is_some()));
        m.set("pad_module_icon", icon("mod", on.unwrap_or("")));
        let (state, sign) = pad.map_or((String::new(), "blank"), |p| self.state(nest, p));
        m.set("pad_state", Value::Text(state));
        m.set("pad_state_icon", image(sign));
        // 내려 있는 땅에서만 내구도를 안다 — 멀리서는 멀쩡하거나 고장이거나
        let post = pad.and_then(|p| posts.iter().find(|q| q.id == p.id));
        let health = post.map_or(if broken { 0.0 } else { 1.0 }, Post::ratio);
        m.set("pad_health_ratio", Value::ratio(health));
        m.set("pad_module", text(on.map_or("비어 있음", module_name)));

        let picked = self.picked_module();
        let rows = table
            .map_or(&[][..], |t| &t.modules)
            .iter()
            .enumerate()
            .map(|(i, k)| {
                let fits = pad.is_none_or(|p| k.fits.contains(&p.kind));
                row(vec![
                    ("id", Value::Int(i as i64 + 1)),
                    ("name", text(&k.name)),
                    ("icon", icon("mod", &k.id)),
                    ("free", int(nest.free(&self.map, &k.id))),
                    ("owned", int(nest.owned(&k.id))),
                    ("fits", Value::Bool(fits)),
                    ("selected", Value::Bool(self.module == Some(i))),
                ])
            });
        m.set_list("modules", rows.collect());
        m.set("module_picked", Value::Bool(picked.is_some()));
        m.set("module_name", text(picked.map_or("", |k| &k.name)));
        m.set("module_icon", icon("mod", picked.map_or("", |k| &k.id)));
        m.set("module_text", text(picked.map_or("", |k| &k.text)));
        let state = match (table, pad, picked) {
            (Some(t), Some(p), Some(k)) => Some(nest.can_place(t, &self.map, &p.id, &k.id).err()),
            _ => None,
        };
        m.set("module_place_ready", Value::Bool(state == Some(None)));
        m.set(
            "module_place_text",
            text(match state {
                None => "자리와 모듈을 고르세요",
                Some(None) => "고른 자리에 놓습니다",
                Some(Some(why)) => why.label(),
            }),
        );
        m.set(
            "module_build_ready",
            Value::Bool(picked.is_some_and(|k| nest.can_build(k))),
        );
        let costs = picked.into_iter().flat_map(|k| &k.cost).map(|(id, need)| {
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
        m.set_list("module_costs", costs.collect());

        workshop::fill(m, self, nest);

        // 쉼터
        let here = self
            .site()
            .and_then(|s| s.pad(self.at.as_deref().unwrap_or("")));
        m.set("rest_name", text(here.map_or("", |p| &p.name)));
        let home = |p: &Pad| {
            nest.rest
                .as_ref()
                .is_some_and(|(map, at)| *map == self.map && *at == p.id)
        };
        m.set("rest_here", Value::Bool(here.is_some_and(home)));
        m.set(
            "rest_text",
            text("쉬면 체력과 탄이 차고, 정리한 거점의 적이 돌아옵니다"),
        );
        let warps = table.map_or_else(Vec::new, |t| nest.warps(t, &self.map));
        let rows = warps.into_iter().enumerate().map(|(i, p)| {
            let is_here = here.is_some_and(|h| h.id == p.id);
            let far = here.map_or(0.0, |h| Vec2::from(h.pos).distance(Vec2::from(p.pos)));
            row(vec![
                ("id", Value::Int(i as i64 + 1)),
                ("name", text(&p.name)),
                (
                    "detail",
                    Value::Text(if is_here {
                        String::from("지금 있는 곳")
                    } else {
                        format!("{far:.0}m")
                    }),
                ),
                ("here", Value::Bool(is_here)),
                ("open", Value::Bool(!is_here)),
            ])
        });
        m.set_list("warps", rows.collect());
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const MAP: &str = "wasteland";

    pub(crate) fn table() -> Arc<NestTable> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../projects/frontier");
        Arc::new(NestTable::load(&dir).unwrap().unwrap())
    }

    fn nest(table: &NestTable) -> Nest {
        let mut n = Nest::default();
        n.settle(table);
        n.landed = Some(String::from(MAP));
        n
    }

    #[test]
    fn modules_go_only_where_they_fit_and_only_as_many_as_owned() {
        let t = table();
        let mut n = nest(&t);
        let mut put = |pad: &str, module: &str| n.place(&t, MAP, pad, module);
        assert_eq!(put("base_west", "harvester"), Err(Refusal::Unfit));
        assert_eq!(put("nowhere", "warp"), Err(Refusal::Unfit));
        assert_eq!(put("base_west", "warp"), Ok(()));
        assert_eq!(put("base_west", "warp"), Err(Refusal::Same));
        assert_eq!(put("post_tower", "warp"), Ok(()));
        assert_eq!(put("base_east", "warp"), Err(Refusal::NoneLeft));
        assert_eq!(put("iron_gate", "harvester"), Ok(()));
        assert_eq!(put("resin_east", "harvester"), Ok(()));
        n.owned.insert(String::from("harvester"), 9);
        assert_eq!(
            n.place(&t, MAP, "iron_north", "harvester"),
            Err(Refusal::Limit)
        );
        assert!(n.remove(MAP, "iron_gate") && !n.remove(MAP, "iron_gate"));
        assert_eq!(n.place(&t, MAP, "iron_north", "harvester"), Ok(()));
    }

    #[test]
    fn harvesters_fill_the_store_up_to_the_cap_only_where_the_ship_landed() {
        let t = table();
        let mut n = nest(&t);
        n.place(&t, MAP, "iron_gate", "harvester").unwrap();
        assert_eq!(n.income(&t, "iron"), 6.0);
        for _ in 0..60 * 60 {
            n.tick(&t, 1.0 / 60.0);
        }
        assert_eq!(n.amount("iron"), 6, "분당 6");
        assert_eq!(n.amount("crystal"), 0);
        let full = n.tick(&t, 60.0 * 60.0);
        assert_eq!((n.amount("iron"), full.full.len()), (200, 1));
        assert_eq!(n.tick(&t, 60.0), Tick::default(), "가득 차면 멈춘다");
        n.landed = None;
        n.store.clear();
        n.tick(&t, 600.0);
        assert_eq!(n.amount("iron"), 0, "떠난 맵에서는 캐지 않는다");
    }

    #[test]
    fn building_costs_resources() {
        let t = table();
        let mut n = nest(&t);
        let h = t.module("harvester").unwrap();
        assert!(!n.build(h));
        n.store.insert(String::from("iron"), 40.5);
        n.store.insert(String::from("crystal"), 15.0);
        assert!(n.build(h) && !n.build(h));
        assert_eq!((n.owned("harvester"), n.amount("iron")), (3, 10));
    }

    #[test]
    fn a_broken_module_stops_until_it_is_repaired() {
        let t = table();
        let mut n = nest(&t);
        n.place(&t, MAP, "iron_gate", "harvester").unwrap();
        n.break_down(MAP, "nowhere");
        n.break_down(MAP, "iron_gate");
        assert_eq!(n.income(&t, "iron"), 0.0);
        n.tick(&t, 600.0);
        assert_eq!(n.amount("iron"), 0);
        // 거두거나 바꿔 놓아 수리값을 피할 수 없다
        assert!(!n.remove(MAP, "iron_gate"));
        assert_eq!(
            n.can_place(&t, MAP, "iron_gate", "harvester"),
            Err(Refusal::Broken)
        );
        assert!(!n.repair(&t, MAP, "iron_gate"));
        // 저장해도 고장 난 채다
        let mut n: Nest = serde_json::from_str(&serde_json::to_string(&n).unwrap()).unwrap();
        n.settle(&t);
        assert!(n.is_broken(MAP, "iron_gate"));
        n.store.insert(String::from("iron"), 50.0);
        let cost = t.module("harvester").unwrap().repair["iron"];
        assert!(n.repair(&t, MAP, "iron_gate") && !n.repair(&t, MAP, "iron_gate"));
        assert_eq!(n.amount("iron"), 50 - cost);
        assert_eq!(n.income(&t, "iron"), 6.0);
        assert_eq!(n.loot(&t, 1), Some("기계 코어"));
        assert_eq!(n.amount("core"), 1);
    }

    #[test]
    fn pads_are_found_by_walking_near_and_the_layout_survives_a_save() {
        let t = table();
        let mut n = nest(&t);
        let site = &t.sites[MAP];
        let iron = site.pad("iron_gate").unwrap();
        assert!(n.knows(MAP, &site.pads[0]) && !n.knows(MAP, iron));
        assert!(n.discover(&t, MAP, Vec2::ZERO).is_none());
        let at = Vec2::from(iron.pos) + Vec2::X * 5.0;
        assert_eq!(n.discover(&t, MAP, at).unwrap().id, "iron_gate");
        assert!(n.discover(&t, MAP, at).is_none(), "한 번만");
        n.place(&t, MAP, "base_west", "warp").unwrap();
        n.rest = Some((String::from(MAP), String::from("base_west")));
        let text = serde_json::to_string(&n).unwrap();
        let mut back: Nest = serde_json::from_str(&text).unwrap();
        back.settle(&t);
        assert_eq!(back, n);
        // 표에서 사라진 자리는 거두고, 쉬던 곳도 잊는다
        let mut less = NestTable::clone(&t);
        less.sites.get_mut(MAP).unwrap().pads.remove(0);
        back.settle(&less);
        assert_eq!((back.count(MAP), back.rest), (0, None));
        // 예전 저장에는 이 칸이 없다
        assert_eq!(serde_json::from_str::<Nest>("{}").unwrap(), Nest::default());
    }
}
