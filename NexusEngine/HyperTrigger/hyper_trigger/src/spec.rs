//! 게임 명세 — 프롬프트가 만드는 것, 엔진이 조립하는 것.
//!
//! HyperTrigger 의 게임은 **코드가 아니라 이 데이터**다. Claude 는 이 형식의 JSON 을 돌려주고
//! ([`crate::generate`]), 엔진은 그것을 읽어 월드를 세운다 ([`crate::sim::World::from_spec`]).
//! 그래서 생성 결과는 늘 엔진이 아는 범위 안에 있고, 다시 빌드할 필요가 없다.
//!
//! 규약은 엔진 전체와 같다 — **미터, Z-up**, 바닥 윗면이 `z = 0`. 방향은 도(°)로 적는다
//! (사람과 모델이 읽기 쉽게, `0 = +X`, 반시계가 +). 색은 sRGB `0..1`.
//!
//! 필드 문서(`///`)는 그대로 JSON 스키마 설명이 되어 모델에게 간다 — 뜻을 바꾸면 설명도 고칠 것.
//!
//! 읽은 명세는 [`GameSpec::sanitize`] 가 한 번 다듬는다(개수 상한·음수 크기·빈 무기 목록).
//! 모델이 엉뚱한 값을 내도 엔진이 죽지 않게 하는 마지막 문이다.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// 블록 최대 개수 — 넘치면 뒤를 버린다.
pub const MAX_BLOCKS: usize = 3000;
/// 적 최대 수.
pub const MAX_ENEMIES: usize = 150;
/// 광원 최대 수 — 정적 지형에는 구워지므로 많아도 실행 비용이 늘지 않는다(굽는 시간만 는다).
/// 캐릭터를 비추는 실시간 빛은 카메라에 가까운 것만 렌더러 한도까지 보낸다.
pub const MAX_LIGHTS: usize = 256;
/// 무기 최대 수 (숫자키 1~9).
pub const MAX_WEAPONS: usize = 9;
/// 월드 좌표 한계 (m) — 원점에서 이보다 먼 것은 잘라 넣는다.
pub const WORLD_LIMIT: f32 = 1000.0;

/// 게임 하나.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GameSpec {
    /// 게임 제목 (짧게).
    pub title: String,
    /// 한두 문장 소개 — 플레이어에게 보인다.
    pub description: String,
    pub environment: Environment,
    pub player: PlayerSpec,
    /// 플레이어가 가진 무기. 첫 번째를 들고 시작하고 숫자키 1~9 로 바꾼다. 1~9개.
    pub weapons: Vec<WeaponSpec>,
    /// 레벨 지형 — 축 정렬 상자들. 바닥·벽·기둥·계단·엄폐물 전부 상자다.
    /// 플레이어가 서 있을 바닥 상자를 반드시 넣는다 (윗면 z = 0 이 기본 바닥).
    pub blocks: Vec<BlockSpec>,
    pub enemies: Vec<EnemySpec>,
    /// 소품 — 모델 하나씩 (화로·상자·나무·기둥…). 엄폐물·장식. 최대 200개.
    pub props: Vec<PropSpec>,
    /// 점광원. 어두운 장면(ambient 가 낮을 때)에서 분위기를 만든다.
    pub lights: Vec<LightSpec>,
    pub goal: GoalSpec,
}

/// 하늘·조명.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Environment {
    /// 하늘(배경) 색, sRGB 0..1.
    pub sky_color: [f32; 3],
    /// 하늘에서 오는 주변광 색, sRGB 0..1. 낮은 [1,1,1], 밤은 [0.3,0.32,0.45] 정도 (0.2 아래는 거의 검다 — 플레이가 안 보인다).
    /// 지붕 아래·구석은 엔진이 알아서 어둡게 한다(앰비언트 오클루전).
    pub ambient: [f32; 3],
    pub sun: SunSpec,
    pub fog: FogSpec,
    pub style: StyleSpec,
}

/// 화풍.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum Look {
    /// 코믹 잉크 — 굵은 외곽선, 끊긴 명암 단계, 그늘의 빗금 (기본).
    Comic,
    /// 부드러운 명암, 외곽선 없음.
    Clean,
}

/// 그리는 방식 — 코믹 잉크 화풍의 손잡이. `look` 이 Clean 이면 나머지는 쓰지 않는다.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StyleSpec {
    pub look: Look,
    /// 외곽선 색, sRGB 0..1. 보통 거의 검정 [0.06,0.05,0.08].
    pub ink_color: [f32; 3],
    /// 외곽선 굵기 (1080p 화면 기준 픽셀, 1~6). 3 이 굵직한 코믹.
    pub ink_width: f32,
    /// 밝기 단계 수 (2~5). 3 이 기본, 2 는 강한 명암.
    pub bands: u32,
    /// 가장 어두운 그늘의 빗금 진하기 (0 = 없음, 1 = 진함).
    pub hatching: f32,
    /// 가장 어두운 그늘에 곱하는 색, sRGB 0..1. 푸른·보랏빛 그늘이면 코믹스럽다 [0.72,0.7,0.92]. 흰색이면 틀지 않음.
    pub shade_tint: [f32; 3],
    /// 채도 배수 (0.5~1.8). 코믹은 1.15 안팎.
    pub saturation: f32,
}

impl StyleSpec {
    /// 코믹 잉크 기본값.
    #[must_use]
    pub fn comic() -> Self {
        Self {
            look: Look::Comic,
            ink_color: [0.06, 0.05, 0.08],
            ink_width: 3.0,
            bands: 3,
            hatching: 0.7,
            shade_tint: [0.72, 0.7, 0.92],
            saturation: 1.15,
        }
    }

    /// 부드러운 명암 — 화풍이 생기기 전의 모습 (예전 파일을 읽을 때 이것을 넣는다).
    #[must_use]
    pub fn clean() -> Self {
        Self {
            look: Look::Clean,
            ..Self::comic()
        }
    }

    #[must_use]
    pub fn comic_on(&self) -> bool {
        self.look == Look::Comic
    }
}

/// 해(또는 달) — 방향이 있는 빛. 지형이 그림자를 드리운다.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SunSpec {
    /// 지평선에서 올려다본 높이 (도, 0~90). 낮게 두면 그림자가 길다.
    pub elevation_deg: f32,
    /// 해가 있는 쪽 (도, 0 = +X, 반시계가 +).
    pub azimuth_deg: f32,
    /// 색, sRGB 0..1. 한낮은 흰색, 노을은 주황.
    pub color: [f32; 3],
    /// 세기 (0 = 해 없음 — 실내·밤, 1 = 맑은 낮, 최대 3).
    pub intensity: f32,
}

/// 거리 안개 — 멀수록 이 색으로 덮인다.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FogSpec {
    /// 색, sRGB 0..1. 보통 하늘 색과 같게.
    pub color: [f32; 3],
    /// 안개가 시작하는 거리 (m).
    pub start: f32,
    /// 완전히 덮이는 거리 (m). 0 이면 안개 없음.
    pub end: f32,
}

impl SunSpec {
    /// 맑은 낮 — 예전 파일(해가 없던 형식)을 읽을 때도 이것을 넣는다.
    #[must_use]
    pub fn day() -> Self {
        Self {
            elevation_deg: 52.0,
            azimuth_deg: 220.0,
            color: [1.0, 0.96, 0.88],
            intensity: 1.0,
        }
    }

    /// 해 쪽을 가리키는 단위 벡터 (월드, Z-up).
    #[must_use]
    pub fn direction(&self) -> [f32; 3] {
        let (se, ce) = self.elevation_deg.to_radians().sin_cos();
        let (sa, ca) = self.azimuth_deg.to_radians().sin_cos();
        [ce * ca, ce * sa, se]
    }
}

impl FogSpec {
    /// 안개 없음.
    #[must_use]
    pub fn none(color: [f32; 3]) -> Self {
        Self {
            color,
            start: 0.0,
            end: 0.0,
        }
    }

    /// 켜져 있나 — 끝이 시작보다 뒤에 있어야 한다.
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.end > 0.0 && self.end > self.start
    }
}

/// 플레이어.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PlayerSpec {
    /// 시작 위치 — 발 밑 [x, y, z] (m). 바닥 상자 윗면 위에 둔다.
    pub spawn: [f32; 3],
    /// 시작 방향 (도, 0 = +X, 반시계가 +).
    pub yaw_deg: f32,
    /// 최대 체력.
    pub health: u32,
    /// 걷는 속도 (m/s, 보통 5~8).
    pub move_speed: f32,
    /// 점프 초속도 (m/s, 보통 5~7). 0 이면 점프 없음.
    pub jump_speed: f32,
    /// 이동 능력 — 달리기·회피·공중 점프·호버·그래플.
    pub moves: MoveSpec,
}

/// 이동 능력. 0 이면 그 능력이 없다.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MoveSpec {
    /// 달리기 속도 (m/s, Shift — 앞으로 갈 때만, 보통 걷기의 1.5~1.8배). 0 이면 없음.
    pub sprint_speed: f32,
    /// 회피 거리 (m, Ctrl — 누르는 방향으로 순간 이동하듯 미끄러지고 그동안 적 탄을 피한다, 보통 4~6). 0 이면 없음.
    pub dodge_distance: f32,
    /// 회피 재사용 대기 (초, 보통 0.8~1.5).
    pub dodge_cooldown: f32,
    /// 공중 점프 횟수 (0 = 없음, 1 = 더블 점프, 최대 5). 땅에 닿으면 다시 찬다.
    pub air_jumps: u32,
    /// 호버 연료 (초, 공중에서 Space 를 누르고 있으면 떠 있는다, 땅에서 다시 찬다). 0 이면 없음.
    pub hover_seconds: f32,
    /// 그래플 사거리 (m, E — 조준한 벽·천장에 갈고리를 걸고 끌려간다). 0 이면 없음.
    pub grapple_range: f32,
    /// 난간 오르기 높이 (m, 공중에서 벽에 닿으면 윗면으로 올라선다 — 낮으면 뛰어넘는다, 보통 2). 0 이면 없음.
    pub mantle_height: f32,
    /// 벽 오르기 높이 (m, 벽을 보고 앞 + Space 를 누르고 있으면 타고 오른다, 보통 2). 0 이면 없음.
    pub climb_height: f32,
    /// 벽 달리기 시간 (초, 달리며 뛰어 옆 벽에 붙으면 벽을 따라 달린다, 보통 1.2). 0 이면 없음.
    pub wall_run_seconds: f32,
    /// 슬라이딩 거리 (m, 달리다 C — 낮게 미끄러진다, 보통 6). 0 이면 없음. 앉기(C)는 늘 있다.
    pub slide_distance: f32,
}

impl MoveSpec {
    /// 걷기 속도에 맞춘 기본값 — 예전 파일(이동 능력이 없던 형식)을 읽을 때. 호버·그래플·벽 타기는 없다(난간 오르기는 있다).
    #[must_use]
    pub fn basic(move_speed: f32) -> Self {
        Self {
            sprint_speed: move_speed * 1.6,
            dodge_distance: 4.5,
            dodge_cooldown: 1.0,
            air_jumps: 1,
            hover_seconds: 0.0,
            grapple_range: 0.0,
            mantle_height: 2.0,
            climb_height: 0.0,
            wall_run_seconds: 0.0,
            slide_distance: 6.0,
        }
    }

    /// 시작 게임 — 모든 능력을 켠다.
    #[must_use]
    pub fn all(move_speed: f32) -> Self {
        Self {
            hover_seconds: 1.5,
            grapple_range: 35.0,
            climb_height: 2.0,
            wall_run_seconds: 1.2,
            ..Self::basic(move_speed)
        }
    }
}

/// 탄이 나가는 방식 — 즉발(히트스캔)이거나, 눈에 보이게 날아가는 투사체.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ShotSpec {
    /// 탄속 (m/s). 0 = 즉발(히트스캔 — 아래 값은 쓰지 않음). 로켓 30, 유탄 20, 플라즈마 40, 적의 피할 수 있는 탄 12~18 정도.
    pub speed: f32,
    /// 중력 (0 = 곧게, 1 = 포물선 — 유탄).
    pub gravity: f32,
    /// 폭발 반경 (m). 0 = 폭발 없음. 로켓 4, 유탄 4.5 정도.
    pub blast_radius: f32,
    /// 지형에 튕기는 횟수 (유탄 2 정도). 다 튕기면 다음에 닿을 때 터지거나 사라진다. 적에게는 바로 터진다.
    pub bounces: u32,
    /// 탄 굵기 — 반지름 (m). 보통 0.08~0.2. 클수록 잘 맞는다.
    pub size: f32,
    /// 빛나는 탄 색, sRGB 0..1.
    pub color: [f32; 3],
    /// 날아가는 탄 모델 이름. 빈 문자열이면 빛나는 공(즉발도 빈 문자열). 있는 모델: "projectile_grenade"(구르는 유탄),
    /// "projectile_rocket"(꼬리날개 로켓 — 불꽃·연기 꼬리), "projectile_plasma"(에너지 덩어리 — 탄 색으로 물든다).
    pub model: String,
}

/// 탄의 성질에 어울리는 모델 (모델 필드가 없던 파일용).
#[must_use]
pub fn projectile_model_for(speed: f32, gravity: f32, blast_radius: f32) -> &'static str {
    if speed <= 0.0 {
        ""
    } else if blast_radius <= 0.0 {
        "projectile_plasma"
    } else if gravity > 0.0 {
        "projectile_grenade"
    } else {
        "projectile_rocket"
    }
}

/// 투사체 (2026-12-24 추가) — 예전 무기·적은 모두 즉발, 탄 모델이 없으면 성질에 맞는 것으로.
fn upgrade_shot(owner: &mut serde_json::Map<String, serde_json::Value>) {
    let shot = owner
        .entry("shot")
        .or_insert_with(|| serde_json::to_value(ShotSpec::hitscan()).unwrap_or_default());
    if let Some(shot) = shot.as_object_mut()
        && !shot.contains_key("model")
    {
        let num = |k: &str| {
            shot.get(k)
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(0.0) as f32
        };
        let name = projectile_model_for(num("speed"), num("gravity"), num("blast_radius"));
        shot.insert("model".into(), serde_json::json!(name));
    }
}

impl ShotSpec {
    /// 즉발.
    #[must_use]
    pub fn hitscan() -> Self {
        Self {
            speed: 0.0,
            gravity: 0.0,
            blast_radius: 0.0,
            bounces: 0,
            size: 0.1,
            color: [1.0, 0.7, 0.3],
            model: String::new(),
        }
    }

    /// 곧게 날아가는 에너지 탄.
    #[must_use]
    pub fn bolt(speed: f32) -> Self {
        Self {
            speed,
            model: String::from("projectile_plasma"),
            ..Self::hitscan()
        }
    }

    #[must_use]
    pub fn flies(&self) -> bool {
        self.speed > 0.0
    }

    fn sanitize(&mut self) {
        self.speed = finite(self.speed, 0.0);
        self.speed = if self.speed <= 0.0 {
            0.0
        } else {
            self.speed.clamp(3.0, 400.0)
        };
        self.gravity = finite(self.gravity, 0.0).clamp(0.0, 3.0);
        self.blast_radius = finite(self.blast_radius, 0.0).clamp(0.0, 20.0);
        self.bounces = self.bounces.min(20);
        self.size = finite(self.size, 0.1).clamp(0.02, 1.0);
        self.color = color(self.color);
        if !model_name_ok(&self.model) {
            self.model.clear(); // 빛나는 공으로
        }
    }
}

/// 무기의 속성. 물리는 상태를 걸지 않고, 불붙은 적을 터뜨린다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum Element {
    /// 물리 — 상태 없음. 불붙은 적을 맞히면 폭발.
    Physical,
    /// 불 — 화상(지속 피해). 감전된 적과 만나면 방사능.
    Fire,
    /// 냉기 — 한기(느려짐).
    Cold,
    /// 전기 — 감전(실드에 강함).
    Shock,
    /// 바이러스 — 감염(적의 공격이 약해짐). 감전된 적과 만나면 전자전(기절·약화).
    Virus,
}

impl Element {
    pub const ALL: [Self; 5] = [
        Self::Physical,
        Self::Fire,
        Self::Cold,
        Self::Shock,
        Self::Virus,
    ];

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Physical => "물리",
            Self::Fire => "불",
            Self::Cold => "냉기",
            Self::Shock => "전기",
            Self::Virus => "바이러스",
        }
    }

    /// 걸리는 상태의 이름 (물리는 없음).
    #[must_use]
    pub fn status(self) -> &'static str {
        match self {
            Self::Physical => "",
            Self::Fire => "화상",
            Self::Cold => "한기",
            Self::Shock => "감전",
            Self::Virus => "감염",
        }
    }

    /// 상태가 이어지는 시간 (초).
    #[must_use]
    pub fn status_seconds(self) -> f32 {
        match self {
            Self::Physical => 0.0,
            Self::Virus => 8.0,
            _ => 5.0,
        }
    }

    /// 화면 그림 이름 (`ui/images/<이름>.png`).
    #[must_use]
    pub fn icon(self) -> &'static str {
        match self {
            Self::Physical => "el_physical",
            Self::Fire => "el_fire",
            Self::Cold => "el_cold",
            Self::Shock => "el_shock",
            Self::Virus => "el_virus",
        }
    }

    /// 이펙트 색, sRGB 0..1.
    #[must_use]
    pub fn color(self) -> [f32; 3] {
        match self {
            Self::Physical => [1.0, 0.92, 0.55],
            Self::Fire => [1.0, 0.45, 0.12],
            Self::Cold => [0.45, 0.85, 1.0],
            Self::Shock => [1.0, 0.95, 0.25],
            Self::Virus => [0.45, 1.0, 0.3],
        }
    }
}

/// 무기 등급 — 옵션 개수를 정한다. 피해는 등급과 상관없다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rarity {
    #[default]
    Common,
    Uncommon,
    Rare,
    Epic,
    Legendary,
}

impl Rarity {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Common => "일반",
            Self::Uncommon => "고급",
            Self::Rare => "희귀",
            Self::Epic => "영웅",
            Self::Legendary => "전설",
        }
    }

    /// 등급 띠 그림 이름.
    #[must_use]
    pub fn strip(self) -> &'static str {
        match self {
            Self::Common => "strip_common",
            Self::Uncommon => "strip_uncommon",
            Self::Rare => "strip_rare",
            Self::Epic => "strip_epic",
            Self::Legendary => "strip_legendary",
        }
    }

    /// 빛기둥 색, sRGB 0..1.
    #[must_use]
    pub fn color(self) -> [f32; 3] {
        match self {
            Self::Common => [0.72, 0.74, 0.77],
            Self::Uncommon => [0.37, 0.82, 0.41],
            Self::Rare => [0.29, 0.64, 1.0],
            Self::Epic => [0.69, 0.42, 1.0],
            Self::Legendary => [1.0, 0.69, 0.18],
        }
    }
}

/// 무기에 붙은 옵션 — 옵션 표(`options.rs`)의 번호와 굴린 값.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WeaponOption {
    pub id: String,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub values: std::collections::BTreeMap<String, f32>,
}

/// 무기 하나.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WeaponSpec {
    pub name: String,
    /// 한 발(산탄이면 한 알) 피해.
    pub damage: u32,
    /// 초당 발사 수 (권총 3, 소총 8, 산탄총 1.2 정도).
    pub fire_rate: f32,
    /// 사거리 (m).
    pub range: f32,
    /// 탄 퍼짐 (도). 0 이면 정확.
    pub spread_deg: f32,
    /// 한 번에 나가는 알 수 (산탄총 6~10, 나머지 1).
    pub pellets: u32,
    /// 총 색 (모델이 없을 때 그리는 상자 총), sRGB 0..1.
    pub color: [f32; 3],
    /// 1인칭 총 모델 이름. 빈 문자열이면 상자 총. 성능에 맞는 것을 고른다:
    /// "weapon_pistol"(권총), "weapon_smg"(기관단총), "weapon_assault_rifle"(돌격소총),
    /// "weapon_shotgun"(펌프 산탄총), "weapon_sniper_rifle"(볼트액션 저격소총),
    /// "weapon_grenade_launcher"(펌프 유탄 발사기), "weapon_rocket_launcher"(로켓 발사기), "weapon_plasma_rifle"(에너지 소총).
    pub model: String,
    /// 탄창 크기 (0 = 무한 — 재장전 없음). 권총 12, 기관단총 30, 소총 30, 산탄총 6, 저격 5 정도.
    pub magazine: u32,
    /// 재장전 시간 (초). 권총 1.2, 기관단총 1.6, 소총 1.8, 산탄총 2.4, 저격 2.6 정도.
    pub reload_seconds: f32,
    /// 재장전 방식 — 손 동작이 달라진다. 권총 Pistol, 기관단총·소총·로켓·플라즈마 Mag, 산탄총·유탄 발사기 Pump, 볼트 저격 Bolt.
    pub reload_style: ReloadStyle,
    /// 속성 — 상태를 걸고 다른 속성과 만나 반응한다. 무기마다 다르게 주면 바꿔 들 이유가 생긴다.
    pub element: Element,
    /// 탄이 나가는 방식.
    pub shot: ShotSpec,
    /// 붙은 옵션 — Claude 에게는 보이지 않는다(고친 뒤에도 [`GameSpec::keep_options`] 가 이어 준다).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(skip)]
    pub options: Vec<WeaponOption>,
    /// 등급 — 전리품이 있는 게임에서 뽑기가 채운다. `game.json` 에는 적지 않는다.
    #[serde(skip)]
    #[schemars(skip)]
    pub rarity: Rarity,
    /// 끼운 부품이 손맛에 주는 것 — 역시 `game.json` 에는 적지 않는다.
    #[serde(skip)]
    #[schemars(skip)]
    pub tune: crate::parts::Tune,
}

/// 재장전 방식 (1인칭 손 동작).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ReloadStyle {
    /// 탄창 갈아 끼우기.
    Mag,
    /// 권총 — 탄창 + 슬라이드.
    Pistol,
    /// 펌프 — 한 발씩 넣고 펌프 당기기.
    Pump,
    /// 볼트 — 쏠 때마다 볼트를 당긴다.
    Bolt,
}

/// 모델에 어울리는 재장전 방식.
#[must_use]
pub fn reload_style_for(model: &str) -> ReloadStyle {
    match model {
        "weapon_pistol" => ReloadStyle::Pistol,
        "weapon_shotgun" | "weapon_grenade_launcher" => ReloadStyle::Pump,
        "weapon_sniper_rifle" => ReloadStyle::Bolt,
        _ => ReloadStyle::Mag,
    }
}

/// 모델에 어울리는 `(탄창, 재장전 초)` — 탄창이 없던 예전 파일을 읽을 때.
#[must_use]
pub fn magazine_for(model: &str) -> (u32, f32) {
    match model {
        "weapon_pistol" => (12, 1.2),
        "weapon_smg" => (30, 1.6),
        "weapon_shotgun" => (6, 2.4),
        "weapon_sniper_rifle" => (5, 2.6),
        "weapon_grenade_launcher" => (4, 2.4),
        "weapon_rocket_launcher" => (3, 2.6),
        "weapon_plasma_rifle" => (25, 1.8),
        _ => (30, 1.8),
    }
}

/// 소품 하나 — 겉모습은 모델, 막히는 소품은 모델 크기만 한 상자로 판정한다.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PropSpec {
    /// 모델 이름 — 요청 끝에 적힌 "쓸 수 있는 소품 모델" 중에서.
    pub model: String,
    /// 발밑 [x, y, z] (m) — 상자 윗면 위에.
    pub pos: [f32; 3],
    /// 돌린 방향 (도, 0 = +X, 반시계 +).
    pub yaw_deg: f32,
    /// 키 (m) — 모델을 이 높이로 늘이고 줄인다. 0 이면 모델의 원래 키.
    pub height: f32,
    /// 막힘 — true 면 지나갈 수 없고 총알도 막는다(엄폐물).
    pub solid: bool,
}

/// 소품 수 상한.
pub const MAX_PROPS: usize = 200;

/// 무기 성능에 어울리는 모델 — 모델 이름이 없던 예전 파일을 읽을 때.
#[must_use]
pub fn weapon_model_for(pellets: u32, fire_rate: f32, range: f32) -> &'static str {
    if pellets > 1 {
        "weapon_shotgun"
    } else if range >= 100.0 && fire_rate <= 1.5 {
        "weapon_sniper_rifle"
    } else if fire_rate >= 10.0 {
        "weapon_smg"
    } else if fire_rate >= 4.0 {
        "weapon_assault_rifle"
    } else {
        "weapon_pistol"
    }
}

/// 축 정렬 상자 — 지형 한 조각.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BlockSpec {
    /// 상자 중심 [x, y, z] (m).
    pub center: [f32; 3],
    /// 크기 [가로 x, 세로 y, 높이 z] (m). 바닥은 예: center [0,0,-0.5], size [60,60,1].
    pub size: [f32; 3],
    /// 색, sRGB 0..1.
    pub color: [f32; 3],
    /// 표면 텍스처 이름 (예: "brick"). 무늬만 입히고 색은 color 를 따른다. 빈 문자열이면 단색.
    pub texture: String,
}

/// 적 하나. 플레이어를 보면 다가와 쏜다.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EnemySpec {
    pub name: String,
    /// 시작 위치 — 발 밑 [x, y, z] (m).
    pub pos: [f32; 3],
    pub health: u32,
    /// 이동 속도 (m/s). 0 이면 제자리에서만 쏘는 포탑.
    pub speed: f32,
    /// 한 발 피해.
    pub damage: u32,
    /// 쏘는 거리 (m). 3.5 이하면 총이 아니라 근접 공격 — 붙어서 때리고, 탄창을 갈지 않는다.
    pub attack_range: f32,
    /// 초당 공격 수.
    pub fire_rate: f32,
    /// 명중률 0..1 (가까울수록 이 값에 가깝다).
    pub accuracy: f32,
    /// 키 (m, 사람 1.8). 폭은 키의 0.4배.
    pub height: f32,
    /// 몸 색, sRGB 0..1 (상자로 그릴 때).
    pub color: [f32; 3],
    /// 겉모습 모델 이름. 빈 문자열이면 상자. 판정은 모델과 상관없이 상자다.
    /// 있는 모델: "bot_training"(연습용 봇 — 흰·주황 장갑, 한 바퀴로 굴러다님, 1.76m),
    /// "bot_trooper"(이족 보행 경비 봇 — 회색 장갑·붉은 바이저, 기본 병사, 1.82m),
    /// "bot_heavy"(중장갑 헤비 봇 — 두꺼운 장갑·노란 경고 띠, 탱커·엘리트, 1.94m),
    /// "bot_assassin"(암살자 — 팔의 칼날로 베는 근접 엘리트, 1.89m), "bot_shield"(방패 봇 — 에너지 방패, 2.08m),
    /// "beast_gnawer"(작은 짐승, 1.0m), "beast_brute"(큰 짐승, 2.4m) — 둘 다 근접이고 organic 을 켠다,
    /// "bot_sniper"(저격 봇 — 긴 레일건, 1.95m), "bot_boss_spider"(네 발 거미 보스, 2.19m),
    /// "bot_boss_titan"(거대 메크 보스, 2.86m).
    pub model: String,
    /// 정면에서 맞은 피해를 막는 비율 0..0.95 — 방패. 0 이면 없음. 방패를 든 적은 천천히 돌아서 옆·뒤로 돌아가면 뚫린다.
    pub guard: f32,
    /// 실드 — 체력보다 먼저 깎인다. 0 이면 없음. 전기와 전자전에 약하다.
    pub shield: u32,
    /// 생체류인가 (방사능에 약하고 기절하지 않는다). 봇은 false.
    pub organic: bool,
    /// 탄이 나가는 방식. 즉발은 명중률로만 정해져 피할 수 없고, 투사체는 보고 피할 수 있다.
    pub shot: ShotSpec,
}

/// 점광원.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LightSpec {
    /// 위치 [x, y, z] (m).
    pub pos: [f32; 3],
    /// 색, sRGB 0..1.
    pub color: [f32; 3],
    /// 빛이 닿는 거리 (m).
    pub radius: f32,
    /// 세기 (보통 1~3).
    pub intensity: f32,
}

/// 이기는 조건의 종류.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum GoalKind {
    /// 적을 모두 쓰러뜨린다.
    KillAll,
    /// 목표 지점(center, radius)에 닿는다.
    Reach,
    /// seconds 초 동안 살아남는다.
    Survive,
}

/// 이기는 조건.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GoalSpec {
    pub kind: GoalKind,
    /// Reach 의 목표 지점 [x, y, z] (그 밖의 종류는 아무 값).
    pub center: [f32; 3],
    /// Reach 의 반경 (m).
    pub radius: f32,
    /// Survive 의 시간 (초).
    pub seconds: f32,
    /// 화면에 보일 목표 설명 (예: "모든 적을 처치하라").
    pub text: String,
}

impl GameSpec {
    /// 이름이 같은 무기의 옵션을 `old` 에서 이어받는다 — Claude 가 돌려준 명세에는 옵션이 없다.
    pub fn keep_options(&mut self, old: &Self) {
        for w in &mut self.weapons {
            if w.options.is_empty()
                && let Some(o) = old.weapons.iter().find(|o| o.name == w.name)
            {
                w.options.clone_from(&o.options);
            }
        }
    }

    /// 새 프로젝트의 시작 게임 — 작은 연습장. 프롬프트 없이도 바로 돌려 볼 수 있게.
    #[must_use]
    pub fn starter() -> Self {
        let floor = [0.32, 0.34, 0.38];
        let wall = [0.55, 0.57, 0.62];
        let crate_c = [0.62, 0.45, 0.26];
        let mut blocks = vec![BlockSpec {
            center: [0.0, 0.0, -0.5],
            size: [40.0, 40.0, 1.0],
            color: floor,
            texture: String::from("concrete"),
        }];
        // 둘레 벽
        for (center, size) in [
            ([0.0, 20.5, 2.0], [42.0, 1.0, 4.0]),
            ([0.0, -20.5, 2.0], [42.0, 1.0, 4.0]),
            ([20.5, 0.0, 2.0], [1.0, 40.0, 4.0]),
            ([-20.5, 0.0, 2.0], [1.0, 40.0, 4.0]),
        ] {
            blocks.push(BlockSpec {
                center,
                size,
                color: wall,
                texture: String::from("brick"),
            });
        }
        // 엄폐물·단
        for (center, size) in [
            ([6.0, 3.0, 0.6], [1.2, 1.2, 1.2]),
            ([6.0, -4.0, 0.6], [1.2, 3.0, 1.2]),
            ([12.0, 0.0, 1.0], [4.0, 6.0, 2.0]),
            ([-8.0, 8.0, 1.5], [2.0, 2.0, 3.0]),
            ([-8.0, -8.0, 1.5], [2.0, 2.0, 3.0]),
        ] {
            blocks.push(BlockSpec {
                center,
                size,
                color: crate_c,
                texture: String::from("wood"),
            });
        }
        let enemy = |name: &str, pos: [f32; 3], model: &str| EnemySpec {
            name: name.to_owned(),
            pos,
            health: 60,
            speed: 2.5,
            damage: 6,
            attack_range: 18.0,
            fire_rate: 0.8,
            accuracy: 0.45,
            height: 1.8,
            color: [0.78, 0.24, 0.22],
            model: model.to_owned(),
            guard: 0.0,
            shield: 0,
            organic: false,
            shot: ShotSpec::hitscan(),
        };
        Self {
            title: String::from("연습장"),
            description: String::from(
                "벽으로 둘러싸인 작은 연습장. 프롬프트로 원하는 게임을 설명해 보세요.",
            ),
            environment: Environment {
                sky_color: [0.52, 0.68, 0.86],
                ambient: [1.0, 1.0, 1.0],
                sun: SunSpec::day(),
                fog: FogSpec {
                    color: [0.62, 0.74, 0.88],
                    start: 30.0,
                    end: 140.0,
                },
                style: StyleSpec::comic(),
            },
            player: PlayerSpec {
                spawn: [-15.0, 0.0, 0.0],
                yaw_deg: 0.0,
                health: 100,
                move_speed: 6.0,
                jump_speed: 6.0,
                moves: MoveSpec::all(6.0),
            },
            weapons: vec![
                WeaponSpec {
                    name: String::from("소총"),
                    damage: 18,
                    fire_rate: 8.0,
                    range: 120.0,
                    spread_deg: 0.8,
                    pellets: 1,
                    color: [0.2, 0.22, 0.25],
                    model: String::from("weapon_assault_rifle"),
                    magazine: 30,
                    reload_seconds: 1.8,
                    reload_style: ReloadStyle::Mag,
                    element: Element::Fire,
                    options: Vec::new(),
                    rarity: Rarity::Common,
                    tune: crate::parts::Tune::default(),
                    shot: ShotSpec::hitscan(),
                },
                WeaponSpec {
                    name: String::from("산탄총"),
                    damage: 9,
                    fire_rate: 1.2,
                    range: 30.0,
                    spread_deg: 6.0,
                    pellets: 8,
                    color: [0.42, 0.28, 0.18],
                    model: String::from("weapon_shotgun"),
                    magazine: 6,
                    reload_seconds: 2.4,
                    reload_style: ReloadStyle::Pump,
                    element: Element::Physical,
                    options: Vec::new(),
                    rarity: Rarity::Common,
                    tune: crate::parts::Tune::default(),
                    shot: ShotSpec::hitscan(),
                },
                WeaponSpec {
                    name: String::from("유탄 발사기"),
                    damage: 70,
                    fire_rate: 1.2,
                    range: 80.0,
                    spread_deg: 0.0,
                    pellets: 1,
                    color: [0.25, 0.32, 0.2],
                    model: String::from("weapon_grenade_launcher"),
                    magazine: 4,
                    reload_seconds: 2.4,
                    reload_style: ReloadStyle::Pump,
                    element: Element::Virus,
                    options: Vec::new(),
                    rarity: Rarity::Common,
                    tune: crate::parts::Tune::default(),
                    shot: ShotSpec {
                        speed: 22.0,
                        gravity: 1.0,
                        blast_radius: 4.5,
                        bounces: 2,
                        size: 0.1,
                        color: [0.55, 1.0, 0.35],
                        model: String::from("projectile_grenade"),
                    },
                },
                WeaponSpec {
                    name: String::from("로켓 발사기"),
                    damage: 90,
                    fire_rate: 0.9,
                    range: 150.0,
                    spread_deg: 0.0,
                    pellets: 1,
                    color: [0.3, 0.2, 0.18],
                    model: String::from("weapon_rocket_launcher"),
                    magazine: 3,
                    reload_seconds: 2.6,
                    reload_style: ReloadStyle::Mag,
                    element: Element::Cold,
                    options: Vec::new(),
                    rarity: Rarity::Common,
                    tune: crate::parts::Tune::default(),
                    shot: ShotSpec {
                        speed: 32.0,
                        gravity: 0.0,
                        blast_radius: 4.0,
                        bounces: 0,
                        size: 0.12,
                        color: [1.0, 0.55, 0.2],
                        model: String::from("projectile_rocket"),
                    },
                },
                WeaponSpec {
                    name: String::from("플라즈마 소총"),
                    damage: 22,
                    fire_rate: 5.0,
                    range: 90.0,
                    spread_deg: 0.6,
                    pellets: 1,
                    color: [0.5, 0.45, 0.6],
                    model: String::from("weapon_plasma_rifle"),
                    magazine: 25,
                    reload_seconds: 1.8,
                    reload_style: ReloadStyle::Mag,
                    element: Element::Shock,
                    options: Vec::new(),
                    rarity: Rarity::Common,
                    tune: crate::parts::Tune::default(),
                    shot: ShotSpec {
                        color: [0.75, 0.35, 1.0],
                        ..ShotSpec::bolt(45.0)
                    },
                },
            ],
            blocks,
            enemies: vec![
                enemy("연습 봇 1", [14.0, 6.0, 0.0], "bot_training"),
                enemy("연습 봇 2", [14.0, -6.0, 0.0], "bot_training"),
                // 보고 피할 수 있는 느린 플라즈마를 쏜다
                EnemySpec {
                    health: 120,
                    speed: 1.6,
                    damage: 14,
                    shot: ShotSpec {
                        size: 0.16,
                        color: [0.75, 0.35, 1.0],
                        ..ShotSpec::bolt(14.0)
                    },
                    shield: 60,
                    ..enemy("헤비 봇", [12.0, 0.0, 2.0], "bot_heavy")
                },
            ],
            props: Vec::new(),
            lights: Vec::new(),
            goal: GoalSpec {
                kind: GoalKind::KillAll,
                center: [0.0, 0.0, 0.0],
                radius: 2.0,
                seconds: 60.0,
                text: String::from("모든 적을 처치하라"),
            },
        }
    }

    /// 엔진이 감당할 수 있게 다듬는다 — 개수 상한, 음수·0 크기, 빈 무기 목록, 범위 밖 좌표.
    /// 고친 것을 사람이 읽을 문장으로 돌려준다(없으면 빈 목록).
    pub fn sanitize(&mut self) -> Vec<String> {
        let mut notes = Vec::new();
        if self.blocks.len() > MAX_BLOCKS {
            notes.push(format!(
                "블록 {}개 중 {MAX_BLOCKS}개만 씀",
                self.blocks.len()
            ));
            self.blocks.truncate(MAX_BLOCKS);
        }
        if self.enemies.len() > MAX_ENEMIES {
            notes.push(format!(
                "적 {}명 중 {MAX_ENEMIES}명만 씀",
                self.enemies.len()
            ));
            self.enemies.truncate(MAX_ENEMIES);
        }
        if self.lights.len() > MAX_LIGHTS {
            notes.push(format!(
                "광원 {}개 중 {MAX_LIGHTS}개만 씀",
                self.lights.len()
            ));
            self.lights.truncate(MAX_LIGHTS);
        }
        if self.props.len() > MAX_PROPS {
            notes.push(format!("소품 {}개 중 {MAX_PROPS}개만 씀", self.props.len()));
            self.props.truncate(MAX_PROPS);
        }
        let before = self.props.len();
        self.props
            .retain(|p| !p.model.is_empty() && model_name_ok(&p.model));
        if self.props.len() < before {
            notes.push(format!(
                "모델 이름이 잘못된 소품 {}개를 뺌",
                before - self.props.len()
            ));
        }
        for p in &mut self.props {
            p.pos = point(p.pos);
            p.yaw_deg = finite(p.yaw_deg, 0.0);
            // 0 은 모델 그대로
            p.height = finite(p.height, 0.0).clamp(0.0, 30.0);
        }
        if self.weapons.len() > MAX_WEAPONS {
            self.weapons.truncate(MAX_WEAPONS);
            notes.push(format!("무기는 {MAX_WEAPONS}개까지"));
        }
        if self.weapons.is_empty() {
            self.weapons = Self::starter().weapons;
            notes.push(String::from("무기가 없어 기본 무기를 넣음"));
        }
        let before = self.blocks.len();
        self.blocks
            .retain(|b| b.size.iter().all(|s| s.is_finite() && *s > 0.0));
        if self.blocks.len() < before {
            notes.push(format!(
                "크기가 0 이하인 블록 {}개를 뺌",
                before - self.blocks.len()
            ));
        }

        let env = &mut self.environment;
        env.sky_color = color(env.sky_color);
        env.ambient = color(env.ambient);
        env.sun.elevation_deg = finite(env.sun.elevation_deg, 50.0).clamp(-10.0, 90.0);
        env.sun.azimuth_deg = finite(env.sun.azimuth_deg, 0.0);
        env.sun.color = color(env.sun.color);
        env.sun.intensity = finite(env.sun.intensity, 1.0).clamp(0.0, 3.0);
        env.fog.color = color(env.fog.color);
        env.fog.start = finite(env.fog.start, 0.0).clamp(0.0, 5000.0);
        env.fog.end = finite(env.fog.end, 0.0).clamp(0.0, 5000.0);
        let st = &mut env.style;
        st.ink_color = color(st.ink_color);
        st.ink_width = finite(st.ink_width, 3.0).clamp(1.0, 6.0);
        st.bands = st.bands.clamp(2, 5);
        st.hatching = finite(st.hatching, 0.7).clamp(0.0, 1.0);
        st.shade_tint = color(st.shade_tint);
        st.saturation = finite(st.saturation, 1.0).clamp(0.5, 1.8);
        let p = &mut self.player;
        p.spawn = point(p.spawn);
        p.yaw_deg = finite(p.yaw_deg, 0.0);
        p.health = p.health.max(1);
        p.move_speed = finite(p.move_speed, 6.0).clamp(0.5, 30.0);
        p.jump_speed = finite(p.jump_speed, 6.0).clamp(0.0, 30.0);
        let m = &mut p.moves;
        m.sprint_speed = finite(m.sprint_speed, 0.0).clamp(0.0, 40.0);
        m.dodge_distance = finite(m.dodge_distance, 0.0).clamp(0.0, 20.0);
        m.dodge_cooldown = finite(m.dodge_cooldown, 1.0).clamp(0.1, 30.0);
        m.air_jumps = m.air_jumps.min(5);
        m.hover_seconds = finite(m.hover_seconds, 0.0).clamp(0.0, 30.0);
        m.grapple_range = finite(m.grapple_range, 0.0).clamp(0.0, 200.0);
        m.mantle_height = finite(m.mantle_height, 0.0).clamp(0.0, 4.0);
        m.climb_height = finite(m.climb_height, 0.0).clamp(0.0, 30.0);
        m.wall_run_seconds = finite(m.wall_run_seconds, 0.0).clamp(0.0, 10.0);
        m.slide_distance = finite(m.slide_distance, 0.0).clamp(0.0, 30.0);
        for w in &mut self.weapons {
            w.fire_rate = finite(w.fire_rate, 2.0).clamp(0.1, 30.0);
            w.range = finite(w.range, 50.0).clamp(1.0, 2.0 * WORLD_LIMIT);
            w.spread_deg = finite(w.spread_deg, 0.0).clamp(0.0, 45.0);
            w.pellets = w.pellets.clamp(1, 32);
            w.color = color(w.color);
            w.shot.sanitize();
            w.magazine = w.magazine.min(500);
            w.reload_seconds = finite(w.reload_seconds, 1.5).clamp(0.1, 10.0);
            if !model_name_ok(&w.model) {
                notes.push(format!(
                    "{}: 모델 이름 {:?} 을 쓸 수 없어 상자 총으로",
                    w.name, w.model
                ));
                w.model.clear();
            }
        }
        for b in &mut self.blocks {
            b.center = point(b.center);
            b.size = b.size.map(|s| s.min(2.0 * WORLD_LIMIT));
            b.color = color(b.color);
            if !model_name_ok(&b.texture) {
                b.texture.clear();
            }
        }
        for e in &mut self.enemies {
            e.pos = point(e.pos);
            e.health = e.health.max(1);
            e.speed = finite(e.speed, 2.0).clamp(0.0, 20.0);
            e.attack_range = finite(e.attack_range, 15.0).clamp(0.5, 500.0);
            e.fire_rate = finite(e.fire_rate, 1.0).clamp(0.05, 20.0);
            e.accuracy = finite(e.accuracy, 0.5).clamp(0.0, 1.0);
            e.guard = finite(e.guard, 0.0).clamp(0.0, 0.95);
            e.height = finite(e.height, 1.8).clamp(0.3, 20.0);
            e.color = color(e.color);
            e.shot.sanitize();
            if !model_name_ok(&e.model) {
                notes.push(format!(
                    "{}: 모델 이름 {:?} 을 쓸 수 없어 상자로",
                    e.name, e.model
                ));
                e.model.clear();
            }
        }
        for l in &mut self.lights {
            l.pos = point(l.pos);
            l.color = color(l.color);
            l.radius = finite(l.radius, 8.0).clamp(0.5, 200.0);
            l.intensity = finite(l.intensity, 1.0).clamp(0.0, 10.0);
        }
        let g = &mut self.goal;
        g.center = point(g.center);
        g.radius = finite(g.radius, 2.0).clamp(0.3, 100.0);
        g.seconds = finite(g.seconds, 60.0).clamp(1.0, 3600.0);
        notes
    }

    /// JSON 으로 — 프로젝트 파일 `game.json`. 줄바꿈은 `\n`.
    ///
    /// # Panics
    /// 직렬화는 실패하지 않는다(맵 키가 없고 수치는 sanitize 를 거친다).
    #[must_use]
    pub fn to_json(&self) -> String {
        let mut text = serde_json::to_string_pretty(self).expect("명세 직렬화");
        text.push('\n');
        text
    }

    /// JSON 에서 — 읽은 뒤 [`sanitize`](Self::sanitize) 까지 한다.
    ///
    /// # Errors
    /// 형식이 맞지 않으면 무엇이 틀렸는지 한국어로.
    pub fn from_json(text: &str) -> Result<(Self, Vec<String>), String> {
        let mut value: serde_json::Value =
            serde_json::from_str(text).map_err(|e| format!("게임 명세를 읽지 못함 — {e}"))?;
        upgrade(&mut value);
        let mut spec: Self =
            serde_json::from_value(value).map_err(|e| format!("게임 명세를 읽지 못함 — {e}"))?;
        let notes = spec.sanitize();
        Ok((spec, notes))
    }
}

/// 예전 형식을 지금 형식으로 — 빠진 필드를 채운다.
///
/// serde 기본값(`#[serde(default)]`)을 쓰지 않는 이유: 그러면 스키마에서 필수가 빠져 모델이 그 필드를 생략할 수 있다.
/// 스키마는 늘 전부 필수로 두고, 옛 파일만 여기서 고친다.
fn upgrade(value: &mut serde_json::Value) {
    // 이동 능력 (2026-12-22 추가) — 걷기 속도에 맞춘 기본(달리기·회피·더블 점프)
    if let Some(player) = value
        .get_mut("player")
        .and_then(serde_json::Value::as_object_mut)
        && !player.contains_key("moves")
    {
        let speed = player
            .get("move_speed")
            .and_then(serde_json::Value::as_f64)
            .unwrap_or(6.0) as f32;
        player.insert(
            "moves".into(),
            serde_json::to_value(MoveSpec::basic(speed)).unwrap_or_default(),
        );
    }
    // 파쿠르 (2026-12-25 추가) — 그래플까지 켠 게임은 벽 타기도, 아니면 난간 오르기만
    if let Some(moves) = value
        .pointer_mut("/player/moves")
        .and_then(serde_json::Value::as_object_mut)
    {
        let all = moves
            .get("grapple_range")
            .and_then(serde_json::Value::as_f64)
            .is_some_and(|r| r > 0.0);
        let from = if all {
            MoveSpec::all(6.0)
        } else {
            MoveSpec::basic(6.0)
        };
        for (key, v) in [
            ("mantle_height", from.mantle_height),
            ("climb_height", from.climb_height),
            ("wall_run_seconds", from.wall_run_seconds),
            ("slide_distance", from.slide_distance),
        ] {
            moves.entry(key).or_insert_with(|| serde_json::json!(v));
        }
    }
    // 표면 텍스처 (2026-12-26 추가) — 없으면 단색 그대로
    if let Some(blocks) = value
        .get_mut("blocks")
        .and_then(serde_json::Value::as_array_mut)
    {
        for b in blocks
            .iter_mut()
            .filter_map(serde_json::Value::as_object_mut)
        {
            b.entry("texture").or_insert_with(|| serde_json::json!(""));
        }
    }
    // 소품 (2026-12-21 추가)
    if let Some(root) = value.as_object_mut() {
        root.entry("props")
            .or_insert_with(|| serde_json::Value::Array(Vec::new()));
    }
    // 적 모델 (2026-12-20 추가) — 없으면 상자
    if let Some(enemies) = value
        .get_mut("enemies")
        .and_then(serde_json::Value::as_array_mut)
    {
        for e in enemies
            .iter_mut()
            .filter_map(serde_json::Value::as_object_mut)
        {
            let model = e
                .entry("model")
                .or_insert_with(|| serde_json::Value::String(String::new()));
            // 용인을 쓰던 적은 봇으로 (2026-12-21 — 적 모델이 봇으로 바뀌었다)
            if model.as_str() == Some("dragonkin") {
                *model = serde_json::Value::String(String::from("bot_trooper"));
            }
            upgrade_shot(e);
            // 방패 (2026-12-26 추가)
            e.entry("guard").or_insert_with(|| serde_json::json!(0.0));
            e.entry("shield").or_insert_with(|| serde_json::json!(0));
            e.entry("organic")
                .or_insert_with(|| serde_json::json!(false));
        }
    }
    // 무기 모델 (2026-12-21 추가) — 없으면 성능에 맞는 것으로
    if let Some(weapons) = value
        .get_mut("weapons")
        .and_then(serde_json::Value::as_array_mut)
    {
        for w in weapons
            .iter_mut()
            .filter_map(serde_json::Value::as_object_mut)
        {
            if !w.contains_key("model") {
                let num =
                    |k: &str, d: f64| w.get(k).and_then(serde_json::Value::as_f64).unwrap_or(d);
                let name = weapon_model_for(
                    num("pellets", 1.0) as u32,
                    num("fire_rate", 2.0) as f32,
                    num("range", 50.0) as f32,
                );
                w.insert("model".into(), serde_json::Value::String(name.to_owned()));
            }
            // 탄창 (2026-12-21 추가) — 모델에 맞게
            if !w.contains_key("magazine") {
                let model = w
                    .get("model")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default();
                let (mag, secs) = magazine_for(model);
                w.insert("magazine".into(), serde_json::json!(mag));
                w.insert("reload_seconds".into(), serde_json::json!(secs));
            }
            // 재장전 방식 (2026-12-22 추가) — 모델에 맞게
            if !w.contains_key("reload_style") {
                let model = w
                    .get("model")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default();
                let style = serde_json::to_value(reload_style_for(model)).unwrap_or_default();
                w.insert("reload_style".into(), style);
            }
            upgrade_shot(w);
            // 속성 (2026-12-26 추가)
            w.entry("element")
                .or_insert_with(|| serde_json::json!("Physical"));
        }
    }
    let Some(env) = value
        .get_mut("environment")
        .and_then(serde_json::Value::as_object_mut)
    else {
        return;
    };
    if !env.contains_key("sun") {
        env.insert(
            "sun".into(),
            serde_json::to_value(SunSpec::day()).unwrap_or_default(),
        );
    }
    // 화풍 (2026-12-21 추가) — 예전 파일은 그때 모습(부드러운 명암) 그대로
    if !env.contains_key("style") {
        env.insert(
            "style".into(),
            serde_json::to_value(StyleSpec::clean()).unwrap_or_default(),
        );
    }
    if !env.contains_key("fog") {
        let sky = env
            .get("sky_color")
            .and_then(|v| serde_json::from_value::<[f32; 3]>(v.clone()).ok())
            .unwrap_or([0.6; 3]);
        env.insert(
            "fog".into(),
            serde_json::to_value(FogSpec::none(sky)).unwrap_or_default(),
        );
    }
}

/// 모델 이름 — 파일 경로 한 조각이 되므로 소문자·숫자·`_`·`-` 만 (빈 문자열 = 상자).
#[must_use]
pub fn model_name_ok(name: &str) -> bool {
    name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

fn finite(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v } else { fallback }
}

fn color(c: [f32; 3]) -> [f32; 3] {
    c.map(|v| finite(v, 1.0).clamp(0.0, 1.0))
}

fn point(p: [f32; 3]) -> [f32; 3] {
    p.map(|v| finite(v, 0.0).clamp(-WORLD_LIMIT, WORLD_LIMIT))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_starter_round_trips_through_json_unchanged() {
        let spec = GameSpec::starter();
        let (back, notes) = GameSpec::from_json(&spec.to_json()).unwrap();
        assert_eq!(back, spec);
        assert!(notes.is_empty(), "시작 게임은 다듬을 것이 없다: {notes:?}");
        assert!(!spec.to_json().contains('\r'));
    }

    #[test]
    fn sanitize_fixes_what_a_model_might_get_wrong() {
        let mut spec = GameSpec::starter();
        spec.weapons.clear();
        spec.blocks.push(BlockSpec {
            center: [f32::NAN, 5000.0, 0.0],
            size: [1.0, -2.0, 1.0],
            color: [2.0, -1.0, 0.5],
            texture: String::new(),
        });
        spec.blocks.push(BlockSpec {
            center: [f32::NAN, 5000.0, 0.0],
            size: [1.0, 1.0, 1.0],
            color: [2.0, -1.0, 0.5],
            texture: String::new(),
        });
        spec.enemies[0].accuracy = 7.0;
        spec.player.health = 0;
        let notes = spec.sanitize();
        assert!(!spec.weapons.is_empty());
        assert_eq!(notes.len(), 2, "{notes:?}");
        let last = spec.blocks.last().unwrap();
        assert_eq!(last.center, [0.0, WORLD_LIMIT, 0.0]);
        assert_eq!(last.color, [1.0, 0.0, 0.5]);
        assert!((spec.enemies[0].accuracy - 1.0).abs() < 1e-6);
        assert_eq!(spec.player.health, 1);
    }

    #[test]
    fn a_bad_file_is_refused_with_a_reason() {
        let err = GameSpec::from_json("{\"title\": 3}").unwrap_err();
        assert!(err.contains("게임 명세"), "{err}");
    }

    #[test]
    fn enemy_models_upgrade_old_files_and_refuse_paths() {
        let mut value = serde_json::to_value(GameSpec::starter()).unwrap();
        for e in value["enemies"].as_array_mut().unwrap() {
            e.as_object_mut().unwrap().remove("model");
        }
        let (spec, notes) = GameSpec::from_json(&value.to_string()).unwrap();
        assert!(
            spec.enemies.iter().all(|e| e.model.is_empty()),
            "예전 파일은 상자"
        );
        assert!(notes.is_empty());

        let mut spec = GameSpec::starter();
        spec.enemies[0].model = String::from("../../secret");
        spec.enemies[1].model = String::from("Bot_Trooper");
        let notes = spec.sanitize();
        assert_eq!(notes.len(), 2, "{notes:?}");
        assert!(spec.enemies[0].model.is_empty() && spec.enemies[1].model.is_empty());
        assert_eq!(spec.enemies[2].model, "bot_heavy");
    }

    #[test]
    fn old_files_get_basic_moves_and_moves_are_clamped() {
        let mut value = serde_json::to_value(GameSpec::starter()).unwrap();
        value["player"].as_object_mut().unwrap().remove("moves");
        let (spec, _) = GameSpec::from_json(&value.to_string()).unwrap();
        let m = &spec.player.moves;
        assert!((m.sprint_speed - 6.0 * 1.6).abs() < 1e-4);
        assert_eq!(
            (m.air_jumps, m.hover_seconds, m.grapple_range),
            (1, 0.0, 0.0)
        );
        assert!(
            GameSpec::starter().player.moves.grapple_range > 0.0,
            "시작 게임은 다 켠다"
        );
        assert!(m.mantle_height > 0.0 && m.climb_height == 0.0);
        // 파쿠르 전에 만든, 능력을 다 켠 게임은 벽 타기도 얻는다
        let mut value = serde_json::to_value(GameSpec::starter()).unwrap();
        let moves = value["player"]["moves"].as_object_mut().unwrap();
        for k in ["mantle_height", "climb_height", "wall_run_seconds"] {
            moves.remove(k);
        }
        let (spec, _) = GameSpec::from_json(&value.to_string()).unwrap();
        assert_eq!(spec.player.moves, MoveSpec::all(6.0));

        let mut spec = GameSpec::starter();
        spec.player.moves.air_jumps = 99;
        spec.player.moves.dodge_cooldown = f32::NAN;
        spec.sanitize();
        assert_eq!(spec.player.moves.air_jumps, 5);
        assert!((spec.player.moves.dodge_cooldown - 1.0).abs() < 1e-6);
    }

    #[test]
    fn props_are_optional_in_old_files_and_bad_ones_are_dropped() {
        let mut value = serde_json::to_value(GameSpec::starter()).unwrap();
        value.as_object_mut().unwrap().remove("props");
        let (spec, _) = GameSpec::from_json(&value.to_string()).unwrap();
        assert!(spec.props.is_empty());

        let mut spec = GameSpec::starter();
        let prop = |model: &str| PropSpec {
            model: model.to_owned(),
            pos: [0.0; 3],
            yaw_deg: f32::NAN,
            height: 900.0,
            solid: true,
        };
        spec.props = vec![prop("dungeon_brazier"), prop("../x"), prop("")];
        let notes = spec.sanitize();
        assert_eq!(spec.props.len(), 1, "{notes:?}");
        assert_eq!((spec.props[0].yaw_deg, spec.props[0].height), (0.0, 30.0));
    }

    #[test]
    fn old_files_get_bots_and_weapon_models() {
        let mut value = serde_json::to_value(GameSpec::starter()).unwrap();
        value["enemies"][0]["model"] = serde_json::json!("dragonkin");
        for w in value["weapons"].as_array_mut().unwrap() {
            let w = w.as_object_mut().unwrap();
            w.remove("model");
            w.remove("magazine");
            w.remove("reload_seconds");
            w.remove("reload_style");
            w.remove("shot");
        }
        let (spec, _) = GameSpec::from_json(&value.to_string()).unwrap();
        assert_eq!(spec.enemies[0].model, "bot_trooper", "용인 → 봇");
        let models: Vec<&str> = spec.weapons.iter().map(|w| w.model.as_str()).collect();
        assert_eq!(models[..2], ["weapon_assault_rifle", "weapon_shotgun"]);
        assert!(
            spec.weapons.iter().all(|w| w.shot == ShotSpec::hitscan()),
            "예전 무기는 모두 즉발"
        );
        // 탄 모델이 없던 파일은 성질에 맞는 탄으로
        let mut value = serde_json::to_value(GameSpec::starter()).unwrap();
        for w in value["weapons"].as_array_mut().unwrap() {
            w["shot"].as_object_mut().unwrap().remove("model");
        }
        let (spec, _) = GameSpec::from_json(&value.to_string()).unwrap();
        assert_eq!(spec.weapons, GameSpec::starter().weapons);
        assert_eq!(spec.weapons[1].magazine, 6, "탄창도 모델에 맞게");
        assert_eq!(spec.weapons[1].reload_style, ReloadStyle::Pump);
        assert_eq!(weapon_model_for(1, 1.0, 200.0), "weapon_sniper_rifle");
        assert_eq!(weapon_model_for(1, 12.0, 60.0), "weapon_smg");
        assert_eq!(weapon_model_for(1, 3.0, 50.0), "weapon_pistol");
    }

    #[test]
    fn an_old_file_without_sun_or_fog_still_opens() {
        let mut value = serde_json::to_value(GameSpec::starter()).unwrap();
        let env = value["environment"].as_object_mut().unwrap();
        env.remove("sun");
        env.remove("fog");
        let (spec, _) = GameSpec::from_json(&value.to_string()).unwrap();
        assert_eq!(spec.environment.sun, SunSpec::day());
        assert!(
            !spec.environment.fog.enabled(),
            "예전 파일에는 안개가 없었다"
        );
        assert_eq!(spec.environment.fog.color, spec.environment.sky_color);
    }

    #[test]
    fn an_old_file_keeps_its_clean_look_and_styles_are_clamped() {
        let mut value = serde_json::to_value(GameSpec::starter()).unwrap();
        value["environment"]
            .as_object_mut()
            .unwrap()
            .remove("style");
        let (spec, _) = GameSpec::from_json(&value.to_string()).unwrap();
        assert_eq!(spec.environment.style.look, Look::Clean);
        assert!(
            GameSpec::starter().environment.style.comic_on(),
            "새 게임은 코믹"
        );

        let mut spec = GameSpec::starter();
        let st = &mut spec.environment.style;
        st.ink_width = 40.0;
        st.bands = 0;
        st.hatching = f32::NAN;
        st.saturation = 9.0;
        spec.sanitize();
        let st = &spec.environment.style;
        assert_eq!((st.ink_width, st.bands, st.saturation), (6.0, 2, 1.8));
        assert!((st.hatching - 0.7).abs() < 1e-6);
    }

    #[test]
    fn every_field_is_required_in_the_schema() {
        // 선택 필드가 생기면 모델이 그 필드를 빼먹을 수 있다 — 예전 파일 호환은 upgrade 가 맡는다.
        let schema = serde_json::to_value(schemars::schema_for!(GameSpec)).unwrap();
        let env = &schema["$defs"]["Environment"];
        let required: Vec<&str> = env["required"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        for field in ["sky_color", "ambient", "sun", "fog", "style"] {
            assert!(required.contains(&field), "{field}: {required:?}");
        }
    }

    #[test]
    fn the_sun_direction_points_up_and_toward_the_azimuth() {
        let sun = SunSpec {
            elevation_deg: 30.0,
            azimuth_deg: 90.0,
            ..SunSpec::day()
        };
        let [x, y, z] = sun.direction();
        assert!(x.abs() < 1e-5 && y > 0.8 && (z - 0.5).abs() < 1e-5);
    }

    #[test]
    fn the_schema_has_no_maps_or_open_values() {
        // 구조화 출력은 맵·임의 값(serde_json::Value)을 거절한다 — 스키마에 그런 자리가 생기면 여기서 잡는다.
        let schema = serde_json::to_string(&schemars::schema_for!(GameSpec)).unwrap();
        assert!(!schema.contains("additionalProperties\":true"), "{schema}");
        assert!(schema.contains("KillAll"));
    }

    /// 텍스처가 생기기 전의 파일은 단색 그대로 열린다.
    #[test]
    fn blocks_without_a_texture_stay_plain() {
        let mut v = serde_json::to_value(GameSpec::starter()).unwrap();
        for b in v["blocks"].as_array_mut().unwrap() {
            b.as_object_mut().unwrap().remove("texture");
        }
        let spec = GameSpec::from_json(&v.to_string()).unwrap();
        assert!(spec.0.blocks.iter().all(|b| b.texture.is_empty()));
    }
}
