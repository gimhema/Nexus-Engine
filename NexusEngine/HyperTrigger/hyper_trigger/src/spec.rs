//! 게임 명세 — 프롬프트가 만드는 것, 엔진이 조립하는 것.
//!
//! HyperTrigger 의 게임은 **코드가 아니라 이 데이터**다. Claude 는 이 형식의 JSON 을 돌려주고
//! ([`crate::generate`]), 엔진은 그것을 읽어 월드를 세운다 ([`crate::sim::World::from_spec`]).
//! 그래서 생성 결과는 늘 엔진이 아는 범위 안에 있고, 다시 빌드할 필요가 없다.
//!
//! 규약은 엔진 전체와 같다 — **미터, Z-up**, 바닥 윗면이 `z = 0`. 방향은 도(°)로 적는다
//! (사람과 모델이 읽기 쉽게, `0 = +X`, 반시계가 +). 색은 sRGB `0..1`.
//!
//! 필드 문서(`///`)는 그대로 JSON 스키마 설명이 되어 모델에게 간다 — 뜻을 바꾸면 설명도 고칠 것.
//!
//! 읽은 명세는 [`GameSpec::sanitize`] 가 한 번 다듬는다(개수 상한·음수 크기·빈 무기 목록).
//! 모델이 엉뚱한 값을 내도 엔진이 죽지 않게 하는 마지막 문이다.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// 블록 최대 개수 — 넘치면 뒤를 버린다.
pub const MAX_BLOCKS: usize = 3000;
/// 적 최대 수.
pub const MAX_ENEMIES: usize = 150;
/// 광원 최대 수 (렌더러 한도보다 작게 — 총구 섬광 자리를 남긴다).
pub const MAX_LIGHTS: usize = 48;
/// 무기 최대 수 (숫자키 1~9).
pub const MAX_WEAPONS: usize = 9;
/// 월드 좌표 한계 (m) — 원점에서 이보다 먼 것은 잘라 넣는다.
pub const WORLD_LIMIT: f32 = 1000.0;

/// 게임 하나.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GameSpec {
    /// 게임 제목 (짧게).
    pub title: String,
    /// 한두 문장 소개 — 플레이어에게 보인다.
    pub description: String,
    pub environment: Environment,
    pub player: PlayerSpec,
    /// 플레이어가 가진 무기. 첫 번째를 들고 시작하고 숫자키 1~9 로 바꾼다. 1~9개.
    pub weapons: Vec<WeaponSpec>,
    /// 레벨 지형 — 축 정렬 상자들. 바닥·벽·기둥·계단·엄폐물 전부 상자다.
    /// 플레이어가 서 있을 바닥 상자를 반드시 넣는다 (윗면 z = 0 이 기본 바닥).
    pub blocks: Vec<BlockSpec>,
    pub enemies: Vec<EnemySpec>,
    /// 점광원. 어두운 장면(ambient 가 낮을 때)에서 분위기를 만든다.
    pub lights: Vec<LightSpec>,
    pub goal: GoalSpec,
}

/// 하늘·조명.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Environment {
    /// 하늘(배경) 색, sRGB 0..1.
    pub sky_color: [f32; 3],
    /// 주변광 색, sRGB 0..1. 낮은 [1,1,1], 밤은 [0.15,0.15,0.25] 처럼 어둡게.
    pub ambient: [f32; 3],
}

/// 플레이어.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PlayerSpec {
    /// 시작 위치 — 발 밑 [x, y, z] (m). 바닥 상자 윗면 위에 둔다.
    pub spawn: [f32; 3],
    /// 시작 방향 (도, 0 = +X, 반시계가 +).
    pub yaw_deg: f32,
    /// 최대 체력.
    pub health: u32,
    /// 걷는 속도 (m/s, 보통 5~8).
    pub move_speed: f32,
    /// 점프 초속도 (m/s, 보통 5~7). 0 이면 점프 없음.
    pub jump_speed: f32,
}

/// 무기 하나 — 모두 즉발(히트스캔).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WeaponSpec {
    pub name: String,
    /// 한 발(산탄이면 한 알) 피해.
    pub damage: u32,
    /// 초당 발사 수 (권총 3, 소총 8, 산탄총 1.2 정도).
    pub fire_rate: f32,
    /// 사거리 (m).
    pub range: f32,
    /// 탄 퍼짐 (도). 0 이면 정확.
    pub spread_deg: f32,
    /// 한 번에 나가는 알 수 (산탄총 6~10, 나머지 1).
    pub pellets: u32,
    /// 총 색 (화면 오른쪽 아래 총 모형), sRGB 0..1.
    pub color: [f32; 3],
}

/// 축 정렬 상자 — 지형 한 조각.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BlockSpec {
    /// 상자 중심 [x, y, z] (m).
    pub center: [f32; 3],
    /// 크기 [가로 x, 세로 y, 높이 z] (m). 바닥은 예: center [0,0,-0.5], size [60,60,1].
    pub size: [f32; 3],
    /// 색, sRGB 0..1.
    pub color: [f32; 3],
}

/// 적 하나. 플레이어를 보면 다가와 쏜다(히트스캔).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EnemySpec {
    pub name: String,
    /// 시작 위치 — 발 밑 [x, y, z] (m).
    pub pos: [f32; 3],
    pub health: u32,
    /// 이동 속도 (m/s). 0 이면 제자리에서만 쏘는 포탑.
    pub speed: f32,
    /// 한 발 피해.
    pub damage: u32,
    /// 쏘는 거리 (m).
    pub attack_range: f32,
    /// 초당 공격 수.
    pub fire_rate: f32,
    /// 명중률 0..1 (가까울수록 이 값에 가깝다).
    pub accuracy: f32,
    /// 키 (m, 사람 1.8). 폭은 키의 0.4배.
    pub height: f32,
    /// 몸 색, sRGB 0..1.
    pub color: [f32; 3],
}

/// 점광원.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LightSpec {
    /// 위치 [x, y, z] (m).
    pub pos: [f32; 3],
    /// 색, sRGB 0..1.
    pub color: [f32; 3],
    /// 빛이 닿는 거리 (m).
    pub radius: f32,
    /// 세기 (보통 1~3).
    pub intensity: f32,
}

/// 이기는 조건의 종류.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum GoalKind {
    /// 적을 모두 쓰러뜨린다.
    KillAll,
    /// 목표 지점(center, radius)에 닿는다.
    Reach,
    /// seconds 초 동안 살아남는다.
    Survive,
}

/// 이기는 조건.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GoalSpec {
    pub kind: GoalKind,
    /// Reach 의 목표 지점 [x, y, z] (그 밖의 종류는 아무 값).
    pub center: [f32; 3],
    /// Reach 의 반경 (m).
    pub radius: f32,
    /// Survive 의 시간 (초).
    pub seconds: f32,
    /// 화면에 보일 목표 설명 (예: "모든 적을 처치하라").
    pub text: String,
}

impl GameSpec {
    /// 새 프로젝트의 시작 게임 — 작은 연습장. 프롬프트 없이도 바로 돌려 볼 수 있게.
    #[must_use]
    pub fn starter() -> Self {
        let floor = [0.32, 0.34, 0.38];
        let wall = [0.55, 0.57, 0.62];
        let crate_c = [0.62, 0.45, 0.26];
        let mut blocks = vec![BlockSpec {
            center: [0.0, 0.0, -0.5],
            size: [40.0, 40.0, 1.0],
            color: floor,
        }];
        // 둘레 벽
        for (center, size) in [
            ([0.0, 20.5, 2.0], [42.0, 1.0, 4.0]),
            ([0.0, -20.5, 2.0], [42.0, 1.0, 4.0]),
            ([20.5, 0.0, 2.0], [1.0, 40.0, 4.0]),
            ([-20.5, 0.0, 2.0], [1.0, 40.0, 4.0]),
        ] {
            blocks.push(BlockSpec {
                center,
                size,
                color: wall,
            });
        }
        // 엄폐물·단
        for (center, size) in [
            ([6.0, 3.0, 0.6], [1.2, 1.2, 1.2]),
            ([6.0, -4.0, 0.6], [1.2, 3.0, 1.2]),
            ([12.0, 0.0, 1.0], [4.0, 6.0, 2.0]),
            ([-8.0, 8.0, 1.5], [2.0, 2.0, 3.0]),
            ([-8.0, -8.0, 1.5], [2.0, 2.0, 3.0]),
        ] {
            blocks.push(BlockSpec {
                center,
                size,
                color: crate_c,
            });
        }
        let enemy = |name: &str, pos: [f32; 3]| EnemySpec {
            name: name.to_owned(),
            pos,
            health: 60,
            speed: 2.5,
            damage: 6,
            attack_range: 18.0,
            fire_rate: 0.8,
            accuracy: 0.45,
            height: 1.8,
            color: [0.78, 0.24, 0.22],
        };
        Self {
            title: String::from("연습장"),
            description: String::from(
                "벽으로 둘러싸인 작은 연습장. 프롬프트로 원하는 게임을 설명해 보세요.",
            ),
            environment: Environment {
                sky_color: [0.52, 0.68, 0.86],
                ambient: [1.0, 1.0, 1.0],
            },
            player: PlayerSpec {
                spawn: [-15.0, 0.0, 0.0],
                yaw_deg: 0.0,
                health: 100,
                move_speed: 6.0,
                jump_speed: 6.0,
            },
            weapons: vec![
                WeaponSpec {
                    name: String::from("소총"),
                    damage: 18,
                    fire_rate: 8.0,
                    range: 120.0,
                    spread_deg: 0.8,
                    pellets: 1,
                    color: [0.2, 0.22, 0.25],
                },
                WeaponSpec {
                    name: String::from("산탄총"),
                    damage: 9,
                    fire_rate: 1.2,
                    range: 30.0,
                    spread_deg: 6.0,
                    pellets: 8,
                    color: [0.42, 0.28, 0.18],
                },
            ],
            blocks,
            enemies: vec![
                enemy("경비병 1", [14.0, 6.0, 0.0]),
                enemy("경비병 2", [14.0, -6.0, 0.0]),
                enemy("경비병 3", [12.0, 0.0, 2.0]),
            ],
            lights: Vec::new(),
            goal: GoalSpec {
                kind: GoalKind::KillAll,
                center: [0.0, 0.0, 0.0],
                radius: 2.0,
                seconds: 60.0,
                text: String::from("모든 적을 처치하라"),
            },
        }
    }

    /// 엔진이 감당할 수 있게 다듬는다 — 개수 상한, 음수·0 크기, 빈 무기 목록, 범위 밖 좌표.
    /// 고친 것을 사람이 읽을 문장으로 돌려준다(없으면 빈 목록).
    pub fn sanitize(&mut self) -> Vec<String> {
        let mut notes = Vec::new();
        if self.blocks.len() > MAX_BLOCKS {
            notes.push(format!(
                "블록 {}개 중 {MAX_BLOCKS}개만 씀",
                self.blocks.len()
            ));
            self.blocks.truncate(MAX_BLOCKS);
        }
        if self.enemies.len() > MAX_ENEMIES {
            notes.push(format!(
                "적 {}명 중 {MAX_ENEMIES}명만 씀",
                self.enemies.len()
            ));
            self.enemies.truncate(MAX_ENEMIES);
        }
        if self.lights.len() > MAX_LIGHTS {
            notes.push(format!(
                "광원 {}개 중 {MAX_LIGHTS}개만 씀",
                self.lights.len()
            ));
            self.lights.truncate(MAX_LIGHTS);
        }
        if self.weapons.len() > MAX_WEAPONS {
            self.weapons.truncate(MAX_WEAPONS);
            notes.push(format!("무기는 {MAX_WEAPONS}개까지"));
        }
        if self.weapons.is_empty() {
            self.weapons = Self::starter().weapons;
            notes.push(String::from("무기가 없어 기본 무기를 넣음"));
        }
        let before = self.blocks.len();
        self.blocks
            .retain(|b| b.size.iter().all(|s| s.is_finite() && *s > 0.0));
        if self.blocks.len() < before {
            notes.push(format!(
                "크기가 0 이하인 블록 {}개를 뺌",
                before - self.blocks.len()
            ));
        }

        let env = &mut self.environment;
        env.sky_color = color(env.sky_color);
        env.ambient = color(env.ambient);
        let p = &mut self.player;
        p.spawn = point(p.spawn);
        p.yaw_deg = finite(p.yaw_deg, 0.0);
        p.health = p.health.max(1);
        p.move_speed = finite(p.move_speed, 6.0).clamp(0.5, 30.0);
        p.jump_speed = finite(p.jump_speed, 6.0).clamp(0.0, 30.0);
        for w in &mut self.weapons {
            w.fire_rate = finite(w.fire_rate, 2.0).clamp(0.1, 30.0);
            w.range = finite(w.range, 50.0).clamp(1.0, 2.0 * WORLD_LIMIT);
            w.spread_deg = finite(w.spread_deg, 0.0).clamp(0.0, 45.0);
            w.pellets = w.pellets.clamp(1, 32);
            w.color = color(w.color);
        }
        for b in &mut self.blocks {
            b.center = point(b.center);
            b.size = b.size.map(|s| s.min(2.0 * WORLD_LIMIT));
            b.color = color(b.color);
        }
        for e in &mut self.enemies {
            e.pos = point(e.pos);
            e.health = e.health.max(1);
            e.speed = finite(e.speed, 2.0).clamp(0.0, 20.0);
            e.attack_range = finite(e.attack_range, 15.0).clamp(0.5, 500.0);
            e.fire_rate = finite(e.fire_rate, 1.0).clamp(0.05, 20.0);
            e.accuracy = finite(e.accuracy, 0.5).clamp(0.0, 1.0);
            e.height = finite(e.height, 1.8).clamp(0.3, 20.0);
            e.color = color(e.color);
        }
        for l in &mut self.lights {
            l.pos = point(l.pos);
            l.color = color(l.color);
            l.radius = finite(l.radius, 8.0).clamp(0.5, 200.0);
            l.intensity = finite(l.intensity, 1.0).clamp(0.0, 10.0);
        }
        let g = &mut self.goal;
        g.center = point(g.center);
        g.radius = finite(g.radius, 2.0).clamp(0.3, 100.0);
        g.seconds = finite(g.seconds, 60.0).clamp(1.0, 3600.0);
        notes
    }

    /// JSON 으로 — 프로젝트 파일 `game.json`. 줄바꿈은 `\n`.
    ///
    /// # Panics
    /// 직렬화는 실패하지 않는다(맵 키가 없고 수치는 sanitize 를 거친다).
    #[must_use]
    pub fn to_json(&self) -> String {
        let mut text = serde_json::to_string_pretty(self).expect("명세 직렬화");
        text.push('\n');
        text
    }

    /// JSON 에서 — 읽은 뒤 [`sanitize`](Self::sanitize) 까지 한다.
    ///
    /// # Errors
    /// 형식이 맞지 않으면 무엇이 틀렸는지 한국어로.
    pub fn from_json(text: &str) -> Result<(Self, Vec<String>), String> {
        let mut spec: Self =
            serde_json::from_str(text).map_err(|e| format!("게임 명세를 읽지 못함 — {e}"))?;
        let notes = spec.sanitize();
        Ok((spec, notes))
    }
}

fn finite(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v } else { fallback }
}

fn color(c: [f32; 3]) -> [f32; 3] {
    c.map(|v| finite(v, 1.0).clamp(0.0, 1.0))
}

fn point(p: [f32; 3]) -> [f32; 3] {
    p.map(|v| finite(v, 0.0).clamp(-WORLD_LIMIT, WORLD_LIMIT))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_starter_round_trips_through_json_unchanged() {
        let spec = GameSpec::starter();
        let (back, notes) = GameSpec::from_json(&spec.to_json()).unwrap();
        assert_eq!(back, spec);
        assert!(notes.is_empty(), "시작 게임은 다듬을 것이 없다: {notes:?}");
        assert!(!spec.to_json().contains('\r'));
    }

    #[test]
    fn sanitize_fixes_what_a_model_might_get_wrong() {
        let mut spec = GameSpec::starter();
        spec.weapons.clear();
        spec.blocks.push(BlockSpec {
            center: [f32::NAN, 5000.0, 0.0],
            size: [1.0, -2.0, 1.0],
            color: [2.0, -1.0, 0.5],
        });
        spec.blocks.push(BlockSpec {
            center: [f32::NAN, 5000.0, 0.0],
            size: [1.0, 1.0, 1.0],
            color: [2.0, -1.0, 0.5],
        });
        spec.enemies[0].accuracy = 7.0;
        spec.player.health = 0;
        let notes = spec.sanitize();
        assert!(!spec.weapons.is_empty());
        assert_eq!(notes.len(), 2, "{notes:?}");
        let last = spec.blocks.last().unwrap();
        assert_eq!(last.center, [0.0, WORLD_LIMIT, 0.0]);
        assert_eq!(last.color, [1.0, 0.0, 0.5]);
        assert!((spec.enemies[0].accuracy - 1.0).abs() < 1e-6);
        assert_eq!(spec.player.health, 1);
    }

    #[test]
    fn a_bad_file_is_refused_with_a_reason() {
        let err = GameSpec::from_json("{\"title\": 3}").unwrap_err();
        assert!(err.contains("게임 명세"), "{err}");
    }

    #[test]
    fn the_schema_has_no_maps_or_open_values() {
        // 구조화 출력은 맵·임의 값(serde_json::Value)을 거절한다 — 스키마에 그런 자리가 생기면 여기서 잡는다.
        let schema = serde_json::to_string(&schemars::schema_for!(GameSpec)).unwrap();
        assert!(!schema.contains("additionalProperties\":true"), "{schema}");
        assert!(schema.contains("KillAll"));
    }
}
