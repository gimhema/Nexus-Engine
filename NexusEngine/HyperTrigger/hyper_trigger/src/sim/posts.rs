//! 땅에 편 함선 모듈 — 내구도, 고장, 습격, 수비 포탑. 무엇을 어디에 펴는지는 `nest.rs`, 여기는 싸움만 안다.
//!
//! | | |
//! |---|---|
//! | 표적 | 습격대는 정한 모듈로 간다. 플레이어가 쏘거나 가까이 오면 한동안 플레이어를 노린다. 포탑에 맞은 적은 그 포탑을 노린다 |
//! | 피해 | 적의 총·투사체·폭발·근접이 모두 듣는다. 플레이어의 탄은 듣지 않는다 |
//! | 회복 | 한동안 맞지 않으면 저절로 찬다. 다 닳으면 **고장** — 자원을 들여 고쳐야 한다 (`nest.rs`) |
//! | 설치물 | 내가 세운 간이포탑과 트랩도 같은 목록에 선다 ([`Post::gadget`], `sim/tools.rs`). 습격대는 노리지 않고, 부서지면 사라진다 |
//! | 습격 | 플레이어가 그 맵에 있을 때만. 가까운 거점보다 한 레벨 낮다. 다 쓰러뜨리면 끝난다 |

use nexus_core::{Vec2, Vec3};

use super::element::{Hit, Source};
use super::paths::Goal;
use super::shots::ImpactKind;
use super::tools::{Gadget, MINI_EYE};
use super::{Aabb, Enemy, SoundEvent, TRACER_LIFE, Tracer, World, next_f32, place};
use crate::spec::EnemySpec;

/// 이만큼 맞지 않으면 저절로 찬다 (초) 와 그 빠르기 (초당 비율).
const MEND_AFTER: f32 = 15.0;
const MEND: f32 = 0.05;
/// 경보를 다시 울리기까지 (초).
const ALARM_GAP: f32 = 12.0;
/// 맞은 뒤 이만큼 화면에 경보를 띄운다 (초).
pub const ALARM_SHOW: f32 = 5.0;
/// 플레이어에게 맞은 적이 플레이어만 노리는 시간 (초).
pub(super) const ANGRY: f32 = 6.0;
/// 모듈로 가던 적이 플레이어에게 눈을 돌리는 거리 (m).
const NOTICE: f32 = 12.0;
/// 습격대가 나타나는 거리 (m).
const RAID_NEAR: f32 = 36.0;
const RAID_FAR: f32 = 54.0;
/// 플레이어에게 이보다 가까이서는 나타나지 않는다 (m).
const RAID_CLEAR: f32 = 32.0;

/// 포탑 — 사거리 (m), 한 발의 피해, 초당 발수, 명중률.
const TURRET_RANGE: f32 = 28.0;
const TURRET_DAMAGE: f32 = 7.0;
const TURRET_RATE: f32 = 3.0;
const TURRET_HIT: f32 = 0.85;
/// 총열의 높이 (m).
pub const TURRET_EYE: f32 = 1.16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PostKind {
    Harvester,
    Warp,
    Turret,
    /// 도구로 세운 것 — `sim/tools.rs`.
    Gadget,
}

/// 포탑이 겨누는 것.
#[derive(Clone, Copy, Debug, Default)]
pub struct Turret {
    pub yaw: f32,
    pub pitch: f32,
    pub fired_at: f32,
    cooldown: f32,
    look: f32,
    target: Option<usize>,
}

/// 편 모듈 하나.
#[derive(Clone, Debug)]
pub struct Post {
    /// 자리 이름 (`nest.rs` 의 자리 id).
    pub id: String,
    pub name: String,
    pub kind: PostKind,
    pub pos: Vec3,
    pub health: f32,
    pub max: f32,
    pub broken: bool,
    /// 마지막으로 맞은 시각.
    pub hit_at: f32,
    /// 펼치기 시작한 시각 — 다 펼쳐질 때까지 포탑은 쏘지 않는다.
    pub deployed_at: f32,
    alarm_at: f32,
    pub turret: Turret,
    /// 도구로 세운 것의 성질.
    pub gadget: Option<Gadget>,
}

impl Post {
    #[must_use]
    pub fn new(id: &str, name: &str, kind: PostKind, pos: Vec3, yaw: f32, max: f32) -> Self {
        Self {
            id: id.to_owned(),
            name: name.to_owned(),
            kind,
            pos,
            health: max,
            max,
            broken: false,
            hit_at: f32::NEG_INFINITY,
            deployed_at: 0.0,
            alarm_at: f32::NEG_INFINITY,
            turret: Turret {
                yaw,
                fired_at: f32::NEG_INFINITY,
                ..Turret::default()
            },
            gadget: None,
        }
    }

    #[must_use]
    pub fn ratio(&self) -> f32 {
        self.health / self.max.max(1.0)
    }

    #[must_use]
    pub fn muzzle(&self) -> Vec3 {
        let eye = if self.mine() { MINI_EYE } else { TURRET_EYE };
        self.pos + Vec3::Z * eye
    }
}

/// 펼치는 데 걸리는 시간 (초) — 모델의 `deploy` 클립과 같다.
pub const DEPLOY_TIME: f32 = 1.2;

/// 거두는 중인 모듈 — 모습만 남아 접힌다.
#[derive(Clone, Debug)]
pub struct Packing {
    pub model: String,
    pub pos: Vec3,
    pub yaw: f32,
    pub at: f32,
}

/// 습격 계획 — 앱이 표에서 만들어 준다.
#[derive(Clone, Debug, Default)]
pub struct Raids {
    /// 첫 습격까지, 그다음 습격까지 (초, 가장 짧게·길게).
    pub first: f32,
    pub every: (f32, f32),
    /// 습격대들 — 그중 하나가 온다.
    pub waves: Vec<Vec<EnemySpec>>,
}

/// 습격의 진행.
#[derive(Debug, Default)]
pub(super) struct RaidState {
    /// 다음 습격까지 남은 시간. 노릴 모듈이 있을 때만 준다.
    left: Option<f32>,
    /// 습격대의 `enemies` 자리들.
    members: Vec<usize>,
    pub on: bool,
}

impl World {
    /// 모듈의 판정 상자 — 모델을 읽었으면 그 상자, 아니면 어림. 막는 상자보다 조금 커서 겉면이 보인다.
    #[must_use]
    pub fn post_box(&self, k: usize) -> Aabb {
        let p = &self.posts[k];
        if let Some(b) = p.gadget_box() {
            return b;
        }
        let prop = self
            .props
            .iter()
            .find(|q| q.fixture && q.solid && q.pos.distance_squared(p.pos) < 1e-4);
        prop.and_then(|q| q.body)
            .unwrap_or_else(|| Aabb::body(p.pos, 0.8, 1.6))
            .grown(0.08)
    }

    /// 편 모듈을 바꾼다 — 그대로 있는 모듈의 내구도와 경보는 이어진다.
    pub fn set_posts(&mut self, mut posts: Vec<Post>) {
        for p in &mut posts {
            let same = |o: &&Post| o.id == p.id && o.kind == p.kind;
            p.deployed_at = self
                .posts
                .iter()
                .find(same)
                .map_or(self.time, |o| o.deployed_at);
            if let Some(old) = self
                .posts
                .iter()
                .find(|o| o.id == p.id && o.kind == p.kind && o.broken == p.broken)
            {
                p.health = old.health;
                p.hit_at = old.hit_at;
                p.alarm_at = old.alarm_at;
                p.turret = old.turret;
            }
            if p.broken {
                p.health = 0.0;
            }
        }
        // 세워 둔 설치물은 그대로
        posts.extend(self.posts.drain(..).filter(Post::mine));
        self.posts = posts;
    }

    /// `id` 자리의 모듈을 접기 시작한다 — 거두기 직전에 부른다.
    pub fn pack(&mut self, id: &str) {
        let Some(p) = self.posts.iter().find(|p| p.id == id) else {
            return;
        };
        let body = |q: &&super::Prop| q.fixture && q.solid && q.pos.distance_squared(p.pos) < 1e-4;
        if let Some(q) = self.props.iter().find(body) {
            self.packing.push(Packing {
                model: q.model.clone(),
                pos: q.pos,
                yaw: q.yaw,
                at: self.time,
            });
        }
    }

    /// 지금 공격받는 모듈 — 가장 최근에 맞은 것.
    #[must_use]
    pub fn alarm(&self) -> Option<&Post> {
        self.posts
            .iter()
            .filter(|p| !p.broken && !p.mine() && self.time - p.hit_at < ALARM_SHOW)
            .max_by(|a, b| a.hit_at.total_cmp(&b.hit_at))
    }

    /// `i` 번 적이 지금 노리는 것.
    pub(super) fn quarry(&mut self, i: usize) -> Goal {
        let now = self.time;
        let e = &self.enemies[i];
        let Some(mark) = &e.mark else {
            return Goal::Player;
        };
        let k = self.posts.iter().position(|p| p.id == *mark && !p.broken);
        let k = k.or_else(|| {
            // 노리던 것이 고장 났다 — 습격대는 가까운 다른 모듈로
            let near = |p: &super::posts::Post| p.pos.distance(e.pos);
            (0..self.posts.len())
                .filter(|k| e.raider && !self.posts[*k].broken && !self.posts[*k].mine())
                .min_by(|a, b| near(&self.posts[*a]).total_cmp(&near(&self.posts[*b])))
        });
        self.enemies[i].mark = k.map(|k| self.posts[k].id.clone());
        let e = &self.enemies[i];
        let close = e.pos.distance(self.player.pos) < NOTICE;
        match k {
            Some(k) if now >= e.angry && !close => Goal::Post(k),
            _ => Goal::Player,
        }
    }

    /// 모듈이 맞았다.
    pub(super) fn hurt_post(&mut self, k: usize, damage: f32) {
        let now = self.time;
        let Some(p) = self.posts.get_mut(k).filter(|p| !p.broken) else {
            return;
        };
        p.health -= damage;
        p.hit_at = now;
        let (at, name, down) = (p.pos + Vec3::Z, p.name.clone(), p.health <= 0.0);
        let mine = p.mine();
        let ring = now - p.alarm_at > ALARM_GAP && !mine;
        if ring || down {
            p.alarm_at = now;
        }
        if down {
            p.health = 0.0;
            p.broken = true;
            let id = p.id.clone();
            if mine {
                self.say(format!("{name} 파괴됨"));
                self.salvage(k);
            } else {
                self.broke.push(id);
                self.say(format!("{name} 고장"));
            }
            self.add_impact(at, Vec3::Z, ImpactKind::Blast(2.0));
            self.sound_at(SoundEvent::Nest("module_broken"), at);
        } else {
            self.sound_at(SoundEvent::Nest("module_hit"), at);
            if ring {
                self.say(format!("{name} 공격받는 중"));
                self.sound(SoundEvent::Nest("module_alarm"));
            }
        }
    }

    /// `at` 에 닿은 적의 탄이 모듈에 맞은 것인가.
    pub(super) fn post_at(&self, at: Vec3) -> Option<usize> {
        (0..self.posts.len()).find(|k| {
            let b = self.post_box(*k).grown(0.15);
            at.cmpge(b.min).all() && at.cmple(b.max).all()
        })
    }

    /// 한 tick 의 모듈 — 회복, 포탑, 습격.
    pub(super) fn step_posts(&mut self, dt: f32) {
        let now = self.time;
        self.packing.retain(|p| now - p.at < DEPLOY_TIME);
        for p in &mut self.posts {
            if !p.broken && !p.mine() && now - p.hit_at > MEND_AFTER {
                p.health = (p.health + p.max * MEND * dt).min(p.max);
            }
        }
        for k in 0..self.posts.len() {
            let p = &self.posts[k];
            if p.broken {
                continue;
            }
            if p.gadget.is_some_and(|g| g.device.trap()) {
                self.step_trap(k);
            } else if matches!(p.kind, PostKind::Turret | PostKind::Gadget)
                && now - self.posts[k].deployed_at >= DEPLOY_TIME
            {
                self.step_turret(k, dt);
            }
        }
        self.step_raid(dt);
    }

    fn step_turret(&mut self, k: usize, dt: f32) {
        let from = self.posts[k].muzzle();
        let arms = self.posts[k].gadget.map(|g| g.device.arms());
        let (range, rate) = arms
            .as_ref()
            .map_or((TURRET_RANGE, TURRET_RATE), |a| (a.range, a.rate));
        let t = &mut self.posts[k].turret;
        t.cooldown -= dt;
        t.look -= dt;
        if t.look <= 0.0 {
            t.look = 0.25;
            let mut near: Vec<(f32, usize)> = self
                .enemies
                .iter()
                .enumerate()
                .filter(|(_, e)| e.alive() && !e.turned(self.time))
                .map(|(i, e)| (e.pos.distance(from), i))
                .filter(|(d, _)| *d <= range)
                .collect();
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            let seen = near
                .into_iter()
                .map(|(_, i)| i)
                .find(|i| self.turret_sees(k, self.enemies[*i].bounds().center()));
            let t = &mut self.posts[k].turret;
            let spotted = seen.is_some() && t.target.is_none();
            t.target = seen;
            if spotted {
                self.sound_at(SoundEvent::Nest("turret_spot"), from);
            }
        }
        let Some(i) = self.posts[k].turret.target else {
            return;
        };
        let Some(e) = self.enemies.get(i).filter(|e| e.alive()) else {
            self.posts[k].turret.look = 0.0;
            return;
        };
        let to = e.bounds().center();
        let d = to - from;
        let t = &mut self.posts[k].turret;
        // 천천히 돌아간다 — 겨눈 뒤에 쏜다
        let want = d.y.atan2(d.x);
        let off = (want - t.yaw).sin().atan2((want - t.yaw).cos());
        t.yaw += off.clamp(-4.0 * dt, 4.0 * dt);
        t.pitch = d.z.atan2(d.truncate().length()).clamp(-0.4, 1.1);
        if off.abs() > 0.2 || t.cooldown > 0.0 {
            return;
        }
        self.posts[k].turret.cooldown = 1.0 / rate;
        self.posts[k].turret.fired_at = self.time;
        if arms.is_some() {
            self.gadget_shot(k, i);
            return;
        }
        let hit = next_f32(&mut self.rng) < TURRET_HIT;
        let miss = Vec3::new(
            next_f32(&mut self.rng) - 0.5,
            next_f32(&mut self.rng) - 0.5,
            next_f32(&mut self.rng) - 0.2,
        ) * 1.8;
        let end = if hit { to } else { to + miss };
        self.tracers.push(Tracer {
            from: from + d.normalize_or(Vec3::X) * 1.12,
            to: end,
            life: TRACER_LIFE,
            mine: false,
            color: [0.45, 0.95, 1.0],
            shooter: None,
        });
        self.sound_at(SoundEvent::Nest("turret_fire"), from);
        if hit {
            let kind = self.strike(
                i,
                Hit {
                    damage: TURRET_DAMAGE,
                    from,
                    head: false,
                    source: Source::Turret,
                },
            );
            self.add_impact(end, -d.normalize_or(Vec3::X), kind);
            let id = self.posts[k].id.clone();
            self.enemies[i].mark.get_or_insert(id);
        }
    }

    /// 포탑에서 `to` 가 보이는가 — 제 몸은 가리지 않는다.
    fn turret_sees(&self, k: usize, to: Vec3) -> bool {
        let from = self.posts[k].muzzle();
        let d = to - from;
        let own = self.post_box(k);
        // 제 상자 밖으로 나간 데서부터 본다
        let start = if own.max.z > from.z && !self.posts[k].mine() {
            from + d.normalize_or(Vec3::X) * 1.4
        } else {
            from
        };
        self.clear_line(start, to)
    }

    fn step_raid(&mut self, dt: f32) {
        let Some(plan) = &self.place.raids else {
            return;
        };
        if plan.waves.is_empty() {
            return;
        }
        let targets: Vec<usize> = (0..self.posts.len())
            .filter(|k| !self.posts[*k].broken && !self.posts[*k].mine())
            .collect();
        if self.raid.on {
            let far = |e: &Enemy| e.pos.distance(self.player.pos) > place::SLEEP_RANGE;
            let raiders: Vec<&Enemy> = (self.raid.members.iter())
                .filter_map(|i| self.enemies.get(*i))
                .filter(|e| e.alive())
                .collect();
            let left = raiders.len();
            // 노릴 것도 없고 플레이어도 멀면 물러간다
            let gone = left > 0 && targets.is_empty() && raiders.into_iter().all(far);
            if gone {
                for i in self.raid.members.clone() {
                    let e = &mut self.enemies[i];
                    e.health = 0;
                    e.died_at.get_or_insert(f32::NEG_INFINITY);
                }
            }
            if left == 0 || gone {
                let (lo, hi) = self.place.raids.as_ref().map_or((0.0, 0.0), |p| p.every);
                let wait = lo + (hi - lo) * next_f32(&mut self.rng);
                self.raid.on = false;
                self.raid.left = Some(wait);
                if left == 0 {
                    self.say(String::from("습격을 막아 냈다"));
                    self.sound(SoundEvent::CampClear);
                }
            }
            return;
        }
        if targets.is_empty() {
            return;
        }
        // 지역 이벤트와 겹치지 않게 기다린다
        if self.incident.is_some() {
            return;
        }
        let first = plan.first;
        let left = self.raid.left.get_or_insert(first);
        *left -= dt;
        if *left > 0.0 {
            return;
        }
        let k = targets[(next_f32(&mut self.rng) * targets.len() as f32) as usize % targets.len()];
        let n = plan.waves.len();
        let wave = plan.waves[(next_f32(&mut self.rng) * n as f32) as usize % n].clone();
        if !self.start_raid(k, &wave) {
            self.raid.left = Some(15.0); // 설 자리를 못 찾았다 — 조금 뒤에 다시
        }
    }

    /// `k` 번 모듈로 습격대를 보낸다. 나타날 자리가 없으면 `false`.
    pub(super) fn start_raid(&mut self, k: usize, wave: &[EnemySpec]) -> bool {
        let (goal, name, id) = {
            let p = &self.posts[k];
            (p.pos, p.name.clone(), p.id.clone())
        };
        let Some(center) = self.raid_spot(goal) else {
            return false;
        };
        let nearest = |c: &&place::Camp| c.pos.distance(goal);
        let level = self
            .place
            .camps
            .iter()
            .min_by(|a, b| nearest(a).total_cmp(&nearest(b)))
            .map_or(1, |c| c.level.saturating_sub(1).max(1));
        self.raid.members.clear();
        let now = self.time;
        for (n, spec) in wave.iter().enumerate() {
            let side = Vec2::from_angle(n as f32 * 2.4) * (1.6 * (n as f32).sqrt());
            let at = self.open_floor(center + side).unwrap_or_else(|| {
                let z = self.open_floor(center).map_or(goal.z, |p| p.z);
                center.extend(z)
            });
            let mut e = Enemy::new(spec, self.fresh.len() + n);
            e.set_level(level);
            e.harden(self.challenge.health, self.challenge.damage);
            e.pos = at;
            e.prev_pos = at;
            e.alert = true;
            e.alerted_at = now;
            e.raider = true;
            e.mark = Some(id.clone());
            let slot = self.guest_slot(e);
            self.raid.members.push(slot);
        }
        self.raid.on = true;
        self.say(format!("습격 · {name} 쪽으로 적 {}", wave.len()));
        self.sound(SoundEvent::Nest("module_alarm"));
        true
    }

    /// 창 없이 확인용 — 표의 `wave` 번 습격대를 `k` 번 모듈로 바로 보낸다.
    pub fn raid_for_check(&mut self, k: usize, wave: usize) {
        let wave = self.place.raids.as_ref().and_then(|r| r.waves.get(wave));
        if let Some(wave) = wave.cloned().filter(|_| k < self.posts.len()) {
            self.start_raid(k, &wave);
        }
    }

    /// 습격대가 나타날 자리 — 모듈에서 떨어지고, 플레이어 눈앞이 아닌 트인 땅.
    fn raid_spot(&mut self, goal: Vec3) -> Option<Vec2> {
        let turn = next_f32(&mut self.rng) * std::f32::consts::TAU;
        for n in 0..32 {
            let far = RAID_NEAR + (RAID_FAR - RAID_NEAR) * next_f32(&mut self.rng);
            let at = goal.truncate() + Vec2::from_angle(turn + n as f32 * 2.4) * far;
            let Some(p) = self.open_floor(at) else {
                continue;
            };
            let away = p.distance(self.player.pos);
            let seen = away < 70.0 && self.clear_line(self.player.eye(), p + Vec3::Z * 1.2);
            // 거점 한가운데에서 나타나지 않는다
            let camp = self.place.camps.iter().any(|c| c.pos.distance(p) < 24.0);
            // 끝까지 못 찾으면 보이는 곳이라도 (멀기만 하면) 괜찮다
            if away > RAID_CLEAR && !camp && (!seen || n >= 20) {
                return Some(at);
            }
        }
        None
    }

    /// 서 있을 수 있는 평평한 땅.
    pub(super) fn open_floor(&self, at: Vec2) -> Option<Vec3> {
        let half = self.place.half? - Vec2::splat(4.0);
        if at.abs().cmpgt(half).any() {
            return None;
        }
        let terrain = self.place.terrain.as_ref()?;
        let z = terrain.height_at(at.x, at.y)?;
        let flat = terrain.normal_at(at.x, at.y).is_none_or(|n| n.z > 0.85);
        let p = at.extend(z + 0.05);
        let body = Aabb::body(p + Vec3::Z * 0.1, 0.9, 2.4);
        (flat && !self.blocks.iter().any(|b| b.overlaps(&body))).then_some(p)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Controls, State};
    use super::*;
    use crate::spec::GameSpec;
    use std::sync::Arc;

    const DT: f32 = 1.0 / 60.0;

    /// 평평한 200m 맵, 플레이어는 멀리. 모듈 하나가 한가운데.
    fn field(kind: PostKind, max: f32) -> World {
        let mut spec = GameSpec::starter();
        spec.blocks.clear();
        spec.props.clear();
        spec.enemies.clear();
        spec.player.spawn = [-80.0, 0.0, 0.0];
        let t = nexus_world::TerrainSpec {
            cell: 2.0,
            min_height: -20.0,
            max_height: 60.0,
            ..nexus_world::TerrainSpec::default()
        };
        let place = place::Place {
            terrain: Some(Arc::new(nexus_world::TerrainData::flat(
                [200.0, 200.0],
                &t,
                0.0,
            ))),
            half: Some(Vec2::splat(100.0)),
            open: true,
            ..place::Place::default()
        };
        let mut w = World::from_spec(&spec, 3).with_place(place);
        w.set_posts(vec![Post::new("a", "채취기", kind, Vec3::ZERO, 0.0, max)]);
        w
    }

    fn raider() -> EnemySpec {
        EnemySpec {
            speed: 5.0,
            damage: 10,
            fire_rate: 2.0,
            accuracy: 1.0,
            health: 60,
            ..GameSpec::starter().enemies[0].clone()
        }
    }

    fn run(w: &mut World, seconds: f32) {
        for _ in 0..(seconds * 60.0) as usize {
            w.step(DT, &Controls::default());
        }
    }

    #[test]
    fn a_raid_marches_to_the_module_and_breaks_it() {
        let mut w = field(PostKind::Harvester, 60.0);
        w.place.raids = Some(Raids {
            first: 5.0,
            every: (30.0, 30.0),
            waves: vec![vec![raider(), raider()]],
        });
        run(&mut w, 4.0);
        assert!(w.enemies.is_empty());
        run(&mut w, 2.0);
        assert_eq!((w.enemies_left(), w.raid.on), (2, true));
        assert!(w.enemies.iter().all(|e| e.pos.truncate().length() > 20.0));
        for _ in 0..60 * 40 {
            if w.posts[0].broken {
                break;
            }
            w.step(DT, &Controls::default());
        }
        assert!(w.posts[0].broken, "{}", w.posts[0].health);
        assert_eq!(w.broke, ["a"]);
        assert_eq!(w.player.health, w.player.max_health);
        assert_eq!(w.state, State::Playing);
        // 다 쓰러뜨리면 끝나고, 다음 습격대는 같은 자리를 다시 쓴다
        for i in 0..2 {
            w.hurt_enemy(i, 100_000, Vec3::ZERO);
        }
        run(&mut w, 0.1);
        assert!(!w.raid.on);
        run(&mut w, 40.0);
        assert!(!w.raid.on, "노릴 모듈이 없으면 오지 않는다");
        w.posts[0].broken = false;
        w.posts[0].health = 60.0;
        run(&mut w, 32.0);
        assert_eq!((w.enemies.len(), w.enemies_left()), (2, 2));
    }

    #[test]
    fn shooting_a_raider_turns_it_on_the_player_for_a_while() {
        let mut w = field(PostKind::Harvester, 9000.0);
        assert!(w.start_raid(0, &[raider()]));
        assert_eq!(w.quarry(0), Goal::Post(0));
        w.enemies[0].angry = w.time + ANGRY;
        assert_eq!(w.quarry(0), Goal::Player);
        w.time += ANGRY + 0.1;
        assert_eq!(w.quarry(0), Goal::Post(0));
        w.player.pos = w.enemies[0].pos + Vec3::X * 5.0;
        assert_eq!(w.quarry(0), Goal::Player, "코앞에 있으면");
    }

    #[test]
    fn a_turret_holds_off_a_raid_and_is_marked_by_what_it_hits() {
        let mut w = field(PostKind::Turret, 300.0);
        let wave = [raider(), raider()];
        assert!(w.start_raid(0, &wave));
        run(&mut w, 45.0);
        assert_eq!(w.enemies_left(), 0);
        assert!(!w.posts[0].broken && w.posts[0].health > 0.0);
        // 가만히 있던 적도 포탑에 맞으면 포탑을 노린다
        w.enemies[0] = Enemy::new(&raider(), 0);
        w.enemies[0].pos = Vec3::new(15.0, 0.0, 0.0);
        w.enemies[0].raider = false;
        run(&mut w, 1.5);
        assert_eq!(w.enemies[0].mark.as_deref(), Some("a"));
        run(&mut w, 20.0);
        assert!((w.posts[0].ratio() - 1.0).abs() < 0.3, "저절로 찬다");
    }

    #[test]
    fn enemy_shells_hurt_modules_but_the_players_do_not() {
        let mut w = field(PostKind::Harvester, 1000.0);
        w.props.push(super::super::Prop {
            model: String::from("box"),
            pos: Vec3::ZERO,
            yaw: 0.0,
            height: 1.6,
            solid: true,
            bounds: None,
            body: None,
            fixture: true,
        });
        w.set_prop_box(0, Aabb::body(Vec3::ZERO, 0.8, 1.6));
        let shot = crate::spec::ShotSpec {
            speed: 30.0,
            blast_radius: 3.0,
            ..raider().shot
        };
        let from = Vec3::new(10.0, 0.0, 1.0);
        w.launch((from, from), Vec3::NEG_X, &shot, (40, 60.0), None, None);
        run(&mut w, 1.0);
        assert_eq!(w.posts[0].health, 1000.0);
        w.launch((from, from), Vec3::NEG_X, &shot, (40, 60.0), Some(0), None);
        run(&mut w, 1.0);
        assert!(w.posts[0].health < 970.0, "{}", w.posts[0].health);
        assert_eq!(w.alarm().unwrap().id, "a");
    }
}
