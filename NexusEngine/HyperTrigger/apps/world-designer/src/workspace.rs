//! 월드 폴더 입출력 — 안전한 원자적 저장, 외부 변경 감지, 이름 바꾸기, 휴지통 삭제.
//!
//! - 저장 전 `Map::from_parts` 로 게임과 동일한 읽기로 다시 검사한다.
//! - 임시 파일에 모두 쓴 뒤 이름 바꾸기로 교체해 일부 파일만 새것이 되는 손상을 막는다.
//! - 열어 둔 `map.json` / `height.png` / `layers.png` 의 수정 시각을 기록해 두고,
//!   외부(프롬프트 등)에서 바뀌면 알린다.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use nexus_render::Capture;
use nexus_world::{
    BlockSpec, EditorMeta, Environment, ExtraFields, FogSpec, InteractableSpec, LightSpec, Map,
    MapKind, MapParts, PropSpec, SpawnSpec, StyleSpec, SunSpec, WorldCatalog, WorldManifest,
    WorldMapEntry, map_id_ok,
};

/// 한글 시스템 폰트 후보 (HyperTrigger · UI 디자이너와 동일).
pub const KOREAN_FONT_CANDIDATES: &[&str] = &[
    "C:/Windows/Fonts/malgun.ttf",
    "/usr/share/fonts/truetype/nanum/NanumGothic.ttf",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/google-noto-sans-cjk-fonts/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/nanum/NanumGothic.ttf",
    "/System/Library/Fonts/AppleSDGothicNeo.ttc",
];

/// `HT_UI_FONT` 또는 OS 후보에서 한글 TTF/TTC 폰트 바이트를 읽는다.
#[must_use]
pub fn load_korean_font_bytes() -> Option<(String, Vec<u8>)> {
    let env_path = std::env::var("HT_UI_FONT").ok();
    for p in env_path
        .iter()
        .map(String::as_str)
        .chain(KOREAN_FONT_CANDIDATES.iter().copied())
    {
        if let Ok(bytes) = std::fs::read(p) {
            return Some((p.to_owned(), bytes));
        }
    }
    None
}

/// 화면 캡처를 PNG 로 저장한다.
///
/// # Errors
/// 파일 생성 또는 PNG 인코딩 실패 시.
pub fn save_capture_png(path: &Path, capture: &Capture) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), capture.width, capture.height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    writer
        .write_image_data(&capture.rgba)
        .map_err(|e| e.to_string())
}

/// 디스크 파일의 수정 시각 지문 (외부 변경 감지용).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileStamp {
    pub map_json: Option<(SystemTime, u64)>,
    pub height_png: Option<(SystemTime, u64)>,
    pub layers_png: Option<(SystemTime, u64)>,
}

impl FileStamp {
    /// 맵 폴더에서 현재 지문을 읽는다.
    #[must_use]
    pub fn read(map_dir: &Path) -> Self {
        Self {
            map_json: stat_file(&map_dir.join("map.json")),
            height_png: stat_file(&map_dir.join("height.png")),
            layers_png: stat_file(&map_dir.join("layers.png")),
        }
    }
}

fn stat_file(path: &Path) -> Option<(SystemTime, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?;
    Some((modified, meta.len()))
}

/// 열려 있는 월드 작업 공간.
#[derive(Clone, Debug)]
pub struct WorldWorkspace {
    /// 프로젝트 루트 (`<root>/worlds/`). `None` 이면 메모리 임시 모드.
    pub project_root: Option<PathBuf>,
    /// `worlds/` 폴더 경로.
    pub worlds_dir: Option<PathBuf>,
    /// `worlds/world.json`.
    pub manifest: WorldManifest,
    /// 월드 카탈로그 (없으면 내장 초안).
    pub catalog: WorldCatalog,
    pub catalog_path: Option<PathBuf>,
    /// 로드된 모든 맵 (`맵 id → Map`).
    pub maps: BTreeMap<String, Map>,
    /// 맵별 도구 전용 메타 (`맵 id → EditorMeta`).
    pub editors: BTreeMap<String, EditorMeta>,
    /// 맵별 마지막 디스크 지문.
    pub stamps: BTreeMap<String, FileStamp>,
    /// 맵별 마지막 디스크 바이트 크기.
    pub file_bytes: BTreeMap<String, usize>,
    /// 열기 중 발생한 경고.
    pub warnings: Vec<String>,
}

impl WorldWorkspace {
    /// 폴더 없이 내장 견본 로비로 시작한다.
    #[must_use]
    pub fn builtin_sample() -> Self {
        let lobby = sample_lobby_map();
        let bytes = lobby.to_parts().map_or(0, |p| p.total_bytes());
        let manifest = WorldManifest {
            version: nexus_world::FORMAT_VERSION,
            start_map: String::from("lobby"),
            maps: vec![WorldMapEntry {
                id: String::from("lobby"),
                name: lobby.name.clone(),
                kind: lobby.kind,
                extra: ExtraFields::new(),
            }],
            extra: ExtraFields::new(),
        };
        let mut maps = BTreeMap::new();
        maps.insert(String::from("lobby"), lobby);
        let mut editors = BTreeMap::new();
        editors.insert(String::from("lobby"), sample_lobby_editor());
        let mut file_bytes = BTreeMap::new();
        file_bytes.insert(String::from("lobby"), bytes);
        Self {
            project_root: None,
            worlds_dir: None,
            manifest,
            catalog: WorldCatalog::draft(),
            catalog_path: None,
            maps,
            editors,
            stamps: BTreeMap::new(),
            file_bytes,
            warnings: Vec::new(),
        }
    }

    /// 프로젝트 폴더 또는 `worlds/` 폴더를 연다.
    #[must_use]
    pub fn open(dir: &Path, explicit_catalog: Option<&Path>) -> Self {
        let (project_root, worlds_dir) = resolve_worlds_dir(dir);
        let mut ws = Self {
            project_root: Some(project_root.clone()),
            worlds_dir: Some(worlds_dir.clone()),
            manifest: WorldManifest::default(),
            catalog: WorldCatalog::draft(),
            catalog_path: None,
            maps: BTreeMap::new(),
            editors: BTreeMap::new(),
            stamps: BTreeMap::new(),
            file_bytes: BTreeMap::new(),
            warnings: Vec::new(),
        };

        // 1) 카탈로그 탐색
        let catalog_candidates: Vec<PathBuf> = explicit_catalog
            .map(|p| vec![p.to_path_buf()])
            .unwrap_or_else(|| {
                vec![
                    worlds_dir.join("world_catalog.json"),
                    project_root.join("world_catalog.json"),
                    project_root.join("catalog.json"),
                ]
            });
        for cpath in catalog_candidates {
            if cpath.is_file() {
                match std::fs::read_to_string(&cpath)
                    .map_err(|e| e.to_string())
                    .and_then(|t| WorldCatalog::from_json(&t))
                {
                    Ok(cat) => {
                        ws.catalog = cat;
                        ws.catalog_path = Some(cpath);
                    }
                    Err(e) => ws
                        .warnings
                        .push(format!("카탈로그 {}: {e}", cpath.display())),
                }
                break;
            }
        }

        // 2) world.json 읽기
        let manifest_path = worlds_dir.join("world.json");
        if manifest_path.is_file() {
            match std::fs::read_to_string(&manifest_path)
                .map_err(|e| e.to_string())
                .and_then(|t| WorldManifest::from_json(&t))
            {
                Ok(m) => ws.manifest = m,
                Err(e) => ws.warnings.push(e),
            }
        }

        // 3) world.json 목록 + 하위 폴더의 map.json 스캔
        let mut map_ids: BTreeSet<String> = ws.manifest.maps.iter().map(|e| e.id.clone()).collect();
        if let Ok(rd) = std::fs::read_dir(&worlds_dir) {
            for entry in rd.flatten() {
                let path = entry.path();
                if path.is_dir()
                    && let Some(name) = path.file_name().and_then(|n| n.to_str())
                    && !name.starts_with('.')
                    && path.join("map.json").is_file()
                    && map_id_ok(name)
                {
                    map_ids.insert(name.to_owned());
                }
            }
        }

        for id in map_ids {
            let map_dir = worlds_dir.join(&id);
            match load_map_dir(&map_dir) {
                Ok((map, editor, stamp, bytes)) => {
                    if !ws.manifest.maps.iter().any(|e| e.id == id) {
                        ws.manifest.maps.push(WorldMapEntry {
                            id: id.clone(),
                            name: map.name.clone(),
                            kind: map.kind,
                            extra: ExtraFields::new(),
                        });
                    }
                    ws.maps.insert(id.clone(), map);
                    ws.editors.insert(id.clone(), editor);
                    ws.stamps.insert(id.clone(), stamp);
                    ws.file_bytes.insert(id, bytes);
                }
                Err(e) => ws.warnings.push(format!("맵 '{id}': {e}")),
            }
        }

        // 맵이 하나도 없으면 기본 로비 생성
        if ws.maps.is_empty() {
            let lobby = sample_lobby_map();
            let bytes = lobby.to_parts().map_or(0, |p| p.total_bytes());
            ws.manifest.start_map = String::from("lobby");
            ws.manifest.maps = vec![WorldMapEntry {
                id: String::from("lobby"),
                name: lobby.name.clone(),
                kind: lobby.kind,
                extra: ExtraFields::new(),
            }];
            ws.maps.insert(String::from("lobby"), lobby);
            ws.editors
                .insert(String::from("lobby"), sample_lobby_editor());
            ws.file_bytes.insert(String::from("lobby"), bytes);
        } else if !ws.maps.contains_key(&ws.manifest.start_map)
            && let Some(first) = ws.maps.keys().next().cloned()
        {
            ws.manifest.start_map = first;
        }
        ws
    }

    /// 카탈로그 파일을 다시 읽는다.
    ///
    /// # Errors
    /// 파일 읽기나 파싱 실패 시.
    pub fn load_catalog(&mut self, path: &Path) -> Result<(), String> {
        let text =
            std::fs::read_to_string(path).map_err(|e| format!("카탈로그 읽기 실패 — {e}"))?;
        let cat = WorldCatalog::from_json(&text)?;
        self.catalog = cat;
        self.catalog_path = Some(path.to_path_buf());
        Ok(())
    }

    /// 모든 맵의 스폰 목록 (검사기의 `CheckContext::map_spawns` 용).
    #[must_use]
    pub fn all_map_spawns(&self) -> BTreeMap<String, BTreeSet<String>> {
        self.maps
            .iter()
            .map(|(id, m)| (id.clone(), m.spawns.iter().map(|s| s.id.clone()).collect()))
            .collect()
    }

    /// 맵 하나의 파일이 디스크에서 외부 변경되었는지 확인한다.
    #[must_use]
    pub fn is_modified_externally(&self, map_id: &str) -> bool {
        let Some(worlds_dir) = &self.worlds_dir else {
            return false;
        };
        let Some(prev) = self.stamps.get(map_id) else {
            return false;
        };
        let now = FileStamp::read(&worlds_dir.join(map_id));
        &now != prev
    }

    /// 디스크에서 맵 하나를 다시 읽는다 (외부 변경 반영용).
    ///
    /// # Errors
    /// 폴더가 없거나 읽기 실패 시.
    pub fn reload_map(&mut self, map_id: &str) -> Result<(), String> {
        let worlds_dir = self
            .worlds_dir
            .as_ref()
            .ok_or_else(|| String::from("열린 월드 폴더가 없습니다"))?;
        let (map, editor, stamp, bytes) = load_map_dir(&worlds_dir.join(map_id))?;
        self.maps.insert(map_id.to_owned(), map);
        self.editors.insert(map_id.to_owned(), editor);
        self.stamps.insert(map_id.to_owned(), stamp);
        self.file_bytes.insert(map_id.to_owned(), bytes);
        Ok(())
    }

    /// 현재 맵 하나와 `world.json` 을 안전하게 원자적 저장한다.
    ///
    /// # Errors
    /// 저장 경로 미지정, 직렬화·재검증·파일 쓰기 실패 시.
    pub fn save_map(&mut self, map_id: &str) -> Result<usize, String> {
        let worlds_dir = self.worlds_dir.clone().ok_or_else(|| {
            String::from("저장할 월드 폴더를 먼저 열어 주세요 (파일 → 폴더 열기)")
        })?;
        std::fs::create_dir_all(&worlds_dir).map_err(|e| format!("worlds 폴더 생성 실패 — {e}"))?;

        let map = self
            .maps
            .get_mut(map_id)
            .ok_or_else(|| format!("맵 '{map_id}' 을 찾을 수 없습니다"))?;
        // 빈 id 채우기
        map.ensure_ids();
        let parts = validate_and_serialize_map(map)?;
        let editor = self.editors.get(map_id).cloned().unwrap_or_default();

        // manifest 동기화
        if let Some(entry) = self.manifest.maps.iter_mut().find(|e| e.id == map_id) {
            entry.name = map.name.clone();
            entry.kind = map.kind;
        } else {
            self.manifest.maps.push(WorldMapEntry {
                id: map_id.to_owned(),
                name: map.name.clone(),
                kind: map.kind,
                extra: ExtraFields::new(),
            });
        }

        let map_dir = worlds_dir.join(map_id);
        write_map_dir_atomic(&map_dir, &parts, &editor)?;

        let manifest_json = self.manifest.to_json()?;
        atomic_write_bytes(&worlds_dir.join("world.json"), manifest_json.as_bytes())?;

        let bytes = parts.total_bytes();
        self.stamps
            .insert(map_id.to_owned(), FileStamp::read(&map_dir));
        self.file_bytes.insert(map_id.to_owned(), bytes);
        Ok(bytes)
    }

    /// 맵의 id 를 바꾼다 — 다른 모든 맵의 `exits` 도 함께 고치고 디스크 폴더도 옮긴다.
    ///
    /// # Errors
    /// 잘못된 id, 중복 id, 파일 이동 실패 시.
    pub fn rename_map(&mut self, old_id: &str, new_id: &str) -> Result<(), String> {
        if !map_id_ok(new_id) {
            return Err(format!(
                "맵 id '{new_id}' 이 올바르지 않습니다 (소문자·숫자·_·- 만 사용)"
            ));
        }
        if old_id == new_id {
            return Ok(());
        }
        if self.maps.contains_key(new_id) {
            return Err(format!("이미 '{new_id}' 이름의 맵이 있습니다"));
        }
        let Some(map) = self.maps.remove(old_id) else {
            return Err(format!("맵 '{old_id}' 이 없습니다"));
        };
        self.maps.insert(new_id.to_owned(), map);
        if let Some(ed) = self.editors.remove(old_id) {
            self.editors.insert(new_id.to_owned(), ed);
        }
        if let Some(st) = self.stamps.remove(old_id) {
            self.stamps.insert(new_id.to_owned(), st);
        }
        if let Some(sz) = self.file_bytes.remove(old_id) {
            self.file_bytes.insert(new_id.to_owned(), sz);
        }
        if self.manifest.start_map == old_id {
            self.manifest.start_map = new_id.to_owned();
        }
        for entry in &mut self.manifest.maps {
            if entry.id == old_id {
                entry.id = new_id.to_owned();
            }
        }

        // 다른 모든 맵의 exits 도 함께 갱신 (요구사항 7.6)
        let mut modified_other_maps = Vec::new();
        for (mid, m) in &mut self.maps {
            let mut changed = false;
            for ex in &mut m.exits {
                if ex.map == old_id {
                    ex.map = new_id.to_owned();
                    changed = true;
                }
            }
            if changed {
                modified_other_maps.push(mid.clone());
            }
        }

        if let Some(worlds_dir) = self.worlds_dir.clone() {
            let old_dir = worlds_dir.join(old_id);
            let new_dir = worlds_dir.join(new_id);
            if old_dir.is_dir() {
                std::fs::rename(&old_dir, &new_dir)
                    .map_err(|e| format!("맵 폴더 이름 바꾸기 실패 — {e}"))?;
            }
            let manifest_json = self.manifest.to_json()?;
            atomic_write_bytes(&worlds_dir.join("world.json"), manifest_json.as_bytes())?;
            for mid in modified_other_maps {
                let _ = self.save_map(&mid);
            }
        }
        Ok(())
    }

    /// 맵을 삭제한다 — 영구 삭제 대신 `worlds/.trash/` 폴더로 옮긴다 (요구사항 7.6).
    ///
    /// # Errors
    /// 마지막 맵을 지우려 하거나 폴더 이동에 실패한 경우.
    pub fn delete_map_to_trash(&mut self, map_id: &str) -> Result<String, String> {
        if self.maps.len() <= 1 {
            return Err(String::from("마지막 남은 맵은 지울 수 없습니다"));
        }
        if !self.maps.contains_key(map_id) {
            return Err(format!("맵 '{map_id}' 이 없습니다"));
        }
        self.maps.remove(map_id);
        self.editors.remove(map_id);
        self.stamps.remove(map_id);
        self.file_bytes.remove(map_id);
        self.manifest.maps.retain(|e| e.id != map_id);
        let fallback = self
            .maps
            .keys()
            .next()
            .cloned()
            .unwrap_or_else(|| String::from("lobby"));
        if self.manifest.start_map == map_id {
            self.manifest.start_map = fallback.clone();
        }

        if let Some(worlds_dir) = &self.worlds_dir {
            let src = worlds_dir.join(map_id);
            if src.is_dir() {
                let trash = worlds_dir.join(".trash");
                std::fs::create_dir_all(&trash)
                    .map_err(|e| format!("휴지통 폴더 생성 실패 — {e}"))?;
                let stamp = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs());
                let dst = trash.join(format!("{map_id}_{stamp}"));
                std::fs::rename(&src, &dst).map_err(|e| format!("휴지통으로 옮기기 실패 — {e}"))?;
            }
            let manifest_json = self.manifest.to_json()?;
            atomic_write_bytes(&worlds_dir.join("world.json"), manifest_json.as_bytes())?;
        }
        Ok(fallback)
    }
}

fn resolve_worlds_dir(dir: &Path) -> (PathBuf, PathBuf) {
    if dir.file_name().and_then(|n| n.to_str()) == Some("worlds")
        || dir.join("world.json").is_file()
    {
        let root = dir.parent().unwrap_or(dir).to_path_buf();
        (root, dir.to_path_buf())
    } else {
        (dir.to_path_buf(), dir.join("worlds"))
    }
}

/// 맵 폴더에서 `map.json`, `height.png`, `layers.png`, `editor.json` 을 읽는다.
pub fn load_map_dir(map_dir: &Path) -> Result<(Map, EditorMeta, FileStamp, usize), String> {
    let json_path = map_dir.join("map.json");
    let json = std::fs::read_to_string(&json_path)
        .map_err(|e| format!("{} 읽기 실패 — {e}", json_path.display()))?;
    let height_path = map_dir.join("height.png");
    let height_png = height_path
        .is_file()
        .then(|| std::fs::read(&height_path))
        .transpose()
        .map_err(|e| format!("height.png 읽기 실패 — {e}"))?;
    let layers_path = map_dir.join("layers.png");
    let layers_png = layers_path
        .is_file()
        .then(|| std::fs::read(&layers_path))
        .transpose()
        .map_err(|e| format!("layers.png 읽기 실패 — {e}"))?;

    let bytes = json.len()
        + height_png.as_ref().map_or(0, Vec::len)
        + layers_png.as_ref().map_or(0, Vec::len);
    let map = Map::from_parts(&json, height_png.as_deref(), layers_png.as_deref())?;

    let editor_path = map_dir.join("editor.json");
    let editor = if editor_path.is_file() {
        std::fs::read_to_string(&editor_path)
            .ok()
            .and_then(|t| EditorMeta::from_json(&t).ok())
            .unwrap_or_default()
    } else {
        EditorMeta::default()
    };
    let stamp = FileStamp::read(map_dir);
    Ok((map, editor, stamp, bytes))
}

/// 저장 전 게임과 동일한 읽기(`Map::from_parts`)로 왕복 검증한 뒤 바이트 조각을 돌려준다.
pub fn validate_and_serialize_map(map: &Map) -> Result<MapParts, String> {
    let parts = map.to_parts()?;
    // 게임과 동일한 읽기로 다시 읽어 검증 (요구사항 7.6)
    let _ = Map::from_parts(
        &parts.json,
        parts.height_png.as_deref(),
        parts.layers_png.as_deref(),
    )
    .map_err(|e| format!("저장 전 재읽기 검증 실패 — {e}"))?;
    Ok(parts)
}

/// 맵 폴더의 모든 파일을 스테이징 임시 폴더에 먼저 기록한 뒤 교체해
/// 일부 파일만 새것이 되는 손상을 막는다.
pub fn write_map_dir_atomic(
    map_dir: &Path,
    parts: &MapParts,
    editor: &EditorMeta,
) -> Result<(), String> {
    let parent = map_dir
        .parent()
        .ok_or_else(|| String::from("맵 상위 폴더가 없습니다"))?;
    std::fs::create_dir_all(parent).map_err(|e| format!("상위 폴더 생성 실패 — {e}"))?;

    let name = map_dir
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| String::from("맵 폴더 이름이 올바르지 않습니다"))?;
    let stage_dir = parent.join(format!(".{name}.saving_tmp"));
    let backup_dir = parent.join(format!(".{name}.backup_tmp"));

    // 이전 미완료 스테이징이 남아 있으면 정리
    if stage_dir.exists() {
        let _ = std::fs::remove_dir_all(&stage_dir);
    }
    std::fs::create_dir_all(&stage_dir).map_err(|e| format!("임시 저장 폴더 생성 실패 — {e}"))?;

    // 1) 스테이징 폴더에 모든 파일 기록
    let write_stage = || -> Result<(), String> {
        std::fs::write(stage_dir.join("map.json"), parts.json.as_bytes())
            .map_err(|e| format!("map.json 임시 쓰기 실패 — {e}"))?;
        if let Some(h) = &parts.height_png {
            std::fs::write(stage_dir.join("height.png"), h)
                .map_err(|e| format!("height.png 임시 쓰기 실패 — {e}"))?;
        }
        if let Some(l) = &parts.layers_png {
            std::fs::write(stage_dir.join("layers.png"), l)
                .map_err(|e| format!("layers.png 임시 쓰기 실패 — {e}"))?;
        }
        let editor_json = editor.to_json()?;
        std::fs::write(stage_dir.join("editor.json"), editor_json.as_bytes())
            .map_err(|e| format!("editor.json 임시 쓰기 실패 — {e}"))?;
        Ok(())
    };
    if let Err(e) = write_stage() {
        let _ = std::fs::remove_dir_all(&stage_dir);
        return Err(e);
    }

    // 2) 기존 폴더 백업 → 스테이징 폴더를 본 이름으로 교체 → 백업 삭제
    if backup_dir.exists() {
        let _ = std::fs::remove_dir_all(&backup_dir);
    }
    let had_old = map_dir.exists();
    if had_old {
        std::fs::rename(map_dir, &backup_dir)
            .map_err(|e| format!("기존 맵 백업 이동 실패 — {e}"))?;
    }
    if let Err(e) = std::fs::rename(&stage_dir, map_dir) {
        // 교체 실패 시 기존 맵 복원
        if had_old {
            let _ = std::fs::rename(&backup_dir, map_dir);
        }
        let _ = std::fs::remove_dir_all(&stage_dir);
        return Err(format!("맵 폴더 교체 실패 — {e}"));
    }
    if had_old {
        let _ = std::fs::remove_dir_all(&backup_dir);
    }
    Ok(())
}

/// 단일 파일 원자적 쓰기 (`임시 파일 → 이름 바꾸기`).
pub fn atomic_write_bytes(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| String::from("대상 파일 상위 폴더가 없습니다"))?;
    std::fs::create_dir_all(parent).map_err(|e| format!("폴더 생성 실패 — {e}"))?;
    let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp = parent.join(format!(".{fname}.tmp"));
    std::fs::write(&tmp, bytes).map_err(|e| format!("임시 파일 쓰기 실패 — {e}"))?;
    if path.exists() {
        // Windows 에서는 rename 이 기존 파일을 덮지 못하는 경우가 있어 안전하게 교체
        let bak = parent.join(format!(".{fname}.bak"));
        let _ = std::fs::remove_file(&bak);
        std::fs::rename(path, &bak).map_err(|e| format!("기존 파일 백업 실패 — {e}"))?;
        if let Err(e) = std::fs::rename(&tmp, path) {
            let _ = std::fs::rename(&bak, path);
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("파일 교체 실패 — {e}"));
        }
        let _ = std::fs::remove_file(&bak);
    } else {
        std::fs::rename(&tmp, path).map_err(|e| format!("파일 이름 바꾸기 실패 — {e}"))?;
    }
    Ok(())
}

/// 1단계 견본 맵 — 거점 대기실(`lobby`): 출격 콘솔 · 무기고 · 상점 자리.
#[must_use]
pub fn sample_lobby_map() -> Map {
    let mut blocks = Vec::new();
    let mut b = |id: &str, center: [f32; 3], size: [f32; 3], color: [f32; 3]| {
        blocks.push(BlockSpec {
            id: id.to_owned(),
            center,
            size,
            color,
            extra: ExtraFields::new(),
        });
    };

    // 색 팔레트 — 함선/기지 실내 (어두운 강철 바닥 · 밝은 금속 벽 · 주황·청록 강조)
    let deck = [0.24, 0.27, 0.32];
    let deck_trim = [0.34, 0.39, 0.46];
    let wall = [0.46, 0.50, 0.56];
    let wall_dark = [0.28, 0.31, 0.36];
    let pillar = [0.36, 0.40, 0.46];
    let accent_orange = [0.85, 0.48, 0.18];
    let accent_cyan = [0.22, 0.68, 0.80];
    let console_body = [0.20, 0.24, 0.30];

    // ── 바닥과 중앙 출격 단상 ──
    b("deck_floor", [0.0, 0.0, -0.5], [36.0, 28.0, 1.0], deck);
    b("center_dais", [0.0, 2.0, 0.15], [10.0, 8.0, 0.3], deck_trim);
    b(
        "center_step_s",
        [0.0, -2.5, 0.075],
        [6.0, 1.0, 0.15],
        deck_trim,
    );
    b(
        "runway_strip",
        [0.0, -7.5, 0.02],
        [4.0, 9.0, 0.04],
        accent_cyan,
    );

    // ── 외벽 (36 × 28m, 높이 8m) + 천장 보 ──
    b("wall_north", [0.0, 14.5, 4.0], [38.0, 1.0, 8.0], wall);
    b("wall_south", [0.0, -14.5, 4.0], [38.0, 1.0, 8.0], wall);
    b("wall_west", [-18.5, 0.0, 4.0], [1.0, 28.0, 8.0], wall);
    b("wall_east", [18.5, 0.0, 4.0], [1.0, 28.0, 8.0], wall);
    // 천장 양쪽 윙 (가운데 채광창을 남겨 우주선 격납고 느낌 + 위에서 보기 편리)
    b("roof_west", [-13.0, 0.0, 8.4], [11.0, 29.0, 0.8], wall_dark);
    b("roof_east", [13.0, 0.0, 8.4], [11.0, 29.0, 0.8], wall_dark);
    b("roof_beam_n", [0.0, 9.0, 8.2], [16.0, 1.4, 1.0], pillar);
    b("roof_beam_c", [0.0, 0.0, 8.2], [16.0, 1.4, 1.0], pillar);
    b("roof_beam_s", [0.0, -9.0, 8.2], [16.0, 1.4, 1.0], pillar);

    // ── 기둥 6개 ──
    for (idx, (x, y)) in [
        (-8.0, 9.0),
        (8.0, 9.0),
        (-8.0, 0.0),
        (8.0, 0.0),
        (-8.0, -9.0),
        (8.0, -9.0),
    ]
    .iter()
    .enumerate()
    {
        b(
            &format!("pillar_{}", idx + 1),
            [*x, *y, 4.0],
            [1.4, 1.4, 8.0],
            pillar,
        );
    }

    // ── 북쪽: 출격 콘솔 · 대형 출격 게이트 프레임 ──
    b(
        "console_base",
        [0.0, 4.5, 0.75],
        [3.6, 1.2, 0.9],
        console_body,
    );
    b(
        "console_trim",
        [0.0, 4.5, 1.25],
        [3.8, 1.3, 0.12],
        accent_cyan,
    );
    b(
        "gate_frame_l",
        [-4.5, 13.6, 3.2],
        [1.2, 1.0, 6.4],
        wall_dark,
    );
    b("gate_frame_r", [4.5, 13.6, 3.2], [1.2, 1.0, 6.4], wall_dark);
    b(
        "gate_frame_top",
        [0.0, 13.6, 6.6],
        [10.2, 1.2, 1.0],
        accent_orange,
    );

    // ── 서쪽 구역: 무기고 (Armory) ──
    b(
        "armory_platform",
        [-13.5, 2.0, 0.15],
        [8.0, 12.0, 0.3],
        deck_trim,
    );
    b(
        "armory_bench",
        [-16.2, 2.0, 0.8],
        [1.6, 7.0, 1.0],
        console_body,
    );
    b(
        "armory_stripe",
        [-16.2, 2.0, 1.35],
        [1.7, 7.1, 0.1],
        accent_orange,
    );
    b(
        "armory_backboard",
        [-17.5, 2.0, 2.6],
        [0.4, 8.0, 3.2],
        wall_dark,
    );

    // ── 동쪽 구역: 보급 상점 (Shop) ──
    b(
        "shop_platform",
        [13.5, 2.0, 0.15],
        [8.0, 12.0, 0.3],
        deck_trim,
    );
    b(
        "shop_counter",
        [15.5, 2.0, 0.75],
        [1.5, 6.4, 0.9],
        console_body,
    );
    b(
        "shop_canopy",
        [15.8, 2.0, 3.4],
        [3.2, 7.6, 0.35],
        accent_cyan,
    );
    b(
        "shop_sign_bar",
        [14.3, 2.0, 3.6],
        [0.25, 6.0, 0.55],
        accent_orange,
    );

    // ── 소품 (거점 전용 prop_lobby_* 모델 활용) ──
    let props = vec![
        PropSpec {
            id: String::from("prop_armory_arsenal"),
            model: String::from("prop_lobby_arsenal"),
            pos: [-15.2, 2.0, 0.3],
            yaw_deg: 0.0,
            height: 0.0,
            solid: true,
            extra: ExtraFields::new(),
        },
        PropSpec {
            id: String::from("prop_armory_rack_n"),
            model: String::from("prop_lobby_weapon_rack"),
            pos: [-15.2, 5.4, 0.3],
            yaw_deg: 0.0,
            height: 0.0,
            solid: true,
            extra: ExtraFields::new(),
        },
        PropSpec {
            id: String::from("prop_armory_rack_s"),
            model: String::from("prop_lobby_weapon_rack"),
            pos: [-15.2, -1.4, 0.3],
            yaw_deg: 0.0,
            height: 0.0,
            solid: true,
            extra: ExtraFields::new(),
        },
        PropSpec {
            id: String::from("prop_armory_crate"),
            model: String::from("prop_lobby_crate"),
            pos: [-11.5, -5.5, 0.0],
            yaw_deg: 20.0,
            height: 0.0,
            solid: true,
            extra: ExtraFields::new(),
        },
        PropSpec {
            id: String::from("prop_shop_foundry"),
            model: String::from("prop_lobby_foundry"),
            pos: [15.0, 5.2, 0.3],
            yaw_deg: 180.0,
            height: 0.0,
            solid: true,
            extra: ExtraFields::new(),
        },
        PropSpec {
            id: String::from("prop_shop_crate"),
            model: String::from("prop_lobby_crate"),
            pos: [12.0, -5.6, 0.0],
            yaw_deg: 160.0,
            height: 0.0,
            solid: true,
            extra: ExtraFields::new(),
        },
        PropSpec {
            id: String::from("prop_biopod_l"),
            model: String::from("prop_lobby_biopod"),
            pos: [-6.0, 10.5, 0.0],
            yaw_deg: -45.0,
            height: 0.0,
            solid: true,
            extra: ExtraFields::new(),
        },
        PropSpec {
            id: String::from("prop_biopod_r"),
            model: String::from("prop_lobby_biopod"),
            pos: [6.0, 10.5, 0.0],
            yaw_deg: -135.0,
            height: 0.0,
            solid: true,
            extra: ExtraFields::new(),
        },
        PropSpec {
            id: String::from("prop_arch_l"),
            model: String::from("prop_lobby_arch_pillar"),
            pos: [-6.8, -5.0, 0.0],
            yaw_deg: 0.0,
            height: 0.0,
            solid: true,
            extra: ExtraFields::new(),
        },
        PropSpec {
            id: String::from("prop_arch_r"),
            model: String::from("prop_lobby_arch_pillar"),
            pos: [6.8, -5.0, 0.0],
            yaw_deg: 180.0,
            height: 0.0,
            solid: true,
            extra: ExtraFields::new(),
        },
    ];

    // ── 조명 (실내 거점 분위기: 중앙 시안, 무기고 주황, 상점 따뜻한 백색) ──
    let lights = vec![
        LightSpec {
            id: String::from("light_console"),
            pos: [0.0, 4.5, 4.2],
            color: [0.65, 0.90, 1.0],
            radius: 16.0,
            intensity: 2.0,
            extra: ExtraFields::new(),
        },
        LightSpec {
            id: String::from("light_armory"),
            pos: [-13.5, 2.0, 4.5],
            color: [1.0, 0.72, 0.42],
            radius: 14.0,
            intensity: 1.8,
            extra: ExtraFields::new(),
        },
        LightSpec {
            id: String::from("light_shop"),
            pos: [13.5, 2.0, 4.5],
            color: [0.85, 0.95, 1.0],
            radius: 14.0,
            intensity: 1.8,
            extra: ExtraFields::new(),
        },
        LightSpec {
            id: String::from("light_entry"),
            pos: [0.0, -8.5, 4.8],
            color: [0.95, 0.92, 0.85],
            radius: 16.0,
            intensity: 1.5,
            extra: ExtraFields::new(),
        },
    ];

    // ── 스폰 (입구 쪽에서 출격 콘솔을 바라봄) ──
    let spawns = vec![
        SpawnSpec {
            id: String::from("spawn_entry"),
            pos: [0.0, -9.5, 0.0],
            yaw_deg: 90.0,
            extra: ExtraFields::new(),
        },
        SpawnSpec {
            id: String::from("from_zone"),
            pos: [0.0, 9.5, 0.0],
            yaw_deg: -90.0,
            extra: ExtraFields::new(),
        },
    ];

    // ── 상호작용 자리 (출격 콘솔 · 무기고 · 상점) ──
    let interactables = vec![
        InteractableSpec {
            id: String::from("interact_mission"),
            model: String::from("prop_lobby_nav_console"),
            pos: [0.0, 3.2, 0.3],
            yaw_deg: -90.0,
            radius: 2.5,
            label: String::from("출격 콘솔"),
            event: String::from("open_mission_select"),
            args: BTreeMap::new(),
            extra: ExtraFields::new(),
        },
        InteractableSpec {
            id: String::from("interact_armory"),
            model: String::from("prop_lobby_terminal"),
            pos: [-13.4, 2.0, 0.3],
            yaw_deg: 0.0,
            radius: 2.5,
            label: String::from("무기고"),
            event: String::from("open_loadout"),
            args: BTreeMap::new(),
            extra: ExtraFields::new(),
        },
        InteractableSpec {
            id: String::from("interact_shop"),
            model: String::from("prop_lobby_terminal"),
            pos: [13.8, 2.0, 0.3],
            yaw_deg: 180.0,
            radius: 2.5,
            label: String::from("보급 상점"),
            event: String::from("open_shop"),
            args: {
                let mut m = BTreeMap::new();
                m.insert(String::from("shop"), serde_json::json!(1));
                m
            },
            extra: ExtraFields::new(),
        },
    ];

    Map {
        version: nexus_world::FORMAT_VERSION,
        name: String::from("거점 함교"),
        kind: MapKind::Lobby,
        size: [60.0, 60.0],
        environment: Environment {
            sky_color: [0.16, 0.22, 0.34],
            ambient: [0.58, 0.62, 0.72],
            sun: SunSpec {
                elevation_deg: 58.0,
                azimuth_deg: 215.0,
                color: [0.95, 0.96, 1.0],
                intensity: 0.85,
                extra: ExtraFields::new(),
            },
            fog: FogSpec {
                color: [0.18, 0.24, 0.34],
                start: 35.0,
                end: 130.0,
                extra: ExtraFields::new(),
            },
            style: StyleSpec::comic(),
            extra: ExtraFields::new(),
        },
        terrain: None,
        blocks,
        props,
        lights,
        spawns,
        encounters: Vec::new(),
        exits: Vec::new(),
        interactables,
        regions: Vec::new(),
        extra: ExtraFields::new(),
        terrain_data: None,
    }
}

/// 1단계 견본 로비의 기본 편집기 메타 (카메라가 거점 전경을 예쁘게 보도록).
#[must_use]
pub fn sample_lobby_editor() -> EditorMeta {
    EditorMeta {
        groups: {
            let mut g = BTreeMap::new();
            g.insert(
                String::from("무기고"),
                vec![
                    String::from("armory_platform"),
                    String::from("armory_bench"),
                    String::from("armory_stripe"),
                    String::from("armory_backboard"),
                ],
            );
            g.insert(
                String::from("보급 상점"),
                vec![
                    String::from("shop_platform"),
                    String::from("shop_counter"),
                    String::from("shop_canopy"),
                    String::from("shop_sign_bar"),
                ],
            );
            g
        },
        locked: Vec::new(),
        hidden: Vec::new(),
        camera: Some(nexus_world::EditorCameraBookmark {
            pos: [-6.2, -11.5, 5.4],
            yaw: 1.12,
            pitch: -0.25,
        }),
        extra: ExtraFields::new(),
    }
}

/// 1단계 견본 셋을 지정한 폴더(`world_samples/worlds/`)에 내보낸다.
///
/// # Errors
/// 파일 쓰기 실패 시.
pub fn export_stage1_sample(worlds_dir: &Path) -> Result<(), String> {
    let mut ws = WorldWorkspace::builtin_sample();
    ws.worlds_dir = Some(worlds_dir.to_path_buf());
    ws.project_root = worlds_dir.parent().map(Path::to_path_buf);
    ws.save_map("lobby")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_save_leaves_previous_map_intact() {
        let base =
            std::env::temp_dir().join(format!("nexus_world_atomic_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let map_dir = base.join("lobby");

        // 1) 정상 저장
        let original = sample_lobby_map();
        let orig_parts = validate_and_serialize_map(&original).unwrap();
        write_map_dir_atomic(&map_dir, &orig_parts, &EditorMeta::default()).unwrap();

        // 2) 잘못된(손상된) 맵으로 저장 시도 → validate_and_serialize_map 단계에서 거부
        let mut broken = original.clone();
        broken.version = 999;
        let err = validate_and_serialize_map(&broken).unwrap_err();
        assert!(err.contains("버전") || err.contains("실패"), "{err}");

        // 3) 기존 디스크의 맵은 손상 없이 그대로 열려야 한다
        let (reloaded, _, _, _) = load_map_dir(&map_dir).unwrap();
        assert_eq!(reloaded, original);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn rename_map_updates_exits_in_other_maps() {
        let mut ws = WorldWorkspace::builtin_sample();
        let mut outpost = Map::new_lobby("전초 기지");
        outpost.exits.push(nexus_world::ExitSpec {
            id: String::from("to_hub"),
            pos: [5.0, 0.0, 1.0],
            size: [2.0, 2.0, 2.0],
            map: String::from("lobby"),
            spawn: String::from("from_zone"),
            extra: ExtraFields::new(),
        });
        ws.maps.insert(String::from("outpost"), outpost);
        ws.rename_map("lobby", "command_hub").unwrap();
        assert!(ws.maps.contains_key("command_hub"));
        assert!(!ws.maps.contains_key("lobby"));
        assert_eq!(ws.manifest.start_map, "command_hub");
        assert_eq!(ws.maps["outpost"].exits[0].map, "command_hub");
    }
}
