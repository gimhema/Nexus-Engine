//! 적의 길찾기 — 표적마다 "여기서는 어느 쪽으로 가야 하나" 지도([`Flow`]) 한 장을 만들어 적들이 나눠 쓴다.
//!
//! - 표적에서 바깥으로 1m 칸을 퍼뜨린다. 칸마다 표적 쪽 이웃을 기억하므로 적은 제 칸만 보면 된다.
//! - 한 tick 에 [`BUDGET`] 칸까지만 퍼뜨린다 — 적이 많아도, 표적이 뛰어다녀도 끊기지 않는다. 다 퍼지기 전에도
//!   이미 닿은 칸은 쓸 수 있고, 새로 만드는 동안에는 앞의 지도를 쓴다.
//! - 표적이 보이면 곧장 가고, 안 보이거나 막혔을 때만 지도를 본다 (`sim.rs` 의 `step_enemies`).
//! - 올라서지 못하는 턱, 가파른 비탈, 높은 낭떠러지, 몸이 안 들어가는 틈은 길이 아니다.

use std::collections::VecDeque;

use nexus_core::{Vec2, Vec3};
use nexus_world::TerrainData;

use super::{Aabb, Grid, STEP_HEIGHT, World, place};

/// 지도의 한 변 (칸 = 1m).
const SIDE: i32 = 128;
/// 한 tick 에 퍼뜨리는 칸 수 (모든 지도를 합쳐).
const BUDGET: usize = 700;
/// 표적이 이만큼 움직이면 새로 만든다 (m).
const STALE: f32 = 2.0;
/// 이만큼 아무도 보지 않으면 버린다 (초).
const UNUSED: f32 = 3.0;
/// 뛰어내릴 수 있는 높이 (m).
const DROP: f32 = 2.2;
const NONE: u16 = u16::MAX;

/// 무엇으로 가는 길인가.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Goal {
    Player,
    /// 모듈 (`World::posts` 의 차례).
    Post(usize),
}

/// 움직이는 세계의 생김새 — 지도를 퍼뜨릴 때 본다.
struct Ground<'a> {
    blocks: &'a [Aabb],
    grid: &'a Grid,
    terrain: Option<&'a TerrainData>,
}

impl Ground<'_> {
    /// `(x, y)` 에서 `z` 가까이 설 수 있는 높이. `z` 는 표적 쪽 이웃 칸의 높이다.
    fn stand(&self, at: Vec2, z: f32, body: (f32, f32), near: &mut Vec<u32>) -> Option<f32> {
        let (half, height) = body;
        let column = Aabb {
            min: Vec3::new(at.x - half, at.y - half, z - DROP - 0.5),
            max: Vec3::new(at.x + half, at.y + half, z + DROP + height),
        };
        self.grid.near(&column, near);
        let mut best: Option<f32> = None;
        let mut offer = |h: f32, step: f32| {
            // 적은 이 칸에서 `z` 로 간다 — 오르는 높이는 `step`, 내려가는 높이는 `DROP` 까지
            if z - h <= step && h - z <= DROP && best.is_none_or(|b| (h - z).abs() < (b - z).abs())
            {
                best = Some(h);
            }
        };
        if let Some(t) = self.terrain
            && let Some(h) = t.height_at(at.x, at.y)
            && t.normal_at(at.x, at.y)
                .is_none_or(|n| n.z >= place::MAX_SLOPE_COS)
        {
            offer(h, 1.4);
        }
        for &i in near.iter() {
            let b = &self.blocks[i as usize];
            if b.min.x <= at.x && at.x <= b.max.x && b.min.y <= at.y && at.y <= b.max.y {
                offer(b.max.z, STEP_HEIGHT);
            }
        }
        let h = best?;
        // 턱은 올라서므로 그 위쪽 몸만 본다
        let room = Aabb {
            min: Vec3::new(at.x - half, at.y - half, h + STEP_HEIGHT + 0.02),
            max: Vec3::new(at.x + half, at.y + half, h + height),
        };
        let free = !near
            .iter()
            .any(|&i| self.blocks[i as usize].overlaps(&room));
        free.then_some(h)
    }
}

/// 한 장의 지도.
#[derive(Debug)]
struct Sheet {
    goal: Vec3,
    /// 왼쪽 아래 칸.
    low: (i32, i32),
    /// 칸마다 표적 쪽 이웃. `NONE` 은 아직 닿지 않음, 자기 자신은 도착.
    next: Vec<u16>,
    z: Vec<f32>,
    open: VecDeque<u16>,
}

impl Sheet {
    fn new(goal: Vec3) -> Self {
        let n = (SIDE * SIDE) as usize;
        Self {
            goal,
            low: (
                goal.x.floor() as i32 - SIDE / 2,
                goal.y.floor() as i32 - SIDE / 2,
            ),
            next: vec![NONE; n],
            z: vec![0.0; n],
            open: VecDeque::new(),
        }
    }

    fn center(&self, i: u16) -> Vec2 {
        let i = i32::from(i);
        Vec2::new(
            (self.low.0 + i % SIDE) as f32 + 0.5,
            (self.low.1 + i / SIDE) as f32 + 0.5,
        )
    }

    fn index(&self, x: i32, y: i32) -> Option<u16> {
        let (x, y) = (x - self.low.0, y - self.low.1);
        ((0..SIDE).contains(&x) && (0..SIDE).contains(&y)).then(|| (y * SIDE + x) as u16)
    }

    /// 표적 둘레의 설 수 있는 칸에서 시작한다 — 모듈처럼 표적이 막힌 자리일 수도 있다.
    fn seed(&mut self, ground: &Ground, body: (f32, f32), near: &mut Vec<u32>) {
        let c = (self.goal.x.floor() as i32, self.goal.y.floor() as i32);
        for reach in 0..4i32 {
            for y in -reach..=reach {
                for x in -reach..=reach {
                    if i32::max(x.abs(), y.abs()) != reach {
                        continue;
                    }
                    let Some(i) = self.index(c.0 + x, c.1 + y) else {
                        continue;
                    };
                    if let Some(z) = ground.stand(self.center(i), self.goal.z, body, near) {
                        self.next[i as usize] = i;
                        self.z[i as usize] = z;
                        self.open.push_back(i);
                    }
                }
            }
            if !self.open.is_empty() {
                return;
            }
        }
    }

    /// `left` 칸까지 퍼뜨린다. 다 퍼졌으면 `true`.
    fn spread(
        &mut self,
        ground: &Ground,
        body: (f32, f32),
        near: &mut Vec<u32>,
        left: &mut usize,
    ) -> bool {
        const AROUND: [(i32, i32); 8] = [
            (1, 0),
            (-1, 0),
            (0, 1),
            (0, -1),
            (1, 1),
            (-1, 1),
            (1, -1),
            (-1, -1),
        ];
        while *left > 0 {
            let Some(i) = self.open.pop_front() else {
                return true;
            };
            *left -= 1;
            let (x, y) = (
                self.low.0 + i32::from(i) % SIDE,
                self.low.1 + i32::from(i) / SIDE,
            );
            let z = self.z[i as usize];
            for (dx, dy) in AROUND {
                let Some(j) = self.index(x + dx, y + dy) else {
                    continue;
                };
                if self.next[j as usize] != NONE {
                    continue;
                }
                let Some(h) = ground.stand(self.center(j), z, body, near) else {
                    continue;
                };
                // 모서리를 가로지르지 않는다 — 양옆도 열려 있고, 올라설 수 있는 높이여야 한다
                let open = |x, y| {
                    self.index(x, y).is_some_and(|k| {
                        let k = k as usize;
                        self.next[k] != NONE && self.z[k] <= h + STEP_HEIGHT
                    })
                };
                if dx != 0 && dy != 0 && !(open(x + dx, y) && open(x, y + dy)) {
                    continue;
                }
                self.next[j as usize] = i;
                self.z[j as usize] = h;
                self.open.push_back(j);
            }
        }
        self.open.is_empty()
    }

    /// `at` 에서 가야 할 방향. 지도에 없는 자리면 `None`.
    fn way(&self, at: Vec3) -> Option<Vec2> {
        let (x, y) = (at.x.floor() as i32, at.y.floor() as i32);
        let known = |x: i32, y: i32| {
            self.index(x, y).filter(|&i| {
                // 올라서지 못할 만큼 위에 있는 칸은 옆에 붙어 서 있을 뿐 그 길 위가 아니다
                let up = self.z[i as usize] - at.z;
                self.next[i as usize] != NONE && up < STEP_HEIGHT + 0.12 && up > -DROP
            })
        };
        // 벽에 바싹 붙어 제 칸이 길이 아닐 수 있다 — 그러면 가장 가까운 이웃 칸으로
        let Some(i) = known(x, y) else {
            return (-1..=1)
                .flat_map(|dy| (-1..=1).map(move |dx| (dx, dy)))
                .filter_map(|(dx, dy)| known(x + dx, y + dy))
                .map(|i| self.center(i) - at.truncate())
                .min_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
                .and_then(Vec2::try_normalize);
        };
        let first = self.next[i as usize];
        if first == i {
            return (self.goal - at).truncate().try_normalize();
        }
        // 다음 칸이 한 번에 오르기엔 높다 — 아직 제 칸의 턱에 올라서지 못했다. 제 칸부터
        if self.z[first as usize] - at.z > STEP_HEIGHT + 0.12 {
            return (self.center(i) - at.truncate()).try_normalize();
        }
        // 두 칸 앞을 섞어 갈지자를 줄인다
        let second = self.next[first as usize];
        let aim = (self.center(first) + self.center(second)) * 0.5;
        (aim - at.truncate()).try_normalize()
    }
}

/// 한 표적으로 가는 길 — 몸 크기마다 따로.
#[derive(Debug)]
struct Flow {
    goal: Goal,
    body: (f32, f32),
    ready: Option<Sheet>,
    making: Option<Sheet>,
    used: f32,
}

#[derive(Debug, Default)]
pub(super) struct Paths {
    flows: Vec<Flow>,
}

impl Paths {
    /// 막는 것이 바뀌었다 — 처음부터 다시 만든다.
    pub fn clear(&mut self) {
        self.flows.clear();
    }
}

/// 몸 크기를 몇 가지로 묶는다 — `(반폭, 키)`.
fn size_class(half: f32, height: f32) -> (f32, f32) {
    let half = [0.45, 0.7, 1.0, 1.6]
        .into_iter()
        .find(|h| half <= *h + 0.05)
        .unwrap_or(2.4);
    (half, if height <= 2.4 { 2.4 } else { height.ceil() })
}

impl World {
    /// `i` 번 적이 `goal`(지금 자리 `to`)로 가려면 어느 쪽으로 걸어야 하나.
    pub(super) fn way_to(&mut self, i: usize, goal: Goal, to: Vec3) -> Option<Vec2> {
        let e = &self.enemies[i];
        let (at, body) = (e.pos, size_class(e.half(), e.height));
        let found = self
            .paths
            .flows
            .iter()
            .position(|f| f.goal == goal && f.body == body);
        let k = found.unwrap_or_else(|| {
            self.paths.flows.push(Flow {
                goal,
                body,
                ready: None,
                making: None,
                used: self.time,
            });
            self.paths.flows.len() - 1
        });
        let flow = &mut self.paths.flows[k];
        flow.used = self.time;
        let newest = flow.making.as_ref().or(flow.ready.as_ref());
        if flow.making.is_none() && newest.is_none_or(|s| s.goal.distance(to) > STALE) {
            // 공중에 뜬 표적은 발밑의 땅으로
            let floor = self.ground_below(to + Vec3::Z * 0.3, 30.0);
            let floor = floor.or_else(|| self.place.floor(to.x, to.y));
            let mut sheet = Sheet::new(to.with_z(floor.unwrap_or(to.z)));
            let ground = Ground {
                blocks: &self.blocks,
                grid: &self.grid,
                terrain: self.place.terrain.as_deref(),
            };
            sheet.seed(&ground, body, &mut self.scratch);
            // 표적과의 거리는 뜬 자리로 잰다 — 뛰어오를 때마다 새로 만들지 않게 높이는 버린다
            self.paths.flows[k].making = Some(sheet);
        }
        let flow = &self.paths.flows[k];
        let through = |s: &Option<Sheet>| s.as_ref().and_then(|s| s.way(at));
        through(&flow.making).or_else(|| through(&flow.ready))
    }

    /// 만들던 지도를 조금 더 퍼뜨린다.
    pub(super) fn step_paths(&mut self) {
        let now = self.time;
        self.paths.flows.retain(|f| now - f.used < UNUSED);
        let ground = Ground {
            blocks: &self.blocks,
            grid: &self.grid,
            terrain: self.place.terrain.as_deref(),
        };
        let making = self
            .paths
            .flows
            .iter()
            .filter(|f| f.making.is_some())
            .count();
        if making == 0 {
            return;
        }
        for f in &mut self.paths.flows {
            let Some(sheet) = &mut f.making else { continue };
            let mut left = (BUDGET / making).max(1);
            if sheet.spread(&ground, f.body, &mut self.scratch, &mut left) {
                f.ready = f.making.take();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Controls, State};
    use super::*;
    use crate::spec::{BlockSpec, EnemySpec, GameSpec};

    const DT: f32 = 1.0 / 60.0;

    fn block(center: [f32; 3], size: [f32; 3]) -> BlockSpec {
        BlockSpec {
            center,
            size,
            ..GameSpec::starter().blocks[0].clone()
        }
    }

    /// 바닥 위에 벽을 두고, 적 하나를 `at` 에 세운다. 다치지 않는다.
    fn arena(walls: Vec<BlockSpec>, at: [f32; 3]) -> World {
        let mut spec = GameSpec::starter();
        spec.blocks = vec![block([0.0, 0.0, -0.5], [80.0, 80.0, 1.0])];
        spec.blocks.extend(walls);
        spec.props.clear();
        spec.player.spawn = [0.0, 0.0, 0.0];
        spec.enemies = vec![EnemySpec {
            pos: at,
            damage: 0,
            speed: 4.0,
            attack_range: 6.0,
            health: 500,
            ..spec.enemies[0].clone()
        }];
        let mut w = World::from_spec(&spec, 1);
        w.enemies[0].alert = true;
        w
    }

    fn run(w: &mut World, seconds: f32) {
        for _ in 0..(seconds * 60.0) as usize {
            w.step(DT, &Controls::default());
        }
    }

    #[test]
    fn enemies_walk_around_a_long_wall() {
        // 막다른 ㄷ 자 — 곧장 가면 안쪽 구석에 갇힌다
        let walls = vec![
            block([8.0, 0.0, 2.0], [1.0, 20.0, 4.0]),
            block([12.0, 10.0, 2.0], [9.0, 1.0, 4.0]),
            block([12.0, -10.0, 2.0], [9.0, 1.0, 4.0]),
        ];
        let mut w = arena(walls, [11.0, 0.0, 0.0]);
        run(&mut w, 14.0);
        let e = &w.enemies[0];
        assert!(e.pos.distance(w.player.pos) < 6.5, "{}", e.pos);
        assert!(w.enemies[0].sees_player);
    }

    #[test]
    fn a_gap_too_narrow_for_the_body_is_not_a_way() {
        let gap = |w: f32| {
            let half = (40.0 - w) * 0.5;
            vec![
                block([8.0, (half + w) * 0.5, 2.0], [1.0, half, 4.0]),
                block([8.0, -(half + w) * 0.5, 2.0], [1.0, half, 4.0]),
            ]
        };
        let reaches = |walls, big: bool| {
            let mut w = arena(walls, [14.0, 0.0, 0.0]);
            if big {
                w.enemies[0].fit = Some(1.5);
            }
            let to = w.player.pos;
            let mut way = None;
            for _ in 0..120 {
                way = w.way_to(0, Goal::Player, to);
                w.step_paths();
            }
            way
        };
        assert!(reaches(gap(2.0), false).unwrap().x < -0.7, "곧장 틈으로");
        let around = reaches(gap(2.0), true).unwrap();
        assert!(around.y.abs() > 0.5, "큰 몸은 벽 끝으로 돌아간다 {around}");
    }

    #[test]
    fn steps_are_climbed_but_ledges_are_not() {
        // 1m 높이의 단 위에 플레이어 — 계단은 멀리 한쪽에만
        let mut walls = vec![block([0.0, 0.0, 0.5], [10.0, 10.0, 1.0])];
        for k in 0..2 {
            let k = k as f32;
            walls.push(block(
                [0.0, 5.6 + k, 0.35 - k * 0.17],
                [3.0, 1.2, 0.7 - k * 0.34],
            ));
        }
        let mut w = arena(walls, [0.0, -16.0, 0.0]);
        w.player.pos.z = 1.0;
        w.enemies[0].attack_range = 2.0;
        run(&mut w, 26.0);
        assert!(w.enemies[0].pos.z > 0.9, "{}", w.enemies[0].pos);
    }

    #[test]
    fn maps_grow_a_little_each_tick_and_are_dropped_when_unused() {
        let mut w = arena(Vec::new(), [20.0, 0.0, 0.0]);
        let to = w.player.pos;
        w.way_to(0, Goal::Player, to);
        let reached = |w: &World| {
            let f = &w.paths.flows[0];
            let s = f.making.as_ref().or(f.ready.as_ref()).unwrap();
            s.next.iter().filter(|n| **n != NONE).count()
        };
        let mut last = reached(&w);
        for _ in 0..4 {
            w.step_paths();
            let now = reached(&w);
            assert!(now > last && now - last <= BUDGET * 8);
            last = now;
        }
        w.time += UNUSED + 1.0;
        w.step_paths();
        assert!(w.paths.flows.is_empty());
        assert_eq!(w.state, State::Playing);
    }

    /// 황무지의 거점마다 적이 기지까지 가는 길이 있고, 한 tick 의 비용이 작다.
    #[test]
    #[ignore = "시간을 잰다"]
    fn path_cost_on_the_wasteland() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../projects/frontier");
        let set = crate::level::WorldSet::open(&dir).unwrap().unwrap();
        let level = set.load("wasteland", "", &GameSpec::starter()).unwrap();
        let mut w = World::from_spec(&level.spec, 1).with_place(level.place);
        let mut worst = std::time::Duration::ZERO;
        let start = std::time::Instant::now();
        let mut ticks = 0;
        w.way_to(0, Goal::Player, w.enemies[0].pos + Vec3::X * 20.0);
        while w.paths.flows[0].making.is_some() {
            let t = std::time::Instant::now();
            w.step_paths();
            worst = worst.max(t.elapsed());
            ticks += 1;
        }
        eprintln!("{ticks} tick · 합 {:?} · 최악 {worst:?}", start.elapsed());
    }
}
