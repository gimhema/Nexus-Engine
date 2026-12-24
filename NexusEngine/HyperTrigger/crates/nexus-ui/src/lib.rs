//! `nexus-ui` — 게임과 UI 디자이너가 함께 쓰는 공용 UI 크레이트.
//!
//! # 원칙
//! - **모양은 데이터, 동작은 이름**: UI 파일(`*.ui.ron`, `ui/theme.ron`)에는 배치·스킨·문구와
//!   바인딩 이름(`{health}`, `reloading`, `restart`)만 적는다.
//! - **백엔드·OS 무관**: wgpu·egui·winit·파일 시스템을 전혀 모른다. 바이트·문자열을 받아
//!   레이아웃·클릭 판정·[`nexus_render::RenderCommand`] 만 낸다.
//! - **UI 는 게임 상태를 바꾸지 않는다**: 값을 읽기만 하고([`ValueSource`]), 동작은 이벤트 큐([`UiEvent`])로 낸다.

#![forbid(unsafe_code)]

pub mod builtin;
pub mod catalog;
pub mod check;
pub mod error;
pub mod format;
pub mod layout;
pub mod runtime;
pub mod skin;
pub mod template;

pub use catalog::{
    ArgDef, CATALOG_VERSION, Catalog, EventDef, FieldDef, ListDef, Row, StatePreset, Value,
    ValueDef, ValueMap, ValueSource, ValueType,
};
pub use check::{
    CheckReport, Issue, IssueKind, Severity, check_layout_for_resolution, check_project,
    check_screen,
};
pub use error::UiError;
pub use format::{
    Anchor, BarDir, FORMAT_VERSION, FontConfig, IMAGES_SUBDIR, ImageFit, MAX_DEPTH, PARTS_SUBDIR,
    Rect, SCREEN_EXT, Screen, Stack, StackAlign, StackDir, Style, THEME_FILE, TextAlign, Theme,
    Transition, TransitionKind, UI_DIR, Widget, WidgetKind, WidgetStyle, valid_screen_id,
};
pub use layout::{FallbackMetrics, LaidWidget, LayoutEngine, TextMetrics};
pub use runtime::{DrawOptions, Ui, UiEvent, UiInput, count_draw_calls};
pub use skin::{
    DefaultSkins, GenSpec, Shape, Skin, SkinImage, SkinRole, SkinSet, generate_skin_image,
    skin_from_picture,
};
