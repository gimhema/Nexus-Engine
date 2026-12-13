//! 애니풍 눈 텍스처 생성기 — 값 몇 개로 고해상도 눈 그림을 그린다 (`.model.ron` 재질의 `eye:`).
//!
//! 그림 좌표: 가로 −1(안쪽 눈머리) .. +1(바깥 눈꼬리), 세로 −1(아래) .. +1(위).
//! 왼쪽 눈(+X) 기준이다 — 거울 복제한 오른쪽 눈은 그림도 거울로 붙는다.
//!
//! 그리는 것: 흰자 · 홍채(위 어둡고 아래 밝은 그라데이션, 테두리, 아래쪽 반사광) · 동공 ·
//! 윗눈꺼풀 그림자 · 하이라이트 2개 · 굵은 윗속눈썹과 눈꼬리 · 아랫속눈썹. `closed` 면 감은 눈 곡선만.
//! 눈 바깥은 투명이다 (알파 마스크 재질로 얼굴 위에 얹는다).

use serde::Deserialize;

use crate::export::Rgba8;

fn d_size() -> u32 {
    256
}
fn d_open() -> f32 {
    0.62
}
fn d_iris() -> f32 {
    0.92
}
fn d_lash() -> f32 {
    0.11
}
fn yes() -> bool {
    true
}
fn d_highlight() -> f32 {
    1.0
}
fn d_curve() -> f32 {
    0.22
}
fn d_iris_width() -> f32 {
    0.74
}
fn d_arch() -> f32 {
    0.55
}

/// 눈 그림 설정. 색은 sRGB `"#rrggbb"`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EyeSpec {
    /// 그림 한 변 픽셀 (64..1024).
    #[serde(default = "d_size")]
    pub size: u32,
    /// 홍채 기본색.
    pub iris: String,
    /// 홍채 위쪽(어두운) 색 — 기본: 기본색을 어둡게.
    #[serde(default)]
    pub iris_top: Option<String>,
    /// 홍채 아래쪽 반사광 색 — 기본: 기본색을 밝게.
    #[serde(default)]
    pub iris_glow: Option<String>,
    #[serde(default)]
    pub pupil: Option<String>,
    #[serde(default)]
    pub sclera: Option<String>,
    #[serde(default)]
    pub lash: Option<String>,
    /// 눈 뜬 높이 (0.3 가늘게 .. 0.9 동그랗게).
    #[serde(default = "d_open")]
    pub open: f32,
    /// 눈꼬리 기울기 (+ 올라감 츠리메 .. − 처짐 타레메).
    #[serde(default)]
    pub tilt: f32,
    /// 홍채 크기 (눈 뜬 높이 대비 — 1 이면 위아래 꽉 차고 윗눈꺼풀에 가린다).
    #[serde(default = "d_iris")]
    pub iris_size: f32,
    /// 홍채 세로 위치 (+ 위).
    #[serde(default)]
    pub iris_y: f32,
    /// 홍채 가로 위치 (+ 바깥).
    #[serde(default)]
    pub iris_x: f32,
    /// 윗속눈썹 굵기 (그림 높이 대비).
    #[serde(default = "d_lash")]
    pub lash_width: f32,
    #[serde(default = "yes")]
    pub lower_lash: bool,
    /// 하이라이트 밝기 (0 없음 .. 1).
    #[serde(default = "d_highlight")]
    pub highlight: f32,
    /// 감은 눈 — 속눈썹 곡선만 그린다.
    #[serde(default)]
    pub closed: bool,
    /// 감은 눈 곡선 (+ 아래로 볼록 = 편안히 감음, − 위로 볼록 = 웃는 눈 ^).
    #[serde(default = "d_curve")]
    pub curve: f32,
    /// 홍채 가로/세로 비율 (기본 0.74 타원 .. 0.95~1.05 넓고 차분한 현대 서브컬쳐 홍채).
    #[serde(default = "d_iris_width")]
    pub iris_width: f32,
    /// 윗눈꺼풀 아치 지수 (기본 0.55 동그란 아치 .. 0.25~0.35 위가 평평하고 차분한 미소녀 눈매).
    #[serde(default = "d_arch")]
    pub arch: f32,
    /// 아랫눈꺼풀 흰자 경계를 피부에 부드럽게 녹이는 정도 (0 기본 .. 1 아래 테두리 열림).
    #[serde(default)]
    pub soft_bottom: f32,
    /// 쌍꺼풀 선 강도 (0 없음 .. 1 선명 — 윗속눈썹 위 가느다란 쌍꺼풀 주름).
    #[serde(default)]
    pub crease: f32,
    /// 속눈썹 끝·위쪽 은은한 포인트 색 (머리색 계열을 주면 2D 일러스트 느낌).
    #[serde(default)]
    pub lash_tip: Option<String>,
    /// 일러스트급 홍채·속눈썹 디테일 (0 기본 .. 1 방사형 홍채결·보석광·갈래 속눈썹·눈밑 음영).
    #[serde(default)]
    pub detail: f32,
}

fn hex(s: &str) -> Option<[f32; 3]> {
    let h = s.strip_prefix('#')?;
    let b = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    Some([
        f32::from(b(0)?) / 255.0,
        f32::from(b(2)?) / 255.0,
        f32::from(b(4)?) / 255.0,
    ])
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn scale(a: [f32; 3], k: f32) -> [f32; 3] {
    [
        (a[0] * k).min(1.0),
        (a[1] * k).min(1.0),
        (a[2] * k).min(1.0),
    ]
}

/// 색 + 덮임(0..1).
type Px = ([f32; 3], f32);

/// 위에 덮어 칠한다.
fn over(dst: Px, src: [f32; 3], a: f32) -> Px {
    let a = a.clamp(0.0, 1.0);
    let out_a = a + dst.1 * (1.0 - a);
    if out_a <= 1e-6 {
        return ([0.0; 3], 0.0);
    }
    let c = [
        (src[0] * a + dst.0[0] * dst.1 * (1.0 - a)) / out_a,
        (src[1] * a + dst.0[1] * dst.1 * (1.0 - a)) / out_a,
        (src[2] * a + dst.0[2] * dst.1 * (1.0 - a)) / out_a,
    ];
    (c, out_a)
}

/// 0..1 부드러운 경계 (경계 폭 `w`).
fn edge(d: f32, w: f32) -> f32 {
    (0.5 - d / w).clamp(0.0, 1.0)
}

impl EyeSpec {
    pub fn validate(&self) -> Result<(), String> {
        for (what, c) in [
            ("iris", Some(&self.iris)),
            ("iris_top", self.iris_top.as_ref()),
            ("iris_glow", self.iris_glow.as_ref()),
            ("pupil", self.pupil.as_ref()),
            ("sclera", self.sclera.as_ref()),
            ("lash", self.lash.as_ref()),
            ("lash_tip", self.lash_tip.as_ref()),
        ] {
            if let Some(c) = c
                && hex(c).is_none()
            {
                return Err(format!("eye.{what}: 색은 \"#rrggbb\" ({c})"));
            }
        }
        Ok(())
    }

    /// 윗눈꺼풀 곡선 (가로 x 에서 높이).
    fn upper(&self, x: f32) -> f32 {
        let h = self.open.clamp(0.2, 1.0);
        let p = self.arch.clamp(0.18, 1.2);
        h * (1.0 - x * x).max(0.0).powf(p) + self.tilt * 0.35 * (x + 1.0) * 0.5 - 0.08
    }

    /// 아랫눈꺼풀 곡선.
    fn lower(&self, x: f32) -> f32 {
        let h = self.open.clamp(0.2, 1.0);
        -h * 0.78 * (1.0 - x * x).max(0.0).powf(0.85) + self.tilt * 0.2 * (x + 1.0) * 0.5 - 0.08
    }

    /// 윗속눈썹 중심선 높이와 굵기. x ≤ 0.9 는 눈꺼풀을 따르고, 그 바깥은 접선을 이어 위로 휘며 가늘어진다.
    fn lash_line(&self, x: f32, lw: f32) -> (f32, f32) {
        let body = |x: f32| {
            let taper = 0.3 + 0.7 * (1.0 - (x * 0.92).powi(2)).max(0.0).sqrt();
            (self.upper(x) + lw * 0.3 * taper, lw * taper)
        };
        const END: f32 = 0.9;
        if x <= END {
            return body(x);
        }
        let (y0, w0) = body(END);
        let slope = (body(END).0 - body(END - 0.02).0) / 0.02;
        let u = x - END;
        let t = (u / 0.35).clamp(0.0, 1.0);
        (
            y0 + slope * u + u * u * 3.2 + self.tilt * 0.4 * u,
            w0 * (1.0 - t).powf(0.8),
        )
    }

    /// 한 점의 색 — (x, y) 는 −1..1, `px` 는 그림 한 픽셀의 좌표 폭 (경계 부드럽게).
    fn sample(&self, x: f32, y: f32, px: f32) -> Px {
        let lash_c = self
            .lash
            .as_deref()
            .and_then(hex)
            .unwrap_or([0.1, 0.06, 0.1]);
        let lash_tip_c = self.lash_tip.as_deref().and_then(hex);
        let detail = self.detail.clamp(0.0, 1.0);
        let lw = self.lash_width.clamp(0.02, 0.4) * 2.0;
        let mut out: Px = ([0.0; 3], 0.0);
        if self.closed {
            // 감은 눈 — 눈머리에서 눈꼬리로 휜 굵은 선 + 눈꼬리 끝 살짝.
            let xx = x / 0.88;
            if xx.abs() <= 1.05 {
                // curve > 0: 가운데가 내려간 ‿ (편안히 감음) · curve < 0: 가운데가 올라간 ^ (웃는 눈).
                let cy = self.curve * (xx * xx - 1.0) - 0.05 + self.tilt * 0.3 * (xx + 1.0) * 0.5;
                let w = lw * 0.55 * (0.45 + 0.55 * (1.0 - xx * xx).max(0.0).sqrt());
                let d = (y - cy).abs() - w * 0.5;
                let fade = edge((xx.abs() - 1.0) * 8.0, px * 8.0);
                let col = match lash_tip_c {
                    Some(tc) => mix(lash_c, tc, ((xx + 0.5) * 0.45).clamp(0.0, 0.45)),
                    None => lash_c,
                };
                out = over(
                    out,
                    col,
                    edge(d, px) * fade.max(if xx.abs() < 1.0 { 1.0 } else { 0.0 }),
                );
            }
            if self.crease > 0.0 && (-0.75..0.85).contains(&x) {
                let xx = x / 0.88;
                let cy = self.curve * (xx * xx - 1.0) - 0.05 + self.tilt * 0.3 * (xx + 1.0) * 0.5
                    + lw * 0.85;
                let taper = (1.0 - (x / 0.85).powi(2)).max(0.0).sqrt();
                let d = (y - cy).abs() - lw * 0.06 * (0.3 + 0.7 * taper);
                let cc = mix(lash_c, [0.55, 0.36, 0.36], 0.55);
                out = over(out, cc, edge(d, px) * self.crease.clamp(0.0, 1.0) * 0.65 * taper);
            }
            return out;
        }
        let iris = hex(&self.iris).unwrap_or([0.3, 0.3, 0.7]);
        let top = self
            .iris_top
            .as_deref()
            .and_then(hex)
            .unwrap_or(scale(iris, 0.35));
        let glow = self
            .iris_glow
            .as_deref()
            .and_then(hex)
            .unwrap_or(mix(iris, [1.0; 3], 0.45));
        let pupil = self
            .pupil
            .as_deref()
            .and_then(hex)
            .unwrap_or(scale(iris, 0.18));
        let sclera = self
            .sclera
            .as_deref()
            .and_then(hex)
            .unwrap_or([1.0, 1.0, 1.0]);
        let (up, lo) = (self.upper(x), self.lower(x));
        let inside_x = edge(x.abs() - 0.97, px);
        let soft_lo = px * (1.0 + self.soft_bottom.clamp(0.0, 1.0) * 8.0);
        let inside = edge(y - up, px).min(edge(lo - y, soft_lo)) * inside_x;
        if inside > 0.0 {
            // 흰자 — 위쪽은 눈꺼풀 그림자로 살짝 라벤더-블루 톤 음영.
            let shade = ((up - y) / 0.36).clamp(0.0, 1.0);
            let sclera_shadow = mix(sclera, [0.76, 0.75, 0.88], 0.52);
            let mut c = mix(sclera_shadow, sclera, shade);
            // 흰자 자체 알파 — soft_bottom 이 크면 눈 아래쪽 흰자가 피부로 자연스럽게 녹아든다.
            let sclera_a = 1.0
                - self.soft_bottom.clamp(0.0, 1.0)
                    * (1.0 - ((y - lo) / 0.35).clamp(0.0, 1.0))
                    * 0.55;
            let mut final_a = inside * sclera_a;
            // 홍채.
            let h = self.open.clamp(0.2, 1.0);
            // 가운데 세로에서 눈 뜬 반높이.
            let half = (self.upper(self.iris_x * 0.5) - self.lower(self.iris_x * 0.5)) * 0.5;
            let ry = self.iris_size * half;
            let rx = ry * self.iris_width.clamp(0.45, 1.35);
            let (cx, cy) = (
                self.iris_x * 0.5,
                (self.upper(self.iris_x * 0.5) + self.lower(self.iris_x * 0.5)) * 0.5
                    + self.iris_y * h
                    + half * 0.08,
            );
            let (dx, dy) = ((x - cx) / rx, (y - cy) / ry);
            let r = (dx * dx + dy * dy).sqrt();
            let iris_a = edge((r - 1.0) * rx, px);
            if iris_a > 0.0 {
                final_a = final_a.max(inside * iris_a);
                // 위(어둠) → 아래(반사광) 그라데이션 + 테두리 어둡게 + 아래쪽 반달 반사광.
                let t = ((cy + ry - y) / (2.0 * ry)).clamp(0.0, 1.0);
                let mut ic = mix(top, iris, (t * 1.55).min(1.0));
                // 아래쪽 초승달 반사광.
                let lower_arc = ((t - 0.52) / 0.48).clamp(0.0, 1.0);
                let crescent = lower_arc * (1.0 - ((r - 0.68).abs() / 0.38).clamp(0.0, 1.0));
                ic = mix(ic, glow, (lower_arc * 0.72 + crescent * 0.35 * detail).min(1.0));
                // 일러스트급 홍채 디테일: 방사형 결 + 안쪽 밝은 고리 + 동공 주변 발광 링.
                if detail > 0.0 {
                    let ang = dy.atan2(dx);
                    let rays = (ang * 14.0).sin() * 0.5 + 0.5;
                    let rays2 = (ang * 7.0 + 1.1).cos() * 0.5 + 0.5;
                    let mid_band = (1.0 - ((r - 0.62).abs() / 0.30).clamp(0.0, 1.0)) * (0.35 + 0.65 * t);
                    ic = mix(ic, glow, mid_band * (rays * 0.18 + rays2 * 0.14) * detail);
                    // 아래쪽 가장자리 파스텔 반사광 림.
                    let bright_rim = ((r - 0.70) / 0.16).clamp(0.0, 1.0)
                        * (1.0 - ((r - 0.86) / 0.12).clamp(0.0, 1.0))
                        * ((t - 0.58) / 0.42).clamp(0.0, 1.0);
                    ic = mix(ic, mix(glow, [1.0; 3], 0.45), bright_rim * 0.75 * detail);
                }
                // 바깥 테두리 — 위쪽은 깊게, 아래쪽은 조금 부드럽게.
                let ring_strength = 0.85 - 0.30 * t * detail;
                let ring = ((r - 0.78) / 0.22).clamp(0.0, 1.0);
                ic = mix(ic, scale(top, 0.58), ring * ring_strength);
                // 동공 (디테일 모드에서는 부드러운 외곽 링 + 살짝 깊은 중심).
                let pr = ((dx / 0.42).powi(2) + (dy / 0.50).powi(2)).sqrt();
                if detail > 0.0 {
                    let halo = (1.0 - ((pr - 1.15).abs() / 0.32).clamp(0.0, 1.0)) * (0.3 + 0.7 * t);
                    ic = mix(ic, mix(iris, glow, 0.5), halo * 0.35 * detail);
                }
                ic = mix(ic, pupil, edge((pr - 1.0) * rx * 0.42, px));
                c = mix(c, ic, iris_a);
            }
            // 윗눈꺼풀 그림자 (홍채 위까지 부드럽게 드리운다).
            let lid = ((up - y) / 0.24).clamp(0.0, 1.0);
            c = mix(scale(c, 0.58), c, lid * 0.68 + 0.32);
            out = over(out, c, final_a);
            // 하이라이트 — 큰 광택(위 안쪽) + 작은 반짝임(아래 바깥) + 디테일 보조 광택.
            if self.highlight > 0.0 {
                let hl = |hx: f32, hy: f32, rrx: f32, rry: f32| {
                    let d = (((x - hx) / rrx).powi(2) + ((y - hy) / rry).powi(2)).sqrt() - 1.0;
                    edge(d * rrx.min(rry), px)
                };
                let big = hl(cx - rx * 0.36, cy + ry * 0.40, rx * 0.28, ry * 0.26);
                let small = hl(cx + rx * 0.40, cy - ry * 0.42, rx * 0.12, ry * 0.12);
                let mut a = big.max(small);
                if detail > 0.0 {
                    // 위 바깥쪽 은은한 보조 광택 + 작은 별빛 점.
                    let soft_top = hl(cx + rx * 0.34, cy + ry * 0.34, rx * 0.14, ry * 0.10) * 0.55;
                    let pin = hl(cx - rx * 0.46, cy - ry * 0.18, rx * 0.07, ry * 0.07) * 0.85;
                    a = a.max(soft_top * detail).max(pin * detail);
                }
                out = over(out, [1.0, 1.0, 1.0], a * self.highlight * inside);
            }
        }
        // 윗속눈썹 — 눈꺼풀 선 위로 굵게. lash_tip 이 있으면 위·바깥쪽이 머리색 톤으로 자연스럽게 풀린다.
        if (-1.0..1.25).contains(&x) {
            let (cy, w) = self.lash_line(x, lw);
            let d = (y - cy).abs() - w * 0.5;
            let cov = edge(d, px);
            if cov > 0.0 {
                let mut lc = lash_c;
                if let Some(tc) = lash_tip_c {
                    let top_k = ((y - cy) / (w * 0.5).max(1e-4) * 0.5 + 0.5).clamp(0.0, 1.0);
                    let outer_k = ((x - 0.1) / 1.1).clamp(0.0, 1.0);
                    lc = mix(lash_c, tc, (top_k * 0.55 + outer_k * 0.35).clamp(0.0, 0.85));
                }
                out = over(out, lc, cov);
            }
        }
        // 디테일: 눈꼬리 바깥 섬세한 보조 속눈썹 가닥 2개.
        if detail > 0.0 && (0.76..1.22).contains(&x) {
            for (sx, lift, thick) in [(0.78, 0.22, 0.32), (0.86, -0.06, 0.26)] {
                if x >= sx && x <= sx + 0.32 {
                    let u = (x - sx) / 0.32;
                    let base_y = self.lash_line(sx, lw).0;
                    let ly = base_y + lift * u + u * u * 0.18 + self.tilt * 0.2 * u;
                    let w = lw * thick * (1.0 - u).powf(0.85);
                    let d = (y - ly).abs() - w * 0.5;
                    let col = lash_tip_c.map_or(lash_c, |tc| mix(lash_c, tc, 0.45));
                    out = over(out, col, edge(d, px) * detail * 0.9);
                }
            }
        }
        // 쌍꺼풀 선 — 윗속눈썹 위 가느다란 곡선 (텍스처 상단 경계 밖으로 나가지 않도록 안전 클램프).
        if self.crease > 0.0 && (-0.82..0.92).contains(&x) {
            let lift = lw * 0.82 + 0.05;
            let cy = (self.upper(x * 0.96) + lift).min(0.91);
            let taper = (1.0 - ((x - 0.05) / 0.88).powi(2)).max(0.0).sqrt();
            let d = (y - cy).abs() - lw * 0.065 * (0.25 + 0.75 * taper);
            let cc = mix(lash_c, [0.58, 0.36, 0.36], 0.52);
            out = over(out, cc, edge(d, px) * self.crease.clamp(0.0, 1.0) * 0.78 * taper);
        }
        // 아랫속눈썹 — 바깥쪽 절반에 가늘게 (+ 디테일 시 아주 연한 애교살 음영).
        if self.lower_lash && x > 0.32 && x < 0.96 {
            let lo = self.lower(x);
            let k = (1.0 - ((x - 0.66) / 0.30).powi(2)).max(0.0);
            let d = (y - (lo - lw * 0.05)).abs() - lw * 0.095 * k;
            let col = lash_tip_c.map_or(lash_c, |tc| mix(lash_c, tc, 0.35));
            out = over(out, col, edge(d, px) * 0.88);
        }
        if detail > 0.0 && (-0.65..0.75).contains(&x) {
            // 눈 아래 아주 연한 애교살 음영.
            let uy = self.lower(x) - lw * 0.42;
            let taper = (1.0 - ((x - 0.05) / 0.70).powi(2)).max(0.0).sqrt();
            let d = (y - uy).abs() - lw * 0.05;
            let uc = [0.76, 0.52, 0.52];
            out = over(out, uc, edge(d, px * 2.0) * 0.24 * detail * taper);
        }
        out
    }

    /// 그림을 만든다 (2×2 슈퍼샘플).
    pub fn render(&self) -> Rgba8 {
        let n = self.size.clamp(64, 1024);
        let mut img = Rgba8::new(n, n);
        let px = 2.0 / n as f32;
        for j in 0..n {
            for i in 0..n {
                let mut acc = [0.0f32; 4];
                for (sx, sy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                    // 가로는 살짝 넓게 (눈꼬리 삐침 자리).
                    let x = ((i as f32 + sx) / n as f32 * 2.0 - 1.0) * 1.25;
                    let y = 1.0 - (j as f32 + sy) / n as f32 * 2.0;
                    let (c, a) = self.sample(x, y, px * 1.25);
                    for k in 0..3 {
                        acc[k] += c[k] * a;
                    }
                    acc[3] += a;
                }
                let a = acc[3] / 4.0;
                let c = if acc[3] > 0.0 {
                    [acc[0] / acc[3], acc[1] / acc[3], acc[2] / acc[3]]
                } else {
                    [0.0; 3]
                };
                let to8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                img.put(i, j, [to8(c[0]), to8(c[1]), to8(c[2]), to8(a)]);
            }
        }
        bleed_transparent_rgb(&mut img, 2);
        img
    }
}

/// 투명(a=0) 픽셀에 인접 불투명 색을 번져 두어 `alpha: Blend` 선형 보간 시 검은 테두리가 끼지 않게 한다.
pub(crate) fn bleed_transparent_rgb(img: &mut Rgba8, passes: usize) {
    let (w, h) = (img.width as usize, img.height as usize);
    let mut valid: Vec<bool> = img.data.chunks_exact(4).map(|p| p[3] > 0).collect();
    for _ in 0..passes {
        let src = img.data.clone();
        let prev = valid.clone();
        for y in 0..h {
            for x in 0..w {
                let idx = y * w + x;
                if prev[idx] {
                    continue;
                }
                let mut acc = [0u32; 3];
                let mut cnt = 0u32;
                for dy in -1isize..=1 {
                    for dx in -1isize..=1 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let (nx, ny) = (x as isize + dx, y as isize + dy);
                        if nx < 0 || ny < 0 || nx >= w as isize || ny >= h as isize {
                            continue;
                        }
                        let ni = ny as usize * w + nx as usize;
                        if prev[ni] {
                            let o = ni * 4;
                            acc[0] += u32::from(src[o]);
                            acc[1] += u32::from(src[o + 1]);
                            acc[2] += u32::from(src[o + 2]);
                            cnt += 1;
                        }
                    }
                }
                if let Some(c) = std::num::NonZeroU32::new(cnt) {
                    let o = idx * 4;
                    img.data[o] = (acc[0] / c) as u8;
                    img.data[o + 1] = (acc[1] / c) as u8;
                    img.data[o + 2] = (acc[2] / c) as u8;
                    valid[idx] = true;
                }
            }
        }
    }
}

/// 그림 가로 −1.25..1.25 를 쓰므로, 눈 조각 UV 범위는 눈 폭의 1.25 배로 잡는다 — 이 배율.
pub const SPAN: f32 = 1.25;

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(extra: &str) -> EyeSpec {
        ron::Options::default()
            .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
            .from_str(&format!("(iris: \"#4a5ad0\"{extra})"))
            .unwrap()
    }

    /// `WC_EYE_DUMP=폴더` 면 눈 그림을 PNG 로 남긴다 (눈으로 확인용).
    #[test]
    fn dump_for_review() {
        let Ok(dir) = std::env::var("WC_EYE_DUMP") else {
            return;
        };
        for (name, extra) in [
            ("open", ""),
            ("tsurime", ", tilt: 0.25, open: 0.5"),
            ("tareme", ", tilt: -0.2, open: 0.7, iris_glow: \"#e08ab0\""),
            ("closed", ", closed: true"),
            ("happy", ", closed: true, curve: -0.3"),
        ] {
            let img = spec(&format!(", size: 256{extra}")).render();
            let path = std::path::Path::new(&dir).join(format!("eye_{name}.png"));
            std::fs::write(path, crate::export::encode_png(&img).unwrap()).unwrap();
        }
    }

    #[test]
    fn open_eye_has_iris_white_lash_and_transparent_outside() {
        let img = spec(", size: 128").render();
        let px = |x: u32, y: u32| {
            let o = ((y * img.width + x) * 4) as usize;
            [
                img.data[o],
                img.data[o + 1],
                img.data[o + 2],
                img.data[o + 3],
            ]
        };
        // 구석은 투명.
        assert_eq!(px(1, 1)[3], 0);
        assert_eq!(px(126, 126)[3], 0);
        // 가운데 아래쪽은 홍채 (불투명, 파랑이 빨강보다 강함).
        let c = px(64, 78);
        assert!(c[3] > 250 && c[2] > c[0], "{c:?}");
        // 홍채 위쪽이 아래쪽보다 어둡다 (그라데이션).
        let (t, b) = (px(64, 56), px(64, 82));
        assert!(u32::from(t[2]) < u32::from(b[2]), "{t:?} {b:?}");
        // 윗속눈썹: 가운데 위 어딘가에 어두운 불투명 픽셀.
        assert!((20..60).any(|y| {
            let p = px(64, y);
            p[3] > 200 && p[0] < 60 && p[2] < 60
        }));
    }

    #[test]
    fn closed_eye_is_a_thin_curve() {
        let img = spec(", size: 128, closed: true").render();
        let opaque = img.data.chunks_exact(4).filter(|p| p[3] > 128).count();
        assert!(opaque > 100 && opaque < 128 * 128 / 8, "{opaque}");
        assert!(spec(", lash: \"#zz\"").validate().is_err());
    }

    #[test]
    fn anime_eye_options_affect_iris_width_arch_and_soft_bottom() {
        let narrow = spec(", size: 128, iris_width: 0.65, arch: 0.6, soft_bottom: 0.0").render();
        let wide = spec(", size: 128, iris_width: 1.05, arch: 0.30, soft_bottom: 0.9, crease: 0.8, detail: 1.0, lash_tip: \"#8e586e\"").render();
        // 넓은 홍채는 가운데 행에서 파랑이 빨강보다 강한 픽셀이 더 넓게 퍼진다.
        let iris_px = |img: &Rgba8| {
            let y = 72u32;
            (0..img.width)
                .filter(|&x| {
                    let o = ((y * img.width + x) * 4) as usize;
                    img.data[o + 3] > 200 && img.data[o + 2] > img.data[o].saturating_add(15)
                })
                .count()
        };
        assert!(iris_px(&wide) > iris_px(&narrow), "{} <= {}", iris_px(&wide), iris_px(&narrow));
        assert!(spec(", lash_tip: \"bad\"").validate().is_err());
    }
}
