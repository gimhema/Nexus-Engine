//! 편집 상태 — 선택, 드래그, 스냅, 언두/리두.
//!
//! UI 는 [`PointerInput`] / [`InspectorEdit`] 같은 "무슨 일이 있었는가"만 넘기고,
//! 씬을 실제로 바꾸는 것은 전부 이 모듈이다. 그래서 egui 없이 테스트할 수 있다.
//!
//! # 언두 단위
//!
//! - 뷰포트 드래그 한 번 = 1 스텝 (누를 때 원래 값을 잡아 두고, 뗄 때 기록)
//! - 인스펙터 값 편집 한 번 = 1 스텝 (드래그가 끝나거나 입력칸 포커스를 잃을 때 기록)
//! - 추가·삭제 한 번 = 1 스텝 (여러 개를 지워도 하나)
//! - 움직이지 않은 클릭, 박스 선택은 기록하지 않는다 — 선택은 편집이 아니다

use core::f32::consts::PI;

use std::collections::BTreeMap;

use nexus_core::{Entity, Vec2, units};
use nexus_sim::{Tile, TileCoord};

use crate::scene::{
    ActorId, ArtId, Handle, Item, ItemKind, MAX_SPAWN_COUNT, MAX_SPAWN_RADIUS, OverrideEdit,
    Overrides, Pick, PortalLink, Scene, SpawnArea, Target, ZoneBounds,
};
use crate::terrain::ArtKind;

/// 뷰포트에서 포인터가 무슨 일을 하는가.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum Tool {
    /// 마커·존을 고르고 옮긴다.
    #[default]
    Select,
    /// 타일 **규칙**(걷기·레벨·경사로)을 칠한다.
    PaintTile,
    /// 타일 **그림**(지형 아트·건물)을 칠한다. 규칙은 건드리지 않는다.
    PaintArt,
}

/// 언두 기록 상한. 오래된 것부터 버린다.
const HISTORY_LIMIT: usize = 256;

/// 한 프레임에 이어 칠할 최대 칸 수. 포인터가 화면 밖에서 튀어 들어와도 폭주하지 않게.
const PAINT_MAX_STEPS: f32 = 512.0;

/// Ctrl 회전 스냅 간격 — 15°.
pub(crate) const ROTATE_SNAP: f32 = PI / 12.0;
/// 복제한 마커를 원본에서 옮기는 거리 (m) — 화면 오른쪽 아래로, 겹쳐 보이지 않게.
pub(crate) const DUPLICATE_OFFSET: Vec2 = Vec2::new(1.0, -1.0);

/// 되돌릴 수 있는 편집 하나.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Command {
    /// 대상별 (원래 위치, 새 위치).
    MoveItems(Vec<(Entity, Vec2, Vec2)>),
    /// 대상별 (원래 방향, 새 방향). 라디안.
    RotateItems(Vec<(Entity, f32, f32)>),
    /// 위치와 방향을 함께 — 무리 회전 (Shift + 회전 손잡이). `(마커, 원래 위치, 원래 방향, 새 위치, 새 방향)`.
    TransformItems(Vec<(Entity, Vec2, f32, Vec2, f32)>),
    /// (목록 위치, 항목). 위치 오름차순.
    AddItems(Vec<(usize, Item)>),
    /// (원래 목록 위치, 항목). 위치 오름차순.
    RemoveItems(Vec<(usize, Item)>),
    SetZone {
        from: ZoneBounds,
        to: ZoneBounds,
    },
    /// 칠하기 한 번(누름→뗌)이 통째로 한 스텝이다. `(좌표, 원래, 새것)`.
    PaintTiles(Vec<(TileCoord, Tile, Tile)>),
    /// 액터 타입 바꾸기. `(마커, 원래, 새것)`.
    SetActors(Vec<(Entity, ActorId, ActorId)>),
    /// 마커별 수치 덮어쓰기 (P1-4). `(마커, 원래, 새것)`.
    SetOverrides(Vec<(Entity, Overrides, Overrides)>),
    /// 스폰 영역 (마리 수·반경). `(마커, 원래, 새것)`.
    SetSpawn(Vec<(Entity, SpawnArea, SpawnArea)>),
    /// 그림 칠하기 한 번(누름→뗌). `(좌표, 원래, 새것)`. `kind` 가 어느 층인지 정한다.
    PaintArt {
        kind: ArtKind,
        edits: Vec<(TileCoord, ArtId, ArtId)>,
    },
    /// 포털 목적지 (R6). 숫자를 끄는 동안은 한 스텝으로 모은다.
    SetPortal {
        entity: Entity,
        from: PortalLink,
        to: PortalLink,
    },
}

impl Command {
    fn apply(&self, scene: &mut Scene) {
        match self {
            Self::MoveItems(moves) => {
                for &(e, _, to) in moves {
                    if let Some(item) = scene.item_mut(e) {
                        item.pos = to;
                    }
                }
            }
            Self::RotateItems(turns) => {
                set_headings(scene, turns.iter().map(|&(e, _, to)| (e, to)))
            }
            Self::TransformItems(edits) => {
                for &(e, _, _, pos, heading) in edits {
                    if let Some(item) = scene.item_mut(e) {
                        item.pos = pos;
                        item.orientation = heading;
                    }
                }
            }
            Self::AddItems(items) => insert_all(scene, items),
            Self::RemoveItems(items) => remove_all(scene, items),
            Self::SetZone { to, .. } => scene.zone = *to,
            Self::PaintTiles(edits) => {
                for &(at, _, to) in edits {
                    scene.tiles.set(at, to);
                }
            }
            Self::SetActors(edits) => set_actors(scene, edits.iter().map(|&(e, _, to)| (e, to))),
            Self::SetOverrides(edits) => {
                set_overrides(scene, edits.iter().map(|&(e, _, to)| (e, to)))
            }
            Self::SetSpawn(edits) => set_spawns(scene, edits.iter().map(|&(e, _, to)| (e, to))),
            Self::PaintArt { kind, edits } => {
                for &(at, _, to) in edits {
                    set_art(scene, *kind, at, to);
                }
            }
            Self::SetPortal { entity, to, .. } => {
                if let Some(item) = scene.item_mut(*entity) {
                    item.portal = to.clone();
                }
            }
        }
    }

    fn revert(&self, scene: &mut Scene) {
        match self {
            Self::MoveItems(moves) => {
                for &(e, from, _) in moves {
                    if let Some(item) = scene.item_mut(e) {
                        item.pos = from;
                    }
                }
            }
            Self::RotateItems(turns) => {
                set_headings(scene, turns.iter().map(|&(e, from, _)| (e, from)));
            }
            Self::TransformItems(edits) => {
                for &(e, pos, heading, _, _) in edits {
                    if let Some(item) = scene.item_mut(e) {
                        item.pos = pos;
                        item.orientation = heading;
                    }
                }
            }
            Self::AddItems(items) => remove_all(scene, items),
            Self::RemoveItems(items) => insert_all(scene, items),
            Self::SetZone { from, .. } => scene.zone = *from,
            Self::PaintTiles(edits) => {
                for &(at, from, _) in edits {
                    scene.tiles.set(at, from);
                }
            }
            Self::SetActors(edits) => {
                set_actors(scene, edits.iter().map(|&(e, from, _)| (e, from)))
            }
            Self::SetOverrides(edits) => {
                set_overrides(scene, edits.iter().map(|&(e, from, _)| (e, from)))
            }
            Self::SetSpawn(edits) => set_spawns(scene, edits.iter().map(|&(e, from, _)| (e, from))),
            Self::PaintArt { kind, edits } => {
                for &(at, from, _) in edits {
                    set_art(scene, *kind, at, from);
                }
            }
            Self::SetPortal { entity, from, .. } => {
                if let Some(item) = scene.item_mut(*entity) {
                    item.portal = from.clone();
                }
            }
        }
    }

    fn is_noop(&self) -> bool {
        match self {
            Self::MoveItems(moves) => moves.iter().all(|&(_, from, to)| from == to),
            Self::RotateItems(turns) => turns.iter().all(|&(_, from, to)| from == to),
            Self::TransformItems(edits) => edits
                .iter()
                .all(|&(_, p0, h0, p1, h1)| p0 == p1 && h0 == h1),
            Self::AddItems(items) | Self::RemoveItems(items) => items.is_empty(),
            Self::SetZone { from, to } => from == to,
            Self::PaintTiles(edits) => edits.is_empty(),
            Self::SetActors(edits) => edits.iter().all(|&(_, from, to)| from == to),
            Self::SetOverrides(edits) => edits.iter().all(|(_, from, to)| from == to),
            Self::SetSpawn(edits) => edits.iter().all(|(_, from, to)| from == to),
            Self::PaintArt { edits, .. } => edits.is_empty(),
            Self::SetPortal { from, to, .. } => from == to,
        }
    }

    /// 사람이 읽을 요약 (메뉴·상태 바용).
    pub(crate) fn describe(&self) -> String {
        let count = |n: usize, verb: &str| {
            if n == 1 {
                String::from(verb)
            } else {
                format!("{n}개 {verb}")
            }
        };
        match self {
            Self::MoveItems(moves) => count(moves.len(), "이동"),
            Self::RotateItems(turns) => count(turns.len(), "회전"),
            Self::TransformItems(edits) => count(edits.len(), "무리 회전"),
            Self::AddItems(items) => match items.as_slice() {
                [(_, item)] => format!("{} 추가", item.name),
                _ => count(items.len(), "추가"),
            },
            Self::RemoveItems(items) => match items.as_slice() {
                [(_, item)] => format!("{} 삭제", item.name),
                _ => count(items.len(), "삭제"),
            },
            Self::SetZone { .. } => String::from("존 경계 변경"),
            Self::PaintTiles(edits) => count(edits.len(), "타일 칠하기"),
            Self::SetActors(edits) => count(edits.len(), "액터 타입 변경"),
            Self::SetOverrides(edits) => count(edits.len(), "수치 덮어쓰기"),
            Self::SetSpawn(edits) => count(edits.len(), "스폰 영역 변경"),
            Self::PaintArt { kind, edits } => count(
                edits.len(),
                match kind {
                    ArtKind::Ground => "지면 칠하기",
                    ArtKind::Prop => "오브젝트 놓기",
                },
            ),
            Self::SetPortal { .. } => String::from("포털 목적지 변경"),
        }
    }
}

/// 두 칸을 모서리로 하는 사각형 안의 모든 칸 — 어느 방향으로 끌었든 같다.
///
/// 한 변이 타일맵보다 크면 칠하는 쪽이 맵 밖 칸을 거른다. 사각형은 행 우선으로 돌려준다.
fn rect_cells(a: TileCoord, b: TileCoord) -> Vec<TileCoord> {
    let (x0, x1) = (a.x.min(b.x), a.x.max(b.x));
    let (y0, y1) = (a.y.min(b.y), a.y.max(b.y));
    (y0..=y1)
        .flat_map(|y| (x0..=x1).map(move |x| TileCoord::new(x, y)))
        .collect()
}

/// 층을 고른다. 지면과 오브젝트는 좌표만 공유하는 별개의 맵이다.
fn layer_mut(scene: &mut Scene, kind: ArtKind) -> &mut crate::terrain::ArtLayer {
    match kind {
        ArtKind::Ground => &mut scene.art,
        ArtKind::Prop => &mut scene.props,
    }
}

fn layer(scene: &Scene, kind: ArtKind) -> &crate::terrain::ArtLayer {
    match kind {
        ArtKind::Ground => &scene.art,
        ArtKind::Prop => &scene.props,
    }
}

/// 칸의 그림을 바꾼다. "없음"은 **항목을 지운다** — 칠하지 않은 칸을 들고 있으면
/// 저장 파일이 부풀고 화면 훑기도 느려진다.
fn set_art(scene: &mut Scene, kind: ArtKind, at: TileCoord, id: ArtId) {
    if id.is_none() {
        layer_mut(scene, kind).remove(&at);
    } else {
        layer_mut(scene, kind).insert(at, id);
    }
}

fn set_actors(scene: &mut Scene, actors: impl Iterator<Item = (Entity, ActorId)>) {
    for (e, actor) in actors {
        if let Some(item) = scene.item_mut(e) {
            item.actor = actor;
        }
    }
}

fn set_spawns(scene: &mut Scene, values: impl Iterator<Item = (Entity, SpawnArea)>) {
    for (e, spawn) in values {
        if let Some(item) = scene.item_mut(e) {
            item.spawn = spawn;
        }
    }
}

fn set_overrides(scene: &mut Scene, values: impl Iterator<Item = (Entity, Overrides)>) {
    for (e, overrides) in values {
        if let Some(item) = scene.item_mut(e) {
            item.overrides = overrides;
        }
    }
}

/// 복제본 번호를 뗀 이름 — `슬라임 (2)` → `슬라임`. 복사본을 또 복제해도 `슬라임 (3)` 이 되게.
fn base_name(name: &str) -> &str {
    if let Some(open) = name.rfind(" (")
        && let Some(num) = name[open + 2..].strip_suffix(')')
        && !num.is_empty()
        && num.chars().all(|c| c.is_ascii_digit())
    {
        return &name[..open];
    }
    name
}

fn set_headings(scene: &mut Scene, headings: impl Iterator<Item = (Entity, f32)>) {
    for (e, heading) in headings {
        if let Some(item) = scene.item_mut(e) {
            item.orientation = heading;
        }
    }
}

/// 위치 오름차순으로 넣는다 — 앞쪽이 먼저 자리를 잡아야 뒤쪽 위치가 맞는다.
fn insert_all(scene: &mut Scene, items: &[(usize, Item)]) {
    for (index, item) in items {
        scene.insert(*index, item.clone());
    }
}

/// 위치 내림차순으로 뺀다 — 뒤쪽부터 빼야 앞쪽 위치가 흔들리지 않는다.
fn remove_all(scene: &mut Scene, items: &[(usize, Item)]) {
    for (_, item) in items.iter().rev() {
        scene.remove(item.entity);
    }
}

/// 언두/리두 스택.
///
/// 기록마다 **고유 번호**를 붙인다. 씬의 "지금 상태" 는 언두 스택 맨 위의 번호다
/// ([`state_id`](Self::state_id)) — 저장할 때 이 번호를 적어 두면, 언두로 저장 시점에
/// 되돌아왔을 때도 "저장 안 됨" 이 풀린다. 편집 횟수를 세는 방식으로는 이것이 안 된다.
#[derive(Debug, Default)]
pub(crate) struct History {
    undo: Vec<(u64, Command)>,
    redo: Vec<(u64, Command)>,
    /// 마지막으로 발급한 번호.
    last_id: u64,
    /// 언두 스택이 비었을 때의 상태 번호. 상한 때문에 버린 기록이 있으면 그 번호가 된다.
    base_id: u64,
}

impl History {
    /// 기록된 칠하기의 칸 좌표를 민다 — 타일맵이 음수 쪽으로 늘었을 때.
    fn shift_tiles(&mut self, (dx, dy): (i32, i32)) {
        let at = |c: TileCoord| TileCoord::new(c.x + dx, c.y + dy);
        for (_, cmd) in self.undo.iter_mut().chain(self.redo.iter_mut()) {
            match cmd {
                Command::PaintTiles(edits) => edits.iter_mut().for_each(|e| e.0 = at(e.0)),
                Command::PaintArt { edits, .. } => edits.iter_mut().for_each(|e| e.0 = at(e.0)),
                _ => {}
            }
        }
    }

    /// 이미 씬에 적용된 편집을 기록한다. 아무것도 바뀌지 않았으면 무시한다.
    fn record(&mut self, cmd: Command) {
        if cmd.is_noop() {
            return;
        }
        self.last_id += 1;
        self.redo.clear();
        self.undo.push((self.last_id, cmd));
        if self.undo.len() > HISTORY_LIMIT {
            let (dropped, _) = self.undo.remove(0);
            self.base_id = dropped;
        }
    }

    /// 지금 씬 상태의 번호. 같은 번호면 같은 편집 상태다.
    pub(crate) fn state_id(&self) -> u64 {
        self.undo.last().map_or(self.base_id, |(id, _)| *id)
    }

    pub(crate) fn undo_label(&self) -> Option<String> {
        self.undo.last().map(|(_, c)| c.describe())
    }

    pub(crate) fn redo_label(&self) -> Option<String> {
        self.redo.last().map(|(_, c)| c.describe())
    }
}

/// 한 프레임의 뷰포트 포인터 상태. 좌표는 모두 월드 단위.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PointerInput {
    /// 포인터 위치. 드래그 중에는 뷰포트 밖이어도 들어온다.
    pub(crate) world: Option<Vec2>,
    /// 포인터 위치 — **뷰포트 픽셀, 좌상단 원점** (HUD 와 같은 좌표계, P6).
    pub(crate) screen: Option<Vec2>,
    /// 뷰포트 위에서 왼쪽 버튼이 이번 프레임에 눌렸다.
    pub(crate) pressed: bool,
    /// 포인터가 뷰포트 위에 있다 (패널에 가려지지 않음). 아니면 호버를 계산하지 않는다.
    pub(crate) over_viewport: bool,
    /// 왼쪽 버튼이 이번 프레임에 떼어졌다 (위치 무관).
    pub(crate) released: bool,
    /// Shift — 선택에 더하기/빼기.
    pub(crate) additive: bool,
    /// Ctrl — 그리드 스냅 / 회전 15° 스냅.
    pub(crate) snap: bool,
    /// 화면 1픽셀의 월드 길이 (m). 피킹 허용 오차·마커 최소 크기 계산에 쓴다.
    pub(crate) px: f32,
    /// 스냅 간격 (m, 보통 현재 그리드 간격).
    pub(crate) grid: f32,
}

/// 인스펙터에서 값을 바꿨다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum InspectorEdit {
    ItemPos {
        entity: Entity,
        pos: Vec2,
        /// 이번 편집이 끝났다 (드래그 종료·포커스 상실) — 언두에 기록할 시점.
        finished: bool,
    },
    /// 방향 (라디안). 저장 전에 `[0, 2π)` 로 정규화한다.
    ItemHeading {
        entity: Entity,
        heading: f32,
        finished: bool,
    },
    Zone {
        bounds: ZoneBounds,
        finished: bool,
    },
    /// 액터 타입 바꾸기 — 드롭다운은 한 번에 끝나므로 `finished` 가 없다.
    ///
    /// 선택한 마커 **전부**에 적용한다 (여러 개를 한 번에 바꾸는 것이 저작에 편하다).
    ItemActor {
        actor: ActorId,
    },
    /// 수치 덮어쓰기 한 항목 (P1-4). 선택한 마커 **전부**에 적용한다 — 액터 타입과 같은 규칙.
    /// 숫자는 끌면서 바뀌므로 `finished` 때 한 스텝으로 기록한다.
    ItemOverride {
        edit: OverrideEdit,
        finished: bool,
    },
    /// 스폰 영역 한 항목. 고른 마커 중 **플레이어 스폰이 아닌 것 전부**에 적용한다.
    ItemSpawn {
        edit: SpawnEdit,
        finished: bool,
    },
}

/// 스폰 영역의 한 항목.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum SpawnEdit {
    Count(u32),
    Radius(f32),
}

/// 진행 중인 뷰포트 드래그.
#[derive(Clone, Debug)]
enum Drag {
    Items {
        anchor: Entity,
        start_cursor: Vec2,
        originals: Vec<(Entity, Vec2)>,
    },
    /// 회전 손잡이 끌기 — `entity` 는 잡은 마커, `originals` 는 고른 마커 전부의 원래 방향.
    /// 잡은 마커가 커서를 향하고, 나머지는 같은 각도만큼 함께 돈다.
    Rotate {
        entity: Entity,
        originals: Vec<(Entity, f32)>,
        /// Shift 로 잡았으면 **무리째** — 위치도 무리 중심을 축으로 돈다.
        orbit: Option<Orbit>,
    },
    Zone {
        handle: Handle,
        original: ZoneBounds,
    },
    /// 빈 곳에서 시작한 박스 선택. `base` 는 시작 시점의 선택 (Shift 면 유지, 아니면 비움).
    Box {
        start: Vec2,
        current: Vec2,
        base: Vec<Target>,
    },
}

/// 진행 중인 인스펙터 편집의 원래 값.
#[derive(Clone, Debug)]
enum LiveEdit {
    ItemPos(Entity, Vec2),
    /// 덮어쓴 값을 끌어 바꾸는 동안 — 고른 마커별 원래 값.
    Overrides(Vec<(Entity, Overrides)>),
    /// 스폰 영역을 끌어 바꾸는 동안 — 고른 마커별 원래 값.
    Spawn(Vec<(Entity, SpawnArea)>),
    ItemHeading(Entity, f32),
    Zone(ZoneBounds),
    /// 포털 목적지를 끌어 바꾸는 동안 — 원래 값.
    Portal(Entity, PortalLink),
}

/// 편집 상태 전체.
#[derive(Debug, Default)]
pub(crate) struct Editing {
    /// 선택 순서를 유지한다 (첫 항목이 기준).
    selection: Vec<Target>,
    history: History,
    drag: Option<Drag>,
    live: Option<LiveEdit>,
    tool: Tool,
    /// 칠하기용 붓.
    brush: Tile,
    /// 칠하는 중이면 `Some`. 칸마다 **맨 처음 값**을 기억해 둔다 —
    /// 같은 칸을 여러 번 지나가도 언두가 원래대로 돌아가도록.
    ///
    /// 순서가 고정된 맵을 쓴다. `HashMap` 이면 언두 기록 순서가 실행마다 달라져
    /// 테스트가 불안정해진다.
    stroke: Option<BTreeMap<TileCoord, Tile>>,
    /// 그림 칠하기용 붓 — `data/terrain.ron` 의 번호. 기본은 "없음"(지우개).
    art_brush: ArtId,
    /// 붓이 어느 층을 칠하는가. 지면과 오브젝트는 다른 층이라 **지우개도 층을 골라야** 한다
    /// (건물만 지우고 지면은 남기는 것이 보통이다).
    art_layer: ArtKind,
    /// 그림 칠하기 진행 중이면 `Some`. [`Editing::stroke`] 와 같은 이유로 맨 처음 값을 기억한다.
    art_stroke: Option<BTreeMap<TileCoord, ArtId>>,
    /// 직전 칠하기 지점. 두 지점 사이를 이어 칠하는 데 쓴다.
    paint_last: Option<Vec2>,
    /// 붓 모양 — 타일·그림 칠하기가 같이 쓴다 (P4-4).
    brush_shape: BrushShape,
    /// 붓 반지름 (칸). 0 = 한 칸, 1 = 3×3, … [`MAX_BRUSH_RADIUS`] 까지. 붓 모양일 때만 쓴다.
    brush_radius: u8,
    /// 스포이드 — 켜 두면 **다음 누름**이 칠하지 않고 그 칸의 값을 붓으로 집는다 (한 번 쓰면 꺼진다).
    eyedropper: bool,
    /// 사각형 칠하기의 누른 칸 / 지금 칸. 누르고 있는 동안만 `Some`.
    rect_anchor: Option<TileCoord>,
    rect_current: Option<TileCoord>,
}

/// 붓 모양 (P4-4).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum BrushShape {
    /// 누르고 끄는 동안 지나간 칸을 칠한다. 반지름만큼 넓게.
    #[default]
    Stroke,
    /// 누른 칸과 뗀 칸을 모서리로 하는 사각형을 **뗄 때 한 번에** 칠한다.
    Rect,
}

/// 붓 반지름 상한 — 7×7. 넓은 지형은 사각형 칠하기가 낫다.
pub(crate) const MAX_BRUSH_RADIUS: u8 = 3;

impl Editing {
    pub(crate) fn selection(&self) -> &[Target] {
        &self.selection
    }

    pub(crate) fn is_selected(&self, target: Target) -> bool {
        self.selection.contains(&target)
    }

    pub(crate) fn history(&self) -> &History {
        &self.history
    }

    pub(crate) fn tool(&self) -> Tool {
        self.tool
    }

    pub(crate) fn set_tool(&mut self, tool: Tool) {
        self.tool = tool;
    }

    pub(crate) fn brush(&self) -> Tile {
        self.brush
    }

    pub(crate) fn set_brush(&mut self, brush: Tile) {
        self.brush = brush;
    }

    pub(crate) fn art_brush(&self) -> ArtId {
        self.art_brush
    }

    pub(crate) fn art_layer(&self) -> ArtKind {
        self.art_layer
    }

    /// 붓을 바꾼다. `kind` 는 그 번호가 속한 층 (`data/terrain.ron` 이 정한다).
    pub(crate) fn set_art_brush(&mut self, id: ArtId, kind: ArtKind) {
        self.art_brush = id;
        self.art_layer = kind;
    }

    /// 칠하는 중인가. 진행 중에는 언두·삭제 같은 다른 편집을 막는다.
    pub(crate) fn is_painting(&self) -> bool {
        self.stroke.is_some() || self.art_stroke.is_some()
    }

    pub(crate) fn brush_shape(&self) -> BrushShape {
        self.brush_shape
    }

    pub(crate) fn brush_radius(&self) -> u8 {
        self.brush_radius
    }

    pub(crate) fn eyedropper(&self) -> bool {
        self.eyedropper
    }

    /// 붓 모양·크기를 바꾼다. 칠하는 도중에는 바꾸지 않는다 — 한 획이 두 모양으로 섞인다.
    pub(crate) fn set_brush_shape(&mut self, shape: BrushShape, radius: u8) {
        if self.is_painting() {
            return;
        }
        self.brush_shape = shape;
        self.brush_radius = radius.min(MAX_BRUSH_RADIUS);
    }

    /// 스포이드를 켜거나 끈다. 칠하는 도중에는 켜지 않는다.
    pub(crate) fn set_eyedropper(&mut self, on: bool) {
        if on && self.is_painting() {
            return;
        }
        self.eyedropper = on;
    }

    /// 스포이드가 켜져 있고 이번 입력이 뷰포트 누름이면 그 칸을 돌려주고 스포이드를 끈다.
    ///
    /// 켜져 있는 동안의 다른 입력(이동·뗌)은 칠하지 않고 삼킨다 — 누르기 전에 칠해지면 안 된다.
    /// 집는 것은 **편집이 아니다** (언두에 남지 않는다).
    fn take_eyedropper(&mut self, scene: &Scene, p: &PointerInput) -> Option<TileCoord> {
        if !self.eyedropper {
            return None;
        }
        let world = p.world.filter(|_| p.pressed && p.over_viewport)?;
        self.eyedropper = false;
        Some(scene.tiles.world_to_tile(world))
    }

    /// 사각형 칠하기를 끄는 중이면 그 사각형의 두 모서리 칸 — 미리보기용.
    pub(crate) fn brush_preview(&self) -> Option<(TileCoord, TileCoord)> {
        match (self.rect_anchor, self.rect_current) {
            (Some(a), Some(b)) => Some((a, b)),
            _ => None,
        }
    }

    /// 이번 포인터 입력으로 붓이 닿는 칸들 — 모양·크기가 반영된다.
    ///
    /// - **붓**: 지나간 칸마다 반지름만큼의 정사각형.
    /// - **사각형**: 끄는 동안에는 모서리만 기억하고(미리보기) **뗄 때 한 번에** 돌려준다.
    ///   뗀 곳이 뷰포트 밖이어도 마지막으로 본 칸까지 칠한다.
    fn brush_cells(&mut self, scene: &Scene, p: &PointerInput) -> Vec<TileCoord> {
        match self.brush_shape {
            BrushShape::Stroke => {
                let Some(world) = p.world.filter(|_| p.over_viewport) else {
                    return Vec::new();
                };
                let r = i32::from(self.brush_radius);
                let mut cells = std::collections::BTreeSet::new();
                for c in self.stroke_cells(scene, world) {
                    for dy in -r..=r {
                        for dx in -r..=r {
                            cells.insert(TileCoord::new(c.x + dx, c.y + dy));
                        }
                    }
                }
                cells.into_iter().collect()
            }
            BrushShape::Rect => {
                if let Some(world) = p.world.filter(|_| p.over_viewport) {
                    let at = scene.tiles.world_to_tile(world);
                    if p.pressed {
                        self.rect_anchor = Some(at);
                    }
                    if self.rect_anchor.is_some() {
                        self.rect_current = Some(at);
                    }
                }
                if !p.released {
                    return Vec::new();
                }
                let (Some(a), Some(b)) = (self.rect_anchor.take(), self.rect_current.take()) else {
                    return Vec::new();
                };
                rect_cells(a, b)
            }
        }
    }

    /// 직전 지점부터 `world` 까지 지나가는 칸들. 칠하기 두 종류가 같이 쓴다.
    ///
    /// 한 프레임에 포인터가 여러 칸을 건너뛰면(빠른 드래그, 스크립트 입력) 사이가 비어
    /// 점선이 되므로 **사이를 이어** 칠한다.
    fn stroke_cells(&mut self, scene: &Scene, world: Vec2) -> Vec<TileCoord> {
        let from = self.paint_last.unwrap_or(world);
        let delta = world - from;
        let step = scene.tiles.tile_size().max(f32::EPSILON) * 0.5;
        let steps = (delta.length() / step).ceil().clamp(1.0, PAINT_MAX_STEPS) as u32;
        self.paint_last = Some(world);

        (0..=steps)
            .map(|i| {
                scene
                    .tiles
                    .world_to_tile(from + delta * (i as f32 / steps as f32))
            })
            .collect()
    }

    /// 지형 그림 칠하기 — [`Tool::PaintArt`] 일 때 포인터 입력을 받는다.
    ///
    /// 타일 **규칙은 건드리지 않는다.** 건물을 놓아도 막히는 칸은 저작자가 따로 칠한다
    /// (`crate::terrain` 머리 주석 참고).
    pub(crate) fn paint_art_pointer(&mut self, scene: &mut Scene, p: &PointerInput) {
        // 그림 층을 가진 맵 조각(아이소) — 그림은 WorldCanvas 원본이 정한다. 칠해도 저장되지 않으므로 받지 않는다.
        if scene.map.as_ref().is_some_and(|m| m.owns_art) {
            return;
        }
        // 스포이드: 오브젝트가 있으면 오브젝트를, 없으면 지면을 집는다 (보이는 쪽 우선).
        if let Some(at) = self.take_eyedropper(scene, p) {
            if let Some(&id) = scene.props.get(&at) {
                self.set_art_brush(id, ArtKind::Prop);
            } else if let Some(&id) = scene.art.get(&at) {
                self.set_art_brush(id, ArtKind::Ground);
            }
            return;
        }
        if p.pressed && p.over_viewport {
            self.art_stroke = Some(BTreeMap::new());
            self.paint_last = None;
        }
        if self.art_stroke.is_some() {
            let (brush, kind) = (self.art_brush, self.art_layer);
            for at in self.brush_cells(scene, p) {
                // 타일맵 밖은 칠하지 않는다 — 저장 파일이 타일맵 범위를 기준으로 묶인다.
                if scene.tiles.get(at).is_none() {
                    continue;
                }
                let before = layer(scene, kind).get(&at).copied().unwrap_or(ArtId::NONE);
                if let Some(stroke) = self.art_stroke.as_mut() {
                    stroke.entry(at).or_insert(before);
                }
                set_art(scene, kind, at, brush);
            }
        }
        if p.released
            && let Some(stroke) = self.art_stroke.take()
        {
            self.paint_last = None;
            let kind = self.art_layer;
            let edits: Vec<_> = stroke
                .into_iter()
                .filter_map(|(at, before)| {
                    let after = layer(scene, kind).get(&at).copied().unwrap_or(ArtId::NONE);
                    (before != after).then_some((at, before, after))
                })
                .collect();
            self.history.record(Command::PaintArt { kind, edits });
        }
    }

    /// 타일 칠하기 — [`Tool::PaintTile`] 일 때 포인터 입력을 받는다.
    ///
    /// 누름→끌기→뗌 한 번이 **언두 한 스텝**이다. 칸 하나를 여러 번 지나가도
    /// 기록은 하나로 남는다.
    pub(crate) fn paint_pointer(&mut self, scene: &mut Scene, p: &PointerInput) {
        // 맵 조각 존 — 칸은 WorldCanvas 원본이 정한다. 칠해도 저장되지 않으므로 받지 않는다.
        if scene.map.is_some() {
            return;
        }
        if let Some(at) = self.take_eyedropper(scene, p) {
            if let Some(tile) = scene.tiles.get(at) {
                self.brush = tile;
            }
            return;
        }
        if p.pressed && p.over_viewport {
            self.stroke = Some(BTreeMap::new());
            self.paint_last = None;
        }
        if self.stroke.is_some() {
            let brush = self.brush;
            for at in self.brush_cells(scene, p) {
                if let Some(before) = scene.tiles.get(at) {
                    // 이 칸의 **맨 처음** 값만 남긴다 — 같은 칸을 여러 번 지나가도
                    // 언두가 원래대로 돌아가도록.
                    if let Some(stroke) = self.stroke.as_mut() {
                        stroke.entry(at).or_insert(before);
                    }
                    scene.tiles.set(at, brush);
                }
            }
        }
        if p.released
            && let Some(stroke) = self.stroke.take()
        {
            self.paint_last = None;
            let edits: Vec<_> = stroke
                .into_iter()
                .filter_map(|(at, before)| {
                    let after = scene.tiles.get(at)?;
                    (before != after).then_some((at, before, after))
                })
                .collect();
            // 값이 그대로면 기록하지 않는다 — 같은 붓으로 덧칠한 경우.
            self.history.record(Command::PaintTiles(edits));
        }
    }

    pub(crate) fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// 회전 핸들을 보일 마커 — 고른 마커 전부 (여럿이면 함께 돈다).
    pub(crate) fn rotatable(&self) -> Vec<Entity> {
        self.selection
            .iter()
            .filter_map(|t| match t {
                Target::Item(e) => Some(*e),
                Target::Zone => None,
            })
            .collect()
    }

    /// 진행 중인 박스 선택 사각형 (min, max). 그리기용.
    pub(crate) fn box_rect(&self) -> Option<(Vec2, Vec2)> {
        match &self.drag {
            Some(Drag::Box { start, current, .. }) => {
                Some((start.min(*current), start.max(*current)))
            }
            _ => None,
        }
    }

    /// 선택을 바꾼다. `additive` 면 토글, 아니면 그것만 선택.
    pub(crate) fn select(&mut self, target: Target, additive: bool) {
        if additive {
            if let Some(i) = self.selection.iter().position(|&t| t == target) {
                self.selection.remove(i);
            } else {
                self.selection.push(target);
            }
        } else {
            self.selection.clear();
            self.selection.push(target);
        }
    }

    pub(crate) fn clear_selection(&mut self) {
        self.selection.clear();
    }

    /// 씬에 더 이상 없는 대상을 선택에서 뺀다 (추가를 언두한 뒤 등).
    fn prune_selection(&mut self, scene: &Scene) {
        self.selection.retain(|t| match t {
            Target::Zone => true,
            Target::Item(e) => scene.item(*e).is_some(),
        });
    }

    // ── 언두 / 리두 ──────────────────────────────────────────────────────

    pub(crate) fn undo(&mut self, scene: &mut Scene) -> bool {
        self.cancel_pending(scene);
        let Some((id, cmd)) = self.history.undo.pop() else {
            return false;
        };
        cmd.revert(scene);
        self.history.redo.push((id, cmd));
        self.prune_selection(scene);
        true
    }

    pub(crate) fn redo(&mut self, scene: &mut Scene) -> bool {
        self.cancel_pending(scene);
        let Some((id, cmd)) = self.history.redo.pop() else {
            return false;
        };
        cmd.apply(scene);
        self.history.undo.push((id, cmd));
        self.prune_selection(scene);
        true
    }

    /// 진행 중인 드래그·인스펙터 편집을 원래 값으로 되돌리고 버린다.
    /// (드래그 도중 Ctrl+Z 가 눌렸을 때 기록과 씬이 어긋나지 않도록)
    fn cancel_pending(&mut self, scene: &mut Scene) {
        match self.drag.take() {
            Some(Drag::Items { originals, .. }) => {
                for (e, pos) in originals {
                    if let Some(item) = scene.item_mut(e) {
                        item.pos = pos;
                    }
                }
            }
            Some(Drag::Rotate {
                originals, orbit, ..
            }) => {
                set_headings(scene, originals.into_iter());
                for (e, pos) in orbit.map(|o| o.positions).unwrap_or_default() {
                    if let Some(item) = scene.item_mut(e) {
                        item.pos = pos;
                    }
                }
            }
            Some(Drag::Zone { original, .. }) => scene.zone = original,
            Some(Drag::Box { base, .. }) => self.selection = base,
            None => {}
        }
        match self.live.take() {
            Some(LiveEdit::ItemPos(e, pos)) => {
                if let Some(item) = scene.item_mut(e) {
                    item.pos = pos;
                }
            }
            Some(LiveEdit::ItemHeading(e, heading)) => {
                set_headings(scene, std::iter::once((e, heading)));
            }
            Some(LiveEdit::Zone(z)) => scene.zone = z,
            Some(LiveEdit::Overrides(originals)) => set_overrides(scene, originals.into_iter()),
            Some(LiveEdit::Spawn(originals)) => set_spawns(scene, originals.into_iter()),
            Some(LiveEdit::Portal(e, link)) => {
                if let Some(item) = scene.item_mut(e) {
                    item.portal = link;
                }
            }
            None => {}
        }
    }

    // ── 추가 / 삭제 ──────────────────────────────────────────────────────

    /// 마커를 `pos` 에 새로 놓고 그것만 선택한다.
    pub(crate) fn add_item(&mut self, scene: &mut Scene, kind: ItemKind, pos: Vec2) -> Entity {
        self.cancel_pending(scene);
        let item = scene.new_item(kind, pos);
        let entity = item.entity;
        let cmd = Command::AddItems(vec![(scene.items.len(), item)]);
        cmd.apply(scene);
        self.history.record(cmd);
        self.select(Target::Item(entity), false);
        entity
    }

    /// 선택된 마커를 지운다. 존은 지울 수 없으므로 선택에 남는다. 지운 게 있으면 `true`.
    pub(crate) fn delete_selected(&mut self, scene: &mut Scene) -> bool {
        self.cancel_pending(scene);
        let mut removed: Vec<(usize, Item)> = scene
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| self.is_selected(Target::Item(item.entity)))
            .map(|(i, item)| (i, item.clone()))
            .collect();
        if removed.is_empty() {
            return false;
        }
        removed.sort_by_key(|(i, _)| *i);
        let cmd = Command::RemoveItems(removed);
        cmd.apply(scene);
        self.history.record(cmd);
        self.prune_selection(scene);
        true
    }

    /// 선택된 마커를 복제해 [`DUPLICATE_OFFSET`] 만큼 옆에 놓고 **복사본을 선택**한다 (Ctrl+D).
    ///
    /// 액터 타입·덮어쓰기·방향·크기는 그대로, 이름은 `이름 (2)` 처럼 겹치지 않게. 여러 개여도 언두 한 스텝이다.
    /// 복사본은 목록 끝에 붙는다 (위에 그려진다 — 겹쳐도 새것이 잡힌다). 복제한 수를 돌려준다.
    pub(crate) fn duplicate_selected(&mut self, scene: &mut Scene) -> usize {
        self.cancel_pending(scene);
        let originals: Vec<Item> = scene
            .items
            .iter()
            .filter(|i| self.is_selected(Target::Item(i.entity)))
            .cloned()
            .collect();
        if originals.is_empty() {
            return 0;
        }
        let mut copies: Vec<(usize, Item)> = Vec::new();
        for original in originals {
            let fresh = scene.new_item(original.kind, original.pos + DUPLICATE_OFFSET);
            let taken = |name: &str| {
                scene.items.iter().any(|i| i.name == name)
                    || copies.iter().any(|(_, c)| c.name == name)
            };
            let name = (2..)
                .map(|n| format!("{} ({n})", base_name(&original.name)))
                .find(|n| !taken(n))
                .unwrap_or_default();
            let copy = Item {
                entity: fresh.entity,
                name,
                pos: fresh.pos,
                ..original
            };
            copies.push((scene.items.len() + copies.len(), copy));
        }
        let entities: Vec<Entity> = copies.iter().map(|(_, c)| c.entity).collect();
        let cmd = Command::AddItems(copies);
        cmd.apply(scene);
        self.history.record(cmd);
        self.clear_selection();
        for e in &entities {
            self.select(Target::Item(*e), true);
        }
        entities.len()
    }

    // ── 뷰포트 포인터 ────────────────────────────────────────────────────

    /// 뷰포트 포인터 입력을 처리한다. 반환값은 포인터 아래의 대상(호버 표시용).
    pub(crate) fn handle_pointer(
        &mut self,
        scene: &mut Scene,
        input: &PointerInput,
    ) -> Option<Pick> {
        // 패널 위에서는 호버하지 않는다 — 패널 뒤에 가려진 마커가 강조되지 않도록.
        let rotatable = self.rotatable();
        let hover = input
            .world
            .filter(|_| input.over_viewport)
            .and_then(|w| scene.pick(w, input.px, &rotatable));

        if input.pressed
            && let Some(w) = input.world
        {
            self.begin_press(scene, hover, w, input.additive);
        }

        if let Some(w) = input.world
            && let Some(drag) = self.drag.as_mut()
        {
            match drag {
                Drag::Box {
                    start,
                    current,
                    base,
                } => {
                    *current = w;
                    let (min, max) = (start.min(w), start.max(w));
                    self.selection.clone_from(base);
                    for e in scene.items_in_rect(min, max, input.px) {
                        let target = Target::Item(e);
                        if !self.selection.contains(&target) {
                            self.selection.push(target);
                        }
                    }
                }
                other => update_drag(scene, other, w, input.snap, input.grid),
            }
        }

        if input.released {
            self.finish_drag(scene);
        }

        hover
    }

    fn begin_press(&mut self, scene: &Scene, hover: Option<Pick>, cursor: Vec2, additive: bool) {
        match hover {
            Some(Pick::RotateHandle(entity)) => {
                // 손잡이는 고른 마커에만 있다 — 고른 것 전부가 함께 돈다.
                let originals: Vec<(Entity, f32)> = self
                    .rotatable()
                    .into_iter()
                    .filter_map(|e| scene.item(e).map(|i| (e, i.orientation)))
                    .collect();
                if originals.iter().any(|(e, _)| *e == entity) {
                    // Shift 로 잡으면 무리째 — 둘 이상일 때만 의미가 있다.
                    let orbit = (additive && originals.len() > 1)
                        .then(|| Orbit::new(scene, &originals, cursor))
                        .flatten();
                    self.drag = Some(Drag::Rotate {
                        entity,
                        originals,
                        orbit,
                    });
                }
            }
            Some(Pick::Item(entity)) => {
                let target = Target::Item(entity);
                if additive {
                    self.select(target, true);
                    // Shift 로 선택을 해제했다면 끌 대상이 아니다
                    if !self.is_selected(target) {
                        return;
                    }
                } else if !self.is_selected(target) {
                    self.select(target, false);
                }

                let originals = self
                    .selection
                    .iter()
                    .filter_map(|t| match t {
                        Target::Item(e) => scene.item(*e).map(|i| (*e, i.pos)),
                        Target::Zone => None,
                    })
                    .collect();
                self.drag = Some(Drag::Items {
                    anchor: entity,
                    start_cursor: cursor,
                    originals,
                });
            }
            Some(Pick::ZoneHandle(handle)) => {
                // 핸들을 잡는 것은 곧 끌기 시작이므로 Shift 여도 선택을 해제하지 않는다.
                if !additive {
                    self.select(Target::Zone, false);
                } else if !self.is_selected(Target::Zone) {
                    self.selection.push(Target::Zone);
                }
                self.drag = Some(Drag::Zone {
                    handle,
                    original: scene.zone,
                });
            }
            None => {
                // 빈 곳 클릭 = 선택 해제, 그대로 끌면 박스 선택.
                if !additive {
                    self.clear_selection();
                }
                self.drag = Some(Drag::Box {
                    start: cursor,
                    current: cursor,
                    base: self.selection.clone(),
                });
            }
        }
    }

    fn finish_drag(&mut self, scene: &mut Scene) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        let cmd = match drag {
            Drag::Items { originals, .. } => Command::MoveItems(
                originals
                    .into_iter()
                    .filter_map(|(e, from)| scene.item(e).map(|i| (e, from, i.pos)))
                    .collect(),
            ),
            Drag::Rotate {
                originals,
                orbit: Some(orbit),
                ..
            } => Command::TransformItems(
                originals
                    .into_iter()
                    .zip(orbit.positions)
                    .filter_map(|((e, h0), (_, p0))| {
                        scene.item(e).map(|i| (e, p0, h0, i.pos, i.orientation))
                    })
                    .collect(),
            ),
            Drag::Rotate { originals, .. } => Command::RotateItems(
                originals
                    .into_iter()
                    .filter_map(|(e, from)| scene.item(e).map(|i| (e, from, i.orientation)))
                    .collect(),
            ),
            Drag::Zone { original, .. } => Command::SetZone {
                from: original,
                to: scene.zone,
            },
            // 선택은 이미 드래그 중에 반영됐다. 기록할 편집이 아니다.
            Drag::Box { .. } => return,
        };
        let zone = matches!(cmd, Command::SetZone { .. });
        self.history.record(cmd);
        if zone {
            self.fit_tiles(scene);
        }
    }

    /// 존 경계가 바뀐 뒤 — 타일맵이 존 전체를 덮도록 늘린다. 칸 좌표가 밀렸으면 언두 기록의
    /// 칠하기 좌표도 같이 민다 (같은 칸을 가리키게). 늘린 것 자체는 기록하지 않는다 —
    /// 새 칸은 기본 타일이라 되돌릴 내용이 없다.
    fn fit_tiles(&mut self, scene: &mut Scene) {
        if let Some(shift) = scene.fit_tiles_to_zone()
            && shift != (0, 0)
        {
            self.history.shift_tiles(shift);
        }
    }

    // ── 인스펙터 ─────────────────────────────────────────────────────────

    pub(crate) fn apply_inspector(&mut self, scene: &mut Scene, edit: InspectorEdit) {
        match edit {
            InspectorEdit::ItemPos {
                entity,
                pos,
                finished,
            } => {
                let Some(item) = scene.item_mut(entity) else {
                    return;
                };
                let original = match self.live {
                    Some(LiveEdit::ItemPos(e, orig)) if e == entity => orig,
                    _ => item.pos,
                };
                item.pos = pos;
                if finished {
                    self.live = None;
                    self.history
                        .record(Command::MoveItems(vec![(entity, original, pos)]));
                } else {
                    self.live = Some(LiveEdit::ItemPos(entity, original));
                }
            }
            InspectorEdit::ItemHeading {
                entity,
                heading,
                finished,
            } => {
                let Some(item) = scene.item_mut(entity) else {
                    return;
                };
                let original = match self.live {
                    Some(LiveEdit::ItemHeading(e, orig)) if e == entity => orig,
                    _ => item.orientation,
                };
                let heading = units::normalize_heading(heading);
                item.orientation = heading;
                if finished {
                    self.live = None;
                    self.history
                        .record(Command::RotateItems(vec![(entity, original, heading)]));
                } else {
                    self.live = Some(LiveEdit::ItemHeading(entity, original));
                }
            }
            InspectorEdit::ItemActor { actor } => {
                let edits: Vec<_> = self
                    .selection
                    .iter()
                    .filter_map(|t| match t {
                        Target::Item(e) => Some(*e),
                        Target::Zone => None,
                    })
                    .filter_map(|e| {
                        let item = scene.item_mut(e)?;
                        let before = item.actor;
                        item.actor = actor;
                        (before != actor).then_some((e, before, actor))
                    })
                    .collect();
                self.history.record(Command::SetActors(edits));
            }
            InspectorEdit::ItemOverride { edit, finished } => {
                self.apply_override(scene, edit, finished);
            }
            InspectorEdit::ItemSpawn { edit, finished } => {
                self.apply_spawn(scene, edit, finished);
            }
            InspectorEdit::Zone { bounds, finished } => {
                let original = match self.live {
                    Some(LiveEdit::Zone(orig)) => orig,
                    _ => scene.zone,
                };
                scene.zone = bounds;
                if finished {
                    self.live = None;
                    self.history.record(Command::SetZone {
                        from: original,
                        to: bounds,
                    });
                    self.fit_tiles(scene);
                } else {
                    self.live = Some(LiveEdit::Zone(original));
                }
            }
        }
    }

    /// 포털 목적지를 바꾼다 (R6). 끄는 도중(`finished == false`)에는 원래 값을 기억만 하고,
    /// 끝날 때 원래 → 지금을 한 스텝으로 남긴다. 포털이 아니면 아무것도 하지 않는다.
    pub(crate) fn set_portal(
        &mut self,
        scene: &mut Scene,
        entity: Entity,
        link: PortalLink,
        finished: bool,
    ) {
        let Some(item) = scene
            .item_mut(entity)
            .filter(|i| i.kind == ItemKind::Portal)
        else {
            return;
        };
        let original = match self.live.take() {
            Some(LiveEdit::Portal(e, orig)) if e == entity => orig,
            _ => item.portal.clone(),
        };
        item.portal = PortalLink {
            level: link.level.trim().to_owned(),
            to: if link.to.is_finite() {
                link.to
            } else {
                item.portal.to
            },
            requires: link.requires,
        };
        if finished {
            let to = item.portal.clone();
            self.history.record(Command::SetPortal {
                entity,
                from: original,
                to,
            });
        } else {
            self.live = Some(LiveEdit::Portal(entity, original));
        }
    }

    /// 선택한 마커 전부의 덮어쓰기 한 항목을 바꾼다.
    ///
    /// 끄는 도중(`finished == false`)에는 원래 값을 기억만 하고, 끝날 때 원래 → 지금을 한 스텝으로 남긴다.
    fn apply_spawn(&mut self, scene: &mut Scene, edit: SpawnEdit, finished: bool) {
        let originals = match self.live.take() {
            Some(LiveEdit::Spawn(orig)) => orig,
            _ => self
                .selection
                .iter()
                .filter_map(|t| match t {
                    Target::Item(e) => scene
                        .item(*e)
                        .filter(|i| matches!(i.kind, ItemKind::Npc | ItemKind::Monster))
                        .map(|i| (*e, i.spawn)),
                    Target::Zone => None,
                })
                .collect(),
        };
        for &(e, _) in &originals {
            if let Some(item) = scene.item_mut(e) {
                match edit {
                    SpawnEdit::Count(n) => item.spawn.count = n.clamp(1, MAX_SPAWN_COUNT),
                    SpawnEdit::Radius(r) => {
                        item.spawn.radius = if r.is_finite() {
                            r.clamp(0.0, MAX_SPAWN_RADIUS)
                        } else {
                            0.0
                        };
                    }
                }
            }
        }
        if finished {
            let edits = originals
                .into_iter()
                .filter_map(|(e, from)| scene.item(e).map(|i| (e, from, i.spawn)))
                .filter(|(_, from, to)| from != to)
                .collect();
            self.history.record(Command::SetSpawn(edits));
        } else {
            self.live = Some(LiveEdit::Spawn(originals));
        }
    }

    fn apply_override(&mut self, scene: &mut Scene, edit: OverrideEdit, finished: bool) {
        let originals = match self.live.take() {
            Some(LiveEdit::Overrides(orig)) => orig,
            _ => self
                .selection
                .iter()
                .filter_map(|t| match t {
                    Target::Item(e) => scene.item(*e).map(|i| (*e, i.overrides)),
                    Target::Zone => None,
                })
                .collect(),
        };
        for &(e, _) in &originals {
            if let Some(item) = scene.item_mut(e) {
                item.overrides.set(edit);
            }
        }
        if finished {
            let edits = originals
                .into_iter()
                .filter_map(|(e, from)| scene.item(e).map(|i| (e, from, i.overrides)))
                .filter(|(_, from, to)| from != to)
                .collect();
            self.history.record(Command::SetOverrides(edits));
        } else {
            self.live = Some(LiveEdit::Overrides(originals));
        }
    }
}

/// 드래그 중인 대상을 커서 위치에 맞춰 옮긴다. `snap` 이면 위치는 `grid` 간격, 회전은 15° 로 맞춘다.
fn update_drag(scene: &mut Scene, drag: &Drag, cursor: Vec2, snap: bool, grid: f32) {
    match drag {
        Drag::Items {
            anchor,
            start_cursor,
            originals,
        } => {
            let Some(&(_, anchor_from)) = originals.iter().find(|(e, _)| e == anchor) else {
                return;
            };
            // 기준 대상(누른 것)을 스냅하고, 나머지는 같은 이동량만큼 따라온다.
            let mut anchor_to = anchor_from + (cursor - *start_cursor);
            if snap {
                anchor_to = snap_to(anchor_to, grid);
            }
            let delta = anchor_to - anchor_from;
            for &(e, from) in originals {
                if let Some(item) = scene.item_mut(e) {
                    item.pos = from + delta;
                }
            }
        }
        Drag::Rotate {
            originals,
            orbit: Some(orbit),
            ..
        } => {
            // 무리 회전 — 누른 자리에서 지금 커서까지 무리 중심을 축으로 돈 각도만큼,
            // 위치는 중심 둘레로, 방향은 같은 각도만큼 함께 돈다. Ctrl 이면 15° 단위.
            let dir = cursor - orbit.center;
            if dir.length_squared() <= f32::EPSILON {
                return;
            }
            let mut delta = units::dir_to_heading(dir) - orbit.start;
            if snap {
                delta = (delta / ROTATE_SNAP).round() * ROTATE_SNAP;
            }
            let turn = Vec2::from_angle(delta);
            for (&(e, h0), &(_, p0)) in originals.iter().zip(&orbit.positions) {
                if let Some(item) = scene.item_mut(e) {
                    item.pos = orbit.center + turn.rotate(p0 - orbit.center);
                    item.orientation = units::normalize_heading(h0 + delta);
                }
            }
        }
        Drag::Rotate {
            entity, originals, ..
        } => {
            let Some(&(_, grabbed_from)) = originals.iter().find(|(e, _)| e == entity) else {
                return;
            };
            let Some(item) = scene.item(*entity) else {
                return;
            };
            let dir = cursor - item.pos;
            // 커서가 마커 중심에 겹치면 방향이 정해지지 않는다 — 직전 값을 유지.
            if dir.length_squared() <= f32::EPSILON {
                return;
            }
            // 잡은 마커가 커서를 향하고(스냅도 이 마커 기준), 나머지는 같은 각도만큼 함께 돈다 —
            // 마커끼리의 방향 차이가 유지된다.
            let mut heading = units::dir_to_heading(dir);
            if snap {
                heading = (heading / ROTATE_SNAP).round() * ROTATE_SNAP;
            }
            let delta = heading - grabbed_from;
            set_headings(
                scene,
                originals
                    .iter()
                    .map(|&(e, from)| (e, units::normalize_heading(from + delta))),
            );
        }
        Drag::Zone { handle, original } => {
            let to = if snap { snap_to(cursor, grid) } else { cursor };
            scene.zone = original.with_handle_moved(*handle, to);
        }
        // 박스 선택은 선택만 바꾼다 — `handle_pointer` 가 처리한다.
        Drag::Box { .. } => {}
    }
}

/// 무리 회전의 기준 — 무리 중심, 누른 자리의 각도, 마커마다 원래 위치(`originals` 와 같은 순서).
#[derive(Clone, Debug)]
struct Orbit {
    center: Vec2,
    start: f32,
    positions: Vec<(Entity, Vec2)>,
}

impl Orbit {
    /// 커서가 중심과 겹치면 각도를 정할 수 없어 `None` — 그때는 방향만 돈다.
    fn new(scene: &Scene, originals: &[(Entity, f32)], cursor: Vec2) -> Option<Self> {
        let positions: Vec<(Entity, Vec2)> = originals
            .iter()
            .filter_map(|&(e, _)| scene.item(e).map(|i| (e, i.pos)))
            .collect();
        if positions.len() != originals.len() {
            return None;
        }
        #[allow(clippy::cast_precision_loss)]
        let center = positions.iter().map(|(_, p)| *p).sum::<Vec2>() / positions.len() as f32;
        let dir = cursor - center;
        (dir.length_squared() > f32::EPSILON).then(|| Self {
            center,
            start: units::dir_to_heading(dir),
            positions,
        })
    }
}

fn snap_to(p: Vec2, step: f32) -> Vec2 {
    if step <= 0.0 {
        return p;
    }
    (p / step).round() * step
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::ItemKind;

    /// 1px = 0.3m (테스트 기준 배율)
    const PX: f32 = 0.3;

    /// 서로 떨어진 마커 두 개 + ±1000 존.
    fn scene() -> (Scene, Entity, Entity) {
        let mut s = Scene::server_default();
        s.items.clear();
        let a = s.add("A", ItemKind::Npc, Vec2::new(100.0, 100.0), 20.0);
        let b = s.add("B", ItemKind::Monster, Vec2::new(-300.0, 50.0), 20.0);
        (s, a, b)
    }

    fn press(at: Vec2) -> PointerInput {
        PointerInput {
            world: Some(at),
            pressed: true,
            over_viewport: true,
            px: PX,
            grid: 100.0,
            ..Default::default()
        }
    }

    fn move_to(at: Vec2) -> PointerInput {
        PointerInput {
            world: Some(at),
            over_viewport: true,
            px: PX,
            grid: 100.0,
            ..Default::default()
        }
    }

    fn release_at(at: Vec2) -> PointerInput {
        PointerInput {
            released: true,
            ..move_to(at)
        }
    }

    /// 누르고 → 옮기고 → 떼는 한 번의 드래그.
    fn drag(ed: &mut Editing, s: &mut Scene, from: Vec2, to: Vec2) {
        ed.handle_pointer(s, &press(from));
        ed.handle_pointer(s, &move_to(to));
        ed.handle_pointer(s, &release_at(to));
    }

    // ── 타일 칠하기 ──────────────────────────────────────────────────────────

    fn blocked() -> Tile {
        Tile {
            walkable: false,
            ..Tile::default()
        }
    }

    /// 칠하기용 씬 — 원점 주변 타일맵만 쓴다.
    fn paint_setup() -> (Scene, Editing) {
        let s = Scene::server_default();
        let mut ed = Editing::default();
        ed.set_tool(Tool::PaintTile);
        ed.set_brush(blocked());
        (s, ed)
    }

    /// 한 번의 칠하기 (누름 → 지점들 → 뗌).
    fn paint(ed: &mut Editing, s: &mut Scene, points: &[Vec2]) {
        let (first, rest) = points.split_first().expect("지점이 필요하다");
        ed.paint_pointer(s, &press(*first));
        for p in rest {
            ed.paint_pointer(s, &move_to(*p));
        }
        ed.paint_pointer(s, &release_at(*points.last().unwrap()));
    }

    fn tile_at(s: &Scene, world: Vec2) -> Tile {
        let at = s.tiles.world_to_tile(world);
        s.tiles.get(at).expect("타일맵 밖")
    }

    #[test]
    fn a_stroke_is_a_single_undo_step() {
        let (mut s, mut ed) = paint_setup();
        paint(&mut ed, &mut s, &[Vec2::new(0.5, 0.5), Vec2::new(3.5, 0.5)]);

        assert!(!tile_at(&s, Vec2::new(0.5, 0.5)).walkable);
        assert!(!tile_at(&s, Vec2::new(3.5, 0.5)).walkable);

        // 여러 칸을 칠해도 언두 한 번에 전부 돌아와야 한다.
        assert!(ed.undo(&mut s));
        assert!(tile_at(&s, Vec2::new(0.5, 0.5)).walkable);
        assert!(tile_at(&s, Vec2::new(3.5, 0.5)).walkable);
        assert!(!ed.undo(&mut s), "스텝이 하나여야 한다");
    }

    #[test]
    fn growing_the_zone_grows_the_tilemap_and_keeps_strokes_undoable() {
        let (mut s, mut ed) = paint_setup();
        let spot = Vec2::new(0.5, 0.5);
        paint(&mut ed, &mut s, &[spot]);
        let (old_min, old_max) = s.tiles.world_bounds();

        // 존을 타일맵 밖(음수 쪽)까지 넓힌다 — 인스펙터 편집 한 번.
        let mut bounds = s.zone;
        bounds.min = old_min - Vec2::new(40.0, 25.0);
        bounds.max = old_max + Vec2::new(10.0, 0.0);
        ed.apply_inspector(
            &mut s,
            InspectorEdit::Zone {
                bounds,
                finished: true,
            },
        );
        let (min, max) = s.tiles.world_bounds();
        assert!(min.x <= bounds.min.x && min.y <= bounds.min.y, "{min:?}");
        assert!(max.x >= bounds.max.x && max.y >= bounds.max.y, "{max:?}");
        // 칠한 칸은 같은 월드 자리에 남고, 넓어진 곳은 걸을 수 있다.
        assert!(!tile_at(&s, spot).walkable);
        assert!(tile_at(&s, bounds.min + Vec2::splat(0.5)).walkable);

        // 존 변경을 되돌리고, 그 앞의 칠하기도 되돌린다 — 밀린 좌표로도 같은 칸이 돌아온다.
        assert!(ed.undo(&mut s));
        assert!(ed.undo(&mut s));
        assert!(
            tile_at(&s, spot).walkable,
            "칠하기 언두가 엉뚱한 칸을 고쳤다"
        );
        assert!(ed.redo(&mut s));
        assert!(!tile_at(&s, spot).walkable);
    }

    #[test]
    fn fast_drag_does_not_leave_gaps() {
        // 포인터가 한 프레임에 여러 칸을 건너뛰어도 사이가 비면 안 된다.
        let (mut s, mut ed) = paint_setup();
        paint(&mut ed, &mut s, &[Vec2::new(0.5, 0.5), Vec2::new(8.5, 0.5)]);

        for x in 0..=8 {
            let at = Vec2::new(x as f32 + 0.5, 0.5);
            assert!(!tile_at(&s, at).walkable, "x={x} 가 비었다");
        }
    }

    #[test]
    fn repainting_a_tile_keeps_the_original_for_undo() {
        // 같은 칸을 여러 번 지나가도 언두는 맨 처음 값으로 돌아가야 한다.
        let (mut s, mut ed) = paint_setup();
        let at = Vec2::new(0.5, 0.5);
        paint(&mut ed, &mut s, &[at, Vec2::new(2.5, 0.5), at]);

        assert!(!tile_at(&s, at).walkable);
        ed.undo(&mut s);
        assert!(tile_at(&s, at).walkable, "원래 값으로 안 돌아갔다");
    }

    #[test]
    fn painting_the_same_value_records_nothing() {
        // 같은 붓으로 덧칠하면 기록이 남지 않아야 한다 — 언두가 빈 스텝으로 더럽혀진다.
        let (mut s, mut ed) = paint_setup();
        ed.set_brush(Tile::default());
        paint(&mut ed, &mut s, &[Vec2::new(0.5, 0.5), Vec2::new(2.5, 0.5)]);
        assert!(ed.history().undo_label().is_none());
    }

    #[test]
    fn painting_outside_the_map_is_ignored() {
        let (mut s, mut ed) = paint_setup();
        paint(&mut ed, &mut s, &[Vec2::new(900.0, 900.0)]);
        assert!(ed.history().undo_label().is_none());
        assert!(!ed.is_painting(), "칠하기가 끝나지 않았다");
    }

    #[test]
    fn redo_reapplies_the_stroke() {
        let (mut s, mut ed) = paint_setup();
        let at = Vec2::new(0.5, 0.5);
        paint(&mut ed, &mut s, &[at]);
        ed.undo(&mut s);
        assert!(tile_at(&s, at).walkable);
        assert!(ed.redo(&mut s));
        assert!(!tile_at(&s, at).walkable);
    }

    // ── 액터 타입 (P1) ──────────────────────────────────────────────────────

    #[test]
    fn changing_the_actor_type_applies_to_every_selected_marker_as_one_step() {
        // 여러 마커를 골라 한 번에 바꾸는 것이 저작에 편하다 — 언두도 한 번에 돌아와야 한다.
        let (mut s, a, b) = scene();
        let mut ed = Editing::default();
        ed.select(Target::Item(a), false);
        ed.select(Target::Item(b), true);

        let goblin = ActorId::new(101);
        ed.apply_inspector(&mut s, InspectorEdit::ItemActor { actor: goblin });
        assert_eq!(s.item(a).unwrap().actor, goblin);
        assert_eq!(s.item(b).unwrap().actor, goblin);

        assert!(ed.undo(&mut s));
        assert!(s.item(a).unwrap().actor.is_default());
        assert!(s.item(b).unwrap().actor.is_default());
        assert!(!ed.undo(&mut s), "스텝이 하나여야 한다");

        assert!(ed.redo(&mut s));
        assert_eq!(s.item(a).unwrap().actor, goblin);
    }

    #[test]
    fn choosing_the_same_actor_type_records_nothing() {
        let (mut s, a, _) = scene();
        let mut ed = Editing::default();
        ed.select(Target::Item(a), false);
        ed.apply_inspector(
            &mut s,
            InspectorEdit::ItemActor {
                actor: ActorId::DEFAULT,
            },
        );
        assert!(ed.history().undo_label().is_none(), "빈 스텝이 기록됐다");
    }

    #[test]
    fn the_zone_in_the_selection_is_left_alone() {
        // 존과 마커를 함께 골라도 존에는 타입이 없다 — 오류 없이 마커만 바뀐다.
        let (mut s, a, _) = scene();
        let mut ed = Editing::default();
        ed.select(Target::Zone, false);
        ed.select(Target::Item(a), true);
        ed.apply_inspector(
            &mut s,
            InspectorEdit::ItemActor {
                actor: ActorId::new(10),
            },
        );
        assert_eq!(s.item(a).unwrap().actor, ActorId::new(10));
    }

    // ── 마커별 수치 덮어쓰기 (P1-4) ─────────────────────────────────────────

    fn hp(edit: Option<u32>, finished: bool) -> InspectorEdit {
        InspectorEdit::ItemOverride {
            edit: OverrideEdit::MaxHp(edit),
            finished,
        }
    }

    #[test]
    fn spawn_area_edits_skip_player_spawns_clamp_and_undo_in_one_step() {
        let (mut s, a, b) = scene();
        let p = s.add("P", ItemKind::PlayerSpawn, Vec2::ZERO, 20.0);
        let mut ed = Editing::default();
        for e in [a, b, p] {
            ed.select(Target::Item(e), true);
        }
        let spawn = |edit, finished| InspectorEdit::ItemSpawn { edit, finished };
        ed.apply_inspector(&mut s, spawn(SpawnEdit::Count(3), false));
        ed.apply_inspector(&mut s, spawn(SpawnEdit::Count(999), true));
        ed.apply_inspector(&mut s, spawn(SpawnEdit::Radius(-4.0), true));
        for e in [a, b] {
            let area = s.item(e).unwrap().spawn;
            assert_eq!(
                (area.count, area.radius),
                (MAX_SPAWN_COUNT, 0.0),
                "범위로 자름"
            );
        }
        assert_eq!(
            s.item(p).unwrap().spawn,
            SpawnArea::default(),
            "플레이어 스폰은 한 명"
        );
        ed.apply_inspector(&mut s, spawn(SpawnEdit::Radius(f32::NAN), true));
        assert_eq!(s.item(a).unwrap().spawn.radius, 0.0);

        // 마리 수를 끈 것 한 스텝 (반경 편집은 값이 그대로라 기록되지 않았다).
        assert!(ed.undo(&mut s));
        assert_eq!(s.item(a).unwrap().spawn, SpawnArea::default());
        assert_eq!(s.item(b).unwrap().spawn, SpawnArea::default());
        assert!(!ed.undo(&mut s));
    }

    #[test]
    fn spawn_points_fill_the_circle_the_same_way_every_time() {
        let center = Vec2::new(10.0, -5.0);
        assert_eq!(SpawnArea::default().points(center), [center]);
        let area = SpawnArea {
            count: 12,
            radius: 4.0,
        };
        let points = area.points(center);
        assert_eq!(points.len(), 12);
        assert_eq!(points, area.points(center), "결정적");
        for (i, p) in points.iter().enumerate() {
            assert!(p.distance(center) <= 4.0 + 1e-4, "{i}: 원 밖");
            for q in &points[i + 1..] {
                assert!(p.distance(*q) > 0.5, "겹친 자리");
            }
        }
        // 반경이 0 이면 전부 마커 자리.
        let stacked = SpawnArea {
            count: 3,
            radius: 0.0,
        };
        assert_eq!(stacked.points(center), [center; 3]);
    }

    #[test]
    fn dragging_an_override_value_is_one_undo_step() {
        // 숫자를 끌면 프레임마다 값이 바뀐다 — 언두는 끌기 전 → 끝난 값 한 번이어야 한다.
        let (mut s, a, _) = scene();
        let mut ed = Editing::default();
        ed.select(Target::Item(a), false);
        ed.apply_inspector(&mut s, hp(Some(100), false));
        ed.apply_inspector(&mut s, hp(Some(150), false));
        assert_eq!(
            s.item(a).unwrap().overrides.max_hp,
            Some(150),
            "끄는 중에도 보인다"
        );
        ed.apply_inspector(&mut s, hp(Some(200), true));
        assert_eq!(s.item(a).unwrap().overrides.max_hp, Some(200));

        assert!(ed.undo(&mut s));
        assert!(
            s.item(a).unwrap().overrides.is_empty(),
            "끌기 전으로 돌아가야 한다"
        );
        assert!(!ed.undo(&mut s), "스텝이 하나여야 한다");
        assert!(ed.redo(&mut s));
        assert_eq!(s.item(a).unwrap().overrides.max_hp, Some(200));
    }

    #[test]
    fn an_override_applies_to_every_selected_marker_and_resets_together() {
        let (mut s, a, b) = scene();
        let mut ed = Editing::default();
        ed.select(Target::Item(a), false);
        ed.select(Target::Item(b), true);
        ed.apply_inspector(
            &mut s,
            InspectorEdit::ItemOverride {
                edit: OverrideEdit::AggroRange(Some(12.0)),
                finished: true,
            },
        );
        ed.apply_inspector(&mut s, hp(Some(300), true));
        for e in [a, b] {
            let o = s.item(e).unwrap().overrides;
            assert_eq!(
                (o.aggro_range, o.max_hp, o.count()),
                (Some(12.0), Some(300), 2)
            );
        }

        ed.apply_inspector(
            &mut s,
            InspectorEdit::ItemOverride {
                edit: OverrideEdit::Reset,
                finished: true,
            },
        );
        assert!(s.item(a).unwrap().overrides.is_empty());
        assert!(s.item(b).unwrap().overrides.is_empty());
        // 되돌리기도 한 스텝 — 두 마커의 덮어쓰기가 함께 돌아온다.
        assert!(ed.undo(&mut s));
        assert_eq!(s.item(b).unwrap().overrides.count(), 2);
    }

    #[test]
    fn turning_an_override_off_restores_the_type_value_and_is_undoable() {
        let (mut s, a, _) = scene();
        let mut ed = Editing::default();
        ed.select(Target::Item(a), false);
        ed.apply_inspector(&mut s, hp(Some(50), true));
        ed.apply_inspector(&mut s, hp(None, true));
        assert_eq!(s.item(a).unwrap().overrides.max_hp, None);
        assert!(ed.undo(&mut s));
        assert_eq!(s.item(a).unwrap().overrides.max_hp, Some(50));
        // 같은 값 다시 넣기는 기록하지 않는다.
        ed.apply_inspector(&mut s, hp(Some(50), true));
        assert_eq!(ed.history().undo_label().as_deref(), Some("수치 덮어쓰기"));
        assert!(ed.undo(&mut s) && ed.history().undo_label().is_none());
    }

    #[test]
    fn cancelling_a_live_override_drag_restores_the_original() {
        let (mut s, a, _) = scene();
        let mut ed = Editing::default();
        ed.select(Target::Item(a), false);
        ed.apply_inspector(&mut s, hp(Some(999), false));
        ed.cancel_pending(&mut s);
        assert!(s.item(a).unwrap().overrides.is_empty());
    }

    #[test]
    fn overrides_only_replace_the_fields_they_name() {
        use nexus_sim::{AiKind, FactionId, UnitDef};
        let base = UnitDef {
            max_hp: 80,
            attack: 12,
            defense: 3,
            move_speed: 2.0,
            ai: AiKind::Aggressive,
            aggro_range: 6.0,
            ..UnitDef::default()
        };
        let o = crate::scene::Overrides {
            max_hp: Some(200),
            faction: Some(7),
            ai: Some(AiKind::Passive),
            ..Default::default()
        };
        let def = o.apply(base);
        assert_eq!(
            (def.max_hp, def.faction, def.ai),
            (200, FactionId(7), AiKind::Passive)
        );
        // 적지 않은 것은 타입 값 그대로 — 이동 속도는 덮어쓸 수도 없다.
        assert_eq!(
            (def.attack, def.defense, def.aggro_range, def.move_speed),
            (12, 3, 6.0, 2.0)
        );
    }

    // ── 지형 그림 칠하기 ────────────────────────────────────────────────────

    /// 그림 칠하기용 씬 — 붓은 `kind` 층의 `id` 번 그림.
    fn art_setup(id: u16, kind: ArtKind) -> (Scene, Editing) {
        let s = Scene::server_default();
        let mut ed = Editing::default();
        ed.set_tool(Tool::PaintArt);
        ed.set_art_brush(ArtId::new(id), kind);
        (s, ed)
    }

    /// 한 번의 그림 칠하기 (누름 → 지점들 → 뗌).
    fn paint_art(ed: &mut Editing, s: &mut Scene, points: &[Vec2]) {
        let (first, rest) = points.split_first().expect("지점이 필요하다");
        ed.paint_art_pointer(s, &press(*first));
        for p in rest {
            ed.paint_art_pointer(s, &move_to(*p));
        }
        ed.paint_art_pointer(s, &release_at(*points.last().unwrap()));
    }

    fn art_at(s: &Scene, world: Vec2) -> ArtId {
        let at = s.tiles.world_to_tile(world);
        s.art.get(&at).copied().unwrap_or(ArtId::NONE)
    }

    fn prop_at(s: &Scene, world: Vec2) -> ArtId {
        let at = s.tiles.world_to_tile(world);
        s.props.get(&at).copied().unwrap_or(ArtId::NONE)
    }

    #[test]
    fn painting_art_does_not_touch_the_rules() {
        // 그림과 걷기 규칙은 다른 층이다 — 건물을 놓아도 길이 막히지 않아야 한다.
        let (mut s, mut ed) = art_setup(100, ArtKind::Prop);
        let at = Vec2::new(0.5, 0.5);
        paint_art(&mut ed, &mut s, &[at, Vec2::new(4.5, 0.5)]);

        assert_eq!(prop_at(&s, at), ArtId::new(100));
        assert!(tile_at(&s, at).walkable, "그림이 규칙을 바꿨다");
        assert_eq!(tile_at(&s, at), Tile::default());
    }

    #[test]
    fn a_prop_does_not_erase_the_ground_under_it() {
        // 두 층이 따로 있어야 건물이 풀 위에 선다 — 한 층이면 지면이 지워진다.
        let (mut s, mut ed) = art_setup(1, ArtKind::Ground);
        let at = Vec2::new(0.5, 0.5);
        paint_art(&mut ed, &mut s, &[at]);

        ed.set_art_brush(ArtId::new(100), ArtKind::Prop);
        paint_art(&mut ed, &mut s, &[at]);

        assert_eq!(art_at(&s, at), ArtId::new(1), "지면 그림이 지워졌다");
        assert_eq!(prop_at(&s, at), ArtId::new(100));
    }

    #[test]
    fn an_art_stroke_is_a_single_undo_step() {
        let (mut s, mut ed) = art_setup(1, ArtKind::Ground);
        paint_art(&mut ed, &mut s, &[Vec2::new(0.5, 0.5), Vec2::new(5.5, 0.5)]);
        for x in 0..=5 {
            assert_eq!(art_at(&s, Vec2::new(x as f32 + 0.5, 0.5)), ArtId::new(1));
        }

        assert!(ed.undo(&mut s));
        for x in 0..=5 {
            assert!(art_at(&s, Vec2::new(x as f32 + 0.5, 0.5)).is_none());
        }
        assert!(!ed.undo(&mut s), "스텝이 하나여야 한다");
    }

    #[test]
    fn the_eraser_only_clears_its_own_layer() {
        // "없음"으로 칠하면 항목이 남지 않아야 한다 — 남으면 저장 파일이 부푼다.
        // 그리고 건물만 지우고 지면은 남길 수 있어야 한다.
        let (mut s, mut ed) = art_setup(2, ArtKind::Ground);
        let at = Vec2::new(0.5, 0.5);
        paint_art(&mut ed, &mut s, &[at]);
        ed.set_art_brush(ArtId::new(100), ArtKind::Prop);
        paint_art(&mut ed, &mut s, &[at]);

        ed.set_art_brush(ArtId::NONE, ArtKind::Prop);
        paint_art(&mut ed, &mut s, &[at]);
        assert!(s.props.is_empty(), "지운 칸이 남아 있다");
        assert_eq!(art_at(&s, at), ArtId::new(2), "지면까지 지워졌다");

        // 언두하면 되살아난다.
        ed.undo(&mut s);
        assert_eq!(prop_at(&s, at), ArtId::new(100));
    }

    #[test]
    fn repainting_the_same_art_records_nothing() {
        let (mut s, mut ed) = art_setup(3, ArtKind::Ground);
        let at = Vec2::new(0.5, 0.5);
        paint_art(&mut ed, &mut s, &[at]);
        let before = ed.history().undo_label();
        paint_art(&mut ed, &mut s, &[at]);
        assert_eq!(ed.history().undo_label(), before, "빈 스텝이 기록됐다");
    }

    #[test]
    fn painting_art_outside_the_map_is_ignored() {
        let (mut s, mut ed) = art_setup(1, ArtKind::Ground);
        paint_art(&mut ed, &mut s, &[Vec2::new(900.0, 900.0)]);
        assert!(s.art.is_empty());
        assert!(ed.history().undo_label().is_none());
        assert!(!ed.is_painting(), "칠하기가 끝나지 않았다");
    }

    // ── 붓 모양·크기·스포이드 (P4-4) ─────────────────────────────────────────

    fn blocked_count(s: &Scene) -> usize {
        let (w, h) = (s.tiles.width() as i32, s.tiles.height() as i32);
        (0..h)
            .flat_map(|y| (0..w).map(move |x| TileCoord::new(x, y)))
            .filter(|&c| s.tiles.get(c).is_some_and(|t| !t.walkable))
            .count()
    }

    #[test]
    fn a_rectangle_fills_every_cell_as_one_step() {
        let (mut s, mut ed) = paint_setup();
        let before = blocked_count(&s);
        ed.set_brush_shape(BrushShape::Rect, 0);
        // 칸 (0,0)~(3,2) → 4 × 3 = 12 칸
        paint(&mut ed, &mut s, &[Vec2::new(0.5, 0.5), Vec2::new(3.5, 2.5)]);
        assert_eq!(blocked_count(&s) - before, 12);

        assert!(ed.undo(&mut s));
        assert_eq!(blocked_count(&s), before);
        assert!(!ed.undo(&mut s), "스텝이 하나여야 한다");
    }

    #[test]
    fn a_rectangle_is_the_same_whichever_way_it_is_dragged() {
        let (mut a, mut ea) = paint_setup();
        let (mut b, mut eb) = paint_setup();
        ea.set_brush_shape(BrushShape::Rect, 0);
        eb.set_brush_shape(BrushShape::Rect, 0);
        paint(&mut ea, &mut a, &[Vec2::new(0.5, 0.5), Vec2::new(3.5, 2.5)]);
        paint(&mut eb, &mut b, &[Vec2::new(3.5, 2.5), Vec2::new(0.5, 0.5)]);
        for x in 0..4 {
            for y in 0..3 {
                let at = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                assert_eq!(tile_at(&a, at), tile_at(&b, at), "({x},{y})");
            }
        }
    }

    #[test]
    fn a_rectangle_paints_only_when_released() {
        // 끄는 동안에는 미리보기만 — 칠하면 사각형을 줄일 때 흔적이 남는다.
        let (mut s, mut ed) = paint_setup();
        ed.set_brush_shape(BrushShape::Rect, 0);
        let before = blocked_count(&s);
        ed.paint_pointer(&mut s, &press(Vec2::new(0.5, 0.5)));
        ed.paint_pointer(&mut s, &move_to(Vec2::new(5.5, 5.5)));
        assert_eq!(blocked_count(&s), before, "떼기 전에 칠했다");
        assert!(ed.brush_preview().is_some(), "미리보기가 없다");

        ed.paint_pointer(&mut s, &move_to(Vec2::new(1.5, 0.5)));
        ed.paint_pointer(&mut s, &release_at(Vec2::new(1.5, 0.5)));
        assert_eq!(
            blocked_count(&s) - before,
            2,
            "마지막 모서리 기준이어야 한다"
        );
        assert!(ed.brush_preview().is_none());
    }

    #[test]
    fn a_wider_brush_paints_a_square_around_the_cell() {
        let (mut s, mut ed) = paint_setup();
        ed.set_brush_shape(BrushShape::Stroke, 1);
        let before = blocked_count(&s);
        paint(&mut ed, &mut s, &[Vec2::new(5.5, 5.5)]);
        assert_eq!(blocked_count(&s) - before, 9, "3×3 이어야 한다");
    }

    #[test]
    fn brush_radius_is_capped() {
        let mut ed = Editing::default();
        ed.set_brush_shape(BrushShape::Stroke, 200);
        assert_eq!(ed.brush_radius(), MAX_BRUSH_RADIUS);
    }

    #[test]
    fn the_eyedropper_picks_the_tile_and_does_not_paint() {
        let (mut s, mut ed) = paint_setup();
        let ramp = Tile {
            ramp: true,
            level: 2,
            ..Tile::default()
        };
        s.tiles
            .set(s.tiles.world_to_tile(Vec2::new(7.5, 7.5)), ramp);

        ed.set_eyedropper(true);
        paint(&mut ed, &mut s, &[Vec2::new(7.5, 7.5)]);
        assert_eq!(ed.brush(), ramp, "붓이 그 칸의 값이 되어야 한다");
        assert!(!ed.eyedropper(), "한 번 쓰면 꺼진다");
        assert!(ed.history().undo_label().is_none(), "집기는 편집이 아니다");

        // 다음 누름은 다시 칠한다.
        paint(&mut ed, &mut s, &[Vec2::new(0.5, 0.5)]);
        assert_eq!(tile_at(&s, Vec2::new(0.5, 0.5)), ramp);
    }

    #[test]
    fn the_art_eyedropper_prefers_the_visible_prop() {
        let (mut s, mut ed) = art_setup(1, ArtKind::Ground);
        let at = s.tiles.world_to_tile(Vec2::new(2.5, 2.5));
        s.art.insert(at, ArtId::new(3));
        s.props.insert(at, ArtId::new(100));

        ed.set_eyedropper(true);
        paint_art(&mut ed, &mut s, &[Vec2::new(2.5, 2.5)]);
        assert_eq!(ed.art_brush(), ArtId::new(100));
        assert_eq!(ed.art_layer(), ArtKind::Prop);

        // 오브젝트가 없는 칸이면 지면을 집는다.
        s.props.clear();
        ed.set_eyedropper(true);
        paint_art(&mut ed, &mut s, &[Vec2::new(2.5, 2.5)]);
        assert_eq!(ed.art_brush(), ArtId::new(3));
        assert_eq!(ed.art_layer(), ArtKind::Ground);
    }

    #[test]
    fn an_art_rectangle_fills_the_chosen_layer() {
        let (mut s, mut ed) = art_setup(1, ArtKind::Ground);
        ed.set_brush_shape(BrushShape::Rect, 0);
        paint_art(&mut ed, &mut s, &[Vec2::new(0.5, 0.5), Vec2::new(4.5, 4.5)]);
        assert_eq!(s.art.len(), 25);
        assert!(s.props.is_empty());
    }

    #[test]
    fn the_brush_cannot_change_shape_in_the_middle_of_a_stroke() {
        let (mut s, mut ed) = paint_setup();
        ed.paint_pointer(&mut s, &press(Vec2::new(0.5, 0.5)));
        ed.set_brush_shape(BrushShape::Rect, 2);
        assert_eq!(
            ed.brush_shape(),
            BrushShape::Stroke,
            "한 획이 두 모양으로 섞인다"
        );
        ed.paint_pointer(&mut s, &release_at(Vec2::new(0.5, 0.5)));
    }

    #[test]
    fn click_selects_and_empty_click_deselects() {
        let (mut s, a, _) = scene();
        let mut ed = Editing::default();

        ed.handle_pointer(&mut s, &press(Vec2::new(100.0, 100.0)));
        ed.handle_pointer(&mut s, &release_at(Vec2::new(100.0, 100.0)));
        assert_eq!(ed.selection(), &[Target::Item(a)]);

        ed.handle_pointer(&mut s, &press(Vec2::new(500.0, 500.0)));
        ed.handle_pointer(&mut s, &release_at(Vec2::new(500.0, 500.0)));
        assert!(ed.selection().is_empty());
    }

    #[test]
    fn no_hover_when_pointer_is_over_a_panel() {
        // 포인터 월드 좌표는 마커 위지만, 화면상으로는 패널이 가리고 있다
        let (mut s, _, _) = scene();
        let mut ed = Editing::default();
        let mut p = move_to(Vec2::new(100.0, 100.0));
        p.over_viewport = false;
        assert_eq!(ed.handle_pointer(&mut s, &p), None);
    }

    #[test]
    fn click_without_moving_does_not_create_history() {
        let (mut s, _, _) = scene();
        let mut ed = Editing::default();
        drag(
            &mut ed,
            &mut s,
            Vec2::new(100.0, 100.0),
            Vec2::new(100.0, 100.0),
        );
        assert!(ed.history().undo_label().is_none());
    }

    #[test]
    fn drag_moves_and_undo_redo_round_trips() {
        let (mut s, a, _) = scene();
        let mut ed = Editing::default();

        drag(
            &mut ed,
            &mut s,
            Vec2::new(100.0, 100.0),
            Vec2::new(250.0, 40.0),
        );
        assert_eq!(s.item(a).unwrap().pos, Vec2::new(250.0, 40.0));

        assert!(ed.undo(&mut s));
        assert_eq!(s.item(a).unwrap().pos, Vec2::new(100.0, 100.0));

        assert!(ed.redo(&mut s));
        assert_eq!(s.item(a).unwrap().pos, Vec2::new(250.0, 40.0));
    }

    #[test]
    fn shift_selection_moves_together_as_one_step() {
        let (mut s, a, b) = scene();
        let mut ed = Editing::default();

        ed.handle_pointer(&mut s, &press(Vec2::new(100.0, 100.0)));
        ed.handle_pointer(&mut s, &release_at(Vec2::new(100.0, 100.0)));
        let mut add = press(Vec2::new(-300.0, 50.0));
        add.additive = true;
        ed.handle_pointer(&mut s, &add);
        ed.handle_pointer(&mut s, &release_at(Vec2::new(-300.0, 50.0)));
        assert_eq!(ed.selection().len(), 2);

        // A 를 잡고 끌면 B 도 같은 만큼 따라온다
        drag(
            &mut ed,
            &mut s,
            Vec2::new(100.0, 100.0),
            Vec2::new(110.0, 130.0),
        );
        assert_eq!(s.item(a).unwrap().pos, Vec2::new(110.0, 130.0));
        assert_eq!(s.item(b).unwrap().pos, Vec2::new(-290.0, 80.0));

        // 한 번의 드래그 = 한 번의 언두
        ed.undo(&mut s);
        assert_eq!(s.item(a).unwrap().pos, Vec2::new(100.0, 100.0));
        assert_eq!(s.item(b).unwrap().pos, Vec2::new(-300.0, 50.0));
    }

    #[test]
    fn shift_click_on_selected_deselects_without_dragging() {
        let (mut s, a, _) = scene();
        let mut ed = Editing::default();
        ed.select(Target::Item(a), false);

        let mut p = press(Vec2::new(100.0, 100.0));
        p.additive = true;
        ed.handle_pointer(&mut s, &p);
        assert!(ed.selection().is_empty());
        assert!(!ed.is_dragging());
    }

    #[test]
    fn snap_aligns_anchor_to_grid() {
        let (mut s, a, _) = scene();
        let mut ed = Editing::default();

        ed.handle_pointer(&mut s, &press(Vec2::new(100.0, 100.0)));
        let mut m = move_to(Vec2::new(237.0, 162.0));
        m.snap = true;
        ed.handle_pointer(&mut s, &m);
        assert_eq!(s.item(a).unwrap().pos, Vec2::new(200.0, 200.0));
    }

    #[test]
    fn zone_handle_drag_resizes_and_undoes() {
        let (mut s, _, _) = scene();
        let mut ed = Editing::default();

        drag(
            &mut ed,
            &mut s,
            Vec2::new(1000.0, 1000.0),
            Vec2::new(1500.0, 1200.0),
        );
        assert_eq!(ed.selection(), &[Target::Zone]);
        assert_eq!(s.zone.max, Vec2::new(1500.0, 1200.0));
        assert_eq!(ed.history().undo_label().as_deref(), Some("존 경계 변경"));

        ed.undo(&mut s);
        assert_eq!(s.zone.max, Vec2::new(1000.0, 1000.0));
    }

    #[test]
    fn new_edit_clears_redo() {
        let (mut s, _, _) = scene();
        let mut ed = Editing::default();
        drag(
            &mut ed,
            &mut s,
            Vec2::new(100.0, 100.0),
            Vec2::new(150.0, 100.0),
        );
        ed.undo(&mut s);
        assert!(ed.history().redo_label().is_some());

        drag(
            &mut ed,
            &mut s,
            Vec2::new(-300.0, 50.0),
            Vec2::new(-200.0, 50.0),
        );
        assert!(
            ed.history().redo_label().is_none(),
            "새 편집 후 리두는 사라져야 한다"
        );
    }

    #[test]
    fn undo_during_drag_restores_and_cancels() {
        let (mut s, a, _) = scene();
        let mut ed = Editing::default();
        ed.handle_pointer(&mut s, &press(Vec2::new(100.0, 100.0)));
        ed.handle_pointer(&mut s, &move_to(Vec2::new(400.0, 400.0)));

        ed.undo(&mut s);
        assert_eq!(s.item(a).unwrap().pos, Vec2::new(100.0, 100.0));
        assert!(!ed.is_dragging());

        // 이어서 떼도 아무것도 기록되지 않는다
        ed.handle_pointer(&mut s, &release_at(Vec2::new(400.0, 400.0)));
        assert!(ed.history().undo_label().is_none());
    }

    #[test]
    fn inspector_edit_records_once_when_finished() {
        let (mut s, a, _) = scene();
        let mut ed = Editing::default();

        // 드래그 값 편집: 중간 값 여러 번 → 마지막에 finished
        for x in [110.0, 130.0, 160.0] {
            ed.apply_inspector(
                &mut s,
                InspectorEdit::ItemPos {
                    entity: a,
                    pos: Vec2::new(x, 100.0),
                    finished: false,
                },
            );
        }
        ed.apply_inspector(
            &mut s,
            InspectorEdit::ItemPos {
                entity: a,
                pos: Vec2::new(160.0, 100.0),
                finished: true,
            },
        );

        ed.undo(&mut s);
        assert_eq!(
            s.item(a).unwrap().pos,
            Vec2::new(100.0, 100.0),
            "언두 한 번에 편집 시작 전 값으로 돌아가야 한다"
        );
        assert!(ed.history().undo_label().is_none());
    }

    #[test]
    fn history_is_capped() {
        let (mut s, a, _) = scene();
        let mut ed = Editing::default();
        for i in 0..(HISTORY_LIMIT + 10) {
            ed.apply_inspector(
                &mut s,
                InspectorEdit::ItemPos {
                    entity: a,
                    pos: Vec2::new(i as f32, 0.0),
                    finished: true,
                },
            );
        }
        assert_eq!(ed.history.undo.len(), HISTORY_LIMIT);
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn rotate_handle_drag_turns_single_selection() {
        let (mut s, a, _) = scene();
        let mut ed = Editing::default();
        ed.select(Target::Item(a), false);

        // 방향 0 → 핸들은 마커 오른쪽(+X)에 있다
        let handle = crate::scene::rotate_handle_pos(s.item(a).unwrap(), PX);
        assert_eq!(
            ed.handle_pointer(&mut s, &move_to(handle)),
            Some(Pick::RotateHandle(a))
        );

        // 핸들을 마커 위쪽(+Y)으로 끌면 방향 90°
        drag(&mut ed, &mut s, handle, Vec2::new(100.0, 300.0));
        assert!(close(s.item(a).unwrap().orientation, PI / 2.0));
        assert_eq!(
            s.item(a).unwrap().pos,
            Vec2::new(100.0, 100.0),
            "위치는 그대로"
        );
        assert_eq!(ed.history().undo_label().as_deref(), Some("회전"));

        ed.undo(&mut s);
        assert!(close(s.item(a).unwrap().orientation, 0.0));
    }

    #[test]
    fn rotate_handles_only_on_selected_markers() {
        let (mut s, a, b) = scene();
        let mut ed = Editing::default();
        ed.select(Target::Item(a), false);
        assert_eq!(ed.rotatable(), [a]);
        // 고르지 않은 마커에는 손잡이가 없다.
        let handle_b = crate::scene::rotate_handle_pos(s.item(b).unwrap(), PX);
        assert_ne!(
            ed.handle_pointer(&mut s, &move_to(handle_b)),
            Some(Pick::RotateHandle(b))
        );
        ed.select(Target::Item(b), true);
        assert_eq!(ed.rotatable(), [a, b]);
        assert_eq!(
            ed.handle_pointer(&mut s, &move_to(handle_b)),
            Some(Pick::RotateHandle(b))
        );
    }

    #[test]
    fn dragging_one_handle_turns_every_selected_marker_by_the_same_angle() {
        let (mut s, a, b) = scene();
        s.item_mut(b).unwrap().orientation = 90f32.to_radians();
        let mut ed = Editing::default();
        ed.select(Target::Item(a), false);
        ed.select(Target::Item(b), true);

        // A(방향 0)의 손잡이를 잡고 45° 쪽으로 — A 는 45°, B 는 90 + 45 = 135°. 차이는 그대로다.
        let handle = crate::scene::rotate_handle_pos(s.item(a).unwrap(), PX);
        ed.handle_pointer(&mut s, &press(handle));
        let at = Vec2::new(100.0, 100.0) + units::heading_to_dir(45f32.to_radians()) * 50.0;
        ed.handle_pointer(&mut s, &move_to(at));
        ed.handle_pointer(&mut s, &release_at(at));
        assert!(close(s.item(a).unwrap().orientation, 45f32.to_radians()));
        assert!(close(s.item(b).unwrap().orientation, 135f32.to_radians()));

        ed.undo(&mut s);
        assert!(
            close(s.item(a).unwrap().orientation, 0.0),
            "한 스텝으로 둘 다"
        );
        assert!(close(s.item(b).unwrap().orientation, 90f32.to_radians()));
    }

    #[test]
    fn shift_turns_the_whole_group_around_its_center_in_one_step() {
        let (mut s, a, b) = scene();
        let (pa, pb) = (s.item(a).unwrap().pos, s.item(b).unwrap().pos);
        let center = (pa + pb) * 0.5;
        let mut ed = Editing::default();
        ed.select(Target::Item(a), false);
        ed.select(Target::Item(b), true);

        // A 의 손잡이를 Shift 로 잡고 무리 중심 둘레로 90° (반시계).
        let handle = crate::scene::rotate_handle_pos(s.item(a).unwrap(), PX);
        ed.handle_pointer(
            &mut s,
            &PointerInput {
                additive: true,
                ..press(handle)
            },
        );
        let turn = Vec2::from_angle(90f32.to_radians());
        let at = center + turn.rotate(handle - center);
        ed.handle_pointer(&mut s, &move_to(at));
        ed.handle_pointer(&mut s, &release_at(at));

        let near = |p: Vec2, q: Vec2| p.distance(q) < 1e-2;
        assert!(near(
            s.item(a).unwrap().pos,
            center + turn.rotate(pa - center)
        ));
        assert!(near(
            s.item(b).unwrap().pos,
            center + turn.rotate(pb - center)
        ));
        assert!(close(s.item(a).unwrap().orientation, 90f32.to_radians()));
        assert!(close(s.item(b).unwrap().orientation, 90f32.to_radians()));
        assert_eq!(ed.history().undo_label().as_deref(), Some("2개 무리 회전"));

        // 위치와 방향이 한 스텝으로 돌아온다.
        ed.undo(&mut s);
        assert_eq!((s.item(a).unwrap().pos, s.item(b).unwrap().pos), (pa, pb));
        assert!(close(s.item(a).unwrap().orientation, 0.0));
    }

    #[test]
    fn duplicate_copies_beside_and_selects_the_copies_in_one_step() {
        let (mut s, a, b) = scene();
        s.item_mut(b).unwrap().actor = ActorId::new(101);
        s.item_mut(b).unwrap().overrides.max_hp = Some(333);
        s.item_mut(b).unwrap().orientation = 1.0;
        let mut ed = Editing::default();
        ed.select(Target::Item(a), false);
        ed.select(Target::Item(b), true);
        let before = s.items.len();

        assert_eq!(ed.duplicate_selected(&mut s), 2);
        assert_eq!(s.items.len(), before + 2);
        let copy_b = s.items.last().unwrap().clone();
        assert_eq!(copy_b.name, "B (2)");
        assert_eq!(copy_b.pos, Vec2::new(-300.0, 50.0) + DUPLICATE_OFFSET);
        assert_eq!(
            (copy_b.actor, copy_b.overrides.max_hp, copy_b.orientation),
            (ActorId::new(101), Some(333), 1.0),
            "타입·덮어쓰기·방향이 따라간다"
        );
        assert_ne!(copy_b.entity, b);
        assert_eq!(ed.rotatable().len(), 2);
        assert!(
            ed.is_selected(Target::Item(copy_b.entity)),
            "복사본이 선택된다"
        );
        assert!(!ed.is_selected(Target::Item(b)));

        // 복사본을 또 복제하면 (3) — (2) (2) 가 되지 않는다.
        ed.select(Target::Item(copy_b.entity), false);
        ed.duplicate_selected(&mut s);
        assert_eq!(s.items.last().unwrap().name, "B (3)");

        ed.undo(&mut s);
        ed.undo(&mut s);
        assert_eq!(s.items.len(), before, "복제 한 번 = 언두 한 스텝");
        ed.redo(&mut s);
        assert_eq!(s.items.last().unwrap().entity, s.items[before + 1].entity);
    }

    #[test]
    fn duplicate_with_nothing_selected_records_nothing() {
        let (mut s, _, _) = scene();
        let mut ed = Editing::default();
        ed.select(Target::Zone, false);
        assert_eq!(ed.duplicate_selected(&mut s), 0);
        assert!(ed.history().undo_label().is_none());
    }

    #[test]
    fn rotate_snap_is_15_degrees() {
        let (mut s, a, _) = scene();
        let mut ed = Editing::default();
        ed.select(Target::Item(a), false);
        let handle = crate::scene::rotate_handle_pos(s.item(a).unwrap(), PX);

        ed.handle_pointer(&mut s, &press(handle));
        // 중심에서 약 37° 방향
        let mut m =
            move_to(Vec2::new(100.0, 100.0) + units::heading_to_dir(37f32.to_radians()) * 50.0);
        m.snap = true;
        ed.handle_pointer(&mut s, &m);
        assert!(close(s.item(a).unwrap().orientation, 30f32.to_radians()));
    }

    #[test]
    fn heading_edit_normalizes_and_records_once() {
        let (mut s, a, _) = scene();
        let mut ed = Editing::default();
        for deg in [-10.0f32, -45.0, -90.0] {
            ed.apply_inspector(
                &mut s,
                InspectorEdit::ItemHeading {
                    entity: a,
                    heading: deg.to_radians(),
                    finished: deg == -90.0,
                },
            );
        }
        // -90° → 270°
        assert!(close(s.item(a).unwrap().orientation, 1.5 * PI));
        ed.undo(&mut s);
        assert!(close(s.item(a).unwrap().orientation, 0.0));
        assert!(ed.history().undo_label().is_none());
    }

    #[test]
    fn state_id_tracks_undo_back_to_the_saved_point() {
        let (mut s, _, _) = scene();
        let mut ed = Editing::default();
        let saved = ed.history().state_id();

        ed.add_item(&mut s, ItemKind::Npc, Vec2::ZERO);
        let one = ed.history().state_id();
        assert_ne!(one, saved, "편집했는데 상태가 같다");

        ed.undo(&mut s);
        assert_eq!(ed.history().state_id(), saved, "저장 시점으로 되돌아왔다");
        ed.redo(&mut s);
        assert_eq!(ed.history().state_id(), one);

        // 되돌린 뒤 다른 편집을 하면, 개수가 같아도 다른 상태다.
        ed.undo(&mut s);
        ed.add_item(&mut s, ItemKind::Monster, Vec2::ZERO);
        assert_ne!(ed.history().state_id(), one);
        assert_ne!(ed.history().state_id(), saved);
    }

    #[test]
    fn state_id_survives_history_trimming() {
        let (mut s, _, _) = scene();
        let mut ed = Editing::default();
        for _ in 0..HISTORY_LIMIT + 5 {
            ed.add_item(&mut s, ItemKind::Npc, Vec2::ZERO);
        }
        let top = ed.history().state_id();
        while ed.undo(&mut s) {}
        // 버린 기록이 있으니 "처음 상태(0)" 로 돌아간 것이 아니다.
        assert_ne!(ed.history().state_id(), 0);
        assert_ne!(ed.history().state_id(), top);
    }

    #[test]
    fn add_then_undo_redo_keeps_same_entity() {
        let (mut s, _, _) = scene();
        let mut ed = Editing::default();
        let e = ed.add_item(&mut s, ItemKind::Npc, Vec2::new(5.0, 5.0));
        assert_eq!(s.item(e).unwrap().name, "NPC #1");
        assert_eq!(ed.selection(), &[Target::Item(e)]);

        ed.undo(&mut s);
        assert!(s.item(e).is_none());
        assert!(ed.selection().is_empty(), "사라진 항목은 선택에서도 빠진다");

        ed.redo(&mut s);
        assert_eq!(
            s.item(e).unwrap().pos,
            Vec2::new(5.0, 5.0),
            "같은 핸들로 되살아난다"
        );
    }

    #[test]
    fn new_names_fill_the_lowest_free_number() {
        let (mut s, _, _) = scene();
        let mut ed = Editing::default();
        let first = ed.add_item(&mut s, ItemKind::Monster, Vec2::ZERO);
        ed.add_item(&mut s, ItemKind::Monster, Vec2::ZERO);
        ed.select(Target::Item(first), false);
        ed.delete_selected(&mut s);
        let again = ed.add_item(&mut s, ItemKind::Monster, Vec2::ZERO);
        assert_eq!(s.item(again).unwrap().name, "몬스터 #1");
    }

    #[test]
    fn delete_restores_original_order_on_undo() {
        let (mut s, a, b) = scene();
        let c = s.add("C", ItemKind::Npc, Vec2::new(0.0, -300.0), 20.0);
        let mut ed = Editing::default();
        // A 와 C 를 지운다 (가운데 B 는 남김). 선택 순서를 목록 순서와 다르게.
        ed.select(Target::Item(c), false);
        ed.select(Target::Item(a), true);
        ed.select(Target::Zone, true);

        assert!(ed.delete_selected(&mut s));
        assert_eq!(s.items.iter().map(|i| i.entity).collect::<Vec<_>>(), [b]);
        assert_eq!(
            ed.selection(),
            &[Target::Zone],
            "존은 지워지지 않고 선택에 남는다"
        );
        assert_eq!(ed.history().undo_label().as_deref(), Some("2개 삭제"));

        ed.undo(&mut s);
        assert_eq!(
            s.items.iter().map(|i| i.entity).collect::<Vec<_>>(),
            [a, b, c],
            "원래 자리로 돌아와야 그리기·피킹 순서가 유지된다"
        );
    }

    #[test]
    fn delete_with_nothing_selected_records_nothing() {
        let (mut s, _, _) = scene();
        let mut ed = Editing::default();
        ed.select(Target::Zone, false);
        assert!(!ed.delete_selected(&mut s));
        assert!(ed.history().undo_label().is_none());
    }

    #[test]
    fn box_drag_on_empty_space_selects_overlapping_markers() {
        let (mut s, a, b) = scene();
        let mut ed = Editing::default();

        // A(100,100) 만 감싸는 박스
        ed.handle_pointer(&mut s, &press(Vec2::new(50.0, 50.0)));
        ed.handle_pointer(&mut s, &move_to(Vec2::new(150.0, 150.0)));
        assert_eq!(ed.selection(), &[Target::Item(a)], "끄는 중에도 반영된다");
        assert!(ed.box_rect().is_some());
        ed.handle_pointer(&mut s, &release_at(Vec2::new(150.0, 150.0)));
        assert!(ed.box_rect().is_none());
        assert!(ed.history().undo_label().is_none(), "선택은 편집이 아니다");

        // Shift 박스는 기존 선택에 더한다
        let mut p = press(Vec2::new(-350.0, 0.0));
        p.additive = true;
        ed.handle_pointer(&mut s, &p);
        ed.handle_pointer(&mut s, &release_at(Vec2::new(-250.0, 100.0)));
        assert_eq!(ed.selection(), &[Target::Item(a), Target::Item(b)]);
    }

    #[test]
    fn shrinking_box_drops_markers_again() {
        let (mut s, a, _) = scene();
        let mut ed = Editing::default();
        ed.handle_pointer(&mut s, &press(Vec2::new(50.0, 50.0)));
        ed.handle_pointer(&mut s, &move_to(Vec2::new(150.0, 150.0)));
        assert!(ed.is_selected(Target::Item(a)));
        ed.handle_pointer(&mut s, &move_to(Vec2::new(60.0, 60.0)));
        assert!(ed.selection().is_empty());
    }
}
