//! 디자이너 egui 도구 패널 — 메뉴, 툴바, 화면·부품·위젯 트리, 속성/바인딩, 테마·스킨, 미리보기/눌러 보기, 검사 창, 캔버스 조작.

use std::collections::BTreeMap;

use nexus_core::Vec2;
use nexus_render_wgpu::egui;
use nexus_ui::{
    Anchor, BarDir, Catalog, ImageFit, IssueKind, LaidWidget, Screen, Severity, Shape, SkinImage,
    SkinRole, Stack, StackAlign, StackDir, TextAlign, Transition, TransitionKind, UiInput, Value,
    ValueType, Widget, WidgetKind, generate_skin_image, template, valid_screen_id,
};

use crate::app::{
    CanvasDrag, CanvasLayout, CheckFilter, DesignerState, LeftTab, ResolutionPreset, RightTab,
};
use crate::file_dialog::DialogKind;
use crate::tree_ops::{self, AlignOp, Snapshot};
use crate::workspace::{self, ImageGenJob};

/// 전체 도구 패널을 그리고 중앙 캔버스에서 발생한 [`UiInput`] 을 돌려준다.
pub fn show_all(ui: &mut egui::Ui, state: &mut DesignerState, edit_laid: &[LaidWidget]) -> UiInput {
    let ctx = ui.ctx().clone();
    handle_shortcuts(&ctx, state);
    menu_and_toolbar(ui, state);
    bottom_validator_panel(ui, state);
    left_hierarchy_panel(ui, state);
    right_inspector_panel(ui, state);
    central_canvas_panel(ui, state, edit_laid)
}

fn handle_shortcuts(ctx: &egui::Context, state: &mut DesignerState) {
    if ctx.egui_wants_keyboard_input() || state.dialog.is_some() {
        return;
    }
    use egui::{Key, KeyboardShortcut, Modifiers};
    ctx.input_mut(|i| {
        if i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::S)) {
            state.ops.save_current = true;
        }
        if i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::Z)) {
            state.undo();
        }
        if i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::Y)) {
            state.redo();
        }
        if i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::C)) {
            state.copy_selected();
        }
        if i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::V)) {
            state.paste_clipboard();
        }
        if i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::D)) {
            state.duplicate_selected();
        }
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// 상단 메뉴 + 툴바
// ─────────────────────────────────────────────────────────────────────────────

fn menu_and_toolbar(ui: &mut egui::Ui, state: &mut DesignerState) {
    egui::Panel::top("designer_top").show(ui, |ui| {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("파일", |ui| {
                if ui.button("프로젝트 폴더 열기…").clicked() {
                    state.ops.open_dialog = Some(DialogKind::ProjectFolder);
                }
                if ui.button("카탈로그 JSON 열기…").clicked() {
                    state.ops.open_dialog = Some(DialogKind::CatalogJson);
                }
                ui.separator();
                if ui.button("배경 스크린샷 열기…").clicked() {
                    state.ops.open_dialog = Some(DialogKind::BackgroundPng);
                }
                if state.bg_path.is_some() && ui.button("배경 스크린샷 끄기").clicked() {
                    state.ops.clear_bg = true;
                }
                ui.separator();
                let save_label = if state.is_dirty() {
                    "저장 *   Ctrl+S"
                } else {
                    "저장   Ctrl+S"
                };
                if ui.button(save_label).clicked() {
                    state.ops.save_current = true;
                }
                if ui
                    .add_enabled(
                        state.workspace.root.is_some(),
                        egui::Button::new("모든 화면·테마·그림 프로젝트에 내보내기"),
                    )
                    .clicked()
                {
                    state.ops.export_all = true;
                }
                ui.separator();
                if ui.button("끝내기").clicked() {
                    state.ops.quit = true;
                }
            });

            ui.menu_button("편집", |ui| {
                if ui
                    .add_enabled(
                        state.history.can_undo(),
                        egui::Button::new("되돌리기   Ctrl+Z"),
                    )
                    .clicked()
                {
                    state.undo();
                }
                if ui
                    .add_enabled(
                        state.history.can_redo(),
                        egui::Button::new("다시 하기   Ctrl+Y"),
                    )
                    .clicked()
                {
                    state.redo();
                }
                ui.separator();
                if ui
                    .add_enabled(
                        state.primary_selected.is_some(),
                        egui::Button::new("복사   Ctrl+C"),
                    )
                    .clicked()
                {
                    state.copy_selected();
                }
                if ui
                    .add_enabled(
                        state.clipboard.is_some(),
                        egui::Button::new("붙여넣기   Ctrl+V"),
                    )
                    .clicked()
                {
                    state.paste_clipboard();
                }
                if ui
                    .add_enabled(
                        state.primary_selected.is_some(),
                        egui::Button::new("복제   Ctrl+D"),
                    )
                    .clicked()
                {
                    state.duplicate_selected();
                }
                if ui
                    .add_enabled(!state.selected.is_empty(), egui::Button::new("삭제   Del"))
                    .clicked()
                {
                    state.delete_selected();
                }
                ui.separator();
                let multi = state.selected.len() >= 2;
                let tri = state.selected.len() >= 3;
                ui.label("정렬 (2개 이상 선택)");
                for (label, op, enabled) in [
                    ("왼쪽 맞춤", AlignOp::Left, multi),
                    ("가로 가운데 맞춤", AlignOp::CenterX, multi),
                    ("오른쪽 맞춤", AlignOp::Right, multi),
                    ("위 맞춤", AlignOp::Top, multi),
                    ("세로 가운데 맞춤", AlignOp::CenterY, multi),
                    ("아래 맞춤", AlignOp::Bottom, multi),
                    ("가로 간격 고르게 (3+)", AlignOp::DistributeH, tri),
                    ("세로 간격 고르게 (3+)", AlignOp::DistributeV, tri),
                ] {
                    if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                        state.align_selected(op);
                    }
                }
            });

            ui.separator();
            // 편집 ⇄ 눌러 보기 모드 전환
            let edit_btn = ui.selectable_label(!state.play_mode, "✏ 편집");
            if edit_btn.clicked() && state.play_mode {
                state.play_mode = false;
            }
            let play_btn = ui.selectable_label(state.play_mode, "▶ 눌러 보기");
            if play_btn.clicked() && !state.play_mode {
                state.play_mode = true;
                state.preview_stack = vec![state.current_id.clone()];
                state.right_tab = RightTab::PreviewTest;
            }

            ui.separator();
            // 해상도 프리셋
            egui::ComboBox::from_id_salt("res_preset")
                .selected_text(state.preset.label())
                .width(195.0)
                .show_ui(ui, |ui| {
                    for p in ResolutionPreset::ALL {
                        ui.selectable_value(&mut state.preset, p, p.label());
                    }
                });

            // UI 배율
            ui.label("배율");
            let mut scale = state.workspace.theme.scale;
            if ui
                .add(egui::DragValue::new(&mut scale).range(1..=4).suffix("×"))
                .changed()
            {
                state.push_undo();
                state.workspace.theme.scale = scale.max(1);
                state.check_dirty = true;
            }

            // 스냅 격자
            ui.label("격자");
            egui::ComboBox::from_id_salt("snap_grid")
                .selected_text(if state.snap_grid == 0 {
                    String::from("끔")
                } else {
                    format!("{}px", state.snap_grid)
                })
                .width(56.0)
                .show_ui(ui, |ui| {
                    for v in [0u32, 4, 8, 16] {
                        let lbl = if v == 0 {
                            String::from("끔")
                        } else {
                            format!("{v}px")
                        };
                        ui.selectable_value(&mut state.snap_grid, v, lbl);
                    }
                });
            ui.checkbox(&mut state.show_grid, "눈금");

            if ui.button("▶ 전환 재생").clicked() {
                state.play_mode = true;
                state.ops.replay_transition = true;
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.weak(format!(
                    "드로우 콜 {} · CPU {:.2}ms",
                    state.last_draw_calls, state.last_cpu_ms
                ));
                ui.separator();
                let cat_label = state
                    .workspace
                    .catalog_path
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str())
                    .map_or_else(
                        || format!("카탈로그: {} (내장)", state.workspace.catalog.game),
                        |f| format!("카탈로그: {f}"),
                    );
                ui.weak(cat_label);
            });
        });

        // 상태 바
        if let Some((is_err, msg)) = &state.status {
            ui.horizontal(|ui| {
                let color = if *is_err {
                    egui::Color32::from_rgb(245, 110, 100)
                } else {
                    egui::Color32::from_rgb(165, 220, 175)
                };
                ui.colored_label(color, msg);
            });
        }
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// 왼쪽 패널: 화면/부품 목록 + 위젯 트리 (드래그 재정렬·부모 변경·숨기기·잠그기)
// ─────────────────────────────────────────────────────────────────────────────

fn left_hierarchy_panel(ui: &mut egui::Ui, state: &mut DesignerState) {
    egui::Panel::left("designer_left")
        .resizable(true)
        .default_size(270.0)
        .min_size(220.0)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut state.left_tab, LeftTab::Screens, "화면");
                ui.selectable_value(&mut state.left_tab, LeftTab::Parts, "부품");
            });
            ui.separator();

            match state.left_tab {
                LeftTab::Screens => screen_list_ui(ui, state),
                LeftTab::Parts => part_list_ui(ui, state),
            }

            ui.separator();
            widget_tree_ui(ui, state);
        });
}

fn screen_list_ui(ui: &mut egui::Ui, state: &mut DesignerState) {
    let ids: Vec<(String, String)> = state
        .workspace
        .screens
        .iter()
        .map(|(k, v)| (k.clone(), v.name.clone()))
        .collect();
    let mut pick = None;
    egui::ScrollArea::vertical()
        .id_salt("screens_scroll")
        .max_height(130.0)
        .show(ui, |ui| {
            for (id, name) in &ids {
                let active = !state.editing_part && state.current_id == *id;
                if ui
                    .selectable_label(active, format!("{id}  ({name})"))
                    .clicked()
                {
                    pick = Some(id.clone());
                }
            }
        });
    if let Some(id) = pick {
        state.open_target(&id, false);
    }
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut state.new_screen_name)
                .hint_text("새 화면 id")
                .desired_width(140.0),
        );
        if ui.button("+ 새 화면").clicked() {
            let id = state.new_screen_name.trim().to_ascii_lowercase();
            if !valid_screen_id(&id) {
                state.status = Some((true, String::from("영문 소문자·숫자·_·- 만 쓸 수 있습니다")));
            } else if state.workspace.screens.contains_key(&id) {
                state.status = Some((true, format!("화면 '{id}' 이 이미 있습니다")));
            } else {
                state.workspace.screens.insert(id.clone(), Screen::new(&id));
                state.new_screen_name.clear();
                state.open_target(&id, false);
            }
        }
    });
}

fn part_list_ui(ui: &mut egui::Ui, state: &mut DesignerState) {
    let ids: Vec<(String, String)> = state
        .workspace
        .parts
        .iter()
        .map(|(k, v)| (k.clone(), v.name.clone()))
        .collect();
    let mut pick = None;
    egui::ScrollArea::vertical()
        .id_salt("parts_scroll")
        .max_height(130.0)
        .show(ui, |ui| {
            for (id, name) in &ids {
                let active = state.editing_part && state.current_id == *id;
                let usages = state.part_usages(id);
                let usage_note = if usages.is_empty() {
                    String::from("미사용")
                } else {
                    format!("사용: {}", usages.join(", "))
                };
                if ui
                    .selectable_label(active, format!("{id} ({name}) · {usage_note}"))
                    .clicked()
                {
                    pick = Some(id.clone());
                }
            }
        });
    if let Some(id) = pick {
        state.open_target(&id, true);
    }
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut state.new_part_name)
                .hint_text("새 부품 id")
                .desired_width(140.0),
        );
        if ui.button("+ 새 부품").clicked() {
            let id = state.new_part_name.trim().to_ascii_lowercase();
            if !valid_screen_id(&id) {
                state.status = Some((true, String::from("영문 소문자·숫자·_·- 만 쓸 수 있습니다")));
            } else if state.workspace.parts.contains_key(&id) {
                state.status = Some((true, format!("부품 '{id}' 이 이미 있습니다")));
            } else {
                state.workspace.parts.insert(id.clone(), Screen::new(&id));
                state.new_part_name.clear();
                state.open_target(&id, true);
            }
        }
    });
}

fn widget_tree_ui(ui: &mut egui::Ui, state: &mut DesignerState) {
    ui.horizontal(|ui| {
        ui.strong("위젯 트리");
        ui.menu_button("+ 추가", |ui| {
            let kinds: &[(&str, WidgetKind)] = &[
                ("패널 (테두리 있음)", WidgetKind::Panel { frame: true }),
                ("투명 묶음 패널", WidgetKind::Panel { frame: false }),
                (
                    "색 채움 (Fill)",
                    WidgetKind::Fill {
                        color: (0.12, 0.14, 0.20, 0.85),
                        alpha_value: None,
                    },
                ),
                (
                    "글자 (Text)",
                    WidgetKind::Text {
                        format: String::from("{health} / {max_health}"),
                        scale: 1.0,
                        align: TextAlign::Left,
                    },
                ),
                (
                    "문단 (Paragraph)",
                    WidgetKind::Paragraph {
                        format: String::from("{objective_text}"),
                        scale: 1.0,
                    },
                ),
                (
                    "비율 막대 (Bar)",
                    WidgetKind::Bar {
                        value: String::from("health_ratio"),
                        dir: BarDir::LeftToRight,
                        color: (0.90, 0.22, 0.20, 1.0),
                    },
                ),
                (
                    "버튼 (Button)",
                    WidgetKind::Button {
                        label: String::from("버튼"),
                        event: String::from("restart"),
                        args: Vec::new(),
                    },
                ),
                (
                    "그림 (Image)",
                    WidgetKind::Image {
                        path: state
                            .workspace
                            .images
                            .keys()
                            .next()
                            .cloned()
                            .unwrap_or_default(),
                        value: None,
                        region: None,
                        border: 0,
                        tint: (1.0, 1.0, 1.0, 1.0),
                        fit: ImageFit::Stretch,
                        pad_color: None,
                    },
                ),
                (
                    "목록 (List)",
                    WidgetKind::List {
                        source: String::from("weapons"),
                        item_part: String::from("weapon_row"),
                        row_height: 24,
                        gap: 2,
                        event: Some(String::from("select_weapon")),
                        arg_field: Some(String::from("slot")),
                        max_items: None,
                    },
                ),
                (
                    "격자 (Grid)",
                    WidgetKind::Grid {
                        source: String::from("weapons"),
                        columns: 3,
                        cell_size: 48,
                        gap: 6,
                        item_part: None,
                        event: Some(String::from("select_weapon")),
                        arg_field: Some(String::from("slot")),
                    },
                ),
                (
                    "조준점 (Crosshair)",
                    WidgetKind::Crosshair {
                        spread: String::from("aim_ratio"),
                        invert: true,
                        hit: Some(String::from("hit_marker")),
                        color: (1.0, 1.0, 1.0, 0.95),
                        hit_color: (1.0, 0.25, 0.20, 1.0),
                        thickness: 2.5,
                        length: 10.0,
                        gap: 5.0,
                        dot: false,
                    },
                ),
                (
                    "부품 (Part)",
                    WidgetKind::Part {
                        name: state
                            .workspace
                            .parts
                            .keys()
                            .next()
                            .cloned()
                            .unwrap_or_default(),
                    },
                ),
            ];
            for (lbl, kind) in kinds {
                if ui.button(*lbl).clicked() {
                    add_widget(state, kind.clone());
                }
            }
        });
    });
    ui.weak("끌어서 순서/부모 변경 · Ctrl+클릭 다중 선택");

    let rows = state
        .current_screen()
        .map(|s| tree_ops::flatten_tree(&s.widgets))
        .unwrap_or_default();

    let mut drop_move: Option<(String, String, bool)> = None;
    let mut click_select: Option<(String, bool)> = None;

    egui::ScrollArea::vertical()
        .id_salt("widget_tree_scroll")
        .max_height((ui.available_height() - 62.0).max(120.0))
        .show(ui, |ui| {
            for (id, depth, kind_lbl) in &rows {
                let is_sel = state.selected.contains(id);
                let is_hidden = state.hidden_widgets.contains(id);
                let is_locked = state.locked_widgets.contains(id);
                ui.horizontal(|ui| {
                    ui.add_space(*depth as f32 * 14.0);
                    let eye = if is_hidden { "숨" } else { "보" };
                    if ui
                        .small_button(eye)
                        .on_hover_text("편집기에서 숨기기/보이기")
                        .clicked()
                    {
                        if is_hidden {
                            state.hidden_widgets.remove(id);
                        } else {
                            state.hidden_widgets.insert(id.clone());
                        }
                    }
                    let lock = if is_locked { "잠" } else { "열" };
                    if ui.small_button(lock).on_hover_text("잠그기/풀기").clicked() {
                        if is_locked {
                            state.locked_widgets.remove(id);
                        } else {
                            state.locked_widgets.insert(id.clone());
                        }
                    }
                    let text = format!("{id} ({kind_lbl})");
                    let drag_id = egui::Id::new(("tree_drag", id));
                    let resp = ui
                        .dnd_drag_source(drag_id, id.clone(), |ui| {
                            ui.selectable_label(is_sel, text)
                        })
                        .response;
                    if resp.clicked() {
                        let ctrl = ui.input(|i| i.modifiers.command);
                        click_select = Some((id.clone(), ctrl));
                    }
                    if let Some(payload) = resp.dnd_release_payload::<String>() {
                        let into_child = ui.input(|i| i.modifiers.shift);
                        drop_move = Some(((*payload).clone(), id.clone(), into_child));
                    }
                });
            }
            if rows.is_empty() {
                ui.weak("(위젯 없음 — '+ 추가' 로 넣으세요)");
            }
        });

    if let Some((id, multi)) = click_select {
        if multi {
            state.toggle_select(id);
        } else {
            state.select_single(Some(id));
        }
    }
    if let Some((src, dst, into_child)) = drop_move {
        state.push_undo();
        let res = if let Some(screen) = state.current_screen_mut() {
            if into_child {
                tree_ops::reparent(&mut screen.widgets, &src, Some(&dst))
            } else {
                tree_ops::move_before(&mut screen.widgets, &src, &dst)
            }
        } else {
            Ok(())
        };
        match res {
            Ok(()) => state.check_dirty = true,
            Err(e) => state.status = Some((true, e)),
        }
    }

    // 선택한 위젯들을 부품으로 묶기 (요구사항 7.1)
    if !state.editing_part && !state.selected.is_empty() {
        ui.separator();
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut state.extract_part_name)
                    .hint_text("부품 이름")
                    .desired_width(110.0),
            );
            if ui.button("부품으로 묶기").clicked() {
                let pname = state.extract_part_name.trim().to_ascii_lowercase();
                if !valid_screen_id(&pname) {
                    state.status = Some((
                        true,
                        String::from("부품 이름은 영문 소문자·숫자·_·- 만 허용"),
                    ));
                } else if state.workspace.parts.contains_key(&pname) {
                    state.status = Some((true, format!("부품 '{pname}' 이 이미 있습니다")));
                } else {
                    state.push_undo();
                    let sel = state.selected.clone();
                    let extracted = state
                        .current_screen_mut()
                        .map(|s| tree_ops::extract_to_part(s, &sel, &pname));
                    match extracted {
                        Some(Ok((part_screen, new_widget_id))) => {
                            state.workspace.parts.insert(pname.clone(), part_screen);
                            state.select_single(Some(new_widget_id));
                            state.extract_part_name.clear();
                            state.check_dirty = true;
                            state.status = Some((false, format!("부품 '{pname}' 생성 및 교체됨")));
                        }
                        Some(Err(e)) => state.status = Some((true, e)),
                        None => {}
                    }
                }
            }
        });
    }
}

fn add_widget(state: &mut DesignerState, kind: WidgetKind) {
    state.push_undo();
    let parent = state.primary_selected.clone();
    let prefix = match &kind {
        WidgetKind::Panel { .. } => "panel",
        WidgetKind::Fill { .. } => "fill",
        WidgetKind::Image { .. } => "image",
        WidgetKind::Text { .. } => "text",
        WidgetKind::Paragraph { .. } => "para",
        WidgetKind::Bar { .. } => "bar",
        WidgetKind::Button { .. } => "btn",
        WidgetKind::List { .. } => "list",
        WidgetKind::Grid { .. } => "grid",
        WidgetKind::Crosshair { .. } => "crosshair",
        WidgetKind::Part { .. } => "part",
    };
    if let Some(screen) = state.current_screen_mut() {
        let id = tree_ops::unique_widget_id(&screen.widgets, prefix);
        let w = Widget::new(id.clone(), kind);
        tree_ops::insert_into(&mut screen.widgets, parent.as_deref(), w);
        state.select_single(Some(id));
        state.check_dirty = true;
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 오른쪽 패널: 속성 · 테마/스킨 · 미리보기/눌러 보기
// ─────────────────────────────────────────────────────────────────────────────

fn right_inspector_panel(ui: &mut egui::Ui, state: &mut DesignerState) {
    egui::Panel::right("designer_right")
        .resizable(true)
        .default_size(350.0)
        .min_size(290.0)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut state.right_tab, RightTab::Inspector, "속성");
                ui.selectable_value(&mut state.right_tab, RightTab::ThemeSkins, "테마 · 스킨");
                ui.selectable_value(
                    &mut state.right_tab,
                    RightTab::PreviewTest,
                    "미리보기 · 눌러 보기",
                );
            });
            ui.separator();

            egui::ScrollArea::vertical()
                .id_salt("right_panel_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| match state.right_tab {
                    RightTab::Inspector => inspector_tab(ui, state),
                    RightTab::ThemeSkins => theme_skins_tab(ui, state),
                    RightTab::PreviewTest => preview_test_tab(ui, state),
                });
        });
}

fn inspector_tab(ui: &mut egui::Ui, state: &mut DesignerState) {
    // 1) 화면 공통 속성 (4.4)
    let before_screen = state.current_screen().cloned();
    let is_part = state.editing_part;
    if let Some(screen) = state.current_screen_mut() {
        egui::CollapsingHeader::new(if is_part {
            "부품 설정"
        } else {
            "화면 설정"
        })
        .default_open(false)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("이름");
                ui.text_edit_singleline(&mut screen.name);
            });
            if !is_part {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut screen.modal, "모달 (뒤 클릭 막기)");
                    ui.checkbox(&mut screen.pause, "일시정지");
                    ui.checkbox(&mut screen.cursor, "커서 보이기");
                });
                ui.horizontal(|ui| {
                    let mut has_tr = screen.transition.is_some();
                    if ui.checkbox(&mut has_tr, "전환 효과").changed() {
                        screen.transition = has_tr.then_some(Transition {
                            kind: TransitionKind::Fade,
                            ms: 180,
                        });
                    }
                    if let Some(tr) = screen.transition.as_mut() {
                        egui::ComboBox::from_id_salt("screen_tr_kind")
                            .selected_text(tr.kind.label())
                            .show_ui(ui, |ui| {
                                for k in TransitionKind::ALL {
                                    ui.selectable_value(&mut tr.kind, k, k.label());
                                }
                            });
                        ui.add(
                            egui::DragValue::new(&mut tr.ms)
                                .range(20..=2000)
                                .suffix("ms"),
                        );
                    }
                });
            }
        });
    }
    if state.current_screen() != before_screen.as_ref()
        && let Some(prev) = before_screen
    {
        state.history.push(Snapshot {
            screen: prev,
            theme: state.workspace.theme.clone(),
        });
        state.check_dirty = true;
    }

    ui.separator();

    // 2) 선택 위젯 속성
    let Some(sel_id) = state.primary_selected.clone() else {
        ui.weak("왼쪽 트리나 캔버스에서 위젯을 고르세요.");
        return;
    };
    let catalog = state.workspace.catalog.clone();
    let part_names: Vec<String> = state.workspace.parts.keys().cloned().collect();
    let skin_names: Vec<String> = state.workspace.theme.skins.keys().cloned().collect();
    let image_names: Vec<String> = state.workspace.images.keys().cloned().collect();
    let theme_style = state.workspace.theme.style;
    let is_part_editor = state.editing_part;

    let before = state.current_screen().cloned();
    let mut open_part_request: Option<String> = None;
    let mut rename_to: Option<String> = None;
    let mut reorder_dir: Option<i32> = None;

    if let Some(screen) = state.current_screen_mut()
        && let Some(w) = tree_ops::find_mut(&mut screen.widgets, &sel_id)
    {
        ui.horizontal(|ui| {
            ui.strong(format!("위젯 · {}", w.kind.label()));
            if ui.small_button("⬆ 위로").clicked() {
                reorder_dir = Some(-1);
            }
            if ui.small_button("⬇ 아래로").clicked() {
                reorder_dir = Some(1);
            }
        });
        ui.horizontal(|ui| {
            ui.label("id");
            let mut id_edit = w.id.clone();
            if ui.text_edit_singleline(&mut id_edit).changed() {
                rename_to = Some(id_edit);
            }
        });

        // 앵커 9칸 시각 선택기 + 늘이기 (요구사항 7.1)
        ui.label("앵커");
        ui.horizontal(|ui| {
            egui::Grid::new("anchor_9grid")
                .spacing([3.0, 3.0])
                .show(ui, |ui| {
                    for (i, a) in Anchor::NINE.iter().enumerate() {
                        let on = w.anchor == *a;
                        let glyph = match a {
                            Anchor::TopLeft => "↖",
                            Anchor::Top => "↑",
                            Anchor::TopRight => "↗",
                            Anchor::Left => "←",
                            Anchor::Center => "•",
                            Anchor::Right => "→",
                            Anchor::BottomLeft => "↙",
                            Anchor::Bottom => "↓",
                            Anchor::BottomRight => "↘",
                            Anchor::Stretch => "⛶",
                        };
                        if ui
                            .add_sized([24.0, 24.0], egui::Button::selectable(on, glyph))
                            .on_hover_text(a.label())
                            .clicked()
                        {
                            w.anchor = *a;
                        }
                        if i % 3 == 2 {
                            ui.end_row();
                        }
                    }
                });
            ui.vertical(|ui| {
                ui.selectable_value(&mut w.anchor, Anchor::Stretch, "⛶ 늘이기 (가득)");
                ui.weak(w.anchor.label());
            });
        });

        // 위치·크기
        ui.horizontal(|ui| {
            ui.label("위치");
            ui.add(egui::DragValue::new(&mut w.pos.0).prefix("x "));
            ui.add(egui::DragValue::new(&mut w.pos.1).prefix("y "));
        });
        ui.horizontal(|ui| {
            let mut fixed = w.size.is_some();
            if ui.checkbox(&mut fixed, "크기 고정").changed() {
                w.size = fixed.then(|| w.kind.default_size().unwrap_or((120, 32)));
            }
            if let Some((sw, sh)) = w.size.as_mut() {
                ui.add(egui::DragValue::new(sw).range(1..=4096).prefix("w "));
                ui.add(egui::DragValue::new(sh).range(1..=4096).prefix("h "));
            }
        });

        // 보이기 조건 (카탈로그 bool 드롭다운 + ! 부정 — 없는 이름은 빨갛게 표시하되 지우지 않는다)
        show_condition_picker(ui, &mut w.show, &catalog, is_part_editor);

        ui.separator();
        // 위젯 종류별 바인딩 속성
        kind_inspector(
            ui,
            &mut w.kind,
            &catalog,
            &part_names,
            &image_names,
            is_part_editor,
            &mut open_part_request,
        );

        ui.separator();
        // 자식 자동 정렬 (stack)
        let mut stack_on = w.stack.is_some();
        if ui
            .checkbox(&mut stack_on, "자식 자동 정렬 (stack)")
            .changed()
        {
            w.stack = stack_on.then_some(Stack {
                dir: StackDir::Column,
                gap: 8,
                pad: 4,
                align: StackAlign::Center,
            });
        }
        if let Some(st) = w.stack.as_mut() {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut st.dir, StackDir::Row, "가로");
                ui.selectable_value(&mut st.dir, StackDir::Column, "세로");
                ui.add(
                    egui::DragValue::new(&mut st.gap)
                        .range(-64..=200)
                        .prefix("간격 "),
                );
                ui.add(
                    egui::DragValue::new(&mut st.pad)
                        .range(0..=200)
                        .prefix("여백 "),
                );
            });
            ui.horizontal(|ui| {
                ui.label("맞춤");
                ui.selectable_value(&mut st.align, StackAlign::Start, "앞");
                ui.selectable_value(&mut st.align, StackAlign::Center, "가운데");
                ui.selectable_value(&mut st.align, StackAlign::End, "끝");
            });
        }

        // 스킨 고르기
        if let Some(role) = w.kind.skin_role() {
            let shown = match &w.skin {
                None => String::from("테마 기본"),
                Some(s) if s.is_empty() => String::from("없음 (색만)"),
                Some(s) => s.clone(),
            };
            ui.horizontal(|ui| {
                ui.label(format!("스킨 ({})", role.label()));
                egui::ComboBox::from_id_salt(("w_skin", &w.id))
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut w.skin, None, "테마 기본");
                        ui.selectable_value(&mut w.skin, Some(String::new()), "없음 (색만)");
                        for sn in &skin_names {
                            ui.selectable_value(&mut w.skin, Some(sn.clone()), sn);
                        }
                    });
            });
        }

        // 색 덮어쓰기
        egui::CollapsingHeader::new("색 덮어쓰기 (이 위젯만)")
            .id_salt(("w_style", &w.id))
            .show(ui, |ui| {
                egui::Grid::new(("w_style_grid", &w.id))
                    .num_columns(2)
                    .show(ui, |ui| {
                        for (key, lbl, slot) in w.style.slots_mut() {
                            let mut on = slot.is_some();
                            if ui.checkbox(&mut on, lbl).changed() {
                                *slot = on.then_some(match key {
                                    "text" => theme_style.text,
                                    "back" => theme_style.panel_back,
                                    "edge" => theme_style.panel_edge,
                                    "hover" => theme_style.button_hover,
                                    _ => theme_style.button_press,
                                });
                            }
                            if let Some(c) = slot {
                                color_edit(ui, c);
                            } else {
                                ui.weak("테마");
                            }
                            ui.end_row();
                        }
                    });
            });
    }

    if let Some(new_name) = rename_to {
        let trimmed = new_name.trim();
        let dup = state
            .current_screen()
            .is_some_and(|s| trimmed != sel_id && tree_ops::find(&s.widgets, trimmed).is_some());
        if !trimmed.is_empty() && !dup {
            if let Some(prev) = before.clone() {
                state.history.push(Snapshot {
                    screen: prev,
                    theme: state.workspace.theme.clone(),
                });
            }
            if let Some(screen) = state.current_screen_mut()
                && let Some(w) = tree_ops::find_mut(&mut screen.widgets, &sel_id)
            {
                w.id = trimmed.to_owned();
            }
            state.select_single(Some(trimmed.to_owned()));
            state.check_dirty = true;
        }
    } else if let Some(dir) = reorder_dir {
        state.push_undo();
        if let Some(screen) = state.current_screen_mut()
            && tree_ops::reorder(&mut screen.widgets, &sel_id, dir)
        {
            state.check_dirty = true;
        }
    } else if state.current_screen() != before.as_ref()
        && let Some(prev) = before
    {
        state.history.push(Snapshot {
            screen: prev,
            theme: state.workspace.theme.clone(),
        });
        state.check_dirty = true;
    }

    if let Some(part_name) = open_part_request
        && state.workspace.parts.contains_key(&part_name)
    {
        state.open_target(&part_name, true);
    }
}

fn show_condition_picker(
    ui: &mut egui::Ui,
    show: &mut Option<String>,
    catalog: &Catalog,
    allow_item_fields: bool,
) {
    let raw = show.clone().unwrap_or_default();
    let parsed = template::parse_show(&raw);
    let mut negated = parsed.as_ref().is_some_and(|p| p.negated);
    let base_name = parsed
        .as_ref()
        .map(|p| {
            if p.is_item_field {
                format!(".{}", p.name)
            } else {
                p.name.to_owned()
            }
        })
        .unwrap_or_default();

    ui.horizontal(|ui| {
        ui.label("보이기");
        let display = if show.is_none() {
            String::from("항상 보이기")
        } else {
            show.clone().unwrap_or_default()
        };
        egui::ComboBox::from_id_salt("show_cond_combo")
            .selected_text(display)
            .width(170.0)
            .show_ui(ui, |ui| {
                if ui.selectable_label(show.is_none(), "항상 보이기").clicked() {
                    *show = None;
                }
                for v in catalog.values.iter().filter(|v| v.ty == ValueType::Bool) {
                    let lbl = format!("{} ({})", v.name, v.label);
                    if ui.selectable_label(base_name == v.name, lbl).clicked() {
                        *show = Some(if negated {
                            format!("!{}", v.name)
                        } else {
                            v.name.clone()
                        });
                    }
                }
                if allow_item_fields {
                    ui.separator();
                    ui.weak("목록 항목 필드");
                    for l in &catalog.lists {
                        for f in l.fields.iter().filter(|f| f.ty == ValueType::Bool) {
                            let dotted = format!(".{}", f.name);
                            if ui
                                .selectable_label(
                                    base_name == dotted,
                                    format!("{dotted} ({})", l.name),
                                )
                                .clicked()
                            {
                                *show = Some(if negated {
                                    format!("!{dotted}")
                                } else {
                                    dotted
                                });
                            }
                        }
                    }
                }
            });
        if show.is_some() && ui.checkbox(&mut negated, "반대 (! )").changed() {
            *show = Some(if negated {
                format!("!{base_name}")
            } else {
                base_name.clone()
            });
        }
    });

    // 카탈로그에 없는 이름이면 빨갛게 표시 (지우지는 않는다 — 요구사항 5)
    if let Some(p) = parsed
        && !p.is_item_field
        && catalog.value_def(p.name).is_none()
    {
        ui.colored_label(
            egui::Color32::from_rgb(245, 95, 90),
            format!("⚠ 카탈로그에 없는 보이기 값: '{}'", p.name),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn kind_inspector(
    ui: &mut egui::Ui,
    kind: &mut WidgetKind,
    catalog: &Catalog,
    part_names: &[String],
    image_names: &[String],
    allow_item_fields: bool,
    open_part_request: &mut Option<String>,
) {
    match kind {
        WidgetKind::Panel { frame } => {
            ui.checkbox(frame, "테두리·바탕 그리기 (frame)");
        }
        WidgetKind::Fill { color, alpha_value } => {
            let mut c = [color.0, color.1, color.2, color.3];
            ui.horizontal(|ui| {
                ui.label("색");
                color_edit(ui, &mut c);
            });
            *color = (c[0], c[1], c[2], c[3]);
            optional_typed_value_combo(
                ui,
                "투명도 바인딩 (ratio)",
                "fill_alpha_val",
                alpha_value,
                catalog,
                &[ValueType::Ratio, ValueType::Float],
            );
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
            optional_typed_value_combo(
                ui,
                "동적 그림 값",
                "img_val",
                value,
                catalog,
                &[ValueType::Image, ValueType::Text],
            );
            if value.is_none() {
                ui.horizontal(|ui| {
                    ui.label("그림");
                    egui::ComboBox::from_id_salt("img_path_combo")
                        .selected_text(if path.is_empty() {
                            "선택…"
                        } else {
                            path.as_str()
                        })
                        .width(190.0)
                        .show_ui(ui, |ui| {
                            for p in image_names {
                                ui.selectable_value(path, p.clone(), p);
                            }
                        });
                });
                ui.horizontal(|ui| {
                    ui.label("경로");
                    ui.text_edit_singleline(path);
                });
            }
            ui.horizontal(|ui| {
                ui.label("9분할 가장자리");
                ui.add(egui::DragValue::new(border).range(0..=256).suffix("px"));
            });
            ui.horizontal(|ui| {
                ui.label("채우기");
                for f in ImageFit::ALL {
                    ui.selectable_value(fit, f, f.label());
                }
            });
            let mut tc = [tint.0, tint.1, tint.2, tint.3];
            ui.horizontal(|ui| {
                ui.label("곱하는 색");
                color_edit(ui, &mut tc);
            });
            *tint = (tc[0], tc[1], tc[2], tc[3]);
            let mut has_reg = region.is_some();
            if ui.checkbox(&mut has_reg, "일부 영역 (region)").changed() {
                *region = has_reg.then_some((0, 0, 64, 64));
            }
            if let Some((rx, ry, rw, rh)) = region.as_mut() {
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(rx).prefix("x "));
                    ui.add(egui::DragValue::new(ry).prefix("y "));
                    ui.add(egui::DragValue::new(rw).range(1..=4096).prefix("w "));
                    ui.add(egui::DragValue::new(rh).range(1..=4096).prefix("h "));
                });
            }
            if *fit == ImageFit::Contain {
                let mut has_pad = pad_color.is_some();
                if ui.checkbox(&mut has_pad, "여백 채움 색").changed() {
                    *pad_color = has_pad.then_some((0.0, 0.0, 0.0, 0.98));
                }
                if let Some(pc) = pad_color.as_mut() {
                    let mut arr = [pc.0, pc.1, pc.2, pc.3];
                    color_edit(ui, &mut arr);
                    *pc = (arr[0], arr[1], arr[2], arr[3]);
                }
            }
        }
        WidgetKind::Text {
            format,
            scale,
            align,
        } => {
            ui.label("문구 틀");
            ui.text_edit_singleline(format);
            value_insert_dropdown(ui, format, catalog, allow_item_fields);
            ui.horizontal(|ui| {
                ui.label("글자 배율");
                ui.add(egui::DragValue::new(scale).speed(0.05).range(0.5..=4.0));
                ui.label("맞춤");
                for a in TextAlign::ALL {
                    ui.selectable_value(align, a, a.label());
                }
            });
        }
        WidgetKind::Paragraph { format, scale } => {
            ui.label("문단 틀");
            ui.add(egui::TextEdit::multiline(format).desired_rows(3));
            value_insert_dropdown(ui, format, catalog, allow_item_fields);
            ui.horizontal(|ui| {
                ui.label("글자 배율");
                ui.add(egui::DragValue::new(scale).speed(0.05).range(0.5..=4.0));
            });
        }
        WidgetKind::Bar { value, dir, color } => {
            typed_value_combo(
                ui,
                "비율 값",
                "bar_val",
                value,
                catalog,
                &[ValueType::Ratio, ValueType::Float],
            );
            ui.horizontal(|ui| {
                ui.label("방향");
                egui::ComboBox::from_id_salt("bar_dir")
                    .selected_text(dir.label())
                    .show_ui(ui, |ui| {
                        for d in BarDir::ALL {
                            ui.selectable_value(dir, d, d.label());
                        }
                    });
            });
            let mut c = [color.0, color.1, color.2, color.3];
            ui.horizontal(|ui| {
                ui.label("채움 색");
                color_edit(ui, &mut c);
            });
            *color = (c[0], c[1], c[2], c[3]);
        }
        WidgetKind::Button { label, event, args } => {
            ui.horizontal(|ui| {
                ui.label("버튼 글자");
                ui.text_edit_singleline(label);
            });
            // 이벤트 고르기 + 인자 타입에 맞는 입력칸 (요구사항 7.1)
            ui.horizontal(|ui| {
                ui.label("이벤트");
                let sel_text = catalog.event_def(event).map_or_else(
                    || {
                        if event.is_empty() {
                            String::from("(없음)")
                        } else {
                            format!("{event} (미등록)")
                        }
                    },
                    |e| format!("{} — {}", e.name, e.label),
                );
                egui::ComboBox::from_id_salt("btn_event_combo")
                    .selected_text(sel_text)
                    .width(200.0)
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(event.is_empty(), "(없음)").clicked() {
                            event.clear();
                            args.clear();
                        }
                        for ev in &catalog.events {
                            let lbl = format!("{}  ({})", ev.name, ev.label);
                            if ui.selectable_label(*event == ev.name, lbl).clicked() {
                                *event = ev.name.clone();
                                *args = ev.args.iter().map(|a| a.ty.default_value()).collect();
                            }
                        }
                    });
            });
            if !event.is_empty() {
                match catalog.event_def(event) {
                    Some(def) => {
                        if args.len() != def.args.len() {
                            args.resize_with(def.args.len(), || Value::Int(0));
                        }
                        for (i, arg_def) in def.args.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(format!("인자 {} ({})", arg_def.name, arg_def.ty.label()));
                                edit_typed_value(ui, &mut args[i], arg_def.ty);
                            });
                        }
                    }
                    None => {
                        ui.colored_label(
                            egui::Color32::from_rgb(245, 95, 90),
                            format!("⚠ 카탈로그에 없는 이벤트: '{event}'"),
                        );
                    }
                }
            }
        }
        WidgetKind::List {
            source,
            item_part,
            row_height,
            gap,
            event,
            arg_field,
            max_items,
        } => {
            list_source_combo(ui, "목록 값", "list_src", source, catalog);
            ui.horizontal(|ui| {
                ui.label("줄 부품");
                egui::ComboBox::from_id_salt("list_item_part")
                    .selected_text(if item_part.is_empty() {
                        "(기본)"
                    } else {
                        item_part.as_str()
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(item_part, String::new(), "(기본)");
                        for p in part_names {
                            ui.selectable_value(item_part, p.clone(), p);
                        }
                    });
                if !item_part.is_empty() && ui.small_button("원본 열기").clicked() {
                    *open_part_request = Some(item_part.clone());
                }
            });
            ui.horizontal(|ui| {
                ui.label("줄 높이");
                ui.add(egui::DragValue::new(row_height).range(8..=200));
                ui.label("간격");
                ui.add(egui::DragValue::new(gap).range(-16..=64));
            });
            ui.horizontal(|ui| {
                let mut lim = max_items.is_some();
                if ui.checkbox(&mut lim, "최대 줄 수").changed() {
                    *max_items = lim.then_some(5);
                }
                if let Some(m) = max_items.as_mut() {
                    ui.add(egui::DragValue::new(m).range(1..=64));
                }
            });
            optional_event_and_field(ui, "list", source, event, arg_field, catalog);
        }
        WidgetKind::Grid {
            source,
            columns,
            cell_size,
            gap,
            item_part,
            event,
            arg_field,
        } => {
            list_source_combo(ui, "목록 값", "grid_src", source, catalog);
            ui.horizontal(|ui| {
                ui.label("열 수");
                ui.add(egui::DragValue::new(columns).range(1..=16));
                ui.label("칸 크기");
                ui.add(egui::DragValue::new(cell_size).range(12..=256));
                ui.label("간격");
                ui.add(egui::DragValue::new(gap).range(0..=64));
            });
            ui.horizontal(|ui| {
                ui.label("칸 부품");
                let cur = item_part.as_deref().unwrap_or("(기본)");
                egui::ComboBox::from_id_salt("grid_part")
                    .selected_text(cur)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(item_part, None, "(기본)");
                        for p in part_names {
                            ui.selectable_value(item_part, Some(p.clone()), p);
                        }
                    });
                if let Some(p) = item_part.as_ref()
                    && ui.small_button("원본 열기").clicked()
                {
                    *open_part_request = Some(p.clone());
                }
            });
            optional_event_and_field(ui, "grid", source, event, arg_field, catalog);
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
            typed_value_combo(
                ui,
                "벌어짐 값",
                "ch_spread",
                spread,
                catalog,
                &[ValueType::Ratio, ValueType::Float],
            );
            ui.checkbox(invert, "값 클수록 오므라듦 (aim_ratio 용)");
            optional_typed_value_combo(
                ui,
                "명중 값 (bool)",
                "ch_hit",
                hit,
                catalog,
                &[ValueType::Bool],
            );
            ui.horizontal(|ui| {
                ui.label("굵기");
                ui.add(egui::DragValue::new(thickness).speed(0.2).range(1.0..=12.0));
                ui.label("길이");
                ui.add(egui::DragValue::new(length).speed(0.5).range(2.0..=48.0));
                ui.label("틈");
                ui.add(egui::DragValue::new(gap).speed(0.5).range(0.0..=48.0));
            });
            ui.checkbox(dot, "가운데 점");
            let mut c = [color.0, color.1, color.2, color.3];
            let mut hc = [hit_color.0, hit_color.1, hit_color.2, hit_color.3];
            ui.horizontal(|ui| {
                ui.label("기본 색");
                color_edit(ui, &mut c);
                ui.label("명중 색");
                color_edit(ui, &mut hc);
            });
            *color = (c[0], c[1], c[2], c[3]);
            *hit_color = (hc[0], hc[1], hc[2], hc[3]);
        }
        WidgetKind::Part { name } => {
            ui.horizontal(|ui| {
                ui.label("부품");
                egui::ComboBox::from_id_salt("part_pick")
                    .selected_text(if name.is_empty() {
                        "선택…"
                    } else {
                        name.as_str()
                    })
                    .show_ui(ui, |ui| {
                        for p in part_names {
                            ui.selectable_value(name, p.clone(), p);
                        }
                    });
                if !name.is_empty() && ui.button("부품 원본 열기").clicked() {
                    *open_part_request = Some(name.clone());
                }
            });
        }
    }
}

/// 글자 틀에 `{값}` 넣기 드롭다운 (카탈로그 묶음·설명·타입 표시 + 모르는 이름 빨간 경고).
fn value_insert_dropdown(
    ui: &mut egui::Ui,
    format: &mut String,
    catalog: &Catalog,
    allow_item_fields: bool,
) {
    let mut groups: BTreeMap<&str, Vec<&nexus_ui::ValueDef>> = BTreeMap::new();
    for v in &catalog.values {
        let g = if v.group.is_empty() {
            "기본"
        } else {
            v.group.as_str()
        };
        groups.entry(g).or_default().push(v);
    }
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt("val_insert_combo")
            .selected_text("+ 값 넣기…")
            .width(170.0)
            .show_ui(ui, |ui| {
                for (group, defs) in &groups {
                    ui.strong(*group);
                    for v in defs {
                        let lbl = format!("  {}  {{{}}} [{}]", v.label, v.name, v.ty.label());
                        if ui.selectable_label(false, lbl).clicked() {
                            if v.ty == ValueType::Float {
                                format.push_str(&format!("{{{}:.1}}", v.name));
                            } else {
                                format.push_str(&format!("{{{}}}", v.name));
                            }
                        }
                    }
                }
                if allow_item_fields {
                    ui.separator();
                    ui.strong("목록 항목 필드");
                    for l in &catalog.lists {
                        for f in &l.fields {
                            let lbl = format!(
                                "  {}.{}  {{.{}}} [{}]",
                                l.name,
                                f.label,
                                f.name,
                                f.ty.label()
                            );
                            if ui.selectable_label(false, lbl).clicked() {
                                format.push_str(&format!("{{.{}}}", f.name));
                            }
                        }
                    }
                }
            });
        ui.weak("예: {time_left:.0}");
    });
    if let Ok(phs) = template::parse_placeholders(format) {
        let unknown: Vec<String> = phs
            .into_iter()
            .filter(|p| !p.is_item_field && catalog.value_def(&p.name).is_none())
            .map(|p| p.name)
            .collect();
        if !unknown.is_empty() {
            ui.colored_label(
                egui::Color32::from_rgb(245, 95, 90),
                format!("⚠ 카탈로그에 없는 값: {}", unknown.join(", ")),
            );
        }
    }
}

fn typed_value_combo(
    ui: &mut egui::Ui,
    label: &str,
    salt: &str,
    value: &mut String,
    catalog: &Catalog,
    types: &[ValueType],
) {
    ui.horizontal(|ui| {
        ui.label(label);
        egui::ComboBox::from_id_salt(salt)
            .selected_text(if value.is_empty() {
                "(선택)"
            } else {
                value.as_str()
            })
            .show_ui(ui, |ui| {
                for v in catalog.values.iter().filter(|v| types.contains(&v.ty)) {
                    let lbl = format!("{} — {} [{}]", v.name, v.label, v.ty.label());
                    ui.selectable_value(value, v.name.clone(), lbl);
                }
            });
    });
    if !value.is_empty() && !value.starts_with('.') && catalog.value_def(value).is_none() {
        ui.colored_label(
            egui::Color32::from_rgb(245, 95, 90),
            format!("⚠ 카탈로그에 없는 값: '{value}'"),
        );
    }
}

fn optional_typed_value_combo(
    ui: &mut egui::Ui,
    label: &str,
    salt: &str,
    slot: &mut Option<String>,
    catalog: &Catalog,
    types: &[ValueType],
) {
    ui.horizontal(|ui| {
        ui.label(label);
        let cur = slot.as_deref().unwrap_or("(없음)");
        egui::ComboBox::from_id_salt(salt)
            .selected_text(cur)
            .show_ui(ui, |ui| {
                ui.selectable_value(slot, None, "(없음)");
                for v in catalog.values.iter().filter(|v| types.contains(&v.ty)) {
                    let lbl = format!("{} — {}", v.name, v.label);
                    ui.selectable_value(slot, Some(v.name.clone()), lbl);
                }
            });
    });
    if let Some(name) = slot.as_deref()
        && !name.starts_with('.')
        && catalog.value_def(name).is_none()
    {
        ui.colored_label(
            egui::Color32::from_rgb(245, 95, 90),
            format!("⚠ 카탈로그에 없는 값: '{name}'"),
        );
    }
}

fn list_source_combo(
    ui: &mut egui::Ui,
    label: &str,
    salt: &str,
    source: &mut String,
    catalog: &Catalog,
) {
    ui.horizontal(|ui| {
        ui.label(label);
        egui::ComboBox::from_id_salt(salt)
            .selected_text(if source.is_empty() {
                "(선택)"
            } else {
                source.as_str()
            })
            .show_ui(ui, |ui| {
                for l in &catalog.lists {
                    ui.selectable_value(
                        source,
                        l.name.clone(),
                        format!("{} — {}", l.name, l.label),
                    );
                }
            });
    });
    if !source.is_empty() && catalog.list_def(source).is_none() {
        ui.colored_label(
            egui::Color32::from_rgb(245, 95, 90),
            format!("⚠ 카탈로그에 없는 목록: '{source}'"),
        );
    }
}

fn optional_event_and_field(
    ui: &mut egui::Ui,
    salt: &str,
    source: &str,
    event: &mut Option<String>,
    arg_field: &mut Option<String>,
    catalog: &Catalog,
) {
    ui.horizontal(|ui| {
        ui.label("줄 클릭 이벤트");
        egui::ComboBox::from_id_salt((salt, "ev"))
            .selected_text(event.as_deref().unwrap_or("(없음)"))
            .show_ui(ui, |ui| {
                ui.selectable_value(event, None, "(없음)");
                for ev in &catalog.events {
                    ui.selectable_value(
                        event,
                        Some(ev.name.clone()),
                        format!("{} — {}", ev.name, ev.label),
                    );
                }
            });
    });
    if event.is_some() {
        ui.horizontal(|ui| {
            ui.label("넘길 필드");
            egui::ComboBox::from_id_salt((salt, "arg_field"))
                .selected_text(arg_field.as_deref().unwrap_or("(줄 번호)"))
                .show_ui(ui, |ui| {
                    ui.selectable_value(arg_field, None, "(줄 번호 0..N)");
                    if let Some(def) = catalog.list_def(source) {
                        for f in &def.fields {
                            ui.selectable_value(
                                arg_field,
                                Some(f.name.clone()),
                                format!("{} [{}]", f.name, f.ty.label()),
                            );
                        }
                    }
                });
        });
    }
}

fn edit_typed_value(ui: &mut egui::Ui, val: &mut Value, ty: ValueType) {
    match ty {
        ValueType::Int => {
            let mut n = match val {
                Value::Int(v) => *v,
                Value::Float(v) => *v as i64,
                _ => 0,
            };
            if ui.add(egui::DragValue::new(&mut n)).changed() {
                *val = Value::Int(n);
            }
        }
        ValueType::Float => {
            let mut f = val.as_f64().unwrap_or(0.0);
            if ui.add(egui::DragValue::new(&mut f).speed(0.1)).changed() {
                *val = Value::Float(f);
            }
        }
        ValueType::Ratio => {
            let mut f = val.as_ratio().unwrap_or(0.0);
            if ui.add(egui::Slider::new(&mut f, 0.0..=1.0)).changed() {
                *val = Value::Float(f64::from(f));
            }
        }
        ValueType::Bool => {
            let mut b = val.as_bool().unwrap_or(false);
            if ui.checkbox(&mut b, "").changed() {
                *val = Value::Bool(b);
            }
        }
        ValueType::Text | ValueType::Image => {
            let mut s = val.as_str().unwrap_or("").to_owned();
            if ui.text_edit_singleline(&mut s).changed() {
                *val = Value::Text(s);
            }
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 테마 · 스킨 탭 (내장 생성기 + 생성형 이미지 연동)
// ─────────────────────────────────────────────────────────────────────────────

fn theme_skins_tab(ui: &mut egui::Ui, state: &mut DesignerState) {
    let before = state.workspace.theme.clone();

    ui.horizontal(|ui| {
        ui.label("기본 글자 크기");
        ui.add(
            egui::DragValue::new(&mut state.workspace.theme.font.size)
                .range(8..=64)
                .suffix("px"),
        );
    });

    egui::CollapsingHeader::new("테마 색 · 크기")
        .default_open(false)
        .show(ui, |ui| {
            egui::Grid::new("theme_colors_grid")
                .num_columns(2)
                .show(ui, |ui| {
                    for (_, lbl, col) in state.workspace.theme.style.colors_mut() {
                        ui.label(lbl);
                        color_edit(ui, col);
                        ui.end_row();
                    }
                    for (_, lbl, sz) in state.workspace.theme.style.sizes_mut() {
                        ui.label(lbl);
                        ui.add(egui::DragValue::new(sz).speed(0.5).range(1.0..=96.0));
                        ui.end_row();
                    }
                });
            if ui.button("기본 코믹 잉크 색으로 복원").clicked() {
                state.workspace.theme.style = nexus_ui::Style::default();
            }
        });

    ui.separator();
    ui.strong("역할별 기본 스킨");
    let skin_names: Vec<String> = state.workspace.theme.skins.keys().cloned().collect();
    egui::Grid::new("default_skins_grid")
        .num_columns(2)
        .show(ui, |ui| {
            for role in SkinRole::ALL {
                ui.label(role.label());
                let slot = state.workspace.theme.default_skins.slot_mut(role);
                egui::ComboBox::from_id_salt(("def_skin", role))
                    .selected_text(slot.clone().unwrap_or_else(|| String::from("없음 (색만)")))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(slot, None, "없음 (색만)");
                        for n in &skin_names {
                            ui.selectable_value(slot, Some(n.clone()), n);
                        }
                    });
                ui.end_row();
            }
        });

    ui.separator();
    ui.strong("스킨 목록 및 편집");
    ui.horizontal_wrapped(|ui| {
        for name in &skin_names {
            let on = state.skin_pick.as_deref() == Some(name.as_str());
            if ui.selectable_label(on, name).clicked() {
                state.skin_pick = Some(name.clone());
            }
        }
        if skin_names.is_empty() {
            ui.weak("아직 스킨이 없습니다 — 아래 내장 생성기로 만드세요.");
        }
    });

    if let Some(pick) = state.skin_pick.clone() {
        let images: Vec<String> = state.workspace.images.keys().cloned().collect();
        let mut delete = false;
        if let Some(skin) = state.workspace.theme.skins.get_mut(&pick) {
            ui.horizontal(|ui| {
                ui.strong(&pick);
                delete = ui.small_button("삭제").clicked();
            });
            for (lbl, slot) in [
                ("normal", &mut skin.normal),
                ("hover", &mut skin.hover),
                ("press", &mut skin.press),
                ("disabled", &mut skin.disabled),
                ("selected", &mut skin.selected),
                ("fill", &mut skin.fill),
                ("frame", &mut skin.frame),
            ] {
                skin_slot_ui(ui, &pick, lbl, slot, &images);
            }
            ui.checkbox(&mut skin.tint_fill, "막대 채움에 색 곱하기 (tint_fill)");
            ui.horizontal(|ui| {
                ui.label("채움 여백");
                let fi = &mut skin.fill_inset;
                for v in [&mut fi.0, &mut fi.1, &mut fi.2, &mut fi.3] {
                    ui.add(egui::DragValue::new(v).range(0..=32));
                }
            });
        }
        if delete {
            state.workspace.theme.skins.remove(&pick);
            state.skin_pick = None;
        }
    }

    if state.workspace.theme != before
        && let Some(screen) = state.current_screen().cloned()
    {
        state.history.push(Snapshot {
            screen,
            theme: before,
        });
        state.check_dirty = true;
    }

    ui.separator();
    // 내장 스킨 그림 생성기
    ui.strong("그림 만들기 — 내장 생성기");
    egui::Grid::new("skin_gen_grid")
        .num_columns(2)
        .show(ui, |ui| {
            ui.label("이름");
            ui.text_edit_singleline(&mut state.gen_name);
            ui.end_row();
            ui.label("역할");
            egui::ComboBox::from_id_salt("gen_role")
                .selected_text(state.gen_spec.role.label())
                .show_ui(ui, |ui| {
                    for r in SkinRole::ALL {
                        ui.selectable_value(&mut state.gen_spec.role, r, r.label());
                    }
                });
            ui.end_row();
            ui.label("모양");
            egui::ComboBox::from_id_salt("gen_shape")
                .selected_text(state.gen_spec.shape.label())
                .show_ui(ui, |ui| {
                    for sh in Shape::ALL {
                        ui.selectable_value(&mut state.gen_spec.shape, sh, sh.label());
                    }
                });
            ui.end_row();
            for (lbl, c) in [
                ("바탕색", &mut state.gen_spec.base),
                ("테두리색", &mut state.gen_spec.edge),
                ("강조색", &mut state.gen_spec.accent),
            ] {
                ui.label(lbl);
                let mut v = [c[0], c[1], c[2], 1.0];
                color_edit(ui, &mut v);
                *c = [v[0], v[1], v[2]];
                ui.end_row();
            }
            ui.label("광택");
            ui.checkbox(&mut state.gen_spec.gloss, "위쪽 반 광택");
            ui.end_row();
        });
    if ui.button("스킨 생성 및 적용").clicked() {
        let name = state.unique_skin_name(&state.gen_name);
        let rel = state.workspace.fresh_image_path(&name);
        let (img, skin) = generate_skin_image(&state.gen_spec, &rel);
        match state.workspace.save_image(&rel, &img) {
            Ok(()) => {
                let role = state.gen_spec.role;
                state.add_generated_skin(name, skin, role);
            }
            Err(e) => state.status = Some((true, format!("스킨 저장 실패: {e}"))),
        }
    }

    // 선택적 생성형 이미지 스킨 (NEXUS_IMAGEGEN_CMD)
    ui.separator();
    ui.strong("그림 만들기 — 생성형 이미지 (선택)");
    if let Some(cmd) = workspace::imagegen_command() {
        ui.horizontal(|ui| {
            ui.label("이름");
            ui.text_edit_singleline(&mut state.ai_name);
        });
        ui.horizontal(|ui| {
            ui.label("역할");
            egui::ComboBox::from_id_salt("ai_role_combo")
                .selected_text(state.ai_role.label())
                .show_ui(ui, |ui| {
                    for r in SkinRole::ALL {
                        ui.selectable_value(&mut state.ai_role, r, r.label());
                    }
                });
        });
        ui.add(
            egui::TextEdit::multiline(&mut state.ai_prompt)
                .desired_rows(2)
                .hint_text("예: 굵은 검은 테두리의 노란 코믹북 버튼"),
        );
        let running = state.ai_job.is_some();
        if running {
            let secs = state
                .ai_job
                .as_ref()
                .map_or(0, |j| j.started.elapsed().as_secs());
            ui.label(format!("생성 중… {secs}초"));
        }
        if ui
            .add_enabled(
                !running && !state.ai_prompt.trim().is_empty(),
                egui::Button::new("생성"),
            )
            .clicked()
        {
            let name = state.unique_skin_name(&state.ai_name);
            let rel = state.workspace.fresh_image_path(&name);
            let abs = state
                .workspace
                .root
                .clone()
                .unwrap_or_else(std::env::temp_dir)
                .join(&rel);
            match ImageGenJob::start(&cmd, state.ai_prompt.trim(), state.ai_role, &name, rel, abs) {
                Ok(job) => state.ai_job = Some(job),
                Err(e) => state.status = Some((true, e)),
            }
        }
    } else {
        ui.weak(
            "NEXUS_IMAGEGEN_CMD 환경 변수를 설정하면 외부 생성형 이미지 명령을 연결할 수 있습니다.",
        );
    }
}

fn skin_slot_ui(
    ui: &mut egui::Ui,
    skin_name: &str,
    slot_label: &str,
    slot: &mut Option<SkinImage>,
    images: &[String],
) {
    ui.horizontal(|ui| {
        let mut on = slot.is_some();
        if ui.checkbox(&mut on, slot_label).changed() {
            *slot = on.then(|| SkinImage {
                image: images.first().cloned().unwrap_or_default(),
                region: None,
                border: 6,
                edge: None,
            });
        }
        if let Some(img) = slot.as_mut() {
            egui::ComboBox::from_id_salt(("sk_img", skin_name, slot_label))
                .selected_text(img.image.rsplit('/').next().unwrap_or(&img.image))
                .width(120.0)
                .show_ui(ui, |ui| {
                    for p in images {
                        ui.selectable_value(&mut img.image, p.clone(), p);
                    }
                });
            ui.add(
                egui::DragValue::new(&mut img.border)
                    .range(0..=256)
                    .prefix("b:"),
            );
        }
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// 미리보기 · 눌러 보기 탭 (상태 프리셋 + 값 직접 조절 + 이벤트 기록)
// ─────────────────────────────────────────────────────────────────────────────

fn preview_test_tab(ui: &mut egui::Ui, state: &mut DesignerState) {
    ui.strong("상태 프리셋 (카탈로그 states)");
    let state_names: Vec<String> = state
        .workspace
        .catalog
        .states
        .iter()
        .map(|s| s.name.clone())
        .collect();
    ui.horizontal_wrapped(|ui| {
        for (idx, name) in state_names.iter().enumerate() {
            let active = state.active_state == Some(idx);
            if ui.selectable_label(active, name).clicked() {
                state.apply_state(idx);
            }
        }
    });

    ui.separator();
    ui.horizontal(|ui| {
        ui.strong("눌러 보기 이벤트 기록");
        if ui.small_button("지우기").clicked() {
            state.event_log.clear();
        }
    });
    if !state.play_mode {
        ui.weak(
            "상단 '▶ 눌러 보기' 를 켜면 캔버스 버튼을 실제로 눌러 이벤트를 시험할 수 있습니다.",
        );
    } else {
        ui.weak(format!(
            "열린 화면 스택: {}",
            state.preview_stack.join(" → ")
        ));
    }
    egui::ScrollArea::vertical()
        .id_salt("event_log_scroll")
        .max_height(120.0)
        .stick_to_bottom(true)
        .show(ui, |ui| {
            if state.event_log.is_empty() {
                ui.weak("(아직 발생한 이벤트가 없습니다)");
            }
            for rec in &state.event_log {
                ui.label(format!(
                    "#{} [{}/{}] {}",
                    rec.seq, rec.screen, rec.widget_id, rec.call
                ));
            }
        });

    ui.separator();
    ui.strong("값 직접 조절");
    let defs = state.workspace.catalog.values.clone();
    egui::Grid::new("preview_values_grid")
        .num_columns(2)
        .show(ui, |ui| {
            for def in &defs {
                ui.label(format!("{} ({})", def.label, def.name));
                let entry = state
                    .values
                    .values
                    .entry(def.name.clone())
                    .or_insert_with(|| def.sample.clone());
                let before = entry.clone();
                edit_typed_value(ui, entry, def.ty);
                if *entry != before {
                    state.active_state = None;
                }
                ui.end_row();
            }
        });
}

// ─────────────────────────────────────────────────────────────────────────────
// 하단 검사 창 (요구사항 7.3)
// ─────────────────────────────────────────────────────────────────────────────

fn bottom_validator_panel(ui: &mut egui::Ui, state: &mut DesignerState) {
    egui::Panel::bottom("designer_bottom")
        .resizable(true)
        .default_size(140.0)
        .min_size(90.0)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.strong("검사 창");
                let errs = state.report.error_count();
                let warns = state.report.warning_count();
                ui.selectable_value(
                    &mut state.check_filter,
                    CheckFilter::All,
                    format!("전체 ({})", state.report.issues.len()),
                );
                ui.selectable_value(
                    &mut state.check_filter,
                    CheckFilter::Errors,
                    format!("오류 ({errs})"),
                );
                ui.selectable_value(
                    &mut state.check_filter,
                    CheckFilter::Warnings,
                    format!("경고 ({warns})"),
                );
                if ui.small_button("다시 검사").clicked() {
                    state.check_dirty = true;
                }
            });
            ui.separator();
            let mut jump: Option<(String, Option<String>)> = None;
            egui::ScrollArea::vertical()
                .id_salt("check_issues_scroll")
                .show(ui, |ui| {
                    let mut shown = 0usize;
                    for issue in &state.report.issues {
                        match state.check_filter {
                            CheckFilter::Errors if issue.severity != Severity::Error => continue,
                            CheckFilter::Warnings if issue.severity != Severity::Warning => {
                                continue;
                            }
                            _ => {}
                        }
                        shown += 1;
                        let color = match issue.severity {
                            Severity::Error => egui::Color32::from_rgb(245, 100, 95),
                            Severity::Warning => egui::Color32::from_rgb(245, 200, 95),
                        };
                        let tag = match issue.kind {
                            IssueKind::OutOfBounds => "이탈",
                            IssueKind::Overlap => "겹침",
                            IssueKind::TextOverflow => "잘림",
                            IssueKind::UnusedPart => "미사용",
                            _ => {
                                if issue.severity == Severity::Error {
                                    "오류"
                                } else {
                                    "경고"
                                }
                            }
                        };
                        let loc = match &issue.widget_id {
                            Some(w) => format!("{}/{w}", issue.screen),
                            None => issue.screen.clone(),
                        };
                        let line = format!("[{tag}] {loc} — {}", issue.message);
                        if ui
                            .selectable_label(false, egui::RichText::new(line).color(color))
                            .clicked()
                        {
                            jump = Some((issue.screen.clone(), issue.widget_id.clone()));
                        }
                    }
                    if shown == 0 {
                        ui.colored_label(
                            egui::Color32::from_rgb(140, 220, 155),
                            "문제가 없습니다 (바인딩·해상도 5종 검사 통과)",
                        );
                    }
                });
            if let Some((screen, widget_id)) = jump {
                if let Some(part) = screen.strip_prefix("parts/") {
                    if state.workspace.parts.contains_key(part) {
                        state.open_target(part, true);
                    }
                } else if state.workspace.screens.contains_key(&screen) {
                    state.open_target(&screen, false);
                }
                if widget_id.is_some() {
                    state.select_single(widget_id);
                }
            }
        });
}

// ─────────────────────────────────────────────────────────────────────────────
// 중앙 캔버스 패널 — 뷰포트 계산, 눈금·손잡이, 드래그/리사이즈, 눌러 보기 입력
// ─────────────────────────────────────────────────────────────────────────────

fn central_canvas_panel(
    ui: &mut egui::Ui,
    state: &mut DesignerState,
    edit_laid: &[LaidWidget],
) -> UiInput {
    let mut ui_input = UiInput::default();
    egui::CentralPanel::no_frame().show(ui, |ui| {
        let panel_rect = ui.max_rect();
        let ppp = ui.ctx().pixels_per_point();
        let avail_px = (
            (panel_rect.width() * ppp).max(1.0),
            (panel_rect.height() * ppp).max(1.0),
        );
        let pad_px = 16.0 * ppp;
        let inner_px = (
            (avail_px.0 - pad_px * 2.0).max(64.0),
            (avail_px.1 - pad_px * 2.0).max(64.0),
        );
        let virtual_size = state.preset.size(inner_px);
        let fit_scale = (inner_px.0 / virtual_size.0)
            .min(inner_px.1 / virtual_size.1)
            .max(0.05);
        let fitted_w_px = (virtual_size.0 * fit_scale).round().max(1.0);
        let fitted_h_px = (virtual_size.1 * fit_scale).round().max(1.0);
        let vx = (panel_rect.min.x * ppp + (avail_px.0 - fitted_w_px) * 0.5)
            .round()
            .max(0.0);
        let vy = (panel_rect.min.y * ppp + (avail_px.1 - fitted_h_px) * 0.5)
            .round()
            .max(0.0);

        let fitted_logical = egui::Rect::from_min_size(
            egui::pos2(vx / ppp, vy / ppp),
            egui::vec2(fitted_w_px / ppp, fitted_h_px / ppp),
        );
        state.canvas = CanvasLayout {
            viewport_px: [vx as u32, vy as u32, fitted_w_px as u32, fitted_h_px as u32],
            virtual_size,
            fit_scale,
        };

        let response = ui.allocate_rect(panel_rect, egui::Sense::click_and_drag());
        let painter = ui.painter_at(panel_rect);

        // 캔버스 테두리 + 해상도 라벨
        painter.rect_stroke(
            fitted_logical.expand(1.0),
            0.0,
            egui::Stroke::new(1.5, egui::Color32::from_rgb(90, 105, 130)),
            egui::StrokeKind::Outside,
        );
        let tag = format!(
            "{} · {:.0}×{:.0} ({:.0}%)",
            state.current_id,
            virtual_size.0,
            virtual_size.1,
            fit_scale * 100.0
        );
        painter.text(
            fitted_logical.left_top() + egui::vec2(4.0, -14.0),
            egui::Align2::LEFT_TOP,
            tag,
            egui::FontId::proportional(11.0),
            egui::Color32::from_gray(175),
        );

        // 눈금(격자) 표시
        let logical_per_virtual = fitted_logical.width() / virtual_size.0;
        if state.show_grid && !state.play_mode {
            let step = (state.snap_grid.max(8) as f32 * state.workspace.theme.scale.max(1) as f32)
                * logical_per_virtual;
            if step >= 6.0 {
                let grid_col = egui::Color32::from_rgba_unmultiplied(255, 255, 255, 22);
                let mut x = fitted_logical.min.x + step;
                while x < fitted_logical.max.x {
                    painter.line_segment(
                        [
                            egui::pos2(x, fitted_logical.min.y),
                            egui::pos2(x, fitted_logical.max.y),
                        ],
                        egui::Stroke::new(1.0, grid_col),
                    );
                    x += step;
                }
                let mut y = fitted_logical.min.y + step;
                while y < fitted_logical.max.y {
                    painter.line_segment(
                        [
                            egui::pos2(fitted_logical.min.x, y),
                            egui::pos2(fitted_logical.max.x, y),
                        ],
                        egui::Stroke::new(1.0, grid_col),
                    );
                    y += step;
                }
            }
        }

        // 선택된 위젯의 크기 조절 손잡이 그리기 (편집 모드)
        let to_logical = |v: Vec2| -> egui::Pos2 {
            egui::pos2(
                fitted_logical.min.x + v.x * logical_per_virtual,
                fitted_logical.min.y + v.y * logical_per_virtual,
            )
        };
        let to_virtual = |p: egui::Pos2| -> Vec2 {
            Vec2::new(
                (p.x - fitted_logical.min.x) / logical_per_virtual,
                (p.y - fitted_logical.min.y) / logical_per_virtual,
            )
        };

        if !state.play_mode {
            for sel_id in &state.selected {
                if let Some(l) = edit_laid
                    .iter()
                    .find(|w| !w.is_part_child && w.widget_id == *sel_id)
                {
                    let min = to_logical(Vec2::new(l.rect.x, l.rect.y));
                    let max = to_logical(Vec2::new(l.rect.x + l.rect.w, l.rect.y + l.rect.h));
                    let r = egui::Rect::from_min_max(min, max);
                    painter.rect_stroke(
                        r,
                        0.0,
                        egui::Stroke::new(1.5, egui::Color32::from_rgb(255, 210, 60)),
                        egui::StrokeKind::Outside,
                    );
                    if state.primary_selected.as_deref() == Some(sel_id.as_str()) {
                        let handle = egui::Rect::from_center_size(max, egui::vec2(10.0, 10.0));
                        painter.rect_filled(handle, 1.0, egui::Color32::from_rgb(255, 210, 60));
                    }
                }
            }
        }

        // 포인터 입력 처리
        let pointer = ui.input(|i| {
            (
                i.pointer.hover_pos().or_else(|| i.pointer.interact_pos()),
                i.pointer.primary_down(),
                i.pointer.primary_pressed(),
                i.pointer.primary_released(),
                i.smooth_scroll_delta.y,
                i.modifiers.command,
            )
        });
        let (pos_opt, down, pressed, released, wheel, ctrl) = pointer;

        if state.play_mode {
            if let Some(p) = pos_opt
                && fitted_logical.contains(p)
            {
                ui_input.cursor = Some(to_virtual(p));
                ui_input.left_down = down;
                ui_input.left_pressed = pressed && response.hovered();
                ui_input.left_released = released;
                ui_input.wheel = wheel / 20.0;
            }
            return;
        }

        // 편집 모드: 선택 · 끌어 옮기기 · 크기 조절 손잡이 (끌기 한 번 = 되돌리기 한 단계)
        if let Some(p) = pos_opt {
            let vpos = to_virtual(p);
            if pressed && response.hovered() && fitted_logical.contains(p) {
                // 1) 주 선택 위젯의 오른쪽 아래 손잡이 확인
                let mut started_resize = false;
                if let Some(pid) = state.primary_selected.clone()
                    && !state.locked_widgets.contains(&pid)
                    && let Some(l) = edit_laid
                        .iter()
                        .find(|w| !w.is_part_child && w.widget_id == pid)
                {
                    let br = to_logical(Vec2::new(l.rect.x + l.rect.w, l.rect.y + l.rect.h));
                    let handle = egui::Rect::from_center_size(br, egui::vec2(14.0, 14.0));
                    if handle.contains(p) {
                        state.push_undo();
                        let s = state.workspace.theme.scale.max(1) as f32;
                        let start_pos = state
                            .current_screen()
                            .and_then(|sc| tree_ops::find(&sc.widgets, &pid))
                            .map_or((0, 0), |w| w.pos);
                        state.drag = Some(CanvasDrag {
                            id: pid,
                            resize: true,
                            from_virtual: vpos,
                            start_pos,
                            start_size: (
                                (l.rect.w / s).round().max(1.0) as u32,
                                (l.rect.h / s).round().max(1.0) as u32,
                            ),
                        });
                        started_resize = true;
                    }
                }
                if !started_resize {
                    // 2) 위젯 히트 테스트 (앞쪽부터, 잠긴 것 제외)
                    let picked = edit_laid
                        .iter()
                        .rev()
                        .find(|l| {
                            !l.is_part_child
                                && !state.locked_widgets.contains(&l.widget_id)
                                && l.rect.contains(vpos)
                        })
                        .map(|l| l.widget_id.clone());
                    if let Some(wid) = picked {
                        if ctrl {
                            state.toggle_select(wid);
                        } else {
                            state.select_single(Some(wid.clone()));
                            state.push_undo();
                            if let Some(w) = state
                                .current_screen()
                                .and_then(|sc| tree_ops::find(&sc.widgets, &wid))
                            {
                                state.drag = Some(CanvasDrag {
                                    id: wid,
                                    resize: false,
                                    from_virtual: vpos,
                                    start_pos: w.pos,
                                    start_size: w.size.unwrap_or((80, 24)),
                                });
                            }
                        }
                    } else if !ctrl {
                        state.select_single(None);
                    }
                }
            }

            if down && let Some(drag) = state.drag.clone() {
                let s = state.workspace.theme.scale.max(1) as f32;
                let delta = (vpos - drag.from_virtual) / s;
                let snap = state.snap_grid as f32;
                let snap_i = |v: f32| -> i32 {
                    if snap > 0.5 {
                        ((v / snap).round() * snap) as i32
                    } else {
                        v.round() as i32
                    }
                };
                if let Some(screen) = state.current_screen_mut()
                    && let Some(w) = tree_ops::find_mut(&mut screen.widgets, &drag.id)
                {
                    if drag.resize {
                        let nw = snap_i(drag.start_size.0 as f32 + delta.x).max(4) as u32;
                        let nh = snap_i(drag.start_size.1 as f32 + delta.y).max(4) as u32;
                        w.size = Some((nw, nh));
                    } else {
                        w.pos = (
                            snap_i(drag.start_pos.0 as f32 + delta.x),
                            snap_i(drag.start_pos.1 as f32 + delta.y),
                        );
                    }
                    state.check_dirty = true;
                }
            }
        }

        if released && state.drag.is_some() {
            state.drag = None;
            state.check_dirty = true;
        }
    });
    ui_input
}

fn color_edit(ui: &mut egui::Ui, v: &mut [f32; 4]) {
    let to_u8 = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    let mut bytes = [to_u8(v[0]), to_u8(v[1]), to_u8(v[2]), to_u8(v[3])];
    if ui
        .color_edit_button_srgba_unmultiplied(&mut bytes)
        .changed()
    {
        *v = bytes.map(|b| f32::from(b) / 255.0);
    }
}
