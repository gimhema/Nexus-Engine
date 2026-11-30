//! 스킬 조합 — 가진 스킬 몇 개를 합쳐 새 스킬을 배운다.
//!
//! 스킬은 아이템이 아니라 제작 표로 합칠 수 없어서 따로 표를 둔다. 판정은 이렇다:
//! 살아 있음 → 조합 표가 있음 → 재료 스킬을 **다** 가짐 → `requires`(R1 조건) →
//! 결과 스킬을 [`SimWorld::learn`] 으로 배움(직업·습득 조건·이미 가짐은 거기서 걸린다 — **모든 습득 경로가
//! `learn` 을 지난다**는 R3 의 원칙). 배운 뒤에 `consume` 이면 재료 스킬을 잊는다.

use nexus_core::Entity;

use crate::authority::{Event, Rejection};
use crate::combat::SkillId;
use crate::trigger::Condition;
use crate::world::SimWorld;

/// 조합 번호 — 서버와 같은 ID 공간.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct FusionId(pub u32);

#[derive(Clone, Debug, PartialEq)]
pub struct FusionDef {
    pub inputs: Vec<SkillId>,
    pub output: SkillId,
    /// 재료 스킬을 잊는가.
    pub consume: bool,
    pub requires: Condition,
}

impl SimWorld {
    /// 조합을 등록한다 (설정 작업).
    pub fn define_fusion(&mut self, id: FusionId, def: FusionDef) {
        self.fusions.insert(id, def);
    }

    /// 등록한 조합 — 번호 순.
    pub fn fusions(&self) -> impl Iterator<Item = (FusionId, &FusionDef)> {
        self.fusions.iter().map(|(i, d)| (*i, d))
    }

    /// 지금 조합할 수 있는가 — UI 가 단추를 켤 때.
    #[must_use]
    pub fn can_fuse(&self, unit: Entity, fusion: FusionId) -> bool {
        self.fusable(unit, fusion).is_ok()
    }

    fn fusable(&self, unit: Entity, fusion: FusionId) -> Result<FusionDef, Rejection> {
        let u = self.unit(unit).ok_or(Rejection::UnknownEntity)?;
        if !u.is_alive() {
            return Err(Rejection::Dead);
        }
        let def = self.fusions.get(&fusion).ok_or(Rejection::UnknownSkill)?;
        if !def.inputs.iter().all(|s| u.knows(*s)) {
            return Err(Rejection::MissingSkills);
        }
        if u.knows(def.output) {
            return Err(Rejection::SkillKnown);
        }
        if !self.check(&def.requires, unit) {
            return Err(Rejection::RequirementNotMet);
        }
        Ok(def.clone())
    }

    pub(crate) fn fuse_skills(
        &mut self,
        unit: Entity,
        fusion: FusionId,
        events: &mut Vec<Event>,
    ) -> Result<(), Rejection> {
        let def = self.fusable(unit, fusion)?;
        self.learn(unit, def.output, events)?;
        if def.consume {
            for s in &def.inputs {
                self.forget(unit, *s, events);
            }
        }
        events.push(Event::SkillsFused {
            unit,
            fusion,
            skill: def.output,
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use nexus_core::Vec2;

    use super::*;
    use crate::{Authority, Intent, LocalAuthority, SkillDef, Tile, TileMap, UnitDef};

    const FIRE: SkillId = SkillId(1);
    const WIND: SkillId = SkillId(2);
    const STORM: SkillId = SkillId(3);

    fn setup(consume: bool) -> (LocalAuthority, Entity) {
        let mut w = SimWorld::new(TileMap::new(4, 4, 1.0, Vec2::ZERO, Tile::default()));
        for s in [FIRE, WIND, STORM] {
            w.define_skill(s, SkillDef::legacy(3.0, 0, 1.0, 0, 0.0, 0));
        }
        w.define_fusion(
            FusionId(1),
            FusionDef {
                inputs: vec![FIRE, WIND],
                output: STORM,
                consume,
                requires: Condition::Always,
            },
        );
        let hero = w.spawn_unit(Vec2::splat(1.5), 0.0, UnitDef::default());
        w.set_known(hero, FIRE, true);
        (LocalAuthority::new(w), hero)
    }

    fn send(auth: &mut LocalAuthority, hero: Entity) -> Vec<Event> {
        auth.submit(Intent::FuseSkills {
            unit: hero,
            fusion: FusionId(1),
        });
        auth.tick(Duration::from_millis(50))
    }

    #[test]
    fn fusing_needs_every_input_and_may_consume_them() {
        let (mut auth, hero) = setup(true);
        let missing = send(&mut auth, hero);
        assert!(missing.iter().any(|e| matches!(
            e,
            Event::Rejected {
                reason: Rejection::MissingSkills,
                ..
            }
        )));
        auth.world_mut().set_known(hero, WIND, true);
        let ok = send(&mut auth, hero);
        assert!(ok.contains(&Event::SkillLearned {
            unit: hero,
            skill: STORM
        }));
        assert!(ok.contains(&Event::SkillsFused {
            unit: hero,
            fusion: FusionId(1),
            skill: STORM
        }));
        let u = auth.world().unit(hero).unwrap();
        assert!(u.knows(STORM) && !u.knows(FIRE) && !u.knows(WIND));
    }

    #[test]
    fn keeping_the_inputs_and_not_twice() {
        let (mut auth, hero) = setup(false);
        auth.world_mut().set_known(hero, WIND, true);
        send(&mut auth, hero);
        let u = auth.world().unit(hero).unwrap();
        assert!(u.knows(STORM) && u.knows(FIRE) && u.knows(WIND));
        assert!(!auth.world().can_fuse(hero, FusionId(1)), "이미 가진 결과");
    }
}
