//! 화면 신호 — 플레이어에게 일어난 일을 **화면에 붙는 그림**으로 알릴 때. 게임 결과를 바꾸지 않는다.
//!
//! | | |
//! |---|---|
//! | 한 번 | 일이 일어난 자리에서 [`World::cue`] — [`Cue::life`] 동안 보인다 |
//! | 켜 둔 동안 | [`World::cues`] 가 그때그때 상태를 보고 더한다. 액티브는 `Skill::look` 에 적는다 |
//! | 그리기 | `render.rs` 의 `cue_fx` 가 신호마다 그림 이름을 정한다. 그림이 없으면 아무것도 붙지 않는다 |
//!
//! 새 신호: [`Cue`] 에 하나 더하고 `cue_fx` 와 `fx::NAMES` 에 이름을 적는다.
//! 적 사이를 옮아가는 줄([`World::links`])도 여기에 있다.

use nexus_core::Vec3;

use super::World;
use crate::spec::Element;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    /// 회피 · 블링크 · 돌진.
    Dash,
    ShieldUp,
    ShieldBreak,
    Rewind,
    /// 적의 눈길을 끄는 동안.
    Taunt,
    /// 제트모드로 나는 동안.
    Jet,
    /// 힘이 솟는 동안 — 켜 두는 액티브와 버티기.
    Rage,
}

impl Cue {
    /// 한 번 나올 때의 길이 (초).
    #[must_use]
    pub fn life(self) -> f32 {
        match self {
            Self::Dash => 0.3,
            Self::Rewind => 0.4,
            _ => 0.5,
        }
    }
}

/// 신호가 보이는 때.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum When {
    /// 한 번 — 0 에서 1 로.
    Once(f32),
    /// 켜져 있다.
    Held,
}

/// 옮아가는 줄이 보이는 시간 (초) 과 한꺼번에 남기는 수.
const LINK_LIFE: f32 = 0.4;
const MAX_LINKS: usize = 16;

const SHIELD: [f32; 3] = [0.35, 0.8, 1.0];

/// 시각은 월드 시간.
#[derive(Clone, Debug, Default)]
pub(super) struct Cues {
    shown: Vec<(Cue, [f32; 3], f32)>,
    links: Vec<(Vec3, Vec3, Element, f32)>,
}

impl World {
    /// 신호를 한 번 낸다. 같은 신호가 나오던 중이면 처음부터.
    pub(super) fn cue(&mut self, cue: Cue, color: [f32; 3]) {
        let shown = &mut self.cues.shown;
        shown.retain(|c| c.0 != cue);
        shown.push((cue, color, self.time));
    }

    /// 실드의 신호.
    pub(super) fn shield_cue(&mut self, up: bool) {
        let cue = if up { Cue::ShieldUp } else { Cue::ShieldBreak };
        self.cue(cue, SHIELD);
    }

    /// 지금 보일 신호 — 중요한 것부터: 막 일어난 일(새것 먼저), 그다음 켜 둔 것.
    #[must_use]
    pub fn cues(&self) -> Vec<(Cue, When, [f32; 3])> {
        let once = self.cues.shown.iter().rev().filter_map(|(cue, color, at)| {
            let k = (self.time - at) / cue.life();
            (k < 1.0).then_some((*cue, When::Once(k.max(0.0)), *color))
        });
        let stand = (self.last_stand()).map(|_| (Cue::Rage, When::Held, [1.0, 0.15, 0.1]));
        let look = self.skill_look().map(|(cue, c)| (cue, When::Held, c));
        let adapt = (self.adapted()).then_some((Cue::ShieldUp, When::Held, [1.0, 0.8, 0.3]));
        once.chain(stand).chain(look).chain(adapt).collect()
    }

    /// 상태가 `from` 에서 `to` 로 옮았다.
    pub(super) fn trail(&mut self, from: Vec3, to: Vec3, element: Element) {
        let links = &mut self.cues.links;
        links.push((from, to, element, self.time));
        super::shots::keep_newest(links, MAX_LINKS);
    }

    /// 옮아가는 줄 — 두 끝과 속성, 지난 비율.
    pub fn links(&self) -> impl Iterator<Item = (Vec3, Vec3, Element, f32)> + '_ {
        self.cues.links.iter().filter_map(|(a, b, element, at)| {
            let k = (self.time - at) / LINK_LIFE;
            (k < 1.0).then_some((*a, *b, *element, k.max(0.0)))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::GameSpec;

    fn world() -> World {
        World::from_spec(&GameSpec::starter(), 1)
    }

    #[test]
    fn a_cue_plays_once_and_the_newest_comes_first() {
        let mut w = world();
        w.shield_cue(false);
        w.time += 0.2;
        w.cue(Cue::Dash, [1.0; 3]);
        let seen: Vec<Cue> = w.cues().iter().map(|c| c.0).collect();
        assert_eq!(seen, [Cue::Dash, Cue::ShieldBreak]);
        w.time += 0.31;
        assert!(w.cues().is_empty(), "둘 다 끝났다");
    }

    #[test]
    fn the_same_cue_starts_over_instead_of_piling_up() {
        let mut w = world();
        w.cue(Cue::Dash, [1.0; 3]);
        w.time += 0.2;
        w.cue(Cue::Dash, [1.0; 3]);
        assert_eq!(w.cues(), [(Cue::Dash, When::Once(0.0), [1.0; 3])]);
    }

    #[test]
    fn links_fade_and_never_pile_up() {
        let mut w = world();
        for _ in 0..40 {
            w.trail(Vec3::ZERO, Vec3::X, Element::Fire);
        }
        assert_eq!(w.links().count(), MAX_LINKS);
        w.time += LINK_LIFE;
        assert_eq!(w.links().count(), 0);
    }
}
