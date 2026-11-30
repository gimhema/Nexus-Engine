//! 화풍 지표 — 참고 그림과 우리 그림을 **같은 잣대**로 잰다.
//!
//! [`crate::lint`] 는 결함(계단·밴딩·잡티)이 **없는가**를 본다. 결함만 줄이면 그림은 평평하고 단순한
//! 쪽으로 수렴한다 — 칠을 덜 할수록 결함도 줄기 때문이다. 이 모듈은 반대로 그림이 **풍부한가**를 잰다.
//! 참고 그림(PNG)과 원본 프레임을 나란히 재서, 어느 지표가 모자란지 숫자로 본다.
//!
//! | 지표 | 무엇 | 낮으면 |
//! |---|---|---|
//! | 명도 폭 | 픽셀 명도(OKLab L)의 3%~97% 범위 | 흐릿하다 — 가장 밝은 곳도 가장 어두운 곳도 없다 |
//! | 하이라이트 | 중앙 명도보다 0.2 이상 밝은 픽셀 비율 | 빛이 안 닿는다 — 덩어리가 입체로 안 선다 |
//! | 채도 | OKLCH 채도 평균 · 상위 10% | 칙칙하다 |
//! | 검은 외곽선 | 실루엣 가장자리 중 명도 0.2 미만 비율 (투명이 있을 때만) | (높으면) 스티커처럼 붙어 있다 — 색 외곽선(selout)이 없다 |
//! | 평평한 면 | 같은 색이 그림 면적 1% 이상 이어진 덩어리가 차지하는 비율 | (높으면) 넓은 단색 면 — 결·주름·명암이 없다 |
//! | 명도 경계 | 맞닿은 픽셀 쌍 중 명도 차 0.06 이상 비율 | 형태를 그린 선·면이 적다 — 디테일이 없다 |
//! | 색상 회전 | 재질 램프가 어두워질 때 색상각이 도는 평균 (3단계 이상 재질) | 그늘이 그냥 검어진다 |
//!
//! 참고 그림이 JPEG 캡처처럼 색이 수천 개면 `colors` 로 묶은 뒤 잰다 — 묶지 않으면 같은 색 덩어리가
//! 생기지 않아 "평평한 면" 이 0 이 된다. 확대된 캡처는 `downscale` 로 원래 픽셀 크기에 가깝게 줄인다.

use std::collections::HashMap;

use crate::analyze;
use crate::color::{Oklab, Rgba};
use crate::export::Rgba8;

/// 참고 그림 전처리.
#[derive(Clone, Copy, Debug, Default)]
pub struct Prep {
    /// 재는 사각형 `(x, y, 가로, 세로)`.
    pub crop: Option<(u32, u32, u32, u32)>,
    /// 가로세로를 이 배수로 줄인다 (칸 평균).
    pub downscale: u32,
    /// 이 수의 색으로 묶는다. 0 이면 묶지 않는다.
    pub colors: usize,
}

/// 알파 없는 그림(캡처)에서 배경으로 볼 거리 — 왼쪽 위 모서리 색과 이만큼 가까우면 뺀다.
const BACKGROUND_DISTANCE: f32 = 0.03;

/// 참고 그림을 잴 수 있게 다듬는다 — 자르기 → 줄이기 → 배경 빼기 → 색 묶기.
#[must_use]
pub fn prepare(img: &Rgba8, prep: Prep) -> Rgba8 {
    let (x0, y0, w, h) = prep.crop.unwrap_or((0, 0, img.width, img.height));
    let w = w.min(img.width.saturating_sub(x0));
    let h = h.min(img.height.saturating_sub(y0));
    let mut out = Rgba8::new(w, h);
    for y in 0..h {
        for x in 0..w {
            out.put(x, y, img.at(x0 + x, y0 + y));
        }
    }
    let k = prep.downscale.max(1);
    if k > 1 {
        out = shrink(&out, k);
    }
    if out.width > 0 && out.height > 0 {
        let corner = out.at(0, 0);
        if corner[3] == 0xFF {
            let bg = Rgba(corner).oklab();
            for y in 0..out.height {
                for x in 0..out.width {
                    if Rgba(out.at(x, y)).oklab().distance(bg) < BACKGROUND_DISTANCE {
                        out.put(x, y, [0; 4]);
                    }
                }
            }
        }
    }
    if prep.colors > 0 {
        quantize(&mut out, prep.colors);
    }
    out
}

/// `k`×`k` 칸 평균. 칸의 절반 이상이 불투명해야 불투명.
fn shrink(img: &Rgba8, k: u32) -> Rgba8 {
    let mut out = Rgba8::new(img.width / k, img.height / k);
    for y in 0..out.height {
        for x in 0..out.width {
            let mut sum = [0u32; 3];
            let mut n = 0;
            for dy in 0..k {
                for dx in 0..k {
                    let p = img.at(x * k + dx, y * k + dy);
                    if p[3] >= 128 {
                        for (s, c) in sum.iter_mut().zip(p) {
                            *s += u32::from(c);
                        }
                        n += 1;
                    }
                }
            }
            if n * 2 >= k * k {
                let avg = |c: usize| (sum[c] / n) as u8;
                out.put(x, y, [avg(0), avg(1), avg(2), 0xFF]);
            }
        }
    }
    out
}

fn quantize(img: &mut Rgba8, k: usize) {
    let mut counts: HashMap<[u8; 3], u32> = HashMap::new();
    for y in 0..img.height {
        for x in 0..img.width {
            let p = img.at(x, y);
            if p[3] >= 128 {
                *counts.entry([p[0], p[1], p[2]]).or_default() += 1;
            }
        }
    }
    let mut points: Vec<(Oklab, u32, Rgba)> = counts
        .into_iter()
        .map(|(c, n)| {
            let rgba = Rgba([c[0], c[1], c[2], 0xFF]);
            (rgba.oklab(), n, rgba)
        })
        .collect();
    points.sort_by_key(|p| (std::cmp::Reverse(p.1), p.2));
    let centers: Vec<Oklab> = analyze::kmeans(&points, k)
        .into_iter()
        .map(|c| c.0)
        .collect();
    let colors: Vec<[u8; 4]> = centers.iter().map(|c| c.to_rgba().0).collect();
    for y in 0..img.height {
        for x in 0..img.width {
            let p = img.at(x, y);
            if p[3] >= 128 {
                let i = analyze::nearest(&centers, Rgba(p).oklab());
                img.put(x, y, colors[i]);
            }
        }
    }
}

/// 한 그림의 지표.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Profile {
    /// 불투명 픽셀 경계 상자 (가로, 세로).
    pub size: (u32, u32),
    pub pixels: u32,
    pub colors: usize,
    pub value_lo: f32,
    pub value_hi: f32,
    pub highlight: f32,
    pub chroma_mean: f32,
    pub chroma_top: f32,
    /// 투명 가장자리가 없으면 `None`.
    pub black_outline: Option<f32>,
    pub flat: f32,
    pub value_edges: f32,
    /// 3단계 이상 재질이 없으면 `None`.
    pub hue_turn: Option<f32>,
}

impl Profile {
    #[must_use]
    pub fn value_range(&self) -> f32 {
        self.value_hi - self.value_lo
    }
}

const DARK_OUTLINE: f32 = 0.2;
const HIGHLIGHT_ABOVE_MEDIAN: f32 = 0.2;
const VALUE_EDGE: f32 = 0.06;
/// 그림 면적의 이 비율 이상인 같은 색 덩어리를 "평평한 면" 으로 센다.
const FLAT_SHARE: f32 = 0.01;
/// 1% 가 이보다 작으면 이 크기로 — 작은 그림에서 몇 픽셀짜리 덩어리가 면으로 잡히지 않게.
const FLAT_MIN: u32 = 12;

#[must_use]
pub fn measure(img: &Rgba8) -> Profile {
    let (w, h) = (img.width as i32, img.height as i32);
    let opaque =
        |x: i32, y: i32| x >= 0 && y >= 0 && x < w && y < h && img.at(x as u32, y as u32)[3] >= 128;
    let mut labs: Vec<Option<Oklab>> = Vec::with_capacity((w * h).max(0) as usize);
    let (mut minx, mut miny, mut maxx, mut maxy) = (w, h, -1, -1);
    let mut unique: HashMap<[u8; 4], ()> = HashMap::new();
    for y in 0..h {
        for x in 0..w {
            if opaque(x, y) {
                let p = img.at(x as u32, y as u32);
                unique.insert(p, ());
                labs.push(Some(Rgba(p).oklab()));
                minx = minx.min(x);
                miny = miny.min(y);
                maxx = maxx.max(x);
                maxy = maxy.max(y);
            } else {
                labs.push(None);
            }
        }
    }
    let lab = |x: i32, y: i32| labs[(y * w + x) as usize];
    let mut values: Vec<f32> = labs.iter().flatten().map(|l| l.l).collect();
    let pixels = values.len() as u32;
    if pixels == 0 {
        return Profile::default();
    }
    values.sort_by(f32::total_cmp);
    let pct = |p: f32| values[((values.len() - 1) as f32 * p).round() as usize];
    let median = pct(0.5);
    let highlight = values
        .iter()
        .filter(|&&v| v > median + HIGHLIGHT_ABOVE_MEDIAN)
        .count() as f32
        / pixels as f32;

    let mut chroma: Vec<f32> = labs.iter().flatten().map(|l| l.lch().1).collect();
    chroma.sort_by(f32::total_cmp);
    let chroma_mean = chroma.iter().sum::<f32>() / chroma.len() as f32;
    let chroma_top = chroma[((chroma.len() - 1) as f32 * 0.9).round() as usize];

    let (mut edge, mut edge_dark) = (0u32, 0u32);
    let (mut pairs, mut strong) = (0u32, 0u32);
    for y in 0..h {
        for x in 0..w {
            let Some(c) = lab(x, y) else { continue };
            let border = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                .iter()
                .any(|(dx, dy)| !opaque(x + dx, y + dy));
            // 그림 테두리에 닿은 것은 잘린 자리지 실루엣이 아니다.
            let cut = x == 0 || y == 0 || x == w - 1 || y == h - 1;
            if border && !cut {
                edge += 1;
                if c.l < DARK_OUTLINE {
                    edge_dark += 1;
                }
            }
            for (dx, dy) in [(1, 0), (0, 1)] {
                if let Some(n) = (x + dx < w && y + dy < h)
                    .then(|| lab(x + dx, y + dy))
                    .flatten()
                {
                    pairs += 1;
                    if (c.l - n.l).abs() >= VALUE_EDGE {
                        strong += 1;
                    }
                }
            }
        }
    }

    let threshold = ((pixels as f32 * FLAT_SHARE) as u32).max(FLAT_MIN);
    let flat_px: u32 = clusters(img).into_iter().filter(|&n| n >= threshold).sum();

    let hue_turn = {
        let a = analyze::analyze(
            img,
            &analyze::Options {
                crop: None,
                colors: unique.len().clamp(1, 24),
            },
        );
        let multi: Vec<f32> = a
            .families
            .iter()
            .filter(|f| f.colors.len() >= 3)
            .map(|f| f.hue_turn)
            .collect();
        (!multi.is_empty()).then(|| multi.iter().sum::<f32>() / multi.len() as f32)
    };

    Profile {
        size: ((maxx - minx + 1) as u32, (maxy - miny + 1) as u32),
        pixels,
        colors: unique.len(),
        value_lo: pct(0.03),
        value_hi: pct(0.97),
        highlight,
        chroma_mean,
        chroma_top,
        black_outline: (edge > 0).then(|| edge_dark as f32 / edge as f32),
        flat: flat_px as f32 / pixels as f32,
        value_edges: if pairs == 0 {
            0.0
        } else {
            strong as f32 / pairs as f32
        },
        hue_turn,
    }
}

/// 같은 색으로 4방향 이어진 불투명 덩어리들의 크기.
fn clusters(img: &Rgba8) -> Vec<u32> {
    let (w, h) = (img.width as usize, img.height as usize);
    let mut seen = vec![false; w * h];
    let mut out = Vec::new();
    for start in 0..w * h {
        let (sx, sy) = ((start % w) as u32, (start / w) as u32);
        let color = img.at(sx, sy);
        if seen[start] || color[3] < 128 {
            continue;
        }
        seen[start] = true;
        let mut stack = vec![start];
        let mut n = 0;
        while let Some(i) = stack.pop() {
            n += 1;
            let (x, y) = (i % w, i / w);
            let mut push = |nx: usize, ny: usize| {
                let j = ny * w + nx;
                if !seen[j] && img.at(nx as u32, ny as u32) == color {
                    seen[j] = true;
                    stack.push(j);
                }
            };
            if x > 0 {
                push(x - 1, y);
            }
            if x + 1 < w {
                push(x + 1, y);
            }
            if y > 0 {
                push(x, y - 1);
            }
            if y + 1 < h {
                push(x, y + 1);
            }
        }
        out.push(n);
    }
    out
}

/// 여러 그림을 열로 나란히.
#[must_use]
pub fn format(rows: &[(String, Profile)]) -> String {
    use std::fmt::Write as _;
    let mut s = String::new();
    let width = rows
        .iter()
        .map(|(n, _)| n.chars().count())
        .max()
        .unwrap_or(0)
        .clamp(10, 28);
    let head = |s: &mut String, label: &str| {
        let _ = write!(s, "{label:<14}");
    };
    let cell = |s: &mut String, v: String| {
        let _ = write!(s, " {v:>width$}");
    };
    head(&mut s, "");
    for (name, _) in rows {
        let short: String = name
            .chars()
            .rev()
            .take(width)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        cell(&mut s, short);
    }
    s.push('\n');
    let line = |s: &mut String, label: &str, f: &dyn Fn(&Profile) -> String| {
        head(s, label);
        for (_, p) in rows {
            cell(s, f(p));
        }
        s.push('\n');
    };
    let pct = |v: f32| format!("{:.1}%", v * 100.0);
    line(&mut s, "크기", &|p| format!("{}x{}", p.size.0, p.size.1));
    line(&mut s, "색 수", &|p| p.colors.to_string());
    line(&mut s, "명도 폭", &|p| {
        format!(
            "{:.2} ({:.2}~{:.2})",
            p.value_range(),
            p.value_lo,
            p.value_hi
        )
    });
    line(&mut s, "하이라이트", &|p| pct(p.highlight));
    line(&mut s, "채도 평균/상위", &|p| {
        format!("{:.3}/{:.3}", p.chroma_mean, p.chroma_top)
    });
    line(&mut s, "검은 외곽선", &|p| {
        p.black_outline.map_or_else(|| "-".into(), pct)
    });
    line(&mut s, "평평한 면", &|p| pct(p.flat));
    line(&mut s, "명도 경계", &|p| pct(p.value_edges));
    line(&mut s, "색상 회전", &|p| {
        p.hue_turn
            .map_or_else(|| "-".into(), |v| format!("{v:+.1}°/단계"))
    });
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn img(rows: &[&[[u8; 4]]]) -> Rgba8 {
        let mut out = Rgba8::new(rows[0].len() as u32, rows.len() as u32);
        for (y, r) in rows.iter().enumerate() {
            for (x, p) in r.iter().enumerate() {
                out.put(x as u32, y as u32, *p);
            }
        }
        out
    }

    const T: [u8; 4] = [0, 0, 0, 0];
    const K: [u8; 4] = [8, 8, 8, 255];
    const M: [u8; 4] = [120, 60, 60, 255];
    const W: [u8; 4] = [250, 240, 220, 255];

    #[test]
    fn a_flat_block_has_no_value_edges_and_is_all_flat() {
        let row: Vec<[u8; 4]> = vec![M; 8];
        let rows: Vec<&[[u8; 4]]> = (0..8).map(|_| row.as_slice()).collect();
        let p = measure(&img(&rows));
        assert_eq!(p.pixels, 64);
        assert_eq!(p.colors, 1);
        assert!(p.value_edges.abs() < f32::EPSILON);
        assert!((p.flat - 1.0).abs() < f32::EPSILON);
        assert!(p.value_range().abs() < 1e-6);
    }

    #[test]
    fn a_black_outline_ring_is_counted_and_cut_edges_are_not() {
        let rows: Vec<&[[u8; 4]]> = vec![
            &[T, T, T, T, T],
            &[T, K, K, K, T],
            &[T, K, W, K, T],
            &[T, K, K, K, T],
            &[T, T, T, T, T],
        ];
        let p = measure(&img(&rows));
        assert_eq!(p.black_outline, Some(1.0));
        assert!(p.highlight > 0.0);
        // 테두리까지 꽉 찬 그림(잘린 캡처)은 외곽선을 잴 수 없다.
        let full: Vec<&[[u8; 4]]> = vec![&[M, M], &[M, M]];
        assert_eq!(measure(&img(&full)).black_outline, None);
    }

    #[test]
    fn prepare_drops_the_corner_background_and_shrinks() {
        const BG: [u8; 4] = [40, 90, 40, 255];
        let rows: Vec<&[[u8; 4]]> = vec![&[BG, BG, M, M], &[BG, BG, M, M]];
        let out = prepare(
            &img(&rows),
            Prep {
                crop: None,
                downscale: 2,
                colors: 0,
            },
        );
        assert_eq!((out.width, out.height), (2, 1));
        assert_eq!(out.at(0, 0)[3], 0);
        assert_eq!(out.at(1, 0), M);
    }
}
