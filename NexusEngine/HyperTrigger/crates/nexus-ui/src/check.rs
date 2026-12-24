//! 바인딩·구조·레이아웃 검사기 (요구사항 5, 6, 7.3).
//!
//! - 카탈로그에 없는 값·목록·이벤트, 인자 개수·타입 불일치, 중복 id
//! - 없는 부품·스킨·그림, 쓰이지 않는 부품
//! - 해상도 프리셋별 화면 밖 이탈·겹침·글자 잘림 경고

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::{Catalog, ListDef, ValueSource, ValueType};
use crate::format::{Rect, Screen, Theme, Widget, WidgetKind};
use crate::layout::{LayoutEngine, TextMetrics};
use crate::template;

/// 검사 결과 심각도.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Error,
    Warning,
}

/// 검사 항목 분류.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IssueKind {
    DuplicateId,
    UnknownValue,
    ValueTypeMismatch,
    UnknownList,
    UnknownListField,
    UnknownEvent,
    EventArgMismatch,
    MissingPart,
    MissingSkin,
    MissingImage,
    UnusedPart,
    OutOfBounds,
    Overlap,
    TextOverflow,
    InvalidFormat,
}

/// 검사로 발견한 문제 하나.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    pub severity: Severity,
    pub screen: String,
    pub widget_id: Option<String>,
    pub kind: IssueKind,
    pub message: String,
}

/// 검사 결과 보고서.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CheckReport {
    pub issues: Vec<Issue>,
}

impl CheckReport {
    #[must_use]
    pub fn is_ok(&self) -> bool {
        !self.issues.iter().any(|i| i.severity == Severity::Error)
    }

    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.issues.is_empty()
    }

    #[must_use]
    pub fn error_count(&self) -> usize {
        self.issues
            .iter()
            .filter(|i| i.severity == Severity::Error)
            .count()
    }

    #[must_use]
    pub fn warning_count(&self) -> usize {
        self.issues
            .iter()
            .filter(|i| i.severity == Severity::Warning)
            .count()
    }

    pub fn push(
        &mut self,
        severity: Severity,
        screen: &str,
        widget_id: Option<&str>,
        kind: IssueKind,
        message: impl Into<String>,
    ) {
        self.issues.push(Issue {
            severity,
            screen: screen.to_owned(),
            widget_id: widget_id.map(str::to_owned),
            kind,
            message: message.into(),
        });
    }

    pub fn extend(&mut self, other: Self) {
        self.issues.extend(other.issues);
    }
}

/// 화면 한 장의 바인딩·참조를 검사한다.
///
/// - `available_parts` 가 있으면 부품 존재 여부를 확인하고, 목록 줄 부품의 항목 필드도 함께 검사한다.
/// - `theme_and_images` 가 `(테마, 사용 가능한 그림 경로 집합)` 으로 주어지면 없는 스킨·그림도 잡는다.
#[must_use]
pub fn check_screen(
    screen_id: &str,
    screen: &Screen,
    catalog: &Catalog,
    available_parts: Option<&BTreeMap<String, Screen>>,
    theme_and_images: Option<(&Theme, &BTreeSet<String>)>,
) -> CheckReport {
    let mut report = CheckReport::default();
    let mut seen = BTreeSet::new();
    check_widgets(
        screen_id,
        &screen.widgets,
        catalog,
        None,
        available_parts,
        theme_and_images,
        &mut seen,
        &mut report,
    );
    report
}

/// 프로젝트 전체(화면들 + 부품들)를 검사하고 쓰이지 않는 부품도 찾는다.
#[must_use]
pub fn check_project(
    screens: &BTreeMap<String, Screen>,
    parts: &BTreeMap<String, Screen>,
    catalog: &Catalog,
    theme: &Theme,
    available_images: &BTreeSet<String>,
) -> CheckReport {
    let mut report = CheckReport::default();
    let mut used_parts = BTreeSet::new();
    let ctx = Some((theme, available_images));

    for (id, screen) in screens {
        report.extend(check_screen(id, screen, catalog, Some(parts), ctx));
        for p in screen.used_parts() {
            used_parts.insert(p);
        }
    }
    for (id, part) in parts {
        for p in part.used_parts() {
            used_parts.insert(p);
        }
        // 부품 자체의 중복 id · 스킨 · 그림 검사 (목록 항목 필드는 사용하는 화면에서 검사)
        let mut seen = BTreeSet::new();
        let part_label = format!("parts/{id}");
        check_part_basics(&part_label, &part.widgets, ctx, &mut seen, &mut report);
    }
    for name in parts.keys() {
        if !used_parts.contains(name) {
            report.push(
                Severity::Warning,
                &format!("parts/{name}"),
                None,
                IssueKind::UnusedPart,
                format!("부품 '{name}' 이 어떤 화면에서도 쓰이지 않습니다"),
            );
        }
    }
    // 테마 스킨이 참조하는 그림 경로 확인
    for (skin_name, skin) in &theme.skins {
        for img in skin.images() {
            if !img.is_empty() && !available_images.contains(img) {
                report.push(
                    Severity::Warning,
                    "theme",
                    None,
                    IssueKind::MissingImage,
                    format!("스킨 '{skin_name}' 이 가리키는 그림 '{img}' 이 없습니다"),
                );
            }
        }
    }
    report
}

fn check_part_basics<'a>(
    part_label: &str,
    widgets: &'a [Widget],
    theme_and_images: Option<(&Theme, &BTreeSet<String>)>,
    seen: &mut BTreeSet<&'a str>,
    report: &mut CheckReport,
) {
    for w in widgets {
        if !seen.insert(w.id.as_str()) {
            report.push(
                Severity::Error,
                part_label,
                Some(&w.id),
                IssueKind::DuplicateId,
                format!("위젯 id '{}' 가 부품 안에서 중복됩니다", w.id),
            );
        }
        check_skin_and_image(part_label, w, theme_and_images, report);
        check_part_basics(part_label, &w.children, theme_and_images, seen, report);
    }
}

#[allow(clippy::too_many_arguments)]
fn check_widgets<'a>(
    screen_id: &str,
    widgets: &'a [Widget],
    catalog: &Catalog,
    list_ctx: Option<&ListDef>,
    available_parts: Option<&BTreeMap<String, Screen>>,
    theme_and_images: Option<(&Theme, &BTreeSet<String>)>,
    seen: &mut BTreeSet<&'a str>,
    report: &mut CheckReport,
) {
    for w in widgets {
        if !seen.insert(w.id.as_str()) {
            report.push(
                Severity::Error,
                screen_id,
                Some(&w.id),
                IssueKind::DuplicateId,
                format!("위젯 id '{}' 가 중복됩니다", w.id),
            );
        }

        // 보이기 조건 검사
        if let Some(show_expr) = w.show.as_deref() {
            match template::parse_show(show_expr) {
                None => {
                    report.push(
                        Severity::Error,
                        screen_id,
                        Some(&w.id),
                        IssueKind::InvalidFormat,
                        format!("보이기 조건 '{show_expr}' 이 올바르지 않습니다"),
                    );
                }
                Some(parsed) => {
                    check_value_ref(
                        screen_id,
                        &w.id,
                        parsed.name,
                        parsed.is_item_field,
                        Some(ValueType::Bool),
                        "보이기 조건",
                        catalog,
                        list_ctx,
                        report,
                    );
                }
            }
        }

        // 스킨·그림 검사
        check_skin_and_image(screen_id, w, theme_and_images, report);

        // 위젯 종류별 바인딩 검사
        match &w.kind {
            WidgetKind::Panel { .. } => {}
            WidgetKind::Fill { alpha_value, .. } => {
                if let Some(name) = alpha_value.as_deref().filter(|s| !s.trim().is_empty()) {
                    let (is_item, clean) = split_item_prefix(name);
                    check_value_ref(
                        screen_id,
                        &w.id,
                        clean,
                        is_item,
                        Some(ValueType::Ratio),
                        "투명도 값",
                        catalog,
                        list_ctx,
                        report,
                    );
                }
            }
            WidgetKind::Image { value, .. } => {
                if let Some(name) = value.as_deref().filter(|s| !s.trim().is_empty()) {
                    let (is_item, clean) = split_item_prefix(name);
                    check_value_ref(
                        screen_id,
                        &w.id,
                        clean,
                        is_item,
                        Some(ValueType::Image),
                        "그림 값",
                        catalog,
                        list_ctx,
                        report,
                    );
                }
            }
            WidgetKind::Text { format, .. } | WidgetKind::Paragraph { format, .. } => {
                match template::parse_placeholders(format) {
                    Ok(phs) => {
                        for ph in phs {
                            check_value_ref(
                                screen_id,
                                &w.id,
                                &ph.name,
                                ph.is_item_field,
                                None,
                                "글자 문구",
                                catalog,
                                list_ctx,
                                report,
                            );
                        }
                    }
                    Err(e) => {
                        report.push(
                            Severity::Error,
                            screen_id,
                            Some(&w.id),
                            IssueKind::InvalidFormat,
                            e,
                        );
                    }
                }
            }
            WidgetKind::Bar { value, .. } => {
                let (is_item, clean) = split_item_prefix(value);
                check_value_ref(
                    screen_id,
                    &w.id,
                    clean,
                    is_item,
                    Some(ValueType::Ratio),
                    "막대 비율",
                    catalog,
                    list_ctx,
                    report,
                );
            }
            WidgetKind::Button { event, args, .. } => {
                if !event.trim().is_empty() {
                    check_event_call(screen_id, &w.id, event, args, catalog, report);
                }
            }
            WidgetKind::List {
                source,
                item_part,
                event,
                arg_field,
                ..
            } => {
                let list_def = catalog.list_def(source);
                if list_def.is_none() {
                    report.push(
                        Severity::Error,
                        screen_id,
                        Some(&w.id),
                        IssueKind::UnknownList,
                        format!("카탈로그에 없는 목록 '{source}'"),
                    );
                }
                if let (Some(def), Some(field)) = (list_def, arg_field.as_deref())
                    && !field.is_empty()
                    && !def.fields.iter().any(|f| f.name == field)
                {
                    report.push(
                        Severity::Error,
                        screen_id,
                        Some(&w.id),
                        IssueKind::UnknownListField,
                        format!("목록 '{source}' 에 없는 필드 '{field}'"),
                    );
                }
                if let Some(ev) = event.as_deref().filter(|s| !s.trim().is_empty()) {
                    check_list_event(
                        screen_id,
                        &w.id,
                        ev,
                        list_def,
                        arg_field.as_deref(),
                        catalog,
                        report,
                    );
                }
                if !item_part.trim().is_empty()
                    && let Some(parts) = available_parts
                {
                    match parts.get(item_part) {
                        Some(part_screen) => {
                            let mut part_seen = BTreeSet::new();
                            check_widgets(
                                screen_id,
                                &part_screen.widgets,
                                catalog,
                                list_def,
                                Some(parts),
                                theme_and_images,
                                &mut part_seen,
                                report,
                            );
                        }
                        None => {
                            report.push(
                                Severity::Error,
                                screen_id,
                                Some(&w.id),
                                IssueKind::MissingPart,
                                format!("없는 줄 부품 '{item_part}'"),
                            );
                        }
                    }
                }
            }
            WidgetKind::Grid {
                source,
                item_part,
                event,
                arg_field,
                ..
            } => {
                let list_def = catalog.list_def(source);
                if list_def.is_none() {
                    report.push(
                        Severity::Error,
                        screen_id,
                        Some(&w.id),
                        IssueKind::UnknownList,
                        format!("카탈로그에 없는 목록 '{source}'"),
                    );
                }
                if let (Some(def), Some(field)) = (list_def, arg_field.as_deref())
                    && !field.is_empty()
                    && !def.fields.iter().any(|f| f.name == field)
                {
                    report.push(
                        Severity::Error,
                        screen_id,
                        Some(&w.id),
                        IssueKind::UnknownListField,
                        format!("목록 '{source}' 에 없는 필드 '{field}'"),
                    );
                }
                if let Some(ev) = event.as_deref().filter(|s| !s.trim().is_empty()) {
                    check_list_event(
                        screen_id,
                        &w.id,
                        ev,
                        list_def,
                        arg_field.as_deref(),
                        catalog,
                        report,
                    );
                }
                if let Some(part_name) = item_part.as_deref().filter(|s| !s.trim().is_empty())
                    && let Some(parts) = available_parts
                {
                    match parts.get(part_name) {
                        Some(part_screen) => {
                            let mut part_seen = BTreeSet::new();
                            check_widgets(
                                screen_id,
                                &part_screen.widgets,
                                catalog,
                                list_def,
                                Some(parts),
                                theme_and_images,
                                &mut part_seen,
                                report,
                            );
                        }
                        None => {
                            report.push(
                                Severity::Error,
                                screen_id,
                                Some(&w.id),
                                IssueKind::MissingPart,
                                format!("없는 칸 부품 '{part_name}'"),
                            );
                        }
                    }
                }
            }
            WidgetKind::Crosshair { spread, hit, .. } => {
                if !spread.trim().is_empty() {
                    let (is_item, clean) = split_item_prefix(spread);
                    check_value_ref(
                        screen_id,
                        &w.id,
                        clean,
                        is_item,
                        Some(ValueType::Ratio),
                        "조준점 벌어짐",
                        catalog,
                        list_ctx,
                        report,
                    );
                }
                if let Some(hit_name) = hit.as_deref().filter(|s| !s.trim().is_empty()) {
                    let (is_item, clean) = split_item_prefix(hit_name);
                    check_value_ref(
                        screen_id,
                        &w.id,
                        clean,
                        is_item,
                        Some(ValueType::Bool),
                        "조준점 명중",
                        catalog,
                        list_ctx,
                        report,
                    );
                }
            }
            WidgetKind::Part { name } => {
                if let Some(parts) = available_parts {
                    if !parts.contains_key(name) {
                        report.push(
                            Severity::Error,
                            screen_id,
                            Some(&w.id),
                            IssueKind::MissingPart,
                            format!("없는 부품 '{name}'"),
                        );
                    }
                } else if name.trim().is_empty() {
                    report.push(
                        Severity::Error,
                        screen_id,
                        Some(&w.id),
                        IssueKind::MissingPart,
                        String::from("부품 이름이 비어 있습니다"),
                    );
                }
            }
        }

        check_widgets(
            screen_id,
            &w.children,
            catalog,
            list_ctx,
            available_parts,
            theme_and_images,
            seen,
            report,
        );
    }
}

fn check_skin_and_image(
    screen_id: &str,
    w: &Widget,
    theme_and_images: Option<(&Theme, &BTreeSet<String>)>,
    report: &mut CheckReport,
) {
    let Some((theme, images)) = theme_and_images else {
        return;
    };
    if let Some(skin_name) = w.skin.as_deref()
        && !skin_name.is_empty()
        && !theme.skins.contains_key(skin_name)
    {
        report.push(
            Severity::Warning,
            screen_id,
            Some(&w.id),
            IssueKind::MissingSkin,
            format!("테마에 없는 스킨 '{skin_name}'"),
        );
    }
    if let WidgetKind::Image { path, value, .. } = &w.kind
        && value.is_none()
        && !path.is_empty()
        && !images.contains(path)
    {
        report.push(
            Severity::Warning,
            screen_id,
            Some(&w.id),
            IssueKind::MissingImage,
            format!("없는 그림 파일 '{path}'"),
        );
    }
}

fn split_item_prefix(name: &str) -> (bool, &str) {
    match name.strip_prefix('.') {
        Some(f) => (true, f),
        None => (false, name),
    }
}

#[allow(clippy::too_many_arguments)]
fn check_value_ref(
    screen_id: &str,
    widget_id: &str,
    name: &str,
    is_item_field: bool,
    expected: Option<ValueType>,
    context_label: &str,
    catalog: &Catalog,
    list_ctx: Option<&ListDef>,
    report: &mut CheckReport,
) {
    if is_item_field {
        let Some(def) = list_ctx else {
            report.push(
                Severity::Error,
                screen_id,
                Some(widget_id),
                IssueKind::UnknownListField,
                format!("{context_label}: 목록 밖에서 항목 필드 '.{name}' 을 썼습니다"),
            );
            return;
        };
        let Some(field) = def.fields.iter().find(|f| f.name == name) else {
            report.push(
                Severity::Error,
                screen_id,
                Some(widget_id),
                IssueKind::UnknownListField,
                format!(
                    "{context_label}: 목록 '{}' 에 없는 항목 필드 '.{name}'",
                    def.name
                ),
            );
            return;
        };
        if let Some(exp) = expected
            && !type_compatible(field.ty, exp)
        {
            report.push(
                Severity::Error,
                screen_id,
                Some(widget_id),
                IssueKind::ValueTypeMismatch,
                format!(
                    "{context_label}: '.{name}' 는 {} 이지만 {} 이 필요합니다",
                    field.ty.label(),
                    exp.label()
                ),
            );
        }
        return;
    }

    let Some(def) = catalog.value_def(name) else {
        report.push(
            Severity::Error,
            screen_id,
            Some(widget_id),
            IssueKind::UnknownValue,
            format!("{context_label}: 카탈로그에 없는 값 '{name}'"),
        );
        return;
    };
    if let Some(exp) = expected
        && !type_compatible(def.ty, exp)
    {
        report.push(
            Severity::Error,
            screen_id,
            Some(widget_id),
            IssueKind::ValueTypeMismatch,
            format!(
                "{context_label}: '{name}' 는 {} 이지만 {} 이 필요합니다",
                def.ty.label(),
                exp.label()
            ),
        );
    }
}

fn type_compatible(actual: ValueType, expected: ValueType) -> bool {
    if actual == expected {
        return true;
    }
    matches!(
        (actual, expected),
        (ValueType::Float | ValueType::Int, ValueType::Ratio)
            | (ValueType::Int | ValueType::Ratio, ValueType::Float)
            | (ValueType::Text, ValueType::Image)
    )
}

fn check_event_call(
    screen_id: &str,
    widget_id: &str,
    event: &str,
    args: &[crate::catalog::Value],
    catalog: &Catalog,
    report: &mut CheckReport,
) {
    let Some(def) = catalog.event_def(event) else {
        report.push(
            Severity::Error,
            screen_id,
            Some(widget_id),
            IssueKind::UnknownEvent,
            format!("카탈로그에 없는 이벤트 '{event}'"),
        );
        return;
    };
    if args.len() != def.args.len() {
        report.push(
            Severity::Error,
            screen_id,
            Some(widget_id),
            IssueKind::EventArgMismatch,
            format!(
                "이벤트 '{event}' 인자 개수 불일치 (필요: {}개, 적힘: {}개)",
                def.args.len(),
                args.len()
            ),
        );
        return;
    }
    for (i, (arg, spec)) in args.iter().zip(&def.args).enumerate() {
        // `{.field}` 자리표시자 인자는 런타임에 치환된다
        if let Some(s) = arg.as_str()
            && s.starts_with("{.")
            && s.ends_with('}')
        {
            continue;
        }
        if !arg.matches_type(spec.ty) {
            report.push(
                Severity::Error,
                screen_id,
                Some(widget_id),
                IssueKind::EventArgMismatch,
                format!(
                    "이벤트 '{event}' {}번 인자 '{}' 타입 불일치 (필요: {}, 적힘: {arg})",
                    i + 1,
                    spec.name,
                    spec.ty.label()
                ),
            );
        }
    }
}

fn check_list_event(
    screen_id: &str,
    widget_id: &str,
    event: &str,
    list_def: Option<&ListDef>,
    arg_field: Option<&str>,
    catalog: &Catalog,
    report: &mut CheckReport,
) {
    let Some(def) = catalog.event_def(event) else {
        report.push(
            Severity::Error,
            screen_id,
            Some(widget_id),
            IssueKind::UnknownEvent,
            format!("카탈로그에 없는 목록 이벤트 '{event}'"),
        );
        return;
    };
    if def.args.len() > 1 {
        report.push(
            Severity::Error,
            screen_id,
            Some(widget_id),
            IssueKind::EventArgMismatch,
            format!(
                "목록 이벤트 '{event}' 는 인자 0~1개만 받을 수 있습니다 (정의: {}개)",
                def.args.len()
            ),
        );
        return;
    }
    if let Some(arg_spec) = def.args.first() {
        let actual_ty = match (list_def, arg_field) {
            (Some(l), Some(field)) if !field.is_empty() => {
                l.fields.iter().find(|f| f.name == field).map(|f| f.ty)
            }
            _ => Some(ValueType::Int),
        };
        if let Some(ty) = actual_ty
            && !type_compatible(ty, arg_spec.ty)
        {
            report.push(
                Severity::Error,
                screen_id,
                Some(widget_id),
                IssueKind::EventArgMismatch,
                format!(
                    "목록 이벤트 '{event}' 인자 '{}' 타입 불일치 (필요: {}, 항목 값: {})",
                    arg_spec.name,
                    arg_spec.ty.label(),
                    ty.label()
                ),
            );
        }
    }
}

/// 해상도 프리셋에 대해 화면 밖 이탈·겹침·글자 잘림 경고를 검사한다 (요구사항 7.3).
pub fn check_layout_for_resolution(
    screen_id: &str,
    preset: (&str, (f32, f32)),
    screen: &Screen,
    theme: &Theme,
    parts: &BTreeMap<String, Screen>,
    values: &dyn ValueSource,
    metrics: &dyn TextMetrics,
) -> CheckReport {
    let (preset_label, viewport) = preset;
    let mut report = CheckReport::default();
    let engine = LayoutEngine::new(theme, parts, metrics);
    let laid = engine.layout(screen, values, viewport);
    let vp = Rect::new(0.0, 0.0, viewport.0, viewport.1);

    // 1) 화면 밖 이탈 & 글자 잘림
    for item in &laid {
        if item.is_part_child {
            continue;
        }
        let r = item.rect;
        if r.x < vp.x - 1.0
            || r.y < vp.y - 1.0
            || r.x + r.w > vp.x + vp.w + 1.0
            || r.y + r.h > vp.y + vp.h + 1.0
        {
            report.push(
                Severity::Warning,
                screen_id,
                Some(&item.widget_id),
                IssueKind::OutOfBounds,
                format!(
                    "[{preset_label}] '{}' 이 화면({:.0}×{:.0}) 밖으로 나갔습니다",
                    item.widget_id, viewport.0, viewport.1
                ),
            );
        }
        // 고정 크기가 있는 글자·버튼이 칸을 넘치는지 확인
        if let Some(text) = &item.resolved_text {
            let (tw, th) = metrics.measure(text, item.text_scale);
            let pad = if matches!(item.kind, WidgetKind::Button { .. }) {
                8.0 * theme.scale.max(1) as f32
            } else {
                0.0
            };
            if item.has_fixed_size && (tw + pad > r.w + 2.0 || th > r.h + 2.0) {
                report.push(
                    Severity::Warning,
                    screen_id,
                    Some(&item.widget_id),
                    IssueKind::TextOverflow,
                    format!(
                        "[{preset_label}] '{}' 의 글자 \"{text}\" 가 위젯 칸({:.0}×{:.0})을 넘칩니다 (글자 {:.0}×{:.0})",
                        item.widget_id, r.w, r.h, tw, th
                    ),
                );
            }
        }
    }

    // 2) 같은 부모 아래 형제 위젯끼리의 의도치 않은 겹침 (전체 덮개 Fill·투명 Panel 제외)
    let mut by_parent: BTreeMap<Option<usize>, Vec<usize>> = BTreeMap::new();
    for (idx, item) in laid.iter().enumerate() {
        if item.is_part_child {
            continue;
        }
        if matches!(
            item.kind,
            WidgetKind::Fill { .. } | WidgetKind::Panel { frame: false }
        ) && item.rect.w >= viewport.0 * 0.8
            && item.rect.h >= viewport.1 * 0.8
        {
            continue;
        }
        by_parent.entry(item.parent_index).or_default().push(idx);
    }
    for siblings in by_parent.values() {
        for (i, &a_idx) in siblings.iter().enumerate() {
            for &b_idx in &siblings[i + 1..] {
                let a = &laid[a_idx];
                let b = &laid[b_idx];
                // 배경 Fill 위에 놓인 다른 위젯이나 크기가 큰 패널은 경고 노이즈를 줄인다
                if matches!(a.kind, WidgetKind::Fill { .. } | WidgetKind::Image { .. })
                    || matches!(b.kind, WidgetKind::Fill { .. } | WidgetKind::Image { .. })
                {
                    continue;
                }
                if a.rect.intersects(b.rect) {
                    report.push(
                        Severity::Warning,
                        screen_id,
                        Some(&b.widget_id),
                        IssueKind::Overlap,
                        format!(
                            "[{preset_label}] '{}' 와 '{}' 이 서로 겹칩니다",
                            a.widget_id, b.widget_id
                        ),
                    );
                }
            }
        }
    }

    report
}
