//! UI 런타임 — 화면 스택, 입력/클릭 판정, 이벤트 큐, 글리프 아틀라스, 렌더 명령 생성.
//!
//! `nexus-ui` 는 wgpu·egui·winit·파일 시스템을 전혀 모른다.
//! 오직 [`nexus_render::RenderCommand`] 를 내보내고, 폰트·그림 바이트는 호출자가 넘긴다.

use std::collections::{BTreeMap, BTreeSet};

use nexus_assets::GlyphSheet;
use nexus_core::Vec2;
use nexus_render::{
    DrawLayer, QuadBlend, RenderCommand, Renderer, SCREEN_DEPTH, Space, TextureId, UvRect,
};

use crate::catalog::{Value, ValueSource};
use crate::error::UiError;
use crate::format::{
    BarDir, ImageFit, Rect, Screen, Style, TextAlign, Theme, TransitionKind, Widget, WidgetKind,
};
use crate::layout::{
    FallbackMetrics, LaidWidget, LayoutEngine, TextMetrics, lookup_bool, lookup_ratio,
    lookup_string,
};
use crate::skin::{Skin, SkinImage};

/// UI 의 깊이 한 칸. 큰 창은 전투 화면 위에 위젯 수백 개를 쌓으므로 `DEPTH_LAYER` 보다 촘촘하다 —
/// 넘치면 뒤쪽 위젯이 화면에서 사라진다. 그래도 깊이 버퍼의 해상도보다는 두 자릿수 크다.
const UI_LAYER: f32 = 2e-5;
/// 겹친 화면을 모두 합쳐 2000 개까지 들어간다.
const _: () =
    assert!(SCREEN_DEPTH / (UI_LAYER * BIAS_SLOTS) >= 1.9 * crate::layout::MAX_LAID_WIDGETS as f32);

/// 위젯 하나가 쓰는 깊이 칸 수.
const BIAS_SLOTS: f32 = 6.0;
const BIAS_EDGE: f32 = 1.0;
const BIAS_BACK: f32 = 2.0;
const BIAS_FILL: f32 = 3.0;
const BIAS_FRAME: f32 = 3.5;
const BIAS_TEXT: f32 = 4.0;
const BIAS_SELECT: f32 = 5.0;

/// 편집기용 테두리 색.
const COLOR_SELECT: [f32; 4] = [1.0, 0.82, 0.22, 1.0];
const COLOR_GUIDE: [f32; 4] = [0.45, 0.65, 0.90, 0.50];
const COLOR_MISSING: [f32; 4] = [0.95, 0.30, 0.72, 0.95];

/// 한 프레임의 포인터 입력 (뷰포트 기준 화면 픽셀 좌표).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UiInput {
    /// 커서 위치 (뷰포트 좌상단 원점, 픽셀). 뷰포트 밖이면 `None`.
    pub cursor: Option<Vec2>,
    /// 왼쪽 버튼이 눌려 있는가.
    pub left_down: bool,
    /// 이번 프레임에 왼쪽 버튼을 막 눌렀는가.
    pub left_pressed: bool,
    /// 이번 프레임에 왼쪽 버튼을 막 뗐는가.
    pub left_released: bool,
    /// 마우스 휠 이동량.
    pub wheel: f32,
}

/// 위젯 클릭 등으로 발생한 UI 이벤트 (요구사항 6).
#[derive(Clone, Debug, PartialEq)]
pub struct UiEvent {
    pub name: String,
    pub args: Vec<Value>,
    pub screen: String,
    pub widget_id: String,
}

/// 디자이너 앱이 미리보기 위에 선택 테두리·편집 안내선을 얹을 때 쓰는 선택지.
#[derive(Clone, Copy, Debug, Default)]
pub struct DrawOptions<'a> {
    pub selected: Option<&'a str>,
    pub editing: bool,
    pub hidden_ids: Option<&'a BTreeSet<String>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SkinState {
    Normal,
    Hover,
    Press,
    Selected,
}

/// 화면 스택 한 칸.
#[derive(Clone, Debug)]
struct StackEntry {
    id: String,
    screen: Screen,
    age: f32,
}

/// 크기별 글리프 아틀라스 한 장.
#[derive(Debug)]
struct BakedFont {
    px: u32,
    sheet: GlyphSheet,
    texture: TextureId,
}

/// 아틀라스 묶음 + `TextMetrics` 구현.
#[derive(Debug, Default)]
struct GlyphBank {
    bytes: Option<Vec<u8>>,
    /// 화면 픽셀 높이 `px` → 구워 둔 글리프 시트 + 텍스처.
    sheets: BTreeMap<u32, BakedFont>,
    /// 화면·부품·값에서 수집한 모든 글자.
    chars: BTreeSet<char>,
    /// 등록된 이미지 크기 캐시 (레이아웃 측정용).
    textures: BTreeMap<String, (TextureId, (u32, u32))>,
}

impl GlyphBank {
    fn quantize_px(theme: &Theme, scale: f32) -> u32 {
        let base = (theme.font.size.max(1) * theme.scale.max(1)) as f32;
        (base * scale.max(0.25)).round().clamp(8.0, 128.0) as u32
    }

    fn sheet_for(&self, px: u32) -> Option<&BakedFont> {
        if let Some(exact) = self.sheets.get(&px) {
            return Some(exact);
        }
        // 가장 가까운 크기의 시트를 찾아 폴백
        self.sheets.values().min_by_key(|f| f.px.abs_diff(px))
    }
}

struct RuntimeMetrics<'a> {
    theme: &'a Theme,
    bank: &'a GlyphBank,
}

impl TextMetrics for RuntimeMetrics<'_> {
    fn measure(&self, text: &str, scale: f32) -> (f32, f32) {
        let target_px = GlyphBank::quantize_px(self.theme, scale);
        if let Some(baked) = self.bank.sheet_for(target_px) {
            let ratio = target_px as f32 / baked.px.max(1) as f32;
            return (
                baked.sheet.width(text) as f32 * ratio,
                baked.sheet.line_height() as f32 * ratio,
            );
        }
        FallbackMetrics::from_theme(self.theme).measure(text, scale)
    }

    fn line_height(&self, scale: f32) -> f32 {
        let target_px = GlyphBank::quantize_px(self.theme, scale);
        if let Some(baked) = self.bank.sheet_for(target_px) {
            let ratio = target_px as f32 / baked.px.max(1) as f32;
            return baked.sheet.line_height() as f32 * ratio;
        }
        FallbackMetrics::from_theme(self.theme).line_height(scale)
    }

    fn image_size(&self, path: &str, region: Option<(u32, u32, u32, u32)>) -> (u32, u32) {
        if let Some((_, _, w, h)) = region {
            return (w.max(1), h.max(1));
        }
        self.bank
            .textures
            .get(path)
            .map_or((32, 32), |&(_, size)| size)
    }
}

/// 페인터 순서를 지키며 텍스처 배치를 합치기 위한 임시 쿼드.
#[derive(Clone, Copy, Debug)]
struct PendingQuad {
    texture: TextureId,
    bounds: Rect,
    cmd: RenderCommand,
}

/// 화면 스택과 렌더·입력 상태를 관리하는 공용 UI 런타임 (요구사항 6).
#[derive(Debug)]
pub struct Ui {
    theme: Theme,
    stack: Vec<StackEntry>,
    parts: BTreeMap<String, Screen>,
    bank: GlyphBank,
    /// 현재 마우스가 올라간 위젯의 `(화면 id, hit_key)`.
    hover: Option<(String, String)>,
    /// 누르고 있는 위젯의 `(화면 id, hit_key)`.
    pressed: Option<(String, String)>,
    /// 이번 프레임에 쌓인 이벤트.
    events: Vec<UiEvent>,
    /// 직전 프레임에서 UI 가 클릭을 소비했는가.
    consumed_click: bool,
    /// 프레임마다 재사용하는 레이아웃 버퍼 (할당 최소화).
    laid_buf: Vec<Vec<LaidWidget>>,
    /// 프레임마다 재사용하는 쿼드 배처 버퍼.
    quad_buf: Vec<PendingQuad>,
    emitted_buf: Vec<bool>,
}

impl Ui {
    /// 테마로 빈 UI 런타임을 만든다.
    #[must_use]
    pub fn new(theme: Theme) -> Self {
        let mut bank = GlyphBank::default();
        bank.chars.extend("0123456789 .,:%+-/·…!()[]".chars());
        Self {
            theme,
            stack: Vec::new(),
            parts: BTreeMap::new(),
            bank,
            hover: None,
            pressed: None,
            events: Vec::new(),
            consumed_click: false,
            laid_buf: Vec::new(),
            quad_buf: Vec::new(),
            emitted_buf: Vec::new(),
        }
    }

    /// 현재 테마 참조.
    #[must_use]
    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    /// 테마를 교체한다 (핫 리로드·편집기용).
    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
    }

    /// 재사용 부품을 등록한다 (`name` 예: `"weapon_row"`).
    pub fn register_part(&mut self, name: impl Into<String>, part: Screen) {
        collect_screen_chars(&part, &mut self.bank.chars);
        self.parts.insert(name.into(), part);
    }

    /// 등록된 부품 맵.
    #[must_use]
    pub fn parts(&self) -> &BTreeMap<String, Screen> {
        &self.parts
    }

    /// 부품을 통째로 갈아 끼운다.
    pub fn set_parts(&mut self, parts: BTreeMap<String, Screen>) {
        for part in parts.values() {
            collect_screen_chars(part, &mut self.bank.chars);
        }
        self.parts = parts;
    }

    /// GPU 에 올린 이미지 텍스처를 경로 이름으로 등록한다.
    pub fn register_texture(
        &mut self,
        path: impl Into<String>,
        texture: TextureId,
        size: (u32, u32),
    ) {
        self.bank.textures.insert(path.into(), (texture, size));
    }

    /// 등록된 텍스처를 조회한다.
    #[must_use]
    pub fn texture(&self, path: &str) -> Option<(TextureId, (u32, u32))> {
        self.bank.textures.get(path).copied()
    }

    /// 등록된 모든 이미지 경로 집합.
    #[must_use]
    pub fn texture_paths(&self) -> BTreeSet<String> {
        self.bank.textures.keys().cloned().collect()
    }

    /// TTF/OTF 폰트 파일 바이트를 설정한다 (호출자가 파일에서 읽어 넘긴다).
    pub fn set_font_bytes(&mut self, bytes: Vec<u8>) {
        self.bank.bytes = Some(bytes);
        self.bank.sheets.clear();
    }

    /// 동적 값(무기 이름·기록·목표 문구 등)의 글자를 아틀라스 굽기 목록에 추가한다.
    pub fn note_text(&mut self, text: &str) {
        for ch in text.chars() {
            if !self.bank.chars.contains(&ch) {
                self.bank.chars.insert(ch);
            }
        }
    }

    /// [`ValueSource`] 에서 흔히 오는 문자열들을 일괄 수집한다 (카탈로그의 값·목록 키 기준).
    pub fn note_catalog_values(
        &mut self,
        catalog: &crate::catalog::Catalog,
        values: &dyn ValueSource,
    ) {
        for v in &catalog.values {
            if let Some(val) = values.value(&v.name)
                && let Some(s) = val.as_str()
            {
                self.note_text(s);
            }
        }
        for l in &catalog.lists {
            if let Some(rows) = values.list(&l.name) {
                for row in rows {
                    for val in row.values() {
                        if let Some(s) = val.as_str() {
                            self.note_text(s);
                        }
                    }
                }
            }
        }
    }

    /// 필요한 모든 글자 크기의 글리프 아틀라스를 굽고 GPU 에 올린다. **프레임 바깥에서** 호출한다.
    ///
    /// 이미 모든 글자를 담고 있으면 아무 일도 하지 않는다.
    pub fn ensure_glyphs(&mut self, renderer: &mut dyn Renderer) -> Result<(), UiError> {
        let Some(bytes) = self.bank.bytes.as_ref() else {
            return Ok(());
        };
        // 현재 스택과 부품의 문구·글자 크기를 모은다.
        let mut needed_px = BTreeSet::new();
        needed_px.insert(GlyphBank::quantize_px(&self.theme, 1.0));
        for entry in &self.stack {
            collect_screen_chars(&entry.screen, &mut self.bank.chars);
            collect_screen_sizes(&entry.screen.widgets, &self.theme, &mut needed_px);
        }
        for part in self.parts.values() {
            collect_screen_chars(part, &mut self.bank.chars);
            collect_screen_sizes(&part.widgets, &self.theme, &mut needed_px);
        }

        for px in needed_px {
            let needs_rebuild = match self.bank.sheets.get(&px) {
                Some(baked) => !baked.sheet.covers(self.bank.chars.iter().copied()),
                None => true,
            };
            if !needs_rebuild {
                continue;
            }
            let sheet = GlyphSheet::rasterize(bytes, px, self.bank.chars.iter().copied())
                .map_err(|e| UiError::Render(format!("글자 아틀라스({px}px): {e}")))?;
            let label = format!("ui-glyphs-{px}");
            let texture = renderer
                .load_texture(&sheet.image().desc(&label))
                .map_err(|e| UiError::Render(e.to_string()))?;
            if let Some(old) = self
                .bank
                .sheets
                .insert(px, BakedFont { px, sheet, texture })
            {
                let _ = renderer.unload_texture(old.texture);
            }
        }
        Ok(())
    }

    /// 화면을 스택 맨 위에 연다 (같은 id 가 이미 있으면 교체하고 맨 위로).
    pub fn push(&mut self, id: impl Into<String>, screen: Screen) {
        let id = id.into();
        collect_screen_chars(&screen, &mut self.bank.chars);
        self.stack.retain(|e| e.id != id);
        self.stack.push(StackEntry {
            id,
            screen,
            age: 0.0,
        });
    }

    /// 스택 맨 위 화면을 닫고 돌려준다.
    pub fn pop(&mut self) -> Option<(String, Screen)> {
        self.stack.pop().map(|e| (e.id, e.screen))
    }

    /// 스택 맨 위 화면의 `(id, &Screen)`.
    #[must_use]
    pub fn top(&self) -> Option<(&str, &Screen)> {
        self.stack.last().map(|e| (e.id.as_str(), &e.screen))
    }

    /// 열려 있는 화면 id 목록 (아래 → 위).
    #[must_use]
    pub fn stack_ids(&self) -> Vec<&str> {
        self.stack.iter().map(|e| e.id.as_str()).collect()
    }

    /// 스택을 전부 비운다.
    pub fn clear(&mut self) {
        self.stack.clear();
        self.hover = None;
        self.pressed = None;
    }

    /// 열려 있는 화면의 내용을 교체한다 (핫 리로드·편집기 실시간 반영용).
    pub fn replace_screen(&mut self, id: &str, screen: Screen) {
        collect_screen_chars(&screen, &mut self.bank.chars);
        if let Some(entry) = self.stack.iter_mut().find(|e| e.id == id) {
            entry.screen = screen;
        }
    }

    /// 전환 효과 미리보기를 위해 지정 화면의 경과 시간을 0 으로 되감는다.
    pub fn replay_transition(&mut self, id: &str) {
        if let Some(entry) = self.stack.iter_mut().find(|e| e.id == id) {
            entry.age = 0.0;
        }
    }

    /// 열린 화면 중 하나라도 `pause: true` 인가 (엔진이 시뮬레이션을 멈출지 판단).
    #[must_use]
    pub fn wants_pause(&self) -> bool {
        self.stack.iter().any(|e| e.screen.pause)
    }

    /// 열린 화면 중 하나라도 `cursor: true` 인가 (엔진이 마우스 잠금을 풀지 판단).
    #[must_use]
    pub fn wants_cursor(&self) -> bool {
        self.stack.iter().any(|e| e.screen.cursor)
    }

    /// 직전 프레임에 UI 가 클릭을 소비했는가.
    #[must_use]
    pub fn consumed_click(&self) -> bool {
        self.consumed_click
    }

    /// 쌓인 이벤트를 모두 꺼내고 큐를 비운다.
    pub fn drain_events(&mut self) -> Vec<UiEvent> {
        std::mem::take(&mut self.events)
    }

    /// 현재 최상위 화면의 레이아웃 결과를 돌려준다 (디자이너 피킹·드래그용).
    #[must_use]
    pub fn layout_screen(
        &self,
        screen: &Screen,
        values: &dyn ValueSource,
        viewport: (f32, f32),
        hidden_ids: Option<&BTreeSet<String>>,
    ) -> Vec<LaidWidget> {
        let metrics = RuntimeMetrics {
            theme: &self.theme,
            bank: &self.bank,
        };
        LayoutEngine::new(&self.theme, &self.parts, &metrics)
            .with_hidden(hidden_ids)
            .layout(screen, values, viewport)
    }

    /// 한 프레임을 실행한다: 레이아웃 + 클릭 판정 + 이벤트 생성 + 렌더 명령 출력 (요구사항 6).
    pub fn frame(
        &mut self,
        viewport: (f32, f32),
        values: &dyn ValueSource,
        input: &UiInput,
        dt: f32,
        out: &mut Vec<RenderCommand>,
    ) {
        self.frame_with_options(viewport, values, input, dt, &DrawOptions::default(), out);
    }

    /// 편집기 선택지(`DrawOptions`)를 포함해 한 프레임을 실행한다.
    pub fn frame_with_options(
        &mut self,
        viewport: (f32, f32),
        values: &dyn ValueSource,
        input: &UiInput,
        dt: f32,
        options: &DrawOptions<'_>,
        out: &mut Vec<RenderCommand>,
    ) {
        self.consumed_click = false;
        for entry in &mut self.stack {
            entry.age += dt.max(0.0);
        }
        if self.stack.is_empty() {
            self.hover = None;
            self.pressed = None;
            return;
        }

        // 1) 화면별 레이아웃 계산 (버퍼 재사용)
        let n = self.stack.len();
        if self.laid_buf.len() < n {
            self.laid_buf.resize_with(n, Vec::new);
        }
        {
            let metrics = RuntimeMetrics {
                theme: &self.theme,
                bank: &self.bank,
            };
            let engine = LayoutEngine::new(&self.theme, &self.parts, &metrics)
                .with_hidden(options.hidden_ids);
            for (i, entry) in self.stack.iter().enumerate() {
                engine.layout_into(&entry.screen, values, viewport, &mut self.laid_buf[i]);
            }
        }

        // 2) 클릭·호버 판정 (편집 모드가 아닐 때만 — 위 화면부터, modal 이면 아래를 막는다)
        if !options.editing {
            self.process_input(input);
        } else {
            self.hover = None;
            self.pressed = None;
        }

        // 3) 렌더 명령 생성
        out.push(RenderCommand::SetSpace(Space::Screen));
        out.push(RenderCommand::SetLayer(DrawLayer::Overlay));
        out.push(RenderCommand::SetBlend(QuadBlend::Alpha));

        let base_style = self.theme.style;
        let mut base_bias = 0.0_f32;
        for i in 0..n {
            let screen_id = self.stack[i].id.clone();
            let modal = self.stack[i].screen.modal;
            let transition = self.stack[i].screen.transition;
            let age = self.stack[i].age;

            self.quad_buf.clear();
            let first_out = out.len();

            // 모달이거나 다른 화면 위에 뜬 창은 어두운 덮개를 깐다
            if modal && i > 0 {
                let full = Rect::new(0.0, 0.0, viewport.0, viewport.1);
                push_solid(
                    full,
                    base_style.backdrop,
                    (base_bias + BIAS_BACK) * UI_LAYER,
                    &mut self.quad_buf,
                );
                base_bias += BIAS_SLOTS;
            }

            let laid_len = self.laid_buf[i].len();
            for j in 0..laid_len {
                let item = self.laid_buf[i][j].clone();
                self.emit_widget(&screen_id, &item, base_style, base_bias, values, options);
                base_bias += BIAS_SLOTS;
            }

            // 페인터 순서를 지키며 같은 텍스처끼리 배치 합치기
            self.flush_batched(out);

            // 전환 효과 적용
            if let Some(tr) = transition
                && !options.editing
            {
                let t01 = (age * 1000.0 / tr.ms.max(1) as f32).min(1.0);
                if t01 < 1.0 {
                    let eased = 1.0 - (1.0 - t01).powi(3);
                    apply_transition(tr.kind, eased, viewport, &mut out[first_out..]);
                }
            }
        }

        out.push(RenderCommand::SetBlend(QuadBlend::Normal));
        out.push(RenderCommand::SetSpace(Space::World));
    }

    fn process_input(&mut self, input: &UiInput) {
        let Some(cursor) = input.cursor else {
            self.hover = None;
            if input.left_released {
                self.pressed = None;
            }
            return;
        };

        let mut hit: Option<(String, String, String, String, Vec<Value>)> = None;
        let mut blocked_by_modal = false;

        for i in (0..self.stack.len()).rev() {
            let entry = &self.stack[i];
            if let Some(found) = self.laid_buf[i]
                .iter()
                .rev()
                .find(|item| item.click_event.is_some() && item.rect.contains(cursor))
                && let Some((ev, args)) = &found.click_event
            {
                hit = Some((
                    entry.id.clone(),
                    found.hit_key.clone(),
                    found.widget_id.clone(),
                    ev.clone(),
                    args.clone(),
                ));
                break;
            }
            if entry.screen.modal {
                blocked_by_modal = true;
                break;
            }
        }

        self.hover = hit.as_ref().map(|(s, k, ..)| (s.clone(), k.clone()));

        if input.left_pressed {
            if let Some((screen, key, widget_id, ev, args)) = &hit {
                self.pressed = Some((screen.clone(), key.clone()));
                self.consumed_click = true;
                if input.left_released {
                    self.events.push(UiEvent {
                        name: ev.clone(),
                        args: args.clone(),
                        screen: screen.clone(),
                        widget_id: widget_id.clone(),
                    });
                    self.pressed = None;
                }
                return;
            }
            if blocked_by_modal {
                self.consumed_click = true;
            }
        }

        if input.left_released {
            if let (Some(pressed), Some((screen, key, widget_id, ev, args))) = (&self.pressed, &hit)
                && pressed.0 == *screen
                && pressed.1 == *key
            {
                self.events.push(UiEvent {
                    name: ev.clone(),
                    args: args.clone(),
                    screen: screen.clone(),
                    widget_id: widget_id.clone(),
                });
                self.consumed_click = true;
            }
            self.pressed = None;
        }
    }

    fn emit_widget(
        &mut self,
        screen_id: &str,
        item: &LaidWidget,
        base_style: Style,
        base_bias: f32,
        values: &dyn ValueSource,
        options: &DrawOptions<'_>,
    ) {
        let s = self.theme.scale.max(1) as f32;
        let st = item.style.apply(base_style);
        let r = item.rect;
        let bias = |slot: f32| (base_bias + slot) * UI_LAYER;
        let bw = (st.border_width * s).max(1.0);
        let is_hover = self
            .hover
            .as_ref()
            .is_some_and(|(sid, key)| sid == screen_id && key == &item.hit_key);
        let is_pressed = self
            .pressed
            .as_ref()
            .is_some_and(|(sid, key)| sid == screen_id && key == &item.hit_key);

        match &item.kind {
            WidgetKind::Panel { frame } => {
                // 목록·격자의 줄/칸 엔트리인 경우
                if item.is_part_child && item.row.is_some() && item.hit_key.contains('#') {
                    let state = if is_pressed {
                        SkinState::Press
                    } else if is_hover {
                        SkinState::Hover
                    } else if item.item_selected {
                        SkinState::Selected
                    } else {
                        SkinState::Normal
                    };
                    let skinned = self
                        .skin_for(item)
                        .is_some_and(|skin| self.draw_skin_state(&skin, state, r, bias(BIAS_BACK)));
                    if !skinned {
                        if *frame {
                            push_solid(
                                r.grow(bw * 0.5),
                                if item.item_selected {
                                    st.slot_selected
                                } else {
                                    st.slot_edge
                                },
                                bias(BIAS_EDGE),
                                &mut self.quad_buf,
                            );
                            push_solid(
                                r,
                                if is_hover { st.row_hover } else { st.slot_back },
                                bias(BIAS_BACK),
                                &mut self.quad_buf,
                            );
                        } else if is_hover {
                            push_solid(r, st.row_hover, bias(BIAS_BACK), &mut self.quad_buf);
                        } else if item.item_selected {
                            push_solid(r, st.row_selected, bias(BIAS_BACK), &mut self.quad_buf);
                        }
                    }
                    if let Some(txt) = &item.resolved_text {
                        let (_, th) = self.measure_text(txt, 1.0);
                        let at = Rect::new(r.x + 6.0 * s, r.y + (r.h - th) * 0.5, r.w, th);
                        self.draw_text(
                            txt,
                            at,
                            1.0,
                            TextAlign::Left,
                            st.text,
                            st.text_shadow,
                            bias(BIAS_TEXT),
                        );
                    }
                } else if *frame {
                    let skinned = self.skin_for(item).is_some_and(|skin| {
                        self.draw_skin_state(&skin, SkinState::Normal, r, bias(BIAS_BACK))
                    });
                    if !skinned {
                        // 코믹 잉크 화풍: 굵은 외곽선 + 바탕
                        push_solid(
                            r.grow(bw),
                            st.panel_edge,
                            bias(BIAS_EDGE),
                            &mut self.quad_buf,
                        );
                        push_solid(r, st.panel_back, bias(BIAS_BACK), &mut self.quad_buf);
                    }
                } else if options.editing && !item.is_part_child {
                    push_outline(r, COLOR_GUIDE, bias(BIAS_EDGE), 1.0, &mut self.quad_buf);
                }
            }
            WidgetKind::Fill { color, alpha_value } => {
                let mult = alpha_value
                    .as_deref()
                    .map_or(1.0, |name| lookup_ratio(name, values, item.row.as_ref()));
                let a = (color.3 * mult).clamp(0.0, 1.0);
                if a > 0.001 {
                    push_solid(
                        r,
                        [color.0, color.1, color.2, a],
                        bias(BIAS_BACK),
                        &mut self.quad_buf,
                    );
                } else if options.editing && !item.is_part_child {
                    push_outline(r, COLOR_GUIDE, bias(BIAS_EDGE), 1.0, &mut self.quad_buf);
                }
            }
            WidgetKind::Image {
                path,
                value,
                region,
                border,
                tint,
                fit,
                pad_color,
            } => {
                let resolved_path = value
                    .as_deref()
                    .and_then(|v| lookup_string(v, values, item.row.as_ref()))
                    .unwrap_or_else(|| path.clone());
                let tint_arr = [tint.0, tint.1, tint.2, tint.3];
                self.draw_image(
                    &resolved_path,
                    *region,
                    *border,
                    tint_arr,
                    *fit,
                    *pad_color,
                    r,
                    bias(BIAS_BACK),
                );
            }
            WidgetKind::Text { align, .. } => {
                let text = item.resolved_text.as_deref().unwrap_or("");
                self.draw_text(
                    text,
                    r,
                    item.text_scale,
                    *align,
                    st.text,
                    st.text_shadow,
                    bias(BIAS_TEXT),
                );
            }
            WidgetKind::Paragraph { .. } => {
                let text = item.resolved_text.as_deref().unwrap_or("");
                let lines = self.wrap_text(text, r.w, item.text_scale);
                let lh = self.line_height(item.text_scale);
                for (idx, line) in lines.iter().enumerate() {
                    let y = r.y + idx as f32 * lh;
                    if item.has_fixed_size && y + lh > r.y + r.h + 1.0 {
                        break;
                    }
                    let at = Rect::new(r.x, y, r.w, lh);
                    self.draw_text(
                        line,
                        at,
                        item.text_scale,
                        TextAlign::Left,
                        st.text,
                        st.text_shadow,
                        bias(BIAS_TEXT),
                    );
                }
            }
            WidgetKind::Bar { value, dir, color } => {
                let t = lookup_ratio(value, values, item.row.as_ref());
                let fill_color = [color.0, color.1, color.2, color.3];
                if let Some(skin) = self.skin_for(item) {
                    self.draw_skinned_bar(skin, t, *dir, fill_color, r, &bias);
                } else {
                    push_solid(r.grow(bw), st.bar_edge, bias(BIAS_EDGE), &mut self.quad_buf);
                    push_solid(r, st.bar_back, bias(BIAS_BACK), &mut self.quad_buf);
                    if t > 0.0 {
                        push_solid(
                            bar_fraction(r, *dir, t),
                            fill_color,
                            bias(BIAS_FILL),
                            &mut self.quad_buf,
                        );
                    }
                }
            }
            WidgetKind::Button { .. } => {
                let label = item.resolved_text.as_deref().unwrap_or("");
                let state = if is_pressed {
                    SkinState::Press
                } else if is_hover {
                    SkinState::Hover
                } else {
                    SkinState::Normal
                };
                let skin_opt = self.skin_for(item);
                let skinned = skin_opt
                    .as_ref()
                    .is_some_and(|skin| self.draw_skin_state(skin, state, r, bias(BIAS_BACK)));
                let text_color = if skinned {
                    let skin = skin_opt.as_ref().expect("위에서 확인");
                    if state == SkinState::Normal {
                        skin.text.unwrap_or(st.text)
                    } else {
                        skin.text_hover.or(skin.text).unwrap_or(st.text)
                    }
                } else {
                    let back = match state {
                        SkinState::Press => st.button_press,
                        SkinState::Hover => st.button_hover,
                        _ => st.button_back,
                    };
                    push_solid(
                        r.grow(bw),
                        st.button_edge,
                        bias(BIAS_EDGE),
                        &mut self.quad_buf,
                    );
                    push_solid(r, back, bias(BIAS_BACK), &mut self.quad_buf);
                    if state == SkinState::Hover {
                        // 밝은 강조 바탕에서는 어두운 글자로 대비 확보
                        let lum = back[0] * 0.3 + back[1] * 0.59 + back[2] * 0.11;
                        if lum > 0.55 {
                            [0.05, 0.05, 0.07, 1.0]
                        } else {
                            st.text
                        }
                    } else {
                        st.text
                    }
                };
                let (_, th) = self.measure_text(label, 1.0);
                let dy = if state == SkinState::Press { s } else { 0.0 };
                let at = Rect::new(r.x, r.y + (r.h - th) * 0.5 + dy, r.w, th);
                let shadow = if text_color[0] < 0.2 {
                    [0.0; 4]
                } else {
                    st.text_shadow
                };
                self.draw_text(
                    label,
                    at,
                    1.0,
                    TextAlign::Center,
                    text_color,
                    shadow,
                    bias(BIAS_TEXT),
                );
            }
            WidgetKind::Crosshair {
                spread,
                invert,
                hit,
                color,
                hit_color,
                thickness,
                length,
                gap,
                dot,
            } => {
                let raw = if spread.trim().is_empty() {
                    0.0
                } else {
                    lookup_ratio(spread, values, item.row.as_ref())
                };
                let open = if *invert { 1.0 - raw } else { raw };
                let is_hit = hit
                    .as_deref()
                    .is_some_and(|h| lookup_bool(h, values, item.row.as_ref()));
                let col = if is_hit {
                    [hit_color.0, hit_color.1, hit_color.2, hit_color.3]
                } else {
                    [color.0, color.1, color.2, color.3]
                };
                let c = r.center();
                let thick = (*thickness * s).max(1.0);
                let len = (*length * s * (0.35 + 0.65 * open)).max(2.0);
                let g = *gap * s * (0.25 + 0.75 * open) + 1.5 * s;
                let ink = [0.02, 0.02, 0.03, 0.85];
                let bars = [
                    Rect::new(c.x - g - len, c.y - thick * 0.5, len, thick),
                    Rect::new(c.x + g, c.y - thick * 0.5, len, thick),
                    Rect::new(c.x - thick * 0.5, c.y - g - len, thick, len),
                    Rect::new(c.x - thick * 0.5, c.y + g, thick, len),
                ];
                for bar in bars {
                    push_solid(bar.grow(s), ink, bias(BIAS_EDGE), &mut self.quad_buf);
                    push_solid(bar, col, bias(BIAS_FILL), &mut self.quad_buf);
                }
                if *dot || open < 0.15 {
                    let ds = (thick * 1.1).max(2.0);
                    let dot_r = Rect::new(c.x - ds * 0.5, c.y - ds * 0.5, ds, ds);
                    push_solid(dot_r.grow(s), ink, bias(BIAS_EDGE), &mut self.quad_buf);
                    push_solid(dot_r, col, bias(BIAS_FILL), &mut self.quad_buf);
                }
                // 명중 시 대각선 X 표시
                if is_hit {
                    let diag_g = (g + 2.0 * s).max(4.0 * s);
                    let diag_l = (len * 0.85).max(5.0 * s);
                    for (sx, sy) in [(-1.0_f32, -1.0_f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                        let angle = sy.atan2(sx);
                        let dist = diag_g + diag_l * 0.5;
                        let center = Vec2::new(
                            c.x + sx * std::f32::consts::FRAC_1_SQRT_2 * dist,
                            c.y + sy * std::f32::consts::FRAC_1_SQRT_2 * dist,
                        );
                        let b = Rect::new(
                            center.x - diag_l * 0.5,
                            center.y - diag_l * 0.5,
                            diag_l,
                            diag_l,
                        );
                        self.quad_buf.push(PendingQuad {
                            texture: TextureId::WHITE,
                            bounds: b,
                            cmd: RenderCommand::DrawRect {
                                center,
                                size: Vec2::new(diag_l, thick),
                                rotation: angle,
                                z: 0.0,
                                depth_bias: bias(BIAS_FRAME),
                                color: col,
                                uv: UvRect::FULL,
                                texture: TextureId::WHITE,
                            },
                        });
                    }
                }
            }
            WidgetKind::List { .. } | WidgetKind::Grid { .. } | WidgetKind::Part { .. } => {
                if options.editing && !item.is_part_child {
                    push_outline(r, COLOR_GUIDE, bias(BIAS_EDGE), 1.0, &mut self.quad_buf);
                }
            }
        }

        if options.editing
            && !item.is_part_child
            && options.selected == Some(item.widget_id.as_str())
        {
            push_outline(
                r.grow(s),
                COLOR_SELECT,
                bias(BIAS_SELECT),
                (2.0 * s).max(2.0),
                &mut self.quad_buf,
            );
        }
    }

    fn skin_for(&self, item: &LaidWidget) -> Option<Skin> {
        let name = match &item.skin {
            Some(s) if s.is_empty() => return None,
            Some(s) => s.as_str(),
            None => self.theme.default_skins.get(item.kind.skin_role()?)?,
        };
        self.theme.skins.get(name).cloned()
    }

    fn draw_skin_state(&mut self, skin: &Skin, state: SkinState, r: Rect, bias: f32) -> bool {
        let own = match state {
            SkinState::Normal => skin.normal.as_ref(),
            SkinState::Hover => skin.hover.as_ref(),
            SkinState::Press => skin.press.as_ref(),
            SkinState::Selected => skin.selected.as_ref(),
        };
        if let Some(img) = own {
            return self.draw_skin_image(img, [1.0; 4], r, bias);
        }
        let Some(normal) = skin.normal.as_ref() else {
            return false;
        };
        match state {
            SkinState::Press => self.draw_skin_image(normal, [0.72, 0.72, 0.72, 1.0], r, bias),
            SkinState::Hover | SkinState::Selected => {
                let drawn = self.draw_skin_image(normal, [1.0; 4], r, bias);
                if drawn {
                    let glow = if state == SkinState::Hover {
                        [1.0, 1.0, 1.0, 0.16]
                    } else {
                        [1.0, 0.85, 0.35, 0.24]
                    };
                    push_solid(
                        r.grow(-(self.theme.scale.max(1) as f32)),
                        glow,
                        bias + UI_LAYER * 0.25,
                        &mut self.quad_buf,
                    );
                }
                drawn
            }
            SkinState::Normal => self.draw_skin_image(normal, [1.0; 4], r, bias),
        }
    }

    fn draw_skin_image(&mut self, img: &SkinImage, tint: [f32; 4], r: Rect, bias: f32) -> bool {
        let Some(&(texture, size)) = self.bank.textures.get(&img.image) else {
            return false;
        };
        let (x, y, w, h) = img.region.unwrap_or((0, 0, size.0, size.1));
        if x + w > size.0 || y + h > size.1 || w == 0 || h == 0 {
            return false;
        }
        if img.border > 0 && img.border * 2 < w.min(h) {
            let b = img.edge.unwrap_or(img.border) as f32 * self.theme.scale.max(1) as f32;
            push_nine_slice(
                texture,
                size,
                (x as f32, y as f32, w as f32, h as f32),
                img.border as f32,
                b,
                tint,
                r,
                bias,
                &mut self.quad_buf,
            );
        } else {
            push_textured(
                r,
                texture,
                UvRect::from_pixels(x, y, w, h, size),
                tint,
                bias,
                &mut self.quad_buf,
            );
        }
        true
    }

    fn draw_skinned_bar(
        &mut self,
        skin: Skin,
        t: f32,
        dir: BarDir,
        color: [f32; 4],
        r: Rect,
        bias: &dyn Fn(f32) -> f32,
    ) {
        let s = self.theme.scale.max(1) as f32;
        if let Some(back) = &skin.normal {
            self.draw_skin_image(back, [1.0; 4], r, bias(BIAS_BACK));
        }
        let (l, tp, rt, b) = skin.fill_inset;
        let inner = Rect::new(
            r.x + l as f32 * s,
            r.y + tp as f32 * s,
            (r.w - (l + rt) as f32 * s).max(0.0),
            (r.h - (tp + b) as f32 * s).max(0.0),
        );
        let tint = if skin.tint_fill { color } else { [1.0; 4] };
        let drawn = skin
            .fill
            .as_ref()
            .is_some_and(|f| self.draw_skin_cropped(f, t, dir, tint, inner, bias(BIAS_FILL)));
        if !drawn && t > 0.0 {
            push_solid(
                bar_fraction(inner, dir, t),
                color,
                bias(BIAS_FILL),
                &mut self.quad_buf,
            );
        }
        if let Some(frame) = &skin.frame {
            self.draw_skin_image(frame, [1.0; 4], r, bias(BIAS_FRAME));
        }
    }

    fn draw_skin_cropped(
        &mut self,
        img: &SkinImage,
        t: f32,
        dir: BarDir,
        tint: [f32; 4],
        r: Rect,
        bias: f32,
    ) -> bool {
        let Some(&(texture, size)) = self.bank.textures.get(&img.image) else {
            return false;
        };
        let (x, y, w, h) = img.region.unwrap_or((0, 0, size.0, size.1));
        if x + w > size.0 || y + h > size.1 || w == 0 || h == 0 {
            return false;
        }
        let t = t.clamp(0.0, 1.0);
        if t <= 0.0 {
            return true;
        }
        let shown = bar_fraction(r, dir, t);
        let (iw, ih) = (size.0 as f32, size.1 as f32);
        let (xf, yf, wf, hf) = (x as f32, y as f32, w as f32, h as f32);
        let uv = match dir {
            BarDir::LeftToRight => UvRect {
                min: Vec2::new(xf / iw, yf / ih),
                max: Vec2::new((xf + wf * t) / iw, (yf + hf) / ih),
            },
            BarDir::RightToLeft => UvRect {
                min: Vec2::new((xf + wf * (1.0 - t)) / iw, yf / ih),
                max: Vec2::new((xf + wf) / iw, (yf + hf) / ih),
            },
            BarDir::TopToBottom => UvRect {
                min: Vec2::new(xf / iw, yf / ih),
                max: Vec2::new((xf + wf) / iw, (yf + hf * t) / ih),
            },
            BarDir::BottomToTop => UvRect {
                min: Vec2::new(xf / iw, (yf + hf * (1.0 - t)) / ih),
                max: Vec2::new((xf + wf) / iw, (yf + hf) / ih),
            },
        };
        push_textured(shown, texture, uv, tint, bias, &mut self.quad_buf);
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_image(
        &mut self,
        path: &str,
        region: Option<(u32, u32, u32, u32)>,
        border: u32,
        tint: [f32; 4],
        fit: ImageFit,
        pad_color: Option<(f32, f32, f32, f32)>,
        r: Rect,
        bias: f32,
    ) {
        let Some(&(texture, size)) = self.bank.textures.get(path) else {
            push_outline(
                r,
                COLOR_MISSING,
                bias,
                self.theme.scale.max(1) as f32,
                &mut self.quad_buf,
            );
            return;
        };
        let (x, y, w, h) = region.unwrap_or((0, 0, size.0, size.1));
        if x + w > size.0 || y + h > size.1 || w == 0 || h == 0 {
            push_outline(
                r,
                COLOR_MISSING,
                bias,
                self.theme.scale.max(1) as f32,
                &mut self.quad_buf,
            );
            return;
        }
        let target = match fit {
            ImageFit::Stretch => r,
            ImageFit::Contain => {
                let aspect = w as f32 / h as f32;
                let (dw, dh) = if r.w / r.h.max(1.0) > aspect {
                    (r.h * aspect, r.h)
                } else {
                    (r.w, r.w / aspect)
                };
                let dst = Rect::new(r.x + (r.w - dw) * 0.5, r.y + (r.h - dh) * 0.5, dw, dh);
                if let Some(pad) = pad_color {
                    let c = [pad.0, pad.1, pad.2, pad.3];
                    if dst.x > r.x + 0.5 {
                        let left_w = dst.x - r.x;
                        push_solid(
                            Rect::new(r.x, r.y, left_w + 1.0, r.h),
                            c,
                            bias,
                            &mut self.quad_buf,
                        );
                        let right_x = dst.x + dst.w;
                        push_solid(
                            Rect::new(
                                right_x - 1.0,
                                r.y,
                                (r.x + r.w - right_x).max(0.0) + 1.0,
                                r.h,
                            ),
                            c,
                            bias,
                            &mut self.quad_buf,
                        );
                    }
                    if dst.y > r.y + 0.5 {
                        let top_h = dst.y - r.y;
                        push_solid(
                            Rect::new(r.x, r.y, r.w, top_h + 1.0),
                            c,
                            bias,
                            &mut self.quad_buf,
                        );
                        let bot_y = dst.y + dst.h;
                        push_solid(
                            Rect::new(r.x, bot_y - 1.0, r.w, (r.y + r.h - bot_y).max(0.0) + 1.0),
                            c,
                            bias,
                            &mut self.quad_buf,
                        );
                    }
                }
                dst
            }
        };
        if border > 0 && border * 2 < w.min(h) {
            let b = border as f32 * self.theme.scale.max(1) as f32;
            push_nine_slice(
                texture,
                size,
                (x as f32, y as f32, w as f32, h as f32),
                border as f32,
                b,
                tint,
                target,
                bias,
                &mut self.quad_buf,
            );
        } else {
            push_textured(
                target,
                texture,
                UvRect::from_pixels(x, y, w, h, size),
                tint,
                bias,
                &mut self.quad_buf,
            );
        }
    }

    fn measure_text(&self, text: &str, scale: f32) -> (f32, f32) {
        RuntimeMetrics {
            theme: &self.theme,
            bank: &self.bank,
        }
        .measure(text, scale)
    }

    fn line_height(&self, scale: f32) -> f32 {
        RuntimeMetrics {
            theme: &self.theme,
            bank: &self.bank,
        }
        .line_height(scale)
    }

    fn wrap_text(&self, text: &str, max_width: f32, scale: f32) -> Vec<String> {
        RuntimeMetrics {
            theme: &self.theme,
            bank: &self.bank,
        }
        .wrap(text, max_width, scale)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text(
        &mut self,
        text: &str,
        r: Rect,
        scale: f32,
        align: TextAlign,
        color: [f32; 4],
        shadow: [f32; 4],
        bias: f32,
    ) {
        if text.is_empty() {
            return;
        }
        let target_px = GlyphBank::quantize_px(&self.theme, scale);
        let Some(baked) = self.bank.sheet_for(target_px) else {
            return;
        };
        let ratio = target_px as f32 / baked.px.max(1) as f32;
        let tw = baked.sheet.width(text) as f32 * ratio;
        let x0 = match align {
            TextAlign::Left => r.x,
            TextAlign::Center => r.x + (r.w - tw) * 0.5,
            TextAlign::Right => r.x + r.w - tw,
        };
        // 반 픽셀 자리에 놓이면 최근접 샘플링이 글자의 한 줄을 건너뛴다 — 픽셀에 맞춘다
        let (x0, y0) = (x0.round(), r.y.round());
        let texture = baked.texture;
        let shadow_off = self.theme.scale.max(1) as f32;
        let draw_shadow = shadow[3] > 0.01;

        for (dx, g) in baked.sheet.layout(text) {
            let gx = x0 + (dx + g.offset.0) as f32 * ratio;
            let gy = y0 + g.offset.1 as f32 * ratio;
            let gw = g.size.0 as f32 * ratio;
            let gh = g.size.1 as f32 * ratio;
            if draw_shadow {
                let sr = Rect::new(gx + shadow_off, gy + shadow_off, gw, gh);
                push_textured(
                    sr,
                    texture,
                    g.uv,
                    shadow,
                    bias - UI_LAYER * 0.1,
                    &mut self.quad_buf,
                );
            }
            let gr = Rect::new(gx, gy, gw, gh);
            push_textured(gr, texture, g.uv, color, bias, &mut self.quad_buf);
        }
    }

    /// 페인터 순서(겹치는 쿼드의 앞뒤 관계)를 깨지 않으면서 같은 텍스처를 한 배치로 모은다.
    ///
    /// HUD 한 장을 2~4 드로우 콜로 줄여 저사양(내장 그래픽) 예산을 지킨다.
    fn flush_batched(&mut self, out: &mut Vec<RenderCommand>) {
        let len = self.quad_buf.len();
        if len == 0 {
            return;
        }
        self.emitted_buf.clear();
        self.emitted_buf.resize(len, false);

        let mut remaining = len;
        let mut current_tex: Option<TextureId> = None;

        while remaining > 0 {
            // 현재 텍스처로 낼 수 있는 것이 없으면 가장 앞선 미출력 쿼드의 텍스처로 전환
            let mut progressed = false;
            if let Some(tex) = current_tex {
                for i in 0..len {
                    if self.emitted_buf[i] || self.quad_buf[i].texture != tex {
                        continue;
                    }
                    let bounds = self.quad_buf[i].bounds;
                    let blocked = (0..i).any(|prev| {
                        !self.emitted_buf[prev] && self.quad_buf[prev].bounds.intersects(bounds)
                    });
                    if !blocked {
                        out.push(self.quad_buf[i].cmd);
                        self.emitted_buf[i] = true;
                        remaining -= 1;
                        progressed = true;
                    }
                }
            }
            if !progressed {
                let next_idx = self
                    .emitted_buf
                    .iter()
                    .position(|&done| !done)
                    .expect("remaining > 0");
                current_tex = Some(self.quad_buf[next_idx].texture);
            }
        }
    }
}

/// 제출된 렌더 명령이 `WgpuRenderer` 에서 몇 번의 드로우 콜로 나뉘는지 센다 (성능 검증용).
#[must_use]
pub fn count_draw_calls(commands: &[RenderCommand]) -> usize {
    let mut space = Space::World;
    let mut blend = QuadBlend::Normal;
    let mut last: Option<(Space, QuadBlend, TextureId, bool)> = None;
    let mut calls = 0usize;

    for cmd in commands {
        match *cmd {
            RenderCommand::SetSpace(s) => space = s,
            RenderCommand::SetBlend(b) => blend = b,
            RenderCommand::DrawRect { texture, .. } => {
                let key = (space, blend, texture, false);
                if last != Some(key) {
                    calls += 1;
                    last = Some(key);
                }
            }
            RenderCommand::DrawSprite { texture, .. } => {
                let key = (space, blend, texture, true);
                if last != Some(key) {
                    calls += 1;
                    last = Some(key);
                }
            }
            RenderCommand::DrawMesh { .. } => {
                calls += 1;
                last = None;
            }
            _ => {}
        }
    }
    calls
}

fn bar_fraction(r: Rect, dir: BarDir, t: f32) -> Rect {
    let t = t.clamp(0.0, 1.0);
    match dir {
        BarDir::LeftToRight => Rect::new(r.x, r.y, r.w * t, r.h),
        BarDir::RightToLeft => {
            let w = r.w * t;
            Rect::new(r.x + r.w - w, r.y, w, r.h)
        }
        BarDir::TopToBottom => Rect::new(r.x, r.y, r.w, r.h * t),
        BarDir::BottomToTop => {
            let h = r.h * t;
            Rect::new(r.x, r.y + r.h - h, r.w, h)
        }
    }
}

fn push_solid(r: Rect, color: [f32; 4], bias: f32, out: &mut Vec<PendingQuad>) {
    if r.w <= 0.0 || r.h <= 0.0 || color[3] <= 0.0 {
        return;
    }
    out.push(PendingQuad {
        texture: TextureId::WHITE,
        bounds: r,
        cmd: RenderCommand::DrawRect {
            center: r.center(),
            size: r.size(),
            rotation: 0.0,
            z: 0.0,
            depth_bias: bias,
            color,
            uv: UvRect::FULL,
            texture: TextureId::WHITE,
        },
    });
}

fn push_textured(
    r: Rect,
    texture: TextureId,
    uv: UvRect,
    color: [f32; 4],
    bias: f32,
    out: &mut Vec<PendingQuad>,
) {
    if r.w <= 0.0 || r.h <= 0.0 || color[3] <= 0.0 {
        return;
    }
    out.push(PendingQuad {
        texture,
        bounds: r,
        cmd: RenderCommand::DrawRect {
            center: r.center(),
            size: r.size(),
            rotation: 0.0,
            z: 0.0,
            depth_bias: bias,
            color,
            uv,
            texture,
        },
    });
}

fn push_outline(r: Rect, color: [f32; 4], bias: f32, thickness: f32, out: &mut Vec<PendingQuad>) {
    let t = thickness.max(1.0);
    push_solid(Rect::new(r.x, r.y, r.w, t), color, bias, out);
    push_solid(Rect::new(r.x, r.y + r.h - t, r.w, t), color, bias, out);
    push_solid(
        Rect::new(r.x, r.y + t, t, (r.h - t * 2.0).max(0.0)),
        color,
        bias,
        out,
    );
    push_solid(
        Rect::new(r.x + r.w - t, r.y + t, t, (r.h - t * 2.0).max(0.0)),
        color,
        bias,
        out,
    );
}

#[allow(clippy::too_many_arguments)]
fn push_nine_slice(
    texture: TextureId,
    image_size: (u32, u32),
    src: (f32, f32, f32, f32),
    border_px: f32,
    edge_screen: f32,
    color: [f32; 4],
    r: Rect,
    bias: f32,
    out: &mut Vec<PendingQuad>,
) {
    let (x, y, w, h) = (r.x, r.y, r.w, r.h);
    let b = edge_screen.min(w * 0.5).min(h * 0.5).max(0.0);
    let (px, py, pw, ph) = src;
    let bs = border_px;
    let (iw, ih) = (image_size.0 as f32, image_size.1 as f32);

    let cols = [
        (x, b, px, bs),
        (x + b, (w - b * 2.0).max(0.0), px + bs, pw - bs * 2.0),
        (x + w - b, b, px + pw - bs, bs),
    ];
    let rows = [
        (y, b, py, bs),
        (y + b, (h - b * 2.0).max(0.0), py + bs, ph - bs * 2.0),
        (y + h - b, b, py + ph - bs, bs),
    ];
    for &(sy, sh, ty, th) in &rows {
        for &(sx, sw, tx, tw) in &cols {
            if sw <= 0.0 || sh <= 0.0 {
                continue;
            }
            let piece = Rect::new(sx, sy, sw, sh);
            let uv = UvRect {
                min: Vec2::new(tx / iw, ty / ih),
                max: Vec2::new((tx + tw) / iw, (ty + th) / ih),
            };
            push_textured(piece, texture, uv, color, bias, out);
        }
    }
}

fn apply_transition(
    kind: TransitionKind,
    p: f32,
    viewport: (f32, f32),
    cmds: &mut [RenderCommand],
) {
    let p = p.clamp(0.0, 1.0);
    let (shift, scale) = match kind {
        TransitionKind::Fade => (0.0, 1.0),
        TransitionKind::Slide => ((1.0 - p) * 44.0, 1.0),
        TransitionKind::Pop => (0.0, 0.84 + 0.16 * p),
    };
    let mid = Vec2::new(viewport.0 * 0.5, viewport.1 * 0.5);
    let place = |v: Vec2| mid + (v - mid) * scale + Vec2::new(0.0, shift);
    for c in cmds {
        if let RenderCommand::DrawRect {
            center,
            size,
            color,
            ..
        } = c
        {
            *center = place(*center);
            *size *= scale;
            color[3] *= p;
        }
    }
}

fn collect_screen_chars(screen: &Screen, out: &mut BTreeSet<char>) {
    fn walk(widgets: &[Widget], out: &mut BTreeSet<char>) {
        for w in widgets {
            match &w.kind {
                WidgetKind::Text { format, .. } | WidgetKind::Paragraph { format, .. } => {
                    out.extend(format.chars());
                }
                WidgetKind::Button { label, .. } => {
                    out.extend(label.chars());
                }
                _ => {}
            }
            walk(&w.children, out);
        }
    }
    walk(&screen.widgets, out);
}

fn collect_screen_sizes(widgets: &[Widget], theme: &Theme, out: &mut BTreeSet<u32>) {
    for w in widgets {
        match &w.kind {
            WidgetKind::Text { scale, .. } | WidgetKind::Paragraph { scale, .. } => {
                out.insert(GlyphBank::quantize_px(theme, *scale));
            }
            _ => {}
        }
        collect_screen_sizes(&w.children, theme, out);
    }
}
