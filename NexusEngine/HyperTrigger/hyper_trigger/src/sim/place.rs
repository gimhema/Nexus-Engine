//! 맵에서 온 규칙 — 지형 충돌·경사면, 거점(적 무리)과 재등장, 출구, 상호작용, 지역, 대기실.
//!
//! 맵 파일(`nexus-world`)을 [`Place`] 로 바꾸는 일은 `level.rs` 가 한다. 여기는 파일도 화면도 모른다.
//! 맵이 없는 게임(`game.json` 하나)은 빈 [`Place`] 라 이 파일의 규칙이 아무것도 바꾸지 않는다.

use std::ops::Range;
use std::sync::Arc;

use nexus_core::{Vec2, Vec3};
use nexus_world::TerrainData;

use super::{Aabb, EPS, Enemy, State, World};

/// 이보다 가파르면 오르지 못하고 미끄러진다 — 45° 남짓 (면 법선의 z).
pub const MAX_SLOPE_COS: f32 = 0.70;
/// 이보다 먼 적은 움직이지 않는다 (열린 맵에서만, m).
pub const SLEEP_RANGE: f32 = 130.0;
/// 열린 맵에서 적이 알아보는 거리 (m) — 거점끼리 한꺼번에 몰려오지 않게 짧다.
pub const OPEN_SIGHT: f32 = 45.0;
/// 플레이어가 이만큼 떨어져 있어야 거점이 다시 찬다 (m) — 눈앞에서 솟아나지 않게.
const RESPAWN_CLEARANCE: f32 = 70.0;
/// 이 안에 쫓아오는 적이 있으면 쉬지 못한다 (m).
const REST_CLEARANCE: f32 = 40.0;
/// 미끄러지는 속도 (m/s).
const SLIDE_SPEED: f32 = 4.0;
/// 맵 가장자리에서 떨어져야 하는 거리 (m).
const EDGE: f32 = 1.0;

/// 다른 맵으로 가는 문.
#[derive(Clone, Debug, PartialEq)]
pub struct Exit {
    pub bounds: Aabb,
    pub map: String,
    pub spawn: String,
}

/// 다가가서 누르는 것.
#[derive(Clone, Debug, PartialEq)]
pub struct Interact {
    pub pos: Vec3,
    pub radius: f32,
    pub label: String,
    /// 월드 카탈로그의 이벤트 이름.
    pub event: String,
}

/// 이름이 있는 구역.
#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    pub name: String,
    pub bounds: Aabb,
    /// 대기실이어도 이 안에서는 총과 손을 그린다 (쏘지는 못한다) — 훈련장.
    pub show_hands: bool,
}

/// 적 무리 하나 — `World::enemies` 의 이어진 구간을 가진다.
#[derive(Clone, Debug, PartialEq)]
pub struct Camp {
    pub name: String,
    pub pos: Vec3,
    /// 다시 차는 데 걸리는 시간 (초). 0 이면 다시 나오지 않는다.
    pub respawn: f32,
    pub members: Range<usize>,
    /// 지역 레벨.
    pub level: u32,
    /// 다 쓰러뜨린 시각.
    pub cleared_at: Option<f32>,
}

/// 출격 화면의 한 줄.
#[derive(Clone, Debug, PartialEq)]
pub struct Mission {
    pub map: String,
    pub name: String,
    pub detail: String,
    /// 맵 목록에 적은 설명 (`about`).
    pub about: String,
    /// 거점 레벨의 가장 낮은 것과 높은 것.
    pub levels: (u32, u32),
    /// 레벨 순.
    pub camps: Vec<MissionCamp>,
    /// 출격 화면의 그림 이름.
    pub art: String,
    /// 이 거점들을 한 번씩 제압하면 해방된다. 비었으면 해방이 없는 곳.
    pub free_when: Vec<String>,
    /// 해방하려면 클리어해야 하는 던전의 id 와 이름 — `dungeons.rs` 가 채운다.
    pub dungeons: Vec<(String, String)>,
    /// 먼저 해방해야 하는 맵들.
    pub needs: Vec<String>,
    /// 맵 파일을 읽을 수 있다.
    pub readable: bool,
    /// 해방했다 — `progress.rs` 가 채운다.
    pub freed: bool,
    /// 지금 떠날 수 있다.
    pub open: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MissionCamp {
    pub name: String,
    pub level: u32,
    pub boss: bool,
}

/// 배치 자리 표시 — 규칙은 `nest.rs`, 여기는 그릴 것만 안다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PadMark {
    pub pos: Vec3,
    pub color: [f32; 3],
    /// 모듈이 놓여 있다 — 모서리 표시등을 끈다.
    pub filled: bool,
    /// 멀리서 보이는 빛기둥 (워프 지원기).
    pub beacon: bool,
}

/// 맵이 월드에 더하는 것.
#[derive(Clone, Debug, Default)]
pub struct Place {
    pub terrain: Option<Arc<TerrainData>>,
    /// 맵의 반 크기 — 이 밖으로 나가지 못한다.
    pub half: Option<Vec2>,
    /// 대기실 — 무기를 내리고, 다치지 않는다.
    pub peaceful: bool,
    /// 맵으로 연 월드 — 이기고 끝나는 목표가 없고, 먼 적은 잠든다.
    pub open: bool,
    pub camps: Vec<Camp>,
    pub exits: Vec<Exit>,
    pub interacts: Vec<Interact>,
    pub regions: Vec<Region>,
    pub missions: Vec<Mission>,
    /// 모듈을 놓는 자리.
    pub pads: Vec<PadMark>,
    /// 모듈을 노리는 습격.
    pub raids: Option<super::posts::Raids>,
    /// 지역 이벤트.
    pub incidents: Option<super::incidents::Plan>,
    /// 목표 문구의 앞부분.
    pub objective: String,
}

impl Place {
    #[must_use]
    pub fn floor(&self, x: f32, y: f32) -> Option<f32> {
        self.terrain.as_ref()?.height_at(x, y)
    }
}

/// 지형 위로 몸을 맞춘 결과.
#[derive(Clone, Copy, Debug)]
pub(super) struct Settled {
    pub pos: Vec3,
    pub ground: bool,
    /// 가파른 면이라 미끄러지는 중.
    pub slide: bool,
}

/// 지형을 따라 한 축을 움직인 자리 — 오르막이면 올려 주고, 너무 가파르면 `None`.
pub(super) fn climb(terrain: &TerrainData, from: Vec3, mut to: Vec3) -> Option<Vec3> {
    let Some(h) = terrain.height_at(to.x, to.y) else {
        return Some(to);
    };
    if h <= to.z + EPS {
        return Some(to);
    }
    let uphill = terrain
        .height_at(from.x, from.y)
        .is_none_or(|here| h > here + EPS);
    if uphill && steep(terrain, to) {
        return None;
    }
    to.z = h;
    Some(to)
}

fn steep(terrain: &TerrainData, p: Vec3) -> bool {
    terrain
        .normal_at(p.x, p.y)
        .is_some_and(|n| n.z < MAX_SLOPE_COS)
}

/// 위아래로 움직인 뒤 지형에 맞춘다. `free(p)` 는 그 자리가 상자에 막히지 않았는가.
///
/// 서 있던 몸은 내리막에서도 땅에 붙는다 — 안 그러면 걸을 때마다 허공을 디뎌 통통 튄다.
pub(super) fn settle(
    terrain: &TerrainData,
    pos: Vec3,
    delta: Vec3,
    grounded: bool,
    on_block: bool,
    free: impl Fn(Vec3) -> bool,
) -> Settled {
    let stay = Settled {
        pos,
        ground: on_block,
        slide: false,
    };
    let Some(h) = terrain.height_at(pos.x, pos.y) else {
        return stay;
    };
    let is_steep = steep(terrain, pos);
    let snap = if grounded && !on_block && !is_steep && delta.z <= 0.0 {
        delta.truncate().length() * 1.3 + 0.05
    } else {
        0.0
    };
    if pos.z > h + snap {
        return stay;
    }
    let landed = Vec3::new(pos.x, pos.y, h);
    if pos.z > h && !free(landed) {
        return stay;
    }
    if !is_steep {
        return Settled {
            pos: landed,
            ground: true,
            slide: false,
        };
    }
    // 가파르다 — 아래로 미끄러진다. 더 내려갈 곳이 없으면(골짜기 바닥) 선 것으로 친다
    let down = terrain
        .normal_at(pos.x, pos.y)
        .map_or(Vec3::ZERO, |n| Vec3::new(n.x, n.y, 0.0).normalize_or_zero());
    let mut next = landed + down * (SLIDE_SPEED / 60.0);
    match terrain.height_at(next.x, next.y) {
        Some(z) if z < h - EPS => {
            next.z = z;
            if free(next) {
                return Settled {
                    pos: next,
                    ground: false,
                    slide: true,
                };
            }
            Settled {
                pos: landed,
                ground: true,
                slide: false,
            }
        }
        _ => Settled {
            pos: landed,
            ground: true,
            slide: false,
        },
    }
}

impl World {
    /// 맵의 규칙을 얹는다. 거점의 적은 이미 `enemies` 에 들어 있어야 한다.
    #[must_use]
    pub fn with_place(mut self, place: Place) -> Self {
        for camp in &place.camps {
            for e in self
                .enemies
                .get_mut(camp.members.clone())
                .into_iter()
                .flatten()
            {
                e.set_level(camp.level);
            }
        }
        self.fresh = self.enemies.clone();
        let feet = self.player.bounds();
        // 출구 안에서 시작했으면 한 번 나갔다 들어와야 열린다
        self.in_exit = place.exits.iter().any(|e| e.bounds.overlaps(&feet));
        self.place = place;
        self.update_objective();
        self
    }

    /// 지형에 처음 닿는 거리와 면의 방향.
    pub(super) fn terrain_ray(&self, from: Vec3, dir: Vec3, len: f32) -> Option<(f32, Vec3)> {
        self.place
            .terrain
            .as_ref()?
            .raycast(from, dir, len)
            .map(|(t, _, n)| (t, n))
    }

    /// 지금 누를 수 있는 것 — 반경 안에서 가장 가까운 것.
    #[must_use]
    pub fn nearby(&self) -> Option<&Interact> {
        if self.state != State::Playing {
            return None;
        }
        let at = self.player.pos;
        self.place
            .interacts
            .iter()
            .map(|i| (i.pos.distance(at), i))
            .filter(|(d, i)| *d <= i.radius)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, i)| i)
    }

    /// 잠든 적인가 — 멀면 움직이지 않고, 다친 것도 쫓던 것도 처음으로 돌아간다.
    pub(super) fn sleeps(&mut self, i: usize, dist: f32) -> bool {
        if !self.place.open || dist <= SLEEP_RANGE || self.enemies[i].raider {
            return false;
        }
        let e = &mut self.enemies[i];
        if let Some(f) = self.fresh.get(i)
            && (e.alert || e.pos.distance_squared(f.pos) > 1.0)
        {
            let fit = e.fit;
            *e = Enemy { fit, ..f.clone() };
        }
        true
    }

    /// 1인칭으로 총과 손을 보는 곳인가 — 대기실은 3인칭이고, 그 안의 훈련장 구역만 1인칭이다.
    #[must_use]
    pub fn hands_visible(&self) -> bool {
        !self.place.peaceful
            || self
                .region
                .is_some_and(|i| self.place.regions[i].show_hands)
    }

    /// 한 tick 의 맵 규칙 — 가장자리, 출구, 지역 이름, 거점.
    pub(super) fn step_place(&mut self) {
        if !self.place.open {
            return;
        }
        if let Some(half) = self.place.half {
            let lim = half - Vec2::splat(EDGE);
            let p = &mut self.player;
            let held = p.pos.truncate().clamp(-lim, lim);
            p.pos = held.extend(p.pos.z);
        }
        let body = self.player.bounds();

        let hit = self
            .place
            .exits
            .iter()
            .find(|e| e.bounds.overlaps(&body))
            .map(|e| (e.map.clone(), e.spawn.clone()));
        if let Some(to) = &hit
            && !self.in_exit
        {
            self.travel = Some(to.clone());
        }
        self.in_exit = hit.is_some();

        let feet = self.player.pos + Vec3::Z * 0.5;
        let region = self
            .place
            .regions
            .iter()
            .position(|r| feet.cmpge(r.bounds.min).all() && feet.cmple(r.bounds.max).all());
        if region != self.region {
            self.region = region;
            if let Some(i) = region {
                let name = self.place.regions[i].name.clone();
                let camp = self.place.camps.iter().find(|c| c.name == name);
                self.say(match camp {
                    Some(c) => format!("{name} 진입 · 레벨 {}", c.level),
                    None => format!("{name} 진입"),
                });
            }
        }

        let mut changed = false;
        for c in 0..self.place.camps.len() {
            let camp = &self.place.camps[c];
            let members = camp.members.clone();
            match camp.cleared_at {
                None if !members.is_empty()
                    && !self.enemies[members.clone()].iter().any(Enemy::alive) =>
                {
                    let line = format!("{} 제압", camp.name);
                    self.place.camps[c].cleared_at = Some(self.time);
                    self.say(line);
                    self.sound(super::SoundEvent::CampClear);
                    changed = true;
                }
                Some(at)
                    if camp.respawn > 0.0
                        && self.time - at >= camp.respawn
                        && camp.pos.distance(self.player.pos) > RESPAWN_CLEARANCE =>
                {
                    self.refill(c);
                    changed = true;
                }
                _ => {}
            }
        }
        if changed {
            self.update_objective();
        }
    }

    /// 거점 `c` 의 적을 처음 모습으로 되돌린다.
    fn refill(&mut self, c: usize) {
        for i in self.place.camps[c].members.clone() {
            if let Some(f) = self.fresh.get(i) {
                let fit = self.enemies[i].fit;
                self.enemies[i] = Enemy { fit, ..f.clone() };
            }
        }
        self.place.camps[c].cleared_at = None;
    }

    /// 이미 정리한 거점으로 만든다 — `passed` 초 전에 정리한 것으로 친다.
    pub fn clear_camp(&mut self, c: usize, passed: f32) {
        for i in self.place.camps[c].members.clone() {
            let e = &mut self.enemies[i];
            e.health = 0;
            e.died_at = Some(f32::NEG_INFINITY);
        }
        self.place.camps[c].cleared_at = Some(self.time - passed);
        self.update_objective();
    }

    /// 맵에 없던 소품과 상호작용을 통째로 바꿔 세운다 — `event` 가 이 앞머리인 상호작용이 그 대상이다.
    pub fn set_fixtures(
        &mut self,
        prefix: &str,
        props: Vec<super::Prop>,
        interacts: Vec<Interact>,
        pads: Vec<PadMark>,
    ) {
        self.props.retain(|p| !p.fixture);
        self.props.extend(props);
        self.place
            .interacts
            .retain(|i| !i.event.starts_with(prefix));
        self.place.interacts.extend(interacts);
        self.place.pads = pads;
        self.rebuild_props();
    }

    /// 쫓아오는 적이 가까이 있다 — 쉴 수 없다.
    #[must_use]
    pub fn threatened(&self) -> bool {
        self.enemies
            .iter()
            .any(|e| e.alive() && e.alert && e.pos.distance(self.player.pos) < REST_CLEARANCE)
    }

    /// 쉰다 — 체력과 탄이 차고, 모든 거점의 적이 처음으로 돌아온다.
    pub fn rest(&mut self) {
        let p = &mut self.player;
        p.health = p.max_health;
        p.reload = 0.0;
        p.reload_shells = 0;
        p.ammo = self.weapons.iter().map(|w| w.magazine).collect();
        self.fill_shield();
        self.projectiles.clear();
        for c in 0..self.place.camps.len() {
            self.refill(c);
        }
        self.update_objective();
    }

    /// 플레이어를 옮긴다 — 땅 위에 세우고 `toward` 를 본다.
    pub fn stand_at(&mut self, at: Vec2, toward: Vec2) {
        // 땅 위에 깔린 판이 있으면 그 위에 — 박히면 옆으로 밀려난다
        let ground = self.place.floor(at.x, at.y);
        let plate = ground.and_then(|z| self.ground_below(at.extend(z + 0.8), 1.0));
        let floor = plate.or(ground);
        let p = &mut self.player;
        p.pos = at.extend(floor.unwrap_or(p.pos.z) + 0.05);
        p.prev_pos = p.pos;
        p.vel = Vec3::ZERO;
        p.grapple = None;
        let d = toward - at;
        if d.length_squared() > 1e-6 {
            p.yaw = d.y.atan2(d.x);
            p.pitch = 0.0;
        }
    }

    fn update_objective(&mut self) {
        if !self.place.open {
            return;
        }
        if self.dungeon.is_some() {
            return self.tell_goal();
        }
        let total = self.place.camps.len();
        self.goal.text = if total == 0 {
            self.place.objective.clone()
        } else {
            let done = self
                .place
                .camps
                .iter()
                .filter(|c| c.cleared_at.is_some())
                .count();
            format!("{} {done}/{total}", self.place.objective)
        };
    }
}

#[cfg(test)]
mod tests {
    use super::super::Controls;
    use super::*;
    use crate::spec::{EnemySpec, GameSpec};
    use nexus_world::TerrainSpec;

    const DT: f32 = 1.0 / 60.0;

    /// 64m 맵 — `slope(x)` 가 높이.
    fn ground(slope: impl Fn(f32) -> f32) -> Arc<TerrainData> {
        let spec = TerrainSpec {
            cell: 2.0,
            min_height: -20.0,
            max_height: 60.0,
            ..TerrainSpec::default()
        };
        let mut t = TerrainData::flat([64.0, 64.0], &spec, 0.0);
        for gy in 0..t.rows {
            for gx in 0..t.cols {
                let (x, _) = t.vertex_xy(gx, gy);
                t.set_vertex_height(gx, gy, slope(x));
            }
        }
        Arc::new(t)
    }

    fn world(terrain: Arc<TerrainData>, change: impl FnOnce(&mut GameSpec, &mut Place)) -> World {
        let mut spec = GameSpec::starter();
        spec.blocks.clear();
        spec.enemies.clear();
        spec.player.spawn = [0.0, 0.0, terrain.height_at(0.0, 0.0).unwrap()];
        spec.player.yaw_deg = 0.0;
        let mut place = Place {
            terrain: Some(terrain),
            half: Some(Vec2::splat(32.0)),
            open: true,
            ..Place::default()
        };
        change(&mut spec, &mut place);
        World::from_spec(&spec, 1).with_place(place)
    }

    fn walk(x: f32) -> Controls {
        Controls {
            walk: Vec2::new(x, 0.0),
            ..Controls::default()
        }
    }

    #[test]
    fn walking_follows_a_gentle_slope_both_ways_without_hopping() {
        let mut w = world(ground(|x| x * 0.4), |_, _| {});
        for dir in [1.0, -1.0] {
            for _ in 0..90 {
                w.step(DT, &walk(dir));
                let p = w.player.pos;
                assert!((p.z - p.x * 0.4).abs() < 0.02, "{p}");
                assert!(w.player.on_ground, "{p}");
            }
        }
    }

    #[test]
    fn a_cliff_stops_the_player_and_slides_them_back() {
        let mut w = world(ground(|x| ((x - 6.0) * 2.5).max(0.0)), |_, _| {});
        for _ in 0..180 {
            w.step(DT, &walk(1.0));
        }
        assert!(w.player.pos.x < 7.0, "{}", w.player.pos);
        // 비탈에 떨어뜨리면 아래로 내려온다
        w.player.pos = Vec3::new(12.0, 0.0, 20.0);
        for _ in 0..240 {
            w.step(DT, &Controls::default());
        }
        assert!(w.player.pos.x < 8.0, "{}", w.player.pos);
        assert!(w.player.on_ground);
    }

    #[test]
    fn hills_stop_bullets_and_the_map_edge_stops_the_player() {
        let mut w = world(ground(|x| if x > 9.0 { 8.0 } else { 0.0 }), |spec, _| {
            spec.enemies.push(EnemySpec {
                pos: [20.0, 0.0, 8.0],
                ..GameSpec::starter().enemies[0].clone()
            });
        });
        let hit = w.terrain_ray(Vec3::new(0.0, 0.0, 1.0), Vec3::X, 50.0);
        assert!(hit.is_some_and(|(t, n)| t < 11.0 && n.x < -0.5));
        assert!(!w.clear_line(Vec3::Z, Vec3::new(20.0, 0.0, 8.5)));
        w.player.yaw = std::f32::consts::PI;
        for _ in 0..600 {
            w.step(DT, &walk(1.0));
        }
        assert!((w.player.pos.x + 31.0).abs() < 0.1, "{}", w.player.pos);
        assert_eq!(w.state, State::Playing);
    }

    #[test]
    fn an_exit_opens_only_when_walked_into() {
        let door = |x: f32| Exit {
            bounds: Aabb::from_center(Vec3::new(x, 0.0, 1.5), Vec3::splat(3.0)),
            map: String::from("lobby"),
            spawn: String::from("from_zone"),
        };
        let mut w = world(ground(|_| 0.0), |_, p| p.exits = vec![door(0.0), door(6.0)]);
        w.step(DT, &Controls::default());
        assert_eq!(w.travel, None, "문 안에서 시작해도 바로 넘어가지 않는다");
        for _ in 0..60 {
            w.step(DT, &walk(1.0));
        }
        assert_eq!(
            w.travel,
            Some((String::from("lobby"), String::from("from_zone")))
        );
    }

    #[test]
    fn a_cleared_camp_refills_only_when_the_player_is_away() {
        let mut w = world(ground(|_| 0.0), |spec, p| {
            for y in [-2.0, 2.0] {
                spec.enemies.push(EnemySpec {
                    pos: [8.0, y, 0.0],
                    damage: 0,
                    ..GameSpec::starter().enemies[0].clone()
                });
            }
            p.objective = String::from("거점 제압");
            p.camps.push(Camp {
                name: String::from("초소"),
                pos: Vec3::new(8.0, 0.0, 0.0),
                respawn: 5.0,
                members: 0..2,
                level: 1,
                cleared_at: None,
            });
        });
        assert_eq!(w.goal.text, "거점 제압 0/1");
        for i in 0..2 {
            w.hurt_enemy(i, 10_000, Vec3::ZERO);
        }
        w.step(DT, &Controls::default());
        assert_eq!(w.goal.text, "거점 제압 1/1");
        assert_eq!(w.state, State::Playing, "열린 맵은 끝나지 않는다");
        for _ in 0..600 {
            w.step(DT, &Controls::default());
        }
        assert_eq!(w.enemies_left(), 0, "눈앞에서는 다시 나오지 않는다");
        w.place.camps[0].pos.x = 200.0;
        w.step(DT, &Controls::default());
        assert_eq!(w.enemies_left(), 2);
        assert_eq!(w.goal.text, "거점 제압 0/1");
    }

    #[test]
    fn far_enemies_sleep_and_forget() {
        let mut w = world(ground(|_| 0.0), |spec, _| {
            spec.enemies.push(EnemySpec {
                pos: [10.0, 0.0, 0.0],
                ..GameSpec::starter().enemies[0].clone()
            });
        });
        w.hurt_enemy(0, 1, Vec3::ZERO);
        w.enemies[0].pos.x = 500.0;
        w.step(DT, &Controls::default());
        assert!(!w.enemies[0].alert);
        assert_eq!(w.enemies[0].pos.x, 10.0);
    }

    #[test]
    fn the_lobby_keeps_weapons_down() {
        let mut w = world(ground(|_| 0.0), |_, p| {
            p.peaceful = true;
            p.interacts.push(Interact {
                pos: Vec3::new(3.0, 0.0, 0.0),
                radius: 2.0,
                label: String::from("출격 콘솔"),
                event: String::from("open_mission_select"),
            });
        });
        let ammo = w.player.ammo.clone();
        assert!(w.nearby().is_none());
        for _ in 0..30 {
            w.step(
                DT,
                &Controls {
                    fire: true,
                    aim: true,
                    ..walk(1.0)
                },
            );
        }
        assert_eq!(w.player.ammo, ammo);
        assert_eq!(w.player.aim, 0.0);
        assert_eq!(w.nearby().unwrap().event, "open_mission_select");
    }
}
