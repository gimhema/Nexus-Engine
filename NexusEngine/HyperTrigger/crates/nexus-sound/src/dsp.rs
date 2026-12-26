//! 신호 처리 부품. 표본 속도는 부르는 쪽이 정한다 (합성은 두 배 속도로 돈다).

use std::f32::consts::{PI, TAU};

/// 결정적 난수 (SplitMix64).
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        let mut r = Self(seed ^ 0x5DEE_CE66_D1CE_4E5B);
        r.next();
        r
    }

    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// 0~1.
    pub fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }

    /// -1~1.
    pub fn signed(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }
}

pub fn db(v: f32) -> f32 {
    10.0_f32.powf(v / 20.0)
}

pub fn to_db(v: f32) -> f32 {
    20.0 * v.max(1e-7).log10()
}

pub fn semitones(v: f32) -> f32 {
    2.0_f32.powf(v / 12.0)
}

/// 시작 → 끝으로 옮겨 가는 주파수. 귀가 느끼는 대로 로그로 움직인다.
pub fn sweep(from: f32, to: f32, glide: f32, t: f32) -> f32 {
    if to <= 0.0 || from <= 0.0 {
        return from;
    }
    let k = if glide <= 0.0 {
        1.0
    } else {
        1.0 - (-t / glide).exp()
    };
    from * (to / from).powf(k)
}

/// 상태 변수 필터 (사다리꼴 적분 — 주파수를 빨리 움직여도 안정하다).
#[derive(Clone, Copy, Debug, Default)]
pub struct Svf {
    a: f32,
    b: f32,
}

impl Svf {
    /// (저역, 대역, 고역).
    pub fn step(&mut self, x: f32, hz: f32, q: f32, rate: f32) -> (f32, f32, f32) {
        let g = (PI * hz.clamp(10.0, rate * 0.45) / rate).tan();
        let k = 1.0 / q.max(0.3);
        let a1 = 1.0 / (1.0 + g * (g + k));
        let v3 = x - self.b;
        let v1 = a1 * self.a + g * a1 * v3;
        let v2 = self.b + g * v1;
        self.a = 2.0 * v1 - self.a;
        self.b = 2.0 * v2 - self.b;
        (v2, v1 * k, x - k * v1 - v2)
    }
}

/// 핑크 노이즈 (Kellet).
#[derive(Clone, Copy, Debug, Default)]
pub struct Pink([f32; 3]);

impl Pink {
    pub fn step(&mut self, white: f32) -> f32 {
        let [a, b, c] = &mut self.0;
        *a = 0.997_65 * *a + white * 0.099_046;
        *b = 0.963 * *b + white * 0.296_516_4;
        *c = 0.57 * *c + white * 1.052_691_3;
        (*a + *b + *c + white * 0.1848) * 0.35
    }
}

/// 톱니·사각파의 꺾이는 곳을 다듬는다 (접힘 잡음을 줄인다).
pub fn blep(phase: f32, step: f32) -> f32 {
    if phase < step {
        let t = phase / step;
        t + t - t * t - 1.0
    } else if phase > 1.0 - step {
        let t = (phase - 1.0) / step;
        t * t + t + t + 1.0
    } else {
        0.0
    }
}

pub fn drive(x: f32, amount: f32) -> f32 {
    if amount <= 0.0 {
        return x;
    }
    let g = 1.0 + amount * amount * 24.0;
    (x * g).tanh() / g.tanh().max(0.2) * (1.0 / g.powf(0.35))
}

/// 두 배 속도 → 원래 속도. 접히는 높은 소리를 먼저 깎는다.
pub fn halve(x: &[f32]) -> Vec<f32> {
    const HALF: isize = 31;
    let taps: Vec<f32> = (-HALF..=HALF)
        .map(|i| {
            let i = i as f32;
            let c = 0.46;
            let sinc = if i == 0.0 {
                c
            } else {
                (PI * c * i).sin() / (PI * i)
            };
            let w = 0.42
                + 0.5 * (PI * i / (HALF as f32 + 1.0)).cos()
                + 0.08 * (TAU * i / (HALF as f32 + 1.0)).cos();
            sinc * w
        })
        .collect();
    let sum: f32 = taps.iter().sum();
    (0..x.len() / 2)
        .map(|n| {
            let mid = (n * 2) as isize;
            let mut acc = 0.0;
            for (k, w) in taps.iter().enumerate() {
                let at = mid + k as isize - HALF;
                if at >= 0
                    && let Some(v) = x.get(at as usize)
                {
                    acc += v * w;
                }
            }
            acc / sum
        })
        .collect()
}

/// 선반 필터 — 한쪽 대역만 올리거나 내린다.
pub fn shelf(buf: &mut [f32], hz: f32, gain_db: f32, high: bool, rate: f32) {
    if gain_db == 0.0 {
        return;
    }
    let mut f = Svf::default();
    let g = db(gain_db) - 1.0;
    for x in buf {
        let (low, _, hi) = f.step(*x, hz, 0.6, rate);
        *x += if high { hi } else { low } * g;
    }
}

/// 첫 타격을 세운다 — 빠른 크기와 느린 크기의 차이만큼 키운다.
pub fn punch(buf: &mut [f32], amount: f32, rate: f32) {
    if amount <= 0.0 {
        return;
    }
    let (kf, ks) = ((-1.0 / (0.001 * rate)).exp(), (-1.0 / (0.025 * rate)).exp());
    let release = (-1.0 / (0.03 * rate)).exp();
    let (mut fast, mut slow) = (0.0_f32, 0.0_f32);
    for x in buf {
        let a = x.abs();
        fast = if a > fast {
            a + (fast - a) * kf
        } else {
            a + (fast - a) * release
        };
        slow = a + (slow - a) * ks;
        let lift = ((fast - slow) / fast.max(1e-4)).clamp(0.0, 1.0);
        *x *= 1.0 + amount * 1.5 * lift;
    }
}

/// 공간 울림 — 이른 반사 여섯 개 + 되먹임 지연 여덟 줄.
pub fn room(input: &[f32], seconds: f32, bright: f32, rate: f32, side: usize) -> Vec<f32> {
    const LINES: [f32; 8] = [
        0.0113, 0.0137, 0.0171, 0.0197, 0.0229, 0.0263, 0.0307, 0.0341,
    ];
    const EARLY: [(f32, f32); 6] = [
        (0.0031, 0.7),
        (0.0067, -0.55),
        (0.0093, 0.45),
        (0.0141, -0.36),
        (0.0189, 0.28),
        (0.0251, -0.2),
    ];
    // 작은 방일수록 벽이 가깝다
    let size = (seconds / 0.6).clamp(0.35, 1.6);
    let skew = 1.0 + side as f32 * 0.043;
    let mut lines: Vec<(Vec<f32>, usize, f32, f32)> = LINES
        .iter()
        .map(|s| {
            let len = ((s * size * skew * rate) as usize).max(8);
            let feedback = 10.0_f32.powf(-3.0 * (len as f32 / rate) / seconds.max(0.05));
            (vec![0.0; len], 0, feedback, 0.0)
        })
        .collect();
    let damp = (-TAU * (1200.0 + bright.clamp(0.0, 1.0) * 9000.0) / rate).exp();
    let early: Vec<(usize, f32)> = EARLY
        .iter()
        .map(|(s, g)| ((s * size * skew * rate) as usize, *g))
        .collect();
    let mut out = vec![0.0; input.len()];
    for n in 0..input.len() {
        let mut first = 0.0;
        for &(d, g) in &early {
            if n >= d {
                first += input[n - d] * g;
            }
        }
        let mut sum = 0.0;
        let mut reads = [0.0_f32; 8];
        for (r, (buf, at, feedback, low)) in reads.iter_mut().zip(&mut lines) {
            let v = buf[*at] * *feedback;
            *low = v + (*low - v) * damp;
            *r = *low;
            sum += *r;
        }
        // 하우스홀더 되섞기 — 줄끼리 고르게 퍼진다
        let mix = sum * 0.25;
        let mut late = 0.0;
        for (i, (r, (buf, at, ..))) in reads.iter().zip(&mut lines).enumerate() {
            buf[*at] = first * 0.4 + r - mix;
            *at = (*at + 1) % buf.len();
            late += if i % 2 == 0 { *r } else { -*r };
        }
        out[n] = first * 0.5 + late * 0.6;
    }
    out
}

/// 봉우리 누르기 — `gain` 만큼 키우되 `ceiling` 을 넘지 않는다. 조금 앞을 보고 미리 줄인다.
pub fn limit(channels: &mut [Vec<f32>], gain: f32, ceiling: f32, rate: f32) {
    let frames = channels.iter().map(Vec::len).min().unwrap_or(0);
    let ahead = (0.0012 * rate) as usize;
    let release = (-1.0 / (0.014 * rate)).exp();
    let need: Vec<f32> = (0..frames)
        .map(|n| {
            let peak = channels
                .iter()
                .fold(0.0_f32, |m, c| m.max(c[n].abs() * gain));
            if peak > ceiling { ceiling / peak } else { 1.0 }
        })
        .collect();
    let mut hold = 1.0_f32;
    let mut smooth = 1.0_f32;
    for n in 0..frames {
        let min = need[n..(n + ahead + 1).min(frames)]
            .iter()
            .fold(1.0_f32, |m, v| m.min(*v));
        hold = if min < hold {
            min
        } else {
            min + (hold - min) * release
        };
        smooth += (hold - smooth) * 0.12;
        for c in channels.iter_mut() {
            // 미처 못 줄인 끝은 부드럽게 깎는다
            let y = c[n] * gain * smooth.min(1.0) / ceiling;
            let knee = 0.8;
            c[n] = ceiling
                * if y.abs() > knee {
                    y.signum() * (knee + (1.0 - knee) * ((y.abs() - knee) / (1.0 - knee)).tanh())
                } else {
                    y
                };
        }
    }
}
