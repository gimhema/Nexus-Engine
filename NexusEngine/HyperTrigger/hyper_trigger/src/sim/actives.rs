//! 액티브 — V 로 고르고 Q 로 쓴다. 찍기와 장착은 `traits.rs`, 설계는 `TRAIT_DESIGN.md` 2장 「액티브」.
//!
//! | 틀이 맡는 것 | |
//! |---|---|
//! | 고르기 | V 는 다음 칸, 길게 누르면 첫 칸. 대기 중인 것도 건너뛰지 않는다 |
//! | 대기 시간 | 액티브마다 따로, 쓴 순간부터. 맵을 옮기면 처음으로 |
//! | 켜 두는 것 | 한 번에 하나. 새것을 쓰면 앞의 것이 끝난다 (끝날 때 받는 것은 받는다) |
//! | 강화 | [`Boost`] 하나로 모은다 — 총과 이동 코드는 액티브의 이름을 모른다 |
//!
//! ## 액티브 더하기
//!
//! 1. [`SKILLS`] 에 하나 — 이름, 값의 이름, 시작 · 이어지는 동안(`event` · `tick`) · 끝에 하는 일. 규칙이 큰 것은 `heavy.rs` 처럼 따로 둔다. 적지 않은 것은 아무 일도 없다.
//! 2. `traits.json` 의 그 특전에 `effect` 와 `values`. `wait` 는 늘, `seconds` 는 켜 두는 것만 적는다.
//!
//! 새로운 강화가 필요하면 [`Boost`] 에 값을 더하고 쓰는 자리에서 읽는다.

use std::collections::VecDeque;

use super::cues::Cue;
use super::element::{Hit, Source};
use super::shots::ImpactKind;
use super::{
    Aabb, Controls, Enemy, EnemyFireKind, GRAVITY, PLAYER_HALF, SIGHT_INTERVAL, SoundEvent,
    TRACER_LIFE, Tracer, World, move_body, next_f32,
};
use crate::spec::WeaponSpec;
use nexus_core::Vec3;

/// 이만큼 누르고 있으면 첫 칸으로 (초).
const HOLD: f32 = 0.4;
/// 보너스 실드가 남는 시간 (초).
const WARD_TIME: f32 = 10.0;
/// 「되감기」 — 돌아가는 시간 (초).
const REWIND: f32 = 3.0;
/// 액티브로 적을 고를 때 — 조준점에서 벗어나도 되는 각도 (라디안).
const LENIENT: f32 = 0.12;
/// 「해킹」 — 적의 피해는 플레이어의 체력에 맞춰져 있어 적끼리는 그만큼 키운다.
const TURNED_POWER: f32 = 3.0;
/// 해킹당한 적이 다른 적을 찾는 거리 (m).
const TURNED_SIGHT: f32 = 40.0;

/// 표의 값 — `wait` 와 `seconds` 를 뺀 것이 [`Skill::values`] 차례로.
pub type Values = [f32; 4];
type Start = fn(&mut World, &Values) -> Result<(), &'static str>;

/// 켜 둔 동안 일어난 일.
#[derive(Clone, Copy, Debug)]
pub(super) enum Event {
    /// 처치 (보스는 체력 10%마다).
    Felled,
    /// 회피로 공격을 흘렸다.
    Slipped,
    /// 피해를 주었다.
    Dealt(f32),
    /// 무기를 바꿨다.
    Stowed,
}

/// 액티브 하나가 하는 일.
#[derive(Debug)]
pub struct Skill {
    /// 표의 `effect`.
    pub id: &'static str,
    pub values: &'static [&'static str],
    /// 켜 두는 것인가.
    pub lasts: bool,
    /// 켜 둔 동안 화면에 붙는 신호와 그 색.
    look: Option<(Cue, [f32; 3])>,
    /// 쓰는 순간의 손짓 — 손 모델에 그 클립이 없으면 아무것도 하지 않는다.
    hand: &'static str,
    /// 쓴다. 쓸 수 없으면 까닭을 돌려주고 대기 시간도 돌지 않는다.
    start: Start,
    /// 켜 둔 동안의 강화.
    boost: fn(&Values, &mut Boost),
    event: fn(&mut World, &Values, Event),
    /// 켜 둔 동안의 매 tick — 지난 시간, 전체 길이, tick 의 길이 (초).
    tick: fn(&mut World, &Values, [f32; 3]),
    /// 끝났다 — 켜 둔 동안 센 것을 받는다.
    end: fn(&mut World, &Values, f32),
}

const PLAIN: Skill = Skill {
    id: "",
    values: &[],
    lasts: false,
    look: None,
    hand: "cast",
    start: |_, _| Ok(()),
    boost: |_, _| {},
    event: |_, _, _| {},
    tick: |_, _, _| {},
    end: |_, _, _| {},
};

impl Skill {
    /// 표에 적어야 하는 값의 이름.
    pub fn names(&self) -> impl Iterator<Item = &'static str> {
        let seconds = self.lasts.then_some("seconds");
        ["wait"]
            .into_iter()
            .chain(seconds)
            .chain(self.values.iter().copied())
    }
}

/// 화력전과 기동전의 켜 두는 액티브.
const FIERCE: Option<(Cue, [f32; 3])> = Some((Cue::Rage, [1.0, 0.4, 0.12]));
const SWIFT: Option<(Cue, [f32; 3])> = Some((Cue::Rage, [0.35, 0.85, 1.0]));

pub static SKILLS: &[Skill] = &[
    // ── 화력전 ──
    Skill {
        id: "full_auto",
        look: FIERCE,
        values: &["rate"],
        lasts: true,
        boost: |v, b| {
            b.free = true;
            b.rate += v[0];
        },
        ..PLAIN
    },
    Skill {
        id: "enemy_supply",
        look: FIERCE,
        values: &["rate"],
        lasts: true,
        boost: |v, b| b.rate += v[0],
        event: |w, _, e| {
            if matches!(e, Event::Felled) {
                w.top_up();
            }
        },
        ..PLAIN
    },
    Skill {
        id: "taunt",
        look: Some((Cue::Taunt, [1.0, 0.75, 0.2])),
        values: &["radius", "slow", "cap", "damage"],
        lasts: true,
        start: |w, v| {
            w.provoke(v[0]);
            Ok(())
        },
        boost: |v, b| {
            b.pace -= v[1];
            b.absorb += v[2];
        },
        end: |w, v, absorbed| {
            if absorbed > 0.0 {
                w.actives.ward = (absorbed, w.time + WARD_TIME);
                let more = Boost {
                    damage: v[3],
                    ..Boost::default()
                };
                w.lend(more, 5.0);
            }
        },
        ..PLAIN
    },
    Skill {
        id: "mag_dump",
        hand: "rapid_fire",
        values: &["share"],
        start: |w, v| w.dump_magazine(v[0]),
        ..PLAIN
    },
    Skill {
        id: "napalm",
        values: &["damage", "radius", "burn"],
        start: |w, v| w.call_napalm(*v),
        ..PLAIN
    },
    Skill {
        id: "dragon_staff",
        look: FIERCE,
        values: &["charge", "damage", "range", "slow"],
        lasts: true,
        boost: |v, b| {
            b.pace -= v[3];
            b.hold = true;
        },
        tick: |w, v, [gone, seconds, dt]| w.burn_line(*v, gone, seconds, dt),
        ..PLAIN
    },
    // ── 기동전 ──
    Skill {
        id: "dash_run",
        look: SWIFT,
        values: &["pace"],
        lasts: true,
        boost: |v, b| b.pace += v[0],
        ..PLAIN
    },
    Skill {
        id: "kamikaze",
        look: SWIFT,
        values: &["evade", "most", "safe", "power"],
        lasts: true,
        boost: |v, b| b.evade += v[0],
        event: |w, v, e| {
            if matches!(e, Event::Slipped) {
                w.tally(1.0, v[1]);
            }
        },
        end: |w, v, stacks| {
            if stacks > 0.0 {
                let safe = Boost {
                    safe: true,
                    ..Boost::default()
                };
                w.lend(safe, v[2] * stacks);
                let power = Boost {
                    crit_power: v[3] * stacks,
                    ..Boost::default()
                };
                w.lend(power, 6.0);
            }
        },
        ..PLAIN
    },
    Skill {
        id: "pension",
        look: SWIFT,
        values: &["full", "most", "after"],
        lasts: true,
        event: |w, v, e| {
            if let Event::Dealt(damage) = e {
                w.tally(damage / (v[0] * w.might()).max(1.0), 1.0);
            }
        },
        end: |w, v, saved| {
            if saved > 0.0 {
                let paid = Boost {
                    crit: v[1] * saved,
                    rate: v[1] * saved,
                    ..Boost::default()
                };
                w.lend(paid, v[2]);
            }
        },
        ..PLAIN
    },
    Skill {
        id: "cutting_wind",
        hand: "dash",
        values: &["range", "damage", "crit", "power"],
        start: |w, v| w.rush([v[0], v[1], v[2], v[3]]),
        ..PLAIN
    },
    Skill {
        id: "blink",
        hand: "dash",
        values: &["range"],
        start: |w, v| w.blink(v[0]),
        ..PLAIN
    },
    Skill {
        id: "magic_eye",
        look: SWIFT,
        values: &["rate", "angle", "most"],
        lasts: true,
        boost: |v, b| {
            b.rate += v[0];
            b.eye = v[1].to_radians();
        },
        event: |w, v, e| {
            if matches!(e, Event::Felled) {
                w.renew(v[2]);
            }
        },
        ..PLAIN
    },
    Skill {
        id: "jet_mode",
        look: Some((Cue::Jet, [0.35, 0.85, 1.0])),
        hand: "dash",
        values: &["pace", "slips", "height"],
        lasts: true,
        start: |w, _| {
            w.take_off();
            Ok(())
        },
        boost: |v, b| {
            b.pace += v[0];
            b.slips = v[1];
            b.ceiling = v[2];
        },
        ..PLAIN
    },
    Skill {
        id: "rewind",
        start: |w, _| w.rewind(),
        ..PLAIN
    },
    // ── 특수전 ──
    Skill {
        id: "smoke",
        hand: "place",
        values: &["radius", "time"],
        start: |w, v| {
            w.lay_smoke(v[0], v[1]);
            Ok(())
        },
        ..PLAIN
    },
    Skill {
        id: "copy_status",
        values: &["radius"],
        start: |w, v| w.copy_statuses(v[0]),
        ..PLAIN
    },
    Skill {
        id: "focus",
        look: Some((Cue::Rage, [0.45, 1.0, 0.55])),
        values: &["times"],
        lasts: true,
        start: |w, _| {
            if w.companion() {
                Ok(())
            } else {
                Err("비서가 없다")
            }
        },
        boost: |v, b| b.focus += v[0],
        ..PLAIN
    },
    Skill {
        id: "hacking",
        values: &["time", "range"],
        start: |w, v| w.hack(v[0], v[1]),
        ..PLAIN
    },
    Skill {
        id: "refund",
        values: &["cost", "share"],
        lasts: true,
        start: |w, v| w.spend_junk(v[0]),
        boost: |v, b| b.second += v[1],
        event: |w, _, e| {
            if matches!(e, Event::Stowed) {
                w.end_skill();
            }
        },
        ..PLAIN
    },
    Skill {
        id: "empty_pouch",
        hand: "trigger",
        values: &["damage", "radius"],
        start: |w, v| w.turn_out(v[0], v[1]),
        ..PLAIN
    },
];

/// 지금 걸려 있는 강화를 모두 더한 것. 없으면 모두 0.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Boost {
    /// 탄이 줄지 않는다.
    pub free: bool,
    /// 연사 · 이동 속도 · 피해에 더하는 비율.
    pub rate: f32,
    pub pace: f32,
    pub damage: f32,
    pub crit: f32,
    pub crit_power: f32,
    /// 회피의 무적에 더하는 시간 (초).
    pub evade: f32,
    /// 다치지 않는다.
    pub safe: bool,
    /// 대신 받아 주는 피해의 상한 (최대 체력의 비율).
    pub absorb: f32,
    /// 약점으로 이끌리는 각도 (라디안, 0 = 없음).
    pub eye: f32,
    /// 비서가 조준점을 쏘며 상태를 더 쌓는 배수 (0 = 없음).
    pub focus: f32,
    /// 다른 속성의 덤이 주는 피해의 비율 (0 = 없음).
    pub second: f32,
    /// 두 손을 쓰고 있어 총을 쏘지 못한다.
    pub hold: bool,
    /// 날고 있으면 땅에서 오를 수 있는 높이 (m)와 공격을 흘려 주는 횟수.
    pub ceiling: f32,
    pub slips: f32,
}

impl Boost {
    fn add(&mut self, o: &Self) {
        self.free |= o.free;
        self.safe |= o.safe;
        self.rate += o.rate;
        self.pace += o.pace;
        self.damage += o.damage;
        self.crit += o.crit;
        self.crit_power += o.crit_power;
        self.evade += o.evade;
        self.absorb += o.absorb;
        self.eye = self.eye.max(o.eye);
        self.focus += o.focus;
        self.second += o.second;
        self.hold |= o.hold;
        self.ceiling = self.ceiling.max(o.ceiling);
        self.slips += o.slips;
    }
}

/// 칸에 담은 액티브.
#[derive(Clone, Debug)]
pub struct Loaded {
    pub skill: &'static Skill,
    /// 표의 특전 이름 — 그림을 찾는다.
    pub art: String,
    pub name: String,
    pub wait: f32,
    pub seconds: f32,
    pub values: Values,
}

#[derive(Clone, Copy, Debug)]
struct Running {
    skill: &'static Skill,
    values: Values,
    seconds: f32,
    until: f32,
    /// 켜 둔 동안 센 것 — 중첩, 흡수한 피해, 쌓인 몫.
    count: f32,
    renewed: f32,
}

/// 싸우는 동안 변하는 것 — 시각은 월드 시간.
#[derive(Clone, Debug, Default)]
pub(super) struct Actives {
    slots: Vec<Loaded>,
    at: usize,
    /// 고르는 키를 누르고 있은 시간.
    held: f32,
    /// 다시 쓸 수 있는 시각.
    ready: Vec<(&'static str, f32)>,
    on: Option<Running>,
    /// 끝난 뒤에 남은 강화와 끝나는 시각.
    after: Vec<(Boost, f32)>,
    /// 보너스 실드와 사라지는 시각.
    ward: (f32, f32),
    /// 지난 자리와 체력 — 오래된 것부터.
    past: VecDeque<(f32, Vec3, i32)>,
}

/// 전투 화면에 보일 칸 하나.
#[derive(Clone, Debug, PartialEq)]
pub struct SkillView {
    /// 그림의 이름 (`skill_<art>`).
    pub art: String,
    pub name: String,
    /// 다시 쓰기까지 남은 시간 (초)과 그 비율.
    pub wait: f32,
    pub wait_ratio: f32,
    /// 켜져 있으면 남은 비율.
    pub on: Option<f32>,
}

impl World {
    /// 장착한 액티브를 바꾼다. 대기 시간과 고른 것은 이어진다.
    pub fn set_skills(&mut self, slots: Vec<Loaded>) {
        let a = &mut self.actives;
        let was = a.slots.get(a.at).map(|l| l.skill.id);
        let find = |id: &str| slots.iter().position(|l| l.skill.id == id);
        a.at = was.and_then(find).unwrap_or(0);
        a.on = a.on.filter(|r| find(r.skill.id).is_some());
        a.slots = slots;
    }

    /// 고른 액티브와 다음 것.
    #[must_use]
    pub fn skills(&self) -> Option<(SkillView, Option<SkillView>)> {
        let a = &self.actives;
        let view = |l: &Loaded| {
            let wait = self.skill_wait(l.skill.id);
            let on = a.on.filter(|r| r.skill.id == l.skill.id);
            SkillView {
                art: l.art.clone(),
                name: l.name.clone(),
                wait,
                wait_ratio: (wait / l.wait.max(0.01)).min(1.0),
                on: on.map(|r| ((r.until - self.time) / r.seconds).clamp(0.0, 1.0)),
            }
        };
        let now = view(a.slots.get(a.at)?);
        let next = (a.slots.len() > 1).then(|| view(&a.slots[(a.at + 1) % a.slots.len()]));
        Some((now, next))
    }

    /// 남은 보너스 실드.
    #[must_use]
    pub fn bonus_shield(&self) -> f32 {
        let (left, until) = self.actives.ward;
        if self.time < until { left } else { 0.0 }
    }

    /// 켜 둔 액티브가 화면에 붙이는 신호.
    pub(super) fn skill_look(&self) -> Option<(Cue, [f32; 3])> {
        self.actives.on.and_then(|r| r.skill.look)
    }

    /// `id` 액티브를 담았는가.
    #[must_use]
    pub fn has_skill(&self, id: &str) -> bool {
        self.actives.slots.iter().any(|l| l.skill.id == id)
    }

    /// 켜 둔 액티브가 `id` 면 그 값과 지난 시간, 전체 길이.
    pub(super) fn running(&self, id: &str) -> Option<(Values, f32, f32)> {
        let r = self.actives.on.filter(|r| r.skill.id == id)?;
        Some((r.values, r.seconds - (r.until - self.time), r.seconds))
    }

    /// 켜 둔 동안 센 것.
    pub(super) fn skill_count(&self) -> f32 {
        self.actives.on.map_or(0.0, |r| r.count)
    }

    fn skill_wait(&self, id: &str) -> f32 {
        let ready = self.actives.ready.iter().find(|r| r.0 == id);
        ready.map_or(0.0, |r| (r.1 - self.time).max(0.0))
    }

    /// 지금 걸려 있는 강화.
    pub(super) fn boost(&self) -> Boost {
        let mut b = Boost::default();
        if let Some(r) = &self.actives.on {
            (r.skill.boost)(&r.values, &mut b);
        }
        for (more, until) in &self.actives.after {
            if self.time < *until {
                b.add(more);
            }
        }
        b.rate += self.sharp().0;
        b
    }

    /// 한 tick — 고르고, 쓰고, 다 된 것을 끝낸다.
    pub(super) fn step_skills(&mut self, dt: f32, c: &Controls) {
        let now = self.time;
        let (pos, health) = (self.player.pos, self.player.health);
        let a = &mut self.actives;
        a.after.retain(|(_, until)| now < *until);
        a.past.push_back((now, pos, health));
        while a.past.get(1).is_some_and(|p| now - p.0 >= REWIND) {
            a.past.pop_front();
        }
        if a.on.is_some_and(|r| now >= r.until) {
            self.end_skill();
            self.sound(SoundEvent::Nest("skill_end"));
        }
        if let Some(r) = self.actives.on {
            let gone = r.seconds - (r.until - now);
            (r.skill.tick)(self, &r.values, [gone, r.seconds, dt]);
        }
        let a = &mut self.actives;
        // 대기가 막 끝난 것 — 장착한 것만 알린다
        let done = |r: &(&str, f32)| now >= r.1;
        let slotted = |id: &str| a.slots.iter().any(|l| l.skill.id == id);
        let rested = a.ready.iter().any(|r| done(r) && slotted(r.0));
        a.ready.retain(|r| !done(r));
        if rested {
            self.sound(SoundEvent::Nest("skill_ready"));
        }
        let a = &mut self.actives;
        if !c.pick_skill {
            a.held = 0.0;
        } else {
            let before = a.held;
            a.held += dt;
            if before <= 0.0 && !a.slots.is_empty() {
                a.at = (a.at + 1) % a.slots.len();
            }
            if before < HOLD && a.held >= HOLD {
                a.at = 0;
            }
        }
        if c.skill {
            self.use_skill();
        }
    }

    /// `slot` 칸을 골라 쓴다 — 확인용.
    pub fn use_slot(&mut self, slot: usize) -> bool {
        self.actives.at = slot.min(self.actives.slots.len().saturating_sub(1));
        self.use_skill()
    }

    /// 고른 액티브를 쓴다.
    fn use_skill(&mut self) -> bool {
        let Some(l) = self.actives.slots.get(self.actives.at).cloned() else {
            return false;
        };
        let id = l.skill.id;
        let on = self.actives.on.is_some_and(|r| r.skill.id == id);
        if on || self.skill_wait(id) > 0.0 {
            self.sound(SoundEvent::DryFire);
            return false;
        }
        let busy = self.hands_in_use() || self.player.parkour.hands_busy();
        let done = if busy {
            Err("손을 쓰고 있다")
        } else {
            (l.skill.start)(self, &l.values)
        };
        if let Err(why) = done {
            self.say(format!("{} — {why}", l.name));
            self.sound(SoundEvent::DryFire);
            return false;
        }
        self.gesture(l.skill.hand);
        let now = self.time;
        self.actives.ready.retain(|r| r.0 != id);
        self.actives.ready.push((id, now + l.wait));
        if l.skill.lasts {
            self.end_skill();
            self.actives.on = Some(Running {
                skill: l.skill,
                values: l.values,
                seconds: l.seconds,
                until: now + l.seconds,
                count: 0.0,
                renewed: 0.0,
            });
            self.sound(SoundEvent::Nest("skill_cast"));
        }
        true
    }

    /// 켜 둔 것을 끝낸다 — 끝날 때 받는 것을 받는다.
    fn end_skill(&mut self) {
        if let Some(r) = self.actives.on.take() {
            (r.skill.end)(self, &r.values, r.count);
        }
    }

    pub(super) fn skill_event(&mut self, e: Event) {
        if let Some(r) = self.actives.on {
            (r.skill.event)(self, &r.values, e);
        }
    }

    /// 켜 둔 동안의 것을 센다 (`most` 까지).
    pub(super) fn tally(&mut self, n: f32, most: f32) {
        if let Some(r) = &mut self.actives.on {
            r.count = (r.count + n).min(most);
        }
    }

    /// 남은 시간을 처음으로 돌린다 (`most` 번까지).
    fn renew(&mut self, most: f32) {
        if let Some(r) = &mut self.actives.on
            && r.renewed < most
        {
            r.renewed += 1.0;
            r.until = self.time + r.seconds;
        }
    }

    /// `seconds` 동안 강화를 남긴다.
    fn lend(&mut self, boost: Boost, seconds: f32) {
        self.actives.after.push((boost, self.time + seconds));
    }

    /// 플레이어가 받을 피해 가운데 액티브가 받아 주고 남은 것. `foe` 는 적이 준 것인가.
    pub(super) fn cushion(&mut self, damage: i32, foe: bool) -> i32 {
        let mut left = damage.max(0) as f32;
        let cap = self.boost().absorb * self.player.max_health as f32;
        if foe && let Some(r) = &mut self.actives.on {
            let took = left.min((cap - r.count).max(0.0));
            r.count += took;
            left -= took;
        }
        let ward = self.bonus_shield().min(left);
        self.actives.ward.0 -= ward;
        (left - ward).round() as i32
    }

    /// 든 무기의 탄창을 바로 채운다.
    fn top_up(&mut self) {
        let slot = self.player.weapon;
        let full = self.weapons.get(slot).map_or(0, |w| w.magazine);
        if self.player.ammo.get(slot).is_some_and(|a| *a < full) {
            self.player.ammo[slot] = full;
            self.player.reload = 0.0;
            self.reloaded(slot);
        }
    }

    /// 둘레의 적이 모두 나를 노린다.
    fn provoke(&mut self, radius: f32) {
        let now = self.time;
        let until = now + self.actives.slots[self.actives.at].seconds;
        let at = self.player.pos + Vec3::Z * 0.2;
        self.add_impact(at, Vec3::Z, ImpactKind::Quake(radius));
        self.sound(SoundEvent::Nest("skill_taunt"));
        for i in self.near_enemies(at, radius, &[], u32::MAX) {
            let e = &mut self.enemies[i];
            if !e.alert {
                e.alert = true;
                e.alerted_at = now;
            }
            e.seen_at = now;
            e.angry = e.angry.max(until);
        }
    }

    /// 남은 탄을 한 번에 쏜다. 가득 찼을 때 `share` 만큼 더 아프다.
    fn dump_magazine(&mut self, share: f32) -> Result<(), &'static str> {
        let slot = self.player.weapon;
        let left = self.player.ammo.get(slot).copied().unwrap_or(0);
        let Some(mut w) = self.weapons.get(slot).cloned() else {
            return Err("무기가 없다");
        };
        if left == 0 || self.player.reload > 0.0 {
            return Err("탄이 없다");
        }
        let full = left as f32 / w.magazine.max(1) as f32;
        w.damage = (w.damage as f32 * (1.0 + share * full)).round() as u32;
        w.spread_deg += 3.0;
        // 먼저 비운다 — 맞혀서 돌려받는 탄은 남는다
        self.player.ammo[slot] = 0;
        self.sound(SoundEvent::WeaponFire(w.model.clone()));
        for n in 1..=left {
            self.fire_player(&w, n == left, 1.0);
        }
        let now = self.time;
        let p = &mut self.player;
        p.cooldown = p.cooldown.max(0.5);
        p.muzzle = 0.1;
        p.recoil = 1.0;
        p.fired_at = now;
        p.kick = 0.2;
        Ok(())
    }

    /// 붙잡은 것을 모두 놓는다 — 자리를 건너뛰기 전에.
    pub(super) fn cut_loose(&mut self) {
        self.forget_fall();
        let p = &mut self.player;
        p.grapple = None;
        p.dodge = 0.0;
        p.on_ground = false;
        p.parkour.mantle = None;
        p.parkour.hold = None;
        p.parkour.hang = None;
        p.stance.slide = 0.0;
    }

    /// 보는 쪽으로 순간이동한다 — 벽은 지나지 못한다.
    fn blink(&mut self, range: f32) -> Result<(), &'static str> {
        const STEP: f32 = 0.25;
        let from = self.player.pos;
        let dir = self.player.forward();
        let mut at = from;
        for _ in 0..(range / STEP).round() as u32 {
            let next = self.glide(at, dir * STEP);
            if next.distance(at) < STEP * 0.2 {
                break;
            }
            at = next;
        }
        if at.distance(from) < 0.5 {
            return Err("막혀 있다");
        }
        self.cut_loose();
        let p = &mut self.player;
        p.pos = at;
        p.prev_pos = at; // 화면이 그 사이를 미끄러지지 않게
        p.vel.z = p.vel.z.max(0.0);
        self.cue(Cue::Dash, [0.4, 0.8, 1.0]);
        self.sound(SoundEvent::Nest("skill_blink"));
        Ok(())
    }

    /// 3초 전의 자리와 체력으로.
    fn rewind(&mut self) -> Result<(), &'static str> {
        let Some(&(at, pos, health)) = self.actives.past.front() else {
            return Err("돌아갈 때가 없다");
        };
        if self.time - at < REWIND - 0.1 {
            return Err("돌아갈 때가 없다");
        }
        // 그 사이에 놓은 모듈이 자리를 막았을 수 있다
        let body = Aabb::body(pos, PLAYER_HALF, self.player.height());
        if self.blocks.iter().any(|b| b.overlaps(&body)) {
            return Err("막혀 있다");
        }
        self.cut_loose();
        self.actives.past.clear();
        let p = &mut self.player;
        p.pos = pos;
        p.prev_pos = pos;
        p.vel = Vec3::ZERO;
        p.health = health.clamp(1, p.max_health);
        self.cue(Cue::Rewind, [0.6, 0.75, 1.0]);
        self.sound(SoundEvent::Nest("skill_rewind"));
        Ok(())
    }

    /// 조준한 적 — 광선에 맞은 것, 없으면 조준점 가까이에 보이는 것.
    pub(super) fn aimed_enemy(&self, range: f32) -> Option<usize> {
        let (eye, dir) = (self.player.eye(), self.player.forward());
        if let Some(i) = self.trace(eye, dir, range, &[]).1 {
            return Some(i);
        }
        self.near_sight(eye, dir, range, LENIENT, |e| e.bounds().center())
            .map(|s| s.0)
    }

    /// `dir` 에서 `cone` 안에 보이는 적 가운데 가장 가까운 각도의 것 — `spot` 은 겨눌 자리.
    fn near_sight(
        &self,
        eye: Vec3,
        dir: Vec3,
        range: f32,
        cone: f32,
        spot: fn(&Enemy) -> Vec3,
    ) -> Option<(usize, Vec3)> {
        let mut seen: Vec<(f32, usize, Vec3)> = (self.enemies.iter().enumerate())
            .filter(|(_, e)| e.alive() && !e.turned(self.time))
            .map(|(i, e)| (i, spot(e)))
            .filter(|(_, at)| at.distance(eye) <= range)
            .map(|(i, at)| {
                let d = (at - eye).normalize_or(dir).dot(dir);
                (d.clamp(-1.0, 1.0).acos(), i, at)
            })
            .filter(|(a, ..)| *a <= cone)
            .collect();
        seen.sort_by(|a, b| a.0.total_cmp(&b.0));
        seen.into_iter()
            .find(|(_, _, at)| self.clear_line(eye, *at))
            .map(|(_, i, at)| (i, at))
    }

    /// 「매직아이」 — 약점으로 이끌린 방향.
    pub(super) fn guided(&self, eye: Vec3, dir: Vec3, w: &WeaponSpec) -> Option<Vec3> {
        let cone = self.boost().eye;
        if cone <= 0.0 {
            return None;
        }
        let head = |e: &Enemy| e.head().center();
        let (_, at) = self.near_sight(eye, dir, w.range, cone, head)?;
        Some(if w.shot.flies() {
            super::shots::aim_at(eye, at, &w.shot)
        } else {
            (at - eye).normalize_or(dir)
        })
    }

    /// 조준한 적의 상태를 둘레에 복사한다.
    fn copy_statuses(&mut self, radius: f32) -> Result<(), &'static str> {
        let found = self
            .aimed_enemy(60.0)
            .filter(|i| !self.enemies[*i].afflict.statuses.is_empty());
        let Some(i) = found else {
            return Err("상태가 걸린 적을 조준한다");
        };
        let at = self.enemies[i].pos;
        let near = self.near_enemies(at, radius, &[i], u32::MAX);
        if near.is_empty() {
            return Err("둘레에 적이 없다");
        }
        let statuses = self.enemies[i].afflict.statuses.clone();
        let start = self.enemies[i].bounds().center();
        for k in near {
            for s in &statuses {
                let mut s = *s;
                s.helped = false; // 퍼뜨린 것은 나다
                self.enemies[k].afflict.infect(s);
            }
            let end = self.enemies[k].bounds().center();
            self.trail(start, end, statuses[0].element);
        }
        self.add_impact(at + Vec3::Z * 0.2, Vec3::Z, ImpactKind::Quake(radius));
        self.sound_at(SoundEvent::StatusApplied(statuses[0].element), at);
        Ok(())
    }

    /// 조준한 기계 적을 아군으로 — 보스는 느려진다.
    fn hack(&mut self, seconds: f32, range: f32) -> Result<(), &'static str> {
        let now = self.time;
        let until = now + seconds;
        let Some(i) = self.aimed_enemy(range) else {
            return Err("적을 조준한다");
        };
        let e = &mut self.enemies[i];
        if e.organic {
            return Err("기계 적에게만 듣는다");
        }
        if e.boss() {
            e.daze(until);
        } else {
            e.afflict.turned_until = until;
            e.afflict.hacked_at = Some(now);
            e.sight_timer = 0.0;
        }
        let at = e.bounds().center();
        self.add_impact(at, Vec3::Z, ImpactKind::Emp(1.5));
        self.sound_at(SoundEvent::Nest("skill_hack"), at);
        Ok(())
    }

    /// 해킹당한 적의 한 tick — 가까운 적을 찾아가 쏜다. 플레이어와 모듈은 노리지 않는다.
    pub(super) fn step_turned(&mut self, i: usize, dt: f32) {
        let now = self.time;
        let pace = self.enemies[i].pace(now, self.perks.wounds);
        self.enemies[i].sight_timer -= dt;
        if self.enemies[i].sight_timer <= 0.0 {
            self.enemies[i].sight_timer = SIGHT_INTERVAL;
            let (at, eye) = (self.enemies[i].pos, self.enemies[i].eye());
            let foe = self
                .near_enemies(at, TURNED_SIGHT, &[i], u32::MAX)
                .into_iter()
                .filter(|k| !self.enemies[*k].turned(now))
                .find(|k| self.clear_line(eye, self.enemies[*k].bounds().center()));
            self.enemies[i].afflict.foe = foe;
        }
        let foe = self.enemies[i].afflict.foe;
        let foe = foe.filter(|k| self.enemies.get(*k).is_some_and(Enemy::alive));
        let target = foe.map(|k| self.enemies[k].bounds().center());
        let e = &mut self.enemies[i];
        let mut delta = Vec3::Z * (e.vel_z * dt);
        let mut dist = f32::INFINITY;
        if let Some(to) = target.filter(|_| pace > 0.0) {
            let flat = (to - e.pos).truncate();
            dist = flat.length();
            e.yaw = flat.y.atan2(flat.x);
            if dist > (e.attack_range * 0.7).max(1.2) && !e.bound(now) {
                delta += (flat.normalize_or_zero() * (e.speed * pace * dt)).extend(0.0);
            }
        }
        e.strafe = 0.0;
        e.vel_z -= GRAVITY * dt;
        let (half, height) = (e.half(), e.height);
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
        e.moving = (moved.pos - e.pos).truncate().length() > 1e-4;
        e.pos = moved.pos;
        if moved.ground || moved.ceiling {
            e.vel_z = 0.0;
        }
        e.cooldown -= dt * pace;
        let (Some(k), Some(to)) = (foe, target) else {
            return;
        };
        if e.cooldown > 0.0 || dist > e.attack_range {
            return;
        }
        e.cooldown = 1.0 / e.fire_rate;
        e.shot_at = now;
        // 지역 레벨은 빼고 준다 — 플레이어의 레벨이 곱해진다
        let damage = e.might(self.perks.wounds) as f32 / super::rank::power(e.level);
        let (from, eye) = (e.muzzle(), e.eye());
        self.sound_at(SoundEvent::EnemyFire(EnemyFireKind::Trooper), eye);
        self.tracers.push(Tracer {
            from,
            to,
            life: TRACER_LIFE,
            mine: false,
            color: [0.35, 0.9, 1.0],
            shooter: Some(i),
        });
        if next_f32(&mut self.rng) < 0.8 {
            let hit = Hit {
                damage: damage * TURNED_POWER,
                from: eye,
                head: false,
                source: Source::Helper,
            };
            let kind = self.strike(k, hit);
            self.add_impact(to, (from - to).normalize_or(Vec3::Z), kind);
        }
    }
}

impl Enemy {
    /// 해킹당해 아군인 동안인가.
    #[must_use]
    pub fn turned(&self, now: f32) -> bool {
        now < self.afflict.turned_until
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::element::Status;
    use super::super::firepower::tests::{hit, run, world};
    use super::super::perks::Perks;
    use super::*;
    use crate::options::Gear;
    use crate::sim::cues::When;
    use crate::spec::Element;

    const NEAR: [f32; 3] = [12.0, 0.0, 0.0];

    /// 표의 값으로 담은 액티브. 지난 3초도 채워 둔다.
    pub(in crate::sim) fn load(w: &mut World, ids: &[&str]) {
        let loot = crate::loot::tests::table();
        let mut a = crate::loot::Arsenal::new(&loot);
        for id in ids {
            let t = loot.traits.traits.iter().find(|t| t.id == *id).unwrap();
            a.traits.insert(t.id.clone(), 1);
            a.actives.push(t.id.clone());
        }
        let skills = a.skills(&loot.traits);
        assert_eq!(skills.len(), ids.len());
        w.set_skills(skills);
        wait(w, 3.2);
    }

    fn ready(ids: &[&str], foes: &[[f32; 3]]) -> World {
        let mut w = world(Perks::default(), foes);
        load(&mut w, ids);
        w
    }

    pub(in crate::sim) fn wait(w: &mut World, seconds: f32) {
        run(w, (seconds * 60.0).round() as u32, Controls::default());
    }

    pub(in crate::sim) fn press(w: &mut World) {
        let c = Controls {
            skill: true,
            ..Controls::default()
        };
        run(w, 1, c);
    }

    fn pick(w: &mut World, ticks: u32) {
        let c = Controls {
            pick_skill: true,
            ..Controls::default()
        };
        run(w, ticks, c);
        run(w, 1, Controls::default());
    }

    pub(in crate::sim) fn fire(w: &mut World, seconds: f32) -> u32 {
        let before = w.player.ammo[0];
        let c = Controls {
            fire: true,
            ..Controls::default()
        };
        run(w, (seconds * 60.0) as u32, c);
        before - w.player.ammo[0]
    }

    fn now(w: &World) -> SkillView {
        w.skills().unwrap().0
    }

    fn on(w: &World) -> bool {
        now(w).on.is_some()
    }

    fn infect(w: &mut World, i: usize, element: Element) {
        let status = Status::new(element, &Gear::default());
        w.enemies[i].afflict.infect(status);
    }

    #[test]
    fn v_goes_around_and_a_long_press_goes_home() {
        let mut w = ready(&["dash_run", "blink", "pension"], &[]);
        let name = |w: &World| now(w).name;
        let first = name(&w);
        pick(&mut w, 5);
        let second = name(&w);
        pick(&mut w, 5);
        let third = name(&w);
        assert!(first != second && second != third && third != first);
        pick(&mut w, 5);
        assert_eq!(name(&w), first, "한 바퀴");
        pick(&mut w, 5);
        pick(&mut w, 40);
        assert_eq!(name(&w), first, "길게 누르면 첫 칸");
        // 다시 담아도 고른 것이 이어진다
        pick(&mut w, 5);
        load(&mut w, &["blink", "dash_run"]);
        assert_eq!(name(&w), second);
    }

    #[test]
    fn waits_run_apart_and_only_one_stays_on() {
        let mut w = ready(&["dash_run", "full_auto"], &[]);
        press(&mut w);
        assert!(on(&w) && now(&w).wait > 29.0);
        pick(&mut w, 2);
        assert_eq!(now(&w).wait, 0.0, "대기는 액티브마다 따로");
        press(&mut w);
        assert!(on(&w));
        pick(&mut w, 2);
        assert!(!on(&w), "새것을 쓰면 앞의 것이 끝난다");
        press(&mut w);
        assert!(!on(&w), "아직 대기 중");
        wait(&mut w, 30.0);
        press(&mut w);
        assert!(on(&w));
    }

    #[test]
    fn nothing_happens_at_home_or_with_no_skill() {
        let mut w = world(Perks::default(), &[]);
        press(&mut w);
        pick(&mut w, 40);
        assert!(w.skills().is_none());
        load(&mut w, &["dash_run"]);
        w.place.peaceful = true;
        press(&mut w);
        assert!(!on(&w));
    }

    #[test]
    fn full_auto_is_free_and_faster_for_a_while() {
        let mut w = ready(&["full_auto"], &[]);
        let plain = w.time;
        let used = fire(&mut w, 2.0);
        assert!(used > 0 && w.time > plain);
        press(&mut w);
        assert_eq!(fire(&mut w, 5.0), 0);
        assert!(w.boost().rate > 0.3);
        wait(&mut w, 1.5);
        assert_eq!(w.boost(), Boost::default());
        assert!(fire(&mut w, 1.0) > 0);
    }

    #[test]
    fn a_quicker_gun_really_shoots_more() {
        let shots = |id: Option<&str>| {
            let mut w = ready(&["enemy_supply"], &[]);
            if id.is_some() {
                press(&mut w);
            }
            fire(&mut w, 6.0)
        };
        assert!(shots(Some("on")) > shots(None));
    }

    #[test]
    fn kills_fill_the_magazine_while_supplied_by_the_enemy() {
        let mut w = ready(&["enemy_supply"], &[NEAR, [12.0, 5.0, 0.0]]);
        w.player.ammo[0] = 3;
        hit(&mut w, 0, 1, 5000.0);
        assert_eq!(w.player.ammo[0], 3, "켜기 전");
        press(&mut w);
        hit(&mut w, 1, 1, 5000.0);
        assert_eq!(w.player.ammo[0], 100);
    }

    #[test]
    fn taunt_turns_absorbed_damage_into_a_shield() {
        let mut w = ready(&["taunt"], &[NEAR]);
        press(&mut w);
        assert!(w.enemies[0].alert);
        assert!(w.boost().pace < 0.0);
        w.hurt_player(30, Some(0), Vec3::X * 12.0);
        assert_eq!(w.player.health, 100);
        w.hurt_player(40, Some(0), Vec3::X * 12.0);
        assert_eq!(w.player.health, 80, "최대 체력의 절반까지만");
        assert_eq!(w.bonus_shield(), 0.0);
        wait(&mut w, 5.1);
        assert_eq!(w.bonus_shield(), 50.0);
        assert!(w.boost().damage > 0.0);
        w.hurt_player(60, Some(0), Vec3::X * 12.0);
        assert_eq!((w.player.health, w.bonus_shield()), (70, 0.0));
    }

    #[test]
    fn a_fuller_magazine_hits_harder_and_is_all_gone() {
        let dealt = |ammo: u32| {
            let mut w = ready(&["mag_dump"], &[[4.0, 0.0, 0.0]]);
            w.enemies[0].health = 1_000_000;
            w.enemies[0].max_health = 1_000_000;
            w.player.ammo[0] = ammo;
            press(&mut w);
            assert_eq!(w.player.ammo[0], 0);
            1_000_000 - w.enemies[0].health
        };
        assert!(dealt(100) > dealt(20) && dealt(20) > 0);
        let mut w = ready(&["mag_dump"], &[]);
        w.player.ammo[0] = 0;
        w.player.reload = 0.0;
        press(&mut w);
        assert_eq!(now(&w).wait, 0.0, "쏠 탄이 없으면 대기도 돌지 않는다");
    }

    #[test]
    fn dash_run_covers_more_ground() {
        let far = |use_it: bool| {
            let mut w = ready(&["dash_run"], &[]);
            if use_it {
                press(&mut w);
            }
            let from = w.player.pos;
            let c = Controls {
                walk: nexus_core::Vec2::Y,
                ..Controls::default()
            };
            run(&mut w, 60, c);
            w.player.pos.distance(from)
        };
        assert!(far(true) > far(false) * 1.4);
    }

    #[test]
    fn slipped_attacks_come_back_as_safety_and_power() {
        let mut w = ready(&["kamikaze"], &[]);
        press(&mut w);
        for _ in 0..7 {
            w.skill_event(Event::Slipped);
        }
        wait(&mut w, 8.05);
        let b = w.boost();
        assert!(b.safe && (b.crit_power - 0.5).abs() < 1e-4, "다섯 번까지");
        w.hurt_player(50, Some(0), Vec3::X);
        assert_eq!(w.player.health, 100);
        wait(&mut w, 2.1);
        assert!(!w.boost().safe && w.boost().crit_power > 0.0);
    }

    #[test]
    fn the_pension_pays_for_the_damage_dealt() {
        let paid = |damage: f32| {
            let mut w = ready(&["pension"], &[NEAR]);
            w.enemies[0].health = 100_000;
            w.enemies[0].max_health = 100_000;
            press(&mut w);
            hit(&mut w, 0, 1, damage);
            assert_eq!(w.boost().crit, 0.0, "쌓는 동안에는 없다");
            wait(&mut w, 10.1);
            assert_eq!(w.boost().crit, w.boost().rate);
            w.boost().crit
        };
        assert_eq!(paid(0.0), 0.0);
        assert!((paid(300.0) - 0.15).abs() < 0.01);
        assert!((paid(9000.0) - 0.3).abs() < 1e-4);
    }

    #[test]
    fn blink_jumps_ahead_but_not_through_walls() {
        let mut w = ready(&["blink"], &[]);
        let from = w.player.pos;
        press(&mut w);
        assert!((w.player.pos.x - from.x - 8.0).abs() < 0.3);
        assert_eq!(w.cues()[0].0, Cue::Dash);
        wait(&mut w, 4.1);
        let x = w.player.pos.x;
        w.blocks.push(Aabb {
            min: Vec3::new(x + 3.0, -20.0, -1.0),
            max: Vec3::new(x + 3.2, 20.0, 20.0),
        });
        w.grid = super::super::Grid::build(&w.blocks);
        press(&mut w);
        assert!(w.player.pos.x > x + 2.0 && w.player.pos.x < x + 3.0);
    }

    #[test]
    fn the_eye_finds_the_weak_spot_and_kills_prolong_it() {
        let mut w = ready(&["magic_eye"], &[[20.0, 1.5, 0.0], [20.0, -9.0, 0.0]]);
        let (eye, dir, gun) = (w.player.eye(), w.player.forward(), w.weapons[0].clone());
        assert!(w.guided(eye, dir, &gun).is_none());
        press(&mut w);
        let to = w.guided(eye, dir, &gun).unwrap();
        let head = w.enemies[0].head().center();
        assert!(to.dot((head - eye).normalize()) > 0.999);
        wait(&mut w, 4.0);
        hit(&mut w, 1, 1, 5000.0);
        wait(&mut w, 4.0);
        assert!(on(&w), "처치로 처음부터");
        wait(&mut w, 2.5);
        assert!(!on(&w));
    }

    #[test]
    fn rewind_returns_to_where_i_was() {
        let mut w = ready(&["rewind"], &[]);
        let from = w.player.pos;
        w.player.health = 90;
        run(&mut w, 1, Controls::default());
        let c = Controls {
            walk: nexus_core::Vec2::Y,
            ..Controls::default()
        };
        run(&mut w, 120, c);
        w.player.health = 10;
        wait(&mut w, 0.9);
        assert!(w.player.pos.distance(from) > 3.0);
        press(&mut w);
        assert!(w.player.pos.distance(from) < 0.3);
        assert!(w.player.health >= 90);
        assert_eq!(w.cues()[0].0, Cue::Rewind);
    }

    #[test]
    fn statuses_are_copied_to_those_around() {
        let foes = [NEAR, [12.0, 5.0, 0.0], [12.0, 30.0, 0.0]];
        let mut w = ready(&["spread"], &foes);
        press(&mut w);
        assert_eq!(now(&w).wait, 0.0, "상태가 없으면 쓰지 못한다");
        infect(&mut w, 0, Element::Fire);
        infect(&mut w, 0, Element::Cold);
        press(&mut w);
        let has = |i: usize| {
            let a = &w.enemies[i].afflict;
            a.has(Element::Fire) && a.has(Element::Cold)
        };
        assert!(has(0) && has(1) && !has(2));
        let links: Vec<_> = w.links().map(|l| l.2).collect();
        assert_eq!(links, [Element::Fire], "옮은 적마다 줄 하나");
    }

    #[test]
    fn a_running_skill_stays_on_the_screen_until_it_ends() {
        let mut w = ready(&["taunt"], &[NEAR]);
        let held = |w: &World| {
            let on = |c: &(Cue, When, [f32; 3])| c.1 == When::Held;
            w.cues().into_iter().find(on).map(|c| c.0)
        };
        assert_eq!(held(&w), None);
        press(&mut w);
        assert_eq!(held(&w), Some(Cue::Taunt));
        wait(&mut w, 8.0);
        assert_eq!(held(&w), None);
        // 켜 두는 것은 모두 무언가를 보인다 — 「환급」 은 총구에서 (World::coating)
        for s in SKILLS.iter().filter(|s| s.lasts && s.id != "refund") {
            assert!(s.look.is_some(), "{}", s.id);
        }
    }

    #[test]
    fn focus_needs_a_helper() {
        let mut w = ready(&["focus"], &[NEAR]);
        press(&mut w);
        assert!(!on(&w) && now(&w).wait == 0.0);
    }

    #[test]
    fn a_hacked_robot_fights_its_own() {
        let mut w = ready(&["hacking"], &[NEAR, [16.0, 3.0, 0.0]]);
        w.enemies[0].damage = 10;
        w.enemies[0].organic = true;
        press(&mut w);
        assert!(!w.enemies[0].turned(w.time), "기계만");
        w.enemies[0].organic = false;
        press(&mut w);
        assert!(w.enemies[0].turned(w.time));
        w.enemies[0].alert = true;
        wait(&mut w, 8.0);
        assert!(w.enemies[1].health < 400);
        assert_eq!(w.player.health, 100);
        wait(&mut w, 4.5);
        assert!(!w.enemies[0].turned(w.time));
    }

    #[test]
    fn bosses_are_only_slowed_by_hacking() {
        let mut w = ready(&["hacking"], &[NEAR]);
        w.enemies[0].max_health = 2000;
        w.enemies[0].health = 2000;
        press(&mut w);
        assert!(!w.enemies[0].turned(w.time));
        assert!(w.enemies[0].pace(w.time, 0.0) < 1.0);
    }
}
