//! 3D 모델 — 액터가 레벨 시점마다 시트 대신 쓰는 `.glb` (사용자 결정 2026-12-13: 3D 로 옮겨 간다).
//!
//! `display.ron` 의 액터 항목에 `models: {"Iso": (path: "assets/models/….glb")}` 를 적으면 그 시점의
//! 레벨에서는 시트 대신 이 모델을 그린다. 없는 시점은 여태처럼 시트다 — 시점이 곧 카메라 설정이고,
//! 같은 캐릭터를 2D·3D 로 나눠 보여 줄 수 있다.
//!
//! 지금은 **한 자세로 굳힌 메쉬**다(`pose` 애니메이션의 첫 장면). 걷기·공격 애니메이션(실시간 스키닝),
//! 장비 소켓, 표정은 다음 단계다. 횡스크롤(`Side`)은 지면 단면을 위에서 보는 카메라라 3D 모델을 쓰지 않는다.
//!
//! 그림은 시작할 때 GPU 에 한 번 올린다 — 시트와 같은 규칙. 같은 파일·자세는 한 번만 올린다.

use std::collections::BTreeMap;

use crate::scene::ActorId;
use nexus_assets::Model;
use nexus_core::{Mat4, Quat, Vec3};
use nexus_render::{MeshDesc, MeshId, Renderer, TextureId};

use crate::game_data::ModelLookFile;
use crate::level::ViewMode;

/// 올라간 모델 하나.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LoadedModel {
    pub(crate) mesh: MeshId,
    /// 모델 공간 → 그릴 크기 배율.
    scale: f32,
    /// 그려지는 키 (m) — 머리 위 표시의 기준.
    pub(crate) height: f32,
}

impl LoadedModel {
    /// 발밑 `pos` 에서 `heading`(월드 방향, 라디안) 을 보고 선 변환.
    pub(crate) fn transform(&self, pos: Vec3, heading: f32) -> Mat4 {
        Mat4::from_scale_rotation_translation(
            Vec3::splat(self.scale),
            Quat::from_rotation_z(heading),
            pos,
        )
    }
}

/// 액터·시점별 모델.
#[derive(Debug, Default)]
pub(crate) struct ModelLibrary {
    by_actor: BTreeMap<(ActorId, String), LoadedModel>,
    textures: Vec<TextureId>,
    meshes: Vec<MeshId>,
}

impl ModelLibrary {
    /// 모델을 읽어 올린다. 실패한 모델은 경고로 남기고 건너뛴다 — 그 액터는 시트로 그려진다.
    pub(crate) fn load(
        renderer: &mut dyn Renderer,
        sources: &[(ActorId, String, ModelLookFile)],
        warnings: &mut Vec<String>,
    ) -> Self {
        let mut lib = Self::default();
        // (경로, 자세) → 올린 메쉬와 그 모델의 키
        let mut cache: BTreeMap<(String, String), Option<(MeshId, f32)>> = BTreeMap::new();
        for (actor, view, look) in sources {
            let key = (look.path.clone(), look.pose.clone());
            let loaded = match cache.get(&key) {
                Some(hit) => *hit,
                None => {
                    let got = match lib.upload(renderer, look) {
                        Ok(got) => Some(got),
                        Err(e) => {
                            warnings.push(format!(
                                "3D 모델 '{}' 을(를) 읽지 못했습니다 — {e}",
                                look.path
                            ));
                            None
                        }
                    };
                    cache.insert(key, got);
                    got
                }
            };
            let Some((mesh, natural)) = loaded else {
                continue;
            };
            let scale = if look.height > 0.0 && natural > 0.0 {
                look.height / natural
            } else {
                1.0
            };
            lib.by_actor.insert(
                (*actor, view.clone()),
                LoadedModel {
                    mesh,
                    scale,
                    height: natural * scale,
                },
            );
        }
        lib
    }

    fn upload(
        &mut self,
        renderer: &mut dyn Renderer,
        look: &ModelLookFile,
    ) -> Result<(MeshId, f32), String> {
        let bytes = std::fs::read(&look.path).map_err(|e| e.to_string())?;
        let pose = (!look.pose.is_empty()).then_some((look.pose.as_str(), 0.0));
        let model = Model::from_glb(&bytes, pose).map_err(|e| e.to_string())?;
        let mut textures = Vec::with_capacity(model.images.len());
        for (i, image) in model.images.iter().enumerate() {
            let label = format!("{}#{i}", look.path);
            let t = renderer
                .load_texture(&image.desc(&label))
                .map_err(|e| e.to_string())?;
            textures.push(t);
        }
        self.textures.extend(&textures);
        let parts = model.mesh_parts(&textures);
        let mesh = renderer
            .load_mesh(&MeshDesc {
                label: &look.path,
                vertices: &model.vertices,
                indices: &model.indices,
                parts: &parts,
            })
            .map_err(|e| e.to_string())?;
        self.meshes.push(mesh);
        Ok((mesh, model.height()))
    }

    /// 이 액터가 이 시점에서 쓰는 모델. 횡스크롤은 늘 없음.
    pub(crate) fn model(&self, actor: ActorId, view: ViewMode) -> Option<&LoadedModel> {
        if view == ViewMode::Side {
            return None;
        }
        self.by_actor.get(&(actor, format!("{view:?}")))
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

    #[test]
    fn a_model_turns_to_its_heading_and_stands_on_its_feet() {
        let m = LoadedModel {
            mesh: MeshId::from_index(0),
            scale: 2.0,
            height: 3.0,
        };
        let t = m.transform(Vec3::new(1.0, 2.0, 0.5), std::f32::consts::FRAC_PI_2);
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
        let m = LoadedModel {
            mesh: MeshId::from_index(0),
            scale: 1.0,
            height: 1.0,
        };
        lib.by_actor.insert((ActorId::new(1), "Side".into()), m);
        lib.by_actor.insert((ActorId::new(1), "Iso".into()), m);
        assert!(lib.model(ActorId::new(1), ViewMode::Side).is_none());
        assert!(lib.model(ActorId::new(1), ViewMode::Iso).is_some());
        assert!(
            lib.model(ActorId::new(1), ViewMode::Quarter).is_none(),
            "적지 않은 시점"
        );
    }
}
