//! 이펙트 재생 (FX) — **캔버스가 구워 둔 플립북**을 시뮬레이션 이벤트에 맞춰 띄운다.
//!
//! # 나눔
//!
//! | 캔버스(WorldCanvas)가 정함 — 어떻게 보이나 | 엔진(여기)이 정함 — 언제·어디에 |
//! |---|---|
//! | 프레임 그림·수·속도, 방향 수, 되풀이 여부 (`.sheet.ron`) | 어떤 이벤트에 띄우나 (스킬 `*_fx`·버프 `aura_fx`) |
//! | 빛·번짐·연기 같은 비싼 표현 (구울 때 다 끝낸다) | 위치 (유닛·겨눈 곳·투사체), 따라가기, 높이 기준 |
//! | | 크기·색·섞는 방식·놓이는 자리 (`display.ron` 의 `effects`) |
//!
//! **실행 중에 입자를 계산하지 않는다** — 이펙트 하나가 화면에서 사각형 한 장이다(저사양 목표).
//! 변화는 데이터로 준다: 색(`color`)·크기·바닥 그림 무작위 회전(`spin`).
//!
//! # 언제 뜨나
//!
//! | 이벤트 | 이펙트 |
//! |---|---|
//! | `SkillUsed { unit, skill, at }` | 스킬 `cast_fx` — 시전자에게 · `area_fx` — 겨눈 곳(`fit_area` 면 판정 원 크기) |
//! | `Damaged { attacker, target, skill }` | 스킬 `hit_fx` — 맞은 유닛에게, 친 쪽에서 맞은 쪽 방향 |
//! | 투사체가 날아가는 동안 | 스킬 `projectile_fx` — 없으면 빛나는 네모 |
//! | 버프가 걸려 있는 동안 | 버프 `aura_fx` — 되풀이 |
//!
//! 이벤트로 뜬 이펙트는 시트를 **한 바퀴** 재생하고 사라진다(되풀이 시트여도). 시간은 시뮬레이션
//! 시각으로 센다 — 일시정지하면 이펙트도 멈추고, 결정적이다. 시뮬레이션은 이펙트를 모른다
//! (`nexus-sim` 에 그림 개념이 들어가지 않는다 — 단계 2 에서 서버가 판정을 가져가도 그대로다).
//!
//! # 놓이는 자리 (`FxPlace`)
//!
//! - `Ground` — 바닥에 눕는다(장판·마법진). 지면 층, 캐릭터 밑. `fit_area` 면 지름을 판정 원에 맞춘다.
//! - `Stand` — 세상 속에 선다. 오브젝트 층에서 깊이로 앞의 벽·캐릭터에 가린다.
//! - `Top` — 늘 위에 선다(타격 섬광·시전 빛). 표시 층.
//!
//! 셋 다 깊이를 **쓰지 않는다**(렌더러 `QuadBlend`) — 이펙트끼리·뒤의 것을 가리지 않는다.
//! 그래서 [`draw`] 는 그 프레임의 다른 그림을 다 낸 뒤에 부른다.

use std::time::Duration;

use nexus_core::{Entity, Vec2, Vec3};
use nexus_render::{
    DEPTH_LAYER, DrawLayer, PointLight, QuadBlend, RenderCommand, SpriteAnchor, TextureId, UvRect,
};

use crate::game_data::{FxBlend, FxFile, FxPlace};

/// 한 프레임에 이펙트가 낼 수 있는 빛 수 — 밝은 것부터. 렌더러 전체 상한(64)을 가로등·플레이어 빛과 나눠 쓴다.
pub(crate) const MAX_FX_LIGHTS: usize = 16;

/// 바닥 이펙트의 빛을 땅에서 띄우는 높이 (m) — 땅에 딱 붙으면 바닥만 비추고 서 있는 것은 어둡다.
const GROUND_LIGHT_LIFT: f32 = 0.4;

/// 한 번에 떠 있을 수 있는 이벤트 이펙트 수 — 넘치면 가장 오래된 것부터 버린다 (저사양 상한).
pub(crate) const MAX_ACTIVE: usize = 128;

/// 시트를 아직 읽지 못한 이펙트를 들고 있을 최대 시간.
const UNKNOWN_LIFE: Duration = Duration::from_secs(2);

/// 바닥 그림을 땅에서 띄우는 깊이 편향 — 지형 그림(타일·데칼) 위.
const BIAS_GROUND: f32 = 6.0 * DEPTH_LAYER;
/// 서는 그림의 깊이 편향 — 같은 자리 유닛보다 조금 앞.
const BIAS_STAND: f32 = 4.0 * DEPTH_LAYER;

/// 떠 있는 이벤트 이펙트 하나.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Active {
    /// `display.ron` 의 `effects` 번호.
    pub(crate) effect: u32,
    /// 생긴 자리 (월드 m). 따라가는 이펙트는 유닛이 사라지면 여기 남는다.
    pub(crate) at: Vec2,
    /// 붙은 유닛 — `follow` 인 이펙트가 따라간다.
    pub(crate) unit: Option<Entity>,
    /// 월드 방향 (라디안) — 방향이 여럿인 시트의 행을 고른다.
    pub(crate) heading: f32,
    /// 바닥 그림의 지름 (`fit_area` — 판정 원). 없으면 `size`.
    pub(crate) diameter: Option<f32>,
    /// 생긴 시뮬레이션 시각.
    pub(crate) born: Duration,
    /// 바닥 그림의 무작위 회전 (`spin`) — [`Effects::spawn`] 이 채운다.
    pub(crate) turn: f32,
}

/// 떠 있는 이벤트 이펙트들 — `PlaySession` 이 하나 든다.
#[derive(Debug, Default)]
pub(crate) struct Effects {
    list: Vec<Active>,
    /// 지금까지 띄운 수 — `spin` 회전을 고르는 결정적 순번 (시뮬레이션 난수는 쓰지 않는다: 화면만의 일).
    spawned: u32,
}

impl Effects {
    /// 이펙트를 띄운다. 상한을 넘으면 가장 오래된 것을 버린다.
    pub(crate) fn spawn(&mut self, mut fx: Active) {
        self.spawned = self.spawned.wrapping_add(1);
        fx.turn = spin_angle(self.spawned);
        if self.list.len() >= MAX_ACTIVE {
            self.list.remove(0);
        }
        self.list.push(fx);
    }

    /// 다 재생한 것을 치운다 — `life` 는 이펙트 번호의 한 바퀴 길이 (시트를 모르면 `None`).
    pub(crate) fn retain(&mut self, now: Duration, life: impl Fn(u32) -> Option<Duration>) {
        self.list
            .retain(|a| now.saturating_sub(a.born) < life(a.effect).unwrap_or(UNKNOWN_LIFE));
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &Active> {
        self.list.iter()
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.list.len()
    }
}

/// `n` 번째 이펙트의 바닥 회전 — 황금각으로 돌려 이웃한 것끼리 겹치지 않게.
fn spin_angle(n: u32) -> f32 {
    const GOLDEN: f32 = 2.399_963_1;
    (n as f32 * GOLDEN) % std::f32::consts::TAU
}

/// 재생 `age` 의 칸 — 되풀이가 아니면 다 재생했을 때 `None`.
pub(crate) fn frame_at(
    age: Duration,
    frames: u32,
    frame_time: Duration,
    looping: bool,
) -> Option<u32> {
    let frames = frames.max(1);
    let step = frame_time.as_secs_f64().max(1e-3);
    let index = (age.as_secs_f64() / step) as u64;
    if looping {
        Some((index % u64::from(frames)) as u32)
    } else {
        u32::try_from(index).ok().filter(|i| *i < frames)
    }
}

/// 그릴 이펙트 한 장 — 위치·칸은 부르는 쪽이 정해 둔다.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Draw<'a> {
    pub(crate) def: &'a FxFile,
    pub(crate) texture: TextureId,
    pub(crate) uv: UvRect,
    /// 칸의 가로 ÷ 세로.
    pub(crate) aspect: f32,
    /// 서는 그림: 가운데의 월드 자리 (z 포함). 바닥 그림: 땅 위 가운데.
    pub(crate) pos: Vec3,
    /// 바닥 그림의 회전 (라디안).
    pub(crate) rotation: f32,
    /// 바닥 그림의 지름 — 없으면 `size`.
    pub(crate) diameter: Option<f32>,
    /// 주변을 비추는 빛 — [`light_at`] 이 만든다.
    pub(crate) light: Option<PointLight>,
}

/// 이펙트가 지금 내는 빛 (`light` 칸이 있을 때).
///
/// - `progress`: 한 번 재생이면 재생한 비율(0~1) — 처음에 가장 밝고 끝으로 갈수록 꺼진다. 되풀이면 `None` — 고르게.
/// - `frame`: 홀수 칸에서 `flicker` 만큼 어두워진다 (그림의 불꽃과 박자를 맞춘다).
/// - 세기에 `opacity` 도 곱한다 — 흐리게 쓴 이펙트는 빛도 약하다.
pub(crate) fn light_at(
    def: &FxFile,
    pos: Vec3,
    progress: Option<f32>,
    frame: u32,
) -> Option<PointLight> {
    let l = def.light?;
    let fade = progress.map_or(1.0, |p| (1.0 - p.clamp(0.0, 1.0)).powf(1.5));
    let flicker = if frame % 2 == 1 { 1.0 - l.flicker } else { 1.0 };
    let intensity = l.intensity * fade * flicker * def.opacity;
    if intensity <= 0.01 {
        return None;
    }
    let pos = match def.place {
        FxPlace::Ground => pos + Vec3::Z * GROUND_LIGHT_LIFT,
        FxPlace::Stand | FxPlace::Top => pos,
    };
    let (r, g, b) = l.color;
    Some(PointLight {
        pos,
        color: [r, g, b],
        radius: l.radius,
        intensity,
    })
}

/// 이펙트를 낸다 — 자리마다 층을, 섞는 방식마다 `SetBlend` 를 바꾸고 끝에 오브젝트 층·보통 방식으로 되돌린다.
/// 그 프레임의 다른 월드 그림을 **다 낸 뒤에** 부를 것 (이펙트는 깊이를 쓰지 않는다).
pub(crate) fn draw(items: &[Draw<'_>], out: &mut Vec<RenderCommand>) {
    if items.is_empty() {
        return;
    }
    // 빛 — 밝은 것(세기 × 반지름)부터 상한까지. 조명이 꺼진 장면이면 렌더러가 무시한다.
    let mut lights: Vec<PointLight> = items.iter().filter_map(|d| d.light).collect();
    lights.sort_by(|a, b| (b.intensity * b.radius).total_cmp(&(a.intensity * a.radius)));
    out.extend(
        lights
            .into_iter()
            .take(MAX_FX_LIGHTS)
            .map(RenderCommand::AddLight),
    );
    let mut state: Option<(DrawLayer, QuadBlend)> = None;
    for place in [FxPlace::Ground, FxPlace::Stand, FxPlace::Top] {
        for d in items.iter().filter(|d| d.def.place == place) {
            let layer = match place {
                FxPlace::Ground => DrawLayer::Ground,
                FxPlace::Stand => DrawLayer::Object,
                FxPlace::Top => DrawLayer::Overlay,
            };
            let blend = match d.def.blend {
                FxBlend::Additive => QuadBlend::Additive,
                FxBlend::Alpha => QuadBlend::Alpha,
            };
            if state != Some((layer, blend)) {
                out.push(RenderCommand::SetLayer(layer));
                out.push(RenderCommand::SetBlend(blend));
                state = Some((layer, blend));
            }
            let tint = d.def.tint();
            match place {
                FxPlace::Ground => {
                    let width = d.diameter.unwrap_or(d.def.size);
                    out.push(RenderCommand::DrawRect {
                        center: d.pos.truncate(),
                        size: Vec2::new(width, width / d.aspect.max(1e-3)),
                        rotation: d.rotation,
                        z: d.pos.z,
                        depth_bias: BIAS_GROUND,
                        color: tint,
                        uv: d.uv,
                        texture: d.texture,
                    });
                }
                FxPlace::Stand | FxPlace::Top => {
                    out.push(RenderCommand::DrawSprite {
                        pos: d.pos,
                        size: Vec2::new(d.def.size * d.aspect, d.def.size),
                        anchor: SpriteAnchor::Center,
                        depth_bias: BIAS_STAND,
                        uv: d.uv,
                        texture: d.texture,
                        tint,
                    });
                }
            }
        }
    }
    out.push(RenderCommand::SetBlend(QuadBlend::Normal));
    out.push(RenderCommand::SetLayer(DrawLayer::Object));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fx(place: FxPlace, blend: FxBlend) -> FxFile {
        ron::from_str::<FxFile>(&format!(
            "(sheet: \"a.sheet.ron\", size: 2.0, place: {place:?}, blend: {blend:?})"
        ))
        .unwrap()
    }

    #[test]
    fn a_one_shot_clip_ends_and_a_looping_one_wraps() {
        let ft = Duration::from_millis(50);
        assert_eq!(frame_at(Duration::ZERO, 4, ft, false), Some(0));
        assert_eq!(frame_at(Duration::from_millis(160), 4, ft, false), Some(3));
        assert_eq!(
            frame_at(Duration::from_millis(200), 4, ft, false),
            None,
            "다 재생"
        );
        assert_eq!(
            frame_at(Duration::from_millis(210), 4, ft, true),
            Some(0),
            "되풀이"
        );
    }

    #[test]
    fn spawned_effects_are_capped_and_cleared_when_played_out() {
        let mut e = Effects::default();
        let one = |born_ms: u64| Active {
            effect: 1,
            at: Vec2::ZERO,
            unit: None,
            heading: 0.0,
            diameter: None,
            born: Duration::from_millis(born_ms),
            turn: 0.0,
        };
        for i in 0..(MAX_ACTIVE as u64 + 10) {
            e.spawn(one(i));
        }
        assert_eq!(e.len(), MAX_ACTIVE, "상한");
        assert_eq!(
            e.iter().next().unwrap().born,
            Duration::from_millis(10),
            "오래된 것부터 버린다"
        );
        // 한 바퀴 300ms — 시각 400ms 면 born 100ms 이하가 사라진다
        e.retain(Duration::from_millis(400), |_| {
            Some(Duration::from_millis(300))
        });
        assert!(e.iter().all(|a| a.born > Duration::from_millis(100)));
        // 시트를 모르면 2초까지 든다
        e.retain(Duration::from_millis(2000), |_| None);
        assert!(e.len() > 0);
        e.retain(Duration::from_secs(10), |_| None);
        assert_eq!(e.len(), 0);
    }

    /// 빛은 한 번 재생이면 끝으로 갈수록 꺼지고, 홀수 칸에서 깜빡이며, 밝은 것부터 상한까지만 낸다.
    #[test]
    fn an_effect_light_fades_flickers_and_is_capped() {
        let mut def = fx(FxPlace::Ground, FxBlend::Additive);
        assert!(
            light_at(&def, Vec3::ZERO, Some(0.0), 0).is_none(),
            "light 칸이 없으면 빛도 없다"
        );
        def.light = Some(crate::game_data::FxLightFile {
            color: (1.0, 0.6, 0.2),
            radius: 3.0,
            intensity: 2.0,
            flicker: 0.5,
        });
        let start = light_at(&def, Vec3::ZERO, Some(0.0), 0).unwrap();
        assert_eq!(start.intensity, 2.0);
        assert!(start.pos.z > 0.0, "바닥 이펙트의 빛은 땅에서 띄운다");
        let mid = light_at(&def, Vec3::ZERO, Some(0.5), 0).unwrap();
        assert!(mid.intensity < start.intensity);
        assert!(
            light_at(&def, Vec3::ZERO, Some(1.0), 0).is_none(),
            "다 재생하면 꺼짐"
        );
        let odd = light_at(&def, Vec3::ZERO, None, 1).unwrap();
        assert_eq!(odd.intensity, 1.0, "깜빡임 0.5");
        // 상한 — 밝은 것부터
        let item = |i: f32| Draw {
            def: &def,
            texture: TextureId::WHITE,
            uv: UvRect::FULL,
            aspect: 1.0,
            pos: Vec3::ZERO,
            rotation: 0.0,
            diameter: None,
            light: Some(PointLight {
                pos: Vec3::ZERO,
                color: [1.0; 3],
                radius: 1.0,
                intensity: i,
            }),
        };
        let items: Vec<_> = (0..(MAX_FX_LIGHTS + 4))
            .map(|i| item(i as f32 + 1.0))
            .collect();
        let mut out = Vec::new();
        draw(&items, &mut out);
        let lights: Vec<f32> = out
            .iter()
            .filter_map(|c| match c {
                RenderCommand::AddLight(l) => Some(l.intensity),
                _ => None,
            })
            .collect();
        assert_eq!(lights.len(), MAX_FX_LIGHTS);
        assert_eq!(lights[0], (MAX_FX_LIGHTS + 4) as f32, "가장 밝은 것이 먼저");
    }

    #[test]
    fn effects_go_to_their_layer_and_blend_and_restore_the_state() {
        let ground = fx(FxPlace::Ground, FxBlend::Alpha);
        let top = fx(FxPlace::Top, FxBlend::Additive);
        let d = |def| Draw {
            def,
            texture: TextureId::WHITE,
            uv: UvRect::FULL,
            aspect: 1.0,
            pos: Vec3::ZERO,
            rotation: 0.0,
            diameter: Some(4.0),
            light: None,
        };
        let mut out = Vec::new();
        // 내는 순서와 상관없이 바닥 → 위
        draw(&[d(&top), d(&ground)], &mut out);
        let states: Vec<_> = out
            .iter()
            .filter(|c| matches!(c, RenderCommand::SetLayer(_) | RenderCommand::SetBlend(_)))
            .collect();
        assert!(matches!(
            states[0],
            RenderCommand::SetLayer(DrawLayer::Ground)
        ));
        assert!(matches!(
            states[1],
            RenderCommand::SetBlend(QuadBlend::Alpha)
        ));
        assert!(matches!(
            states[2],
            RenderCommand::SetLayer(DrawLayer::Overlay)
        ));
        assert!(matches!(
            states[3],
            RenderCommand::SetBlend(QuadBlend::Additive)
        ));
        assert!(matches!(
            out[out.len() - 2],
            RenderCommand::SetBlend(QuadBlend::Normal)
        ));
        assert!(matches!(
            out[out.len() - 1],
            RenderCommand::SetLayer(DrawLayer::Object)
        ));
        // 바닥 그림은 지름(판정 원)으로, 서는 그림은 size 높이로
        assert!(out.iter().any(
            |c| matches!(c, RenderCommand::DrawRect { size, .. } if *size == Vec2::new(4.0, 4.0))
        ));
        assert!(out.iter().any(
            |c| matches!(c, RenderCommand::DrawSprite { size, .. } if *size == Vec2::new(2.0, 2.0))
        ));
    }
}
