//! 장비 — 강화·인챈트·고유효과. 아이템 한 개(한 칸)만의 상태는 [`ItemExtra`] 가 든다.
//!
//! # 장비 인스턴스
//!
//! 가방 칸·장착 칸·창고 칸·땅의 더미는 [`ItemStack`] 하나이고, 그 안의 [`ItemExtra`] 가
//! **강화 수치**와 **인챈트 하나**를 든다. 칸을 옮길 때 통째로 옮기므로 상태가 따라간다.
//! 평범한 것(강화 0·인챈트 없음)끼리만 겹친다 — 장비는 원래 한 칸에 하나라 바뀌는 것이 없다.
//!
//! # 능력치가 들어가는 곳
//!
//! 장착할 때마다(`refresh_stats`) 장착한 것마다 더한다:
//!
//! | 무엇 | 어디로 |
//! |---|---|
//! | 강화 +N | 기본 공격이 있는 장비는 `attack_per_level × N`, 기본 방어가 있으면 `defense_per_level × N` — 장비 합계(`equip_attack`·`equip_defense`) |
//! | 고유효과·인챈트의 [`GearPower`] `attack`·`defense`·`stats` | 장비 합계와 같은 자리 (직업 수식의 입력) |
//! | `bonus` (최대 HP·MP·공격·방어·이동 %) | 파생값에 바로 — 특성 보너스와 같은 자리 |
//! | `procs` | 피해를 줄 때마다 굴린다 (아래) |
//!
//! # 발동 효과 (proc)
//!
//! 장착한 장비(고유효과 + 인챈트)의 [`Proc`] 은 그 유닛이 **피해를 줄 때마다** 확률(천분율)로 굴린다.
//! 효과는 스킬 효과 어휘 그대로 — 맞은 적에게(`Target`·`Enemies`) 피해·버프, 자신에게(`Caster`) 회복·버프.
//! 발동한 효과의 피해는 다시 발동을 부르지 않는다(연쇄 금지). 난수는 월드의 시드 난수 하나.
//!
//! # 강화 — NPC 기능 [`Service::Enhance`](crate::Service::Enhance), [`Intent::Enhance`](crate::Intent::Enhance)
//!
//! 강화 표([`EnhanceDef`])의 `steps[N]` 이 +N → +N+1 이다. 재료·재화를 먼저 치르고 확률을 굴린다:
//! 성공이면 +1, 실패면 그 단계의 [`EnhanceFail`] — 그대로·한 단계 내림·장비 파괴. 마지막 단계 너머는 `MaxEnhance`.
//!
//! # 인챈트 — [`Intent::Enchant`](crate::Intent::Enchant)
//!
//! 인챈트 표([`EnchantDef`])의 `scroll` 아이템(소모품 가방의 재료)을 장비에 쓴다 — NPC 가 필요 없다.
//! `slots` 가 비어 있지 않으면 그 장비 자리에만. **소켓**([`SocketRule`] — 강화가 오를수록 칸이 열린다)의
//! 빈 칸에 넣고, 다 찼으면 마지막 칸을 **덮어쓴다**. 같은 인챈트는 두 번 붙지 않는다. 주문서 하나가 사라진다.
//!
//! [`ItemExtra`]: crate::ItemExtra
//! [`ItemStack`]: crate::ItemStack

use std::collections::HashMap;

use nexus_core::Entity;

use crate::authority::{Event, Rejection};
use crate::combat::{Affects, SkillEffect, SkillId};
use crate::item::{BagKind, EnchantId, EquipPos, EquipSlot, ItemExtra, ItemId, ItemKind};
use crate::trade::{Price, Service};
use crate::traits::TraitBonus;
use crate::world::SimWorld;

/// 장비가 주는 힘 — 아이템 고유효과와 인챈트가 같은 모양이다.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GearPower {
    /// 장비 합계에 더하는 공격·방어 (직업 수식의 `equip_attack`·`equip_defense`).
    pub attack: u32,
    pub defense: u32,
    /// 기본 스탯 보너스 `(스탯 번호, 더하는 값)` — 장비의 \`stats\` 와 같은 자리.
    pub stats: Vec<(usize, i64)>,
    /// 파생값에 바로 더하는 것 (최대 HP·MP·공격·방어·이동 %).
    pub bonus: TraitBonus,
    /// 피해를 줄 때 굴리는 발동 효과.
    pub procs: Vec<Proc>,
}

/// 발동 효과 하나 — 확률(천분율)과 스킬 효과.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Proc {
    pub chance_per_mille: u32,
    /// `to`: `Target`·`Enemies` = 맞은 적, `Caster`·`AlliesAndCaster` = 자신, `Allies` = 자신.
    pub effect: SkillEffect,
}

/// 인챈트 하나.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EnchantDef {
    /// 이 인챈트를 바르는 주문서 아이템 (소모품 가방). 없으면 주문서로는 바를 수 없다.
    pub scroll: Option<ItemId>,
    /// 바를 수 있는 장비 자리 — 비면 어디든.
    pub slots: Vec<EquipSlot>,
    pub power: GearPower,
}

/// 강화에 실패했을 때.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum EnhanceFail {
    /// 그대로 (재료만 잃는다).
    #[default]
    Keep,
    /// 한 단계 내린다.
    Down,
    /// 장비가 부서진다.
    Destroy,
}

/// 강화 한 단계 (+N → +N+1).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EnhanceStep {
    /// 성공 확률 (천분율, 1000 = 반드시).
    pub chance_per_mille: u32,
    pub price: Option<Price>,
    /// 재료 `(아이템, 개수)` — 두 가방을 합쳐 센다.
    pub materials: Vec<(ItemId, u32)>,
    pub fail: EnhanceFail,
}

/// 강화 표 — 모든 장비가 같은 표를 쓴다.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EnhanceDef {
    /// `steps[N]` = +N → +N+1. 길이가 곧 최대 강화.
    pub steps: Vec<EnhanceStep>,
    /// 기본 공격이 있는 장비가 한 단계마다 얻는 공격.
    pub attack_per_level: u32,
    /// 기본 방어가 있는 장비가 한 단계마다 얻는 방어.
    pub defense_per_level: u32,
    /// 보호 주문서 — 지니고 있으면 내려가거나 부서질 실패에서 한 장을 쓰고 장비를 지킨다.
    pub protect: Option<ItemId>,
}

/// 강화·인챈트할 장비가 어디 있나.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GearRef {
    /// 장비 가방의 칸.
    Bag(u16),
    /// 장착 칸.
    Worn(EquipPos),
}

/// 강화 결과.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EnhanceOutcome {
    Success,
    /// 실패 — 그대로.
    Kept,
    /// 실패 — 한 단계 내려갔다.
    Dropped,
    /// 실패 — 장비가 부서졌다.
    Destroyed,
    /// 실패했지만 보호 주문서가 막았다 — 그대로 (주문서 한 장을 썼다).
    Protected,
}

/// 장비 규칙 표.
#[derive(Clone, Debug, Default)]
pub(crate) struct Gear {
    pub(crate) powers: HashMap<ItemId, GearPower>,
    pub(crate) enchants: HashMap<EnchantId, EnchantDef>,
    pub(crate) enhance: Option<EnhanceDef>,
    pub(crate) sockets: SocketRule,
    /// 발동 효과를 적용하는 중 — 그 피해가 다시 발동을 부르지 않게.
    pub(crate) in_proc: bool,
}

/// 인챈트 소켓 수 — `base` 칸에서 시작해 강화 `every` 단계마다 한 칸씩 (최대 [`crate::item::MAX_SOCKETS`]).
/// `every` 가 0 이면 늘지 않는다. 기본값은 한 칸 (예전 동작).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SocketRule {
    pub base: u8,
    pub every: u8,
}

impl Default for SocketRule {
    fn default() -> Self {
        Self { base: 1, every: 0 }
    }
}

impl SocketRule {
    /// 강화 `enhance` 인 장비가 쓸 수 있는 소켓 수.
    #[must_use]
    pub fn open(self, enhance: u8) -> usize {
        let more = enhance.checked_div(self.every).unwrap_or(0);
        usize::from(self.base.saturating_add(more)).clamp(1, crate::item::MAX_SOCKETS)
    }
}

/// 장착한 장비들이 더하는 것 — `refresh_stats` 가 쓴다.
#[derive(Clone, Debug, Default)]
pub(crate) struct GearTotals {
    pub(crate) attack: u32,
    pub(crate) defense: u32,
    pub(crate) stats: Vec<(usize, i64)>,
    pub(crate) bonus: TraitBonus,
}

impl SimWorld {
    /// 아이템의 고유효과 (설정 작업).
    pub fn define_item_power(&mut self, item: ItemId, power: GearPower) {
        self.gear.powers.insert(item, power);
    }

    /// 인챈트 (설정 작업).
    pub fn define_enchant(&mut self, id: EnchantId, def: EnchantDef) {
        self.gear.enchants.insert(id, def);
    }

    /// 인챈트 소켓 규칙 (설정 작업).
    pub fn set_sockets(&mut self, rule: SocketRule) {
        self.gear.sockets = rule;
    }

    /// 장비가 쓸 수 있는 인챈트 소켓 수 — 화면이 빈 칸을 보여 줄 때.
    #[must_use]
    pub fn open_sockets(&self, extra: ItemExtra) -> usize {
        self.gear.sockets.open(extra.enhance)
    }

    /// 강화 표 (설정 작업).
    pub fn set_enhance(&mut self, def: Option<EnhanceDef>) {
        self.gear.enhance = def;
    }

    #[must_use]
    pub fn item_power(&self, item: ItemId) -> Option<&GearPower> {
        self.gear.powers.get(&item)
    }

    #[must_use]
    pub fn enchant_def(&self, id: EnchantId) -> Option<&EnchantDef> {
        self.gear.enchants.get(&id)
    }

    #[must_use]
    pub fn enhance_def(&self) -> Option<&EnhanceDef> {
        self.gear.enhance.as_ref()
    }

    /// 이 주문서가 바르는 인챈트.
    #[must_use]
    pub fn enchant_of_scroll(&self, scroll: ItemId) -> Option<EnchantId> {
        let mut found: Vec<EnchantId> = self
            .gear
            .enchants
            .iter()
            .filter(|(_, d)| d.scroll == Some(scroll))
            .map(|(id, _)| *id)
            .collect();
        found.sort();
        found.first().copied()
    }

    /// 강화 +N 이 더하는 공격·방어 — 기본값이 있는 쪽만.
    #[must_use]
    pub fn enhance_bonus(&self, item: ItemId, level: u8) -> (u32, u32) {
        let (
            Some(e),
            Some(ItemKind::Equipment {
                attack, defense, ..
            }),
        ) = (&self.gear.enhance, self.item_def(item).map(|d| d.kind))
        else {
            return (0, 0);
        };
        let n = u32::from(level);
        (
            if attack > 0 {
                e.attack_per_level * n
            } else {
                0
            },
            if defense > 0 {
                e.defense_per_level * n
            } else {
                0
            },
        )
    }

    /// 장착한 것들이 더하는 것 — 강화 + 고유효과 + 인챈트.
    pub(crate) fn gear_totals(&self, worn: &[(ItemId, ItemExtra)]) -> GearTotals {
        let mut t = GearTotals::default();
        for &(item, extra) in worn {
            let (a, d) = self.enhance_bonus(item, extra.enhance);
            t.attack = t.attack.saturating_add(a);
            t.defense = t.defense.saturating_add(d);
            let powers = self.gear.powers.get(&item).into_iter().chain(
                extra
                    .enchants()
                    .filter_map(|e| self.gear.enchants.get(&e))
                    .map(|e| &e.power),
            );
            for p in powers {
                t.attack = t.attack.saturating_add(p.attack);
                t.defense = t.defense.saturating_add(p.defense);
                t.stats.extend(p.stats.iter().copied());
                t.bonus = t.bonus.plus(p.bonus);
            }
        }
        t
    }

    /// 장착한 것들의 발동 효과 `(장비, 발동)` — 장착 칸 순서, 고유효과 다음 인챈트.
    fn worn_procs(&self, unit: Entity) -> Vec<(ItemId, Proc)> {
        let Some(u) = self.unit(unit) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (_, item, extra) in u.inventory.worn_gear() {
            if let Some(p) = self.gear.powers.get(&item) {
                out.extend(p.procs.iter().map(|x| (item, *x)));
            }
            for e in extra.enchants().filter_map(|e| self.gear.enchants.get(&e)) {
                out.extend(e.power.procs.iter().map(|x| (item, *x)));
            }
        }
        out
    }

    /// 피해를 준 뒤 — 장착한 장비의 발동 효과를 굴린다. `strike` 가 부른다.
    pub(crate) fn run_procs(
        &mut self,
        attacker: Entity,
        target: Entity,
        skill: SkillId,
        events: &mut Vec<Event>,
    ) {
        if self.gear.in_proc {
            return;
        }
        let procs = self.worn_procs(attacker);
        if procs.is_empty() {
            return;
        }
        self.gear.in_proc = true;
        for (item, p) in procs {
            if self.rng.per_mille() >= p.chance_per_mille.min(1000) {
                continue;
            }
            let to_self = matches!(
                p.effect.to,
                Affects::Caster | Affects::Allies | Affects::AlliesAndCaster
            );
            let on = if to_self { attacker } else { target };
            if !self.unit(on).is_some_and(crate::Unit::is_alive) {
                continue;
            }
            events.push(Event::GearProc {
                unit: attacker,
                item,
                target: on,
            });
            self.apply_skill_effect(attacker, on, skill, p.effect.kind, events);
        }
        self.gear.in_proc = false;
    }

    /// 강화·인챈트할 장비 — `(아이템, 상태)`.
    fn gear_at(&self, unit: Entity, at: GearRef) -> Result<(ItemId, ItemExtra), Rejection> {
        let u = self.unit(unit).ok_or(Rejection::UnknownEntity)?;
        let (item, extra) = match at {
            GearRef::Bag(slot) => {
                let s = u
                    .inventory
                    .bag(BagKind::Equipment)
                    .get(usize::from(slot))
                    .ok_or(Rejection::EmptySlot)?;
                (s.item, s.extra)
            }
            GearRef::Worn(pos) => (
                u.inventory.equipped(pos).ok_or(Rejection::EmptySlot)?,
                u.inventory.equipped_extra(pos).unwrap_or_default(),
            ),
        };
        match self.item_def(item).map(|d| d.kind) {
            Some(ItemKind::Equipment { .. }) => Ok((item, extra)),
            Some(_) => Err(Rejection::NotUsable),
            None => Err(Rejection::UnknownItem),
        }
    }

    fn set_gear(&mut self, unit: Entity, at: GearRef, value: Option<ItemExtra>) {
        let Some(u) = self.unit_mut(unit) else {
            return;
        };
        match (at, value) {
            (GearRef::Bag(slot), Some(x)) => u
                .inventory
                .bag_mut(BagKind::Equipment)
                .set_extra(usize::from(slot), x),
            (GearRef::Bag(slot), None) => u
                .inventory
                .bag_mut(BagKind::Equipment)
                .put(usize::from(slot), None),
            (GearRef::Worn(pos), Some(x)) => u.inventory.set_equipped_extra(pos, x),
            (GearRef::Worn(pos), None) => u.inventory.set_equipped(pos, None),
        }
        if matches!(at, GearRef::Worn(_)) {
            self.refresh_stats(unit);
        }
    }

    /// `Intent::Enhance`.
    pub(crate) fn enhance(
        &mut self,
        unit: Entity,
        npc: Entity,
        at: GearRef,
        events: &mut Vec<Event>,
    ) -> Result<(), Rejection> {
        self.near_npc(unit, npc)?;
        if !self.services_of(npc).contains(&Service::Enhance) {
            return Err(Rejection::NoService);
        }
        let (item, extra) = self.gear_at(unit, at)?;
        let step = self
            .gear
            .enhance
            .as_ref()
            .and_then(|e| e.steps.get(usize::from(extra.enhance)))
            .cloned()
            .ok_or(Rejection::MaxEnhance)?;
        let u = self.unit(unit).ok_or(Rejection::UnknownEntity)?;
        // 재료 — 강화할 장비 자신은 세지 않는다(같은 장비가 재료여도)
        for &(m, n) in &step.materials {
            let have = Self::carried(u, m).saturating_sub(u32::from(m == item));
            if have < n {
                return Err(Rejection::MissingMaterials);
            }
        }
        if let Some(p) = step.price
            && u.wallet.get(p.currency) < u64::from(p.amount)
        {
            return Err(Rejection::NotEnoughCurrency);
        }
        for &(m, n) in &step.materials {
            let Some(bag) = self.item_def(m).map(|d| d.bag()) else {
                continue;
            };
            if let Some(u) = self.unit_mut(unit) {
                u.inventory.bag_mut(bag).remove_plain(m, n);
            }
        }
        if let Some(p) = step.price {
            self.pay_out(unit, p.currency, u64::from(p.amount), events);
        }
        let roll = self.rng.per_mille();
        let (outcome, level) = if roll < step.chance_per_mille.min(1000) {
            (EnhanceOutcome::Success, extra.enhance.saturating_add(1))
        } else {
            let protect = self
                .gear
                .enhance
                .as_ref()
                .and_then(|e| e.protect)
                .filter(|_| step.fail != EnhanceFail::Keep)
                .filter(|&p| self.unit(unit).is_some_and(|u| Self::carried(u, p) > 0));
            if let Some(p) = protect {
                if let (Some(bag), Some(u)) =
                    (self.item_def(p).map(|d| d.bag()), self.unit_mut(unit))
                {
                    u.inventory.bag_mut(bag).remove_plain(p, 1);
                }
                (EnhanceOutcome::Protected, extra.enhance)
            } else {
                match step.fail {
                    EnhanceFail::Keep => (EnhanceOutcome::Kept, extra.enhance),
                    EnhanceFail::Down => (EnhanceOutcome::Dropped, extra.enhance.saturating_sub(1)),
                    EnhanceFail::Destroy => (EnhanceOutcome::Destroyed, 0),
                }
            }
        };
        // 재료를 뺀 뒤 칸 번호가 바뀌지 않았는지 — 재료가 같은 장비였으면 가방 칸이 비었을 수 있다
        let (item_now, _) = self.gear_at(unit, at)?;
        if item_now != item {
            return Err(Rejection::EmptySlot);
        }
        if outcome == EnhanceOutcome::Destroyed {
            self.set_gear(unit, at, None);
        } else {
            self.set_gear(
                unit,
                at,
                Some(ItemExtra {
                    enhance: level,
                    ..extra
                }),
            );
        }
        events.push(Event::Enhanced {
            unit,
            item,
            level,
            outcome,
        });
        Ok(())
    }

    /// `Intent::Enchant` — 소모품 가방 `scroll` 칸의 주문서를 `at` 의 장비에.
    pub(crate) fn enchant(
        &mut self,
        unit: Entity,
        scroll: u16,
        at: GearRef,
        events: &mut Vec<Event>,
    ) -> Result<(), Rejection> {
        let u = self.living(unit)?;
        let s = u
            .inventory
            .bag(BagKind::Consumable)
            .get(usize::from(scroll))
            .ok_or(Rejection::EmptySlot)?;
        let enchant = self.enchant_of_scroll(s.item).ok_or(Rejection::NotUsable)?;
        let (item, extra) = self.gear_at(unit, at)?;
        let slot = match self.item_def(item).map(|d| d.kind) {
            Some(ItemKind::Equipment { slot, .. }) => slot,
            _ => return Err(Rejection::NotUsable),
        };
        let def = self
            .gear
            .enchants
            .get(&enchant)
            .ok_or(Rejection::NotUsable)?;
        if !def.slots.is_empty() && !def.slots.contains(&slot) {
            return Err(Rejection::NotEnchantable);
        }
        // 같은 인챈트는 겹치지 않는다. 빈 소켓(강화로 열린 칸 안)에 넣고, 다 찼으면 마지막 칸을 덮어쓴다.
        if extra.enchants().any(|e| e == enchant) {
            return Err(Rejection::NotEnchantable);
        }
        let open = self.gear.sockets.open(extra.enhance);
        let socket = extra.enchants[..open]
            .iter()
            .position(Option::is_none)
            .unwrap_or(open - 1);
        let mut enchants = extra.enchants;
        enchants[socket] = Some(enchant);
        if let Some(u) = self.unit_mut(unit) {
            u.inventory
                .bag_mut(BagKind::Consumable)
                .take_one(usize::from(scroll));
        }
        self.set_gear(unit, at, Some(ItemExtra { enchants, ..extra }));
        events.push(Event::Enchanted {
            unit,
            item,
            enchant,
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use nexus_core::Vec2;

    use super::*;
    use crate::authority::{Authority, Intent, LocalAuthority};
    use crate::combat::{EffectKind, SkillDef};
    use crate::faction::{FactionId, Relation};
    use crate::item::ItemDef;
    use crate::tilemap::{Tile, TileMap};
    use crate::trade::CurrencyId;
    use crate::unit::UnitDef;

    const DT: Duration = Duration::from_millis(50);
    const SWORD: ItemId = ItemId(1101);
    const STONE: ItemId = ItemId(930);
    const SCROLL: ItemId = ItemId(940);
    const WARD: ItemId = ItemId(941);
    const FIRE: EnchantId = EnchantId(1);
    const HIT: SkillId = SkillId(1);

    fn forge(chance: u32, fail: EnhanceFail) -> (LocalAuthority, Entity, Entity) {
        let mut w = SimWorld::new(TileMap::new(10, 10, 1.0, Vec2::ZERO, Tile::default()));
        w.define_item(
            SWORD,
            ItemDef {
                kind: ItemKind::Equipment {
                    slot: EquipSlot::Weapon,
                    attack: 10,
                    defense: 0,
                },
                max_stack: 1,
            },
        );
        for m in [STONE, SCROLL] {
            w.define_item(
                m,
                ItemDef {
                    kind: ItemKind::Material,
                    max_stack: 99,
                },
            );
        }
        w.set_enhance(Some(EnhanceDef {
            steps: vec![
                EnhanceStep {
                    chance_per_mille: 1000,
                    price: Some(Price {
                        currency: CurrencyId(1),
                        amount: 10,
                    }),
                    materials: vec![(STONE, 1)],
                    fail: EnhanceFail::Keep,
                },
                EnhanceStep {
                    chance_per_mille: chance,
                    price: None,
                    materials: vec![(STONE, 1)],
                    fail,
                },
            ],
            attack_per_level: 3,
            defense_per_level: 1,
            protect: Some(WARD),
        }));
        w.define_enchant(
            FIRE,
            EnchantDef {
                scroll: Some(SCROLL),
                slots: vec![EquipSlot::Weapon],
                power: GearPower {
                    attack: 5,
                    procs: vec![Proc {
                        chance_per_mille: 1000,
                        effect: SkillEffect {
                            to: Affects::Target,
                            kind: EffectKind::Damage {
                                power_per_mille: 500,
                            },
                        },
                    }],
                    ..GearPower::default()
                },
            },
        );
        w.define_skill(HIT, SkillDef::legacy(3.0, 0, 1.0, 0, 0.0, 0));
        w.set_relation(FactionId(1), FactionId(2), Relation::Hostile);
        let me = w.spawn_unit(
            Vec2::new(2.5, 2.5),
            0.0,
            UnitDef {
                max_hp: 100,
                attack: 10,
                faction: FactionId(1),
                basic_attack: Some(HIT),
                ..UnitDef::default()
            },
        );
        w.define_services(crate::ActorType(12), vec![Service::Enhance]);
        let smith = w.spawn_unit(
            Vec2::new(3.5, 2.5),
            0.0,
            UnitDef {
                max_hp: 100,
                immortal: true,
                actor: crate::ActorType(12),
                ..UnitDef::default()
            },
        );
        assert!(w.give_item(me, SWORD, 1));
        assert!(w.give_item(me, STONE, 5));
        assert!(w.give_item(me, SCROLL, 1));
        w.set_currency(me, CurrencyId(1), 100);
        (LocalAuthority::new(w), me, smith)
    }

    fn run(auth: &mut LocalAuthority, intent: Intent) -> Vec<Event> {
        auth.submit(intent);
        auth.tick(DT)
    }

    fn rejected(events: &[Event]) -> Option<Rejection> {
        events.iter().find_map(|e| match e {
            Event::Rejected { reason, .. } => Some(*reason),
            _ => None,
        })
    }

    /// +1 은 반드시, 강화 수치는 그 칸에 붙어 장착하면 공격력에 더해지고 벗어도 따라간다.
    #[test]
    fn enhancing_raises_the_level_on_that_item_and_it_follows_the_item() {
        let (mut auth, me, smith) = forge(1000, EnhanceFail::Keep);
        let up = Intent::Enhance {
            unit: me,
            npc: smith,
            target: GearRef::Bag(0),
        };
        let ev = run(&mut auth, up);
        assert!(ev.contains(&Event::Enhanced {
            unit: me,
            item: SWORD,
            level: 1,
            outcome: EnhanceOutcome::Success
        }));
        let w = auth.world();
        let u = w.unit(me).unwrap();
        assert_eq!(
            u.inventory()
                .bag(BagKind::Equipment)
                .get(0)
                .unwrap()
                .extra
                .enhance,
            1
        );
        assert_eq!(u.wallet().get(CurrencyId(1)), 90);
        assert_eq!(u.inventory().bag(BagKind::Consumable).count_of(STONE), 4);
        let before = u.attack();
        run(&mut auth, Intent::Equip { unit: me, slot: 0 });
        assert_eq!(
            auth.world().unit(me).unwrap().attack(),
            before + 10 + 3,
            "검 10 + 강화 3"
        );
        // 장착한 채로 +2 — 바로 반영
        run(
            &mut auth,
            Intent::Enhance {
                unit: me,
                npc: smith,
                target: GearRef::Worn(EquipSlot::Weapon.into()),
            },
        );
        assert_eq!(auth.world().unit(me).unwrap().attack(), before + 10 + 6);
        // 마지막 단계 너머
        let ev = run(
            &mut auth,
            Intent::Enhance {
                unit: me,
                npc: smith,
                target: GearRef::Worn(EquipSlot::Weapon.into()),
            },
        );
        assert_eq!(rejected(&ev), Some(Rejection::MaxEnhance));
        // 벗어도 +2 가 따라간다
        run(
            &mut auth,
            Intent::Unequip {
                unit: me,
                slot: EquipSlot::Weapon.into(),
            },
        );
        let u = auth.world().unit(me).unwrap();
        let s = u.inventory().bag(BagKind::Equipment).get(0).unwrap();
        assert_eq!((s.item, s.extra.enhance), (SWORD, 2));
        assert_eq!(u.attack(), before);
    }

    /// 실패 규칙 — 파괴면 장비가 사라진다.
    /// 보호 주문서를 지니면 부서질 실패에서 한 장을 쓰고 장비가 남는다.
    #[test]
    fn a_ward_scroll_saves_the_item_from_breaking() {
        let (mut auth, me, smith) = forge(0, EnhanceFail::Destroy);
        auth.world_mut().define_item(
            WARD,
            ItemDef {
                kind: ItemKind::Material,
                max_stack: 99,
            },
        );
        assert!(auth.world_mut().give_item(me, WARD, 1));
        let up = Intent::Enhance {
            unit: me,
            npc: smith,
            target: GearRef::Bag(0),
        };
        run(&mut auth, up); // +0 → +1 (100%)
        let ev = run(&mut auth, up);
        assert!(ev.iter().any(|e| matches!(
            e,
            Event::Enhanced {
                outcome: EnhanceOutcome::Protected,
                level: 1,
                ..
            }
        )));
        let u = auth.world().unit(me).unwrap();
        assert!(
            u.inventory().bag(BagKind::Equipment).get(0).is_some(),
            "장비가 남았다"
        );
        assert_eq!(
            u.inventory().bag(BagKind::Consumable).count_of(WARD),
            0,
            "주문서는 썼다"
        );
        // 주문서가 없으면 이번엔 부서진다
        let ev = run(&mut auth, up);
        assert!(ev.iter().any(|e| matches!(
            e,
            Event::Enhanced {
                outcome: EnhanceOutcome::Destroyed,
                ..
            }
        )));
    }

    #[test]
    fn a_failed_step_can_destroy_the_item() {
        let (mut auth, me, smith) = forge(0, EnhanceFail::Destroy);
        let up = Intent::Enhance {
            unit: me,
            npc: smith,
            target: GearRef::Bag(0),
        };
        run(&mut auth, up);
        let ev = run(&mut auth, up);
        assert!(ev.iter().any(|e| matches!(
            e,
            Event::Enhanced {
                outcome: EnhanceOutcome::Destroyed,
                ..
            }
        )));
        let u = auth.world().unit(me).unwrap();
        assert!(u.inventory().bag(BagKind::Equipment).get(0).is_none());
    }

    /// 소켓이 둘이면 서로 다른 인챈트 둘이 붙고, 같은 것은 거절, 다 차면 마지막 칸을 덮어쓴다.
    #[test]
    fn sockets_hold_different_enchants_and_refuse_a_duplicate() {
        const ICE: EnchantId = EnchantId(2);
        const ICE_SCROLL: ItemId = ItemId(942);
        const WIND: EnchantId = EnchantId(3);
        const WIND_SCROLL: ItemId = ItemId(943);
        let (mut auth, me, _) = forge(1000, EnhanceFail::Keep);
        {
            let w = auth.world_mut();
            w.set_sockets(SocketRule { base: 2, every: 0 });
            for (id, scroll) in [(ICE, ICE_SCROLL), (WIND, WIND_SCROLL)] {
                w.define_item(
                    scroll,
                    ItemDef {
                        kind: ItemKind::Material,
                        max_stack: 9,
                    },
                );
                w.define_enchant(
                    id,
                    EnchantDef {
                        scroll: Some(scroll),
                        slots: Vec::new(),
                        power: GearPower::default(),
                    },
                );
            }
            assert!(w.give_item(me, ICE_SCROLL, 1));
            assert!(w.give_item(me, SCROLL, 1));
            assert!(w.give_item(me, WIND_SCROLL, 1));
        }
        let slot_of = |auth: &LocalAuthority, item: ItemId| {
            let bag = auth
                .world()
                .unit(me)
                .unwrap()
                .inventory()
                .bag(BagKind::Consumable);
            (0..crate::item::BAG_SLOTS)
                .find(|&i| bag.get(i).is_some_and(|s| s.item == item))
                .map(|i| u16::try_from(i).unwrap())
        };
        let enchants = |auth: &LocalAuthority| {
            auth.world()
                .unit(me)
                .unwrap()
                .inventory()
                .bag(BagKind::Equipment)
                .get(0)
                .unwrap()
                .extra
                .enchants
        };
        for scroll in [SCROLL, ICE_SCROLL] {
            let s = slot_of(&auth, scroll).unwrap();
            run(
                &mut auth,
                Intent::Enchant {
                    unit: me,
                    scroll: s,
                    target: GearRef::Bag(0),
                },
            );
        }
        assert_eq!(enchants(&auth)[..2], [Some(FIRE), Some(ICE)]);
        // 같은 불꽃을 또 — 거절 (남은 주문서도 그대로)
        let s = slot_of(&auth, SCROLL).unwrap();
        let ev = run(
            &mut auth,
            Intent::Enchant {
                unit: me,
                scroll: s,
                target: GearRef::Bag(0),
            },
        );
        assert!(ev.iter().any(|e| matches!(
            e,
            Event::Rejected {
                reason: Rejection::NotEnchantable,
                ..
            }
        )));
        // 두 칸이 다 찼다 — 바람은 마지막 칸(얼음)을 덮어쓴다
        let s = slot_of(&auth, WIND_SCROLL).unwrap();
        run(
            &mut auth,
            Intent::Enchant {
                unit: me,
                scroll: s,
                target: GearRef::Bag(0),
            },
        );
        assert_eq!(enchants(&auth)[..2], [Some(FIRE), Some(WIND)]);
    }

    #[test]
    fn socket_count_grows_with_enhancement() {
        let r = SocketRule { base: 1, every: 3 };
        assert_eq!(
            (r.open(0), r.open(2), r.open(3), r.open(6), r.open(9)),
            (1, 1, 2, 3, 3)
        );
        assert_eq!(SocketRule::default().open(9), 1, "기본은 한 칸");
    }

    /// 인챈트 — 주문서를 쓰면 그 장비에 붙고(주문서 하나 사라짐), 장착하면 공격 +5 와 적중 시 추가 피해가 발동한다.
    #[test]
    fn an_enchant_scroll_marks_the_item_and_its_proc_fires_on_hit() {
        let (mut auth, me, _) = forge(1000, EnhanceFail::Keep);
        let ev = run(
            &mut auth,
            Intent::Enchant {
                unit: me,
                scroll: 1,
                target: GearRef::Bag(0),
            },
        );
        assert!(
            ev.contains(&Event::Enchanted {
                unit: me,
                item: SWORD,
                enchant: FIRE
            }),
            "{ev:?}"
        );
        let u = auth.world().unit(me).unwrap();
        assert_eq!(u.inventory().bag(BagKind::Consumable).count_of(SCROLL), 0);
        assert_eq!(
            u.inventory()
                .bag(BagKind::Equipment)
                .get(0)
                .unwrap()
                .extra
                .enchants[0],
            Some(FIRE)
        );
        let before = u.attack();
        run(&mut auth, Intent::Equip { unit: me, slot: 0 });
        assert_eq!(auth.world().unit(me).unwrap().attack(), before + 15);
        let foe = auth.world_mut().spawn_unit(
            Vec2::new(4.0, 4.0),
            0.0,
            UnitDef {
                max_hp: 500,
                faction: FactionId(2),
                ..UnitDef::default()
            },
        );
        let ev = run(
            &mut auth,
            Intent::Attack {
                unit: me,
                target: foe,
                skill: HIT,
            },
        );
        let hits = ev
            .iter()
            .filter(|e| matches!(e, Event::Damaged { target, .. } if *target == foe))
            .count();
        assert_eq!(
            hits, 2,
            "본 공격 + 발동 피해 (발동이 다시 발동하지 않는다) — {ev:?}"
        );
        assert!(ev.contains(&Event::GearProc {
            unit: me,
            item: SWORD,
            target: foe
        }));
    }
}
