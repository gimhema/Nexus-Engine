//! 프로젝트 폴더·카탈로그·스킨 이미지 입출력.
//!
//! - 저장 전에 항상 `nexus_ui` 의 `from_ron` 으로 다시 읽어 검증한다.
//! - 임시 파일에 쓴 뒤 이름 바꾸기(원자적 저장)로 파일 손상을 막는다.
//! - 프로젝트에 없는 화면·부품·테마는 `nexus_ui::builtin` 내장본으로 채운다.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

use nexus_assets::Image;
use nexus_ui::{
    Catalog, IMAGES_SUBDIR, PARTS_SUBDIR, SCREEN_EXT, Screen, SkinRole, THEME_FILE, Theme, UI_DIR,
    builtin, valid_screen_id,
};

/// 한글 시스템 폰트 후보 (WorldEditor·HyperTrigger 와 동일한 순서).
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

/// `HT_UI_FONT` 또는 OS 후보 목록에서 첫 번째 한글 TTF/TTC 폰트를 읽는다.
pub fn load_korean_font_bytes(extra_candidates: &[String]) -> Option<(String, Vec<u8>)> {
    let env_path = std::env::var("HT_UI_FONT").ok();
    let iter = env_path
        .iter()
        .map(String::as_str)
        .chain(extra_candidates.iter().map(String::as_str))
        .chain(KOREAN_FONT_CANDIDATES.iter().copied());
    for p in iter {
        if let Ok(bytes) = std::fs::read(p) {
            return Some((p.to_owned(), bytes));
        }
    }
    None
}

/// 열려 있는 UI 작업 폴더 상태.
#[derive(Clone, Debug)]
pub struct UiWorkspace {
    /// 프로젝트 루트 폴더 (이 아래 `ui/` 에 파일이 놓인다). `None` 이면 메모리 내장본 모드.
    pub root: Option<PathBuf>,
    /// 바인딩 카탈로그 (없으면 내장 HyperTrigger 초안).
    pub catalog: Catalog,
    /// 카탈로그를 읽은 파일 경로 (`None` 이면 내장 초안).
    pub catalog_path: Option<PathBuf>,
    /// 현재 테마.
    pub theme: Theme,
    /// 화면 목록 (`"hud"`, `"scope"`, `"pause"`, `"result"`, …).
    pub screens: BTreeMap<String, Screen>,
    /// 재사용 부품 목록 (`"weapon_row"`, `"log_row"`, …).
    pub parts: BTreeMap<String, Screen>,
    /// 내장 또는 프로젝트 폴더에서 읽은 그림들 (경로 → 디코딩된 이미지).
    pub images: BTreeMap<String, Image>,
    /// 로드 중 생긴 경고 메시지.
    pub warnings: Vec<String>,
}

impl UiWorkspace {
    /// 폴더 없이 내장 기본 화면·테마·카탈로그로 시작한다.
    #[must_use]
    pub fn builtin_only() -> Self {
        Self {
            root: None,
            catalog: Catalog::hypertrigger_default(),
            catalog_path: None,
            theme: builtin::default_theme(),
            screens: builtin::default_screens(),
            parts: builtin::default_parts(),
            images: builtin::default_images(),
            warnings: Vec::new(),
        }
    }

    /// 프로젝트 폴더(또는 `ui/` 폴더)를 연다. 디스크 파일이 우선이고 없는 것은 내장본으로 채운다.
    #[must_use]
    pub fn open(dir: &Path, explicit_catalog: Option<&Path>) -> Self {
        let root = normalize_project_root(dir);
        let mut ws = Self::builtin_only();
        ws.root = Some(root.clone());

        // 1) 카탈로그 탐색
        let catalog_candidates: Vec<PathBuf> = explicit_catalog
            .map(|p| vec![p.to_path_buf()])
            .unwrap_or_else(|| {
                vec![
                    root.join("ui/catalog.json"),
                    root.join("ui_catalog.json"),
                    root.join("catalog.json"),
                ]
            });
        for cpath in catalog_candidates {
            if cpath.is_file() {
                match std::fs::read_to_string(&cpath)
                    .map_err(|e| e.to_string())
                    .and_then(|t| Catalog::from_json(&t).map_err(|e| e.to_string()))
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

        // 2) 테마 읽기 (`ui/theme.ron`)
        let theme_path = root.join(THEME_FILE);
        if theme_path.is_file() {
            match std::fs::read_to_string(&theme_path)
                .map_err(|e| e.to_string())
                .and_then(|t| Theme::from_ron(&t).map_err(|e| e.to_string()))
            {
                Ok(theme) => ws.theme = theme,
                Err(e) => ws.warnings.push(format!("{}: {e}", theme_path.display())),
            }
        }

        // 3) 부품 읽기 (`ui/parts/*.ui.ron`)
        let parts_dir = root.join(UI_DIR).join(PARTS_SUBDIR);
        for path in sorted_files(&parts_dir, SCREEN_EXT) {
            let Some(id) = stem_screen_id(&path) else {
                continue;
            };
            match std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|t| Screen::from_ron(&t).map_err(|e| e.to_string()))
            {
                Ok(part) => {
                    ws.parts.insert(id, part);
                }
                Err(e) => ws.warnings.push(format!("{}: {e}", path.display())),
            }
        }

        // 4) 화면 읽기 (`ui/*.ui.ron`)
        let ui_dir = root.join(UI_DIR);
        for path in sorted_files(&ui_dir, SCREEN_EXT) {
            let Some(id) = stem_screen_id(&path) else {
                continue;
            };
            match std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|t| Screen::from_ron(&t).map_err(|e| e.to_string()))
            {
                Ok(screen) => {
                    ws.screens.insert(id, screen);
                }
                Err(e) => ws.warnings.push(format!("{}: {e}", path.display())),
            }
        }

        // 5) 그림 읽기 (`ui/images/*.png`)
        ws.reload_disk_images();
        ws
    }

    /// 카탈로그 JSON 파일만 새로 연다.
    pub fn load_catalog(&mut self, path: &Path) -> Result<(), String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let cat = Catalog::from_json(&text).map_err(|e| e.to_string())?;
        self.catalog = cat;
        self.catalog_path = Some(path.to_path_buf());
        Ok(())
    }

    /// `ui/images/` 의 모든 PNG 를 다시 읽어 메모리에 올린다.
    pub fn reload_disk_images(&mut self) {
        let Some(root) = &self.root else { return };
        let img_dir = root.join(UI_DIR).join(IMAGES_SUBDIR);
        for path in sorted_files_recursive(&img_dir, ".png") {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            match std::fs::read(&path)
                .map_err(|e| e.to_string())
                .and_then(|b| Image::decode_png(&b).map_err(|e| e.to_string()))
            {
                Ok(img) => {
                    self.images.insert(rel, img);
                }
                Err(e) => self.warnings.push(format!("그림 {rel}: {e}")),
            }
        }
    }

    /// 사용 가능한 그림 경로 집합.
    #[must_use]
    pub fn image_paths(&self) -> BTreeSet<String> {
        self.images.keys().cloned().collect()
    }

    /// 테마를 저장한다 (저장 전 게임과 같은 `Theme::from_ron` 으로 검증 + 임시 파일 → 이름 바꾸기).
    pub fn save_theme(&self) -> Result<PathBuf, String> {
        let root = self
            .root
            .as_ref()
            .ok_or_else(|| String::from("저장할 프로젝트 폴더가 열려 있지 않습니다"))?;
        let text = self.theme.to_ron();
        Theme::from_ron(&text).map_err(|e| format!("테마 검증 실패 — 저장 취소: {e}"))?;
        let path = root.join(THEME_FILE);
        atomic_write(&path, text.as_bytes())?;
        Ok(path)
    }

    /// 화면 또는 부품을 저장한다 (`is_part == true` 면 `ui/parts/<id>.ui.ron`).
    pub fn save_screen(&self, id: &str, is_part: bool, screen: &Screen) -> Result<PathBuf, String> {
        let root = self
            .root
            .as_ref()
            .ok_or_else(|| String::from("저장할 프로젝트 폴더가 열려 있지 않습니다"))?;
        if !valid_screen_id(id) {
            return Err(format!(
                "'{id}' 는 올바른 파일 이름이 아닙니다 (영문 소문자·숫자·_·- 만 허용)"
            ));
        }
        let text = screen.to_ron();
        Screen::from_ron(&text).map_err(|e| format!("화면 검증 실패 — 저장 취소: {e}"))?;
        let path = if is_part {
            root.join(UI_DIR)
                .join(PARTS_SUBDIR)
                .join(format!("{id}{SCREEN_EXT}"))
        } else {
            root.join(UI_DIR).join(format!("{id}{SCREEN_EXT}"))
        };
        atomic_write(&path, text.as_bytes())?;
        Ok(path)
    }

    /// 이미지를 프로젝트 `ui/images/` 에 PNG 로 저장하고 메모리에도 등록한다.
    pub fn save_image(&mut self, rel_path: &str, img: &Image) -> Result<(), String> {
        let png_bytes = encode_png(img)?;
        if let Some(root) = &self.root {
            let full = root.join(rel_path);
            atomic_write(&full, &png_bytes)?;
        }
        self.images.insert(rel_path.to_owned(), img.clone());
        Ok(())
    }

    /// 현재 테마·모든 화면·모든 부품·내장 그림·카탈로그를 프로젝트 폴더에 일괄 저장한다.
    pub fn export_all(&self) -> Result<usize, String> {
        let root = self
            .root
            .as_ref()
            .ok_or_else(|| String::from("저장할 프로젝트 폴더가 열려 있지 않습니다"))?;
        let mut count = 0usize;
        self.save_theme()?;
        count += 1;
        for (id, s) in &self.screens {
            self.save_screen(id, false, s)?;
            count += 1;
        }
        for (id, p) in &self.parts {
            self.save_screen(id, true, p)?;
            count += 1;
        }
        for (rel, img) in &self.images {
            let full = root.join(rel);
            let bytes = encode_png(img)?;
            atomic_write(&full, &bytes)?;
            count += 1;
        }
        let catalog_path = root.join(UI_DIR).join("catalog.json");
        atomic_write(&catalog_path, self.catalog.to_json().as_bytes())?;
        count += 1;
        Ok(count)
    }

    /// 프로젝트 폴더 안에서 겹치지 않는 새 그림 경로(`ui/images/<stem>.png`)를 고른다.
    #[must_use]
    pub fn fresh_image_path(&self, stem: &str) -> String {
        let clean: String = stem
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                    c.to_ascii_lowercase()
                } else {
                    '_'
                }
            })
            .collect();
        let base = if clean.trim_matches('_').is_empty() {
            String::from("skin")
        } else {
            clean
        };
        let mut n = 1u32;
        loop {
            let rel = if n == 1 {
                format!("{UI_DIR}/{IMAGES_SUBDIR}/{base}.png")
            } else {
                format!("{UI_DIR}/{IMAGES_SUBDIR}/{base}-{n}.png")
            };
            let on_disk = self.root.as_ref().is_some_and(|r| r.join(&rel).exists());
            if !self.images.contains_key(&rel) && !on_disk {
                return rel;
            }
            n += 1;
        }
    }
}

/// `ui/` 폴더를 직접 열었으면 그 상위를 프로젝트 루트로 본다.
fn normalize_project_root(dir: &Path) -> PathBuf {
    let is_ui_leaf = dir
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case(UI_DIR));
    if is_ui_leaf && !dir.join(UI_DIR).is_dir() {
        dir.parent()
            .map_or_else(|| dir.to_path_buf(), Path::to_path_buf)
    } else {
        dir.to_path_buf()
    }
}

fn stem_screen_id(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    Some(name.strip_suffix(SCREEN_EXT)?.to_ascii_lowercase())
}

fn sorted_files(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.to_ascii_lowercase().ends_with(ext))
        })
        .collect();
    paths.sort();
    paths
}

fn sorted_files_recursive(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(sorted_files_recursive(&path, ext));
        } else if path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.to_ascii_lowercase().ends_with(ext))
        {
            out.push(path);
        }
    }
    out.sort();
    out
}

/// 임시 파일에 쓰고 이름 바꾸기(Windows 에서 대상 파일이 있어도 안전하게 교체).
pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("{}: {e}", path.display());
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(fail)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes).map_err(fail)?;
    if let Err(e) = std::fs::rename(&tmp, path) {
        // Windows 에서는 대상이 이미 있으면 rename 이 실패할 수 있어 덮어쓰기 보조
        if path.exists() {
            let _ = std::fs::remove_file(path);
            if std::fs::rename(&tmp, path).is_ok() {
                return Ok(());
            }
        }
        let _ = std::fs::remove_file(&tmp);
        return Err(fail(e));
    }
    Ok(())
}

/// RGBA [`Image`] 를 PNG 바이트로 인코딩한다.
pub fn encode_png(img: &Image) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut bytes, img.width(), img.height());
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut wr = enc.write_header().map_err(|e| e.to_string())?;
        wr.write_image_data(img.pixels())
            .map_err(|e| e.to_string())?;
        wr.finish().map_err(|e| e.to_string())?;
    }
    Ok(bytes)
}

/// 캡처 버퍼를 PNG 파일로 저장한다.
pub fn save_capture_png(path: &Path, capture: &nexus_render::Capture) -> std::io::Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut encoder = png::Encoder::new(file, capture.width, capture.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(std::io::Error::other)?;
    writer
        .write_image_data(&capture.rgba)
        .map_err(std::io::Error::other)
}

// ─────────────────────────────────────────────────────────────────────────────
// 생성형 이미지 스킨 연동 (선택 — NEXUS_IMAGEGEN_CMD 환경 변수)
// ─────────────────────────────────────────────────────────────────────────────

/// 환경 변수에서 생성형 이미지 명령을 읽는다.
#[must_use]
pub fn imagegen_command() -> Option<String> {
    ["NEXUS_IMAGEGEN_CMD", "WORLDCANVAS_IMAGEGEN_CMD"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|c| !c.trim().is_empty())
}

fn prompt_suffix(role: SkinRole) -> &'static str {
    match role {
        SkinRole::Button => {
            "game UI button background only, comic ink outline, no text, no icon, even border thickness, transparent background outside"
        }
        SkinRole::Bar => {
            "game UI health bar frame, horizontal bar, comic ink style, no text, even border, transparent outside"
        }
        SkinRole::Cell => {
            "game UI slot frame, square, comic ink outline, no item, no text, transparent outside"
        }
        SkinRole::Panel => {
            "game UI window panel frame, comic ink border, plain center, no text, transparent outside"
        }
        SkinRole::Row => {
            "game UI list row highlight bar, wide thin rectangle, no text, transparent outside"
        }
    }
}

#[cfg(windows)]
fn shell_cmd(line: &str) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut c = std::process::Command::new("cmd");
    c.args(["/S", "/C"]).raw_arg(format!("\"{line}\""));
    c
}

#[cfg(not(windows))]
fn shell_cmd(line: &str) -> std::process::Command {
    let mut c = std::process::Command::new("sh");
    c.args(["-c", line]);
    c
}

/// 백그라운드 생성형 스킨 작업.
#[derive(Debug)]
pub struct ImageGenJob {
    rx: Receiver<Result<(), String>>,
    pub out_rel: String,
    pub out_abs: PathBuf,
    pub role: SkinRole,
    pub name: String,
    pub started: Instant,
}

impl ImageGenJob {
    pub fn start(
        cmd: &str,
        prompt: &str,
        role: SkinRole,
        name: &str,
        out_rel: String,
        out_abs: PathBuf,
    ) -> Result<Self, String> {
        let dir = std::env::temp_dir().join("nexus-ui-imagegen");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let prompt_file = dir.join(format!("{}.txt", std::process::id()));
        let full = format!("{prompt}. {}", prompt_suffix(role));
        std::fs::write(&prompt_file, &full).map_err(|e| e.to_string())?;
        if let Some(parent) = out_abs.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let line = cmd
            .replace("{prompt_file}", &prompt_file.display().to_string())
            .replace("{out}", &out_abs.display().to_string())
            .replace("{input}", "");
        let (tx, rx) = channel();
        let check = out_abs.clone();
        std::thread::spawn(move || {
            let mut c = shell_cmd(&line);
            c.env("WC_PROMPT_FILE", &prompt_file)
                .env("WC_PROMPT", &full)
                .env("WC_OUT", &check);
            let res = match c.output() {
                Ok(o) if o.status.success() && check.is_file() => Ok(()),
                Ok(o) => Err(format!(
                    "생성 명령 실패 ({}): {}",
                    o.status,
                    String::from_utf8_lossy(&o.stderr).trim()
                )),
                Err(e) => Err(format!("생성 명령 실행 실패: {e}")),
            };
            let _ = tx.send(res);
        });
        Ok(Self {
            rx,
            out_rel,
            out_abs,
            role,
            name: name.to_owned(),
            started: Instant::now(),
        })
    }

    pub fn poll(&self) -> Option<Result<(), String>> {
        self.rx.try_recv().ok()
    }
}
