# HyperTrigger UI 게임 연동 가이드 (개발 에이전트 전달용)

이 문서는 **UI 디자이너(`apps/ui-designer`)에서 제작된 루트슈터 UI 6종**을 게임 실행 파일(`hyper_trigger`)에 연동하기 위한 개발 에이전트용 기술 명세서다.

- **핵심 경계:** 게임은 `nexus-ui` 런타임을 통해 UI를 렌더링하고, **`ValueSource`로 값만 공급**하며, **`ui.drain_events()`로 돌아오는 이벤트만 처리**한다. UI 파일(`.ui.ron`, `theme.ron`)에 게임 로직을 넣지 않는다.
- **기존 egui 임시 HUD 교체:** `hyper_trigger/src/app.rs`의 임시 `hud(ui, rect, v)` 호출을 `nexus_ui::Ui::frame(...)` 기반 `RenderCommand` 제출로 대체한다(상단 메뉴·오른쪽 프롬프트 창 등 에디터 크롬은 기존 egui 유지 가능).

---

## 1. 전달 산출물 위치

현재 디자인 완료된 편집 가능 UI 세트는 아래 경로에 **17개 파일**로 내보내져 있으며, 동일한 구성이 `nexus_ui::builtin`에도 기본 내장되어 있다.

```text
ui_samples/looter_shooter/ui/
├── catalog.json                  # 바인딩 계약 (값 42종 · 목록 2종 · 이벤트 21종 · 상태 6종)
├── theme.ron                     # 네오 택티컬 코믹 잉크 테마 + 9분할 스킨 5종
├── main_menu.ui.ron              # 메인 화면 (게임 시작 · 불러오기 · 게임 종료 + 요원 요약 카드)
├── hud.ui.ron                    # 루트슈터 전투 HUD (실드/HP · XP · 크레딧 · 임무 · 로그 · 탄약 · 무기 3슬롯)
├── scope.ui.ron                  # 저격 조준경 오버레이
├── pause.ui.ron                  # 일시정지 모달 (계속하기 · 환경 설정 · 처음부터 다시 · 관찰 모드로)
├── settings.ui.ron               # 환경 설정 모달 (화면 크기 · 마우스 감도 · 크로스헤어 + 실시간 미리보기)
├── result.ui.ron                 # 승리/패배 결과 모달
├── parts/
│   ├── weapon_row.ui.ron         # 무기 로드아웃 한 줄 부품
│   └── log_row.ui.ron            # 전리품·전투 기록 한 줄 부품
└── images/
    ├── main_bg_art.png           # 메인 화면 배경 아트워크 (1280×720)
    ├── scope_mask.png            # 저격 조준경 원형 마스크 (512×512)
    ├── loot_panel.png            # 9분할 패널 스킨
    ├── loot_bar.png              # 9분할 막대 스킨
    ├── loot_row.png              # 9분할 목록 줄 스킨
    ├── loot_btn_primary.png      # 9분할 주 버튼(앰버) 스킨
    └── loot_btn_secondary.png    # 9분할 보조 버튼(슬레이트) 스킨
```

> **권장 배치:** 게임 프로젝트 폴더(`<project>/ui/`)에 위 `ui/` 디렉터리를 그대로 복사해 두고, 디스크에 없는 파일만 `nexus_ui::builtin::default_*()` 로 폴백한다. 이렇게 하면 디자이너가 `ui-designer --project <project>` 로 수정·저장한 파일이 게임에 즉시 반영된다.

---

## 2. 화면 6종과 화면 스택(Screen Stack) 흐름

`nexus_ui::Ui` 는 **화면 스택**(`push` / `pop` / `replace_screen` / `clear`)으로 동작한다.

| 화면 id | 화면 이름 | `modal` | `pause` | `cursor` | 전환 | 역할 |
|---|---|:---:|:---:|:---:|---|---|
| `main_menu` | 메인 화면 | `true` | `true` | `true` | `Fade 220ms` | 진입 화면 (게임 시작 · 불러오기 · 게임 종료) |
| `hud` | 루트슈터 전투 HUD | `false` | `false` | `false` | 없음 | 플레이 중 항상 바닥에 깔리는 전투 HUD |
| `scope` | 저격 조준경 | `false` | `false` | `false` | 없음 | 저격 정조준(`scoped == true`) 동안 `hud` 위에 적층 |
| `pause` | 일시정지 | `true` | `true` | `true` | `Pop 160ms` | 플레이 중 `Esc` 로 열림 |
| `settings` | 환경 설정 | `true` | `true` | `true` | `Pop 160ms` | `pause` 에서 `open_screen("settings")` 로 적층 |
| `result` | 게임 결과 | `true` | `true` | `true` | `Slide 200ms` | 승리(`won`) 또는 패배(`lost`) 시 `hud` 위에 적층 |

```mermaid
flowchart LR
    MM["main_menu"] -->|start_game / load_game| HUD["hud"]
    HUD <-->|"scoped=true / false"| SCOPE["hud + scope"]
    HUD <-->|"Esc / resume"| PAUSE["hud + pause"]
    PAUSE <-->|"open_screen('settings') / close_screen"| SET["hud + pause + settings"]
    HUD -->|"won or lost"| RES["hud + result"]
    RES -->|restart| HUD
    PAUSE -->|restart| HUD
    PAUSE -->|quit_to_observe| OBS["관찰 모드 (스택 비움)"]
    RES -->|quit_to_observe| OBS
```

### 엔진 상태 연동 규칙 (필수)
매 프레임 `ui.frame(...)` 호출 뒤 아래 3가지 조회 메서드를 반드시 엔진 루프에 연결한다:
1. **`ui.wants_pause()`** — `true` 면 `World` 시뮬레이션(`fixed_update`)을 진행하지 않는다.
2. **`ui.wants_cursor()`** — `true` 면 마우스 커서 잠금을 풀고 보이게 한다(`CursorGrabMode::None`, `set_cursor_visible(true)`). `false` 이고 플레이 모드일 때만 커서를 잠근다.
3. **`ui.consumed_click()`** — `true` 면 이번 프레임의 마우스 클릭을 발사/정조준 등 3D 게임 입력으로 넘기지 않는다.

---

## 3. 바인딩 계약 전체 명세 (`catalog.json` 기준)

게임이 `ValueSource`로 공급해야 하는 모든 값·목록과, `ui.drain_events()`로 처리해야 하는 모든 이벤트 목록이다.

### 3.1 단일 값 (`values` — 42종)

#### 체력 · 실드
| 이름 | 타입 | 견본값 | 설명 및 계산 규칙 |
|---|---|---|---|
| `health` | `int` | `84` | 현재 체력 |
| `max_health` | `int` | `100` | 최대 체력 |
| `health_ratio` | `ratio` | `0.84` | `(health / max_health).clamp(0.0, 1.0)` |
| `shield` | `int` | `110` | 현재 실드 (실드 시스템 미구현 시 `0` 공급 가능) |
| `max_shield` | `int` | `150` | 최대 실드 |
| `shield_ratio` | `ratio` | `0.73` | `(shield / max_shield).clamp(0.0, 1.0)` |

#### 성장 · 전리품
| 이름 | 타입 | 견본값 | 설명 |
|---|---|---|---|
| `level` | `int` | `12` | 요원 레벨 (`hud`, `main_menu` 프로필 카드 공용) |
| `xp_ratio` | `ratio` | `0.64` | 현재 레벨 경험치 진행도 (`0.0..=1.0`) |
| `credits` | `int` | `4850` | 보유 크레딧 (`hud`, `main_menu` 프로필 카드 공용) |

#### 무기 · 탄약
| 이름 | 타입 | 견본값 | 설명 |
|---|---|---|---|
| `ammo` | `int` | `24` | 현재 탄창 남은 탄약 |
| `magazine` | `int` | `30` | 현재 무기 탄창 크기 |
| `has_magazine` | `bool` | `true` | `false` 면 `ammo_panel` 전체 숨김 (근접 무기 등) |
| `reloading` | `bool` | `false` | `true` 면 탄수 숨기고 `RELOAD · 재장전…` + 막대 표시 |
| `reload_ratio` | `ratio` | `0.0` | 재장전 진행도 (`0.0..=1.0`) |
| `weapon_name` | `text` | `"볼트 소총"` | 장착 무기 이름 |
| `weapon_rarity` | `text` | `"전설"` | 등급 문자열 (`일반`·`희귀`·`영웅`·`전설`) |
| `weapon_slot` | `int` | `1` | 현재 무기 슬롯 번호 (1부터 시작) |

#### 목표 · 전투 · 상태 · 성능
| 이름 | 타입 | 견본값 | 설명 |
|---|---|---|---|
| `objective_text` | `text` | `"연습장 적 모두 처치"` | 상단 임무 배너·일시정지·결과 문구 |
| `enemies_left` | `int` | `3` | 남은 적 수 |
| `time_left` | `float` | `42.5` | 남은 시간(초) |
| `distance_left` | `float` | `18.0` | 목표까지 거리(m) |
| `hit_marker` | `bool` | `false` | 명중 직후 짧게 `true` (조준점 붉은 X) |
| `hurt_ratio` | `ratio` | `0.0` | 피격 붉은 화면 세기 (`0.0..=1.0`, 서서히 감쇠) |
| `aim_ratio` | `ratio` | `0.0` | 정조준 진행도 (`0.0..=1.0`, 조준점 오므라듦) |
| `scoped` | `bool` | `false` | 저격 조준경 활성 여부 (`true` 면 `hud` 조준점 숨김 + `scope` 표시) |
| `game_state` | `text` | `"playing"` | `"playing"` · `"won"` · `"lost"` |
| `won` | `bool` | `false` | 승리 배너 표시 조건 (`result`) |
| `lost` | `bool` | `false` | 패배 배너 표시 조건 (`result`) |
| `mode` | `text` | `"play"` | `"observe"` · `"play"` |
| `fps` | `float` | `60.0` | 초당 프레임 |
| `frame_ms` | `float` | `16.6` | 프레임 시간(ms) |

#### 환경 설정 (`settings`)
| 이름 | 타입 | 견본값 | 설명 및 권장 범위 |
|---|---|---|---|
| `display_mode` | `text` | `"전체 창 모드"` | `"창 모드"` / `"전체 창 모드"` / `"전체 화면"` |
| `resolution_label` | `text` | `"1920 × 1080"` | `"1280 × 720"`, `"1600 × 900"`, `"1920 × 1080"`, `"2560 × 1440"`, `"2560 × 1080"` |
| `mouse_sens` | `float` | `1.2` | 일반 마우스 감도 배율 (`0.20..=3.00`, 기본 `1.20` × `LOOK_SENSITIVITY`) |
| `mouse_sens_ratio` | `ratio` | `0.40` | `((mouse_sens - 0.2) / 2.8).clamp(0.0, 1.0)` |
| `ads_sens` | `float` | `0.75` | 정조준(ADS) 감도 배율 (`0.20..=1.50`) |
| `ads_sens_ratio` | `ratio` | `0.50` | `((ads_sens - 0.2) / 1.3).clamp(0.0, 1.0)` |
| `crosshair_color_name` | `text` | `"네온 시안"` | `"네온 시안"` · `"일렉트릭 앰버"` · `"크림슨 레드"` · `"라임 그린"` · `"퓨어 화이트"` |
| `crosshair_gap_px` | `int` | `6` | 조준선 간격(px) 표기 (`2..=12`) |
| `crosshair_gap_ratio` | `ratio` | `0.40` | `((gap_px - 2) / 10.0).clamp(0.0, 1.0)` — `settings` 미리보기 조준점 벌어짐에 직접 바인딩 |
| `crosshair_dot` | `bool` | `true` | 중앙 점 표시 여부 (`xhair_preview_dot`의 `show` 조건) |
| `crosshair_dot_label` | `text` | `"켜짐"` | `if crosshair_dot { "켜짐" } else { "꺼짐" }` (토글 버튼 문구) |

---

### 3.2 목록 (`lists` — 2종)

1. **`weapons`** (`hud`의 `weapon_list`, 부품 `weapon_row`, 최대 4줄 권장)
   - `name`: `text` (예: `"볼트 소총"`)
   - `slot`: `int` (1부터 시작, 줄 클릭 시 `select_weapon(slot)` 인자로 전달)
   - `selected`: `bool` (현재 든 무기면 `true` → 좌측 앰버 강조 바 표시)
   - `ammo`: `int`
   - `magazine`: `int`
2. **`log`** (`hud`의 `log_list`, 부품 `log_row`, `max_items: 3`)
   - `text`: `text` (예: `"[전설] 볼트 소총 획득"`, `"경비 봇 처치 · +120 XP"`)
   - `age`: `float` (경과 초)

---

### 3.3 이벤트 (`events` — 21종)

| 이벤트 이름 | 인자 | 발생 화면 | 게임 쪽 처리 |
|---|---|---|---|
| `start_game` | 없음 | `main_menu` | 새 게임/플레이 시작 (`clear` → `push("hud")` + `Mode::Play`) |
| `load_game` | 없음 | `main_menu` | 저장된 진행/프로필 불러온 뒤 플레이 시작 (저장 없으면 안내 후 시작) |
| `quit_game` | 없음 | `main_menu` | 앱 종료 (`self.exit = true`) |
| `resume` | 없음 | `pause` | `pause` 팝(`ui.pop()`) → 전투 복귀 |
| `restart` | 없음 | `pause`, `result` | 월드 초기화 후 `hud` 만 남기고 재시작 |
| `pause` | 없음 | (키/버튼 공용) | `hud` 위에 `pause` 푸시 |
| `quit_to_observe` | 없음 | `pause`, `result` | UI 스택 비우고 `Mode::Observe` 전환 |
| `select_weapon` | `slot: int` (1~) | `hud` (`weapon_list`) | `slot - 1` 번 무기로 교체 |
| `next_weapon` | 없음 | (확장용) | 다음 무기 |
| `prev_weapon` | 없음 | (확장용) | 이전 무기 |
| `open_screen` | `name: text` | `pause` 등 | 보유한 화면 맵에서 `name` 찾아 `ui.push(name, screen)` |
| `close_screen` | 없음 | `settings` 등 | 스택 최상단 화면 `ui.pop()` |
| `cycle_display_mode` | `step: int` (`-1`/`1`) | `settings` | 화면 모드 순환 (`창 모드` ↔ `전체 창 모드` ↔ `전체 화면`) |
| `cycle_resolution` | `step: int` (`-1`/`1`) | `settings` | 해상도 프리셋 순환 (실제 창 크기 적용은 `apply_settings` 또는 즉시) |
| `step_mouse_sens` | `delta: float` | `settings` | `mouse_sens` 증감(`0.20..=3.00`) 및 `mouse_sens_ratio` 갱신 |
| `step_ads_sens` | `delta: float` | `settings` | `ads_sens` 증감(`0.20..=1.50`) 및 `ads_sens_ratio` 갱신 |
| `cycle_crosshair_color` | `step: int` (`-1`/`1`) | `settings` | 크로스헤어 색상 프리셋 순환 |
| `step_crosshair_gap` | `delta: float` | `settings` | `crosshair_gap_ratio` (`0.0..=1.0`) 및 `crosshair_gap_px` (`2..=12`) 갱신 |
| `toggle_crosshair_dot` | 없음 | `settings` | `crosshair_dot` 반전 + `crosshair_dot_label` 갱신 |
| `reset_settings` | 없음 | `settings` | 설정 구조체를 기본값으로 복원 |
| `apply_settings` | 없음 | `settings` | 창 모드/해상도(`WindowTarget`)·감도·크로스헤어 적용, 설정 파일 저장 후 `settings` 팝 |

> **참고 — 크로스헤어 색상·간격·중앙 점 실시간 반영 팁:**
> 현재 `WidgetKind::Crosshair` 의 `color`, `gap`, `dot` 은 위젯 정의 필드다. 설정에서 `crosshair_color_name`·`crosshair_gap_px`·`crosshair_dot` 이 바뀌면, 로드된 `hud`·`settings` `Screen` 클론에서 `crosshair` / `xhair_preview_reticle` / `xhair_preview_dot` 위젯의 `color`·`gap`·`dot` 필드만 업데이트한 뒤 `ui.replace_screen("hud", hud)` / `ui.replace_screen("settings", settings)` 를 호출하면 코어 크레이트를 수정하지 않고도 즉시 반영된다.

---

## 4. `hyper_trigger` 단계별 연동 코드

### 4.1 의존성 추가 (`hyper_trigger/Cargo.toml`)

```toml
[dependencies]
nexus-ui.workspace = true
```

### 4.2 UI 에셋 로더 & 초기화

프로젝트 `<project>/ui/` 를 우선 읽고, 없는 파일은 `nexus_ui::builtin` 으로 폴백한다.

```rust
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use nexus_assets::Image;
use nexus_render::Renderer;
use nexus_ui::{
    Catalog, Screen, Theme, Ui, builtin, check_project, IMAGES_SUBDIR, PARTS_SUBDIR, SCREEN_EXT,
    THEME_FILE, UI_DIR,
};

pub struct GameUi {
    pub ui: Ui,
    pub catalog: Catalog,
    pub screens: BTreeMap<String, Screen>,
}

impl GameUi {
    pub fn load(
        project_dir: Option<&Path>,
        renderer: &mut dyn Renderer,
        font_bytes: Option<Vec<u8>>,
    ) -> Self {
        let mut theme = builtin::default_theme();
        let mut screens = builtin::default_screens();
        let mut parts = builtin::default_parts();
        let mut images = builtin::default_images();
        let mut catalog = Catalog::hypertrigger_default();

        if let Some(root) = project_dir {
            let ui_dir = root.join(UI_DIR);

            // 1) theme.ron
            if let Ok(text) = std::fs::read_to_string(ui_dir.join(THEME_FILE)) {
                match Theme::from_ron(&text) {
                    Ok(t) => theme = t,
                    Err(e) => eprintln!("UI 테마 로드 실패(기본값 사용): {e}"),
                }
            }

            // 2) catalog.json (있으면 검증 기준으로 사용)
            if let Ok(text) = std::fs::read_to_string(ui_dir.join("catalog.json"))
                && let Ok(c) = Catalog::from_json(&text)
            {
                catalog = c;
            }

            // 3) ui/*.ui.ron
            if let Ok(entries) = std::fs::read_dir(&ui_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    let Some(name) = path.file_name().and_then(|s| s.to_str()) else { continue };
                    let Some(id) = name.strip_suffix(SCREEN_EXT) else { continue };
                    if let Ok(text) = std::fs::read_to_string(&path) {
                        match Screen::from_ron(&text) {
                            Ok(s) => { screens.insert(id.to_owned(), s); }
                            Err(e) => eprintln!("UI 화면 '{id}' 로드 실패: {e}"),
                        }
                    }
                }
            }

            // 4) ui/parts/*.ui.ron
            if let Ok(entries) = std::fs::read_dir(ui_dir.join(PARTS_SUBDIR)) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    let Some(name) = path.file_name().and_then(|s| s.to_str()) else { continue };
                    let Some(id) = name.strip_suffix(SCREEN_EXT) else { continue };
                    if let Ok(text) = std::fs::read_to_string(&path)
                        && let Ok(p) = Screen::from_ron(&text)
                    {
                        parts.insert(id.to_owned(), p);
                    }
                }
            }

            // 5) ui/images/*.png
            if let Ok(entries) = std::fs::read_dir(ui_dir.join(IMAGES_SUBDIR)) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    let Some(name) = path.file_name().and_then(|s| s.to_str()) else { continue };
                    if !name.ends_with(".png") { continue; }
                    if let Ok(bytes) = std::fs::read(&path)
                        && let Ok(img) = Image::decode_png(&bytes)
                    {
                        images.insert(format!("{UI_DIR}/{IMAGES_SUBDIR}/{name}"), img);
                    }
                }
            }
        }

        // 바인딩 계약 검사 (개발 중 오타·누락 조기 발견)
        let image_keys: BTreeSet<String> = images.keys().cloned().collect();
        let report = check_project(&screens, &parts, &catalog, &theme, &image_keys);
        for issue in &report.issues {
            eprintln!("UI 검사 [{:?}] {}: {}", issue.severity, issue.screen, issue.message);
        }

        let mut ui = Ui::new(theme);
        if let Some(bytes) = font_bytes {
            ui.set_font_bytes(bytes);
        }
        ui.set_parts(parts);
        for (rel_path, img) in &images {
            if let Ok(tex) = renderer.load_texture(&img.desc(rel_path)) {
                ui.register_texture(rel_path.clone(), tex, (img.width(), img.height()));
            }
        }

        Self { ui, catalog, screens }
    }

    pub fn open(&mut self, id: &str) {
        if let Some(screen) = self.screens.get(id).cloned() {
            self.ui.push(id.to_owned(), screen);
        }
    }
}
```

### 4.3 매 프레임 연동 순서 (`HyperApp::render` / `fixed_update`)

```rust
// 1) 게임 상태 + 설정 값을 ValueMap (또는 커스텀 ValueSource) 에 채운다.
let values = self.collect_ui_values();

// 2) 프레임 바깥(렌더 명령 제출 전): 새로 등장한 동적 한글(무기명·로그 등)을 글리프 아틀라스에 굽는다.
self.game_ui.ui.note_catalog_values(&self.game_ui.catalog, &values);
self.game_ui.ui.ensure_glyphs(renderer)?;

// 3) 뷰포트 기준 마우스 입력을 UiInput 으로 변환한다.
//    (viewport = [vx, vy, vw, vh] 물리 픽셀 기준; 커서가 잠겨 있으면 cursor: None)
let ui_input = UiInput {
    cursor: if self.cursor_locked {
        None
    } else {
        input.mouse_pos().map(|p| Vec2::new(p.x - vp[0] as f32, p.y - vp[1] as f32))
    },
    left_down: input.mouse_held(MouseButton::Left),
    left_pressed: input.mouse_pressed(MouseButton::Left),
    left_released: input.mouse_released(MouseButton::Left),
    wheel: input.mouse_wheel(),
};

// 4) 3D 월드 렌더 명령 뒤에 UI 뷰포트 설정 + nexus-ui 렌더 명령을 덧붙인다.
self.commands.push(RenderCommand::SetViewport {
    x: vp[0],
    y: vp[1],
    width: vp[2],
    height: vp[3],
});
self.game_ui.ui.frame(
    (vp[2] as f32, vp[3] as f32),
    &values,
    &ui_input,
    dt,
    &mut self.commands,
);

// 5) 이벤트 큐 소비 & 엔진 상태(일시정지·커서 잠금) 동기화
for ev in self.game_ui.ui.drain_events() {
    self.handle_ui_event(ev);
}
let should_lock = self.mode == Some(Mode::Play) && !self.game_ui.ui.wants_cursor();
self.set_cursor_locked(should_lock);
```

> **주의 (HiDPI / 가상 해상도):** `vp[2]`, `vp[3]` 는 물리 픽셀이다. 4K/QHD 화면에서 UI 크기를 키우고 싶다면 `theme.scale` 을 쓰거나 가상 해상도(예: 1080p)로 `ui.frame(...)` 을 돌린 뒤 `apps/ui-designer/src/app.rs` 의 `scale_screen_commands` 패턴을 참고해 스케일 보정할 수 있다.

### 4.4 핫 리로드 (선택 권장)

UI 디자이너에서 저장(`Ctrl+S`)한 파일을 게임 재시작 없이 바로 보려면, 파일 수정 시각(`mtime`) 감시 또는 단축키(예: `F6`)에서 `Screen::from_ron` / `Theme::from_ron` 을 다시 읽어 `ui.set_theme(theme)` / `ui.replace_screen(id, screen)` 만 호출하면 된다.

---

## 5. 연동 완료 검증 체크리스트

개발 에이전트는 연동 구현 후 아래 항목을 모두 확인한다:

- [ ] **로드 검사 통과:** 실행 시 `check_project` 오류·경고가 0건이고, `screen.events()` 로 반환된 모든 이벤트 이름에 `handle_ui_event` 핸들러가 연결되어 있다.
- [ ] **화면 흐름 확인:** `main_menu` → `start_game` → `hud` → `Esc`(`pause`) → `환경 설정`(`settings`) → `적용 및 저장` / `취소` → `계속하기` → `scoped` (`scope`) → 승패(`result`) → `restart` / `quit_to_observe` 전 경로 정상 동작.
- [ ] **입력·커서 경계:** `main_menu`·`pause`·`settings`·`result` 가 열려 있을 때 `wants_pause() == true`, `wants_cursor() == true` 로 시뮬레이션 정지 및 커서 해제. 모달 클릭 시 3D 발사가 발생하지 않음(`consumed_click()`).
- [ ] **설정 실제 적용:**
  - `display_mode` / `resolution_label` 변경 후 `apply_settings` 시 실제 창 크기/전체화면 모드 반영
  - `mouse_sens` / `ads_sens` 변경 시 1인칭 시점 회전 속도(`LOOK_SENSITIVITY * mouse_sens`, 정조준 시 `ads_sens` 곱) 반영
  - `crosshair_color_name` / `crosshair_gap_px` / `crosshair_dot` 변경 시 `settings` 미리보기와 `hud` 조준점에 반영
- [ ] **성능 예산:** 릴리스 빌드에서 `hud` 드로우 콜 **20 이하**(현재 기준 10), CPU **0.30 ms 이하**(현재 기준 0.075 ms).
- [ ] **빌드·린트·시각 검증:**
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test -p nexus-ui -p ui-designer`
  - 게임 실행 스크린샷(`HT_SCREENSHOT` 등)으로 메인 화면·전투 HUD·설정 화면의 한글 글리프와 배치 확인

---

## 6. 참고 문서 및 참조 구현

- UI 디자인·편집 도구 안내: [UI_GUIDE.md](UI_GUIDE.md)
- 요구사항 원문: [UI_DESIGNER_REQUIREMENTS.md](UI_DESIGNER_REQUIREMENTS.md)
- 실제 런타임 연동 참조 코드(텍스처 업로드·글리프 굽기·이벤트 처리·스택 관리): `apps/ui-designer/src/app.rs`
- 바인딩 계약 원본 JSON: `ui_samples/looter_shooter/ui/catalog.json`
