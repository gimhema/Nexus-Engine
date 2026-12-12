//! 3D 원본(`.model.ron`) → glTF 2.0 바이너리(`.glb`).
//!
//! 에이전트가 손으로 쓰기 쉬운 텍스트 원본에서 블렌더·3ds Max 가 읽을 수 있는 `.glb` 를 만든다.
//! 형태는 기본 도형(상자·구·원기둥·원뿔·캡슐)과 직접 적은 다면체를 조합하고, 부품마다 뼈 하나에
//! 단단히 묶는다(가중치 1). 애니메이션은 뼈별 회전·이동·크기 키프레임 (선형 보간).
//!
//! ```ron
//! Model(
//!     materials: { "skin": (color: "#e8b48a"), "cloth": (color: "#3a5f9e") },
//!     bones: [
//!         (name: "root", head: (0, 0, 0)),
//!         (name: "head", parent: "root", head: (0, 1.2, 0)),
//!     ],
//!     parts: [
//!         (shape: Box(size: (0.6, 1.0, 0.4)), at: (0, 0.6, 0), material: "cloth", bone: "root"),
//!         (shape: Sphere(radius: 0.3), at: (0, 1.5, 0), material: "skin", bone: "head"),
//!     ],
//!     animations: [
//!         (name: "nod", tracks: [
//!             (bone: "head", rotate: [(0.0, (0, 0, 0)), (0.5, (20, 0, 0)), (1.0, (0, 0, 0))]),
//!         ]),
//!     ],
//! )
//! ```
//!
//! 좌표: glTF 표준 — Y-up, 미터, 정면은 +Z. 각도는 도(°), 오일러 XYZ 순서.
//! 색은 sRGB 16진수(`"#rrggbb"` / `"#rrggbbaa"`)이고 glTF 의 선형 값으로 바꿔 넣는다.

use std::collections::{BTreeMap, HashMap};
use std::f32::consts::{PI, TAU};

use glam::{EulerRot, Mat4, Quat, Vec3};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::{Error, Result};

type V3 = (f32, f32, f32);

fn v(t: V3) -> Vec3 {
    Vec3::new(t.0, t.1, t.2)
}

fn one() -> V3 {
    (1.0, 1.0, 1.0)
}

#[derive(Debug, Deserialize)]
#[serde(rename = "Model", deny_unknown_fields)]
struct ModelSrc {
    #[serde(default)]
    materials: BTreeMap<String, MaterialSrc>,
    #[serde(default)]
    bones: Vec<BoneSrc>,
    parts: Vec<PartSrc>,
    #[serde(default)]
    animations: Vec<AnimSrc>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MaterialSrc {
    color: String,
    #[serde(default)]
    metallic: f32,
    #[serde(default = "default_rough")]
    roughness: f32,
}

fn default_rough() -> f32 {
    0.8
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct BoneSrc {
    name: String,
    #[serde(default)]
    parent: Option<String>,
    head: V3,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PartSrc {
    #[serde(default)]
    name: String,
    shape: Shape,
    #[serde(default)]
    at: V3,
    #[serde(default)]
    rotate: V3,
    #[serde(default = "one")]
    scale: V3,
    material: String,
    #[serde(default)]
    bone: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
enum Shape {
    Box {
        size: V3,
    },
    Sphere {
        radius: f32,
        #[serde(default)]
        segments: Option<u32>,
    },
    Cylinder {
        radius: f32,
        height: f32,
        #[serde(default)]
        segments: Option<u32>,
    },
    Cone {
        radius: f32,
        height: f32,
        #[serde(default)]
        segments: Option<u32>,
    },
    Capsule {
        radius: f32,
        height: f32,
        #[serde(default)]
        segments: Option<u32>,
    },
    /// 직접 적은 다면체 — 면은 정점 번호 목록(반시계가 바깥), 3각 이상이면 부채꼴로 나눈다.
    Mesh {
        vertices: Vec<V3>,
        faces: Vec<Vec<u32>>,
    },
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimSrc {
    name: String,
    tracks: Vec<TrackSrc>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TrackSrc {
    bone: String,
    /// (초, 오일러 각 °) — 기본 자세 기준.
    #[serde(default)]
    rotate: Vec<(f32, V3)>,
    /// (초, 이동량) — 기본 자세 위치에 더한다.
    #[serde(default)]
    translate: Vec<(f32, V3)>,
    #[serde(default)]
    scale: Vec<(f32, V3)>,
}

/// 만든 결과 요약.
#[derive(Debug)]
pub struct Built {
    pub glb: Vec<u8>,
    pub triangles: usize,
    pub bones: usize,
    pub animations: usize,
}

/// 원본 텍스트를 `.glb` 바이트로.
pub fn build(text: &str) -> Result<Built> {
    let src: ModelSrc = ron::Options::default()
        .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
        .from_str(text)
        .map_err(|e| Error::at(e.position.line, e.code.to_string()))?;
    Builder::new(&src)?.finish(&src)
}

// ------------------------------------------------------------------ 도형

#[derive(Clone, Copy, Debug)]
struct Vtx {
    pos: Vec3,
    normal: Vec3,
}

#[derive(Debug, Default)]
struct Geo {
    v: Vec<Vtx>,
    i: Vec<u32>,
}

impl Geo {
    fn push(&mut self, pos: Vec3, normal: Vec3) -> u32 {
        self.v.push(Vtx { pos, normal });
        (self.v.len() - 1) as u32
    }

    /// 평면 다각형 (정점을 따로 둔다 — 각진 면).
    fn flat(&mut self, pts: &[Vec3]) {
        if pts.len() < 3 {
            return;
        }
        let n = (pts[1] - pts[0])
            .cross(pts[2] - pts[0])
            .normalize_or(Vec3::Y);
        let base = self.v.len() as u32;
        for &p in pts {
            self.push(p, n);
        }
        for k in 1..pts.len() as u32 - 1 {
            self.i.extend([base, base + k, base + k + 1]);
        }
    }
}

fn segs(s: Option<u32>, default: u32) -> u32 {
    s.unwrap_or(default).clamp(3, 128)
}

fn shape_geo(shape: &Shape) -> Result<Geo> {
    let mut g = Geo::default();
    match *shape {
        Shape::Box { size } => {
            let h = v(size) * 0.5;
            let c = |x: f32, y: f32, z: f32| Vec3::new(x * h.x, y * h.y, z * h.z);
            for (n, u, w) in [
                (Vec3::X, Vec3::Y, Vec3::Z),
                (Vec3::NEG_X, Vec3::Z, Vec3::Y),
                (Vec3::Y, Vec3::Z, Vec3::X),
                (Vec3::NEG_Y, Vec3::X, Vec3::Z),
                (Vec3::Z, Vec3::X, Vec3::Y),
                (Vec3::NEG_Z, Vec3::Y, Vec3::X),
            ] {
                let p = |a: f32, b: f32| {
                    let q = n + u * a + w * b;
                    c(q.x, q.y, q.z)
                };
                g.flat(&[p(-1.0, -1.0), p(1.0, -1.0), p(1.0, 1.0), p(-1.0, 1.0)]);
            }
        }
        Shape::Sphere { radius, segments } => {
            let s = segs(segments, 16);
            lathe(&mut g, s, s / 2, |t| {
                let a = PI * t - PI / 2.0;
                (
                    radius * a.cos(),
                    radius * a.sin(),
                    Vec3::new(a.cos(), a.sin(), 0.0),
                )
            });
        }
        Shape::Capsule {
            radius,
            height,
            segments,
        } => {
            let s = segs(segments, 16);
            let half = (height * 0.5 - radius).max(0.0);
            // 아래 반구 → 위 반구. 적도 두 번 (원통부).
            let rings = s / 2 + 1;
            lathe(&mut g, s, rings, |t| {
                let k = t * rings as f32;
                let lower = k <= rings as f32 / 2.0;
                let tt = if lower {
                    k / (rings as f32 / 2.0) * 0.5
                } else {
                    0.5 + (k - rings as f32 / 2.0) / (rings as f32 / 2.0) * 0.5
                };
                let a = PI * tt - PI / 2.0;
                let y = radius * a.sin() + if lower { -half } else { half };
                (radius * a.cos(), y, Vec3::new(a.cos(), a.sin(), 0.0))
            });
        }
        Shape::Cylinder {
            radius,
            height,
            segments,
        } => {
            let s = segs(segments, 16);
            let h = height * 0.5;
            side(&mut g, s, radius, radius, -h, h);
            cap(&mut g, s, radius, h, true);
            cap(&mut g, s, radius, -h, false);
        }
        Shape::Cone {
            radius,
            height,
            segments,
        } => {
            let s = segs(segments, 16);
            let h = height * 0.5;
            side(&mut g, s, radius, 0.0, -h, h);
            cap(&mut g, s, radius, -h, false);
        }
        Shape::Mesh {
            ref vertices,
            ref faces,
        } => {
            for (k, f) in faces.iter().enumerate() {
                let pts = f
                    .iter()
                    .map(|&i| vertices.get(i as usize).map(|&p| v(p)))
                    .collect::<Option<Vec<_>>>()
                    .ok_or_else(|| Error::new(format!("Mesh 면 {k}: 없는 정점 번호")))?;
                if pts.len() < 3 {
                    return Err(Error::new(format!("Mesh 면 {k}: 정점이 3개 미만")));
                }
                g.flat(&pts);
            }
        }
    }
    Ok(g)
}

/// 회전체 — `profile(t)` 가 t∈[0,1] 에서 (반지름, 높이, XY 평면 법선).
fn lathe(g: &mut Geo, s: u32, rings: u32, profile: impl Fn(f32) -> (f32, f32, Vec3)) {
    let base = g.v.len() as u32;
    for r in 0..=rings {
        let (rad, y, n) = profile(r as f32 / rings as f32);
        for k in 0..=s {
            let a = TAU * k as f32 / s as f32;
            let (sa, ca) = a.sin_cos();
            g.push(
                Vec3::new(rad * ca, y, -rad * sa),
                Vec3::new(n.x * ca, n.y, -n.x * sa).normalize_or(Vec3::Y),
            );
        }
    }
    let row = s + 1;
    for r in 0..rings {
        for k in 0..s {
            let a = base + r * row + k;
            let b = a + row;
            g.i.extend([a, a + 1, b + 1, a, b + 1, b]);
        }
    }
}

/// 원기둥·원뿔 옆면 (부드러운 법선).
fn side(g: &mut Geo, s: u32, r0: f32, r1: f32, y0: f32, y1: f32) {
    let slope = (r0 - r1) / (y1 - y0).max(1e-6);
    let base = g.v.len() as u32;
    for k in 0..=s {
        let a = TAU * k as f32 / s as f32;
        let (sa, ca) = a.sin_cos();
        let n = Vec3::new(ca, slope, -sa).normalize();
        g.push(Vec3::new(r0 * ca, y0, -r0 * sa), n);
        g.push(Vec3::new(r1 * ca, y1, -r1 * sa), n);
    }
    for k in 0..s {
        let a = base + k * 2;
        g.i.extend([a, a + 2, a + 3, a, a + 3, a + 1]);
    }
}

fn cap(g: &mut Geo, s: u32, r: f32, y: f32, up: bool) {
    let mut pts: Vec<Vec3> = (0..s)
        .map(|k| {
            let a = TAU * k as f32 / s as f32;
            Vec3::new(r * a.cos(), y, -r * a.sin())
        })
        .collect();
    if !up {
        pts.reverse();
    }
    g.flat(&pts);
}

// ------------------------------------------------------------------ 조립

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn parse_color(s: &str) -> Option<[f32; 4]> {
    let h = s.strip_prefix('#')?;
    let byte = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    let (r, g, b) = (byte(0)?, byte(2)?, byte(4)?);
    let a = match h.len() {
        6 => 255,
        8 => byte(6)?,
        _ => return None,
    };
    let lin = |x: u8| srgb_to_linear(f32::from(x) / 255.0);
    Some([lin(r), lin(g), lin(b), f32::from(a) / 255.0])
}

/// 재질별로 모은 삼각형.
#[derive(Debug, Default)]
struct Prim {
    pos: Vec<Vec3>,
    normal: Vec<Vec3>,
    joint: Vec<u16>,
    idx: Vec<u32>,
}

#[derive(Debug)]
struct Builder {
    mat_index: HashMap<String, usize>,
    bone_index: HashMap<String, usize>,
    prims: Vec<Prim>,
}

impl Builder {
    fn new(src: &ModelSrc) -> Result<Self> {
        let mat_index: HashMap<String, usize> = src
            .materials
            .keys()
            .enumerate()
            .map(|(i, k)| (k.clone(), i))
            .collect();
        let mut bone_index = HashMap::new();
        for (i, b) in src.bones.iter().enumerate() {
            if bone_index.insert(b.name.clone(), i).is_some() {
                return Err(Error::new(format!("뼈 이름이 겹침: {}", b.name)));
            }
        }
        for b in &src.bones {
            if let Some(p) = &b.parent {
                if !bone_index.contains_key(p) {
                    return Err(Error::new(format!("뼈 {}: 없는 부모 {p}", b.name)));
                }
                if p == &b.name {
                    return Err(Error::new(format!("뼈 {}: 자기 자신이 부모", b.name)));
                }
            }
        }
        // 순환 검사 — 부모를 따라가다 뼈 수를 넘으면 순환.
        for b in &src.bones {
            let mut cur = b.parent.as_deref();
            let mut steps = 0;
            while let Some(p) = cur {
                steps += 1;
                if steps > src.bones.len() {
                    return Err(Error::new(format!("뼈 {}: 부모가 순환함", b.name)));
                }
                cur = src.bones[bone_index[p]].parent.as_deref();
            }
        }
        for (name, m) in &src.materials {
            if parse_color(&m.color).is_none() {
                return Err(Error::new(format!(
                    "재질 {name}: 색은 \"#rrggbb\" 또는 \"#rrggbbaa\" ({})",
                    m.color
                )));
            }
        }

        let mut prims: Vec<Prim> = (0..mat_index.len()).map(|_| Prim::default()).collect();
        for (k, part) in src.parts.iter().enumerate() {
            let label = if part.name.is_empty() {
                format!("부품 {k}")
            } else {
                format!("부품 {}", part.name)
            };
            let mi = *mat_index
                .get(&part.material)
                .ok_or_else(|| Error::new(format!("{label}: 없는 재질 {}", part.material)))?;
            let joint = match &part.bone {
                Some(b) => *bone_index
                    .get(b)
                    .ok_or_else(|| Error::new(format!("{label}: 없는 뼈 {b}")))?,
                None if !src.bones.is_empty() => {
                    return Err(Error::new(format!(
                        "{label}: 뼈가 있는 모델은 부품마다 bone 을 적는다"
                    )));
                }
                None => 0,
            };
            let geo = shape_geo(&part.shape).map_err(|e| Error::new(format!("{label}: {e}")))?;
            let r = part.rotate;
            let rot = Quat::from_euler(
                EulerRot::XYZ,
                r.0.to_radians(),
                r.1.to_radians(),
                r.2.to_radians(),
            );
            let m = Mat4::from_scale_rotation_translation(v(part.scale), rot, v(part.at));
            let nm = m.inverse().transpose();
            // 음수 크기(거울)면 면 방향을 뒤집는다.
            let flip = m.determinant() < 0.0;
            let p = &mut prims[mi];
            let base = p.pos.len() as u32;
            for vt in &geo.v {
                p.pos.push(m.transform_point3(vt.pos));
                p.normal
                    .push(nm.transform_vector3(vt.normal).normalize_or(Vec3::Y));
                p.joint.push(joint as u16);
            }
            for t in geo.i.chunks_exact(3) {
                if flip {
                    p.idx.extend([base + t[0], base + t[2], base + t[1]]);
                } else {
                    p.idx.extend([base + t[0], base + t[1], base + t[2]]);
                }
            }
        }
        if prims.iter().all(|p| p.idx.is_empty()) {
            return Err(Error::new("부품이 없음"));
        }
        Ok(Self {
            mat_index,
            bone_index,
            prims,
        })
    }

    fn finish(self, src: &ModelSrc) -> Result<Built> {
        let mut bin = Bin::default();
        let skinned = !src.bones.is_empty();

        // 재질 (BTreeMap 순서 = 번호 순서).
        let materials: Vec<Value> = src
            .materials
            .iter()
            .map(|(name, m)| {
                let c = parse_color(&m.color).unwrap_or([1.0; 4]);
                let mut mat = json!({
                    "name": name,
                    "pbrMetallicRoughness": {
                        "baseColorFactor": c,
                        "metallicFactor": m.metallic,
                        "roughnessFactor": m.roughness,
                    }
                });
                if c[3] < 1.0 {
                    mat["alphaMode"] = json!("BLEND");
                }
                mat
            })
            .collect();
        debug_assert_eq!(materials.len(), self.mat_index.len());

        let mut primitives = Vec::new();
        for (mi, p) in self.prims.iter().enumerate() {
            if p.idx.is_empty() {
                continue;
            }
            let (lo, hi) = p.pos.iter().fold(
                (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
                |(lo, hi), &q| (lo.min(q), hi.max(q)),
            );
            let pos = bin.accessor(
                &p.pos.iter().flat_map(|q| q.to_array()).collect::<Vec<_>>(),
                "VEC3",
                Some(34962),
                Some((lo.to_array().to_vec(), hi.to_array().to_vec())),
            );
            let nrm = bin.accessor(
                &p.normal
                    .iter()
                    .flat_map(|q| q.to_array())
                    .collect::<Vec<_>>(),
                "VEC3",
                Some(34962),
                None,
            );
            let idx = bin.accessor_u32(&p.idx);
            let mut attrs = json!({ "POSITION": pos, "NORMAL": nrm });
            if skinned {
                let joints: Vec<u16> = p.joint.iter().flat_map(|&j| [j, 0, 0, 0]).collect();
                let weights: Vec<f32> = p.joint.iter().flat_map(|_| [1.0, 0.0, 0.0, 0.0]).collect();
                attrs["JOINTS_0"] = json!(bin.accessor_u16x4(&joints));
                attrs["WEIGHTS_0"] = json!(bin.accessor(&weights, "VEC4", Some(34962), None));
            }
            primitives.push(json!({ "attributes": attrs, "indices": idx, "material": mi }));
        }

        // 노드: 0 = 메시, 1.. = 뼈.
        let mut nodes = vec![json!({ "name": "mesh", "mesh": 0 })];
        let heads: Vec<Vec3> = src.bones.iter().map(|b| v(b.head)).collect();
        let parent_of = |i: usize| src.bones[i].parent.as_ref().map(|p| self.bone_index[p]);
        let rest_local = |i: usize| heads[i] - parent_of(i).map_or(Vec3::ZERO, |p| heads[p]);
        for (i, b) in src.bones.iter().enumerate() {
            let children: Vec<usize> = (0..src.bones.len())
                .filter(|&c| parent_of(c) == Some(i))
                .map(|c| c + 1)
                .collect();
            let mut n = json!({ "name": b.name, "translation": rest_local(i).to_array() });
            if !children.is_empty() {
                n["children"] = json!(children);
            }
            nodes.push(n);
        }
        let mut scene_nodes = vec![0];
        let mut skins = Vec::new();
        if skinned {
            nodes[0]["skin"] = json!(0);
            scene_nodes.extend(
                (0..src.bones.len())
                    .filter(|&i| parent_of(i).is_none())
                    .map(|i| i + 1),
            );
            let ibm: Vec<f32> = heads
                .iter()
                .flat_map(|h| Mat4::from_translation(-*h).to_cols_array())
                .collect();
            let ibm_acc = bin.accessor(&ibm, "MAT4", None, None);
            skins.push(json!({
                "joints": (1..=src.bones.len()).collect::<Vec<_>>(),
                "inverseBindMatrices": ibm_acc,
            }));
        }

        let mut animations = Vec::new();
        for a in &src.animations {
            let mut channels = Vec::new();
            let mut samplers = Vec::new();
            for t in &a.tracks {
                let bi = *self.bone_index.get(&t.bone).ok_or_else(|| {
                    Error::new(format!("애니메이션 {}: 없는 뼈 {}", a.name, t.bone))
                })?;
                let rest = rest_local(bi);
                let mut add = |path: &str, keys: Vec<(f32, Vec<f32>)>, ty: &str| -> Result<()> {
                    if keys.is_empty() {
                        return Ok(());
                    }
                    if keys.windows(2).any(|w| w[1].0 <= w[0].0) {
                        return Err(Error::new(format!(
                            "애니메이션 {} / {} {path}: 시각은 점점 커져야 함",
                            a.name, t.bone
                        )));
                    }
                    let times: Vec<f32> = keys.iter().map(|k| k.0).collect();
                    let (tmin, tmax) = (times[0], times[times.len() - 1]);
                    let input =
                        bin.accessor(&times, "SCALAR", None, Some((vec![tmin], vec![tmax])));
                    let vals: Vec<f32> = keys.into_iter().flat_map(|k| k.1).collect();
                    let output = bin.accessor(&vals, ty, None, None);
                    samplers.push(
                        json!({ "input": input, "output": output, "interpolation": "LINEAR" }),
                    );
                    channels.push(json!({
                        "sampler": samplers.len() - 1,
                        "target": { "node": bi + 1, "path": path },
                    }));
                    Ok(())
                };
                add(
                    "rotation",
                    t.rotate
                        .iter()
                        .map(|&(s, e)| {
                            let q = Quat::from_euler(
                                EulerRot::XYZ,
                                e.0.to_radians(),
                                e.1.to_radians(),
                                e.2.to_radians(),
                            );
                            (s, q.to_array().to_vec())
                        })
                        .collect(),
                    "VEC4",
                )?;
                add(
                    "translation",
                    t.translate
                        .iter()
                        .map(|&(s, d)| (s, (rest + v(d)).to_array().to_vec()))
                        .collect(),
                    "VEC3",
                )?;
                add(
                    "scale",
                    t.scale
                        .iter()
                        .map(|&(s, d)| (s, v(d).to_array().to_vec()))
                        .collect(),
                    "VEC3",
                )?;
            }
            if !channels.is_empty() {
                animations
                    .push(json!({ "name": a.name, "channels": channels, "samplers": samplers }));
            }
        }

        let triangles = self.prims.iter().map(|p| p.idx.len() / 3).sum();
        let mut root = json!({
            "asset": { "version": "2.0", "generator": "worldcanvas model" },
            "scene": 0,
            "scenes": [{ "nodes": scene_nodes }],
            "nodes": nodes,
            "meshes": [{ "name": "model", "primitives": primitives }],
            "materials": materials,
            "accessors": bin.accessors,
            "bufferViews": bin.views,
            "buffers": [{ "byteLength": bin.data.len() }],
        });
        if !skins.is_empty() {
            root["skins"] = json!(skins);
        }
        if !animations.is_empty() {
            root["animations"] = json!(animations);
        }
        Ok(Built {
            glb: glb(&root, &bin.data),
            triangles,
            bones: src.bones.len(),
            animations: animations.len(),
        })
    }
}

/// glTF 바이너리 버퍼 + bufferView/accessor 목록.
#[derive(Debug, Default)]
struct Bin {
    data: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Bin {
    fn view(&mut self, bytes: &[u8], target: Option<u32>) -> usize {
        while !self.data.len().is_multiple_of(4) {
            self.data.push(0);
        }
        let mut view =
            json!({ "buffer": 0, "byteOffset": self.data.len(), "byteLength": bytes.len() });
        if let Some(t) = target {
            view["target"] = json!(t);
        }
        self.data.extend_from_slice(bytes);
        self.views.push(view);
        self.views.len() - 1
    }

    fn components(ty: &str) -> usize {
        match ty {
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            "MAT4" => 16,
            _ => 1,
        }
    }

    fn accessor(
        &mut self,
        vals: &[f32],
        ty: &str,
        target: Option<u32>,
        minmax: Option<(Vec<f32>, Vec<f32>)>,
    ) -> usize {
        let bytes: Vec<u8> = vals.iter().flat_map(|x| x.to_le_bytes()).collect();
        let view = self.view(&bytes, target);
        let mut a = json!({
            "bufferView": view, "componentType": 5126,
            "count": vals.len() / Self::components(ty), "type": ty,
        });
        if let Some((lo, hi)) = minmax {
            a["min"] = json!(lo);
            a["max"] = json!(hi);
        }
        self.accessors.push(a);
        self.accessors.len() - 1
    }

    fn accessor_u32(&mut self, idx: &[u32]) -> usize {
        let bytes: Vec<u8> = idx.iter().flat_map(|x| x.to_le_bytes()).collect();
        let view = self.view(&bytes, Some(34963));
        self.accessors.push(json!({
            "bufferView": view, "componentType": 5125, "count": idx.len(), "type": "SCALAR",
        }));
        self.accessors.len() - 1
    }

    fn accessor_u16x4(&mut self, vals: &[u16]) -> usize {
        let bytes: Vec<u8> = vals.iter().flat_map(|x| x.to_le_bytes()).collect();
        let view = self.view(&bytes, Some(34962));
        self.accessors.push(json!({
            "bufferView": view, "componentType": 5123, "count": vals.len() / 4, "type": "VEC4",
        }));
        self.accessors.len() - 1
    }
}

/// GLB 컨테이너: 머리 12바이트 + JSON 조각(공백 채움) + BIN 조각(0 채움).
fn glb(root: &Value, bin: &[u8]) -> Vec<u8> {
    let mut js = root.to_string().into_bytes();
    while !js.len().is_multiple_of(4) {
        js.push(b' ');
    }
    let mut data = bin.to_vec();
    while !data.len().is_multiple_of(4) {
        data.push(0);
    }
    let total = 12 + 8 + js.len() + 8 + data.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(js.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&js);
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&data);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r##"
Model(
    materials: { "skin": (color: "#e8b48a"), "cloth": (color: "#3a5f9e") },
    bones: [
        (name: "root", head: (0, 0, 0)),
        (name: "head", parent: "root", head: (0, 1.2, 0)),
    ],
    parts: [
        (name: "body", shape: Box(size: (0.6, 1.0, 0.4)), at: (0, 0.6, 0), material: "cloth", bone: "root"),
        (name: "head", shape: Sphere(radius: 0.3), at: (0, 1.5, 0), material: "skin", bone: "head"),
        (shape: Capsule(radius: 0.1, height: 0.6), at: (0.4, 0.7, 0), material: "skin", bone: "root"),
        (shape: Cone(radius: 0.2, height: 0.3), at: (0, 1.9, 0), material: "cloth", bone: "head"),
        (shape: Cylinder(radius: 0.1, height: 0.2, segments: 8), material: "cloth", bone: "root"),
        (shape: Mesh(vertices: [(0,0,0), (1,0,0), (0,1,0)], faces: [[0, 1, 2]]), material: "skin", bone: "root"),
    ],
    animations: [
        (name: "nod", tracks: [
            (bone: "head", rotate: [(0.0, (0, 0, 0)), (0.5, (20, 0, 0)), (1.0, (0, 0, 0))]),
        ]),
    ],
)
"##;

    #[test]
    fn builds_sample() {
        let b = build(SAMPLE).unwrap();
        assert_eq!(&b.glb[0..4], b"glTF");
        assert_eq!(b.bones, 2);
        assert_eq!(b.animations, 1);
        assert!(b.triangles > 100);
        let len = u32::from_le_bytes(b.glb[8..12].try_into().unwrap()) as usize;
        assert_eq!(len, b.glb.len());
    }

    #[test]
    fn reports_line_and_names() {
        let e =
            build("Model(\n  parts: [\n    (shape: Box(size: (1,1,1)), materal: \"x\"),\n  ],\n)")
                .unwrap_err();
        assert_eq!(e.line, Some(3), "{e}");
        let e =
            build(r#"Model(parts: [(shape: Box(size: (1,1,1)), material: "nope")])"#).unwrap_err();
        assert!(e.msg.contains("nope"), "{e}");
        let e = build(
            r##"Model(materials: {"a": (color: "#fff")}, parts: [(shape: Box(size: (1,1,1)), material: "a")])"##,
        )
        .unwrap_err();
        assert!(e.msg.contains("#rrggbb"), "{e}");
    }

    #[test]
    fn colors_are_linear() {
        let c = parse_color("#808080").unwrap();
        assert!((c[0] - 0.2158).abs() < 1e-3);
        assert!((parse_color("#ffffff80").unwrap()[3] - 0.502).abs() < 1e-2);
    }
}
