//! 존 파일 — 편집 중인 씬의 저장/로드 (S7-2).
//!
//! 형식은 **RON** (`*.zone.ron`). 에디터가 쓰는 저작 파일이라 사람이 읽고 고칠 수 있고 주석을 달 수 있다.
//! 서버 `ZoneConfig` 로 내보내는 것은 이 파일과 별개다 (단계 2).
//!
//! # 파일 구조는 내부 구조와 따로 둔다
//!
//! 여기의 `*File` 타입만 직렬화한다. `Scene`·`Item`·`TileMap` 에 serde 를 붙이지 않는 이유:
//!
//! - 내부 구조에는 **저장하면 안 되는 것**이 있다 — `Entity` 핸들은 실행마다 다르다.
//! - 내부 구조를 고칠 때마다 파일 형식이 따라 바뀌면 옛 파일을 못 읽는다. 둘을 떼어 두면
//!   형식은 `version` 과 이 모듈에서만 관리된다.
//! - `nexus-core` / `nexus-sim` 이 직렬화 의존성을 갖지 않는다 (I/O 없는 크레이트 유지).
//!
//! # 타일은 기본값이 아닌 칸만
//!
//! 대부분의 칸이 기본값(걸을 수 있는 레벨 0)이라 **바뀐 칸만** 적는다. 나중에 실행 중 저장소를
//! 청크로 나누더라도 이 형식은 그대로 쓸 수 있다.
//!
//! # 크로스플랫폼
//!
//! 줄바꿈은 **항상 `\n`** 이다. `ron` 의 기본값은 Windows 에서 `\r\n` 이라 그대로 두면 같은 존을
//! OS 마다 다른 파일로 저장해 git 에서 매번 바뀐 것으로 보인다. 경로는 `Path` 로만 다룬다.

use std::path::{Path, PathBuf};

use nexus_core::{Vec2, World, units};
use nexus_sim::{AiKind, Tile, TileCoord, TileMap};
use serde::{Deserialize, Serialize};

use crate::scene::{ItemKind, MIN_ZONE_SIZE, Overrides, Scene, ZoneBounds};

/// 지금 쓰는 형식 번호. 형식이 바뀌면 올리고, 옛 번호를 읽는 길을 남긴다.
pub(crate) const FORMAT_VERSION: u32 = 1;
/// 존 파일을 두는 기본 폴더 (작업 디렉터리 기준). 파일 이름은 전부 소문자로.
pub(crate) const ZONE_DIR: &str = "zones";
/// 확장자.
pub(crate) const EXTENSION: &str = ".zone.ron";
/// 타일맵 한 변의 상한. 잘못된 파일이 수십 GB 를 할당하지 않도록.
pub(crate) const MAX_TILEMAP_SIDE: u32 = 4096;

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct ZoneFile {
    version: u32,
    /// 존 경계 AABB (m, XY). 서버 `ZoneConfig::boundsMin/Max` 의 XY.
    bounds: BoundsFile,
    tiles: TilesFile,
    /// WorldCanvas 맵 조각 (`*.map.ron`, 작업 디렉터리 기준) — 있으면 칸은 거기서 오고 `tiles.runs` 는 빈다.
    /// `tiles` 의 origin·tile_size 는 조각을 놓을 자리, width·height 는 조각 크기를 적어 둔다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    map: Option<String>,
    /// 칸마다 칠한 **지면 그림** 번호 (`data/terrain.ron`). 타일(규칙)과는 별개의 층이다.
    ///
    /// 그림을 쓰지 않는 존도 있으므로 생략 가능하게 둔다 — 이 필드가 없는 예전 파일도 읽힌다.
    #[serde(default)]
    art: Vec<ArtRunFile>,
    /// 칸마다 놓인 **정적 오브젝트**(건물·소품). 지면과 다른 층이라 따로 적는다 —
    /// 건물이 지면 그림을 덮어쓰지 않는다.
    #[serde(default)]
    props: Vec<ArtRunFile>,
    markers: Vec<MarkerFile>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct BoundsFile {
    min: [f32; 2],
    max: [f32; 2],
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct TilesFile {
    /// 타일 (0, 0) 의 왼쪽 아래 모서리 (m).
    origin: [f32; 2],
    tile_size: f32,
    width: u32,
    height: u32,
    /// 기본값(걸을 수 있음·레벨 0·경사로 아님)이 **아닌** 칸만, 가로로 이어진 같은 칸은 한 줄로.
    runs: Vec<RunFile>,
}

/// 한 행에서 `x` 부터 `len` 칸이 같은 타일이다.
///
/// 칸마다 적으면 12×12 고지대 하나가 144 항목이 된다. 저작한 지형은 대부분 직사각형이라
/// 행 단위로 묶으면 파일이 사람이 읽을 만한 크기로 줄고, diff 도 바뀐 행만 보인다.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct RunFile {
    y: u32,
    x: u32,
    len: u32,
    walkable: bool,
    level: u8,
    ramp: bool,
    /// 블록 번호 (`rules.ron` 의 `blocks`). 0(정하지 않음)은 쓰지 않는다 — 예전 파일과 바이트가 같다.
    #[serde(default, skip_serializing_if = "is_zero_u16")]
    block: u16,
    /// 플레이어가 놓은 칸 — 저장 파일의 지형 차분에서만 나온다. 저작한 존에서는 늘 거짓.
    #[serde(default, skip_serializing_if = "is_false")]
    built: bool,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero_u16(n: &u16) -> bool {
    *n == 0
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_false(b: &bool) -> bool {
    !*b
}

/// 한 행에서 `x` 부터 `len` 칸이 같은 그림이다. 타일 행 묶음과 같은 이유로 묶는다.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct ArtRunFile {
    y: u32,
    x: u32,
    len: u32,
    /// `data/terrain.ron` 의 그림 번호. 0(그림 없음)은 저장하지 않는다.
    id: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
enum MarkerKindFile {
    Player,
    Npc,
    Monster,
    /// 포털 (R6) — 액터를 세우지 않는다. `size` 가 구역 지름, 목적지는 `portal`.
    Portal,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct MarkerFile {
    name: String,
    kind: MarkerKindFile,
    /// 스폰할 **액터 타입** 번호 (`data/rules.ron` 의 `actors`). 0 이면 종류별 기본값.
    ///
    /// 생략 가능하게 둔다 — 이 필드가 없는 예전 파일도 읽힌다.
    #[serde(default)]
    actor: u32,
    /// 이 마커에만 적용하는 수치 (P1-4). 덮어쓴 것이 없으면 **쓰지 않는다** — 대부분의 마커는
    /// 타입 값을 그대로 쓰므로 파일이 부풀지 않고, 이 필드가 없는 예전 파일도 그대로 읽힌다.
    #[serde(default, skip_serializing_if = "OverridesFile::is_empty")]
    overrides: OverridesFile,
    /// 위치 (m, XY).
    pos: [f32; 2],
    /// 점유 크기, 한 변 (m).
    size: f32,
    /// 방향 (라디안, 0 = +X, 반시계 +).
    orientation: f32,
    /// 스폰 영역 — 몇 마리를 어느 반경에. 기본값(한 마리·제자리)이면 쓰지 않는다.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    count: u32,
    #[serde(default, skip_serializing_if = "is_zero")]
    radius: f32,
    /// 포털의 목적지 (R6). 포털이 아니면 쓰지 않는다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    portal: Option<PortalFile>,
}

/// 포털 목적지 — `level` 이 비면 같은 존 안.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PortalFile {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    level: String,
    to: [f32; 2],
    /// 이 포털만의 조건 (R6-2). 없으면 도착 레벨의 입장 조건만 본다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    requires: Option<crate::trigger_file::ConditionFile>,
}

fn one() -> u32 {
    1
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde 가 참조로 넘긴다
fn is_one(n: &u32) -> bool {
    *n == 1
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(x: &f32) -> bool {
    *x == 0.0
}

/// 마커별 수치 덮어쓰기 — 적힌 항목만 액터 타입 값을 대신한다.
///
/// 필드 이름 오타가 "덮어쓰기 없음" 으로 조용히 넘어가지 않게 모르는 필드는 거부한다.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OverridesFile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    max_hp: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attack: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    defense: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    faction: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ai: Option<AiFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    aggro_range: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    leash_range: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    immortal: Option<bool>,
}

/// AI 종류 — `data/rules.ron` 과 같은 이름을 쓴다.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
enum AiFile {
    Passive,
    Defensive,
    Aggressive,
}

impl OverridesFile {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn of(o: &Overrides) -> Self {
        Self {
            max_hp: o.max_hp,
            attack: o.attack,
            defense: o.defense,
            faction: o.faction,
            ai: o.ai.map(|ai| match ai {
                AiKind::Passive => AiFile::Passive,
                AiKind::Defensive => AiFile::Defensive,
                AiKind::Aggressive => AiFile::Aggressive,
            }),
            aggro_range: o.aggro_range,
            leash_range: o.leash_range,
            immortal: o.immortal,
        }
    }

    /// 범위는 0 이상의 유한한 수여야 한다 — 음수·NaN 을 조용히 0 으로 바꾸면 저작자가 모른다.
    fn into_overrides(self, what: &str) -> Result<Overrides, String> {
        for (name, v) in [
            ("aggro_range", self.aggro_range),
            ("leash_range", self.leash_range),
        ] {
            if let Some(v) = v
                && !(v.is_finite() && v >= 0.0)
            {
                return Err(format!("{what}.overrides.{name} 는 0 이상의 수여야 함"));
            }
        }
        Ok(Overrides {
            max_hp: self.max_hp,
            attack: self.attack,
            defense: self.defense,
            faction: self.faction,
            ai: self.ai.map(|ai| match ai {
                AiFile::Passive => AiKind::Passive,
                AiFile::Defensive => AiKind::Defensive,
                AiFile::Aggressive => AiKind::Aggressive,
            }),
            aggro_range: self.aggro_range,
            leash_range: self.leash_range,
            immortal: self.immortal,
        })
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 씬 ↔ 파일
// ─────────────────────────────────────────────────────────────────────────────

/// 씬을 RON 문자열로.
pub(crate) fn to_ron(scene: &Scene) -> String {
    let file = ZoneFile::from_scene(scene);
    // 좌표(`[f32; 2]`)는 RON 튜플로 한 줄에 나온다. 목록은 항목마다 줄을 나눠 diff 가 읽히게 둔다.
    let config = ron::ser::PrettyConfig::new()
        .new_line("\n")
        .indentor("    ");
    // 직렬화 대상이 전부 단순 값이라 실패할 수 없다. 실패하면 이 모듈의 버그다.
    let body = ron::ser::to_string_pretty(&file, config).expect("존 직렬화 실패");
    format!(
        "// Nexus WorldEditor 존 파일 — 형식 {FORMAT_VERSION}. 단위: 미터, 방향: 라디안(0 = +X, 반시계 +).\n{body}\n"
    )
}

/// RON 문자열에서 씬을 만든다. 형식·값이 잘못됐으면 무엇이 틀렸는지 한국어로 알려 준다.
pub(crate) fn from_ron(text: &str) -> Result<Scene, String> {
    let file: ZoneFile =
        ron::from_str(text).map_err(|e| format!("존 파일을 읽을 수 없음 — {e}"))?;
    file.into_scene()
}

/// 파일로 저장한다. 폴더가 없으면 만든다.
///
/// 임시 파일에 쓴 뒤 이름을 바꾼다 — 쓰는 도중 멈춰도 원래 파일이 반쯤 덮이지 않는다.
/// (`rename` 은 Windows 에서도 기존 파일을 대체한다.)
pub(crate) fn save(scene: &Scene, path: &Path) -> Result<(), String> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("폴더를 만들 수 없음 ({}): {e}", dir.display()))?;
    }
    let tmp = path.with_extension("ron.tmp");
    std::fs::write(&tmp, to_ron(scene))
        .map_err(|e| format!("쓸 수 없음 ({}): {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("저장 실패 ({}): {e}", path.display()))
}

/// 파일에서 읽는다.
pub(crate) fn load(path: &Path) -> Result<Scene, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("열 수 없음 ({}): {e}", path.display()))?;
    from_ron(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// 폴더 안의 존 파일 (이름순). 폴더가 없으면 빈 목록.
pub(crate) fn list(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(EXTENSION))
        })
        .collect();
    files.sort();
    files
}

/// 저장 경로 기본값. `name` 은 소문자로 바꾸고 확장자를 붙인다 — ext4 는 대소문자를 가린다.
pub(crate) fn default_path(name: &str) -> PathBuf {
    Path::new(ZONE_DIR).join(file_name(name))
}

/// 저장 창에 입력한 문자열을 저장 경로로. 폴더가 없으면 [`ZONE_DIR`], 파일 이름은 소문자 +
/// 확장자. Windows 에서 `Town.zone.ron` 과 `town.zone.ron` 은 같은 파일이지만 리눅스에서는
/// 다른 파일이라, 이름을 소문자로 고정해 두 OS 에서 같은 존을 가리키게 한다.
pub(crate) fn save_path_from_input(input: &str) -> PathBuf {
    let path = Path::new(input.trim());
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("untitled");
    match path.parent().filter(|d| !d.as_os_str().is_empty()) {
        Some(dir) => dir.join(file_name(name)),
        None => default_path(name),
    }
}

fn file_name(name: &str) -> String {
    let stem = name.trim().to_lowercase();
    let stem = stem.strip_suffix(EXTENSION).unwrap_or(&stem);
    format!("{stem}{EXTENSION}")
}

impl ZoneFile {
    fn from_scene(scene: &Scene) -> Self {
        let tiles = &scene.tiles;
        // 칠한 칸만 훑는다 — 칠하지 않은 청크는 건너뛰므로 2km 존도 칠한 양에 비례한다 (R6-3).
        // 맵은 늘 기본 타일로 채워 만든다 (`into_scene`·`Scene::server_default`) — fill 이 기본 타일이다.
        debug_assert_eq!(tiles.fill(), Tile::default());
        let runs: Vec<RunFile> = tiles
            .runs()
            .into_iter()
            .map(|(y, x, len, tile)| RunFile {
                y,
                x,
                len,
                walkable: tile.walkable,
                level: tile.level,
                ramp: tile.ramp,
                block: tile.block.0,
                built: tile.built,
            })
            .collect();

        // 맵 조각 존 — 칸은 조각에 있으니 적지 않고, 조각을 놓은 자리만 적는다. 씬 맵이 존 경계를 따라
        // 늘어 칸 번호가 밀렸어도 조각의 자리는 그대로다.
        let tiles_file = match &scene.map {
            Some(link) => TilesFile {
                origin: link.origin.to_array(),
                tile_size: link.tile_size,
                width: link.width,
                height: link.height,
                runs: Vec::new(),
            },
            None => TilesFile {
                origin: tiles.origin().to_array(),
                tile_size: tiles.tile_size(),
                width: tiles.width(),
                height: tiles.height(),
                runs,
            },
        };

        Self {
            version: FORMAT_VERSION,
            bounds: BoundsFile {
                min: scene.zone.min.to_array(),
                max: scene.zone.max.to_array(),
            },
            tiles: tiles_file,
            map: scene.map.as_ref().map(|l| l.path.clone()),
            // 그림 층을 가진 조각(아이소)이면 그림도 조각에 있다 — 적지 않는다.
            art: if scene.map.as_ref().is_some_and(|m| m.owns_art) {
                Vec::new()
            } else {
                art_runs(&scene.art, tiles)
            },
            props: if scene.map.as_ref().is_some_and(|m| m.owns_art) {
                Vec::new()
            } else {
                art_runs(&scene.props, tiles)
            },
            markers: scene
                .items
                .iter()
                .map(|item| MarkerFile {
                    name: item.name.clone(),
                    kind: match item.kind {
                        ItemKind::PlayerSpawn => MarkerKindFile::Player,
                        ItemKind::Npc => MarkerKindFile::Npc,
                        ItemKind::Monster => MarkerKindFile::Monster,
                        ItemKind::Portal => MarkerKindFile::Portal,
                    },
                    actor: item.actor.raw(),
                    overrides: OverridesFile::of(&item.overrides),
                    pos: item.pos.to_array(),
                    size: item.size,
                    orientation: item.orientation,
                    count: item.spawn.count,
                    radius: item.spawn.radius,
                    portal: (item.kind == ItemKind::Portal).then(|| PortalFile {
                        level: item.portal.level.clone(),
                        to: item.portal.to.to_array(),
                        requires: item.portal.requires.clone(),
                    }),
                })
                .collect(),
        }
    }

    fn into_scene(mut self) -> Result<Scene, String> {
        if self.version != FORMAT_VERSION {
            return Err(format!(
                "형식 {} 은(는) 읽을 수 없음 (이 에디터는 {FORMAT_VERSION})",
                self.version
            ));
        }

        let min = finite2(self.bounds.min, "bounds.min")?;
        let max = finite2(self.bounds.max, "bounds.max")?;
        let size = max - min;
        if size.x < MIN_ZONE_SIZE || size.y < MIN_ZONE_SIZE {
            return Err(format!(
                "존 경계가 뒤집혔거나 너무 작음 (한 변 최소 {MIN_ZONE_SIZE} m)"
            ));
        }

        // 맵 조각 존 — 칸은 조각에서. 크기도 조각을 따른다 (조각을 고쳐 다시 빌드하면 바뀔 수 있다).
        let piece = match &self.map {
            Some(path) => {
                if !self.tiles.runs.is_empty() {
                    return Err(String::from(
                        "map(맵 조각)이 있는 존에는 tiles.runs 를 적지 않는다 — 칸은 조각에서 온다",
                    ));
                }
                let piece = crate::map_piece::load(Path::new(path))?;
                self.tiles.width = piece.width;
                self.tiles.height = piece.height;
                Some((path.clone(), piece))
            }
            None => None,
        };

        let t = &self.tiles;
        if !(1..=MAX_TILEMAP_SIDE).contains(&t.width) || !(1..=MAX_TILEMAP_SIDE).contains(&t.height)
        {
            return Err(format!(
                "타일맵 크기 {}×{} 는 허용 범위(1~{MAX_TILEMAP_SIDE}) 밖",
                t.width, t.height
            ));
        }
        if !(t.tile_size.is_finite() && t.tile_size > 0.0) {
            return Err(String::from("tile_size 는 0 보다 큰 수여야 함"));
        }
        let origin = finite2(t.origin, "tiles.origin")?;
        let mut tiles = match &piece {
            Some((_, p)) => p.tile_map(origin, t.tile_size),
            None => TileMap::new(t.width, t.height, t.tile_size, origin, Tile::default()),
        };
        // 아이소 조각은 지면·오브젝트 그림 층도 가진다 — 그러면 그림 층도 조각에서.
        let (map, piece_art) = match piece {
            Some((path, p)) => {
                let owns_art = !p.ground.is_empty() || !p.props.is_empty();
                let link = crate::map_piece::MapLink {
                    path,
                    origin,
                    tile_size: t.tile_size,
                    width: p.width,
                    height: p.height,
                    owns_art,
                };
                (Some(link), owns_art.then_some((p.ground, p.props)))
            }
            None => (None, None),
        };
        for r in &t.runs {
            let end = r.x.checked_add(r.len);
            if r.len == 0 || r.y >= t.height || end.is_none_or(|e| e > t.width) {
                return Err(format!(
                    "타일 행 (y {}, x {}, {}칸) 이(가) 타일맵 밖이거나 비었음",
                    r.y, r.x, r.len
                ));
            }
            let tile = Tile {
                walkable: r.walkable,
                level: r.level,
                ramp: r.ramp,
                block: nexus_sim::BlockId(r.block),
                built: r.built,
            };
            for x in r.x..r.x + r.len {
                tiles.set(TileCoord::new(x as i32, r.y as i32), tile);
            }
        }

        // 지형 그림. 번호가 `data/terrain.ron` 에 없어도 **파일을 거부하지 않는다** —
        // 그림 데이터는 클라이언트 쪽이라 존 파일보다 자주 바뀌고, 없는 번호는 그리지 않을 뿐이다.
        let (art, props) = match piece_art {
            Some(layers) => {
                if !self.art.is_empty() || !self.props.is_empty() {
                    return Err(String::from(
                        "맵 조각이 그림 층을 가지면 존 파일에 art·props 를 적지 않는다 — 그림은 조각에서 온다",
                    ));
                }
                layers
            }
            None => (
                art_layer(&self.art, &self.tiles, "그림")?,
                art_layer(&self.props, &self.tiles, "오브젝트")?,
            ),
        };

        let mut scene = Scene {
            world: World::default(),
            items: Vec::new(),
            zone: ZoneBounds { min, max },
            tiles,
            art,
            props,
            map,
        };
        for (i, m) in self.markers.into_iter().enumerate() {
            let pos = finite2(m.pos, &format!("markers[{i}].pos"))?;
            if !(m.size.is_finite() && m.size > 0.0) {
                return Err(format!("markers[{i}].size 는 0 보다 큰 수여야 함"));
            }
            if !m.orientation.is_finite() {
                return Err(format!("markers[{i}].orientation 이 수가 아님"));
            }
            let kind = match m.kind {
                MarkerKindFile::Player => ItemKind::PlayerSpawn,
                MarkerKindFile::Npc => ItemKind::Npc,
                MarkerKindFile::Monster => ItemKind::Monster,
                MarkerKindFile::Portal => ItemKind::Portal,
            };
            let portal = match (&m.portal, kind) {
                (Some(p), ItemKind::Portal) => crate::scene::PortalLink {
                    level: p.level.trim().to_owned(),
                    to: finite2(p.to, &format!("markers[{i}].portal.to"))?,
                    requires: p.requires.clone(),
                },
                (None, ItemKind::Portal) => {
                    return Err(format!("markers[{i}] — 포털인데 portal(목적지)이 없음"));
                }
                (Some(_), _) => {
                    return Err(format!("markers[{i}] — 포털이 아닌 마커에 portal 이 있음"));
                }
                (None, _) => crate::scene::PortalLink::default(),
            };
            let overrides = m.overrides.into_overrides(&format!("markers[{i}]"))?;
            if !(1..=crate::scene::MAX_SPAWN_COUNT).contains(&m.count) {
                return Err(format!(
                    "markers[{i}].count 는 1~{} 이어야 함",
                    crate::scene::MAX_SPAWN_COUNT
                ));
            }
            if !(m.radius.is_finite() && (0.0..=crate::scene::MAX_SPAWN_RADIUS).contains(&m.radius))
            {
                return Err(format!(
                    "markers[{i}].radius 는 0~{}m 이어야 함",
                    crate::scene::MAX_SPAWN_RADIUS
                ));
            }
            let entity = scene.add(&m.name, kind, pos, m.size);
            if let Some(item) = scene.item_mut(entity) {
                item.orientation = units::normalize_heading(m.orientation);
                // 없는 번호여도 여기서 거부하지 않는다 — 데이터를 고치는 동안 존 파일이
                // 안 열리면 곤란하다. 실제로 쓸 때 `GameData::resolve_actor` 가 기본값으로 푼다.
                item.actor = crate::scene::ActorId::new(m.actor);
                item.overrides = overrides;
                item.spawn = crate::scene::SpawnArea {
                    count: m.count,
                    radius: m.radius,
                };
                item.portal = portal;
            }
        }
        Ok(scene)
    }
}

/// 그림 층을 행 단위로 묶는다. 타일 행 묶음과 같은 이유다.
///
/// 칠한 칸만 들고 있으므로 **행·열 순서로 정렬해서** 훑는다 — `TileCoord` 의 정렬은 x 가
/// 먼저라 그대로 쓰면 행이 이어지지 않는다. 타일맵 밖의 칸은 버린다 (파일 형식이 타일맵
/// 범위를 기준으로 하므로).
fn art_runs(layer: &crate::terrain::ArtLayer, tiles: &TileMap) -> Vec<ArtRunFile> {
    let mut painted: Vec<(u32, u32, u16)> = layer
        .iter()
        .filter(|(_, id)| !id.is_none())
        .filter_map(|(at, id)| {
            let (x, y) = (u32::try_from(at.x).ok()?, u32::try_from(at.y).ok()?);
            (x < tiles.width() && y < tiles.height()).then_some((y, x, id.raw()))
        })
        .collect();
    painted.sort_unstable();

    let mut runs: Vec<ArtRunFile> = Vec::new();
    for &(y, x, id) in &painted {
        match runs.last_mut() {
            // 같은 행에서 바로 옆 칸이고 같은 그림이면 이어 붙인다.
            Some(run) if run.y == y && run.id == id && run.x + run.len == x => run.len += 1,
            _ => runs.push(ArtRunFile { y, x, len: 1, id }),
        }
    }
    runs
}

/// 행 묶음을 그림 층으로 되돌린다. `what` 은 오류 문구에 쓰는 층 이름.
fn art_layer(
    runs: &[ArtRunFile],
    tiles: &TilesFile,
    what: &str,
) -> Result<crate::terrain::ArtLayer, String> {
    let mut layer = crate::terrain::ArtLayer::new();
    for r in runs {
        if r.len == 0 || r.y >= tiles.height || r.x >= tiles.width || r.x + r.len > tiles.width {
            return Err(format!(
                "{what} 행 (y {}, x {}, {}칸) 이(가) 타일맵 밖이거나 비었음",
                r.y, r.x, r.len
            ));
        }
        if r.id == 0 {
            return Err(format!("{what} 행 (y {}, x {}) 의 번호가 0", r.y, r.x));
        }
        for x in r.x..r.x + r.len {
            layer.insert(
                TileCoord::new(x as i32, r.y as i32),
                crate::scene::ArtId::new(r.id),
            );
        }
    }
    Ok(layer)
}

fn finite2(v: [f32; 2], what: &str) -> Result<Vec2, String> {
    if v.iter().all(|x| x.is_finite()) {
        Ok(Vec2::from_array(v))
    } else {
        Err(format!("{what} 에 수가 아닌 값이 있음"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 마커 하나의 저장되는 값 (이름, 종류, 위치, 크기, 방향).
    type MarkerValues = (String, ItemKind, Vec2, f32, f32);

    /// 비교용 — 핸들은 실행마다 다르므로 빼고 본다.
    fn summary(scene: &Scene) -> (ZoneBounds, Vec<MarkerValues>) {
        (
            scene.zone,
            scene
                .items
                .iter()
                .map(|i| (i.name.clone(), i.kind, i.pos, i.size, i.orientation))
                .collect(),
        )
    }

    fn same_tiles(a: &TileMap, b: &TileMap) -> bool {
        a.width() == b.width()
            && a.height() == b.height()
            && a.origin() == b.origin()
            && a.tile_size() == b.tile_size()
            && (0..a.height() as i32).all(|y| {
                (0..a.width() as i32)
                    .all(|x| a.get(TileCoord::new(x, y)) == b.get(TileCoord::new(x, y)))
            })
    }

    #[test]
    fn round_trip_keeps_everything_but_handles() {
        let original = Scene::server_default();
        let loaded = from_ron(&to_ron(&original)).unwrap();
        assert_eq!(summary(&loaded), summary(&original));
        assert!(same_tiles(&loaded.tiles, &original.tiles));
    }

    #[test]
    fn only_non_default_tiles_are_written() {
        let scene = Scene::server_default();
        let file = ZoneFile::from_scene(&scene);
        let changed = (0..scene.tiles.height() as i32)
            .flat_map(|y| (0..scene.tiles.width() as i32).map(move |x| TileCoord::new(x, y)))
            .filter(|&c| scene.tiles.get(c) != Some(Tile::default()))
            .count();
        let written: u32 = file.tiles.runs.iter().map(|r| r.len).sum();
        assert_eq!(
            written as usize, changed,
            "행 묶음이 칸을 빠뜨리거나 겹쳤다"
        );
        assert!(
            file.tiles.runs.len() < 40,
            "직사각형 지형이 행 단위로 묶이지 않았다"
        );
        assert!(changed < (scene.tiles.width() * scene.tiles.height()) as usize / 10);
    }

    /// 그림을 칠한 씬 — `(칸, 번호)` 목록을 그대로 넣는다.
    fn painted(cells: &[((i32, i32), u16)]) -> Scene {
        let mut scene = Scene::server_default();
        for &((x, y), id) in cells {
            scene
                .art
                .insert(TileCoord::new(x, y), crate::scene::ArtId::new(id));
        }
        scene
    }

    #[test]
    fn actor_types_survive_a_round_trip() {
        let mut original = Scene::server_default();
        original.items[0].actor = crate::scene::ActorId::new(101);
        let loaded = from_ron(&to_ron(&original)).unwrap();
        let actors = |s: &Scene| s.items.iter().map(|i| i.actor).collect::<Vec<_>>();
        assert_eq!(actors(&loaded), actors(&original));
    }

    #[test]
    fn overrides_survive_a_round_trip_and_only_appear_when_set() {
        let mut original = Scene::server_default();
        original.items[1].overrides = Overrides {
            max_hp: Some(200),
            ai: Some(AiKind::Defensive),
            aggro_range: Some(12.5),
            immortal: Some(false),
            ..Overrides::default()
        };
        let text = to_ron(&original);
        // 덮어쓴 마커 하나에만 `overrides` 가 붙고, 적지 않은 항목은 쓰지 않는다.
        assert_eq!(text.matches("overrides:").count(), 1, "{text}");
        assert!(!text.contains("attack: Some"), "{text}");

        let loaded = from_ron(&text).unwrap();
        let overrides = |s: &Scene| s.items.iter().map(|i| i.overrides).collect::<Vec<_>>();
        assert_eq!(overrides(&loaded), overrides(&original));
    }

    #[test]
    fn spawn_areas_round_trip_and_only_appear_when_set() {
        let mut original = Scene::server_default();
        original.items[1].spawn = crate::scene::SpawnArea {
            count: 4,
            radius: 2.5,
        };
        let text = to_ron(&original);
        // 무리인 마커 하나에만 붙는다 — 샘플 존·예전 파일은 바이트 그대로.
        assert_eq!(text.matches("count:").count(), 1, "{text}");
        assert_eq!(text.matches("radius:").count(), 1, "{text}");
        let loaded = from_ron(&text).unwrap();
        let areas = |s: &Scene| s.items.iter().map(|i| i.spawn).collect::<Vec<_>>();
        assert_eq!(areas(&loaded), areas(&original));

        for (from, to, field) in [
            ("count: 4", "count: 0", "markers[1].count"),
            ("count: 4", "count: 99", "markers[1].count"),
            ("radius: 2.5", "radius: -1.0", "markers[1].radius"),
        ] {
            let err = from_ron(&text.replace(from, to)).unwrap_err();
            assert!(err.contains(field), "{err}");
        }
    }

    #[test]
    fn bad_overrides_are_rejected_with_the_marker_named() {
        let mut scene = Scene::server_default();
        scene.items[0].overrides.aggro_range = Some(3.0);
        let text = to_ron(&scene);

        let negative = text.replace("aggro_range: Some(3.0)", "aggro_range: Some(-1.0)");
        let err = from_ron(&negative).unwrap_err();
        assert!(err.contains("markers[0].overrides.aggro_range"), "{err}");

        // 오타가 "덮어쓰기 없음" 으로 조용히 넘어가면 안 된다.
        let typo = text.replace("aggro_range: Some(3.0)", "agro_range: Some(3.0)");
        assert!(from_ron(&typo).is_err());
    }

    #[test]
    fn a_marker_without_an_actor_field_uses_the_kind_default() {
        // P1 이전에 저장한 존 파일에는 `actor` 가 없다 — 그래도 열려야 한다.
        // 기본 씬의 상인은 액터 11 이다 (R4) — 옛 파일 흉내를 내려고 모든 actor 줄을 지운다.
        let text = to_ron(&Scene::server_default())
            .lines()
            .filter(|l| !l.trim_start().starts_with("actor:"))
            .map(|l| format!("{l}\n"))
            .collect::<String>();
        assert!(
            !text.contains("actor:"),
            "시험 전제: actor 필드를 지웠어야 한다"
        );
        let loaded = from_ron(&text).unwrap();
        assert!(loaded.items.iter().all(|i| i.actor.is_default()));
    }

    #[test]
    fn art_survives_a_round_trip() {
        let cells = [
            ((10, 5), 1u16),
            ((11, 5), 1),
            ((12, 5), 2),
            ((10, 6), 100),
            ((40, 39), 3),
        ];
        let original = painted(&cells);
        let loaded = from_ron(&to_ron(&original)).unwrap();
        assert_eq!(loaded.art, original.art, "그림 층이 왕복에서 달라졌다");
    }

    #[test]
    fn art_runs_merge_neighbours_in_a_row() {
        // 이어진 같은 그림은 한 줄로 묶여야 한다 — 칸마다 적으면 파일이 부푼다.
        let cells: Vec<_> = (10..20).map(|x| ((x, 5), 1u16)).collect();
        let file = ZoneFile::from_scene(&painted(&cells));
        assert_eq!(file.art.len(), 1, "{:?}", file.art);
        assert_eq!(file.art[0].len, 10);

        // 번호가 바뀌면 끊긴다.
        let file = ZoneFile::from_scene(&painted(&[((10, 5), 1), ((11, 5), 2), ((12, 5), 2)]));
        assert_eq!(file.art.len(), 2);
    }

    #[test]
    fn a_scene_without_art_writes_an_empty_list() {
        let file = ZoneFile::from_scene(&Scene::server_default());
        assert!(file.art.is_empty());
    }

    #[test]
    fn art_outside_the_tilemap_is_rejected_on_load() {
        let text = to_ron(&painted(&[((10, 5), 1)]));
        for bad in [
            "x: 10,\n            len: 999,",
            "y: 10,\n            len: 0,",
        ] {
            let broken = text.replacen("x: 10,\n            len: 1,", bad, 1);
            assert!(from_ron(&broken).is_err(), "{bad}");
        }
        // 번호 0 은 "그림 없음" 이라 파일에 있어선 안 된다.
        let broken = text.replacen("id: 1,", "id: 0,", 1);
        assert!(from_ron(&broken).is_err());
    }

    #[test]
    fn output_uses_unix_newlines_on_every_os() {
        let text = to_ron(&Scene::server_default());
        assert!(
            !text.contains('\r'),
            "CRLF 가 섞였다 — OS 마다 다른 파일이 된다"
        );
        assert!(text.ends_with('\n'));
    }

    #[test]
    fn saving_twice_gives_identical_bytes() {
        let scene = Scene::server_default();
        assert_eq!(to_ron(&scene), to_ron(&from_ron(&to_ron(&scene)).unwrap()));
    }

    #[test]
    fn committed_sample_matches_the_default_scene() {
        // 저장소의 샘플 파일이 기본 씬과 어긋나지 않게 한다. 기본 씬을 바꿨다면
        // 에디터에서 샘플을 다시 저장할 것 (파일 → 다른 이름으로 저장 → sample).
        let sample = include_str!("../../../projects/demo/zones/sample.zone.ron");
        assert_eq!(sample, to_ron(&Scene::server_default()));
    }

    #[test]
    fn committed_zones_are_in_the_editor_format() {
        // 손으로 고친 존 파일도 에디터가 저장하는 모양과 바이트까지 같아야 한다 —
        // 에디터에서 한 번 열어 저장하면 diff 가 생기는 일이 없게 (R6 의 집 안 존이 손으로 쓴 것이다).
        for (name, text) in COMMITTED_ZONES {
            let scene = from_ron(text).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(
                to_ron(&scene),
                *text,
                "{name} — `cargo test -p world-editor -- --ignored regenerate_committed_zones` 로 갱신하라"
            );
        }
    }

    /// 2km 존 전체를 1m 타일로 덮은 씬(경계 끝 칸까지 2001칸) — 기본 씬(±1000m)에 맞춰 늘리고 띠 모양으로 칠한다 (R6-3).
    fn whole_zone_scene() -> Scene {
        let mut scene = Scene::server_default();
        scene.fit_tiles_to_zone().expect("존 전체로 늘어난다");
        assert_eq!((scene.tiles.width(), scene.tiles.height()), (2001, 2001));
        let wall = Tile {
            walkable: false,
            ..Tile::default()
        };
        // 가로 띠 20줄 × 1500칸 — 3만 칸.
        for y in (0..2000).step_by(100) {
            for x in 200..1700 {
                scene.tiles.set(TileCoord::new(x, y), wall);
            }
        }
        scene
    }

    #[test]
    fn a_whole_zone_map_saves_and_loads_what_was_painted() {
        let scene = whole_zone_scene();
        let text = to_ron(&scene);
        let back = from_ron(&text).unwrap();
        assert_eq!((back.tiles.width(), back.tiles.height()), (2001, 2001));
        assert_eq!(back.tiles.runs(), scene.tiles.runs());
        // 띠 20줄 + 기본 씬이 원래 칠해 둔 지형(벽·고지대).
        assert!(back.tiles.runs().iter().filter(|r| r.2 == 1500).count() == 20);
        // 칠한 곳이 지나는 청크만 생긴다 — 63×63 = 3969 청크 중 띠 20줄 × 48 + 기본 지형 몇 개.
        assert!(
            back.tiles.chunk_count() <= 20 * 48 + 16,
            "{}",
            back.tiles.chunk_count()
        );
        assert_eq!(to_ron(&back), text, "두 번 저장해도 같은 바이트");
    }

    /// 큰 존의 열기·저장·플레이 준비·길찾기 시간 — `cargo test --release -p world-editor -- --ignored
    /// --nocapture whole_zone_timings` 로 본다 (R6-3 의 끝나는 조건). 시간은 기계마다 달라 단언하지 않는다.
    #[test]
    #[ignore = "시간을 재서 찍기만 한다"]
    fn whole_zone_timings() {
        use std::time::Instant;
        let t = Instant::now();
        let scene = whole_zone_scene();
        println!("만들기·칠하기 3만 칸: {:?}", t.elapsed());
        let t = Instant::now();
        let text = to_ron(&scene);
        println!("저장(to_ron, {} KB): {:?}", text.len() / 1024, t.elapsed());
        let t = Instant::now();
        let back = from_ron(&text).unwrap();
        println!("열기(from_ron): {:?}", t.elapsed());
        let t = Instant::now();
        let world = nexus_sim::SimWorld::new(back.tiles.clone());
        println!("플레이 준비(타일맵 복제): {:?}", t.elapsed());
        let t = Instant::now();
        let path = world
            .tiles()
            .find_path(TileCoord::new(1000, 50), TileCoord::new(1000, 250));
        println!(
            "길찾기(띠 둘을 돌아 200m, {}걸음): {:?}",
            path.map_or(0, |p| p.len()),
            t.elapsed()
        );
        let t = Instant::now();
        let short = world
            .tiles()
            .find_path(TileCoord::new(1000, 50), TileCoord::new(1010, 55));
        println!(
            "짧은 길찾기(10m, {}걸음): {:?}",
            short.map_or(0, |p| p.len()),
            t.elapsed()
        );
    }

    const COMMITTED_ZONES: &[(&str, &str)] = &[
        (
            "village",
            include_str!("../../../projects/demo/zones/village.zone.ron"),
        ),
        (
            "house",
            include_str!("../../../projects/demo/zones/house.zone.ron"),
        ),
        (
            "dungeon",
            include_str!("../../../projects/demo/zones/dungeon.zone.ron"),
        ),
        (
            "iso_village",
            include_str!("../../../projects/demo/zones/iso_village.zone.ron"),
        ),
        (
            "iso_snowtown",
            include_str!("../../../projects/demo/zones/iso_snowtown.zone.ron"),
        ),
    ];

    /// 손으로 쓴 존 파일을 에디터 저장 모양으로 다시 쓴다 (R6-2 의 던전 존이 손으로 쓴 것이다).
    #[test]
    #[ignore = "저장소의 존 파일을 덮어쓴다 — 필요할 때만 직접 실행"]
    fn regenerate_committed_zones() {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../projects/demo/zones");
        for (name, text) in COMMITTED_ZONES {
            let scene = from_ron(text).unwrap_or_else(|e| panic!("{name}: {e}"));
            std::fs::write(root.join(format!("{name}.zone.ron")), to_ron(&scene)).unwrap();
        }
    }

    #[test]
    fn portals_keep_their_destination() {
        let mut scene = Scene::server_default();
        let e = scene.add("문", ItemKind::Portal, Vec2::new(1.0, 2.0), 2.0);
        scene.item_mut(e).unwrap().portal = crate::scene::PortalLink {
            level: String::from("house"),
            to: Vec2::new(0.0, -2.0),
            requires: Some(crate::trigger_file::ConditionFile::Cleared),
        };
        let back = from_ron(&to_ron(&scene)).unwrap();
        let portal = back.items.iter().find(|i| i.name == "문").unwrap();
        assert_eq!(portal.kind, ItemKind::Portal);
        assert_eq!(portal.portal.level, "house");
        assert_eq!(portal.portal.to, Vec2::new(0.0, -2.0));
        assert_eq!(
            portal.portal.requires,
            Some(crate::trigger_file::ConditionFile::Cleared),
            "포털만의 조건도 남는다 (R6-2)"
        );

        // 목적지 없는 포털, 포털이 아닌데 목적지가 있는 마커는 거절한다.
        let text = to_ron(&scene);
        let start = text.find("            portal: Some(").unwrap();
        let end =
            start + text[start..].find("            )),\n").unwrap() + "            )),\n".len();
        let mut no_dest = text.clone();
        no_dest.replace_range(start..end, "");
        assert!(from_ron(&no_dest).unwrap_err().contains("목적지"));
        let stray = text.replacen("kind: Portal", "kind: Npc", 1);
        assert!(from_ron(&stray).unwrap_err().contains("portal"));
    }

    /// 샘플 파일 다시 만들기 — 기본 씬을 바꾼 뒤 한 번 돌린다.
    /// `cargo test -p world-editor -- --ignored regenerate_sample_zone`
    #[test]
    #[ignore = "샘플 파일을 덮어쓴다 — 필요할 때만 직접 실행"]
    fn regenerate_sample_zone() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../projects/demo/zones/sample.zone.ron");
        save(&Scene::server_default(), &path).unwrap();
    }

    #[test]
    fn bad_files_are_rejected_with_a_reason() {
        let good = to_ron(&Scene::server_default());
        let cases = [
            (good.replacen("version: 1", "version: 99", 1), "형식 99"),
            (
                good.replacen("min: (-1000.0, -1000.0)", "min: (2000.0, -1000.0)", 1),
                "뒤집혔거나",
            ),
            (good.replacen("width: 64", "width: 0", 1), "허용 범위"),
            (good.replacen("len: 1,", "len: 99,", 1), "타일맵 밖"),
            (String::from("(version: 1"), "읽을 수 없음"),
        ];
        for (text, expected) in cases {
            let err = from_ron(&text).err().unwrap_or_default();
            assert!(err.contains(expected), "'{expected}' 기대, 실제: {err}");
        }
    }

    #[test]
    fn default_path_is_lowercase_in_the_zone_folder() {
        assert_eq!(
            default_path("Elwynn Forest"),
            Path::new(ZONE_DIR).join("elwynn forest.zone.ron")
        );
        assert_eq!(
            default_path("town.zone.ron"),
            Path::new(ZONE_DIR).join("town.zone.ron")
        );
    }

    #[test]
    fn typed_save_paths_are_normalised() {
        let zones = Path::new(ZONE_DIR);
        assert_eq!(save_path_from_input(" Town "), zones.join("town.zone.ron"));
        assert_eq!(
            save_path_from_input("town.zone.ron"),
            zones.join("town.zone.ron")
        );
        assert_eq!(
            save_path_from_input("maps/Dungeon.zone.ron"),
            Path::new("maps").join("dungeon.zone.ron"),
            "폴더는 그대로, 파일 이름만 소문자"
        );
        assert_eq!(save_path_from_input(""), zones.join("untitled.zone.ron"));
    }

    #[test]
    fn save_and_load_through_the_file_system() {
        let dir = std::env::temp_dir().join(format!("nexus-zone-test-{}", std::process::id()));
        let path = dir.join("nested").join("t.zone.ron");
        let scene = Scene::server_default();
        save(&scene, &path).unwrap();
        assert!(
            !path.with_extension("ron.tmp").exists(),
            "임시 파일이 남았다"
        );
        let loaded = load(&path).unwrap();
        assert_eq!(summary(&loaded), summary(&scene));
        assert_eq!(list(&dir.join("nested")), vec![path.clone()]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
