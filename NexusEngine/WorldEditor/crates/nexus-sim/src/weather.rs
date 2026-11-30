//! 날씨와 바이옴 — 시계([`crate::clock`])와 같은 모양의 규칙.
//!
//! - 날씨는 **지속 시간**이 지나면 다음 날씨로 넘어간다. 다음 날씨는 지금 날씨의 `next` 가중치로 굴린다
//!   (시드 있는 난수 — 결정적). `next` 가 비면 같은 날씨가 이어진다.
//! - 바이옴은 레벨이 고른다(`SimWorld::set_biome`). 바이옴의 `weathers` 가중치로 첫 날씨를 정한다.
//!   바이옴이 없거나 날씨가 없는 바이옴이면 날씨가 없다 — 조건 `Weather(_)` 은 늘 거짓.
//! - 넘어갈 때 [`crate::Event::WeatherChanged`] 가 난다. 그리는 법(색·입자)은 표시 데이터다.
//!
//! 날씨 상태는 저장하지 않는다 — 레벨을 열 때마다 바이옴에서 새로 굴린다.

use std::time::Duration;

use crate::authority::Event;
use crate::loot::Rng;
use crate::world::SimWorld;

/// 날씨 번호. 0 = 없음.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct WeatherId(pub u16);

/// 바이옴 번호. 0 = 없음.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct BiomeId(pub u16);

/// 날씨 한 종류.
#[derive(Clone, Debug, PartialEq)]
pub struct WeatherDef {
    /// 한 번 오면 머무는 시간 범위 (시뮬레이션 ms).
    pub min_ms: u32,
    pub max_ms: u32,
    /// 다음 날씨 가중치 — `(날씨, 가중치)`. 비면 같은 날씨가 이어진다.
    pub next: Vec<(WeatherId, u32)>,
}

/// 바이옴 한 종류 — 지금은 날씨 가중치뿐이다. 스폰 규칙이 `biome` 으로 이 번호를 가리킨다.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BiomeDef {
    pub weathers: Vec<(WeatherId, u32)>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct WeatherState {
    pub(crate) id: WeatherId,
    pub(crate) until: Duration,
}

/// 가중치로 하나 고른다 — 가중치 합이 0 이면 `None`.
fn pick(list: &[(WeatherId, u32)], rng: &mut Rng) -> Option<WeatherId> {
    let total: u64 = list.iter().map(|(_, w)| u64::from(*w)).sum();
    if total == 0 {
        return None;
    }
    let mut roll = rng.next_u64() % total;
    for &(id, w) in list {
        let w = u64::from(w);
        if roll < w {
            return Some(id);
        }
        roll -= w;
    }
    None
}

impl SimWorld {
    /// 날씨를 등록한다 (설정 작업).
    pub fn define_weather(&mut self, id: WeatherId, def: WeatherDef) {
        self.weathers.insert(id, def);
    }

    /// 바이옴을 등록한다 (설정 작업).
    pub fn define_biome(&mut self, id: BiomeId, def: BiomeDef) {
        self.biomes.insert(id, def);
    }

    /// 이 존의 바이옴을 정하고 첫 날씨를 굴린다 (설정 작업 — 레벨을 열 때).
    pub fn set_biome(&mut self, biome: Option<BiomeId>) {
        self.biome = biome.filter(|b| self.biomes.contains_key(b));
        self.weather = None;
        let Some(list) = self
            .biome
            .and_then(|b| self.biomes.get(&b))
            .map(|b| b.weathers.clone())
        else {
            return;
        };
        if let Some(id) = pick(&list, &mut self.rng) {
            self.start_weather(id);
        }
    }

    /// 날씨를 바로 바꾼다 (설정 작업 — 에디터 스크립트·시험). 이벤트는 내지 않는다.
    pub fn set_weather(&mut self, id: Option<WeatherId>) {
        match id.filter(|w| self.weathers.contains_key(w)) {
            Some(w) => self.start_weather(w),
            None => self.weather = None,
        }
    }

    #[must_use]
    pub fn biome(&self) -> Option<BiomeId> {
        self.biome
    }

    /// 지금 날씨. 날씨가 없는 존이면 `None`.
    #[must_use]
    pub fn weather(&self) -> Option<WeatherId> {
        self.weather.map(|w| w.id)
    }

    fn start_weather(&mut self, id: WeatherId) {
        let Some(def) = self.weathers.get(&id) else {
            return;
        };
        let (lo, hi) = (def.min_ms.min(def.max_ms), def.min_ms.max(def.max_ms));
        let span = u64::from(hi - lo) + 1;
        let ms = u64::from(lo) + self.rng.next_u64() % span;
        self.weather = Some(WeatherState {
            id,
            until: self.now() + Duration::from_millis(ms.max(1)),
        });
    }

    /// 지속 시간이 끝났으면 다음 날씨로 — `step` 이 부른다.
    pub(crate) fn step_weather(&mut self, events: &mut Vec<Event>) {
        let Some(w) = self.weather else {
            return;
        };
        if self.now() < w.until {
            return;
        }
        let next = self
            .weathers
            .get(&w.id)
            .map(|d| d.next.clone())
            .unwrap_or_default();
        let id = pick(&next, &mut self.rng).unwrap_or(w.id);
        self.start_weather(id);
        if id != w.id {
            events.push(Event::WeatherChanged { weather: id });
        }
    }
}

#[cfg(test)]
mod tests {
    use nexus_core::Vec2;

    use super::*;
    use crate::{Authority, LocalAuthority, Tile, TileMap};

    const SUN: WeatherId = WeatherId(1);
    const RAIN: WeatherId = WeatherId(2);
    const FOREST: BiomeId = BiomeId(1);

    fn world(seed: u64) -> LocalAuthority {
        let mut w = SimWorld::new(TileMap::new(4, 4, 1.0, Vec2::ZERO, Tile::default()));
        w.set_seed(seed);
        w.define_weather(
            SUN,
            WeatherDef {
                min_ms: 1000,
                max_ms: 2000,
                next: vec![(RAIN, 1)],
            },
        );
        w.define_weather(
            RAIN,
            WeatherDef {
                min_ms: 500,
                max_ms: 500,
                next: vec![(SUN, 1)],
            },
        );
        w.define_biome(
            FOREST,
            BiomeDef {
                weathers: vec![(SUN, 1)],
            },
        );
        w.set_biome(Some(FOREST));
        LocalAuthority::new(w)
    }

    fn changes(auth: &mut LocalAuthority, ticks: u32) -> Vec<WeatherId> {
        (0..ticks)
            .flat_map(|_| auth.tick(Duration::from_millis(50)))
            .filter_map(|e| match e {
                Event::WeatherChanged { weather } => Some(weather),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_biome_picks_the_first_weather_and_it_turns_over() {
        let mut auth = world(3);
        assert_eq!(auth.world().weather(), Some(SUN));
        // 맑음 1~2초 → 비 0.5초 → 맑음 … 6초 안에 적어도 두 번 바뀐다.
        let seen = changes(&mut auth, 120);
        assert!(seen.len() >= 2, "{seen:?}");
        assert_eq!(seen[0], RAIN);
        assert_eq!(seen[1], SUN);
    }

    #[test]
    fn the_same_seed_gives_the_same_weather() {
        let a = changes(&mut world(9), 400);
        let b = changes(&mut world(9), 400);
        assert_eq!(a, b);
    }

    #[test]
    fn no_biome_means_no_weather() {
        let mut auth = world(1);
        auth.world_mut().set_biome(None);
        assert_eq!(auth.world().weather(), None);
        assert!(changes(&mut auth, 100).is_empty());
    }
}
