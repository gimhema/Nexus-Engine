//! 맵 읽기 시험과, 샘플 「개척지」의 맵을 만드는 생성기(`create_frontier_project`).

use nexus_world::{
    BlockSpec, CheckContext, EncounterEnemy, EncounterSpec, ExitSpec, LightSpec, PropSpec,
    RegionSpec, Severity, SpawnSpec, TerrainData, TerrainLayer, WorldMapEntry,
};

use super::*;
use crate::sim::{Controls, World};

fn frontier() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../projects/frontier")
}

fn open() -> (WorldSet, GameSpec) {
    let set = WorldSet::open(&frontier()).unwrap().expect("worlds/");
    let text = std::fs::read_to_string(frontier().join("game.json")).unwrap();
    (set, GameSpec::from_json(&text).unwrap().0)
}

#[test]
fn a_project_without_worlds_has_none() {
    let dir = crate::project::sample().unwrap();
    assert!(WorldSet::open(&dir).unwrap().is_none());
}

#[test]
fn the_frontier_maps_have_no_errors() {
    let (set, _) = open();
    let maps: Vec<(String, Map)> = set
        .manifest
        .maps
        .iter()
        .map(|m| (m.id.clone(), set.read_map(&m.id).unwrap()))
        .collect();
    let ctx = CheckContext {
        map_spawns: maps
            .iter()
            .map(|(id, m)| (id.clone(), m.spawns.iter().map(|s| s.id.clone()).collect()))
            .collect(),
        ..CheckContext::default()
    };
    for (id, map) in &maps {
        for issue in map.check(&WorldCatalog::draft(), &ctx) {
            assert_ne!(issue.severity, Severity::Error, "{id}: {}", issue.message);
            println!("{id} [{:?}] {}", issue.severity, issue.message);
        }
    }
}

#[test]
fn every_enemy_stands_on_open_ground_and_the_lobby_has_none() {
    let (set, base) = open();
    let lobby = set.load("lobby", "", &base).unwrap();
    assert!(lobby.place.peaceful && lobby.spec.enemies.is_empty());
    assert_eq!(lobby.place.missions.len(), set.manifest.maps.len() - 1);

    let zone = set.load("wasteland", "", &base).unwrap();
    assert!(zone.spec.enemies.len() >= 25);
    let mut w = World::from_spec(&zone.spec, 1).with_place(zone.place.clone());
    let before: Vec<Vec3> = w.enemies.iter().map(|e| e.pos).collect();
    // 모두 깨워 1초 — 땅으로 꺼지거나 벽에 끼면 높이가 튄다
    w.player.pos = Vec3::new(0.0, 0.0, 60.0);
    for _ in 0..60 {
        w.player.pos = Vec3::new(0.0, 0.0, 60.0);
        w.step(1.0 / 60.0, &Controls::default());
    }
    for (e, b) in w.enemies.iter().zip(before) {
        assert!((e.pos.z - b.z).abs() < 3.0, "{} {b} → {}", e.name, e.pos);
        assert!(e.alive());
    }
}

/// 대기실 문 → 황무지 → 돌아오는 문까지 실제로 걸어 본다.
#[test]
fn the_gates_lead_there_and_back() {
    let (set, base) = open();
    let walk = |id: &str, spawn: &str, yaw: f32| {
        let l = set.load(id, spawn, &base).unwrap();
        let mut w = World::from_spec(&l.spec, 1).with_place(l.place);
        w.player.yaw = yaw.to_radians();
        for _ in 0..900 {
            w.step(
                1.0 / 60.0,
                &Controls {
                    walk: Vec2::X,
                    ..Controls::default()
                },
            );
            if let Some(to) = w.travel.take() {
                return Some(to);
            }
        }
        None
    };
    let (map, spawn) = walk("lobby", "from_zone", 90.0).expect("대기실 문");
    assert_eq!(map, "wasteland");
    let back = walk(&map, &spawn, -90.0).expect("돌아오는 문");
    assert_eq!(back, (String::from("lobby"), String::from("from_zone")));
}

/// 실제 맵의 벽 — 검문소 벽(3m, 갓돌)은 타고 올라서고, 폐공장 벽(8m)은 중간까지만 오른다.
#[test]
fn walls_on_the_map_can_be_climbed() {
    let (set, base) = open();
    let l = set.load("wasteland", "", &base).unwrap();
    let t = l.place.terrain.clone().unwrap();
    for (x, y, tall, stands) in [(11.0, -82.0, 3.0, true), (87.0, -46.0, 8.0, false)] {
        let mut w = World::from_spec(&l.spec, 1).with_place(l.place.clone());
        w.enemies.iter_mut().for_each(|e| e.health = 0);
        let floor = t.height_at(x, y).unwrap();
        w.player.pos = Vec3::new(x, y, floor + 0.05);
        w.player.yaw = std::f32::consts::FRAC_PI_2;
        let (mut climbed, mut top, mut stood) = (false, 0.0f32, false);
        for i in 0..150 {
            w.step(
                1.0 / 60.0,
                &Controls {
                    walk: Vec2::X,
                    // 달려가서 벽 앞에서 뛴다
                    jump: i > 20,
                    sprint: true,
                    ..Controls::default()
                },
            );
            climbed |= w.player.parkour.hold == Some(crate::sim::parkour::Hold::Climb);
            let up = w.player.pos.z - floor;
            top = top.max(up);
            stood |= w.player.on_ground && up > tall - 0.3;
        }
        println!("{x},{y}: 오른 높이 {top}");
        assert!(
            climbed && stood == stands,
            "{x},{y} {climbed} {stood} {top}"
        );
        assert!(stands || (2.0..tall - 1.0).contains(&top), "{top}");
    }
}

/// 훈련장의 한 구간을 사람처럼 지나간다 — 공중 점프·호버 없이. `kick` 은 그 y 를 지나며 벽을 찬다.
fn run_hall(
    from: [f32; 3],
    yaw: f32,
    jump_at: f32,
    kick: Option<f32>,
    ticks: usize,
) -> (World, f32) {
    let (set, mut base) = open();
    base.player.moves.air_jumps = 0;
    base.player.moves.hover_seconds = 0.0;
    let l = set.load("lobby", "training", &base).unwrap();
    let mut w = World::from_spec(&l.spec, 1).with_place(l.place);
    w.player.pos = Vec3::from(from);
    w.player.yaw = yaw.to_radians();
    let dir = Vec3::new(w.player.yaw.cos(), w.player.yaw.sin(), 0.0);
    let start = w.player.pos;
    let (mut top, mut kicked) = (0.0f32, false);
    for _ in 0..ticks {
        let gone = (w.player.pos - start).dot(dir);
        let hit = kick.is_some_and(|at| gone > at) && !kicked;
        kicked |= hit;
        w.step(
            1.0 / 60.0,
            &Controls {
                walk: Vec2::X,
                sprint: true,
                jump: gone > jump_at && !kicked,
                jump_pressed: hit,
                ..Controls::default()
            },
        );
        top = top.max(w.player.pos.z);
        if w.player.on_ground && gone > jump_at + 6.0 && w.player.pos.z > 4.4 {
            break;
        }
    }
    (w, top)
}

#[test]
fn every_part_of_the_parkour_hall_can_be_done() {
    // 뛰어넘기 — 턱 셋을 차례로 (가운데 y, 두께)
    for (y, thick) in [(-21.15, 0.3), (-25.15, 0.3), (-29.8, 1.6)] {
        let from = [-12.5, y + thick * 0.5 + 2.2, 0.0];
        let (w, top) = run_hall(from, -90.0, 0.9, None, 60);
        assert!(
            w.player.pos.y < y - thick * 0.5 && (0.5..2.4).contains(&top),
            "턱 {y}: {} {top}",
            w.player.pos
        );
    }
    // 난간 셋과 벽 오르기 — 꼭대기에 선다
    for (x, y, tall) in [(6.7, -20.0, 1.5), (11.0, -20.0, 2.0), (15.0, -20.0, 2.7)] {
        let (_, top) = run_hall([x, y, 0.0], -90.0, 1.0, None, 60);
        assert!((top - tall).abs() < 0.95 && top >= tall, "{tall}: {top}");
    }
    let (_, top) = run_hall([-13.0, -35.0, 0.0], -90.0, 2.0, None, 110);
    assert!(top >= 4.5, "벽 오르기 {top}");
    // 벽 달리기 — 서쪽 벽(남쪽으로 달리면 오른쪽)으로 12m
    let (w, _) = run_hall([-17.4, -40.0, 4.5], -91.0, 5.0, None, 170);
    assert!(
        w.player.pos.y < -58.0 && w.player.pos.z > 4.4,
        "벽 달리기 {}",
        w.player.pos
    );
    // 벽 차기 — 동쪽 벽을 달리다 차고, 맞은편 판을 달려 18m
    let (w, _) = run_hall([17.4, -65.0, 4.5], 89.0, 6.0, Some(16.0), 260);
    assert!(
        w.player.pos.y > -40.0 && w.player.pos.z > 4.4,
        "벽 차기 {}",
        w.player.pos
    );
    // 기술 없이는 안 된다 — 벽에서 먼 채로 뛰거나, 차지 않으면 바닥으로 떨어진다
    let (w, _) = run_hall([-12.0, -40.0, 4.5], -90.0, 5.0, None, 170);
    assert!(w.player.pos.z < 1.0, "그냥 뛰기 {}", w.player.pos);
    let (w, _) = run_hall([17.4, -65.0, 4.5], 89.0, 6.0, None, 260);
    assert!(w.player.pos.z < 1.0, "차지 않기 {}", w.player.pos);
}

/// 대기실에서는 총을 감추고, 훈련장에 들어가면 보인다 — 그래도 쏘지는 못한다.
#[test]
fn hands_show_only_inside_the_parkour_hall() {
    let (set, base) = open();
    let l = set.load("lobby", "from_zone", &base).unwrap();
    let mut w = World::from_spec(&l.spec, 1).with_place(l.place);
    let fire = Controls {
        fire: true,
        ..Controls::default()
    };
    let ammo = w.player.ammo[0];
    w.step(1.0 / 60.0, &fire);
    assert!(!w.hands_visible());
    // 연습 구간들과 그 사이, 고가 코스 위
    for p in [
        [0.0, -17.0, 0.0],
        [-12.0, -27.0, 0.0],
        [-12.0, -42.0, 4.5],
        [0.0, -62.0, 4.5],
        [13.0, -33.0, 6.0],
    ] {
        w.player.pos = Vec3::from(p);
        w.step(1.0 / 60.0, &fire);
        assert!(w.hands_visible(), "{p:?}");
    }
    assert_eq!(w.player.ammo[0], ammo);
    w.player.pos = Vec3::new(0.0, -8.0, 0.0);
    w.step(1.0 / 60.0, &fire);
    assert!(!w.hands_visible());
}

// ── 생성기 ──────────────────────────────────────────────

const SAND: [f32; 3] = [0.80, 0.60, 0.38];
const ROCK: [f32; 3] = [0.55, 0.36, 0.28];
const ROAD: [f32; 3] = [0.60, 0.48, 0.37];
const SCRUB: [f32; 3] = [0.62, 0.57, 0.33];
const METAL: [f32; 3] = [0.42, 0.45, 0.50];
const RUST: [f32; 3] = [0.62, 0.32, 0.20];
const CONCRETE: [f32; 3] = [0.62, 0.60, 0.56];
const DARK: [f32; 3] = [0.24, 0.26, 0.30];
const YELLOW: [f32; 3] = [0.95, 0.70, 0.15];

const HALF: f32 = 192.0;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next()
    }
}

fn smooth(a: f32, b: f32, v: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn near_path(p: Vec2, path: &[[f32; 2]]) -> f32 {
    path.windows(2)
        .map(|s| {
            let (a, b) = (Vec2::from(s[0]), Vec2::from(s[1]));
            let t = ((p - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
            p.distance(a + (b - a) * t)
        })
        .fold(f32::INFINITY, f32::min)
}

/// 거점 하나 — `(id, 이름, 가운데, 평평한 반경, 적)`.
type Site = (
    &'static str,
    &'static str,
    [f32; 2],
    f32,
    &'static [(&'static str, u32)],
);

const SITES: [Site; 6] = [
    (
        "checkpoint",
        "검문소",
        [0.0, -78.0],
        16.0,
        &[("training", 3)],
    ),
    (
        "factory",
        "폐공장",
        [98.0, -30.0],
        30.0,
        &[("trooper", 5), ("heavy", 1), ("shield", 1)],
    ),
    (
        "mine",
        "채굴장",
        [-100.0, -22.0],
        24.0,
        &[("training", 3), ("trooper", 2), ("boss_spider", 1)],
    ),
    (
        "tower",
        "통신탑",
        [-84.0, 88.0],
        20.0,
        &[("trooper", 3), ("sniper", 2)],
    ),
    (
        "camp",
        "협곡 야영지",
        [62.0, 66.0],
        18.0,
        &[("training", 2), ("trooper", 2), ("assassin", 2)],
    ),
    (
        "fortress",
        "지휘 요새",
        [0.0, 132.0],
        30.0,
        &[
            ("trooper", 4),
            ("heavy", 1),
            ("shield", 2),
            ("boss_titan", 1),
        ],
    ),
];

const START: [f32; 2] = [0.0, -152.0];

const ROADS: [&[[f32; 2]]; 5] = [
    &[START, [0.0, -78.0], [4.0, -20.0], [0.0, 40.0], [0.0, 132.0]],
    &[[0.0, -62.0], [50.0, -44.0], [98.0, -30.0]],
    &[[0.0, -62.0], [-52.0, -40.0], [-100.0, -22.0]],
    &[
        [-100.0, -22.0],
        [-110.0, 36.0],
        [-84.0, 88.0],
        [-40.0, 118.0],
        [0.0, 120.0],
    ],
    &[
        [98.0, -30.0],
        [96.0, 24.0],
        [62.0, 66.0],
        [30.0, 100.0],
        [0.0, 116.0],
    ],
];

struct Builder {
    map: Map,
    rng: Rng,
}

impl Builder {
    fn floor(&self, x: f32, y: f32) -> f32 {
        self.map.height_at(x, y).unwrap_or(0.0)
    }

    /// 바닥 `z` 위에 놓은 상자.
    fn block(&mut self, at: [f32; 3], size: [f32; 3], color: [f32; 3]) {
        let id = format!("b{}", self.map.blocks.len());
        self.map.blocks.push(BlockSpec {
            id,
            center: [at[0], at[1], at[2] + size[2] * 0.5],
            size,
            color,
            extra: Default::default(),
        });
    }

    fn prop(&mut self, model: &str, x: f32, y: f32, yaw: f32, height: f32, solid: bool) {
        let id = format!("p{}", self.map.props.len());
        let z = self.floor(x, y);
        self.map.props.push(PropSpec {
            id,
            model: model.to_owned(),
            pos: [x, y, z - 0.05],
            yaw_deg: yaw,
            height,
            solid,
            extra: Default::default(),
        });
    }

    fn light(&mut self, at: [f32; 3], color: [f32; 3], radius: f32, intensity: f32) {
        let id = format!("l{}", self.map.lights.len());
        self.map.lights.push(LightSpec {
            id,
            pos: at,
            color,
            radius,
            intensity,
            extra: Default::default(),
        });
    }

    /// 층층이 좁아지는 바위산.
    fn mesa(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let base = [(-w, -w), (w, -w), (w, w), (-w, w), (0.0, 0.0)]
            .iter()
            .map(|(dx, dy)| self.floor(x + dx * 0.5, y + dy * 0.5))
            .fold(f32::INFINITY, f32::min)
            - 1.0;
        let mut z = base;
        for (k, (scale, part)) in [(1.0, 0.45), (0.78, 0.35), (0.55, 0.2)].iter().enumerate() {
            let (sx, sy) = (
                w * scale * self.rng.range(0.85, 1.1),
                w * scale * self.rng.range(0.85, 1.1),
            );
            let (dx, dy) = (
                self.rng.range(-0.06, 0.06) * w,
                self.rng.range(-0.06, 0.06) * w,
            );
            let tone = 1.0 + 0.1 * k as f32;
            let tall = h * part + if k == 0 { 1.0 } else { 0.0 };
            self.block([x + dx, y + dy, z], [sx, sy, tall], ROCK.map(|c| c * tone));
            z += tall;
        }
    }
}

fn wasteland() -> Map {
    let layer = |name: &str, color, auto_slope| TerrainLayer {
        name: name.to_owned(),
        color,
        auto_slope,
        extra: Default::default(),
    };
    let tspec = TerrainSpec {
        cell: 2.0,
        min_height: -10.0,
        max_height: 70.0,
        layers: vec![
            layer("모래", SAND, false),
            layer("바위", ROCK, true),
            layer("길", ROAD, false),
            layer("마른 풀", SCRUB, false),
        ],
        auto_slope_deg: 30.0,
        ..TerrainSpec::default()
    };
    let size = [HALF * 2.0; 2];
    let mut t = TerrainData::hilly(size, &tspec, 20_261_225, 8.0, 22.0);
    let raw = t.clone();
    let level = |c: [f32; 2]| raw.height_at(c[0], c[1]).unwrap().clamp(3.0, 14.0);
    let pads: Vec<([f32; 2], f32, f32)> = SITES
        .iter()
        .map(|s| (s.2, s.3, level(s.2)))
        .chain([(START, 14.0, level(START))])
        .collect();
    let road = |p: Vec2| {
        ROADS
            .iter()
            .map(|r| near_path(p, r))
            .fold(f32::INFINITY, f32::min)
    };
    for gy in 0..t.rows {
        for gx in 0..t.cols {
            let (x, y) = t.vertex_xy(gx, gy);
            let p = Vec2::new(x, y);
            let r = road(p);
            // 길은 둘레를 고르게 펴 완만하게 — 넓게 평균 낸 높이로
            let mut h = raw.vertex_height(gx, gy);
            if r < 16.0 {
                let mut sum = 0.0;
                let mut n = 0.0;
                for (dx, dy) in [
                    (0.0, 0.0),
                    (12.0, 0.0),
                    (-12.0, 0.0),
                    (0.0, 12.0),
                    (0.0, -12.0),
                    (20.0, 20.0),
                    (-20.0, 20.0),
                    (20.0, -20.0),
                    (-20.0, -20.0),
                ] {
                    if let Some(v) = raw.height_at(x + dx, y + dy) {
                        sum += v;
                        n += 1.0;
                    }
                }
                h += (sum / n - h) * (1.0 - smooth(4.0, 16.0, r));
            }
            for (c, radius, z) in &pads {
                let k = 1.0 - smooth(*radius, radius + 22.0, p.distance(Vec2::from(*c)));
                h += (z - h) * k;
            }
            // 둘레 산맥
            let edge = x.abs().max(y.abs());
            let rim = smooth(168.0, 190.0, edge);
            h += rim * (40.0 + 8.0 * (x * 0.07).sin() + 8.0 * (y * 0.09).cos());
            t.set_vertex_height(gx, gy, h);

            let on_road = 1.0 - smooth(2.5, 5.5, r);
            let pad = pads
                .iter()
                .map(|(c, radius, _)| {
                    1.0 - smooth(radius - 4.0, radius + 4.0, p.distance(Vec2::from(*c)))
                })
                .fold(0.0, f32::max)
                * 0.6;
            let worn = on_road.max(pad);
            let grass = smooth(0.35, 0.8, ((x * 0.045).sin() * (y * 0.038).cos()).abs()) * 0.8;
            let i = t.vertex_index(gx, gy);
            let a = (worn * 255.0) as u8;
            let b = ((255 - a) as f32 * grass) as u8;
            t.layers[i] = [255 - a - b, 0, a, b];
        }
    }
    t.apply_auto_slope(&tspec);

    let mut map = Map::new_zone("붉은 황무지", size, tspec);
    map.terrain_data = Some(t);
    map.spawns.clear();
    let mut env: nexus_world::Environment = map.environment.clone();
    env.sky_color = [0.36, 0.60, 0.88];
    env.ambient = [0.62, 0.62, 0.70];
    env.sun.elevation_deg = 38.0;
    env.sun.azimuth_deg = 235.0;
    env.sun.color = [1.0, 0.90, 0.72];
    env.sun.intensity = 1.25;
    env.fog.color = [0.86, 0.74, 0.62];
    env.fog.start = 90.0;
    env.fog.end = 420.0;
    env.style = nexus_world::StyleSpec::comic();
    map.environment = env;

    let mut b = Builder { map, rng: Rng(77) };

    // 시작 — 착륙장과 돌아가는 문
    let z = b.floor(START[0], START[1]);
    b.block([0.0, -152.0, z - 0.3], [14.0, 12.0, 0.42], METAL);
    b.block([-6.4, -152.0, z], [0.4, 12.0, 0.5], YELLOW);
    b.block([6.4, -152.0, z], [0.4, 12.0, 0.5], YELLOW);
    for x in [-3.6, 3.6] {
        b.block([x, -160.0, z - 0.3], [1.0, 1.4, 5.4], DARK);
    }
    b.block([0.0, -160.0, z + 4.6], [8.2, 1.4, 0.9], DARK);
    b.block([0.0, -161.0, z - 0.3], [7.0, 0.4, 5.0], [0.12, 0.2, 0.28]);
    b.light([0.0, -157.0, z + 3.5], [0.4, 0.85, 1.0], 14.0, 1.6);
    b.map.spawns.push(SpawnSpec {
        id: String::from("gate"),
        pos: [0.0, -151.0, z + 0.15],
        yaw_deg: 90.0,
        extra: Default::default(),
    });
    b.map.exits.push(ExitSpec {
        id: String::from("to_lobby"),
        pos: [0.0, -159.9, z + 2.2],
        size: [5.6, 1.2, 4.4],
        map: String::from("lobby"),
        spawn: String::from("from_zone"),
        extra: Default::default(),
    });

    let site = |id: &str| SITES.iter().find(|s| s.0 == id).unwrap().2;

    // 검문소 — 길을 반쯤 막은 방벽과 망루
    let [cx, cy] = site("checkpoint");
    let z = b.floor(cx, cy);
    for x in [-11.0, 11.0] {
        b.block([cx + x, cy, z - 0.5], [12.0, 1.0, 3.5], CONCRETE);
        b.block([cx + x, cy - 0.6, z + 2.6], [12.0, 0.3, 0.4], YELLOW);
    }
    for (x, y) in [(-3.0, -9.0), (3.5, -13.0), (-2.0, 8.0), (4.0, 10.0)] {
        b.block([cx + x, cy + y, z - 0.2], [3.2, 0.9, 1.3], CONCRETE);
    }
    b.block([cx + 12.0, cy + 6.0, z - 0.3], [4.0, 4.0, 5.3], METAL);
    b.block([cx + 12.0, cy + 6.0, z + 5.0], [5.4, 5.4, 0.4], DARK);
    for (x, y) in [(-2.4, -2.4), (2.4, -2.4), (-2.4, 2.4), (2.4, 2.4)] {
        b.block(
            [cx + 12.0 + x, cy + 6.0 + y, z + 5.4],
            [0.3, 0.3, 2.4],
            DARK,
        );
    }
    b.block([cx + 12.0, cy + 6.0, z + 7.8], [6.0, 6.0, 0.3], RUST);

    // 폐공장 — 지붕 일부가 뚫린 공장동, 굴뚝, 컨테이너
    let [fx, fy] = site("factory");
    let z = b.floor(fx, fy);
    b.block([fx, fy, z - 0.4], [34.0, 24.0, 0.5], CONCRETE);
    for (x, w) in [(-11.0, 12.0), (10.5, 13.0)] {
        b.block([fx + x, fy - 12.0, z], [w, 0.8, 8.0], RUST);
    }
    b.block([fx - 0.5, fy - 12.0, z + 4.6], [9.0, 0.8, 3.4], RUST);
    b.block([fx, fy + 12.0, z], [34.0, 0.8, 8.0], RUST);
    for (y, w) in [(-8.0, 8.0), (7.5, 9.0)] {
        b.block([fx - 17.0, fy + y, z], [0.8, w, 8.0], RUST);
    }
    b.block([fx - 17.0, fy - 0.5, z + 4.2], [0.8, 7.0, 3.8], RUST);
    b.block([fx + 17.0, fy, z], [0.8, 24.8, 8.0], RUST);
    for x in [-14.5, -7.0, 13.0] {
        b.block([fx + x, fy, z + 8.0], [6.6, 25.6, 0.4], DARK);
    }
    for (x, y) in [
        (-8.0, -5.0),
        (0.0, -5.0),
        (8.0, -5.0),
        (-8.0, 5.0),
        (0.0, 5.0),
        (8.0, 5.0),
    ] {
        b.block([fx + x, fy + y, z], [0.9, 0.9, 8.0], METAL);
    }
    // 안쪽 난간 층과 계단 (한 단 0.4m)
    b.block([fx, fy + 9.4, z + 3.6], [32.0, 4.4, 0.4], METAL);
    for k in 0..10 {
        let h = 0.4 * (k + 1) as f32;
        b.block(
            [fx + 15.0, fy - 1.6 + 0.9 * k as f32, z],
            [2.6, 0.9, h],
            METAL,
        );
    }
    for (x, y, h) in [
        (-3.0, 0.0, 1.6),
        (4.0, -1.5, 1.2),
        (-11.0, 3.0, 2.0),
        (9.0, 1.5, 1.4),
    ] {
        b.block([fx + x, fy + y, z], [3.0, 2.0, h], YELLOW);
    }
    b.block([fx + 22.0, fy + 8.0, z - 0.5], [4.0, 4.0, 24.0], CONCRETE);
    b.block([fx + 22.0, fy + 8.0, z + 23.0], [4.8, 4.8, 1.2], RUST);
    for (i, (x, y, long)) in [
        (-24.0, -16.0, true),
        (-26.0, 10.0, false),
        (6.0, -20.0, true),
        (12.0, -20.5, true),
    ]
    .into_iter()
    .enumerate()
    {
        let size = if long {
            [6.0, 2.5, 2.6]
        } else {
            [2.5, 6.0, 2.6]
        };
        let color = [RUST, [0.2, 0.42, 0.55], YELLOW, [0.3, 0.46, 0.3]][i];
        b.block([fx + x, fy + y, z - 0.1], size, color);
    }
    b.light([fx - 6.0, fy + 1.0, z + 5.5], [1.0, 0.66, 0.35], 16.0, 1.8);
    b.light([fx + 9.0, fy - 2.0, z + 5.5], [1.0, 0.66, 0.35], 16.0, 1.8);
    b.prop("prop_lobby_foundry", fx - 13.0, fy - 8.5, 0.0, 0.0, true);
    for (x, y) in [(-22.0, -4.0), (3.0, 7.0), (-6.0, -16.0)] {
        b.prop("dungeon_barrel_crates", fx + x, fy + y, 40.0 * x, 0.0, true);
    }

    // 채굴장 — 결정과 발판
    let [mx, my] = site("mine");
    let z = b.floor(mx, my);
    for (i, (x, y)) in [
        (-9.0, 4.0),
        (-4.0, 11.0),
        (7.0, 9.0),
        (12.0, -3.0),
        (-13.0, -6.0),
        (2.0, -12.0),
        (-6.0, -10.0),
    ]
    .into_iter()
    .enumerate()
    {
        let tall = 2.4 + (i % 3) as f32 * 0.9;
        b.prop(
            "cave_crystal_cluster",
            mx + x,
            my + y,
            51.0 * i as f32,
            tall,
            true,
        );
        if i % 2 == 0 {
            b.light([mx + x, my + y, z + 1.6], [0.35, 0.8, 1.0], 9.0, 1.3);
        }
    }
    for (x, h) in [(-3.0, 3.2), (3.0, 6.0)] {
        b.block([mx + x, my, z + h], [6.4, 6.4, 0.3], METAL);
        for (dx, dy) in [(-2.9, -2.9), (2.9, -2.9), (-2.9, 2.9), (2.9, 2.9)] {
            b.block([mx + x + dx, my + dy, z - 0.3], [0.35, 0.35, h + 0.3], DARK);
        }
    }
    b.block([mx + 5.6, my + 5.0, z + 6.0], [1.0, 1.0, 5.0], YELLOW);
    b.block([mx + 1.0, my + 5.0, z + 10.6], [11.0, 0.8, 0.8], YELLOW);
    b.prop("prop_lobby_crate", mx + 6.0, my - 6.5, 20.0, 1.1, true);
    b.prop("dungeon_barrel_crates", mx - 8.0, my - 2.0, 75.0, 0.0, true);

    // 통신탑 — 멀리서도 보이는 표지
    let [tx, ty] = site("tower");
    let z = b.floor(tx, ty);
    b.block([tx, ty, z - 0.5], [9.0, 9.0, 1.3], CONCRETE);
    for (dx, dy) in [(-2.0, -2.0), (2.0, -2.0), (-2.0, 2.0), (2.0, 2.0)] {
        b.block([tx + dx, ty + dy, z + 0.8], [0.5, 0.5, 26.0], DARK);
    }
    for k in 0..5 {
        let h = z + 5.0 + 5.0 * k as f32;
        b.block([tx, ty, h], [5.0, 5.0, 0.35], RUST);
    }
    b.block([tx, ty, z + 26.8], [0.5, 0.5, 9.0], YELLOW);
    b.block([tx + 3.4, ty, z + 21.0], [0.5, 4.0, 3.6], CONCRETE);
    b.block([tx + 11.0, ty - 8.0, z - 0.2], [6.0, 4.6, 3.2], METAL);
    b.block([tx + 11.0, ty - 8.0, z + 3.0], [6.6, 5.2, 0.3], RUST);
    for (x, y) in [(-9.0, -7.0), (-8.0, 8.0), (6.0, 9.0)] {
        b.block([tx + x, ty + y, z - 0.2], [3.4, 0.9, 1.4], CONCRETE);
    }
    b.light([tx, ty, z + 3.6], [1.0, 0.3, 0.22], 14.0, 1.6);
    b.prop("prop_lobby_terminal", tx + 7.2, ty - 8.0, 180.0, 0.0, true);

    // 협곡 야영지
    let [ax, ay] = site("camp");
    let z = b.floor(ax, ay);
    for (x, y, c) in [
        (-8.0, 5.0, [0.36, 0.44, 0.32]),
        (7.0, 7.0, [0.5, 0.36, 0.26]),
        (9.0, -5.0, [0.36, 0.44, 0.32]),
    ] {
        b.block([ax + x, ay + y, z - 0.2], [5.0, 4.0, 1.6], c);
        b.block(
            [ax + x, ay + y, z + 1.4],
            [5.0, 2.6, 0.7],
            c.map(|v| v * 1.1),
        );
        b.block(
            [ax + x, ay + y, z + 2.1],
            [5.0, 1.2, 0.5],
            c.map(|v| v * 1.2),
        );
    }
    b.prop("dungeon_brazier", ax, ay, 0.0, 0.0, true);
    b.light([ax, ay, z + 2.0], [1.0, 0.6, 0.25], 13.0, 1.8);
    for (x, y) in [(-4.0, -4.0), (3.0, 4.5), (-9.0, -2.0)] {
        b.prop("dungeon_barrel_crates", ax + x, ay + y, 33.0 * y, 0.0, true);
    }
    for k in 0..4 {
        b.prop(
            "village_wood_fence",
            ax - 9.0 + 2.3 * k as f32,
            ay - 11.0,
            0.0,
            0.0,
            true,
        );
    }

    // 지휘 요새 — 성벽, 문, 안쪽 본진
    let [kx, ky] = site("fortress");
    let z = b.floor(kx, ky);
    for x in [-14.0, 14.0] {
        b.block([kx + x, ky - 20.0, z - 0.8], [20.0, 1.6, 6.8], CONCRETE);
        b.block([kx + x, ky - 20.0, z + 6.0], [20.0, 2.0, 0.4], DARK);
    }
    b.block([kx, ky - 20.0, z + 4.6], [8.4, 1.6, 1.4], RUST);
    for x in [-24.0, 24.0] {
        b.block([kx + x, ky, z - 0.8], [1.6, 41.6, 6.8], CONCRETE);
        b.block([kx + x, ky - 20.0, z - 0.8], [5.0, 5.0, 10.0], METAL);
        b.block([kx + x, ky - 20.0, z + 9.2], [6.0, 6.0, 0.5], DARK);
    }
    b.block([kx, ky + 20.0, z - 0.8], [49.6, 1.6, 6.8], CONCRETE);
    b.block([kx, ky + 12.0, z - 0.4], [24.0, 12.0, 2.4], METAL);
    for k in 0..5 {
        b.block(
            [kx, ky + 3.9 + 0.9 * k as f32, z],
            [8.0, 0.9, 0.4 * (k + 1) as f32],
            CONCRETE,
        );
    }
    b.block([kx, ky + 15.5, z + 2.0], [13.0, 4.6, 5.0], DARK);
    b.block([kx, ky + 13.0, z + 5.6], [10.0, 0.4, 0.8], [0.95, 0.3, 0.2]);
    b.block([kx, ky + 15.5, z + 7.0], [14.4, 6.0, 0.5], RUST);
    for (x, y) in [
        (-12.0, -8.0),
        (12.0, -8.0),
        (-6.0, -13.0),
        (7.0, -2.0),
        (-15.0, 3.0),
        (16.0, 4.0),
    ] {
        b.block([kx + x, ky + y, z - 0.2], [3.6, 1.2, 1.5], CONCRETE);
    }
    b.light([kx, ky - 17.0, z + 4.0], [1.0, 0.7, 0.4], 14.0, 1.6);
    b.light([kx, ky + 9.0, z + 5.0], [1.0, 0.35, 0.25], 18.0, 1.8);
    for x in [-9.0, 9.0] {
        b.prop("dungeon_brazier", kx + x, ky + 2.0, 0.0, 0.0, true);
    }
    b.prop("prop_lobby_arsenal", kx - 18.0, ky + 14.0, 0.0, 0.0, true);

    // 바위산 — 길과 거점 사이의 표지이자 그래플 발판
    for (x, y, w, h) in [
        (48.0, -100.0, 26.0, 22.0),
        (-46.0, -108.0, 22.0, 17.0),
        (-128.0, -88.0, 30.0, 26.0),
        (132.0, -100.0, 28.0, 24.0),
        (40.0, 6.0, 20.0, 15.0),
        (-46.0, 14.0, 24.0, 19.0),
        (-142.0, 50.0, 26.0, 24.0),
        (134.0, 60.0, 30.0, 27.0),
        (-34.0, 62.0, 15.0, 11.0),
        (96.0, 122.0, 28.0, 22.0),
        (-88.0, 142.0, 24.0, 18.0),
        (140.0, 12.0, 18.0, 14.0),
    ] {
        b.mesa(x, y, w, h);
    }

    // 길가 등
    for (x, y) in [
        (6.0, -120.0),
        (-6.0, -48.0),
        (10.0, 6.0),
        (-6.0, 74.0),
        (52.0, -36.0),
        (-54.0, -32.0),
    ] {
        b.prop("village_lamp_post", x, y, 0.0, 0.0, true);
    }

    // 바위·죽은 나무 흩뿌리기
    let clear = |b: &Builder, p: Vec2, gap: f32| {
        road(p) > 7.0
            && SITES
                .iter()
                .all(|s| p.distance(Vec2::from(s.2)) > s.3 + 2.0)
            && p.distance(Vec2::from(START)) > 16.0
            && b.map.blocks.iter().all(|k| {
                (p.x - k.center[0]).abs() > k.size[0] * 0.5 + 1.5
                    || (p.y - k.center[1]).abs() > k.size[1] * 0.5 + 1.5
            })
            && b.map
                .props
                .iter()
                .all(|q| p.distance(Vec2::new(q.pos[0], q.pos[1])) > gap)
            && b.map.normal_at(p.x, p.y).is_some_and(|n| n.z > 0.86)
    };
    for (model, count, gap, lo, hi) in [
        ("village_rock_cluster", 62, 9.0, 1.2, 3.4),
        ("cave_stalagmite", 26, 7.0, 1.6, 4.2),
        ("village_pine_tree", 12, 12.0, 4.5, 6.5),
    ] {
        let (mut placed, mut tries) = (0, 0);
        while placed < count && tries < 4000 {
            tries += 1;
            let p = Vec2::new(b.rng.range(-164.0, 164.0), b.rng.range(-164.0, 164.0));
            if !clear(&b, p, gap) {
                continue;
            }
            let (yaw, tall) = (b.rng.range(0.0, 360.0), b.rng.range(lo, hi));
            b.prop(
                model,
                p.x,
                p.y,
                yaw.round(),
                (tall * 10.0).round() / 10.0,
                true,
            );
            placed += 1;
        }
    }

    for (id, name, c, radius, enemies) in SITES {
        let z = b.floor(c[0], c[1]);
        b.map.encounters.push(EncounterSpec {
            id: format!("camp_{id}"),
            pos: [c[0], c[1], z],
            radius: radius * 0.75,
            respawn_seconds: 240.0,
            enemies: enemies
                .iter()
                .map(|(kind, count)| EncounterEnemy {
                    kind: (*kind).to_owned(),
                    count: *count,
                    extra: Default::default(),
                })
                .collect(),
            extra: Default::default(),
        });
        b.map.regions.push(RegionSpec {
            id: format!("region_{id}"),
            name: name.to_owned(),
            center: [c[0], c[1], z + 15.0],
            size: [radius * 2.2, radius * 2.2, 50.0],
            extra: Default::default(),
        });
    }
    b.map
}

/// 대기실 남쪽에 붙인 파쿠르 훈련장 — 동작별 연습 자리와, 모두 잇는 높이 4.5m 의 한 바퀴 코스.
///
/// 떨어져도 바닥(z = 0)이라 바로 다시 할 수 있다. 바깥벽 16m 는 가장 높은 발판(6m)에서도 넘지 못한다.
fn add_parkour_hall(map: &mut Map) {
    assert!(map.blocks.iter().all(|b| b.id != "hall_floor"), "이미 있음");
    const WALL: [f32; 3] = [0.40, 0.45, 0.53];
    const FLOOR: [f32; 3] = [0.24, 0.27, 0.32];
    const DECK: [f32; 3] = [0.34, 0.39, 0.46];
    const VAULT: [f32; 3] = [0.95, 0.70, 0.15];
    const MANTLE: [f32; 3] = [0.85, 0.48, 0.18];
    const CLIMB: [f32; 3] = [0.22, 0.68, 0.80];
    const RUN: [f32; 3] = [0.30, 0.68, 0.42];
    const TOP: f32 = 16.0;

    map.size = [60.0, 164.0];
    let mut put = |id: &str, lo: [f32; 3], hi: [f32; 3], color: [f32; 3]| {
        let of = |k: fn(f32, f32) -> f32| [k(lo[0], hi[0]), k(lo[1], hi[1]), k(lo[2], hi[2])];
        map.blocks.push(BlockSpec {
            id: id.to_owned(),
            center: of(|a, b| (a + b) * 0.5),
            size: of(|a, b| b - a),
            color,
            extra: Default::default(),
        });
    };
    // 입구 — 대기실 남쪽 벽에 낸 문
    put("hall_door_w", [-19.0, -15.0, 0.0], [-3.0, -14.0, TOP], WALL);
    put("hall_door_e", [3.0, -15.0, 0.0], [19.0, -14.0, TOP], WALL);
    put("hall_door_top", [-3.0, -15.0, 4.6], [3.0, -14.0, TOP], WALL);
    put(
        "hall_frame_w",
        [-3.6, -15.3, 0.0],
        [-3.0, -13.8, 5.2],
        MANTLE,
    );
    put("hall_frame_e", [3.0, -15.3, 0.0], [3.6, -13.8, 5.2], MANTLE);
    put(
        "hall_frame_top",
        [-3.0, -15.3, 4.6],
        [3.0, -13.8, 5.2],
        MANTLE,
    );

    put(
        "hall_floor",
        [-18.0, -79.0, -1.0],
        [18.0, -14.0, 0.0],
        FLOOR,
    );
    put("hall_strip", [-1.5, -56.0, 0.0], [1.5, -16.0, 0.04], CLIMB);
    put("hall_wall_s", [-19.0, -80.0, 0.0], [19.0, -79.0, TOP], WALL);
    // 초록 벽 = 달리는 벽
    put(
        "hall_wall_w1",
        [-19.0, -46.0, 0.0],
        [-18.0, -15.0, TOP],
        WALL,
    );
    put(
        "hall_wall_w_run",
        [-19.0, -58.0, 0.0],
        [-18.0, -46.0, TOP],
        RUN,
    );
    put(
        "hall_wall_w2",
        [-19.0, -79.0, 0.0],
        [-18.0, -58.0, TOP],
        WALL,
    );
    put("hall_wall_e1", [18.0, -40.0, 0.0], [19.0, -15.0, TOP], WALL);
    put(
        "hall_wall_e_run",
        [18.0, -58.0, 0.0],
        [19.0, -40.0, TOP],
        RUN,
    );
    put("hall_wall_e2", [18.0, -79.0, 0.0], [19.0, -58.0, TOP], WALL);

    // ① 뛰어넘기 — 0.6 · 0.9 · 1.1m
    put("vault_06", [-17.0, -21.3, 0.0], [-8.0, -21.0, 0.6], VAULT);
    put("vault_09", [-17.0, -25.3, 0.0], [-8.0, -25.0, 0.9], VAULT);
    put("vault_11", [-17.0, -30.6, 0.0], [-8.0, -29.0, 1.05], VAULT);
    // ② 난간 오르기 — 1.5 · 2.0 · 2.7m
    put("mantle_15", [5.0, -27.0, 0.0], [8.5, -23.0, 1.5], MANTLE);
    put("mantle_20", [9.2, -27.0, 0.0], [12.7, -23.0, 2.0], MANTLE);
    put("mantle_27", [13.4, -27.0, 0.0], [16.9, -23.0, 2.7], MANTLE);
    // ③ 벽 오르기 — 4.5m, 옆은 쉬운 길(3.2m → 4.5m)
    put("climb_45", [-18.0, -46.0, 0.0], [-9.0, -39.0, 4.5], CLIMB);
    put("climb_32", [-9.0, -46.0, 0.0], [-5.0, -39.0, 3.2], DECK);

    // ④ 벽 달리기 — 12m 틈을 서쪽 초록 벽으로
    put("deck_sw", [-18.0, -66.0, 3.9], [-9.0, -58.0, 4.5], DECK);
    put(
        "deck_sw_leg",
        [-14.5, -63.0, 0.0],
        [-12.5, -61.0, 3.9],
        WALL,
    );
    // 다리 — 뛰어넘기 둘
    put("bridge", [-9.0, -65.0, 3.9], [9.0, -60.0, 4.5], DECK);
    put(
        "bridge_rail_1",
        [-4.0, -65.0, 4.5],
        [-3.7, -60.0, 5.4],
        VAULT,
    );
    put("bridge_rail_2", [3.0, -65.0, 4.5], [4.2, -60.0, 5.5], VAULT);
    put("deck_se", [9.0, -66.0, 3.9], [18.0, -58.0, 4.5], DECK);
    put("deck_se_leg", [12.5, -63.0, 0.0], [14.5, -61.0, 3.9], WALL);
    // ⑤ 벽 차기 — 동쪽 벽을 달리다 차고 맞은편 판으로, 18m 틈
    put("kick_panel", [14.0, -53.0, 2.5], [14.5, -39.0, 10.5], RUN);
    put(
        "kick_panel_leg",
        [13.6, -47.0, 0.0],
        [14.0, -45.0, 10.0],
        WALL,
    );
    put("deck_ne", [9.0, -40.0, 3.9], [18.0, -35.0, 4.5], DECK);
    put("deck_ne_leg", [12.5, -38.5, 0.0], [14.5, -36.5, 3.9], WALL);
    // 도착 — 1.5m 더 올라선다
    put("goal", [9.0, -35.0, 0.0], [18.0, -31.0, 6.0], MANTLE);
    put("goal_mark", [16.6, -34.2, 6.0], [17.4, -33.4, 8.4], VAULT);

    map.blocks.retain(|b| b.id != "wall_south");

    for (id, pos, color, radius) in [
        ("hall_l1", [-12.0, -25.0, 6.5], [1.0, 0.85, 0.6], 17.0),
        ("hall_l2", [11.0, -21.0, 6.5], [1.0, 0.85, 0.6], 17.0),
        ("hall_l3", [-12.0, -37.0, 8.0], [0.6, 0.9, 1.0], 16.0),
        ("hall_l4", [-12.0, -53.0, 9.0], [0.7, 1.0, 0.8], 17.0),
        ("hall_l5", [0.0, -69.0, 9.0], [0.9, 0.95, 1.0], 20.0),
        ("hall_l6", [10.0, -50.0, 9.0], [0.7, 1.0, 0.8], 17.0),
        ("hall_l7", [13.0, -34.0, 10.0], [1.0, 0.7, 0.35], 15.0),
        ("hall_l8", [0.0, -34.0, 9.0], [0.9, 0.95, 1.0], 18.0),
    ] {
        map.lights.push(LightSpec {
            id: id.to_owned(),
            pos,
            color,
            radius,
            intensity: 1.6,
            extra: Default::default(),
        });
    }
    // 들어서면 기록 창에 이름이 뜬다 — 좁은 자리부터 (먼저 맞는 것을 쓴다)
    for (id, name, lo, hi) in [
        (
            "hall_r1",
            "① 뛰어넘기",
            [-18.0, -33.0, -1.0],
            [-6.0, -18.0, 4.0],
        ),
        (
            "hall_r2",
            "② 난간 오르기",
            [4.0, -29.0, -1.0],
            [18.0, -18.0, 6.0],
        ),
        (
            "hall_r3",
            "③ 벽 오르기",
            [-18.0, -46.0, -1.0],
            [-4.0, -35.0, 9.0],
        ),
        (
            "hall_r4",
            "④ 벽 달리기",
            [-18.0, -66.0, 3.0],
            [-9.0, -46.0, 9.0],
        ),
        (
            "hall_r5",
            "⑤ 벽 차기",
            [9.0, -66.0, 3.0],
            [18.0, -40.0, 9.0],
        ),
        (
            "hall_r6",
            "코스 완주",
            [9.0, -35.0, 5.8],
            [18.0, -31.0, 9.0],
        ),
        (
            "hall_r0",
            "파쿠르 훈련장",
            [-18.0, -79.0, -1.0],
            [18.0, -15.0, 12.0],
        ),
    ] {
        map.regions.push(RegionSpec {
            id: id.to_owned(),
            name: name.to_owned(),
            center: std::array::from_fn(|i| (lo[i] + hi[i]) * 0.5),
            size: std::array::from_fn(|i| hi[i] - lo[i]),
            // 대기실이지만 여기서는 손 동작을 본다
            extra: [(String::from("show_hands"), true.into())]
                .into_iter()
                .collect(),
        });
    }
    map.spawns.push(SpawnSpec {
        id: String::from("training"),
        pos: [0.0, -17.5, 0.05],
        yaw_deg: -90.0,
        extra: Default::default(),
    });
}

/// 재질에 맞는 표면 텍스처를 입힌다 — 블록은 색으로 재질을 가늠하고(이미 적힌 것은 둔다), 얇은 띠는 단색으로 남긴다.
fn dress(map: &mut Map) {
    const BY_COLOR: [([f32; 3], &str); 23] = [
        // 대기실
        ([0.24, 0.27, 0.32], "tile"),
        ([0.34, 0.39, 0.46], "tread"),
        ([0.46, 0.5, 0.56], "metal"),
        ([0.28, 0.31, 0.36], "metal"),
        ([0.36, 0.4, 0.46], "metal"),
        ([0.2, 0.24, 0.3], "metal"),
        ([0.4, 0.45, 0.53], "concrete"),
        ([0.3, 0.68, 0.42], "brick"),
        ([0.95, 0.7, 0.15], "hazard"),
        ([0.85, 0.48, 0.18], "metal"),
        ([0.22, 0.68, 0.8], "brick"),
        ([0.3, 0.6, 0.85], "brick"),
        // 황무지
        ([0.42, 0.45, 0.5], "concrete"),
        ([0.24, 0.26, 0.3], "metal"),
        ([0.62, 0.6, 0.56], "concrete"),
        ([0.62, 0.32, 0.2], "brick"),
        ([0.2, 0.42, 0.55], "metal"),
        ([0.3, 0.46, 0.3], "metal"),
        ([0.36, 0.44, 0.32], "rock"),
        ([0.5, 0.36, 0.26], "rock"),
        ([0.55, 0.36, 0.28], "rock"),
        ([0.605, 0.396, 0.308], "rock"),
        ([0.66, 0.432, 0.336], "rock"),
    ];
    for b in &mut map.blocks {
        let thin = b.size.iter().any(|s| *s < 0.25);
        let same = |c: &[f32; 3]| c.iter().zip(b.color).all(|(a, b)| (a - b).abs() < 0.012);
        if let Some((_, name)) = BY_COLOR.iter().find(|(c, _)| same(c))
            && !thin
        {
            b.extra
                .entry(String::from("texture"))
                .or_insert_with(|| (*name).into());
        }
    }
    for l in map.terrain.iter_mut().flat_map(|t| &mut t.layers) {
        let name = match l.name.as_str() {
            "모래" => "sand",
            "바위" => "rock",
            "길" => "dirt",
            "마른 풀" => "grass",
            _ => continue,
        };
        l.extra
            .entry(String::from("texture"))
            .or_insert_with(|| name.into());
    }
}

/// 이미 있는 두 맵에 텍스처를 입힌다 (블록·지형 겹의 `texture` 만 더한다).
#[test]
#[ignore = "projects/frontier 의 맵에 텍스처를 입힐 때만"]
fn dress_frontier_maps() {
    for id in ["lobby", "wasteland"] {
        let path = frontier().join(WORLDS_DIR).join(id).join(MAP_FILE);
        let text = read(&path).unwrap();
        let part = |name: &str| std::fs::read(path.with_file_name(name)).ok();
        let (height, layers) = (part("height.png"), part("layers.png"));
        let mut map = Map::from_parts(&text, height.as_deref(), layers.as_deref()).unwrap();
        dress(&mut map);
        std::fs::write(&path, map.to_parts().unwrap().json).unwrap();
    }
}

/// 샘플 맵의 텍스처 이름은 모두 있는 것이고, 지형은 겹마다 다른 그림으로 나뉜다.
#[test]
fn the_frontier_maps_use_real_textures() {
    let (set, base) = open();
    for id in ["lobby", "wasteland"] {
        let level = set.load(id, "", &base).unwrap();
        let names: std::collections::BTreeSet<&str> = level
            .spec
            .blocks
            .iter()
            .map(|b| b.texture.as_str())
            .filter(|n| !n.is_empty())
            .collect();
        assert!(names.len() >= 3, "{id} {names:?}");
        for n in names {
            assert!(crate::surface::load(&frontier(), n).is_ok(), "{id} {n}");
        }
    }
}

/// 이미 있는 대기실에 훈련장을 붙인다 (다시 돌리면 거절).
#[test]
#[ignore = "대기실에 훈련장을 새로 붙일 때만"]
fn extend_lobby_with_parkour_hall() {
    let path = frontier().join("worlds/lobby").join(MAP_FILE);
    let mut map = Map::from_parts(&read(&path).unwrap(), None, None).unwrap();
    add_parkour_hall(&mut map);
    std::fs::write(&path, map.to_parts().unwrap().json).unwrap();
}

/// 샘플 「개척지」를 만든다 — 이미 있으면 거절한다(고친 맵을 덮지 않게).
/// 맵만 다시 만들려면 `projects/frontier/worlds/wasteland` 를 지우고 돌린다.
#[test]
#[ignore = "projects/frontier 를 새로 쓸 때만"]
fn create_frontier_project() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    if !crate::project::is_project(&frontier()) {
        crate::project::create(&root.join("projects"), "frontier", "샘플 — 개척지 (월드맵)")
            .unwrap();
    }
    let worlds = frontier().join(WORLDS_DIR);
    let zone = worlds.join("wasteland");
    assert!(!zone.exists(), "이미 있음 — {}", zone.display());

    let lobby = root.join("world_samples/worlds/lobby");
    if !worlds.join("lobby").exists() {
        let mut map = Map::from_parts(&read(&lobby.join(MAP_FILE)).unwrap(), None, None).unwrap();
        map.exits.push(ExitSpec {
            id: String::from("to_wasteland"),
            pos: [0.0, 13.3, 2.4],
            size: [7.6, 1.0, 4.8],
            map: String::from("wasteland"),
            spawn: String::from("gate"),
            extra: Default::default(),
        });
        add_parkour_hall(&mut map);
        dress(&mut map);
        std::fs::create_dir_all(worlds.join("lobby")).unwrap();
        std::fs::write(
            worlds.join("lobby").join(MAP_FILE),
            map.to_parts().unwrap().json,
        )
        .unwrap();
        std::fs::copy(lobby.join("editor.json"), worlds.join("lobby/editor.json")).unwrap();
    }

    let mut map = wasteland();
    dress(&mut map);
    let parts = map.to_parts().unwrap();
    std::fs::create_dir_all(&zone).unwrap();
    std::fs::write(zone.join(MAP_FILE), parts.json).unwrap();
    std::fs::write(zone.join("height.png"), parts.height_png.unwrap()).unwrap();
    std::fs::write(zone.join("layers.png"), parts.layers_png.unwrap()).unwrap();

    let mut manifest =
        WorldManifest::from_json(&read(&root.join("world_samples/worlds/world.json")).unwrap())
            .unwrap();
    manifest.maps.push(WorldMapEntry {
        id: String::from("wasteland"),
        name: String::from("붉은 황무지"),
        kind: MapKind::Zone,
        extra: Default::default(),
    });
    std::fs::write(worlds.join(MANIFEST_FILE), manifest.to_json().unwrap()).unwrap();
}

/// 그리는 지형과 밟는 지형이 같은 면인가 — 틈이 있으면 발밑으로 하늘이 보인다.
#[test]
fn the_drawn_ground_covers_the_ground_underfoot() {
    let (set, _) = open();
    let map = set.read_map("wasteland").unwrap();
    let (t, spec) = (map.terrain_data.unwrap(), map.terrain.unwrap());
    let (nx, ny) = t.chunk_counts();
    let mut covered = std::collections::BTreeSet::new();
    for y in 0..ny {
        for x in 0..nx {
            let m = t.chunk_mesh(nexus_world::ChunkCoord { x, y }, 0, &spec);
            for tri in m.indices.chunks(3) {
                let [a, b, c] = [0, 1, 2].map(|k| Vec3::from(m.vertices[tri[k] as usize].pos));
                let n = (b - a).cross(c - a);
                if n.truncate().length() * 100.0 < n.length() || n.z.abs() > 0.1 {
                    let mid = (a + b + c) / 3.0;
                    let h = t.height_at(mid.x, mid.y).unwrap();
                    assert!(n.z > 0.0, "뒤집힘 {mid} {n}");
                    assert!((h - mid.z).abs() < 0.05, "{mid} {h}");
                    covered.insert(((mid.x * 3.0).round() as i32, (mid.y * 3.0).round() as i32));
                }
            }
        }
    }
    assert_eq!(covered.len(), 192 * 192 * 2);
}

/// 맵 곳곳에 서서 1초 — 발이 땅 밑으로 꺼지지 않는다.
#[test]
fn feet_stay_on_the_terrain_everywhere() {
    let (set, base) = open();
    let l = set.load("wasteland", "", &base).unwrap();
    let t = l.place.terrain.clone().unwrap();
    let mut w = World::from_spec(&l.spec, 1).with_place(l.place);
    w.enemies.iter_mut().for_each(|e| e.health = 0);
    for (x, y) in [
        (0.0, 86.0),
        (10.0, 86.0),
        (-24.0, -100.0),
        (60.0, -52.0),
        (-75.0, -30.0),
    ] {
        w.player.pos = Vec3::new(x, y, t.height_at(x, y).unwrap() + 0.1);
        w.player.vel = Vec3::ZERO;
        for _ in 0..60 {
            w.step(1.0 / 60.0, &Controls::default());
        }
        let p = w.player.pos;
        let h = t.height_at(p.x, p.y).unwrap();
        println!("{x},{y} → {p} 땅 {h} eye {}", w.player.eye());
        assert!((p.z - h).abs() < 0.1, "{p} 땅 {h}");
    }
}

/// 황무지를 쉬운 거점부터 한 바퀴 돌면 레벨이 거점과 비슷하게 따라간다.
#[test]
fn one_round_of_the_wasteland_keeps_pace_with_its_camps() {
    let (set, base) = open();
    let l = set.load("wasteland", "", &base).unwrap();
    let w = World::from_spec(&l.spec, 1).with_place(l.place);
    let mut camps = w.place.camps.clone();
    camps.sort_by_key(|c| c.level);
    let levels: Vec<u32> = camps.iter().map(|c| c.level).collect();
    assert_eq!(levels, [1, 3, 4, 5, 6, 8]);
    let mut rank = crate::sim::rank::Rank::default();
    for c in &camps {
        println!(
            "{} (레벨 {}) — 들어갈 때 {} ({:.0}%)",
            c.name,
            c.level,
            rank.level,
            rank.ratio() * 100.0
        );
        assert!(rank.level + 3 >= c.level, "{} 이 너무 앞선다", c.name);
        for e in &w.enemies[c.members.clone()] {
            assert_eq!(e.level, c.level);
            rank.gain(e.xp());
        }
    }
    println!("다 돌면 {} ({:.0}%)", rank.level, rank.ratio() * 100.0);
    assert!((7..=10).contains(&rank.level));
}
