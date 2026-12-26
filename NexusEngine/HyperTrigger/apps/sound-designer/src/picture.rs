//! 파형과 스펙트로그램을 그림으로.

use std::path::Path;

use nexus_sound::{Clip, spectrogram};

/// RGBA 그림.
#[derive(Clone, Debug)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

/// 밝기 → 색 (어두운 남색 → 자주 → 주황 → 흰색).
fn heat(v: f32) -> [u8; 4] {
    const STOPS: [[f32; 3]; 5] = [
        [14.0, 16.0, 26.0],
        [58.0, 34.0, 104.0],
        [186.0, 54.0, 96.0],
        [248.0, 152.0, 62.0],
        [255.0, 248.0, 214.0],
    ];
    let x = v.clamp(0.0, 1.0) * 4.0;
    let i = (x as usize).min(3);
    let f = x - i as f32;
    let c = |k: usize| (STOPS[i][k] + (STOPS[i + 1][k] - STOPS[i][k]) * f) as u8;
    [c(0), c(1), c(2), 255]
}

impl Picture {
    /// 위는 파형, 아래는 스펙트로그램. `seconds` 는 가로 전체가 나타내는 시간.
    #[must_use]
    pub fn of(clip: &Clip, seconds: f32, width: usize, wave: usize, spectrum: usize) -> Self {
        let height = wave + spectrum;
        let mut rgba = Vec::with_capacity(width * height * 4);
        let x = clip.mono();
        let per = seconds * clip.rate as f32 / width as f32;
        let spans: Vec<(f32, f32)> = (0..width)
            .map(|c| {
                let a = (c as f32 * per) as usize;
                let b = ((c + 1) as f32 * per) as usize;
                x.get(a.min(x.len())..b.max(a + 1).min(x.len()))
                    .unwrap_or(&[])
                    .iter()
                    .fold((0.0, 0.0), |(lo, hi), v| (v.min(lo), v.max(hi)))
            })
            .collect();
        for row in 0..wave {
            let y = 1.0 - (row as f32 + 0.5) / wave as f32 * 2.0;
            for &(lo, hi) in &spans {
                let on = y <= hi.max(0.008) && y >= lo.min(-0.008);
                rgba.extend_from_slice(if on {
                    &[104, 214, 236, 255]
                } else {
                    &[20, 23, 32, 255]
                });
            }
        }
        for v in spectrogram(clip, seconds, width, spectrum) {
            rgba.extend_from_slice(&heat(v));
        }
        Self {
            width,
            height,
            rgba,
        }
    }

    /// 아래에 이어 붙인다 (가로가 같아야 한다).
    pub fn stack(&mut self, other: &Self) {
        const GAP: usize = 6;
        self.rgba
            .extend(std::iter::repeat_n([255; 4], self.width * GAP).flatten());
        self.rgba.extend_from_slice(&other.rgba);
        self.height += GAP + other.height;
    }

    /// PNG 로 저장한다.
    ///
    /// # Errors
    /// 쓰지 못하면.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        save_png(path, self.width as u32, self.height as u32, &self.rgba)
    }
}

/// RGBA 를 PNG 로 저장한다.
///
/// # Errors
/// 쓰지 못하면.
pub fn save_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(rgba).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    nexus_sound::library::write(path, &bytes)
}
