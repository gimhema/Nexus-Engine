# HyperTrigger UI 디자인 가이드 — 코드 없이 게임 UI 만들기

디자이너(사람이든 에이전트든)가 **게임 코드를 건드리지 않고** HyperTrigger 의 HUD·조준경·메뉴 화면을 디자인하는 안내서다.

**핵심 원칙:** 디자이너는 **모양**(배치·스킨·색·문구 틀)만 만들고, 게임은 **바인딩 이름**(`{health}`, `reloading`, `restart`)으로 값과 동작을 붙인다.

---

## 1. 파일 구성

프로젝트 폴더 기준 `ui/` 아래에 모든 UI 데이터가 놓인다. 프로젝트에 없는 파일은 `nexus-ui` 내장 기본 화면·테마·그림을 사용한다.

| 파일 | 경로 | 역할 |
|---|---|---|
| 테마 | `ui/theme.ron` | UI 배율(`scale`), 글꼴 크기·후보(`font`), 기본 색·크기(`style`), 스킨(`skins`), 역할별 기본 스킨(`default_skins`) |
| 화면 | `ui/<이름>.ui.ron` | 화면 한 장의 위젯 트리 (`main_menu`, `hud`, `scope`, `pause`, `settings`, `result` 등) |
| 재사용 부품 | `ui/parts/<이름>.ui.ron` | 여러 화면·목록 줄에서 공유하는 위젯 묶음 (`weapon_row`, `log_row` 등) |
| 그림 | `ui/images/*.png` | 스킨 시트·아이콘·조준경 마스크 등 PNG 그림 |
| 바인딩 카탈로그 | `ui/catalog.json` (또는 `--catalog` 지정) | 게임이 공급하는 값·목록·이벤트·상태 프리셋 목록 (읽기 전용 계약) |

- 모든 `.ron` 파일은 `version: 1`, **LF(`\n`) 줄바꿈 고정**, 결정적 직렬화(같은 내용 → 같은 바이트)를 따른다.
- 디자이너는 저장하기 전에 게임과 같은 파서(`Screen::from_ron` / `Theme::from_ron`)로 다시 읽어 검사한 뒤 임시 파일 → 이름 바꾸기로 안전하게 저장한다.

---

## 2. UI 디자이너 실행하기

UI 디자이너(`apps/ui-designer`)는 게임 로직이 없는 독립 애플리케이션이다. 중앙 미리보기는 egui 로 흉내 내지 않고 게임과 똑같은 `nexus-ui` → `nexus-render-wgpu` 파이프라인으로 그린다.

```bash
# 기본 내장 화면(main_menu·hud·scope·pause·settings·result)과 HyperTrigger 기본 카탈로그로 바로 시작
cargo run -p ui-designer

# 루트슈터 샘플 프로젝트 열기 (메인 화면 / 설정 화면 바로 보기)
cargo run -p ui-designer -- --project ui_samples/looter_shooter --screen main_menu
cargo run -p ui-designer -- --project ui_samples/looter_shooter --screen settings

# 특정 프로젝트 폴더와 카탈로그 JSON, 시작 화면 지정
cargo run -p ui-designer -- --project <프로젝트 폴더> --catalog <카탈로그.json> --screen hud

# 기본 내장 화면·테마·스킨·그림·카탈로그를 프로젝트 폴더로 한 번에 내보내기
cargo run -p ui-designer -- --export <대상 폴더>
```

### 창 없이 스크린샷으로 확인하기 (자동 검증)

| 환경 변수 | 설명 |
|---|---|
| `HT_PROJECT=<폴더>` | 열 프로젝트 폴더 |
| `HT_CATALOG=<파일>` | 바인딩 카탈로그 JSON 파일 |
| `HT_DESIGNER_OPEN=<화면>` | 시작할 때 열 화면 (`main_menu`, `hud`, `scope`, `pause`, `settings`, `result`) |
| `HT_DESIGNER_STATE=<이름 또는 번호>` | 미리보기 상태 프리셋 (`"재장전 중 · 체력 낮음"`, `"승리"`, `"패배"` 등) |
| `HT_DESIGNER_PRESET=<프리셋>` | `720p`, `1080p`, `1440p`, `21:9`, `portrait`, `fit` |
| `HT_DESIGNER_PLAY=1` | 눌러 보기 모드로 시작 |
| `HT_SCREENSHOT=<경로.png>` · `HT_SCREENSHOT_FRAME=<N>` | N번째 프레임을 PNG 로 저장하고 자동 종료 |
| `HT_UI_FONT=<ttf>` | 한글 글꼴 파일 직접 지정 (없으면 OS 기본 한글 후보 순회) |

예시:
```powershell
$env:HT_DESIGNER_OPEN='hud'
$env:HT_DESIGNER_STATE='재장전 중 · 체력 낮음'
$env:HT_SCREENSHOT='hud_reload.png'
$env:HT_SCREENSHOT_FRAME='15'
cargo run -p ui-designer
```

---

## 3. 화면 · 위젯 · 레이아웃

### 3.1 화면 공통 속성
- `name` — 사람에게 보이는 화면 이름
- `transition` — 열릴 때 전환 효과 (`Fade`, `Slide`, `Pop`, 시간 `ms`)
- `modal` — `true` 면 아래에 깔린 화면의 클릭을 막고 어두운 덮개(`backdrop`)를 깐다
- `pause` — `true` 면 이 화면이 열려 있는 동안 시뮬레이션을 멈추라고 엔진에 알린다 (`ui.wants_pause()`)
- `cursor` — `true` 면 마우스 잠금을 풀어 커서를 보이게 한다 (`ui.wants_cursor()`)

### 3.2 위젯 공통 속성
- `id` — 한 화면 안에서 유일한 이름
- `anchor` — 9방향(`TopLeft`~`BottomRight`) + `Stretch`(부모 가득 채움)
- `pos` · `size` — UI 픽셀(`scale` 곱하기 전)
- `show` — 카탈로그 `bool` 값 이름 (예: `"reloading"`, 반대는 `"!scoped"`, 목록 부품 안에서는 `".selected"`)
- `stack` — 자식 자동 정렬(`Row` / `Column`, `gap`, `pad`, `align`). 숨겨진 자식은 자리를 차지하지 않는다.
- `skin` · `style` — 스킨 이름(`None` = 테마 기본, `Some("")` = 색만)과 위젯 단위 색 덮어쓰기

### 3.3 위젯 종류 (게임과 무관한 11종)

| 종류 | 용도 및 바인딩 |
|---|---|
| `Panel` | 창·묶음 컨테이너 (`frame: true` 면 테두리·바탕 또는 스킨) |
| `Fill` | 단색 사각형. `alpha_value` 에 `ratio` 값을 걸면 피격 붉은 화면처럼 알파가 동적으로 변한다 |
| `Image` | 고정 PNG(`path`) 또는 카탈로그 `image` 값(`value`), 9분할(`border`), 비율 유지(`ImageFit::Contain` + `pad_color`) |
| `Text` | 한 줄 문구 틀 (`"{ammo} / {magazine}"`, 소수 자리 `"{time_left:.0}"`, 목록 안 `"{.name}"`), 배율·맞춤 |
| `Paragraph` | 폭에 맞춰 자동 줄바꿈되는 여러 줄 글 |
| `Bar` | `ratio`(0..1) 값에 따라 채워지는 막대 (`LeftToRight`, `RightToLeft`, `BottomToTop`, `TopToBottom`) |
| `Button` | 클릭 시 카탈로그 이벤트 + 타입별 인자(`event: "select_weapon", args: [2]`) 발생 |
| `List` | 카탈로그 목록(`weapons`, `log`)을 줄 부품(`item_part`)으로 반복 표시 + 줄 클릭 이벤트 |
| `Grid` | 카탈로그 목록을 열 수·칸 크기에 맞춰 격자로 표시 + 칸 클릭 이벤트 |
| `Crosshair` | 벌어짐 비율(`spread`, `invert: true` 면 정조준 시 오므라듦)과 명중 표시(`hit`)를 그리는 FPS 조준점 |
| `Part` | `ui/parts/<이름>.ui.ron` 재사용 부품 삽입 |

---

## 4. 바인딩 카탈로그

엔진이 내보내는 JSON 파일(없으면 HyperTrigger 기본 초안 사용)이 화면에서 쓸 수 있는 이름을 정의한다.

- 타입: `int` · `float` · `ratio`(0..1) · `bool` · `text` · `image`
- 디자이너는 카탈로그를 **읽기만** 한다. 카탈로그에 없는 이름은 빨갛게 경고하지만 자동으로 지우지 않는다(게임 쪽 카탈로그가 나중에 추가될 수 있으므로).
- HyperTrigger 기본 카탈로그 초안:
  - **값:** `health`, `max_health`, `health_ratio`, `shield`, `max_shield`, `shield_ratio`, `level`, `xp_ratio`, `credits`, `ammo`, `magazine`, `has_magazine`, `reloading`, `reload_ratio`, `weapon_name`, `weapon_rarity`, `weapon_slot`, `objective_text`, `enemies_left`, `time_left`, `distance_left`, `hit_marker`, `hurt_ratio`, `aim_ratio`, `scoped`, `game_state`, `won`, `lost`, `mode`, `fps`, `frame_ms`, `display_mode`, `resolution_label`, `mouse_sens`, `mouse_sens_ratio`, `ads_sens`, `ads_sens_ratio`, `crosshair_color_name`, `crosshair_gap_px`, `crosshair_gap_ratio`, `crosshair_dot`, `crosshair_dot_label`
  - **목록:** `weapons`(name·slot·selected·ammo·magazine), `log`(text·age)
  - **이벤트:** `start_game`, `load_game`, `quit_game`, `resume`, `restart`, `pause`, `quit_to_observe`, `select_weapon(slot)`, `next_weapon`, `prev_weapon`, `close_screen`, `open_screen(name)`, `cycle_display_mode(step)`, `cycle_resolution(step)`, `step_mouse_sens(delta)`, `step_ads_sens(delta)`, `cycle_crosshair_color(step)`, `step_crosshair_gap(delta)`, `toggle_crosshair_dot`, `reset_settings`, `apply_settings`
  - **상태 프리셋:** 기본 전투, 재장전 중 · 체력 낮음, 정조준 · 명중, 저격 조준경, 승리, 패배

---

## 5. 편집 · 부품 · 스킨 · 미리보기 · 검사 창

### 편집 도구
- **캔버스:** 해상도 프리셋(720p·1080p·1440p·21:9 울트라와이드·세로 창·창 맞춤), UI 배율, 배경 스크린샷 깔기(파일 → 배경 스크린샷 열기), 끌어 옮기기·오른쪽 아래 손잡이로 크기 조절, 스냅 격자(4/8/16px)·눈금 표시.
- **위젯 트리:** 끌어서 순서 바꾸기(Shift+끌기로 자식 넣기), `보/숨` 숨기기, `열/잠` 잠그기, `Ctrl+클릭` 다중 선택.
- **단축키:** `Ctrl+S` 저장 · `Ctrl+Z` 되돌리기 · `Ctrl+Y` 다시 하기 · `Ctrl+C`/`V`/`D` 복사·붙여넣기·복제 · `Del` 삭제 · 화살표 1px 이동(`Shift+화살표` 8px).
- **정렬/간격:** 2개 이상 선택 후 `편집` 메뉴에서 왼쪽·가운데·오른쪽·위·아래 맞춤, 3개 이상 선택 시 가로·세로 간격 고르게.
- **부품:** 위젯(들)을 고르고 트리 하단에서 **부품으로 묶기**로 `ui/parts/<이름>.ui.ron` 생성, 속성 창에서 **부품 원본 열기**, 부품 탭에서 **쓰는 곳 목록** 확인.

### 스킨 (테마 · 스킨 탭)
- 역할(`버튼`, `막대`, `격자 칸`, `창 테두리`, `목록 줄`)마다 기본 스킨을 지정하거나 개별 위젯에 입힌다.
- **내장 생성기:** 모양(`코믹 잉크`, `둥근`, `각진`, `깎은`, `장식`)과 바탕·테두리·강조색을 고르면 상태별 시트 PNG(`ui/images/<이름>.png`)와 9분할 스킨을 바로 만든다.
- **생성형 이미지 (선택):** `NEXUS_IMAGEGEN_CMD` 환경 변수를 지정하고 디자이너를 켜면 외부 생성 명령으로 스킨 그림을 만들 수 있다 (`{prompt_file}`, `{out}` 치환).

### 미리보기 · 눌러 보기
- **상태 프리셋:** 카탈로그 `states` 버튼으로 재장전·체력 낮음·조준경·승리·패배 상태를 즉시 전환하고, 아래 슬라이더·체크박스로 모든 값을 실시간 조절할 수 있다.
- **눌러 보기 모드(`▶ 눌러 보기`):** 캔버스의 버튼·목록 줄을 직접 눌러 이벤트 기록 창(`restart()`, `select_weapon(2)` 등)을 확인한다. `open_screen`·`close_screen`·`resume` 이벤트는 디자이너 안 화면 스택에서 실제로 화면을 열고 닫는다.
- **전환 재생(`▶ 전환 재생`):** 현재 화면의 `Fade`·`Slide`·`Pop` 전환 효과를 재생한다.

### 검사 창 (하단)
- 카탈로그에 없는 값·목록·이벤트, 이벤트 인자 개수·타입 불일치, 중복 `id`, 없는 부품·스킨·그림, 쓰이지 않는 부품을 실시간 검사한다.
- 5개 해상도 프리셋(720p·1080p·1440p·21:9·세로 창)마다 **화면 밖 이탈·형제 겹침·글자 잘림**을 경고하며, 항목을 누르면 해당 화면과 위젯으로 바로 이동한다.

---

## 6. 기본 내장 화면 6종 (네오 택티컬 코믹 잉크 화풍)

| 화면 | 구성 |
|---|---|
| `main_menu` | 비대칭 네오 택티컬 배경 아트워크(`ui/images/main_bg_art.png`), 좌측 타이틀·태그라인과 버튼 3종(**게임 시작** `start_game`, **불러오기** `load_game`, **게임 종료** `quit_game`), 우측 하단 저장된 요원 프로필 카드(`LV.{level} · {credits} CR`) |
| `hud` | 피격 붉은 화면(`hurt_ratio`), 조준점(`aim_ratio`·`hit_marker`, `scoped` 시 숨김), 상단 임무·적 카운터 스트립, 좌상단 전리품·전투 로그(`log_row`), 우상단 크레딧·FPS 텔레메트리, 좌하단 요원 레벨·실드/체력 듀얼 바이탈 클러스터, 하단 중앙 슬림 경험치 바(`xp_ratio`), 우하단 무기 등급·탄약/재장전 모듈과 3슬롯 무기 목록(`weapon_row`, 클릭 시 `select_weapon(slot)`) |
| `scope` | `scoped` 일 때 원 밖 검정 마스크(`ui/images/scope_mask.png`, `ImageFit::Contain`) + 십자선·눈금·붉은 중앙점 + 무기/탄약 표시 |
| `pause` | `modal`·`pause`·`cursor`·`Pop` 전환 — 계속하기(`resume`), 환경 설정(`open_screen("settings")`), 처음부터 다시(`restart`), 관찰 모드로(`quit_to_observe`) |
| `settings` | `modal`·`pause`·`cursor`·`Pop` 전환 — **화면 크기**(화면 모드·해상도 전환), **마우스 감도**(일반·정조준 감도 막대/증감), **크로스헤어**(색상·조준선 간격·중앙 점 토글 + 실시간 미리보기 카드), 기본값 복원·취소·적용 및 저장 |
| `result` | `modal`·`pause`·`cursor`·`Slide` 전환 — `won` 승리 / `lost` 패배 배너 + 처음부터 다시·관찰 모드로 |

---

## 7. 엔진 연동 (`nexus-ui` API)

`nexus-ui` 는 `nexus-core`·`nexus-render`·`nexus-assets` 에만 의존한다 (wgpu·egui·winit·파일 시스템 의존 없음).

```rust
let theme = nexus_ui::Theme::from_ron(theme_text)?;
let screen = nexus_ui::Screen::from_ron(screen_text)?;
let report = screen.check(&catalog); // 로드 시 바인딩 검사
let used_events = screen.events();   // 핸들러 누락 경고용

let mut ui = nexus_ui::Ui::new(theme);
ui.set_font_bytes(font_bytes);
ui.register_part("weapon_row", weapon_row_part);
ui.push("hud", screen);

// 프레임 바깥: 동적 값의 새 한글 글자를 아틀라스에 굽는다
ui.note_catalog_values(&catalog, &values);
ui.ensure_glyphs(&mut renderer)?;

// 매 프레임
ui.frame(viewport, &values, &input, dt, &mut render_commands);
for ev in ui.drain_events() {
    // ev.name, ev.args, ev.screen, ev.widget_id
}
if ui.wants_pause() { /* 시뮬레이션 일시정지 */ }
if ui.wants_cursor() { /* 마우스 잠금 해제 */ }
```

핫 리로드: 디스크의 `.ui.ron` / `theme.ron` 이 바뀌면 `from_ron` 으로 다시 읽어 `ui.replace_screen(id, screen)` / `ui.set_theme(theme)` 만 호출하면 실행 중인 게임에 즉시 반영된다.

---

## 8. HUD 성능 예산 및 측정 방법

목표 예산(1080p 내장 그래픽 60fps 기준):
- **HUD 한 장 CPU 시간:** `0.30 ms` 이하
- **드로우 콜:** `20` 이하 (페인터 순서를 보존하는 텍스처 배처가 같은 텍스처·아틀라스를 자동 병합)

### 측정 명령
```bash
cargo test --release -p nexus-ui hud_stays_within_cpu_and_draw_call_budget -- --nocapture
```

위 시험은 1920×1080 뷰포트에서 실제 한글 TTF 글리프 아틀라스를 올린 기본 `hud` 화면을 200프레임 연속 실행해 평균 CPU 시간과 `count_draw_calls(&commands)` 를 측정한다.

### 실측 결과 (2026-12-24, `release` 빌드, 9분할 스킨 전부 적재 기준)
- **드로우 콜:** `10` (예산 20 이하)
- **평균 CPU 시간:** `0.075 ms` (예산 0.30 ms 이하)
- **의존성 경계 확인:** `cargo tree -p nexus-ui` 에 `wgpu`·`egui`·`winit` 없음.
