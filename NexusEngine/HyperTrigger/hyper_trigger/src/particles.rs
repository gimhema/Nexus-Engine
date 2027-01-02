//! 입자 이펙트를 게임에 잇는다 — 월드에서 생긴 일을 보고 뿌리고, 그릴 명령을 낸다.
//!
//! | | |
//! |---|---|
//! | 파일 | 프로젝트 `assets/fx/<이름>.fx.ron` 이 먼저, 없으면 내장(`hyper_trigger/fx`). 이름은 [`NAMES`]. F6 으로 다시 읽기 |
//! | 뿌리기 | [`Particles::follow`] — 월드를 한 tick 돌린 바로 뒤. 새로 생긴 `World::impacts` 와 나는 로켓을 본다 |
//! | 그리기 | [`Particles::draw`] — 모양 넷마다 드로우 콜 하나(렌더러가 같은 메쉬를 묶는다) |
//! | 한도 | [`budget`] — 낮음 160 · 높음 512. 먼 것은 덜 뿌린다 |
//!
//! 게임 규칙은 이것을 모른다 — 조각은 판정도 난수도 건드리지 않는다.
//! 플립북(`fx.rs`)과 나누는 기준: 한 장으로 되는 것은 플립북, 흩어지고 남는 것은 입자.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use nexus_core::Vec3;
use nexus_fx::{Budget, Effect, Look, Pool, Spot};
use nexus_render::RenderCommand;

use crate::bake::ProbeGrid;
use crate::perf::Quality;
use crate::render::{Meshes, lit_color, probe_factor, tinted};
use crate::sim::{ImpactKind, World};

const DIR: &str = "assets/fx";

/// 이펙트 이름과 내장 원본 — 차례가 곧 [`WALL`] · [`BLAST`] · [`ROCKET`] 번호다.
pub const NAMES: [(&str, &str); 3] = [
    ("wall_hit", include_str!("../fx/wall_hit.fx.ron")),
    ("blast", include_str!("../fx/blast.fx.ron")),
    ("rocket_trail", include_str!("../fx/rocket_trail.fx.ron")),
];
const WALL: usize = 0;
const BLAST: usize = 1;
const ROCKET: usize = 2;

/// 이보다 먼 곳(m)에서는 뿌리지 않는다 — 조각이 점보다 작다.
const FAR: f32 = 120.0;
/// 연기가 로켓 꽁무니에서 나오게 물리는 거리 (m).
const TAIL: f32 = 0.6;
/// 파편이 튕길 바닥을 찾는 깊이 (m).
const DROP: f32 = 8.0;

/// 품질마다의 한도.
#[must_use]
pub fn budget(quality: Quality) -> Budget {
    match quality {
        Quality::Low => Budget {
            max: 160,
            density: 0.5,
        },
        Quality::High => Budget {
            max: 512,
            density: 1.0,
        },
    }
}

/// 로켓처럼 곧게 날아가 터지는 탄인가 — 연기를 남긴다.
fn smokes(p: &crate::sim::Projectile) -> bool {
    p.shot.gravity <= 0.0 && p.shot.blast_radius > 0.0 && !p.shot.model.is_empty()
}

#[derive(Debug)]
pub struct Particles {
    pool: Pool,
    effects: [Arc<Effect>; NAMES.len()],
    project: Option<PathBuf>,
    /// 여기까지 본 `World::impact_count`.
    seen: u64,
    /// 마지막 tick 의 길이 (초).
    tick: f32,
}

impl Default for Particles {
    fn default() -> Self {
        Self {
            pool: Pool::new(budget(Quality::default())),
            effects: NAMES.map(|(_, text)| Arc::new(built_in(text))),
            project: None,
            seen: 0,
            tick: 0.0,
        }
    }
}

/// 내장 원본 — 시험이 지키므로 틀리면 빈 이펙트로 둔다.
fn built_in(text: &str) -> Effect {
    Effect::parse(text).unwrap_or_default()
}

impl Particles {
    /// 프로젝트의 원본을 (처음이면) 읽는다. 못 읽은 것은 내장을 쓰고 까닭을 돌려준다.
    pub fn ensure(&mut self, project: &Path) -> Vec<String> {
        if self.project.as_deref() == Some(project) {
            return Vec::new();
        }
        self.project = Some(project.to_owned());
        self.pool.clear();
        let mut notes = Vec::new();
        for (slot, (name, text)) in self.effects.iter_mut().zip(NAMES) {
            let path = project.join(DIR).join(format!("{name}.fx.ron"));
            let own = path.is_file().then(|| {
                std::fs::read_to_string(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|t| Effect::parse(&t))
            });
            *slot = Arc::new(match own {
                Some(Ok(e)) => e,
                Some(Err(e)) => {
                    notes.push(format!("입자 이펙트 {name} 을 쓰지 못함 — {e}"));
                    built_in(text)
                }
                None => built_in(text),
            });
        }
        notes
    }

    /// 다음 [`ensure`](Self::ensure) 에서 다시 읽는다.
    pub fn reload(&mut self) {
        self.project = None;
    }

    pub fn set_quality(&mut self, quality: Quality) {
        self.pool.set_budget(budget(quality));
    }

    /// 월드를 새로 세웠다 — 남은 조각을 지운다.
    pub fn restart(&mut self) {
        self.pool.clear();
        self.seen = 0;
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.pool.particles().len()
    }

    /// 월드의 한 tick 을 따라간다 — 있던 조각을 움직이고 새로 뿌린다.
    pub fn follow(&mut self, w: &World, dt: f32, probes: Option<&ProbeGrid>, character: Vec3) {
        self.pool.step(dt);
        self.tick = dt;
        let eye = w.player.eye();
        let light = |at: Vec3| {
            // 벽 속 프로브는 어두워 조각이 새까매진다 — 바닥 밝기를 둔다
            probe_factor(probes, at, character).max(Vec3::splat(0.15))
        };
        let new = usize::try_from(w.impact_count.saturating_sub(self.seen)).unwrap_or(usize::MAX);
        self.seen = w.impact_count;
        for i in &w.impacts[w.impacts.len().saturating_sub(new)..] {
            let (n, radius) = match i.kind {
                ImpactKind::Wall => (WALL, 1.0),
                ImpactKind::Blast(r) => (BLAST, r),
                _ => continue,
            };
            if i.pos.distance(eye) > FAR {
                continue;
            }
            let pos = i.pos + i.normal * 0.03;
            let effect = &self.effects[n];
            let spot = Spot {
                pos,
                dir: i.normal,
                radius,
                // 면에 붙은 자리는 그늘져 읽힌다 — 이펙트가 퍼지는 만큼 앞에서 잰다
                light: light(pos + i.normal * (0.3 + 0.25 * radius)),
                floor: (effect.bounces())
                    .then(|| w.ground_below(pos + Vec3::Z * 0.05, DROP))
                    .flatten(),
                seed: i.seed,
            };
            self.pool.burst(effect, &spot);
        }
        for p in w.projectiles.iter().filter(|p| smokes(p)) {
            let flown = p.vel.length() * p.age - TAIL;
            if flown <= 0.0 || p.pos.distance(eye) > FAR {
                continue;
            }
            let dir = p.vel.normalize_or(Vec3::X);
            // 그림은 총구에서 나와 실제 길로 모인다 — 연기도 그림을 따른다
            let shown = |pos: Vec3, age: f32| pos + p.offset * p.joining(age) - dir * TAIL;
            let pos = shown(p.pos, p.age);
            let spot = Spot {
                pos,
                dir: -dir,
                radius: 1.0,
                light: light(pos),
                floor: None,
                // 나는 동안 바뀌지 않는 값 — 간격마다의 번호는 저쪽에서 섞는다
                seed: p.vel.x.to_bits() ^ p.vel.y.to_bits().rotate_left(13),
            };
            let from = shown(p.prev_pos, p.age - dt);
            self.pool.trail(&self.effects[ROCKET], &spot, from, flown);
        }
    }

    /// 그릴 명령을 낸다. `alpha` 는 직전 tick 과 지금 사이 (보간).
    pub fn draw(&self, eye: Vec3, alpha: f32, meshes: Meshes, out: &mut Vec<RenderCommand>) {
        let back = (1.0 - alpha) * self.tick;
        // 같은 메쉬끼리 이어서 내야 렌더러가 한 번에 그린다
        for look in Look::ALL {
            let mesh = match look {
                Look::Puff => meshes.ball,
                Look::Chip => meshes.chip,
                Look::Fire => meshes.ball_glow,
                Look::Spark => meshes.spark,
            };
            for p in self.pool.particles().iter().filter(|p| p.look() == look) {
                let Some(m) = p.transform(eye, back) else {
                    continue;
                };
                let color = if look.lit() {
                    lit_color(p.color(), p.light)
                } else {
                    p.color()
                };
                out.push(tinted(mesh, m, color));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::GameSpec;
    use nexus_render::MeshId;

    const DT: f32 = 1.0 / 60.0;

    #[test]
    fn every_built_in_effect_reads_and_fits_the_low_budget() {
        for (name, text) in NAMES {
            let e = Effect::parse(text).unwrap_or_else(|m| panic!("{name}: {m}"));
            let count: u32 = e.emitters.iter().map(|e| e.count).sum();
            assert!(
                count as usize <= budget(Quality::Low).max / 2,
                "{name} 하나가 낮은 품질의 절반을 넘는다"
            );
            for e in &e.emitters {
                assert_eq!(e.size.last(), Some(&0.0), "{name} — 끝에서 툭 사라진다");
            }
        }
    }

    /// 로켓을 계속 쏜다.
    fn battle(quality: Quality) -> (Particles, World, usize) {
        let mut spec = GameSpec::starter();
        for w in &mut spec.weapons {
            w.shot.speed = 30.0;
            w.shot.blast_radius = 4.0;
            w.shot.model = String::from("projectile_rocket");
        }
        let mut w = World::from_spec(&spec, 1);
        let mut fx = Particles::default();
        fx.set_quality(quality);
        let mut most = 0;
        let fire = crate::sim::Controls {
            fire: true,
            ..crate::sim::Controls::default()
        };
        for _ in 0..240 {
            w.step(DT, &fire);
            fx.follow(&w, DT, None, Vec3::ONE);
            most = most.max(fx.len());
        }
        (fx, w, most)
    }

    #[test]
    fn a_rocket_fight_stays_in_budget_and_settles_down() {
        for q in [Quality::Low, Quality::High] {
            let (mut fx, mut w, most) = battle(q);
            assert!(most > 20 && most <= budget(q).max, "{q:?} {most}");
            let rest = crate::sim::Controls::default();
            for _ in 0..600 {
                w.step(DT, &rest);
                fx.follow(&w, DT, None, Vec3::ONE);
                if w.impacts.is_empty() && w.projectiles.is_empty() {
                    fx.pool.step(DT);
                }
            }
            assert!(fx.len() < most / 2, "{q:?} 쏘기를 멈추면 줄어든다");
            fx.restart();
            assert_eq!(fx.len(), 0);
        }
    }

    #[test]
    fn pieces_of_one_shape_are_drawn_together() {
        let (fx, w, _) = battle(Quality::High);
        let id = MeshId::from_index;
        let meshes = Meshes {
            lit: id(0),
            glow: id(1),
            shadow: id(2),
            ball: id(3),
            ball_glow: id(4),
            chip: id(5),
            spark: id(6),
        };
        let mut out = Vec::new();
        fx.draw(w.player.eye(), 0.0, meshes, &mut out);
        let order: Vec<MeshId> = out
            .iter()
            .map(|c| match c {
                RenderCommand::DrawMesh { mesh, .. } => *mesh,
                other => panic!("{other:?}"),
            })
            .collect();
        let runs = 1 + order.windows(2).filter(|p| p[0] != p[1]).count();
        assert!(order.len() > 10 && runs <= 4, "{} {runs}", order.len());
    }
}
