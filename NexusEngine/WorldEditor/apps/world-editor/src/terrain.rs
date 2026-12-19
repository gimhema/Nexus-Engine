//! 지형 그림 — 타일 아트와 정적 오브젝트(건물·소품).
//!
//! # 규칙과 그림은 다른 층이다
//!
//! 걷기 가능 여부·높이 레벨은 **규칙**(`nexus_sim::TileMap`)이고 서버와 공유할 데이터다.
//! 여기서 다루는 것은 **그림**(`Scene::art`)이며 클라이언트만 본다. 두 층은 좌표만 공유한다 —
//! 라그나로크의 지형 파일과 걷기 맵(GAT)이 나뉘어 있는 것과 같은 이유다:
//!
//! - 같은 풀 그림 위에서 한 칸은 걷을 수 있고 옆 칸은 막혀 있을 수 있다
//! - 건물은 그림 한 장이지만 막히는 칸은 저작자가 따로 칠한다
//! - 그림을 바꿔도 이동·전투 판정이 달라지지 않는다 (서버와 어긋나지 않는다)
//!
//! # 두 가지 그림
//!
//! | 종류 | 어떻게 그리나 | 예 |
//! |---|---|---|
//! | [`ArtKind::Ground`] | **지면에 눕는** 텍스처 쿼드 (`DrawRect`), 칸 크기에 맞춘다 | 풀·물·바닥 |
//! | [`ArtKind::Prop`] | **카메라를 향해 서는** 빌보드 (`DrawSprite`), 칸 중심에 발을 딛는다 | 집·노점·나무 |
//!
//! 정적이라 애니메이션 재생기가 없다 — 그래서 시트 정의(`*.sheet.ron`)가 아니라 이 파일을 쓴다.
//!
//! # 아이소메트릭 그림 (`diamond` · `foot`)
//!
//! 지면 그림을 칸에 맞춰 눕히면 아이소(yaw 45°)에서 텍스처가 돌아가 도트가 다시 샘플링된다. `diamond: true` 인
//! 지면 그림은 **미리 그린 2:1 마름모**를 "화면에서 그림 크기의 직사각형으로 보이는 땅 위 사각형"에 붙인다 —
//! 카메라 가로축으로 돌리고 세로를 `1/sin(고도)` 만큼 늘린 사각형이라, 화면에서 텍스처 픽셀이 1:1 로 찍히고
//! 픽셀은 진짜 땅 위에 있다(조명·깊이가 맞다). 칸 크기가 √2 m 이고 32px/m 면 64×32px 마름모가 빈틈 없이 맞물린다.
//!
//! 오브젝트의 `foot` 은 그림 아래끝에서 **발 위치(칸 중심이 올 자리)까지의 픽셀**이다. 3D 모형으로 찍은
//! 소품은 바닥면이 발 아래로 내려오므로 그만큼 올려 세운다 — 화면 위로만 옮기고 깊이는 발 위치 그대로다
//! (캐릭터와의 앞뒤가 발 위치로 정해진다).
//!
//! 오브젝트의 `light` 는 그림 속 픽셀 자리에서 나오는 점광원이다 (가로등·화톳불). 조명이 켜진 장면(밤·동굴)에서만
//! 보인다 — 캐릭터 시트의 광원과 같은 규칙.
//!
//! # 높이 (아이소)
//!
//! 아이소 레벨은 칸의 높이 레벨(규칙)을 **실제 높이로 그린다** — 한 레벨이 [`LEVEL_HEIGHT`] (2/√3 m, 아이소 32px).
//! 높은 칸의 바닥·그 위의 오브젝트·절벽면·계단은 **오브젝트 층**에 그린다([`build_raised`]) — 지면 층은 늘
//! 오브젝트 뒤라, 거기 두면 언덕 뒤에 선 캐릭터가 언덕을 뚫고 보인다. 절벽면은 화면 쪽을 보는 변(+X·-Y —
//! 월드 +X 는 화면 오른쪽 아래, -Y 는 왼쪽 아래)에만 세우고(뒤쪽 변은 언덕 윗면에 가린다), 레벨 차이만큼 쌓는다(맨 위 한 장은 풀 덮인 `top`). 경사로 칸은 높은
//! 이웃 쪽으로 오르는 계단 그림이고, 그 위의 높이는 선형으로 오른다([`height_at`]). 그림 묶음은 `cliffs` 표 —
//! 지면 그림의 `cliff` 이름(없으면 `"default"`)으로 고른다. 클릭은 [`pick`] 이 높이를 따라 칸을 찾는다.
//! 쿼터뷰·벨트·횡스크롤은 지금처럼 평지로 그린다(높이는 규칙에만).

use std::collections::BTreeMap;
use std::path::Path;

use nexus_assets::Image;
use nexus_core::{Camera2d, Vec2, Vec3};
use nexus_render::{PointLight, RenderCommand, Renderer, SpriteAnchor, TextureId, UvRect};
use nexus_sim::{TileCoord, TileMap};
use serde::Deserialize;

use crate::scene::ArtId;

/// 엔진 기본 지형 데이터 — 빈 표(새 프로젝트 템플릿과 같은 파일). 디스크에 `data/terrain.ron` 이 없으면
/// 이것으로 돌고, 팔레트에서 그림을 처음 더할 때 이것에서 시작해 파일을 만든다.
const EMBEDDED: &str = include_str!("../template/data/terrain.ron");

/// 디스크에서 먼저 찾는 경로.
const DISK_PATH: &str = "data/terrain.ron";

/// 한 프레임에 그릴 지형 그림 수 상한 — 줌아웃에서 인스턴스 버퍼가 부풀지 않게.
/// `tiles.rs` 의 상한과 같은 이유다.
const MAX_PER_FRAME: usize = 8192;

// ─────────────────────────────────────────────────────────────────────────────
// 파일 형식
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TerrainFile {
    version: u32,
    /// 그림 파일 모음. 여러 그림이 한 타일셋을 나눠 쓴다 → 텍스처 하나로 배치가 이어진다.
    tilesets: BTreeMap<String, TilesetFile>,
    /// 지면에 눕는 그림.
    #[serde(default)]
    ground: BTreeMap<u16, ArtFile>,
    /// 서서 그려지는 정적 오브젝트.
    #[serde(default)]
    props: BTreeMap<u16, ArtFile>,
    /// 절벽·계단 그림 묶음 (아이소 높이) — 이름 → 오브젝트 번호들.
    #[serde(default)]
    cliffs: BTreeMap<String, CliffFile>,
}

/// 절벽 그림 묶음 — 오브젝트 번호. 면은 `(+X 쪽을 보는 면, -Y 쪽을 보는 면)`,
/// 계단은 오르는 방향 `(+X, +Y, -X, -Y)`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CliffFile {
    top: (u16, u16),
    rock: (u16, u16),
    stairs: (u16, u16, u16, u16),
    /// 3D 벽 — 칸 하나 × 한 레벨을 채우는 덩어리 모델. 올라가 있으면 절벽면 그림 대신 레벨마다 쌓는다
    /// (높이는 [`LEVEL_HEIGHT`] 에 맞춰 늘이고 줄인다).
    #[serde(default)]
    wall: Option<PropModel>,
    /// 3D 계단 — 정면(+X)으로 한 레벨 오르는 모델. 경사로 칸에 오르는 방향으로 돌려 세운다.
    #[serde(default)]
    stairs_model: Option<PropModel>,
}

/// 쓸 준비가 된 절벽 묶음.
#[derive(Clone, Debug, PartialEq)]
struct CliffSet {
    top: [ArtId; 2],
    rock: [ArtId; 2],
    stairs: [ArtId; 4],
    wall: Option<PropModel>,
    stairs_model: Option<PropModel>,
}

/// 높이 한 레벨 (m) — 아이소(고도 30°, 32px/m)에서 정확히 32px.
pub(crate) const LEVEL_HEIGHT: f32 = 1.154_700_5;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TilesetFile {
    /// 그림 경로 (작업 디렉터리 기준).
    image: String,
    /// **그림 1미터가 몇 픽셀인가.** 오브젝트의 월드 크기가 여기서 나온다.
    /// 시트 정의(`*.sheet.ron`)의 같은 이름 필드와 값을 맞춰야 캐릭터와 건물의 축척이 맞는다.
    pixels_per_meter: f32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ArtFile {
    /// 도구 패널에 나오는 이름.
    name: String,
    /// 어느 타일셋의 어디를 쓰는가.
    tileset: String,
    /// 그림 안의 픽셀 사각형 `(x, y, 폭, 높이)`, 좌상단 원점.
    ///
    /// 칸 번호가 아니라 픽셀이다 — 받아온 타일셋의 오브젝트는 칸 경계에 딱 맞지 않는다.
    px: (u32, u32, u32, u32),
    /// 지면 그림: 미리 그린 아이소 마름모 — 세워서 그린다 (위 「아이소메트릭 그림」).
    #[serde(default)]
    diamond: bool,
    /// 오브젝트: 그림 아래끝에서 발 위치까지의 픽셀.
    #[serde(default)]
    foot: u32,
    /// 오브젝트: 그림 속 점광원.
    #[serde(default)]
    light: Option<PropLightFile>,
    /// 지면: 이 바닥이 높을 때 쓸 절벽 묶음 이름 (`cliffs`). 없으면 `"default"`.
    #[serde(default)]
    cliff: Option<String>,
    /// 오브젝트: 2D 그림 대신 세울 3D 모델 (`.glb`) — 모델을 못 읽으면 그림으로 그린다.
    #[serde(default)]
    model: Option<PropModel>,
}

/// 오브젝트의 3D 모델 — `terrain.ron` 오브젝트 항목의 `model: Some((path: "assets/models/…glb", scale: 1.0, yaw: 0.0))`.
/// 칸 가운데 땅 높이에 세운다. 모델은 정면이 +X(엔진 축)이고 `yaw`(도)만큼 반시계로 돌린다.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PropModel {
    pub(crate) path: String,
    #[serde(default = "one_f32")]
    pub(crate) scale: f32,
    #[serde(default)]
    pub(crate) yaw: f32,
}

fn one_f32() -> f32 {
    1.0
}

/// 오브젝트의 점광원 — `at` 은 그 그림 안의 픽셀 자리 (좌상단 원점).
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PropLightFile {
    at: (u32, u32),
    color: (f32, f32, f32),
    /// 빛이 닿는 거리 (m).
    radius: f32,
    #[serde(default = "one")]
    intensity: f32,
}

fn one() -> f32 {
    1.0
}

/// 그릴 준비가 된 오브젝트 광원 — 그림 아래끝 가운데에서 (오른쪽, 위) 로 떨어진 자리 (m).
#[derive(Clone, Copy, Debug, PartialEq)]
struct PropLight {
    offset: Vec2,
    color: [f32; 3],
    radius: f32,
    intensity: f32,
}

// ─────────────────────────────────────────────────────────────────────────────
// 검증을 마친 데이터 (GPU 업로드 전)
// ─────────────────────────────────────────────────────────────────────────────

/// 지면에 눕는 그림인가, 서는 오브젝트인가.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum ArtKind {
    /// 기본값 — 붓을 고르기 전에는 지면을 칠한다.
    #[default]
    Ground,
    Prop,
}

/// 그림 하나 — 어느 타일셋의 어느 영역이고 월드에서 얼마나 큰가.
#[derive(Clone, Debug)]
struct Plan {
    name: String,
    kind: ArtKind,
    tileset: String,
    px: (u32, u32, u32, u32),
    /// 오브젝트의 월드 크기 (m). 지면 그림은 칸 크기에 맞추므로 쓰지 않는다.
    size: Vec2,
    diamond: bool,
    /// 발 위치를 그림 아래끝에서 올리는 양 (m).
    foot: f32,
    light: Option<PropLight>,
    cliff: Option<String>,
    model: Option<PropModel>,
}

/// 파일을 읽고 그림에 맞는지 확인한 결과. GPU 를 모르므로 테스트가 여기까지 본다.
#[derive(Debug)]
struct TerrainPlan {
    /// 타일셋 이름 → (그림, 축척).
    images: BTreeMap<String, (Image, f32)>,
    /// 타일셋 이름 → 그림 경로 (파일에 적힌 그대로). 다시 읽을 때 같은 그림을 알아보는 열쇠다.
    paths: BTreeMap<String, String>,
    entries: BTreeMap<ArtId, Plan>,
    /// 그림 파일이 없어 뺀 타일셋 — 그 그림들만 빠지고 나머지는 쓴다.
    missing: Vec<String>,
    cliffs: BTreeMap<String, CliffSet>,
}

/// 지형 데이터를 읽는다. 디스크 파일이 있으면 그것이, 없으면 내장본이 쓰인다.
///
/// # Errors
/// 디스크 파일이 **있는데 잘못된 경우**는 오류다 — 고친 것이 적용 안 된 채 모르고 지나가지
/// 않도록 (`game_data` 와 같은 규칙). 그림 파일을 못 읽는 것도 오류다.
fn plan() -> Result<TerrainPlan, String> {
    let path = Path::new(DISK_PATH);
    let (text, label) = match std::fs::read_to_string(path) {
        Ok(text) => (text, DISK_PATH.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            (EMBEDDED.to_string(), "내장 지형 데이터".to_string())
        }
        Err(e) => return Err(format!("{DISK_PATH}: {e}")),
    };
    // 그림 경로는 작업 디렉터리 기준이다 (`data/…` 와 같은 규칙).
    parse(&text, Path::new("")).map_err(|e| format!("{label}: {e}"))
}

/// `base` 는 그림 경로의 기준 폴더다. 실행 중에는 작업 디렉터리(`""`)이고, 테스트는
/// 저장소 루트를 넘긴다 — **작업 디렉터리를 바꾸지 않는다** (테스트가 한 프로세스에서
/// 병렬로 돌기 때문에 전역 상태를 건드리면 서로 깨진다).
fn parse(text: &str, base: &Path) -> Result<TerrainPlan, String> {
    let file: TerrainFile = ron::from_str(text).map_err(|e| e.to_string())?;
    if file.version != 1 {
        return Err(format!("형식 {} 은(는) 읽을 수 없음", file.version));
    }

    let mut problems: Vec<String> = Vec::new();
    let mut missing: Vec<String> = Vec::new();
    let mut images: BTreeMap<String, (Image, f32)> = BTreeMap::new();
    for (name, set) in &file.tilesets {
        if !(set.pixels_per_meter.is_finite() && set.pixels_per_meter > 0.0) {
            problems.push(format!(
                "타일셋 {name}: pixels_per_meter 는 양수여야 함 (지금 {})",
                set.pixels_per_meter
            ));
            continue;
        }
        match std::fs::read(base.join(&set.image)).map_err(|e| e.to_string()) {
            Ok(bytes) => match Image::decode_png(&bytes) {
                Ok(image) => {
                    images.insert(name.clone(), (image, set.pixels_per_meter));
                }
                Err(e) => problems.push(format!("타일셋 {name} ({}): {e}", set.image)),
            },
            // 그림 파일이 없는 것은 그 타일셋만 뺀다 — 받아온 팩·생성기 결과물은 머신마다 있을 수도 없을 수도 있다.
            Err(e) if !base.join(&set.image).exists() => {
                missing.push(format!("타일셋 {name} ({}): {e}", set.image));
            }
            Err(e) => problems.push(format!("타일셋 {name} ({}): {e}", set.image)),
        }
    }

    let mut entries: BTreeMap<ArtId, Plan> = BTreeMap::new();
    let tables = [
        (ArtKind::Ground, &file.ground),
        (ArtKind::Prop, &file.props),
    ];
    for (kind, table) in tables {
        for (&id, art) in table {
            if id == ArtId::NONE.raw() {
                problems.push(format!("{}: 번호 0 은 '그림 없음' 예약", art.name));
                continue;
            }
            if art.name.trim().is_empty() {
                problems.push(format!("번호 {id}: 이름이 비어 있음"));
            }
            if !id_in_layer(kind, id) {
                problems.push(format!(
                    "{} ({id}): {} 번호 구간 밖 — 지면 1~99·1000~9999, 오브젝트 100~999·10000~",
                    art.name,
                    if kind == ArtKind::Ground {
                        "지면"
                    } else {
                        "오브젝트"
                    }
                ));
            }
            if entries.contains_key(&ArtId::new(id)) {
                problems.push(format!(
                    "번호 {id} 가 두 번 나온다 (지면/오브젝트 공용 번호)"
                ));
                continue;
            }
            let Some((image, ppm)) = images.get(&art.tileset) else {
                // 타일셋 자체가 잘못됐으면 이미 보고했다 — 같은 오류를 두 번 내지 않는다.
                if file.tilesets.contains_key(&art.tileset) {
                    continue;
                }
                problems.push(format!("{}: 없는 타일셋 {}", art.name, art.tileset));
                continue;
            };
            let (x, y, w, h) = art.px;
            if w == 0 || h == 0 {
                problems.push(format!("{}: 크기가 0 인 영역", art.name));
                continue;
            }
            // 그림 밖을 가리키면 UV 가 옆 칸이나 가장자리를 비춘다 — 조용히 넘기지 않는다.
            if x + w > image.width() || y + h > image.height() {
                problems.push(format!(
                    "{}: 영역 ({x}, {y}, {w}, {h}) 가 그림 {}×{} 밖",
                    art.name,
                    image.width(),
                    image.height()
                ));
                continue;
            }
            entries.insert(
                ArtId::new(id),
                Plan {
                    name: art.name.clone(),
                    kind,
                    tileset: art.tileset.clone(),
                    px: art.px,
                    size: Vec2::new(w as f32 / ppm, h as f32 / ppm),
                    diamond: art.diamond,
                    foot: art.foot as f32 / ppm,
                    light: art.light.map(|l| PropLight {
                        offset: Vec2::new(
                            (l.at.0 as f32 - w as f32 * 0.5) / ppm,
                            (h as f32 - l.at.1 as f32) / ppm,
                        ),
                        color: [l.color.0, l.color.1, l.color.2],
                        radius: l.radius,
                        intensity: l.intensity,
                    }),
                    cliff: art.cliff.clone(),
                    model: art.model.clone(),
                },
            );
        }
    }

    // 절벽 묶음 — 오브젝트 번호여야 한다 (그림이 빠진 타일셋의 것이면 그 묶음만 뺀다).
    let mut cliffs = BTreeMap::new();
    for (name, c) in &file.cliffs {
        let ids = [
            c.top.0, c.top.1, c.rock.0, c.rock.1, c.stairs.0, c.stairs.1, c.stairs.2, c.stairs.3,
        ];
        if let Some(bad) = ids.iter().find(|&&id| !file.props.contains_key(&id)) {
            problems.push(format!("절벽 묶음 {name}: 오브젝트 {bad} 가 없음"));
            continue;
        }
        if ids.iter().all(|&id| entries.contains_key(&ArtId::new(id))) {
            let a = ArtId::new;
            cliffs.insert(
                name.clone(),
                CliffSet {
                    top: [a(c.top.0), a(c.top.1)],
                    rock: [a(c.rock.0), a(c.rock.1)],
                    stairs: [a(c.stairs.0), a(c.stairs.1), a(c.stairs.2), a(c.stairs.3)],
                    wall: c.wall.clone(),
                    stairs_model: c.stairs_model.clone(),
                },
            );
        }
    }
    for art in file.ground.values() {
        if let Some(name) = &art.cliff
            && !file.cliffs.contains_key(name)
        {
            problems.push(format!("{}: 없는 절벽 묶음 {name}", art.name));
        }
    }

    if problems.is_empty() {
        let paths = file
            .tilesets
            .iter()
            .map(|(name, set)| (name.clone(), set.image.clone()))
            .collect();
        Ok(TerrainPlan {
            images,
            paths,
            entries,
            missing,
            cliffs,
        })
    } else {
        Err(problems.join(" / "))
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 올라간 데이터
// ─────────────────────────────────────────────────────────────────────────────

/// 그릴 준비가 된 그림 하나.
#[derive(Clone, Debug)]
pub(crate) struct Art {
    pub(crate) name: String,
    pub(crate) kind: ArtKind,
    texture: TextureId,
    uv: UvRect,
    /// 오브젝트의 월드 크기 (m).
    size: Vec2,
    diamond: bool,
    foot: f32,
    light: Option<PropLight>,
    /// 지면: 높을 때 쓸 절벽 묶음 이름.
    cliff: Option<String>,
    /// 오브젝트: 그림 대신 그릴 3D 모델 — 올라가 있으면 이것, 아니면 그림.
    pub(crate) model: Option<PropModel>,
}

/// 지형 그림 모음 — 타일셋 텍스처와 그림 목록.
#[derive(Debug, Default)]
pub(crate) struct Terrain {
    entries: BTreeMap<ArtId, Art>,
    /// 이미 GPU 에 올린 그림 — **경로** → 텍스처.
    ///
    /// 팔레트 창에서 그림을 고를 때마다 `terrain.ron` 이 바뀌어 다시 읽는다 — 그때는 경로로
    /// 알아보고 새 그림만 올린다. 그림 파일의 **내용**을 바꿨으면 *보기 → 그림 다시 읽기*.
    uploaded: BTreeMap<String, TextureId>,
    /// 그림 파일이 없어 뺀 타일셋 — 불러온 쪽이 알림으로 띄운다.
    pub(crate) missing: Vec<String>,
    cliffs: BTreeMap<String, CliffSet>,
}

impl Terrain {
    /// 오브젝트가 쓰는 3D 모델 경로 — 앱이 미리 올린다.
    pub(crate) fn model_paths(&self) -> impl Iterator<Item = &str> {
        self.entries
            .values()
            .filter_map(|a| a.model.as_ref().map(|m| m.path.as_str()))
            .chain(self.cliffs.values().flat_map(|c| {
                [c.wall.as_ref(), c.stairs_model.as_ref()]
                    .into_iter()
                    .flatten()
                    .map(|m| m.path.as_str())
            }))
    }

    /// GPU 에 올린 타일셋 텍스처 — 그림을 다시 읽을 때 옛 것을 풀려고.
    pub(crate) fn textures(&self) -> Vec<TextureId> {
        self.uploaded.values().copied().collect()
    }

    /// 지형 데이터를 읽어 타일셋을 GPU 에 올린다.
    ///
    /// # Errors
    /// 파일이나 그림이 잘못되면 오류 — 호출자가 알림으로 띄우고 **그림 없이** 계속한다
    /// (지형 그림이 없어도 편집·플레이는 돌아간다).
    pub(crate) fn load(renderer: &mut impl Renderer) -> Result<Self, String> {
        let mut terrain = Self::default();
        terrain.reload(renderer)?;
        Ok(terrain)
    }

    /// `terrain.ron` 을 다시 읽는다 — 팔레트 창에서 항목을 추가한 뒤에 부른다.
    ///
    /// 실패하면 **지금 목록을 그대로 둔다** (반쯤 바뀐 상태를 만들지 않는다).
    pub(crate) fn reload(&mut self, renderer: &mut impl Renderer) -> Result<(), String> {
        let plan = plan()?;
        let mut textures: BTreeMap<String, TextureId> = BTreeMap::new();
        for (name, (image, _)) in &plan.images {
            let path = plan.paths.get(name).cloned().unwrap_or_default();
            let id = match self.uploaded.get(&path) {
                Some(&id) => id,
                None => {
                    let id = renderer
                        .load_texture(&image.desc("tileset"))
                        .map_err(|e| format!("타일셋 {name}: {e}"))?;
                    self.uploaded.insert(path, id);
                    id
                }
            };
            textures.insert(name.clone(), id);
        }

        let mut entries = BTreeMap::new();
        for (id, p) in plan.entries {
            let Some(&texture) = textures.get(&p.tileset) else {
                continue;
            };
            let (image, _) = &plan.images[&p.tileset];
            entries.insert(
                id,
                Art {
                    name: p.name,
                    kind: p.kind,
                    texture,
                    uv: uv_of(p.px, image.width(), image.height()),
                    size: p.size,
                    diamond: p.diamond,
                    foot: p.foot,
                    light: p.light,
                    cliff: p.cliff,
                    model: p.model,
                },
            );
        }
        self.entries = entries;
        self.missing = plan.missing;
        self.cliffs = plan.cliffs;
        Ok(())
    }

    pub(crate) fn get(&self, id: ArtId) -> Option<&Art> {
        self.entries.get(&id)
    }

    /// 도구 패널용 목록 — `(번호, 이름, 종류)`, 번호 오름차순.
    pub(crate) fn list(&self) -> Vec<(ArtId, &str, ArtKind)> {
        self.entries
            .iter()
            .map(|(&id, art)| (id, art.name.as_str(), art.kind))
            .collect()
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 팔레트 창에서 고른 그림을 `terrain.ron` 에 추가 (P4)
// ─────────────────────────────────────────────────────────────────────────────
//
// 이 파일은 **사람이 주석을 달아 쓴 파일**이다. serde 로 읽었다가 다시 쓰면 주석이 전부 사라진다.
// 그래서 블록(`tilesets` / `ground` / `props`) 끝에 **한 줄을 텍스트로 끼워 넣고**, 쓰기 전에
// 결과를 다시 파싱해 새 항목이 제대로 들어갔는지 확인한다. 파일 모양을 알아볼 수 없으면
// 추측해서 고치지 않고 오류를 낸다.

/// 지면 그림 번호 구간 — 처음 판 1~99 에 넉넉한 1000~9999 를 더했다 (2026-12-08, 지형 리소스가 늘어날 자리).
/// 존 파일·맵 조각에 이 번호가 실린다. 지면·오브젝트는 번호 공간을 나눠 쓴다(겹치지 않는다).
const GROUND_IDS: [core::ops::RangeInclusive<u16>; 2] = [1..=99, 1000..=9999];
/// 정적 오브젝트 번호 구간 — 100~999 와 10000~.
const PROP_IDS: [core::ops::RangeInclusive<u16>; 2] = [100..=999, 10000..=u16::MAX];

/// 그 층의 번호인가 — terrain.ron 을 읽을 때 표와 번호 구간이 맞는지 본다.
pub(crate) fn id_in_layer(kind: ArtKind, id: u16) -> bool {
    let ranges = match kind {
        ArtKind::Ground => &GROUND_IDS,
        ArtKind::Prop => &PROP_IDS,
    };
    ranges.iter().any(|r| r.contains(&id))
}

/// 팔레트 창에서 고른 그림 한 조각.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pick {
    /// 그림 경로 — 작업 디렉터리 기준, **`/` 구분**(두 OS 에서 같은 파일이 되도록).
    pub(crate) image: String,
    /// 그림 안의 픽셀 사각형 `(x, y, 폭, 높이)`.
    pub(crate) px: (u32, u32, u32, u32),
    pub(crate) kind: ArtKind,
    /// **새 타일셋을 만들 때만** 쓰는 축척 — 팔레트 창의 칸 크기(= 1m 로 본다).
    pub(crate) pixels_per_meter: f32,
}

/// [`find_or_add`] 의 결과.
#[derive(Debug)]
pub(crate) struct Added {
    pub(crate) id: ArtId,
    /// 새 파일 내용. 이미 있던 그림이면 입력과 같다.
    pub(crate) text: String,
    /// 새로 추가했나 (이미 있던 그림이면 `false`).
    pub(crate) created: bool,
}

/// 같은 그림·같은 영역·같은 층이 이미 있으면 그 번호를, 없으면 항목을 추가한 새 텍스트를 돌려준다.
///
/// 타일셋도 없으면 함께 추가한다. 번호는 층의 구간(지면 1~99·1000~9999 / 오브젝트 100~999·10000~)에서 **비어 있는 가장
/// 작은 것** — 지면·오브젝트가 번호 공간을 공유하므로 두 표를 다 본다.
pub(crate) fn find_or_add(text: &str, pick: &Pick) -> Result<Added, String> {
    let file: TerrainFile = ron::from_str(text).map_err(|e| format!("지형 데이터: {e}"))?;
    let image = pick.image.replace('\\', "/");
    let (x, y, w, h) = pick.px;
    if w == 0 || h == 0 {
        return Err(String::from("크기가 0 인 영역은 추가할 수 없음"));
    }

    // 이 그림을 쓰는 타일셋 — 없으면 새로 만든다.
    let existing_set = file
        .tilesets
        .iter()
        .find(|(_, set)| set.image.replace('\\', "/") == image)
        .map(|(name, _)| name.clone());

    let table = match pick.kind {
        ArtKind::Ground => &file.ground,
        ArtKind::Prop => &file.props,
    };
    if let Some(set) = &existing_set
        && let Some((&id, _)) = table
            .iter()
            .find(|(_, art)| &art.tileset == set && art.px == pick.px)
    {
        return Ok(Added {
            id: ArtId::new(id),
            text: text.to_string(),
            created: false,
        });
    }

    let mut out = text.to_string();
    let set = match existing_set {
        Some(name) => name,
        None => {
            if !(pick.pixels_per_meter.is_finite() && pick.pixels_per_meter > 0.0) {
                return Err(format!(
                    "축척은 양수여야 함 (지금 {})",
                    pick.pixels_per_meter
                ));
            }
            let name = unique_tileset_name(&file, &image);
            let entry = format!(
                "        {}: (\n            image: {},\n            pixels_per_meter: {:?},\n        ),",
                ron_string(&name),
                ron_string(&image),
                pick.pixels_per_meter
            );
            out = insert_into_block(&out, "tilesets", &entry)?;
            name
        }
    };

    let ranges = match pick.kind {
        ArtKind::Ground => GROUND_IDS,
        ArtKind::Prop => PROP_IDS,
    };
    let id = ranges
        .into_iter()
        .flatten()
        .find(|id| !file.ground.contains_key(id) && !file.props.contains_key(id))
        .ok_or_else(|| String::from("이 층에 쓸 수 있는 번호가 남지 않았음"))?;

    // 이름은 나중에 사람이 고치라고 만들어 둔다 — 파일 이름과 칸 좌표면 어디서 왔는지 안다.
    let stem = Path::new(&image)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("그림");
    let name = format!("{stem} {x},{y}");
    let block = match pick.kind {
        ArtKind::Ground => "ground",
        ArtKind::Prop => "props",
    };
    let entry = format!(
        "        {id}: (name: {}, tileset: {}, px: ({x}, {y}, {w}, {h})),",
        ron_string(&name),
        ron_string(&set)
    );
    out = insert_into_block(&out, block, &entry)?;

    // 끼워 넣은 결과가 여전히 읽히고, 새 항목이 정말 들어갔는지 확인한 뒤에만 돌려준다.
    let check: TerrainFile =
        ron::from_str(&out).map_err(|e| format!("추가한 결과를 읽을 수 없음 (버그): {e}"))?;
    let added = match pick.kind {
        ArtKind::Ground => check.ground.get(&id),
        ArtKind::Prop => check.props.get(&id),
    };
    if !added.is_some_and(|a| a.tileset == set && a.px == pick.px) {
        return Err(String::from("추가한 항목이 결과에 없음 (버그)"));
    }
    Ok(Added {
        id: ArtId::new(id),
        text: out,
        created: true,
    })
}

/// 디스크의 `data/terrain.ron` 에 [`find_or_add`] 를 적용한다. 파일이 없으면 내장본에서 시작해 만든다.
///
/// 쓰기는 임시 파일에 쓴 뒤 이름 바꾸기 — 도중에 멈춰도 원래 파일이 반쯤 덮이지 않는다.
pub(crate) fn add_to_disk(pick: &Pick) -> Result<Added, String> {
    let path = Path::new(DISK_PATH);
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => EMBEDDED.to_string(),
        Err(e) => return Err(format!("{DISK_PATH}: {e}")),
    };
    let added = find_or_add(&text, pick)?;
    if added.created {
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let tmp = path.with_extension("ron.tmp");
        std::fs::write(&tmp, &added.text).map_err(|e| format!("{}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, path).map_err(|e| format!("{DISK_PATH}: {e}"))?;
    }
    Ok(added)
}

/// 블록 `    이름: {` 의 닫는 줄 `    },` 바로 앞에 `line` 을 끼워 넣는다.
///
/// 블록이 없으면(생략 가능한 `ground`/`props`) 맨 끝 `)` 앞에 새로 만든다.
/// 우리가 쓰는 들여쓰기(4칸) 그대로일 때만 알아본다 — 모양이 다르면 추측하지 않고 오류.
fn insert_into_block(text: &str, block: &str, line: &str) -> Result<String, String> {
    let lines: Vec<&str> = text.lines().collect();
    let open = format!("    {block}: {{");
    let start = lines.iter().position(|l| l.trim_end() == open);

    let mut out: Vec<String> = lines.iter().map(|l| (*l).to_string()).collect();
    match start {
        Some(start) => {
            let close = lines[start + 1..]
                .iter()
                .position(|l| l.trim_end() == "    },")
                .map(|i| start + 1 + i)
                .ok_or_else(|| {
                    format!("terrain.ron 의 `{block}` 블록 끝을 찾지 못함 — 들여쓰기가 바뀌었나?")
                })?;
            out.insert(close, line.to_string());
        }
        None => {
            let end = lines
                .iter()
                .rposition(|l| l.trim_start().starts_with(')'))
                .ok_or_else(|| String::from("terrain.ron 의 끝 `)` 를 찾지 못함"))?;
            out.splice(end..end, [open, line.to_string(), String::from("    },")]);
        }
    }
    let mut joined = out.join("\n");
    if text.ends_with('\n') {
        joined.push('\n');
    }
    Ok(joined)
}

/// 그림 파일 이름에서 타일셋 이름을 만든다. 이미 있으면 `_2`, `_3` … 을 붙인다.
fn unique_tileset_name(file: &TerrainFile, image: &str) -> String {
    let stem: String = Path::new(image)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("tileset")
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect();
    let stem = if stem.is_empty() {
        String::from("tileset")
    } else {
        stem
    };
    (1..)
        .map(|n| {
            if n == 1 {
                stem.clone()
            } else {
                format!("{stem}_{n}")
            }
        })
        .find(|name| !file.tilesets.contains_key(name))
        .unwrap_or(stem)
}

/// RON 문자열 리터럴 — 따옴표와 역슬래시를 이스케이프한다.
fn ron_string(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// 픽셀 사각형 → 정규화 UV. 좌상단 원점은 양쪽이 같다.
fn uv_of((x, y, w, h): (u32, u32, u32, u32), width: u32, height: u32) -> UvRect {
    let (iw, ih) = (width.max(1) as f32, height.max(1) as f32);
    UvRect {
        min: Vec2::new(x as f32 / iw, y as f32 / ih),
        max: Vec2::new((x + w) as f32 / iw, (y + h) as f32 / ih),
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 그리기
// ─────────────────────────────────────────────────────────────────────────────

/// 칸마다 칠해진 그림 — 씬과 플레이가 같은 형태로 들고 있다.
pub(crate) type ArtLayer = BTreeMap<TileCoord, ArtId>;

/// 지면 그림을 **지면 층**에 그린다. 보이는 범위만 훑는다.
/// 지면 그림에 3D 모델(`model`)이 있고 올라가 있으면 칸 가운데에 그 메쉬를 눕혀 깐다 — 바닥 타일 모델.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_ground(
    art: &ArtLayer,
    map: &TileMap,
    terrain: &Terrain,
    camera: &Camera2d,
    depth_bias: f32,
    elevate: bool,
    models: Option<&crate::models::ModelLibrary>,
    out: &mut Vec<RenderCommand>,
) {
    let size = Vec2::splat(map.tile_size());
    // 마름모 그림이 붙을 땅 위 사각형 — 화면 가로축으로 돌리고, 세로는 눌리는 만큼 늘린다.
    let (right, ..) = camera.basis();
    let screen_rotation = right.y.atan2(right.x);
    let stretch = 1.0 / camera.clamped_pitch().sin().max(1e-3);
    for (at, entry) in visible(art, terrain, map, camera, ArtKind::Ground) {
        // 높은 칸은 오브젝트 층에서 그 높이로 (build_raised).
        if elevate && raised(map, at) {
            continue;
        }
        if let Some(m) = &entry.model
            && let Some(loaded) = models.and_then(|lib| lib.path(&m.path))
        {
            let c = map.tile_center(at);
            out.push(RenderCommand::DrawMesh {
                mesh: loaded.mesh,
                transform: loaded.transform_scaled(
                    Vec3::new(c.x, c.y, 0.0),
                    m.yaw.to_radians(),
                    m.scale,
                ),
                tint: [1.0; 4],
                joints: None,
                dye: [1.0; 4],
            });
            continue;
        }
        if entry.diamond {
            out.push(RenderCommand::DrawRect {
                center: map.tile_center(at),
                size: Vec2::new(entry.size.x, entry.size.y * stretch),
                rotation: screen_rotation,
                z: 0.0,
                depth_bias,
                color: [1.0; 4],
                uv: entry.uv,
                texture: entry.texture,
            });
            continue;
        }
        out.push(RenderCommand::DrawRect {
            center: map.tile_center(at),
            size,
            rotation: 0.0,
            z: 0.0,
            depth_bias,
            // 그림 그대로 — 색을 곱하지 않는다.
            color: [1.0; 4],
            uv: entry.uv,
            texture: entry.texture,
        });
    }
}

/// 정적 오브젝트를 **오브젝트 층**에 빌보드로 그린다.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_props(
    art: &ArtLayer,
    map: &TileMap,
    terrain: &Terrain,
    camera: &Camera2d,
    depth_bias: f32,
    elevate: bool,
    models: Option<&crate::models::ModelLibrary>,
    out: &mut Vec<RenderCommand>,
) {
    build_props_tinted(
        art, map, terrain, camera, depth_bias, elevate, [1.0; 4], models, out,
    );
}

/// [`build_props`] 에 색을 곱해서 — 다 캐서 시든 채집물을 어둡게 그릴 때.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_props_tinted(
    art: &ArtLayer,
    map: &TileMap,
    terrain: &Terrain,
    camera: &Camera2d,
    depth_bias: f32,
    elevate: bool,
    tint: [f32; 4],
    models: Option<&crate::models::ModelLibrary>,
    out: &mut Vec<RenderCommand>,
) {
    let (right, up, _) = camera.basis();
    for (at, entry) in visible(art, terrain, map, camera, ArtKind::Prop) {
        let center = map.tile_center(at);
        let z = if elevate { tile_base(map, at) } else { 0.0 };
        // 3D 모델이 올라가 있으면 그림 대신 메쉬 — 칸 가운데 땅에 세운다
        if let Some(m) = &entry.model
            && let Some(loaded) = models.and_then(|lib| lib.path(&m.path))
        {
            let ground = Vec3::new(center.x, center.y, z);
            if let Some(l) = entry.light {
                out.push(RenderCommand::AddLight(PointLight {
                    pos: ground + Vec3::Z * l.offset.y,
                    color: l.color,
                    radius: l.radius,
                    intensity: l.intensity,
                }));
            }
            out.push(RenderCommand::DrawMesh {
                mesh: loaded.mesh,
                transform: loaded.transform_scaled(ground, m.yaw.to_radians(), m.scale),
                tint,
                joints: None,
                dye: [1.0; 4],
            });
            continue;
        }
        // 칸 중심에 발을 딛고 위로 선다. `foot` 만큼 화면 아래로 내려 그림 속 발 위치를 칸 중심에 맞춘다.
        let pos = Vec3::new(center.x, center.y, z) - up * entry.foot;
        if let Some(l) = entry.light {
            out.push(RenderCommand::AddLight(PointLight {
                pos: pos + right * l.offset.x + up * l.offset.y,
                color: l.color,
                radius: l.radius,
                intensity: l.intensity,
            }));
        }
        out.push(RenderCommand::DrawSprite {
            pos,
            size: entry.size,
            anchor: SpriteAnchor::BottomCenter,
            depth_bias,
            uv: entry.uv,
            texture: entry.texture,
            tint,
        });
    }
}

/// 칸 바닥의 높이 (m) — 레벨 × [`LEVEL_HEIGHT`]. 경사로도 자기 레벨 높이에서 시작한다.
pub(crate) fn tile_base(map: &TileMap, at: TileCoord) -> f32 {
    map.get(at)
        .map_or(0.0, |t| f32::from(t.level) * LEVEL_HEIGHT)
}

/// 높이 레벨이 있거나 경사로인 칸 — 오브젝트 층에서 그린다.
fn raised(map: &TileMap, at: TileCoord) -> bool {
    map.get(at).is_some_and(|t| t.level > 0 || t.ramp)
}

/// 이웃 네 방향 `(+X, +Y, -X, -Y)` — 계단 그림 순서와 같다.
const DIRS: [(i32, i32); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];

/// 경사로가 오르는 방향 — 한 레벨 높은 이웃 쪽 (`DIRS` 번호).
fn ramp_dir(map: &TileMap, at: TileCoord) -> Option<usize> {
    let t = map.get(at)?;
    if !t.ramp {
        return None;
    }
    DIRS.iter().position(|&(dx, dy)| {
        map.get(TileCoord::new(at.x + dx, at.y + dy))
            .is_some_and(|n| n.level == t.level + 1)
    })
}

/// 월드 자리의 땅 높이 (m) — 경사로 위는 높은 이웃 쪽으로 선형으로 오른다.
pub(crate) fn height_at(map: &TileMap, p: Vec2) -> f32 {
    let at = map.world_to_tile(p);
    let base = tile_base(map, at);
    let Some(dir) = ramp_dir(map, at) else {
        return base;
    };
    let local = (p - map.origin()) / map.tile_size() - Vec2::new(at.x as f32, at.y as f32);
    let t = match dir {
        0 => local.x,
        1 => local.y,
        2 => 1.0 - local.x,
        _ => 1.0 - local.y,
    };
    base + t.clamp(0.0, 1.0) * LEVEL_HEIGHT
}

/// 화면 점 → 땅 위 월드 자리 — 높은 칸부터 그 높이의 평면과 시선이 만나는 곳을 찾는다.
pub(crate) fn pick(camera: &Camera2d, map: &TileMap, screen: Vec2) -> Vec2 {
    let ground = camera.screen_to_world(screen);
    let (_, g_up) = camera.ground_axes();
    let pitch = camera.clamped_pitch();
    // 높이 z 의 평면에서는 땅(z=0) 교점보다 화면 쪽으로 z·cot(고도) 만큼 앞이다.
    let at_height = |z: f32| ground - g_up * (z * pitch.cos() / pitch.sin().max(1e-3));
    for level in (1..=8u8).rev() {
        let z = f32::from(level) * LEVEL_HEIGHT;
        let p = at_height(z);
        if (height_at(map, p) - z).abs() < LEVEL_HEIGHT * 0.5 {
            return at_height(height_at(map, p));
        }
        // 경사로는 한 레벨 사이 어디든 — 반 레벨 아래도 본다.
        let p = at_height(z - LEVEL_HEIGHT * 0.5);
        if ramp_dir(map, map.world_to_tile(p)).is_some() {
            return at_height(height_at(map, p));
        }
    }
    ground
}

/// 높은 칸을 **오브젝트 층**에 그린다 — 그 높이의 바닥, 화면 쪽 변의 절벽면, 경사로 계단.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_raised(
    art: &ArtLayer,
    map: &TileMap,
    terrain: &Terrain,
    camera: &Camera2d,
    ground_bias: f32,
    prop_bias: f32,
    models: Option<&crate::models::ModelLibrary>,
    out: &mut Vec<RenderCommand>,
) {
    let (right, up, _) = camera.basis();
    let screen_rotation = right.y.atan2(right.x);
    let stretch = 1.0 / camera.clamped_pitch().sin().max(1e-3);
    let (view_min, view_max) = camera.visible_bounds();
    let lo = map.world_to_tile(view_min);
    let hi = map.world_to_tile(view_max);
    // 절벽은 화면 밖 칸의 것도 위로 솟아 보일 수 있다.
    let pad = PROP_VIEW_PAD;
    let half = map.tile_size() * 0.5;
    let sprite = |id: ArtId, pos: Vec3, out: &mut Vec<RenderCommand>| {
        if let Some(e) = terrain.get(id) {
            out.push(RenderCommand::DrawSprite {
                pos: pos - up * e.foot,
                size: e.size,
                anchor: SpriteAnchor::BottomCenter,
                depth_bias: prop_bias,
                uv: e.uv,
                texture: e.texture,
                tint: [1.0; 4],
            });
        }
    };
    let mut drawn = 0;
    for y in (lo.y - pad)..=(hi.y + pad) {
        for x in (lo.x - pad)..=(hi.x + pad) {
            let at = TileCoord::new(x, y);
            let Some(tile) = map.get(at) else { continue };
            if !(tile.level > 0 || tile.ramp) || drawn >= MAX_PER_FRAME {
                continue;
            }
            drawn += 1;
            let c = map.tile_center(at);
            let z = f32::from(tile.level) * LEVEL_HEIGHT;
            let ground = art.get(&at).and_then(|&id| terrain.get(id));
            // 경사로 칸은 계단 그림이 칸을 다 덮는다 — 바닥을 함께 그리면 그 화면 쪽 절반이 (한 깊이로 선)
            // 계단 그림보다 가깝다고 판정되어 계단을 덮는다.
            if let Some(e) = ground.filter(|_| ramp_dir(map, at).is_none()) {
                let size = if e.diamond {
                    Vec2::new(e.size.x, e.size.y * stretch)
                } else {
                    Vec2::splat(map.tile_size())
                };
                out.push(RenderCommand::DrawRect {
                    center: c,
                    size,
                    rotation: if e.diamond { screen_rotation } else { 0.0 },
                    z,
                    depth_bias: ground_bias,
                    color: [1.0; 4],
                    uv: e.uv,
                    texture: e.texture,
                });
            }
            let set = ground
                .and_then(|e| e.cliff.as_deref())
                .or(Some("default"))
                .and_then(|name| terrain.cliffs.get(name));
            let Some(set) = set else { continue };
            if let Some(dir) = ramp_dir(map, at) {
                if let Some((m, l)) = loaded_model(models, &set.stairs_model) {
                    let yaw = dir as f32 * std::f32::consts::FRAC_PI_2 + m.yaw.to_radians();
                    out.push(RenderCommand::DrawMesh {
                        mesh: l.mesh,
                        transform: l.transform_fit(
                            Vec3::new(c.x, c.y, z),
                            yaw,
                            m.scale,
                            LEVEL_HEIGHT,
                        ),
                        tint: [1.0; 4],
                        joints: None,
                        dye: [1.0; 4],
                    });
                } else {
                    sprite(set.stairs[dir], Vec3::new(c.x, c.y, z), out);
                }
            }
            if tile.ramp {
                continue;
            }
            // 3D 벽 — 칸을 레벨마다 덩어리로 쌓는다(가려진 면은 깊이가 지운다). 절벽면 그림은 그리지 않는다.
            if let Some((m, l)) = loaded_model(models, &set.wall) {
                for k in 0..tile.level {
                    out.push(RenderCommand::DrawMesh {
                        mesh: l.mesh,
                        transform: l.transform_fit(
                            Vec3::new(c.x, c.y, f32::from(k) * LEVEL_HEIGHT),
                            m.yaw.to_radians(),
                            m.scale,
                            LEVEL_HEIGHT,
                        ),
                        tint: [1.0; 4],
                        joints: None,
                        dye: [1.0; 4],
                    });
                }
                continue;
            }
            // 화면 쪽을 보는 변(+X → 면 0, -Y → 면 1) — 낮은 이웃과의 차이만큼 쌓는다.
            for (face, (dx, dy)) in [(1, 0), (0, -1)].into_iter().enumerate() {
                let n_at = TileCoord::new(x + dx, y + dy);
                let n = map.get(n_at);
                // 이 칸으로 오르는 경사로면 벽이 없다.
                if ramp_dir(map, n_at).is_some_and(|d| DIRS[d] == (-dx, -dy)) {
                    continue;
                }
                let below = n.map_or(0, |n| n.level);
                if below >= tile.level {
                    continue;
                }
                let edge = c + Vec2::new(dx as f32, dy as f32) * half;
                for m in below..tile.level {
                    let id = if m + 1 == tile.level {
                        set.top[face]
                    } else {
                        set.rock[face]
                    };
                    sprite(
                        id,
                        Vec3::new(edge.x, edge.y, f32::from(m) * LEVEL_HEIGHT),
                        out,
                    );
                }
            }
        }
    }
}

/// 데이터의 모델 칸과 올라간 모델 — 아직 안 올라갔으면 `None` (그림으로 대신 그린다).
fn loaded_model<'a>(
    models: Option<&'a crate::models::ModelLibrary>,
    m: &'a Option<PropModel>,
) -> Option<(&'a PropModel, &'a crate::models::LoadedModel)> {
    let m = m.as_ref()?;
    Some((m, models?.path(&m.path)?))
}

/// 아이소 — 놓은 **막힌 블록**을 한 레벨 높이의 상자로 그린다 (오브젝트 층, [`build_raised`] 와 같은 이유).
///
/// 윗면은 블록 색 사각형, 화면 쪽 두 면(+X·-Y)은 기본 절벽 그림(`cliffs` 의 `default` 바위)에 블록 색을 곱한다.
/// 옆 칸도 막힌 블록이면 그 면은 가려지므로 그리지 않는다. `marks` 는 부수는 중인 칸 — 윗면에 남은 만큼 어두운 띠.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_blocks_iso(
    map: &TileMap,
    blocks: &[(TileCoord, [f32; 4])],
    marks: &[(TileCoord, f32)],
    terrain: &Terrain,
    camera: &Camera2d,
    ground_bias: f32,
    prop_bias: f32,
    out: &mut Vec<RenderCommand>,
) {
    let (_, up, _) = camera.basis();
    let size = map.tile_size();
    let half = size * 0.5;
    let solid = |at: TileCoord| map.get(at).is_some_and(|t| !t.walkable);
    let rock = terrain.cliffs.get("default").map(|s| s.rock);
    let top_of = |at: TileCoord| {
        let base = tile_base(map, at);
        if solid(at) { base + LEVEL_HEIGHT } else { base }
    };
    for &(at, color) in blocks.iter().take(MAX_PER_FRAME) {
        let c = map.tile_center(at);
        let base = tile_base(map, at);
        out.push(RenderCommand::DrawRect {
            center: c,
            size: Vec2::splat(size),
            rotation: 0.0,
            z: base + LEVEL_HEIGHT,
            depth_bias: ground_bias,
            color,
            uv: UvRect::FULL,
            texture: TextureId::WHITE,
        });
        let Some(rock) = rock else { continue };
        for (face, (dx, dy)) in [(1, 0), (0, -1)].into_iter().enumerate() {
            if solid(TileCoord::new(at.x + dx, at.y + dy)) {
                continue;
            }
            let Some(e) = terrain.get(rock[face]) else {
                continue;
            };
            let edge = c + Vec2::new(dx as f32, dy as f32) * half;
            out.push(RenderCommand::DrawSprite {
                pos: Vec3::new(edge.x, edge.y, base) - up * e.foot,
                size: e.size,
                anchor: SpriteAnchor::BottomCenter,
                depth_bias: prop_bias,
                uv: e.uv,
                texture: e.texture,
                tint: color,
            });
        }
    }
    for &(at, k) in marks {
        let c = map.tile_center(at);
        out.push(RenderCommand::DrawRect {
            center: c,
            size: Vec2::new(size * k.clamp(0.0, 1.0), size * 0.15),
            rotation: 0.0,
            z: top_of(at) + 0.01,
            depth_bias: ground_bias,
            color: [0.05, 0.03, 0.02, 0.85],
            uv: UvRect::FULL,
            texture: TextureId::WHITE,
        });
    }
}

/// 화면에 보이는 칸 중 `kind` 인 그림만.
///
/// 칠해진 칸만 담은 맵을 훑는다 — 대부분의 칸은 그림이 없으므로 화면 범위로 다시 걸러
/// 먼 곳까지 칠해도 비용이 화면에 비례한다.
fn visible<'a>(
    art: &'a ArtLayer,
    terrain: &'a Terrain,
    map: &'a TileMap,
    camera: &Camera2d,
    kind: ArtKind,
) -> Vec<(TileCoord, &'a Art)> {
    let (view_min, view_max) = camera.visible_bounds();
    let lo = map.world_to_tile(view_min);
    let hi = map.world_to_tile(view_max);
    // 오브젝트는 칸보다 클 수 있다 — 화면 밖 칸에 선 건물의 윗부분이 보일 수 있으므로
    // 범위를 넉넉히 잡는다.
    let pad = match kind {
        ArtKind::Ground => 0,
        ArtKind::Prop => PROP_VIEW_PAD,
    };

    let mut out: Vec<(TileCoord, &Art)> = art
        .iter()
        .filter(|(at, _)| {
            at.x >= lo.x - pad && at.x <= hi.x + pad && at.y >= lo.y - pad && at.y <= hi.y + pad
        })
        .filter_map(|(&at, &id)| {
            let entry = terrain.get(id)?;
            (entry.kind == kind).then_some((at, entry))
        })
        .collect();
    // 상한을 넘으면 화면 가운데에서 가까운 칸을 남긴다 — 칸 순서로 자르면 화면 한쪽 귀퉁이가 통째로 빈다
    // (아이소 화면의 축 정렬 범위는 보이는 칸보다 훨씬 넓다).
    if out.len() > MAX_PER_FRAME {
        let center = map.world_to_tile(camera.center);
        out.select_nth_unstable_by_key(MAX_PER_FRAME, |(at, _)| {
            let (dx, dy) = (i64::from(at.x - center.x), i64::from(at.y - center.y));
            dx * dx + dy * dy
        });
        out.truncate(MAX_PER_FRAME);
        out.sort_unstable_by_key(|(at, _)| *at);
    }
    out
}

/// 오브젝트를 찾을 때 화면 밖으로 더 훑는 칸 수. 건물 높이(몇 m)를 덮을 만큼.
const PROP_VIEW_PAD: i32 = 8;

#[cfg(test)]
mod tests {
    /// 데모의 지형 데이터 — 예전 내장본 자리 (`crate::demo`).
    fn demo_terrain() -> &'static str {
        crate::fixture::text("data/terrain.ron")
    }

    use super::*;
    use nexus_sim::Tile;

    fn camera() -> Camera2d {
        Camera2d {
            center: Vec2::ZERO,
            view_height: 40.0,
            viewport: (800, 600),
            pitch: Camera2d::PITCH_QUARTER,
            yaw: 0.0,
        }
    }

    fn map() -> TileMap {
        TileMap::new(64, 64, 1.0, Vec2::splat(-32.0), Tile::default())
    }

    /// 저장소 루트 — 그림 경로의 기준. 테스트는 크레이트 폴더에서 돌아간다.
    fn root() -> std::path::PathBuf {
        crate::fixture::root()
    }

    /// 파일 형식 한 줄을 바꿔 시험용 데이터를 만든다.
    fn tweaked(from: &str, to: &str) -> Result<TerrainPlan, String> {
        tweaked_in(&root(), from, to)
    }

    /// 그림 파일까지 읽는 시험 — 그림이 있는 폴더(데모)를 준다.
    fn tweaked_in(root: &Path, from: &str, to: &str) -> Result<TerrainPlan, String> {
        parse(&demo_terrain().replacen(from, to, 1), root)
    }

    #[test]
    fn a_missing_tileset_image_drops_only_that_tileset() {
        let plan = tweaked(
            "assets/third_party/zelda-like-armm1998/gfx/overworld.png",
            "assets/no_such_file.png",
        )
        .expect("그림이 없는 타일셋은 오류가 아니다");
        assert!(plan.missing.iter().any(|m| m.contains("overworld")));
        assert!(
            plan.entries.values().all(|p| p.tileset != "overworld"),
            "그 타일셋의 그림만 빠진다"
        );
    }

    #[test]
    fn diamond_ground_and_prop_foot_are_read() {
        let Some(demo) = crate::fixture::demo_assets("diamond_ground_and_prop_foot_are_read")
        else {
            return;
        };
        let plan = tweaked_in(
            &demo,
            r#"1: (name: "풀", tileset: "overworld", px: (80, 144, 16, 16)),"#,
            r#"1: (name: "풀", tileset: "overworld", px: (80, 144, 16, 16), diamond: true),"#,
        )
        .and_then(|_| {
            tweaked_in(
                &demo,
                r#"100: (name: "집", tileset: "overworld", px: (96, 0, 80, 64)),"#,
                r#"100: (name: "집", tileset: "overworld", px: (96, 0, 80, 64), foot: 8),"#,
            )
        })
        .unwrap();
        // 16px/m — 8px 는 0.5m 올린다.
        assert!((plan.entries[&ArtId::new(100)].foot - 0.5).abs() < 1e-6);
        let ground = tweaked_in(
            &demo,
            r#"1: (name: "풀", tileset: "overworld", px: (80, 144, 16, 16)),"#,
            r#"1: (name: "풀", tileset: "overworld", px: (80, 144, 16, 16), diamond: true),"#,
        )
        .unwrap();
        assert!(ground.entries[&ArtId::new(1)].diamond);
    }

    #[test]
    fn shipped_terrain_data_is_valid() {
        let Some(demo) = crate::fixture::demo_assets("shipped_terrain_data_is_valid") else {
            return;
        };
        // 저장소에 들어 있는 조합(데이터 + 그림)이 실제로 읽히는지.
        let plan = parse(demo_terrain(), &demo).expect("내장 지형 데이터가 유효해야 한다");
        assert!(!plan.entries.is_empty(), "그림이 하나도 없다");
        assert!(
            plan.entries.values().any(|p| p.kind == ArtKind::Ground),
            "지면 그림이 없다"
        );
        assert!(
            plan.entries.values().any(|p| p.kind == ArtKind::Prop),
            "정적 오브젝트가 없다"
        );
    }

    #[test]
    fn prop_size_comes_from_the_tileset_scale() {
        // 80×64px 그림을 16px/m 타일셋에서 쓰면 5×4m 다. 손으로 크기를 적지 않는다.
        let ppm = 16.0;
        let plan = Plan {
            name: "집".into(),
            kind: ArtKind::Prop,
            tileset: "t".into(),
            px: (0, 0, 80, 64),
            size: Vec2::new(80.0 / ppm, 64.0 / ppm),
            diamond: false,
            foot: 0.0,
            light: None,
            cliff: None,
            model: None,
        };
        assert_eq!(plan.size, Vec2::new(5.0, 4.0));
    }

    #[test]
    fn a_region_outside_the_picture_is_rejected() {
        let Some(demo) = crate::fixture::demo_assets("a_region_outside_the_picture_is_rejected")
        else {
            return;
        };
        let err = tweaked_in(&demo, "px: (96, 0, 80, 64)", "px: (96, 0, 8000, 64)")
            .err()
            .unwrap_or_default();
        assert!(err.contains("밖"), "{err}");
    }

    #[test]
    fn an_unknown_tileset_is_rejected() {
        let err = tweaked("tileset: \"overworld\"", "tileset: \"없는것\"")
            .err()
            .unwrap_or_default();
        assert!(err.contains("없는 타일셋"), "{err}");
    }

    #[test]
    fn a_field_typo_is_rejected() {
        // 오타가 조용히 기본값으로 넘어가면 고친 것이 적용되지 않은 채 지나간다.
        let err = tweaked("pixels_per_meter:", "pixels_per_metre:")
            .err()
            .unwrap_or_default();
        assert!(!err.is_empty());
    }

    // ── 팔레트 자동 추가 (P4) ───────────────────────────────────────────────

    const OVERWORLD: &str = "assets/third_party/zelda-like-armm1998/gfx/overworld.png";

    fn pick(image: &str, px: (u32, u32, u32, u32), kind: ArtKind) -> Pick {
        Pick {
            image: image.into(),
            px,
            kind,
            pixels_per_meter: 16.0,
        }
    }

    #[test]
    fn a_new_ground_cell_gets_a_free_number_and_keeps_the_comments() {
        let added = find_or_add(
            demo_terrain(),
            &pick(OVERWORLD, (0, 144, 16, 16), ArtKind::Ground),
        )
        .expect("추가");
        assert!(added.created);
        assert!(id_in_layer(ArtKind::Ground, added.id.raw()));
        let before: TerrainFile = ron::from_str(demo_terrain()).unwrap();
        assert!(
            !before.ground.contains_key(&added.id.raw()),
            "쓰던 번호를 덮었다"
        );
        // 사람이 쓴 주석이 남아 있어야 한다 — serde 로 다시 쓰면 사라진다.
        assert!(added.text.contains("// 지형 그림"), "주석이 사라졌다");
        assert!(
            added.text.contains("overworld 0,144"),
            "이름이 만들어지지 않았다"
        );
        // 그림 파일은 그대로라 타일셋이 늘면 안 된다.
        let after: TerrainFile = ron::from_str(&added.text).unwrap();
        assert_eq!(after.tilesets.len(), before.tilesets.len());
    }

    #[test]
    fn picking_an_existing_region_reuses_its_number() {
        // 1번 풀이 (80,144,16,16) 이다 — 같은 조각을 또 고르면 새로 만들지 않는다.
        let added = find_or_add(
            demo_terrain(),
            &pick(OVERWORLD, (80, 144, 16, 16), ArtKind::Ground),
        )
        .unwrap();
        assert!(!added.created);
        assert_eq!(added.id, ArtId::new(1));
        assert_eq!(
            added.text,
            demo_terrain(),
            "이미 있으면 파일을 바꾸지 않는다"
        );
    }

    #[test]
    fn layers_keep_to_their_number_ranges() {
        assert!(id_in_layer(ArtKind::Ground, 93));
        assert!(id_in_layer(ArtKind::Ground, 1000));
        assert!(!id_in_layer(ArtKind::Ground, 120), "100~999 는 오브젝트");
        assert!(id_in_layer(ArtKind::Prop, 120));
        assert!(!id_in_layer(ArtKind::Prop, 5000), "1000~9999 는 지면");
        assert!(id_in_layer(ArtKind::Prop, 10000));
        // 표와 구간이 어긋나면 읽을 때 알린다
        let bad = demo_terrain().replacen(
            "        20: (name: \"풀\"",
            "        5000: (name: \"풀\"",
            1,
        );
        assert_ne!(bad, demo_terrain());
        let moved = bad.replacen("        120: (", "        2000: (", 1);
        let err = parse(&moved, Path::new(".")).err().unwrap_or_default();
        assert!(err.contains("번호 구간 밖"), "{err}");
    }

    #[test]
    fn a_prop_gets_a_number_in_the_prop_range() {
        let added = find_or_add(
            demo_terrain(),
            &pick(OVERWORLD, (0, 0, 32, 32), ArtKind::Prop),
        )
        .unwrap();
        assert!(id_in_layer(ArtKind::Prop, added.id.raw()));
        let after: TerrainFile = ron::from_str(&added.text).unwrap();
        assert!(after.props.contains_key(&added.id.raw()));
    }

    #[test]
    fn a_new_image_creates_its_tileset_once() {
        let first = find_or_add(
            demo_terrain(),
            &pick(
                "assets/third_party/x/gfx/Cave Tiles.png",
                (0, 0, 16, 16),
                ArtKind::Ground,
            ),
        )
        .unwrap();
        let file: TerrainFile = ron::from_str(&first.text).unwrap();
        let (name, set) = file
            .tilesets
            .iter()
            .find(|(_, s)| s.image.ends_with("Cave Tiles.png"))
            .expect("타일셋이 추가되지 않았다");
        assert_eq!(name, "cave_tiles", "이름은 소문자 + 밑줄");
        assert_eq!(set.pixels_per_meter, 16.0);

        // 같은 그림의 다른 칸은 타일셋을 또 만들지 않는다.
        let second = find_or_add(
            &first.text,
            &pick(
                "assets/third_party/x/gfx/Cave Tiles.png",
                (16, 0, 16, 16),
                ArtKind::Ground,
            ),
        )
        .unwrap();
        let file: TerrainFile = ron::from_str(&second.text).unwrap();
        assert_eq!(
            file.tilesets
                .values()
                .filter(|s| s.image.ends_with("Cave Tiles.png"))
                .count(),
            1
        );
        assert_ne!(first.id, second.id);
    }

    #[test]
    fn windows_separators_find_the_same_tileset() {
        // 디렉터리를 훑으면 Windows 에서는 `\` 가 섞일 수 있다 — 같은 파일로 봐야 한다.
        let added = find_or_add(
            demo_terrain(),
            &pick(
                &OVERWORLD.replace('/', "\\"),
                (80, 144, 16, 16),
                ArtKind::Ground,
            ),
        )
        .unwrap();
        assert!(!added.created);
    }

    #[test]
    fn a_missing_block_is_created() {
        // `props` 는 생략할 수 있다 — 없는 파일에도 오브젝트를 추가할 수 있어야 한다.
        let start = demo_terrain().find("    props: {").unwrap();
        let end = start + demo_terrain()[start..].find("    },\n").unwrap() + "    },\n".len();
        let without = format!("{}{}", &demo_terrain()[..start], &demo_terrain()[end..]);
        let added =
            find_or_add(&without, &pick(OVERWORLD, (96, 0, 80, 64), ArtKind::Prop)).unwrap();
        let file: TerrainFile = ron::from_str(&added.text).unwrap();
        assert_eq!(file.props.len(), 1);
    }

    #[test]
    fn an_unrecognised_layout_is_an_error_not_a_guess() {
        // 블록 닫는 줄의 들여쓰기가 달라지면 끝을 알아볼 수 없다 — 추측해서 고치지 않는다.
        let reindented = demo_terrain().replace("    },\n", "},\n");
        assert!(
            ron::from_str::<TerrainFile>(&reindented).is_ok(),
            "시험 전제: 파일 자체는 여전히 읽혀야 한다"
        );
        assert!(
            find_or_add(
                &reindented,
                &pick(OVERWORLD, (0, 0, 16, 16), ArtKind::Ground)
            )
            .is_err()
        );
    }

    #[test]
    fn zero_sized_picks_are_refused() {
        assert!(
            find_or_add(
                demo_terrain(),
                &pick(OVERWORLD, (0, 0, 0, 16), ArtKind::Ground)
            )
            .is_err()
        );
    }

    #[test]
    fn uv_maps_pixels_to_the_unit_square() {
        let uv = uv_of((16, 32, 16, 16), 64, 64);
        assert_eq!(uv.min, Vec2::new(0.25, 0.5));
        assert_eq!(uv.max, Vec2::new(0.5, 0.75));
    }

    #[test]
    fn unpainted_tiles_draw_nothing() {
        let mut out = Vec::new();
        build_ground(
            &ArtLayer::new(),
            &map(),
            &Terrain::default(),
            &camera(),
            0.0,
            false,
            None,
            &mut out,
        );
        assert!(out.is_empty());
    }

    #[test]
    fn ground_and_props_go_to_different_commands() {
        // 같은 층에 섞이면 건물이 지면에 눕는다.
        let terrain = Terrain {
            entries: BTreeMap::from([
                (
                    ArtId::new(1),
                    Art {
                        name: "풀".into(),
                        kind: ArtKind::Ground,
                        texture: TextureId::WHITE,
                        uv: UvRect::FULL,
                        size: Vec2::ONE,
                        diamond: false,
                        foot: 0.0,
                        light: None,
                        cliff: None,
                        model: None,
                    },
                ),
                (
                    ArtId::new(2),
                    Art {
                        name: "집".into(),
                        kind: ArtKind::Prop,
                        texture: TextureId::WHITE,
                        uv: UvRect::FULL,
                        size: Vec2::new(5.0, 4.0),
                        diamond: false,
                        foot: 0.0,
                        light: None,
                        cliff: None,
                        model: None,
                    },
                ),
            ]),
            uploaded: BTreeMap::new(),
            missing: Vec::new(),
            cliffs: BTreeMap::new(),
        };
        let layer = ArtLayer::from([
            (TileCoord::new(32, 32), ArtId::new(1)),
            (TileCoord::new(33, 32), ArtId::new(2)),
        ]);

        let mut ground = Vec::new();
        build_ground(
            &layer,
            &map(),
            &terrain,
            &camera(),
            0.0,
            false,
            None,
            &mut ground,
        );
        let mut props = Vec::new();
        build_props(
            &layer,
            &map(),
            &terrain,
            &camera(),
            0.0,
            false,
            None,
            &mut props,
        );

        assert!(matches!(
            ground.as_slice(),
            [RenderCommand::DrawRect { .. }]
        ));
        assert!(matches!(
            props.as_slice(),
            [RenderCommand::DrawSprite { size, .. }] if *size == Vec2::new(5.0, 4.0)
        ));
    }

    #[test]
    fn a_prop_light_is_emitted_at_its_picture_spot() {
        let light = PropLight {
            offset: Vec2::new(0.25, 1.5),
            color: [1.0, 0.8, 0.5],
            radius: 4.0,
            intensity: 1.2,
        };
        let terrain = Terrain {
            entries: BTreeMap::from([(
                ArtId::new(2),
                Art {
                    name: "가로등".into(),
                    kind: ArtKind::Prop,
                    texture: TextureId::WHITE,
                    uv: UvRect::FULL,
                    size: Vec2::new(1.0, 2.5),
                    diamond: false,
                    foot: 0.0,
                    light: Some(light),
                    cliff: None,
                    model: None,
                },
            )]),
            uploaded: BTreeMap::new(),
            missing: Vec::new(),
            cliffs: BTreeMap::new(),
        };
        let layer = ArtLayer::from([(TileCoord::new(32, 32), ArtId::new(2))]);
        let mut out = Vec::new();
        let cam = camera();
        build_props(&layer, &map(), &terrain, &cam, 0.0, false, None, &mut out);
        let [
            RenderCommand::AddLight(l),
            RenderCommand::DrawSprite { pos, .. },
        ] = out.as_slice()
        else {
            panic!("광원 + 그림 둘이어야 한다: {out:?}");
        };
        let (right, up, _) = cam.basis();
        assert!((l.pos - (*pos + right * 0.25 + up * 1.5)).length() < 1e-5);
        assert_eq!(l.radius, 4.0);
    }

    /// 4×1 칸 — 0번 칸 레벨 0, 1번 경사로(레벨 0, +X 로 오름), 2·3번 레벨 1.
    fn hill() -> TileMap {
        let mut m = TileMap::new(4, 1, 1.0, Vec2::ZERO, Tile::default());
        m.set(
            TileCoord::new(1, 0),
            Tile {
                ramp: true,
                ..Tile::default()
            },
        );
        for x in 2..4 {
            m.set(
                TileCoord::new(x, 0),
                Tile {
                    level: 1,
                    ..Tile::default()
                },
            );
        }
        m
    }

    #[test]
    fn ground_height_follows_levels_and_climbs_ramps() {
        let m = hill();
        assert_eq!(height_at(&m, Vec2::new(0.5, 0.5)), 0.0);
        assert!((height_at(&m, Vec2::new(2.5, 0.5)) - LEVEL_HEIGHT).abs() < 1e-6);
        // 경사로 가운데는 반 레벨, 높은 쪽 끝으로 갈수록 오른다.
        assert!((height_at(&m, Vec2::new(1.5, 0.5)) - LEVEL_HEIGHT * 0.5).abs() < 1e-5);
        assert!(height_at(&m, Vec2::new(1.9, 0.5)) > height_at(&m, Vec2::new(1.1, 0.5)));
    }

    #[test]
    fn picking_on_iso_finds_the_raised_tile_under_the_pointer() {
        let m = hill();
        let cam = Camera2d {
            center: Vec2::new(2.0, 0.5),
            view_height: 10.0,
            viewport: (800, 600),
            pitch: Camera2d::PITCH_ISO,
            yaw: Camera2d::YAW_ISO,
        };
        // 언덕 위 칸 (2.5, 0.5) 의 윗면이 그려지는 화면 자리를 클릭하면 그 칸이 나와야 한다.
        let top = Vec3::new(2.5, 0.5, LEVEL_HEIGHT);
        let clip = cam.view_proj() * top.extend(1.0);
        let screen = Vec2::new(
            (clip.x * 0.5 + 0.5) * cam.viewport.0 as f32,
            (0.5 - clip.y * 0.5) * cam.viewport.1 as f32,
        );
        let flat = cam.screen_to_world(screen);
        assert!(
            (flat - Vec2::new(2.5, 0.5)).length() > 0.5,
            "평지로 집으면 다른 곳이 나온다"
        );
        let picked = super::pick(&cam, &m, screen);
        assert!(
            (picked - Vec2::new(2.5, 0.5)).length() < 0.05,
            "높이를 따라 집기: {picked:?}"
        );
    }

    #[test]
    fn offscreen_art_is_skipped() {
        let terrain = Terrain {
            entries: BTreeMap::from([(
                ArtId::new(1),
                Art {
                    name: "풀".into(),
                    kind: ArtKind::Ground,
                    texture: TextureId::WHITE,
                    uv: UvRect::FULL,
                    size: Vec2::ONE,
                    diamond: false,
                    foot: 0.0,
                    light: None,
                    cliff: None,
                    model: None,
                },
            )]),
            uploaded: BTreeMap::new(),
            missing: Vec::new(),
            cliffs: BTreeMap::new(),
        };
        let layer = ArtLayer::from([(TileCoord::new(0, 0), ArtId::new(1))]);
        let mut out = Vec::new();
        build_ground(
            &layer,
            &map(),
            &terrain,
            &camera(),
            0.0,
            false,
            None,
            &mut out,
        );
        assert!(
            out.is_empty(),
            "화면 밖 칸까지 그리면 비용이 맵 크기에 비례한다"
        );
    }
}
