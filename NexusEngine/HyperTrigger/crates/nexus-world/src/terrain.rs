//! 높이 격자 지형 — PNG 읽기/쓰기, 높이·법선 조회, 광선 교차, 64m 조각별 LOD 메쉬.
//!
//! ## 축 규약 (문서와 시험으로 고정)
//!
//! - 맵 중심이 월드 원점 `(0, 0)` 이다. 가로 `size[0]`, 세로 `size[1]`.
//! - `cols = round(size[0] / cell) + 1`, `rows = round(size[1] / cell) + 1`.
//! - PNG 열 `gx` (`0..cols`, 왼쪽 → 오른쪽) = 월드 **+X**:
//!   `world_x = -size[0] * 0.5 + gx * cell`.
//! - PNG 행 `gy` (`0..rows`, 위 → 아래) = 월드 **-Y** (북쪽 `+Y` 가 그림 위쪽):
//!   `world_y = size[1] * 0.5 - gy * cell`.
//! - 높이: `z = min_height + (u16 / 65535.0) * (max_height - min_height)`.
//! - 셀 `(cx, cy)` (`0..cols-1`, `0..rows-1`) 은 대각선 `(v00, v11)` 으로 삼각형 둘로 나뉜다:
//!   - 상우 삼각형 (`u >= v`): `(v00, v11, v10)`
//!   - 하좌 삼각형 (`u < v`): `(v00, v01, v11)`
//!
//!   [`TerrainData::height_at`] 과 [`TerrainData::chunk_mesh`] (`lod = 0`) 가 정확히 같은
//!   삼각형 분할을 쓰므로 화면의 0단계 면과 높이 조회가 일치한다.
//! - 64m 조각 경계마다 아래로 내려가는 치마(skirt)를 붙여 인접한 다른 LOD 조각 사이에
//!   틈이 보이지 않는다.

use std::collections::BTreeSet;
use std::io::Cursor;

use nexus_core::Vec3;
use nexus_render::MeshVertex;

use crate::types::TerrainSpec;

/// 지형 조각 한 변의 길이 (m).
pub const CHUNK_METERS: f32 = 64.0;

/// 지원하는 최대 LOD 단계 (0 = 원래 격자 2m, 1 = 2배 4m, 2 = 4배 8m, 3 = 8배 16m).
pub const MAX_LOD: u8 = 3;

/// 지형 조각 좌표 `(조각 x, 조각 y)`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChunkCoord {
    pub x: u32,
    pub y: u32,
}

/// 지형 조각 메쉬 결과 (정점·인덱스).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TerrainMesh {
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<u32>,
}

/// 지형 높이·재질 가중치·구멍 데이터.
#[derive(Clone, Debug, PartialEq)]
pub struct TerrainData {
    /// 가로 점 수 (열, +X).
    pub cols: u32,
    /// 세로 점 수 (행, -Y).
    pub rows: u32,
    /// 맵 크기 `[가로 x, 세로 y]` (m).
    pub map_size: [f32; 2],
    /// 격자 간격 (m).
    pub cell: f32,
    pub min_height: f32,
    pub max_height: f32,
    /// 16비트 높이값 (행 우선, 길이 `cols * rows`).
    pub heights: Vec<u16>,
    /// 8비트 RGBA 재질 4겹 가중치 (행 우선, 길이 `cols * rows`).
    pub layers: Vec<[u8; 4]>,
    /// 구멍 셀 집합 `(cx, cy)`.
    pub holes: BTreeSet<[u32; 2]>,
}

impl TerrainData {
    /// 맵 크기와 지형 설정에 맞는 격자 점 수 `(cols, rows)` 를 구한다.
    #[must_use]
    pub fn grid_dims(map_size: [f32; 2], cell: f32) -> (u32, u32) {
        let c = cell.max(0.25);
        let cols = ((map_size[0].max(c) / c).round() as u32).max(1) + 1;
        let rows = ((map_size[1].max(c) / c).round() as u32).max(1) + 1;
        (cols, rows)
    }

    /// 평지 지형을 새로 만든다 (`z = flat_height`, 기본 재질 0번 100%).
    #[must_use]
    pub fn flat(map_size: [f32; 2], spec: &TerrainSpec, flat_height: f32) -> Self {
        let (cols, rows) = Self::grid_dims(map_size, spec.cell);
        let count = cols as usize * rows as usize;
        let q = Self::encode_height(flat_height, spec.min_height, spec.max_height);
        let holes = spec.holes.iter().copied().collect();
        Self {
            cols,
            rows,
            map_size,
            cell: spec.cell.max(0.25),
            min_height: spec.min_height,
            max_height: spec.max_height,
            heights: vec![q; count],
            layers: vec![[255, 0, 0, 0]; count],
            holes,
        }
    }

    /// 결정적 시드 기반 언덕 지형을 만든다 (FBM 값 잡음).
    #[must_use]
    pub fn hilly(
        map_size: [f32; 2],
        spec: &TerrainSpec,
        seed: u64,
        base_height: f32,
        amplitude: f32,
    ) -> Self {
        let mut data = Self::flat(map_size, spec, base_height);
        for gy in 0..data.rows {
            for gx in 0..data.cols {
                let (wx, wy) = data.vertex_xy(gx, gy);
                // 저주파 언덕 + 중주파 기복 + 소주파 거칠기
                let n1 = value_noise_2d(wx * 0.008, wy * 0.008, seed);
                let n2 = value_noise_2d(wx * 0.022, wy * 0.022, seed ^ 0x517C_C1B7_2722_0A95);
                let n3 = value_noise_2d(wx * 0.055, wy * 0.055, seed ^ 0x94D0_49BB_1331_11EB);
                let h = base_height + (n1 * 0.62 + n2 * 0.28 + n3 * 0.10 - 0.45) * amplitude;
                let idx = data.vertex_index(gx, gy);
                data.heights[idx] = Self::encode_height(h, data.min_height, data.max_height);
            }
        }
        data.apply_auto_slope(spec);
        data
    }

    /// 급경사 자동 바위 칠하기를 적용한다 (`spec.layers` 중 `auto_slope` 가 켜진 겹).
    pub fn apply_auto_slope(&mut self, spec: &TerrainSpec) {
        let Some(rock_idx) = spec
            .layers
            .iter()
            .position(|l| l.auto_slope)
            .filter(|&i| i < 4)
        else {
            return;
        };
        if spec.auto_slope_deg <= 0.0 {
            return;
        }
        let cos_limit = spec.auto_slope_deg.clamp(5.0, 85.0).to_radians().cos();
        for gy in 0..self.rows {
            for gx in 0..self.cols {
                let n = self.vertex_normal(gx, gy);
                if n.z < cos_limit {
                    let t = ((cos_limit - n.z) / (cos_limit * 0.35).max(0.05)).clamp(0.0, 1.0);
                    let rock_w = (t * 255.0).round() as u8;
                    let idx = self.vertex_index(gx, gy);
                    let mut w = self.layers[idx];
                    if rock_w > w[rock_idx] {
                        let rem = 255u16.saturating_sub(u16::from(rock_w));
                        let others_sum: u16 = w
                            .iter()
                            .enumerate()
                            .filter(|&(i, _)| i != rock_idx)
                            .map(|(_, &v)| u16::from(v))
                            .sum();
                        if others_sum > 0 {
                            for (i, slot) in w.iter_mut().enumerate() {
                                if i != rock_idx {
                                    *slot = (u16::from(*slot) * rem)
                                        .checked_div(others_sum)
                                        .unwrap_or(0)
                                        as u8;
                                }
                            }
                        } else {
                            let base_idx = usize::from(rock_idx == 0);
                            w[base_idx] = rem as u8;
                        }
                        w[rock_idx] = rock_w;
                        self.layers[idx] = w;
                    }
                }
            }
        }
    }

    /// 월드 높이(m) → 16비트 정수.
    #[must_use]
    pub fn encode_height(z: f32, min_height: f32, max_height: f32) -> u16 {
        let span = (max_height - min_height).max(1e-4);
        let t = ((z - min_height) / span).clamp(0.0, 1.0);
        (t * 65535.0).round() as u16
    }

    /// 16비트 정수 → 월드 높이(m).
    #[must_use]
    pub fn decode_height(raw: u16, min_height: f32, max_height: f32) -> f32 {
        min_height + (f32::from(raw) / 65535.0) * (max_height - min_height)
    }

    #[inline]
    #[must_use]
    pub fn vertex_index(&self, gx: u32, gy: u32) -> usize {
        gy as usize * self.cols as usize + gx as usize
    }

    /// 격자 정점 `(gx, gy)` 의 월드 `(x, y)` 좌표 (m).
    #[inline]
    #[must_use]
    pub fn vertex_xy(&self, gx: u32, gy: u32) -> (f32, f32) {
        let half_w = self.map_size[0] * 0.5;
        let half_h = self.map_size[1] * 0.5;
        (
            -half_w + gx as f32 * self.cell,
            half_h - gy as f32 * self.cell,
        )
    }

    /// 격자 정점 `(gx, gy)` 의 월드 높이 (m).
    #[inline]
    #[must_use]
    pub fn vertex_height(&self, gx: u32, gy: u32) -> f32 {
        let gx = gx.min(self.cols - 1);
        let gy = gy.min(self.rows - 1);
        let raw = self.heights[self.vertex_index(gx, gy)];
        Self::decode_height(raw, self.min_height, self.max_height)
    }

    /// 격자 정점 `(gx, gy)` 의 높이를 설정한다 (m).
    pub fn set_vertex_height(&mut self, gx: u32, gy: u32, z: f32) {
        if gx < self.cols && gy < self.rows {
            let idx = self.vertex_index(gx, gy);
            self.heights[idx] = Self::encode_height(z, self.min_height, self.max_height);
        }
    }

    /// 셀 `(cx, cy)` 가 구멍인지 확인한다.
    #[must_use]
    pub fn is_hole(&self, cx: u32, cy: u32) -> bool {
        self.holes.contains(&[cx, cy])
    }

    /// 월드 `(x, y)` 가 속한 셀과 셀 안 정규화 좌표 `(cx, cy, u, v)`.
    /// 지형 범위 밖이면 `None`.
    #[must_use]
    pub fn world_to_cell(&self, x: f32, y: f32) -> Option<(u32, u32, f32, f32)> {
        let half_w = self.map_size[0] * 0.5;
        let half_h = self.map_size[1] * 0.5;
        let fx = (x + half_w) / self.cell;
        let fy = (half_h - y) / self.cell;
        let max_cx = self.cols.saturating_sub(1) as f32;
        let max_cy = self.rows.saturating_sub(1) as f32;
        if fx < 0.0 || fy < 0.0 || fx > max_cx || fy > max_cy {
            return None;
        }
        let cx = (fx.floor() as u32).min(self.cols.saturating_sub(2));
        let cy = (fy.floor() as u32).min(self.rows.saturating_sub(2));
        let u = (fx - cx as f32).clamp(0.0, 1.0);
        let v = (fy - cy as f32).clamp(0.0, 1.0);
        Some((cx, cy, u, v))
    }

    /// 월드 `(x, y)` 의 정확한 지형 높이 (m). 범위 밖이거나 구멍 칸이면 `None`.
    ///
    /// 0단계 메쉬(`lod = 0`)와 정확히 같은 삼각형 분할을 사용한다.
    #[must_use]
    pub fn height_at(&self, x: f32, y: f32) -> Option<f32> {
        let (cx, cy, u, v) = self.world_to_cell(x, y)?;
        if self.is_hole(cx, cy) {
            return None;
        }
        let z00 = self.vertex_height(cx, cy);
        let z10 = self.vertex_height(cx + 1, cy);
        let z01 = self.vertex_height(cx, cy + 1);
        let z11 = self.vertex_height(cx + 1, cy + 1);
        let z = if u >= v {
            // 상우 삼각형 (v00, v11, v10)
            (1.0 - u) * z00 + (u - v) * z10 + v * z11
        } else {
            // 하좌 삼각형 (v00, v01, v11)
            (1.0 - v) * z00 + (v - u) * z01 + u * z11
        };
        Some(z)
    }

    /// 월드 `(x, y)` 의 지형 면 법선 (단위 벡터, +Z 위쪽). 범위 밖이나 구멍이면 `None`.
    #[must_use]
    pub fn normal_at(&self, x: f32, y: f32) -> Option<Vec3> {
        let (cx, cy, u, v) = self.world_to_cell(x, y)?;
        if self.is_hole(cx, cy) {
            return None;
        }
        let (x0, y0) = self.vertex_xy(cx, cy);
        let (x1, y1) = self.vertex_xy(cx + 1, cy + 1);
        let p00 = Vec3::new(x0, y0, self.vertex_height(cx, cy));
        let p10 = Vec3::new(x1, y0, self.vertex_height(cx + 1, cy));
        let p01 = Vec3::new(x0, y1, self.vertex_height(cx, cy + 1));
        let p11 = Vec3::new(x1, y1, self.vertex_height(cx + 1, cy + 1));
        let n = if u >= v {
            (p11 - p00).cross(p10 - p00)
        } else {
            (p01 - p00).cross(p11 - p00)
        };
        Some(n.normalize_or(Vec3::Z))
    }

    /// 광선 `(origin, dir)` 과 지형 0단계 메쉬의 가장 가까운 교차 `(거리 t, 교점, 법선)` 을 구한다.
    #[must_use]
    pub fn raycast(&self, origin: Vec3, dir: Vec3, max_dist: f32) -> Option<(f32, Vec3, Vec3)> {
        let dir = dir.normalize_or_zero();
        if dir.length_squared() < 0.5 || max_dist <= 0.0 {
            return None;
        }
        let half_w = self.map_size[0] * 0.5;
        let half_h = self.map_size[1] * 0.5;
        let bmin = Vec3::new(-half_w, -half_h, self.min_height - 1.0);
        let bmax = Vec3::new(half_w, half_h, self.max_height + 1.0);
        let (t_enter, t_exit) = ray_aabb(origin, dir, bmin, bmax)?;
        let t_start = t_enter.max(0.0);
        let t_end = t_exit.min(max_dist);
        if t_start > t_end {
            return None;
        }

        // 거친 보폭으로 부호가 바뀌는 구간을 찾은 뒤, 그 주변 셀의 실제 삼각형과 정밀 교차
        let step = (self.cell * 0.5).max(0.25);
        let mut t = t_start;
        let mut best: Option<(f32, Vec3, Vec3)> = None;
        let mut checked_cells = BTreeSet::new();

        while t <= t_end {
            let p = origin + dir * t;
            if let Some((cx, cy, _, _)) = self.world_to_cell(p.x, p.y) {
                let cmin_x = cx.saturating_sub(1);
                let cmax_x = (cx + 1).min(self.cols.saturating_sub(2));
                let cmin_y = cy.saturating_sub(1);
                let cmax_y = (cy + 1).min(self.rows.saturating_sub(2));
                for gy in cmin_y..=cmax_y {
                    for gx in cmin_x..=cmax_x {
                        if !checked_cells.insert((gx, gy)) || self.is_hole(gx, gy) {
                            continue;
                        }
                        if let Some((hit_t, hit_n)) = self.ray_cell(origin, dir, gx, gy)
                            && hit_t >= 0.0
                            && hit_t <= t_end
                            && best.is_none_or(|(bt, _, _)| hit_t < bt)
                        {
                            best = Some((hit_t, origin + dir * hit_t, hit_n));
                        }
                    }
                }
                if let Some((bt, _, _)) = best
                    && t > bt + self.cell * 2.0
                {
                    break;
                }
            }
            t += step;
        }
        best
    }

    fn ray_cell(&self, origin: Vec3, dir: Vec3, cx: u32, cy: u32) -> Option<(f32, Vec3)> {
        let (x0, y0) = self.vertex_xy(cx, cy);
        let (x1, y1) = self.vertex_xy(cx + 1, cy + 1);
        let p00 = Vec3::new(x0, y0, self.vertex_height(cx, cy));
        let p10 = Vec3::new(x1, y0, self.vertex_height(cx + 1, cy));
        let p01 = Vec3::new(x0, y1, self.vertex_height(cx, cy + 1));
        let p11 = Vec3::new(x1, y1, self.vertex_height(cx + 1, cy + 1));

        let mut best: Option<(f32, Vec3)> = None;
        for (a, b, c) in [(p00, p11, p10), (p00, p01, p11)] {
            if let Some(t) = ray_triangle(origin, dir, a, b, c) {
                let n = (b - a).cross(c - a).normalize_or(Vec3::Z);
                if best.is_none_or(|(bt, _)| t < bt) {
                    best = Some((t, n));
                }
            }
        }
        best
    }

    /// 64m 조각의 개수 `(조각 가로 수, 조각 세로 수)`.
    #[must_use]
    pub fn chunk_counts(&self) -> (u32, u32) {
        let cells_x = self.cols.saturating_sub(1);
        let cells_y = self.rows.saturating_sub(1);
        let chunk_cells = self.chunk_cells();
        (
            cells_x.div_ceil(chunk_cells).max(1),
            cells_y.div_ceil(chunk_cells).max(1),
        )
    }

    /// 64m 조각 한 변에 들어가는 셀 수 (예: cell 2m → 32칸).
    #[must_use]
    pub fn chunk_cells(&self) -> u32 {
        ((CHUNK_METERS / self.cell).round() as u32).max(4)
    }

    /// 정점 `(gx, gy)` 의 부드러운 법선 (중앙 차분).
    #[must_use]
    pub fn vertex_normal(&self, gx: u32, gy: u32) -> Vec3 {
        let xm = gx.saturating_sub(1);
        let xp = (gx + 1).min(self.cols - 1);
        let ym = gy.saturating_sub(1);
        let yp = (gy + 1).min(self.rows - 1);

        let dx = ((xp - xm) as f32 * self.cell).max(1e-4);
        let dy = ((yp - ym) as f32 * self.cell).max(1e-4);
        let dz_dx = (self.vertex_height(xp, gy) - self.vertex_height(xm, gy)) / dx;
        // gy 가 커질수록 world_y 는 줄어든다 (-Y)
        let dz_dy = (self.vertex_height(gx, ym) - self.vertex_height(gx, yp)) / dy;
        Vec3::new(-dz_dx, -dz_dy, 1.0).normalize_or(Vec3::Z)
    }

    /// 정점 `(gx, gy)` 의 선형 알베도 색 (재질 4겹을 가중 평균 후 선형 공간으로).
    #[must_use]
    pub fn vertex_linear_albedo(&self, gx: u32, gy: u32, spec: &TerrainSpec) -> [f32; 4] {
        let idx = self.vertex_index(gx.min(self.cols - 1), gy.min(self.rows - 1));
        let weights = self.layers[idx];
        let mut sum_w = 0.0_f32;
        let mut srgb = [0.0_f32; 3];
        for (i, &w_u8) in weights.iter().enumerate() {
            let w = f32::from(w_u8);
            if w <= 0.0 {
                continue;
            }
            let col = spec
                .layers
                .get(i)
                .map_or([0.55, 0.52, 0.48], |layer| layer.color);
            srgb[0] += col[0] * w;
            srgb[1] += col[1] * w;
            srgb[2] += col[2] * w;
            sum_w += w;
        }
        let final_srgb = if sum_w > 0.0 {
            [srgb[0] / sum_w, srgb[1] / sum_w, srgb[2] / sum_w]
        } else {
            spec.layers
                .first()
                .map_or([0.6, 0.56, 0.48], |layer| layer.color)
        };
        let lin = srgb_to_linear(final_srgb);
        [lin[0], lin[1], lin[2], 1.0]
    }

    /// 64m 조각 하나의 메쉬를 만든다 (`lod = 0` 원래 간격, `1` 2배, `2` 4배, `3` 8배).
    ///
    /// 조각 네 변에 치마(skirt)를 붙여 다른 LOD 조각과 맞닿아도 틈이 생기지 않는다.
    #[must_use]
    pub fn chunk_mesh(&self, coord: ChunkCoord, lod: u8, spec: &TerrainSpec) -> TerrainMesh {
        let (chunks_x, chunks_y) = self.chunk_counts();
        if coord.x >= chunks_x || coord.y >= chunks_y {
            return TerrainMesh::default();
        }
        let chunk_cells = self.chunk_cells();
        let x0 = coord.x * chunk_cells;
        let y0 = coord.y * chunk_cells;
        let x1 = (x0 + chunk_cells).min(self.cols - 1);
        let y1 = (y0 + chunk_cells).min(self.rows - 1);
        if x1 <= x0 || y1 <= y0 {
            return TerrainMesh::default();
        }

        let step = 1u32 << lod.min(MAX_LOD);
        let xs = sample_axis(x0, x1, step);
        let ys = sample_axis(y0, y1, step);
        let nx = xs.len() as u32;
        let ny = ys.len() as u32;

        let mut vertices = Vec::with_capacity((nx * ny + 2 * (nx + ny)) as usize);
        let mut indices =
            Vec::with_capacity(((nx - 1) * (ny - 1) * 6 + 2 * (nx + ny) * 6) as usize);

        let inv_cols = 1.0 / (self.cols - 1).max(1) as f32;
        let inv_rows = 1.0 / (self.rows - 1).max(1) as f32;

        for &gy in &ys {
            for &gx in &xs {
                let (wx, wy) = self.vertex_xy(gx, gy);
                let wz = self.vertex_height(gx, gy);
                let normal = self.vertex_normal(gx, gy);
                let color = self.vertex_linear_albedo(gx, gy, spec);
                vertices.push(MeshVertex {
                    pos: [wx, wy, wz],
                    normal: normal.to_array(),
                    uv: [gx as f32 * inv_cols, gy as f32 * inv_rows],
                    color,
                    ..MeshVertex::default()
                });
            }
        }

        // 셀 삼각형 생성 (LOD 0 은 정확한 대각선 분할, 구멍 칸은 생략)
        for iy in 0..(ny - 1) {
            for ix in 0..(nx - 1) {
                let gx0 = xs[ix as usize];
                let gx1 = xs[(ix + 1) as usize];
                let gy0 = ys[iy as usize];
                let gy1 = ys[(iy + 1) as usize];
                if self.region_has_hole(gx0, gy0, gx1, gy1) {
                    continue;
                }
                let v00 = iy * nx + ix;
                let v10 = v00 + 1;
                let v01 = (iy + 1) * nx + ix;
                let v11 = v01 + 1;
                // height_at 와 동일한 삼각형 분할: (v00, v11, v10) + (v00, v01, v11)
                indices.extend_from_slice(&[v00, v11, v10, v00, v01, v11]);
            }
        }

        // 4변 치마(skirt) — 인접한 다른 LOD 조각과 높이가 달라도 틈이 보이지 않는다.
        let skirt_drop = (self.cell * step as f32 * 1.5).max(4.0);
        // 북쪽 변 (iy = 0, 왼쪽→오른쪽, 바깥 = +Y)
        let north: Vec<u32> = (0..nx).collect();
        add_skirt(&mut vertices, &mut indices, &north, skirt_drop, false);
        // 남쪽 변 (iy = ny-1, 왼쪽→오른쪽, 바깥 = -Y)
        let south: Vec<u32> = (0..nx).map(|ix| (ny - 1) * nx + ix).collect();
        add_skirt(&mut vertices, &mut indices, &south, skirt_drop, true);
        // 서쪽 변 (ix = 0, 위→아래, 바깥 = -X)
        let west: Vec<u32> = (0..ny).map(|iy| iy * nx).collect();
        add_skirt(&mut vertices, &mut indices, &west, skirt_drop, false);
        // 동쪽 변 (ix = nx-1, 위→아래, 바깥 = +X)
        let east: Vec<u32> = (0..ny).map(|iy| iy * nx + (nx - 1)).collect();
        add_skirt(&mut vertices, &mut indices, &east, skirt_drop, true);

        TerrainMesh { vertices, indices }
    }

    fn region_has_hole(&self, gx0: u32, gy0: u32, gx1: u32, gy1: u32) -> bool {
        if self.holes.is_empty() {
            return false;
        }
        for cy in gy0..gy1 {
            for cx in gx0..gx1 {
                if self.is_hole(cx, cy) {
                    return true;
                }
            }
        }
        false
    }

    /// 16비트 회색조 `height.png` 바이트로 인코딩한다 (결정적).
    ///
    /// # Errors
    /// PNG 인코딩 실패 시 한국어 오류.
    pub fn encode_height_png(&self) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, self.cols, self.rows);
            enc.set_color(png::ColorType::Grayscale);
            enc.set_depth(png::BitDepth::Sixteen);
            enc.set_compression(png::Compression::Fast);
            let mut writer = enc
                .write_header()
                .map_err(|e| format!("height.png 머리 쓰기 실패 — {e}"))?;
            let mut raw = Vec::with_capacity(self.heights.len() * 2);
            for &h in &self.heights {
                raw.extend_from_slice(&h.to_be_bytes());
            }
            writer
                .write_image_data(&raw)
                .map_err(|e| format!("height.png 본문 쓰기 실패 — {e}"))?;
        }
        Ok(out)
    }

    /// 8비트 RGBA `layers.png` 바이트로 인코딩한다 (결정적).
    ///
    /// # Errors
    /// PNG 인코딩 실패 시 한국어 오류.
    pub fn encode_layers_png(&self) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, self.cols, self.rows);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.set_compression(png::Compression::Fast);
            let mut writer = enc
                .write_header()
                .map_err(|e| format!("layers.png 머리 쓰기 실패 — {e}"))?;
            let mut raw = Vec::with_capacity(self.layers.len() * 4);
            for &[r, g, b, a] in &self.layers {
                raw.extend_from_slice(&[r, g, b, a]);
            }
            writer
                .write_image_data(&raw)
                .map_err(|e| format!("layers.png 본문 쓰기 실패 — {e}"))?;
        }
        Ok(out)
    }

    /// `height.png`(16비트 회색조) 와 선택적 `layers.png`(8비트 RGBA) 바이트에서 지형을 읽는다.
    ///
    /// # Errors
    /// PNG 형식이 잘못되었거나 격자 크기가 맞지 않으면 한국어 이유를 돌려준다.
    pub fn from_pngs(
        map_size: [f32; 2],
        spec: &TerrainSpec,
        height_png: &[u8],
        layers_png: Option<&[u8]>,
    ) -> Result<Self, String> {
        let (expect_cols, expect_rows) = Self::grid_dims(map_size, spec.cell);
        let heights = decode_height_png(height_png, expect_cols, expect_rows)?;
        let layers = match layers_png {
            Some(bytes) => decode_layers_png(bytes, expect_cols, expect_rows)?,
            None => vec![[255, 0, 0, 0]; expect_cols as usize * expect_rows as usize],
        };
        let holes = spec.holes.iter().copied().collect();
        Ok(Self {
            cols: expect_cols,
            rows: expect_rows,
            map_size,
            cell: spec.cell.max(0.25),
            min_height: spec.min_height,
            max_height: spec.max_height,
            heights,
            layers,
            holes,
        })
    }
}

fn decode_height_png(bytes: &[u8], expect_cols: u32, expect_rows: u32) -> Result<Vec<u16>, String> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::IDENTITY);
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("height.png 를 읽지 못함 — {e}"))?;
    let buf_len = reader
        .output_buffer_size()
        .ok_or_else(|| String::from("height.png 버퍼 크기를 계산하지 못함"))?;
    let mut buf = vec![0u8; buf_len];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("height.png 프레임을 읽지 못함 — {e}"))?;

    if info.width != expect_cols || info.height != expect_rows {
        return Err(format!(
            "height.png 크기({}×{})가 지형 격자({expect_cols}×{expect_rows})와 다릅니다",
            info.width, info.height
        ));
    }
    if info.color_type != png::ColorType::Grayscale || info.bit_depth != png::BitDepth::Sixteen {
        return Err(format!(
            "height.png 는 16비트 회색조여야 합니다 (입력: {:?}, {:?})",
            info.color_type, info.bit_depth
        ));
    }
    let src = &buf[..info.buffer_size()];
    let mut heights = Vec::with_capacity(expect_cols as usize * expect_rows as usize);
    for pair in src.chunks_exact(2) {
        heights.push(u16::from_be_bytes([pair[0], pair[1]]));
    }
    Ok(heights)
}

fn decode_layers_png(
    bytes: &[u8],
    expect_cols: u32,
    expect_rows: u32,
) -> Result<Vec<[u8; 4]>, String> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("layers.png 를 읽지 못함 — {e}"))?;
    let buf_len = reader
        .output_buffer_size()
        .ok_or_else(|| String::from("layers.png 버퍼 크기를 계산하지 못함"))?;
    let mut buf = vec![0u8; buf_len];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("layers.png 프레임을 읽지 못함 — {e}"))?;

    if info.width != expect_cols || info.height != expect_rows {
        return Err(format!(
            "layers.png 크기({}×{})가 지형 격자({expect_cols}×{expect_rows})와 다릅니다",
            info.width, info.height
        ));
    }
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return Err(format!(
            "layers.png 는 8비트 RGBA 여야 합니다 (입력: {:?}, {:?})",
            info.color_type, info.bit_depth
        ));
    }
    let src = &buf[..info.buffer_size()];
    let mut layers = Vec::with_capacity(expect_cols as usize * expect_rows as usize);
    for quad in src.chunks_exact(4) {
        layers.push([quad[0], quad[1], quad[2], quad[3]]);
    }
    Ok(layers)
}

fn sample_axis(start: u32, end: u32, step: u32) -> Vec<u32> {
    let mut out = Vec::new();
    let mut cur = start;
    while cur < end {
        out.push(cur);
        cur = cur.saturating_add(step);
    }
    out.push(end);
    out
}

fn add_skirt(
    vertices: &mut Vec<MeshVertex>,
    indices: &mut Vec<u32>,
    edge: &[u32],
    drop: f32,
    flip_winding: bool,
) {
    if edge.len() < 2 {
        return;
    }
    let base = vertices.len() as u32;
    for &top_idx in edge {
        let mut v = vertices[top_idx as usize];
        v.pos[2] -= drop;
        vertices.push(v);
    }
    for i in 0..(edge.len() as u32 - 1) {
        let t0 = edge[i as usize];
        let t1 = edge[(i + 1) as usize];
        let b0 = base + i;
        let b1 = base + i + 1;
        if flip_winding {
            indices.extend_from_slice(&[t0, b0, b1, t0, b1, t1]);
        } else {
            indices.extend_from_slice(&[t0, b1, b0, t0, t1, b1]);
        }
    }
}

/// sRGB 0..1 → 선형 0..1 (정점 알베도용).
#[must_use]
pub fn srgb_to_linear(c: [f32; 3]) -> [f32; 3] {
    c.map(|v| {
        let v = v.clamp(0.0, 1.0);
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    })
}

fn ray_aabb(origin: Vec3, dir: Vec3, bmin: Vec3, bmax: Vec3) -> Option<(f32, f32)> {
    let mut tmin = f32::NEG_INFINITY;
    let mut tmax = f32::INFINITY;
    for axis in 0..3 {
        let o = origin[axis];
        let d = dir[axis];
        if d.abs() < 1e-8 {
            if o < bmin[axis] || o > bmax[axis] {
                return None;
            }
        } else {
            let inv = 1.0 / d;
            let mut t1 = (bmin[axis] - o) * inv;
            let mut t2 = (bmax[axis] - o) * inv;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return None;
            }
        }
    }
    Some((tmin, tmax))
}

/// Möller–Trumbore 삼각형 광선 교차.
fn ray_triangle(origin: Vec3, dir: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Option<f32> {
    let e1 = b - a;
    let e2 = c - a;
    let p = dir.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-7 {
        return None;
    }
    let inv_det = 1.0 / det;
    let tvec = origin - a;
    let u = tvec.dot(p) * inv_det;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = tvec.cross(e1);
    let v = dir.dot(q) * inv_det;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = e2.dot(q) * inv_det;
    (t >= 0.0).then_some(t)
}

fn hash_2d(ix: i32, iy: i32, seed: u64) -> f32 {
    let mut h = seed
        ^ (ix as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (iy as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 31;
    (h >> 40) as f32 / (1u64 << 24) as f32
}

fn value_noise_2d(x: f32, y: f32, seed: u64) -> f32 {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - ix as f32;
    let fy = y - iy as f32;
    let sx = fx * fx * (3.0 - 2.0 * fx);
    let sy = fy * fy * (3.0 - 2.0 * fy);
    let n00 = hash_2d(ix, iy, seed);
    let n10 = hash_2d(ix + 1, iy, seed);
    let n01 = hash_2d(ix, iy + 1, seed);
    let n11 = hash_2d(ix + 1, iy + 1, seed);
    let nx0 = n00 + (n10 - n00) * sx;
    let nx1 = n01 + (n11 - n01) * sx;
    nx0 + (nx1 - nx0) * sy
}
