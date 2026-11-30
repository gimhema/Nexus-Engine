//! WorldCanvas 맵 조각 (`*.map.ron`) — 칸 규칙과 칸 그림을 **WorldCanvas 가 만든다**.
//!
//! 존 파일이 `map: Some("assets/worldcanvas/world/meadow_a.map.ron")` 처럼 조각을 가리키면, 그 존의
//! 칸(규칙)은 이 파일에서 온다. 존 파일에는 칸을 적지 않고(`runs` 가 빈다) 마커·그림 층만 남는다 —
//! 두 툴이 같은 파일을 덮어쓰지 않게. 조각을 고치려면 WorldCanvas 원본을 고치고 `worldcanvas build`.
//!
//! # 파일 모양 (WorldCanvas `src/world.rs` 가 쓴다)
//!
//! ```ron
//! (
//!     version: 1,
//!     name: "meadow_a",
//!     tileset: "meadow.png",            // 이 파일 폴더 기준
//!     cell: (16, 16),                   // 타일셋 한 칸 (px)
//!     tileset_columns: 7,
//!     width: 32, height: 10,            // 칸 수 — y = 0 이 맨 아래 행
//!     runs: [ (y: 0, x: 0, len: 32, walkable: false, level: 0, ramp: false, block: 9), … ],
//!     art:  [ (y: 0, x: 0, len: 32, tile: 2), … ],
//! )
//! ```
//!
//! `runs` 는 존 파일 `tiles.runs` 와 같은 뜻이다. `art` 는 칸마다 타일셋 그림 번호(행 우선, 0 부터).
//!
//! # 그림은 칸이 처음 그대로일 때만
//!
//! 플레이 중에는 블록을 부수고 놓는다. 그래서 칸 그림은 **그 칸의 지금 타일이 조각의 타일과 같을 때만**
//! 그리고, 달라졌으면 그리지 않는다 — 그 칸은 원래대로 도형(`tiles::build_side`)과 놓은 블록 색이 그린다.
//! 비교는 월드 미터로 한다: 씬 맵은 존 경계를 고칠 때 칸 번호가 밀리고(`fit_tiles_to_zone`), 플레이 맵은
//! 존 전체로 늘어나지만 월드 위치는 그대로다.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use nexus_assets::Image;
use nexus_core::{Camera2d, Vec2};
use nexus_render::{RenderCommand, Renderer, TextureId, UvRect};
use nexus_sim::{BlockId, Tile, TileCoord, TileMap};
use serde::Deserialize;

use crate::zone_file::MAX_TILEMAP_SIDE;

/// 한 프레임에 그릴 칸 그림 수 상한 — `tiles.rs`·`terrain.rs` 와 같은 이유.
const MAX_PER_FRAME: usize = 8192;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MapFile {
    version: u32,
    /// 조각 이름 — 사람이 읽으라고 적힌다 (파일 이름과 같다).
    #[allow(dead_code)]
    name: String,
    tileset: String,
    cell: (u32, u32),
    tileset_columns: u32,
    width: u32,
    height: u32,
    runs: Vec<RunFile>,
    art: Vec<ArtFile>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RunFile {
    y: u32,
    x: u32,
    len: u32,
    walkable: bool,
    level: u8,
    ramp: bool,
    #[serde(default)]
    block: u16,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ArtFile {
    y: u32,
    x: u32,
    len: u32,
    tile: u16,
}

/// 읽고 검사를 마친 조각.
#[derive(Debug)]
pub(crate) struct MapPiece {
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// 기본이 아닌 칸 — 조각 안 칸 좌표.
    tiles: Vec<(TileCoord, Tile)>,
    /// 칸 그림 번호 — 조각 안 칸 좌표.
    art: Vec<(TileCoord, u16)>,
    /// 타일셋 PNG 경로 (작업 디렉터리 기준으로 푼 것).
    tileset: PathBuf,
    cell: (u32, u32),
    columns: u32,
}

/// 파일에서 읽는다. 경로는 작업 디렉터리 기준이다 (`data/…`·`assets/…` 와 같은 규칙).
pub(crate) fn load(path: &Path) -> Result<MapPiece, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("맵 조각을 열 수 없음 ({}): {e}", path.display()))?;
    let dir = path.parent().unwrap_or(Path::new(""));
    parse(&text, dir).map_err(|e| format!("{}: {e}", path.display()))
}

/// `dir` 은 타일셋 경로의 기준 — 맵 조각 파일이 있는 폴더.
fn parse(text: &str, dir: &Path) -> Result<MapPiece, String> {
    let f: MapFile = ron::from_str(text).map_err(|e| format!("맵 조각을 읽을 수 없음 — {e}"))?;
    if f.version != 1 {
        return Err(format!("맵 조각 형식 {} 은(는) 읽을 수 없음", f.version));
    }
    if !(1..=MAX_TILEMAP_SIDE).contains(&f.width) || !(1..=MAX_TILEMAP_SIDE).contains(&f.height) {
        return Err(format!(
            "맵 조각 크기 {}×{} 는 허용 범위(1~{MAX_TILEMAP_SIDE}) 밖",
            f.width, f.height
        ));
    }
    if f.cell.0 == 0 || f.cell.1 == 0 || f.tileset_columns == 0 {
        return Err(String::from("cell·tileset_columns 는 0 이 될 수 없음"));
    }
    let span = |y: u32, x: u32, len: u32, what: &str| {
        let end = x.checked_add(len);
        if len == 0 || y >= f.height || end.is_none_or(|e| e > f.width) {
            Err(format!(
                "{what} 행 (y {y}, x {x}, {len}칸) 이(가) 조각 밖이거나 비었음"
            ))
        } else {
            Ok(x..x + len)
        }
    };
    let mut tiles = Vec::new();
    for r in &f.runs {
        let tile = Tile {
            walkable: r.walkable,
            level: r.level,
            ramp: r.ramp,
            block: BlockId(r.block),
            built: false,
        };
        for x in span(r.y, r.x, r.len, "칸")? {
            tiles.push((TileCoord::new(x as i32, r.y as i32), tile));
        }
    }
    let mut art = Vec::new();
    for a in &f.art {
        for x in span(a.y, a.x, a.len, "그림")? {
            art.push((TileCoord::new(x as i32, a.y as i32), a.tile));
        }
    }
    Ok(MapPiece {
        width: f.width,
        height: f.height,
        tiles,
        art,
        tileset: dir.join(&f.tileset),
        cell: f.cell,
        columns: f.tileset_columns,
    })
}

impl MapPiece {
    /// 조각의 칸으로 타일맵을 만든다. `origin` 은 칸 (0, 0) 의 왼쪽 아래 모서리 (m).
    pub(crate) fn tile_map(&self, origin: Vec2, tile_size: f32) -> TileMap {
        let mut map = TileMap::new(self.width, self.height, tile_size, origin, Tile::default());
        for &(at, tile) in &self.tiles {
            map.set(at, tile);
        }
        map
    }
}

/// 존 파일이 가리키는 조각 — 씬이 들고 있다가 저장할 때 그대로 적는다.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MapLink {
    /// 존 파일에 적힌 경로 그대로 (작업 디렉터리 기준).
    pub(crate) path: String,
    /// 조각 칸 (0, 0) 의 왼쪽 아래 모서리 (m) — 존 파일 `tiles.origin`.
    pub(crate) origin: Vec2,
    pub(crate) tile_size: f32,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

/// GPU 에 올린 칸 그림.
#[derive(Debug)]
pub(crate) struct MapArt {
    link: MapLink,
    texture: TextureId,
    /// 조각 칸 → (그림 UV, 조각이 정한 타일).
    cells: BTreeMap<TileCoord, (UvRect, Tile)>,
}

impl MapArt {
    /// 조각의 그림을 올린다.
    fn load(renderer: &mut impl Renderer, link: &MapLink) -> Result<Self, String> {
        let piece = load(Path::new(&link.path))?;
        let bytes = std::fs::read(&piece.tileset)
            .map_err(|e| format!("타일셋 ({}): {e}", piece.tileset.display()))?;
        let image = Image::decode_png(&bytes)
            .map_err(|e| format!("타일셋 ({}): {e}", piece.tileset.display()))?;
        let (cw, ch) = piece.cell;
        let (iw, ih) = (image.width(), image.height());
        let rows = ih / ch;
        let count = piece.columns * rows;
        let rules: BTreeMap<TileCoord, Tile> = piece.tiles.iter().copied().collect();
        let mut cells = BTreeMap::new();
        for &(at, tile) in &piece.art {
            if u32::from(tile) >= count {
                return Err(format!(
                    "{}: 그림 번호 {tile} 이(가) 타일셋({}칸) 밖",
                    link.path, count
                ));
            }
            let (col, row) = (
                u32::from(tile) % piece.columns,
                u32::from(tile) / piece.columns,
            );
            let uv = UvRect {
                min: Vec2::new((col * cw) as f32 / iw as f32, (row * ch) as f32 / ih as f32),
                max: Vec2::new(
                    ((col + 1) * cw) as f32 / iw as f32,
                    ((row + 1) * ch) as f32 / ih as f32,
                ),
            };
            cells.insert(at, (uv, rules.get(&at).copied().unwrap_or_default()));
        }
        let texture = renderer
            .load_texture(&image.desc("map tileset"))
            .map_err(|e| format!("타일셋 ({}): {e}", piece.tileset.display()))?;
        Ok(Self {
            link: link.clone(),
            texture,
            cells,
        })
    }

    /// 조각 칸의 중심 (월드 m).
    fn center(&self, at: TileCoord) -> Vec2 {
        let s = self.link.tile_size;
        self.link.origin + Vec2::new((at.x as f32 + 0.5) * s, (at.y as f32 + 0.5) * s)
    }

    /// `map` 의 칸 `at` 을 이 그림이 덮는가 — 조각에 그림이 있고 그 칸이 처음 그대로일 때.
    pub(crate) fn covers(&self, map: &TileMap, at: TileCoord) -> bool {
        let rel = self.link_coord(map.tile_center(at));
        self.cells
            .get(&rel)
            .is_some_and(|(_, original)| map.get(at) == Some(*original))
    }

    fn link_coord(&self, world: Vec2) -> TileCoord {
        let p = (world - self.link.origin) / self.link.tile_size;
        TileCoord::new(p.x.floor() as i32, p.y.floor() as i32)
    }

    /// 보이는 칸 그림을 그린다. `map` 은 지금 칸(씬 맵이나 플레이 맵) — 바뀐 칸은 건너뛴다.
    pub(crate) fn build(
        &self,
        map: &TileMap,
        camera: &Camera2d,
        depth_bias: f32,
        out: &mut Vec<RenderCommand>,
    ) {
        let (lo, hi) = camera.visible_bounds();
        let (lo, hi) = (self.link_coord(lo), self.link_coord(hi));
        let size = Vec2::splat(self.link.tile_size);
        let mut drawn = 0;
        for (&at, &(uv, original)) in &self.cells {
            if at.x < lo.x || at.x > hi.x || at.y < lo.y || at.y > hi.y {
                continue;
            }
            if drawn >= MAX_PER_FRAME {
                return;
            }
            let center = self.center(at);
            if map.get(map.world_to_tile(center)) != Some(original) {
                continue;
            }
            drawn += 1;
            out.push(RenderCommand::DrawRect {
                center,
                size,
                rotation: 0.0,
                z: 0.0,
                depth_bias,
                // 그림 그대로 — 색을 곱하지 않는다.
                color: [1.0; 4],
                uv,
                texture: self.texture,
            });
        }
    }
}

/// 씬이 가리키는 조각과 올려 둔 그림을 맞춘다 — 존을 열 때마다 바뀔 수 있다.
#[derive(Debug, Default)]
pub(crate) struct MapArtSlot {
    loaded: Option<MapArt>,
    /// 마지막으로 실패한 조각 — 같은 오류를 매 프레임 내지 않게.
    failed: Option<MapLink>,
}

impl MapArtSlot {
    pub(crate) fn get(&self) -> Option<&MapArt> {
        self.loaded.as_ref()
    }

    /// `link` 와 다른 그림이 올라가 있으면 바꾼다. 프레임 바깥에서 부른다(텍스처를 올리고 내린다).
    ///
    /// # Errors
    /// 새로 읽다 실패한 경우만 — 호출자가 알림으로 띄운다. 실패하면 칸 그림 없이 도형으로 그린다.
    pub(crate) fn sync(
        &mut self,
        renderer: &mut impl Renderer,
        link: Option<&MapLink>,
    ) -> Result<(), String> {
        if self.loaded.as_ref().map(|a| &a.link) == link || self.failed.as_ref() == link {
            return Ok(());
        }
        if let Some(old) = self.loaded.take() {
            let _ = renderer.unload_texture(old.texture);
        }
        self.failed = None;
        let Some(link) = link else {
            return Ok(());
        };
        match MapArt::load(renderer, link) {
            Ok(art) => {
                self.loaded = Some(art);
                Ok(())
            }
            Err(e) => {
                self.failed = Some(link.clone());
                Err(e)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PIECE: &str = r#"(
    version: 1,
    name: "a",
    tileset: "t.png",
    cell: (16, 16),
    tileset_columns: 4,
    width: 5,
    height: 3,
    runs: [
        (y: 0, x: 0, len: 5, walkable: false, level: 0, ramp: false, block: 1),
        (y: 2, x: 4, len: 1, walkable: true, level: 1, ramp: false, block: 2),
    ],
    art: [
        (y: 0, x: 0, len: 5, tile: 0),
        (y: 1, x: 1, len: 1, tile: 3),
    ],
)"#;

    #[test]
    fn a_piece_becomes_a_tile_map_with_y_zero_at_the_bottom() {
        let piece = parse(PIECE, Path::new("assets/world")).unwrap();
        assert_eq!(piece.tileset, Path::new("assets/world").join("t.png"));
        let map = piece.tile_map(Vec2::new(-2.0, 0.0), 1.0);
        assert_eq!((map.width(), map.height()), (5, 3));
        let floor = map.get(TileCoord::new(3, 0)).unwrap();
        assert!(!floor.walkable);
        assert_eq!(floor.block, BlockId(1));
        let plank = map.get(TileCoord::new(4, 2)).unwrap();
        assert_eq!(
            (plank.walkable, plank.level, plank.block),
            (true, 1, BlockId(2))
        );
        // 그림만 있는 칸(배경)은 기본 타일
        assert_eq!(map.get(TileCoord::new(1, 1)), Some(Tile::default()));
        // 월드 위치: 칸 (0, 0) 의 왼쪽 아래가 origin
        assert_eq!(
            map.world_to_tile(Vec2::new(-1.5, 0.5)),
            TileCoord::new(0, 0)
        );
    }

    /// 존 파일이 조각을 가리키면 칸은 조각에서 오고, 저장할 때는 칸 대신 링크만 적는다.
    #[test]
    fn a_zone_that_points_at_a_piece_round_trips_without_copying_its_tiles() {
        let dir = std::env::temp_dir().join(format!("nexus-map-piece-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let piece_path = dir.join("a.map.ron");
        std::fs::write(&piece_path, PIECE).unwrap();
        let link = piece_path.to_string_lossy().replace('\\', "/");
        let zone = format!(
            "(version: 1, bounds: (min: (-10.0, -2.0), max: (10.0, 8.0)), \
             tiles: (origin: (-2.0, 0.0), tile_size: 1.0, width: 1, height: 1, runs: []), \
             map: Some(\"{link}\"), markers: [])"
        );
        let scene = crate::zone_file::from_ron(&zone).unwrap();
        let map = scene.map.as_ref().unwrap();
        assert_eq!(
            (map.width, map.height, map.origin),
            (5, 3, Vec2::new(-2.0, 0.0))
        );
        assert!(!scene.tiles.get(TileCoord::new(0, 0)).unwrap().walkable);

        let saved = crate::zone_file::to_ron(&scene);
        assert!(saved.contains(&format!("map: Some(\"{link}\")")), "{saved}");
        assert!(
            saved.contains("runs: []"),
            "칸을 존 파일에 베끼지 않는다: {saved}"
        );
        assert!(saved.contains("width: 5") && saved.contains("height: 3"));
        let again = crate::zone_file::from_ron(&saved).unwrap();
        assert_eq!(again.tiles.runs(), scene.tiles.runs());

        // 칸을 적은 존이 조각도 가리키면 어느 쪽이 맞는지 모른다 — 거절
        let both = zone.replace(
            "runs: []",
            "runs: [(y: 0, x: 0, len: 1, walkable: false, level: 0, ramp: false)]",
        );
        assert!(
            crate::zone_file::from_ron(&both)
                .unwrap_err()
                .contains("runs")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn broken_pieces_are_rejected_with_reasons() {
        let out = PIECE.replace("x: 4, len: 1, walkable", "x: 4, len: 2, walkable");
        assert!(parse(&out, Path::new("")).unwrap_err().contains("조각 밖"));
        let ver = PIECE.replace("version: 1", "version: 9");
        assert!(parse(&ver, Path::new("")).unwrap_err().contains("형식"));
        let big = PIECE.replace("width: 5", "width: 99999");
        assert!(
            parse(&big, Path::new(""))
                .unwrap_err()
                .contains("허용 범위")
        );
    }
}
