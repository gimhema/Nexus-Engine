//! FPS 시뮬레이션 — 명세([`crate::spec::GameSpec`])로 세운 월드를 고정 간격으로 돌린다.
//!
//! **렌더·창·파일을 모른다.** 입력은 [`Controls`] 한 벌, 결과는 월드 상태와 [`World::log`] 문장이다.
//! 그래서 전부 창 없이 시험할 수 있다.
//!
//! | | |
//! |---|---|
//! | 지형 | 축 정렬 상자(AABB). 몸도 상자다 — 축마다 따로 밀어내고, 발밑 [`STEP_HEIGHT`] 까지는 올라선다 |
//! | 격자 | 상자를 XY [`GRID_CELL`] m 칸에 나눠 둔다 — 몸 충돌이 근처 상자만 본다. 아주 큰 상자(바닥)는 따로 둔다 |
//! | 사격 | 즉발(히트스캔). 광선이 처음 닿는 것 — 상자면 막히고, 적이면 피해 |
//! | 적 | 플레이어를 보면(시선이 상자에 막히지 않으면) 깨어나 다가오고, 사거리 안이면 명중률대로 쏜다 |
//! | 난수 | 시드 있는 SplitMix64 하나 — 같은 명세·같은 입력이면 같은 결과 |
//!
//! 물리 엔진(Rapier 등)을 쓰지 않은 이유: 지금 지형이 상자뿐이라 축별 밀어내기로 충분하고, 결정적이다.
//! 경사면·메쉬 지형이 들어오면 그때 바꾼다.

use std::collections::HashMap;

use nexus_core::{Vec2, Vec3};

use crate::spec::{GameSpec, GoalKind, GoalSpec, WeaponSpec};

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
/// 화면 효과(탄 궤적) 수명 (초).
const TRACER_LIFE: f32 = 0.08;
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
    pub weapon: usize,
    cooldown: f32,
    speed: f32,
    jump: f32,
    /// 맞은 직후 화면을 붉게 (초).
    pub hurt: f32,
    /// 적을 맞힌 직후 조준점 표시 (초).
    pub hit_marker: f32,
    /// 총구 섬광 (초).
    pub muzzle: f32,
}

impl Player {
    /// 눈 위치.
    #[must_use]
    pub fn eye(&self) -> Vec3 {
        self.pos + Vec3::Z * EYE_HEIGHT
    }

    /// 보는 방향.
    #[must_use]
    pub fn forward(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        Vec3::new(cy * cp, sy * cp, sp)
    }
}

/// 적 하나.
#[derive(Clone, Debug)]
pub struct Enemy {
    pub name: String,
    pub pos: Vec3,
    pub prev_pos: Vec3,
    vel_z: f32,
    pub health: i32,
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
    /// 쓰러진 시각.
    pub died_at: Option<f32>,
    /// 이번 tick 에 걸었나.
    pub moving: bool,
    speed: f32,
    damage: u32,
    attack_range: f32,
    fire_rate: f32,
    accuracy: f32,
    cooldown: f32,
    sight_timer: f32,
    sees_player: bool,
}

impl Enemy {
    #[must_use]
    pub fn alive(&self) -> bool {
        self.health > 0
    }

    #[must_use]
    pub fn half(&self) -> f32 {
        self.height * 0.2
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
}

/// 판의 상태.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Playing,
    Won,
    Lost,
}

/// 세운 월드.
#[derive(Debug)]
pub struct World {
    pub blocks: Vec<Aabb>,
    pub block_colors: Vec<[f32; 3]>,
    grid: Grid,
    pub player: Player,
    pub enemies: Vec<Enemy>,
    pub weapons: Vec<WeaponSpec>,
    pub goal: GoalSpec,
    pub tracers: Vec<Tracer>,
    pub state: State,
    /// 시작한 뒤 흐른 시간 (초).
    pub time: f32,
    /// 화면에 띄울 최근 일 (오래된 것부터).
    pub log: Vec<String>,
    rng: u64,
    scratch: Vec<u32>,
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
            weapon: 0,
            cooldown: 0.0,
            speed: p.move_speed,
            jump: p.jump_speed,
            hurt: 0.0,
            hit_marker: 0.0,
            muzzle: 0.0,
        };
        let enemies = spec
            .enemies
            .iter()
            .enumerate()
            .map(|(i, e)| Enemy {
                name: e.name.clone(),
                pos: Vec3::from(e.pos),
                prev_pos: Vec3::from(e.pos),
                vel_z: 0.0,
                health: e.health as i32,
                height: e.height,
                color: e.color,
                yaw: 0.0,
                alert: false,
                flash: 0.0,
                model: e.model.clone(),
                shot_at: f32::NEG_INFINITY,
                hit_at: f32::NEG_INFINITY,
                died_at: None,
                moving: false,
                speed: e.speed,
                damage: e.damage,
                attack_range: e.attack_range,
                fire_rate: e.fire_rate,
                accuracy: e.accuracy,
                // 첫 발을 조금 늦게, 적마다 어긋나게
                cooldown: 0.6 + (i % 5) as f32 * 0.15,
                sight_timer: (i % 8) as f32 * (SIGHT_INTERVAL / 8.0),
                sees_player: false,
            })
            .collect();
        Self {
            grid: Grid::build(&blocks),
            block_colors: spec.blocks.iter().map(|b| b.color).collect(),
            blocks,
            player,
            enemies,
            weapons: spec.weapons.clone(),
            goal: spec.goal.clone(),
            tracers: Vec::new(),
            state: State::Playing,
            time: 0.0,
            log: Vec::new(),
            rng: seed ^ 0x9E37_79B9_7F4A_7C15,
            scratch: Vec::new(),
        }
    }

    /// 살아 있는 적 수.
    #[must_use]
    pub fn enemies_left(&self) -> usize {
        self.enemies.iter().filter(|e| e.alive()).count()
    }

    /// 지금 든 무기.
    #[must_use]
    pub fn weapon(&self) -> Option<&WeaponSpec> {
        self.weapons.get(self.player.weapon)
    }

    /// 한 tick.
    pub fn step(&mut self, dt: f32, controls: &Controls) {
        self.player.prev_pos = self.player.pos;
        for e in &mut self.enemies {
            e.prev_pos = e.pos;
        }
        for t in &mut self.tracers {
            t.life -= dt;
        }
        self.tracers.retain(|t| t.life > 0.0);
        let p = &mut self.player;
        p.hurt = (p.hurt - dt).max(0.0);
        p.hit_marker = (p.hit_marker - dt).max(0.0);
        p.muzzle = (p.muzzle - dt).max(0.0);
        for e in &mut self.enemies {
            e.flash = (e.flash - dt).max(0.0);
        }
        if self.state != State::Playing {
            return;
        }
        self.time += dt;
        self.step_player(dt, controls);
        self.step_enemies(dt);
        self.check_goal();
    }

    fn step_player(&mut self, dt: f32, c: &Controls) {
        let p = &mut self.player;
        p.yaw = (p.yaw + c.turn.x).rem_euclid(std::f32::consts::TAU);
        p.pitch = (p.pitch + c.turn.y).clamp(-1.55, 1.55);
        if let Some(slot) = c.select
            && slot < self.weapons.len()
            && slot != p.weapon
        {
            p.weapon = slot;
            p.cooldown = p.cooldown.max(0.15);
        }

        // 걷기 — 땅에서는 바로 그 속도, 공중에서는 조금씩만 바꾼다
        let (sy, cy) = p.yaw.sin_cos();
        let fwd = Vec3::new(cy, sy, 0.0);
        let left = Vec3::new(-sy, cy, 0.0);
        let walk = c.walk.clamp_length_max(1.0);
        let wish = (fwd * walk.x + left * walk.y) * p.speed;
        let blend = if p.on_ground {
            1.0
        } else {
            (dt * 4.0).min(1.0)
        };
        p.vel.x += (wish.x - p.vel.x) * blend;
        p.vel.y += (wish.y - p.vel.y) * blend;
        if c.jump && p.on_ground && p.jump > 0.0 {
            p.vel.z = p.jump;
            p.on_ground = false;
        }
        p.vel.z -= GRAVITY * dt;

        let delta = p.vel * dt;
        let was_grounded = p.on_ground;
        let moved = move_body(
            &self.blocks,
            &self.grid,
            &mut self.scratch,
            p.pos,
            PLAYER_HALF,
            PLAYER_HEIGHT,
            delta,
            was_grounded,
        );
        p.pos = moved.pos;
        p.on_ground = moved.ground;
        if moved.ground || (moved.ceiling && p.vel.z > 0.0) {
            p.vel.z = 0.0;
        }
        if p.pos.z < KILL_Z {
            p.health = 0;
            self.state = State::Lost;
            push_log(&mut self.log, String::from("추락했다"));
            return;
        }

        // 쏘기
        p.cooldown = (p.cooldown - dt).max(0.0);
        if c.fire
            && p.cooldown <= 0.0
            && p.health > 0
            && let Some(w) = self.weapons.get(p.weapon).cloned()
        {
            p.cooldown = 1.0 / w.fire_rate;
            p.muzzle = 0.05;
            self.fire_player(&w);
        }
    }

    fn fire_player(&mut self, w: &WeaponSpec) {
        let eye = self.player.eye();
        let fwd = self.player.forward();
        let mut hit_any = false;
        for _ in 0..w.pellets {
            let dir = spread(fwd, w.spread_deg.to_radians(), &mut self.rng);
            let (t, target) = self.trace(eye, dir, w.range, None);
            let end = eye + dir * t;
            // 궤적은 총구(눈 조금 아래 오른쪽, 1인칭 총 끝 — render.rs 와 맞춘다)에서
            let (sy, cy) = self.player.yaw.sin_cos();
            let muzzle = eye + Vec3::new(sy, -cy, 0.0) * 0.16 - Vec3::Z * 0.15 + fwd * 0.8;
            self.tracers.push(Tracer {
                from: muzzle,
                to: end,
                life: TRACER_LIFE,
                mine: true,
            });
            if let Some(i) = target {
                hit_any = true;
                let now = self.time;
                let e = &mut self.enemies[i];
                e.health -= w.damage as i32;
                e.flash = 0.08;
                e.hit_at = now;
                e.alert = true;
                // 산탄 여러 알이 같은 tick 에 맞아도 처치는 한 번
                if e.health <= 0 && e.died_at.is_none() {
                    e.died_at = Some(now);
                    let line = format!("{} 처치", e.name);
                    push_log(&mut self.log, line);
                }
            }
        }
        if hit_any {
            self.player.hit_marker = 0.12;
        }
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
    }

    /// 광선이 처음 닿는 거리와 (적이면) 그 적 번호. `skip` 적은 빼고 본다.
    fn trace(
        &self,
        origin: Vec3,
        dir: Vec3,
        range: f32,
        skip: Option<usize>,
    ) -> (f32, Option<usize>) {
        let mut best = range;
        let mut who = None;
        for b in &self.blocks {
            if let Some(t) = b.ray(origin, dir)
                && t < best
            {
                best = t;
            }
        }
        for (i, e) in self.enemies.iter().enumerate() {
            if !e.alive() || Some(i) == skip {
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
    }

    fn step_enemies(&mut self, dt: f32) {
        let target = self.player.pos + Vec3::Z * (PLAYER_HEIGHT * 0.6);
        for i in 0..self.enemies.len() {
            if !self.enemies[i].alive() {
                continue;
            }
            // 시선 — 몇 tick 에 한 번
            let (eye, dist) = {
                let e = &self.enemies[i];
                (e.eye(), e.pos.distance(self.player.pos))
            };
            self.enemies[i].sight_timer -= dt;
            if self.enemies[i].sight_timer <= 0.0 {
                self.enemies[i].sight_timer += SIGHT_INTERVAL;
                let sees = dist <= SIGHT_RANGE && self.clear_line(eye, target);
                let e = &mut self.enemies[i];
                e.sees_player = sees;
                if sees {
                    e.alert = true;
                }
            }

            let e = &mut self.enemies[i];
            let to_player = self.player.pos - e.pos;
            let flat = Vec2::new(to_player.x, to_player.y);
            if e.alert && flat.length() > 1e-3 {
                e.yaw = flat.y.atan2(flat.x);
            }
            // 다가가기 — 사거리의 70% 까지
            let mut delta = Vec3::new(0.0, 0.0, e.vel_z * dt);
            if e.alert && e.speed > 0.0 && dist > e.attack_range * 0.7 {
                let dir = flat.normalize_or_zero();
                delta.x = dir.x * e.speed * dt;
                delta.y = dir.y * e.speed * dt;
            }
            e.vel_z -= GRAVITY * dt;
            let half = e.half();
            let height = e.height;
            let moved = move_body(
                &self.blocks,
                &self.grid,
                &mut self.scratch,
                e.pos,
                half,
                height,
                delta,
                true,
            );
            let e = &mut self.enemies[i];
            e.moving = (moved.pos - e.pos).truncate().length() > 1e-4;
            e.pos = moved.pos;
            if moved.ground || moved.ceiling {
                e.vel_z = 0.0;
            }
            if e.pos.z < KILL_Z {
                e.health = 0;
                e.died_at.get_or_insert(self.time);
                continue;
            }

            // 쏘기
            e.cooldown -= dt;
            if e.alert && e.sees_player && dist <= e.attack_range && e.cooldown <= 0.0 {
                e.cooldown = 1.0 / e.fire_rate;
                e.shot_at = self.time;
                let chance = e.accuracy * (1.0 - 0.5 * (dist / e.attack_range).min(1.0));
                let damage = e.damage as i32;
                let from = e.eye();
                let name = e.name.clone();
                let roll = next_f32(&mut self.rng);
                let hit = roll < chance;
                let to = if hit {
                    target
                } else {
                    // 빗나간 탄은 플레이어 둘레로
                    let side = Vec3::new(
                        next_f32(&mut self.rng) - 0.5,
                        next_f32(&mut self.rng) - 0.5,
                        next_f32(&mut self.rng) - 0.3,
                    ) * 2.0;
                    target + side
                };
                self.tracers.push(Tracer {
                    from,
                    to,
                    life: TRACER_LIFE,
                    mine: false,
                });
                if hit {
                    let p = &mut self.player;
                    p.health -= damage;
                    p.hurt = 0.25;
                    if p.health <= 0 {
                        p.health = 0;
                        self.state = State::Lost;
                        push_log(&mut self.log, format!("{name} 에게 쓰러졌다"));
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
            push_log(&mut self.log, String::from("승리!"));
        }
    }
}

fn push_log(log: &mut Vec<String>, line: String) {
    log.push(line);
    if log.len() > LOG_LIMIT {
        log.remove(0);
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
}

/// 몸 상자를 `delta` 만큼 옮긴다 — X, Y, Z 차례로 밀어내고, 땅에 있으면 턱을 올라선다.
#[allow(clippy::too_many_arguments)]
fn move_body(
    blocks: &[Aabb],
    grid: &Grid,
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
        } else {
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
    Moved {
        pos,
        ground,
        ceiling,
    }
}

/// 방향을 원뿔 `angle`(라디안) 안에서 흔든다.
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
fn next_f32(state: &mut u64) -> f32 {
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
        }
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
        assert!(world.log.iter().any(|l| l.contains("표적 처치")));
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
}
