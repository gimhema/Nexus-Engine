# HyperTrigger UI 디자이너 — 개발 요구사항

HyperTrigger(프롬프트 → 게임을 만드는 FPS 엔진)의 **게임 UI 를 코드 없이 디자인하는 별도 애플리케이션**과,
그 결과물을 게임이 읽어 그리는 **공용 UI 크레이트**를 만드는 작업 명세다. 이 문서는 개발 담당 에이전트에게 넘기는 것이다.

작성 2026-12-22 · 워크스페이스 `NexusEngine/HyperTrigger` · 엔진 문서 `HyperTrigger/CLAUDE.md`(머신별, 추적 안 함)

---

## 0. 한 문장 요약

**디자이너는 "모양"만 만들고, 게임은 "이름"으로 동작을 붙인다.**
UI 파일에는 위젯 배치·스킨·글자와 함께 **바인딩 이름**(`{health}`, 이벤트 `restart`)만 적힌다.
어떤 이름이 있는지는 게임이 내보내는 **바인딩 카탈로그**가 정하고, 디자이너는 그 카탈로그로 고르기·검사·미리보기를 한다.

---

## 1. 범위

| 이 작업에 포함 | 포함하지 않음 |
|---|---|
| `crates/nexus-ui` — UI 파일 형식·레이아웃·그리기(렌더 명령)·클릭 판정·이벤트 큐 | 게임 로직, 이벤트 핸들러 코드 |
| `apps/ui-designer` — 순수 디자인 도구 (egui 앱) | HyperTrigger 의 HUD 를 새 UI 로 갈아 끼우는 일 (엔진 쪽이 7장의 API 로 한다) |
| 바인딩 카탈로그 형식(JSON)과 검사기 | 스크립트 언어, 타임라인 애니메이션 편집기 |
| 시작 화면 묶음(8장)과 HyperTrigger 용 첫 카탈로그 초안 | 에디터 도구 UI(프롬프트 창·상단 메뉴) — 그건 egui 로 남는다 |

**결정된 것 (사용자, 2026-12-22):** 디자이너는 HyperTrigger 안의 모드가 아니라 **독립 애플리케이션**이다.

---

## 2. 참고 구현 — WorldEditor 의 데이터 UI

같은 저장소의 `NexusEngine/WorldEditor` 에 이미 "디자인은 데이터, 동작은 이름" 방식의 UI 가 있다. **처음부터 만들지 말고 옮겨 와 일반화**한다.

| WorldEditor 파일 | 내용 | 가져올 것 / 버릴 것 |
|---|---|---|
| `apps/world-editor/src/screen.rs` (≈5400줄) | 화면 파일(`*.ui.ron`) 형식, 위젯 트리, 앵커, 자동 정렬(`stack`), 재사용 부품(`Part`), 전환 효과, 스킨 적용, 그리기, 클릭 판정 | **형식·레이아웃·그리기·판정은 가져온다.** RPG 값(`{gold}`·`{npc_name}`…)·RPG 동작(`NpcRow`·`EquipSkill`…)·RPG 목록 출처(가방·스킬·제작)는 **버리고 카탈로그 이름으로 바꾼다** |
| `apps/world-editor/src/screen_editor.rs` (≈2300줄) | 위젯 편집기(F7) — 트리·속성·값 고르기·색 덮어쓰기·스킨 편집·되돌리기 | 디자이너 앱의 출발점. 에디터 안 창이 아니라 독립 앱으로 |
| `apps/world-editor/src/ui_skin.rs` (≈900줄) | 스킨(상태별 그림, 9분할), 내장 스킨 그림 생성기, 생성형 이미지 연동 | **그대로 가져온다** (생성형은 선택) |
| `WorldEditor/UI_GUIDE.md` | 디자이너용 사용 설명 | 새 디자이너용으로 다시 쓴다 |
| `testdata/fixture/ui/*.ui.ron` | 화면 파일 예 (hud·character·craft…) | 형식 참고용 |

WorldEditor 쪽 코드는 **고치지 않는다** (HyperTrigger 는 별도 워크스페이스로 갈라졌다 — 두 벌이 따로 간다).

---

## 3. 구조

```text
HyperTrigger/
├── crates/nexus-ui        (새) UI 형식 · 레이아웃 · 그리기 · 판정 · 이벤트 — 게임과 디자이너가 함께 쓴다
├── apps/ui-designer       (새) 디자인 도구 — egui. 게임 로직 없음
└── hyper_trigger          (기존) UI 파일 로드 → 값 공급 · 이벤트 핸들러 등록 (엔진 쪽 작업)
```

- `nexus-ui` 는 `nexus-core`·`nexus-render`·`nexus-assets` 에만 의존한다. **wgpu·egui·winit·파일 시스템을 모른다** (바이트·문자열을 받는다) — `nexus-assets` 와 같은 원칙.
- **미리보기 = 실제 게임 화면.** 디자이너도 `nexus-ui` 로 그린 렌더 명령을 `nexus-render-wgpu` 로 그려 보여 준다. egui 로 흉내 내 그리지 않는다.
- 디자이너 앱의 도구 UI(트리·속성 패널)는 egui (`nexus-render-wgpu` 의 `ui` 피처, WorldEditor 와 같은 방식).

---

## 4. UI 파일 형식

### 4.1 파일

| 파일 | 위치 (HyperTrigger 프로젝트 폴더 기준) | 내용 |
|---|---|---|
| 화면 | `ui/<이름>.ui.ron` | 위젯 트리 한 장 (HUD, 일시정지, 승패…) |
| 부품 | `ui/parts/<이름>.ui.ron` | 여러 화면이 쓰는 묶음 |
| 테마 | `ui/theme.ron` | 배율, 기본 색·칸 크기(`style`), 스킨들, 역할별 기본 스킨, 글꼴 |
| 그림 | `ui/images/*.png` | 스킨·아이콘 그림 |

- RON, `version` 필드, **줄바꿈 `\n` 고정**, 저장은 결정적(같은 내용 → 같은 바이트). 읽을 때 틀린 곳을 한국어로 알려 주고 거절한다.
- 엔진에 **기본 화면·테마를 내장**하고 프로젝트 폴더의 파일이 있으면 그쪽을 먼저 쓴다 (WorldEditor 와 같은 규칙).

### 4.2 위젯 (공통 필드)

`id`(화면 안에서 유일), `anchor`(9방향 + 늘이기), `pos`·`size`(UI 픽셀), `show`(보이기 조건 — **카탈로그의 bool 값 이름**, 예 `show: "reloading"`, `!` 로 반대), `stack`(자식 자동 정렬), `style`(색 덮어쓰기), `skin`, `children`.

### 4.3 위젯 종류 (게임과 무관한 것만)

| 종류 | 바인딩 |
|---|---|
| `Panel` / `Fill` | — |
| `Image` | 고정 그림 또는 카탈로그 그림 값 |
| `Text` / `Paragraph` | 문구 틀 `"{ammo} / {magazine}"` — 중괄호 안은 카탈로그 값 이름. 숫자 형식 `{time_left:.0}` |
| `Bar` | 비율 값(0..1) 이름, 방향, 채움 스킨 |
| `Button` | **이벤트 이름 + 인자** (`event: "select_weapon", args: [2]`) |
| `List` | 목록 값 이름 + **줄 틀**(부품 하나를 줄마다 되풀이, 줄 안에서 `{.name}` 처럼 항목 필드) + 줄 이벤트 |
| `Grid` | 목록 값 + 칸 크기·열 수 (아이콘 격자) |
| `Crosshair` | 벌어짐 비율 값 (FPS 조준점 — 지금 엔진이 egui 로 그리는 것) |
| `Part` | 부품 화면 이름 |

WorldEditor 의 `EquipSlot`·`RecipeIcon`·`Minimap`·`PlayerPreview` 같은 RPG 전용 위젯은 옮기지 않는다 (필요해지면 카탈로그 값으로 일반화).

### 4.4 화면 (공통 필드)

`name`, `transition`(Fade·Slide·Pop), **`modal`**(true 면 뒤 화면 클릭을 막는다), **`pause`**(true 면 열려 있는 동안 게임 시뮬레이션을 멈추라고 엔진에 알린다), **`cursor`**(true 면 마우스 잠금을 푼다 — FPS 에서 메뉴를 쓰려면 필요).

---

## 5. 바인딩 카탈로그 (계약)

**게임이 무엇을 보여 주고 무엇을 받을 수 있는지의 목록.** 엔진이 JSON 으로 내보내고(`hyper_trigger --export-ui-catalog <파일>` — 엔진 쪽이 만든다), 디자이너가 읽는다.

```json
{
  "version": 1,
  "game": "HyperTrigger",
  "values": [
    { "name": "health",       "type": "int",   "label": "체력",            "sample": 72 },
    { "name": "health_ratio", "type": "ratio", "label": "체력 비율 (0..1)", "sample": 0.72 },
    { "name": "reloading",    "type": "bool",  "label": "재장전 중",        "sample": false },
    { "name": "weapon_name",  "type": "text",  "label": "든 무기 이름",      "sample": "소총" }
  ],
  "lists": [
    { "name": "weapons", "label": "무기 목록",
      "fields": [ { "name": "name", "type": "text" }, { "name": "slot", "type": "int" }, { "name": "selected", "type": "bool" } ],
      "sample": [ { "name": "소총", "slot": 1, "selected": true }, { "name": "산탄총", "slot": 2, "selected": false } ] }
  ],
  "events": [
    { "name": "restart",       "label": "처음부터 다시" },
    { "name": "select_weapon", "label": "무기 고르기", "args": [ { "name": "slot", "type": "int" } ] }
  ],
  "states": [
    { "name": "재장전 중 · 체력 낮음", "values": { "reloading": true, "health": 12, "health_ratio": 0.12 } }
  ]
}
```

- 타입: `int` · `float` · `ratio`(0..1) · `bool` · `text` · `image`(그림 경로).
- `sample` 은 디자이너 미리보기 기본값, `states` 는 미리보기 상태 묶음(디자이너가 골라 볼 수 있다).
- 카탈로그는 **버전**이 있다. 디자이너는 카탈로그에 없는 이름을 빨갛게 표시하지만 **지우지 않는다**(카탈로그가 나중에 따라올 수 있다).
- 디자이너는 카탈로그를 **읽기만** 한다 — 이름을 새로 만드는 곳은 게임이다.

### 5.1 HyperTrigger 첫 카탈로그 (초안 — 엔진 쪽이 확정)

| 종류 | 이름 |
|---|---|
| 값 | `health` `max_health` `health_ratio` · `ammo` `magazine` `has_magazine` `reloading` `reload_ratio` · `weapon_name` `weapon_slot` · `objective_text` `enemies_left` `time_left` `distance_left` · `hit_marker`(bool) `hurt_ratio` · `aim_ratio` `scoped` · `game_state`(text: playing·won·lost) `won` `lost` · `mode`(observe·play) · `fps` `frame_ms` |
| 목록 | `weapons`(name·slot·selected·ammo·magazine) · `log`(text·age) |
| 이벤트 | `resume` `restart` `pause` `quit_to_observe` `select_weapon(slot)` `next_weapon` `prev_weapon` `close_screen` `open_screen(name)` |

---

## 6. 런타임 (`nexus-ui`) 이 엔진에 주는 API

엔진 쪽이 이 API 로 HUD·메뉴를 붙인다. 이름·서명은 제안이고, 지켜야 할 것은 **성질**이다.

```rust
let theme = nexus_ui::Theme::from_ron(text)?;                    // 테마
let screen = nexus_ui::Screen::from_ron(text)?;                  // 화면
let report = screen.check(&catalog);                             // 없는 이름·인자 타입 — 로드할 때 경고
let mut ui = nexus_ui::Ui::new(theme);                           // 화면 스택
ui.push("hud", screen);                                          // 열기 / ui.pop(), ui.top()
ui.frame(viewport, &values, &input, dt, &mut render_commands);   // 레이아웃 + 그리기 + 클릭 판정
for event in ui.drain_events() { /* event.name, event.args, event.screen */ }
ui.wants_pause(); ui.wants_cursor(); ui.consumed_click();       // 맨 위 화면의 성질
```

- `values` 는 트레이트(`fn value(&self, name) -> Option<Value>`, `fn list(&self, name) -> Option<&[Row]>`) — 엔진이 매 프레임 월드에서 읽어 준다. **UI 는 게임 상태를 바꾸지 않는다** — 바꾸고 싶으면 이벤트를 낸다.
- 그리기는 **렌더 명령**(`nexus-render` 의 `SetSpace(Screen)`·`DrawRect`·`DrawSprite`, 글자는 글리프 아틀라스)으로 낸다 — 백엔드 무관.
- 글자: 한글이 나와야 한다. 값에서 오는 글자(무기 이름 등)도 아틀라스에 굽는다 (WorldEditor `note_values` 방식).
- 이벤트는 큐로 쌓이고 엔진이 프레임마다 비운다. **핸들러가 없는 이벤트**는 엔진이 로드할 때 경고할 수 있게 `screen.events()` 로 목록을 준다.
- 파일이 바뀌면 다시 읽을 수 있어야 한다(핫 리로드 — 디자이너에서 저장하면 실행 중인 게임에 바로 보이게).

### 성능 (저사양 목표 — 내장 그래픽 1080p 60fps)

- HUD 한 장: CPU 0.3ms 이하, 드로우 콜 20 이하(같은 아틀라스·스킨은 한 묶음), 매 프레임 할당 최소.
- 레이아웃은 화면·뷰포트·값이 바뀔 때만 다시 (값 글자만 바뀌면 그 위젯만).

---

## 7. 디자이너 앱 (`apps/ui-designer`) 요구사항

### 7.1 기본

| 항목 | 요구 |
|---|---|
| 열기 | HyperTrigger 프로젝트 폴더(또는 아무 폴더의 `ui/`)와 **카탈로그 JSON** 을 연다. 카탈로그가 없으면 엔진 내장 초안(5.1)을 쓴다 |
| 캔버스 | 가운데 미리보기 — 해상도 프리셋 720p·1080p·1440p·울트라와이드(21:9)·세로 창, UI 배율. 배경으로 게임 스크린샷을 깔 수 있게 (빈 배경이면 HUD 감이 안 온다) |
| 트리 | 위젯 트리 — 끌어서 순서·부모 바꾸기, 이름 바꾸기, 숨기기/잠그기 |
| 속성 | 고른 위젯의 필드 — 앵커 9칸 고르기, 위치·크기, 보이기 조건(카탈로그 bool 드롭다운), 스킨, 색 |
| 바인딩 | 글자 틀에 **값 넣기** 드롭다운(카탈로그 묶음·설명·타입), 버튼에 **이벤트 고르기**(인자 입력칸이 타입에 맞게), 목록에 **목록 값 + 줄 부품** |
| 편집 | 끌어 옮기기·크기 바꾸기 손잡이, 격자·눈금 맞추기(스냅), 정렬·간격 고르게(여러 개), 복사·붙여넣기·복제, 되돌리기/다시(끌기 한 번 = 한 단계) |
| 부품 | 고른 위젯들을 부품으로 묶기, 부품 원본 열기, 부품을 쓰는 곳 목록 |
| 스킨 | WorldEditor 의 스킨 편집(상태별 그림, 9분할 가장자리, 내장 생성기) |
| 저장 | 4.1 형식, 저장 전에 **게임과 같은 읽기로 다시 읽어 검사**, 임시 파일 → 이름 바꾸기 |

### 7.2 미리보기

- **상태 고르기:** 카탈로그 `states`(재장전 중·체력 낮음·승리…)와 값 직접 바꾸기(슬라이더·입력칸).
- **눌러 보기 모드:** 버튼을 누르면 이벤트가 기록 창에 `restart()` / `select_weapon(2)` 로 뜬다. `open_screen`·`close_screen` 은 디자이너 안에서 실제로 화면을 열고 닫아 흐름을 확인할 수 있게.
- 전환 효과(Fade·Slide·Pop) 재생.

### 7.3 검사 창

- 카탈로그에 없는 값·목록·이벤트, 인자 타입 불일치, 같은 `id`, 화면 밖으로 나간 위젯, 없는 그림·스킨, 쓰이지 않는 부품.
- 해상도 프리셋마다 **겹침·잘림 경고**(글자가 칸을 넘친다 등).

### 7.4 하지 않는 것

- 게임 로직·핸들러를 쓰지 않는다. 이벤트는 이름뿐이다.
- 카탈로그를 고치지 않는다.

---

## 8. 처음에 만들어 둘 화면 (HyperTrigger 기본 내장)

지금 엔진이 egui 로 그리는 것을 이 형식으로 옮긴 것 + 새 메뉴. 디자인은 **코믹 잉크 화풍**(굵은 검은 테두리, 또렷한 색 — `CLAUDE.md` 「화풍」)에 어울리게.

| 화면 | 내용 |
|---|---|
| `hud` | 조준점(`Crosshair`, 정조준이면 오므라듦·`scoped` 면 숨김), 체력 막대·숫자, 탄 `{ammo} / {magazine}`(재장전 중이면 "재장전…"), 무기 목록(고른 것 표시), 목표 줄, 맞힘 표시, 피격 붉은 화면, 기록 몇 줄 |
| `scope` | 저격 조준경 (원 밖 검게·십자선) — `scoped` 일 때 |
| `pause` | 계속·처음부터·관찰로 — `modal`·`pause`·`cursor` |
| `result` | 승리/패배 + 처음부터·관찰로 |

---

## 9. 공통 규칙 (워크스페이스)

- Rust edition 2024, 툴체인 **1.95.0 고정**, `cargo fmt`(LF), `cargo clippy --workspace --all-targets -- -D warnings`, 워크스페이스 린트(`unsafe_code = deny` 등). egui·egui-wgpu·egui-winit 은 **0.36 같은 마이너**.
- 소스 주석·문서·UI 문자열은 **한국어**.
- 시스템 패키지가 필요한 의존성(OS 파일 대화 상자 `rfd` 등) 금지 — 파일 창은 직접 만든다(WorldEditor 와 같은 이유).
- 한글 글꼴: WorldEditor `KOREAN_FONT_CANDIDATES` 순회 방식, `HT_UI_FONT` 로 지정.
- **창 없이 확인:** 디자이너도 `HT_DESIGNER_OPEN=<화면>`·`HT_SCREENSHOT=out.png`·`HT_SCREENSHOT_FRAME=N` 으로 열고 찍고 닫히게 (엔진과 같은 검증 방식). UI 변경은 스크린샷으로 눈으로 확인한다.
- 커밋은 사용자가 직접 한다 — 에이전트는 커밋하지 않는다.

---

## 10. 받기 전 확인 (체크리스트)

- [ ] `nexus-ui` 가 wgpu·egui·winit·파일 시스템에 의존하지 않는다 (`cargo tree -p nexus-ui`)
- [ ] 화면·테마·부품 RON 왕복(읽기 → 쓰기 → 같은 바이트) 시험
- [ ] 카탈로그 검사 시험 — 없는 값·이벤트·인자 타입·같은 id
- [ ] 레이아웃 시험 — 앵커 9방향 × 해상도 프리셋, `stack` 정렬, 숨은 자식이 자리를 비움
- [ ] 클릭 판정 → 이벤트 큐 시험 (모달이 뒤 화면 클릭을 막는다, 숨은 위젯은 안 눌린다)
- [ ] 한글 글자가 미리보기와 게임에서 같게 나온다 (스크린샷)
- [ ] 8장 화면 4종이 디자이너에서 열리고, 상태 미리보기(재장전·체력 낮음·승리·패배)가 스크린샷으로 확인된다
- [ ] 눌러 보기 모드에서 이벤트 기록이 맞다
- [ ] HUD 한 장 CPU 시간·드로우 콜이 6장의 예산 안 (측정 방법을 문서에)
- [ ] `cargo fmt --check`·`clippy -D warnings`·`cargo test --workspace` 통과
- [ ] 디자이너 사용 설명서 `HyperTrigger/UI_GUIDE.md` (WorldEditor 것을 바탕으로 새로)

---

## 11. 정해지지 않은 것 (진행 중 사용자에게 물을 것)

1. **일시정지:** 메뉴가 열리면 시뮬레이션을 멈출지(싱글이라 멈추는 쪽을 기본으로 제안), 화면의 `pause` 로 맡길지.
2. **키 입력:** 메뉴를 여는 키(Esc 는 지금 "관찰로 돌아가기")와 게임패드 탐색(포커스 이동) 지원 여부.
3. **Claude 생성과의 연결:** 프롬프트로 HUD 모양까지 만들게 할지 — 한다면 같은 카탈로그로 검사한다(나중 일).
4. **스킨 그림 생성형 연동**(WorldEditor `NEXUS_IMAGEGEN_CMD`)을 처음부터 넣을지.
