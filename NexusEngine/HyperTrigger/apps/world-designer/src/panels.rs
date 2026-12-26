//! 월드맵 디자이너 egui 패널 — 메뉴·툴바, 왼쪽(맵·배치물 목록), 오른쪽(속성·환경), 아래(모델 서랍·검사 결과), 중앙 3D 뷰 오버레이.

use std::collections::BTreeSet;

use nexus_core::Vec2;
use nexus_render_wgpu::egui;
use nexus_world::{
    BlockSpec, ExtraFields, LightSpec, Look, MapKind, PropSpec, Severity, SpawnSpec, map_id_ok,
};

use crate::app::{BottomTab, CheckFilter, DesignerState, RightTab};
use crate::file_dialog::DialogKind;
use crate::models::ModelLibrary;
use crate::ops::{self, AlignOp, EntityKind};
use crate::scene::{GizmoMode, SceneLabel};

/// 중앙 뷰포트 영역 (물리 픽셀 `[x, y, w, h]`) 과 이번 프레임에 모델 서랍에서 보인 모델 목록.
#[derive(Debug, Default)]
pub struct PanelOutput {
    pub viewport_px: [u32; 4],
    pub visible_drawer_models: Vec<String>,
    pub dropped_model: Option<(String, Vec2)>,
}

/// 전체 UI 를 그린다.
pub fn show_all(
    ui: &mut egui::Ui,
    state: &mut DesignerState,
    models: &ModelLibrary,
    labels: &[SceneLabel],
) -> PanelOutput {
    let ctx = ui.ctx().clone();
    handle_shortcuts(&ctx, state);
    menu_and_toolbar(ui, state);

    let mut out = PanelOutput::default();
    if state.show_bottom {
        bottom_panel(ui, state, models, &mut out.visible_drawer_models);
    }
    if state.show_left {
        left_panel(ui, state);
    }
    if state.show_right {
        right_panel(ui, state, models);
    }
    central_viewport_panel(ui, state, labels, &mut out);

    // 모달 창들 (방 만들기 · 새 맵 · 맵 이름 바꾸기 · 맵 삭제 확인)
    room_builder_modal(&ctx, state);
    new_map_modal(&ctx, state);
    rename_map_modal(&ctx, state);
    delete_map_modal(&ctx, state);

    out
}

fn handle_shortcuts(ctx: &egui::Context, state: &mut DesignerState) {
    if ctx.egui_wants_keyboard_input() || state.dialog.is_some() {
        return;
    }
    use egui::{Key, KeyboardShortcut, Modifiers};
    ctx.input_mut(|i| {
        if i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::S)) {
            state.pending.save = true;
        }
        if i.consume_shortcut(&KeyboardShortcut::new(
            Modifiers::COMMAND | Modifiers::SHIFT,
            Key::Z,
        )) || i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::Y))
        {
            state.redo();
        } else if i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::Z)) {
            state.undo();
        }
        if i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::D)) {
            state.duplicate_selected();
        }
        if i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::C)) {
            state.copy_selected();
        }
        if i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::V)) {
            state.paste_clipboard();
        }
        if !state.rmb_flying {
            if i.key_pressed(Key::Delete) {
                state.delete_selected();
            }
            if i.key_pressed(Key::F) {
                state.pending.focus_selected = true;
            }
            if i.key_pressed(Key::Tab) {
                state.camera.toggle_top_down();
            }
            if i.key_pressed(Key::G) {
                state.gizmo_mode = GizmoMode::Move;
            }
            if i.key_pressed(Key::R) {
                state.gizmo_mode = GizmoMode::Rotate;
            }
            if i.key_pressed(Key::B) {
                state.gizmo_mode = GizmoMode::FaceResize;
            }
        }
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// 상단 메뉴 + 빠른 도구 모음
// ─────────────────────────────────────────────────────────────────────────────

fn menu_and_toolbar(ui: &mut egui::Ui, state: &mut DesignerState) {
    egui::Panel::top("wd_top").show(ui, |ui| {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("파일", |ui| {
                if ui.button("월드(프로젝트) 폴더 열기…").clicked() {
                    state.pending.open_dialog = Some(DialogKind::WorldsFolder);
                }
                if ui.button("월드 카탈로그 JSON 열기…").clicked() {
                    state.pending.open_dialog = Some(DialogKind::CatalogJson);
                }
                ui.separator();
                let save_txt = if state.is_dirty() {
                    "저장 *   Ctrl+S"
                } else {
                    "저장   Ctrl+S"
                };
                if ui.button(save_txt).clicked() {
                    state.pending.save = true;
                }
                if ui.button("새 맵 만들기…").clicked() {
                    state.new_map_modal = true;
                    state.new_map_id.clear();
                    state.new_map_name = String::from("새 구역");
                }
                ui.separator();
                if ui.button("끝내기").clicked() {
                    state.pending.quit = true;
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
                        !state.selected.is_empty(),
                        egui::Button::new("복제   Ctrl+D"),
                    )
                    .clicked()
                {
                    state.duplicate_selected();
                }
                if ui
                    .add_enabled(
                        !state.selected.is_empty(),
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
                        !state.selected.is_empty(),
                        egui::Button::new("삭제   Delete"),
                    )
                    .clicked()
                {
                    state.delete_selected();
                }
                ui.separator();
                if ui.button("방 만들기 (상자 6면)…").clicked() {
                    state.room_modal = true;
                }
                ui.menu_button("정렬", |ui| {
                    for (label, op) in [
                        ("X 최소 맞춤", AlignOp::MinX),
                        ("X 중앙 맞춤", AlignOp::CenterX),
                        ("X 최대 맞춤", AlignOp::MaxX),
                        ("Y 최소 맞춤", AlignOp::MinY),
                        ("Y 중앙 맞춤", AlignOp::CenterY),
                        ("Y 최대 맞춤", AlignOp::MaxY),
                        ("바닥에 붙이기", AlignOp::GroundZ),
                    ] {
                        if ui.button(label).clicked() {
                            state.align_selected(op);
                        }
                    }
                });
            });

            ui.menu_button("보기", |ui| {
                if ui
                    .checkbox(&mut state.camera.top_down, "위에서 보기 (정사영)   Tab")
                    .changed()
                {
                    // checkbox 가 이미 토글했으므로 카메라 위치만 자연스럽게 보정
                    state.camera.top_down = !state.camera.top_down;
                    state.camera.toggle_top_down();
                }
                ui.checkbox(&mut state.overlays.grid, "기준 격자");
                ui.checkbox(&mut state.overlays.human_scale, "1.8m 기준 사람 모형");
                ui.checkbox(&mut state.overlays.comic_style, "코믹 잉크 화풍");
                ui.separator();
                ui.label("오버레이 표시:");
                ui.checkbox(&mut state.overlays.spawns, "스폰");
                ui.checkbox(&mut state.overlays.lights, "광원");
                ui.checkbox(&mut state.overlays.interactables, "상호작용");
                ui.checkbox(&mut state.overlays.exits, "출구");
                ui.checkbox(&mut state.overlays.encounters, "적 무리");
                ui.checkbox(&mut state.overlays.regions, "지역");
                ui.separator();
                ui.label("패널:");
                ui.checkbox(&mut state.show_left, "왼쪽 패널 (맵·목록)");
                ui.checkbox(&mut state.show_right, "오른쪽 패널 (속성·환경)");
                ui.checkbox(&mut state.show_bottom, "아래 패널 (모델 서랍·검사)");
            });

            ui.menu_button("실행", |ui| {
                ui.add_enabled(false, egui::Button::new("걸어 보기   F5 (2단계 예정)"))
                    .on_disabled_hover_text("2단계에서 1인칭 걸어 보기가 추가됩니다");
                ui.add_enabled(false, egui::Button::new("게임에서 열기"))
                    .on_disabled_hover_text("엔진이 worlds/ 맵 파일을 읽게 되면 켜집니다");
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let err_n = state
                    .issues
                    .iter()
                    .filter(|i| i.severity == Severity::Error)
                    .count();
                let warn_n = state
                    .issues
                    .iter()
                    .filter(|i| i.severity == Severity::Warning)
                    .count();
                let perf_n = state
                    .issues
                    .iter()
                    .filter(|i| i.severity == Severity::Perf)
                    .count();
                if ui
                    .button(format!("오류 {err_n} · 경고 {warn_n} · 성능 {perf_n}"))
                    .clicked()
                {
                    state.show_bottom = true;
                    state.bottom_tab = BottomTab::Checks;
                }
                if state.is_dirty() {
                    ui.colored_label(egui::Color32::from_rgb(255, 200, 90), "● 저장 안 됨");
                }
            });
        });

        ui.separator();

        // 빠른 도구 모음
        ui.horizontal_wrapped(|ui| {
            // 기즈모 모드
            for mode in [
                GizmoMode::Move,
                GizmoMode::Rotate,
                GizmoMode::Scale,
                GizmoMode::FaceResize,
            ] {
                if ui
                    .selectable_label(state.gizmo_mode == mode, mode.label())
                    .clicked()
                {
                    state.gizmo_mode = mode;
                }
            }

            ui.separator();

            // 격자 스냅
            ui.label("격자:");
            for (lbl, val) in [
                ("끔", 0.0),
                ("0.25", 0.25),
                ("0.5", 0.5),
                ("1m", 1.0),
                ("2m", 2.0),
            ] {
                if ui
                    .selectable_label((state.snap_grid - val).abs() < 1e-4, lbl)
                    .clicked()
                {
                    state.snap_grid = val;
                }
            }

            ui.separator();

            // 각도 스냅
            ui.label("각도:");
            for (lbl, val) in [("끔", 0.0), ("15°", 15.0), ("45°", 45.0), ("90°", 90.0)] {
                if ui
                    .selectable_label((state.snap_angle - val).abs() < 1e-4, lbl)
                    .clicked()
                {
                    state.snap_angle = val;
                }
            }

            ui.separator();

            // 빠른 추가
            if ui.button("+ 블록").clicked() {
                state.add_block_in_front();
            }
            if ui.button("+ 광원").clicked() {
                state.add_light_in_front();
            }
            if ui.button("+ 스폰").clicked() {
                state.add_spawn_in_front();
            }
            if ui.button("+ 방 만들기").clicked() {
                state.room_modal = true;
            }

            ui.separator();

            let view_lbl = if state.camera.top_down {
                "시점: 위에서 보기"
            } else {
                "시점: 자유 3D"
            };
            if ui.button(view_lbl).clicked() {
                state.camera.toggle_top_down();
            }
            if ui.button("바닥 맞춤").clicked() {
                state.align_selected(AlignOp::GroundZ);
            }
            ui.add_enabled(false, egui::Button::new("게임에서 열기"))
                .on_disabled_hover_text("엔진이 맵 파일을 읽게 되면 켜집니다");
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// 왼쪽 패널: 맵 목록 + 배치물 목록
// ─────────────────────────────────────────────────────────────────────────────

fn left_panel(ui: &mut egui::Ui, state: &mut DesignerState) {
    egui::Panel::left("wd_left")
        .resizable(true)
        .default_size(260.0)
        .min_size(200.0)
        .show(ui, |ui| {
            // ── 맵 목록 ──
            ui.horizontal(|ui| {
                ui.strong("맵 목록");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("+ 새 맵").clicked() {
                        state.new_map_modal = true;
                        state.new_map_id.clear();
                        state.new_map_name = String::from("새 구역");
                    }
                });
            });
            let map_ids: Vec<(String, String, MapKind)> = state
                .workspace
                .maps
                .iter()
                .map(|(id, m)| (id.clone(), m.name.clone(), m.kind))
                .collect();
            let mut switch_to: Option<String> = None;
            egui::ScrollArea::vertical()
                .id_salt("wd_map_list")
                .max_height(130.0)
                .show(ui, |ui| {
                    for (id, name, kind) in &map_ids {
                        let active = state.current_map_id == *id;
                        ui.horizontal(|ui| {
                            let start_mark = if state.workspace.manifest.start_map == *id {
                                "★ "
                            } else {
                                ""
                            };
                            if ui
                                .selectable_label(
                                    active,
                                    format!("{start_mark}{id} ({name} · {})", kind.label()),
                                )
                                .clicked()
                                && !active
                            {
                                switch_to = Some(id.clone());
                            }
                        });
                    }
                });
            if let Some(target) = switch_to {
                state.switch_map(&target);
            }

            ui.horizontal(|ui| {
                if ui.small_button("이름 바꾸기").clicked() {
                    state.rename_map_modal = true;
                    state.rename_map_input = state.current_map_id.clone();
                }
                if ui
                    .add_enabled(
                        state.workspace.maps.len() > 1,
                        egui::Button::new("삭제(휴지통)").small(),
                    )
                    .clicked()
                {
                    state.delete_map_modal = true;
                }
                if state.workspace.manifest.start_map != state.current_map_id
                    && ui.small_button("시작 맵으로").clicked()
                {
                    state.workspace.manifest.start_map = state.current_map_id.clone();
                    state.status = Some((
                        false,
                        format!("시작 맵을 '{}' 로 지정했습니다", state.current_map_id),
                    ));
                }
            });

            ui.separator();

            // ── 배치물 목록 (찾기 · 종류별 거르기 · 잠금/숨김 · 묶음) ──
            ui.strong("배치물 목록");
            ui.horizontal(|ui| {
                ui.label("찾기:");
                ui.add(
                    egui::TextEdit::singleline(&mut state.entity_search)
                        .hint_text("id · 모델 · 이름")
                        .desired_width(ui.available_width()),
                );
            });
            ui.horizontal_wrapped(|ui| {
                if ui
                    .selectable_label(state.entity_filter.is_none(), "전체")
                    .clicked()
                {
                    state.entity_filter = None;
                }
                for kind in EntityKind::ALL {
                    if ui
                        .selectable_label(state.entity_filter == Some(kind), kind.label())
                        .clicked()
                    {
                        state.entity_filter = Some(kind);
                    }
                }
            });

            // 선택 항목 묶음 만들기
            if !state.selected.is_empty() {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut state.new_group_name)
                            .hint_text("묶음 이름")
                            .desired_width(110.0),
                    );
                    if ui.small_button("묶기").clicked() {
                        let gname = state.new_group_name.trim().to_owned();
                        if !gname.is_empty() {
                            state.group_selected(gname);
                            state.new_group_name.clear();
                        }
                    }
                    if ui.small_button("풀기").clicked() {
                        state.ungroup_selected();
                    }
                });
            }

            ui.separator();

            let summaries = state
                .current_map()
                .map(|m| ops::list_entities(m, state.current_editor()))
                .unwrap_or_default();
            let q = state.entity_search.trim().to_ascii_lowercase();

            let mut toggle_hide: Option<String> = None;
            let mut toggle_lock: Option<String> = None;
            let mut pick_click: Option<(String, bool)> = None;
            let mut double_click: Option<String> = None;

            egui::ScrollArea::vertical()
                .id_salt("wd_entity_list")
                .show(ui, |ui| {
                    for item in &summaries {
                        if let Some(fk) = state.entity_filter
                            && item.kind != fk
                        {
                            continue;
                        }
                        if !q.is_empty()
                            && !item.id.to_ascii_lowercase().contains(&q)
                            && !item.detail.to_ascii_lowercase().contains(&q)
                            && !item
                                .group
                                .as_deref()
                                .unwrap_or("")
                                .to_ascii_lowercase()
                                .contains(&q)
                        {
                            continue;
                        }
                        let is_sel = state.selected.contains(&item.id);
                        ui.horizontal(|ui| {
                            let eye = if item.hidden { "숨" } else { "눈" };
                            if ui
                                .small_button(eye)
                                .on_hover_text("숨기기/보이기")
                                .clicked()
                            {
                                toggle_hide = Some(item.id.clone());
                            }
                            let lck = if item.locked { "잠" } else { "열" };
                            if ui.small_button(lck).on_hover_text("잠금/해제").clicked() {
                                toggle_lock = Some(item.id.clone());
                            }
                            let grp = item
                                .group
                                .as_deref()
                                .map(|g| format!("[{g}] "))
                                .unwrap_or_default();
                            let resp = ui.selectable_label(
                                is_sel,
                                format!(
                                    "{grp}[{}] {} — {}",
                                    item.kind.label(),
                                    item.id,
                                    item.detail
                                ),
                            );
                            if resp.clicked() {
                                let multi = ui.input(|i| i.modifiers.command || i.modifiers.shift);
                                pick_click = Some((item.id.clone(), multi));
                            }
                            if resp.double_clicked() {
                                double_click = Some(item.id.clone());
                            }
                        });
                    }
                });

            if let Some(id) = toggle_hide {
                state.toggle_hidden(&id);
            }
            if let Some(id) = toggle_lock {
                state.toggle_locked(&id);
            }
            if let Some((id, multi)) = pick_click {
                if multi {
                    state.toggle_select(id);
                } else {
                    state.select_single(Some(id));
                }
            }
            if let Some(id) = double_click {
                state.select_single(Some(id));
                state.pending.focus_selected = true;
            }
        });
}

// ─────────────────────────────────────────────────────────────────────────────
// 오른쪽 패널: 선택 속성 / 맵·환경
// ─────────────────────────────────────────────────────────────────────────────

fn right_panel(ui: &mut egui::Ui, state: &mut DesignerState, models: &ModelLibrary) {
    egui::Panel::right("wd_right")
        .resizable(true)
        .default_size(300.0)
        .min_size(240.0)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut state.right_tab, RightTab::Inspector, "속성");
                ui.selectable_value(&mut state.right_tab, RightTab::Environment, "맵 · 환경");
            });
            ui.separator();

            egui::ScrollArea::vertical().show(ui, |ui| match state.right_tab {
                RightTab::Inspector => inspector_ui(ui, state, models),
                RightTab::Environment => environment_ui(ui, state),
            });
        });
}

fn inspector_ui(ui: &mut egui::Ui, state: &mut DesignerState, models: &ModelLibrary) {
    let Some(sel_id) = state.primary_selected.clone() else {
        ui.weak("선택한 배치물이 없습니다.");
        ui.separator();
        ui.small("• 3D 뷰에서 클릭해 선택 (Ctrl+클릭 다중 선택)\n• 오른쪽 버튼 끌기 + WASD·QE 로 자유 시점 이동\n• F 키로 선택한 대상으로 이동\n• 아래 모델 서랍에서 소품을 끌어다 놓거나 클릭해 배치");
        return;
    };

    if state.selected.len() > 1 {
        ui.label(format!(
            "{}개 선택됨 (주 선택: {sel_id})",
            state.selected.len()
        ));
        ui.separator();
    }

    let Some(map) = state.current_map().cloned() else {
        return;
    };
    let mut edited = map;
    let mut changed = false;

    if let Some(b) = edited.blocks.iter_mut().find(|v| v.id == sel_id) {
        ui.strong("블록 (Block)");
        changed |= edit_vec3(ui, "중심 (m)", &mut b.center, 0.1);
        changed |= edit_vec3_positive(ui, "크기 (m)", &mut b.size, 0.1);
        changed |= edit_color_srgb(ui, "색상", &mut b.color);
    } else if let Some(p) = edited.props.iter_mut().find(|v| v.id == sel_id) {
        ui.strong("소품 (Prop)");
        ui.horizontal(|ui| {
            ui.label("모델:");
            let missing = !models.available_names.contains(&p.model);
            if missing {
                ui.colored_label(egui::Color32::from_rgb(245, 95, 95), &p.model);
            } else {
                ui.monospace(&p.model);
            }
        });
        changed |= edit_vec3(ui, "발밑 (m)", &mut p.pos, 0.1);
        ui.horizontal(|ui| {
            ui.label("방향 (도):");
            changed |= ui
                .add(egui::DragValue::new(&mut p.yaw_deg).speed(1.0).suffix("°"))
                .changed();
        });
        ui.horizontal(|ui| {
            ui.label("키 (0=원래):");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut p.height)
                        .speed(0.05)
                        .range(0.0..=30.0)
                        .suffix("m"),
                )
                .changed();
        });
        changed |= ui.checkbox(&mut p.solid, "막힘 (충돌·엄폐)").changed();
    } else if let Some(l) = edited.lights.iter_mut().find(|v| v.id == sel_id) {
        ui.strong("점광원 (Light)");
        changed |= edit_vec3(ui, "위치 (m)", &mut l.pos, 0.1);
        changed |= edit_color_srgb(ui, "색상", &mut l.color);
        ui.horizontal(|ui| {
            ui.label("반경 (m):");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut l.radius)
                        .speed(0.2)
                        .range(0.5..=200.0),
                )
                .changed();
        });
        ui.horizontal(|ui| {
            ui.label("세기:");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut l.intensity)
                        .speed(0.05)
                        .range(0.0..=10.0),
                )
                .changed();
        });
    } else if let Some(s) = edited.spawns.iter_mut().find(|v| v.id == sel_id) {
        ui.strong("스폰 (Spawn)");
        changed |= edit_vec3(ui, "위치 (m)", &mut s.pos, 0.1);
        ui.horizontal(|ui| {
            ui.label("방향 (도):");
            changed |= ui
                .add(egui::DragValue::new(&mut s.yaw_deg).speed(1.0).suffix("°"))
                .changed();
        });
    } else if let Some(it) = edited.interactables.iter_mut().find(|v| v.id == sel_id) {
        ui.strong("상호작용 (Interactable)");
        ui.horizontal(|ui| {
            ui.label("표시 문구:");
            changed |= ui.text_edit_singleline(&mut it.label).changed();
        });
        ui.horizontal(|ui| {
            ui.label("이벤트:");
            let known = state.workspace.catalog.find_event(&it.event).is_some();
            if !known {
                ui.colored_label(egui::Color32::from_rgb(245, 95, 95), "카탈로그 없음");
            }
            changed |= ui.text_edit_singleline(&mut it.event).changed();
        });
        changed |= edit_vec3(ui, "위치 (m)", &mut it.pos, 0.1);
        ui.horizontal(|ui| {
            ui.label("반경 (m):");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut it.radius)
                        .speed(0.1)
                        .range(0.5..=20.0),
                )
                .changed();
        });
    } else if let Some(ex) = edited.exits.iter_mut().find(|v| v.id == sel_id) {
        ui.strong("출구 (Exit)");
        changed |= edit_vec3(ui, "위치 (m)", &mut ex.pos, 0.1);
        changed |= edit_vec3_positive(ui, "크기 (m)", &mut ex.size, 0.1);
        ui.horizontal(|ui| {
            ui.label("대상 맵:");
            changed |= ui.text_edit_singleline(&mut ex.map).changed();
        });
        ui.horizontal(|ui| {
            ui.label("대상 스폰:");
            changed |= ui.text_edit_singleline(&mut ex.spawn).changed();
        });
    } else if let Some(enc) = edited.encounters.iter_mut().find(|v| v.id == sel_id) {
        ui.strong("적 무리 (Encounter)");
        changed |= edit_vec3(ui, "중심 (m)", &mut enc.pos, 0.2);
        ui.horizontal(|ui| {
            ui.label("반경 (m):");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut enc.radius)
                        .speed(0.2)
                        .range(1.0..=100.0),
                )
                .changed();
        });
        ui.horizontal(|ui| {
            ui.label("재등장 (초):");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut enc.respawn_seconds)
                        .speed(1.0)
                        .range(0.0..=3600.0),
                )
                .changed();
        });
    } else if let Some(r) = edited.regions.iter_mut().find(|v| v.id == sel_id) {
        ui.strong("지역 (Region)");
        ui.horizontal(|ui| {
            ui.label("이름:");
            changed |= ui.text_edit_singleline(&mut r.name).changed();
        });
        changed |= edit_vec3(ui, "중심 (m)", &mut r.center, 0.5);
        changed |= edit_vec3_positive(ui, "크기 (m)", &mut r.size, 0.5);
    }

    if changed {
        state.push_undo();
        if let Some(m) = state.current_map_mut() {
            *m = edited;
        }
        state.checks_dirty = true;
    }

    ui.separator();
    ui.horizontal(|ui| {
        if ui.button("카메라 맞춤 (F)").clicked() {
            state.pending.focus_selected = true;
        }
        if ui.button("복제").clicked() {
            state.duplicate_selected();
        }
        if ui.button("삭제").clicked() {
            state.delete_selected();
        }
    });
}

fn environment_ui(ui: &mut egui::Ui, state: &mut DesignerState) {
    let Some(mut map) = state.current_map().cloned() else {
        return;
    };
    let mut changed = false;

    ui.strong("맵 기본 정보");
    ui.horizontal(|ui| {
        ui.label("맵 이름:");
        changed |= ui.text_edit_singleline(&mut map.name).changed();
    });
    ui.horizontal(|ui| {
        ui.label("종류:");
        for kind in [MapKind::Lobby, MapKind::Zone, MapKind::Arena] {
            if ui
                .selectable_label(map.kind == kind, kind.label())
                .clicked()
                && map.kind != kind
            {
                map.kind = kind;
                changed = true;
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label("크기 (m):");
        changed |= ui
            .add(
                egui::DragValue::new(&mut map.size[0])
                    .speed(2.0)
                    .range(10.0..=2000.0)
                    .prefix("X "),
            )
            .changed();
        changed |= ui
            .add(
                egui::DragValue::new(&mut map.size[1])
                    .speed(2.0)
                    .range(10.0..=2000.0)
                    .prefix("Y "),
            )
            .changed();
    });

    ui.separator();
    ui.strong("하늘 · 주변광");
    changed |= edit_color_srgb(ui, "하늘 색", &mut map.environment.sky_color);
    changed |= edit_color_srgb(ui, "주변광", &mut map.environment.ambient);

    ui.separator();
    ui.strong("해 (방향광)");
    ui.horizontal(|ui| {
        ui.label("고도:");
        changed |= ui
            .add(
                egui::DragValue::new(&mut map.environment.sun.elevation_deg)
                    .speed(1.0)
                    .range(-10.0..=90.0)
                    .suffix("°"),
            )
            .changed();
        ui.label("방위:");
        changed |= ui
            .add(
                egui::DragValue::new(&mut map.environment.sun.azimuth_deg)
                    .speed(1.0)
                    .suffix("°"),
            )
            .changed();
    });
    changed |= edit_color_srgb(ui, "해 색", &mut map.environment.sun.color);
    ui.horizontal(|ui| {
        ui.label("세기:");
        changed |= ui
            .add(
                egui::DragValue::new(&mut map.environment.sun.intensity)
                    .speed(0.05)
                    .range(0.0..=3.0),
            )
            .changed();
    });

    ui.separator();
    ui.strong("안개");
    changed |= edit_color_srgb(ui, "안개 색", &mut map.environment.fog.color);
    ui.horizontal(|ui| {
        ui.label("시작:");
        changed |= ui
            .add(
                egui::DragValue::new(&mut map.environment.fog.start)
                    .speed(1.0)
                    .range(0.0..=2000.0)
                    .suffix("m"),
            )
            .changed();
        ui.label("끝:");
        changed |= ui
            .add(
                egui::DragValue::new(&mut map.environment.fog.end)
                    .speed(1.0)
                    .range(0.0..=2000.0)
                    .suffix("m"),
            )
            .changed();
    });

    ui.separator();
    ui.strong("화풍");
    ui.horizontal(|ui| {
        if ui
            .selectable_label(map.environment.style.look == Look::Comic, "코믹 잉크")
            .clicked()
            && map.environment.style.look != Look::Comic
        {
            map.environment.style.look = Look::Comic;
            changed = true;
        }
        if ui
            .selectable_label(map.environment.style.look == Look::Clean, "부드럽게")
            .clicked()
            && map.environment.style.look != Look::Clean
        {
            map.environment.style.look = Look::Clean;
            changed = true;
        }
    });
    if map.environment.style.look == Look::Comic {
        changed |= edit_color_srgb(ui, "잉크 색", &mut map.environment.style.ink_color);
        ui.horizontal(|ui| {
            ui.label("굵기:");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut map.environment.style.ink_width)
                        .speed(0.1)
                        .range(1.0..=6.0)
                        .suffix("px"),
                )
                .changed();
            ui.label("단계:");
            changed |= ui
                .add(egui::DragValue::new(&mut map.environment.style.bands).range(2..=5))
                .changed();
        });
        ui.horizontal(|ui| {
            ui.label("빗금:");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut map.environment.style.hatching)
                        .speed(0.02)
                        .range(0.0..=1.0),
                )
                .changed();
            ui.label("채도:");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut map.environment.style.saturation)
                        .speed(0.02)
                        .range(0.5..=1.8),
                )
                .changed();
        });
        changed |= edit_color_srgb(ui, "그늘 색", &mut map.environment.style.shade_tint);
    }

    if changed {
        state.push_undo();
        if let Some(m) = state.current_map_mut() {
            *m = map;
        }
        state.checks_dirty = true;
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 아래 패널: 모델 서랍 + 검사 결과
// ─────────────────────────────────────────────────────────────────────────────

fn bottom_panel(
    ui: &mut egui::Ui,
    state: &mut DesignerState,
    models: &ModelLibrary,
    visible_drawer: &mut Vec<String>,
) {
    egui::Panel::bottom("wd_bottom")
        .resizable(true)
        .default_size(185.0)
        .min_size(120.0)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut state.bottom_tab, BottomTab::ModelDrawer, "모델 서랍");
                ui.selectable_value(
                    &mut state.bottom_tab,
                    BottomTab::Checks,
                    format!("검사 결과 ({})", state.issues.len()),
                );
                ui.separator();
                if state.bottom_tab == BottomTab::ModelDrawer {
                    ui.label("찾기:");
                    ui.add(
                        egui::TextEdit::singleline(&mut state.model_search)
                            .hint_text("소품 이름")
                            .desired_width(180.0),
                    );
                    ui.checkbox(&mut state.show_all_models, "전체 모델 보기");
                    ui.weak("— 끌어다 놓거나 클릭해 배치");
                } else {
                    for (lbl, f) in [
                        ("전체", CheckFilter::All),
                        ("오류", CheckFilter::Errors),
                        ("경고", CheckFilter::Warnings),
                        ("성능", CheckFilter::Perf),
                    ] {
                        ui.selectable_value(&mut state.check_filter, f, lbl);
                    }
                    if ui.small_button("다시 검사").clicked() {
                        state.checks_dirty = true;
                    }
                }
            });
            ui.separator();

            match state.bottom_tab {
                BottomTab::ModelDrawer => model_drawer_ui(ui, state, models, visible_drawer),
                BottomTab::Checks => checks_ui(ui, state),
            }
        });
}

fn model_drawer_ui(
    ui: &mut egui::Ui,
    state: &mut DesignerState,
    models: &ModelLibrary,
    visible_drawer: &mut Vec<String>,
) {
    let q = state.model_search.trim().to_ascii_lowercase();
    let entries: Vec<&str> = models
        .catalog
        .iter()
        .filter(|e| state.show_all_models || e.is_prop)
        .filter(|e| q.is_empty() || e.name.to_ascii_lowercase().contains(&q))
        .map(|e| e.name.as_str())
        .collect();

    if entries.is_empty() {
        ui.weak("표시할 모델이 없습니다 (assets/models 폴더를 확인하세요).");
        return;
    }

    let mut click_place: Option<String> = None;
    egui::ScrollArea::vertical()
        .id_salt("wd_model_drawer")
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for name in entries {
                    visible_drawer.push(name.to_owned());
                    let card_size = egui::vec2(108.0, 96.0);
                    let (rect, resp) =
                        ui.allocate_exact_size(card_size, egui::Sense::click_and_drag());
                    let hovered = resp.hovered();
                    let bg = if hovered {
                        egui::Color32::from_rgb(54, 62, 76)
                    } else {
                        egui::Color32::from_rgb(36, 40, 48)
                    };
                    ui.painter().rect_filled(rect, 5.0, bg);
                    ui.painter().rect_stroke(
                        rect,
                        5.0,
                        egui::Stroke::new(
                            1.0,
                            if hovered {
                                egui::Color32::from_rgb(120, 190, 255)
                            } else {
                                egui::Color32::from_rgb(65, 72, 84)
                            },
                        ),
                        egui::StrokeKind::Inside,
                    );

                    // 썸네일
                    let img_rect = egui::Rect::from_center_size(
                        egui::pos2(rect.center().x, rect.min.y + 34.0),
                        egui::vec2(56.0, 56.0),
                    );
                    if let Some(tex) = models.thumbnail(name) {
                        ui.painter().image(
                            tex.id(),
                            img_rect,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            egui::Color32::WHITE,
                        );
                    } else {
                        ui.painter().rect_filled(
                            img_rect,
                            3.0,
                            egui::Color32::from_rgb(52, 58, 70),
                        );
                    }

                    // 모델 이름 (축약 표시)
                    let short = if name.len() > 14 {
                        format!("{}…", &name[..13])
                    } else {
                        name.to_owned()
                    };
                    ui.painter().text(
                        egui::pos2(rect.center().x, rect.max.y - 14.0),
                        egui::Align2::CENTER_CENTER,
                        short,
                        egui::FontId::proportional(11.0),
                        egui::Color32::from_rgb(225, 230, 240),
                    );

                    if resp.drag_started() {
                        state.dragging_model = Some(name.to_owned());
                    }
                    if resp.clicked() {
                        click_place = Some(name.to_owned());
                    }
                    resp.on_hover_text(format!("{name}\n클릭 또는 3D 뷰로 끌어다 놓기"));
                }
            });
        });

    if let Some(model_name) = click_place {
        state.add_prop_in_front(&model_name);
    }
}

fn checks_ui(ui: &mut egui::Ui, state: &mut DesignerState) {
    let mut focus_issue: Option<(Option<String>, Option<[f32; 3]>)> = None;
    egui::ScrollArea::vertical()
        .id_salt("wd_checks")
        .show(ui, |ui| {
            let mut shown = 0usize;
            for issue in &state.issues {
                let pass = match state.check_filter {
                    CheckFilter::All => true,
                    CheckFilter::Errors => issue.severity == Severity::Error,
                    CheckFilter::Warnings => issue.severity == Severity::Warning,
                    CheckFilter::Perf => issue.severity == Severity::Perf,
                };
                if !pass {
                    continue;
                }
                shown += 1;
                let col = match issue.severity {
                    Severity::Error => egui::Color32::from_rgb(255, 105, 100),
                    Severity::Warning => egui::Color32::from_rgb(255, 210, 95),
                    Severity::Perf => egui::Color32::from_rgb(130, 215, 255),
                };
                ui.horizontal(|ui| {
                    ui.colored_label(col, format!("[{}]", issue.severity.label()));
                    let resp = ui.selectable_label(false, &issue.message);
                    if resp.clicked() {
                        focus_issue = Some((issue.target_id.clone(), issue.focus));
                    }
                });
            }
            if shown == 0 {
                ui.colored_label(
                    egui::Color32::from_rgb(125, 225, 145),
                    "문제가 발견되지 않았습니다.",
                );
            }
        });

    if let Some((target_id, focus)) = focus_issue {
        if let Some(id) = target_id {
            state.select_single(Some(id));
        }
        if let Some(pos) = focus {
            state.camera.focus_on(nexus_core::Vec3::from(pos), 3.0);
        } else {
            state.pending.focus_selected = true;
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 중앙 3D 뷰포트 (투명 CentralPanel + 코너 배지 + 마커 이름표 + 모델 드롭 처리)
// ─────────────────────────────────────────────────────────────────────────────

fn central_viewport_panel(
    ui: &mut egui::Ui,
    state: &mut DesignerState,
    labels: &[SceneLabel],
    out: &mut PanelOutput,
) {
    egui::CentralPanel::no_frame().show(ui, |ui| {
        let rect = ui.max_rect();
        let ppp = ui.ctx().pixels_per_point();
        out.viewport_px = [
            (rect.min.x * ppp).round().max(0.0) as u32,
            (rect.min.y * ppp).round().max(0.0) as u32,
            (rect.width() * ppp).round().max(1.0) as u32,
            (rect.height() * ppp).round().max(1.0) as u32,
        ];

        // 마커 이름표 그리기
        let painter = ui.painter_at(rect);
        for lbl in labels {
            let pos = egui::pos2(
                rect.min.x + lbl.screen_px.x / ppp,
                rect.min.y + lbl.screen_px.y / ppp,
            );
            let font = egui::FontId::proportional(11.5);
            let galley = painter.layout_no_wrap(
                lbl.text.clone(),
                font,
                egui::Color32::from_rgb(lbl.color[0], lbl.color[1], lbl.color[2]),
            );
            let bg = egui::Rect::from_center_size(pos, galley.size() + egui::vec2(8.0, 4.0));
            painter.rect_filled(
                bg,
                3.0,
                egui::Color32::from_rgba_unmultiplied(12, 14, 20, 185),
            );
            painter.galley(bg.min + egui::vec2(4.0, 2.0), galley, egui::Color32::WHITE);
        }

        // 모델 서랍에서 끌어다 놓는 중 표시 및 드롭 감지
        if let Some(model_name) = state.dragging_model.clone() {
            if let Some(ptr) = ui.ctx().pointer_latest_pos() {
                painter.text(
                    ptr + egui::vec2(14.0, -10.0),
                    egui::Align2::LEFT_BOTTOM,
                    format!("+ 배치: {model_name}"),
                    egui::FontId::proportional(13.0),
                    egui::Color32::from_rgb(255, 235, 120),
                );
                if ui.ctx().input(|i| i.pointer.any_released()) {
                    if rect.contains(ptr) {
                        let local_px =
                            Vec2::new((ptr.x - rect.min.x) * ppp, (ptr.y - rect.min.y) * ppp);
                        out.dropped_model = Some((model_name, local_px));
                    }
                    state.dragging_model = None;
                }
            } else if ui.ctx().input(|i| i.pointer.any_released()) {
                state.dragging_model = None;
            }
        }

        // 왼쪽 위 배지 — 요구사항 7.2: "빛은 굽지 않은 근사라는 표시를 뷰 구석에 둔다"
        let badge_pos = rect.min + egui::vec2(10.0, 10.0);
        egui::Area::new(egui::Id::new("wd_view_badge"))
            .fixed_pos(badge_pos)
            .interactable(false)
            .show(ui.ctx(), |ui| {
                egui::Frame::NONE
                    .fill(egui::Color32::from_rgba_unmultiplied(15, 18, 26, 195))
                    .corner_radius(5.0)
                    .inner_margin(egui::Margin::symmetric(8, 5))
                    .show(ui, |ui| {
                        ui.colored_label(
                            egui::Color32::from_rgb(255, 210, 110),
                            "근사 조명 (굽지 않음)",
                        );
                        let p = state.camera.eye_pos();
                        let mode = if state.camera.top_down {
                            "위에서 보기 (정사영)"
                        } else {
                            "자유 3D · 우클릭+WASD/QE"
                        };
                        ui.small(format!("{mode}  ({:.1}, {:.1}, {:.1})", p.x, p.y, p.z));
                    });
            });

        // 오른쪽 위: 성능 요약 + 외부 변경 알림
        let right_pos = egui::pos2(rect.max.x - 270.0, rect.min.y + 10.0);
        egui::Area::new(egui::Id::new("wd_perf_badge"))
            .fixed_pos(right_pos)
            .show(ui.ctx(), |ui| {
                egui::Frame::NONE
                    .fill(egui::Color32::from_rgba_unmultiplied(15, 18, 26, 195))
                    .corner_radius(5.0)
                    .inner_margin(egui::Margin::symmetric(8, 5))
                    .show(ui, |ui| {
                        let pf = state.perf;
                        ui.small(format!(
                            "삼각형 ~{} · 드로우콜 ~{} · 크기 {:.1}KB",
                            pf.triangles,
                            pf.draw_calls,
                            pf.file_bytes as f64 / 1024.0
                        ));
                        if state.external_change_alert {
                            ui.separator();
                            ui.colored_label(
                                egui::Color32::from_rgb(255, 160, 85),
                                "⚠ 파일이 외부에서 바뀌었습니다",
                            );
                            ui.horizontal(|ui| {
                                if ui.small_button("다시 불러오기").clicked() {
                                    state.pending.reload_external = true;
                                }
                                if ui.small_button("무시").clicked() {
                                    state.external_change_alert = false;
                                    state.acknowledge_external_stamp();
                                }
                            });
                        }
                    });
            });

        // 왼쪽 아래: 상태 메시지
        if let Some((is_err, text)) = &state.status {
            let st_pos = egui::pos2(rect.min.x + 10.0, rect.max.y - 30.0);
            egui::Area::new(egui::Id::new("wd_status_badge"))
                .fixed_pos(st_pos)
                .interactable(false)
                .show(ui.ctx(), |ui| {
                    egui::Frame::NONE
                        .fill(egui::Color32::from_rgba_unmultiplied(15, 18, 26, 200))
                        .corner_radius(4.0)
                        .inner_margin(egui::Margin::symmetric(8, 4))
                        .show(ui, |ui| {
                            let c = if *is_err {
                                egui::Color32::from_rgb(255, 115, 110)
                            } else {
                                egui::Color32::from_rgb(175, 225, 190)
                            };
                            ui.colored_label(c, text);
                        });
                });
        }
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// 모달 창: 방 만들기 · 새 맵 · 이름 바꾸기 · 삭제 확인
// ─────────────────────────────────────────────────────────────────────────────

fn room_builder_modal(ctx: &egui::Context, state: &mut DesignerState) {
    if !state.room_modal {
        return;
    }
    let mut open = true;
    let mut create = false;
    egui::Window::new("방 만들기 (상자 6면)")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            let r = &mut state.room_draft;
            edit_vec3(ui, "바닥 중심 (m)", &mut r.center, 0.5);
            ui.horizontal(|ui| {
                ui.label("가로(X):");
                ui.add(
                    egui::DragValue::new(&mut r.width)
                        .speed(0.5)
                        .range(2.0..=100.0)
                        .suffix("m"),
                );
                ui.label("세로(Y):");
                ui.add(
                    egui::DragValue::new(&mut r.depth)
                        .speed(0.5)
                        .range(2.0..=100.0)
                        .suffix("m"),
                );
            });
            ui.horizontal(|ui| {
                ui.label("높이(Z):");
                ui.add(
                    egui::DragValue::new(&mut r.height)
                        .speed(0.2)
                        .range(2.2..=30.0)
                        .suffix("m"),
                );
                ui.label("벽 두께:");
                ui.add(
                    egui::DragValue::new(&mut r.wall_thickness)
                        .speed(0.05)
                        .range(0.1..=2.0)
                        .suffix("m"),
                );
            });
            ui.checkbox(&mut r.has_ceiling, "천장 포함");
            ui.checkbox(&mut r.south_doorway, "남쪽(-Y) 출입구 뚫기");
            edit_color_srgb(ui, "바닥 색", &mut r.floor_color);
            edit_color_srgb(ui, "벽 색", &mut r.wall_color);
            if r.has_ceiling {
                edit_color_srgb(ui, "천장 색", &mut r.ceiling_color);
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("방 생성").clicked() {
                    create = true;
                }
                if ui.button("취소").clicked() {
                    state.room_modal = false;
                }
            });
        });
    if create {
        state.build_room_from_draft();
        state.room_modal = false;
    } else if !open {
        state.room_modal = false;
    }
}

fn new_map_modal(ctx: &egui::Context, state: &mut DesignerState) {
    if !state.new_map_modal {
        return;
    }
    let mut open = true;
    let mut create = false;
    egui::Window::new("새 맵 만들기")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("폴더 id:");
                ui.add(
                    egui::TextEdit::singleline(&mut state.new_map_id)
                        .hint_text("예: outpost, wasteland"),
                );
            });
            ui.horizontal(|ui| {
                ui.label("표시 이름:");
                ui.text_edit_singleline(&mut state.new_map_name);
            });
            ui.horizontal(|ui| {
                ui.label("종류:");
                for k in [MapKind::Lobby, MapKind::Zone, MapKind::Arena] {
                    ui.selectable_value(&mut state.new_map_kind, k, k.label());
                }
            });
            let valid = map_id_ok(state.new_map_id.trim())
                && !state.workspace.maps.contains_key(state.new_map_id.trim());
            if !state.new_map_id.is_empty() && !valid {
                ui.colored_label(
                    egui::Color32::from_rgb(245, 100, 95),
                    "소문자·숫자·_·- 만 가능하며 기존 맵 id 와 겹칠 수 없습니다",
                );
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.add_enabled(valid, egui::Button::new("만들기")).clicked() {
                    create = true;
                }
                if ui.button("취소").clicked() {
                    state.new_map_modal = false;
                }
            });
        });
    if create {
        state.create_new_map();
        state.new_map_modal = false;
    } else if !open {
        state.new_map_modal = false;
    }
}

fn rename_map_modal(ctx: &egui::Context, state: &mut DesignerState) {
    if !state.rename_map_modal {
        return;
    }
    let mut open = true;
    let mut confirm = false;
    egui::Window::new("맵 이름(id) 바꾸기")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            ui.label(format!("현재 id: {}", state.current_map_id));
            ui.small("다른 맵의 출구(exits)도 새 id 로 함께 바뀝니다.");
            ui.text_edit_singleline(&mut state.rename_map_input);
            let new_id = state.rename_map_input.trim();
            let valid = map_id_ok(new_id)
                && (new_id == state.current_map_id || !state.workspace.maps.contains_key(new_id));
            ui.separator();
            ui.horizontal(|ui| {
                if ui.add_enabled(valid, egui::Button::new("바꾸기")).clicked() {
                    confirm = true;
                }
                if ui.button("취소").clicked() {
                    state.rename_map_modal = false;
                }
            });
        });
    if confirm {
        let old = state.current_map_id.clone();
        let new = state.rename_map_input.trim().to_owned();
        match state.workspace.rename_map(&old, &new) {
            Ok(()) => {
                state.current_map_id = new.clone();
                state.status = Some((false, format!("맵 id 를 '{old}' → '{new}' 로 바꿨습니다")));
                state.checks_dirty = true;
            }
            Err(e) => state.status = Some((true, e)),
        }
        state.rename_map_modal = false;
    } else if !open {
        state.rename_map_modal = false;
    }
}

fn delete_map_modal(ctx: &egui::Context, state: &mut DesignerState) {
    if !state.delete_map_modal {
        return;
    }
    let mut open = true;
    let mut confirm = false;
    egui::Window::new("맵 삭제 확인")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            ui.label(format!(
                "맵 '{}' 을 삭제할까요? (worlds/.trash/ 휴지통 폴더로 옮겨집니다)",
                state.current_map_id
            ));
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("휴지통으로 옮기기").clicked() {
                    confirm = true;
                }
                if ui.button("취소").clicked() {
                    state.delete_map_modal = false;
                }
            });
        });
    if confirm {
        let id = state.current_map_id.clone();
        match state.workspace.delete_map_to_trash(&id) {
            Ok(next) => {
                state.switch_map(&next);
                state.status = Some((false, format!("맵 '{id}' 을 휴지통으로 옮겼습니다")));
            }
            Err(e) => state.status = Some((true, e)),
        }
        state.delete_map_modal = false;
    } else if !open {
        state.delete_map_modal = false;
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 공통 위젯 헬퍼
// ─────────────────────────────────────────────────────────────────────────────

fn edit_vec3(ui: &mut egui::Ui, label: &str, v: &mut [f32; 3], speed: f32) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(label);
        changed |= ui
            .add(egui::DragValue::new(&mut v[0]).speed(speed).prefix("X "))
            .changed();
        changed |= ui
            .add(egui::DragValue::new(&mut v[1]).speed(speed).prefix("Y "))
            .changed();
        changed |= ui
            .add(egui::DragValue::new(&mut v[2]).speed(speed).prefix("Z "))
            .changed();
    });
    changed
}

fn edit_vec3_positive(ui: &mut egui::Ui, label: &str, v: &mut [f32; 3], speed: f32) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(label);
        changed |= ui
            .add(
                egui::DragValue::new(&mut v[0])
                    .speed(speed)
                    .range(0.1..=2000.0)
                    .prefix("X "),
            )
            .changed();
        changed |= ui
            .add(
                egui::DragValue::new(&mut v[1])
                    .speed(speed)
                    .range(0.1..=2000.0)
                    .prefix("Y "),
            )
            .changed();
        changed |= ui
            .add(
                egui::DragValue::new(&mut v[2])
                    .speed(speed)
                    .range(0.1..=2000.0)
                    .prefix("Z "),
            )
            .changed();
    });
    changed
}

fn edit_color_srgb(ui: &mut egui::Ui, label: &str, c: &mut [f32; 3]) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(label);
        changed |= ui.color_edit_button_rgb(c).changed();
    });
    changed
}

/// 디자이너 상태에 새 기본 배치물 추가 헬퍼 (패널에서 호출).
impl DesignerState {
    pub fn add_block_in_front(&mut self) {
        let pos = self.placement_point_ahead();
        let grid = self.snap_grid;
        self.push_undo();
        let Some(m) = self.current_map_mut() else {
            return;
        };
        let id = m.fresh_id("block");
        let z = m
            .support_height_below(pos.x, pos.y, pos.z + 2.0)
            .unwrap_or(0.0);
        m.blocks.push(BlockSpec {
            id: id.clone(),
            center: [ops::snap(pos.x, grid), ops::snap(pos.y, grid), z + 1.0],
            size: [2.0, 2.0, 2.0],
            color: [0.55, 0.58, 0.64],
            extra: ExtraFields::new(),
        });
        self.select_single(Some(id.clone()));
        self.checks_dirty = true;
        self.status = Some((false, format!("블록 '{id}' 추가됨")));
    }

    pub fn add_prop_at(&mut self, model: &str, pos: nexus_core::Vec3) {
        let grid = self.snap_grid;
        self.push_undo();
        let Some(m) = self.current_map_mut() else {
            return;
        };
        let id = m.fresh_id("prop");
        m.props.push(PropSpec {
            id: id.clone(),
            model: model.to_owned(),
            pos: [ops::snap(pos.x, grid), ops::snap(pos.y, grid), pos.z],
            yaw_deg: 0.0,
            height: 0.0,
            solid: true,
            extra: ExtraFields::new(),
        });
        self.select_single(Some(id.clone()));
        self.checks_dirty = true;
        self.status = Some((false, format!("소품 '{id}' ({model}) 배치됨")));
    }

    pub fn add_prop_in_front(&mut self, model: &str) {
        let mut p = self.placement_point_ahead();
        if let Some(m) = self.current_map() {
            p.z = m.support_height_below(p.x, p.y, p.z + 2.0).unwrap_or(0.0);
        }
        self.add_prop_at(model, p);
    }

    pub fn add_light_in_front(&mut self) {
        let pos = self.placement_point_ahead();
        let grid = self.snap_grid;
        self.push_undo();
        let Some(m) = self.current_map_mut() else {
            return;
        };
        let id = m.fresh_id("light");
        let z = m
            .support_height_below(pos.x, pos.y, pos.z + 2.0)
            .unwrap_or(0.0);
        m.lights.push(LightSpec {
            id: id.clone(),
            pos: [ops::snap(pos.x, grid), ops::snap(pos.y, grid), z + 3.0],
            color: [1.0, 0.88, 0.68],
            radius: 12.0,
            intensity: 1.6,
            extra: ExtraFields::new(),
        });
        self.select_single(Some(id.clone()));
        self.checks_dirty = true;
        self.status = Some((false, format!("광원 '{id}' 추가됨")));
    }

    pub fn add_spawn_in_front(&mut self) {
        let pos = self.placement_point_ahead();
        let grid = self.snap_grid;
        self.push_undo();
        let Some(m) = self.current_map_mut() else {
            return;
        };
        let id = m.fresh_id("spawn");
        let z = m
            .support_height_below(pos.x, pos.y, pos.z + 2.0)
            .unwrap_or(0.0);
        m.spawns.push(SpawnSpec {
            id: id.clone(),
            pos: [ops::snap(pos.x, grid), ops::snap(pos.y, grid), z],
            yaw_deg: 0.0,
            extra: ExtraFields::new(),
        });
        self.select_single(Some(id.clone()));
        self.checks_dirty = true;
        self.status = Some((false, format!("스폰 '{id}' 추가됨")));
    }

    pub fn build_room_from_draft(&mut self) {
        self.push_undo();
        let draft = self.room_draft.clone();
        let created = if let Some(m) = self.current_map_mut() {
            ops::create_room(m, &draft)
        } else {
            Vec::new()
        };
        if !created.is_empty() {
            self.selected = created.iter().cloned().collect::<BTreeSet<_>>();
            self.primary_selected = created.first().cloned();
            self.checks_dirty = true;
            self.status = Some((false, format!("방 블록 {}개를 만들었습니다", created.len())));
        }
    }
}
