//! 2D RGBA 외부 이미지 로드(`image`) 및 Live2D식 연속 변형(`deform`) 엔진.
//!
//! 규격화된 8방향 캐릭터 시트(CharSheet)나 고해상도 2D 일러스트 PNG 를 `.canvas` 로 불러와
//! 고품질 리샘플링(다운스케일 시 면적 평균 필터 + 업스케일 시 바이큐빅)으로 합성하고,
//! `deform` 블록으로 호흡(`breathe`)·머리 끄덕임(`head`)·머리카락/치마/코트 바람 흔들림(`sway`)·
//! 국소 흔들림(`wave`)을 연속 역매핑(Catmull-Rom)으로 부드럽게 애니메이션한다.

use std::fmt;
use std::path::Path;

use crate::bitmap::Bitmap;
use crate::color::Palette;
use crate::error::{Error, Result};
use crate::export::{Rgba8, decode_png};

/// 100배 정수 고정소수점 (`1.25` → `125`) — 결정적 문서 모델과 `Eq` 유지.
#[must_use]
pub fn fixed(s: &str) -> Option<i32> {
    let v: f32 = s.parse().ok()?;
    v.is_finite().then(|| (v * 100.0).round() as i32)
}

fn f32_of(v: i32) -> f32 {
    v as f32 / 100.0
}

fn show_f(v: i32) -> String {
    if v % 100 == 0 {
        (v / 100).to_string()
    } else {
        format!("{:.2}", f32_of(v))
    }
}

/// 외부 PNG 이미지를 RGBA 레이어에 합성하는 연산.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageOp {
    /// `.canvas` 파일 폴더 기준 상대 경로.
    pub path: String,
    /// 목표 좌상단 `(x, y)` (기본 `0, 0`).
    pub x: i32,
    pub y: i32,
    /// 목표 크기 `(w, h)`. `None` 이면 원본 PNG 크기 그대로.
    pub size: Option<(u32, u32)>,
}

impl fmt::Display for ImageOp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "image {}", self.path)?;
        if self.x != 0 || self.y != 0 || self.size.is_some() {
            write!(f, " {} {}", self.x, self.y)?;
        }
        if let Some((w, h)) = self.size {
            write!(f, " {w} {h}")?;
        }
        Ok(())
    }
}

/// `deform` 블록 안의 개별 변형 명령 (모든 부동소수점은 ×100 고정소수점).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeformCmd {
    /// 발밑 접지 기준점 `(px, py)`.
    Pivot { px: i32, py: i32 },
    /// 상체·가슴 호흡: `y_bot` 아래는 지면에 고정, `y_top` 쪽으로 갈수록 `dy`(위 음수) 이동 및 `sx`(×100, 예: `2.0` = +2%) 가로 팽창.
    Breathe {
        y_top: i32,
        y_bot: i32,
        dy: i32,
        sx: i32,
    },
    /// 부드러운 타원 가중치 머리 기울기·끄덕임.
    Head {
        cx: i32,
        cy: i32,
        rx: i32,
        ry: i32,
        deg: i32,
        dx: i32,
        dy: i32,
    },
    /// 머리카락·코트·치마·리본 바람 물결: `y0`(고정 뿌리) → `y1`(끝단 최대 진폭).
    /// `side_min_dx > 0` 이면 중심축(`pivot.x`)에서 `side_min_dx` 이상 떨어진 외곽 영역(코트자락·옆머리)만 강하게 흔들린다.
    Sway {
        y0: i32,
        y1: i32,
        amp_x: i32,
        amp_y: i32,
        phase: i32,
        side_min_dx: i32,
    },
    /// 국소 가우시안 밀기/당기기 (소매·태슬·모자 끝·귀 쫑긋).
    Wave {
        cx: i32,
        cy: i32,
        rx: i32,
        ry: i32,
        dx: i32,
        dy: i32,
    },
    /// 전신 기준점(pivot) 변환: 이동(`dx`, `dy`), 전경/후경 기울기(`lean_deg`), 스쿼시/스트레치(`sx%`, `sy%`).
    Body {
        dx: i32,
        dy: i32,
        lean_deg: i32,
        sx: i32,
        sy: i32,
    },
    /// 2D 좌/우 다리 교차 보폭(걷기): `hip_y`~`foot_y` 구간에서 `split_x` 기준 왼다리(`l_dx`,`l_dy`)·오른다리(`r_dx`,`r_dy`) 분리 이동.
    /// `max_x > 0` 이면 `|x - split_x| <= max_x` 범위(가운데 다리)에만 적용되어 외곽 코트자락은 찢어지지 않는다.
    Stride {
        hip_y: i32,
        foot_y: i32,
        l_dx: i32,
        l_dy: i32,
        r_dx: i32,
        r_dy: i32,
        split_x: i32,
        max_x: i32,
    },
    /// 국소 팔/무기/상체 회전·스윙 (어깨·손목 기준 부드러운 가우시안 회전·이동).
    Limb {
        cx: i32,
        cy: i32,
        rx: i32,
        ry: i32,
        deg: i32,
        dx: i32,
        dy: i32,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeformBlock {
    pub cmds: Vec<DeformCmd>,
}

impl fmt::Display for DeformBlock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "deform")?;
        for c in &self.cmds {
            match *c {
                DeformCmd::Pivot { px, py } => {
                    writeln!(f, "    pivot {} {}", show_f(px), show_f(py))?;
                }
                DeformCmd::Breathe {
                    y_top,
                    y_bot,
                    dy,
                    sx,
                } => {
                    writeln!(
                        f,
                        "    breathe {} {} {} {}",
                        show_f(y_top),
                        show_f(y_bot),
                        show_f(dy),
                        show_f(sx)
                    )?;
                }
                DeformCmd::Head {
                    cx,
                    cy,
                    rx,
                    ry,
                    deg,
                    dx,
                    dy,
                } => {
                    writeln!(
                        f,
                        "    head {} {} {} {} {} {} {}",
                        show_f(cx),
                        show_f(cy),
                        show_f(rx),
                        show_f(ry),
                        show_f(deg),
                        show_f(dx),
                        show_f(dy)
                    )?;
                }
                DeformCmd::Sway {
                    y0,
                    y1,
                    amp_x,
                    amp_y,
                    phase,
                    side_min_dx,
                } => {
                    write!(
                        f,
                        "    sway {} {} {} {} {}",
                        show_f(y0),
                        show_f(y1),
                        show_f(amp_x),
                        show_f(amp_y),
                        show_f(phase)
                    )?;
                    if side_min_dx > 0 {
                        write!(f, " {}", show_f(side_min_dx))?;
                    }
                    writeln!(f)?;
                }
                DeformCmd::Wave {
                    cx,
                    cy,
                    rx,
                    ry,
                    dx,
                    dy,
                } => {
                    writeln!(
                        f,
                        "    wave {} {} {} {} {} {}",
                        show_f(cx),
                        show_f(cy),
                        show_f(rx),
                        show_f(ry),
                        show_f(dx),
                        show_f(dy)
                    )?;
                }
                DeformCmd::Body {
                    dx,
                    dy,
                    lean_deg,
                    sx,
                    sy,
                } => {
                    writeln!(
                        f,
                        "    body {} {} {} {} {}",
                        show_f(dx),
                        show_f(dy),
                        show_f(lean_deg),
                        show_f(sx),
                        show_f(sy)
                    )?;
                }
                DeformCmd::Stride {
                    hip_y,
                    foot_y,
                    l_dx,
                    l_dy,
                    r_dx,
                    r_dy,
                    split_x,
                    max_x,
                } => {
                    write!(
                        f,
                        "    stride {} {} {} {} {} {} {}",
                        show_f(hip_y),
                        show_f(foot_y),
                        show_f(l_dx),
                        show_f(l_dy),
                        show_f(r_dx),
                        show_f(r_dy),
                        show_f(split_x)
                    )?;
                    if max_x > 0 {
                        write!(f, " {}", show_f(max_x))?;
                    }
                    writeln!(f)?;
                }
                DeformCmd::Limb {
                    cx,
                    cy,
                    rx,
                    ry,
                    deg,
                    dx,
                    dy,
                } => {
                    writeln!(
                        f,
                        "    limb {} {} {} {} {} {} {}",
                        show_f(cx),
                        show_f(cy),
                        show_f(rx),
                        show_f(ry),
                        show_f(deg),
                        show_f(dx),
                        show_f(dy)
                    )?;
                }
            }
        }
        write!(f, "end")
    }
}

fn over_rgba(dst: [u8; 4], src: [u8; 4]) -> [u8; 4] {
    let sa = src[3] as f32 / 255.0;
    if sa <= 0.0 {
        return dst;
    }
    if sa >= 1.0 {
        return src;
    }
    let da = dst[3] as f32 / 255.0;
    let oa = sa + da * (1.0 - sa);
    if oa <= 1e-6 {
        return [0, 0, 0, 0];
    }
    let mix = |sc: u8, dc: u8| -> u8 {
        ((sc as f32 * sa + dc as f32 * da * (1.0 - sa)) / oa)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    [
        mix(src[0], dst[0]),
        mix(src[1], dst[1]),
        mix(src[2], dst[2]),
        (oa * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

fn lanczos2(x: f32) -> f32 {
    let ax = x.abs();
    if ax < 1e-6 {
        1.0
    } else if ax < 2.0 {
        let px = std::f32::consts::PI * ax;
        (px.sin() / px) * ((px * 0.5).sin() / (px * 0.5))
    } else {
        0.0
    }
}

/// Premultiplied RGBA Lanczos-2 고품질 리샘플링 (애니 선화 선명도 유지).
fn resample_rgba(src: &Rgba8, dst_w: u32, dst_h: u32) -> Vec<[u8; 4]> {
    let (sw, sh) = (src.width as usize, src.height as usize);
    let (dw, dh) = (dst_w as usize, dst_h as usize);
    if sw == 0 || sh == 0 || dw == 0 || dh == 0 {
        return vec![[0; 4]; dw * dh];
    }
    if sw == dw && sh == dh {
        return src
            .data
            .chunks_exact(4)
            .map(|c| [c[0], c[1], c[2], c[3]])
            .collect();
    }

    // 1단계: 가로 리샘플 (premultiplied f32)
    let scale_x = sw as f32 / dw as f32;
    let rad_x = 2.0 * scale_x.max(1.0);
    let mut tmp = vec![[0.0_f32; 4]; sh * dw];
    for dx in 0..dw {
        let cx = (dx as f32 + 0.5) * scale_x - 0.5;
        let x0 = (cx - rad_x).floor().max(0.0) as usize;
        let x1 = (cx + rad_x).ceil().min((sw - 1) as f32) as usize;
        let mut weights = Vec::with_capacity(x1 - x0 + 1);
        let mut wsum = 0.0_f32;
        for sx in x0..=x1 {
            let w = lanczos2((sx as f32 - cx) / scale_x.max(1.0));
            weights.push((sx, w));
            wsum += w;
        }
        let inv = if wsum.abs() > 1e-6 { 1.0 / wsum } else { 0.0 };
        for sy in 0..sh {
            let mut acc = [0.0_f32; 4];
            for &(sx, w) in &weights {
                let off = (sy * sw + sx) * 4;
                let a = src.data[off + 3] as f32 / 255.0;
                let wn = w * inv;
                acc[0] += src.data[off] as f32 * a * wn;
                acc[1] += src.data[off + 1] as f32 * a * wn;
                acc[2] += src.data[off + 2] as f32 * a * wn;
                acc[3] += a * wn;
            }
            tmp[sy * dw + dx] = acc;
        }
    }

    // 2단계: 세로 리샘플
    let scale_y = sh as f32 / dh as f32;
    let rad_y = 2.0 * scale_y.max(1.0);
    let mut out = vec![[0u8; 4]; dw * dh];
    for dy in 0..dh {
        let cy = (dy as f32 + 0.5) * scale_y - 0.5;
        let y0 = (cy - rad_y).floor().max(0.0) as usize;
        let y1 = (cy + rad_y).ceil().min((sh - 1) as f32) as usize;
        let mut weights = Vec::with_capacity(y1 - y0 + 1);
        let mut wsum = 0.0_f32;
        for sy in y0..=y1 {
            let w = lanczos2((sy as f32 - cy) / scale_y.max(1.0));
            weights.push((sy, w));
            wsum += w;
        }
        let inv = if wsum.abs() > 1e-6 { 1.0 / wsum } else { 0.0 };
        for dx in 0..dw {
            let mut acc = [0.0_f32; 4];
            for &(sy, w) in &weights {
                let p = tmp[sy * dw + dx];
                let wn = w * inv;
                acc[0] += p[0] * wn;
                acc[1] += p[1] * wn;
                acc[2] += p[2] * wn;
                acc[3] += p[3] * wn;
            }
            let a = acc[3].clamp(0.0, 1.0);
            if a <= 1.0 / 510.0 {
                out[dy * dw + dx] = [0, 0, 0, 0];
            } else {
                out[dy * dw + dx] = [
                    (acc[0] / a).round().clamp(0.0, 255.0) as u8,
                    (acc[1] / a).round().clamp(0.0, 255.0) as u8,
                    (acc[2] / a).round().clamp(0.0, 255.0) as u8,
                    (a * 255.0).round().clamp(0.0, 255.0) as u8,
                ];
            }
        }
    }
    out
}

/// 외부 PNG 파일을 읽어 `bm` 의 RGBA 레이어에 알파 합성한다.
pub fn render_image(
    bm: &mut Bitmap,
    pal: &Palette,
    base_dir: Option<&Path>,
    op: &ImageOp,
) -> Result<()> {
    let full = match base_dir {
        Some(d) => d.join(&op.path),
        None => Path::new(&op.path).to_path_buf(),
    };
    let bytes =
        std::fs::read(&full).map_err(|e| Error::new(format!("image {}: {e}", full.display())))?;
    let png = decode_png(&bytes)
        .map_err(|e| Error::new(format!("image {}: {}", full.display(), e.msg)))?;
    let (tw, th) = op.size.unwrap_or((png.width, png.height));
    let pixels = resample_rgba(&png, tw, th);
    let (bw, bh) = (bm.width() as i32, bm.height() as i32);
    let dst = bm.ensure_rgba(pal);
    for sy in 0..th as i32 {
        let dy = op.y + sy;
        if dy < 0 || dy >= bh {
            continue;
        }
        for sx in 0..tw as i32 {
            let dx = op.x + sx;
            if dx < 0 || dx >= bw {
                continue;
            }
            let sp = pixels[sy as usize * tw as usize + sx as usize];
            if sp[3] > 0 {
                let idx = dy as usize * bw as usize + dx as usize;
                dst[idx] = over_rgba(dst[idx], sp);
            }
        }
    }
    Ok(())
}

fn catmull_rom(t: f32) -> [f32; 4] {
    let t2 = t * t;
    let t3 = t2 * t;
    [
        -0.5 * t3 + t2 - 0.5 * t,
        1.5 * t3 - 2.5 * t2 + 1.0,
        -1.5 * t3 + 2.0 * t2 + 0.5 * t,
        0.5 * t3 - 0.5 * t2,
    ]
}

/// Premultiplied Catmull-Rom 바이큐빅 표본 (선화 뭉개짐 최소화!).
fn sample_bicubic(src: &[[u8; 4]], w: i32, h: i32, fx: f32, fy: f32) -> [u8; 4] {
    if fx < -1.0 || fy < -1.0 || fx > w as f32 || fy > h as f32 {
        return [0, 0, 0, 0];
    }
    let sx = fx - 0.5;
    let sy = fy - 0.5;
    let ix = sx.floor() as i32;
    let iy = sy.floor() as i32;
    let wx = catmull_rom(sx - ix as f32);
    let wy = catmull_rom(sy - iy as f32);

    let mut acc = [0.0_f32; 4];
    for j in 0..4 {
        let py = iy - 1 + j as i32;
        if py < 0 || py >= h {
            continue;
        }
        let wj = wy[j];
        for i in 0..4 {
            let px = ix - 1 + i as i32;
            if px < 0 || px >= w {
                continue;
            }
            let c = src[(py * w + px) as usize];
            if c[3] == 0 {
                continue;
            }
            let a = c[3] as f32 / 255.0;
            let wt = wj * wx[i];
            acc[0] += c[0] as f32 * a * wt;
            acc[1] += c[1] as f32 * a * wt;
            acc[2] += c[2] as f32 * a * wt;
            acc[3] += a * wt;
        }
    }
    let a = acc[3].clamp(0.0, 1.0);
    if a <= 1.0 / 510.0 {
        return [0, 0, 0, 0];
    }
    [
        (acc[0] / a).round().clamp(0.0, 255.0) as u8,
        (acc[1] / a).round().clamp(0.0, 255.0) as u8,
        (acc[2] / a).round().clamp(0.0, 255.0) as u8,
        (a * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let span = edge1 - edge0;
    if span.abs() < 1e-6 {
        return 0.0;
    }
    let t = ((x - edge0) / span).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// `deform` 블록을 `bm` 의 RGBA 레이어에 역매핑 적용한다.
pub fn render_deform(bm: &mut Bitmap, pal: &Palette, block: &DeformBlock) {
    let (w, h) = (bm.width() as i32, bm.height() as i32);
    if w <= 0 || h <= 0 || block.cmds.is_empty() {
        return;
    }
    let mut pivot = (w as f32 * 0.5, h as f32 * 0.88);
    for cmd in &block.cmds {
        if let DeformCmd::Pivot { px, py } = *cmd {
            pivot = (f32_of(px), f32_of(py));
        }
    }

    let src = bm.ensure_rgba(pal).to_vec();
    let mut out = vec![[0u8; 4]; src.len()];

    for py in 0..h {
        let dy_f = py as f32 + 0.5;
        for px in 0..w {
            let dx_f = px as f32 + 0.5;
            // 역매핑: 목표 좌표 (dx_f, dy_f) 에 대응하는 원본 좌표 (sx, sy) 계산
            let (mut sx, mut sy) = (dx_f, dy_f);

            for cmd in block.cmds.iter().rev() {
                match *cmd {
                    DeformCmd::Pivot { .. } => {}
                    DeformCmd::Breathe {
                        y_top,
                        y_bot,
                        dy,
                        sx: sx_pct,
                    } => {
                        let yt = f32_of(y_top);
                        let yb = f32_of(y_bot);
                        let lift = f32_of(dy);
                        let expand = f32_of(sx_pct) / 100.0;
                        // 발끝(yb) 아래는 0, 가슴~머리(yt) 쪽으로 매끄럽게 1.0
                        let w_lift = smoothstep(yb, yt, sy);
                        // 가로 호흡 팽창은 가슴·어깨 띠 중앙에서 최대, 발과 정수리에서는 0
                        let mid = 0.5 * (yt + yb);
                        let half = (yb - yt).abs().max(1.0) * 0.5;
                        let bell = (1.0 - ((sy - mid) / half).clamp(-1.0, 1.0).powi(2)).max(0.0);
                        let bell = bell * bell;
                        sy -= lift * w_lift;
                        let scale_x = 1.0 + expand * bell;
                        if scale_x > 0.1 {
                            sx = pivot.0 + (sx - pivot.0) / scale_x;
                        }
                    }
                    DeformCmd::Head {
                        cx,
                        cy,
                        rx,
                        ry,
                        deg,
                        dx,
                        dy,
                    } => {
                        let (hcx, hcy) = (f32_of(cx), f32_of(cy));
                        let (hrx, hry) = (f32_of(rx).max(1.0), f32_of(ry).max(1.0));
                        let nx = (sx - hcx) / hrx;
                        let ny = (sy - hcy) / hry;
                        let r2 = nx * nx + ny * ny;
                        if r2 < 2.25 {
                            let wt = (-r2 * 1.45).exp();
                            let ang = -f32_of(deg).to_radians() * wt;
                            let (s, c) = ang.sin_cos();
                            let ox = sx - hcx - f32_of(dx) * wt;
                            let oy = sy - hcy - f32_of(dy) * wt;
                            sx = hcx + c * ox - s * oy;
                            sy = hcy + s * ox + c * oy;
                        }
                    }
                    DeformCmd::Sway {
                        y0,
                        y1,
                        amp_x,
                        amp_y,
                        phase,
                        side_min_dx,
                    } => {
                        let ya = f32_of(y0);
                        let yb = f32_of(y1);
                        let t = smoothstep(ya, yb, sy);
                        if t > 0.001 {
                            let side_w = if side_min_dx > 0 {
                                let dmin = f32_of(side_min_dx);
                                smoothstep(dmin * 0.45, dmin * 1.15, (sx - pivot.0).abs())
                            } else {
                                1.0
                            };
                            let w_total = t * t * side_w;
                            let ph = f32_of(phase);
                            let wave = (ph + t * 2.2).sin();
                            let wave_y = (ph + t * 2.2).cos();
                            sx -= f32_of(amp_x) * wave * w_total;
                            sy -= f32_of(amp_y) * wave_y * w_total;
                        }
                    }
                    DeformCmd::Wave {
                        cx,
                        cy,
                        rx,
                        ry,
                        dx,
                        dy,
                    } => {
                        let (wcx, wcy) = (f32_of(cx), f32_of(cy));
                        let (wrx, wry) = (f32_of(rx).max(1.0), f32_of(ry).max(1.0));
                        let nx = (sx - wcx) / wrx;
                        let ny = (sy - wcy) / wry;
                        let r2 = nx * nx + ny * ny;
                        if r2 < 3.0 {
                            let wt = (-r2 * 1.6).exp();
                            sx -= f32_of(dx) * wt;
                            sy -= f32_of(dy) * wt;
                        }
                    }
                    DeformCmd::Body {
                        dx,
                        dy,
                        lean_deg,
                        sx: sx_pct,
                        sy: sy_pct,
                    } => {
                        let ox = sx - pivot.0 - f32_of(dx);
                        let oy = sy - pivot.1 - f32_of(dy);
                        let ang = -f32_of(lean_deg).to_radians();
                        let (s, c) = ang.sin_cos();
                        let rx = c * ox - s * oy;
                        let ry = s * ox + c * oy;
                        let scale_x = (1.0 + f32_of(sx_pct) / 100.0).max(0.2);
                        let scale_y = (1.0 + f32_of(sy_pct) / 100.0).max(0.2);
                        sx = pivot.0 + rx / scale_x;
                        sy = pivot.1 + ry / scale_y;
                    }
                    DeformCmd::Stride {
                        hip_y,
                        foot_y,
                        l_dx,
                        l_dy,
                        r_dx,
                        r_dy,
                        split_x,
                        max_x,
                    } => {
                        let hy = f32_of(hip_y);
                        let fy = f32_of(foot_y);
                        let wy = smoothstep(hy, fy, sy);
                        if wy > 0.001 {
                            let spx = f32_of(split_x);
                            let mask = if max_x > 0 {
                                let mx = f32_of(max_x);
                                1.0 - smoothstep(mx * 0.72, mx * 1.15, (sx - spx).abs())
                            } else {
                                1.0
                            };
                            if mask > 0.001 {
                                let wr = smoothstep(spx - 4.5, spx + 4.5, sx);
                                let wl = 1.0 - wr;
                                let w_tot = wy * mask;
                                sx -= (wl * f32_of(l_dx) + wr * f32_of(r_dx)) * w_tot;
                                sy -= (wl * f32_of(l_dy) + wr * f32_of(r_dy)) * w_tot;
                            }
                        }
                    }
                    DeformCmd::Limb {
                        cx,
                        cy,
                        rx,
                        ry,
                        deg,
                        dx,
                        dy,
                    } => {
                        let (lcx, lcy) = (f32_of(cx), f32_of(cy));
                        let (lrx, lry) = (f32_of(rx).max(1.0), f32_of(ry).max(1.0));
                        let nx = (sx - lcx) / lrx;
                        let ny = (sy - lcy) / lry;
                        let r2 = nx * nx + ny * ny;
                        if r2 < 2.6 {
                            let wt = (-r2 * 1.35).exp();
                            let ang = -f32_of(deg).to_radians() * wt;
                            let (s, c) = ang.sin_cos();
                            let ox = sx - lcx - f32_of(dx) * wt;
                            let oy = sy - lcy - f32_of(dy) * wt;
                            sx = lcx + c * ox - s * oy;
                            sy = lcy + s * ox + c * oy;
                        }
                    }
                }
            }
            out[(py * w + px) as usize] = sample_bicubic(&src, w, h, sx, sy);
        }
    }

    let dst = bm.ensure_rgba(pal);
    dst.copy_from_slice(&out);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breathe_lifts_upper_body_and_anchors_feet() {
        let mut bm = Bitmap::new(32, 64);
        let pal = Palette::default();
        let buf = bm.ensure_rgba(&pal);
        // 상체 점 (16, 20) + 발밑 점 (16, 56)
        buf[20 * 32 + 16] = [255, 80, 120, 255];
        buf[56 * 32 + 16] = [80, 180, 255, 255];

        let blk = DeformBlock {
            cmds: vec![
                DeformCmd::Pivot { px: 1600, py: 5800 },
                DeformCmd::Breathe {
                    y_top: 1600,
                    y_bot: 5000,
                    dy: -300,
                    sx: 0,
                },
            ],
        };
        render_deform(&mut bm, &pal, &blk);
        // 상체 점은 y=20 → y=17 근처로 올라가야 함
        let lifted = bm.pixel_rgba(16, 17, &pal).unwrap_or([0; 4]);
        assert!(lifted[0] > 180 && lifted[3] > 180, "상체 리프트: {lifted:?}");
        // 발밑 점은 y=56 제자리에 고정되어야 함
        let foot = bm.pixel_rgba(16, 56, &pal).unwrap_or([0; 4]);
        assert!(foot[2] > 180 && foot[3] > 180, "발밑 고정: {foot:?}");
    }

    #[test]
    fn stride_lifts_left_foot_while_right_stays_planted() {
        let mut bm = Bitmap::new(32, 64);
        let pal = Palette::default();
        let buf = bm.ensure_rgba(&pal);
        // 왼발 (10, 56) 빨강, 오른발 (22, 56) 파랑
        buf[56 * 32 + 10] = [255, 60, 60, 255];
        buf[56 * 32 + 22] = [60, 80, 255, 255];
        let blk = DeformBlock {
            cmds: vec![DeformCmd::Stride {
                hip_y: 3200,
                foot_y: 5600,
                l_dx: 0,
                l_dy: -600,
                r_dx: 0,
                r_dy: 0,
                split_x: 1600,
                max_x: 1200,
            }],
        };
        render_deform(&mut bm, &pal, &blk);
        let left_up = bm.pixel_rgba(10, 50, &pal).unwrap_or([0; 4]);
        let right_stay = bm.pixel_rgba(22, 56, &pal).unwrap_or([0; 4]);
        assert!(left_up[0] > 180, "왼발 들림: {left_up:?}");
        assert!(right_stay[2] > 180, "오른발 고정: {right_stay:?}");
    }
}
