//! 3D 모델 — glTF 2.0 바이너리(`.glb`)를 렌더러가 올릴 메쉬와 뼈대·애니메이션으로 편다.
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
//! # 스킨과 애니메이션
//!
//! 스킨 메쉬의 정점은 **묶기 자세** 그대로(엔진 축) 두고, 정점마다 관절 넷·가중치를 단다.
//! [`Model::pose`] 가 애니메이션 한 시각의 **관절 행렬**(엔진 모델 공간, 묶기 자세 → 그 시각 자세)을 계산하고,
//! 렌더러가 GPU 에서 입힌다(`Renderer::set_joints` · `DrawMesh::joints`). 모델이 여러 스킨을 가지면
//! 관절 목록을 이어 붙인다 — 정점의 관절 번호는 그 이어 붙인 목록 기준이다.
//! 스킨 없는 메쉬는 노드의 쉬는 자세로 굳힌다(가중치 0).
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
    /// 물들이는 재질 — 재질 이름이 `_dye` 로 끝난다 (`WorldCanvas/tools/iso_starters_3d.mjs`).
    pub dyed: bool,
    /// 재질 이름 (진단용).
    pub name: String,
}

/// 애니메이션 채널이 바꾸는 것.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Path {
    Translate,
    Rotate,
    Scale,
}

/// 노드 하나의 한 성분 키들.
#[derive(Clone, Debug)]
struct Channel {
    node: usize,
    path: Path,
    times: Vec<f32>,
    /// 이동·크기는 xyz, 회전은 사원수 xyzw.
    values: Vec<Vec4>,
    step: bool,
}

/// 애니메이션 하나.
#[derive(Clone, Debug)]
struct Clip {
    name: String,
    duration: f32,
    channels: Vec<Channel>,
}

/// 뼈대 — 노드 계층·쉬는 자세·관절·애니메이션.
#[derive(Clone, Debug, Default)]
struct Skeleton {
    parents: Vec<Option<usize>>,
    /// 노드의 쉬는 (이동, 회전, 크기).
    rest: Vec<(Vec3, Quat, Vec3)>,
    /// 부모가 자식보다 먼저 오는 순서.
    order: Vec<usize>,
    /// 관절 → 노드, 역묶기 행렬 (glTF 축). 스킨이 여럿이면 이어 붙였다.
    joints: Vec<(usize, Mat4)>,
    clips: Vec<Clip>,
}

impl Skeleton {
    /// 노드 전역 행렬 (glTF 축) — `clip` 의 `time` 장면, 없으면 쉬는 자세.
    fn globals(&self, clip: Option<&Clip>, time: f32) -> Vec<Mat4> {
        let mut local = self.rest.clone();
        if let Some(clip) = clip {
            for ch in &clip.channels {
                let Some(slot) = local.get_mut(ch.node) else {
                    continue;
                };
                match ch.path {
                    Path::Translate => {
                        if let Some(v) = sample(&ch.times, &ch.values, time, ch.step, Vec4::lerp) {
                            slot.0 = v.truncate();
                        }
                    }
                    Path::Scale => {
                        if let Some(v) = sample(&ch.times, &ch.values, time, ch.step, Vec4::lerp) {
                            slot.2 = v.truncate();
                        }
                    }
                    Path::Rotate => {
                        let slerp = |a: Vec4, b: Vec4, t: f32| {
                            Vec4::from(Quat::from_vec4(a).slerp(Quat::from_vec4(b), t))
                        };
                        if let Some(v) = sample(&ch.times, &ch.values, time, ch.step, slerp) {
                            slot.1 = Quat::from_vec4(v).normalize();
                        }
                    }
                }
            }
        }
        let mut global = vec![Mat4::IDENTITY; local.len()];
        for &i in &self.order {
            let (t, r, s) = local[i];
            let m = Mat4::from_scale_rotation_translation(s, r, t);
            global[i] = match self.parents[i] {
                Some(p) => global[p] * m,
                None => m,
            };
        }
        global
    }
}

/// 읽은 모델 — 한 덩어리 메쉬와 그 그림들, 뼈대.
#[derive(Clone, Debug)]
pub struct Model {
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<u32>,
    pub parts: Vec<ModelPart>,
    /// glTF 에 든 그림 — 앱이 올린다.
    pub images: Vec<Image>,
    /// 모델 공간 경계 (엔진 축, m) — 묶기 자세 기준.
    pub min: Vec3,
    pub max: Vec3,
    /// 들어 있는 애니메이션 이름.
    pub animations: Vec<String>,
    skeleton: Skeleton,
}

/// glTF 축 → 엔진 축 행렬 (`(x, y, z) → (z, x, y)`).
const TO_ENGINE: Mat4 = Mat4::from_cols(
    Vec4::new(0.0, 1.0, 0.0, 0.0),
    Vec4::new(0.0, 0.0, 1.0, 0.0),
    Vec4::new(1.0, 0.0, 0.0, 0.0),
    Vec4::W,
);

impl Model {
    /// 키 (m) — 발바닥에서 머리끝까지 (묶기 자세).
    #[must_use]
    pub fn height(&self) -> f32 {
        (self.max.z - self.min.z).max(0.0)
    }

    /// 스킨 관절 수. 0 이면 스킨 없는 모델 — [`pose`](Self::pose) 가 빈 목록이다.
    #[must_use]
    pub fn joint_count(&self) -> usize {
        self.skeleton.joints.len()
    }

    /// 애니메이션 길이 (초). 없는 이름이면 `None`.
    #[must_use]
    pub fn clip_duration(&self, name: &str) -> Option<f32> {
        self.skeleton
            .clips
            .iter()
            .find(|c| c.name == name)
            .map(|c| c.duration)
    }

    /// 관절 행렬 — 엔진 모델 공간에서 묶기 자세의 점을 `clip` 의 `time`(초) 자세로 옮긴다.
    /// 없는 이름·`None` 이면 쉬는 자세(노드 기본값). 시각은 클립 범위로 잘린다 — 반복은 부르는 쪽이 정한다.
    #[must_use]
    pub fn pose(&self, clip: Option<&str>, time: f32) -> Vec<Mat4> {
        let clip = clip.and_then(|n| self.skeleton.clips.iter().find(|c| c.name == n));
        let global = self.skeleton.globals(clip, time);
        let back = TO_ENGINE.inverse();
        self.skeleton
            .joints
            .iter()
            .map(|&(node, inverse)| TO_ENGINE * global[node] * inverse * back)
            .collect()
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
                dyed: p.dyed,
            })
            .collect()
    }

    /// `.glb` 바이트를 읽는다.
    ///
    /// # Errors
    /// glTF 가 아니거나, 바이너리 버퍼가 없거나(외부 파일을 가리키는 `.gltf`), 그림이 PNG 가 아니면.
    pub fn from_glb(bytes: &[u8]) -> Result<Self, AssetError> {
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

        // ── 뼈대: 노드 계층·쉬는 자세 ──
        let nodes: Vec<gltf::Node<'_>> = doc.nodes().collect();
        let mut sk = Skeleton {
            parents: vec![None; nodes.len()],
            rest: nodes
                .iter()
                .map(|n| {
                    let (t, r, s) = n.transform().decomposed();
                    (Vec3::from(t), Quat::from_array(r), Vec3::from(s))
                })
                .collect(),
            ..Skeleton::default()
        };
        for n in &nodes {
            for c in n.children() {
                sk.parents[c.index()] = Some(n.index());
            }
        }
        // 뿌리부터 내려가는 순서 (장면 밖 노드도 뿌리로 친다)
        let mut stack: Vec<usize> = (0..nodes.len())
            .filter(|&i| sk.parents[i].is_none())
            .rev()
            .collect();
        while let Some(i) = stack.pop() {
            sk.order.push(i);
            stack.extend(nodes[i].children().map(|c| c.index()));
        }

        // ── 애니메이션 ──
        for anim in doc.animations() {
            let mut clip = Clip {
                name: anim.name().unwrap_or_default().to_owned(),
                duration: 0.0,
                channels: Vec::new(),
            };
            for channel in anim.channels() {
                let reader = channel.reader(buffer);
                let Some(inputs) = reader.read_inputs() else {
                    continue;
                };
                let times: Vec<f32> = inputs.collect();
                let interp = channel.sampler().interpolation();
                let cubic = matches!(interp, gltf::animation::Interpolation::CubicSpline);
                let step = matches!(interp, gltf::animation::Interpolation::Step);
                let (path, raw): (Path, Vec<Vec4>) = match reader.read_outputs() {
                    Some(ReadOutputs::Translations(v)) => (
                        Path::Translate,
                        v.map(|x| Vec3::from(x).extend(0.0)).collect(),
                    ),
                    Some(ReadOutputs::Rotations(v)) => {
                        (Path::Rotate, v.into_f32().map(Vec4::from_array).collect())
                    }
                    Some(ReadOutputs::Scales(v)) => {
                        (Path::Scale, v.map(|x| Vec3::from(x).extend(0.0)).collect())
                    }
                    _ => continue,
                };
                if let Some(&last) = times.last() {
                    clip.duration = clip.duration.max(last);
                }
                clip.channels.push(Channel {
                    node: channel.target().node().index(),
                    path,
                    times,
                    values: values(raw, cubic),
                    step,
                });
            }
            sk.clips.push(clip);
        }
        let animations = sk.clips.iter().map(|c| c.name.clone()).collect();
        let rest_global = sk.globals(None, 0.0);

        // ── 메쉬 ──
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        let mut parts = Vec::new();
        let mut min = Vec3::splat(f32::MAX);
        let mut max = Vec3::splat(f32::MIN);
        let materials = materials(doc);
        // 스킨 번호 → 이어 붙인 관절 목록 안의 시작
        let mut skin_base: Vec<Option<u16>> = vec![None; doc.skins().count()];
        for node in &nodes {
            let Some(mesh) = node.mesh() else {
                continue;
            };
            let skin_offset = match node.skin() {
                Some(skin) => {
                    let slot = &mut skin_base[skin.index()];
                    if slot.is_none() {
                        let inverse: Vec<Mat4> = skin
                            .reader(buffer)
                            .read_inverse_bind_matrices()
                            .map(|m| m.map(|c| Mat4::from_cols_array_2d(&c)).collect())
                            .unwrap_or_default();
                        *slot = Some(sk.joints.len() as u16);
                        for (k, j) in skin.joints().enumerate() {
                            sk.joints.push((
                                j.index(),
                                inverse.get(k).copied().unwrap_or(Mat4::IDENTITY),
                            ));
                        }
                    }
                    *slot
                }
                None => None,
            };
            let node_m = rest_global[node.index()];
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
                let skin_data = skin_offset.and_then(|base| {
                    let js: Vec<[u16; 4]> = reader.read_joints(0)?.into_u16().collect();
                    let ws: Vec<[f32; 4]> = reader.read_weights(0)?.into_f32().collect();
                    Some((base, js, ws))
                });
                let base = vertices.len() as u32;
                for (k, p) in pos.iter().enumerate() {
                    let n = normals.get(k).copied().unwrap_or(Vec3::Y);
                    // 스킨 정점은 묶기 자세 그대로, 아니면 노드의 쉬는 자세로 굳힌다
                    let (m, joints, weights) = match &skin_data {
                        Some((b, js, ws)) => (
                            Mat4::IDENTITY,
                            js.get(k).map_or([0; 4], |j| j.map(|x| x + b)),
                            ws.get(k).copied().unwrap_or([0.0; 4]),
                        ),
                        None => (node_m, [0; 4], [0.0; 4]),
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
                        joints,
                        weights,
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
            skeleton: sk,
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
                dyed: m.name().is_some_and(|n| n.ends_with("_dye")),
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
            dyed: false,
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
        assert!(Model::from_glb(b"not a model").is_err());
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
            let m =
                Model::from_glb(&bytes).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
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
            // 스킨 모델: 쉬는 자세는 묶기 자세 — 관절 행렬이 단위 행렬이다
            if m.joint_count() > 0
                && path
                    .file_name()
                    .is_some_and(|f| f.to_string_lossy().starts_with("starter_"))
            {
                for j in m.pose(None, 0.0) {
                    assert!(
                        j.abs_diff_eq(Mat4::IDENTITY, 1e-3),
                        "{}: {j}",
                        path.display()
                    );
                }
                // 걷기는 시각마다 자세가 다르다
                let d = m.clip_duration("walk").expect("walk");
                let a = m.pose(Some("walk"), 0.0);
                let b = m.pose(Some("walk"), d * 0.25);
                assert!(
                    a.iter().zip(&b).any(|(x, y)| !x.abs_diff_eq(*y, 1e-3)),
                    "{}",
                    path.display()
                );
            }
        }
    }

    /// 스타팅 종족의 파츠 glb 는 몸과 같은 뼈대 — 같은 관절 묶음으로 겹쳐 그릴 수 있다.
    #[test]
    fn starter_pieces_share_the_body_skeleton() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../WorldCanvas/models/starters");
        let Ok(races) = std::fs::read_dir(&root) else {
            return;
        };
        for race in races.flatten().filter(|e| e.path().is_dir()) {
            let dir = race.path();
            let body = Model::from_glb(&std::fs::read(dir.join("body.glb")).unwrap()).unwrap();
            assert!(body.clip_duration("walk").is_some(), "{}", dir.display());
            for e in std::fs::read_dir(&dir).unwrap().flatten() {
                let p = e.path();
                if p.extension().and_then(|x| x.to_str()) != Some("glb") {
                    continue;
                }
                let m = Model::from_glb(&std::fs::read(&p).unwrap()).unwrap();
                assert_eq!(m.joint_count(), body.joint_count(), "{}", p.display());
                // 고르는 색을 받는 파츠(몸·머리·뿔·상의·하의)에는 물들이는 재질이 있다
                let name = p.file_stem().unwrap().to_string_lossy().into_owned();
                let dyeable = name == "body"
                    || ["hair_", "horns_", "top_", "bottom_"]
                        .iter()
                        .any(|k| name.starts_with(k));
                if dyeable && name != "top_bones" {
                    assert!(
                        m.parts.iter().any(|q| q.dyed),
                        "{}: 물들이는 재질",
                        p.display()
                    );
                }
                // 쉬는 자세가 같아야 몸의 관절 행렬이 이 파츠에도 맞는다
                for (a, b) in m.pose(None, 0.0).iter().zip(body.pose(None, 0.0)) {
                    assert!(a.abs_diff_eq(b, 1e-4), "{}", p.display());
                }
            }
        }
    }
}
