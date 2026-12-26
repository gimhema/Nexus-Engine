//! 환경 설정 — 화면 크기·마우스 감도·조준점. 게임(명세)이 아니라 **사용자**의 것이라 사용자 설정 폴더에 둔다.
//!
//! | | |
//! |---|---|
//! | 파일 | `settings.json` — [`crate::project::config_dir`] (최근 프로젝트 목록과 같은 곳) |
//! | 고치는 중 | 설정 화면은 사본을 고친다. 「적용 및 저장」 때만 파일과 창에 반영하고, 닫으면 버린다 |
//! | 창 | 파일이 있을 때만 시작할 때 창을 바꾼다 — 한 번도 저장하지 않았으면 기본 창 그대로 |

use std::path::{Path, PathBuf};

use nexus_platform::WindowTarget;
use nexus_platform::winit::dpi::PhysicalSize;
use nexus_platform::winit::window::Fullscreen;
use serde::{Deserialize, Serialize};

const SETTINGS_FILE: &str = "settings.json";

/// 해상도 프리셋 (UI 카탈로그의 `resolution_label`).
pub const RESOLUTIONS: [(u32, u32); 5] = [
    (1280, 720),
    (1600, 900),
    (1920, 1080),
    (2560, 1440),
    (2560, 1080),
];

/// 선형이 아닌 화면 색 (`nexus-ui` 위젯의 색 형식).
pub type Rgba = (f32, f32, f32, f32);

/// 조준점 색 프리셋 — 이름은 UI 카탈로그의 `crosshair_color_name`.
pub const CROSSHAIR_COLORS: [(&str, Rgba); 5] = [
    ("네온 시안", (0.24, 0.94, 1.0, 1.0)),
    ("일렉트릭 앰버", (1.0, 0.78, 0.14, 1.0)),
    ("크림슨 레드", (1.0, 0.26, 0.30, 1.0)),
    ("라임 그린", (0.52, 1.0, 0.32, 1.0)),
    ("퓨어 화이트", (0.98, 0.98, 0.96, 1.0)),
];

const MOUSE_SENS: (f32, f32) = (0.2, 3.0);
const ADS_SENS: (f32, f32) = (0.2, 1.5);
const CROSSHAIR_GAP: (u32, u32) = (2, 12);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DisplayMode {
    #[default]
    Windowed,
    /// 테두리 없는 전체 창 — 해상도는 모니터를 따른다.
    Borderless,
    /// 전체 화면 — 고른 해상도로 모니터를 바꾼다.
    Fullscreen,
}

impl DisplayMode {
    const ALL: [Self; 3] = [Self::Windowed, Self::Borderless, Self::Fullscreen];

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Windowed => "창 모드",
            Self::Borderless => "전체 창 모드",
            Self::Fullscreen => "전체 화면",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub display_mode: DisplayMode,
    pub resolution: (u32, u32),
    /// 마우스 감도 배율과, 정조준 때 거기에 더 곱하는 배율.
    pub mouse_sens: f32,
    pub ads_sens: f32,
    /// [`CROSSHAIR_COLORS`] 번호.
    pub crosshair_color: usize,
    pub crosshair_gap: u32,
    pub crosshair_dot: bool,
    /// 효과음과 배경음악 음량 (0~1).
    pub sfx_volume: f32,
    pub music_volume: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            display_mode: DisplayMode::Windowed,
            resolution: (1600, 900), // main.rs 의 기본 창
            mouse_sens: 1.2,
            ads_sens: 0.75,
            crosshair_color: 0,
            crosshair_gap: 6,
            crosshair_dot: true,
            sfx_volume: 0.75,
            music_volume: 0.45,
        }
    }
}

/// `step` 칸 옆 (양 끝은 이어진다).
fn cycle(index: usize, step: i64, len: usize) -> usize {
    (index as i64 + step).rem_euclid(len as i64) as usize
}

fn step_sens(value: f32, delta: f32, (lo, hi): (f32, f32)) -> f32 {
    ((value + delta).clamp(lo, hi) * 100.0).round() / 100.0
}

fn ratio(value: f32, (lo, hi): (f32, f32)) -> f32 {
    ((value - lo) / (hi - lo)).clamp(0.0, 1.0)
}

impl Settings {
    /// 저장된 설정 — 없거나 깨졌으면 `None`.
    #[must_use]
    pub fn load() -> Option<Self> {
        Self::load_from(&path()?)
    }

    fn load_from(path: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(path).ok()?;
        match serde_json::from_str::<Self>(&text) {
            Ok(s) => Some(s.sanitized()),
            Err(e) => {
                eprintln!("{}: {e} — 기본 설정으로", path.display());
                None
            }
        }
    }

    /// # Errors
    /// 설정 폴더를 모르거나 쓸 수 없으면.
    pub fn save(&self) -> Result<(), String> {
        let path = path().ok_or("사용자 설정 폴더를 찾지 못함")?;
        self.save_to(&path)
    }

    fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let mut text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        text.push('\n');
        crate::project::write_atomic(path, &text)
    }

    /// 손으로 고친 파일의 범위 밖 값을 다듬는다.
    fn sanitized(mut self) -> Self {
        let base = Self::default();
        let fix = |v: f32, (lo, hi): (f32, f32), or: f32| {
            if v.is_finite() { v.clamp(lo, hi) } else { or }
        };
        self.mouse_sens = fix(self.mouse_sens, MOUSE_SENS, base.mouse_sens);
        self.ads_sens = fix(self.ads_sens, ADS_SENS, base.ads_sens);
        self.sfx_volume = fix(self.sfx_volume, (0.0, 1.0), base.sfx_volume);
        self.music_volume = fix(self.music_volume, (0.0, 1.0), base.music_volume);
        self.crosshair_gap = self.crosshair_gap.clamp(CROSSHAIR_GAP.0, CROSSHAIR_GAP.1);
        if self.crosshair_color >= CROSSHAIR_COLORS.len() {
            self.crosshair_color = base.crosshair_color;
        }
        if !RESOLUTIONS.contains(&self.resolution) {
            self.resolution = base.resolution;
        }
        self
    }

    /// 효과음·배경음악 음량.
    #[must_use]
    pub fn volumes(&self) -> (f32, f32) {
        (self.sfx_volume, self.music_volume)
    }

    pub fn cycle_display_mode(&mut self, step: i64) {
        let all = DisplayMode::ALL;
        let now = all.iter().position(|&m| m == self.display_mode);
        self.display_mode = all[cycle(now.unwrap_or(0), step, all.len())];
    }

    pub fn cycle_resolution(&mut self, step: i64) {
        let now = RESOLUTIONS.iter().position(|&r| r == self.resolution);
        self.resolution = RESOLUTIONS[cycle(now.unwrap_or(0), step, RESOLUTIONS.len())];
    }

    pub fn cycle_crosshair_color(&mut self, step: i64) {
        self.crosshair_color = cycle(self.crosshair_color, step, CROSSHAIR_COLORS.len());
    }

    pub fn step_mouse_sens(&mut self, delta: f32) {
        self.mouse_sens = step_sens(self.mouse_sens, delta, MOUSE_SENS);
    }

    pub fn step_ads_sens(&mut self, delta: f32) {
        self.ads_sens = step_sens(self.ads_sens, delta, ADS_SENS);
    }

    /// `delta` 는 비율(0..1) 단위 — 0.1 이 1px.
    pub fn step_crosshair_gap(&mut self, delta: f32) {
        let (lo, hi) = CROSSHAIR_GAP;
        let next = self.crosshair_gap as f32 + delta * (hi - lo) as f32;
        self.crosshair_gap = next.round().clamp(lo as f32, hi as f32) as u32;
    }

    #[must_use]
    pub fn mouse_ratio(&self) -> f32 {
        ratio(self.mouse_sens, MOUSE_SENS)
    }

    #[must_use]
    pub fn ads_ratio(&self) -> f32 {
        ratio(self.ads_sens, ADS_SENS)
    }

    #[must_use]
    pub fn gap_ratio(&self) -> f32 {
        let (lo, hi) = CROSSHAIR_GAP;
        ratio(self.crosshair_gap as f32, (lo as f32, hi as f32))
    }

    /// 시점 회전 배율 — 정조준할수록(`aim` 0..1) `ads_sens` 쪽으로.
    #[must_use]
    pub fn look_scale(&self, aim: f32) -> f32 {
        self.mouse_sens * (1.0 + (self.ads_sens - 1.0) * aim.clamp(0.0, 1.0))
    }

    /// 창 설정이 다른가 — 같으면 창을 건드리지 않는다(사용자가 끌어서 바꾼 크기를 지킨다).
    #[must_use]
    pub fn window_differs(&self, other: &Self) -> bool {
        self.display_mode != other.display_mode || self.resolution != other.resolution
    }

    /// 창에 반영한다. 뜻대로 안 된 것이 있으면 알릴 말을 돌려준다.
    pub fn apply_window(&self, target: &WindowTarget) -> Option<String> {
        let window = target.window();
        let (w, h) = self.resolution;
        match self.display_mode {
            DisplayMode::Windowed => {
                window.set_fullscreen(None);
                window.set_maximized(false);
                let _ = window.request_inner_size(PhysicalSize::new(w, h));
                None
            }
            DisplayMode::Borderless => {
                window.set_fullscreen(Some(Fullscreen::Borderless(None)));
                None
            }
            DisplayMode::Fullscreen => {
                let mode = window.current_monitor().and_then(|m| {
                    m.video_modes()
                        .filter(|v| v.size() == PhysicalSize::new(w, h))
                        .max_by_key(|v| (v.bit_depth(), v.refresh_rate_millihertz()))
                });
                if let Some(mode) = mode {
                    window.set_fullscreen(Some(Fullscreen::Exclusive(mode)));
                    return None;
                }
                window.set_fullscreen(Some(Fullscreen::Borderless(None)));
                Some(format!(
                    "모니터가 {w} × {h} 전체 화면을 지원하지 않아 전체 창 모드로 바꿈"
                ))
            }
        }
    }
}

fn path() -> Option<PathBuf> {
    crate::project::config_dir().map(|d| d.join(SETTINGS_FILE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_stay_in_range_and_cycles_wrap() {
        let mut s = Settings::default();
        for _ in 0..50 {
            s.step_mouse_sens(0.1);
            s.step_ads_sens(-0.05);
            s.step_crosshair_gap(0.1);
        }
        assert_eq!((s.mouse_sens, s.ads_sens, s.crosshair_gap), (3.0, 0.2, 12));
        assert_eq!(
            (s.mouse_ratio(), s.ads_ratio(), s.gap_ratio()),
            (1.0, 0.0, 1.0)
        );
        s.step_crosshair_gap(-0.1);
        assert_eq!(s.crosshair_gap, 11);

        let mut s = Settings::default();
        s.cycle_display_mode(-1);
        assert_eq!(s.display_mode, DisplayMode::Fullscreen);
        s.cycle_display_mode(1);
        assert_eq!(s.display_mode, DisplayMode::Windowed);
        s.cycle_crosshair_color(-1);
        assert_eq!(CROSSHAIR_COLORS[s.crosshair_color].0, "퓨어 화이트");
    }

    #[test]
    fn aiming_blends_toward_the_ads_sensitivity() {
        let s = Settings::default();
        assert!((s.look_scale(0.0) - 1.2).abs() < 1e-6);
        assert!((s.look_scale(1.0) - 0.9).abs() < 1e-6);
    }

    #[test]
    fn the_file_round_trips_and_bad_values_are_fixed() {
        let dir = std::env::temp_dir().join(format!("ht-settings-{}", std::process::id()));
        let file = dir.join(SETTINGS_FILE);
        let mut s = Settings::default();
        s.cycle_resolution(1);
        s.save_to(&file).unwrap();
        assert_eq!(Settings::load_from(&file), Some(s));
        std::fs::write(
            &file,
            r#"{"mouse_sens": 99, "resolution": [1, 1], "crosshair_color": 77}"#,
        )
        .unwrap();
        let fixed = Settings::load_from(&file).unwrap();
        assert_eq!(fixed.mouse_sens, 3.0);
        assert_eq!(fixed.resolution, Settings::default().resolution);
        assert_eq!(fixed.crosshair_color, 0);
        std::fs::write(&file, "{ 깨짐").unwrap();
        assert_eq!(Settings::load_from(&file), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
