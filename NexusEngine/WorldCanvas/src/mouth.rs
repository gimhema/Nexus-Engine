//! 애니풍 입 그림 생성기 — 입 모양 종류와 값 몇 개로 그린다 (`.model.ron` 재질의 `mouth:`).
//!
//! 그림 좌표: 가로 −1..+1, 세로 −1(아래)..+1(위). 입 바깥은 투명 (알파 마스크로 얼굴 위에 얹는다).
//! 입 조각(Shell `region`)은 보통 가로가 더 길다 — 그림은 사각형에 늘려 붙으므로 모양은 그만큼 옆으로 퍼진다.

use serde::Deserialize;

use crate::export::Rgba8;

/// 입 모양 종류.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub enum MouthKind {
    /// 다문 입 — 휜 선 (curve + ‿ 미소, − ⌒ 시무룩).
    #[default]
    Line,
    /// 웃으며 벌린 입 — 위가 거의 평평하고 아래가 둥근 D자. 혀·윗니.
    Smile,
    /// 동그랗게 벌린 입 (오·놀람).
    Open,
    /// 크게 벌린 입 (아!·외침) — 위가 넓고 아래가 둥근 V.
    Shout,
    /// 시무룩·화남 — 양끝이 내려간 선.
    Frown,
    /// 고양이 입 ω.
    Cat,
}

fn d_size() -> u32 {
    128
}
fn d_width() -> f32 {
    0.7
}
fn d_open() -> f32 {
    0.6
}
fn d_curve() -> f32 {
    0.25
}
fn d_line() -> f32 {
    0.07
}
fn yes() -> bool {
    true
}

/// 입 그림 설정. 색은 sRGB `"#rrggbb"`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MouthSpec {
    #[serde(default)]
    pub kind: MouthKind,
    #[serde(default = "d_size")]
    pub size: u32,
    /// 입 폭 (그림 폭 대비 0..1).
    #[serde(default = "d_width")]
    pub width: f32,
    /// 벌림 (0..1) — Smile·Open·Shout.
    #[serde(default = "d_open")]
    pub open: f32,
    /// 휨 — Line·Frown 의 곡률, Smile 의 입꼬리 올림.
    #[serde(default = "d_curve")]
    pub curve: f32,
    /// 선 굵기 (그림 높이 대비).
    #[serde(default = "d_line")]
    pub line_width: f32,
    #[serde(default)]
    pub teeth: bool,
    #[serde(default = "yes")]
    pub tongue: bool,
    /// 입술 선 색.
    #[serde(default)]
    pub line: Option<String>,
    /// 입 안 색.
    #[serde(default)]
    pub inside: Option<String>,
    #[serde(default)]
    pub tongue_color: Option<String>,
    #[serde(default)]
    pub teeth_color: Option<String>,
    /// 아랫입술 은은한 혈색·광택 (0 없음 .. 1 — Line·Smile 아래 작은 립 틴트).
    #[serde(default)]
    pub gloss: f32,
    #[serde(default)]
    pub gloss_color: Option<String>,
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

type Px = ([f32; 3], f32);

fn over(dst: Px, src: [f32; 3], a: f32) -> Px {
    let a = a.clamp(0.0, 1.0);
    let out_a = a + dst.1 * (1.0 - a);
    if out_a <= 1e-6 {
        return ([0.0; 3], 0.0);
    }
    let mut c = [0.0; 3];
    for k in 0..3 {
        c[k] = (src[k] * a + dst.0[k] * dst.1 * (1.0 - a)) / out_a;
    }
    (c, out_a)
}

fn edge(d: f32, w: f32) -> f32 {
    (0.5 - d / w).clamp(0.0, 1.0)
}

impl MouthSpec {
    pub fn validate(&self) -> Result<(), String> {
        for (what, c) in [
            ("line", self.line.as_ref()),
            ("inside", self.inside.as_ref()),
            ("tongue_color", self.tongue_color.as_ref()),
            ("teeth_color", self.teeth_color.as_ref()),
            ("gloss_color", self.gloss_color.as_ref()),
        ] {
            if let Some(c) = c
                && hex(c).is_none()
            {
                return Err(format!("mouth.{what}: 색은 \"#rrggbb\" ({c})"));
            }
        }
        Ok(())
    }

    /// 벌린 입의 위·아래 경계 (정규화 x: −1..1 이 입 폭).
    fn bounds(&self, u: f32) -> Option<(f32, f32)> {
        let o = self.open.clamp(0.05, 1.0);
        let k = (1.0 - u * u).max(0.0);
        match self.kind {
            MouthKind::Smile => {
                // 위: 입꼬리 쪽이 살짝 올라간 거의 평평한 선, 아래: 둥근 D.
                let top = 0.25 + self.curve * 0.35 * u * u;
                Some((top, top - o * 0.9 * k.powf(0.6) - 0.02))
            }
            MouthKind::Open => {
                let ry = o * 0.55;
                let h = ry * k.sqrt();
                Some((h, -h))
            }
            MouthKind::Shout => {
                // 아! — 위는 넓고 거의 평평, 아래는 둥근 V 로 깊게.
                let top = 0.3 * o + 0.04 * u * u;
                let lo = top - o * 1.15 * (1.0 - u.abs().powf(1.5)).max(0.0).powf(0.75) - 0.03;
                Some((top, lo))
            }
            _ => None,
        }
    }

    fn sample(&self, x: f32, y: f32, px: f32) -> Px {
        let line_c = self
            .line
            .as_deref()
            .and_then(hex)
            .unwrap_or([0.42, 0.16, 0.19]);
        let inside_c = self
            .inside
            .as_deref()
            .and_then(hex)
            .unwrap_or([0.48, 0.12, 0.18]);
        let tongue_c = self
            .tongue_color
            .as_deref()
            .and_then(hex)
            .unwrap_or([0.88, 0.44, 0.5]);
        let teeth_c = self
            .teeth_color
            .as_deref()
            .and_then(hex)
            .unwrap_or([1.0, 1.0, 1.0]);
        let gloss_c = self
            .gloss_color
            .as_deref()
            .and_then(hex)
            .unwrap_or([0.94, 0.58, 0.62]);
        let gloss = self.gloss.clamp(0.0, 1.0);
        let w = self.width.clamp(0.1, 1.0);
        let u = x / w;
        let lw = self.line_width.clamp(0.01, 0.3) * 2.0;
        let mut out: Px = ([0.0; 3], 0.0);
        match self.kind {
            MouthKind::Line | MouthKind::Frown => {
                if gloss > 0.0 && u.abs() <= 0.72 {
                    let c = if self.kind == MouthKind::Frown {
                        self.curve.abs()
                    } else {
                        -self.curve
                    };
                    let cy = c * (1.0 - u * u) * 0.5 - lw * 1.15;
                    let d = ((u / 0.55).powi(2) + ((y - cy) / (lw * 0.9)).powi(2)).sqrt();
                    let ga = (1.0 - d).clamp(0.0, 1.0).powf(1.4) * 0.45 * gloss;
                    out = over(out, gloss_c, ga);
                }
                if u.abs() <= 1.0 {
                    let c = if self.kind == MouthKind::Frown {
                        self.curve.abs()
                    } else {
                        -self.curve
                    };
                    // y = c(1 − u²) — Line(curve +) 는 가운데가 내려간 ‿.
                    let cy = c * (1.0 - u * u) * 0.5;
                    let taper = 0.28 + 0.72 * (1.0 - u * u).max(0.0).sqrt();
                    let d = (y - cy).abs() - lw * 0.5 * taper;
                    out = over(out, line_c, edge(d, px));
                }
            }
            MouthKind::Cat => {
                // ω — 두 개의 작은 ‿ 가 가운데서 만난다.
                if u.abs() <= 1.0 {
                    let su = (u.abs() - 0.5) * 2.0;
                    let cy = -self.curve.abs().max(0.15) * 0.5 * (1.0 - su * su);
                    let taper = 0.5 + 0.5 * (1.0 - su * su).max(0.0).sqrt();
                    let d = (y - cy).abs() - lw * 0.5 * taper;
                    out = over(out, line_c, edge(d, px));
                }
            }
            MouthKind::Smile | MouthKind::Open | MouthKind::Shout => {
                let Some((up, lo)) = (u.abs() <= 1.0).then(|| self.bounds(u)).flatten() else {
                    return out;
                };
                let inside = edge(y - up, px).min(edge(lo - y, px)) * edge(u.abs() - 1.0, px / w);
                if inside > 0.0 {
                    let mut c = inside_c;
                    // 혀 — 아래쪽 둥근 덩어리.
                    if self.tongue && self.kind != MouthKind::Open {
                        let ty = lo + (up - lo) * 0.25;
                        let d = ((u * 0.9).powi(2)
                            + ((y - ty) / ((up - lo) * 0.45).max(1e-3)).powi(2))
                        .sqrt();
                        let t = edge((d - 1.0) * (up - lo) * 0.4, px);
                        c = mix(c, tongue_c, t);
                    }
                    // 윗니 — 위 경계 아래 띠.
                    if self.teeth && self.kind != MouthKind::Open {
                        let band = (up - lo) * 0.22;
                        let t = edge((up - band) - y, px) * edge(u.abs() - 0.85, px / w);
                        c = mix(c, teeth_c, t);
                    }
                    out = over(out, c, inside);
                }
                // 입술 선 — 위 경계는 굵게, 아래는 가늘게.
                let du = (y - up).abs() - lw * 0.32;
                let dl = (y - lo).abs() - lw * 0.18;
                out = over(out, line_c, edge(du, px).max(edge(dl, px) * 0.8));
            }
        }
        out
    }

    /// 그림을 만든다 (2×2 슈퍼샘플).
    pub fn render(&self) -> Rgba8 {
        let n = self.size.clamp(32, 1024);
        let mut img = Rgba8::new(n, n);
        let px = 2.0 / n as f32;
        for j in 0..n {
            for i in 0..n {
                let mut acc = [0.0f32; 4];
                for (sx, sy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                    let x = (i as f32 + sx) / n as f32 * 2.0 - 1.0;
                    let y = 1.0 - (j as f32 + sy) / n as f32 * 2.0;
                    let (c, a) = self.sample(x, y, px);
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
        crate::eye::bleed_transparent_rgb(&mut img, 2);
        img
    }
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(s: &str) -> MouthSpec {
        ron::Options::default()
            .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
            .from_str(s)
            .unwrap()
    }

    fn coverage(img: &Rgba8) -> usize {
        img.data.chunks_exact(4).filter(|p| p[3] > 128).count()
    }

    #[test]
    fn kinds_differ_in_coverage() {
        let line = coverage(&spec("(kind: Line, size: 64)").render());
        let smile = coverage(&spec("(kind: Smile, size: 64, teeth: true)").render());
        let shout = coverage(&spec("(kind: Shout, size: 64, open: 0.9)").render());
        // 다문 입은 가는 선, 벌린 입은 넓은 면.
        assert!(
            line > 20 && line < smile && smile < shout + 2000,
            "{line} {smile} {shout}"
        );
        assert!(smile > line * 3);
        // 구석은 투명.
        let img = spec("(kind: Open, size: 64)").render();
        assert_eq!(img.data[3], 0);
        assert!(spec("(line: \"#xyz\")").validate().is_err());
    }

    /// `WC_MOUTH_DUMP=폴더` 면 입 그림을 PNG 로 남긴다 (눈으로 확인용).
    #[test]
    fn dump_for_review() {
        let Ok(dir) = std::env::var("WC_MOUTH_DUMP") else {
            return;
        };
        for (name, s) in [
            ("line", "(kind: Line, curve: 0.25)"),
            ("smile", "(kind: Smile, open: 0.6, teeth: true)"),
            ("open", "(kind: Open, open: 0.7, width: 0.45)"),
            ("shout", "(kind: Shout, open: 0.9)"),
            ("frown", "(kind: Frown, curve: 0.3, width: 0.5)"),
            ("cat", "(kind: Cat, width: 0.6)"),
        ] {
            let img = spec(s).render();
            let path = std::path::Path::new(&dir).join(format!("mouth_{name}.png"));
            std::fs::write(path, crate::export::encode_png(&img).unwrap()).unwrap();
        }
    }
}
