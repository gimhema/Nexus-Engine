//! 이펙트 그림 — **구워 둔 플립북**(칸으로 나뉜 그림 한 장)을 월드 안에서 재생한다.
//!
//! | | |
//! |---|---|
//! | 파일 | 프로젝트 `assets/fx/<이름>.png` 가 먼저, 없으면 엔진 `assets/fx`. 이름은 [`NAMES`] |
//! | 칸 | 옆의 `<이름>.sheet.ron` (WorldCanvas 가 함께 굽는다 — 첫 줄만 쓴다). 없으면 정사각형 칸이 가로로 늘어선 그림으로 읽는다 |
//! | 없으면 | 그 이펙트는 코드로 그린 임시 모습 그대로다 (`render.rs`). [`Stage`] 의 함수가 `false` 를 돌려준다 |
//! | 놓기 | 카메라를 보는 판([`Stage::face`]) · 바닥에 눕힌 판([`Stage::floor`]) · 두 점을 잇는 줄([`Stage::line`]) · 손에 든 것의 빛([`Stage::glow`]) · 화면에 붙는 그림([`Stage::screen`]) |
//! | 시간 | 한 번짜리([`Play::Once`])는 이펙트의 길이에 맞춰 늘인다. 되풀이([`Play::Loop`])는 그림의 칸 길이를 따른다 |
//! | 그리기 | 칸마다 작은 판 메쉬 하나 — 이펙트 하나가 드로우 콜 하나다. 깊이를 읽기만 하므로 불투명한 것을 다 낸 뒤 먼 것부터 낸다([`Stage::finish`]) |
//!
//! 새 이펙트: [`NAMES`] 에 이름을 하나 더하고, 그릴 자리에서 `Stage` 의 함수를 부른다.
//! 필요한 그림의 목록은 RESOURCE_REQUIREMENTS 3장.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use nexus_assets::Image;
use nexus_core::glam::Mat3;
use nexus_core::{Camera3d, Mat4, Quat, Vec3};
use nexus_render::{
    MeshAlpha, MeshDesc, MeshId, MeshPart, MeshVertex, RenderCommand, Renderer, TextureDesc,
    TextureId,
};
use serde::Deserialize;

/// 그림을 넣을 수 있는 이펙트.
pub const NAMES: [&str; 27] = [
    "fx_crit",
    "fx_fence",
    "fx_field",
    "fx_bind",
    "fx_status_fire",
    "fx_status_cold",
    "fx_status_shock",
    "fx_status_virus",
    "fx_bleed",
    "fx_sprayer",
    "fx_hacked",
    "fx_intercept",
    "fx_warning",
    "fx_support",
    "fx_shell",
    "fx_spread",
    "fx_coat",
    "fx_staff",
    "fx_smoke",
    "fx_napalm",
    // 화면에 붙는 것
    "fx_dash",
    "fx_shield_up",
    "fx_shield_break",
    "fx_rewind",
    "fx_taunt",
    "fx_rage",
    "fx_jet",
];

const DIR: &str = "assets/fx";
/// 그림 한 변 (px) 과 칸 수의 상한 — 저사양 메모리.
const MAX_SIDE: u32 = 4096;
const MAX_CELLS: u32 = 24;
/// 칸 정보가 없는 그림의 한 칸 길이 (초).
const CELL_TIME: f32 = 0.05;
/// 카메라를 보는 판은 이 거리(m)부터 옅어져 눈앞에서 사라진다 — 화면을 덮지 않게.
const NEAR: (f32, f32) = (0.6, 1.8);

/// `.sheet.ron` 에서 쓰는 것 — 나머지 칸은 읽고 버린다.
#[derive(Debug, Deserialize)]
struct SheetFile {
    cell: (u32, u32),
    clips: Vec<ClipFile>,
}

#[derive(Debug, Deserialize)]
struct ClipFile {
    row: u32,
    frames: u32,
    frame_ms: u32,
}

/// 그림을 칸으로 나누는 법.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Grid {
    cell: (u32, u32),
    row: u32,
    frames: u32,
    frame: f32,
}

impl Grid {
    fn read(sheet: Option<&str>, (w, h): (u32, u32)) -> Result<Self, String> {
        let grid = match sheet {
            Some(text) => {
                let file: SheetFile = ron::from_str(text).map_err(|e| format!("칸 정보 — {e}"))?;
                let clip = file.clips.first().ok_or("칸 정보에 clips 가 없다")?;
                Self {
                    cell: file.cell,
                    row: clip.row,
                    frames: clip.frames,
                    frame: clip.frame_ms as f32 / 1000.0,
                }
            }
            None => Self {
                cell: (h, h),
                row: 0,
                frames: w.checked_div(h).unwrap_or(0),
                frame: CELL_TIME,
            },
        };
        let (cw, ch) = (u64::from(grid.cell.0), u64::from(grid.cell.1));
        if w > MAX_SIDE || h > MAX_SIDE {
            return Err(format!("{w}x{h} — 한 변 {MAX_SIDE}px 까지"));
        }
        if cw == 0 || ch == 0 || grid.frame <= 0.0 || !(1..=MAX_CELLS).contains(&grid.frames) {
            return Err(format!("칸은 1 ~ {MAX_CELLS}개, 크기와 길이는 0 보다 크게"));
        }
        let fits = cw * u64::from(grid.frames) <= u64::from(w)
            && ch * (u64::from(grid.row) + 1) <= u64::from(h);
        if !fits || (sheet.is_none() && !w.is_multiple_of(h)) {
            return Err(format!("{w}x{h} 그림이 칸으로 나누어지지 않는다"));
        }
        Ok(grid)
    }

    fn uv(&self, n: u32, (w, h): (u32, u32)) -> [f32; 4] {
        let (x, y) = (n * self.cell.0, self.row * self.cell.1);
        let (w, h) = (w as f32, h as f32);
        // 반 픽셀 안쪽 — 옆 칸이 비쳐 들지 않게
        [
            (x as f32 + 0.5) / w,
            (y as f32 + 0.5) / h,
            ((x + self.cell.0) as f32 - 0.5) / w,
            ((y + self.cell.1) as f32 - 0.5) / h,
        ]
    }
}

/// 올라간 그림 한 장.
#[derive(Debug)]
struct Sheet {
    cells: Vec<MeshId>,
    /// 한 칸의 길이 (초).
    frame: f32,
    /// 가로 ÷ 세로.
    aspect: f32,
    texture: TextureId,
}

/// 재생하는 때.
#[derive(Clone, Copy, Debug)]
pub enum Play {
    /// 한 번 — 0(처음) ~ 1(끝).
    Once(f32),
    /// 되풀이 — 지난 시간 (초).
    Loop(f32),
}

impl Sheet {
    fn cell(&self, play: Play) -> MeshId {
        let n = self.cells.len();
        let at = match play {
            Play::Once(k) => ((k.max(0.0) * n as f32) as usize).min(n - 1),
            Play::Loop(t) => (t.max(0.0) / self.frame) as usize % n,
        };
        self.cells[at]
    }
}

/// 이펙트 이름 → 올라간 그림.
#[derive(Debug, Default)]
pub struct Library {
    /// 어느 프로젝트의 것인가 — 바뀌면 다시 읽는다.
    project: Option<PathBuf>,
    sheets: HashMap<&'static str, Sheet>,
}

impl Library {
    /// 프로젝트의 그림을 (처음이면) 모두 올린다. **프레임 바깥에서.** 못 읽은 것의 까닭을 돌려준다.
    pub fn ensure(&mut self, renderer: &mut dyn Renderer, project: &Path) -> Vec<String> {
        if self.project.as_deref() == Some(project) {
            return Vec::new();
        }
        for (_, s) in self.sheets.drain() {
            for m in s.cells {
                let _ = renderer.unload_mesh(m);
            }
            let _ = renderer.unload_texture(s.texture);
        }
        self.project = Some(project.to_owned());
        let mut notes = Vec::new();
        for name in NAMES {
            let Some(path) = find(project, name) else {
                continue;
            };
            match load(renderer, &path) {
                Ok(s) => {
                    self.sheets.insert(name, s);
                }
                Err(e) => notes.push(format!("이펙트 그림 {name} 을 쓰지 못함 — {e}")),
            }
        }
        notes
    }

    /// 그림이 올라가 있는가.
    #[must_use]
    pub fn has(&self, name: &str) -> bool {
        self.sheets.contains_key(name)
    }

    /// 다음 [`ensure`](Self::ensure) 에서 다시 읽는다.
    pub fn reload(&mut self) {
        self.project = None;
    }
}

/// 이펙트 그림 파일 — 프로젝트, 엔진 차례.
fn find(project: &Path, name: &str) -> Option<PathBuf> {
    let file = format!("{name}.png");
    let own = project.join(DIR).join(&file);
    if own.is_file() {
        return Some(own);
    }
    let exe = std::env::current_exe().ok();
    exe.iter()
        .flat_map(|p| p.ancestors())
        .map(|p| p.join(DIR).join(&file))
        .find(|p| p.is_file())
}

fn load(renderer: &mut dyn Renderer, path: &Path) -> Result<Sheet, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let img = Image::decode_png(&bytes).map_err(|e| e.to_string())?;
    let size = (img.width(), img.height());
    let info = path.with_extension("sheet.ron");
    let text = if info.is_file() {
        Some(std::fs::read_to_string(&info).map_err(|e| e.to_string())?)
    } else {
        None
    };
    let grid = Grid::read(text.as_deref(), size)?;
    let mut rgba = img.pixels().to_vec();
    fill_clear(&mut rgba);
    let label = path.file_stem().unwrap_or_default().to_string_lossy();
    let texture = renderer
        .load_smooth_texture(&TextureDesc {
            label: &label,
            width: size.0,
            height: size.1,
            rgba: &rgba,
        })
        .map_err(|e| e.to_string())?;
    let mut cells = Vec::with_capacity(grid.frames as usize);
    for n in 0..grid.frames {
        let loaded = renderer.load_mesh(&MeshDesc {
            label: &label,
            vertices: &plate(grid.uv(n, size)),
            indices: &[0, 1, 2, 0, 2, 3],
            parts: &[part(texture)],
        });
        match loaded {
            Ok(m) => cells.push(m),
            Err(e) => {
                for m in cells {
                    let _ = renderer.unload_mesh(m);
                }
                let _ = renderer.unload_texture(texture);
                return Err(e.to_string());
            }
        }
    }
    Ok(Sheet {
        cells,
        frame: grid.frame,
        aspect: grid.cell.0 as f32 / grid.cell.1 as f32,
        texture,
    })
}

/// 투명한 픽셀의 색을 그림의 평균 색으로 — 부드럽게 줄일 때 가장자리에 검은 테가 생기지 않게.
fn fill_clear(rgba: &mut [u8]) {
    let mut sum = [0u64; 4];
    for p in rgba.chunks_exact(4) {
        let a = u64::from(p[3]);
        for c in 0..3 {
            sum[c] += u64::from(p[c]) * a;
        }
        sum[3] += a;
    }
    if sum[3] == 0 {
        return;
    }
    let mean: [u8; 3] = std::array::from_fn(|c| (sum[c] / sum[3]) as u8);
    for p in rgba.chunks_exact_mut(4).filter(|p| p[3] == 0) {
        p[..3].copy_from_slice(&mean);
    }
}

/// 한 변 1m 의 판 — XY 평면, 앞은 +Z, 그림의 위가 +Y.
fn plate([u0, v0, u1, v1]: [f32; 4]) -> [MeshVertex; 4] {
    [
        (-0.5, -0.5, u0, v1),
        (0.5, -0.5, u1, v1),
        (0.5, 0.5, u1, v0),
        (-0.5, 0.5, u0, v0),
    ]
    .map(|(x, y, u, v)| MeshVertex {
        pos: [x, y, 0.0],
        uv: [u, v],
        ..MeshVertex::default()
    })
}

/// 반투명하고 조명을 받지 않는 재질.
fn part(texture: TextureId) -> MeshPart {
    MeshPart {
        first: 0,
        count: 6,
        texture,
        color: [1.0; 4],
        shade: [1.0; 3],
        alpha: MeshAlpha::Blend { order: 0 },
        unlit: true,
        double_sided: true,
        outline: None,
        dyed: false,
    }
}

/// 한 프레임의 이펙트 판을 모은다.
///
/// 놓는 함수는 그림이 있으면 `true` — `false` 면 부른 쪽이 임시 모습을 그린다.
#[derive(Debug)]
pub struct Stage<'a> {
    lib: &'a Library,
    eye: Vec3,
    right: Vec3,
    up: Vec3,
    plates: Vec<(f32, RenderCommand)>,
}

/// 화면에 붙어 되풀이하는 그림의 진하기.
const HELD_ALPHA: f32 = 0.65;

/// 맞힌 표시의 크기 (m) — 멀면 화면에서 너무 작아지지 않게 거리만큼 키운다.
#[must_use]
pub fn seen_from(size: f32, distance: f32) -> f32 {
    size.max(distance * 0.05)
}

impl<'a> Stage<'a> {
    #[must_use]
    pub fn new(lib: &'a Library, eye: Vec3, right: Vec3, up: Vec3) -> Self {
        Self {
            lib,
            eye,
            right,
            up,
            plates: Vec::new(),
        }
    }

    fn put(&mut self, mesh: MeshId, transform: Mat4, at: Vec3, color: [f32; 3], alpha: f32) {
        let [r, g, b] = color;
        self.plates.push((
            self.eye.distance_squared(at),
            RenderCommand::DrawMesh {
                mesh,
                transform,
                tint: [r, g, b, alpha],
                joints: None,
                dye: [1.0; 4],
            },
        ));
    }

    /// 카메라를 보는 판 — `size` 는 높이 (m). `toward` 만큼 눈 쪽으로 당겨 몸에 파묻히지 않게 한다.
    pub fn face(
        &mut self,
        name: &str,
        play: Play,
        at: Vec3,
        (size, toward): (f32, f32),
        color: [f32; 3],
    ) -> bool {
        let Some(s) = self.lib.sheets.get(name) else {
            return false;
        };
        let (mesh, aspect) = (s.cell(play), s.aspect);
        let away = self.eye - at;
        let far = away.length();
        let at = at + away.normalize_or_zero() * toward.min(far * 0.5);
        let alpha = ((far - NEAR.0) / (NEAR.1 - NEAR.0)).clamp(0.0, 1.0);
        if alpha > 0.0 {
            let scale = Vec3::new(size * aspect, size, 1.0);
            let m = Mat4::from_scale_rotation_translation(scale, self.facing(), at);
            self.put(mesh, m, at, color, alpha);
        }
        true
    }

    /// 바닥에 눕힌 판 — 지름 `size` (m), `normal` 은 바닥이 보는 쪽.
    pub fn floor(
        &mut self,
        name: &str,
        play: Play,
        (at, normal): (Vec3, Vec3),
        size: f32,
        color: [f32; 3],
    ) -> bool {
        let Some(s) = self.lib.sheets.get(name) else {
            return false;
        };
        let (mesh, aspect) = (s.cell(play), s.aspect);
        let rot = Quat::from_rotation_arc(Vec3::Z, normal.normalize_or(Vec3::Z));
        let scale = Vec3::new(size * aspect, size, 1.0);
        let m = Mat4::from_scale_rotation_translation(scale, rot, at);
        self.put(mesh, m, at, color, 1.0);
        true
    }

    /// 두 점을 잇는 줄 — 그림의 왼쪽이 `from`. 굵기 `width` (m).
    /// `tiled` 면 그림 비율을 지키며 이어 붙이고, 아니면 한 장을 늘인다.
    pub fn line(
        &mut self,
        name: &str,
        play: Play,
        (from, to): (Vec3, Vec3),
        (width, tiled): (f32, bool),
        color: [f32; 3],
    ) -> bool {
        let Some(s) = self.lib.sheets.get(name) else {
            return false;
        };
        let (mesh, aspect) = (s.cell(play), s.aspect);
        let d = to - from;
        let len = d.length();
        if len < 1e-3 {
            return true;
        }
        let dir = d / len;
        let count = if tiled {
            (len / (width * aspect)).round().clamp(1.0, 24.0) as u32
        } else {
            1
        };
        let step = len / count as f32;
        for n in 0..count {
            let at = from + dir * (step * (n as f32 + 0.5));
            // 줄을 축으로 돌아 눈을 본다
            let side = (self.eye - at)
                .cross(dir)
                .normalize_or(dir.any_orthonormal_vector());
            let rot = Quat::from_mat3(&Mat3::from_cols(dir, side, dir.cross(side)));
            let scale = Vec3::new(step, width, 1.0);
            let m = Mat4::from_scale_rotation_translation(scale, rot, at);
            self.put(mesh, m, at, color, 1.0);
        }
        true
    }

    /// 손에 든 것에 붙는 빛 — 눈앞이라도 옅어지지 않는다. `size` 는 높이 (m).
    pub fn glow(&mut self, name: &str, play: Play, at: Vec3, size: f32, color: [f32; 3]) -> bool {
        let Some(s) = self.lib.sheets.get(name) else {
            return false;
        };
        let scale = Vec3::new(size * s.aspect, size, 1.0);
        let m = Mat4::from_scale_rotation_translation(scale, self.facing(), at);
        self.put(s.cell(play), m, at, color, 1.0);
        true
    }

    /// 화면을 꽉 채우는 그림 — 그림의 비율과 상관없이 화면에 맞춰 늘인다.
    /// 화면 크기만큼 칠하는 값이 드니 부르는 쪽이 수를 줄인다.
    /// 켜 두는 동안 되풀이하는 것은 [`HELD_ALPHA`] 만큼 옅게 — 오래 보여 시야를 막지 않게.
    pub fn screen(&mut self, name: &str, play: Play, camera: &Camera3d, color: [f32; 3]) -> bool {
        let Some(s) = self.lib.sheets.get(name) else {
            return false;
        };
        // 가까운 면 바로 앞 — 손과 총보다 앞이다
        let far = camera.near * 1.5;
        let height = 2.0 * far * (camera.fov_y * 0.5).tan();
        let (w, h) = camera.viewport;
        let scale = Vec3::new(height * w as f32 / h.max(1) as f32, height, 1.0);
        let at = self.eye + self.up.cross(self.right) * far;
        let m = Mat4::from_scale_rotation_translation(scale, self.facing(), at);
        let alpha = match play {
            Play::Once(_) => 1.0,
            Play::Loop(_) => HELD_ALPHA,
        };
        self.put(s.cell(play), m, at, color, alpha);
        true
    }

    /// 판이 눈을 보게 하는 회전.
    fn facing(&self) -> Quat {
        Quat::from_mat3(&Mat3::from_cols(
            self.right,
            self.up,
            self.right.cross(self.up),
        ))
    }

    /// 모은 판을 먼 것부터 내고 비운다.
    pub fn finish(&mut self, out: &mut Vec<RenderCommand>) {
        self.plates.sort_by(|a, b| b.0.total_cmp(&a.0));
        out.extend(self.plates.drain(..).map(|p| p.1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WorldCanvas 가 굽는 칸 정보 그대로.
    const SHEET: &str = r#"// 설명
(
    version: 1,
    image: "hit_spark.png",
    cell: (64, 64),
    directions: 1,
    pixels_per_meter: 64.0,
    tinted: false,
    clips: [
        (state: Idle, row: 0, frames: 6, frame_ms: 40, looping: false),
    ],
)"#;

    #[test]
    fn far_marks_grow_and_held_screens_are_faint() {
        assert_eq!(seen_from(0.5, 4.0), 0.5, "가까우면 제 크기");
        assert!(seen_from(0.5, 40.0) > 1.5);
        let lib = library("fx_rage", 2);
        let cam = Camera3d::default();
        let alpha = |play| {
            let mut s = Stage::new(&lib, Vec3::ZERO, Vec3::X, Vec3::Z);
            s.screen("fx_rage", play, &cam, [1.0; 3]);
            drawn(s)[0].2
        };
        assert_eq!(alpha(Play::Once(0.0)), 1.0);
        assert_eq!(alpha(Play::Loop(0.0)), HELD_ALPHA);
    }

    fn library(name: &'static str, cells: u32) -> Library {
        let sheet = Sheet {
            cells: (10..10 + cells).map(MeshId::from_index).collect(),
            frame: 0.1,
            aspect: 1.0,
            texture: TextureId::WHITE,
        };
        Library {
            project: None,
            sheets: HashMap::from([(name, sheet)]),
        }
    }

    fn drawn(mut stage: Stage<'_>) -> Vec<(u32, Mat4, f32)> {
        let mut out = Vec::new();
        stage.finish(&mut out);
        out.iter()
            .map(|c| match c {
                RenderCommand::DrawMesh {
                    mesh,
                    transform,
                    tint,
                    ..
                } => (mesh.index(), *transform, tint[3]),
                other => panic!("{other:?}"),
            })
            .collect()
    }

    /// 눈은 원점, 앞은 +X.
    fn stage(lib: &Library) -> Stage<'_> {
        Stage::new(lib, Vec3::ZERO, -Vec3::Y, Vec3::Z)
    }

    #[test]
    fn baked_sheets_and_plain_strips_are_both_read() {
        let g = Grid::read(Some(SHEET), (384, 64)).expect("구운 것");
        assert_eq!((g.cell, g.frames, g.frame), ((64, 64), 6, 0.04));
        let g = Grid::read(None, (2048, 256)).expect("칸 정보 없이");
        assert_eq!((g.cell, g.frames), ((256, 256), 8));
        let [u0, v0, u1, v1] = g.uv(7, (2048, 256));
        assert!(u0 > 0.875 && u1 < 1.0 && v0 > 0.0 && v1 < 1.0);
    }

    #[test]
    fn sheets_that_do_not_fit_are_refused() {
        assert!(Grid::read(None, (300, 256)).is_err(), "나누어지지 않음");
        assert!(Grid::read(None, (100, 256)).is_err(), "세로가 더 긺");
        assert!(Grid::read(None, (8192, 512)).is_err(), "너무 큼");
        assert!(Grid::read(None, (3200, 100)).is_err(), "칸이 너무 많음");
        assert!(Grid::read(Some(SHEET), (256, 64)).is_err(), "칸이 모자람");
        assert!(Grid::read(Some("(cell: (0, 0), clips: [])"), (64, 64)).is_err());
    }

    #[test]
    fn once_ends_on_the_last_cell_and_loops_come_back() {
        let lib = library("fx_crit", 4);
        let s = &lib.sheets["fx_crit"];
        let at = |p| s.cell(p).index() - 10;
        assert_eq!(
            [0.0, 0.3, 0.99, 1.0].map(|k| at(Play::Once(k))),
            [0, 1, 3, 3]
        );
        assert_eq!([0.05, 0.35, 0.45].map(|t| at(Play::Loop(t))), [0, 3, 0]);
    }

    #[test]
    fn a_missing_sheet_leaves_the_stand_in() {
        let lib = library("fx_crit", 1);
        let mut s = stage(&lib);
        let far = Vec3::X * 5.0;
        assert!(!s.face("fx_bleed", Play::Loop(0.0), far, (1.0, 0.0), [1.0; 3]));
        assert!(s.face("fx_crit", Play::Loop(0.0), far, (1.0, 0.0), [1.0; 3]));
        assert_eq!(drawn(s).len(), 1);
    }

    #[test]
    fn plates_face_the_eye_and_far_ones_come_first() {
        let lib = library("fx_crit", 1);
        let mut s = stage(&lib);
        for x in [3.0, 9.0, 0.3] {
            s.face(
                "fx_crit",
                Play::Once(0.0),
                Vec3::X * x,
                (1.0, 0.0),
                [1.0; 3],
            );
        }
        let d = drawn(s);
        assert_eq!(d.len(), 2, "눈앞의 것은 그리지 않는다");
        assert!(d[0].1.w_axis.x > d[1].1.w_axis.x);
        // 판의 앞(+Z)이 눈 쪽(-X)
        assert!(d[0].1.z_axis.truncate().normalize().dot(-Vec3::X) > 0.99);
    }

    /// 화면 그림의 네 모서리가 화면의 네 모서리와 맞는다 — 고개를 기울여도.
    #[test]
    fn a_screen_picture_covers_the_view_exactly() {
        let lib = library("fx_rage", 1);
        for (roll, viewport) in [(0.0, (1280, 720)), (0.3, (800, 900))] {
            let cam = Camera3d {
                yaw: 0.7,
                pitch: -0.4,
                viewport,
                ..Camera3d::default()
            };
            let (right, up, _) = crate::render::tilted(&cam, roll);
            let mut s = Stage::new(&lib, cam.pos, right, up);
            assert!(s.screen("fx_rage", Play::Once(0.0), &cam, [1.0; 3]));
            let m = drawn(s)[0].1;
            let vp = crate::render::tilted_view_proj(&cam, roll);
            for (x, y) in [(-0.5, -0.5), (0.5, 0.5)] {
                let p = vp.project_point3(m.transform_point3(Vec3::new(x, y, 0.0)));
                assert!(
                    (p.x - x * 2.0).abs() < 1e-3 && (p.y - y * 2.0).abs() < 1e-3,
                    "{p}"
                );
                assert!((0.0..1.0).contains(&p.z), "가까운 면에 잘리지 않는다");
            }
        }
    }

    #[test]
    fn lines_cover_the_whole_length() {
        let lib = library("fx_fence", 1);
        let mut s = stage(&lib);
        let (a, b) = (Vec3::new(5.0, -4.0, 0.0), Vec3::new(5.0, 4.0, 0.0));
        s.line("fx_fence", Play::Loop(0.0), (a, b), (0.8, true), [1.0; 3]);
        let d = drawn(s);
        assert_eq!(d.len(), 10);
        let total: f32 = d.iter().map(|p| p.1.x_axis.length()).sum();
        assert!((total - 8.0).abs() < 1e-3);
        for p in &d {
            assert!(p.1.determinant() > 0.0, "뒤집히지 않는다");
        }
    }

    /// 이름이 어긋나면 그림을 넣어도 조용히 안 나온다.
    #[test]
    fn every_name_is_drawn_and_every_drawn_name_is_listed() {
        let mut used: Vec<&str> = include_str!("render.rs")
            .split('"')
            .filter(|s| s.starts_with("fx_"))
            .collect();
        used.sort_unstable();
        used.dedup();
        let mut names = NAMES.to_vec();
        names.sort_unstable();
        assert_eq!(used, names);
    }

    #[test]
    fn clear_pixels_take_the_picture_colour() {
        let mut px = vec![200, 100, 50, 255, 0, 0, 0, 0];
        fill_clear(&mut px);
        assert_eq!(px, [200, 100, 50, 255, 200, 100, 50, 0]);
    }
}
