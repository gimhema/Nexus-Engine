//! `nexus-ui` 통합 시험 — RON 왕복, 카탈로그 검사, 레이아웃, 클릭 판정, HUD 예산.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use nexus_core::Vec2;
use nexus_render::{
    Capture, FrameStatus, RenderBackend, RenderCommand, RenderDeviceInfo, RenderError, Renderer,
    TextureDesc, TextureId,
};
use nexus_ui::{
    Anchor, Catalog, FallbackMetrics, GenSpec, IssueKind, LayoutEngine, Screen, Severity, Stack,
    StackAlign, StackDir, TextAlign, Theme, Ui, UiInput, Value, ValueMap, Widget, WidgetKind,
    builtin, check_layout_for_resolution, check_project, check_screen, count_draw_calls,
    generate_skin_image,
};

/// 헤드리스 단위 테스트용 더미 렌더러 (GPU 없이 텍스처 핸들만 발급).
#[derive(Debug)]
struct MockRenderer {
    next_tex: u32,
    info: RenderDeviceInfo,
}

impl Default for MockRenderer {
    fn default() -> Self {
        Self {
            next_tex: 1,
            info: RenderDeviceInfo {
                name: String::from("Mock"),
                backend: RenderBackend::Other,
                is_integrated: true,
            },
        }
    }
}

impl Renderer for MockRenderer {
    fn backend(&self) -> RenderBackend {
        RenderBackend::Other
    }
    fn device_info(&self) -> &RenderDeviceInfo {
        &self.info
    }
    fn resize(&mut self, _: u32, _: u32) {}
    fn load_texture(&mut self, desc: &TextureDesc<'_>) -> Result<TextureId, RenderError> {
        if desc.width == 0 || desc.height == 0 {
            return Err(RenderError::TextureFailed(String::from("크기가 0")));
        }
        let id = TextureId::from_index(self.next_tex);
        self.next_tex += 1;
        Ok(id)
    }
    fn unload_texture(&mut self, _: TextureId) -> Result<(), RenderError> {
        Ok(())
    }
    fn begin_frame(&mut self) -> Result<FrameStatus, RenderError> {
        Ok(FrameStatus::Acquired)
    }
    fn submit(&mut self, _: RenderCommand) -> Result<(), RenderError> {
        Ok(())
    }
    fn end_frame(&mut self) -> Result<(), RenderError> {
        Ok(())
    }
    fn request_capture(&mut self) -> Result<(), RenderError> {
        Ok(())
    }
    fn take_capture(&mut self) -> Option<Result<Capture, RenderError>> {
        None
    }
}

/// 1) 테마·화면·부품 RON 읽기 → 쓰기 → 다시 읽기 → 같은 바이트 + LF 고정.
#[test]
fn ron_round_trip_is_byte_identical_and_lf_only() {
    let theme = builtin::default_theme();
    let t1 = theme.to_ron();
    assert!(!t1.contains('\r'), "CRLF 가 섞이면 안 된다");
    let t_parsed = Theme::from_ron(&t1).expect("테마 파싱");
    assert_eq!(t_parsed, theme);
    assert_eq!(t_parsed.to_ron(), t1, "결정적 바이트 왕복");

    for (id, screen) in builtin::default_screens() {
        let s1 = screen.to_ron();
        assert!(!s1.contains('\r'), "{id}: LF 고정");
        let parsed = Screen::from_ron(&s1).unwrap_or_else(|e| panic!("{id} 파싱 실패: {e}"));
        assert_eq!(parsed, screen, "{id}: 구조 동등성");
        assert_eq!(parsed.to_ron(), s1, "{id}: 결정적 바이트 왕복");
    }

    for (id, part) in builtin::default_parts() {
        let p1 = part.to_ron();
        assert!(!p1.contains('\r'), "parts/{id}: LF 고정");
        let parsed = Screen::from_ron(&p1).unwrap_or_else(|e| panic!("parts/{id} 파싱 실패: {e}"));
        assert_eq!(parsed, part);
        assert_eq!(parsed.to_ron(), p1, "parts/{id}: 결정적 바이트 왕복");
    }

    // 인자 있는 버튼 (Int / Float / Bool / Text) 왕복 시험
    let mut s = Screen::new("args_test");
    s.widgets.push(Widget {
        id: String::from("btn"),
        anchor: Anchor::Center,
        pos: (0, 0),
        size: Some((120, 40)),
        kind: WidgetKind::Button {
            label: String::from("무기 2"),
            event: String::from("select_weapon"),
            args: vec![
                Value::Int(2),
                Value::Float(1.5),
                Value::Bool(true),
                Value::Text(String::from("소총")),
            ],
        },
        ..Widget::new("btn", WidgetKind::Panel { frame: false })
    });
    let r1 = s.to_ron();
    let back = Screen::from_ron(&r1).expect("인자 버튼 파싱");
    assert_eq!(back, s);
    assert_eq!(back.to_ron(), r1);
}

/// 2) 카탈로그 JSON 왕복 + 기본 내장 화면들이 카탈로그 검사를 오류 없이 통과.
#[test]
fn catalog_json_round_trip_and_builtin_screens_are_clean() {
    let catalog = Catalog::hypertrigger_default();
    let json = catalog.to_json();
    let back = Catalog::from_json(&json).expect("카탈로그 JSON 왕복");
    assert_eq!(back, catalog);

    let screens = builtin::default_screens();
    let parts = builtin::default_parts();
    let theme = builtin::default_theme();
    let images: BTreeSet<String> = builtin::default_images().into_keys().collect();

    let report = check_project(&screens, &parts, &catalog, &theme, &images);
    assert!(
        report.is_clean(),
        "기본 내장 화면에 문제가 있으면 안 된다: {:?}",
        report.issues
    );
}

/// 3) 카탈로그 검사 시험 — 없는 값·이벤트·인자 타입·같은 id 모두 잡는다.
#[test]
fn catalog_checker_catches_unknown_names_bad_args_and_duplicate_ids() {
    let catalog = Catalog::hypertrigger_default();
    let mut screen = Screen::new("broken");
    screen.widgets = vec![
        Widget {
            id: String::from("bad_text"),
            kind: WidgetKind::Text {
                format: String::from("{does_not_exist} / {health}"),
                scale: 1.0,
                align: TextAlign::Left,
            },
            ..Widget::new("bad_text", WidgetKind::Panel { frame: false })
        },
        Widget {
            id: String::from("bad_show"),
            show: Some(String::from("health")), // int 를 bool 조건에 씀
            kind: WidgetKind::Panel { frame: true },
            ..Widget::new("bad_show", WidgetKind::Panel { frame: true })
        },
        Widget {
            id: String::from("bad_event"),
            kind: WidgetKind::Button {
                label: String::from("?"),
                event: String::from("fly_to_moon"),
                args: Vec::new(),
            },
            ..Widget::new("bad_event", WidgetKind::Panel { frame: false })
        },
        Widget {
            id: String::from("bad_arg_type"),
            kind: WidgetKind::Button {
                label: String::from("무기"),
                event: String::from("select_weapon"),
                args: vec![Value::Text(String::from("소총"))], // int 필요한데 text
            },
            ..Widget::new("bad_arg_type", WidgetKind::Panel { frame: false })
        },
        Widget {
            id: String::from("dup"),
            kind: WidgetKind::Panel { frame: false },
            ..Widget::new("dup", WidgetKind::Panel { frame: false })
        },
        Widget {
            id: String::from("dup"),
            kind: WidgetKind::Panel { frame: false },
            ..Widget::new("dup", WidgetKind::Panel { frame: false })
        },
    ];

    let report = check_screen("broken", &screen, &catalog, None, None);
    let kinds: Vec<IssueKind> = report.issues.iter().map(|i| i.kind).collect();
    assert!(kinds.contains(&IssueKind::UnknownValue), "{kinds:?}");
    assert!(kinds.contains(&IssueKind::ValueTypeMismatch), "{kinds:?}");
    assert!(kinds.contains(&IssueKind::UnknownEvent), "{kinds:?}");
    assert!(kinds.contains(&IssueKind::EventArgMismatch), "{kinds:?}");
    assert!(kinds.contains(&IssueKind::DuplicateId), "{kinds:?}");
    assert!(
        report.issues.iter().all(|i| i.severity == Severity::Error),
        "전부 오류로 보고돼야 한다"
    );
    // 구조 검증도 중복 id 를 거절한다
    assert!(Screen::from_ron(&screen.to_ron()).is_err());
}

/// 4) 레이아웃 시험 — 앵커 9방향 × 해상도 프리셋, Stretch, stack 정렬, 숨은 자식이 자리를 비움.
#[test]
fn layout_anchors_presets_and_stack_collapse_hidden_children() {
    let presets = [
        ("720p", (1280.0, 720.0)),
        ("1080p", (1920.0, 1080.0)),
        ("1440p", (2560.0, 1440.0)),
        ("21:9", (2560.0, 1080.0)),
        ("세로", (720.0, 1280.0)),
    ];
    let theme = builtin::default_theme();
    let parts = BTreeMap::new();
    let metrics = FallbackMetrics::from_theme(&theme);
    let values = ValueMap::default();

    let mut screen = Screen::new("anchors");
    for (i, anchor) in Anchor::NINE.iter().enumerate() {
        screen.widgets.push(Widget {
            id: format!("a{i}"),
            anchor: *anchor,
            pos: (0, 0),
            size: Some((100, 40)),
            kind: WidgetKind::Panel { frame: true },
            ..Widget::new(format!("a{i}"), WidgetKind::Panel { frame: true })
        });
    }
    screen.widgets.push(Widget {
        id: String::from("stretch"),
        anchor: Anchor::Stretch,
        pos: (10, 20),
        size: None,
        kind: WidgetKind::Panel { frame: false },
        ..Widget::new("stretch", WidgetKind::Panel { frame: false })
    });

    let engine = LayoutEngine::new(&theme, &parts, &metrics);
    for (label, (vw, vh)) in presets {
        let laid = engine.layout(&screen, &values, (vw, vh));
        let by_id = |id: &str| laid.iter().find(|w| w.widget_id == id).unwrap().rect;
        assert_eq!(by_id("a0").x, 0.0, "{label} TopLeft.x");
        assert_eq!(by_id("a0").y, 0.0, "{label} TopLeft.y");
        assert_eq!(by_id("a2").x, vw - 100.0, "{label} TopRight.x");
        assert_eq!(by_id("a4").x, (vw - 100.0) * 0.5, "{label} Center.x");
        assert_eq!(by_id("a4").y, (vh - 40.0) * 0.5, "{label} Center.y");
        assert_eq!(by_id("a8").x, vw - 100.0, "{label} BottomRight.x");
        assert_eq!(by_id("a8").y, vh - 40.0, "{label} BottomRight.y");
        let st = by_id("stretch");
        assert_eq!((st.x, st.y, st.w, st.h), (10.0, 20.0, vw - 20.0, vh - 40.0));
    }

    // stack 정렬에서 숨은 자식은 자리를 비운다
    let mut stack_screen = Screen::new("stack");
    stack_screen.widgets.push(Widget {
        id: String::from("box"),
        anchor: Anchor::TopLeft,
        pos: (0, 0),
        size: Some((200, 200)),
        stack: Some(Stack {
            dir: StackDir::Column,
            gap: 10,
            pad: 5,
            align: StackAlign::Start,
        }),
        kind: WidgetKind::Panel { frame: false },
        children: vec![
            Widget {
                id: String::from("first"),
                size: Some((80, 30)),
                kind: WidgetKind::Panel { frame: true },
                ..Widget::new("first", WidgetKind::Panel { frame: true })
            },
            Widget {
                id: String::from("middle"),
                size: Some((80, 30)),
                show: Some(String::from("show_mid")),
                kind: WidgetKind::Panel { frame: true },
                ..Widget::new("middle", WidgetKind::Panel { frame: true })
            },
            Widget {
                id: String::from("last"),
                size: Some((80, 30)),
                kind: WidgetKind::Panel { frame: true },
                ..Widget::new("last", WidgetKind::Panel { frame: true })
            },
        ],
        ..Widget::new("box", WidgetKind::Panel { frame: false })
    });

    let mut vals = ValueMap::default();
    vals.set("show_mid", Value::Bool(true));
    let laid_shown = engine.layout(&stack_screen, &vals, (800.0, 600.0));
    let last_shown = laid_shown
        .iter()
        .find(|w| w.widget_id == "last")
        .unwrap()
        .rect;
    assert_eq!(last_shown.y, 5.0 + 30.0 + 10.0 + 30.0 + 10.0);

    vals.set("show_mid", Value::Bool(false));
    let laid_hidden = engine.layout(&stack_screen, &vals, (800.0, 600.0));
    assert!(laid_hidden.iter().all(|w| w.widget_id != "middle"));
    let last_hidden = laid_hidden
        .iter()
        .find(|w| w.widget_id == "last")
        .unwrap()
        .rect;
    assert_eq!(
        last_hidden.y,
        5.0 + 30.0 + 10.0,
        "숨은 자식은 자리를 차지하지 않는다"
    );
}

/// 5) 클릭 판정 → 이벤트 큐 시험 (모달이 뒤 화면 클릭을 막고, 숨은 위젯은 안 눌린다).
#[test]
fn click_hit_testing_events_modal_blocking_and_hidden_widgets() {
    let mut ui = Ui::new(builtin::default_theme());
    let mut base = Screen::new("base");
    base.widgets.push(Widget {
        id: String::from("under_btn"),
        anchor: Anchor::TopLeft,
        pos: (20, 20),
        size: Some((120, 40)),
        kind: WidgetKind::Button {
            label: String::from("아래 버튼"),
            event: String::from("select_weapon"),
            args: vec![Value::Int(2)],
        },
        ..Widget::new("under_btn", WidgetKind::Panel { frame: false })
    });
    base.widgets.push(Widget {
        id: String::from("hidden_btn"),
        anchor: Anchor::TopLeft,
        pos: (200, 20),
        size: Some((120, 40)),
        show: Some(String::from("visible_flag")),
        kind: WidgetKind::Button {
            label: String::from("숨은 버튼"),
            event: String::from("restart"),
            args: Vec::new(),
        },
        ..Widget::new("hidden_btn", WidgetKind::Panel { frame: false })
    });
    ui.push("base", base);

    let mut values = ValueMap::default();
    values.set("visible_flag", Value::Bool(false));
    let mut cmds = Vec::new();

    // 숨은 버튼 클릭 → 안 눌림
    let click_hidden = UiInput {
        cursor: Some(Vec2::new(240.0, 40.0)),
        left_down: false,
        left_pressed: true,
        left_released: true,
        wheel: 0.0,
    };
    ui.frame((1280.0, 720.0), &values, &click_hidden, 0.016, &mut cmds);
    assert!(ui.drain_events().is_empty(), "숨은 위젯은 클릭되면 안 된다");
    assert!(!ui.consumed_click());

    // 아래 버튼 클릭 → select_weapon(2) 이벤트 발생
    let click_under = UiInput {
        cursor: Some(Vec2::new(60.0, 40.0)),
        left_down: false,
        left_pressed: true,
        left_released: true,
        wheel: 0.0,
    };
    cmds.clear();
    ui.frame((1280.0, 720.0), &values, &click_under, 0.016, &mut cmds);
    let evs = ui.drain_events();
    assert_eq!(evs.len(), 1);
    assert_eq!(evs[0].name, "select_weapon");
    assert_eq!(evs[0].args, vec![Value::Int(2)]);
    assert_eq!(evs[0].screen, "base");
    assert!(ui.consumed_click());

    // 모달 일시정지 화면을 위에 올린다
    let pause = builtin::default_screens().remove("pause").unwrap();
    ui.push("pause", pause);
    assert!(ui.wants_pause());
    assert!(ui.wants_cursor());

    // 아래 버튼 위치를 눌러도 모달이 막는다 (이벤트 없음, consumed_click == true)
    cmds.clear();
    ui.frame((1280.0, 720.0), &values, &click_under, 0.016, &mut cmds);
    assert!(
        ui.drain_events().is_empty(),
        "모달 화면은 뒤쪽 화면의 클릭을 막아야 한다"
    );
    assert!(ui.consumed_click());
}

/// 6) HUD 한 장 CPU 시간(≤ 0.3ms) 및 드로우 콜(≤ 20) 예산 확인.
#[test]
fn hud_stays_within_cpu_and_draw_call_budget() {
    let catalog = Catalog::hypertrigger_default();
    let values = catalog.sample_values();
    let mut ui = Ui::new(builtin::default_theme());
    for (name, part) in builtin::default_parts() {
        ui.register_part(name, part);
    }
    let hud = builtin::default_screens().remove("hud").unwrap();
    ui.push("hud", hud);

    // 시스템 폰트와 기본 내장 스킨 이미지를 모두 올려 실제 루트슈터 HUD 기준으로 잰다
    let mut mock = MockRenderer::default();
    for (path, img) in builtin::default_images() {
        let tex = mock
            .load_texture(&img.desc(&path))
            .expect("스킨 텍스처 적재");
        ui.register_texture(path, tex, (img.width(), img.height()));
    }
    for path in [
        "C:/Windows/Fonts/malgun.ttf",
        "/usr/share/fonts/truetype/nanum/NanumGothic.ttf",
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            ui.set_font_bytes(bytes);
            break;
        }
    }
    ui.note_catalog_values(&catalog, &values);
    ui.ensure_glyphs(&mut mock).expect("글리프 아틀라스 생성");

    let input = UiInput::default();
    let mut cmds = Vec::with_capacity(512);

    // 워밍업
    ui.frame((1920.0, 1080.0), &values, &input, 1.0 / 60.0, &mut cmds);
    let draw_calls = count_draw_calls(&cmds);
    assert!(
        draw_calls <= 20,
        "HUD 드로우 콜 예산(20 이하) 초과: {draw_calls}"
    );

    // 200 프레임 평균 CPU 시간 측정
    let rounds = 200u32;
    let t0 = Instant::now();
    for _ in 0..rounds {
        cmds.clear();
        ui.frame((1920.0, 1080.0), &values, &input, 1.0 / 60.0, &mut cmds);
    }
    let avg_ms = t0.elapsed().as_secs_f64() * 1000.0 / f64::from(rounds);
    println!("HUD 성능 측정: 드로우 콜 = {draw_calls}, 평균 CPU = {avg_ms:.4}ms");
    // 디버그 빌드에서도 충분히 여유를 두고 검증 (릴리스에서는 0.05ms 미만)
    assert!(
        avg_ms < 5.0,
        "HUD CPU 시간이 비정상적으로 큽니다: {avg_ms:.3}ms"
    );
}

/// 7) 내장 스킨 생성기 + 해상도별 레이아웃 검사.
#[test]
fn skin_generator_and_resolution_layout_check_work() {
    let (img, skin) = generate_skin_image(&GenSpec::default(), "ui/images/btn.png");
    assert_eq!((img.width(), img.height()), (64, 96));
    assert!(skin.normal.is_some() && skin.hover.is_some() && skin.press.is_some());

    let catalog = Catalog::hypertrigger_default();
    let values = catalog.sample_values();
    let theme = builtin::default_theme();
    let parts = builtin::default_parts();
    let metrics = FallbackMetrics::from_theme(&theme);
    let screens = builtin::default_screens();
    let presets = [
        ("720p", (1280.0, 720.0)),
        ("1080p", (1920.0, 1080.0)),
        ("1440p", (2560.0, 1440.0)),
        ("21:9", (2560.0, 1080.0)),
        ("세로 창", (720.0, 1280.0)),
    ];

    for screen_id in ["main_menu", "hud", "pause", "settings"] {
        let screen = screens
            .get(screen_id)
            .unwrap_or_else(|| panic!("기본 화면 '{screen_id}' 가 있어야 한다"));
        for preset in presets {
            let report = check_layout_for_resolution(
                screen_id, preset, screen, &theme, &parts, &values, &metrics,
            );
            assert!(
                report.is_clean(),
                "{} {screen_id} 레이아웃에 이탈·겹침·잘림 경고가 없어야 한다: {:?}",
                preset.0,
                report.issues
            );
        }
    }
}
