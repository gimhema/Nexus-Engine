//! 도구 — X 로 쓰고, 길게 누르면 다음 것으로 바꾼다. 찍기는 `traits.rs`, 설계는 `TRAIT_DESIGN.md` 5장.
//!
//! | | |
//! |---|---|
//! | 쓰기 | 짧게 눌렀다 **뗄 때**. 누르는 순간에는 바꾸려는 것인지 알 수 없다 |
//! | 잡동사니 | 처치할 때마다 얻는다. 특수전에 첫 포인트를 쓰면 시작한다. 포탑과 트랩이 쓴다 |
//! | 수류탄 | 내가 던진 것 — 내 폭발의 특전이 일하고 나도 다친다. 대기 시간이 있다 |
//! | 설치물 | [`Post`] 로 서서 적이 노리고 부순다. 포탑과 트랩은 각각 [`MOST`] 개, 넘치면 오래된 것이 사라진다 |
//!
//! **설치물이 한 것은 내 것이 아니다** (`Source::Turret`) — 처치로 치지 않고 다른 특전이나 옵션을 일으키지 않는다.
//! 설치물이 건 상태를 내가 터뜨리면 그것은 내 반응이다. 설치물을 거두고 잇는 특전은 `sim/gadgets.rs`.
//!
//! ## 도구 더하기
//!
//! 1. [`TOOLS`] 에 하나 — 이름, 표에 적을 값, 종류들, 쓸 때 하는 일.
//! 2. `traits.json` 의 그 특전에 `kind: "tool"`, `effect`, `values`.
//!
//! 종류(개조)만 더하려면 [`Mode`] 하나와, 수류탄이면 [`Fuse`], 설치물이면 [`Device`] 에 하나.

use super::element::{Hit, Source, Status};
use super::posts::{DEPLOY_TIME, Post, PostKind};
use super::shots::{ImpactKind, Projectile, aim_at};
use super::{Aabb, Controls, Enemy, SoundEvent, TRACER_LIFE, Tracer, World, next_f32};
use crate::options::Gear;
use crate::spec::{Element, ShotSpec};
use nexus_core::Vec3;

/// 이만큼 누르고 있으면 다음 도구로 (초).
const HOLD: f32 = 0.4;
/// 포탑과 트랩의 상한 (저마다).
pub const MOST: usize = 2;
/// 던지는 속도 (m/s)와 위로 들리는 정도.
const THROW: f32 = 19.0;
const LOFT: f32 = 0.14;
/// 붙은 수류탄이 터지기까지, 벙커버스터가 파고드는 간격 (초).
const STICKY_FUSE: f32 = 1.2;
const DRILL_FUSE: f32 = 1.5;
const DRILL_STEP: f32 = 0.5;
/// 속성 수류탄이 쌓는 상태 — 게이지의 비율.
const DOUSE: f32 = 1.0;
/// 간이포탑의 총열 높이 (m).
pub const MINI_EYE: f32 = 0.7;
/// 트랩이 깨어나기까지, 밟힌 것으로 치는 거리 (m).
const ARM_TIME: f32 = 1.0;
const TRIP: f32 = 1.8;
/// 「속박」 — 묶는 시간과, 풀린 보스가 다시 묶이지 않는 시간 (초).
const BIND_TIME: f32 = 4.0;
const BIND_REST: f32 = 12.0;
/// 「역장」 — 이어지는 시간과 피해를 주는 간격 (초), 내구도.
const FIELD_TIME: f32 = 12.0;
const FIELD_STEP: f32 = 0.5;
const FIELD_HEALTH: f32 = 150.0;

/// 표의 값 — [`Tool::values`] 차례로.
pub type Values = [f32; 4];
type Use = fn(&mut World, &Loaded) -> Result<(), &'static str>;

/// 도구의 종류. 첫째가 기본이고 나머지는 「개조 도면」 이 연다.
#[derive(Debug)]
pub struct Mode {
    pub id: &'static str,
    pub label: &'static str,
    pub text: &'static str,
}

const fn mode(id: &'static str, label: &'static str, text: &'static str) -> Mode {
    Mode { id, label, text }
}

#[derive(Debug)]
pub struct Tool {
    /// 표의 `effect`.
    pub id: &'static str,
    pub values: &'static [&'static str],
    pub modes: &'static [Mode],
    /// 쓰는 잡동사니가 `values` 의 몇째인가.
    cost: Option<usize>,
    /// 다시 쓰기까지의 시간이 `values` 의 몇째인가.
    wait: Option<usize>,
    /// 쓴다. 쓸 수 없으면 까닭을 돌려주고 아무것도 들지 않는다.
    run: Use,
}

pub static TOOLS: &[Tool] = &[
    Tool {
        id: "grenade",
        values: &["wait", "damage", "radius"],
        modes: &[
            mode("frag", "기본", "닿으면 터져 둘레에 피해를 준다"),
            mode("cluster", "증식", "터지며 여러 개로 갈라진다"),
            mode("bouncy", "통 통 통", "사방으로 튀며 튕길 때마다 터진다"),
            mode("sticky", "점착폭탄", "적에게 붙어 잠시 뒤 터진다"),
            mode("buster", "벙커버스터", "붙어서 파고든 뒤 넓게 터진다"),
        ],
        cost: None,
        wait: Some(0),
        run: |w, l| {
            let fuse = [
                Fuse::Frag,
                Fuse::Cluster,
                Fuse::Bouncy,
                Fuse::Sticky,
                Fuse::Buster,
            ][l.mode];
            w.throw(fuse, l.values[1], l.values[2]);
            Ok(())
        },
    },
    Tool {
        id: "mini_turret",
        values: &["cost", "damage", "health", "seconds"],
        modes: &[
            mode("minigun", "미니건", "가까운 적을 빠르게 쏜다"),
            mode(
                "sprayer",
                "속성 방사기",
                "가까운 적들에게 도구 속성을 뿜는다",
            ),
            mode("mortar", "유탄 발사기", "모인 적에게 유탄을 쏜다"),
            mode("sniper", "저격총", "멀리 있는 적을 한 발씩 쏜다"),
        ],
        cost: Some(0),
        wait: None,
        run: |w, l| {
            let device = [
                Device::Minigun,
                Device::Sprayer,
                Device::Mortar,
                Device::Sniper,
            ][l.mode];
            w.build(device, l)
        },
    },
    Tool {
        id: "trap",
        values: &["cost", "damage", "radius"],
        modes: &[
            mode("mine", "지뢰", "적이 밟으면 터진다"),
            mode("bind", "속박", "둘레의 적을 묶었다가 터진다. 보스도 묶는다"),
            mode("field", "역장", "다가온 적을 느리게 하며 피해를 준다"),
        ],
        cost: Some(0),
        wait: None,
        run: |w, l| w.build(Device::TRAPS[l.mode], l),
    },
];

/// 찍은 도구.
#[derive(Clone, Debug)]
pub struct Loaded {
    pub tool: &'static Tool,
    pub name: String,
    pub values: Values,
    /// 고른 종류 — [`Tool::modes`] 의 몇째.
    pub mode: usize,
}

impl Loaded {
    fn cost(&self) -> u32 {
        self.tool.cost.map_or(0, |i| self.values[i] as u32)
    }

    fn wait(&self) -> f32 {
        self.tool.wait.map_or(0.0, |i| self.values[i])
    }
}

/// 수류탄의 속성으로 고를 수 있는 것 — 물리는 속성이 없는 기본이다.
#[must_use]
pub fn element_label(element: Option<Element>) -> &'static str {
    element.map_or("없음", Element::label)
}

/// 다음 속성 — 없음에서 한 바퀴 돌면 다시 없음.
#[must_use]
pub fn next_element(element: Option<Element>) -> Option<Element> {
    match element {
        None => Some(Element::Fire),
        Some(Element::Fire) => Some(Element::Cold),
        Some(Element::Cold) => Some(Element::Shock),
        Some(Element::Shock) => Some(Element::Virus),
        Some(Element::Virus | Element::Physical) => None,
    }
}

/// 수류탄이 터지는 방식.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fuse {
    Frag,
    Cluster,
    /// 갈라져 나온 것 — 더 갈라지지 않는다.
    Shard,
    Bouncy,
    Sticky,
    Buster,
    /// 포탑이 쏜 유탄 — 내 것이 아니다.
    Shell,
}

impl Fuse {
    /// 던진 수류탄의 모델 — 전용 파일이 오면 쓴다. 포탑의 유탄은 제 모델 그대로.
    fn model(self) -> Option<&'static str> {
        Some(match self {
            Self::Frag | Self::Shard => "gadget_grenade",
            Self::Cluster => "gadget_grenade_split",
            Self::Bouncy => "gadget_grenade_bounce",
            Self::Sticky => "gadget_grenade_sticky",
            Self::Buster => "gadget_grenade_buster",
            Self::Shell => return None,
        })
    }
}

impl Projectile {
    /// 손으로 던진 수류탄이면 그 모델의 이름.
    #[must_use]
    pub fn grenade(&self) -> Option<&'static str> {
        self.bomb.and_then(|b| b.fuse.model())
    }
}

/// 던진 것에 실린 성질.
#[derive(Clone, Copy, Debug)]
pub(super) struct Bomb {
    pub fuse: Fuse,
    pub element: Option<Element>,
}

/// 붙어 있는 수류탄.
#[derive(Clone, Debug)]
pub struct Stuck {
    p: Projectile,
    normal: Vec3,
    /// 붙은 적과 그 발에서의 자리.
    to: Option<(usize, Vec3)>,
    until: f32,
    drill: f32,
}

impl Stuck {
    #[must_use]
    pub fn pos(&self) -> Vec3 {
        self.p.pos
    }

    #[must_use]
    pub fn color(&self) -> [f32; 3] {
        self.p.shot.color
    }

    /// 붙은 면의 바깥쪽과 모델의 이름.
    #[must_use]
    pub fn normal(&self) -> Vec3 {
        self.normal
    }

    #[must_use]
    pub fn grenade(&self) -> Option<&'static str> {
        self.p.grenade()
    }

    #[must_use]
    pub fn left(&self, now: f32) -> f32 {
        (self.until - now).max(0.0)
    }
}

/// 땅에 세우는 것.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Minigun,
    Sprayer,
    Mortar,
    Sniper,
    Mine,
    Bind,
    Field,
}

/// 포탑의 무장 — 사거리 (m), 초당 발수, 기본 피해의 배수, 명중률.
pub(super) struct Arms {
    pub range: f32,
    pub rate: f32,
    pub power: f32,
    pub hit: f32,
}

impl Device {
    /// 트랩 — `TOOLS` 의 종류 차례로.
    pub(super) const TRAPS: [Self; 3] = [Self::Mine, Self::Bind, Self::Field];

    #[must_use]
    pub fn trap(self) -> bool {
        matches!(self, Self::Mine | Self::Bind | Self::Field)
    }

    pub(super) fn arms(self) -> Arms {
        let (range, rate, power, hit) = match self {
            Self::Sprayer => (8.0, 5.0, 0.4, 1.0),
            Self::Mortar => (26.0, 0.6, 7.0, 1.0),
            Self::Sniper => (60.0, 0.6, 8.0, 1.0),
            _ => (18.0, 5.0, 1.0, 0.8),
        };
        Arms {
            range,
            rate,
            power,
            hit,
        }
    }
}

/// 설치물의 성질.
#[derive(Clone, Copy, Debug)]
pub struct Gadget {
    pub device: Device,
    pub damage: f32,
    pub radius: f32,
    pub element: Element,
    /// 세울 때 본 쪽.
    pub yaw: f32,
    /// 사라지는 시각.
    pub until: f32,
    /// 트랩이 밟힌 시각.
    pub sprung: Option<f32>,
    /// 「역장」 이 다시 피해를 주는 시각.
    pulse: f32,
    /// 세우는 데 든 잡동사니.
    pub(super) paid: f32,
}

/// 싸우는 동안 변하는 것 — 시각은 월드 시간.
#[derive(Clone, Debug, Default)]
pub(super) struct Kit {
    pub slots: Vec<Loaded>,
    at: usize,
    held: f32,
    ready: Vec<(&'static str, f32)>,
    pub element: Option<Element>,
    pub junk: f32,
    pub stuck: Vec<Stuck>,
    /// 설치물의 이름을 짓는 번호.
    count: u32,
}

/// 전투 화면에 보일 것.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolView {
    /// 도구와 고른 종류 — 그림의 이름.
    pub id: &'static str,
    pub mode_id: &'static str,
    pub name: String,
    /// 기본이 아닌 종류의 이름.
    pub mode: Option<&'static str>,
    pub wait: f32,
    pub wait_ratio: f32,
    pub cost: u32,
    pub junk: u32,
    pub junk_most: u32,
    /// 세운 수 — 설치하는 도구만.
    pub placed: Option<usize>,
    pub next: Option<String>,
}

impl World {
    /// 찍은 도구를 바꾼다. 대기 시간과 고른 것은 이어진다.
    pub fn set_tools(&mut self, slots: Vec<Loaded>, element: Option<Element>) {
        let k = &mut self.kit;
        let was = k.slots.get(k.at).map(|l| l.tool.id);
        k.at = was
            .and_then(|id| slots.iter().position(|l| l.tool.id == id))
            .unwrap_or(0);
        k.slots = slots;
        k.element = element;
        k.junk = k.junk.min(self.perks.junk.1);
    }

    /// 가진 잡동사니.
    #[must_use]
    pub fn junk(&self) -> u32 {
        self.kit.junk as u32
    }

    /// 맵을 옮겨도 지니고 간다. 상한까지만.
    pub fn set_junk(&mut self, junk: u32) {
        self.kit.junk = (junk as f32).min(self.perks.junk.1);
    }

    #[must_use]
    pub fn has_tools(&self) -> bool {
        !self.kit.slots.is_empty()
    }

    #[must_use]
    pub fn stuck(&self) -> &[Stuck] {
        &self.kit.stuck
    }

    /// 고른 도구.
    #[must_use]
    pub fn tool(&self) -> Option<ToolView> {
        let k = &self.kit;
        let l = k.slots.get(k.at)?;
        let wait = self.tool_wait(l.tool.id);
        let placed = match l.tool.id {
            "mini_turret" => Some(self.placed(false)),
            "trap" => Some(self.placed(true)),
            _ => None,
        };
        let next = &k.slots[(k.at + 1) % k.slots.len()];
        Some(ToolView {
            id: l.tool.id,
            mode_id: l.tool.modes[l.mode].id,
            name: l.name.clone(),
            mode: (l.mode > 0).then(|| l.tool.modes[l.mode].label),
            wait,
            wait_ratio: (wait / l.wait().max(0.01)).min(1.0),
            cost: l.cost(),
            junk: self.junk(),
            junk_most: self.perks.junk.1 as u32,
            placed: placed.map(|p| p.count()),
            next: (k.slots.len() > 1).then(|| next.name.clone()),
        })
    }

    fn tool_wait(&self, id: &str) -> f32 {
        let ready = self.kit.ready.iter().find(|r| r.0 == id);
        ready.map_or(0.0, |r| (r.1 - self.time).max(0.0))
    }

    /// 서 있는 포탑이나 트랩의 `posts` 자리 — 오래된 것부터.
    pub(super) fn placed(&self, trap: bool) -> impl Iterator<Item = usize> + '_ {
        let same = move |p: &Post| !p.broken && p.gadget.is_some_and(|g| g.device.trap() == trap);
        (0..self.posts.len()).filter(move |k| same(&self.posts[*k]))
    }

    /// 처치 — 잡동사니를 얻는다. 튼튼한 적은 한 번 더 불린다.
    pub(super) fn scavenge(&mut self) {
        self.gain_junk(self.perks.junk.0);
    }

    pub(super) fn gain_junk(&mut self, n: f32) {
        let before = self.junk();
        self.kit.junk = (self.kit.junk + n).min(self.perks.junk.1);
        if self.junk() > before {
            self.sound(SoundEvent::Nest("junk_gain"));
        }
    }

    /// 지닐 수 있는 잡동사니.
    #[must_use]
    pub fn junk_most(&self) -> u32 {
        self.perks.junk.1 as u32
    }

    /// 한 tick — 고르고, 쓰고, 붙은 것과 설치물을 돌린다.
    pub(super) fn step_tools(&mut self, dt: f32, c: &Controls) {
        // 부서졌거나 다한 설치물을 치운다. 다른 곳에서는 번호가 밀리지 않게 표시만 한다
        let now = self.time;
        let gone = |p: &Post| p.gadget.is_some_and(|g| p.broken || now >= g.until);
        if self.posts.iter().any(gone) {
            self.posts.retain(|p| !gone(p));
            self.paths.clear();
        }
        self.step_stuck();
        self.step_fence();
        if self.place.peaceful || self.last_stand().is_some() {
            self.kit.held = 0.0;
            return;
        }
        let k = &mut self.kit;
        let before = k.held;
        if c.tool {
            k.held += dt;
            if before < HOLD && k.held >= HOLD && k.slots.len() > 1 {
                k.at = (k.at + 1) % k.slots.len();
                self.sound(SoundEvent::Nest("turret_spot"));
            }
            return;
        }
        k.held = 0.0;
        // 조준한 트랩이 있으면 새로 쓰지 않고 그것을 터뜨린다
        if before > 0.0 && before < HOLD && !self.remote() {
            self.use_tool();
        }
    }

    /// `slot` 째 도구를 골라 쓴다 — 확인용.
    pub fn use_tool_slot(&mut self, slot: usize) -> bool {
        self.kit.at = slot.min(self.kit.slots.len().saturating_sub(1));
        self.use_tool()
    }

    fn use_tool(&mut self) -> bool {
        let Some(l) = self.kit.slots.get(self.kit.at).cloned() else {
            return false;
        };
        let id = l.tool.id;
        if self.tool_wait(id) > 0.0 {
            self.sound(SoundEvent::DryFire);
            return false;
        }
        let done = match self.hands_full() {
            Some(why) => Err(why),
            None if self.junk() < l.cost() => Err("잡동사니가 모자란다"),
            None => (l.tool.run)(self, &l),
        };
        if let Err(why) = done {
            self.say(format!("{} — {why}", l.name));
            self.sound(SoundEvent::DryFire);
            return false;
        }
        self.kit.junk -= l.cost() as f32;
        if l.wait() > 0.0 {
            self.kit.ready.retain(|r| r.0 != id);
            self.kit.ready.push((id, self.time + l.wait()));
        }
        // 던지는 것은 바로 나가고, 세우는 것은 몸을 굽힌다
        if l.cost() > 0 {
            self.reach_out("place", 0.4 * self.handy());
        } else {
            self.reach_out("throw", 0.4);
        }
        true
    }

    // ── 수류탄 ──

    fn throw(&mut self, fuse: Fuse, damage: f32, radius: f32) {
        let p = &self.player;
        let from = p.eye();
        let dir = (p.forward() + Vec3::Z * LOFT).normalize_or(Vec3::X);
        let side = Vec3::new(p.yaw.sin(), -p.yaw.cos(), 0.0);
        let hand = from + p.forward() * 0.4 - side * 0.25 - Vec3::Z * 0.2;
        let bounces = match fuse {
            Fuse::Bouncy => 4,
            Fuse::Frag | Fuse::Cluster => 1,
            _ => 0,
        };
        let bomb = Bomb {
            fuse,
            element: self.kit.element,
        };
        self.toss((from, hand), dir * THROW, (damage, radius), bounces, bomb);
        self.sound(SoundEvent::Nest("gadget_throw"));
    }

    fn toss(
        &mut self,
        path: (Vec3, Vec3),
        vel: Vec3,
        (damage, radius): (f32, f32),
        bounces: u32,
        bomb: Bomb,
    ) {
        let shot = ShotSpec {
            speed: vel.length(),
            gravity: 1.0,
            blast_radius: radius,
            bounces,
            size: 0.1,
            color: bomb.element.map_or([1.0, 0.62, 0.2], Element::color),
            model: String::from("projectile_grenade"),
        };
        let dir = vel.normalize_or(Vec3::Z);
        let power = (damage.round() as u32, 200.0);
        self.launch(path, dir, &shot, power, None, None);
        if let Some(p) = self.projectiles.last_mut() {
            p.bomb = Some(bomb);
        }
    }

    /// 던진 것이 닿았다. 여기서 끝냈으면 `true`, 보통 탄처럼 터질 것이면 `false`.
    pub(super) fn bomb_landed(
        &mut self,
        p: &Projectile,
        at: Vec3,
        normal: Vec3,
        direct: Option<usize>,
    ) -> bool {
        let Some(bomb) = p.bomb else { return false };
        let fuse = match bomb.fuse {
            Fuse::Sticky => STICKY_FUSE,
            Fuse::Buster => DRILL_FUSE,
            Fuse::Shell => {
                let (damage, radius) = (p.damage as f32, p.shot.blast_radius);
                let at = at + normal * 0.05;
                self.sound_at(SoundEvent::ExplosionHeavy, at);
                self.detonate(at, normal, damage, radius, Source::Turret);
                return true;
            }
            _ => return false,
        };
        let mut p = p.clone();
        p.pos = at + normal * 0.05;
        p.prev_pos = p.pos;
        let now = self.time;
        self.kit.stuck.push(Stuck {
            to: direct.map(|i| (i, p.pos - self.enemies[i].pos)),
            p,
            normal,
            until: now + fuse,
            drill: now + DRILL_STEP,
        });
        self.sound_at(
            if bomb.fuse == Fuse::Sticky {
                SoundEvent::Nest("sticky_stick")
            } else {
                SoundEvent::GrenadeBounce
            },
            at,
        );
        true
    }

    /// 튕겼다 — 「통 통 통」 은 튕길 때마다 터지고 엉뚱한 쪽으로 튄다.
    pub(super) fn bomb_bounced(&mut self, p: &mut Projectile, normal: Vec3) {
        if p.bomb.is_none_or(|b| b.fuse != Fuse::Bouncy) {
            return;
        }
        let mut small = p.clone();
        small.damage = (p.damage as f32 * 0.45).round() as i32;
        small.shot.blast_radius *= 0.75;
        self.explode(&small, p.pos + normal * 0.05, normal, None);
        let mut any = || next_f32(&mut self.rng) - 0.5;
        let side = Vec3::new(any(), any(), 0.0) * 9.0;
        p.vel = side + normal * 6.5;
    }

    /// 내 수류탄이 터졌다 (피해는 이미 주었다) — 갈라진다.
    pub(super) fn bomb_burst(&mut self, p: &Projectile, at: Vec3, normal: Vec3) {
        let Some(bomb) = p.bomb.filter(|b| b.fuse == Fuse::Cluster) else {
            return;
        };
        let from = at + normal * 0.15;
        let turn = next_f32(&mut self.rng) * std::f32::consts::TAU;
        for n in 0..5 {
            let a = turn + n as f32 * std::f32::consts::TAU / 5.0;
            let vel = Vec3::new(a.cos(), a.sin(), 0.0) * 4.5 + normal * 1.5 + Vec3::Z * 5.0;
            let part = Bomb {
                fuse: Fuse::Shard,
                ..bomb
            };
            let power = (p.damage as f32 * 0.4, p.shot.blast_radius * 0.65);
            self.toss((from, from), vel, power, 0, part);
        }
    }

    /// 내 수류탄이 `i` 번 적에게 닿았다 — 속성이 있으면 반응을 일으키거나 상태를 쌓는다.
    pub(super) fn douse(&mut self, i: usize, bomb: Option<Bomb>) {
        let Some(element) = bomb.and_then(|b| b.element) else {
            return;
        };
        if !self.enemies[i].alive() {
            return;
        }
        if let Some(r) = self.enemies[i].afflict.spend(element) {
            self.reacted();
            self.react(r, i, (1.0, 1.0), Some(0), true);
            self.warmed();
        } else {
            self.soak_with(i, element, false, |full| full * DOUSE);
        }
    }

    fn step_stuck(&mut self) {
        let now = self.time;
        for mut s in std::mem::take(&mut self.kit.stuck) {
            // 붙은 적이 쓰러지면 그 자리에 남는다
            s.to = s.to.filter(|(i, _)| self.enemies[*i].alive());
            if let Some((i, off)) = s.to {
                s.p.pos = self.enemies[i].pos + off;
                s.p.prev_pos = s.p.pos;
            }
            let buster = s.p.bomb.is_some_and(|b| b.fuse == Fuse::Buster);
            if now >= s.until {
                if buster {
                    s.p.shot.blast_radius *= 1.6;
                } else {
                    s.p.damage = (s.p.damage as f32 * 1.4).round() as i32;
                }
                self.explode(&s.p, s.p.pos, s.normal, s.to.map(|t| t.0));
                continue;
            }
            if buster && now >= s.drill {
                s.drill = now + DRILL_STEP;
                if let Some((i, _)) = s.to {
                    let hit = Hit {
                        damage: s.p.damage as f32 * 0.2,
                        // 파고들어 방패에 막히지 않는다
                        from: self.enemies[i].pos - self.enemies[i].facing(),
                        head: false,
                        source: Source::Reaction,
                    };
                    self.strike(i, hit);
                }
                self.add_impact(s.p.pos, s.normal, ImpactKind::Enemy);
            }
            self.kit.stuck.push(s);
        }
    }

    // ── 설치물 ──

    fn build(&mut self, device: Device, l: &Loaded) -> Result<(), &'static str> {
        if !self.player.on_ground {
            return Err("땅에 서서 놓아야 한다");
        }
        self.raise(device, l, self.spot_ahead());
        Ok(())
    }

    /// `pos` 에 설치물을 세운다. 잡동사니는 부른 쪽이 낸다.
    pub(super) fn raise(&mut self, device: Device, l: &Loaded, pos: Vec3) {
        let trap = device.trap();
        // 넘치면 가장 오래된 것이 사라진다
        let old: Vec<usize> = self.placed(trap).collect();
        for k in old.iter().take((old.len() + 1).saturating_sub(MOST)) {
            self.posts[*k].broken = true;
        }
        let now = self.time;
        let (health, until, radius) = if trap {
            (FIELD_HEALTH, f32::INFINITY, l.values[2])
        } else {
            (l.values[2], now + l.values[3], 0.0)
        };
        self.kit.count += 1;
        let id = format!("tool:{}", self.kit.count);
        let yaw = self.player.yaw;
        let name = l.tool.modes[l.mode].label;
        let own = l.name.trim_end_matches(" 설치");
        let name = if l.mode == 0 { own } else { name };
        let mut post = Post::new(&id, name, PostKind::Gadget, pos, yaw, health);
        // 빨리 짓는 만큼 먼저 놓은 것으로 친다
        let set_up = if trap { ARM_TIME } else { DEPLOY_TIME };
        post.deployed_at = now - set_up * (1.0 - self.handy());
        post.gadget = Some(Gadget {
            device,
            damage: l.values[1],
            radius,
            element: self.kit.element.unwrap_or(Element::Fire),
            yaw,
            until,
            sprung: None,
            pulse: 0.0,
            paid: l.cost() as f32,
        });
        self.posts.push(post);
        self.paths.clear();
        self.sound_at(SoundEvent::Nest("gadget_place"), pos);
    }

    /// 트랩의 한 tick.
    pub(super) fn step_trap(&mut self, k: usize) {
        let now = self.time;
        let at = self.posts[k].pos;
        let Some(mut g) = self.posts[k].gadget else {
            return;
        };
        if !self.trap_awake(k) {
            return;
        }
        let mid = at + Vec3::Z * 0.4;
        let Some(sprung) = g.sprung else {
            let reach = if g.device == Device::Field {
                g.radius
            } else {
                TRIP
            };
            // 큰 적은 몸이 닿으면 밟은 것이다
            let near = self.trap_foes(k, reach + 2.0).into_iter().any(|i| {
                let e = &self.enemies[i];
                e.pos.distance(at) <= reach.max(e.half() + 0.8)
            });
            if near {
                self.spring(k);
            }
            return;
        };
        match g.device {
            Device::Field => {
                if now < g.pulse {
                    return;
                }
                g.pulse = now + FIELD_STEP;
                self.posts[k].gadget = Some(g);
                let id = self.posts[k].id.clone();
                for i in self.trap_foes(k, g.radius) {
                    self.enemies[i].slow(now + FIELD_STEP * 1.5);
                    // 표의 피해는 지뢰의 것 — 역장은 끝까지 머물면 그 두 배를 준다
                    let hit = Hit {
                        damage: g.damage * FIELD_STEP / FIELD_TIME * 2.0,
                        from: mid,
                        head: false,
                        source: Source::Turret,
                    };
                    self.strike(i, hit);
                    self.enemies[i].mark.get_or_insert(id.clone());
                }
            }
            Device::Bind if now < sprung + BIND_TIME => {}
            _ => self.blow(k),
        }
    }

    /// 트랩이 깨어났는가.
    pub(super) fn trap_awake(&self, k: usize) -> bool {
        self.time >= self.posts[k].deployed_at + ARM_TIME
    }

    /// 트랩에서 `radius` 안의 보이는 적.
    fn trap_foes(&self, k: usize, radius: f32) -> Vec<usize> {
        let at = self.posts[k].pos;
        let mid = at + Vec3::Z * 0.4;
        let mut near = self.near_enemies(at, radius, &[], u32::MAX);
        near.retain(|i| {
            let e = &self.enemies[*i];
            !e.turned(self.time) && self.clear_line(mid, e.bounds().center())
        });
        near
    }

    /// 트랩이 밟혔다.
    pub(super) fn spring(&mut self, k: usize) {
        let (now, at) = (self.time, self.posts[k].pos);
        let Some(g) = &mut self.posts[k].gadget else {
            return;
        };
        g.sprung = Some(now);
        if g.device == Device::Field {
            g.until = now + FIELD_TIME;
        }
        let g = *g;
        self.sound_at(SoundEvent::Nest("trap_trip"), at);
        if g.device == Device::Bind {
            self.sound_at(SoundEvent::Nest("trap_bind"), at);
            self.add_impact(at + Vec3::Z * 0.2, Vec3::Z, ImpactKind::Bind(g.radius));
            for i in self.trap_foes(k, g.radius) {
                self.enemies[i].bind(now);
            }
        }
    }

    /// 트랩이 터진다.
    pub(super) fn blow(&mut self, k: usize) {
        let Some(g) = self.posts[k].gadget else {
            return;
        };
        let share = if g.device == Device::Bind { 0.6 } else { 1.0 };
        let mid = self.posts[k].pos + Vec3::Z * 0.4;
        self.posts[k].broken = true;
        self.sound_at(SoundEvent::ExplosionHeavy, mid);
        self.detonate(mid, Vec3::Z, g.damage * share, g.radius, Source::Turret);
    }

    /// 간이포탑이 `i` 번 적에게 쏜다. 겨누기는 `posts.rs` 가 했다.
    pub(super) fn gadget_shot(&mut self, k: usize, i: usize) {
        let Some(g) = self.posts[k].gadget else {
            return;
        };
        let (from, arms) = (self.posts[k].muzzle(), g.device.arms());
        let to = self.enemies[i].bounds().center();
        let dir = (to - from).normalize_or(Vec3::X);
        let id = self.posts[k].id.clone();
        self.sound_at(SoundEvent::Nest("turret_fire"), from);
        let hit = |damage: f32| Hit {
            damage,
            from,
            head: false,
            source: Source::Turret,
        };
        match g.device {
            Device::Sprayer => {
                for n in self.near_enemies(from, arms.range + 1.0, &[], u32::MAX) {
                    let to = self.enemies[n].bounds().center();
                    let ahead = (to - from).normalize_or(dir).dot(dir) > 0.8;
                    if !ahead || self.enemies[n].turned(self.time) || !self.clear_line(from, to) {
                        continue;
                    }
                    self.strike(n, hit(g.damage * arms.power));
                    self.soak_with(n, g.element, true, |full| full * 0.1);
                    self.enemies[n].mark.get_or_insert(id.clone());
                }
            }
            Device::Mortar => {
                let shot = ShotSpec {
                    speed: 24.0,
                    gravity: 1.0,
                    ..ShotSpec::hitscan()
                };
                let vel = aim_at(from, self.enemies[i].pos + Vec3::Z * 0.5, &shot) * shot.speed;
                let bomb = Bomb {
                    fuse: Fuse::Shell,
                    element: None,
                };
                self.toss((from, from), vel, (g.damage * arms.power, 3.0), 0, bomb);
                self.enemies[i].mark.get_or_insert(id);
            }
            _ => {
                let lands = next_f32(&mut self.rng) < arms.hit;
                let mut wide = || (next_f32(&mut self.rng) - 0.5) * 1.6;
                let miss = Vec3::new(wide(), wide(), wide());
                let end = if lands { to } else { to + miss };
                self.tracers.push(Tracer {
                    from: from + dir * 0.6,
                    to: end,
                    life: TRACER_LIFE,
                    mine: false,
                    color: [0.45, 0.95, 1.0],
                    shooter: None,
                });
                if lands {
                    let kind = self.strike(i, hit(g.damage * arms.power));
                    self.add_impact(end, -dir, kind);
                    self.enemies[i].mark.get_or_insert(id);
                }
            }
        }
    }

    /// `i` 번 적에게 상태를 쌓는다. 걸려 있는 것을 밀어내지 않는다. `helped` 는 내가 아닌 것이 쌓는가.
    pub(super) fn soak_with(
        &mut self,
        i: usize,
        element: Element,
        helped: bool,
        amount: impl FnOnce(f32) -> f32,
    ) {
        let (now, life) = (self.time, self.status_life());
        let e = &mut self.enemies[i];
        if !e.alive() {
            return;
        }
        let mut status = Status::new(element, &Gear::default());
        status.left *= life;
        status.helped = helped;
        let full = e.gauge_full();
        if e.afflict.seed(status, amount(full), full, now) {
            let at = e.bounds().center();
            self.sound_at(SoundEvent::StatusApplied(element), at);
        }
    }
}

impl Post {
    /// 내가 세운 설치물인가 — 함선 모듈이 아니다.
    #[must_use]
    pub fn mine(&self) -> bool {
        self.gadget.is_some()
    }

    /// 설치물의 판정 상자.
    pub(super) fn gadget_box(&self) -> Option<Aabb> {
        let g = self.gadget?;
        Some(if g.device.trap() {
            Aabb::body(self.pos, 0.4, 0.35)
        } else {
            Aabb::body(self.pos, 0.35, 0.95)
        })
    }
}

impl Enemy {
    /// 「속박」 — 움직이지 못한다. 공격은 한다. 풀린 보스는 한동안 다시 묶이지 않는다.
    fn bind(&mut self, now: f32) {
        if self.boss() && now < self.afflict.bind_ready {
            return;
        }
        self.afflict.bound_until = now + BIND_TIME;
        self.afflict.bind_ready = now + BIND_TIME + BIND_REST;
    }

    #[must_use]
    pub fn bound(&self, now: f32) -> bool {
        now < self.afflict.bound_until
    }

    fn facing(&self) -> Vec3 {
        Vec3::new(self.yaw.cos(), self.yaw.sin(), 0.0)
    }
}

#[cfg(test)]
pub(in crate::sim) mod tests {
    use super::super::firepower::tests::{hit, run, world};
    use super::super::perks::Perks;
    use super::*;

    /// 특전 `id` 를 첫 단계로 찍고 `mode` 를 고른 도구들. 잡동사니는 가득.
    fn ready(tools: &[(&str, &str)], foes: &[[f32; 3]]) -> World {
        let perks = Perks {
            junk: (2.0, 40.0),
            ..Perks::default()
        };
        let mut w = world(perks, foes);
        arm(&mut w, tools, None);
        w.set_junk(40);
        wait(&mut w, 0.5);
        w
    }

    pub fn arm(w: &mut World, tools: &[(&str, &str)], element: Option<Element>) {
        let loot = crate::loot::tests::table();
        let mut a = crate::loot::Arsenal::new(&loot);
        a.traits.insert(String::from("blueprints"), 1);
        for (id, mode) in tools {
            a.traits.insert((*id).to_owned(), 1);
            a.tool_modes.insert((*id).to_owned(), (*mode).to_owned());
        }
        let loaded = a.tools(&loot.traits);
        assert_eq!(loaded.len(), tools.len());
        for l in &loaded {
            assert!(tools.contains(&(l.tool.id, l.tool.modes[l.mode].id)));
        }
        w.set_tools(loaded, element);
    }

    fn wait(w: &mut World, seconds: f32) {
        run(w, (seconds * 60.0).round() as u32, Controls::default());
    }

    fn press(w: &mut World, ticks: u32) {
        let c = Controls {
            tool: true,
            ..Controls::default()
        };
        run(w, ticks, c);
        run(w, 1, Controls::default());
    }

    fn health(w: &World, i: usize) -> i32 {
        w.enemies[i].health
    }

    /// 플레이어를 옮긴다 — 세운 것에서 물러나게.
    fn stand(w: &mut World, at: Vec3) {
        w.player.pos = at;
        w.player.prev_pos = at;
    }

    #[test]
    fn a_tap_uses_on_release_and_a_long_press_only_switches() {
        let mut w = ready(&[("grenade", "frag"), ("trap", "mine")], &[]);
        let c = Controls {
            tool: true,
            ..Controls::default()
        };
        run(&mut w, 10, c);
        assert!(w.projectiles.is_empty(), "아직 누르고 있다");
        run(&mut w, 1, Controls::default());
        assert_eq!(w.projectiles.len(), 1);
        let first = w.tool().unwrap();
        assert!(first.wait > 0.0 && first.cost == 0);
        press(&mut w, 40);
        let second = w.tool().unwrap();
        assert_ne!(second.name, first.name);
        assert_eq!((w.posts.len(), w.junk()), (0, 40), "바꾸기만 한다");
        // 대기 중이면 던지지 않는다
        press(&mut w, 40);
        wait(&mut w, 0.5);
        w.projectiles.clear();
        press(&mut w, 5);
        assert!(w.projectiles.is_empty());
    }

    #[test]
    fn kills_give_junk_up_to_the_limit_and_building_spends_it() {
        let mut w = ready(&[("mini_turret", "minigun")], &[[20.0, 0.0, 0.0]]);
        w.set_junk(3);
        press(&mut w, 5);
        assert_eq!((w.posts.len(), w.junk()), (0, 3), "모자라면 쓰지 않는다");
        hit(&mut w, 0, 1, 9000.0);
        // 체력 400 은 큰 적이라 두 번
        assert_eq!(w.junk(), 7);
        w.set_junk(99);
        assert_eq!(w.junk(), 40);
        press(&mut w, 5);
        assert_eq!((w.posts.len(), w.junk()), (1, 30));
        // 설치물이 쓰러뜨린 것은 내 처치가 아니다
        let mut w = ready(&[("trap", "mine")], &[[2.4, 0.0, 0.0]]);
        w.enemies[0].health = 10;
        press(&mut w, 5);
        let left = w.junk();
        wait(&mut w, 1.5);
        assert!(!w.enemies[0].alive());
        assert_eq!(w.junk(), left);
    }

    #[test]
    fn every_grenade_bursts_its_own_way() {
        // 던지면 12m 앞 언저리에 떨어진다
        let row: Vec<[f32; 3]> = (0..12).map(|n| [6.0 + 2.0 * n as f32, 0.0, 0.0]).collect();
        let hurt = |mode: &str| {
            let mut w = ready(&[("grenade", mode)], &row);
            press(&mut w, 5);
            wait(&mut w, 5.0);
            assert!(w.projectiles.is_empty() && w.stuck().is_empty(), "{mode}");
            let lost: i32 = (0..row.len()).map(|i| 400 - health(&w, i)).sum();
            assert!(lost > 0, "{mode}");
            lost
        };
        let plain = hurt("frag");
        for mode in ["cluster", "sticky", "buster"] {
            assert!(hurt(mode) > plain, "{mode}");
        }
        // 튕기는 것은 빈 땅에 던져도 여러 번 터진다
        let mut w = ready(&[("grenade", "bouncy")], &[]);
        w.take_sounds();
        press(&mut w, 5);
        let mut blasts = 0;
        for _ in 0..360 {
            run(&mut w, 1, Controls::default());
            let heard = w.take_sounds();
            blasts += (heard.iter())
                .filter(|s| s.0 == SoundEvent::ExplosionHeavy)
                .count();
        }
        assert_eq!(blasts, 5);
    }

    #[test]
    fn a_sticky_grenade_rides_the_enemy_until_it_blows() {
        let mut w = ready(&[("grenade", "sticky")], &[[5.0, 0.0, 0.0]]);
        press(&mut w, 5);
        for _ in 0..60 {
            run(&mut w, 1, Controls::default());
            if !w.stuck().is_empty() {
                break;
            }
        }
        assert_eq!((w.stuck().len(), health(&w, 0)), (1, 400));
        let from = w.stuck()[0].pos();
        w.enemies[0].pos.y += 3.0;
        run(&mut w, 1, Controls::default());
        assert!((w.stuck()[0].pos().y - from.y - 3.0).abs() < 0.1);
        wait(&mut w, STICKY_FUSE);
        assert!(health(&w, 0) < 400 && w.stuck().is_empty());
    }

    #[test]
    fn an_element_soaks_and_then_reacts_as_mine() {
        let mut w = ready(&[("grenade", "frag")], &[[6.0, 0.0, 0.0]]);
        arm(&mut w, &[("grenade", "frag")], Some(Element::Virus));
        press(&mut w, 5);
        wait(&mut w, 1.5);
        assert!(w.enemies[0].afflict.has(Element::Virus));
        assert!(!w.enemies[0].afflict.statuses[0].helped);
        arm(&mut w, &[("grenade", "frag")], Some(Element::Shock));
        wait(&mut w, 12.0);
        let status = Status::new(Element::Virus, &Gear::default());
        w.enemies[0].afflict.infect(status);
        press(&mut w, 5);
        wait(&mut w, 1.5);
        assert!(!w.enemies[0].afflict.has(Element::Virus), "반응에 쓰였다");
    }

    #[test]
    fn turrets_shoot_for_a_while_and_only_two_stand() {
        for (mode, at) in [("minigun", 12.0), ("mortar", 20.0), ("sniper", 19.0)] {
            let mut w = ready(&[("mini_turret", mode)], &[[at, 0.0, 0.0]]);
            press(&mut w, 5);
            wait(&mut w, 8.0);
            assert!(health(&w, 0) < 400, "{mode}");
            // 레벨과 상관없이 내 것이 아니다
            assert_eq!(w.enemies[0].mark.as_deref(), Some("tool:1"), "{mode}");
            wait(&mut w, 24.0);
            assert!(w.posts.is_empty(), "{mode} — 시간이 다했다");
        }
        let mut w = ready(&[("mini_turret", "minigun")], &[]);
        for n in 1..=3 {
            press(&mut w, 5);
            wait(&mut w, 0.6);
            assert_eq!(w.posts.len(), n.min(MOST));
        }
        assert_eq!(w.posts[0].id, "tool:2", "오래된 것이 사라진다");
    }

    #[test]
    fn the_sprayer_soaks_everyone_in_front() {
        let foes = [[7.0, 0.5, 0.0], [7.0, -0.8, 0.0], [-6.0, 0.0, 0.0]];
        let mut w = ready(&[("mini_turret", "sprayer")], &foes);
        arm(&mut w, &[("mini_turret", "sprayer")], Some(Element::Cold));
        press(&mut w, 5);
        wait(&mut w, 5.0);
        let cold = |i: usize| w.enemies[i].afflict.has(Element::Cold);
        assert!(cold(0) && cold(1) && !cold(2));
        assert!(w.enemies[0].afflict.statuses[0].helped);
    }

    #[test]
    fn enemies_can_break_a_turret_and_it_does_not_reach_the_nest() {
        let mut w = ready(&[("mini_turret", "minigun")], &[[14.0, 0.0, 0.0]]);
        press(&mut w, 5);
        assert!(w.alarm().is_none());
        // 모듈 배치를 새로 맞춰도 남는다
        w.set_posts(Vec::new());
        assert_eq!(w.posts.len(), 1);
        w.hurt_post(0, 60.0);
        assert!(w.alarm().is_none());
        w.hurt_post(0, 70.0);
        run(&mut w, 1, Controls::default());
        assert!(w.posts.is_empty() && w.broke.is_empty());
        // 적의 투사체는 막지 않는 몸에도 맞는다
        wait(&mut w, 0.5);
        press(&mut w, 5);
        wait(&mut w, 0.6);
        let at = w.posts[0].pos + Vec3::Z * 0.5;
        let shot = ShotSpec::bolt(20.0);
        let from = at + Vec3::Y * 5.0;
        w.launch((from, from), Vec3::NEG_Y, &shot, (30, 40.0), Some(0), None);
        wait(&mut w, 0.6);
        assert_eq!(w.posts[0].health, 90.0);
    }

    #[test]
    fn a_mine_waits_until_someone_steps_on_it() {
        let mut w = ready(&[("trap", "mine")], &[[20.0, 0.0, 0.0]]);
        press(&mut w, 5);
        wait(&mut w, 3.0);
        assert_eq!((w.posts.len(), health(&w, 0)), (1, 400));
        w.enemies[0].pos = w.posts[0].pos + Vec3::X;
        wait(&mut w, 0.2);
        assert!(w.posts.is_empty() && health(&w, 0) < 400);
        assert_eq!(w.player.health, 100, "나는 다치지 않는다");
    }

    #[test]
    fn a_binding_trap_holds_even_a_boss_but_not_twice_in_a_row() {
        let mut w = ready(&[("trap", "bind")], &[[20.0, 0.0, 0.0]]);
        w.enemies[0].grow_for_test(1500);
        assert!(w.enemies[0].boss());
        press(&mut w, 5);
        wait(&mut w, 1.1);
        stand(&mut w, Vec3::new(-20.0, 0.0, 0.0));
        w.enemies[0].speed = 5.0;
        w.enemies[0].alert = true;
        w.enemies[0].attack_range = 4.0;
        w.enemies[0].pos = w.posts[0].pos;
        run(&mut w, 2, Controls::default());
        let now = w.time;
        assert!(w.enemies[0].bound(now));
        let at = w.enemies[0].pos;
        w.player.health = 100;
        wait(&mut w, 2.0);
        assert!(w.enemies[0].pos.distance(at) < 0.01, "묶여 있다");
        assert!(w.enemies[0].pace(w.time, 0.0) > 0.0, "공격은 한다");
        assert_eq!(health(&w, 0), 1500);
        wait(&mut w, 2.5);
        assert!(health(&w, 0) < 1500 && w.posts.is_empty(), "끝나면 터진다");
        assert!(!w.enemies[0].bound(w.time));
        let now = w.time;
        w.enemies[0].bind(now);
        assert!(!w.enemies[0].bound(now), "한동안 다시 묶이지 않는다");
        w.enemies[0].bind(now + BIND_REST);
        assert!(w.enemies[0].bound(now + BIND_REST));
    }

    #[test]
    fn a_field_slows_and_wears_down_whoever_comes_near() {
        let mut w = ready(&[("trap", "field")], &[[20.0, 0.0, 0.0]]);
        press(&mut w, 5);
        wait(&mut w, 20.0);
        assert_eq!(w.posts.len(), 1, "아무도 오지 않으면 기다린다");
        w.enemies[0].pos = w.posts[0].pos + Vec3::X * 2.0;
        wait(&mut w, 1.0);
        assert!(health(&w, 0) < 400 && w.enemies[0].pace(w.time, 0.0) < 1.0);
        wait(&mut w, FIELD_TIME);
        assert!(w.posts.is_empty());
        assert!((400 - health(&w, 0) - 240).abs() < 30, "{}", health(&w, 0));
    }

    /// 표에 모든 도구가 있고, 「개조 도면」 없이는 기본만 쓴다.
    #[test]
    fn variants_need_the_blueprints() {
        let loot = crate::loot::tests::table();
        let t = &loot.traits;
        let mut a = crate::loot::Arsenal::new(&loot);
        assert!(a.tools(t).is_empty() && !a.cycle_tool(t, 0));
        for tool in TOOLS {
            let x = t
                .traits
                .iter()
                .find(|x| x.effect.as_deref() == Some(tool.id));
            a.traits.insert(x.unwrap().id.clone(), 1);
        }
        assert_eq!(a.tools(t).len(), TOOLS.len());
        assert!(!a.cycle_tool(t, 0), "도면이 없다");
        assert_eq!(a.perks(t).junk, (2.0, 20.0));
        a.traits.insert(String::from("blueprints"), 1);
        for (i, tool) in TOOLS.iter().enumerate() {
            for n in 1..=tool.modes.len() {
                assert!(a.cycle_tool(t, i));
                let l = a.tools(t).into_iter().find(|l| l.tool.id == tool.id);
                assert_eq!(l.unwrap().mode, n % tool.modes.len());
            }
        }
        a.cycle_tool(t, 0);
        a.traits.remove("blueprints");
        assert!(a.tools(t).iter().all(|l| l.mode == 0), "되돌리면 기본으로");
    }
}
