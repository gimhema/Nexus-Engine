//! 레퍼런스 겹쳐 보기 — 캐릭터 시트의 한 방향 칸에서 실루엣을 뽑아, 같은 방향에서 본 모델 실루엣과 비교한다.
//!
//! 시트(가로가 긴 그림)는 4×2 칸 = 윗줄 S·SE·E·NE, 아랫줄 N·NW·W·SW (아이소 30° 정사영).
//! 그 밖의 그림은 한 칸짜리로 보고, 지금 카메라 방향과 비교한다.
//!
//! 실루엣: 칸 테두리에서 시작해 "밝고 채도 낮은" 픽셀(흰 배경·회색 안내선·바닥 원)을 따라 채운 곳이 배경,
//! 나머지 중 가장 큰 덩어리가 캐릭터다 (방향 글자 같은 작은 덩어리는 버린다).
//! 맞춤: 두 실루엣의 키(경계 높이)와 발끝(아래)을 맞추고, 가로는 무게중심을 맞춘다 — 크기는 비교하지 않고 **비율과 모양**만 본다.

use std::path::Path;

use glam::{Vec2, Vec3};

use crate::model3d::{Model, Pose};

/// 시트 칸 순서 — (이름, yaw°, pitch°). 뷰어 턴테이블과 같은 각도.
pub const SHEET_DIRS: [(&str, f32, f32); 8] = [
    ("S", 0.0, 30.0),
    ("SE", -45.0, 30.0),
    ("E", -90.0, 30.0),
    ("NE", -135.0, 30.0),
    ("N", 180.0, 30.0),
    ("NW", 135.0, 30.0),
    ("W", 90.0, 30.0),
    ("SW", 45.0, 30.0),
];

/// 높이 구간 수 (위 → 아래).
pub const BANDS: usize = 10;

#[derive(Debug)]
pub struct RefImage {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
    /// 시트에서 찾은 캐릭터 8개의 영역 (S·SE·E·NE·N·NW·W·SW 순서). 못 찾으면 비어 있다 → 4×2 등분.
    figures: Vec<(u32, u32, u32, u32)>,
}

impl RefImage {
    pub fn load(path: &Path) -> Result<Self, String> {
        let img = image::open(path)
            .map_err(|e| format!("{}: {e}", path.display()))?
            .to_rgba8();
        let mut r = Self {
            w: img.width(),
            h: img.height(),
            rgba: img.into_raw(),
            figures: Vec::new(),
        };
        if r.is_sheet() {
            r.figures = find_figures(&r);
        }
        Ok(r)
    }

    /// 8방향 시트인가 (가로가 세로의 1.4배 넘게 길다).
    pub fn is_sheet(&self) -> bool {
        self.w as f32 > self.h as f32 * 1.4
    }

    /// 칸 영역 (x0, y0, x1, y1) — 시트면 `dir` 번째 캐릭터 둘레, 아니면 전체.
    pub fn cell(&self, dir: usize) -> (u32, u32, u32, u32) {
        if !self.is_sheet() {
            return (0, 0, self.w, self.h);
        }
        if let Some(&f) = self.figures.get(dir) {
            return f;
        }
        let (cw, ch) = (self.w / 4, self.h / 2);
        let (cx, cy) = ((dir % 4) as u32, (dir / 4 % 2) as u32);
        (cx * cw, cy * ch, (cx + 1) * cw, (cy + 1) * ch)
    }

    /// 칸을 잘라 낸 RGBA.
    pub fn crop(&self, (x0, y0, x1, y1): (u32, u32, u32, u32)) -> Crop {
        let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let mut rgba = Vec::with_capacity(w * h * 4);
        for y in y0..y1 {
            let s = (y as usize * self.w as usize + x0 as usize) * 4;
            rgba.extend_from_slice(&self.rgba[s..s + w * 4]);
        }
        Crop { w, h, rgba }
    }
}

/// 잘라 낸 칸.
#[derive(Debug, Clone)]
pub struct Crop {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
}

/// 흑백 마스크.
#[derive(Debug, Clone)]
pub struct Mask {
    pub w: usize,
    pub h: usize,
    pub px: Vec<bool>,
}

impl Mask {
    fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            px: vec![false; w * h],
        }
    }

    /// 경계 (x0, y0, x1, y1) — 끝 포함.
    pub fn bbox(&self) -> Option<(usize, usize, usize, usize)> {
        let mut b: Option<(usize, usize, usize, usize)> = None;
        for y in 0..self.h {
            for x in 0..self.w {
                if self.px[y * self.w + x] {
                    b = Some(match b {
                        None => (x, y, x, y),
                        Some((a, c, d, e)) => (a.min(x), c.min(y), d.max(x), e.max(y)),
                    });
                }
            }
        }
        b
    }

    fn centroid_x(&self) -> Option<f32> {
        let (mut sum, mut n) = (0.0f64, 0usize);
        for y in 0..self.h {
            for x in 0..self.w {
                if self.px[y * self.w + x] {
                    sum += x as f64;
                    n += 1;
                }
            }
        }
        (n > 0).then(|| (sum / n as f64) as f32)
    }
}

/// 배경이 지나갈 수 있는 픽셀 — 흰 바탕·회색 안내선·바닥 원처럼 밝고 **무채색**인 것, 또는 투명.
/// 은발·흰 옷의 그늘은 살짝 색이 있어(채도 > 14) 벽이 된다.
fn passable(p: &[u8]) -> bool {
    if p[3] < 40 {
        return true;
    }
    let (r, g, b) = (i32::from(p[0]), i32::from(p[1]), i32::from(p[2]));
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let lum = (r * 299 + g * 587 + b * 114) / 1000;
    lum >= 150 && max - min <= 14
}

/// 전경 — 테두리에서 배경을 채우고 남은 곳. 벽(선화)을 1픽셀 두껍게 해 틈으로 새지 않게 하고, 끝에 1픽셀 깎아 되돌린다.
fn foreground(rgba: &[u8], w: usize, h: usize) -> Vec<bool> {
    let px = |i: usize| &rgba[i * 4..i * 4 + 4];
    let open: Vec<bool> = (0..w * h).map(|i| passable(px(i))).collect();
    // 안내선·바닥 원 — 밝은 회색(살짝 푸른 것 포함)의 가는 선(3픽셀 이하)이라 양쪽이 배경이다.
    // 선화는 더 어두워서(명도 < 140) 여기 걸리지 않는다.
    let light_stroke = |i: usize| {
        let p = px(i);
        let (r, g, b) = (i32::from(p[0]), i32::from(p[1]), i32::from(p[2]));
        let lum = (r * 299 + g * 587 + b * 114) / 1000;
        lum >= 140 && r.max(g).max(b) - r.min(g).min(b) <= 45
    };
    let thin = |i: usize| {
        let (x, y) = ((i % w) as isize, (i / w) as isize);
        let free = |dx: isize, dy: isize| {
            (1..=4).any(|k| {
                let (nx, ny) = (x + dx * k, y + dy * k);
                nx >= 0
                    && ny >= 0
                    && (nx as usize) < w
                    && (ny as usize) < h
                    && open[ny as usize * w + nx as usize]
            })
        };
        [(1, 0), (0, 1), (1, 1), (1, -1)]
            .iter()
            .any(|&(dx, dy)| free(dx, dy) && free(-dx, -dy))
    };
    let wall: Vec<bool> = (0..w * h)
        .map(|i| !(open[i] || (light_stroke(i) && thin(i))))
        .collect();
    let near = |m: &[bool], i: usize, want: bool| {
        let (x, y) = ((i % w) as isize, (i / w) as isize);
        for dy in -1..=1isize {
            for dx in -1..=1isize {
                let (nx, ny) = (x + dx, y + dy);
                if nx >= 0
                    && ny >= 0
                    && (nx as usize) < w
                    && (ny as usize) < h
                    && m[ny as usize * w + nx as usize] == want
                {
                    return true;
                }
            }
        }
        false
    };
    let thick: Vec<bool> = (0..w * h)
        .map(|i| wall[i] || near(&wall, i, true))
        .collect();
    let mut bg = vec![false; w * h];
    let mut stack: Vec<usize> = Vec::new();
    for x in 0..w {
        stack.push(x);
        stack.push((h - 1) * w + x);
    }
    for y in 0..h {
        stack.push(y * w);
        stack.push(y * w + w - 1);
    }
    while let Some(i) = stack.pop() {
        if bg[i] || thick[i] {
            continue;
        }
        bg[i] = true;
        let (x, y) = (i % w, i / w);
        if x > 0 {
            stack.push(i - 1);
        }
        if x + 1 < w {
            stack.push(i + 1);
        }
        if y > 0 {
            stack.push(i - w);
        }
        if y + 1 < h {
            stack.push(i + w);
        }
    }
    let fg: Vec<bool> = bg.iter().map(|b| !b).collect();
    // 1픽셀 깎기 — 두껍게 한 만큼 되돌린다.
    (0..w * h).map(|i| fg[i] && !near(&fg, i, false)).collect()
}

/// 경계 (x0, y0, x1, y1).
type BBox = (usize, usize, usize, usize);

/// 연결 덩어리 — (번호 표, 덩어리마다 (픽셀 수, 경계 x0,y0,x1,y1)). 번호 0 = 배경.
fn components(fg: &[bool], w: usize, h: usize) -> (Vec<u32>, Vec<(usize, BBox)>) {
    let mut label = vec![0u32; w * h];
    let mut out = Vec::new();
    let mut stack = Vec::new();
    for start in 0..w * h {
        if !fg[start] || label[start] != 0 {
            continue;
        }
        let id = out.len() as u32 + 1;
        let (mut size, mut bb) = (0usize, (usize::MAX, usize::MAX, 0usize, 0usize));
        label[start] = id;
        stack.push(start);
        while let Some(i) = stack.pop() {
            size += 1;
            let (x, y) = (i % w, i / w);
            bb = (bb.0.min(x), bb.1.min(y), bb.2.max(x), bb.3.max(y));
            let mut visit = |j: usize| {
                if fg[j] && label[j] == 0 {
                    label[j] = id;
                    stack.push(j);
                }
            };
            if x > 0 {
                visit(i - 1);
            }
            if x + 1 < w {
                visit(i + 1);
            }
            if y > 0 {
                visit(i - w);
            }
            if y + 1 < h {
                visit(i + w);
            }
        }
        out.push((size, bb));
    }
    (label, out)
}

/// 시트에서 캐릭터 8개를 찾는다 — 큰 덩어리를 가까운 것끼리 묶고, 가장 큰 8묶음을 2줄 × 4칸 순서로.
fn find_figures(img: &RefImage) -> Vec<(u32, u32, u32, u32)> {
    let (w, h) = (img.w as usize, img.h as usize);
    let fg = foreground(&img.rgba, w, h);
    let (_, comps) = components(&fg, w, h);
    let min_size = w * h / 1000;
    let gap = w / 60;
    // (픽셀 수, 경계) 묶음 — 경계가 gap 안으로 가까우면 합친다.
    let mut groups: Vec<(usize, (usize, usize, usize, usize))> =
        comps.into_iter().filter(|(s, _)| *s >= min_size).collect();
    let close = |a: (usize, usize, usize, usize), b: (usize, usize, usize, usize)| {
        a.0 <= b.2 + gap && b.0 <= a.2 + gap && a.1 <= b.3 + gap && b.1 <= a.3 + gap
    };
    loop {
        let mut merged = false;
        'outer: for i in 0..groups.len() {
            for j in i + 1..groups.len() {
                if close(groups[i].1, groups[j].1) {
                    let (s, b) = groups.remove(j);
                    let a = &mut groups[i];
                    a.0 += s;
                    a.1 = (
                        a.1.0.min(b.0),
                        a.1.1.min(b.1),
                        a.1.2.max(b.2),
                        a.1.3.max(b.3),
                    );
                    merged = true;
                    break 'outer;
                }
            }
        }
        if !merged {
            break;
        }
    }
    if groups.len() < 8 {
        return Vec::new();
    }
    groups.sort_by_key(|g| std::cmp::Reverse(g.0));
    groups.truncate(8);
    let cy = |g: &(usize, (usize, usize, usize, usize))| g.1.1 + g.1.3;
    let cx = |g: &(usize, (usize, usize, usize, usize))| g.1.0 + g.1.2;
    groups.sort_by_key(cy);
    let (top, bottom) = groups.split_at_mut(4);
    top.sort_by_key(cx);
    bottom.sort_by_key(cx);
    groups
        .iter()
        .map(|&(_, (x0, y0, x1, y1))| {
            let pad = (x1 - x0).max(y1 - y0) / 16;
            (
                x0.saturating_sub(pad) as u32,
                y0.saturating_sub(pad) as u32,
                (x1 + pad + 1).min(w) as u32,
                (y1 + pad + 1).min(h) as u32,
            )
        })
        .collect()
}

/// 칸에서 캐릭터 실루엣을 뽑는다 — 가장 큰 덩어리와, 그 15% 넘는 떨어진 조각(리본·무기)까지.
pub fn silhouette(crop: &Crop) -> Mask {
    let (w, h) = (crop.w, crop.h);
    let fg = foreground(&crop.rgba, w, h);
    let (label, comps) = components(&fg, w, h);
    let largest = comps.iter().map(|c| c.0).max().unwrap_or(0);
    let keep: Vec<bool> = comps
        .iter()
        .map(|c| largest > 0 && c.0 * 100 >= largest * 15)
        .collect();
    let mut m = Mask::new(w, h);
    for (p, &l) in m.px.iter_mut().zip(&label) {
        *p = l > 0 && keep[l as usize - 1];
    }
    m
}

/// 보는 방향 기준 화면 축 (오른쪽, 위) — 뷰어 궤도 카메라와 같은 식.
pub fn view_axes(yaw_deg: f32, pitch_deg: f32) -> (Vec3, Vec3, Vec3) {
    let (sy, cy) = yaw_deg.to_radians().sin_cos();
    let (sp, cp) = pitch_deg.to_radians().sin_cos();
    let to_eye = Vec3::new(cp * sy, sp, cp * cy);
    let fwd = -to_eye;
    let right = fwd.cross(Vec3::Y).normalize_or(Vec3::X);
    let up = right.cross(fwd);
    (right, up, fwd)
}

/// 모델 삼각형을 화면 평면(오른쪽 x, 위 y, 미터)에 투영한다. 반투명 재질은 뺀다.
pub fn project_model(
    model: &Model,
    pose: &Pose,
    morph: &[(usize, Vec<f32>)],
    yaw_deg: f32,
    pitch_deg: f32,
) -> Vec<[Vec2; 3]> {
    let (right, up, _) = view_axes(yaw_deg, pitch_deg);
    let mut out = Vec::new();
    for (mi, mesh) in model.meshes.iter().enumerate() {
        if model.is_blend(mi) {
            continue;
        }
        let world = model.world_vertices(mi, pose, morph);
        let p2: Vec<Vec2> = world
            .iter()
            .map(|p| Vec2::new(p.dot(right), p.dot(up)))
            .collect();
        for t in mesh.indices.chunks_exact(3) {
            let (Some(&a), Some(&b), Some(&c)) = (
                p2.get(t[0] as usize),
                p2.get(t[1] as usize),
                p2.get(t[2] as usize),
            ) else {
                continue;
            };
            // 숨김 부품(한 점으로 접힌 것)은 넓이가 0 이라 저절로 빠진다.
            out.push([a, b, c]);
        }
    }
    out
}

/// 레퍼런스 픽셀 ↔ 화면 평면(미터) 변환. `u = u0 + (x - x0) * s`, `v = v0 - (y - y0) * s`.
#[derive(Clone, Copy, Debug)]
pub struct Fit {
    pub s: f32,
    pub u0: f32,
    pub x0: f32,
    pub v0: f32,
    pub y0: f32,
}

impl Fit {
    pub fn to_px(self, p: Vec2) -> Vec2 {
        Vec2::new(
            self.u0 + (p.x - self.x0) * self.s,
            self.v0 - (p.y - self.y0) * self.s,
        )
    }

    pub fn to_view(self, u: f32, v: f32) -> Vec2 {
        Vec2::new(
            self.x0 + (u - self.u0) / self.s,
            self.y0 - (v - self.v0) / self.s,
        )
    }
}

/// 높이 구간 하나 (위에서부터).
#[derive(Clone, Copy, Debug, Default)]
pub struct Band {
    /// 레퍼런스·모델 평균 폭 (레퍼런스 픽셀).
    pub ref_w: f32,
    pub model_w: f32,
    pub iou: f32,
}

#[derive(Debug, Clone)]
pub struct Compare {
    /// 겹침 / 합집합 (0..1).
    pub iou: f32,
    pub bands: Vec<Band>,
    pub fit: Fit,
    pub w: usize,
    pub h: usize,
    /// 차이 그림 — 레퍼런스에만 있는 곳 빨강, 모델에만 있는 곳 파랑, 겹친 곳 투명.
    pub diff: Vec<u8>,
}

fn raster(tris: &[[Vec2; 3]], fit: &Fit, w: usize, h: usize) -> Mask {
    let mut m = Mask::new(w, h);
    for t in tris {
        let [a, b, c] = t.map(|p| fit.to_px(p));
        let area = (b - a).perp_dot(c - a);
        if area.abs() < 1e-6 {
            continue;
        }
        let lo = a.min(b).min(c);
        let hi = a.max(b).max(c);
        let x0 = lo.x.floor().max(0.0) as usize;
        let y0 = lo.y.floor().max(0.0) as usize;
        let x1 = (hi.x.ceil().max(0.0) as usize).min(w);
        let y1 = (hi.y.ceil().max(0.0) as usize).min(h);
        for y in y0..y1 {
            for x in x0..x1 {
                let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let w0 = (b - a).perp_dot(p - a) / area;
                let w1 = (c - b).perp_dot(p - b) / area;
                let w2 = (a - c).perp_dot(p - c) / area;
                if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                    m.px[y * w + x] = true;
                }
            }
        }
    }
    m
}

/// 레퍼런스 실루엣과 모델 투영을 맞추고 비교한다.
pub fn compare(reference: &Mask, tris: &[[Vec2; 3]]) -> Option<Compare> {
    let (rx0, ry0, rx1, ry1) = reference.bbox()?;
    let (lo, hi) = tris.iter().flatten().fold(
        (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
        |(lo, hi), &p| (lo.min(p), hi.max(p)),
    );
    if hi.y <= lo.y {
        return None;
    }
    let (w, h) = (reference.w, reference.h);
    let s = (ry1 - ry0 + 1) as f32 / (hi.y - lo.y);
    // 처음엔 경계 가운데끼리, 다음엔 무게중심끼리 가로를 맞춘다.
    let mut fit = Fit {
        s,
        u0: (rx0 + rx1 + 1) as f32 * 0.5,
        x0: (lo.x + hi.x) * 0.5,
        v0: (ry1 + 1) as f32,
        y0: lo.y,
    };
    let first = raster(tris, &fit, w, h);
    if let (Some(rc), Some(mc)) = (reference.centroid_x(), first.centroid_x()) {
        fit.u0 += rc - mc;
    }
    let model = raster(tris, &fit, w, h);

    let (mut inter, mut union) = (0usize, 0usize);
    let mut diff = vec![0u8; w * h * 4];
    let span = (ry1 - ry0 + 1) as f32;
    let mut acc = vec![(0usize, 0usize, 0usize, 0usize, 0usize); BANDS];
    for y in 0..h {
        let band = (y >= ry0 && y <= ry1)
            .then(|| (((y - ry0) as f32 / span * BANDS as f32) as usize).min(BANDS - 1));
        for x in 0..w {
            let i = y * w + x;
            let (r, m) = (reference.px[i], model.px[i]);
            if r && m {
                inter += 1;
            }
            if r || m {
                union += 1;
            }
            let px = match (r, m) {
                (true, false) => [255, 60, 60, 190],
                (false, true) => [60, 150, 255, 190],
                _ => [0, 0, 0, 0],
            };
            diff[i * 4..i * 4 + 4].copy_from_slice(&px);
            if let Some(b) = band {
                let e = &mut acc[b];
                e.0 += usize::from(r);
                e.1 += usize::from(m);
                e.2 += usize::from(r && m);
                e.3 += usize::from(r || m);
            }
        }
        if let Some(b) = band {
            acc[b].4 += 1;
        }
    }
    let bands = acc
        .iter()
        .map(|&(r, m, i, u, rows)| {
            let rows = rows.max(1) as f32;
            Band {
                ref_w: r as f32 / rows,
                model_w: m as f32 / rows,
                iou: if u == 0 { 1.0 } else { i as f32 / u as f32 },
            }
        })
        .collect();
    Some(Compare {
        iou: if union == 0 {
            0.0
        } else {
            inter as f32 / union as f32
        },
        bands,
        fit,
        w,
        h,
        diff,
    })
}

/// 한 방향 비교 결과 — 방향 이름, 비교, 레퍼런스 칸 그림.
#[derive(Debug)]
pub struct DirScore {
    pub name: &'static str,
    pub cmp: Compare,
    pub crop: Crop,
}

/// 모든 방향 비교 (시트면 8방향, 한 장이면 S). 자세는 `idle` 클립 0초 (없으면 기본 자세).
pub fn score_all(model: &Model, img: &RefImage) -> Vec<DirScore> {
    let clip = model.clips.iter().position(|c| c.name == "idle");
    let pose = model.pose(clip, 0.0);
    let morph = crate::view3d::base_morph(model, &pose);
    let dirs: Vec<usize> = if img.is_sheet() {
        (0..8).collect()
    } else {
        vec![0]
    };
    dirs.into_iter()
        .filter_map(|d| {
            let (name, yaw, pitch) = SHEET_DIRS[d];
            let crop = img.crop(img.cell(d));
            let mask = silhouette(&crop);
            let tris = project_model(model, &pose, &morph, yaw, pitch);
            compare(&mask, &tris).map(|cmp| DirScore { name, cmp, crop })
        })
        .collect()
}

/// 구간 이름 (위에서 `k` 번째, 10등분 기준 대략의 부위).
pub fn band_label(k: usize) -> &'static str {
    const NAMES: [&str; BANDS] = [
        "정수리",
        "얼굴",
        "목·어깨",
        "가슴",
        "허리",
        "엉덩이",
        "허벅지",
        "무릎",
        "종아리",
        "발",
    ];
    NAMES.get(k).copied().unwrap_or("")
}

/// 사람이·에이전트가 읽는 요약 — 일치율과 폭이 10% 넘게 다른 구간.
pub fn summary(dir: &str, c: &Compare) -> String {
    let mut s = format!("{dir}: 실루엣 일치 {:.1}%", c.iou * 100.0);
    let mut off = Vec::new();
    for (k, b) in c.bands.iter().enumerate() {
        if b.ref_w < 1.0 {
            continue;
        }
        let ratio = b.model_w / b.ref_w;
        if (ratio - 1.0).abs() > 0.1 {
            off.push(format!(
                "{}–{}% {} 폭 {:.0}%",
                k * 10,
                k * 10 + 10,
                band_label(k),
                ratio * 100.0
            ));
        }
    }
    if off.is_empty() {
        s.push_str(" · 구간 폭 모두 ±10% 안");
    } else {
        s.push_str(" · 레퍼런스 대비 모델 ");
        s.push_str(&off.join(", "));
    }
    // 폭이 같아도 자리가 어긋날 수 있다 — 겹침이 가장 낮은 구간.
    if let Some((k, b)) = c
        .bands
        .iter()
        .enumerate()
        .filter(|(_, b)| b.ref_w >= 1.0)
        .min_by(|a, b| a.1.iou.total_cmp(&b.1.iou))
    {
        s.push_str(&format!(
            " · 가장 어긋난 구간 {}–{}% {} (겹침 {:.0}%)",
            k * 10,
            k * 10 + 10,
            band_label(k),
            b.iou * 100.0
        ));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silhouette_ignores_guide_lines_and_labels() {
        // 흰 바탕에 회색 가로선, 가운데 검은 사각형(캐릭터), 구석에 작은 글자 덩어리.
        let (w, h) = (60usize, 60usize);
        let mut rgba = vec![255u8; w * h * 4];
        let mut put = |x: usize, y: usize, c: [u8; 4]| {
            rgba[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&c);
        };
        for x in 0..w {
            put(x, 30, [190, 192, 196, 255]);
        }
        for y in 10..50 {
            for x in 20..40 {
                put(x, y, [20, 20, 30, 255]);
            }
        }
        for y in 54..57 {
            for x in 2..5 {
                put(x, y, [0, 0, 0, 255]);
            }
        }
        let m = silhouette(&Crop { w, h, rgba });
        assert_eq!(m.bbox(), Some((20, 10, 39, 49)));
    }

    #[test]
    fn compare_matches_same_shape_regardless_of_scale() {
        let mut m = Mask::new(100, 100);
        for y in 20..80 {
            for x in 40..60 {
                m.px[y * 100 + x] = true;
            }
        }
        // 같은 비율(1:3)의 사각형을 미터 단위로.
        let q = |x0: f32, y0: f32, x1: f32, y1: f32| {
            [
                [Vec2::new(x0, y0), Vec2::new(x1, y0), Vec2::new(x1, y1)],
                [Vec2::new(x0, y0), Vec2::new(x1, y1), Vec2::new(x0, y1)],
            ]
        };
        let tris: Vec<[Vec2; 3]> = q(-0.25, 0.0, 0.25, 1.5).to_vec();
        let c = compare(&m, &tris).unwrap();
        assert!(c.iou > 0.95, "{}", c.iou);
        // 두 배 넓은 모델 — 폭 구간이 200% 로 잡힌다.
        let wide: Vec<[Vec2; 3]> = q(-0.5, 0.0, 0.5, 1.5).to_vec();
        let c = compare(&m, &wide).unwrap();
        assert!(c.iou < 0.6);
        assert!((c.bands[5].model_w / c.bands[5].ref_w - 2.0).abs() < 0.1);
    }
}
