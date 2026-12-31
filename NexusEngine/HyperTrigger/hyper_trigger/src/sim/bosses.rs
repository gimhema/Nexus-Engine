//! 보스전의 뼈대 — 단계와 공격이 도는 틀. **어떤 보스가 어떻게 싸우는지는 정하지 않는다**: 대륙과 던전마다
//! 컨셉이 잡히면 표 `<프로젝트>/tables/bosses.json` 에 적는다. 표에 없는 적은 지금처럼 보통 적의 방식으로 싸운다.
//!
//! ```text
//! 쉼(보통 사격과 걷기) → 예고(멈춰 서고 바닥에 표시) → 공격 → 빈틈(어디를 맞아도 약점) → 쉼 …
//!   체력이 다음 단계의 `below` 이하가 되면 하던 것을 끊고 → 전환 → 쉼
//! ```
//!
//! ```json
//! {"bosses": [{"model": "모델 이름", "phases": [
//!   {"rest": 3, "moves": [
//!     {"name": "이름", "act": "blast", "warn": 1, "open": 2, "near": 0, "far": 30, "clip": "동작 이름",
//!      "values": {"power": 2, "radius": 4}}]},
//!   {"below": 0.5, "shift": 1.5, "clip": "전환 동작", "say": "알림 글", "rest": 2, "moves": []}]}]}
//! ```
//!
//! | 더할 것 | 자리 |
//! |---|---|
//! | 보스, 단계, 공격의 차례와 수치 | 표만 |
//! | 새로운 방식의 공격 | [`ACTS`] 에 하나 — 이름, 값의 이름, 하는 일. 예고 · 빈틈 · 차례 · 끊기는 틀이 맡는다 |
//! | 동작 | 모델에 클립을 넣고 표의 `clip` 에 이름. 없으면 있는 동작으로 대신한다 |
//!
//! `power` 는 그 적의 한 발 피해에 곱한다 — 지역 레벨과 난이도가 저절로 따라온다.

use super::{Enemy, SoundEvent, World};
use nexus_core::{Vec2, Vec3};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::Arc;

/// 공격 하나가 가질 수 있는 값의 수.
const MOST: usize = 4;
type Values = [f32; MOST];

/// 공격의 방식.
#[derive(Debug)]
pub struct Act {
    /// 표의 `act`.
    pub id: &'static str,
    pub values: &'static [&'static str],
    /// 예고를 그릴 반경 (m). 0 이면 바닥에 그리지 않는다.
    area: fn(&Values) -> f32,
    /// 공격을 시작하는 순간 한 번.
    start: fn(&mut World, usize, &Values),
    /// 공격하는 동안 tick 마다 — 마지막 값은 지나간 비율 (0~1, 끝나는 tick 은 1).
    step: fn(&mut World, usize, &Values, f32),
}

const PLAIN: Act = Act {
    id: "",
    values: &[],
    area: |_| 0.0,
    start: |_, _, _| {},
    step: |_, _, _, _| {},
};

/// 지금 있는 방식 — 틀이 도는지 보이는 가장 단순한 둘. 보스의 컨셉이 정해지면 여기에 더한다.
pub static ACTS: &[Act] = &[
    // 예고한 자리가 터진다
    Act {
        id: "blast",
        values: &["power", "radius"],
        area: |v| v[1],
        start: |w, i, v| {
            let (at, damage) = (w.enemies[i].fight.mark, w.act_damage(i, v[0]));
            w.enemy_blast(i, at + Vec3::Z * 0.2, v[1], damage);
        },
        ..PLAIN
    },
    // 예고한 쪽으로 부채꼴 투사체 — `lasts` 동안 나눠 쏜다
    Act {
        id: "volley",
        values: &["power", "count", "speed", "fan"],
        step: |w, i, v, done| {
            let count = v[1].round().max(1.0) as u32;
            while w.enemies[i].fight.fired < ((count as f32 * done).ceil() as u32).min(count) {
                w.volley_shot(i, v, count);
            }
        },
        ..PLAIN
    },
];

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Move {
    name: String,
    act: String,
    /// 예고 · 공격 · 빈틈의 길이 (초).
    warn: f32,
    #[serde(default)]
    lasts: f32,
    #[serde(default)]
    open: f32,
    /// 쓸 수 있는 거리 (m).
    #[serde(default)]
    near: f32,
    #[serde(default = "far")]
    far: f32,
    #[serde(default)]
    clip: String,
    #[serde(default)]
    values: BTreeMap<String, f32>,
    /// `act` 와 `values` 를 푼 것.
    #[serde(skip)]
    kind: usize,
    #[serde(skip)]
    set: Values,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Phase {
    /// 체력이 이 비율 이하면 들어온다. 첫 단계는 1.
    #[serde(default = "full")]
    below: f32,
    /// 들어올 때 멈춰 서는 시간 (초)과 그 동작, 알림.
    #[serde(default)]
    shift: f32,
    #[serde(default)]
    clip: String,
    #[serde(default)]
    say: String,
    /// 공격과 공격 사이 (초) — 그동안은 보통 적처럼 싸운다.
    rest: f32,
    /// 차례로 돈다. 비었으면 이 단계는 보통 적과 같다.
    #[serde(default)]
    moves: Vec<Move>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    model: String,
    phases: Vec<Phase>,
}

fn far() -> f32 {
    60.0
}

fn full() -> f32 {
    1.0
}

/// 보스마다의 단계와 공격.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BossTable {
    bosses: Vec<Plan>,
}

impl BossTable {
    /// 표를 읽고 살핀다.
    ///
    /// # Errors
    /// 모양이 틀렸거나 값이 말이 안 되면.
    pub fn read(text: &str) -> Result<Self, String> {
        let mut table: Self = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let mut seen: Vec<String> = Vec::new();
        for b in &mut table.bosses {
            if b.model.is_empty() || seen.contains(&b.model) {
                return Err(format!("model '{}' — 비었거나 두 번 적힘", b.model));
            }
            b.settle().map_err(|e| format!("{}: {e}", b.model))?;
            seen.push(b.model.clone());
        }
        Ok(table)
    }

    fn of(&self, model: &str) -> Option<&Plan> {
        self.bosses.iter().find(|b| b.model == model)
    }
}

impl Plan {
    fn settle(&mut self) -> Result<(), String> {
        if self.phases.first().is_none_or(|p| p.below != 1.0) {
            return Err(String::from("첫 단계는 below 1 이어야 한다"));
        }
        if self.phases.windows(2).any(|w| w[1].below >= w[0].below) {
            return Err(String::from("below 는 단계마다 작아져야 한다"));
        }
        for p in &mut self.phases {
            if !(0.0..=60.0).contains(&p.shift) || !(0.1..=60.0).contains(&p.rest) {
                return Err(String::from("shift 는 0~60, rest 는 0.1~60초"));
            }
            for m in &mut p.moves {
                m.settle().map_err(|e| format!("{}: {e}", m.name))?;
            }
        }
        Ok(())
    }

    /// 체력에 맞는 단계 — 되돌아가지 않는다.
    fn phase(&self, health: f32, now: usize) -> usize {
        let to = self.phases.iter().rposition(|p| health <= p.below);
        to.unwrap_or(0).max(now)
    }
}

impl Move {
    fn settle(&mut self) -> Result<(), String> {
        self.kind = (ACTS.iter().position(|a| a.id == self.act))
            .ok_or_else(|| format!("없는 act '{}'", self.act))?;
        let names = ACTS[self.kind].values;
        if let Some(odd) = self.values.keys().find(|k| !names.contains(&k.as_str())) {
            return Err(format!("모르는 값 '{odd}'"));
        }
        for (slot, name) in self.set.iter_mut().zip(names) {
            *slot = (self.values.get(*name).copied())
                .filter(|v| (0.0..=1000.0).contains(v))
                .ok_or_else(|| format!("값 '{name}' 이 없거나 0~1000 밖"))?;
        }
        if [self.warn, self.lasts, self.open]
            .iter()
            .any(|t| !(0.0..=60.0).contains(t))
        {
            return Err(String::from("warn · lasts · open 은 0~60초"));
        }
        if self.near < 0.0 || self.near >= self.far {
            return Err(String::from("near 는 far 보다 작아야 한다"));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Stage {
    /// 아직 싸우지 않는다.
    #[default]
    Idle,
    Rest,
    Shift,
    Warn,
    Act,
    Open,
}

/// 싸움이 어디까지 왔나 — 적마다 하나.
#[derive(Clone, Debug, Default)]
pub struct Fight {
    phase: usize,
    stage: Stage,
    left: f32,
    /// 지금 하는 공격과 다음 차례.
    now: usize,
    next: usize,
    /// 예고한 자리 — 예고를 시작할 때 정하고 바꾸지 않는다. 그래야 보고 피한다.
    mark: Vec3,
    /// 동작을 시작하고 흐른 시간.
    played: f32,
    fired: u32,
}

impl Fight {
    fn go(&mut self, stage: Stage, left: f32) {
        // 예고와 공격은 한 동작으로 이어진다
        if stage != Stage::Act {
            self.played = 0.0;
        }
        self.stage = stage;
        self.left = left;
    }

    /// 틀이 몸을 쥐고 있나 — 걷지도, 보통 사격을 하지도 않는다.
    fn busy(&self) -> bool {
        !matches!(self.stage, Stage::Idle | Stage::Rest)
    }
}

/// 바닥에 그릴 예고.
#[derive(Clone, Copy, Debug)]
pub struct Warning {
    pub at: Vec3,
    pub radius: f32,
    /// 터지기까지 온 비율 (0~1).
    pub ready: f32,
}

impl World {
    /// 보스의 단계와 공격을 정한다.
    pub fn set_bosses(&mut self, table: BossTable) {
        self.bosses = Arc::new(table);
    }

    /// `i` 번 적의 싸움을 한 tick 돌린다. `true` 면 이번 tick 에는 걷지도 쏘지도 않는다.
    pub(super) fn step_boss(&mut self, i: usize, dt: f32, prey: Vec3, dist: f32) -> bool {
        let table = Arc::clone(&self.bosses);
        let Some(plan) = table.of(&self.enemies[i].model) else {
            return false;
        };
        let (now, wounds) = (self.time, self.perks.wounds);
        let e = &mut self.enemies[i];
        if !e.alert {
            e.fight.stage = Stage::Idle;
            return false;
        }
        // 기절하면 멈추고, 느려지면 함께 느려진다
        let dt = dt * e.pace(now, wounds);
        let to = plan.phase(e.health_ratio(), e.fight.phase);
        let phase = &plan.phases[to];
        if to != e.fight.phase {
            e.fight.phase = to;
            e.fight.next = 0;
            e.fight.go(Stage::Shift, phase.shift);
            let eye = e.eye();
            if !phase.say.is_empty() {
                self.say(phase.say.clone());
            }
            // 전용 소리가 올 때까지 (RESOURCE_REQUIREMENTS S-22)
            self.sound_at(SoundEvent::EnemyAlert, eye);
            return true;
        }
        e.fight.left -= dt;
        e.fight.played += dt;
        let over = e.fight.left <= 0.0;
        match e.fight.stage {
            Stage::Idle => e.fight.go(Stage::Rest, phase.rest),
            Stage::Rest if over && e.sees_player => {
                let n = phase.moves.len();
                let ready = (0..n)
                    .map(|k| (e.fight.next + k) % n)
                    .find(|&k| (phase.moves[k].near..=phase.moves[k].far).contains(&dist));
                if let Some(k) = ready {
                    let eye = e.eye();
                    let floor = self.ground_below(prey + Vec3::Z * 0.5, 30.0);
                    let f = &mut self.enemies[i].fight;
                    f.now = k;
                    f.next = (k + 1) % n;
                    f.mark = prey.with_z(floor.unwrap_or(prey.z));
                    f.go(Stage::Warn, phase.moves[k].warn);
                    self.sound_at(SoundEvent::EnemyAlert, eye);
                }
            }
            Stage::Rest => {}
            Stage::Shift | Stage::Open if over => e.fight.go(Stage::Rest, phase.rest),
            Stage::Shift | Stage::Open => {}
            Stage::Warn if over => {
                let m = &phase.moves[e.fight.now];
                e.fight.go(Stage::Act, m.lasts);
                e.fight.fired = 0;
                e.shot_at = now;
                (ACTS[m.kind].start)(self, i, &m.set);
            }
            Stage::Warn => {}
            Stage::Act => {
                let m = &phase.moves[e.fight.now];
                let done = if over {
                    1.0
                } else {
                    1.0 - e.fight.left / m.lasts
                };
                (ACTS[m.kind].step)(self, i, &m.set, done);
                let e = &mut self.enemies[i];
                if over && m.open > 0.0 {
                    e.afflict.bare_until = e.afflict.bare_until.max(now + m.open);
                    e.fight.go(Stage::Open, m.open);
                } else if over {
                    e.fight.go(Stage::Rest, phase.rest);
                }
            }
        }
        self.enemies[i].fight.busy()
    }

    /// 예고하고 있는 자리들.
    pub fn warnings(&self) -> impl Iterator<Item = Warning> + '_ {
        self.enemies.iter().filter_map(|e| {
            let m = self.doing(e)?;
            let radius = (ACTS[m.kind].area)(&m.set);
            let shown = e.alive() && e.fight.stage == Stage::Warn && radius > 0.0;
            shown.then(|| Warning {
                at: e.fight.mark,
                radius,
                ready: 1.0 - (e.fight.left / m.warn.max(1e-3)).clamp(0.0, 1.0),
            })
        })
    }

    /// 틀이 시키는 동작 — 클립 이름과 흐른 시간. 이름이 비었으면 `None`.
    #[must_use]
    pub fn boss_clip(&self, i: usize) -> Option<(&str, f32)> {
        let e = &self.enemies[i];
        let clip = match e.fight.stage {
            Stage::Shift => &self.phase_of(e)?.clip,
            Stage::Warn | Stage::Act => &self.doing(e)?.clip,
            Stage::Idle | Stage::Rest | Stage::Open => return None,
        };
        (!clip.is_empty()).then_some((clip.as_str(), e.fight.played))
    }

    fn phase_of(&self, e: &Enemy) -> Option<&Phase> {
        self.bosses.of(&e.model)?.phases.get(e.fight.phase)
    }

    /// 예고하거나 하고 있는 공격.
    fn doing(&self, e: &Enemy) -> Option<&Move> {
        let on = matches!(e.fight.stage, Stage::Warn | Stage::Act);
        self.phase_of(e)?.moves.get(e.fight.now).filter(|_| on)
    }

    // ── 공격의 재료 ──

    /// 그 적의 한 발 피해의 몇 배.
    fn act_damage(&self, i: usize, power: f32) -> u32 {
        (self.enemies[i].might(self.perks.wounds) as f32 * power).round() as u32
    }

    fn volley_shot(&mut self, i: usize, v: &Values, count: u32) {
        let damage = self.act_damage(i, v[0]);
        let e = &mut self.enemies[i];
        let n = e.fight.fired;
        e.fight.fired += 1;
        let mut shot = e.shot.clone();
        shot.speed = v[2].max(1.0);
        let (eye, muzzle, range) = (e.eye(), e.muzzle(), e.attack_range * 2.0);
        let dir = super::shots::aim_at(eye, e.fight.mark + Vec3::Z, &shot);
        let turn = if count > 1 {
            (n as f32 / (count - 1) as f32 - 0.5) * v[3].to_radians()
        } else {
            0.0
        };
        let flat = Vec2::from_angle(turn).rotate(dir.truncate());
        let dir = flat.extend(dir.z);
        self.launch((eye, muzzle), dir, &shot, (damage, range), Some(i), None);
        let kind = super::sound::EnemyFireKind::Boss;
        self.sound_at(SoundEvent::EnemyFire(kind), eye);
    }
}

#[cfg(test)]
mod tests {
    use super::super::firepower::tests::{run, world};
    use super::super::perks::Perks;
    use super::super::shots::ImpactKind;
    use super::super::{Controls, State};
    use super::*;

    const TABLE: &str = r#"{"bosses":[{"model":"b","phases":[
        {"rest":1,"moves":[
            {"name":"터뜨리기","act":"blast","warn":1,"open":1,"clip":"slam","values":{"power":2,"radius":3}},
            {"name":"뿌리기","act":"volley","warn":0.5,"lasts":0.5,
             "values":{"power":1,"count":5,"speed":20,"fan":40}}]},
        {"below":0.5,"shift":1,"clip":"roar","say":"둘째 단계","rest":1}]}]}"#;

    fn boss() -> World {
        let mut w = world(Perks::default(), &[[12.0, 0.0, 0.0]]);
        w.set_bosses(BossTable::read(TABLE).unwrap());
        let e = &mut w.enemies[0];
        e.model = String::from("b");
        e.alert = true;
        e.damage = 10;
        e.fire_rate = 0.001;
        e.cooldown = 1000.0;
        w
    }

    fn until(w: &mut World, stage: Stage) {
        for _ in 0..600 {
            if w.enemies[0].fight.stage == stage {
                return;
            }
            run(w, 1, Controls::default());
        }
        panic!("{stage:?} 에 오지 않는다 — {:?}", w.enemies[0].fight);
    }

    fn blasts(w: &World) -> usize {
        let blast = |k| matches!(k, ImpactKind::Blast(_));
        w.impacts.iter().filter(|i| blast(i.kind)).count()
    }

    #[test]
    fn a_move_is_warned_then_lands_where_it_was_warned_and_leaves_an_opening() {
        let mut w = boss();
        until(&mut w, Stage::Warn);
        let from = w.enemies[0].pos;
        let shown = w.warnings().next().unwrap();
        assert!(shown.radius == 3.0 && shown.at.distance(w.player.pos) < 0.1);
        assert_eq!(w.boss_clip(0).unwrap().0, "slam");
        // 예고를 보고 비키면 맞지 않는다
        w.player.pos.y += 8.0;
        w.player.prev_pos = w.player.pos;
        run(&mut w, 30, Controls::default());
        assert!(w.warnings().next().unwrap().ready > 0.4);
        assert_eq!(blasts(&w), 0);
        until(&mut w, Stage::Open);
        assert_eq!((blasts(&w), w.player.health), (1, 100));
        assert!(w.time < w.enemies[0].afflict.bare_until);
        assert!(w.warnings().next().is_none());
        assert!(w.enemies[0].pos.distance(from) < 0.05, "그동안 서 있는다");
    }

    #[test]
    fn standing_in_the_warning_hurts() {
        let mut w = boss();
        until(&mut w, Stage::Open);
        assert_eq!(w.player.health, 80, "한 발 10 의 두 배");
    }

    #[test]
    fn moves_take_turns_and_only_within_reach() {
        let mut w = boss();
        until(&mut w, Stage::Open);
        until(&mut w, Stage::Warn);
        assert_eq!(w.enemies[0].fight.now, 1);
        until(&mut w, Stage::Act);
        assert!(w.enemies[0].fight.fired <= 1, "나눠 쏜다");
        until(&mut w, Stage::Rest);
        assert_eq!(w.enemies[0].fight.fired, 5);
        until(&mut w, Stage::Warn);
        assert_eq!(w.enemies[0].fight.now, 0, "처음으로 돌아온다");

        let mut w = boss();
        let near = TABLE.replace(r#""warn":1,"open""#, r#""far":5,"warn":1,"open""#);
        w.set_bosses(BossTable::read(&near).unwrap());
        until(&mut w, Stage::Warn);
        assert_eq!(w.enemies[0].fight.now, 1, "닿지 않는 것은 건너뛴다");
    }

    #[test]
    fn losing_health_breaks_the_move_and_never_goes_back() {
        let mut w = boss();
        until(&mut w, Stage::Warn);
        let e = &mut w.enemies[0];
        e.health = e.max_health / 2;
        run(&mut w, 1, Controls::default());
        assert_eq!(w.enemies[0].fight.stage, Stage::Shift);
        assert_eq!(w.boss_clip(0).unwrap().0, "roar");
        assert!(w.log.iter().any(|l| l.text == "둘째 단계"));
        w.enemies[0].health = w.enemies[0].max_health;
        run(&mut w, 300, Controls::default());
        let f = &w.enemies[0].fight;
        assert_eq!((f.phase, f.stage, blasts(&w)), (1, Stage::Rest, 0));
    }

    #[test]
    fn an_enemy_that_is_not_in_the_table_fights_as_before() {
        let fight = |table: &str| {
            let mut w = world(Perks::default(), &[[12.0, 0.0, 0.0]]);
            w.set_bosses(BossTable::read(table).unwrap());
            w.enemies[0].alert = true;
            run(&mut w, 600, Controls::default());
            assert_eq!(w.state, State::Playing);
            (w.player.health, w.enemies[0].pos, w.rng)
        };
        assert_eq!(fight(r#"{"bosses":[]}"#), fight(TABLE));
    }

    #[test]
    fn a_wrong_table_says_what_is_wrong() {
        for (from, to, want) in [
            ("\"blast\"", "\"없는것\"", "없는 act"),
            ("\"radius\":3", "\"radios\":3", "모르는 값"),
            (",\"radius\":3", "", "'radius'"),
            ("\"below\":0.5", "\"below\":1", "작아져야"),
            ("\"warn\":0.5", "\"warn\":-1", "0~60초"),
            ("\"rest\":1,\"moves\"", "\"rset\":1,\"moves\"", "rset"),
        ] {
            assert!(TABLE.contains(from), "{from}");
            let e = BossTable::read(&TABLE.replacen(from, to, 1)).unwrap_err();
            assert!(e.contains(want), "{want}: {e}");
        }
    }

    #[test]
    fn the_sample_table_reads() {
        let text = include_str!("../../../projects/frontier/tables/bosses.json");
        BossTable::read(text).unwrap();
    }
}
