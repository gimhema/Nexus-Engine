//! HyperTrigger 공용 월드맵 크레이트 (`nexus-world`).
//!
//! 맵 형식, 결정적 읽기/쓰기, 검사, 월드 카탈로그, 높이 격자 지형 메쉬 및 높이 조회를
//! 제공한다. 게임(`hyper_trigger`)과 편집 도구(`apps/world-designer`)가 함께 쓴다.
//!
//! **이 크레이트는 파일 시스템·GPU·창(wgpu·egui·winit)을 전혀 알지 못한다.**
//! 모든 입출력은 문자열과 바이트 슬라이스로 받는다.

#![forbid(unsafe_code)]

pub mod catalog;
pub mod check;
pub mod terrain;
pub mod types;

use std::collections::BTreeSet;

use nexus_core::Vec3;
use serde::{Deserialize, Serialize};

pub use catalog::{
    CATALOG_VERSION, EnemyDef, EventArgDef, EventDef, PlayerMetrics, WorldCatalog, WorldLimits,
};
pub use check::{CheckContext, CheckIssue, PerfBudget, PerfEstimate, Severity, estimate_perf};
pub use terrain::{CHUNK_METERS, ChunkCoord, MAX_LOD, TerrainData, TerrainMesh, srgb_to_linear};
pub use types::{
    BlockSpec, EditorCameraBookmark, EditorMeta, EncounterEnemy, EncounterSpec, Environment,
    ExitSpec, ExtraFields, FogSpec, InteractableSpec, LightSpec, Look, MapKind, PropSpec,
    RegionSpec, SpawnSpec, StyleSpec, SunSpec, TerrainLayer, TerrainSpec, WorldManifest,
    WorldMapEntry,
};

/// 맵 파일 형식 버전.
pub const FORMAT_VERSION: u32 = 1;

/// 직렬화된 맵 파일 묶음 (`map.json` + 선택적 `height.png` · `layers.png`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapParts {
    /// `map.json` 본문 (UTF-8, 들여쓰기 2칸, `\n`).
    pub json: String,
    /// 지형이 있으면 16비트 회색조 `height.png` 바이트.
    pub height_png: Option<Vec<u8>>,
    /// 지형이 있으면 8비트 RGBA `layers.png` 바이트.
    pub layers_png: Option<Vec<u8>>,
}

impl MapParts {
    /// 전체 바이트 크기 (예산 검사용).
    #[must_use]
    pub fn total_bytes(&self) -> usize {
        self.json.len()
            + self.height_png.as_ref().map_or(0, Vec::len)
            + self.layers_png.as_ref().map_or(0, Vec::len)
    }
}

/// HyperTrigger 월드맵 한 장.
///
/// JSON 직렬화 시 `terrain_data` 는 건너뛰고 별도 PNG(`height.png` · `layers.png`)로 저장한다.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Map {
    pub version: u32,
    pub name: String,
    pub kind: MapKind,
    /// 맵 전체 크기 `[가로 x, 세로 y]` (m). 원점이 중심.
    pub size: [f32; 2],
    pub environment: Environment,
    /// 없으면 블록만으로 된 맵(로비 등). 있으면 `height.png`·`layers.png` 를 동반.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terrain: Option<TerrainSpec>,
    #[serde(default)]
    pub blocks: Vec<BlockSpec>,
    #[serde(default)]
    pub props: Vec<PropSpec>,
    #[serde(default)]
    pub lights: Vec<LightSpec>,
    #[serde(default)]
    pub spawns: Vec<SpawnSpec>,
    #[serde(default)]
    pub encounters: Vec<EncounterSpec>,
    #[serde(default)]
    pub exits: Vec<ExitSpec>,
    #[serde(default)]
    pub interactables: Vec<InteractableSpec>,
    #[serde(default)]
    pub regions: Vec<RegionSpec>,
    /// 엔진이 먼저 추가한 모르는 필드를 보존한다.
    #[serde(flatten)]
    pub extra: ExtraFields,
    /// 지형 높이·재질 메모리 표현 (`map.json` 에는 직렬화하지 않음).
    #[serde(skip)]
    pub terrain_data: Option<TerrainData>,
}

impl Default for Map {
    fn default() -> Self {
        Self::new_lobby("새 대기실")
    }
}

impl Map {
    /// 블록 기반 대기실(로비) 기본 맵을 만든다.
    #[must_use]
    pub fn new_lobby(name: impl Into<String>) -> Self {
        Self {
            version: FORMAT_VERSION,
            name: name.into(),
            kind: MapKind::Lobby,
            size: [60.0, 60.0],
            environment: Environment::default(),
            terrain: None,
            blocks: vec![BlockSpec {
                id: String::from("floor_main"),
                center: [0.0, 0.0, -0.5],
                size: [30.0, 30.0, 1.0],
                color: [0.34, 0.37, 0.42],
                extra: ExtraFields::new(),
            }],
            props: Vec::new(),
            lights: Vec::new(),
            spawns: vec![SpawnSpec {
                id: String::from("spawn_main"),
                pos: [0.0, 0.0, 0.0],
                yaw_deg: 0.0,
                extra: ExtraFields::new(),
            }],
            encounters: Vec::new(),
            exits: Vec::new(),
            interactables: Vec::new(),
            regions: Vec::new(),
            extra: ExtraFields::new(),
            terrain_data: None,
        }
    }

    /// 높이 격자 지형이 있는 야외 구역 기본 맵을 만든다.
    #[must_use]
    pub fn new_zone(name: impl Into<String>, size: [f32; 2], spec: TerrainSpec) -> Self {
        let terrain_data = TerrainData::flat(size, &spec, 0.0);
        Self {
            version: FORMAT_VERSION,
            name: name.into(),
            kind: MapKind::Zone,
            size,
            environment: Environment::default(),
            terrain: Some(spec),
            blocks: Vec::new(),
            props: Vec::new(),
            lights: Vec::new(),
            spawns: vec![SpawnSpec {
                id: String::from("spawn_main"),
                pos: [0.0, 0.0, 0.0],
                yaw_deg: 0.0,
                extra: ExtraFields::new(),
            }],
            encounters: Vec::new(),
            exits: Vec::new(),
            interactables: Vec::new(),
            regions: Vec::new(),
            extra: ExtraFields::new(),
            terrain_data: Some(terrain_data),
        }
    }

    /// 바이트 조각(`map.json` + 선택적 `height.png` · `layers.png`)에서 맵을 읽는다.
    ///
    /// # Errors
    /// JSON 문법, 버전, 지형 PNG 형식·크기가 틀리면 한국어 이유를 돌려준다.
    pub fn from_parts(
        json: &str,
        height_png: Option<&[u8]>,
        layers_png: Option<&[u8]>,
    ) -> Result<Self, String> {
        let mut map: Self =
            serde_json::from_str(json).map_err(|e| format!("map.json 을 읽지 못함 — {e}"))?;
        if map.version == 0 || map.version > FORMAT_VERSION {
            return Err(format!(
                "map.json 버전 {} 은 지원하지 않습니다 (지원: 1..={FORMAT_VERSION})",
                map.version
            ));
        }
        if map.size[0] <= 0.0
            || map.size[1] <= 0.0
            || !map.size[0].is_finite()
            || !map.size[1].is_finite()
        {
            return Err(format!(
                "맵 크기({:?})가 0 이하이거나 숫자가 아닙니다",
                map.size
            ));
        }
        if let Some(ref tspec) = map.terrain {
            if tspec.cell <= 0.0 || !tspec.cell.is_finite() {
                return Err(format!(
                    "지형 격자 간격({})이 올바르지 않습니다",
                    tspec.cell
                ));
            }
            if tspec.max_height <= tspec.min_height {
                return Err(format!(
                    "지형 최대 높이({})가 최소 높이({})보다 커야 합니다",
                    tspec.max_height, tspec.min_height
                ));
            }
            let h_bytes = height_png.ok_or_else(|| {
                String::from("지형(terrain)이 설정되어 있지만 height.png 파일이 없습니다")
            })?;
            let data = TerrainData::from_pngs(map.size, tspec, h_bytes, layers_png)?;
            map.terrain_data = Some(data);
        }
        Ok(map)
    }

    /// 결정적 바이트 조각(`map.json` + `height.png` · `layers.png`)으로 쓴다.
    ///
    /// 같은 내용이면 항상 완전히 같은 바이트를 돌려준다.
    ///
    /// # Errors
    /// 직렬화 또는 PNG 인코딩 실패 시 한국어 이유.
    pub fn to_parts(&self) -> Result<MapParts, String> {
        let mut snapshot = self.clone();
        // 구멍 목록을 지형 데이터와 동기화하고 정렬해 결정성 보장
        if let (Some(tspec), Some(tdata)) = (&mut snapshot.terrain, &snapshot.terrain_data) {
            tspec.holes = tdata.holes.iter().copied().collect();
            tspec.holes.sort_unstable();
            tspec.holes.dedup();
        }
        let mut json = serde_json::to_string_pretty(&snapshot)
            .map_err(|e| format!("map.json 직렬화 실패 — {e}"))?;
        json.push('\n');

        let (height_png, layers_png) = match (&snapshot.terrain, &snapshot.terrain_data) {
            (Some(_), Some(tdata)) => (
                Some(tdata.encode_height_png()?),
                Some(tdata.encode_layers_png()?),
            ),
            (Some(tspec), None) => {
                let fallback = TerrainData::flat(snapshot.size, tspec, 0.0);
                (
                    Some(fallback.encode_height_png()?),
                    Some(fallback.encode_layers_png()?),
                )
            }
            (None, _) => (None, None),
        };

        Ok(MapParts {
            json,
            height_png,
            layers_png,
        })
    }

    /// 비어 있는 배치물 `id` 를 맵 안에서 유일한 이름으로 채운다 (저장 전 도구에서 호출).
    pub fn ensure_ids(&mut self) {
        let mut used: BTreeSet<String> = BTreeSet::new();
        for id in self.all_ids() {
            if !id.is_empty() {
                used.insert(id.to_owned());
            }
        }
        let mut next = |prefix: &str| -> String {
            let mut n = 1u32;
            loop {
                let cand = format!("{prefix}_{n}");
                if used.insert(cand.clone()) {
                    return cand;
                }
                n += 1;
            }
        };
        for b in &mut self.blocks {
            if b.id.is_empty() {
                b.id = next("block");
            }
        }
        for p in &mut self.props {
            if p.id.is_empty() {
                p.id = next("prop");
            }
        }
        for l in &mut self.lights {
            if l.id.is_empty() {
                l.id = next("light");
            }
        }
        for s in &mut self.spawns {
            if s.id.is_empty() {
                s.id = next("spawn");
            }
        }
        for e in &mut self.encounters {
            if e.id.is_empty() {
                e.id = next("encounter");
            }
        }
        for x in &mut self.exits {
            if x.id.is_empty() {
                x.id = next("exit");
            }
        }
        for i in &mut self.interactables {
            if i.id.is_empty() {
                i.id = next("interact");
            }
        }
        for r in &mut self.regions {
            if r.id.is_empty() {
                r.id = next("region");
            }
        }
    }

    /// 맵 안의 모든 `id` 를 순회한다.
    pub fn all_ids(&self) -> Vec<&str> {
        let mut out = Vec::with_capacity(
            self.blocks.len()
                + self.props.len()
                + self.lights.len()
                + self.spawns.len()
                + self.encounters.len()
                + self.exits.len()
                + self.interactables.len()
                + self.regions.len(),
        );
        out.extend(self.blocks.iter().map(|v| v.id.as_str()));
        out.extend(self.props.iter().map(|v| v.id.as_str()));
        out.extend(self.lights.iter().map(|v| v.id.as_str()));
        out.extend(self.spawns.iter().map(|v| v.id.as_str()));
        out.extend(self.encounters.iter().map(|v| v.id.as_str()));
        out.extend(self.exits.iter().map(|v| v.id.as_str()));
        out.extend(self.interactables.iter().map(|v| v.id.as_str()));
        out.extend(self.regions.iter().map(|v| v.id.as_str()));
        out
    }

    /// 새 배치물에 쓸 맵 안 고유 `id` 를 생성한다.
    #[must_use]
    pub fn fresh_id(&self, prefix: &str) -> String {
        let used: BTreeSet<&str> = self.all_ids().into_iter().collect();
        let mut n = 1u32;
        loop {
            let cand = format!("{prefix}_{n}");
            if !used.contains(cand.as_str()) {
                return cand;
            }
            n += 1;
        }
    }

    /// 맵 검사를 실행한다 (오류 · 경고 · 성능).
    #[must_use]
    pub fn check(&self, catalog: &WorldCatalog, ctx: &CheckContext) -> Vec<CheckIssue> {
        check::check_map(self, catalog, ctx)
    }

    /// 지형 조각 메쉬를 만든다. 지형이 없으면 빈 메쉬.
    #[must_use]
    pub fn terrain_chunk(&self, coord: ChunkCoord, lod: u8) -> TerrainMesh {
        match (&self.terrain, &self.terrain_data) {
            (Some(spec), Some(data)) => data.chunk_mesh(coord, lod, spec),
            _ => TerrainMesh::default(),
        }
    }

    /// 지형 높이 조회 — 지형이 없거나 범위 밖·구멍 칸이면 `None`.
    #[must_use]
    pub fn height_at(&self, x: f32, y: f32) -> Option<f32> {
        self.terrain_data.as_ref()?.height_at(x, y)
    }

    /// 지형 면 법선 조회 — 지형이 없거나 범위 밖·구멍 칸이면 `None`.
    #[must_use]
    pub fn normal_at(&self, x: f32, y: f32) -> Option<Vec3> {
        self.terrain_data.as_ref()?.normal_at(x, y)
    }

    /// 지형 광선 교차 `(거리 t, 교점, 법선)`.
    #[must_use]
    pub fn raycast_terrain(
        &self,
        origin: Vec3,
        dir: Vec3,
        max_dist: f32,
    ) -> Option<(f32, Vec3, Vec3)> {
        self.terrain_data.as_ref()?.raycast(origin, dir, max_dist)
    }

    /// 구멍 칸을 켜거나 끈다 (`terrain` 과 `terrain_data` 를 함께 갱신).
    pub fn set_hole(&mut self, cx: u32, cy: u32, hole: bool) {
        if let Some(tdata) = &mut self.terrain_data {
            if hole {
                tdata.holes.insert([cx, cy]);
            } else {
                tdata.holes.remove(&[cx, cy]);
            }
            if let Some(tspec) = &mut self.terrain {
                tspec.holes = tdata.holes.iter().copied().collect();
            }
        }
    }

    /// `(x, y)` 에서 `max_z` 이하의 가장 높은 바닥(지형 또는 블록 윗면) 높이.
    #[must_use]
    pub fn support_height_below(&self, x: f32, y: f32, max_z: f32) -> Option<f32> {
        let mut best: Option<f32> = None;
        if let Some(tz) = self.height_at(x, y)
            && tz <= max_z
        {
            best = Some(tz);
        }
        for b in &self.blocks {
            let (bmin, bmax) = b.bounds();
            if x >= bmin[0] && x <= bmax[0] && y >= bmin[1] && y <= bmax[1] && bmax[2] <= max_z {
                best = Some(best.map_or(bmax[2], |cur| cur.max(bmax[2])));
            }
        }
        best
    }
}

/// 모델 이름 유효성 검사 (`spec.rs::model_name_ok` 와 동일 — 소문자·숫자·`_`·`-`, 64자 이하).
#[must_use]
pub fn model_name_ok(name: &str) -> bool {
    name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

/// 소품 모델 목록 필터 (`hyper_trigger/src/models.rs::prop_catalog` 와 동일한 규칙).
///
/// 총·봇·손·탄·바닥 타일 등 소품이 아닌 모델을 걸러낸다.
#[must_use]
pub fn is_prop_model_name(name: &str) -> bool {
    const NOT_PROPS: [&str; 10] = [
        "fps_",
        "grapple_",
        "projectile_",
        "bot_",
        "weapon_",
        "starter_",
        "tile_",
        "case",
        "alliance_",
        "hero_",
    ];
    !name.is_empty()
        && model_name_ok(name)
        && !NOT_PROPS.iter().any(|p| name.starts_with(p))
        && !name.ends_with("_ground")
        && !name.ends_with("_path")
}

/// 맵 ID / 폴더 이름 유효성 검사 (소문자·숫자·`_`·`-`, 비어 있지 않음).
#[must_use]
pub fn map_id_ok(id: &str) -> bool {
    !id.is_empty() && model_name_ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn map_round_trip_is_byte_identical_and_preserves_unknown_fields() {
        let mut map = Map::new_zone("황무지", [128.0, 128.0], TerrainSpec::default());
        let tdata = TerrainData::hilly(map.size, map.terrain.as_ref().unwrap(), 42, 2.0, 18.0);
        map.terrain_data = Some(tdata);
        map.set_hole(3, 4, true);
        map.extra
            .insert(String::from("engine_future_flag"), serde_json::json!(true));
        map.environment
            .extra
            .insert(String::from("weather"), serde_json::json!("sandstorm"));
        map.blocks.push(BlockSpec {
            id: String::from("b1"),
            center: [10.0, -5.0, 1.0],
            size: [4.0, 4.0, 2.0],
            color: [0.5, 0.5, 0.5],
            extra: {
                let mut m = ExtraFields::new();
                m.insert(String::from("material"), serde_json::json!("steel"));
                m
            },
        });

        let parts1 = map.to_parts().expect("to_parts 1");
        assert!(!parts1.json.contains('\r'), "LF 줄바꿈만 사용");
        assert!(parts1.json.ends_with('\n'));
        assert!(parts1.height_png.is_some());
        assert!(parts1.layers_png.is_some());

        let loaded = Map::from_parts(
            &parts1.json,
            parts1.height_png.as_deref(),
            parts1.layers_png.as_deref(),
        )
        .expect("from_parts");
        assert_eq!(loaded, map);
        assert_eq!(
            loaded.extra.get("engine_future_flag"),
            Some(&serde_json::json!(true))
        );
        assert_eq!(
            loaded.environment.extra.get("weather"),
            Some(&serde_json::json!("sandstorm"))
        );
        assert_eq!(
            loaded.blocks[0].extra.get("material"),
            Some(&serde_json::json!("steel"))
        );

        let parts2 = loaded.to_parts().expect("to_parts 2");
        assert_eq!(parts1.json, parts2.json, "JSON 바이트 완전 일치");
        assert_eq!(
            parts1.height_png, parts2.height_png,
            "height.png 바이트 완전 일치"
        );
        assert_eq!(
            parts1.layers_png, parts2.layers_png,
            "layers.png 바이트 완전 일치"
        );
    }

    #[test]
    fn bad_map_files_are_refused_in_korean() {
        let err = Map::from_parts("{broken", None, None).unwrap_err();
        assert!(err.contains("읽지 못함"), "{err}");

        let bad_ver = serde_json::json!({
            "version": 99,
            "name": "미래",
            "kind": "Lobby",
            "size": [60.0, 60.0],
            "environment": Environment::default()
        });
        let err = Map::from_parts(&bad_ver.to_string(), None, None).unwrap_err();
        assert!(err.contains("버전"), "{err}");

        let missing_png = serde_json::json!({
            "version": 1,
            "name": "지형",
            "kind": "Zone",
            "size": [64.0, 64.0],
            "environment": Environment::default(),
            "terrain": TerrainSpec::default()
        });
        let err = Map::from_parts(&missing_png.to_string(), None, None).unwrap_err();
        assert!(err.contains("height.png"), "{err}");
    }

    #[test]
    fn game_json_blocks_props_lights_environment_round_trip_identically() {
        // projects/sample/game.json 을 읽기만 해서 시험 (요구사항 11장)
        let raw = include_str!("../../../projects/sample/game.json");
        let root: serde_json::Value = serde_json::from_str(raw).expect("sample game.json");

        let env: Environment =
            serde_json::from_value(root["environment"].clone()).expect("environment");
        let blocks: Vec<BlockSpec> =
            serde_json::from_value(root["blocks"].clone()).expect("blocks");
        let props: Vec<PropSpec> = serde_json::from_value(root["props"].clone()).expect("props");
        let lights: Vec<LightSpec> =
            serde_json::from_value(root["lights"].clone()).expect("lights");

        assert!(!blocks.is_empty());
        // 다시 JSON 문자열로 써서 읽어도 같은 값·같은 바이트
        let env_json = serde_json::to_string_pretty(&env).unwrap();
        let blocks_json = serde_json::to_string_pretty(&blocks).unwrap();
        let props_json = serde_json::to_string_pretty(&props).unwrap();
        let lights_json = serde_json::to_string_pretty(&lights).unwrap();

        let env2: Environment = serde_json::from_str(&env_json).unwrap();
        let blocks2: Vec<BlockSpec> = serde_json::from_str(&blocks_json).unwrap();
        let props2: Vec<PropSpec> = serde_json::from_str(&props_json).unwrap();
        let lights2: Vec<LightSpec> = serde_json::from_str(&lights_json).unwrap();

        assert_eq!(env2, env, "Environment 왕복 일치");
        assert_eq!(blocks2, blocks, "BlockSpec 왕복 일치");
        assert_eq!(props2, props, "PropSpec 왕복 일치");
        assert_eq!(lights2, lights, "LightSpec 왕복 일치");
        assert_eq!(env.sky_color, [0.52, 0.68, 0.86]);
        assert_eq!(blocks[0].center, [0.0, 0.0, -0.5]);
        assert_eq!(blocks[0].size, [40.0, 40.0, 1.0]);
        // 빈 id 는 직렬화에서 생략되어 game.json 형식 그대로 유지
        assert!(!blocks_json.contains("\"id\""));
    }

    #[test]
    fn terrain_axes_height_at_matches_lod0_mesh_surface_and_holes_return_none() {
        let spec = TerrainSpec {
            cell: 2.0,
            min_height: -10.0,
            max_height: 30.0,
            ..TerrainSpec::default()
        };
        let mut map = Map::new_zone("테스트", [64.0, 64.0], spec.clone());
        let tdata = TerrainData::hilly(map.size, &spec, 1234, 4.0, 15.0);
        map.terrain_data = Some(tdata);

        // 축 규약 검증: PNG 열(gx) 증가 = +X, PNG 행(gy) 증가 = -Y
        let td = map.terrain_data.as_ref().unwrap();
        let (x0, y0) = td.vertex_xy(0, 0);
        let (x1, y1) = td.vertex_xy(1, 0);
        let (x2, y2) = td.vertex_xy(0, 1);
        assert!((x0 - (-32.0)).abs() < 1e-5 && (y0 - 32.0).abs() < 1e-5);
        assert!((x1 - (-30.0)).abs() < 1e-5 && (y1 - 32.0).abs() < 1e-5);
        assert!((x2 - (-32.0)).abs() < 1e-5 && (y2 - 30.0).abs() < 1e-5);

        // LOD 0 메쉬의 모든 삼각형 무게중심에서 height_at 이 정확히 면 높이와 일치하는지 검증
        let mesh = map.terrain_chunk(ChunkCoord { x: 0, y: 0 }, 0);
        assert!(!mesh.indices.is_empty());
        let top_tri_count = (td.cols - 1) as usize * (td.rows - 1) as usize * 2;
        for tri in mesh.indices[..top_tri_count * 3].chunks_exact(3) {
            let a = Vec3::from(mesh.vertices[tri[0] as usize].pos);
            let b = Vec3::from(mesh.vertices[tri[1] as usize].pos);
            let c = Vec3::from(mesh.vertices[tri[2] as usize].pos);
            let centroid = (a + b + c) / 3.0;
            let queried = map.height_at(centroid.x, centroid.y).expect("표면 높이");
            assert!(
                (queried - centroid.z).abs() < 1e-4,
                "면 높이 불일치 at ({}, {}): mesh={} vs height_at={}",
                centroid.x,
                centroid.y,
                centroid.z,
                queried
            );
            // 광선 교차도 같은 높이에서 맞아야 한다
            let (_, hit, _) = map
                .raycast_terrain(Vec3::new(centroid.x, centroid.y, 100.0), Vec3::NEG_Z, 200.0)
                .expect("위에서 쏜 광선 교차");
            assert!((hit.z - centroid.z).abs() < 1e-3);
        }

        // 구멍 셀은 None
        map.terrain_data.as_mut().unwrap().holes.insert([5, 5]);
        let td = map.terrain_data.as_ref().unwrap();
        let (hx0, hy0) = td.vertex_xy(5, 5);
        let (hx1, hy1) = td.vertex_xy(6, 6);
        assert!(
            map.height_at((hx0 + hx1) * 0.5, (hy0 + hy1) * 0.5)
                .is_none()
        );
        assert!(
            map.normal_at((hx0 + hx1) * 0.5, (hy0 + hy1) * 0.5)
                .is_none()
        );
    }

    #[test]
    fn terrain_chunks_have_skirts_and_cover_all_lods_without_seams() {
        let spec = TerrainSpec::default();
        let mut map = Map::new_zone("큰 구역", [128.0, 128.0], spec.clone());
        map.terrain_data = Some(TerrainData::hilly(map.size, &spec, 77, 0.0, 20.0));
        let td = map.terrain_data.as_ref().unwrap();
        assert_eq!(td.chunk_counts(), (2, 2));

        // 인접한 두 조각(LOD 0 과 LOD 2)의 공유 경계에서 치마가 아래로 내려가 틈을 막는지 검증
        let c0 = map.terrain_chunk(ChunkCoord { x: 0, y: 0 }, 0);
        let c1 = map.terrain_chunk(ChunkCoord { x: 1, y: 0 }, 2);
        assert!(
            c0.indices.len() > c1.indices.len(),
            "LOD 2 는 LOD 0 보다 가볍다"
        );

        // 경계 x = 0.0 에 양쪽 모두 치마 정점(원래 높이보다 낮은 정점)이 존재해야 한다
        let has_skirt_at_x0 = |mesh: &TerrainMesh| {
            let mut min_z = f32::INFINITY;
            let mut max_z = f32::NEG_INFINITY;
            for v in &mesh.vertices {
                if v.pos[0].abs() < 1e-3 {
                    min_z = min_z.min(v.pos[2]);
                    max_z = max_z.max(v.pos[2]);
                }
            }
            max_z - min_z >= 3.5
        };
        assert!(has_skirt_at_x0(&c0), "LOD 0 경계 치마");
        assert!(has_skirt_at_x0(&c1), "LOD 2 경계 치마");
    }

    #[test]
    fn every_section_8_check_item_is_detected() {
        let catalog = WorldCatalog::draft();

        // 1) 스폰 없음 (오류)
        let mut m = Map::new_lobby("검사");
        m.spawns.clear();
        let issues = m.check(&catalog, &CheckContext::default());
        assert!(
            issues
                .iter()
                .any(|i| i.severity == Severity::Error && i.message.contains("스폰"))
        );

        // 2) 없는 맵·스폰을 가리키는 출구 (오류)
        let mut m = Map::new_lobby("출구");
        m.exits.push(ExitSpec {
            id: String::from("ex_bad_map"),
            pos: [5.0, 0.0, 1.0],
            size: [2.0, 2.0, 2.0],
            map: String::from("ghost_map"),
            spawn: String::from("a"),
            extra: ExtraFields::new(),
        });
        m.exits.push(ExitSpec {
            id: String::from("ex_bad_spawn"),
            pos: [10.0, 0.0, 1.0],
            size: [2.0, 2.0, 2.0],
            map: String::from("outpost"),
            spawn: String::from("missing_spawn"),
            extra: ExtraFields::new(),
        });
        let mut ctx = CheckContext::default();
        ctx.map_spawns.insert(
            String::from("outpost"),
            BTreeSet::from([String::from("gate")]),
        );
        let issues = m.check(&catalog, &ctx);
        assert!(
            issues
                .iter()
                .any(|i| i.target_id.as_deref() == Some("ex_bad_map"))
        );
        assert!(
            issues
                .iter()
                .any(|i| i.target_id.as_deref() == Some("ex_bad_spawn"))
        );

        // 3) 중복 id (오류)
        let mut m = Map::new_lobby("중복");
        m.lights.push(LightSpec {
            id: String::from("floor_main"),
            pos: [0.0, 0.0, 2.0],
            color: [1.0, 1.0, 1.0],
            radius: 5.0,
            intensity: 1.0,
            extra: ExtraFields::new(),
        });
        let issues = m.check(&catalog, &CheckContext::default());
        assert!(
            issues
                .iter()
                .any(|i| i.severity == Severity::Error && i.message.contains("중복"))
        );

        // 4) 맵 밖 좌표 (오류)
        let mut m = Map::new_lobby("범위밖");
        m.lights.push(LightSpec {
            id: String::from("far_light"),
            pos: [200.0, 0.0, 2.0],
            color: [1.0; 3],
            radius: 5.0,
            intensity: 1.0,
            extra: ExtraFields::new(),
        });
        let issues = m.check(&catalog, &CheckContext::default());
        assert!(
            issues
                .iter()
                .any(|i| i.severity == Severity::Error && i.message.contains("범위"))
        );

        // 5) 숫자가 아닌 값 (오류)
        let mut m = Map::new_lobby("NaN");
        m.lights.push(LightSpec {
            id: String::from("nan_light"),
            pos: [f32::NAN, 0.0, 1.0],
            color: [1.0; 3],
            radius: 5.0,
            intensity: 1.0,
            extra: ExtraFields::new(),
        });
        let issues = m.check(&catalog, &CheckContext::default());
        assert!(
            issues
                .iter()
                .any(|i| i.severity == Severity::Error && i.message.contains("NaN"))
        );

        // 6) 잘못된 모델 이름 (오류) & 없는 모델 파일 (경고)
        let mut m = Map::new_lobby("모델");
        m.props.push(PropSpec {
            id: String::from("bad_name"),
            model: String::from("../evil"),
            pos: [2.0, 0.0, 0.0],
            yaw_deg: 0.0,
            height: 1.0,
            solid: true,
            extra: ExtraFields::new(),
        });
        m.props.push(PropSpec {
            id: String::from("missing_file"),
            model: String::from("nonexistent_prop"),
            pos: [4.0, 0.0, 0.0],
            yaw_deg: 0.0,
            height: 1.0,
            solid: true,
            extra: ExtraFields::new(),
        });
        let ctx = CheckContext {
            available_models: Some(BTreeSet::from([String::from("dungeon_altar")])),
            ..CheckContext::default()
        };
        let issues = m.check(&catalog, &ctx);
        assert!(
            issues.iter().any(
                |i| i.severity == Severity::Error && i.target_id.as_deref() == Some("bad_name")
            )
        );
        assert!(
            issues.iter().any(|i| i.severity == Severity::Warning
                && i.target_id.as_deref() == Some("missing_file"))
        );

        // 7) 카탈로그에 없는 적 · 이벤트 · 로비 적 무리 (경고)
        let mut m = Map::new_lobby("카탈로그");
        m.encounters.push(EncounterSpec {
            id: String::from("enc_1"),
            pos: [5.0, 5.0, 0.0],
            radius: 4.0,
            respawn_seconds: 60.0,
            enemies: vec![EncounterEnemy {
                kind: String::from("mystery_boss"),
                count: 25,
                extra: ExtraFields::new(),
            }],
            extra: ExtraFields::new(),
        });
        m.interactables.push(InteractableSpec {
            id: String::from("int_1"),
            model: String::new(),
            pos: [2.0, 2.0, 0.0],
            yaw_deg: 0.0,
            radius: 2.0,
            label: String::from("수상한 버튼"),
            event: String::from("unknown_event"),
            args: BTreeMap::new(),
            extra: ExtraFields::new(),
        });
        let issues = m.check(&catalog, &CheckContext::default());
        assert!(
            issues
                .iter()
                .any(|i| i.severity == Severity::Warning && i.message.contains("대기실(로비)"))
        );
        assert!(
            issues
                .iter()
                .any(|i| i.severity == Severity::Warning && i.message.contains("mystery_boss"))
        );
        assert!(
            issues
                .iter()
                .any(|i| i.severity == Severity::Warning && i.message.contains("unknown_event"))
        );
        // 깨어 있는 적 25 > 20 예산 (성능)
        assert!(
            issues
                .iter()
                .any(|i| i.severity == Severity::Perf && i.message.contains("깨어 있는 적"))
        );

        // 8) 벽에 묻힌 스폰 · 출구와 겹친 스폰 · 뜬 소품 (경고)
        let mut m = Map::new_lobby("공간");
        m.blocks.push(BlockSpec {
            id: String::from("blocker"),
            center: [0.0, 0.0, 1.0],
            size: [2.0, 2.0, 2.0],
            color: [0.5; 3],
            extra: ExtraFields::new(),
        });
        m.exits.push(ExitSpec {
            id: String::from("loop_exit"),
            pos: [0.0, 0.0, 1.0],
            size: [3.0, 3.0, 3.0],
            map: String::from("lobby"),
            spawn: String::from("spawn_main"),
            extra: ExtraFields::new(),
        });
        m.props.push(PropSpec {
            id: String::from("floating_prop"),
            model: String::from("dungeon_brazier"),
            pos: [5.0, 5.0, 3.0],
            yaw_deg: 0.0,
            height: 1.0,
            solid: true,
            extra: ExtraFields::new(),
        });
        let issues = m.check(&catalog, &CheckContext::default());
        assert!(
            issues
                .iter()
                .any(|i| i.severity == Severity::Warning && i.message.contains("묻혀"))
        );
        assert!(
            issues
                .iter()
                .any(|i| i.severity == Severity::Warning && i.message.contains("도착하자마자"))
        );
        assert!(
            issues
                .iter()
                .any(|i| i.severity == Severity::Warning && i.message.contains("떠 있습니다"))
        );

        // 9) 엔진 한도 초과 (경고) & 파일 크기 예산 초과 (성능)
        let mut m = Map::new_lobby("한도");
        let mut small_cat = WorldCatalog::draft();
        small_cat.limits.lights = 1;
        m.lights.push(LightSpec {
            id: String::from("l1"),
            pos: [1.0, 0.0, 2.0],
            color: [1.0; 3],
            radius: 5.0,
            intensity: 1.0,
            extra: ExtraFields::new(),
        });
        m.lights.push(LightSpec {
            id: String::from("l2"),
            pos: [2.0, 0.0, 2.0],
            color: [1.0; 3],
            radius: 5.0,
            intensity: 1.0,
            extra: ExtraFields::new(),
        });
        let ctx = CheckContext {
            file_bytes: Some(12 * 1024 * 1024),
            ..CheckContext::default()
        };
        let issues = m.check(&small_cat, &ctx);
        assert!(
            issues
                .iter()
                .any(|i| i.severity == Severity::Warning && i.message.contains("광원 개수"))
        );
        assert!(
            issues
                .iter()
                .any(|i| i.severity == Severity::Perf && i.message.contains("파일 크기"))
        );
    }

    #[test]
    fn prop_model_filter_matches_engine_rules() {
        assert!(is_prop_model_name("dungeon_altar"));
        assert!(is_prop_model_name("village_oak_tree"));
        assert!(!is_prop_model_name("bot_trooper"));
        assert!(!is_prop_model_name("weapon_pistol"));
        assert!(!is_prop_model_name("fps_dragonkin_hands"));
        assert!(!is_prop_model_name("projectile_rocket"));
        assert!(!is_prop_model_name("tile_dungeon_ground"));
        assert!(!is_prop_model_name("village_tile_path"));
    }
}
