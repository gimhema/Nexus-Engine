//! 위젯 편집기 — 에디터 안에서 화면(UI)을 만들고 배치한다 (단계 2 P7).
//!
//! ```text
//! ┌ 위젯 편집기 ──────────────┐      게임 화면 / 미리보기
//! │ 화면 [hud ▼] [+ 새 화면]   │      ┌──────────────────┐
//! │ ▾ items_window (창)       │      │        ┌ ITEMS ─┐ │
//! │    items_title (글자)     │      │        │ ▣ ▣ ▣ │ │
//! │    items       (아이템)    │      │ HP 161 └───────┘ │
//! │ hp_bar (막대) ◀ 선택       │      │ ▣▣▣▣░░ ◀ 테두리   │
//! │ 앵커 [왼쪽 아래 ▼]        │      └──────────────────┘
//! │ 위치 x 12  y -26          │       ← 화면에서 끌어 옮긴다
//! │ [저장] [되돌리기] [원래대로]│         모서리를 끌면 크기
//! └───────────────────────────┘
//! ```
//!
//! - 편집 대상은 **화면 파일** `ui/<번호>.ui.ron` 의 위젯 트리다. 이 창이 고치고 저장한다.
//! - 고친 값은 **그 자리에서 화면에 반영된다** — 화면은 매 프레임 데이터를 보고 다시 그린다.
//! - **플레이 중이 아니어도 편집한다.** 메인 화면·설정 화면은 게임 밖 화면이기 때문이다
//!   (값은 [`Values::preview`] 의 미리보기 숫자로 채운다).
//! - 위젯은 화면에서 **끌어서** 옮기고, **오른쪽 아래 모서리**를 끌면 크기를 정한다.
//!   끌기는 편집과 같은 `PointerInput` 으로 들어오고, 편집기가 열려 있는 동안에는 클릭이
//!   게임 명령(이동·공격)이나 버튼 동작으로 가지 않는다.
//! - 되돌리기는 **이 창 안에서만** 쌓인다 — 존 편집 언두와 섞지 않는다 (다른 일이므로).
//! - 저장은 임시 파일 → 이름 바꾸기, 저장 전에 **다시 읽어 검증**한다.
//!   화면 파일은 편집기가 소유하므로 통째로 다시 쓰고, 테마(`data/ui.ron`)는 `scale` 줄만
//!   갈아 끼운다 — 그래서 테마의 주석은 남는다.

use std::path::Path;

use nexus_core::Vec2;
use nexus_render_wgpu::egui;

use crate::edit::PointerInput;
use crate::screen::{
    Action, Anchor, BarSource, GridSource, Rect, ScreenFile, Screens, Show, SlotName, Style,
    Values, Widget, WidgetKind,
};
use crate::ui_skin::{GenJob, GenSpec, Shape, Skin, SkinImage, SkinRole, SkinSet};

/// 되돌리기 기록 상한 — 존 편집(256)보다 짧게. 화면은 위젯 몇십 개뿐이다.
/// "+ 그림" 의 처음 경로 — 자리표시다. 엔진은 그림을 품지 않으므로 프로젝트의 그림으로 바꿔 쓴다.
const SAMPLE_IMAGE: &str = "assets/ui/image.png";
/// 버튼 동작의 처음 레벨 — 새 프로젝트 템플릿의 시작 레벨 이름.
const SAMPLE_LEVEL: &str = "main";

const HISTORY_LIMIT: usize = 64;

/// 크기 조절 손잡이의 한 변 (화면 픽셀).
const HANDLE_PX: f32 = 10.0;

/// 끌고 있는 것 — 옮기기인가 크기인가.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Move,
    Resize,
}

/// 끌고 있는 위젯.
#[derive(Clone, Debug)]
struct Drag {
    id: String,
    mode: Mode,
    /// 누른 지점 (화면 픽셀).
    from: Vec2,
    /// 누를 때의 `pos`·`size` — 델타를 여기에 더한다 (끌기 중 오차가 쌓이지 않게).
    start_pos: (i32, i32),
    start_size: (u32, u32),
}

/// 편집 중인 상태. 창이 닫혀 있어도 고치던 내용은 남는다.
#[derive(Debug, Default)]
pub(crate) struct ScreenEditor {
    open: bool,
    /// 편집 중인 화면 번호 (`ui/<번호>.ui.ron`).
    current: String,
    /// 편집 중인 화면 — 창을 열 때 [`Screens`] 에서 복사한다.
    screen: Option<ScreenFile>,
    /// 마지막으로 저장(또는 읽은) 상태 — "저장 안 됨" 판정과 "원래대로".
    saved: Option<ScreenFile>,
    scale: u32,
    saved_scale: u32,
    /// 고른 위젯의 이름.
    selected: Option<String>,
    history: Vec<(ScreenFile, u32, Style, SkinSet)>,
    /// 테마의 위젯 색·칸 크기 (UI 1단계) — 편집 중 / 마지막 저장.
    style: Style,
    saved_style: Style,
    /// 테마의 스킨 표 (UI 4단계) — 편집 중 / 마지막 저장.
    skins: SkinSet,
    saved_skins: SkinSet,
    /// 스킨 창에서 고른 스킨.
    skin_pick: Option<String>,
    /// 내장 생성기 양식.
    gen_name: String,
    gen_spec: GenSpec,
    /// 생성형 이미지 양식과 돌고 있는 명령.
    ai_prompt: String,
    ai_name: String,
    ai_role: Option<SkinRole>,
    job: Option<GenJob>,
    drag: Option<Drag>,
    status: Option<(bool, String)>,
    new_widget: String,
    new_screen: String,
    /// 그림 위젯에 고를 수 있는 PNG (`assets/` 아래) — 창을 열 때 한 번 훑는다.
    images: Vec<String>,
    /// 버튼 스크립트 후보 — `(data/ 기준 경로, 인자 없는 함수들)`. 창을 열 때 한 번 훑는다.
    scripts: Vec<(String, Vec<String>)>,
}

impl ScreenEditor {
    /// 창을 연다. 열려 있으면 닫는다 (메뉴·단축키가 토글로 쓴다).
    pub(crate) fn toggle(&mut self, screens: &Screens) {
        if self.open {
            self.open = false;
        } else {
            self.open(screens);
        }
    }

    /// 창을 열고 지금 화면을 복사해 온다.
    pub(crate) fn open(&mut self, screens: &Screens) {
        self.open = true;
        self.images = crate::content::scan_files(Path::new("."), "assets", ".png");
        self.scripts = button_scripts();
        self.scale = screens.theme().map_or(2, |t| t.scale.max(1));
        self.saved_scale = self.scale;
        self.style = screens.style();
        self.saved_style = self.style;
        self.skins = screens.skin_set();
        self.saved_skins = self.skins.clone();
        if self.screen.is_none() {
            let id = screens
                .ids()
                .into_iter()
                .find(|id| id == "hud")
                .or_else(|| screens.ids().into_iter().next());
            match id {
                Some(id) => self.load(screens, &id),
                None => {
                    self.status = Some((
                        true,
                        String::from("화면 파일이 없습니다 — ui/ 폴더를 확인하세요"),
                    ));
                }
            }
        }
    }

    /// 편집할 화면을 바꾼다. 저장하지 않은 변경이 있으면 막는다 (다른 파일로 새면 잃는다).
    fn load(&mut self, screens: &Screens, id: &str) {
        if self.is_dirty() {
            self.status = Some((true, format!("'{}' 를 먼저 저장하세요", self.current)));
            return;
        }
        let Some(screen) = screens.screen(id) else {
            self.status = Some((true, format!("'{id}' 화면이 없습니다")));
            return;
        };
        self.current = id.to_owned();
        self.screen = Some(screen.clone());
        self.saved = Some(screen.clone());
        self.history.clear();
        self.selected = screen.widgets.first().map(|w| w.id.clone());
        self.drag = None;
        self.status = None;
    }

    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    /// 편집 중인 화면 번호 — 플레이 중이 아닐 때 이 화면을 미리 보여 준다.
    pub(crate) fn preview_screen(&self) -> Option<&str> {
        self.open.then_some(self.current.as_str())
    }

    /// 고른 위젯 이름 — 화면이 테두리를 그리는 데 쓴다.
    pub(crate) fn selected(&self) -> Option<&str> {
        self.open.then_some(self.selected.as_deref()).flatten()
    }

    /// 저장하지 않은 변경이 있다.
    pub(crate) fn is_dirty(&self) -> bool {
        self.screen != self.saved
            || (self.screen.is_some()
                && (self.scale != self.saved_scale
                    || self.style != self.saved_style
                    || self.skins != self.saved_skins))
    }

    /// 마지막 알림 — 상태 바가 가져간다.
    pub(crate) fn take_status(&mut self) -> Option<(bool, String)> {
        self.status.take()
    }

    /// 이름으로 고른다 — 자동 검증(`NEXUS_SCRIPT`)용.
    pub(crate) fn select(&mut self, id: &str) -> bool {
        let found = self
            .screen
            .as_ref()
            .is_some_and(|s| find(&s.widgets, id).is_some());
        if found {
            self.selected = Some(id.to_owned());
        } else {
            self.status = Some((true, format!("'{id}' 위젯이 없습니다")));
        }
        found
    }

    /// 이 화면을 저장하지 않은 채 고치고 있는가 — 파일 작업이 막는다 (P9).
    pub(crate) fn blocks(&self, id: &str) -> bool {
        self.current == id && self.is_dirty()
    }

    /// 화면이 옮겨지거나 지워졌다 — 열어 둔 것이 그 화면이면 비운다 (옛 번호로 저장하지 않게).
    pub(crate) fn forget(&mut self, id: &str) {
        if self.current == id {
            self.current.clear();
            self.screen = None;
            self.saved = None;
            self.selected = None;
            self.history.clear();
        }
    }

    /// 편집할 화면을 번호로 바꾼다 — 스크립트용.
    pub(crate) fn switch(&mut self, screens: &Screens, id: &str) {
        self.load(screens, id);
    }

    /// 고른 위젯을 `(dx, dy)` UI 픽셀만큼 옮긴다 — 끌기와 같은 경로(기록 포함).
    pub(crate) fn nudge(&mut self, delta: (i32, i32)) {
        let Some(id) = self.selected.clone() else {
            return;
        };
        self.remember();
        if let Some(screen) = self.screen.as_mut()
            && let Some(w) = find_mut(&mut screen.widgets, &id)
        {
            w.pos = (w.pos.0 + delta.0, w.pos.1 + delta.1);
        }
    }

    /// 지금 편집 중인 값을 [`Screens`] 에 반영한다 — 매 프레임 부른다 (화면에 바로 보이게).
    pub(crate) fn apply(&self, screens: &mut Screens) {
        if !self.open {
            return;
        }
        if let Some(screen) = self.screen.as_ref() {
            screens.set_screen(&self.current, screen.clone());
        }
        screens.set_scale(self.scale);
        screens.set_style(self.style);
        screens.set_skins(&self.skins);
    }

    /// 화면의 포인터. **처리했으면 `true`** — 그러면 클릭이 게임 명령·버튼으로 가지 않는다.
    pub(crate) fn handle_pointer(
        &mut self,
        screens: &Screens,
        values: &Values,
        viewport: (f32, f32),
        p: &PointerInput,
    ) -> bool {
        if !self.open {
            return false;
        }
        let Some(screen) = self.screen.clone() else {
            return false;
        };
        let Some(at) = p.screen else {
            return false;
        };

        if p.pressed && p.over_viewport {
            let laid = screens.layout(&screen, values, viewport);
            // 고른 위젯의 오른쪽 아래 손잡이가 가장 먼저 잡힌다 (크기 조절).
            if let Some(id) = self.selected.clone()
                && let Some(l) = laid.iter().find(|l| l.widget.id == id)
                && handle_rect(l.rect).contains(at)
            {
                self.remember();
                self.drag = Some(Drag {
                    id,
                    mode: Mode::Resize,
                    from: at,
                    start_pos: l.widget.pos,
                    start_size: screens.to_ui_size(Vec2::new(l.rect.w, l.rect.h), false),
                });
                return true;
            }
            // 위에 그려진 것이 먼저 잡힌다 — 목록 뒤쪽·자식이 위다.
            match laid.iter().rev().find(|l| l.rect.contains(at)) {
                Some(l) => {
                    self.selected = Some(l.widget.id.clone());
                    self.remember();
                    self.drag = Some(Drag {
                        id: l.widget.id.clone(),
                        mode: Mode::Move,
                        from: at,
                        start_pos: l.widget.pos,
                        start_size: l.widget.size.unwrap_or((1, 1)),
                    });
                }
                // 빈 곳을 누르면 선택만 해제한다 — 게임·버튼으로 새지 않게 여기서 멈춘다.
                None => self.selected = None,
            }
            return true;
        }

        let Some(drag) = self.drag.clone() else {
            return false;
        };
        let delta = at - drag.from;
        if let Some(screen) = self.screen.as_mut()
            && let Some(w) = find_mut(&mut screen.widgets, &drag.id)
        {
            match drag.mode {
                Mode::Move => {
                    let (dx, dy) = screens.drag_delta(delta, p.snap);
                    w.pos = (drag.start_pos.0 + dx, drag.start_pos.1 + dy);
                }
                Mode::Resize => {
                    let s = screens.scale();
                    let size = Vec2::new(
                        drag.start_size.0 as f32 * s + delta.x,
                        drag.start_size.1 as f32 * s + delta.y,
                    );
                    w.size = Some(screens.to_ui_size(size, p.snap));
                }
            }
        }
        if p.released {
            self.drag = None;
            // 화면 밖으로 밀어 놓으면 보이지 않아 다시 잡을 수 없다 — 알려만 준다.
            if let Some(screen) = self.screen.as_ref()
                && let Some(l) = screens
                    .layout(screen, values, viewport)
                    .into_iter()
                    .find(|l| l.widget.id == drag.id)
                && !inside(l.rect, viewport)
            {
                self.status = Some((true, format!("'{}' 이 화면 밖으로 나갔습니다", drag.id)));
            }
        }
        true
    }

    /// 창을 그린다.
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, screens: &Screens) {
        let mut open = self.open;
        egui::Window::new("위젯 편집기")
            .open(&mut open)
            .default_size([320.0, 520.0])
            .resizable(true)
            .show(ui.ctx(), |ui| {
                self.screens_row(ui, screens);
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(200.0)
                    .show(ui, |ui| self.tree(ui));
                ui.separator();
                // 속성·테마·스킨이 길어 창 안에서 스크롤한다
                egui::ScrollArea::vertical()
                    .id_salt("widget_props")
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        self.properties(ui);
                        ui.separator();
                        self.footer(ui);
                    });
            });
        self.open = open;
    }

    /// 화면 고르기 + 새 화면.
    fn screens_row(&mut self, ui: &mut egui::Ui, screens: &Screens) {
        let ids = screens.ids();
        let mut pick: Option<String> = None;
        ui.horizontal(|ui| {
            ui.label("화면");
            egui::ComboBox::from_id_salt("screen-pick")
                .selected_text(if self.current.is_empty() {
                    String::from("없음")
                } else {
                    self.current.clone()
                })
                .show_ui(ui, |ui| {
                    for id in &ids {
                        let name = screens.screen(id).map_or("", |s| s.name.as_str());
                        if ui
                            .selectable_label(*id == self.current, format!("{id}  ({name})"))
                            .clicked()
                        {
                            pick = Some(id.clone());
                        }
                    }
                });
            if self.is_dirty() {
                ui.colored_label(egui::Color32::from_rgb(240, 190, 90), "저장 안 됨");
            }
        });
        if let Some(id) = pick
            && id != self.current
        {
            self.load(screens, &id);
        }

        if let Some(screen) = self.screen.as_mut() {
            ui.horizontal(|ui| {
                ui.label("이름");
                ui.add(egui::TextEdit::singleline(&mut screen.name).desired_width(150.0));
            });
            on_open_fields(ui, &mut screen.on_open, &self.scripts);
            // 열릴 때 전환 효과 (UI 7단계)
            ui.horizontal(|ui| {
                let mut on = screen.transition.is_some();
                if ui.checkbox(&mut on, "열릴 때 전환").changed() {
                    screen.transition = on.then_some(crate::screen::Transition {
                        kind: crate::screen::TransitionKind::Fade,
                        ms: 180,
                    });
                }
                if let Some(tr) = screen.transition.as_mut() {
                    for k in crate::screen::TransitionKind::ALL {
                        ui.selectable_value(&mut tr.kind, k, k.label());
                    }
                    ui.add(
                        egui::DragValue::new(&mut tr.ms)
                            .range(30..=2000)
                            .suffix(" ms"),
                    );
                }
            });
        }
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.new_screen)
                    .hint_text("새 화면 번호 (영문 소문자)")
                    .desired_width(150.0),
            );
            if ui.button("+ 새 화면").clicked() {
                self.create_screen();
            }
        });
    }

    /// 위젯 계층 — 들여쓰기로 부모·자식을 보여 준다.
    fn tree(&mut self, ui: &mut egui::Ui) {
        let Some(screen) = self.screen.as_ref() else {
            ui.weak("화면을 고르세요.");
            return;
        };
        ui.strong("위젯");
        ui.weak("화면에서 끌어 옮깁니다 (Ctrl: 8픽셀 격자, 오른쪽 아래 모서리: 크기)");
        let rows = ids_with_depth(&screen.widgets);
        if rows.is_empty() {
            ui.weak("아직 위젯이 없습니다 — 아래에서 추가하세요.");
        }
        for (id, depth, kind) in rows {
            let picked = self.selected.as_deref() == Some(id.as_str());
            ui.horizontal(|ui| {
                ui.add_space(depth as f32 * 14.0);
                if ui
                    .selectable_label(picked, format!("{id}  ({kind})"))
                    .clicked()
                {
                    self.selected = Some(id.clone());
                }
            });
        }

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.new_widget)
                    .hint_text("새 위젯 이름")
                    .desired_width(110.0),
            );
            let named = !self.new_widget.trim().is_empty();
            for (label, kind) in [
                ("+ 창", WidgetKind::Panel { frame: true }),
                (
                    "+ 글자",
                    WidgetKind::Text {
                        format: String::from("HP {hp}"),
                    },
                ),
                ("+ 스킬 칸", WidgetKind::Skills),
                ("+ 버프 칸", WidgetKind::Buffs),
                ("+ 캐릭터 미리보기", WidgetKind::CharacterPreview),
                (
                    "+ 가방 칸 격자",
                    WidgetKind::ItemGrid {
                        columns: 6,
                        rows: 5,
                        source: GridSource::Bag,
                    },
                ),
                (
                    "+ 장비 칸",
                    WidgetKind::EquipSlot {
                        slot: SlotName::Head,
                        index: 0,
                    },
                ),
                ("+ 플레이어 모습", WidgetKind::PlayerPreview),
                ("+ 레시피 아이콘", WidgetKind::RecipeIcon),
                ("+ 미니맵", WidgetKind::Minimap { range: 30.0 }),
                (
                    "+ 부품",
                    WidgetKind::Part {
                        screen: String::from("parts/"),
                    },
                ),
                (
                    "+ 고른 칸 아이콘",
                    WidgetKind::PickedIcon {
                        source: GridSource::Skills,
                    },
                ),
                (
                    "+ 문단",
                    WidgetKind::Paragraph {
                        format: String::from("{npc_profile}"),
                    },
                ),
                (
                    "+ 목록",
                    WidgetKind::List {
                        row_height: 14,
                        source: crate::screen::ListSource::Npc,
                    },
                ),
                (
                    "+ 색 채움",
                    WidgetKind::Fill {
                        color: (0.0, 0.0, 0.0, 0.5),
                    },
                ),
                (
                    "+ 버튼",
                    WidgetKind::Button {
                        label: String::from("BUTTON"),
                        action: Action::None,
                    },
                ),
                (
                    "+ 그림",
                    WidgetKind::Image {
                        path: String::from(SAMPLE_IMAGE),
                        region: None,
                        border: 0,
                        tint: (1.0, 1.0, 1.0, 1.0),
                    },
                ),
            ] {
                if ui.add_enabled(named, egui::Button::new(label)).clicked() {
                    self.add(kind);
                }
            }
        });
        ui.weak("고른 위젯이 있으면 그 자식으로 들어갑니다.");
    }

    fn properties(&mut self, ui: &mut egui::Ui) {
        let Some(id) = self.selected.clone() else {
            ui.weak("위젯을 고르세요.");
            return;
        };
        let Some(screen) = self.screen.as_ref() else {
            return;
        };
        if find(&screen.widgets, &id).is_none() {
            self.selected = None;
            return;
        }

        // 편집 전 상태를 기록해 두고, 값이 바뀌었을 때만 기록으로 남긴다.
        let before = screen.clone();
        let mut renamed: Option<String> = None;
        let mut reparent: Option<Option<String>> = None;
        let parents = parent_choices(&before.widgets, &id);
        let parent_now = parent_of(&before.widgets, &id);

        {
            let screen = self.screen.as_mut().expect("위에서 확인했다");
            let w = find_mut(&mut screen.widgets, &id).expect("위에서 확인했다");
            ui.horizontal(|ui| {
                ui.label("이름");
                let mut name = w.id.clone();
                if ui
                    .add(egui::TextEdit::singleline(&mut name).desired_width(140.0))
                    .changed()
                {
                    renamed = Some(name);
                }
            });

            egui::ComboBox::from_label("앵커")
                .selected_text(w.anchor.label())
                .show_ui(ui, |ui| {
                    for a in Anchor::ALL {
                        ui.selectable_value(&mut w.anchor, a, a.label());
                    }
                });

            ui.horizontal(|ui| {
                ui.label("위치");
                ui.add(egui::DragValue::new(&mut w.pos.0).speed(1.0).prefix("x "));
                ui.add(egui::DragValue::new(&mut w.pos.1).speed(1.0).prefix("y "));
            });
            ui.weak("앵커 기준점에서 오른쪽·아래가 + 입니다 (UI 픽셀).");

            // 스킨 (UI 4단계) — 그림으로 입히기
            if let Some(role) = crate::screen::skin_role(&w.kind) {
                let default = self.skins.defaults.get(role).map(str::to_owned);
                let shown = match &w.skin {
                    None => format!(
                        "테마 기본 ({})",
                        default.as_deref().unwrap_or("없음 — 색만")
                    ),
                    Some(s) if s.is_empty() => String::from("없음 — 색만"),
                    Some(s) => s.clone(),
                };
                ui.horizontal(|ui| {
                    ui.label(format!("스킨 · {}", role.label()));
                    egui::ComboBox::from_id_salt(("widget_skin", w.id.clone()))
                        .selected_text(shown)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut w.skin, None, "테마 기본");
                            ui.selectable_value(&mut w.skin, Some(String::new()), "없음 — 색만");
                            for name in self.skins.skins.keys() {
                                ui.selectable_value(&mut w.skin, Some(name.clone()), name);
                            }
                        });
                });
            }

            // 이 위젯만의 색 (UI 1단계) — 켠 칸만 테마 색 대신
            let theme = self.style;
            egui::CollapsingHeader::new("색 덮어쓰기 (이 위젯만)")
                .id_salt(("widget_style", w.id.clone()))
                .show(ui, |ui| {
                    egui::Grid::new(("widget_style_grid", w.id.clone()))
                        .num_columns(2)
                        .show(ui, |ui| {
                            for (key, label, slot) in w.style.slots_mut() {
                                let mut on = slot.is_some();
                                if ui.checkbox(&mut on, label).changed() {
                                    *slot = on.then(|| theme_default(&theme, key));
                                }
                                match slot {
                                    Some(c) => color_edit(ui, c),
                                    None => {
                                        ui.weak("테마");
                                    }
                                }
                                ui.end_row();
                            }
                        });
                });

            // 크기 — 고정 / 내용에 맞춤.
            let bar = matches!(w.kind, WidgetKind::Bar { .. });
            let mut fixed = w.size.is_some();
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!bar, egui::Checkbox::new(&mut fixed, "크기 고정"))
                    .changed()
                {
                    w.size = if fixed { Some((60, 20)) } else { None };
                }
                if let Some(size) = w.size.as_mut() {
                    ui.add(
                        egui::DragValue::new(&mut size.0)
                            .speed(1.0)
                            .range(1..=2000)
                            .prefix("w "),
                    );
                    ui.add(
                        egui::DragValue::new(&mut size.1)
                            .speed(1.0)
                            .range(1..=2000)
                            .prefix("h "),
                    );
                }
            });
            if w.size.is_none() {
                ui.weak(match w.kind {
                    WidgetKind::Panel { .. } => "창: 부모 사각형을 가득 채웁니다.",
                    WidgetKind::Fill { .. } => "색 채움: 부모 사각형을 가득 채웁니다.",
                    WidgetKind::Image { .. } => "그림: 원래 픽셀 크기 × 배율로 그립니다.",
                    WidgetKind::Paragraph { .. } => "문단: 폭 200, 높이는 줄 수에 맞춥니다.",
                    WidgetKind::List { .. } => "목록: 폭 200, 높이 6줄.",
                    _ => "내용 크기에 맞춥니다.",
                });
            }

            egui::ComboBox::from_label("보이기")
                .selected_text(w.show.label())
                .show_ui(ui, |ui| {
                    for s in Show::ALL {
                        ui.selectable_value(&mut w.show, s, s.label());
                    }
                });

            kind_fields(ui, &mut w.kind, &self.images, &self.scripts);

            // 자동 정렬 (UI 5단계) — 자식을 차례로 늘어놓는다
            let mut on = w.stack.is_some();
            ui.horizontal(|ui| {
                if ui.checkbox(&mut on, "자식 자동 정렬").changed() {
                    w.stack = on.then_some(crate::screen::Stack {
                        dir: crate::screen::StackDir::Row,
                        gap: 4,
                        pad: 0,
                        align: crate::screen::StackAlign::Start,
                    });
                }
                if let Some(st) = w.stack.as_mut() {
                    use crate::screen::{StackAlign, StackDir};
                    ui.selectable_value(&mut st.dir, StackDir::Row, "가로");
                    ui.selectable_value(&mut st.dir, StackDir::Column, "세로");
                    ui.add(
                        egui::DragValue::new(&mut st.gap)
                            .range(-50..=200)
                            .prefix("간격 "),
                    );
                    ui.add(
                        egui::DragValue::new(&mut st.pad)
                            .range(0..=200)
                            .prefix("여백 "),
                    );
                    egui::ComboBox::from_id_salt("stack_align")
                        .selected_text(match st.align {
                            StackAlign::Start => "앞 맞춤",
                            StackAlign::Center => "가운데",
                            StackAlign::End => "끝 맞춤",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut st.align, StackAlign::Start, "앞 맞춤");
                            ui.selectable_value(&mut st.align, StackAlign::Center, "가운데");
                            ui.selectable_value(&mut st.align, StackAlign::End, "끝 맞춤");
                        });
                }
            });
            if w.stack.is_some() {
                ui.weak("자식의 앵커는 무시하고, 위치는 제자리에서 더 미는 양이 됩니다. 숨은 자식은 자리를 비웁니다.");
            }

            // 부모 바꾸기 — 자기 자손은 고를 수 없다 (트리가 끊긴다).
            egui::ComboBox::from_label("부모")
                .selected_text(parent_now.clone().unwrap_or_else(|| String::from("최상위")))
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(parent_now.is_none(), "최상위")
                        .clicked()
                    {
                        reparent = Some(None);
                    }
                    for p in &parents {
                        if ui
                            .selectable_label(parent_now.as_deref() == Some(p.as_str()), p)
                            .clicked()
                        {
                            reparent = Some(Some(p.clone()));
                        }
                    }
                });
        }

        if let Some(name) = renamed {
            self.rename(&id, &name);
        } else if let Some(parent) = reparent {
            self.reparent(&id, parent.as_deref());
        } else if self.screen.as_ref() != Some(&before) {
            self.history
                .push((before, self.scale, self.style, self.skins.clone()));
            self.trim_history();
        }

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.button("위로").clicked() {
                self.reorder(&id, -1);
            }
            if ui.button("아래로").clicked() {
                self.reorder(&id, 1);
            }
            if ui.button("이 위젯 삭제").clicked() {
                self.remember();
                if let Some(screen) = self.screen.as_mut() {
                    take(&mut screen.widgets, &id);
                }
                self.selected = None;
            }
        });
        ui.weak("삭제는 자식까지 함께 지웁니다. 순서 뒤쪽이 화면에서 위에 그려집니다.");
    }

    /// 테마 색·칸 크기 (UI 1단계) — 모든 화면에 적용. 값이 바뀐 프레임마다 되돌리기 한 스텝.
    fn theme_style(&mut self, ui: &mut egui::Ui) {
        let before = self.style;
        egui::CollapsingHeader::new("테마 색·칸 크기 (모든 화면)")
            .id_salt("theme_style")
            .show(ui, |ui| {
                egui::Grid::new("theme_style_grid")
                    .num_columns(2)
                    .show(ui, |ui| {
                        for (_, label, v) in self.style.colors_mut() {
                            ui.label(label);
                            color_edit(ui, v);
                            ui.end_row();
                        }
                        for (_, label, v) in self.style.sizes_mut() {
                            ui.label(label);
                            ui.add(egui::DragValue::new(v).speed(0.5).range(1.0..=96.0));
                            ui.end_row();
                        }
                    });
                if ui.button("기본값으로").clicked() {
                    self.style = Style::default();
                }
                ui.weak("크기는 UI 픽셀 (배율을 곱하기 전). 단축키·버프 칸은 위젯 크기를 정하면 그 높이를 따른다.");
            });
        if self.style != before
            && let Some(screen) = self.screen.clone()
        {
            self.history
                .push((screen, self.scale, before, self.skins.clone()));
            self.trim_history();
        }
    }

    /// 스킨 (UI 4단계) — 역할별 기본 스킨, 스킨 고치기, 그림 만들기(내장 생성기 · 생성형 이미지 명령).
    /// 값이 바뀐 프레임마다 되돌리기 한 스텝.
    fn theme_skins(&mut self, ui: &mut egui::Ui) {
        let before = self.skins.clone();
        let screen_before = self.screen.clone();
        self.poll_job(ui);
        egui::CollapsingHeader::new("스킨 — 버튼·막대·칸·창을 그림으로 (모든 화면)")
            .id_salt("theme_skins")
            .show(ui, |ui| {
                ui.weak("위젯이 스킨을 고르지 않으면 역할마다 아래 기본 스킨을 쓴다. 빠진 상태 그림(마우스 올림·눌림)은 기본 그림을 밝게·어둡게 해서 대신한다.");
                egui::Grid::new("default_skins").num_columns(2).show(ui, |ui| {
                    let names: Vec<String> = self.skins.skins.keys().cloned().collect();
                    for role in SkinRole::ALL {
                        ui.label(role.label());
                        let slot = self.skins.defaults.slot_mut(role);
                        egui::ComboBox::from_id_salt(("default_skin", role))
                            .selected_text(slot.clone().unwrap_or_else(|| String::from("없음 — 색만")))
                            .show_ui(ui, |ui| {
                                ui.selectable_value(slot, None, "없음 — 색만");
                                for n in &names {
                                    ui.selectable_value(slot, Some(n.clone()), n);
                                }
                            });
                        ui.end_row();
                    }
                });
                ui.separator();
                self.skin_list(ui);
                ui.separator();
                self.skin_generator(ui);
                ui.separator();
                self.skin_ai(ui);
            });
        // 스킨을 만들며 고른 위젯에 입혔으면 그 화면 변경도 같은 한 스텝으로 되돌린다
        if (self.skins != before || self.screen != screen_before)
            && let Some(screen) = screen_before
        {
            self.history.push((screen, self.scale, self.style, before));
            self.trim_history();
        }
    }

    /// 스킨 목록과 고른 스킨의 칸들.
    fn skin_list(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label("스킨");
            for name in self.skins.skins.keys() {
                let on = self.skin_pick.as_deref() == Some(name.as_str());
                if ui.selectable_label(on, name).clicked() {
                    self.skin_pick = Some(name.clone());
                }
            }
            if self.skins.skins.is_empty() {
                ui.weak("아직 없음 — 아래에서 만든다");
            }
        });
        let Some(name) = self.skin_pick.clone() else {
            return;
        };
        let images = self.images.clone();
        let mut delete = false;
        let mut copy = false;
        if let Some(skin) = self.skins.skins.get_mut(&name) {
            ui.horizontal(|ui| {
                ui.strong(&name);
                copy = ui.small_button("복제").clicked();
                delete = ui.small_button("삭제").clicked();
            });
            egui::Grid::new(("skin_slots", name.clone()))
                .num_columns(2)
                .show(ui, |ui| {
                    for (label, slot) in [
                        ("기본 (normal)", &mut skin.normal),
                        ("마우스 올림 (hover)", &mut skin.hover),
                        ("눌림 (press)", &mut skin.press),
                        ("못 누름 (disabled)", &mut skin.disabled),
                        ("고름 (selected)", &mut skin.selected),
                        ("막대 채움 (fill)", &mut skin.fill),
                        ("덮는 테두리 (frame)", &mut skin.frame),
                    ] {
                        ui.label(label);
                        skin_image_fields(ui, (&name, label), slot, &images);
                        ui.end_row();
                    }
                    ui.label("글자 색");
                    opt_color(ui, &mut skin.text);
                    ui.end_row();
                    ui.label("글자 색 (올림)");
                    opt_color(ui, &mut skin.text_hover);
                    ui.end_row();
                    ui.label("채움 여백 (왼·위·오른·아래)");
                    ui.horizontal(|ui| {
                        let i = &mut skin.fill_inset;
                        for v in [&mut i.0, &mut i.1, &mut i.2, &mut i.3] {
                            ui.add(egui::DragValue::new(v).range(0..=64));
                        }
                    });
                    ui.end_row();
                    ui.label("채움에 막대 색 곱하기");
                    ui.checkbox(&mut skin.tint_fill, "흰 채움 하나를 여러 막대가 같이 쓸 때");
                    ui.end_row();
                });
        }
        if copy && let Some(skin) = self.skins.skins.get(&name).cloned() {
            let new = unique_name(&self.skins, &format!("{name}_copy"));
            self.skins.skins.insert(new.clone(), skin);
            self.skin_pick = Some(new);
        }
        if delete {
            self.skins.skins.remove(&name);
            for role in SkinRole::ALL {
                let slot = self.skins.defaults.slot_mut(role);
                if slot.as_deref() == Some(name.as_str()) {
                    *slot = None;
                }
            }
            self.skin_pick = None;
        }
    }

    /// 내장 생성기 — 모양·색을 골라 그 역할의 상태 그림을 그리고 스킨을 만든다.
    fn skin_generator(&mut self, ui: &mut egui::Ui) {
        ui.strong("그림 만들기 — 내장 생성기");
        let spec = &mut self.gen_spec;
        egui::Grid::new("skin_gen").num_columns(2).show(ui, |ui| {
            ui.label("이름");
            ui.text_edit_singleline(&mut self.gen_name);
            ui.end_row();
            ui.label("역할");
            role_combo(ui, "gen_role", &mut spec.role);
            ui.end_row();
            ui.label("모양");
            egui::ComboBox::from_id_salt("gen_shape")
                .selected_text(spec.shape.label())
                .show_ui(ui, |ui| {
                    for s in Shape::ALL {
                        ui.selectable_value(&mut spec.shape, s, s.label());
                    }
                });
            ui.end_row();
            for (label, c) in [
                ("바탕색", &mut spec.base),
                ("테두리색", &mut spec.edge),
                ("강조색 (채움·장식)", &mut spec.accent),
            ] {
                ui.label(label);
                let mut v = [c[0], c[1], c[2], 1.0];
                color_edit(ui, &mut v);
                *c = [v[0], v[1], v[2]];
                ui.end_row();
            }
            ui.label("광택");
            ui.checkbox(&mut spec.gloss, "위쪽 반에 유리 광택");
            ui.end_row();
        });
        if ui.button("만들기 — 고른 위젯에 바로 입힌다").clicked() {
            let base = if self.gen_name.trim().is_empty() {
                format!("{:?}", self.gen_spec.role).to_lowercase()
            } else {
                self.gen_name.trim().to_owned()
            };
            let name = unique_name(&self.skins, &base);
            let path = crate::ui_skin::fresh_path("assets/ui/skins", &name);
            match crate::ui_skin::generate(&self.gen_spec, &path)
                .and_then(|(png, skin)| crate::ui_skin::write_image(&path, &png).map(|()| skin))
            {
                Ok(skin) => {
                    let role = self.gen_spec.role;
                    self.add_skin(name, skin, role, &path);
                }
                Err(e) => self.status = Some((true, format!("그림을 만들지 못했습니다 — {e}"))),
            }
        }
    }

    /// 생성형 이미지 — 프롬프트를 사용자가 정한 명령에 넘겨 그림 한 장을 받고, 그것으로 스킨을 만든다.
    fn skin_ai(&mut self, ui: &mut egui::Ui) {
        ui.strong("그림 만들기 — 생성형 이미지");
        let Some(cmd) = crate::ui_skin::imagegen_command() else {
            ui.weak("명령이 없습니다 — 환경 변수 NEXUS_IMAGEGEN_CMD (또는 WORLDCANVAS_IMAGEGEN_CMD)에 생성 명령을 적고 에디터를 다시 켠다. {prompt_file} = 프롬프트 파일, {out} = 써야 할 PNG. API 키는 그 명령이 읽는다.");
            return;
        };
        let role = self.ai_role.get_or_insert(SkinRole::Button);
        egui::Grid::new("skin_ai").num_columns(2).show(ui, |ui| {
            ui.label("이름");
            ui.text_edit_singleline(&mut self.ai_name);
            ui.end_row();
            ui.label("역할");
            role_combo(ui, "ai_role", role);
            ui.end_row();
            ui.label("프롬프트");
            ui.add(
                egui::TextEdit::multiline(&mut self.ai_prompt)
                    .desired_rows(3)
                    .hint_text("예: 금테를 두른 붉은 가죽 판타지 버튼"),
            );
            ui.end_row();
        });
        ui.weak(
            "역할에 맞는 꼬리말(9-slice 로 늘리기 좋은 그림, 글자 없음)이 프롬프트 뒤에 붙는다.",
        );
        let running = self.job.is_some();
        if running {
            let secs = self
                .job
                .as_ref()
                .map_or(0, |j| j.started.elapsed().as_secs());
            ui.label(format!("생성 중… {secs}초"));
        }
        if ui
            .add_enabled(
                !running && !self.ai_prompt.trim().is_empty(),
                egui::Button::new("생성"),
            )
            .clicked()
        {
            let role = self.ai_role.unwrap_or(SkinRole::Button);
            let base = if self.ai_name.trim().is_empty() {
                String::from("gen")
            } else {
                self.ai_name.trim().to_owned()
            };
            let name = unique_name(&self.skins, &base);
            let out = crate::ui_skin::fresh_path("assets/ui/generated", &name);
            match GenJob::start(&cmd, self.ai_prompt.trim(), role, &name, out) {
                Ok(job) => self.job = Some(job),
                Err(e) => self.status = Some((true, format!("생성을 시작하지 못했습니다 — {e}"))),
            }
        }
    }

    /// 돌고 있는 생성 명령이 끝났나 — 끝났으면 그 그림으로 스킨을 만든다.
    fn poll_job(&mut self, ui: &egui::Ui) {
        let Some(job) = &self.job else {
            return;
        };
        let Some(result) = job.poll() else {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(250));
            return;
        };
        let job = self.job.take().expect("위에서 확인");
        match result.and_then(|()| {
            let bytes = std::fs::read(&job.out).map_err(|e| e.to_string())?;
            let img = nexus_assets::Image::decode_png(&bytes).map_err(|e| e.to_string())?;
            Ok((img.width(), img.height()))
        }) {
            Ok(size) => {
                let skin = crate::ui_skin::skin_from_picture(job.role, &job.out, size);
                self.add_skin(job.name.clone(), skin, job.role, &job.out);
            }
            Err(e) => self.status = Some((true, format!("생성 실패 — {e}"))),
        }
    }

    /// 만든 스킨을 표에 넣고 고른다. 고른 위젯이 그 역할이면 바로 입힌다(되돌리기 한 스텝).
    fn add_skin(&mut self, name: String, skin: Skin, role: SkinRole, path: &str) {
        self.skins.skins.insert(name.clone(), skin);
        self.skin_pick = Some(name.clone());
        let mut applied = false;
        if let Some(id) = self.selected.clone()
            && let Some(screen) = self.screen.as_mut()
            && let Some(w) = find_mut(&mut screen.widgets, &id)
            && crate::screen::skin_role(&w.kind) == Some(role)
        {
            w.skin = Some(name.clone());
            applied = true;
        }
        self.images.push(path.to_owned());
        self.status = Some((
            false,
            if applied {
                format!(
                    "스킨 '{name}' — {path} 를 만들어 고른 위젯에 입혔습니다 (저장하면 테마에 남는다)"
                )
            } else {
                format!("스킨 '{name}' — {path} 를 만들었습니다. 위젯의 「스킨」에서 고른다")
            },
        ));
    }

    fn footer(&mut self, ui: &mut egui::Ui) {
        let before_scale = self.scale;
        ui.horizontal(|ui| {
            ui.label("UI 배율");
            ui.add(
                egui::DragValue::new(&mut self.scale)
                    .speed(1.0)
                    .range(1..=6),
            );
            ui.weak("정수만 — 픽셀이 뭉개지지 않게 (테마 전체에 적용)");
        });
        if self.scale != before_scale
            && let Some(screen) = self.screen.clone()
        {
            self.history
                .push((screen, before_scale, self.style, self.skins.clone()));
            self.trim_history();
        }
        self.theme_style(ui);
        self.theme_skins(ui);

        ui.horizontal(|ui| {
            let label = if self.is_dirty() {
                "저장 *"
            } else {
                "저장"
            };
            if ui.button(label).clicked() {
                self.save();
            }
            if ui
                .add_enabled(!self.history.is_empty(), egui::Button::new("되돌리기"))
                .clicked()
                && let Some((screen, scale, style, skins)) = self.history.pop()
            {
                self.screen = Some(screen);
                self.scale = scale;
                self.style = style;
                self.skins = skins;
            }
            if ui
                .add_enabled(self.is_dirty(), egui::Button::new("원래대로"))
                .clicked()
            {
                self.remember();
                self.screen = self.saved.clone();
                self.scale = self.saved_scale;
                self.style = self.saved_style;
                self.skins = self.saved_skins.clone();
            }
        });

        if let Some((error, message)) = &self.status {
            let text = egui::RichText::new(message);
            if *error {
                ui.colored_label(egui::Color32::from_rgb(240, 110, 100), text);
            } else {
                ui.weak(text);
            }
        }
    }

    /// 새 화면을 만든다 — 파일은 저장할 때 생긴다.
    fn create_screen(&mut self) {
        let id = self.new_screen.trim().to_ascii_lowercase();
        if !crate::screen::valid_screen_id(&id) {
            self.status = Some((
                true,
                String::from("화면 번호는 영문 소문자·숫자·_·- 만 (파일 이름이 됩니다)"),
            ));
            return;
        }
        if crate::screen::screen_path(&id).exists() {
            self.status = Some((true, format!("ui/{id}.ui.ron 이 이미 있습니다")));
            return;
        }
        if self.is_dirty() {
            self.status = Some((true, format!("'{}' 를 먼저 저장하세요", self.current)));
            return;
        }
        self.current = id.clone();
        self.screen = Some(ScreenFile::new(&id));
        // 새 화면은 아직 파일이 없으므로 "저장 안 됨" 으로 시작한다.
        self.saved = None;
        self.history.clear();
        self.selected = None;
        self.new_screen.clear();
        self.status = Some((false, format!("새 화면 '{id}' — 저장하면 파일이 생깁니다")));
    }

    /// 새 위젯을 넣는다. 고른 위젯이 있으면 그 **자식**으로.
    fn add(&mut self, kind: WidgetKind) {
        let name = self.new_widget.trim().to_owned();
        let Some(screen) = self.screen.as_ref() else {
            return;
        };
        if name.is_empty() {
            return;
        }
        if find(&screen.widgets, &name).is_some() {
            self.status = Some((true, format!("'{name}' 이름이 이미 있습니다")));
            return;
        }
        self.remember();
        let widget = Widget::new(&name, kind);
        let parent = self.selected.clone();
        let screen = self.screen.as_mut().expect("위에서 확인했다");
        insert_into(&mut screen.widgets, parent.as_deref(), widget);
        self.selected = Some(name);
        self.new_widget.clear();
    }

    /// 이름을 바꾼다 — 겹치면 무시한다 (글자를 지우는 도중에 경고가 깜빡이지 않게).
    fn rename(&mut self, id: &str, name: &str) {
        let Some(screen) = self.screen.as_ref() else {
            return;
        };
        let taken = name != id && find(&screen.widgets, name).is_some();
        if taken || name.trim().is_empty() {
            return;
        }
        self.remember();
        if let Some(screen) = self.screen.as_mut()
            && let Some(w) = find_mut(&mut screen.widgets, id)
        {
            w.id = name.to_owned();
        }
        self.selected = Some(name.to_owned());
    }

    /// 부모를 바꾼다. 자기 자손 밑으로는 넣을 수 없다.
    fn reparent(&mut self, id: &str, parent: Option<&str>) {
        if parent == Some(id) {
            return;
        }
        let Some(screen) = self.screen.as_ref() else {
            return;
        };
        let Some(sub) = find(&screen.widgets, id) else {
            return;
        };
        if let Some(parent) = parent
            && find(&sub.children, parent).is_some()
        {
            self.status = Some((true, String::from("자기 자손을 부모로 삼을 수 없습니다")));
            return;
        }
        self.remember();
        let screen = self.screen.as_mut().expect("위에서 확인했다");
        if let Some(sub) = take(&mut screen.widgets, id) {
            insert_into(&mut screen.widgets, parent, sub);
        }
    }

    /// 형제 사이 순서를 바꾼다 — 뒤가 위에 그려진다.
    fn reorder(&mut self, id: &str, by: i32) {
        let Some(screen) = self.screen.as_ref() else {
            return;
        };
        let parent = parent_of(&screen.widgets, id);
        self.remember();
        let screen = self.screen.as_mut().expect("위에서 확인했다");
        let list = match parent.as_deref() {
            Some(p) => match find_mut(&mut screen.widgets, p) {
                Some(w) => &mut w.children,
                None => return,
            },
            None => &mut screen.widgets,
        };
        let Some(i) = list.iter().position(|w| w.id == id) else {
            return;
        };
        let target = i as i32 + by;
        if target < 0 || target as usize >= list.len() {
            self.history.pop(); // 아무것도 안 바뀌었으면 기록도 남기지 않는다
            return;
        }
        list.swap(i, target as usize);
    }

    /// 지금 상태를 파일에 저장한다. **저장 전에 다시 읽어 검증**한다.
    pub(crate) fn save(&mut self) {
        let Some(screen) = self.screen.clone() else {
            self.status = Some((true, String::from("저장할 화면이 없습니다")));
            return;
        };
        if !crate::screen::valid_screen_id(&self.current) {
            self.status = Some((
                true,
                format!("'{}' 는 파일 이름이 될 수 없습니다", self.current),
            ));
            return;
        }
        let text = crate::screen::to_ron(&screen);
        if let Err(e) = Screens::read_screen(&text) {
            self.status = Some((true, format!("저장하지 않았습니다 — {e}")));
            return;
        }
        let path = crate::screen::screen_path(&self.current);
        if let Err(e) = write(&path, &text) {
            self.status = Some((true, e));
            return;
        }
        let scale_note = match self.save_theme() {
            Ok(()) => String::new(),
            Err(e) => format!(" (테마 배율·색은 저장하지 못함 — {e})"),
        };
        self.saved = Some(screen);
        self.saved_scale = self.scale;
        self.saved_style = self.style;
        self.saved_skins = self.skins.clone();
        self.status = Some((false, format!("{} 저장{scale_note}", path.display())));
    }

    /// 테마의 `scale` 줄과 `style` 블록만 갈아 끼운다 — 주석을 지키려고 (화면 파일과 규칙이 다르다).
    fn save_theme(&self) -> Result<(), String> {
        if self.scale == self.saved_scale
            && self.style == self.saved_style
            && self.skins == self.saved_skins
        {
            return Ok(());
        }
        let path = Path::new(crate::screen::THEME_PATH);
        let base = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut text = crate::screen::patch_scale(&base, self.scale)?;
        if self.style != self.saved_style {
            text = crate::screen::patch_style(&text, &self.style)?;
        }
        if self.skins != self.saved_skins {
            text = crate::ui_skin::patch_skins(&text, &self.skins)?;
        }
        Screens::read_theme(&text)?;
        write(path, &text)
    }

    /// 지금 상태를 되돌리기 기록에 넣는다 (바꾸기 **전에** 부른다).
    fn remember(&mut self) {
        if let Some(screen) = self.screen.clone() {
            self.history
                .push((screen, self.scale, self.style, self.skins.clone()));
            self.trim_history();
        }
    }

    fn trim_history(&mut self) {
        if self.history.len() > HISTORY_LIMIT {
            self.history.remove(0);
        }
    }
}

/// 그림 위젯의 항목 — 그림 고르기 · 일부 영역 · 9-slice 두께 · 곱하는 색.
fn image_fields(
    ui: &mut egui::Ui,
    path: &mut String,
    region: &mut Option<(u32, u32, u32, u32)>,
    border: &mut u32,
    tint: &mut (f32, f32, f32, f32),
    images: &[String],
) {
    egui::ComboBox::from_label("그림")
        .width(200.0)
        .selected_text(path.rsplit('/').next().unwrap_or(path).to_owned())
        .show_ui(ui, |ui| {
            for p in images {
                ui.selectable_value(path, p.clone(), p);
            }
        });
    ui.horizontal(|ui| {
        ui.label("경로");
        ui.add(egui::TextEdit::singleline(path).desired_width(200.0));
    });
    let mut part = region.is_some();
    if ui
        .checkbox(&mut part, "그림의 일부만 (픽셀 사각형)")
        .changed()
    {
        *region = part.then_some((0, 0, 32, 32));
    }
    if let Some((x, y, w, h)) = region.as_mut() {
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(x).range(0..=8192).prefix("x "));
            ui.add(egui::DragValue::new(y).range(0..=8192).prefix("y "));
            ui.add(egui::DragValue::new(w).range(1..=8192).prefix("w "));
            ui.add(egui::DragValue::new(h).range(1..=8192).prefix("h "));
        });
    }
    ui.horizontal(|ui| {
        ui.label("9-slice 가장자리");
        ui.add(egui::DragValue::new(border).range(0..=256).suffix(" px"));
    });
    ui.weak("0 = 늘여 그리기. 0 보다 크면 가장자리는 그대로 두고 가운데만 늘린다 (창·배너 틀).");
    let mut rgba = [tint.0, tint.1, tint.2, tint.3];
    ui.horizontal(|ui| {
        ui.label("색 (곱하기)");
        if ui.color_edit_button_rgba_unmultiplied(&mut rgba).changed() {
            *tint = (rgba[0], rgba[1], rgba[2], rgba[3]);
        }
        if ui.small_button("흰색").clicked() {
            *tint = (1.0, 1.0, 1.0, 1.0);
        }
    });
    ui.weak("그림 파일을 바꿨으면 다시 시작해야 보입니다 (새 그림은 곧바로 올라갑니다).");
}

/// 종류마다 다른 항목.
fn kind_fields(
    ui: &mut egui::Ui,
    kind: &mut WidgetKind,
    images: &[String],
    scripts: &[(String, Vec<String>)],
) {
    match kind {
        WidgetKind::Image {
            path,
            region,
            border,
            tint,
        } => image_fields(ui, path, region, border, tint, images),
        WidgetKind::Panel { frame } => {
            ui.checkbox(frame, "창 그림 (끄면 자리만 잡는 투명 그룹)");
        }
        WidgetKind::Fill { color } => {
            let mut rgba = [color.0, color.1, color.2, color.3];
            ui.horizontal(|ui| {
                ui.label("색");
                if ui.color_edit_button_rgba_unmultiplied(&mut rgba).changed() {
                    *color = (rgba[0], rgba[1], rgba[2], rgba[3]);
                }
            });
            ui.weak("알파를 낮추면 뒤가 비친다 — 화면을 어둡게 덮을 때 쓴다.");
        }
        WidgetKind::Text { format } => {
            ui.horizontal(|ui| {
                ui.label("문구");
                ui.add(egui::TextEdit::singleline(format).desired_width(160.0));
            });
            value_picker(ui, format);
            ui.weak("테마에 시스템 폰트(text_font)가 없으면 한글이 보이지 않습니다.");
        }
        WidgetKind::Bar { source, color } => {
            egui::ComboBox::from_label("값")
                .selected_text(source.label())
                .show_ui(ui, |ui| {
                    for s in BarSource::ALL {
                        ui.selectable_value(source, s, s.label());
                    }
                });
            let mut rgb = [color.0, color.1, color.2];
            if ui.color_edit_button_rgb(&mut rgb).changed() {
                *color = (rgb[0], rgb[1], rgb[2]);
            }
        }
        WidgetKind::Items { columns } => {
            ui.horizontal(|ui| {
                ui.label("칸 수");
                ui.add(egui::DragValue::new(columns).speed(1.0).range(1..=20));
            });
        }
        WidgetKind::Paragraph { format } => {
            ui.label("문구 (여러 줄 — 폭에 맞춰 줄을 바꾼다)");
            ui.add(
                egui::TextEdit::multiline(format)
                    .desired_rows(2)
                    .desired_width(220.0),
            );
            value_picker(ui, format);
            ui.weak("넘치는 줄은 그리지 않는다 — 크기를 넉넉히.");
        }
        WidgetKind::List { row_height, source } => {
            ui.horizontal(|ui| {
                ui.label("줄 높이");
                ui.add(egui::DragValue::new(row_height).range(4..=64).suffix(" px"));
            });
            egui::ComboBox::from_label("내용")
                .selected_text(source.label())
                .show_ui(ui, |ui| {
                    for choice in crate::screen::ListSource::ALL {
                        ui.selectable_value(source, choice, choice.label());
                    }
                });
            ui.weak("줄을 누르면 그 줄의 일을 한다 (NPC 쪽 넘기기·벗기·쓰기·단축키 넣기). 넘치는 줄은 그리지 않는다.");
        }
        WidgetKind::Buffs => {
            ui.weak("조작하는 액터에게 걸린 버프를 가로로 그립니다 — 표시 데이터의 색에 남은 초.");
        }
        WidgetKind::ItemGrid {
            columns,
            rows,
            source,
        } => {
            egui::ComboBox::from_label("보는 칸")
                .selected_text(source.label())
                .show_ui(ui, |ui| {
                    for choice in GridSource::ALL {
                        ui.selectable_value(source, choice, choice.label());
                    }
                });
            ui.horizontal(|ui| {
                ui.label("열");
                ui.add(egui::DragValue::new(columns).range(1..=20));
                ui.label("줄");
                ui.add(egui::DragValue::new(rows).range(1..=20));
            });
            ui.weak("보고 있는 가방(「가방 고르기」 버튼)의 칸을 칸 번호대로 그립니다. 오른쪽 막대로 줄을 내립니다.");
            ui.weak("칸을 누르면 소모품은 쓰고 장비는 입습니다. 칸 크기는 위젯 크기에 맞춥니다.");
        }
        WidgetKind::EquipSlot { slot, index } => {
            egui::ComboBox::from_label("자리")
                .selected_text(slot.label())
                .show_ui(ui, |ui| {
                    for choice in SlotName::FIXED {
                        ui.selectable_value(slot, choice, choice.label());
                    }
                    for k in 1..=3 {
                        let a = SlotName::Accessory(k);
                        ui.selectable_value(slot, a, a.label());
                    }
                });
            ui.horizontal(|ui| {
                ui.label("같은 자리의 칸");
                ui.add(egui::DragValue::new(index).range(0..=7));
            });
            ui.weak("입은 아이템을 그리고, 누르면 벗습니다. 장비창 모양은 이 칸들을 어디에 두느냐입니다.");
        }
        WidgetKind::PlayerPreview => {
            ui.weak("플레이 중인 캐릭터의 지금 모습(앞모습, 입은 장비까지) — 장비창 가운데.");
        }
        WidgetKind::RecipeIcon => {
            ui.weak("제작 창에서 고른 레시피의 결과물 아이콘을 크게 그립니다.");
        }
        WidgetKind::Part { screen } => {
            ui.horizontal(|ui| {
                ui.label("부품 화면");
                ui.text_edit_singleline(screen);
            });
            ui.weak("ui/parts/<이름>.ui.ron 을 \"parts/<이름>\" 으로. 그 화면의 위젯들이 이 사각형 안에 그려지고, 원본을 고치면 쓰는 곳이 모두 바뀝니다.");
        }
        WidgetKind::Minimap { range } => {
            ui.horizontal(|ui| {
                ui.label("보이는 거리 (m)");
                ui.add(egui::DragValue::new(range).speed(0.5).range(5.0..=200.0));
            });
            ui.weak("플레이어 둘레를 정사각형에 담습니다. 점 색은 테마 색의 미니맵 칸.");
        }
        WidgetKind::PickedIcon { source } => {
            egui::ComboBox::from_label("보는 칸")
                .selected_text(source.label())
                .show_ui(ui, |ui| {
                    for choice in [GridSource::Skills, GridSource::Traits] {
                        ui.selectable_value(source, choice, choice.label());
                    }
                });
            ui.weak("스킬창·특성창의 칸 격자에서 고른 것의 아이콘을 크게 그립니다.");
        }
        WidgetKind::CharacterPreview => {
            ui.weak(
                "캐릭터 만들기 창에서 고르는 중인 외형을 남·동·북·서로 그립니다 (제자리 걷기).",
            );
            ui.weak("칸에 들어가는 가장 큰 정수 배율로 그립니다 — 칸을 키우면 커집니다.");
        }
        WidgetKind::Skills => {
            ui.weak("조작하는 액터의 단축키 스킬(액터 편집기의 \"단축키 스킬\")을 1번 키부터 가로로 그립니다.");
            ui.weak("쿨타임이 남은 만큼 어둡게 덮이고, MP 가 모자라면 흐려집니다.");
            ui.weak("플레이 중에 칸을 누르면 그 스킬을 씁니다.");
        }
        WidgetKind::Button { label, action } => {
            ui.horizontal(|ui| {
                ui.label("글자");
                ui.add(egui::TextEdit::singleline(label).desired_width(120.0));
            });
            let choices = [
                Action::OpenScreen(String::from("settings")),
                Action::Close,
                Action::OpenLevel(String::from(SAMPLE_LEVEL)),
                Action::OpenStartLevel,
                Action::Resume,
                Action::Quit,
                Action::Script {
                    path: scripts
                        .first()
                        .map_or_else(|| String::from("scripts/ui/pause.rhai"), |(p, _)| p.clone()),
                    call: String::new(),
                },
                Action::Skill(1),
                Action::NpcBack,
                Action::NewGame {
                    class: 1,
                    level: String::from(SAMPLE_LEVEL),
                },
                Action::Customize {
                    class: 1,
                    level: String::from(SAMPLE_LEVEL),
                },
                Action::Look {
                    part: String::from("hair"),
                    step: 1,
                },
                Action::Begin,
                Action::BagTab(crate::screen::BagTab::Consumable),
                Action::Craft,
                Action::CraftTimes(5),
                Action::HandCraft,
                Action::None,
            ];
            egui::ComboBox::from_label("동작")
                .selected_text(action.label())
                .show_ui(ui, |ui| {
                    for choice in choices {
                        let same =
                            std::mem::discriminant(&choice) == std::mem::discriminant(action);
                        if ui.selectable_label(same, choice.label()).clicked() {
                            *action = choice;
                        }
                    }
                });
            match action {
                Action::OpenScreen(target) => {
                    ui.horizontal(|ui| {
                        ui.label("화면 번호");
                        ui.add(egui::TextEdit::singleline(target).desired_width(120.0));
                    });
                }
                Action::OpenLevel(target) => {
                    ui.horizontal(|ui| {
                        ui.label("레벨 번호");
                        ui.add(egui::TextEdit::singleline(target).desired_width(120.0));
                    });
                }
                Action::Customize { class, level } => {
                    ui.horizontal(|ui| {
                        ui.label("직업 번호");
                        ui.add(egui::DragValue::new(class).range(1..=u32::MAX));
                    });
                    ui.horizontal(|ui| {
                        ui.label("레벨 번호");
                        ui.add(egui::TextEdit::singleline(level).desired_width(120.0));
                    });
                    ui.weak("그 직업으로 캐릭터 만들기 창(ui/customize)을 연다 — 「만든 캐릭터로 시작」이 레벨을 연다.");
                }
                Action::Look { part, step } => {
                    ui.horizontal(|ui| {
                        ui.label("줄");
                        ui.add(egui::TextEdit::singleline(part).desired_width(120.0));
                    });
                    ui.horizontal(|ui| {
                        ui.label("칸 수");
                        ui.add(egui::DragValue::new(step).range(-9..=9));
                    });
                    ui.weak("template · skin · random · 분류(eyes face hair hair_back facial top bottom shoes hat cape) · 분류_color · feature_color");
                }
                Action::NewGame { class, level } => {
                    ui.horizontal(|ui| {
                        ui.label("직업 번호");
                        ui.add(egui::DragValue::new(class).range(1..=u32::MAX));
                    });
                    ui.horizontal(|ui| {
                        ui.label("레벨 번호");
                        ui.add(egui::TextEdit::singleline(level).desired_width(120.0));
                    });
                    ui.weak("그 직업으로 새로 시작해 레벨을 연다 — 저장 칸은 이어 하지 않는다.");
                }
                Action::BagTab(tab) => {
                    for t in [
                        crate::screen::BagTab::Consumable,
                        crate::screen::BagTab::Equipment,
                    ] {
                        ui.radio_value(tab, t, t.label());
                    }
                    ui.weak("인벤토리 칸 창이 볼 가방을 바꾼다 — 탭 버튼.");
                }
                Action::Skill(key) => {
                    ui.horizontal(|ui| {
                        ui.label("숫자키");
                        ui.add(egui::DragValue::new(key).range(1..=9));
                    });
                    ui.weak("조작하는 액터의 그 번호 단축키 스킬을 쓴다 (숫자키와 같다).");
                }
                Action::Script { path, call } => {
                    egui::ComboBox::from_label("스크립트")
                        .selected_text(path.as_str())
                        .show_ui(ui, |ui| {
                            for (p, _) in scripts {
                                ui.selectable_value(path, p.clone(), p);
                            }
                        });
                    ui.horizontal(|ui| {
                        ui.label("함수");
                        ui.add(egui::TextEdit::singleline(call).desired_width(120.0));
                    });
                    // 그 스크립트의 인자 없는 함수 — 눌러서 고른다.
                    match scripts.iter().find(|(p, _)| p == path) {
                        Some((_, funcs)) if !funcs.is_empty() => {
                            ui.horizontal_wrapped(|ui| {
                                for f in funcs {
                                    if ui.selectable_label(call == f, f).clicked() {
                                        call.clone_from(f);
                                    }
                                }
                            });
                        }
                        _ => {
                            ui.weak(
                                "이 스크립트에서 버튼이 부를 함수(인자 없음)를 찾지 못했습니다.",
                            );
                        }
                    }
                    ui.weak("스크립트는 누를 때마다 다시 읽는다 — 스크립트 편집기에서 저장하면 바로 적용된다.");
                }
                _ => {}
            }
        }
    }
}

/// 버튼이 부를 수 있는 스크립트 — `data/scripts` 의 `.rhai` 와 그 안의 인자 없는 함수.
/// 컴파일이 안 되는 파일은 함수 목록이 비어 있다 (고를 수는 있다 — 고치는 중일 수 있으므로).
/// 화면이 열릴 때 부를 스크립트 — 켜면 버튼 스크립트처럼 파일과 함수를 고른다.
fn on_open_fields(
    ui: &mut egui::Ui,
    hook: &mut Option<crate::screen::ScriptCall>,
    scripts: &[(String, Vec<String>)],
) {
    let mut on = hook.is_some();
    if ui
        .checkbox(&mut on, "열릴 때 스크립트")
        .on_hover_text("화면이 뜰 때마다 이 함수를 부른다 — 버튼 스크립트와 같은 API")
        .changed()
    {
        *hook = on.then(|| crate::screen::ScriptCall {
            path: scripts
                .first()
                .map_or_else(|| String::from("scripts/ui/pause.rhai"), |(p, _)| p.clone()),
            call: String::new(),
        });
    }
    let Some(h) = hook.as_mut() else {
        return;
    };
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt("on-open-script")
            .selected_text(h.path.as_str())
            .show_ui(ui, |ui| {
                for (p, _) in scripts {
                    ui.selectable_value(&mut h.path, p.clone(), p);
                }
            });
        ui.add(egui::TextEdit::singleline(&mut h.call).desired_width(100.0));
    });
    if let Some((_, funcs)) = scripts.iter().find(|(p, _)| *p == h.path) {
        ui.horizontal_wrapped(|ui| {
            for f in funcs {
                if ui.selectable_label(h.call == *f, f).clicked() {
                    h.call.clone_from(f);
                }
            }
        });
    }
}

fn button_scripts() -> Vec<(String, Vec<String>)> {
    let dir = Path::new(crate::game_data::DATA_DIR).join(crate::script_editor::SCRIPT_DIR);
    crate::script_editor::list(&dir)
        .into_iter()
        .map(|path| {
            let funcs = crate::game_data::read_script(&path)
                .ok()
                .flatten()
                .and_then(|src| nexus_script::UiScript::compile(&path, &src).ok())
                .map(|s| s.functions())
                .unwrap_or_default();
            (path, funcs)
        })
        .collect()
}

/// 오른쪽 아래 크기 조절 손잡이.
fn handle_rect(r: Rect) -> Rect {
    Rect::new(
        r.x + r.w - HANDLE_PX * 0.5,
        r.y + r.h - HANDLE_PX * 0.5,
        HANDLE_PX,
        HANDLE_PX,
    )
}

/// 사각형이 화면 안에 있는지 — 위젯을 화면 밖으로 밀어 놨는지 보는 데 쓴다.
fn inside(r: Rect, viewport: (f32, f32)) -> bool {
    r.x >= 0.0 && r.y >= 0.0 && r.x + r.w <= viewport.0 && r.y + r.h <= viewport.1
}

// ─────────────────────────────────────────────────────────────────────────────
// 트리 조작 — 이름으로 찾고, 떼어내고, 붙인다
// ─────────────────────────────────────────────────────────────────────────────

/// 이름으로 찾는다 (자식까지).
fn find<'a>(widgets: &'a [Widget], id: &str) -> Option<&'a Widget> {
    for w in widgets {
        if w.id == id {
            return Some(w);
        }
        if let Some(found) = find(&w.children, id) {
            return Some(found);
        }
    }
    None
}

fn find_mut<'a>(widgets: &'a mut [Widget], id: &str) -> Option<&'a mut Widget> {
    for w in widgets.iter_mut() {
        if w.id == id {
            return Some(w);
        }
        if let Some(found) = find_mut(&mut w.children, id) {
            return Some(found);
        }
    }
    None
}

/// 떼어낸다 — 자식까지 통째로. 삭제·부모 바꾸기가 쓴다.
fn take(widgets: &mut Vec<Widget>, id: &str) -> Option<Widget> {
    if let Some(i) = widgets.iter().position(|w| w.id == id) {
        return Some(widgets.remove(i));
    }
    for w in widgets.iter_mut() {
        if let Some(found) = take(&mut w.children, id) {
            return Some(found);
        }
    }
    None
}

/// 넣는다 — `parent` 가 `None` 이면 최상위 맨 뒤(가장 위에 그려짐)에.
fn insert_into(widgets: &mut Vec<Widget>, parent: Option<&str>, widget: Widget) -> bool {
    match parent {
        None => {
            widgets.push(widget);
            true
        }
        Some(parent) => match find_mut(widgets, parent) {
            Some(w) => {
                w.children.push(widget);
                true
            }
            None => {
                widgets.push(widget);
                true
            }
        },
    }
}

/// `(이름, 깊이, 종류)` 를 그리는 순서대로.
fn ids_with_depth(widgets: &[Widget]) -> Vec<(String, usize, &'static str)> {
    fn walk(widgets: &[Widget], depth: usize, out: &mut Vec<(String, usize, &'static str)>) {
        for w in widgets {
            out.push((w.id.clone(), depth, w.kind.label()));
            walk(&w.children, depth + 1, out);
        }
    }
    let mut out = Vec::new();
    walk(widgets, 0, &mut out);
    out
}

/// 부모 이름 — 최상위면 `None`.
fn parent_of(widgets: &[Widget], id: &str) -> Option<String> {
    for w in widgets {
        if w.children.iter().any(|c| c.id == id) {
            return Some(w.id.clone());
        }
        if let Some(found) = parent_of(&w.children, id) {
            return Some(found);
        }
    }
    None
}

/// 부모로 고를 수 있는 위젯 — 자기 자신과 자손은 뺀다.
fn parent_choices(widgets: &[Widget], id: &str) -> Vec<String> {
    let sub = find(widgets, id);
    ids_with_depth(widgets)
        .into_iter()
        .map(|(name, _, _)| name)
        .filter(|name| name != id && sub.is_none_or(|sub| find(&sub.children, name).is_none()))
        .collect()
}

/// 임시 파일에 쓴 뒤 이름 바꾸기 — 도중에 멈춰도 원래 파일이 반쯤 덮이지 않는다.
fn write(path: &Path, text: &str) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("{}: {e}", path.display());
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(fail)?;
    }
    let tmp = path.with_extension("ron.tmp");
    std::fs::write(&tmp, text).map_err(fail)?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        fail(e)
    })
}

/// 값 넣기 (UI 2단계) — 값 이름을 외우지 않고 묶음별 목록에서 골라 문구 끝에 `{이름}` 을 붙인다.
/// 문구에 모르는 값 이름이 있으면 그 자리에서 빨갛게 알린다 (저장할 때도 거부된다).
fn value_picker(ui: &mut egui::Ui, format: &mut String) {
    let mut groups: Vec<(&'static str, Vec<(&'static str, String)>)> = Vec::new();
    for name in crate::screen::PLACEHOLDERS {
        let (group, label) = crate::screen::placeholder_label(name);
        match groups.iter_mut().find(|(g, _)| *g == group) {
            Some((_, list)) => list.push((name, label)),
            None => groups.push((group, vec![(name, label)])),
        }
    }
    egui::ComboBox::from_id_salt("value_picker")
        .selected_text("값 넣기…")
        .height(360.0)
        .show_ui(ui, |ui| {
            for (group, list) in &groups {
                ui.label(egui::RichText::new(*group).strong());
                for (name, label) in list {
                    if ui
                        .selectable_label(false, format!("  {label}   {{{name}}}"))
                        .clicked()
                    {
                        format.push_str(&format!("{{{name}}}"));
                    }
                }
            }
        });
    // 모르는 값 이름 — 저장 검사와 같은 규칙
    let unknown: Vec<String> = format
        .split('{')
        .skip(1)
        .filter_map(|s| s.split_once('}').map(|(n, _)| n.to_owned()))
        .filter(|n| !crate::screen::PLACEHOLDERS.contains(&n.as_str()))
        .collect();
    if !unknown.is_empty() {
        ui.colored_label(
            egui::Color32::from_rgb(240, 110, 100),
            format!("모르는 값: {}", unknown.join(", ")),
        );
    }
}

/// 색 하나 고르기 — 파일 값이 sRGB 0~1 이라 egui 의 sRGB 바이트 단추로 정확히 오간다.
/// 스킨 그림 한 칸 — 켜기·그림 고르기·영역·9-slice 가장자리·화면 가장자리.
fn skin_image_fields(
    ui: &mut egui::Ui,
    id: (&str, &str),
    slot: &mut Option<SkinImage>,
    images: &[String],
) {
    ui.vertical(|ui| {
        let mut on = slot.is_some();
        if ui.checkbox(&mut on, "쓰기").changed() {
            *slot = on.then(|| SkinImage {
                image: images.first().cloned().unwrap_or_default(),
                region: None,
                border: 0,
                edge: None,
            });
        }
        let Some(img) = slot.as_mut() else {
            return;
        };
        egui::ComboBox::from_id_salt(("skin_img", id.0, id.1))
            .selected_text(img.image.clone())
            .width(220.0)
            .show_ui(ui, |ui| {
                for p in images {
                    ui.selectable_value(&mut img.image, p.clone(), p);
                }
            });
        ui.horizontal(|ui| {
            let mut has = img.region.is_some();
            if ui.checkbox(&mut has, "영역").changed() {
                img.region = has.then_some((0, 0, 32, 32));
            }
            if let Some(r) = img.region.as_mut() {
                for v in [&mut r.0, &mut r.1, &mut r.2, &mut r.3] {
                    ui.add(egui::DragValue::new(v).range(0..=4096));
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("가장자리");
            ui.add(egui::DragValue::new(&mut img.border).range(0..=512));
            let mut has = img.edge.is_some();
            if ui.checkbox(&mut has, "화면에서").changed() {
                img.edge = has.then_some(img.border.clamp(1, 16));
            }
            if let Some(e) = img.edge.as_mut() {
                ui.add(egui::DragValue::new(e).range(1..=64));
            }
        });
    });
}

/// 켜고 끄는 색.
fn opt_color(ui: &mut egui::Ui, v: &mut Option<[f32; 4]>) {
    ui.horizontal(|ui| {
        let mut on = v.is_some();
        if ui.checkbox(&mut on, "").changed() {
            *v = on.then_some([1.0; 4]);
        }
        match v {
            Some(c) => color_edit(ui, c),
            None => {
                ui.weak("테마");
            }
        }
    });
}

fn role_combo(ui: &mut egui::Ui, id: &str, role: &mut SkinRole) {
    egui::ComboBox::from_id_salt(id)
        .selected_text(role.label())
        .show_ui(ui, |ui| {
            for r in SkinRole::ALL {
                ui.selectable_value(role, r, r.label());
            }
        });
}

/// 겹치지 않는 스킨 이름 — `gold`, `gold_2`, …
fn unique_name(set: &SkinSet, base: &str) -> String {
    let base: String = base
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let base = if base.is_empty() {
        String::from("skin")
    } else {
        base
    };
    if !set.skins.contains_key(&base) {
        return base;
    }
    (2..)
        .map(|n| format!("{base}_{n}"))
        .find(|n| !set.skins.contains_key(n))
        .unwrap_or(base)
}

fn color_edit(ui: &mut egui::Ui, v: &mut [f32; 4]) {
    let to = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    let mut bytes = [to(v[0]), to(v[1]), to(v[2]), to(v[3])];
    if ui
        .color_edit_button_srgba_unmultiplied(&mut bytes)
        .changed()
    {
        *v = bytes.map(|b| f32::from(b) / 255.0);
    }
}

/// 위젯 덮어쓰기를 켤 때의 처음 색 — 지금 테마 색.
fn theme_default(theme: &Style, key: &str) -> [f32; 4] {
    match key {
        "text" => theme.text,
        "back" => theme.button_back,
        "edge" => theme.button_edge,
        "hover" => theme.button_hover,
        _ => theme.button_press,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor(widgets: Vec<Widget>) -> ScreenEditor {
        let screen = ScreenFile {
            version: 1,
            name: String::from("x"),
            on_open: None,
            transition: None,
            widgets,
        };
        ScreenEditor {
            open: true,
            current: String::from("test"),
            screen: Some(screen.clone()),
            saved: Some(screen),
            scale: 2,
            saved_scale: 2,
            ..ScreenEditor::default()
        }
    }

    fn bar(id: &str) -> Widget {
        Widget {
            size: Some((110, 9)),
            ..Widget::new(
                id,
                WidgetKind::Bar {
                    source: BarSource::Hp,
                    color: (0.85, 0.25, 0.25),
                },
            )
        }
    }

    fn panel(id: &str, children: Vec<Widget>) -> Widget {
        Widget {
            children,
            ..Widget::new(id, WidgetKind::Panel { frame: true })
        }
    }

    fn tree_of(ed: &ScreenEditor) -> Vec<(String, usize)> {
        ids_with_depth(&ed.screen.as_ref().unwrap().widgets)
            .into_iter()
            .map(|(id, depth, _)| (id, depth))
            .collect()
    }

    #[test]
    fn nudging_moves_the_selected_widget_and_can_be_undone() {
        let mut ed = editor(vec![bar("hp")]);
        ed.select("hp");
        ed.nudge((4, -8));
        let w = find(&ed.screen.as_ref().unwrap().widgets, "hp").unwrap();
        assert_eq!(w.pos, (4, -8));
        assert!(ed.is_dirty(), "저장 안 됨 표시");

        let (screen, scale, _, _) = ed.history.pop().unwrap();
        ed.screen = Some(screen);
        ed.scale = scale;
        assert!(!ed.is_dirty(), "되돌리면 저장 상태와 같아진다");
    }

    /// 스킨을 만들면 표에 들어가고, 고른 위젯이 그 역할이면 바로 입혀진다. 저장 안 됨으로 표시된다.
    #[test]
    fn a_made_skin_is_added_and_put_on_the_selected_widget() {
        let mut button = Widget::new(
            "ok",
            WidgetKind::Button {
                label: String::from("확인"),
                action: Action::None,
            },
        );
        button.size = Some((40, 16));
        let mut ed = editor(vec![bar("hp"), button]);
        ed.select("ok");
        let (_, skin) =
            crate::ui_skin::generate(&GenSpec::default(), "assets/ui/skins/t.png").unwrap();
        ed.add_skin(
            String::from("gold"),
            skin,
            SkinRole::Button,
            "assets/ui/skins/t.png",
        );
        assert!(ed.skins.skins.contains_key("gold"));
        let w = find(&ed.screen.as_ref().unwrap().widgets, "ok").unwrap();
        assert_eq!(w.skin.as_deref(), Some("gold"));
        assert!(ed.is_dirty());
        // 막대 위젯은 버튼 스킨을 받지 않는다
        ed.select("hp");
        let (_, s2) = crate::ui_skin::generate(&GenSpec::default(), "b.png").unwrap();
        ed.add_skin(String::from("gold_2"), s2, SkinRole::Button, "b.png");
        let hp = find(&ed.screen.as_ref().unwrap().widgets, "hp").unwrap();
        assert_eq!(hp.skin, None);
        assert_eq!(unique_name(&ed.skins, "gold"), "gold_3");
    }

    #[test]
    fn selecting_an_unknown_widget_says_so() {
        let mut ed = editor(vec![bar("hp")]);
        assert!(!ed.select("없는것"));
        assert!(ed.status.as_ref().unwrap().0, "오류로 알린다");
        assert_eq!(ed.selected, None);
    }

    #[test]
    fn a_new_widget_becomes_a_child_of_the_selection() {
        let mut ed = editor(vec![panel("window", vec![])]);
        ed.select("window");
        ed.new_widget = String::from("title");
        ed.add(WidgetKind::Text {
            format: String::from("HP {hp}"),
        });
        assert_eq!(
            tree_of(&ed),
            vec![(String::from("window"), 0), (String::from("title"), 1)]
        );
        assert_eq!(ed.selected.as_deref(), Some("title"), "새 위젯이 골라진다");

        // 이름이 겹치면 늘지 않는다.
        ed.selected = None;
        ed.new_widget = String::from("title");
        ed.add(WidgetKind::Panel { frame: false });
        assert_eq!(tree_of(&ed).len(), 2);
        assert!(ed.status.as_ref().unwrap().0);
    }

    #[test]
    fn deleting_takes_the_children_with_it() {
        let mut ed = editor(vec![
            panel("window", vec![bar("hp"), panel("inner", vec![bar("exp")])]),
            bar("solo"),
        ]);
        let screen = ed.screen.as_mut().unwrap();
        take(&mut screen.widgets, "window");
        assert_eq!(tree_of(&ed), vec![(String::from("solo"), 0)]);
    }

    #[test]
    fn reparenting_refuses_a_descendant_and_can_move_to_the_top() {
        let mut ed = editor(vec![panel("window", vec![panel("inner", vec![bar("hp")])])]);
        ed.reparent("window", Some("inner"));
        assert!(ed.status.as_ref().unwrap().0, "자손을 부모로 삼을 수 없다");
        assert_eq!(tree_of(&ed).len(), 3);

        ed.reparent("hp", None);
        assert_eq!(
            tree_of(&ed),
            vec![
                (String::from("window"), 0),
                (String::from("inner"), 1),
                (String::from("hp"), 0)
            ]
        );
    }

    #[test]
    fn reordering_swaps_siblings_only() {
        let mut ed = editor(vec![bar("a"), bar("b"), bar("c")]);
        ed.reorder("a", 1);
        assert_eq!(
            tree_of(&ed)
                .iter()
                .map(|(id, _)| id.as_str())
                .collect::<Vec<_>>(),
            vec!["b", "a", "c"]
        );
        // 맨 위에서 더 위로 — 아무것도 바뀌지 않고 기록도 남지 않는다.
        let before = ed.history.len();
        ed.reorder("b", -1);
        assert_eq!(ed.history.len(), before);
    }

    #[test]
    fn parent_choices_leave_out_self_and_descendants() {
        let widgets = vec![
            panel("window", vec![panel("inner", vec![bar("hp")])]),
            bar("solo"),
        ];
        assert_eq!(parent_choices(&widgets, "window"), vec!["solo"]);
        assert_eq!(
            parent_choices(&widgets, "hp"),
            vec!["window", "inner", "solo"]
        );
    }

    #[test]
    fn inside_sees_widgets_pushed_off_screen() {
        let viewport = (800.0, 600.0);
        assert!(inside(Rect::new(10.0, 10.0, 100.0, 20.0), viewport));
        assert!(!inside(Rect::new(760.0, 10.0, 100.0, 20.0), viewport));
    }

    #[test]
    fn the_resize_handle_sits_on_the_bottom_right_corner() {
        let r = Rect::new(100.0, 50.0, 200.0, 40.0);
        let h = handle_rect(r);
        assert!(h.contains(Vec2::new(300.0, 90.0)), "모서리 점");
        assert!(!h.contains(Vec2::new(100.0, 50.0)), "왼쪽 위는 아니다");
    }
}
