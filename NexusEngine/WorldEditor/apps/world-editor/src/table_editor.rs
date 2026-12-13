//! 데이터 표 편집기 — 아이템 · 스킬 · 드롭 표 · 상점 · 제작 · 텔레포트를 고친다 (P10, R4-2).
//!
//! ```text
//! ┌ 데이터 표 편집기 ─────────────────────────┐
//! │ [아이템] [스킬] [드롭 표]                   │
//! │ [#501 빨간 포션 ▼]   #502 [이름] [+ 새로]   │
//! │ 이름 [빨간 포션]  색 ■                      │
//! │ 종류 (●소모품 ○장비)  회복 60  최대 겹침 20 │
//! │ [저장] [원래대로]                           │
//! └───────────────────────────────────────────┘
//! ```
//!
//! 액터 편집기와 같은 방식이다: 항목 하나를 폼으로 고치고, 저장은 **그 번호의 항목만** 갈아 끼운다
//! (`ron_patch`), 쓰기 전에 **`GameData::parse` 로 두 파일을 다시 검증**한다.
//!
//! - 아이템·스킬은 규칙 반쪽(`rules.ron`)과 표시 반쪽(`display.ron` — 이름·색)으로 나뉜다.
//!   드롭 표는 규칙에만 있다.
//! - 아이템·스킬은 **한 줄 항목**이다. 줄 끝 주석(`// 빨간 포션`)은 저장해도 살린다.
//! - 없는 아이템을 드롭 표에 넣거나, 드롭 표·스킬을 쓰는 액터가 가리키는 번호가 사라지면
//!   검증에서 막힌다 — 이유를 창에 띄우고 쓰지 않는다.

use std::path::Path;

use nexus_render_wgpu::egui;

use std::collections::BTreeMap;

use crate::game_data::{BuffForm, CraftForm, DestForm, RecipeForm, ShopForm, TeleportForm};
use crate::game_data::{
    DISPLAY_PATH, EquipBonusForm, GameData, ItemForm, ItemKindForm, LootRow, PartForm, RULES_PATH,
    SkillForm, SlotChoice, TableForms, loot_entry, table_forms,
};

/// 편집기의 탭.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Tab {
    #[default]
    Items,
    Skills,
    Loot,
    /// 상점·제작·텔레포트 (R4-2) — 이름이 없는 표다.
    Shops,
    Crafts,
    Teleports,
    Buffs,
}

impl Tab {
    const ALL: [Self; 7] = [
        Self::Items,
        Self::Skills,
        Self::Loot,
        Self::Shops,
        Self::Crafts,
        Self::Teleports,
        Self::Buffs,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Items => "아이템",
            Self::Skills => "스킬",
            Self::Loot => "드롭 표",
            Self::Shops => "상점",
            Self::Crafts => "제작",
            Self::Teleports => "텔레포트",
            Self::Buffs => "버프",
        }
    }

    /// 이름이 있는 표인가 — 새 항목을 만들 때 이름을 받는다.
    fn named(self) -> bool {
        matches!(self, Self::Items | Self::Skills | Self::Buffs)
    }
}

/// 고치는 중인 항목.
#[derive(Clone, Debug, PartialEq)]
enum Edit {
    Item(ItemForm),
    Skill(SkillForm),
    Loot(Vec<LootRow>),
    Shop(ShopForm),
    Craft(CraftForm),
    Teleport(TeleportForm),
    Buff(BuffForm),
}

#[derive(Debug, Default)]
pub(crate) struct TableEditor {
    open: bool,
    tab: Tab,
    /// 디스크의 값 — "저장 안 됨" 판정과 "원래대로".
    saved: TableForms,
    current: Option<u32>,
    edit: Option<Edit>,
    /// 파일에 아직 없는 새 항목.
    is_new: bool,
    status: Option<(bool, String)>,
    new_id: u32,
    new_name: String,
    saved_now: bool,
    preview: SkillPreview,
}

/// 캐릭터 레벨별 스킬 수치 표 (T5·K1) — 게임과 같은 계산(`effective_skill`)으로. 폼이 바뀔 때만 다시 계산한다.
/// 스킬 레벨은 없으므로(K1) 줄은 **캐릭터 레벨**이다 — 1 부터 `char_level` 까지 몇 단계.
#[derive(Debug, Default)]
struct SkillPreview {
    class: u32,
    char_level: u32,
    key: Option<(u32, SkillForm, u32, u32)>,
    result: Option<Result<Vec<SkillRow>, String>>,
    classes: Vec<u32>,
}

/// 표 한 줄 `(캐릭터 레벨, 위력 천분율, 쿨타임 ms, MP, 회복)`.
type SkillRow = (u32, u32, u32, u32, u32);

/// 저장하지 않은 폼으로 캐릭터 레벨별 수치를 계산한다.
/// `root` 는 규칙·표시 파일을 읽을 프로젝트 루트 — 실행 중에는 `""`(작업 디렉터리).
fn skill_rows(
    root: &std::path::Path,
    id: u32,
    form: &SkillForm,
    class: u32,
    char_level: u32,
) -> Result<Vec<SkillRow>, String> {
    use nexus_sim::{ClassId, Progress, SimWorld, SkillId, Tile, TileMap, UnitDef};
    let (rules, display) = crate::game_data::data_texts_in(root)?;
    let (rules, display) = patch(&rules, &display, id, &Edit::Skill(form.clone()))?;
    let data = crate::game_data::GameData::parse(&rules, &display)?;
    let mut world = SimWorld::new(TileMap::new(
        1,
        1,
        1.0,
        nexus_core::Vec2::ZERO,
        Tile::default(),
    ));
    data.install(&mut world);
    let unit = world.spawn_unit(
        nexus_core::Vec2::ZERO,
        0.0,
        UnitDef {
            class: Some(ClassId(class)),
            ..UnitDef::default()
        },
    );
    let top = char_level.max(1);
    // 1, 그리고 맨 위까지 고르게 다섯 단계 (같은 레벨은 한 번).
    let mut levels: Vec<u32> = (0..=5).map(|i| 1 + (top - 1) * i / 5).collect();
    levels.dedup();
    let mut rows = Vec::new();
    for level in levels {
        // 스탯도 그 레벨로 다시 계산된다 (`set_progress`).
        world.set_progress(unit, Progress::new(level, 0));
        let def = world
            .effective_skill(unit, SkillId(id))
            .ok_or("스킬을 계산할 수 없음")?;
        rows.push((
            level,
            def.power_per_mille().unwrap_or(0),
            def.cooldown_ms,
            def.mp_cost,
            def.heal_amount().unwrap_or(0),
        ));
    }
    Ok(rows)
}

impl SkillPreview {
    fn show(&mut self, ui: &mut egui::Ui, id: u32, form: &SkillForm) {
        if self.classes.is_empty() {
            self.classes = crate::game_data::data_texts()
                .and_then(|(r, d)| crate::game_data::GameData::parse(&r, &d))
                .map(|d| d.class_ids().map(|c| c.0).collect())
                .unwrap_or_default();
            self.class = self.classes.first().copied().unwrap_or(0);
            self.char_level = 50;
        }
        ui.separator();
        ui.strong("캐릭터 레벨별 수치");
        ui.horizontal(|ui| {
            let (class, classes) = (&mut self.class, &self.classes);
            egui::ComboBox::from_label("직업")
                .selected_text(format!("#{class}"))
                .show_ui(ui, |ui| {
                    for c in classes {
                        ui.selectable_value(class, *c, format!("#{c}"));
                    }
                });
            ui.label("최고 레벨");
            ui.add(egui::DragValue::new(&mut self.char_level).range(1..=999));
        });
        let key = (id, form.clone(), self.class, self.char_level);
        if self.key.as_ref() != Some(&key) {
            self.result = Some(skill_rows(
                std::path::Path::new(""),
                id,
                form,
                self.class,
                self.char_level,
            ));
            self.key = Some(key);
        }
        match &self.result {
            None => {}
            Some(Ok(rows)) => {
                egui::Grid::new("skill-levels")
                    .striped(true)
                    .show(ui, |ui| {
                        for head in ["레벨", "위력 ‰", "쿨타임 ms", "MP", "회복"] {
                            ui.strong(head);
                        }
                        ui.end_row();
                        for r in rows {
                            for v in [r.0, r.1, r.2, r.3, r.4] {
                                ui.label(v.to_string());
                            }
                            ui.end_row();
                        }
                    });
            }
            Some(Err(e)) => {
                ui.colored_label(egui::Color32::from_rgb(240, 110, 100), e);
            }
        }
    }
}

impl TableEditor {
    /// 이 탭의 이 번호를 연다.
    pub(crate) fn open_entry(&mut self, tab: Tab, id: u32) {
        self.open = true;
        if self.is_dirty() && (self.tab != tab || self.current != Some(id)) {
            self.status = Some((true, self.dirty_message()));
            return;
        }
        if let Err(e) = self.reload() {
            self.status = Some((true, e));
            return;
        }
        self.tab = tab;
        self.select(id);
        // 새 번호 칸은 늘 빈 번호를 가리키게 둔다.
        if self.new_id == 0 || self.ids().iter().any(|(i, _)| *i == self.new_id) {
            self.new_id = self.next_free_id();
        }
    }

    /// "새로 만들기" 로 연다 — 빈 번호를 골라 둔다.
    pub(crate) fn open_new(&mut self, tab: Tab) {
        self.open = true;
        if self.is_dirty() {
            self.status = Some((true, self.dirty_message()));
            return;
        }
        if let Err(e) = self.reload() {
            self.status = Some((true, e));
            return;
        }
        self.tab = tab;
        self.current = None;
        self.edit = None;
        self.new_id = self.next_free_id();
        self.status = Some((false, String::from("번호를 적고 '+ 새로' 를 누르세요")));
    }

    pub(crate) fn take_saved(&mut self) -> bool {
        std::mem::take(&mut self.saved_now)
    }

    /// 이 항목을 저장하지 않은 채 고치는 중인가 — 파일 작업(삭제)이 막는다 (P9).
    pub(crate) fn blocks(&self, tab: Tab, id: u32) -> bool {
        self.tab == tab && self.current == Some(id) && self.is_dirty()
    }

    /// 항목이 지워졌다 — 열어 둔 것이 그 항목이면 닫는다.
    pub(crate) fn forget(&mut self, tab: Tab, id: u32) {
        if self.tab == tab && self.current == Some(id) {
            self.current = None;
            self.edit = None;
            self.is_new = false;
        }
        let _ = self.reload();
    }

    fn entry(&self, id: u32) -> Option<Edit> {
        match self.tab {
            Tab::Items => self.saved.items.get(&id).cloned().map(Edit::Item),
            Tab::Skills => self.saved.skills.get(&id).cloned().map(Edit::Skill),
            Tab::Loot => self.saved.loot.get(&id).cloned().map(Edit::Loot),
            Tab::Shops => self.saved.shops.get(&id).cloned().map(Edit::Shop),
            Tab::Crafts => self.saved.crafts.get(&id).cloned().map(Edit::Craft),
            Tab::Teleports => self.saved.teleports.get(&id).cloned().map(Edit::Teleport),
            Tab::Buffs => self.saved.buffs.get(&id).cloned().map(Edit::Buff),
        }
    }

    fn select(&mut self, id: u32) {
        let edit = self.entry(id);
        match edit {
            Some(edit) => {
                self.current = Some(id);
                self.edit = Some(edit);
                self.is_new = false;
                self.status = None;
            }
            None => self.status = Some((true, format!("{} #{id} 이 없습니다", self.tab.label()))),
        }
    }

    fn saved_entry(&self) -> Option<Edit> {
        self.entry(self.current?)
    }

    fn is_dirty(&self) -> bool {
        self.edit.is_some() && (self.is_new || self.edit != self.saved_entry())
    }

    fn dirty_message(&self) -> String {
        format!(
            "{} #{} 을(를) 먼저 저장하거나 되돌리세요",
            self.tab.label(),
            self.current.unwrap_or_default()
        )
    }

    fn reload(&mut self) -> Result<(), String> {
        let (rules, display) = crate::game_data::data_texts()?;
        self.saved = table_forms(&rules, &display)?;
        Ok(())
    }

    fn ids(&self) -> Vec<(u32, String)> {
        match self.tab {
            Tab::Items => self
                .saved
                .items
                .iter()
                .map(|(id, f)| (*id, f.name.clone()))
                .collect(),
            Tab::Skills => self
                .saved
                .skills
                .iter()
                .map(|(id, f)| (*id, f.name.clone()))
                .collect(),
            Tab::Loot => self
                .saved
                .loot
                .iter()
                .map(|(id, rows)| (*id, format!("{}줄", rows.len())))
                .collect(),
            Tab::Shops => self
                .saved
                .shops
                .iter()
                .map(|(id, s)| (*id, format!("물건 {}", s.goods.len())))
                .collect(),
            Tab::Crafts => self
                .saved
                .crafts
                .iter()
                .map(|(id, c)| (*id, format!("레시피 {}", c.recipes.len())))
                .collect(),
            Tab::Buffs => self
                .saved
                .buffs
                .iter()
                .map(|(id, f)| (*id, f.name.clone()))
                .collect(),
            Tab::Teleports => self
                .saved
                .teleports
                .iter()
                .map(|(id, t)| {
                    let names: Vec<&str> = t.destinations.iter().map(|d| d.name.as_str()).collect();
                    (*id, names.join(" · "))
                })
                .collect(),
        }
    }

    fn next_free_id(&self) -> u32 {
        let taken: Vec<u32> = self.ids().into_iter().map(|(id, _)| id).collect();
        let start = taken.iter().max().map_or(1, |m| m + 1);
        (start..).find(|n| !taken.contains(n)).unwrap_or(start)
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui) {
        let mut open = self.open;
        egui::Window::new("데이터 표 편집기")
            .open(&mut open)
            .default_size([360.0, 460.0])
            .resizable(true)
            .show(ui.ctx(), |ui| {
                self.tabs(ui);
                ui.separator();
                self.header(ui);
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| self.form(ui));
                ui.separator();
                self.footer(ui);
            });
        self.open = open;
    }

    fn tabs(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            for tab in Tab::ALL {
                if ui.selectable_label(self.tab == tab, tab.label()).clicked() && self.tab != tab {
                    if self.is_dirty() {
                        self.status = Some((true, self.dirty_message()));
                    } else {
                        self.tab = tab;
                        self.current = None;
                        self.edit = None;
                        self.new_id = self.next_free_id();
                        self.status = None;
                    }
                }
            }
        });
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        let mut pick = None;
        ui.horizontal(|ui| {
            let ids = self.ids();
            let label = self.current.map_or_else(
                || String::from("고르세요"),
                |id| {
                    let name = ids
                        .iter()
                        .find(|(i, _)| *i == id)
                        .map_or("", |(_, n)| n.as_str());
                    format!("#{id} {name}")
                },
            );
            egui::ComboBox::from_id_salt("table-pick")
                .selected_text(label)
                .show_ui(ui, |ui| {
                    for (id, name) in &ids {
                        if ui
                            .selectable_label(self.current == Some(*id), format!("#{id} {name}"))
                            .clicked()
                        {
                            pick = Some(*id);
                        }
                    }
                });
            if self.is_dirty() {
                ui.colored_label(egui::Color32::from_rgb(240, 190, 90), "저장 안 됨");
            }
        });
        if let Some(id) = pick
            && Some(id) != self.current
        {
            if self.is_dirty() {
                self.status = Some((true, self.dirty_message()));
            } else {
                self.select(id);
            }
        }
        ui.horizontal(|ui| {
            ui.add(
                egui::DragValue::new(&mut self.new_id)
                    .range(1..=999_999)
                    .prefix("#"),
            );
            if self.tab.named() {
                ui.add(
                    egui::TextEdit::singleline(&mut self.new_name)
                        .hint_text("이름")
                        .desired_width(120.0),
                );
            }
            if ui.button("+ 새로").clicked() {
                self.create();
            }
        });
    }

    fn create(&mut self) {
        if self.is_dirty() {
            self.status = Some((true, self.dirty_message()));
            return;
        }
        let name = self.new_name.trim().to_owned();
        if self.tab.named() && name.is_empty() {
            self.status = Some((true, String::from("이름을 적으세요")));
            return;
        }
        if self.ids().iter().any(|(id, _)| *id == self.new_id) {
            self.status = Some((true, format!("#{} 은(는) 이미 있습니다", self.new_id)));
            return;
        }
        self.current = Some(self.new_id);
        self.edit = Some(match self.tab {
            Tab::Items => Edit::Item(ItemForm::new(&name)),
            Tab::Skills => Edit::Skill(SkillForm::new(&name)),
            Tab::Loot => Edit::Loot(Vec::new()),
            Tab::Shops => Edit::Shop(ShopForm::new()),
            Tab::Crafts => Edit::Craft(CraftForm::default()),
            Tab::Teleports => Edit::Teleport(TeleportForm::default()),
            Tab::Buffs => Edit::Buff(BuffForm::new(&name)),
        });
        self.is_new = true;
        self.new_name.clear();
        self.status = Some((
            false,
            format!(
                "새 {} #{} — 저장하면 표에 들어갑니다",
                self.tab.label(),
                self.new_id
            ),
        ));
    }

    fn form(&mut self, ui: &mut egui::Ui) {
        let items: Vec<(u32, String)> = self
            .saved
            .items
            .iter()
            .map(|(id, f)| (*id, f.name.clone()))
            .collect();
        let skills: Vec<(u32, String)> = self
            .saved
            .skills
            .iter()
            .map(|(id, f)| (*id, f.name.clone()))
            .collect();
        match self.edit.as_mut() {
            None => {
                ui.weak("콘텐츠 브라우저에서 두 번 누르거나 위에서 고르세요.");
            }
            Some(Edit::Item(f)) => item_form(ui, f, &skills, &self.saved.accessories),
            Some(Edit::Skill(f)) => skill_form(ui, f),
            Some(Edit::Loot(rows)) => loot_form(ui, rows, &items),
            Some(Edit::Shop(f)) => shop_form(ui, f, &items),
            Some(Edit::Craft(f)) => craft_form(ui, f, &items),
            Some(Edit::Teleport(f)) => teleport_form(ui, f),
            Some(Edit::Buff(f)) => buff_form(ui, f),
        }
        if let (Some(Edit::Skill(f)), Some(id)) = (&self.edit, self.current) {
            self.preview.show(ui, id, f);
        }
    }

    fn footer(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let dirty = self.is_dirty();
            if ui
                .add_enabled(
                    dirty,
                    egui::Button::new(if dirty { "저장 *" } else { "저장" }),
                )
                .clicked()
            {
                self.save();
            }
            if ui
                .add_enabled(dirty, egui::Button::new("원래대로"))
                .clicked()
            {
                if self.is_new {
                    self.current = None;
                    self.edit = None;
                    self.is_new = false;
                } else {
                    self.edit = self.saved_entry();
                }
                self.status = None;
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

    pub(crate) fn save(&mut self) {
        let (Some(id), Some(edit)) = (self.current, self.edit.clone()) else {
            return;
        };
        let result = std::fs::read_to_string(RULES_PATH)
            .map_err(|e| format!("{RULES_PATH}: {e}"))
            .and_then(|rules| {
                let display = std::fs::read_to_string(DISPLAY_PATH)
                    .map_err(|e| format!("{DISPLAY_PATH}: {e}"))?;
                patch(&rules, &display, id, &edit)
            })
            .and_then(|(rules, display)| {
                crate::game_data::write_tables(Path::new("."), &rules, &display)
            });
        match result {
            Ok(()) => {
                self.is_new = false;
                let _ = self.reload();
                self.saved_now = true;
                self.status = Some((false, format!("{} #{id} 저장", self.tab.label())));
            }
            Err(e) => self.status = Some((true, format!("저장하지 않았습니다 — {e}"))),
        }
    }
}

/// 항목 하나를 새 번호로 복사한 두 텍스트와 새 이름 — 콘텐츠 브라우저의 "복제" (P9 파일 작업).
///
/// 저장과 **같은 모양**으로 끼운다 (`patch`) — 그래서 검사도 같다. 이름이 있는 표(아이템·스킬)는
/// "복사본" 을 붙인다 — 목록에서 두 개가 같은 이름으로 보이지 않게.
pub(crate) fn duplicate(
    rules: &str,
    display: &str,
    tab: Tab,
    from: u32,
    to: u32,
) -> Result<(String, String, String), String> {
    let forms = table_forms(rules, display)?;
    let copy = |name: &str| {
        if name.is_empty() {
            String::new()
        } else {
            format!("{name} 복사본")
        }
    };
    let (edit, taken) = match tab {
        Tab::Items => (
            forms.items.get(&from).cloned().map(|mut f| {
                f.name = copy(&f.name);
                Edit::Item(f)
            }),
            forms.items.contains_key(&to),
        ),
        Tab::Skills => (
            forms.skills.get(&from).cloned().map(|mut f| {
                f.name = copy(&f.name);
                Edit::Skill(f)
            }),
            forms.skills.contains_key(&to),
        ),
        Tab::Loot => (
            forms.loot.get(&from).cloned().map(Edit::Loot),
            forms.loot.contains_key(&to),
        ),
        Tab::Shops => (
            forms.shops.get(&from).cloned().map(Edit::Shop),
            forms.shops.contains_key(&to),
        ),
        Tab::Crafts => (
            forms.crafts.get(&from).cloned().map(Edit::Craft),
            forms.crafts.contains_key(&to),
        ),
        Tab::Buffs => (
            forms.buffs.get(&from).cloned().map(Edit::Buff),
            forms.buffs.contains_key(&to),
        ),
        Tab::Teleports => (
            forms.teleports.get(&from).cloned().map(Edit::Teleport),
            forms.teleports.contains_key(&to),
        ),
    };
    if taken {
        return Err(format!("{} #{to} 은(는) 이미 있습니다", tab.label()));
    }
    let edit = edit.ok_or_else(|| format!("{} #{from} 이 없습니다", tab.label()))?;
    let name = match &edit {
        Edit::Item(f) => f.name.clone(),
        Edit::Skill(f) => f.name.clone(),
        Edit::Buff(f) => f.name.clone(),
        Edit::Loot(_) | Edit::Shop(_) | Edit::Craft(_) | Edit::Teleport(_) => {
            format!("{} #{to}", tab.label())
        }
    };
    let (rules, display) = patch(rules, display, to, &edit)?;
    Ok((rules, display, name))
}

/// 두 텍스트에 항목을 끼우고 **게임이 읽는 것과 같은 검사**를 통과하는지 본다.
fn patch(rules: &str, display: &str, id: u32, edit: &Edit) -> Result<(String, String), String> {
    use crate::ron_patch::{ensure_map_block, upsert_entry};
    let (rules, display) = match edit {
        Edit::Item(f) => (
            upsert_entry(rules, "items", id, &f.rules_entry(id))?,
            upsert_entry(display, "items", id, &f.display_entry(id))?,
        ),
        Edit::Skill(f) => (
            upsert_entry(rules, "skills", id, &f.rules_entry(id))?,
            upsert_entry(display, "skills", id, &f.display_entry(id))?,
        ),
        Edit::Loot(rows) => (
            upsert_entry(rules, "loot", id, &loot_entry(id, rows))?,
            display.to_owned(),
        ),
        // R4-2 — 표가 아직 없는 파일이면 빈 블록부터 만든다.
        Edit::Shop(f) => (
            upsert_entry(
                &ensure_map_block(rules, "shops")?,
                "shops",
                id,
                &f.rules_entry(id),
            )?,
            display.to_owned(),
        ),
        Edit::Craft(f) => (
            upsert_entry(
                &ensure_map_block(rules, "crafts")?,
                "crafts",
                id,
                &f.rules_entry(id),
            )?,
            display.to_owned(),
        ),
        Edit::Buff(f) => (
            upsert_entry(
                &ensure_map_block(rules, "buffs")?,
                "buffs",
                id,
                &f.rules_entry(id),
            )?,
            upsert_entry(
                &ensure_map_block(display, "buffs")?,
                "buffs",
                id,
                &f.display_entry(id),
            )?,
        ),
        Edit::Teleport(f) => (
            upsert_entry(
                &ensure_map_block(rules, "teleports")?,
                "teleports",
                id,
                &f.rules_entry(id),
            )?,
            upsert_entry(
                &ensure_map_block(display, "teleports")?,
                "teleports",
                id,
                &f.display_entry(id),
            )?,
        ),
    };
    GameData::parse(&rules, &display)?;
    Ok((rules, display))
}

fn item_form(
    ui: &mut egui::Ui,
    f: &mut ItemForm,
    skills: &[(u32, String)],
    accessories: &BTreeMap<u16, String>,
) {
    egui::Grid::new("item-form").num_columns(2).show(ui, |ui| {
        ui.label("이름");
        ui.add(egui::TextEdit::singleline(&mut f.name).desired_width(180.0));
        ui.end_row();
        ui.label("색 (땅에 떨어졌을 때)");
        let mut rgb = [f.color.0, f.color.1, f.color.2];
        if ui.color_edit_button_rgb(&mut rgb).changed() {
            f.color = (rgb[0], rgb[1], rgb[2]);
        }
        ui.end_row();

        ui.label("종류");
        ui.horizontal(|ui| {
            let consumable = matches!(f.kind, ItemKindForm::Consumable { .. });
            if ui.selectable_label(consumable, "소모품").clicked() && !consumable {
                f.kind = ItemKindForm::Consumable {
                    heal: 10,
                    mana: 0,
                    max_stack: 20,
                    buff: 0,
                };
            }
            let equipment = matches!(f.kind, ItemKindForm::Equipment { .. });
            if ui.selectable_label(equipment, "장비").clicked() && !equipment {
                f.kind = ItemKindForm::Equipment {
                    slot: SlotChoice::Weapon,
                    attack: 1,
                    defense: 0,
                    bonus: EquipBonusForm::default(),
                };
            }
            let book = matches!(f.kind, ItemKindForm::SkillBook { .. });
            if ui
                .selectable_label(book, "스킬북")
                .on_hover_text("쓰면 그 스킬을 배운다 / 한 레벨 올린다 (R3)")
                .clicked()
                && !book
            {
                f.kind = ItemKindForm::SkillBook {
                    skill: skills.first().map_or(1, |(id, _)| *id),
                    max_stack: 1,
                };
            }
            let material = matches!(f.kind, ItemKindForm::Material { .. });
            if ui
                .selectable_label(material, "재료")
                .on_hover_text("제작 재료 — 쓸 수 없고 겹쳐 든다")
                .clicked()
                && !material
            {
                f.kind = ItemKindForm::Material { max_stack: 99 };
            }
            let block = matches!(f.kind, ItemKindForm::Block { .. });
            if ui
                .selectable_label(block, "블록")
                .on_hover_text("놓을 수 있는 블록 — 번호는 rules.ron 의 blocks")
                .clicked()
                && !block
            {
                f.kind = ItemKindForm::Block {
                    block: 1,
                    max_stack: 99,
                };
            }
        });
        ui.end_row();

        match &mut f.kind {
            ItemKindForm::Material { max_stack } => {
                ui.label("최대 겹침");
                ui.add(egui::DragValue::new(max_stack).range(1..=9_999));
                ui.end_row();
            }
            ItemKindForm::Block { block, max_stack } => {
                ui.label("블록 번호");
                ui.add(egui::DragValue::new(block).range(1..=u16::MAX));
                ui.end_row();
                ui.label("최대 겹침");
                ui.add(egui::DragValue::new(max_stack).range(1..=9_999));
                ui.end_row();
            }
            ItemKindForm::SkillBook { skill, max_stack } => {
                ui.label("가르치는 스킬");
                let name = skills.iter().find(|(id, _)| id == skill).map_or_else(
                    || format!("#{skill} (없는 스킬)"),
                    |(id, n)| format!("#{id} {n}"),
                );
                egui::ComboBox::from_id_salt("item-book-skill")
                    .selected_text(name)
                    .show_ui(ui, |ui| {
                        for (id, n) in skills {
                            ui.selectable_value(skill, *id, format!("#{id} {n}"));
                        }
                    });
                ui.end_row();
                ui.label("최대 겹침");
                ui.add(egui::DragValue::new(max_stack).range(1..=9_999));
                ui.end_row();
            }
            ItemKindForm::Consumable {
                heal,
                mana,
                max_stack,
                buff,
            } => {
                ui.label("쓰면 거는 버프 번호 (0 = 없음)");
                ui.add(egui::DragValue::new(buff).range(0..=1_000_000));
                ui.end_row();
                ui.label("HP 회복");
                ui.add(egui::DragValue::new(heal).range(0..=1_000_000));
                ui.end_row();
                ui.label("MP 회복");
                ui.add(egui::DragValue::new(mana).range(0..=1_000_000));
                ui.end_row();
                ui.label("최대 겹침");
                ui.add(egui::DragValue::new(max_stack).range(1..=9_999));
                ui.end_row();
            }
            ItemKindForm::Equipment {
                slot,
                attack,
                defense,
                bonus,
            } => {
                ui.label("자리");
                // 장신구 종류는 `rules.ron` 의 `accessory_slots` 에 있는 것만 — 칸이 없으면 입을 수 없다.
                egui::ComboBox::from_id_salt("item-slot")
                    .selected_text(slot.label(accessories))
                    .show_ui(ui, |ui| {
                        let choices = SlotChoice::FIXED
                            .into_iter()
                            .chain(accessories.keys().map(|k| SlotChoice::Accessory(*k)));
                        for s in choices {
                            ui.selectable_value(slot, s, s.label(accessories));
                        }
                    });
                ui.end_row();
                ui.label("공격");
                ui.add(egui::DragValue::new(attack).range(0..=100_000));
                ui.end_row();
                ui.label("방어");
                ui.add(egui::DragValue::new(defense).range(0..=100_000));
                ui.end_row();
                // 스탯 보너스·직업 제한 (R2) — 이름은 rules.ron 의 stats.base, 번호는 classes.
                ui.label("스탯 보너스");
                ui.vertical(|ui| {
                    let mut remove = None;
                    for (i, (name, value)) in bonus.stats.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(name).desired_width(70.0));
                            ui.add(egui::DragValue::new(value).range(-100_000..=100_000));
                            if ui.small_button("×").clicked() {
                                remove = Some(i);
                            }
                        });
                    }
                    if let Some(i) = remove {
                        bonus.stats.remove(i);
                    }
                    if ui.small_button("+ 스탯").clicked() {
                        bonus.stats.push((String::new(), 1));
                    }
                });
                ui.end_row();
                ui.label("직업 제한");
                ui.vertical(|ui| {
                    let mut text = bonus
                        .classes
                        .iter()
                        .map(u32::to_string)
                        .collect::<Vec<_>>()
                        .join(", ");
                    if ui
                        .add(egui::TextEdit::singleline(&mut text).desired_width(120.0))
                        .changed()
                    {
                        bonus.classes = text
                            .split(',')
                            .filter_map(|t| t.trim().parse().ok())
                            .collect();
                    }
                    ui.weak("직업 번호를 쉼표로 — 비우면 누구나");
                });
                ui.end_row();
                // 외형 — 시트 정의 파일과 곱할 색. 비우면 입어도 외형이 바뀌지 않는다(목걸이·반지).
                ui.label("외형 파츠");
                ui.vertical(|ui| {
                    let mut remove = None;
                    for (i, part) in f.parts.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut part.sheet)
                                    .hint_text("assets/…/armor.sheet.ron")
                                    .desired_width(180.0),
                            );
                            let mut rgb = [part.tint.0, part.tint.1, part.tint.2];
                            if ui.color_edit_button_rgb(&mut rgb).changed() {
                                part.tint = (rgb[0], rgb[1], rgb[2]);
                            }
                            if ui.small_button("×").clicked() {
                                remove = Some(i);
                            }
                        });
                    }
                    if let Some(i) = remove {
                        f.parts.remove(i);
                    }
                    if ui.small_button("+ 파츠").clicked() {
                        f.parts.push(PartForm {
                            sheet: String::new(),
                            tint: (1.0, 1.0, 1.0),
                            race: None,
                        });
                    }
                    ui.weak("비우면 외형에 영향이 없다. 몸 시트와 칸 배치가 같은 시트만 겹쳐진다");
                });
                ui.end_row();
            }
        }
    });
    ui.weak("장비는 늘 1개씩 겹칩니다. 번호는 서버 아이템 테이블과 같은 번호 공간입니다.");
}

fn skill_form(ui: &mut egui::Ui, f: &mut SkillForm) {
    egui::Grid::new("skill-form").num_columns(2).show(ui, |ui| {
        ui.label("맞으면 거는 버프 번호 (0 = 없음)");
        ui.add(egui::DragValue::new(&mut f.level.buff).range(0..=1_000_000));
        ui.end_row();
        ui.label("날아가는 속도 (m/s, 0 = 바로 맞음)");
        ui.add(egui::DragValue::new(&mut f.level.projectile_speed).range(0..=200));
        ui.end_row();
        // 새 모양 (K1) — 정식 폼(K8) 전까지 RON 한 줄로. 저장할 때 게임과 같은 검사를 거친다.
        ui.label("새 모양 (조준·범위·효과)")
            .on_hover_text("aim: Point, cast_ms: 250, area: Circle(radius: 2.0), effects: [Damage(to: Enemies, power: \"1500 + int * 30\")], tags: [\"fire\"]");
        ui.add(
            egui::TextEdit::multiline(&mut f.level.shape)
                .desired_rows(2)
                .desired_width(320.0)
                .font(egui::TextStyle::Monospace),
        );
        ui.end_row();
        ui.label("이름");
        ui.add(egui::TextEdit::singleline(&mut f.name).desired_width(180.0));
        ui.end_row();
        ui.label("사거리 (m)");
        ui.add(
            egui::DragValue::new(&mut f.range)
                .speed(0.1)
                .range(0.0..=100.0),
        );
        ui.end_row();
        ui.label("쿨타임 (ms)");
        ui.add(
            egui::DragValue::new(&mut f.cooldown_ms)
                .speed(10)
                .range(0..=600_000),
        );
        ui.end_row();
        ui.label("피해 배율");
        ui.add(
            egui::DragValue::new(&mut f.damage_mult)
                .speed(0.05)
                .range(0.0..=100.0),
        );
        ui.end_row();
        ui.label("MP 소모");
        ui.add(egui::DragValue::new(&mut f.mp_cost).range(0..=100_000));
        ui.end_row();
        ui.label("범위 반경 (m)");
        ui.add(
            egui::DragValue::new(&mut f.radius)
                .speed(0.1)
                .range(0.0..=50.0),
        )
        .on_hover_text("0 이면 대상 하나. 피해 스킬은 대상 둘레의 적대 유닛, 회복 스킬은 우호 유닛에게도 들어간다");
        ui.end_row();
        ui.label("회복량");
        ui.add(egui::DragValue::new(&mut f.heal).range(0..=1_000_000))
            .on_hover_text("0 보다 크면 피해 대신 HP 를 채운다 — 자신·우호 유닛에게 쓴다");
        ui.end_row();
    });
    // 습득·공식 (R3·K1).
    ui.add_space(6.0);
    ui.strong("습득과 공식");
    let l = &mut f.level;
    egui::Grid::new("skill-level-form")
        .num_columns(2)
        .show(ui, |ui| {
            ui.label("배울 수 있는 직업");
            let mut text = l
                .classes
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            if ui
                .add(egui::TextEdit::singleline(&mut text).desired_width(120.0))
                .on_hover_text("직업 번호를 쉼표로 — 비우면 누구나")
                .changed()
            {
                l.classes = text
                    .split(',')
                    .filter_map(|t| t.trim().parse().ok())
                    .collect();
            }
            ui.end_row();
            ui.label("습득 조건");
            ui.add(
                egui::TextEdit::singleline(&mut l.requires)
                    .hint_text("Level(cmp: Ge, value: 3)")
                    .desired_width(220.0)
                    .font(egui::TextStyle::Monospace),
            )
            .on_hover_text("트리거의 when 과 같은 형식 — 비우면 늘 참");
            ui.end_row();
            for (label, text, hint) in [
                ("위력 수식 ‰", &mut l.power, "1500 + level * 40 + str * 10"),
                ("쿨타임 수식", &mut l.cooldown, "3000 - level * 20"),
                ("MP 수식", &mut l.mp_cost, "10 + level"),
                ("회복 수식", &mut l.heal, "20 + int * 3"),
            ] {
                ui.label(label);
                ui.add(
                    egui::TextEdit::singleline(text)
                        .hint_text(hint)
                        .desired_width(220.0)
                        .font(egui::TextStyle::Monospace),
                );
                ui.end_row();
            }
        });
    ui.weak("수식 칸이 비어 있지 않으면 위의 같은 칸(배율·쿨타임·MP·회복)보다 이긴다. 변수: 기본 스탯 · level(캐릭터 레벨) · equip_attack · equip_defense. 스킬 레벨은 없다 — 한 번 얻으면 공식이 세기를 정한다.");
    ui.weak("피해 = max(1, 공격 × 배율 − 방어) — 서버 CombatProcessor 와 같은 식.");
    ui.weak("MP 소모가 0 이면 MP 를 보지 않는다. MP 가 모자라면 거절되고 쿨타임도 걸리지 않는다.");
}

/// 아이템 고르기 콤보 — 번호와 이름.
fn item_pick(
    ui: &mut egui::Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    item: &mut u32,
    items: &[(u32, String)],
) {
    let name = items.iter().find(|(id, _)| id == item).map_or_else(
        || format!("#{item} (없는 아이템)"),
        |(id, n)| format!("#{id} {n}"),
    );
    egui::ComboBox::from_id_salt(salt)
        .selected_text(name)
        .width(150.0)
        .show_ui(ui, |ui| {
            for (id, n) in items {
                ui.selectable_value(item, *id, format!("#{id} {n}"));
            }
        });
}

/// 상점 (R4-2) — 파는 물건과 사들이는 비율.
fn shop_form(ui: &mut egui::Ui, f: &mut ShopForm, items: &[(u32, String)]) {
    ui.weak("목록 순서가 물건 번호다. 값은 기본 재화 — 재화 칸이 0 이면 기본 재화.");
    let mut remove = None;
    egui::Grid::new("shop-form").num_columns(4).show(ui, |ui| {
        ui.strong("물건");
        ui.strong("값");
        ui.strong("재화");
        ui.label("");
        ui.end_row();
        for (i, (item, price, currency)) in f.goods.iter_mut().enumerate() {
            item_pick(ui, ("shop-item", i), item, items);
            ui.add(egui::DragValue::new(price).range(0..=100_000_000));
            ui.add(egui::DragValue::new(currency).range(0..=99_999));
            if ui.small_button("×").clicked() {
                remove = Some(i);
            }
            ui.end_row();
        }
    });
    if let Some(i) = remove {
        f.goods.remove(i);
    }
    if ui.button("+ 물건").clicked() {
        f.goods
            .push((items.first().map_or(1, |(id, _)| *id), 10, 0));
    }
    ui.horizontal(|ui| {
        ui.label("사들이는 비율 ‰");
        ui.add(egui::DragValue::new(&mut f.buy_rate).range(0..=1000))
            .on_hover_text(
                "플레이어가 파는 물건을 아이템 value 의 이 천분율에 산다. 0 이면 사지 않는다",
            );
    });
}

/// 제작 표 (R4-2) — 레시피마다 재료·수수료·결과물·조건.
fn craft_form(ui: &mut egui::Ui, f: &mut CraftForm, items: &[(u32, String)]) {
    ui.weak("목록 순서가 레시피 번호다. 재료는 두 가방을 합쳐 센다. 수수료는 기본 재화.");
    let mut remove = None;
    for (i, r) in f.recipes.iter_mut().enumerate() {
        ui.separator();
        ui.horizontal(|ui| {
            ui.strong(format!("레시피 {i}"));
            if ui.small_button("이 레시피 빼기").clicked() {
                remove = Some(i);
            }
        });
        let mut gone = None;
        for (j, (item, count)) in r.inputs.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.label("재료");
                item_pick(ui, ("craft-in", i, j), item, items);
                ui.label("×");
                ui.add(egui::DragValue::new(count).range(1..=9_999));
                if ui.small_button("×").clicked() {
                    gone = Some(j);
                }
            });
        }
        if let Some(j) = gone {
            r.inputs.remove(j);
        }
        if ui.small_button("+ 재료").clicked() {
            r.inputs.push((items.first().map_or(1, |(id, _)| *id), 1));
        }
        ui.horizontal(|ui| {
            ui.label("결과물");
            item_pick(ui, ("craft-out", i), &mut r.output, items);
            ui.label("×");
            ui.add(egui::DragValue::new(&mut r.count).range(1..=9_999));
        });
        ui.horizontal(|ui| {
            ui.label("수수료");
            ui.add(egui::DragValue::new(&mut r.fee).range(0..=100_000_000));
            ui.label("조건");
            ui.add(
                egui::TextEdit::singleline(&mut r.requires)
                    .hint_text("Level(cmp: Ge, value: 3)")
                    .desired_width(180.0)
                    .font(egui::TextStyle::Monospace),
            );
        });
    }
    if let Some(i) = remove {
        f.recipes.remove(i);
    }
    if ui.button("+ 레시피").clicked() {
        let first = items.first().map_or(1, |(id, _)| *id);
        f.recipes.push(RecipeForm {
            inputs: vec![(first, 1)],
            fee: 0,
            output: first,
            count: 1,
            requires: String::new(),
        });
    }
}

/// 버프 표 (R2b).
fn buff_form(ui: &mut egui::Ui, f: &mut BuffForm) {
    ui.weak("수치는 파생 스탯에 더해진다. 같은 버프를 다시 걸면 시간만 다시 잰다.");
    egui::Grid::new("buff-form").num_columns(2).show(ui, |ui| {
        ui.label("이름");
        ui.add(egui::TextEdit::singleline(&mut f.name).desired_width(180.0));
        ui.end_row();
        ui.label("색 (게임 화면의 칸)");
        let mut rgb = [f.color.0, f.color.1, f.color.2];
        if ui.color_edit_button_rgb(&mut rgb).changed() {
            f.color = (rgb[0], rgb[1], rgb[2]);
        }
        ui.end_row();
        ui.label("지속 시간 (ms)");
        ui.add(
            egui::DragValue::new(&mut f.duration_ms)
                .speed(100)
                .range(1..=3_600_000),
        );
        ui.end_row();
        for (label, v) in [
            ("공격", &mut f.attack),
            ("방어", &mut f.defense),
            ("최대 HP", &mut f.max_hp),
            ("최대 MP", &mut f.max_mp),
            ("MP 회복 (초당)", &mut f.mp_regen),
            ("이동 속도 (%)", &mut f.move_pct),
        ] {
            ui.label(label);
            ui.add(egui::DragValue::new(v).range(-1_000_000..=1_000_000));
            ui.end_row();
        }
        ui.label("주기 (ms, 0 = 없음)");
        ui.add(
            egui::DragValue::new(&mut f.tick_ms)
                .speed(50)
                .range(0..=600_000),
        );
        ui.end_row();
        ui.label("주기마다 HP (음수 = 독)");
        ui.add(egui::DragValue::new(&mut f.tick_hp).range(-1_000_000..=1_000_000));
        ui.end_row();
        ui.label("상태이상");
        ui.horizontal(|ui| {
            ui.checkbox(&mut f.stun, "기절");
            ui.checkbox(&mut f.silence, "침묵");
        });
        ui.end_row();
    });
}

/// 텔레포트 목적지 표 (R4-2).
fn teleport_form(ui: &mut egui::Ui, f: &mut TeleportForm) {
    ui.weak(
        "레벨을 비우면 지금 존 안에서 옮긴다. 적으면 그 레벨(levels/<번호>)을 열고 위치에 세운다.",
    );
    let mut remove = None;
    egui::Grid::new("teleport-form")
        .num_columns(5)
        .show(ui, |ui| {
            ui.strong("이름");
            ui.strong("레벨");
            ui.strong("위치 (m)");
            ui.strong("비용");
            ui.label("");
            ui.end_row();
            for (i, d) in f.destinations.iter_mut().enumerate() {
                ui.add(egui::TextEdit::singleline(&mut d.name).desired_width(90.0));
                ui.add(
                    egui::TextEdit::singleline(&mut d.level)
                        .hint_text("(이 존)")
                        .desired_width(70.0),
                );
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut d.pos.0).speed(0.5));
                    ui.add(egui::DragValue::new(&mut d.pos.1).speed(0.5));
                });
                ui.add(egui::DragValue::new(&mut d.price).range(0..=100_000_000));
                if ui.small_button("×").clicked() {
                    remove = Some(i);
                }
                ui.end_row();
            }
        });
    if let Some(i) = remove {
        f.destinations.remove(i);
    }
    if ui.button("+ 목적지").clicked() {
        f.destinations.push(DestForm {
            name: String::from("새 목적지"),
            level: String::new(),
            pos: (0.0, 0.0),
            price: 0,
        });
    }
}

fn loot_form(ui: &mut egui::Ui, rows: &mut Vec<LootRow>, items: &[(u32, String)]) {
    ui.weak("줄마다 따로 굴립니다. 확률은 천분율 (1000 = 반드시).");
    let mut remove = None;
    egui::Grid::new("loot-form").num_columns(4).show(ui, |ui| {
        ui.strong("아이템");
        ui.strong("개수");
        ui.strong("확률 ‰");
        ui.label("");
        ui.end_row();
        for (i, row) in rows.iter_mut().enumerate() {
            let name = items.iter().find(|(id, _)| *id == row.item).map_or_else(
                || format!("#{} (없는 아이템)", row.item),
                |(id, n)| format!("#{id} {n}"),
            );
            egui::ComboBox::from_id_salt(("loot-item", i))
                .width(150.0)
                .selected_text(name)
                .show_ui(ui, |ui| {
                    for (id, n) in items {
                        ui.selectable_value(&mut row.item, *id, format!("#{id} {n}"));
                    }
                });
            ui.add(egui::DragValue::new(&mut row.count).range(1..=9_999));
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut row.chance_per_mille).range(0..=1000));
                ui.weak(format!("{:.1}%", row.chance_per_mille as f32 / 10.0));
            });
            if ui.small_button("빼기").clicked() {
                remove = Some(i);
            }
            ui.end_row();
        }
    });
    if let Some(i) = remove {
        rows.remove(i);
    }
    if ui.button("+ 줄").clicked() {
        rows.push(LootRow {
            item: items.first().map_or(1, |(id, _)| *id),
            count: 1,
            chance_per_mille: 500,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo_texts() -> (String, String) {
        let root = crate::fixture::root();
        (
            std::fs::read_to_string(root.join(RULES_PATH)).unwrap(),
            std::fs::read_to_string(root.join(DISPLAY_PATH)).unwrap(),
        )
    }

    /// 상점·제작·텔레포트 표 (R4-2) — 모든 항목을 그대로 다시 써도 같은 폼으로 읽힌다.
    #[test]
    fn trade_tables_round_trip_through_the_forms() {
        let (rules, display) = repo_texts();
        let forms = table_forms(&rules, &display).unwrap();
        assert!(!forms.shops.is_empty() && !forms.crafts.is_empty() && !forms.teleports.is_empty());
        let (mut r, mut d) = (rules.clone(), display.clone());
        for (id, f) in &forms.shops {
            (r, d) = patch(&r, &d, *id, &Edit::Shop(f.clone())).unwrap();
        }
        for (id, f) in &forms.crafts {
            (r, d) = patch(&r, &d, *id, &Edit::Craft(f.clone())).unwrap();
        }
        for (id, f) in &forms.teleports {
            (r, d) = patch(&r, &d, *id, &Edit::Teleport(f.clone())).unwrap();
        }
        let again = table_forms(&r, &d).unwrap();
        assert_eq!(again.shops, forms.shops);
        assert_eq!(again.crafts, forms.crafts);
        assert_eq!(again.teleports, forms.teleports);
        assert_eq!(
            forms.crafts[&1].recipes[1].requires,
            "Level(cmp:Ge,value:3)"
        );
        assert_eq!(forms.teleports[&2].destinations[1].name, "샘플 존");
    }

    #[test]
    fn a_first_teleport_table_creates_its_blocks() {
        // 표가 하나도 없는 파일에도 첫 항목을 넣는다 — 빈 블록부터 만든다 (검사 전 단계).
        use crate::ron_patch::{ensure_map_block, upsert_entry};
        let one = TeleportForm {
            destinations: vec![DestForm {
                name: String::from("광장"),
                level: String::new(),
                pos: (1.0, 2.0),
                price: 5,
            }],
        };
        let rules = "(\n    version: 1,\n)\n";
        let r = upsert_entry(
            &ensure_map_block(rules, "teleports").unwrap(),
            "teleports",
            1,
            &one.rules_entry(1),
        )
        .unwrap();
        assert!(
            r.contains("    teleports: {\n        1: (\n            destinations: [\n"),
            "{r}"
        );
        assert!(r.contains("(pos: (1.0, 2.0), price: 5),"), "{r}");
        let d = upsert_entry(
            &ensure_map_block(rules, "teleports").unwrap(),
            "teleports",
            1,
            &one.display_entry(1),
        )
        .unwrap();
        assert!(d.contains("        1: [\"광장\"],"), "{d}");
        assert_eq!(
            ensure_map_block(&r, "teleports").unwrap(),
            r,
            "있으면 그대로"
        );
    }

    /// 모든 항목을 **바꾸지 않고** 다시 써도 같은 값으로 읽힌다 — 폼 ↔ 텍스트가 새지 않는다.
    #[test]
    fn every_table_entry_round_trips_through_the_form() {
        let (rules, display) = repo_texts();
        let forms = table_forms(&rules, &display).unwrap();
        assert!(!forms.items.is_empty() && !forms.skills.is_empty() && !forms.loot.is_empty());
        let (mut r, mut d) = (rules.clone(), display.clone());
        for (id, f) in &forms.items {
            (r, d) = patch(&r, &d, *id, &Edit::Item(f.clone())).unwrap();
        }
        for (id, f) in &forms.skills {
            (r, d) = patch(&r, &d, *id, &Edit::Skill(f.clone())).unwrap();
        }
        for (id, rows) in &forms.loot {
            (r, d) = patch(&r, &d, *id, &Edit::Loot(rows.clone())).unwrap();
        }
        assert_eq!(table_forms(&r, &d).unwrap(), forms);
        // 한 줄 항목의 줄 끝 주석(이름 노릇을 하던 것)이 살아 있다.
        assert!(r.contains("// 빨간 포션"), "아이템 줄 끝 주석");
        assert!(r.contains("// 플레이어 베기"), "스킬 줄 끝 주석");
    }

    /// 수치 표 (T5·K1) — 숫자는 그대로, 공식은 캐릭터 레벨마다 게임과 같은 계산으로.
    #[test]
    fn the_skill_table_uses_the_game_calculation() {
        let forms = {
            let (r, d) = repo_texts();
            table_forms(&r, &d).unwrap()
        };
        // 1 부터 21 까지 다섯 단계 — 1·5·9·13·17·21.
        let rows = skill_rows(&crate::fixture::root(), 5, &forms.skills[&5], 1, 21).unwrap();
        assert_eq!(
            rows.iter().map(|r| r.0).collect::<Vec<_>>(),
            [1, 5, 9, 13, 17, 21]
        );
        // 강베기: "1780 + level * 20" · MP "14 + level".
        assert_eq!(rows[0], (1, 1800, 3000, 15, 0));
        assert_eq!(rows[5], (21, 2200, 3000, 35, 0));
        assert_eq!(
            skill_rows(&crate::fixture::root(), 5, &forms.skills[&5], 1, 1)
                .unwrap()
                .len(),
            1
        );
    }

    /// 버프 (R2b) — 새 항목이 두 파일에 들어가고, 없는 번호를 거는 스킬은 게임과 같은 검사가 막는다.
    #[test]
    fn a_new_buff_lands_in_both_halves_and_bad_references_are_refused() {
        let (rules, display) = repo_texts();
        let mut buff = BuffForm::new("맹독");
        buff.tick_ms = 500;
        buff.tick_hp = -2;
        buff.stun = true;
        let (r, d) = patch(&rules, &display, 77, &Edit::Buff(buff.clone())).unwrap();
        assert!(r.contains("77: (duration_ms: 10000, tick_ms: 500, tick_hp: -2, stun: true),"));
        assert_eq!(table_forms(&r, &d).unwrap().buffs[&77], buff);

        let mut skill = SkillForm::new("독침");
        skill.level.buff = 999;
        let e = patch(&rules, &display, 77, &Edit::Skill(skill.clone())).unwrap_err();
        assert!(e.contains("없는 버프 999"), "{e}");
        skill.level.buff = 77;
        let (r, d) = patch(&r, &d, 77, &Edit::Skill(skill)).unwrap();
        assert_eq!(table_forms(&r, &d).unwrap().skills[&77].level.buff, 77);
    }

    #[test]
    fn a_new_item_and_skill_land_in_both_halves() {
        let (rules, display) = repo_texts();
        let mut item = ItemForm::new("보라 포션");
        item.kind = ItemKindForm::Consumable {
            heal: 30,
            mana: 15,
            max_stack: 10,
            buff: 0,
        };
        let (r, d) = patch(&rules, &display, 503, &Edit::Item(item.clone())).unwrap();
        assert!(r.contains("503: Consumable(heal: 30, mana: 15, max_stack: 10),"));
        let skill = SkillForm {
            range: 6.0,
            cooldown_ms: 2000,
            damage_mult: 1.5,
            mp_cost: 10,
            radius: 2.0,
            heal: 0,
            ..SkillForm::new("화살")
        };
        let (r, d) = patch(&r, &d, 5, &Edit::Skill(skill.clone())).unwrap();
        assert!(r.contains(
            "5: (range: 6.0, cooldown_ms: 2000, damage_mult: 1.5, mp_cost: 10, radius: 2.0),"
        ));
        // 회복 스킬 — 회복량이 있을 때만 적힌다.
        let mend = SkillForm {
            heal: 40,
            radius: 0.0,
            ..SkillForm::new("기도")
        };
        let (r, d) = patch(&r, &d, 9, &Edit::Skill(mend.clone())).unwrap();
        assert!(r.contains("9: (range: 2.0, cooldown_ms: 1000, damage_mult: 1.0, heal: 40),"));
        assert_eq!(table_forms(&r, &d).unwrap().skills[&9], mend);
        let forms = table_forms(&r, &d).unwrap();
        assert_eq!(forms.items[&503], item);
        assert_eq!(forms.skills[&5], skill);
        // 이름은 표시 파일에만 — 규칙 파일에 이름이 들어가지 않는다.
        assert!(!r.contains("화살") && d.contains("화살"));
    }

    #[test]
    fn a_loot_table_that_names_a_missing_item_is_refused() {
        let (rules, display) = repo_texts();
        let rows = vec![LootRow {
            item: 77_777,
            count: 1,
            chance_per_mille: 1000,
        }];
        let err = patch(&rules, &display, 1, &Edit::Loot(rows)).unwrap_err();
        assert!(err.contains("77777"), "{err}");
    }

    #[test]
    fn loot_rows_can_be_emptied_and_refilled() {
        let (rules, display) = repo_texts();
        let (r, d) = patch(&rules, &display, 1, &Edit::Loot(Vec::new())).unwrap();
        assert!(table_forms(&r, &d).unwrap().loot[&1].is_empty());
        let rows = vec![LootRow {
            item: 501,
            count: 2,
            chance_per_mille: 1000,
        }];
        let (r, d) = patch(&r, &d, 1, &Edit::Loot(rows.clone())).unwrap();
        assert_eq!(table_forms(&r, &d).unwrap().loot[&1], rows);
    }
}
