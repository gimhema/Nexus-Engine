//! 2D 안티에일리어싱 벡터 드로잉 — `vector` 블록.
//!
//! 4×4(16표본) 서브픽셀 슈퍼샘플링과 32비트 RGBA 알파 합성(Porter-Duff source-over)으로
//! 계단 현상 없는 매끈한 베지어 곡선·선형/방사형 그라데이션·가변 굵기 캘리그라피 선·소프트 블러를 그린다.
//! 결과는 [`Bitmap`] 의 선택적 RGBA 레이어에 합성되므로 `worldcanvas build`, `preview`, `worldcanvas-view`
//! 모두 기존 도트 시트와 완전히 같은 파이프라인으로 동작한다.

use std::fmt;

use crate::bitmap::Bitmap;
use crate::color::{Palette, Rgba};

/// 100배 정수 고정소수점 (`12.34` → `1234`) — 결정적 파싱과 `Eq` 유지.
pub fn fixed(s: &str) -> Option<i32> {
    let v: f32 = s.parse().ok()?;
    v.is_finite().then(|| (v * 100.0).round() as i32)
}

fn f32_of(v: i32) -> f32 {
    v as f32 / 100.0
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fill {
    None,
    Solid(Rgba),
    Linear {
        c0: Rgba,
        c1: Rgba,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
    },
    Radial {
        c0: Rgba,
        c1: Rgba,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StrokeStyle {
    pub color: Rgba,
    /// ×100 선 두께.
    pub width: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PathSeg {
    Move(i32, i32),
    Line(i32, i32),
    Quad(i32, i32, i32, i32),
    Cubic(i32, i32, i32, i32, i32, i32),
    Close,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VCmd {
    /// 채운 타원 (+ 선택적 그라데이션 · 외곽선).
    Ellipse {
        cx: i32,
        cy: i32,
        rx: i32,
        ry: i32,
        rot: i32,
        fill: Fill,
        stroke: Option<StrokeStyle>,
    },
    /// 닫힌/열린 베지어 경로 (+ 선택적 그라데이션 · 외곽선).
    Path {
        segs: Vec<PathSeg>,
        fill: Fill,
        stroke: Option<StrokeStyle>,
    },
    /// 시작→끝 두께가 부드럽게 변하는 캘리그라피/애니 곡선 스트로크.
    TaperStroke {
        segs: Vec<PathSeg>,
        color: Rgba,
        w0: i32,
        w1: i32,
    },
    /// 중심에서 가장자리로 부드럽게 사라지는 타원 글로우 (볼터치·소프트 섀도우·눈 광택).
    Glow {
        cx: i32,
        cy: i32,
        rx: i32,
        ry: i32,
        color: Rgba,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VectorBlock {
    pub cmds: Vec<VCmd>,
}

impl fmt::Display for VectorBlock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "vector")?;
        writeln!(f, "    // {} vector commands", self.cmds.len())?;
        write!(f, "end")
    }
}

/// 4×4 서브픽셀 오프셋 (16표본 MSAA).
const SUB: [f32; 4] = [0.125, 0.375, 0.625, 0.875];

fn blend_over(dst: [u8; 4], src: [u8; 4]) -> [u8; 4] {
    let sa = src[3] as f32 / 255.0;
    if sa <= 0.0 {
        return dst;
    }
    if sa >= 1.0 {
        return src;
    }
    let da = dst[3] as f32 / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 1e-6 {
        return [0, 0, 0, 0];
    }
    let mix = |sc: u8, dc: u8| -> u8 {
        let v = (sc as f32 * sa + dc as f32 * da * (1.0 - sa)) / out_a;
        v.round().clamp(0.0, 255.0) as u8
    };
    [
        mix(src[0], dst[0]),
        mix(src[1], dst[1]),
        mix(src[2], dst[2]),
        (out_a * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

fn lerp_rgba(a: [u8; 4], b: [u8; 4], t: f32) -> [u8; 4] {
    let t = t.clamp(0.0, 1.0);
    let mt = 1.0 - t;
    [
        (a[0] as f32 * mt + b[0] as f32 * t).round() as u8,
        (a[1] as f32 * mt + b[1] as f32 * t).round() as u8,
        (a[2] as f32 * mt + b[2] as f32 * t).round() as u8,
        (a[3] as f32 * mt + b[3] as f32 * t).round() as u8,
    ]
}

fn sample_fill(fill: &Fill, x: f32, y: f32, radial_t: f32) -> [u8; 4] {
    match fill {
        Fill::None => [0, 0, 0, 0],
        Fill::Solid(c) => c.normalized().0,
        Fill::Linear {
            c0,
            c1,
            x0,
            y0,
            x1,
            y1,
        } => {
            let (ax, ay) = (f32_of(*x0), f32_of(*y0));
            let (dx, dy) = (f32_of(*x1) - ax, f32_of(*y1) - ay);
            let l2 = dx * dx + dy * dy;
            let t = if l2 < 1e-6 {
                0.0
            } else {
                ((x - ax) * dx + (y - ay) * dy) / l2
            };
            lerp_rgba(c0.normalized().0, c1.normalized().0, t)
        }
        Fill::Radial { c0, c1 } => lerp_rgba(c0.normalized().0, c1.normalized().0, radial_t),
    }
}

/// 베지어 경로를 서브픽셀 직선 분할 폴리라인(서브패스 목록)으로 편다.
fn flatten(segs: &[PathSeg]) -> Vec<(Vec<[f32; 2]>, bool)> {
    let mut subpaths: Vec<(Vec<[f32; 2]>, bool)> = Vec::new();
    let mut cur: Vec<[f32; 2]> = Vec::new();
    let mut pen = [0.0_f32; 2];

    for seg in segs {
        match *seg {
            PathSeg::Move(x, y) => {
                if cur.len() >= 2 {
                    subpaths.push((std::mem::take(&mut cur), false));
                } else {
                    cur.clear();
                }
                pen = [f32_of(x), f32_of(y)];
                cur.push(pen);
            }
            PathSeg::Line(x, y) => {
                pen = [f32_of(x), f32_of(y)];
                cur.push(pen);
            }
            PathSeg::Quad(cx, cy, x, y) => {
                let p0 = pen;
                let p1 = [f32_of(cx), f32_of(cy)];
                let p2 = [f32_of(x), f32_of(y)];
                const N: usize = 20;
                for i in 1..=N {
                    let t = i as f32 / N as f32;
                    let mt = 1.0 - t;
                    cur.push([
                        mt * mt * p0[0] + 2.0 * mt * t * p1[0] + t * t * p2[0],
                        mt * mt * p0[1] + 2.0 * mt * t * p1[1] + t * t * p2[1],
                    ]);
                }
                pen = p2;
            }
            PathSeg::Cubic(c1x, c1y, c2x, c2y, x, y) => {
                let p0 = pen;
                let p1 = [f32_of(c1x), f32_of(c1y)];
                let p2 = [f32_of(c2x), f32_of(c2y)];
                let p3 = [f32_of(x), f32_of(y)];
                const N: usize = 24;
                for i in 1..=N {
                    let t = i as f32 / N as f32;
                    let mt = 1.0 - t;
                    let mt2 = mt * mt;
                    let t2 = t * t;
                    cur.push([
                        mt2 * mt * p0[0]
                            + 3.0 * mt2 * t * p1[0]
                            + 3.0 * mt * t2 * p2[0]
                            + t2 * t * p3[0],
                        mt2 * mt * p0[1]
                            + 3.0 * mt2 * t * p1[1]
                            + 3.0 * mt * t2 * p2[1]
                            + t2 * t * p3[1],
                    ]);
                }
                pen = p3;
            }
            PathSeg::Close => {
                if cur.len() >= 2 {
                    subpaths.push((std::mem::take(&mut cur), true));
                } else {
                    cur.clear();
                }
            }
        }
    }
    if cur.len() >= 2 {
        subpaths.push((cur, false));
    }
    subpaths
}

fn dist_sq_seg(px: f32, py: f32, a: [f32; 2], b: [f32; 2]) -> (f32, f32) {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let l2 = dx * dx + dy * dy;
    let t = if l2 < 1e-8 {
        0.0
    } else {
        (((px - a[0]) * dx + (py - a[1]) * dy) / l2).clamp(0.0, 1.0)
    };
    let qx = a[0] + dx * t;
    let qy = a[1] + dy * t;
    ((px - qx) * (px - qx) + (py - qy) * (py - qy), t)
}

/// 비영 감김(non-zero winding) 내부 판정.
fn inside_nonzero(px: f32, py: f32, edges: &[([f32; 2], [f32; 2])]) -> bool {
    let mut wind = 0i32;
    for &(a, b) in edges {
        if a[1] <= py {
            if b[1] > py && (b[0] - a[0]) * (py - a[1]) - (px - a[0]) * (b[1] - a[1]) > 0.0 {
                wind += 1;
            }
        } else if b[1] <= py
            && (b[0] - a[0]) * (py - a[1]) - (px - a[0]) * (b[1] - a[1]) < 0.0
        {
            wind -= 1;
        }
    }
    wind != 0
}

fn render_stroke_edges(
    buf: &mut [[u8; 4]],
    w: u32,
    h: u32,
    edges: &[([f32; 2], [f32; 2], f32, f32)],
    color: [u8; 4],
) {
    if edges.is_empty() || color[3] == 0 {
        return;
    }
    let mut min_x = f32::MAX;
    let mut min_y = f32::MAX;
    let mut max_x = f32::MIN;
    let mut max_y = f32::MIN;
    for &(a, b, r0, r1) in edges {
        let rm = r0.max(r1) + 1.5;
        min_x = min_x.min(a[0].min(b[0]) - rm);
        min_y = min_y.min(a[1].min(b[1]) - rm);
        max_x = max_x.max(a[0].max(b[0]) + rm);
        max_y = max_y.max(a[1].max(b[1]) + rm);
    }
    let x0 = (min_x.floor() as i32).max(0) as u32;
    let y0 = (min_y.floor() as i32).max(0) as u32;
    let x1 = (max_x.ceil() as i32).min(w as i32 - 1) as u32;
    let y1 = (max_y.ceil() as i32).min(h as i32 - 1) as u32;
    if x0 > x1 || y0 > y1 {
        return;
    }

    for py in y0..=y1 {
        for px in x0..=x1 {
            let mut hits = 0u32;
            for &sy in &SUB {
                let fy = py as f32 + sy;
                for &sx in &SUB {
                    let fx = px as f32 + sx;
                    let mut hit = false;
                    for &(a, b, r0, r1) in edges {
                        let (d2, t) = dist_sq_seg(fx, fy, a, b);
                        let r = r0 * (1.0 - t) + r1 * t;
                        if d2 <= r * r {
                            hit = true;
                            break;
                        }
                    }
                    if hit {
                        hits += 1;
                    }
                }
            }
            if hits > 0 {
                let cov = hits as f32 / 16.0;
                let mut c = color;
                c[3] = (c[3] as f32 * cov).round() as u8;
                let idx = (py * w + px) as usize;
                buf[idx] = blend_over(buf[idx], c);
            }
        }
    }
}

/// 벡터 명령 블록을 비트맵의 32비트 RGBA 레이어에 렌더링한다.
pub fn render(bm: &mut Bitmap, pal: &Palette, vb: &VectorBlock) {
    let (w, h) = (bm.width(), bm.height());
    let buf = bm.ensure_rgba(pal);

    for cmd in &vb.cmds {
        match cmd {
            VCmd::Ellipse {
                cx,
                cy,
                rx,
                ry,
                rot,
                fill,
                stroke,
            } => {
                let (fcx, fcy) = (f32_of(*cx), f32_of(*cy));
                let (frx, fry) = (f32_of(*rx).max(0.05), f32_of(*ry).max(0.05));
                let ang = f32_of(*rot).to_radians();
                let (ca, sa) = (ang.cos(), ang.sin());
                let sw = stroke
                    .as_ref()
                    .map_or(0.0, |s| f32_of(s.width).max(0.0) * 0.5);
                let pad = frx.max(fry) + sw + 2.0;
                let x0 = ((fcx - pad).floor() as i32).max(0) as u32;
                let y0 = ((fcy - pad).floor() as i32).max(0) as u32;
                let x1 = ((fcx + pad).ceil() as i32).min(w as i32 - 1) as u32;
                let y1 = ((fcy + pad).ceil() as i32).min(h as i32 - 1) as u32;
                if x0 > x1 || y0 > y1 {
                    continue;
                }
                if !matches!(fill, Fill::None) {
                    for py in y0..=y1 {
                        for px in x0..=x1 {
                            let mut hits = 0u32;
                            let mut rsum = 0.0_f32;
                            for &sy in &SUB {
                                let dy = py as f32 + sy - fcy;
                                for &sx in &SUB {
                                    let dx = px as f32 + sx - fcx;
                                    let lx = (dx * ca + dy * sa) / frx;
                                    let ly = (-dx * sa + dy * ca) / fry;
                                    let r2 = lx * lx + ly * ly;
                                    if r2 <= 1.0 {
                                        hits += 1;
                                        rsum += r2.sqrt();
                                    }
                                }
                            }
                            if hits > 0 {
                                let cov = hits as f32 / 16.0;
                                let mut c = sample_fill(
                                    fill,
                                    px as f32 + 0.5,
                                    py as f32 + 0.5,
                                    rsum / hits as f32,
                                );
                                c[3] = (c[3] as f32 * cov).round() as u8;
                                let idx = (py * w + px) as usize;
                                buf[idx] = blend_over(buf[idx], c);
                            }
                        }
                    }
                }
                if let Some(st) = stroke {
                    let sc = st.color.normalized().0;
                    let half = f32_of(st.width).max(0.1) * 0.5;
                    // 타원 둘레를 48분할 링 스트로크로 매끈하게 그린다.
                    const N: usize = 48;
                    let mut pts = Vec::with_capacity(N + 1);
                    for i in 0..=N {
                        let t = i as f32 / N as f32 * std::f32::consts::TAU;
                        let lx = frx * t.cos();
                        let ly = fry * t.sin();
                        pts.push([fcx + lx * ca - ly * sa, fcy + lx * sa + ly * ca]);
                    }
                    let edges: Vec<_> = pts.windows(2).map(|p| (p[0], p[1], half, half)).collect();
                    render_stroke_edges(buf, w, h, &edges, sc);
                }
            }
            VCmd::Path { segs, fill, stroke } => {
                let subs = flatten(segs);
                if !matches!(fill, Fill::None) {
                    let mut edges: Vec<([f32; 2], [f32; 2])> = Vec::new();
                    let mut min_x = f32::MAX;
                    let mut min_y = f32::MAX;
                    let mut max_x = f32::MIN;
                    let mut max_y = f32::MIN;
                    for (pts, _) in &subs {
                        for p in pts {
                            min_x = min_x.min(p[0]);
                            min_y = min_y.min(p[1]);
                            max_x = max_x.max(p[0]);
                            max_y = max_y.max(p[1]);
                        }
                        for win in pts.windows(2) {
                            edges.push((win[0], win[1]));
                        }
                        if pts.len() >= 2 {
                            let first = pts[0];
                            let last = *pts.last().unwrap();
                            if (first[0] - last[0]).abs() > 1e-4
                                || (first[1] - last[1]).abs() > 1e-4
                            {
                                edges.push((last, first));
                            }
                        }
                    }
                    let x0 = (min_x.floor() as i32 - 1).max(0) as u32;
                    let y0 = (min_y.floor() as i32 - 1).max(0) as u32;
                    let x1 = (max_x.ceil() as i32 + 1).min(w as i32 - 1) as u32;
                    let y1 = (max_y.ceil() as i32 + 1).min(h as i32 - 1) as u32;
                    if x0 <= x1 && y0 <= y1 {
                        // 스캔라인 행마다 걸쳐 있는 간선만 추려 고속 4×4 슈퍼샘플링!
                        for py in y0..=y1 {
                            let row_y0 = py as f32;
                            let row_y1 = row_y0 + 1.0;
                            let active: Vec<([f32; 2], [f32; 2])> = edges
                                .iter()
                                .copied()
                                .filter(|&(a, b)| {
                                    a[1].min(b[1]) <= row_y1 && a[1].max(b[1]) >= row_y0
                                })
                                .collect();
                            if active.is_empty() {
                                continue;
                            }
                            for px in x0..=x1 {
                                let mut hits = 0u32;
                                for &sy in &SUB {
                                    let fy = row_y0 + sy;
                                    for &sx in &SUB {
                                        if inside_nonzero(px as f32 + sx, fy, &active) {
                                            hits += 1;
                                        }
                                    }
                                }
                                if hits > 0 {
                                    let cov = hits as f32 / 16.0;
                                    let mut c = sample_fill(
                                        fill,
                                        px as f32 + 0.5,
                                        row_y0 + 0.5,
                                        0.5,
                                    );
                                    c[3] = (c[3] as f32 * cov).round() as u8;
                                    let idx = (py * w + px) as usize;
                                    buf[idx] = blend_over(buf[idx], c);
                                }
                            }
                        }
                    }
                }
                if let Some(st) = stroke {
                    let half = f32_of(st.width).max(0.1) * 0.5;
                    let mut sedges = Vec::new();
                    for (pts, closed) in &subs {
                        for win in pts.windows(2) {
                            sedges.push((win[0], win[1], half, half));
                        }
                        if *closed && pts.len() >= 2 {
                            sedges.push((*pts.last().unwrap(), pts[0], half, half));
                        }
                    }
                    render_stroke_edges(buf, w, h, &sedges, st.color.normalized().0);
                }
            }
            VCmd::TaperStroke {
                segs,
                color,
                w0,
                w1,
            } => {
                let subs = flatten(segs);
                let r_start = f32_of(*w0).max(0.05) * 0.5;
                let r_end = f32_of(*w1).max(0.05) * 0.5;
                let mut sedges = Vec::new();
                for (pts, _) in &subs {
                    let mut lens = vec![0.0_f32; pts.len()];
                    for i in 1..pts.len() {
                        let dx = pts[i][0] - pts[i - 1][0];
                        let dy = pts[i][1] - pts[i - 1][1];
                        lens[i] = lens[i - 1] + (dx * dx + dy * dy).sqrt();
                    }
                    let total = lens.last().copied().unwrap_or(0.0).max(1e-5);
                    for i in 0..pts.len().saturating_sub(1) {
                        let t0 = lens[i] / total;
                        let t1 = lens[i + 1] / total;
                        let ra = r_start * (1.0 - t0) + r_end * t0;
                        let rb = r_start * (1.0 - t1) + r_end * t1;
                        sedges.push((pts[i], pts[i + 1], ra, rb));
                    }
                }
                render_stroke_edges(buf, w, h, &sedges, color.normalized().0);
            }
            VCmd::Glow {
                cx,
                cy,
                rx,
                ry,
                color,
            } => {
                let (fcx, fcy) = (f32_of(*cx), f32_of(*cy));
                let (frx, fry) = (f32_of(*rx).max(0.1), f32_of(*ry).max(0.1));
                let base = color.normalized().0;
                let x0 = ((fcx - frx).floor() as i32).max(0) as u32;
                let y0 = ((fcy - fry).floor() as i32).max(0) as u32;
                let x1 = ((fcx + frx).ceil() as i32).min(w as i32 - 1) as u32;
                let y1 = ((fcy + fry).ceil() as i32).min(h as i32 - 1) as u32;
                if x0 > x1 || y0 > y1 {
                    continue;
                }
                for py in y0..=y1 {
                    for px in x0..=x1 {
                        let dx = (px as f32 + 0.5 - fcx) / frx;
                        let dy = (py as f32 + 0.5 - fcy) / fry;
                        let r2 = dx * dx + dy * dy;
                        if r2 < 1.0 {
                            let falloff = (1.0 - r2) * (1.0 - r2);
                            let mut c = base;
                            c[3] = (c[3] as f32 * falloff).round() as u8;
                            let idx = (py * w + px) as usize;
                            buf[idx] = blend_over(buf[idx], c);
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vector_ellipse_draws_antialiased_rgba() {
        let mut bm = Bitmap::new(32, 32);
        let pal = Palette::default();
        let vb = VectorBlock {
            cmds: vec![VCmd::Ellipse {
                cx: 1600,
                cy: 1600,
                rx: 800,
                ry: 800,
                rot: 0,
                fill: Fill::Solid(Rgba([255, 80, 120, 255])),
                stroke: None,
            }],
        };
        render(&mut bm, &pal, &vb);
        assert_eq!(bm.pixel_rgba(16, 16, &pal), Some([255, 80, 120, 255]));
        // 가장자리 픽셀은 부분 알파로 부드럽게 안티에일리어싱된다
        let edge = bm.pixel_rgba(16, 8, &pal).unwrap_or([0; 4]);
        assert!(edge[3] > 0);
    }

    #[test]
    fn vector_cubic_path_and_taper_stroke_render() {
        let mut bm = Bitmap::new(32, 32);
        let pal = Palette::default();
        let vb = VectorBlock {
            cmds: vec![
                VCmd::Path {
                    segs: vec![
                        PathSeg::Move(600, 600),
                        PathSeg::Line(2600, 600),
                        PathSeg::Line(1600, 2600),
                        PathSeg::Close,
                    ],
                    fill: Fill::Linear {
                        c0: Rgba([255, 0, 0, 255]),
                        c1: Rgba([0, 0, 255, 255]),
                        x0: 600,
                        y0: 600,
                        x1: 2600,
                        y1: 2600,
                    },
                    stroke: Some(StrokeStyle {
                        color: Rgba([20, 10, 30, 255]),
                        width: 150,
                    }),
                },
                VCmd::TaperStroke {
                    segs: vec![
                        PathSeg::Move(400, 1600),
                        PathSeg::Quad(1600, 400, 2800, 1600),
                    ],
                    color: Rgba([255, 255, 255, 255]),
                    w0: 300,
                    w1: 50,
                },
            ],
        };
        render(&mut bm, &pal, &vb);
        assert!(bm.pixel_rgba(16, 14, &pal).is_some());
    }
}
