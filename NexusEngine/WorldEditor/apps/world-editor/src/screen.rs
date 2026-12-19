//! 화면(UI) — 위젯 **트리**를 화면 공간에 그린다 (단계 2 P7).
//!
//! ```text
//! ui/hud.ui.ron                     ui/main_menu.ui.ron
//! ┌─ 뷰포트 ─────────────────┐      ┌─ 뷰포트 ─────────────┐
//! │              ┌ 창 ────┐  │      │      ┌ 창 ──────┐    │
//! │              │ ITEMS  │  │      │      │  NEXUS   │    │
//! │ HP 161       │ ▢ ▢ ▢ │  │      │      │  [START] │    │
//! │ ███████░░░   └────────┘  │      │      │  [EXIT]  │    │
//! └──────────────────────────┘      └──────────────────────┘
//! ```
//!
//! - **egui 를 쓰지 않는다.** egui 는 렌더러의 `ui` 피처 뒤에 있고 게임 런타임에는 들어가지
//!   않는다 (P5-0 결정). 화면은 전부 쿼드 — 막대도, 창도, 글자도.
//! - 좌표는 [`Space::Screen`] — **뷰포트 픽셀, 좌상단 원점**이라 카메라를 따라가지 않는다.
//! - **무엇을 어디에 그릴지는 데이터다.** 코드가 아는 것은 위젯의 *종류*뿐이고
//!   위치·크기·색·문구·계층은 파일에서 온다.
//!
//! # 파일 두 종류 (역할이 다르다)
//!
//! | 파일 | 무엇 | 누가 고치나 |
//! |---|---|---|
//! | `data/ui.ron` | **테마** — 폰트 그림·구간, 9-slice 창 그림, 확대 배율 | 사람이 직접 (편집기는 `scale` 줄만) |
//! | `ui/<id>.ui.ron` | **화면 한 장** — 위젯 트리 | 위젯 편집기가 통째로 다시 쓴다 |
//!
//! 화면 파일은 편집기가 소유한다 — 저장하면 **파일이 다시 쓰이므로 손으로 쓴 주석은 남지
//! 않는다**. 테마 파일은 편집기가 `scale` 줄만 갈아 끼우므로 주석이 남는다.
//!
//! # 좌표 규약
//!
//! 위젯의 `pos`·`size` 는 **UI 픽셀**(확대 배율 `scale` 을 곱하기 전)이다. `anchor` 는
//! **부모 사각형**(최상위 위젯이면 뷰포트)의 어디를 기준으로 삼을지이고, 위젯은 그 기준과
//! **같은 쪽 자기 모서리**를 맞춘다 (`TopRight` 면 위젯의 오른쪽 위, `Center` 면 가운데).
//! `pos` 는 언제나 오른쪽·아래가 +다 — 그래서 아래쪽·오른쪽 앵커에서는 보통 음수가 된다.
//!
//! ⚠ 받아온 비트맵 폰트에는 **한글도 `/` 도 없다.** 그래서 지금 화면 문구는 영문 대문자와
//! 숫자만 쓴다 (`HP 161`, `LV 2`). 한글 UI 는 시스템 폰트 래스터라이저를 붙이는 단계에서 푼다.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use nexus_assets::{BitmapFont, GlyphSheet, Image};
use nexus_core::Vec2;
use nexus_render::{DEPTH_LAYER, DrawLayer, RenderCommand, Renderer, Space, TextureId, UvRect};
use serde::{Deserialize, Serialize};

use crate::play::PlaySession;

/// 테마 파일 (작업 디렉터리 기준). **엔진은 테마·화면을 품지 않는다** — 둘 다 프로젝트 내용이다
/// (데모의 테마는 데모 팩의 비트맵 폰트를 쓰고, 화면 버튼은 데모 레벨·아이템을 가리킨다).
/// 테마가 없으면 화면 없이 돈다 — 경고 없이. 있는데 잘못됐을 때만 알린다.
pub(crate) const THEME_PATH: &str = "data/ui.ron";

/// 화면 파일이 있는 폴더. 파일 이름이 곧 화면 번호다 (`ui/hud.ui.ron` → `"hud"`).
pub(crate) const SCREEN_DIR: &str = "ui";
const SCREEN_EXT: &str = ".ui.ron";
/// 재사용 부품 폴더 — `ui/parts/` (UI 6단계).
pub(crate) const PARTS_DIR: &str = "parts";

/// 내장 화면 — 비어 있다(위 설명). 자리는 남긴다: 엔진 기본 화면이 생기면 여기에.
const EMBEDDED_SCREENS: &[(&str, &str)] = &[];

const FORMAT_VERSION: u32 = 1;

/// 트리 깊이 상한 — 데이터 실수로 끝없이 깊어지는 것을 막는다.
const MAX_DEPTH: usize = 8;

/// 크기를 정하지 않은 문단·목록의 폭(UI 픽셀)과 목록 줄 수 (R4b).
const DEFAULT_LIST_WIDTH: f32 = 200.0;
const DEFAULT_LIST_ROWS: f32 = 6.0;

/// 위젯 색·칸 크기 (UI 1단계) — 테마(`data/ui.ron`)의 `style` 블록. **적지 않은 칸은 아래 기본값**이라
/// 예전 테마도 그대로 읽힌다. 색은 sRGB `(r, g, b, a)` 0~1, 크기는 UI 픽셀(배율을 곱하기 전).
/// 위젯마다 일부를 덮어쓸 수 있다 — [`WidgetStyle`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Style {
    /// 글자 — 보통 / 흐림(빈 칸 이름·보조 글) / 꺼짐(누를 수 없는 줄).
    pub(crate) text: [f32; 4],
    pub(crate) text_dim: [f32; 4],
    pub(crate) text_off: [f32; 4],
    /// 막대(HP·MP·경험치)의 바탕과 테두리.
    pub(crate) bar_back: [f32; 4],
    pub(crate) bar_edge: [f32; 4],
    /// 창 그림(9-slice)에 곱하는 색.
    pub(crate) panel_tint: [f32; 4],
    /// 칸 바탕(가방·단축키·버프)·칸 테두리.
    pub(crate) slot_back: [f32; 4],
    pub(crate) cell_edge: [f32; 4],
    /// 단축키 칸 채움 — 아이콘이 없는 스킬: 쓸 수 있을 때 / MP 가 모자랄 때.
    pub(crate) skill_fill: [f32; 4],
    pub(crate) skill_fill_dim: [f32; 4],
    /// 쿨타임이 남은 만큼 위에서부터 덮는 그늘.
    pub(crate) cooldown_shade: [f32; 4],
    /// 스크롤 막대 바탕·손잡이, 고른 목록 줄, 풍선 도움말 바탕.
    pub(crate) scroll_track: [f32; 4],
    pub(crate) scroll_thumb: [f32; 4],
    pub(crate) row_selected: [f32; 4],
    pub(crate) tooltip_back: [f32; 4],
    /// 버튼 — 바탕 / 마우스 올림 / 눌림 / 테두리.
    pub(crate) button_back: [f32; 4],
    pub(crate) button_hover: [f32; 4],
    pub(crate) button_press: [f32; 4],
    pub(crate) button_edge: [f32; 4],
    /// 겹쳐 뜬 창 아래를 덮는 색 (알파는 선형 블렌딩이라 낮아도 진하게 보인다).
    pub(crate) backdrop: [f32; 4],
    /// 미니맵 — 바탕 / 플레이어 / 적 / 우호(NPC) / 땅의 아이템 점.
    pub(crate) map_back: [f32; 4],
    pub(crate) map_player: [f32; 4],
    pub(crate) map_enemy: [f32; 4],
    pub(crate) map_friend: [f32; 4],
    pub(crate) map_item: [f32; 4],
    /// 단축키 칸·버프 칸 한 변 — 크기를 정하지 않은 위젯만 (정하면 위젯 높이가 칸 한 변).
    pub(crate) skill_cell: f32,
    pub(crate) buff_cell: f32,
    /// 가방 칸 격자 — 칸 한 변·칸 사이·스크롤 막대 폭 (크기를 정하지 않았을 때).
    pub(crate) grid_cell: f32,
    pub(crate) grid_gap: f32,
    pub(crate) grid_bar: f32,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            text: [1.0, 1.0, 1.0, 1.0],
            text_dim: [0.62, 0.64, 0.70, 1.0],
            text_off: [0.40, 0.41, 0.45, 1.0],
            bar_back: [0.05, 0.05, 0.07, 0.85],
            bar_edge: [0.85, 0.87, 0.92, 0.9],
            panel_tint: [1.0, 1.0, 1.0, 1.0],
            slot_back: [0.12, 0.12, 0.16, 0.9],
            cell_edge: [0.36, 0.38, 0.46, 1.0],
            skill_fill: [0.30, 0.42, 0.78, 1.0],
            skill_fill_dim: [0.22, 0.22, 0.28, 1.0],
            cooldown_shade: [0.0, 0.0, 0.0, 0.62],
            scroll_track: [0.08, 0.08, 0.11, 0.95],
            scroll_thumb: [0.55, 0.58, 0.68, 1.0],
            row_selected: [0.18, 0.30, 0.48, 0.95],
            tooltip_back: [0.04, 0.04, 0.06, 0.96],
            button_back: [0.10, 0.11, 0.15, 0.92],
            button_hover: [0.20, 0.24, 0.34, 0.95],
            button_press: [0.30, 0.36, 0.50, 0.97],
            button_edge: [0.80, 0.83, 0.90, 0.9],
            backdrop: [0.0, 0.0, 0.02, 0.45],
            map_back: [0.06, 0.08, 0.07, 0.85],
            map_player: [1.0, 1.0, 1.0, 1.0],
            map_enemy: [0.95, 0.30, 0.25, 1.0],
            map_friend: [1.0, 0.85, 0.25, 1.0],
            map_item: [0.45, 0.85, 1.0, 1.0],
            skill_cell: 22.0,
            buff_cell: 16.0,
            grid_cell: 20.0,
            grid_gap: 2.0,
            grid_bar: 8.0,
        }
    }
}

impl Style {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// 편집기가 보여 줄 색 칸 — (파일 이름, 화면 이름, 값).
    pub(crate) fn colors_mut(&mut self) -> [(&'static str, &'static str, &mut [f32; 4]); 25] {
        [
            ("text", "글자", &mut self.text),
            ("text_dim", "흐린 글자", &mut self.text_dim),
            ("text_off", "꺼진 글자", &mut self.text_off),
            ("bar_back", "막대 바탕", &mut self.bar_back),
            ("bar_edge", "막대 테두리", &mut self.bar_edge),
            ("panel_tint", "창 그림 색", &mut self.panel_tint),
            ("slot_back", "칸 바탕", &mut self.slot_back),
            ("cell_edge", "칸 테두리", &mut self.cell_edge),
            ("skill_fill", "스킬 칸 채움", &mut self.skill_fill),
            (
                "skill_fill_dim",
                "스킬 칸 (MP 부족)",
                &mut self.skill_fill_dim,
            ),
            ("cooldown_shade", "쿨타임 그늘", &mut self.cooldown_shade),
            ("scroll_track", "스크롤 바탕", &mut self.scroll_track),
            ("scroll_thumb", "스크롤 손잡이", &mut self.scroll_thumb),
            ("row_selected", "고른 줄", &mut self.row_selected),
            ("tooltip_back", "도움말 바탕", &mut self.tooltip_back),
            ("button_back", "버튼 바탕", &mut self.button_back),
            ("button_hover", "버튼 (마우스 올림)", &mut self.button_hover),
            ("button_press", "버튼 (눌림)", &mut self.button_press),
            ("button_edge", "버튼 테두리", &mut self.button_edge),
            ("backdrop", "겹친 창 아래 덮개", &mut self.backdrop),
            ("map_back", "미니맵 바탕", &mut self.map_back),
            ("map_player", "미니맵 플레이어", &mut self.map_player),
            ("map_enemy", "미니맵 적", &mut self.map_enemy),
            ("map_friend", "미니맵 우호", &mut self.map_friend),
            ("map_item", "미니맵 아이템", &mut self.map_item),
        ]
    }

    /// 편집기가 보여 줄 크기 칸 — (파일 이름, 화면 이름, 값).
    pub(crate) fn sizes_mut(&mut self) -> [(&'static str, &'static str, &mut f32); 5] {
        [
            ("skill_cell", "단축키 칸", &mut self.skill_cell),
            ("buff_cell", "버프 칸", &mut self.buff_cell),
            ("grid_cell", "가방 칸", &mut self.grid_cell),
            ("grid_gap", "가방 칸 사이", &mut self.grid_gap),
            ("grid_bar", "스크롤 막대 폭", &mut self.grid_bar),
        ]
    }

    /// 테마 파일 `style` 블록의 줄들 — 기본값과 다른 칸만 (편집기가 블록을 갈아 끼운다).
    pub(crate) fn entries(&self) -> Vec<String> {
        let base = Self::default();
        let (mut me, mut d) = (*self, base);
        let mut lines: Vec<String> = me
            .colors_mut()
            .into_iter()
            .zip(d.colors_mut())
            .filter(|((_, _, v), (_, _, d))| **v != **d)
            .map(|((key, _, v), _)| {
                format!(
                    "{key}: ({}, {}, {}, {}),",
                    fmt_unit(v[0]),
                    fmt_unit(v[1]),
                    fmt_unit(v[2]),
                    fmt_unit(v[3])
                )
            })
            .collect();
        let (mut me, mut d) = (*self, base);
        lines.extend(
            me.sizes_mut()
                .into_iter()
                .zip(d.sizes_mut())
                .filter(|((_, _, v), (_, _, d))| **v != **d)
                .map(|((key, _, v), _)| format!("{key}: {},", fmt_unit(*v))),
        );
        lines
    }
}

/// 소수 둘째 자리까지, 늘 소수점이 있게 (RON 이 실수로 읽게).
fn fmt_unit(v: f32) -> String {
    format!("{v:.2}")
}

/// 테마 파일의 `style` 블록만 갈아 끼운다 (없으면 맨 끝에 넣는다) — 다른 줄의 주석은 그대로.
pub(crate) fn patch_style(text: &str, style: &Style) -> Result<String, String> {
    crate::ron_patch::replace_block(text, "style", '(', &style.entries())
}

/// 위젯 하나의 색 덮어쓰기 (UI 1단계) — 적은 칸만 테마 `style` 대신 쓴다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WidgetStyle {
    /// 글자 색 (글자·문단·버튼 글·칸 수).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) text: Option<[f32; 4]>,
    /// 바탕 — 버튼 바탕·칸 바탕·막대 바탕.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) back: Option<[f32; 4]>,
    /// 테두리 — 버튼·칸·막대 테두리.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) edge: Option<[f32; 4]>,
    /// 버튼·칸 마우스 올림.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) hover: Option<[f32; 4]>,
    /// 버튼 눌림.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) press: Option<[f32; 4]>,
}

impl WidgetStyle {
    pub(crate) fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// 테마 스타일에 이 위젯의 덮어쓰기를 얹는다.
    pub(crate) fn apply(&self, mut s: Style) -> Style {
        if let Some(c) = self.text {
            s.text = c;
        }
        if let Some(c) = self.back {
            s.button_back = c;
            s.slot_back = c;
            s.bar_back = c;
        }
        if let Some(c) = self.edge {
            s.button_edge = c;
            s.cell_edge = c;
            s.bar_edge = c;
        }
        if let Some(c) = self.hover {
            s.button_hover = c;
        }
        if let Some(c) = self.press {
            s.button_press = c;
        }
        s
    }

    /// 편집기가 보여 줄 칸 — (파일 이름, 화면 이름, 값).
    pub(crate) fn slots_mut(&mut self) -> [(&'static str, &'static str, &mut Option<[f32; 4]>); 5] {
        [
            ("text", "글자", &mut self.text),
            ("back", "바탕", &mut self.back),
            ("edge", "테두리", &mut self.edge),
            ("hover", "마우스 올림", &mut self.hover),
            ("press", "눌림", &mut self.press),
        ]
    }
}

/// 편집 중 고른 위젯의 테두리.
const SELECT: [f32; 4] = [1.0, 0.82, 0.25, 1.0];
/// 편집 중 컨테이너(그림 없는 패널)의 테두리 — 안 보이면 잡을 수 없다.
const GUIDE: [f32; 4] = [0.45, 0.55, 0.75, 0.55];
/// 그림을 못 읽은 그림 위젯의 테두리 — 자리는 보이게.
const MISSING: [f32; 4] = [0.95, 0.35, 0.75, 0.9];

/// 위젯 하나가 쓰는 깊이 칸 수 (테두리·바탕·채움·글자·선택 테두리).
const BIAS_SLOTS: f32 = 6.0;
const BIAS_EDGE: f32 = 1.0;
const BIAS_BACK: f32 = 2.0;
const BIAS_FILL: f32 = 3.0;
/// 스킬 칸의 쿨타임 그늘 — 채움 위, 글자 아래.
const BIAS_SHADE: f32 = 3.5;
const BIAS_TEXT: f32 = 4.0;
const BIAS_SELECT: f32 = 5.0;
/// 깊이 구간을 넘지 않도록 위젯 수를 제한한다 (Overlay 구간 0.32 / 1e-4 = 3200 칸).
const MAX_DRAWN: usize = 400;

/// 글자 문구에 쓸 수 있는 값 이름 — 여기 없는 이름은 파일을 읽을 때 거부한다.
/// 값 이름의 화면 설명 (UI 2단계) — 위젯 편집기의 "값 넣기" 목록이 보여 준다. 묶음 이름이 앞에 온다.
pub(crate) fn placeholder_label(name: &str) -> (&'static str, String) {
    let simple = |group: &'static str, label: &str| (group, label.to_owned());
    match name {
        "hp" => simple("플레이어", "체력"),
        "max_hp" => simple("플레이어", "최대 체력"),
        "mp" => simple("플레이어", "마나"),
        "max_mp" => simple("플레이어", "최대 마나"),
        "level" => simple("플레이어", "레벨"),
        "exp" => simple("플레이어", "경험치"),
        "exp_to_next" => simple("플레이어", "다음 레벨까지 필요한 경험치"),
        "class" => simple("플레이어", "직업 이름"),
        "player_name" => simple("플레이어", "캐릭터 이름"),
        "gold" => simple("플레이어", "소지금 (기본 재화)"),
        "attack" => simple("플레이어", "공격력"),
        "defense" => simple("플레이어", "방어력"),
        "revive" => simple("플레이어", "부활까지 남은 초 (쓰러졌을 때)"),
        "target_name" => simple("대상", "고른 대상 이름 (없으면 빈 글)"),
        "target_level" => simple("대상", "고른 대상 레벨"),
        "target_hp" => simple("대상", "고른 대상 체력"),
        "target_max_hp" => simple("대상", "고른 대상 최대 체력"),
        "clock" => simple("월드", "월드 시각 (\"21:30 밤\")"),
        "zone_name" => simple("월드", "지금 레벨 이름"),
        "loading" => simple("월드", "로딩 진행 %"),
        "npc_name" | "npc_profile" | "npc_page" => simple(
            "NPC 창",
            match name {
                "npc_name" => "말 건 NPC 이름",
                "npc_profile" => "NPC 인사말",
                _ => "지금 쪽 이름",
            },
        ),
        "bag_tab" => simple("인벤토리", "보고 있는 가방 이름"),
        "faction_name" | "race_name" | "race_description" => simple(
            "새 게임",
            match name {
                "faction_name" => "고른 진영",
                "race_name" => "고른 종족",
                _ => "종족 설명",
            },
        ),
        "recipe_name" | "recipe_info" => simple(
            "제작 창",
            if name == "recipe_name" {
                "고른 레시피 이름"
            } else {
                "고른 레시피 재료·수수료"
            },
        ),
        "skill_name" | "skill_info" => simple(
            "스킬창",
            if name == "skill_name" {
                "고른 스킬 이름"
            } else {
                "고른 스킬 설명·수치"
            },
        ),
        "trait_name" | "trait_info" => simple(
            "특성창",
            if name == "trait_name" {
                "고른 특성 이름"
            } else {
                "고른 특성 효과"
            },
        ),
        n if n.starts_with("look_") => ("캐릭터 만들기", format!("고른 외형 — {}", &n[5..])),
        _ => ("기타", name.to_owned()),
    }
}

pub(crate) const PLACEHOLDERS: &[&str] = &[
    "hp",
    "max_hp",
    "player_name",
    "target_name",
    "target_level",
    "target_hp",
    "target_max_hp",
    "zone_name",
    "mp",
    "max_mp",
    "level",
    "exp",
    "exp_to_next",
    "loading",
    "revive",
    "class",
    "gold",
    "attack",
    "defense",
    "clock",
    "npc_name",
    "npc_profile",
    "npc_page",
    // 캐릭터 커스터마이징 (C3) — `appearance::placeholder_names` 와 같은 목록.
    "look_template",
    "look_reference",
    "look_skin",
    "look_feature",
    "look_feature_color",
    "look_eyes",
    "look_eyes_color",
    "look_face",
    "look_face_color",
    "look_hair",
    "look_hair_color",
    "look_hair_back",
    "look_hair_back_color",
    "look_facial",
    "look_facial_color",
    "look_top",
    "look_top_color",
    "look_bottom",
    "look_bottom_color",
    "look_shoes",
    "look_shoes_color",
    "look_hat",
    "look_hat_color",
    "look_cape",
    "look_cape_color",
    "look_head",
    "look_head_color",
    // 인벤토리 칸 창 — 보고 있는 가방 이름.
    "bag_tab",
    // 새 게임의 진영·종족 고르기.
    "faction_name",
    "race_name",
    "race_description",
    // 제작 창 — 고른 레시피.
    "recipe_name",
    "recipe_info",
    // 스킬창·특성창 — 고른 것.
    "skill_name",
    "skill_info",
    "trait_name",
    "trait_info",
];

// ─────────────────────────────────────────────────────────────────────────────
// 테마 파일
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ThemeFile {
    pub(crate) version: u32,
    pub(crate) font: FontFile,
    pub(crate) panel: PanelFile,
    /// UI 확대 배율. **정수여야** 픽셀이 뭉개지지 않는다.
    pub(crate) scale: u32,
    /// 시스템 폰트로 글자를 그린다 (P7-E) — **한글을 쓰려면 이것이 필요하다.**
    /// 없으면 비트맵 폰트(`font`)로 그린다 (영문·숫자만).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) text_font: Option<TextFontFile>,
    /// 위젯 색·칸 크기 (UI 1단계) — 적지 않으면 엔진 기본값.
    #[serde(default, skip_serializing_if = "Style::is_default")]
    pub(crate) style: Style,
    /// 스킨 — 이름 → 상태별 그림 (UI 4단계, `crate::ui_skin`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) skins: BTreeMap<String, crate::ui_skin::Skin>,
    /// 위젯이 스킨을 고르지 않았을 때 역할마다 쓰는 스킨.
    #[serde(
        default,
        skip_serializing_if = "crate::ui_skin::DefaultSkins::is_default"
    )]
    pub(crate) default_skins: crate::ui_skin::DefaultSkins,
}

/// 시스템 폰트 설정 — 파일을 찾아 글자를 그때그때 구워 쓴다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TextFontFile {
    /// 글자 크기 (UI 픽셀). 실제로는 `scale` 을 곱한 픽셀로 구워 1:1 로 그린다.
    pub(crate) size: u32,
    /// 폰트 파일 후보 — 앞에서부터 찾는다. **비우면 OS 별 기본 후보 목록**을 쓴다.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) candidates: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FontFile {
    pub(crate) image: String,
    pub(crate) advance: u32,
    pub(crate) line_height: u32,
    pub(crate) runs: Vec<RunFile>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RunFile {
    pub(crate) chars: String,
    pub(crate) x: u32,
    pub(crate) y: u32,
    pub(crate) size: (u32, u32),
}

/// 9-slice 로 늘려 쓰는 창 그림.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PanelFile {
    pub(crate) x: u32,
    pub(crate) y: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// 늘어나지 않는 가장자리 두께 (픽셀).
    pub(crate) border: u32,
}

// ─────────────────────────────────────────────────────────────────────────────
// 화면 파일
// ─────────────────────────────────────────────────────────────────────────────

/// 화면 한 장 = 위젯 트리 하나.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ScreenFile {
    pub(crate) version: u32,
    /// 사람이 읽는 이름 — 편집기 목록에 보인다.
    pub(crate) name: String,
    /// 화면이 열릴 때 부를 스크립트 함수 — 버튼 스크립트(P17)와 같은 규칙 (`data/` 기준 `.rhai`,
    /// 인자 없는 함수). 없으면 아무 일도 없다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) on_open: Option<ScriptCall>,
    /// 열릴 때의 전환 효과 (UI 7단계) — `transition: Some((kind: Slide, ms: 180))`. 없으면 바로 뜬다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) transition: Option<Transition>,
    /// 최상위 위젯 — 목록 순서대로 그린다 (뒤가 위).
    pub(crate) widgets: Vec<Widget>,
}

impl ScreenFile {
    /// 새 화면 — 편집기의 "새 화면".
    pub(crate) fn new(name: &str) -> Self {
        Self {
            version: FORMAT_VERSION,
            name: name.to_owned(),
            on_open: None,
            transition: None,
            widgets: Vec::new(),
        }
    }
}

/// 화면이 열릴 때의 전환 — 그린 명령을 뒤에서 고친다(위젯마다 따로 만들지 않는다).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Transition {
    pub(crate) kind: TransitionKind,
    /// 걸리는 시간 (ms).
    #[serde(default = "transition_ms")]
    pub(crate) ms: u32,
}

fn transition_ms() -> u32 {
    180
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum TransitionKind {
    /// 투명에서 서서히.
    #[default]
    Fade,
    /// 아래에서 미끄러져 올라오며 서서히.
    Slide,
    /// 화면 가운데를 기준으로 조금 작게 시작해 커지며 서서히.
    Pop,
}

impl TransitionKind {
    pub(crate) const ALL: [Self; 3] = [Self::Fade, Self::Slide, Self::Pop];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Fade => "서서히",
            Self::Slide => "미끄러짐",
            Self::Pop => "튀어나옴",
        }
    }
}

/// 전환 진행 `p`(0~1, 이미 감속을 건 값)에 맞춰 화면 좌표 명령을 고친다 — 색은 투명도를 곱하고
/// 자리는 밀거나 가운데 기준으로 키운다.
fn apply_transition(
    kind: TransitionKind,
    p: f32,
    viewport: (f32, f32),
    cmds: &mut [RenderCommand],
) {
    let p = p.clamp(0.0, 1.0);
    let (shift, scale) = match kind {
        TransitionKind::Fade => (0.0, 1.0),
        TransitionKind::Slide => ((1.0 - p) * 40.0, 1.0),
        TransitionKind::Pop => (0.0, 0.85 + 0.15 * p),
    };
    let mid = Vec2::new(viewport.0 * 0.5, viewport.1 * 0.5);
    let place = |v: Vec2| mid + (v - mid) * scale + Vec2::new(0.0, shift);
    for c in cmds {
        match c {
            RenderCommand::DrawRect {
                center,
                size,
                color,
                ..
            } => {
                *center = place(*center);
                *size *= scale;
                color[3] *= p;
            }
            RenderCommand::DrawSprite {
                pos, size, tint, ..
            } => {
                let at = place(Vec2::new(pos.x, pos.y));
                pos.x = at.x;
                pos.y = at.y;
                *size *= scale;
                tint[3] *= p;
            }
            _ => {}
        }
    }
}

/// 스크립트 함수 하나 — `path` 는 `data/` 기준 `.rhai`, `call` 은 인자 없는 함수 이름.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ScriptCall {
    pub(crate) path: String,
    pub(crate) call: String,
}

impl ScriptCall {
    fn check(&self, what: &str) -> Result<(), String> {
        if !crate::game_data::script_path_ok(&self.path) {
            return Err(format!(
                "{what}: 스크립트 경로 '{}' — data/ 기준, 소문자, '/' 구분, .rhai",
                self.path
            ));
        }
        if !is_identifier(&self.call) {
            return Err(format!(
                "{what}: 스크립트 함수 이름 '{}' 이 올바르지 않음",
                self.call
            ));
        }
        Ok(())
    }
}

/// 위젯 하나 — 편집기가 고치는 단위. 자식을 가질 수 있다 (계층).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Widget {
    /// **한 화면 안에서 고유한** 이름. 겹치면 읽을 때 거부한다.
    pub(crate) id: String,
    pub(crate) anchor: Anchor,
    /// 앵커 기준점에서의 오프셋 (UI 픽셀, 오른쪽·아래가 +).
    pub(crate) pos: (i32, i32),
    /// 크기 (UI 픽셀). `None` 이면 종류마다 다르다 — [`WidgetKind`] 참고.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) size: Option<(u32, u32)>,
    /// 언제 보이는가. 숨은 위젯의 **자식도 함께 숨는다.**
    #[serde(default, skip_serializing_if = "Show::is_default")]
    pub(crate) show: Show,
    pub(crate) kind: WidgetKind,
    /// 이 위젯만의 색 (UI 1단계) — 적은 칸만 테마 `style` 을 덮어쓴다.
    #[serde(default, skip_serializing_if = "WidgetStyle::is_empty")]
    pub(crate) style: WidgetStyle,
    /// 스킨 이름 (UI 4단계) — 없으면 테마의 그 역할 기본 스킨, `Some("")` 이면 스킨 없이 색만.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) skin: Option<String>,
    /// 자동 정렬 (UI 5단계) — 있으면 **자식을 차례로 가로·세로로 늘어놓는다.** 자식의 앵커는 무시하고
    /// `pos` 는 제자리에서 더 미는 양이 된다. 숨은 자식은 자리를 차지하지 않는다(목록이 접힌다).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) stack: Option<Stack>,
    /// 자식 — 이 위젯의 사각형이 자식들의 부모 사각형이 된다.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) children: Vec<Widget>,
}

/// 자식을 늘어놓는 법 — `stack: Some((dir: Row, gap: 4, pad: 4, align: Center))`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Stack {
    /// 가로(`Row`, 왼쪽부터) · 세로(`Column`, 위부터).
    pub(crate) dir: StackDir,
    /// 자식 사이 간격 (UI 픽셀).
    #[serde(default)]
    pub(crate) gap: i32,
    /// 부모 가장자리에서 띄우는 양 (UI 픽셀).
    #[serde(default)]
    pub(crate) pad: i32,
    /// 늘어놓는 축과 수직인 쪽의 맞춤 — 가로면 위·가운데·아래, 세로면 왼쪽·가운데·오른쪽.
    #[serde(default)]
    pub(crate) align: StackAlign,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum StackDir {
    #[default]
    Row,
    Column,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum StackAlign {
    #[default]
    Start,
    Center,
    End,
}

impl Widget {
    pub(crate) fn new(id: &str, kind: WidgetKind) -> Self {
        Self {
            id: id.to_owned(),
            anchor: Anchor::TopLeft,
            pos: (0, 0),
            size: kind.default_size(),
            show: Show::Always,
            kind,
            style: WidgetStyle::default(),
            skin: None,
            stack: None,
            children: Vec::new(),
        }
    }
}

/// 기준점 — 부모 사각형의 어느 지점에 붙을지.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Anchor {
    #[default]
    TopLeft,
    Top,
    TopRight,
    Left,
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

/// 한 축에서의 붙는 위치.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Start,
    Mid,
    End,
}

impl Anchor {
    /// 아홉 가지 전부 — 편집기 드롭다운용. 화면에 보이는 자리 순서대로.
    pub(crate) const ALL: [Self; 9] = [
        Self::TopLeft,
        Self::Top,
        Self::TopRight,
        Self::Left,
        Self::Center,
        Self::Right,
        Self::BottomLeft,
        Self::Bottom,
        Self::BottomRight,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::TopLeft => "왼쪽 위",
            Self::Top => "위 가운데",
            Self::TopRight => "오른쪽 위",
            Self::Left => "왼쪽 가운데",
            Self::Center => "가운데",
            Self::Right => "오른쪽 가운데",
            Self::BottomLeft => "왼쪽 아래",
            Self::Bottom => "아래 가운데",
            Self::BottomRight => "오른쪽 아래",
        }
    }

    fn horizontal(self) -> Side {
        match self {
            Self::TopLeft | Self::Left | Self::BottomLeft => Side::Start,
            Self::Top | Self::Center | Self::Bottom => Side::Mid,
            Self::TopRight | Self::Right | Self::BottomRight => Side::End,
        }
    }

    fn vertical(self) -> Side {
        match self {
            Self::TopLeft | Self::Top | Self::TopRight => Side::Start,
            Self::Left | Self::Center | Self::Right => Side::Mid,
            Self::BottomLeft | Self::Bottom | Self::BottomRight => Side::End,
        }
    }

    /// 부모 사각형 안에서의 왼쪽 위 좌표 (화면 픽셀).
    fn origin(self, parent: Rect, pos: (f32, f32), size: (f32, f32)) -> Vec2 {
        let along = |side: Side, start: f32, room: f32, len: f32, offset: f32| match side {
            Side::Start => start + offset,
            Side::Mid => start + (room - len) * 0.5 + offset,
            Side::End => start + room - len + offset,
        };
        Vec2::new(
            along(self.horizontal(), parent.x, parent.w, size.0, pos.0),
            along(self.vertical(), parent.y, parent.h, size.1, pos.1),
        )
    }
}

/// 언제 보이는가.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Show {
    /// 화면이 떠 있으면 늘 보인다.
    #[default]
    Always,
    /// 인벤토리를 열었을 때만 (**I**).
    ItemsOpen,
    /// 플레이어가 쓰러져 있는 동안만 — 어둡게 덮기·"N초 뒤 일어납니다".
    Down,
    /// 캐릭터 만들기(C3)의 한 줄 — **위젯 이름 앞부분이 분류**(`eyes_prev`·`hair_back_label`)이고, 고른 템플릿에
    /// 그 분류의 파츠가 없으면 숨는다 (오브젝트헤드 템플릿에는 눈·입·머리카락 줄이 없다). 분류가 아닌 이름은 늘 보인다.
    LookRow,
    /// 고른 대상이 있을 때만 — 대상 창.
    Target,
}

impl Show {
    pub(crate) const ALL: [Self; 5] = [
        Self::Always,
        Self::ItemsOpen,
        Self::Down,
        Self::LookRow,
        Self::Target,
    ];

    fn is_default(&self) -> bool {
        matches!(self, Self::Always)
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Always => "항상",
            Self::ItemsOpen => "인벤토리 열었을 때",
            Self::Down => "쓰러져 있을 때",
            Self::LookRow => "템플릿에 그 분류가 있을 때",
            Self::Target => "대상이 있을 때",
        }
    }

    fn visible(self, values: &Values, id: &str) -> bool {
        match self {
            Self::Always => true,
            Self::ItemsOpen => values.show_items,
            Self::Down => values.down,
            Self::Target => values.target.is_some(),
            Self::LookRow => values.look.as_ref().is_none_or(|look| {
                crate::appearance::row_category(id)
                    .is_none_or(|cat| !look.absent.iter().any(|a| a == cat))
            }),
        }
    }
}

/// 위젯 종류. **코드가 아는 것은 이 종류뿐**이고 나머지는 데이터다.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) enum WidgetKind {
    /// 창·그룹. `frame` 이면 9-slice 창 그림을 깔고, 아니면 자리만 잡는 투명 컨테이너다.
    /// `size` 가 없으면 **부모 사각형 전체**를 차지한다.
    Panel { frame: bool },
    /// 한 줄 글자. `{hp}` 처럼 값 이름을 넣는다 ([`PLACEHOLDERS`]).
    /// `size` 가 없으면 글자 크기에 맞춘다.
    Text { format: String },
    /// 비율 막대 (HP·경험치). `size` 가 필요하다.
    Bar {
        source: BarSource,
        /// 채움 색 (sRGB).
        color: (f32, f32, f32),
    },
    /// 인벤토리 칸 격자. `size` 가 없으면 칸 수와 내용에 맞춘다.
    Items { columns: u32 },
    /// 단축키 스킬 칸 — 숫자키 번호·쿨타임·MP 부족을 보여 준다. 가로 한 줄.
    /// `size` 가 없으면 칸 수에 맞춘다 (스킬이 없으면 칸 하나 자리).
    Skills,
    /// 걸려 있는 버프 — 색 칸에 남은 초 (R2b). 크기는 칸 수에 맞춘다.
    Buffs,
    /// 누를 수 있는 버튼 — 눌리면 [`Action`] 을 낸다.
    /// `size` 가 없으면 글자 + 여백에 맞춘다.
    Button { label: String, action: Action },
    /// 그림 — 배너·로딩 그림·아이콘 (PHASE_2 §5). `path` 는 작업 디렉터리 기준 PNG.
    /// `size` 가 없으면 **그림(또는 `region`) 원래 크기 × 배율**로 그린다.
    Image {
        path: String,
        /// 그림의 일부만 — 픽셀 사각형 `(x, y, 너비, 높이)`. 없으면 그림 전체.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        region: Option<(u32, u32, u32, u32)>,
        /// 0 보다 크면 **9-slice** — 이 두께(그림 픽셀)의 가장자리는 늘리지 않는다 (창·배너 틀).
        #[serde(default, skip_serializing_if = "is_zero")]
        border: u32,
        /// 곱하는 색 (sRGB, 알파 포함) — 흰색이면 그림 그대로.
        #[serde(default = "white", skip_serializing_if = "is_white")]
        tint: (f32, f32, f32, f32),
    },
    /// 단색 사각형 (sRGB, 알파 포함) — 화면을 어둡게 덮거나 띠를 깔 때.
    /// `size` 가 없으면 **부모 사각형 전체**를 차지한다 (창과 같다).
    Fill { color: (f32, f32, f32, f32) },
    /// 여러 줄 글 — 폭(`size` 의 너비)에 맞춰 줄을 바꾼다 (R4b, NPC 인사말). 값 이름은 [`Self::Text`] 와 같다.
    /// `size` 가 없으면 폭 200 UI 픽셀, 높이는 줄 수에 맞춘다. 넘치는 줄은 그리지 않는다.
    Paragraph { format: String },
    /// 누를 수 있는 줄 목록 — 무엇을 보여 줄지는 [`ListSource`] (R4b, T2).
    /// 줄마다 왼쪽 글·오른쪽 글(값·상태). 넘치는 줄은 그리지 않는다. `size` 가 없으면 폭 200, 높이 6줄.
    List {
        row_height: u32,
        /// 적지 않으면 NPC 창 — 예전 화면 파일이 그대로 읽힌다.
        #[serde(default, skip_serializing_if = "ListSource::is_npc")]
        source: ListSource,
    },
    /// 만드는 중인 캐릭터 (C3) — 남·동·북·서 네 방향을 가로로, 제자리 걷기. 칸에 들어가는
    /// 가장 큰 **정수 배율**로 그린다(픽셀이 뭉개지지 않게). `size` 가 없으면 240×80 UI 픽셀.
    CharacterPreview,
    /// 가방 칸 격자 — 보고 있는 가방([`Action::BagTab`])의 칸을 **칸 번호 그대로** `columns × rows` 만큼,
    /// 오른쪽 스크롤 막대로 줄을 내린다. 칸을 누르면 쓰거나 입고([`Action::BagCell`]), 올리면 이름이 뜬다.
    /// `size` 가 없으면 칸 수에 맞춘다(칸 20 UI 픽셀).
    ///
    /// `source` 로 다른 칸을 볼 수도 있다 — 스킬창의 보유 스킬·특성창의 특성·스킬 장착 칸(단축키). 그때 칸을 누르면
    /// 그 칸을 **고른다**(고른 칸은 밝게, [`WidgetKind::PickedIcon`]·`{skill_*}`·`{trait_*}` 이 그것을 보인다).
    ItemGrid {
        columns: u32,
        rows: u32,
        #[serde(default, skip_serializing_if = "GridSource::is_bag")]
        source: GridSource,
    },
    /// 장비 칸 하나 — 그 자리에 입은 아이템. 누르면 벗는다([`Action::EquipCell`]). 비었으면 자리 이름이 흐리게.
    /// 장비창 모양은 이 칸들을 어디에 두느냐다 — 데이터. `size` 가 없으면 22×22.
    EquipSlot {
        slot: SlotName,
        /// 같은 자리 안의 몇 번째 칸 (반지 2칸이면 0·1). 고정 자리는 0.
        #[serde(default, skip_serializing_if = "is_zero_u8")]
        index: u8,
    },
    /// 플레이 중인 캐릭터의 지금 모습 (앞모습, 입은 장비까지) — 장비창 가운데. `size` 가 없으면 60×80.
    PlayerPreview,
    /// 제작 창에서 고른 레시피의 결과물 아이콘. `size` 가 없으면 40×40.
    RecipeIcon,
    /// 스킬창·특성창에서 고른 칸의 아이콘을 크게. `size` 가 없으면 40×40.
    PickedIcon { source: GridSource },
    /// 미니맵 — 플레이어 둘레 `range` m 를 정사각형에 담아 유닛·아이템을 점으로 (화면 방향 그대로, 플레이어가 가운데).
    /// 색은 테마 `style` 의 `map_*`. `size` 가 없으면 64×64.
    Minimap { range: f32 },
    /// 재사용 부품 (UI 6단계) — `ui/parts/<이름>.ui.ron` 화면의 위젯들을 이 사각형 안에 그대로 그린다.
    /// 부품 원본을 고치면 그 부품을 쓰는 화면이 모두 따라 바뀐다. `screen` 은 `"parts/<이름>"`.
    /// `size` 가 없으면 100×40.
    Part { screen: String },
}

/// 미니맵 점 하나 — 플레이어에서 화면 오른쪽(`x`)·위(`y`)로 몇 m.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct MapDot {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) kind: DotKind,
}

/// 미니맵 점의 종류.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DotKind {
    Player,
    Enemy,
    Friend,
    Item,
}

/// 고른 대상 (대상 창).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct TargetValues {
    pub(crate) name: String,
    pub(crate) level: u32,
    pub(crate) hp: u32,
    pub(crate) max_hp: u32,
}

/// 칸 격자가 보는 칸 (스킬·특성 창).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum GridSource {
    /// 보고 있는 가방 — 기본.
    #[default]
    Bag,
    /// 가진 스킬 (기본 공격 빼고).
    Skills,
    /// 특성 (숨은 특성은 얻은 뒤에).
    Traits,
    /// 스킬 장착 칸 — 단축키 1~9.
    Hotbar,
}

impl GridSource {
    pub(crate) const ALL: [Self; 4] = [Self::Bag, Self::Skills, Self::Traits, Self::Hotbar];

    #[allow(clippy::trivially_copy_pass_by_ref)] // serde 가 참조로 넘긴다
    fn is_bag(&self) -> bool {
        *self == Self::Bag
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Bag => "가방",
            Self::Skills => "보유 스킬",
            Self::Traits => "특성",
            Self::Hotbar => "스킬 장착 칸",
        }
    }
}

fn is_zero_u8(v: &u8) -> bool {
    *v == 0
}

/// 장비 자리 이름 — 화면 파일에 적는 [`nexus_sim::EquipSlot`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum SlotName {
    Weapon,
    Head,
    Body,
    Hand,
    Shoes,
    Legs,
    /// 장신구 종류 번호 (`rules.ron` 의 `accessory_slots`).
    Accessory(u16),
}

impl SlotName {
    pub(crate) const FIXED: [Self; 6] = [
        Self::Head,
        Self::Body,
        Self::Legs,
        Self::Weapon,
        Self::Hand,
        Self::Shoes,
    ];

    pub(crate) fn pos(self, index: u8) -> nexus_sim::EquipPos {
        use nexus_sim::{AccessoryKind, EquipSlot};
        let slot = match self {
            Self::Weapon => EquipSlot::Weapon,
            Self::Head => EquipSlot::Head,
            Self::Body => EquipSlot::Body,
            Self::Hand => EquipSlot::Hand,
            Self::Shoes => EquipSlot::Shoes,
            Self::Legs => EquipSlot::Legs,
            Self::Accessory(k) => EquipSlot::Accessory(AccessoryKind(k)),
        };
        nexus_sim::EquipPos { slot, index }
    }

    pub(crate) fn label(self) -> String {
        match self {
            Self::Weapon => String::from("무기"),
            Self::Head => String::from("투구"),
            Self::Body => String::from("갑옷"),
            Self::Hand => String::from("장갑"),
            Self::Shoes => String::from("신발"),
            Self::Legs => String::from("하의"),
            Self::Accessory(k) => format!("장신구 {k}"),
        }
    }
}

/// 인벤토리 칸 창이 보고 있는 가방.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum BagTab {
    #[default]
    Consumable,
    Equipment,
}

impl BagTab {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Consumable => "소모품",
            Self::Equipment => "장비",
        }
    }
}

/// 목록 위젯이 보여 주는 것 (T2).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) enum ListSource {
    /// NPC 창의 지금 쪽 — 기능 메뉴·사기·팔기·제작·이동·창고·퀘스트. 누르면 [`Action::NpcRow`].
    #[default]
    Npc,
    /// 던전 목표와 진행 중인 퀘스트 목표 — 읽기만.
    Tracker,
    /// 장비 자리 — 누르면 벗는다.
    Equipment,
    /// 소모품·장비 가방 — 누르면 쓰거나 입는다.
    Bag,
    /// 배운 스킬 — 누르면 단축키에 넣거나 뺀다.
    Skills,
    /// 진행 중인 퀘스트 — 두 번 누르면 포기한다.
    Quests,
    /// 새 게임 — 고를 수 있는 진영. 누르면 그 진영을 고른다.
    Factions,
    /// 새 게임 — 고른 진영에 설 수 있는 종족. 누르면 그 종족을 고른다.
    Races,
    /// 제작 창 — 말을 건 NPC 의 제작 표 레시피 (결과물 아이콘·만들 수 있나). 누르면 그 레시피를 고른다.
    Recipes,
    /// 제작 창 — 고른 레시피의 재료와 수수료 (가진 수/필요한 수). 읽기만.
    Materials,
    /// 이벤트 기록 (전투·획득·알림) — 최근 것이 아래. 읽기만, 보통 글자 색.
    Log,
}

impl ListSource {
    pub(crate) const ALL: [Self; 11] = [
        Self::Npc,
        Self::Tracker,
        Self::Equipment,
        Self::Bag,
        Self::Skills,
        Self::Quests,
        Self::Factions,
        Self::Races,
        Self::Recipes,
        Self::Materials,
        Self::Log,
    ];

    fn is_npc(&self) -> bool {
        *self == Self::Npc
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Npc => "NPC 창",
            Self::Tracker => "목표 추적",
            Self::Equipment => "장비",
            Self::Bag => "가방",
            Self::Skills => "스킬",
            Self::Quests => "퀘스트",
            Self::Factions => "진영 (새 게임)",
            Self::Races => "종족 (새 게임)",
            Self::Recipes => "제작 레시피",
            Self::Materials => "제작 재료",
            Self::Log => "이벤트 기록",
        }
    }

    /// 이 목록의 줄.
    fn rows(self, v: &Values) -> &[ListRow] {
        match self {
            Self::Npc => v.npc.as_ref().map_or(&[][..], |n| n.rows.as_slice()),
            Self::Tracker => &v.lists.tracker,
            Self::Equipment => &v.lists.equipment,
            Self::Bag => &v.lists.bag,
            Self::Skills => &v.lists.skills,
            Self::Quests => &v.lists.quests,
            Self::Factions => &v.lists.factions,
            Self::Races => &v.lists.races,
            Self::Recipes => &v.lists.recipes,
            Self::Materials => &v.lists.materials,
            Self::Log => &v.lists.log,
        }
    }
}

/// NPC 창 밖의 목록들 (T2).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ListValues {
    pub(crate) tracker: Vec<ListRow>,
    pub(crate) equipment: Vec<ListRow>,
    pub(crate) bag: Vec<ListRow>,
    pub(crate) skills: Vec<ListRow>,
    pub(crate) quests: Vec<ListRow>,
    pub(crate) factions: Vec<ListRow>,
    pub(crate) races: Vec<ListRow>,
    pub(crate) recipes: Vec<ListRow>,
    pub(crate) materials: Vec<ListRow>,
    /// 이벤트 기록 — 최근 몇 줄, 오래된 것부터.
    pub(crate) log: Vec<ListRow>,
    /// 목록마다 휠로 내린 줄 수 — 없으면 0 (맨 위). 줄이 위젯을 넘칠 때만 뜻이 있다.
    pub(crate) scroll: Vec<(ListSource, usize)>,
}

impl ListValues {
    /// 그 목록을 내린 줄 수.
    pub(crate) fn scroll_of(&self, source: ListSource) -> usize {
        self.scroll
            .iter()
            .find(|(s, _)| *s == source)
            .map_or(0, |&(_, n)| n)
    }
}

fn is_zero(v: &u32) -> bool {
    *v == 0
}

fn white() -> (f32, f32, f32, f32) {
    (1.0, 1.0, 1.0, 1.0)
}

fn is_white(c: &(f32, f32, f32, f32)) -> bool {
    *c == white()
}

impl WidgetKind {
    pub(crate) fn label(&self) -> &'static str {
        match self {
            Self::Panel { .. } => "창",
            Self::Text { .. } => "글자",
            Self::Bar { .. } => "막대",
            Self::Items { .. } => "아이템 칸",
            Self::Skills => "스킬 칸",
            Self::Buffs => "버프 칸",
            Self::Button { .. } => "버튼",
            Self::Image { .. } => "그림",
            Self::Fill { .. } => "색 채움",
            Self::Paragraph { .. } => "문단",
            Self::List { .. } => "목록",
            Self::CharacterPreview => "캐릭터 미리보기",
            Self::ItemGrid { .. } => "가방 칸 격자",
            Self::EquipSlot { .. } => "장비 칸",
            Self::PlayerPreview => "플레이어 모습",
            Self::RecipeIcon => "레시피 아이콘",
            Self::PickedIcon { .. } => "고른 칸 아이콘",
            Self::Minimap { .. } => "미니맵",
            Self::Part { .. } => "부품",
        }
    }

    /// 편집기에서 새로 만들 때의 크기 — `None` 이면 내용에 맞춘다.
    fn default_size(&self) -> Option<(u32, u32)> {
        match self {
            Self::Bar { .. } => Some((110, 9)),
            Self::Panel { .. } => Some((160, 90)),
            Self::ItemGrid { .. } => Some((134, 100)),
            _ => None,
        }
    }
}

/// 막대가 보여 주는 값.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum BarSource {
    Hp,
    /// MP — 최대 MP 가 0 인 액터면 빈 막대.
    Mp,
    Exp,
    /// 로딩 화면의 진행 (레벨을 여는 중).
    Loading,
    /// 고른 대상의 체력 — 대상이 없으면 빈 막대.
    TargetHp,
}

impl BarSource {
    pub(crate) const ALL: [Self; 5] =
        [Self::Hp, Self::Mp, Self::Exp, Self::Loading, Self::TargetHp];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Hp => "HP",
            Self::Mp => "MP",
            Self::Exp => "경험치",
            Self::Loading => "로딩 진행",
            Self::TargetHp => "대상 HP",
        }
    }

    fn values(self, v: &Values) -> (u32, u32) {
        match self {
            Self::Hp => (v.hp, v.max_hp),
            Self::Mp => (v.mp, v.max_mp),
            Self::Exp => (v.exp, v.exp_to_next),
            Self::Loading => v.loading,
            Self::TargetHp => v.target.as_ref().map_or((0, 0), |t| (t.hp, t.max_hp)),
        }
    }
}

/// 버튼이 하는 일. **고정 목록 + 스크립트** — 흔한 것은 데이터로, 특별한 것은 Rhai 로.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) enum Action {
    /// 화면을 하나 더 띄운다 (스택에 쌓기).
    OpenScreen(String),
    /// 맨 위 화면을 닫는다.
    Close,
    /// 레벨을 연다 — 언리얼의 `Open Level`.
    OpenLevel(String),
    /// 시작 레벨로 (메인 화면으로 돌아가기).
    OpenStartLevel,
    /// 게임을 잇는다 (일시정지 해제).
    Resume,
    /// 엔진을 닫는다. 에디터에서는 플레이를 멈춘다.
    Quit,
    /// 스크립트 함수를 부른다 — 고정 동작으로 안 되는 특별한 일 (P17).
    /// `path` 는 `data/` 기준 `.rhai`, `call` 은 그 안의 **인자 없는** 함수 이름.
    Script { path: String, call: String },
    /// 그 직업으로 **새 게임**을 시작해 `level` 을 연다 (R2) — 저장 칸이 있어도 이어 하지 않는다
    /// (멈추면 그 칸을 덮어쓴다). 직업 고르기 화면의 버튼이 이것을 쓴다.
    NewGame { class: u32, level: String },
    /// 단축키 스킬을 쓴다 — 숫자키 1~9 를 누른 것과 같다. 스킬 칸([`WidgetKind::Skills`])을
    /// 누르면 그 칸의 번호로 이 동작이 난다.
    Skill(u32),
    /// NPC 창 목록의 그 줄을 누른다 (R4b) — 목록 위젯이 줄마다 낸다. 버튼에 직접 적을 일은 드물다.
    NpcRow(u32),
    /// NPC 창을 처음 메뉴로 (R4b) — "뒤로" 버튼.
    NpcBack,
    /// NPC 창이 아닌 목록의 그 줄을 누른다 (T2) — 목록 위젯이 줄마다 낸다.
    ListRow { source: ListSource, row: u32 },
    /// 그 직업으로 **캐릭터 만들기**를 연다 (C3) — 외형을 고른 뒤 [`Self::Begin`] 이 `level` 을 연다.
    /// 카탈로그가 없는 작업 폴더면 바로 [`Self::NewGame`] 처럼 시작한다.
    Customize { class: u32, level: String },
    /// 캐릭터 만들기의 한 줄을 넘긴다 (C3). `part` 는 `template`·`skin`·`random`·분류(`hair`…)·`분류_color`·
    /// `feature_color` (`appearance::look_target_ok`), `step` 은 넘길 칸 수(보통 ±1).
    Look { part: String, step: i32 },
    /// 만든 캐릭터로 새 게임을 시작한다 (C3).
    Begin,
    /// 인벤토리 칸 창이 볼 가방을 바꾼다 (탭 버튼).
    BagTab(BagTab),
    /// 인벤토리 칸 격자를 그 줄까지 내린다 — 스크롤 막대(화살표·막대 위아래)가 낸다.
    ScrollBag(u32),
    /// 가방 칸을 누른다 — 소모품은 쓰고 장비는 입는다. 칸 격자가 칸마다 낸다 (가방 칸 번호).
    BagCell(u32),
    /// 장비 칸을 누른다 — 입은 것을 벗는다.
    EquipCell { slot: SlotName, index: u8 },
    /// 제작 창에서 고른 레시피를 한 번 만든다.
    Craft,
    /// 고른 레시피를 여러 번 — 재료·수수료가 모자라는 만큼은 권한자가 거절한다.
    CraftTimes(u32),
    /// 스킬창 — 보유 스킬 칸을 고른다 (칸 번호).
    PickSkill(u32),
    /// 특성창 — 특성 칸을 고른다.
    PickTrait(u32),
    /// 스킬창 — 장착 칸(단축키 칸)을 고른다.
    PickHotbar(u32),
    /// 스킬·특성 칸 격자를 그 줄까지 내린다.
    ScrollGrid { source: GridSource, row: u32 },
    /// 목록을 그 줄까지 내린다 (마우스 휠).
    ScrollList { source: ListSource, row: u32 },
    /// 고른 스킬을 고른 장착 칸에 (칸을 고르지 않았으면 첫 빈 칸에).
    EquipSkill,
    /// 손 제작 창을 연다·닫는다 (B 키와 같다) — NPC 없이 `rules.ron` 의 `hand_crafts`.
    HandCraft,
    /// 아무것도 하지 않는다 — 배치만 해 두는 버튼.
    None,
}

impl Action {
    pub(crate) fn label(&self) -> &'static str {
        match self {
            Self::OpenScreen(_) => "화면 열기",
            Self::Close => "화면 닫기",
            Self::OpenLevel(_) => "레벨 열기",
            Self::OpenStartLevel => "시작 레벨로",
            Self::Resume => "계속하기",
            Self::Quit => "종료",
            Self::Script { .. } => "스크립트",
            Self::Skill(_) => "스킬 쓰기",
            Self::NewGame { .. } => "새 게임",
            Self::NpcRow(_) => "NPC 목록 줄",
            Self::NpcBack => "NPC 처음으로",
            Self::ListRow { .. } => "목록 줄",
            Self::Customize { .. } => "캐릭터 만들기",
            Self::Look { .. } => "외형 고르기",
            Self::Begin => "만든 캐릭터로 시작",
            Self::BagTab(_) => "가방 고르기",
            Self::ScrollBag(_) => "가방 스크롤",
            Self::BagCell(_) => "가방 칸",
            Self::EquipCell { .. } => "장비 칸",
            Self::Craft => "제작하기",
            Self::CraftTimes(_) => "여러 번 제작",
            Self::PickSkill(_) => "스킬 고르기",
            Self::PickTrait(_) => "특성 고르기",
            Self::PickHotbar(_) => "장착 칸 고르기",
            Self::ScrollGrid { .. } => "칸 스크롤",
            Self::ScrollList { .. } => "목록 스크롤",
            Self::EquipSkill => "스킬 장착",
            Self::HandCraft => "손 제작 창",
            Self::None => "없음",
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 그릴 때 쓰는 값 — 플레이 중이 아니어도 화면을 그릴 수 있어야 한다
// ─────────────────────────────────────────────────────────────────────────────

/// 버프 칸 하나 (R2b).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BuffSlot {
    pub(crate) color: [f32; 4],
    /// 남은 초 (올림).
    pub(crate) seconds: u32,
}

/// 단축키 스킬 칸 하나의 상태.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SkillSlot {
    /// 숫자키 (1부터).
    pub(crate) key: u8,
    /// 남은 쿨타임 비율 — 0 = 쓸 수 있음, 1 = 막 썼음.
    pub(crate) cooldown: f32,
    /// MP 가 충분한가 (쿨타임과 별개).
    pub(crate) usable: bool,
}

/// 화면이 읽는 값 모음. 플레이 중이면 시뮬레이션에서, 편집 중이면 [`Values::preview`] 에서 온다.
///
/// **화면 그리기가 `PlaySession` 을 직접 보지 않는 이유**: 메인 화면·설정 화면은 플레이 중이
/// 아닐 때 떠 있어야 하고, 위젯 편집기도 플레이 없이 미리보기를 해야 한다.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Values {
    /// 캐릭터 이름·지금 레벨 이름 (HUD).
    pub(crate) player_name: String,
    pub(crate) zone_name: String,
    /// 고른 대상 — 없으면 대상 창이 숨는다 ([`Show::Target`]).
    pub(crate) target: Option<TargetValues>,
    /// 미니맵 점 (플레이어 둘레).
    pub(crate) minimap: Vec<MapDot>,
    pub(crate) hp: u32,
    pub(crate) max_hp: u32,
    pub(crate) mp: u32,
    pub(crate) max_mp: u32,
    pub(crate) level: u32,
    pub(crate) exp: u32,
    pub(crate) exp_to_next: u32,
    /// 인벤토리 칸 — `(색, 개수)`.
    pub(crate) items: Vec<([f32; 4], u32)>,
    /// 단축키 스킬 칸 — 1번 키부터.
    pub(crate) skills: Vec<SkillSlot>,
    /// 걸려 있는 버프 (R2b).
    pub(crate) buffs: Vec<BuffSlot>,
    pub(crate) show_items: bool,
    /// 로딩 진행 `(지난 ms, 전체 ms)` — 레벨을 여는 동안만 0 이 아니다.
    pub(crate) loading: (u32, u32),
    /// 플레이어가 쓰러져 있다 ([`Show::Down`]).
    pub(crate) down: bool,
    /// 기본 부활까지 남은 초 (`{revive}`). 스크립트가 부활을 맡으면 `None` — 빈 글자가 된다.
    pub(crate) revive_in: Option<f32>,
    /// 플레이어 직업 이름 (`{class}`, R2). 직업이 없는 게임이면 빈 글자.
    pub(crate) class: String,
    /// 기본 재화 금액 (`{gold}`, R4).
    pub(crate) gold: u64,
    /// 말을 건 NPC 의 창 (R4b) — `{npc_name}`·`{npc_profile}`·`{npc_page}` 와 목록 위젯. 없으면 빈 글자·빈 목록.
    pub(crate) npc: Option<NpcValues>,
    /// 공격·방어 (`{attack}`·`{defense}`, T2).
    pub(crate) attack: u32,
    pub(crate) defense: u32,
    /// 월드 시각 (`{clock}` — `"21:30 밤"`). 낮·밤이 흐르지 않는 레벨이면 빈 글자.
    pub(crate) clock: String,
    pub(crate) lists: ListValues,
    /// 만드는 중인 캐릭터 (C3) — 캐릭터 만들기 창이 떠 있을 때만.
    pub(crate) look: Option<LookView>,
    /// 인벤토리 칸 창 — 보고 있는 가방.
    pub(crate) bag: BagValues,
    /// 스킬창 — 보유 스킬 칸과 고른 것.
    pub(crate) skill_grid: BagValues,
    /// 특성창 — 특성 칸과 고른 것.
    pub(crate) trait_grid: BagValues,
    /// 스킬창의 장착 칸 — 단축키 1~9.
    pub(crate) hotbar_grid: BagValues,
    /// 스킬창·특성창의 고른 것의 글 (`{skill_name}` `{skill_info}` `{trait_name}` `{trait_info}`).
    pub(crate) picked: PickedTexts,
    /// 장비 칸 — 자리마다.
    pub(crate) equipped: Vec<EquipValue>,
    /// 플레이어의 지금 모습 (장비창 가운데) — 앞모습 하나. 그리는 쪽(에디터)이 채운다.
    pub(crate) player: Option<LookView>,
    /// 제작 창에서 고른 레시피 — 제작 창이 떠 있을 때만.
    pub(crate) recipe: Option<RecipeValues>,
    /// 새 게임의 진영·종족 고르기 글.
    pub(crate) creation: CreationValues,
}

/// 캐릭터 미리보기 (C3) — 방향마다 칸 UV 와 앞뒤 순 층, 그리고 `{look_*}` 문구.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct LookView {
    /// 칸 크기 (그림 픽셀).
    pub(crate) cell: (u32, u32),
    /// 남·동·북·서 — `(칸 UV, [(텍스처, 색)])`.
    pub(crate) views: Vec<(UvRect, crate::sprites::Layers)>,
    pub(crate) texts: Vec<(String, String)>,
    /// 고른 템플릿에 없는 분류 — [`Show::LookRow`] 줄을 숨긴다.
    pub(crate) absent: Vec<String>,
    /// 3D 미리보기 — 같은 관절 묶음으로 겹쳐 그릴 메쉬 `(메쉬, 물감 색)`. 비면 시트(`views`)로 그린다.
    pub(crate) meshes: Vec<(nexus_render::MeshId, [f32; 4])>,
    /// 그 자세의 관절 행렬 — 그리기 전에 프레임 관절 묶음에 붙이고 `joints` 에 자리를 적는다.
    pub(crate) pose: Vec<nexus_core::Mat4>,
    pub(crate) joints: Option<u32>,
    /// 모델 키 (m) — 칸에 맞출 배율.
    pub(crate) height: f32,
    /// 그릴 방향들 (라디안, 0 = 정면).
    pub(crate) headings: Vec<f32>,
}

/// NPC 창 값 (R4b).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NpcValues {
    pub(crate) name: String,
    pub(crate) profile: String,
    pub(crate) page: String,
    pub(crate) rows: Vec<ListRow>,
}

fn preview_cell(name: &str, color: [f32; 4], count: u32) -> ItemCell {
    ItemCell {
        name: name.to_owned(),
        color,
        icon: None,
        count,
    }
}

fn preview_row(text: &str, right: &str) -> ListRow {
    ListRow::new(text.to_owned(), right.to_owned(), true)
}

/// 목록 위젯 한 줄 (R4b).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ListRow {
    pub(crate) text: String,
    pub(crate) right: String,
    pub(crate) enabled: bool,
    /// 줄 왼쪽에 그릴 아이템 아이콘 (제작 레시피·재료). 있으면 글자가 그만큼 오른쪽으로 간다.
    pub(crate) icon: Option<ItemCell>,
    /// 고른 줄 — 밝은 바탕 (진영·종족·레시피).
    pub(crate) selected: bool,
}

impl ListRow {
    pub(crate) fn new(text: String, right: String, enabled: bool) -> Self {
        Self {
            text,
            right,
            enabled,
            icon: None,
            selected: false,
        }
    }
}

/// 아이템 칸 하나에 그릴 것 — 가방 칸·장비 칸·제작 아이콘.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ItemCell {
    pub(crate) name: String,
    /// 아이콘이 없을 때 칠할 색 (sRGB).
    pub(crate) color: [f32; 4],
    pub(crate) icon: Option<crate::game_data::IconFile>,
    /// 겹친 개수 — 1 이면 숫자를 적지 않는다.
    pub(crate) count: u32,
}

/// 인벤토리 칸 창 값 — 보고 있는 가방의 **모든 칸**(빈 칸은 `None`)과 스크롤 줄.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct BagValues {
    pub(crate) tab: BagTab,
    pub(crate) scroll: u32,
    pub(crate) cells: Vec<Option<ItemCell>>,
    /// 고른 칸 (스킬·특성·장착 칸) — 밝게 그린다.
    pub(crate) selected: Option<usize>,
}

/// 스킬창·특성창에서 고른 것의 이름과 설명.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct PickedTexts {
    pub(crate) skill_name: String,
    pub(crate) skill_info: String,
    pub(crate) trait_name: String,
    pub(crate) trait_info: String,
}

/// 장비 칸 하나 — 칸 이름과 입은 것.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct EquipValue {
    pub(crate) pos: nexus_sim::EquipPos,
    pub(crate) label: String,
    pub(crate) item: Option<ItemCell>,
}

/// 제작 창의 고른 레시피.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RecipeValues {
    pub(crate) output: ItemCell,
    /// `{recipe_name}` — "빨간 포션 ×1".
    pub(crate) name: String,
    /// `{recipe_info}` — 만들 수 있나·못 만드는 까닭.
    pub(crate) info: String,
}

/// 새 게임의 진영·종족 고르기 값 (`{faction_name}`·`{race_name}`·`{race_description}`).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct CreationValues {
    pub(crate) faction: String,
    pub(crate) race: String,
    pub(crate) description: String,
}

impl Values {
    /// 플레이 중인 값. 플레이어가 없으면(시체 정리 등) `None`.
    pub(crate) fn from_play(play: &PlaySession, show_items: bool) -> Option<Self> {
        let u = play.world().unit(play.player())?;
        let p = u.progress();
        Some(Self {
            player_name: play.player_name(),
            zone_name: String::new(),
            target: play.target_values(),
            minimap: play.minimap_dots(),
            hp: u.hp(),
            max_hp: u.max_hp(),
            mp: u.mp(),
            max_mp: u.max_mp(),
            level: p.level(),
            exp: p.exp(),
            exp_to_next: p.exp_to_next(),
            items: play.hud_slots(),
            skills: play.skill_slots(),
            buffs: play.buff_slots(),
            show_items,
            loading: (0, 0),
            down: !u.is_alive(),
            revive_in: play.revive_in(),
            class: play.class_name(),
            gold: play.gold(),
            attack: u.attack(),
            defense: u.defense(),
            clock: play.clock_text(),
            lists: play.list_values(),
            look: None,
            bag: play.bag_values(),
            skill_grid: play.skill_grid(),
            trait_grid: play.trait_grid(),
            hotbar_grid: play.hotbar_grid(),
            picked: play.picked_texts(),
            equipped: play.equip_values(),
            player: None,
            recipe: play.recipe_values(),
            creation: CreationValues::default(),
            npc: play
                .npc_screen()
                .map(|s| NpcValues {
                    name: s.name,
                    profile: s.profile,
                    page: s.page,
                    rows: s
                        .rows
                        .into_iter()
                        .map(|r| ListRow::new(r.text, r.right, r.enabled))
                        .collect(),
                })
                .or_else(|| {
                    // 손 제작 창 — 말 건 NPC 가 없으니 제작 창 머리에 "손 제작"
                    play.hand_crafting().then(|| NpcValues {
                        name: String::from("손 제작"),
                        profile: String::new(),
                        page: String::from("제작"),
                        rows: Vec::new(),
                    })
                }),
        })
    }

    /// 칸 격자가 보는 칸들.
    pub(crate) fn grid(&self, source: GridSource) -> &BagValues {
        match source {
            GridSource::Bag => &self.bag,
            GridSource::Skills => &self.skill_grid,
            GridSource::Traits => &self.trait_grid,
            GridSource::Hotbar => &self.hotbar_grid,
        }
    }

    /// 편집기 미리보기 값 — 실제 플레이와 비슷한 자릿수로 (칸 크기를 눈으로 보려고).
    pub(crate) fn preview() -> Self {
        Self {
            player_name: String::from("모험가"),
            zone_name: String::from("시작 마을"),
            target: Some(TargetValues {
                name: String::from("숲 슬라임"),
                level: 3,
                hp: 70,
                max_hp: 120,
            }),
            minimap: vec![
                MapDot {
                    x: 0.0,
                    y: 0.0,
                    kind: DotKind::Player,
                },
                MapDot {
                    x: 8.0,
                    y: 5.0,
                    kind: DotKind::Enemy,
                },
                MapDot {
                    x: -10.0,
                    y: -4.0,
                    kind: DotKind::Friend,
                },
                MapDot {
                    x: 3.0,
                    y: -9.0,
                    kind: DotKind::Item,
                },
            ],
            hp: 161,
            max_hp: 200,
            mp: 42,
            max_mp: 80,
            level: 2,
            exp: 20,
            exp_to_next: 400,
            items: vec![
                ([0.85, 0.25, 0.25, 1.0], 3),
                ([0.85, 0.80, 0.35, 1.0], 1),
                ([0.45, 0.65, 0.95, 1.0], 12),
            ],
            buffs: vec![BuffSlot {
                color: [0.4, 0.75, 0.3, 1.0],
                seconds: 12,
            }],
            skills: vec![
                SkillSlot {
                    key: 1,
                    cooldown: 0.0,
                    usable: true,
                },
                SkillSlot {
                    key: 2,
                    cooldown: 0.6,
                    usable: true,
                },
                SkillSlot {
                    key: 3,
                    cooldown: 0.0,
                    usable: false,
                },
            ],
            show_items: true,
            loading: (60, 100),
            down: false,
            revive_in: Some(2.4),
            class: String::from("전사"),
            gold: 1250,
            attack: 24,
            defense: 7,
            clock: String::from("21:30 밤"),
            look: None,
            skill_grid: BagValues {
                selected: Some(1),
                cells: vec![
                    Some(preview_cell("강베기", [0.92, 0.62, 0.30, 1.0], 0)),
                    Some(preview_cell("바람 칼날", [0.40, 0.70, 0.95, 1.0], 0)),
                    Some(preview_cell("대지 균열", [0.70, 0.50, 0.95, 1.0], 0)),
                    Some(preview_cell("수호의 외침", [0.45, 0.85, 0.50, 1.0], 0)),
                ],
                ..BagValues::default()
            },
            trait_grid: BagValues {
                selected: Some(0),
                cells: vec![
                    Some(preview_cell("사냥꾼 Lv2", [0.95, 0.78, 0.35, 1.0], 2)),
                    Some(preview_cell("광부 Lv0", [0.42, 0.42, 0.48, 1.0], 0)),
                ],
                ..BagValues::default()
            },
            hotbar_grid: BagValues {
                selected: Some(1),
                cells: (0..9)
                    .map(|i| (i < 2).then(|| preview_cell("강베기", [0.92, 0.62, 0.30, 1.0], 0)))
                    .collect(),
                ..BagValues::default()
            },
            picked: PickedTexts {
                skill_name: String::from("바람 칼날"),
                skill_info: String::from(
                    "직선 투사체 · 재사용 3.0초 · MP 12 · 사거리 7.0m\n앞으로 곧게 날아가 처음 닿는 적을 벤다.",
                ),
                trait_name: String::from("사냥꾼"),
                trait_info: String::from(
                    "Lv 2/10 · 다음까지 3/5\n레벨마다: 공격 +1\n지금: 공격 +2",
                ),
            },
            bag: BagValues {
                tab: BagTab::Consumable,
                scroll: 0,
                selected: None,
                cells: (0..nexus_sim::BAG_SLOTS)
                    .map(|i| match i {
                        0 => Some(preview_cell("빨간 포션", [0.95, 0.30, 0.30, 1.0], 3)),
                        1 => Some(preview_cell("파란 포션", [0.35, 0.50, 0.95, 1.0], 12)),
                        4 => Some(preview_cell("젤리", [0.55, 0.85, 0.95, 1.0], 7)),
                        _ => None,
                    })
                    .collect(),
            },
            equipped: SlotName::FIXED
                .iter()
                .map(|s| EquipValue {
                    pos: s.pos(0),
                    label: s.label(),
                    item: (*s == SlotName::Weapon)
                        .then(|| preview_cell("숏소드", [0.95, 0.85, 0.40, 1.0], 1)),
                })
                .collect(),
            player: None,
            recipe: Some(RecipeValues {
                output: preview_cell("빨간 포션", [0.95, 0.30, 0.30, 1.0], 1),
                name: String::from("빨간 포션 ×1"),
                info: String::from("지금 만들 수 있다."),
            }),
            creation: CreationValues {
                faction: String::from("진영 1"),
                race: String::from("정령"),
                description: String::from("머리 대신 사물을 얹고 사는 이들."),
            },
            lists: ListValues {
                scroll: Vec::new(),
                tracker: vec![preview_row("퀘스트 이름", ""), preview_row("· 목표", "1/3")],
                log: vec![
                    preview_row("슬라임에게 18 피해", ""),
                    preview_row("젤리 ×1 획득", ""),
                    preview_row("경험치 +12", ""),
                ],
                equipment: vec![preview_row("무기", "숏소드"), preview_row("머리", "—")],
                bag: vec![
                    preview_row("빨간 포션", "×3"),
                    preview_row("숏소드", "입기"),
                ],
                skills: vec![
                    preview_row("강베기 Lv1", "1번"),
                    preview_row("치유 Lv1", "—"),
                ],
                quests: vec![preview_row("퀘스트 이름", "포기")],
                factions: vec![
                    ListRow {
                        selected: true,
                        ..preview_row("진영 1", "")
                    },
                    preview_row("진영 2", ""),
                ],
                races: vec![
                    preview_row("인간", ""),
                    ListRow {
                        selected: true,
                        ..preview_row("정령", "")
                    },
                ],
                recipes: vec![
                    ListRow {
                        icon: Some(preview_cell("빨간 포션", [0.95, 0.30, 0.30, 1.0], 1)),
                        selected: true,
                        ..preview_row("빨간 포션 ×1", "제작 가능")
                    },
                    ListRow {
                        icon: Some(preview_cell("숏소드", [0.95, 0.85, 0.40, 1.0], 1)),
                        enabled: true,
                        ..preview_row("숏소드 ×1", "재료 부족")
                    },
                ],
                materials: vec![
                    ListRow {
                        icon: Some(preview_cell("젤리", [0.55, 0.85, 0.95, 1.0], 1)),
                        ..preview_row("젤리", "7 / 5")
                    },
                    preview_row("수수료", "10 골드"),
                ],
            },
            npc: Some(NpcValues {
                name: String::from("상인"),
                profile: String::from(
                    "마을 잡화점 주인. 물약과 마도서를 팔고, 먼 곳으로 가는 길도 안다.",
                ),
                page: String::from("사기"),
                rows: [
                    ("빨간 포션", "20 골드", true),
                    ("파란 포션", "25 골드", true),
                    ("화염구 마도서", "300 골드", false),
                ]
                .into_iter()
                .map(|(t, r, e)| ListRow::new(t.to_owned(), r.to_owned(), e))
                .collect(),
            }),
        }
    }

    /// 플레이 중이면 그 값, 아니면 미리보기 값 — 편집기·플레이가 같은 경로를 쓰게.
    pub(crate) fn of(play: Option<&PlaySession>, show_items: bool) -> Self {
        play.and_then(|p| Self::from_play(p, show_items))
            .unwrap_or_else(|| Self {
                show_items,
                ..Self::preview()
            })
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 읽은 결과
// ─────────────────────────────────────────────────────────────────────────────

/// 테마(폰트·창 그림)와 화면들. 그림을 못 읽으면 비어 있고 아무것도 그리지 않는다
/// (그림이 없다고 플레이를 막지는 않는다 — 시트와 같은 규칙).
#[derive(Debug)]
pub(crate) struct Screens {
    font: Option<BitmapFont>,
    texture: TextureId,
    /// 시스템 폰트로 구운 글자 아틀라스 (P7-E). 없으면 비트맵 폰트로 그린다.
    text: Option<TextFont>,
    panel: Option<PanelUv>,
    theme: Option<ThemeFile>,
    /// 화면 번호 → 화면. `BTreeMap` 이라 목록 순서가 OS·실행마다 같다.
    screens: BTreeMap<String, ScreenFile>,
    /// 그림 위젯이 쓰는 그림 — 경로 → 올린 텍스처와 크기, 또는 읽지 못한 이유.
    images: BTreeMap<String, LoadedImage>,
    /// 화면 파일에 없지만 그려야 하는 글자 — NPC 이름·인사말·목록처럼 값에서 오는 글 (R4b).
    /// [`Self::note_text`] 로 모으고, 새 글자가 생기면 아틀라스를 다시 굽는다.
    extra_chars: BTreeSet<char>,
    /// 값에 나온 아이템 아이콘 그림 — 그림 위젯의 그림과 함께 [`Self::ensure_images`] 가 올린다.
    icon_paths: BTreeSet<String>,
}

impl Default for Screens {
    fn default() -> Self {
        Self {
            font: None,
            texture: TextureId::WHITE,
            text: None,
            panel: None,
            theme: None,
            screens: BTreeMap::new(),
            images: BTreeMap::new(),
            extra_chars: BTreeSet::new(),
            icon_paths: BTreeSet::new(),
        }
    }
}

/// 그림 위젯의 그림 — 올린 텍스처와 픽셀 크기, 또는 읽지 못한 이유.
type LoadedImage = Result<(TextureId, (u32, u32)), String>;

/// 시스템 폰트로 구운 글자 아틀라스와 그 텍스처.
///
/// `bytes` 를 들고 있는 이유: 편집 중 새 글자가 생기면 **다시 구워야** 한다.
#[derive(Debug)]
struct TextFont {
    bytes: Vec<u8>,
    path: String,
    /// 구운 픽셀 크기 (= `size` × `scale`).
    px: u32,
    sheet: GlyphSheet,
    texture: TextureId,
}

#[derive(Clone, Copy, Debug)]
struct PanelUv {
    /// 창 그림의 픽셀 사각형.
    rect: (f32, f32, f32, f32),
    border: f32,
    image: (f32, f32),
}

/// 스킨 상태 (UI 4단계).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SkinState {
    Normal,
    Hover,
    Press,
    Selected,
}

/// 위젯 종류가 스킨을 쓰는 역할 — 없으면 스킨을 쓰지 않는 위젯.
pub(crate) fn skin_role(kind: &WidgetKind) -> Option<crate::ui_skin::SkinRole> {
    use crate::ui_skin::SkinRole;
    match kind {
        WidgetKind::Button { .. } => Some(SkinRole::Button),
        WidgetKind::Bar { .. } => Some(SkinRole::Bar),
        WidgetKind::Panel { frame: true } => Some(SkinRole::Panel),
        WidgetKind::List { .. } => Some(SkinRole::Row),
        WidgetKind::Skills
        | WidgetKind::ItemGrid { .. }
        | WidgetKind::EquipSlot { .. }
        | WidgetKind::RecipeIcon
        | WidgetKind::PickedIcon { .. } => Some(SkinRole::Cell),
        _ => None,
    }
}

/// 화면 사각형 — 왼쪽 위 기준 (UI 좌표 규약).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rect {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) w: f32,
    pub(crate) h: f32,
}

impl Rect {
    pub(crate) fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    fn center(self) -> Vec2 {
        Vec2::new(self.x + self.w * 0.5, self.y + self.h * 0.5)
    }

    fn size(self) -> Vec2 {
        Vec2::new(self.w, self.h)
    }

    /// 사방으로 `d` 만큼 넓힌 사각형 (테두리용).
    pub(crate) fn grow(self, d: f32) -> Self {
        Self::new(self.x - d, self.y - d, self.w + d * 2.0, self.h + d * 2.0)
    }

    /// 왼쪽에서 `t` 비율만큼 (막대 채움용).
    fn fraction(self, t: f32) -> Self {
        Self::new(self.x, self.y, self.w * t, self.h)
    }

    /// 점이 안에 있는가 — 편집기의 피킹, 버튼의 히트 테스트.
    pub(crate) fn contains(self, p: Vec2) -> bool {
        p.x >= self.x && p.x <= self.x + self.w && p.y >= self.y && p.y <= self.y + self.h
    }
}

/// 가방 칸 격자의 자리 ([`Screens::grid`]).
#[derive(Debug)]
struct Grid {
    /// 보이는 칸 — `(가방 칸 번호, 사각형)`.
    cells: Vec<(usize, Rect)>,
    /// 스크롤 막대 전체 · 위 화살표 · 아래 화살표 · 손잡이.
    bar: Rect,
    up: Rect,
    down: Rect,
    thumb: Rect,
    /// 한 번에 보이는 줄 수 — 막대를 누르면 이만큼 넘긴다.
    visible: usize,
    /// 지금 내린 줄과 끝까지 내린 줄.
    scroll: usize,
    max_scroll: usize,
}

/// 그릴 때의 상태 — 버튼 호버·누름과 편집 표시.
///
/// 인자를 묶어 두는 구조체다 (그리기 함수의 인자가 늘어나 clippy 가 잡았다).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct DrawState<'a> {
    /// 마우스가 올라간 버튼.
    pub(crate) hover: Option<&'a str>,
    /// 누르고 있는 버튼.
    pub(crate) pressed: Option<&'a str>,
    /// 편집기가 고른 위젯 — 테두리를 그려 준다.
    pub(crate) selected: Option<&'a str>,
    /// 편집 중 — 투명 컨테이너에도 옅은 테두리를 그린다 (안 보이면 잡을 수 없다).
    pub(crate) editing: bool,
    /// 화면마다 열린 뒤 지난 시간 (초) — 전환 효과 (UI 7단계). 없는 화면은 다 열린 것.
    pub(crate) ages: &'a [(String, f32)],
}

/// 자리를 계산한 위젯 하나 — 그리기·피킹·편집기 테두리가 **같은 결과**를 쓴다.
#[derive(Clone, Debug)]
pub(crate) struct Laid<'a> {
    pub(crate) widget: &'a Widget,
    pub(crate) rect: Rect,
}

impl Screens {
    /// 테마와 화면들을 읽고 그림을 GPU 에 올린다. 못 읽은 것은 경고로 돌려준다
    /// (화면이 없다고 플레이를 막지 않는다).
    pub(crate) fn load(renderer: &mut dyn Renderer) -> (Self, Vec<String>) {
        let mut warnings = Vec::new();
        let mut me = match std::fs::read_to_string(THEME_PATH) {
            Ok(text) => match Self::build_theme(&text, renderer) {
                Ok(me) => me,
                Err(e) => {
                    warnings.push(format!("{THEME_PATH}: {e}"));
                    Self::default()
                }
            },
            // 테마가 없는 프로젝트 — 화면 없이 돈다 (에디터 패널은 그대로).
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(e) => {
                warnings.push(format!("{THEME_PATH}: {e}"));
                Self::default()
            }
        };
        me.screens = load_screens(&mut warnings);
        // 글자 폰트는 화면을 읽은 뒤에 굽는다 — 문구에 쓰인 글자를 알아야 하기 때문이다.
        if let Some(e) = me.load_text_font(renderer) {
            warnings.push(format!("UI 글자 폰트: {e}"));
        }
        (me, warnings)
    }

    /// 테마를 읽고 형식을 확인한다 — 그림은 아직 읽지 않는다.
    pub(crate) fn read_theme(text: &str) -> Result<ThemeFile, String> {
        let file: ThemeFile = ron::from_str(text).map_err(|e| format!("읽을 수 없음 — {e}"))?;
        if file.version != FORMAT_VERSION {
            return Err(format!(
                "형식 {} 은(는) 읽을 수 없음 (이 에디터는 {FORMAT_VERSION})",
                file.version
            ));
        }
        if file.scale == 0 {
            return Err(String::from("scale 은 1 이상의 정수여야 함"));
        }
        Ok(file)
    }

    /// 화면 하나를 읽고 검사한다.
    pub(crate) fn read_screen(text: &str) -> Result<ScreenFile, String> {
        let file: ScreenFile = ron::from_str(text).map_err(|e| format!("읽을 수 없음 — {e}"))?;
        if file.version != FORMAT_VERSION {
            return Err(format!(
                "형식 {} 은(는) 읽을 수 없음 (이 에디터는 {FORMAT_VERSION})",
                file.version
            ));
        }
        if file.name.trim().is_empty() {
            return Err(String::from("화면 이름이 비어 있음"));
        }
        if let Some(hook) = &file.on_open {
            hook.check("on_open")?;
        }
        let mut seen: Vec<&str> = Vec::new();
        check_widgets(&file.widgets, 0, &mut seen)?;
        Ok(file)
    }

    /// 그림 크기를 알아야 할 수 있는 검사 — 글자 칸과 창이 그림 안에 들어가는지.
    /// 렌더러가 필요 없어 테스트가 그대로 부른다.
    fn build_font(file: &ThemeFile, size: (u32, u32)) -> Result<(BitmapFont, PanelUv), String> {
        let mut font = BitmapFont::new(size, file.font.advance, file.font.line_height)
            .map_err(|e| e.to_string())?;
        for run in &file.font.runs {
            font.add_run(&run.chars, run.x, run.y, run.size)
                .map_err(|e| format!("'{}': {e}", run.chars))?;
        }
        let p = file.panel;
        if p.x + p.width > size.0 || p.y + p.height > size.1 {
            return Err(String::from("panel 이 그림 밖으로 나감"));
        }
        if p.border == 0 || p.border * 2 >= p.width.min(p.height) {
            return Err(String::from("panel.border 가 창 절반을 넘음"));
        }
        Ok((
            font,
            PanelUv {
                rect: (p.x as f32, p.y as f32, p.width as f32, p.height as f32),
                border: p.border as f32,
                image: (size.0 as f32, size.1 as f32),
            },
        ))
    }

    fn build_theme(text: &str, renderer: &mut dyn Renderer) -> Result<Self, String> {
        let theme = Self::read_theme(text)?;
        let bytes = std::fs::read(Path::new(&theme.font.image))
            .map_err(|e| format!("{}: {e}", theme.font.image))?;
        let image = Image::decode_png(&bytes).map_err(|e| format!("{}: {e}", theme.font.image))?;
        let (font, panel) = Self::build_font(&theme, (image.width(), image.height()))?;
        let texture = renderer
            .load_texture(&image.desc("ui-font"))
            .map_err(|e| format!("{}: {e}", theme.font.image))?;
        Ok(Self {
            font: Some(font),
            texture,
            text: None,
            panel: Some(panel),
            theme: Some(theme),
            screens: BTreeMap::new(),
            images: BTreeMap::new(),
            extra_chars: BTreeSet::new(),
            icon_paths: BTreeSet::new(),
        })
    }

    /// 그림을 읽었는가 — 아니면 아무것도 그리지 않는다.
    pub(crate) fn ready(&self) -> bool {
        self.panel.is_some() && (self.font.is_some() || self.text.is_some())
    }

    /// 화면 문구에 쓰이는 글자 전부 — 글자 아틀라스를 구울 목록이다.
    ///
    /// 숫자는 실행 중에 값으로 채워지므로 늘 넣고, `{`·`}` 와 값 이름은 그려지지 않지만
    /// 걸러 내지 않는다 (글리프 몇 개 차이라 걸러 내는 코드가 더 비싸다).
    fn wanted_chars(&self) -> BTreeSet<char> {
        let mut out: BTreeSet<char> = "0123456789 .,:%+-/".chars().collect();
        out.extend(self.extra_chars.iter().copied());
        for screen in self.screens.values() {
            let mut stack: Vec<&Widget> = screen.widgets.iter().collect();
            while let Some(w) = stack.pop() {
                stack.extend(w.children.iter());
                match &w.kind {
                    WidgetKind::Text { format } | WidgetKind::Paragraph { format } => {
                        out.extend(format.chars());
                    }
                    WidgetKind::Button { label, .. } => out.extend(label.chars()),
                    _ => {}
                }
            }
        }
        out
    }

    /// 테마가 시스템 폰트를 쓰라고 하면 폰트를 찾아 글자를 구워 올린다.
    /// 실패하면 이유를 돌려주고 **비트맵 폰트로 계속 간다** (한글만 안 보인다).
    fn load_text_font(&mut self, renderer: &mut dyn Renderer) -> Option<String> {
        let cfg = self.theme.as_ref()?.text_font.clone()?;
        if cfg.size == 0 {
            return Some(String::from("text_font.size 는 1 이상이어야 합니다"));
        }
        let (path, bytes) = find_font(&cfg.candidates)?;
        let px = cfg.size * self.theme.as_ref().map_or(1, |t| t.scale.max(1));
        let sheet = match GlyphSheet::rasterize(&bytes, px, self.wanted_chars()) {
            Ok(sheet) => sheet,
            Err(e) => return Some(format!("{path}: {e}")),
        };
        match renderer.load_texture(&sheet.image().desc("ui-text")) {
            Ok(texture) => {
                println!("UI 글자 폰트 — {path} ({px}px, 글리프 {}개)", sheet.len());
                self.text = Some(TextFont {
                    bytes,
                    path,
                    px,
                    sheet,
                    texture,
                });
                None
            }
            Err(e) => Some(format!("{path}: {e}")),
        }
    }

    /// 화면 문구에 **새 글자**가 생겼으면 아틀라스를 다시 구워 올린다 (편집 중 타이핑).
    ///
    /// 새 아틀라스를 올린 뒤 **옛 것은 푼다**. 실패하면 이유를 돌려주고 옛 아틀라스를 계속 쓴다.
    /// 값에서 오는 글의 글자를 모아 둔다 (R4b) — 다음 [`Self::ensure_text_glyphs`] 가 함께 굽는다.
    pub(crate) fn note_text(&mut self, text: &str) {
        self.extra_chars.extend(text.chars());
    }

    /// 화면 값에 든 글(직업 이름·NPC 창)을 [`Self::note_text`] 로 모은다.
    pub(crate) fn note_values(&mut self, values: &Values) {
        let mut texts: Vec<&str> = vec![
            values.class.as_str(),
            values.clock.as_str(),
            values.player_name.as_str(),
            values.zone_name.as_str(),
            // 목록 줄을 자를 때 붙이는 글자
            "…",
            values.target.as_ref().map_or("", |t| t.name.as_str()),
            // 스킬창·특성창의 고른 것
            values.picked.skill_name.as_str(),
            values.picked.skill_info.as_str(),
            values.picked.trait_name.as_str(),
            values.picked.trait_info.as_str(),
        ];
        if let Some(npc) = &values.npc {
            texts.extend([npc.name.as_str(), npc.profile.as_str(), npc.page.as_str()]);
            for row in &npc.rows {
                texts.extend([row.text.as_str(), row.right.as_str()]);
            }
        }
        for rows in [
            &values.lists.tracker,
            &values.lists.equipment,
            &values.lists.bag,
            &values.lists.skills,
            &values.lists.quests,
            &values.lists.factions,
            &values.lists.races,
            &values.lists.recipes,
            &values.lists.materials,
            &values.lists.log,
        ] {
            for row in rows {
                texts.extend([row.text.as_str(), row.right.as_str()]);
            }
        }
        // 인벤토리·장비·제작 — 칸 이름(풍선)·빈 장비 칸 이름·레시피 글, 그리고 아이콘 그림.
        let mut icons: Vec<&crate::game_data::IconFile> = Vec::new();
        let cells = values
            .bag
            .cells
            .iter()
            .flatten()
            .chain(values.equipped.iter().filter_map(|e| e.item.as_ref()))
            .chain(values.recipe.iter().map(|r| &r.output))
            .chain(
                [&values.skill_grid, &values.trait_grid, &values.hotbar_grid]
                    .into_iter()
                    .flat_map(|g| g.cells.iter().flatten()),
            )
            .chain(
                [&values.lists.recipes, &values.lists.materials]
                    .into_iter()
                    .flatten()
                    .filter_map(|r| r.icon.as_ref()),
            );
        for cell in cells {
            texts.push(cell.name.as_str());
            icons.extend(cell.icon.as_ref());
        }
        texts.extend(values.equipped.iter().map(|e| e.label.as_str()));
        texts.push(values.bag.tab.label());
        if let Some(r) = &values.recipe {
            texts.extend([r.name.as_str(), r.info.as_str()]);
        }
        let c = &values.creation;
        texts.extend([c.faction.as_str(), c.race.as_str(), c.description.as_str()]);
        for icon in icons {
            if !self.icon_paths.contains(&icon.image) {
                self.icon_paths.insert(icon.image.clone());
            }
        }
        // 캐릭터 만들기 (C3) — 템플릿·파츠·색 이름.
        if let Some(look) = &values.look {
            texts.extend(look.texts.iter().map(|(_, t)| t.as_str()));
        }
        for t in texts {
            if !t.chars().all(|c| self.extra_chars.contains(&c)) {
                self.note_text(t);
            }
        }
    }

    pub(crate) fn ensure_text_glyphs(&mut self, renderer: &mut dyn Renderer) -> Option<String> {
        let wanted = self.wanted_chars();
        let text = self.text.as_ref()?;
        if text.sheet.covers(wanted.iter().copied()) {
            return None;
        }
        let sheet = match GlyphSheet::rasterize(&text.bytes, text.px, wanted) {
            Ok(sheet) => sheet,
            Err(e) => return Some(format!("{}: {e}", text.path)),
        };
        match renderer.load_texture(&sheet.image().desc("ui-text")) {
            Ok(texture) => {
                let text = self.text.as_mut().expect("위에서 확인했다");
                text.sheet = sheet;
                let old = std::mem::replace(&mut text.texture, texture);
                // 프레임 바깥이라 실패하지 않는다 — 실패해도 옛 것이 남을 뿐이다.
                let _ = renderer.unload_texture(old);
                None
            }
            Err(e) => Some(format!("{}: {e}", text.path)),
        }
    }

    /// 그림 위젯의 그림을 잊는다 — 다음 프레임에 `ensure_images` 가 디스크에서 다시 올린다.
    /// 풀어야 할 옛 텍스처를 돌려준다.
    pub(crate) fn forget_images(&mut self) -> Vec<TextureId> {
        std::mem::take(&mut self.images)
            .into_values()
            .filter_map(|i| i.ok().map(|(t, _)| t))
            .collect()
    }

    /// 테마의 위젯 색·칸 크기 (UI 1단계) — 테마가 없으면 기본값.
    pub(crate) fn style(&self) -> Style {
        self.theme.as_ref().map(|t| t.style).unwrap_or_default()
    }

    /// 테마 스타일을 바꾼다 (편집기 — 저장은 따로).
    pub(crate) fn set_style(&mut self, style: Style) {
        if let Some(theme) = self.theme.as_mut() {
            theme.style = style;
        }
    }

    /// 테마의 스킨 표와 기본 스킨 (UI 4단계).
    pub(crate) fn skin_set(&self) -> crate::ui_skin::SkinSet {
        self.theme
            .as_ref()
            .map(|t| crate::ui_skin::SkinSet {
                skins: t.skins.clone(),
                defaults: t.default_skins.clone(),
            })
            .unwrap_or_default()
    }

    /// 스킨을 바꾼다 (편집기 — 저장은 따로).
    pub(crate) fn set_skins(&mut self, set: &crate::ui_skin::SkinSet) {
        if let Some(theme) = self.theme.as_mut()
            && (theme.skins != set.skins || theme.default_skins != set.defaults)
        {
            theme.skins = set.skins.clone();
            theme.default_skins = set.defaults.clone();
        }
    }

    /// 이 위젯이 쓰는 스킨 — 위젯이 고른 것, 아니면 그 역할의 기본 스킨.
    fn skin_for(&self, w: &Widget) -> Option<&crate::ui_skin::Skin> {
        let theme = self.theme.as_ref()?;
        let name = match &w.skin {
            Some(name) if name.is_empty() => return None,
            Some(name) => name.as_str(),
            None => theme.default_skins.get(skin_role(&w.kind)?)?,
        };
        theme.skins.get(name)
    }

    pub(crate) fn theme(&self) -> Option<&ThemeFile> {
        self.theme.as_ref()
    }

    pub(crate) fn scale(&self) -> f32 {
        self.theme.as_ref().map_or(1.0, |t| t.scale.max(1) as f32)
    }

    /// 편집기가 고친 배율을 받아들인다 (폰트·창 그림은 다시 올릴 수 없어 바꾸지 않는다).
    pub(crate) fn set_scale(&mut self, scale: u32) {
        if let Some(theme) = self.theme.as_mut() {
            theme.scale = scale.max(1);
        }
    }

    pub(crate) fn screen(&self, id: &str) -> Option<&ScreenFile> {
        self.screens.get(id)
    }

    /// 화면 번호 목록 (사전 순).
    pub(crate) fn ids(&self) -> Vec<String> {
        self.screens.keys().cloned().collect()
    }

    /// `ui/` 의 화면 파일을 다시 읽는다 — 이름 바꾸기·삭제 뒤 (P9). 그림은 다시 올리지 않는다.
    pub(crate) fn reload_files(&mut self) -> Vec<String> {
        let mut warnings = Vec::new();
        self.screens = load_screens(&mut warnings);
        warnings
    }

    /// 편집기가 고친 화면을 받아들인다 (화면에 바로 보이게).
    pub(crate) fn set_screen(&mut self, id: &str, screen: ScreenFile) {
        self.screens.insert(id.to_owned(), screen);
    }

    /// 화면의 위젯 자리를 전부 계산한다 — **그리는 순서**(앞이 아래)로 늘어놓는다.
    /// 숨은 위젯과 그 자식은 빠진다.
    pub(crate) fn layout<'a>(
        &'a self,
        screen: &'a ScreenFile,
        values: &Values,
        viewport: (f32, f32),
    ) -> Vec<Laid<'a>> {
        let mut out = Vec::new();
        let root = Rect::new(0.0, 0.0, viewport.0, viewport.1);
        self.lay_children(&screen.widgets, root, None, values, 0, &mut out);
        out
    }

    fn lay_children<'a>(
        &'a self,
        widgets: &'a [Widget],
        parent: Rect,
        stack: Option<Stack>,
        values: &Values,
        depth: usize,
        out: &mut Vec<Laid<'a>>,
    ) {
        if depth > MAX_DEPTH {
            return;
        }
        let s = self.scale();
        // 자동 정렬이면 다음 자식이 놓일 자리 (늘어놓는 축 방향)
        let mut cursor = stack.map_or(0.0, |st| st.pad as f32 * s);
        for w in widgets {
            if !w.show.visible(values, &w.id) || out.len() >= MAX_DRAWN {
                continue;
            }
            let mut rect = self.rect_in(w, parent, values);
            if let Some(st) = stack {
                let pad = st.pad as f32 * s;
                let (dx, dy) = (w.pos.0 as f32 * s, w.pos.1 as f32 * s);
                let cross = |room: f32, size: f32| match st.align {
                    StackAlign::Start => pad,
                    StackAlign::Center => (room - size) * 0.5,
                    StackAlign::End => room - size - pad,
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
            out.push(Laid { widget: w, rect });
            // 부품 — 그 화면의 위젯들을 이 사각형 안에 (부품 안의 부품도 깊이 한도까지)
            if let WidgetKind::Part { screen } = &w.kind
                && let Some(part) = self.screens.get(screen)
            {
                self.lay_children(&part.widgets, rect, w.stack, values, depth + 1, out);
            }
            self.lay_children(&w.children, rect, w.stack, values, depth + 1, out);
        }
    }

    /// 위젯 하나의 사각형 — 부모 사각형 안에서.
    fn rect_in(&self, w: &Widget, parent: Rect, values: &Values) -> Rect {
        let s = self.scale();
        let size = match (w.size, &w.kind) {
            (Some(size), _) => (size.0.max(1) as f32 * s, size.1.max(1) as f32 * s),
            (None, WidgetKind::Panel { .. } | WidgetKind::Fill { .. }) => (parent.w, parent.h),
            (None, WidgetKind::Text { format }) => self.text_size(&fill(format, values)),
            (None, WidgetKind::Button { label, .. }) => {
                let (w, h) = self.text_size(label);
                (w + 16.0 * s, h + 8.0 * s)
            }
            (None, WidgetKind::Items { columns }) => self.items_size(*columns, values),
            (None, WidgetKind::Skills) => self.skills_size(values),
            (None, WidgetKind::Buffs) => self.buffs_size(values),
            (None, WidgetKind::Bar { .. }) => (110.0 * s, 9.0 * s),
            (None, WidgetKind::Image { path, region, .. }) => {
                let (w, h) = self.image_size(path, *region);
                (w as f32 * s, h as f32 * s)
            }
            (None, WidgetKind::Paragraph { format }) => {
                let width = DEFAULT_LIST_WIDTH * s;
                let lines = self.wrap(&fill(format, values), width).len().max(1);
                (width, lines as f32 * self.text_size("가").1)
            }
            (None, WidgetKind::List { row_height, .. }) => (
                DEFAULT_LIST_WIDTH * s,
                (*row_height).max(1) as f32 * s * DEFAULT_LIST_ROWS,
            ),
            (None, WidgetKind::CharacterPreview) => (240.0 * s, 80.0 * s),
            (None, WidgetKind::ItemGrid { columns, rows, .. }) => {
                let (c, r) = (*columns.max(&1) as f32, *rows.max(&1) as f32);
                (
                    (c * (self.style().grid_cell + self.style().grid_gap) + self.style().grid_bar)
                        * s,
                    (r * (self.style().grid_cell + self.style().grid_gap) - self.style().grid_gap)
                        * s,
                )
            }
            (None, WidgetKind::EquipSlot { .. }) => (22.0 * s, 22.0 * s),
            (None, WidgetKind::PlayerPreview) => (60.0 * s, 80.0 * s),
            (None, WidgetKind::RecipeIcon | WidgetKind::PickedIcon { .. }) => (40.0 * s, 40.0 * s),
            (None, WidgetKind::Minimap { .. }) => (64.0 * s, 64.0 * s),
            (None, WidgetKind::Part { .. }) => (100.0 * s, 40.0 * s),
        };
        let pos = (w.pos.0 as f32 * s, w.pos.1 as f32 * s);
        let at = if matches!(
            (w.size, &w.kind),
            (None, WidgetKind::Panel { .. } | WidgetKind::Fill { .. })
        ) {
            // 부모를 가득 채우는 패널은 앵커·오프셋을 무시한다 (컨테이너로 쓰는 경우).
            Vec2::new(parent.x, parent.y)
        } else {
            w.anchor.origin(parent, pos, size)
        };
        Rect::new(at.x, at.y, size.0, size.1)
    }

    /// 한 줄 글자의 크기 — **그리는 것과 같은 폰트**로 재야 자리가 맞는다.
    fn text_size(&self, text: &str) -> (f32, f32) {
        if let Some(t) = self.text.as_ref() {
            // 시스템 폰트는 scale 을 곱한 픽셀로 구워 두었으므로 1:1 이다.
            return (t.sheet.width(text) as f32, t.sheet.line_height() as f32);
        }
        let s = self.scale();
        self.font.as_ref().map_or((0.0, 0.0), |f| {
            (f.width(text) as f32 * s, f.line_height() as f32 * s)
        })
    }

    /// 인벤토리 칸 격자의 크기 — 칸 수와 내용에 따라 늘어난다.
    fn items_size(&self, columns: u32, values: &Values) -> (f32, f32) {
        let s = self.scale();
        let cols = columns.max(1) as usize;
        let rows = values.items.len().div_ceil(cols).max(1);
        let (cell, gap) = (18.0 * s, 3.0 * s);
        (
            cols as f32 * (cell + gap) - gap,
            rows as f32 * (cell + gap) - gap,
        )
    }

    /// 화면 `id` 안의 버튼 `widget` 이 하는 일 — 자동 검증 스크립트(`uiclick`)가 이름으로 누를 때.
    pub(crate) fn button_action(&self, id: &str, widget: &str) -> Option<Action> {
        fn find(widgets: &[Widget], name: &str) -> Option<Action> {
            widgets.iter().find_map(|w| match &w.kind {
                WidgetKind::Button { action, .. } if w.id == name => Some(action.clone()),
                _ => find(&w.children, name),
            })
        }
        find(&self.screens.get(id)?.widgets, widget)
    }

    /// 마우스 휠 — 포인터 아래의 넘치는 칸 격자·목록을 `notches` 노치(양수 = 위로)만큼 굴리는 동작.
    /// 굴릴 것이 없으면 `None` (그러면 휠은 줌으로 간다). 위에 그려진 것이 먼저다.
    pub(crate) fn wheel_at(
        &self,
        id: &str,
        values: &Values,
        viewport: (f32, f32),
        at: Vec2,
        notches: i32,
    ) -> Option<Action> {
        let screen = self.screens.get(id)?;
        self.layout(screen, values, viewport)
            .into_iter()
            .rev()
            .find_map(|l| match &l.widget.kind {
                WidgetKind::ItemGrid {
                    columns,
                    rows,
                    source,
                } if l.rect.contains(at) => {
                    let grid = self.grid(values.grid(*source), *columns, *rows, l.rect);
                    if grid.max_scroll == 0 {
                        return None;
                    }
                    let row =
                        (grid.scroll as i32 - notches).clamp(0, grid.max_scroll as i32) as u32;
                    Some(match source {
                        GridSource::Bag => Action::ScrollBag(row),
                        source => Action::ScrollGrid {
                            source: *source,
                            row,
                        },
                    })
                }
                WidgetKind::List { row_height, source }
                    if l.rect.contains(at) && *source != ListSource::Log =>
                {
                    let h = (*row_height).max(1) as f32 * self.scale();
                    let fits = (l.rect.h / h).floor().max(0.0) as usize;
                    let max = source.rows(values).len().saturating_sub(fits);
                    if max == 0 {
                        return None;
                    }
                    let now = values.lists.scroll_of(*source).min(max) as i32;
                    let row = (now - notches * 3).clamp(0, max as i32) as u32;
                    Some(Action::ScrollList {
                        source: *source,
                        row,
                    })
                }
                _ => None,
            })
    }

    /// 그 자리에 있는 버튼 — 위에 그려진 것이 먼저다. 버튼이 아니면 `None`.
    ///
    /// 그리기와 **같은 [`Self::layout`]** 을 쓰므로 눈에 보이는 자리와 누르는 자리가 어긋나지 않는다.
    pub(crate) fn button_at(
        &self,
        id: &str,
        values: &Values,
        viewport: (f32, f32),
        at: Vec2,
    ) -> Option<(String, Action)> {
        let screen = self.screens.get(id)?;
        self.layout(screen, values, viewport)
            .into_iter()
            .rev()
            .find_map(|l| match &l.widget.kind {
                WidgetKind::Button { action, .. } if l.rect.contains(at) => {
                    Some((l.widget.id.clone(), action.clone()))
                }
                // 스킬 칸은 칸마다 버튼이다 — 이름에 칸 번호를 붙여 눌림·호버를 칸별로 가린다.
                WidgetKind::Skills if l.rect.contains(at) => self
                    .skill_cells(values, l.rect)
                    .find(|(_, r)| r.contains(at))
                    .map(|(key, _)| (format!("{}#{key}", l.widget.id), Action::Skill(key))),
                // 목록도 줄마다 버튼이다 (R4b). 흐린 줄은 누를 수 없다.
                WidgetKind::List { row_height, source } if l.rect.contains(at) => self
                    .list_rows(values, *row_height, *source, l.rect)
                    .find(|(_, r, enabled)| *enabled && r.contains(at))
                    .map(|(i, _, _)| {
                        let row = i as u32;
                        let action = match *source {
                            ListSource::Npc => Action::NpcRow(row),
                            source => Action::ListRow { source, row },
                        };
                        (format!("{}#{i}", l.widget.id), action)
                    }),
                // 가방 칸 격자 — 칸마다 버튼, 스크롤 막대는 화살표·막대 위아래.
                WidgetKind::ItemGrid {
                    columns,
                    rows,
                    source,
                } if l.rect.contains(at) => {
                    let grid = self.grid(values.grid(*source), *columns, *rows, l.rect);
                    if let Some((slot, _)) = grid.cells.iter().find(|(_, r)| r.contains(at)) {
                        let slot = *slot as u32;
                        let action = match source {
                            GridSource::Bag => Action::BagCell(slot),
                            GridSource::Skills => Action::PickSkill(slot),
                            GridSource::Traits => Action::PickTrait(slot),
                            GridSource::Hotbar => Action::PickHotbar(slot),
                        };
                        return Some((format!("{}#{slot}", l.widget.id), action));
                    }
                    let page = i32::try_from(grid.visible).unwrap_or(1).max(1);
                    let (name, step) = if grid.up.contains(at) {
                        ("up", -1)
                    } else if grid.down.contains(at) {
                        ("down", 1)
                    } else if grid.bar.contains(at) && at.y < grid.thumb.y {
                        ("page_up", -page)
                    } else if grid.bar.contains(at) && at.y > grid.thumb.y + grid.thumb.h {
                        ("page_down", page)
                    } else {
                        return None;
                    };
                    let row = (grid.scroll as i32 + step).clamp(0, grid.max_scroll as i32) as u32;
                    let action = match source {
                        GridSource::Bag => Action::ScrollBag(row),
                        source => Action::ScrollGrid {
                            source: *source,
                            row,
                        },
                    };
                    Some((format!("{}#{name}", l.widget.id), action))
                }
                // 장비 칸 — 입은 것이 있을 때만 누를 수 있다.
                WidgetKind::EquipSlot { slot, index } if l.rect.contains(at) => {
                    let pos = slot.pos(*index);
                    values
                        .equipped
                        .iter()
                        .any(|e| e.pos == pos && e.item.is_some())
                        .then(|| {
                            (
                                l.widget.id.clone(),
                                Action::EquipCell {
                                    slot: *slot,
                                    index: *index,
                                },
                            )
                        })
                }
                _ => None,
            })
    }

    /// 가방 칸 격자의 자리 — 보이는 칸(가방 칸 번호, 사각형)과 스크롤 막대. 그리기와 누르기가 같은 계산을 쓴다.
    ///
    /// 칸 크기는 위젯 크기에서 나온다 — `columns × rows` 칸과 오른쪽 막대가 들어가는 가장 큰 정사각형.
    fn grid(&self, bag: &BagValues, columns: u32, rows: u32, r: Rect) -> Grid {
        let s = self.scale();
        let (cols, rows) = (columns.max(1) as usize, rows.max(1) as usize);
        let (gap, bar_w) = (self.style().grid_gap * s, self.style().grid_bar * s);
        let cell = ((r.w - bar_w - gap * cols as f32) / cols as f32)
            .min((r.h - gap * (rows - 1) as f32) / rows as f32)
            .max(1.0)
            .floor();
        let total_rows = bag.cells.len().div_ceil(cols).max(1);
        let max_scroll = total_rows.saturating_sub(rows);
        let scroll = (bag.scroll as usize).min(max_scroll);
        let mut cells = Vec::new();
        for row in 0..rows {
            for col in 0..cols {
                let slot = (scroll + row) * cols + col;
                if slot >= bag.cells.len() {
                    continue;
                }
                let x = r.x + col as f32 * (cell + gap);
                let y = r.y + row as f32 * (cell + gap);
                cells.push((slot, Rect::new(x, y, cell, cell)));
            }
        }
        let height = rows as f32 * (cell + gap) - gap;
        let bar = Rect::new(r.x + cols as f32 * (cell + gap), r.y, bar_w, height);
        let up = Rect::new(bar.x, bar.y, bar_w, bar_w);
        let down = Rect::new(bar.x, bar.y + bar.h - bar_w, bar_w, bar_w);
        // 막대 손잡이 — 보이는 줄 비율만큼 길고, 내린 만큼 내려간다.
        let track = Rect::new(bar.x, up.y + up.h, bar_w, (bar.h - bar_w * 2.0).max(0.0));
        let len = (track.h * rows as f32 / total_rows as f32).clamp(bar_w, track.h.max(bar_w));
        let t = if max_scroll == 0 {
            0.0
        } else {
            scroll as f32 / max_scroll as f32
        };
        let thumb = Rect::new(track.x, track.y + (track.h - len) * t, bar_w, len);
        Grid {
            cells,
            bar,
            up,
            down,
            thumb,
            visible: rows,
            scroll,
            max_scroll,
        }
    }

    /// 목록 줄 하나하나의 사각형 — `(줄 번호, 사각형, 누를 수 있나)`. 위젯 안에 들어가는 줄만.
    /// 그리기와 누르기가 같은 계산을 쓴다 (R4b).
    fn list_rows<'v>(
        &self,
        values: &'v Values,
        row_height: u32,
        source: ListSource,
        r: Rect,
    ) -> impl Iterator<Item = (usize, Rect, bool)> + 'v {
        let h = row_height.max(1) as f32 * self.scale();
        let fits = (r.h / h).floor().max(0.0) as usize;
        let rows = source.rows(values);
        // 기록은 최근 줄이 아래 — 넘치면 오래된 줄부터 빠진다
        let skip = if source == ListSource::Log {
            rows.len().saturating_sub(fits)
        } else {
            values
                .lists
                .scroll_of(source)
                .min(rows.len().saturating_sub(fits))
        };
        rows.iter()
            .enumerate()
            .skip(skip)
            .take(fits)
            .map(move |(i, row)| {
                let y = r.y + (i - skip) as f32 * h;
                (i, Rect::new(r.x, y, r.w, h), row.enabled)
            })
    }

    /// 글을 `width` 픽셀 폭에 맞춰 줄로 나눈다 (R4b) — 빈칸에서 끊고, 빈칸이 없으면(긴 낱말·한글 이어 쓰기)
    /// 글자에서 끊는다. `\n` 은 그대로 줄바꿈이다. 재는 폰트는 그리는 폰트와 같다.
    fn wrap(&self, text: &str, width: f32) -> Vec<String> {
        let mut out = Vec::new();
        for para in text.split('\n') {
            let mut line = String::new();
            for ch in para.chars() {
                line.push(ch);
                if self.text_size(&line).0 <= width || line.chars().count() == 1 {
                    continue;
                }
                // 넘쳤다 — 마지막 빈칸에서 끊고, 없으면 이 글자 앞에서 끊는다.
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

    /// 스킬 칸 하나하나의 사각형 — `(숫자키, 사각형)`. 그리기와 누르기가 같은 계산을 쓴다.
    fn skill_cells<'v>(
        &self,
        values: &'v Values,
        r: Rect,
    ) -> impl Iterator<Item = (u32, Rect)> + 'v {
        let s = self.scale();
        let (cell, gap) = (r.h, 3.0 * s);
        values.skills.iter().enumerate().map(move |(i, slot)| {
            (
                u32::from(slot.key),
                Rect::new(r.x + i as f32 * (cell + gap), r.y, cell, cell),
            )
        })
    }

    /// 화면에서 끌어 옮긴 양을 `pos`(UI 픽셀) 증분으로 바꾼다 — 배율만큼 나눈다.
    /// `snap` 이면 8 UI 픽셀 격자에 맞춘다. `pos` 는 앵커와 무관하게 오른쪽·아래가 +다.
    pub(crate) fn drag_delta(&self, delta: Vec2, snap: bool) -> (i32, i32) {
        let d = delta / self.scale();
        let grid = if snap { 8.0 } else { 1.0 };
        let round = |v: f32| (v / grid).round() * grid;
        (round(d.x) as i32, round(d.y) as i32)
    }

    /// 화면 픽셀 크기를 UI 픽셀 크기로 (크기 조절 핸들용).
    pub(crate) fn to_ui_size(&self, size: Vec2, snap: bool) -> (u32, u32) {
        let s = self.scale();
        let grid = if snap { 8.0 } else { 1.0 };
        let round = |v: f32| ((v / s / grid).round() * grid).max(1.0) as u32;
        (round(size.x), round(size.y))
    }

    /// 화면 스택을 그린다 (`ids` 의 앞이 바탕, 뒤가 위에 뜬 창).
    ///
    /// 명령을 낸 뒤 좌표 공간을 [`Space::World`] 로 되돌린다 — 다음 프레임이 월드부터 그리므로.
    pub(crate) fn build_commands(
        &self,
        ids: &[String],
        values: &Values,
        state: DrawState<'_>,
        viewport: (f32, f32),
        out: &mut Vec<RenderCommand>,
    ) {
        let DrawState {
            hover,
            pressed,
            selected,
            editing,
            ages,
        } = state;
        let Some(panel) = self.panel else {
            return;
        };
        let base_style = self.style();
        out.push(RenderCommand::SetSpace(Space::Screen));
        out.push(RenderCommand::SetLayer(DrawLayer::Overlay));

        let mut base = 0.0_f32;
        // 마우스가 올라간 아이템 칸의 이름 — 모든 위젯을 그린 뒤 맨 위에 띄운다.
        let mut tip: Option<(String, Rect)> = None;
        for (depth, id) in ids.iter().enumerate() {
            let Some(screen) = self.screens.get(id) else {
                continue;
            };
            // 이 화면이 낸 명령의 시작 — 전환 효과를 여기서부터 건다
            let first = out.len();
            // 겹쳐 뜬 창(일시정지·설정)은 아래 화면을 어둡게 덮는다 — 아래 버튼을 누를 수
            // 없다는 것을 눈으로 알 수 있게 (모달 규칙과 같은 뜻이다).
            if depth > 0 {
                rect(
                    Rect::new(0.0, 0.0, viewport.0, viewport.1),
                    base_style.backdrop,
                    (base + BIAS_BACK) * DEPTH_LAYER,
                    out,
                );
                base += BIAS_SLOTS;
            }
            for laid in self.layout(screen, values, viewport) {
                let bias = |slot: f32| (base + slot) * DEPTH_LAYER;
                let r = laid.rect;
                // 테마 색에 이 위젯의 덮어쓰기를 얹는다 (UI 1단계)
                let st = &laid.widget.style.apply(base_style);
                match &laid.widget.kind {
                    WidgetKind::Fill { color } => {
                        rect(
                            r,
                            [color.0, color.1, color.2, color.3],
                            bias(BIAS_BACK),
                            out,
                        );
                    }
                    WidgetKind::Panel { frame } => {
                        let skinned = *frame
                            && self.skin_for(laid.widget).is_some_and(|skin| {
                                self.skin_state(skin, SkinState::Normal, r, bias(BIAS_BACK), out)
                            });
                        if skinned {
                        } else if *frame {
                            self.nine_slice(
                                panel,
                                self.texture,
                                st.panel_tint,
                                r,
                                bias(BIAS_BACK),
                                out,
                            );
                        } else if editing {
                            outline(r, GUIDE, bias(BIAS_EDGE), 1.0, out);
                        }
                    }
                    WidgetKind::Text { format } => {
                        self.text(&fill(format, values), r, st.text, bias(BIAS_TEXT), out);
                    }
                    WidgetKind::Bar { source, color } => {
                        let (value, max) = source.values(values);
                        let fill_color = [color.0, color.1, color.2, 1.0];
                        if let Some(skin) = self.skin_for(laid.widget) {
                            self.skinned_bar(skin, ratio(value, max), fill_color, r, &bias, out);
                        } else {
                            rect(r.grow(self.scale()), st.bar_edge, bias(BIAS_EDGE), out);
                            rect(r, st.bar_back, bias(BIAS_BACK), out);
                            let t = ratio(value, max);
                            if t > 0.0 {
                                rect(r.fraction(t), fill_color, bias(BIAS_FILL), out);
                            }
                        }
                    }
                    WidgetKind::Items { columns } => {
                        self.items(st, values, *columns, r, &bias, out);
                    }
                    WidgetKind::Skills => {
                        let skin = self.skin_for(laid.widget);
                        self.skills(st, skin, values, r, &bias, out);
                    }
                    WidgetKind::Buffs => {
                        self.buffs(st, values, r, &bias, out);
                    }
                    WidgetKind::ItemGrid {
                        columns,
                        rows,
                        source,
                    } => {
                        let id = laid.widget.id.as_str();
                        let skin = self.skin_for(laid.widget);
                        let cells = values.grid(*source);
                        let grid = self.grid(cells, *columns, *rows, r);
                        for (slot, cell) in &grid.cells {
                            let name = format!("{id}#{slot}");
                            let state = if cells.selected == Some(*slot) {
                                SkinState::Selected
                            } else if hover == Some(name.as_str()) {
                                SkinState::Hover
                            } else {
                                SkinState::Normal
                            };
                            let lit = state != SkinState::Normal;
                            let item = cells.cells[*slot].as_ref();
                            self.item_cell(st, skin, state, item, *cell, &bias, out);
                            if lit && let Some(item) = item {
                                tip = Some((item.name.clone(), *cell));
                            }
                        }
                        // 스크롤 막대 — 바탕, 손잡이, 위아래 화살표 칸. 가방이 아니면 넘칠 때만.
                        if *source == GridSource::Bag || grid.max_scroll > 0 {
                            rect(grid.bar, st.scroll_track, bias(BIAS_BACK), out);
                            rect(grid.thumb, st.scroll_thumb, bias(BIAS_FILL), out);
                            for (part, arrow) in [(grid.up, "up"), (grid.down, "down")] {
                                let lit = hover.is_some_and(|h| h == format!("{id}#{arrow}"));
                                let back = if lit { st.button_hover } else { st.button_back };
                                rect(part, back, bias(BIAS_FILL), out);
                                // 화살표 대신 가운데 작은 네모 — 폰트에 ▲▼ 가 없어도 보이게.
                                let dot = part.grow(-part.w * 0.3);
                                rect(dot, st.scroll_thumb, bias(BIAS_TEXT), out);
                            }
                        }
                    }
                    WidgetKind::EquipSlot { slot, index } => {
                        let pos = slot.pos(*index);
                        let entry = values.equipped.iter().find(|e| e.pos == pos);
                        let item = entry.and_then(|e| e.item.as_ref());
                        let lit = hover == Some(laid.widget.id.as_str());
                        let skin = self.skin_for(laid.widget);
                        let state = if lit {
                            SkinState::Hover
                        } else {
                            SkinState::Normal
                        };
                        self.item_cell(st, skin, state, item, r, &bias, out);
                        if let Some(item) = item {
                            if lit {
                                tip = Some((item.name.clone(), r));
                            }
                        } else {
                            // 빈 칸 — 자리 이름을 흐리게. 고정 자리는 투구·갑옷·무기 같은 짧은 이름, 장신구는
                            // 데이터 이름(`반지 2`). 칸보다 길면 뒤에서부터 줄인다.
                            let full = match slot {
                                SlotName::Accessory(_) => {
                                    entry.map_or_else(|| slot.label(), |e| e.label.clone())
                                }
                                _ => slot.label(),
                            };
                            let label = self.fit(&full, r.w - 2.0 * self.scale());
                            let (tw, th) = self.text_size(&label);
                            let at =
                                Rect::new(r.x + (r.w - tw) * 0.5, r.y + (r.h - th) * 0.5, tw, th);
                            self.text(&label, at, st.text_off, bias(BIAS_TEXT), out);
                        }
                    }
                    WidgetKind::PlayerPreview => {
                        if let Some(look) = &values.player {
                            character_preview(look, r, bias(BIAS_FILL), out);
                        } else if editing {
                            outline(r, GUIDE, bias(BIAS_EDGE), 1.0, out);
                        }
                    }
                    WidgetKind::RecipeIcon => {
                        let output = values.recipe.as_ref().map(|v| &v.output);
                        let skin = self.skin_for(laid.widget);
                        self.item_cell(st, skin, SkinState::Normal, output, r, &bias, out);
                    }
                    WidgetKind::PickedIcon { source } => {
                        let cells = values.grid(*source);
                        let picked = cells.selected.and_then(|i| cells.cells.get(i)?.as_ref());
                        let skin = self.skin_for(laid.widget);
                        self.item_cell(st, skin, SkinState::Normal, picked, r, &bias, out);
                    }
                    // 부품 자체는 그리지 않는다 — 안의 위젯들이 각자 그려진다 (layout).
                    WidgetKind::Part { .. } => {}
                    WidgetKind::Minimap { range } => {
                        self.minimap(st, values, *range, r, &bias, out);
                    }
                    WidgetKind::CharacterPreview => {
                        if let Some(look) = &values.look {
                            character_preview(look, r, bias(BIAS_FILL), out);
                        } else if editing {
                            outline(r, GUIDE, bias(BIAS_EDGE), 1.0, out);
                        }
                    }
                    WidgetKind::Button { label, .. } => {
                        let id = laid.widget.id.as_str();
                        let mut skinned_button = false;
                        if let Some(skin) = self.skin_for(laid.widget) {
                            let state = if pressed == Some(id) {
                                SkinState::Press
                            } else if hover == Some(id) {
                                SkinState::Hover
                            } else {
                                SkinState::Normal
                            };
                            if self.skin_state(skin, state, r, bias(BIAS_BACK), out) {
                                let color = if state == SkinState::Normal {
                                    skin.text.unwrap_or(st.text_dim)
                                } else {
                                    skin.text_hover.or(skin.text).unwrap_or(st.text)
                                };
                                let (tw, th) = self.text_size(label);
                                // 눌리면 글자가 한 픽셀 내려간다
                                let dy = if state == SkinState::Press {
                                    self.scale()
                                } else {
                                    0.0
                                };
                                let at = Rect::new(
                                    r.x + (r.w - tw) * 0.5,
                                    r.y + (r.h - th) * 0.5 + dy,
                                    tw,
                                    th,
                                );
                                self.text(label, at, color, bias(BIAS_TEXT), out);
                                skinned_button = true;
                            }
                        }
                        if !skinned_button {
                            let back = if pressed == Some(id) {
                                st.button_press
                            } else if hover == Some(id) {
                                st.button_hover
                            } else {
                                st.button_back
                            };
                            rect(r.grow(self.scale()), st.button_edge, bias(BIAS_EDGE), out);
                            rect(r, back, bias(BIAS_BACK), out);
                            let color = if hover == Some(id) {
                                st.text
                            } else {
                                st.text_dim
                            };
                            let (tw, th) = self.text_size(label);
                            let at =
                                Rect::new(r.x + (r.w - tw) * 0.5, r.y + (r.h - th) * 0.5, tw, th);
                            self.text(label, at, color, bias(BIAS_TEXT), out);
                        }
                    }
                    WidgetKind::Image {
                        path,
                        region,
                        border,
                        tint,
                    } => {
                        let tint = [tint.0, tint.1, tint.2, tint.3];
                        self.image(path, *region, *border, tint, r, bias(BIAS_BACK), out);
                    }
                    WidgetKind::Paragraph { format } => {
                        let line_h = self.text_size("가").1;
                        for (i, line) in self.wrap(&fill(format, values), r.w).iter().enumerate() {
                            let y = r.y + i as f32 * line_h;
                            if y + line_h > r.y + r.h + 0.5 {
                                break; // 넘치는 줄은 그리지 않는다
                            }
                            let at = Rect::new(r.x, y, r.w, line_h);
                            self.text(line, at, st.text, bias(BIAS_TEXT), out);
                        }
                    }
                    WidgetKind::List { row_height, source } => {
                        let id = laid.widget.id.as_str();
                        let rows = source.rows(values);
                        for (i, cell, enabled) in self.list_rows(values, *row_height, *source, r) {
                            let name = format!("{id}#{i}");
                            let lit = enabled && hover == Some(name.as_str());
                            let row = &rows[i];
                            let row_skin = self.skin_for(laid.widget);
                            let row_state = if lit && pressed == Some(name.as_str()) {
                                Some(SkinState::Press)
                            } else if lit {
                                Some(SkinState::Hover)
                            } else if row.selected {
                                Some(SkinState::Selected)
                            } else {
                                None
                            };
                            let skinned = match (row_skin, row_state) {
                                (Some(skin), Some(state)) => {
                                    self.row_skin(skin, state, cell, bias(BIAS_BACK), out)
                                }
                                _ => false,
                            };
                            if skinned {
                            } else if lit {
                                let back = if pressed == Some(name.as_str()) {
                                    st.button_press
                                } else {
                                    st.button_hover
                                };
                                rect(cell, back, bias(BIAS_BACK), out);
                            } else if row.selected {
                                rect(cell, st.row_selected, bias(BIAS_BACK), out);
                            }
                            let color = match (enabled, lit || row.selected) {
                                (false, _) if *source == ListSource::Log => st.text,
                                (false, _) => st.text_off,
                                (true, true) => st.text,
                                (true, false) => st.text_dim,
                            };
                            let (_, th) = self.text_size(&row.text);
                            let mut pad = 4.0 * self.scale();
                            // 아이콘 — 줄 높이에 맞춘 정사각형을 왼쪽에.
                            if let Some(icon) = &row.icon {
                                let side = (cell.h - 2.0 * self.scale()).max(1.0);
                                let at = Rect::new(
                                    cell.x + pad,
                                    cell.y + (cell.h - side) * 0.5,
                                    side,
                                    side,
                                );
                                self.item_cell(
                                    st,
                                    None,
                                    SkinState::Normal,
                                    Some(icon),
                                    at,
                                    &bias,
                                    out,
                                );
                                pad += side + 4.0 * self.scale();
                            }
                            let y = cell.y + (cell.h - th) * 0.5;
                            // 줄 폭을 넘는 글은 뒤를 줄인다 (기록·긴 이름이 창 밖으로 나가지 않게)
                            let (rw, _) = self.text_size(&row.right);
                            let room = (cell.w - pad - rw - 8.0 * self.scale()).max(0.0);
                            let shown = self.ellipsis(&row.text, room);
                            self.text(
                                &shown,
                                Rect::new(cell.x + pad, y, cell.w, th),
                                color,
                                bias(BIAS_TEXT),
                                out,
                            );
                            let (rw, _) = self.text_size(&row.right);
                            let at =
                                Rect::new(cell.x + cell.w - rw - 4.0 * self.scale(), y, rw, th);
                            self.text(&row.right, at, color, bias(BIAS_TEXT), out);
                        }
                        if editing {
                            outline(r, GUIDE, bias(BIAS_EDGE), 1.0, out);
                        }
                    }
                }
                if selected == Some(laid.widget.id.as_str()) {
                    outline(
                        r.grow(self.scale()),
                        SELECT,
                        bias(BIAS_SELECT),
                        self.scale(),
                        out,
                    );
                }
                base += BIAS_SLOTS;
            }
            if let Some(t) = screen.transition
                && !editing
                && let Some(&(_, age)) = ages.iter().find(|(s, _)| s == id)
            {
                let t01 = (age * 1000.0 / t.ms.max(1) as f32).min(1.0);
                if t01 < 1.0 {
                    let eased = 1.0 - (1.0 - t01).powi(3);
                    apply_transition(t.kind, eased, viewport, &mut out[first..]);
                }
            }
        }
        // 아이템 이름 풍선 — 칸 오른쪽 아래에, 화면 밖으로 나가면 왼쪽·위로.
        if let Some((name, at)) = tip {
            let s = self.scale();
            // 여러 줄 — 장비 이름 아래 효과 줄 (`nexus_sim::gear`)
            let lines: Vec<&str> = name.lines().collect();
            let sizes: Vec<(f32, f32)> = lines.iter().map(|l| self.text_size(l)).collect();
            let tw = sizes.iter().map(|s| s.0).fold(0.0, f32::max);
            let th: f32 = sizes.iter().map(|s| s.1).sum();
            let pad = 4.0 * s;
            let (w, h) = (tw + pad * 2.0, th + pad * 2.0);
            let mut x = at.x + at.w * 0.6;
            let mut y = at.y + at.h + 2.0 * s;
            if x + w > viewport.0 {
                x = (viewport.0 - w).max(0.0);
            }
            if y + h > viewport.1 {
                y = (at.y - h - 2.0 * s).max(0.0);
            }
            let r = Rect::new(x, y, w, h);
            let bias = |slot: f32| (base + slot) * DEPTH_LAYER;
            rect(r.grow(s), base_style.button_edge, bias(BIAS_EDGE), out);
            rect(r, base_style.tooltip_back, bias(BIAS_BACK), out);
            let mut ly = y + pad;
            for (i, (line, (lw, lh))) in lines.iter().zip(&sizes).enumerate() {
                // 첫 줄(이름) 아래 효과 줄은 금빛
                let color = if i == 0 {
                    base_style.text
                } else {
                    [1.0, 0.82, 0.35, 1.0]
                };
                self.text(
                    line,
                    Rect::new(x + pad, ly, *lw, *lh),
                    color,
                    bias(BIAS_TEXT),
                    out,
                );
                ly += lh;
            }
        }

        out.push(RenderCommand::SetSpace(Space::World));
    }

    /// 폭에 들어가게 글을 뒤에서부터 줄인다 — 빈칸을 먼저 버리고(`반지 2` → `반지2`), 그래도 길면 글자를.
    /// 폭을 넘는 문장은 뒤를 자르고 `…` 를 붙인다 — 빈칸은 지우지 않는다 (목록 줄·기록).
    fn ellipsis(&self, text: &str, width: f32) -> String {
        if self.text_size(text).0 <= width {
            return text.to_owned();
        }
        let mut s: String = text.to_owned();
        while s.chars().count() > 1 && self.text_size(&format!("{s}…")).0 > width {
            s.pop();
        }
        format!("{}…", s.trim_end())
    }

    fn fit(&self, text: &str, width: f32) -> String {
        let mut s = text.to_owned();
        if self.text_size(&s).0 > width {
            s.retain(|c| c != ' ');
        }
        while self.text_size(&s).0 > width && s.chars().count() > 1 {
            s.pop();
        }
        s
    }

    /// 아이템 칸 하나 — 바탕·테두리, 아이콘(없으면 색 네모), 겹친 개수. 빈 칸이면 바탕만.
    #[allow(clippy::too_many_arguments)]
    fn item_cell(
        &self,
        st: &Style,
        skin: Option<&crate::ui_skin::Skin>,
        state: SkinState,
        item: Option<&ItemCell>,
        r: Rect,
        bias: &dyn Fn(f32) -> f32,
        out: &mut Vec<RenderCommand>,
    ) {
        let s = self.scale();
        let lit = state != SkinState::Normal;
        let skinned = skin.is_some_and(|skin| {
            let drawn = self.skin_state(skin, state, r, bias(BIAS_BACK), out);
            if drawn && let Some(frame) = &skin.frame {
                self.skin_image(frame, [1.0; 4], r, bias(BIAS_SHADE), out);
            }
            drawn
        });
        let inner = r.grow(-s);
        if !skinned {
            let edge = if lit { st.button_edge } else { st.cell_edge };
            rect(r, edge, bias(BIAS_EDGE), out);
            rect(
                inner,
                if lit { st.button_hover } else { st.slot_back },
                bias(BIAS_BACK),
                out,
            );
        }
        let Some(item) = item else { return };
        let art = inner.grow(-(inner.w * 0.12).max(s).floor());
        let drawn = item
            .icon
            .as_ref()
            .is_some_and(|icon| self.icon(icon, art, [1.0; 4], bias(BIAS_FILL), out));
        if !drawn {
            rect(art, item.color, bias(BIAS_FILL), out);
        }
        if item.count > 1 {
            let label = item.count.to_string();
            let (tw, th) = self.text_size(&label);
            let at = Rect::new(r.x + r.w - tw - 2.0 * s, r.y + r.h - th - s, tw, th);
            self.text(&label, at, st.text, bias(BIAS_TEXT), out);
        }
    }

    /// 아이콘 그림 한 장을 사각형에 — 그림이 아직 없거나 영역이 그림 밖이면 `false` (부르는 쪽이 색으로 대신한다).
    fn icon(
        &self,
        icon: &crate::game_data::IconFile,
        r: Rect,
        tint: [f32; 4],
        bias: f32,
        out: &mut Vec<RenderCommand>,
    ) -> bool {
        let Some(Ok((texture, size))) = self.images.get(&icon.image) else {
            return false;
        };
        let (x, y, w, h) = icon.region.unwrap_or((0, 0, size.0, size.1));
        if x + w > size.0 || y + h > size.1 {
            return false;
        }
        out.push(RenderCommand::DrawRect {
            center: r.center(),
            size: r.size(),
            rotation: 0.0,
            z: 0.0,
            depth_bias: bias,
            color: tint,
            uv: UvRect::from_pixels(x, y, w, h, *size),
            texture: *texture,
        });
        true
    }

    /// 한 줄 글자. 사각형의 왼쪽 위에서 시작한다.
    ///
    /// 시스템 폰트가 있으면 그것으로 (한글이 나온다), 없으면 비트맵 폰트로 그린다.
    fn text(&self, s: &str, r: Rect, color: [f32; 4], bias: f32, out: &mut Vec<RenderCommand>) {
        let mut quad = |x: f32, y: f32, w: f32, h: f32, uv: UvRect, texture: TextureId| {
            out.push(RenderCommand::DrawRect {
                center: Vec2::new(x + w * 0.5, y + h * 0.5),
                size: Vec2::new(w, h),
                rotation: 0.0,
                z: 0.0,
                depth_bias: bias,
                color,
                uv,
                texture,
            });
        };
        if let Some(t) = self.text.as_ref() {
            // 이미 scale 을 곱한 픽셀로 구워 두었으므로 1:1 로 놓는다.
            // 글리프마다 offset 이 있다 — 베이스라인 계산은 아틀라스가 흡수했다.
            for (dx, g) in t.sheet.layout(s) {
                quad(
                    r.x + (dx + g.offset.0) as f32,
                    r.y + g.offset.1 as f32,
                    g.size.0 as f32,
                    g.size.1 as f32,
                    g.uv,
                    t.texture,
                );
            }
            return;
        }
        let Some(font) = self.font.as_ref() else {
            return;
        };
        let scale = self.scale();
        for (dx, glyph) in font.layout(s) {
            quad(
                r.x + dx as f32 * scale,
                r.y,
                glyph.size.0 as f32 * scale,
                glyph.size.1 as f32 * scale,
                glyph.uv,
                self.texture,
            );
        }
    }

    /// 인벤토리 칸 격자 — 색 네모 + 개수.
    fn items(
        &self,
        st: &Style,
        values: &Values,
        columns: u32,
        r: Rect,
        bias: &dyn Fn(f32) -> f32,
        out: &mut Vec<RenderCommand>,
    ) {
        let s = self.scale();
        let cols = columns.max(1) as usize;
        let (cell, gap) = (18.0 * s, 3.0 * s);
        for (i, (color, count)) in values.items.iter().enumerate() {
            let cx = r.x + (i % cols) as f32 * (cell + gap);
            let cy = r.y + (i / cols) as f32 * (cell + gap);
            let slot = Rect::new(cx, cy, cell, cell);
            rect(slot, st.slot_back, bias(BIAS_BACK), out);
            rect(slot.grow(-2.0 * s), *color, bias(BIAS_FILL), out);
            if *count > 1 {
                let at = Rect::new(cx, cy + cell - 8.0 * s, cell, 8.0 * s);
                self.text(&format!("x{count}"), at, st.text, bias(BIAS_TEXT), out);
            }
        }
    }

    /// 스킬 칸 한 줄의 크기 — 칸 수에 맞춘다. 스킬이 없어도 칸 하나 자리는 잡는다
    /// (편집기에서 고를 수 있게).
    /// 미니맵 — 바탕·테두리, 범위 안의 점 (플레이어는 가운데, 화면 방향 그대로).
    fn minimap(
        &self,
        st: &Style,
        values: &Values,
        range: f32,
        r: Rect,
        bias: &dyn Fn(f32) -> f32,
        out: &mut Vec<RenderCommand>,
    ) {
        let s = self.scale();
        rect(r.grow(s), st.cell_edge, bias(BIAS_EDGE), out);
        rect(r, st.map_back, bias(BIAS_BACK), out);
        let half = r.w.min(r.h) * 0.5;
        let (cx, cy) = (r.x + r.w * 0.5, r.y + r.h * 0.5);
        let dot = (2.0 * s).max(2.0);
        // 플레이어를 맨 나중에 — 다른 점 위에
        let mut dots: Vec<&MapDot> = values.minimap.iter().collect();
        dots.sort_by_key(|d| d.kind == DotKind::Player);
        for d in dots {
            let (nx, ny) = (d.x / range, d.y / range);
            if nx.abs() > 1.0 || ny.abs() > 1.0 {
                continue;
            }
            let (color, size) = match d.kind {
                DotKind::Player => (st.map_player, dot * 1.6),
                DotKind::Enemy => (st.map_enemy, dot),
                DotKind::Friend => (st.map_friend, dot),
                DotKind::Item => (st.map_item, dot * 0.8),
            };
            let x = cx + nx * (half - size);
            let y = cy - ny * (half - size);
            rect(
                Rect::new(x - size * 0.5, y - size * 0.5, size, size),
                color,
                bias(BIAS_FILL),
                out,
            );
        }
    }

    fn skills_size(&self, values: &Values) -> (f32, f32) {
        let s = self.scale();
        let (cell, gap) = (self.style().skill_cell * s, 3.0 * s);
        let n = values.skills.len().max(1);
        (n as f32 * (cell + gap) - gap, cell)
    }

    fn buffs_size(&self, values: &Values) -> (f32, f32) {
        let s = self.scale();
        let (cell, gap) = (self.style().buff_cell * s, 2.0 * s);
        let n = values.buffs.len().max(1);
        (n as f32 * (cell + gap) - gap, cell)
    }

    /// 버프 칸 (R2b) — 데이터의 색에 남은 초.
    fn buffs(
        &self,
        st: &Style,
        values: &Values,
        r: Rect,
        bias: &dyn Fn(f32) -> f32,
        out: &mut Vec<RenderCommand>,
    ) {
        let s = self.scale();
        let (cell, gap) = (r.h, 2.0 * s);
        for (i, buff) in values.buffs.iter().enumerate() {
            let cell_rect = Rect::new(r.x + i as f32 * (cell + gap), r.y, cell, cell);
            rect(cell_rect, st.slot_back, bias(BIAS_BACK), out);
            rect(cell_rect.grow(-s), buff.color, bias(BIAS_FILL), out);
            let label = buff.seconds.to_string();
            let (tw, th) = self.text_size(&label);
            let at = Rect::new(
                cell_rect.x + (cell - tw) * 0.5,
                cell_rect.y + (cell - th) * 0.5,
                tw,
                th,
            );
            self.text(&label, at, st.text, bias(BIAS_TEXT), out);
        }
    }

    /// 단축키 스킬 칸 — 숫자키 번호, MP 가 모자라면 흐리게, 쿨타임이 남은 만큼 위에서부터 그늘.
    fn skills(
        &self,
        st: &Style,
        skin: Option<&crate::ui_skin::Skin>,
        values: &Values,
        r: Rect,
        bias: &dyn Fn(f32) -> f32,
        out: &mut Vec<RenderCommand>,
    ) {
        let s = self.scale();
        let (cell, gap) = (r.h, 3.0 * s);
        for (i, slot) in values.skills.iter().enumerate() {
            let cell_rect = Rect::new(r.x + i as f32 * (cell + gap), r.y, cell, cell);
            let skinned = skin.is_some_and(|skin| {
                let drawn =
                    self.skin_state(skin, SkinState::Normal, cell_rect, bias(BIAS_BACK), out);
                if drawn && let Some(frame) = &skin.frame {
                    // 쿨타임 그늘 위·숫자 아래
                    self.skin_image(
                        frame,
                        [1.0; 4],
                        cell_rect,
                        bias(BIAS_SHADE) + DEPTH_LAYER * 0.2,
                        out,
                    );
                }
                drawn
            });
            if !skinned {
                rect(cell_rect, st.slot_back, bias(BIAS_BACK), out);
            }
            let inner = cell_rect.grow(-2.0 * s);
            let fill = if slot.usable {
                st.skill_fill
            } else {
                st.skill_fill_dim
            };
            // 스킬 아이콘 — 장착 칸 격자와 같은 칸 (없으면 색 채움). 못 쓰면 어둡게.
            let icon = values
                .hotbar_grid
                .cells
                .get(i)
                .and_then(|c| c.as_ref())
                .and_then(|c| c.icon.as_ref());
            let tint = if slot.usable {
                [1.0; 4]
            } else {
                [0.42, 0.42, 0.48, 1.0]
            };
            if !icon.is_some_and(|icon| self.icon(icon, inner, tint, bias(BIAS_FILL), out)) {
                rect(inner, fill, bias(BIAS_FILL), out);
            }
            let shade = slot.cooldown.clamp(0.0, 1.0);
            if shade > 0.0 {
                let covered = Rect::new(inner.x, inner.y, inner.w, inner.h * shade);
                rect(covered, st.cooldown_shade, bias(BIAS_SHADE), out);
            }
            let color = if slot.usable { st.text } else { st.text_dim };
            let label = slot.key.to_string();
            let (tw, th) = self.text_size(&label);
            let at = Rect::new(inner.x + 2.0 * s, inner.y + 1.0 * s, inner.w, th);
            // 숫자가 아이콘에 묻히지 않게 왼쪽 위에 어두운 받침
            let tab = Rect::new(inner.x, inner.y, tw + 4.0 * s, th + 2.0 * s);
            rect(tab, [0.0, 0.0, 0.0, 0.55], bias(BIAS_SHADE), out);
            self.text(&label, at, color, bias(BIAS_TEXT), out);
        }
    }

    /// 그림 위젯이 쓰는 그림을 올린다 — 아직 올리지 않은 경로만. 프레임 바깥에서 부른다.
    ///
    /// 읽지 못한 그림은 이유를 기억해 두고 **처음 한 번만** 경고로 돌려준다 (그 위젯은 빈 칸
    /// 테두리로 그려진다 — 그림이 없다고 화면을 막지 않는다). 올린 그림은 다시 올리지 않는다
    /// (텍스처 해제 API 가 없다) — 그림 파일을 바꿨으면 다시 시작한다.
    pub(crate) fn ensure_images(&mut self, renderer: &mut dyn Renderer) -> Vec<String> {
        let mut wanted: BTreeSet<String> = self.icon_paths.clone();
        if let Some(theme) = &self.theme {
            for skin in theme.skins.values() {
                wanted.extend(skin.images().map(str::to_owned));
            }
        }
        for screen in self.screens.values() {
            let mut stack: Vec<&Widget> = screen.widgets.iter().collect();
            while let Some(w) = stack.pop() {
                stack.extend(w.children.iter());
                if let WidgetKind::Image { path, .. } = &w.kind {
                    wanted.insert(path.clone());
                }
            }
        }
        let mut warnings = Vec::new();
        for path in wanted {
            if self.images.contains_key(&path) {
                continue;
            }
            let loaded = std::fs::read(&path)
                .map_err(|e| e.to_string())
                .and_then(|bytes| Image::decode_png(&bytes).map_err(|e| e.to_string()))
                .and_then(|image| {
                    let size = (image.width(), image.height());
                    renderer
                        .load_texture(&image.desc("ui-image"))
                        .map(|t| (t, size))
                        .map_err(|e| e.to_string())
                });
            if let Err(e) = &loaded {
                warnings.push(format!("UI 그림 {path}: {e}"));
            }
            self.images.insert(path, loaded);
        }
        warnings
    }

    /// 그림(또는 `region`)의 원래 픽셀 크기. 아직 못 읽었으면 32×32 자리만 잡는다.
    fn image_size(&self, path: &str, region: Option<(u32, u32, u32, u32)>) -> (u32, u32) {
        if let Some((_, _, w, h)) = region {
            return (w.max(1), h.max(1));
        }
        match self.images.get(path) {
            Some(Ok((_, size))) => *size,
            _ => (32, 32),
        }
    }

    /// 스킨 그림 한 칸을 사각형에 (UI 4단계) — 그림이 아직 없으면 `false` (부르는 쪽이 색으로 대신한다).
    fn skin_image(
        &self,
        img: &crate::ui_skin::SkinImage,
        tint: [f32; 4],
        r: Rect,
        bias: f32,
        out: &mut Vec<RenderCommand>,
    ) -> bool {
        let Some(Ok((texture, size))) = self.images.get(&img.image) else {
            return false;
        };
        let (x, y, w, h) = img.region.unwrap_or((0, 0, size.0, size.1));
        if x + w > size.0 || y + h > size.1 || w == 0 || h == 0 {
            return false;
        }
        if img.border > 0 && img.border * 2 < w.min(h) {
            let p = PanelUv {
                rect: (x as f32, y as f32, w as f32, h as f32),
                border: img.border as f32,
                image: (size.0 as f32, size.1 as f32),
            };
            let b = img.edge.unwrap_or(img.border) as f32 * self.scale();
            self.nine_slice_edge(p, b, *texture, tint, r, bias, out);
        } else {
            out.push(RenderCommand::DrawRect {
                center: r.center(),
                size: r.size(),
                rotation: 0.0,
                z: 0.0,
                depth_bias: bias,
                color: tint,
                uv: UvRect::from_pixels(x, y, w, h, *size),
                texture: *texture,
            });
        }
        true
    }

    /// 스킨 그림을 왼쪽부터 `t` 만큼만 (막대 채움) — 그림도 같은 비율로 자른다.
    fn skin_image_cropped(
        &self,
        img: &crate::ui_skin::SkinImage,
        t: f32,
        tint: [f32; 4],
        r: Rect,
        bias: f32,
        out: &mut Vec<RenderCommand>,
    ) -> bool {
        let Some(Ok((texture, size))) = self.images.get(&img.image) else {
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
        let shown = r.fraction(t);
        let (iw, ih) = (size.0 as f32, size.1 as f32);
        out.push(RenderCommand::DrawRect {
            center: shown.center(),
            size: shown.size(),
            rotation: 0.0,
            z: 0.0,
            depth_bias: bias,
            color: tint,
            uv: UvRect {
                min: Vec2::new(x as f32 / iw, y as f32 / ih),
                max: Vec2::new((x as f32 + w as f32 * t) / iw, (y + h) as f32 / ih),
            },
            texture: *texture,
        });
        true
    }

    /// 상태 그림 — 그 상태 그림이 없으면 `normal` 로 대신한다 (마우스 올림은 밝게 덮고, 눌림은 어둡게 곱한다).
    /// 아무것도 못 그렸으면 `false`.
    #[allow(clippy::too_many_arguments)]
    fn skin_state(
        &self,
        skin: &crate::ui_skin::Skin,
        state: SkinState,
        r: Rect,
        bias: f32,
        out: &mut Vec<RenderCommand>,
    ) -> bool {
        let own = match state {
            SkinState::Normal => skin.normal.as_ref(),
            SkinState::Hover => skin.hover.as_ref(),
            SkinState::Press => skin.press.as_ref(),
            SkinState::Selected => skin.selected.as_ref(),
        };
        if let Some(img) = own {
            return self.skin_image(img, [1.0; 4], r, bias, out);
        }
        let Some(normal) = skin.normal.as_ref() else {
            return false;
        };
        match state {
            SkinState::Press => self.skin_image(normal, [0.72, 0.72, 0.72, 1.0], r, bias, out),
            SkinState::Hover | SkinState::Selected => {
                let drawn = self.skin_image(normal, [1.0; 4], r, bias, out);
                if drawn {
                    let glow = if state == SkinState::Hover {
                        [1.0, 1.0, 1.0, 0.14]
                    } else {
                        [1.0, 0.85, 0.35, 0.22]
                    };
                    rect(r.grow(-self.scale()), glow, bias + DEPTH_LAYER * 0.25, out);
                }
                drawn
            }
            SkinState::Normal => self.skin_image(normal, [1.0; 4], r, bias, out),
        }
    }

    /// 스킨 막대 — 빈 바탕(`normal`), 값만큼 자른 채움(`fill`, 안쪽 여백 `fill_inset`), 덮는 테두리(`frame`).
    /// 채움 그림이 없으면 막대 색 사각형으로 채운다.
    fn skinned_bar(
        &self,
        skin: &crate::ui_skin::Skin,
        t: f32,
        color: [f32; 4],
        r: Rect,
        bias: &dyn Fn(f32) -> f32,
        out: &mut Vec<RenderCommand>,
    ) {
        let s = self.scale();
        if let Some(back) = &skin.normal {
            self.skin_image(back, [1.0; 4], r, bias(BIAS_BACK), out);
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
            .is_some_and(|f| self.skin_image_cropped(f, t, tint, inner, bias(BIAS_FILL), out));
        if !drawn && t > 0.0 {
            rect(inner.fraction(t), color, bias(BIAS_FILL), out);
        }
        if let Some(frame) = &skin.frame {
            self.skin_image(frame, [1.0; 4], r, bias(BIAS_SHADE), out);
        }
    }

    /// 목록 줄 바탕 — 줄 스킨에 그 상태 그림이 있을 때만 (없는 상태는 `hover` 로 대신한다).
    fn row_skin(
        &self,
        skin: &crate::ui_skin::Skin,
        state: SkinState,
        r: Rect,
        bias: f32,
        out: &mut Vec<RenderCommand>,
    ) -> bool {
        let img = match state {
            SkinState::Press => skin.press.as_ref().or(skin.hover.as_ref()),
            SkinState::Selected => skin.selected.as_ref().or(skin.hover.as_ref()),
            _ => skin.hover.as_ref(),
        };
        let tint = if state == SkinState::Press && skin.press.is_none() {
            [0.75, 0.75, 0.75, 1.0]
        } else {
            [1.0; 4]
        };
        img.is_some_and(|img| self.skin_image(img, tint, r, bias, out))
    }

    /// 그림 위젯 하나 — 늘여 그리거나(`border == 0`) 9-slice 로.
    /// 그림이 없거나 `region` 이 그림 밖이면 빈 칸 테두리만 그린다 (자리는 보이게).
    #[allow(clippy::too_many_arguments)]
    fn image(
        &self,
        path: &str,
        region: Option<(u32, u32, u32, u32)>,
        border: u32,
        tint: [f32; 4],
        r: Rect,
        bias: f32,
        out: &mut Vec<RenderCommand>,
    ) {
        let Some(Ok((texture, size))) = self.images.get(path) else {
            outline(r, MISSING, bias, self.scale(), out);
            return;
        };
        let (x, y, w, h) = region.unwrap_or((0, 0, size.0, size.1));
        if x + w > size.0 || y + h > size.1 {
            outline(r, MISSING, bias, self.scale(), out);
            return;
        }
        if border > 0 && border * 2 < w.min(h) {
            let p = PanelUv {
                rect: (x as f32, y as f32, w as f32, h as f32),
                border: border as f32,
                image: (size.0 as f32, size.1 as f32),
            };
            self.nine_slice(p, *texture, tint, r, bias, out);
            return;
        }
        out.push(RenderCommand::DrawRect {
            center: r.center(),
            size: r.size(),
            rotation: 0.0,
            z: 0.0,
            depth_bias: bias,
            color: tint,
            uv: UvRect::from_pixels(x, y, w, h, *size),
            texture: *texture,
        });
    }

    /// 창 그림을 아홉 조각으로 늘린다 — 모서리는 그대로, 변은 한 방향으로, 가운데만 양방향으로.
    fn nine_slice(
        &self,
        p: PanelUv,
        texture: TextureId,
        color: [f32; 4],
        r: Rect,
        bias: f32,
        out: &mut Vec<RenderCommand>,
    ) {
        self.nine_slice_edge(p, p.border * self.scale(), texture, color, r, bias, out);
    }

    /// [`nine_slice`](Self::nine_slice) — 가장자리를 화면에 `b` 픽셀로 (그림 픽셀과 다를 때).
    #[allow(clippy::too_many_arguments)]
    fn nine_slice_edge(
        &self,
        p: PanelUv,
        b: f32,
        texture: TextureId,
        color: [f32; 4],
        r: Rect,
        bias: f32,
        out: &mut Vec<RenderCommand>,
    ) {
        let (x, y, w, h) = (r.x, r.y, r.w, r.h);
        // 위젯이 가장자리 둘보다 작으면 가장자리를 줄인다 (모서리가 겹쳐 뒤집히지 않게)
        let b = b.min(w * 0.5).min(h * 0.5).max(0.0);
        let (px, py, pw, ph) = p.rect;
        let bs = p.border;
        // (화면 조각, 그림 조각) 을 가로·세로로 셋씩.
        let cols = [
            (x, b, px, bs),
            (x + b, w - b * 2.0, px + bs, pw - bs * 2.0),
            (x + w - b, b, px + pw - bs, bs),
        ];
        let rows = [
            (y, b, py, bs),
            (y + b, h - b * 2.0, py + bs, ph - bs * 2.0),
            (y + h - b, b, py + ph - bs, bs),
        ];
        for &(sy, sh, ty, th) in &rows {
            for &(sx, sw, tx, tw) in &cols {
                out.push(RenderCommand::DrawRect {
                    center: Vec2::new(sx + sw * 0.5, sy + sh * 0.5),
                    size: Vec2::new(sw, sh),
                    rotation: 0.0,
                    z: 0.0,
                    depth_bias: bias,
                    color,
                    uv: UvRect {
                        min: Vec2::new(tx / p.image.0, ty / p.image.1),
                        max: Vec2::new((tx + tw) / p.image.0, (ty + th) / p.image.1),
                    },
                    texture,
                });
            }
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 파일 읽기·쓰기
// ─────────────────────────────────────────────────────────────────────────────

/// `ui/` 의 화면을 전부 읽는다. 디스크가 우선이고, 없는 것은 내장본으로 채운다.
/// 읽다 실패한 파일은 경고로 남기고 그 화면만 빠진다.
fn load_screens(warnings: &mut Vec<String>) -> BTreeMap<String, ScreenFile> {
    let mut out = BTreeMap::new();
    for (id, text) in EMBEDDED_SCREENS {
        match Screens::read_screen(text) {
            Ok(screen) => {
                out.insert((*id).to_owned(), screen);
            }
            // 내장본이 깨진 것은 빌드 실수다 — 테스트가 막지만 조용히 넘기지는 않는다.
            Err(e) => warnings.push(format!("내장 화면 '{id}': {e}")),
        }
    }
    // 재사용 부품 — ui/parts/<이름>.ui.ron 을 "parts/<이름>" 으로
    if let Ok(dir) = std::fs::read_dir(Path::new(SCREEN_DIR).join(PARTS_DIR)) {
        let mut paths: Vec<PathBuf> = dir.flatten().map(|e| e.path()).collect();
        paths.sort();
        for path in paths {
            let Some(id) = screen_id(&path) else { continue };
            match std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|t| Screens::read_screen(&t))
            {
                Ok(part) => {
                    out.insert(format!("{PARTS_DIR}/{id}"), part);
                }
                Err(e) => warnings.push(format!("{}: {e}", path.display())),
            }
        }
    }
    let Ok(dir) = std::fs::read_dir(SCREEN_DIR) else {
        return out; // 폴더가 없으면 내장본만 쓴다
    };
    let mut paths: Vec<PathBuf> = dir
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(SCREEN_EXT))
        })
        .collect();
    paths.sort(); // 실행마다 같은 순서
    for path in paths {
        let Some(id) = screen_id(&path) else { continue };
        match std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|t| Screens::read_screen(&t))
        {
            Ok(screen) => {
                out.insert(id, screen);
            }
            Err(e) => warnings.push(format!("{}: {e}", path.display())),
        }
    }
    out
}

/// 폰트 파일을 찾는다 — 후보를 앞에서부터, 비어 있으면 OS 별 기본 목록에서.
///
/// 에디터의 egui 폰트 탐지와 **같은 목록**을 쓴다 (`NEXUS_UI_FONT` 도 통한다) —
/// 두 곳이 다른 폰트를 쓰면 에디터와 게임 화면의 글자가 달라 보인다.
fn find_font(candidates: &[String]) -> Option<(String, Vec<u8>)> {
    let env = std::env::var("NEXUS_UI_FONT").ok();
    let paths = env
        .iter()
        .map(String::as_str)
        .chain(candidates.iter().map(String::as_str))
        .chain(crate::ui::KOREAN_FONT_CANDIDATES.iter().copied());
    for path in paths {
        if let Ok(bytes) = std::fs::read(path) {
            return Some((path.to_owned(), bytes));
        }
    }
    eprintln!("UI 글자 폰트를 찾지 못했습니다 — 비트맵 폰트로 그립니다 (한글은 보이지 않습니다)");
    None
}

/// `ui/hud.ui.ron` → `"hud"`.
fn screen_id(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    Some(name.strip_suffix(SCREEN_EXT)?.to_ascii_lowercase())
}

/// 화면 번호 → 파일 경로. 이름은 **소문자**로 고정한다 (ext4 는 대소문자를 구분한다).
pub(crate) fn screen_path(id: &str) -> PathBuf {
    Path::new(SCREEN_DIR).join(format!("{}{SCREEN_EXT}", id.to_ascii_lowercase()))
}

/// 실행 파일에 내장된 화면인가 — 디스크 파일을 지워도 내장본으로 되살아나므로
/// 지우거나 이름을 바꾸지 않는다 (P9 파일 작업).
pub(crate) fn is_builtin(id: &str) -> bool {
    EMBEDDED_SCREENS.iter().any(|(i, _)| *i == id)
}

/// 화면 번호로 쓸 수 있는 이름인가 — 파일 이름이 되므로 경로 문자를 막는다.
pub(crate) fn valid_screen_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 40
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

/// 화면을 RON 문자열로 — 편집기가 저장할 때 쓴다. 줄바꿈은 LF 고정.
///
/// 화면 파일은 편집기가 소유하므로 **통째로 다시 쓴다** — 그래서 손으로 쓴 주석은 남지 않는다
/// (머리 주석만 늘 새로 붙는다). 테마 파일은 반대로 `scale` 줄만 갈아 끼운다.
pub(crate) fn to_ron(screen: &ScreenFile) -> String {
    let config = ron::ser::PrettyConfig::new()
        .new_line("\n")
        .indentor("    ")
        .struct_names(false)
        .depth_limit(64);
    let body = ron::ser::to_string_pretty(screen, config).expect("화면 직렬화 실패");
    let header = "\
// 화면(UI) 한 장 — 위젯 트리. **에디터의 위젯 편집기가 이 파일을 다시 써낸다.**
// 메뉴 UI → 위젯 편집기. 저장하면 이 파일이 통째로 다시 쓰이므로 주석은 남지 않는다.
//
// pos·size 는 UI 픽셀(테마의 scale 을 곱하기 전)이고, anchor 기준점에서 오른쪽·아래가 +다.
// 글자 문구에 쓸 수 있는 값: {hp} {max_hp} {mp} {max_mp} {level} {exp} {exp_to_next} {loading}(로딩 %) {revive}(부활까지 초) {class}(직업) {gold}(기본 재화) {attack} {defense} {clock}(월드 시각)
// NPC 창(R4b): {npc_name} {npc_profile}(인사말) {npc_page}(지금 쪽) — Paragraph 는 폭에 맞춰 줄을 바꾸고, List 는 NPC 창의 목록 줄이다.
// 인벤토리·제작·새 게임: {bag_tab}(보고 있는 가방) {recipe_name} {recipe_info}(제작 창의 고른 레시피) {faction_name} {race_name} {race_description}(진영·종족 고르기)
// 스킬창·특성창: {skill_name} {skill_info} {trait_name} {trait_info} (칸 격자에서 고른 것) — ItemGrid 의 source 로 보유 스킬·특성·장착 칸을 본다.
// HUD: {player_name} {zone_name}(레벨 이름) {target_name} {target_level} {target_hp} {target_max_hp}(고른 대상) — show: Target 은 대상이 있을 때만, Minimap·List(source: Log) 도 있다. 색은 위젯 style 로 덮어쓴다.
// Image 위젯의 path 는 작업 디렉터리 기준 PNG (소문자·'/'), region 은 그림의 픽셀 사각형이다.
";
    format!("{header}{body}\n")
}

/// 테마 파일의 `scale:` 줄만 갈아 끼운다 — 손으로 쓴 주석(폰트 구간 설명)을 지키려고.
/// 줄을 찾지 못하면 오류다 (그때는 부르는 쪽이 알린다).
pub(crate) fn patch_scale(text: &str, scale: u32) -> Result<String, String> {
    let mut out = Vec::with_capacity(text.lines().count());
    let mut found = false;
    for line in text.lines() {
        if !found && line.trim_start().starts_with("scale:") {
            let pad = " ".repeat(line.len() - line.trim_start().len());
            out.push(format!("{pad}scale: {},", scale.max(1)));
            found = true;
            continue;
        }
        out.push(line.to_owned());
    }
    if !found {
        return Err(String::from("scale 줄을 찾지 못함"));
    }
    let mut text = out.join("\n");
    text.push('\n');
    Ok(text)
}

/// 캐릭터 미리보기 (C3) — 네 방향을 가로로, 칸에 맞는 가장 큰 정수 배율로 가운데에.
/// 층은 앞뒤 순으로 오므로 뒤에 낸 것이 앞에 오도록 깊이를 조금씩 민다 (월드의 `PART_DEPTH_STEP` 과 같은 뜻).
fn character_preview(look: &LookView, r: Rect, bias: f32, out: &mut Vec<RenderCommand>) {
    if !look.meshes.is_empty() {
        mesh_preview(look, r, out);
        return;
    }
    let (cw, ch) = (look.cell.0.max(1) as f32, look.cell.1.max(1) as f32);
    let n = look.views.len().max(1) as f32;
    let gap = 0.25;
    let scale = (r.w / (n * cw * (1.0 + gap)))
        .min(r.h / ch)
        .floor()
        .max(1.0);
    let (w, h) = (cw * scale, ch * scale);
    let step = w * (1.0 + gap);
    let total = step * n - w * gap;
    let x0 = (r.x + (r.w - total) * 0.5).round();
    let y = (r.y + (r.h - h) * 0.5).round();
    for (i, (uv, layers)) in look.views.iter().enumerate() {
        let center = Vec2::new(x0 + i as f32 * step + w * 0.5, y + h * 0.5);
        for (k, (texture, tint)) in layers.iter().enumerate() {
            out.push(RenderCommand::DrawRect {
                center,
                size: Vec2::new(w, h),
                rotation: 0.0,
                z: 0.0,
                depth_bias: bias + k as f32 * crate::sprites::PART_DEPTH_STEP,
                color: *tint,
                uv: *uv,
                texture: *texture,
            });
        }
    }
}

/// 3D 캐릭터 미리보기 — 방향마다 칸을 나눠, 살짝 내려다보는 정면 카메라로 화면 좌표 메쉬를 그린다.
fn mesh_preview(look: &LookView, r: Rect, out: &mut Vec<RenderCommand>) {
    let headings: &[f32] = if look.headings.is_empty() {
        &[0.0]
    } else {
        &look.headings
    };
    let n = headings.len() as f32;
    let w = r.w / n;
    let k = (r.h * 0.86 / look.height.max(0.1)).min(w * 0.9 / (look.height.max(0.1) * 0.6));
    for (i, &heading) in headings.iter().enumerate() {
        let feet = Vec2::new(r.x + w * (i as f32 + 0.5), r.y + r.h * 0.95);
        let transform = preview_transform(feet, k, heading);
        for &(mesh, dye) in &look.meshes {
            out.push(RenderCommand::DrawMesh {
                mesh,
                transform,
                tint: [1.0; 4],
                joints: look.joints,
                dye,
            });
        }
    }
}

/// 모델(Z-up, 정면 +X) → 화면 픽셀(x 오른쪽·y 아래·z 보는 쪽 +). 모델을 `heading` 만큼 돌린 뒤
/// 정면에서 조금 내려다본다(고도 15°). `feet` = 발밑이 놓일 픽셀, `k` = 1m 의 픽셀 수.
fn preview_transform(feet: Vec2, k: f32, heading: f32) -> nexus_core::Mat4 {
    use nexus_core::{Mat4, Vec3, Vec4};
    let pitch = 15_f32.to_radians();
    let (s, c) = pitch.sin_cos();
    // 보는 사람 기준 축 (모델 공간): 오른쪽 = +Y, 위 = 기울인 +Z, 보는 쪽 = 기울인 +X
    let right = Vec3::Y;
    let up = Vec3::new(-s, 0.0, c);
    let toward = Vec3::new(c, 0.0, s);
    // 행 = (k·오른쪽, -k·위, k·보는 쪽) — 열 우선 행렬로 옮긴다
    let rows = Mat4::from_cols(
        Vec4::new(k * right.x, -k * up.x, k * toward.x, 0.0),
        Vec4::new(k * right.y, -k * up.y, k * toward.y, 0.0),
        Vec4::new(k * right.z, -k * up.z, k * toward.z, 0.0),
        Vec4::new(feet.x, feet.y, 0.0, 1.0),
    );
    rows * Mat4::from_rotation_z(heading)
}

/// `{hp}` 같은 이름을 값으로 바꾼다. 없는 이름은 그대로 남긴다 — 읽을 때 이미 거부했다.
fn fill(format: &str, v: &Values) -> String {
    let mut out = format.to_owned();
    for (name, value) in [
        ("hp", v.hp),
        ("max_hp", v.max_hp),
        ("mp", v.mp),
        ("max_mp", v.max_mp),
        ("level", v.level),
        ("exp", v.exp),
        ("exp_to_next", v.exp_to_next),
        ("loading", loading_percent(v.loading)),
    ] {
        out = out.replace(&format!("{{{name}}}"), &value.to_string());
    }
    // 남은 초는 소수 한 자리 — 정수로 내리면 "0초 뒤" 가 1초 가까이 보인다.
    let revive = v
        .revive_in
        .map_or(String::new(), |s| format!("{:.1}", s.max(0.0)));
    out = out
        .replace("{revive}", &revive)
        .replace("{class}", &v.class)
        .replace("{player_name}", &v.player_name)
        .replace("{zone_name}", &v.zone_name)
        .replace(
            "{target_name}",
            v.target.as_ref().map_or("", |t| t.name.as_str()),
        )
        .replace(
            "{target_level}",
            &v.target
                .as_ref()
                .map_or(String::new(), |t| t.level.to_string()),
        )
        .replace(
            "{target_hp}",
            &v.target
                .as_ref()
                .map_or(String::new(), |t| t.hp.to_string()),
        )
        .replace(
            "{target_max_hp}",
            &v.target
                .as_ref()
                .map_or(String::new(), |t| t.max_hp.to_string()),
        )
        .replace("{gold}", &v.gold.to_string())
        .replace("{attack}", &v.attack.to_string())
        .replace("{defense}", &v.defense.to_string())
        .replace("{clock}", &v.clock)
        .replace("{npc_name}", v.npc.as_ref().map_or("", |n| n.name.as_str()))
        .replace(
            "{npc_profile}",
            v.npc.as_ref().map_or("", |n| n.profile.as_str()),
        )
        .replace("{npc_page}", v.npc.as_ref().map_or("", |n| n.page.as_str()))
        .replace("{bag_tab}", v.bag.tab.label())
        .replace("{faction_name}", &v.creation.faction)
        .replace("{race_name}", &v.creation.race)
        .replace("{race_description}", &v.creation.description)
        .replace(
            "{recipe_name}",
            v.recipe.as_ref().map_or("", |r| r.name.as_str()),
        )
        .replace(
            "{recipe_info}",
            v.recipe.as_ref().map_or("", |r| r.info.as_str()),
        )
        .replace("{skill_name}", &v.picked.skill_name)
        .replace("{skill_info}", &v.picked.skill_info)
        .replace("{trait_name}", &v.picked.trait_name)
        .replace("{trait_info}", &v.picked.trait_info);
    // 캐릭터 만들기 (C3) — 창이 없으면 빈 글자.
    for name in crate::appearance::placeholder_names() {
        let key = format!("{{{name}}}");
        if !out.contains(&key) {
            continue;
        }
        let value = v
            .look
            .as_ref()
            .and_then(|l| l.texts.iter().find(|(n, _)| *n == name))
            .map_or("", |(_, t)| t.as_str());
        out = out.replace(&key, value);
    }
    out
}

/// 위젯 트리 검사 — 빈 이름, 이름 중복(트리 전체), 없는 값 이름, 0 크기, 너무 깊은 트리.
fn check_widgets<'a>(
    widgets: &'a [Widget],
    depth: usize,
    seen: &mut Vec<&'a str>,
) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Err(format!("위젯 트리가 {MAX_DEPTH} 단계보다 깊음"));
    }
    for w in widgets {
        if w.id.trim().is_empty() {
            return Err(String::from("위젯 이름이 비어 있음"));
        }
        if seen.contains(&w.id.as_str()) {
            return Err(format!("위젯 이름 '{}' 이 두 번 나옴", w.id));
        }
        seen.push(&w.id);
        if let Some((sw, sh)) = w.size
            && (sw == 0 || sh == 0)
        {
            return Err(format!("'{}': 크기가 0", w.id));
        }
        match &w.kind {
            WidgetKind::Bar { .. } => {
                if w.size.is_none() {
                    return Err(format!("'{}': 막대는 size 가 필요함", w.id));
                }
            }
            WidgetKind::Text { format } | WidgetKind::Paragraph { format } => {
                check_format(&w.id, format)?;
            }
            WidgetKind::List { row_height, .. } => {
                if *row_height == 0 {
                    return Err(format!("'{}': 줄 높이가 0", w.id));
                }
            }
            WidgetKind::Button { label, action } => {
                if label.trim().is_empty() {
                    return Err(format!("'{}': 버튼 글자가 비어 있음", w.id));
                }
                if let Action::OpenScreen(target) | Action::OpenLevel(target) = action
                    && target.trim().is_empty()
                {
                    return Err(format!("'{}': {} 대상이 비어 있음", w.id, action.label()));
                }
                if let Action::Skill(key) = action
                    && !(1..=9).contains(key)
                {
                    return Err(format!("'{}': 스킬 번호는 1~9", w.id));
                }
                if let Action::NewGame { class, level } | Action::Customize { class, level } =
                    action
                    && (*class == 0 || level.trim().is_empty())
                {
                    return Err(format!(
                        "'{}': 새 게임은 직업 번호(1 이상)와 레벨이 있어야 함",
                        w.id
                    ));
                }
                if let Action::Look { part, .. } = action
                    && !crate::appearance::look_target_ok(part)
                {
                    return Err(format!(
                        "'{}': 외형 고르기 '{part}' — template·skin·random·분류(hair…)·분류_color·feature_color",
                        w.id
                    ));
                }
                if let Action::Script { path, call } = action {
                    if !crate::game_data::script_path_ok(path) {
                        return Err(format!(
                            "'{}': 스크립트 경로 '{path}' — data/ 기준, 소문자, '/' 구분, .rhai",
                            w.id
                        ));
                    }
                    if !is_identifier(call) {
                        return Err(format!(
                            "'{}': 스크립트 함수 이름 '{call}' 이 올바르지 않음",
                            w.id
                        ));
                    }
                }
            }
            WidgetKind::Items { columns } => {
                if *columns == 0 {
                    return Err(format!("'{}': 칸 수가 0", w.id));
                }
            }
            WidgetKind::ItemGrid { columns, rows, .. } => {
                if *columns == 0 || *rows == 0 {
                    return Err(format!("'{}': 칸 격자의 열·줄 수가 0", w.id));
                }
            }
            WidgetKind::Image {
                path, region, tint, ..
            } => {
                check_image_path(path).map_err(|e| format!("'{}': {e}", w.id))?;
                if let Some((_, _, rw, rh)) = region
                    && (*rw == 0 || *rh == 0)
                {
                    return Err(format!("'{}': region 크기가 0", w.id));
                }
                let t = [tint.0, tint.1, tint.2, tint.3];
                if t.iter().any(|c| !(0.0..=1.0).contains(c)) {
                    return Err(format!("'{}': tint 는 0~1", w.id));
                }
            }
            WidgetKind::Fill { color } => {
                let c = [color.0, color.1, color.2, color.3];
                if c.iter().any(|c| !(0.0..=1.0).contains(c)) {
                    return Err(format!("'{}': color 는 0~1", w.id));
                }
            }
            WidgetKind::Panel { .. }
            | WidgetKind::Skills
            | WidgetKind::Buffs
            | WidgetKind::CharacterPreview
            | WidgetKind::EquipSlot { .. }
            | WidgetKind::PlayerPreview
            | WidgetKind::RecipeIcon
            | WidgetKind::PickedIcon { .. } => {}
            WidgetKind::Minimap { range } => {
                if range.is_nan() || *range <= 0.0 {
                    return Err(format!("'{}': 미니맵 range 는 0 보다 커야 함", w.id));
                }
            }
            WidgetKind::Part { screen } => {
                if !screen.starts_with(&format!("{PARTS_DIR}/")) {
                    return Err(format!(
                        "'{}': 부품은 \"{PARTS_DIR}/<이름>\" (ui/{PARTS_DIR}/<이름>.ui.ron) 이어야 함",
                        w.id
                    ));
                }
            }
        }
        check_widgets(&w.children, depth + 1, seen)?;
    }
    Ok(())
}

/// 스크립트 함수 이름 — 영문·숫자·`_`, 숫자로 시작하지 않는다 (Rhai 식별자의 안전한 부분집합).
fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn check_format(id: &str, format: &str) -> Result<(), String> {
    for name in placeholder_names(format) {
        if !PLACEHOLDERS.contains(&name.as_str()) {
            return Err(format!(
                "'{id}': 알 수 없는 값 이름 {{{name}}} — 쓸 수 있는 것: {}",
                PLACEHOLDERS.join(", ")
            ));
        }
    }
    Ok(())
}

/// 문구에서 `{이름}` 을 뽑는다.
pub(crate) fn placeholder_names(format: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = format;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        match after.find('}') {
            Some(close) => {
                names.push(after[..close].to_owned());
                rest = &after[close + 1..];
            }
            None => break,
        }
    }
    names
}

/// 그림 경로 규칙 — 에셋·스크립트와 같다 (리눅스에서 "파일 없음" 이 되는 것을 미리 막는다).
pub(crate) fn check_image_path(path: &str) -> Result<(), String> {
    if path.is_empty()
        || path != path.to_ascii_lowercase()
        || path.contains('\\')
        || path.starts_with('/')
        || path.contains(':')
        || !path.ends_with(".png")
    {
        return Err(format!(
            "그림 '{path}' — 소문자·'/'·'.png' 로 끝나는 상대 경로여야 함"
        ));
    }
    Ok(())
}

/// 로딩 진행을 백분율로 — `{loading}` 값.
fn loading_percent((done, total): (u32, u32)) -> u32 {
    (ratio(done, total) * 100.0).round() as u32
}

/// 단색 사각형 — 화면 좌표, `(x, y)` 는 왼쪽 위.
fn rect(r: Rect, color: [f32; 4], bias: f32, out: &mut Vec<RenderCommand>) {
    out.push(RenderCommand::DrawRect {
        center: r.center(),
        size: r.size(),
        rotation: 0.0,
        z: 0.0,
        depth_bias: bias,
        color,
        uv: UvRect::FULL,
        texture: TextureId::WHITE,
    });
}

/// 네 변만 — 테두리.
fn outline(r: Rect, color: [f32; 4], bias: f32, thick: f32, out: &mut Vec<RenderCommand>) {
    let t = thick.max(1.0);
    for side in [
        Rect::new(r.x, r.y, r.w, t),
        Rect::new(r.x, r.y + r.h - t, r.w, t),
        Rect::new(r.x, r.y, t, r.h),
        Rect::new(r.x + r.w - t, r.y, t, r.h),
    ] {
        rect(side, color, bias, out);
    }
}

/// 0 나눗셈 없는 비율.
fn ratio(value: u32, max: u32) -> f32 {
    if max == 0 {
        0.0
    } else {
        (value as f32 / max as f32).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 시험 프로젝트 테마가 가리키는 폰트 그림의 크기 (px) — 받아온 팩의 `font.png`.
    /// 자리 계산은 그림 크기만 쓰므로 그림 없이도 돈다 (엔진 시험은 애셋에 기대지 않는다).
    const FONT_IMAGE_SIZE: (u32, u32) = (240, 144);

    /// 데모의 실제 폰트 그림 — 그림이 있을 때만 (`fixture::demo_assets`).
    fn font_image(demo: &Path) -> Image {
        let theme = Screens::read_theme(crate::fixture::text("data/ui.ron")).unwrap();
        let bytes = std::fs::read(demo.join(&theme.font.image)).expect("폰트 그림을 열 수 없다");
        Image::decode_png(&bytes).unwrap()
    }

    /// 그림 없이 자리 계산만 하는 화면 — 배율 2, 글자는 8×16.
    fn measured() -> Screens {
        let theme = Screens::read_theme(crate::fixture::text("data/ui.ron")).unwrap();
        let (font, panel) = Screens::build_font(&theme, FONT_IMAGE_SIZE).unwrap();
        Screens {
            font: Some(font),
            texture: TextureId::WHITE,
            // 테스트는 비트맵 폰트로 잰다 — 시스템 폰트는 머신마다 달라 값이 흔들린다.
            text: None,
            panel: Some(panel),
            theme: Some(theme),
            screens: BTreeMap::new(),
            images: BTreeMap::new(),
            extra_chars: BTreeSet::new(),
            icon_paths: BTreeSet::new(),
        }
    }

    fn text(id: &str, anchor: Anchor, pos: (i32, i32)) -> Widget {
        Widget {
            anchor,
            pos,
            ..Widget::new(
                id,
                WidgetKind::Text {
                    format: String::from("HP"),
                },
            )
        }
    }

    /// 비트맵 폰트는 **시스템 폰트를 못 찾았을 때의 폴백**이다. 그때도 영문·숫자는
    /// 보여야 하므로, 화면 문구의 ASCII 글자가 폰트에 다 있는지 본다.
    /// (한글은 비트맵 폰트에 없다 — 시스템 폰트가 있어야 나온다.)
    #[test]
    fn the_embedded_theme_fits_the_font_image() {
        let Some(demo) = crate::fixture::demo_assets("the_embedded_theme_fits_the_font_image")
        else {
            return;
        };
        let image = font_image(&demo);
        assert_eq!(
            (image.width(), image.height()),
            FONT_IMAGE_SIZE,
            "시험의 폰트 그림 크기를 그림에 맞출 것"
        );
        let theme = Screens::read_theme(crate::fixture::text("data/ui.ron")).unwrap();
        let (font, _) = Screens::build_font(&theme, (image.width(), image.height())).unwrap();
        for (id, text) in crate::fixture::files("ui", ".ui.ron") {
            let screen = Screens::read_screen(text).unwrap_or_else(|e| panic!("{id}: {e}"));
            let mut stack: Vec<&Widget> = screen.widgets.iter().collect();
            while let Some(w) = stack.pop() {
                stack.extend(w.children.iter());
                let s = match &w.kind {
                    WidgetKind::Text { format } => format.clone(),
                    WidgetKind::Button { label, .. } => label.clone(),
                    _ => continue,
                };
                for c in s.chars().filter(|c| *c != ' ' && !"{}".contains(*c)) {
                    // 값 이름의 글자(소문자)와 한글은 건너뛴다 — 값 이름은 그려지지 않고,
                    // 한글은 시스템 폰트가 그린다.
                    if c.is_ascii_lowercase() || c == '_' || !c.is_ascii() {
                        continue;
                    }
                    assert!(
                        font.glyph(c).is_some(),
                        "화면 '{id}' 의 '{c}' 글자가 폰트에 없다"
                    );
                }
            }
        }
    }

    #[test]
    fn every_embedded_screen_loads() {
        for (id, text) in crate::fixture::files("ui", ".ui.ron") {
            Screens::read_screen(text).unwrap_or_else(|e| panic!("내장 화면 '{id}': {e}"));
        }
    }

    /// 저장소의 화면 파일은 **편집기가 저장하는 모양 그대로**여야 한다 — 열어서 그냥 저장만
    /// 해도 바이트가 달라지면 diff 가 지저분해진다 (존 샘플 파일과 같은 규칙).
    #[test]
    fn shipped_screens_are_already_in_editor_format() {
        for (id, text) in crate::fixture::files("ui", ".ui.ron") {
            let screen = Screens::read_screen(text).unwrap();
            assert_eq!(
                to_ron(&screen),
                *text,
                "ui/{id}.ui.ron 을 편집기로 저장하면 바이트가 바뀐다 — \
                 `cargo test -p world-editor -- --ignored regenerate_shipped_screens` 로 갱신하라"
            );
        }
    }

    #[test]
    #[ignore = "저장소의 화면 파일을 덮어쓴다 — 필요할 때만 직접 실행"]
    fn regenerate_shipped_screens() {
        let root = crate::fixture::root();
        for (id, text) in crate::fixture::files("ui", ".ui.ron") {
            let screen = Screens::read_screen(text).unwrap();
            let path = root.join(screen_path(id));
            std::fs::write(&path, to_ron(&screen)).unwrap();
            println!("{} 갱신", path.display());
        }
    }

    #[test]
    fn a_bad_screen_says_why() {
        let cases = [
            ("(version: 9, name: \"x\", widgets: [])", "형식"),
            ("(version: 1, name: \" \", widgets: [])", "이름이 비어"),
            ("(version: 1, name: \"x\", widget: [])", "읽을 수 없음"),
            (
                "(version: 1, name: \"x\", widgets: [(id: \"\", anchor: TopLeft, pos: (0,0), kind: Panel(frame: false))])",
                "이름이 비어",
            ),
            (
                "(version: 1, name: \"x\", widgets: [(id: \"a\", anchor: TopLeft, pos: (0,0), kind: Bar(source: Hp, color: (1.0,0.0,0.0)))])",
                "size 가 필요",
            ),
            (
                "(version: 1, name: \"x\", widgets: [(id: \"a\", anchor: TopLeft, pos: (0,0), kind: Items(columns: 0))])",
                "칸 수가 0",
            ),
            (
                "(version: 1, name: \"x\", widgets: [(id: \"a\", anchor: TopLeft, pos: (0,0), kind: Button(label: \"b\", action: Script(path: \"Scripts/UI.rhai\", call: \"go\")))])",
                "스크립트 경로",
            ),
            (
                "(version: 1, name: \"x\", widgets: [(id: \"a\", anchor: TopLeft, pos: (0,0), kind: Button(label: \"b\", action: Script(path: \"scripts/ui.rhai\", call: \"마시기()\")))])",
                "함수 이름",
            ),
        ];
        for (text, want) in cases {
            let err = Screens::read_screen(text).expect_err(text);
            assert!(err.contains(want), "'{err}' 에 '{want}' 가 없다");
        }
    }

    #[test]
    fn duplicate_ids_anywhere_in_the_tree_are_refused() {
        let mut screen = ScreenFile::new("x");
        let mut parent = Widget::new("panel", WidgetKind::Panel { frame: false });
        parent.children.push(text("same", Anchor::TopLeft, (0, 0)));
        screen.widgets.push(parent);
        screen.widgets.push(text("same", Anchor::TopLeft, (0, 0)));
        let err = Screens::read_screen(&to_ron(&screen)).expect_err("같은 이름");
        assert!(err.contains("두 번"), "{err}");
    }

    #[test]
    fn unknown_value_names_are_refused() {
        let mut screen = ScreenFile::new("x");
        screen.widgets.push(Widget::new(
            "t",
            WidgetKind::Text {
                format: String::from("HP {hitpoints}"),
            },
        ));
        let err = Screens::read_screen(&to_ron(&screen)).expect_err("없는 값 이름");
        assert!(err.contains("hitpoints"), "{err}");
    }

    #[test]
    fn anchors_place_widgets_inside_their_parent() {
        let ui = measured();
        let values = Values::preview();
        let viewport = (800.0, 600.0);
        let mut screen = ScreenFile::new("x");
        // 부모: 가운데 200×100 패널. 자식: 오른쪽 아래 글자.
        let mut panel = Widget::new("panel", WidgetKind::Panel { frame: true });
        panel.anchor = Anchor::Center;
        panel.pos = (0, 0);
        panel.size = Some((100, 50)); // × 배율 2 = 200×100
        panel
            .children
            .push(text("child", Anchor::BottomRight, (-2, -3)));
        screen.widgets.push(panel);

        let laid = ui.layout(&screen, &values, viewport);
        assert_eq!(laid.len(), 2, "부모와 자식");
        let p = laid[0].rect;
        assert_eq!((p.x, p.y, p.w, p.h), (300.0, 250.0, 200.0, 100.0));

        let c = laid[1].rect;
        // 글자 "HP" = 8px × 2글자 × 배율 2 = 32, 높이 16 × 2 = 32.
        assert_eq!((c.w, c.h), (32.0, 32.0));
        // 부모의 오른쪽 아래 − 크기 + 오프셋(−2,−3) × 배율 2.
        assert_eq!(c.x, 300.0 + 200.0 - 32.0 - 4.0);
        assert_eq!(c.y, 250.0 + 100.0 - 32.0 - 6.0);
    }

    #[test]
    fn a_panel_without_a_size_fills_its_parent() {
        let ui = measured();
        let mut screen = ScreenFile::new("x");
        let mut root = Widget::new("root", WidgetKind::Panel { frame: false });
        root.size = None;
        root.anchor = Anchor::BottomRight; // 무시된다
        root.pos = (100, 100); // 무시된다
        root.children.push(text("child", Anchor::Center, (0, 0)));
        screen.widgets.push(root);

        let laid = ui.layout(&screen, &Values::preview(), (640.0, 480.0));
        assert_eq!(
            (
                laid[0].rect.x,
                laid[0].rect.y,
                laid[0].rect.w,
                laid[0].rect.h
            ),
            (0.0, 0.0, 640.0, 480.0)
        );
        // 자식은 화면 가운데.
        assert_eq!(laid[1].rect.center().x, 320.0);
    }

    #[test]
    fn hidden_widgets_take_their_children_with_them() {
        let ui = measured();
        let mut screen = ScreenFile::new("x");
        let mut window = Widget::new("window", WidgetKind::Panel { frame: true });
        window.show = Show::ItemsOpen;
        window.children.push(text("title", Anchor::TopLeft, (0, 0)));
        screen.widgets.push(window);

        let open = Values {
            show_items: true,
            ..Values::preview()
        };
        let shut = Values {
            show_items: false,
            ..Values::preview()
        };
        assert_eq!(ui.layout(&screen, &open, (800.0, 600.0)).len(), 2);
        assert!(
            ui.layout(&screen, &shut, (800.0, 600.0)).is_empty(),
            "숨으면 자식도 함께 숨는다"
        );
    }

    #[test]
    fn saving_and_reading_a_screen_round_trips() {
        let mut screen = ScreenFile::new("게임 화면");
        let mut window = Widget::new("window", WidgetKind::Panel { frame: true });
        window.show = Show::ItemsOpen;
        window
            .children
            .push(Widget::new("items", WidgetKind::Items { columns: 6 }));
        screen.widgets.push(window);
        screen.widgets.push(Widget {
            size: Some((110, 9)),
            ..Widget::new(
                "hp",
                WidgetKind::Bar {
                    source: BarSource::Hp,
                    color: (0.85, 0.25, 0.25),
                },
            )
        });
        screen.widgets.push(Widget::new(
            "start",
            WidgetKind::Button {
                label: String::from("START"),
                action: Action::OpenLevel(String::from("village")),
            },
        ));

        let text = to_ron(&screen);
        assert!(!text.contains('\r'), "줄바꿈은 LF 고정");
        assert_eq!(Screens::read_screen(&text).unwrap(), screen);
        // 두 번 써도 같은 바이트 — 저장을 반복해도 파일이 흔들리지 않는다.
        assert_eq!(to_ron(&Screens::read_screen(&text).unwrap()), text);
    }

    /// 테마 `style` (UI 1단계) — 기본값과 다른 칸만 적히고, 다시 읽으면 같다. 없으면 끝에 넣고, 있으면 갈아 끼운다.
    #[test]
    fn the_theme_style_block_round_trips_and_writes_only_changes() {
        let text = "// 주석\n(\n    version: 1,\n    // 배율\n    scale: 2,\n)\n";
        let mut style = Style {
            button_back: [0.2, 0.1, 0.05, 0.9],
            skill_cell: 32.0,
            ..Style::default()
        };
        let once = patch_style(text, &style).unwrap();
        assert!(once.contains("// 배율") && once.contains("style: ("));
        assert!(once.contains("button_back: (0.20, 0.10, 0.05, 0.90),"));
        assert!(once.contains("skill_cell: 32.00,"));
        assert!(!once.contains("text_dim"), "기본값인 칸은 적지 않는다");
        // 다시 읽기 — 적지 않은 칸은 기본값
        let read: Style = ron::from_str(&format!("({})", style.entries().join(" "))).unwrap();
        assert_eq!(read, style);
        // 한 번 더 바꾸면 블록이 하나로 갈아 끼워진다
        style.skill_cell = 40.0;
        let twice = patch_style(&once, &style).unwrap();
        assert_eq!(twice.matches("style:").count(), 1);
        assert!(twice.contains("skill_cell: 40.00,"));
        // 위젯 덮어쓰기는 켠 칸만
        let w = WidgetStyle {
            text: Some([1.0, 0.8, 0.2, 1.0]),
            ..WidgetStyle::default()
        };
        let applied = w.apply(style);
        assert_eq!(applied.text, [1.0, 0.8, 0.2, 1.0]);
        assert_eq!(applied.button_back, style.button_back);
    }

    #[test]
    fn the_theme_scale_line_is_patched_in_place() {
        let text = "\
// 주석은 남아야 한다
(
    version: 1,
    // 배율 설명
    scale: 2,
)
";
        let out = patch_scale(text, 3).unwrap();
        assert!(out.contains("// 주석은 남아야 한다"));
        assert!(out.contains("// 배율 설명"));
        assert!(out.contains("    scale: 3,"));
        assert!(!out.contains("scale: 2,"));
        assert!(
            patch_scale("(version: 1)\n", 2).is_err(),
            "줄이 없으면 오류"
        );
    }

    #[test]
    fn screen_ids_come_from_file_names_and_stay_lowercase() {
        assert_eq!(
            screen_id(Path::new("ui/main_menu.ui.ron")).as_deref(),
            Some("main_menu")
        );
        assert_eq!(screen_id(Path::new("ui/hud.ron")), None);
        assert_eq!(screen_path("HUD"), Path::new("ui/hud.ui.ron"));
        assert!(valid_screen_id("main_menu"));
        assert!(!valid_screen_id("메인"), "파일 이름이 되므로 영문만");
        assert!(!valid_screen_id("a/b"));
        assert!(!valid_screen_id(""));
    }

    /// 버튼 히트 테스트는 **그리기와 같은 자리**를 봐야 한다 — 어긋나면 눌러도 반응이 없다.
    #[test]
    fn each_hotbar_cell_is_a_skill_button() {
        let mut ui = measured();
        let mut screen = ScreenFile::new("HUD");
        screen.widgets.push(Widget {
            anchor: Anchor::BottomRight,
            pos: (-12, -12),
            ..Widget::new("skills", WidgetKind::Skills)
        });
        ui.set_screen("hud", screen.clone());
        let values = Values::preview(); // 칸 3개 (1·2·3)
        let viewport = (800.0, 600.0);
        let rect = ui
            .layout(&screen, &values, viewport)
            .into_iter()
            .find(|l| l.widget.id == "skills")
            .unwrap()
            .rect;
        let cells: Vec<(u32, Rect)> = ui.skill_cells(&values, rect).collect();
        assert_eq!(cells.len(), 3);
        for (key, cell) in cells {
            assert_eq!(
                ui.button_at("hud", &values, viewport, cell.center()),
                Some((format!("skills#{key}"), Action::Skill(key)))
            );
        }
        // 칸 사이 틈은 아무것도 아니다.
        let (_, first) = ui.skill_cells(&values, rect).next().unwrap();
        let gap = Vec2::new(first.x + first.w + 1.0, first.y + first.h * 0.5);
        assert_eq!(ui.button_at("hud", &values, viewport, gap), None);
    }

    /// 목록 위젯은 줄마다 버튼이다 (R4b) — 흐린 줄은 눌리지 않고, 위젯 밖으로 넘치는 줄은 없다.
    #[test]
    fn a_transition_fades_and_moves_what_the_screen_drew() {
        let rect = || RenderCommand::DrawRect {
            center: Vec2::new(100.0, 100.0),
            size: Vec2::new(20.0, 10.0),
            rotation: 0.0,
            z: 0.0,
            depth_bias: 0.0,
            color: [1.0; 4],
            uv: UvRect::FULL,
            texture: TextureId::WHITE,
        };
        let mut c = [rect()];
        apply_transition(TransitionKind::Slide, 0.0, (800.0, 600.0), &mut c);
        let RenderCommand::DrawRect { center, color, .. } = c[0] else {
            unreachable!()
        };
        assert_eq!(
            (center, color[3]),
            (Vec2::new(100.0, 140.0), 0.0),
            "처음엔 아래·투명"
        );
        let mut c = [rect()];
        apply_transition(TransitionKind::Pop, 1.0, (800.0, 600.0), &mut c);
        assert_eq!(c[0], rect(), "끝나면 그대로");
    }

    #[test]
    fn a_part_draws_its_screen_inside_and_its_buttons_work() {
        let mut ui = measured();
        let mut part = ScreenFile::new("확인 단추");
        part.widgets.push(Widget {
            size: Some((40, 16)),
            anchor: Anchor::Center,
            ..Widget::new(
                "ok",
                WidgetKind::Button {
                    label: String::from("확인"),
                    action: Action::Close,
                },
            )
        });
        ui.set_screen("parts/ok", part);
        let mut screen = ScreenFile::new("쓰는 곳");
        screen.widgets.push(Widget {
            pos: (200, 100),
            size: Some((80, 40)),
            ..Widget::new(
                "use",
                WidgetKind::Part {
                    screen: String::from("parts/ok"),
                },
            )
        });
        ui.set_screen("host", screen.clone());
        let values = Values::preview();
        let viewport = (800.0, 600.0);
        let laid = ui.layout(&screen, &values, viewport);
        let host = laid[0].rect;
        let ok = laid
            .iter()
            .find(|l| l.widget.id == "ok")
            .expect("부품 안의 단추")
            .rect;
        assert!(
            ok.x > host.x && ok.x + ok.w < host.x + host.w,
            "부품 사각형 안 가운데"
        );
        assert_eq!(
            ui.button_at("host", &values, viewport, ok.center()),
            Some((String::from("ok"), Action::Close))
        );
        // 원본을 바꾸면 쓰는 곳이 따라 바뀐다
        let mut part = ScreenFile::new("확인 단추");
        part.widgets.push(Widget::new(
            "ok2",
            WidgetKind::Text {
                format: String::from("바뀜"),
            },
        ));
        ui.set_screen("parts/ok", part);
        let laid = ui.layout(&screen, &values, viewport);
        assert!(laid.iter().any(|l| l.widget.id == "ok2"));
    }

    #[test]
    fn a_stack_lays_children_in_a_row_and_hidden_ones_take_no_room() {
        let ui = measured();
        let mut row = Widget {
            size: Some((300, 40)),
            stack: Some(Stack {
                dir: StackDir::Row,
                gap: 10,
                pad: 5,
                align: StackAlign::Center,
            }),
            ..Widget::new("row", WidgetKind::Panel { frame: false })
        };
        let child = |id: &str, show: Show| Widget {
            size: Some((50, 20)),
            show,
            anchor: Anchor::BottomRight, // 무시된다
            ..Widget::new(
                id,
                WidgetKind::Fill {
                    color: (1.0, 1.0, 1.0, 1.0),
                },
            )
        };
        row.children = vec![
            child("a", Show::Always),
            child("hidden", Show::Target), // 대상이 없으면 숨고 자리도 비운다
            child("b", Show::Always),
        ];
        let mut screen = ScreenFile::new("정렬");
        screen.widgets.push(row);
        let mut values = Values::preview();
        values.target = None;
        let laid = ui.layout(&screen, &values, (800.0, 600.0));
        let r = |id: &str| laid.iter().find(|l| l.widget.id == id).map(|l| l.rect);
        let s = ui.scale();
        let (a, b) = (r("a").unwrap(), r("b").unwrap());
        assert!(r("hidden").is_none());
        assert!((a.x - 5.0 * s).abs() < 0.01, "여백만큼 띄운다");
        assert!(
            (b.x - (a.x + a.w + 10.0 * s)).abs() < 0.01,
            "간격을 두고 바로 다음"
        );
        assert!((a.y - (40.0 - 20.0) * 0.5 * s).abs() < 0.01, "세로 가운데");
    }

    #[test]
    fn the_wheel_scrolls_an_overflowing_list_or_grid_and_nothing_else() {
        let mut ui = measured();
        let mut screen = ScreenFile::new("휠");
        screen.widgets.push(Widget {
            size: Some((120, 30)), // 줄 높이 15 → 세 줄 중 두 줄만 보인다
            ..Widget::new(
                "rows",
                WidgetKind::List {
                    row_height: 15,
                    source: ListSource::Npc,
                },
            )
        });
        screen.widgets.push(Widget {
            pos: (300, 0),
            ..Widget::new(
                "bag",
                WidgetKind::ItemGrid {
                    columns: 6,
                    rows: 5,
                    source: GridSource::Bag,
                },
            )
        });
        ui.set_screen("w", screen.clone());
        let mut values = Values::preview();
        let viewport = (800.0, 600.0);
        let laid = ui.layout(&screen, &values, viewport);
        let (list, grid) = (laid[0].rect.center(), laid[1].rect.center());
        // 아래로 굴리면 끝(한 줄)까지만, 위로는 0 아래로 가지 않는다.
        assert_eq!(
            ui.wheel_at("w", &values, viewport, list, -1),
            Some(Action::ScrollList {
                source: ListSource::Npc,
                row: 1
            })
        );
        assert_eq!(
            ui.wheel_at("w", &values, viewport, list, 1),
            Some(Action::ScrollList {
                source: ListSource::Npc,
                row: 0
            })
        );
        values.lists.scroll = vec![(ListSource::Npc, 1)];
        let first = ui
            .list_rows(&values, 15, ListSource::Npc, laid[0].rect)
            .next();
        assert_eq!(first.map(|(i, ..)| i), Some(1), "내린 만큼 위 줄이 빠진다");
        // 120 칸 가방은 한 노치에 한 줄.
        assert_eq!(
            ui.wheel_at("w", &values, viewport, grid, -1),
            Some(Action::ScrollBag(1))
        );
        // 위젯 밖이면 굴릴 것이 없다 — 휠은 줌으로 간다.
        assert_eq!(
            ui.wheel_at("w", &values, viewport, Vec2::new(790.0, 590.0), -1),
            None
        );
    }

    #[test]
    fn each_list_row_is_a_button_and_dim_rows_are_not() {
        let mut ui = measured();
        let mut screen = ScreenFile::new("NPC");
        screen.widgets.push(Widget {
            size: Some((120, 30)), // 줄 높이 15 → 두 줄만 들어간다
            ..Widget::new(
                "rows",
                WidgetKind::List {
                    row_height: 15,
                    source: ListSource::Npc,
                },
            )
        });
        ui.set_screen("npc", screen.clone());
        let values = Values::preview(); // 빨간 포션·파란 포션·(흐린) 마도서
        let viewport = (800.0, 600.0);
        let rect = ui
            .layout(&screen, &values, viewport)
            .into_iter()
            .find(|l| l.widget.id == "rows")
            .unwrap()
            .rect;
        let rows: Vec<(usize, Rect, bool)> =
            ui.list_rows(&values, 15, ListSource::Npc, rect).collect();
        assert_eq!(rows.len(), 2, "넘치는 셋째 줄은 없다");
        for (i, r, _) in &rows {
            assert_eq!(
                ui.button_at("npc", &values, viewport, r.center()),
                Some((format!("rows#{i}"), Action::NpcRow(*i as u32)))
            );
        }
        // 셋째 줄(흐림)이 들어가도록 키워도 그 줄은 눌리지 않는다.
        screen.widgets[0].size = Some((120, 45));
        ui.set_screen("npc", screen.clone());
        let rect = ui.layout(&screen, &values, viewport)[0].rect;
        let (_, third, enabled) = ui
            .list_rows(&values, 15, ListSource::Npc, rect)
            .nth(2)
            .unwrap();
        assert!(!enabled);
        assert_eq!(ui.button_at("npc", &values, viewport, third.center()), None);
    }

    #[test]
    fn a_bag_grid_cell_is_a_button_and_the_bar_scrolls_within_the_bag() {
        let mut ui = measured();
        let mut screen = ScreenFile::new("가방");
        screen.widgets.push(Widget::new(
            "bag",
            WidgetKind::ItemGrid {
                columns: 6,
                rows: 5,
                source: GridSource::Bag,
            },
        ));
        screen.widgets.push(Widget {
            pos: (300, 0),
            ..Widget::new(
                "helm",
                WidgetKind::EquipSlot {
                    slot: SlotName::Head,
                    index: 0,
                },
            )
        });
        ui.set_screen("bag", screen.clone());
        let mut values = Values::preview(); // 소모품 칸 0·1·4 에 아이템, 무기만 입음
        let viewport = (800.0, 600.0);
        let laid = ui.layout(&screen, &values, viewport);
        let grid = ui.grid(&values.bag, 6, 5, laid[0].rect);
        assert_eq!(grid.cells.len(), 30, "6 × 5 칸만 보인다");
        let at = |slot: usize| {
            grid.cells
                .iter()
                .find(|(s, _)| *s == slot)
                .unwrap()
                .1
                .center()
        };
        assert_eq!(
            ui.button_at("bag", &values, viewport, at(4)),
            Some((String::from("bag#4"), Action::BagCell(4)))
        );
        // 위 화살표는 맨 위에서 더 올라가지 않는다. 막대 아래쪽은 한 쪽(5줄) 내린다.
        assert_eq!(
            ui.button_at("bag", &values, viewport, grid.up.center()),
            Some((String::from("bag#up"), Action::ScrollBag(0)))
        );
        let below = Vec2::new(grid.bar.center().x, grid.down.y - 1.0);
        assert_eq!(
            ui.button_at("bag", &values, viewport, below),
            Some((String::from("bag#page_down"), Action::ScrollBag(5)))
        );
        // 120 칸 = 20 줄 — 끝(15 줄)을 넘어 내리지 않는다.
        values.bag.scroll = 15;
        let grid = ui.grid(&values.bag, 6, 5, laid[0].rect);
        assert_eq!(grid.cells.first().unwrap().0, 90);
        assert_eq!(
            ui.button_at("bag", &values, viewport, grid.down.center()),
            Some((String::from("bag#down"), Action::ScrollBag(15)))
        );
        // 빈 장비 칸은 누를 수 없다 — 입은 것이 있어야 벗는다.
        assert_eq!(
            ui.button_at("bag", &values, viewport, laid[1].rect.center()),
            None
        );
    }

    #[test]
    fn a_paragraph_wraps_at_spaces_and_keeps_every_word() {
        let ui = measured();
        let text = "THE QUICK BROWN FOX JUMPS OVER THE LAZY DOG";
        let one = ui.text_size("W").0;
        let lines = ui.wrap(text, one * 12.0);
        assert!(lines.len() > 1, "{lines:?}");
        assert!(
            lines.iter().all(|l| ui.text_size(l).0 <= one * 12.0),
            "{lines:?}"
        );
        assert_eq!(lines.join(" "), text, "빈칸에서 끊고 낱말을 잃지 않는다");
        // 빈칸이 없으면 글자에서 끊는다. 줄바꿈 문자는 그대로 줄을 바꾼다.
        assert!(ui.wrap(&"A".repeat(40), one * 5.0).len() >= 8);
        assert_eq!(ui.wrap("AB\nCD", one * 50.0), ["AB", "CD"]);
    }

    #[test]
    fn an_open_hook_round_trips_and_is_checked() {
        let mut screen = ScreenFile::new("메뉴");
        let plain = to_ron(&screen);
        assert!(!plain.contains("on_open"), "없으면 쓰지 않는다");
        screen.on_open = Some(ScriptCall {
            path: String::from("scripts/ui/menu.rhai"),
            call: String::from("opened"),
        });
        let text = to_ron(&screen);
        assert_eq!(Screens::read_screen(&text).unwrap(), screen);
        let bad_path = text.replace("scripts/ui/menu.rhai", "Scripts/Menu.rhai");
        assert!(
            Screens::read_screen(&bad_path)
                .unwrap_err()
                .contains("on_open")
        );
        let bad_call = text.replace("\"opened\"", "\"열기\"");
        assert!(
            Screens::read_screen(&bad_call)
                .unwrap_err()
                .contains("on_open")
        );
    }

    #[test]
    fn a_click_finds_the_button_drawn_at_that_spot() {
        let mut ui = measured();
        let mut screen = ScreenFile::new("메뉴");
        let mut window = Widget::new("window", WidgetKind::Panel { frame: true });
        window.anchor = Anchor::Center;
        window.size = Some((100, 60));
        window.children.push(Widget {
            anchor: Anchor::Center,
            pos: (0, 0),
            ..Widget::new(
                "start",
                WidgetKind::Button {
                    label: String::from("GO"),
                    action: Action::OpenLevel(String::from("village")),
                },
            )
        });
        screen.widgets.push(window);
        ui.set_screen("menu", screen.clone());

        let values = Values::preview();
        let viewport = (800.0, 600.0);
        let rect = ui
            .layout(&screen, &values, viewport)
            .into_iter()
            .find(|l| l.widget.id == "start")
            .expect("버튼")
            .rect;

        let hit = ui.button_at("menu", &values, viewport, rect.center());
        assert_eq!(
            hit,
            Some((
                String::from("start"),
                Action::OpenLevel(String::from("village"))
            ))
        );
        // 버튼 밖(창 안이지만 버튼이 아닌 곳)은 아무것도 아니다 — 창은 버튼이 아니다.
        let outside = Vec2::new(rect.x - 10.0, rect.y - 10.0);
        assert_eq!(ui.button_at("menu", &values, viewport, outside), None);
        assert_eq!(
            ui.button_at("없는화면", &values, viewport, rect.center()),
            None
        );
    }

    #[test]
    fn ratio_never_divides_by_zero_or_leaves_the_bar() {
        assert_eq!(ratio(5, 0), 0.0);
        assert_eq!(ratio(5, 10), 0.5);
        assert_eq!(ratio(50, 10), 1.0);
    }

    #[test]
    fn a_rect_hit_test_uses_its_edges() {
        let r = Rect::new(10.0, 20.0, 100.0, 40.0);
        assert!(r.contains(Vec2::new(10.0, 20.0)));
        assert!(r.contains(Vec2::new(110.0, 60.0)));
        assert!(!r.contains(Vec2::new(9.0, 40.0)));
    }

    fn image(path: &str, region: Option<(u32, u32, u32, u32)>) -> Widget {
        Widget::new(
            "pic",
            WidgetKind::Image {
                path: path.to_owned(),
                region,
                border: 0,
                tint: (1.0, 1.0, 1.0, 1.0),
            },
        )
    }

    #[test]
    fn an_image_widget_round_trips_and_writes_only_what_it_needs() {
        let mut screen = ScreenFile::new("그림");
        screen
            .widgets
            .push(image("assets/ui/banner.png", Some((8, 16, 64, 24))));
        let text = to_ron(&screen);
        assert!(text.contains("region: Some((8, 16, 64, 24))"), "{text}");
        assert!(!text.contains("tint"), "흰색은 적지 않는다\n{text}");
        assert!(!text.contains("border"), "0 은 적지 않는다\n{text}");
        assert_eq!(Screens::read_screen(&text).unwrap(), screen);
    }

    #[test]
    fn a_bad_image_widget_says_why() {
        let wrap = |w: Widget| {
            let mut s = ScreenFile::new("x");
            s.widgets.push(w);
            Screens::read_screen(&to_ron(&s))
        };
        for bad in [
            "Assets/a.png",
            "assets\\a.png",
            "/abs/a.png",
            "assets/a.jpg",
            "",
        ] {
            let err = wrap(image(bad, None)).expect_err(bad);
            assert!(err.contains("상대 경로"), "{bad}: {err}");
        }
        let err = wrap(image("assets/a.png", Some((0, 0, 0, 8)))).unwrap_err();
        assert!(err.contains("region 크기가 0"), "{err}");
        let mut tinted = image("assets/a.png", None);
        if let WidgetKind::Image { tint, .. } = &mut tinted.kind {
            *tint = (1.5, 1.0, 1.0, 1.0);
        }
        assert!(wrap(tinted).unwrap_err().contains("tint"));
    }

    #[test]
    fn an_image_without_a_size_takes_its_region_size_times_the_scale() {
        let screens = measured();
        let scale = screens.scale();
        let mut screen = ScreenFile::new("x");
        screen
            .widgets
            .push(image("assets/a.png", Some((0, 0, 40, 20))));
        let laid = screens.layout(&screen, &Values::preview(), (800.0, 600.0));
        assert_eq!(laid[0].rect.w, 40.0 * scale);
        assert_eq!(laid[0].rect.h, 20.0 * scale);
    }

    #[test]
    fn the_loading_value_is_a_percentage_and_the_bar_reads_it() {
        let mut v = Values::preview();
        v.loading = (200, 800);
        assert_eq!(fill("{loading}%", &v), "25%");
        assert_eq!(BarSource::Loading.values(&v), (200, 800));
        v.loading = (0, 0);
        assert_eq!(
            fill("{loading}", &v),
            "0",
            "최소 시간이 0 이어도 나누지 않는다"
        );
    }
}
