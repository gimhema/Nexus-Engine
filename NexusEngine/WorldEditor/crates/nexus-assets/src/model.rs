//! 3D 모델 — glTF 2.0 바이너리(`.glb`)를 렌더러가 올릴 메쉬로 편다.
//!
//! 이 크레이트의 다른 애셋처럼 **바이트만 받는다** — 파일·GPU 를 모른다.
//! 결과 [`Model`] 의 그림은 앱이 [`Image::desc`] 로 올리고, 받은 [`TextureId`] 를
//! [`Model::mesh_parts`] 에 넘겨 [`MeshDesc`](nexus_render::MeshDesc) 를 만든다.
//!
//! # 좌표
//!
//! glTF 는 **Y-up, 정면 +Z** 이고 엔진은 **Z-up, 정면 +X(방향 0)** 다. 축을 돌려 옮긴다:
//! `(x, y, z)ₘₗₜ → (z, x, y)` — 순환 치환이라 손 방향(오른손)과 삼각형 감김이 그대로다.
//! 그래서 모델은 방향 0 을 보고 서 있고, 그리는 쪽이 유닛 방향만큼 Z 축으로 돌리면 된다.
//!
//! # 자세
//!
//! 스킨이 있는 메쉬는 **애니메이션 한 장면을 CPU 에서 입혀** 굳힌다([`Model::from_glb`] 의 `pose`) —
//! 묶기 자세(T자·A자) 그대로 세우면 어색하다. 실시간 스키닝은 다음 단계다.
//! 자세를 고르지 않거나 그 애니메이션이 없으면 묶기 자세 그대로다.
//!
//! # 재질
//!
//! 기본색·텍스처·알파(불투명/마스크/블렌드)·양면은 glTF 표준에서, 툰 그늘색·외곽선은
//! `VRMC_materials_mtoon` 에서, 반투명 그리는 순서는 WorldCanvas 의 `extras.worldcanvas.renderOrder` 에서 읽는다.
//! 그 밖(림 라이트·머리카락 광택·얼굴 SDF 그림자)은 아직 쓰지 않는다.
//! 표정 모프는 가중치 0(기본 얼굴) 그대로다 — 숨은 표정 조각은 점 하나로 접혀 있어 보이지 않는다.

use gltf::animation::util::ReadOutputs;
use gltf::json::Value;
use nexus_core::glam::{Mat4, Quat, Vec3, Vec4};
use nexus_render::{MeshAlpha, MeshPart, MeshVertex, TextureId};

use crate::{AssetError, Image};

/// 모델 조각 하나 — [`MeshPart`] 와 같되 텍스처가 아직 [`Model::images`] 번호다.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelPart {
    pub first: u32,
    pub count: u32,
    /// [`Model::images`] 번호. 없으면 단색.
    pub image: Option<usize>,
    /// sRGB.
    pub color: [f32; 4],
    /// sRGB 툰 그늘색.
    pub shade: [f32; 3],
    pub alpha: MeshAlpha,
    pub unlit: bool,
    pub double_sided: bool,
    /// sRGB 외곽선 색.
    pub outline: Option<[f32; 3]>,
    /// 재질 이름 (진단용).
    pub name: String,
}

/// 읽은 모델 — 한 덩어리 메쉬와 그 그림들.
#[derive(Clone, Debug)]
pub struct Model {
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<u32>,
    pub parts: Vec<ModelPart>,
    /// glTF 에 든 그림 — 앱이 올린다.
    pub images: Vec<Image>,
    /// 모델 공간 경계 (엔진 축, m).
    pub min: Vec3,
    pub max: Vec3,
    /// 들어 있는 애니메이션 이름.
    pub animations: Vec<String>,
}

impl Model {
    /// 키 (m) — 발바닥에서 머리끝까지.
    #[must_use]
    pub fn height(&self) -> f32 {
        (self.max.z - self.min.z).max(0.0)
    }

    /// 올린 그림 핸들(`images` 순서)로 렌더러용 조각을 만든다. 모자란 번호는 단색.
    #[must_use]
    pub fn mesh_parts(&self, textures: &[TextureId]) -> Vec<MeshPart> {
        self.parts
            .iter()
            .map(|p| MeshPart {
                first: p.first,
                count: p.count,
                texture: p
                    .image
                    .and_then(|i| textures.get(i).copied())
                    .unwrap_or(TextureId::WHITE),
                color: p.color,
                shade: p.shade,
                alpha: p.alpha,
                unlit: p.unlit,
                double_sided: p.double_sided,
                outline: p.outline,
            })
            .collect()
    }

    /// `.glb` 바이트를 읽는다. `pose` 가 있으면 그 이름의 애니메이션 `time`(초) 장면으로 스킨을 굳힌다.
    ///
    /// # Errors
    /// glTF 가 아니거나, 바이너리 버퍼가 없거나(외부 파일을 가리키는 `.gltf`), 그림이 PNG 가 아니면.
    pub fn from_glb(bytes: &[u8], pose: Option<(&str, f32)>) -> Result<Self, AssetError> {
        let gltf = gltf::Gltf::from_slice(bytes).map_err(|e| AssetError::Decode(e.to_string()))?;
        let blob = gltf.blob.as_deref();
        let buffer = |b: gltf::Buffer<'_>| match b.source() {
            gltf::buffer::Source::Bin => blob,
            gltf::buffer::Source::Uri(_) => None,
        };
        let doc = &gltf.document;

        // ── 그림 ──
        let mut images = Vec::new();
        for image in doc.images() {
            let bytes = match image.source() {
                gltf::image::Source::View { view, mime_type } => {
                    if mime_type != "image/png" {
                        return Err(AssetError::Unsupported(format!(
                            "모델 그림 형식 {mime_type} (PNG 만 읽는다)"
                        )));
                    }
                    let data = buffer(view.buffer()).ok_or_else(|| {
                        AssetError::Unsupported(String::from("외부 버퍼를 쓰는 그림"))
                    })?;
                    data.get(view.offset()..view.offset() + view.length())
                        .ok_or_else(|| AssetError::Decode(String::from("그림 범위가 버퍼 밖")))?
                }
                gltf::image::Source::Uri { uri, .. } => {
                    return Err(AssetError::Unsupported(format!(
                        "외부 그림 파일 '{uri}' — .glb 로 묶어 내보낼 것"
                    )));
                }
            };
            images.push(Image::decode_png(bytes)?);
        }

        // ── 노드 자세 (애니메이션 장면 또는 기본) ──
        let nodes: Vec<gltf::Node<'_>> = doc.nodes().collect();
        let mut local: Vec<(Vec3, Quat, Vec3)> = nodes
            .iter()
            .map(|n| {
                let (t, r, s) = n.transform().decomposed();
                (Vec3::from(t), Quat::from_array(r), Vec3::from(s))
            })
            .collect();
        let animations: Vec<String> = doc
            .animations()
            .map(|a| a.name().unwrap_or_default().to_owned())
            .collect();
        if let Some((name, time)) = pose
            && let Some(anim) = doc.animations().find(|a| a.name() == Some(name))
        {
            for channel in anim.channels() {
                let target = channel.target().node().index();
                let reader = channel.reader(buffer);
                let Some(inputs) = reader.read_inputs() else {
                    continue;
                };
                let times: Vec<f32> = inputs.collect();
                let cubic = matches!(
                    channel.sampler().interpolation(),
                    gltf::animation::Interpolation::CubicSpline
                );
                let step = matches!(
                    channel.sampler().interpolation(),
                    gltf::animation::Interpolation::Step
                );
                let Some(slot) = local.get_mut(target) else {
                    continue;
                };
                match reader.read_outputs() {
                    Some(ReadOutputs::Translations(v)) => {
                        let v: Vec<Vec3> = values(v.map(Vec3::from).collect(), cubic);
                        if let Some(x) = sample(&times, &v, time, step, Vec3::lerp) {
                            slot.0 = x;
                        }
                    }
                    Some(ReadOutputs::Rotations(v)) => {
                        let v: Vec<Quat> =
                            values(v.into_f32().map(Quat::from_array).collect(), cubic);
                        if let Some(x) = sample(&times, &v, time, step, Quat::slerp) {
                            slot.1 = x.normalize();
                        }
                    }
                    Some(ReadOutputs::Scales(v)) => {
                        let v: Vec<Vec3> = values(v.map(Vec3::from).collect(), cubic);
                        if let Some(x) = sample(&times, &v, time, step, Vec3::lerp) {
                            slot.2 = x;
                        }
                    }
                    _ => {}
                }
            }
        }
        // 전역 행렬 — 장면의 뿌리부터 내려간다
        let mut global = vec![Mat4::IDENTITY; nodes.len()];
        let mut stack: Vec<(usize, Mat4)> = doc
            .default_scene()
            .or_else(|| doc.scenes().next())
            .map(|s| s.nodes().map(|n| (n.index(), Mat4::IDENTITY)).collect())
            .unwrap_or_default();
        while let Some((i, parent)) = stack.pop() {
            let (t, r, s) = local[i];
            let m = parent * Mat4::from_scale_rotation_translation(s, r, t);
            global[i] = m;
            stack.extend(nodes[i].children().map(|c| (c.index(), m)));
        }

        // ── 메쉬 ──
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        let mut parts = Vec::new();
        let mut min = Vec3::splat(f32::MAX);
        let mut max = Vec3::splat(f32::MIN);
        let materials = materials(doc);
        for node in &nodes {
            let Some(mesh) = node.mesh() else {
                continue;
            };
            // 스킨이 있으면 관절 행렬(전역 × 역묶기), 없으면 노드 전역 행렬
            let joints: Option<Vec<Mat4>> = node.skin().map(|skin| {
                let inverse: Vec<Mat4> = skin
                    .reader(buffer)
                    .read_inverse_bind_matrices()
                    .map(|m| m.map(|c| Mat4::from_cols_array_2d(&c)).collect())
                    .unwrap_or_default();
                skin.joints()
                    .enumerate()
                    .map(|(k, j)| {
                        global[j.index()] * inverse.get(k).copied().unwrap_or(Mat4::IDENTITY)
                    })
                    .collect()
            });
            let node_m = global[node.index()];
            for prim in mesh.primitives() {
                if prim.mode() != gltf::mesh::Mode::Triangles {
                    continue;
                }
                let reader = prim.reader(buffer);
                let Some(pos) = reader.read_positions() else {
                    continue;
                };
                let pos: Vec<Vec3> = pos.map(Vec3::from).collect();
                let normals: Vec<Vec3> = reader
                    .read_normals()
                    .map(|n| n.map(Vec3::from).collect())
                    .unwrap_or_else(|| vec![Vec3::Y; pos.len()]);
                let uvs: Vec<[f32; 2]> = reader
                    .read_tex_coords(0)
                    .map(|t| t.into_f32().collect())
                    .unwrap_or_else(|| vec![[0.0; 2]; pos.len()]);
                let skin_data = joints.as_ref().and_then(|j| {
                    let js: Vec<[u16; 4]> = reader.read_joints(0)?.into_u16().collect();
                    let ws: Vec<[f32; 4]> = reader.read_weights(0)?.into_f32().collect();
                    Some((j, js, ws))
                });
                let base = vertices.len() as u32;
                for (k, p) in pos.iter().enumerate() {
                    let n = normals.get(k).copied().unwrap_or(Vec3::Y);
                    let m = match &skin_data {
                        Some((j, js, ws)) => {
                            let (jj, ww) = (js[k], ws[k]);
                            let mut acc = Mat4::ZERO;
                            for t in 0..4 {
                                if ww[t] > 0.0 {
                                    let jm =
                                        j.get(jj[t] as usize).copied().unwrap_or(Mat4::IDENTITY);
                                    acc += jm * ww[t];
                                }
                            }
                            if acc == Mat4::ZERO {
                                Mat4::IDENTITY
                            } else {
                                acc
                            }
                        }
                        None => node_m,
                    };
                    let wp = (m * p.extend(1.0)).truncate();
                    let wn = (m * Vec4::new(n.x, n.y, n.z, 0.0))
                        .truncate()
                        .normalize_or(Vec3::Y);
                    let ep = to_engine(wp);
                    min = min.min(ep);
                    max = max.max(ep);
                    vertices.push(MeshVertex {
                        pos: ep.to_array(),
                        normal: to_engine(wn).to_array(),
                        uv: uvs.get(k).copied().unwrap_or_default(),
                    });
                }
                let first = indices.len() as u32;
                match reader.read_indices() {
                    Some(ix) => indices.extend(ix.into_u32().map(|i| base + i)),
                    None => indices.extend(base..base + pos.len() as u32),
                }
                let count = indices.len() as u32 - first;
                let mat = prim
                    .material()
                    .index()
                    .and_then(|i| materials.get(i).cloned())
                    .unwrap_or_default();
                parts.push(ModelPart {
                    first,
                    count: count - count % 3,
                    ..mat
                });
            }
        }
        if vertices.is_empty() {
            return Err(AssetError::Unsupported(String::from(
                "삼각형 메쉬가 하나도 없다",
            )));
        }
        Ok(Self {
            vertices,
            indices,
            parts,
            images,
            min,
            max,
            animations,
        })
    }
}

/// glTF 축(Y-up, 정면 +Z) → 엔진 축(Z-up, 정면 +X).
fn to_engine(v: Vec3) -> Vec3 {
    Vec3::new(v.z, v.x, v.y)
}

/// 3차 스플라인 출력은 (들어오는 접선, 값, 나가는 접선) 셋씩이다 — 값만 남긴다.
fn values<T: Copy>(v: Vec<T>, cubic: bool) -> Vec<T> {
    if cubic {
        v.chunks(3).filter_map(|c| c.get(1).copied()).collect()
    } else {
        v
    }
}

/// 시각 `t` 의 값 — 범위 밖이면 끝 값, 사이면 보간(`step` 이면 앞 값).
fn sample<T: Copy>(
    times: &[f32],
    values: &[T],
    t: f32,
    step: bool,
    lerp: impl Fn(T, T, f32) -> T,
) -> Option<T> {
    let n = times.len().min(values.len());
    if n == 0 {
        return None;
    }
    if t <= times[0] {
        return Some(values[0]);
    }
    if t >= times[n - 1] {
        return Some(values[n - 1]);
    }
    let i = times[..n].partition_point(|&x| x <= t) - 1;
    let (a, b) = (times[i], times[i + 1]);
    if step || b <= a {
        return Some(values[i]);
    }
    Some(lerp(values[i], values[i + 1], (t - a) / (b - a)))
}

/// 선형 → sRGB (재질 색은 glTF 에서 선형이고 렌더 계약은 sRGB 를 받는다).
fn to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

fn srgb3(v: &Value) -> Option<[f32; 3]> {
    let a = v.as_array()?;
    let f = |i: usize| a.get(i).and_then(Value::as_f64).map(|x| to_srgb(x as f32));
    Some([f(0)?, f(1)?, f(2)?])
}

/// 재질 번호 → 조각 기본값 (구간은 비어 있다).
fn materials(doc: &gltf::Document) -> Vec<ModelPart> {
    doc.materials()
        .map(|m| {
            let pbr = m.pbr_metallic_roughness();
            let [r, g, b, a] = pbr.base_color_factor();
            let color = [to_srgb(r), to_srgb(g), to_srgb(b), a];
            let image = pbr
                .base_color_texture()
                .map(|t| t.texture().source().index());
            let mtoon = m.extension_value("VRMC_materials_mtoon");
            let shade = mtoon
                .and_then(|t| t.get("shadeColorFactor"))
                .and_then(srgb3)
                .unwrap_or([color[0] * 0.62, color[1] * 0.58, color[2] * 0.66]);
            let outline = mtoon.and_then(|t| {
                let mode = t.get("outlineWidthMode").and_then(Value::as_str);
                if mode.is_none_or(|m| m == "none") {
                    return None;
                }
                t.get("outlineColorFactor").and_then(srgb3)
            });
            let order = m
                .extras()
                .as_ref()
                .and_then(|raw| gltf::json::deserialize::from_str::<Value>(raw.get()).ok())
                .and_then(|v| v.get("worldcanvas")?.get("renderOrder")?.as_i64())
                .unwrap_or(0) as i32;
            let alpha = match m.alpha_mode() {
                gltf::material::AlphaMode::Opaque => MeshAlpha::Opaque,
                gltf::material::AlphaMode::Mask => {
                    MeshAlpha::Cutout(m.alpha_cutoff().unwrap_or(0.5))
                }
                gltf::material::AlphaMode::Blend => MeshAlpha::Blend { order },
            };
            ModelPart {
                first: 0,
                count: 0,
                image,
                color,
                shade,
                alpha,
                unlit: m.unlit(),
                double_sided: m.double_sided(),
                outline,
                name: m.name().unwrap_or_default().to_owned(),
            }
        })
        .collect()
}

impl Default for ModelPart {
    fn default() -> Self {
        Self {
            first: 0,
            count: 0,
            image: None,
            color: [0.8, 0.8, 0.8, 1.0],
            shade: [0.5, 0.5, 0.55],
            alpha: MeshAlpha::Opaque,
            unlit: false,
            double_sided: false,
            outline: None,
            name: String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axes_rotate_y_up_front_z_into_z_up_front_x() {
        assert_eq!(to_engine(Vec3::Y), Vec3::Z, "위");
        assert_eq!(to_engine(Vec3::Z), Vec3::X, "정면");
        // 순환 치환은 손 방향을 지킨다 — X×Y=Z 가 그대로
        let (x, y) = (to_engine(Vec3::X), to_engine(Vec3::Y));
        assert_eq!(x.cross(y), to_engine(Vec3::Z));
    }

    #[test]
    fn sampling_clamps_and_interpolates() {
        let times = [0.0, 1.0, 2.0];
        let v = [0.0_f32, 10.0, 20.0];
        let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
        assert_eq!(sample(&times, &v, -1.0, false, lerp), Some(0.0));
        assert_eq!(sample(&times, &v, 0.5, false, lerp), Some(5.0));
        assert_eq!(sample(&times, &v, 1.5, true, lerp), Some(10.0), "계단");
        assert_eq!(sample(&times, &v, 9.0, false, lerp), Some(20.0));
        assert_eq!(
            values(vec![1, 2, 3, 4, 5, 6], true),
            vec![2, 5],
            "스플라인은 가운데 값"
        );
    }

    #[test]
    fn not_a_gltf_is_an_error() {
        assert!(Model::from_glb(b"not a model", None).is_err());
    }

    /// WorldCanvas 의 실제 모델 — 있으면 읽어 본다 (애셋이 없는 체크아웃에서는 건너뛴다).
    #[test]
    fn worldcanvas_models_load_standing_up() {
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../WorldCanvas/models");
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return;
        };
        for e in entries.flatten() {
            let path = e.path();
            if path.extension().and_then(|x| x.to_str()) != Some("glb") {
                continue;
            }
            let bytes = std::fs::read(&path).unwrap();
            let m = Model::from_glb(&bytes, Some(("idle", 0.0)))
                .unwrap_or_else(|err| panic!("{}: {err}", path.display()));
            assert!(!m.parts.is_empty(), "{}", path.display());
            assert!(
                m.min.z.abs() < 0.2,
                "{}: 바닥 근처에 선다 ({})",
                path.display(),
                m.min.z
            );
            // 캐릭터(애니메이션이 있는 모델)는 사람 키
            if m.animations.iter().any(|a| a == "idle") {
                let h = m.height();
                assert!(h > 0.5 && h < 3.0, "{}: 키 {h}", path.display());
            }
        }
    }
}
