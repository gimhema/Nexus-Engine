//! glTF 2.0 (.glb / .gltf) · VRM (.vrm) 로더 — 노드 계층·스킨·애니메이션·재질·모프(표정)까지 읽는다.
//!
//! glTF 는 블렌더가 기본으로 읽고 쓰고, 3ds Max 도 2023 이후 가져오기·내보내기를 지원한다.
//! VRM 은 glTF 바이너리에 애니 아바타용 확장(표정·MToon 툰 재질)을 더한 형식이다 (VRoid Studio 등).
//! 0.x(`VRM`) 와 1.0(`VRMC_vrm`·`VRMC_materials_mtoon`) 을 둘 다 읽는다.
//!
//! 메시 정점은 자기 노드 공간 그대로 두고, 매 프레임 [`Model::pose`] 가 노드 전역 행렬과
//! 관절 행렬을 계산한다. 스킨 메시는 셰이더가 관절 행렬로 정점을 옮긴다 (GPU 스키닝).
//! 모프(블렌드셰이프)는 가중치가 바뀔 때 CPU 에서 정점에 더해 다시 올린다.

use std::path::Path;

use glam::{Mat4, Quat, Vec3, Vec4};
use serde_json::Value;

/// 정점 — 위치·법선·접선·UV·정점색·관절 4개와 가중치.
/// 법선이 0 이면 셰이더가 조명 없이 색만 쓴다 (격자선·뼈대선).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub tangent: [f32; 4],
    pub uv: [f32; 2],
    pub color: [f32; 4],
    pub joints: [u32; 4],
    pub weights: [f32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AlphaMode {
    Opaque,
    /// 알파가 기준값 미만이면 버린다 (머리카락 끝·속눈썹).
    Mask(f32),
    /// 반투명 — 불투명 뒤에 먼 것부터 그린다.
    Blend,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutlineMode {
    None,
    /// 두께가 월드 단위(미터).
    World,
    /// 두께가 화면 높이 비율 — 멀어도 같은 굵기.
    Screen,
}

/// MToon(VRM 툰 재질) 설정.
#[derive(Clone, Copy, Debug)]
pub struct Toon {
    /// 그늘 색 (선형).
    pub shade: [f32; 3],
    pub shade_tex: Option<usize>,
    /// 명암 경계를 옮긴다 (-1..1, 음수면 밝은 쪽이 넓어짐).
    pub shift: f32,
    /// 경계 날카로움 (0 부드러움 .. 1 칼같음).
    pub toony: f32,
    pub rim: [f32; 3],
    pub rim_power: f32,
    pub outline: OutlineMode,
    pub outline_width: f32,
    pub outline_color: [f32; 3],
}

#[derive(Clone, Debug)]
pub struct Material {
    pub name: String,
    /// 기본색 (선형 RGBA).
    pub base: [f32; 4],
    pub base_tex: Option<usize>,
    pub normal_tex: Option<usize>,
    pub normal_scale: f32,
    pub emissive: [f32; 3],
    pub emissive_tex: Option<usize>,
    pub alpha: AlphaMode,
    pub double_sided: bool,
    /// 조명 없이 색 그대로 (KHR_materials_unlit · MToon 이 아닌 VRM Unlit).
    pub unlit: bool,
    pub toon: Option<Toon>,
    /// 기본색 텍스처를 확대할 때 뭉개지 않는다 (도트 — glTF 샘플러 magFilter NEAREST).
    pub nearest: bool,
    /// 반투명 그리기 순서 (작을수록 먼저).
    pub render_order: i32,
    /// 앞머리 뒤에 가려진 눈썹·속눈썹 비침 투명도 (0 = 끔).
    pub over_hair: f32,
    /// 머리카락 엔젤링 광택 (선형 rgb, w = 날카로움; w == 0 이면 끔).
    pub hair_shine: [f32; 4],
    /// UV v=0(뿌리) → 1(끝) 외곽선 페이드 시작점 (0 = 전체 균일).
    pub outline_fade: f32,
    /// 앞머리·애교머리가 얼굴에 실시간 스텐실 그림자를 드리운다.
    pub cast_hair_shadow: bool,
    /// 얼굴이 받는 앞머리 그림자 색 (선형 RGBA; None 이면 받지 않음).
    pub hair_shadow_color: Option<[f32; 4]>,
    /// 애니풍 2D SDF 얼굴 그림자 맵 사용 (`shade_tex` 를 선형 SDF 로 읽는다).
    pub face_sdf: bool,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            name: String::new(),
            base: [1.0; 4],
            base_tex: None,
            normal_tex: None,
            normal_scale: 1.0,
            emissive: [0.0; 3],
            emissive_tex: None,
            alpha: AlphaMode::Opaque,
            double_sided: false,
            unlit: false,
            toon: None,
            nearest: false,
            render_order: 0,
            over_hair: 0.0,
            hair_shine: [0.0; 4],
            outline_fade: 0.0,
            cast_hair_shadow: false,
            hair_shadow_color: None,
            face_sdf: false,
        }
    }
}

/// 모프 타깃 하나 — 정점마다 위치·법선 변위.
#[derive(Debug, Default)]
pub struct MorphTarget {
    pub pos: Vec<[f32; 3]>,
    pub normal: Vec<[f32; 3]>,
}

#[derive(Debug)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub material: usize,
    /// 이 메시가 달린 노드.
    pub node: usize,
    /// glTF mesh 번호 — 같은 mesh 의 프리미티브는 모프 가중치를 공유한다.
    pub gltf_mesh: usize,
    /// 스킨 번호 — 있으면 노드 변환 대신 관절 행렬로 옮긴다.
    pub skin: Option<usize>,
    pub morphs: Vec<MorphTarget>,
    /// glTF mesh 이름 (없으면 `메시 3`) — 부품 정보가 없는 외부 모델의 주석 이름.
    pub label: String,
    /// `.model.ron` 부품 정점 범위 (`extras.worldcanvas.parts`). 외부 모델은 비어 있다.
    pub parts: Vec<PartRange>,
}

/// 원본 부품 하나가 차지한 정점 범위.
#[derive(Clone, Debug)]
pub struct PartRange {
    pub name: String,
    pub start: usize,
    pub count: usize,
    pub bone: Option<String>,
}

/// 광선이 맞힌 삼각형.
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub mesh: usize,
    /// 삼각형 번호 (`indices` 의 3개 묶음).
    pub tri: usize,
    /// 무게중심 좌표 — 자세가 바뀌어도 같은 표면 점을 따라간다.
    pub bary: [f32; 3],
    pub pos: Vec3,
    /// 광선 원점에서의 거리 (광선 방향 길이 단위).
    pub t: f32,
}

/// RGBA8 텍스처 (sRGB 인지 선형인지는 쓰는 곳이 정한다).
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

/// 모프 가중치 묶음 — glTF mesh 마다 타깃 가중치.
#[derive(Clone, Debug)]
pub struct MorphGroup {
    pub gltf_mesh: usize,
    /// 표시 이름 (mesh 이름).
    pub name: String,
    pub target_names: Vec<String>,
    pub defaults: Vec<f32>,
}

/// 스프링 본 꼬리 — 다음 관절, 또는 관절 공간의 가상 끝점.
#[derive(Clone, Copy, Debug)]
pub enum Tail {
    Node(usize),
    Virtual(Vec3),
}

/// 흔들리는 관절 하나 (VRM springBone 과 같은 식).
#[derive(Clone, Debug)]
pub struct SpringJoint {
    pub node: usize,
    pub tail: Tail,
    pub stiffness: f32,
    pub drag: f32,
    /// 중력 방향 × 세기.
    pub gravity: Vec3,
    pub radius: f32,
    pub colliders: Vec<usize>,
}

/// 구(또는 캡슐) 충돌체 — 노드 공간 위치.
#[derive(Clone, Copy, Debug)]
pub struct Collider {
    pub node: usize,
    pub offset: Vec3,
    pub radius: f32,
    pub tail: Option<Vec3>,
}

/// 스프링 본 시뮬레이션 상태 — 관절마다 (지금 꼬리, 이전 꼬리) 월드 위치.
#[derive(Debug, Default)]
pub struct SpringState {
    tails: Vec<(Vec3, Vec3)>,
}

impl SpringState {
    pub fn reset(&mut self) {
        self.tails.clear();
    }
}

/// 표정 — 여러 모프에 가중치를 건다 (VRM).
#[derive(Clone, Debug)]
pub struct Expression {
    pub name: String,
    /// (glTF mesh, 타깃 번호, 가중치 0..1)
    pub binds: Vec<(usize, usize, f32)>,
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
    /// 모프 가중치 — 키마다 타깃 수만큼.
    W(Vec<f32>),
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
    pub materials: Vec<Material>,
    pub textures: Vec<Texture>,
    pub nodes: Vec<Node>,
    /// 노드 → glTF mesh 번호.
    node_mesh: Vec<Option<usize>>,
    /// 부모가 먼저 오는 순서 — 전역 행렬을 한 번에 계산한다.
    order: Vec<usize>,
    pub skins: Vec<Skin>,
    pub clips: Vec<Clip>,
    pub morph_groups: Vec<MorphGroup>,
    pub expressions: Vec<Expression>,
    pub springs: Vec<SpringJoint>,
    pub colliders: Vec<Collider>,
    /// VRM 이면 "VRM 0.x" / "VRM 1.0".
    pub format: String,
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
    /// glTF mesh 번호 → 모프 가중치 (애니메이션이 건 것만).
    pub morph: Vec<(usize, Vec<f32>)>,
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
        let (local, morph) = self.locals(clip, time);
        let global = self.globals(&local);
        self.finish_pose(global, morph)
    }

    /// 스프링 본까지 적용한 자세 — `dt` 초만큼 시뮬레이션을 진행한다.
    pub fn pose_spring(
        &self,
        clip: Option<usize>,
        time: f32,
        state: &mut SpringState,
        dt: f32,
    ) -> Pose {
        let (anim, morph) = self.locals(clip, time);
        if self.springs.is_empty() {
            let global = self.globals(&anim);
            return self.finish_pose(global, morph);
        }
        let fresh = state.tails.len() != self.springs.len();
        if fresh {
            state.tails = vec![(Vec3::ZERO, Vec3::ZERO); self.springs.len()];
        }
        let dt = dt.clamp(0.0, 0.1);
        let steps = ((dt * 60.0).ceil() as usize).max(1);
        let h = dt / steps as f32;
        let mut local = anim.clone();
        let mut global = self.globals(&local);
        for step in 0..steps {
            local.clone_from(&anim);
            global = self.globals(&local);
            for (i, sj) in self.springs.iter().enumerate() {
                let gj = global[sj.node];
                let (_, rot_j, head) = gj.to_scale_rotation_translation();
                let tail_local = match sj.tail {
                    Tail::Node(c) => self.nodes[c].rest.t,
                    Tail::Virtual(o) => o,
                };
                let rest_tail = gj.transform_point3(tail_local);
                let len = (rest_tail - head).length().max(1e-5);
                let d_rest = (rest_tail - head) / len;
                let (cur, prev) = &mut state.tails[i];
                if fresh && step == 0 {
                    *cur = rest_tail;
                    *prev = rest_tail;
                }
                let inertia = (*cur - *prev) * (1.0 - sj.drag);
                let mut next = *cur + inertia + d_rest * sj.stiffness * h + sj.gravity * h;
                next = head + (next - head).normalize_or(d_rest) * len;
                for &ci in &sj.colliders {
                    let Some(c) = self.colliders.get(ci) else {
                        continue;
                    };
                    let g = global[c.node];
                    let a = g.transform_point3(c.offset);
                    let center = match c.tail {
                        Some(t) => {
                            let b = g.transform_point3(t);
                            let ab = b - a;
                            let t = ((next - a).dot(ab) / ab.length_squared().max(1e-12))
                                .clamp(0.0, 1.0);
                            a + ab * t
                        }
                        None => a,
                    };
                    let min = c.radius + sj.radius;
                    let d = next - center;
                    if d.length() < min {
                        next = center + d.normalize_or(Vec3::Y) * min;
                        next = head + (next - head).normalize_or(d_rest) * len;
                    }
                }
                *prev = *cur;
                *cur = next;
                let d_new = ((next - head) / len).normalize_or(d_rest);
                let delta = Quat::from_rotation_arc(d_rest, d_new);
                let parent_rot = self.nodes[sj.node].parent.map_or(Quat::IDENTITY, |p| {
                    global[p].to_scale_rotation_translation().1
                });
                local[sj.node].r = (parent_rot.inverse() * delta * rot_j).normalize();
                global = self.globals(&local);
            }
        }
        self.finish_pose(global, morph)
    }

    fn locals(&self, clip: Option<usize>, time: f32) -> (Vec<Trs>, Vec<(usize, Vec<f32>)>) {
        let mut local: Vec<Trs> = self.nodes.iter().map(|n| n.rest).collect();
        let mut morph = Vec::new();
        if let Some(c) = clip.and_then(|c| self.clips.get(c)) {
            for ch in &c.channels {
                if let Values::W(_) = ch.values {
                    if let Some(Some(m)) = self.node_mesh.get(ch.node) {
                        let n = self
                            .morph_groups
                            .iter()
                            .find(|g| g.gltf_mesh == *m)
                            .map_or(0, |g| g.defaults.len());
                        if n > 0 {
                            morph.push((*m, ch.weights(time, n)));
                        }
                    }
                } else {
                    ch.apply(time, &mut local[ch.node]);
                }
            }
        }
        (local, morph)
    }

    fn globals(&self, local: &[Trs]) -> Vec<Mat4> {
        let mut global = vec![Mat4::IDENTITY; self.nodes.len()];
        for &i in &self.order {
            let m = local[i].matrix();
            global[i] = match self.nodes[i].parent {
                Some(p) => global[p] * m,
                None => m,
            };
        }
        global
    }

    fn finish_pose(&self, global: Vec<Mat4>, morph: Vec<(usize, Vec<f32>)>) -> Pose {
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
        Pose {
            global,
            joints,
            morph,
        }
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

    /// 정점 하나의 최종 위치 — 모프 가중치를 더하고 자세를 적용한다.
    fn vertex_world(&self, mesh: &Mesh, vi: usize, weights: Option<&[f32]>, pose: &Pose) -> Vec3 {
        let mut v = mesh.vertices[vi];
        if let Some(ws) = weights {
            for (t, &w) in mesh.morphs.iter().zip(ws) {
                if w.abs() < 1e-4 {
                    continue;
                }
                if let Some(d) = t.pos.get(vi) {
                    for (p, dp) in v.pos.iter_mut().zip(d) {
                        *p += dp * w;
                    }
                }
            }
        }
        self.posed_position(mesh, &v, pose)
    }

    /// 메시 정점 전부의 최종 위치 (모프·자세 적용).
    pub fn world_vertices(
        &self,
        mesh: usize,
        pose: &Pose,
        morph: &[(usize, Vec<f32>)],
    ) -> Vec<Vec3> {
        let m = &self.meshes[mesh];
        let weights = morph
            .iter()
            .find(|(g, _)| *g == m.gltf_mesh)
            .map(|(_, w)| w.as_slice());
        (0..m.vertices.len())
            .map(|vi| self.vertex_world(m, vi, weights, pose))
            .collect()
    }

    /// 반투명(`Blend`) 재질 — 실루엣 비교에서 뺀다 (볼터치·눈 그림 판·그림자 판).
    pub fn is_blend(&self, mesh: usize) -> bool {
        self.materials
            .get(self.meshes[mesh].material)
            .is_some_and(|m| m.alpha == AlphaMode::Blend)
    }

    /// 광선(원점 `o`, 방향 `d`)이 처음 맞히는 표면. `morph` 는 그릴 때와 같은 최종 가중치.
    pub fn raycast(
        &self,
        pose: &Pose,
        morph: &[(usize, Vec<f32>)],
        o: Vec3,
        d: Vec3,
    ) -> Option<Hit> {
        let mut best: Option<Hit> = None;
        for (mi, mesh) in self.meshes.iter().enumerate() {
            let weights = morph
                .iter()
                .find(|(m, _)| *m == mesh.gltf_mesh)
                .map(|(_, w)| w.as_slice());
            let world: Vec<Vec3> = (0..mesh.vertices.len())
                .map(|vi| self.vertex_world(mesh, vi, weights, pose))
                .collect();
            for (ti, t) in mesh.indices.chunks_exact(3).enumerate() {
                let [a, b, c] = [t[0] as usize, t[1] as usize, t[2] as usize];
                let (Some(&pa), Some(&pb), Some(&pc)) = (world.get(a), world.get(b), world.get(c))
                else {
                    continue;
                };
                let Some((dist, u, v)) = ray_triangle(o, d, pa, pb, pc) else {
                    continue;
                };
                if best.is_some_and(|h| h.t <= dist) {
                    continue;
                }
                // 투명한 곳(눈 그림 판의 빈 부분·머리카락 끝)은 뚫고 지나간다.
                if !self.opaque_at(mesh, [a, b, c], [1.0 - u - v, u, v]) {
                    continue;
                }
                best = Some(Hit {
                    mesh: mi,
                    tri: ti,
                    bary: [1.0 - u - v, u, v],
                    pos: o + d * dist,
                    t: dist,
                });
            }
        }
        best
    }

    /// 표면 점이 보이는가 — 재질 알파 × 텍스처 알파 × 정점색 알파를 기준값과 비교한다.
    fn opaque_at(&self, mesh: &Mesh, tri: [usize; 3], bary: [f32; 3]) -> bool {
        let Some(mat) = self.materials.get(mesh.material) else {
            return true;
        };
        let cutoff = match mat.alpha {
            AlphaMode::Opaque => return true,
            AlphaMode::Mask(c) => c,
            AlphaMode::Blend => 0.1,
        };
        let mut uv = [0.0f32; 2];
        let mut vc = 0.0;
        for (k, &vi) in tri.iter().enumerate() {
            let v = &mesh.vertices[vi];
            uv[0] += v.uv[0] * bary[k];
            uv[1] += v.uv[1] * bary[k];
            vc += v.color[3] * bary[k];
        }
        let tex = mat
            .base_tex
            .and_then(|t| self.textures.get(t))
            .filter(|t| t.width > 0 && t.height > 0)
            .map_or(1.0, |t| {
                let x = (uv[0].rem_euclid(1.0) * t.width as f32) as u32;
                let y = (uv[1].rem_euclid(1.0) * t.height as f32) as u32;
                let i = (y.min(t.height - 1) * t.width + x.min(t.width - 1)) as usize * 4 + 3;
                t.rgba.get(i).map_or(1.0, |&a| f32::from(a) / 255.0)
            });
        mat.base[3] * tex * vc >= cutoff
    }

    /// 맞힌 삼각형의 지금 자세 위치 (모델이 다시 빌드되어 삼각형이 없으면 `None`).
    pub fn surface_point(
        &self,
        pose: &Pose,
        morph: &[(usize, Vec<f32>)],
        mesh: usize,
        tri: usize,
        bary: [f32; 3],
    ) -> Option<Vec3> {
        let m = self.meshes.get(mesh)?;
        let t = m.indices.get(tri * 3..tri * 3 + 3)?;
        let weights = morph
            .iter()
            .find(|(g, _)| *g == m.gltf_mesh)
            .map(|(_, w)| w.as_slice());
        let mut p = Vec3::ZERO;
        for (k, &vi) in t.iter().enumerate() {
            let vi = vi as usize;
            if vi >= m.vertices.len() {
                return None;
            }
            p += self.vertex_world(m, vi, weights, pose) * bary[k];
        }
        Some(p)
    }

    /// 삼각형이 속한 부품 (이름, 뼈). 부품 정보가 없으면 메시 이름.
    pub fn part_at(&self, mesh: usize, tri: usize) -> (String, Option<String>) {
        let Some(m) = self.meshes.get(mesh) else {
            return (String::new(), None);
        };
        let vi = m.indices.get(tri * 3).map_or(0, |&i| i as usize);
        m.parts
            .iter()
            .find(|p| (p.start..p.start + p.count).contains(&vi))
            .map_or_else(
                || (m.label.clone(), None),
                |p| (p.name.clone(), p.bone.clone()),
            )
    }

    /// 이름이 같은 부품에서 `near` 에 가장 가까운 정점을 지나는 삼각형 — 다시 빌드된 뒤 핀을 옮겨 붙인다.
    pub fn reanchor(
        &self,
        pose: &Pose,
        morph: &[(usize, Vec<f32>)],
        part: &str,
        near: Vec3,
    ) -> Option<(usize, usize, [f32; 3])> {
        let mut best: Option<(f32, usize, usize, [f32; 3])> = None;
        for (mi, m) in self.meshes.iter().enumerate() {
            let Some(range) = m.parts.iter().find(|p| p.name == part) else {
                continue;
            };
            let weights = morph
                .iter()
                .find(|(g, _)| *g == m.gltf_mesh)
                .map(|(_, w)| w.as_slice());
            let span = range.start..(range.start + range.count).min(m.vertices.len());
            for (ti, t) in m.indices.chunks_exact(3).enumerate() {
                for (k, &vi) in t.iter().enumerate() {
                    let vi = vi as usize;
                    if !span.contains(&vi) {
                        continue;
                    }
                    let dist = self
                        .vertex_world(m, vi, weights, pose)
                        .distance_squared(near);
                    if best.is_none_or(|b| dist < b.0) {
                        let mut bary = [0.0; 3];
                        bary[k] = 1.0;
                        best = Some((dist, mi, ti, bary));
                    }
                }
            }
        }
        best.map(|(_, mi, ti, bary)| (mi, ti, bary))
    }

    /// 모프 가중치를 더한 정점. 가중치가 모두 0 이면 원래 정점 그대로.
    pub fn morphed_vertices(&self, mesh: &Mesh, weights: &[f32]) -> Vec<Vertex> {
        let mut out = mesh.vertices.clone();
        for (t, &w) in mesh.morphs.iter().zip(weights) {
            if w.abs() < 1e-4 {
                continue;
            }
            for (i, v) in out.iter_mut().enumerate() {
                if let Some(d) = t.pos.get(i) {
                    for (p, dp) in v.pos.iter_mut().zip(d) {
                        *p += dp * w;
                    }
                }
                if let Some(d) = t.normal.get(i) {
                    for (n, dn) in v.normal.iter_mut().zip(d) {
                        *n += dn * w;
                    }
                }
            }
        }
        out
    }
}

impl Channel {
    fn key(&self, time: f32) -> (usize, usize, f32, f32) {
        let n = self.times.len();
        let t = time.clamp(self.times[0], self.times[n - 1]);
        let k = self.times.partition_point(|&x| x <= t).clamp(1, n) - 1;
        let k1 = (k + 1).min(n - 1);
        let dt = self.times[k1] - self.times[k];
        let u = if dt > 0.0 {
            (t - self.times[k]) / dt
        } else {
            0.0
        };
        (k, k1, u, dt)
    }

    fn apply(&self, time: f32, trs: &mut Trs) {
        if self.times.is_empty() {
            return;
        }
        let (k, k1, u, dt) = self.key(time);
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
            Values::W(_) => {}
        }
    }

    /// 모프 가중치 채널 — 타깃 `n` 개.
    fn weights(&self, time: f32, n: usize) -> Vec<f32> {
        let Values::W(v) = &self.values else {
            return vec![0.0; n];
        };
        if self.times.is_empty() {
            return vec![0.0; n];
        }
        let (k, k1, u, _) = self.key(time);
        let at = |key: usize, i: usize| {
            let idx = if self.interp == Interp::Cubic {
                (3 * key + 1) * n + i
            } else {
                key * n + i
            };
            v.get(idx).copied().unwrap_or(0.0)
        };
        (0..n)
            .map(|i| match self.interp {
                Interp::Step => at(k, i),
                _ => at(k, i) + (at(k1, i) - at(k, i)) * u,
            })
            .collect()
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
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    if name.ends_with(".model.ron") {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let dir = path.parent().unwrap_or(Path::new("."));
        let built = worldcanvas::mesh3d::build_at(&text, dir).map_err(|e| e.to_string())?;
        return load_glb(&built.glb);
    }
    if name.ends_with(".gltf") {
        // 외부 버퍼·그림 파일을 상대 경로로 찾아야 하므로 경로로 읽는다.
        let text = std::fs::read(path).map_err(|e| e.to_string())?;
        let raw: Value = serde_json::from_slice(&text).map_err(|e| e.to_string())?;
        let (doc, buffers, images) = gltf::import(path).map_err(|e| e.to_string())?;
        return from_gltf(&doc, &buffers, &images, &raw);
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    load_glb(&bytes)
}

/// glTF 바이너리(.glb·.vrm) 바이트.
pub fn load_glb(bytes: &[u8]) -> Result<Model, String> {
    let raw = glb_json(bytes).unwrap_or(Value::Null);
    let (doc, buffers, images) = gltf::import_slice(bytes).map_err(|e| e.to_string())?;
    from_gltf(&doc, &buffers, &images, &raw)
}

/// GLB 의 JSON 조각 — 확장(VRM·MToon·unlit)을 직접 읽으려고.
fn glb_json(bytes: &[u8]) -> Option<Value> {
    if bytes.get(0..4)? != b"glTF" {
        return serde_json::from_slice(bytes).ok();
    }
    let len = u32::from_le_bytes(bytes.get(12..16)?.try_into().ok()?) as usize;
    if bytes.get(16..20)? != b"JSON" {
        return None;
    }
    serde_json::from_slice(bytes.get(20..20 + len)?).ok()
}

fn from_gltf(
    doc: &gltf::Document,
    buffers: &[gltf::buffer::Data],
    images: &[gltf::image::Data],
    raw: &Value,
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
    let node_mesh: Vec<Option<usize>> = doc.nodes().map(|n| n.mesh().map(|m| m.index())).collect();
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

    let mut materials: Vec<Material> = doc
        .materials()
        .enumerate()
        .map(|(i, m)| material(&m, raw, i))
        .collect();
    // 재질 없는 프리미티브용 기본 재질은 맨 끝에.
    let default_material = materials.len();
    materials.push(Material {
        name: "(기본)".into(),
        ..Default::default()
    });
    apply_vrm0_materials(raw, &mut materials);

    let mut meshes = Vec::new();
    for &i in &order {
        let node = doc.nodes().nth(i).ok_or("노드 번호 오류")?;
        let Some(mesh) = node.mesh() else { continue };
        let skin = node.skin().map(|s| s.index());
        for prim in mesh.primitives() {
            if prim.mode() != gltf::mesh::Mode::Triangles {
                continue;
            }
            let mat = prim.material().index().unwrap_or(default_material);
            if let Some(mut m) = primitive(&prim, i, mesh.index(), skin, mat, buffers) {
                m.label = mesh
                    .name()
                    .map_or_else(|| format!("메시 {}", mesh.index()), str::to_owned);
                // 법선이 없어 정점을 나눴으면 범위가 맞지 않는다.
                if prim.get(&gltf::Semantic::Normals).is_some() {
                    m.parts = raw
                        .pointer(&format!(
                            "/meshes/{}/primitives/{}",
                            mesh.index(),
                            prim.index()
                        ))
                        .map(part_ranges)
                        .unwrap_or_default();
                }
                meshes.push(m);
            }
        }
    }
    if meshes.is_empty() {
        return Err("그릴 메시가 없음".into());
    }

    let morph_groups: Vec<MorphGroup> = doc
        .meshes()
        .filter_map(|m| {
            let count = m.primitives().map(|p| p.morph_targets().count()).max()?;
            if count == 0 {
                return None;
            }
            let names: Vec<String> = raw
                .pointer(&format!("/meshes/{}/extras/targetNames", m.index()))
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .map(|v| v.as_str().unwrap_or("").to_owned())
                        .collect()
                })
                .unwrap_or_default();
            let target_names = (0..count)
                .map(|k| {
                    names
                        .get(k)
                        .filter(|s| !s.is_empty())
                        .cloned()
                        .unwrap_or_else(|| format!("#{k}"))
                })
                .collect();
            let mut defaults: Vec<f32> = m.weights().map(<[f32]>::to_vec).unwrap_or_default();
            defaults.resize(count, 0.0);
            Some(MorphGroup {
                gltf_mesh: m.index(),
                name: m
                    .name()
                    .map_or_else(|| format!("mesh {}", m.index()), str::to_owned),
                target_names,
                defaults,
            })
        })
        .collect();

    let (format, mut expressions) = vrm_expressions(raw, &node_mesh);
    // worldcanvas 원본에서 만든 모델 — 모프 타깃 이름이 곧 표정 (mesh 0).
    if expressions.is_empty()
        && let Some(names) = raw
            .pointer("/extras/worldcanvas/expressions")
            .and_then(Value::as_array)
    {
        expressions = names
            .iter()
            .enumerate()
            .map(|(i, n)| Expression {
                name: n.as_str().unwrap_or("").to_owned(),
                binds: vec![(0, i, 1.0)],
            })
            .collect();
    }

    let clips = doc
        .animations()
        .enumerate()
        .map(|(k, a)| clip(&a, k, buffers))
        .collect();
    let (springs, colliders) = spring_bones(raw, &nodes);

    let mut model = Model {
        meshes,
        materials,
        textures: images.iter().map(to_rgba).collect(),
        nodes,
        node_mesh,
        order,
        skins,
        clips,
        morph_groups,
        expressions,
        springs,
        colliders,
        format,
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

// ---------------------------------------------------------------- 재질

fn arr<const N: usize>(v: Option<&Value>) -> Option<[f32; N]> {
    let a = v?.as_array()?;
    let mut out = [0.0; N];
    for (i, o) in out.iter_mut().enumerate() {
        *o = a.get(i)?.as_f64()? as f32;
    }
    Some(out)
}

fn num(v: Option<&Value>) -> Option<f32> {
    v?.as_f64().map(|x| x as f32)
}

/// 텍스처 정보 `{ "index": t }` → 그림(image) 번호.
fn tex_image(raw: &Value, info: Option<&Value>) -> Option<usize> {
    let t = info?.get("index")?.as_u64()?;
    raw.pointer(&format!("/textures/{t}/source"))?
        .as_u64()
        .map(|s| s as usize)
}

fn material(m: &gltf::Material, raw: &Value, index: usize) -> Material {
    let pbr = m.pbr_metallic_roughness();
    let ext = raw.pointer(&format!("/materials/{index}/extensions"));
    let mut out = Material {
        name: m.name().unwrap_or("").to_owned(),
        base: pbr.base_color_factor(),
        base_tex: pbr
            .base_color_texture()
            .map(|t| t.texture().source().index()),
        normal_tex: m.normal_texture().map(|t| t.texture().source().index()),
        normal_scale: m.normal_texture().map_or(1.0, |t| t.scale()),
        emissive: m.emissive_factor(),
        emissive_tex: m.emissive_texture().map(|t| t.texture().source().index()),
        alpha: match m.alpha_mode() {
            gltf::material::AlphaMode::Opaque => AlphaMode::Opaque,
            gltf::material::AlphaMode::Mask => AlphaMode::Mask(m.alpha_cutoff().unwrap_or(0.5)),
            gltf::material::AlphaMode::Blend => AlphaMode::Blend,
        },
        double_sided: m.double_sided(),
        unlit: ext.is_some_and(|e| e.get("KHR_materials_unlit").is_some()),
        toon: None,
        nearest: pbr.base_color_texture().is_some_and(|t| {
            t.texture().sampler().mag_filter() == Some(gltf::texture::MagFilter::Nearest)
        }),
        render_order: 0,
        over_hair: 0.0,
        hair_shine: [0.0; 4],
        outline_fade: 0.0,
        cast_hair_shadow: false,
        hair_shadow_color: None,
        face_sdf: false,
    };
    if let Some(mt) = ext.and_then(|e| e.get("VRMC_materials_mtoon")) {
        let outline = match mt.get("outlineWidthMode").and_then(Value::as_str) {
            Some("worldCoordinates") => OutlineMode::World,
            Some("screenCoordinates") => OutlineMode::Screen,
            _ => OutlineMode::None,
        };
        if let Some(q) = mt.get("renderQueueOffsetNumber").and_then(Value::as_i64) {
            out.render_order = q as i32;
        }
        out.toon = Some(Toon {
            shade: arr::<3>(mt.get("shadeColorFactor")).unwrap_or([0.0; 3]),
            shade_tex: tex_image(raw, mt.get("shadeMultiplyTexture")),
            shift: num(mt.get("shadingShiftFactor")).unwrap_or(0.0),
            toony: num(mt.get("shadingToonyFactor")).unwrap_or(0.9),
            rim: arr::<3>(mt.get("parametricRimColorFactor")).unwrap_or([0.0; 3]),
            rim_power: num(mt.get("parametricRimFresnelPowerFactor")).unwrap_or(5.0),
            outline,
            outline_width: num(mt.get("outlineWidthFactor")).unwrap_or(0.0),
            outline_color: arr::<3>(mt.get("outlineColorFactor")).unwrap_or([0.0; 3]),
        });
    }
    if let Some(wc) = raw.pointer(&format!("/materials/{index}/extras/worldcanvas")) {
        if let Some(ro) = wc.get("renderOrder").and_then(Value::as_i64) {
            out.render_order = ro as i32;
        }
        if let Some(oh) = num(wc.get("overHair")) {
            out.over_hair = oh.clamp(0.0, 1.0);
        }
        if let Some(hs) = arr::<4>(wc.get("hairShine")) {
            out.hair_shine = hs;
        }
        if let Some(of) = num(wc.get("outlineFade")) {
            out.outline_fade = of.clamp(0.0, 0.99);
        }
        if wc.get("castHairShadow").and_then(Value::as_bool) == Some(true) {
            out.cast_hair_shadow = true;
        }
        if let Some(hc) = arr::<4>(wc.get("hairShadowColor")) {
            out.hair_shadow_color = Some(hc);
        }
        if wc.get("faceSdf").and_then(Value::as_bool) == Some(true) {
            out.face_sdf = true;
        }
    }
    out
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// VRM 0.x — `extensions.VRM.materialProperties[i]` (재질 번호 순서, 이름으로도 맞춘다).
/// 색은 유니티 감마 공간 값이라 선형으로 바꾼다.
fn apply_vrm0_materials(raw: &Value, materials: &mut [Material]) {
    let Some(props) = raw
        .pointer("/extensions/VRM/materialProperties")
        .and_then(Value::as_array)
    else {
        return;
    };
    for (i, p) in props.iter().enumerate() {
        let name = p.get("name").and_then(Value::as_str).unwrap_or("");
        let idx = materials
            .iter()
            .position(|m| !name.is_empty() && m.name == name)
            .unwrap_or(i);
        let Some(m) = materials.get_mut(idx) else {
            continue;
        };
        let shader = p.get("shader").and_then(Value::as_str).unwrap_or("");
        let f = |k: &str| num(p.pointer(&format!("/floatProperties/{k}")));
        let col = |k: &str| {
            arr::<4>(p.pointer(&format!("/vectorProperties/{k}"))).map(|c| {
                [
                    srgb_to_linear(c[0]),
                    srgb_to_linear(c[1]),
                    srgb_to_linear(c[2]),
                ]
            })
        };
        let tex = |k: &str| {
            p.pointer(&format!("/textureProperties/{k}"))
                .and_then(Value::as_u64)
                .and_then(|t| raw.pointer(&format!("/textures/{t}/source"))?.as_u64())
                .map(|s| s as usize)
        };
        if shader.contains("Unlit") {
            m.unlit = true;
            continue;
        }
        if shader != "VRM/MToon" {
            continue;
        }
        // _ShadeToony 0..1, _ShadeShift -1..1 — 1.0 과 뜻이 거의 같다.
        let outline = match f("_OutlineWidthMode").unwrap_or(0.0) as i32 {
            1 => OutlineMode::World,
            2 => OutlineMode::Screen,
            _ => OutlineMode::None,
        };
        // 0.x 외곽선 두께: 월드 모드는 cm, 화면 모드는 화면 높이의 %.
        let width = f("_OutlineWidth").unwrap_or(0.0) * 0.01;
        m.toon = Some(Toon {
            shade: col("_ShadeColor").unwrap_or([0.5; 3]),
            shade_tex: tex("_ShadeTexture"),
            shift: f("_ShadeShift").unwrap_or(0.0),
            toony: f("_ShadeToony").unwrap_or(0.9),
            rim: col("_RimColor").unwrap_or([0.0; 3]),
            rim_power: f("_RimFresnelPower").unwrap_or(5.0),
            outline,
            outline_width: width,
            outline_color: col("_OutlineColor").unwrap_or([0.0; 3]),
        });
    }
}

/// VRM 표정 — 1.0 `VRMC_vrm.expressions` (노드 기준) / 0.x `blendShapeMaster` (mesh 기준, 가중치 0..100).
fn vrm_expressions(raw: &Value, node_mesh: &[Option<usize>]) -> (String, Vec<Expression>) {
    if let Some(ex) = raw.pointer("/extensions/VRMC_vrm/expressions") {
        let mut out = Vec::new();
        for group in ["preset", "custom"] {
            let Some(map) = ex.get(group).and_then(Value::as_object) else {
                continue;
            };
            for (name, e) in map {
                let binds = e
                    .get("morphTargetBinds")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|b| {
                        let node = b.get("node")?.as_u64()? as usize;
                        let mesh = (*node_mesh.get(node)?)?;
                        let index = b.get("index")?.as_u64()? as usize;
                        Some((mesh, index, num(b.get("weight")).unwrap_or(1.0)))
                    })
                    .collect::<Vec<_>>();
                if !binds.is_empty() {
                    out.push(Expression {
                        name: name.clone(),
                        binds,
                    });
                }
            }
        }
        return ("VRM 1.0".into(), out);
    }
    if let Some(groups) = raw
        .pointer("/extensions/VRM/blendShapeMaster/blendShapeGroups")
        .and_then(Value::as_array)
    {
        let out = groups
            .iter()
            .filter_map(|g| {
                let preset = g.get("presetName").and_then(Value::as_str).unwrap_or("");
                let name = g.get("name").and_then(Value::as_str).unwrap_or(preset);
                let binds: Vec<(usize, usize, f32)> = g
                    .get("binds")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|b| {
                        Some((
                            b.get("mesh")?.as_u64()? as usize,
                            b.get("index")?.as_u64()? as usize,
                            num(b.get("weight")).unwrap_or(100.0) / 100.0,
                        ))
                    })
                    .collect();
                (!binds.is_empty()).then(|| Expression {
                    name: if preset.is_empty() || preset == "unknown" {
                        name.to_owned()
                    } else {
                        preset.to_owned()
                    },
                    binds,
                })
            })
            .collect();
        return ("VRM 0.x".into(), out);
    }
    (String::new(), Vec::new())
}

// ---------------------------------------------------------------- 스프링 본

fn vec3_obj(v: Option<&Value>) -> Option<Vec3> {
    let v = v?;
    Some(Vec3::new(
        num(v.get("x"))?,
        num(v.get("y"))?,
        num(v.get("z"))?,
    ))
}

/// 1.0 `VRMC_springBone` (worldcanvas 원본도 이 형식으로 쓴다) / 0.x `VRM.secondaryAnimation`.
fn spring_bones(raw: &Value, nodes: &[Node]) -> (Vec<SpringJoint>, Vec<Collider>) {
    let mut springs = Vec::new();
    let mut colliders = Vec::new();
    // 가상 끝점 — 부모→관절 방향으로 7cm (관절 공간 근사).
    let virtual_tail = |node: usize| {
        let t = nodes[node].rest.t;
        Tail::Virtual(t.normalize_or(Vec3::Y) * 0.07)
    };
    if let Some(sb) = raw.pointer("/extensions/VRMC_springBone") {
        for c in sb
            .get("colliders")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(node) = c.get("node").and_then(Value::as_u64) else {
                continue;
            };
            let shape = c.get("shape");
            let (sphere, capsule) = (
                shape.and_then(|s| s.get("sphere")),
                shape.and_then(|s| s.get("capsule")),
            );
            let body = sphere.or(capsule);
            colliders.push(Collider {
                node: node as usize,
                offset: arr::<3>(body.and_then(|b| b.get("offset"))).map_or(Vec3::ZERO, Vec3::from),
                radius: num(body.and_then(|b| b.get("radius"))).unwrap_or(0.0),
                tail: capsule
                    .and_then(|c| arr::<3>(c.get("tail")))
                    .map(Vec3::from),
            });
        }
        let groups: Vec<Vec<usize>> = sb
            .get("colliderGroups")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|g| {
                g.get("colliders")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|c| c.as_u64().map(|c| c as usize))
                    .collect()
            })
            .collect();
        for sp in sb
            .get("springs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let cols: Vec<usize> = sp
                .get("colliderGroups")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|g| groups.get(g.as_u64()? as usize))
                .flatten()
                .copied()
                .collect();
            let joints: Vec<&Value> = sp
                .get("joints")
                .and_then(Value::as_array)
                .map(|a| a.iter().collect())
                .unwrap_or_default();
            for (k, j) in joints.iter().enumerate() {
                let Some(node) = j.get("node").and_then(Value::as_u64).map(|n| n as usize) else {
                    continue;
                };
                if node >= nodes.len() {
                    continue;
                }
                // 마지막 관절은 꼬리 끝 — 관절이 하나뿐이면 가상 끝점으로 흔든다.
                let tail = match joints.get(k + 1).and_then(|n| n.get("node")?.as_u64()) {
                    Some(t) if (t as usize) < nodes.len() => Tail::Node(t as usize),
                    _ if joints.len() == 1 => virtual_tail(node),
                    _ => continue,
                };
                let dir = arr::<3>(j.get("gravityDir")).map_or(Vec3::NEG_Y, Vec3::from);
                springs.push(SpringJoint {
                    node,
                    tail,
                    stiffness: num(j.get("stiffness")).unwrap_or(1.0),
                    drag: num(j.get("dragForce")).unwrap_or(0.5).clamp(0.0, 1.0),
                    gravity: dir * num(j.get("gravityPower")).unwrap_or(0.0),
                    radius: num(j.get("hitRadius")).unwrap_or(0.0),
                    colliders: cols.clone(),
                });
            }
        }
        return (springs, colliders);
    }
    if let Some(sa) = raw.pointer("/extensions/VRM/secondaryAnimation") {
        let mut group_cols: Vec<Vec<usize>> = Vec::new();
        for g in sa
            .get("colliderGroups")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let node = g.get("node").and_then(Value::as_u64).unwrap_or(0) as usize;
            let mut ids = Vec::new();
            for c in g
                .get("colliders")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                // 0.x 오프셋은 유니티 좌표 — X 를 뒤집어 glTF 로.
                let o = vec3_obj(c.get("offset")).unwrap_or(Vec3::ZERO);
                colliders.push(Collider {
                    node,
                    offset: Vec3::new(-o.x, o.y, o.z),
                    radius: num(c.get("radius")).unwrap_or(0.0),
                    tail: None,
                });
                ids.push(colliders.len() - 1);
            }
            group_cols.push(ids);
        }
        let kids = |n: usize| -> Vec<usize> {
            (0..nodes.len())
                .filter(|&c| nodes[c].parent == Some(n))
                .collect()
        };
        for bg in sa
            .get("boneGroups")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let cols: Vec<usize> = bg
                .get("colliderGroups")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|g| group_cols.get(g.as_u64()? as usize))
                .flatten()
                .copied()
                .collect();
            let dir = vec3_obj(bg.get("gravityDir")).unwrap_or(Vec3::NEG_Y);
            let make = |node: usize, tail: Tail| SpringJoint {
                node,
                tail,
                // 0.x 는 철자가 stiffiness.
                stiffness: num(bg.get("stiffiness")).unwrap_or(1.0),
                drag: num(bg.get("dragForce")).unwrap_or(0.4).clamp(0.0, 1.0),
                gravity: dir * num(bg.get("gravityPower")).unwrap_or(0.0),
                radius: num(bg.get("hitRadius")).unwrap_or(0.02),
                colliders: cols.clone(),
            };
            for root in bg
                .get("bones")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let Some(r) = root
                    .as_u64()
                    .map(|r| r as usize)
                    .filter(|&r| r < nodes.len())
                else {
                    continue;
                };
                let mut stack = vec![r];
                while let Some(n) = stack.pop() {
                    let ks = kids(n);
                    let tail = ks
                        .first()
                        .map_or_else(|| virtual_tail(n), |&c| Tail::Node(c));
                    springs.push(make(n, tail));
                    stack.extend(ks.into_iter().rev());
                }
            }
        }
    }
    (springs, colliders)
}

// ---------------------------------------------------------------- 애니메이션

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
            Some(ReadOutputs::MorphTargetWeights(w)) => Values::W(w.into_f32().collect()),
            None => continue,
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
            // 가중치는 키마다 여러 개라 개수만으로는 못 맞춘다 — 읽을 때 범위를 확인한다.
            Values::W(v) => v.len().max(need),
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

// ---------------------------------------------------------------- 메시

fn primitive(
    prim: &gltf::Primitive,
    node: usize,
    gltf_mesh: usize,
    skin: Option<usize>,
    material: usize,
    buffers: &[gltf::buffer::Data],
) -> Option<Mesh> {
    let reader = prim.reader(|b| buffers.get(b.index()).map(|d| &d.0[..]));
    let positions: Vec<[f32; 3]> = reader.read_positions()?.collect();
    let n = positions.len();
    let normals: Option<Vec<[f32; 3]>> = reader.read_normals().map(Iterator::collect);
    let tangents: Option<Vec<[f32; 4]>> = reader.read_tangents().map(Iterator::collect);
    let uvs: Option<Vec<[f32; 2]>> = reader.read_tex_coords(0).map(|t| t.into_f32().collect());
    let colors: Option<Vec<[f32; 4]>> = reader.read_colors(0).map(|c| c.into_rgba_f32().collect());
    let joints: Option<Vec<[u16; 4]>> = reader.read_joints(0).map(|j| j.into_u16().collect());
    let weights: Option<Vec<[f32; 4]>> = reader.read_weights(0).map(|w| w.into_f32().collect());
    let indices: Vec<u32> = match reader.read_indices() {
        Some(i) => i.into_u32().collect(),
        None => (0..n as u32).collect(),
    };
    let mut morphs: Vec<MorphTarget> = reader
        .read_morph_targets()
        .map(|(p, nrm, _)| MorphTarget {
            pos: p.map(Iterator::collect).unwrap_or_default(),
            normal: nrm.map(Iterator::collect).unwrap_or_default(),
        })
        .collect();
    // 관절 정보가 다 있어야 스킨으로 그린다.
    let skin = skin.filter(|_| joints.is_some() && weights.is_some());

    let mut vertices: Vec<Vertex> = (0..n)
        .map(|i| {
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
                tangent: tangents.as_ref().map_or([0.0; 4], |ts| ts[i]),
                uv: uvs.as_ref().map_or([0.0; 2], |u| u[i]),
                color: colors.as_ref().map_or([1.0; 4], |cs| cs[i]),
                joints: j,
                weights: w,
            }
        })
        .collect();
    let mut indices = indices;
    if normals.is_none() {
        let (v, map) = flat_normals(&vertices, &indices);
        vertices = v;
        indices = (0..vertices.len() as u32).collect();
        // 정점을 나눴으니 모프 변위도 같은 순서로 펼친다.
        for t in &mut morphs {
            let pick = |src: &Vec<[f32; 3]>| -> Vec<[f32; 3]> {
                if src.is_empty() {
                    Vec::new()
                } else {
                    map.iter()
                        .map(|&i| src.get(i).copied().unwrap_or_default())
                        .collect()
                }
            };
            t.pos = pick(&t.pos);
            t.normal = pick(&t.normal);
        }
    }
    if tangents.is_none() && uvs.is_some() {
        compute_tangents(&mut vertices, &indices);
    }
    Some(Mesh {
        vertices,
        indices,
        material,
        node,
        gltf_mesh,
        skin,
        morphs,
        label: String::new(),
        parts: Vec::new(),
    })
}

/// `extras.worldcanvas.parts` — 빌더가 남긴 부품 정점 범위.
fn part_ranges(raw: &Value) -> Vec<PartRange> {
    raw.pointer("/extras/worldcanvas/parts")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|p| {
                    Some(PartRange {
                        name: p.get("name")?.as_str()?.to_owned(),
                        start: p.get("start")?.as_u64()? as usize,
                        count: p.get("count")?.as_u64()? as usize,
                        bone: p.get("bone").and_then(Value::as_str).map(str::to_owned),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Möller–Trumbore — 맞으면 (t, u, v). 양면 모두 맞힌다.
fn ray_triangle(o: Vec3, d: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Option<(f32, f32, f32)> {
    let e1 = b - a;
    let e2 = c - a;
    let p = d.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-12 {
        return None;
    }
    let inv = 1.0 / det;
    let s = o - a;
    let u = s.dot(p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = d.dot(q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = e2.dot(q) * inv;
    (t > 0.0).then_some((t, u, v))
}

/// 법선이 없는 메시 — glTF 규약대로 평면 법선. 삼각형마다 정점을 나눈다.
/// 새 정점마다 원래 정점 번호도 돌려준다 (모프 펼치기용).
fn flat_normals(vertices: &[Vertex], indices: &[u32]) -> (Vec<Vertex>, Vec<usize>) {
    let mut out = Vec::with_capacity(indices.len());
    let mut map = Vec::with_capacity(indices.len());
    for tri in indices.chunks_exact(3) {
        let ids = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
        if ids.iter().any(|&i| i >= vertices.len()) {
            continue;
        }
        let (a, b, c) = (
            Vec3::from(vertices[ids[0]].pos),
            Vec3::from(vertices[ids[1]].pos),
            Vec3::from(vertices[ids[2]].pos),
        );
        let n: [f32; 3] = (b - a).cross(c - a).normalize_or(Vec3::Y).into();
        for i in ids {
            let mut v = vertices[i];
            v.normal = n;
            out.push(v);
            map.push(i);
        }
    }
    (out, map)
}

/// 접선이 없는 메시 — UV 방향에서 정점 접선을 모은다 (노멀맵용).
fn compute_tangents(vertices: &mut [Vertex], indices: &[u32]) {
    let mut tan = vec![Vec3::ZERO; vertices.len()];
    let mut bit = vec![Vec3::ZERO; vertices.len()];
    for tri in indices.chunks_exact(3) {
        let [a, b, c] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
        if a.max(b).max(c) >= vertices.len() {
            continue;
        }
        let (p0, p1, p2) = (
            Vec3::from(vertices[a].pos),
            Vec3::from(vertices[b].pos),
            Vec3::from(vertices[c].pos),
        );
        let (u0, u1, u2) = (vertices[a].uv, vertices[b].uv, vertices[c].uv);
        let (e1, e2) = (p1 - p0, p2 - p0);
        let (du1, dv1) = (u1[0] - u0[0], u1[1] - u0[1]);
        let (du2, dv2) = (u2[0] - u0[0], u2[1] - u0[1]);
        let det = du1 * dv2 - du2 * dv1;
        if det.abs() < 1e-12 {
            continue;
        }
        let r = 1.0 / det;
        let t = (e1 * dv2 - e2 * dv1) * r;
        let bt = (e2 * du1 - e1 * du2) * r;
        for i in [a, b, c] {
            tan[i] += t;
            bit[i] += bt;
        }
    }
    for (i, v) in vertices.iter_mut().enumerate() {
        let n = Vec3::from(v.normal);
        let t = (tan[i] - n * n.dot(tan[i])).normalize_or_zero();
        let w = if n.cross(t).dot(bit[i]) < 0.0 {
            -1.0
        } else {
            1.0
        };
        v.tangent = [t.x, t.y, t.z, w];
    }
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
    fn raycast_finds_part_names() {
        let m = fixture("figure.model.ron");
        let pose = m.pose(None, 0.0);
        let shoot = |x: f32, y: f32| {
            let hit = m
                .raycast(&pose, &[], Vec3::new(x, y, 1.0), Vec3::NEG_Z)
                .expect("맞아야 한다");
            (hit, m.part_at(hit.mesh, hit.tri))
        };
        let (hit, (part, bone)) = shoot(0.0, 1.45);
        assert_eq!((part.as_str(), bone.as_deref()), ("head", Some("head")));
        assert!(hit.pos.z > 0.0, "앞면을 맞혀야 한다: {:?}", hit.pos);
        // 맞힌 점을 무게중심으로 다시 계산해도 같은 자리.
        let again = m
            .surface_point(&pose, &[], hit.mesh, hit.tri, hit.bary)
            .unwrap();
        assert!((again - hit.pos).length() < 1e-4);
        let (_, (part, bone)) = shoot(0.0, 1.0);
        assert_eq!((part.as_str(), bone.as_deref()), ("torso", Some("spine")));
        // 거울 복제본은 반대쪽 이름·뼈.
        let (_, (part, bone)) = shoot(-0.325, 0.76);
        assert_eq!((part.as_str(), bone.as_deref()), ("hand_r", Some("hand_r")));
        // 다시 빌드된 뒤 같은 이름 부품으로 옮겨 붙는다.
        let (mesh, tri, _) = m.reanchor(&pose, &[], "head", hit.pos).unwrap();
        assert_eq!(m.part_at(mesh, tri).0, "head");
        assert!(m.reanchor(&pose, &[], "없는부품", hit.pos).is_none());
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
        // 재질 기본색은 정점이 아니라 재질에 남는다.
        assert!((m.materials[m.meshes[0].material].base[0] - 0.85).abs() < 1e-4);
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

    #[test]
    fn spring_bones_swing_keep_length_and_collide() {
        let m = fixture("hana.model.ron");
        // 트윈테일 2관절 ×2 + 옆머리 2관절 ×2.
        assert_eq!(m.springs.len(), 8);
        assert_eq!(m.colliders.len(), 2);
        let walk = m.clips.iter().position(|c| c.name == "walk");
        let tip = |p: &Pose, j: &SpringJoint| match j.tail {
            Tail::Node(c) => p.global[c].transform_point3(Vec3::ZERO),
            Tail::Virtual(o) => p.global[j.node].transform_point3(o),
        };
        let rest = m.pose(walk, 0.0);
        let mut st = SpringState::default();
        let mut moved = 0f32;
        let head_c = m.colliders[0];
        for f in 0..120 {
            let t = f as f32 / 60.0;
            let p = m.pose_spring(walk, t, &mut st, 1.0 / 60.0);
            for j in &m.springs {
                let head = p.global[j.node].transform_point3(Vec3::ZERO);
                let len0 =
                    (tip(&rest, j) - rest.global[j.node].transform_point3(Vec3::ZERO)).length();
                // 뼈 길이는 그대로.
                assert!(((tip(&p, j) - head).length() - len0).abs() < 1e-3);
                // 머리 충돌체를 파고들지 않는다 (꼬리 끝 기준, 약간의 여유).
                if j.colliders.contains(&0) {
                    let c = p.global[head_c.node].transform_point3(head_c.offset);
                    assert!(tip(&p, j).distance(c) > head_c.radius + j.radius - 1e-3);
                }
            }
            let a = m.pose(walk, t);
            for j in &m.springs {
                moved = moved.max(tip(&p, j).distance(tip(&a, j)));
            }
        }
        // 물리 없는 자세와 눈에 띄게 다르다 (1cm 이상).
        assert!(moved > 0.01, "{moved}");
    }

    #[test]
    fn loads_vrm_fixture() {
        let m = fixture("toon_head.vrm");
        assert_eq!(m.format, "VRM 1.0");
        // MToon 재질·알파 마스크·외곽선.
        let face = m.materials.iter().find(|x| x.name == "face").unwrap();
        let toon = face.toon.unwrap();
        assert_eq!(toon.outline, OutlineMode::World);
        assert!(toon.outline_width > 0.0);
        assert!(
            m.materials
                .iter()
                .any(|x| matches!(x.alpha, AlphaMode::Mask(_)))
        );
        // 표정 blink → 모프 0번, 가중치 1.
        let blink = m.expressions.iter().find(|e| e.name == "blink").unwrap();
        assert_eq!(blink.binds[0].1, 0);
        let mesh = m.meshes.iter().find(|x| !x.morphs.is_empty()).unwrap();
        let moved = m.morphed_vertices(mesh, &[1.0]);
        assert!(
            moved
                .iter()
                .zip(&mesh.vertices)
                .any(|(a, b)| (a.pos[1] - b.pos[1]).abs() > 0.01)
        );
        // 텍스처가 읽혀야 한다.
        assert!(!m.textures.is_empty());
    }
}
