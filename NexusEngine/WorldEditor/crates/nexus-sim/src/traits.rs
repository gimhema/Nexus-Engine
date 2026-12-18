//! 특성 — 한 일이 쌓여 붙는 패시브 (처치·줍기·제작·부수기·놓기).
//!
//! 특성마다 **무엇을 세는가**(`tracks`)와 한 번에 얻는 특성 경험치가 있다. 이번 tick 에 일어난 일을
//! 세어 경험치가 곡선(`curve`, 변수 `level` — 지금 레벨에서 다음까지 필요한 양)을 넘으면 레벨이 오른다.
//! 레벨마다 `per_level` 만큼 파생값(최대 HP·MP·공격·방어·이동 속도 %)이 더해진다 — 버프처럼 더하므로
//! 스탯 수식(R2)을 건드리지 않는다.
//!
//! `hidden` 특성은 경험치가 0 인 동안 화면에 보이지 않는다(히든). 처음 경험치를 얻는 순간
//! [`crate::Event::TraitDiscovered`] 가 난다. 레벨이 오르면 [`crate::Event::TraitLeveled`].
//!
//! 판정은 tick 끝, 트리거·퀘스트·클리어 뒤다. 특성은 캐릭터의 것이라 저장 파일에 들어간다.

use std::collections::BTreeMap;

use nexus_core::Entity;

use crate::authority::Event;
use crate::block::BlockId;
use crate::item::ItemId;
use crate::stats::Formula;
use crate::unit::ActorType;
use crate::world::SimWorld;

/// 특성 번호 — 서버와 같은 ID 공간.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct TraitId(pub u16);

/// 세는 일 — `None` 이면 종류를 가리지 않는다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Track {
    Kill {
        actor: Option<ActorType>,
    },
    PickUp {
        item: Option<ItemId>,
    },
    Craft {
        item: Option<ItemId>,
    },
    Break {
        block: Option<BlockId>,
    },
    Place {
        block: Option<BlockId>,
    },
    /// 채집 (`crate::gather`) — 다 캔 한 번이 1.
    Gather {
        block: Option<BlockId>,
    },
}

/// 레벨 하나가 더하는 파생값.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TraitBonus {
    pub max_hp: i32,
    pub max_mp: i32,
    pub attack: i32,
    pub defense: i32,
    /// 이동 속도 (%p).
    pub move_pct: i32,
}

impl TraitBonus {
    #[must_use]
    pub fn times(self, n: u32) -> Self {
        let k = i32::try_from(n).unwrap_or(i32::MAX);
        Self {
            max_hp: self.max_hp.saturating_mul(k),
            max_mp: self.max_mp.saturating_mul(k),
            attack: self.attack.saturating_mul(k),
            defense: self.defense.saturating_mul(k),
            move_pct: self.move_pct.saturating_mul(k),
        }
    }

    #[must_use]
    pub fn plus(self, o: Self) -> Self {
        Self {
            max_hp: self.max_hp.saturating_add(o.max_hp),
            max_mp: self.max_mp.saturating_add(o.max_mp),
            attack: self.attack.saturating_add(o.attack),
            defense: self.defense.saturating_add(o.defense),
            move_pct: self.move_pct.saturating_add(o.move_pct),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TraitDef {
    /// `(세는 일, 한 번에 얻는 경험치)`.
    pub tracks: Vec<(Track, u32)>,
    /// 다음 레벨까지 필요한 경험치 — 변수 `level`(지금 레벨, 0 부터).
    pub curve: Formula,
    pub max_level: u32,
    pub per_level: TraitBonus,
    pub hidden: bool,
}

/// 한 캐릭터의 특성 하나.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TraitState {
    pub level: u32,
    pub exp: u32,
}

/// 이번 tick 에 한 일.
#[derive(Clone, Copy, Debug)]
enum Did {
    Kill(Option<ActorType>),
    PickUp(ItemId),
    Craft(ItemId, u32),
    Break(BlockId),
    Place(BlockId),
    Gather(BlockId),
}

impl Track {
    fn counts(self, did: Did) -> u32 {
        match (self, did) {
            (Self::Kill { actor }, Did::Kill(v)) if actor.is_none_or(|a| v == Some(a)) => 1,
            (Self::PickUp { item }, Did::PickUp(i)) if item.is_none_or(|a| a == i) => 1,
            (Self::Craft { item }, Did::Craft(i, n)) if item.is_none_or(|a| a == i) => n.max(1),
            (Self::Break { block }, Did::Break(b)) if block.is_none_or(|a| a == b) => 1,
            (Self::Gather { block }, Did::Gather(b)) if block.is_none_or(|a| a == b) => 1,
            (Self::Place { block }, Did::Place(b)) if block.is_none_or(|a| a == b) => 1,
            _ => 0,
        }
    }
}

impl SimWorld {
    /// 특성을 등록한다 (설정 작업).
    pub fn define_trait(&mut self, id: TraitId, def: TraitDef) {
        self.traits.insert(id, def);
    }

    #[must_use]
    pub fn trait_def(&self, id: TraitId) -> Option<&TraitDef> {
        self.traits.get(&id)
    }

    /// 등록한 특성 — 번호 순.
    pub fn trait_defs(&self) -> impl Iterator<Item = (TraitId, &TraitDef)> {
        self.traits.iter().map(|(i, d)| (*i, d))
    }

    /// 다음 레벨까지 필요한 특성 경험치 (1 이상).
    #[must_use]
    pub fn trait_exp_needed(&self, id: TraitId, level: u32) -> u32 {
        self.traits.get(&id).map_or(1, |d| {
            u32::try_from(d.curve.eval(&[i64::from(level)]).max(1)).unwrap_or(u32::MAX)
        })
    }

    /// 특성을 그대로 심는다 (설정 작업 — 저장 파일에서 되살릴 때). 없는 특성은 무시한다.
    pub fn set_trait(&mut self, unit: Entity, id: TraitId, state: TraitState) {
        let Some(def) = self.traits.get(&id) else {
            return;
        };
        let state = TraitState {
            level: state.level.min(def.max_level),
            exp: state.exp,
        };
        if let Some(u) = self.unit_mut(unit) {
            u.traits.insert(id, state);
        }
        self.refresh_traits(unit);
    }

    /// 특성 합계를 유닛에 다시 적는다.
    fn refresh_traits(&mut self, unit: Entity) {
        let Some(u) = self.unit(unit) else { return };
        let total = u
            .traits
            .iter()
            .filter_map(|(id, s)| Some(self.traits.get(id)?.per_level.times(s.level)))
            .fold(TraitBonus::default(), TraitBonus::plus);
        if let Some(u) = self.unit_mut(unit) {
            u.trait_bonus = total;
            u.clamp_to_max();
        }
    }

    /// 이번 tick 의 일로 특성 경험치를 센다 — tick 끝에 부른다.
    pub(crate) fn run_traits(&mut self, events: &mut Vec<Event>) {
        if self.traits.is_empty() {
            return;
        }
        let mut done: Vec<(Entity, Did)> = Vec::new();
        for e in events.iter() {
            match *e {
                Event::Died { unit, killer } => {
                    let actor = self.unit(unit).map(|u| u.def.actor);
                    done.push((killer, Did::Kill(actor)));
                }
                Event::PickedUp { unit, stack, .. } => done.push((unit, Did::PickUp(stack.item))),
                Event::Crafted { unit, item, count } => done.push((unit, Did::Craft(item, count))),
                Event::BlockBroken { unit, block, .. } => done.push((unit, Did::Break(block))),
                Event::BlockPlaced { unit, block, .. } => done.push((unit, Did::Place(block))),
                Event::Gathered { unit, block, .. } => done.push((unit, Did::Gather(block))),
                _ => {}
            }
        }
        let defs: BTreeMap<TraitId, TraitDef> =
            self.traits.iter().map(|(i, d)| (*i, d.clone())).collect();
        let mut touched: Vec<Entity> = Vec::new();
        for (unit, did) in done {
            // 특성은 캐릭터(직업이 있는 유닛)의 것이다.
            if self.unit(unit).is_none_or(|u| u.def.class.is_none()) {
                continue;
            }
            for (&id, def) in &defs {
                let gain: u32 = def
                    .tracks
                    .iter()
                    .map(|(t, exp)| t.counts(did).saturating_mul(*exp))
                    .sum();
                if gain == 0 {
                    continue;
                }
                let mut state = self
                    .unit(unit)
                    .and_then(|u| u.traits.get(&id).copied())
                    .unwrap_or_default();
                if state.level >= def.max_level {
                    continue;
                }
                let first = state.level == 0 && state.exp == 0;
                state.exp = state.exp.saturating_add(gain);
                let mut leveled = false;
                while state.level < def.max_level {
                    let need = self.trait_exp_needed(id, state.level);
                    if state.exp < need {
                        break;
                    }
                    state.exp -= need;
                    state.level += 1;
                    leveled = true;
                }
                if state.level >= def.max_level {
                    state.exp = 0;
                }
                if let Some(u) = self.unit_mut(unit) {
                    u.traits.insert(id, state);
                }
                if first {
                    events.push(Event::TraitDiscovered { unit, id });
                }
                if leveled {
                    events.push(Event::TraitLeveled {
                        unit,
                        id,
                        level: state.level,
                    });
                    if !touched.contains(&unit) {
                        touched.push(unit);
                    }
                }
            }
        }
        for unit in touched {
            self.refresh_traits(unit);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use nexus_core::Vec2;

    use super::*;
    use crate::{
        Authority, ClassId, Intent, LocalAuthority, SkillDef, SkillId, Tile, TileMap, UnitDef,
    };

    const HIT: SkillId = SkillId(1);
    const SLAYER: TraitId = TraitId(1);
    const SECRET: TraitId = TraitId(2);

    fn arena() -> (LocalAuthority, Entity) {
        let mut w = SimWorld::new(TileMap::new(10, 10, 1.0, Vec2::ZERO, Tile::default()));
        w.define_skill(HIT, SkillDef::legacy(3.0, 0, 1.0, 0, 0.0, 0));
        w.define_trait(
            SLAYER,
            TraitDef {
                tracks: vec![(Track::Kill { actor: None }, 10)],
                curve: Formula::parse("10 + level * 10", &[String::from("level")]).unwrap(),
                max_level: 2,
                per_level: TraitBonus {
                    attack: 3,
                    max_hp: 5,
                    ..TraitBonus::default()
                },
                hidden: false,
            },
        );
        w.define_trait(
            SECRET,
            TraitDef {
                tracks: vec![(
                    Track::Kill {
                        actor: Some(ActorType(9)),
                    },
                    1,
                )],
                curve: Formula::parse("5", &[String::from("level")]).unwrap(),
                max_level: 1,
                per_level: TraitBonus::default(),
                hidden: true,
            },
        );
        let hero = w.spawn_unit(
            Vec2::new(2.5, 2.5),
            0.0,
            UnitDef {
                class: Some(ClassId(1)),
                basic_attack: Some(HIT),
                attack: 500,
                max_hp: 100,
                ..UnitDef::default()
            },
        );
        (LocalAuthority::new(w), hero)
    }

    fn kill(auth: &mut LocalAuthority, hero: Entity, actor: u32) -> Vec<Event> {
        let t = auth.world_mut().spawn_unit(
            Vec2::new(3.5, 2.5),
            0.0,
            UnitDef {
                actor: ActorType(actor),
                ..UnitDef::default()
            },
        );
        auth.submit(Intent::Attack {
            unit: hero,
            target: t,
            skill: HIT,
        });
        auth.tick(Duration::from_millis(50))
    }

    #[test]
    fn kills_level_a_trait_that_adds_to_derived_stats_until_its_cap() {
        let (mut auth, hero) = arena();
        let before = auth.world().unit(hero).unwrap().attack();
        let first = kill(&mut auth, hero, 1);
        // 첫 처치 = 10 → 레벨 0 → 1 (필요 10).
        assert!(first.contains(&Event::TraitDiscovered {
            unit: hero,
            id: SLAYER
        }));
        assert!(first.contains(&Event::TraitLeveled {
            unit: hero,
            id: SLAYER,
            level: 1
        }));
        assert_eq!(auth.world().unit(hero).unwrap().attack(), before + 3);
        // 레벨 1 → 2 는 20 필요 — 두 번 더.
        kill(&mut auth, hero, 1);
        let third = kill(&mut auth, hero, 1);
        assert!(
            third
                .iter()
                .any(|e| matches!(e, Event::TraitLeveled { level: 2, .. }))
        );
        let u = auth.world().unit(hero).unwrap();
        assert_eq!(u.attack(), before + 6);
        assert_eq!(u.max_hp(), 110);
        // 끝까지 오르면 더 세지 않는다.
        kill(&mut auth, hero, 1);
        assert_eq!(
            auth.world().unit(hero).unwrap().trait_state(SLAYER),
            Some(TraitState { level: 2, exp: 0 })
        );
    }

    #[test]
    fn a_hidden_trait_shows_up_only_when_its_deed_is_done() {
        let (mut auth, hero) = arena();
        kill(&mut auth, hero, 1);
        assert_eq!(auth.world().unit(hero).unwrap().trait_state(SECRET), None);
        let ev = kill(&mut auth, hero, 9);
        assert!(ev.contains(&Event::TraitDiscovered {
            unit: hero,
            id: SECRET
        }));
    }
}
