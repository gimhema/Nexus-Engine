//! 원근 3D 카메라 — 1인칭(FPS)·자유 관찰 시점.
//!
//! [`crate::Camera2d`](정사영·스프라이트 시점)와 **나란히** 있는 별도 타입이다. 하나로 합치지 않는다 —
//! 정사영 카메라의 성질(거리가 화면에 영향 없음, 픽셀 격자 스냅)은 원근에서 성립하지 않는다.
//!
//! 좌표계는 엔진 전체와 같다: **미터, Z-up, 오른손**. `yaw` 는 위에서 볼 때 `+X` 에서 반시계(라디안),
//! `pitch` 는 수평에서 위로 올려다보는 각도다. 깊이는 wgpu 규약대로 NDC `0..1`.

use glam::{Mat4, Vec2, Vec3};

/// 원근 카메라.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera3d {
    /// 눈 위치 (m).
    pub pos: Vec3,
    /// 수평 방향 (라디안, `0 = +X`, 반시계가 +).
    pub yaw: f32,
    /// 위아래 (라디안, 위가 +). [`MAX_PITCH`](Self::MAX_PITCH) 로 잘린다.
    pub pitch: f32,
    /// 세로 시야각 (라디안).
    pub fov_y: f32,
    pub near: f32,
    pub far: f32,
    /// 뷰포트 크기 (물리 픽셀) — 가로세로비와 화면 ↔ 광선 변환에 쓴다.
    pub viewport: (u32, u32),
}

impl Default for Camera3d {
    fn default() -> Self {
        Self {
            pos: Vec3::new(0.0, 0.0, 1.7),
            yaw: 0.0,
            pitch: 0.0,
            fov_y: 70f32.to_radians(),
            near: 0.05,
            far: 800.0,
            viewport: (1280, 720),
        }
    }
}

impl Camera3d {
    /// 위아래 한계 — 정확히 90° 면 시선이 up 축과 나란해져 기저가 무너진다.
    pub const MAX_PITCH: f32 = 89f32 * (std::f32::consts::PI / 180.0);

    /// 바라보는 방향 (단위 벡터).
    #[must_use]
    pub fn forward(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        Vec3::new(cy * cp, sy * cp, sp)
    }

    /// 수평 앞 방향 (단위 벡터, z = 0) — 걷기 방향.
    #[must_use]
    pub fn flat_forward(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        Vec3::new(cy, sy, 0.0)
    }

    /// `(right, up, forward)` — 화면 오른쪽·위·안쪽. 빌보드 축으로 렌더러에 넘긴다.
    #[must_use]
    pub fn basis(&self) -> (Vec3, Vec3, Vec3) {
        let forward = self.forward();
        let right = forward.cross(Vec3::Z).normalize_or(Vec3::NEG_Y);
        let up = right.cross(forward);
        (right, up, forward)
    }

    /// 마우스 이동으로 시점을 돌린다 — `dx` 가 + 면 오른쪽, `dy` 가 + 면 아래(화면 좌표). `sensitivity` 는 픽셀당 라디안.
    pub fn look(&mut self, dx: f32, dy: f32, sensitivity: f32) {
        self.yaw = (self.yaw - dx * sensitivity).rem_euclid(std::f32::consts::TAU);
        self.pitch = (self.pitch - dy * sensitivity).clamp(-Self::MAX_PITCH, Self::MAX_PITCH);
    }

    #[must_use]
    pub fn aspect(&self) -> f32 {
        let (w, h) = self.viewport;
        if h == 0 { 1.0 } else { w as f32 / h as f32 }
    }

    #[must_use]
    pub fn view(&self) -> Mat4 {
        glam::camera::rh::view::look_to_mat4(self.pos, self.forward(), Vec3::Z)
    }

    #[must_use]
    pub fn projection(&self) -> Mat4 {
        glam::camera::rh::proj::directx::perspective(self.fov_y, self.aspect(), self.near, self.far)
    }

    /// 월드 → 클립 행렬.
    #[must_use]
    pub fn view_proj(&self) -> Mat4 {
        self.projection() * self.view()
    }

    /// 화면 픽셀(좌상단 원점) → 눈에서 나가는 광선 방향 (단위 벡터).
    #[must_use]
    pub fn screen_ray(&self, px: Vec2) -> Vec3 {
        let (w, h) = self.viewport;
        let ndc = Vec2::new(
            px.x / w.max(1) as f32 * 2.0 - 1.0,
            1.0 - px.y / h.max(1) as f32 * 2.0,
        );
        let half_h = (self.fov_y * 0.5).tan();
        let (right, up, forward) = self.basis();
        (forward + right * ndc.x * half_h * self.aspect() + up * ndc.y * half_h).normalize()
    }

    /// 월드 점 → 화면 픽셀. 카메라 뒤면 `None`.
    #[must_use]
    pub fn world_to_screen(&self, p: Vec3) -> Option<Vec2> {
        let clip = self.view_proj() * p.extend(1.0);
        if clip.w <= 1e-5 {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        let (w, h) = self.viewport;
        Some(Vec2::new(
            (ndc.x + 1.0) * 0.5 * w as f32,
            (1.0 - ndc.y) * 0.5 * h as f32,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-4
    }

    #[test]
    fn yaw_zero_looks_down_plus_x_and_turns_counter_clockwise() {
        let mut cam = Camera3d::default();
        assert!(close(cam.forward(), Vec3::X));
        cam.yaw = std::f32::consts::FRAC_PI_2;
        assert!(close(cam.forward(), Vec3::Y));
    }

    #[test]
    fn the_basis_is_right_handed_with_z_up() {
        let cam = Camera3d {
            yaw: 0.7,
            pitch: 0.4,
            ..Camera3d::default()
        };
        let (right, up, forward) = cam.basis();
        assert!(
            close(right.cross(up), -forward),
            "오른손: right × up 은 화면 밖(뒤)"
        );
        assert!(up.z > 0.0);
        assert!(right.z.abs() < 1e-5, "오른쪽은 늘 수평");
    }

    #[test]
    fn pitch_is_clamped_short_of_straight_up() {
        let mut cam = Camera3d::default();
        cam.look(0.0, -100_000.0, 0.01);
        assert!((cam.pitch - Camera3d::MAX_PITCH).abs() < 1e-6);
        let (right, ..) = cam.basis();
        assert!(right.is_finite());
    }

    #[test]
    fn moving_the_mouse_right_turns_right() {
        let mut cam = Camera3d::default();
        cam.look(10.0, 0.0, 0.01);
        assert!(
            cam.forward().y < 0.0,
            "오른쪽 = 위에서 볼 때 시계 방향 = -Y 쪽"
        );
    }

    #[test]
    fn a_point_ahead_projects_to_the_center_with_depth_in_zero_to_one() {
        let cam = Camera3d::default();
        let p = cam.pos + Vec3::X * 10.0;
        let screen = cam.world_to_screen(p).unwrap();
        assert!((screen - Vec2::new(640.0, 360.0)).length() < 0.01);
        let clip = cam.view_proj() * p.extend(1.0);
        let depth = clip.z / clip.w;
        assert!((0.0..1.0).contains(&depth));
        assert!(
            cam.world_to_screen(cam.pos - Vec3::X * 10.0).is_none(),
            "뒤는 화면에 없다"
        );
    }

    #[test]
    fn screen_ray_and_world_to_screen_agree() {
        let cam = Camera3d {
            yaw: 1.1,
            pitch: -0.3,
            ..Camera3d::default()
        };
        for px in [Vec2::new(100.0, 50.0), Vec2::new(900.0, 600.0)] {
            let ray = cam.screen_ray(px);
            let back = cam.world_to_screen(cam.pos + ray * 7.0).unwrap();
            assert!((back - px).length() < 0.05, "{px} → {back}");
        }
    }
}
