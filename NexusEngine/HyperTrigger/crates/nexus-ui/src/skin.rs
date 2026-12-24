//! UI 스킨 — 위젯을 단색 사각형 대신 상태별 그림(9분할 지원)으로 그린다.
//!
//! WorldEditor 의 `ui_skin.rs` 를 파일 시스템 없이 일반화해 가져왔다.
//! 내장 생성기([`generate_skin_image`])는 순수 CPU 메모리([`nexus_assets::Image`])만 만든다.

use std::collections::BTreeMap;

use nexus_assets::Image;
use serde::{Deserialize, Serialize};

/// 스킨의 그림 한 칸.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkinImage {
    /// 프로젝트 기준 그림 경로 (예: `"ui/images/comic_button.png"`).
    pub image: String,
    /// 그림의 일부 `(x, y, 너비, 높이)` — 없으면 그림 전체.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<(u32, u32, u32, u32)>,
    /// 늘이지 않는 9-slice 가장자리 (그림 픽셀). 0 이면 통째로 늘인다.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub border: u32,
    /// 그 가장자리를 화면에 몇 UI 픽셀로 그릴지 — 없으면 `border` 그대로.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge: Option<u32>,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(n: &u32) -> bool {
    *n == 0
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero4(v: &(u32, u32, u32, u32)) -> bool {
    *v == (0, 0, 0, 0)
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_false(b: &bool) -> bool {
    !*b
}

/// 스킨 하나 — 역할마다 쓰는 상태 칸이 다르다.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Skin {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub normal: Option<SkinImage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hover: Option<SkinImage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub press: Option<SkinImage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disabled: Option<SkinImage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selected: Option<SkinImage>,
    /// 막대 채움 — 비율만큼 잘라 그린다.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<SkinImage>,
    /// 위에 덮는 테두리 (막대·칸).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame: Option<SkinImage>,
    /// 버튼 글자 색 — 없으면 테마 색.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<[f32; 4]>,
    /// 마우스 올림 글자 색.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_hover: Option<[f32; 4]>,
    /// 막대 채움 안쪽 여백 (UI 픽셀) — 왼·위·오른·아래.
    #[serde(skip_serializing_if = "is_zero4")]
    pub fill_inset: (u32, u32, u32, u32),
    /// 막대 채움에 막대 색을 곱할지 여부.
    #[serde(skip_serializing_if = "is_false")]
    pub tint_fill: bool,
}

impl Skin {
    /// 이 스킨이 참조하는 그림 경로 목록.
    pub fn images(&self) -> impl Iterator<Item = &str> {
        [
            &self.normal,
            &self.hover,
            &self.press,
            &self.disabled,
            &self.selected,
            &self.fill,
            &self.frame,
        ]
        .into_iter()
        .flatten()
        .map(|i| i.image.as_str())
    }
}

/// 위젯이 스킨을 쓰는 역할.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SkinRole {
    Button,
    Bar,
    Cell,
    Panel,
    Row,
}

impl SkinRole {
    pub const ALL: [Self; 5] = [Self::Button, Self::Bar, Self::Cell, Self::Panel, Self::Row];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Button => "버튼",
            Self::Bar => "막대",
            Self::Cell => "격자 칸",
            Self::Panel => "창 테두리",
            Self::Row => "목록 줄",
        }
    }
}

/// 역할별 기본 스킨 — 위젯이 따로 고르지 않으면 이것을 쓴다.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DefaultSkins {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub button: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bar: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cell: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub panel: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row: Option<String>,
}

impl DefaultSkins {
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    #[must_use]
    pub fn get(&self, role: SkinRole) -> Option<&str> {
        match role {
            SkinRole::Button => self.button.as_deref(),
            SkinRole::Bar => self.bar.as_deref(),
            SkinRole::Cell => self.cell.as_deref(),
            SkinRole::Panel => self.panel.as_deref(),
            SkinRole::Row => self.row.as_deref(),
        }
    }

    pub fn slot_mut(&mut self, role: SkinRole) -> &mut Option<String> {
        match role {
            SkinRole::Button => &mut self.button,
            SkinRole::Bar => &mut self.bar,
            SkinRole::Cell => &mut self.cell,
            SkinRole::Panel => &mut self.panel,
            SkinRole::Row => &mut self.row,
        }
    }
}

/// 스킨 표와 역할별 기본 스킨 묶음.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SkinSet {
    pub skins: BTreeMap<String, Skin>,
    pub defaults: DefaultSkins,
}

// ─────────────────────────────────────────────────────────────────────────────
// 내장 스킨 그림 생성기 — 외부 도구 없이 상태별 시트 PNG 용 이미지를 그린다
// ─────────────────────────────────────────────────────────────────────────────

/// 내장 생성기 모양.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// 코믹 잉크 화풍 (굵은 검은 외곽선 + 깎은 모서리).
    Comic,
    /// 둥근 모서리.
    Rounded,
    /// 각진 네모.
    Square,
    /// 모서리를 깎은 팔각.
    Bevel,
    /// 둥근 모서리 + 안쪽 장식선 + 모서리 징.
    Ornate,
}

impl Shape {
    pub const ALL: [Self; 5] = [
        Self::Comic,
        Self::Rounded,
        Self::Square,
        Self::Bevel,
        Self::Ornate,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Comic => "코믹 잉크",
            Self::Rounded => "둥근",
            Self::Square => "각진",
            Self::Bevel => "깎은",
            Self::Ornate => "장식",
        }
    }
}

/// 내장 생성기 입력 명세.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GenSpec {
    pub role: SkinRole,
    pub shape: Shape,
    /// 바탕색 (sRGB 0~1).
    pub base: [f32; 3],
    /// 테두리색 (sRGB 0~1).
    pub edge: [f32; 3],
    /// 강조색 — 막대 채움·장식선·고른 칸.
    pub accent: [f32; 3],
    /// 위쪽 반 광택 여부.
    pub gloss: bool,
}

impl Default for GenSpec {
    fn default() -> Self {
        Self {
            role: SkinRole::Button,
            shape: Shape::Comic,
            base: [0.14, 0.16, 0.22],
            edge: [0.05, 0.05, 0.07],
            accent: [0.98, 0.78, 0.18],
            gloss: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Look {
    Normal,
    Hover,
    Press,
    Disabled,
    Selected,
    FrameOnly,
    Fill,
    Empty,
}

struct Canvas {
    w: u32,
    h: u32,
    px: Vec<u8>,
}

impl Canvas {
    fn new(w: u32, h: u32) -> Self {
        Self {
            w,
            h,
            px: vec![0; (w * h * 4) as usize],
        }
    }

    fn blend(&mut self, x: u32, y: u32, c: [f32; 4]) {
        if x >= self.w || y >= self.h || c[3] <= 0.0 {
            return;
        }
        let i = ((y * self.w + x) * 4) as usize;
        let a = c[3].clamp(0.0, 1.0);
        let da = f32::from(self.px[i + 3]) / 255.0;
        let out_a = a + da * (1.0 - a);
        for (k, ck) in c.iter().take(3).enumerate() {
            let d = f32::from(self.px[i + k]) / 255.0;
            let v = if out_a > 0.0 {
                (ck.clamp(0.0, 1.0) * a + d * da * (1.0 - a)) / out_a
            } else {
                0.0
            };
            self.px[i + k] = (v * 255.0).round() as u8;
        }
        self.px[i + 3] = (out_a * 255.0).round() as u8;
    }
}

fn mul(c: [f32; 3], k: f32) -> [f32; 3] {
    [
        (c[0] * k).clamp(0.0, 1.0),
        (c[1] * k).clamp(0.0, 1.0),
        (c[2] * k).clamp(0.0, 1.0),
    ]
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn grey(c: [f32; 3]) -> [f32; 3] {
    let l = c[0] * 0.3 + c[1] * 0.59 + c[2] * 0.11;
    mix(c, [l, l, l], 0.75)
}

fn shape_distance(shape: Shape, x: f32, y: f32, w: f32, h: f32) -> f32 {
    let (cx, cy) = (w * 0.5, h * 0.5);
    let (dx, dy) = ((x - cx).abs(), (y - cy).abs());
    let (hx, hy) = (cx - 0.5, cy - 0.5);
    match shape {
        Shape::Square => (dx - hx).max(dy - hy),
        Shape::Rounded | Shape::Ornate => {
            let r = (h.min(w) * 0.28).clamp(2.0, 8.0);
            let qx = (dx - (hx - r)).max(0.0);
            let qy = (dy - (hy - r)).max(0.0);
            let outside = (qx * qx + qy * qy).sqrt();
            let inside = (dx - (hx - r)).max(dy - (hy - r)).min(0.0);
            outside + inside - r
        }
        Shape::Bevel | Shape::Comic => {
            let c = (h.min(w) * 0.22).clamp(2.0, 6.0);
            let rect = (dx - hx).max(dy - hy);
            let corner = (dx + dy - (hx + hy - c)) * std::f32::consts::FRAC_1_SQRT_2;
            rect.max(corner)
        }
    }
}

fn paint(canvas: &mut Canvas, spec: &GenSpec, look: Look, ox: u32, oy: u32, w: u32, h: u32) {
    let (wf, hf) = (w as f32, h as f32);
    let (top, bottom, edge) = match look {
        Look::Normal | Look::Selected => (mul(spec.base, 1.18), mul(spec.base, 0.85), spec.edge),
        Look::Hover => (
            mix(spec.base, spec.accent, 0.35),
            mix(spec.base, spec.accent, 0.15),
            if spec.shape == Shape::Comic {
                spec.edge
            } else {
                mix(spec.edge, [1.0; 3], 0.35)
            },
        ),
        Look::Press => (mul(spec.base, 0.65), mul(spec.base, 0.9), spec.edge),
        Look::Disabled => (
            grey(mul(spec.base, 0.9)),
            grey(mul(spec.base, 0.6)),
            grey(spec.edge),
        ),
        Look::Fill => (
            mix(spec.accent, [1.0; 3], 0.2),
            mul(spec.accent, 0.78),
            mul(spec.accent, 0.5),
        ),
        Look::Empty => (mul(spec.base, 0.35), mul(spec.base, 0.22), spec.edge),
        Look::FrameOnly => (spec.base, spec.base, spec.edge),
    };
    let edge = if look == Look::Selected {
        spec.accent
    } else {
        edge
    };
    let border_w = if spec.shape == Shape::Comic { 2.4 } else { 1.5 };
    let alpha = if look == Look::Disabled { 0.75 } else { 1.0 };
    let ornate =
        spec.shape == Shape::Ornate && !matches!(look, Look::Fill | Look::Empty | Look::FrameOnly);
    let inner_line = ornate && !matches!(spec.role, SkinRole::Button | SkinRole::Row);

    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let d = shape_distance(spec.shape, fx, fy, wf, hf);
            if d > 0.5 {
                continue;
            }
            let cover = (0.5 - d).clamp(0.0, 1.0);
            let t = fy / hf;
            // 코믹 화풍은 뚜렷한 2단 셀 명암
            let mut c = if spec.shape == Shape::Comic {
                if t < 0.52 { top } else { bottom }
            } else {
                mix(top, bottom, t)
            };
            let mut a = alpha;
            if look == Look::FrameOnly {
                a = 0.0;
            }
            let border = -d < border_w;
            if border {
                c = edge;
                a = alpha;
            } else if spec.shape == Shape::Comic
                && -d < border_w + 1.4
                && matches!(look, Look::Hover | Look::Selected)
            {
                c = spec.accent;
                a = alpha;
            } else if -d < border_w + 1.0 && fy < hf * 0.5 && look != Look::FrameOnly {
                c = mix(c, [1.0; 3], 0.22);
            }
            if spec.gloss
                && !border
                && fy < hf * 0.45
                && !matches!(look, Look::Press | Look::Empty | Look::FrameOnly)
            {
                c = mix(c, [1.0; 3], 0.18 * (1.0 - fy / (hf * 0.45)));
            }
            if inner_line && (-d - 3.5).abs() < 0.6 {
                c = spec.accent;
                a = alpha;
            }
            canvas.blend(ox + x, oy + y, [c[0], c[1], c[2], a * cover]);
        }
    }
    if ornate && w >= 12 && h >= 12 {
        let r = 1.6_f32;
        for (sx, sy) in [
            (3.5, 3.5),
            (wf - 3.5, 3.5),
            (3.5, hf - 3.5),
            (wf - 3.5, hf - 3.5),
        ] {
            for y in 0..h {
                for x in 0..w {
                    let d = ((x as f32 + 0.5 - sx).powi(2) + (y as f32 + 0.5 - sy).powi(2)).sqrt();
                    if d < r + 0.5 {
                        let cover = (r + 0.5 - d).clamp(0.0, 1.0);
                        let c = mix(spec.accent, [1.0; 3], 0.3);
                        canvas.blend(ox + x, oy + y, [c[0], c[1], c[2], cover * alpha]);
                    }
                }
            }
        }
    }
}

fn layout(role: SkinRole) -> (u32, u32, Vec<(&'static str, Look)>, u32) {
    match role {
        SkinRole::Button => (
            64,
            24,
            vec![
                ("normal", Look::Normal),
                ("hover", Look::Hover),
                ("press", Look::Press),
                ("disabled", Look::Disabled),
            ],
            8,
        ),
        SkinRole::Bar => (
            64,
            14,
            vec![
                ("normal", Look::Empty),
                ("fill", Look::Fill),
                ("frame", Look::FrameOnly),
            ],
            4,
        ),
        SkinRole::Cell => (
            28,
            28,
            vec![
                ("normal", Look::Normal),
                ("hover", Look::Hover),
                ("selected", Look::Selected),
            ],
            7,
        ),
        SkinRole::Panel => (48, 48, vec![("normal", Look::Normal)], 10),
        SkinRole::Row => (
            64,
            20,
            vec![
                ("hover", Look::Hover),
                ("press", Look::Press),
                ("selected", Look::Selected),
            ],
            6,
        ),
    }
}

/// 내장 생성기 — 역할별 상태 그림을 세로 시트 [`Image`] 로 만들고, `image_path` 를 가리키는 [`Skin`] 을 돌려준다.
#[must_use]
pub fn generate_skin_image(spec: &GenSpec, image_path: &str) -> (Image, Skin) {
    let (w, h, looks, border) = layout(spec.role);
    let mut canvas = Canvas::new(w, h * looks.len() as u32);
    let mut skin = Skin::default();
    for (i, (slot, look)) in looks.iter().enumerate() {
        let oy = h * i as u32;
        paint(&mut canvas, spec, *look, 0, oy, w, h);
        let img = Some(SkinImage {
            image: image_path.to_owned(),
            region: Some((0, oy, w, h)),
            border: if *slot == "fill" { 0 } else { border },
            edge: None,
        });
        match *slot {
            "normal" => skin.normal = img,
            "hover" => skin.hover = img,
            "press" => skin.press = img,
            "disabled" => skin.disabled = img,
            "selected" => skin.selected = img,
            "fill" => skin.fill = img,
            _ => skin.frame = img,
        }
    }
    if spec.role == SkinRole::Button {
        skin.text = Some([0.96, 0.96, 0.96, 1.0]);
        skin.text_hover = Some([1.0, 0.96, 0.72, 1.0]);
    }
    if spec.role == SkinRole::Bar {
        skin.fill_inset = (2, 2, 2, 2);
        skin.tint_fill = true;
    }
    let image = Image::from_rgba(canvas.w, canvas.h, canvas.px).expect("생성기 캔버스 크기가 맞음");
    (image, skin)
}

/// 그림 한 장으로 스킨을 만든다 (외부 PNG · 생성형 이미지용).
#[must_use]
pub fn skin_from_picture(role: SkinRole, image: &str, size: (u32, u32)) -> Skin {
    let border = (size.0.min(size.1) / 6).max(1);
    let img = SkinImage {
        image: image.to_owned(),
        region: None,
        border,
        edge: Some(match role {
            SkinRole::Panel => 12,
            SkinRole::Cell => 6,
            SkinRole::Bar => 3,
            _ => 6,
        }),
    };
    let mut skin = Skin::default();
    match role {
        SkinRole::Bar => skin.frame = Some(img),
        SkinRole::Row => skin.hover = Some(img),
        _ => skin.normal = Some(img),
    }
    skin
}
