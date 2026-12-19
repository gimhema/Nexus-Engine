//! 성능 — 프레임 통계, 품질 단계, 동적 해상도.
//!
//! 목표 사양(CLAUDE.md): 최소는 **내장 그래픽 1080p 60fps**, 높음은 GTX 1060 급. FPS 라 60fps 를 지킨다.
//!
//! | | |
//! |---|---|
//! | 통계 | 프레임마다 (프레임 간격, CPU 시간)을 넣고 1초마다 평균·최악·fps 를 낸다 ([`FrameStats`]) |
//! | 품질 | [`Quality::Low`] 는 내장 그래픽 기본 — 굽기 광선·격자를 줄이고 해상도를 더 내릴 수 있다. [`Quality::High`] 는 외장 |
//! | 동적 해상도 | 1초 평균이 목표(16.7ms)를 넘으면 3D 렌더 배율을 한 단계 내리고, 여유가 이어지면 올려 본다. 올린 뒤 바로 떨어지면 다음 시도를 더 오래 미룬다 — 수직 동기화(60Hz) 화면에서 오르내리기를 되풀이하지 않게 |
//!
//! 시간 소스를 모른다 — 밀리초 값만 받으므로 창 없이 시험한다.

/// 목표 프레임 시간 (ms) — 60fps.
pub const TARGET_MS: f32 = 1000.0 / 60.0;
/// 이보다 긴 프레임을 "느린 프레임" 으로 센다 — 수직 동기화가 흔들리는 정도는 봐준다.
const DROP_ABOVE_MS: f32 = TARGET_MS * 1.08;
/// 1초 중 느린 프레임이 이 비율을 넘으면 내린다 — 로딩·굽기 같은 한 번의 끊김으로는 내리지 않는다.
const DROP_SHARE: f32 = 0.25;
/// 올려 보려면 느린 프레임이 이 비율 아래여야 한다.
const CALM_SHARE: f32 = 0.05;
// 평균이 이 아래이고 느린 프레임이 거의 없으면 올려 본다.
const RAISE_BELOW_MS: f32 = TARGET_MS * 1.03;
/// 한 번에 바꾸는 배율.
const STEP: f32 = 0.1;
/// 올려 보기 전 기다리는 초 (처음 값과 상한).
const FIRST_WAIT: u32 = 4;
const MAX_WAIT: u32 = 64;

/// 품질 단계.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    /// 내장 그래픽 — 굽기를 가볍게, 해상도를 0.55 까지 내릴 수 있다.
    Low,
    /// 보급형 외장(GTX 1060 급) — 굽기를 촘촘하게, 해상도는 0.8 까지만.
    #[default]
    High,
}

impl Quality {
    /// 어댑터로 고른다 — 내장 그래픽이면 낮음. `HT_QUALITY=low|high` 가 이긴다.
    #[must_use]
    pub fn detect(integrated: bool, env: Option<&str>) -> Self {
        match env.map(str::to_ascii_lowercase).as_deref() {
            Some("low") => Self::Low,
            Some("high") => Self::High,
            _ if integrated => Self::Low,
            _ => Self::High,
        }
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Low => "낮음",
            Self::High => "높음",
        }
    }

    /// 동적 해상도의 (시작, 하한) 배율.
    #[must_use]
    pub fn scale_range(self) -> (f32, f32) {
        match self {
            Self::Low => (0.85, 0.55),
            Self::High => (1.0, 0.8),
        }
    }

    /// 굽기 — (반구 광선 수, 격자 칸 m). 내장 그래픽 기계는 CPU 도 약하다고 보고 가볍게.
    #[must_use]
    pub fn bake(self) -> (usize, f32) {
        match self {
            Self::Low => (16, 0.75),
            Self::High => (crate::bake::AO_RAYS, crate::bake::CELL),
        }
    }

    /// 굽지 않은 실시간 점광원 상한 (총구 섬광 등).
    #[must_use]
    pub fn live_lights(self) -> usize {
        match self {
            Self::Low => 4,
            Self::High => 16,
        }
    }
}

/// 1초 동안의 프레임 통계.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameStats {
    pub fps: f32,
    /// 프레임 간격 평균 (ms).
    pub avg_ms: f32,
    /// 가장 긴 프레임 (ms) — 끊김.
    pub worst_ms: f32,
    /// 앱이 한 프레임에 쓴 CPU 시간 평균 (ms, 그리기 대기 제외).
    pub cpu_ms: f32,
    /// 목표보다 느린 프레임의 비율 (0..1) — 한 번 튄 끊김과 꾸준히 느린 것을 가른다.
    pub slow_share: f32,
}

/// 프레임 시간을 모아 1초마다 통계를 낸다.
#[derive(Debug, Default)]
pub struct FrameMeter {
    elapsed: f32,
    frames: u32,
    cpu: f32,
    worst: f32,
    slow: u32,
    last: Option<FrameStats>,
}

impl FrameMeter {
    /// 한 프레임 — 1초가 차면 통계를 돌려준다.
    pub fn record(&mut self, frame_ms: f32, cpu_ms: f32) -> Option<FrameStats> {
        // 창을 옮기거나 멈췄다 온 아주 긴 프레임은 통계를 흐리지 않게 잘라 둔다
        let frame_ms = frame_ms.clamp(0.0, 250.0);
        self.elapsed += frame_ms;
        self.frames += 1;
        self.cpu += cpu_ms;
        self.worst = self.worst.max(frame_ms);
        if frame_ms > DROP_ABOVE_MS {
            self.slow += 1;
        }
        if self.elapsed < 1000.0 {
            return None;
        }
        let n = self.frames.max(1) as f32;
        let stats = FrameStats {
            fps: n * 1000.0 / self.elapsed,
            avg_ms: self.elapsed / n,
            worst_ms: self.worst,
            cpu_ms: self.cpu / n,
            slow_share: self.slow as f32 / n,
        };
        *self = Self {
            last: Some(stats),
            ..Self::default()
        };
        Some(stats)
    }

    /// 마지막으로 낸 통계.
    #[must_use]
    pub fn last(&self) -> Option<FrameStats> {
        self.last
    }
}

/// 동적 해상도 — 1초 통계마다 렌더 배율을 정한다.
#[derive(Debug)]
pub struct DynamicResolution {
    pub enabled: bool,
    scale: f32,
    min: f32,
    max: f32,
    /// 여유가 이어진 초.
    calm: u32,
    /// 올려 보기 전 기다릴 초 — 올렸다가 떨어지면 두 배.
    wait: u32,
    /// 직전 결정이 올리기였나.
    just_raised: bool,
}

impl Default for DynamicResolution {
    fn default() -> Self {
        Self::new(Quality::default())
    }
}

impl DynamicResolution {
    #[must_use]
    pub fn new(quality: Quality) -> Self {
        let (start, min) = quality.scale_range();
        Self {
            enabled: true,
            scale: start,
            min,
            max: 1.0,
            calm: 0,
            wait: FIRST_WAIT,
            just_raised: false,
        }
    }

    /// 품질이 바뀌면 범위를 다시 잡는다 (지금 배율은 새 범위 안으로).
    pub fn set_quality(&mut self, quality: Quality) {
        let (start, min) = quality.scale_range();
        self.min = min;
        self.scale = start;
        self.calm = 0;
        self.wait = FIRST_WAIT;
        self.just_raised = false;
    }

    /// 지금 배율 — 꺼져 있으면 1.
    #[must_use]
    pub fn scale(&self) -> f32 {
        if self.enabled { self.scale } else { 1.0 }
    }

    /// 1초 통계를 반영한다.
    pub fn update(&mut self, stats: &FrameStats) {
        if !self.enabled {
            return;
        }
        if stats.avg_ms > DROP_ABOVE_MS && stats.slow_share > DROP_SHARE {
            if self.just_raised {
                // 올린 것이 감당이 안 됐다 — 다음 시도는 더 늦게
                self.wait = (self.wait * 2).min(MAX_WAIT);
            }
            self.scale = (self.scale - STEP).max(self.min);
            self.calm = 0;
            self.just_raised = false;
            return;
        }
        self.just_raised = false;
        if stats.avg_ms <= RAISE_BELOW_MS && stats.slow_share < CALM_SHARE && self.scale < self.max
        {
            self.calm += 1;
            if self.calm >= self.wait {
                self.scale = (self.scale + STEP).min(self.max);
                self.calm = 0;
                self.just_raised = true;
            }
        } else {
            self.calm = 0;
        }
    }
}

/// CSV 한 줄 (`HT_PERF_LOG`) — 시각(초), fps, 평균, 최악, 느린 프레임 비율, CPU, 배율, 품질.
#[must_use]
pub fn csv_line(seconds: f32, s: &FrameStats, scale: f32, quality: Quality) -> String {
    format!(
        "{seconds:.1},{:.1},{:.2},{:.2},{:.2},{:.2},{scale:.2},{}\n",
        s.fps,
        s.avg_ms,
        s.worst_ms,
        s.slow_share,
        s.cpu_ms,
        match quality {
            Quality::Low => "low",
            Quality::High => "high",
        }
    )
}

/// CSV 머리줄.
pub const CSV_HEADER: &str = "seconds,fps,avg_ms,worst_ms,slow_share,cpu_ms,render_scale,quality\n";

#[cfg(test)]
mod tests {
    use super::*;

    fn stats(avg_ms: f32) -> FrameStats {
        FrameStats {
            fps: 1000.0 / avg_ms,
            avg_ms,
            worst_ms: avg_ms,
            cpu_ms: 1.0,
            slow_share: if avg_ms > DROP_ABOVE_MS { 1.0 } else { 0.0 },
        }
    }

    #[test]
    fn one_spike_does_not_lower_the_scale() {
        // 로딩 끊김 한 번(105ms) + 나머지 60fps — 평균은 목표를 넘지만 느린 프레임은 드물다
        let mut m = FrameMeter::default();
        let mut report = None;
        m.record(105.0, 1.0);
        for _ in 0..60 {
            report = report.or(m.record(16.6, 1.0));
        }
        let s = report.expect("1초 통계");
        assert!(s.avg_ms > DROP_ABOVE_MS, "평균은 넘는다: {}", s.avg_ms);
        let mut d = DynamicResolution::new(Quality::High);
        d.update(&s);
        assert!(
            (d.scale() - 1.0).abs() < 1e-6,
            "끊김 한 번으로는 내리지 않는다"
        );
    }

    #[test]
    fn the_meter_reports_once_a_second() {
        let mut m = FrameMeter::default();
        let mut reports = 0;
        for i in 0..120 {
            let ms = if i == 50 { 40.0 } else { 16.0 };
            if let Some(s) = m.record(ms, 2.0) {
                reports += 1;
                assert!((s.cpu_ms - 2.0).abs() < 1e-4);
                assert!(s.worst_ms >= 40.0 - 1e-4, "끊김이 보인다");
                assert!(s.fps > 55.0 && s.fps < 65.0, "{}", s.fps);
            }
        }
        assert_eq!(reports, 1);
        assert!(m.last().is_some());
    }

    #[test]
    fn quality_follows_the_adapter_unless_overridden() {
        assert_eq!(Quality::detect(true, None), Quality::Low);
        assert_eq!(Quality::detect(false, None), Quality::High);
        assert_eq!(Quality::detect(true, Some("HIGH")), Quality::High);
        assert_eq!(Quality::detect(false, Some("low")), Quality::Low);
        assert_eq!(Quality::detect(false, Some("뭐")), Quality::High);
    }

    #[test]
    fn slow_frames_lower_the_scale_down_to_the_floor() {
        let mut d = DynamicResolution::new(Quality::Low);
        for _ in 0..20 {
            d.update(&stats(30.0));
        }
        assert!((d.scale() - 0.55).abs() < 1e-4);
    }

    #[test]
    fn calm_seconds_raise_it_again_and_a_failed_raise_backs_off() {
        let mut d = DynamicResolution::new(Quality::Low);
        d.update(&stats(25.0)); // 0.85 → 0.75
        let low = d.scale();
        for _ in 0..FIRST_WAIT {
            d.update(&stats(16.7));
        }
        assert!(d.scale() > low, "여유가 이어지면 올린다");
        // 올리자마자 떨어지면 다시 내리고, 다음 시도는 두 배 기다린다
        d.update(&stats(25.0));
        assert!((d.scale() - low).abs() < 1e-4);
        for _ in 0..FIRST_WAIT {
            d.update(&stats(16.7));
        }
        assert!((d.scale() - low).abs() < 1e-4, "아직 기다린다");
        for _ in 0..FIRST_WAIT {
            d.update(&stats(16.7));
        }
        assert!(d.scale() > low);
    }

    #[test]
    fn high_quality_never_goes_below_its_floor_and_off_means_full() {
        let mut d = DynamicResolution::new(Quality::High);
        for _ in 0..10 {
            d.update(&stats(40.0));
        }
        assert!((d.scale() - 0.8).abs() < 1e-4);
        d.enabled = false;
        assert!((d.scale() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_csv_line_has_every_column() {
        let line = csv_line(3.0, &stats(16.0), 0.75, Quality::Low);
        assert_eq!(
            line.trim_end().split(',').count(),
            CSV_HEADER.trim_end().split(',').count()
        );
        assert!(line.ends_with("low\n"));
    }
}
