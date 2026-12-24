//! UI 파일 형식 — 테마(`ui/theme.ron`), 화면(`ui/<이름>.ui.ron`), 부품(`ui/parts/<이름>.ui.ron`).
//!
//! 모든 저장은 결정적이고 LF(`\n`) 줄바꿈을 고정한다.
//! 읽을 때 버전·구조·범위를 검사해 한국어 오류로 알린다.

use std::collections::{BTreeMap, BTreeSet};

use nexus_core::Vec2;
use serde::{Deserialize, Serialize};

use crate::catalog::{Catalog, Value};
use crate::check::{self, CheckReport};
use crate::error::UiError;
use crate::skin::{DefaultSkins, Skin, SkinRole, SkinSet};
use crate::template;

/// UI 파일 형식 버전.
pub const FORMAT_VERSION: u32 = 1;

/// 위젯 트리 최대 깊이 (재귀 부품 포함).
pub const MAX_DEPTH: usize = 8;

/// 프로젝트 폴더 기준 UI 하위 경로 규약 (요구사항 4.1).
pub const UI_DIR: &str = "ui";
pub const PARTS_SUBDIR: &str = "parts";
pub const IMAGES_SUBDIR: &str = "images";
pub const THEME_FILE: &str = "ui/theme.ron";
pub const SCREEN_EXT: &str = ".ui.ron";

/// 결정적 RON 직렬화 설정 (LF 고정).
fn pretty_config() -> ron::ser::PrettyConfig {
    ron::ser::PrettyConfig::new()
        .new_line("\n")
        .indentor("    ")
        .struct_names(false)
        .depth_limit(64)
}

// ─────────────────────────────────────────────────────────────────────────────
// 테마 (`ui/theme.ron`)
// ─────────────────────────────────────────────────────────────────────────────

/// UI 글꼴 설정.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FontConfig {
    /// 기본 글자 크기 (UI 픽셀).
    pub size: u32,
    /// 폰트 파일 경로 후보 (앞에서부터 찾는다). 비면 OS 기본 한글 폰트 후보를 쓴다.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<String>,
}

impl Default for FontConfig {
    fn default() -> Self {
        Self {
            size: 16,
            candidates: Vec::new(),
        }
    }
}

/// 게임 전체 기본 색과 칸 크기. 색은 sRGB `(r, g, b, a)` 0..1.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Style {
    /// 기본 글자 색.
    pub text: [f32; 4],
    /// 보조 글자 색.
    pub text_dim: [f32; 4],
    /// 비활성 글자 색.
    pub text_off: [f32; 4],
    /// 글자 그림자 색 (알파 0 이면 끔).
    pub text_shadow: [f32; 4],
    /// 패널 바탕 · 테두리 · 그림 곱셈 색.
    pub panel_back: [f32; 4],
    pub panel_edge: [f32; 4],
    pub panel_tint: [f32; 4],
    /// 막대 바탕 · 테두리.
    pub bar_back: [f32; 4],
    pub bar_edge: [f32; 4],
    /// 격자 칸 바탕 · 테두리 · 선택.
    pub slot_back: [f32; 4],
    pub slot_edge: [f32; 4],
    pub slot_selected: [f32; 4],
    /// 목록 줄 마우스 올림 · 선택.
    pub row_hover: [f32; 4],
    pub row_selected: [f32; 4],
    /// 버튼 바탕 · 올림 · 눌림 · 테두리.
    pub button_back: [f32; 4],
    pub button_hover: [f32; 4],
    pub button_press: [f32; 4],
    pub button_edge: [f32; 4],
    /// 모달 화면 뒤 어두운 덮개.
    pub backdrop: [f32; 4],
    /// 조준점 기본 색 · 명중 색.
    pub crosshair: [f32; 4],
    pub crosshair_hit: [f32; 4],
    /// 격자 기본 칸 크기 · 간격 (UI 픽셀).
    pub grid_cell: f32,
    pub grid_gap: f32,
    /// 기본 외곽선 두께 (UI 픽셀 — 코믹 잉크 화풍은 굵게).
    pub border_width: f32,
}

impl Default for Style {
    fn default() -> Self {
        // HyperTrigger 코믹 잉크 화풍에 어울리는 굵은 검은 테두리 + 또렷한 색
        Self {
            text: [0.97, 0.96, 0.92, 1.0],
            text_dim: [0.76, 0.78, 0.82, 1.0],
            text_off: [0.46, 0.48, 0.52, 1.0],
            text_shadow: [0.04, 0.04, 0.06, 0.85],
            panel_back: [0.10, 0.11, 0.15, 0.90],
            panel_edge: [0.03, 0.03, 0.04, 1.0],
            panel_tint: [1.0, 1.0, 1.0, 1.0],
            bar_back: [0.08, 0.08, 0.10, 0.92],
            bar_edge: [0.03, 0.03, 0.04, 1.0],
            slot_back: [0.12, 0.13, 0.18, 0.90],
            slot_edge: [0.03, 0.03, 0.04, 1.0],
            slot_selected: [0.98, 0.78, 0.18, 1.0],
            row_hover: [0.22, 0.25, 0.34, 0.90],
            row_selected: [0.98, 0.78, 0.18, 0.28],
            button_back: [0.15, 0.17, 0.23, 0.95],
            button_hover: [0.98, 0.78, 0.18, 0.96],
            button_press: [0.85, 0.52, 0.12, 0.98],
            button_edge: [0.03, 0.03, 0.04, 1.0],
            backdrop: [0.02, 0.02, 0.04, 0.62],
            crosshair: [0.98, 0.98, 0.95, 0.95],
            crosshair_hit: [1.0, 0.26, 0.22, 1.0],
            grid_cell: 40.0,
            grid_gap: 6.0,
            border_width: 2.0,
        }
    }
}

impl Style {
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// 편집기용 색 항목 `(키, 한국어 이름, 가변 참조)`.
    pub fn colors_mut(&mut self) -> [(&'static str, &'static str, &mut [f32; 4]); 21] {
        [
            ("text", "글자", &mut self.text),
            ("text_dim", "보조 글자", &mut self.text_dim),
            ("text_off", "꺼진 글자", &mut self.text_off),
            ("text_shadow", "글자 그림자", &mut self.text_shadow),
            ("panel_back", "패널 바탕", &mut self.panel_back),
            ("panel_edge", "패널 테두리", &mut self.panel_edge),
            ("panel_tint", "패널 그림 색", &mut self.panel_tint),
            ("bar_back", "막대 바탕", &mut self.bar_back),
            ("bar_edge", "막대 테두리", &mut self.bar_edge),
            ("slot_back", "칸 바탕", &mut self.slot_back),
            ("slot_edge", "칸 테두리", &mut self.slot_edge),
            ("slot_selected", "고른 칸 강조", &mut self.slot_selected),
            ("row_hover", "목록 줄 올림", &mut self.row_hover),
            ("row_selected", "목록 줄 선택", &mut self.row_selected),
            ("button_back", "버튼 바탕", &mut self.button_back),
            ("button_hover", "버튼 올림", &mut self.button_hover),
            ("button_press", "버튼 눌림", &mut self.button_press),
            ("button_edge", "버튼 테두리", &mut self.button_edge),
            ("backdrop", "모달 뒤 덮개", &mut self.backdrop),
            ("crosshair", "조준점", &mut self.crosshair),
            ("crosshair_hit", "조준점 명중", &mut self.crosshair_hit),
        ]
    }

    /// 편집기용 크기 항목 `(키, 한국어 이름, 가변 참조)`.
    pub fn sizes_mut(&mut self) -> [(&'static str, &'static str, &mut f32); 3] {
        [
            ("grid_cell", "격자 칸 크기", &mut self.grid_cell),
            ("grid_gap", "격자 칸 사이", &mut self.grid_gap),
            ("border_width", "외곽선 두께", &mut self.border_width),
        ]
    }
}

/// UI 테마 파일 (`ui/theme.ron`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Theme {
    pub version: u32,
    /// UI 확대 배율 (정수 1 이상).
    pub scale: u32,
    #[serde(default)]
    pub font: FontConfig,
    #[serde(default, skip_serializing_if = "Style::is_default")]
    pub style: Style,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub skins: BTreeMap<String, Skin>,
    #[serde(default, skip_serializing_if = "DefaultSkins::is_default")]
    pub default_skins: DefaultSkins,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            version: FORMAT_VERSION,
            scale: 1,
            font: FontConfig::default(),
            style: Style::default(),
            skins: BTreeMap::new(),
            default_skins: DefaultSkins::default(),
        }
    }
}

impl Theme {
    /// RON 문자열에서 테마를 읽고 검사한다.
    pub fn from_ron(text: &str) -> Result<Self, UiError> {
        let theme: Self =
            ron::from_str(text).map_err(|e| UiError::Format(format!("테마 RON: {e}")))?;
        if theme.version != FORMAT_VERSION {
            return Err(UiError::UnsupportedVersion {
                found: theme.version,
                expected: FORMAT_VERSION,
            });
        }
        if theme.scale == 0 {
            return Err(UiError::Invalid(String::from(
                "scale 은 1 이상의 정수여야 합니다",
            )));
        }
        if theme.font.size == 0 || theme.font.size > 128 {
            return Err(UiError::Invalid(format!(
                "font.size({}) 는 1~128 범위여야 합니다",
                theme.font.size
            )));
        }
        Ok(theme)
    }

    /// 결정적 RON 문자열(LF)로 직렬화한다.
    #[must_use]
    pub fn to_ron(&self) -> String {
        let body = ron::ser::to_string_pretty(self, pretty_config()).expect("테마 직렬화 실패");
        format!("// HyperTrigger UI 테마 (ui/theme.ron)\n{body}\n")
    }

    /// 스킨 묶음을 꺼낸다.
    #[must_use]
    pub fn skin_set(&self) -> SkinSet {
        SkinSet {
            skins: self.skins.clone(),
            defaults: self.default_skins.clone(),
        }
    }

    /// 스킨 묶음을 적용한다.
    pub fn apply_skin_set(&mut self, set: &SkinSet) {
        self.skins.clone_from(&set.skins);
        self.default_skins.clone_from(&set.defaults);
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 화면 (`ui/<이름>.ui.ron`) · 부품 (`ui/parts/<이름>.ui.ron`)
// ─────────────────────────────────────────────────────────────────────────────

/// 화면이 열릴 때의 전환 효과.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transition {
    pub kind: TransitionKind,
    #[serde(default = "default_transition_ms")]
    pub ms: u32,
}

fn default_transition_ms() -> u32 {
    180
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransitionKind {
    #[default]
    Fade,
    Slide,
    Pop,
}

impl TransitionKind {
    pub const ALL: [Self; 3] = [Self::Fade, Self::Slide, Self::Pop];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Fade => "서서히 (Fade)",
            Self::Slide => "미끄러짐 (Slide)",
            Self::Pop => "튀어나옴 (Pop)",
        }
    }
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_false(b: &bool) -> bool {
    !*b
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero_i32(v: &i32) -> bool {
    *v == 0
}

fn default_one() -> f32 {
    1.0
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_one(v: &f32) -> bool {
    (*v - 1.0).abs() < 1e-6
}

fn default_white() -> (f32, f32, f32, f32) {
    (1.0, 1.0, 1.0, 1.0)
}

fn is_white(c: &(f32, f32, f32, f32)) -> bool {
    *c == default_white()
}

/// 화면 한 장(또는 부품 한 개) = 위젯 트리.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Screen {
    pub version: u32,
    /// 사람이 읽는 화면 이름.
    pub name: String,
    /// 열릴 때 전환 효과.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<Transition>,
    /// `true` 면 이 화면 뒤쪽 화면의 클릭을 막는다.
    #[serde(default, skip_serializing_if = "is_false")]
    pub modal: bool,
    /// `true` 면 이 화면이 열려 있는 동안 시뮬레이션을 멈추라고 엔진에 알린다.
    #[serde(default, skip_serializing_if = "is_false")]
    pub pause: bool,
    /// `true` 면 마우스 잠금을 풀어 커서를 보이게 하라고 엔진에 알린다.
    #[serde(default, skip_serializing_if = "is_false")]
    pub cursor: bool,
    /// 최상위 위젯 목록 (앞이 아래, 뒤가 위에 그려진다).
    pub widgets: Vec<Widget>,
}

impl Screen {
    /// 빈 화면을 만든다.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            version: FORMAT_VERSION,
            name: name.into(),
            transition: None,
            modal: false,
            pause: false,
            cursor: false,
            widgets: Vec::new(),
        }
    }

    /// RON 문자열에서 화면을 읽고 구조 검사한다.
    pub fn from_ron(text: &str) -> Result<Self, UiError> {
        let screen: Self =
            ron::from_str(text).map_err(|e| UiError::Format(format!("화면 RON: {e}")))?;
        screen.validate_structure()?;
        Ok(screen)
    }

    /// 결정적 RON 문자열(LF)로 직렬화한다.
    #[must_use]
    pub fn to_ron(&self) -> String {
        let body = ron::ser::to_string_pretty(self, pretty_config()).expect("화면 직렬화 실패");
        format!("// HyperTrigger UI 화면 (*.ui.ron)\n{body}\n")
    }

    /// 파일 형식·구조 자체의 유효성만 검사한다 (카탈로그 없이).
    pub fn validate_structure(&self) -> Result<(), UiError> {
        if self.version != FORMAT_VERSION {
            return Err(UiError::UnsupportedVersion {
                found: self.version,
                expected: FORMAT_VERSION,
            });
        }
        if self.name.trim().is_empty() {
            return Err(UiError::Invalid(String::from("화면 이름이 비어 있습니다")));
        }
        let mut seen = BTreeSet::new();
        validate_widgets(&self.widgets, 0, &mut seen)?;
        Ok(())
    }

    /// 바인딩 카탈로그 기준으로 화면을 검사한다 (요구사항 6).
    #[must_use]
    pub fn check(&self, catalog: &Catalog) -> CheckReport {
        check::check_screen(&self.name, self, catalog, None, None)
    }

    /// 이 화면이 내보낼 수 있는 모든 이벤트 이름 목록 (중복 제거, 정렬).
    #[must_use]
    pub fn events(&self) -> Vec<String> {
        let mut set = BTreeSet::new();
        collect_events(&self.widgets, &mut set);
        set.into_iter().collect()
    }

    /// 이 화면이 참조하는 모든 부품 이름 목록 (중복 제거, 정렬).
    #[must_use]
    pub fn used_parts(&self) -> Vec<String> {
        let mut set = BTreeSet::new();
        collect_parts(&self.widgets, &mut set);
        set.into_iter().collect()
    }
}

fn collect_events(widgets: &[Widget], out: &mut BTreeSet<String>) {
    for w in widgets {
        match &w.kind {
            WidgetKind::Button { event, .. } if !event.trim().is_empty() => {
                out.insert(event.clone());
            }
            WidgetKind::List {
                event: Some(ev), ..
            }
            | WidgetKind::Grid {
                event: Some(ev), ..
            } if !ev.trim().is_empty() => {
                out.insert(ev.clone());
            }
            _ => {}
        }
        collect_events(&w.children, out);
    }
}

fn collect_parts(widgets: &[Widget], out: &mut BTreeSet<String>) {
    for w in widgets {
        match &w.kind {
            WidgetKind::Part { name } if !name.trim().is_empty() => {
                out.insert(name.clone());
            }
            WidgetKind::List { item_part, .. } if !item_part.trim().is_empty() => {
                out.insert(item_part.clone());
            }
            WidgetKind::Grid {
                item_part: Some(part),
                ..
            } if !part.trim().is_empty() => {
                out.insert(part.clone());
            }
            _ => {}
        }
        collect_parts(&w.children, out);
    }
}

fn validate_widgets<'a>(
    widgets: &'a [Widget],
    depth: usize,
    seen: &mut BTreeSet<&'a str>,
) -> Result<(), UiError> {
    if depth > MAX_DEPTH {
        return Err(UiError::Invalid(format!(
            "위젯 트리가 최대 깊이({MAX_DEPTH})를 넘었습니다"
        )));
    }
    for w in widgets {
        if w.id.trim().is_empty() {
            return Err(UiError::Invalid(String::from("위젯 id 가 비어 있습니다")));
        }
        if !seen.insert(w.id.as_str()) {
            return Err(UiError::Invalid(format!(
                "위젯 id '{}' 가 한 화면 안에서 중복됩니다",
                w.id
            )));
        }
        if let Some((sw, sh)) = w.size
            && (sw == 0 || sh == 0)
        {
            return Err(UiError::Invalid(format!(
                "'{}': 크기({sw}, {sh})는 1 이상이어야 합니다",
                w.id
            )));
        }
        match &w.kind {
            WidgetKind::Text { format, scale, .. } | WidgetKind::Paragraph { format, scale } => {
                template::parse_placeholders(format)
                    .map_err(|e| UiError::Invalid(format!("'{}': {e}", w.id)))?;
                if !scale.is_finite() || *scale <= 0.0 || *scale > 10.0 {
                    return Err(UiError::Invalid(format!(
                        "'{}': 글자 배율({scale})은 0 초과 10 이하 여야 합니다",
                        w.id
                    )));
                }
            }
            WidgetKind::Fill { color, .. } => {
                check_rgba(&w.id, *color)?;
            }
            WidgetKind::Bar { color, .. } => {
                check_rgba(&w.id, *color)?;
            }
            WidgetKind::Image { tint, region, .. } => {
                check_rgba(&w.id, *tint)?;
                if let Some((_, _, rw, rh)) = region
                    && (*rw == 0 || *rh == 0)
                {
                    return Err(UiError::Invalid(format!(
                        "'{}': 그림 영역(region) 크기가 0 입니다",
                        w.id
                    )));
                }
            }
            WidgetKind::List { row_height, .. } => {
                if *row_height == 0 {
                    return Err(UiError::Invalid(format!(
                        "'{}': 목록 줄 높이(row_height)는 1 이상이어야 합니다",
                        w.id
                    )));
                }
            }
            WidgetKind::Grid {
                columns, cell_size, ..
            } => {
                if *columns == 0 || *cell_size == 0 {
                    return Err(UiError::Invalid(format!(
                        "'{}': 격자 열 수와 칸 크기는 1 이상이어야 합니다",
                        w.id
                    )));
                }
            }
            WidgetKind::Crosshair {
                color,
                hit_color,
                thickness,
                length,
                ..
            } => {
                check_rgba(&w.id, *color)?;
                check_rgba(&w.id, *hit_color)?;
                if !thickness.is_finite()
                    || *thickness <= 0.0
                    || !length.is_finite()
                    || *length <= 0.0
                {
                    return Err(UiError::Invalid(format!(
                        "'{}': 조준점 굵기와 길이는 0 보다 커야 합니다",
                        w.id
                    )));
                }
            }
            WidgetKind::Panel { .. } | WidgetKind::Button { .. } | WidgetKind::Part { .. } => {}
        }
        validate_widgets(&w.children, depth + 1, seen)?;
    }
    Ok(())
}

fn check_rgba(id: &str, c: (f32, f32, f32, f32)) -> Result<(), UiError> {
    let vals = [c.0, c.1, c.2, c.3];
    if vals
        .iter()
        .any(|v| !v.is_finite() || !(0.0..=1.0).contains(v))
    {
        return Err(UiError::Invalid(format!(
            "'{id}': 색 값은 0.0~1.0 범위여야 합니다"
        )));
    }
    Ok(())
}

// ─────────────────────────────────────────────────────────────────────────────
// 위젯
// ─────────────────────────────────────────────────────────────────────────────

/// 위젯 하나만의 색 덮어쓰기.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WidgetStyle {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<[f32; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub back: Option<[f32; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edge: Option<[f32; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hover: Option<[f32; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub press: Option<[f32; 4]>,
}

impl WidgetStyle {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    #[must_use]
    pub fn apply(&self, mut s: Style) -> Style {
        if let Some(c) = self.text {
            s.text = c;
        }
        if let Some(c) = self.back {
            s.panel_back = c;
            s.button_back = c;
            s.slot_back = c;
            s.bar_back = c;
        }
        if let Some(c) = self.edge {
            s.panel_edge = c;
            s.button_edge = c;
            s.slot_edge = c;
            s.bar_edge = c;
        }
        if let Some(c) = self.hover {
            s.button_hover = c;
            s.row_hover = c;
        }
        if let Some(c) = self.press {
            s.button_press = c;
        }
        s
    }

    pub fn slots_mut(&mut self) -> [(&'static str, &'static str, &mut Option<[f32; 4]>); 5] {
        [
            ("text", "글자", &mut self.text),
            ("back", "바탕", &mut self.back),
            ("edge", "테두리", &mut self.edge),
            ("hover", "마우스 올림", &mut self.hover),
            ("press", "눌림", &mut self.press),
        ]
    }
}

/// 위젯 앵커 — 9방향 + 부모에 맞춰 늘이기([`Anchor::Stretch`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Anchor {
    #[default]
    TopLeft,
    Top,
    TopRight,
    Left,
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
    /// 부모 사각형 전체를 채운다 (`pos` 는 좌우·상하 안쪽 여백).
    Stretch,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Start,
    Mid,
    End,
}

impl Anchor {
    /// 9방향 앵커 (3×3 격자 순서).
    pub const NINE: [Self; 9] = [
        Self::TopLeft,
        Self::Top,
        Self::TopRight,
        Self::Left,
        Self::Center,
        Self::Right,
        Self::BottomLeft,
        Self::Bottom,
        Self::BottomRight,
    ];

    /// 늘이기 포함 전체 10가지.
    pub const ALL: [Self; 10] = [
        Self::TopLeft,
        Self::Top,
        Self::TopRight,
        Self::Left,
        Self::Center,
        Self::Right,
        Self::BottomLeft,
        Self::Bottom,
        Self::BottomRight,
        Self::Stretch,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::TopLeft => "왼쪽 위",
            Self::Top => "위 가운데",
            Self::TopRight => "오른쪽 위",
            Self::Left => "왼쪽 가운데",
            Self::Center => "가운데",
            Self::Right => "오른쪽 가운데",
            Self::BottomLeft => "왼쪽 아래",
            Self::Bottom => "아래 가운데",
            Self::BottomRight => "오른쪽 아래",
            Self::Stretch => "늘이기 (가득)",
        }
    }

    fn horizontal(self) -> Side {
        match self {
            Self::TopLeft | Self::Left | Self::BottomLeft | Self::Stretch => Side::Start,
            Self::Top | Self::Center | Self::Bottom => Side::Mid,
            Self::TopRight | Self::Right | Self::BottomRight => Side::End,
        }
    }

    fn vertical(self) -> Side {
        match self {
            Self::TopLeft | Self::Top | Self::TopRight | Self::Stretch => Side::Start,
            Self::Left | Self::Center | Self::Right => Side::Mid,
            Self::BottomLeft | Self::Bottom | Self::BottomRight => Side::End,
        }
    }

    /// 부모 사각형 안에서 위젯의 왼쪽 위 좌표(화면 픽셀)를 계산한다.
    #[must_use]
    pub fn origin(self, parent: Rect, pos: (f32, f32), size: (f32, f32)) -> Vec2 {
        let along = |side: Side, start: f32, room: f32, len: f32, offset: f32| match side {
            Side::Start => start + offset,
            Side::Mid => start + (room - len) * 0.5 + offset,
            Side::End => start + room - len + offset,
        };
        Vec2::new(
            along(self.horizontal(), parent.x, parent.w, size.0, pos.0),
            along(self.vertical(), parent.y, parent.h, size.1, pos.1),
        )
    }
}

/// 화면 사각형 (좌상단 원점, 화면 픽셀).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    #[must_use]
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    #[must_use]
    pub fn center(self) -> Vec2 {
        Vec2::new(self.x + self.w * 0.5, self.y + self.h * 0.5)
    }

    #[must_use]
    pub fn size(self) -> Vec2 {
        Vec2::new(self.w, self.h)
    }

    #[must_use]
    pub fn grow(self, d: f32) -> Self {
        Self::new(
            self.x - d,
            self.y - d,
            (self.w + d * 2.0).max(0.0),
            (self.h + d * 2.0).max(0.0),
        )
    }

    #[must_use]
    pub fn contains(self, p: Vec2) -> bool {
        p.x >= self.x && p.x <= self.x + self.w && p.y >= self.y && p.y <= self.y + self.h
    }

    #[must_use]
    pub fn intersects(self, other: Self) -> bool {
        self.x < other.x + other.w
            && self.x + self.w > other.x
            && self.y < other.y + other.h
            && self.y + self.h > other.y
    }
}

/// 자식 자동 정렬 (`stack`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stack {
    pub dir: StackDir,
    #[serde(default, skip_serializing_if = "is_zero_i32")]
    pub gap: i32,
    #[serde(default, skip_serializing_if = "is_zero_i32")]
    pub pad: i32,
    #[serde(default, skip_serializing_if = "StackAlign::is_default")]
    pub align: StackAlign,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StackDir {
    #[default]
    Row,
    Column,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StackAlign {
    #[default]
    Start,
    Center,
    End,
}

impl StackAlign {
    fn is_default(&self) -> bool {
        *self == Self::Start
    }
}

/// 막대 채움 방향.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BarDir {
    #[default]
    LeftToRight,
    RightToLeft,
    BottomToTop,
    TopToBottom,
}

impl BarDir {
    pub const ALL: [Self; 4] = [
        Self::LeftToRight,
        Self::RightToLeft,
        Self::BottomToTop,
        Self::TopToBottom,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::LeftToRight => "왼쪽 → 오른쪽",
            Self::RightToLeft => "오른쪽 → 왼쪽",
            Self::BottomToTop => "아래 → 위",
            Self::TopToBottom => "위 → 아래",
        }
    }

    fn is_default(&self) -> bool {
        *self == Self::LeftToRight
    }
}

/// 한 줄 글자 가로 맞춤.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

impl TextAlign {
    pub const ALL: [Self; 3] = [Self::Left, Self::Center, Self::Right];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Left => "왼쪽",
            Self::Center => "가운데",
            Self::Right => "오른쪽",
        }
    }

    fn is_default(&self) -> bool {
        *self == Self::Left
    }
}

/// 그림 채우기 방식.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageFit {
    /// 위젯 사각형에 꽉 차게 늘인다 (기본).
    #[default]
    Stretch,
    /// 비율을 유지해 사각형 안에 맞춘다 (`pad_color` 가 있으면 남은 띠를 채운다).
    Contain,
}

impl ImageFit {
    pub const ALL: [Self; 2] = [Self::Stretch, Self::Contain];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Stretch => "늘이기",
            Self::Contain => "비율 유지 (맞춤)",
        }
    }

    fn is_default(&self) -> bool {
        *self == Self::Stretch
    }
}

/// 위젯 하나.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Widget {
    /// 한 화면 안에서 유일한 식별자.
    pub id: String,
    pub anchor: Anchor,
    /// 기준점에서의 오프셋 (UI 픽셀, 오른쪽·아래가 +).
    pub pos: (i32, i32),
    /// 크기 (UI 픽셀). `None` 이면 위젯 종류에 따라 자동 계산.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<(u32, u32)>,
    /// 보이기 조건 — 카탈로그 bool 값 이름 (`"reloading"`, `"!scoped"`, `".selected"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show: Option<String>,
    /// 자식 자동 정렬.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack: Option<Stack>,
    /// 이 위젯만의 색 덮어쓰기.
    #[serde(default, skip_serializing_if = "WidgetStyle::is_empty")]
    pub style: WidgetStyle,
    /// 스킨 이름 — `None` 은 테마 기본, `Some("")` 은 색만.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skin: Option<String>,
    pub kind: WidgetKind,
    /// 자식 위젯들.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<Widget>,
}

impl Widget {
    /// 기본값으로 새 위젯을 만든다.
    #[must_use]
    pub fn new(id: impl Into<String>, kind: WidgetKind) -> Self {
        let size = kind.default_size();
        Self {
            id: id.into(),
            anchor: Anchor::TopLeft,
            pos: (0, 0),
            size,
            show: None,
            stack: None,
            style: WidgetStyle::default(),
            skin: None,
            kind,
            children: Vec::new(),
        }
    }
}

/// 게임과 무관한 위젯 종류 (요구사항 4.3).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum WidgetKind {
    /// 창·묶음 컨테이너. `frame: true` 면 테두리·배경(또는 스킨)을 그린다.
    Panel {
        #[serde(default)]
        frame: bool,
    },
    /// 단색 채움. `alpha_value` 에 카탈로그 비율 이름을 적으면 알파에 곱한다 (피격 붉은 화면 등).
    Fill {
        color: (f32, f32, f32, f32),
        #[serde(default, skip_serializing_if = "Option::is_none")]
        alpha_value: Option<String>,
    },
    /// 그림 — 고정 경로(`path`) 또는 카탈로그 `image` 값 이름(`value`).
    Image {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        region: Option<(u32, u32, u32, u32)>,
        #[serde(default, skip_serializing_if = "is_zero_u32")]
        border: u32,
        #[serde(default = "default_white", skip_serializing_if = "is_white")]
        tint: (f32, f32, f32, f32),
        #[serde(default, skip_serializing_if = "ImageFit::is_default")]
        fit: ImageFit,
        /// `fit: Contain` 일 때 남는 여백 띠를 채울 색 (저격 조준경 등).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pad_color: Option<(f32, f32, f32, f32)>,
    },
    /// 한 줄 글자 — `{ammo} / {magazine}`, `{time_left:.0}`, `{.name}`.
    Text {
        format: String,
        #[serde(default = "default_one", skip_serializing_if = "is_one")]
        scale: f32,
        #[serde(default, skip_serializing_if = "TextAlign::is_default")]
        align: TextAlign,
    },
    /// 여러 줄 글자 — 폭에 맞춰 자동 줄바꿈.
    Paragraph {
        format: String,
        #[serde(default = "default_one", skip_serializing_if = "is_one")]
        scale: f32,
    },
    /// 비율 막대 — 카탈로그 `ratio` 값 이름, 방향, 채움 색(또는 스킨).
    Bar {
        value: String,
        #[serde(default, skip_serializing_if = "BarDir::is_default")]
        dir: BarDir,
        color: (f32, f32, f32, f32),
    },
    /// 버튼 — 누르면 `event` + `args` 를 이벤트 큐에 넣는다.
    Button {
        label: String,
        event: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        args: Vec<Value>,
    },
    /// 목록 — 카탈로그 목록 값을 줄 부품(`item_part`)으로 되풀이해 그린다.
    List {
        source: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        item_part: String,
        row_height: u32,
        #[serde(default, skip_serializing_if = "is_zero_i32")]
        gap: i32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        event: Option<String>,
        /// 줄을 눌렀을 때 인자로 넘길 항목 필드 이름 (없으면 줄 번호 0..N).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        arg_field: Option<String>,
        /// 최대 표시 줄 수 (없으면 사각형에 들어가는 만큼).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_items: Option<u32>,
    },
    /// 격자 — 카탈로그 목록 값을 일정한 칸 크기로 늘어놓는다.
    Grid {
        source: String,
        columns: u32,
        cell_size: u32,
        #[serde(default, skip_serializing_if = "is_zero_u32")]
        gap: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        item_part: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        event: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        arg_field: Option<String>,
    },
    /// 조준점 — 벌어짐 비율 값(`spread`)에 따라 네 막대가 벌어지거나 오므라든다.
    Crosshair {
        /// 카탈로그 비율 값 이름 (예: `"aim_ratio"`).
        spread: String,
        /// `true` 면 값이 1 에 가까울수록 오므라든다 (`aim_ratio` 용).
        #[serde(default, skip_serializing_if = "is_false")]
        invert: bool,
        /// 명중 표시 bool 값 이름 (예: `"hit_marker"`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hit: Option<String>,
        #[serde(default = "default_white", skip_serializing_if = "is_white")]
        color: (f32, f32, f32, f32),
        #[serde(default = "default_hit_color")]
        hit_color: (f32, f32, f32, f32),
        #[serde(default = "default_cross_thickness")]
        thickness: f32,
        #[serde(default = "default_cross_length")]
        length: f32,
        #[serde(default = "default_cross_gap")]
        gap: f32,
        #[serde(default, skip_serializing_if = "is_false")]
        dot: bool,
    },
    /// 재사용 부품 — `ui/parts/<name>.ui.ron` 의 위젯 트리를 이 사각형 안에 그린다.
    Part { name: String },
}

fn default_hit_color() -> (f32, f32, f32, f32) {
    (1.0, 0.28, 0.22, 1.0)
}

fn default_cross_thickness() -> f32 {
    2.5
}

fn default_cross_length() -> f32 {
    10.0
}

fn default_cross_gap() -> f32 {
    5.0
}

impl WidgetKind {
    /// 한국어 표시 이름.
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Panel { .. } => "패널",
            Self::Fill { .. } => "색 채움",
            Self::Image { .. } => "그림",
            Self::Text { .. } => "글자",
            Self::Paragraph { .. } => "문단",
            Self::Bar { .. } => "막대",
            Self::Button { .. } => "버튼",
            Self::List { .. } => "목록",
            Self::Grid { .. } => "격자",
            Self::Crosshair { .. } => "조준점",
            Self::Part { .. } => "부품",
        }
    }

    /// 이 위젯 종류가 스킨을 쓰는 역할.
    #[must_use]
    pub const fn skin_role(&self) -> Option<SkinRole> {
        match self {
            Self::Panel { frame: true } => Some(SkinRole::Panel),
            Self::Bar { .. } => Some(SkinRole::Bar),
            Self::Button { .. } => Some(SkinRole::Button),
            Self::List { .. } => Some(SkinRole::Row),
            Self::Grid { .. } => Some(SkinRole::Cell),
            _ => None,
        }
    }

    /// 편집기에서 새로 추가할 때의 기본 크기.
    #[must_use]
    pub const fn default_size(&self) -> Option<(u32, u32)> {
        match self {
            Self::Panel { .. } => Some((220, 120)),
            Self::Fill { .. } => Some((160, 40)),
            Self::Image { .. } => Some((64, 64)),
            Self::Bar { .. } => Some((200, 18)),
            Self::Button { .. } => Some((160, 38)),
            Self::List { .. } => Some((220, 110)),
            Self::Grid { .. } => Some((180, 96)),
            Self::Crosshair { .. } => Some((48, 48)),
            Self::Part { .. } => Some((180, 36)),
            Self::Text { .. } | Self::Paragraph { .. } => None,
        }
    }
}

/// 유효한 화면·부품 파일 이름인지 검사한다 (소문자·숫자·`_`·`-`, 1~48자).
#[must_use]
pub fn valid_screen_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 48
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}
