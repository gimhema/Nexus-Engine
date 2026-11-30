//! 스폰 규칙 — 조건이 맞을 때 몬스터를 세우는 생태계 (마커에 고정된 스폰 영역과 별개).
//!
//! 규칙마다 주기(`period_ms`)마다 한 번 본다:
//!
//! 1. 바이옴이 맞는가(`biome` 이 있으면 지금 존의 바이옴과 같아야 한다).
//! 2. 조건(`when`, R1 어휘 — 밤·날씨·건축물 밀도·플래그…)이 **첫 플레이어**를 대상으로 참인가.
//!    플레이어가 없으면 세우지 않는다.
//! 3. 이 규칙이 세운 살아 있는 유닛이 `max_alive` 보다 적은가. `unique` 면 1 마리이고, 쓰러진 뒤
//!    `cooldown_ms` 가 지나야 다시 나온다 — **필드보스**가 이것이다.
//! 4. 기준점([`Anchor`]) 둘레에서 설 자리를 찾아(횡스크롤이면 딛을 곳이 있는 칸) 한 마리를 세운다.
//!
//! 규칙이 세운 유닛은 리스폰하지 않는다(`respawn_ms` 를 무시) — 다시 나오는 것은 규칙의 일이다.
//! 쓰러지면 `corpse_ms` 뒤에 치운다([`crate::Event::Despawned`]). 세울 때는 [`crate::Event::Spawned`].
//! 자리·마리 수는 시드 있는 난수로 정해 결정적이다.

use std::collections::BTreeMap;
use std::time::Duration;

use nexus_core::{Entity, Vec2};

use crate::authority::Event;
use crate::tilemap::TileCoord;
use crate::trigger::Condition;
use crate::unit::UnitDef;
use crate::weather::BiomeId;
use crate::world::SimWorld;

/// 스폰 규칙 번호 — 서버와 같은 ID 공간.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct SpawnRuleId(pub u32);

/// 어디 둘레에 세우나.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Anchor {
    /// 고정된 원 안.
    Area { center: Vec2, radius: f32 },
    /// 플레이어에서 `min`~`max` 떨어진 곳 — 밤의 습격. 횡스크롤이면 좌우로만.
    AroundPlayer { min: f32, max: f32 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpawnRuleDef {
    /// 세울 유닛 — 앱이 액터 표에서 풀어 넘긴다.
    pub unit: UnitDef,
    pub biome: Option<BiomeId>,
    pub when: Condition,
    pub max_alive: u32,
    pub period_ms: u32,
    pub anchor: Anchor,
    pub unique: bool,
    pub cooldown_ms: u32,
    pub corpse_ms: u32,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct SpawnState {
    pub(crate) next_at: Duration,
    pub(crate) last_died: Option<Duration>,
}

/// 설 자리를 위아래로 찾는 칸 수.
const SEARCH_CELLS: i32 = 8;
/// 한 번에 자리를 찾아보는 횟수.
const TRIES: u32 = 8;

fn unit_f32(rng: &mut crate::loot::Rng) -> f32 {
    (rng.next_u64() >> 40) as f32 / (1u64 << 24) as f32
}

impl SimWorld {
    /// 스폰 규칙을 등록한다 (설정 작업). 첫 판정은 등록하고 한 주기 뒤.
    pub fn define_spawn_rule(&mut self, id: SpawnRuleId, mut def: SpawnRuleDef) {
        def.unit.respawn_ms = 0;
        def.max_alive = if def.unique { 1 } else { def.max_alive.max(1) };
        def.period_ms = def.period_ms.max(50);
        let state = SpawnState {
            next_at: self.now() + Duration::from_millis(u64::from(def.period_ms)),
            last_died: None,
        };
        self.spawn_rules.insert(id, (def, state));
    }

    #[must_use]
    pub fn spawn_rule(&self, id: SpawnRuleId) -> Option<&SpawnRuleDef> {
        self.spawn_rules.get(&id).map(|(d, _)| d)
    }

    /// 이 규칙이 세운 살아 있는 유닛 수.
    #[must_use]
    pub fn spawned_alive(&self, id: SpawnRuleId) -> u32 {
        let n = self
            .units()
            .filter(|(_, u)| u.spawned_by == Some(id) && u.is_alive())
            .count();
        u32::try_from(n).unwrap_or(u32::MAX)
    }

    /// 규칙이 세운 유닛이 쓰러졌다 — `kill` 이 부른다.
    pub(crate) fn note_spawned_death(&mut self, id: SpawnRuleId) {
        let now = self.now();
        if let Some((_, s)) = self.spawn_rules.get_mut(&id) {
            s.last_died = Some(now);
        }
    }

    /// 시체를 치우고 때가 된 규칙을 돌린다 — `step` 이 부른다.
    pub(crate) fn run_spawns(&mut self, events: &mut Vec<Event>) {
        if self.spawn_rules.is_empty() {
            return;
        }
        let now = self.now();
        let corpses: Vec<Entity> = self
            .units()
            .filter(|(_, u)| {
                let Some(rule) = u.spawned_by else {
                    return false;
                };
                let wait = self.spawn_rules.get(&rule).map_or(0, |(d, _)| d.corpse_ms);
                !u.is_alive()
                    && u.died_at
                        .is_some_and(|t| now >= t + Duration::from_millis(u64::from(wait)))
            })
            .map(|(e, _)| e)
            .collect();
        for unit in corpses {
            self.despawn(unit);
            events.push(Event::Despawned { unit });
        }
        let Some(player) = self.first_player() else {
            return;
        };
        let due: Vec<SpawnRuleId> = self
            .spawn_rules
            .iter()
            .filter(|(_, (_, s))| now >= s.next_at)
            .map(|(id, _)| *id)
            .collect();
        let rules: BTreeMap<SpawnRuleId, SpawnRuleDef> = due
            .iter()
            .filter_map(|id| Some((*id, self.spawn_rules.get(id)?.0.clone())))
            .collect();
        for (id, def) in rules {
            if let Some((_, s)) = self.spawn_rules.get_mut(&id) {
                s.next_at = now + Duration::from_millis(u64::from(def.period_ms));
            }
            if def.biome.is_some_and(|b| self.biome() != Some(b)) || !self.check(&def.when, player)
            {
                continue;
            }
            if self.spawned_alive(id) >= def.max_alive {
                continue;
            }
            let last = self.spawn_rules.get(&id).and_then(|(_, s)| s.last_died);
            if def.unique
                && last.is_some_and(|t| now < t + Duration::from_millis(u64::from(def.cooldown_ms)))
            {
                continue;
            }
            let Some(pos) = self.find_spawn_spot(def.anchor, player) else {
                continue;
            };
            let unit = self.spawn_unit(pos, 0.0, def.unit);
            if let Some(u) = self.unit_mut(unit) {
                u.spawned_by = Some(id);
            }
            events.push(Event::Spawned { unit, rule: id });
        }
    }

    fn first_player(&self) -> Option<Entity> {
        self.units()
            .find(|(_, u)| u.def.class.is_some() && u.is_alive())
            .map(|(e, _)| e)
    }

    fn find_spawn_spot(&mut self, anchor: Anchor, player: Entity) -> Option<Vec2> {
        let around = self.unit(player)?.pos();
        let side = self.platformer().is_some();
        for _ in 0..TRIES {
            let a = unit_f32(&mut self.rng);
            let b = unit_f32(&mut self.rng);
            let p = match anchor {
                Anchor::Area { center, radius } => {
                    if side {
                        center + Vec2::new((a * 2.0 - 1.0) * radius, 0.0)
                    } else {
                        let angle = a * std::f32::consts::TAU;
                        center + Vec2::from_angle(angle) * radius * b.sqrt()
                    }
                }
                Anchor::AroundPlayer { min, max } => {
                    let d = min + (max - min).max(0.0) * a;
                    if side {
                        around + Vec2::new(if b < 0.5 { -d } else { d }, 0.0)
                    } else {
                        around + Vec2::from_angle(b * std::f32::consts::TAU) * d
                    }
                }
            };
            if let Some(spot) = self.stand_spot(p) {
                return Some(spot);
            }
        }
        None
    }

    /// `p` 근처에 설 수 있는 자리. 횡스크롤이면 아래가 막힌 빈 칸의 바닥.
    fn stand_spot(&self, p: Vec2) -> Option<Vec2> {
        let tiles = self.tiles();
        let c = tiles.world_to_tile(p);
        if self.platformer().is_none() {
            return tiles.get(c).is_some_and(|t| t.walkable).then_some(p);
        }
        let open = |c: TileCoord| {
            tiles
                .get(c)
                .is_some_and(|t| t.walkable && !t.ramp && t.level == 0)
        };
        let floor = |c: TileCoord| {
            tiles
                .get(c)
                .is_some_and(|t| !t.walkable || (t.level >= 1 && !t.ramp))
        };
        for k in 0..=SEARCH_CELLS * 2 {
            // 0, -1, +1, -2, +2 … — 가까운 칸부터.
            let dy = if k % 2 == 0 { -(k / 2) } else { k / 2 + 1 };
            let at = TileCoord::new(c.x, c.y + dy);
            if open(at)
                && open(TileCoord::new(at.x, at.y + 1))
                && floor(TileCoord::new(at.x, at.y - 1))
            {
                return Some(Vec2::new(p.x, tiles.tile_bounds(at).0.y));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Authority, ClassId, LocalAuthority, Platformer, SimWorld, Tile, TileMap};

    const DT: Duration = Duration::from_millis(50);

    fn world(side: bool) -> (LocalAuthority, Entity) {
        let mut map = TileMap::new(40, 12, 1.0, Vec2::ZERO, Tile::default());
        if side {
            for x in 0..40 {
                map.set(
                    TileCoord::new(x, 0),
                    Tile {
                        walkable: false,
                        ..Tile::default()
                    },
                );
            }
        }
        let mut w = SimWorld::new(map);
        if side {
            w.set_platformer(Some(Platformer::default()));
        }
        w.set_seed(5);
        let hero = w.spawn_unit(
            Vec2::new(20.5, 1.0),
            0.0,
            UnitDef {
                class: Some(ClassId(1)),
                max_hp: 100,
                ..UnitDef::default()
            },
        );
        (LocalAuthority::new(w), hero)
    }

    fn bat() -> UnitDef {
        UnitDef {
            actor: crate::ActorType(300),
            max_hp: 10,
            respawn_ms: 999,
            ..UnitDef::default()
        }
    }

    fn rule(when: Condition, unique: bool) -> SpawnRuleDef {
        SpawnRuleDef {
            unit: bat(),
            biome: None,
            when,
            max_alive: 3,
            period_ms: 500,
            anchor: Anchor::AroundPlayer { min: 4.0, max: 8.0 },
            unique,
            cooldown_ms: 3000,
            corpse_ms: 1000,
        }
    }

    fn spawned(events: &[Event]) -> Vec<Entity> {
        events
            .iter()
            .filter_map(|e| match e {
                Event::Spawned { unit, .. } => Some(*unit),
                _ => None,
            })
            .collect()
    }

    fn run(auth: &mut LocalAuthority, ticks: u32) -> Vec<Event> {
        (0..ticks).flat_map(|_| auth.tick(DT)).collect()
    }

    #[test]
    fn spawns_only_while_the_condition_holds_and_up_to_the_cap() {
        let (mut auth, _) = world(true);
        auth.world_mut()
            .define_spawn_rule(SpawnRuleId(1), rule(Condition::Night, false));
        assert!(spawned(&run(&mut auth, 40)).is_empty(), "낮에는 없다");
        auth.world_mut()
            .set_day_cycle(Some(crate::DayCycle::default()), 22.0);
        let ev = run(&mut auth, 80);
        let new = spawned(&ev);
        assert_eq!(new.len(), 3, "최대 3마리");
        for e in new {
            let u = auth.world().unit(e).unwrap();
            let d = (u.pos().x - 20.5).abs();
            assert!((4.0..=8.0).contains(&d), "플레이어 둘레 {d}");
            assert!((u.pos().y - 1.0).abs() < 1e-3, "땅 위에 선다 {:?}", u.pos());
            assert_eq!(
                u.def().respawn_ms,
                0,
                "규칙이 세운 유닛은 리스폰하지 않는다"
            );
        }
    }

    #[test]
    fn a_unique_boss_waits_for_its_cooldown_and_its_corpse_is_cleared() {
        let (mut auth, hero) = world(false);
        auth.world_mut()
            .define_spawn_rule(SpawnRuleId(7), rule(Condition::Always, true));
        let first = spawned(&run(&mut auth, 20));
        assert_eq!(first.len(), 1);
        let boss = first[0];
        assert!(spawned(&run(&mut auth, 40)).is_empty(), "하나뿐이다");
        // 쓰러뜨린다.
        auth.world_mut().define_skill(
            crate::SkillId(1),
            crate::SkillDef::legacy(99.0, 0, 1.0, 0, 0.0, 0),
        );
        if let Some(u) = auth.world_mut().unit_mut(hero) {
            u.def.attack = 999;
            u.skills.insert(crate::SkillId(1));
        }
        auth.submit(crate::Intent::Attack {
            unit: hero,
            target: boss,
            skill: crate::SkillId(1),
        });
        let ev = run(&mut auth, 30);
        assert!(
            ev.contains(&Event::Despawned { unit: boss }),
            "시체를 치운다"
        );
        assert!(spawned(&ev).is_empty(), "재등장 대기 중");
        assert_eq!(spawned(&run(&mut auth, 50)).len(), 1, "대기가 끝나면 다시");
    }
}
