//! UI 레이아웃 엔진 — 위젯 트리를 화면 픽셀 사각형 목록으로 펼친다.
//!
//! 그리기·클릭 판정·디자이너 편집기 선택이 **전부 이 레이아웃 결과를 공유**하므로
//! 눈에 보이는 자리와 눌리는 자리가 절대 어긋나지 않는다.

use std::collections::{BTreeMap, BTreeSet};

use nexus_core::Vec2;

use crate::catalog::{Row, Value, ValueSource};
use crate::format::{
    Anchor, MAX_DEPTH, Rect, Screen, Stack, StackAlign, StackDir, Theme, Widget, WidgetKind,
    WidgetStyle,
};
use crate::template;

/// 한 화면에서 최대 펼칠 수 있는 위젯 수 (깊이 구간 보호).
pub const MAX_LAID_WIDGETS: usize = 1024;

/// 기본 문단·목록 폭 (UI 픽셀).
const DEFAULT_FLOW_WIDTH: f32 = 220.0;

/// 글자 크기 측정 인터페이스 — 폰트 아틀라스와 테스트용 대역이 구현한다.
pub trait TextMetrics {
    /// 한 줄 글자의 `(폭, 높이)` (화면 픽셀). `scale` 은 위젯의 글자 배율.
    fn measure(&self, text: &str, scale: f32) -> (f32, f32);

    /// 줄 높이 (화면 픽셀).
    fn line_height(&self, scale: f32) -> f32;

    /// 그림의 원래 픽셀 크기 `(w, h)`. 없으면 기본 32×32.
    fn image_size(&self, path: &str, region: Option<(u32, u32, u32, u32)>) -> (u32, u32) {
        let _ = path;
        match region {
            Some((_, _, w, h)) => (w.max(1), h.max(1)),
            None => (32, 32),
        }
    }

    /// `max_width` 에 맞춰 문단을 여러 줄로 나눈다.
    fn wrap(&self, text: &str, max_width: f32, scale: f32) -> Vec<String> {
        let mut out = Vec::new();
        for para in text.split('\n') {
            let mut line = String::new();
            for ch in para.chars() {
                line.push(ch);
                if self.measure(&line, scale).0 <= max_width || line.chars().count() == 1 {
                    continue;
                }
                let cut = line[..line.len() - ch.len_utf8()]
                    .rfind(' ')
                    .map_or(line.len() - ch.len_utf8(), |i| i + 1);
                let rest = line.split_off(cut);
                out.push(line.trim_end().to_owned());
                line = rest.trim_start().to_owned();
            }
            out.push(line);
        }
        out
    }
}

/// 폰트 없이도 결정적으로 동작하는 근사 측정기 (단위 테스트·폴백용).
#[derive(Clone, Copy, Debug)]
pub struct FallbackMetrics {
    /// 기본 글자 크기 × 테마 배율 (화면 픽셀).
    pub px: f32,
}

impl FallbackMetrics {
    #[must_use]
    pub fn from_theme(theme: &Theme) -> Self {
        Self {
            px: (theme.font.size.max(1) * theme.scale.max(1)) as f32,
        }
    }
}

impl TextMetrics for FallbackMetrics {
    fn measure(&self, text: &str, scale: f32) -> (f32, f32) {
        let h = self.line_height(scale);
        let w: f32 = text
            .chars()
            .map(|c| if c.is_ascii() { h * 0.56 } else { h * 0.92 })
            .sum();
        (w, h)
    }

    fn line_height(&self, scale: f32) -> f32 {
        (self.px * scale.max(0.1)).round().max(1.0)
    }
}

/// 자리가 결정된 위젯 하나.
#[derive(Clone, Debug)]
pub struct LaidWidget {
    /// 원본 위젯 `id` (부품·목록 내부면 `"목록id#0/자식id"` 형태로 고유화).
    pub hit_key: String,
    /// 원본 위젯 `id`.
    pub widget_id: String,
    /// 화면 픽셀 사각형.
    pub rect: Rect,
    /// 부모의 `laid` 인덱스.
    pub parent_index: Option<usize>,
    /// 부품 또는 목록·격자 줄 안에서 펼쳐진 자식인가.
    pub is_part_child: bool,
    /// `widget.size.is_some()` 여부 (글자 잘림 검사용).
    pub has_fixed_size: bool,
    /// 치환된 글자 (Text / Paragraph / Button).
    pub resolved_text: Option<String>,
    /// 글자 배율.
    pub text_scale: f32,
    /// 위젯 색 덮어쓰기.
    pub style: WidgetStyle,
    /// 위젯 스킨 지정.
    pub skin: Option<String>,
    /// 위젯 종류.
    pub kind: WidgetKind,
    /// 목록·격자 항목 맥락 (있으면).
    pub row: Option<Row>,
    /// 누를 수 있는 항목이면 `(이벤트 이름, 인자 목록)`.
    pub click_event: Option<(String, Vec<Value>)>,
    /// 목록·격자 줄/칸의 선택 여부 (스킨·배경 강조용).
    pub item_selected: bool,
}

/// 레이아웃 계산기.
pub struct LayoutEngine<'a> {
    theme: &'a Theme,
    parts: &'a BTreeMap<String, Screen>,
    metrics: &'a dyn TextMetrics,
    hidden_ids: Option<&'a BTreeSet<String>>,
}

impl std::fmt::Debug for LayoutEngine<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LayoutEngine")
            .field("scale", &self.theme.scale)
            .field("parts", &self.parts.len())
            .finish_non_exhaustive()
    }
}

impl<'a> LayoutEngine<'a> {
    #[must_use]
    pub fn new(
        theme: &'a Theme,
        parts: &'a BTreeMap<String, Screen>,
        metrics: &'a dyn TextMetrics,
    ) -> Self {
        Self {
            theme,
            parts,
            metrics,
            hidden_ids: None,
        }
    }

    /// 편집기에서 숨긴 위젯 목록을 지정한다.
    #[must_use]
    pub fn with_hidden(mut self, hidden: Option<&'a BTreeSet<String>>) -> Self {
        self.hidden_ids = hidden;
        self
    }

    /// 화면의 위젯 트리를 계산해 새 벡터로 돌려준다.
    #[must_use]
    pub fn layout(
        &self,
        screen: &Screen,
        values: &dyn ValueSource,
        viewport: (f32, f32),
    ) -> Vec<LaidWidget> {
        let mut out = Vec::with_capacity(32);
        self.layout_into(screen, values, viewport, &mut out);
        out
    }

    /// 기존 버퍼를 비우고 재사용해 할당을 줄인다.
    pub fn layout_into(
        &self,
        screen: &Screen,
        values: &dyn ValueSource,
        viewport: (f32, f32),
        out: &mut Vec<LaidWidget>,
    ) {
        out.clear();
        let root = Rect::new(0.0, 0.0, viewport.0.max(1.0), viewport.1.max(1.0));
        self.lay_children(
            &screen.widgets,
            root,
            None,
            None,
            None,
            false,
            "",
            values,
            0,
            out,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn lay_children(
        &self,
        widgets: &[Widget],
        parent: Rect,
        parent_index: Option<usize>,
        stack: Option<Stack>,
        item: Option<&Row>,
        is_part_child: bool,
        prefix: &str,
        values: &dyn ValueSource,
        depth: usize,
        out: &mut Vec<LaidWidget>,
    ) {
        if depth > MAX_DEPTH {
            return;
        }
        let s = self.theme.scale.max(1) as f32;
        let mut cursor = stack.map_or(0.0, |st| st.pad as f32 * s);

        for w in widgets {
            if out.len() >= MAX_LAID_WIDGETS {
                return;
            }
            if !is_part_child && self.hidden_ids.is_some_and(|hidden| hidden.contains(&w.id)) {
                continue;
            }
            if !template::eval_show(w.show.as_deref(), values, item) {
                continue;
            }

            let (mut rect, resolved_text, text_scale) =
                self.measure_widget(w, parent, values, item);
            if let Some(st) = stack {
                let pad = st.pad as f32 * s;
                let (dx, dy) = (w.pos.0 as f32 * s, w.pos.1 as f32 * s);
                let cross = |room: f32, len: f32| match st.align {
                    StackAlign::Start => pad,
                    StackAlign::Center => (room - len) * 0.5,
                    StackAlign::End => room - len - pad,
                };
                match st.dir {
                    StackDir::Row => {
                        rect.x = parent.x + cursor + dx;
                        rect.y = parent.y + cross(parent.h, rect.h) + dy;
                        cursor += rect.w + st.gap as f32 * s;
                    }
                    StackDir::Column => {
                        rect.x = parent.x + cross(parent.w, rect.w) + dx;
                        rect.y = parent.y + cursor + dy;
                        cursor += rect.h + st.gap as f32 * s;
                    }
                }
            }

            let hit_key = if prefix.is_empty() {
                w.id.clone()
            } else {
                format!("{prefix}/{}", w.id)
            };
            let click_event = match &w.kind {
                WidgetKind::Button { event, args, .. } if !event.trim().is_empty() => {
                    let resolved_args = args.iter().map(|a| resolve_arg(a, item)).collect();
                    Some((event.clone(), resolved_args))
                }
                _ => None,
            };

            let my_index = out.len();
            out.push(LaidWidget {
                hit_key: hit_key.clone(),
                widget_id: w.id.clone(),
                rect,
                parent_index,
                is_part_child,
                has_fixed_size: w.size.is_some(),
                resolved_text,
                text_scale,
                style: w.style,
                skin: w.skin.clone(),
                kind: w.kind.clone(),
                row: item.cloned(),
                click_event,
                item_selected: false,
            });

            // 재사용 부품 펼치기
            if let WidgetKind::Part { name } = &w.kind
                && let Some(part) = self.parts.get(name)
            {
                self.lay_children(
                    &part.widgets,
                    rect,
                    Some(my_index),
                    w.stack,
                    item,
                    true,
                    &hit_key,
                    values,
                    depth + 1,
                    out,
                );
            }

            // 목록 항목 펼치기
            if let WidgetKind::List {
                source,
                item_part,
                row_height,
                gap,
                event,
                arg_field,
                max_items,
            } = &w.kind
                && let Some(rows) = values.list(source)
            {
                let rh = (*row_height).max(1) as f32 * s;
                let rgap = *gap as f32 * s;
                let step = (rh + rgap).max(1.0);
                let fits = ((rect.h + rgap.max(0.0)) / step).floor().max(0.0) as usize;
                let limit = max_items.map_or(fits, |m| fits.min(m as usize));
                let part = self.parts.get(item_part);
                for (i, row) in rows.iter().take(limit).enumerate() {
                    if out.len() >= MAX_LAID_WIDGETS {
                        break;
                    }
                    let row_rect = Rect::new(rect.x, rect.y + i as f32 * step, rect.w, rh);
                    let row_key = format!("{hit_key}#{i}");
                    let selected = row
                        .get("selected")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    let row_event = event.as_deref().filter(|e| !e.trim().is_empty()).map(|ev| {
                        let arg = arg_field
                            .as_deref()
                            .filter(|f| !f.is_empty())
                            .and_then(|f| row.get(f).cloned())
                            .unwrap_or(Value::Int(i as i64));
                        (ev.to_owned(), vec![arg])
                    });
                    // 줄 배경·클릭 판정용 슬롯 엔트리
                    let row_idx = out.len();
                    let fallback_text = if part.is_none() {
                        row.get("text")
                            .or_else(|| row.get("name"))
                            .map(|v| v.format_with(None))
                    } else {
                        None
                    };
                    out.push(LaidWidget {
                        hit_key: row_key.clone(),
                        widget_id: w.id.clone(),
                        rect: row_rect,
                        parent_index: Some(my_index),
                        is_part_child: true,
                        has_fixed_size: true,
                        resolved_text: fallback_text,
                        text_scale: 1.0,
                        style: w.style,
                        skin: w.skin.clone(),
                        kind: WidgetKind::Panel { frame: false },
                        row: Some(row.clone()),
                        click_event: row_event,
                        item_selected: selected,
                    });
                    if let Some(part_screen) = part {
                        self.lay_children(
                            &part_screen.widgets,
                            row_rect,
                            Some(row_idx),
                            None,
                            Some(row),
                            true,
                            &row_key,
                            values,
                            depth + 1,
                            out,
                        );
                    }
                }
            }

            // 격자 항목 펼치기
            if let WidgetKind::Grid {
                source,
                columns,
                cell_size,
                gap,
                item_part,
                event,
                arg_field,
            } = &w.kind
                && let Some(rows) = values.list(source)
            {
                let cols = (*columns).max(1) as usize;
                let cell = (*cell_size).max(1) as f32 * s;
                let g = *gap as f32 * s;
                let part = item_part.as_deref().and_then(|p| self.parts.get(p));
                for (i, row) in rows.iter().enumerate() {
                    if out.len() >= MAX_LAID_WIDGETS {
                        break;
                    }
                    let col = i % cols;
                    let r_idx = i / cols;
                    let cx = rect.x + col as f32 * (cell + g);
                    let cy = rect.y + r_idx as f32 * (cell + g);
                    if cy + cell > rect.y + rect.h + 0.5 && w.size.is_some() {
                        break;
                    }
                    let cell_rect = Rect::new(cx, cy, cell, cell);
                    let cell_key = format!("{hit_key}#{i}");
                    let selected = row
                        .get("selected")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    let cell_event = event.as_deref().filter(|e| !e.trim().is_empty()).map(|ev| {
                        let arg = arg_field
                            .as_deref()
                            .filter(|f| !f.is_empty())
                            .and_then(|f| row.get(f).cloned())
                            .unwrap_or(Value::Int(i as i64));
                        (ev.to_owned(), vec![arg])
                    });
                    let cell_idx = out.len();
                    let fallback_text = if part.is_none() {
                        row.get("name")
                            .or_else(|| row.get("slot"))
                            .map(|v| v.format_with(None))
                    } else {
                        None
                    };
                    out.push(LaidWidget {
                        hit_key: cell_key.clone(),
                        widget_id: w.id.clone(),
                        rect: cell_rect,
                        parent_index: Some(my_index),
                        is_part_child: true,
                        has_fixed_size: true,
                        resolved_text: fallback_text,
                        text_scale: 1.0,
                        style: w.style,
                        skin: w.skin.clone(),
                        kind: WidgetKind::Panel { frame: true },
                        row: Some(row.clone()),
                        click_event: cell_event,
                        item_selected: selected,
                    });
                    if let Some(part_screen) = part {
                        self.lay_children(
                            &part_screen.widgets,
                            cell_rect,
                            Some(cell_idx),
                            None,
                            Some(row),
                            true,
                            &cell_key,
                            values,
                            depth + 1,
                            out,
                        );
                    }
                }
            }

            // 일반 자식 펼치기
            self.lay_children(
                &w.children,
                rect,
                Some(my_index),
                w.stack,
                item,
                is_part_child,
                prefix,
                values,
                depth + 1,
                out,
            );
        }
    }

    fn measure_widget(
        &self,
        w: &Widget,
        parent: Rect,
        values: &dyn ValueSource,
        item: Option<&Row>,
    ) -> (Rect, Option<String>, f32) {
        let s = self.theme.scale.max(1) as f32;
        let (resolved_text, text_scale) = match &w.kind {
            WidgetKind::Text { format, scale, .. } => (
                Some(template::format_template(format, values, item)),
                *scale,
            ),
            WidgetKind::Paragraph { format, scale } => (
                Some(template::format_template(format, values, item)),
                *scale,
            ),
            WidgetKind::Button { label, .. } => {
                (Some(template::format_template(label, values, item)), 1.0)
            }
            _ => (None, 1.0),
        };

        // Stretch 앵커는 부모를 여백만큼 빼고 가득 채운다.
        if w.anchor == Anchor::Stretch {
            let (mx, my) = (w.pos.0 as f32 * s, w.pos.1 as f32 * s);
            let rect = Rect::new(
                parent.x + mx,
                parent.y + my,
                (parent.w - mx * 2.0).max(1.0),
                (parent.h - my * 2.0).max(1.0),
            );
            return (rect, resolved_text, text_scale);
        }

        let size: (f32, f32) = match (w.size, &w.kind) {
            (Some((sw, sh)), _) => (sw.max(1) as f32 * s, sh.max(1) as f32 * s),
            (None, WidgetKind::Panel { .. } | WidgetKind::Fill { .. }) => (parent.w, parent.h),
            (None, WidgetKind::Text { .. }) => {
                let text = resolved_text.as_deref().unwrap_or("");
                let (tw, th) = self.metrics.measure(text, text_scale);
                (tw.max(1.0), th.max(1.0))
            }
            (None, WidgetKind::Paragraph { .. }) => {
                let width = DEFAULT_FLOW_WIDTH * s;
                let text = resolved_text.as_deref().unwrap_or("");
                let lines = self.metrics.wrap(text, width, text_scale).len().max(1);
                (width, lines as f32 * self.metrics.line_height(text_scale))
            }
            (None, WidgetKind::Button { .. }) => {
                let text = resolved_text.as_deref().unwrap_or("");
                let (tw, th) = self.metrics.measure(text, 1.0);
                (tw + 24.0 * s, th + 14.0 * s)
            }
            (None, WidgetKind::Bar { .. }) => (200.0 * s, 18.0 * s),
            (
                None,
                WidgetKind::Image {
                    path,
                    value,
                    region,
                    ..
                },
            ) => {
                let resolved_path = value
                    .as_deref()
                    .and_then(|v| lookup_string(v, values, item))
                    .unwrap_or_else(|| path.clone());
                let (iw, ih) = self.metrics.image_size(&resolved_path, *region);
                (iw as f32 * s, ih as f32 * s)
            }
            (
                None,
                WidgetKind::List {
                    source,
                    row_height,
                    gap,
                    max_items,
                    ..
                },
            ) => {
                let count = values.list(source).map_or(3, |r| r.len().max(1));
                let rows = max_items.map_or(count, |m| count.min(m as usize)).max(1);
                let rh = (*row_height).max(1) as f32 * s;
                let rgap = *gap as f32 * s;
                (
                    DEFAULT_FLOW_WIDTH * s,
                    rows as f32 * rh + rows.saturating_sub(1) as f32 * rgap,
                )
            }
            (
                None,
                WidgetKind::Grid {
                    source,
                    columns,
                    cell_size,
                    gap,
                    ..
                },
            ) => {
                let cols = (*columns).max(1) as usize;
                let count = values.list(source).map_or(cols, |r| r.len().max(1));
                let rows = count.div_ceil(cols).max(1);
                let c = (*cell_size).max(1) as f32 * s;
                let g = *gap as f32 * s;
                (
                    cols as f32 * c + cols.saturating_sub(1) as f32 * g,
                    rows as f32 * c + rows.saturating_sub(1) as f32 * g,
                )
            }
            (None, WidgetKind::Crosshair { .. }) => (48.0 * s, 48.0 * s),
            (None, WidgetKind::Part { .. }) => (180.0 * s, 36.0 * s),
        };

        let pos = (w.pos.0 as f32 * s, w.pos.1 as f32 * s);
        let at = if matches!(
            (w.size, &w.kind),
            (None, WidgetKind::Panel { .. } | WidgetKind::Fill { .. })
        ) {
            Vec2::new(parent.x, parent.y)
        } else {
            w.anchor.origin(parent, pos, size)
        };
        (
            Rect::new(at.x, at.y, size.0, size.1),
            resolved_text,
            text_scale,
        )
    }
}

fn resolve_arg(arg: &Value, item: Option<&Row>) -> Value {
    if let (Some(s), Some(row)) = (arg.as_str(), item)
        && let Some(field) = s.strip_prefix("{.").and_then(|t| t.strip_suffix('}'))
        && let Some(v) = row.get(field)
    {
        return v.clone();
    }
    arg.clone()
}

pub(crate) fn lookup_string(
    name: &str,
    values: &dyn ValueSource,
    item: Option<&Row>,
) -> Option<String> {
    let val = if let Some(field) = name.strip_prefix('.') {
        item.and_then(|r| r.get(field)).cloned()
    } else {
        values.value(name)
    };
    val.and_then(|v| v.as_str().map(str::to_owned))
}

pub(crate) fn lookup_ratio(name: &str, values: &dyn ValueSource, item: Option<&Row>) -> f32 {
    let val = if let Some(field) = name.strip_prefix('.') {
        item.and_then(|r| r.get(field)).cloned()
    } else {
        values.value(name)
    };
    val.and_then(|v| v.as_ratio()).unwrap_or(0.0)
}

pub(crate) fn lookup_bool(name: &str, values: &dyn ValueSource, item: Option<&Row>) -> bool {
    template::eval_show(Some(name), values, item)
}
