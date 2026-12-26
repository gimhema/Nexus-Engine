//! 화면 — 왼쪽 목록, 가운데 듣고 고르기, 오른쪽 만지기.

use nexus_render_wgpu::egui::{self, Color32, RichText};
use nexus_sound::analyze::BANDS;
use nexus_sound::spec::{
    Color, Dust, Filter, FilterKind, Layer, Master, Material, Modal, Noise, Sample, Source, Tone,
    Wave,
};
use nexus_sound::{Clip, Sound};

use crate::picture::Picture;
use crate::state::{NewSound, State, Take};

const GOOD: Color32 = Color32::from_rgb(120, 210, 140);
const WARN: Color32 = Color32::from_rgb(240, 190, 90);
const BAD: Color32 = Color32::from_rgb(240, 110, 100);
/// 그림의 크기 (화소). 화면에서는 폭에 맞춰 늘인다.
const PICTURE: (usize, usize, usize) = (640, 70, 130);

/// 그림을 텍스처로 들고 있는 자리.
#[derive(Default)]
pub struct View {
    current: Option<egui::TextureHandle>,
    original: Option<egui::TextureHandle>,
    revision: u64,
}

pub fn show(ui: &mut egui::Ui, state: &mut State, view: &mut View) {
    let ctx = ui.ctx().clone();
    shortcuts(&ctx, state);
    top(ui, state);
    status(ui, state);
    list(ui, state);
    inspector(ui, state);
    egui::CentralPanel::default().show(ui, |ui| {
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| listen(ui, state, view));
    });
    new_sound(&ctx, state);

    // 손을 떼면 되돌리기에 적고, 바뀌었으면 들려준다
    let busy = ctx.egui_is_using_pointer() || ctx.egui_wants_keyboard_input();
    state.refresh();
    if !busy {
        let changed = state.unsettled();
        state.settle();
        if changed && state.auto_play {
            state.play_current();
        }
    }
}

fn shortcuts(ctx: &egui::Context, state: &mut State) {
    use egui::{Key, KeyboardShortcut, Modifiers};
    let ctrl = |key| KeyboardShortcut::new(Modifiers::COMMAND, key);
    let (save, export) = ctx.input_mut(|i| {
        (
            i.consume_shortcut(&ctrl(Key::S)),
            i.consume_shortcut(&ctrl(Key::E)),
        )
    });
    if save {
        state.save();
    }
    if export {
        state.export();
    }
    if ctx.egui_wants_keyboard_input() || state.new_sound.is_some() {
        return;
    }
    let pressed = ctx.input_mut(|i| {
        if i.consume_shortcut(&ctrl(Key::Z)) {
            Some(Key::Z)
        } else if i.consume_shortcut(&ctrl(Key::Y)) {
            Some(Key::Y)
        } else {
            [
                Key::Space,
                Key::Escape,
                Key::B,
                Key::Num1,
                Key::Num2,
                Key::Num3,
                Key::Num4,
                Key::Num5,
                Key::Num6,
                Key::Num7,
                Key::Num8,
                Key::Num9,
                Key::ArrowUp,
                Key::ArrowDown,
            ]
            .into_iter()
            .find(|k| i.consume_key(Modifiers::NONE, *k))
        }
    });
    match pressed {
        Some(Key::Z) => state.undo(),
        Some(Key::Y) => state.redo(),
        Some(Key::Space | Key::Num2) => state.play_current(),
        Some(Key::Num1) => state.play_original(),
        Some(Key::Escape) => state.stop(),
        Some(Key::B) => state.start_burst(false),
        Some(k @ (Key::ArrowUp | Key::ArrowDown)) => {
            let names: Vec<String> = visible(state).map(|s| s.name.clone()).collect();
            let at = names.iter().position(|n| *n == state.selected).unwrap_or(0);
            let to = if k == Key::ArrowUp {
                at.saturating_sub(1)
            } else {
                at + 1
            };
            if let Some(name) = names.get(to) {
                state.select(name);
                state.play_current();
            }
        }
        Some(k) => {
            let n = k.name().parse::<usize>().unwrap_or(0);
            if n >= 3 {
                state.play_take(n - 3);
            }
        }
        None => {}
    }
}

fn top(ui: &mut egui::Ui, state: &mut State) {
    egui::Panel::top("top").show(ui, |ui| {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button("＋ 새 소리").clicked() {
                state.new_sound = Some(NewSound {
                    folder: state.draft.folder.clone(),
                    base: state
                        .lib
                        .templates
                        .keys()
                        .next()
                        .cloned()
                        .unwrap_or_default(),
                    ..NewSound::default()
                });
            }
            ui.separator();
            let (undo, redo) = state.can_undo();
            if ui
                .add_enabled(undo, egui::Button::new("되돌리기"))
                .on_hover_text("Ctrl+Z")
                .clicked()
            {
                state.undo();
            }
            if ui
                .add_enabled(redo, egui::Button::new("다시"))
                .on_hover_text("Ctrl+Y")
                .clicked()
            {
                state.redo();
            }
            ui.separator();
            if ui
                .add_enabled(state.is_dirty(), egui::Button::new("저장"))
                .on_hover_text("Ctrl+S — 원본만 저장합니다. 게임 소리는 그대로입니다")
                .clicked()
            {
                state.save();
            }
            if ui
                .button(RichText::new("게임에 넣기").strong())
                .on_hover_text("Ctrl+E — 저장하고 변주까지 게임 폴더로 내보냅니다")
                .clicked()
            {
                state.export();
            }
            if ui
                .button("게임 소리 되돌리기")
                .on_hover_text("툴이 덮기 전의 소리를 게임에 다시 넣습니다. 원본은 그대로입니다")
                .clicked()
            {
                state.restore();
            }
            ui.separator();
            ui.checkbox(&mut state.auto_play, "고치면 바로 듣기");
            ui.checkbox(&mut state.matched, "크기 맞춰 견주기")
                .on_hover_text("큰 소리는 늘 더 좋게 들립니다. 견줄 때는 켜 두세요");
        });
        ui.add_space(4.0);
    });
}

fn status(ui: &mut egui::Ui, state: &mut State) {
    egui::Panel::bottom("status").show(ui, |ui| {
        ui.horizontal(|ui| {
            if let Some((bad, text)) = &state.status {
                ui.colored_label(if *bad { BAD } else { Color32::LIGHT_GRAY }, text);
            }
            if let Some(first) = state.lib.errors.first() {
                ui.colored_label(BAD, format!("읽지 못한 파일 {}개", state.lib.errors.len()))
                    .on_hover_text(first);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.weak("Space 지금 · 1 이전 · 3~ 후보 · B 연사 · Esc 멈춤 · ↑↓ 다음 소리");
            });
        });
    });
}

fn visible(state: &State) -> impl Iterator<Item = &Sound> {
    let mut all: Vec<&Sound> = state
        .lib
        .sounds
        .values()
        .filter(|s| s.name.contains(&state.search) || s.note.contains(&state.search))
        .collect();
    all.sort_by(|a, b| (&a.folder, &a.name).cmp(&(&b.folder, &b.name)));
    all.into_iter()
}

fn list(ui: &mut egui::Ui, state: &mut State) {
    egui::Panel::left("list")
        .default_size(270.0)
        .show(ui, |ui| {
            ui.add_space(4.0);
            ui.add(
                egui::TextEdit::singleline(&mut state.search)
                    .hint_text("이름·메모 찾기")
                    .desired_width(f32::INFINITY),
            );
            let (done, all) = (
                state.exported.values().filter(|v| **v).count(),
                state.lib.sounds.len(),
            );
            ui.weak(format!("게임 반영 {done} / {all}"));
            ui.separator();
            let rows: Vec<(String, String, String)> = visible(state)
                .map(|s| (s.folder.clone(), s.name.clone(), s.note.clone()))
                .collect();
            let mut pick = None;
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| {
                    let mut folder = "";
                    for (f, name, note) in &rows {
                        if f != folder {
                            ui.add_space(6.0);
                            ui.label(RichText::new(f).strong().color(WARN));
                            folder = f;
                        }
                        ui.horizontal(|ui| {
                            let (mark, color, tip) = if state.has_draft(name) {
                                ("●", WARN, "저장하지 않음")
                            } else if state.exported.get(name).copied().unwrap_or(false) {
                                ("●", GOOD, "게임에 들어 있음")
                            } else {
                                ("○", Color32::GRAY, "아직 게임에 넣지 않음")
                            };
                            ui.colored_label(color, mark).on_hover_text(tip);
                            if ui
                                .selectable_label(*name == state.selected, name)
                                .on_hover_text(note)
                                .clicked()
                            {
                                pick = Some(name.clone());
                            }
                        });
                    }
                });
            if let Some(name) = pick {
                state.select(&name);
                state.play_current();
            }
        });
}

// ── 듣고 고르기 ──────────────────────────────────────────────────────────────

fn listen(ui: &mut egui::Ui, state: &mut State, view: &mut View) {
    ui.horizontal_wrapped(|ui| {
        ui.heading(&state.draft.name);
        if state.is_dirty() {
            ui.colored_label(WARN, "저장하지 않음");
        }
    });
    ui.add(
        egui::TextEdit::singleline(&mut state.draft.note)
            .hint_text("의도·메모 — 이 소리가 무엇을 알려 줘야 하나")
            .desired_width(f32::INFINITY),
    );
    ui.add_space(6.0);

    // 두 그림의 가로가 같은 시간을 나타내야 견줄 수 있다
    let seconds = state
        .original
        .iter()
        .chain(&state.current)
        .map(|t| t.clip.seconds())
        .fold(0.05, f32::max);
    if view.revision != state.revision {
        view.revision = state.revision;
        let make = |name: &str, take: &Option<Take>| {
            take.as_ref()
                .map(|t| texture(ui.ctx(), name, &t.clip, seconds))
        };
        view.original = make("original", &state.original);
        view.current = make("current", &state.current);
    }

    let mut act: Option<Act> = None;
    if let Some(t) = &state.original {
        take_row(ui, "1", t, view.original.as_ref(), None, &mut act);
    } else {
        ui.weak("견줄 이전 게임 소리가 없습니다");
    }
    ui.add_space(4.0);
    if let Some(t) = &state.current {
        take_row(ui, "2", t, view.current.as_ref(), None, &mut act);
    }

    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.label("변주");
        for v in 0..state.draft.variants.min(8) {
            if ui
                .selectable_label(state.variant == v, format!("{}", v + 1))
                .clicked()
            {
                state.variant = v;
                act = Some(Act::Current);
            }
        }
        ui.separator();
        ui.label("연사");
        ui.add(egui::Slider::new(&mut state.burst_rate, 1.0..=15.0).suffix("발/초"));
        if ui.button("지금 (B)").clicked() {
            act = Some(Act::Burst(false));
        }
        if state.original.is_some() && ui.button("이전").clicked() {
            act = Some(Act::Burst(true));
        }
        if ui.button("멈춤").clicked() {
            act = Some(Act::Stop);
        }
    });
    if let Some(i) = state.solo {
        ui.horizontal(|ui| {
            ui.colored_label(
                WARN,
                format!("레이어 「{}」 만 듣는 중", state.draft.layers[i].name),
            );
            if ui.button("모두 듣기").clicked() {
                state.solo = None;
            }
        });
    }

    ui.separator();
    ui.horizontal_wrapped(|ui| {
        ui.strong("후보");
        ui.add(egui::Slider::new(&mut state.spread, 0.05..=1.0).text("다른 정도"));
        if ui
            .button("후보 셋 만들기")
            .on_hover_text("지금 소리에서 수치만 흔든 것 셋. 마음에 드는 것을 고르고 다시 만들기를 되풀이하세요")
            .clicked()
        {
            state.suggest();
        }
        if ui
            .button("지금 것 보관")
            .on_hover_text("고치기 전에 남겨 두고 나중에 견줍니다")
            .clicked()
        {
            state.keep_current();
        }
    });
    for (i, t) in state.takes.iter().enumerate() {
        take_row(ui, &format!("{}", i + 3), t, None, Some(i), &mut act);
    }

    ui.separator();
    ui.strong("검사");
    if state.issues.is_empty() {
        ui.colored_label(GOOD, "걸린 문제가 없습니다");
    }
    for issue in &state.issues {
        ui.colored_label(if issue.error { BAD } else { WARN }, &issue.text);
    }

    match act {
        Some(Act::Original) => state.play_original(),
        Some(Act::Current) => {
            state.refresh();
            state.play_current();
        }
        Some(Act::Take(i)) => state.play_take(i),
        Some(Act::Adopt(i)) => state.adopt(i),
        Some(Act::Drop(i)) => {
            state.takes.remove(i);
        }
        Some(Act::Burst(original)) => state.start_burst(original),
        Some(Act::Stop) => state.stop(),
        None => {}
    }
}

enum Act {
    Original,
    Current,
    Take(usize),
    Adopt(usize),
    Drop(usize),
    Burst(bool),
    Stop,
}

fn take_row(
    ui: &mut egui::Ui,
    key: &str,
    take: &Take,
    picture: Option<&egui::TextureHandle>,
    index: Option<usize>,
    act: &mut Option<Act>,
) {
    ui.horizontal_wrapped(|ui| {
        if ui
            .button(RichText::new(format!("▶ {}", take.label)).strong())
            .on_hover_text(format!("단축키 {key}"))
            .clicked()
        {
            *act = Some(match index {
                Some(i) => Act::Take(i),
                None if key == "1" => Act::Original,
                None => Act::Current,
            });
        }
        if let Some(i) = index {
            if ui.button("이걸로").clicked() {
                *act = Some(Act::Adopt(i));
            }
            if ui.small_button("빼기").clicked() {
                *act = Some(Act::Drop(i));
            }
        }
        let r = &take.report;
        ui.weak(format!(
            "{:.2}초 · 크기 {:.0}dB · 때림 {:.0}ms · 밝기 {:.0}Hz",
            r.seconds, r.loud, r.attack, r.bright
        ));
        bands(ui, &r.bands);
    });
    if let Some(t) = picture {
        let width = ui.available_width();
        ui.add(
            egui::Image::new(t)
                .maintain_aspect_ratio(false)
                .fit_to_exact_size(egui::vec2(width, 170.0)),
        );
    }
}

/// 대역마다의 몫을 막대로.
fn bands(ui: &mut egui::Ui, bands: &[f32; 5]) {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(70.0, 16.0), egui::Sense::hover());
    for (i, share) in bands.iter().enumerate() {
        let x = rect.left() + i as f32 * 14.0;
        let h = (share.sqrt() * rect.height()).max(1.0);
        ui.painter().rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(x, rect.bottom() - h),
                egui::pos2(x + 11.0, rect.bottom()),
            ),
            1.0,
            Color32::from_rgb(104, 180, 220),
        );
    }
    response.on_hover_ui(|ui| {
        for ((name, low, high), share) in BANDS.iter().zip(bands) {
            ui.label(format!(
                "{name} {low:.0}~{high:.0}Hz  {:.0}%",
                share * 100.0
            ));
        }
    });
}

fn texture(ctx: &egui::Context, name: &str, clip: &Clip, seconds: f32) -> egui::TextureHandle {
    let p = Picture::of(clip, seconds, PICTURE.0, PICTURE.1, PICTURE.2);
    let image = egui::ColorImage::from_rgba_unmultiplied([p.width, p.height], &p.rgba);
    ctx.load_texture(name, image, egui::TextureOptions::LINEAR)
}

// ── 만지기 ───────────────────────────────────────────────────────────────────

/// 수치 하나. 설명은 이름에 마우스를 올리면 나온다.
struct Knob<'a> {
    name: &'a str,
    unit: &'a str,
    tip: &'a str,
    range: (f32, f32),
    /// 0 근처를 촘촘하게 (주파수·시간).
    log: bool,
}

fn knob(
    name: &'static str,
    unit: &'static str,
    range: (f32, f32),
    tip: &'static str,
) -> Knob<'static> {
    Knob {
        name,
        unit,
        tip,
        range,
        log: matches!(unit, "Hz" | "초") || range.1 >= 1000.0,
    }
}

fn dial(ui: &mut egui::Ui, value: &mut f32, k: &Knob<'_>) {
    ui.horizontal(|ui| {
        ui.add_sized([92.0, 18.0], egui::Label::new(k.name).truncate())
            .on_hover_text(k.tip);
        let decimals = match k.unit {
            "초" => 3,
            "Hz" | "ms" => 1,
            _ => 2,
        };
        ui.spacing_mut().slider_width = 130.0;
        ui.add(
            egui::Slider::new(value, k.range.0..=k.range.1)
                .logarithmic(k.log)
                .smallest_positive(if k.unit == "Hz" { 20.0 } else { 0.001 })
                .max_decimals(decimals)
                .suffix(k.unit)
                .clamping(egui::SliderClamping::Never),
        );
    });
}

fn choose<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, all: &[(T, &str)]) {
    ui.horizontal_wrapped(|ui| {
        for (v, name) in all {
            ui.selectable_value(value, *v, *name);
        }
    });
}

fn inspector(ui: &mut egui::Ui, state: &mut State) {
    egui::Panel::right("inspector")
        .default_size(400.0)
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| {
                    overall(ui, &mut state.draft);
                    ui.separator();
                    layers(ui, state);
                    ui.separator();
                    master(ui, &mut state.draft.master);
                    ui.add_space(30.0);
                });
        });
}

fn overall(ui: &mut egui::Ui, s: &mut Sound) {
    ui.add_space(4.0);
    dial(
        ui,
        &mut s.seconds,
        &knob("길이", "초", (0.03, 4.0), "소리 전체의 길이"),
    );
    ui.horizontal(|ui| {
        ui.checkbox(&mut s.stereo, "스테레오")
            .on_hover_text("화면 소리·보상음에만. 자리가 있는 소리는 게임이 좌우를 정합니다");
        ui.checkbox(&mut s.looped, "끝없이 이어짐");
    });
    ui.horizontal(|ui| {
        ui.label("변주 수");
        ui.add(egui::Slider::new(&mut s.variants, 1..=8));
        ui.label("씨앗")
            .on_hover_text("바꾸면 노이즈의 결이 달라집니다");
        ui.add(egui::DragValue::new(&mut s.seed));
    });
    egui::CollapsingHeader::new("변주마다 흔드는 폭")
        .default_open(s.variants > 1)
        .show(ui, |ui| {
            let v = &mut s.vary;
            dial(
                ui,
                &mut v.pitch,
                &knob("음높이", "반음", (0.0, 4.0), "0.3~1 이 자연스럽습니다"),
            );
            dial(
                ui,
                &mut v.level,
                &knob(
                    "레이어 크기",
                    "dB",
                    (0.0, 6.0),
                    "레이어의 균형이 조금씩 달라집니다",
                ),
            );
            dial(
                ui,
                &mut v.time,
                &knob("시각", "ms", (0.0, 20.0), "레이어가 어긋나는 폭"),
            );
            dial(
                ui,
                &mut v.tone,
                &knob("음색", "옥타브", (0.0, 1.0), "필터가 움직이는 폭"),
            );
        });
}

fn layers(ui: &mut egui::Ui, state: &mut State) {
    enum Edit {
        Up(usize),
        Down(usize),
        Copy(usize),
        Remove(usize),
    }
    let mut edit = None;
    ui.horizontal(|ui| {
        ui.strong("레이어");
        ui.menu_button("＋ 추가", |ui| {
            for (name, source) in new_sources() {
                if ui.button(name).clicked() {
                    state.draft.layers.push(Layer {
                        name: name.split(' ').next().unwrap_or(name).to_owned(),
                        source,
                        env: nexus_sound::spec::Env {
                            decay: 0.1,
                            ..Default::default()
                        },
                        ..Layer::default()
                    });
                    ui.close();
                }
            }
        });
    });
    let samples: Vec<String> = state.lib.samples.names().map(str::to_owned).collect();
    let count = state.draft.layers.len();
    for (i, layer) in state.draft.layers.iter_mut().enumerate() {
        ui.push_id((&state.selected, i), |ui| {
            let id = ui.make_persistent_id("layer");
            egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, i == 0)
                .show_header(ui, |ui| {
                    let mut on = !layer.mute;
                    ui.checkbox(&mut on, "").on_hover_text("켜기·끄기");
                    layer.mute = !on;
                    let solo = state.solo == Some(i);
                    if ui
                        .selectable_label(solo, "혼자")
                        .on_hover_text("이 레이어만 듣기")
                        .clicked()
                    {
                        state.solo = (!solo).then_some(i);
                    }
                    ui.add(egui::TextEdit::singleline(&mut layer.name).desired_width(90.0));
                    ui.weak(layer.source.label());
                    ui.menu_button("편집", |ui| {
                        for (name, e) in [
                            ("위로", Edit::Up(i)),
                            ("아래로", Edit::Down(i)),
                            ("복제", Edit::Copy(i)),
                            ("지우기", Edit::Remove(i)),
                        ] {
                            if ui.button(name).clicked() {
                                edit = Some(e);
                                ui.close();
                            }
                        }
                    });
                })
                .body(|ui| layer_body(ui, layer, &samples));
        });
    }
    match edit {
        Some(Edit::Up(i)) if i > 0 => state.draft.layers.swap(i, i - 1),
        Some(Edit::Down(i)) if i + 1 < count => state.draft.layers.swap(i, i + 1),
        Some(Edit::Copy(i)) => {
            let copy = state.draft.layers[i].clone();
            state.draft.layers.insert(i + 1, copy);
        }
        Some(Edit::Remove(i)) => {
            state.draft.layers.remove(i);
            state.solo = None;
        }
        _ => {}
    }
}

fn new_sources() -> [(&'static str, Source); 5] {
    [
        ("음 — 저음 펀치·전자음·화음", Source::Tone(Tone::default())),
        ("노이즈 — 바람·폭발·총구", Source::Noise(Noise::default())),
        ("울림 — 금속·종·유리·나무", Source::Modal(Modal::default())),
        ("알갱이 — 스파크·파편·불꽃", Source::Dust(Dust::default())),
        (
            "녹음 — samples 폴더의 wav",
            Source::Sample(Sample::default()),
        ),
    ]
}

fn layer_body(ui: &mut egui::Ui, l: &mut Layer, samples: &[String]) {
    dial(
        ui,
        &mut l.gain,
        &knob("크기", "dB", (-40.0, 12.0), "다른 레이어와의 균형"),
    );
    match &mut l.source {
        Source::Tone(t) => {
            choose(
                ui,
                &mut t.wave,
                &[
                    (Wave::Sine, "사인"),
                    (Wave::Triangle, "삼각"),
                    (Wave::Saw, "톱니"),
                    (Wave::Square, "사각"),
                ],
            );
            dial(
                ui,
                &mut t.from,
                &knob("시작 높이", "Hz", (20.0, 12_000.0), "처음 음높이"),
            );
            dial(
                ui,
                &mut t.to,
                &knob("끝 높이", "Hz", (0.0, 12_000.0), "0 이면 움직이지 않습니다"),
            );
            dial(
                ui,
                &mut t.glide,
                &knob("옮겨 가기", "초", (0.0, 1.0), "짧으면 툭, 길면 스르르"),
            );
            dial(
                ui,
                &mut t.fm,
                &knob("변조", "", (0.0, 10.0), "올리면 금속·전기 느낌"),
            );
            if t.fm > 0.0 {
                dial(
                    ui,
                    &mut t.fm_ratio,
                    &knob(
                        "변조 비율",
                        "배",
                        (0.1, 12.0),
                        "정수면 맑고 어중간하면 거칩니다",
                    ),
                );
                dial(
                    ui,
                    &mut t.fm_decay,
                    &knob("변조 줄기", "초", (0.0, 1.0), "0 이면 끝까지 그대로"),
                );
            }
            dial(
                ui,
                &mut t.detune,
                &knob("퍼뜨리기", "센트", (0.0, 50.0), "여러 목소리로 두껍게"),
            );
        }
        Source::Noise(n) => choose(
            ui,
            &mut n.color,
            &[
                (Color::White, "날카로움"),
                (Color::Pink, "자연"),
                (Color::Brown, "우르릉"),
            ],
        ),
        Source::Modal(m) => {
            choose(
                ui,
                &mut m.material,
                &[
                    (Material::Metal, "쇠"),
                    (Material::Bell, "종"),
                    (Material::Glass, "유리"),
                    (Material::Tube, "관"),
                    (Material::Wood, "나무"),
                    (Material::Plastic, "플라스틱"),
                ],
            );
            dial(
                ui,
                &mut m.freq,
                &knob("높이", "Hz", (40.0, 8000.0), "낮을수록 크고 무거운 물체"),
            );
            dial(
                ui,
                &mut m.ring,
                &knob("울림 길이", "초", (0.005, 3.0), "짧으면 딸깍, 길면 댕"),
            );
            dial(
                ui,
                &mut m.hard,
                &knob("단단함", "", (0.0, 1.0), "높으면 쨍, 낮으면 툭"),
            );
        }
        Source::Dust(d) => {
            dial(
                ui,
                &mut d.rate,
                &knob(
                    "초당 개수",
                    "개",
                    (1.0, 3000.0),
                    "많으면 지글지글, 적으면 툭툭",
                ),
            );
            dial(
                ui,
                &mut d.thin,
                &knob("뜸해지기", "초", (0.0, 1.0), "0 이면 끝까지 고르게"),
            );
            dial(
                ui,
                &mut d.grain,
                &knob("알갱이", "ms", (0.05, 30.0), "하나의 길이"),
            );
        }
        Source::Sample(s) => {
            egui::ComboBox::from_id_salt("file")
                .selected_text(if s.file.is_empty() {
                    "고르기"
                } else {
                    &s.file
                })
                .show_ui(ui, |ui| {
                    for name in samples {
                        ui.selectable_value(&mut s.file, name.clone(), name);
                    }
                });
            if samples.is_empty() {
                ui.weak("sounds/samples/ 에 .wav 를 넣으면 여기에 나옵니다");
            }
            dial(
                ui,
                &mut s.start,
                &knob("시작 지점", "초", (0.0, 5.0), "파일의 어디부터"),
            );
            dial(
                ui,
                &mut s.speed,
                &knob("속도", "배", (0.25, 4.0), "느리면 크고 낮게"),
            );
            ui.checkbox(&mut s.reverse, "거꾸로");
        }
    }

    ui.weak("모양");
    dial(
        ui,
        &mut l.at,
        &knob("시작 시각", "초", (0.0, 2.0), "이 레이어가 나오는 때"),
    );
    dial(
        ui,
        &mut l.env.attack,
        &knob("올라오기", "초", (0.0, 1.0), "0 이면 바로 때립니다"),
    );
    dial(
        ui,
        &mut l.env.hold,
        &knob("머물기", "초", (0.0, 1.0), "가장 큰 채로 있는 시간"),
    );
    dial(
        ui,
        &mut l.env.decay,
        &knob("사그라들기", "초", (0.0, 3.0), "0 이면 끝까지 그대로"),
    );

    let mut gone = None;
    for (i, f) in l.filters.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.horizontal(|ui| {
                ui.weak("필터");
                ui.selectable_value(&mut f.kind, FilterKind::Low, "낮은 쪽만");
                ui.selectable_value(&mut f.kind, FilterKind::High, "높은 쪽만");
                ui.selectable_value(&mut f.kind, FilterKind::Band, "둘레만");
                if ui.small_button("빼기").clicked() {
                    gone = Some(i);
                }
            });
            dial(
                ui,
                &mut f.from,
                &knob("주파수", "Hz", (20.0, 18_000.0), "처음 자리"),
            );
            dial(
                ui,
                &mut f.to,
                &knob(
                    "끝 주파수",
                    "Hz",
                    (0.0, 18_000.0),
                    "0 이면 움직이지 않습니다",
                ),
            );
            dial(
                ui,
                &mut f.glide,
                &knob("옮겨 가기", "초", (0.0, 1.0), "끝 주파수로 가는 빠르기"),
            );
            dial(
                ui,
                &mut f.q,
                &knob("뾰족함", "", (0.0, 15.0), "높으면 휘파람처럼 울립니다"),
            );
        });
    }
    if let Some(i) = gone {
        l.filters.remove(i);
    }
    if ui.small_button("＋ 필터").clicked() {
        l.filters.push(Filter::default());
    }

    egui::CollapsingHeader::new("거칠기·떨림·되풀이·화음")
        .id_salt("more")
        .show(ui, |ui| {
            dial(
                ui,
                &mut l.drive,
                &knob("찌그러뜨리기", "", (0.0, 1.0), "두껍고 거칠게"),
            );
            dial(
                ui,
                &mut l.crush,
                &knob("디지털 부수기", "", (0.0, 1.0), "오류·해킹 느낌"),
            );
            dial(
                ui,
                &mut l.pan,
                &knob("좌우", "", (-1.0, 1.0), "스테레오일 때만"),
            );
            dial(
                ui,
                &mut l.tremolo.depth,
                &knob("떨림 깊이", "", (0.0, 1.0), "크기가 흔들립니다"),
            );
            dial(
                ui,
                &mut l.tremolo.rate,
                &knob("떨림 빠르기", "번/초", (0.0, 120.0), "초당 횟수"),
            );
            ui.checkbox(&mut l.tremolo.random, "불규칙하게 떨기");
            let r = &mut l.repeat;
            ui.horizontal(|ui| {
                ui.label("되풀이");
                ui.add(
                    egui::DragValue::new(&mut r.count)
                        .range(0..=200)
                        .suffix("번"),
                );
            });
            if r.count > 1 {
                dial(
                    ui,
                    &mut r.every,
                    &knob("간격", "초", (0.005, 1.0), "한 번과 다음 사이"),
                );
                dial(
                    ui,
                    &mut r.fade,
                    &knob("작아지기", "dB", (0.0, 12.0), "한 번마다"),
                );
                dial(
                    ui,
                    &mut r.step,
                    &knob("높아지기", "반음", (-12.0, 12.0), "한 번마다"),
                );
                dial(
                    ui,
                    &mut r.loose,
                    &knob("흩뜨리기", "", (0.0, 1.0), "기계 같지 않게"),
                );
            }
            ui.horizontal(|ui| {
                ui.label("음들")
                    .on_hover_text("반음 단위. 0 4 7 은 밝은 화음, 0 3 7 은 어두운 화음");
                let mut gone = None;
                for (i, n) in l.notes.iter_mut().enumerate() {
                    if ui
                        .add(egui::DragValue::new(n).speed(0.1).max_decimals(1))
                        .on_hover_text("오른쪽 누르기 = 빼기")
                        .secondary_clicked()
                    {
                        gone = Some(i);
                    }
                }
                if let Some(i) = gone {
                    l.notes.remove(i);
                }
                if ui.small_button("＋").clicked() {
                    if l.notes.is_empty() {
                        l.notes.push(0.0);
                    }
                    l.notes.push(7.0);
                }
            });
            if l.notes.len() > 1 {
                dial(
                    ui,
                    &mut l.strum,
                    &knob("음 간격", "초", (0.0, 0.5), "0 이면 한꺼번에"),
                );
            }
        });
    ui.add_space(6.0);
}

fn master(ui: &mut egui::Ui, m: &mut Master) {
    ui.strong("마무리");
    dial(
        ui,
        &mut m.punch,
        &knob("타격 세우기", "", (0.0, 1.0), "첫 순간을 키웁니다"),
    );
    dial(
        ui,
        &mut m.drive,
        &knob("단단하게", "", (0.0, 1.0), "눌러서 크고 빽빽하게"),
    );
    dial(
        ui,
        &mut m.body,
        &knob("저음", "dB", (-12.0, 12.0), "200Hz 아래"),
    );
    dial(
        ui,
        &mut m.air,
        &knob("고음", "dB", (-12.0, 12.0), "5kHz 위"),
    );
    dial(
        ui,
        &mut m.low_cut,
        &knob("저음 버리기", "Hz", (0.0, 500.0), "이 아래는 없앱니다"),
    );
    dial(
        ui,
        &mut m.room.mix,
        &knob("공간 양", "", (0.0, 1.0), "울림을 섞는 양"),
    );
    if m.room.mix > 0.0 {
        dial(
            ui,
            &mut m.room.seconds,
            &knob("공간 길이", "초", (0.05, 2.5), "작은 방 0.2, 넓은 곳 1"),
        );
        dial(
            ui,
            &mut m.room.bright,
            &knob("공간 밝기", "", (0.0, 1.0), "높으면 쇠로 된 방"),
        );
    }
    dial(
        ui,
        &mut m.fade,
        &knob("끝 줄이기", "초", (0.0, 1.0), "끝에서 0 으로 내려가는 시간"),
    );
    dial(
        ui,
        &mut m.peak,
        &knob(
            "가장 큰 곳",
            "dB",
            (-18.0, 0.0),
            "보통 -1.5. 게임 안 크기는 게임이 따로 정합니다",
        ),
    );
    dial(
        ui,
        &mut m.loud,
        &knob(
            "들리는 크기",
            "dB",
            (-24.0, 0.0),
            "봉우리를 눌러 이 크기에 맞춥니다. 0 이면 쓰지 않음",
        ),
    );
}

fn new_sound(ctx: &egui::Context, state: &mut State) {
    let Some(new) = state.new_sound.as_mut() else {
        return;
    };
    let (mut make, mut close) = (false, false);
    egui::Window::new("새 소리")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            egui::Grid::new("new").num_columns(2).show(ui, |ui| {
                ui.label("이름");
                ui.text_edit_singleline(&mut new.name).on_hover_text(
                    "영문 소문자·숫자·밑줄. 게임 코드가 부르는 이름과 같아야 합니다",
                );
                ui.end_row();
                ui.label("폴더");
                egui::ComboBox::from_id_salt("folder")
                    .selected_text(&new.folder)
                    .show_ui(ui, |ui| {
                        for f in ["weapons", "combat", "movement", "enemies", "ui_loot"] {
                            ui.selectable_value(&mut new.folder, f.to_owned(), f);
                        }
                    });
                ui.end_row();
                ui.label("출발점");
                egui::ComboBox::from_id_salt("base")
                    .selected_text(&new.base)
                    .height(400.0)
                    .show_ui(ui, |ui| {
                        for (name, s) in &state.lib.templates {
                            ui.selectable_value(
                                &mut new.base,
                                name.clone(),
                                format!("{name} — {}", s.note),
                            );
                        }
                        ui.separator();
                        for name in state.lib.sounds.keys() {
                            ui.selectable_value(&mut new.base, name.clone(), name);
                        }
                    });
                ui.end_row();
            });
            if let Some(e) = &new.error {
                ui.colored_label(BAD, e);
            }
            ui.horizontal(|ui| {
                make = ui.button("만들기").clicked();
                close = ui.button("닫기").clicked();
            });
        });
    if make {
        state.create();
        if state.new_sound.is_none() {
            state.play_current();
        }
    } else if close {
        state.new_sound = None;
    }
}
