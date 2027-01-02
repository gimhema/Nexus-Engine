//! FPS 시뮬레이션 — 명세([`crate::spec::GameSpec`])로 세운 월드를 고정 간격으로 돌린다.
//!
//! **렌더·창·파일을 모른다.** 입력은 [`Controls`] 한 벌, 결과는 월드 상태와 [`World::log`] 문장이다.
//! 그래서 전부 창 없이 시험할 수 있다.
//!
//! | | |
//! |---|---|
//! | 지형 | 축 정렬 상자(AABB). 몸도 상자다 — 축마다 따로 밀어내고, 발밑 [`STEP_HEIGHT`] 까지는 올라선다 |
//! | 격자 | 상자를 XY [`GRID_CELL`] m 칸에 나눠 둔다 — 몸 충돌이 근처 상자만 본다. 아주 큰 상자(바닥)는 따로 둔다 |
//! | 사격 | 즉발(히트스캔 — 광선이 처음 닿는 것) 또는 투사체([`shots`], 명세의 `shot`) |
//! | 적 | 플레이어를 보면(시선이 상자에 막히지 않으면) 깨어나 다가오고, 사거리 안이면 명중률대로 쏜다 |
//! | 난수 | 시드 있는 SplitMix64 하나 — 같은 명세·같은 입력이면 같은 결과 |
//!
//! 물리 엔진(Rapier 등)을 쓰지 않은 이유: 지금 지형이 상자뿐이라 축별 밀어내기로 충분하고, 결정적이다.
//! 경사면·메쉬 지형이 들어오면 그때 바꾼다.

pub mod actives;
mod agility;
pub mod barrage;
pub mod bleed;
pub mod body;
pub mod bosses;
pub mod cues;
pub mod dungeon;
pub mod element;
mod firepower;
pub mod gadgets;
pub mod gear;
pub mod hang;
pub mod heavy;
pub mod helper;
pub mod incidents;
pub mod items;
pub mod parkour;
mod paths;
pub mod perks;
pub mod place;
pub mod posts;
pub mod rank;
pub mod rig;
mod shots;
pub mod sound;
pub mod stance;
pub mod tactics;
pub mod tools;

pub use shots::{Impact, ImpactKind, MARK_LIFE, Mark, Projectile};
pub use sound::{EnemyFireKind, SoundEvent};

use std::collections::HashMap;

use nexus_core::{Vec2, Vec3};
use nexus_world::TerrainData;

pub use place::Place;

use std::sync::Arc;

use self::paths::Goal;
use crate::loot::{Drop, Item, LootTable};
use crate::options::Gear;
use crate::parts::Part;
use crate::spec::{
    EnemySpec, GameSpec, GoalKind, GoalSpec, MoveSpec, Rarity, ShotSpec, WeaponSpec,
};

/// 중력 가속도 (m/s²) — 실제(9.8)보다 세게: 게임에서 점프가 둥둥 뜨지 않게.
pub const GRAVITY: f32 = 20.0;
/// 플레이어 몸 반폭 (m).
pub const PLAYER_HALF: f32 = 0.3;
/// 플레이어 키 (m).
pub const PLAYER_HEIGHT: f32 = 1.8;
/// 눈 높이 (발에서, m).
pub const EYE_HEIGHT: f32 = 1.62;
/// 걸어서 올라서는 턱 높이 (m) — 계단 한 칸.
pub const STEP_HEIGHT: f32 = 0.45;
/// 이 아래로 떨어지면 진다 (m).
pub const KILL_Z: f32 = -60.0;
/// 상자 격자 한 칸 (m).
pub const GRID_CELL: f32 = 4.0;
/// 한 변이 이 칸 수보다 큰 상자는 격자에 넣지 않고 늘 본다.
const GRID_MAX_SPAN: i32 = 24;
/// 적이 플레이어를 알아보는 거리 (m).
pub const SIGHT_RANGE: f32 = 70.0;
/// 적 시선 검사 간격 (초) — 매 tick 광선을 쏘지 않는다.
const SIGHT_INTERVAL: f32 = 0.25;
/// 막힌 적이 길 지도를 따르는 시간 (초).
const DETOUR: f32 = 2.5;
/// 놓친 플레이어를 잊기까지 (초).
const FORGET: f32 = 14.0;
/// 화면 효과(탄 궤적) 수명 (초).
const TRACER_LIFE: f32 = 0.08;
/// 맞은 뒤 화면이 붉은 시간 (초).
pub const HURT_TIME: f32 = 0.25;
/// 맞은 방향 표시가 남는 시간 (초).
pub const THREAT_TIME: f32 = 1.4;
/// 한꺼번에 보이는 방향 표시 상한.
const MAX_THREATS: usize = 6;
/// 기록 줄 최대 수.
const LOG_LIMIT: usize = 8;
/// 겹침 판정 여유 (m) — 맞닿은 면을 겹침으로 보지 않게.
const EPS: f32 = 1e-4;

/// 축 정렬 상자.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Aabb {
    #[must_use]
    pub fn from_center(center: Vec3, size: Vec3) -> Self {
        let h = size * 0.5;
        Self {
            min: center - h,
            max: center + h,
        }
    }

    /// 발 밑 점 + 반폭 + 키로 만든 몸 상자.
    #[must_use]
    pub fn body(feet: Vec3, half: f32, height: f32) -> Self {
        Self {
            min: Vec3::new(feet.x - half, feet.y - half, feet.z),
            max: Vec3::new(feet.x + half, feet.y + half, feet.z + height),
        }
    }

    #[must_use]
    pub fn overlaps(&self, o: &Self) -> bool {
        self.min.x < o.max.x - EPS
            && self.max.x > o.min.x + EPS
            && self.min.y < o.max.y - EPS
            && self.max.y > o.min.y + EPS
            && self.min.z < o.max.z - EPS
            && self.max.z > o.min.z + EPS
    }

    #[must_use]
    pub fn center(&self) -> Vec3 {
        (self.min + self.max) * 0.5
    }

    #[must_use]
    pub fn size(&self) -> Vec3 {
        self.max - self.min
    }

    /// 광선(`origin + dir·t`)이 처음 닿는 `t` (0 이상). 안에서 쏘면 0.
    #[must_use]
    pub fn ray(&self, origin: Vec3, dir: Vec3) -> Option<f32> {
        let mut t0 = 0.0_f32;
        let mut t1 = f32::INFINITY;
        for i in 0..3 {
            let (o, d, lo, hi) = (origin[i], dir[i], self.min[i], self.max[i]);
            if d.abs() < 1e-9 {
                if o < lo || o > hi {
                    return None;
                }
            } else {
                let inv = 1.0 / d;
                let (mut a, mut b) = ((lo - o) * inv, (hi - o) * inv);
                if a > b {
                    std::mem::swap(&mut a, &mut b);
                }
                t0 = t0.max(a);
                t1 = t1.min(b);
                if t0 > t1 {
                    return None;
                }
            }
        }
        Some(t0)
    }
}

/// 상자를 XY 칸에 나눠 둔 것 — 근처 상자만 꺼내 본다.
#[derive(Debug, Default)]
struct Grid {
    cells: HashMap<(i32, i32), Vec<u32>>,
    /// 격자에 넣기에 너무 큰 상자 — 늘 본다.
    big: Vec<u32>,
}

impl Grid {
    fn build(blocks: &[Aabb]) -> Self {
        let mut grid = Self::default();
        for (i, b) in blocks.iter().enumerate() {
            let (lo, hi) = cell_range(b);
            if hi.0 - lo.0 > GRID_MAX_SPAN || hi.1 - lo.1 > GRID_MAX_SPAN {
                grid.big.push(i as u32);
                continue;
            }
            for x in lo.0..=hi.0 {
                for y in lo.1..=hi.1 {
                    grid.cells.entry((x, y)).or_default().push(i as u32);
                }
            }
        }
        grid
    }

    /// `area` 와 같은 칸에 걸친 상자 번호 — 겹칠 수도 있는 것들(중복 없이).
    fn near(&self, area: &Aabb, out: &mut Vec<u32>) {
        out.clear();
        out.extend_from_slice(&self.big);
        let (lo, hi) = cell_range(area);
        for x in lo.0..=hi.0 {
            for y in lo.1..=hi.1 {
                if let Some(list) = self.cells.get(&(x, y)) {
                    out.extend_from_slice(list);
                }
            }
        }
        out.sort_unstable();
        out.dedup();
    }
}

fn cell_range(b: &Aabb) -> ((i32, i32), (i32, i32)) {
    let c = |v: f32| (v / GRID_CELL).floor() as i32;
    ((c(b.min.x), c(b.min.y)), (c(b.max.x), c(b.max.y)))
}

/// 한 tick 의 조작.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Controls {
    /// 이동 — x = 앞(+)/뒤, y = 왼쪽(+)/오른쪽. 길이 1 이하.
    pub walk: Vec2,
    pub jump: bool,
    /// 쏘기 (누르고 있으면 연사).
    pub fire: bool,
    /// 시점 회전 (라디안) — yaw 는 반시계 +, pitch 는 위 +.
    pub turn: Vec2,
    /// 무기 바꾸기 (0 부터).
    pub select: Option<usize>,
    /// 재장전 (눌린 tick 에 true).
    pub reload: bool,
    /// 정조준 (누르고 있는 동안).
    pub aim: bool,
    /// 점프 키가 이번 tick 에 눌렸나 — 공중 점프는 새로 누를 때만 (`jump` 는 누르고 있는 동안).
    pub jump_pressed: bool,
    /// 달리기 (누르고 있는 동안).
    pub sprint: bool,
    /// 회피 (눌린 tick 에 true).
    pub dodge: bool,
    /// 그래플 걸기/풀기 (눌린 tick 에 true).
    pub grapple: bool,
    /// 고른 액티브 쓰기 (눌린 tick 에 true)와 고르기 (누르고 있는 동안) — `sim/actives.rs`.
    pub skill: bool,
    pub pick_skill: bool,
    /// 도구 (누르고 있는 동안) — 짧게 눌렀다 떼면 쓰고, 길게 누르면 바꾼다 (`sim/tools.rs`).
    pub tool: bool,
    /// 앉기 (누르고 있는 동안) — 달리다 누르면 슬라이딩, 매달려 있으면 놓기.
    pub crouch: bool,
}

/// 플레이어를 다치게 한 것 — 화면에 어느 쪽에서 맞았는지 알린다.
#[derive(Clone, Debug, PartialEq)]
pub struct Threat {
    /// 쏜 적 (`None` = 자기 폭발).
    pub by: Option<usize>,
    /// 쏜 자리 — 맞은 순간의 것이라 적이 숨어도 그 자리를 가리킨다.
    pub from: Vec3,
    /// 최대 체력 대비 피해 — 같은 적에게 이어 맞으면 쌓인다.
    pub weight: f32,
    /// 맞은 뒤 흐른 시간 (초).
    pub age: f32,
}

impl Threat {
    /// 화면에서의 방향 — 정면 0, 오른쪽 +π/2, 뒤 ±π. 바로 위·아래면 `None`.
    #[must_use]
    pub fn bearing(&self, eye: Vec3, yaw: f32) -> Option<f32> {
        let d = (self.from - eye).truncate();
        if d.length() < 0.05 {
            return None;
        }
        let a = yaw - d.y.atan2(d.x);
        Some(a.sin().atan2(a.cos()))
    }
}

/// 플레이어.
#[derive(Clone, Debug)]
pub struct Player {
    /// 발 밑 (m).
    pub pos: Vec3,
    pub prev_pos: Vec3,
    pub vel: Vec3,
    pub on_ground: bool,
    pub yaw: f32,
    pub pitch: f32,
    pub health: i32,
    pub max_health: i32,
    /// 레벨을 뺀 최대 체력.
    base_health: i32,
    pub weapon: usize,
    cooldown: f32,
    speed: f32,
    /// 특전을 뺀 걷는 속도.
    base_speed: f32,
    jump: f32,
    /// 맞은 직후 화면을 붉게 (초).
    pub hurt: f32,
    /// 최근에 어디서 맞았나 (오래된 것부터).
    pub threats: Vec<Threat>,
    /// 적을 맞힌 직후 조준점 표시 (초).
    pub hit_marker: f32,
    /// 총구 섬광 (초).
    pub muzzle: f32,
    /// 무기마다 탄창에 남은 탄 (탄창 0 = 무한인 무기는 늘 0).
    pub ammo: Vec<u32>,
    /// 재장전 남은 시간 (초, 0 = 안 함)과 전체 길이.
    pub reload: f32,
    pub reload_total: f32,
    /// 반동 (1 = 막 쏨, 0 으로 줄어든다) — 1인칭 총 움직임용.
    pub recoil: f32,
    /// 마지막으로 쏜 시각 (월드 시간) — 1인칭 손 애니메이션용.
    pub fired_at: f32,
    /// 반동으로 들린 시점 (라디안, 위 +). 쏠 때마다 쌓이고 저절로 돌아온다 — 조준에도 들어간다.
    pub kick: f32,
    /// 정조준 정도 (0 = 허리, 1 = 조준) — 시야 좁힘·퍼짐·걸음·손 자세.
    pub aim: f32,
    /// 이번 재장전에서 넣을 탄 수 (펌프식 손 동작이 한 발씩 넣는 횟수).
    pub reload_shells: u32,
    /// 무기를 꺼낸 시각 (월드 시간) — 꺼내기 동작.
    pub equip_at: f32,
    /// 이동 능력 (명세).
    pub moves: MoveSpec,
    /// 달리는 정도 (0..1) — 속도·시야·1인칭 총 자세.
    pub sprint: f32,
    /// 달리는 중인가와 달리기 시작한·멈춘 시각 (월드 시간) — 1인칭 손 동작.
    pub sprinting: bool,
    pub sprint_at: f32,
    pub sprint_ended_at: f32,
    /// 회피 남은 시간 (초, 0 = 안 함), 방향, 재사용 대기.
    pub dodge: f32,
    pub dodge_dir: Vec3,
    pub dodge_cooldown: f32,
    /// 남은 공중 점프.
    pub air_jumps: u32,
    /// 호버 연료 (초)와 지금 떠 있나.
    pub hover_fuel: f32,
    pub hovering: bool,
    /// 그래플 갈고리가 걸린 곳 (월드)과 걸린 지 얼마나 됐나.
    pub grapple: Option<Vec3>,
    pub grapple_time: f32,
    /// 갈고리가 아직 날아가는 남은 시간 (초) — 0 이 되어 박혀야 당기기 시작한다.
    pub grapple_fly: f32,
    /// 그래플을 쏜 시각·놓은 시각 (월드 시간) — 1인칭 손 동작.
    pub grapple_fired_at: f32,
    pub grapple_released_at: f32,
    /// 땅 점프·공중 점프·착지 시각과 착지 때 떨어지던 속도 (m/s) — 1인칭 손 동작.
    pub jumped_at: f32,
    pub air_jumped_at: f32,
    pub landed_at: f32,
    pub land_speed: f32,
    /// 앞의 것을 누르거나 고치는 손동작 — 클립 이름과 시작한 시각.
    pub using: Option<(&'static str, f32)>,
    /// 착지 충격으로 눈이 내려앉은 깊이 (m)와 앞 tick 의 값 (화면 보간용).
    pub dip: f32,
    pub prev_dip: f32,
    /// 난간·벽 타기 (`sim/parkour.rs`).
    pub parkour: parkour::Parkour,
    /// 앉기와 슬라이딩 (`sim/stance.rs`).
    pub stance: stance::Stance,
    /// 3인칭 몸과 카메라 (`sim/body.rs`).
    pub body: body::Body,
    /// 바꾸기 전 무기 — 넣기 동작 동안 그 총을 그린다 (`equip_at` = 바꾼 시각).
    pub prev_weapon: usize,
}

/// 갈고리가 날아가는 속도 (m/s).
pub const HOOK_SPEED: f32 = 90.0;
/// 무기를 바꾸면 이만큼 못 쏜다 (초) — 넣기 + 꺼내기 동작 길이.
pub const SWITCH_TIME: f32 = 0.35;
/// 땅에 놓이는 무기 수와 줍는 거리 (m).
const MAX_DROPS: usize = 24;
const PICKUP_RANGE: f32 = 3.0;

/// 볼트식 총을 쏘고 볼트를 당기기까지 (초).
const BOLT_DELAY: f32 = 0.2;

/// 착지 세기가 0 인 낙하 속도와 1 인 속도 (m/s).
const LAND_SOFT: f32 = 8.0;
const LAND_HARD: f32 = 20.0;

/// 적이 옆걸음으로 움직이는 빠르기 (걷는 속도의 배수).
const STRAFE_SPEED: f32 = 0.5;
/// 사거리가 이 이하인 적은 근접 공격을 한다 (m).
const MELEE_RANGE: f32 = 3.5;
/// 방패 든 적이 돌아서는 빠르기 (라디안/초) — 옆으로 돌아갈 수 있게 느리다.
const GUARD_TURN: f32 = 1.5;
/// 이보다 낮은 데로는 옆걸음으로 내려서지 않는다 (m).
const STRAFE_DROP: f32 = 0.6;

/// 적의 탄창 (발)과 교체 시간 (초).
pub const ENEMY_MAGAZINE: u32 = 6;
pub const ENEMY_RELOAD: f32 = 1.5;

/// 회피 한 번의 길이 (초) — 그동안 거리를 고르게 미끄러지고 적 탄을 피한다.
pub const DODGE_TIME: f32 = 0.22;
/// 그래플이 끌어당기는 가속 (m/s²)과 최고 속도 (m/s).
pub const GRAPPLE_PULL: f32 = 42.0;
pub const GRAPPLE_SPEED: f32 = 24.0;
/// 그래플을 놓는 거리 (m)와 시간 (초).
pub const GRAPPLE_RELEASE: f32 = 1.4;
pub const GRAPPLE_MAX_TIME: f32 = 4.0;

impl Player {
    /// 눈 위치.
    #[must_use]
    pub fn eye(&self) -> Vec3 {
        self.pos + Vec3::Z * (EYE_HEIGHT - self.dip - stance::LOW_DROP * self.stance.crouch)
    }

    /// 착지 세기 (0..1) — 평지 점프는 0 에 가깝고, 높은 곳에서 떨어질수록 1.
    #[must_use]
    pub fn land_strength(&self) -> f32 {
        ((self.land_speed - LAND_SOFT) / (LAND_HARD - LAND_SOFT)).clamp(0.0, 1.0)
    }

    /// 착지한 뒤 `since` 초의 눈 내려앉음 (m) — 빠르게 꺼졌다가 천천히 돌아온다.
    fn dip_at(&self, since: f32) -> f32 {
        let k = self.land_strength();
        let t = since / (0.18 + 0.22 * k);
        if !(0.0..1.0).contains(&t) {
            return 0.0;
        }
        (0.02 + 0.26 * k) * (t.powf(0.6) * std::f32::consts::PI).sin()
    }

    /// 반동을 더한 시점 높이 (라디안).
    #[must_use]
    pub fn view_pitch(&self) -> f32 {
        (self.pitch + self.kick).clamp(-1.55, 1.55)
    }

    /// 보는 방향.
    #[must_use]
    pub fn forward(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.view_pitch().sin_cos();
        Vec3::new(cy * cp, sy * cp, sp)
    }
}

/// 소품 하나 (겉모습 모델). 막히는 소품의 상자는 앱이 모델을 읽은 뒤 [`World::set_prop_box`] 로 준다.
#[derive(Clone, Debug)]
pub struct Prop {
    pub model: String,
    pub pos: Vec3,
    pub yaw: f32,
    pub height: f32,
    pub solid: bool,
    /// 모델의 경계 — 아직 모르면(모델을 읽기 전·없음) `None`.
    pub bounds: Option<Aabb>,
    /// 막는 상자 — 나무는 줄기만.
    pub body: Option<Aabb>,
    /// 맵에 없던 것 — 함선 모듈처럼 플레이 중에 서고 사라진다. 라이팅을 굽지 않는다.
    pub fixture: bool,
}

/// 적 하나.
#[derive(Clone, Debug)]
pub struct Enemy {
    pub name: String,
    pub pos: Vec3,
    pub prev_pos: Vec3,
    vel_z: f32,
    pub health: i32,
    max_health: i32,
    /// 지역 레벨과 그것이 체력에 곱한 값.
    pub level: u32,
    tough: f32,
    /// 정면 피해를 막는 비율 (방패).
    pub guard: f32,
    /// 남은 실드와 처음 실드.
    pub shield: f32,
    pub max_shield: f32,
    pub organic: bool,
    /// 상태이상 (`sim/element.rs`).
    pub afflict: element::Afflict,
    /// 보스전의 단계와 공격 (`sim/bosses.rs`).
    fight: bosses::Fight,
    /// 머리가 시작되는 높이 (키의 비율).
    head_from: f32,
    pub height: f32,
    pub color: [f32; 3],
    pub yaw: f32,
    /// 플레이어를 알아봤나 (본 적이 있거나 맞았다).
    pub alert: bool,
    /// 맞은 직후 하얗게 (초).
    pub flash: f32,
    /// 모델 이름 — 빈 문자열이면 상자로 그린다.
    pub model: String,
    /// 마지막으로 쏜 / 맞은 시각 (월드 시간, 초) — 애니메이션용.
    pub shot_at: f32,
    pub hit_at: f32,
    /// 그때 맞은 쪽과, 앞에서 맞아 쓰러졌는가 — 몸짓용.
    pub hit_side: Side,
    pub fell_back: bool,
    /// 쓰러진 시각.
    pub died_at: Option<f32>,
    /// 이번 tick 에 걸었나.
    pub moving: bool,
    /// 옆걸음 — 몸 기준 왼쪽 1, 오른쪽 -1, 안 하면 0.
    pub strafe: f32,
    strafe_timer: f32,
    /// 모델에 맞춘 판정 반폭 (m) — 없으면 키의 0.2배.
    fit: Option<f32>,
    /// 플레이어를 처음 알아본 시각 (월드 시간) — 발견 동작.
    pub alerted_at: f32,
    /// 탄창 교체가 끝나는 시각 — 그 전에는 쏘지 않는다 (재장전 동작).
    pub reload_until: f32,
    shots: u32,
    speed: f32,
    damage: u32,
    attack_range: f32,
    fire_rate: f32,
    accuracy: f32,
    cooldown: f32,
    sight_timer: f32,
    sees_player: bool,
    shot: ShotSpec,
    /// 마지막으로 표적을 본 시각과, 곧장 가지 않고 길 지도를 따르는 끝 시각, 막혀 있던 시간.
    seen_at: f32,
    detour: f32,
    /// 다음에 돌아갈 시간 — 돌아가다 말고 되돌아오면 갑절로 는다.
    detour_for: f32,
    /// 모서리에 걸려 옆으로 비켜서는 끝 시각과 그쪽 (번갈아 바꾼다).
    nudge: f32,
    nudge_side: f32,
    stuck: f32,
    /// 노리는 모듈 (`World::posts` 의 id) — `sim/posts.rs`.
    mark: Option<String>,
    /// 습격대 — 잠들지 않고 모듈을 찾아간다.
    raider: bool,
    /// 이때까지는 모듈 대신 플레이어를 노린다.
    angry: f32,
}

/// 몸에서 맞은 쪽.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Front,
    Left,
    Right,
    Back,
}

impl Enemy {
    /// `from` 에서 온 것이 몸의 어느 쪽에 닿나.
    fn side_of(&self, from: Vec3) -> Side {
        let to = (from - self.pos).truncate();
        let (s, c) = self.yaw.sin_cos();
        let (ahead, left) = (to.x * c + to.y * s, to.y * c - to.x * s);
        if left.abs() > ahead.abs() {
            if left > 0.0 { Side::Left } else { Side::Right }
        } else if ahead < 0.0 {
            Side::Back
        } else {
            Side::Front
        }
    }

    /// 명세대로 세운다. `i` 는 적마다 박자를 어긋나게 하는 번호.
    fn new(e: &EnemySpec, i: usize) -> Self {
        Self {
            name: e.name.clone(),
            pos: Vec3::from(e.pos),
            prev_pos: Vec3::from(e.pos),
            vel_z: 0.0,
            health: e.health as i32,
            max_health: e.health as i32,
            level: 1,
            tough: 1.0,
            guard: e.guard,
            shield: e.shield as f32,
            max_shield: e.shield as f32,
            organic: e.organic,
            afflict: element::Afflict::default(),
            fight: bosses::Fight::default(),
            head_from: 0.82,
            height: e.height,
            color: e.color,
            yaw: 0.0,
            alert: false,
            flash: 0.0,
            model: e.model.clone(),
            shot_at: f32::NEG_INFINITY,
            hit_at: f32::NEG_INFINITY,
            hit_side: Side::Front,
            fell_back: false,
            died_at: None,
            moving: false,
            fit: None,
            alerted_at: f32::NEG_INFINITY,
            reload_until: f32::NEG_INFINITY,
            shots: 0,
            speed: e.speed,
            damage: e.damage,
            attack_range: e.attack_range,
            fire_rate: e.fire_rate,
            accuracy: e.accuracy,
            // 첫 발을 조금 늦게, 적마다 어긋나게
            cooldown: 0.6 + (i % 5) as f32 * 0.15,
            sight_timer: (i % 8) as f32 * (SIGHT_INTERVAL / 8.0),
            shot: e.shot.clone(),
            sees_player: false,
            strafe: 0.0,
            strafe_timer: 0.0,
            seen_at: f32::NEG_INFINITY,
            detour: f32::NEG_INFINITY,
            detour_for: DETOUR,
            nudge: f32::NEG_INFINITY,
            nudge_side: 1.0,
            stuck: 0.0,
            mark: None,
            raider: false,
            angry: f32::NEG_INFINITY,
        }
    }

    #[cfg(test)]
    pub fn max_health(&self) -> i32 {
        self.max_health
    }

    #[must_use]
    pub fn alive(&self) -> bool {
        self.health > 0
    }

    #[must_use]
    pub fn half(&self) -> f32 {
        self.fit.unwrap_or(self.height * 0.2)
    }

    /// 판정 반폭을 모델 크기에 맞춘다 (앱이 모델을 읽은 뒤). 터무니없는 값은 키에 비례해 자른다.
    pub fn fit_width(&mut self, half: f32) {
        if half.is_finite() && half > 0.0 {
            self.fit = Some(half.clamp(self.height * 0.1, self.height * 0.55));
        }
    }

    /// 그 점이 정면(좌우 60°)에 있나 — 방패가 막고, 방패 든 적이 쏘는 쪽.
    #[must_use]
    pub fn faces(&self, p: Vec3) -> bool {
        let (s, c) = self.yaw.sin_cos();
        let d = (p - self.pos).truncate().normalize_or_zero();
        d.dot(Vec2::new(c, s)) > 0.5
    }

    /// 총이 아니라 붙어서 때리는 적인가.
    #[must_use]
    pub fn melee(&self) -> bool {
        self.attack_range <= MELEE_RANGE
    }

    /// 몸 기준 왼쪽.
    fn left(&self) -> Vec3 {
        let (s, c) = self.yaw.sin_cos();
        Vec3::new(-s, c, 0.0)
    }

    /// 손에 든 총의 총구 자리 (궤적이 나가는 곳 — 겉모습만, 판정은 눈에서).
    #[must_use]
    pub fn muzzle(&self) -> Vec3 {
        let (s, c) = self.yaw.sin_cos();
        let fwd = Vec3::new(c, s, 0.0);
        let right = Vec3::new(s, -c, 0.0);
        self.pos
            + Vec3::Z * (self.height * 0.6)
            + fwd * (self.height * 0.3)
            + right * (self.height * 0.17)
    }

    #[must_use]
    pub fn bounds(&self) -> Aabb {
        Aabb::body(self.pos, self.half(), self.height)
    }

    fn eye(&self) -> Vec3 {
        self.pos + Vec3::Z * (self.height * 0.9)
    }
}

/// 탄 궤적 — 화면 효과.
#[derive(Clone, Copy, Debug)]
pub struct Tracer {
    pub from: Vec3,
    pub to: Vec3,
    pub life: f32,
    /// 플레이어가 쏜 것인가 (색이 다르다).
    pub mine: bool,
    /// 내 탄의 색 (속성).
    pub color: [f32; 3],
    /// 쏜 적 번호 — 그릴 때 그 적 모델의 총구 소켓에서 낸다.
    pub shooter: Option<usize>,
}

/// 판의 상태.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Playing,
    Won,
    Lost,
}

/// 기록 한 줄과 그 시각 (월드 시간).
#[derive(Clone, Debug, PartialEq)]
pub struct LogLine {
    pub text: String,
    pub at: f32,
}

/// 세운 월드.
#[derive(Debug)]
pub struct World {
    /// 막는 상자 — 앞쪽 `block_colors.len()` 개가 지형, 그 뒤가 막히는 소품.
    pub blocks: Vec<Aabb>,
    pub block_colors: Vec<[f32; 3]>,
    grid: Grid,
    pub player: Player,
    pub enemies: Vec<Enemy>,
    pub props: Vec<Prop>,
    pub weapons: Vec<WeaponSpec>,
    pub goal: GoalSpec,
    pub tracers: Vec<Tracer>,
    pub projectiles: Vec<Projectile>,
    /// 맞은 자리의 이펙트와 지형 자국 (화면 효과).
    pub impacts: Vec<Impact>,
    /// 지금까지 생긴 맞은 자리의 수 — 새로 생긴 것을 가려내는 데 쓴다 (`particles.rs`).
    pub impact_count: u64,
    pub marks: Vec<Mark>,
    pub state: State,
    /// 시작한 뒤 흐른 시간 (초).
    pub time: f32,
    /// 화면에 띄울 최근 일 (오래된 것부터).
    pub log: Vec<LogLine>,
    rng: u64,
    /// 화면 효과용 난수 — 게임 난수와 따로라 효과가 결과를 바꾸지 않는다.
    fx_rng: u64,
    scratch: Vec<u32>,
    /// 맵에서 온 규칙 (`sim/place.rs`) — 맵이 없으면 비어 있다.
    pub place: Place,
    /// 넘어갈 맵과 스폰 — 앱이 보고 맵을 바꾼다.
    pub travel: Option<(String, String)>,
    in_exit: bool,
    region: Option<usize>,
    /// 적의 처음 모습 — 거점이 다시 찰 때 쓴다.
    fresh: Vec<Enemy>,
    /// 전리품 표 — 없으면 떨어지는 것이 없다.
    pub loot: Option<Arc<LootTable>>,
    /// 땅에 떨어진 무기.
    pub drops: Vec<Drop>,
    /// 쓰러뜨려 얻은 부품 — 앱이 꺼내 저장한다.
    pub found: Vec<Part>,
    /// 무기마다의 옵션.
    pub gear: Vec<Gear>,
    /// 플레이어 레벨 — 없는 게임이면 `None`.
    pub rank: Option<rank::Rank>,
    /// 난이도 — [`World::set_challenge`] 로 정한다.
    challenge: rank::Challenge,
    /// 마지막으로 레벨이 오른 시각.
    ranked_at: Option<f32>,
    /// 찍은 특성 (`sim/perks.rs`) 과 싸우는 동안 변하는 것, 특성을 더하기 전의 이동 능력.
    pub perks: perks::Perks,
    edge: perks::Edge,
    /// 화력전 특전의 것 (`sim/firepower.rs`).
    forge: firepower::Forge,
    /// 기동전 특전의 것 (`sim/agility.rs`).
    agility: agility::Agility,
    /// 장착한 액티브 (`sim/actives.rs`).
    actives: actives::Actives,
    /// 「드론 어시스트」 를 다시 할 수 있는 시각 (`sim/tactics.rs`).
    assist_ready: f32,
    /// 「성과급」 의 보너스 탄.
    bonus: tactics::Bonus,
    /// 도구와 잡동사니 — `tools.rs`.
    kit: tools::Kit,
    links: gadgets::Links,
    rush: bleed::Rush,
    smoke: Option<heavy::Smoke>,
    barrage: barrage::Barrage,
    cues: cues::Cues,
    /// 보스의 단계와 공격 — [`World::set_bosses`].
    bosses: Arc<bosses::BossTable>,
    /// 소모품 — `items.rs`.
    aid: items::Aid,
    /// 전투 비서 — `helper.rs`.
    helper: Option<helper::Helper>,
    base_moves: MoveSpec,
    /// 무기마다 이어지는 옵션 상태 (`sim/gear.rs`).
    trigs: Vec<gear::Trig>,
    /// 방아쇠를 당긴 횟수.
    volley: u32,
    /// 「바통 터치」 — 피해 비율과 끝나는 시각.
    baton: Option<(f32, f32)>,
    /// 마지막으로 맞힌 적과 그 시각.
    last_hit: Option<(usize, f32)>,
    /// 마지막 반응과 그 시각.
    reacted: Option<(element::Reaction, f32)>,
    /// 이번 tick 에 일어난 소리 — 앱이 꺼내 재생한다.
    sounds: Vec<sound::Heard>,
    /// 땅에 편 함선 모듈과 습격 (`sim/posts.rs`).
    pub posts: Vec<posts::Post>,
    pub packing: Vec<posts::Packing>,
    /// 막 고장 난 모듈의 id — 앱이 꺼내 저장한다.
    pub broke: Vec<String>,
    /// 보스가 떨어뜨린 코어 — 앱이 꺼내 창고에 넣는다.
    pub cores: u32,
    /// 지역 이벤트의 보상 자원 — 앱이 창고에 넣는다.
    pub spoils: Vec<(String, u32)>,
    /// 일어나고 있는 지역 이벤트와 다음 것까지.
    pub incident: Option<incidents::Live>,
    pub emptied: Option<incidents::Emptied>,
    /// 이 땅의 던전 입구와, 던전 안이면 그 진행 (`sim/dungeon.rs`).
    pub gates: Vec<dungeon::Gate>,
    pub dungeon: Option<dungeon::Run>,
    /// 막 클리어한 던전의 id — 앱이 꺼내 저장한다.
    pub conquered: Option<String>,
    calendar: incidents::Calendar,
    /// 만들어 입은 장비와 실드 (`sim/rig.rs`).
    rig: rig::Rig,
    pub shield: rig::Shield,
    raid: posts::RaidState,
    /// 적의 길 (`sim/paths.rs`).
    paths: paths::Paths,
}

impl World {
    /// 명세로 월드를 세운다.
    #[must_use]
    pub fn from_spec(spec: &GameSpec, seed: u64) -> Self {
        let blocks: Vec<Aabb> = spec
            .blocks
            .iter()
            .map(|b| Aabb::from_center(Vec3::from(b.center), Vec3::from(b.size)))
            .collect();
        let p = &spec.player;
        let player = Player {
            pos: Vec3::from(p.spawn),
            prev_pos: Vec3::from(p.spawn),
            vel: Vec3::ZERO,
            on_ground: false,
            yaw: p.yaw_deg.to_radians(),
            pitch: 0.0,
            health: p.health as i32,
            max_health: p.health as i32,
            base_health: p.health as i32,
            weapon: 0,
            cooldown: 0.0,
            speed: p.move_speed,
            base_speed: p.move_speed,
            jump: p.jump_speed,
            hurt: 0.0,
            threats: Vec::new(),
            hit_marker: 0.0,
            muzzle: 0.0,
            ammo: spec.weapons.iter().map(|w| w.magazine).collect(),
            reload: 0.0,
            reload_total: 0.0,
            recoil: 0.0,
            fired_at: f32::NEG_INFINITY,
            kick: 0.0,
            aim: 0.0,
            reload_shells: 0,
            equip_at: 0.0,
            moves: p.moves.clone(),
            sprint: 0.0,
            sprinting: false,
            sprint_at: f32::NEG_INFINITY,
            sprint_ended_at: f32::NEG_INFINITY,
            dodge: 0.0,
            dodge_dir: Vec3::ZERO,
            dodge_cooldown: 0.0,
            air_jumps: p.moves.air_jumps,
            hover_fuel: p.moves.hover_seconds,
            hovering: false,
            grapple: None,
            grapple_time: 0.0,
            grapple_fly: 0.0,
            grapple_fired_at: f32::NEG_INFINITY,
            grapple_released_at: f32::NEG_INFINITY,
            jumped_at: f32::NEG_INFINITY,
            air_jumped_at: f32::NEG_INFINITY,
            landed_at: f32::NEG_INFINITY,
            land_speed: 0.0,
            using: None,
            dip: 0.0,
            prev_dip: 0.0,
            parkour: parkour::Parkour::new(p.moves.climb_height),
            stance: stance::Stance::default(),
            body: body::Body::default(),
            prev_weapon: 0,
        };
        let enemies = spec
            .enemies
            .iter()
            .enumerate()
            .map(|(i, e)| Enemy::new(e, i))
            .collect();
        Self {
            grid: Grid::build(&blocks),
            block_colors: spec.blocks.iter().map(|b| b.color).collect(),
            blocks,
            player,
            enemies,
            props: spec
                .props
                .iter()
                .map(|p| Prop {
                    model: p.model.clone(),
                    pos: Vec3::from(p.pos),
                    yaw: p.yaw_deg.to_radians(),
                    height: p.height,
                    solid: p.solid,
                    bounds: None,
                    body: None,
                    fixture: false,
                })
                .collect(),
            weapons: spec.weapons.clone(),
            goal: spec.goal.clone(),
            tracers: Vec::new(),
            projectiles: Vec::new(),
            impacts: Vec::new(),
            impact_count: 0,
            marks: Vec::new(),
            state: State::Playing,
            time: 0.0,
            log: Vec::new(),
            rng: seed ^ 0x9E37_79B9_7F4A_7C15,
            fx_rng: seed,
            scratch: Vec::new(),
            place: Place::default(),
            travel: None,
            in_exit: false,
            region: None,
            fresh: Vec::new(),
            loot: None,
            drops: Vec::new(),
            found: Vec::new(),
            gear: vec![Gear::default(); spec.weapons.len()],
            rank: None,
            challenge: rank::Challenge::default(),
            ranked_at: None,
            trigs: Vec::new(),
            volley: 0,
            baton: None,
            last_hit: None,
            reacted: None,
            sounds: Vec::new(),
            posts: Vec::new(),
            packing: Vec::new(),
            broke: Vec::new(),
            cores: 0,
            spoils: Vec::new(),
            incident: None,
            gates: Vec::new(),
            dungeon: None,
            conquered: None,
            emptied: None,
            calendar: incidents::Calendar::default(),
            rig: rig::Rig::default(),
            shield: rig::Shield::default(),
            raid: posts::RaidState::default(),
            paths: paths::Paths::default(),
            perks: perks::Perks::default(),
            edge: perks::Edge::default(),
            forge: firepower::Forge::default(),
            agility: agility::Agility::default(),
            actives: actives::Actives::default(),
            assist_ready: 0.0,
            bonus: tactics::Bonus::default(),
            kit: tools::Kit::default(),
            links: gadgets::Links::default(),
            rush: bleed::Rush::default(),
            smoke: None,
            barrage: barrage::Barrage::default(),
            cues: cues::Cues::default(),
            bosses: Arc::default(),
            aid: items::Aid::default(),
            helper: None,
            base_moves: spec.player.moves.clone(),
        }
    }

    /// 소리 이벤트를 쌓는다 (창 없는 시험에서도 메모리가 불어나지 않게 상한을 둔다).
    pub(super) fn sound(&mut self, event: SoundEvent) {
        if self.sounds.len() < 64 {
            self.sounds.push((event, None));
        }
    }

    /// `at` 에서 난 소리 — 멀면 작게, 그쪽에서 들린다.
    pub(super) fn sound_at(&mut self, event: SoundEvent, at: Vec3) {
        if self.sounds.len() < 64 {
            self.sounds.push((event, Some(at)));
        }
    }

    /// 쌓인 소리 이벤트를 모두 꺼낸다.
    pub fn take_sounds(&mut self) -> Vec<sound::Heard> {
        std::mem::take(&mut self.sounds)
    }

    /// 기록에 한 줄 남긴다.
    pub fn say(&mut self, text: String) {
        self.log.push(LogLine {
            text,
            at: self.time,
        });
        if self.log.len() > LOG_LIMIT {
            self.log.remove(0);
        }
    }

    /// 살아 있는 적 수.
    #[must_use]
    pub fn enemies_left(&self) -> usize {
        self.enemies.iter().filter(|e| e.alive()).count()
    }

    /// 소품 `i` 의 판정 상자를 정한다 (모델 크기). 막히는 소품이면 막는 상자에 넣는다.
    pub fn set_prop_box(&mut self, i: usize, bounds: Aabb) {
        let Some(prop) = self.props.get_mut(i) else {
            return;
        };
        if prop.bounds == Some(bounds) {
            return;
        }
        prop.bounds = Some(bounds);
        prop.body = Some(if prop.model.contains("_tree") {
            let c = bounds.center();
            let thin = bounds.size() * Vec3::new(0.12, 0.12, 1.0);
            Aabb::from_center(c, thin)
        } else {
            bounds
        });
        self.rebuild_props();
    }

    /// 지형 뒤를 막히는 소품으로 다시 채우고 격자를 새로 — 모델을 처음 읽을 때 한 번씩이라 싸다.
    pub(crate) fn rebuild_props(&mut self) {
        self.paths.clear();
        self.blocks.truncate(self.block_colors.len());
        self.blocks
            .extend(self.props.iter().filter(|p| p.solid).filter_map(|p| p.body));
        if let Some(run) = &self.dungeon {
            self.blocks.extend(run.doors());
        }
        self.grid = Grid::build(&self.blocks);
    }

    /// 지금 조준한 곳에 그래플을 걸 수 있으면 그 점 — HUD 표시용.
    #[must_use]
    pub fn grapple_target(&self) -> Option<Vec3> {
        if self.place.peaceful {
            return None; // 대기실에서는 걸 수 없다
        }
        let p = &self.player;
        if p.moves.grapple_range <= 0.0 || p.grapple.is_some() {
            return None;
        }
        let (eye, dir, range) = (p.eye(), p.forward(), p.moves.grapple_range);
        let (t, _) = self.trace(eye, dir, range, &[]);
        (t < range - 1e-3).then(|| eye + dir * t)
    }

    /// 지금 든 무기.
    #[must_use]
    pub fn weapon(&self) -> Option<&WeaponSpec> {
        self.weapons.get(self.player.weapon)
    }

    /// 한 tick.
    pub fn step(&mut self, dt: f32, controls: &Controls) {
        self.player.prev_pos = self.player.pos;
        self.player.body.remember();
        for e in &mut self.enemies {
            e.prev_pos = e.pos;
        }
        for t in &mut self.tracers {
            t.life -= dt;
        }
        self.tracers.retain(|t| t.life > 0.0);
        self.age_effects(dt);
        let p = &mut self.player;
        p.hurt = (p.hurt - dt).max(0.0);
        for t in &mut p.threats {
            t.age += dt;
        }
        p.threats.retain(|t| t.age < THREAT_TIME);
        p.hit_marker = (p.hit_marker - dt).max(0.0);
        p.muzzle = (p.muzzle - dt).max(0.0);
        p.recoil *= (-dt * 12.0).exp();
        p.kick *= (-dt * 14.0).exp();
        for e in &mut self.enemies {
            e.flash = (e.flash - dt).max(0.0);
        }
        if self.state != State::Playing {
            return;
        }
        self.time += dt;
        let mut controls = *controls;
        if self.place.peaceful {
            // 대기실 — 무기를 내린다
            controls.fire = false;
            controls.aim = false;
            controls.reload = false;
            controls.grapple = false;
            controls.skill = false;
            controls.pick_skill = false;
        }
        self.hold_ground(&mut controls);
        self.step_skills(dt, &controls);
        self.step_tools(dt, &controls);
        if self.third_person() {
            self.step_calm(dt, &controls);
        } else {
            self.step_player(dt, &controls);
            self.step_rush(dt);
        }
        self.step_place();
        self.step_dungeon();
        self.step_body(dt);
        self.step_afflictions(dt);
        self.step_items(dt);
        self.step_shield(dt);
        self.step_firepower(dt);
        self.step_barrage();
        self.step_shoves(dt);
        if self.state != State::Playing {
            return;
        }
        if !self.place.peaceful {
            self.step_posts(dt);
            self.step_incidents(dt);
            self.step_helper(dt);
        }
        self.step_enemies(dt);
        self.step_paths();
        self.step_projectiles(dt);
        if self.state == State::Playing && !self.place.open {
            self.check_goal();
        }
    }

    fn step_player(&mut self, dt: f32, c: &Controls) {
        let now = self.time;
        // 그래플 — 걸려 있으면 풀고, 아니면 조준한 곳(상자·적)에 사거리 안이면 건다
        if c.grapple {
            let p = &self.player;
            if p.grapple.is_some() {
                self.player.grapple = None;
                self.player.grapple_released_at = now;
                self.sound(SoundEvent::GrappleRelease);
            } else if p.moves.grapple_range > 0.0 && p.health > 0 {
                let (eye, dir, range) = (p.eye(), p.forward(), p.moves.grapple_range);
                let (t, who) = self.trace(eye, dir, range, &[]);
                if t < range - 1e-3 {
                    let anchor = eye + dir * (t - 0.05);
                    self.hooked(who, anchor);
                    let p = &mut self.player;
                    p.grapple = Some(anchor);
                    p.grapple_time = 0.0;
                    p.grapple_fly = (t / HOOK_SPEED).max(0.05);
                    p.grapple_fired_at = now;
                    p.dodge = 0.0;
                    self.sound(SoundEvent::GrappleFire);
                }
            }
        }
        let p = &mut self.player;
        p.prev_dip = p.dip;
        p.dip = p.dip_at(now - p.landed_at);
        p.yaw = (p.yaw + c.turn.x).rem_euclid(std::f32::consts::TAU);
        p.pitch = (p.pitch + c.turn.y).clamp(-1.55, 1.55);
        if let Some(slot) = c.select
            && slot < self.weapons.len()
            && slot != p.weapon
        {
            p.prev_weapon = p.weapon;
            p.weapon = slot;
            p.reload = 0.0; // 바꾸면 재장전은 취소
            p.equip_at = now;
            let from = p.prev_weapon;
            self.player.cooldown = self.player.cooldown.max(self.switch_time(slot));
            self.stowed(from);
            self.switched(from, slot);
            self.sound(SoundEvent::WeaponEquip);
        }

        self.step_hook(dt);
        // 나는 동안은 난간이나 벽을 잡지 않는다
        let flies = self.lift(c).is_some();
        if flies || (!self.step_mantle(dt, c) && !self.step_hang(dt, c)) {
            self.step_movement(dt, c);
        }
        self.step_lean(dt);
        if self.state != State::Playing {
            return;
        }
        self.step_weapon(dt, c);
    }

    /// 걷기·달리기·점프·호버·그래플·벽 타기로 몸을 옮긴다.
    fn step_movement(&mut self, dt: f32, c: &Controls) {
        let now = self.time;
        // 벽 차기 — 그 점프는 공중 점프로 이어지지 않는다
        let mut c = *c;
        let lift = self.lift(&c);
        if lift.is_some() {
            // 점프와 앉기는 오르내리는 데 쓴다
            c.jump = false;
            c.jump_pressed = false;
            c.crouch = false;
        } else if self.step_wall_kick(&c) {
            c.jump = false;
            c.jump_pressed = false;
        }
        self.step_stance(dt, &c);
        let reeling = self.reeling();
        let hurry = (1.0 + self.boost().pace).max(0.1);
        let p = &mut self.player;
        // 걷기 — 땅에서는 바로 그 속도, 공중에서는 조금씩만 바꾼다
        let (sy, cy) = p.yaw.sin_cos();
        let fwd = Vec3::new(cy, sy, 0.0);
        let left = Vec3::new(-sy, cy, 0.0);
        let walk = c.walk.clamp_length_max(1.0);
        let m = p.moves.clone();
        // 땅에 닿으면 공중 점프·호버 연료가 다시 찬다 (연료는 1초에 가득)
        if p.on_ground {
            p.air_jumps = m.air_jumps;
            let fill = m.hover_seconds * (1.0 + self.perks.refuel) * dt;
            p.hover_fuel = (p.hover_fuel + fill).min(m.hover_seconds);
            self.agility.coast.0 = false;
        }
        p.dodge_cooldown = (p.dodge_cooldown - dt).max(0.0);
        // 달리기 — 앞으로 갈 때만, 그래플·회피 중이 아닐 때. 달리면 정조준이 풀린다
        let sprint_target = if c.sprint
            && walk.x > 0.1
            && !p.stance.low
            && m.sprint_speed > p.speed
            && p.grapple.is_none()
            && p.dodge <= 0.0
        {
            1.0
        } else {
            0.0
        };
        if (sprint_target > 0.5) != p.sprinting {
            p.sprinting = !p.sprinting;
            if p.sprinting {
                p.sprint_at = now;
            } else {
                p.sprint_ended_at = now;
            }
        }
        p.sprint += (sprint_target - p.sprint) * (dt * 10.0).min(1.0);
        // 정조준 — 재장전·달리기 중에는 풀린다. 조준하면 걸음이 느려진다
        let aim_target =
            if c.aim && !p.parkour.hands_busy() && p.reload <= 0.0 && sprint_target < 0.5 {
                1.0
            } else {
                0.0
            };
        let raised = aim_target > 0.5 && p.aim < 0.02;
        let quick = self.weapons.get(p.weapon).map_or(1.0, |w| w.tune.aim_speed);
        p.aim += (aim_target - p.aim) * (dt * 12.0 * quick).min(1.0);
        if raised {
            self.sounds.push((SoundEvent::AimIn, None));
        }
        let speed = (p.speed + (m.sprint_speed.max(p.speed) - p.speed) * p.sprint) * hurry;
        let wish = (fwd * walk.x + left * walk.y) * speed * (1.0 - 0.45 * p.aim) * p.low_pace();

        // 회피 — 누르는 방향(없으면 뒤로)으로 짧게 미끄러진다. 그동안 적 탄을 피한다
        let mut dodged = false;
        if c.dodge
            && p.dodge <= 0.0
            && p.dodge_cooldown <= m.dodge_cooldown * self.perks.dodges + 1e-3
            && m.dodge_distance > 0.0
            && p.grapple.is_none()
        {
            let dir = (fwd * walk.x + left * walk.y).normalize_or(-fwd);
            p.dodge = DODGE_TIME;
            p.dodge_dir = dir;
            p.dodge_cooldown += m.dodge_cooldown;
            p.sprint = 0.0;
            dodged = true;
        }
        if p.dodge > 0.0 {
            p.dodge = (p.dodge - dt).max(0.0);
            let v = p.dodge_dir * (m.dodge_distance / DODGE_TIME);
            p.vel.x = v.x;
            p.vel.y = v.y;
        } else {
            // 땅에서는 바로 그 속도, 공중에서는 조금씩, 그래플에 끌려가는 동안은 거의 안 바뀐다
            let towed = p.grapple.is_some() && !reeling;
            if towed && p.grapple_fly <= 0.0 && !p.on_ground {
                self.agility.coast.0 = true;
            }
            let blend = if towed {
                (dt * 1.5).min(1.0)
            } else if p.on_ground {
                1.0
            } else if p.hovering {
                (dt * 6.0).min(1.0)
            } else {
                (dt * 4.0).min(1.0)
            };
            let (before, wish) = (p.vel.truncate(), wish.truncate());
            let mut flat = before + (wish - before) * blend;
            if !p.on_ground && p.grapple.is_none() && !p.hovering {
                let coast = self.agility.coast;
                flat = coast.keep(before, flat, wish, self.perks.inertia);
            }
            p.vel = flat.extend(p.vel.z);
        }

        self.step_slide(dt);
        let pull = self.pull();
        let p = &mut self.player;

        // 점프 — 땅에서는 누르고 있어도, 공중 점프는 새로 누를 때만. 그래플 중에 누르면 놓고 뛰어오른다
        let mut jump_sfx: Option<SoundEvent> = None;
        let mut grapple_sfx: Option<SoundEvent> = None;
        if p.grapple.is_some() && c.jump_pressed {
            p.grapple = None;
            p.grapple_released_at = now;
            p.vel.z = p.vel.z.max(p.jump);
            grapple_sfx = Some(SoundEvent::GrappleRelease);
            jump_sfx = Some(SoundEvent::Jump);
        } else if c.jump && p.on_ground && p.jump > 0.0 {
            p.vel.z = p.jump;
            p.on_ground = false;
            p.jumped_at = now;
            jump_sfx = Some(SoundEvent::Jump);
        } else if c.jump_pressed && !p.on_ground && p.air_jumps > 0 && p.jump > 0.0 {
            p.vel.z = p.jump * 0.92;
            p.air_jumps -= 1;
            p.air_jumped_at = now;
            jump_sfx = Some(SoundEvent::AirJump);
        }

        // 호버 — 공중에서 점프를 누르고 있고 내려오는 중이면 떠 있는다 (연료를 쓴다)
        p.hovering = !p.on_ground
            && c.jump
            && !c.jump_pressed
            && p.grapple.is_none()
            && p.vel.z <= 0.5
            && p.hover_fuel > 0.0
            && p.parkour.hold.is_none()
            && m.hover_seconds > 0.0;
        if p.hovering {
            p.hover_fuel = (p.hover_fuel - dt).max(0.0);
        }
        if let Some(v) = lift {
            p.on_ground &= v <= 0.0;
            p.hovering = !p.on_ground;
        }

        // 그래플 — 갈고리 쪽으로 끌어당긴다. 가까워지거나 오래되면 놓는다
        // 갈고리가 날아가는 동안은 당기지 않는다 (박혀야 당긴다)
        let pulling = p.grapple.is_some() && p.grapple_fly <= 0.0 && !reeling;
        if p.grapple.is_some() && p.grapple_fly > 0.0 {
            p.grapple_fly = (p.grapple_fly - dt).max(0.0);
            if p.grapple_fly <= 0.0 {
                grapple_sfx = Some(SoundEvent::GrappleHook);
            }
        } else if let Some(anchor) = p.grapple.filter(|_| !reeling) {
            p.grapple_time += dt;
            let to = anchor - p.eye();
            let d = to.length();
            if d < GRAPPLE_RELEASE || p.grapple_time > GRAPPLE_MAX_TIME {
                p.grapple = None;
                p.grapple_released_at = now;
                grapple_sfx = Some(SoundEvent::GrappleRelease);
            } else {
                p.vel += to / d * (GRAPPLE_PULL * pull * dt);
                p.vel = p.vel.clamp_length_max(GRAPPLE_SPEED * pull.sqrt());
            }
        }
        if let Some(v) = lift {
            p.vel.z += (v - p.vel.z) * (dt * 8.0).min(1.0);
        } else if p.hovering {
            // 거의 멈춰 떠 있게 — 아주 천천히 내려온다
            p.vel.z += (-0.3 - p.vel.z) * (dt * 8.0).min(1.0);
        } else if !pulling {
            p.vel.z -= GRAVITY * dt;
        } else {
            p.vel.z -= GRAVITY * 0.35 * dt;
        }

        if dodged {
            self.dodged(DODGE_TIME);
            self.cue(cues::Cue::Dash, [1.0; 3]);
            self.sound(SoundEvent::Dodge);
        }
        if let Some(ev) = grapple_sfx {
            self.sound(ev);
        }
        if let Some(ev) = jump_sfx {
            self.sound(ev);
        }

        if lift.is_none() {
            self.step_hold(dt, &c);
        }
        let p = &mut self.player;
        let delta = p.vel * dt;
        let was_grounded = p.on_ground;
        let moved = move_body(
            &self.blocks,
            &self.grid,
            self.place.terrain.as_deref(),
            &mut self.scratch,
            p.pos,
            PLAYER_HALF,
            p.height(),
            delta,
            was_grounded,
        );
        p.pos = moved.pos;
        // 착지 — 공중에 있다가 땅에 닿은 순간 (손 동작의 세기용으로 떨어지던 속도도)
        let mut landed = None;
        if moved.ground && !was_grounded && p.vel.z < -2.0 {
            p.landed_at = now;
            p.land_speed = -p.vel.z;
            landed = Some(p.land_speed > 13.0);
        }
        p.on_ground = moved.ground;
        if moved.ground || (moved.ceiling && p.vel.z > 0.0) {
            p.vel.z = 0.0;
        }
        if moved.slide {
            p.vel.z = p.vel.z.max(-4.0);
        }
        if let Some(heavy) = landed {
            self.sound(SoundEvent::Land { heavy });
        }
        self.step_momentum(dt, was_grounded);
        if self.player.pos.z < KILL_Z {
            self.player.health = 0;
            self.state = State::Lost;
            self.say(String::from("추락했다"));
            self.sound(SoundEvent::PlayerDeath);
            self.sound(SoundEvent::Defeat);
        }
    }

    /// 재장전과 쏘기.
    fn step_weapon(&mut self, dt: f32, c: &Controls) {
        let now = self.time;
        self.step_perks(dt);
        let reload_pace = self.reload_pace();
        let busy = self.hands_in_use();
        let p = &mut self.player;
        // 벽·난간을 잡은 동안은 새로 쏘거나 재장전하지 못한다
        let mut c = *c;
        if busy || p.parkour.hands_busy() {
            c.fire = false;
            c.reload = false;
        }
        // 한 손으로 매달려 있으면 쏘기만 한다
        if p.parkour.hang.is_some() {
            c.reload = false;
            let empty = p.ammo.get(p.weapon) == Some(&0);
            c.fire &= !empty || self.weapons.get(p.weapon).is_none_or(|w| w.magazine == 0);
        }
        // 재장전 — 탄창이 있는 무기만. 끝나면 가득
        let magazine = self.weapons.get(p.weapon).map_or(0, |w| w.magazine);
        let ammo = p.ammo.get(p.weapon).copied().unwrap_or(0);
        let style = self.weapons.get(p.weapon).map(|w| w.reload_style);
        if p.reload > 0.0 {
            let before = 1.0 - p.reload / p.reload_total;
            p.reload -= dt * reload_pace;
            if style == Some(crate::spec::ReloadStyle::Pump) {
                let after = 1.0 - p.reload / p.reload_total;
                let steps =
                    pump_steps(p.reload_shells, after) - pump_steps(p.reload_shells, before);
                if steps > 0 {
                    let end = pump_steps(p.reload_shells, after) > p.reload_shells;
                    let event = if end {
                        SoundEvent::Reload(crate::spec::ReloadStyle::Pump)
                    } else {
                        SoundEvent::ReloadShell
                    };
                    self.sounds.push((event, None));
                }
            }
            if p.reload <= 0.0 {
                p.reload = 0.0;
                let slot = p.weapon;
                if let Some(a) = p.ammo.get_mut(slot) {
                    *a = magazine;
                }
                self.reloaded(slot);
                return;
            }
        } else if magazine > 0 && ammo < magazine && (c.reload || (c.fire && ammo == 0)) {
            let (total, style) = self
                .weapons
                .get(p.weapon)
                .map_or((1.0, crate::spec::ReloadStyle::Mag), |w| {
                    (w.reload_seconds, w.reload_style)
                });
            p.reload = total.max(0.05);
            p.reload_total = p.reload;
            p.reload_shells = magazine - ammo;
            if ammo == 0 && c.fire {
                self.sound(SoundEvent::DryFire);
            }
            // 펌프식은 한 발씩 넣는 소리가 따로 난다
            if style != crate::spec::ReloadStyle::Pump {
                self.sound(SoundEvent::Reload(style));
            }
        }

        // 볼트식 — 쏘고 나서 볼트를 당긴다
        if style == Some(crate::spec::ReloadStyle::Bolt)
            && self.player.reload <= 0.0
            && now - self.player.fired_at >= BOLT_DELAY
            && now - dt - self.player.fired_at < BOLT_DELAY
        {
            self.sound(SoundEvent::BoltCycle);
        }

        // 쏘기
        let frenzied = self.frenzied() || self.supplied();
        let quick = 1.0 + self.boost().rate;
        let p = &mut self.player;
        p.cooldown = (p.cooldown - dt).max(0.0);
        let loaded = magazine == 0 || p.ammo.get(p.weapon).is_some_and(|&a| a > 0);
        if c.fire
            && p.cooldown <= 0.0
            && p.reload <= 0.0
            && loaded
            && p.health > 0
            && let Some(w) = self.weapons.get(p.weapon).cloned()
        {
            p.cooldown = 1.0 / (w.fire_rate * quick);
            p.muzzle = 0.05;
            p.recoil = 1.0;
            p.fired_at = now;
            let last =
                magazine == 1 || (magazine > 1 && p.ammo.get(p.weapon).is_some_and(|a| *a == 1));
            // 「땅 밟을 일 없음」 — 공중에서는 더 아프고 가끔 탄을 쓰지 않는다
            let mut w = w;
            let mut free = frenzied;
            let airborne = self.gear.get(p.weapon).map_or((0.0, 0.0), |g| g.airborne);
            if !p.on_ground && airborne.0 > 0.0 {
                w.damage = (w.damage as f32 * (1.0 + airborne.0)).round() as u32;
                free |= next_f32(&mut self.rng) < airborne.1;
            }
            if magazine > 0
                && !free
                && let Some(a) = p.ammo.get_mut(p.weapon)
            {
                *a -= 1;
            }
            let buff = self.trigs.get(self.player.weapon).map_or(0.0, |t| t.buff);
            w.damage = (w.damage as f32 * (1.0 + buff)).round() as u32;
            self.sound(SoundEvent::WeaponFire(w.model.clone()));
            let breath = self.take_breath();
            let sway = if breath.is_some() { 0.0 } else { self.sway() };
            w.spread_deg *= sway;
            self.fire_player(&w, last, breath.unwrap_or(1.0));
            // 반동은 쏜 다음에 — 첫 발은 조준한 곳으로 간다
            let kick = recoil_kick(&w) * w.tune.recoil * sway * self.heat(w.fire_rate * quick);
            let p = &mut self.player;
            p.kick = (p.kick + kick * (1.0 - 0.5 * p.aim)).min(0.2);
        }
    }

    #[cfg(test)]
    pub(crate) fn add_block_for_test(&mut self, b: &crate::spec::BlockSpec) {
        self.blocks
            .push(Aabb::from_center(Vec3::from(b.center), Vec3::from(b.size)));
        self.grid = Grid::build(&self.blocks);
    }

    /// 든 무기를 통째로 바꾼다 (탄은 가득).
    pub fn set_weapons(&mut self, weapons: Vec<WeaponSpec>) {
        self.gear = match &self.loot {
            Some(t) => weapons.iter().map(|w| t.gear(w)).collect(),
            None => vec![Gear::default(); weapons.len()],
        };
        self.trigs.clear();
        self.player.ammo = weapons.iter().map(|w| w.magazine).collect();
        self.player.weapon = self.player.weapon.min(weapons.len().saturating_sub(1));
        self.weapons = weapons;
        self.stow_all();
    }

    /// 든 무기를 바꾼다. `from` 은 새 칸마다 그 무기가 있던 칸 — 남은 탄이 따라가고, 새로 든 것은 가득 차 있다.
    /// 손에 든 칸의 무기가 바뀌면 꺼내는 동작부터.
    pub fn rearm(&mut self, weapons: Vec<WeaponSpec>, from: &[Option<usize>]) {
        let ammo = std::mem::take(&mut self.player.ammo);
        self.set_weapons(weapons);
        for (now, old) in self.player.ammo.iter_mut().zip(from) {
            if let Some(n) = old.and_then(|i| ammo.get(i)) {
                *now = (*now).min(*n);
            }
        }
        let switch = self.switch_time(self.player.weapon);
        let p = &mut self.player;
        if from.get(p.weapon).copied().flatten() != Some(p.weapon) && p.weapon < self.weapons.len()
        {
            p.prev_weapon = p.weapon;
            p.reload = 0.0;
            p.cooldown = p.cooldown.max(switch);
            p.equip_at = self.time;
        }
    }

    /// 쓰러진 적에게서 부품을 얻는다 — 줍지 않아도 바로 들어온다.
    fn drop_parts(&mut self, i: usize) {
        let Some(table) = self.loot.clone() else {
            return;
        };
        let e = &self.enemies[i];
        let (boss, tough, level) = (e.boss(), e.base_health() >= 80, e.level);
        let rng = &mut self.rng;
        let got = table.parts.roll(boss, tough, level, &mut || next_f32(rng));
        for part in got {
            self.say(format!("{} 획득", table.parts.name(&part)));
            self.found.push(part);
        }
    }

    /// 쓰러진 적이 무기를 떨어뜨린다 — 센 적일수록 자주, 보스는 반드시 희귀 이상 둘.
    fn drop_loot(&mut self, i: usize) {
        let Some(table) = self.loot.clone() else {
            return;
        };
        let e = &self.enemies[i];
        let (at, boss, tough) = (e.pos, e.boss(), e.base_health() >= 80);
        let chance = if boss {
            1.0
        } else if tough {
            0.35
        } else {
            0.15
        };
        if next_f32(&mut self.rng) >= chance * self.challenge.drop {
            return;
        }
        let floor = if boss { Rarity::Rare } else { Rarity::Common };
        for n in 0..if boss { 2 } else { 1 } {
            let rng = &mut self.rng;
            let item = table.roll(floor, &mut || next_f32(rng));
            let rarity = item.rarity;
            let side = Vec3::new(0.0, if boss { n as f32 * 2.0 - 1.0 } else { 0.0 }, 0.0);
            self.add_drop(item, at + side);
            self.sound_at(SoundEvent::LootDrop(rarity), at + side);
        }
    }

    /// 무기를 땅에 놓는다. 너무 많으면 가장 낮은 등급의 오래된 것부터 치운다.
    pub fn add_drop(&mut self, item: Item, at: Vec3) {
        let Some(weapon) = self.loot.as_ref().and_then(|t| t.build(&item)) else {
            return;
        };
        let z = self.ground_below(at + Vec3::Z, 20.0).unwrap_or(at.z);
        if self.drops.len() >= MAX_DROPS
            && let Some((i, _)) = self
                .drops
                .iter()
                .enumerate()
                .min_by_key(|(i, d)| (d.item.rarity, *i))
        {
            self.drops.remove(i);
        }
        self.drops.push(Drop {
            item,
            weapon,
            pos: at.with_z(z),
            born: self.time,
        });
    }

    /// 줍을 수 있는 무기의 번호 — 가깝고 바라보는 것.
    #[must_use]
    pub fn pickup(&self) -> Option<usize> {
        if self.state != State::Playing || self.third_person() {
            return None;
        }
        let (eye, fwd) = (self.player.eye(), self.player.forward());
        self.drops
            .iter()
            .enumerate()
            .filter(|(_, d)| d.pos.distance(self.player.pos) <= PICKUP_RANGE)
            .map(|(i, d)| {
                let to = (d.pos + Vec3::Z * 0.5 - eye).normalize_or(fwd);
                (i, to.dot(fwd))
            })
            .filter(|(_, look)| *look > 0.55)
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    /// `p` 바로 아래 지형 윗면 높이 — `max_drop` m 안에 없으면 `None` (블롭 그림자를 놓을 자리).
    #[must_use]
    pub fn ground_below(&self, p: Vec3, max_drop: f32) -> Option<f32> {
        let mut near = Vec::new();
        let column = Aabb {
            min: Vec3::new(p.x - 0.01, p.y - 0.01, p.z - max_drop),
            max: Vec3::new(p.x + 0.01, p.y + 0.01, p.z),
        };
        self.grid.near(&column, &mut near);
        near.iter()
            .filter_map(|&i| self.blocks[i as usize].ray(p, Vec3::NEG_Z))
            .filter(|t| *t <= max_drop)
            .fold(None, |best: Option<f32>, t| {
                Some(best.map_or(t, |b| b.min(t)))
            })
            .map(|t| p.z - t)
            .into_iter()
            .chain(
                self.place
                    .floor(p.x, p.y)
                    .filter(|h| *h <= p.z && p.z - h <= max_drop),
            )
            .reduce(f32::max)
    }

    /// 광선이 처음 닿는 거리와 (적이면) 그 적 번호. `skip` 적은 빼고 본다.
    fn trace(&self, origin: Vec3, dir: Vec3, range: f32, skip: &[usize]) -> (f32, Option<usize>) {
        let mut best = self
            .terrain_ray(origin, dir, range)
            .map_or(range, |(t, _)| t);
        let mut who = None;
        for b in &self.blocks {
            if let Some(t) = b.ray(origin, dir)
                && t < best
            {
                best = t;
            }
        }
        for (i, e) in self.enemies.iter().enumerate() {
            if !e.alive() || skip.contains(&i) {
                continue;
            }
            if let Some(t) = e.bounds().ray(origin, dir)
                && t < best
            {
                best = t;
                who = Some(i);
            }
        }
        (best, who)
    }

    /// 두 점 사이가 상자에 막혀 있지 않은가.
    fn clear_line(&self, from: Vec3, to: Vec3) -> bool {
        let d = to - from;
        let len = d.length();
        if len < 1e-4 {
            return true;
        }
        let dir = d / len;
        !self
            .blocks
            .iter()
            .any(|b| b.ray(from, dir).is_some_and(|t| t < len - 0.05))
            && self.terrain_ray(from, dir, len - 0.05).is_none()
    }

    /// 옆걸음을 고른다 (시선 확인과 같은 주기). 사거리 안에서 플레이어를 보고 있으면
    /// 왼쪽·오른쪽·멈춤을 번갈아 고르고, 한 주기 안에 낭떠러지를 만나는 쪽으로는 가지 않는다.
    fn choose_strafe(&mut self, i: usize, dist: f32) {
        let now = self.time;
        let e = &mut self.enemies[i];
        if now < e.reload_until {
            e.strafe_timer = 0.0; // 다 갈면 바로 새로 고른다
            return;
        }
        if !e.sees_player || e.speed <= 0.0 || dist > e.attack_range * 0.7 {
            e.strafe = 0.0;
            return;
        }
        e.strafe_timer -= SIGHT_INTERVAL;
        if e.strafe_timer <= 0.0 {
            let roll = next_f32(&mut self.rng);
            e.strafe = if roll < 0.35 {
                1.0
            } else if roll < 0.7 {
                -1.0
            } else {
                0.0
            };
            e.strafe_timer = 0.6 + next_f32(&mut self.rng) * 0.9;
        }
        let e = &self.enemies[i];
        if e.strafe != 0.0 {
            let reach = e.speed * STRAFE_SPEED * SIGHT_INTERVAL + e.half() + 0.1;
            let ahead = e.pos + e.left() * (e.strafe * reach) + Vec3::Z * STEP_HEIGHT;
            let floor = ahead - Vec3::Z * (STEP_HEIGHT + STRAFE_DROP);
            // 다른 적과 겹치는 쪽으로도 가지 않는다
            let crowded = self.enemies.iter().enumerate().any(|(j, o)| {
                j != i
                    && o.alive()
                    && (o.pos.z - e.pos.z).abs() < e.height
                    && (o.pos - ahead).truncate().length() < o.half() + e.half()
            });
            if crowded || self.clear_line(ahead, floor) {
                self.enemies[i].strafe = 0.0;
            }
        }
    }

    fn step_enemies(&mut self, dt: f32) {
        // 알아챈 적은 미끼가 서 있는 동안 그쪽을 노린다
        let decoy = self.decoy().map(|d| d.pos);
        for i in 0..self.enemies.len() {
            if !self.enemies[i].alive() {
                continue;
            }
            // 시선 — 몇 tick 에 한 번
            let (eye, dist) = {
                let e = &self.enemies[i];
                (e.eye(), e.pos.distance(self.player.pos))
            };
            if self.sleeps(i, dist) {
                continue;
            }
            if self.enemies[i].turned(self.time) {
                self.step_turned(i, dt);
                continue;
            }
            // 습격대와 포탑에 맞은 적은 모듈을 노린다
            let goal = self.quarry(i);
            let post = match goal {
                Goal::Post(k) => Some(k),
                Goal::Player => None,
            };
            let shell = post.map(|k| self.post_box(k));
            let e = &self.enemies[i];
            let fooled = decoy.filter(|_| e.alert && post.is_none());
            let prey = match post {
                Some(k) => self.posts[k].pos,
                None => fooled.unwrap_or(self.player.pos),
            };
            // 연막에 숨은 플레이어는 잊는다. 습격대는 잊지 않고 멈춰 선다
            let lost = post.is_none() && fooled.is_none() && self.unseen(self.enemies[i].pos);
            if lost {
                let e = &mut self.enemies[i];
                e.sees_player = false;
                e.alert &= e.raider;
                e.strafe = 0.0;
            }
            let e = &self.enemies[i];
            // 모듈은 겉면을 겨눈다 — 한가운데는 제 상자가 가린다
            let target = match shell {
                Some(b) => {
                    let mid = Vec3::new(eye.x, eye.y, b.center().z);
                    mid.clamp(b.min, b.max)
                }
                None => prey + Vec3::Z * (self.player.height() * 0.6),
            };
            let dist = match shell {
                Some(b) => b.nearest(e.pos + Vec3::Z * 0.5).distance(e.pos),
                None => e.pos.distance(prey),
            };
            let sight = if self.place.open {
                place::OPEN_SIGHT
            } else {
                SIGHT_RANGE
            };
            self.enemies[i].sight_timer -= dt;
            if self.enemies[i].sight_timer <= 0.0 {
                self.enemies[i].sight_timer += SIGHT_INTERVAL;
                // 「조용한 발」 — 아직 알아채지 못한 적에게만
                let near = if self.enemies[i].alert {
                    sight
                } else {
                    sight * (1.0 - self.perks.quiet)
                };
                let sees = !lost && dist <= near && self.clear_line(eye, target);
                let now = self.time;
                let e = &mut self.enemies[i];
                e.sees_player = sees;
                let alerted = sees && !e.alert;
                if alerted {
                    e.alerted_at = now;
                }
                if sees {
                    e.alert = true;
                    e.seen_at = now;
                }
                if alerted {
                    self.sound_at(SoundEvent::EnemyAlert, eye);
                }
                self.choose_strafe(i, dist);
            }

            // 보스 — 예고와 공격을 하는 동안은 걷지도 쏘지도 않는다
            let busy = self.step_boss(i, dt, prey, dist);
            if self.state != State::Playing {
                return;
            }
            let now = self.time;
            let wounds = self.perks.wounds;
            let e = &mut self.enemies[i];
            // 기절·한기 — 0 이면 움직이지도 쏘지도 않는다
            let pace = e.pace(now, wounds);
            if pace <= 0.0 {
                e.strafe = 0.0;
            }
            let speed = if busy { 0.0 } else { e.speed * pace };
            let to_player = prey - e.pos;
            let flat = Vec2::new(to_player.x, to_player.y);
            if e.flash > 0.0 {
                e.seen_at = e.seen_at.max(now); // 맞는 동안은 잊지 않는다
            }
            // 놓친 지 오래면 잊는다 — 열린 맵에서만
            if self.place.open && e.alert && !e.raider && now - e.seen_at.max(e.alerted_at) > FORGET
            {
                e.alert = false;
                e.mark = None;
            }
            // 다가갈 것인가 — 사거리의 70% 까지, 가려져 있으면 보일 때까지
            let near = if e.sees_player {
                e.attack_range * 0.7
            } else {
                1.5
            };
            let chase = e.alert && !lost && speed > 0.0 && dist > near;
            let blind = !e.sees_player || now < e.detour;
            let arrived = e.alert && !chase;
            let home = self.fresh.get(i).map(|f| (f.pos - e.pos).truncate());
            let way = if chase && blind {
                // 미끼로 가는 길은 따로 만들지 않는다 — 잠깐이다
                let to = if fooled.is_some() { None } else { Some(prey) };
                to.and_then(|to| self.way_to(i, goal, to))
            } else {
                None
            };
            let e = &mut self.enemies[i];
            if e.alert && pace > 0.0 && flat.length() > 1e-3 {
                // 안 보이는 동안은 가는 쪽을 본다
                let look = way.filter(|_| !e.sees_player).unwrap_or(flat);
                let want = look.y.atan2(look.x);
                if e.guard > 0.0 {
                    let d = want - e.yaw;
                    let d = d.sin().atan2(d.cos());
                    e.yaw += d.clamp(-GUARD_TURN * dt, GUARD_TURN * dt);
                } else {
                    e.yaw = want;
                }
            }
            let mut delta = Vec3::new(0.0, 0.0, e.vel_z * dt);
            let back = home.filter(|h| {
                self.place.open && !e.alert && speed > 0.0 && h.length() > 1.5 && now >= e.detour
            });
            if let Some(h) = back {
                // 잊은 적은 제자리로 걸어 돌아간다. 막히면 그 자리에 머문다
                let dir = h.normalize_or_zero();
                e.yaw = dir.y.atan2(dir.x);
                delta.x = dir.x * speed * 0.7 * dt;
                delta.y = dir.y * speed * 0.7 * dt;
            } else if chase {
                let mut dir = way.unwrap_or_else(|| flat.normalize_or_zero());
                if now < e.nudge {
                    dir = Vec2::from_angle(e.nudge_side * 1.4).rotate(dir);
                }
                delta.x = dir.x * speed * dt;
                delta.y = dir.y * speed * dt;
                e.strafe = 0.0;
            } else if self.time < e.reload_until {
                e.strafe = 0.0; // 탄창을 가는 동안은 멈춘다 — 치고 들어갈 틈
            } else if e.strafe != 0.0 {
                let side = e.left() * (e.strafe * speed * STRAFE_SPEED * dt);
                delta.x = side.x;
                delta.y = side.y;
            }
            let bound = e.bound(now);
            if bound {
                delta.x = 0.0;
                delta.y = 0.0;
                e.strafe = 0.0;
            }
            e.vel_z -= GRAVITY * dt;
            let half = e.half();
            let height = e.height;
            let moved = move_body(
                &self.blocks,
                &self.grid,
                self.place.terrain.as_deref(),
                &mut self.scratch,
                e.pos,
                half,
                height,
                delta,
                true,
            );
            let e = &mut self.enemies[i];
            let gone = (moved.pos - e.pos).truncate().length();
            e.moving = gone > 1e-4;
            // 가려는데 제자리면 막힌 것이다 — 한동안 길 지도를 따른다
            if (chase || back.is_some()) && !bound && gone < speed * dt * 0.3 {
                e.stuck += dt;
                if e.stuck > 0.3 {
                    e.stuck = 0.0;
                    if way.is_some() {
                        e.nudge = now + 0.2;
                        e.nudge_side = -e.nudge_side;
                    }
                    e.detour = now + if chase { e.detour_for } else { 20.0 };
                    e.detour_for = (e.detour_for * 2.0).min(DETOUR * 8.0);
                }
            } else {
                e.stuck = 0.0;
            }
            if arrived {
                e.detour_for = DETOUR;
            }
            e.pos = moved.pos;
            if !e.moving {
                e.strafe = 0.0; // 벽에 막혔다 — 다음에 다시 고른다
            }
            if moved.ground || moved.ceiling {
                e.vel_z = 0.0;
            } else if moved.slide {
                e.vel_z = e.vel_z.max(-4.0);
            }
            if e.pos.z < KILL_Z {
                e.health = 0;
                e.died_at.get_or_insert(self.time);
                continue;
            }

            // 쏘기
            e.cooldown -= dt * pace;
            if e.alert
                && !busy
                && pace > 0.0
                && e.sees_player
                && dist <= e.attack_range
                && e.cooldown <= 0.0
                && self.time >= e.reload_until
                && (e.guard <= 0.0 || e.faces(prey))
            {
                e.cooldown = 1.0 / e.fire_rate;
                e.shot_at = self.time;
                // 몇 발마다 탄창 교체 — 플레이어가 치고 들어갈 틈
                e.shots += 1;
                let fire_kind = if e.melee() {
                    EnemyFireKind::Assassin
                } else if e.boss() {
                    EnemyFireKind::Boss
                } else if e.model == "bot_sniper" {
                    EnemyFireKind::Sniper
                } else if e.model == "bot_heavy" || e.shot.flies() {
                    EnemyFireKind::Heavy
                } else {
                    EnemyFireKind::Trooper
                };
                if e.melee() {
                    // 휘두르기 — 회피 중이면 헛친다
                    let damage = e.might(wounds) as i32;
                    let swing = match e.beast_voice() {
                        Some(v) => SoundEvent::Nest(v.attack),
                        None => SoundEvent::EnemyFire(fire_kind),
                    };
                    self.sound_at(swing, eye);
                    if let Some(k) = post {
                        self.hurt_post(k, damage as f32);
                    } else if fooled.is_none() && self.evading() {
                        self.slipped();
                    } else if fooled.is_none() {
                        self.hurt_player(damage, Some(i), eye);
                        if self.state != State::Playing {
                            return;
                        }
                    }
                    continue;
                }
                if e.shots >= ENEMY_MAGAZINE {
                    e.shots = 0;
                    e.reload_until = self.time + ENEMY_RELOAD;
                    e.strafe = 0.0;
                }
                if e.shot.flies() {
                    // 투사체 — 지금 자리를 겨눈다(움직이면 피할 수 있다). 명중률이 낮을수록 흩어진다
                    let (shot, damage, range) =
                        (e.shot.clone(), e.might(wounds), e.attack_range * 2.0);
                    let cone = ((1.0 - e.accuracy) * 5.0).to_radians();
                    let muzzle = e.muzzle();
                    let dir = shots::aim_at(eye, target, &shot);
                    let dir = spread(dir, cone, &mut self.rng);
                    self.sound_at(SoundEvent::EnemyFire(fire_kind), eye);
                    self.launch((eye, muzzle), dir, &shot, (damage, range), Some(i), None);
                    continue;
                }
                let chance = e.accuracy * (1.0 - 0.5 * (dist / e.attack_range).min(1.0));
                let damage = e.might(wounds) as i32;
                let from = e.muzzle();
                let roll = next_f32(&mut self.rng);
                self.sound_at(SoundEvent::EnemyFire(fire_kind), eye);
                // 회피 중에는 맞지 않는다
                let aimed = roll < chance;
                let hit = aimed && (fooled.is_some() || post.is_some() || !self.evading());
                if aimed && !hit {
                    self.slipped();
                }
                let to = if hit {
                    target
                } else {
                    // 빗나간 탄은 플레이어 둘레로
                    let side = Vec3::new(
                        next_f32(&mut self.rng) - 0.5,
                        next_f32(&mut self.rng) - 0.5,
                        next_f32(&mut self.rng) - 0.3,
                    ) * 2.0;
                    // 빗나간 탄은 뒤쪽 벽·바닥까지 날아가 맞는다
                    let aim = target + side;
                    let dir = (aim - eye).normalize_or(Vec3::X);
                    match self.wall_on(eye, dir, dist + 30.0) {
                        Some((t, normal)) => {
                            self.hit_wall(eye + dir * t, normal);
                            eye + dir * t
                        }
                        None => eye + dir * (dist + 30.0),
                    }
                };
                self.tracers.push(Tracer {
                    from,
                    to,
                    life: TRACER_LIFE,
                    mine: false,
                    color: [1.0, 0.35, 0.25],
                    shooter: Some(i),
                });
                if let Some(k) = post.filter(|_| hit) {
                    self.hurt_post(k, damage as f32);
                } else if hit && fooled.is_none() {
                    self.hurt_player(damage, Some(i), eye);
                    if self.state != State::Playing {
                        return;
                    }
                }
            }
        }
    }

    fn check_goal(&mut self) {
        let won = match self.goal.kind {
            GoalKind::KillAll => !self.enemies.is_empty() && self.enemies_left() == 0,
            GoalKind::Reach => {
                let c = Vec3::from(self.goal.center);
                let d = self.player.pos - c;
                Vec2::new(d.x, d.y).length() <= self.goal.radius && d.z.abs() <= 2.5
            }
            GoalKind::Survive => self.time >= self.goal.seconds,
        };
        if won {
            self.state = State::Won;
            self.say(String::from("승리!"));
            self.sound(SoundEvent::Victory);
        }
    }
}

/// 몸을 옮긴 결과.
#[derive(Clone, Copy, Debug)]
struct Moved {
    pos: Vec3,
    /// 아래로 막혔다 (땅에 섰다).
    ground: bool,
    /// 위로 막혔다 (천장).
    ceiling: bool,
    /// 가파른 지형에서 미끄러지는 중.
    slide: bool,
}

/// 몸 상자를 `delta` 만큼 옮긴다 — X, Y, Z 차례로 밀어내고, 땅에 있으면 턱을 올라선다.
#[allow(clippy::too_many_arguments)]
fn move_body(
    blocks: &[Aabb],
    grid: &Grid,
    terrain: Option<&TerrainData>,
    scratch: &mut Vec<u32>,
    feet: Vec3,
    half: f32,
    height: f32,
    delta: Vec3,
    grounded: bool,
) -> Moved {
    let sweep = {
        let a = Aabb::body(feet, half, height);
        let b = Aabb::body(feet + delta, half, height);
        Aabb {
            min: a.min.min(b.min) - Vec3::splat(STEP_HEIGHT),
            max: a.max.max(b.max) + Vec3::splat(STEP_HEIGHT),
        }
    };
    grid.near(&sweep, scratch);
    let near: Vec<Aabb> = scratch.iter().map(|&i| blocks[i as usize]).collect();
    let blocked = |p: Vec3| -> Option<Aabb> {
        let body = Aabb::body(p, half, height);
        near.iter().find(|b| body.overlaps(b)).copied()
    };

    // 지형 — 오르막이면 올려 주고, 가파르거나 머리가 막히면 그 축은 못 간다
    let climbed = |from: Vec3, to: Vec3| match terrain {
        Some(t) => place::climb(t, from, to).filter(|p| p.z <= to.z || blocked(*p).is_none()),
        None => Some(to),
    };

    let mut pos = feet;
    for axis in 0..2 {
        if delta[axis] == 0.0 {
            continue;
        }
        let mut next = pos;
        next[axis] += delta[axis];
        if let Some(hit) = blocked(next) {
            // 턱이면 올라선다
            let rise = hit.max.z - pos.z;
            if grounded && rise > 0.0 && rise <= STEP_HEIGHT {
                let mut up = next;
                up.z = hit.max.z + EPS * 2.0;
                if blocked(up).is_none() {
                    pos = up;
                    continue;
                }
            }
            // 막힌 면에 붙인다
            next[axis] = if delta[axis] > 0.0 {
                hit.min[axis] - half - EPS * 2.0
            } else {
                hit.max[axis] + half + EPS * 2.0
            };
            if blocked(next).is_none() {
                pos = next;
            }
        } else if let Some(next) = climbed(pos, next) {
            pos = next;
        }
    }

    let mut ground = false;
    let mut ceiling = false;
    let mut next = pos;
    next.z += delta.z;
    if let Some(hit) = blocked(next) {
        if delta.z < 0.0 {
            next.z = hit.max.z + EPS * 2.0;
            ground = true;
        } else {
            next.z = hit.min.z - height - EPS * 2.0;
            ceiling = true;
        }
        if blocked(next).is_none() {
            pos = next;
        }
    } else {
        pos = next;
        // 아래로 아주 조금만 내려가 봐서 막히면 서 있는 것
        if delta.z <= 0.0 {
            let mut probe = pos;
            probe.z -= 0.02;
            ground = blocked(probe).is_some();
        }
    }
    let mut slide = false;
    if let Some(t) = terrain {
        let s = place::settle(t, pos, delta, grounded, ground, |p| blocked(p).is_none());
        (pos, ground, slide) = (s.pos, s.ground, s.slide);
    }
    Moved {
        pos,
        ground,
        ceiling,
        slide,
    }
}

/// 방향을 원뿔 `angle`(라디안) 안에서 흔든다.
/// 펌프식 재장전이 `t`(0~1) 만큼 됐을 때 지난 단계 — 넣은 탄 수, 다 넣고 당겼으면 하나 더.
/// 길이의 비는 손 동작(시작 0.35 · 한 발 0.45 · 끝 0.45초)과 같다.
fn pump_steps(shells: u32, t: f32) -> u32 {
    let n = shells.max(1);
    let total = 0.35 + 0.45 * n as f32 + 0.45;
    let at = t * total - 0.35;
    if at >= 0.45 * n as f32 {
        n + 1
    } else {
        // 동작의 가운데에서 탄이 들어간다
        ((at / 0.45 + 0.5).max(0.0) as u32).min(n)
    }
}

/// 한 발에 시점이 들리는 양 (라디안) — 산탄총·저격은 크게, 기관단총은 작게.
#[must_use]
pub fn recoil_kick(w: &WeaponSpec) -> f32 {
    if w.pellets > 1 {
        0.06
    } else if w.fire_rate <= 1.5 {
        0.07
    } else if w.fire_rate >= 10.0 {
        0.008
    } else {
        0.012
    }
}

/// 정조준 때 시야각 배율 — 저격은 크게 당긴다.
#[must_use]
pub fn aim_zoom(w: &WeaponSpec) -> f32 {
    // 저격총 모델은 경통이 막혀 있어 늘 조준경 화면으로. 로켓 같은 투사체는 사거리가 길어도 조준경을 쓰지 않는다
    if w.model == "weapon_sniper_rifle"
        || (!w.shot.flies() && w.pellets <= 1 && w.range >= 100.0 && w.fire_rate <= 1.5)
    {
        0.3
    } else {
        0.72
    }
}

fn spread(dir: Vec3, angle: f32, rng: &mut u64) -> Vec3 {
    if angle <= 0.0 {
        return dir;
    }
    let right = dir.cross(Vec3::Z).normalize_or(Vec3::Y);
    let up = right.cross(dir);
    let r = angle * next_f32(rng).sqrt();
    let a = std::f32::consts::TAU * next_f32(rng);
    (dir + (right * a.cos() + up * a.sin()) * r.tan()).normalize()
}

fn next_u64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// `[0, 1)`.
pub(crate) fn next_f32(state: &mut u64) -> f32 {
    (next_u64(state) >> 40) as f32 / (1u64 << 24) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::{BlockSpec, EnemySpec};

    const DT: f32 = 1.0 / 60.0;

    fn run(world: &mut World, ticks: usize, c: Controls) {
        for _ in 0..ticks {
            world.step(DT, &c);
        }
    }

    fn empty_spec() -> GameSpec {
        let mut spec = GameSpec::starter();
        spec.blocks = vec![BlockSpec {
            center: [0.0, 0.0, -0.5],
            size: [100.0, 100.0, 1.0],
            color: [0.5; 3],
            texture: String::new(),
        }];
        spec.enemies.clear();
        spec.player.spawn = [0.0, 0.0, 0.0];
        spec
    }

    fn block(center: [f32; 3], size: [f32; 3]) -> BlockSpec {
        BlockSpec {
            center,
            size,
            color: [0.5; 3],
            texture: String::new(),
        }
    }

    /// 펌프는 한 발씩 넣는 소리 뒤에 당기는 소리, 볼트는 한 발에 한 번, 빈 총은 딸깍.
    #[test]
    fn reloads_bolts_and_aiming_make_their_own_sounds() {
        use crate::spec::ReloadStyle;
        let heard = |world: &mut World, ticks: usize, c: &Controls| {
            let mut all = Vec::new();
            for _ in 0..ticks {
                world.step(DT, c);
                all.extend(world.take_sounds().into_iter().map(|(e, _)| e));
            }
            all
        };
        let gun = |style: ReloadStyle, left: u32| {
            let mut spec = empty_spec();
            spec.weapons.truncate(1);
            spec.weapons[0].reload_style = style;
            spec.weapons[0].magazine = 6;
            spec.weapons[0].reload_seconds = 2.0;
            spec.weapons[0].fire_rate = 1.0;
            let mut world = World::from_spec(&spec, 1);
            run(&mut world, 30, Controls::default());
            world.player.ammo[0] = left;
            world.take_sounds();
            world
        };
        let idle = Controls::default();
        let count = |all: &[SoundEvent], e: SoundEvent| all.iter().filter(|x| **x == e).count();

        let mut world = gun(ReloadStyle::Pump, 2);
        let mut all = heard(
            &mut world,
            1,
            &Controls {
                reload: true,
                ..idle
            },
        );
        all.extend(heard(&mut world, 150, &idle));
        assert_eq!(count(&all, SoundEvent::ReloadShell), 4, "{all:?}");
        assert_eq!(count(&all, SoundEvent::Reload(ReloadStyle::Pump)), 1);
        assert_eq!(all.last(), Some(&SoundEvent::Reload(ReloadStyle::Pump)));

        let fire = Controls { fire: true, ..idle };
        let mut world = gun(ReloadStyle::Bolt, 6);
        let mut all = heard(&mut world, 1, &fire);
        all.extend(heard(&mut world, 60, &idle));
        assert_eq!(count(&all, SoundEvent::BoltCycle), 1, "{all:?}");

        let mut world = gun(ReloadStyle::Mag, 0);
        let all = heard(&mut world, 30, &fire);
        assert_eq!(count(&all, SoundEvent::DryFire), 1);
        assert_eq!(count(&all, SoundEvent::Reload(ReloadStyle::Mag)), 1);

        let mut world = gun(ReloadStyle::Mag, 6);
        let all = heard(&mut world, 60, &Controls { aim: true, ..idle });
        assert_eq!(count(&all, SoundEvent::AimIn), 1);
    }

    #[test]
    fn the_player_stands_on_the_floor_and_falls_off_the_edge() {
        let mut spec = empty_spec();
        spec.player.spawn = [0.0, 0.0, 3.0];
        let mut world = World::from_spec(&spec, 1);
        run(&mut world, 120, Controls::default());
        assert!(world.player.on_ground);
        assert!(world.player.pos.z.abs() < 0.01, "{}", world.player.pos);

        spec.player.spawn = [200.0, 0.0, 0.0];
        let mut world = World::from_spec(&spec, 1);
        run(&mut world, 300, Controls::default());
        assert_eq!(world.state, State::Lost);
    }

    #[test]
    fn walls_stop_the_player_and_low_steps_are_climbed() {
        let mut spec = empty_spec();
        spec.blocks.push(block([5.0, 0.0, 2.0], [1.0, 10.0, 4.0]));
        spec.blocks.push(block([0.0, 5.0, 0.2], [2.0, 2.0, 0.4]));
        let walk = Controls {
            walk: Vec2::X,
            ..Controls::default()
        };
        let mut world = World::from_spec(&spec, 1);
        run(&mut world, 30, Controls::default());
        run(&mut world, 180, walk);
        let x = world.player.pos.x;
        assert!(x < 4.5 && x > 4.0, "벽(4.5) 앞에서 멈춘다: {x}");

        // 북쪽(+Y)을 보고 걸으면 0.4m 턱에 올라선다
        spec.player.yaw_deg = 90.0;
        let mut world = World::from_spec(&spec, 1);
        run(&mut world, 30, Controls::default());
        run(&mut world, 50, walk);
        assert!(
            (world.player.pos.z - 0.4).abs() < 0.02,
            "턱 위: {}",
            world.player.pos
        );
    }

    #[test]
    fn jumping_leaves_the_ground_and_lands_again() {
        let mut world = World::from_spec(&empty_spec(), 1);
        run(&mut world, 20, Controls::default());
        let jump = Controls {
            jump: true,
            ..Controls::default()
        };
        world.step(DT, &jump);
        run(&mut world, 10, Controls::default());
        assert!(world.player.pos.z > 0.5);
        run(&mut world, 120, Controls::default());
        assert!(world.player.on_ground);
    }

    fn one_enemy(pos: [f32; 3]) -> EnemySpec {
        EnemySpec {
            name: String::from("표적"),
            pos,
            health: 30,
            speed: 0.0,
            damage: 10,
            attack_range: 5.0,
            fire_rate: 1.0,
            accuracy: 1.0,
            height: 1.8,
            color: [1.0, 0.0, 0.0],
            model: String::new(),
            guard: 0.0,
            shield: 0,
            organic: false,
            shot: ShotSpec::hitscan(),
        }
    }

    #[test]
    fn shooting_kills_an_enemy_and_wins_kill_all() {
        let mut spec = empty_spec();
        spec.enemies.push(one_enemy([10.0, 0.0, 0.0]));
        spec.weapons[0].spread_deg = 0.0;
        let mut world = World::from_spec(&spec, 7);
        run(&mut world, 10, Controls::default());
        let fire = Controls {
            fire: true,
            ..Controls::default()
        };
        run(&mut world, 60, fire);
        assert_eq!(world.enemies_left(), 0);
        assert_eq!(world.state, State::Won);
        assert!(world.log.iter().any(|l| l.text.contains("표적 처치")));
    }

    #[test]
    fn an_empty_magazine_reloads_and_switching_cancels_it() {
        let mut spec = empty_spec();
        spec.weapons[0].magazine = 3;
        spec.weapons[0].reload_seconds = 0.5;
        spec.weapons[0].fire_rate = 30.0;
        let mut world = World::from_spec(&spec, 1);
        let fire = Controls {
            fire: true,
            ..Controls::default()
        };
        run(&mut world, 12, fire);
        assert_eq!(world.player.ammo[0], 0);
        assert!(
            world.player.reload > 0.0,
            "빈 탄창으로 쏘면 재장전이 시작된다"
        );
        run(&mut world, 10, fire);
        assert_eq!(world.player.ammo[0], 0, "재장전 중에는 쏘지 않는다");
        assert!(world.player.reload > 0.0);
        run(&mut world, 30, Controls::default());
        assert_eq!(world.player.ammo[0], 3, "다 끝나면 가득");

        // 하나 쏘고 R → 재장전, 무기를 바꾸면 취소
        run(&mut world, 1, fire);
        world.step(
            DT,
            &Controls {
                reload: true,
                ..Controls::default()
            },
        );
        assert!(world.player.reload > 0.0);
        world.step(
            DT,
            &Controls {
                select: Some(1),
                ..Controls::default()
            },
        );
        assert_eq!(world.player.reload, 0.0);
        assert!(world.player.recoil < 1.0, "반동은 줄어든다");
    }

    #[test]
    fn recoil_lifts_the_view_and_settles_and_aiming_slows_and_tightens() {
        let mut spec = empty_spec();
        spec.weapons[0].fire_rate = 10.0;
        let mut world = World::from_spec(&spec, 1);
        run(&mut world, 3, Controls::default());
        world.step(
            DT,
            &Controls {
                fire: true,
                ..Controls::default()
            },
        );
        let kicked = world.player.kick;
        assert!(
            kicked > 0.0 && world.player.forward().z > 0.0,
            "쏘면 시점이 들린다"
        );
        run(&mut world, 60, Controls::default());
        assert!(world.player.kick < kicked * 0.01, "저절로 돌아온다");

        let aim = Controls {
            aim: true,
            walk: Vec2::new(1.0, 0.0),
            ..Controls::default()
        };
        run(&mut world, 30, aim);
        assert!(world.player.aim > 0.95);
        let speed = Vec2::new(world.player.vel.x, world.player.vel.y).length();
        assert!(
            speed < spec.player.move_speed * 0.6,
            "조준하면 느리다: {speed}"
        );
        assert!(aim_zoom(&spec.weapons[0]) < 1.0);
        assert!(
            aim_zoom(&spec.weapons[3]) > 0.5,
            "로켓은 저격 조준경이 아니다"
        );
    }

    #[test]
    fn sprinting_is_faster_and_only_forward() {
        let spec = empty_spec();
        let speed_after = |c: Controls| {
            let mut w = World::from_spec(&spec, 1);
            run(&mut w, 10, Controls::default());
            run(&mut w, 30, c);
            Vec2::new(w.player.vel.x, w.player.vel.y).length()
        };
        let walk = Controls {
            walk: Vec2::new(1.0, 0.0),
            ..Controls::default()
        };
        let sprint = Controls {
            sprint: true,
            ..walk
        };
        let back = Controls {
            walk: Vec2::new(-1.0, 0.0),
            sprint: true,
            ..Controls::default()
        };
        assert!(speed_after(sprint) > speed_after(walk) * 1.4);
        assert!(
            (speed_after(back) - spec.player.move_speed).abs() < 0.2,
            "뒤로는 달리지 않는다"
        );
    }

    #[test]
    fn a_dodge_slides_its_distance_then_waits_for_cooldown() {
        let spec = empty_spec();
        let mut w = World::from_spec(&spec, 1);
        run(&mut w, 10, Controls::default());
        let start = w.player.pos;
        let dodge = Controls {
            dodge: true,
            walk: Vec2::new(0.0, 1.0),
            ..Controls::default()
        };
        w.step(DT, &dodge);
        run(&mut w, 20, Controls::default());
        let moved = w.player.pos - start;
        let d = spec.player.moves.dodge_distance;
        assert!(
            moved.y > d * 0.85 && moved.x.abs() < 0.2,
            "왼쪽으로 {d}m 안팎: {moved}"
        );
        // 대기 중에는 다시 안 된다
        let before = w.player.pos;
        w.step(DT, &dodge);
        run(&mut w, 20, Controls::default());
        assert!((w.player.pos - before).length() < 0.5);
    }

    #[test]
    fn air_jumps_add_height_once_and_refill_on_landing() {
        let spec = empty_spec();
        let apex = |extra_presses: usize| {
            let mut w = World::from_spec(&spec, 1);
            run(&mut w, 10, Controls::default());
            w.step(
                DT,
                &Controls {
                    jump: true,
                    jump_pressed: true,
                    ..Controls::default()
                },
            );
            let mut top = w.player.pos.z;
            for tick in 0..120 {
                let press = tick == 15 || (extra_presses > 1 && tick == 30);
                w.step(
                    DT,
                    &Controls {
                        jump: press,
                        jump_pressed: press && tick < 15 * extra_presses + 1,
                        ..Controls::default()
                    },
                );
                top = top.max(w.player.pos.z);
            }
            (top, w.player.on_ground, w.player.air_jumps)
        };
        let (single, ..) = apex(0);
        let (double, landed, refilled) = apex(1);
        let (triple, ..) = apex(2);
        assert!(
            double > single + 0.5,
            "더블 점프가 더 높다 {single} → {double}"
        );
        assert!((triple - double).abs() < 0.05, "공중 점프는 한 번뿐");
        assert!(landed && refilled == spec.player.moves.air_jumps);
    }

    #[test]
    fn hovering_holds_the_player_up_while_fuel_lasts() {
        let mut spec = empty_spec();
        spec.player.moves.air_jumps = 0;
        let airtime = |hold: bool| {
            let mut w = World::from_spec(&spec, 1);
            run(&mut w, 10, Controls::default());
            w.step(
                DT,
                &Controls {
                    jump: true,
                    jump_pressed: true,
                    ..Controls::default()
                },
            );
            let mut ticks = 0;
            while !w.player.on_ground && ticks < 600 {
                w.step(
                    DT,
                    &Controls {
                        jump: hold,
                        ..Controls::default()
                    },
                );
                ticks += 1;
            }
            (ticks, w.player.hover_fuel)
        };
        let (plain, _) = airtime(false);
        let (hover, fuel) = airtime(true);
        let seconds = spec.player.moves.hover_seconds;
        assert!(
            hover as f32 * DT > plain as f32 * DT + seconds * 0.8,
            "{plain} → {hover} ticks"
        );
        assert!(fuel < 0.1, "연료를 다 썼다");
    }

    #[test]
    fn a_grapple_pulls_toward_the_wall_and_lets_go_near_it() {
        let mut spec = empty_spec();
        spec.blocks.push(block([12.0, 0.0, 4.0], [1.0, 8.0, 8.0]));
        let mut w = World::from_spec(&spec, 1);
        run(&mut w, 10, Controls::default());
        assert!(w.grapple_target().is_some(), "정면 벽이 사거리 안");
        w.step(
            DT,
            &Controls {
                grapple: true,
                ..Controls::default()
            },
        );
        assert!(w.player.grapple.is_some());
        run(&mut w, 90, Controls::default());
        assert!(w.player.pos.x > 9.0, "벽 쪽으로 끌려갔다: {}", w.player.pos);
        assert!(w.player.grapple.is_none(), "가까워지면 놓는다");
        // 허공에는 걸리지 않는다
        let mut open = World::from_spec(&empty_spec(), 1);
        open.player.pitch = 0.6;
        open.step(
            DT,
            &Controls {
                grapple: true,
                ..Controls::default()
            },
        );
        assert!(open.player.grapple.is_none());
    }

    #[test]
    fn enemies_pause_to_reload_and_the_hook_flies_before_pulling() {
        let mut spec = empty_spec();
        let mut e = one_enemy([8.0, 0.0, 0.0]);
        e.fire_rate = 20.0;
        e.attack_range = 15.0;
        e.health = 1000;
        spec.enemies.push(e);
        spec.player.health = 100_000;
        let mut w = World::from_spec(&spec, 3);
        let mut first_reload = None;
        for _ in 0..600 {
            w.step(DT, &Controls::default());
            if w.enemies[0].reload_until > w.time && first_reload.is_none() {
                first_reload = Some(w.time);
            }
        }
        let started = first_reload.expect("탄창을 다 쓰면 갈아 끼운다");
        assert!(w.enemies[0].alerted_at.is_finite() && w.enemies[0].alerted_at <= started);
        assert!(
            w.tracers.iter().all(|t| t.shooter == Some(0)),
            "적 궤적은 쏜 적을 안다"
        );

        // 갈고리는 날아가는 동안 당기지 않는다
        let mut spec = empty_spec();
        spec.blocks.push(block([30.0, 0.0, 4.0], [1.0, 8.0, 8.0]));
        let mut w = World::from_spec(&spec, 1);
        run(&mut w, 10, Controls::default());
        let x = w.player.pos.x;
        w.step(
            DT,
            &Controls {
                grapple: true,
                ..Controls::default()
            },
        );
        assert!(w.player.grapple_fly > 0.2, "30m 면 0.3초쯤 날아간다");
        run(&mut w, 5, Controls::default());
        assert!((w.player.pos.x - x).abs() < 0.05, "아직 끌려가지 않는다");
    }

    #[test]
    fn enemies_sidestep_in_range_but_never_off_a_ledge() {
        let mut spec = empty_spec();
        let mut e = one_enemy([8.0, 0.0, 0.0]);
        e.speed = 3.0;
        e.attack_range = 15.0;
        e.damage = 0;
        e.health = 1000;
        spec.enemies.push(e);
        let mut w = World::from_spec(&spec, 5);
        let (mut left, mut right, mut far) = (false, false, 0.0f32);
        for _ in 0..1200 {
            w.step(DT, &Controls::default());
            let e = &w.enemies[0];
            left |= e.strafe > 0.0;
            right |= e.strafe < 0.0;
            far = far.max(e.pos.y.abs());
            assert!(
                e.strafe == 0.0 || w.time >= e.reload_until,
                "탄창을 가는 동안은 멈춘다"
            );
        }
        assert!(left && right && far > 0.5, "{left} {right} {far}");

        // 좁은 기둥 위의 적은 떨어지지 않는다
        spec.blocks.push(block([8.0, 0.0, 1.5], [2.0, 2.0, 3.0]));
        spec.enemies[0].pos = [8.0, 0.0, 3.0];
        for seed in 0..8 {
            let mut w = World::from_spec(&spec, seed);
            run(&mut w, 1200, Controls::default());
            assert!(w.enemies[0].pos.z > 2.9, "{}", w.enemies[0].pos);
        }
    }

    #[test]
    fn a_higher_fall_dips_the_view_deeper() {
        let deepest = |height: f32| {
            let mut spec = empty_spec();
            spec.player.spawn = [0.0, 0.0, height];
            let mut w = World::from_spec(&spec, 1);
            let mut dip = 0.0f32;
            for _ in 0..240 {
                w.step(DT, &Controls::default());
                dip = dip.max(w.player.dip);
            }
            assert_eq!(w.player.dip, 0.0, "제자리로 돌아온다");
            dip
        };
        let (low, high) = (deepest(1.2), deepest(9.0));
        assert!(low < 0.04 && high > 0.2, "{low} {high}");
    }

    #[test]
    fn a_solid_prop_blocks_once_its_box_is_known() {
        let mut spec = empty_spec();
        spec.props.push(crate::spec::PropSpec {
            model: String::from("crate"),
            pos: [3.0, 0.0, 0.0],
            yaw_deg: 0.0,
            height: 2.0,
            solid: true,
        });
        let mut world = World::from_spec(&spec, 1);
        let walk = Controls {
            walk: Vec2::new(1.0, 0.0),
            ..Controls::default()
        };
        world.set_prop_box(
            0,
            Aabb {
                min: Vec3::new(2.5, -1.0, 0.0),
                max: Vec3::new(3.5, 1.0, 2.0),
            },
        );
        assert_eq!(world.blocks.len(), 2, "지형 하나 + 소품 하나");
        run(&mut world, 120, walk);
        assert!(
            world.player.pos.x < 2.6,
            "소품 앞에서 멈춘다: {}",
            world.player.pos
        );
        // 같은 상자를 다시 줘도 늘지 않는다
        let same = world.props[0].bounds.unwrap();
        world.set_prop_box(0, same);
        assert_eq!(world.blocks.len(), 2);
    }

    #[test]
    fn an_enemy_hitbox_follows_the_model_width_within_limits() {
        let mut spec = empty_spec();
        spec.enemies.push(one_enemy([10.0, 0.0, 0.0]));
        let mut world = World::from_spec(&spec, 1);
        let e = &mut world.enemies[0];
        let h = e.height;
        e.fit_width(0.5);
        assert!((e.half() - 0.5).abs() < 1e-6);
        e.fit_width(99.0);
        assert!((e.half() - h * 0.55).abs() < 1e-6);
        let m = e.muzzle();
        assert!(m.z > 0.5 && m.x > e.pos.x, "총구는 가슴 높이 앞");
    }

    #[test]
    fn a_wall_blocks_both_shots_and_sight() {
        let mut spec = empty_spec();
        spec.enemies.push(one_enemy([4.0, 0.0, 0.0]));
        spec.blocks.push(block([2.0, 0.0, 2.0], [0.5, 6.0, 4.0]));
        spec.weapons[0].spread_deg = 0.0;
        let mut world = World::from_spec(&spec, 7);
        let fire = Controls {
            fire: true,
            ..Controls::default()
        };
        run(&mut world, 120, fire);
        assert_eq!(world.enemies_left(), 1, "벽 뒤 적은 맞지 않는다");
        assert_eq!(
            world.player.health, world.player.max_health,
            "벽 뒤 적은 쏘지 않는다"
        );
        assert!(!world.enemies[0].alert);
    }

    #[test]
    fn an_enemy_that_sees_the_player_closes_in_and_shoots() {
        let mut spec = empty_spec();
        let mut e = one_enemy([20.0, 0.0, 0.0]);
        e.speed = 3.0;
        e.attack_range = 8.0;
        spec.enemies.push(e);
        let mut world = World::from_spec(&spec, 3);
        run(&mut world, 60 * 8, Controls::default());
        let d = world.enemies[0].pos.distance(world.player.pos);
        assert!(d < 8.0, "다가왔다: {d}");
        assert!(world.player.health < world.player.max_health, "쐈다");
    }

    #[test]
    fn same_seed_same_spec_same_outcome() {
        let spec = GameSpec::starter();
        let c = Controls {
            walk: Vec2::new(1.0, 0.3),
            fire: true,
            turn: Vec2::new(0.002, 0.0),
            ..Controls::default()
        };
        let mut a = World::from_spec(&spec, 11);
        let mut b = World::from_spec(&spec, 11);
        run(&mut a, 600, c);
        run(&mut b, 600, c);
        assert_eq!(a.player.pos, b.player.pos);
        assert_eq!(a.player.health, b.player.health);
        let hp = |w: &World| w.enemies.iter().map(|e| e.health).collect::<Vec<_>>();
        assert_eq!(hp(&a), hp(&b));
    }

    #[test]
    fn reach_and_survive_goals() {
        let mut spec = empty_spec();
        spec.goal.kind = GoalKind::Reach;
        spec.goal.center = [6.0, 0.0, 0.0];
        spec.goal.radius = 1.0;
        let mut world = World::from_spec(&spec, 1);
        let walk = Controls {
            walk: Vec2::X,
            ..Controls::default()
        };
        run(&mut world, 120, walk);
        assert_eq!(world.state, State::Won);

        spec.goal.kind = GoalKind::Survive;
        spec.goal.seconds = 2.0;
        let mut world = World::from_spec(&spec, 1);
        run(&mut world, 60, Controls::default());
        assert_eq!(world.state, State::Playing);
        run(&mut world, 80, Controls::default());
        assert_eq!(world.state, State::Won);
    }

    #[test]
    fn ground_below_finds_the_nearest_top_surface() {
        let mut spec = empty_spec();
        spec.blocks.push(block([5.0, 0.0, 0.5], [2.0, 2.0, 1.0]));
        let world = World::from_spec(&spec, 1);
        let on_box = world.ground_below(Vec3::new(5.0, 0.0, 3.0), 10.0).unwrap();
        assert!((on_box - 1.0).abs() < 1e-4, "{on_box}");
        let floor = world.ground_below(Vec3::new(-5.0, 0.0, 3.0), 10.0).unwrap();
        assert!(floor.abs() < 1e-4);
        assert!(
            world
                .ground_below(Vec3::new(200.0, 0.0, 3.0), 10.0)
                .is_none()
        );
        assert!(
            world
                .ground_below(Vec3::new(-5.0, 0.0, 30.0), 10.0)
                .is_none(),
            "너무 높으면 없다"
        );
    }

    #[test]
    fn rays_hit_boxes_from_outside_and_inside() {
        let b = Aabb::from_center(Vec3::new(5.0, 0.0, 0.0), Vec3::ONE);
        let t = b.ray(Vec3::ZERO, Vec3::X).unwrap();
        assert!((t - 4.5).abs() < 1e-5);
        assert!(b.ray(Vec3::ZERO, Vec3::Y).is_none());
        assert_eq!(b.ray(Vec3::new(5.0, 0.0, 0.0), Vec3::X), Some(0.0));
    }

    #[test]
    fn the_grid_finds_neighbours_and_keeps_huge_blocks_aside() {
        let blocks = vec![
            Aabb::from_center(Vec3::ZERO, Vec3::new(1000.0, 1000.0, 1.0)),
            Aabb::from_center(Vec3::new(10.0, 10.0, 0.0), Vec3::ONE),
            Aabb::from_center(Vec3::new(-50.0, 0.0, 0.0), Vec3::ONE),
        ];
        let grid = Grid::build(&blocks);
        assert_eq!(grid.big, [0]);
        let mut out = Vec::new();
        grid.near(
            &Aabb::from_center(Vec3::new(10.0, 10.0, 0.0), Vec3::splat(2.0)),
            &mut out,
        );
        assert_eq!(out, [0, 1]);
    }

    /// 방패는 정면만 막고, 천천히 돌아서 옆이 열린다.
    #[test]
    fn a_shield_blocks_the_front_and_turns_slowly() {
        let mut spec = empty_spec();
        let mut foe = one_enemy([10.0, 0.0, 0.0]);
        (foe.guard, foe.health, foe.speed) = (0.8, 100, 0.0);
        spec.enemies.push(foe);
        let mut w = World::from_spec(&spec, 1);
        w.enemies[0].yaw = std::f32::consts::PI; // 플레이어(원점) 쪽
        w.hurt_enemy(0, 50, Vec3::ZERO);
        assert_eq!(w.enemies[0].health, 90, "정면");
        w.hurt_enemy(0, 50, Vec3::new(20.0, 0.0, 0.0));
        assert_eq!(w.enemies[0].health, 40, "뒤");
        // 뒤로 돌아가면 1초로는 다 돌지 못한다
        w.player.pos = Vec3::new(20.0, 0.0, 0.0);
        run(&mut w, 60, Controls::default());
        assert!(!w.enemies[0].faces(w.player.pos));
        run(&mut w, 120, Controls::default());
        assert!(w.enemies[0].faces(w.player.pos));
    }

    /// 근접 적은 붙어서 때리고 궤적을 남기지 않는다. 회피하면 헛친다.
    #[test]
    fn a_melee_enemy_closes_in_and_swings() {
        let mut spec = empty_spec();
        let mut foe = one_enemy([9.0, 0.0, 0.0]);
        (foe.attack_range, foe.speed, foe.fire_rate) = (2.4, 6.0, 1.0);
        foe.accuracy = 1.0;
        spec.enemies.push(foe);
        let mut w = World::from_spec(&spec, 1);
        let full = w.player.health;
        run(&mut w, 20, Controls::default());
        assert_eq!(w.player.health, full, "멀면 못 때린다");
        run(&mut w, 100, Controls::default());
        assert!(w.player.health < full && w.tracers.is_empty());
        let gap = w.enemies[0].pos.distance(w.player.pos);
        assert!((1.0..2.4).contains(&gap), "{gap}");
        assert!(w.enemies[0].reload_until < w.time, "탄창이 없다");
    }

    /// 보스는 소총 한 발에 움찔하지 않지만 큰 피해에는 움찔한다.
    #[test]
    fn big_enemies_shrug_off_small_hits() {
        let mut spec = empty_spec();
        let mut foe = one_enemy([9.0, 0.0, 0.0]);
        foe.health = 1200;
        spec.enemies.push(foe);
        let mut w = World::from_spec(&spec, 1);
        w.hurt_enemy(0, 20, Vec3::ZERO);
        assert!(w.enemies[0].hit_at.is_infinite());
        w.hurt_enemy(0, 100, Vec3::ZERO);
        assert!(w.enemies[0].hit_at.is_finite());
    }
}
