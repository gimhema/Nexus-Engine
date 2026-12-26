//! 원본 → 샘플.
//!
//! 두 배 속도로 계산하고 마지막에 줄인다 — 찌그러뜨리기·변조가 만드는 높은 배음이 접혀 들어와
//! 귀에 거슬리는 잡음이 되는 것을 막는다. 같은 원본과 같은 변주 번호는 늘 같은 샘플을 낸다.

use std::f32::consts::{FRAC_PI_4, TAU};

use crate::SAMPLE_RATE;
use crate::dsp::{self, Pink, Rng, Svf, db, semitones, sweep};
use crate::library::Samples;
use crate::spec::{Color, Dust, FilterKind, Layer, Material, Modal, Sample, Sound, Source, Wave};

const RATE: f32 = SAMPLE_RATE as f32 * 2.0;
/// 이보다 긴 효과음은 만들지 않는다 (초).
pub const MAX_SECONDS: f32 = 20.0;
/// 되풀이 소리의 앞뒤를 겹치는 길이 (초).
const LOOP_BLEND: f32 = 0.12;

/// 계산된 소리. 채널마다 한 줄.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Clip {
    pub rate: u32,
    pub channels: Vec<Vec<f32>>,
}

impl Clip {
    #[must_use]
    pub fn frames(&self) -> usize {
        self.channels.iter().map(Vec::len).min().unwrap_or(0)
    }

    #[must_use]
    pub fn seconds(&self) -> f32 {
        self.frames() as f32 / self.rate.max(1) as f32
    }

    /// 채널을 하나로 합친 것.
    #[must_use]
    pub fn mono(&self) -> Vec<f32> {
        let n = self.channels.len().max(1) as f32;
        (0..self.frames())
            .map(|i| self.channels.iter().map(|c| c[i]).sum::<f32>() / n)
            .collect()
    }

    #[must_use]
    pub fn scaled(&self, gain: f32) -> Self {
        Self {
            rate: self.rate,
            channels: self
                .channels
                .iter()
                .map(|c| c.iter().map(|v| v * gain).collect())
                .collect(),
        }
    }
}

/// 이 변주에서 한 레이어를 얼마나 흔드는가.
#[derive(Clone, Copy, Default)]
struct Shake {
    pitch: f32,
    tone: f32,
    gain: f32,
    time: f32,
}

/// 소리를 계산한다. `variant` 0 은 원본 그대로, 1 부터는 `vary` 만큼 흔든다.
///
/// # Errors
/// 길이가 범위를 벗어났거나 녹음 파일이 없으면.
pub fn render(sound: &Sound, variant: u32, samples: &Samples) -> Result<Clip, String> {
    if !(sound.seconds > 0.0 && sound.seconds <= MAX_SECONDS) {
        return Err(format!("길이는 0~{MAX_SECONDS}초여야 합니다"));
    }
    let blend = if sound.looped {
        LOOP_BLEND.min(sound.seconds * 0.5)
    } else {
        0.0
    };
    let keep = ((sound.seconds * SAMPLE_RATE as f32).round() as usize).max(1) * 2;
    let blend_len = (blend * RATE) as usize;
    let len = keep + blend_len;
    let sides = if sound.stereo { 2 } else { 1 };
    let mut mix = vec![vec![0.0_f32; len]; sides];

    let base =
        Rng::new(sound.seed.wrapping_mul(977) ^ u64::from(variant).wrapping_mul(0x9E37_79B9))
            .next();
    let mut shaker = Rng::new(base ^ 0xA5A5);
    // 음높이는 모든 레이어가 같이 움직인다 — 따로 움직이면 다른 물건처럼 들린다
    let pitch = shaker.signed() * sound.vary.pitch;
    for (i, layer) in sound.layers.iter().enumerate() {
        let shake = if variant == 0 {
            Shake::default()
        } else {
            Shake {
                pitch,
                tone: shaker.signed() * sound.vary.tone,
                gain: shaker.signed() * sound.vary.level,
                time: shaker.signed() * sound.vary.time * 0.001,
            }
        };
        if layer.mute {
            continue;
        }
        let mut rng = Rng::new(base.wrapping_add(i as u64 * 7919));
        let buf = render_layer(layer, shake, len, samples, &mut rng)
            .map_err(|e| format!("레이어 「{}」: {e}", layer.name))?;
        let gain = db(layer.gain + shake.gain);
        if let [left, right] = mix.as_mut_slice() {
            let angle = (layer.pan.clamp(-1.0, 1.0) + 1.0) * FRAC_PI_4;
            let (l, r) = (angle.cos() * gain, angle.sin() * gain);
            for ((l_out, r_out), v) in left.iter_mut().zip(right).zip(&buf) {
                *l_out += v * l;
                *r_out += v * r;
            }
        } else {
            for (out, v) in mix[0].iter_mut().zip(&buf) {
                *out += v * gain;
            }
        }
    }

    let m = &sound.master;
    let dry = mix.clone();
    for (side, buf) in mix.iter_mut().enumerate() {
        if m.room.mix > 0.0 {
            let wet = dsp::room(
                &dry[side],
                m.room.seconds.max(0.05),
                m.room.bright,
                RATE,
                side,
            );
            for (x, w) in buf.iter_mut().zip(&wet) {
                *x += w * m.room.mix;
            }
        }
        if m.low_cut > 0.0 {
            let (mut a, mut b) = (Svf::default(), Svf::default());
            for x in buf.iter_mut() {
                let once = a.step(*x, m.low_cut, 0.7, RATE).2;
                *x = b.step(once, m.low_cut, 0.7, RATE).2;
            }
        }
        dsp::shelf(buf, 200.0, m.body, false, RATE);
        dsp::shelf(buf, 5000.0, m.air, true, RATE);
        dsp::punch(buf, m.punch, RATE);
    }
    if m.drive > 0.0 {
        // 레이어 크기를 어떻게 잡았든 같은 세기로 눌리게 먼저 맞춘다
        normalize(&mut mix, 1.0);
        for x in mix.iter_mut().flatten() {
            *x = dsp::drive(*x, m.drive);
        }
    }

    if blend_len > 0 {
        for buf in &mut mix {
            for n in 0..blend_len {
                let k = n as f32 / blend_len as f32 * FRAC_PI_4 * 2.0;
                buf[n] = buf[n] * k.sin() + buf[keep + n] * k.cos();
            }
            buf.truncate(keep);
        }
    }
    let mut channels: Vec<Vec<f32>> = mix.iter().map(|c| dsp::halve(c)).collect();
    if !sound.looped {
        let fade = if m.fade > 0.0 { m.fade } else { 0.01 }.min(sound.seconds);
        let n_fade = ((fade * SAMPLE_RATE as f32) as usize).max(1);
        for c in &mut channels {
            let n = c.len();
            for (i, x) in c.iter_mut().enumerate().skip(n.saturating_sub(n_fade)) {
                let k = (n - 1 - i) as f32 / n_fade as f32;
                *x *= k * k * (3.0 - 2.0 * k);
            }
        }
    }
    normalize(&mut channels, db(m.peak.min(0.0)));
    if m.loud < 0.0 {
        reach(&mut channels, m.loud, db(m.peak.min(0.0)));
    }
    Ok(Clip {
        rate: SAMPLE_RATE,
        channels,
    })
}

/// 들리는 크기를 목표에 맞춘다 — 키우고, 넘치는 봉우리는 눌러 담는다.
fn reach(channels: &mut [Vec<f32>], target: f32, ceiling: f32) {
    let rate = SAMPLE_RATE as f32;
    let loud = |c: &[Vec<f32>]| crate::analyze::loudness(c, rate);
    let source = channels.to_vec();
    let mut gain = target - loud(channels);
    if gain <= 0.0 {
        for x in channels.iter_mut().flatten() {
            *x *= db(gain);
        }
        return;
    }
    // 누르면 조금 작아지므로 몇 번 다시 잰다. 너무 키우면 납작해져 그만둔다
    for _ in 0..7 {
        gain = gain.min(14.0);
        for (out, src) in channels.iter_mut().zip(&source) {
            out.clone_from(src);
        }
        dsp::limit(channels, db(gain), ceiling, rate);
        let short = target - loud(channels);
        if short < 0.2 {
            break;
        }
        gain += short * 1.6;
    }
}

fn normalize(channels: &mut [Vec<f32>], target: f32) {
    for x in channels.iter_mut().flatten() {
        if !x.is_finite() {
            *x = 0.0;
        }
    }
    let peak = channels
        .iter()
        .flatten()
        .fold(0.0_f32, |m, x| m.max(x.abs()));
    if peak > 1e-6 {
        let k = target / peak;
        for x in channels.iter_mut().flatten() {
            *x *= k;
        }
    }
}

fn render_layer(
    layer: &Layer,
    shake: Shake,
    len: usize,
    samples: &Samples,
    rng: &mut Rng,
) -> Result<Vec<f32>, String> {
    let mut out = vec![0.0_f32; len];
    let notes: &[f32] = if layer.notes.is_empty() {
        &[0.0]
    } else {
        &layer.notes
    };
    // 한꺼번에 울리는 음이 많을수록 하나씩은 작게
    let share = if layer.strum > 0.0 {
        1.0
    } else {
        1.0 / (notes.len() as f32).sqrt()
    };
    for i in 0..layer.repeat.count.clamp(1, 200) {
        let k = i as f32;
        let loose = if i > 0 {
            rng.signed() * layer.repeat.loose.clamp(0.0, 1.0) * 0.5
        } else {
            0.0
        };
        let start = layer.at + shake.time + (k + loose) * layer.repeat.every;
        let gain = db(-k * layer.repeat.fade) * share;
        for (j, note) in notes.iter().enumerate() {
            let at = (start + j as f32 * layer.strum).max(0.0);
            let from = (at * RATE) as usize;
            if from >= len {
                continue;
            }
            let pitch = semitones(note + shake.pitch + k * layer.repeat.step);
            let voice = render_voice(layer, pitch, shake.tone, len - from, samples, rng)?;
            for (o, v) in out[from..].iter_mut().zip(&voice) {
                *o += v * gain;
            }
        }
    }

    let trem = &layer.tremolo;
    if trem.depth > 0.0 && trem.rate > 0.0 {
        let depth = trem.depth.clamp(0.0, 1.0);
        let (mut a, mut b) = (rng.unit(), rng.unit());
        let mut phase = 0.0;
        for x in &mut out {
            let wave = if trem.random {
                let s = phase * phase * (3.0 - 2.0 * phase);
                a + (b - a) * s
            } else {
                0.5 + 0.5 * (TAU * phase).cos()
            };
            *x *= 1.0 - depth + depth * wave;
            phase += trem.rate / RATE;
            if phase >= 1.0 {
                phase -= phase.floor();
                a = b;
                b = rng.unit();
            }
        }
    }
    if layer.drive > 0.0 {
        for x in &mut out {
            *x = dsp::drive(*x, layer.drive);
        }
    }
    if layer.crush > 0.0 {
        let c = layer.crush.clamp(0.0, 1.0);
        // 표본을 성기게 + 단계를 거칠게
        let hold = 1.0 + c * c * 40.0;
        let steps = 2.0_f32.powf(12.0 - 9.0 * c);
        let (mut held, mut left) = (0.0, 0.0);
        for x in &mut out {
            left -= 1.0;
            if left <= 0.0 {
                held = (*x * steps).round() / steps;
                left += hold;
            }
            *x = held;
        }
    }
    Ok(out)
}

fn render_voice(
    layer: &Layer,
    pitch: f32,
    tone: f32,
    room: usize,
    samples: &Samples,
    rng: &mut Rng,
) -> Result<Vec<f32>, String> {
    let env = &layer.env;
    let len = if env.decay > 0.0 {
        room.min(((env.attack + env.hold + env.decay * 1.8) * RATE) as usize + 1)
    } else {
        room
    };
    let mut buf = match &layer.source {
        Source::Tone(t) => {
            let spread = if t.detune > 0.0 {
                vec![-1.0, 0.0, 1.0]
            } else {
                vec![0.0]
            };
            let share = 1.0 / (spread.len() as f32).sqrt();
            let mut out = vec![0.0; len];
            for (i, s) in spread.iter().enumerate() {
                let ratio = pitch * semitones(s * t.detune * 0.01);
                // 가운데 목소리는 0 에서 시작한다 — 딱 소리가 나지 않게
                let mut phase = if i == 0 && spread.len() == 1 {
                    0.0
                } else {
                    rng.unit()
                };
                let mut mod_phase = 0.0_f32;
                for (n, o) in out.iter_mut().enumerate() {
                    let time = n as f32 / RATE;
                    let hz = (sweep(t.from, t.to, t.glide, time) * ratio).clamp(1.0, RATE * 0.45);
                    let step = hz / RATE;
                    let bend = if t.fm > 0.0 {
                        let fade = if t.fm_decay > 0.0 {
                            (-time / t.fm_decay).exp()
                        } else {
                            1.0
                        };
                        mod_phase = (mod_phase + step * t.fm_ratio.max(0.01)).fract();
                        (TAU * mod_phase).sin() * t.fm * fade / TAU
                    } else {
                        0.0
                    };
                    let p = (phase + bend).rem_euclid(1.0);
                    *o += share
                        * match t.wave {
                            Wave::Sine => (TAU * p).sin(),
                            Wave::Triangle => 1.0 - 4.0 * (p - 0.5).abs(),
                            Wave::Saw => 0.7 * (2.0 * p - 1.0 - dsp::blep(p, step)),
                            Wave::Square => {
                                let v = if p < 0.5 { 1.0 } else { -1.0 };
                                0.6 * (v + dsp::blep(p, step) - dsp::blep((p + 0.5).fract(), step))
                            }
                        };
                    phase = (phase + step).fract();
                }
            }
            out
        }
        Source::Noise(noise) => {
            let mut pink = Pink::default();
            let mut brown = 0.0_f32;
            (0..len)
                .map(|_| {
                    let w = rng.signed();
                    match noise.color {
                        Color::White => w,
                        Color::Pink => pink.step(w),
                        Color::Brown => {
                            brown = brown * 0.998 + w * 0.045;
                            brown
                        }
                    }
                })
                .collect()
        }
        Source::Modal(m) => modal(m, pitch, len, rng),
        Source::Dust(d) => dust(d, len, rng),
        Source::Sample(s) => sample(s, pitch, len, samples)?,
    };

    for f in &layer.filters {
        let q = if f.q > 0.0 { f.q } else { 0.7 };
        let shift = 2.0_f32.powf(tone);
        let mut svf = Svf::default();
        for (n, x) in buf.iter_mut().enumerate() {
            let hz = sweep(f.from, f.to, f.glide, n as f32 / RATE) * shift;
            let (low, band, high) = svf.step(*x, hz, q, RATE);
            *x = match f.kind {
                FilterKind::Low => low,
                FilterKind::High => high,
                // 좁은 대역은 남는 힘이 적다 — 뾰족할수록 키운다
                FilterKind::Band => band * q.max(1.0).sqrt(),
            };
        }
    }
    for (n, x) in buf.iter_mut().enumerate() {
        let t = n as f32 / RATE;
        *x *= if t < env.attack {
            let k = t / env.attack;
            k * k
        } else if env.decay > 0.0 && t > env.attack + env.hold {
            // decay 가 지나면 -40dB
            (-4.6 * (t - env.attack - env.hold) / env.decay).exp()
        } else {
            1.0
        };
    }
    Ok(buf)
}

/// 재질마다의 울림 — (높이 비율, 크기, 사그라드는 빠르기).
fn partials(material: Material) -> &'static [(f32, f32, f32)] {
    match material {
        Material::Metal => &[
            (1.0, 1.0, 1.0),
            (1.51, 0.7, 1.15),
            (2.32, 0.8, 1.4),
            (2.76, 0.55, 1.6),
            (3.63, 0.6, 1.9),
            (4.42, 0.45, 2.3),
            (5.40, 0.42, 2.7),
            (6.72, 0.3, 3.2),
            (8.93, 0.25, 4.0),
        ],
        Material::Bell => &[
            (0.5, 0.45, 0.7),
            (1.0, 1.0, 1.0),
            (1.19, 0.5, 1.2),
            (1.5, 0.35, 1.3),
            (2.0, 0.7, 1.5),
            (2.51, 0.3, 2.0),
            (3.01, 0.35, 2.2),
            (4.17, 0.25, 2.8),
            (5.43, 0.18, 3.6),
        ],
        Material::Glass => &[
            (1.0, 0.8, 1.0),
            (1.42, 0.5, 1.1),
            (2.32, 1.0, 1.3),
            (3.17, 0.5, 1.5),
            (4.25, 0.8, 1.8),
            (6.63, 0.5, 2.4),
            (9.38, 0.3, 3.2),
        ],
        Material::Tube => &[
            (1.0, 1.0, 1.0),
            (1.98, 0.25, 1.4),
            (3.01, 0.5, 1.8),
            (4.95, 0.28, 2.6),
            (6.9, 0.15, 3.6),
        ],
        Material::Wood => &[
            (1.0, 1.0, 1.0),
            (2.57, 0.45, 2.0),
            (4.64, 0.25, 3.4),
            (6.98, 0.12, 5.0),
        ],
        Material::Plastic => &[(1.0, 1.0, 1.0), (1.83, 0.5, 1.8), (3.12, 0.3, 3.0)],
    }
}

fn modal(m: &Modal, pitch: f32, len: usize, rng: &mut Rng) -> Vec<f32> {
    let mut out = vec![0.0_f32; len];
    let hard = m.hard.clamp(0.0, 1.0);
    for &(ratio, amp, damping) in partials(m.material) {
        // 같은 물건도 때릴 때마다 조금씩 다르게 울린다
        let hz = m.freq * pitch * ratio * (1.0 + rng.signed() * 0.012);
        if hz >= RATE * 0.24 {
            continue;
        }
        let soft = (1.0 - hard) * (ratio - 1.0).max(0.0) * 0.8;
        let mut level = amp * (-soft).exp() * (0.75 + 0.5 * rng.unit()) * 0.5;
        // m.ring 은 거의 안 들릴 때까지
        let fade = (-4.6 * damping / (m.ring.max(0.002) * RATE)).exp();
        let (sin, cos) = (TAU * hz / RATE).sin_cos();
        let (mut s, mut c) = (0.0_f32, 1.0_f32);
        for o in &mut out {
            *o += s * level;
            (s, c) = (s * cos + c * sin, c * cos - s * sin);
            level *= fade;
            if level < 1e-6 {
                break;
            }
        }
    }
    // 닿는 순간의 "틱"
    let touch = (0.0012 * RATE) as usize;
    for (n, o) in out.iter_mut().take(touch * 4).enumerate() {
        *o += rng.signed() * hard * 0.5 * (-(n as f32) / touch as f32 * 1.5).exp();
    }
    out
}

fn dust(d: &Dust, len: usize, rng: &mut Rng) -> Vec<f32> {
    let mut out = vec![0.0_f32; len];
    let fade = (-1.0 / (d.grain.max(0.02) * 0.001 * RATE)).exp();
    let mut level = 0.0_f32;
    for (n, o) in out.iter_mut().enumerate() {
        let t = n as f32 / RATE;
        let rate = if d.thin > 0.0 {
            d.rate * (-t / d.thin).exp()
        } else {
            d.rate
        };
        // 첫 알갱이는 바로 튄다 — 시작이 비지 않게
        if n == 0 || rng.unit() < rate / RATE {
            let u = rng.unit();
            level = level.max(0.25 + 0.75 * u * u);
        }
        *o = level * rng.signed();
        level *= fade;
    }
    out
}

fn sample(s: &Sample, pitch: f32, len: usize, samples: &Samples) -> Result<Vec<f32>, String> {
    if s.file.is_empty() {
        return Err(String::from("녹음 파일을 고르지 않았습니다"));
    }
    let clip = samples
        .get(&s.file)
        .ok_or_else(|| format!("sounds/samples/{} 를 찾지 못했습니다", s.file))?;
    let mono = clip.mono();
    let step = clip.rate as f32 / RATE * s.speed.clamp(0.05, 8.0) * pitch;
    let skip = s.start.max(0.0) * clip.rate as f32;
    let at = |i: usize| -> f32 {
        let i = if s.reverse {
            mono.len().checked_sub(i + 1)
        } else {
            Some(i)
        };
        i.and_then(|i| mono.get(i)).copied().unwrap_or(0.0)
    };
    Ok((0..len)
        .map(|n| {
            let x = skip + n as f32 * step;
            let i = x as usize;
            let f = x - i as f32;
            at(i) * (1.0 - f) + at(i + 1) * f
        })
        .collect())
}

/// 비슷하지만 다른 후보를 만든다 — 구조는 두고 수치만 흔든다. `amount` 0~1.
#[must_use]
pub fn mutate(sound: &Sound, seed: u64, amount: f32) -> Sound {
    let mut rng = Rng::new(seed);
    let a = amount.clamp(0.0, 1.0);
    let mut out = sound.clone();
    out.seed = seed % 100_000;
    // 0 은 "쓰지 않음" 이라 곱해도 그대로 남는다
    let scale = |v: &mut f32, octaves: f32, rng: &mut Rng| {
        *v *= 2.0_f32.powf(rng.signed() * octaves * a);
    };
    let nudge = |v: &mut f32, rng: &mut Rng| {
        if *v > 0.0 {
            *v = (*v + rng.signed() * 0.35 * a).clamp(0.02, 1.0);
        }
    };
    // 음계가 있는 소리는 높이를 같이 옮겨야 화음이 깨지지 않는다
    let tuned = sound.layers.iter().any(|l| l.notes.len() > 1);
    let shared = rng.signed() * 0.35 * a;
    for layer in &mut out.layers {
        let pitch = |v: &mut f32, rng: &mut Rng| {
            let own = if tuned { 0.0 } else { rng.signed() * 0.25 * a };
            *v *= 2.0_f32.powf(shared + own);
        };
        layer.gain += rng.signed() * 5.0 * a;
        scale(&mut layer.env.hold, 0.6, &mut rng);
        scale(&mut layer.env.decay, 0.8, &mut rng);
        nudge(&mut layer.drive, &mut rng);
        for f in &mut layer.filters {
            let k = 2.0_f32.powf(rng.signed() * 0.7 * a);
            f.from *= k;
            f.to *= k;
            scale(&mut f.glide, 0.7, &mut rng);
        }
        match &mut layer.source {
            Source::Tone(t) => {
                let mut k = 1.0;
                pitch(&mut k, &mut rng);
                t.from *= k;
                t.to *= k;
                scale(&mut t.glide, 0.7, &mut rng);
                scale(&mut t.fm, 0.7, &mut rng);
            }
            Source::Modal(m) => {
                pitch(&mut m.freq, &mut rng);
                scale(&mut m.ring, 0.8, &mut rng);
                nudge(&mut m.hard, &mut rng);
            }
            Source::Dust(d) => {
                scale(&mut d.rate, 0.8, &mut rng);
                scale(&mut d.grain, 0.6, &mut rng);
            }
            Source::Sample(s) => scale(&mut s.speed, 0.3, &mut rng),
            Source::Noise(_) => {}
        }
    }
    nudge(&mut out.master.punch, &mut rng);
    nudge(&mut out.master.drive, &mut rng);
    nudge(&mut out.master.room.mix, &mut rng);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::{Env, Filter, Master, Room, Tone, Vary};

    fn shot() -> Sound {
        Sound {
            seconds: 0.2,
            vary: Vary {
                pitch: 1.0,
                level: 1.0,
                time: 1.0,
                tone: 0.2,
            },
            layers: vec![
                Layer {
                    env: Env {
                        decay: 0.1,
                        ..Env::default()
                    },
                    filters: vec![Filter::default()],
                    drive: 0.4,
                    ..Layer::default()
                },
                Layer {
                    source: Source::Tone(Tone {
                        from: 200.0,
                        to: 50.0,
                        glide: 0.03,
                        ..Tone::default()
                    }),
                    env: Env {
                        decay: 0.15,
                        ..Env::default()
                    },
                    ..Layer::default()
                },
            ],
            master: Master {
                punch: 0.5,
                drive: 0.4,
                room: Room {
                    mix: 0.3,
                    seconds: 0.3,
                    bright: 0.5,
                },
                ..Master::default()
            },
            ..Sound::default()
        }
    }

    #[test]
    fn the_same_source_always_sounds_the_same_and_variants_differ() {
        let none = Samples::default();
        let a = render(&shot(), 0, &none).unwrap();
        assert_eq!(a, render(&shot(), 0, &none).unwrap());
        assert_ne!(a, render(&shot(), 1, &none).unwrap());
        assert_eq!(a.frames(), 8820);
        let peak = a.channels[0].iter().fold(0.0_f32, |m, x| m.max(x.abs()));
        assert!((dsp::to_db(peak) + 1.5).abs() < 0.05, "{peak}");
        assert!(a.channels[0].last().unwrap().abs() < 1e-3);
    }

    /// 되풀이 소리의 이음매가 소리 안쪽의 흔한 움직임보다 튀지 않는다.
    #[test]
    fn a_loop_joins_without_a_click() {
        let mut s = shot();
        s.looped = true;
        s.seconds = 0.5;
        s.layers = vec![Layer {
            source: Source::Tone(Tone {
                from: 137.0,
                ..Tone::default()
            }),
            ..Layer::default()
        }];
        let c = render(&s, 0, &Samples::default()).unwrap();
        let x = &c.channels[0];
        let inner = x
            .windows(2)
            .fold(0.0_f32, |m, w| m.max((w[1] - w[0]).abs()));
        assert!((x[0] - x[x.len() - 1]).abs() < inner * 2.0);
    }

    #[test]
    fn every_material_and_wave_is_finite_and_audible() {
        let none = Samples::default();
        for material in [
            Material::Metal,
            Material::Bell,
            Material::Glass,
            Material::Tube,
            Material::Wood,
            Material::Plastic,
        ] {
            let layer = Layer {
                source: Source::Modal(Modal {
                    material,
                    ..Modal::default()
                }),
                ..Layer::default()
            };
            let buf =
                render_layer(&layer, Shake::default(), 8000, &none, &mut Rng::new(1)).unwrap();
            assert!(buf.iter().all(|x| x.is_finite()) && buf.iter().any(|x| x.abs() > 0.1));
        }
        for wave in [Wave::Sine, Wave::Triangle, Wave::Saw, Wave::Square] {
            let layer = Layer {
                source: Source::Tone(Tone {
                    wave,
                    fm: 3.0,
                    fm_ratio: 1.4,
                    detune: 10.0,
                    ..Tone::default()
                }),
                ..Layer::default()
            };
            let buf =
                render_layer(&layer, Shake::default(), 8000, &none, &mut Rng::new(1)).unwrap();
            assert!(buf.iter().all(|x| x.abs() < 4.0));
        }
    }

    #[test]
    fn a_missing_recording_is_named() {
        let mut s = shot();
        s.layers[0].source = Source::Sample(Sample {
            file: "x.wav".into(),
            ..Sample::default()
        });
        assert!(
            render(&s, 0, &Samples::default())
                .unwrap_err()
                .contains("x.wav")
        );
    }

    #[test]
    fn candidates_keep_the_structure() {
        let m = mutate(&shot(), 7, 0.5);
        assert_eq!(m.layers.len(), 2);
        assert_ne!(m, shot());
        assert!(render(&m, 0, &Samples::default()).is_ok());
    }
}
