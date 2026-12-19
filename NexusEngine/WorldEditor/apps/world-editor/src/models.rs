//! 3D 모델 — 액터가 레벨 시점마다 시트 대신 쓰는 `.glb` (사용자 결정 2026-12-13: 3D 로 옮겨 간다).
//!
//! `display.ron` 의 액터 항목에 `models: {"Iso": (path: "assets/models/….glb")}` 를 적으면 그 시점의
//! 레벨에서는 시트 대신 이 모델을 그린다. 없는 시점은 여태처럼 시트다 — 시점이 곧 카메라 설정이고,
//! 같은 캐릭터를 2D·3D 로 나눠 보여 줄 수 있다. 횡스크롤(`Side`)은 지면 단면을 위에서 보는 카메라라 쓰지 않는다.
//!
//! # 애니메이션
//!
//! 스킨 모델은 유닛마다 [`ModelAnim`](동작 상태 + 그 상태의 시각)을 갖고, 그릴 때 그 시각의 관절 행렬을
//! 프레임 관절 묶음에 이어 붙여 `DrawMesh::joints` 로 가리킨다 (GPU 가 입힌다).
//! 동작 → 클립 이름: 대기 `pose`(기본 `"idle"`) · 걷기 `"walk"` · 공격 `"attack"` · 시전 `"cast"`(없으면 공격) ·
//! 피격 `"hit"` · 사망 `"die"`. 없는 클립은 대기로 떨어진다. 고르는 규칙은 스프라이트(`play::next_anim`)와 같다 —
//! 공격 신호면 처음부터, 공격·피격은 끝날 때까지 끊지 않고, 그 밖에는 움직이면 걷기 아니면 대기.
//! 사망 클립이 없으면 시체는 쓰러진 순간의 자세에 멈춘다.
//!
//! 그림은 시작할 때 GPU 에 한 번 올린다 — 시트와 같은 규칙. 같은 파일은 한 번만 올린다.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use nexus_assets::{AnimState, Model};
use nexus_core::{Mat4, Quat, Vec3};
use nexus_render::{MeshDesc, MeshId, Renderer, TextureId};

use crate::game_data::ModelLookFile;
use crate::level::ViewMode;
use crate::scene::ActorId;

/// 올라간 모델 하나.
#[derive(Clone, Debug)]
pub(crate) struct LoadedModel {
    pub(crate) mesh: MeshId,
    /// 모델 공간 → 그릴 크기 배율.
    scale: f32,
    /// 그려지는 키 (m) — 머리 위 표시의 기준.
    pub(crate) height: f32,
    /// 뼈대·애니메이션 (스킨 모델만). 그림·정점은 올린 뒤 비웠다.
    skin: Option<Rc<Model>>,
    /// 대기 클립 이름.
    idle: String,
}

impl LoadedModel {
    /// 발밑 `pos` 에서 `heading`(월드 방향, 라디안) 을 보고 선 변환.
    /// [`transform`](Self::transform) 에 배율을 한 번 더 곱해서 — 지형 오브젝트의 `scale`.
    pub(crate) fn transform_scaled(&self, pos: Vec3, heading: f32, scale: f32) -> Mat4 {
        Mat4::from_scale_rotation_translation(
            Vec3::splat(self.scale * scale),
            Quat::from_rotation_z(heading),
            pos,
        )
    }

    /// 가로는 `scale` 배, 세로는 그려지는 키가 `height`(m) 가 되게 늘이거나 줄여서 — 절벽 벽·계단 덩어리.
    pub(crate) fn transform_fit(&self, pos: Vec3, heading: f32, scale: f32, height: f32) -> Mat4 {
        let xy = self.scale * scale;
        let z = if self.height > 1e-4 {
            self.scale * height / self.height
        } else {
            xy
        };
        Mat4::from_scale_rotation_translation(
            Vec3::new(xy, xy, z),
            Quat::from_rotation_z(heading),
            pos,
        )
    }

    pub(crate) fn transform(&self, pos: Vec3, heading: f32) -> Mat4 {
        Mat4::from_scale_rotation_translation(
            Vec3::splat(self.scale),
            Quat::from_rotation_z(heading),
            pos,
        )
    }

    /// 이 동작의 클립 이름 — 모델에 없으면 대기(그것도 없으면 `None`, 쉬는 자세).
    fn clip(&self, state: AnimState) -> Option<&str> {
        let skin = self.skin.as_ref()?;
        let want = match state {
            AnimState::Idle => self.idle.as_str(),
            AnimState::Walk => "walk",
            AnimState::Attack => "attack",
            AnimState::Cast => {
                if skin.clip_duration("cast").is_some() {
                    "cast"
                } else {
                    "attack"
                }
            }
            AnimState::Hit => "hit",
            AnimState::Die => "die",
        };
        if skin.clip_duration(want).is_some() {
            Some(want)
        } else {
            skin.clip_duration(&self.idle).map(|_| self.idle.as_str())
        }
    }

    fn has(&self, name: &str) -> bool {
        self.skin
            .as_ref()
            .is_some_and(|s| s.clip_duration(name).is_some())
    }

    fn duration(&self, state: AnimState) -> f32 {
        self.clip(state)
            .and_then(|c| self.skin.as_ref()?.clip_duration(c))
            .unwrap_or(0.0)
    }

    /// 미리보기 자세 — 그 동작을 `time` 초에 (반복 동작은 감는다). 스킨이 없으면 빈 목록.
    pub(crate) fn pose_at(&self, state: AnimState, time: f32) -> Vec<Mat4> {
        let mut out = Vec::new();
        let anim = ModelAnim {
            state,
            time,
            frozen: false,
        };
        self.push_pose(&anim, 0.0, &mut out);
        out
    }

    /// 지금 자세의 관절 행렬을 `out` 에 이어 붙이고 그 시작 자리를 돌려준다. 스킨이 없으면 `None`.
    ///
    /// `lead` 는 마지막 tick 뒤로 지난 시간(초) — 20Hz 시뮬레이션 사이를 매끄럽게.
    pub(crate) fn push_pose(
        &self,
        anim: &ModelAnim,
        lead: f32,
        out: &mut Vec<Mat4>,
    ) -> Option<u32> {
        let skin = self.skin.as_ref()?;
        let first = u32::try_from(out.len()).ok()?;
        let clip = self.clip(anim.state);
        let mut t = anim.time + if anim.frozen { 0.0 } else { lead };
        let looping = matches!(anim.state, AnimState::Idle | AnimState::Walk);
        let d = self.duration(anim.state);
        if looping && d > 0.0 {
            t %= d;
        }
        out.extend(skin.pose(clip, t));
        Some(first)
    }
}

/// 한 tick 에 유닛에 일어난 일 — [`ModelAnim::step`] 이 동작을 고른다.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Signals {
    pub(crate) alive: bool,
    pub(crate) moving: bool,
    pub(crate) attacked: bool,
    pub(crate) hit: bool,
    pub(crate) died: bool,
    /// 스킬을 발동했다 — 시전 동작 (모델에 `cast` 가 없으면 `attack`).
    pub(crate) cast: bool,
}

/// 유닛 하나의 3D 동작 상태.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ModelAnim {
    state: AnimState,
    /// 이 상태에 들어온 뒤 지난 시간 (초).
    time: f32,
    /// 시체 — 더 진행하지 않는다.
    frozen: bool,
}

impl Default for ModelAnim {
    fn default() -> Self {
        Self {
            state: AnimState::Idle,
            time: 0.0,
            frozen: false,
        }
    }
}

impl ModelAnim {
    /// 한 tick 진행 — `play::next_anim` 과 같은 규칙.
    pub(crate) fn step(&mut self, model: &LoadedModel, s: Signals, dt: Duration) {
        let Signals {
            alive,
            moving,
            attacked,
            hit,
            died,
            cast,
        } = s;
        let go = |state: AnimState, this: &mut Self| {
            this.state = state;
            this.time = 0.0;
        };
        if !alive {
            if died && model.has("die") {
                go(AnimState::Die, self);
            }
            if self.state != AnimState::Die {
                self.frozen = true;
                return;
            }
        } else {
            self.frozen = false;
            if attacked && model.has("attack") {
                go(AnimState::Attack, self);
            } else if cast && (model.has("cast") || model.has("attack")) {
                go(AnimState::Cast, self);
            } else if hit && model.has("hit") && self.state != AnimState::Attack {
                go(AnimState::Hit, self);
            }
            let busy = matches!(
                self.state,
                AnimState::Attack | AnimState::Cast | AnimState::Hit
            ) && self.time < model.duration(self.state);
            if !busy {
                let want = if moving {
                    AnimState::Walk
                } else {
                    AnimState::Idle
                };
                if want != self.state {
                    go(want, self);
                }
            }
        }
        self.time += dt.as_secs_f32();
        // 사망은 마지막 자세에 멈춘다 (시체는 진행하지 않는다).
        if self.state == AnimState::Die {
            self.time = self.time.min(model.duration(AnimState::Die));
        }
    }

    #[cfg(test)]
    pub(crate) fn state(&self) -> AnimState {
        self.state
    }
}

/// 모델을 가진 쪽 — 액터 타입, 또는 플레이어가 고른 종족.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ModelOwner {
    Actor(ActorId),
    Race(u32),
}

/// 액터·시점별 모델.
#[derive(Debug, Default)]
pub(crate) struct ModelLibrary {
    by_owner: BTreeMap<(ModelOwner, String), LoadedModel>,
    /// 경로 → 모델 (3D 외형 파츠·장비).
    by_path: BTreeMap<String, LoadedModel>,
    failed: std::collections::BTreeSet<String>,
    textures: Vec<TextureId>,
    meshes: Vec<MeshId>,
}

/// 한 파일을 올린 결과 — 같은 파일을 쓰는 액터가 나눠 갖는다.
type Uploaded = (MeshId, f32, Option<Rc<Model>>);

impl ModelLibrary {
    /// 모델을 읽어 올린다. 실패한 모델은 경고로 남기고 건너뛴다 — 그 액터는 시트로 그려진다.
    pub(crate) fn load(
        renderer: &mut dyn Renderer,
        sources: &[(ModelOwner, String, ModelLookFile)],
        warnings: &mut Vec<String>,
    ) -> Self {
        let mut lib = Self::default();
        let mut cache: BTreeMap<String, Option<Uploaded>> = BTreeMap::new();
        for (owner, view, look) in sources {
            let loaded = match cache.get(&look.path) {
                Some(hit) => hit.clone(),
                None => {
                    let got = match lib.upload(renderer, &look.path) {
                        Ok(got) => Some(got),
                        Err(e) => {
                            warnings.push(format!(
                                "3D 모델 '{}' 을(를) 읽지 못했습니다 — {e}",
                                look.path
                            ));
                            None
                        }
                    };
                    cache.insert(look.path.clone(), got.clone());
                    got
                }
            };
            let Some((mesh, natural, skin)) = loaded else {
                continue;
            };
            let scale = if look.height > 0.0 && natural > 0.0 {
                look.height / natural
            } else {
                1.0
            };
            lib.by_owner.insert(
                (*owner, view.clone()),
                LoadedModel {
                    mesh,
                    scale,
                    height: natural * scale,
                    skin,
                    idle: look.pose.clone(),
                },
            );
        }
        lib
    }

    fn upload(&mut self, renderer: &mut dyn Renderer, path: &str) -> Result<Uploaded, String> {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let mut model = Model::from_glb(&bytes).map_err(|e| e.to_string())?;
        let mut textures = Vec::with_capacity(model.images.len());
        for (i, image) in model.images.iter().enumerate() {
            let label = format!("{path}#{i}");
            let t = renderer
                .load_texture(&image.desc(&label))
                .map_err(|e| e.to_string())?;
            textures.push(t);
        }
        self.textures.extend(&textures);
        let parts = model.mesh_parts(&textures);
        let mesh = renderer
            .load_mesh(&MeshDesc {
                label: path,
                vertices: &model.vertices,
                indices: &model.indices,
                parts: &parts,
            })
            .map_err(|e| e.to_string())?;
        self.meshes.push(mesh);
        let height = model.height();
        // 뼈대만 남긴다 — 그림·정점은 GPU 에 있다
        model.images.clear();
        model.vertices.clear();
        model.indices.clear();
        let skin = (model.joint_count() > 0).then(|| Rc::new(model));
        Ok((mesh, height, skin))
    }

    /// 이 시점에서 쓸 모델 — 종족(플레이어가 고른 것)의 모델이 먼저, 없으면 액터의 모델. 횡스크롤은 늘 없음.
    pub(crate) fn model_for(
        &self,
        actor: ActorId,
        race: Option<u32>,
        view: ViewMode,
    ) -> Option<&LoadedModel> {
        if view == ViewMode::Side {
            return None;
        }
        let view = format!("{view:?}");
        race.and_then(|r| self.by_owner.get(&(ModelOwner::Race(r), view.clone())))
            .or_else(|| self.by_owner.get(&(ModelOwner::Actor(actor), view)))
    }

    /// 경로로 올린 모델 — 3D 외형(캐릭터 만들기)의 몸·파츠와 3D 장비. 아직 없으면 `None`.
    pub(crate) fn path(&self, path: &str) -> Option<&LoadedModel> {
        self.by_path.get(path)
    }

    /// 이 경로들을 올려 둔다 (이미 올렸거나 실패한 경로는 다시 하지 않는다). 프레임 바깥에서.
    pub(crate) fn ensure<'a>(
        &mut self,
        renderer: &mut dyn Renderer,
        paths: impl IntoIterator<Item = &'a str>,
        warnings: &mut Vec<String>,
    ) {
        for path in paths {
            if self.by_path.contains_key(path) || self.failed.contains(path) {
                continue;
            }
            match self.upload(renderer, path) {
                Ok((mesh, height, skin)) => {
                    self.by_path.insert(
                        path.to_owned(),
                        LoadedModel {
                            mesh,
                            scale: 1.0,
                            height,
                            skin,
                            idle: String::from("idle"),
                        },
                    );
                }
                Err(e) => {
                    warnings.push(format!("3D 모델 '{path}' 을(를) 읽지 못했습니다 — {e}"));
                    self.failed.insert(path.to_owned());
                }
            }
        }
    }
    /// 그림을 다시 읽을 때 풀 것.
    pub(crate) fn release(self, renderer: &mut dyn Renderer) {
        for m in self.meshes {
            let _ = renderer.unload_mesh(m);
        }
        for t in self.textures {
            let _ = renderer.unload_texture(t);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(scale: f32) -> LoadedModel {
        LoadedModel {
            mesh: MeshId::from_index(0),
            scale,
            height: scale,
            skin: None,
            idle: String::from("idle"),
        }
    }

    #[test]
    fn a_model_turns_to_its_heading_and_stands_on_its_feet() {
        let t = plain(2.0).transform(Vec3::new(1.0, 2.0, 0.5), std::f32::consts::FRAC_PI_2);
        // 모델의 정면(+X)이 북(+Y)을 본다, 발밑은 그 자리, 배율은 그대로
        let front = t.transform_vector3(Vec3::X);
        assert!(
            (front - Vec3::new(0.0, 2.0, 0.0)).length() < 1e-5,
            "{front}"
        );
        assert_eq!(t.transform_point3(Vec3::ZERO), Vec3::new(1.0, 2.0, 0.5));
    }

    #[test]
    fn side_view_never_uses_a_model() {
        let mut lib = ModelLibrary::default();
        let a = ModelOwner::Actor(ActorId::new(1));
        lib.by_owner.insert((a, "Side".into()), plain(1.0));
        lib.by_owner.insert((a, "Iso".into()), plain(1.0));
        lib.by_owner
            .insert((ModelOwner::Race(3), "Iso".into()), plain(2.0));
        let one = ActorId::new(1);
        assert!(lib.model_for(one, None, ViewMode::Side).is_none());
        assert_eq!(
            lib.model_for(one, None, ViewMode::Iso).map(|m| m.height),
            Some(1.0)
        );
        assert_eq!(
            lib.model_for(one, Some(3), ViewMode::Iso).map(|m| m.height),
            Some(2.0),
            "종족이 먼저"
        );
        assert_eq!(
            lib.model_for(one, Some(4), ViewMode::Iso).map(|m| m.height),
            Some(1.0),
            "종족 모델이 없으면 액터"
        );
        assert!(
            lib.model_for(one, None, ViewMode::Quarter).is_none(),
            "적지 않은 시점"
        );
    }

    /// WorldCanvas 의 스타팅 트롤 — 있으면 동작 규칙을 실제 클립 길이로 확인한다.
    #[test]
    fn a_model_walks_attacks_to_the_end_and_falls_when_dead() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../WorldCanvas/models/starter_troll.glb");
        let Ok(bytes) = std::fs::read(&path) else {
            return;
        };
        let model = Model::from_glb(&bytes).unwrap();
        let attack = model.clip_duration("attack").unwrap();
        let m = LoadedModel {
            skin: Some(Rc::new(model)),
            ..plain(1.0)
        };
        let dt = Duration::from_millis(50);
        let walk = Signals {
            alive: true,
            moving: true,
            ..Signals::default()
        };
        let mut a = ModelAnim::default();
        a.step(&m, walk, dt);
        assert_eq!(a.state(), AnimState::Walk);
        // 공격은 걸어도 끝까지 간다
        a.step(
            &m,
            Signals {
                attacked: true,
                ..walk
            },
            dt,
        );
        assert_eq!(a.state(), AnimState::Attack);
        let ticks = (attack / 0.05).ceil() as usize;
        for _ in 0..ticks - 1 {
            a.step(&m, walk, dt);
            assert_eq!(a.state(), AnimState::Attack, "끝나기 전에는 공격");
        }
        a.step(&m, walk, dt);
        a.step(&m, walk, dt);
        assert_eq!(a.state(), AnimState::Walk, "끝나면 걷기로");
        // 관절 묶음은 이어 붙인 자리를 가리킨다
        let mut joints = vec![Mat4::IDENTITY; 3];
        assert_eq!(m.push_pose(&a, 0.0, &mut joints), Some(3));
        assert!(joints.len() > 3);
        // 쓰러지면 사망 클립을 끝까지 틀고 마지막 자세에 멈춘다
        let dead = Signals {
            died: true,
            ..Signals::default()
        };
        a.step(&m, dead, dt);
        assert_eq!(a.state(), AnimState::Die);
        let die = m.skin.as_ref().unwrap().clip_duration("die").unwrap();
        for _ in 0..((die / 0.05).ceil() as usize + 4) {
            a.step(&m, Signals::default(), dt);
        }
        let end = a;
        a.step(&m, Signals::default(), dt);
        assert_eq!(a.state(), AnimState::Die);
        assert!((a.time - end.time).abs() < 1e-6, "시체는 진행하지 않는다");
    }
}
