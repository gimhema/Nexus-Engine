//! 3D 모델 — WorldCanvas 가 만든 `.glb` 를 적의 겉모습으로 쓴다.
//!
//! | | |
//! |---|---|
//! | 위치 | 프로젝트 `assets/models/<이름>.glb` — 명세 `EnemySpec::model` 이 이름을 적는다. 없으면 상자로 그리고 한 번 알린다 |
//! | 읽기 | `nexus_assets::Model::from_glb` (WorldEditor 와 같은 로더) — 그림을 올리고 메쉬를 올린 뒤 뼈대만 남긴다 |
//! | 크기 | 명세의 키(`height`)에 맞춰 늘이거나 줄인다. 판정은 여전히 상자다(겉모습만 바뀐다) |
//! | 애니메이션 | GPU 스키닝 — 적마다 그 시각의 관절 행렬을 프레임 관절 묶음에 이어 붙인다 ([`choose_clip`]) |
//!
//! 올리기는 GPU 일이라 **프레임 바깥**(`render` 의 그리기 전)에서 한다. 같은 이름은 한 번만 올린다.

use std::collections::HashMap;
use std::path::Path;

use nexus_assets::Model;
use nexus_core::{Mat4, Quat, Vec3};
use nexus_render::{MeshDesc, MeshId, Renderer, TextureId};

/// 올라간 모델 하나.
#[derive(Debug)]
pub struct LoadedModel {
    pub mesh: MeshId,
    /// 뼈대·애니메이션만 남은 모델 (그림·정점은 GPU 에 있다).
    skeleton: Model,
    /// 묶기 자세의 키와 발바닥 높이 (모델 공간, m).
    height: f32,
    min_z: f32,
}

impl LoadedModel {
    /// 발밑 `feet` 에서 `yaw` 를 보고, 키가 `height` m 가 되게 선 변환.
    #[must_use]
    pub fn transform(&self, feet: Vec3, yaw: f32, height: f32) -> Mat4 {
        let scale = if self.height > 1e-4 {
            height / self.height
        } else {
            1.0
        };
        Mat4::from_scale_rotation_translation(
            Vec3::splat(scale),
            Quat::from_rotation_z(yaw),
            feet - Vec3::Z * (self.min_z * scale),
        )
    }

    /// 클립 이름·시각의 관절 행렬 (스킨이 없으면 빈 목록).
    #[must_use]
    pub fn pose(&self, clip: Option<&str>, time: f32) -> Vec<Mat4> {
        self.skeleton.pose(clip, time)
    }

    #[must_use]
    pub fn skinned(&self) -> bool {
        self.skeleton.joint_count() > 0
    }

    /// 클립 길이 — 없는 이름이면 `None`.
    #[must_use]
    pub fn clip_duration(&self, name: &str) -> Option<f32> {
        self.skeleton.clip_duration(name)
    }
}

/// 애니메이션을 고르는 데 필요한 적의 상태 (월드 시간, 초).
#[derive(Clone, Copy, Debug)]
pub struct AnimInput {
    pub now: f32,
    pub moving: bool,
    pub shot_at: f32,
    pub hit_at: f32,
    pub died_at: Option<f32>,
    /// 적마다 대기·걷기 위상을 어긋나게 (모두 똑같이 움직이지 않게).
    pub phase: f32,
}

/// 지금 재생할 `(클립, 시각)`. `duration` 은 그 이름의 클립 길이(없으면 `None`).
///
/// 우선순위: 사망(마지막 자세에서 멈춤) → 피격 → 공격 → 걷기 → 대기. 없는 클립은 건너뛴다 —
/// 사망 클립이 없으면 대기의 첫 자세로 멈춘다.
#[must_use]
pub fn choose_clip(
    duration: &dyn Fn(&str) -> Option<f32>,
    a: AnimInput,
) -> (Option<&'static str>, f32) {
    let once = |name: &'static str, since: f32| -> Option<(Option<&'static str>, f32)> {
        let d = duration(name)?;
        let t = a.now - since;
        (t >= 0.0 && t < d).then_some((Some(name), t))
    };
    let looped = |name: &'static str| -> Option<(Option<&'static str>, f32)> {
        let d = duration(name)?.max(1e-3);
        Some((Some(name), (a.now + a.phase).rem_euclid(d)))
    };
    if let Some(died) = a.died_at {
        return match duration("die") {
            Some(d) => (Some("die"), (a.now - died).clamp(0.0, d)),
            None => (duration("idle").map(|_| "idle"), 0.0),
        };
    }
    once("hit", a.hit_at)
        .or_else(|| once("attack", a.shot_at))
        .or_else(|| if a.moving { looped("walk") } else { None })
        .or_else(|| looped("idle"))
        .unwrap_or((None, 0.0))
}

/// 모델 이름 → 올라간 모델. 못 읽은 이름도 기억해 다시 시도하지 않는다.
#[derive(Debug, Default)]
pub struct ModelLibrary {
    models: HashMap<String, Option<LoadedModel>>,
}

impl ModelLibrary {
    /// 이름의 모델을 (처음이면) 읽어 올린다. 실패했으면 그 이유를 한 번만 돌려준다.
    pub fn ensure(
        &mut self,
        renderer: &mut dyn Renderer,
        project: &Path,
        name: &str,
    ) -> Option<String> {
        if name.is_empty() || self.models.contains_key(name) {
            return None;
        }
        let path = project
            .join("assets")
            .join("models")
            .join(format!("{name}.glb"));
        let result = upload(renderer, &path);
        let note = result.as_ref().err().map(|e| {
            format!(
                "모델 {name} 을 읽지 못해 상자로 그림 — {} ({e})",
                path.display()
            )
        });
        self.models.insert(name.to_owned(), result.ok());
        note
    }

    #[must_use]
    pub fn get(&self, name: &str) -> Option<&LoadedModel> {
        self.models.get(name).and_then(Option::as_ref)
    }
}

fn upload(renderer: &mut dyn Renderer, path: &Path) -> Result<LoadedModel, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let mut model = Model::from_glb(&bytes).map_err(|e| e.to_string())?;
    let label = path.display().to_string();
    let mut textures: Vec<TextureId> = Vec::with_capacity(model.images.len());
    for (i, image) in model.images.iter().enumerate() {
        let name = format!("{label}#{i}");
        textures.push(
            renderer
                .load_texture(&image.desc(&name))
                .map_err(|e| e.to_string())?,
        );
    }
    let parts = model.mesh_parts(&textures);
    let mesh = renderer
        .load_mesh(&MeshDesc {
            label: &label,
            vertices: &model.vertices,
            indices: &model.indices,
            parts: &parts,
        })
        .map_err(|e| e.to_string())?;
    let (height, min_z) = (model.height(), model.min.z);
    // 뼈대만 남긴다 — 그림·정점은 GPU 에 있다
    model.images.clear();
    model.vertices.clear();
    model.indices.clear();
    Ok(LoadedModel {
        mesh,
        skeleton: model,
        height,
        min_z,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clips(name: &str) -> Option<f32> {
        match name {
            "idle" => Some(2.0),
            "walk" => Some(1.0),
            "attack" => Some(0.5),
            "hit" => Some(0.3),
            "die" => Some(1.2),
            _ => None,
        }
    }

    fn input() -> AnimInput {
        AnimInput {
            now: 10.0,
            moving: false,
            shot_at: f32::NEG_INFINITY,
            hit_at: f32::NEG_INFINITY,
            died_at: None,
            phase: 0.0,
        }
    }

    #[test]
    fn the_clip_follows_the_enemy_state_in_priority_order() {
        assert_eq!(choose_clip(&clips, input()).0, Some("idle"));
        let walking = AnimInput {
            moving: true,
            ..input()
        };
        assert_eq!(choose_clip(&clips, walking).0, Some("walk"));
        let shooting = AnimInput {
            shot_at: 9.8,
            ..walking
        };
        let (clip, t) = choose_clip(&clips, shooting);
        assert_eq!(clip, Some("attack"));
        assert!((t - 0.2).abs() < 1e-4, "{t}");
        let hurt = AnimInput {
            hit_at: 9.9,
            ..shooting
        };
        assert_eq!(choose_clip(&clips, hurt).0, Some("hit"));
        // 공격이 끝나면 다시 걷기
        let later = AnimInput {
            now: 11.0,
            ..shooting
        };
        assert_eq!(choose_clip(&clips, later).0, Some("walk"));
    }

    #[test]
    fn death_holds_the_last_pose_and_falls_back_without_a_die_clip() {
        let dead = AnimInput {
            died_at: Some(5.0),
            ..input()
        };
        assert_eq!(choose_clip(&clips, dead), (Some("die"), 1.2));
        let no_die = |n: &str| if n == "die" { None } else { clips(n) };
        assert_eq!(choose_clip(&no_die, dead), (Some("idle"), 0.0));
        let nothing = |_: &str| None;
        assert_eq!(choose_clip(&nothing, input()), (None, 0.0));
    }

    #[test]
    fn the_worldcanvas_dragonkin_loads_with_its_clips() {
        // 저장소의 WorldCanvas 결과물이 있을 때만 — 없는 머신에서는 건너뛴다
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../WorldCanvas/models/starter_dragonkin.glb");
        let Ok(bytes) = std::fs::read(&path) else {
            eprintln!("건너뜀 — {} 없음", path.display());
            return;
        };
        let model = Model::from_glb(&bytes).expect("glb");
        assert!(model.joint_count() > 0, "스킨 모델");
        assert!(model.height() > 0.5);
        for clip in ["idle", "walk", "die"] {
            assert!(
                model.clip_duration(clip).is_some(),
                "{clip}: {:?}",
                model.animations
            );
        }
        eprintln!(
            "용인 클립: {:?}, 키 {:.2}",
            model.animations,
            model.height()
        );
    }
}
