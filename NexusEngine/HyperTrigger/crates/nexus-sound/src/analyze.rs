//! 소리 재기 — 귀로 판단하기 전에 수치로 걸러지는 문제를 찾는다.

use std::f32::consts::TAU;

use crate::dsp::{Svf, to_db};
use crate::spec::Sound;
use crate::synth::Clip;

/// 대역 이름과 경계 (Hz).
pub const BANDS: [(&str, f32, f32); 5] = [
    ("저음", 20.0, 150.0),
    ("몸통", 150.0, 600.0),
    ("중음", 600.0, 2500.0),
    ("선명", 2500.0, 7000.0),
    ("공기", 7000.0, 20_000.0),
];

/// 잰 값.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Report {
    pub seconds: f32,
    pub stereo: bool,
    /// 가장 큰 곳 (dB).
    pub peak: f32,
    /// 귀에 들리는 크기 — 가장 큰 50ms (귀 보정, dB).
    pub loud: f32,
    /// 앞의 빈 시간 (밀리초).
    pub lead: f32,
    /// 가장 큰 곳에 이르는 시간 (밀리초).
    pub attack: f32,
    /// 들리는 길이 — 가장 큰 곳에서 -40dB 아래로 내려갈 때까지 (초).
    pub body: f32,
    /// 마지막 5ms 의 크기 (dB) — 크면 뚝 끊긴다.
    pub tail: f32,
    /// 밝기 — 힘의 가운데 주파수 (Hz).
    pub bright: f32,
    /// 대역마다의 몫 (합 1). 차례는 [`BANDS`].
    pub bands: [f32; 5],
    /// 한쪽으로 치우친 정도.
    pub dc: f32,
}

/// 걸린 문제. `error` 면 그대로 내보내면 안 된다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    pub error: bool,
    pub text: String,
}

/// 귀에 들리는 크기 — 가장 큰 50ms (dB). 귀는 저음에 둔하고 2kHz 위에 민감하다 (K 보정을 흉내 낸 것).
#[must_use]
pub fn loudness(channels: &[Vec<f32>], rate: f32) -> f32 {
    let frames = channels.iter().map(Vec::len).min().unwrap_or(0);
    let count = channels.len().max(1) as f32;
    let window = ((rate * 0.05) as usize).max(1);
    let (mut low, mut high) = (Svf::default(), Svf::default());
    let ear: Vec<f32> = (0..frames)
        .map(|n| {
            let x = channels.iter().map(|c| c[n]).sum::<f32>() / count;
            let cut = low.step(x, 60.0, 0.6, rate).2;
            let y = cut + high.step(cut, 1700.0, 0.7, rate).2 * 0.58;
            y * y
        })
        .collect();
    let (mut sum, mut most) = (0.0_f64, 0.0_f64);
    for n in 0..ear.len() {
        sum += f64::from(ear[n]);
        if n >= window {
            sum -= f64::from(ear[n - window]);
        }
        most = most.max(sum);
    }
    to_db((most / window as f64).sqrt() as f32)
}

/// 소리를 잰다.
#[must_use]
pub fn measure(clip: &Clip) -> Report {
    let x = clip.mono();
    let rate = clip.rate.max(1) as f32;
    let ms = |n: usize| n as f32 / rate * 1000.0;
    let peak = clip
        .channels
        .iter()
        .flatten()
        .fold(0.0_f32, |m, v| m.max(v.abs()));
    let level = peak.max(1e-6);
    let first = x.iter().position(|v| v.abs() > level * 0.01).unwrap_or(0);
    let loud_at = x.iter().position(|v| v.abs() > level * 0.8).unwrap_or(0);
    let last = x.iter().rposition(|v| v.abs() > level * 0.01).unwrap_or(0);
    let tail = &x[x.len().saturating_sub((rate * 0.005) as usize)..];

    let (spectrum, bin) = average_spectrum(&x, rate);
    let mut bands = [0.0_f32; 5];
    let (mut weight, mut total) = (0.0, 0.0);
    for (i, p) in spectrum.iter().enumerate() {
        let hz = i as f32 * bin;
        weight += hz * p;
        total += p;
        if let Some(b) = BANDS.iter().position(|&(_, a, z)| hz >= a && hz < z) {
            bands[b] += p;
        }
    }
    let all: f32 = bands.iter().sum::<f32>().max(1e-12);
    Report {
        seconds: clip.seconds(),
        stereo: clip.channels.len() > 1,
        peak: to_db(peak),
        loud: loudness(&clip.channels, rate),
        lead: ms(first),
        attack: ms(loud_at.saturating_sub(first)),
        body: last.saturating_sub(first) as f32 / rate,
        tail: to_db(tail.iter().fold(0.0_f32, |m, v| m.max(v.abs()))),
        bright: weight / total.max(1e-12),
        bands: bands.map(|b| b / all),
        dc: x.iter().sum::<f32>() / x.len().max(1) as f32,
    }
}

/// 소리 하나의 문제.
#[must_use]
pub fn check(sound: &Sound, r: &Report) -> Vec<Issue> {
    let mut out = Vec::new();
    let mut add = |error: bool, text: String| out.push(Issue { error, text });
    if r.peak < -60.0 {
        add(true, "소리가 나지 않습니다".into());
        return out;
    }
    if r.lead > 5.0 {
        add(
            r.lead > 100.0,
            format!(
                "앞이 {:.0}ms 비어 있습니다 — 반응이 늦게 느껴집니다",
                r.lead
            ),
        );
    }
    if !sound.looped && r.tail > -45.0 {
        add(
            false,
            format!(
                "끝이 {:.0}dB 로 뚝 끊깁니다 — 길이를 늘리거나 마무리의 끝 줄이기를 키우세요",
                r.tail
            ),
        );
    }
    if !sound.looped && r.seconds - r.body - r.lead / 1000.0 > 0.15 {
        add(
            false,
            format!(
                "들리는 것은 {:.2}초인데 길이가 {:.2}초입니다 — 뒤가 비었습니다",
                r.body, r.seconds
            ),
        );
    }
    if r.dc.abs() > 0.01 {
        add(
            false,
            "파형이 한쪽으로 치우쳤습니다 — 저음 버리기를 20Hz 이상으로".into(),
        );
    }
    if r.loud < -30.0 {
        add(false, format!("작게 들립니다 ({:.0}dB)", r.loud));
    }
    if r.bands[0] > 0.93 {
        add(
            false,
            "거의 저음뿐입니다 — 작은 스피커에서는 들리지 않습니다".into(),
        );
    }
    if sound.variants > 1 && sound.vary == crate::spec::Vary::default() {
        add(
            false,
            "변주를 여러 개 내보내지만 흔드는 폭이 0 입니다".into(),
        );
    }
    out
}

/// 원본의 이름·폴더 같은, 소리를 만들기 전에 아는 문제.
#[must_use]
pub fn check_set(sound: &Sound) -> Vec<Issue> {
    let mut out = Vec::new();
    let mut add = |error: bool, text: String| out.push(Issue { error, text });
    let plain = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    };
    if !plain(&sound.name) {
        add(true, "이름은 영문 소문자·숫자·밑줄만 쓸 수 있습니다".into());
    }
    if crate::library::is_variant_name(&sound.name) {
        add(
            true,
            "이름이 _02 처럼 끝나면 다른 소리의 변주로 읽힙니다".into(),
        );
    }
    if !plain(&sound.folder) {
        add(
            true,
            "폴더 이름이 비었거나 쓸 수 없는 글자가 있습니다".into(),
        );
    }
    if !(1..=8).contains(&sound.variants) {
        add(true, "변주는 1~8개입니다".into());
    }
    if sound.layers.iter().all(|l| l.mute) {
        add(true, "켜진 레이어가 없습니다".into());
    }
    if sound.layers.iter().any(|l| l.mute) {
        add(
            false,
            "꺼 둔 레이어가 있습니다 — 내보낸 소리에도 빠집니다".into(),
        );
    }
    out
}

const FFT: usize = 1024;

/// 제자리 고속 푸리에 변환 (길이는 2의 거듭제곱).
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let (sin, cos) = (-TAU / len as f32).sin_cos();
        for start in (0..n).step_by(len) {
            let (mut c, mut s) = (1.0_f32, 0.0_f32);
            for k in start..start + len / 2 {
                let o = k + len / 2;
                let (tr, ti) = (re[o] * c - im[o] * s, re[o] * s + im[o] * c);
                re[o] = re[k] - tr;
                im[o] = im[k] - ti;
                re[k] += tr;
                im[k] += ti;
                (c, s) = (c * cos - s * sin, c * sin + s * cos);
            }
        }
        len *= 2;
    }
}

/// `at` 을 가운데로 한 조각의 주파수별 힘.
fn slice_power(x: &[f32], at: usize) -> Vec<f32> {
    let mut re = vec![0.0_f32; FFT];
    let mut im = vec![0.0_f32; FFT];
    for (i, r) in re.iter_mut().enumerate() {
        if let Some(v) = (at + i).checked_sub(FFT / 2).and_then(|k| x.get(k)) {
            *r = v * (0.5 - 0.5 * (TAU * i as f32 / FFT as f32).cos());
        }
    }
    fft(&mut re, &mut im);
    re.iter()
        .zip(&im)
        .take(FFT / 2)
        .map(|(a, b)| a * a + b * b)
        .collect()
}

fn average_spectrum(x: &[f32], rate: f32) -> (Vec<f32>, f32) {
    let mut sum = vec![0.0_f32; FFT / 2];
    for at in (0..x.len()).step_by(FFT / 4) {
        for (s, p) in sum.iter_mut().zip(slice_power(x, at)) {
            *s += p;
        }
    }
    (sum, rate / FFT as f32)
}

/// 스펙트로그램 — `width × height` 의 밝기(0~1), 윗줄이 높은 소리(로그 눈금 40Hz~18kHz).
#[must_use]
pub fn spectrogram(clip: &Clip, seconds: f32, width: usize, height: usize) -> Vec<f32> {
    let x = clip.mono();
    let rate = clip.rate.max(1) as f32;
    let mut out = vec![0.0_f32; width * height];
    for col in 0..width {
        let at = (col as f32 / width as f32 * seconds * rate) as usize;
        if at >= x.len() {
            break;
        }
        let power = slice_power(&x, at);
        for row in 0..height {
            let k = 1.0 - row as f32 / height.max(2) as f32;
            let hz = 40.0 * (18_000.0_f32 / 40.0).powf(k);
            let next = hz * (18_000.0_f32 / 40.0).powf(1.0 / height as f32);
            let bin = |f: f32| (f / rate * FFT as f32) as usize;
            let (a, b) = (bin(hz), bin(next).max(bin(hz) + 1));
            let p = power[a.min(FFT / 2 - 1)..b.min(FFT / 2)]
                .iter()
                .fold(0.0_f32, |m, v| m.max(*v));
            // 창 전체가 꽉 찬 사인 = 0dB, 그 아래 80dB 까지
            let level = 10.0 * (p / (FFT as f32 / 4.0).powi(2)).max(1e-12).log10();
            out[row * width + col] = ((level + 80.0) / 80.0).clamp(0.0, 1.0);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(hz: f32, gain: f32) -> Clip {
        Clip {
            rate: 44_100,
            channels: vec![
                (0..22_050)
                    .map(|n| (TAU * hz * n as f32 / 44_100.0).sin() * gain)
                    .collect(),
            ],
        }
    }

    #[test]
    fn a_sine_measures_as_itself() {
        let r = measure(&sine(1000.0, 0.5));
        assert!((r.peak + 6.0).abs() < 0.1);
        assert!((r.bright - 1000.0).abs() < 60.0, "{}", r.bright);
        assert!(r.bands[2] > 0.95);
        // 귀에는 같은 크기의 저음이 더 작다
        assert!(measure(&sine(50.0, 0.5)).loud < r.loud - 3.0);
    }

    #[test]
    fn silence_and_a_cut_tail_are_reported() {
        let s = Sound::default();
        let quiet = Clip {
            rate: 44_100,
            channels: vec![vec![0.0; 1000]],
        };
        assert!(check(&s, &measure(&quiet))[0].error);
        let cut = check(&s, &measure(&sine(440.0, 0.5)));
        assert!(cut.iter().any(|i| i.text.contains("끊깁")), "{cut:?}");
    }

    #[test]
    fn the_spectrogram_lights_the_right_row() {
        let g = spectrogram(&sine(1000.0, 0.9), 0.5, 10, 60);
        let best = (0..60)
            .max_by(|a, b| g[a * 10 + 5].total_cmp(&g[b * 10 + 5]))
            .unwrap();
        let hz = 40.0 * 450.0_f32.powf(1.0 - best as f32 / 60.0);
        assert!((800.0..1250.0).contains(&hz), "{hz}");
    }
}
