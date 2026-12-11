//! 월드 생성 — 리전·노드 **조각**(WorldCanvas 맵 조각, `*.map.ron`)을 규칙대로 이어 붙인다 (기획서 2-1부).
//!
//! # 슬롯 격자
//!
//! 월드는 **조각 크기의 슬롯**이 깔린 격자다. 모든 조각은 `slot` 크기(칸 수)여야 한다. 슬롯 `(i, j)` 중
//! 두 좌표가 다 `nodes_between + 1` 의 배수인 자리가 **리전**(도시·사냥터·던전 입구), 나머지가 **노드**
//! (리전 사이의 채집·사냥 땅)다 — 그래서 리전과 리전 사이에는 늘 노드가 `nodes_between` 개 놓인다.
//!
//! ```text
//!  N R N R        R = 리전 슬롯, N = 노드 슬롯 (nodes_between = 1)
//!  N N N N        처음: 시작 리전(0,0) + 그 둘레 노드 네 개
//!  N R N R        그다음: 플레이어 손이 닿는 거리(reach_slots) 안의 빈 슬롯을, 이미 있는 슬롯 옆에서부터
//! ```
//!
//! # 시야 밖에서, 그리고 빈 화면 없이
//!
//! 새 슬롯은 **카메라에 보이지 않을 때** 붙인다 — 생기는 순간이 화면에 나오지 않게. 후보는 플레이어 손이 닿는
//! 거리(`reach_slots`) 안이거나 **화면 둘레 한 슬롯 띠**(미리 깔기) 안의 빈 슬롯이고, 한 프레임에 하나씩.
//! 그래도 화면 안에 빈 슬롯이 보이면(시작 프레임, 갑자기 넓어진 화면) **그리기 전에 그 프레임에 다 채운다** —
//! 검은 빈 곳(월드 끝)보다 그 자리에 생기는 편이 낫다.
//!
//! # 월드와 생태환경
//!
//! 리전이 `regions_per_world` 개 모이면 그 월드는 확정되고, 다음 리전부터 **새 월드**가 시작된다.
//! 조각은 그 슬롯 종류·월드 바이옴에 맞는 것 중 `weight` 로 고른다 — 시드 있는 난수라 결정적이다.
//! 플레이어가 선 칸의 바이옴이 시뮬레이션의 바이옴이 된다(날씨·바이옴 스폰 규칙).
//!
//! # 노드는 다리다 (심리스 월드, 사용자 결정 2026-12-08)
//!
//! 노드는 속성 둘을 가진다(`Bridge`). **첫 속성 = 출발한 월드의 바이옴**, **둘째 속성 = 그 너머 리전의 바이옴** —
//! 노드가 놓일 때 너머 리전 자리가 아직 정해지지 않았으면 둘째 속성을 정하고 그 리전 자리에 적어 둔다(`planned`).
//! 출발 월드에 리전 자리가 남았으면 둘째 속성은 같은 바이옴(같은 월드 안의 길), 다 찼으면 **다른 바이옴 중에서
//! 굴린다** — 그 리전은 그 바이옴의 월드(근처에 자리가 남은 같은 바이옴 월드, 없으면 새 월드)가 된다.
//! 월드 자리는 정해 둘 때 센다 — 그래야 리전 수가 `regions_per_world` 를 넘지 않는다.
//! 리전에 닿지 않는 모퉁이 노드는 옆 노드의 속성을 이어받는다.
//!
//! 두 속성이 다른 노드는 **지형이 반반**이다 — 도착 쪽 절반은 도착 바이옴의 노드 조각, 나머지는 출발 조각이고
//! 경계는 월드 칸 좌표로 정한 흔들림(`wobble`)으로 들쭉날쭉하다(경계 그림은 `seams`). 노드의 채집물·몬스터
//! (`node`·`content`)는 칸마다 그 쪽 바이옴의 것 — 그래서 한 노드에서 두 바이옴의 것을 다 얻는다.
//! 채집물은 막힌 칸 + 블록 번호(`rules.ron` blocks — 부수면 그 드롭) + 오브젝트 그림이다.
//!
//! # 큰 맵 하나
//!
//! 맵은 처음부터 `map_cells` × `map_cells` 칸이고 **비어 있는 칸은 막혀 있다**(가지 못한다). 청크 저장소라
//! 칠한 슬롯만큼만 메모리를 쓰고, 맵을 늘리지 않으니 칸 좌표가 밀리지 않는다(저장한 차분·부순 칸이 그대로).
//!
//! # 저장
//!
//! 슬롯 목록(자리·조각·월드)과 월드 목록, 난수 상태를 저장 파일의 `world` 에 적는다. **이어 하면 같은 조각을
//! 같은 자리에 다시 놓고**, 부수고 놓은 칸은 기존 지형 차분으로 되돌린다. 테스트 단계라 생성 월드 레벨은
//! **플레이어가 저장을 실행할 때만** 저장한다(정지·종료·레벨 이동은 저장하지 않는다 — `Editor::save_game`).
//!
//! # 마커
//!
//! 조각의 마커(NPC·몬스터 무리·포털)는 슬롯을 놓을 때 월드 좌표로 바꿔 `pending` 에 쌓고, 플레이가 꺼내
//! 세운다(`PlaySession::spawn_generated_markers`). 이어 하기로 되살린 슬롯의 마커도 다시 세운다.
//!
//! # 경계 가장자리
//!
//! 조각 안의 가장자리는 WorldCanvas 가 고른다(맵 밖은 같은 바닥으로 봄). 다른 바이옴 조각끼리 맞닿은 칸은
//! `seams` 규칙으로 여기서 고른다 — 조각이 적은 지면(`base`)을 보고, 슬롯을 놓을 때 둘레 한 칸까지 `art` 를 고친다.
//!
//! 아직 없는 것: 흙길↔눈길 경계 그림, 크기가 다른 조각, 맵 끝(`map_cells`)을 넘는 확장, 채집물 다시 자라기,
//! 노드 조각 끼리의 길 맞추기(지금은 두 조각의 길이 같은 자리에 있어야 이어진다), 바이옴 셋 이상의 다리 그림(`seams`).

use std::collections::BTreeMap;
use std::path::Path;

use nexus_core::{Vec2, World};
use nexus_sim::{BiomeId, Tile, TileCoord, TileMap};
use serde::{Deserialize, Serialize};

use crate::map_piece::{MapPiece, PieceMarker};
use crate::scene::{ItemKind, Scene, ZoneBounds};
use crate::terrain::ArtLayer;

/// 월드 생성 규칙 — 프로젝트 내용이라 엔진에 내장하지 않는다. 생성 월드를 쓰는 레벨이 있을 때만 읽는다.
const DISK_PATH: &str = "data/worldgen.ron";

/// 맵 한 변 상한 — 존 파일과 같다.
const MAX_CELLS: u32 = crate::zone_file::MAX_TILEMAP_SIDE;

/// 리전 종류.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Deserialize, Serialize)]
pub(crate) enum RegionKind {
    /// 마을·성 — 기능 NPC (적대 도시도 있다).
    City,
    /// 사냥터 — 몬스터, 가끔 필드보스.
    Hunting,
    /// 던전 입구 — 인스턴스 던전으로 들어간다.
    Dungeon,
}

impl RegionKind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::City => "도시",
            Self::Hunting => "사냥터",
            Self::Dungeon => "던전",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize)]
enum PieceKind {
    Region(RegionKind),
    Node,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GenFile {
    version: u32,
    seed: u64,
    /// 조각 한 개 = 슬롯 한 개의 크기 (칸 수).
    slot: (u32, u32),
    map_cells: u32,
    nodes_between: u32,
    regions_per_world: u32,
    /// 플레이어에게서 이 거리(슬롯 가로 길이 단위) 안의 빈 슬롯을 만든다.
    reach_slots: f32,
    start: RegionKind,
    region_weights: BTreeMap<RegionKind, u32>,
    /// 월드마다 돌려 쓸 바이옴 (`rules.ron` 의 `biomes`). 첫 번호가 시작 월드.
    biomes: Vec<u16>,
    pieces: Vec<PieceFile>,
    /// 슬롯 경계 가장자리 — 다른 조각끼리 맞닿은 칸의 지면을 바꾼다 (초원 풀 ↔ 설원 눈).
    #[serde(default)]
    seams: Vec<Seam>,
    /// 노드 한 슬롯에 놓는 채집물·몬스터 무리 수.
    #[serde(default)]
    node: NodeFile,
    /// 바이옴별 노드 내용 — 채집물·몬스터. 노드는 **두 속성(출발·도착 바이옴)의 것을 모두** 쓴다.
    #[serde(default)]
    content: BTreeMap<u16, BiomeContent>,
}

/// 노드 한 슬롯의 내용 수.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct NodeFile {
    /// 채집물 수 (부술 수 있는 블록 + 오브젝트 그림).
    #[serde(default)]
    gather: u32,
    /// 몬스터 무리 수 — 출발·도착 바이옴이 번갈아 낸다.
    #[serde(default)]
    monster_groups: u32,
    /// 무리 하나의 마리 수.
    #[serde(default = "one")]
    group_size: u32,
}

/// 바이옴 하나의 노드 내용.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct BiomeContent {
    /// 채집물을 세울 수 있는 지면 그림 번호 (풀밭·눈밭 — 길·물은 뺀다).
    #[serde(default)]
    ground: Vec<u16>,
    #[serde(default)]
    gather: Vec<Gather>,
    /// 몬스터 `(액터, 가중치)`.
    #[serde(default)]
    monsters: Vec<(u32, u32)>,
}

/// 채집물 — 막힌 칸에 블록 번호(`rules.ron` blocks — 부수면 그 드롭)와 오브젝트 그림을 함께 놓는다.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Gather {
    block: u16,
    prop: u16,
    #[serde(default = "one")]
    weight: u32,
}

/// 경계 규칙 — 지면이 `base` 중 하나인 칸의 이웃(4방향)이 `over` 중 하나면, 그 변의 마스크
/// (1 = -X · 2 = +X · 4 = -Y · 8 = +Y)로 `first + 마스크 - 1` 번 그림을 쓴다 (WorldCanvas `edge` 와 같은 순서).
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Seam {
    base: Vec<u16>,
    over: Vec<u16>,
    first: u16,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PieceFile {
    map: String,
    kind: PieceKind,
    biomes: Vec<u16>,
    #[serde(default = "one")]
    weight: u32,
}

fn one() -> u32 {
    1
}

/// 조각 하나.
#[derive(Debug)]
struct Piece {
    map: String,
    kind: PieceKind,
    biomes: Vec<u16>,
    weight: u32,
    data: MapPiece,
}

/// 읽고 검사를 마친 규칙.
#[derive(Debug)]
pub(crate) struct GenRules {
    seed: u64,
    slot: (u32, u32),
    map_cells: u32,
    nodes_between: u32,
    regions_per_world: u32,
    reach_slots: f32,
    start: RegionKind,
    region_weights: BTreeMap<RegionKind, u32>,
    biomes: Vec<u16>,
    pieces: Vec<Piece>,
    seams: Vec<Seam>,
    node: NodeFile,
    content: BTreeMap<u16, BiomeContent>,
}

/// 규칙을 읽는다 — 디스크 파일이 있으면 그것, 없으면 내장본. 조각 파일(작업 디렉터리 기준)도 읽는다.
///
/// # Errors
/// 파일·조각이 잘못됐으면 무엇이 틀렸는지 (조각 크기가 슬롯과 다름, 시작 리전 조각 없음 등).
pub(crate) fn load() -> Result<GenRules, String> {
    let text = match std::fs::read_to_string(DISK_PATH) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(format!(
                "{DISK_PATH} 이(가) 없습니다 — 생성 월드를 쓰는 레벨은 이 파일(조각·바이옴 규칙)이 필요합니다"
            ));
        }
        Err(e) => return Err(format!("{DISK_PATH}: {e}")),
    };
    parse(&text, |path| crate::map_piece::load(Path::new(path)))
        .map_err(|e| format!("{DISK_PATH}: {e}"))
}

/// `read` 는 조각 경로 → 조각 (시험은 파일 없이 만든다).
fn parse(text: &str, read: impl Fn(&str) -> Result<MapPiece, String>) -> Result<GenRules, String> {
    let f: GenFile = ron::from_str(text).map_err(|e| format!("읽을 수 없음 — {e}"))?;
    if f.version != 1 {
        return Err(format!("형식 {} 은(는) 읽을 수 없음", f.version));
    }
    let (w, h) = f.slot;
    if w == 0 || h == 0 {
        return Err(String::from("slot 은 0 이 될 수 없음"));
    }
    if !(w.max(h) * 3..=MAX_CELLS).contains(&f.map_cells) {
        return Err(format!(
            "map_cells 는 슬롯 세 개 이상, {MAX_CELLS} 이하 (지금 {})",
            f.map_cells
        ));
    }
    if f.regions_per_world == 0 {
        return Err(String::from("regions_per_world 는 1 이상"));
    }
    if !(f.reach_slots.is_finite() && f.reach_slots > 0.0) {
        return Err(String::from("reach_slots 는 양수"));
    }
    if f.biomes.is_empty() {
        return Err(String::from("biomes 가 비었음"));
    }
    let mut pieces = Vec::new();
    for p in f.pieces {
        let data = read(&p.map)?;
        if (data.width, data.height) != (w, h) {
            return Err(format!(
                "조각 {} 의 크기 {}×{} 가 슬롯 {w}×{h} 와 다름 — 모든 조각은 슬롯 크기",
                p.map, data.width, data.height
            ));
        }
        if p.weight == 0 || p.biomes.is_empty() {
            return Err(format!(
                "조각 {}: weight 는 1 이상, biomes 는 하나 이상",
                p.map
            ));
        }
        pieces.push(Piece {
            map: p.map,
            kind: p.kind,
            biomes: p.biomes,
            weight: p.weight,
            data,
        });
    }
    let has = |kind: PieceKind| pieces.iter().any(|p| p.kind == kind);
    if !has(PieceKind::Region(f.start)) {
        return Err(format!("시작 리전({}) 조각이 없음", f.start.label()));
    }
    if !has(PieceKind::Node) {
        return Err(String::from("노드 조각이 없음"));
    }
    for s in &f.seams {
        // 가장자리 15장이 모두 지면 번호 구간(terrain.ron — 1~99·1000~9999) 안이어야 한다.
        let ground = |id: u16| crate::terrain::id_in_layer(crate::terrain::ArtKind::Ground, id);
        let fits = s
            .first
            .checked_add(14)
            .is_some_and(|last| (s.first..=last).all(ground));
        if s.base.is_empty() || s.over.is_empty() || !fits {
            return Err(format!(
                "seams: base·over 는 비울 수 없고 first({})~first+14 는 지면 번호 구간 안 (1~99·1000~9999)",
                s.first
            ));
        }
    }
    for (biome, c) in &f.content {
        for g in &c.gather {
            if g.block == 0
                || g.weight == 0
                || !crate::terrain::id_in_layer(crate::terrain::ArtKind::Prop, g.prop)
            {
                return Err(format!(
                    "content {biome}: 채집물은 블록 번호 1 이상, weight 1 이상, prop 은 오브젝트 번호 구간 (100~999·10000~)"
                ));
            }
        }
        if c.monsters.iter().any(|(a, w)| *a == 0 || *w == 0) {
            return Err(format!("content {biome}: 몬스터는 액터 번호·가중치 1 이상"));
        }
    }
    Ok(GenRules {
        seed: f.seed,
        slot: f.slot,
        map_cells: f.map_cells,
        nodes_between: f.nodes_between,
        regions_per_world: f.regions_per_world,
        reach_slots: f.reach_slots,
        start: f.start,
        region_weights: f.region_weights,
        biomes: f.biomes,
        pieces,
        seams: f.seams,
        node: f.node,
        content: f.content,
    })
}

/// 놓인 슬롯 하나.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Slot {
    piece: usize,
    /// 월드 번호 (`worlds` 색인). 노드는 출발 쪽 월드.
    world: u32,
    /// 노드의 두 속성 — 리전이면 `None`.
    bridge: Option<Bridge>,
}

/// 노드의 두 속성 — 노드는 리전과 리전을 잇는 다리다(심리스 월드).
///
/// 첫 속성 `from` 은 출발한 월드의 바이옴, 둘째 `to` 는 굴려서 정하고 **그 너머 리전의 바이옴을 정한다**
/// (`GenWorld::planned`). 지형은 `toward` 쪽 절반이 `to` 바이옴 조각, 나머지가 `from` 조각이고 경계는
/// 들쭉날쭉하다. 채집물·몬스터는 두 바이옴의 것을 모두 쓴다(`content`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Bridge {
    from: u16,
    to: u16,
    /// `to` 쪽 방향 — `(±1, 0)` 또는 `(0, ±1)`.
    toward: (i32, i32),
    /// `to` 바이옴의 노드 조각 (`from` 과 같으면 `None` — 한 조각만 쓴다).
    other: Option<usize>,
}

/// 저장한 노드 속성 `(슬롯, 출발 바이옴, 도착 바이옴, 도착 쪽 방향, 도착 바이옴 조각)`.
pub(crate) type BridgeSave = ((i32, i32), u16, u16, (i32, i32), Option<String>);

/// 저장 파일에 적는 생성 상태.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WorldSave {
    /// 다음 고르기에 쓸 난수 상태.
    pub(crate) rng: u64,
    /// 월드마다 `(바이옴, 리전 수)`.
    pub(crate) worlds: Vec<(u16, u32)>,
    /// 놓인 슬롯 `((i, j), 조각 경로, 월드)` — 놓은 순서.
    pub(crate) slots: Vec<((i32, i32), String, u32)>,
    /// 노드의 두 속성 `(슬롯, 출발 바이옴, 도착 바이옴, 도착 쪽 방향, 도착 바이옴 조각)`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) bridges: Vec<BridgeSave>,
    /// 노드가 정해 둔, 아직 놓지 않은 리전 `(슬롯, 바이옴, 출발 월드)`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) planned: Vec<((i32, i32), u16, u32)>,
}

/// 생성 중인 월드 — 플레이가 들고 있다.
#[derive(Debug)]
pub(crate) struct GenWorld {
    rules: GenRules,
    tile_size: f32,
    slots: BTreeMap<(i32, i32), Slot>,
    /// 놓은 순서 (저장용).
    order: Vec<(i32, i32)>,
    worlds: Vec<(u16, u32)>,
    rng: u64,
    /// 지면·오브젝트 그림 — 씬이 아니라 여기에 쌓는다(플레이는 씬을 바꾸지 않는다).
    pub(crate) art: ArtLayer,
    pub(crate) props: ArtLayer,
    /// 조각이 적은 그대로의 지면 — 경계 가장자리(`seams`)는 이것을 보고 `art` 에 고쳐 쓴다.
    base: ArtLayer,
    /// 놓였지만 아직 세우지 않은 마커 — `(월드 자리, 마커)`.
    pending: Vec<(Vec2, PieceMarker)>,
    /// 노드가 정해 둔 리전 — 슬롯 → `(바이옴, 출발 월드)`. 그 리전은 이 바이옴으로 놓인다.
    planned: BTreeMap<(i32, i32), (u16, u32)>,
}

/// 이웃 네 슬롯.
const NEIGHBORS: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// splitmix64 마무리 — 좌표·시드로 정해지는 난수(저장이 필요 없다).
fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// 슬롯 하나 안에서만 쓰는 난수 — 월드 난수(`GenWorld::rng`)를 건드리지 않아 되살려도 같다.
#[derive(Debug)]
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = mix(self.0);
        self.0
    }
}

/// 가중치 목록에서 하나.
fn pick_with<T: Copy>(dice: &mut Dice, list: &[(T, u32)]) -> Option<T> {
    let total: u64 = list.iter().map(|(_, w)| u64::from(*w)).sum();
    if total == 0 {
        return None;
    }
    let mut r = dice.next() % total;
    for &(v, w) in list {
        if r < u64::from(w) {
            return Some(v);
        }
        r -= u64::from(w);
    }
    None
}

impl GenWorld {
    pub(crate) fn new(rules: GenRules, tile_size: f32) -> Self {
        let rng = rules.seed;
        Self {
            rules,
            tile_size,
            slots: BTreeMap::new(),
            order: Vec::new(),
            worlds: Vec::new(),
            rng,
            art: ArtLayer::new(),
            props: ArtLayer::new(),
            base: ArtLayer::new(),
            pending: Vec::new(),
            planned: BTreeMap::new(),
        }
    }

    /// 놓인 슬롯의 마커를 꺼낸다 — 플레이가 세운다.
    pub(crate) fn take_markers(&mut self) -> Vec<(Vec2, PieceMarker)> {
        std::mem::take(&mut self.pending)
    }

    /// 빈 큰 맵 — 비어 있는 칸은 막혀 있다. 칸 (0, 0) 의 모서리가 `origin`, 맵 가운데가 월드 원점.
    pub(crate) fn empty_map(&self) -> TileMap {
        let n = self.rules.map_cells;
        let blocked = Tile {
            walkable: false,
            ..Tile::default()
        };
        TileMap::new(
            n,
            n,
            self.tile_size,
            Vec2::splat(-(n as f32) * 0.5 * self.tile_size),
            blocked,
        )
    }

    /// 슬롯의 칸 시작 (맵 칸 좌표) — 슬롯 (0, 0) 이 맵 가운데.
    fn slot_base(&self, s: (i32, i32)) -> TileCoord {
        let (w, h) = (self.rules.slot.0 as i32, self.rules.slot.1 as i32);
        let half = self.rules.map_cells as i32 / 2;
        TileCoord::new(half - w / 2 + s.0 * w, half - h / 2 + s.1 * h)
    }

    /// 슬롯이 맵 안에 다 들어가는가.
    fn fits(&self, s: (i32, i32)) -> bool {
        let b = self.slot_base(s);
        let n = self.rules.map_cells as i32;
        b.x >= 0
            && b.y >= 0
            && b.x + self.rules.slot.0 as i32 <= n
            && b.y + self.rules.slot.1 as i32 <= n
    }

    /// 슬롯의 월드 사각형 `(min, max)` (m).
    fn slot_rect(&self, map: &TileMap, s: (i32, i32)) -> (Vec2, Vec2) {
        let b = self.slot_base(s);
        let min = map.origin() + Vec2::new(b.x as f32, b.y as f32) * self.tile_size;
        let size = Vec2::new(self.rules.slot.0 as f32, self.rules.slot.1 as f32) * self.tile_size;
        (min, min + size)
    }

    /// 월드 자리가 속한 슬롯.
    fn slot_at(&self, map: &TileMap, p: Vec2) -> (i32, i32) {
        let c = map.world_to_tile(p);
        let base = self.slot_base((0, 0));
        let (w, h) = (self.rules.slot.0 as i32, self.rules.slot.1 as i32);
        ((c.x - base.x).div_euclid(w), (c.y - base.y).div_euclid(h))
    }

    fn is_region(&self, s: (i32, i32)) -> bool {
        let k = self.rules.nodes_between as i32 + 1;
        s.0.rem_euclid(k) == 0 && s.1.rem_euclid(k) == 0
    }

    /// splitmix64 — 시드 있는 결정적 난수.
    fn next(&mut self) -> u64 {
        self.rng = self.rng.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.rng;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// 가중치 목록에서 하나. 비면 `None`.
    fn pick<T: Copy>(&mut self, list: &[(T, u32)]) -> Option<T> {
        let total: u64 = list.iter().map(|(_, w)| u64::from(*w)).sum();
        if total == 0 {
            return None;
        }
        let mut r = self.next() % total;
        for &(v, w) in list {
            if r < u64::from(w) {
                return Some(v);
            }
            r -= u64::from(w);
        }
        None
    }

    /// 슬롯에 놓을 것을 고른다 — 종류·월드·바이옴·조각.
    fn choose(&mut self, s: (i32, i32)) -> Option<Slot> {
        let region = self.is_region(s);
        // 노드가 있는 격자 — 노드가 다리가 되어 리전의 바이옴을 정한다.
        if self.rules.nodes_between > 0 && !self.slots.is_empty() {
            return if region {
                self.choose_planned_region(s)
            } else {
                self.choose_node(s)
            };
        }
        // 옆 슬롯의 월드 (없으면 첫 슬롯).
        let parent = NEIGHBORS
            .iter()
            .filter_map(|(dx, dy)| self.slots.get(&(s.0 + dx, s.1 + dy)))
            .map(|n| n.world)
            .max();
        let world = match parent {
            None => {
                self.worlds.push((self.rules.biomes[0], 0));
                0
            }
            Some(w) if region && self.worlds[w as usize].1 >= self.rules.regions_per_world => {
                // 이 월드는 다 찼다 — 새 월드, 이웃 월드들과 다른 바이옴.
                let near: Vec<u16> = (-2..=2)
                    .flat_map(|dx| (-2..=2).map(move |dy| (s.0 + dx, s.1 + dy)))
                    .filter_map(|p| self.slots.get(&p))
                    .map(|n| self.worlds[n.world as usize].0)
                    .collect();
                let fresh: Vec<(u16, u32)> = self
                    .rules
                    .biomes
                    .iter()
                    .filter(|b| !near.contains(b))
                    .map(|b| (*b, 1))
                    .collect();
                let parent_biome = self.worlds[w as usize].0;
                let others: Vec<(u16, u32)> = self
                    .rules
                    .biomes
                    .iter()
                    .filter(|b| **b != parent_biome)
                    .map(|b| (*b, 1))
                    .collect();
                let biome = self
                    .pick(&fresh)
                    .or_else(|| self.pick(&others))
                    .unwrap_or(parent_biome);
                self.worlds.push((biome, 0));
                (self.worlds.len() - 1) as u32
            }
            Some(w) => w,
        };
        let biome = self.worlds[world as usize].0;
        let kind = if !region {
            PieceKind::Node
        } else if self.slots.is_empty() {
            PieceKind::Region(self.rules.start)
        } else {
            // 이 바이옴에 조각이 있는 리전 종류만.
            let kinds: Vec<(RegionKind, u32)> =
                self.rules
                    .region_weights
                    .iter()
                    .filter(|(k, w)| {
                        **w > 0
                            && self.rules.pieces.iter().any(|p| {
                                p.kind == PieceKind::Region(**k) && p.biomes.contains(&biome)
                            })
                    })
                    .map(|(k, w)| (*k, *w))
                    .collect();
            PieceKind::Region(self.pick(&kinds).unwrap_or(self.rules.start))
        };
        // 이 바이옴의 조각, 없으면 아무 바이옴의 같은 종류.
        let candidates = |any_biome: bool| -> Vec<(usize, u32)> {
            self.rules
                .pieces
                .iter()
                .enumerate()
                .filter(|(_, p)| p.kind == kind && (any_biome || p.biomes.contains(&biome)))
                .map(|(i, p)| (i, p.weight))
                .collect()
        };
        let mut list = candidates(false);
        if list.is_empty() {
            list = candidates(true);
        }
        let piece = self.pick(&list)?;
        if region {
            self.worlds[world as usize].1 += 1;
        }
        Some(Slot {
            piece,
            world,
            bridge: None,
        })
    }

    /// 놓인 슬롯의 `(바이옴, 월드)`.
    fn placed_biome(&self, s: (i32, i32)) -> Option<(u16, u32)> {
        self.slots
            .get(&s)
            .map(|n| (self.worlds[n.world as usize].0, n.world))
    }

    /// 옆에 놓인 슬롯 중 가장 나중 월드 — 새 슬롯은 늘 놓인 슬롯 옆에서 자란다.
    fn parent_world(&self, s: (i32, i32)) -> u32 {
        NEIGHBORS
            .iter()
            .filter_map(|(dx, dy)| self.slots.get(&(s.0 + dx, s.1 + dy)))
            .map(|n| n.world)
            .max()
            .unwrap_or(0)
    }

    /// 그 종류·바이옴의 조각 하나 (그 바이옴 것이 없으면 아무 바이옴의 같은 종류).
    fn pick_piece(&mut self, kind: PieceKind, biome: u16) -> Option<usize> {
        let candidates = |any_biome: bool| -> Vec<(usize, u32)> {
            self.rules
                .pieces
                .iter()
                .enumerate()
                .filter(|(_, p)| p.kind == kind && (any_biome || p.biomes.contains(&biome)))
                .map(|(i, p)| (i, p.weight))
                .collect()
        };
        let mut list = candidates(false);
        if list.is_empty() {
            list = candidates(true);
        }
        self.pick(&list)
    }

    /// 노드의 둘째 속성. 출발 월드에 리전 자리가 남았으면 같은 바이옴(같은 월드 안의 길), 다 찼으면
    /// **다른 바이옴 중에서 굴린다** — 그 너머가 새 월드가 된다.
    fn roll_to(&mut self, from: u16, world: u32) -> u16 {
        if self.worlds[world as usize].1 < self.rules.regions_per_world {
            return from;
        }
        let list: Vec<(u16, u32)> = self
            .rules
            .biomes
            .iter()
            .filter(|b| **b != from)
            .map(|b| (*b, 1))
            .collect();
        self.pick(&list).unwrap_or(from)
    }

    /// 리전 자리의 바이옴을 정해 두고 월드 자리를 미리 센다. 들 월드는 차례로 — 출발 월드(바이옴이 같고 자리가
    /// 남았으면) → 근처(리전 간격 둘 안)에 놓였거나 정해 둔 같은 바이옴 월드 중 자리가 남은 것 → 새 월드.
    /// 근처 월드에 드는 덕에 다리를 건너는 노드마다 월드가 새로 생겨 조각나지 않는다. 돌려주는 것은 그 월드.
    fn plan(&mut self, slot: (i32, i32), biome: u16, from_world: u32) -> u32 {
        let room = |this: &Self, w: u32| {
            let (b, n) = this.worlds[w as usize];
            b == biome && n < this.rules.regions_per_world
        };
        let reach = 2 * (self.rules.nodes_between as i32 + 1);
        let nearby = || {
            (-reach..=reach)
                .flat_map(|dx| (-reach..=reach).map(move |dy| (slot.0 + dx, slot.1 + dy)))
                .filter_map(|p| {
                    self.slots
                        .get(&p)
                        .map(|n| n.world)
                        .or_else(|| self.planned.get(&p).map(|(_, w)| *w))
                })
                .filter(|w| room(self, *w))
                .min()
        };
        let world = if room(self, from_world) {
            from_world
        } else if let Some(w) = nearby() {
            w
        } else {
            self.worlds.push((biome, 0));
            (self.worlds.len() - 1) as u32
        };
        self.worlds[world as usize].1 += 1;
        self.planned.insert(slot, (biome, world));
        world
    }

    /// 리전 — 이 자리를 가리킨 노드가 정해 둔 바이옴·월드로(월드 자리는 정할 때 이미 셌다). 정해 둔 것이
    /// 없으면 옆 슬롯의 월드에서 — 자리가 남았으면 그 월드, 아니면 같은 바이옴의 새 월드.
    fn choose_planned_region(&mut self, s: (i32, i32)) -> Option<Slot> {
        let plan = self.planned.get(&s).copied();
        let (biome, from_world) = plan.unwrap_or_else(|| {
            let w = self.parent_world(s);
            (self.worlds[w as usize].0, w)
        });
        let kinds: Vec<(RegionKind, u32)> = self
            .rules
            .region_weights
            .iter()
            .filter(|(k, w)| {
                **w > 0
                    && self
                        .rules
                        .pieces
                        .iter()
                        .any(|p| p.kind == PieceKind::Region(**k) && p.biomes.contains(&biome))
            })
            .map(|(k, w)| (*k, *w))
            .collect();
        let kind = self.pick(&kinds).unwrap_or(self.rules.start);
        let piece = self.pick_piece(PieceKind::Region(kind), biome)?;
        let world = if plan.is_some() {
            from_world
        } else {
            self.plan(s, biome, from_world)
        };
        self.planned.remove(&s);
        Some(Slot {
            piece,
            world,
            bridge: None,
        })
    }

    /// 노드 — 두 속성을 정한다.
    ///
    /// 리전 사이 줄 위의 노드는 양 끝 리전을 본다: 놓인(또는 정해진) 끝이 출발, 반대 끝이 도착이고,
    /// 도착 끝이 아직 정해지지 않았으면 굴려서 **그 리전의 바이옴을 정해 둔다**. 리전에 닿지 않는
    /// 모퉁이 노드는 옆 노드의 속성을 이어받는다(다리가 끊기지 않게).
    fn choose_node(&mut self, s: (i32, i32)) -> Option<Slot> {
        let k = self.rules.nodes_between as i32 + 1;
        let axis = if s.1.rem_euclid(k) == 0 {
            Some((1, 0))
        } else if s.0.rem_euclid(k) == 0 {
            Some((0, 1))
        } else {
            None
        };
        let (from, to, toward, world) = match axis {
            Some((ax, ay)) => {
                let a = if ax != 0 {
                    (s.0.div_euclid(k) * k, s.1)
                } else {
                    (s.0, s.1.div_euclid(k) * k)
                };
                let b = (a.0 + ax * k, a.1 + ay * k);
                let known = |p: (i32, i32)| self.placed_biome(p).or(self.planned.get(&p).copied());
                let (ka, kb) = (known(a), known(b));
                let (from_end, to_end, kf, kt) = if self.slots.contains_key(&a) {
                    (a, b, ka, kb)
                } else if self.slots.contains_key(&b) || (ka.is_none() && kb.is_some()) {
                    (b, a, kb, ka)
                } else {
                    (a, b, ka, kb)
                };
                let (from, world) = match kf {
                    Some(f) => f,
                    None => {
                        let w = self.parent_world(s);
                        let b = self.worlds[w as usize].0;
                        (b, self.plan(from_end, b, w))
                    }
                };
                let to = match kt {
                    Some((t, _)) => t,
                    None => {
                        let t = self.roll_to(from, world);
                        self.plan(to_end, t, world);
                        t
                    }
                };
                let toward = (
                    (to_end.0 - from_end.0).signum(),
                    (to_end.1 - from_end.1).signum(),
                );
                (from, to, toward, world)
            }
            None => {
                let near = NEIGHBORS
                    .iter()
                    .filter_map(|(dx, dy)| self.slots.get(&(s.0 + dx, s.1 + dy)))
                    .find_map(|n| n.bridge.map(|b| (b, n.world)));
                match near {
                    Some((b, w)) => (b.from, b.to, b.toward, w),
                    None => {
                        let w = self.parent_world(s);
                        let f = self.worlds[w as usize].0;
                        (f, f, (1, 0), w)
                    }
                }
            }
        };
        let piece = self.pick_piece(PieceKind::Node, from)?;
        let other = if to == from {
            None
        } else {
            self.pick_piece(PieceKind::Node, to)
        };
        Some(Slot {
            piece,
            world,
            bridge: Some(Bridge {
                from,
                to,
                toward,
                other,
            }),
        })
    }

    /// 노드 슬롯 안 칸 `(x, y)` 가 도착(`to`) 쪽인가 — 슬롯 가운데에서 들쭉날쭉하게 나뉜다.
    /// 경계의 흔들림은 **월드 칸 좌표**로 정해서 같은 방향의 이웃 노드(모퉁이)와 이어진다.
    fn on_to_side(&self, s: (i32, i32), b: &Bridge, x: i32, y: i32) -> bool {
        if b.to == b.from {
            return false;
        }
        let (w, h) = (self.rules.slot.0 as i32, self.rules.slot.1 as i32);
        let base = self.slot_base(s);
        let (along, len, across, line) = if b.toward.0 != 0 {
            (x, w, base.y + y, s.0)
        } else {
            (y, h, base.x + x, s.1)
        };
        let pos = if b.toward.0 + b.toward.1 > 0 {
            along
        } else {
            len - 1 - along
        };
        pos >= len / 2 + self.wobble(line, b.toward.0 != 0, across)
    }

    /// -2..=2 의 부드러운 흔들림 — 4칸마다 굴린 값을 잇는다(시드·줄·좌표로 정해져 저장이 필요 없다).
    fn wobble(&self, line: i32, horizontal: bool, at: i32) -> i32 {
        let knot = |i: i32| {
            let h = mix(self.rules.seed
                ^ (line as u64).wrapping_mul(0x9E37_79B9)
                ^ u64::from(horizontal) << 40
                ^ (i as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F));
            (h % 5) as i32 - 2
        };
        let (i, f) = (at.div_euclid(4), at.rem_euclid(4));
        let (a, b) = (knot(i), knot(i + 1));
        (a * (4 - f) + b * f + 2).div_euclid(4)
    }

    /// 슬롯에 조각을 놓는다 — 칸(규칙)은 `map` 에, 그림은 `art`·`props` 에.
    /// 노드는 두 조각을 반씩 — `on_to_side` 인 칸은 도착 바이옴 조각, 나머지는 출발 조각에서 가져온다.
    fn apply(&mut self, s: (i32, i32), slot: Slot, map: &mut TileMap) {
        let base = self.slot_base(s);
        for y in 0..self.rules.slot.1 as i32 {
            for x in 0..self.rules.slot.0 as i32 {
                map.set(TileCoord::new(base.x + x, base.y + y), Tile::default());
            }
        }
        // (조각, 그 조각에서 가져올 쪽 — None 이면 전부)
        let mut parts: Vec<(usize, Option<bool>)> = vec![(slot.piece, None)];
        if let Some(b) = slot.bridge
            && let Some(other) = b.other
        {
            parts = vec![(slot.piece, Some(false)), (other, Some(true))];
        }
        let bridge = slot.bridge;
        let keep = |this: &Self, side: Option<bool>, c: TileCoord| match (side, bridge) {
            (Some(want), Some(b)) => this.on_to_side(s, &b, c.x, c.y) == want,
            _ => true,
        };
        for (p, side) in parts {
            let piece = &self.rules.pieces[p].data;
            for &(c, tile) in piece.rules() {
                if keep(self, side, c) {
                    map.set(TileCoord::new(base.x + c.x, base.y + c.y), tile);
                }
            }
            let ground: Vec<_> = piece
                .ground
                .iter()
                .filter(|(c, _)| keep(self, side, **c))
                .map(|(c, id)| (*c, *id))
                .collect();
            let props: Vec<_> = piece
                .props
                .iter()
                .filter(|(c, _)| keep(self, side, **c))
                .map(|(c, id)| (*c, *id))
                .collect();
            let markers: Vec<_> = piece
                .markers
                .iter()
                .filter(|m| keep(self, side, TileCoord::new(m.x as i32, m.y as i32)))
                .cloned()
                .collect();
            for (c, id) in ground {
                let at = TileCoord::new(base.x + c.x, base.y + c.y);
                self.art.insert(at, id);
                self.base.insert(at, id);
            }
            for (c, id) in props {
                self.props
                    .insert(TileCoord::new(base.x + c.x, base.y + c.y), id);
            }
            for m in markers {
                let c = TileCoord::new(base.x + m.x as i32, base.y + m.y as i32);
                self.pending.push((map.tile_center(c), m));
            }
        }
        if self.rules.pieces[slot.piece].kind == PieceKind::Node {
            let biome = self.worlds[slot.world as usize].0;
            let b = slot.bridge.unwrap_or(Bridge {
                from: biome,
                to: biome,
                toward: (1, 0),
                other: None,
            });
            self.populate(s, &b, map);
        }
        self.slots.insert(s, slot);
        self.order.push(s);
        self.reseam(base);
    }

    /// 노드의 채집물·몬스터 — 칸마다 그 쪽 바이옴(`from`/`to`)의 `content` 에서 고른다.
    /// 슬롯 자리와 시드로 굴려서 이어 하기로 되살려도 같은 자리에 놓인다.
    fn populate(&mut self, s: (i32, i32), b: &Bridge, map: &mut TileMap) {
        let (w, h) = (self.rules.slot.0 as i32, self.rules.slot.1 as i32);
        if w < 3 || h < 3 {
            return;
        }
        let base = self.slot_base(s);
        let mut dice = Dice(mix(self.rules.seed
            ^ (s.0 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ (s.1 as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9)));
        let biome_of = |this: &Self, x: i32, y: i32| {
            if this.on_to_side(s, b, x, y) {
                b.to
            } else {
                b.from
            }
        };
        let free = |this: &Self, map: &TileMap, at: TileCoord| {
            map.get(at)
                .is_some_and(|t| t.walkable && !t.ramp && t.level == 0 && t.block.is_none())
                && !this.props.contains_key(&at)
        };
        // 채집물 — 풀밭(그 바이옴의 ground) 칸, 둘레 8칸에 다른 오브젝트가 없는 곳.
        let mut left = self.rules.node.gather;
        for _ in 0..self.rules.node.gather * 24 {
            if left == 0 {
                break;
            }
            let x = 1 + (dice.next() % (w - 2) as u64) as i32;
            let y = 1 + (dice.next() % (h - 2) as u64) as i32;
            let at = TileCoord::new(base.x + x, base.y + y);
            let biome = biome_of(self, x, y);
            let Some(content) = self.rules.content.get(&biome) else {
                continue;
            };
            let on_grass = self
                .base
                .get(&at)
                .is_some_and(|g| content.ground.contains(&g.raw()));
            let crowded = (-1..=1).any(|dy| {
                (-1..=1).any(|dx| {
                    self.props
                        .contains_key(&TileCoord::new(at.x + dx, at.y + dy))
                })
            });
            if !on_grass || crowded || !free(self, map, at) {
                continue;
            }
            let list: Vec<(Gather, u32)> = content.gather.iter().map(|g| (*g, g.weight)).collect();
            let Some(g) = pick_with(&mut dice, &list) else {
                continue;
            };
            map.set(
                at,
                Tile {
                    walkable: false,
                    block: nexus_sim::BlockId(g.block),
                    ..Tile::default()
                },
            );
            self.props.insert(at, crate::scene::ArtId::new(g.prop));
            left -= 1;
        }
        // 몬스터 무리 — 출발·도착 바이옴이 번갈아.
        for group in 0..self.rules.node.monster_groups {
            let want = if group % 2 == 0 { b.from } else { b.to };
            let Some(list) = self.rules.content.get(&want).map(|c| c.monsters.clone()) else {
                continue;
            };
            let Some(actor) = pick_with(&mut dice, &list) else {
                continue;
            };
            for _ in 0..40 {
                let x = 1 + (dice.next() % (w - 2) as u64) as i32;
                let y = 1 + (dice.next() % (h - 2) as u64) as i32;
                let at = TileCoord::new(base.x + x, base.y + y);
                if biome_of(self, x, y) != want || !free(self, map, at) {
                    continue;
                }
                self.pending.push((
                    map.tile_center(at),
                    PieceMarker {
                        x: x as u32,
                        y: y as u32,
                        kind: crate::map_piece::MarkerKind::Monster,
                        actor,
                        count: self.rules.node.group_size.max(1),
                        level: String::new(),
                        to: (0.0, 0.0),
                    },
                ));
                break;
            }
        }
    }

    /// 슬롯(칸 시작 `base`)과 그 둘레 한 칸의 경계 가장자리를 다시 고른다 — 이웃 슬롯 쪽 칸도 바뀐다.
    fn reseam(&mut self, base: TileCoord) {
        if self.rules.seams.is_empty() {
            return;
        }
        let (w, h) = (self.rules.slot.0 as i32, self.rules.slot.1 as i32);
        for y in base.y - 1..=base.y + h {
            for x in base.x - 1..=base.x + w {
                let at = TileCoord::new(x, y);
                let Some(id) = self.base.get(&at).map(|a| a.raw()) else {
                    continue;
                };
                let Some(seam) = self.rules.seams.iter().find(|s| s.base.contains(&id)) else {
                    continue;
                };
                let over = |dx: i32, dy: i32| {
                    self.base
                        .get(&TileCoord::new(x + dx, y + dy))
                        .is_some_and(|n| seam.over.contains(&n.raw()))
                };
                let mask = u16::from(over(-1, 0))
                    | u16::from(over(1, 0)) << 1
                    | u16::from(over(0, -1)) << 2
                    | u16::from(over(0, 1)) << 3;
                let shown = if mask == 0 { id } else { seam.first + mask - 1 };
                self.art.insert(at, crate::scene::ArtId::new(shown));
            }
        }
    }

    /// 새 슬롯을 하나 놓는다. 고를 조각이 없거나 맵 밖이면 `false`.
    fn place(&mut self, s: (i32, i32), map: &mut TileMap) -> bool {
        if self.slots.contains_key(&s) || !self.fits(s) {
            return false;
        }
        match self.choose(s) {
            Some(slot) => {
                self.apply(s, slot, map);
                true
            }
            None => false,
        }
    }

    /// 처음 월드 — 시작 리전과 그 둘레 노드 (시야와 상관없이, 플레이를 시작하기 전에).
    pub(crate) fn start(&mut self, map: &mut TileMap) {
        self.place((0, 0), map);
        for (dx, dy) in NEIGHBORS {
            self.place((dx, dy), map);
        }
    }

    /// 빈 이웃 슬롯 중 `keep` 을 만족하는, 플레이어에게 가장 가까운 것 — 이미 있는 슬롯 옆에서만 자란다.
    fn nearest_missing(
        &self,
        map: &TileMap,
        player: Vec2,
        keep: impl Fn((Vec2, Vec2), f32) -> bool,
    ) -> Option<(i32, i32)> {
        let mut best: Option<((i32, i32), f32)> = None;
        for s in self.slots.keys() {
            for (dx, dy) in NEIGHBORS {
                let n = (s.0 + dx, s.1 + dy);
                if self.slots.contains_key(&n) || !self.fits(n) {
                    continue;
                }
                let rect = self.slot_rect(map, n);
                let d = player.clamp(rect.0, rect.1).distance(player);
                if keep(rect, d) && best.is_none_or(|(_, bd)| d < bd) {
                    best = Some((n, d));
                }
            }
        }
        best.map(|(n, _)| n)
    }

    /// 한 프레임의 일. 놓은 슬롯 수.
    ///
    /// 1. **화면에 보이는 빈 슬롯** — 전부 지금 채운다(그리기 전이라 검은 빈 곳이 보이지 않는다).
    /// 2. **시야 밖 슬롯 하나** — 손 닿는 거리(`reach_slots`) 안이거나 화면 둘레 한 슬롯 띠 안의 것.
    ///    걸어가거나 화면을 돌리기 전에 미리 깔린다.
    pub(crate) fn grow(&mut self, map: &mut TileMap, player: Vec2, view: (Vec2, Vec2)) -> usize {
        let margin = Vec2::splat(self.tile_size);
        let seen = (view.0 - margin, view.1 + margin);
        let slot = Vec2::new(self.rules.slot.0 as f32, self.rules.slot.1 as f32) * self.tile_size;
        let ahead = (seen.0 - slot, seen.1 + slot);
        let reach = self.rules.reach_slots * slot.x;
        let overlaps = |r: (Vec2, Vec2), v: (Vec2, Vec2)| {
            r.0.x < v.1.x && r.1.x > v.0.x && r.0.y < v.1.y && r.1.y > v.0.y
        };
        let mut placed = 0;
        // 1 — 보이는 빈 슬롯. 맵 안 슬롯 수가 상한이라 끝난다.
        while let Some(s) = self.nearest_missing(map, player, |r, _| overlaps(r, seen)) {
            if !self.place(s, map) {
                break;
            }
            placed += 1;
        }
        // 2 — 시야 밖 하나.
        if let Some(s) = self.nearest_missing(map, player, |r, d| {
            !overlaps(r, seen) && (d <= reach || overlaps(r, ahead))
        }) && self.place(s, map)
        {
            placed += 1;
        }
        placed
    }

    /// 그 자리의 바이옴 — 슬롯이 없으면 `None`.
    /// 노드에서는 선 칸이 어느 쪽인지에 따라 출발·도착 바이옴.
    pub(crate) fn biome_at(&self, map: &TileMap, p: Vec2) -> Option<BiomeId> {
        let s = self.slot_at(map, p);
        let slot = self.slots.get(&s)?;
        if let Some(b) = &slot.bridge {
            let c = map.world_to_tile(p);
            let base = self.slot_base(s);
            let to = self.on_to_side(s, b, c.x - base.x, c.y - base.y);
            return Some(BiomeId(if to { b.to } else { b.from }));
        }
        Some(BiomeId(self.worlds[slot.world as usize].0))
    }

    /// 그 자리 노드의 두 속성 `(출발, 도착)` — 노드가 아니면 `None`. 플레이 패널용.
    pub(crate) fn bridge_at(&self, map: &TileMap, p: Vec2) -> Option<(u16, u16)> {
        let b = self.slots.get(&self.slot_at(map, p))?.bridge?;
        Some((b.from, b.to))
    }

    /// 그 자리 슬롯의 설명 — `("사냥터", 월드 번호)`. 플레이 패널용.
    pub(crate) fn describe(&self, map: &TileMap, p: Vec2) -> Option<(&'static str, u32)> {
        let slot = self.slots.get(&self.slot_at(map, p))?;
        let kind = match self.rules.pieces[slot.piece].kind {
            PieceKind::Region(k) => k.label(),
            PieceKind::Node => "노드",
        };
        Some((kind, slot.world + 1))
    }

    pub(crate) fn slot_count(&self) -> usize {
        self.slots.len()
    }

    pub(crate) fn world_count(&self) -> usize {
        self.worlds.len()
    }

    /// 시작 리전 가운데에서 가장 가까운 걸을 수 있는 칸의 가운데 — 플레이어가 설 자리.
    pub(crate) fn spawn_point(&self, map: &TileMap) -> Vec2 {
        let (min, max) = self.slot_rect(map, (0, 0));
        let center = map.world_to_tile((min + max) * 0.5);
        for r in 0..self.rules.slot.0.max(self.rules.slot.1) as i32 {
            for dy in -r..=r {
                for dx in -r..=r {
                    let c = TileCoord::new(center.x + dx, center.y + dy);
                    if map
                        .get(c)
                        .is_some_and(|t| t.walkable && !t.ramp && t.level == 0)
                    {
                        return map.tile_center(c);
                    }
                }
            }
        }
        (min + max) * 0.5
    }

    pub(crate) fn save(&self) -> WorldSave {
        WorldSave {
            rng: self.rng,
            worlds: self.worlds.clone(),
            slots: self
                .order
                .iter()
                .map(|s| {
                    let slot = &self.slots[s];
                    (*s, self.rules.pieces[slot.piece].map.clone(), slot.world)
                })
                .collect(),
            bridges: self
                .order
                .iter()
                .filter_map(|s| {
                    let b = self.slots[s].bridge?;
                    let other = b.other.map(|o| self.rules.pieces[o].map.clone());
                    Some((*s, b.from, b.to, b.toward, other))
                })
                .collect(),
            planned: self
                .planned
                .iter()
                .map(|(s, (biome, world))| (*s, *biome, *world))
                .collect(),
        }
    }

    /// 저장한 슬롯을 그대로 다시 놓는다.
    ///
    /// # Errors
    /// 저장에 있는 조각이 지금 규칙에 없으면 — 조각을 지웠거나 이름을 바꿨다.
    pub(crate) fn restore(&mut self, save: &WorldSave, map: &mut TileMap) -> Result<(), String> {
        self.worlds.clone_from(&save.worlds);
        self.rng = save.rng;
        let find = |path: &str| {
            self.rules
                .pieces
                .iter()
                .position(|p| p.map == path)
                .ok_or_else(|| format!("저장한 월드의 조각 {path} 이(가) worldgen.ron 에 없음"))
        };
        let mut bridges = BTreeMap::new();
        for (s, from, to, toward, other) in &save.bridges {
            let other = match other {
                Some(path) => Some(find(path)?),
                None => None,
            };
            bridges.insert(
                *s,
                Bridge {
                    from: *from,
                    to: *to,
                    toward: *toward,
                    other,
                },
            );
        }
        let mut slots = Vec::new();
        for (s, path, world) in &save.slots {
            let piece = find(path)?;
            if *world as usize >= self.worlds.len() || !self.fits(*s) {
                return Err(format!("저장한 월드의 슬롯 {s:?} 이(가) 맞지 않음"));
            }
            slots.push((*s, piece, *world));
        }
        for (s, piece, world) in slots {
            self.apply(
                s,
                Slot {
                    piece,
                    world,
                    bridge: bridges.get(&s).copied(),
                },
                map,
            );
        }
        self.planned = save
            .planned
            .iter()
            .map(|(s, biome, world)| (*s, (*biome, *world)))
            .collect();
        Ok(())
    }
}

/// 생성 월드의 플레이 씬 — 큰 맵(처음 슬롯들이 놓인)과 플레이어 스폰 하나. 그림 층은 `GenWorld` 가 든다.
pub(crate) fn scene(wg: &GenWorld, map: TileMap) -> Scene {
    let spawn = wg.spawn_point(&map);
    let n = map.width() as f32 * map.tile_size();
    let origin = map.origin();
    let mut scene = Scene {
        world: World::default(),
        items: Vec::new(),
        zone: ZoneBounds {
            min: origin,
            max: origin + Vec2::splat(n),
        },
        tiles: map,
        art: ArtLayer::new(),
        props: ArtLayer::new(),
        map: None,
    };
    scene.add("플레이어 스폰", ItemKind::PlayerSpawn, spawn, 0.8);
    scene
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 3×2 칸 조각 — 가운데 아래 칸만 막힘, 지면 그림은 `ground`.
    fn piece(ground: u16) -> MapPiece {
        let text = format!(
            "(version: 1, name: \"p\", tileset: \"t.png\", cell: (1, 1), tileset_columns: 1, \
             width: 3, height: 2, runs: [(y: 0, x: 1, len: 1, walkable: false, level: 0, ramp: false)], \
             art: [], ground: [(y: 0, x: 0, len: 3, id: {ground}), (y: 1, x: 0, len: 3, id: {ground})], props: [])"
        );
        crate::map_piece::parse_for_test(&text)
    }

    const RULES: &str = r#"(
        version: 1, seed: 7, slot: (3, 2), map_cells: 60, nodes_between: 1, regions_per_world: 2,
        reach_slots: 1.5, start: City, region_weights: {City: 1, Hunting: 3},
        biomes: [1, 2],
        pieces: [
            (map: "city1", kind: Region(City), biomes: [1]),
            (map: "hunt1", kind: Region(Hunting), biomes: [1]),
            (map: "node1", kind: Node, biomes: [1]),
            (map: "city2", kind: Region(City), biomes: [2]),
            (map: "hunt2", kind: Region(Hunting), biomes: [2]),
            (map: "node2", kind: Node, biomes: [2]),
        ],
    )"#;

    fn rules() -> GenRules {
        parse(RULES, |path| {
            Ok(piece(if path.ends_with('2') { 28 } else { 20 }))
        })
        .unwrap()
    }

    fn started() -> (GenWorld, TileMap) {
        let mut wg = GenWorld::new(rules(), 1.0);
        let mut map = wg.empty_map();
        wg.start(&mut map);
        (wg, map)
    }

    #[test]
    fn the_first_world_is_a_start_region_and_the_nodes_around_it() {
        let (wg, map) = started();
        assert_eq!(wg.slot_count(), 5);
        let center = wg.slot_rect(&map, (0, 0));
        let mid = (center.0 + center.1) * 0.5;
        assert_eq!(wg.describe(&map, mid), Some(("도시", 1)));
        // 둘레는 노드
        let east = wg.slot_rect(&map, (1, 0));
        assert_eq!(
            wg.describe(&map, (east.0 + east.1) * 0.5),
            Some(("노드", 1))
        );
        // 놓인 칸은 조각대로, 빈 곳은 막힘
        let b = wg.slot_base((0, 0));
        assert!(map.get(b).unwrap().walkable);
        assert!(!map.get(TileCoord::new(b.x + 1, b.y)).unwrap().walkable);
        assert!(
            !map.get(TileCoord::new(b.x - 4, b.y)).unwrap().walkable,
            "빈 곳은 막힘"
        );
        assert_eq!(wg.art.get(&b), Some(&crate::scene::ArtId::new(20)));
        // 플레이어는 걸을 수 있는 칸에 선다
        let spawn = wg.spawn_point(&map);
        assert!(map.get(map.world_to_tile(spawn)).unwrap().walkable);
    }

    #[test]
    fn slots_grow_out_of_view_one_at_a_time_within_reach_or_just_past_the_screen() {
        let (mut wg, mut map) = started();
        let player = wg.spawn_point(&map);
        // 화면이 플레이어 둘레만이면 손 닿는 곳·화면 둘레 띠의 빈 슬롯이 한 프레임에 하나씩 생긴다.
        let tiny = (player - Vec2::splat(0.5), player + Vec2::splat(0.5));
        assert_eq!(wg.grow(&mut map, player, tiny), 1);
        assert_eq!(wg.slot_count(), 6);
        let mut grown = 0;
        while wg.grow(&mut map, player, tiny) > 0 {
            grown += 1;
            assert!(grown < 100);
        }
        // reach 1.5 슬롯(가로 3칸 × 1.5 = 4.5m) — 그보다 먼 슬롯은 생기지 않는다(화면 띠도 그 안이다).
        let reach = 1.5 * 3.0;
        for s in wg.slots.keys() {
            let (min, max) = wg.slot_rect(&map, *s);
            assert!(player.clamp(min, max).distance(player) <= reach, "{s:?}");
        }
        assert!(!wg.slots.contains_key(&(4, 0)), "가로로 먼 슬롯");
    }

    /// 화면에 빈 슬롯(검은 월드 끝)이 보이면 그 프레임에 다 채운다 — 플레이어는 빈 곳을 보지 않는다.
    #[test]
    fn every_slot_on_screen_is_filled_before_drawing() {
        let (mut wg, mut map) = started();
        let player = wg.spawn_point(&map);
        // 슬롯 9×9 개쯤 덮는 넓은 화면.
        let wide = (player - Vec2::splat(12.0), player + Vec2::splat(9.0));
        let placed = wg.grow(&mut map, player, wide);
        assert!(placed > 20, "{placed}");
        // 화면에 닿는 슬롯 중 비어 있는 것이 없다.
        let (lo, hi) = (wg.slot_at(&map, wide.0), wg.slot_at(&map, wide.1));
        for i in lo.0..=hi.0 {
            for j in lo.1..=hi.1 {
                assert!(wg.slots.contains_key(&(i, j)), "빈 슬롯 {:?}", (i, j));
            }
        }
        // 맵 전체를 덮는 화면이어도 끝난다(맵 안 슬롯 수가 상한).
        let all = (map.origin(), map.origin() + Vec2::splat(60.0));
        wg.grow(&mut map, player, all);
        assert_eq!(wg.grow(&mut map, player, all), 0);
    }

    /// 초원 조각과 설원 조각이 맞닿으면 풀 칸의 그 변이 경계 그림으로 바뀐다 — 나중에 놓인 쪽이 이웃도 고친다.
    #[test]
    fn grass_next_to_snow_across_slots_gets_a_seam() {
        let text = RULES.replace(
            "        ],\n    )",
            "        ],\n        seams: [(base: [20], over: [28], first: 79)],\n    )",
        );
        let rules = parse(&text, |path| {
            Ok(piece(if path.ends_with('2') { 28 } else { 20 }))
        })
        .unwrap();
        let mut wg = GenWorld::new(rules, 1.0);
        let mut map = wg.empty_map();
        wg.start(&mut map); // 전부 초원 (월드 0)
        let b = wg.slot_base((1, 0));
        let east_edge = TileCoord::new(b.x + 2, b.y); // 슬롯 (1,0) 의 맨 오른쪽 칸
        assert_eq!(wg.art[&east_edge].raw(), 20, "아직 이웃이 없다");
        // 오른쪽에 설원 조각을 손으로 놓는다.
        let snow = wg
            .rules
            .pieces
            .iter()
            .position(|p| p.map == "node2")
            .unwrap();
        wg.worlds.push((2, 0));
        wg.apply(
            (2, 0),
            Slot {
                piece: snow,
                world: 1,
                bridge: None,
            },
            &mut map,
        );
        // +X 변이 눈 → 마스크 2 → 79 + 1
        assert_eq!(wg.art[&east_edge].raw(), 80);
        // 눈 칸은 그대로, 안쪽 풀 칸도 그대로
        assert_eq!(wg.art[&TileCoord::new(b.x + 3, b.y)].raw(), 28);
        assert_eq!(wg.art[&TileCoord::new(b.x + 1, b.y)].raw(), 20);
        // 되살려도 같다
        let save = wg.save();
        let mut again = GenWorld::new(
            parse(&text, |p| Ok(piece(if p.ends_with('2') { 28 } else { 20 }))).unwrap(),
            1.0,
        );
        let mut map2 = again.empty_map();
        again.restore(&save, &mut map2).unwrap();
        assert_eq!(again.art, wg.art);
    }

    /// 조각의 마커는 슬롯을 놓을 때 월드 자리로 쌓이고, 한 번 꺼내면 비워진다.
    #[test]
    fn piece_markers_are_queued_at_world_positions() {
        let with_markers = |_: &str| {
            Ok(crate::map_piece::parse_for_test(
                "(version: 1, name: \"p\", tileset: \"t.png\", cell: (1, 1), tileset_columns: 1, \
                 width: 3, height: 2, runs: [], art: [], \
                 markers: [(x: 2, y: 1, kind: Npc, actor: 11), \
                           (x: 0, y: 0, kind: Portal, level: \"dungeon\", to: (-15.0, 0.0))])",
            ))
        };
        let mut wg = GenWorld::new(parse(RULES, with_markers).unwrap(), 1.0);
        let mut map = wg.empty_map();
        wg.start(&mut map);
        let markers = wg.take_markers();
        assert_eq!(markers.len(), 10, "슬롯 다섯 × 마커 둘");
        let b = wg.slot_base((0, 0));
        let npc = map.tile_center(TileCoord::new(b.x + 2, b.y + 1));
        assert!(markers.iter().any(|(p, m)| *p == npc && m.actor == 11));
        assert!(wg.take_markers().is_empty());
        // 되살린 월드도 마커를 다시 쌓는다(유닛은 저장하지 않으니 다시 세운다).
        let save = wg.save();
        let mut again = GenWorld::new(parse(RULES, with_markers).unwrap(), 1.0);
        let mut map2 = again.empty_map();
        again.restore(&save, &mut map2).unwrap();
        assert_eq!(again.take_markers().len(), 10);
    }

    /// 리전이 `regions_per_world` 개 모이면 다음 리전은 새 월드 — 이웃과 다른 바이옴.
    #[test]
    fn a_full_world_hands_over_to_a_new_world_with_another_biome() {
        let (mut wg, mut map) = started();
        // 동쪽으로 걸어간다고 치고 슬롯을 차례로 놓는다.
        for i in 1..=8 {
            for j in -1..=1 {
                wg.place((i, j), &mut map);
            }
        }
        assert!(wg.world_count() >= 2, "월드 {:?}", wg.worlds);
        let first = wg.worlds[0].0;
        assert!(wg.worlds[1..].iter().any(|w| w.0 != first));
        // 새 월드의 조각은 그 바이옴의 것
        for slot in wg.slots.values() {
            let biome = wg.worlds[slot.world as usize].0;
            assert!(wg.rules.pieces[slot.piece].biomes.contains(&biome));
        }
    }

    #[test]
    fn a_saved_world_comes_back_identical() {
        let (mut wg, mut map) = started();
        for i in 1..=5 {
            wg.place((i, 0), &mut map);
        }
        let save = wg.save();
        let mut again = GenWorld::new(rules(), 1.0);
        let mut map2 = again.empty_map();
        again.restore(&save, &mut map2).unwrap();
        assert_eq!(again.slots, wg.slots);
        assert_eq!(again.art, wg.art);
        assert_eq!(map2.runs(), map.runs());
        // 이어서 놓으면 같은 난수로 같은 조각
        wg.place((6, 0), &mut map);
        again.place((6, 0), &mut map2);
        assert_eq!(again.slots, wg.slots);
        // 없는 조각을 가리키는 저장은 거절
        let mut bad = save.clone();
        bad.slots[0].1 = String::from("nope");
        let mut third = GenWorld::new(rules(), 1.0);
        let mut map3 = third.empty_map();
        assert!(third.restore(&bad, &mut map3).unwrap_err().contains("nope"));
    }

    #[test]
    fn rules_are_checked_before_play() {
        let wrong_size = parse(RULES, |_| {
            Ok(crate::map_piece::parse_for_test(
                "(version: 1, name: \"p\", tileset: \"t.png\", cell: (1, 1), tileset_columns: 1, \
                 width: 4, height: 2, runs: [], art: [])",
            ))
        });
        assert!(wrong_size.unwrap_err().contains("슬롯"));
        let no_start = parse(
            &RULES
                .replace("Region(City), biomes: [1]", "Region(Hunting), biomes: [1]")
                .replace("Region(City), biomes: [2]", "Region(Hunting), biomes: [2]"),
            |_| Ok(piece(20)),
        );
        assert!(no_start.unwrap_err().contains("시작 리전"));
    }

    /// 8×6 칸 조각 — 막힌 칸 없이 전부 지면 `ground`.
    fn big_piece(ground: u16) -> MapPiece {
        let rows: Vec<String> = (0..6)
            .map(|y| format!("(y: {y}, x: 0, len: 8, id: {ground})"))
            .collect();
        crate::map_piece::parse_for_test(&format!(
            "(version: 1, name: \"p\", tileset: \"t.png\", cell: (1, 1), tileset_columns: 1, \
             width: 8, height: 6, runs: [], art: [], ground: [{}], props: [])",
            rows.join(", ")
        ))
    }

    /// 노드 내용이 있는 규칙 — 들판(지면 20, 채집 블록 3 / 그림 120, 몬스터 100)·설원(28, 5 / 130, 101).
    const BRIDGE_RULES: &str = r#"(
        version: 1, seed: 3, slot: (8, 6), map_cells: 200, nodes_between: 1, regions_per_world: 1,
        reach_slots: 1.5, start: City, region_weights: {City: 1, Hunting: 3},
        biomes: [1, 2],
        pieces: [
            (map: "city1", kind: Region(City), biomes: [1]),
            (map: "hunt1", kind: Region(Hunting), biomes: [1]),
            (map: "node1", kind: Node, biomes: [1]),
            (map: "city2", kind: Region(City), biomes: [2]),
            (map: "hunt2", kind: Region(Hunting), biomes: [2]),
            (map: "node2", kind: Node, biomes: [2]),
        ],
        node: (gather: 4, monster_groups: 2, group_size: 3),
        content: {
            1: (ground: [20], gather: [(block: 3, prop: 120)], monsters: [(100, 1)]),
            2: (ground: [28], gather: [(block: 5, prop: 130)], monsters: [(101, 1)]),
        },
    )"#;

    fn bridge_world() -> (GenWorld, TileMap) {
        let rules = parse(BRIDGE_RULES, |p| {
            Ok(big_piece(if p.ends_with('2') { 28 } else { 20 }))
        })
        .unwrap();
        let mut wg = GenWorld::new(rules, 1.0);
        let mut map = wg.empty_map();
        wg.start(&mut map);
        // 게임처럼 놓인 슬롯 옆에서부터 — 슬롯 9×9 개쯤 덮는 화면.
        let player = wg.spawn_point(&map);
        let view = (
            player - Vec2::new(36.0, 27.0),
            player + Vec2::new(36.0, 27.0),
        );
        wg.grow(&mut map, player, view);
        (wg, map)
    }

    /// 노드의 첫 속성은 출발 리전의 바이옴, 둘째 속성은 그 너머 리전의 바이옴이 된다.
    #[test]
    fn a_node_bridges_its_start_biome_to_the_biome_of_the_next_region() {
        let (wg, _) = bridge_world();
        let mut crossings = 0;
        for (s, slot) in &wg.slots {
            let Some(b) = slot.bridge else { continue };
            if s.0.rem_euclid(2) == 1 && s.1.rem_euclid(2) == 1 {
                continue; // 모퉁이 노드는 옆 노드를 잇는다
            }
            let ends = [
                (s.0 - b.toward.0, s.1 - b.toward.1),
                (s.0 + b.toward.0, s.1 + b.toward.1),
            ];
            let biome = |p: &(i32, i32)| wg.slots.get(p).map(|r| wg.worlds[r.world as usize].0);
            if let Some(f) = biome(&ends[0]) {
                assert_eq!(f, b.from, "{s:?} 출발 쪽");
            }
            if let Some(t) = biome(&ends[1]) {
                assert_eq!(t, b.to, "{s:?} 도착 쪽");
            }
            if b.from != b.to {
                crossings += 1;
                assert!(b.other.is_some(), "두 바이옴 조각을 반씩");
            }
        }
        // regions_per_world 1 — 월드가 늘 차 있으니 노드는 반드시 다른 바이옴으로 건너간다.
        assert!(crossings > 4, "{crossings}");
    }

    /// 두 속성을 가진 노드는 지형이 반반이고, 채집물·몬스터가 그 칸 쪽 바이옴의 것이다.
    #[test]
    fn a_mixed_node_has_half_of_each_terrain_and_both_biomes_content() {
        let (mut wg, map) = bridge_world();
        let (s, b) = wg
            .slots
            .iter()
            .find_map(|(s, slot)| slot.bridge.filter(|b| b.from != b.to).map(|b| (*s, b)))
            .expect("섞인 노드");
        let base = wg.slot_base(s);
        let (mut from_cells, mut to_cells) = (0, 0);
        for y in 0..6 {
            for x in 0..8 {
                let at = TileCoord::new(base.x + x, base.y + y);
                let side_to = wg.on_to_side(s, &b, x, y);
                let ground = wg.base[&at].raw();
                let want = |biome: u16| if biome == 1 { 20 } else { 28 };
                if side_to {
                    to_cells += 1;
                    assert_eq!(ground, want(b.to));
                } else {
                    from_cells += 1;
                    assert_eq!(ground, want(b.from));
                }
                // 채집물 — 막힌 칸 + 블록 번호 + 그 쪽 바이옴의 그림
                if let Some(p) = wg.props.get(&at) {
                    let t = map.get(at).unwrap();
                    assert!(!t.walkable && !t.block.is_none());
                    let biome = if side_to { b.to } else { b.from };
                    let (block, prop) = if biome == 1 { (3, 120) } else { (5, 130) };
                    assert_eq!((t.block.0, p.raw()), (block, prop), "{x},{y}");
                }
            }
        }
        assert!(
            from_cells >= 12 && to_cells >= 12,
            "{from_cells}/{to_cells}"
        );
        // 몬스터 무리 둘 — 출발·도착 바이옴에서 하나씩.
        let (lo, hi) = (
            map.tile_center(base),
            map.tile_center(TileCoord::new(base.x + 7, base.y + 5)),
        );
        let here: Vec<u32> = wg
            .take_markers()
            .into_iter()
            .filter(|(p, _)| p.x >= lo.x && p.x <= hi.x && p.y >= lo.y && p.y <= hi.y)
            .map(|(_, m)| {
                assert_eq!(m.count, 3);
                m.actor
            })
            .collect();
        let actor = |biome: u16| if biome == 1 { 100 } else { 101 };
        assert!(
            here.contains(&actor(b.from)) && here.contains(&actor(b.to)),
            "{here:?}"
        );
    }

    /// 노드가 리전 자리를 미리 세므로 월드는 `regions_per_world` 를 넘지 않고, 그 안의 노드는 한 바이옴이다.
    #[test]
    fn worlds_stay_within_their_region_count() {
        let (mut wg, mut map) = started(); // regions_per_world 2
        let player = wg.spawn_point(&map);
        let wide = (player - Vec2::splat(15.0), player + Vec2::splat(15.0));
        wg.grow(&mut map, player, wide);
        let mut regions = vec![0; wg.worlds.len()];
        for (s, slot) in &wg.slots {
            if wg.is_region(*s) {
                regions[slot.world as usize] += 1;
            }
        }
        assert!(regions.iter().all(|n| *n <= 2), "{regions:?}");
        assert!(
            regions.iter().filter(|n| **n == 2).count() >= 3,
            "월드가 리전 둘까지 찬다 — {regions:?}"
        );
        // 다리를 건너는 노드는 다른 바이옴으로만 건너간다
        for slot in wg.slots.values() {
            if let Some(b) = slot.bridge {
                assert_eq!(wg.worlds[slot.world as usize].0, b.from);
            }
        }
    }

    /// 다리·정해 둔 리전·채집물까지 저장했다가 그대로 되살린다.
    #[test]
    fn bridges_come_back_identical() {
        let (wg, map) = bridge_world();
        let save = wg.save();
        assert!(!save.bridges.is_empty());
        let rules = parse(BRIDGE_RULES, |p| {
            Ok(big_piece(if p.ends_with('2') { 28 } else { 20 }))
        })
        .unwrap();
        let mut again = GenWorld::new(rules, 1.0);
        let mut map2 = again.empty_map();
        again.restore(&save, &mut map2).unwrap();
        assert_eq!(again.slots, wg.slots);
        assert_eq!(again.art, wg.art);
        assert_eq!(again.props, wg.props);
        assert_eq!(again.planned, wg.planned);
        assert_eq!(map2.runs(), map.runs());
    }

    /// 내장 규칙은 읽힌다 (조각 파일은 WorldCanvas 빌드 결과라 여기서는 크기만 맞는 가짜로).
    #[test]
    fn the_embedded_rules_parse() {
        let f: GenFile = ron::from_str(crate::fixture::text("data/worldgen.ron")).unwrap();
        assert_eq!(f.version, 1);
        assert!(!f.pieces.is_empty());
    }
}
