//! 하늘에서 떨어지는 것 — 「화력 지원 요청」 · 「네이팜 융단 폭격 요청」 · 「포격 유도」.
//!
//! | | 규칙 |
//! |---|---|
//! | 공통 | [`Fall`] 하나가 폭탄 하나. 바닥에 예고가 뜨고 정한 시각에 터진다. **지붕 아래에는 떨어지지 않는다** ([`World::open_sky`]). 나는 다치지 않는다 |
//! | 화력 지원 요청 | 내 탄이 맞으면 가끔. 둥지가 쏜 것이라 내 처치가 아니다 |
//! | 네이팜 | 조준한 땅에 보는 쪽으로 한 줄. 내가 부른 것이라 내 폭발이다. 터진 자리에 불바다가 남아 화상을 쌓는다. 한 적은 [`RAID_HITS`] 번까지만 맞는다 |
//! | 포격 유도 | 비서가 맞힌 적이 표시된다. 지원은 표시한 적에게도 한 발씩, 네이팜은 가까운 폭탄이 그 적을 따라간다 |
//!
//! 새 폭격은 [`Load`] 에 하나 더하고 [`World::step_barrage`] 에서 터질 때 하는 일을 적는다.

use nexus_core::Vec3;

use super::element::Source;
use super::{Enemy, SoundEvent, World, next_f32};
use crate::spec::Element;

/// 하늘이 열려 있어야 하는 높이 (m)이자 폭탄이 보이기 시작하는 높이, 거기서 떨어지는 시간 (초).
pub(super) const SKY: f32 = 60.0;
const DROP_TIME: f32 = 0.7;
/// 네이팜 — 조준할 수 있는 거리 (m), 부른 뒤 첫 폭탄까지와 폭탄 사이 (초), 폭탄 수, 반경에 대한 간격.
const NAPALM_RANGE: f32 = 80.0;
/// 닿는 것이 없을 때 — 이보다 높이 보면 부르지 못하고 (라디안), 아니면 이만큼 앞에 (m).
const NAPALM_LEVEL: f32 = 0.15;
const NAPALM_AHEAD: f32 = 40.0;
const NAPALM_DELAY: f32 = 2.0;
const NAPALM_GAP: f32 = 0.15;
const NAPALM_BOMBS: u32 = 6;
const NAPALM_SPACING: f32 = 1.2;
/// 한 번의 폭격에 한 적이 맞는 횟수.
const RAID_HITS: usize = 2;
/// 불바다 — 화상을 쌓는 간격 (초)과 한 번에 쌓는 게이지의 비율.
const POOL_STEP: f32 = 0.5;
const POOL_FILL: f32 = 0.34;
/// 포격 유도 — 네이팜이 표시한 적을 따라가는 거리 (조준한 곳에서, m)와 덤으로 오는 지원의 간격 (초).
const GUIDE_REACH: f32 = 25.0;
const GUIDE_GAP: f32 = 0.2;

/// 무엇이 떨어지는가.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Load {
    Support,
    /// 불바다가 남는 시간 (초).
    Napalm(f32),
}

/// 부른 폭탄 하나.
#[derive(Clone, Copy, Debug)]
struct Fall {
    load: Load,
    /// 따라가는 적.
    foe: Option<usize>,
    at: Vec3,
    called: f32,
    lands: f32,
    damage: f32,
    radius: f32,
}

/// 떨어지는 중인 폭탄 — 그리기용.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Incoming {
    /// 떨어질 자리 (바닥)와 반경.
    pub at: Vec3,
    pub radius: f32,
    /// 폭탄의 자리와 빠르기 (m/s, 곧게 아래로). 아직 높이 있으면 없다.
    pub shell: Option<Vec3>,
    pub speed: f32,
    /// 부른 때 0, 떨어질 때 1.
    pub ready: f32,
}

/// 네이팜이 남긴 불바다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pool {
    pub at: Vec3,
    pub radius: f32,
    pub from: f32,
    pub until: f32,
}

/// 시각은 월드 시간.
#[derive(Clone, Debug, Default)]
pub(super) struct Barrage {
    falls: Vec<Fall>,
    /// 화력 지원을 다시 부를 수 있는 시각.
    support_ready: f32,
    /// 이번 네이팜에 맞은 적 — 맞을 때마다 하나씩.
    raid: Vec<usize>,
    pools: Vec<Pool>,
    pool_at: f32,
    /// 비서가 표시한 적과 표시가 사라지는 시각 — 오래된 것부터.
    marks: Vec<(usize, f32)>,
}

impl World {
    /// `at` 위로 하늘이 열려 있는가.
    fn open_sky(&self, at: Vec3) -> bool {
        self.clear_line(at, at + Vec3::Z * SKY)
    }

    fn sky_over(&self, e: &Enemy) -> bool {
        self.open_sky(e.pos + Vec3::Z * (e.height + 0.1))
    }

    /// 내 탄이 `i` 번 적을 맞혔다 — 가끔 용의 둥지가 지원 사격한다.
    pub(super) fn call_support(&mut self, i: usize) {
        let (chance, wait, damage, radius) = self.perks.support;
        let now = self.time;
        if chance <= 0.0 || now < self.barrage.support_ready {
            return;
        }
        if !self.sky_over(&self.enemies[i]) || next_f32(&mut self.rng) >= chance {
            return;
        }
        self.barrage.support_ready = now + wait;
        let others = self.marked().into_iter().filter(|k| *k != i);
        let foes: Vec<usize> = std::iter::once(i).chain(others).collect();
        for (n, k) in foes.into_iter().enumerate() {
            self.barrage.falls.push(Fall {
                load: Load::Support,
                foe: Some(k),
                at: self.enemies[k].pos,
                called: now,
                lands: now + DROP_TIME + n as f32 * GUIDE_GAP,
                damage,
                radius,
            });
        }
        self.say(String::from("용의 둥지 — 지원 사격"));
        let at = self.enemies[i].pos;
        self.sound_at(SoundEvent::Nest("support_incoming"), at);
    }

    /// 조준한 땅에 네이팜을 한 줄로 부른다.
    pub(super) fn call_napalm(&mut self, v: [f32; 4]) -> Result<(), &'static str> {
        let [damage, radius, burn, _] = v;
        let (eye, dir) = (self.player.eye(), self.player.forward());
        let (t, who) = self.trace(eye, dir, NAPALM_RANGE, &[]);
        let far = t >= NAPALM_RANGE - 1e-3;
        if far && self.player.pitch > NAPALM_LEVEL {
            return Err("땅을 조준한다");
        }
        let aim = match who {
            Some(i) => self.enemies[i].pos,
            None if far => eye + dir * NAPALM_AHEAD,
            None => eye + dir * (t - 0.3).max(0.0),
        };
        let Some(floor) = self.ground_below(aim + Vec3::Z * 0.3, 40.0) else {
            return Err("땅을 조준한다");
        };
        let center = aim.with_z(floor);
        if !self.open_sky(center + Vec3::Z * 0.3) {
            return Err("지붕 아래에는 떨어지지 않는다");
        }
        let ahead = Vec3::new(self.player.yaw.cos(), self.player.yaw.sin(), 0.0);
        let radius = radius * (1.0 + self.perks.blast);
        let now = self.time;
        let mut falls: Vec<Fall> = (0..NAPALM_BOMBS)
            .filter_map(|n| {
                let along = n as f32 - (NAPALM_BOMBS - 1) as f32 * 0.5;
                let p = center + ahead * (along * radius * NAPALM_SPACING);
                let z = self.ground_below(p + Vec3::Z * 8.0, 30.0)?;
                let at = p.with_z(z);
                self.open_sky(at + Vec3::Z * 0.3).then_some(Fall {
                    load: Load::Napalm(burn),
                    foe: None,
                    at,
                    called: now,
                    lands: now + NAPALM_DELAY + n as f32 * NAPALM_GAP,
                    damage,
                    radius,
                })
            })
            .collect();
        // 표시한 적마다 가장 가까운 폭탄 하나가 따라간다
        for k in self.marked() {
            let to = self.enemies[k].pos;
            let free = falls.iter_mut().filter(|f| f.foe.is_none());
            let near = free.min_by(|a, b| a.at.distance(to).total_cmp(&b.at.distance(to)));
            if let Some(f) = near.filter(|_| to.distance(center) <= GUIDE_REACH) {
                f.foe = Some(k);
            }
        }
        self.barrage.raid.clear();
        self.barrage.falls.append(&mut falls);
        self.say(String::from("용의 둥지 — 네이팜 투하"));
        self.sound(SoundEvent::Nest("skill_napalm"));
        Ok(())
    }

    /// 한 tick — 폭탄이 떨어지고 불바다가 탄다.
    pub(super) fn step_barrage(&mut self) {
        let now = self.time;
        let mut falls = std::mem::take(&mut self.barrage.falls);
        for f in &mut falls {
            // 쓰러졌거나 지붕 아래로 들어갔으면 마지막 자리에
            let foe = f.foe.and_then(|i| self.enemies.get(i));
            if let Some(e) = foe.filter(|e| e.alive() && self.sky_over(e)) {
                f.at = e.pos;
            }
        }
        let (due, left) = falls.into_iter().partition(|f| now >= f.lands);
        self.barrage.falls = left;
        let due: Vec<Fall> = due;
        for f in due {
            let at = f.at + Vec3::Z * 0.3;
            self.sound_at(SoundEvent::ExplosionHeavy, at);
            match f.load {
                // 둥지가 쏜 것 — 포탑처럼 내 처치로 치지 않는다
                Load::Support => self.detonate(at, Vec3::Z, f.damage, f.radius, Source::Turret),
                Load::Napalm(burn) => {
                    let raid = &self.barrage.raid;
                    let times = |i: &usize| raid.iter().filter(|k| *k == i).count();
                    let done: Vec<usize> = (0..self.enemies.len())
                        .filter(|i| times(i) >= RAID_HITS)
                        .collect();
                    let (damage, mine) = (f.damage, Source::Reaction);
                    let hit = self.detonate_past(at, Vec3::Z, (damage, f.radius), mine, &done);
                    self.barrage.raid.extend(hit);
                    self.barrage.pools.push(Pool {
                        at: f.at,
                        radius: f.radius * 0.8,
                        from: now,
                        until: now + burn,
                    });
                }
            }
        }
        self.burn_pools();
    }

    /// 불바다 위의 적에게 화상을 쌓는다 — 여러 장이 겹쳐도 한 번만.
    fn burn_pools(&mut self) {
        let now = self.time;
        self.barrage.pools.retain(|p| now < p.until);
        if self.barrage.pools.is_empty() || now < self.barrage.pool_at {
            return;
        }
        self.barrage.pool_at = now + POOL_STEP;
        for i in 0..self.enemies.len() {
            let e = &self.enemies[i];
            let on = |p: &Pool| {
                let d = e.pos - p.at;
                d.truncate().length() <= p.radius + e.half() && d.z.abs() < 2.0
            };
            if e.alive() && !e.turned(now) && self.barrage.pools.iter().any(on) {
                self.soak_with(i, Element::Fire, false, |full| full * POOL_FILL);
            }
        }
    }

    /// 떨어지는 중인 폭탄들. 폭탄은 터지는 순간 바닥에 닿는다.
    pub fn incoming(&self) -> impl Iterator<Item = Incoming> + '_ {
        self.barrage.falls.iter().map(|f| {
            let left = (f.lands - self.time).max(0.0);
            let high = left / DROP_TIME;
            Incoming {
                at: f.at,
                radius: f.radius,
                shell: (high <= 1.0).then(|| f.at + Vec3::Z * (SKY * high)),
                speed: SKY / DROP_TIME,
                ready: 1.0 - left / (f.lands - f.called),
            }
        })
    }

    /// 타고 있는 불바다.
    #[must_use]
    pub fn pools(&self) -> &[Pool] {
        &self.barrage.pools
    }

    /// 비서의 탄이 `i` 번 적을 맞혔다.
    pub(super) fn mark_foe(&mut self, i: usize) {
        let (count, seconds) = self.perks.guide;
        if count <= 0.0 {
            return;
        }
        let marks = &mut self.barrage.marks;
        marks.retain(|m| m.0 != i);
        marks.push((i, self.time + seconds));
        super::shots::keep_newest(marks, count as usize);
    }

    /// 표시했고 폭격이 닿을 수 있는 적.
    fn marked(&self) -> Vec<usize> {
        let live = |i: &usize| {
            let e = self.enemies.get(*i);
            e.is_some_and(|e| e.alive() && !e.turned(self.time) && self.sky_over(e))
        };
        (self.barrage.marks.iter())
            .filter(|m| self.time < m.1)
            .map(|m| m.0)
            .filter(live)
            .collect()
    }

    /// 표시한 적의 머리 위 — 화면에 알린다.
    #[must_use]
    pub fn guide_marks(&self) -> Vec<Vec3> {
        let above = |i: usize| {
            let e = &self.enemies[i];
            e.pos + Vec3::Z * (e.height + 0.35)
        };
        self.marked().into_iter().map(above).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::actives::tests::{load, press, wait};
    use super::super::firepower::tests::{hit, world};
    use super::super::perks::Perks;
    use super::*;
    use crate::spec::{BlockSpec, GameSpec};

    /// 8m 앞의 땅을 내려다본다. 시험의 바닥은 가운데에서 20m 까지다.
    fn ready(perks: Perks, foes: &[[f32; 3]]) -> World {
        let mut w = world(perks, foes);
        load(&mut w, &["napalm"]);
        for e in &mut w.enemies {
            e.health = 100_000;
            e.max_health = 100_000;
        }
        w.player.pitch = -(w.player.eye().z / 8.0).atan();
        w
    }

    fn roof(w: &mut World, x: f32, width: f32) {
        w.add_block_for_test(&BlockSpec {
            center: [x, 0.0, 6.0],
            size: [width, 12.0, 0.5],
            ..GameSpec::starter().blocks[0].clone()
        });
    }

    fn lost(w: &World, i: usize) -> i32 {
        w.enemies[i].max_health - w.enemies[i].health
    }

    fn guided() -> Perks {
        Perks {
            guide: (3.0, 10.0),
            ..Perks::default()
        }
    }

    #[test]
    fn napalm_falls_in_a_line_and_leaves_a_sea_of_fire() {
        let mut w = ready(
            Perks::default(),
            &[[5.0, 2.5, 0.0], [18.0, 0.0, 0.0], [8.0, 18.0, 0.0]],
        );
        press(&mut w);
        assert_eq!(w.incoming().count(), 6);
        let xs: Vec<f32> = w.incoming().map(|i| i.at.x).collect();
        assert!(xs.windows(2).all(|p| p[1] > p[0]), "가까운 곳부터: {xs:?}");
        assert!(w.incoming().all(|i| i.shell.is_none()), "아직 높이 있다");
        wait(&mut w, 1.8);
        assert_eq!((lost(&w, 0), lost(&w, 1)), (0, 0));
        wait(&mut w, 1.4);
        assert_eq!(w.incoming().count(), 0);
        assert!(lost(&w, 0) > 0 && lost(&w, 1) > 0);
        assert_eq!(lost(&w, 2), 0, "줄에서 벗어난 적");
        assert_eq!(w.pools().len(), 6);
        assert_eq!(w.player.health, w.player.max_health, "나는 다치지 않는다");
        wait(&mut w, 2.0);
        assert!(w.enemies[0].afflict.has(Element::Fire), "불바다의 화상");
        assert!(!w.enemies[2].afflict.has(Element::Fire));
        wait(&mut w, 8.0);
        assert!(w.pools().is_empty());
    }

    #[test]
    fn one_raid_hits_the_same_enemy_only_twice() {
        let mut w = ready(Perks::default(), &[[20.0, 0.0, 0.0]]);
        press(&mut w);
        for f in &mut w.barrage.falls {
            f.at = Vec3::new(20.0, 0.0, 0.0);
        }
        let mut hurt = 0;
        for _ in 0..200 {
            let before = lost(&w, 0);
            wait(&mut w, 1.0 / 60.0);
            // 화상의 작은 피해는 빼고 센다
            hurt += u32::from(lost(&w, 0) - before > 60);
        }
        assert_eq!(hurt, 2);
    }

    #[test]
    fn napalm_does_not_fall_under_a_roof() {
        // 조준한 곳이 지붕 아래면 부르지 못하고 대기도 돌지 않는다
        let mut w = ready(Perks::default(), &[]);
        roof(&mut w, 20.0, 60.0);
        press(&mut w);
        assert_eq!(w.incoming().count(), 0);
        assert!(w.skills().unwrap().0.wait <= 0.0);
        // 줄의 일부만 지붕에 걸리면 그 폭탄은 지붕 위에서 터진다
        let mut w = ready(Perks::default(), &[[18.0, 0.0, 0.0]]);
        roof(&mut w, 18.0, 10.0);
        press(&mut w);
        assert!(w.incoming().any(|i| i.at.z > 6.0));
        wait(&mut w, 3.2);
        assert_eq!(lost(&w, 0), 0, "지붕 아래의 적");
        // 하늘을 조준하면 부르지 못한다
        let mut w = ready(Perks::default(), &[]);
        w.player.pitch = 0.6;
        press(&mut w);
        assert_eq!(w.incoming().count(), 0);
    }

    #[test]
    fn marked_enemies_pull_the_bombs() {
        let mut w = ready(guided(), &[[8.0, 14.0, 0.0], [-19.0, -19.0, 0.0]]);
        w.mark_foe(0);
        w.mark_foe(1);
        press(&mut w);
        let on = |w: &World, i: usize| w.incoming().filter(|f| f.at == w.enemies[i].pos).count();
        wait(&mut w, 0.1);
        assert_eq!(
            (on(&w, 0), on(&w, 1)),
            (1, 0),
            "먼 적까지는 따라가지 않는다"
        );
        w.enemies[0].pos.y = 17.0;
        wait(&mut w, 3.2);
        assert!(lost(&w, 0) > 0, "움직여도 따라간다");
        // 표시하지 않았으면 줄 그대로
        let mut w = ready(Perks::default(), &[[8.0, 14.0, 0.0]]);
        w.mark_foe(0);
        press(&mut w);
        wait(&mut w, 3.2);
        assert_eq!(lost(&w, 0), 0);
    }

    #[test]
    fn support_also_falls_on_marked_enemies_in_the_open() {
        let perks = Perks {
            support: (1.0, 8.0, 150.0, 4.0),
            ..guided()
        };
        let foes = [[20.0, 0.0, 0.0], [20.0, 15.0, 0.0], [40.0, 0.0, 0.0]];
        let mut w = world(perks, &foes);
        roof(&mut w, 40.0, 10.0);
        w.mark_foe(1);
        w.mark_foe(2);
        assert_eq!(w.guide_marks().len(), 1, "지붕 아래의 적은 빼고");
        hit(&mut w, 0, 1, 1.0);
        assert_eq!(w.incoming().count(), 2);
        let before = (w.enemies[1].health, w.enemies[2].health);
        wait(&mut w, 1.2);
        assert!(w.enemies[1].health < before.0);
        assert_eq!(w.enemies[2].health, before.1);
    }

    #[test]
    fn marks_fade_and_only_the_newest_stay() {
        let foes = [
            [20.0, 0.0, 0.0],
            [20.0, 5.0, 0.0],
            [20.0, 10.0, 0.0],
            [20.0, 15.0, 0.0],
        ];
        let mut w = world(guided(), &foes);
        for i in 0..4 {
            w.mark_foe(i);
        }
        assert_eq!(w.marked(), [1, 2, 3]);
        wait(&mut w, 10.1);
        assert!(w.marked().is_empty());
    }
}
