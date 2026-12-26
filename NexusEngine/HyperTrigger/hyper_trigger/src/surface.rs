//! 표면 텍스처 — 상자 지형과 맵 지형에 입히는 그림.
//!
//! | | |
//! |---|---|
//! | 고르기 | 명세 `BlockSpec::texture` (맵에서는 블록·지형 겹의 `"texture"`) 에 이름. 빈 문자열이면 단색 |
//! | 내장 | [`BUILTIN`] — 파일 없이 코드가 그린다. **무채색**이라 블록 색이 그대로 살고, 평균 밝기를 맞춰([`Surface::gain`]) 입혀도 어두워지지 않는다 |
//! | 그림 파일 | 프로젝트 `assets/textures/<이름>.png` — 내장과 이름이 같으면 파일이 이긴다. 색이 있는 그림은 블록 색을 흰색으로 |
//! | 붙이기 | 월드 좌표에 맞춰 되풀이한다 ([`uv`]) — 크기가 다른 상자도 무늬 크기가 같고 이웃 상자와 이어진다 |
//!
//! 무늬는 모두 상하좌우로 이어진다(시험이 지킨다). 같은 이름이면 늘 같은 그림이다.

use std::path::{Path, PathBuf};

use nexus_assets::Image;
use nexus_core::Vec3;

/// 내장 텍스처 — (이름, 한 장이 덮는 길이 m, 설명). 설명은 생성 프롬프트에 그대로 들어간다.
pub const BUILTIN: [(&str, f32, &str); 12] = [
    ("brick", 2.0, "벽돌 벽"),
    ("concrete", 4.0, "콘크리트 판 — 벽·바닥"),
    ("metal", 2.0, "나사 박힌 금속판 — 벽·기계"),
    ("tread", 1.0, "미끄럼 방지 철판 — 바닥·다리"),
    ("wood", 2.0, "나무 널 — 상자·바닥"),
    ("stone", 2.0, "돌을 쌓은 벽·돌길"),
    ("tile", 2.0, "네모 타일 — 실내 바닥"),
    ("hazard", 2.0, "경고 빗금 — 위험한 가장자리, 노란 블록에"),
    ("rock", 6.0, "바위 절벽"),
    ("sand", 4.0, "모래 물결"),
    ("dirt", 4.0, "흙과 자갈"),
    ("grass", 4.0, "풀밭"),
];

/// 프로젝트의 그림 폴더.
pub const DIR: &str = "assets/textures";
/// 파일 그림의 한 장이 덮는 길이 (m).
const FILE_TILE: f32 = 2.0;
/// 내장 그림 한 변 (px).
const SIZE: u32 = 512;
/// 파일 그림 한 변 상한 (px) — 저사양 메모리.
const MAX_SIDE: u32 = 2048;

/// 올릴 준비가 된 그림.
#[derive(Clone, Debug)]
pub struct Surface {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// 선형 색에 곱하는 배율 — 무늬 때문에 어두워진 만큼 되돌린다.
    pub gain: f32,
}

/// 한 장이 덮는 길이 (m).
#[must_use]
pub fn tile_m(name: &str) -> f32 {
    BUILTIN
        .iter()
        .find(|b| b.0 == name)
        .map_or(FILE_TILE, |b| b.1)
}

/// 월드 좌표에 맞춘 UV. `u`·`v` 는 면의 가로·세로 방향(세로는 위가 +).
#[must_use]
pub fn uv(name: &str, pos: Vec3, u: Vec3, v: Vec3) -> [f32; 2] {
    let t = tile_m(name);
    [pos.dot(u) / t, -pos.dot(v) / t]
}

/// 그림이 있는 파일 — 이름이 바르고 파일이 있을 때만.
#[must_use]
pub fn file(project: &Path, name: &str) -> Option<PathBuf> {
    let path = project.join(DIR).join(format!("{name}.png"));
    (crate::spec::model_name_ok(name) && !name.is_empty() && path.is_file()).then_some(path)
}

/// 프로젝트가 가진 그림 이름들.
#[must_use]
pub fn project_names(project: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(project.join(DIR)) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.strip_suffix(".png").map(str::to_owned)
        })
        .filter(|n| crate::spec::model_name_ok(n))
        .collect();
    names.sort();
    names
}

/// 그림을 읽거나 그린다.
///
/// # Errors
/// 파일을 읽지 못하거나, 그런 이름이 없으면.
pub fn load(project: &Path, name: &str) -> Result<Surface, String> {
    if let Some(path) = file(project, name) {
        let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let img = Image::decode_png(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        if img.width() > MAX_SIDE || img.height() > MAX_SIDE {
            return Err(format!(
                "{}: {}x{} — 한 변 {MAX_SIDE}px 까지",
                path.display(),
                img.width(),
                img.height()
            ));
        }
        return Ok(Surface {
            width: img.width(),
            height: img.height(),
            rgba: img.pixels().to_vec(),
            gain: 1.0,
        });
    }
    draw(name).ok_or_else(|| format!("텍스처 {name:?} 없음 — {DIR}/{name}.png"))
}

/// 내장 무늬를 그린다.
fn draw(name: &str) -> Option<Surface> {
    let f: fn(f32, f32) -> f32 = match name {
        "brick" => brick,
        "concrete" => concrete,
        "metal" => metal,
        "tread" => tread,
        "wood" => wood,
        "stone" => stone,
        "tile" => tile,
        "hazard" => hazard,
        "rock" => rock,
        "sand" => sand,
        "dirt" => dirt,
        "grass" => grass,
        _ => return None,
    };
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    let mut sum = 0.0;
    for y in 0..SIZE {
        for x in 0..SIZE {
            let at = |i: u32| (i as f32 + 0.5) / SIZE as f32;
            let v = f(at(x), at(y)).clamp(0.0, 1.0);
            sum += v.powf(2.2);
            let b = (v * 255.0).round() as u8;
            rgba.extend_from_slice(&[b, b, b, 255]);
        }
    }
    let mean = sum / (SIZE * SIZE) as f32;
    Some(Surface {
        width: SIZE,
        height: SIZE,
        rgba,
        gain: (1.0 / mean.max(0.05)).min(2.5),
    })
}

// ── 무늬 재료 — 모두 0..1 에서 되풀이된다 ──

fn rand(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1)
        ^ (y as u32).wrapping_mul(0x85EB_CA77)
        ^ seed.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// 값 잡음 — 가로 `nx`·세로 `ny` 칸.
fn noise(u: f32, v: f32, (nx, ny): (i32, i32), seed: u32) -> f32 {
    let (x, y) = (u * nx as f32, v * ny as f32);
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (smooth(0.0, 1.0, x - ix), smooth(0.0, 1.0, y - iy));
    let at = |dx: i32, dy: i32| {
        rand(
            (ix as i32 + dx).rem_euclid(nx),
            (iy as i32 + dy).rem_euclid(ny),
            seed,
        )
    };
    let top = at(0, 0) + (at(1, 0) - at(0, 0)) * fx;
    let bottom = at(0, 1) + (at(1, 1) - at(0, 1)) * fx;
    top + (bottom - top) * fy
}

/// 겹친 잡음 (0..1, 가운데 0.5).
fn fbm(u: f32, v: f32, n: i32, seed: u32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    for k in 0..4 {
        sum += noise(u, v, (n << k, n << k), seed + k as u32) * amp;
        amp *= 0.5;
    }
    sum / 0.9375
}

/// 보로노이 — (칸 경계까지의 대략 거리(칸 단위), 칸 난수).
fn cells(u: f32, v: f32, n: i32, seed: u32) -> (f32, f32) {
    let (x, y) = (u * n as f32, v * n as f32);
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let (mut d1, mut d2, mut id) = (9.0f32, 9.0f32, 0.0);
    for dy in -1..=1 {
        for dx in -1..=1 {
            let (cx, cy) = (ix + dx, iy + dy);
            let (wx, wy) = (cx.rem_euclid(n), cy.rem_euclid(n));
            let px = cx as f32 + 0.15 + 0.7 * rand(wx, wy, seed);
            let py = cy as f32 + 0.15 + 0.7 * rand(wx, wy, seed + 1);
            let d = (x - px).hypot(y - py);
            if d < d1 {
                (d2, d1) = (d1, d);
                id = rand(wx, wy, seed + 2);
            } else if d < d2 {
                d2 = d;
            }
        }
    }
    (d2 - d1, id)
}

/// 잉크 선 — 거리 `d` 가 `w` 안이면 어둡다.
fn ink(d: f32, w: f32, dark: f32) -> f32 {
    dark + (1.0 - dark) * smooth(w * 0.6, w * 1.4, d)
}

/// 되풀이하는 칸의 (번호, 가장자리까지 거리 — 칸 단위).
fn cell(x: f32) -> (i32, f32) {
    let f = x - x.floor();
    (x.floor() as i32, f.min(1.0 - f))
}

/// 가끔만 나타나는 갈라진 금.
fn cracks(u: f32, v: f32, n: i32, seed: u32) -> f32 {
    let (wu, wv) = (
        u + 0.03 * (fbm(u, v, 6, seed + 9) - 0.5),
        v + 0.03 * (fbm(u, v, 6, seed + 19) - 0.5),
    );
    let (d, _) = cells(wu, wv, n, seed);
    let on = smooth(0.52, 0.62, noise(u, v, (n, n), seed + 5));
    1.0 - (1.0 - ink(d, 0.025, 0.45)) * on
}

fn brick(u: f32, v: f32) -> f32 {
    let wob = 0.004 * (noise(u, v, (24, 24), 1) - 0.5);
    let row = (v + wob) * 8.0;
    let (ry, dy) = cell(row);
    let shift = if ry.rem_euclid(2) == 0 { 0.0 } else { 0.5 };
    let (rx, dx) = cell((u + wob) * 4.0 + shift);
    let d = (dx * 0.5).min(dy * 0.25); // m
    let shade = 0.78 + 0.2 * rand(rx.rem_euclid(4), ry.rem_euclid(8), 3);
    let rough = 0.92 + 0.14 * fbm(u, v, 12, 4);
    shade * rough * ink(d, 0.013, 0.4)
}

fn concrete(u: f32, v: f32) -> f32 {
    let (_, dx) = cell(u * 2.0);
    let (_, dy) = cell(v * 2.0);
    let seam = ink(dx.min(dy) * 2.0, 0.012, 0.5);
    // 거푸집 구멍 — 판마다 넷
    let hole = {
        let (hx, hy) = ((dx - 0.2).abs() * 2.0, (dy - 0.2).abs() * 2.0);
        ink(hx.hypot(hy), 0.035, 0.55)
    };
    let stain = 0.84 + 0.2 * smooth(0.3, 0.7, fbm(u, v, 4, 11));
    let grain = 0.95 + 0.08 * noise(u, v, (128, 128), 12);
    stain * grain * seam * hole * cracks(u, v, 4, 13)
}

fn metal(u: f32, v: f32) -> f32 {
    let (ix, dx) = cell(u * 2.0);
    let (iy, dy) = cell(v * 2.0);
    let edge = dx.min(dy); // m (판 1m)
    let seam = ink(edge, 0.012, 0.35);
    // 모서리 안쪽의 밝은 테
    let rim = 1.0 + 0.1 * (1.0 - smooth(0.0, 0.012, (edge - 0.03).abs()));
    let rivet = {
        let r = (dx - 0.08).hypot(dy - 0.08);
        ink((r - 0.022).abs(), 0.006, 0.4)
    };
    let brushed = 0.93 + 0.1 * noise(u, v, (6, 180), 21);
    let shade = 0.84 + 0.1 * rand(ix.rem_euclid(2), iy.rem_euclid(2), 22);
    let scratch = {
        let s = noise(u, v, (3, 90), 23);
        1.0 - 0.18 * smooth(0.88, 0.95, s) * smooth(0.45, 0.6, noise(u, v, (7, 9), 24))
    };
    shade * brushed * seam * rim * rivet * scratch
}

fn tread(u: f32, v: f32) -> f32 {
    // 엇갈려 기운 마름모 돌기
    let (ix, _) = cell(u * 8.0);
    let (iy, _) = cell(v * 8.0);
    let (fx, fy) = ((u * 8.0).fract() - 0.5, (v * 8.0).fract() - 0.5);
    let s = if (ix + iy).rem_euclid(2) == 0 {
        1.0
    } else {
        -1.0
    };
    let k = std::f32::consts::FRAC_1_SQRT_2;
    let (a, b) = ((fx + s * fy) * k, (fy - s * fx) * k);
    let r = (a / 0.42).powi(2) + (b / 0.13).powi(2);
    let bump = 1.0 - smooth(0.7, 0.95, r);
    let line = ink((r - 1.0).abs(), 0.28, 0.5);
    (0.76 + 0.22 * bump) * line * (0.94 + 0.08 * fbm(u, v, 8, 31))
}

fn wood(u: f32, v: f32) -> f32 {
    let (iy, dy) = cell(v * 8.0);
    let row = iy.rem_euclid(8);
    let (_, dx) = cell(u + rand(row, 0, 41));
    let gap = ink((dy * 0.25).min(dx * 2.0), 0.009, 0.32);
    let shade = 0.78 + 0.18 * rand(row, 1, 42);
    // 결 — 가로로 길게 늘인 잡음의 등고선
    let warp = noise(u, v, (4, 24), 43 + row as u32) * 3.0 + v * 40.0;
    let grain = 1.0 - 0.2 * (1.0 - smooth(0.0, 0.22, (warp.fract() - 0.5).abs()));
    let nail = ink((dx * 2.0 - 0.05).hypot(dy * 0.25 - 0.06), 0.013, 0.4);
    shade * grain * gap * nail * (0.95 + 0.08 * noise(u, v, (16, 128), 44))
}

fn stone(u: f32, v: f32) -> f32 {
    let (wu, wv) = (
        u + 0.02 * (noise(u, v, (16, 16), 51) - 0.5),
        v + 0.02 * (noise(u, v, (16, 16), 52) - 0.5),
    );
    let (d, id) = cells(wu, wv, 6, 53);
    let round = 0.88 + 0.12 * smooth(0.05, 0.4, d);
    (0.72 + 0.26 * id) * round * ink(d, 0.075, 0.33) * (0.9 + 0.16 * fbm(u, v, 14, 54))
}

fn tile(u: f32, v: f32) -> f32 {
    let (ix, dx) = cell(u * 4.0);
    let (iy, dy) = cell(v * 4.0);
    let d = dx.min(dy) * 0.5;
    let shade = 0.88 + 0.1 * rand(ix.rem_euclid(4), iy.rem_euclid(4), 61);
    let shine = 1.0 + 0.06 * (1.0 - smooth(0.0, 0.01, (d - 0.03).abs()));
    shade * shine * ink(d, 0.01, 0.42) * (0.95 + 0.08 * fbm(u, v, 6, 62))
}

fn hazard(u: f32, v: f32) -> f32 {
    let s = ((u + v) * 4.0).fract();
    let band = smooth(0.0, 0.012, s) * (1.0 - smooth(0.5, 0.512, s));
    let worn = smooth(0.62, 0.72, fbm(u, v, 10, 71));
    let dark = 0.2 + 0.4 * worn;
    dark + (0.96 - 0.12 * worn - dark) * band
}

fn rock(u: f32, v: f32) -> f32 {
    let (wu, wv) = (
        u + 0.09 * (fbm(u, v, 4, 81) - 0.5),
        v + 0.09 * (fbm(u, v, 4, 86) - 0.5),
    );
    let (d, id) = cells(wu, wv, 5, 82);
    // 층리 — 가로 켜
    let layer = noise(u, v + 0.05 * (fbm(u, v, 3, 87) - 0.5), (3, 26), 83);
    let (d2, _) = cells(wu, wv, 13, 84);
    (0.74 + 0.16 * id)
        * (0.86 + 0.2 * smooth(0.35, 0.65, layer))
        * ink(d, 0.04, 0.42)
        * (1.0 - 0.3 * (1.0 - ink(d2, 0.05, 0.3)))
}

fn sand(u: f32, v: f32) -> f32 {
    let w = v * 14.0 + 1.6 * (fbm(u, v, 3, 91) - 0.5) * 2.0;
    let t = w - w.floor();
    let ripple = 1.0 - 0.17 * (1.0 - smooth(0.0, 0.16, t.min(1.0 - t)));
    let fade = smooth(0.3, 0.6, noise(u, v, (4, 4), 92));
    (1.0 - (1.0 - ripple) * fade)
        * (0.9 + 0.1 * fbm(u, v, 5, 93))
        * (1.0 - 0.12 * smooth(0.86, 0.94, noise(u, v, (150, 150), 94)))
}

fn dirt(u: f32, v: f32) -> f32 {
    let (d, id) = cells(u, v, 22, 101);
    // 자갈은 몇 칸에만
    let pebble = if id > 0.8 {
        let body = smooth(0.18, 0.3, d);
        ink((d - 0.22).abs(), 0.07, 0.5) * (1.0 + 0.1 * body)
    } else {
        1.0
    };
    (0.76 + 0.24 * fbm(u, v, 5, 102)) * pebble * (0.94 + 0.1 * noise(u, v, (90, 90), 103))
}

fn grass(u: f32, v: f32) -> f32 {
    // 짧은 붓 자국 — 칸마다 세로 한 획
    let mut out: f32 = 0.82 + 0.16 * fbm(u, v, 5, 111);
    for (n, seed) in [(26, 112), (19, 115)] {
        let (x, y) = (u * n as f32, v * n as f32);
        let (ix, iy) = (x.floor() as i32, y.floor() as i32);
        let (cx, cy) = (ix.rem_euclid(n), iy.rem_euclid(n));
        if rand(cx, cy, seed) < 0.55 {
            let lean = (rand(cx, cy, seed + 1) - 0.5) * 0.5;
            let fy = y - iy as f32;
            let at = 0.5 + lean * (0.5 - fy);
            let width = 0.1 * smooth(0.1, 0.8, fy) * (1.0 - smooth(0.85, 0.95, fy));
            let d = (x - ix as f32 - at).abs();
            out *= 1.0 - 0.4 * (1.0 - smooth(width * 0.5, width + 0.04, d));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 이음매가 보이지 않는다 — 반대쪽 가장자리끼리의 차이가 안쪽 이웃끼리의 차이와 비슷하다.
    #[test]
    fn every_builtin_surface_tiles_and_has_detail() {
        for (name, tile, _) in BUILTIN {
            let s = draw(name).unwrap_or_else(|| panic!("{name} 을 그릴 수 없음"));
            assert!(
                tile > 0.0 && s.gain >= 1.0 && s.gain <= 2.5,
                "{name} {}",
                s.gain
            );
            let n = s.width as usize;
            let px = |x: usize, y: usize| f32::from(s.rgba[(y * n + x) * 4]);
            let diff = |a: &dyn Fn(usize) -> (f32, f32)| {
                (0..n).map(|i| (a(i).0 - a(i).1).abs()).sum::<f32>() / n as f32
            };
            let column = |x: usize| diff(&|i| (px(x, i), px((x + 1) % n, i)));
            let row = |y: usize| diff(&|i| (px(i, y), px(i, (y + 1) % n)));
            let worst = |f: &dyn Fn(usize) -> f32| (0..n - 1).map(f).fold(0.0, f32::max);
            assert!(
                column(n - 1) <= worst(&column) * 1.1 + 1.0,
                "{name} 좌우 이음매"
            );
            assert!(row(n - 1) <= worst(&row) * 1.1 + 1.0, "{name} 상하 이음매");
            let (lo, hi) = s
                .rgba
                .chunks(4)
                .fold((255, 0), |(a, b), p| (p[0].min(a), p[0].max(b)));
            assert!(hi - lo > 40, "{name} 무늬가 흐림 {lo}..{hi}");
        }
    }

    #[test]
    fn project_pictures_win_and_missing_names_are_errors() {
        let dir = std::env::temp_dir().join(format!("ht-surface-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(DIR)).unwrap();
        assert!(load(&dir, "brick").unwrap().gain > 1.0);
        assert!(load(&dir, "nothing").is_err());
        assert!(load(&dir, "../brick").is_err());
        std::fs::write(dir.join(DIR).join("brick.png"), b"not a png").unwrap();
        // 내장으로 조용히 넘어가지 않는다 — 고친 그림이 깨진 것을 알 수 있게
        assert!(load(&dir, "brick").is_err());
        assert_eq!(project_names(&dir), ["brick"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// `HT_DUMP=폴더` — 내장 그림을 PGM 으로 (눈으로 확인용).
    #[test]
    #[ignore = "그림을 파일로 쓴다"]
    fn dump_builtin_surfaces() {
        let dir = PathBuf::from(std::env::var_os("HT_DUMP").expect("HT_DUMP"));
        for (name, _, _) in BUILTIN {
            let s = draw(name).unwrap();
            let mut out = format!("P5 {} {} 255\n", s.width, s.height).into_bytes();
            out.extend(s.rgba.chunks(4).map(|p| p[0]));
            std::fs::write(dir.join(format!("{name}.pgm")), out).unwrap();
        }
    }
}
