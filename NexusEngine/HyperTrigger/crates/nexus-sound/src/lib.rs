//! 효과음 제작 엔진 — 텍스트 원본(`.sound.ron`)을 계산해 소리로 만든다.
//!
//! | | |
//! |---|---|
//! | [`spec`] | 원본 형식 — 레이어(소리 재료 + 모양 + 필터)를 쌓고 마무리를 거친다 |
//! | [`synth`] | 원본 → 샘플. 같은 원본·같은 변주 번호면 늘 같은 소리 |
//! | [`analyze`] | 크기·어택·대역 분포를 재고 문제를 찾는다 |
//! | [`library`] | `sounds/` 폴더 읽기·저장, 게임 폴더로 내보내기 |
//!
//! 소리를 내지도(재생) 화면을 그리지도 않는다 — 그것은 `apps/sound-designer` 가 한다.
//! 게임은 이 크레이트를 쓰지 않는다. 게임이 보는 것은 내보낸 `.wav` 뿐이다.

#![forbid(unsafe_code)]

pub mod analyze;
mod dsp;
pub mod library;
pub mod spec;
pub mod synth;
pub mod wav;

pub use analyze::{Issue, Report, check, check_set, measure, spectrogram};
pub use library::{Library, Samples};
pub use spec::Sound;
pub use synth::{Clip, mutate, render};

/// 내보내는 소리의 표본 속도 (Hz).
pub const SAMPLE_RATE: u32 = 44_100;
