//! HyperTrigger 기본 내장 UI 묶음 (요구사항 8 + 루트슈터 HUD · 메인 화면 프리셋).
//!
//! 네오 택티컬 코믹 잉크 화풍(굵은 검은 외곽선, 딥 카본 패널, 일렉트릭 앰버·네온 시안 강조색)으로
//! `main_menu`, `hud`, `scope`, `pause`, `result` 화면 5종과 재사용 부품 2종,
//! 9분할 스킨 시트 및 저격 조준경·메인 배경 그림을 제공한다.

use std::collections::BTreeMap;

use nexus_assets::Image;

use crate::catalog::Value;
use crate::format::{
    Anchor, BarDir, FORMAT_VERSION, FontConfig, ImageFit, Screen, Stack, StackAlign, StackDir,
    Style, TextAlign, Theme, Transition, TransitionKind, Widget, WidgetKind, WidgetStyle,
};
use crate::skin::{DefaultSkins, GenSpec, Shape, SkinRole, generate_skin_image};

/// 내장 그림 경로 상수.
pub const SCOPE_MASK_PATH: &str = "ui/images/scope_mask.png";
pub const MAIN_BG_ART_PATH: &str = "ui/images/main_bg_art.png";
pub const SKIN_PANEL_PATH: &str = "ui/images/loot_panel.png";
pub const SKIN_BAR_PATH: &str = "ui/images/loot_bar.png";
pub const SKIN_ROW_PATH: &str = "ui/images/loot_row.png";
pub const SKIN_BTN_PRIMARY_PATH: &str = "ui/images/loot_btn_primary.png";
pub const SKIN_BTN_SECONDARY_PATH: &str = "ui/images/loot_btn_secondary.png";

fn panel_spec() -> GenSpec {
    GenSpec {
        role: SkinRole::Panel,
        shape: Shape::Comic,
        base: [0.07, 0.08, 0.12],
        edge: [0.015, 0.018, 0.025],
        accent: [0.16, 0.86, 0.96],
        gloss: false,
    }
}

fn bar_spec() -> GenSpec {
    GenSpec {
        role: SkinRole::Bar,
        shape: Shape::Comic,
        base: [0.06, 0.07, 0.10],
        edge: [0.015, 0.018, 0.025],
        accent: [0.95, 0.96, 0.98],
        gloss: false,
    }
}

fn row_spec() -> GenSpec {
    GenSpec {
        role: SkinRole::Row,
        shape: Shape::Comic,
        base: [0.18, 0.21, 0.28],
        edge: [0.02, 0.02, 0.03],
        accent: [1.0, 0.80, 0.14],
        gloss: false,
    }
}

fn btn_primary_spec() -> GenSpec {
    GenSpec {
        role: SkinRole::Button,
        shape: Shape::Comic,
        base: [0.96, 0.74, 0.12],
        edge: [0.02, 0.02, 0.03],
        accent: [1.0, 0.94, 0.55],
        gloss: false,
    }
}

fn btn_secondary_spec() -> GenSpec {
    GenSpec {
        role: SkinRole::Button,
        shape: Shape::Comic,
        base: [0.12, 0.14, 0.20],
        edge: [0.02, 0.02, 0.03],
        accent: [0.16, 0.86, 0.96],
        gloss: false,
    }
}

/// HyperTrigger 기본 테마 (루트슈터 네오 택티컬 코믹 잉크 스킨 포함).
#[must_use]
pub fn default_theme() -> Theme {
    let mut skins = BTreeMap::new();
    let (_, panel_skin) = generate_skin_image(&panel_spec(), SKIN_PANEL_PATH);
    let (_, mut bar_skin) = generate_skin_image(&bar_spec(), SKIN_BAR_PATH);
    bar_skin.fill_inset = (2, 2, 2, 2);
    bar_skin.tint_fill = true;
    let (_, row_skin) = generate_skin_image(&row_spec(), SKIN_ROW_PATH);
    let (_, mut primary_btn) = generate_skin_image(&btn_primary_spec(), SKIN_BTN_PRIMARY_PATH);
    primary_btn.text = Some([0.05, 0.05, 0.07, 1.0]);
    primary_btn.text_hover = Some([0.02, 0.02, 0.03, 1.0]);
    let (_, mut secondary_btn) =
        generate_skin_image(&btn_secondary_spec(), SKIN_BTN_SECONDARY_PATH);
    secondary_btn.text = Some([0.94, 0.95, 0.97, 1.0]);
    secondary_btn.text_hover = Some([0.16, 0.92, 1.0, 1.0]);

    skins.insert(String::from("loot_panel"), panel_skin);
    skins.insert(String::from("loot_bar"), bar_skin);
    skins.insert(String::from("loot_row"), row_skin);
    skins.insert(String::from("loot_btn_primary"), primary_btn);
    skins.insert(String::from("loot_btn_secondary"), secondary_btn);

    Theme {
        version: FORMAT_VERSION,
        scale: 1,
        font: FontConfig {
            size: 18,
            candidates: Vec::new(),
        },
        style: Style::default(),
        skins,
        default_skins: DefaultSkins {
            button: Some(String::from("loot_btn_secondary")),
            bar: Some(String::from("loot_bar")),
            cell: None,
            panel: Some(String::from("loot_panel")),
            row: Some(String::from("loot_row")),
        },
    }
}

/// 기본 내장 재사용 부품들 (`ui/parts/<이름>.ui.ron`).
#[must_use]
pub fn default_parts() -> BTreeMap<String, Screen> {
    let mut parts = BTreeMap::new();
    parts.insert(String::from("weapon_row"), weapon_row_part());
    parts.insert(String::from("log_row"), log_row_part());
    parts
}

/// 기본 내장 화면 6종 (`main_menu`, `hud`, `scope`, `pause`, `settings`, `result`).
#[must_use]
pub fn default_screens() -> BTreeMap<String, Screen> {
    let mut screens = BTreeMap::new();
    screens.insert(String::from("main_menu"), main_menu_screen());
    screens.insert(String::from("hud"), hud_screen());
    screens.insert(String::from("scope"), scope_screen());
    screens.insert(String::from("pause"), pause_screen());
    screens.insert(String::from("settings"), settings_screen());
    screens.insert(String::from("result"), result_screen());
    screens
}

/// 기본 내장 그림 (스킨 시트 + 저격 조준경 마스크 + 메인 화면 배경 아트워크).
#[must_use]
pub fn default_images() -> BTreeMap<String, Image> {
    let mut map = BTreeMap::new();
    map.insert(String::from(SCOPE_MASK_PATH), generate_scope_mask(512));
    map.insert(
        String::from(MAIN_BG_ART_PATH),
        generate_main_backdrop(1280, 720),
    );
    map.insert(
        String::from(SKIN_PANEL_PATH),
        generate_skin_image(&panel_spec(), SKIN_PANEL_PATH).0,
    );
    map.insert(
        String::from(SKIN_BAR_PATH),
        generate_skin_image(&bar_spec(), SKIN_BAR_PATH).0,
    );
    map.insert(
        String::from(SKIN_ROW_PATH),
        generate_skin_image(&row_spec(), SKIN_ROW_PATH).0,
    );
    map.insert(
        String::from(SKIN_BTN_PRIMARY_PATH),
        generate_skin_image(&btn_primary_spec(), SKIN_BTN_PRIMARY_PATH).0,
    );
    map.insert(
        String::from(SKIN_BTN_SECONDARY_PATH),
        generate_skin_image(&btn_secondary_spec(), SKIN_BTN_SECONDARY_PATH).0,
    );
    map
}

/// 부드러운 안티앨리어싱 밴드 가중치 (`dist <= half_w` 에서 1.0, `half_w + aa` 에서 0.0).
fn aa_band(dist: f32, half_w: f32, aa: f32) -> f32 {
    let t = (1.0 - (dist - half_w).max(0.0) / aa.max(1e-4)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// 메인 화면용 네오 택티컬 코믹 잉크 배경 아트워크 (안티앨리어싱 프로시저럴 RGBA).
#[must_use]
pub fn generate_main_backdrop(w: u32, h: u32) -> Image {
    let (w, h) = (w.max(64), h.max(64));
    let mut px = vec![0u8; (w * h * 4) as usize];
    let (wf, hf) = (w as f32, h as f32);
    // 오른쪽 중단에 택티컬 코어/레이더 중심을 배치해 왼쪽 메뉴와 비대칭 균형을 만든다
    let (cx, cy) = (wf * 0.72, hf * 0.48);
    let slash_aa = 1.6 / wf;

    for y in 0..h {
        let ny = (y as f32 + 0.5) / hf;
        for x in 0..w {
            let nx = (x as f32 + 0.5) / wf;
            // 기본 딥 카본 그라데이션 (왼쪽은 짙고 오른쪽은 쿨 블루·앰버 은은한 광채)
            let mut r = 10.0 + nx * 14.0;
            let mut g = 13.0 + nx * 18.0 + (1.0 - ny) * 8.0;
            let mut b = 22.0 + nx * 28.0 + (1.0 - ny) * 14.0;

            // 오른쪽 시안/앰버 글로우 (방사형)
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            let dist = dx.hypot(dy);
            let glow_cyan = (1.0 - (dist / (hf * 0.78)).min(1.0)).powi(2);
            r += glow_cyan * 12.0;
            g += glow_cyan * 52.0;
            b += glow_cyan * 68.0;

            // 우하단 앰버 림라이트
            let ad = (x as f32 + 0.5 - wf * 0.84).hypot(y as f32 + 0.5 - hf * 0.76);
            let glow_amber = (1.0 - (ad / (hf * 0.58)).min(1.0)).powi(2);
            r += glow_amber * 72.0;
            g += glow_amber * 46.0;
            b += glow_amber * 10.0;

            // 코믹 잉크 사선 슬래시 띠 (부드러운 안티앨리어싱)
            let slash = nx * 1.15 - ny * 0.55;
            let ink_a = aa_band((slash - 0.50).abs(), 0.007, slash_aa).max(aa_band(
                (slash - 0.582).abs(),
                0.005,
                slash_aa,
            ));
            if ink_a > 0.0 {
                let k = 1.0 - ink_a * 0.82;
                r *= k;
                g *= k;
                b *= k;
            }
            let amber_a = aa_band((slash - 0.54).abs(), 0.031, slash_aa);
            if amber_a > 0.0 {
                let t = amber_a * 0.78;
                r = r * (1.0 - t) + 245.0 * t;
                g = g * (1.0 - t) + 190.0 * t;
                b = b * (1.0 - t) + 28.0 * t;
            }
            let cyan_a = aa_band((slash - 0.605).abs(), 0.011, slash_aa);
            if cyan_a > 0.0 {
                let t = cyan_a * 0.74;
                r = r * (1.0 - t) + 42.0 * t;
                g = g * (1.0 - t) + 220.0 * t;
                b = b * (1.0 - t) + 245.0 * t;
            }

            // 택티컬 동심원 레티클 링 (부드러운 안티앨리어싱 + 십자 눈금)
            let ring_r1 = hf * 0.34;
            let ring_r2 = hf * 0.22;
            let ring_r3 = hf * 0.44;
            let r1_a = aa_band((dist - ring_r1).abs(), 1.2, 1.4);
            if r1_a > 0.0 {
                r += 56.0 * r1_a;
                g += 175.0 * r1_a;
                b += 195.0 * r1_a;
            }
            if dx > -hf * 0.02 {
                let r2_a = aa_band((dist - ring_r2).abs(), 0.9, 1.3);
                if r2_a > 0.0 {
                    r += 175.0 * r2_a;
                    g += 140.0 * r2_a;
                    b += 28.0 * r2_a;
                }
            }
            let angle = dy.atan2(dx);
            let dash = ((angle * 36.0).sin() > 0.15) as u8 as f32;
            let r3_a = aa_band((dist - ring_r3).abs(), 0.8, 1.2) * dash;
            if r3_a > 0.0 {
                r += 26.0 * r3_a;
                g += 72.0 * r3_a;
                b += 92.0 * r3_a;
            }
            // 4방향 레티클 틱 마크
            let in_tick_band = dist > ring_r1 - 12.0 && dist < ring_r1 + 12.0;
            if in_tick_band {
                let tick_a = aa_band(dx.abs(), 1.0, 1.2).max(aa_band(dy.abs(), 1.0, 1.2));
                if tick_a > 0.0 {
                    r += 90.0 * tick_a;
                    g += 205.0 * tick_a;
                    b += 220.0 * tick_a;
                }
            }

            // 은은한 택티컬 도트 매트릭스 격자
            let gx = (x % 32) as f32;
            let gy = (y % 32) as f32;
            if gx <= 1.0 && gy <= 1.0 && nx > 0.36 {
                r += 24.0;
                g += 36.0;
                b += 46.0;
            }

            // 왼쪽 메뉴 가독성 확보용 부드러운 다크 비네트
            let left_shade = (1.0 - (nx / 0.52).min(1.0)).powi(2);
            let k = 1.0 - left_shade * 0.48;
            r *= k;
            g *= k;
            b *= k;

            // 코믹 하프톤 사선 결 (아주 은은하게)
            if ((x + y) % 10 == 0) && nx > 0.45 {
                r *= 0.95;
                g *= 0.95;
                b *= 0.95;
            }

            let i = ((y * w + x) * 4) as usize;
            px[i] = r.clamp(0.0, 255.0) as u8;
            px[i + 1] = g.clamp(0.0, 255.0) as u8;
            px[i + 2] = b.clamp(0.0, 255.0) as u8;
            px[i + 3] = 255;
        }
    }
    Image::from_rgba(w, h, px).expect("메인 배경 크기 일치")
}

/// 저격 조준경 비네트 그림 생성 (원 안 투명, 원 밖 검정 + 코믹 잉크 테두리).
#[must_use]
pub fn generate_scope_mask(side: u32) -> Image {
    let side = side.max(64);
    let mut px = vec![0u8; (side * side * 4) as usize];
    let c = side as f32 * 0.5;
    let r = side as f32 * 0.455;
    let rim = side as f32 * 0.014;
    for y in 0..side {
        for x in 0..side {
            let dx = x as f32 + 0.5 - c;
            let dy = y as f32 + 0.5 - c;
            let dist = dx.hypot(dy);
            let i = ((y * side + x) * 4) as usize;
            if dist >= r {
                let a = ((dist - r) / 1.8).clamp(0.0, 1.0);
                px[i] = 4;
                px[i + 1] = 4;
                px[i + 2] = 6;
                px[i + 3] = (a * 250.0).round() as u8;
            } else if dist >= r - rim {
                let edge_t = ((dist - (r - rim)) / 1.5).clamp(0.0, 1.0);
                px[i] = 10;
                px[i + 1] = 10;
                px[i + 2] = 14;
                px[i + 3] = (edge_t * 235.0).round() as u8;
            } else if dist >= r - rim * 2.4 {
                let v = ((dist - (r - rim * 2.4)) / (rim * 1.4)).clamp(0.0, 1.0);
                px[i] = 6;
                px[i + 1] = 8;
                px[i + 2] = 12;
                px[i + 3] = (v * 65.0).round() as u8;
            }
        }
    }
    Image::from_rgba(side, side, px).expect("조준경 마스크 크기 일치")
}

fn weapon_row_part() -> Screen {
    Screen {
        version: FORMAT_VERSION,
        name: String::from("무기 줄 부품"),
        transition: None,
        modal: false,
        pause: false,
        cursor: false,
        widgets: vec![
            Widget {
                id: String::from("selected_accent"),
                anchor: Anchor::Left,
                pos: (0, 0),
                size: Some((5, 28)),
                show: Some(String::from(".selected")),
                kind: WidgetKind::Fill {
                    color: (1.0, 0.80, 0.14, 1.0),
                    alpha_value: None,
                },
                ..Widget::new("selected_accent", WidgetKind::Panel { frame: false })
            },
            Widget {
                id: String::from("weapon_label"),
                anchor: Anchor::Left,
                pos: (10, 0),
                size: Some((162, 28)),
                kind: WidgetKind::Text {
                    format: String::from("[{.slot}] {.name}"),
                    scale: 0.90,
                    align: TextAlign::Left,
                },
                ..Widget::new("weapon_label", WidgetKind::Panel { frame: false })
            },
            Widget {
                id: String::from("weapon_ammo"),
                anchor: Anchor::Right,
                pos: (-8, 0),
                size: Some((66, 28)),
                style: WidgetStyle {
                    text: Some([1.0, 0.82, 0.24, 1.0]),
                    ..WidgetStyle::default()
                },
                kind: WidgetKind::Text {
                    format: String::from("{.ammo}/{.magazine}"),
                    scale: 0.86,
                    align: TextAlign::Right,
                },
                ..Widget::new("weapon_ammo", WidgetKind::Panel { frame: false })
            },
        ],
    }
}

fn log_row_part() -> Screen {
    Screen {
        version: FORMAT_VERSION,
        name: String::from("전리품 · 전투 기록 줄"),
        transition: None,
        modal: false,
        pause: false,
        cursor: false,
        widgets: vec![Widget {
            id: String::from("log_line"),
            anchor: Anchor::Left,
            pos: (6, 0),
            size: Some((268, 24)),
            style: WidgetStyle {
                text: Some([0.94, 0.95, 0.96, 0.96]),
                ..WidgetStyle::default()
            },
            kind: WidgetKind::Text {
                format: String::from("+ {.text}"),
                scale: 0.88,
                align: TextAlign::Left,
            },
            ..Widget::new("log_line", WidgetKind::Panel { frame: false })
        }],
    }
}

/// 0) 트렌디한 루트슈터 메인 화면 (`main_menu`) — 게임 시작 · 불러오기 · 게임 종료.
fn main_menu_screen() -> Screen {
    Screen {
        version: FORMAT_VERSION,
        name: String::from("메인 화면"),
        transition: Some(Transition {
            kind: TransitionKind::Fade,
            ms: 220,
        }),
        modal: true,
        pause: true,
        cursor: true,
        widgets: vec![
            // 전체 배경 그래픽 (네오 택티컬 코믹 잉크 아트워크)
            Widget {
                id: String::from("menu_bg_art"),
                anchor: Anchor::Stretch,
                pos: (0, 0),
                size: None,
                kind: WidgetKind::Image {
                    path: String::from(MAIN_BG_ART_PATH),
                    value: None,
                    region: None,
                    border: 0,
                    tint: (1.0, 1.0, 1.0, 1.0),
                    fit: ImageFit::Stretch,
                    pad_color: None,
                },
                ..Widget::new("menu_bg_art", WidgetKind::Panel { frame: false })
            },
            // 좌측 에디토리얼 타이틀 + 버튼 스택
            Widget {
                id: String::from("menu_dock"),
                anchor: Anchor::Left,
                pos: (56, 0),
                size: Some((430, 424)),
                show: None,
                stack: None,
                skin: None,
                style: WidgetStyle::default(),
                kind: WidgetKind::Panel { frame: false },
                children: vec![
                    Widget {
                        id: String::from("menu_eyebrow_bar"),
                        anchor: Anchor::TopLeft,
                        pos: (0, 22),
                        size: Some((42, 4)),
                        kind: WidgetKind::Fill {
                            color: (0.16, 0.86, 0.96, 1.0),
                            alpha_value: None,
                        },
                        ..Widget::new("menu_eyebrow_bar", WidgetKind::Panel { frame: false })
                    },
                    Widget {
                        id: String::from("menu_eyebrow"),
                        anchor: Anchor::TopLeft,
                        pos: (52, 12),
                        size: Some((340, 22)),
                        style: WidgetStyle {
                            text: Some([0.32, 0.92, 1.0, 1.0]),
                            ..WidgetStyle::default()
                        },
                        kind: WidgetKind::Text {
                            format: String::from("NEO-TACTICAL LOOTER FPS"),
                            scale: 0.84,
                            align: TextAlign::Left,
                        },
                        ..Widget::new("menu_eyebrow", WidgetKind::Panel { frame: false })
                    },
                    Widget {
                        id: String::from("menu_title"),
                        anchor: Anchor::TopLeft,
                        pos: (0, 42),
                        size: Some((420, 62)),
                        style: WidgetStyle {
                            text: Some([0.98, 0.98, 0.96, 1.0]),
                            ..WidgetStyle::default()
                        },
                        kind: WidgetKind::Text {
                            format: String::from("HYPERTRIGGER"),
                            scale: 2.35,
                            align: TextAlign::Left,
                        },
                        ..Widget::new("menu_title", WidgetKind::Panel { frame: false })
                    },
                    Widget {
                        id: String::from("menu_title_accent"),
                        anchor: Anchor::TopLeft,
                        pos: (0, 108),
                        size: Some((186, 6)),
                        kind: WidgetKind::Fill {
                            color: (1.0, 0.80, 0.14, 1.0),
                            alpha_value: None,
                        },
                        ..Widget::new("menu_title_accent", WidgetKind::Panel { frame: false })
                    },
                    Widget {
                        id: String::from("menu_tagline"),
                        anchor: Anchor::TopLeft,
                        pos: (0, 126),
                        size: Some((380, 28)),
                        style: WidgetStyle {
                            text: Some([0.82, 0.86, 0.92, 0.96]),
                            ..WidgetStyle::default()
                        },
                        kind: WidgetKind::Text {
                            format: String::from("쏘고, 전리품을 챙기고, 더 강해져라"),
                            scale: 0.96,
                            align: TextAlign::Left,
                        },
                        ..Widget::new("menu_tagline", WidgetKind::Panel { frame: false })
                    },
                    Widget {
                        id: String::from("menu_buttons"),
                        anchor: Anchor::TopLeft,
                        pos: (0, 184),
                        size: Some((300, 196)),
                        stack: Some(Stack {
                            dir: StackDir::Column,
                            gap: 14,
                            pad: 0,
                            align: StackAlign::Start,
                        }),
                        show: None,
                        style: WidgetStyle::default(),
                        skin: None,
                        kind: WidgetKind::Panel { frame: false },
                        children: vec![
                            Widget {
                                id: String::from("btn_start_game"),
                                anchor: Anchor::TopLeft,
                                pos: (0, 0),
                                size: Some((300, 56)),
                                skin: Some(String::from("loot_btn_primary")),
                                kind: WidgetKind::Button {
                                    label: String::from("게임 시작"),
                                    event: String::from("start_game"),
                                    args: Vec::new(),
                                },
                                ..Widget::new("btn_start_game", WidgetKind::Panel { frame: false })
                            },
                            Widget {
                                id: String::from("btn_load_game"),
                                anchor: Anchor::TopLeft,
                                pos: (0, 0),
                                size: Some((300, 52)),
                                skin: Some(String::from("loot_btn_secondary")),
                                kind: WidgetKind::Button {
                                    label: String::from("불러오기"),
                                    event: String::from("load_game"),
                                    args: Vec::new(),
                                },
                                ..Widget::new("btn_load_game", WidgetKind::Panel { frame: false })
                            },
                            Widget {
                                id: String::from("btn_quit_game"),
                                anchor: Anchor::TopLeft,
                                pos: (0, 0),
                                size: Some((300, 52)),
                                skin: Some(String::from("loot_btn_secondary")),
                                kind: WidgetKind::Button {
                                    label: String::from("게임 종료"),
                                    event: String::from("quit_game"),
                                    args: Vec::new(),
                                },
                                ..Widget::new("btn_quit_game", WidgetKind::Panel { frame: false })
                            },
                        ],
                    },
                ],
            },
            // 하단 좌측 버전 표기
            Widget {
                id: String::from("menu_footer"),
                anchor: Anchor::BottomLeft,
                pos: (56, -24),
                size: Some((260, 22)),
                style: WidgetStyle {
                    text: Some([0.56, 0.62, 0.70, 0.90]),
                    ..WidgetStyle::default()
                },
                kind: WidgetKind::Text {
                    format: String::from("HYPERTRIGGER · BUILD 0.1"),
                    scale: 0.72,
                    align: TextAlign::Left,
                },
                ..Widget::new("menu_footer", WidgetKind::Panel { frame: false })
            },
            // 하단 우측 최근 요원 요약 카드 (불러오기 감각 강화)
            Widget {
                id: String::from("menu_agent_card"),
                anchor: Anchor::BottomRight,
                pos: (-36, -24),
                size: Some((256, 62)),
                show: None,
                stack: None,
                skin: Some(String::from("loot_panel")),
                style: WidgetStyle::default(),
                kind: WidgetKind::Panel { frame: true },
                children: vec![
                    Widget {
                        id: String::from("agent_card_bar"),
                        anchor: Anchor::TopLeft,
                        pos: (0, 0),
                        size: Some((5, 62)),
                        kind: WidgetKind::Fill {
                            color: (1.0, 0.80, 0.14, 1.0),
                            alpha_value: None,
                        },
                        ..Widget::new("agent_card_bar", WidgetKind::Panel { frame: false })
                    },
                    Widget {
                        id: String::from("agent_card_tag"),
                        anchor: Anchor::TopLeft,
                        pos: (14, 8),
                        size: Some((228, 20)),
                        style: WidgetStyle {
                            text: Some([0.32, 0.92, 1.0, 1.0]),
                            ..WidgetStyle::default()
                        },
                        kind: WidgetKind::Text {
                            format: String::from("저장된 요원 프로필"),
                            scale: 0.82,
                            align: TextAlign::Left,
                        },
                        ..Widget::new("agent_card_tag", WidgetKind::Panel { frame: false })
                    },
                    Widget {
                        id: String::from("agent_card_stats"),
                        anchor: Anchor::BottomLeft,
                        pos: (14, -8),
                        size: Some((228, 24)),
                        style: WidgetStyle {
                            text: Some([0.96, 0.96, 0.94, 1.0]),
                            ..WidgetStyle::default()
                        },
                        kind: WidgetKind::Text {
                            format: String::from("LV.{level}  ·  {credits} CR"),
                            scale: 0.94,
                            align: TextAlign::Left,
                        },
                        ..Widget::new("agent_card_stats", WidgetKind::Panel { frame: false })
                    },
                ],
            },
        ],
    }
}

/// 1) 트렌디한 루트슈터 전투 HUD (`hud`).
fn hud_screen() -> Screen {
    Screen {
        version: FORMAT_VERSION,
        name: String::from("루트슈터 전투 HUD"),
        transition: None,
        modal: false,
        pause: false,
        cursor: false,
        widgets: vec![
            // 피격 붉은 화면 (hurt_ratio 에 따라 알파 변화)
            Widget {
                id: String::from("hurt_overlay"),
                anchor: Anchor::Stretch,
                pos: (0, 0),
                size: None,
                kind: WidgetKind::Fill {
                    color: (0.90, 0.12, 0.16, 0.55),
                    alpha_value: Some(String::from("hurt_ratio")),
                },
                ..Widget::new("hurt_overlay", WidgetKind::Panel { frame: false })
            },
            // 중앙 조준점 (저격 조준경 켰을 때는 숨김, 정조준하면 오므라듦, 명중 시 붉은 X)
            Widget {
                id: String::from("crosshair"),
                anchor: Anchor::Center,
                pos: (0, 0),
                size: Some((52, 52)),
                show: Some(String::from("!scoped")),
                kind: WidgetKind::Crosshair {
                    spread: String::from("aim_ratio"),
                    invert: true,
                    hit: Some(String::from("hit_marker")),
                    color: (0.98, 0.98, 0.95, 0.95),
                    hit_color: (1.0, 0.24, 0.24, 1.0),
                    thickness: 2.5,
                    length: 11.0,
                    gap: 6.0,
                    dot: false,
                },
                ..Widget::new("crosshair", WidgetKind::Panel { frame: false })
            },
            // 상단 중앙 임무·적 카운터 스트립
            Widget {
                id: String::from("objective_panel"),
                anchor: Anchor::Top,
                pos: (0, 12),
                size: Some((352, 46)),
                show: None,
                stack: None,
                skin: Some(String::from("loot_panel")),
                style: WidgetStyle::default(),
                kind: WidgetKind::Panel { frame: true },
                children: vec![
                    Widget {
                        id: String::from("objective_accent"),
                        anchor: Anchor::TopLeft,
                        pos: (0, 0),
                        size: Some((6, 46)),
                        kind: WidgetKind::Fill {
                            color: (0.16, 0.86, 0.96, 1.0),
                            alpha_value: None,
                        },
                        ..Widget::new("objective_accent", WidgetKind::Panel { frame: false })
                    },
                    Widget {
                        id: String::from("objective_label"),
                        anchor: Anchor::Left,
                        pos: (14, 0),
                        size: Some((242, 26)),
                        kind: WidgetKind::Text {
                            format: String::from("{objective_text}"),
                            scale: 0.92,
                            align: TextAlign::Left,
                        },
                        ..Widget::new("objective_label", WidgetKind::Panel { frame: false })
                    },
                    Widget {
                        id: String::from("objective_enemies"),
                        anchor: Anchor::Right,
                        pos: (-12, 0),
                        size: Some((82, 26)),
                        style: WidgetStyle {
                            text: Some([1.0, 0.80, 0.14, 1.0]),
                            ..WidgetStyle::default()
                        },
                        kind: WidgetKind::Text {
                            format: String::from("적 {enemies_left}"),
                            scale: 0.94,
                            align: TextAlign::Right,
                        },
                        ..Widget::new("objective_enemies", WidgetKind::Panel { frame: false })
                    },
                ],
            },
            // 왼쪽 위 전리품·전투 피드 (세로 화면에서도 상단 스트립과 겹치지 않음)
            Widget {
                id: String::from("log_panel"),
                anchor: Anchor::TopLeft,
                pos: (16, 68),
                size: Some((292, 94)),
                show: None,
                stack: None,
                skin: Some(String::from("loot_panel")),
                style: WidgetStyle::default(),
                kind: WidgetKind::Panel { frame: true },
                children: vec![
                    Widget {
                        id: String::from("log_accent"),
                        anchor: Anchor::TopLeft,
                        pos: (0, 0),
                        size: Some((5, 94)),
                        kind: WidgetKind::Fill {
                            color: (1.0, 0.56, 0.14, 1.0),
                            alpha_value: None,
                        },
                        ..Widget::new("log_accent", WidgetKind::Panel { frame: false })
                    },
                    Widget {
                        id: String::from("log_list"),
                        anchor: Anchor::TopLeft,
                        pos: (8, 5),
                        size: Some((278, 84)),
                        kind: WidgetKind::List {
                            source: String::from("log"),
                            item_part: String::from("log_row"),
                            row_height: 26,
                            gap: 3,
                            event: None,
                            arg_field: None,
                            max_items: Some(3),
                        },
                        ..Widget::new("log_list", WidgetKind::Panel { frame: false })
                    },
                ],
            },
            // 오른쪽 위 크레딧 · FPS 텔레메트리
            Widget {
                id: String::from("telemetry_panel"),
                anchor: Anchor::TopRight,
                pos: (-16, 12),
                size: Some((162, 54)),
                show: None,
                stack: None,
                skin: Some(String::from("loot_panel")),
                style: WidgetStyle::default(),
                kind: WidgetKind::Panel { frame: true },
                children: vec![
                    Widget {
                        id: String::from("credits_label"),
                        anchor: Anchor::TopRight,
                        pos: (-12, 6),
                        size: Some((138, 22)),
                        style: WidgetStyle {
                            text: Some([1.0, 0.80, 0.14, 1.0]),
                            ..WidgetStyle::default()
                        },
                        kind: WidgetKind::Text {
                            format: String::from("CR {credits}"),
                            scale: 0.92,
                            align: TextAlign::Right,
                        },
                        ..Widget::new("credits_label", WidgetKind::Panel { frame: false })
                    },
                    Widget {
                        id: String::from("perf_badge"),
                        anchor: Anchor::BottomRight,
                        pos: (-12, -5),
                        size: Some((138, 18)),
                        style: WidgetStyle {
                            text: Some([0.48, 0.94, 0.68, 0.94]),
                            ..WidgetStyle::default()
                        },
                        kind: WidgetKind::Text {
                            format: String::from("{fps:.0} FPS · {frame_ms:.0}ms"),
                            scale: 0.78,
                            align: TextAlign::Right,
                        },
                        ..Widget::new("perf_badge", WidgetKind::Panel { frame: false })
                    },
                ],
            },
            // 왼쪽 아래 실드 + 체력 바이탈 클러스터
            Widget {
                id: String::from("vitals_panel"),
                anchor: Anchor::BottomLeft,
                pos: (18, -22),
                size: Some((302, 102)),
                show: None,
                stack: None,
                skin: Some(String::from("loot_panel")),
                style: WidgetStyle::default(),
                kind: WidgetKind::Panel { frame: true },
                children: vec![
                    Widget {
                        id: String::from("vitals_accent"),
                        anchor: Anchor::TopLeft,
                        pos: (0, 0),
                        size: Some((6, 102)),
                        kind: WidgetKind::Fill {
                            color: (0.16, 0.86, 0.96, 1.0),
                            alpha_value: None,
                        },
                        ..Widget::new("vitals_accent", WidgetKind::Panel { frame: false })
                    },
                    Widget {
                        id: String::from("level_badge"),
                        anchor: Anchor::TopLeft,
                        pos: (14, 8),
                        size: Some((78, 22)),
                        style: WidgetStyle {
                            text: Some([1.0, 0.80, 0.14, 1.0]),
                            ..WidgetStyle::default()
                        },
                        kind: WidgetKind::Text {
                            format: String::from("LV.{level}"),
                            scale: 0.90,
                            align: TextAlign::Left,
                        },
                        ..Widget::new("level_badge", WidgetKind::Panel { frame: false })
                    },
                    Widget {
                        id: String::from("shield_numbers"),
                        anchor: Anchor::TopRight,
                        pos: (-12, 8),
                        size: Some((168, 22)),
                        style: WidgetStyle {
                            text: Some([0.42, 0.94, 1.0, 1.0]),
                            ..WidgetStyle::default()
                        },
                        kind: WidgetKind::Text {
                            format: String::from("SHD {shield} / {max_shield}"),
                            scale: 0.84,
                            align: TextAlign::Right,
                        },
                        ..Widget::new("shield_numbers", WidgetKind::Panel { frame: false })
                    },
                    Widget {
                        id: String::from("shield_bar"),
                        anchor: Anchor::TopLeft,
                        pos: (14, 33),
                        size: Some((276, 13)),
                        kind: WidgetKind::Bar {
                            value: String::from("shield_ratio"),
                            dir: BarDir::LeftToRight,
                            color: (0.16, 0.86, 0.96, 1.0),
                        },
                        ..Widget::new("shield_bar", WidgetKind::Panel { frame: false })
                    },
                    Widget {
                        id: String::from("health_numbers"),
                        anchor: Anchor::TopLeft,
                        pos: (14, 51),
                        size: Some((200, 21)),
                        style: WidgetStyle {
                            text: Some([0.98, 0.96, 0.94, 1.0]),
                            ..WidgetStyle::default()
                        },
                        kind: WidgetKind::Text {
                            format: String::from("HP  {health} / {max_health}"),
                            scale: 0.88,
                            align: TextAlign::Left,
                        },
                        ..Widget::new("health_numbers", WidgetKind::Panel { frame: false })
                    },
                    Widget {
                        id: String::from("health_bar"),
                        anchor: Anchor::BottomLeft,
                        pos: (14, -9),
                        size: Some((276, 19)),
                        kind: WidgetKind::Bar {
                            value: String::from("health_ratio"),
                            dir: BarDir::LeftToRight,
                            color: (0.96, 0.24, 0.28, 1.0),
                        },
                        ..Widget::new("health_bar", WidgetKind::Panel { frame: false })
                    },
                ],
            },
            // 하단 중앙 슬림 경험치 바
            Widget {
                id: String::from("xp_bar"),
                anchor: Anchor::Bottom,
                pos: (0, -6),
                size: Some((240, 8)),
                kind: WidgetKind::Bar {
                    value: String::from("xp_ratio"),
                    dir: BarDir::LeftToRight,
                    color: (0.72, 0.42, 1.0, 1.0),
                },
                ..Widget::new("xp_bar", WidgetKind::Panel { frame: false })
            },
            // 오른쪽 아래 탄약 · 등급 · 재장전 모듈
            Widget {
                id: String::from("ammo_panel"),
                anchor: Anchor::BottomRight,
                pos: (-18, -128),
                size: Some((256, 88)),
                show: Some(String::from("has_magazine")),
                stack: None,
                skin: Some(String::from("loot_panel")),
                style: WidgetStyle::default(),
                kind: WidgetKind::Panel { frame: true },
                children: vec![
                    Widget {
                        id: String::from("rarity_accent"),
                        anchor: Anchor::TopLeft,
                        pos: (0, 0),
                        size: Some((6, 88)),
                        kind: WidgetKind::Fill {
                            color: (1.0, 0.58, 0.14, 1.0),
                            alpha_value: None,
                        },
                        ..Widget::new("rarity_accent", WidgetKind::Panel { frame: false })
                    },
                    Widget {
                        id: String::from("ammo_weapon_name"),
                        anchor: Anchor::TopLeft,
                        pos: (14, 8),
                        size: Some((228, 22)),
                        style: WidgetStyle {
                            text: Some([1.0, 0.76, 0.32, 1.0]),
                            ..WidgetStyle::default()
                        },
                        kind: WidgetKind::Text {
                            format: String::from("[{weapon_rarity}] {weapon_name}"),
                            scale: 0.88,
                            align: TextAlign::Left,
                        },
                        ..Widget::new("ammo_weapon_name", WidgetKind::Panel { frame: false })
                    },
                    Widget {
                        id: String::from("ammo_count"),
                        anchor: Anchor::BottomLeft,
                        pos: (16, -8),
                        size: Some((116, 48)),
                        show: Some(String::from("!reloading")),
                        kind: WidgetKind::Text {
                            format: String::from("{ammo}"),
                            scale: 2.05,
                            align: TextAlign::Right,
                        },
                        ..Widget::new("ammo_count", WidgetKind::Panel { frame: false })
                    },
                    Widget {
                        id: String::from("ammo_magazine"),
                        anchor: Anchor::BottomRight,
                        pos: (-16, -15),
                        size: Some((100, 26)),
                        show: Some(String::from("!reloading")),
                        style: WidgetStyle {
                            text: Some([0.66, 0.72, 0.80, 1.0]),
                            ..WidgetStyle::default()
                        },
                        kind: WidgetKind::Text {
                            format: String::from("/ {magazine}"),
                            scale: 1.05,
                            align: TextAlign::Left,
                        },
                        ..Widget::new("ammo_magazine", WidgetKind::Panel { frame: false })
                    },
                    Widget {
                        id: String::from("reloading_text"),
                        anchor: Anchor::TopRight,
                        pos: (-14, 32),
                        size: Some((226, 24)),
                        show: Some(String::from("reloading")),
                        style: WidgetStyle {
                            text: Some([1.0, 0.80, 0.14, 1.0]),
                            ..WidgetStyle::default()
                        },
                        kind: WidgetKind::Text {
                            format: String::from("RELOAD · 재장전…"),
                            scale: 0.90,
                            align: TextAlign::Right,
                        },
                        ..Widget::new("reloading_text", WidgetKind::Panel { frame: false })
                    },
                    Widget {
                        id: String::from("reload_bar"),
                        anchor: Anchor::BottomLeft,
                        pos: (14, -10),
                        size: Some((226, 13)),
                        show: Some(String::from("reloading")),
                        kind: WidgetKind::Bar {
                            value: String::from("reload_ratio"),
                            dir: BarDir::LeftToRight,
                            color: (1.0, 0.80, 0.14, 1.0),
                        },
                        ..Widget::new("reload_bar", WidgetKind::Panel { frame: false })
                    },
                ],
            },
            // 오른쪽 아래 무기 로드아웃 목록
            Widget {
                id: String::from("weapons_panel"),
                anchor: Anchor::BottomRight,
                pos: (-18, -22),
                size: Some((256, 98)),
                show: None,
                stack: None,
                skin: Some(String::from("loot_panel")),
                style: WidgetStyle::default(),
                kind: WidgetKind::Panel { frame: true },
                children: vec![Widget {
                    id: String::from("weapon_list"),
                    anchor: Anchor::TopLeft,
                    pos: (4, 4),
                    size: Some((248, 90)),
                    kind: WidgetKind::List {
                        source: String::from("weapons"),
                        item_part: String::from("weapon_row"),
                        row_height: 28,
                        gap: 3,
                        event: Some(String::from("select_weapon")),
                        arg_field: Some(String::from("slot")),
                        max_items: Some(3),
                    },
                    ..Widget::new("weapon_list", WidgetKind::Panel { frame: false })
                }],
            },
        ],
    }
}

/// 2) 저격 조준경 (`scope`) — 원 밖 검게 + 십자선 + 중앙 붉은 점.
fn scope_screen() -> Screen {
    Screen {
        version: FORMAT_VERSION,
        name: String::from("저격 조준경"),
        transition: Some(Transition {
            kind: TransitionKind::Fade,
            ms: 90,
        }),
        modal: false,
        pause: false,
        cursor: false,
        widgets: vec![
            Widget {
                id: String::from("scope_mask"),
                anchor: Anchor::Stretch,
                pos: (0, 0),
                size: None,
                show: Some(String::from("scoped")),
                kind: WidgetKind::Image {
                    path: String::from(SCOPE_MASK_PATH),
                    value: None,
                    region: None,
                    border: 0,
                    tint: (1.0, 1.0, 1.0, 1.0),
                    fit: ImageFit::Contain,
                    pad_color: Some((0.015, 0.015, 0.024, 0.98)),
                },
                ..Widget::new("scope_mask", WidgetKind::Panel { frame: false })
            },
            Widget {
                id: String::from("scope_h_line"),
                anchor: Anchor::Center,
                pos: (0, 0),
                size: Some((660, 3)),
                show: Some(String::from("scoped")),
                kind: WidgetKind::Fill {
                    color: (0.04, 0.04, 0.05, 0.92),
                    alpha_value: None,
                },
                ..Widget::new("scope_h_line", WidgetKind::Panel { frame: false })
            },
            Widget {
                id: String::from("scope_v_line"),
                anchor: Anchor::Center,
                pos: (0, 0),
                size: Some((3, 660)),
                show: Some(String::from("scoped")),
                kind: WidgetKind::Fill {
                    color: (0.04, 0.04, 0.05, 0.92),
                    alpha_value: None,
                },
                ..Widget::new("scope_v_line", WidgetKind::Panel { frame: false })
            },
            Widget {
                id: String::from("scope_tick_l"),
                anchor: Anchor::Center,
                pos: (-48, 0),
                size: Some((3, 14)),
                show: Some(String::from("scoped")),
                kind: WidgetKind::Fill {
                    color: (0.04, 0.04, 0.05, 0.92),
                    alpha_value: None,
                },
                ..Widget::new("scope_tick_l", WidgetKind::Panel { frame: false })
            },
            Widget {
                id: String::from("scope_tick_r"),
                anchor: Anchor::Center,
                pos: (48, 0),
                size: Some((3, 14)),
                show: Some(String::from("scoped")),
                kind: WidgetKind::Fill {
                    color: (0.04, 0.04, 0.05, 0.92),
                    alpha_value: None,
                },
                ..Widget::new("scope_tick_r", WidgetKind::Panel { frame: false })
            },
            Widget {
                id: String::from("scope_tick_b"),
                anchor: Anchor::Center,
                pos: (0, 48),
                size: Some((14, 3)),
                show: Some(String::from("scoped")),
                kind: WidgetKind::Fill {
                    color: (0.04, 0.04, 0.05, 0.92),
                    alpha_value: None,
                },
                ..Widget::new("scope_tick_b", WidgetKind::Panel { frame: false })
            },
            Widget {
                id: String::from("scope_dot"),
                anchor: Anchor::Center,
                pos: (0, 0),
                size: Some((7, 7)),
                show: Some(String::from("scoped")),
                kind: WidgetKind::Fill {
                    color: (0.95, 0.16, 0.16, 1.0),
                    alpha_value: None,
                },
                ..Widget::new("scope_dot", WidgetKind::Panel { frame: false })
            },
            Widget {
                id: String::from("scope_status"),
                anchor: Anchor::Bottom,
                pos: (0, -24),
                size: Some((280, 24)),
                show: Some(String::from("scoped")),
                style: WidgetStyle {
                    text: Some([0.98, 0.84, 0.32, 0.95]),
                    ..WidgetStyle::default()
                },
                kind: WidgetKind::Text {
                    format: String::from("{weapon_name}  ·  탄약 {ammo} / {magazine}"),
                    scale: 0.95,
                    align: TextAlign::Center,
                },
                ..Widget::new("scope_status", WidgetKind::Panel { frame: false })
            },
        ],
    }
}

/// 3) 일시정지 (`pause`) — modal · pause · cursor.
fn pause_screen() -> Screen {
    Screen {
        version: FORMAT_VERSION,
        name: String::from("일시정지"),
        transition: Some(Transition {
            kind: TransitionKind::Pop,
            ms: 160,
        }),
        modal: true,
        pause: true,
        cursor: true,
        widgets: vec![Widget {
            id: String::from("pause_card"),
            anchor: Anchor::Center,
            pos: (0, 0),
            size: Some((340, 342)),
            show: None,
            stack: None,
            skin: Some(String::from("loot_panel")),
            style: WidgetStyle::default(),
            kind: WidgetKind::Panel { frame: true },
            children: vec![
                Widget {
                    id: String::from("pause_header_bar"),
                    anchor: Anchor::Top,
                    pos: (0, 0),
                    size: Some((340, 8)),
                    kind: WidgetKind::Fill {
                        color: (1.0, 0.80, 0.14, 1.0),
                        alpha_value: None,
                    },
                    ..Widget::new("pause_header_bar", WidgetKind::Panel { frame: false })
                },
                Widget {
                    id: String::from("pause_title"),
                    anchor: Anchor::Top,
                    pos: (0, 24),
                    size: Some((300, 36)),
                    style: WidgetStyle {
                        text: Some([1.0, 0.80, 0.14, 1.0]),
                        ..WidgetStyle::default()
                    },
                    kind: WidgetKind::Text {
                        format: String::from("일시정지"),
                        scale: 1.7,
                        align: TextAlign::Center,
                    },
                    ..Widget::new("pause_title", WidgetKind::Panel { frame: false })
                },
                Widget {
                    id: String::from("pause_goal"),
                    anchor: Anchor::Top,
                    pos: (0, 68),
                    size: Some((300, 22)),
                    style: WidgetStyle {
                        text: Some([0.76, 0.80, 0.86, 1.0]),
                        ..WidgetStyle::default()
                    },
                    kind: WidgetKind::Text {
                        format: String::from("{objective_text}"),
                        scale: 0.90,
                        align: TextAlign::Center,
                    },
                    ..Widget::new("pause_goal", WidgetKind::Panel { frame: false })
                },
                Widget {
                    id: String::from("pause_buttons"),
                    anchor: Anchor::Bottom,
                    pos: (0, -20),
                    size: Some((250, 212)),
                    stack: Some(Stack {
                        dir: StackDir::Column,
                        gap: 12,
                        pad: 0,
                        align: StackAlign::Center,
                    }),
                    show: None,
                    style: WidgetStyle::default(),
                    skin: None,
                    kind: WidgetKind::Panel { frame: false },
                    children: vec![
                        Widget {
                            id: String::from("btn_resume"),
                            anchor: Anchor::TopLeft,
                            pos: (0, 0),
                            size: Some((250, 44)),
                            skin: Some(String::from("loot_btn_primary")),
                            kind: WidgetKind::Button {
                                label: String::from("계속하기"),
                                event: String::from("resume"),
                                args: Vec::new(),
                            },
                            ..Widget::new("btn_resume", WidgetKind::Panel { frame: false })
                        },
                        Widget {
                            id: String::from("btn_open_settings"),
                            anchor: Anchor::TopLeft,
                            pos: (0, 0),
                            size: Some((250, 44)),
                            kind: WidgetKind::Button {
                                label: String::from("환경 설정"),
                                event: String::from("open_screen"),
                                args: vec![Value::Text(String::from("settings"))],
                            },
                            ..Widget::new("btn_open_settings", WidgetKind::Panel { frame: false })
                        },
                        Widget {
                            id: String::from("btn_restart"),
                            anchor: Anchor::TopLeft,
                            pos: (0, 0),
                            size: Some((250, 44)),
                            kind: WidgetKind::Button {
                                label: String::from("처음부터 다시"),
                                event: String::from("restart"),
                                args: Vec::new(),
                            },
                            ..Widget::new("btn_restart", WidgetKind::Panel { frame: false })
                        },
                        Widget {
                            id: String::from("btn_observe"),
                            anchor: Anchor::TopLeft,
                            pos: (0, 0),
                            size: Some((250, 44)),
                            kind: WidgetKind::Button {
                                label: String::from("관찰 모드로"),
                                event: String::from("quit_to_observe"),
                                args: Vec::new(),
                            },
                            ..Widget::new("btn_observe", WidgetKind::Panel { frame: false })
                        },
                    ],
                },
            ],
        }],
    }
}

/// 4) 환경 설정 (`settings`) — 화면 크기 · 마우스 감도 · 크로스헤어 설정 + 실시간 미리보기.
fn settings_screen() -> Screen {
    Screen {
        version: FORMAT_VERSION,
        name: String::from("환경 설정"),
        transition: Some(Transition {
            kind: TransitionKind::Pop,
            ms: 160,
        }),
        modal: true,
        pause: true,
        cursor: true,
        widgets: vec![Widget {
            id: String::from("settings_card"),
            anchor: Anchor::Center,
            pos: (0, 0),
            size: Some((640, 564)),
            show: None,
            stack: None,
            skin: Some(String::from("loot_panel")),
            style: WidgetStyle::default(),
            kind: WidgetKind::Panel { frame: true },
            children: vec![
                // 상단 앰버 바 + 헤더
                Widget {
                    id: String::from("settings_top_bar"),
                    anchor: Anchor::Top,
                    pos: (0, 0),
                    size: Some((640, 6)),
                    kind: WidgetKind::Fill {
                        color: (1.0, 0.80, 0.14, 1.0),
                        alpha_value: None,
                    },
                    ..Widget::new("settings_top_bar", WidgetKind::Panel { frame: false })
                },
                Widget {
                    id: String::from("settings_eyebrow_bar"),
                    anchor: Anchor::TopLeft,
                    pos: (28, 24),
                    size: Some((28, 4)),
                    kind: WidgetKind::Fill {
                        color: (0.16, 0.86, 0.96, 1.0),
                        alpha_value: None,
                    },
                    ..Widget::new("settings_eyebrow_bar", WidgetKind::Panel { frame: false })
                },
                Widget {
                    id: String::from("settings_eyebrow"),
                    anchor: Anchor::TopLeft,
                    pos: (64, 15),
                    size: Some((240, 20)),
                    style: WidgetStyle {
                        text: Some([0.32, 0.92, 1.0, 1.0]),
                        ..WidgetStyle::default()
                    },
                    kind: WidgetKind::Text {
                        format: String::from("SYSTEM CONFIG"),
                        scale: 0.78,
                        align: TextAlign::Left,
                    },
                    ..Widget::new("settings_eyebrow", WidgetKind::Panel { frame: false })
                },
                Widget {
                    id: String::from("settings_title"),
                    anchor: Anchor::TopLeft,
                    pos: (28, 36),
                    size: Some((300, 34)),
                    style: WidgetStyle {
                        text: Some([0.98, 0.98, 0.96, 1.0]),
                        ..WidgetStyle::default()
                    },
                    kind: WidgetKind::Text {
                        format: String::from("환경 설정"),
                        scale: 1.55,
                        align: TextAlign::Left,
                    },
                    ..Widget::new("settings_title", WidgetKind::Panel { frame: false })
                },
                Widget {
                    id: String::from("btn_settings_close"),
                    anchor: Anchor::TopRight,
                    pos: (-28, 24),
                    size: Some((76, 36)),
                    kind: WidgetKind::Button {
                        label: String::from("닫기"),
                        event: String::from("close_screen"),
                        args: Vec::new(),
                    },
                    ..Widget::new("btn_settings_close", WidgetKind::Panel { frame: false })
                },
                Widget {
                    id: String::from("settings_div_1"),
                    anchor: Anchor::Top,
                    pos: (0, 78),
                    size: Some((584, 2)),
                    kind: WidgetKind::Fill {
                        color: (0.18, 0.24, 0.34, 0.90),
                        alpha_value: None,
                    },
                    ..Widget::new("settings_div_1", WidgetKind::Panel { frame: false })
                },
                // ── 섹션 1: 화면 크기 ──
                Widget {
                    id: String::from("display_section"),
                    anchor: Anchor::TopLeft,
                    pos: (28, 90),
                    size: Some((584, 114)),
                    show: None,
                    stack: None,
                    skin: None,
                    style: WidgetStyle::default(),
                    kind: WidgetKind::Panel { frame: false },
                    children: vec![
                        Widget {
                            id: String::from("display_accent"),
                            anchor: Anchor::TopLeft,
                            pos: (0, 4),
                            size: Some((4, 18)),
                            kind: WidgetKind::Fill {
                                color: (0.16, 0.86, 0.96, 1.0),
                                alpha_value: None,
                            },
                            ..Widget::new("display_accent", WidgetKind::Panel { frame: false })
                        },
                        Widget {
                            id: String::from("display_heading"),
                            anchor: Anchor::TopLeft,
                            pos: (12, 2),
                            size: Some((220, 22)),
                            style: WidgetStyle {
                                text: Some([0.32, 0.92, 1.0, 1.0]),
                                ..WidgetStyle::default()
                            },
                            kind: WidgetKind::Text {
                                format: String::from("화면 크기"),
                                scale: 0.96,
                                align: TextAlign::Left,
                            },
                            ..Widget::new("display_heading", WidgetKind::Panel { frame: false })
                        },
                        // 행 1: 화면 모드
                        Widget {
                            id: String::from("lbl_display_mode"),
                            anchor: Anchor::TopLeft,
                            pos: (12, 37),
                            size: Some((180, 24)),
                            kind: WidgetKind::Text {
                                format: String::from("화면 모드"),
                                scale: 0.90,
                                align: TextAlign::Left,
                            },
                            ..Widget::new("lbl_display_mode", WidgetKind::Panel { frame: false })
                        },
                        Widget {
                            id: String::from("btn_mode_prev"),
                            anchor: Anchor::TopLeft,
                            pos: (310, 32),
                            size: Some((38, 34)),
                            kind: WidgetKind::Button {
                                label: String::from("<"),
                                event: String::from("cycle_display_mode"),
                                args: vec![Value::Int(-1)],
                            },
                            ..Widget::new("btn_mode_prev", WidgetKind::Panel { frame: false })
                        },
                        Widget {
                            id: String::from("pill_display_mode"),
                            anchor: Anchor::TopLeft,
                            pos: (354, 32),
                            size: Some((186, 34)),
                            show: None,
                            stack: None,
                            skin: Some(String::from("loot_panel")),
                            style: WidgetStyle::default(),
                            kind: WidgetKind::Panel { frame: true },
                            children: vec![Widget {
                                id: String::from("val_display_mode"),
                                anchor: Anchor::Center,
                                pos: (0, 0),
                                size: Some((174, 24)),
                                kind: WidgetKind::Text {
                                    format: String::from("{display_mode}"),
                                    scale: 0.90,
                                    align: TextAlign::Center,
                                },
                                ..Widget::new(
                                    "val_display_mode",
                                    WidgetKind::Panel { frame: false },
                                )
                            }],
                        },
                        Widget {
                            id: String::from("btn_mode_next"),
                            anchor: Anchor::TopLeft,
                            pos: (546, 32),
                            size: Some((38, 34)),
                            kind: WidgetKind::Button {
                                label: String::from(">"),
                                event: String::from("cycle_display_mode"),
                                args: vec![Value::Int(1)],
                            },
                            ..Widget::new("btn_mode_next", WidgetKind::Panel { frame: false })
                        },
                        // 행 2: 해상도
                        Widget {
                            id: String::from("lbl_resolution"),
                            anchor: Anchor::TopLeft,
                            pos: (12, 79),
                            size: Some((180, 24)),
                            kind: WidgetKind::Text {
                                format: String::from("해상도"),
                                scale: 0.90,
                                align: TextAlign::Left,
                            },
                            ..Widget::new("lbl_resolution", WidgetKind::Panel { frame: false })
                        },
                        Widget {
                            id: String::from("btn_res_prev"),
                            anchor: Anchor::TopLeft,
                            pos: (310, 74),
                            size: Some((38, 34)),
                            kind: WidgetKind::Button {
                                label: String::from("<"),
                                event: String::from("cycle_resolution"),
                                args: vec![Value::Int(-1)],
                            },
                            ..Widget::new("btn_res_prev", WidgetKind::Panel { frame: false })
                        },
                        Widget {
                            id: String::from("pill_resolution"),
                            anchor: Anchor::TopLeft,
                            pos: (354, 74),
                            size: Some((186, 34)),
                            show: None,
                            stack: None,
                            skin: Some(String::from("loot_panel")),
                            style: WidgetStyle::default(),
                            kind: WidgetKind::Panel { frame: true },
                            children: vec![Widget {
                                id: String::from("val_resolution"),
                                anchor: Anchor::Center,
                                pos: (0, 0),
                                size: Some((174, 24)),
                                style: WidgetStyle {
                                    text: Some([1.0, 0.84, 0.30, 1.0]),
                                    ..WidgetStyle::default()
                                },
                                kind: WidgetKind::Text {
                                    format: String::from("{resolution_label}"),
                                    scale: 0.90,
                                    align: TextAlign::Center,
                                },
                                ..Widget::new("val_resolution", WidgetKind::Panel { frame: false })
                            }],
                        },
                        Widget {
                            id: String::from("btn_res_next"),
                            anchor: Anchor::TopLeft,
                            pos: (546, 74),
                            size: Some((38, 34)),
                            kind: WidgetKind::Button {
                                label: String::from(">"),
                                event: String::from("cycle_resolution"),
                                args: vec![Value::Int(1)],
                            },
                            ..Widget::new("btn_res_next", WidgetKind::Panel { frame: false })
                        },
                    ],
                },
                Widget {
                    id: String::from("settings_div_2"),
                    anchor: Anchor::Top,
                    pos: (0, 214),
                    size: Some((584, 2)),
                    kind: WidgetKind::Fill {
                        color: (0.18, 0.24, 0.34, 0.90),
                        alpha_value: None,
                    },
                    ..Widget::new("settings_div_2", WidgetKind::Panel { frame: false })
                },
                // ── 섹션 2: 마우스 감도 ──
                Widget {
                    id: String::from("mouse_section"),
                    anchor: Anchor::TopLeft,
                    pos: (28, 226),
                    size: Some((584, 102)),
                    show: None,
                    stack: None,
                    skin: None,
                    style: WidgetStyle::default(),
                    kind: WidgetKind::Panel { frame: false },
                    children: vec![
                        Widget {
                            id: String::from("mouse_accent"),
                            anchor: Anchor::TopLeft,
                            pos: (0, 4),
                            size: Some((4, 18)),
                            kind: WidgetKind::Fill {
                                color: (1.0, 0.80, 0.14, 1.0),
                                alpha_value: None,
                            },
                            ..Widget::new("mouse_accent", WidgetKind::Panel { frame: false })
                        },
                        Widget {
                            id: String::from("mouse_heading"),
                            anchor: Anchor::TopLeft,
                            pos: (12, 2),
                            size: Some((220, 22)),
                            style: WidgetStyle {
                                text: Some([1.0, 0.80, 0.14, 1.0]),
                                ..WidgetStyle::default()
                            },
                            kind: WidgetKind::Text {
                                format: String::from("마우스 감도"),
                                scale: 0.96,
                                align: TextAlign::Left,
                            },
                            ..Widget::new("mouse_heading", WidgetKind::Panel { frame: false })
                        },
                        // 행 1: 일반 감도
                        Widget {
                            id: String::from("lbl_mouse_sens"),
                            anchor: Anchor::TopLeft,
                            pos: (12, 35),
                            size: Some((160, 24)),
                            kind: WidgetKind::Text {
                                format: String::from("일반 감도"),
                                scale: 0.90,
                                align: TextAlign::Left,
                            },
                            ..Widget::new("lbl_mouse_sens", WidgetKind::Panel { frame: false })
                        },
                        Widget {
                            id: String::from("btn_sens_down"),
                            anchor: Anchor::TopLeft,
                            pos: (214, 32),
                            size: Some((36, 30)),
                            kind: WidgetKind::Button {
                                label: String::from("-"),
                                event: String::from("step_mouse_sens"),
                                args: vec![Value::Float(-0.1)],
                            },
                            ..Widget::new("btn_sens_down", WidgetKind::Panel { frame: false })
                        },
                        Widget {
                            id: String::from("bar_mouse_sens"),
                            anchor: Anchor::TopLeft,
                            pos: (258, 40),
                            size: Some((212, 14)),
                            kind: WidgetKind::Bar {
                                value: String::from("mouse_sens_ratio"),
                                dir: BarDir::LeftToRight,
                                color: (0.16, 0.86, 0.96, 1.0),
                            },
                            ..Widget::new("bar_mouse_sens", WidgetKind::Panel { frame: false })
                        },
                        Widget {
                            id: String::from("btn_sens_up"),
                            anchor: Anchor::TopLeft,
                            pos: (478, 32),
                            size: Some((36, 30)),
                            kind: WidgetKind::Button {
                                label: String::from("+"),
                                event: String::from("step_mouse_sens"),
                                args: vec![Value::Float(0.1)],
                            },
                            ..Widget::new("btn_sens_up", WidgetKind::Panel { frame: false })
                        },
                        Widget {
                            id: String::from("val_mouse_sens"),
                            anchor: Anchor::TopLeft,
                            pos: (520, 35),
                            size: Some((64, 24)),
                            style: WidgetStyle {
                                text: Some([0.42, 0.94, 1.0, 1.0]),
                                ..WidgetStyle::default()
                            },
                            kind: WidgetKind::Text {
                                format: String::from("{mouse_sens:.2}"),
                                scale: 0.92,
                                align: TextAlign::Right,
                            },
                            ..Widget::new("val_mouse_sens", WidgetKind::Panel { frame: false })
                        },
                        // 행 2: 조준(ADS) 감도
                        Widget {
                            id: String::from("lbl_ads_sens"),
                            anchor: Anchor::TopLeft,
                            pos: (12, 71),
                            size: Some((160, 24)),
                            kind: WidgetKind::Text {
                                format: String::from("조준(ADS) 감도"),
                                scale: 0.90,
                                align: TextAlign::Left,
                            },
                            ..Widget::new("lbl_ads_sens", WidgetKind::Panel { frame: false })
                        },
                        Widget {
                            id: String::from("btn_ads_down"),
                            anchor: Anchor::TopLeft,
                            pos: (214, 68),
                            size: Some((36, 30)),
                            kind: WidgetKind::Button {
                                label: String::from("-"),
                                event: String::from("step_ads_sens"),
                                args: vec![Value::Float(-0.05)],
                            },
                            ..Widget::new("btn_ads_down", WidgetKind::Panel { frame: false })
                        },
                        Widget {
                            id: String::from("bar_ads_sens"),
                            anchor: Anchor::TopLeft,
                            pos: (258, 76),
                            size: Some((212, 14)),
                            kind: WidgetKind::Bar {
                                value: String::from("ads_sens_ratio"),
                                dir: BarDir::LeftToRight,
                                color: (1.0, 0.80, 0.14, 1.0),
                            },
                            ..Widget::new("bar_ads_sens", WidgetKind::Panel { frame: false })
                        },
                        Widget {
                            id: String::from("btn_ads_up"),
                            anchor: Anchor::TopLeft,
                            pos: (478, 68),
                            size: Some((36, 30)),
                            kind: WidgetKind::Button {
                                label: String::from("+"),
                                event: String::from("step_ads_sens"),
                                args: vec![Value::Float(0.05)],
                            },
                            ..Widget::new("btn_ads_up", WidgetKind::Panel { frame: false })
                        },
                        Widget {
                            id: String::from("val_ads_sens"),
                            anchor: Anchor::TopLeft,
                            pos: (520, 71),
                            size: Some((64, 24)),
                            style: WidgetStyle {
                                text: Some([1.0, 0.84, 0.30, 1.0]),
                                ..WidgetStyle::default()
                            },
                            kind: WidgetKind::Text {
                                format: String::from("{ads_sens:.2}"),
                                scale: 0.92,
                                align: TextAlign::Right,
                            },
                            ..Widget::new("val_ads_sens", WidgetKind::Panel { frame: false })
                        },
                    ],
                },
                Widget {
                    id: String::from("settings_div_3"),
                    anchor: Anchor::Top,
                    pos: (0, 338),
                    size: Some((584, 2)),
                    kind: WidgetKind::Fill {
                        color: (0.18, 0.24, 0.34, 0.90),
                        alpha_value: None,
                    },
                    ..Widget::new("settings_div_3", WidgetKind::Panel { frame: false })
                },
                // ── 섹션 3: 크로스헤어 설정 + 실시간 미리보기 ──
                Widget {
                    id: String::from("crosshair_section"),
                    anchor: Anchor::TopLeft,
                    pos: (28, 350),
                    size: Some((584, 138)),
                    show: None,
                    stack: None,
                    skin: None,
                    style: WidgetStyle::default(),
                    kind: WidgetKind::Panel { frame: false },
                    children: vec![
                        Widget {
                            id: String::from("xhair_accent"),
                            anchor: Anchor::TopLeft,
                            pos: (0, 4),
                            size: Some((4, 18)),
                            kind: WidgetKind::Fill {
                                color: (0.72, 0.42, 1.0, 1.0),
                                alpha_value: None,
                            },
                            ..Widget::new("xhair_accent", WidgetKind::Panel { frame: false })
                        },
                        Widget {
                            id: String::from("xhair_heading"),
                            anchor: Anchor::TopLeft,
                            pos: (12, 2),
                            size: Some((220, 22)),
                            style: WidgetStyle {
                                text: Some([0.82, 0.64, 1.0, 1.0]),
                                ..WidgetStyle::default()
                            },
                            kind: WidgetKind::Text {
                                format: String::from("크로스헤어"),
                                scale: 0.96,
                                align: TextAlign::Left,
                            },
                            ..Widget::new("xhair_heading", WidgetKind::Panel { frame: false })
                        },
                        // 행 1: 색상
                        Widget {
                            id: String::from("lbl_xhair_color"),
                            anchor: Anchor::TopLeft,
                            pos: (12, 36),
                            size: Some((116, 24)),
                            kind: WidgetKind::Text {
                                format: String::from("색상"),
                                scale: 0.90,
                                align: TextAlign::Left,
                            },
                            ..Widget::new("lbl_xhair_color", WidgetKind::Panel { frame: false })
                        },
                        Widget {
                            id: String::from("btn_xhair_color_prev"),
                            anchor: Anchor::TopLeft,
                            pos: (192, 32),
                            size: Some((36, 32)),
                            kind: WidgetKind::Button {
                                label: String::from("<"),
                                event: String::from("cycle_crosshair_color"),
                                args: vec![Value::Int(-1)],
                            },
                            ..Widget::new(
                                "btn_xhair_color_prev",
                                WidgetKind::Panel { frame: false },
                            )
                        },
                        Widget {
                            id: String::from("pill_xhair_color"),
                            anchor: Anchor::TopLeft,
                            pos: (234, 32),
                            size: Some((148, 32)),
                            show: None,
                            stack: None,
                            skin: Some(String::from("loot_panel")),
                            style: WidgetStyle::default(),
                            kind: WidgetKind::Panel { frame: true },
                            children: vec![Widget {
                                id: String::from("val_xhair_color"),
                                anchor: Anchor::Center,
                                pos: (0, 0),
                                size: Some((136, 22)),
                                style: WidgetStyle {
                                    text: Some([0.32, 0.92, 1.0, 1.0]),
                                    ..WidgetStyle::default()
                                },
                                kind: WidgetKind::Text {
                                    format: String::from("{crosshair_color_name}"),
                                    scale: 0.88,
                                    align: TextAlign::Center,
                                },
                                ..Widget::new("val_xhair_color", WidgetKind::Panel { frame: false })
                            }],
                        },
                        Widget {
                            id: String::from("btn_xhair_color_next"),
                            anchor: Anchor::TopLeft,
                            pos: (388, 32),
                            size: Some((36, 32)),
                            kind: WidgetKind::Button {
                                label: String::from(">"),
                                event: String::from("cycle_crosshair_color"),
                                args: vec![Value::Int(1)],
                            },
                            ..Widget::new(
                                "btn_xhair_color_next",
                                WidgetKind::Panel { frame: false },
                            )
                        },
                        // 행 2: 조준선 간격
                        Widget {
                            id: String::from("lbl_xhair_gap"),
                            anchor: Anchor::TopLeft,
                            pos: (12, 73),
                            size: Some((116, 24)),
                            kind: WidgetKind::Text {
                                format: String::from("조준선 간격"),
                                scale: 0.90,
                                align: TextAlign::Left,
                            },
                            ..Widget::new("lbl_xhair_gap", WidgetKind::Panel { frame: false })
                        },
                        Widget {
                            id: String::from("btn_xhair_gap_down"),
                            anchor: Anchor::TopLeft,
                            pos: (192, 70),
                            size: Some((36, 30)),
                            kind: WidgetKind::Button {
                                label: String::from("-"),
                                event: String::from("step_crosshair_gap"),
                                args: vec![Value::Float(-0.1)],
                            },
                            ..Widget::new("btn_xhair_gap_down", WidgetKind::Panel { frame: false })
                        },
                        Widget {
                            id: String::from("bar_xhair_gap"),
                            anchor: Anchor::TopLeft,
                            pos: (236, 78),
                            size: Some((96, 14)),
                            kind: WidgetKind::Bar {
                                value: String::from("crosshair_gap_ratio"),
                                dir: BarDir::LeftToRight,
                                color: (0.72, 0.42, 1.0, 1.0),
                            },
                            ..Widget::new("bar_xhair_gap", WidgetKind::Panel { frame: false })
                        },
                        Widget {
                            id: String::from("btn_xhair_gap_up"),
                            anchor: Anchor::TopLeft,
                            pos: (340, 70),
                            size: Some((36, 30)),
                            kind: WidgetKind::Button {
                                label: String::from("+"),
                                event: String::from("step_crosshair_gap"),
                                args: vec![Value::Float(0.1)],
                            },
                            ..Widget::new("btn_xhair_gap_up", WidgetKind::Panel { frame: false })
                        },
                        Widget {
                            id: String::from("val_xhair_gap"),
                            anchor: Anchor::TopLeft,
                            pos: (380, 73),
                            size: Some((44, 24)),
                            kind: WidgetKind::Text {
                                format: String::from("{crosshair_gap_px}px"),
                                scale: 0.88,
                                align: TextAlign::Right,
                            },
                            ..Widget::new("val_xhair_gap", WidgetKind::Panel { frame: false })
                        },
                        // 행 3: 중앙 점 토글
                        Widget {
                            id: String::from("lbl_xhair_dot"),
                            anchor: Anchor::TopLeft,
                            pos: (12, 109),
                            size: Some((116, 24)),
                            kind: WidgetKind::Text {
                                format: String::from("중앙 점"),
                                scale: 0.90,
                                align: TextAlign::Left,
                            },
                            ..Widget::new("lbl_xhair_dot", WidgetKind::Panel { frame: false })
                        },
                        Widget {
                            id: String::from("btn_xhair_dot_toggle"),
                            anchor: Anchor::TopLeft,
                            pos: (296, 106),
                            size: Some((128, 30)),
                            kind: WidgetKind::Button {
                                label: String::from("{crosshair_dot_label}"),
                                event: String::from("toggle_crosshair_dot"),
                                args: Vec::new(),
                            },
                            ..Widget::new(
                                "btn_xhair_dot_toggle",
                                WidgetKind::Panel { frame: false },
                            )
                        },
                        // 우측 실시간 크로스헤어 미리보기 카드
                        Widget {
                            id: String::from("xhair_preview_card"),
                            anchor: Anchor::TopRight,
                            pos: (0, 28),
                            size: Some((144, 108)),
                            show: None,
                            stack: None,
                            skin: Some(String::from("loot_panel")),
                            style: WidgetStyle::default(),
                            kind: WidgetKind::Panel { frame: true },
                            children: vec![
                                Widget {
                                    id: String::from("xhair_preview_tag"),
                                    anchor: Anchor::TopLeft,
                                    pos: (10, 6),
                                    size: Some((124, 18)),
                                    style: WidgetStyle {
                                        text: Some([0.62, 0.70, 0.80, 0.95]),
                                        ..WidgetStyle::default()
                                    },
                                    kind: WidgetKind::Text {
                                        format: String::from("미리보기"),
                                        scale: 0.76,
                                        align: TextAlign::Left,
                                    },
                                    ..Widget::new(
                                        "xhair_preview_tag",
                                        WidgetKind::Panel { frame: false },
                                    )
                                },
                                Widget {
                                    id: String::from("xhair_preview_reticle"),
                                    anchor: Anchor::Center,
                                    pos: (0, 8),
                                    size: Some((56, 56)),
                                    show: None,
                                    stack: None,
                                    skin: None,
                                    style: WidgetStyle::default(),
                                    kind: WidgetKind::Crosshair {
                                        spread: String::from("crosshair_gap_ratio"),
                                        invert: false,
                                        hit: None,
                                        color: (0.24, 0.94, 1.0, 1.0),
                                        hit_color: (1.0, 0.24, 0.24, 1.0),
                                        thickness: 2.5,
                                        length: 11.0,
                                        gap: 4.0,
                                        dot: false,
                                    },
                                    children: vec![Widget {
                                        id: String::from("xhair_preview_dot"),
                                        anchor: Anchor::Center,
                                        pos: (0, 0),
                                        size: Some((4, 4)),
                                        show: Some(String::from("crosshair_dot")),
                                        kind: WidgetKind::Fill {
                                            color: (0.24, 0.94, 1.0, 1.0),
                                            alpha_value: None,
                                        },
                                        ..Widget::new(
                                            "xhair_preview_dot",
                                            WidgetKind::Panel { frame: false },
                                        )
                                    }],
                                },
                            ],
                        },
                    ],
                },
                // ── 하단 액션 버튼 바 ──
                Widget {
                    id: String::from("btn_settings_reset"),
                    anchor: Anchor::BottomLeft,
                    pos: (28, -18),
                    size: Some((136, 40)),
                    kind: WidgetKind::Button {
                        label: String::from("기본값 복원"),
                        event: String::from("reset_settings"),
                        args: Vec::new(),
                    },
                    ..Widget::new("btn_settings_reset", WidgetKind::Panel { frame: false })
                },
                Widget {
                    id: String::from("btn_settings_cancel"),
                    anchor: Anchor::BottomRight,
                    pos: (-184, -18),
                    size: Some((100, 40)),
                    kind: WidgetKind::Button {
                        label: String::from("취소"),
                        event: String::from("close_screen"),
                        args: Vec::new(),
                    },
                    ..Widget::new("btn_settings_cancel", WidgetKind::Panel { frame: false })
                },
                Widget {
                    id: String::from("btn_settings_apply"),
                    anchor: Anchor::BottomRight,
                    pos: (-28, -18),
                    size: Some((146, 40)),
                    skin: Some(String::from("loot_btn_primary")),
                    kind: WidgetKind::Button {
                        label: String::from("적용 및 저장"),
                        event: String::from("apply_settings"),
                        args: Vec::new(),
                    },
                    ..Widget::new("btn_settings_apply", WidgetKind::Panel { frame: false })
                },
            ],
        }],
    }
}

/// 4) 승패 결과 (`result`) — 승리/패배 + 처음부터·관찰로.
fn result_screen() -> Screen {
    Screen {
        version: FORMAT_VERSION,
        name: String::from("게임 결과"),
        transition: Some(Transition {
            kind: TransitionKind::Slide,
            ms: 200,
        }),
        modal: true,
        pause: true,
        cursor: true,
        widgets: vec![Widget {
            id: String::from("result_card"),
            anchor: Anchor::Center,
            pos: (0, 0),
            size: Some((380, 260)),
            show: None,
            stack: None,
            skin: Some(String::from("loot_panel")),
            style: WidgetStyle::default(),
            kind: WidgetKind::Panel { frame: true },
            children: vec![
                Widget {
                    id: String::from("win_strip"),
                    anchor: Anchor::Top,
                    pos: (0, 0),
                    size: Some((380, 10)),
                    show: Some(String::from("won")),
                    kind: WidgetKind::Fill {
                        color: (1.0, 0.80, 0.14, 1.0),
                        alpha_value: None,
                    },
                    ..Widget::new("win_strip", WidgetKind::Panel { frame: false })
                },
                Widget {
                    id: String::from("lose_strip"),
                    anchor: Anchor::Top,
                    pos: (0, 0),
                    size: Some((380, 10)),
                    show: Some(String::from("lost")),
                    kind: WidgetKind::Fill {
                        color: (0.96, 0.24, 0.28, 1.0),
                        alpha_value: None,
                    },
                    ..Widget::new("lose_strip", WidgetKind::Panel { frame: false })
                },
                Widget {
                    id: String::from("win_title"),
                    anchor: Anchor::Top,
                    pos: (0, 26),
                    size: Some((340, 48)),
                    show: Some(String::from("won")),
                    style: WidgetStyle {
                        text: Some([1.0, 0.84, 0.24, 1.0]),
                        ..WidgetStyle::default()
                    },
                    kind: WidgetKind::Text {
                        format: String::from("승리!"),
                        scale: 2.35,
                        align: TextAlign::Center,
                    },
                    ..Widget::new("win_title", WidgetKind::Panel { frame: false })
                },
                Widget {
                    id: String::from("lose_title"),
                    anchor: Anchor::Top,
                    pos: (0, 26),
                    size: Some((340, 48)),
                    show: Some(String::from("lost")),
                    style: WidgetStyle {
                        text: Some([0.98, 0.34, 0.30, 1.0]),
                        ..WidgetStyle::default()
                    },
                    kind: WidgetKind::Text {
                        format: String::from("패배"),
                        scale: 2.35,
                        align: TextAlign::Center,
                    },
                    ..Widget::new("lose_title", WidgetKind::Panel { frame: false })
                },
                Widget {
                    id: String::from("result_detail"),
                    anchor: Anchor::Top,
                    pos: (0, 88),
                    size: Some((340, 24)),
                    style: WidgetStyle {
                        text: Some([0.82, 0.84, 0.88, 1.0]),
                        ..WidgetStyle::default()
                    },
                    kind: WidgetKind::Text {
                        format: String::from("{objective_text}  ·  남은 적 {enemies_left}"),
                        scale: 0.90,
                        align: TextAlign::Center,
                    },
                    ..Widget::new("result_detail", WidgetKind::Panel { frame: false })
                },
                Widget {
                    id: String::from("result_buttons"),
                    anchor: Anchor::Bottom,
                    pos: (0, -24),
                    size: Some((260, 98)),
                    stack: Some(Stack {
                        dir: StackDir::Column,
                        gap: 10,
                        pad: 0,
                        align: StackAlign::Center,
                    }),
                    show: None,
                    style: WidgetStyle::default(),
                    skin: None,
                    kind: WidgetKind::Panel { frame: false },
                    children: vec![
                        Widget {
                            id: String::from("btn_result_restart"),
                            anchor: Anchor::TopLeft,
                            pos: (0, 0),
                            size: Some((260, 44)),
                            skin: Some(String::from("loot_btn_primary")),
                            kind: WidgetKind::Button {
                                label: String::from("처음부터 다시"),
                                event: String::from("restart"),
                                args: Vec::new(),
                            },
                            ..Widget::new("btn_result_restart", WidgetKind::Panel { frame: false })
                        },
                        Widget {
                            id: String::from("btn_result_observe"),
                            anchor: Anchor::TopLeft,
                            pos: (0, 0),
                            size: Some((260, 44)),
                            kind: WidgetKind::Button {
                                label: String::from("관찰 모드로"),
                                event: String::from("quit_to_observe"),
                                args: Vec::new(),
                            },
                            ..Widget::new("btn_result_observe", WidgetKind::Panel { frame: false })
                        },
                    ],
                },
            ],
        }],
    }
}

/// 참고: 인자 있는 버튼 이벤트 생성 도우미(테스트·샘플용).
#[must_use]
pub fn sample_select_weapon_button(id: &str, slot: i64, label: &str) -> Widget {
    Widget {
        id: id.to_owned(),
        anchor: Anchor::TopLeft,
        pos: (0, 0),
        size: Some((120, 32)),
        kind: WidgetKind::Button {
            label: label.to_owned(),
            event: String::from("select_weapon"),
            args: vec![Value::Int(slot)],
        },
        ..Widget::new(id, WidgetKind::Panel { frame: false })
    }
}
