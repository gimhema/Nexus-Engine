//! 게임 UI — UI 디자이너가 만든 화면(`<프로젝트>/ui/`)을 `nexus-ui` 로 띄운다.
//!
//! | | |
//! |---|---|
//! | 파일 | 프로젝트의 `ui/` 가 먼저, 없는 파일만 `nexus_ui::builtin` |
//! | 값 | [`values`] 가 월드·설정을 카탈로그 이름으로 옮긴다 — UI 는 읽기만 한다 |
//! | 이벤트 | [`Command::parse`] 로 뜻을 읽고 `app.rs` 가 처리한다 |
//! | 화면 스택 | `main_menu` → `hud` (+ `scope` · `pause` · `settings` · `result`) |
//! | 크기 | 물리 픽셀 그대로. 4K 는 테마 배율 2, 아주 작은 뷰는 줄여 그린다 ([`fit`]) |
//!
//! 보관함·부품·조합 화면의 값은 `armory.rs` 가 채운다. 아직 게임에 없는 것(실드·크레딧)은 빈 값(0 · 1 · 「일반」)을 준다 — 지어내지 않는다.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use nexus_assets::Image;
use nexus_core::Vec3;
use nexus_render::{RenderCommand, Renderer, TextureId};
use nexus_ui::{
    Catalog, IMAGES_SUBDIR, PARTS_SUBDIR, Row, SCREEN_EXT, Screen, THEME_FILE, Theme, UI_DIR, Ui,
    UiEvent, UiInput, Value, ValueMap, Widget, WidgetKind, builtin, check_project,
    count_draw_calls,
};

use crate::armory::{Act, Armory};
use crate::loot::{Arsenal, LootTable};
use crate::perf::FrameStats;
use crate::settings::{CROSSHAIR_COLORS, Rgba, Settings};
use crate::sim::element::Reaction;
use crate::sim::{Enemy, State, World};
use crate::slots;
use crate::spec::{Element, GameSpec, GoalKind, Rarity, WeaponSpec};

/// 기록 문장에 쓰이는 글자 — 플레이 중에 글자판을 다시 굽지 않게 미리 넣는다.
const LOG_CHARS: &str =
    "처치 에게 쓰러졌다 자기 폭발에 추락했다 승리! 저장된 진행이 없어 새로 시작 초 m";

/// 게임이 더한 기본 화면 — `(이름, 내용, 부품인가)`. 전투 화면과 카드는 `ui_samples/weapon_system` 에서 왔다.
const GAME_SCREENS: [(&str, &str, bool); 46] = [
    ("saves", include_str!("../ui/saves.ui.ron"), false),
    (
        "save_row",
        include_str!("../ui/parts/save_row.ui.ron"),
        true,
    ),
    ("tools", include_str!("../ui/tools.ui.ron"), false),
    (
        "tool_row",
        include_str!("../ui/parts/tool_row.ui.ron"),
        true,
    ),
    ("new_game", include_str!("../ui/new_game.ui.ron"), false),
    (
        "starter_row",
        include_str!("../ui/parts/starter_row.ui.ron"),
        true,
    ),
    (
        "cost_row",
        include_str!("../ui/parts/cost_row.ui.ron"),
        true,
    ),
    ("nest", include_str!("../ui/nest.ui.ron"), false),
    (
        "resource_card",
        include_str!("../ui/parts/resource_card.ui.ron"),
        true,
    ),
    (
        "pickup_card",
        include_str!("../ui/parts/pickup_card.ui.ron"),
        true,
    ),
    ("rest", include_str!("../ui/rest.ui.ron"), false),
    ("pad_row", include_str!("../ui/parts/pad_row.ui.ron"), true),
    (
        "module_row",
        include_str!("../ui/parts/module_row.ui.ron"),
        true,
    ),
    (
        "warp_row",
        include_str!("../ui/parts/warp_row.ui.ron"),
        true,
    ),
    ("craft", include_str!("../ui/craft.ui.ron"), false),
    ("ship", include_str!("../ui/ship.ui.ron"), false),
    (
        "upgrade_row",
        include_str!("../ui/parts/upgrade_row.ui.ron"),
        true,
    ),
    (
        "recipe_row",
        include_str!("../ui/parts/recipe_row.ui.ron"),
        true,
    ),
    (
        "queue_row",
        include_str!("../ui/parts/queue_row.ui.ron"),
        true,
    ),
    (
        "quick_item_slot",
        include_str!("../ui/parts/quick_item_slot.ui.ron"),
        true,
    ),
    (
        "proc_row",
        include_str!("../ui/parts/proc_row.ui.ron"),
        true,
    ),
    (
        "mission_desc",
        include_str!("../ui/parts/mission_desc.ui.ron"),
        true,
    ),
    (
        "mission_camp_row",
        include_str!("../ui/parts/mission_camp_row.ui.ron"),
        true,
    ),
    (
        "mission_res_row",
        include_str!("../ui/parts/mission_res_row.ui.ron"),
        true,
    ),
    ("map", include_str!("../ui/map.ui.ron"), false),
    ("hud", include_str!("../ui/hud.ui.ron"), false),
    (
        "weapon_card",
        include_str!("../ui/parts/weapon_card.ui.ron"),
        true,
    ),
    (
        "weapon_row",
        include_str!("../ui/parts/weapon_row.ui.ron"),
        true,
    ),
    (
        "status_row",
        include_str!("../ui/parts/status_row.ui.ron"),
        true,
    ),
    ("log_row", include_str!("../ui/parts/log_row.ui.ron"), true),
    ("mission", include_str!("../ui/mission.ui.ron"), false),
    ("loadout", include_str!("../ui/loadout.ui.ron"), false),
    ("inventory", include_str!("../ui/inventory.ui.ron"), false),
    ("dismantle", include_str!("../ui/dismantle.ui.ron"), false),
    ("weapon_mod", include_str!("../ui/weapon_mod.ui.ron"), false),
    ("traits", include_str!("../ui/traits.ui.ron"), false),
    (
        "trait_row",
        include_str!("../ui/parts/trait_row.ui.ron"),
        true,
    ),
    (
        "equip_slot_row",
        include_str!("../ui/parts/equip_slot_row.ui.ron"),
        true,
    ),
    (
        "stash_cell",
        include_str!("../ui/parts/stash_cell.ui.ron"),
        true,
    ),
    (
        "weapon_card_mini",
        include_str!("../ui/parts/weapon_card_mini.ui.ron"),
        true,
    ),
    (
        "reward_row",
        include_str!("../ui/parts/reward_row.ui.ron"),
        true,
    ),
    (
        "mod_slot_row",
        include_str!("../ui/parts/mod_slot_row.ui.ron"),
        true,
    ),
    (
        "mod_part_row",
        include_str!("../ui/parts/mod_part_row.ui.ron"),
        true,
    ),
    (
        "mod_stat_row",
        include_str!("../ui/parts/mod_stat_row.ui.ron"),
        true,
    ),
    (
        "preset_row",
        include_str!("../ui/parts/preset_row.ui.ron"),
        true,
    ),
    (
        "mission_row",
        include_str!("../ui/parts/mission_row.ui.ron"),
        true,
    ),
];

/// 무기 화면의 그림.
macro_rules! images {
    ($($name:literal),* $(,)?) => {
        [$(($name, include_bytes!(concat!("../ui/images/", $name, ".png")).as_slice())),*]
    };
}
const GAME_IMAGES: [(&str, &[u8]); 67] = images![
    "cmp_boss",
    "cmp_broken",
    "cmp_camp",
    "cmp_module",
    "cmp_node",
    "cmp_ship",
    "cmp_warp",
    "comp_combat",
    "comp_maker",
    "item_ammo_box",
    "item_grapple",
    "item_injector",
    "item_jump_pack",
    "item_shield",
    "proc_baton",
    "proc_first",
    "proc_last",
    "proc_streak",
    "region_wasteland",
    "loot_btn_primary",
    "mod_harvester",
    "mod_turret",
    "mod_warp",
    "pad_base",
    "pad_node",
    "pad_outpost",
    "res_core",
    "res_crystal",
    "res_iron",
    "res_resin",
    "state_broken",
    "state_idle",
    "state_work",
    "blank",
    "el_cold",
    "el_fire",
    "el_physical",
    "el_shock",
    "el_virus",
    "mark_down",
    "mark_none",
    "mark_same",
    "mark_up",
    "mat_common",
    "part_barrel",
    "part_magazine",
    "part_sight",
    "part_stock",
    "re_emp",
    "re_explosion",
    "re_radiation",
    "strip_common",
    "strip_epic",
    "strip_legendary",
    "strip_rare",
    "strip_uncommon",
    "wp_assault_rifle",
    "wp_grenade_launcher",
    "wp_pistol",
    "wp_plasma_rifle",
    "wp_rocket_launcher",
    "wp_shotgun",
    "wp_smg",
    "up_foundry",
    "up_hangar",
    "up_storage",
    "wp_sniper_rifle"
];

/// 버튼·판의 겉모습 — 디자이너가 고친 것. 프로젝트의 `theme.ron` 이 있으면 그쪽을 쓴다.
const GAME_THEME: &str = include_str!("../ui/theme.ron");

thread_local! {
    /// 프로젝트의 `ui/images` 에 있는 그림들과, 몇 번째로 읽은 것인지. 화면을 다시 읽을 때마다 바뀐다.
    static OWN_IMAGES: RefCell<(u32, BTreeMap<String, PathBuf>)> = const { RefCell::new((0, BTreeMap::new())) };
}

/// 그림의 PNG — 프로젝트의 것이 먼저.
#[must_use]
pub fn picture_bytes(name: &str) -> Option<Cow<'static, [u8]>> {
    let own = OWN_IMAGES.with_borrow(|(_, own)| own.get(name).cloned());
    if let Some(bytes) = own.and_then(|path| std::fs::read(path).ok()) {
        return Some(Cow::Owned(bytes));
    }
    GAME_IMAGES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, b)| Cow::Borrowed(*b))
}

/// 그림을 몇 번째로 읽었나 — 올려 둔 것을 새로 올릴 때를 안다.
#[must_use]
pub fn pictures_read() -> u32 {
    OWN_IMAGES.with_borrow(|(n, _)| *n)
}

/// 내장 그림이나 프로젝트의 그림에 있는 이름인가.
#[must_use]
pub fn has_image(name: &str) -> bool {
    GAME_IMAGES.iter().any(|(n, _)| *n == name)
        || OWN_IMAGES.with_borrow(|(_, own)| own.contains_key(name))
}

/// 무기 화면이 쓰는 값과 목록의 이름.
const WEAPON_CATALOG: &str = include_str!("../ui/weapon_catalog.json");

/// 월드맵이 더한 목록과 이벤트 — 예전 카탈로그 파일에 없으면 채운다.
fn extend_catalog(c: &mut Catalog) {
    let more = Catalog::from_json(WEAPON_CATALOG).expect("내장 카탈로그");
    for v in more.values {
        if !c.values.iter().any(|x| x.name == v.name) {
            c.values.push(v);
        }
    }
    for l in more.lists {
        match c.lists.iter_mut().find(|x| x.name == l.name) {
            Some(old) => {
                for f in l.fields {
                    if !old.fields.iter().any(|x| x.name == f.name) {
                        old.fields.push(f);
                    }
                }
            }
            None => c.lists.push(l),
        }
    }
    for e in more.events {
        if c.event_def(&e.name).is_none() {
            c.events.push(e);
        }
    }
    use nexus_ui::ValueType::{Int, Text};
    let field = |(name, ty): (&str, nexus_ui::ValueType)| nexus_ui::FieldDef {
        name: name.to_owned(),
        ty,
        label: String::new(),
    };
    type Fields = &'static [(&'static str, nexus_ui::ValueType)];
    let lists: [(&str, &str, Fields); 1] = [(
        "missions",
        "출격할 수 있는 지역",
        &[("slot", Int), ("name", Text), ("detail", Text)],
    )];
    for (name, label, fields) in lists {
        if c.list_def(name).is_none() {
            c.lists.push(nexus_ui::ListDef {
                name: name.to_owned(),
                label: label.to_owned(),
                fields: fields.iter().copied().map(field).collect(),
                sample: Vec::new(),
            });
        }
    }
    if c.event_def("travel").is_none() {
        c.events.push(nexus_ui::EventDef {
            name: String::from("travel"),
            label: String::from("출격"),
            args: vec![nexus_ui::ArgDef {
                name: String::from("slot"),
                ty: Int,
                label: String::new(),
            }],
        });
    }
}

/// 디스크(또는 내장)에서 읽은 UI 한 벌.
struct Assets {
    theme: Theme,
    catalog: Catalog,
    screens: BTreeMap<String, Screen>,
    parts: BTreeMap<String, Screen>,
    images: BTreeMap<String, Image>,
    /// 못 읽은 파일과 바인딩 검사 결과.
    problems: Vec<String>,
}

/// `dir` 안에서 이름이 `ext` 로 끝나는 파일 — `(ext 를 뺀 이름, 경로)`.
fn files(dir: &Path, ext: &str) -> Vec<(String, PathBuf)> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let id = path.file_name()?.to_str()?.strip_suffix(ext)?.to_owned();
            Some((id, path))
        })
        .collect()
}

impl Assets {
    fn load(project: &Path) -> Self {
        let mut a = Self {
            theme: Theme::from_ron(GAME_THEME).expect("내장 테마"),
            catalog: Catalog::hypertrigger_default(),
            screens: builtin::default_screens(),
            parts: builtin::default_parts(),
            images: builtin::default_images(),
            problems: Vec::new(),
        };
        for (name, bytes) in GAME_IMAGES {
            let img = Image::decode_png(bytes).expect("내장 그림");
            a.images
                .insert(format!("{UI_DIR}/{IMAGES_SUBDIR}/{name}.png"), img);
        }
        // 게임이 더한 화면 — 프로젝트에 같은 이름이 있으면 아래에서 덮인다
        for (id, text, part) in GAME_SCREENS {
            let screen = Screen::from_ron(text).expect("내장 화면");
            if part { &mut a.parts } else { &mut a.screens }.insert(id.to_owned(), screen);
        }
        let dir = project.join(UI_DIR);
        let mut problems = Vec::new();
        let mut fail = |path: &Path, e: String| problems.push(format!("{}: {e}", path.display()));

        let path = dir.join(THEME_FILE);
        if let Ok(text) = std::fs::read_to_string(&path) {
            match Theme::from_ron(&text) {
                Ok(t) => a.theme = t,
                Err(e) => fail(&path, e.to_string()),
            }
        }
        let path = dir.join("catalog.json");
        if let Ok(text) = std::fs::read_to_string(&path) {
            match Catalog::from_json(&text) {
                Ok(c) => a.catalog = c,
                Err(e) => fail(&path, e.to_string()),
            }
        }
        for (from, into) in [
            (dir.clone(), &mut a.screens),
            (dir.join(PARTS_SUBDIR), &mut a.parts),
        ] {
            for (id, path) in files(&from, SCREEN_EXT) {
                let read = std::fs::read_to_string(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|t| Screen::from_ron(&t).map_err(|e| e.to_string()));
                match read {
                    Ok(s) => {
                        into.insert(id, s);
                    }
                    Err(e) => fail(&path, e),
                }
            }
        }
        let mut own = BTreeMap::new();
        for (id, path) in files(&dir.join(IMAGES_SUBDIR), ".png") {
            let read = std::fs::read(&path)
                .map_err(|e| e.to_string())
                .and_then(|b| Image::decode_png(&b).map_err(|e| e.to_string()));
            match read {
                Ok(img) => {
                    a.images
                        .insert(format!("{UI_DIR}/{IMAGES_SUBDIR}/{id}.png"), img);
                    own.insert(id, path);
                }
                Err(e) => fail(&path, e),
            }
        }
        OWN_IMAGES.with_borrow_mut(|(n, images)| {
            *n += 1;
            *images = own;
        });
        if let Some(hud) = a.screens.get_mut("hud") {
            slots::attach(hud, &a.parts);
        }

        extend_catalog(&mut a.catalog);
        let keys: BTreeSet<String> = a.images.keys().cloned().collect();
        let report = check_project(&a.screens, &a.parts, &a.catalog, &a.theme, &keys);
        problems.extend(
            report
                .issues
                .iter()
                // 게임이 넣은 부품은 프로젝트가 화면을 바꾸면 남을 수 있다
                .filter(|i| {
                    let spare = |(id, _, part): &(&str, &str, bool)| {
                        *part && i.screen == format!("parts/{id}")
                    };
                    !(i.message.contains("쓰이지 않습니다") && GAME_SCREENS.iter().any(spare))
                })
                .map(|i| format!("[{:?}] {}: {}", i.severity, i.screen, i.message)),
        );
        a.problems = problems;
        a
    }
}

/// UI 이벤트의 뜻.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    StartGame,
    LoadGame,
    /// 새 게임 화면 — 시작 무기 고르기 (0 부터) · 시작.
    PickStarter(usize),
    /// 난이도 고르기 (0 부터).
    PickDifficulty(usize),
    BeginGame,
    /// 불러오기 화면 — 저장 고르기 (보이는 줄, 0 부터) · 쪽 넘기기 · 이어 하기.
    PickSave(usize),
    SavesPage(i64),
    ResumeSave,
    QuitGame,
    Resume,
    Restart,
    Pause,
    Observe,
    /// 0 부터.
    SelectWeapon(usize),
    /// 출격 화면의 몇째 지역 (0 부터).
    Travel(usize),
    /// 출격 화면에서 지역을 고른다 (0 부터) · 고른 곳으로 떠난다.
    PickMission(usize),
    Depart,
    /// 다음(1)·이전(-1) 무기.
    StepWeapon(i64),
    OpenScreen(String),
    CloseScreen,
    CycleDisplayMode(i64),
    CycleResolution(i64),
    StepMouseSens(f32),
    StepAdsSens(f32),
    CycleCrosshairColor(i64),
    StepCrosshairGap(f32),
    ToggleCrosshairDot,
    ResetSettings,
    ApplySettings,
    /// 보관함·부품·조합 화면.
    Armory(Act),
}

impl Command {
    /// 이름과 인자를 읽는다. 모르는 이름이거나 인자가 틀리면 `None`.
    #[must_use]
    pub fn parse(ev: &UiEvent) -> Option<Self> {
        let number = || ev.args.first().and_then(Value::as_f64);
        let int = || number().map(|v| v as i64);
        let float = || number().map(|v| v as f32);
        Some(match ev.name.as_str() {
            "start_game" => Self::StartGame,
            "load_game" => Self::LoadGame,
            "pick_starter" => Self::PickStarter(usize::try_from(int()? - 1).ok()?),
            "pick_difficulty" => Self::PickDifficulty(usize::try_from(int()? - 1).ok()?),
            "begin_game" => Self::BeginGame,
            "pick_save" => Self::PickSave(usize::try_from(int()? - 1).ok()?),
            "saves_page_step" => Self::SavesPage(int()?),
            "resume_save" => Self::ResumeSave,
            "quit_game" => Self::QuitGame,
            "resume" => Self::Resume,
            "restart" => Self::Restart,
            "pause" => Self::Pause,
            "quit_to_observe" => Self::Observe,
            "select_weapon" => Self::SelectWeapon(usize::try_from(int()? - 1).ok()?),
            "travel" => Self::Travel(usize::try_from(int()? - 1).ok()?),
            "select_mission" => Self::PickMission(usize::try_from(int()? - 1).ok()?),
            "depart" => Self::Depart,
            "next_weapon" => Self::StepWeapon(1),
            "prev_weapon" => Self::StepWeapon(-1),
            "open_screen" => Self::OpenScreen(ev.args.first()?.as_str()?.to_owned()),
            "close_screen" => Self::CloseScreen,
            "cycle_display_mode" => Self::CycleDisplayMode(int()?),
            "cycle_resolution" => Self::CycleResolution(int()?),
            "step_mouse_sens" => Self::StepMouseSens(float()?),
            "step_ads_sens" => Self::StepAdsSens(float()?),
            "cycle_crosshair_color" => Self::CycleCrosshairColor(int()?),
            "step_crosshair_gap" => Self::StepCrosshairGap(float()?),
            "toggle_crosshair_dot" => Self::ToggleCrosshairDot,
            "reset_settings" => Self::ResetSettings,
            "apply_settings" => Self::ApplySettings,
            _ => Self::Armory(Act::parse(ev)?),
        })
    }
}

/// 싸울 때만 뜻이 있는 전투 화면의 위젯.
const COMBAT_WIDGETS: [&str; 3] = ["crosshair", "ammo_panel", "weapons_panel"];

/// 조준점 모양 — 설정에서 온다.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Reticle {
    color: Rgba,
    gap: f32,
    dot: bool,
}

impl Reticle {
    fn of(s: &Settings) -> Self {
        Self {
            color: CROSSHAIR_COLORS[s.crosshair_color].1,
            gap: s.crosshair_gap as f32,
            dot: s.crosshair_dot,
        }
    }

    /// 화면의 조준점 위젯에 입힌다. 설정 화면 미리보기의 벌어짐은 `crosshair_gap_ratio` 에 묶여 있어 색만 바꾼다.
    fn paint(self, widgets: &mut [Widget]) {
        for w in widgets {
            match (w.id.as_str(), &mut w.kind) {
                (
                    "crosshair",
                    WidgetKind::Crosshair {
                        color, gap, dot, ..
                    },
                ) => {
                    *color = self.color;
                    *gap = self.gap;
                    *dot = self.dot;
                }
                ("xhair_preview_reticle", WidgetKind::Crosshair { color, .. })
                | ("xhair_preview_dot", WidgetKind::Fill { color, .. }) => *color = self.color,
                _ => {}
            }
            self.paint(&mut w.children);
        }
    }
}

/// `source` 를 보여 주는 목록의 최대 줄 수 (없으면 `None`).
fn list_rows(widgets: &[Widget], source: &str) -> Option<usize> {
    widgets.iter().find_map(|w| match &w.kind {
        WidgetKind::List {
            source: s,
            max_items: Some(n),
            ..
        } if s == source => Some(*n as usize),
        _ => list_rows(&w.children, source),
    })
}

/// `need` 가 다 들어가게 줄이는 배율.
fn shrink(w: f32, h: f32, need: (f32, f32)) -> f32 {
    (w / need.0).min(h / need.1).clamp(0.3, 1.0)
}

/// 뷰 크기에 맞는 `(테마에 곱할 정수 배율, 그린 뒤 줄이는 배율)`.
///
/// 렌더러가 텍스처를 최근접으로 읽어 소수 배율은 글자가 깨진다 — 키우는 것은 정수 배율로 글자를 다시
/// 굽고, 줄이는 것은 설정 화면(640×564)이 안 들어가는 작은 뷰에서만 한다.
#[must_use]
pub fn fit(w: f32, h: f32) -> (u32, f32) {
    let up = (w / 1920.0).min(h / 1080.0).round().max(1.0);
    (up as u32, shrink(w, h, (680.0, 580.0)))
}

/// 뷰 크기와, 거기서 위젯이 놓인 자리.
type Placed = ((f32, f32), Option<[f32; 4]>);

/// 게임 UI — 화면 스택과 그 재료.
#[derive(Debug)]
pub struct GameUi {
    /// 비전투(3인칭 대기실) — 전투 화면에서 조준점과 무기 칸을 뺀다.
    calm: bool,
    ui: Ui,
    catalog: Catalog,
    screens: BTreeMap<String, Screen>,
    /// 아직 GPU 에 올리지 않은 그림.
    pending: BTreeMap<String, Image>,
    /// `compass_rect` 가 찾아 둔 것 — 뷰 크기와 자리.
    placed: Option<Placed>,
    textures: BTreeMap<String, TextureId>,
    base_scale: u32,
    reticle: Reticle,
    glyphs_failed: bool,
    /// 마지막 프레임의 드로우 콜과 CPU 시간 (ms) — 성능 표시용 (예산: 20 · 0.30).
    pub cost: (usize, f32),
}

impl GameUi {
    /// 프로젝트의 UI 를 읽는다. 둘째 값은 알릴 문제들. GPU 에는 [`prepare`](Self::prepare) 가 올린다.
    #[must_use]
    pub fn load(project: &Path, spec: &GameSpec, settings: &Settings) -> (Self, Vec<String>) {
        let a = Assets::load(project);
        let mut ui = Ui::new(a.theme);
        match korean_font(&ui.theme().font.candidates) {
            Some((_, bytes)) => ui.set_font_bytes(bytes),
            None => eprintln!("게임 UI 글꼴을 찾지 못함 (HT_UI_FONT 로 지정 가능)"),
        }
        ui.set_parts(a.parts);
        ui.note_text(LOG_CHARS);
        let mut this = Self {
            base_scale: ui.theme().scale.max(1),
            ui,
            catalog: a.catalog,
            screens: a.screens,
            pending: a.images,
            placed: None,
            textures: BTreeMap::new(),
            calm: false,
            reticle: Reticle::of(settings),
            glyphs_failed: false,
            cost: (0, 0.0),
        };
        this.note_spec(spec);
        (this, a.problems)
    }

    /// 디자이너가 고친 파일을 다시 읽는다 — 열려 있는 화면은 그대로 두고 내용만 바꾼다.
    pub fn reload(&mut self, project: &Path, spec: &GameSpec, settings: &Settings) -> Vec<String> {
        let (next, problems) = Self::load(project, spec, settings);
        // 글자판은 `Ui` 안에 있어 밖에서 풀 수 없다 — 옛 `Ui` 를 살려 재료만 갈아 끼운다
        self.ui.set_theme(next.ui.theme().clone());
        self.ui.set_parts(next.ui.parts().clone());
        self.base_scale = next.base_scale;
        self.catalog = next.catalog;
        self.screens = next.screens;
        self.placed = None;
        self.pending = next.pending;
        self.reticle = next.reticle;
        self.glyphs_failed = false;
        self.refresh_open();
        problems
    }

    /// 명세의 글자를 미리 글자판에 넣는다 — 플레이 중 처음 보는 이름으로 끊기지 않게.
    pub fn note_spec(&mut self, spec: &GameSpec) {
        self.ui.note_text(&spec.goal.text);
        for w in &spec.weapons {
            self.ui.note_text(&w.name);
        }
        for e in &spec.enemies {
            self.ui.note_text(&e.name);
        }
    }

    /// 전리품에 나올 수 있는 글자를 미리 넣는다.
    pub fn note_loot(&mut self, table: &LootTable) {
        self.ui.note_text("고른 무기 피해 초당 발 탄창 번 칸 / m");
        self.ui.note_text(crate::saves::LETTERS);
        for w in table.bodies() {
            self.ui.note_text(&w.name);
        }
        self.ui
            .note_text("0123456789.%×/— 화염빙결전격맹독일반고급희귀영웅전설즉발산탄투사체폭발무한 획득 보관함으로 교체 처치 경험치 레벨 달성 진입 Lv.");
        for r in &table.parts.parts {
            self.ui.note_text(&r.name);
            self.ui.note_text("단계");
        }
        for t in &table.traits.traits {
            self.ui.note_text(&t.name);
            for rank in 1..=t.max() {
                self.ui.note_text(&t.describe(rank));
            }
        }
        for l in &table.traits.lines {
            self.ui.note_text(&l.name);
            self.ui.note_text(&l.text);
        }
        self.ui
            .note_text("용의 둥지 — 지원 사격 성과급 — 탄 도구 잡동사니가 모자란다 설치물이 없다 환급 꾀주머니 뒤집기 출혈 칼바람 땅에 서서 놓아야 한다 파괴됨 기본 증식 통 통 통 점착폭탄 벙커버스터 미니건 속성 방사기 유탄 발사기 저격총 지뢰 속박 역장 닿으면 터져 둘레에 피해를 준다 터지며 여러 개로 갈라진다 사방으로 튀며 튕길 때마다 적에게 붙어 잠시 뒤 붙어서 파고든 뒤 넓게 가까운 적을 빠르게 쏜다 적들에게 도구 속성을 뿜는다 모인 유탄을 멀리 있는 한 발씩 밟으면 둘레의 묶었다가 보스도 묶는다 다가온 느리게 하며 없음 누르면 종류가 바뀝니다 「개조 도면」을 찍으면 종류를 바꿀 수 있습니다 특성에서 찍으면 쓸 수 있습니다 갈고리 사냥 — 약점이 열렸다 적응형 장갑 — 잠시 무적 불굴의 의지 처치하면 살아난다 다시 일어섰다 끝내 쓰러졌다 처치해야 아직이다 버텼다 액티브를 누르면 넣고 빼고, 두 칸을 누르면 차례가 바뀝니다 빈 번 빼 둠 손을 쓰고 있다 비서가 없다 무기가 탄이 막혀 있다 돌아갈 때가 상태가 걸린 적을 조준한다 둘레에 적이 기계 적에게만 듣는다 액티브 장착은 준비 중 · 포인트 부족 완료 최대 아래 티어에 더 복합 액티브 도구 / 장비 칸 개 되돌리기는 언제든 무료입니다 대기실에서 할 수 있습니다 무기를 고르세요 특성 [K] + ◆");
        for t in table.options.texts() {
            self.ui.note_text(t);
        }
    }

    /// 함선 화면에 나올 수 있는 글자를 미리 넣는다.
    pub fn note_nest(&mut self, table: &crate::nest::NestTable) {
        self.ui.note_text("기지자원전초리비어있음분당가득참지금는곳함선곁의거점으로가길목착륙중고치면바로반영됩니다하이대펼쳐집쉬체력과탄차정한적돌아옵모듈을르세요놓에수없습미남은더른발견했창고찼·+/m고장수리먼저치공격받막아냈다습쪽으로적노기계코어[F]앞뒤왼오른경작동멈춤창가득소모품제조비서만드는중맡긴일이없습니다자원을기다리채워두었가진수더지닐모자랍계속개초[HJ]");
        for t in table.texts() {
            self.ui.note_text(t);
        }
    }

    /// 화면에 쓸 수 있는 그림이 있는가 — 내장 그림이나 프로젝트의 `ui/images`.
    #[must_use]
    pub fn has_picture(&self, name: &str) -> bool {
        let path = format!("{UI_DIR}/{IMAGES_SUBDIR}/{name}.png");
        self.pending.contains_key(&path) || self.textures.contains_key(&path)
    }

    /// 던전의 이름들을 미리 글자판에 넣는다.
    pub fn note_dungeons(&mut self, table: &crate::dungeons::Dungeons) {
        for name in table.names() {
            self.ui.note_text(name);
        }
    }

    /// 맵에 적힌 글자를 미리 글자판에 넣는다.
    pub fn note_place(&mut self, place: &crate::sim::Place) {
        self.ui
            .note_text("0123456789/ × m · 거점 진입 제압 출격 콘솔에서 지역을 고른다 준비 중");
        self.ui.note_text(crate::field::LETTERS);
        self.ui.note_text(crate::progress::LETTERS);
        self.ui.note_text(crate::dungeons::LETTERS);
        for e in place.incidents.iter().flat_map(|p| &p.events) {
            self.ui.note_text(&e.name);
            self.ui.note_text(&e.text);
            self.ui.note_text(e.leader.as_deref().unwrap_or(""));
        }
        self.ui.note_text(crate::shipyard::LETTERS);
        self.ui.note_text(&place.objective);
        for text in place
            .camps
            .iter()
            .map(|c| &c.name)
            .chain(place.regions.iter().map(|r| &r.name))
            .chain(place.interacts.iter().map(|i| &i.label))
            .chain((place.missions.iter()).flat_map(|m| [&m.name, &m.detail, &m.about]))
            .chain((place.missions.iter()).flat_map(|m| m.camps.iter().map(|c| &c.name)))
        {
            self.ui.note_text(text);
        }
    }

    fn styled(&self, id: &str) -> Option<Screen> {
        let mut screen = self.screens.get(id)?.clone();
        self.reticle.paint(&mut screen.widgets);
        if self.calm && id == "hud" {
            screen
                .widgets
                .retain(|w| !COMBAT_WIDGETS.contains(&w.id.as_str()) && !slots::is_slot(&w.id));
        }
        Some(screen)
    }

    fn refresh_open(&mut self) {
        let ids: Vec<String> = self.ui.stack_ids().into_iter().map(str::to_owned).collect();
        for id in ids {
            if let Some(screen) = self.styled(&id) {
                self.ui.replace_screen(&id, screen);
            }
        }
    }

    /// 전투 화면의 칸 가운데 부품으로 그리는 것.
    #[must_use]
    pub fn slots(&self) -> slots::Drawn {
        slots::drawn(self.screens.get("hud"))
    }

    /// 비전투인지 알린다 (바뀌었을 때만 열린 화면을 고친다).
    pub fn set_calm(&mut self, calm: bool) {
        if calm != self.calm {
            self.calm = calm;
            self.refresh_open();
        }
    }

    /// 조준점 설정을 입힌다 (바뀌었을 때만 열린 화면을 고친다).
    pub fn set_reticle(&mut self, settings: &Settings) {
        let next = Reticle::of(settings);
        if next != self.reticle {
            self.reticle = next;
            self.refresh_open();
        }
    }

    /// 화면을 맨 위에 연다. 없는 화면이면 `false`.
    pub fn open(&mut self, id: &str) -> bool {
        let Some(screen) = self.styled(id) else {
            return false;
        };
        self.ui.push(id, screen);
        true
    }

    /// 이 화면만 남긴다.
    pub fn show_only(&mut self, id: &str) {
        self.ui.clear();
        self.open(id);
    }

    /// 보관함·부품·조합 화면이 열려 있다.
    #[must_use]
    pub fn browsing(&self) -> bool {
        crate::armory::SCREENS.iter().any(|s| self.is_open(s))
    }

    /// 이미 열려 있는 화면이면 그 위의 것을 닫고 돌아간다.
    pub fn back_to(&mut self, id: &str) -> bool {
        let open = self.is_open(id);
        while open && self.top() != Some(id) {
            self.close_top();
        }
        open
    }

    pub fn close_top(&mut self) {
        self.ui.pop();
    }

    pub fn clear(&mut self) {
        self.ui.clear();
    }

    /// 맨 위 화면.
    #[must_use]
    pub fn top(&self) -> Option<&str> {
        self.ui.top().map(|(id, _)| id)
    }

    #[must_use]
    pub fn is_open(&self, id: &str) -> bool {
        self.ui.stack_ids().contains(&id)
    }

    /// 나침반 띠가 놓인 자리 (물리 픽셀, 왼쪽·위·너비·높이).
    pub fn compass_rect(&mut self, view: (f32, f32)) -> Option<[f32; 4]> {
        if self.placed.as_ref().is_none_or(|(at, ..)| *at != view) {
            let k = fit(view.0, view.1).1;
            // 감춘 위젯은 자리가 없다
            let mut shown = ValueMap::default();
            shown.set("compass_show", Value::Bool(true));
            let laid = self.screens.get("hud").map(|s| {
                let size = (view.0 / k, view.1 / k);
                self.ui.layout_screen(s, &shown, size, None)
            });
            let found = (laid.iter().flatten())
                .find(|l| l.widget_id == "compass_strip")
                .map(|l| [l.rect.x * k, l.rect.y * k, l.rect.w * k, l.rect.h * k]);
            self.placed = Some((view, found));
        }
        self.placed.as_ref()?.1
    }

    /// 화면 `id` 의 위젯이 놓인 자리 (물리 픽셀) — 게임이 직접 그리는 곳.
    #[must_use]
    pub fn widget_rect(&self, id: &str, widget: &str, view: (f32, f32)) -> Option<[f32; 4]> {
        let k = fit(view.0, view.1).1;
        let size = (view.0 / k, view.1 / k);
        let laid = self
            .ui
            .layout_screen(self.screens.get(id)?, &ValueMap::default(), size, None);
        laid.iter()
            .find(|l| l.widget_id == widget)
            .map(|l| [l.rect.x * k, l.rect.y * k, l.rect.w * k, l.rect.h * k])
    }

    /// 전투 위에 얹는 화면(조준경·결과)을 월드 상태에 맞춘다.
    pub fn sync(&mut self, state: State, scoped: bool) {
        match self.top() {
            // 결과를 보는 중에 게임이 다시 세워졌다 (되돌리기·생성 완료)
            Some("result") if state == State::Playing => self.close_top(),
            Some("scope") if !scoped || state != State::Playing => self.close_top(),
            _ => {}
        }
        if self.top() == Some("hud") {
            if state != State::Playing {
                self.open("result");
            } else if scoped {
                self.open("scope");
            }
        }
    }

    #[must_use]
    pub fn wants_pause(&self) -> bool {
        self.ui.wants_pause()
    }

    #[must_use]
    pub fn wants_cursor(&self) -> bool {
        self.ui.wants_cursor()
    }

    /// 전투 화면의 목록 줄 수 — `(무기, 기록)`.
    #[must_use]
    pub fn hud_rows(&self) -> (usize, usize) {
        let rows = |source| {
            self.screens
                .get("hud")
                .and_then(|s| list_rows(&s.widgets, source))
                .unwrap_or(usize::MAX)
        };
        (rows("weapons"), rows("log"))
    }

    /// 그림을 올리고 글자판을 맞춘다. **프레임 바깥에서** 부른다.
    pub fn prepare(&mut self, renderer: &mut dyn Renderer, view: (f32, f32), values: &ValueMap) {
        for (path, img) in std::mem::take(&mut self.pending) {
            match renderer.load_texture(&img.desc(&path)) {
                Ok(tex) => {
                    self.ui
                        .register_texture(path.clone(), tex, (img.width(), img.height()));
                    if let Some(old) = self.textures.insert(path, tex) {
                        let _ = renderer.unload_texture(old);
                    }
                }
                Err(e) => eprintln!("UI 그림 {path} 을 올리지 못함 — {e}"),
            }
        }
        if self.ui.top().is_none() {
            return;
        }
        let scale = self.base_scale * fit(view.0, view.1).0;
        if self.ui.theme().scale != scale {
            let mut theme = self.ui.theme().clone();
            theme.scale = scale;
            self.ui.set_theme(theme);
        }
        self.ui.note_catalog_values(&self.catalog, values);
        if !self.glyphs_failed
            && let Err(e) = self.ui.ensure_glyphs(renderer)
        {
            // 매 프레임 되풀이해 실패하지 않게 한 번만
            self.glyphs_failed = true;
            eprintln!("UI 글자를 굽지 못함 — {e}");
        }
    }

    /// 한 프레임 — 그리기 명령을 덧붙이고 눌린 버튼들을 돌려준다. `input` 의 커서는 뷰 기준 물리 픽셀.
    pub fn frame(
        &mut self,
        view: (f32, f32),
        values: &ValueMap,
        mut input: UiInput,
        dt: f32,
        out: &mut Vec<RenderCommand>,
    ) -> Vec<Command> {
        let mut shrink = fit(view.0, view.1).1;
        if self.browsing() {
            // 보관함 화면은 1240 × 680 까지 쓴다
            shrink = shrink.min(self::shrink(view.0, view.1, (1240.0, 680.0)));
        }
        input.cursor = input.cursor.map(|c| c / shrink);
        let from = out.len();
        let started = Instant::now();
        self.ui
            .frame((view.0 / shrink, view.1 / shrink), values, &input, dt, out);
        if shrink < 1.0 {
            for cmd in &mut out[from..] {
                if let RenderCommand::DrawRect { center, size, .. } = cmd {
                    *center *= shrink;
                    *size *= shrink;
                }
            }
        }
        self.cost = (
            count_draw_calls(&out[from..]),
            started.elapsed().as_secs_f32() * 1000.0,
        );
        self.ui
            .drain_events()
            .iter()
            .filter_map(|ev| {
                let cmd = Command::parse(ev);
                if cmd.is_none() {
                    eprintln!(
                        "모르는 UI 이벤트 — {} {:?} ({})",
                        ev.name, ev.args, ev.screen
                    );
                }
                cmd
            })
            .collect()
    }
}

/// 한글 글꼴 파일 — `HT_UI_FONT` → `extra`(테마가 지정) → 흔한 자리.
#[must_use]
pub fn korean_font(extra: &[String]) -> Option<(PathBuf, Vec<u8>)> {
    /// WorldEditor 와 같다.
    const CANDIDATES: &[&str] = &[
        "C:/Windows/Fonts/malgun.ttf",
        "/usr/share/fonts/truetype/nanum/NanumGothic.ttf",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/google-noto-sans-cjk-fonts/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/nanum/NanumGothic.ttf",
        "/System/Library/Fonts/AppleSDGothicNeo.ttc",
    ];
    std::env::var_os("HT_UI_FONT")
        .map(PathBuf::from)
        .into_iter()
        .chain(extra.iter().map(PathBuf::from))
        .chain(CANDIDATES.iter().map(PathBuf::from))
        .find_map(|path| std::fs::read(&path).ok().map(|bytes| (path, bytes)))
}

/// 값을 만드는 재료.
#[derive(Clone, Copy, Debug)]
pub struct Source<'a> {
    pub world: &'a World,
    /// 설정 화면에서는 고치는 중인 사본.
    pub settings: &'a Settings,
    pub stats: Option<FrameStats>,
    pub playing: bool,
    pub scoped: bool,
    /// [`GameUi::hud_rows`].
    pub rows: (usize, usize),
    /// 가진 무기와 보관함 화면에서 고른 것. 전리품이 없는 게임이면 `None`.
    pub armory: Option<(&'a Arsenal, &'a Armory)>,
    /// 보관함 화면이 열려 있다.
    pub browsing: bool,
}

pub fn image(name: &str) -> Value {
    Value::Text(format!("{UI_DIR}/{IMAGES_SUBDIR}/{name}.png"))
}

/// 무기 모델에 맞는 그림의 이름 — 없으면 빈 그림.
#[must_use]
pub fn picture(model: &str) -> &'static str {
    let tail = model.strip_prefix("weapon_").unwrap_or("?");
    GAME_IMAGES
        .iter()
        .map(|(n, _)| *n)
        .find(|n| n.strip_prefix("wp_") == Some(tail))
        .unwrap_or("blank")
}

/// 무기 카드 한 장. `than` 과 견줘 나아졌는지 표시한다.
#[must_use]
pub fn card(
    w: &WeaponSpec,
    than: Option<&WeaponSpec>,
    table: Option<&LootTable>,
    might: f32,
) -> Row {
    // 카드의 피해는 지금 레벨로 실제 들어가는 값
    let damage = (w.damage as f32 * might).round() as u32;
    let text = |v: &str| Value::Text(v.to_owned());
    let mark = |better: &dyn Fn(&WeaponSpec) -> f32| {
        image(match than.map(better) {
            None => "mark_none",
            Some(d) if d > 1e-3 => "mark_up",
            Some(d) if d < -1e-3 => "mark_down",
            Some(_) => "mark_same",
        })
    };
    let total = |w: &WeaponSpec| (w.damage * w.pellets) as f32;
    // 탄창이 없으면 끝없이 쏜다
    let load = |w: &WeaponSpec| match w.magazine {
        0 => f32::MAX,
        n => n as f32,
    };
    let mut row: Row = [
        ("name", text(&w.name)),
        ("rarity", text(w.rarity.label())),
        ("rarity_strip", image(w.rarity.strip())),
        ("icon", image(picture(&w.model))),
        (
            "mode",
            text(match crate::loot::mode(w) {
                "explosive" => "폭발",
                "projectile" => "투사체",
                "pellet" => "산탄",
                _ => "즉발",
            }),
        ),
        (
            "element",
            // 「두 얼굴」은 두 속성을 함께
            Value::Text(match table.and_then(|t| t.gear(w).second) {
                Some(e) => format!("{}/{}", w.element.label(), e.label()),
                None => w.element.label().to_owned(),
            }),
        ),
        ("element_icon", image(w.element.icon())),
        (
            "damage",
            Value::Text(match w.pellets {
                1 => damage.to_string(),
                n => format!("{damage} × {n}"),
            }),
        ),
        ("damage_mark", mark(&|o| total(w) - total(o))),
        ("rate", Value::Text(format!("{:.1} /초", w.fire_rate))),
        ("rate_mark", mark(&|o| w.fire_rate - o.fire_rate)),
        (
            "magazine",
            Value::Text(match w.magazine {
                0 => String::from("무한"),
                n => n.to_string(),
            }),
        ),
        ("magazine_mark", mark(&|o| load(w) - load(o))),
        ("reload", Value::Text(format!("{:.1}초", w.reload_seconds))),
        (
            "reload_mark",
            mark(&|o| o.reload_seconds - w.reload_seconds),
        ),
        ("signature", text("")),
        ("signature_on", Value::Bool(false)),
        (
            "parts_text",
            match table {
                Some(t) if !t.parts.parts.is_empty() => {
                    Value::Text(format!("부품 {} / 4", w.tune.fitted))
                }
                _ => text(""),
            },
        ),
        ("locked", Value::Bool(false)),
        ("equipped", Value::Bool(than.is_none())),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect();
    let mut n = 0;
    for (line, tier) in table.map_or_else(Vec::new, |t| t.options.lines(w)) {
        if tier == "signature" {
            row.insert(String::from("signature"), Value::Text(line));
            row.insert(String::from("signature_on"), Value::Bool(true));
        } else if n < 3 {
            n += 1;
            row.insert(format!("opt{n}"), Value::Text(line));
            row.insert(format!("opt{n}_on"), Value::Bool(true));
            row.insert(format!("opt{n}_twist"), Value::Bool(tier == "twist"));
        }
    }
    for k in n + 1..=3 {
        row.insert(format!("opt{k}"), text(""));
        row.insert(format!("opt{k}_on"), Value::Bool(false));
        row.insert(format!("opt{k}_twist"), Value::Bool(false));
    }
    row
}

/// 카탈로그의 값·목록을 채운다.
#[must_use]
pub fn values(s: &Source<'_>) -> ValueMap {
    let mut m = ValueMap::default();
    let w = s.world;
    let p = &w.player;
    let int = |v: usize| Value::Int(v as i64);
    let float = |v: f32| Value::Float(f64::from(v));
    let text = |v: &str| Value::Text(v.to_owned());

    let health = p.health.max(0);
    m.set("health", Value::Int(i64::from(health)));
    m.set("max_health", Value::Int(i64::from(p.max_health)));
    m.set(
        "health_ratio",
        Value::ratio(health as f32 / p.max_health.max(1) as f32),
    );
    m.set("credits", Value::Int(0)); // 아직 게임에 없다
    let cover = &w.shield;
    m.set("shield", Value::Int(cover.now.round() as i64));
    m.set("max_shield", Value::Int(cover.max as i64));
    m.set("shield_ratio", Value::ratio(cover.now / cover.max.max(1.0)));
    let rank = w.rank.unwrap_or_default();
    m.set("level", Value::Int(i64::from(rank.level)));
    m.set("xp_ratio", Value::ratio(rank.ratio()));
    slots::fill(&mut m, w);
    let rarity = w.weapon().map_or(Rarity::Common, |wp| wp.rarity);
    m.set("weapon_rarity", text(rarity.label()));
    m.set("weapon_rarity_strip", image(rarity.strip()));
    m.set("level_up_show", Value::Bool(w.just_ranked()));
    m.set(
        "level_up_text",
        text("모든 무기의 피해와 최대 체력이 5% 올랐습니다 · 체력 회복"),
    );

    let weapon = w.weapon();
    // 무기 화면의 값 (이름은 `WEAPON_UI_REQUIREMENTS.md`)
    let drop = w
        .pickup()
        .filter(|_| !s.browsing)
        .and_then(|i| w.drops.get(i));
    m.set("pickup_show", Value::Bool(drop.is_some()));
    m.set(
        "pickup_full",
        Value::Bool(s.armory.is_some_and(|(a, _)| a.stash_full())),
    );
    let table = w.loot.as_deref();
    let cards = |c: Option<Row>| c.into_iter().collect::<Vec<Row>>();
    m.set_list(
        "card_new",
        cards(drop.map(|d| card(&d.weapon, weapon, table, w.might()))),
    );
    m.set_list(
        "card_mine",
        cards(drop.and(weapon).map(|wp| card(wp, None, table, w.might()))),
    );
    let element = weapon.map_or(Element::Physical, |wp| wp.element);
    m.set("weapon_element", text(element.label()));
    m.set("weapon_element_icon", image(element.icon()));
    let status_row = |name: &str, stacks: u8, icon: &str, left: f32| -> Row {
        let name = match stacks {
            0..=1 => name.to_owned(),
            n => format!("{name} ×{n}"),
        };
        [
            ("name", Value::Text(name)),
            ("icon", image(icon)),
            ("time_ratio", Value::ratio(left)),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect()
    };
    let statuses = |e: Option<&Enemy>| -> Vec<Row> {
        let Some(e) = e else { return Vec::new() };
        let on = e.afflict.statuses.iter().map(|s| {
            let left = s.left / s.element.status_seconds().max(1e-3);
            status_row(s.element.status(), s.stacks, s.element.icon(), left)
        });
        // 출혈은 상태가 아니지만 함께 보인다. 전용 그림이 올 때까지 물리 그림 (RESOURCE_REQUIREMENTS U-06)
        let b = &e.afflict.bleed;
        let icon = if has_image("el_bleed") {
            "el_bleed"
        } else {
            Element::Physical.icon()
        };
        let bleed = b
            .left(w.time)
            .map(|k| status_row("출혈", b.stacks, icon, k));
        on.chain(bleed).collect()
    };
    let shield = |e: &Enemy| e.shield / e.max_shield.max(1.0);
    let target = w.focus();
    // 보스는 제 판이 따로 있다 — 같은 체력을 두 번 보이지 않는다
    let bossy = target.is_some_and(Enemy::boss) && w.boss().is_some();
    m.set("has_target", Value::Bool(target.is_some() && !bossy));
    // 지역 레벨이 있는 게임은 이름 앞에 붙인다
    let named = |e: &Enemy| {
        Value::Text(match w.rank {
            Some(_) => format!("Lv.{} {}", e.level, e.name),
            None => e.name.clone(),
        })
    };
    m.set("target_name", target.map_or(text(""), named));
    m.set(
        "target_kind",
        text(target.map_or("", |e| if e.organic { "생체류" } else { "기계류" })),
    );
    m.set(
        "target_health_ratio",
        Value::ratio(target.map_or(0.0, Enemy::health_ratio)),
    );
    m.set(
        "target_has_shield",
        Value::Bool(target.is_some_and(|e| e.max_shield > 0.0)),
    );
    m.set(
        "target_shield_ratio",
        Value::ratio(target.map_or(0.0, shield)),
    );
    let building = target.and_then(Enemy::building);
    m.set("target_building", Value::Bool(building.is_some()));
    m.set(
        "target_build_icon",
        image(building.map_or(element, |b| b.0).icon()),
    );
    m.set(
        "target_build_ratio",
        Value::ratio(building.map_or(0.0, |b| b.1)),
    );
    m.set_list("target_status", statuses(target));
    let reaction = w.reaction();
    m.set("reaction_show", Value::Bool(reaction.is_some()));
    m.set("reaction_name", text(reaction.map_or("", Reaction::label)));
    m.set(
        "reaction_icon",
        image(reaction.unwrap_or(Reaction::Explosion).icon()),
    );
    let boss = w.boss();
    m.set("has_boss", Value::Bool(boss.is_some()));
    m.set("boss_name", boss.map_or(text(""), named));
    m.set(
        "boss_health_ratio",
        Value::ratio(boss.map_or(0.0, Enemy::health_ratio)),
    );
    m.set(
        "boss_has_shield",
        Value::Bool(boss.is_some_and(|e| e.max_shield > 0.0)),
    );
    m.set("boss_shield_ratio", Value::ratio(boss.map_or(0.0, shield)));
    m.set_list("boss_status", statuses(boss));

    let magazine = weapon.map_or(0, |wp| wp.magazine);
    let ammo = |i: usize| p.ammo.get(i).copied().unwrap_or(0);
    let reloading = p.reload > 0.0;
    m.set("ammo", Value::Int(i64::from(ammo(p.weapon))));
    m.set("magazine", Value::Int(i64::from(magazine)));
    m.set("has_magazine", Value::Bool(magazine > 0));
    m.set("reloading", Value::Bool(reloading));
    m.set(
        "reload_ratio",
        Value::ratio(if reloading {
            1.0 - p.reload / p.reload_total.max(1e-3)
        } else {
            0.0
        }),
    );
    m.set("weapon_name", text(weapon.map_or("", |wp| &wp.name)));
    m.set("weapon_slot", int(p.weapon + 1));

    let time_left = match w.goal.kind {
        GoalKind::Survive => (w.goal.seconds - w.time).max(0.0),
        _ => 0.0,
    };
    let distance = match w.goal.kind {
        GoalKind::Reach => p.pos.distance(Vec3::from(w.goal.center)),
        _ => 0.0,
    };
    // 전투 화면에는 남은 적 수 자리만 있다 — 시간·거리 목표는 임무 문구에 붙인다
    let objective = match w.goal.kind {
        GoalKind::KillAll => w.goal.text.clone(),
        GoalKind::Survive => format!("{} · {time_left:.0}초", w.goal.text),
        GoalKind::Reach => format!("{} · {distance:.0}m", w.goal.text),
    };
    m.set("objective_text", Value::Text(objective));
    m.set("enemies_left", int(w.enemies_left()));
    m.set("time_left", float(time_left));
    m.set("distance_left", float(distance));
    m.set("hit_marker", Value::Bool(p.hit_marker > 0.0));
    // 화면 전체는 옅게만 — 진하면 어느 쪽에서 맞았는지(`app::draw_threats`)가 묻힌다
    m.set(
        "hurt_ratio",
        Value::ratio(p.hurt / crate::sim::HURT_TIME * 0.25),
    );
    m.set("aim_ratio", Value::ratio(p.aim));
    m.set("scoped", Value::Bool(s.scoped));
    m.set(
        "game_state",
        text(match w.state {
            State::Playing => "playing",
            State::Won => "won",
            State::Lost => "lost",
        }),
    );
    m.set("won", Value::Bool(w.state == State::Won));
    m.set("lost", Value::Bool(w.state == State::Lost));
    m.set("mode", text(if s.playing { "play" } else { "observe" }));
    m.set("fps", float(s.stats.map_or(0.0, |f| f.fps)));
    m.set("frame_ms", float(s.stats.map_or(0.0, |f| f.avg_ms)));

    let c = s.settings;
    let (rw, rh) = c.resolution;
    m.set("display_mode", text(c.display_mode.label()));
    m.set("resolution_label", Value::Text(format!("{rw} × {rh}")));
    m.set("mouse_sens", float(c.mouse_sens));
    m.set("mouse_sens_ratio", Value::ratio(c.mouse_ratio()));
    m.set("ads_sens", float(c.ads_sens));
    m.set("ads_sens_ratio", Value::ratio(c.ads_ratio()));
    m.set(
        "crosshair_color_name",
        text(CROSSHAIR_COLORS[c.crosshair_color].0),
    );
    m.set("crosshair_gap_px", Value::Int(i64::from(c.crosshair_gap)));
    m.set("crosshair_gap_ratio", Value::ratio(c.gap_ratio()));
    m.set("crosshair_dot", Value::Bool(c.crosshair_dot));
    m.set(
        "crosshair_dot_label",
        text(if c.crosshair_dot { "켜짐" } else { "꺼짐" }),
    );

    let row = |fields: Vec<(&str, Value)>| -> Row {
        fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
    };
    // 목록은 앞에서부터 줄 수만큼만 보인다 — 든 무기가 늘 들어오게 창을 옮긴다
    let first = window_start(p.weapon, s.rows.0, w.weapons.len());
    let arsenal: Vec<Row> = w
        .weapons
        .iter()
        .enumerate()
        .map(|(i, wp)| {
            row(vec![
                ("name", text(&wp.name)),
                ("slot", int(i + 1)),
                ("selected", Value::Bool(i == p.weapon)),
                ("ammo", Value::Int(i64::from(ammo(i)))),
                ("magazine", Value::Int(i64::from(wp.magazine))),
                ("element_icon", image(wp.element.icon())),
                ("rarity_strip", image(wp.rarity.strip())),
            ])
        })
        .collect();
    let weapons = arsenal.iter().skip(first).take(s.rows.0).cloned().collect();
    m.set_list("weapons", weapons);
    let missions = w
        .place
        .missions
        .iter()
        .enumerate()
        .map(|(i, to)| {
            row(vec![
                ("slot", int(i + 1)),
                ("name", text(&to.name)),
                ("detail", text(&to.detail)),
            ])
        })
        .collect();
    m.set_list("missions", missions);
    let log = w
        .log
        .iter()
        .skip(w.log.len().saturating_sub(s.rows.1))
        .map(|l| {
            row(vec![
                ("text", text(&l.text)),
                ("age", float((w.time - l.at).max(0.0))),
            ])
        })
        .collect();
    m.set_list("log", log);
    crate::field::fill_hud(&mut m, w, s.armory);
    if let Some((a, view)) = s.armory {
        view.nest.fill_hud(&mut m, &a.nest, w);
    }
    if let (true, Some((a, view)), Some(table)) = (s.browsing, s.armory, table) {
        view.fill(&mut m, a, table, p.weapon, w.might());
        let at = (view.trait_line, view.active);
        crate::traits::fill(&mut m, a, &table.traits, at, w.place.peaceful);
        view.nest.fill(&mut m, &a.nest, &w.posts);
        crate::field::fill_missions(&mut m, w, a, view);
        crate::shipyard::fill(&mut m, &view.nest, &a.nest);
        let own = Some((&a.progress, view.nest.map.as_str()));
        crate::progress::fill_map(&mut m, w, own, &view.nest.map_name);
    }
    m
}

/// `rows` 줄짜리 창이 `selected` 를 담도록 하는 첫 번호.
fn window_start(selected: usize, rows: usize, len: usize) -> usize {
    selected
        .saturating_sub(rows / 2)
        .min(len.saturating_sub(rows))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_core::Vec2;
    use nexus_ui::ValueSource as _;

    fn sample() -> PathBuf {
        crate::project::sample().expect("projects/sample 이 저장소에 있다")
    }

    fn ui() -> (GameUi, World, Settings) {
        let (spec, settings) = (GameSpec::starter(), Settings::default());
        let (ui, problems) = GameUi::load(&sample(), &spec, &settings);
        assert!(problems.is_empty(), "{problems:#?}");
        (ui, World::from_spec(&spec, 1), settings)
    }

    /// 디자이너의 부품과 그림은 프로젝트에 넣기만 하면 나온다.
    #[test]
    fn slot_parts_and_pictures_join_the_hud_when_they_arrive() {
        let (before, ..) = ui();
        assert_eq!(before.slots(), slots::Drawn::default());
        assert_eq!(slots::art(&["skill_blink"]), "blank");

        let dir = std::env::temp_dir().join(format!("ht-slots-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("ui/parts")).unwrap();
        std::fs::create_dir_all(dir.join("ui/images")).unwrap();
        for (part, value) in [
            ("skill_slot", "skill_name"),
            ("tool_slot", "tool_name"),
            ("next_shot", "grant_count"),
        ] {
            let text = format!(
                r##"(version: 1, name: "{part}", widgets: [(id: "a", anchor: TopLeft, pos: (0, 0), size: Some((200, 70)), kind: Text(format: "{{{value}}}"))])"##
            );
            std::fs::write(dir.join(format!("ui/parts/{part}.ui.ron")), text).unwrap();
        }
        let icon = picture_bytes("el_fire").unwrap();
        for name in ["skill_blink", "el_bleed"] {
            std::fs::write(dir.join(format!("ui/images/{name}.png")), &icon).unwrap();
        }
        let (ui, problems) = GameUi::load(&dir, &GameSpec::starter(), &Settings::default());
        let own = (
            has_image("el_bleed"),
            picture_bytes("skill_blink").is_some(),
        );
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(problems.is_empty(), "{problems:#?}");
        let all = slots::Drawn {
            skill: true,
            tool: true,
            next: true,
        };
        assert_eq!(ui.slots(), all);
        assert_eq!(own, (true, true));
        assert_eq!(slots::art(&["skill_none", "skill_blink"]), "skill_blink");
        // 도구 칸은 액티브 칸과 겹치지 않는다
        let hud = &ui.screens["hud"];
        let find = |id: &str| hud.widgets.iter().find(|w| w.id == id).unwrap();
        let (skill, tool) = (find("skill_slot"), find("tool_slot"));
        assert!(tool.pos.1 <= skill.pos.1 - skill.size.unwrap().1 as i32);
    }

    fn source<'a>(world: &'a World, settings: &'a Settings, rows: (usize, usize)) -> Source<'a> {
        Source {
            world,
            settings,
            stats: None,
            playing: true,
            scoped: false,
            rows,
            armory: None,
            browsing: false,
        }
    }

    #[test]
    fn the_sample_ui_loads_clean_and_every_event_has_a_handler() {
        let (ui, ..) = ui();
        for screen in ui.screens.values() {
            for name in screen.events() {
                assert!(ui.catalog.event_def(&name).is_some(), "{name}");
            }
        }
        for def in &ui.catalog.events {
            let ev = UiEvent {
                name: def.name.clone(),
                args: def
                    .args
                    .iter()
                    .map(|a| match a.ty {
                        nexus_ui::ValueType::Text => Value::Text(String::from("settings")),
                        _ => Value::Int(1),
                    })
                    .collect(),
                screen: String::new(),
                widget_id: String::new(),
            };
            assert!(Command::parse(&ev).is_some(), "{}", def.name);
        }
    }

    #[test]
    fn every_catalog_value_and_field_is_supplied_with_the_right_type() {
        let (ui, mut world, settings) = ui();
        world.say(String::from("기록"));
        world.place.missions.push(crate::sim::place::Mission {
            map: String::from("wasteland"),
            name: String::from("황무지"),
            detail: String::from("384 × 384m"),
            about: String::from("붉은 사막"),
            levels: (1, 8),
            camps: vec![crate::sim::place::MissionCamp {
                name: String::from("폐공장"),
                level: 3,
                boss: false,
            }],
            art: String::from("region_wasteland"),
            free_when: vec![String::from("폐공장")],
            dungeons: Vec::new(),
            needs: Vec::new(),
            readable: true,
            freed: false,
            open: true,
        });
        world.streak_for_test();
        world.place.camps.push(crate::sim::place::Camp {
            name: String::from("폐공장"),
            pos: nexus_core::Vec3::ZERO,
            respawn: 60.0,
            members: 0..1,
            level: 3,
            cleared_at: Some(0.0),
        });
        // 앞에 상태가 걸린 보스와 떨어진 무기를 둔다 — 목록마다 한 줄은 있게
        let table = crate::loot::tests::table();
        let item = table.roll(Rarity::Legendary, &mut || 0.5);
        let mut arsenal = Arsenal::new(&table);
        arsenal.add_part(table.parts.by_number(1).unwrap(), 1);
        let mut view = Armory::default();
        let nest = crate::nest::tests::table();
        arsenal.nest.settle(&nest);
        arsenal
            .nest
            .place(&nest, "wasteland", "base_west", "warp")
            .unwrap();
        view.nest.table = Some(nest);
        view.nest.map = String::from("wasteland");
        view.nest.pick_pad(0);
        view.nest.recipe = Some(0);
        view.nest.upgrade = Some(0);
        view.mission = Some(0);
        view.saves = crate::saves::View::for_test();
        arsenal.nest.shop.order("injector", true);
        view.open(&arsenal, 0);
        world.loot = Some(std::sync::Arc::new(table));
        let ahead = world.player.pos + world.player.forward() * 2.0;
        world.add_drop(item, ahead);
        let e = &mut world.enemies[0];
        e.grow_for_test(1500);
        e.pos = world.player.pos + world.player.forward() * 4.0;
        e.alert = true;
        e.afflict.statuses.push(crate::sim::element::Status::new(
            Element::Fire,
            &crate::options::Gear::default(),
        ));
        // 전투 화면의 값에 보관함 화면의 값을 더하면 카탈로그가 다 찬다
        let mut from = source(&world, &settings, ui.hud_rows());
        from.armory = Some((&arsenal, &view));
        from.browsing = true;
        let m = values(&from);
        for def in &ui.catalog.values {
            let v = m.value(&def.name).unwrap_or_else(|| panic!("{}", def.name));
            assert!(v.matches_type(def.ty), "{}", def.name);
        }
        for def in &ui.catalog.lists {
            let row = &m.list(&def.name).expect("목록")[0];
            for f in &def.fields {
                assert!(row[&f.name].matches_type(f.ty), "{}.{}", def.name, f.name);
            }
        }
    }

    #[test]
    fn the_weapon_list_follows_the_selected_weapon() {
        assert_eq!(window_start(0, 3, 5), 0);
        assert_eq!(window_start(2, 3, 5), 1);
        assert_eq!(window_start(4, 3, 5), 2);
        assert_eq!(window_start(1, 3, 2), 0);
        assert_eq!(window_start(4, usize::MAX, 5), 0);
        let (ui, mut world, settings) = ui();
        world.player.weapon = world.weapons.len() - 1;
        let m = values(&source(&world, &settings, ui.hud_rows()));
        let rows = m.list("weapons").unwrap();
        assert_eq!(rows.len(), ui.hud_rows().0);
        assert_eq!(rows.last().unwrap()["selected"], Value::Bool(true));
    }

    #[test]
    fn the_compass_strip_keeps_its_place_on_any_view() {
        // 월드맵 프로젝트는 내장 전투 화면을 쓴다
        let dir = sample().with_file_name("frontier");
        let (mut ui, _) = GameUi::load(&dir, &GameSpec::starter(), &Settings::default());
        for view in [(1280.0, 720.0), (1920.0, 1080.0), (640.0, 480.0)] {
            let [x, y, w, h] = ui.compass_rect(view).unwrap();
            assert!((x + w * 0.5 - view.0 * 0.5).abs() <= 1.0, "{view:?}");
            assert!(y >= 0.0 && y + h < view.1 * 0.1 && w > 200.0);
        }
    }

    /// `id` 위젯을 누르고 뗀다.
    fn click(ui: &mut GameUi, m: &ValueMap, id: &str) -> Vec<Command> {
        let view = (1280.0, 720.0);
        let screen = ui.ui.top().unwrap().1.clone();
        let laid = ui.ui.layout_screen(&screen, m, view, None);
        let at = laid
            .iter()
            .find(|l| l.widget_id == id)
            .unwrap()
            .rect
            .center();
        let input = UiInput {
            cursor: Some(Vec2::new(at.x, at.y)),
            left_pressed: true,
            left_released: true,
            ..UiInput::default()
        };
        ui.frame(view, m, input, 0.016, &mut Vec::new())
    }

    #[test]
    fn buttons_on_the_real_screens_give_commands() {
        let (mut ui, world, settings) = ui();
        let m = values(&source(&world, &settings, ui.hud_rows()));
        for (screen, widget, want) in [
            ("main_menu", "btn_start_game", Command::StartGame),
            (
                "main_menu",
                "btn_menu_settings",
                Command::OpenScreen(String::from("settings")),
            ),
            ("main_menu", "btn_quit_game", Command::QuitGame),
            ("pause", "btn_resume", Command::Resume),
            (
                "pause",
                "btn_open_settings",
                Command::OpenScreen(String::from("settings")),
            ),
            ("settings", "btn_sens_down", Command::StepMouseSens(-0.1)),
            ("settings", "btn_mode_prev", Command::CycleDisplayMode(-1)),
            ("settings", "btn_settings_apply", Command::ApplySettings),
        ] {
            ui.show_only("hud");
            assert!(!ui.wants_pause() && !ui.wants_cursor());
            ui.open(screen);
            assert!(ui.wants_pause() && ui.wants_cursor());
            assert_eq!(click(&mut ui, &m, widget), [want], "{widget}");
        }
    }

    /// 위젯이 많은 화면을 전투 화면 위에 띄워도 뒤쪽 위젯이 깊이 밖으로 밀려나지 않는다.
    #[test]
    fn the_biggest_screens_fit_in_the_depth_range() {
        let dir = sample().with_file_name("frontier");
        let (spec, settings) = (GameSpec::starter(), Settings::default());
        let (mut ui, problems) = GameUi::load(&dir, &spec, &settings);
        assert!(problems.is_empty(), "{problems:#?}");
        let mut world = World::from_spec(&spec, 1);
        let table = crate::loot::tests::table();
        let arsenal = Arsenal::new(&table);
        let lines = table.traits.lines.len();
        world.loot = Some(std::sync::Arc::new(table));
        for line in 0..lines {
            ui.show_only("hud");
            ui.open("traits");
            let mut view = Armory::default();
            view.trait_line = line;
            let mut from = source(&world, &settings, ui.hud_rows());
            from.armory = Some((&arsenal, &view));
            from.browsing = true;
            let m = values(&from);
            let (size, mut out) = ((1920.0, 1080.0), Vec::new());
            let top = ui.ui.top().unwrap().1.clone();
            let laid = ui.ui.layout_screen(&top, &m, size, None);
            assert!(laid.iter().any(|l| l.widget_id == "tr_act_4"), "{line}");
            ui.frame(size, &m, UiInput::default(), 0.016, &mut out);
            let front = out.iter().filter_map(|c| match c {
                RenderCommand::DrawRect { depth_bias, .. } => Some(*depth_bias),
                _ => None,
            });
            let front = front.fold(0.0, f32::max);
            assert!(
                front > 0.0 && front < nexus_render::SCREEN_DEPTH,
                "{line}: {front}"
            );
        }
    }

    #[test]
    fn the_armory_screens_answer_clicks() {
        let (mut ui, mut world, settings) = ui();
        let table = crate::loot::tests::table();
        let mut arsenal = Arsenal::new(&table);
        let part = table.parts.by_number(1).unwrap();
        arsenal.add_part(part.clone(), 3);
        arsenal.materials = 60;
        arsenal.rank.level = 9;
        let first = |i: &usize| {
            arsenal
                .can_invest(&table.traits, &table.traits.traits[*i])
                .is_ok()
        };
        let first = (0..table.traits.traits.len()).find(first).unwrap();
        assert!(arsenal.invest(&table.traits, first));
        arsenal.traits.insert(String::from("element_rounds"), 1);
        arsenal.traits.insert(String::from("grenade"), 1);
        world.place.peaceful = true;
        let mut view = Armory::default();
        let nest = crate::nest::tests::table();
        arsenal.nest.settle(&nest);
        view.nest.table = Some(nest);
        view.nest.map = String::from("wasteland");
        view.nest.pick_pad(0);
        view.open(&arsenal, 1);
        assert_eq!(view.picked, arsenal.equipped[1].uid);
        view.part = Some(part);
        view.preset = Some(0);
        world.loot = Some(std::sync::Arc::new(table));
        for (screen, widget, want) in [
            ("inventory", "btn_inv_mod", Act::OpenMod),
            ("inventory", "btn_inv_lock", Act::Lock),
            ("weapon_mod", "btn_fuse_parts", Act::Fuse),
            ("weapon_mod", "btn_craft_part", Act::Craft),
            ("dismantle", "btn_dismantle_confirm", Act::Dismantle),
            ("inventory", "btn_inv_helper", Act::HelperElement),
            ("tools", "btn_tool_element", Act::ToolElement),
            ("traits", "tr_respec", Act::Respec),
            ("traits", "tr_line_2", Act::TraitLine(1)),
            ("traits", "tr_act_3", Act::ActiveSlot(2)),
            ("nest", "btn_place_module", Act::PlaceModule),
            ("rest", "btn_rest_now", Act::Rest),
        ] {
            ui.show_only("hud");
            ui.open(screen);
            assert!(ui.browsing() && ui.wants_cursor() && !ui.wants_pause());
            let mut from = source(&world, &settings, ui.hud_rows());
            from.armory = Some((&arsenal, &view));
            from.browsing = true;
            let m = values(&from);
            assert_eq!(
                click(&mut ui, &m, widget),
                [Command::Armory(want)],
                "{widget}"
            );
        }
        // 부품 → 보관함 단추는 화면을 쌓지 않고 돌아간다
        ui.show_only("hud");
        ui.open("inventory");
        ui.open("weapon_mod");
        assert!(ui.back_to("inventory") && !ui.back_to("loadout"));
        assert_eq!(ui.ui.stack_ids(), ["hud", "inventory"]);
    }

    #[test]
    fn scope_and_result_follow_the_world() {
        let (mut ui, ..) = ui();
        ui.show_only("hud");
        ui.sync(State::Playing, true);
        assert_eq!(ui.top(), Some("scope"));
        ui.sync(State::Playing, false);
        assert_eq!(ui.top(), Some("hud"));
        ui.sync(State::Playing, true);
        ui.sync(State::Won, true);
        assert_eq!(ui.ui.stack_ids(), ["hud", "result"]);
        ui.sync(State::Playing, false);
        assert_eq!(ui.ui.stack_ids(), ["hud"]);
        // 메뉴가 떠 있으면 그대로
        ui.show_only("main_menu");
        ui.sync(State::Won, true);
        assert_eq!(ui.top(), Some("main_menu"));
    }

    #[test]
    fn crosshair_settings_reach_open_screens() {
        fn look(widgets: &[Widget], id: &str) -> Option<(Rgba, f32, bool)> {
            widgets.iter().find_map(|w| match &w.kind {
                WidgetKind::Crosshair {
                    color, gap, dot, ..
                } if w.id == id => Some((*color, *gap, *dot)),
                _ => look(&w.children, id),
            })
        }
        let (mut ui, _, mut settings) = ui();
        ui.show_only("hud");
        settings.cycle_crosshair_color(2);
        settings.crosshair_gap = 9;
        settings.crosshair_dot = false;
        ui.set_reticle(&settings);
        let red = CROSSHAIR_COLORS[2].1;
        let hud = &ui.ui.top().unwrap().1.widgets;
        assert_eq!(look(hud, "crosshair"), Some((red, 9.0, false)));
        ui.open("settings");
        let preview = look(&ui.ui.top().unwrap().1.widgets, "xhair_preview_reticle");
        assert_eq!(preview.unwrap().0, red);
    }

    #[test]
    fn scale_grows_in_whole_steps_and_shrinks_only_when_tight() {
        assert_eq!(fit(1230.0, 870.0), (1, 1.0));
        assert_eq!(fit(1920.0, 1080.0), (1, 1.0));
        assert_eq!(fit(3840.0, 2160.0), (2, 1.0));
        assert!(fit(500.0, 400.0).1 < 1.0);
    }
}
