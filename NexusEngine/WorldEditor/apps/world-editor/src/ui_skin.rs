//! UI 스킨 (UI 4단계) — 위젯을 색 사각형 대신 **그림**으로 그린다. 디자이너가 코드 없이 게임마다의 UI 를 입힌다.
//!
//! # 스킨 = 상태별 그림 묶음
//!
//! 테마 파일(`data/ui.ron`)의 `skins` 에 이름을 붙여 적고, 위젯이 `skin: Some("이름")` 으로 고른다.
//! 위젯이 고르지 않으면 테마의 `default_skins` 가 그 종류의 기본 스킨을 정한다 — **게임 전체의 버튼을 한 번에 바꾼다.**
//! `skin: Some("")` 은 "스킨 없이 색만" 이다.
//!
//! | 역할 | 쓰는 위젯 | 쓰는 칸 |
//! |---|---|---|
//! | `Button` | 버튼 | `normal` · `hover` · `press` · `disabled`, 글자색 `text` · `text_hover` |
//! | `Bar` | 막대 (HP·MP·경험치) | `normal` = 빈 바탕, `fill` = 채움(값만큼 잘라 그린다), `frame` = 위에 덮는 테두리, `fill_inset` |
//! | `Cell` | 가방 격자·장비 칸·단축키 칸·레시피 아이콘 | `normal` = 칸 바탕, `hover`, `selected`, `frame` = 아이콘 위 테두리 |
//! | `Panel` | 창 (`Panel(frame: true)`) | `normal` |
//! | `Row` | 목록 줄 (NPC 창·제작 목록) | `hover` · `press` · `selected` |
//!
//! 그림 한 칸([`SkinImage`])은 `image` + `region`(픽셀 사각형) + `border`(9-slice 가장자리, 그림 픽셀) +
//! `edge`(그 가장자리를 화면에 몇 UI 픽셀로 — 생성형 큰 그림을 작은 버튼에 쓸 때). 빠진 상태는 `normal` 로
//! 대신한다 — 마우스 올림은 밝게 덮고, 눌림은 어둡게 곱한다. 그래서 **그림 한 장만으로도 버튼이 된다.**
//!
//! # 그림 만들기
//!
//! - **내장 생성기** ([`generate`]) — 모양(둥근·각진·깎은·장식)과 색 셋을 고르면 그 역할의 상태 그림을 한 장에 그려
//!   `assets/ui/skins/<이름>.png` 와 스킨 항목을 만든다. 외부 도구가 필요 없다.
//! - **생성형 이미지** ([`GenJob`]) — `NEXUS_IMAGEGEN_CMD`(없으면 `WORLDCANVAS_IMAGEGEN_CMD`)에 적힌 명령을 돌린다.
//!   특정 서비스를 코드에 넣지 않는다 — WorldCanvas 와 같은 약속(`{prompt_file}`·`{out}` 자리표시자, `WC_PROMPT`·`WC_OUT`
//!   환경 변수). 결과 PNG 는 `assets/ui/generated/` 에 쌓이고 그 한 장이 `normal` 인 스킨이 된다. API 키는 명령이 읽는다.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

use serde::{Deserialize, Serialize};

/// 스킨의 그림 한 칸.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SkinImage {
    pub(crate) image: String,
    /// 그림의 일부 `(x, y, 너비, 높이)` — 없으면 그림 전체.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) region: Option<(u32, u32, u32, u32)>,
    /// 늘이지 않는 가장자리 (그림 픽셀). 0 이면 통째로 늘인다.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub(crate) border: u32,
    /// 그 가장자리를 화면에 몇 UI 픽셀로 그리나 — 없으면 `border` 그대로. 큰 생성 그림을 작은 위젯에 쓸 때.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) edge: Option<u32>,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// 스킨 하나 — 역할마다 쓰는 칸이 다르다 (모듈 doc).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Skin {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) normal: Option<SkinImage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) hover: Option<SkinImage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) press: Option<SkinImage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) disabled: Option<SkinImage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) selected: Option<SkinImage>,
    /// 막대 채움 — 값만큼 왼쪽부터 잘라 그린다.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) fill: Option<SkinImage>,
    /// 위에 덮는 테두리 (막대·칸).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) frame: Option<SkinImage>,
    /// 글자 색 (버튼) — 없으면 테마 색.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) text: Option<[f32; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) text_hover: Option<[f32; 4]>,
    /// 막대 채움을 들일 안쪽 여백 (UI 픽셀) — 왼·위·오른·아래.
    #[serde(skip_serializing_if = "is_zero4")]
    pub(crate) fill_inset: (u32, u32, u32, u32),
    /// 막대 채움에 막대 색을 곱한다 — 흰 채움 그림 하나를 HP·MP 막대가 같이 쓸 때.
    #[serde(skip_serializing_if = "is_false")]
    pub(crate) tint_fill: bool,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero4(v: &(u32, u32, u32, u32)) -> bool {
    *v == (0, 0, 0, 0)
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_false(b: &bool) -> bool {
    !*b
}

impl Skin {
    /// 이 스킨이 쓰는 그림 경로 — 화면이 미리 올린다.
    pub(crate) fn images(&self) -> impl Iterator<Item = &str> {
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

/// 위젯이 스킨을 쓰는 방식.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum SkinRole {
    Button,
    Bar,
    Cell,
    Panel,
    Row,
}

impl SkinRole {
    pub(crate) const ALL: [Self; 5] = [Self::Button, Self::Bar, Self::Cell, Self::Panel, Self::Row];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Button => "버튼",
            Self::Bar => "막대 (HP·MP)",
            Self::Cell => "칸 (가방·장비·단축키)",
            Self::Panel => "창 테두리",
            Self::Row => "목록 줄",
        }
    }
}

/// 역할마다의 기본 스킨 — 위젯이 고르지 않으면 이것.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct DefaultSkins {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) button: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) bar: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) cell: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) panel: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) row: Option<String>,
}

impl DefaultSkins {
    pub(crate) fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub(crate) fn get(&self, role: SkinRole) -> Option<&str> {
        match role {
            SkinRole::Button => self.button.as_deref(),
            SkinRole::Bar => self.bar.as_deref(),
            SkinRole::Cell => self.cell.as_deref(),
            SkinRole::Panel => self.panel.as_deref(),
            SkinRole::Row => self.row.as_deref(),
        }
    }

    pub(crate) fn slot_mut(&mut self, role: SkinRole) -> &mut Option<String> {
        match role {
            SkinRole::Button => &mut self.button,
            SkinRole::Bar => &mut self.bar,
            SkinRole::Cell => &mut self.cell,
            SkinRole::Panel => &mut self.panel,
            SkinRole::Row => &mut self.row,
        }
    }
}

/// 테마의 스킨 표와 기본 스킨 — 편집기가 통째로 들고 고친다.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct SkinSet {
    pub(crate) skins: BTreeMap<String, Skin>,
    pub(crate) defaults: DefaultSkins,
}

impl SkinSet {
    /// 테마 파일의 `skins` 블록 줄 — `"이름": (…)`.
    pub(crate) fn skin_entries(&self) -> Vec<String> {
        self.skins
            .iter()
            .map(|(name, s)| {
                format!(
                    "{}: {},",
                    crate::ron_patch::quote(name),
                    ron::to_string(s).unwrap_or_else(|_| String::from("()"))
                )
            })
            .collect()
    }

    /// 테마 파일의 `default_skins` 블록 줄.
    pub(crate) fn default_entries(&self) -> Vec<String> {
        SkinRole::ALL
            .into_iter()
            .filter_map(|r| {
                let name = self.defaults.get(r)?;
                let key = match r {
                    SkinRole::Button => "button",
                    SkinRole::Bar => "bar",
                    SkinRole::Cell => "cell",
                    SkinRole::Panel => "panel",
                    SkinRole::Row => "row",
                };
                Some(format!("{key}: Some({}),", crate::ron_patch::quote(name)))
            })
            .collect()
    }
}

/// 테마 파일에 스킨 표·기본 스킨을 써 넣는다 — 그 두 블록만 갈아 끼운다(주석 보존).
pub(crate) fn patch_skins(text: &str, set: &SkinSet) -> Result<String, String> {
    let text = crate::ron_patch::replace_block(text, "skins", '{', &set.skin_entries())?;
    crate::ron_patch::replace_block(&text, "default_skins", '(', &set.default_entries())
}

// ─────────────────────────────────────────────────────────────────────────────
// 내장 생성기 — 외부 도구 없이 상태 그림을 그린다
// ─────────────────────────────────────────────────────────────────────────────

/// 모양.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shape {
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
    pub(crate) const ALL: [Self; 4] = [Self::Rounded, Self::Square, Self::Bevel, Self::Ornate];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Rounded => "둥근",
            Self::Square => "각진",
            Self::Bevel => "깎은",
            Self::Ornate => "장식",
        }
    }
}

/// 생성기에 주는 것.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GenSpec {
    pub(crate) role: SkinRole,
    pub(crate) shape: Shape,
    /// 바탕색 (sRGB 0~1).
    pub(crate) base: [f32; 3],
    /// 테두리색.
    pub(crate) edge: [f32; 3],
    /// 강조색 — 막대 채움·장식선·고른 칸.
    pub(crate) accent: [f32; 3],
    /// 위쪽 반에 유리 광택.
    pub(crate) gloss: bool,
}

impl Default for GenSpec {
    fn default() -> Self {
        Self {
            role: SkinRole::Button,
            shape: Shape::Rounded,
            base: [0.30, 0.10, 0.08],
            edge: [0.85, 0.66, 0.30],
            accent: [0.95, 0.80, 0.35],
            gloss: true,
        }
    }
}

/// 상태 그림 하나를 그릴 때의 손질.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Look {
    Normal,
    Hover,
    Press,
    Disabled,
    Selected,
    /// 테두리만 (가운데 투명) — 막대·칸의 `frame`.
    FrameOnly,
    /// 강조색 채움 — 막대의 `fill`.
    Fill,
    /// 어두운 빈 바탕 — 막대의 `normal`.
    Empty,
}

/// RGBA 그림.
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

    /// 덮어 칠하기 (알파 합성).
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

    fn png(&self) -> Result<Vec<u8>, String> {
        let mut bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut bytes, self.w, self.h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut wr = enc.write_header().map_err(|e| e.to_string())?;
            wr.write_image_data(&self.px).map_err(|e| e.to_string())?;
            wr.finish().map_err(|e| e.to_string())?;
        }
        Ok(bytes)
    }
}

fn mul(c: [f32; 3], k: f32) -> [f32; 3] {
    [c[0] * k, c[1] * k, c[2] * k]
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

/// 모양의 부호 거리 (안쪽이 음수) — 칸 `(w, h)` 안의 픽셀 가운데 `(x, y)`.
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
        Shape::Bevel => {
            let c = (h.min(w) * 0.25).clamp(2.0, 6.0);
            let rect = (dx - hx).max(dy - hy);
            let corner = (dx + dy - (hx + hy - c)) * std::f32::consts::FRAC_1_SQRT_2;
            rect.max(corner)
        }
    }
}

/// 상태 그림 하나를 칸 `(ox, oy, w, h)` 에 그린다.
fn paint(canvas: &mut Canvas, spec: &GenSpec, look: Look, ox: u32, oy: u32, w: u32, h: u32) {
    let (wf, hf) = (w as f32, h as f32);
    let (top, bottom, edge) = match look {
        Look::Normal | Look::Selected => (mul(spec.base, 1.25), mul(spec.base, 0.75), spec.edge),
        Look::Hover => (
            mul(spec.base, 1.6),
            mul(spec.base, 1.0),
            mix(spec.edge, [1.0; 3], 0.35),
        ),
        Look::Press => (
            mul(spec.base, 0.6),
            mul(spec.base, 0.95),
            mul(spec.edge, 0.8),
        ),
        Look::Disabled => (
            grey(mul(spec.base, 0.9)),
            grey(mul(spec.base, 0.6)),
            grey(spec.edge),
        ),
        Look::Fill => (
            mix(spec.accent, [1.0; 3], 0.25),
            mul(spec.accent, 0.7),
            mul(spec.accent, 0.5),
        ),
        Look::Empty => (mul(spec.base, 0.35), mul(spec.base, 0.2), spec.edge),
        Look::FrameOnly => (spec.base, spec.base, spec.edge),
    };
    let edge = if look == Look::Selected {
        spec.accent
    } else {
        edge
    };
    let alpha = if look == Look::Disabled { 0.75 } else { 1.0 };
    // 막대 그림(빈 바탕·채움·테두리)은 얇아서 장식을 넣지 않는다 — 채움과 글자를 가린다
    let ornate =
        spec.shape == Shape::Ornate && !matches!(look, Look::Fill | Look::Empty | Look::FrameOnly);
    // 버튼·목록 줄은 글자가 가득 차서 안쪽 장식선을 넣지 않는다 (모서리 징만)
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
            let mut c = mix(top, bottom, t);
            let mut a = alpha;
            if look == Look::FrameOnly {
                a = 0.0;
            }
            // 테두리 1.5px · 바로 안쪽 밝은 선
            let border = -d < 1.5;
            if border {
                c = edge;
                a = alpha;
            } else if -d < 2.5 && fy < hf * 0.5 && look != Look::FrameOnly {
                c = mix(c, [1.0; 3], 0.25);
            }
            // 광택 — 위쪽 반에 흰 띠 (눌림·빈 바탕에는 없음)
            if spec.gloss
                && !border
                && fy < hf * 0.45
                && !matches!(look, Look::Press | Look::Empty | Look::FrameOnly)
            {
                c = mix(c, [1.0; 3], 0.18 * (1.0 - fy / (hf * 0.45)));
            }
            // 장식 — 안쪽 강조선
            if inner_line && (-d - 3.5).abs() < 0.6 {
                c = spec.accent;
                a = alpha;
            }
            canvas.blend(ox + x, oy + y, [c[0], c[1], c[2], a * cover]);
        }
    }
    // 장식 — 모서리 징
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

/// 역할마다 칸 크기와 그릴 상태들 `(칸, 손질, 9-slice 가장자리)`.
fn layout(role: SkinRole) -> (u32, u32, Vec<(&'static str, Look)>, u32) {
    match role {
        SkinRole::Button => (
            48,
            20,
            vec![
                ("normal", Look::Normal),
                ("hover", Look::Hover),
                ("press", Look::Press),
                ("disabled", Look::Disabled),
            ],
            7,
        ),
        SkinRole::Bar => (
            64,
            12,
            vec![
                ("normal", Look::Empty),
                ("fill", Look::Fill),
                ("frame", Look::FrameOnly),
            ],
            4,
        ),
        SkinRole::Cell => (
            24,
            24,
            vec![
                ("normal", Look::Normal),
                ("hover", Look::Hover),
                ("selected", Look::Selected),
            ],
            7,
        ),
        SkinRole::Panel => (48, 48, vec![("normal", Look::Normal)], 12),
        SkinRole::Row => (
            48,
            16,
            vec![
                ("hover", Look::Hover),
                ("press", Look::Press),
                ("selected", Look::Selected),
            ],
            5,
        ),
    }
}

/// 내장 생성기 — 그 역할의 상태 그림을 세로로 이어 붙인 PNG 바이트와, `image` 경로를 가리키는 스킨.
pub(crate) fn generate(spec: &GenSpec, image: &str) -> Result<(Vec<u8>, Skin), String> {
    let (w, h, looks, border) = layout(spec.role);
    let mut canvas = Canvas::new(w, h * looks.len() as u32);
    let mut skin = Skin::default();
    for (i, (slot, look)) in looks.iter().enumerate() {
        let oy = h * i as u32;
        paint(&mut canvas, spec, *look, 0, oy, w, h);
        let img = Some(SkinImage {
            image: image.to_owned(),
            region: Some((0, oy, w, h)),
            // 막대 채움은 잘라 그리므로 늘이는 가장자리가 없다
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
        skin.text = Some([0.96, 0.92, 0.82, 1.0]);
        skin.text_hover = Some([1.0, 1.0, 1.0, 1.0]);
    }
    Ok((canvas.png()?, skin))
}

/// 생성한 그림을 둘 경로 — 같은 이름이 있으면 `-2`, `-3` … (올린 그림은 다시 읽지 않으므로 새 이름으로).
pub(crate) fn fresh_path(dir: &str, stem: &str) -> String {
    let stem: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let stem = if stem.trim_matches('_').is_empty() {
        String::from("skin")
    } else {
        stem
    };
    let mut n = 1;
    loop {
        let name = if n == 1 {
            format!("{dir}/{stem}.png")
        } else {
            format!("{dir}/{stem}-{n}.png")
        };
        if !Path::new(&name).exists() {
            return name;
        }
        n += 1;
    }
}

/// 그림을 쓴다 — 폴더가 없으면 만든다.
pub(crate) fn write_image(path: &str, bytes: &[u8]) -> Result<(), String> {
    if let Some(dir) = Path::new(path).parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(path, bytes).map_err(|e| format!("{path}: {e}"))
}

// ─────────────────────────────────────────────────────────────────────────────
// 생성형 이미지 — 사용자가 정한 명령
// ─────────────────────────────────────────────────────────────────────────────

/// 생성형 이미지 명령 — `NEXUS_IMAGEGEN_CMD`, 없으면 WorldCanvas 의 `WORLDCANVAS_IMAGEGEN_CMD`.
pub(crate) fn imagegen_command() -> Option<String> {
    ["NEXUS_IMAGEGEN_CMD", "WORLDCANVAS_IMAGEGEN_CMD"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|c| !c.trim().is_empty())
}

/// 역할마다 프롬프트 꼬리 — 9-slice 로 늘려 쓰기 좋은 그림을 부탁한다.
pub(crate) fn prompt_suffix(role: SkinRole) -> &'static str {
    match role {
        SkinRole::Button => {
            "game UI button background only, no text, no icon, wide rectangle filling the canvas, \
             even border thickness on all sides, flat plain center, transparent background outside the button"
        }
        SkinRole::Bar => {
            "game UI health bar frame, empty horizontal bar, no text, even border, plain dark center, \
             transparent background outside the bar"
        }
        SkinRole::Cell => {
            "game UI inventory slot, square frame, no item, no text, even border, plain center, \
             transparent background outside the slot"
        }
        SkinRole::Panel => {
            "game UI window frame, ornate border, plain empty center, no text, square, \
             transparent background outside the frame"
        }
        SkinRole::Row => {
            "game UI list row highlight, wide thin rectangle, no text, soft even border, transparent background"
        }
    }
}

/// 셸 한 줄 — Windows 는 `cmd /S /C "…"` (따옴표를 그대로 넘기려고 raw), 그 밖은 `sh -c`.
/// WorldCanvas 의 생성 명령과 같은 방식이라 같은 명령 줄을 그대로 쓸 수 있다.
#[cfg(windows)]
fn shell(line: &str) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut c = std::process::Command::new("cmd");
    c.args(["/S", "/C"]).raw_arg(format!("\"{line}\""));
    c
}

#[cfg(not(windows))]
fn shell(line: &str) -> std::process::Command {
    let mut c = std::process::Command::new("sh");
    c.args(["-c", line]);
    c
}

/// 실행 중인 생성 하나.
#[derive(Debug)]
pub(crate) struct GenJob {
    rx: Receiver<Result<(), String>>,
    pub(crate) out: String,
    pub(crate) role: SkinRole,
    pub(crate) name: String,
    pub(crate) started: std::time::Instant,
}

impl GenJob {
    /// 명령을 백그라운드로 돌린다 — 결과는 [`poll`](Self::poll).
    pub(crate) fn start(
        cmd: &str,
        prompt: &str,
        role: SkinRole,
        name: &str,
        out: String,
    ) -> Result<Self, String> {
        let dir = std::env::temp_dir().join("nexus-imagegen");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let prompt_file: PathBuf = dir.join(format!("{}.txt", std::process::id()));
        let full = format!("{prompt}. {}", prompt_suffix(role));
        std::fs::write(&prompt_file, &full).map_err(|e| e.to_string())?;
        if let Some(parent) = Path::new(&out).parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let abs_out = std::env::current_dir()
            .map(|d| d.join(&out))
            .unwrap_or_else(|_| PathBuf::from(&out));
        let line = cmd
            .replace("{prompt_file}", &prompt_file.display().to_string())
            .replace("{out}", &abs_out.display().to_string())
            .replace("{input}", "");
        let (tx, rx) = channel();
        let check = abs_out.clone();
        std::thread::spawn(move || {
            let mut c = shell(&line);
            c.env("WC_PROMPT_FILE", &prompt_file)
                .env("WC_PROMPT", &full)
                .env("WC_OUT", &check)
                .env("WC_INPUT", "");
            let result = match c.output() {
                Ok(o) if o.status.success() && check.is_file() => Ok(()),
                Ok(o) => Err(format!(
                    "명령이 실패했거나 그림을 쓰지 않았습니다 ({}): {}",
                    o.status,
                    String::from_utf8_lossy(&o.stderr).trim()
                )),
                Err(e) => Err(format!("명령을 실행하지 못했습니다: {e}")),
            };
            let _ = tx.send(result);
        });
        Ok(Self {
            rx,
            out,
            role,
            name: name.to_owned(),
            started: std::time::Instant::now(),
        })
    }

    /// 끝났으면 결과.
    pub(crate) fn poll(&self) -> Option<Result<(), String>> {
        self.rx.try_recv().ok()
    }
}

/// 생성형 그림 한 장으로 만든 스킨 — 그 한 장이 `normal`(막대면 `fill`·칸이면 `normal`), 나머지 상태는 화면이 대신한다.
/// 가장자리는 그림 짧은 변의 1/6, 화면에서는 `edge` UI 픽셀.
pub(crate) fn skin_from_picture(role: SkinRole, image: &str, size: (u32, u32)) -> Skin {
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

#[cfg(test)]
mod tests {
    use super::*;

    /// 내장 생성기 — 역할마다 상태 칸이 세로로 붙은 PNG 와, 그 칸을 가리키는 스킨.
    #[test]
    fn the_generator_paints_every_state_of_a_role() {
        let (png, skin) = generate(&GenSpec::default(), "assets/ui/skins/gold.png").unwrap();
        let img = nexus_assets::Image::decode_png(&png).unwrap();
        assert_eq!((img.width(), img.height()), (48, 80), "버튼 48×20 네 상태");
        assert_eq!(skin.press.as_ref().unwrap().region, Some((0, 40, 48, 20)));
        assert!(skin.text.is_some());
        let bar = GenSpec {
            role: SkinRole::Bar,
            shape: Shape::Ornate,
            ..GenSpec::default()
        };
        let (_, s) = generate(&bar, "b.png").unwrap();
        assert!(s.fill.is_some() && s.frame.is_some() && s.normal.is_some());
        assert_eq!(s.fill.unwrap().border, 0, "채움은 잘라 그린다");
    }

    /// 데모 프로젝트의 견본 스킨(금테)을 다시 만든다 — 그림은 `projects/demo/assets/ui/skins/`, 표는 데모·시험 사본 테마.
    /// `cargo test -p world-editor -- --ignored regenerate_demo_skins`
    #[test]
    #[ignore = "데모 프로젝트 파일을 다시 쓴다"]
    fn regenerate_demo_skins() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../projects/demo");
        let gold = GenSpec {
            shape: Shape::Ornate,
            base: [0.32, 0.09, 0.07],
            edge: [0.86, 0.68, 0.30],
            accent: [0.98, 0.84, 0.40],
            gloss: true,
            ..GenSpec::default()
        };
        let mut set = SkinSet::default();
        for (name, spec) in [
            ("gold_button", gold),
            (
                "gold_bar",
                GenSpec {
                    role: SkinRole::Bar,
                    base: [0.10, 0.08, 0.08],
                    accent: [0.92, 0.92, 0.92],
                    ..gold
                },
            ),
            (
                "gold_cell",
                GenSpec {
                    role: SkinRole::Cell,
                    shape: Shape::Rounded,
                    base: [0.16, 0.12, 0.11],
                    ..gold
                },
            ),
            (
                "gold_row",
                GenSpec {
                    role: SkinRole::Row,
                    shape: Shape::Rounded,
                    base: [0.42, 0.16, 0.10],
                    ..gold
                },
            ),
        ] {
            let rel = format!("assets/ui/skins/{name}.png");
            let (png, mut skin) = generate(&spec, &rel).unwrap();
            if spec.role == SkinRole::Bar {
                skin.tint_fill = true;
                skin.fill_inset = (1, 1, 1, 1);
            }
            let path = root.join(&rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, png).unwrap();
            set.skins.insert(name.to_owned(), skin);
        }
        set.defaults = DefaultSkins {
            button: Some(String::from("gold_button")),
            bar: Some(String::from("gold_bar")),
            cell: Some(String::from("gold_cell")),
            row: Some(String::from("gold_row")),
            panel: None,
        };
        for theme in [
            root.join("data/ui.ron"),
            Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/fixture/data/ui.ron"),
        ] {
            let text = std::fs::read_to_string(&theme).unwrap();
            std::fs::write(&theme, patch_skins(&text, &set).unwrap()).unwrap();
        }
    }

    /// 생성형 이미지 명령 — 자리표시자를 채워 셸로 돌리고, `{out}` 에 생긴 PNG 를 받는다.
    /// (여기서는 생성 서비스 대신 미리 만든 그림을 복사하는 명령으로 확인한다.)
    #[test]
    fn an_imagegen_command_fills_the_out_path() {
        let dir = std::env::temp_dir().join(format!("nexus-skin-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("src.png");
        let (png, _) = generate(&GenSpec::default(), "x.png").unwrap();
        std::fs::write(&src, png).unwrap();
        let cmd = if cfg!(windows) {
            format!("copy /Y \"{}\" \"{{out}}\" >NUL", src.display())
        } else {
            format!("cp '{}' '{{out}}'", src.display())
        };
        let out = dir.join("out.png").display().to_string();
        let job =
            GenJob::start(&cmd, "붉은 가죽 버튼", SkinRole::Button, "red", out.clone()).unwrap();
        let mut result = None;
        for _ in 0..200 {
            if let Some(r) = job.poll() {
                result = Some(r);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert_eq!(result, Some(Ok(())));
        assert!(Path::new(&out).is_file());
        let skin = skin_from_picture(SkinRole::Button, &out, (48, 80));
        let n = skin.normal.unwrap();
        assert_eq!((n.border, n.edge), (8, Some(6)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 스킨 표는 테마 파일에 그 두 블록만 쓴다 — 다시 읽으면 같다.
    #[test]
    fn skins_round_trip_through_the_theme_file() {
        let mut set = SkinSet::default();
        let (_, skin) = generate(&GenSpec::default(), "assets/ui/skins/gold.png").unwrap();
        set.skins.insert(String::from("gold"), skin.clone());
        set.defaults.button = Some(String::from("gold"));
        let text = "(\n    version: 1,\n    // 주석은 남는다\n    scale: 2,\n)\n";
        let patched = patch_skins(text, &set).unwrap();
        assert!(patched.contains("// 주석은 남는다"));
        #[derive(Deserialize)]
        #[allow(dead_code)]
        struct T {
            version: u32,
            scale: u32,
            skins: BTreeMap<String, Skin>,
            default_skins: DefaultSkins,
        }
        let back: T = ron::from_str(&patched).unwrap();
        assert_eq!(back.skins["gold"], skin);
        assert_eq!(back.default_skins.button.as_deref(), Some("gold"));
    }
}
