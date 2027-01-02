//! 이펙트 원본 형식 (`.fx.ron`).
//!
//! 적지 않은 칸은 기본값이다. 크기·속도는 m 와 초. `scaled` 면 부르는 쪽이 준 반경(폭발 반경 등)을 곱한다.

use serde::{Deserialize, Serialize};

/// 한 방출기가 한 번에 뿌리는 수의 상한 — 잘못 적은 파일이 프레임을 멈추지 않게.
pub const MAX_COUNT: u32 = 64;
/// 조각이 살 수 있는 시간의 상한 (초).
pub const MAX_LIFE: f32 = 10.0;

/// 이펙트 하나.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Effect {
    /// 무엇에 쓰는가 — 사람이 읽는 설명.
    #[serde(default)]
    pub about: String,
    pub emitters: Vec<Emitter>,
}

/// 조각의 모양.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Look {
    /// 빛을 받는 둥근 덩어리 — 연기·먼지.
    #[default]
    Puff,
    /// 빛을 받는 모난 조각 — 파편. 큐브라 공보다 싸다.
    Chip,
    /// 스스로 빛나는 둥근 덩어리 — 불덩이.
    Fire,
    /// 스스로 빛나는 가는 조각 — 불티.
    Spark,
}

impl Look {
    pub const ALL: [Self; 4] = [Self::Puff, Self::Chip, Self::Fire, Self::Spark];

    /// 그릴 만한 가장 작은 지름 (눈까지 거리의 배).
    ///
    /// 게임이 깊이로 외곽선을 긋는다 — 선보다 작은 덩어리는 통째로 검은 점이 되므로 내지 않는다.
    /// 빛나는 것은 외곽선이 비켜 간다.
    #[must_use]
    pub fn smallest(self) -> f32 {
        match self {
            Self::Puff => 0.014,
            Self::Chip => 0.006,
            Self::Fire | Self::Spark => 0.0,
        }
    }

    /// 장면의 빛을 받는가.
    #[must_use]
    pub fn lit(self) -> bool {
        matches!(self, Self::Puff | Self::Chip)
    }
}

/// 조각 무리 하나.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Emitter {
    pub look: Look,
    /// 한 번에 뿌리는 수 — 낮은 품질은 줄인다. 1 이면 줄지 않는다.
    pub count: u32,
    /// 0 보다 크면 길을 따라 이 간격(m)마다 하나씩 — 로켓 연기. `count` 는 쓰지 않는다.
    pub every: f32,
    /// 사는 시간 (최소, 최대).
    pub life: (f32, f32),
    /// 처음 속도 (최소, 최대).
    pub speed: (f32, f32),
    /// 퍼지는 정도 — 0 이면 나가는 쪽으로 곧게, 1 이면 반구 전체.
    pub spread: f32,
    /// 나오는 자리가 흩어지는 반경.
    pub around: f32,
    /// 아래로 끌리는 세기 (m/s²). 음수면 떠오른다.
    pub gravity: f32,
    /// 공기 저항 — 초당 속도가 줄어드는 세기.
    pub drag: f32,
    /// 지름이 바뀌는 길 — 사는 동안 고르게 나눠 잇는다. 반투명이 없으니 끝은 0 으로.
    pub size: Vec<f32>,
    /// 지름을 조각마다 (1 - 값) ~ 1 배로 흩는다.
    pub vary: f32,
    /// 색이 바뀌는 길 (sRGB).
    pub color: Vec<[f32; 3]>,
    /// 나는 쪽으로 이 시간(초)만큼의 길이로 늘인다.
    pub stretch: f32,
    /// 도는 빠르기 (rad/s) — 모난 조각에만 티가 난다.
    pub spin: f32,
    /// 바닥에서 튕길 때 남는 속도 (배). 0 이면 바닥을 보지 않는다.
    pub bounce: f32,
    /// 눈에서 이 거리(m) 안이면 그리지 않는다 — 조준점을 가리지 않게.
    pub near: f32,
    /// 지름을 눈까지 거리의 이 배까지만 — 눈앞에서 화면을 덮지 않게.
    pub cover: f32,
    /// 속도·크기·자리에 부르는 쪽의 반경을 곱한다.
    pub scaled: bool,
}

impl Default for Emitter {
    fn default() -> Self {
        Self {
            look: Look::Puff,
            count: 1,
            every: 0.0,
            life: (0.5, 0.5),
            speed: (0.0, 0.0),
            spread: 1.0,
            around: 0.0,
            gravity: 0.0,
            drag: 0.0,
            size: vec![0.1, 0.0],
            vary: 0.0,
            color: vec![[1.0; 3]],
            stretch: 0.0,
            spin: 0.0,
            bounce: 0.0,
            near: 0.0,
            cover: 0.2,
            scaled: false,
        }
    }
}

impl Effect {
    /// 원본을 읽고 값을 검사한다.
    ///
    /// # Errors
    /// 문법이 틀렸거나 값이 범위를 벗어나면 까닭을 돌려준다.
    pub fn parse(text: &str) -> Result<Self, String> {
        let effect: Self = ron::from_str(text).map_err(|e| e.to_string())?;
        if effect.emitters.is_empty() {
            return Err(String::from("emitters 가 비었다"));
        }
        for (i, e) in effect.emitters.iter().enumerate() {
            e.check()
                .map_err(|m| format!("{}번째 방출기 — {m}", i + 1))?;
        }
        Ok(effect)
    }

    /// 바닥 높이를 알아야 하는가.
    #[must_use]
    pub fn bounces(&self) -> bool {
        self.emitters.iter().any(|e| e.bounce > 0.0)
    }
}

impl Emitter {
    fn check(&self) -> Result<(), String> {
        let singles = [
            self.every,
            self.spread,
            self.around,
            self.gravity,
            self.drag,
            self.vary,
            self.stretch,
            self.spin,
            self.bounce,
            self.near,
            self.cover,
            self.speed.0,
            self.speed.1,
        ];
        let listed = self.size.iter().chain(self.color.iter().flatten());
        if singles.iter().chain(listed).any(|v| !v.is_finite()) {
            return Err(String::from("수가 아닌 값이 있다"));
        }
        if self.size.is_empty() || self.color.is_empty() {
            return Err(String::from("size 와 color 는 하나 이상"));
        }
        if self.count > MAX_COUNT {
            return Err(format!("count 는 {MAX_COUNT} 까지"));
        }
        let (a, b) = self.life;
        if !(a > 0.0 && a <= b && b <= MAX_LIFE) {
            return Err(format!("life 는 0 보다 크고 {MAX_LIFE} 까지, 최소가 먼저"));
        }
        if self.every != 0.0 && self.every < 0.05 {
            return Err(String::from("every 는 0 이거나 0.05 이상"));
        }
        if self.drag < 0.0 || self.cover <= 0.0 {
            return Err(String::from("drag 는 0 이상, cover 는 0 보다 크게"));
        }
        for (name, v) in [
            ("spread", self.spread),
            ("vary", self.vary),
            ("bounce", self.bounce),
        ] {
            if !(0.0..=1.0).contains(&v) {
                return Err(format!("{name} 은 0 ~ 1"));
            }
        }
        Ok(())
    }
}
