//! glTF 2.0 (.glb / .gltf) 로더 — 노드 계층·스킨(뼈대)·애니메이션 클립까지 읽는다.
//!
//! glTF 는 블렌더가 기본으로 읽고 쓰고, 3ds Max 도 2023 이후 가져오기·내보내기를 지원한다.
//! 좌표계는 glTF 표준(Y-up, 미터)을 그대로 쓴다.
//!
//! 메시 정점은 자기 노드 공간 그대로 두고, 매 프레임 [`Model::pose`] 가 노드 전역 행렬과
//! 관절 행렬을 계산한다. 스킨 메시는 셰이더가 관절 행렬로 정점을 옮긴다 (GPU 스키닝).

use std::path::Path;

use glam::{Mat4, Quat, Vec3, Vec4};

/// 정점 — 위치·법선·UV·색·관절 4개와 가중치. 색에는 재질 기본색(factor)과 정점색을 미리 곱해 둔다.
/// 법선이 0 이면 셰이더가 조명 없이 색만 쓴다 (격자선·뼈대선).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
    pub joints: [u32; 4],
    pub weights: [f32; 4],
}

#[derive(Debug)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    /// 기본색 텍스처 번호 (`Model::textures`). 없으면 흰색.
    pub texture: Option<usize>,
    /// 이 메시가 달린 노드.
    pub node: usize,
    /// 스킨 번호 — 있으면 노드 변환 대신 관절 행렬로 옮긴다.
    pub skin: Option<usize>,
}

/// RGBA8 (sRGB) 텍스처.
#[derive(Debug)]
pub struct Texture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Copy, Debug)]
pub struct Trs {
    pub t: Vec3,
    pub r: Quat,
    pub s: Vec3,
}

impl Trs {
    fn matrix(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.s, self.r, self.t)
    }
}

#[derive(Debug)]
pub struct Node {
    pub parent: Option<usize>,
    pub rest: Trs,
}

#[derive(Debug)]
pub struct Skin {
    pub joints: Vec<usize>,
    pub inverse_bind: Vec<Mat4>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Interp {
    Step,
    Linear,
    Cubic,
}

#[derive(Debug)]
enum Values {
    T(Vec<Vec3>),
    R(Vec<Quat>),
    S(Vec<Vec3>),
}

#[derive(Debug)]
struct Channel {
    node: usize,
    interp: Interp,
    times: Vec<f32>,
    values: Values,
}

#[derive(Debug)]
pub struct Clip {
    pub name: String,
    pub duration: f32,
    channels: Vec<Channel>,
}

#[derive(Debug)]
pub struct Model {
    pub meshes: Vec<Mesh>,
    pub textures: Vec<Texture>,
    pub nodes: Vec<Node>,
    /// 부모가 먼저 오는 순서 — 전역 행렬을 한 번에 계산한다.
    order: Vec<usize>,
    pub skins: Vec<Skin>,
    pub clips: Vec<Clip>,
    /// 기본 자세 기준 경계.
    pub min: Vec3,
    pub max: Vec3,
}

/// 한 시점의 자세.
#[derive(Debug, Default)]
pub struct Pose {
    /// 노드 전역 행렬.
    pub global: Vec<Mat4>,
    /// 스킨마다 관절 행렬 (전역 × 역바인드).
    pub joints: Vec<Vec<Mat4>>,
}

impl Model {
    pub fn vertex_count(&self) -> usize {
        self.meshes.iter().map(|m| m.vertices.len()).sum()
    }

    pub fn triangle_count(&self) -> usize {
        self.meshes.iter().map(|m| m.indices.len() / 3).sum()
    }

    pub fn center(&self) -> Vec3 {
        (self.min + self.max) * 0.5
    }

    pub fn radius(&self) -> f32 {
        ((self.max - self.min).length() * 0.5).max(1e-3)
    }

    /// 클립 `clip` 의 `time` 초 자세. `None` 이면 기본 자세.
    pub fn pose(&self, clip: Option<usize>, time: f32) -> Pose {
        let mut local: Vec<Trs> = self.nodes.iter().map(|n| n.rest).collect();
        if let Some(c) = clip.and_then(|c| self.clips.get(c)) {
            for ch in &c.channels {
                ch.apply(time, &mut local[ch.node]);
            }
        }
        let mut global = vec![Mat4::IDENTITY; self.nodes.len()];
        for &i in &self.order {
            let m = local[i].matrix();
            global[i] = match self.nodes[i].parent {
                Some(p) => global[p] * m,
                None => m,
            };
        }
        let joints = self
            .skins
            .iter()
            .map(|s| {
                s.joints
                    .iter()
                    .zip(&s.inverse_bind)
                    .map(|(&j, ib)| global[j] * *ib)
                    .collect()
            })
            .collect();
        Pose { global, joints }
    }

    /// 뼈대선 — 스킨 관절마다 부모 관절까지 (전역 좌표 쌍).
    pub fn bone_lines(&self, pose: &Pose) -> Vec<(Vec3, Vec3)> {
        let mut is_joint = vec![false; self.nodes.len()];
        for s in &self.skins {
            for &j in &s.joints {
                is_joint[j] = true;
            }
        }
        (0..self.nodes.len())
            .filter(|&i| is_joint[i])
            .filter_map(|i| {
                let p = self.nodes[i].parent.filter(|&p| is_joint[p])?;
                Some((
                    pose.global[p].transform_point3(Vec3::ZERO),
                    pose.global[i].transform_point3(Vec3::ZERO),
                ))
            })
            .collect()
    }

    /// 정점의 자세 적용 위치 (경계 계산·시험용, 셰이더와 같은 식).
    pub fn posed_position(&self, mesh: &Mesh, v: &Vertex, pose: &Pose) -> Vec3 {
        let p = Vec3::from(v.pos);
        match mesh.skin.and_then(|s| pose.joints.get(s)) {
            Some(js) => {
                let mut m = Mat4::ZERO;
                for k in 0..4 {
                    if let Some(j) = js.get(v.joints[k] as usize) {
                        m += *j * v.weights[k];
                    }
                }
                m.transform_point3(p)
            }
            None => pose.global[mesh.node].transform_point3(p),
        }
    }
}

impl Channel {
    fn apply(&self, time: f32, trs: &mut Trs) {
        let n = self.times.len();
        if n == 0 {
            return;
        }
        let t = time.clamp(self.times[0], self.times[n - 1]);
        let k = self.times.partition_point(|&x| x <= t).clamp(1, n) - 1;
        let k1 = (k + 1).min(n - 1);
        let dt = self.times[k1] - self.times[k];
        let u = if dt > 0.0 {
            (t - self.times[k]) / dt
        } else {
            0.0
        };
        match &self.values {
            Values::T(v) => trs.t = sample_vec(v, self.interp, k, k1, u, dt),
            Values::S(v) => trs.s = sample_vec(v, self.interp, k, k1, u, dt),
            Values::R(v) => {
                trs.r = match self.interp {
                    Interp::Step => v[k],
                    Interp::Linear => v[k].slerp(v[k1], u),
                    Interp::Cubic => {
                        let q = hermite(
                            Vec4::from(v[3 * k + 1]),
                            Vec4::from(v[3 * k + 2]) * dt,
                            Vec4::from(v[3 * k1 + 1]),
                            Vec4::from(v[3 * k1]) * dt,
                            u,
                        );
                        Quat::from_vec4(q).normalize()
                    }
                }
            }
        }
    }
}

fn sample_vec(v: &[Vec3], interp: Interp, k: usize, k1: usize, u: f32, dt: f32) -> Vec3 {
    match interp {
        Interp::Step => v[k],
        Interp::Linear => v[k].lerp(v[k1], u),
        // 큐빅 스플라인: 키마다 [안쪽 접선, 값, 바깥 접선].
        Interp::Cubic => hermite(
            v[3 * k + 1].extend(0.0),
            v[3 * k + 2].extend(0.0) * dt,
            v[3 * k1 + 1].extend(0.0),
            v[3 * k1].extend(0.0) * dt,
            u,
        )
        .truncate(),
    }
}

fn hermite(p0: Vec4, m0: Vec4, p1: Vec4, m1: Vec4, t: f32) -> Vec4 {
    let (t2, t3) = (t * t, t * t * t);
    p0 * (2.0 * t3 - 3.0 * t2 + 1.0)
        + m0 * (t3 - 2.0 * t2 + t)
        + p1 * (-2.0 * t3 + 3.0 * t2)
        + m1 * (t3 - t2)
}

/// 파일을 읽는다. `.model.ron` 원본이면 그 자리에서 `.glb` 로 빌드해 읽는다.
pub fn load(path: &Path) -> Result<Model, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if name.ends_with(".model.ron") {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let built = worldcanvas::mesh3d::build(&text).map_err(|e| e.to_string())?;
        return load_glb(&built.glb);
    }
    let (doc, buffers, images) = gltf::import(path).map_err(|e| e.to_string())?;
    from_gltf(&doc, &buffers, &images)
}

pub fn load_glb(bytes: &[u8]) -> Result<Model, String> {
    let (doc, buffers, images) = gltf::import_slice(bytes).map_err(|e| e.to_string())?;
    from_gltf(&doc, &buffers, &images)
}

fn from_gltf(
    doc: &gltf::Document,
    buffers: &[gltf::buffer::Data],
    images: &[gltf::image::Data],
) -> Result<Model, String> {
    let scene = doc
        .default_scene()
        .or_else(|| doc.scenes().next())
        .ok_or("장면(scene)이 없음")?;
    let get = |b: gltf::Buffer| buffers.get(b.index()).map(|d| &d.0[..]);

    let mut nodes: Vec<Node> = doc
        .nodes()
        .map(|n| {
            let (t, r, s) = n.transform().decomposed();
            Node {
                parent: None,
                rest: Trs {
                    t: Vec3::from(t),
                    r: Quat::from_array(r),
                    s: Vec3::from(s),
                },
            }
        })
        .collect();
    for n in doc.nodes() {
        for c in n.children() {
            nodes[c.index()].parent = Some(n.index());
        }
    }
    // 장면에 속한 노드만, 부모 먼저.
    let mut order = Vec::new();
    let mut stack: Vec<gltf::Node> = scene.nodes().collect();
    stack.reverse();
    while let Some(n) = stack.pop() {
        order.push(n.index());
        let mut kids: Vec<gltf::Node> = n.children().collect();
        kids.reverse();
        stack.extend(kids);
    }

    let skins = doc
        .skins()
        .map(|s| {
            let joints: Vec<usize> = s.joints().map(|j| j.index()).collect();
            let inverse_bind = s
                .reader(get)
                .read_inverse_bind_matrices()
                .map(|it| it.map(|m| Mat4::from_cols_array_2d(&m)).collect())
                .unwrap_or_else(|| vec![Mat4::IDENTITY; joints.len()]);
            Skin {
                joints,
                inverse_bind,
            }
        })
        .collect();

    let mut meshes = Vec::new();
    for &i in &order {
        let node = doc.nodes().nth(i).ok_or("노드 번호 오류")?;
        let Some(mesh) = node.mesh() else { continue };
        let skin = node.skin().map(|s| s.index());
        for prim in mesh.primitives() {
            if prim.mode() != gltf::mesh::Mode::Triangles {
                continue;
            }
            if let Some(m) = primitive(&prim, i, skin, buffers) {
                meshes.push(m);
            }
        }
    }
    if meshes.is_empty() {
        return Err("그릴 메시가 없음".into());
    }

    let clips = doc
        .animations()
        .enumerate()
        .map(|(k, a)| clip(&a, k, buffers))
        .collect();

    let mut model = Model {
        meshes,
        textures: images.iter().map(to_rgba).collect(),
        nodes,
        order,
        skins,
        clips,
        min: Vec3::splat(f32::MAX),
        max: Vec3::splat(f32::MIN),
    };
    let pose = model.pose(None, 0.0);
    let (mut lo, mut hi) = (model.min, model.max);
    for m in &model.meshes {
        for v in &m.vertices {
            let p = model.posed_position(m, v, &pose);
            lo = lo.min(p);
            hi = hi.max(p);
        }
    }
    (model.min, model.max) = (lo, hi);
    Ok(model)
}

fn clip(a: &gltf::Animation, k: usize, buffers: &[gltf::buffer::Data]) -> Clip {
    use gltf::animation::util::ReadOutputs;
    let mut channels = Vec::new();
    let mut duration = 0f32;
    for ch in a.channels() {
        let reader = ch.reader(|b| buffers.get(b.index()).map(|d| &d.0[..]));
        let Some(times) = reader.read_inputs().map(Iterator::collect::<Vec<f32>>) else {
            continue;
        };
        let values = match reader.read_outputs() {
            Some(ReadOutputs::Translations(it)) => Values::T(it.map(Vec3::from).collect()),
            Some(ReadOutputs::Scales(it)) => Values::S(it.map(Vec3::from).collect()),
            Some(ReadOutputs::Rotations(r)) => {
                Values::R(r.into_f32().map(Quat::from_array).collect())
            }
            // 모프 타깃 가중치는 아직 쓰지 않는다.
            _ => continue,
        };
        let interp = match ch.sampler().interpolation() {
            gltf::animation::Interpolation::Step => Interp::Step,
            gltf::animation::Interpolation::Linear => Interp::Linear,
            gltf::animation::Interpolation::CubicSpline => Interp::Cubic,
        };
        let need = if interp == Interp::Cubic {
            times.len() * 3
        } else {
            times.len()
        };
        let have = match &values {
            Values::T(v) | Values::S(v) => v.len(),
            Values::R(v) => v.len(),
        };
        if have < need {
            continue;
        }
        duration = duration.max(times.last().copied().unwrap_or(0.0));
        channels.push(Channel {
            node: ch.target().node().index(),
            interp,
            times,
            values,
        });
    }
    Clip {
        name: a.name().map_or_else(|| format!("clip {k}"), str::to_owned),
        duration,
        channels,
    }
}

fn primitive(
    prim: &gltf::Primitive,
    node: usize,
    skin: Option<usize>,
    buffers: &[gltf::buffer::Data],
) -> Option<Mesh> {
    let reader = prim.reader(|b| buffers.get(b.index()).map(|d| &d.0[..]));
    let positions: Vec<[f32; 3]> = reader.read_positions()?.collect();
    let n = positions.len();
    let normals: Option<Vec<[f32; 3]>> = reader.read_normals().map(Iterator::collect);
    let uvs: Option<Vec<[f32; 2]>> = reader.read_tex_coords(0).map(|t| t.into_f32().collect());
    let colors: Option<Vec<[f32; 4]>> = reader.read_colors(0).map(|c| c.into_rgba_f32().collect());
    let joints: Option<Vec<[u16; 4]>> = reader.read_joints(0).map(|j| j.into_u16().collect());
    let weights: Option<Vec<[f32; 4]>> = reader.read_weights(0).map(|w| w.into_f32().collect());
    let indices: Vec<u32> = match reader.read_indices() {
        Some(i) => i.into_u32().collect(),
        None => (0..n as u32).collect(),
    };
    // 관절 정보가 다 있어야 스킨으로 그린다.
    let skin = skin.filter(|_| joints.is_some() && weights.is_some());

    let pbr = prim.material().pbr_metallic_roughness();
    let factor = pbr.base_color_factor();
    let texture = pbr
        .base_color_texture()
        .map(|info| info.texture().source().index());

    let mut vertices: Vec<Vertex> = (0..n)
        .map(|i| {
            let c = colors.as_ref().map_or([1.0; 4], |cs| cs[i]);
            let (j, w) = match (&joints, &weights) {
                (Some(j), Some(w)) if skin.is_some() => {
                    let w = w[i];
                    let sum: f32 = w.iter().sum();
                    let w = if sum > 0.0 {
                        w.map(|x| x / sum)
                    } else {
                        [1.0, 0.0, 0.0, 0.0]
                    };
                    (j[i].map(u32::from), w)
                }
                _ => ([0; 4], [0.0; 4]),
            };
            Vertex {
                pos: positions[i],
                normal: normals.as_ref().map_or([0.0; 3], |ns| ns[i]),
                uv: uvs.as_ref().map_or([0.0; 2], |u| u[i]),
                color: [
                    c[0] * factor[0],
                    c[1] * factor[1],
                    c[2] * factor[2],
                    c[3] * factor[3],
                ],
                joints: j,
                weights: w,
            }
        })
        .collect();
    let mut indices = indices;
    if normals.is_none() {
        (vertices, indices) = flat_normals(&vertices, &indices);
    }
    Some(Mesh {
        vertices,
        indices,
        texture,
        node,
        skin,
    })
}

/// 법선이 없는 메시 — glTF 규약대로 평면 법선. 삼각형마다 정점을 나눈다.
fn flat_normals(vertices: &[Vertex], indices: &[u32]) -> (Vec<Vertex>, Vec<u32>) {
    let mut out = Vec::with_capacity(indices.len());
    for tri in indices.chunks_exact(3) {
        let Some(vs) = tri
            .iter()
            .map(|&i| vertices.get(i as usize).copied())
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        let (a, b, c) = (
            Vec3::from(vs[0].pos),
            Vec3::from(vs[1].pos),
            Vec3::from(vs[2].pos),
        );
        let n: [f32; 3] = (b - a).cross(c - a).normalize_or(Vec3::Y).into();
        out.extend(vs.into_iter().map(|mut v| {
            v.normal = n;
            v
        }));
    }
    let idx = (0..out.len() as u32).collect();
    (out, idx)
}

fn to_rgba(img: &gltf::image::Data) -> Texture {
    use gltf::image::Format;
    let px = &img.pixels;
    let rgba: Vec<u8> = match img.format {
        Format::R8G8B8A8 => px.clone(),
        Format::R8G8B8 => px
            .chunks_exact(3)
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect(),
        Format::R8G8 => px
            .chunks_exact(2)
            .flat_map(|c| [c[0], c[0], c[0], c[1]])
            .collect(),
        Format::R8 => px.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        Format::R16G16B16A16 => px.chunks_exact(2).map(|c| c[1]).collect(),
        Format::R16G16B16 => px
            .chunks_exact(6)
            .flat_map(|c| [c[1], c[3], c[5], 255])
            .collect(),
        _ => vec![255; (img.width * img.height * 4) as usize],
    };
    Texture {
        width: img.width,
        height: img.height,
        rgba,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Model {
        load(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/models")
                .join(name),
        )
        .unwrap()
    }

    #[test]
    fn loads_model_ron_example() {
        let m = fixture("robot.model.ron");
        assert!(!m.skins.is_empty() && !m.clips.is_empty());
        assert!(m.triangle_count() > 100);
        // 클립 중간 자세가 기본 자세와 달라야 한다 (애니메이션이 뼈에 걸렸는가).
        let mesh = &m.meshes[0];
        let moved = mesh.vertices.iter().any(|v| {
            let a = m.posed_position(mesh, v, &m.pose(Some(0), 0.0));
            let b = m.posed_position(mesh, v, &m.pose(Some(0), m.clips[0].duration * 0.25));
            (a - b).length() > 0.01
        });
        assert!(moved);
    }

    #[test]
    fn loads_static_fixture() {
        let m = fixture("primitives.gltf");
        assert!(m.triangle_count() >= 12);
        assert!(m.radius() > 0.5);
        assert!(m.meshes.iter().all(|mesh| {
            mesh.vertices
                .iter()
                .all(|v| Vec3::from(v.normal).length() > 0.9)
        }));
    }

    #[test]
    fn skinned_fixture_bends() {
        let m = fixture("skinned_arm.gltf");
        assert_eq!(m.skins.len(), 1);
        assert_eq!(m.clips.len(), 1);
        let clip = &m.clips[0];
        assert!((clip.duration - 2.0).abs() < 1e-4);
        let mesh = &m.meshes[0];
        let top = mesh
            .vertices
            .iter()
            .max_by(|a, b| a.pos[1].total_cmp(&b.pos[1]))
            .unwrap();
        // 기본 자세: 꼭대기는 위(Y)에 있다.
        let rest = m.posed_position(mesh, top, &m.pose(Some(0), 0.0));
        assert!(rest.y > 1.5 && rest.x.abs() < 0.3, "{rest}");
        // 1초: 위쪽 뼈가 Z 축으로 90도 — 꼭대기가 옆으로 눕는다.
        let bent = m.posed_position(mesh, top, &m.pose(Some(0), 1.0));
        assert!(bent.y < 1.4 && bent.x.abs() > 0.6, "{bent}");
        assert_eq!(m.bone_lines(&m.pose(None, 0.0)).len(), 1);
    }
}
