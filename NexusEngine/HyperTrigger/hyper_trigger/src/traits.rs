//! 특성 — 레벨마다 받는 포인트로 찍는다. 설계와 특전 목록은 `TRAIT_DESIGN.md`.
//!
//! | | |
//! |---|---|
//! | 표 | `<프로젝트>/tables/traits.json`. 없으면 특성이 없는 게임이다 |
//! | 포인트 | `레벨 - 1`. 저장하는 것은 찍은 단계뿐이다 ([`Arsenal::traits`]) |
//! | 티어 | 같은 계열의 아래 티어에 쓴 포인트로 열린다. 복합 특전은 두 계열에 쓴 포인트로 |
//! | 준비 중 | `effect` 가 없는 특전. 화면에 보이지만 찍을 수 없다 |
//! | 장비 칸 | 기본 3 + 찍은 칸, 최대 5. 줄면 넘친 무기는 보관함으로 — 가득 차 있어도 잃지 않는다 |
//!
//! **문턱은 찍을 수 있는 만큼까지만 요구한다** ([`TraitTable::reach`]). 만들어진 특전이 적은 동안 2티어가 영영
//! 닫혀 있지 않게 하기 위해서다. 특전이 늘면 저절로 표의 값(5 · 12 · 8)이 된다.
//!
//! ## 특전 더하기
//!
//! 1. 있는 효과를 쓰면 표에 한 줄. 같은 효과를 둘이 쓰면 값이 더해진다.
//! 2. 새 효과는 [`EFFECTS`] 에 한 줄(이름 · 값의 이름 · 넣을 곳)과 `sim/perks.rs` 의 값 하나, 그리고 하는 일.
//!
//! 액티브는 `sim/actives.rs` 의 `SKILLS` 에, 도구는 `sim/tools.rs` 의 `TOOLS` 에 더한다. 모르는 효과나 빠진 값은 표를 읽을 때 알린다.
//!
//! ## 액티브의 장착
//!
//! 네 칸이고 3티어는 하나만 ([`Arsenal::actives`]). 찍으면 빈 칸에 저절로 담기고, 빼고 넣고 차례를 바꾸는 것은
//! 대기실에서 한다. 칸 사이를 비워 두지 않으므로 V 가 건너뛸 빈 칸은 없다.

use std::collections::BTreeMap;
use std::path::Path;

use nexus_ui::{Row, Value, ValueMap};
use serde::Deserialize;

use crate::game_ui::image;
use crate::loot::{Arsenal, BASE_SLOTS};
use crate::sim::actives::{Loaded, SKILLS, Skill, Values};
use crate::sim::perks::Perks;
use crate::sim::rig::ShieldSpec;
use crate::sim::tools::{self, TOOLS, Tool};
use crate::slots::art;

const TABLE: &str = "tables/traits.json";
/// 장비 칸의 상한.
pub const SLOTS_MAX: usize = 5;
pub const TIERS: usize = 3;
/// 액티브를 담는 칸. 그 가운데 3티어는 하나만.
pub const ACTIVES: usize = 4;

/// 코드가 아는 효과.
struct Effect {
    id: &'static str,
    /// 표에 적을 값의 이름.
    values: &'static [&'static str],
    /// 찍은 단계의 값을 `values` 차례로 받아 넣는다.
    put: fn(&mut Perks, &[f32]),
}

const fn effect(
    id: &'static str,
    values: &'static [&'static str],
    put: fn(&mut Perks, &[f32]),
) -> Effect {
    Effect { id, values, put }
}

const EFFECTS: &[Effect] = &[
    effect("slots", &["count"], |p, v| p.slots += v[0]),
    effect("switch", &["share"], |p, v| p.switch += v[0]),
    effect("holster", &["seconds"], |p, v| p.holster = v[0]),
    effect("embers", &["share"], |p, v| p.embers += v[0]),
    effect("warm", &["share"], |p, v| p.warm += v[0]),
    effect("steady", &["times"], |p, v| p.steady = v[0]),
    effect("cross", &["share"], |p, v| p.cross += v[0]),
    effect("blast", &["share"], |p, v| p.blast += v[0]),
    effect("ward_boost", &["share"], |p, v| p.ward_boost += v[0]),
    effect("health", &["share"], |p, v| p.health += v[0]),
    effect("warm_up", &["share"], |p, v| p.warm_up += v[0]),
    effect("chain_blast", &["chance"], |p, v| p.chain_blast += v[0]),
    effect("reactive", &["over"], |p, v| p.reactive = v[0]),
    effect("adapt", &["seconds"], |p, v| p.adapt += v[0]),
    effect("unyielding", &["seconds"], |p, v| p.unyielding += v[0]),
    effect("blast_proof", &["share"], |p, v| p.blast_proof += v[0]),
    effect("crack", &["seconds"], |p, v| p.crack += v[0]),
    effect("intercept", &["times"], |p, v| p.intercept = v[0]),
    effect("siphon", &["chance", "share"], |p, v| {
        p.siphon = (v[0], v[1])
    }),
    effect("mending", &["share"], |p, v| p.mending += v[0]),
    effect("nova", &["damage", "radius"], |p, v| p.nova = (v[0], v[1])),
    effect("shove", &["range"], |p, v| p.shove += v[0]),
    effect("burn_stack", &["count", "share"], |p, v| {
        p.burn_stack = (v[0], v[1])
    }),
    effect(
        "support",
        &["chance", "wait", "damage", "radius"],
        |p, v| p.support = (v[0], v[1], v[2], v[3]),
    ),
    effect("guide", &["count", "seconds"], |p, v| {
        p.guide = (v[0], v[1])
    }),
    effect("dive", &["share", "cap"], |p, v| p.dive = (v[0], v[1])),
    effect("weakness", &["seconds", "share", "crit"], |p, v| {
        p.weakness = (v[0], v[1], v[2])
    }),
    effect("steps", &["full", "damage"], |p, v| p.steps = (v[0], v[1])),
    effect("stomp", &["seconds"], |p, v| p.stomp += v[0]),
    effect("pose", &["crit", "seconds", "cap"], |p, v| {
        p.pose = (v[0], v[1], v[2])
    }),
    effect("scout", &["range"], |p, v| p.scout += v[0]),
    effect("stack", &["count", "power"], |p, v| p.stack = (v[0], v[1])),
    effect("pay", &["chance", "shots", "seconds"], |p, v| {
        p.pay = (v[0], v[1], v[2])
    }),
    effect("sprint", &["share"], |p, v| p.sprint += v[0]),
    effect("dodge", &["share"], |p, v| p.dodge += v[0]),
    effect("ghost", &["share"], |p, v| p.ghost += v[0]),
    effect("air_aim", &["share"], |p, v| p.air_aim += v[0]),
    effect("rope", &["range"], |p, v| p.rope += v[0]),
    effect("air_moves", &["jumps", "hover"], |p, v| {
        p.air_jumps += v[0];
        p.hover += v[1];
    }),
    effect("pace", &["share"], |p, v| p.pace += v[0]),
    effect("jump_pack", &["hover", "refill"], |p, v| {
        p.hover += v[0];
        p.refuel += v[1];
    }),
    effect("grapple", &["speed", "range"], |p, v| {
        p.reel += v[0];
        p.rope += v[1];
    }),
    effect("dodges", &["count", "seconds"], |p, v| {
        p.dodges += v[0];
        p.evade += v[1];
    }),
    effect("crit", &["chance"], |p, v| p.crit += v[0]),
    effect("inertia", &["share"], |p, v| p.inertia += v[0]),
    effect("run_reload", &["share"], |p, v| p.run_reload += v[0]),
    effect("grip", &["share", "seconds"], |p, v| p.grip = (v[0], v[1])),
    effect("paper", &["count"], |p, v| p.paper += v[0]),
    effect("cull", &["share", "cap"], |p, v| p.cull = (v[0], v[1])),
    effect("heavy_blow", &["share"], |p, v| p.heavy_blow += v[0]),
    effect("hook", &["daze", "open"], |p, v| p.hook = (v[0], v[1])),
    effect("linger", &["time", "range"], |p, v| {
        p.linger += v[0];
        p.wide += v[1];
    }),
    effect("rounds", &["times"], |p, v| p.rounds = v[0]),
    effect("assist", &["wait"], |p, v| p.assist = v[0]),
    effect("first_aid", &["radius", "share"], |p, v| {
        p.aid = (v[0], v[1])
    }),
    effect("leech", &["share"], |p, v| p.leech += v[0]),
    effect("venom", &["seconds"], |p, v| p.venom += v[0]),
    effect("quiet", &["share"], |p, v| p.quiet += v[0]),
    effect("wounds", &["share"], |p, v| p.wounds += v[0]),
    effect("scrap", &["share"], |p, v| p.scrap += v[0]),
    effect("stun", &["share"], |p, v| p.stun += v[0]),
    effect("combo", &["share"], |p, v| p.combo += v[0]),
    effect("frenzy", &["seconds"], |p, v| p.frenzy += v[0]),
    effect("pulse", &["share"], |p, v| p.pulse += v[0]),
    effect("meteor", &["seconds"], |p, v| p.meteor += v[0]),
    effect("defy", &["share"], |p, v| p.defy += v[0]),
    effect("decoy", &["seconds"], |p, v| p.decoy += v[0]),
    effect("junk", &["gain", "most"], |p, v| {
        p.junk.0 += v[0];
        p.junk.1 += v[1];
    }),
    effect("blueprints", &[], |p, _| p.blueprints = true),
    effect("quick_build", &["share"], |p, v| p.quick += v[0]),
    effect("recycling", &["share"], |p, v| p.recycle += v[0]),
    effect("scrap_shield", &["cut", "radius"], |p, v| {
        p.scrap_shield = (v[0], v[1]);
    }),
    effect("electric_fence", &["range", "fill"], |p, v| {
        p.fence = (v[0], v[1]);
    }),
    effect("bleeding", &["chance", "crit", "power"], |p, v| {
        p.bleed = (v[0], v[1], v[2]);
    }),
    effect("deep_cut", &["most", "share"], |p, v| {
        p.gash = (v[0], v[1]);
    }),
    effect("remote_trigger", &[], |p, _| p.remote = true),
    effect(
        "hit_and_run",
        &["wait", "cost", "damage", "radius"],
        |p, v| p.hit_run = (v[0], v[1], v[2], v[3]),
    ),
];

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Line {
    pub id: String,
    pub name: String,
    pub text: String,
    /// 첫 포인트를 쓰면 생기는 기본 실드. 만들어 입은 실드가 있으면 그쪽을 쓴다.
    #[serde(default)]
    pub shield: Option<ShieldSpec>,
    /// 첫 포인트를 쓰면 처치할 때마다 얻는 잡동사니와 지닐 수 있는 양.
    #[serde(default)]
    pub junk: Option<(f32, f32)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Passive,
    Active,
    Tool,
}

/// 특전 하나.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Trait {
    pub id: String,
    pub name: String,
    pub line: String,
    /// 1~3. 복합 특전은 적지 않는다.
    #[serde(default)]
    pub tier: usize,
    /// 복합 특전의 다른 계열.
    #[serde(default)]
    pub with: Option<String>,
    #[serde(default)]
    pub kind: Kind,
    #[serde(default = "one")]
    pub cost: u32,
    /// `{이름}` 은 값을 그대로, `{이름%}` 는 백분율로 넣는다.
    pub text: String,
    #[serde(default)]
    pub effect: Option<String>,
    /// 값의 이름 → 단계마다의 값.
    #[serde(default)]
    pub values: BTreeMap<String, Vec<f32>>,
}

fn one() -> u32 {
    1
}

impl Trait {
    /// 단계 수.
    #[must_use]
    pub fn max(&self) -> u32 {
        self.values.values().next().map_or(1, Vec::len) as u32
    }

    /// 게임에 하는 일이 있는가.
    #[must_use]
    pub fn ready(&self) -> bool {
        self.effect.is_some()
    }

    fn effect(&self) -> Option<&'static Effect> {
        let id = self.effect.as_deref()?;
        let known = EFFECTS.iter().find(|e| e.id == id);
        known.filter(|_| self.kind == Kind::Passive)
    }

    fn skill(&self) -> Option<&'static Skill> {
        let id = self.effect.as_deref()?;
        let known = SKILLS.iter().find(|s| s.id == id);
        known.filter(|_| self.kind == Kind::Active)
    }

    fn tool(&self) -> Option<&'static Tool> {
        let id = self.effect.as_deref()?;
        let known = TOOLS.iter().find(|t| t.id == id);
        known.filter(|_| self.kind == Kind::Tool)
    }

    /// 효과가 바라는 값의 이름 — 모르는 효과면 `None`.
    fn wants(&self) -> Option<Vec<&'static str>> {
        let active = self.skill().map(|s| s.names().collect());
        let tool = || self.tool().map(|t| t.values.to_vec());
        (active.or_else(tool)).or_else(|| self.effect().map(|e| e.values.to_vec()))
    }

    fn in_line(&self, line: &str) -> bool {
        self.line == line || self.with.as_deref() == Some(line)
    }

    /// `rank` 단계(1 부터)의 설명.
    #[must_use]
    pub fn describe(&self, rank: u32) -> String {
        let mut text = self.text.clone();
        for (name, by) in &self.values {
            let v = by.get(rank as usize - 1).copied().unwrap_or(0.0);
            text = text
                .replace(
                    &format!("{{{name}%}}"),
                    &format!("{}%", (v * 100.0).round()),
                )
                .replace(&format!("{{{name}}}"), &format!("{v}"));
        }
        text
    }

    fn check(&self, table: &TraitTable) -> Result<(), String> {
        let line = |id: &str| table.lines.iter().any(|l| l.id == id);
        if !line(&self.line) || !self.with.as_deref().is_none_or(line) {
            return Err(String::from("없는 계열"));
        }
        match &self.with {
            Some(with) if *with == self.line || self.tier != 0 => {
                return Err(String::from("복합은 서로 다른 두 계열, 티어 없음"));
            }
            None if !(1..=TIERS).contains(&self.tier) => {
                return Err(format!("티어는 1~{TIERS}"));
            }
            _ => {}
        }
        if self.cost == 0 {
            return Err(String::from("포인트는 1 이상"));
        }
        let Some(id) = &self.effect else {
            return Ok(());
        };
        let Some(wants) = self.wants() else {
            return Err(format!("모르는 효과 {id}"));
        };
        if let Some(name) = wants.iter().find(|v| !self.values.contains_key(**v)) {
            return Err(format!("값 {name} 이 없음"));
        }
        if let Some(name) = self.values.keys().find(|v| !wants.contains(&v.as_str())) {
            return Err(format!("효과 {id} 에 없는 값 {name}"));
        }
        let ranks = self.max() as usize;
        if ranks == 0 || self.values.values().any(|v| v.len() != ranks) {
            return Err(String::from("단계 수는 1 이상이고 값마다 같아야 함"));
        }
        Ok(())
    }
}

/// 특성 표.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TraitTable {
    /// 티어마다 여는 데 필요한 포인트.
    pub need: [u32; TIERS],
    /// 복합 특전을 여는 데 두 계열에 각각 필요한 포인트.
    pub blend: u32,
    pub lines: Vec<Line>,
    pub traits: Vec<Trait>,
}

/// 찍을 수 없는 까닭.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// 아직 만들지 않은 특전.
    Soon,
    Full,
    /// 장비 칸이 이미 상한이다.
    Slots,
    /// 아래 티어에 포인트가 이만큼 모자란다.
    Tier(u32),
    /// 복합 — 표의 몇째 계열에 이만큼 모자란다.
    Blend(usize, u32),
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
            t.check(self).map_err(|e| format!("{} — {e}", t.name))?;
            if self.traits[..i].iter().any(|o| o.id == t.id) {
                return Err(format!("{} — 같은 id 가 둘", t.name));
            }
        }
        Ok(())
    }

    fn find(&self, id: &str) -> Option<&Trait> {
        self.traits.iter().find(|t| t.id == id)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.traits.is_empty()
    }

    /// 이 계열의 `below` 아래 티어에 지금 쓸 수 있는 포인트. 다른 계열에서 상한이 찰 수 있는 장비 칸은 뺀다.
    fn reach(&self, line: &str, below: usize) -> u32 {
        let open = self.traits.iter().filter(|t| {
            t.with.is_none()
                && t.line == line
                && t.tier < below
                && t.ready()
                && t.effect.as_deref() != Some("slots")
        });
        open.map(|t| t.cost * t.max()).sum()
    }

    /// 이 계열의 `tier` 를 여는 데 필요한 포인트.
    #[must_use]
    pub fn need(&self, line: &str, tier: usize) -> u32 {
        self.need[tier - 1].min(self.reach(line, tier))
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

    /// 이 계열의 `below` 아래 티어에 쓴 포인트. 복합 특전은 어느 계열에도 치지 않는다.
    fn spent_in(&self, table: &TraitTable, line: &str, below: usize) -> u32 {
        self.spent(table, |t| {
            t.with.is_none() && t.line == line && t.tier < below
        })
    }

    /// 아직 쓰지 않은 포인트.
    #[must_use]
    pub fn trait_points(&self, table: &TraitTable) -> u32 {
        (self.rank.level - 1).saturating_sub(self.spent(table, |_| true))
    }

    /// 이 특전의 문턱을 넘었나.
    fn unlocked(&self, table: &TraitTable, t: &Trait) -> Result<(), Refusal> {
        let Some(with) = &t.with else {
            let need = table.need(&t.line, t.tier);
            let short = need.saturating_sub(self.spent_in(table, &t.line, t.tier));
            return if short > 0 {
                Err(Refusal::Tier(short))
            } else {
                Ok(())
            };
        };
        for (i, line) in table.lines.iter().enumerate() {
            if line.id != t.line && line.id != *with {
                continue;
            }
            let need = table.blend.min(table.reach(&line.id, usize::MAX));
            let short = need.saturating_sub(self.spent_in(table, &line.id, usize::MAX));
            if short > 0 {
                return Err(Refusal::Blend(i, short));
            }
        }
        Ok(())
    }

    /// 한 단계 더 찍을 수 있나.
    ///
    /// # Errors
    /// 찍을 수 없는 까닭.
    pub fn can_invest(&self, table: &TraitTable, t: &Trait) -> Result<(), Refusal> {
        if !t.ready() {
            return Err(Refusal::Soon);
        }
        if self.trait_rank(&t.id) >= t.max() {
            return Err(Refusal::Full);
        }
        if t.effect.as_deref() == Some("slots") && self.capacity >= SLOTS_MAX {
            return Err(Refusal::Slots);
        }
        self.unlocked(table, t)?;
        if self.trait_points(table) < t.cost {
            return Err(Refusal::Points);
        }
        Ok(())
    }

    /// 표의 `i` 번 특전을 한 단계 찍는다.
    pub fn invest(&mut self, table: &TraitTable, i: usize) -> bool {
        let Some(t) = table.traits.get(i) else {
            return false;
        };
        if self.can_invest(table, t).is_err() {
            return false;
        }
        *self.traits.entry(t.id.clone()).or_insert(0) += 1;
        if t.kind == Kind::Active && self.room_for(table, t) {
            self.actives.push(t.id.clone());
        }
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

    /// 표나 저장 파일이 바뀌어 맞지 않게 된 것만 되돌려 준다 — 없어진 특전, 줄어든 단계, 문턱이 닫힌 것.
    /// 레벨보다 많이 썼으면 무엇을 뺄지 알 수 없으므로 모두 되돌린다. 표를 못 읽었으면 건드리지 않는다.
    pub fn settle_traits(&mut self, table: &TraitTable) {
        if !table.is_empty() {
            let find = |id: &str| table.traits.iter().find(|t| t.id == id && t.ready());
            self.traits.retain(|id, rank| {
                *rank = (*rank).min(find(id).map_or(0, Trait::max));
                *rank > 0
            });
            // 하나를 빼면 그것으로 열렸던 것도 닫힌다
            while let Some(id) = table
                .traits
                .iter()
                .filter(|t| self.trait_rank(&t.id) > 0 && self.unlocked(table, t).is_err())
                .map(|t| t.id.clone())
                .next()
            {
                self.traits.remove(&id);
            }
            if self.spent(table, |_| true) >= self.rank.level {
                self.traits.clear();
            }
        }
        self.fit_slots(table);
    }

    /// 찍은 특전의 값 — 월드가 쓴다.
    #[must_use]
    pub fn perks(&self, table: &TraitTable) -> Perks {
        let mut p = Perks {
            helper_element: self.helper_element,
            ..Perks::default()
        };
        for t in &table.traits {
            let Some(i) = (self.trait_rank(&t.id) as usize).checked_sub(1) else {
                continue;
            };
            let Some(effect) = t.effect() else { continue };
            let value = |name: &&str| t.values.get(*name)?.get(i).copied();
            if let Some(v) = effect.values.iter().map(value).collect::<Option<Vec<_>>>() {
                (effect.put)(&mut p, &v);
            }
        }
        for line in &table.lines {
            if line.shield.is_some() && self.spent_in(table, &line.id, usize::MAX) > 0 {
                p.ward = line.shield;
            }
            if let Some((gain, most)) = line.junk
                && self.spent_in(table, &line.id, usize::MAX) > 0
            {
                p.junk.0 += gain;
                p.junk.1 += most;
            }
        }
        p
    }

    /// 빈 칸이 있고, 3티어면 다른 3티어가 없는가.
    fn room_for(&self, table: &TraitTable, t: &Trait) -> bool {
        let top = |id: &String| table.find(id).is_some_and(|o| o.tier == TIERS);
        self.actives.len() < ACTIVES && !(t.tier == TIERS && self.actives.iter().any(top))
    }

    /// 몇째 칸에 담겨 있나 (0 부터).
    #[must_use]
    pub fn active_slot(&self, id: &str) -> Option<usize> {
        self.actives.iter().position(|a| a == id)
    }

    /// 찍은 액티브를 담거나 뺀다. 3티어를 담으면 먼저 담긴 3티어의 자리를 대신한다. 칸이 없으면 `false`.
    pub fn toggle_active(&mut self, table: &TraitTable, i: usize) -> bool {
        let Some(t) = table.traits.get(i).filter(|t| self.has_active(t)) else {
            return false;
        };
        if let Some(at) = self.active_slot(&t.id) {
            self.actives.remove(at);
            return true;
        }
        let top = |id: &String| table.find(id).is_some_and(|o| o.tier == TIERS);
        if t.tier == TIERS
            && let Some(at) = self.actives.iter().position(top)
        {
            self.actives[at] = t.id.clone();
            return true;
        }
        let room = self.room_for(table, t);
        if room {
            self.actives.push(t.id.clone());
        }
        room
    }

    /// 찍은 액티브인가.
    #[must_use]
    pub fn has_active(&self, t: &Trait) -> bool {
        t.kind == Kind::Active && t.ready() && self.trait_rank(&t.id) > 0
    }

    /// 두 칸의 차례를 바꾼다.
    pub fn swap_actives(&mut self, a: usize, b: usize) -> bool {
        let ok = a != b && a.max(b) < self.actives.len();
        if ok {
            self.actives.swap(a, b);
        }
        ok
    }

    /// 담은 액티브 — 월드가 쓴다.
    #[must_use]
    pub fn skills(&self, table: &TraitTable) -> Vec<Loaded> {
        let load = |id: &String| {
            let t = table.find(id)?;
            let i = (self.trait_rank(id) as usize).checked_sub(1)?;
            let skill = t.skill()?;
            let value = |name: &str| t.values.get(name).and_then(|v| v.get(i)).copied();
            let mut values = Values::default();
            for (to, name) in values.iter_mut().zip(skill.values) {
                *to = value(name)?;
            }
            Some(Loaded {
                art: t.id.clone(),
                skill,
                name: t.name.clone(),
                wait: value("wait")?,
                seconds: value("seconds").unwrap_or(0.0),
                values,
            })
        };
        self.actives.iter().filter_map(load).collect()
    }

    /// 찍은 도구 — 월드가 쓴다. 「개조 도면」 이 없으면 모두 기본 종류다.
    #[must_use]
    pub fn tools(&self, table: &TraitTable) -> Vec<tools::Loaded> {
        let free = self.perks(table).blueprints;
        let load = |t: &Trait| {
            let tool = t.tool()?;
            let i = (self.trait_rank(&t.id) as usize).checked_sub(1)?;
            let mut values = tools::Values::default();
            for (to, name) in values.iter_mut().zip(tool.values) {
                *to = t.values.get(*name)?.get(i).copied()?;
            }
            let picked = self.tool_modes.get(tool.id).filter(|_| free);
            let mode = picked.and_then(|p| tool.modes.iter().position(|m| m.id == p));
            Some(tools::Loaded {
                tool,
                name: t.name.clone(),
                values,
                mode: mode.unwrap_or(0),
            })
        };
        table.traits.iter().filter_map(load).collect()
    }

    /// `TOOLS` 의 `i` 번 도구를 다음 종류로. 고를 수 없으면 `false`.
    pub fn cycle_tool(&mut self, table: &TraitTable, i: usize) -> bool {
        let mine = self.tools(table);
        let Some(tool) = TOOLS.get(i) else {
            return false;
        };
        let Some(l) = mine.iter().find(|l| l.tool.id == tool.id) else {
            return false;
        };
        if !self.perks(table).blueprints {
            return false;
        }
        let next = &tool.modes[(l.mode + 1) % tool.modes.len()];
        self.tool_modes
            .insert(tool.id.to_owned(), next.id.to_owned());
        true
    }

    /// 되돌렸거나 표에서 없어진 액티브를 칸에서 뺀다.
    fn fit_actives(&mut self, table: &TraitTable) {
        for id in std::mem::take(&mut self.actives) {
            if let Some(t) = table.find(&id)
                && self.has_active(t)
                && self.room_for(table, t)
                && self.active_slot(&id).is_none()
            {
                self.actives.push(id);
            }
        }
    }

    /// 장비 칸과 액티브 칸을 찍은 특전에 맞춘다.
    fn fit_slots(&mut self, table: &TraitTable) {
        if !table.is_empty() {
            self.fit_actives(table);
        }
        let more = self.perks(table).slots as usize;
        self.capacity = (BASE_SLOTS + more).min(SLOTS_MAX);
        let extra = self
            .equipped
            .split_off(self.equipped.len().min(self.capacity));
        self.stash.extend(extra);
    }
}

/// 특성 화면의 값. `at` 은 펼친 계열, `home` 은 되돌릴 수 있는 곳(대기실)인가.
///
/// `picked` 는 차례를 바꾸려고 고른 액티브 칸.
pub fn fill(
    m: &mut ValueMap,
    a: &Arsenal,
    table: &TraitTable,
    (at, picked): (usize, Option<usize>),
    home: bool,
) {
    let int = |v: u32| Value::Int(i64::from(v));
    let left = a.trait_points(table);
    m.set("trait_points", int(left));
    m.set("trait_total", int(a.rank.level - 1));
    m.set("trait_slots", int(a.capacity as u32));
    m.set(
        "trait_respec_ready",
        Value::Bool(home && !a.traits.is_empty()),
    );
    for n in 0..ACTIVES {
        let name = a.actives.get(n).and_then(|id| table.find(id));
        let name = name.map_or("빈 칸", |t| &t.name);
        let label = Value::Text(format!("{} {name}", n + 1));
        m.set(format!("trait_act_{}", n + 1).as_str(), label);
        let on = Value::Bool(picked == Some(n));
        m.set(format!("trait_act_on_{}", n + 1).as_str(), on);
    }
    let note = if home {
        "액티브를 누르면 넣고 빼고, 두 칸을 누르면 차례가 바뀝니다"
    } else {
        "되돌리기와 액티브 장착은 대기실에서 할 수 있습니다"
    };
    m.set("trait_note", Value::Text(note.to_owned()));
    for (n, line) in table.lines.iter().enumerate() {
        let spent = a.spent_in(table, &line.id, usize::MAX);
        let n = n + 1;
        m.set(
            format!("trait_line_{n}").as_str(),
            Value::Text(format!("{} · {spent}", line.name)),
        );
        m.set(
            format!("trait_line_on_{n}").as_str(),
            Value::Bool(n == at + 1),
        );
    }
    let Some(line) = table.lines.get(at) else {
        return;
    };
    m.set("trait_line_text", Value::Text(line.text.clone()));
    for tier in 1..=TIERS {
        let need = table.need(&line.id, tier);
        let head = if need == 0 {
            format!("{tier}티어")
        } else {
            let spent = a.spent_in(table, &line.id, tier).min(need);
            format!("{tier}티어 · {spent}/{need}")
        };
        m.set(format!("trait_tier_{tier}").as_str(), Value::Text(head));
        // 복합 특전은 두 계열 모두의 마지막 열 끝에
        let own = table
            .traits
            .iter()
            .enumerate()
            .filter(|(_, t)| t.with.is_none() && t.line == line.id && t.tier == tier);
        let blends = table
            .traits
            .iter()
            .enumerate()
            .filter(|(_, t)| tier == TIERS && t.with.is_some() && t.in_line(&line.id));
        let rows = own.chain(blends).map(|(i, t)| row(a, table, i, t));
        m.set_list(format!("traits_{tier}").as_str(), rows.collect());
    }
}

fn row(a: &Arsenal, table: &TraitTable, i: usize, t: &Trait) -> Row {
    let rank = a.trait_rank(&t.id);
    let state = a.can_invest(table, t);
    let note = match state {
        Ok(()) => format!("{}포인트", t.cost),
        Err(Refusal::Soon) => String::from("준비 중"),
        Err(Refusal::Full) if t.kind == Kind::Active => a
            .active_slot(&t.id)
            .map_or_else(|| String::from("빼 둠"), |n| format!("{}번 칸", n + 1)),
        Err(Refusal::Full) => String::from("완료"),
        Err(Refusal::Slots) => format!("최대 {SLOTS_MAX}칸"),
        Err(Refusal::Tier(n)) => format!("아래 티어에 {n} 더"),
        Err(Refusal::Blend(line, n)) => format!("{}에 {n} 더", table.lines[line].name),
        Err(Refusal::Points) => String::from("포인트 부족"),
    };
    let name = match (t.kind, &t.with) {
        (_, Some(_)) => format!("복합 · {}", t.name),
        (Kind::Active, _) => format!("액티브 · {}", t.name),
        (Kind::Tool, _) => format!("도구 · {}", t.name),
        (Kind::Passive, _) => t.name.clone(),
    };
    let picture = match t.kind {
        Kind::Active => format!("skill_{}", t.id),
        Kind::Tool => format!("tool_{}", t.effect.as_deref().unwrap_or(&t.id)),
        Kind::Passive => format!("trait_{}", t.id),
    };
    let steps = if t.ready() {
        format!("{rank}/{}", t.max())
    } else {
        String::new()
    };
    Row::from([
        (String::from("id"), Value::Int(i as i64)),
        (String::from("icon"), image(art(&[&picture]))),
        (String::from("name"), Value::Text(name)),
        (String::from("rank"), Value::Text(steps)),
        (
            String::from("text"),
            Value::Text(t.describe((rank + 1).min(t.max()))),
        ),
        (String::from("note"), Value::Text(note)),
        (String::from("open"), Value::Bool(state.is_ok())),
        (String::from("taken"), Value::Bool(rank > 0)),
        (
            String::from("locked"),
            Value::Bool(matches!(
                state,
                Err(Refusal::Soon | Refusal::Slots | Refusal::Tier(_) | Refusal::Blend(..))
            )),
        ),
        (
            String::from("special"),
            Value::Bool(t.kind != Kind::Passive || t.with.is_some()),
        ),
    ])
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

    fn take(a: &mut Arsenal, t: &TraitTable, id: &str, ranks: u32) {
        for _ in 0..ranks {
            assert!(a.invest(t, at(t, id)), "{id}");
        }
    }

    /// 특전이 넉넉한 표 — 다 만들어졌을 때의 문턱을 본다.
    fn full() -> TraitTable {
        let mut traits = Vec::new();
        for line in ["a", "b", "c"] {
            for (tier, n) in [(1, 3), (2, 5), (3, 2)] {
                for i in 0..n {
                    let ranks = ["[1,2,3]", "[1,2]", "[1]"][tier - 1];
                    traits.push(format!(
                        r#"{{"id":"{line}{tier}{i}","name":"","line":"{line}","tier":{tier},"text":"","effect":"leech","values":{{"share":{ranks}}}}}"#
                    ));
                }
            }
        }
        traits.push(String::from(
            r#"{"id":"ab","name":"","line":"a","with":"b","text":"","effect":"leech","values":{"share":[1]}}"#,
        ));
        let line = |id| format!(r#"{{"id":"{id}","name":"","text":""}}"#);
        let table: TraitTable = serde_json::from_str(&format!(
            r#"{{"need":[0,5,12],"blend":8,"lines":[{},{},{}],"traits":[{}]}}"#,
            line("a"),
            line("b"),
            line("c"),
            traits.join(",")
        ))
        .unwrap();
        table.check().unwrap();
        table
    }

    #[test]
    fn the_table_matches_the_design() {
        let t = table().traits;
        assert_eq!((t.need, t.blend, t.lines.len()), ([0, 5, 12], 8, 3));
        for line in &t.lines {
            let own = |x: &&Trait| x.line == line.id && x.with.is_none();
            let slots: Vec<_> = t
                .traits
                .iter()
                .filter(own)
                .filter(|x| x.effect.as_deref() == Some("slots"))
                .map(|x| (x.tier, x.cost))
                .collect();
            assert_eq!(slots, [(2, 2)], "{}", line.name);
            for tier in 1..=TIERS {
                assert!(t.traits.iter().filter(own).any(|x| x.tier == tier));
            }
        }
        for x in &t.traits {
            let most = if x.kind != Kind::Active {
                [1, 3, 2, 1][x.tier]
            } else {
                1
            };
            assert!((1..=most).contains(&x.max()), "{}", x.name);
            for rank in 1..=x.max() {
                assert!(!x.describe(rank).contains('{'), "{}", x.name);
            }
        }
    }

    #[test]
    fn mistakes_in_the_table_are_reported() {
        let base = || full();
        let broken = |f: fn(&mut Trait)| {
            let mut t = base();
            f(&mut t.traits[0]);
            t.check().unwrap_err()
        };
        assert!(broken(|t| t.effect = Some(String::from("gone"))).contains("모르는 효과"));
        assert!(broken(|t| t.values.clear()).contains("share"));
        assert!(
            broken(|t| {
                t.values.insert(String::from("radius"), vec![1.0; 3]);
            })
            .contains("radius")
        );
        assert!(broken(|t| t.tier = 4).contains("티어"));
        assert!(broken(|t| t.with = Some(String::from("b"))).contains("복합"));
        assert!(broken(|t| t.line = String::from("z")).contains("계열"));
        assert!(broken(|t| t.id = String::from("a11")).contains("같은 id"));
    }

    #[test]
    fn tiers_open_at_five_and_twelve_and_blends_at_eight_and_eight() {
        let t = full();
        let (_, mut a) = hero(1);
        let state = |a: &Arsenal, id: &str| a.can_invest(&t, &t.traits[at(&t, id)]);
        assert_eq!(state(&a, "a10"), Err(Refusal::Points), "1레벨");
        a.rank.level = 30;
        assert_eq!(state(&a, "a20"), Err(Refusal::Tier(5)));
        take(&mut a, &t, "a10", 3);
        take(&mut a, &t, "a11", 2);
        assert_eq!(state(&a, "a20"), Ok(()));
        assert_eq!(state(&a, "a30"), Err(Refusal::Tier(7)));
        assert_eq!(state(&a, "b20"), Err(Refusal::Tier(5)), "계열마다 따로");
        assert_eq!(state(&a, "ab"), Err(Refusal::Blend(0, 3)));
        take(&mut a, &t, "a20", 2);
        take(&mut a, &t, "a21", 1);
        assert_eq!(state(&a, "ab"), Err(Refusal::Blend(1, 8)));
        for id in ["b10", "b11"] {
            take(&mut a, &t, id, 3);
        }
        take(&mut a, &t, "b20", 2);
        take(&mut a, &t, "ab", 1);
        assert_eq!(state(&a, "ab"), Err(Refusal::Full));
        // 복합에 쓴 포인트는 계열을 열지 않는다
        assert_eq!(state(&a, "a30"), Err(Refusal::Tier(4)));
        take(&mut a, &t, "a21", 1);
        take(&mut a, &t, "a22", 2);
        take(&mut a, &t, "a23", 1);
        take(&mut a, &t, "a30", 1);
        assert_eq!(a.perks(&t).leech, 22.0, "같은 효과는 더해진다");
    }

    /// 만들어진 특전이 적은 동안에는 찍을 수 있는 만큼만 요구한다 — 막힌 특전이 없어야 한다.
    #[test]
    fn everything_that_works_can_be_reached() {
        let (loot, _) = hero(30);
        let t = &loot.traits;
        for x in t.traits.iter().filter(|x| x.ready()) {
            let mut a = hero(30).1;
            while !a.invest(t, at(t, &x.id)) {
                // 복합은 아직 모자란 계열에
                let line = match a.can_invest(t, x) {
                    Err(Refusal::Blend(i, _)) => &t.lines[i].id,
                    _ => &x.line,
                };
                let lower = t.traits.iter().position(|o| {
                    o.line == *line
                        && (x.with.is_some() || o.tier < x.tier)
                        && o.effect.as_deref() != Some("slots")
                        && a.can_invest(t, o).is_ok()
                });
                assert!(a.invest(t, lower.unwrap_or(usize::MAX)), "{}", x.name);
            }
        }
        let soon = t.traits.iter().find(|x| !x.ready()).unwrap();
        assert_eq!(hero(30).1.can_invest(t, soon), Err(Refusal::Soon));
    }

    /// 표의 값이 단계마다 그대로 효과가 된다.
    #[test]
    fn ranks_turn_into_perks() {
        let (loot, mut a) = hero(30);
        let t = &loot.traits;
        assert_eq!(a.perks(t), Perks::default());
        for x in (t.traits.iter()).filter(|x| x.ready() && x.kind == Kind::Passive) {
            let mut last = Perks::default();
            for rank in 1..=x.max() {
                a.traits = [(x.id.clone(), rank)].into();
                let p = a.perks(t);
                assert_ne!(p, last, "{} {rank}단계", x.name);
                last = p;
            }
        }
        a.traits = [("holster_reload", 3), ("afterimage", 2), ("not_yet", 1)]
            .map(|(id, n)| (id.to_owned(), n))
            .into();
        let p = a.perks(t);
        assert_eq!((p.holster, p.ghost, p.defy), (4.0, 0.3, 0.3));
        // 기본 실드는 화력전에 쓴 동안만
        assert!(p.ward.is_some_and(|s| s.amount < 0.2));
        a.traits.remove("holster_reload");
        assert_eq!(a.perks(t).ward, None);
        // 분해하면 재료가 더
        let mut scrap = loot.clone();
        scrap.traits = serde_json::from_str(
            r#"{"need":[0,5,12],"blend":8,"lines":[{"id":"a","name":"","text":""}],"traits":[
            {"id":"s","name":"","line":"a","tier":1,"text":"","effect":"scrap","values":{"share":[0.5]}}]}"#,
        )
        .unwrap();
        let item = loot.roll(crate::spec::Rarity::Epic, &mut || 0.5);
        let plain = a.salvage(&item, &loot).0;
        a.traits = [(String::from("s"), 1)].into();
        assert_eq!(
            a.salvage(&item, &scrap).0,
            (plain as f32 * 1.5).round() as u32
        );
    }

    #[test]
    fn two_lines_fill_the_slots_and_the_third_is_refused() {
        let (loot, mut a) = hero(30);
        let t = &loot.traits;
        for id in ["extra_belt", "light_load", "hidden_holster"] {
            let line = t.traits[at(t, id)].line.clone();
            // 문턱을 열 만큼만
            while a.can_invest(t, &t.traits[at(t, id)]).is_err()
                && let Some(i) = (t.traits.iter())
                    .position(|x| x.line == line && x.tier == 1 && a.can_invest(t, x).is_ok())
            {
                assert!(a.invest(t, i));
            }
            let done = a.invest(t, at(t, id));
            assert_eq!(done, id != "hidden_holster");
        }
        assert_eq!(a.capacity, SLOTS_MAX);
        let last = &t.traits[at(t, "hidden_holster")];
        assert_eq!(a.can_invest(t, last), Err(Refusal::Slots));
    }

    /// 칸이 줄 때 무기도 끼운 부품도 잃지 않는다 — 보관함이 가득 차 있어도.
    #[test]
    fn respec_moves_extra_weapons_to_the_stash() {
        let (loot, mut a) = hero(30);
        let t = &loot.traits;
        take(&mut a, t, "holster_reload", 3);
        take(&mut a, t, "shield_boost", 2);
        take(&mut a, t, "extra_belt", 1);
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
    fn only_what_no_longer_fits_is_given_back() {
        let t = full();
        let (_, mut a) = hero(30);
        take(&mut a, &t, "a10", 3);
        take(&mut a, &t, "a11", 2);
        take(&mut a, &t, "a20", 2);
        take(&mut a, &t, "b10", 2);
        let good = a.clone();
        a.settle_traits(&t);
        assert_eq!(a, good);
        // 표를 못 읽은 동안에는 그대로 둔다
        a.settle_traits(&TraitTable::default());
        assert_eq!(a.traits, good.traits);
        // 없어진 특전 — 그것으로 열린 2티어까지만 돌려받는다
        let mut less = t.clone();
        less.traits.retain(|x| x.id != "a11");
        a.settle_traits(&less);
        assert_eq!(
            a.traits,
            [(String::from("a10"), 3), (String::from("b10"), 2)].into()
        );
        // 단계가 줄거나 아직 만들지 않은 것이 되어도
        less.traits[0]
            .values
            .insert(String::from("share"), vec![1.0]);
        let b = less.traits.iter_mut().find(|x| x.id == "b10").unwrap();
        b.effect = None;
        a.settle_traits(&less);
        assert_eq!(a.traits, [(String::from("a10"), 1)].into());
        // 레벨보다 많이 썼으면 모두
        let mut low = good;
        low.rank.level = 3;
        low.settle_traits(&t);
        assert!(low.traits.is_empty());
    }

    fn learn(a: &mut Arsenal, t: &TraitTable, id: &str) {
        while a.trait_rank(id) == 0 && !a.invest(t, at(t, id)) {
            let line = &t.traits[at(t, id)].line;
            let tier = t.traits[at(t, id)].tier;
            let lower = t.traits.iter().position(|x| {
                x.line == *line
                    && x.tier < tier
                    && x.kind == Kind::Passive
                    && x.effect.as_deref() != Some("slots")
                    && a.can_invest(t, x).is_ok()
            });
            assert!(a.invest(t, lower.unwrap()), "{id}");
        }
    }

    #[test]
    fn four_slots_hold_only_one_from_the_top_tier() {
        let (loot, mut a) = hero(60);
        let t = &loot.traits;
        for id in ["blink", "rewind", "dash_run", "kamikaze", "pension"] {
            learn(&mut a, t, id);
        }
        assert_eq!(a.actives, ["blink", "dash_run", "kamikaze", "pension"]);
        assert!(a.toggle_active(t, at(t, "rewind")), "3티어끼리는 바꾼다");
        assert_eq!(a.actives[0], "rewind");
        assert_eq!(a.skills(t).len(), ACTIVES);
        assert!(a.toggle_active(t, at(t, "kamikaze")));
        assert_eq!(a.actives, ["rewind", "dash_run", "pension"]);
        assert!(a.swap_actives(0, 2) && !a.swap_actives(0, 3));
        assert_eq!(a.actives, ["pension", "dash_run", "rewind"]);
        // 찍지 않은 것과 패시브는 담기지 않는다
        assert!(!a.toggle_active(t, at(t, "hacking")));
        let kept = a.clone();
        a.settle_traits(t);
        assert_eq!(a.actives, kept.actives);
        a.respec(t);
        assert!(a.actives.is_empty());
    }

    /// 모든 액티브가 표에 있고, 켜 두는 것은 대기가 더 길다.
    #[test]
    fn every_skill_is_in_the_table() {
        let t = table().traits;
        for s in SKILLS {
            let own = t.traits.iter().find(|x| x.effect.as_deref() == Some(s.id));
            let x = own.unwrap_or_else(|| panic!("{}", s.id));
            assert_eq!(x.kind, Kind::Active);
            let of = |name: &str| x.values.get(name).map_or(0.0, |v| v[0]);
            assert!(of("wait") > of("seconds"), "{}", x.name);
        }
    }
}
