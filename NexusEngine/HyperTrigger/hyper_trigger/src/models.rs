//! 3D 모델 — WorldCanvas 가 만든 `.glb` 를 적의 겉모습과 1인칭 총으로 쓴다.
//!
//! | | |
//! |---|---|
//! | 위치 | 프로젝트 `assets/models/<이름>.glb` 가 먼저, 없으면 엔진 모델 폴더(`HT_MODELS`, 아니면 실행 파일 위쪽의 `assets/models` — 저장소에서는 WorldCanvas `models` 정션). 명세 `EnemySpec::model`·`WeaponSpec::model` 이 이름을 적는다. 둘 다 없으면 상자로 그리고 한 번 알린다 |
//! | 총 | 모델 공간 +X 가 총구 쪽, 원점이 손잡이. 총구 끝(`LoadedModel::tip`)은 정점에서 찾는다 — 궤적·섬광이 거기서 나간다 |
//! | 읽기 | `nexus_assets::Model::from_glb` (WorldEditor 와 같은 로더) — 그림을 올리고 메쉬를 올린 뒤 뼈대만 남긴다 |
//! | 크기 | 명세의 키(`height`)에 맞춰 늘이거나 줄인다. 판정은 여전히 상자다(겉모습만 바뀐다) |
//! | 애니메이션 | GPU 스키닝 — 적마다 그 시각의 관절 행렬을 프레임 관절 묶음에 이어 붙인다 ([`choose_clip`]) |
//!
//! 올리기는 GPU 일이라 **프레임 바깥**(`render` 의 그리기 전)에서 한다. 같은 이름은 한 번만 올린다.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use nexus_assets::Model;
use nexus_core::{Mat4, Quat, Vec3};
use nexus_render::{MeshDesc, MeshId, Renderer, TextureId};

use crate::sim::Side;

/// 올라간 모델 하나.
#[derive(Debug)]
pub struct LoadedModel {
    pub mesh: MeshId,
    /// 전신 모델의 비치는 모습 — 「허수아비」 의 미끼.
    pub ghost: Option<MeshId>,
    /// 뼈대·애니메이션만 남은 모델 (그림·정점은 GPU 에 있다).
    skeleton: Model,
    /// 묶기 자세의 키와 발바닥 높이 (모델 공간, m).
    height: f32,
    min_z: f32,
    /// 모델 공간에서 +X 로 가장 먼 끝 (총이면 총구).
    tip: Vec3,
    /// 묶기 자세의 경계 (모델 공간).
    min: Vec3,
    max: Vec3,
}

impl LoadedModel {
    /// 키 `height` 로 세웠을 때 몸의 반폭 (m) — 판정 상자용. 팔을 벌린 묶기 자세라 조금 줄인다.
    #[must_use]
    pub fn half_width(&self, height: f32) -> f32 {
        let scale = self.scale_for(height);
        let size = self.max - self.min;
        (size.x + size.y) * 0.25 * 0.8 * scale
    }

    /// 머리(거미는 포탑)가 시작되는 높이 — 키의 비율.
    #[must_use]
    pub fn head_from(&self) -> Option<f32> {
        let node = ["head", "turret"]
            .into_iter()
            .find_map(|n| self.skeleton.node(n, None, 0.0))?;
        (self.height > 1e-4).then(|| (node.w_axis.z - self.min_z) / self.height)
    }

    /// `feet` 에 `yaw` 로 키 `height` 로 세웠을 때의 월드 경계 (돌린 네 모서리를 감싼 축 정렬 상자).
    #[must_use]
    pub fn world_bounds(&self, feet: Vec3, yaw: f32, height: f32) -> (Vec3, Vec3) {
        let m = self.transform(feet, yaw, height);
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = Vec3::splat(f32::NEG_INFINITY);
        for i in 0..8 {
            let c = Vec3::new(
                if i & 1 == 0 { self.min.x } else { self.max.x },
                if i & 2 == 0 { self.min.y } else { self.max.y },
                if i & 4 == 0 { self.min.z } else { self.max.z },
            );
            let p = m.transform_point3(c);
            lo = lo.min(p);
            hi = hi.max(p);
        }
        (lo, hi)
    }

    fn scale_for(&self, height: f32) -> f32 {
        if self.height > 1e-4 {
            height / self.height
        } else {
            1.0
        }
    }

    /// 모델의 원래 키 (m).
    #[must_use]
    pub fn height(&self) -> f32 {
        self.height
    }

    /// 모델 공간의 가장 높은 곳 (m) — 총이면 손잡이 위 조준경·가늠자 높이.
    #[must_use]
    pub fn top(&self) -> f32 {
        self.max.z
    }

    /// 모델 공간의 +X 끝 — 총구.
    #[must_use]
    pub fn tip(&self) -> Vec3 {
        self.tip
    }

    /// 발밑 `feet` 에서 `yaw` 를 보고, 키가 `height` m 가 되게 선 변환.
    #[must_use]
    pub fn transform(&self, feet: Vec3, yaw: f32, height: f32) -> Mat4 {
        let scale = self.scale_for(height);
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

    /// 이름 붙은 노드(소켓·뼈)의 모델 공간 행렬 — 클립 장면 (총의 펌프·볼트를 따라 움직인다).
    #[must_use]
    pub fn node(&self, name: &str, clip: Option<&str>, time: f32) -> Option<Mat4> {
        self.skeleton.node(name, clip, time)
    }

    /// 두 마디 IK 를 얹은 관절 행렬 (`nexus_assets::Model::pose_ik`).
    #[must_use]
    pub fn pose_ik(
        &self,
        clip: Option<&str>,
        time: f32,
        chains: &[nexus_assets::IkChain<'_>],
    ) -> Vec<Mat4> {
        self.skeleton.pose_ik(clip, time, chains)
    }

    /// 클립이 이 노드(뼈)를 움직이는가.
    #[must_use]
    pub fn clip_moves(&self, clip: &str, node: &str) -> bool {
        self.skeleton.clip_moves(clip, node)
    }

    /// 노드 이름 → 관절 번호 (`pose` 결과 안).
    #[must_use]
    pub fn joint_index(&self, node: &str) -> Option<usize> {
        self.skeleton.joint_index(node)
    }

    /// 클립 길이 — 없는 이름이면 `None`.
    #[must_use]
    pub fn clip_duration(&self, name: &str) -> Option<f32> {
        self.skeleton.clip_duration(name)
    }
}

/// 애니메이션을 고르는 데 필요한 적의 상태 (월드 시간, 초).
#[derive(Clone, Copy, Debug)]
pub struct AnimInput<'a> {
    pub now: f32,
    pub moving: bool,
    pub shot_at: f32,
    pub hit_at: f32,
    pub died_at: Option<f32>,
    /// 적마다 대기·걷기 위상을 어긋나게 (모두 똑같이 움직이지 않게).
    pub phase: f32,
    /// 플레이어를 처음 알아본 시각 — 발견 동작.
    pub alerted_at: f32,
    /// 탄창 교체가 끝나는 시각 — 그 전이면 재장전 동작.
    pub reload_until: f32,
    /// 플레이어를 쫓는 중 (알아봤고 걷는 중) — 달리기 동작.
    pub chasing: bool,
    /// 옆걸음 — 몸 기준 왼쪽 1, 오른쪽 -1, 안 하면 0.
    pub strafe: f32,
    /// 보스전의 틀이 시키는 클립과 흐른 시간 (`sim/bosses.rs`).
    pub act: Option<(&'a str, f32)>,
    /// 갈고리에 끌려오는 중 · 기절한 중.
    pub dragged: bool,
    pub stunned: bool,
    /// 밀려나기 시작한 때 · 해킹당한 때.
    pub knocked_at: Option<f32>,
    pub hacked_at: Option<f32>,
    /// 마지막으로 맞은 쪽과, 앞에서 맞아 쓰러졌는가.
    pub hit_side: Side,
    pub fell_back: bool,
}

/// 지금 재생할 `(클립, 시각)`. `duration` 은 그 이름의 클립 길이(없으면 `None`).
///
/// 우선순위: 사망(마지막 자세에서 멈춤) → 보스의 공격 → 끌려옴 · 밀려남 · 기절 · 해킹 → 피격(맞은 쪽) → 발견 → 탄창 교체 → 옆걸음(총을 겨눈 채라 쏘는 중에도) → 공격 → 쫓기(run, 없으면 charge) → 걷기 → 대기. 없는 클립은 건너뛴다 —
/// 사망 클립이 없으면 대기의 첫 자세로 멈춘다.
#[must_use]
pub fn choose_clip<'a>(
    duration: &dyn Fn(&str) -> Option<f32>,
    a: AnimInput<'a>,
) -> (Option<&'a str>, f32) {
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
        let name = if a.fell_back && duration("die_back").is_some() {
            "die_back"
        } else {
            "die"
        };
        return match duration(name) {
            Some(d) => (Some(name), (a.now - died).clamp(0.0, d)),
            None => (duration("idle").map(|_| "idle"), 0.0),
        };
    }
    // 끝까지 갔으면 마지막 자세로 기다린다
    if let Some((name, t)) = a.act
        && let Some(d) = duration(name)
    {
        return (Some(name), t.min(d));
    }
    let reloading = || {
        let d = duration("reload")?;
        let left = a.reload_until - a.now;
        (left > 0.0).then_some((
            Some("reload"),
            (d * (1.0 - left / crate::sim::ENEMY_RELOAD)).clamp(0.0, d),
        ))
    };
    // 제 뜻대로 움직이지 못하는 동안
    let helpless = || {
        let begun = |name: &'static str, at: Option<f32>| at.and_then(|at| once(name, at));
        let held = |name: &'static str, on: bool| on.then(|| looped(name)).flatten();
        held("dragged", a.dragged)
            .or_else(|| begun("knockback", a.knocked_at))
            .or_else(|| held("stunned", a.stunned))
            .or_else(|| begun("hacked", a.hacked_at))
    };
    let hit = match a.hit_side {
        Side::Left => "hit_left",
        Side::Right => "hit_right",
        Side::Back => "hit_back",
        Side::Front => "hit",
    };
    let hit = if duration(hit).is_some() { hit } else { "hit" };
    helpless()
        .or_else(|| once(hit, a.hit_at))
        .or_else(|| once("alert", a.alerted_at))
        .or_else(reloading)
        .or_else(|| {
            if !a.moving || a.strafe == 0.0 {
                return None;
            }
            looped(if a.strafe > 0.0 {
                "strafe_left"
            } else {
                "strafe_right"
            })
        })
        .or_else(|| once("attack", a.shot_at))
        .or_else(|| {
            if a.moving && a.chasing {
                looped("run").or_else(|| looped("charge"))
            } else {
                None
            }
        })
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
        let file = format!("{name}.glb");
        let own = project.join("assets").join("models").join(&file);
        let path = if own.is_file() {
            own
        } else {
            engine_models_dir().map_or(own, |dir| dir.join(&file))
        };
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

    /// 전용 모델을 올린다 — 파일이 아직 없으면 말없이 넘어가고, 그리는 쪽이 임시 모습을 쓴다.
    pub fn ensure_own(
        &mut self,
        renderer: &mut dyn Renderer,
        project: &Path,
        name: &str,
    ) -> Option<String> {
        if self.models.contains_key(name) {
            return None;
        }
        if or_stand_in(project, name, "").is_empty() {
            self.models.insert(name.to_owned(), None);
            return None;
        }
        self.ensure(renderer, project, name)
    }

    #[must_use]
    pub fn get(&self, name: &str) -> Option<&LoadedModel> {
        self.models.get(name).and_then(Option::as_ref)
    }

    /// 이름들 가운데 올라가 있는 첫째.
    #[must_use]
    pub fn first(&self, names: &[&str]) -> Option<&LoadedModel> {
        names.iter().find_map(|n| self.get(n))
    }
}

/// `name` 의 파일이 있으면 그 이름, 없으면 대신 쓸 것.
#[must_use]
pub fn or_stand_in<'a>(project: &Path, name: &'a str, stand_in: &'a str) -> &'a str {
    let file = format!("{name}.glb");
    let own = project.join("assets").join("models").join(&file);
    let there = !name.is_empty()
        && (own.is_file() || engine_models_dir().is_some_and(|d| d.join(&file).is_file()));
    if there { name } else { stand_in }
}

/// 생성 요청에 적는 소품 모델 이름들 — 엔진 모델 폴더의 `.glb` 중 캐릭터·무기·바닥 타일이 아닌 것.
#[must_use]
pub fn prop_catalog() -> Vec<String> {
    const NOT_PROPS: [&str; 19] = [
        "gadget_",
        "event_",
        "support_",
        "companion_",
        "module_",
        "node_",
        "nest_",
        "item_",
        "beast_",
        "fps_",
        "grapple_",
        "projectile_",
        "bot_",
        "weapon_",
        "starter_",
        "tile_",
        "case",
        "alliance_",
        "hero_",
    ];
    let Some(dir) = engine_models_dir() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.strip_suffix(".glb").map(str::to_owned)
        })
        .filter(|n| crate::spec::model_name_ok(n) && !NOT_PROPS.iter().any(|p| n.starts_with(p)))
        .filter(|n| !n.ends_with("_ground") && !n.ends_with("_path"))
        .collect();
    names.sort();
    names
}

/// 엔진 모델 폴더 — `HT_MODELS`, 아니면 실행 파일에서 위로 올라가며 처음 만나는 `assets/models`,
/// 아니면 빌드한 저장소의 것.
fn engine_models_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("HT_MODELS") {
        return Some(PathBuf::from(dir));
    }
    let exe = std::env::current_exe().ok();
    exe.iter()
        .flat_map(|p| p.ancestors())
        .map(|p| p.join("assets").join("models"))
        .find(|p| p.is_dir())
        .or_else(|| {
            let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/models");
            repo.is_dir().then_some(repo)
        })
}

/// +X 로 가장 먼 정점들의 가운데 (끝에서 1cm 안).
fn far_tip(vertices: &[nexus_render::MeshVertex]) -> Vec3 {
    let max_x = vertices
        .iter()
        .map(|v| v.pos[0])
        .fold(f32::NEG_INFINITY, f32::max);
    if !max_x.is_finite() {
        return Vec3::ZERO;
    }
    let (sum, n) = vertices
        .iter()
        .filter(|v| v.pos[0] >= max_x - 0.01)
        .fold((Vec3::ZERO, 0.0), |(s, n), v| {
            (s + Vec3::from(v.pos), n + 1.0)
        });
    Vec3::new(max_x, sum.y / n, sum.z / n)
}

fn upload(renderer: &mut dyn Renderer, path: &Path) -> Result<LoadedModel, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let mut model = Model::from_glb(&bytes).map_err(|e| e.to_string())?;
    let label = path.display().to_string();
    let mut textures: Vec<TextureId> = Vec::with_capacity(model.images.len());
    for (i, image) in model.images.iter().enumerate() {
        let name = format!("{label}#{i}");
        // 도트로 표시한 그림(`.canvas` 기본)만 픽셀 그대로, 나머지는 멀리서 자글거리지 않게
        let id = if model.pixel_images.get(i) == Some(&true) {
            renderer.load_texture(&image.desc(&name))
        } else {
            renderer.load_smooth_texture(&image.desc(&name))
        };
        textures.push(id.map_err(|e| e.to_string())?);
    }
    let mut parts = model.mesh_parts(&textures);
    let file_name = path.file_name().unwrap_or_default().to_string_lossy();
    // 조준경 렌즈·유리 — 재질 이름에 `lens`·`glass` 가 들어가면 비쳐 보이게 (정조준 때 렌즈 너머가 보이도록)
    for (part, src) in parts.iter_mut().zip(&model.parts) {
        let name = src.name.to_ascii_lowercase();
        // 탄·도구의 빛나는 부분은 그 색으로 물든다 (`DrawMesh::dye`)
        let shot = file_name.starts_with("projectile_");
        let dyes = shot || file_name.starts_with("gadget_") || file_name.starts_with("support_");
        if name.contains("glow") && dyes {
            part.dyed = true;
            // 에너지 껍질은 비쳐서 안쪽 알맹이가 보인다
            if shot && name.contains("shell") {
                part.alpha = nexus_render::MeshAlpha::Blend { order: 1 };
                part.color[3] = 0.45;
            }
        }
        if name.contains("lens") || name.contains("glass") {
            part.alpha = nexus_render::MeshAlpha::Blend { order: 1 };
            part.color[3] = part.color[3].min(0.22);
        }
    }
    let mesh = renderer
        .load_mesh(&MeshDesc {
            label: &label,
            vertices: &model.vertices,
            indices: &model.indices,
            parts: &parts,
        })
        .map_err(|e| e.to_string())?;
    let ghost = if file_name.starts_with("hero_") {
        for part in &mut parts {
            part.texture = TextureId::WHITE;
            part.color = [0.35, 0.85, 1.0, 0.4];
            part.shade = [0.1, 0.4, 0.75];
            part.alpha = nexus_render::MeshAlpha::Blend { order: 1 };
            part.outline = None;
        }
        let desc = MeshDesc {
            label: "ghost",
            vertices: &model.vertices,
            indices: &model.indices,
            parts: &parts,
        };
        Some(renderer.load_mesh(&desc).map_err(|e| e.to_string())?)
    } else {
        None
    };
    let (height, min_z) = (model.height(), model.min.z);
    let tip = far_tip(&model.vertices);
    let (min, max) = (model.min, model.max);
    // 뼈대만 남긴다 — 그림·정점은 GPU 에 있다
    model.images.clear();
    model.vertices.clear();
    model.indices.clear();
    Ok(LoadedModel {
        mesh,
        ghost,
        skeleton: model,
        height,
        min_z,
        tip,
        min,
        max,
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

    fn input() -> AnimInput<'static> {
        AnimInput {
            now: 10.0,
            moving: false,
            shot_at: f32::NEG_INFINITY,
            hit_at: f32::NEG_INFINITY,
            died_at: None,
            phase: 0.0,
            alerted_at: f32::NEG_INFINITY,
            reload_until: f32::NEG_INFINITY,
            chasing: false,
            strafe: 0.0,
            act: None,
            dragged: false,
            stunned: false,
            knocked_at: None,
            hacked_at: None,
            hit_side: Side::Front,
            fell_back: false,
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
        // 보스의 공격은 맞아도 끊기지 않는다. 모델에 없는 클립이면 하던 대로
        let act = |name| AnimInput {
            act: Some((name, 99.0)),
            ..hurt
        };
        let (clip, t) = choose_clip(&clips, act("walk"));
        assert_eq!((clip, Some(t)), (Some("walk"), clips("walk")));
        assert_eq!(choose_clip(&clips, act("없는것")).0, Some("hit"));
        // 공격이 끝나면 다시 걷기
        let later = AnimInput {
            now: 11.0,
            ..shooting
        };
        assert_eq!(choose_clip(&clips, later).0, Some("walk"));
    }

    /// 새 클립은 모델에 있을 때만 — 없으면 하던 대로.
    #[test]
    fn new_enemy_clips_play_only_when_the_model_has_them() {
        let all = |_: &str| Some(1.0);
        let hurt = AnimInput {
            hit_at: 9.9,
            ..input()
        };
        let cases = [
            (
                AnimInput {
                    dragged: true,
                    ..hurt
                },
                "dragged",
            ),
            (
                AnimInput {
                    knocked_at: Some(9.9),
                    ..hurt
                },
                "knockback",
            ),
            (
                AnimInput {
                    stunned: true,
                    ..hurt
                },
                "stunned",
            ),
            (
                AnimInput {
                    hacked_at: Some(9.9),
                    ..hurt
                },
                "hacked",
            ),
            (
                AnimInput {
                    hit_side: Side::Left,
                    ..hurt
                },
                "hit_left",
            ),
            (
                AnimInput {
                    hit_side: Side::Right,
                    ..hurt
                },
                "hit_right",
            ),
            (
                AnimInput {
                    hit_side: Side::Back,
                    ..hurt
                },
                "hit_back",
            ),
        ];
        for (a, name) in cases {
            assert_eq!(choose_clip(&all, a).0, Some(name));
            assert_eq!(choose_clip(&clips, a).0, Some("hit"), "{name}");
        }
        let dead = AnimInput {
            died_at: Some(9.0),
            fell_back: true,
            ..input()
        };
        assert_eq!(choose_clip(&all, dead).0, Some("die_back"));
        assert_eq!(choose_clip(&clips, dead).0, Some("die"));
    }

    #[test]
    fn enemies_alert_reload_and_run_when_chasing() {
        let more = |n: &str| match n {
            "alert" => Some(0.6),
            "reload" => Some(1.5),
            "run" => Some(0.6),
            other => clips(other),
        };
        let spotted = AnimInput {
            alerted_at: 9.8,
            ..input()
        };
        assert_eq!(choose_clip(&more, spotted).0, Some("alert"));
        let reloading = AnimInput {
            reload_until: 10.5,
            ..input()
        };
        let (clip, t) = choose_clip(&more, reloading);
        assert_eq!(clip, Some("reload"));
        assert!((t - 1.0).abs() < 1e-4, "1.5초 중 남은 0.5초 → 1.0: {t}");
        let chase = AnimInput {
            moving: true,
            chasing: true,
            ..input()
        };
        assert_eq!(choose_clip(&more, chase).0, Some("run"));
        let heavy = |n: &str| {
            if n == "run" {
                None
            } else if n == "charge" {
                Some(0.8)
            } else {
                more(n)
            }
        };
        assert_eq!(choose_clip(&heavy, chase).0, Some("charge"));
        assert_eq!(choose_clip(&clips, chase).0, Some("walk"), "없으면 걷기");
        // 옆걸음 — 쏘는 중에도 발이 미끄러지지 않게 옆걸음 클립
        let side = |n: &str| match n {
            "strafe_left" | "strafe_right" => Some(0.8),
            other => more(other),
        };
        let mut a = AnimInput {
            strafe: 1.0,
            shot_at: 9.9,
            ..chase
        };
        assert_eq!(choose_clip(&side, a).0, Some("strafe_left"));
        a.strafe = -1.0;
        assert_eq!(choose_clip(&side, a).0, Some("strafe_right"));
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
    fn the_worldcanvas_bots_and_guns_load() {
        // 저장소의 WorldCanvas 결과물이 있을 때만 — 없는 머신에서는 건너뛴다
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../WorldCanvas/models");
        for bot in [
            "bot_training",
            "bot_trooper",
            "bot_heavy",
            "bot_assassin",
            "bot_shield",
            "bot_sniper",
            "bot_boss_spider",
            "bot_boss_titan",
            "beast_gnawer",
            "beast_brute",
        ] {
            let Ok(bytes) = std::fs::read(dir.join(format!("{bot}.glb"))) else {
                eprintln!("건너뜀 — {bot} 없음");
                return;
            };
            let model = Model::from_glb(&bytes).expect("glb");
            assert!(model.joint_count() > 0, "{bot}: 스킨 모델");
            assert!(
                (0.8..3.0).contains(&model.height()),
                "{bot}: {}",
                model.height()
            );
            for clip in ["idle", "walk", "attack", "hit", "die"] {
                assert!(model.clip_duration(clip).is_some(), "{bot}: {clip}");
            }
        }
        for (gun, len) in [
            ("weapon_pistol", 0.23),
            ("weapon_smg", 0.54),
            ("weapon_assault_rifle", 0.78),
            ("weapon_shotgun", 0.88),
            ("weapon_sniper_rifle", 1.12),
            ("weapon_grenade_launcher", 0.78),
            ("weapon_rocket_launcher", 0.85),
            ("weapon_plasma_rifle", 0.78),
        ] {
            let Ok(bytes) = std::fs::read(dir.join(format!("{gun}.glb"))) else {
                eprintln!("건너뜀 — {gun} 없음");
                return;
            };
            let model = Model::from_glb(&bytes).expect("glb");
            let tip = far_tip(&model.vertices);
            // 총구는 앞(+X)에, 길이는 설명과 비슷하게, 높이는 손잡이 근처
            assert!(tip.x > 0.05, "{gun}: {tip}");
            let length = tip.x - model.min.x;
            assert!((length - len).abs() < len * 0.3, "{gun}: 길이 {length}");
            assert!(tip.z.abs() < 0.15, "{gun}: {tip}");
        }
    }

    #[test]
    fn the_worldcanvas_projectiles_fly_forward_from_their_centre() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../WorldCanvas/models");
        for name in [
            "projectile_grenade",
            "projectile_rocket",
            "projectile_plasma",
        ] {
            let Ok(bytes) = std::fs::read(dir.join(format!("{name}.glb"))) else {
                eprintln!("건너뜀 — {name} 없음");
                return;
            };
            let model = Model::from_glb(&bytes).expect("glb");
            let middle = (model.min + model.max) * 0.5;
            assert!(middle.length() < 0.03, "{name}: 원점이 한가운데 {middle}");
            let trail = model.node("trail", None, 0.0).expect("trail").w_axis;
            assert!(trail.x < -0.05, "{name}: 꼬리는 뒤에 {trail}");
            assert!(
                model
                    .parts
                    .iter()
                    .any(|p| p.name.contains("glow") && p.unlit),
                "{name}: 빛나는 부분"
            );
        }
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

    /// 3인칭 전신 — 대기·걷기가 있고, 걸음 길이가 그리는 쪽의 값과 맞는다(발이 미끄러지지 않게).
    #[test]
    fn the_player_body_walks_without_sliding() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../../WorldCanvas/models/{}.glb",
            crate::render::PLAYER_BODY
        ));
        let Ok(bytes) = std::fs::read(path) else {
            eprintln!("건너뜀 — 전신 모델 없음");
            return;
        };
        let model = Model::from_glb(&bytes).expect("glb");
        assert!(model.clip_duration("idle").is_some());
        let d = model.clip_duration("walk").expect("walk");
        let foot = |i: i32| {
            model
                .node("foot_l", Some("walk"), d * i as f32 / 64.0)
                .expect("foot_l")
                .w_axis
        };
        // 땅을 딛고 있는 발이 뒤로 밀리는 거리 = 그동안 몸이 나아가는 거리
        let (lo, hi) = (0..64).fold((f32::MAX, f32::MIN), |(l, h), i| {
            (l.min(foot(i).x), h.max(foot(i).x))
        });
        let stride = (hi - lo) * 2.0;
        println!("걸음 {stride} m / {d} 초, 키 {}", model.height());
        let used = crate::render::BODY_STRIDE;
        assert!(
            (stride - used).abs() < 0.15,
            "잰 값 {stride}, 쓰는 값 {used}"
        );
    }
}
