//! 투사체와 맞은 자리 — 날아가는 탄, 튕김, 폭발, 그리고 화면에 재생할 [`Impact`].
//!
//! | | |
//! |---|---|
//! | 날기 | 눈에서 나가 tick 마다 지나간 구간을 광선으로 훑는다 — 빠른 탄도 얇은 벽을 뚫지 않는다 |
//! | 그림 | 처음에는 총구에 붙어 보이고([`Projectile::offset`]) 곧 실제 길로 모인다 (판정은 늘 실제 길) |
//! | 주인 | 플레이어 탄은 적만, 적 탄은 플레이어만 맞힌다. 회피 중에는 적 탄이 지나간다 |
//! | 폭발 | 몸까지의 거리로 줄어들고 벽 뒤는 막힌다. 자기 폭발은 덜 아프고 밀려난다(로켓 점프) |
//! | 상한 | 탄 [`MAX_PROJECTILES`] · 맞은 자리 [`MAX_IMPACTS`] · 자국 [`MAX_MARKS`] — 넘치면 오래된 것부터 없앤다 |

use super::{Aabb, GRAVITY, PLAYER_HALF, PLAYER_HEIGHT, State, World, next_u64};
use crate::spec::ShotSpec;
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
}

/// 맞은 것의 종류 — 이펙트 모양이 다르다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImpactKind {
    /// 지형 — 돌가루와 불똥.
    Wall,
    /// 적 — 큰 불똥.
    Enemy,
    /// 폭발 (반경 m).
    Blast(f32),
}

impl ImpactKind {
    /// 재생 시간 (초).
    #[must_use]
    pub fn life(self) -> f32 {
        match self {
            Self::Wall => 0.35,
            Self::Enemy => 0.3,
            Self::Blast(_) => 0.6,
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

    fn grown(&self, by: f32) -> Self {
        Self {
            min: self.min - Vec3::splat(by),
            max: self.max + Vec3::splat(by),
        }
    }

    fn nearest(&self, p: Vec3) -> Vec3 {
        p.clamp(self.min, self.max)
    }
}

fn keep_newest<T>(list: &mut Vec<T>, max: usize) {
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
        });
        keep_newest(&mut self.projectiles, MAX_PROJECTILES);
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
        keep_newest(&mut self.impacts, MAX_IMPACTS);
    }

    /// 지형에 맞았다 — 이펙트와 자국.
    pub(super) fn hit_wall(&mut self, pos: Vec3, normal: Vec3) {
        self.add_impact(pos, normal, ImpactKind::Wall);
        self.add_mark(pos, normal, 0.16);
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
        self.projectiles = flying;
    }

    /// 한 tick 날린다 — 없어졌으면 `false`.
    fn fly(&mut self, p: &mut Projectile, dt: f32) -> bool {
        p.prev_pos = p.pos;
        p.age += dt;
        p.vel.z -= GRAVITY * p.shot.gravity * dt;
        let step = (p.vel.length() * dt).min(p.left);
        let dir = p.vel.normalize_or(Vec3::NEG_Z);
        let wall = self.wall_on(p.pos, dir, step);
        let reach = wall.map_or(step, |w| w.0);
        // 몸 — 탄 굵기만큼 넉넉하게
        let body = |b: Aabb| b.grown(p.shot.size).ray(p.pos, dir).filter(|t| *t <= reach);
        if p.owner.is_none() {
            let target = self
                .enemies
                .iter()
                .enumerate()
                .filter(|(_, e)| e.alive())
                .filter_map(|(i, e)| body(e.bounds()).map(|t| (t, i)))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((t, i)) = target {
                self.land(p, p.pos + dir * t, -dir, Some(i));
                return false;
            }
        } else if self.player.dodge <= 0.0
            && let Some(t) = body(self.player.bounds())
        {
            self.land(p, p.pos + dir * t, -dir, Some(usize::MAX));
            return false;
        }
        p.left -= reach;
        if let Some((t, normal)) = wall {
            let at = p.pos + dir * t;
            if p.bounces == 0 {
                self.land(p, at, normal, None);
                return false;
            }
            p.bounces -= 1;
            p.pos = at + normal * 0.02;
            p.vel = (p.vel - normal * (2.0 * p.vel.dot(normal))) * BOUNCE;
            return true;
        }
        p.pos += dir * step;
        if p.left <= 1e-3 || p.age >= MAX_AGE {
            // 사거리 끝 — 터지는 탄은 그 자리에서 터진다
            if p.shot.blast_radius > 0.0 {
                self.land(p, p.pos, Vec3::Z, None);
            }
            return false;
        }
        true
    }

    /// 탄이 닿았다. `direct` = 바로 맞은 적 (적 탄이면 값과 상관없이 플레이어).
    fn land(&mut self, p: &Projectile, at: Vec3, normal: Vec3, direct: Option<usize>) {
        if p.shot.blast_radius > 0.0 {
            self.explode(p, at + normal * 0.05, normal, direct);
            return;
        }
        match (direct, p.owner) {
            (Some(i), None) => {
                self.hurt_enemy(i, p.damage);
                self.player.hit_marker = 0.12;
                self.add_impact(at, normal, ImpactKind::Enemy);
            }
            (Some(_), Some(i)) => self.hurt_player(p.damage, Some(i)),
            (None, _) => self.hit_wall(at, normal),
        }
    }

    fn explode(&mut self, p: &Projectile, at: Vec3, normal: Vec3, direct: Option<usize>) {
        let radius = p.shot.blast_radius;
        self.add_impact(at, normal, ImpactKind::Blast(radius));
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
        if p.owner.is_none() {
            for i in 0..self.enemies.len() {
                if !self.enemies[i].alive() {
                    continue;
                }
                if let Some(k) = power(self, self.enemies[i].bounds(), direct == Some(i)) {
                    self.hurt_enemy(i, (p.damage as f32 * k).round() as i32);
                    self.player.hit_marker = 0.12;
                }
            }
        }
        // 플레이어 — 자기 폭발은 덜 아프다. 회피 중에는 적의 폭발도 피한다
        let mine = p.owner.is_none();
        if !mine && self.player.dodge > 0.0 {
            return;
        }
        let body = self.player.bounds();
        if let Some(k) = power(self, body, !mine && direct.is_some()) {
            let away = (body.center() - at).normalize_or(Vec3::Z);
            let push = away * (PUSH * k * if mine { 1.0 } else { 0.5 });
            let pl = &mut self.player;
            pl.vel += push;
            if push.z > 1.0 {
                pl.on_ground = false; // 땅에서는 걸음이 속도를 덮어쓴다 — 떠야 밀려난다
            }
            let scale = if mine { SELF_DAMAGE } else { 1.0 };
            self.hurt_player((p.damage as f32 * k * scale).round() as i32, p.owner);
        }
    }

    pub(super) fn hurt_enemy(&mut self, i: usize, damage: i32) {
        let now = self.time;
        let e = &mut self.enemies[i];
        e.health -= damage;
        e.flash = 0.08;
        e.hit_at = now;
        if !e.alert {
            e.alert = true;
            e.alerted_at = now;
        }
        // 산탄 여러 알이 같은 tick 에 맞아도 처치는 한 번
        if e.health <= 0 && e.died_at.is_none() {
            e.died_at = Some(now);
            let line = format!("{} 처치", e.name);
            self.say(line);
        }
    }

    /// 플레이어가 다쳤다 — `by` 는 쏜 적 (`None` = 자기 폭발).
    pub(super) fn hurt_player(&mut self, damage: i32, by: Option<usize>) {
        let p = &mut self.player;
        p.health -= damage;
        p.hurt = super::HURT_TIME;
        if p.health <= 0 && self.state == State::Playing {
            p.health = 0;
            self.state = State::Lost;
            let line = match by.and_then(|i| self.enemies.get(i)) {
                Some(e) => format!("{} 에게 쓰러졌다", e.name),
                None => String::from("자기 폭발에 쓰러졌다"),
            };
            self.say(line);
        }
    }
}

impl super::Player {
    pub(super) fn bounds(&self) -> Aabb {
        Aabb::body(self.pos, PLAYER_HALF, PLAYER_HEIGHT)
    }
}

#[cfg(test)]
mod tests {
    use super::super::Controls;
    use super::*;
    use crate::spec::{BlockSpec, EnemySpec, GameSpec};

    const DT: f32 = 1.0 / 60.0;

    fn arena(shot: ShotSpec) -> GameSpec {
        let mut spec = GameSpec::starter();
        spec.blocks = vec![BlockSpec {
            center: [0.0, 0.0, -0.5],
            size: [200.0, 200.0, 1.0],
            color: [0.5; 3],
        }];
        spec.enemies.clear();
        spec.player.spawn = [0.0; 3];
        spec.weapons.truncate(1);
        let w = &mut spec.weapons[0];
        w.damage = 50;
        w.fire_rate = 0.5;
        w.spread_deg = 0.0;
        w.pellets = 1;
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

    fn wall(x: f32, thick: f32) -> BlockSpec {
        BlockSpec {
            center: [x, 0.0, 2.0],
            size: [thick, 10.0, 4.0],
            color: [0.5; 3],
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
        spec.enemies.push(target([10.0, 0.0, 0.0]));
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
        spec.enemies.push(target([5.0, 0.0, 0.0]));
        let mut w = World::from_spec(&spec, 1);
        w.step(DT, &fire());
        assert_eq!(w.impacts[0].kind, ImpactKind::Enemy);
        for _ in 0..60 {
            w.step(DT, &Controls::default());
        }
        assert!(w.impacts.is_empty(), "재생이 끝나면 사라진다");
    }
}
