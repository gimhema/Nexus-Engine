//! 투사체와 맞은 자리 — 날아가는 탄, 튕김, 폭발, 그리고 화면에 재생할 [`Impact`].
//!
//! | | |
//! |---|---|
//! | 날기 | 눈에서 나가 tick 마다 지나간 구간을 광선으로 훑는다 — 빠른 탄도 얇은 벽을 뚫지 않는다 |
//! | 그림 | 처음에는 총구에 붙어 보이고([`Projectile::offset`]) 곧 실제 길로 모인다 (판정은 늘 실제 길) |
//! | 주인 | 플레이어 탄은 적만, 적 탄은 플레이어만 맞힌다. 회피 중에는 적 탄이 지나간다 |
//! | 폭발 | 몸까지의 거리로 줄어들고 벽 뒤는 막힌다. 자기 폭발은 덜 아프고 밀려난다(로켓 점프) |
//! | 상한 | 탄 [`MAX_PROJECTILES`] · 맞은 자리 [`MAX_IMPACTS`] · 자국 [`MAX_MARKS`] — 넘치면 오래된 것부터 없앤다 |

use super::element::{Hit, Source};
use super::gear::Gun;
use super::tools::Bomb;
use super::{Aabb, GRAVITY, PLAYER_HALF, State, TRACER_LIFE, Tracer, World, next_u64};
use crate::spec::{ShotSpec, WeaponSpec};
use nexus_core::Vec3;

pub const MAX_PROJECTILES: usize = 128;
pub const MAX_IMPACTS: usize = 24;
pub const MAX_MARKS: usize = 32;
/// 총구에 붙어 보이던 탄이 실제 길로 모이는 시간 (초).
pub const JOIN_TIME: f32 = 0.2;
/// 자국이 남는 시간 (초).
pub const MARK_LIFE: f32 = 12.0;
/// 탄이 사거리와 상관없이 사라지는 시간 (초) — 바닥에 멈춘 유탄은 이때 터진다.
const MAX_AGE: f32 = 6.0;
/// 튕긴 뒤 남는 속도 (배).
const BOUNCE: f32 = 0.55;
/// 폭발 끝자락의 피해 (배).
const EDGE_DAMAGE: f32 = 0.3;
/// 자기 폭발에 받는 피해 (배)와 밀려나는 속도 (m/s).
const SELF_DAMAGE: f32 = 0.35;
const PUSH: f32 = 11.0;

/// 날아가는 탄 하나.
#[derive(Clone, Debug)]
pub struct Projectile {
    pub pos: Vec3,
    pub prev_pos: Vec3,
    pub vel: Vec3,
    pub shot: ShotSpec,
    pub age: f32,
    /// 쏜 순간 총구가 실제 길에서 벗어난 만큼 — 그릴 때만 더한다.
    pub offset: Vec3,
    pub(super) damage: i32,
    /// 더 날 수 있는 거리 (m).
    pub(super) left: f32,
    pub(super) bounces: u32,
    /// 쏜 적 — 플레이어가 쐈으면 `None`.
    pub(super) owner: Option<usize>,
    /// 플레이어의 탄이면 쏜 무기.
    pub(super) gun: Option<Gun>,
    /// 던진 수류탄이나 포탑의 유탄이면 그 성질 (`sim/tools.rs`).
    pub(super) bomb: Option<Bomb>,
    /// 이미 뚫고 지나온 적.
    passed: Vec<usize>,
}

/// 맞은 것의 종류 — 이펙트 모양이 다르다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImpactKind {
    /// 지형 — 돌가루와 불똥.
    Wall,
    /// 적 — 큰 불똥.
    Enemy,
    /// 적의 머리 — 더 크고 흰 불똥.
    Crit,
    /// 요격 — 적의 투사체가 지워졌다. 그림이 없으면 `Enemy` 와 같다.
    Intercept,
    /// 속박 트랩이 묶는 순간 (반경 m). 그림이 없으면 `Emp` 와 같다.
    Bind(f32),
    /// 폭발 (반경 m).
    Blast(f32),
    /// 전자전 자기장 · 방사능 (반경 m).
    Emp(f32),
    Radiation(f32),
    /// 「운석」 의 충격파 (반경 m) — 발밑에서 퍼져 눈을 가리지 않는다.
    Quake(f32),
}

impl ImpactKind {
    /// 재생 시간 (초).
    #[must_use]
    pub fn life(self) -> f32 {
        match self {
            Self::Wall => 0.35,
            Self::Enemy | Self::Crit | Self::Intercept => 0.3,
            Self::Blast(_) => 0.6,
            Self::Emp(_) | Self::Radiation(_) | Self::Quake(_) | Self::Bind(_) => 0.75,
        }
    }
}

/// 맞은 자리의 이펙트 — 화면 효과.
#[derive(Clone, Copy, Debug)]
pub struct Impact {
    pub pos: Vec3,
    pub normal: Vec3,
    pub kind: ImpactKind,
    pub age: f32,
    /// 조각이 튀는 방향을 고르는 씨앗.
    pub seed: u32,
}

/// 지형에 남은 자국 — 화면 효과.
#[derive(Clone, Copy, Debug)]
pub struct Mark {
    pub pos: Vec3,
    pub normal: Vec3,
    pub size: f32,
    pub age: f32,
}

impl Projectile {
    /// 그 나이에 그림이 총구 쪽으로 얼마나 치우쳐 있는가 (1 → 0).
    #[must_use]
    pub fn joining(&self, age: f32) -> f32 {
        (1.0 - age / JOIN_TIME).clamp(0.0, 1.0)
    }
}

impl Aabb {
    /// 겉면 가까운 점의 바깥 방향 — 가장 가까운 면의 법선.
    fn normal_at(&self, p: Vec3) -> Vec3 {
        let mut best = (f32::INFINITY, Vec3::Z);
        for (axis, n) in [Vec3::X, Vec3::Y, Vec3::Z].into_iter().enumerate() {
            for (d, n) in [
                ((p[axis] - self.min[axis]).abs(), -n),
                ((p[axis] - self.max[axis]).abs(), n),
            ] {
                if d < best.0 {
                    best = (d, n);
                }
            }
        }
        best.1
    }

    pub(super) fn grown(&self, by: f32) -> Self {
        Self {
            min: self.min - Vec3::splat(by),
            max: self.max + Vec3::splat(by),
        }
    }

    pub(super) fn nearest(&self, p: Vec3) -> Vec3 {
        p.clamp(self.min, self.max)
    }
}

pub(super) fn keep_newest<T>(list: &mut Vec<T>, max: usize) {
    if list.len() > max {
        list.drain(..list.len() - max);
    }
}

/// 중력을 받는 탄이 `to` 에 떨어지도록 겨누는 방향.
#[must_use]
pub fn aim_at(from: Vec3, to: Vec3, shot: &ShotSpec) -> Vec3 {
    let t = from.distance(to) / shot.speed.max(1.0);
    let drop = 0.5 * GRAVITY * shot.gravity * t * t;
    (to + Vec3::Z * drop - from).normalize_or(Vec3::X)
}

impl World {
    /// 탄 하나를 내보낸다 — 실제 길은 `from`(눈)에서, 그림은 `muzzle` 에서.
    pub(super) fn launch(
        &mut self,
        (from, muzzle): (Vec3, Vec3),
        dir: Vec3,
        shot: &ShotSpec,
        (damage, range): (u32, f32),
        owner: Option<usize>,
        gun: Option<Gun>,
    ) {
        self.projectiles.push(Projectile {
            pos: from,
            prev_pos: from,
            vel: dir * shot.speed,
            shot: shot.clone(),
            age: 0.0,
            offset: muzzle - from,
            damage: damage as i32,
            left: range,
            bounces: shot.bounces,
            owner,
            gun,
            bomb: None,
            passed: Vec::new(),
        });
        keep_newest(&mut self.projectiles, MAX_PROJECTILES);
    }

    /// 즉발 한 발 — 적을 뚫고 벽에서 튕기며 끝까지 따라간다. 적을 맞혔으면 `true`.
    pub(super) fn shoot(
        &mut self,
        (eye, muzzle): (Vec3, Vec3),
        mut dir: Vec3,
        w: &WeaponSpec,
        mut gun: Gun,
    ) -> bool {
        let (mut from, mut seen, mut left) = (eye, muzzle, w.range);
        let mut damage = w.damage as f32;
        let mut passed = Vec::new();
        loop {
            let (t, target) = self.trace(from, dir, left, &passed);
            let end = from + dir * t;
            self.tracers.push(Tracer {
                from: seen,
                to: end,
                life: TRACER_LIFE,
                mine: from == eye,
                color: gun.element.color(),
                shooter: None,
            });
            left -= t;
            if let Some(i) = target {
                let head = self.enemies[i].head().ray(from, dir).is_some();
                let kind = self.strike(i, gun.hit(damage, from, head));
                self.add_impact(end, -dir, kind);
                passed.push(i);
                self.after_hit(&mut gun, i, end, damage);
                let Some(k) = gun.pierce() else { break };
                damage *= k;
                from = end;
            } else {
                let Some((_, normal)) = self.wall_on(end - dir * 0.05, dir, 0.1) else {
                    break;
                };
                self.hit_wall(end, normal);
                self.burst(&mut gun, end, normal);
                if let Some((exit, k)) = self.through_wall(&mut gun, end, dir) {
                    damage *= k;
                    from = exit;
                } else if let Some(k) = gun.bounce() {
                    damage *= k;
                    from = end + normal * 0.02;
                    dir = self.bounce_dir(&gun, from, dir, normal, &passed);
                } else {
                    break;
                }
            }
            seen = from;
            if left <= 0.1 {
                break;
            }
        }
        self.link(&gun, &passed);
        !passed.is_empty()
    }

    /// 화면 효과의 나이를 먹인다 — 판이 끝난 뒤에도 돈다.
    pub(super) fn age_effects(&mut self, dt: f32) {
        self.impacts.retain_mut(|i| {
            i.age += dt;
            i.age < i.kind.life()
        });
        self.marks.retain_mut(|m| {
            m.age += dt;
            m.age < MARK_LIFE
        });
    }

    pub(super) fn add_impact(&mut self, pos: Vec3, normal: Vec3, kind: ImpactKind) {
        let seed = next_u64(&mut self.fx_rng) as u32;
        self.impacts.push(Impact {
            pos,
            normal,
            kind,
            age: 0.0,
            seed,
        });
        self.impact_count += 1;
        keep_newest(&mut self.impacts, MAX_IMPACTS);
    }

    /// 지형에 맞았다 — 이펙트와 자국.
    pub(super) fn hit_wall(&mut self, pos: Vec3, normal: Vec3) {
        self.add_impact(pos, normal, ImpactKind::Wall);
        self.add_mark(pos, normal, 0.16);
        self.sound_at(super::SoundEvent::ImpactWall, pos);
    }

    fn add_mark(&mut self, pos: Vec3, normal: Vec3, size: f32) {
        self.marks.push(Mark {
            pos,
            normal,
            size,
            age: 0.0,
        });
        keep_newest(&mut self.marks, MAX_MARKS);
    }

    /// 구간 `from + dir·(0..len)` 이 처음 닿는 지형 — 거리와 면의 방향.
    pub(super) fn wall_on(&mut self, from: Vec3, dir: Vec3, len: f32) -> Option<(f32, Vec3)> {
        let to = from + dir * len;
        let sweep = Aabb {
            min: from.min(to),
            max: from.max(to),
        };
        let mut near = std::mem::take(&mut self.scratch);
        self.grid.near(&sweep.grown(0.01), &mut near);
        let hit = near
            .iter()
            .filter_map(|&i| {
                let b = &self.blocks[i as usize];
                b.ray(from, dir).filter(|t| *t <= len).map(|t| (t, b))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(t, b)| (t, b.normal_at(from + dir * t)));
        self.scratch = near;
        // 지형이 더 가까우면 그쪽
        match (hit, self.terrain_ray(from, dir, len)) {
            (Some(b), Some(t)) => Some(if t.0 < b.0 { t } else { b }),
            (b, t) => b.or(t),
        }
    }

    pub(super) fn step_projectiles(&mut self, dt: f32) {
        let mut flying = std::mem::take(&mut self.projectiles);
        flying.retain_mut(|p| self.state == State::Playing && self.fly(p, dt));
        self.sweep(&mut flying);
        // 나는 동안 새로 나온 것 — 갈라진 수류탄
        flying.append(&mut self.projectiles);
        keep_newest(&mut flying, MAX_PROJECTILES);
        self.projectiles = flying;
    }

    /// 한 tick 날린다 — 없어졌으면 `false`.
    fn fly(&mut self, p: &mut Projectile, dt: f32) -> bool {
        p.prev_pos = p.pos;
        p.age += dt;
        p.vel.z -= GRAVITY * p.shot.gravity * dt;
        let step = (p.vel.length() * dt).min(p.left);
        let dir = p.vel.normalize_or(Vec3::NEG_Z);
        let mut wall = self.wall_on(p.pos, dir, step);
        if p.owner.is_some() {
            // 설치물은 길을 막지 않으므로 적의 탄만 따로 본다
            for q in self.posts.iter().filter(|q| !q.broken) {
                if let Some(b) = q.gadget_box()
                    && let Some(t) = b.ray(p.pos, dir).filter(|t| *t <= step)
                    && wall.is_none_or(|w| t < w.0)
                {
                    wall = Some((t, -dir));
                }
            }
        }
        let reach = wall.map_or(step, |w| w.0);
        // 몸 — 탄 굵기만큼 넉넉하게
        let body = |b: Aabb| b.grown(p.shot.size).ray(p.pos, dir).filter(|t| *t <= reach);
        if p.owner.is_none() {
            let target = self
                .enemies
                .iter()
                .enumerate()
                .filter(|(i, e)| e.alive() && !p.passed.contains(i))
                .filter_map(|(i, e)| body(e.bounds()).map(|t| (t, i)))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((t, i)) = target {
                self.land(p, p.pos + dir * t, -dir, Some(i));
                // 터지지 않는 탄은 뚫고 지나간다
                p.passed.push(i);
                if let Some(g) = p.gun {
                    self.link(&g, &p.passed);
                }
                if p.shot.blast_radius <= 0.0
                    && let Some(k) = p.gun.as_mut().and_then(Gun::pierce)
                {
                    p.damage = (p.damage as f32 * k).round() as i32;
                    p.pos += dir * t;
                    p.left -= t;
                    return true;
                }
                return false;
            }
        } else if let Some(t) = body(self.player.bounds()) {
            if !self.evading() {
                self.land(p, p.pos + dir * t, -dir, Some(usize::MAX));
                return false;
            }
            self.slipped();
        }
        p.left -= reach;
        if let Some((t, normal)) = wall {
            let at = p.pos + dir * t;
            let explosive = p.shot.blast_radius > 0.0;
            if !explosive
                && let Some(mut g) = p.gun
                && let Some((exit, k)) = self.through_wall(&mut g, at, dir)
            {
                p.gun = Some(g);
                self.hit_wall(at, normal);
                p.damage = (p.damage as f32 * k).round() as i32;
                p.pos = exit;
                return true;
            }
            // 제 힘으로 튕기는 탄(유탄)은 느려지고, 옵션으로 튕기는 곧은 탄은 속도를 잃지 않는다
            let own = p.bounces > 0;
            let k = if own {
                p.bounces -= 1;
                self.sound_at(super::SoundEvent::GrenadeBounce, p.pos);
                p.gun.map_or(1.0, |g| g.growth())
            } else if let Some(k) = p.gun.as_mut().and_then(Gun::bounce) {
                k
            } else {
                self.land(p, at, normal, None);
                return false;
            };
            p.damage = (p.damage as f32 * k).round() as i32;
            p.pos = at + normal * 0.02;
            let speed = p.vel.length()
                * if own || p.shot.gravity > 0.0 {
                    BOUNCE
                } else {
                    1.0
                };
            p.vel = match &p.gun {
                Some(g) => self.bounce_dir(g, p.pos, dir, normal, &p.passed),
                None => dir - normal * (2.0 * dir.dot(normal)),
            } * speed;
            self.bomb_bounced(p, normal);
            return true;
        }
        p.pos += dir * step;
        if p.left <= 1e-3 || p.age >= MAX_AGE {
            // 사거리 끝 — 터지는 탄은 그 자리에서 터진다
            if p.shot.blast_radius > 0.0 {
                self.land(p, p.pos, Vec3::Z, None);
            } else if let Some(g) = &p.gun {
                self.volley_over(g);
            }
            return false;
        }
        true
    }

    /// 탄이 닿았다. `direct` = 바로 맞은 적 (적 탄이면 값과 상관없이 플레이어).
    fn land(&mut self, p: &mut Projectile, at: Vec3, normal: Vec3, direct: Option<usize>) {
        if self.bomb_landed(p, at, normal, direct) {
            return;
        }
        if p.shot.blast_radius > 0.0 {
            self.explode(p, at + normal * 0.05, normal, direct);
            if let (Some(g), Some(i), None) = (p.gun.as_mut(), direct, p.owner) {
                self.after_hit(g, i, at + normal * 0.1, p.damage as f32);
            }
            return;
        }
        match (direct, p.owner) {
            (Some(i), None) => {
                let from = at - p.vel;
                let dir = p.vel.normalize_or(Vec3::X);
                let head = self.enemies[i]
                    .head()
                    .grown(p.shot.size)
                    .ray(at - dir * 0.1, dir)
                    .is_some();
                let kind = self.strike(i, p.hit(p.damage as f32, from, head));
                self.player.hit_marker = 0.12;
                self.add_impact(at, normal, kind);
                if let Some(g) = p.gun.as_mut() {
                    self.after_hit(g, i, at, p.damage as f32);
                    self.volley_over(g);
                }
            }
            (Some(_), Some(i)) => self.hurt_player(p.damage, Some(i), at),
            (None, owner) => {
                if owner.is_some()
                    && let Some(k) = self.post_at(at)
                {
                    self.hurt_post(k, p.damage as f32);
                }
                self.hit_wall(at, normal);
                if let Some(g) = p.gun.as_mut() {
                    self.burst(g, at, normal);
                    self.volley_over(g);
                }
            }
        }
    }

    pub(super) fn explode(
        &mut self,
        p: &Projectile,
        at: Vec3,
        normal: Vec3,
        direct: Option<usize>,
    ) {
        let mine = p.owner.is_none();
        let grow = if mine { 1.0 + self.perks.blast } else { 1.0 };
        let radius = p.shot.blast_radius * grow;
        if mine {
            self.blasted(at, radius);
        }
        self.add_impact(at, normal, ImpactKind::Blast(radius));
        self.sound_at(super::SoundEvent::ExplosionHeavy, at);
        if let Some((t, n)) = self.wall_on(at, -normal, 0.2) {
            self.add_mark(at - normal * t, n, radius * 0.9);
        }
        // 몸이 받는 세기 — 바로 맞았으면 1, 벽 뒤나 밖이면 `None`
        let power = |w: &Self, body: Aabb, direct: bool| {
            if direct {
                return Some(1.0);
            }
            let d = body.nearest(at).distance(at);
            let open = w.clear_line(at, body.center()) || w.clear_line(at, body.nearest(at));
            (d <= radius && open).then(|| 1.0 - (1.0 - EDGE_DAMAGE) * d / radius)
        };
        if mine {
            for i in 0..self.enemies.len() {
                if !self.enemies[i].alive() {
                    continue;
                }
                if let Some(k) = power(self, self.enemies[i].bounds(), direct == Some(i)) {
                    self.strike(i, p.hit((p.damage as f32 * k).round(), at, false));
                    self.blast_hit(i, at);
                    self.douse(i, p.bomb);
                    self.player.hit_marker = 0.12;
                }
            }
            self.bomb_burst(p, at, normal);
        }
        // 모듈 — 적의 폭발만. 겉면이 막는 상자라 시야는 보지 않는다
        if p.owner.is_some() {
            for k in 0..self.posts.len() {
                let d = self.post_box(k).nearest(at).distance(at);
                if d <= radius {
                    let power = 1.0 - (1.0 - EDGE_DAMAGE) * d / radius;
                    self.hurt_post(k, p.damage as f32 * power);
                }
            }
        }
        // 플레이어 — 자기 폭발은 덜 아프다. 회피 중에는 적의 폭발도 피한다
        let body = self.player.bounds();
        if !mine && self.evading() {
            if power(self, body, direct.is_some()).is_some() {
                self.slipped();
            }
            return;
        }
        if let Some(k) = power(self, body, !mine && direct.is_some()) {
            let away = (body.center() - at).normalize_or(Vec3::Z);
            let push = away * (PUSH * k * if mine { 1.0 } else { 0.5 });
            let pl = &mut self.player;
            pl.vel += push;
            if push.z > 1.0 {
                pl.on_ground = false; // 땅에서는 걸음이 속도를 덮어쓴다 — 떠야 밀려난다
            }
            let scale = if mine {
                SELF_DAMAGE * (1.0 - self.perks.blast_proof)
            } else {
                1.0
            };
            if scale <= 0.0 {
                return; // 밀려나기만 한다
            }
            self.hurt_player((p.damage as f32 * k * scale).round() as i32, p.owner, at);
        }
    }

    /// `owner` 번 적이 `at` 을 터뜨린다.
    pub(super) fn enemy_blast(&mut self, owner: usize, at: Vec3, radius: f32, damage: u32) {
        let mut shot = self.enemies[owner].shot.clone();
        shot.blast_radius = radius;
        let p = Projectile {
            pos: at,
            prev_pos: at,
            vel: Vec3::ZERO,
            shot,
            age: 0.0,
            offset: Vec3::ZERO,
            damage: damage as i32,
            left: 0.0,
            bounces: 0,
            owner: Some(owner),
            gun: None,
            bomb: None,
            passed: Vec::new(),
        };
        self.explode(&p, at, Vec3::Z, None);
    }

    /// 쓰러졌다 — 판이 끝난다.
    pub(super) fn fall(&mut self, line: String) {
        self.player.health = 0;
        self.state = State::Lost;
        self.say(line);
        self.sound(super::SoundEvent::PlayerDeath);
        self.sound(super::SoundEvent::Defeat);
    }

    /// 플레이어가 다쳤다 — `by` 는 쏜 적 (`None` = 자기 폭발), `at` 은 쏜 적을 모를 때의 방향.
    pub(super) fn hurt_player(&mut self, damage: i32, by: Option<usize>, at: Vec3) {
        // 날아오는 탄은 맞은 자리가 아니라 쏜 적을 가리킨다
        let from = by
            .and_then(|i| self.enemies.get(i))
            .map_or(at, |e| e.bounds().center());
        if self.untouchable() {
            return;
        }
        let damage = (damage as f32 * self.frailty() * self.sheltered()).round() as i32;
        let whole = damage;
        let damage = self.cushion(damage, by.is_some());
        let damage = self.absorb(damage);
        let p = &mut self.player;
        let weight = whole.max(0) as f32 / p.max_health.max(1) as f32;
        let old = p.threats.iter().position(|t| t.by == by);
        let before = old.map_or(0.0, |i| {
            let t = p.threats.remove(i);
            t.weight * (1.0 - t.age / super::THREAT_TIME).max(0.0)
        });
        if p.threats.len() >= super::MAX_THREATS {
            p.threats.remove(0);
        }
        p.threats.push(super::Threat {
            by,
            from,
            weight: weight + before,
            age: 0.0,
        });
        p.health -= damage;
        p.hurt = super::HURT_TIME;
        let fatal = p.health <= 0 && self.state == State::Playing;
        let died = fatal && !self.defy();
        if died {
            let line = match by.and_then(|i| self.enemies.get(i)) {
                Some(e) => format!("{} 에게 쓰러졌다", e.name),
                None => String::from("자기 폭발에 쓰러졌다"),
            };
            self.fall(line);
        } else if damage > 0 || whole <= 0 {
            self.sound(super::SoundEvent::PlayerHurt);
        }
    }
}

impl Projectile {
    fn hit(&self, damage: f32, from: Vec3, head: bool) -> Hit {
        match &self.gun {
            Some(g) => g.hit(damage, from, head),
            None => Hit {
                damage,
                from,
                head,
                source: Source::Reaction,
            },
        }
    }
}

impl super::Player {
    pub(super) fn bounds(&self) -> Aabb {
        Aabb::body(self.pos, PLAYER_HALF, self.height())
    }
}

#[cfg(test)]
mod tests {
    use super::super::Controls;
    use super::*;
    use crate::options::Gear;
    use crate::spec::{BlockSpec, EnemySpec, GameSpec};

    const DT: f32 = 1.0 / 60.0;

    fn arena(shot: ShotSpec) -> GameSpec {
        let mut spec = GameSpec::starter();
        spec.blocks = vec![BlockSpec {
            center: [0.0, 0.0, -0.5],
            size: [200.0, 200.0, 1.0],
            color: [0.5; 3],
            texture: String::new(),
        }];
        spec.enemies.clear();
        spec.player.spawn = [0.0; 3];
        spec.weapons.truncate(1);
        let w = &mut spec.weapons[0];
        w.damage = 50;
        w.fire_rate = 0.5;
        w.spread_deg = 0.0;
        w.pellets = 1;
        w.element = crate::spec::Element::Physical;
        w.shot = shot;
        spec
    }

    fn target(pos: [f32; 3]) -> EnemySpec {
        EnemySpec {
            pos,
            speed: 0.0,
            damage: 0,
            health: 100,
            ..GameSpec::starter().enemies[0].clone()
        }
    }

    /// 눈높이로 쏘면 머리가 아니라 가슴에 맞는 키.
    fn tall(x: f32) -> EnemySpec {
        EnemySpec {
            height: 2.4,
            ..target([x, 0.0, 0.0])
        }
    }

    /// 앞에 셋이 줄지어 선 곳에서 한 발.
    fn line_up(shot: ShotSpec, gear: Gear) -> World {
        let mut spec = arena(shot);
        spec.enemies = vec![tall(5.0), tall(8.0), tall(11.0)];
        let mut w = World::from_spec(&spec, 1);
        w.gear[0] = gear;
        w.step(DT, &fire());
        for _ in 0..60 {
            w.step(DT, &Controls::default());
        }
        w
    }

    #[test]
    fn piercing_goes_through_with_less_damage() {
        let gear = Gear {
            pierce: (1, 0.2),
            ..Gear::default()
        };
        for shot in [ShotSpec::hitscan(), ShotSpec::bolt(40.0)] {
            let w = line_up(shot, gear);
            let hp: Vec<i32> = w.enemies.iter().map(|e| e.health).collect();
            assert_eq!(hp, [50, 60, 100]);
        }
        let w = line_up(ShotSpec::hitscan(), Gear::default());
        assert_eq!(w.enemies[1].health, 100);
    }

    /// 비스듬한 벽에서 튕긴 탄이 옆의 적을 맞힌다.
    #[test]
    fn a_ricochet_hits_around_the_corner() {
        for shot in [ShotSpec::hitscan(), ShotSpec::bolt(40.0)] {
            for bounce in [0, 1] {
                let mut spec = arena(shot.clone());
                spec.player.yaw_deg = 45.0;
                spec.blocks.push(wall(8.0, 1.0));
                spec.blocks[1].size[1] = 60.0;
                // x = 7.5 에서 튕겨 (7.5 - d, 7.5 + d) 로
                spec.enemies.push(EnemySpec {
                    pos: [3.5, 11.5, 0.0],
                    ..tall(0.0)
                });
                let mut w = World::from_spec(&spec, 1);
                w.gear[0].bounce = (bounce, 0.6);
                w.step(DT, &fire());
                for _ in 0..60 {
                    w.step(DT, &Controls::default());
                }
                let want = if bounce == 1 { 70 } else { 100 };
                assert_eq!(w.enemies[0].health, want);
            }
        }
    }

    #[test]
    fn multishot_and_kill_refill_work_from_the_trigger() {
        let gear = Gear {
            extra: (1.0, 1),
            refill: 0.5,
            ..Gear::default()
        };
        let mut spec = arena(ShotSpec::hitscan());
        spec.weapons[0].magazine = 10;
        spec.weapons[0].fire_rate = 20.0;
        spec.enemies.push(EnemySpec {
            health: 1000,
            ..tall(4.0)
        });
        let mut w = World::from_spec(&spec, 1);
        w.gear[0] = gear;
        w.step(DT, &fire());
        assert_eq!(w.enemies[0].health, 900, "두 발");
        assert_eq!(w.player.ammo[0], 9, "탄은 한 발만 쓴다");
        for _ in 0..20 {
            w.step(DT, &fire());
        }
        w.enemies[0].health = 10;
        let left = w.player.ammo[0];
        while w.enemies[0].alive() {
            w.step(DT, &fire());
        }
        assert_eq!(w.player.ammo[0], (left - 1 + 5).min(10));
    }

    fn wall(x: f32, thick: f32) -> BlockSpec {
        BlockSpec {
            center: [x, 0.0, 2.0],
            size: [thick, 10.0, 4.0],
            color: [0.5; 3],
            texture: String::new(),
        }
    }

    fn fire() -> Controls {
        Controls {
            fire: true,
            ..Controls::default()
        }
    }

    #[test]
    fn a_projectile_takes_time_and_then_hits() {
        let mut spec = arena(ShotSpec::bolt(20.0));
        spec.enemies.push(tall(10.0));
        let mut w = World::from_spec(&spec, 1);
        w.step(DT, &fire());
        for _ in 0..20 {
            w.step(DT, &Controls::default());
        }
        assert_eq!(w.enemies[0].health, 100, "아직 날아가는 중");
        for _ in 0..20 {
            w.step(DT, &Controls::default());
        }
        assert_eq!(w.enemies[0].health, 50);
        assert!(w.projectiles.is_empty());
    }

    #[test]
    fn a_fast_projectile_does_not_tunnel_through_a_thin_wall() {
        let mut spec = arena(ShotSpec::bolt(300.0));
        spec.blocks.push(wall(5.0, 0.02));
        spec.enemies.push(target([10.0, 0.0, 0.0]));
        let mut w = World::from_spec(&spec, 1);
        for _ in 0..30 {
            w.step(DT, &fire());
        }
        assert_eq!(w.enemies[0].health, 100);
        assert_eq!(w.marks.len(), 1);
        assert!(w.marks[0].normal.distance(Vec3::NEG_X) < 1e-4);
    }

    #[test]
    fn a_blast_falls_off_and_stops_at_walls() {
        let mut spec = arena(ShotSpec {
            blast_radius: 6.0,
            ..ShotSpec::bolt(40.0)
        });
        spec.enemies.push(target([10.0, 0.0, 0.0]));
        spec.enemies.push(target([10.0, 3.0, 0.0]));
        spec.blocks.push(wall(12.0, 0.2));
        spec.enemies.push(target([13.0, 0.0, 0.0])); // 벽 뒤
        let mut w = World::from_spec(&spec, 1);
        w.step(DT, &fire());
        for _ in 0..40 {
            w.step(DT, &Controls::default());
        }
        assert_eq!(w.enemies[0].health, 50, "바로 맞은 적은 온전한 피해");
        let side = w.enemies[1].health;
        assert!((51..90).contains(&side), "{side}");
        assert_eq!(w.enemies[2].health, 100, "벽이 막는다");
    }

    #[test]
    fn a_rocket_at_the_feet_launches_the_player() {
        let spec = arena(ShotSpec {
            blast_radius: 4.0,
            ..ShotSpec::bolt(40.0)
        });
        let mut w = World::from_spec(&spec, 1);
        for _ in 0..10 {
            w.step(DT, &Controls::default());
        }
        w.player.pitch = -1.5;
        let mut top = 0.0f32;
        w.step(DT, &fire());
        for _ in 0..60 {
            w.step(DT, &Controls::default());
            top = top.max(w.player.pos.z);
        }
        assert!(top > 1.2, "{top}");
        assert!((60..100).contains(&w.player.health), "{}", w.player.health);
    }

    #[test]
    fn a_grenade_bounces_before_it_explodes() {
        let mut spec = arena(ShotSpec {
            gravity: 1.0,
            blast_radius: 3.0,
            bounces: 2,
            ..ShotSpec::bolt(12.0)
        });
        spec.player.health = 1000;
        let mut w = World::from_spec(&spec, 1);
        w.step(DT, &fire());
        let (mut rose, mut fell) = (false, false);
        for _ in 0..360 {
            w.step(DT, &Controls::default());
            if let Some(p) = w.projectiles.first() {
                fell |= p.vel.z < -1.0;
                rose |= fell && p.vel.z > 1.0;
            }
        }
        assert!(rose, "바닥에서 튀어오른다");
        assert!(w.projectiles.is_empty());
        assert_eq!(w.marks.len(), 1, "마지막에 한 번 터진다");
    }

    #[test]
    fn enemy_projectiles_can_be_sidestepped() {
        let mut spec = arena(ShotSpec::hitscan());
        let mut e = target([15.0, 0.0, 0.0]);
        e.damage = 10;
        e.attack_range = 30.0;
        e.accuracy = 1.0;
        e.shot = ShotSpec::bolt(12.0);
        spec.enemies.push(e);
        let health = |strafe: f32| {
            let mut w = World::from_spec(&spec, 3);
            for _ in 0..300 {
                let c = Controls {
                    walk: nexus_core::Vec2::new(0.0, strafe),
                    ..Controls::default()
                };
                w.step(DT, &c);
            }
            w.player.health
        };
        assert!(health(0.0) < 100, "서 있으면 맞는다");
        assert_eq!(health(1.0), 100, "계속 옆으로 가면 피한다");
    }

    #[test]
    fn hitscan_leaves_impacts_on_walls_and_enemies() {
        let mut spec = arena(ShotSpec::hitscan());
        spec.blocks.push(wall(8.0, 1.0));
        let mut w = World::from_spec(&spec, 1);
        w.step(DT, &fire());
        assert_eq!(w.impacts[0].kind, ImpactKind::Wall);
        assert!((w.impacts[0].pos.x - 7.5).abs() < 1e-3);
        spec.enemies.push(tall(5.0));
        let mut w = World::from_spec(&spec, 1);
        w.step(DT, &fire());
        assert_eq!(w.impacts[0].kind, ImpactKind::Enemy);
        assert_eq!(w.enemies[0].health, 50);
        // 보통 키면 눈높이가 머리다
        spec.enemies[0].height = 1.8;
        let mut head = World::from_spec(&spec, 1);
        head.step(DT, &fire());
        assert_eq!(head.impacts[0].kind, ImpactKind::Crit);
        assert_eq!(head.enemies[0].health, 25, "머리는 1.5배");
        for _ in 0..60 {
            w.step(DT, &Controls::default());
        }
        assert!(w.impacts.is_empty(), "재생이 끝나면 사라진다");
    }

    /// 맞으면 쏜 적 쪽을 가리킨다 — 고개를 돌리면 따라 돌고, 같은 적에게 이어 맞으면 하나로 쌓인다.
    #[test]
    fn being_hit_points_at_the_shooter() {
        use std::f32::consts::{FRAC_PI_2, PI};
        let mut spec = arena(ShotSpec::hitscan());
        spec.enemies = GameSpec::starter().enemies;
        let mut w = World::from_spec(&spec, 1);
        w.player.yaw = 0.0;
        let eye = w.player.eye();
        let foe = w.enemies[0].bounds().center();
        w.hurt_player(5, Some(0), Vec3::ZERO);
        w.hurt_player(5, Some(0), Vec3::ZERO);
        assert_eq!(w.player.threats.len(), 1);
        assert!((w.player.threats[0].weight - 0.1).abs() < 0.01);
        assert_eq!(w.player.threats[0].from, foe);
        let at = |from: Vec3, yaw: f32| {
            super::super::Threat {
                by: None,
                from,
                weight: 0.1,
                age: 0.0,
            }
            .bearing(eye, yaw)
        };
        // +X 를 볼 때 -Y 가 오른쪽
        assert!(at(eye + Vec3::X * 9.0, 0.0).unwrap().abs() < 1e-4);
        assert!((at(eye - Vec3::Y * 9.0, 0.0).unwrap() - FRAC_PI_2).abs() < 1e-4);
        assert!((at(eye + Vec3::Y * 9.0, 0.0).unwrap() + FRAC_PI_2).abs() < 1e-4);
        assert!((at(eye - Vec3::X * 9.0, 0.0).unwrap().abs() - PI).abs() < 1e-4);
        assert!(at(eye + Vec3::Y * 9.0, FRAC_PI_2).unwrap().abs() < 1e-4);
        assert!(at(eye + Vec3::Z, 0.0).is_none());
        // 시간이 지나면 사라진다
        w.enemies.clear();
        for _ in 0..(super::super::THREAT_TIME / DT) as usize + 2 {
            w.step(DT, &Controls::default());
        }
        assert!(w.player.threats.is_empty());
    }
}
