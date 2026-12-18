//! `worldcanvas-view` — 원본(.canvas)이 만드는 그림을 보는 창. 편집 기능은 없다.
//!
//! 원본 파일을 감시해서 바뀌면 다시 읽는다 — Claude 가 원본을 고치는 동안 열어 두면 결과가 바로 보인다.
//! 읽기에 실패하면 **마지막으로 성공한 그림을 그대로 두고** 오류만 띄운다.
//!
//! ```text
//! worldcanvas-view [폴더 또는 .canvas 파일]     (기본: sprites)
//! worldcanvas-view --ref-score <모델> <레퍼런스> [차이그림폴더]   (창 없이 실루엣 비교)
//! worldcanvas-view --history <모델>                                (변경 기록 표)
//! ```
//!
//! 자동 확인용 환경 변수 (WorldEditor 의 `NEXUS_SCREENSHOT` 과 같은 방식):
//!
//! | 변수 | 뜻 |
//! |---|---|
//! | `WORLDCANVAS_SELECT=player` | 시작할 때 이 원본을 고른다 (파일 이름, 확장자 없이) |
//! | `WORLDCANVAS_TAB=anim\|sheet\|images\|model` | 시작 탭 |
//! | `WORLDCANVAS_MODELS=models` | 3D 모델(.glb/.gltf) 폴더 |
//! | `WORLDCANVAS_SELECT_MODEL=hero` | 시작할 때 고를 3D 모델 |
//! | `WORLDCANVAS_PROMPT=...` | 프롬프트 입력창 초기값 |
//! | `WORLDCANVAS_ZOOM=4` | 시작 배율 |
//! | `WORLDCANVAS_VIEW=value\|silhouette` | 명도만 / 실루엣만 보기 (생략하면 색) |
//! | `WORLDCANVAS_ONION=1` | 애니메이션 탭에 이전 프레임 잔상 |
//! | `WORLDCANVAS_SCREENSHOT=out.png` | 몇 프레임 뒤 창을 PNG 로 저장하고 종료 |
//! | `WORLDCANVAS_SCREENSHOT_FRAME=15` | 캡처 프레임 (기본 15). 실행 중 파일 변경을 확인할 때 늘린다 |
//! | `WORLDCANVAS_TURNTABLE=dir` | 3D 탭에서 8방향(30°)+얼굴 확대 PNG 를 한 번에 저장하고 종료 |
//! | `WORLDCANVAS_CLEAN=1` | 3D 탭에서 사이드바·툴바를 숨겨 순수 뷰포트만 표시 |
//! | `WORLDCANVAS_REF=그림` · `WORLDCANVAS_REF_DIR=SE` · `WORLDCANVAS_REF_MODE=diff` | 3D 탭 레퍼런스 겹쳐 보기로 시작 |
//! | `WORLDCANVAS_HISTORY=1` · `WORLDCANVAS_HISTORY_VIEW=3` | 3D 탭 변경 기록 패널을 열고 시작 / 그 버전을 보기로 연다 |
//! | `WORLDCANVAS_SKETCH=0.4,0.2 0.5,0.3:메모;…` | 3D 탭에 스케치 선을 그리고 시작 (`WORLDCANVAS_PINS_SEND=1` 과 함께 바로 보내기) |
//! | `WORLDCANVAS_IMAGEGEN_CMD=명령` | 이미지 생성 명령 (`{prompt_file}` `{out}` `{input}`, 환경 변수 `WC_*`) — 키는 그 명령이 환경에서 읽는다 |
//! | `WORLDCANVAS_IMAGEGEN=1` · `WORLDCANVAS_IMAGEGEN_PROMPT=…` · `WORLDCANVAS_IMAGEGEN_AUTO=view\|ref\|none` | 생성 패널을 열고 / 프롬프트를 채우고 / 처음 한 번 자동 생성 |
//! | `WORLDCANVAS_PINS=0.5,0.3:메모;…` | 3D 탭 뷰 비율 좌표에 주석 핀을 꽂고 시작 (`WORLDCANVAS_PINS_SEND=1` 이면 바로 입력창으로 보낸다) |
//! | `WORLDCANVAS_BG=white\|light\|dark` | 초기 배경색 |
//! | `WORLDCANVAS_SIZE=WxH` | 창 초기 크기 (예: `720x900`) |
//! | `WORLDCANVAS_FONT=/path/font.ttc` | 한글 폰트 직접 지정 |

#![forbid(unsafe_code)]

mod agent;
mod chat;
mod history;
mod imagegen;
mod model3d;
mod refimg;
mod render3d;
mod view3d;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use eframe::egui::{
    self, Color32, ColorImage, FontData, FontDefinitions, FontFamily, Pos2, Rect, Sense,
    TextureHandle, TextureOptions, Vec2,
};
use worldcanvas::doc::{Document, ImageKind, Placed};
use worldcanvas::export::{self, Rgba8};
use worldcanvas::parse;
use worldcanvas::preview::{self, Mode};
use worldcanvas::resolve::Resolver;

/// 파일 변경 확인 주기.
const POLL: Duration = Duration::from_millis(400);

const FONT_CANDIDATES: &[&str] = &[
    "C:/Windows/Fonts/malgun.ttf",
    "/usr/share/fonts/google-noto-sans-cjk-fonts/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/truetype/nanum/NanumGothic.ttf",
    "/usr/share/fonts/nanum/NanumGothic.ttf",
    "/System/Library/Fonts/AppleSDGothicNeo.ttc",
];

fn main() -> eframe::Result {
    // `worldcanvas-view --ref-score 모델 레퍼런스 [출력폴더]` — 창 없이 실루엣 비교만 하고 끝낸다.
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == "--ref-score") {
        let code = match (args.get(2), args.get(3)) {
            (Some(m), Some(r)) => {
                match ref_score(Path::new(m), Path::new(r), args.get(4).map(Path::new)) {
                    Ok(()) => 0,
                    Err(e) => {
                        eprintln!("실패 — {e}");
                        1
                    }
                }
            }
            _ => {
                eprintln!(
                    "사용법: worldcanvas-view --ref-score <모델> <레퍼런스 그림> [차이 그림 폴더]"
                );
                2
            }
        };
        std::process::exit(code);
    }
    // `worldcanvas-view --history 모델` — 변경 기록 표.
    if args.get(1).is_some_and(|a| a == "--history") {
        let Some(m) = args.get(2) else {
            eprintln!("사용법: worldcanvas-view --history <모델>");
            std::process::exit(2);
        };
        let dir = history::dir_for(&std::env::current_dir().unwrap_or_default(), Path::new(m));
        let entries = history::load(&dir);
        if entries.is_empty() {
            println!("{m}: 기록 없음 ({})", dir.display());
        }
        let now = history::now();
        for (i, e) in entries.iter().enumerate() {
            println!("{}", history::line(e, i.checked_sub(1).map(|p| &entries[p]), now));
        }
        if !entries.is_empty() {
            println!("원본: {}", dir.display());
        }
        std::process::exit(0);
    }
    let target = std::env::args()
        .nth(1)
        .map_or_else(|| PathBuf::from("sprites"), PathBuf::from);
    let win_size = std::env::var("WORLDCANVAS_SIZE")
        .ok()
        .and_then(|s| {
            let (w, h) = s.split_once('x').or_else(|| s.split_once(','))?;
            Some([w.trim().parse::<f32>().ok()?, h.trim().parse::<f32>().ok()?])
        })
        .unwrap_or([1180.0, 780.0]);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(win_size)
            .with_title("WorldCanvas 뷰어"),
        ..Default::default()
    };
    eframe::run_native(
        "worldcanvas-view",
        options,
        Box::new(move |cc| {
            install_font(&cc.egui_ctx);
            match &cc.wgpu_render_state {
                Some(rs) => render3d::install(rs),
                None => eprintln!("wgpu 렌더러가 없음 — 3D 탭을 쓸 수 없음"),
            }
            Ok(Box::new(Viewer::new(target)))
        }),
    )
}

/// 레퍼런스 실루엣 비교 (창 없음). 시트면 8방향 전부, 한 장이면 정면(S).
/// 자세: `idle` 클립 0초 (없으면 기본 자세). 출력 폴더를 주면 방향마다 차이 그림을 남긴다.
/// `.model.ron` 이면 변경 기록에 버전과 점수를 남긴다 (내용이 같으면 점수만 갱신).
fn ref_score(model_path: &Path, ref_path: &Path, out: Option<&Path>) -> Result<(), String> {
    let model = model3d::load(model_path)?;
    let img = refimg::RefImage::load(ref_path)?;
    let results = refimg::score_all(&model, &img);
    if results.is_empty() {
        return Err("레퍼런스에서 실루엣을 찾지 못함".into());
    }
    let mut total = 0.0;
    for r in &results {
        let (name, c, crop) = (r.name, &r.cmp, &r.crop);
        total += c.iou;
        println!("{}", refimg::summary(name, c));
        if let Some(dir) = out {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            let mut o = Rgba8::new(c.w as u32, c.h as u32);
            for i in 0..c.w * c.h {
                let src = &crop.rgba[i * 4..i * 4 + 4];
                let d = &c.diff[i * 4..i * 4 + 4];
                let a = f32::from(d[3]) / 255.0;
                let mix = |k: usize| (f32::from(src[k]) * (1.0 - a) + f32::from(d[k]) * a) as u8;
                o.put(
                    (i % c.w) as u32,
                    (i / c.w) as u32,
                    [mix(0), mix(1), mix(2), 255],
                );
            }
            let path = dir.join(format!("{name}.png"));
            export::encode_png(&o)
                .map_err(|e| e.to_string())
                .and_then(|b| std::fs::write(&path, b).map_err(|e| e.to_string()))?;
        }
    }
    println!(
        "평균 실루엣 일치 {:.1}% ({}방향)",
        total / results.len() as f32 * 100.0,
        results.len()
    );
    if model_path.to_string_lossy().ends_with(".model.ron")
        && let Ok(text) = std::fs::read_to_string(model_path)
    {
        let cwd = std::env::current_dir().unwrap_or_default();
        let dir = history::dir_for(&cwd, model_path);
        let reference = ref_path.display().to_string().replace('\\', "/");
        let made = history::record(&dir, &text, "", "ref-score").map_err(|e| e.to_string())?;
        let scores = results.iter().map(|r| (r.name.to_owned(), r.cmp.iou)).collect();
        let _ = history::set_reference(&dir, &reference);
        if let Some(v) = history::set_scores(&dir, &history::hash(&text), &reference, scores, true)
            .map_err(|e| e.to_string())?
        {
            let entries = history::load(&dir);
            let i = entries.iter().position(|e| e.v == v).unwrap_or(0);
            println!(
                "기록 {}: {}",
                if made.is_some() { "새 버전" } else { "점수 갱신" },
                history::line(&entries[i], i.checked_sub(1).map(|p| &entries[p]), history::now())
            );
        }
    }
    Ok(())
}

/// 한글이 보이도록 시스템 폰트를 기본 글꼴 뒤에 붙인다. 못 찾으면 알리고 그대로 간다.
fn install_font(ctx: &egui::Context) {
    let env = std::env::var("WORLDCANVAS_FONT").ok();
    let found = env
        .iter()
        .map(String::as_str)
        .chain(FONT_CANDIDATES.iter().copied())
        .find_map(|p| std::fs::read(p).ok().map(|b| (p.to_owned(), b)));
    let Some((path, bytes)) = found else {
        eprintln!("한글 폰트를 찾지 못함 — WORLDCANVAS_FONT=/path/font.ttc 로 지정할 것");
        return;
    };
    let mut fonts = FontDefinitions::default();
    fonts
        .font_data
        .insert("hangul".into(), Arc::new(FontData::from_owned(bytes)));
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .push("hangul".into());
    }
    ctx.set_fonts(fonts);
    eprintln!("한글 폰트 — {path}");
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Anim,
    Sheet,
    Images,
    /// glTF 3D 모델.
    Model,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Background {
    Dark,
    Light,
    White,
    Checker,
}

/// 8방향 + 얼굴 확대 연속 캡처 상태.
struct Turntable {
    dir: PathBuf,
    step: usize,
    wait: u32,
    pending: bool,
}

const TURNTABLE_SHOTS: &[(&str, f32, f32, bool)] = &[
    ("S", 0.0, 30.0, false),
    ("SE", -45.0, 30.0, false),
    ("E", -90.0, 30.0, false),
    ("NE", -135.0, 30.0, false),
    ("N", 180.0, 30.0, false),
    ("NW", 135.0, 30.0, false),
    ("W", 90.0, 30.0, false),
    ("SW", 45.0, 30.0, false),
    ("face_S", 0.0, 8.0, true),
    ("face_SE", -35.0, 8.0, true),
];

/// 읽어 둔 원본 하나 — 마지막으로 성공한 결과와 텍스처.
struct Loaded {
    doc: Document,
    /// 그림 이름 → 텍스처 (프레임·부품 전부). 보기 방식 `mode` 대로 칠한 것.
    images: HashMap<String, TextureHandle>,
    /// 그림 이름 → 잔상 텍스처 (붉은 실루엣).
    ghosts: HashMap<String, TextureHandle>,
    /// 시트 또는 아틀라스 전체.
    composite: Option<TextureHandle>,
    placed: Vec<Placed>,
    /// 원래 색 그림 — 보기 방식을 바꿀 때 텍스처를 다시 만든다.
    rgba: HashMap<String, Rgba8>,
    composite_rgba: Option<Rgba8>,
    /// 지금 텍스처의 보기 방식.
    mode: Mode,
    key: String,
}

impl Loaded {
    /// 텍스처를 보기 방식 `mode` 로 다시 만든다 (이미 그 방식이면 그대로).
    fn set_mode(&mut self, ctx: &egui::Context, mode: Mode) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        for (name, img) in &self.rgba {
            let tex = texture(
                ctx,
                &format!("{}#{name}", self.key),
                &preview::shown_image(img, mode),
            );
            self.images.insert(name.clone(), tex);
        }
        if let Some(img) = &self.composite_rgba {
            self.composite = Some(texture(ctx, &self.key, &preview::shown_image(img, mode)));
        }
    }
}

struct Source {
    path: PathBuf,
    modified: Option<SystemTime>,
    loaded: Option<Loaded>,
    error: Option<String>,
}

impl Source {
    fn name(&self) -> String {
        self.path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }
}

struct Viewer {
    target: PathBuf,
    sources: Vec<Source>,
    selected: usize,
    tab: Tab,
    zoom: u32,
    background: Background,
    /// 색 · 명도만 · 실루엣만.
    mode: Mode,
    /// 애니메이션 탭에 이전 프레임을 붉은 잔상으로.
    onion: bool,
    playing: bool,
    /// 재생 시간 (초). 멈춰도 그 자리에서 이어진다.
    clock: f64,
    last_time: Option<f64>,
    last_poll: Instant,
    frames: u64,
    screenshot: Option<PathBuf>,
    screenshot_frame: u64,
    turntable: Option<Turntable>,
    clean: bool,
    /// 원본을 고른 뒤 처음 읽혔을 때 탭을 문서에 맞춘다 (시트 → 애니메이션, 아틀라스 → 시트).
    auto_tab: bool,
    /// 우측 대화 패널 — 프롬프트 입력과 에이전트 연동.
    chat: chat::Chat,
    /// 3D 탭 — models/ 의 glTF.
    view3d: view3d::View3d,
    /// 스크린샷을 기다리는 3D 주석.
    annotation: Option<view3d::AnnotationRequest>,
    hist: HistState,
}

/// 변경 기록 — 새 버전 남기기 · 백그라운드 채점 · 썸네일.
#[derive(Default)]
struct HistState {
    /// 대화 내역 중 이미 버전에 붙인 곳.
    prompt_mark: usize,
    /// 지금 모델 (경로, 모델, 내용 해시) — 채점할 때 쓴다.
    current: Option<(PathBuf, Arc<model3d::Model>, String)>,
    /// 채점 중 — (기록 폴더, 해시) 와 결과 받는 곳.
    scoring: Option<(PathBuf, String, std::sync::mpsc::Receiver<ScoreResult>)>,
    /// 마지막으로 채점을 시작한 (해시, 레퍼런스) — 같은 조합은 다시 하지 않는다.
    scored: Option<(String, String)>,
    /// 썸네일을 찍을 버전 (기록 폴더, 버전, 남은 프레임).
    thumb: Option<(PathBuf, u32, u32)>,
    /// 찍어 달라고 한 썸네일.
    thumb_pending: Option<(PathBuf, u32)>,
}

/// 백그라운드 채점 결과 — (레퍼런스, 방향별 점수).
type ScoreResult = Result<(String, Vec<(String, f32)>), String>;

/// 변경 기록 썸네일 캡처 표시 (`egui::UserData`).
#[derive(Debug)]
struct HistoryShot;

/// 이미지 생성 참고 그림(3D 뷰) 캡처 표시 — 생성 프롬프트를 담는다.
#[derive(Debug)]
struct GenShot(String);

impl Viewer {
    fn new(target: PathBuf) -> Self {
        let env = |k: &str| std::env::var(k).ok();
        let tab = match env("WORLDCANVAS_TAB").as_deref() {
            Some("sheet") => Some(Tab::Sheet),
            Some("images") => Some(Tab::Images),
            Some("anim") => Some(Tab::Anim),
            Some("model") => Some(Tab::Model),
            _ => None,
        };
        let mut v = Self {
            target,
            sources: Vec::new(),
            selected: 0,
            tab: tab.unwrap_or(Tab::Anim),
            zoom: env("WORLDCANVAS_ZOOM")
                .and_then(|z| z.parse().ok())
                .unwrap_or(4),
            background: match env("WORLDCANVAS_BG").as_deref() {
                Some("light") => Background::Light,
                Some("white") => Background::White,
                Some("checker") => Background::Checker,
                _ => Background::Dark,
            },
            mode: match env("WORLDCANVAS_VIEW").as_deref() {
                Some("value") => Mode::Value,
                Some("silhouette") => Mode::Silhouette,
                _ => Mode::Color,
            },
            onion: env("WORLDCANVAS_ONION").is_some_and(|v| v != "0"),
            playing: true,
            clock: 0.0,
            last_time: None,
            last_poll: Instant::now(),
            frames: 0,
            screenshot: env("WORLDCANVAS_SCREENSHOT").map(PathBuf::from),
            screenshot_frame: env("WORLDCANVAS_SCREENSHOT_FRAME")
                .and_then(|f| f.parse().ok())
                .unwrap_or(15),
            turntable: env("WORLDCANVAS_TURNTABLE").map(|d| Turntable {
                dir: PathBuf::from(d),
                step: 0,
                wait: 22,
                pending: false,
            }),
            clean: env("WORLDCANVAS_CLEAN").is_some_and(|v| v != "0"),
            auto_tab: tab.is_none(),
            chat: chat::Chat::new(),
            view3d: view3d::View3d::new(),
            annotation: None,
            hist: HistState::default(),
        };
        v.rescan();
        if let Some(want) = env("WORLDCANVAS_SELECT")
            && let Some(i) = v.sources.iter().position(|s| s.name() == want)
        {
            v.selected = i;
        }
        v
    }

    /// 대상 폴더의 `.canvas` 목록을 갱신한다. 이미 읽은 것은 그대로 둔다.
    fn rescan(&mut self) {
        let paths: Vec<PathBuf> = if self.target.is_dir() {
            let mut p: Vec<PathBuf> = std::fs::read_dir(&self.target)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "canvas"))
                .collect();
            p.sort();
            p
        } else {
            vec![self.target.clone()]
        };
        let current = self.sources.get(self.selected).map(|s| s.path.clone());
        let mut old: Vec<Source> = std::mem::take(&mut self.sources);
        self.sources = paths
            .into_iter()
            .map(|path| match old.iter().position(|s| s.path == path) {
                Some(i) => old.swap_remove(i),
                None => Source {
                    path,
                    modified: None,
                    loaded: None,
                    error: None,
                },
            })
            .collect();
        self.selected = current
            .and_then(|c| self.sources.iter().position(|s| s.path == c))
            .unwrap_or(0);
    }

    /// 선택된 원본만 바뀐 경우 다시 읽는다 (폴더 내 다른 파일은 선택할 때 지연 로드해 시작 속도 대폭 단축).
    fn refresh(&mut self, ctx: &egui::Context) {
        let Some(src) = self.sources.get_mut(self.selected) else {
            return;
        };
        // 원본과 그것이 `use` 하는 공용 팔레트 중 가장 늦게 바뀐 시각.
        let modified = std::iter::once(src.path.clone())
            .chain(parse::dependencies(&src.path))
            .filter_map(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())
            .max();
        if src.loaded.is_some() && modified.is_some() && modified == src.modified {
            return;
        }
        src.modified = modified;
        match load(ctx, &src.path, modified) {
            Ok(mut l) => {
                l.set_mode(ctx, self.mode);
                src.loaded = Some(l);
                src.error = None;
            }
            Err(e) => src.error = Some(e),
        }
    }

    fn tick_clock(&mut self, now: f64) {
        if let Some(prev) = self.last_time
            && self.playing
        {
            self.clock += now - prev;
        }
        self.last_time = Some(now);
    }

    fn handle_screenshot(&mut self, ctx: &egui::Context) {
        let Some(path) = self.screenshot.clone() else {
            return;
        };
        self.frames += 1;
        if self.frames == self.screenshot_frame {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
        let shot = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Screenshot {
                    image, user_data, ..
                } if !is_annotation_shot(user_data) => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(image) = shot {
            let [w, h] = image.size;
            let mut out = Rgba8::new(w as u32, h as u32);
            for (i, c) in image.pixels.iter().enumerate() {
                out.put((i % w) as u32, (i / w) as u32, c.to_array());
            }
            match export::encode_png(&out)
                .map_err(|e| e.to_string())
                .and_then(|b| std::fs::write(&path, b).map_err(|e| e.to_string()))
            {
                Ok(()) => eprintln!("스크린샷 저장 — {} ({w}x{h})", path.display()),
                Err(e) => eprintln!("스크린샷 실패 — {e}"),
            }
            self.screenshot = None;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// 3D 주석 보내기 — 핀이 보이는 뷰를 찍어 `.session/annotations/` 에 두고, 본문을 입력창에 붙인다.
    fn handle_annotation(&mut self, ctx: &egui::Context) {
        if self.annotation.is_none()
            && let Some(req) = self.view3d.take_request()
        {
            self.annotation = Some(req);
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                view3d::AnnotationShot,
            )));
            return;
        }
        if self.annotation.is_none() {
            return;
        }
        let shot = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Screenshot {
                    image, user_data, ..
                } if user_data
                    .data
                    .as_ref()
                    .is_some_and(|d| d.is::<view3d::AnnotationShot>()) =>
                {
                    Some(image.clone())
                }
                _ => None,
            })
        });
        let Some(image) = shot else {
            return;
        };
        let Some(req) = self.annotation.take() else {
            return;
        };
        // 찍힌 프레임의 배치 — 요청한 프레임과 패널 크기가 다를 수 있다 (이 함수는 그 다음 프레임의 화면 그리기 뒤에 돈다).
        let rect = self.view3d.view_rect().unwrap_or(req.rect);
        let ppp = ctx.pixels_per_point();
        let [w, h] = image.size;
        let x0 = ((rect.left() * ppp).round().max(0.0) as usize).min(w);
        let y0 = ((rect.top() * ppp).round().max(0.0) as usize).min(h);
        let x1 = ((rect.right() * ppp).round().max(0.0) as usize).clamp(x0, w);
        let y1 = ((rect.bottom() * ppp).round().max(0.0) as usize).clamp(y0, h);
        let mut out = Rgba8::new((x1 - x0) as u32, (y1 - y0) as u32);
        for y in y0..y1 {
            for x in x0..x1 {
                out.put(
                    (x - x0) as u32,
                    (y - y0) as u32,
                    image.pixels[y * w + x].to_array(),
                );
            }
        }
        let stem = req
            .model
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .split('.')
            .next()
            .unwrap_or("model")
            .to_owned();
        let stamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let rel = PathBuf::from(".session")
            .join("annotations")
            .join(format!("{stem}-{stamp}.png"));
        let abs = self.chat.workdir().join(&rel);
        let saved = abs
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .map_err(|e| e.to_string())
            .and_then(|()| export::encode_png(&out).map_err(|e| e.to_string()))
            .and_then(|b| std::fs::write(&abs, b).map_err(|e| e.to_string()));
        let shot_text = match saved {
            Ok(()) => rel.display().to_string().replace('\\', "/"),
            Err(e) => {
                eprintln!("주석 스크린샷 실패 — {e}");
                "(저장 실패)".to_owned()
            }
        };
        self.chat
            .append_input(&req.text.replace("{shot}", &shot_text));
    }

    /// 이미지 생성 — 진행 확인, 3D 뷰를 참고 그림으로 쓰면 레퍼런스·핀을 숨기고 찍어 넘긴다. 진행 중이면 true.
    fn handle_imagegen(&mut self, ctx: &egui::Context) -> bool {
        let running = self.view3d.poll_generation();
        if let Some(prompt) = self.view3d.take_gen_shot() {
            self.view3d.capture_clean = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                GenShot(prompt),
            )));
            return true;
        }
        let shot = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Screenshot {
                    image, user_data, ..
                } => user_data
                    .data
                    .as_ref()
                    .and_then(|d| d.downcast_ref::<GenShot>())
                    .map(|g| (image.clone(), g.0.clone())),
                _ => None,
            })
        });
        let Some((image, prompt)) = shot else {
            return running;
        };
        self.view3d.capture_clean = false;
        let Some(rect) = self.view3d.view_rect() else {
            return running;
        };
        let ppp = ctx.pixels_per_point();
        let [w, h] = image.size;
        let x0 = ((rect.left() * ppp).max(0.0) as usize).min(w);
        let y0 = ((rect.top() * ppp).max(0.0) as usize).min(h);
        let x1 = ((rect.right() * ppp).max(0.0) as usize).clamp(x0, w);
        let y1 = ((rect.bottom() * ppp).max(0.0) as usize).clamp(y0, h);
        let mut out = Rgba8::new((x1 - x0) as u32, (y1 - y0) as u32);
        for y in y0..y1 {
            for x in x0..x1 {
                out.put((x - x0) as u32, (y - y0) as u32, image.pixels[y * w + x].to_array());
            }
        }
        let path = self
            .chat
            .workdir()
            .join(".session")
            .join("imagegen")
            .join(format!("{}-view.png", history::now()));
        let saved = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .map_err(|e| e.to_string())
            .and_then(|()| export::encode_png(&out).map_err(|e| e.to_string()))
            .and_then(|b| std::fs::write(&path, b).map_err(|e| e.to_string()));
        match saved {
            Ok(()) => self.view3d.start_generation(&prompt, Some(&path)),
            Err(e) => {
                eprintln!("참고 그림 저장 실패 — {e}");
                self.view3d.start_generation(&prompt, None);
            }
        }
        true
    }

    /// 변경 기록 — 새로 읽힌 원본을 버전으로 남기고, 최신 버전을 채점하고, 썸네일을 찍는다.
    fn handle_history(&mut self, ctx: &egui::Context) {
        let workdir = self.chat.workdir().to_owned();
        // 1. 새 버전.
        if let Some((path, model)) = self.view3d.take_loaded() {
            let restored = self.view3d.take_restored();
            if let Ok(text) = std::fs::read_to_string(&path) {
                let dir = history::dir_for(&workdir, &path);
                let (prompt, mark) = self.chat.last_prompt_since(self.hist.prompt_mark);
                let source = restored.map_or_else(|| "뷰어".to_owned(), |v| format!("되돌림 v{v}"));
                match history::record(&dir, &text, &prompt, &source) {
                    Ok(Some(e)) => {
                        self.hist.prompt_mark = mark;
                        self.hist.thumb = Some((dir.clone(), e.v, 8));
                        self.view3d.history_changed();
                    }
                    // 같은 내용 — `--ref-score` 가 남긴 버전처럼 썸네일이 없으면 지금 찍어 둔다.
                    Ok(None) => {
                        if let Some(last) = history::load(&dir).last()
                            && !history::thumb_path(&dir, last.v).exists()
                        {
                            self.hist.thumb = Some((dir.clone(), last.v, 8));
                        }
                    }
                    Err(e) => eprintln!("변경 기록 실패 — {}: {e}", dir.display()),
                }
                self.hist.current = Some((path, model, history::hash(&text)));
            }
        }
        // 2. 채점 결과.
        if let Some((dir, hash, rx)) = &self.hist.scoring
            && let Ok(result) = rx.try_recv()
        {
            match result {
                Ok((reference, scores)) => {
                    if let Err(e) = history::set_scores(dir, hash, &reference, scores, false) {
                        eprintln!("점수 기록 실패 — {e}");
                    }
                    self.view3d.history_changed();
                }
                Err(e) => eprintln!("채점 실패 — {e}"),
            }
            self.hist.scoring = None;
        }
        // 3. 최신 버전이 지금 레퍼런스로 채점되지 않았으면 백그라운드에서 채점한다.
        if self.hist.scoring.is_none()
            && let Some((path, model, hash)) = &self.hist.current
            && self.view3d.selected_path().as_ref() == Some(path)
        {
            let dir = history::dir_for(&workdir, path);
            // 기준 레퍼런스(ref.txt)가 있으면 그것으로만 — 겹쳐 보는 그림을 바꿔도 점수 기준은 그대로다.
            let stored = history::reference(&dir);
            let reference = stored.clone().or_else(|| {
                self.view3d
                    .reference_path()
                    .map(|p| p.display().to_string().replace('\\', "/"))
            });
            if let Some(reference) = reference
                && self.hist.scored.as_ref() != Some(&(hash.clone(), reference.clone()))
            {
                if stored.is_none() {
                    let _ = history::set_reference(&dir, &reference);
                }
                let (tx, rx) = std::sync::mpsc::channel();
                let model = model.clone();
                let r = reference.clone();
                std::thread::spawn(move || {
                    let result = refimg::RefImage::load(Path::new(&r)).map(|img| {
                        let scores = refimg::score_all(&model, &img)
                            .into_iter()
                            .map(|s| (s.name.to_owned(), s.cmp.iou))
                            .collect();
                        (r, scores)
                    });
                    let _ = tx.send(result);
                });
                self.hist.scored = Some((hash.clone(), reference));
                self.hist.scoring = Some((dir, hash.clone(), rx));
            }
        }
        // 4. 썸네일 — 새 모델이 몇 프레임 그려진 뒤 3D 뷰를 찍는다.
        if self.annotation.is_none()
            && self.hist.thumb_pending.is_none()
            && let Some((dir, v, wait)) = self.hist.thumb.take()
        {
            // 찍기 몇 프레임 전부터 레퍼런스·핀을 숨겨 모델만 담는다.
            self.view3d.capture_clean = wait <= 3;
            if self.view3d.previewing() {
                // 예전 버전을 보는 중이면 그 그림이 찍히므로, 현재로 돌아올 때까지 미룬다.
                self.view3d.capture_clean = false;
                self.hist.thumb = Some((dir, v, 4));
            } else if wait > 0 {
                self.hist.thumb = Some((dir, v, wait - 1));
            } else if self.tab == Tab::Model {
                self.hist.thumb_pending = Some((dir, v));
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                    HistoryShot,
                )));
            } else {
                // 3D 탭을 떠났다 — 이번 썸네일은 건너뛴다.
                self.view3d.capture_clean = false;
            }
        }
        if self.hist.thumb_pending.is_some() {
            let shot = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Screenshot {
                        image, user_data, ..
                    } if user_data.data.as_ref().is_some_and(|d| d.is::<HistoryShot>()) => {
                        Some(image.clone())
                    }
                    _ => None,
                })
            });
            if let (Some(image), Some(rect)) = (shot, self.view3d.view_rect())
                && let Some((dir, v)) = self.hist.thumb_pending.take()
            {
                let ppp = ctx.pixels_per_point();
                let [w, h] = image.size;
                let x0 = ((rect.left() * ppp).max(0.0) as usize).min(w);
                let y0 = ((rect.top() * ppp).max(0.0) as usize).min(h);
                let x1 = ((rect.right() * ppp).max(0.0) as usize).clamp(x0, w);
                let y1 = ((rect.bottom() * ppp).max(0.0) as usize).clamp(y0, h);
                // 세로 240 픽셀로 줄인다.
                let scale = ((y1 - y0) as f32 / 240.0).max(1.0);
                let (tw, th) = (
                    (((x1 - x0) as f32 / scale) as u32).max(1),
                    (((y1 - y0) as f32 / scale) as u32).max(1),
                );
                let mut out = Rgba8::new(tw, th);
                for ty in 0..th {
                    for tx in 0..tw {
                        let sx = x0 + ((tx as f32 + 0.5) * scale) as usize;
                        let sy = y0 + ((ty as f32 + 0.5) * scale) as usize;
                        let px = image.pixels[sy.min(h - 1) * w + sx.min(w - 1)];
                        out.put(tx, ty, px.to_array());
                    }
                }
                self.view3d.capture_clean = false;
                let path = history::thumb_path(&dir, v);
                match export::encode_png(&out)
                    .map_err(|e| e.to_string())
                    .and_then(|b| std::fs::write(&path, b).map_err(|e| e.to_string()))
                {
                    Ok(()) => self.view3d.history_changed(),
                    Err(e) => eprintln!("썸네일 실패 — {e}"),
                }
            }
        }
    }

    fn handle_turntable(&mut self, ctx: &egui::Context) {
        let Some(tt) = self.turntable.as_mut() else {
            return;
        };
        if !self.view3d.has_model() {
            return;
        }
        let shot = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Screenshot {
                    image, user_data, ..
                } if !is_annotation_shot(user_data) => Some(image.clone()),
                _ => None,
            })
        });
        if tt.pending {
            let Some(image) = shot else {
                return;
            };
            let (name, _, _, _) = TURNTABLE_SHOTS[tt.step];
            let _ = std::fs::create_dir_all(&tt.dir);
            let path = tt.dir.join(format!("{name}.png"));
            let [w, h] = image.size;
            let mut out = Rgba8::new(w as u32, h as u32);
            for (i, c) in image.pixels.iter().enumerate() {
                out.put((i % w) as u32, (i / w) as u32, c.to_array());
            }
            match export::encode_png(&out)
                .map_err(|e| e.to_string())
                .and_then(|b| std::fs::write(&path, b).map_err(|e| e.to_string()))
            {
                Ok(()) => eprintln!("턴테이블 저장 — {} ({w}x{h})", path.display()),
                Err(e) => eprintln!("턴테이블 실패 — {e}"),
            }
            tt.pending = false;
            tt.step += 1;
            if tt.step >= TURNTABLE_SHOTS.len() {
                self.turntable = None;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
            let (_, yaw, pitch, head) = TURNTABLE_SHOTS[tt.step];
            if head {
                self.view3d.focus_head_angle(yaw, pitch);
            } else {
                self.view3d.set_view_angle(yaw, pitch);
            }
            tt.wait = 4;
            return;
        }
        // 첫 샷 준비 시점
        if tt.step == 0 && tt.wait == 22 {
            let (_, yaw, pitch, head) = TURNTABLE_SHOTS[0];
            if head {
                self.view3d.focus_head_angle(yaw, pitch);
            } else {
                self.view3d.set_view_angle(yaw, pitch);
            }
        }
        if tt.wait > 0 {
            tt.wait -= 1;
            return;
        }
        tt.pending = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
    }
}

/// 이미 빌드된 최신 시트 PNG 가 원본보다 새것이면 즉시 잘라 읽어 뷰어 시작·전환을 0.1초로 단축한다.
fn try_load_cached_sheet(
    ctx: &egui::Context,
    path: &Path,
    doc: &Document,
    source_modified: Option<SystemTime>,
) -> Option<Loaded> {
    let sheet = doc.sheet.as_ref()?;
    let output = doc.output.as_ref()?;
    let png_path = path.parent().unwrap_or(Path::new("")).join(&output.image);
    let png_mod = std::fs::metadata(&png_path)
        .and_then(|m| m.modified())
        .ok()?;
    if let Some(src_mod) = source_modified
        && png_mod < src_mod
    {
        return None;
    }
    let bytes = std::fs::read(&png_path).ok()?;
    let composite_rgba = export::decode_png(&bytes).ok()?;
    let (cw, ch) = doc.cell;
    if cw == 0
        || ch == 0
        || composite_rgba.width != sheet.columns() * cw
        || composite_rgba.height != sheet.rows() * ch
    {
        return None;
    }

    let key = path.display().to_string();
    let (mut images, mut ghosts, mut rgba) = (HashMap::new(), HashMap::new(), HashMap::new());
    for (k, clip) in sheet.clips.iter().enumerate() {
        for (d, row) in clip.rows.iter().enumerate() {
            let sy = (sheet.clip_row(k) + d as u32) * ch;
            for (col, name) in row.iter().enumerate() {
                if rgba.contains_key(name) {
                    continue;
                }
                let sx = col as u32 * cw;
                let mut cell = Rgba8::new(cw, ch);
                for y in 0..ch {
                    let src_off =
                        ((sy + y) as usize * composite_rgba.width as usize + sx as usize) * 4;
                    let dst_off = (y as usize * cw as usize) * 4;
                    let len = cw as usize * 4;
                    cell.data[dst_off..dst_off + len]
                        .copy_from_slice(&composite_rgba.data[src_off..src_off + len]);
                }
                images.insert(name.clone(), texture(ctx, &format!("{key}#{name}"), &cell));
                ghosts.insert(
                    name.clone(),
                    texture(ctx, &format!("{key}#{name}~"), &preview::ghost_image(&cell)),
                );
                rgba.insert(name.clone(), cell);
            }
        }
    }
    let composite = Some(texture(ctx, &key, &composite_rgba));
    Some(Loaded {
        doc: doc.clone(),
        images,
        ghosts,
        composite,
        placed: Vec::new(),
        rgba,
        composite_rgba: Some(composite_rgba),
        mode: Mode::Color,
        key,
    })
}

/// 원본을 읽어 텍스처까지 만든다 (최신 빌드 PNG 가 있으면 즉시 로드, 없으면 멀티스레드 병렬 렌더).
fn load(
    ctx: &egui::Context,
    path: &Path,
    source_modified: Option<SystemTime>,
) -> Result<Loaded, String> {
    let doc = parse::parse_file(path).map_err(|e| e.to_string())?;
    if let Some(cached) = try_load_cached_sheet(ctx, path, &doc, source_modified) {
        return Ok(cached);
    }
    let resolved = Resolver::resolve_all_parallel(&doc).map_err(|e| e.to_string())?;
    let key = path.display().to_string();
    let (mut images, mut ghosts, mut rgba) = (HashMap::new(), HashMap::new(), HashMap::new());
    for img in &doc.images {
        let bm = resolved
            .get(&img.name)
            .ok_or_else(|| format!("`{}` 이(가) 없음", img.name))?;
        let pixels = export::bitmap_rgba(bm, &doc.palette);
        images.insert(
            img.name.clone(),
            texture(ctx, &format!("{key}#{}", img.name), &pixels),
        );
        ghosts.insert(
            img.name.clone(),
            texture(
                ctx,
                &format!("{key}#{}~", img.name),
                &preview::ghost_image(&pixels),
            ),
        );
        rgba.insert(img.name.clone(), pixels);
    }
    let (composite_rgba, placed) = match (&doc.sheet, &doc.atlas) {
        // 월드 원본 — 첫 맵 조각을 타일 그림으로, 맵이 없으면 타일셋
        _ if doc.tiles.is_some() => {
            let img = match doc.maps.first() {
                Some(map) => worldcanvas::world::render_map(&doc, map, 1, false),
                None => worldcanvas::world::build_tileset(&doc),
            }
            .map_err(|e| e.to_string())?;
            (Some(img), Vec::new())
        }
        (_, Some(atlas)) => {
            let (img, placed) =
                export::build_atlas_from_map(&doc, atlas, &resolved).map_err(|e| e.to_string())?;
            (Some(img), placed)
        }
        (Some(_), None) => (
            Some(
                export::build_sheet_from_map(&doc, &resolved, |_| true)
                    .map_err(|e| e.to_string())?,
            ),
            Vec::new(),
        ),
        (None, None) => (None, Vec::new()),
    };
    let composite = composite_rgba.as_ref().map(|img| texture(ctx, &key, img));
    Ok(Loaded {
        doc,
        images,
        ghosts,
        composite,
        placed,
        rgba,
        composite_rgba,
        mode: Mode::Color,
        key,
    })
}

fn texture(ctx: &egui::Context, name: &str, img: &Rgba8) -> TextureHandle {
    let color =
        ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.data);
    // 픽셀아트 — 확대해도 뭉개지지 않게 Nearest.
    ctx.load_texture(name, color, TextureOptions::NEAREST)
}

impl eframe::App for Viewer {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let need_load = self
            .sources
            .get(self.selected)
            .is_some_and(|s| s.loaded.is_none() && s.error.is_none());
        if self.last_poll.elapsed() >= POLL || self.frames == 0 || need_load {
            self.last_poll = Instant::now();
            self.rescan();
            self.refresh(&ctx);
            self.view3d.rescan();
            if self.tab == Tab::Model {
                self.view3d.refresh();
            }
        }
        self.tick_clock(ui.input(|i| i.time));
        // 보기 방식이 바뀌었으면 고른 원본의 텍스처를 다시 만든다 (다른 원본은 고를 때)
        let mode = self.mode;
        if let Some(l) = self
            .sources
            .get_mut(self.selected)
            .and_then(|s| s.loaded.as_mut())
        {
            l.set_mode(&ctx, mode);
        }
        if self.auto_tab
            && let Some(doc) = self
                .sources
                .get(self.selected)
                .and_then(|s| s.loaded.as_ref())
                .map(|l| &l.doc)
        {
            self.tab = if doc.sheet.is_some() {
                Tab::Anim
            } else {
                Tab::Sheet
            };
            self.auto_tab = false;
        }

        let busy = self.chat.poll();
        let clean_model = self.clean && self.tab == Tab::Model;
        if !clean_model {
            egui::Panel::top("toolbar").show(ui, |ui| self.toolbar(ui));
            egui::Panel::left("sources")
                .default_size(190.0)
                .show(ui, |ui| self.source_list(ui));
            egui::Panel::right("chat")
                .default_size(340.0)
                .min_size(240.0)
                .show(ui, |ui| self.chat.ui(ui));
            egui::Panel::bottom("prompt").show(ui, |ui| self.chat.input_ui(ui));
        }
        let central = if clean_model {
            egui::CentralPanel::default().frame(egui::Frame::NONE)
        } else {
            egui::CentralPanel::default_margins()
        };
        central.show(ui, |ui| {
            if self.tab == Tab::Model {
                let bg = match self.background {
                    Background::White => [1.0, 1.0, 1.0, 1.0],
                    Background::Light => [0.85, 0.86, 0.89, 1.0],
                    _ => [0.12, 0.13, 0.16, 1.0],
                };
                self.view3d.content(ui, bg, clean_model);
            } else {
                self.content(ui);
            }
        });

        self.handle_screenshot(&ctx);
        self.handle_turntable(&ctx);
        self.handle_annotation(&ctx);
        self.handle_history(&ctx);
        let generating = self.handle_imagegen(&ctx);
        // 재생 중이 아니어도 파일 감시는 계속한다.
        if self.playing
            || self.screenshot.is_some()
            || self.turntable.is_some()
            || self.annotation.is_some()
            || self.hist.scoring.is_some()
            || self.hist.thumb.is_some()
            || self.hist.thumb_pending.is_some()
            || generating
            || busy
        {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(POLL);
        }
    }
}

impl Viewer {
    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.tab, Tab::Anim, "애니메이션");
            ui.selectable_value(&mut self.tab, Tab::Sheet, "시트 / 아틀라스");
            ui.selectable_value(&mut self.tab, Tab::Images, "그림");
            ui.selectable_value(&mut self.tab, Tab::Model, "3D 모델");
            ui.separator();
            ui.label("배율");
            ui.add(egui::Slider::new(&mut self.zoom, 1..=16).suffix("x"));
            ui.separator();
            ui.label("배경");
            ui.selectable_value(&mut self.background, Background::Dark, "어두움");
            ui.selectable_value(&mut self.background, Background::Light, "밝음");
            ui.selectable_value(&mut self.background, Background::Checker, "체커");
            ui.separator();
            ui.label("보기");
            ui.selectable_value(&mut self.mode, Mode::Color, "색")
                .on_hover_text("원래 색");
            ui.selectable_value(&mut self.mode, Mode::Value, "명도")
                .on_hover_text("OKLab 명도만 — 덩어리끼리 흑백에서 갈리는가");
            ui.selectable_value(&mut self.mode, Mode::Silhouette, "실루엣")
                .on_hover_text("모양만 — 누군지·어느 방향인지 읽히는가");
            ui.toggle_value(&mut self.onion, "잔상").on_hover_text(
                "애니메이션 탭 — 이전 프레임을 붉은 잔상으로. 무엇이 얼마나 움직이는가",
            );
            ui.separator();
            let label = if self.playing {
                "⏸ 멈춤"
            } else {
                "▶ 재생"
            };
            if ui.button(label).clicked() {
                self.playing = !self.playing;
            }
        });
    }

    fn source_list(&mut self, ui: &mut egui::Ui) {
        ui.heading("원본");
        ui.label(
            egui::RichText::new(self.target.display().to_string())
                .small()
                .weak(),
        );
        ui.separator();
        let mut clicked = None;
        for (i, src) in self.sources.iter().enumerate() {
            let mut text = egui::RichText::new(src.name());
            if src.error.is_some() {
                text = text.color(Color32::from_rgb(0xe0, 0x60, 0x50));
            }
            if ui
                .selectable_label(self.tab != Tab::Model && i == self.selected, text)
                .clicked()
            {
                clicked = Some(i);
            }
        }
        if let Some(i) = clicked {
            self.selected = i;
            self.auto_tab = true;
            if self.tab == Tab::Model {
                self.tab = Tab::Anim;
            }
        }
        if self.sources.is_empty() {
            ui.label("`.canvas` 파일이 없음");
        }
        ui.add_space(12.0);
        ui.heading("3D 모델");
        ui.label(
            egui::RichText::new(self.view3d.dir().display().to_string())
                .small()
                .weak(),
        );
        ui.separator();
        if self.view3d.list_ui(ui, self.tab == Tab::Model) {
            self.tab = Tab::Model;
            self.view3d.refresh();
        }
    }

    fn content(&mut self, ui: &mut egui::Ui) {
        let Some(src) = self.sources.get(self.selected) else {
            return;
        };
        ui.horizontal(|ui| {
            ui.heading(src.name());
            ui.label(
                egui::RichText::new(src.path.display().to_string())
                    .small()
                    .weak(),
            );
        });
        if let Some(err) = &src.error {
            ui.colored_label(Color32::from_rgb(0xe0, 0x60, 0x50), format!("오류: {err}"));
            if src.loaded.is_some() {
                ui.label(egui::RichText::new("마지막으로 읽은 그림을 보여 준다").weak());
            }
        }
        let Some(loaded) = &src.loaded else {
            return;
        };
        let doc = &loaded.doc;
        ui.label(summary(doc));
        ui.separator();

        let tab = self.tab;
        let (zoom, bg, clock, onion) = (self.zoom as f32, self.background, self.clock, self.onion);
        egui::ScrollArea::both()
            .auto_shrink([false, false])
            .show(ui, |ui| match tab {
                Tab::Anim => anim_tab(ui, loaded, zoom, bg, clock, onion),
                Tab::Sheet => sheet_tab(ui, loaded, zoom, bg),
                Tab::Images | Tab::Model => images_tab(ui, loaded, zoom, bg),
            });
    }
}

fn summary(doc: &Document) -> String {
    let frames = doc
        .images
        .iter()
        .filter(|i| i.kind == ImageKind::Frame)
        .count();
    let mut s = format!(
        "색 {} · 프레임 {frames} · 부품 {}",
        doc.palette.len(),
        doc.images.len() - frames
    );
    if doc.cell.0 > 0 {
        s += &format!(" · 칸 {}x{}", doc.cell.0, doc.cell.1);
    }
    if let Some(sheet) = &doc.sheet {
        s += &format!(" · 방향 {}", sheet.directions);
        if let Some(ppm) = sheet.pixels_per_meter {
            s += &format!(" · {ppm}px/m");
        }
    }
    s
}

/// 방향 이름 — 엔진 순서(0 = 동, 반시계).
fn direction_label(d: usize, n: u32) -> String {
    match n {
        4 => ["동", "북", "서", "남"][d].to_owned(),
        8 => ["동", "북동", "북", "북서", "서", "남서", "남", "남동"][d].to_owned(),
        _ => format!("방향 {d}"),
    }
}

fn anim_tab(
    ui: &mut egui::Ui,
    loaded: &Loaded,
    zoom: f32,
    bg: Background,
    clock: f64,
    onion: bool,
) {
    let doc = &loaded.doc;
    let Some(sheet) = &doc.sheet else {
        ui.label("sheet 블록이 없어 애니메이션이 없음 — 시트 / 아틀라스 탭을 볼 것");
        return;
    };
    for clip in &sheet.clips {
        let frames = clip.frames().max(1);
        let step = (clock * 1000.0 / clip.frame_ms as f64) as u64;
        let index = if clip.looping {
            step % u64::from(frames)
        } else {
            step.min(u64::from(frames) - 1)
        } as usize;
        let mode = if clip.looping { "반복" } else { "한 번" };
        ui.label(
            egui::RichText::new(format!(
                "{} — {frames}프레임 × {}ms, {mode}  (지금 {})",
                clip.state,
                clip.frame_ms,
                index + 1
            ))
            .strong(),
        );
        ui.horizontal(|ui| {
            for (d, row) in clip.rows.iter().enumerate() {
                ui.vertical(|ui| {
                    if let Some(tex) = row.get(index).and_then(|n| loaded.images.get(n)) {
                        // 잔상 — 같은 행의 이전 프레임 (첫 프레임은 마지막 프레임)
                        let ghost = (onion && row.len() > 1)
                            .then(|| &row[(index + row.len() - 1) % row.len()])
                            .and_then(|n| loaded.ghosts.get(n));
                        show_over(ui, tex, ghost, zoom, bg);
                    }
                    ui.label(direction_label(d, sheet.directions));
                });
            }
        });
        ui.add_space(10.0);
    }
}

fn sheet_tab(ui: &mut egui::Ui, loaded: &Loaded, zoom: f32, bg: Background) {
    let Some(tex) = &loaded.composite else {
        ui.label("sheet 도 atlas 도 없음 — 그림 탭을 볼 것");
        return;
    };
    let rect = show(ui, tex, zoom, bg);
    // 아틀라스는 그림 경계와 이름을 겹쳐 보여 준다.
    let painter = ui.painter_at(rect);
    for p in &loaded.placed {
        let r = Rect::from_min_size(
            rect.min + Vec2::new(p.x as f32, p.y as f32) * zoom,
            Vec2::new(p.w as f32, p.h as f32) * zoom,
        );
        painter.rect_stroke(
            r,
            0.0,
            egui::Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 220, 90, 160)),
            egui::StrokeKind::Inside,
        );
    }
    if !loaded.placed.is_empty() {
        ui.add_space(8.0);
        ui.label(egui::RichText::new("픽셀 사각형 (x, y, 폭, 높이) — terrain.ron 의 px").strong());
        for p in &loaded.placed {
            ui.monospace(format!("{}: ({}, {}, {}, {})", p.name, p.x, p.y, p.w, p.h));
        }
    }
}

fn images_tab(ui: &mut egui::Ui, loaded: &Loaded, zoom: f32, bg: Background) {
    ui.horizontal_wrapped(|ui| {
        for img in &loaded.doc.images {
            let Some(tex) = loaded.images.get(&img.name) else {
                continue;
            };
            ui.vertical(|ui| {
                show(ui, tex, zoom, bg);
                let kind = match img.kind {
                    ImageKind::Frame => "",
                    ImageKind::Part => " (부품)",
                };
                ui.label(format!("{}{kind}", img.name));
            });
        }
    });
}

/// 텍스처를 배율대로 배경 위에 그린다. 그린 자리를 돌려준다.
fn show(ui: &mut egui::Ui, tex: &TextureHandle, zoom: f32, bg: Background) -> Rect {
    show_over(ui, tex, None, zoom, bg)
}

/// [`show`] — 배경과 그림 사이에 잔상(`ghost`)을 깐다.
fn show_over(
    ui: &mut egui::Ui,
    tex: &TextureHandle,
    ghost: Option<&TextureHandle>,
    zoom: f32,
    bg: Background,
) -> Rect {
    let size = tex.size_vec2() * zoom;
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);
    match bg {
        Background::Dark => {
            painter.rect_filled(rect, 0.0, Color32::from_rgb(0x4a, 0x50, 0x60));
        }
        Background::Light => {
            painter.rect_filled(rect, 0.0, Color32::from_rgb(0xd8, 0xdc, 0xe2));
        }
        Background::White => {
            painter.rect_filled(rect, 0.0, Color32::WHITE);
        }
        Background::Checker => {
            let cell = 8.0;
            painter.rect_filled(rect, 0.0, Color32::from_rgb(0x9a, 0x9a, 0x9a));
            let (cols, rows) = ((size.x / cell).ceil() as i32, (size.y / cell).ceil() as i32);
            for y in 0..rows {
                for x in 0..cols {
                    if (x + y) % 2 == 0 {
                        let r = Rect::from_min_size(
                            rect.min + Vec2::new(x as f32, y as f32) * cell,
                            Vec2::splat(cell),
                        )
                        .intersect(rect);
                        painter.rect_filled(r, 0.0, Color32::from_rgb(0xc8, 0xc8, 0xc8));
                    }
                }
            }
        }
    }
    let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    if let Some(g) = ghost {
        painter.image(g.id(), rect, uv, Color32::WHITE);
    }
    painter.image(tex.id(), rect, uv, Color32::WHITE);
    rect
}

/// 주석 보내기·변경 기록 썸네일이 요청한 캡처인가 — 자동 확인용 캡처는 이것을 건너뛴다.
fn is_annotation_shot(user_data: &egui::UserData) -> bool {
    user_data
        .data
        .as_ref()
        .is_some_and(|d| {
            d.is::<view3d::AnnotationShot>() || d.is::<HistoryShot>() || d.is::<GenShot>()
        })
}
