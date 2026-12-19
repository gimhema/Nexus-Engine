//! 플레이 모드 — 편집 중인 씬을 **그 자리에서** 시뮬레이션으로 돌린다 (S7-1).
//!
//! ```text
//! 씬(편집 데이터) ──시작──▶ SimWorld (복사본) ──LocalAuthority.tick (20Hz)──▶ 화면
//!        ▲                                                   │
//!        └───────────── 정지하면 버린다 (씬은 그대로) ────────┘
//! ```
//!
//! - **씬을 바꾸지 않는다.** 시작할 때 씬을 복사해 시뮬레이션을 만들고, 정지하면 버린다.
//!   그래서 플레이 중 일어난 일(몬스터 사망 등)은 언두 기록과 무관하다.
//! - 입력은 Intent 로만 들어간다. 클릭한 대상에 **다가가는 것은 입력 쪽의 일**이다 (S6 설계) —
//!   [`PlaySession`] 의 주문(`Order`)이 매 tick `MoveTo`/`Attack`/`PickUp` 을 낸다.
//! - 에디터 `Scene` 과 `SimWorld` 는 핸들 공간이 다르다. 이름·색은 시작할 때 만든 대응표로 찾는다.
//! - 규칙 수치·아이템 이름은 [`GameData`] (`data/rules.ron` · `data/display.ron`) 에서 온다 — 코드에 수치가 없다.

use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use nexus_assets::{AnimState, SpriteAnimator, SpriteSheet};
use nexus_core::{Camera2d, Entity, Vec2, Vec3};
use nexus_render::{DEPTH_LAYER, RenderCommand, SpriteAnchor, TextureId, UvRect};
use nexus_script::RhaiHost;
use nexus_sim::{
    Authority, BagKind, ClassId, Condition, CraftId, EquipPos, EquipSlot, Event, Intent, ItemId,
    ItemStack, LocalAuthority, PortalDef, Price, Progress, QuestId, QuestState, Rejection,
    Relation, Service, ShopId, SimWorld, SkillId, TeleportId, TileCoord, Unit,
};

use crate::game_data::{ActorLook, GameData};
use crate::level::ViewMode;
use crate::save_file::SaveData;
use crate::scene::{ActorId, ItemKind, Scene};
use crate::sprites::{Look, NO_TINT, SpriteLibrary};

/// 쫓는 대상이 마지막 경로 지점에서 이만큼(m) 벗어나야 다시 경로를 잡는다 (AI 와 같은 값).
const REPATH_DISTANCE: f32 = 0.5;
/// 단축키 스킬을 대상 없이 눌렀을 때 적을 찾는 거리 (m).
const SKILL_SEARCH_RANGE: f32 = 10.0;
/// 이벤트 기록을 몇 줄까지 보관하나.
const LOG_LINES: usize = 10;

// 겹침 순서 (깊이 편향). 에디터 표시와 같은 규칙 — 지면 표시는 z = 0 + 편향.
const BIAS_PATH: f32 = 2.0 * DEPTH_LAYER;
const BIAS_ITEM: f32 = 3.0 * DEPTH_LAYER;
const BIAS_TARGET: f32 = 4.0 * DEPTH_LAYER;
const BIAS_SPRITE: f32 = 3.0 * DEPTH_LAYER;
const BIAS_BAR: f32 = 2.0 * DEPTH_LAYER;
/// 스킬 조준 마커 (표시 층) — 체력 막대 아래.
const BIAS_AIM: f32 = DEPTH_LAYER;
/// 발밑 둥근 그림자 — 지형 그림 위, 경로·아이템 아래. 폭(m)과 색.
const BIAS_SHADOW: f32 = 1.5 * DEPTH_LAYER;
const SHADOW_WIDTH: f32 = 1.5;
const SHADOW_COLOR: [f32; 4] = [0.0, 0.0, 0.0, 0.85];

/// HUD 기록 창에 넘길 최근 줄 수.
const LOG_ROWS: usize = 8;

/// 미니맵에 넘길 거리 (m) — 위젯 범위가 이보다 크면 가장자리가 빈다.
const MINIMAP_REACH: f32 = 80.0;

/// 쌓아 둘 소리 수 (T8).
const MAX_QUEUED_SOUNDS: usize = 8;

/// 날아가는 것의 색 (T8).
const PROJECTILE_TINT: [f32; 4] = [1.0, 0.85, 0.35, 1.0];

const PATH_COLOR: [f32; 4] = [1.0, 1.0, 1.0, 0.55];
const TARGET_COLOR: [f32; 4] = [1.0, 0.35, 0.30, 1.0];
/// 포털 구역 (R6) — 들어갈 수 있음 / 입장 조건이 맞지 않음.
const PORTAL_COLOR: [f32; 4] = [0.70, 0.50, 1.0, 0.9];
const PORTAL_LOCKED_COLOR: [f32; 4] = [0.55, 0.55, 0.60, 0.7];
const BAR_BACK: [f32; 4] = [0.05, 0.05, 0.07, 1.0];
const BAR_HP: [f32; 4] = [0.30, 0.85, 0.40, 1.0];
const BAR_HP_LOW: [f32; 4] = [0.95, 0.30, 0.25, 1.0];
const CORPSE_TINT: [f32; 4] = [0.35, 0.35, 0.38, 1.0];
/// 맞은 유닛을 붉게 깜빡인다 — 피격 그림이 없는 시트에도 맞은 것이 보이게. 곱하는 색이다.
const HIT_TINT: [f32; 4] = [1.0, 0.35, 0.35, 1.0];
/// 땅 아이템이 사라지기 전 깜빡이는 구간과 한 번의 켜짐·꺼짐 길이.
const ITEM_BLINK_BEFORE: Duration = Duration::from_secs(5);
const ITEM_BLINK_MS: u128 = 250;
/// 부활 직후 보호 중인 유닛이 깜빡이는 한 번의 길이.
const PROTECT_BLINK_MS: u128 = 100;
/// 겹쳐 그릴 3D 메쉬 한 장과 그 물감 색 (물들이는 재질에만 곱한다).
type Layer = (nexus_render::MeshId, [f32; 4]);

/// 시뮬레이션 한 tick (초) — 3D 동작을 tick 사이에서 보간할 때.
const TICK_SECS: f32 = 0.05;
/// 깜빡임 길이 (tick). 3 tick = 150ms.
const HIT_FLASH_TICKS: u8 = 3;
/// 클릭으로 집히는 몸통 높이 (m, 카메라 up 축 기준) — 시트마다 키가 달라도 누르기 판정에는 이 정도면 된다.
const PICK_BODY_HEIGHT: f32 = 1.2;
/// 벨트스크롤에서 좌우를 바꾸는 가로 성분 — 이보다 작으면(거의 위아래로 걸으면) 보던 쪽을 유지한다.
const SIDE_FACING_DEADZONE: f32 = 0.1;

/// 클릭 지점(지면)에서 유닛 몸통까지의 거리. 몸통은 발밑에서 `lift`(지면 벡터)만큼 뻗은 선분이다 —
/// 화면에서 위로 선 스프라이트를 지면에 내려 놓은 자리.
fn body_distance(at: Vec2, foot: Vec2, lift: Vec2) -> f32 {
    let len2 = lift.length_squared();
    let t = if len2 > 0.0 {
        ((at - foot).dot(lift) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    at.distance(foot + lift * t)
}

/// 벨트스크롤에서 왼쪽을 보는가. 가로로 움직일 때만 바뀌고, 위아래로 걸으면 보던 쪽을 유지한다 —
/// 그러지 않으면 똑바로 위로 걷는 캐릭터가 부동소수 오차로 좌우를 오간다.
fn side_facing_west(heading: f32, was_west: bool) -> bool {
    let x = heading.cos();
    if x > SIDE_FACING_DEADZONE {
        false
    } else if x < -SIDE_FACING_DEADZONE {
        true
    } else {
        was_west
    }
}

/// 단축키 칸 수 — 숫자키 1~9 (R3).
pub(crate) const HOTBAR_SLOTS: usize = 9;

/// 플레이어가 클릭으로 내린 주문. 매 tick 이것을 보고 Intent 를 낸다.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Order {
    /// 할 일 없음 (이동은 `MoveTo` 한 번으로 끝나므로 주문으로 남기지 않는다).
    Idle,
    /// 다가가서 친다. 대상이 죽거나 거절되면 끝.
    ///
    /// `skill` 은 단축키로 예약한 스킬이다 — 그 스킬이 한 번 맞으면 비우고 기본 공격으로 이어 간다.
    Attack {
        target: Entity,
        skill: Option<SkillId>,
    },
    /// 다가가서 줍는다.
    PickUp(Entity),
    /// 채집물 옆 걸을 수 있는 자리(`stand`)로 가서 그 칸을 캔다.
    Gather { at: TileCoord, stand: Vec2 },
    /// 다가가서 말을 건다 — 기능이 있는 NPC (R4).
    Talk(Entity),
}

/// 거래 창 조작 (R4) — UI 가 돌려주면 세션이 Intent 로 바꿔 낸다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TradeAction {
    Buy {
        shop: ShopId,
        goods: u16,
        count: u32,
    },
    Sell {
        shop: ShopId,
        bag: BagKind,
        slot: u16,
        count: u32,
    },
    /// 상점이 아닌 기능 (치료 등) — 기능 번호.
    Service(u16),
    /// 제작 (R4-2).
    Craft {
        craft: CraftId,
        recipe: u16,
        times: u32,
    },
    /// 텔레포트 (R4-2).
    Teleport {
        teleport: TeleportId,
        dest: u16,
    },
    /// 창고에 맡기기 / 찾기 (R4-2).
    Deposit {
        bag: BagKind,
        slot: u16,
        count: u32,
    },
    Withdraw {
        slot: u16,
        count: u32,
    },
    /// 퀘스트 받기·보고 (R5).
    AcceptQuest(QuestId),
    TurnInQuest(QuestId),
    /// 장비 강화 (`nexus_sim::gear`).
    Enhance(nexus_sim::GearRef),
    Close,
}

/// NPC 창의 쪽 (R4b) — 처음은 기능 메뉴, 고르면 그 목록으로 넘어간다. 대사 분기(R9)가 생기면
/// 메뉴 앞에 끼운다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum NpcPage {
    #[default]
    Menu,
    Quests,
    Buy(ShopId),
    Sell(ShopId),
    Craft(CraftId),
    Teleport(TeleportId),
    Deposit,
    Withdraw,
    /// 장비 강화.
    Enhance,
}

impl NpcPage {
    fn title(self) -> &'static str {
        match self {
            Self::Menu => "무엇을 도와줄까?",
            Self::Quests => "퀘스트",
            Self::Buy(_) => "사기",
            Self::Sell(_) => "팔기",
            Self::Craft(_) => "제작",
            Self::Teleport(_) => "이동",
            Self::Deposit => "창고에 맡기기",
            Self::Withdraw => "창고에서 찾기",
            Self::Enhance => "장비 강화",
        }
    }
}

/// NPC 창 목록 한 줄 (R4b) — 화면의 목록 위젯이 그리고, 누르면 [`PlaySession::npc_pick`] 으로 온다.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NpcRow {
    /// 왼쪽 글 — "빨간 포션", "사기" …
    pub(crate) text: String,
    /// 오른쪽 글 — 값·상태 ("20 골드", "보고하기").
    pub(crate) right: String,
    /// 누를 수 있나 (돈이 모자라면·받을 수 없으면 흐리게).
    pub(crate) enabled: bool,
    act: NpcAct,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum NpcAct {
    Page(NpcPage),
    Trade(TradeAction),
    None,
}

/// NPC 창이 그리는 것 (R4b) — 대화창(이름·인사말)과 지금 쪽의 목록.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NpcScreen {
    pub(crate) name: String,
    /// 인사말 — 지금은 `display.ron` 의 프로필 글. 대사(R9)가 생기면 그 대사.
    pub(crate) profile: String,
    /// 지금 쪽의 제목.
    pub(crate) page: String,
    pub(crate) rows: Vec<NpcRow>,
}

/// 거래 창이 그리는 것 (R4).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TradeView {
    pub(crate) npc_name: String,
    /// 지갑 — 기본 재화 금액과 그 이름.
    pub(crate) purse: String,
    pub(crate) shops: Vec<ShopView>,
    /// 상점이 아닌 기능 `(기능 번호, 단추 글)`.
    pub(crate) services: Vec<(u16, String)>,
    /// NPC 프로필 글 (R4-2). 없으면 빈 문자열.
    pub(crate) profile: String,
    pub(crate) crafts: Vec<CraftView>,
    pub(crate) teleports: Vec<TeleportView>,
    /// 창고 기능이 있으면.
    pub(crate) storage: Option<StorageView>,
    /// 이 NPC 의 퀘스트 (R5).
    pub(crate) quests: Vec<QuestOffer>,
    /// 강화 기능이 있으면 — 강화할 수 있는 장비 줄.
    pub(crate) enhance: Option<Vec<EnhanceRow>>,
}

/// 강화 쪽의 장비 한 줄.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct EnhanceRow {
    pub(crate) at: nexus_sim::GearRef,
    /// `+2 숏소드 [불꽃] (장착)`.
    pub(crate) name: String,
    /// `→ +3 · 70% · 강화석 1 · 50골드` / `최대`.
    pub(crate) next: String,
    pub(crate) ok: bool,
}

/// NPC 창의 퀘스트 한 줄 (R5).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct QuestOffer {
    pub(crate) quest: QuestId,
    pub(crate) title: String,
    pub(crate) description: String,
    pub(crate) state: QuestState,
    /// 지금 받을 수 있나 (조건·반복).
    pub(crate) can_accept: bool,
}

/// 퀘스트 목록 한 줄 (R5) — 플레이 패널.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct QuestLine {
    pub(crate) quest: QuestId,
    pub(crate) title: String,
    pub(crate) state: QuestState,
    /// 지금 단계의 목표 글 `(글, 채웠나)`.
    pub(crate) goals: Vec<(String, bool)>,
}

/// 제작 표 하나 (R4-2).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CraftView {
    pub(crate) craft: CraftId,
    /// `(레시피 번호, 결과 글, 재료 글, 만들 수 있나)`.
    pub(crate) recipes: Vec<(u16, String, String, bool)>,
}

/// 텔레포트 표 하나 (R4-2).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TeleportView {
    pub(crate) teleport: TeleportId,
    /// `(목적지 번호, 이름, 비용 글)`.
    pub(crate) destinations: Vec<(u16, String, String)>,
}

/// 창고 (R4-2).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct StorageView {
    /// 맡길 수 있는 가방 칸 `(가방, 칸, 이름, 개수)`.
    pub(crate) carried: Vec<(BagKind, u16, String, u32)>,
    /// 창고 칸 `(칸, 이름, 개수)`.
    pub(crate) stored: Vec<(u16, String, u32)>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ShopView {
    pub(crate) shop: ShopId,
    /// `(물건 번호, 이름, 값 글, 살 수 있나)`.
    pub(crate) goods: Vec<(u16, String, String, bool)>,
    /// 팔 수 있는 가방 칸 `(가방, 칸, 이름, 개수, 한 개 값 글)`.
    pub(crate) sellable: Vec<(BagKind, u16, String, u32, String)>,
}

/// 시뮬레이션 유닛의 이름과 색 — 씬 마커에서 가져온다.
#[derive(Clone, Debug)]
struct Label {
    name: String,
    /// 이 유닛의 **액터 타입** — 스프라이트 시트를 고르는 기준이다.
    actor: ActorId,
    /// 액터 타입이 명시한 색 (없으면 `NO_TINT`).
    tint: [f32; 4],
    /// 무채색 시트에 쓸 마커 종류 색.
    fallback: [f32; 4],
}

/// 인벤토리 패널에서 누른 것.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InventoryAction {
    Use(u16),
    Equip(u16),
    Unequip(EquipPos),
}

/// 플레이를 시작할 때 주는 설정.
#[derive(Debug, Default)]
pub(crate) struct PlayOptions {
    /// 여기(씬 마커)에서 시작한다 — 없으면 첫 플레이어 스폰 (P3-1).
    pub(crate) spawn: Option<Entity>,
    /// 이어서 할 저장 데이터 (P3). 없으면 새로 시작한다.
    pub(crate) save: Option<SaveData>,
    /// 새 게임에서 고른 직업 (R2). 이어 하기면 저장한 직업이 이긴다. 둘 다 없으면 기본 직업.
    pub(crate) class: Option<ClassId>,
    /// 새 게임에서 고른 종족·진영 번호. 이어 하기면 저장한 것이 이긴다.
    /// 종족이 데이터에 없으면 종족 없이, 진영이 없으면 플레이어 액터의 진영으로 시작한다.
    pub(crate) race: Option<u32>,
    pub(crate) faction: Option<u32>,
    /// 포털이 가리키는 레벨들의 사정 (R6) — 지금 레벨과 입장 조건.
    pub(crate) links: LevelLinks,
    /// 플레이어 외형 (C3) — 저장할 외형과, 카탈로그로 푼 그릴 외형(카탈로그가 없으면 `None`).
    pub(crate) look: Option<(
        crate::appearance::Appearance,
        Option<crate::appearance::ResolvedLook>,
    )>,
}

/// 포털을 sim 에 놓을 때 앱이 알려 주는 레벨 사정 (R6). 레벨 파일은 에디터가 읽으므로 여기로 건넨다.
#[derive(Debug, Default)]
pub(crate) struct LevelLinks {
    /// 지금 레벨 번호 — 포털이 이 레벨을 가리키면 같은 존 안으로 옮긴다(레벨을 다시 열지 않는다).
    pub(crate) here: String,
    /// 레벨별 입장 조건 (레벨 파일의 `requires`). 없으면 누구나.
    pub(crate) requires: HashMap<String, Condition>,
    /// 지금 레벨의 던전 클리어 (R6-2). 없으면 클리어가 없는 존.
    pub(crate) clear: Option<nexus_sim::ClearDef>,
    /// 지금 존 파일 이름 — 저장 파일의 지형 차분 키 (`SaveData::terrain`).
    pub(crate) zone: String,
}

/// 포털 `travel` 번호의 시작 — NPC 텔레포트 번호(`GameData::travel_level`)와 겹치지 않게 띄운다.
const PORTAL_TRAVEL_BASE: u32 = 100_000;

/// NPC 창 한 쪽의 목록 (R4b). 메뉴에는 이 NPC 가 가진 기능만 나온다 — 기능이 곧 역할이다(R4).
fn npc_rows(view: &TradeView, page: NpcPage) -> Vec<NpcRow> {
    let row = |text: String, right: String, enabled: bool, act: NpcAct| NpcRow {
        text,
        right,
        enabled,
        act,
    };
    let go =
        |text: &str, page: NpcPage| row(text.to_owned(), String::new(), true, NpcAct::Page(page));
    let many = |base: &str, n: usize, i: usize| {
        if n > 1 {
            format!("{base} {}", i + 1)
        } else {
            base.to_owned()
        }
    };
    match page {
        NpcPage::Menu => {
            let mut out = Vec::new();
            if !view.quests.is_empty() {
                let ready = view
                    .quests
                    .iter()
                    .filter(|q| q.state == QuestState::Ready)
                    .count();
                let mut r = go("퀘스트", NpcPage::Quests);
                if ready > 0 {
                    r.right = format!("보고 {ready}");
                }
                out.push(r);
            }
            for (i, s) in view.shops.iter().enumerate() {
                out.push(go(&many("사기", view.shops.len(), i), NpcPage::Buy(s.shop)));
                out.push(go(
                    &many("팔기", view.shops.len(), i),
                    NpcPage::Sell(s.shop),
                ));
            }
            for (i, c) in view.crafts.iter().enumerate() {
                out.push(go(
                    &many("제작", view.crafts.len(), i),
                    NpcPage::Craft(c.craft),
                ));
            }
            for (i, t) in view.teleports.iter().enumerate() {
                out.push(go(
                    &many("이동", view.teleports.len(), i),
                    NpcPage::Teleport(t.teleport),
                ));
            }
            if view.storage.is_some() {
                out.push(go("창고에 맡기기", NpcPage::Deposit));
                out.push(go("창고에서 찾기", NpcPage::Withdraw));
            }
            if view.enhance.is_some() {
                out.push(go("장비 강화", NpcPage::Enhance));
            }
            for (i, label) in &view.services {
                out.push(row(
                    label.clone(),
                    String::new(),
                    true,
                    NpcAct::Trade(TradeAction::Service(*i)),
                ));
            }
            out
        }
        NpcPage::Quests => view
            .quests
            .iter()
            .map(|q| {
                let (right, act) = match q.state {
                    QuestState::Ready => ("보고하기", Some(TradeAction::TurnInQuest(q.quest))),
                    QuestState::Active => ("진행 중", None),
                    _ if q.can_accept => ("받기", Some(TradeAction::AcceptQuest(q.quest))),
                    QuestState::Completed => ("완료", None),
                    _ => ("아직 받을 수 없음", None),
                };
                row(
                    q.title.clone(),
                    right.to_owned(),
                    act.is_some(),
                    act.map_or(NpcAct::None, NpcAct::Trade),
                )
            })
            .collect(),
        NpcPage::Buy(shop) => view
            .shops
            .iter()
            .filter(|s| s.shop == shop)
            .flat_map(|s| {
                s.goods.iter().map(move |(g, name, price, ok)| {
                    row(
                        name.clone(),
                        price.clone(),
                        *ok,
                        NpcAct::Trade(TradeAction::Buy {
                            shop,
                            goods: *g,
                            count: 1,
                        }),
                    )
                })
            })
            .collect(),
        NpcPage::Sell(shop) => view
            .shops
            .iter()
            .filter(|s| s.shop == shop)
            .flat_map(|s| {
                s.sellable
                    .iter()
                    .map(move |(bag, slot, name, count, price)| {
                        row(
                            format!("{name} ×{count}"),
                            format!("개당 {price}"),
                            true,
                            NpcAct::Trade(TradeAction::Sell {
                                shop,
                                bag: *bag,
                                slot: *slot,
                                count: 1,
                            }),
                        )
                    })
            })
            .collect(),
        NpcPage::Craft(craft) => view
            .crafts
            .iter()
            .filter(|c| c.craft == craft)
            .flat_map(|c| {
                c.recipes.iter().map(move |(r, output, needs, ok)| {
                    row(
                        output.clone(),
                        needs.clone(),
                        *ok,
                        NpcAct::Trade(TradeAction::Craft {
                            craft,
                            recipe: *r,
                            times: 1,
                        }),
                    )
                })
            })
            .collect(),
        NpcPage::Teleport(teleport) => view
            .teleports
            .iter()
            .filter(|t| t.teleport == teleport)
            .flat_map(|t| {
                t.destinations.iter().map(move |(d, name, price)| {
                    row(
                        name.clone(),
                        price.clone(),
                        true,
                        NpcAct::Trade(TradeAction::Teleport { teleport, dest: *d }),
                    )
                })
            })
            .collect(),
        NpcPage::Deposit => view
            .storage
            .iter()
            .flat_map(|s| s.carried.iter())
            .map(|(bag, slot, name, count)| {
                row(
                    format!("{name} ×{count}"),
                    String::from("맡기기"),
                    true,
                    NpcAct::Trade(TradeAction::Deposit {
                        bag: *bag,
                        slot: *slot,
                        count: *count,
                    }),
                )
            })
            .collect(),
        NpcPage::Withdraw => view
            .storage
            .iter()
            .flat_map(|s| s.stored.iter())
            .map(|(slot, name, count)| {
                row(
                    format!("{name} ×{count}"),
                    String::from("찾기"),
                    true,
                    NpcAct::Trade(TradeAction::Withdraw {
                        slot: *slot,
                        count: *count,
                    }),
                )
            })
            .collect(),
        NpcPage::Enhance => view
            .enhance
            .iter()
            .flatten()
            .map(|r| {
                row(
                    r.name.clone(),
                    r.next.clone(),
                    r.ok,
                    NpcAct::Trade(TradeAction::Enhance(r.at)),
                )
            })
            .collect(),
    }
}

/// 조건 안에 `Cleared` 가 있는가 — 막힌 포털이 던전의 나가는 문인지 알아볼 때 (R6-2).
fn mentions_cleared(c: &Condition) -> bool {
    match c {
        Condition::Cleared => true,
        Condition::All(list) | Condition::Any(list) => list.iter().any(mentions_cleared),
        Condition::Not(c) => mentions_cleared(c),
        _ => false,
    }
}

/// 스킬 창 한 줄 (R3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SkillLine {
    pub(crate) skill: SkillId,
    pub(crate) name: String,
    /// 지금 MP — 공식이면 캐릭터 레벨·스탯으로 계산한 값.
    pub(crate) mp_cost: u32,
    /// 놓인 단축키 칸 (0부터). 없으면 `None`.
    pub(crate) slot: Option<usize>,
}

/// 특성 한 줄 — 플레이 패널.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TraitLine {
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) level: u32,
    pub(crate) max_level: u32,
    pub(crate) exp: u32,
    pub(crate) needed: u32,
    /// 레벨 하나가 더하는 파생값.
    pub(crate) per_level: nexus_sim::TraitBonus,
    /// 특성창 칸 그림 (`display.ron` 의 traits).
    pub(crate) icon: Option<crate::game_data::IconFile>,
}

/// 통과 속성의 화면 이름.
pub(crate) fn collision_name(c: nexus_sim::Collision) -> &'static str {
    match c {
        nexus_sim::Collision::Solid => "블록",
        nexus_sim::Collision::Platform => "발판",
        nexus_sim::Collision::Background => "배경",
    }
}

/// 진행 중인 플레이 한 판.
#[derive(Debug)]
pub(crate) struct PlaySession {
    /// 플레이어 외형 (C3) — 저장할 것과 그릴 것. 없으면 액터의 기본 그림.
    look: Option<(
        crate::appearance::Appearance,
        Option<crate::appearance::ResolvedLook>,
    )>,
    auth: LocalAuthority,
    player: Entity,
    labels: HashMap<Entity, Label>,
    /// 유닛마다 따로 — 걷는 유닛과 서 있는 유닛의 위상이 달라야 한다.
    animators: HashMap<Entity, SpriteAnimator>,
    /// 3D 모델 유닛의 동작 상태 (`models.rs`) — 스프라이트 재생기와 따로 돈다.
    model_anims: HashMap<Entity, crate::models::ModelAnim>,
    /// 마지막 tick 의 동작 신호 — [`advance_models`](Self::advance_models) 가 쓴다.
    last_cues: HashMap<Entity, AnimCue>,
    /// 맞은 유닛의 붉은 깜빡임 — 남은 tick.
    hit_flash: HashMap<Entity, u8>,
    /// 고른 대상 — 클릭으로 치거나 말을 건 유닛 (HUD 대상 창). 사라지면 `target_values` 가 무시한다.
    target: Option<Entity>,
    /// 떠 있는 이벤트 이펙트 (FX) — 화면만의 것, 시뮬레이션은 모른다 (`fx.rs`).
    effects: crate::fx::Effects,
    /// 플레이 시점 — 그리기와 클릭 판정을 바꾼다. 횡스크롤만은 규칙(중력)도 켠다 ([`Self::set_view`]).
    view: ViewMode,
    /// 횡스크롤 — 지난번에 넘긴 사다리 키 방향 ([`Self::side_input`]).
    side_climb: i8,
    /// 월드 시계를 켤 때의 시각 — 새 게임은 규칙의 시작 시각, 이어 하기는 저장한 시각. 시계가 없는 레벨(집 안)은
    /// 이 시각에 멈춰 있다가 저장에 그대로 실린다.
    start_hour: f32,
    /// 이 레벨에서 낮·밤이 흐르는가 (`set_day_night`).
    day_night: bool,
    /// 벨트스크롤에서 왼쪽을 보고 있는 유닛 — 마지막 가로 방향을 기억한다 ([`side_facing_west`]).
    facing_west: HashMap<Entity, bool>,
    order: Order,
    /// 단축키 스킬 — 조작하는 액터 타입의 `skills`. 1번 키가 맨 앞.
    /// 단축키 칸 — [`HOTBAR_SLOTS`] 칸, 빈 칸은 `None` (R3). **플레이어가 직접 배치한다** — 새로 배운
    /// 스킬은 저절로 들어가지 않는다. 처음에는 시작 스킬을 차례로 넣어 둔다.
    hotbar: Vec<Option<SkillId>>,
    /// 플레이어가 기본 부활할 시각 (시뮬레이션 시계). 쓰러져 있는 동안만 있다.
    revive_at: Option<Duration>,
    /// 거래 창을 연 NPC (R4) — 말을 걸면 열리고, 멀어지거나 닫으면 닫힌다.
    trading: Option<Entity>,
    /// NPC 창의 지금 쪽 (R4b). 말을 걸 때마다 메뉴부터.
    npc_page: NpcPage,
    /// 플레이어 종족·진영 번호 — 저장 파일에 그대로 남긴다.
    race: Option<u32>,
    faction: Option<u32>,
    /// 인벤토리 칸 창 — 보고 있는 가방과 위에서 몇 줄 내렸나.
    bag_tab: BagKind,
    bag_scroll: u32,
    /// 땅을 겨누는 스킬을 겨누는 중 (K2) — 마커를 그리고, 다음 클릭이 발동이다.
    aiming: Option<SkillId>,
    /// 포인터가 가리키는 땅 (뷰포트 위일 때) — 조준 마커가 따라간다.
    cursor: Option<Vec2>,
    /// 스킬창·특성창 — 고른 칸과 스크롤 줄.
    skill_pick: Option<usize>,
    trait_pick: Option<usize>,
    hotbar_pick: Option<usize>,
    skill_scroll: u32,
    trait_scroll: u32,
    /// 제작 창에서 고른 레시피 (지금 제작 표 안의 번호).
    craft_pick: usize,
    /// 손 제작 창이 열려 있으면 그 표 — NPC 없이 B 키(HUD 「제작」)로 연다.
    hand_craft: Option<CraftId>,
    /// 인챈트 주문서를 골랐다 — 다음에 누르는 장비(장비 가방 칸·장비 칸)에 바른다. 소모품 가방 칸 번호.
    pending_enchant: Option<u16>,
    /// 다른 레벨로 가는 텔레포트 요청 `(레벨, 도착 위치)` (R4-2) — 에디터가 꺼내 레벨을 연다.
    travel: Option<(String, Vec2)>,
    /// 포털이 가는 레벨 — `PORTAL_TRAVEL_BASE + 색인` 이 `travel` 번호다 (R6).
    portal_levels: Vec<String>,
    /// 조작하는 액터의 스크립트가 `on_dead` 를 정의했다 — 부활은 스크립트가 맡고 기본 부활은 하지 않는다.
    scripted_revive: bool,
    /// 주문을 위해 마지막으로 경로를 잡은 지점.
    chase_goal: Option<Vec2>,
    log: VecDeque<String>,
    /// 상태 바에 띄울 경고 (스크립트 오류) — 편집기가 꺼내 간다.
    alerts: Vec<String>,
    /// 이번에 낼 소리 파일 (T8) — 앱이 tick 뒤에 꺼내 간다.
    sounds: Vec<String>,
    /// 시작 전 에디터 카메라 — 정지하면 되돌린다.
    editor_camera: Camera2d,
    /// 이번 판의 게임 데이터 (규칙 수치 + 이름·색). 시작할 때 파일에서 읽는다.
    /// 포기를 한 번 누른 퀘스트 (T2) — 실수로 진행을 잃지 않게 두 번 누른다.
    abandon_armed: Option<QuestId>,
    data: GameData,
    /// 블록을 놓을 통과 속성 (R 키로 바꾼다).
    collision: nexus_sim::Collision,
    /// 저장 파일의 존별 지형 차분 — 다른 존의 것은 그대로 들고 있다가 다시 저장한다.
    terrain: std::collections::BTreeMap<String, crate::save_file::TerrainDiff>,
    /// 생성 중인 월드 (`worldgen` 레벨) — 플레이어 둘레에 시야 밖에서 슬롯을 붙인다. 그림 층도 여기에.
    generated: Option<crate::worldgen::GenWorld>,
    /// 저장 파일의 생성 월드 — 다른 레벨에서 저장해도 잃지 않게 들고 있다.
    saved_world: Option<crate::worldgen::WorldSave>,
    /// 플레이용 맵이 씬 맵에서 밀린 칸 수 — 0 이면 그림 층과 같은 좌표라 시뮬레이션 맵을 그대로 그린다.
    tile_shift: (i32, i32),
    /// 레벨의 게임 모드 이름 (자유·보스레이드·생존).
    mode: &'static str,
}

impl PlaySession {
    /// 씬에서 시뮬레이션을 만든다. **첫 플레이어 스폰**에 플레이어가 서고, 나머지 플레이어
    /// 스폰은 스폰 지점일 뿐이라 유닛을 만들지 않는다.
    ///
    /// # Errors
    /// 플레이어 스폰이 없거나, 액터 스크립트에 문법 오류가 있으면 플레이할 수 없다.
    pub(crate) fn start(
        scene: &Scene,
        editor_camera: Camera2d,
        data: GameData,
        options: PlayOptions,
    ) -> Result<Self, String> {
        // 플레이용 맵은 **존 전체**를 덮는다 — 에디터 씬의 맵이 존보다 작아도(칠한 곳 주변만) 존 안은
        // 어디든 걸을 수 있게. 늘어난 칸은 기본 타일이고, 청크라 칠하지 않은 곳은 메모리를 쓰지 않는다 (R6-3).
        // 씬·존 파일은 건드리지 않는다: 화면은 씬의 맵으로 그리고, 시뮬레이션과는 월드 미터로만 이어진다.
        let mut tiles = scene.tiles.clone();
        let tile_shift = tiles
            .grow_to_cover(
                scene.zone.min,
                scene.zone.max,
                nexus_sim::Tile::default(),
                crate::zone_file::MAX_TILEMAP_SIDE,
            )
            .unwrap_or((0, 0));
        let mut world = SimWorld::new(tiles);
        data.install(&mut world);

        // 액터 스크립트 (P2) — 플레이 시작마다 새로 컴파일한다. 문법 오류면 플레이를 막는다
        // (고친 것이 적용되지 않은 채 모르고 지나가지 않게 — 데이터 파일과 같은 규칙).
        let mut scripts = RhaiHost::new(data.seed());
        let mut compiled = HashMap::new();
        for (path, source) in data.script_sources() {
            let id = scripts.add_script(path, source)?;
            compiled.insert(path.to_owned(), id);
        }
        // 효과가 부르는 함수 (T5) — 없는 함수도 문법 오류처럼 플레이를 막는다.
        for (call, path, function) in data.script_calls() {
            let id = compiled
                .get(path)
                .copied()
                .ok_or_else(|| format!("{path}: 스크립트가 읽히지 않음"))?;
            scripts.add_call(call, id, function)?;
        }

        // 플레이어 직업 (R2) — 저장한 직업 → 새 게임에서 고른 직업 → 기본 직업. 데이터에서 사라진
        // 직업은 건너뛴다 (데이터를 고쳤다고 이어 하기가 막히면 곤란하다 — 아이템과 같은 규칙).
        let player_class = [options.save.as_ref().and_then(|s| s.class), options.class]
            .into_iter()
            .flatten()
            .find(|c| data.has_class(*c))
            .or_else(|| data.default_class());
        // 종족·진영 — 저장한 것 → 새 게임에서 고른 것. 데이터에서 사라진 종족은 버린다(직업과 같은 규칙).
        let player_race = [options.save.as_ref().and_then(|s| s.race), options.race]
            .into_iter()
            .flatten()
            .find(|r| data.race(nexus_sim::RaceId(*r)).is_some());
        let player_faction = [
            options.save.as_ref().and_then(|s| s.faction),
            options.faction,
        ]
        .into_iter()
        .flatten()
        .next();

        let mut labels = HashMap::new();
        let mut player = None;
        // 조작할 스폰 — 고른 마커가 있으면 그것, 없으면 첫 플레이어 스폰 (P3-1).
        let chosen = options.spawn.filter(|e| {
            scene
                .items
                .iter()
                .any(|i| i.entity == *e && i.kind == ItemKind::PlayerSpawn)
        });
        // 포털 (R6) — 액터를 세우지 않고 구역만 놓는다. 다른 레벨이면 번호를 매겨 두고,
        // `Traveled` 가 오면 그 번호로 레벨을 찾는다.
        let mut portal_levels: Vec<String> = Vec::new();
        for item in scene.items.iter().filter(|i| i.kind == ItemKind::Portal) {
            let link = &item.portal;
            let level = link.level.trim();
            let travel = if level.is_empty() || level == options.links.here {
                0
            } else {
                let i = portal_levels
                    .iter()
                    .position(|l| l == level)
                    .unwrap_or_else(|| {
                        portal_levels.push(level.to_owned());
                        portal_levels.len() - 1
                    });
                PORTAL_TRAVEL_BASE + u32::try_from(i).unwrap_or(0)
            };
            world.add_portal(PortalDef {
                center: item.pos,
                radius: item.size * 0.5,
                travel,
                pos: link.to,
                // 도착 레벨의 입장 조건 + 이 포털만의 조건(나가는 문의 `Cleared` 등, R6-2) — 둘 다 맞아야 한다.
                requires: match (
                    options.links.requires.get(level).cloned(),
                    link.requires.as_ref().map(Condition::from),
                ) {
                    (Some(a), Some(b)) => Condition::All(vec![a, b]),
                    (Some(c), None) | (None, Some(c)) => c,
                    (None, None) => Condition::Always,
                },
            });
        }
        // 던전 클리어 (R6-2) — 존(인스턴스)의 목표. 레벨을 열 때마다 처음부터다.
        if let Some(clear) = options.links.clear.clone() {
            world.set_clear(clear);
        }
        for item in scene.items.iter().filter(|i| i.kind.spawns_actor()) {
            let is_player =
                item.kind == ItemKind::PlayerSpawn && chosen.is_none_or(|e| e == item.entity);
            if is_player && player.is_some() {
                continue;
            }
            if item.kind == ItemKind::PlayerSpawn && !is_player {
                continue; // 나머지 플레이어 스폰은 지점일 뿐이다
            }
            // 마커가 가리키는 액터 타입에서 수치·그림이 나오고, 마커별 덮어쓰기가 그 위에 얹힌다 (P1, P1-4).
            let actor = data.resolve_actor(item.actor, item.kind);
            // 스폰 영역 — 무리는 반경 안에 흩어 세운다. 걸을 수 없는 칸에 떨어진 마리는 마커 자리로.
            // 마리마다 자기 자리가 리스폰 지점이 된다 (P15).
            let points = if is_player {
                vec![item.pos]
            } else {
                item.spawn.points(item.pos)
            };
            for pos in points {
                let tiles = world.tiles();
                let pos = if tiles
                    .get(tiles.world_to_tile(pos))
                    .is_some_and(|t| t.walkable)
                {
                    pos
                } else {
                    item.pos
                };
                let mut def = item.overrides.apply(data.unit_def(actor));
                if is_player {
                    def.class = player_class;
                    if let Some(skill) = player_class.and_then(|c| data.class_basic_attack(c)) {
                        def.basic_attack = Some(skill);
                    }
                    def.race = player_race.map(nexus_sim::RaceId);
                    if let Some(f) = player_faction {
                        def.faction = nexus_sim::FactionId(f);
                    }
                }
                let unit = world.spawn_unit(pos, item.orientation, def);
                let name = if is_player {
                    String::from("플레이어")
                } else {
                    item.name.clone()
                };
                labels.insert(
                    unit,
                    Label {
                        name,
                        actor,
                        // 두 색을 따로 들고 간다 — 어느 쪽을 쓸지는 시트가 무채색인지로 정해진다.
                        tint: data.actor_look(actor).map_or(NO_TINT, ActorLook::tint),
                        fallback: item.kind.color(),
                    },
                );
                if let Some(id) = data.actor_script(actor).and_then(|p| compiled.get(p)) {
                    scripts.attach(unit, *id);
                }
                if is_player {
                    // 이어 하기면 저장한 소지품이 들어오므로 시작 소지품은 주지 않는다.
                    match options.save.as_ref() {
                        Some(save) => {
                            restore(&mut world, unit, save);
                            // 재화가 생기기 전의 저장 — 시작 재화로 이어 한다 (R4).
                            if save.wallet.is_none() {
                                data.give_starting_currency(&mut world, unit);
                            }
                        }
                        None => data.give_starting_kit(&mut world, unit),
                    }
                    player = Some(unit);
                }
            }
        }
        let player = player.ok_or("플레이어 스폰이 없어 플레이할 수 없습니다")?;
        // 시작 스킬 — 직업이 정했으면 그것, 아니면 액터 타입의 것 (R3).
        let starting: Vec<SkillId> = player_class
            .and_then(|c| data.class_skills(c))
            .map(<[SkillId]>::to_vec)
            .or_else(|| {
                labels
                    .get(&player)
                    .map(|l: &Label| data.actor_skills(l.actor).to_vec())
            })
            .unwrap_or_default();
        // 가진 스킬 — 이어 하기면 저장한 것, 아니면(새 게임·스킬이 생기기 전의 저장) 시작 스킬.
        let saved_skills = options.save.as_ref().and_then(|s| s.skills.as_ref());
        for &skill in saved_skills.unwrap_or(&starting) {
            world.set_known(player, skill, true);
        }
        // 단축키 — 저장한 배치가 있으면 그것, 아니면 시작 스킬을 차례로.
        let mut hotbar = match options.save.as_ref().and_then(|s| s.hotbar.as_ref()) {
            Some(saved) => saved.clone(),
            None => starting.iter().map(|s| Some(*s)).collect(),
        };
        hotbar.resize(HOTBAR_SLOTS, None);
        let scripted_revive = labels
            .get(&player)
            .is_some_and(|l: &Label| data.scripted_revive(l.actor));

        // 이 존에서 부수고 놓았던 칸 — 저장한 맵의 월드 자리로 되돌린다(존 파일의 맵 크기가 바뀌어도).
        let terrain = options
            .save
            .as_ref()
            .map(|s| s.terrain.clone())
            .unwrap_or_default();
        if let Some(diff) = terrain.get(&options.links.zone) {
            for &(c, tile) in &diff.cells {
                let at = world.tiles().world_to_tile(diff.world_center(c));
                world.restore_tile(at, tile);
            }
        }
        // 스폰 규칙은 플레이어를 세운 뒤에 — 첫 판정은 한 주기 뒤.
        data.install_spawn_rules(&mut world);

        // 새 게임은 규칙의 시작 시각, 이어 하기·레벨 이동은 저장한 시각부터 (시계는 레벨이 켤 때 — `set_day_night`).
        let data_start_hour = data.day_cycle().start_hour;
        let mut auth = LocalAuthority::new(world);
        auth.set_script_host(Box::new(scripts));

        // 그릴 외형에 종족을 붙인다 — 입은 장비의 종족 전용 파츠를 고르는 데 쓴다.
        let mut look = options.look;
        if let Some((_, Some(resolved))) = look.as_mut() {
            resolved.race = player_race;
        }
        let mut session = Self {
            look,
            auth,
            player,
            labels,
            animators: HashMap::new(),
            model_anims: HashMap::new(),
            last_cues: HashMap::new(),
            hit_flash: HashMap::new(),
            effects: crate::fx::Effects::default(),
            target: None,
            view: ViewMode::default(),
            facing_west: HashMap::new(),
            side_climb: 0,
            start_hour: options
                .save
                .as_ref()
                .and_then(|s| s.time_of_day)
                .unwrap_or(data_start_hour),
            day_night: false,
            order: Order::Idle,
            hotbar,
            abandon_armed: None,
            revive_at: None,
            trading: None,
            npc_page: NpcPage::Menu,
            race: player_race,
            faction: player_faction,
            bag_tab: BagKind::Consumable,
            bag_scroll: 0,
            aiming: None,
            cursor: None,
            skill_pick: None,
            trait_pick: None,
            hotbar_pick: None,
            skill_scroll: 0,
            trait_scroll: 0,
            craft_pick: 0,
            hand_craft: None,
            pending_enchant: None,
            travel: None,
            portal_levels,
            scripted_revive,
            chase_goal: None,
            log: VecDeque::new(),
            alerts: Vec::new(),
            sounds: Vec::new(),
            editor_camera,
            data,
            collision: nexus_sim::Collision::Solid,
            saved_world: options.save.as_ref().and_then(|s| s.world.clone()),
            terrain,
            generated: None,
            tile_shift,
            mode: "자유",
        };
        session.note(String::from(
            "플레이 시작 — 클릭: 이동 · 적 클릭: 공격 · 아이템 클릭: 줍기 · 숫자키: 스킬 · Q 부수기 · E 놓기 · R 통과 속성",
        ));
        Ok(session)
    }

    /// 레벨의 바이옴·게임 모드를 건다 (설정 작업 — `set_view` 와 같은 때).
    pub(crate) fn set_level_rules(
        &mut self,
        biome: Option<nexus_sim::BiomeId>,
        mode: &crate::sandbox_file::ModeFile,
    ) {
        let w = self.auth.world_mut();
        w.set_biome(biome);
        w.set_survival(mode.survival());
        self.mode = mode.label();
        if let Some(d) = mode.survival() {
            self.note(format!(
                "생존 모드 — {}초 동안 쓰러지지 않고 버티세요",
                d.duration_ms / 1000
            ));
        }
    }

    /// 화면에 그릴 시뮬레이션 맵 — 그림 층(씬 맵 좌표)과 좌표가 같을 때만. 아니면 `None`(씬 맵을 그린다).
    pub(crate) fn render_tiles(&self) -> Option<&nexus_sim::TileMap> {
        (self.tile_shift == (0, 0)).then(|| self.world().tiles())
    }

    /// 게임 모드 이름.
    pub(crate) fn mode_label(&self) -> &'static str {
        self.mode
    }

    // ── 샌드박스 — 부수기·놓기·조합 ────────────────────────────────────────

    /// 놓을 통과 속성.
    pub(crate) fn collision(&self) -> nexus_sim::Collision {
        self.collision
    }

    pub(crate) fn set_collision(&mut self, c: nexus_sim::Collision) {
        self.collision = c;
    }

    /// 날씨를 바로 바꾼다 — 에디터 스크립트 `weather` (확인용 설정 작업).
    pub(crate) fn set_weather(&mut self, w: Option<nexus_sim::WeatherId>) {
        self.auth.world_mut().set_weather(w);
    }

    /// 놓을 통과 속성을 다음으로 (블록·발판·배경).
    pub(crate) fn cycle_collision(&mut self) {
        use nexus_sim::Collision as C;
        self.collision = match self.collision {
            C::Solid => C::Platform,
            C::Platform => C::Background,
            C::Background => C::Solid,
        };
        let line = format!("놓을 통과 속성: {}", collision_name(self.collision));
        self.note(line);
    }

    /// 플레이어 가방에 아이템을 넣는다 — 에디터 스크립트 `give` (확인용 설정 작업).
    pub(crate) fn give(&mut self, item: u32, count: u32) {
        let player = self.player;
        if !self
            .auth
            .world_mut()
            .give_item(player, nexus_sim::ItemId(item), count)
        {
            self.note(format!(
                "아이템 {item} 을(를) 넣지 못했습니다 (없는 번호이거나 가방이 가득)"
            ));
        }
    }

    /// `at`(월드 m) 칸을 친다.
    pub(crate) fn dig_at(&mut self, at: Vec2) {
        let c = self.world().tiles().world_to_tile(at);
        self.auth.submit(Intent::Dig {
            unit: self.player,
            at: c,
        });
    }

    /// `at` 칸에 가방의 첫 블록 아이템을 지금 통과 속성으로 놓는다. 블록이 없으면 알린다.
    pub(crate) fn place_at(&mut self, at: Vec2) {
        let slot = self.world().unit(self.player).and_then(|u| {
            u.inventory()
                .bag(BagKind::Consumable)
                .iter()
                .find(|(_, s)| self.data.block_of_item(s.item).is_some())
                .and_then(|(i, _)| u16::try_from(i).ok())
        });
        let Some(slot) = slot else {
            self.note(String::from("놓을 블록이 가방에 없습니다"));
            return;
        };
        let c = self.world().tiles().world_to_tile(at);
        self.auth.submit(Intent::Place {
            unit: self.player,
            at: c,
            slot,
            collision: self.collision,
        });
    }

    /// 스킬 조합.
    pub(crate) fn fuse(&mut self, fusion: nexus_sim::FusionId) {
        self.auth.submit(Intent::FuseSkills {
            unit: self.player,
            fusion,
        });
    }

    /// 바이옴 이름 — 바이옴이 없는 레벨이면 빈 글.
    pub(crate) fn biome_text(&self) -> String {
        self.world()
            .biome()
            .map(|b| self.data.biome_name(b))
            .unwrap_or_default()
    }

    /// 날씨 이름 — 날씨가 없는 레벨이면 빈 글.
    pub(crate) fn weather_text(&self) -> String {
        self.world()
            .weather()
            .map(|w| self.data.weather_name(w))
            .unwrap_or_default()
    }

    /// 생존 모드 남은 시간 글 — 진행 중이 아니면 빈 글.
    pub(crate) fn survival_text(&self) -> String {
        if self.world().survival_failed() {
            return String::from("생존 실패");
        }
        self.world()
            .survival_left()
            .map(|d| format!("버티기 {:.0}초", d.as_secs_f32().ceil()))
            .unwrap_or_default()
    }

    /// 특성 줄 `(이름, 설명, 레벨, 최대, 경험치, 필요)` — 숨은 특성은 얻은 뒤에만.
    pub(crate) fn trait_lines(&self) -> Vec<TraitLine> {
        let world = self.world();
        let Some(me) = world.unit(self.player) else {
            return Vec::new();
        };
        world
            .trait_defs()
            .filter_map(|(id, def)| {
                let state = me.trait_state(id);
                if def.hidden && state.is_none() {
                    return None;
                }
                let s = state.unwrap_or_default();
                let (name, description) = self.data.trait_look(id);
                Some(TraitLine {
                    name,
                    description,
                    level: s.level,
                    max_level: def.max_level,
                    exp: s.exp,
                    needed: world.trait_exp_needed(id, s.level),
                    per_level: def.per_level,
                    icon: self.data.trait_icon(id).cloned(),
                })
            })
            .collect()
    }

    /// 스킬 도감 — 데이터의 모든 스킬, 가졌는지와 함께 (번호 순).
    pub(crate) fn codex_lines(&self) -> Vec<(SkillId, String, bool)> {
        let me = self.world().unit(self.player);
        self.data
            .skill_ids()
            .map(|s| (s, self.data.skill_name(s), me.is_some_and(|u| u.knows(s))))
            .collect()
    }

    /// 스킬 조합 줄 `(조합, "재료 + 재료 → 결과", 지금 할 수 있나)`.
    pub(crate) fn fusion_lines(&self) -> Vec<(nexus_sim::FusionId, String, bool)> {
        let world = self.world();
        world
            .fusions()
            .map(|(id, def)| {
                let inputs: Vec<String> = def
                    .inputs
                    .iter()
                    .map(|s| self.data.skill_name(*s))
                    .collect();
                let text = format!(
                    "{} → {}",
                    inputs.join(" + "),
                    self.data.skill_name(def.output)
                );
                (id, text, world.can_fuse(self.player, id))
            })
            .collect()
    }

    /// 업적 `(이름, 설명, 달성했나)` — 번호 순.
    pub(crate) fn achievement_lines(&self) -> Vec<(String, String, bool)> {
        let me = self.world().unit(self.player);
        self.data
            .achievements()
            .iter()
            .map(|(id, name, desc)| {
                let flag = crate::trigger_file::achievement_flag(*id);
                (
                    name.clone(),
                    desc.clone(),
                    me.is_some_and(|u| u.flag(flag) >= 1),
                )
            })
            .collect()
    }

    /// 보스 도감 — `(보스 이름, 흔적치, 드러난 글)`. 흔적이 0 이면 "???" 하나.
    pub(crate) fn boss_codex(&self) -> Vec<(String, i32, Vec<String>)> {
        let me = self.world().unit(self.player);
        self.data
            .field_bosses()
            .iter()
            .map(|(actor, flag, stages)| {
                let trace = me.map_or(0, |u| u.flag(*flag));
                let open = stages.iter().filter(|t| trace >= **t).count();
                let texts = self.data.boss_texts(*actor);
                let name = if open == 0 {
                    String::from("???")
                } else {
                    self.data.actor_type_name(*actor)
                };
                (name, trace, texts.iter().take(open).cloned().collect())
            })
            .collect()
    }

    /// 플레이 시점을 정한다 — 레벨 파일의 `view`. 횡스크롤이면 중력도 켠다 (설정 작업).
    ///
    /// 아이소에서는 번호 없는 막힌 칸을 부술 수 없다 — 그 칸은 흙이 아니라 물·집·나무가 선 자리다
    /// (그림 층의 오브젝트가 막는다). 아이소에서 부술 수 있는 것은 블록 번호가 적힌 칸과 플레이어가 놓은 칸뿐.
    pub(crate) fn set_view(&mut self, view: ViewMode) {
        self.view = view;
        let physics = view.platformer().then(|| self.data.platformer());
        self.auth.world_mut().set_platformer(physics);
        let natural = if view.elevated() {
            None
        } else {
            self.data.natural_block()
        };
        self.auth.world_mut().set_natural_block(natural);
    }

    /// 이 레벨에서 낮·밤이 흐르게 한다 — 레벨 파일의 `day_night` (설정 작업). 끄면 시각은 멈춰 있고 저장에 그대로 실린다.
    pub(crate) fn set_day_night(&mut self, on: bool) {
        let hour = self.hour();
        self.day_night = on;
        let cycle = on.then(|| self.data.day_cycle().to_sim());
        self.auth.world_mut().set_day_cycle(cycle, hour);
    }

    /// 지금 월드 시각 (0~24) — 시계가 멈춘 레벨이면 들어올 때의 시각.
    pub(crate) fn hour(&self) -> f32 {
        self.world().time_of_day().unwrap_or(self.start_hour)
    }

    /// 시각을 옮긴다 — 에디터 스크립트 `time` (시험·확인용 설정 작업).
    pub(crate) fn set_hour(&mut self, hour: f32) {
        self.start_hour = hour.rem_euclid(24.0);
        self.auth.world_mut().set_time_of_day(self.start_hour);
    }

    /// HUD 의 `{clock}` — 낮·밤이 흐르는 레벨에서만 (`"21:30 밤"`), 아니면 빈 글.
    pub(crate) fn clock_text(&self) -> String {
        if self.day_night {
            crate::day_night::clock_text(self.hour(), self.world().is_night())
        } else {
            String::new()
        }
    }

    /// 조명을 받지 않는 배경(하늘)에 곱할 색 — 낮·밤 레벨이 아니거나 한낮이면 흰색.
    pub(crate) fn sky_tint(&self) -> [f32; 3] {
        let base = match self.world().day_cycle().filter(|_| self.day_night) {
            Some(cycle) => self.data.day_night().ambient(self.hour(), &cycle),
            None => [1.0; 3],
        };
        // 날씨가 하늘에 색을 더 곱한다 (비 — 잿빛, 안개 — 흐림).
        let w = self
            .world()
            .weather()
            .map_or([1.0; 3], |w| self.data.weather_tint(w));
        [base[0] * w[0], base[1] * w[1], base[2] * w[2]]
    }

    /// 낮·밤 조명 — 한낮이면 비어 있다. 밤에는 주변광이 어둡고 플레이어 주변만 밝다 (`day_night` 모듈 doc).
    pub(crate) fn day_night_commands(&self, alpha: f32) -> Vec<nexus_render::RenderCommand> {
        let Some(cycle) = self.world().day_cycle().filter(|_| self.day_night) else {
            return Vec::new();
        };
        let look = self.data.day_night();
        let center = self
            .world()
            .unit(self.player)
            .filter(|u| u.is_alive())
            .map(|u| look.light_center(u.render_pos(alpha), self.view.platformer()));
        look.commands(self.hour(), &cycle, center)
    }

    /// 횡스크롤 키보드 입력. 매 tick 지금 눌린 상태를 넘기면 **바뀐 것만** Intent 로 낸다.
    /// `walk`·`climb` 는 -1·0·1, `jump` 는 이번에 눌렸는가.
    pub(crate) fn side_input(&mut self, walk: i8, climb: i8, jump: bool) {
        if !self.view.platformer() {
            return;
        }
        let me = self.player;
        let Some(u) = self.auth.world().unit(me).filter(|u| u.is_alive()) else {
            return;
        };
        let (cur_walk, climbing) = (u.walk_dir(), u.is_climbing());
        if walk != 0 || climb != 0 || jump {
            // 직접 움직이면 클릭으로 낸 주문(치기·줍기·말 걸기 다가가기)은 그만둔다.
            self.order = Order::Idle;
            self.chase_goal = None;
        }
        if walk != cur_walk {
            self.auth.submit(Intent::Walk {
                unit: me,
                dir: walk,
            });
        }
        // 사다리는 누르고 있는 동안만 움직인다 — 떼면 매달려 멈춘다.
        if climb != self.side_climb || (climb != 0 && !climbing) {
            self.side_climb = climb;
            if climb != 0 || climbing {
                self.auth.submit(Intent::Climb {
                    unit: me,
                    dir: climb,
                });
            }
        }
        if jump {
            self.auth.submit(Intent::Jump { unit: me });
        }
    }

    /// 플레이 시점.
    pub(crate) fn view(&self) -> ViewMode {
        self.view
    }

    /// 시작 전 에디터 카메라.
    pub(crate) fn editor_camera(&self) -> &Camera2d {
        &self.editor_camera
    }

    pub(crate) fn world(&self) -> &SimWorld {
        self.auth.world()
    }

    pub(crate) fn player(&self) -> Entity {
        self.player
    }

    /// 기본 부활까지 남은 초 — 쓰러져 있고 기본 부활을 기다릴 때만. 스크립트가 맡으면 `None`.
    pub(crate) fn revive_in(&self) -> Option<f32> {
        let at = self.revive_at?;
        Some(at.saturating_sub(self.world().now()).as_secs_f32())
    }

    pub(crate) fn ticks(&self) -> u64 {
        self.auth.ticks()
    }

    /// 플레이어 캐릭터 이름 (HUD `{player_name}`).
    pub(crate) fn player_name(&self) -> String {
        self.labels
            .get(&self.player)
            .map_or_else(String::new, |l| l.name.clone())
    }

    /// 고른 대상 (HUD 대상 창) — 없거나 사라졌으면 `None`. 쓰러진 대상은 체력 0 으로 남는다.
    pub(crate) fn target_values(&self) -> Option<crate::screen::TargetValues> {
        let t = self.target?;
        let u = self.world().unit(t)?;
        Some(crate::screen::TargetValues {
            name: self
                .labels
                .get(&t)
                .map_or_else(String::new, |l| l.name.clone()),
            level: u.progress().level(),
            hp: u.hp(),
            max_hp: u.max_hp(),
        })
    }

    /// 미니맵 점 — 플레이어 둘레 유닛·땅 아이템을 **화면 방향**(오른쪽·위) m 로.
    pub(crate) fn minimap_dots(&self) -> Vec<crate::screen::MapDot> {
        use crate::screen::{DotKind, MapDot};
        let world = self.world();
        let Some(me) = world.unit(self.player) else {
            return Vec::new();
        };
        let mut view = Camera2d::default();
        self.view.apply(&mut view);
        let (right, up) = view.ground_axes();
        let at = |p: Vec2, kind| {
            let d = p - me.pos();
            (d.length() <= MINIMAP_REACH).then(|| MapDot {
                x: d.dot(right),
                y: d.dot(up),
                kind,
            })
        };
        let my_faction = me.def().faction;
        let mut dots: Vec<MapDot> = world
            .units()
            .filter(|(e, u)| *e != self.player && u.is_alive())
            .filter_map(|(_, u)| {
                let kind = if world.relation(my_faction, u.def().faction) == Relation::Hostile {
                    DotKind::Enemy
                } else {
                    DotKind::Friend
                };
                at(u.pos(), kind)
            })
            .collect();
        dots.extend(
            world
                .ground_items()
                .filter_map(|(_, g)| at(g.pos, DotKind::Item)),
        );
        dots.push(MapDot {
            x: 0.0,
            y: 0.0,
            kind: DotKind::Player,
        });
        dots
    }

    /// 플레이어 직업 이름 (R2). 직업이 없으면 빈 문자열.
    pub(crate) fn class_name(&self) -> String {
        self.world()
            .unit(self.player)
            .and_then(|u| u.def().class)
            .map_or_else(String::new, |c| self.data.class_name(c))
    }

    /// 플레이어 기본 스탯 `(화면 이름, 값)` — 데이터가 정한 순서 (R2). 직업이 없으면 빈 목록.
    pub(crate) fn stat_lines(&self) -> Vec<(String, i64)> {
        let (Some(u), Some(rules)) = (self.world().unit(self.player), self.world().stat_rules())
        else {
            return Vec::new();
        };
        let Some(sheet) = u.stat_sheet() else {
            return Vec::new();
        };
        rules
            .stats()
            .iter()
            .zip(&sheet.base)
            .map(|(key, v)| (self.data.stat_name(key).to_owned(), *v))
            .collect()
    }

    /// 다른 레벨로 가는 텔레포트 요청을 꺼낸다 (R4-2).
    pub(crate) fn take_travel(&mut self) -> Option<(String, Vec2)> {
        self.travel.take()
    }

    /// 기본 재화 금액 (R4) — HUD `{gold}`. 재화가 없는 게임이면 0.
    pub(crate) fn gold(&self) -> u64 {
        let (Some(u), Some(c)) = (self.world().unit(self.player), self.data.default_currency())
        else {
            return 0;
        };
        u.wallet().get(c)
    }

    /// 거래 창 (R4) — 말을 건 NPC 가 있으면 그 기능들.
    pub(crate) fn trade_view(&self) -> Option<TradeView> {
        let npc = self.trading?;
        let world = self.world();
        let me = world.unit(self.player)?;
        let purse = self.data.default_currency().map_or_else(String::new, |c| {
            self.data.price_text(Price {
                currency: c,
                amount: u32::try_from(me.wallet().get(c)).unwrap_or(u32::MAX),
            })
        });
        let mut shops = Vec::new();
        let mut services = Vec::new();
        let mut crafts = Vec::new();
        let mut teleports = Vec::new();
        let mut storage = None;
        let mut quests = Vec::new();
        let mut enhance = None;
        for (i, service) in world.services_of(npc).iter().enumerate() {
            let index = u16::try_from(i).unwrap_or(u16::MAX);
            match *service {
                Service::Shop(id) => {
                    let Some(def) = world.shop(id) else { continue };
                    let goods = def
                        .goods
                        .iter()
                        .enumerate()
                        .map(|(g, goods)| {
                            (
                                u16::try_from(g).unwrap_or(u16::MAX),
                                self.data.item_name(goods.item),
                                self.data.price_text(goods.price),
                                me.wallet().get(goods.price.currency)
                                    >= u64::from(goods.price.amount),
                            )
                        })
                        .collect();
                    let sellable = [BagKind::Consumable, BagKind::Equipment]
                        .into_iter()
                        .flat_map(|bag| {
                            me.inventory()
                                .bag(bag)
                                .iter()
                                .map(move |(slot, s)| (bag, slot, s))
                                .collect::<Vec<_>>()
                        })
                        .filter_map(|(bag, slot, s)| {
                            let price = world.sell_price(id, s.item)?;
                            Some((
                                bag,
                                u16::try_from(slot).ok()?,
                                self.data.item_name(s.item),
                                s.count,
                                self.data.price_text(price),
                            ))
                        })
                        .collect();
                    shops.push(ShopView {
                        shop: id,
                        goods,
                        sellable,
                    });
                }
                Service::Heal { price } => {
                    let label = if price.amount == 0 {
                        String::from("치료 (무료)")
                    } else {
                        format!("치료 — {}", self.data.price_text(price))
                    };
                    services.push((index, label));
                }
                Service::Craft(id) => {
                    let Some(def) = world.craft_def(id) else {
                        continue;
                    };
                    let carried = |item| {
                        let inv = me.inventory();
                        inv.bag(BagKind::Consumable).count_of(item)
                            + inv.bag(BagKind::Equipment).count_of(item)
                    };
                    let recipes = def
                        .recipes
                        .iter()
                        .enumerate()
                        .map(|(r, recipe)| {
                            let mut parts: Vec<String> = recipe
                                .inputs
                                .iter()
                                .map(|(item, n)| {
                                    format!("{} {}/{n}", self.data.item_name(*item), carried(*item))
                                })
                                .collect();
                            if let Some(fee) = recipe.fee {
                                parts.push(self.data.price_text(fee));
                            }
                            let enough = recipe.inputs.iter().all(|(item, n)| carried(*item) >= *n)
                                && recipe.fee.is_none_or(|f| {
                                    me.wallet().get(f.currency) >= u64::from(f.amount)
                                })
                                && world.check(&recipe.requires, self.player);
                            (
                                u16::try_from(r).unwrap_or(u16::MAX),
                                format!("{} ×{}", self.data.item_name(recipe.output), recipe.count),
                                parts.join(" · "),
                                enough,
                            )
                        })
                        .collect();
                    crafts.push(CraftView { craft: id, recipes });
                }
                Service::Teleport(id) => {
                    let Some(def) = world.teleport_def(id) else {
                        continue;
                    };
                    let destinations = def
                        .destinations
                        .iter()
                        .enumerate()
                        .map(|(d, dest)| {
                            (
                                u16::try_from(d).unwrap_or(u16::MAX),
                                self.data.destination_name(id, d),
                                dest.price.map_or_else(
                                    || String::from("무료"),
                                    |p| self.data.price_text(p),
                                ),
                            )
                        })
                        .collect();
                    teleports.push(TeleportView {
                        teleport: id,
                        destinations,
                    });
                }
                Service::Quest(quest) => {
                    quests.push(QuestOffer {
                        quest,
                        title: self.data.quest_title(quest),
                        description: self.data.quest_description(quest).to_owned(),
                        state: world.quest_state(self.player, quest),
                        can_accept: world.can_start_quest(self.player, quest),
                    });
                }
                Service::Enhance => enhance = Some(self.enhance_rows()),
                Service::Storage => {
                    let carried = [BagKind::Consumable, BagKind::Equipment]
                        .into_iter()
                        .flat_map(|bag| {
                            me.inventory()
                                .bag(bag)
                                .iter()
                                .filter_map(move |(slot, s)| {
                                    Some((bag, u16::try_from(slot).ok()?, s))
                                })
                                .collect::<Vec<_>>()
                        })
                        .map(|(bag, slot, s)| (bag, slot, self.data.item_name(s.item), s.count))
                        .collect();
                    let stored = me
                        .storage()
                        .iter()
                        .filter_map(|(slot, s)| {
                            Some((
                                u16::try_from(slot).ok()?,
                                self.data.item_name(s.item),
                                s.count,
                            ))
                        })
                        .collect();
                    storage = Some(StorageView { carried, stored });
                }
            }
        }
        let profile = self
            .labels
            .get(&npc)
            .and_then(|l| self.data.actor_look(l.actor))
            .map(|l| l.profile.clone())
            .unwrap_or_default();
        Some(TradeView {
            npc_name: self.name(npc).to_owned(),
            purse,
            shops,
            services,
            profile,
            crafts,
            teleports,
            storage,
            quests,
            enhance,
        })
    }

    /// 강화 쪽 — 장착한 것 먼저, 그다음 장비 가방. 다음 단계의 확률·재료·값과 지금 할 수 있나.
    fn enhance_rows(&self) -> Vec<EnhanceRow> {
        use nexus_sim::GearRef;
        let world = self.world();
        let Some(me) = world.unit(self.player) else {
            return Vec::new();
        };
        let inv = me.inventory();
        let worn = inv
            .worn_gear()
            .map(|(pos, item, x)| (GearRef::Worn(pos), item, x, " (장착)"));
        let bag = inv
            .bag(BagKind::Equipment)
            .iter()
            .filter_map(|(i, s)| Some((GearRef::Bag(u16::try_from(i).ok()?), s.item, s.extra, "")));
        worn.chain(bag)
            .map(|(at, item, extra, tag)| {
                let name = format!("{}{tag}", self.data.gear_name(item, extra));
                let step = world
                    .enhance_def()
                    .and_then(|e| e.steps.get(usize::from(extra.enhance)));
                let Some(step) = step else {
                    return EnhanceRow {
                        at,
                        name,
                        next: String::from("최대"),
                        ok: false,
                    };
                };
                let mut parts = vec![
                    format!("→ +{}", extra.enhance + 1),
                    format!("{}%", step.chance_per_mille / 10),
                ];
                let mut ok = true;
                for &(m, n) in &step.materials {
                    let have = self.carried(m);
                    ok &= have >= n;
                    parts.push(format!("{} {n}", self.data.item_name(m)));
                }
                if let Some(p) = step.price {
                    ok &= me.wallet().get(p.currency) >= u64::from(p.amount);
                    parts.push(self.data.price_text(p));
                }
                EnhanceRow {
                    at,
                    name,
                    next: parts.join(" · "),
                    ok,
                }
            })
            .collect()
    }

    /// 퀘스트 목록 (R5) — 진행 중(보고 가능 포함)인 것만, 번호 순.
    pub(crate) fn quest_lines(&self) -> Vec<QuestLine> {
        let world = self.world();
        let Some(me) = world.unit(self.player) else {
            return Vec::new();
        };
        me.quests()
            .iter()
            .filter_map(|(quest, entry)| {
                let active = entry.active.as_ref()?;
                let def = world.quest_def(quest)?;
                let goals = def
                    .stages
                    .get(usize::from(active.stage))
                    .map(|stage| {
                        stage
                            .objectives
                            .iter()
                            .enumerate()
                            .map(|(i, o)| {
                                self.goal_text(o, active.counts.get(i).copied().unwrap_or(0))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                Some(QuestLine {
                    quest,
                    title: self.data.quest_title(quest),
                    state: world.quest_state(self.player, quest),
                    goals,
                })
            })
            .collect()
    }

    /// 던전 클리어 목표 (R6-2) — `(클리어했나, 목표 글들)`. 클리어가 없는 존이면 `None`.
    pub(crate) fn clear_lines(&self) -> Option<(bool, Vec<(String, bool)>)> {
        let world = self.world();
        let def = world.clear_def()?;
        let counts = world.clear_counts().unwrap_or_default();
        let goals = def
            .objectives
            .iter()
            .enumerate()
            .map(|(i, o)| {
                let (text, _) = self.goal_text(o, counts.get(i).copied().unwrap_or(0));
                (text, world.clear_objective_done(i))
            })
            .collect();
        Some((world.is_cleared(), goals))
    }

    /// 목표 하나의 글과 채웠는지.
    fn goal_text(&self, o: &nexus_sim::Objective, count: u32) -> (String, bool) {
        use nexus_sim::Objective;
        let world = self.world();
        match o {
            Objective::Kill { actor, count: n } => {
                let who =
                    actor.map_or_else(|| String::from("적"), |a| self.data.actor_type_name(a));
                (format!("{who} 처치 {}/{n}", count.min(*n)), count >= *n)
            }
            Objective::Collect { item, count: n, .. } => {
                let have = world.unit(self.player).map_or(0, |u| {
                    let inv = u.inventory();
                    inv.bag(BagKind::Consumable).count_of(*item)
                        + inv.bag(BagKind::Equipment).count_of(*item)
                });
                (
                    format!("{} 모으기 {}/{n}", self.data.item_name(*item), have.min(*n)),
                    have >= *n,
                )
            }
            Objective::Reach { .. } => (String::from("목표 지점에 가기"), count >= 1),
            Objective::Talk { actor } => (
                format!("{} 에게 말 걸기", self.data.actor_type_name(*actor)),
                count >= 1,
            ),
            Objective::Check(c) => (String::from("조건 맞추기"), world.check(c, self.player)),
        }
    }

    /// 퀘스트 포기 (R5) — 어디서나.
    pub(crate) fn abandon_quest(&mut self, quest: QuestId) {
        self.auth.submit(Intent::AbandonQuest {
            unit: self.player,
            quest,
        });
    }

    /// 거래 창 조작 (R4) — Intent 로 바꿔 낸다. 판정은 권한자가 한다.
    pub(crate) fn trade(&mut self, action: TradeAction) {
        let (Some(npc), unit) = (self.trading, self.player) else {
            return;
        };
        let intent = match action {
            TradeAction::Close => {
                self.trading = None;
                return;
            }
            TradeAction::Buy { shop, goods, count } => Intent::Buy {
                unit,
                npc,
                shop,
                goods,
                count,
            },
            TradeAction::Sell {
                shop,
                bag,
                slot,
                count,
            } => Intent::Sell {
                unit,
                npc,
                shop,
                bag,
                slot,
                count,
            },
            TradeAction::Service(index) => Intent::UseService { unit, npc, index },
            TradeAction::Craft {
                craft,
                recipe,
                times,
            } => Intent::Craft {
                unit,
                npc,
                craft,
                recipe,
                times,
            },
            TradeAction::Teleport { teleport, dest } => Intent::Teleport {
                unit,
                npc,
                teleport,
                dest,
            },
            TradeAction::Deposit { bag, slot, count } => Intent::Deposit {
                unit,
                npc,
                bag,
                slot,
                count,
            },
            TradeAction::Withdraw { slot, count } => Intent::Withdraw {
                unit,
                npc,
                slot,
                count,
            },
            TradeAction::AcceptQuest(quest) => Intent::AcceptQuest { unit, npc, quest },
            TradeAction::TurnInQuest(quest) => Intent::TurnInQuest { unit, npc, quest },
            TradeAction::Enhance(target) => Intent::Enhance { unit, npc, target },
        };
        self.auth.submit(intent);
    }

    /// NPC 창이 열려 있는가 (R4b) — 화면 스택에 NPC 화면을 띄우고 내리는 기준.
    pub(crate) fn is_trading(&self) -> bool {
        self.trading.is_some()
    }

    /// NPC 창의 지금 쪽 (R4b) — 대화창과 목록. 말을 건 NPC 가 없으면 `None`.
    pub(crate) fn npc_screen(&self) -> Option<NpcScreen> {
        let view = self.trade_view()?;
        let page = self.npc_page;
        let mut rows = npc_rows(&view, page);
        if rows.is_empty() {
            rows.push(NpcRow {
                text: String::from("(없음)"),
                right: String::new(),
                enabled: false,
                act: NpcAct::None,
            });
        }
        Some(NpcScreen {
            name: view.npc_name,
            profile: view.profile,
            page: page.title().to_owned(),
            rows,
        })
    }

    /// NPC 창 목록의 `index` 번째 줄을 누른다 (R4b) — 쪽을 넘기거나 거래 Intent 를 낸다.
    /// 흐린 줄·없는 줄은 아무 일도 없다.
    pub(crate) fn npc_pick(&mut self, index: usize) {
        let Some(row) = self
            .npc_screen()
            .and_then(|s| s.rows.into_iter().nth(index))
        else {
            return;
        };
        if !row.enabled {
            return;
        }
        match row.act {
            NpcAct::Page(page) => {
                self.npc_page = page;
                self.craft_pick = 0;
            }
            NpcAct::Trade(action) => self.trade(action),
            NpcAct::None => {}
        }
    }

    /// NPC 창을 처음 메뉴로 (R4b).
    pub(crate) fn npc_back(&mut self) {
        // 손 제작 창에는 돌아갈 NPC 메뉴가 없다 — 닫는다.
        if self.hand_craft.take().is_some() {
            return;
        }
        self.npc_page = NpcPage::Menu;
    }

    // ── 스킬 조준 (K2) ────────────────────────────────────────────────────────

    /// 포인터가 가리키는 땅 — 뷰포트 밖이면 `None`. 조준 마커가 따라간다.
    pub(crate) fn set_cursor(&mut self, at: Option<Vec2>) {
        self.cursor = at;
    }

    /// 겨누는 중인 스킬 (K2).
    #[cfg(test)]
    pub(crate) fn aiming(&self) -> Option<SkillId> {
        self.aiming
    }

    /// 겨누기를 그만둔다 — 그만둘 것이 있었으면 `true` (Esc 가 먼저 이것을 본다).
    pub(crate) fn cancel_aim(&mut self) -> bool {
        self.aiming.take().is_some() || self.pending_enchant.take().is_some()
    }

    /// 겨눈 곳 — 지점 스킬이면 사거리 안으로 당긴다 (사거리 밖을 눌러도 끝에서 발동).
    fn aim_point(&self, skill: SkillId, at: Vec2) -> Option<(Vec2, Vec2, nexus_sim::SkillDef)> {
        let world = self.world();
        let me = world.unit(self.player)?.pos();
        let def = world.effective_skill(self.player, skill)?;
        let d = at - me;
        let at = if def.aim == nexus_sim::Aim::Point && d.length() > def.range {
            me + d.normalize_or_zero() * def.range
        } else {
            at
        };
        Some((me, at, def))
    }

    /// A 키 — 논타겟 기본 공격을 `toward`(커서) 쪽으로. 근거리는 앞 부채꼴, 원거리는 곧은 투사체 (`Intent::Swing`).
    /// 하던 주문(이동·추격)은 그만두고 그 자리에서 휘두른다.
    pub(crate) fn swing(&mut self, toward: Vec2) {
        if self.view().platformer() {
            return;
        }
        self.order = Order::Idle;
        self.auth.submit(Intent::Stop { unit: self.player });
        self.auth.submit(Intent::Swing {
            unit: self.player,
            toward,
        });
    }

    /// 겨눈 곳으로 발동한다 — `Intent::Cast`.
    fn cast_at(&mut self, skill: SkillId, at: Vec2) {
        let Some((_, at, _)) = self.aim_point(skill, at) else {
            return;
        };
        self.auth.submit(Intent::Cast {
            unit: self.player,
            skill,
            at,
        });
        self.note(format!("{} — 발동", self.data.skill_name(skill)));
    }

    /// 조준 마커 (K2) — LoL 처럼 쓰는 방식마다 다르게. 표시 층에 땅을 따라 눕힌다.
    /// - 직선(방향): 시전자에서 포인터 쪽으로 사거리만큼, 판정 폭의 띠.
    /// - 장판(지점): 사거리 원 + 포인터(사거리 안으로 당긴 곳)의 판정 원.
    pub(crate) fn build_aim_marker(&self, px: f32, out: &mut Vec<RenderCommand>) {
        use nexus_sim::{Aim, Area};
        let (Some(skill), Some(cursor)) = (self.aiming, self.cursor) else {
            return;
        };
        let Some((me, at, def)) = self.aim_point(skill, cursor) else {
            return;
        };
        let z = self.ground_z(me);
        let thin = (2.0 * px).max(0.03);
        let range_ring = [1.0, 1.0, 1.0, 0.45];
        crate::push_ring_at(me, def.range, thin, z, BIAS_AIM, range_ring, out);
        match def.aim {
            // 부채꼴 — 반지름·각도 그대로 (채움은 가는 부채 조각들, 테두리는 두 변 + 호)
            Aim::Direction if matches!(def.area, Area::Cone { .. }) => {
                let Area::Cone { radius, angle } = def.area else {
                    return;
                };
                let dir = (at - me).normalize_or(Vec2::X);
                let base = dir.y.atan2(dir.x);
                let fill = [0.95, 0.65, 0.35, 0.22];
                let edge = [1.0, 0.80, 0.50, 0.95];
                let steps = 16;
                let ray = |k: usize| {
                    #[allow(clippy::cast_precision_loss)]
                    let a = base - angle * 0.5 + angle * k as f32 / steps as f32;
                    Vec2::new(a.cos(), a.sin())
                };
                #[allow(clippy::cast_precision_loss)]
                let slice = (radius * angle / steps as f32).max(thin);
                for k in 0..steps {
                    let mid = (ray(k) + ray(k + 1)).normalize_or(dir);
                    out.push(RenderCommand::DrawRect {
                        center: me + mid * (radius * 0.5),
                        size: Vec2::new(radius, slice * 0.5),
                        rotation: mid.y.atan2(mid.x),
                        z,
                        depth_bias: BIAS_AIM,
                        color: fill,
                        uv: nexus_render::UvRect::FULL,
                        texture: nexus_render::TextureId::WHITE,
                    });
                }
                let bias = BIAS_AIM + nexus_render::DEPTH_LAYER;
                crate::push_segment_at(me, me + ray(0) * radius, thin, z, bias, edge, out);
                crate::push_segment_at(me, me + ray(steps) * radius, thin, z, bias, edge, out);
                for k in 0..steps {
                    crate::push_segment_at(
                        me + ray(k) * radius,
                        me + ray(k + 1) * radius,
                        thin,
                        z,
                        bias,
                        edge,
                        out,
                    );
                }
            }
            Aim::Direction => {
                let dir = (at - me).normalize_or(Vec2::X);
                let width = match def.area {
                    Area::Line { width } => width,
                    _ => 0.6,
                };
                let fill = [0.45, 0.75, 1.0, 0.30];
                let edge = [0.65, 0.88, 1.0, 0.95];
                let rotation = dir.y.atan2(dir.x);
                out.push(RenderCommand::DrawRect {
                    center: me + dir * (def.range * 0.5),
                    size: Vec2::new(def.range, width),
                    rotation,
                    z,
                    depth_bias: BIAS_AIM,
                    color: fill,
                    uv: nexus_render::UvRect::FULL,
                    texture: nexus_render::TextureId::WHITE,
                });
                // 띠 테두리 + 끝의 화살촉
                let side = Vec2::new(-dir.y, dir.x) * (width * 0.5);
                let tip = me + dir * def.range;
                for (a, b) in [
                    (me + side, tip + side),
                    (me - side, tip - side),
                    (tip + side, tip + dir * width * 0.6),
                    (tip - side, tip + dir * width * 0.6),
                ] {
                    crate::push_segment_at(
                        a,
                        b,
                        thin,
                        z,
                        BIAS_AIM + nexus_render::DEPTH_LAYER,
                        edge,
                        out,
                    );
                }
            }
            Aim::Point => {
                let radius = match def.area {
                    Area::Circle { radius } => radius,
                    _ => 0.5,
                };
                let fill = [0.72, 0.52, 1.0, 0.28];
                let edge = [0.85, 0.70, 1.0, 0.95];
                // 원 채우기 — 겹치지 않는 가로 띠로 (알파가 고르게)
                let strips = 12;
                for k in 0..strips {
                    #[allow(clippy::cast_precision_loss)]
                    let y0 = -radius + 2.0 * radius * k as f32 / strips as f32;
                    #[allow(clippy::cast_precision_loss)]
                    let h = 2.0 * radius / strips as f32;
                    let yc = y0 + h * 0.5;
                    let w = 2.0 * (radius * radius - yc * yc).max(0.0).sqrt();
                    out.push(RenderCommand::DrawRect {
                        center: at + Vec2::new(0.0, yc),
                        size: Vec2::new(w, h),
                        rotation: 0.0,
                        z,
                        depth_bias: BIAS_AIM,
                        color: fill,
                        uv: nexus_render::UvRect::FULL,
                        texture: nexus_render::TextureId::WHITE,
                    });
                }
                crate::push_ring_at(
                    at,
                    radius,
                    thin,
                    z,
                    BIAS_AIM + nexus_render::DEPTH_LAYER,
                    edge,
                    out,
                );
            }
            Aim::Unit | Aim::Caster => {}
        }
    }

    // ── 스킬창·특성창 ─────────────────────────────────────────────────────────

    /// 스킬창의 보유 스킬 — 기본 공격은 빼고, 번호 순.
    fn owned_skills(&self) -> Vec<SkillId> {
        let world = self.world();
        let Some(u) = world.unit(self.player) else {
            return Vec::new();
        };
        let basic = u.def().basic_attack;
        let mut owned: Vec<SkillId> = u.learned_skills().filter(|s| Some(*s) != basic).collect();
        if u.def().class.is_none() && owned.is_empty() {
            owned = self.hotbar.iter().flatten().copied().collect();
        }
        owned
    }

    /// 스킬 칸 하나 — 아이콘이 없으면 조준 방식 색(대상 지정 주황 · 직선 하늘 · 장판 보라 · 즉발 초록).
    fn skill_cell(&self, skill: SkillId) -> crate::screen::ItemCell {
        use nexus_sim::Aim;
        let def = self.world().effective_skill(self.player, skill);
        let color = match def.as_ref().map(|d| d.aim) {
            Some(Aim::Direction) => [0.40, 0.70, 0.95, 1.0],
            Some(Aim::Point) => [0.70, 0.50, 0.95, 1.0],
            Some(Aim::Caster) => [0.45, 0.85, 0.50, 1.0],
            _ => [0.92, 0.62, 0.30, 1.0],
        };
        crate::screen::ItemCell {
            name: self.data.skill_name(skill),
            color,
            icon: self.data.skill_look(skill).1.cloned(),
            count: 0,
        }
    }

    pub(crate) fn skill_grid(&self) -> crate::screen::BagValues {
        let owned = self.owned_skills();
        crate::screen::BagValues {
            scroll: self.skill_scroll,
            selected: self.skill_pick.filter(|i| *i < owned.len()),
            cells: owned.iter().map(|s| Some(self.skill_cell(*s))).collect(),
            ..Default::default()
        }
    }

    pub(crate) fn hotbar_grid(&self) -> crate::screen::BagValues {
        crate::screen::BagValues {
            selected: self.hotbar_pick,
            cells: self
                .hotbar
                .iter()
                .map(|s| s.map(|s| self.skill_cell(s)))
                .collect(),
            ..Default::default()
        }
    }

    pub(crate) fn trait_grid(&self) -> crate::screen::BagValues {
        let lines = self.trait_lines();
        crate::screen::BagValues {
            scroll: self.trait_scroll,
            selected: self.trait_pick.filter(|i| *i < lines.len()),
            cells: lines
                .iter()
                .map(|l| {
                    Some(crate::screen::ItemCell {
                        name: format!("{} Lv{}", l.name, l.level),
                        // 얻은 특성은 금빛, 아직 0 레벨이면 흐리게
                        color: if l.level > 0 {
                            [0.95, 0.78, 0.35, 1.0]
                        } else {
                            [0.42, 0.42, 0.48, 1.0]
                        },
                        icon: l.icon.clone(),
                        count: l.level,
                    })
                })
                .collect(),
            ..Default::default()
        }
    }

    /// 스킬창·특성창의 고른 것의 이름과 설명.
    pub(crate) fn picked_texts(&self) -> crate::screen::PickedTexts {
        use nexus_sim::{Aim, Area};
        let mut out = crate::screen::PickedTexts::default();
        let owned = self.owned_skills();
        if let Some(skill) = self.skill_pick.and_then(|i| owned.get(i).copied()) {
            out.skill_name = self.data.skill_name(skill);
            if let Some(def) = self.world().effective_skill(self.player, skill) {
                let flies = self.data.skill_projectile(skill).is_some();
                let kind = match (def.aim, def.area) {
                    (Aim::Direction, _) if flies => "직선 투사체",
                    (Aim::Direction, _) => "직선",
                    (Aim::Point, _) => "장판 (지점)",
                    (Aim::Caster, Area::Single) => "즉발",
                    (Aim::Caster, _) => "즉발 (자신 주변)",
                    (Aim::Unit, _) if flies => "대상 지정 (투사체)",
                    (Aim::Unit, _) => "대상 지정",
                };
                let mut info = format!(
                    "{kind} · 재사용 {:.1}초 · MP {}",
                    def.cooldown().as_secs_f32(),
                    def.mp_cost
                );
                if def.range > 0.0 {
                    info.push_str(&format!(" · 사거리 {:.1}m", def.range));
                }
                if let Some(i) = self.hotbar.iter().position(|s| *s == Some(skill)) {
                    // 한 줄이라도 아끼게 수치 줄에 붙인다 — 설명 칸이 좁다
                    info.push_str(&format!(" · 키 {}", i + 1));
                }
                let (description, _) = self.data.skill_look(skill);
                if !description.is_empty() {
                    info.push('\n');
                    info.push_str(description);
                }
                out.skill_info = info;
            }
        }
        if let Some(l) = self
            .trait_pick
            .and_then(|i| self.trait_lines().into_iter().nth(i))
        {
            out.trait_name = l.name.clone();
            let b = l.per_level;
            let bonus: Vec<String> = [
                ("최대 HP", b.max_hp, ""),
                ("최대 MP", b.max_mp, ""),
                ("공격", b.attack, ""),
                ("방어", b.defense, ""),
                ("이동 속도", b.move_pct, "%"),
            ]
            .iter()
            .filter(|(_, v, _)| *v != 0)
            .map(|(n, v, u)| format!("{n} {v:+}{u}"))
            .collect();
            let mut info = format!("Lv {}/{}", l.level, l.max_level);
            if l.level < l.max_level {
                info.push_str(&format!(" · 다음까지 {}/{}", l.exp, l.needed));
            }
            if !bonus.is_empty() {
                info.push_str(&format!("\n레벨마다: {}", bonus.join(" · ")));
                let total = b.times(l.level);
                if l.level > 0 {
                    let t: Vec<String> = [
                        ("최대 HP", total.max_hp, ""),
                        ("최대 MP", total.max_mp, ""),
                        ("공격", total.attack, ""),
                        ("방어", total.defense, ""),
                        ("이동 속도", total.move_pct, "%"),
                    ]
                    .iter()
                    .filter(|(_, v, _)| *v != 0)
                    .map(|(n, v, u)| format!("{n} {v:+}{u}"))
                    .collect();
                    info.push_str(&format!("\n지금: {}", t.join(" · ")));
                }
            }
            if !l.description.is_empty() {
                info.push('\n');
                info.push_str(&l.description);
            }
            out.trait_info = info;
        }
        out
    }

    /// 스킬창 — 보유 스킬 칸을 고른다.
    pub(crate) fn pick_skill(&mut self, i: usize) {
        self.skill_pick = Some(i);
    }

    /// 특성창 — 특성 칸을 고른다.
    pub(crate) fn pick_trait(&mut self, i: usize) {
        self.trait_pick = Some(i);
    }

    /// 스킬창 — 장착 칸을 고른다. 같은 칸을 다시 누르면 고르기를 푼다.
    pub(crate) fn pick_hotbar(&mut self, i: usize) {
        self.hotbar_pick = if self.hotbar_pick == Some(i) {
            None
        } else {
            Some(i)
        };
    }

    /// 스킬·특성 칸 격자 스크롤.
    pub(crate) fn scroll_grid(&mut self, source: crate::screen::GridSource, row: u32) {
        match source {
            crate::screen::GridSource::Skills => self.skill_scroll = row,
            crate::screen::GridSource::Traits => self.trait_scroll = row,
            crate::screen::GridSource::Bag => self.bag_scroll = row,
            crate::screen::GridSource::Hotbar => {}
        }
    }

    /// 스킬창 「장착」 — 고른 스킬을 고른 장착 칸에, 칸을 고르지 않았으면 첫 빈 칸에.
    pub(crate) fn equip_picked_skill(&mut self) {
        let owned = self.owned_skills();
        let Some(skill) = self.skill_pick.and_then(|i| owned.get(i).copied()) else {
            self.note(String::from("장착할 스킬을 먼저 고르세요"));
            return;
        };
        let slot = self
            .hotbar_pick
            .or_else(|| self.hotbar.iter().position(Option::is_none));
        match slot {
            Some(i) => self.assign_hotbar(skill, Some(i)),
            None => self.note(String::from("빈 장착 칸이 없습니다 — 칸을 골라 바꾸세요")),
        }
    }

    /// 플레이어가 가진 스킬 — 스킬 창용 (R3). 직업이 없는 게임이면 단축키에 있는 스킬을 보인다.
    pub(crate) fn skill_lines(&self) -> Vec<SkillLine> {
        let world = self.world();
        let Some(u) = world.unit(self.player) else {
            return Vec::new();
        };
        let mut learned: Vec<SkillId> = u.learned_skills().collect();
        if u.def().class.is_none() && learned.is_empty() {
            learned = self.hotbar.iter().flatten().copied().collect();
        }
        learned
            .into_iter()
            .map(|skill| {
                let def = world.effective_skill(self.player, skill);
                SkillLine {
                    skill,
                    name: self.data.skill_name(skill),
                    mp_cost: def.map_or(0, |d| d.mp_cost),
                    slot: self.hotbar.iter().position(|s| *s == Some(skill)),
                }
            })
            .collect()
    }

    /// 단축키 배치 (R3) — `slot`(0부터) 에 `skill` 을 놓는다. 다른 칸에 있던 같은 스킬은 빠지고,
    /// 그 칸에 있던 스킬은 밀려난다. `slot` 이 `None` 이면 단축키에서 뺀다.
    pub(crate) fn assign_hotbar(&mut self, skill: SkillId, slot: Option<usize>) {
        for s in &mut self.hotbar {
            if *s == Some(skill) {
                *s = None;
            }
        }
        if let Some(i) = slot.filter(|i| *i < HOTBAR_SLOTS) {
            self.hotbar[i] = Some(skill);
            self.note(format!(
                "단축키 {} ← {}",
                i + 1,
                self.data.skill_name(skill)
            ));
        }
    }

    /// 유닛 이름. 모르면 `"?"`.
    pub(crate) fn name(&self, unit: Entity) -> &str {
        self.labels.get(&unit).map_or("?", |l| l.name.as_str())
    }

    /// 지금 상태를 저장 데이터로 (P3). `zone` 은 편집기가 열어 둔 존 파일이다.
    /// 강화·인챈트가 붙은 칸 — 저장 파일의 `gear`.
    fn gear_save(&self) -> Vec<(crate::save_file::GearSlot, nexus_sim::ItemExtra)> {
        use crate::save_file::GearSlot;
        let Some(u) = self.world().unit(self.player) else {
            return Vec::new();
        };
        let inv = u.inventory();
        let bag = inv
            .bag(BagKind::Equipment)
            .iter()
            .filter(|(_, s)| !s.extra.is_plain())
            .map(|(i, s)| (GearSlot::Bag(i as u16), s.extra));
        let stored = u
            .storage()
            .iter()
            .filter(|(_, s)| !s.extra.is_plain())
            .map(|(i, s)| (GearSlot::Storage(i as u16), s.extra));
        let worn = inv
            .worn_gear()
            .enumerate()
            .filter(|(_, (_, _, x))| !x.is_plain())
            .map(|(i, (_, _, x))| (GearSlot::Worn(i as u16), x));
        bag.chain(stored).chain(worn).collect()
    }

    pub(crate) fn save_data(&self, zone: String) -> SaveData {
        // 지형 — 다른 존의 차분은 그대로, 이 존의 것만 지금 맵으로 갈아 끼운다.
        let mut terrain = self.terrain.clone();
        let tiles = self.world().tiles();
        let cells: Vec<_> = self.world().tile_changes().collect();
        if cells.is_empty() {
            terrain.remove(&zone);
        } else {
            terrain.insert(
                zone.clone(),
                crate::save_file::TerrainDiff {
                    origin: tiles.origin(),
                    tile_size: tiles.tile_size(),
                    cells,
                },
            );
        }
        let u = self.world().unit(self.player);
        let progress = u.map(|u| u.progress()).unwrap_or_default();
        let inventory = u.map(Unit::inventory);
        let bags = [BagKind::Consumable, BagKind::Equipment]
            .into_iter()
            .filter_map(|kind| inventory.map(|i| i.bag(kind)))
            .flat_map(|bag| {
                bag.iter()
                    .map(|(slot, s)| (slot as u16, s.item, s.count))
                    .collect::<Vec<_>>()
            })
            .collect();
        SaveData {
            actor: self
                .labels
                .get(&self.player)
                .map_or(ActorId::DEFAULT, |l| l.actor),
            level: progress.level(),
            exp: progress.exp(),
            // 쓰러진 채로 저장하면 이어 할 수 없다 — 최소 1 로 둔다.
            hp: u.map_or(1, |u| u.hp().max(1)),
            mp: u.map(Unit::mp),
            zone,
            pos: u.map(Unit::pos),
            bags,
            equipped: inventory
                .map(|i| i.worn().map(|(_, item)| item).collect())
                .unwrap_or_default(),
            gear: self.gear_save(),
            class: u.and_then(|u| u.def().class),
            race: self.race,
            faction: self.faction,
            skills: Some(u.map(|u| u.learned_skills().collect()).unwrap_or_default()),
            hotbar: Some(self.hotbar.clone()),
            flags: u.map(|u| u.flags().iter().collect()).unwrap_or_default(),
            wallet: u.map(|u| u.wallet().iter().collect()),
            quests: u
                .map(|u| {
                    u.quests()
                        .iter()
                        .map(|(q, e)| {
                            (
                                q,
                                e.active.as_ref().map(|a| (a.stage, a.counts.clone())),
                                e.completed,
                            )
                        })
                        .collect()
                })
                .unwrap_or_default(),
            storage: u
                .map(|u| {
                    u.storage()
                        .iter()
                        .map(|(slot, s)| (slot as u16, s.item, s.count))
                        .collect()
                })
                .unwrap_or_default(),
            world_flags: self.world().world_flags().iter().collect(),
            appearance: self.look.as_ref().map(|(a, _)| a.clone()),
            time_of_day: Some(self.hour()),
            traits: u.map(|u| u.trait_states().collect()).unwrap_or_default(),
            terrain,
            world: self
                .generated
                .as_ref()
                .map(crate::worldgen::GenWorld::save)
                .or_else(|| self.saved_world.clone()),
        }
    }

    // ── 생성 월드 (`worldgen`) ───────────────────────────────────────────────

    /// 생성 월드를 맡긴다 (설정 작업 — `PlaySession::start` 바로 뒤). 시작 슬롯의 바이옴으로 맞춘다.
    pub(crate) fn set_generated(&mut self, gen_world: crate::worldgen::GenWorld) {
        self.generated = Some(gen_world);
        self.spawn_generated_markers();
        self.follow_biome();
    }

    /// 새로 놓인 슬롯의 마커를 세운다 — NPC·몬스터 무리는 액터로, 포털은 구역으로 (존 마커와 같은 규칙).
    /// 액터 스크립트도 존 마커처럼 붙인다(`ScriptHost::attach_named`).
    fn spawn_generated_markers(&mut self) {
        use crate::map_piece::MarkerKind;
        let Some(markers) = self
            .generated
            .as_mut()
            .map(crate::worldgen::GenWorld::take_markers)
        else {
            return;
        };
        for (pos, m) in markers {
            match m.kind {
                MarkerKind::Portal => {
                    let i = self
                        .portal_levels
                        .iter()
                        .position(|l| *l == m.level)
                        .unwrap_or_else(|| {
                            self.portal_levels.push(m.level.clone());
                            self.portal_levels.len() - 1
                        });
                    let tile = self.world().tiles().tile_size();
                    self.auth.world_mut().add_portal(PortalDef {
                        center: pos,
                        radius: tile * 0.5,
                        travel: PORTAL_TRAVEL_BASE + u32::try_from(i).unwrap_or(0),
                        pos: Vec2::new(m.to.0, m.to.1),
                        requires: Condition::Always,
                    });
                }
                MarkerKind::Npc | MarkerKind::Monster => {
                    let kind = if m.kind == MarkerKind::Npc {
                        ItemKind::Npc
                    } else {
                        ItemKind::Monster
                    };
                    let actor = self.data.resolve_actor(ActorId::new(m.actor), kind);
                    let area = crate::scene::SpawnArea {
                        count: m.count.clamp(1, crate::scene::MAX_SPAWN_COUNT),
                        radius: if m.count > 1 { 2.0 } else { 0.0 },
                    };
                    for p in area.points(pos) {
                        let tiles = self.world().tiles();
                        let p = if tiles
                            .get(tiles.world_to_tile(p))
                            .is_some_and(|t| t.walkable)
                        {
                            p
                        } else {
                            pos
                        };
                        let def = self.data.unit_def(actor);
                        let unit = self.auth.world_mut().spawn_unit(p, 0.0, def);
                        // 액터 스크립트 — 존 마커와 같이 (다음 tick 에 on_spawn).
                        if let Some(path) = self.data.actor_script(actor)
                            && let Some(host) = self.auth.script_host_mut()
                            && !host.attach_named(unit, path)
                        {
                            self.alerts
                                .push(format!("생성 마커 액터의 스크립트 {path} 를 붙일 수 없음"));
                        }
                        self.labels.insert(
                            unit,
                            Label {
                                name: self.data.actor_type_name(nexus_sim::ActorType(actor.raw())),
                                actor,
                                tint: self.data.actor_look(actor).map_or(NO_TINT, ActorLook::tint),
                                fallback: kind.color(),
                            },
                        );
                    }
                }
            }
        }
    }

    /// 생성 월드 레벨인가 — 그러면 명시적으로 저장할 때만 저장한다.
    pub(crate) fn is_generated(&self) -> bool {
        self.generated.is_some()
    }

    /// 한 프레임의 일 — 화면에 보이는 빈 슬롯은 지금 다 채우고(검은 월드 끝이 보이지 않게), 시야(`view`) 밖
    /// 슬롯을 하나 미리 깐다. 새 슬롯의 마커를 세우고 선 자리의 바이옴을 따른다.
    pub(crate) fn grow_world(&mut self, view: (Vec2, Vec2)) {
        let Some(player) = self.world().unit(self.player).map(Unit::pos) else {
            return;
        };
        let Some(gen_world) = self.generated.as_mut() else {
            return;
        };
        if gen_world.grow(self.auth.world_mut().tiles_mut(), player, view) > 0 {
            self.spawn_generated_markers();
        }
        self.follow_biome();
    }

    /// 플레이어가 선 슬롯의 바이옴으로 — 월드가 바뀌면 날씨도 그 바이옴에서 다시 굴린다.
    fn follow_biome(&mut self) {
        let Some(player) = self.world().unit(self.player).map(Unit::pos) else {
            return;
        };
        let Some(biome) = self
            .generated
            .as_ref()
            .and_then(|g| g.biome_at(self.world().tiles(), player))
        else {
            return;
        };
        if self.world().biome() != Some(biome) {
            self.auth.world_mut().set_biome(Some(biome));
        }
    }

    /// 생성 월드의 지면 그림 — 씬 대신 이것을 그린다.
    pub(crate) fn generated_art(&self) -> Option<&crate::terrain::ArtLayer> {
        self.generated.as_ref().map(|g| &g.art)
    }

    /// 생성 월드의 오브젝트 — **바뀐 칸(부순 바위·광석)의 것은 뺀다**.
    pub(crate) fn generated_props(&self) -> Option<crate::terrain::ArtLayer> {
        let g = self.generated.as_ref()?;
        let changed: std::collections::BTreeSet<_> =
            self.world().tile_changes().map(|(c, _)| c).collect();
        Some(
            g.props
                .iter()
                .filter(|(c, _)| !changed.contains(c))
                .map(|(c, id)| (*c, *id))
                .collect(),
        )
    }

    /// 플레이 패널 한 줄 — `"사냥터 · 월드 2 (슬롯 14 · 월드 2개)"`. 생성 월드가 아니면 빈 글.
    pub(crate) fn generated_text(&self) -> String {
        let (Some(g), Some(me)) = (
            self.generated.as_ref(),
            self.world().unit(self.player).map(Unit::pos),
        ) else {
            return String::new();
        };
        // 노드는 두 속성(출발 ↔ 도착 바이옴)을 함께 적는다.
        let bridge = g
            .bridge_at(self.world().tiles(), me)
            .map(|(from, to)| {
                let name = |b| self.data.biome_name(nexus_sim::BiomeId(b));
                if from == to {
                    format!(" {}", name(from))
                } else {
                    format!(" {}↔{}", name(from), name(to))
                }
            })
            .unwrap_or_default();
        match g.describe(self.world().tiles(), me) {
            Some((kind, world)) => format!(
                "{kind}{bridge} · 월드 {world} (슬롯 {} · 월드 {}개)",
                g.slot_count(),
                g.world_count()
            ),
            None => String::new(),
        }
    }

    /// 플레이어를 그릴 외형 (C3) — 시트를 올릴 경로를 앱이 여기서 얻는다.
    pub(crate) fn look(&self) -> Option<&crate::appearance::ResolvedLook> {
        self.look.as_ref().and_then(|(_, r)| r.as_ref())
    }

    /// 이 유닛을 그릴 몸 시트와 파츠 — 플레이어 외형이 있고 시트가 올라갔으면 그것, 아니면 액터의 것.
    fn body_and_parts<'a>(
        &self,
        unit: Entity,
        worn: &[(EquipSlot, ItemId)],
        effect: Option<[f32; 4]>,
        sprites: &'a SpriteLibrary,
    ) -> (
        &'a crate::sprites::Sheet,
        Vec<crate::sprites::Part<'a>>,
        Option<[f32; 4]>,
    ) {
        if unit == self.player
            && let Some(look) = self.look()
            && let Some((body, skin, parts)) = sprites.look_parts(look, worn, effect)
        {
            return (body, parts, Some(skin));
        }
        let actor = self.actor_of(unit);
        (
            sprites.sheet_in(actor, self.view),
            sprites.parts(actor, worn, effect),
            None,
        )
    }

    /// 상태 바에 띄울 경고를 꺼낸다.
    /// 이번에 낼 소리 파일들 (T8).
    pub(crate) fn take_sounds(&mut self) -> Vec<String> {
        std::mem::take(&mut self.sounds)
    }

    /// 이 일의 소리를 예약한다 (T8) — 플레이어와 관계있는 일만. 한 tick 에 같은 소리는 한 번,
    /// 꺼내 가는 쪽이 없어도(시뮬레이터) 쌓이지 않게 상한을 둔다.
    fn queue_sound(&mut self, event: &Event) {
        use crate::sound::SoundEvent as S;
        let me = self.player;
        let path = match *event {
            Event::Damaged {
                attacker,
                target,
                skill,
                ..
            } if attacker == me || target == me => self
                .data
                .skill_sound(skill)
                .filter(|_| attacker == me)
                .or_else(|| self.data.event_sound(S::Hit)),
            Event::Died { unit, killer } if unit == me || killer == me => {
                self.data.event_sound(S::Death)
            }
            Event::LeveledUp { unit, .. } if unit == me => self.data.event_sound(S::LevelUp),
            Event::PickedUp { unit, .. } if unit == me => self.data.event_sound(S::Pickup),
            Event::Healed { unit, .. } if unit == me => self.data.event_sound(S::Heal),
            Event::BuffApplied { unit, .. } if unit == me => self.data.event_sound(S::Buff),
            Event::Bought { unit, .. } | Event::Sold { unit, .. } | Event::Crafted { unit, .. }
                if unit == me =>
            {
                self.data.event_sound(S::Trade)
            }
            Event::QuestAccepted { unit, .. } | Event::QuestCompleted { unit, .. }
                if unit == me =>
            {
                self.data.event_sound(S::Quest)
            }
            Event::DungeonCleared => self.data.event_sound(S::Quest),
            Event::Teleported { unit, .. } | Event::Traveled { unit, .. } if unit == me => {
                self.data.event_sound(S::Travel)
            }
            _ => None,
        };
        if let Some(path) = path
            && self.sounds.len() < MAX_QUEUED_SOUNDS
            && !self.sounds.iter().any(|s| s == path)
        {
            let path = path.to_owned();
            self.sounds.push(path);
        }
    }

    pub(crate) fn take_alerts(&mut self) -> Vec<String> {
        std::mem::take(&mut self.alerts)
    }

    /// 최근 이벤트 (오래된 것부터).
    pub(crate) fn log(&self) -> impl Iterator<Item = &str> {
        self.log.iter().map(String::as_str)
    }

    /// 플레이어가 두 tick 사이 어디쯤 그려지는가 — 카메라가 따라간다.
    pub(crate) fn player_render_pos(&self, alpha: f32) -> Option<Vec2> {
        self.world().unit(self.player).map(|u| u.render_pos(alpha))
    }

    // ── 입력 ─────────────────────────────────────────────────────────────────

    /// 뷰포트 클릭. 적이면 공격, 땅의 아이템이면 줍기, 아니면 그 자리로 이동.
    ///
    /// `px` 는 화면 1픽셀의 월드 길이 — 멀리서 봐도 작은 대상을 누를 수 있게 한다.
    pub(crate) fn click(&mut self, at: Vec2, px: f32) {
        // 겨누는 중이면 이 클릭이 발동이다
        if let Some(skill) = self.aiming.take() {
            self.cast_at(skill, at);
            return;
        }
        let world = self.auth.world();
        let Some(me) = world.unit(self.player).filter(|u| u.is_alive()) else {
            return;
        };
        let my_faction = me.def().faction;

        // 스프라이트는 발밑에서 위로 서 있다 — 몸통을 눌러도 집히게, 지면에서는 그 높이가
        // 발밑 뒤쪽(화면 위쪽에 해당하는 지면 방향)으로 `1/sin(pitch)` 만큼 늘어난다. 시점이 낮을수록 길다.
        let mut view = Camera2d::default();
        self.view.apply(&mut view);
        let (_, up) = view.ground_axes();
        let lift = up * (PICK_BODY_HEIGHT / self.view.pitch().sin());
        let nearest_unit = world
            .units()
            .filter(|(e, u)| *e != self.player && u.is_alive())
            .map(|(e, u)| (e, body_distance(at, u.pos(), lift)))
            .filter(|&(_, d)| d <= (14.0 * px).max(0.6))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        let nearest_item = world
            .ground_items()
            .map(|(e, g)| (e, g.pos.distance(at)))
            .filter(|&(_, d)| d <= (10.0 * px).max(0.5))
            .min_by(|a, b| a.1.total_cmp(&b.1));

        self.chase_goal = None;
        let hostile = |t: Entity| {
            world
                .unit(t)
                .is_some_and(|u| world.relation(my_faction, u.def().faction) == Relation::Hostile)
        };
        if let Some((target, _)) = nearest_unit
            && !world.services_of(target).is_empty()
            && !hostile(target)
        {
            // 기능이 있는 NPC 는 치지 않고 말을 건다 (R4).
            self.order = Order::Talk(target);
            self.target = Some(target);
        } else if let Some((target, _)) = nearest_unit
            && world
                .unit(target)
                .is_some_and(|t| world.relation(my_faction, t.def().faction) != Relation::Friendly)
        {
            self.target = Some(target);
            self.order = Order::Attack {
                target,
                skill: None,
            };
        } else if let Some((item, _)) = nearest_item {
            self.order = Order::PickUp(item);
        } else if let Some((node, stand)) = self.gather_pick(at, lift) {
            self.order = Order::Gather { at: node, stand };
        } else {
            self.order = Order::Idle;
            self.auth.submit(Intent::MoveTo {
                unit: self.player,
                target: at,
            });
        }
    }

    /// 누른 자리의 채집물과 그 옆 설 자리 — 나무·바위 그림은 칸 위로 솟아 있어 몸통 쪽(`lift`)도 본다.
    /// 시든 칸도 고른다(다가가서 거절 이유를 듣게).
    fn gather_pick(&self, at: Vec2, lift: Vec2) -> Option<(TileCoord, Vec2)> {
        let world = self.auth.world();
        let tiles = world.tiles();
        let size = tiles.tile_size();
        let node = [at, at - lift * 0.5, at - lift]
            .into_iter()
            .filter_map(|p| {
                let c = tiles.world_to_tile(p);
                world.gather_node(c)?;
                Some((c, tiles.tile_center(c).distance(p)))
            })
            .filter(|(_, d)| *d <= size * 0.9)
            .min_by(|a, b| a.1.total_cmp(&b.1))?
            .0;
        let me = world.unit(self.player)?.pos();
        let center = tiles.tile_center(node);
        // 채집물 칸이 걸을 수 있으면 그 자리, 아니면 둘레 8칸 중 걸을 수 있고 가장 가까운 칸
        let stand = if tiles.get(node).is_some_and(|t| t.walkable) {
            center
        } else {
            (-1..=1)
                .flat_map(|dy| (-1..=1).map(move |dx| (dx, dy)))
                .filter(|&d| d != (0, 0))
                .map(|(dx, dy)| TileCoord {
                    x: node.x + dx,
                    y: node.y + dy,
                })
                .filter(|c| tiles.get(*c).is_some_and(|t| t.walkable))
                .map(|c| {
                    // 칸 가운데에서 채집물 쪽으로 조금 — 손이 확실히 닿게
                    let p = tiles.tile_center(c);
                    p + (center - p) * 0.25
                })
                .min_by(|a, b| a.distance(me).total_cmp(&b.distance(me)))?
        };
        Some((node, stand))
    }

    /// 오브젝트 그림 층을 둘로 — 그대로 그릴 것과 시든 채집물(어둡게 그릴 것). 시든 칸이 없으면 둘째가 빈다.
    pub(crate) fn split_withered(
        &self,
        props: &crate::terrain::ArtLayer,
    ) -> Option<(crate::terrain::ArtLayer, crate::terrain::ArtLayer)> {
        let world = self.world();
        if !world.any_depleted() {
            return None;
        }
        let (withered, fresh): (crate::terrain::ArtLayer, crate::terrain::ArtLayer) = props
            .iter()
            .map(|(c, id)| (*c, *id))
            .partition(|(c, _)| world.is_depleted(*c));
        Some((fresh, withered))
    }

    /// 지금 캐는 중이면 그 칸과 진행 정도 — 머리 위 막대.
    pub(crate) fn gathering(&self) -> Option<(TileCoord, f32)> {
        self.world().gathering_of(self.player)
    }

    /// 하던 주문(치기·줍기·말 걸기)이 있는가 — 경제 시뮬레이터의 봇이 다음 할 일을 고를 때 (R7).
    pub(crate) fn busy(&self) -> bool {
        !matches!(self.order, Order::Idle)
    }

    /// 지금 치고 있는 대상.
    pub(crate) fn attack_target(&self) -> Option<Entity> {
        match self.order {
            Order::Attack { target, .. } => Some(target),
            _ => None,
        }
    }

    // ── 인벤토리 칸 창 · 장비창 ─────────────────────────────────────────────

    /// 아이템 칸 하나에 그릴 것 — 이름·색·아이콘·개수.
    /// 가방·장비 칸 — 강화·인챈트가 붙었으면 이름에 `+2 … [불꽃]` 과 효과 줄.
    fn gear_cell(&self, s: ItemStack) -> crate::screen::ItemCell {
        let mut cell = self.item_cell(s.item, s.count);
        let mut lines = vec![self.data.gear_name(s.item, s.extra)];
        let (a, d) = self.world().enhance_bonus(s.item, s.extra.enhance);
        if a > 0 || d > 0 {
            let mut parts = Vec::new();
            if a > 0 {
                parts.push(format!("공격 +{a}"));
            }
            if d > 0 {
                parts.push(format!("방어 +{d}"));
            }
            lines.push(format!("강화: {}", parts.join(" · ")));
        }
        lines.extend(self.data.gear_lines(s.item, s.extra));
        cell.name = lines.join("\n");
        cell
    }

    fn item_cell(&self, item: ItemId, count: u32) -> crate::screen::ItemCell {
        crate::screen::ItemCell {
            name: self.data.item_name(item),
            color: self.data.item_color(item),
            icon: self.data.item_icon(item).cloned(),
            count,
        }
    }

    /// 보고 있는 가방의 모든 칸 — **칸 번호 그대로**(빈 칸은 `None`). 칸 번호가 프로토콜이라 당겨 채우지 않는다.
    pub(crate) fn bag_values(&self) -> crate::screen::BagValues {
        use crate::screen::{BagTab, BagValues};
        let bag = self
            .world()
            .unit(self.player)
            .map(|u| u.inventory().bag(self.bag_tab));
        BagValues {
            tab: match self.bag_tab {
                BagKind::Consumable => BagTab::Consumable,
                BagKind::Equipment => BagTab::Equipment,
            },
            scroll: self.bag_scroll,
            selected: None,
            cells: (0..nexus_sim::BAG_SLOTS)
                .map(|i| bag.and_then(|b| b.get(i)).map(|s| self.gear_cell(s)))
                .collect(),
        }
    }

    /// 인벤토리 칸 창의 가방을 바꾼다 — 맨 위 줄부터.
    pub(crate) fn set_bag_tab(&mut self, tab: crate::screen::BagTab) {
        self.bag_tab = match tab {
            crate::screen::BagTab::Consumable => BagKind::Consumable,
            crate::screen::BagTab::Equipment => BagKind::Equipment,
        };
        self.bag_scroll = 0;
    }

    /// 인벤토리 칸 격자를 그 줄로 내린다 — 넘치는 값은 격자가 그릴 때 줄인다.
    pub(crate) fn scroll_bag_to(&mut self, row: u32) {
        self.bag_scroll = row.min(nexus_sim::BAG_SLOTS as u32);
    }

    /// 가방 칸을 누른다 — 소모품 가방이면 쓰고, 장비 가방이면 입는다. 빈 칸이면 아무 일도 없다.
    pub(crate) fn bag_click(&mut self, slot: u32) {
        let Ok(slot) = u16::try_from(slot) else {
            return;
        };
        let full = self
            .world()
            .unit(self.player)
            .and_then(|u| u.inventory().bag(self.bag_tab).get(usize::from(slot)))
            .is_some();
        if !full {
            return;
        }
        self.inventory(match self.bag_tab {
            BagKind::Consumable => InventoryAction::Use(slot),
            BagKind::Equipment => InventoryAction::Equip(slot),
        });
    }

    /// 장비 칸마다 — 자리 이름과 입은 것. 장신구 칸 수는 `rules.ron` 이 정한다.
    pub(crate) fn equip_values(&self) -> Vec<crate::screen::EquipValue> {
        let me = self.world().unit(self.player);
        self.world()
            .equip_positions()
            .into_iter()
            .map(|pos| crate::screen::EquipValue {
                pos,
                label: self.slot_label(pos),
                item: me.and_then(|u| {
                    let item = u.inventory().equipped(pos)?;
                    let extra = u.inventory().equipped_extra(pos).unwrap_or_default();
                    Some(self.gear_cell(ItemStack {
                        item,
                        count: 1,
                        extra,
                    }))
                }),
            })
            .collect()
    }

    /// 장비 칸을 누른다 — 입은 것을 벗는다.
    pub(crate) fn unequip(&mut self, pos: EquipPos) {
        self.inventory(InventoryAction::Unequip(pos));
    }

    /// 장비창 가운데 그림 — 플레이어의 지금 모습(앞모습, 입은 장비까지). 시트가 아직 없으면 `None`.
    pub(crate) fn player_preview(
        &self,
        sprites: &SpriteLibrary,
        models: &crate::models::ModelLibrary,
    ) -> Option<crate::screen::LookView> {
        // 3D 외형이면 입은 장비까지 조립한 메쉬를 정면으로, 지금 동작 그대로
        if let Some((body, meshes)) = self.player_rig(models) {
            let anim = self
                .model_anims
                .get(&self.player)
                .copied()
                .unwrap_or_default();
            let mut pose = Vec::new();
            body.push_pose(&anim, 0.0, &mut pose);
            return Some(crate::screen::LookView {
                meshes,
                pose,
                height: body.height,
                headings: vec![0.0],
                ..Default::default()
            });
        }
        let u = self.world().unit(self.player)?;
        let worn: Vec<(EquipSlot, ItemId)> = u
            .inventory()
            .worn()
            .map(|(pos, item)| (pos.slot, item))
            .collect();
        let (body, parts, skin) = self.body_and_parts(self.player, &worn, None, sprites);
        let label = self.labels.get(&self.player);
        let look = Look {
            heading: -core::f32::consts::FRAC_PI_2,
            tint: skin.unwrap_or_else(|| label.map_or(NO_TINT, |l| l.tint)),
            fallback: label.map_or(NO_TINT, |l| l.fallback),
        };
        let idle = SpriteAnimator::default();
        let animator = self.animators.get(&self.player).unwrap_or(&idle);
        Some(crate::screen::LookView {
            cell: body.cell(),
            views: vec![body.stack(look, &parts, animator)],
            ..Default::default()
        })
    }

    // ── 제작 창 ─────────────────────────────────────────────────────────────

    /// 제작 창이 떠 있어야 하나 — NPC 창에서 제작을 골랐다.
    pub(crate) fn craft_open(&self) -> bool {
        self.hand_craft.is_some()
            || (self.trading.is_some() && matches!(self.npc_page, NpcPage::Craft(_)))
    }

    /// 손 제작 창을 연다·닫는다 (B 키, HUD 「제작」) — 손 제작 표가 없으면 아무 일 없다.
    /// NPC 와 거래 중이면 열지 않는다(그 NPC 의 제작 창과 겹치지 않게).
    pub(crate) fn toggle_hand_craft(&mut self) {
        if self.hand_craft.take().is_some() {
            return;
        }
        if self.trading.is_some() {
            return;
        }
        if let Some(&craft) = self.world().hand_crafts().first() {
            self.hand_craft = Some(craft);
            self.craft_pick = 0;
        } else {
            self.note(String::from("손으로 만들 수 있는 것이 없다"));
        }
    }

    /// 손 제작 창이 열려 있나.
    pub(crate) fn hand_crafting(&self) -> bool {
        self.hand_craft.is_some()
    }

    /// 손 제작 창을 닫는다 (사람이 창을 닫았다).
    pub(crate) fn close_hand_craft(&mut self) -> bool {
        self.hand_craft.take().is_some()
    }

    /// 지금 제작 표와 그 레시피들 — 손 제작 창이 먼저.
    fn craft_table(&self) -> Option<(CraftId, &[nexus_sim::Recipe])> {
        if let Some(id) = self.hand_craft {
            return Some((id, self.world().craft_def(id)?.recipes.as_slice()));
        }
        let NpcPage::Craft(id) = self.npc_page else {
            return None;
        };
        self.trading?;
        Some((id, self.world().craft_def(id)?.recipes.as_slice()))
    }

    /// 두 가방을 합친 개수 — 제작 재료는 이렇게 센다.
    fn carried(&self, item: ItemId) -> u32 {
        self.world().unit(self.player).map_or(0, |u| {
            let inv = u.inventory();
            inv.bag(BagKind::Consumable).count_of(item) + inv.bag(BagKind::Equipment).count_of(item)
        })
    }

    /// 레시피를 지금 만들 수 없는 까닭 — 비면 만들 수 있다. 판정은 권한자가 다시 한다(여기는 표시용).
    fn recipe_blockers(&self, recipe: &nexus_sim::Recipe) -> Vec<&'static str> {
        let mut out = Vec::new();
        if recipe
            .inputs
            .iter()
            .any(|(item, n)| self.carried(*item) < *n)
        {
            out.push("재료가 모자라다");
        }
        if let Some(fee) = recipe.fee
            && self
                .world()
                .unit(self.player)
                .is_none_or(|u| u.wallet().get(fee.currency) < u64::from(fee.amount))
        {
            out.push("소지금이 모자라다");
        }
        if !self.world().check(&recipe.requires, self.player) {
            out.push("제작 조건이 맞지 않는다");
        }
        out
    }

    /// 제작 창 오른쪽 — 레시피마다 결과물 아이콘·이름·만들 수 있나. 늘 누를 수 있다(고르기).
    fn recipe_rows(&self) -> Vec<crate::screen::ListRow> {
        let Some((_, recipes)) = self.craft_table() else {
            return Vec::new();
        };
        recipes
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let ok = self.recipe_blockers(r).is_empty();
                crate::screen::ListRow {
                    icon: Some(self.item_cell(r.output, 1)),
                    selected: i == self.craft_pick,
                    ..crate::screen::ListRow::new(
                        format!("{} ×{}", self.data.item_name(r.output), r.count),
                        String::from(if ok { "제작 가능" } else { "불가" }),
                        true,
                    )
                }
            })
            .collect()
    }

    /// 제작 창 왼쪽 — 고른 레시피의 재료(가진 수 / 필요한 수)와 수수료. 모자라면 흐리다.
    fn material_rows(&self) -> Vec<crate::screen::ListRow> {
        let Some(recipe) = self.picked_recipe() else {
            return Vec::new();
        };
        let mut rows: Vec<_> = recipe
            .inputs
            .iter()
            .map(|(item, n)| {
                let have = self.carried(*item);
                crate::screen::ListRow {
                    icon: Some(self.item_cell(*item, 1)),
                    ..crate::screen::ListRow::new(
                        self.data.item_name(*item),
                        format!("{have} / {n}"),
                        have >= *n,
                    )
                }
            })
            .collect();
        if let Some(fee) = recipe.fee {
            let enough = self
                .world()
                .unit(self.player)
                .is_some_and(|u| u.wallet().get(fee.currency) >= u64::from(fee.amount));
            rows.push(crate::screen::ListRow::new(
                String::from("수수료"),
                self.data.price_text(fee),
                enough,
            ));
        }
        rows
    }

    fn picked_recipe(&self) -> Option<&nexus_sim::Recipe> {
        self.craft_table()?.1.get(self.craft_pick)
    }

    /// 제작 창의 고른 레시피 — 결과물·이름·만들 수 있나. 제작 창이 아니면 `None`.
    pub(crate) fn recipe_values(&self) -> Option<crate::screen::RecipeValues> {
        let recipe = self.picked_recipe()?;
        let blockers = self.recipe_blockers(recipe);
        Some(crate::screen::RecipeValues {
            output: self.item_cell(recipe.output, recipe.count),
            name: format!("{} ×{}", self.data.item_name(recipe.output), recipe.count),
            info: if blockers.is_empty() {
                String::from("지금 만들 수 있다.")
            } else {
                format!("{}.", blockers.join(" · "))
            },
        })
    }

    /// 제작 창에서 레시피를 고른다.
    pub(crate) fn craft_select(&mut self, index: usize) {
        if self
            .craft_table()
            .is_some_and(|(_, recipes)| index < recipes.len())
        {
            self.craft_pick = index;
        }
    }

    /// 고른 레시피를 한 번 만든다 — 판정은 권한자가 한다 (모자라면 거절 이벤트).
    /// 고른 레시피를 `times` 번 만든다 — 몇 번 되는지는 권한자가 재료·수수료를 보고 정한다.
    pub(crate) fn craft_selected(&mut self, times: u32) {
        let Some((craft, recipes)) = self.craft_table() else {
            return;
        };
        if self.craft_pick >= recipes.len() {
            return;
        }
        // 여러 번이면 재료·수수료가 되는 만큼으로 줄인다 (권한자는 모자라면 통째로 거절한다).
        let times = if times > 1 {
            let r = &recipes[self.craft_pick];
            let wallet = self.world().unit(self.player).map(|u| u.wallet().clone());
            let by_items = r
                .inputs
                .iter()
                .map(|&(item, n)| self.carried(item) / n.max(1))
                .min()
                .unwrap_or(times);
            let by_fee = r.fee.map_or(u64::from(times), |f| {
                wallet.map_or(0, |w| w.get(f.currency)) / u64::from(f.amount.max(1))
            });
            times
                .min(by_items)
                .min(u32::try_from(by_fee).unwrap_or(u32::MAX))
                .max(1)
        } else {
            1
        };
        let recipe = u16::try_from(self.craft_pick).unwrap_or(u16::MAX);
        if self.hand_craft.is_some() {
            // 손 제작 — NPC 자리에 자기 자신
            self.auth.submit(Intent::Craft {
                unit: self.player,
                npc: self.player,
                craft,
                recipe,
                times,
            });
            return;
        }
        self.trade(TradeAction::Craft {
            craft,
            recipe,
            times,
        });
    }

    /// HUD 단축키 칸 — 키 번호·남은 쿨타임 비율·MP 충분 여부.
    /// NPC 창 밖의 목록 위젯 (T2).
    pub(crate) fn list_values(&self) -> crate::screen::ListValues {
        use crate::screen::{ListRow, ListValues};
        let row = ListRow::new;
        let mut tracker = Vec::new();
        if let Some((cleared, goals)) = self.clear_lines() {
            let title = if cleared {
                "던전 — 클리어!"
            } else {
                "던전 목표"
            };
            tracker.push(row(title.to_owned(), String::new(), false));
            for (text, done) in goals {
                let mark = if done { "✓" } else { "·" };
                tracker.push(row(format!("{mark} {text}"), String::new(), false));
            }
        }
        let quests = self.quest_lines();
        for q in &quests {
            let ready = q.state == QuestState::Ready;
            let right = if ready { "보고 가능" } else { "" };
            tracker.push(row(q.title.clone(), right.to_owned(), false));
            for (text, done) in &q.goals {
                let mark = if *done { "✓" } else { "·" };
                tracker.push(row(format!("{mark} {text}"), String::new(), false));
            }
        }
        // 이벤트 기록 — 최근 줄, 오래된 것부터 (HUD 기록 창)
        let log: Vec<_> = {
            let lines: Vec<&String> = self.log.iter().collect();
            let from = lines.len().saturating_sub(LOG_ROWS);
            lines[from..]
                .iter()
                .map(|l| row((*l).clone(), String::new(), false))
                .collect()
        };
        ListValues {
            log,
            scroll: Vec::new(),
            tracker,
            equipment: self
                .equipped_lines()
                .into_iter()
                .map(|(_, label, item)| {
                    let worn = item.is_some();
                    row(
                        label.to_owned(),
                        item.unwrap_or_else(|| "—".to_owned()),
                        worn,
                    )
                })
                .collect(),
            bag: self
                .bag_lines(BagKind::Consumable)
                .into_iter()
                .map(|l| row(l.name, format!("×{}", l.count), true))
                .chain(
                    self.bag_lines(BagKind::Equipment)
                        .into_iter()
                        .map(|l| row(l.name, "입기".to_owned(), true)),
                )
                .collect(),
            skills: self
                .skill_lines()
                .into_iter()
                .map(|l| {
                    let slot = l
                        .slot
                        .map_or_else(|| "—".to_owned(), |i| format!("{}번", i + 1));
                    row(l.name.clone(), slot, true)
                })
                .collect(),
            quests: quests
                .iter()
                .map(|q| {
                    let right = if self.abandon_armed == Some(q.quest) {
                        "한 번 더 누르면 포기"
                    } else {
                        "포기"
                    };
                    row(q.title.clone(), right.to_owned(), true)
                })
                .collect(),
            factions: Vec::new(),
            races: Vec::new(),
            recipes: self.recipe_rows(),
            materials: self.material_rows(),
        }
    }

    /// NPC 창 밖의 목록 줄을 누른다 (T2) — 표시 순서가 곧 줄 번호다.
    pub(crate) fn list_pick(&mut self, source: crate::screen::ListSource, index: usize) {
        use crate::screen::ListSource;
        let quest_click = source == ListSource::Quests;
        match source {
            ListSource::Npc
            | ListSource::Tracker
            | ListSource::Factions
            | ListSource::Races
            | ListSource::Materials
            | ListSource::Log => {}
            ListSource::Recipes => self.craft_select(index),
            ListSource::Equipment => {
                if let Some((slot, _, Some(_))) = self.equipped_lines().into_iter().nth(index) {
                    self.inventory(InventoryAction::Unequip(slot));
                }
            }
            ListSource::Bag => {
                let food = self.bag_lines(BagKind::Consumable);
                if let Some(l) = food.get(index) {
                    self.inventory(InventoryAction::Use(l.slot));
                } else if let Some(l) = self.bag_lines(BagKind::Equipment).get(index - food.len()) {
                    self.inventory(InventoryAction::Equip(l.slot));
                }
            }
            ListSource::Skills => {
                if let Some(l) = self.skill_lines().into_iter().nth(index) {
                    // 넣었으면 빼고, 없으면 첫 빈 칸에. 칸이 다 차 있으면 아무 일도 없다.
                    let slot = match l.slot {
                        Some(_) => None,
                        None => self.hotbar.iter().position(Option::is_none),
                    };
                    if slot.is_some() || l.slot.is_some() {
                        self.assign_hotbar(l.skill, slot);
                    }
                }
            }
            ListSource::Quests => {
                if let Some(q) = self.quest_lines().into_iter().nth(index) {
                    if self.abandon_armed == Some(q.quest) {
                        self.abandon_armed = None;
                        self.abandon_quest(q.quest);
                    } else {
                        self.abandon_armed = Some(q.quest);
                    }
                }
            }
        }
        // 다른 곳을 누르면 포기 대기를 푼다.
        if !quest_click {
            self.abandon_armed = None;
        }
    }

    /// HUD 버프 칸 (R2b).
    pub(crate) fn buff_slots(&self) -> Vec<crate::screen::BuffSlot> {
        let world = self.world();
        let now = world.now();
        world.unit(self.player).map_or_else(Vec::new, |u| {
            u.buffs()
                .iter()
                .map(|b| {
                    let (r, g, bl) = self.data.buff_color(b.id());
                    crate::screen::BuffSlot {
                        color: [r, g, bl, 1.0],
                        seconds: u32::try_from(b.remaining(now).as_millis().div_ceil(1000))
                            .unwrap_or(u32::MAX),
                    }
                })
                .collect()
        })
    }

    pub(crate) fn skill_slots(&self) -> Vec<crate::screen::SkillSlot> {
        let world = self.world();
        let me = world.unit(self.player);
        let now = world.now();
        // 마지막으로 채운 칸까지만 그린다 — 빈 칸은 흐리게.
        let shown = self
            .hotbar
            .iter()
            .rposition(Option::is_some)
            .map_or(0, |i| i + 1);
        self.hotbar[..shown]
            .iter()
            .enumerate()
            .map(|(i, slot)| {
                let key = u8::try_from(i + 1).unwrap_or(u8::MAX);
                let Some(skill) = *slot else {
                    return crate::screen::SkillSlot {
                        key,
                        cooldown: 0.0,
                        usable: false,
                    };
                };
                // 레벨 수식이 반영된 값 (R3) — MP·쿨타임이 레벨마다 다르다.
                let def = world.effective_skill(self.player, skill);
                let total = def.as_ref().map_or(0.0, |d| d.cooldown().as_secs_f32());
                let left = me.map_or(0.0, |u| u.cooldown_left(skill, now).as_secs_f32());
                crate::screen::SkillSlot {
                    key,
                    cooldown: if total > 0.0 { left / total } else { 0.0 },
                    usable: me
                        .is_some_and(|u| u.is_alive() && def.is_some_and(|d| u.has_mp(d.mp_cost))),
                }
            })
            .collect()
    }

    /// 숫자키 `key`(1부터)의 스킬을 쓴다 — 지금 치는 대상에게, 없으면 가까운 적에게.
    /// 사거리 밖이면 다가가서 쓴다. 한 번 맞으면 기본 공격으로 이어 간다.
    ///
    /// 쿨타임·MP 는 **누르는 순간** 확인해 이유를 기록에 남긴다 — 예약해 두고 조용히 기다리면
    /// 눌렀는데 왜 안 나가는지 알 수 없다. 이때 하던 주문은 그대로 둔다.
    /// 스마트 시전 (Shift + 숫자키) — 땅을 겨누는 스킬이면 겨누지 않고 **지금 커서 자리로** 바로 쓴다.
    /// 커서가 화면 밖이거나 대상·즉발 스킬이면 보통 [`Self::use_skill`] 과 같다.
    pub(crate) fn use_skill_now(&mut self, key: usize) {
        if let Ok((_, skill)) = self.plan_skill(key)
            && let Some(def) = self.world().effective_skill(self.player, skill)
            && matches!(def.aim, nexus_sim::Aim::Point | nexus_sim::Aim::Direction)
            && let Some(cursor) = self.cursor
        {
            self.aiming = None;
            self.cast_at(skill, cursor);
            return;
        }
        self.use_skill(key);
    }

    pub(crate) fn use_skill(&mut self, key: usize) {
        // 땅을 겨누는 스킬(장판·직선)은 조준부터 — 같은 키를 다시 누르면 그만둔다.
        if let Ok((_, skill)) = self.plan_skill(key)
            && let Some(def) = self.world().effective_skill(self.player, skill)
            && matches!(def.aim, nexus_sim::Aim::Point | nexus_sim::Aim::Direction)
        {
            if self.aiming == Some(skill) {
                self.aiming = None;
                self.note(format!("{} — 겨누기 그만", self.data.skill_name(skill)));
            } else {
                self.aiming = Some(skill);
                self.note(format!(
                    "{} — 겨누는 중: 클릭하면 발동 (같은 키·Esc 로 그만)",
                    self.data.skill_name(skill)
                ));
            }
            return;
        }
        match self.plan_skill(key) {
            // 회복 스킬은 자신에게 곧바로 — 하던 주문(공격·이동)은 그대로 둔다.
            Ok((target, skill)) if target == self.player => {
                self.auth.submit(Intent::Attack {
                    unit: self.player,
                    target,
                    skill,
                });
                self.note(format!("{} → 자신", self.data.skill_name(skill)));
            }
            Ok((target, skill)) => {
                let line = format!("{} → {}", self.data.skill_name(skill), self.name(target));
                if target != self.player {
                    self.target = Some(target);
                }
                self.order = Order::Attack {
                    target,
                    skill: Some(skill),
                };
                self.chase_goal = None;
                self.note(line);
            }
            Err(why) => self.note(why),
        }
    }

    fn plan_skill(&self, key: usize) -> Result<(Entity, SkillId), String> {
        let skill = key
            .checked_sub(1)
            .and_then(|i| self.hotbar.get(i).copied().flatten())
            .ok_or_else(|| format!("단축키 {key} 에 스킬이 없습니다"))?;
        let name = self.data.skill_name(skill);
        let world = self.auth.world();
        let me = world
            .unit(self.player)
            .filter(|u| u.is_alive())
            .ok_or_else(|| String::from("쓰러진 상태입니다"))?;
        // 레벨 수식이 반영된 값 (R3).
        let def = world
            .effective_skill(self.player, skill)
            .ok_or_else(|| format!("{name}: 모르는 스킬입니다"))?;
        if me.def().class.is_some() && me.def().basic_attack != Some(skill) && !me.knows(skill) {
            return Err(format!("{name}: 배우지 않은 스킬입니다"));
        }
        let now = world.now();
        if !me.is_ready(skill, now) {
            return Err(format!(
                "{name}: 아직 쓸 수 없습니다 ({:.1}초)",
                me.cooldown_left(skill, now).as_secs_f32()
            ));
        }
        if !me.has_mp(def.mp_cost) {
            return Err(format!(
                "{name}: MP 가 부족합니다 ({}/{})",
                me.mp(),
                def.mp_cost
            ));
        }
        // 즉발(자신 기준)·땅을 겨누는 스킬은 대상을 고르지 않는다 — 부르는 쪽이 갈라 쓴다.
        if def.is_heal() || def.aim != nexus_sim::Aim::Unit {
            return Ok((self.player, skill));
        }
        let current = self
            .attack_target()
            .filter(|t| world.unit(*t).is_some_and(Unit::is_alive));
        let target = current
            .or_else(|| {
                // 클릭으로 고른 대상이 없으면 가까운 적 — 우호·중립·불사는 고르지 않는다.
                let faction = me.def().faction;
                world
                    .units()
                    .filter(|(e, u)| {
                        *e != self.player
                            && u.is_alive()
                            && !u.def().immortal
                            && world.relation(faction, u.def().faction) == Relation::Hostile
                    })
                    .map(|(e, u)| (e, u.pos().distance(me.pos())))
                    .filter(|&(_, d)| d <= SKILL_SEARCH_RANGE)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(e, _)| e)
            })
            .ok_or_else(|| format!("{name}: 주변에 적이 없습니다"))?;
        Ok((target, skill))
    }

    /// 장비 가방에서 `item` 을 찾아 입는다 — 인벤토리 패널과 같은 경로(`Intent::Equip`). 없으면 `false`.
    pub(crate) fn equip_item(&mut self, item: ItemId) -> bool {
        let slot = self.world().unit(self.player).and_then(|u| {
            u.inventory()
                .bag(BagKind::Equipment)
                .iter()
                .find(|(_, st)| st.item == item)
                .and_then(|(slot, _)| u16::try_from(slot).ok())
        });
        match slot {
            Some(slot) => {
                self.inventory(InventoryAction::Equip(slot));
                true
            }
            None => false,
        }
    }

    /// 인벤토리 패널 조작.
    pub(crate) fn inventory(&mut self, action: InventoryAction) {
        let unit = self.player;
        // 인챈트 — 주문서를 골라 두었으면 다음에 누른 장비에 바른다 (`nexus_sim::gear`)
        if let Some(scroll) = self.pending_enchant.take() {
            let target = match action {
                InventoryAction::Equip(slot) => Some(nexus_sim::GearRef::Bag(slot)),
                InventoryAction::Unequip(pos) => Some(nexus_sim::GearRef::Worn(pos)),
                InventoryAction::Use(_) => None,
            };
            if let Some(target) = target {
                self.auth.submit(Intent::Enchant {
                    unit,
                    scroll,
                    target,
                });
                return;
            }
            self.note(String::from("인챈트를 그만뒀다"));
        }
        if let InventoryAction::Use(slot) = action
            && let Some(s) = self.world().unit(unit).and_then(|u| {
                u.inventory()
                    .bag(BagKind::Consumable)
                    .get(usize::from(slot))
            })
            && let Some(enchant) = self.world().enchant_of_scroll(s.item)
        {
            self.pending_enchant = Some(slot);
            self.note(format!(
                "{} — 바를 장비를 누르세요 (장비 가방 칸·장비 칸, Esc 취소)",
                self.data.enchant_name(enchant)
            ));
            return;
        }
        self.auth.submit(match action {
            InventoryAction::Use(slot) => Intent::UseItem { unit, slot },
            InventoryAction::Equip(slot) => Intent::Equip { unit, slot },
            InventoryAction::Unequip(slot) => Intent::Unequip { unit, slot },
        });
    }

    // ── 진행 ─────────────────────────────────────────────────────────────────

    /// 한 tick. **고정 timestep 에서만** 부른다 — 애니메이션도 여기서 진행한다.
    /// 이 유닛이 지금 시점에서 쓰는 3D 모델 — 플레이어는 고른 종족의 모델이 먼저, 없으면 액터의 모델.
    fn model_of<'m>(
        &self,
        unit: Entity,
        actor: ActorId,
        models: &'m crate::models::ModelLibrary,
    ) -> Option<&'m crate::models::LoadedModel> {
        if unit == self.player
            && let Some((body, _)) = self.player_rig(models)
        {
            return Some(body);
        }
        let race = if unit == self.player { self.race } else { None };
        models.model_for(actor, race, self.view)
    }

    /// 플레이어의 3D 외형 (캐릭터 만들기에서 3D 템플릿을 골랐을 때) — 몸(애니메이션 뼈대)과 같은 관절 묶음으로
    /// 겹쳐 그릴 메쉬들 `(메쉬, 곱할 색)`: 몸(피부색) · 고른 파츠 · 입은 3D 장비.
    /// 3D 장비가 차지한 자리의 파츠(투구 → 머리, 갑옷 → 상의)는 빠진다 — 2D 종이 인형과 같은 규칙.
    /// 아직 올라가지 않았거나 횡스크롤이면 `None`.
    pub(crate) fn player_rig<'m>(
        &self,
        models: &'m crate::models::ModelLibrary,
    ) -> Option<(&'m crate::models::LoadedModel, Vec<Layer>)> {
        if self.view == ViewMode::Side {
            return None;
        }
        let look = self.look()?;
        if !crate::game_data::is_mesh_path(&look.body) {
            return None;
        }
        let body = models.path(&look.body)?;
        let gear: Vec<(EquipSlot, Vec<&str>)> = self
            .world()
            .unit(self.player)
            .map(|u| {
                u.inventory()
                    .worn()
                    .map(|(pos, item)| (pos.slot, self.data.item_meshes(item, self.race)))
                    .collect()
            })
            .unwrap_or_default();
        let covered = |slot: EquipSlot| gear.iter().any(|(s, m)| *s == slot && !m.is_empty());
        let mut out = vec![(body.mesh, look.skin)];
        for p in &look.parts {
            if p.slot.is_some_and(covered) {
                continue;
            }
            if let Some(m) = models.path(&p.sheet) {
                out.push((m.mesh, p.tint));
            }
        }
        for path in gear.iter().flat_map(|(_, paths)| paths) {
            if let Some(m) = models.path(path) {
                out.push((m.mesh, NO_TINT));
            }
        }
        Some((body, out))
    }

    /// 3D 모델 유닛의 동작을 한 tick 진행한다 — [`tick`](Self::tick) 바로 뒤에 부른다 (마지막 tick 의 신호를 쓴다).
    pub(crate) fn advance_models(&mut self, dt: Duration, models: &crate::models::ModelLibrary) {
        use crate::models::Signals;
        let world = self.auth.world();
        for (unit, label) in &self.labels {
            let Some(model) = self.model_of(*unit, label.actor, models) else {
                continue;
            };
            let Some(u) = world.unit(*unit) else {
                continue;
            };
            let cue = self.last_cues.get(unit).copied().unwrap_or_default();
            self.model_anims.entry(*unit).or_default().step(
                model,
                Signals {
                    alive: u.is_alive(),
                    moving: u.is_moving(),
                    attacked: cue.attacked,
                    hit: cue.hit,
                    died: cue.died,
                    cast: cue.cast,
                },
                dt,
            );
        }
    }

    pub(crate) fn tick(&mut self, dt: Duration, sprites: Option<&SpriteLibrary>) {
        // 기본 부활 — 시각이 되면 저장 지점(처음 선 자리, 이어 하기면 저장한 자리)에서 일으킨다.
        // 부활도 Intent 다: 단계 3 에서는 서버가 받아들일지 정한다.
        if let Some(at) = self.revive_at
            && self.world().now() >= at
        {
            self.revive_at = None;
            if let Some(u) = self.world().unit(self.player).filter(|u| !u.is_alive()) {
                let policy = self.data.revive();
                let intent = Intent::Revive {
                    unit: self.player,
                    at: u.spawn_pos(),
                    hp_per_mille: policy.hp_per_mille,
                    exp_loss_per_mille: policy.exp_loss_per_mille,
                    protect_ms: policy.protect_ms,
                };
                self.auth.submit(intent);
            }
        }
        for intent in self.follow_order() {
            self.auth.submit(intent);
        }
        let events = self.auth.tick(dt);
        let cues = AnimCue::collect(&events);
        self.last_cues.clone_from(&cues);
        for event in events {
            // 다른 레벨로 가는 텔레포트 (R4-2) — 레벨을 여는 것은 에디터의 일.
            if let Event::Traveled { unit, travel, pos } = event
                && unit == self.player
            {
                let level = travel
                    .checked_sub(PORTAL_TRAVEL_BASE)
                    .and_then(|i| self.portal_levels.get(usize::try_from(i).ok()?))
                    .map(String::as_str)
                    .or_else(|| self.data.travel_level(travel));
                match level {
                    Some(level) => self.travel = Some((level.to_owned(), pos)),
                    None => self
                        .alerts
                        .push(format!("텔레포트 목적지 {travel} 의 레벨을 모릅니다")),
                }
            }
            // 말을 걸면 거래 창이 열린다 (R4).
            if let Event::Interacted { unit, npc } = event
                && unit == self.player
            {
                self.trading = Some(npc);
                self.npc_page = NpcPage::Menu;
            }
            // 잊은 스킬은 단축키에서도 뺀다 (R3).
            if let Event::SkillForgotten { unit, skill } = event
                && unit == self.player
            {
                for slot in &mut self.hotbar {
                    if *slot == Some(skill) {
                        *slot = None;
                    }
                }
            }
            self.queue_sound(&event);
            self.spawn_fx(&event);
            self.on_event(event);
        }
        // 다 재생한 이펙트를 치운다 — 한 바퀴 길이는 시트가 안다 (FX)
        let now = self.world().now();
        let data = &self.data;
        self.effects.retain(now, |id| {
            let sheet = sprites?.sheet_at(&data.effect(id)?.sheet)?;
            let (frames, frame_time, _) = sheet.fx_clip();
            Some(frame_time * frames)
        });
        // 거래 창은 멀어지거나 상대·내가 쓰러지면 닫는다 (R4).
        if let Some(npc) = self.trading {
            let world = self.world();
            let near = match (world.unit(self.player), world.unit(npc)) {
                (Some(me), Some(n)) => {
                    me.is_alive()
                        && n.is_alive()
                        && me.pos().distance(n.pos()) <= world.interact_range() + 0.5
                }
                _ => false,
            };
            if !near {
                self.trading = None;
            }
        }
        // 깜빡임은 tick 으로 센다 — 렌더 프레임으로 세면 fps 에 따라 길이가 달라진다.
        self.hit_flash.retain(|_, left| {
            *left -= 1;
            *left > 0
        });
        for (unit, cue) in &cues {
            if cue.hit {
                self.hit_flash.insert(*unit, HIT_FLASH_TICKS);
            }
        }
        // 스크립트의 print 는 이벤트 기록으로, 오류는 상태 바로도 (그 스크립트는 꺼졌다).
        let lines = self
            .auth
            .script_host_mut()
            .map(|host| host.drain_log())
            .unwrap_or_default();
        for line in lines {
            if line.error {
                self.alerts
                    .push(format!("스크립트 오류 — {}", line.message));
            }
            self.note(line.message);
        }

        // 유닛마다 자기 액터 타입의 시트로 진행한다 — 시트마다 클립 길이가 다르다.
        let actors: Vec<(Entity, ActorId)> = self
            .labels
            .iter()
            .map(|(unit, label)| (*unit, label.actor))
            .collect();
        let world = self.auth.world();
        for (unit, actor) in actors {
            let Some(u) = world.unit(unit) else { continue };
            let west = self.facing_west.entry(unit).or_default();
            *west = side_facing_west(u.heading() - self.view.yaw(), *west);
            next_anim(
                self.animators.entry(unit).or_default(),
                sprites.map(|s| s.sheet_in(actor, self.view).anim()),
                UnitPose {
                    alive: u.is_alive(),
                    moving: u.is_moving(),
                },
                cues.get(&unit).copied().unwrap_or_default(),
                dt,
            );
        }
    }

    /// 주문을 이번 tick 의 Intent 로 바꾼다. 다가가기는 여기서 — 규칙(사거리·줍기 거리)은 월드에 묻는다.
    fn follow_order(&mut self) -> Vec<Intent> {
        let attack_skill = self.data.player_attack();
        let world = self.auth.world();
        let me = self.player;
        let Some(u) = world.unit(me).filter(|u| u.is_alive()) else {
            self.order = Order::Idle;
            return Vec::new();
        };

        let mut walk_to = None;
        let (goal, reach) = match self.order {
            Order::Idle => return Vec::new(),
            Order::Gather { at, stand } => {
                if world.gather_node(at).is_none() {
                    self.order = Order::Idle;
                    return Vec::new();
                }
                walk_to = Some(stand);
                let reach = world.reach() + world.tiles().tile_size() * 0.5;
                (world.tiles().tile_center(at), reach * 0.9)
            }
            Order::Attack { target, skill } => {
                let Some(t) = world.unit(target).filter(|t| t.is_alive()) else {
                    self.order = Order::Idle;
                    return Vec::new();
                };
                // 예약한 스킬이 있으면 그 스킬의 사거리까지 다가간다.
                let range = world
                    .skill(skill.unwrap_or(attack_skill))
                    .map_or(0.0, |s| s.range);
                (t.pos(), range)
            }
            Order::PickUp(item) => {
                let Some(g) = world.ground_item(item) else {
                    self.order = Order::Idle;
                    return Vec::new();
                };
                (g.pos, world.pickup_range())
            }
            Order::Talk(npc) => {
                let Some(n) = world.unit(npc).filter(|n| n.is_alive()) else {
                    self.order = Order::Idle;
                    return Vec::new();
                };
                // 거리 끝에서 멈추면 한 걸음 차이로 거절될 수 있어 조금 안쪽까지.
                (n.pos(), world.interact_range() * 0.8)
            }
        };

        // 횡스크롤 — 대상 바로 아래(위)까지 걸어왔는데도 닿지 않으면 다른 발판에 있는 것이다.
        // 클릭 주문은 길찾기가 없으므로(점프·사다리는 사람이 한다) 여기서 그만둔다.
        let out_of_reach = self.view.platformer()
            && self.chase_goal.is_some()
            && u.is_grounded()
            && !u.is_moving()
            && (u.pos().x - goal.x).abs() < 0.5
            && u.pos().distance(goal) > reach;
        if out_of_reach {
            self.order = Order::Idle;
            self.chase_goal = None;
            if self.log.len() == LOG_LINES {
                self.log.pop_front();
            }
            self.log.push_back(String::from(
                "닿지 않는 곳입니다 — 점프하거나 사다리로 올라가세요",
            ));
            return Vec::new();
        }

        let mut out = Vec::new();
        if u.pos().distance(goal) <= reach {
            if u.is_moving() {
                out.push(Intent::Stop { unit: me });
            }
            self.chase_goal = None;
            match self.order {
                Order::Attack { target, skill } => {
                    let skill = skill.unwrap_or(attack_skill);
                    if u.is_ready(skill, world.now()) {
                        out.push(Intent::Attack {
                            unit: me,
                            target,
                            skill,
                        });
                    }
                }
                Order::PickUp(item) => {
                    out.push(Intent::PickUp { unit: me, item });
                    self.order = Order::Idle;
                }
                Order::Talk(npc) => {
                    out.push(Intent::Interact { unit: me, npc });
                    self.order = Order::Idle;
                }
                Order::Gather { at, .. } => {
                    out.push(Intent::Gather { unit: me, at });
                    self.order = Order::Idle;
                }
                Order::Idle => {}
            }
        } else if self
            .chase_goal
            .is_none_or(|g| g.distance(goal) > REPATH_DISTANCE)
            || !u.is_moving()
        {
            // 설 자리에 닿았는데도 손이 닿지 않으면(높이·벽) 그만둔다 — 같은 자리로 끝없이 걷지 않게.
            if let Some(stand) = walk_to
                && u.pos().distance(stand) < 0.1
                && !u.is_moving()
            {
                self.order = Order::Idle;
                self.chase_goal = None;
                return out;
            }
            self.chase_goal = Some(goal);
            out.push(Intent::MoveTo {
                unit: me,
                target: walk_to.unwrap_or(goal),
            });
        }
        out
    }

    fn on_event(&mut self, event: Event) {
        // 포털·텔레포트로 옮겨졌으면 하던 주문을 버린다 — 옛 자리의 대상을 향해 되돌아 걷지 않게 (R6).
        if let Event::Teleported { unit, .. } | Event::Traveled { unit, .. } = event
            && unit == self.player
        {
            self.order = Order::Idle;
            self.chase_goal = None;
        }
        // 노리던 대상이 쓰러지면 그 tick 안에 주문을 끝낸다 — 다음 tick 까지 남겨 두면
        // 쓰러진 대상 쪽으로 한 걸음 더 내디딘다.
        if let Event::Died { unit, .. } = event
            && self.attack_target() == Some(unit)
        {
            self.order = Order::Idle;
            self.chase_goal = None;
        }
        // 리스폰 — 핸들이 새로 나왔다. 이름표를 옮기고, 옛 핸들에 걸린 재생기·깜빡임은 버린다
        // (새 유닛은 대기 동작부터). 플레이어였다면 조작 대상도 옮긴다.
        if let Event::Respawned { unit, replaces } = event {
            if let Some(label) = self.labels.remove(&replaces) {
                self.labels.insert(unit, label);
            }
            self.animators.remove(&replaces);
            self.model_anims.remove(&replaces);
            self.hit_flash.remove(&replaces);
            self.facing_west.remove(&replaces);
            if self.player == replaces {
                self.player = unit;
            }
        }
        // 스폰 규칙이 세운 유닛 — 액터 표의 이름·그림을 붙인다.
        if let Event::Spawned { unit, .. } = event
            && let Some(u) = self.world().unit(unit)
        {
            let actor = ActorId::new(u.def().actor.0);
            let label = Label {
                name: self.data.actor_type_name(u.def().actor),
                actor,
                tint: self.data.actor_look(actor).map_or(NO_TINT, ActorLook::tint),
                fallback: ItemKind::Monster.color(),
            };
            self.labels.insert(unit, label);
        }
        // 치운 시체 — 핸들이 무효다.
        if let Event::Despawned { unit } = event {
            self.labels.remove(&unit);
            self.animators.remove(&unit);
            self.model_anims.remove(&unit);
            self.hit_flash.remove(&unit);
            self.facing_west.remove(&unit);
            if self.attack_target() == Some(unit) {
                self.order = Order::Idle;
                self.chase_goal = None;
            }
        }
        // 예약한 스킬이 맞았으면 비운다 — 이후로는 기본 공격으로 이어 간다.
        if let Event::Damaged {
            attacker, skill, ..
        } = event
            && attacker == self.player
            && let Order::Attack { skill: queued, .. } = &mut self.order
            && *queued == Some(skill)
        {
            *queued = None;
        }
        let line = match event {
            Event::Damaged {
                attacker,
                target,
                skill,
                amount,
                remaining_hp,
            } => {
                // 기본 공격이 아니면 스킬 이름을 붙인다 — 단축키 스킬·스크립트 스킬이 기록에서 보이게.
                let basic = if attacker == self.player {
                    Some(self.data.player_attack())
                } else {
                    self.world()
                        .unit(attacker)
                        .and_then(|u| u.def().basic_attack)
                };
                let what = if basic == Some(skill) {
                    String::new()
                } else {
                    format!(" {}", self.data.skill_name(skill))
                };
                format!(
                    "{} →{what} {} {amount} 피해 (HP {remaining_hp})",
                    self.name(attacker),
                    self.name(target)
                )
            }
            Event::Died { unit, .. } if unit == self.player => {
                self.order = Order::Idle;
                self.chase_goal = None;
                if self.scripted_revive {
                    String::from(
                        "플레이어가 쓰러졌습니다 — 부활은 액터 스크립트(on_dead)가 정합니다",
                    )
                } else {
                    let delay = self.data.revive().delay;
                    self.revive_at = Some(self.world().now() + delay);
                    format!(
                        "플레이어가 쓰러졌습니다 — {:.1}초 뒤 저장 지점에서 일어납니다",
                        delay.as_secs_f32()
                    )
                }
            }
            Event::Died { unit, .. } => format!("{} 쓰러짐", self.name(unit)),
            Event::Revived {
                unit, hp, exp_lost, ..
            } => {
                let mut line = format!("{} 부활 — HP {hp}", self.name(unit));
                if exp_lost > 0 {
                    line.push_str(&format!(" · 경험치 -{exp_lost}"));
                }
                let now = self.world().now();
                if let Some(left) = self
                    .world()
                    .unit(unit)
                    .map(|u| u.protection_left(now))
                    .filter(|d| !d.is_zero())
                {
                    line.push_str(&format!(" · {:.1}초 보호", left.as_secs_f32()));
                }
                line
            }
            Event::Respawned { unit, .. } => format!("{} 다시 나타남", self.name(unit)),
            Event::ItemSpawned { stack, .. } => {
                format!(
                    "{} ×{} 떨어짐",
                    self.data.item_name(stack.item),
                    stack.count
                )
            }
            Event::PickedUp { stack, .. } => {
                format!("{} ×{} 획득", self.data.item_name(stack.item), stack.count)
            }
            Event::ExperienceGained {
                unit,
                amount,
                progress,
            } if unit == self.player => format!(
                "경험치 +{amount} (레벨 {} · {}/{})",
                progress.level(),
                progress.exp(),
                progress.exp_to_next()
            ),
            Event::LeveledUp { unit, level, .. } if unit == self.player => {
                format!("레벨 {level} 달성 — HP 가 가득 찼다")
            }
            Event::SkillLearned { unit, skill } if unit == self.player => format!(
                "스킬을 배웠다: {} — 스킬 목록에서 단축키에 놓으세요",
                self.data.skill_name(skill)
            ),
            Event::SkillForgotten { unit, skill } if unit == self.player => {
                format!("스킬을 잊었다: {}", self.data.skill_name(skill))
            }
            Event::Interacted { unit, npc } if unit == self.player => {
                format!("{} 에게 말을 걸었다", self.name(npc))
            }
            Event::Enhanced {
                unit,
                item,
                level,
                outcome,
            } if unit == self.player => {
                let name = self.data.item_name(item);
                match outcome {
                    nexus_sim::EnhanceOutcome::Success => format!("강화 성공! {name} +{level}"),
                    nexus_sim::EnhanceOutcome::Kept => {
                        format!("강화 실패 — {name} +{level} 그대로")
                    }
                    nexus_sim::EnhanceOutcome::Dropped => {
                        format!("강화 실패 — {name} 이(가) +{level} 로 내려갔다")
                    }
                    nexus_sim::EnhanceOutcome::Destroyed => {
                        format!("강화 실패 — {name} 이(가) 부서졌다")
                    }
                    nexus_sim::EnhanceOutcome::Protected => {
                        format!("강화 실패 — 보호 주문서가 {name} +{level} 을(를) 지켰다")
                    }
                }
            }
            Event::Enchanted {
                unit,
                item,
                enchant,
            } if unit == self.player => format!(
                "인챈트 — {} 에 {} 이(가) 깃들었다",
                self.data.item_name(item),
                self.data.enchant_name(enchant)
            ),
            Event::GearProc { unit, item, .. } if unit == self.player => {
                format!("{} 의 힘이 발동했다", self.data.item_name(item))
            }
            Event::Crafted { unit, item, count } if unit == self.player => {
                format!("만들었다: {} ×{count}", self.data.item_name(item))
            }
            Event::GatherStarted { unit, block, .. } if unit == self.player => {
                format!("{} 을(를) 캐는 중…", self.data.block_name(block))
            }
            Event::GatherInterrupted { unit } if unit == self.player => {
                String::from("채집을 그만뒀다 — 다 캘 때까지 움직이지 말 것")
            }
            Event::GatherGot { unit, item, count } if unit == self.player => {
                format!("채집: {} ×{count}", self.data.item_name(item))
            }
            Event::Teleported { unit, .. } if unit == self.player => String::from("순간이동했다"),
            Event::PortalBlocked { unit, portal } if unit == self.player => {
                // 던전의 나가는 문이면 무엇이 남았는지 말해 준다 (R6-2).
                let waits_clear = self
                    .world()
                    .portals()
                    .get(usize::from(portal))
                    .is_some_and(|p| mentions_cleared(&p.requires))
                    && !self.world().is_cleared();
                if waits_clear {
                    String::from("아직 나갈 수 없다 — 던전 목표를 먼저 채워야 한다")
                } else {
                    String::from("아직 들어갈 수 없다 — 입장 조건이 맞지 않는다")
                }
            }
            Event::ClearProgressed { objective, count } => {
                let goal = self
                    .world()
                    .clear_def()
                    .and_then(|d| d.objectives.get(usize::from(objective)))
                    .map(|o| self.goal_text(o, count).0)
                    .unwrap_or_default();
                format!("던전 목표 — {goal}")
            }
            Event::DungeonCleared => String::from("던전 클리어! — 보상을 받았다"),
            Event::BuffApplied { unit, buff } if unit == self.player => {
                format!("{} 효과를 받았다", self.data.buff_name(buff))
            }
            Event::BuffEnded { unit, buff } if unit == self.player => {
                format!("{} 효과가 끝났다", self.data.buff_name(buff))
            }
            Event::BuffTicked {
                unit,
                buff,
                hp_delta,
                remaining_hp,
            } if unit == self.player => {
                format!(
                    "{} {hp_delta:+} (HP {remaining_hp})",
                    self.data.buff_name(buff)
                )
            }
            Event::Traveled { unit, .. } if unit == self.player => {
                String::from("다른 곳으로 떠난다…")
            }
            Event::Deposited { unit, item, count } if unit == self.player => {
                format!("맡겼다: {} ×{count}", self.data.item_name(item))
            }
            Event::QuestAccepted { unit, quest } if unit == self.player => {
                format!("퀘스트를 받았다: {}", self.data.quest_title(quest))
            }
            Event::QuestStageDone { unit, quest, .. } if unit == self.player => {
                format!("{} — 다음 단계로", self.data.quest_title(quest))
            }
            Event::QuestReady { unit, quest } if unit == self.player => {
                format!("{} — 보고할 수 있다", self.data.quest_title(quest))
            }
            Event::QuestCompleted { unit, quest } if unit == self.player => {
                format!("퀘스트 완료: {}", self.data.quest_title(quest))
            }
            Event::QuestAbandoned { unit, quest } if unit == self.player => {
                format!("퀘스트를 포기했다: {}", self.data.quest_title(quest))
            }
            Event::Withdrew { unit, item, count } if unit == self.player => {
                format!("찾았다: {} ×{count}", self.data.item_name(item))
            }
            Event::Bought { unit, item, count } if unit == self.player => {
                format!("샀다: {} ×{count}", self.data.item_name(item))
            }
            Event::Sold { unit, item, count } if unit == self.player => {
                format!("팔았다: {} ×{count}", self.data.item_name(item))
            }
            Event::CurrencyChanged {
                unit,
                currency,
                delta,
                total,
            } if unit == self.player => {
                let name = self.data.currency_name(currency);
                format!("{name} {delta:+} ({name} {total})")
            }
            // 플레이어는 이름 없이 (포션·회복 스킬), 다른 유닛은 이름을 붙인다 (범위 회복).
            Event::Healed {
                unit,
                amount,
                remaining_hp,
            } if unit == self.player => format!("HP +{amount} (HP {remaining_hp})"),
            Event::Healed {
                unit,
                amount,
                remaining_hp,
            } => format!("{} HP +{amount} (HP {remaining_hp})", self.name(unit)),
            Event::ManaRestored {
                amount,
                remaining_mp,
                ..
            } => format!("MP +{amount} (MP {remaining_mp})"),
            Event::EquipmentChanged { unit, slot } => {
                let now = self
                    .world()
                    .unit(unit)
                    .and_then(|u| u.inventory().equipped(slot));
                match now {
                    Some(item) => format!("{} 장착", self.data.item_name(item)),
                    None => format!("{} 해제", self.slot_label(slot)),
                }
            }
            Event::Engaged { unit, target } => {
                format!(
                    "{} 이(가) {} 을(를) 노린다",
                    self.name(unit),
                    self.name(target)
                )
            }
            Event::Evading { unit } => format!("{} 추격 포기", self.name(unit)),
            Event::NightBegan => String::from("해가 졌다 — 밤이다"),
            Event::DayBegan => String::from("해가 떴다"),
            Event::BlockBroken { unit, block, .. } if unit == self.player => {
                format!("{} 을(를) 부쉈다", self.data.block_name(block))
            }
            Event::BlockBroken { unit, block, .. } => format!(
                "{} 이(가) {} 을(를) 부쉈다",
                self.name(unit),
                self.data.block_name(block)
            ),
            Event::BlockPlaced { unit, block, .. } if unit == self.player => format!(
                "{} 을(를) 놓았다 ({})",
                self.data.block_name(block),
                collision_name(self.collision)
            ),
            Event::WeatherChanged { weather } => {
                format!("날씨가 바뀌었다 — {}", self.data.weather_name(weather))
            }
            Event::Spawned { unit, .. }
                if self.world().unit(unit).is_some_and(|u| {
                    self.data
                        .field_bosses()
                        .iter()
                        .any(|(a, _, _)| *a == u.def().actor)
                }) =>
            {
                format!("{} 이(가) 나타났다!", self.name(unit))
            }
            Event::TraitDiscovered { unit, id } if unit == self.player => {
                format!("새 특성: {}", self.data.trait_look(id).0)
            }
            Event::TraitLeveled { unit, id, level } if unit == self.player => {
                format!("{} 특성 레벨 {level}", self.data.trait_look(id).0)
            }
            Event::FlagChanged {
                unit: Some(unit),
                flag,
                value: 1,
                ..
            } if unit == self.player
                && (crate::trigger_file::ACHIEVEMENT_FLAG_BASE + 1
                    ..=crate::trigger_file::ACHIEVEMENT_FLAG_BASE
                        + crate::trigger_file::MAX_ACHIEVEMENT)
                    .contains(&flag.0)
                && let Some((_, name, _)) = self
                    .data
                    .achievements()
                    .iter()
                    .find(|(id, _, _)| crate::trigger_file::achievement_flag(*id) == flag) =>
            {
                format!("업적 달성 — {name}")
            }
            Event::SkillsFused { unit, skill, .. } if unit == self.player => {
                format!("스킬 조합 — {} 을(를) 익혔다", self.data.skill_name(skill))
            }
            Event::SurvivalFailed => String::from("생존 실패 — 레벨을 다시 열어 도전하세요"),
            Event::SurvivalCleared => String::from("생존 성공! — 보상을 받았다"),
            Event::Blocked { unit } if unit == self.player => String::from("길이 막혔습니다"),
            Event::Rejected { intent, reason } if intent.unit() == self.player => {
                // 쿨타임은 주문이 계속 기다리면 되는 일이다. 그 밖의 거절은 주문을 끝낸다
                // — 그대로 두면 매 tick 같은 거절이 반복된다.
                if matches!(reason, Rejection::OnCooldown | Rejection::Stunned) {
                    return;
                }
                // 횡스크롤 키보드 조작(공중에서 점프·사다리 없는 데서 ↑)은 조용히 넘긴다 — 키를 누르고
                // 있는 동안 매 tick 기록이 쌓이지 않게. 하던 주문도 그대로 둔다.
                if matches!(
                    intent,
                    Intent::Walk { .. } | Intent::Jump { .. } | Intent::Climb { .. }
                ) {
                    return;
                }
                self.order = Order::Idle;
                self.chase_goal = None;
                format!("할 수 없음: {}", text::rejection(reason))
            }
            _ => return,
        };
        self.note(line);
    }

    fn note(&mut self, line: String) {
        if self.log.len() == LOG_LINES {
            self.log.pop_front();
        }
        self.log.push_back(line);
    }

    // ── 패널 ─────────────────────────────────────────────────────────────────

    /// 플레이어 가방 내용 — UI 가 그대로 그린다.
    pub(crate) fn bag_lines(&self, kind: BagKind) -> Vec<BagLine> {
        let Some(me) = self.world().unit(self.player) else {
            return Vec::new();
        };
        me.inventory()
            .bag(kind)
            .iter()
            .filter_map(|(slot, s)| {
                Some(BagLine {
                    slot: u16::try_from(slot).ok()?,
                    name: self.data.item_name(s.item),
                    count: s.count,
                })
            })
            .collect()
    }

    /// HUD 인벤토리 칸 — `(아이템 색, 개수)`, 소모품 가방 다음 장비 가방 (P5).
    ///
    /// HUD 는 글자 대신 색으로 아이템을 보여 준다 — 폰트에 한글이 없기 때문이다.
    pub(crate) fn hud_slots(&self) -> Vec<([f32; 4], u32)> {
        let Some(me) = self.world().unit(self.player) else {
            return Vec::new();
        };
        [BagKind::Consumable, BagKind::Equipment]
            .into_iter()
            .flat_map(|kind| {
                me.inventory()
                    .bag(kind)
                    .iter()
                    .map(|(_, s)| (self.data.item_color(s.item), s.count))
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// 소모품 가방 — `(아이템 번호, 개수)`, 칸 순서. UI 스크립트의 `item_count` 재료.
    pub(crate) fn consumable_counts(&self) -> Vec<(u32, u32)> {
        self.world().unit(self.player).map_or_else(Vec::new, |me| {
            me.inventory()
                .bag(BagKind::Consumable)
                .iter()
                .map(|(_, s)| (s.item.0, s.count))
                .collect()
        })
    }

    /// 그 소모품을 하나 쓴다 — 앞쪽 칸부터. 가방에 없으면 `false`.
    pub(crate) fn use_item_by_id(&mut self, item: u32) -> bool {
        let slot = self.world().unit(self.player).and_then(|me| {
            me.inventory()
                .bag(BagKind::Consumable)
                .iter()
                .find(|(_, s)| s.item.0 == item)
                .and_then(|(slot, _)| u16::try_from(slot).ok())
        });
        match slot {
            Some(slot) => {
                self.inventory(InventoryAction::Use(slot));
                true
            }
            None => false,
        }
    }

    /// 장착 칸마다 (칸, 칸 이름, 장착한 아이템 이름). 장신구 칸 수는 `rules.ron` 이 정한다.
    pub(crate) fn equipped_lines(&self) -> Vec<(EquipPos, String, Option<String>)> {
        let me = self.world().unit(self.player);
        self.world()
            .equip_positions()
            .into_iter()
            .map(|pos| {
                let item = me
                    .and_then(|u| u.inventory().equipped(pos))
                    .map(|i| self.data.item_name(i));
                (pos, self.slot_label(pos), item)
            })
            .collect()
    }

    /// 장착 칸의 화면 이름 — `반지 2`.
    fn slot_label(&self, pos: EquipPos) -> String {
        self.data.slot_label(pos, self.world().slot_count(pos.slot))
    }

    // ── 그리기 ───────────────────────────────────────────────────────────────

    /// 플레이 중에 바뀐 블록 칸 — 블록 색을 얹고, 부수는 중인 칸은 금(어두운 띠)으로.
    /// 배경 블록은 규칙상 빈 칸이라 타일 그림에 나오지 않으므로 여기서만 보인다.
    pub(crate) fn build_blocks(&self, camera: &Camera2d, px: f32, out: &mut Vec<RenderCommand>) {
        let world = self.world();
        let tiles = world.tiles();
        let size = tiles.tile_size();
        let (lo, hi) = camera.visible_bounds();
        let pad = Vec2::splat(size);
        let rect = |center: Vec2, sz: Vec2, bias: f32, color: [f32; 4]| RenderCommand::DrawRect {
            center,
            size: sz,
            rotation: 0.0,
            z: 0.0,
            depth_bias: bias,
            color,
            uv: UvRect::FULL,
            texture: TextureId::WHITE,
        };
        // 아이소는 막힌 블록을 상자로(`terrain::build_blocks_iso`), 발판은 높은 칸으로(`build_raised`) 그린다 —
        // 여기서는 땅에 깔리는 배경 블록만.
        let elevated = self.view.elevated();
        for (c, t) in world.tile_changes() {
            let center = tiles.tile_center(c);
            if center.cmplt(lo - pad).any() || center.cmpgt(hi + pad).any() || t.block.is_none() {
                continue;
            }
            if elevated && (!t.walkable || t.level >= 1) {
                continue;
            }
            let Some(mut color) = self.data.block_color(t.block) else {
                continue;
            };
            let (sz, at) = if !t.walkable {
                (Vec2::splat(size), center)
            } else if t.level >= 1 && !t.ramp {
                // 발판 — 위쪽 얇은 판.
                let h = size * 0.25;
                (
                    Vec2::new(size, h),
                    center + Vec2::new(0.0, (size - h) * 0.5),
                )
            } else {
                color[3] = 0.45;
                (Vec2::splat(size), center)
            };
            out.push(rect(at, sz, BIAS_ITEM - DEPTH_LAYER, color));
        }
        // 부수는 중 — 남은 만큼 어두운 띠가 칸을 덮는다. 아이소는 칸 윗면에 (`dig_marks`).
        if elevated {
            return;
        }
        let me = world.unit(self.player);
        if let Some(me) = me {
            let reach = world.reach() + size;
            let c0 = tiles.world_to_tile(me.pos() - Vec2::splat(reach));
            let c1 = tiles.world_to_tile(me.pos() + Vec2::splat(reach));
            for y in c0.y..=c1.y {
                for x in c0.x..=c1.x {
                    let c = nexus_sim::TileCoord::new(x, y);
                    if let Some((hits, needed)) = world.dig_progress(c) {
                        let k = hits as f32 / needed.max(1) as f32;
                        out.push(rect(
                            tiles.tile_center(c),
                            Vec2::new(size * k, (2.0 * px).max(size * 0.12)),
                            BIAS_ITEM,
                            [0.05, 0.03, 0.02, 0.85],
                        ));
                    }
                }
            }
        }
    }

    /// 아이소 — 처음과 달라진 **막힌 블록** 칸과 그 블록 색 (`terrain::build_blocks_iso` 가 상자로 그린다).
    pub(crate) fn iso_blocks(&self) -> Vec<(nexus_sim::TileCoord, [f32; 4])> {
        self.world()
            .tile_changes()
            .filter(|(_, t)| !t.walkable && !t.block.is_none())
            .filter_map(|(c, t)| Some((c, self.data.block_color(t.block)?)))
            .collect()
    }

    /// 플레이어 손이 닿는 범위에서 부수는 중인 칸과 진행도 (0~1).
    pub(crate) fn dig_marks(&self) -> Vec<(nexus_sim::TileCoord, f32)> {
        let world = self.world();
        let tiles = world.tiles();
        let Some(me) = world.unit(self.player) else {
            return Vec::new();
        };
        let reach = world.reach() + tiles.tile_size();
        let c0 = tiles.world_to_tile(me.pos() - Vec2::splat(reach));
        let c1 = tiles.world_to_tile(me.pos() + Vec2::splat(reach));
        let mut out = Vec::new();
        for y in c0.y..=c1.y {
            for x in c0.x..=c1.x {
                let c = nexus_sim::TileCoord::new(x, y);
                if let Some((hits, needed)) = world.dig_progress(c) {
                    out.push((c, hits as f32 / needed.max(1) as f32));
                }
            }
        }
        out
    }

    /// 지면 층 — 땅의 아이템, 이동 경로, 공격 대상 표시.
    pub(crate) fn build_ground(
        &self,
        camera: &Camera2d,
        alpha: f32,
        px: f32,
        out: &mut Vec<RenderCommand>,
    ) {
        let world = self.world();
        self.push_items(px, false, out);

        // 포털 (R6) — 들어갈 수 있으면 보라, 입장 조건이 맞지 않으면 회색.
        for p in world.portals() {
            let color = if world.check(&p.requires, self.player) {
                PORTAL_COLOR
            } else {
                PORTAL_LOCKED_COLOR
            };
            crate::push_ring(p.center, p.radius, 3.0 * px, BIAS_PATH, color, out);
            crate::push_ring(
                p.center,
                (p.radius - 4.0 * px).max(0.0),
                px,
                BIAS_PATH,
                color,
                out,
            );
        }
        self.build_ground_marks(camera, alpha, px, out);
    }

    /// 높은 칸(아이소 언덕) 위의 땅 아이템 — 오브젝트 층에서 그 높이로. 지면 층에 두면 언덕에 가린다.
    pub(crate) fn build_raised_items(&self, px: f32, out: &mut Vec<RenderCommand>) {
        if self.view.elevated() {
            self.push_items(px, true, out);
        }
    }

    /// 땅의 아이템 마름모 — `raised` 면 높은 칸 위의 것만, 아니면 나머지만.
    fn push_items(&self, px: f32, raised: bool, out: &mut Vec<RenderCommand>) {
        let world = self.world();
        for (_, g) in world.ground_items() {
            let z = self.ground_z(g.pos);
            if (z > 0.0) != raised {
                continue;
            }
            // 사라지기 전 마지막 몇 초는 깜빡인다 — 시뮬레이션 시계 기준이라 fps 와 무관하다.
            if let Some(left) = world.ground_item_time_left(g)
                && left < ITEM_BLINK_BEFORE
                && (left.as_millis() / ITEM_BLINK_MS) % 2 == 1
            {
                continue;
            }
            let size = (10.0 * px).max(0.4);
            let diamond = std::f32::consts::FRAC_PI_4;
            for (grow, bias, color) in [
                (2.0 * px, BIAS_ITEM, BAR_BACK),
                (
                    0.0,
                    BIAS_ITEM + DEPTH_LAYER,
                    self.data.item_color(g.stack.item),
                ),
            ] {
                out.push(RenderCommand::DrawRect {
                    center: g.pos,
                    size: Vec2::splat(size + grow),
                    rotation: diamond,
                    z,
                    depth_bias: bias,
                    color,
                    uv: UvRect::FULL,
                    texture: TextureId::WHITE,
                });
            }
        }
    }

    /// 경로 미리보기·공격 대상 표시 (지면).
    fn build_ground_marks(
        &self,
        camera: &Camera2d,
        alpha: f32,
        px: f32,
        out: &mut Vec<RenderCommand>,
    ) {
        let world = self.world();
        if let Some(me) = world.unit(self.player) {
            // 남은 경로 — 지금 그려지는 위치에서 시작한다.
            let mut from = me.render_pos(alpha);
            for to in me.waypoints() {
                crate::push_segment(from, to, 2.0 * px, BIAS_PATH, PATH_COLOR, out);
                from = to;
            }
        }

        if let Order::Attack { target, .. } = self.order
            && let Some(t) = world.unit(target)
        {
            let half = Vec2::splat((12.0 * px).max(0.5));
            let at = t.render_pos(alpha);
            crate::grid::build_outline(
                camera,
                at - half,
                at + half,
                2.0,
                BIAS_TARGET,
                TARGET_COLOR,
                out,
            );
        }
    }

    /// 발이 딛는 땅의 높이 (m) — 아이소는 칸 높이 레벨을 실제 높이로 그린다 (terrain.rs 「높이」).
    pub(crate) fn ground_z(&self, at: Vec2) -> f32 {
        if self.view.elevated() {
            crate::terrain::height_at(self.world().tiles(), at)
        } else {
            0.0
        }
    }

    /// 오브젝트 층 — 유닛 스프라이트.
    /// 발밑 둥근 그림자 (지면 층) — 살아 있는 유닛마다 부드러운 원 하나. 그림자 맵 없이 싸게
    /// 땅에 붙어 선 느낌을 준다(저사양). 횡스크롤은 정면 시점이라 그리지 않는다.
    pub(crate) fn build_shadows(
        &self,
        texture: nexus_render::TextureId,
        alpha: f32,
        out: &mut Vec<RenderCommand>,
    ) {
        if self.view.side_facing() {
            return;
        }
        for (_, u) in self.world().units() {
            if !u.is_alive() {
                continue;
            }
            let at = u.render_pos(alpha);
            let w = SHADOW_WIDTH;
            out.push(RenderCommand::DrawRect {
                center: at,
                size: Vec2::new(w, w * 0.62),
                rotation: 0.0,
                z: self.ground_z(at),
                depth_bias: BIAS_SHADOW,
                color: SHADOW_COLOR,
                uv: nexus_render::UvRect::FULL,
                texture,
            });
        }
    }

    pub(crate) fn build_objects(
        &self,
        alpha: f32,
        px: f32,
        sprites: &SpriteLibrary,
        models: &crate::models::ModelLibrary,
        joints: &mut Vec<nexus_core::Mat4>,
        out: &mut Vec<RenderCommand>,
    ) {
        let idle_animator = SpriteAnimator::default();
        let now = self.world().now();
        for (unit, u) in self.world().units() {
            // 부활 직후 보호 중이면 깜빡인다 — 스프라이트는 컷아웃이라 반투명 대신 껐다 켠다.
            if u.is_protected(now)
                && (u.protection_left(now).as_millis() / PROTECT_BLINK_MS) % 2 == 1
            {
                continue;
            }
            // 시체는 어떤 시트든 회색 — 명시한 색으로 넘겨 컬러 아트에도 곱해지게 한다.
            // 시체·피격 색은 파츠까지 함께 물든다.
            let effect = if !u.is_alive() {
                Some(CORPSE_TINT)
            } else if self.hit_flash.contains_key(&unit) {
                Some(HIT_TINT)
            } else {
                None
            };
            // 이 시점에 3D 모델이 있는 액터는 시트 대신 메쉬 — 월드 방향 그대로 돌린다 (카메라 yaw 무관).
            if let Some(model) = self.model_of(unit, self.actor_of(unit), models) {
                let at = u.render_pos(alpha);
                // 20Hz tick 사이를 alpha 만큼 앞당겨 매끄럽게
                let anim = self.model_anims.get(&unit).copied().unwrap_or_default();
                let first = model.push_pose(&anim, alpha * TICK_SECS, joints);
                let transform = model.transform(at.extend(self.ground_z(at)), u.heading());
                // 조립한 3D 외형이면 몸·파츠·장비를 같은 관절 묶음으로 겹쳐 그린다
                let meshes = match self.player_rig(models).filter(|_| unit == self.player) {
                    Some((_, meshes)) => meshes,
                    None => vec![(model.mesh, NO_TINT)],
                };
                // 고른 색(피부·머리·옷)은 물들이는 재질에만 — 피격·시체 색은 메쉬 전체에
                for (mesh, dye) in meshes {
                    out.push(RenderCommand::DrawMesh {
                        mesh,
                        transform,
                        tint: effect.unwrap_or(NO_TINT),
                        joints: first,
                        dye,
                    });
                }
                continue;
            }
            let (tint, fallback) = match (effect, self.labels.get(&unit)) {
                (Some(c), _) => (c, c),
                (None, Some(l)) => (l.tint, l.fallback),
                (None, None) => (NO_TINT, NO_TINT),
            };
            // 시트의 방향은 **화면 기준**이다(동 = 화면 오른쪽) — 돌아간 카메라면 yaw 만큼 뺀다.
            // 벨트스크롤은 왼쪽·오른쪽만 — 시트의 동(0)·서(π) 행을 쓴다.
            let heading = if !self.view.side_facing() {
                u.heading() - self.view.yaw()
            } else if self.facing_west.get(&unit).copied().unwrap_or(false) {
                std::f32::consts::PI
            } else {
                0.0
            };
            let look = Look {
                heading,
                tint,
                fallback,
            };
            let animator = self.animators.get(&unit).unwrap_or(&idle_animator);
            // 외형이 바뀌는 장비인지는 라이브러리가 안다 — 여기서는 입은 것만 넘긴다.
            let worn: Vec<(EquipSlot, ItemId)> = u
                .inventory()
                .worn()
                .map(|(pos, item)| (pos.slot, item))
                .collect();
            let (body, parts, skin) = self.body_and_parts(unit, &worn, effect, sprites);
            // 외형의 피부색은 몸에 곱하는 색이다 — 시체·피격 색이 있으면 그쪽이 이긴다.
            let look = match (effect, skin) {
                (None, Some(skin)) => Look { tint: skin, ..look },
                _ => look,
            };
            let at = u.render_pos(alpha);
            body.push(
                at.extend(self.ground_z(at)),
                look,
                &parts,
                animator,
                px,
                BIAS_SPRITE,
                out,
            );
        }
        // 날아가는 것 (T8) — 스킬에 `projectile_fx` 가 있으면 그 그림(아래 build_effects),
        // 없으면 허리 높이의 빛나는 네모. 두 tick 사이를 보간한다.
        for p in self.world().projectiles() {
            if self.data.skill_fx(p.skill()).projectile.is_some() {
                continue;
            }
            let at = p.prev_pos().lerp(p.pos(), alpha);
            let side = (8.0 * px).max(0.25);
            out.push(RenderCommand::DrawSprite {
                pos: at.extend(0.8 + self.ground_z(at)),
                size: Vec2::splat(side),
                anchor: nexus_render::SpriteAnchor::Center,
                depth_bias: BIAS_SPRITE,
                uv: nexus_render::UvRect::FULL,
                texture: nexus_render::TextureId::WHITE,
                tint: PROJECTILE_TINT,
            });
        }
        // 이펙트 (FX) — 다른 월드 그림을 다 낸 뒤에 (깊이를 쓰지 않는다)
        self.build_effects(alpha, sprites, out);
    }

    // ── 이펙트 (FX) ───────────────────────────────────────────────────────────

    /// 이벤트에 맞춰 이펙트를 띄운다 — 스킬 `cast_fx`·`area_fx`·`hit_fx` (`fx.rs` 머리말).
    fn spawn_fx(&mut self, event: &Event) {
        let now = self.world().now();
        match *event {
            Event::SkillUsed { unit, skill, at } => {
                let fx = self.data.skill_fx(skill);
                let world = self.world();
                let Some(u) = world.unit(unit) else { return };
                let from = u.pos();
                let toward = at - from;
                let heading = if toward.length_squared() > 1e-6 {
                    toward.y.atan2(toward.x)
                } else {
                    u.heading()
                };
                // 장판 크기 — 판정 원의 지름 (원이 아닌 스킬은 데이터의 size)
                let diameter = world
                    .effective_skill(unit, skill)
                    .and_then(|d| match d.area {
                        nexus_sim::Area::Circle { radius } => Some(radius * 2.0),
                        _ => None,
                    });
                if let Some(effect) = fx.cast {
                    self.effects.spawn(crate::fx::Active {
                        effect,
                        at: from,
                        unit: Some(unit),
                        heading,
                        diameter: None,
                        born: now,
                        turn: 0.0,
                    });
                }
                if let Some(effect) = fx.area {
                    let fit = self.data.effect(effect).is_some_and(|e| e.fit_area);
                    self.effects.spawn(crate::fx::Active {
                        effect,
                        at,
                        unit: None,
                        heading,
                        diameter: diameter.filter(|_| fit),
                        born: now,
                        turn: 0.0,
                    });
                }
            }
            Event::Damaged {
                attacker,
                target,
                skill,
                ..
            } => {
                let Some(effect) = self.data.skill_fx(skill).hit else {
                    return;
                };
                let world = self.world();
                let Some(t) = world.unit(target) else { return };
                let from = world.unit(attacker).map_or(t.pos(), nexus_sim::Unit::pos);
                let d = t.pos() - from;
                let heading = if d.length_squared() > 1e-6 {
                    d.y.atan2(d.x)
                } else {
                    t.heading()
                };
                let at = t.pos();
                self.effects.spawn(crate::fx::Active {
                    effect,
                    at,
                    unit: Some(target),
                    heading,
                    diameter: None,
                    born: now,
                    turn: 0.0,
                });
            }
            // 스킬 밖 이벤트 — 쓰러짐은 그 자리 바닥에, 레벨업·강화는 유닛을 따라간다.
            Event::Died { unit, .. }
            | Event::LeveledUp { unit, .. }
            | Event::Enhanced { unit, .. } => {
                let ev = self.data.event_fx();
                let (effect, follow) = match *event {
                    Event::Died { .. } => (ev.death, false),
                    Event::LeveledUp { .. } => (ev.level_up, true),
                    Event::Enhanced { outcome, .. } => (
                        if outcome == nexus_sim::EnhanceOutcome::Success {
                            ev.enhanced
                        } else {
                            ev.enhance_failed
                        },
                        true,
                    ),
                    _ => (None, false),
                };
                let Some(effect) = effect else { return };
                let Some(u) = self.world().unit(unit) else {
                    return;
                };
                let (at, heading) = (u.pos(), u.heading());
                self.effects.spawn(crate::fx::Active {
                    effect,
                    at,
                    unit: follow.then_some(unit),
                    heading,
                    diameter: None,
                    born: now,
                    turn: 0.0,
                });
            }
            _ => {}
        }
    }

    /// 이펙트를 그린다 (FX) — 이벤트 이펙트 · 투사체 그림 · 버프 오라.
    fn build_effects(&self, alpha: f32, sprites: &SpriteLibrary, out: &mut Vec<RenderCommand>) {
        let world = self.world();
        let now = world.now() + Duration::from_secs_f32(alpha * TICK_SECS);
        let yaw = self.view.yaw();
        let mut items = Vec::new();
        // 칸과 자리를 정해 한 장 넣는다 — 시트가 없거나 다 재생했으면 건너뛴다.
        let mut add = |id: u32,
                       age: Duration,
                       looping: bool,
                       at: Vec2,
                       heading: f32,
                       diameter: Option<f32>,
                       turn: f32| {
            let Some(def) = self.data.effect(id) else {
                return;
            };
            let Some(sheet) = sprites.sheet_at(&def.sheet) else {
                return;
            };
            // 이벤트 이펙트는 한 바퀴, 투사체·오라는 되풀이 (시트의 looping 과 무관)
            let (frames, frame_time, _) = sheet.fx_clip();
            let Some(frame) = crate::fx::frame_at(age, frames, frame_time, looping) else {
                return;
            };
            let (texture, uv) = sheet.fx_frame(heading - yaw, frame);
            let ground = self.ground_z(at);
            let (z, rotation) = match def.place {
                crate::game_data::FxPlace::Ground => {
                    (ground, if def.spin { turn } else { heading })
                }
                _ => (ground + def.mount.height() + def.lift, 0.0),
            };
            // 빛 — 한 번 재생이면 재생한 비율만큼 꺼진다
            let progress = (!looping)
                .then(|| age.as_secs_f32() / (frame_time.as_secs_f32() * frames as f32).max(1e-3));
            let light = crate::fx::light_at(def, at.extend(z), progress, frame);
            items.push(crate::fx::Draw {
                def,
                texture,
                uv,
                aspect: sheet.aspect(),
                pos: at.extend(z),
                rotation,
                diameter,
                light,
            });
        };
        // 이벤트 이펙트 — 한 바퀴. 따라가는 것은 유닛의 보간 자리로.
        for a in self.effects.iter() {
            let follow = self.data.effect(a.effect).is_some_and(|d| d.follow);
            let at = match a.unit.and_then(|u| world.unit(u)).filter(|_| follow) {
                Some(u) => u.render_pos(alpha),
                None => a.at,
            };
            add(
                a.effect,
                now.saturating_sub(a.born),
                false,
                at,
                a.heading,
                a.diameter,
                a.turn,
            );
        }
        // 투사체 그림 — 날아가는 쪽을 본다, 되풀이
        for p in world.projectiles() {
            let Some(id) = self.data.skill_fx(p.skill()).projectile else {
                continue;
            };
            let at = p.prev_pos().lerp(p.pos(), alpha);
            let d = p.pos() - p.prev_pos();
            let heading = if d.length_squared() > 1e-8 {
                d.y.atan2(d.x)
            } else {
                0.0
            };
            add(id, now, true, at, heading, None, 0.0);
        }
        // 버프 오라 — 걸려 있는 동안 되풀이
        for (_, u) in world.units().filter(|(_, u)| u.is_alive()) {
            for b in u.buffs() {
                if let Some(id) = self.data.buff_aura(b.id()) {
                    add(id, now, true, u.render_pos(alpha), u.heading(), None, 0.0);
                }
            }
        }
        crate::fx::draw(&items, out);
    }

    /// 이 유닛의 액터 타입. 모르면 기본값 — 내장 시트로 그려진다.
    fn actor_of(&self, unit: Entity) -> ActorId {
        self.labels.get(&unit).map_or(ActorId::DEFAULT, |l| l.actor)
    }

    /// 표시 층 — 살아 있는 유닛 머리 위 HP 막대.
    ///
    /// 막대는 **빌보드**(흰 텍스처 스프라이트)다 — 화면을 향해 서므로 쿼터뷰에서도 눌리지 않는다.
    /// 막대가 뜨는 높이는 **유닛이 쓰는 시트**의 스프라이트 높이다 — 종류마다 칸 크기가 다르다.
    pub(crate) fn build_overlay(
        &self,
        alpha: f32,
        px: f32,
        sprites: Option<&SpriteLibrary>,
        models: &crate::models::ModelLibrary,
        out: &mut Vec<RenderCommand>,
    ) {
        const WIDTH_PX: f32 = 30.0;
        const HEIGHT_PX: f32 = 4.0;
        const GAP_PX: f32 = 6.0;
        /// 시트가 없을 때(로드 실패) 쓰는 머리 높이 (m).
        const NO_SHEET_HEIGHT: f32 = 1.5;

        for (unit, u) in self.world().units().filter(|(_, u)| u.is_alive()) {
            let height = match self.model_of(unit, self.actor_of(unit), models) {
                Some(m) => m.height,
                None => sprites.map_or(NO_SHEET_HEIGHT, |s| {
                    self.body_and_parts(unit, &[], None, s).0.height(px)
                }),
            };
            let at = u.render_pos(alpha);
            let above = height + GAP_PX * px + self.ground_z(at);
            let ratio = u.hp() as f32 / u.max_hp() as f32;
            let full = WIDTH_PX * px;
            let color = if ratio <= 0.3 { BAR_HP_LOW } else { BAR_HP };

            push_bar(
                Vec3::new(at.x, at.y, above),
                full + 2.0 * px,
                (HEIGHT_PX + 2.0) * px,
                0.0,
                BAR_BACK,
                out,
            );
            // 채움은 왼쪽 정렬 — 가운데에서 모자란 만큼 왼쪽으로 민다 (카메라 right 가 +X).
            let fill = full * ratio;
            let shift = (full - fill) * 0.5;
            push_bar(
                Vec3::new(at.x - shift, at.y, above),
                fill,
                HEIGHT_PX * px,
                DEPTH_LAYER,
                color,
                out,
            );
            // 채집 진행 — HP 막대 위에 노란 막대 (플레이어만)
            if unit == self.player
                && let Some((_, progress)) = self.gathering()
            {
                let above = above + (HEIGHT_PX + 4.0) * px;
                push_bar(
                    Vec3::new(at.x, at.y, above),
                    full + 2.0 * px,
                    (HEIGHT_PX + 2.0) * px,
                    0.0,
                    BAR_BACK,
                    out,
                );
                let fill = full * progress;
                push_bar(
                    Vec3::new(at.x - (full - fill) * 0.5, at.y, above),
                    fill,
                    HEIGHT_PX * px,
                    DEPTH_LAYER,
                    BAR_GATHER,
                    out,
                );
            }
        }
    }
}

/// 채집 진행 막대 색.
const BAR_GATHER: [f32; 4] = [0.95, 0.78, 0.25, 1.0];

/// 흰 텍스처 빌보드 하나 — 막대의 한 층.
fn push_bar(
    center: Vec3,
    width: f32,
    height: f32,
    bias: f32,
    color: [f32; 4],
    out: &mut Vec<RenderCommand>,
) {
    if width <= 0.0 {
        return;
    }
    out.push(RenderCommand::DrawSprite {
        pos: center,
        size: Vec2::new(width, height),
        anchor: SpriteAnchor::Center,
        depth_bias: BIAS_BAR + bias,
        uv: UvRect::FULL,
        texture: TextureId::WHITE,
        tint: color,
    });
}

/// 인벤토리 패널이 보여 줄 한 줄.
#[derive(Clone, Debug)]
pub(crate) struct BagLine {
    pub(crate) slot: u16,
    pub(crate) name: String,
    pub(crate) count: u32,
}

/// 화면 문구 — 데이터가 아니라 UI 의 일부라 코드에 둔다.
/// 한 tick 동안 유닛에게 일어난 일 중 **동작을 바꾸는 것** — 전투 이벤트에서 모은다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct AnimCue {
    /// 공격이 맞았다 (때린 쪽).
    attacked: bool,
    /// 공격에 맞았다.
    hit: bool,
    died: bool,
    /// 스킬을 발동했다 (시전 동작 — 같은 tick 에 피해를 주었으면 공격 동작이 이긴다).
    cast: bool,
}

impl AnimCue {
    fn collect(events: &[Event]) -> HashMap<Entity, Self> {
        let mut cues: HashMap<Entity, Self> = HashMap::new();
        for event in events {
            match *event {
                Event::Damaged {
                    attacker, target, ..
                } => {
                    cues.entry(attacker).or_default().attacked = true;
                    cues.entry(target).or_default().hit = true;
                }
                Event::Died { unit, .. } => cues.entry(unit).or_default().died = true,
                Event::SkillUsed { unit, .. } => cues.entry(unit).or_default().cast = true,
                _ => {}
            }
        }
        cues
    }
}

/// 동작을 고르는 데 필요한 유닛 상태.
#[derive(Clone, Copy, Debug)]
struct UnitPose {
    alive: bool,
    moving: bool,
}

/// 유닛 하나의 재생기를 한 tick 진행한다.
///
/// 우선순위: **사망 > 공격 > 피격 > 걷기·대기.** 공격·피격·사망은 한 번짜리 동작이라 끝날 때까지
/// 걷기·대기로 덮지 않는다. 다만 **시트에 그 클립이 있을 때만** 들어간다 — 없는 클립은 대기로
/// 대체되는데(`clip_or_fallback`), 대기는 루프라 끝나지 않아 유닛이 그 자리에 얼어붙는다.
/// 피격 그림이 없는 시트는 대신 붉게 깜빡인다 ([`HIT_TINT`]).
///
/// 시트가 없으면(`None` — 시험이나 로드 실패) 상태만 바꾸고 진행하지 않는다.
fn next_anim(
    animator: &mut SpriteAnimator,
    sheet: Option<&SpriteSheet>,
    pose: UnitPose,
    cue: AnimCue,
    dt: Duration,
) {
    let has = |state| sheet.is_some_and(|s| s.clip(state).is_some());
    if !pose.alive {
        if cue.died && has(AnimState::Die) {
            animator.play(AnimState::Die);
        }
        // 사망 동작이 없으면 시체는 쓰러진 순간의 프레임에 멈춘다.
        if animator.state() != AnimState::Die {
            return;
        }
    } else {
        if cue.attacked && has(AnimState::Attack) {
            // 연속 공격은 처음부터 다시 — 같은 상태여도 리셋한다.
            animator.play(AnimState::Attack);
        } else if cue.cast && has(AnimState::Cast) {
            animator.play(AnimState::Cast);
        } else if cue.hit && has(AnimState::Hit) && animator.state() != AnimState::Attack {
            // 휘두르는 중에 맞아도 공격 동작은 끊지 않는다.
            animator.play(AnimState::Hit);
        }
        let busy = matches!(
            animator.state(),
            AnimState::Attack | AnimState::Cast | AnimState::Hit
        ) && !animator.finished();
        if !busy {
            animator.set_state(if pose.moving {
                AnimState::Walk
            } else {
                AnimState::Idle
            });
        }
    }
    if let Some(sheet) = sheet {
        animator.advance(sheet, dt);
    }
}

mod text {
    use nexus_sim::Rejection;

    pub(super) fn rejection(reason: Rejection) -> &'static str {
        match reason {
            Rejection::UnknownEntity | Rejection::UnknownItem => "대상이 없습니다",
            Rejection::NoPath => "갈 수 없는 곳입니다",
            Rejection::NotPlatformer => "횡스크롤 존에서만 됩니다",
            Rejection::NotOnGround => "공중에서는 뛸 수 없습니다",
            Rejection::NoLadder => "잡을 사다리가 없습니다",
            Rejection::Immobile => "움직일 수 없습니다",
            Rejection::Dead => "쓰러진 상태입니다",
            Rejection::TargetDead => "대상이 이미 쓰러졌습니다",
            Rejection::UnknownSkill => "모르는 스킬입니다",
            Rejection::OnCooldown => "아직 쓸 수 없습니다",
            Rejection::NotEnoughMp => "MP 가 부족합니다",
            Rejection::OutOfRange => "너무 멉니다",
            Rejection::InvalidTarget => "그 대상은 고를 수 없습니다",
            Rejection::Invulnerable => "공격할 수 없는 대상입니다",
            Rejection::Friendly => "우호 대상입니다",
            Rejection::EmptySlot => "빈 칸입니다",
            Rejection::NeedsAim => "겨눌 곳을 골라야 하는 스킬입니다",
            Rejection::NoEquipSlot => "그 장신구를 낄 칸이 없습니다",
            Rejection::InventoryFull => "가방이 가득 찼습니다",
            Rejection::NotUsable => "쓸 수 없는 아이템입니다",
            Rejection::NotDead => "쓰러진 상태가 아닙니다",
            Rejection::ClassRestricted => "이 직업은 쓸 수 없는 장비입니다",
            Rejection::SkillNotLearned => "배우지 않은 스킬입니다",
            Rejection::SkillKnown => "이미 가진 스킬입니다",
            Rejection::Stunned => "기절해 움직일 수 없습니다",
            Rejection::Silenced => "침묵 중에는 스킬을 쓸 수 없습니다",
            Rejection::SkillRequirement => "배울 수 없는 스킬입니다 (직업·조건)",
            Rejection::NoService => "그런 일은 하지 않는 NPC 입니다",
            Rejection::NotEnoughCurrency => "돈이 모자랍니다",
            Rejection::NotSellable => "그 상점은 이 물건을 사지 않습니다",
            Rejection::MissingMaterials => "재료가 모자랍니다",
            Rejection::RequirementNotMet => "조건이 맞지 않습니다",
            Rejection::QuestUnavailable => "받을 수 없는 퀘스트입니다",
            Rejection::QuestNotReady => "아직 보고할 수 없습니다",
            Rejection::NotBreakable => "부술 수 없는 칸입니다",
            Rejection::NotGatherable => "캘 것이 없는 칸입니다",
            Rejection::MaxEnhance => "더 강화할 수 없습니다",
            Rejection::NotEnchantable => "그 장비에는 바를 수 없는 인챈트입니다",
            Rejection::Depleted => "다 캐 갔다 — 다시 자랄 때까지 기다려야 한다",
            Rejection::NeedTool(_) => "도구가 없다 — 이걸 캐려면 맞는 도구를 지녀야 한다",
            Rejection::NotBuilt => "자연 지형은 부술 수 없습니다",
            Rejection::Occupied => "그 칸은 비어 있지 않습니다",
            Rejection::MissingSkills => "재료 스킬이 모자랍니다",
        }
    }
}

/// 저장 데이터를 스폰한 플레이어에 얹는다 (P3).
///
/// **수치는 되살리지 않는다** — HP·MP 상한·공격력은 `rules.ron` 의 지금 값에서 다시 계산된다.
/// 데이터에서 사라진 아이템은 조용히 버린다 (규칙이 바뀌었다고 이어 하기가 막히면 곤란하다).
fn restore(world: &mut SimWorld, player: Entity, save: &SaveData) {
    world.set_progress(player, Progress::new(save.level, save.exp));
    // 특성 — 데이터에서 사라진 특성은 sim 이 버린다.
    for &(id, state) in &save.traits {
        world.set_trait(player, id, state);
    }
    use crate::save_file::GearSlot;
    let extra_of = |at: GearSlot| {
        save.gear
            .iter()
            .find(|(g, _)| *g == at)
            .map(|(_, x)| *x)
            .unwrap_or_default()
    };
    for &(slot, item, count) in &save.bags {
        // 강화·인챈트는 장비 가방 칸에만 붙는다
        let extra = match world.item_def(item).map(nexus_sim::ItemDef::bag) {
            Some(BagKind::Equipment) => extra_of(GearSlot::Bag(slot)),
            _ => nexus_sim::ItemExtra::default(),
        };
        world.place_item(player, slot, ItemStack { item, count, extra });
    }
    for (i, &item) in save.equipped.iter().enumerate() {
        let extra = extra_of(GearSlot::Worn(u16::try_from(i).unwrap_or(u16::MAX)));
        // 장신구 칸을 줄였으면 남는 것은 장비 가방으로 — 이어 하기에서 아이템을 잃지 않게.
        if !world.force_equip_gear(player, item, extra) {
            let free = world.unit(player).and_then(|u| {
                (0..nexus_sim::BAG_SLOTS)
                    .find(|&i| u.inventory().bag(BagKind::Equipment).get(i).is_none())
            });
            if let Some(slot) = free.and_then(|i| u16::try_from(i).ok()) {
                world.place_item(
                    player,
                    slot,
                    ItemStack {
                        item,
                        count: 1,
                        extra,
                    },
                );
            }
        }
    }
    // 위치는 같은 존일 때만 남아 있다 — 다른 존이면 스폰 지점 그대로다.
    if let Some(pos) = save.pos {
        world.set_position(player, pos);
    }
    world.set_hp(player, save.hp);
    if let Some(mp) = save.mp {
        world.set_mp(player, mp);
    }
    for &(flag, value) in &save.flags {
        world.set_unit_flag(player, flag, value);
    }
    for &(flag, value) in &save.world_flags {
        world.set_world_flag(flag, value);
    }
    // 퀘스트 기록 (R5).
    for (quest, active, completed) in &save.quests {
        world.set_quest(player, *quest, active.clone(), *completed);
    }
    // 창고 (R4-2) — 칸 번호 그대로.
    for &(slot, item, count) in &save.storage {
        let extra = extra_of(GearSlot::Storage(slot));
        world.place_in_storage(player, slot, ItemStack { item, count, extra });
    }
    // 지갑 (R4) — 재화가 생기기 전의 저장이면 시작 재화를 그대로 둔다.
    if let Some(wallet) = &save.wallet {
        for &(currency, amount) in wallet {
            world.set_currency(player, currency, amount);
        }
    }
}
#[cfg(test)]
mod tests {
    use nexus_sim::ItemId;

    use super::*;

    const DT: Duration = Duration::from_millis(50);

    fn session() -> PlaySession {
        PlaySession::start(
            &Scene::server_default(),
            Camera2d::default(),
            GameData::embedded(),
            PlayOptions::default(),
        )
        .unwrap()
    }

    fn find(s: &PlaySession, name: &str) -> Entity {
        s.labels
            .iter()
            .find(|(_, l)| l.name == name)
            .map(|(e, _)| *e)
            .unwrap()
    }

    #[test]
    fn scene_becomes_one_player_and_all_npcs_and_monsters() {
        let s = session();
        // 기본 씬: 플레이어 스폰 2 · NPC 2 · 몬스터 1 → 플레이어 1명 + 3
        assert_eq!(s.world().unit_count(), 4);
        assert_eq!(s.name(s.player()), "플레이어");
        let me = s.world().unit(s.player()).unwrap();
        assert_eq!(me.pos(), Vec2::ZERO, "첫 플레이어 스폰에 선다");
        assert_eq!(
            me.inventory()
                .bag(BagKind::Consumable)
                .count_of(ItemId(501)),
            3
        );
    }

    #[test]
    fn starting_does_not_touch_the_scene() {
        let scene = Scene::server_default();
        let before = scene.items.clone();
        let mut s = PlaySession::start(
            &scene,
            Camera2d::default(),
            GameData::embedded(),
            PlayOptions::default(),
        )
        .unwrap();
        s.click(Vec2::new(5.0, 0.0), 0.01);
        for _ in 0..40 {
            s.tick(DT, None);
        }
        assert_eq!(scene.items, before);
    }

    #[test]
    fn a_scripted_goblin_spots_the_player_and_charges() {
        // P2: 행동은 전부 data/scripts/goblin.rhai 가 정한다 (AI 는 Passive).
        let mut scene = Scene::server_default();
        let slime = scene.items.iter_mut().find(|i| i.name == "슬라임").unwrap();
        slime.actor = ActorId::new(102);
        slime.pos = Vec2::new(6.0, 0.0);
        let mut s = PlaySession::start(
            &scene,
            Camera2d::default(),
            GameData::embedded(),
            PlayOptions::default(),
        )
        .unwrap();
        let goblin = find(&s, "슬라임");
        let full = s.world().unit(s.player()).unwrap().hp();

        for _ in 0..80 {
            s.tick(DT, None);
        }
        assert!(
            s.log().any(|l| l == "scripts/goblin.rhai: 적 발견 — 돌진!"),
            "{:?}",
            s.log
        );
        let me = s.world().unit(s.player()).unwrap();
        assert!(me.hp() < full, "고블린이 물었어야 한다");
        assert!(s.world().unit(goblin).unwrap().pos().distance(me.pos()) <= 1.5);
        assert!(s.take_alerts().is_empty());
    }

    // ── 이어 하기 (P3) ──────────────────────────────────────────────────────

    #[test]
    fn the_chosen_player_spawn_is_the_one_that_walks() {
        // P3-1: 여러 플레이어 스폰 중 고른 마커에서 시작한다.
        let scene = Scene::server_default();
        let spawns: Vec<_> = scene
            .items
            .iter()
            .filter(|i| i.kind == ItemKind::PlayerSpawn)
            .collect();
        assert!(spawns.len() >= 2, "시험 전제: 플레이어 스폰이 둘 이상");
        let (second, at) = (spawns[1].entity, spawns[1].pos);

        let s = PlaySession::start(
            &scene,
            Camera2d::default(),
            GameData::embedded(),
            PlayOptions {
                look: None,
                spawn: Some(second),
                save: None,
                class: None,
                race: None,
                faction: None,
                links: Default::default(),
            },
        )
        .unwrap();
        assert_eq!(s.world().unit(s.player()).unwrap().pos(), at);
        // 스폰 지점은 여전히 하나만 유닛이 된다.
        assert_eq!(s.world().unit_count(), 4);
    }

    #[test]
    fn a_saved_character_comes_back_with_level_items_and_place() {
        let mut s = session();
        // 슬라임을 잡아 경험치를 얻고, 떨어진 것을 줍는다.
        let slime = find(&s, "슬라임");
        s.click(s.world().unit(slime).unwrap().pos(), 0.01);
        for _ in 0..900 {
            s.tick(DT, None);
            // 쓰러지면 멈춘다 — 더 돌리면 리스폰해서(10초) 옛 핸들이 사라진다.
            if !s.world().unit(slime).unwrap().is_alive() {
                break;
            }
        }
        assert!(!s.world().unit(slime).unwrap().is_alive(), "{:?}", s.log);
        let before = s.world().unit(s.player()).unwrap().progress();
        assert!(
            before.level() >= 1 && before.exp() > 0,
            "경험치를 받았어야 한다"
        );

        let save = s.save_data(String::from("zones/sample.zone.ron"));
        assert_eq!((save.level, save.exp), (before.level(), before.exp()));
        assert!(!save.bags.is_empty(), "시작 소지품이 저장에 담긴다");

        // 같은 존에서 이어 하기 — 레벨·소지품·위치가 그대로다.
        let again = PlaySession::start(
            &Scene::server_default(),
            Camera2d::default(),
            GameData::embedded(),
            PlayOptions {
                look: None,
                spawn: None,
                save: Some(save.clone()),
                class: None,
                race: None,
                faction: None,
                links: Default::default(),
            },
        )
        .unwrap();
        let me = again.world().unit(again.player()).unwrap();
        assert_eq!(me.progress(), before);
        assert_eq!(me.pos(), save.pos.unwrap(), "저장한 자리에서 이어 한다");
        assert_eq!(me.hp(), save.hp);
        assert_eq!(
            me.inventory()
                .bag(BagKind::Consumable)
                .count_of(ItemId(501)),
            save.bags
                .iter()
                .filter(|(_, item, _)| *item == ItemId(501))
                .map(|(_, _, n)| n)
                .sum::<u32>()
        );
    }

    // ── 부활 ─────────────────────────────────────────────────────────────────

    fn start_with(data: GameData) -> PlaySession {
        PlaySession::start(
            &Scene::server_default(),
            Camera2d::default(),
            data,
            PlayOptions::default(),
        )
        .unwrap()
    }

    /// 슬라임을 플레이어 옆으로 옮기고 HP 를 1 로 — 한 번 물리면 쓰러진다. 쓰러질 때까지 돌린다.
    fn knock_out(s: &mut PlaySession) {
        let me = s.player();
        let slime = find(s, "슬라임");
        let at = s.world().unit(me).unwrap().pos() + Vec2::new(1.0, 0.0);
        s.auth.world_mut().set_position(slime, at);
        s.auth.world_mut().set_hp(me, 1);
        for _ in 0..200 {
            s.tick(DT, None);
            if !s.world().unit(me).unwrap().is_alive() {
                return;
            }
        }
        panic!("쓰러지지 않았다: {:?}", s.log);
    }

    #[test]
    fn the_player_gets_up_at_the_save_point_after_the_default_delay() {
        // rules.ron: revive (delay_ms: 3000, hp_percent: 100, exp_loss_percent: 0).
        let mut s = session();
        let me = s.player();
        let save_point = s.world().unit(me).unwrap().spawn_pos();
        knock_out(&mut s);
        assert_eq!(
            last_log(&s),
            "플레이어가 쓰러졌습니다 — 3.0초 뒤 저장 지점에서 일어납니다"
        );
        // 쓰러져 있는 동안 화면 값 — 어둡게 덮기와 남은 초 (`{revive}`).
        let v = crate::screen::Values::from_play(&s, false).unwrap();
        assert!(v.down);
        assert!(
            v.revive_in.is_some_and(|t| (2.9..=3.0).contains(&t)),
            "{v:?}"
        );
        for _ in 0..55 {
            s.tick(DT, None);
        }
        assert!(
            !s.world().unit(me).unwrap().is_alive(),
            "3초 전에는 쓰러져 있다"
        );
        for _ in 0..10 {
            s.tick(DT, None);
        }
        let u = s.world().unit(me).expect("같은 핸들 — 리스폰이 아니다");
        assert!(u.is_alive());
        assert_eq!(u.pos(), save_point);
        assert!(
            s.log.iter().any(|l| l.starts_with("플레이어 부활 — HP")),
            "{:?}",
            s.log
        );
        // 소지품은 그대로 — 새 유닛이 아니다.
        assert!(!s.bag_lines(BagKind::Consumable).is_empty());
        // 일어난 뒤 3초 보호 (protect_ms) — 화면 값도 "쓰러짐" 이 풀린다.
        assert!(u.is_protected(s.world().now()));
        assert!(s.log.iter().any(|l| l.ends_with("초 보호")), "{:?}", s.log);
        let v = crate::screen::Values::from_play(&s, false).unwrap();
        assert!(!v.down && v.revive_in.is_none());
    }

    #[test]
    fn the_default_revive_takes_its_numbers_from_the_rules() {
        let rules = GameData::embedded_rules().replacen(
            "revive: (delay_ms: 3000, hp_percent: 100, exp_loss_percent: 0, protect_ms: 3000)",
            "revive: (delay_ms: 500, hp_percent: 25, exp_loss_percent: 50)",
            1,
        );
        assert_ne!(rules, GameData::embedded_rules(), "시험 전제");
        let mut s = start_with(GameData::parse_with_scripts(&rules, &[]).unwrap());
        let me = s.player();
        s.auth.world_mut().set_progress(me, Progress::new(1, 80));
        knock_out(&mut s);
        for _ in 0..15 {
            s.tick(DT, None);
        }
        let u = s.world().unit(me).unwrap();
        assert!(u.is_alive(), "0.5초 뒤");
        assert_eq!(u.progress().exp(), 40, "경험치 절반");
        assert!(
            s.log.iter().any(|l| l.contains("경험치 -40")),
            "{:?}",
            s.log
        );
    }

    #[test]
    fn an_on_dead_script_replaces_the_default_revive() {
        // 플레이어 액터에 스크립트를 붙인다 — 1초 뒤 쓰러진 그 자리에서 HP 30% 로.
        const HERO: &str = r#"
            fn on_death(me, killer) { this.down = 0.0; }
            fn on_dead(me, dt) {
                this.down += dt;
                if this.down >= 1.0 { revive(me, me.x, me.y, 30); }
            }
        "#;
        let rules = GameData::embedded_rules().replacen(
            "            skills: [5, 6, 7, 8],\n",
            "            skills: [5, 6, 7, 8],\n            script: Some(\"scripts/hero.rhai\"),\n",
            1,
        );
        assert_ne!(rules, GameData::embedded_rules(), "시험 전제");
        let data = GameData::parse_with_scripts(&rules, &[("scripts/hero.rhai", HERO)]).unwrap();
        let mut s = start_with(data);
        let me = s.player();
        assert!(s.scripted_revive);
        knock_out(&mut s);
        let fell_at = s.world().unit(me).unwrap().pos();
        assert!(
            last_log(&s).contains("액터 스크립트(on_dead)"),
            "{}",
            last_log(&s)
        );
        assert_eq!(s.revive_at, None, "기본 부활은 예약하지 않는다");
        for _ in 0..30 {
            s.tick(DT, None);
        }
        let u = s.world().unit(me).unwrap();
        assert!(u.is_alive(), "{:?}", s.log);
        assert_eq!(u.pos(), fell_at, "그 자리에서");
        assert!(
            u.hp() <= u.max_hp() * 3 / 10,
            "HP 30% (그 뒤 맞았을 수도 있다)"
        );
    }

    // ── 리스폰 ───────────────────────────────────────────────────────────────

    #[test]
    fn a_slain_slime_respawns_at_its_marker_with_its_name() {
        // rules.ron: 슬라임 respawn_ms 10000.
        let mut s = session();
        let slime = find(&s, "슬라임");
        let spawn = s.world().unit(slime).unwrap().pos();
        s.click(spawn, 0.01);
        for _ in 0..900 {
            s.tick(DT, None);
            if !s.world().unit(slime).unwrap().is_alive() {
                break;
            }
        }
        assert!(!s.world().unit(slime).unwrap().is_alive(), "{:?}", s.log);
        // 플레이어를 멀리 치워 둔다 — 되살아난 슬라임이 곧바로 덤벼 죽지 않게.
        let me = s.player();
        s.auth.world_mut().set_position(me, Vec2::new(-30.0, 30.0));

        // 쓰러진 tick 의 시작 시각부터 10초 = 그 뒤 199 tick 째.
        for _ in 0..198 {
            s.tick(DT, None);
        }
        assert!(s.world().unit(slime).is_some(), "10초 전에는 시체로 남는다");
        s.tick(DT, None);
        assert!(s.world().unit(slime).is_none(), "시체는 치워졌다");
        let again = find(&s, "슬라임");
        let u = s.world().unit(again).unwrap();
        assert!(u.is_alive() && u.hp() == u.max_hp());
        assert_eq!(u.pos(), spawn, "마커 자리");
        assert!(
            s.log.iter().any(|l| l == "슬라임 다시 나타남"),
            "{:?}",
            s.log
        );
    }

    // ── 단축키 스킬 ──────────────────────────────────────────────────────────

    const SMASH: SkillId = SkillId(5);

    fn last_log(s: &PlaySession) -> String {
        s.log.back().cloned().unwrap_or_default()
    }

    /// 쓰는 방식마다 다르게 (K2) — 직선·장판은 겨눈 뒤 클릭으로, 즉발은 바로. 같은 키는 겨누기를 그만둔다.
    #[test]
    fn shift_smart_cast_fires_a_ground_skill_at_the_cursor_without_aiming() {
        let mut s = session();
        let me = s.player();
        let at = s.world().unit(me).unwrap().pos();
        s.cursor = Some(at + Vec2::new(3.0, 0.0));
        // 6번 = 대지 균열 (장판) — 겨누지 않고 바로 커서 자리에
        s.use_skill_now(6);
        assert_eq!(s.aiming(), None);
        s.tick(DT, None);
        assert!(
            s.world()
                .unit(me)
                .unwrap()
                .cooldown_left(SkillId(15), s.world().now())
                > Duration::ZERO,
            "바로 발동해 쿨타임"
        );
    }

    #[test]
    fn ground_skills_aim_first_and_instant_buffs_fire_at_once() {
        let mut s = session();
        let me = s.player();
        let at = s.world().unit(me).unwrap().pos();
        // 7번 = 수호의 외침 (즉발) — 겨누지 않고 바로 자신에게 수호
        s.use_skill(7);
        assert_eq!(s.aiming(), None);
        s.tick(DT, None);
        assert!(
            s.world().unit(me).unwrap().has_buff(nexus_sim::BuffId(2)),
            "수호"
        );
        // 6번 = 대지 균열 (장판) — 겨누는 중, 같은 키면 그만
        s.use_skill(6);
        assert_eq!(s.aiming(), Some(SkillId(15)));
        s.use_skill(6);
        assert_eq!(s.aiming(), None);
        // 5번 = 바람 칼날 (직선) — 겨눈 뒤 클릭하면 곧게 날아간다 (이동하지 않는다)
        s.use_skill(5);
        assert_eq!(s.aiming(), Some(SkillId(14)));
        s.click(at + Vec2::new(5.0, 0.0), 0.05);
        assert_eq!(s.aiming(), None, "클릭이 발동");
        s.tick(DT, None);
        assert!(
            !s.world().projectiles().is_empty() || last_log(&s).contains("발동"),
            "{:?}",
            s.log
        );
        assert!(
            s.world()
                .unit(me)
                .unwrap()
                .cooldown_left(SkillId(14), s.world().now())
                > Duration::ZERO,
            "쓴 스킬은 쿨타임"
        );
        // 장판은 사거리 밖을 눌러도 끝까지 당겨 발동한다
        s.use_skill(6);
        s.click(at + Vec2::new(50.0, 0.0), 0.05);
        s.tick(DT, None);
        assert!(
            s.world()
                .unit(me)
                .unwrap()
                .cooldown_left(SkillId(15), s.world().now())
                > Duration::ZERO
        );
    }

    /// 스킬이 발동하면 데이터의 이펙트가 뜬다 (FX) — 시전(cast)은 시전자에게, 장판(area)은 겨눈 곳에
    /// 판정 원 크기로. 시뮬레이션은 이펙트를 모르고 화면이 이벤트로 띄운다.
    #[test]
    fn level_up_death_and_enhance_spawn_their_event_effects() {
        let mut s = session();
        let me = s.player();
        let ev = s.data.event_fx();
        s.spawn_fx(&Event::LeveledUp {
            unit: me,
            from: 1,
            level: 2,
        });
        s.spawn_fx(&Event::Died {
            unit: me,
            killer: me,
        });
        let got: Vec<_> = s.effects.iter().map(|a| (a.effect, a.unit)).collect();
        assert_eq!(
            got,
            vec![(ev.level_up.unwrap(), Some(me)), (ev.death.unwrap(), None)],
            "레벨업은 따라가고 쓰러짐은 그 자리에"
        );
    }

    #[test]
    fn a_fired_skill_spawns_its_effects_from_the_data() {
        let mut s = session();
        let me = s.player();
        let at = s.world().unit(me).unwrap().pos();
        // 7번 = 수호의 외침 — cast_fx 6, 시전자에게 붙는다
        s.use_skill(7);
        s.tick(DT, None);
        let cast: Vec<_> = s.effects.iter().copied().collect();
        assert_eq!(cast.len(), 1, "{cast:?}");
        assert_eq!((cast[0].effect, cast[0].unit), (6, Some(me)));
        // 6번 = 대지 균열 — area_fx 4 가 겨눈 땅에, fit_area 라 지름 = 판정 원(반지름 2m)
        s.use_skill(6);
        let spot = at + Vec2::new(3.0, 0.0);
        s.click(spot, 0.05);
        s.tick(DT, None);
        let area = s
            .effects
            .iter()
            .find(|a| a.effect == 4)
            .copied()
            .expect("장판");
        assert_eq!(area.unit, None);
        assert!(area.at.distance(spot) < 1e-3);
        assert_eq!(area.diameter, Some(4.0));
        // 시트를 모르는 채로 2초가 지나면 치운다
        for _ in 0..50 {
            s.tick(DT, None);
        }
        assert_eq!(s.effects.iter().count(), 0);
    }

    #[test]
    fn the_hotbar_comes_from_the_controlled_actor() {
        let s = session();
        assert_eq!(
            s.hotbar[..7],
            [
                Some(SkillId(5)),
                Some(SkillId(6)),
                Some(SkillId(7)),
                Some(SkillId(8)),
                Some(SkillId(14)),
                Some(SkillId(15)),
                Some(SkillId(16))
            ],
            "rules.ron: classes.1.skills (시작 스킬이 처음 단축키에 차례로)"
        );
        assert_eq!(s.hotbar.len(), HOTBAR_SLOTS);
        let slots = s.skill_slots();
        assert_eq!(slots.len(), 7);
        assert!(slots.iter().all(|x| x.usable && x.cooldown == 0.0));
    }

    #[test]
    fn a_heal_skill_key_mends_the_player_and_keeps_the_current_order() {
        // rules.ron: 단축키 4 = 치유 (#8, 회복 60, MP 15).
        let mut s = session();
        let me = s.player();
        s.auth.world_mut().set_hp(me, 100);
        let slime = find(&s, "슬라임");
        s.order = Order::Attack {
            target: slime,
            skill: None,
        };
        s.use_skill(4);
        assert_eq!(last_log(&s), "치유 → 자신");
        assert!(
            matches!(s.order, Order::Attack { target, skill: None } if target == slime),
            "하던 주문은 그대로"
        );
        s.tick(DT, None);
        let u = s.world().unit(me).unwrap();
        assert_eq!((u.hp(), u.mp()), (160, 45));
        assert!(s.log.iter().any(|l| l == "HP +60 (HP 160)"), "{:?}", s.log);
    }

    #[test]
    fn a_skill_key_casts_once_on_the_target_then_basic_attacks_resume() {
        let mut s = session();
        let slime = find(&s, "슬라임");
        s.click(s.world().unit(slime).unwrap().pos(), 0.01);
        s.use_skill(1);
        assert_eq!(
            s.order,
            Order::Attack {
                target: slime,
                skill: Some(SMASH)
            }
        );
        let mut cast = false;
        for _ in 0..400 {
            s.tick(DT, None);
            if s.log.iter().any(|l| l.contains("강베기 슬라임")) {
                cast = true;
                break;
            }
        }
        assert!(cast, "{:?}", s.log);
        assert_eq!(
            s.order,
            Order::Attack {
                target: slime,
                skill: None
            },
            "한 번 맞으면 기본 공격으로"
        );
        let me = s.world().unit(s.player()).unwrap();
        assert!(me.mp() < 60, "MP 15 를 썼다 (지금 {})", me.mp());
        assert!(s.skill_slots()[0].cooldown > 0.0, "칸에 쿨타임이 보인다");

        // 쿨타임 중에 다시 누르면 이유를 알리고 주문은 그대로.
        s.use_skill(1);
        assert!(
            last_log(&s).contains("아직 쓸 수 없습니다"),
            "{}",
            last_log(&s)
        );
        assert_eq!(s.attack_target(), Some(slime));
    }

    #[test]
    fn a_skill_key_without_a_target_picks_the_nearest_enemy() {
        let mut s = session();
        let slime = find(&s, "슬라임");
        let near = s.world().unit(slime).unwrap().pos() + Vec2::new(3.0, 0.0);
        let me = s.player();
        s.auth.world_mut().set_position(me, near);
        s.use_skill(2);
        assert_eq!(s.attack_target(), Some(slime), "{:?}", s.log);
        assert_eq!(last_log(&s), "돌 던지기 → 슬라임");

        // 아무도 없으면 알린다.
        let mut far = session();
        let me = far.player();
        far.auth
            .world_mut()
            .set_position(me, Vec2::new(-30.0, 30.0));
        far.use_skill(2);
        assert!(
            last_log(&far).contains("주변에 적이 없습니다"),
            "{:?}",
            far.log
        );
    }

    #[test]
    fn short_mp_and_empty_keys_are_reported_at_once() {
        let mut s = session();
        let me = s.player();
        s.auth.world_mut().set_mp(me, 3);
        let slime = find(&s, "슬라임");
        s.click(s.world().unit(slime).unwrap().pos(), 0.01);
        s.use_skill(1);
        assert_eq!(last_log(&s), "강베기: MP 가 부족합니다 (3/15)");
        assert!(!s.skill_slots()[0].usable, "칸이 흐려진다");
        assert_eq!(
            s.order,
            Order::Attack {
                target: slime,
                skill: None
            },
            "하던 주문은 그대로"
        );
        s.use_skill(9);
        assert_eq!(last_log(&s), "단축키 9 에 스킬이 없습니다");
    }

    // ── 전투 동작 ────────────────────────────────────────────────────────────

    /// 공격 그림은 있고 사망 그림은 없는 시트 (내장 그림의 칸을 빌려 쓴다 — 재생 규칙만 본다).
    const PLAYER_SHEET: &str = "(version: 1, cell: (32, 48), directions: 4, clips: [
        (state: Idle, row: 0, frames: 4, frame_ms: 250, looping: true),
        (state: Walk, row: 4, frames: 4, frame_ms: 150, looping: true),
        (state: Attack, row: 0, frames: 4, frame_ms: 90, looping: false),
    ])";
    /// 사망 그림만 있고 공격·피격 그림은 없는 시트.
    const SLIME_SHEET: &str = "(version: 1, cell: (32, 48), directions: 4, clips: [
        (state: Idle, row: 0, frames: 4, frame_ms: 250, looping: true),
        (state: Walk, row: 4, frames: 4, frame_ms: 150, looping: true),
        (state: Die, row: 0, frames: 3, frame_ms: 150, looping: false),
    ])";
    const STANDING: UnitPose = UnitPose {
        alive: true,
        moving: false,
    };
    const WALKING: UnitPose = UnitPose {
        alive: true,
        moving: true,
    };
    const DEAD: UnitPose = UnitPose {
        alive: false,
        moving: false,
    };
    const NONE: AnimCue = AnimCue {
        attacked: false,
        hit: false,
        died: false,
        cast: false,
    };
    const ATTACKED: AnimCue = AnimCue {
        attacked: true,
        ..NONE
    };

    #[test]
    fn an_attack_plays_once_then_walking_resumes() {
        // 플레이어 시트의 공격 = 4프레임 × 90ms = 360ms → 8 tick 째에 끝난다.
        let sheet = crate::sprites::sheet_for_test(PLAYER_SHEET);
        let mut a = SpriteAnimator::default();
        next_anim(&mut a, Some(&sheet), WALKING, ATTACKED, DT);
        assert_eq!(a.state(), AnimState::Attack, "걷는 중이어도 휘두른다");
        for _ in 0..6 {
            next_anim(&mut a, Some(&sheet), WALKING, NONE, DT);
            assert_eq!(
                a.state(),
                AnimState::Attack,
                "끝날 때까지 걷기로 덮지 않는다"
            );
        }
        assert_eq!(a.frame(), 3, "마지막 프레임까지 보여 준다");
        next_anim(&mut a, Some(&sheet), WALKING, NONE, DT); // 400ms — 끝
        next_anim(&mut a, Some(&sheet), WALKING, NONE, DT);
        assert_eq!(a.state(), AnimState::Walk);
    }

    #[test]
    fn a_second_hit_restarts_the_swing() {
        let sheet = crate::sprites::sheet_for_test(PLAYER_SHEET);
        let mut a = SpriteAnimator::default();
        next_anim(&mut a, Some(&sheet), STANDING, ATTACKED, DT);
        for _ in 0..4 {
            next_anim(&mut a, Some(&sheet), STANDING, NONE, DT);
        }
        assert!(a.frame() > 0);
        next_anim(&mut a, Some(&sheet), STANDING, ATTACKED, DT);
        assert_eq!((a.state(), a.frame()), (AnimState::Attack, 0));
    }

    #[test]
    fn a_missing_clip_is_never_entered() {
        // 슬라임 시트에는 공격·피격 그림이 없다 — 들어가면 대기(루프)로 대체되어 끝나지 않는다.
        let sheet = crate::sprites::sheet_for_test(SLIME_SHEET);
        let mut a = SpriteAnimator::default();
        let both = AnimCue {
            attacked: true,
            hit: true,
            died: false,
            cast: false,
        };
        next_anim(&mut a, Some(&sheet), WALKING, both, DT);
        assert_eq!(a.state(), AnimState::Walk);
    }

    #[test]
    fn death_plays_its_clip_and_stays_on_the_last_frame() {
        let sheet = crate::sprites::sheet_for_test(SLIME_SHEET);
        let mut a = SpriteAnimator::default();
        let died = AnimCue { died: true, ..NONE };
        next_anim(&mut a, Some(&sheet), DEAD, died, DT);
        assert_eq!(a.state(), AnimState::Die);
        for _ in 0..40 {
            next_anim(&mut a, Some(&sheet), DEAD, NONE, DT);
        }
        assert_eq!(
            (a.state(), a.frame(), a.finished()),
            (AnimState::Die, 2, true)
        );

        // 사망 그림이 없는 시트는 쓰러진 순간의 프레임에 멈춘다 — 대기로 돌아가지 않는다.
        let player = crate::sprites::sheet_for_test(PLAYER_SHEET);
        let mut b = SpriteAnimator::default();
        next_anim(&mut b, Some(&player), WALKING, NONE, DT * 3);
        let frozen = (b.state(), b.frame());
        for _ in 0..10 {
            next_anim(&mut b, Some(&player), DEAD, died, DT);
        }
        assert_eq!((b.state(), b.frame()), frozen);
    }

    #[test]
    fn hits_flash_for_a_few_ticks_in_play() {
        // 슬라임을 끝까지 잡는 판 — 맞은 쪽이 깜빡이고, 깜빡임은 tick 으로 끝난다.
        let mut s = session();
        let slime = find(&s, "슬라임");
        s.click(s.world().unit(slime).unwrap().pos(), 0.01);
        let mut flashed = false;
        for _ in 0..900 {
            s.tick(DT, None);
            flashed |= s.hit_flash.contains_key(&slime);
            if !s.world().unit(slime).unwrap().is_alive() {
                break;
            }
        }
        assert!(flashed, "맞은 슬라임이 깜빡였어야 한다");
        assert!(!s.world().unit(slime).unwrap().is_alive(), "{:?}", s.log);
        for _ in 0..HIT_FLASH_TICKS {
            s.tick(DT, None);
        }
        assert!(
            !s.hit_flash.contains_key(&slime),
            "더 맞지 않으면 깜빡임은 tick 으로 끝난다"
        );
    }

    #[test]
    fn the_player_has_mp_that_a_blue_potion_restores_and_a_save_keeps() {
        const BLUE_POTION: ItemId = ItemId(502);
        let mut s = session();
        let me = s.player();
        let u = s.world().unit(me).unwrap();
        assert_eq!((u.mp(), u.max_mp()), (60, 60), "rules.ron: max_mp 60");
        let slot = u
            .inventory()
            .bag(BagKind::Consumable)
            .iter()
            .find(|(_, st)| st.item == BLUE_POTION)
            .map(|(slot, _)| u16::try_from(slot).unwrap())
            .expect("시작 소지품에 파란 포션");

        s.auth.world_mut().set_mp(me, 5);
        s.inventory(InventoryAction::Use(slot));
        s.tick(DT, None);
        // 5 + 40. 초당 2 회복은 50ms 로는 아직 1 이 되지 않는다.
        assert_eq!(s.world().unit(me).unwrap().mp(), 45);
        assert!(s.log.iter().any(|l| l == "MP +40 (MP 45)"), "{:?}", s.log);

        let save = s.save_data(String::new());
        assert_eq!(save.mp, Some(45));
        let s = PlaySession::start(
            &Scene::server_default(),
            Camera2d::default(),
            GameData::embedded(),
            PlayOptions {
                look: None,
                spawn: None,
                save: Some(save),
                class: None,
                race: None,
                faction: None,
                links: Default::default(),
            },
        )
        .unwrap();
        assert_eq!(s.world().unit(s.player()).unwrap().mp(), 45, "이어 하기");
    }

    #[test]
    fn continuing_in_another_zone_keeps_the_character_but_not_the_place() {
        let mut save = session().save_data(String::from("zones/other.zone.ron"));
        save.level = 4;
        save.hp = 7;
        save.pos = None; // 편집기가 다른 존이라 지운 상태
        let s = PlaySession::start(
            &Scene::server_default(),
            Camera2d::default(),
            GameData::embedded(),
            PlayOptions {
                look: None,
                spawn: None,
                save: Some(save),
                class: None,
                race: None,
                faction: None,
                links: Default::default(),
            },
        )
        .unwrap();
        let me = s.world().unit(s.player()).unwrap();
        assert_eq!(me.progress().level(), 4);
        assert_eq!(me.hp(), 7);
        assert_eq!(me.pos(), Vec2::ZERO, "스폰 지점에서 시작한다");
        // 레벨 4 = 성장치 ×3 (rules.ron: HP +40/레벨).
        assert_eq!(me.max_hp(), 200 + 40 * 3);
    }

    #[test]
    fn the_slime_hunt_trigger_rewards_the_fifth_kill_and_the_flags_are_saved() {
        // rules.ron 트리거 1·2 (R1): 플래그 1 = 슬라임 처치 수, 다섯 마리째에 포션 3개·플래그 2.
        use nexus_sim::FlagId;
        const RED_POTION: ItemId = ItemId(501);
        let mut save = session().save_data(String::new());
        save.flags = vec![(FlagId(1), 4)];
        save.world_flags = vec![(FlagId(40), 9)];
        let mut s = PlaySession::start(
            &Scene::server_default(),
            Camera2d::default(),
            GameData::embedded(),
            PlayOptions {
                look: None,
                spawn: None,
                save: Some(save),
                class: None,
                race: None,
                faction: None,
                links: Default::default(),
            },
        )
        .unwrap();
        let me = s.player();
        let potions = |s: &PlaySession| {
            let u = s.world().unit(me).unwrap();
            u.inventory().bag(BagKind::Consumable).count_of(RED_POTION)
        };
        let before = potions(&s);
        let slime = find(&s, "슬라임");
        s.click(s.world().unit(slime).unwrap().pos(), 0.01);
        for _ in 0..900 {
            s.tick(DT, None);
            if !s.world().unit(slime).unwrap().is_alive() {
                break;
            }
        }
        assert!(!s.world().unit(slime).unwrap().is_alive(), "{:?}", s.log);
        let u = s.world().unit(me).unwrap();
        assert_eq!((u.flag(FlagId(1)), u.flag(FlagId(2))), (5, 1));
        assert_eq!(potions(&s), before + 3, "보상 포션");

        let again = s.save_data(String::new());
        // 20001 = 업적 1(첫 사냥) 달성 표시.
        assert_eq!(
            again.flags,
            [(FlagId(1), 5), (FlagId(2), 1), (FlagId(20_001), 1)]
        );
        assert_eq!(
            again.world_flags,
            [(FlagId(40), 9)],
            "월드 플래그도 이어진다"
        );
    }

    #[test]
    fn achievements_are_granted_once_to_the_player_and_listed() {
        // rules.ron 업적 1(첫 사냥, 10골드)·2(슬라임 10마리째, 200골드 + 수호 물약 2).
        use nexus_sim::{CurrencyId, FlagId};
        const GUARD: ItemId = ItemId(504);
        let mut save = session().save_data(String::new());
        save.flags = vec![(FlagId(1), 9)];
        let mut s = PlaySession::start(
            &Scene::server_default(),
            Camera2d::default(),
            GameData::embedded(),
            PlayOptions {
                look: None,
                spawn: None,
                save: Some(save),
                class: None,
                race: None,
                faction: None,
                links: Default::default(),
            },
        )
        .unwrap();
        let me = s.player();
        assert!(s.achievement_lines().iter().all(|(_, _, done)| !done));
        let gold = |s: &PlaySession| s.world().unit(me).unwrap().wallet().get(CurrencyId(1));
        let guards = |s: &PlaySession| {
            let u = s.world().unit(me).unwrap();
            u.inventory().bag(BagKind::Consumable).count_of(GUARD)
        };
        let (gold0, guards0) = (gold(&s), guards(&s));
        let slime = find(&s, "슬라임");
        s.click(s.world().unit(slime).unwrap().pos(), 0.01);
        for _ in 0..900 {
            s.tick(DT, None);
            if !s.world().unit(slime).unwrap().is_alive() {
                break;
            }
        }
        assert!(!s.world().unit(slime).unwrap().is_alive(), "{:?}", s.log);
        // 열 마리째 — 트리거 1 이 센 플래그를 같은 tick 의 업적 2 가 본다.
        let u = s.world().unit(me).unwrap();
        assert_eq!((u.flag(FlagId(20_001)), u.flag(FlagId(20_002))), (1, 1));
        let bounty = 15;
        assert_eq!(gold(&s), gold0 + bounty + 10 + 200, "처치 보상 + 업적 1·2");
        assert_eq!(guards(&s), guards0 + 2);
        assert!(
            s.log
                .iter()
                .any(|l| l.contains("업적 달성 — 슬라임 학살자")),
            "{:?}",
            s.log
        );
        let done: Vec<String> = s
            .achievement_lines()
            .into_iter()
            .filter(|(_, _, d)| *d)
            .map(|(n, _, _)| n)
            .collect();
        assert_eq!(done, ["첫 사냥", "슬라임 학살자"]);

        // 한 번만 — 되살아난 슬라임을 다시 잡아도 업적 보상은 다시 나오지 않는다.
        let alive_slime = |s: &PlaySession| {
            s.world()
                .units()
                .find(|(_, u)| u.is_alive() && u.def().actor.0 == 100)
                .map(|(e, _)| e)
        };
        for _ in 0..600 {
            if alive_slime(&s).is_some() {
                break;
            }
            s.tick(DT, None);
        }
        let slime = alive_slime(&s).expect("리스폰");
        let gold1 = gold(&s);
        s.click(s.world().unit(slime).unwrap().pos(), 0.01);
        for _ in 0..900 {
            s.tick(DT, None);
            if !s.world().unit(slime).unwrap().is_alive() {
                break;
            }
        }
        assert!(!s.world().unit(slime).unwrap().is_alive(), "{:?}", s.log);
        assert_eq!(gold(&s), gold1 + bounty, "업적 보상은 다시 없다");
    }

    #[test]
    fn items_that_no_longer_exist_are_dropped_instead_of_blocking_play() {
        let mut save = session().save_data(String::new());
        // 시작 소지품이 앞 칸을 쓰므로 비어 있는 먼 칸에 둔다
        save.bags.push((100, ItemId(9_999), 1));
        save.equipped.push(ItemId(9_998));
        let s = PlaySession::start(
            &Scene::server_default(),
            Camera2d::default(),
            GameData::embedded(),
            PlayOptions {
                look: None,
                spawn: None,
                save: Some(save),
                class: None,
                race: None,
                faction: None,
                links: Default::default(),
            },
        )
        .expect("없는 아이템 때문에 플레이가 막히면 안 된다");
        let inv = s.world().unit(s.player()).unwrap().inventory();
        assert_eq!(inv.bag(BagKind::Equipment).get(100), None);
    }

    #[test]
    fn marker_overrides_reach_the_spawned_unit() {
        // P1-4: 같은 타입이라도 이 마커의 슬라임만 HP 가 다르다. 나머지 수치는 타입 그대로.
        let mut scene = Scene::server_default();
        let slime = scene.items.iter_mut().find(|i| i.name == "슬라임").unwrap();
        slime.overrides.max_hp = Some(333);
        let s = PlaySession::start(
            &scene,
            Camera2d::default(),
            GameData::embedded(),
            PlayOptions::default(),
        )
        .unwrap();
        let plain = PlaySession::start(
            &Scene::server_default(),
            Camera2d::default(),
            GameData::embedded(),
            PlayOptions::default(),
        )
        .unwrap();

        let unit = s.world().unit(find(&s, "슬라임")).unwrap();
        let base = plain.world().unit(find(&plain, "슬라임")).unwrap();
        assert_eq!((unit.hp(), unit.def().max_hp), (333, 333));
        assert_eq!(unit.def().attack, base.def().attack);
        assert_ne!(base.def().max_hp, 333);
    }

    #[test]
    fn a_spawn_area_raises_a_scattered_pack_that_respawns_in_place() {
        let mut scene = Scene::server_default();
        let slime = scene.items.iter_mut().find(|i| i.name == "슬라임").unwrap();
        slime.spawn = crate::scene::SpawnArea {
            count: 3,
            radius: 2.0,
        };
        let center = slime.pos;
        let s = PlaySession::start(
            &scene,
            Camera2d::default(),
            GameData::embedded(),
            PlayOptions::default(),
        )
        .unwrap();
        let pack: Vec<Vec2> = s
            .world()
            .units()
            .filter(|(e, _)| s.labels[e].name == "슬라임")
            .map(|(_, u)| u.spawn_pos())
            .collect();
        assert_eq!(pack.len(), 3, "마커 하나에 세 마리");
        for (i, p) in pack.iter().enumerate() {
            assert!(p.distance(center) <= 2.0 + 1e-3, "{i}: 반경 밖");
            for q in &pack[i + 1..] {
                assert!(p.distance(*q) > 0.1, "같은 자리에 겹쳤다");
            }
        }
    }

    #[test]
    fn no_player_spawn_means_no_play() {
        let mut scene = Scene::server_default();
        scene.items.retain(|i| i.kind != ItemKind::PlayerSpawn);
        assert!(
            PlaySession::start(
                &scene,
                Camera2d::default(),
                GameData::embedded(),
                PlayOptions::default()
            )
            .is_err()
        );
    }

    #[test]
    fn clicking_the_ground_walks_there() {
        let mut s = session();
        let goal = Vec2::new(-4.0, 3.0);
        s.click(goal, 0.01);
        for _ in 0..60 {
            s.tick(DT, None);
        }
        assert_eq!(s.world().unit(s.player()).unwrap().pos(), goal);
    }

    #[test]
    fn clicking_a_monster_walks_up_and_fights_it_to_the_death() {
        let mut s = session();
        let slime = find(&s, "슬라임");
        let at = s.world().unit(slime).unwrap().pos();
        s.click(at, 0.01);
        assert_eq!(s.attack_target(), Some(slime));

        let mut dead = false;
        for _ in 0..(20 * 60) {
            s.tick(DT, None);
            if !s.world().unit(slime).unwrap().is_alive() {
                dead = true;
                break;
            }
        }
        assert!(dead, "슬라임을 쓰러뜨리지 못했다: {:?}", s.log);
        assert!(s.world().unit(s.player()).unwrap().is_alive());
        assert_eq!(s.order, Order::Idle, "대상이 죽으면 주문이 끝난다");
    }

    /// 벨트스크롤은 시점이 낮아 몸통이 지면 뒤쪽으로 길게 내려앉는다 — 발밑보다 한참 뒤를 눌러도 집힌다.
    #[test]
    fn a_low_view_picks_a_monster_by_its_body() {
        let mut s = session();
        s.set_view(ViewMode::Belt);
        let slime = find(&s, "슬라임");
        let feet = s.world().unit(slime).unwrap().pos();
        s.click(feet + Vec2::new(0.0, 2.5), 0.01);
        assert_eq!(s.attack_target(), Some(slime));
    }

    #[test]
    fn body_distance_covers_feet_to_head() {
        let foot = Vec2::new(1.0, 2.0);
        let lift = Vec2::new(0.0, 2.0);
        assert_eq!(body_distance(foot, foot, lift), 0.0);
        assert_eq!(
            body_distance(Vec2::new(1.0, 3.5), foot, lift),
            0.0,
            "몸통 위"
        );
        assert!(
            (body_distance(Vec2::new(1.0, 5.0), foot, lift) - 1.0).abs() < 1e-6,
            "머리 위"
        );
        assert!(
            (body_distance(Vec2::new(1.0, 1.0), foot, lift) - 1.0).abs() < 1e-6,
            "발 아래"
        );
        assert!(
            (body_distance(Vec2::new(2.0, 3.0), foot, lift) - 1.0).abs() < 1e-6,
            "옆"
        );
        // 아이소 — 몸통이 지면에서 북서쪽으로 눕는다.
        let diag = Vec2::new(-1.0, 1.0);
        assert!(body_distance(foot + diag, foot, diag * 2.0) < 1e-6);
        assert!(body_distance(foot + Vec2::new(1.0, 1.0), foot, diag * 2.0) > 1.0);
    }

    #[test]
    fn side_facing_keeps_its_side_when_walking_up_or_down() {
        use std::f32::consts::{FRAC_PI_2, PI};
        assert!(!side_facing_west(0.0, true), "동쪽으로 걸으면 오른쪽");
        assert!(side_facing_west(PI, false), "서쪽으로 걸으면 왼쪽");
        assert!(side_facing_west(PI * 0.75, false), "북서도 왼쪽");
        // 똑바로 위·아래 — cos 가 0 근처라 부호가 흔들려도 보던 쪽 그대로.
        for heading in [FRAC_PI_2, -FRAC_PI_2, FRAC_PI_2 + 1e-4, -FRAC_PI_2 - 1e-4] {
            assert!(side_facing_west(heading, true));
            assert!(!side_facing_west(heading, false));
        }
    }

    #[test]
    fn loot_can_be_clicked_and_picked_up() {
        let mut s = session();
        let slime = find(&s, "슬라임");
        let at = s.world().unit(slime).unwrap().pos();
        s.click(at, 0.01);
        for _ in 0..(20 * 60) {
            s.tick(DT, None);
            if s.world().ground_items().count() > 0 {
                break;
            }
        }
        let (_, drop) = s
            .world()
            .ground_items()
            .next()
            .expect("시드 1 이면 젤리가 나온다");
        let (pos, stack) = (drop.pos, drop.stack);

        s.click(pos, 0.01);
        for _ in 0..100 {
            s.tick(DT, None);
        }
        assert_eq!(
            s.world().ground_items().count(),
            0,
            "줍지 않았다: {:?}",
            s.log
        );
        let me = s.world().unit(s.player()).unwrap();
        assert!(me.inventory().bag(BagKind::Consumable).count_of(stack.item) >= stack.count);
    }

    #[test]
    fn clicking_an_immortal_npc_is_refused_once_not_every_tick() {
        let mut s = session();
        let guard = find(&s, "마을 경비병");
        // 경비병 옆으로 붙인다 — 사거리 안에서 거절이 나야 한다.
        let at = s.world().unit(guard).unwrap().pos();
        s.click(at + Vec2::new(1.0, 0.0), 0.01);
        for _ in 0..200 {
            s.tick(DT, None);
        }
        s.click(at, 0.01);
        for _ in 0..40 {
            s.tick(DT, None);
        }
        let refusals = s.log().filter(|l| l.starts_with("할 수 없음")).count();
        assert_eq!(refusals, 1, "{:?}", s.log);
        assert_eq!(s.order, Order::Idle);
    }

    #[test]
    fn inventory_panel_equips_the_starting_sword() {
        let mut s = session();
        let base = s.world().unit(s.player()).unwrap().attack();
        s.inventory(InventoryAction::Equip(0));
        s.tick(DT, None);
        assert_eq!(s.world().unit(s.player()).unwrap().attack(), base + 12);
        assert!(s.log().any(|l| l == "숏소드 장착"));
    }

    // ── 직업 (R2) ────────────────────────────────────────────────────────────

    fn new_game(class: Option<ClassId>, save: Option<SaveData>) -> PlaySession {
        PlaySession::start(
            &Scene::server_default(),
            Camera2d::default(),
            GameData::embedded(),
            PlayOptions {
                look: None,
                spawn: None,
                save,
                class,
                race: None,
                faction: None,
                links: Default::default(),
            },
        )
        .unwrap()
    }

    /// 캐릭터 만들기의 외형 (C3) — 저장 데이터에 그대로 남는다. 이어 하기는 앱(`start_play`)이
    /// 저장의 `appearance` 를 다시 넘긴다.
    #[test]
    fn a_created_look_is_saved() {
        let look = crate::appearance::Appearance {
            template: String::from("sd_elf"),
            skin: (0.97, 0.8, 0.67),
            parts: vec![(String::from("hair_long"), (0.8, 0.3, 0.2))],
        };
        let start = |look, save| {
            PlaySession::start(
                &Scene::server_default(),
                Camera2d::default(),
                GameData::embedded(),
                PlayOptions {
                    look,
                    spawn: None,
                    save,
                    class: None,
                    race: None,
                    faction: None,
                    links: Default::default(),
                },
            )
            .unwrap()
        };
        let s = start(Some((look.clone(), None)), None);
        let saved = s.save_data(String::new());
        assert_eq!(saved.appearance.as_ref(), Some(&look));
        // 외형이 없는 예전 저장은 외형 없이 — 액터의 기본 그림이다.
        assert_eq!(
            new_game(None, None).save_data(String::new()).appearance,
            None
        );
    }

    #[test]
    fn the_default_class_is_the_old_player() {
        // 직업 1(전사)은 직업이 생기기 전의 플레이어와 수치가 같다 — 밸런스가 흔들리지 않게.
        let s = new_game(None, None);
        let u = s.world().unit(s.player()).unwrap();
        assert_eq!(u.def().class, Some(ClassId(1)));
        assert_eq!(
            (
                u.max_hp(),
                u.max_mp(),
                u.mp_regen(),
                u.attack(),
                u.defense()
            ),
            (200, 60, 2, 20, 5)
        );
        assert_eq!(s.class_name(), "전사");
        assert_eq!(
            s.stat_lines(),
            [
                (String::from("힘"), 10),
                (String::from("체력"), 9),
                (String::from("지능"), 5),
                (String::from("민첩"), 5)
            ]
        );
    }

    #[test]
    fn a_mage_has_its_own_numbers_hotbar_and_cannot_hold_the_sword() {
        let mut s = new_game(Some(ClassId(2)), None);
        let u = s.world().unit(s.player()).unwrap();
        // rules.ron 마법사: vit 6 → HP 140, int 12 → MP 12×12+20 = 164, 회복 6, 공격 str 5 × 2.
        assert_eq!(
            (u.max_hp(), u.max_mp(), u.mp_regen(), u.attack()),
            (140, 164, 6, 10)
        );
        assert_eq!(
            s.hotbar[..3],
            [Some(SkillId(8)), Some(SkillId(17)), Some(SkillId(19))],
            "직업의 시작 스킬"
        );
        s.inventory(InventoryAction::Equip(0));
        s.tick(DT, None);
        assert!(
            s.log().any(|l| l.contains("이 직업은 쓸 수 없는 장비")),
            "{:?}",
            s.log
        );
        assert_eq!(s.world().unit(s.player()).unwrap().attack(), 10);
    }

    #[test]
    fn the_class_is_saved_and_beats_a_new_game_choice_when_continuing() {
        let save = new_game(Some(ClassId(3)), None).save_data(String::new());
        assert_eq!(save.class, Some(ClassId(3)));
        let s = new_game(Some(ClassId(2)), Some(save.clone()));
        assert_eq!(s.class_name(), "궁수", "이어 하기면 저장한 직업");
        // 데이터에서 사라진 직업 → 기본 직업으로 이어 한다 (막지 않는다).
        let gone = SaveData {
            class: Some(ClassId(77)),
            ..save
        };
        assert_eq!(new_game(None, Some(gone)).class_name(), "전사");
    }

    // ── 스킬 (R3) ────────────────────────────────────────────────────────────

    fn give(s: &mut PlaySession, item: u32, count: u32) -> u16 {
        let me = s.player();
        assert!(s.auth.world_mut().give_item(me, ItemId(item), count));
        let bag = s
            .world()
            .unit(me)
            .unwrap()
            .inventory()
            .bag(BagKind::Consumable);
        bag.iter()
            .find(|(_, st)| st.item == ItemId(item))
            .unwrap()
            .0 as u16
    }

    #[test]
    fn skill_formulas_scale_with_level_and_stats() {
        // 치유 = 40 + int × 2 + skill_level × 10 — 전사(int 5) 60, 마법사(int 12) 74.
        let warrior = new_game(Some(ClassId(1)), None);
        let w = warrior.world();
        assert_eq!(
            w.effective_skill(warrior.player(), SkillId(8))
                .unwrap()
                .heal_amount(),
            Some(60)
        );
        let mage = new_game(Some(ClassId(2)), None);
        assert_eq!(
            mage.world()
                .effective_skill(mage.player(), SkillId(8))
                .unwrap()
                .heal_amount(),
            Some(74)
        );

        // 강베기는 캐릭터 레벨을 따라 세진다 (스킬 레벨은 없다, K1) — 레벨 1: 1.8배·MP 15, 레벨 6: 1.9배·MP 20.
        let mut s = new_game(Some(ClassId(1)), None);
        let me = s.player();
        let before = s.world().effective_skill(me, SkillId(5)).unwrap();
        assert_eq!((before.power_per_mille(), before.mp_cost), (Some(1800), 15));
        s.auth.world_mut().set_progress(me, Progress::new(6, 0));
        let after = s.world().effective_skill(me, SkillId(5)).unwrap();
        assert_eq!((after.power_per_mille(), after.mp_cost), (Some(1900), 20));
        // 이미 가진 스킬의 비급은 거절되고 남는다 — 전사는 회오리 베기를 처음부터 가졌다.
        let slot = give(&mut s, 3001, 1);
        s.inventory(InventoryAction::Use(slot));
        s.tick(DT, None);
        assert!(s.log().any(|l| l.contains("이미 가진 스킬")), "{:?}", s.log);
    }

    #[test]
    fn a_mage_gets_fireball_at_level_3_and_places_it_by_hand() {
        let mut s = new_game(Some(ClassId(2)), None);
        let me = s.player();
        let fireball = SkillId(9);
        // 레벨 2, 다음 레벨까지 1 남김 (exp_curve: 레벨 2 → 3 은 400) — 경험치 1 짜리를 쓰러뜨리면 레벨 3.
        assert_eq!(s.world().exp_needed(2), 400);
        s.auth.world_mut().set_progress(me, Progress::new(2, 399));
        let near = s.world().unit(me).unwrap().pos() + Vec2::new(1.0, 0.0);
        let dummy = s.auth.world_mut().spawn_unit(
            near,
            0.0,
            nexus_sim::UnitDef {
                exp_reward: 1,
                faction: nexus_sim::FactionId(201),
                ..nexus_sim::UnitDef::default()
            },
        );
        // 마법사 기본 공격은 마력 탄(27, 날아간다) — 닿을 때까지 몇 tick
        s.auth.submit(Intent::Attack {
            unit: me,
            target: dummy,
            skill: SkillId(27),
        });
        for _ in 0..6 {
            s.tick(DT, None);
        }
        assert_eq!(s.world().unit(me).unwrap().progress().level(), 3);
        assert!(s.world().unit(me).unwrap().knows(fireball), "{:?}", s.log);
        assert!(
            !s.hotbar.contains(&Some(fireball)),
            "새로 배운 스킬은 저절로 놓이지 않는다"
        );
        assert!(s.log().any(|l| l.starts_with("스킬을 배웠다: 화염구")));

        s.assign_hotbar(fireball, Some(0));
        assert_eq!(s.hotbar[0], Some(fireball), "그 칸에 있던 치유는 밀려난다");
        assert!(!s.hotbar.contains(&Some(SkillId(8))));
        s.assign_hotbar(SkillId(8), Some(4));

        // 저장 → 이어 하기: 가진 스킬·배치가 그대로.
        let save = s.save_data(String::new());
        let back = new_game(None, Some(save));
        let u = back.world().unit(back.player()).unwrap();
        assert!(u.knows(fireball));
        assert_eq!(back.hotbar[0], Some(fireball));
        assert_eq!(back.hotbar[4], Some(SkillId(8)));
    }

    #[test]
    fn an_old_save_without_skills_gets_the_starting_skills() {
        let mut save = new_game(Some(ClassId(3)), None).save_data(String::new());
        save.skills = None;
        save.hotbar = None;
        let s = new_game(None, Some(save));
        let u = s.world().unit(s.player()).unwrap();
        assert_eq!(
            u.learned_skills().collect::<Vec<_>>(),
            [SkillId(6), SkillId(20), SkillId(22)],
            "궁수의 시작 스킬"
        );
        assert_eq!(
            s.hotbar[..3],
            [Some(SkillId(6)), Some(SkillId(20)), Some(SkillId(22))]
        );
    }

    #[test]
    fn a_warrior_cannot_read_the_fireball_tome() {
        let mut s = new_game(Some(ClassId(1)), None);
        let slot = give(&mut s, 3002, 1);
        s.inventory(InventoryAction::Use(slot));
        s.tick(DT, None);
        assert!(
            s.log().any(|l| l.contains("배울 수 없는 스킬")),
            "{:?}",
            s.log
        );
        let lines = s.skill_lines();
        assert_eq!(lines.len(), 7, "전사의 시작 스킬 일곱 (쓰는 방식 셋 포함)");
        assert_eq!((lines[0].name.as_str(), lines[0].mp_cost), ("강베기", 15));
        assert_eq!(lines[0].slot, Some(0));
    }

    // ── 상점·재화 (R4) ───────────────────────────────────────────────────────

    /// 상인에게 걸어가 말을 걸 때까지 돌린다.
    fn talk_to_merchant(s: &mut PlaySession) -> Entity {
        let merchant = find(s, "상인 NPC");
        let at = s.world().unit(merchant).unwrap().pos();
        s.click(at, 0.01);
        for _ in 0..600 {
            s.tick(DT, None);
            if s.trade_view().is_some() {
                return merchant;
            }
        }
        panic!("상인에게 닿지 못했다: {:?}", s.log);
    }

    #[test]
    fn clicking_the_merchant_talks_instead_of_attacking() {
        let mut s = new_game(None, None);
        assert_eq!(s.gold(), 100, "rules.ron: starting_currency");
        let merchant = talk_to_merchant(&mut s);
        assert!(s.attack_target().is_none());
        assert_eq!(s.world().unit(merchant).unwrap().hp(), 300, "치지 않았다");
        let view = s.trade_view().unwrap();
        assert_eq!(view.npc_name, "상인 NPC");
        assert_eq!(view.purse, "100 골드");
        assert_eq!(view.services, [(1, String::from("치료 — 20 골드"))]);
        let shop = &view.shops[0];
        assert_eq!(
            shop.goods[0],
            (0, String::from("빨간 포션"), String::from("50 골드"), true)
        );
        assert!(!shop.goods[3].3, "마도서 1000 골드는 살 수 없다");
        assert!(s.log().any(|l| l == "상인 NPC 에게 말을 걸었다"));
    }

    /// 게임 화면 목록 (T2) — 입기·벗기·단축키·퀘스트 포기가 에디터 패널 없이 된다.
    #[test]
    fn the_character_lists_act_like_the_panel() {
        use crate::screen::ListSource;
        let mut s = new_game(None, None);
        let values = s.list_values();
        assert_eq!(
            values.equipment.len(),
            s.world().equip_positions().len(),
            "장신구 두 자리 포함"
        );
        assert!(values.equipment.iter().all(|r| !r.enabled));

        // 가방의 숏소드 줄 → 입기 → 장비 줄에 보이고 → 누르면 벗는다.
        let sword = values.bag.iter().position(|r| r.right == "입기").unwrap();
        s.list_pick(ListSource::Bag, sword);
        s.tick(DT, None);
        assert!(s.list_values().equipment[0].enabled);
        s.list_pick(ListSource::Equipment, 0);
        s.tick(DT, None);
        assert!(!s.list_values().equipment[0].enabled);

        // 단축키에 있는 스킬은 빼고, 빠진 스킬은 빈 칸으로 돌아간다.
        assert_eq!(s.list_values().skills[0].right, "1번");
        s.list_pick(ListSource::Skills, 0);
        assert_eq!(s.list_values().skills[0].right, "—");
        s.list_pick(ListSource::Skills, 0);
        assert_eq!(s.list_values().skills[0].right, "1번");

        // 범위 밖 줄은 아무 일도 없다.
        s.list_pick(ListSource::Bag, 999);
        s.list_pick(ListSource::Skills, 999);
    }

    /// NPC 창(R4b) — 메뉴에는 그 NPC 의 기능만, 고르면 그 쪽, 줄을 누르면 거래.
    #[test]
    fn the_npc_window_pages_from_the_menu_to_buying() {
        let mut s = new_game(None, None);
        assert!(s.npc_screen().is_none(), "말을 걸기 전에는 없다");
        talk_to_merchant(&mut s);
        assert!(s.is_trading());
        let menu = s.npc_screen().unwrap();
        assert_eq!(menu.name, "상인 NPC");
        assert!(menu.profile.starts_with("마을 잡화점 주인"));
        let texts: Vec<&str> = menu.rows.iter().map(|r| r.text.as_str()).collect();
        for want in ["퀘스트", "사기", "팔기", "치료 — 20 골드"] {
            assert!(texts.contains(&want), "{want} 없음 — {texts:?}");
        }
        assert!(
            !texts.contains(&"제작") && !texts.contains(&"창고에 맡기기"),
            "상인에게 없는 기능은 메뉴에 없다 — {texts:?}"
        );

        // 사기 쪽으로 — 빨간 포션 줄을 누르면 산다.
        let buy = texts.iter().position(|t| *t == "사기").unwrap();
        s.npc_pick(buy);
        let page = s.npc_screen().unwrap();
        assert_eq!(page.page, "사기");
        assert_eq!(page.rows[0].text, "빨간 포션");
        assert_eq!(page.rows[0].right, "50 골드");
        let book = page.rows.iter().position(|r| !r.enabled).unwrap();
        let gold = s.gold();
        s.npc_pick(book); // 흐린 줄 — 아무 일도 없다
        s.tick(DT, None);
        assert_eq!(s.gold(), gold);
        s.npc_pick(0);
        s.tick(DT, None);
        assert_eq!(s.gold(), gold - 50);
        assert_eq!(s.npc_screen().unwrap().page, "사기", "산 뒤에도 같은 쪽");

        s.npc_back();
        assert_eq!(s.npc_screen().unwrap().page, "무엇을 도와줄까?");
        s.trade(TradeAction::Close);
        assert!(!s.is_trading() && s.npc_screen().is_none());
    }

    #[test]
    fn buying_selling_and_healing_at_the_merchant() {
        let mut s = new_game(None, None);
        talk_to_merchant(&mut s);
        let me = s.player();
        let potions = |s: &PlaySession| {
            let u = s.world().unit(me).unwrap();
            u.inventory().bag(BagKind::Consumable).count_of(ItemId(501))
        };
        let before = potions(&s);
        s.trade(TradeAction::Buy {
            shop: ShopId(1),
            goods: 0,
            count: 1,
        });
        s.tick(DT, None);
        assert_eq!((potions(&s), s.gold()), (before + 1, 50));
        assert!(s.log().any(|l| l == "샀다: 빨간 포션 ×1"));
        // 물약 2개를 판다 — 기본 값 40 의 반값 20 × 2.
        let slot = s.trade_view().unwrap().shops[0]
            .sellable
            .iter()
            .find(|line| line.2 == "빨간 포션")
            .unwrap()
            .1;
        s.trade(TradeAction::Sell {
            shop: ShopId(1),
            bag: BagKind::Consumable,
            slot,
            count: 2,
        });
        s.tick(DT, None);
        assert_eq!((potions(&s), s.gold()), (before - 1, 90));
        // 치료 20 골드.
        s.auth.world_mut().set_hp(me, 10);
        s.trade(TradeAction::Service(1));
        s.tick(DT, None);
        let u = s.world().unit(me).unwrap();
        assert_eq!((u.hp(), s.gold()), (u.max_hp(), 70));
        // 저장 → 이어 하기에 지갑이 남는다.
        let back = new_game(None, Some(s.save_data(String::new())));
        assert_eq!(back.gold(), 70);
    }

    #[test]
    fn slimes_pay_a_bounty_and_old_saves_start_with_the_starting_gold() {
        let mut s = session();
        let slime = find(&s, "슬라임");
        s.click(s.world().unit(slime).unwrap().pos(), 0.01);
        for _ in 0..900 {
            s.tick(DT, None);
            if !s.world().unit(slime).unwrap().is_alive() {
                break;
            }
        }
        assert_eq!(s.gold(), 125, "시작 100 + 슬라임 15 + 업적 1(첫 사냥) 10");
        let mut old = s.save_data(String::new());
        old.wallet = None;
        assert_eq!(new_game(None, Some(old)).gold(), 100);
    }

    #[test]
    fn walking_away_closes_the_trade_window() {
        let mut s = new_game(None, None);
        let merchant = talk_to_merchant(&mut s);
        let away = s.world().unit(merchant).unwrap().pos() + Vec2::new(12.0, 0.0);
        s.click(away, 0.01);
        for _ in 0..200 {
            s.tick(DT, None);
        }
        assert!(s.trade_view().is_none());
    }

    // ── 제작·텔레포트·창고 (R4-2) ────────────────────────────────────────────

    /// 마을 존으로 새 게임.
    fn village() -> PlaySession {
        let scene = crate::zone_file::from_ron(crate::fixture::text("zones/village.zone.ron"))
            .expect("마을 존");
        let mut s = PlaySession::start(
            &scene,
            Camera2d::default(),
            GameData::embedded(),
            PlayOptions::default(),
        )
        .unwrap();
        // 마을의 시점은 레벨 파일대로 (levels/village.level.ron — 2026-12-08 부터 아이소).
        s.set_view(
            crate::level::Levels::load_in(&crate::fixture::root())
                .0
                .view_of("village"),
        );
        s
    }

    /// 낮과 밤 — 마을(`day_night`)에서는 시각이 흐르고, 밤에는 주변광이 어둡고 플레이어 자리에만 빛이 든다.
    /// 시각은 저장에 실려 다음 레벨로 이어지고, 시계가 없는 레벨에서는 멈춰 있다.
    #[test]
    fn night_lights_only_around_the_player_and_the_time_carries_over() {
        use nexus_render::RenderCommand;
        let mut s = village();
        assert_eq!(s.clock_text(), "", "레벨이 켜기 전에는 시계가 없다");
        assert!(s.day_night_commands(0.0).is_empty());
        s.set_day_night(true);
        assert_eq!(s.clock_text(), "08:00 낮", "새 게임은 규칙의 시작 시각");
        assert!(
            s.day_night_commands(0.0).is_empty(),
            "한낮에는 조명을 켜지 않는다"
        );

        // 해 질 녘을 넘긴다 — 기록이 남고 밤 조명이 플레이어를 따라간다.
        s.set_hour(18.99);
        for _ in 0..40 {
            s.tick(DT, None);
        }
        assert!(s.log().any(|l| l.contains("해가 졌다")), "{:?}", s.log);
        s.set_hour(23.0);
        let feet = s.world().unit(s.player()).unwrap().pos();
        let cmds = s.day_night_commands(1.0);
        assert!(
            matches!(cmds[0], RenderCommand::SetLighting(l) if l.ambient[2] < 0.5),
            "{cmds:?}"
        );
        let RenderCommand::AddLight(light) = cmds[1] else {
            panic!("{cmds:?}")
        };
        // 횡스크롤은 몸 한가운데(발보다 위), 다른 시점은 발 자리 — `DayNightLook::light_center`.
        assert!(
            (light.pos.x - feet.x).abs() < 1e-4 && light.pos.y >= feet.y,
            "플레이어를 따라간다"
        );

        // 저장 → 집 안(시계 없음)에서는 멈춰 있다가 그대로 저장된다.
        let save = s.save_data(String::new());
        let hour = save.time_of_day.unwrap();
        assert!((hour - 23.0).abs() < 0.01, "{hour}");
        let mut inside = in_level(house_zone(), "house", &[]);
        assert_eq!(inside.hour(), 8.0, "새 게임이라 시작 시각");
        let scene = crate::zone_file::from_ron(house_zone()).unwrap();
        let mut inside2 = PlaySession::start(
            &scene,
            Camera2d::default(),
            GameData::embedded(),
            PlayOptions {
                save: Some(save),
                ..PlayOptions::default()
            },
        )
        .unwrap();
        inside2.set_day_night(false);
        for _ in 0..40 {
            inside2.tick(DT, None);
            inside.tick(DT, None);
        }
        assert!((inside2.hour() - hour).abs() < 1e-4, "멈춰 있다");
        assert!(inside2.day_night_commands(0.0).is_empty());
        assert!((inside2.save_data(String::new()).time_of_day.unwrap() - hour).abs() < 1e-4);
    }

    /// 플레이용 맵은 존 전체를 덮는다 — 씬의 맵(샘플 존은 64×64)은 그대로다 (R6-3, A안).
    /// (마을은 횡스크롤이 되면서 맵이 존 경계와 같아져 샘플 존으로 본다.)
    #[test]
    fn the_play_map_covers_the_whole_zone_but_the_scene_does_not_change() {
        let scene = crate::zone_file::from_ron(crate::fixture::text("zones/sample.zone.ron"))
            .expect("샘플 존");
        let before = (
            scene.tiles.width(),
            scene.tiles.origin(),
            scene.tiles.runs(),
        );
        let mut s = PlaySession::start(
            &scene,
            Camera2d::default(),
            GameData::embedded(),
            PlayOptions::default(),
        )
        .unwrap();
        assert_eq!(
            (
                scene.tiles.width(),
                scene.tiles.origin(),
                scene.tiles.runs()
            ),
            before,
            "씬은 그대로"
        );
        let tiles = s.world().tiles();
        let (lo, hi) = tiles.world_bounds();
        assert!(lo.cmple(scene.zone.min).all() && hi.cmpge(scene.zone.max).all());
        // 같은 월드 자리는 같은 타일 — 칠한 지형이 따라온다.
        for (y, x, _, tile) in scene.tiles.runs() {
            let at = scene
                .tiles
                .tile_center(nexus_sim::TileCoord::new(x as i32, y as i32));
            assert_eq!(tiles.get(tiles.world_to_tile(at)), Some(tile));
        }
        // 씬의 맵(-32~32m) 밖으로 걸어 나간다.
        let goal = Vec2::new(0.0, 60.0);
        s.click(goal, 0.01);
        let arrived = (0..1500).any(|_| {
            s.tick(DT, None);
            s.world().unit(s.player()).unwrap().pos().distance(goal) < 0.1
        });
        assert!(arrived, "{:?}", s.log);
    }

    // ── 포털 (R6) ─────────────────────────────────────────────────────────

    /// 이 존 파일로 새 게임 — 지금 레벨과 레벨별 입장 조건을 함께 준다.
    /// 시점은 그 레벨 파일대로 연다 (마을은 아이소, 집 안은 횡스크롤).
    fn in_level(zone: &str, here: &str, requires: &[(&str, Condition)]) -> PlaySession {
        let scene = crate::zone_file::from_ron(zone).expect("존");
        let mut s = PlaySession::start(
            &scene,
            Camera2d::default(),
            GameData::embedded(),
            PlayOptions {
                look: None,
                links: LevelLinks {
                    here: here.to_owned(),
                    zone: String::new(),
                    clear: None,
                    requires: requires
                        .iter()
                        .map(|(l, c)| ((*l).to_owned(), c.clone()))
                        .collect(),
                },
                ..PlayOptions::default()
            },
        )
        .unwrap();
        s.set_view(
            crate::level::Levels::load_in(&crate::fixture::root())
                .0
                .view_of(here),
        );
        s
    }

    /// `at` 으로 걸어가며 다른 레벨로 가는 요청이 나올 때까지 돈다.
    fn walk_until_travel(s: &mut PlaySession, at: Vec2) -> Option<(String, Vec2)> {
        s.click(at, 0.01);
        for _ in 0..400 {
            s.tick(DT, None);
            if let Some(t) = s.take_travel() {
                return Some(t);
            }
        }
        None
    }

    fn village_zone() -> &'static str {
        crate::fixture::text("zones/village.zone.ron")
    }
    fn house_zone() -> &'static str {
        crate::fixture::text("zones/house.zone.ron")
    }
    /// 마을의 집 문 — `zones/village.zone.ron` (마을 왼쪽 끝).
    const HOUSE_DOOR: Vec2 = Vec2::new(-38.0, 0.6);

    #[test]
    fn the_house_door_leads_inside_and_the_inside_door_leads_back() {
        let mut s = in_level(village_zone(), "village", &[]);
        assert_eq!(
            walk_until_travel(&mut s, HOUSE_DOOR),
            Some((String::from("house"), Vec2::new(-4.0, 0.0)))
        );
        // 집 안에서 문을 밟으면 마을의 집 앞으로.
        let mut s = in_level(house_zone(), "house", &[]);
        assert_eq!(
            walk_until_travel(&mut s, Vec2::new(-6.0, 0.6)),
            Some((String::from("village"), Vec2::new(-35.5, 0.0)))
        );
    }

    #[test]
    fn a_level_entry_condition_keeps_the_door_shut() {
        let lv5 = Condition::Level {
            cmp: nexus_sim::Cmp::Ge,
            value: 5,
        };
        let mut s = in_level(village_zone(), "village", &[("house", lv5)]);
        s.click(HOUSE_DOOR, 0.01);
        let blocked = (0..400).any(|_| {
            s.tick(DT, None);
            assert_eq!(s.take_travel(), None);
            s.log.iter().any(|l| l.contains("아직 들어갈 수 없다"))
        });
        assert!(blocked, "{:?}", s.log);
    }

    #[test]
    fn a_portal_to_the_level_you_are_in_moves_you_inside_it() {
        // 지금 레벨을 가리키는 포털은 레벨을 다시 열지 않고 그 자리로 옮긴다.
        let mut s = in_level(village_zone(), "house", &[]);
        s.set_view(ViewMode::Iso); // 마을 존이므로 마을 시점 (지금 레벨 이름만 집이라고 속인다)
        assert_eq!(walk_until_travel(&mut s, HOUSE_DOOR), None);
        let pos = s.world().unit(s.player()).unwrap().pos();
        assert!(pos.distance(Vec2::new(-4.0, 0.0)) < 0.01, "{pos}");
    }

    /// R6-2 끝나는 조건: 던전 입장 → 나가는 문이 닫혀 있음 → 보스 처치 → 클리어·보상 → 나가는 문 열림.
    #[test]
    fn the_dungeon_exit_opens_when_the_boss_falls() {
        let (levels, warnings) = crate::level::Levels::load_in(&crate::fixture::root());
        assert!(warnings.is_empty(), "{warnings:?}");
        let clear = levels.clear_of("dungeon").expect("던전 레벨의 클리어");
        let data = GameData::embedded();
        let file = levels
            .level("dungeon")
            .and_then(|l| l.clear.as_ref())
            .unwrap();
        assert!(
            data.check_clear(file).is_empty(),
            "{:?}",
            data.check_clear(file)
        );
        let scene = crate::zone_file::from_ron(crate::fixture::text("zones/dungeon.zone.ron"))
            .expect("던전 존");
        let mut s = PlaySession::start(
            &scene,
            Camera2d::default(),
            data,
            PlayOptions {
                look: None,
                links: LevelLinks {
                    here: String::from("dungeon"),
                    requires: levels.entry_conditions(),
                    clear: Some(clear),
                    zone: String::new(),
                },
                ..PlayOptions::default()
            },
        )
        .unwrap();
        s.set_view(levels.view_of("dungeon"));
        let (cleared, goals) = s.clear_lines().unwrap();
        assert!(!cleared);
        assert_eq!(goals, [(String::from("슬라임 왕 처치 0/1"), false)]);

        // 깨기 전에는 나가는 문이 닫혀 있다.
        let exit = Vec2::new(-18.5, 0.6); // 나가는 문 — zones/dungeon.zone.ron (왼쪽 끝)
        s.click(exit, 0.01);
        let blocked = (0..200).any(|_| {
            s.tick(DT, None);
            assert_eq!(s.take_travel(), None);
            s.log.iter().any(|l| l.contains("던전 목표를 먼저 채워야"))
        });
        assert!(blocked, "{:?}", s.log);

        // 보스를 한 방 거리로 — 수치 싸움은 이 시험의 일이 아니다.
        let boss = find(&s, "슬라임 왕");
        s.auth.world_mut().set_hp(boss, 1);
        let at = s.world().unit(boss).unwrap().pos();
        s.click(at, 0.01);
        let won = (0..600).any(|_| {
            s.tick(DT, None);
            s.log.iter().any(|l| l.contains("던전 클리어"))
        });
        assert!(won, "{:?}", s.log);
        assert!(
            s.log
                .iter()
                .any(|l| l.contains("던전 목표 — 슬라임 왕 처치 1/1"))
        );
        let (cleared, goals) = s.clear_lines().unwrap();
        assert!(cleared && goals.iter().all(|(_, done)| *done));
        assert!(
            s.world()
                .unit(s.player())
                .unwrap()
                .wallet()
                .get(nexus_sim::CurrencyId(1))
                >= 150
        );

        // 이제 열린다 — 마을로.
        let back = walk_until_travel(&mut s, exit);
        assert_eq!(back, Some((String::from("village"), Vec2::new(35.0, 0.0))));
    }

    /// 이름으로 NPC 에게 걸어가 말을 건다.
    fn talk_to(s: &mut PlaySession, name: &str) {
        let npc = find(s, name);
        let at = s.world().unit(npc).unwrap().pos();
        s.click(at, 0.01);
        for _ in 0..600 {
            s.tick(DT, None);
            if s.trade_view().is_some_and(|v| v.npc_name == name) {
                return;
            }
        }
        panic!("{name} 에게 닿지 못했다: {:?}", s.log);
    }

    /// 장비 강화 — 대장장이 메뉴의 「장비 강화」에서 장착한 숏소드를 +1 (강화석 1 · 30 골드, 반드시 성공).
    /// 강화 수치는 칸에 붙어 공격력에 더해지고, 저장했다 이어 해도 남는다.
    #[test]
    fn the_blacksmith_enhances_worn_gear_and_it_survives_a_save() {
        let mut s = village();
        let me = s.player();
        assert!(s.auth.world_mut().give_item(me, ItemId(1101), 1));
        assert!(s.auth.world_mut().give_item(me, ItemId(930), 3));
        s.auth
            .world_mut()
            .set_currency(me, nexus_sim::CurrencyId(1), 500);
        let slot = s
            .world()
            .unit(me)
            .unwrap()
            .inventory()
            .bag(BagKind::Equipment)
            .iter()
            .find(|(_, st)| st.item == ItemId(1101))
            .map(|(i, _)| i as u16)
            .unwrap();
        s.inventory(InventoryAction::Equip(slot));
        s.tick(DT, None);
        let before = s.world().unit(me).unwrap().attack();
        talk_to(&mut s, "대장장이");
        let menu = s.npc_screen().unwrap();
        let i = menu
            .rows
            .iter()
            .position(|r| r.text == "장비 강화")
            .unwrap();
        s.npc_pick(i);
        let rows = s.npc_screen().unwrap().rows;
        let sword = rows
            .iter()
            .position(|r| r.text == "숏소드 (장착)")
            .unwrap_or_else(|| panic!("{rows:?}"));
        assert!(
            rows[sword].right.starts_with("→ +1 · 100%"),
            "{:?}",
            rows[sword]
        );
        s.npc_pick(sword);
        s.tick(DT, None);
        assert!(s.log().any(|l| l == "강화 성공! 숏소드 +1"), "{:?}", s.log);
        assert_eq!(s.world().unit(me).unwrap().attack(), before + 3);
        let rows = s.npc_screen().unwrap().rows;
        assert!(
            rows.iter().any(|r| r.text == "+1 숏소드 (장착)"),
            "{rows:?}"
        );
        // 저장 → 이어 하기 — +1 이 남는다
        let save = s.save_data(String::from("zones/village.zone.ron"));
        assert_eq!(save.gear.len(), 1, "{:?}", save.gear);
        let text = crate::save_file::to_ron(&save);
        let back = crate::save_file::from_ron(&text).unwrap();
        let again = new_game(None, Some(back));
        let u = again.world().unit(again.player()).unwrap();
        assert_eq!(
            u.inventory()
                .equipped_extra(nexus_sim::EquipSlot::Weapon)
                .map(|x| x.enhance),
            Some(1)
        );
    }

    /// 인챈트 — 불꽃 주문서를 누르고 장비 가방의 숏소드를 누르면 [불꽃] 이 붙는다. 칸 이름에 효과 줄.
    #[test]
    fn an_enchant_scroll_is_used_by_picking_the_gear_next() {
        let mut s = new_game(None, None);
        let me = s.player();
        assert!(s.auth.world_mut().give_item(me, ItemId(931), 1));
        assert!(s.auth.world_mut().give_item(me, ItemId(1101), 1));
        let find = |s: &PlaySession, bag: BagKind, item: u32| {
            s.world()
                .unit(me)
                .unwrap()
                .inventory()
                .bag(bag)
                .iter()
                .find(|(_, st)| st.item == ItemId(item))
                .map(|(i, _)| i as u16)
                .unwrap()
        };
        let scroll = find(&s, BagKind::Consumable, 931);
        s.inventory(InventoryAction::Use(scroll));
        assert!(
            s.log()
                .any(|l| l.starts_with("불꽃 — 바를 장비를 누르세요")),
            "{:?}",
            s.log
        );
        let sword = find(&s, BagKind::Equipment, 1101);
        s.inventory(InventoryAction::Equip(sword));
        s.tick(DT, None);
        assert!(
            s.log().any(|l| l.contains("불꽃 이(가) 깃들었다")),
            "{:?}",
            s.log
        );
        let st = s
            .world()
            .unit(me)
            .unwrap()
            .inventory()
            .bag(BagKind::Equipment)
            .get(usize::from(sword))
            .unwrap();
        assert_eq!(st.extra.enchants[0], Some(nexus_sim::EnchantId(1)));
        let cell = s.gear_cell(st);
        assert!(cell.name.starts_with("숏소드 [불꽃]\n"), "{}", cell.name);
        assert!(cell.name.contains("불꽃: 공격 +3"), "{}", cell.name);
        assert!(
            cell.name.contains("적중 시 15% — 추가 피해 80%"),
            "{}",
            cell.name
        );
    }

    /// 제작 창 — NPC 메뉴에서 제작을 고르면 열리고, 레시피를 골라 재료를 보고 만든다.
    #[test]
    fn the_craft_window_picks_a_recipe_shows_materials_and_crafts() {
        use crate::screen::ListSource;
        let mut s = village();
        let me = s.player();
        assert!(s.auth.world_mut().give_item(me, ItemId(909), 7));
        talk_to(&mut s, "대장장이");
        assert!(!s.craft_open() && s.recipe_values().is_none());
        let menu = s.npc_screen().unwrap();
        let craft = menu.rows.iter().position(|r| r.text == "제작").unwrap();
        s.npc_pick(craft);
        assert!(s.craft_open());

        // 오른쪽 목록 — 결과물 아이콘·이름·만들 수 있나. 고른 줄은 0 번.
        let rows = s.list_values().recipes;
        assert_eq!(rows[0].text, "빨간 포션 ×1");
        assert_eq!(
            (rows[0].right.as_str(), rows[0].selected),
            ("제작 가능", true)
        );
        assert_eq!(rows[0].icon.as_ref().unwrap().name, "빨간 포션");
        assert_eq!(rows[1].right, "불가", "숏소드는 레벨 3 부터");

        // 왼쪽 — 재료(가진 수 / 필요한 수)와 수수료.
        let mats = s.list_values().materials;
        assert_eq!(
            (mats[0].text.as_str(), mats[0].right.as_str()),
            ("젤리", "7 / 5")
        );
        assert!(mats[0].enabled);
        assert_eq!(mats[1].text, "수수료");
        assert_eq!(s.recipe_values().unwrap().info, "지금 만들 수 있다.");

        // 숏소드를 고르면 재료가 바뀌고, 못 만드는 까닭이 나온다.
        s.list_pick(ListSource::Recipes, 1);
        assert!(s.list_values().recipes[1].selected);
        let mats = s.list_values().materials;
        assert_eq!(mats[0].right, "7 / 10");
        assert!(!mats[0].enabled);
        let info = s.recipe_values().unwrap().info;
        assert!(
            info.contains("재료가 모자라다") && info.contains("제작 조건"),
            "{info}"
        );
        let bag = |s: &PlaySession, item| {
            let inv = s.world().unit(me).unwrap().inventory();
            inv.bag(BagKind::Consumable).count_of(ItemId(item))
                + inv.bag(BagKind::Equipment).count_of(ItemId(item))
        };
        let (swords, potions) = (bag(&s, 1101), bag(&s, 501));
        s.craft_selected(1);
        s.tick(DT, None);
        assert_eq!(bag(&s, 1101), swords, "못 만드는 레시피는 거절된다");

        // 포션으로 돌아와 만든다 — 젤리 5·10 골드가 빠진다.
        s.list_pick(ListSource::Recipes, 0);
        let gold = s.gold();
        s.craft_selected(1);
        s.tick(DT, None);
        assert_eq!(
            (bag(&s, 501), bag(&s, 909), s.gold()),
            (potions + 1, 2, gold - 10)
        );
        assert_eq!(s.list_values().materials[0].right, "2 / 5");

        // 뒤로 — 제작 창이 닫힐 자리(메뉴)로.
        s.npc_back();
        assert!(!s.craft_open() && s.list_values().recipes.is_empty());
    }

    /// 인벤토리 칸 창 — 가방을 칸 번호대로 보여 주고, 칸을 누르면 입고, 장비 칸을 누르면 벗는다.
    #[test]
    fn the_bag_grid_shows_slots_and_equips_from_a_cell() {
        use crate::screen::BagTab;
        let mut s = new_game(None, None);
        let me = s.player();
        assert!(s.auth.world_mut().give_item(me, ItemId(1101), 1));
        let sword = s
            .world()
            .unit(me)
            .unwrap()
            .inventory()
            .bag(BagKind::Equipment)
            .iter()
            .find(|(_, st)| st.item == ItemId(1101))
            .map(|(slot, _)| u16::try_from(slot).unwrap())
            .unwrap();
        s.set_bag_tab(BagTab::Equipment);
        let bag = s.bag_values();
        assert_eq!(bag.tab, BagTab::Equipment);
        assert_eq!(
            bag.cells.len(),
            nexus_sim::BAG_SLOTS,
            "빈 칸까지 칸 번호 그대로"
        );
        let cell = bag.cells[usize::from(sword)].as_ref().unwrap();
        assert_eq!(cell.name, "숏소드");
        s.scroll_bag_to(3);
        assert_eq!(s.bag_values().scroll, 3);
        s.set_bag_tab(BagTab::Equipment);
        assert_eq!(s.bag_values().scroll, 0, "가방을 바꾸면 맨 위부터");

        s.bag_click(u32::from(sword));
        s.tick(DT, None);
        let weapon = nexus_sim::EquipPos::from(EquipSlot::Weapon);
        let worn = |s: &PlaySession| {
            s.equip_values()
                .into_iter()
                .find(|e| e.pos == weapon)
                .and_then(|e| e.item)
                .map(|c| c.name)
        };
        assert_eq!(worn(&s).as_deref(), Some("숏소드"));
        assert!(s.bag_values().cells[usize::from(sword)].is_none());
        // 빈 칸을 눌러도 아무 일도 없다.
        s.bag_click(119);
        s.unequip(weapon);
        s.tick(DT, None);
        assert_eq!(worn(&s), None);
        let swords = s
            .world()
            .unit(me)
            .unwrap()
            .inventory()
            .bag(BagKind::Equipment)
            .count_of(ItemId(1101));
        assert!(swords >= 1, "벗은 칼은 가방으로");
    }

    /// 종족 — 새 게임에서 고른 종족의 보너스가 스탯에 더해지고, 저장에 남아 이어 하기가 이긴다.
    #[test]
    fn a_chosen_race_shapes_the_player_and_is_saved() {
        let start = |race, faction, save| {
            PlaySession::start(
                &Scene::server_default(),
                Camera2d::default(),
                GameData::embedded(),
                PlayOptions {
                    race,
                    faction,
                    save,
                    ..PlayOptions::default()
                },
            )
            .unwrap()
        };
        let plain = start(None, None, None);
        let base = plain
            .world()
            .unit(plain.player())
            .unwrap()
            .stat_sheet()
            .unwrap()
            .base
            .clone();
        // 트롤(3) — 체력 +2. 진영은 고르지 않으므로 플레이어 액터의 진영 그대로.
        let faction = plain.world().unit(plain.player()).unwrap().def().faction;
        let troll = start(Some(3), None, None);
        let u = troll.world().unit(troll.player()).unwrap();
        assert_eq!(u.def().faction, faction);
        assert_eq!(u.def().race, Some(nexus_sim::RaceId(3)));
        let vit = 1; // stats.base 순서: str, vit, int, agi
        assert_eq!(u.stat_sheet().unwrap().base[vit], base[vit] + 2);
        let save = troll.save_data(String::new());
        assert_eq!((save.race, save.faction), (Some(3), None));
        // 이어 하기는 저장한 종족으로 — 새 게임 값은 무시된다.
        let again = start(Some(1), None, Some(save));
        let u = again.world().unit(again.player()).unwrap();
        assert_eq!(u.def().race, Some(nexus_sim::RaceId(3)));
        // 없는 종족은 버린다.
        let gone = start(Some(99), None, None);
        let u = gone.world().unit(gone.player()).unwrap();
        assert_eq!(u.def().race, None);
    }

    #[test]
    fn the_blacksmith_crafts_stores_and_teleports() {
        let mut s = village();
        let me = s.player();
        assert!(s.auth.world_mut().give_item(me, ItemId(909), 7));
        talk_to(&mut s, "대장장이");
        let view = s.trade_view().unwrap();
        assert!(view.profile.starts_with("젤리만 넉넉하면"));
        let craft = &view.crafts[0];
        assert_eq!(
            craft.recipes[0],
            (
                0,
                String::from("빨간 포션 ×1"),
                String::from("젤리 7/5 · 10 골드"),
                true
            )
        );
        assert!(!craft.recipes[1].3, "숏소드는 레벨 3 부터");
        assert_eq!(view.teleports[0].destinations[0].1, "마을 광장");

        // 제작: 젤리 5 + 10 골드 → 빨간 포션.
        let potions = |s: &PlaySession| {
            s.world()
                .unit(me)
                .unwrap()
                .inventory()
                .bag(BagKind::Consumable)
                .count_of(ItemId(501))
        };
        let before = potions(&s);
        s.trade(TradeAction::Craft {
            craft: CraftId(1),
            recipe: 0,
            times: 1,
        });
        s.tick(DT, None);
        assert_eq!((potions(&s), s.gold()), (before + 1, 90));

        // 창고: 빨간 포션을 맡기고 저장 → 이어 하기에 남는다.
        let slot = s.trade_view().unwrap().storage.unwrap().carried[0].1;
        s.trade(TradeAction::Deposit {
            bag: BagKind::Consumable,
            slot,
            count: 2,
        });
        s.tick(DT, None);
        let stored = s.trade_view().unwrap().storage.unwrap().stored;
        assert_eq!(stored, [(0, String::from("빨간 포션"), 2)]);
        let save = s.save_data(String::new());
        assert_eq!(save.storage, [(0, ItemId(501), 2)]);
        let scene =
            crate::zone_file::from_ron(crate::fixture::text("zones/village.zone.ron")).unwrap();
        let back = PlaySession::start(
            &scene,
            Camera2d::default(),
            GameData::embedded(),
            PlayOptions {
                look: None,
                spawn: None,
                save: Some(save),
                class: None,
                race: None,
                faction: None,
                links: Default::default(),
            },
        )
        .unwrap();
        assert_eq!(
            back.world()
                .unit(back.player())
                .unwrap()
                .storage()
                .count_of(ItemId(501)),
            2
        );

        // 마을 안 텔레포트: 10 골드 → 광장(-22, 0). 멀어지면 창이 닫힌다.
        s.trade(TradeAction::Teleport {
            teleport: TeleportId(1),
            dest: 0,
        });
        s.tick(DT, None);
        assert_eq!(s.world().unit(me).unwrap().pos(), Vec2::new(-22.0, 0.0));
        assert_eq!(s.gold(), 80);
        assert!(s.trade_view().is_none());
    }

    #[test]
    fn the_merchant_can_send_you_to_another_level() {
        let mut s = new_game(None, None);
        talk_to(&mut s, "상인 NPC");
        let tp = &s.trade_view().unwrap().teleports[0];
        assert_eq!(
            tp.destinations,
            [
                (0, String::from("마을"), String::from("무료")),
                (1, String::from("샘플 존"), String::from("30 골드"))
            ]
        );
        s.trade(TradeAction::Teleport {
            teleport: TeleportId(2),
            dest: 0,
        });
        s.tick(DT, None);
        assert_eq!(
            s.take_travel(),
            Some((String::from("village"), Vec2::new(-26.0, 0.0))),
            "다른 레벨은 에디터가 연다"
        );
        assert!(s.log().any(|l| l == "다른 곳으로 떠난다…"));
    }

    // ── 퀘스트 (R5) ──────────────────────────────────────────────────────────

    /// 플레이어 옆에 슬라임(액터 100)을 세우고 그 tick 에 쓰러뜨린다.
    fn slay_slime(s: &mut PlaySession) {
        let me = s.player();
        let near = s.world().unit(me).unwrap().pos() + Vec2::new(1.0, 0.0);
        let def = nexus_sim::UnitDef {
            actor: nexus_sim::ActorType(100),
            faction: nexus_sim::FactionId(201),
            exp_reward: 60,
            ..nexus_sim::UnitDef::default()
        };
        let slime = s.auth.world_mut().spawn_unit(near, 0.0, def);
        // 기본 공격 쿨타임이 있으니 쓰러질 때까지 다시 낸다.
        for _ in 0..40 {
            s.auth.submit(Intent::Attack {
                unit: me,
                target: slime,
                skill: SkillId(1),
            });
            s.tick(DT, None);
            if !s.world().unit(slime).unwrap().is_alive() {
                return;
            }
        }
        panic!("슬라임을 쓰러뜨리지 못했다: {:?}", s.log);
    }

    #[test]
    fn accept_slay_and_report_the_slime_quest() {
        // R5 끝나는 조건: 받기 → 처치 → 보고 → 보상.
        let mut s = new_game(None, None);
        talk_to(&mut s, "상인 NPC");
        let offer = &s.trade_view().unwrap().quests[0];
        assert_eq!(
            (offer.title.as_str(), offer.can_accept),
            ("슬라임 소탕", true)
        );
        s.trade(TradeAction::AcceptQuest(QuestId(1)));
        s.tick(DT, None);
        assert!(s.log().any(|l| l == "퀘스트를 받았다: 슬라임 소탕"));
        assert_eq!(
            s.quest_lines()[0].goals,
            [(String::from("슬라임 처치 0/3"), false)]
        );
        for _ in 0..3 {
            slay_slime(&mut s);
        }
        assert_eq!(s.quest_lines()[0].state, QuestState::Ready);
        assert!(s.log().any(|l| l == "슬라임 소탕 — 보고할 수 있다"));

        // 보고 — 상인에게 다시 말을 걸어 (멀어졌을 수 있다).
        talk_to(&mut s, "상인 NPC");
        let gold = s.gold();
        let exp_before = s.world().unit(s.player()).unwrap().progress();
        s.trade(TradeAction::TurnInQuest(QuestId(1)));
        s.tick(DT, None);
        assert!(s.log().any(|l| l == "퀘스트 완료: 슬라임 소탕"));
        assert_eq!(s.gold(), gold + 100);
        assert_ne!(
            s.world().unit(s.player()).unwrap().progress(),
            exp_before,
            "경험치 80"
        );
        assert!(
            s.quest_lines().iter().all(|q| q.quest != QuestId(1)),
            "끝난 퀘스트는 목록에서 빠진다"
        );
        // 보상 경험치로 레벨 2 — 트리거 4 가 월드 퀘스트 '광장 구경' 을 준다 (데이터가 맞물린다).
        assert!(s.quest_lines().iter().any(|q| q.quest == QuestId(3)));
        let view = s.trade_view().unwrap();
        assert_eq!(view.quests[0].state, QuestState::Completed);
        assert!(!view.quests[0].can_accept, "반복 불가");
    }

    #[test]
    fn quest_progress_is_saved_and_the_sequel_needs_the_first() {
        let mut s = village();
        talk_to(&mut s, "대장장이");
        let sequel = &s.trade_view().unwrap().quests[0];
        assert_eq!(sequel.title, "대장장이의 부탁");
        assert!(!sequel.can_accept, "슬라임 소탕을 끝내야 받는다");

        talk_to(&mut s, "상인 NPC");
        s.trade(TradeAction::AcceptQuest(QuestId(1)));
        s.tick(DT, None);
        slay_slime(&mut s);
        let save = s.save_data(String::new());
        assert_eq!(save.quests, [(QuestId(1), Some((0, vec![1])), 0)]);
        let scene =
            crate::zone_file::from_ron(crate::fixture::text("zones/village.zone.ron")).unwrap();
        let back = PlaySession::start(
            &scene,
            Camera2d::default(),
            GameData::embedded(),
            PlayOptions {
                look: None,
                spawn: None,
                save: Some(save),
                class: None,
                race: None,
                faction: None,
                links: Default::default(),
            },
        )
        .unwrap();
        assert_eq!(
            back.quest_lines()[0].goals,
            [(String::from("슬라임 처치 1/3"), false)],
            "이어 하기에 센 수가 남는다"
        );
    }

    #[test]
    fn reaching_level_two_starts_the_plaza_world_quest() {
        let mut s = new_game(None, None);
        let me = s.player();
        // 레벨 1 → 2 (100) 직전까지 채우고 슬라임 하나(60)로 넘긴다.
        s.auth.world_mut().set_progress(me, Progress::new(1, 99));
        slay_slime(&mut s);
        assert!(
            s.log().any(|l| l == "퀘스트를 받았다: 광장 구경"),
            "{:?}",
            s.log
        );
        assert_eq!(
            s.quest_lines()[0].goals,
            [(String::from("목표 지점에 가기"), false)]
        );
        // 광장(-22, 0)으로 걸어가면 보고 없이 끝난다.
        s.auth.world_mut().set_position(me, Vec2::new(-16.0, 0.0));
        let gold = s.gold();
        s.click(Vec2::new(-22.0, 0.0), 0.01);
        for _ in 0..200 {
            s.tick(DT, None);
        }
        assert!(
            s.log().any(|l| l == "퀘스트 완료: 광장 구경"),
            "{:?}",
            s.log
        );
        assert_eq!(s.gold(), gold + 20);
    }

    // ── 샌드박스 — 부수기·놓기·지형 저장·밤의 습격·조합 ─────────────────────

    const VILLAGE_ZONE: &str = "zones/village.zone.ron";

    fn village_with(save: Option<SaveData>) -> PlaySession {
        let mut s = village_from(crate::fixture::text("zones/village.zone.ron"), save);
        s.set_view(
            crate::level::Levels::load_in(&crate::fixture::root())
                .0
                .view_of("village"),
        );
        s
    }

    /// 아이소로 옮기기 전의 횡스크롤 마을 (`testdata/`) — 중력·땅 파기 같은 횡스크롤 규칙 시험용.
    /// 저장 키는 마을 존 그대로다(같은 존의 차분이 오가는지가 시험의 요점).
    fn side_village_with(save: Option<SaveData>) -> PlaySession {
        let mut s = village_from(include_str!("testdata/village_side.zone.ron"), save);
        s.set_view(ViewMode::Side);
        s
    }

    fn village_from(zone: &str, save: Option<SaveData>) -> PlaySession {
        let scene = crate::zone_file::from_ron(zone).expect("마을 존");
        PlaySession::start(
            &scene,
            Camera2d::default(),
            GameData::embedded(),
            PlayOptions {
                save,
                links: LevelLinks {
                    zone: String::from(VILLAGE_ZONE),
                    ..LevelLinks::default()
                },
                ..PlayOptions::default()
            },
        )
        .unwrap()
    }

    fn settle(s: &mut PlaySession, ticks: u32) {
        for _ in 0..ticks {
            s.tick(DT, None);
        }
    }

    /// 땅을 파고 블록을 놓으면 그 존의 차분으로 저장되고, 같은 존을 다시 열면 그대로다 (존 파일은 그대로).
    #[test]
    fn digging_and_building_in_the_village_are_saved_per_zone_and_come_back() {
        let mut s = side_village_with(None);
        settle(&mut s, 40);
        let me = s.player();
        let p = s.world().unit(me).unwrap().pos();
        assert!(s.world().unit(me).unwrap().is_grounded());
        let tiles = s.world().tiles();
        let below = tiles.world_to_tile(Vec2::new(p.x + 1.0, p.y - 0.5));
        assert!(!tiles.get(below).unwrap().walkable, "발 옆 아래는 땅");
        // 흙은 두 번 쳐야 부서진다 (작업 간격 250ms).
        for _ in 0..2 {
            s.dig_at(Vec2::new(p.x + 1.0, p.y - 0.5));
            settle(&mut s, 6);
        }
        assert!(s.world().tiles().get(below).unwrap().is_empty());
        assert!(s.log().any(|l| l == "흙 을(를) 부쉈다"), "{:?}", s.log);
        assert!(
            s.world()
                .ground_items()
                .any(|(_, g)| g.stack.item == ItemId(4001)),
            "흙 블록이 떨어진다"
        );
        // 광부 특성이 붙는다 — 숨은 특성은 아직 안 보인다.
        let traits = s.trait_lines();
        assert!(traits.iter().any(|t| t.name == "광부" && t.exp == 1));
        assert!(!traits.iter().any(|t| t.name == "거인 사냥꾼"));

        // 가방의 블록을 발판으로 놓는다 — 몸이 걸치지 않는 왼쪽 두 칸 옆.
        s.auth.world_mut().give_item(me, ItemId(4001), 2);
        s.set_collision(nexus_sim::Collision::Platform);
        let up = Vec2::new(p.x - 2.0, p.y + 0.5);
        s.place_at(up);
        settle(&mut s, 2);
        let placed = s.world().tiles().world_to_tile(up);
        let t = s.world().tiles().get(placed).unwrap();
        assert!(t.built && t.level == 1 && t.block == nexus_sim::BlockId(1));

        let save = s.save_data(String::from(VILLAGE_ZONE));
        assert_eq!(save.terrain[VILLAGE_ZONE].cells.len(), 2);
        assert!(save.traits.iter().any(|(id, _)| id.0 == 2));
        // 저장 파일을 거쳐도 같다.
        let save = crate::save_file::from_ron(&crate::save_file::to_ron(&save)).unwrap();

        let back = side_village_with(Some(save.clone()));
        let tiles = back.world().tiles();
        assert!(tiles.get(below).unwrap().is_empty());
        assert_eq!(tiles.get(placed), Some(t));
        assert!(
            back.trait_lines()
                .iter()
                .any(|t| t.name == "광부" && t.exp == 1)
        );
        // 다른 존(키가 다른 존)에서는 마을의 차분이 쓰이지 않지만 버려지지도 않는다.
        let elsewhere = new_game(None, Some(save));
        let kept = elsewhere.save_data(String::from("zones/sample.zone.ron"));
        assert_eq!(kept.terrain[VILLAGE_ZONE].cells.len(), 2);
    }

    /// 아이소 몬스터 5종(액터 160~164) — 플레이어 곁에 세우면 각자 기본 공격(임프는 불꽃 탄, 골렘은 내려찍기)으로 친다.
    #[test]
    fn the_five_iso_monsters_attack_the_player() {
        for actor in 160..=164 {
            let mut s = village_with(None);
            settle(&mut s, 5);
            let me = s.player();
            let p = s.world().unit(me).unwrap().pos();
            let id = s.data.resolve_actor(ActorId::new(actor), ItemKind::Monster);
            assert_eq!(id, ActorId::new(actor), "rules.ron 에 액터 {actor} 가 있다");
            let def = s.data.unit_def(id);
            let foe = s
                .auth
                .world_mut()
                .spawn_unit(p + Vec2::new(1.5, 0.0), 0.0, def);
            let full = s.world().unit(me).unwrap().hp();
            settle(&mut s, 100);
            let hp = s.world().unit(me).unwrap().hp();
            assert!(hp < full, "액터 {actor} 가 플레이어를 친다 ({full} → {hp})");
            assert!(s.world().unit(foe).is_some_and(|u| u.hp() > 0));
        }
    }

    /// 채집물(블록 3~8 — 아이소 마을의 나무·바위·덤불, 생성 월드 노드)은 부서지지 않고 캔다 —
    /// 클릭하면 옆에 가서 캐고, 재료가 가방에 들어온다. 칸은 그대로다.
    #[test]
    fn gatherables_are_harvested_into_the_bag_and_stay() {
        // (블록, 재료) — 참나무·덤불·소나무·바위(들판), 눈 소나무·눈 바위(설원)
        for (block, item) in [(3, 920), (4, 921), (7, 922), (8, 910), (5, 922), (6, 923)] {
            let mut s = village_with(None);
            settle(&mut s, 5);
            let me = s.player();
            let p = s.world().unit(me).unwrap().pos();
            let tiles = s.world().tiles();
            let here = tiles.world_to_tile(p);
            let at = nexus_sim::TileCoord::new(here.x + 1, here.y);
            let center = tiles.tile_center(at);
            s.auth.world_mut().tiles_mut().set(
                at,
                nexus_sim::Tile {
                    walkable: false,
                    block: nexus_sim::BlockId(block),
                    ..nexus_sim::Tile::default()
                },
            );
            // Q 로는 부서지지 않는다
            s.dig_at(center);
            settle(&mut s, 6);
            assert!(!s.world().tiles().get(at).unwrap().walkable);
            // 클릭 — 다가가서 캔다 (가장 긴 2.2초 + 여유)
            s.click(center, 1.0 / 32.0);
            settle(&mut s, 70);
            assert!(
                s.carried(ItemId(item)) > 0,
                "블록 {block} → 재료 {item} — {:?}",
                s.log
            );
            let tile = s.world().tiles().get(at).unwrap();
            assert!(!tile.walkable && tile.block.0 == block, "칸은 그대로");
            assert!(s.log().any(|l| l.starts_with("채집:")));
        }
    }

    /// A 키 — 전사는 앞 부채꼴의 적 둘을 한 번에, 마법사는 커서 쪽으로 마력 탄을 쏜다(직업의 basic_attack).
    #[test]
    fn the_a_key_swings_or_shoots_by_class() {
        let foe = |s: &mut PlaySession, at: Vec2| {
            s.auth.world_mut().spawn_unit(
                at,
                0.0,
                nexus_sim::UnitDef {
                    max_hp: 500,
                    faction: nexus_sim::FactionId(201),
                    ..nexus_sim::UnitDef::default()
                },
            )
        };
        let hurt = |s: &PlaySession, e: Entity| s.world().unit(e).is_some_and(|u| u.hp() < 500);
        // 전사 — 앞 1.2m 에 둘(살짝 벌어져), 뒤에 하나
        let mut s = new_game(Some(ClassId(1)), None);
        let p = s.world().unit(s.player()).unwrap().pos();
        let (a, b, back) = (
            foe(&mut s, p + Vec2::new(1.2, 0.4)),
            foe(&mut s, p + Vec2::new(1.2, -0.4)),
            foe(&mut s, p + Vec2::new(-1.2, 0.0)),
        );
        s.swing(p + Vec2::new(5.0, 0.0));
        s.tick(DT, None);
        assert!(hurt(&s, a) && hurt(&s, b), "{:?}", s.log);
        assert!(!hurt(&s, back), "뒤의 적은 맞지 않는다");
        assert!(
            s.effects.iter().any(|e| e.effect == 12),
            "휘두르기 이펙트(베기 궤적 — 스킬 1 의 cast_fx)"
        );
        // 마법사 — 4m 앞의 적에게 날아가 닿는다
        let mut s = new_game(Some(ClassId(2)), None);
        let p = s.world().unit(s.player()).unwrap().pos();
        let far = foe(&mut s, p + Vec2::new(4.0, 0.0));
        s.swing(p + Vec2::new(8.0, 0.0));
        s.tick(DT, None);
        assert!(!hurt(&s, far), "아직 날아가는 중");
        for _ in 0..10 {
            s.tick(DT, None);
        }
        assert!(hurt(&s, far), "{:?}", s.log);
    }

    /// 손 제작 — B 키로 NPC 없이 창을 열고, 캔 통나무로 나무 판자를 만든다.
    #[test]
    fn hand_crafting_turns_gathered_logs_into_planks() {
        let mut s = new_game(None, None);
        assert!(!s.craft_open());
        let me = s.player();
        assert!(s.auth.world_mut().give_item(me, ItemId(920), 2));
        s.toggle_hand_craft();
        assert!(s.craft_open() && s.hand_crafting());
        assert!(
            s.recipe_values()
                .is_some_and(|r| r.info.contains("만들 수 있다"))
        );
        s.craft_select(0);
        s.craft_selected(1);
        s.tick(DT, None);
        assert_eq!(s.carried(ItemId(4002)), 3, "{:?}", s.log);
        assert_eq!(s.carried(ItemId(920)), 0);
        // ×5 — 재료가 세 번 몫뿐이면 되는 만큼만
        assert!(s.auth.world_mut().give_item(me, ItemId(920), 6));
        s.craft_selected(5);
        s.tick(DT, None);
        assert_eq!(
            (s.carried(ItemId(4002)), s.carried(ItemId(920))),
            (12, 0),
            "{:?}",
            s.log
        );
        s.toggle_hand_craft();
        assert!(!s.craft_open());
    }

    /// 아이소 마을의 나무를 캐다 보면 시들어 어둡게 그려지고, 시든 동안은 캐지지 않는다.
    #[test]
    fn a_withered_node_is_drawn_dark_and_refuses_until_it_regrows() {
        let mut s = village_with(None);
        settle(&mut s, 5);
        let me = s.player();
        let p = s.world().unit(me).unwrap().pos();
        let at = {
            let tiles = s.world().tiles();
            let here = tiles.world_to_tile(p);
            nexus_sim::TileCoord::new(here.x + 1, here.y)
        };
        s.auth.world_mut().tiles_mut().set(
            at,
            nexus_sim::Tile {
                walkable: false,
                block: nexus_sim::BlockId(4),
                ..nexus_sim::Tile::default()
            },
        );
        // 덤불은 한 번 캐면 시든다
        s.auth.submit(Intent::Gather { unit: me, at });
        settle(&mut s, 30);
        assert!(s.world().is_depleted(at));
        let mut props = crate::terrain::ArtLayer::new();
        props.insert(at, crate::scene::ArtId::new(126));
        let (fresh, withered) = s.split_withered(&props).expect("시든 칸이 있다");
        assert!(fresh.is_empty() && withered.contains_key(&at));
        s.auth.submit(Intent::Gather { unit: me, at });
        settle(&mut s, 2);
        assert!(
            s.log().any(|l| l.contains("다시 자랄 때까지")),
            "{:?}",
            s.log
        );
    }

    /// 들판(바이옴 1)의 밤 — 슬라임이 플레이어 둘레로 몰려오고 필드보스가 나타난다. 이름이 붙어 있다.
    #[test]
    fn night_in_the_field_brings_raiders_and_the_field_boss() {
        let mut s = village_with(None);
        s.set_level_rules(
            Some(nexus_sim::BiomeId(1)),
            &crate::sandbox_file::ModeFile::Free,
        );
        assert!(!s.weather_text().is_empty(), "들판에는 날씨가 있다");
        settle(&mut s, 20);
        let before = s.world().unit_count();
        assert_eq!(
            s.world().unit_count(),
            before,
            "낮에는 아무것도 몰려오지 않는다"
        );
        s.set_day_night(true);
        s.set_hour(22.0);
        settle(&mut s, 200);
        let raiders = s
            .world()
            .units()
            .filter(|(_, u)| u.spawned_by() == Some(nexus_sim::SpawnRuleId(1)))
            .count();
        assert!(raiders >= 1, "밤의 습격");
        let boss = s
            .world()
            .units()
            .find(|(_, u)| u.spawned_by() == Some(nexus_sim::SpawnRuleId(2)))
            .map(|(e, _)| e)
            .expect("필드보스");
        assert_eq!(s.name(boss), "들판의 거대 슬라임");
        assert!(
            s.log().any(|l| l == "들판의 거대 슬라임 이(가) 나타났다!"),
            "{:?}",
            s.log
        );
        // 도감 — 아직 보지 못했으니 이름도 숨겨진다.
        assert_eq!(s.boss_codex()[0].0, "???");
    }

    /// 강베기 + 돌 던지기 → 돌풍 베기. 스킬 도감에 보유로 바뀐다.
    #[test]
    fn two_skills_fuse_into_a_new_one() {
        let mut s = new_game(Some(ClassId(1)), None);
        let fusions = s.fusion_lines();
        assert_eq!(fusions.len(), 3);
        assert!(fusions[0].2, "전사는 재료를 둘 다 가졌다");
        assert!(fusions[0].1.contains("돌풍 베기"));
        s.fuse(fusions[0].0);
        s.tick(DT, None);
        assert!(s.log().any(|l| l == "스킬 조합 — 돌풍 베기 을(를) 익혔다"));
        assert!(
            s.codex_lines()
                .iter()
                .any(|(id, _, known)| id.0 == 11 && *known)
        );
        assert!(!s.fusion_lines()[0].2, "이미 가진 결과는 다시 못 만든다");
    }

    /// 8×8 존 — (6, 6) 칸(월드 2.5, 2.5)이 번호 없이 저작한 막힌 칸, 플레이어는 (0.5, 0.5).
    const SMALL_ZONE: &str = "(version: 1, bounds: (min: (-4.0, -4.0), max: (4.0, 4.0)), \
        tiles: (origin: (-4.0, -4.0), tile_size: 1.0, width: 8, height: 8, \
        runs: [(y: 6, x: 6, len: 1, walkable: false, level: 0, ramp: false)]), \
        markers: [(name: \"플레이어\", kind: Player, actor: 0, pos: (0.5, 0.5), size: 0.8, orientation: 0.0)])";

    fn small(view: ViewMode) -> PlaySession {
        let scene = crate::zone_file::from_ron(SMALL_ZONE).expect("존");
        let mut s = PlaySession::start(
            &scene,
            Camera2d::default(),
            GameData::embedded(),
            PlayOptions::default(),
        )
        .unwrap();
        s.set_view(view);
        s
    }

    /// 아이소에서 번호 없는 막힌 칸은 땅이 아니라 물·집·나무 자리라 부술 수 없다. 다른 시점은 그대로 흙.
    #[test]
    fn iso_does_not_treat_unnumbered_walls_as_diggable_ground() {
        let wall = nexus_sim::TileCoord::new(6, 6);
        assert!(small(ViewMode::Quarter).world().block_at(wall).is_some());
        assert!(small(ViewMode::Side).world().block_at(wall).is_some());
        assert_eq!(small(ViewMode::Iso).world().block_at(wall), None);
    }

    /// 아이소에서 놓은 막힌 블록은 상자로 그릴 목록에 오르고, 발판은 한 레벨 높은 칸이 된다.
    #[test]
    fn iso_placed_blocks_become_boxes_and_raised_cells() {
        let mut s = small(ViewMode::Iso);
        s.give(4001, 5);
        s.set_collision(nexus_sim::Collision::Solid);
        s.place_at(Vec2::new(1.5, 0.5));
        for _ in 0..10 {
            s.tick(DT, None);
        }
        s.set_collision(nexus_sim::Collision::Platform);
        s.place_at(Vec2::new(0.5, 1.5));
        for _ in 0..10 {
            s.tick(DT, None);
        }
        let solid = nexus_sim::TileCoord::new(5, 4);
        assert_eq!(
            s.iso_blocks().iter().map(|(c, _)| *c).collect::<Vec<_>>(),
            [solid],
            "{:?}",
            s.log
        );
        let platform = s
            .render_tiles()
            .and_then(|m| m.get(nexus_sim::TileCoord::new(4, 5)))
            .unwrap();
        assert_eq!((platform.walkable, platform.level), (true, 1));
        // 놓은 블록은 다시 부술 수 있다 (번호가 적혀 있다)
        assert_eq!(s.world().block_at(solid), Some(nexus_sim::BlockId(1)));
    }
}
