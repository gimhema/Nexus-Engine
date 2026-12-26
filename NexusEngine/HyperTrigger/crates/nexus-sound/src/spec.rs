//! 원본 형식. `///` 설명이 편집 화면의 도움말과 같은 뜻이 되게 유지한다.
//!
//! 0 이나 빈 값은 "쓰지 않음" 이고, 그런 칸은 저장할 때 적지 않는다 — 파일이 짧게 남는다.

use ron::extensions::Extensions;
use ron::ser::PrettyConfig;
use serde::{Deserialize, Serialize};

fn off<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// 효과음 하나.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Sound {
    /// 게임이 찾는 이름 (`wpn_pistol_fire`). 파일 이름과 같아야 한다.
    pub name: String,
    /// 내보낼 하위 폴더 (`weapons`·`combat`·`movement`·`enemies`·`ui_loot`).
    pub folder: String,
    /// 의도·메모.
    #[serde(skip_serializing_if = "off")]
    pub note: String,
    /// 전체 길이 (초).
    pub seconds: f32,
    #[serde(skip_serializing_if = "off")]
    pub stereo: bool,
    /// 끝과 처음이 이어지게 만든다.
    #[serde(skip_serializing_if = "off")]
    pub looped: bool,
    /// 내보낼 변주 수 (1~8).
    pub variants: u32,
    /// 노이즈의 씨앗 — 바꾸면 같은 성격의 다른 소리가 난다.
    #[serde(skip_serializing_if = "off")]
    pub seed: u64,
    #[serde(skip_serializing_if = "off")]
    pub vary: Vary,
    pub layers: Vec<Layer>,
    pub master: Master,
}

impl Default for Sound {
    fn default() -> Self {
        Self {
            name: String::new(),
            folder: String::new(),
            note: String::new(),
            seconds: 0.3,
            stereo: false,
            looped: false,
            variants: 1,
            seed: 0,
            vary: Vary::default(),
            layers: Vec::new(),
            master: Master::default(),
        }
    }
}

/// 변주마다 흔드는 폭. 첫 변주는 흔들지 않는다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Vary {
    /// 음높이 (± 반음).
    #[serde(skip_serializing_if = "off")]
    pub pitch: f32,
    /// 레이어마다의 크기 (± dB).
    #[serde(skip_serializing_if = "off")]
    pub level: f32,
    /// 레이어마다의 시작 시각 (± 밀리초).
    #[serde(skip_serializing_if = "off")]
    pub time: f32,
    /// 필터 주파수 (± 옥타브).
    #[serde(skip_serializing_if = "off")]
    pub tone: f32,
}

/// 소리 한 겹 — 재료 → 필터 → 모양 → 찌그러뜨리기 순서로 지난다.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Layer {
    pub name: String,
    #[serde(skip_serializing_if = "off")]
    pub mute: bool,
    pub source: Source,
    /// 크기 (dB).
    #[serde(skip_serializing_if = "off")]
    pub gain: f32,
    /// 왼쪽 -1 ~ 오른쪽 1 (스테레오일 때만).
    #[serde(skip_serializing_if = "off")]
    pub pan: f32,
    /// 시작 시각 (초).
    #[serde(skip_serializing_if = "off")]
    pub at: f32,
    #[serde(skip_serializing_if = "off")]
    pub env: Env,
    #[serde(skip_serializing_if = "off")]
    pub filters: Vec<Filter>,
    /// 같이 울릴 음들 (반음). 비면 원래 높이 하나.
    #[serde(skip_serializing_if = "off")]
    pub notes: Vec<f32>,
    /// 음과 음 사이 간격 (초). 0 이면 화음, 크면 아르페지오.
    #[serde(skip_serializing_if = "off")]
    pub strum: f32,
    #[serde(skip_serializing_if = "off")]
    pub repeat: Repeat,
    #[serde(skip_serializing_if = "off")]
    pub tremolo: Tremolo,
    /// 찌그러뜨리기 (0~1).
    #[serde(skip_serializing_if = "off")]
    pub drive: f32,
    /// 디지털로 부수기 (0~1).
    #[serde(skip_serializing_if = "off")]
    pub crush: f32,
}

impl Default for Layer {
    fn default() -> Self {
        Self {
            name: String::from("새 레이어"),
            mute: false,
            source: Source::default(),
            gain: 0.0,
            pan: 0.0,
            at: 0.0,
            env: Env::default(),
            filters: Vec::new(),
            notes: Vec::new(),
            strum: 0.0,
            repeat: Repeat::default(),
            tremolo: Tremolo::default(),
            drive: 0.0,
            crush: 0.0,
        }
    }
}

/// 소리 재료.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Source {
    Tone(Tone),
    Noise(Noise),
    Modal(Modal),
    Dust(Dust),
    Sample(Sample),
}

impl Default for Source {
    fn default() -> Self {
        Self::Noise(Noise::default())
    }
}

impl Source {
    #[must_use]
    pub fn label(&self) -> &'static str {
        match self {
            Self::Tone(_) => "음",
            Self::Noise(_) => "노이즈",
            Self::Modal(_) => "울림",
            Self::Dust(_) => "알갱이",
            Self::Sample(_) => "녹음",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Wave {
    #[default]
    Sine,
    Triangle,
    Saw,
    Square,
}

/// 음 — 저음 펀치, 전자음, 화음.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tone {
    #[serde(skip_serializing_if = "off")]
    pub wave: Wave,
    /// 시작 높이 (Hz).
    pub from: f32,
    /// 끝 높이 (Hz). 0 이면 시작 높이 그대로.
    #[serde(skip_serializing_if = "off")]
    pub to: f32,
    /// 끝 높이로 옮겨 가는 빠르기 (초) — 작을수록 "툭" 떨어진다.
    #[serde(skip_serializing_if = "off")]
    pub glide: f32,
    /// 주파수 변조의 비율 — 정수면 맑고 어중간하면 금속성.
    #[serde(skip_serializing_if = "off")]
    pub fm_ratio: f32,
    /// 주파수 변조의 세기 (0~10).
    #[serde(skip_serializing_if = "off")]
    pub fm: f32,
    /// 변조가 사그라드는 시간 (초). 0 이면 그대로.
    #[serde(skip_serializing_if = "off")]
    pub fm_decay: f32,
    /// 여러 목소리로 퍼뜨리기 (센트).
    #[serde(skip_serializing_if = "off")]
    pub detune: f32,
}

impl Default for Tone {
    fn default() -> Self {
        Self {
            wave: Wave::Sine,
            from: 220.0,
            to: 0.0,
            glide: 0.0,
            fm_ratio: 0.0,
            fm: 0.0,
            fm_decay: 0.0,
            detune: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Color {
    /// 모든 대역이 고르다 — 날카롭다.
    #[default]
    White,
    /// 자연스러운 기울기 — 바람·천.
    Pink,
    /// 저음 위주 — 우르릉.
    Brown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Noise {
    #[serde(skip_serializing_if = "off")]
    pub color: Color,
}

/// 두드려 울린 물체의 재질.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Material {
    /// 두꺼운 쇳덩이 — 총 부품, 장갑판.
    #[default]
    Metal,
    /// 종 — 오래 남는 맑은 울림.
    Bell,
    Glass,
    /// 속이 빈 관 — 유탄, 발사관.
    Tube,
    Wood,
    /// 플라스틱·고무 — 금방 죽는다.
    Plastic,
}

/// 울림 — 물체를 두드린 소리. 총 부품·종·유리·파편.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Modal {
    #[serde(skip_serializing_if = "off")]
    pub material: Material,
    /// 가장 낮은 울림 (Hz) — 낮을수록 크고 무거운 물체.
    pub freq: f32,
    /// 울림이 남는 시간 (초).
    pub ring: f32,
    /// 단단하게 친 정도 (0~1) — 높은 울림이 는다.
    pub hard: f32,
}

impl Default for Modal {
    fn default() -> Self {
        Self {
            material: Material::Metal,
            freq: 900.0,
            ring: 0.08,
            hard: 0.6,
        }
    }
}

/// 알갱이 — 불꽃·스파크·파편·모래처럼 튀는 것들.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Dust {
    /// 초당 개수.
    pub rate: f32,
    /// 시간이 갈수록 뜸해지는 빠르기 (초). 0 이면 고르게.
    #[serde(skip_serializing_if = "off")]
    pub thin: f32,
    /// 알갱이 하나의 길이 (밀리초).
    pub grain: f32,
}

impl Default for Dust {
    fn default() -> Self {
        Self {
            rate: 80.0,
            thin: 0.0,
            grain: 1.0,
        }
    }
}

/// 녹음 파일 — `sounds/samples/` 아래의 `.wav`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Sample {
    pub file: String,
    /// 파일의 몇 초부터 쓸지.
    #[serde(skip_serializing_if = "off")]
    pub start: f32,
    /// 재생 속도 (1 = 원래, 0.5 = 한 옥타브 아래).
    pub speed: f32,
    #[serde(skip_serializing_if = "off")]
    pub reverse: bool,
}

impl Default for Sample {
    fn default() -> Self {
        Self {
            file: String::new(),
            start: 0.0,
            speed: 1.0,
            reverse: false,
        }
    }
}

/// 크기의 모양 — 올라와서(attack) 머물다(hold) 사그라든다(decay).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Env {
    #[serde(skip_serializing_if = "off")]
    pub attack: f32,
    #[serde(skip_serializing_if = "off")]
    pub hold: f32,
    /// 사그라드는 시간 (초, 거의 안 들릴 때까지). 0 이면 끝까지 그대로.
    #[serde(skip_serializing_if = "off")]
    pub decay: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FilterKind {
    /// 높은 소리를 깎는다.
    #[default]
    Low,
    /// 낮은 소리를 깎는다.
    High,
    /// 그 둘레만 남긴다.
    Band,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Filter {
    pub kind: FilterKind,
    /// 시작 주파수 (Hz).
    pub from: f32,
    /// 끝 주파수 (Hz). 0 이면 움직이지 않는다.
    #[serde(skip_serializing_if = "off")]
    pub to: f32,
    /// 옮겨 가는 시간 (초).
    #[serde(skip_serializing_if = "off")]
    pub glide: f32,
    /// 뾰족함 (0.5~20). 0 이면 0.7.
    #[serde(skip_serializing_if = "off")]
    pub q: f32,
}

impl Default for Filter {
    fn default() -> Self {
        Self {
            kind: FilterKind::Low,
            from: 4000.0,
            to: 0.0,
            glide: 0.0,
            q: 0.0,
        }
    }
}

/// 되풀이 — 딸깍딸깍, 연쇄 폭발.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Repeat {
    /// 모두 몇 번 (0·1 = 한 번).
    #[serde(skip_serializing_if = "off")]
    pub count: u32,
    /// 간격 (초).
    #[serde(skip_serializing_if = "off")]
    pub every: f32,
    /// 한 번마다 작아지는 양 (dB).
    #[serde(skip_serializing_if = "off")]
    pub fade: f32,
    /// 한 번마다 올라가는 음높이 (반음).
    #[serde(skip_serializing_if = "off")]
    pub step: f32,
    /// 간격을 흩뜨리는 정도 (0~1).
    #[serde(skip_serializing_if = "off")]
    pub loose: f32,
}

/// 떨림 — 크기가 흔들린다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tremolo {
    /// 초당 횟수.
    #[serde(skip_serializing_if = "off")]
    pub rate: f32,
    /// 깊이 (0~1).
    #[serde(skip_serializing_if = "off")]
    pub depth: f32,
    /// 고르지 않게 — 불길·전기.
    #[serde(skip_serializing_if = "off")]
    pub random: bool,
}

/// 마무리 — 모든 레이어를 합친 뒤.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Master {
    /// 이 아래 저음은 버린다 (Hz).
    #[serde(skip_serializing_if = "off")]
    pub low_cut: f32,
    /// 저음 200Hz 아래 올리고 내리기 (dB).
    #[serde(skip_serializing_if = "off")]
    pub body: f32,
    /// 고음 5kHz 위 올리고 내리기 (dB).
    #[serde(skip_serializing_if = "off")]
    pub air: f32,
    /// 첫 타격을 세우기 (0~1).
    #[serde(skip_serializing_if = "off")]
    pub punch: f32,
    /// 전체를 눌러 단단하게 (0~1).
    #[serde(skip_serializing_if = "off")]
    pub drive: f32,
    #[serde(skip_serializing_if = "off")]
    pub room: Room,
    /// 끝을 줄이는 시간 (초). 0 이면 0.01.
    #[serde(skip_serializing_if = "off")]
    pub fade: f32,
    /// 가장 큰 곳 (dB).
    pub peak: f32,
    /// 들리는 크기의 목표 (dB). 0 이면 맞추지 않는다 — 음수로 적는다 (-6 크게, -14 작게).
    #[serde(skip_serializing_if = "off")]
    pub loud: f32,
}

impl Default for Master {
    fn default() -> Self {
        Self {
            low_cut: 0.0,
            body: 0.0,
            air: 0.0,
            punch: 0.0,
            drive: 0.0,
            room: Room::default(),
            fade: 0.0,
            peak: -1.5,
            loud: 0.0,
        }
    }
}

/// 공간의 울림.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Room {
    /// 섞는 양 (0~1).
    #[serde(skip_serializing_if = "off")]
    pub mix: f32,
    /// 남는 시간 (초).
    #[serde(skip_serializing_if = "off")]
    pub seconds: f32,
    /// 밝기 (0~1).
    #[serde(skip_serializing_if = "off")]
    pub bright: f32,
}

fn options() -> ron::Options {
    ron::Options::default()
        .with_default_extension(Extensions::UNWRAP_VARIANT_NEWTYPES | Extensions::IMPLICIT_SOME)
}

impl Sound {
    /// 원본 텍스트를 읽는다.
    ///
    /// # Errors
    /// 문법이 틀렸거나 모르는 이름이 있으면 — 줄 번호가 들어 있다.
    pub fn parse(text: &str) -> Result<Self, String> {
        options()
            .from_str(text)
            .map_err(|e| format!("{}줄 {}칸: {}", e.span.start.line, e.span.start.col, e.code))
    }

    /// 원본 텍스트로 적는다. 쓰지 않는 칸은 빠진다.
    ///
    /// # Errors
    /// 적을 수 없는 값이 있으면.
    pub fn to_text(&self) -> Result<String, String> {
        let config = PrettyConfig::new()
            .new_line("\n")
            .indentor("  ")
            .depth_limit(3)
            .separate_tuple_members(false);
        options()
            .to_string_pretty(self, config)
            .map(|s| s + "\n")
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_survives_a_round_trip() {
        let sound = Sound {
            name: "a".into(),
            layers: vec![
                Layer {
                    source: Source::Tone(Tone {
                        wave: Wave::Saw,
                        from: 123.4,
                        ..Tone::default()
                    }),
                    notes: vec![0.0, 7.0],
                    filters: vec![Filter::default()],
                    ..Layer::default()
                },
                Layer {
                    source: Source::Modal(Modal::default()),
                    ..Layer::default()
                },
            ],
            ..Sound::default()
        };
        let text = sound.to_text().unwrap();
        assert!(!text.contains("tremolo"), "{text}");
        assert_eq!(Sound::parse(&text).unwrap(), sound, "{text}");
    }

    #[test]
    fn a_misspelled_field_is_an_error_with_a_line() {
        let e = Sound::parse("(\n name: \"a\",\n secondz: 1,\n)").unwrap_err();
        assert!(e.starts_with("3줄"), "{e}");
    }
}
