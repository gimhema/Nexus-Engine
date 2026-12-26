//! 정적 라이트 굽기 — 상자 지형의 빛을 정점에 미리 계산해 둔다.
//!
//! 저사양에서도 그림자·구석 어둠(AO)·하늘 가시성이 있는 화면을 내려고, **바뀌지 않는 빛은 한 번만** 계산한다.
//! 명세가 바뀔 때(생성·되돌리기) 작업 스레드들이 굽고, 실행 중에는 정점 색을 읽기만 한다 — 광원이 몇 개든 비용이 같다.
//!
//! | | |
//! |---|---|
//! | 정점 | 상자 면을 약 [`CELL`] m 격자로 쪼갠 꼭짓점. 다른 상자에 완전히 묻힌 면은 만들지 않는다 |
//! | 하늘·AO | 법선 쪽 반구로 [`AO_RAYS`] 개 광선(코사인 분포). 빠져나가면 하늘 주변광, 가까이서 막히면 어둡게(먼 벽은 반사광) |
//! | 해 | 해 쪽 광선이 막히지 않으면 `n·s` 만큼 — 그림자 |
//! | 점광원 | 셰이더와 같은 감쇠 `(1 - d/r)²` × 완만한 램버트, 광원까지 막히지 않을 때만 — 벽 너머로 새지 않는다 |
//! | 광선 판정 | 상자 BVH — 상자 수천 개에서도 광선 하나가 수십 번 판정으로 끝난다 |
//!
//! 결과는 메쉬 하나([`Baked`])다. 정점 `color` 는 블록 색(선형), `light` 는 구운 빛(선형, `w = 1`).
//! 같은 입력이면 같은 결과다(난수 없음 — 광선 방향은 정점 위치의 해시로 돌린다).

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use nexus_core::Vec3;
use nexus_render::MeshVertex;
use nexus_world::{ChunkCoord, TerrainData, TerrainLayer, TerrainMesh, TerrainSpec};

use crate::sim::Aabb;
use crate::spec::{GameSpec, LightSpec, SunSpec};

/// 면을 쪼개는 격자 한 칸 기본값 (m) — 작을수록 그림자 경계가 또렷하지만 정점이 는다. 품질 단계가 정한다.
pub const CELL: f32 = 0.5;
/// 면 한 변의 칸 수 상한 — 아주 큰 바닥도 정점이 폭증하지 않게.
const MAX_CELLS: usize = 64;
/// 하늘·AO 광선 수 기본값. 품질 단계가 정한다.
pub const AO_RAYS: usize = 24;
/// 라이트 프로브 간격 (m) — 가로·세로, 높이.
const PROBE_STEP_XY: f32 = 2.0;
const PROBE_STEP_Z: f32 = 1.5;
/// 프로브 격자 한 축의 개수 상한 — 아주 큰 레벨도 메모리·시간이 폭증하지 않게 (간격이 넓어진다).
const PROBE_MAX_XY: usize = 48;
const PROBE_MAX_Z: usize = 12;
/// 이 거리보다 가까이서 막히면 그만큼 어둡다 (m).
const AO_RADIUS: f32 = 3.5;
/// 이보다 멀리 가면 하늘로 빠져나간 것으로 본다 (m).
const FAR: f32 = 600.0;
/// 지형 그림자를 찾는 거리 (m).
const TERRAIN_SHADOW: f32 = 240.0;
/// 지형 정점의 표본을 띄우는 높이 (m).
const TERRAIN_LIFT: f32 = 0.25;
/// 지형 프로브의 꼭대기 — 땅에서 잰 높이 (m).
const PROBE_SKY: f32 = 9.8;
/// 하늘 주변광 배율 — 탁 트인 바닥이 해와 합쳐 알베도 정도가 되게.
pub const SKY_GAIN: f32 = 0.45;
/// 먼 벽에 막힌 광선이 돌려주는 반사광 (하늘 주변광 대비).
const BOUNCE: f32 = 0.3;
/// 해 배율 — 하늘보다 세게 둬야 낮 그림자가 또렷하다 (트인 바닥 ≈ 0.45 + 0.8·sin(고도)).
pub const SUN_GAIN: f32 = 0.8;
/// 표본을 면에서 띄우는 거리 (m) — 자기 면에 막히지 않게.
const NORMAL_EPS: f32 = 0.02;
/// 표본을 면 가장자리에서 안으로 들이는 거리 (m) — 맞닿은 이웃 상자 경계 위에 놓이지 않게.
const EDGE_EPS: f32 = 0.04;
/// BVH 잎의 상자 수.
const LEAF: usize = 4;

/// 상자 면 — (법선, u, v). `u × v = n` 이라 (0,0)→(1,0)→(1,1) 이 바깥에서 볼 때 반시계.
const FACES: [([f32; 3], [f32; 3], [f32; 3]); 6] = [
    ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
    ([-1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0]),
    ([0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
    ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
    ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
];

/// 굽는 데 쓰는 것 — 명세의 정적 부분만.
#[derive(Clone, Debug)]
pub struct BakeInput {
    boxes: Vec<Aabb>,
    colors: Vec<[f32; 3]>,
    /// 상자마다 표면 텍스처 이름 (빈 문자열 = 단색).
    textures: Vec<String>,
    /// 그림자만 드리우는 상자 (소품) — 면을 만들지 않고, 지형 면을 묻힌 것으로 치지도 않는다.
    occluders: Vec<Aabb>,
    lights: Vec<LightSpec>,
    sun: SunSpec,
    ambient: [f32; 3],
    /// 반구 광선 수와 격자 칸 (품질 단계).
    rays: usize,
    cell: f32,
    /// 맵의 지형 — 격자 정점마다 굽는다.
    terrain: Option<(Arc<TerrainData>, TerrainSpec)>,
    /// 이 입력을 알아보는 열쇠 — 같으면 다시 굽지 않는다.
    pub key: String,
}

impl BakeInput {
    #[must_use]
    /// `(rays, cell)` 은 품질 단계의 굽기 설정 ([`crate::perf::Quality::bake`]).
    pub fn from_spec(spec: &GameSpec, (rays, cell): (usize, f32)) -> Self {
        let env = &spec.environment;
        let key = serde_json::to_string(&(
            &spec.blocks,
            &spec.lights,
            &env.sun,
            env.ambient,
            rays,
            cell,
        ))
        .unwrap_or_default();
        Self {
            boxes: spec
                .blocks
                .iter()
                .map(|b| Aabb::from_center(Vec3::from(b.center), Vec3::from(b.size)))
                .collect(),
            colors: spec.blocks.iter().map(|b| b.color).collect(),
            textures: spec.blocks.iter().map(|b| b.texture.clone()).collect(),
            occluders: Vec::new(),
            lights: spec.lights.clone(),
            sun: env.sun.clone(),
            ambient: env.ambient,
            rays: rays.max(4),
            cell: cell.clamp(0.25, 4.0),
            terrain: None,
            key,
        }
    }
}

impl BakeInput {
    /// 맵의 지형을 더한다 — 높이·재질이 열쇠에 들어간다.
    #[must_use]
    pub fn with_terrain(mut self, terrain: Option<(Arc<TerrainData>, TerrainSpec)>) -> Self {
        if let Some((data, spec)) = &terrain {
            let mut h = DefaultHasher::new();
            data.heights.hash(&mut h);
            data.layers.hash(&mut h);
            data.holes.hash(&mut h);
            for l in &spec.layers {
                l.color.map(f32::to_bits).hash(&mut h);
                layer_texture(l).hash(&mut h);
            }
            self.key.push_str(&format!(
                "terrain{:x}{:?}{}{}{}",
                h.finish(),
                data.map_size,
                data.cell,
                data.min_height,
                data.max_height
            ));
        }
        self.terrain = terrain;
        self
    }

    /// 소품의 그림자 상자를 더한다 — 열쇠에도 들어가 상자가 바뀌면 다시 굽는다.
    #[must_use]
    pub fn with_occluders(mut self, boxes: Vec<Aabb>) -> Self {
        for b in &boxes {
            let r = |v: Vec3| (v * 100.0).round().to_array();
            self.key.push_str(&format!("{:?}{:?}", r(b.min), r(b.max)));
        }
        self.occluders = boxes;
        self
    }
}

/// 텍스처가 같은 인덱스 구간.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    /// 표면 이름 ([`crate::surface`]) — 빈 문자열이면 단색.
    pub texture: String,
    pub first: u32,
    pub count: u32,
}

/// 지형 겹의 텍스처 이름 — 맵 파일의 덧붙인 필드 `"texture"`.
fn layer_texture(layer: &TerrainLayer) -> &str {
    layer
        .extra
        .get("texture")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
}

/// 구운 정적 지형.
#[derive(Debug)]
pub struct Baked {
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<u32>,
    /// 텍스처마다 한 구간 — 드로우 콜도 그만큼이다.
    pub groups: Vec<Group>,
    /// 지형 조각 (맵에 지형이 있으면).
    pub chunks: Vec<BakedChunk>,
    /// 만든 면 수 (묻힌 면은 빠진다).
    pub faces: usize,
    /// 캐릭터용 빛 격자.
    pub probes: ProbeGrid,
    pub elapsed: Duration,
}

/// 구운 지형 조각 하나 — 거리별 단계마다 메쉬.
#[derive(Debug)]
pub struct BakedChunk {
    pub center: Vec3,
    pub radius: f32,
    pub lods: Vec<(TerrainMesh, Vec<Group>)>,
}

/// 지형 거리별 단계 수.
pub const TERRAIN_LODS: u8 = 3;

/// 굽는다. `cancel` 이 서면 중간에 그만두고 `None`.
#[must_use]
pub fn bake(input: &BakeInput, cancel: &AtomicBool) -> Option<Baked> {
    let started = Instant::now();
    // 묻힌 면은 지형끼리만 본다(소품 상자가 지형 면을 지우면 안 된다), 빛은 소품까지 가린다
    let bvh = Bvh::build(&input.boxes);
    let shading = if input.occluders.is_empty() {
        None
    } else {
        let mut all = input.boxes.clone();
        all.extend(input.occluders.iter().copied());
        Some(Bvh::build(&all))
    };
    let ground = input.terrain.as_ref().map(|(t, _)| t.as_ref());
    let ctx = Ctx::new(input, shading.as_ref().unwrap_or(&bvh), &bvh, ground);

    // 면 목록 — 묻힌 면은 뺀다
    let mut jobs = Vec::new();
    for (bi, b) in input.boxes.iter().enumerate() {
        for (fi, face) in FACES.iter().enumerate() {
            let f = Face::of(b, face, input.cell);
            if !f.buried(&bvh) {
                jobs.push((bi, fi, f));
            }
        }
    }

    // 같은 텍스처끼리 모은다 — 한 번에 그리게
    jobs.sort_by(|a, b| input.textures[a.0].cmp(&input.textures[b.0]));

    // 면 단위로 나눠 여러 스레드가 굽는다
    let threads = std::thread::available_parallelism()
        .map_or(4, std::num::NonZero::get)
        .clamp(1, 32);
    let chunk = jobs.len().div_ceil(threads).max(1);
    let results: Vec<Option<Vec<Vec<MeshVertex>>>> = std::thread::scope(|scope| {
        let handles: Vec<_> = jobs
            .chunks(chunk)
            .map(|part| {
                let ctx = &ctx;
                scope.spawn(move || {
                    let mut out = Vec::with_capacity(part.len());
                    for (bi, _, f) in part {
                        if cancel.load(Ordering::Relaxed) {
                            return None;
                        }
                        out.push(ctx.bake_face(f, input.colors[*bi], &input.textures[*bi]));
                    }
                    Some(out)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().ok().flatten())
            .collect()
    });

    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let mut groups: Vec<Group> = Vec::new();
    let mut job = jobs.iter();
    for part in results {
        for face_vertices in part? {
            let (bi, _, f) = job.next()?;
            let texture = &input.textures[*bi];
            let count = (f.nu * f.nv * 6) as u32;
            match groups.last_mut() {
                Some(g) if g.texture == *texture => g.count += count,
                _ => groups.push(Group {
                    texture: texture.clone(),
                    first: indices.len() as u32,
                    count,
                }),
            }
            let base = vertices.len() as u32;
            let row = f.nv as u32 + 1;
            let at = |i: u32, j: u32| base + i * row + j;
            for i in 0..f.nu as u32 {
                for j in 0..f.nv as u32 {
                    let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
                    indices.extend_from_slice(&[a, b, c, a, c, d]);
                }
            }
            vertices.extend(face_vertices);
        }
    }
    let probes = bake_probes(
        &ctx,
        &input.boxes,
        input.terrain.as_ref().map(|(t, _)| Arc::clone(t)),
        threads,
        cancel,
    )?;
    let chunks = match &input.terrain {
        Some((data, spec)) => bake_terrain(&ctx, data, spec, threads, cancel)?,
        None => Vec::new(),
    };
    Some(Baked {
        chunks,
        faces: jobs.len(),
        vertices,
        indices,
        groups,
        probes,
        elapsed: started.elapsed(),
    })
}

/// 지형 격자 정점마다 빛을 구해 조각 메쉬에 넣는다. 멀리 볼 때 쓰는 단계도 같은 빛을 나눠 쓴다.
fn bake_terrain(
    ctx: &Ctx<'_>,
    data: &TerrainData,
    spec: &TerrainSpec,
    threads: usize,
    cancel: &AtomicBool,
) -> Option<Vec<BakedChunk>> {
    let rows: Vec<u32> = (0..data.rows).collect();
    let parts: Vec<Option<Vec<(Vec3, Vec3)>>> = std::thread::scope(|scope| {
        let handles: Vec<_> = rows
            .chunks(rows.len().div_ceil(threads.max(1)).max(1))
            .map(|part| {
                scope.spawn(move || {
                    let mut out = Vec::with_capacity(part.len() * data.cols as usize);
                    for &gy in part {
                        if cancel.load(Ordering::Relaxed) {
                            return None;
                        }
                        for gx in 0..data.cols {
                            let (x, y) = data.vertex_xy(gx, gy);
                            let n = data.vertex_normal(gx, gy);
                            let (u, v) = n.any_orthonormal_pair();
                            let p = Vec3::new(x, y, data.vertex_height(gx, gy)) + n * TERRAIN_LIFT;
                            // 벽 속에 묻힌 정점은 벽 밖 이웃과 이어지며 어두운 띠가 된다 — 하늘 아래로 친다
                            let bvh = if ctx.bvh.inside(p) {
                                ctx.empty
                            } else {
                                ctx.bvh
                            };
                            out.push(ctx.light_at(bvh, p, n, u, v));
                        }
                    }
                    Some(out)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().ok().flatten())
            .collect()
    });
    let mut light = Vec::with_capacity(data.cols as usize * data.rows as usize);
    let mut sky = Vec::with_capacity(light.capacity());
    for part in parts {
        for (ambient, direct) in part? {
            sky.push(ambient);
            light.push(direct);
        }
    }
    smooth_grid(&mut sky, data.cols as usize);
    for (l, s) in light.iter_mut().zip(sky) {
        *l += s;
    }

    let (nx, ny) = data.chunk_counts();
    let mut chunks = Vec::with_capacity((nx * ny) as usize);
    for y in 0..ny {
        for x in 0..nx {
            let mut lods = Vec::with_capacity(usize::from(TERRAIN_LODS));
            for lod in 0..TERRAIN_LODS {
                let mut mesh = data.chunk_mesh(ChunkCoord { x, y }, lod, spec);
                for v in &mut mesh.vertices {
                    // 치마 정점도 xy 는 격자 위다
                    let gx = ((v.pos[0] + data.map_size[0] * 0.5) / data.cell).round() as u32;
                    let gy = ((data.map_size[1] * 0.5 - v.pos[1]) / data.cell).round() as u32;
                    let at = data.vertex_index(gx.min(data.cols - 1), gy.min(data.rows - 1));
                    let l = light[at];
                    v.light = [l.x, l.y, l.z, 1.0];
                }
                let groups = split_layers(&mut mesh, data, spec);
                lods.push((mesh, groups));
            }
            let (lo, hi) = lods[0].0.vertices.iter().fold(
                (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
                |(lo, hi), v| (lo.min(Vec3::from(v.pos)), hi.max(Vec3::from(v.pos))),
            );
            if lods[0].0.indices.is_empty() {
                continue;
            }
            chunks.push(BakedChunk {
                center: (lo + hi) * 0.5,
                radius: (hi - lo).length() * 0.5,
                lods,
            });
        }
    }
    Some(chunks)
}

/// 지형 조각을 겹 텍스처로 나눈다 — 삼각형마다 가장 많이 칠한 겹의 것. UV 는 위에서 내려다본 월드 좌표.
fn split_layers(mesh: &mut TerrainMesh, data: &TerrainData, spec: &TerrainSpec) -> Vec<Group> {
    let names: Vec<&str> = spec.layers.iter().map(layer_texture).collect();
    let whole = |mesh: &TerrainMesh| Group {
        texture: String::new(),
        first: 0,
        count: mesh.indices.len() as u32,
    };
    if names.iter().all(|n| n.is_empty()) {
        return vec![whole(mesh)];
    }
    let weights = |v: u32| {
        let p = mesh.vertices[v as usize].pos;
        let gx = ((p[0] + data.map_size[0] * 0.5) / data.cell).round() as u32;
        let gy = ((data.map_size[1] * 0.5 - p[1]) / data.cell).round() as u32;
        data.layers[data.vertex_index(gx.min(data.cols - 1), gy.min(data.rows - 1))]
    };
    let mut by: Vec<Vec<u32>> = vec![Vec::new(); names.len()];
    for tri in mesh.indices.chunks_exact(3) {
        let mut sum = [0u32; 4];
        for &v in tri {
            for (s, w) in sum.iter_mut().zip(weights(v)) {
                *s += u32::from(w);
            }
        }
        let top = (0..names.len().min(4))
            .max_by_key(|&i| (sum[i], std::cmp::Reverse(i)))
            .unwrap_or(0);
        by[top].extend_from_slice(tri);
    }
    // 겹마다 무늬 크기가 달라 정점을 나눠 갖는다
    let source = std::mem::take(&mut mesh.vertices);
    mesh.indices.clear();
    let mut groups = Vec::new();
    for (list, name) in by.iter().zip(names) {
        if list.is_empty() {
            continue;
        }
        let mut moved = vec![u32::MAX; source.len()];
        groups.push(Group {
            texture: name.to_owned(),
            first: mesh.indices.len() as u32,
            count: list.len() as u32,
        });
        for &i in list {
            let slot = &mut moved[i as usize];
            if *slot == u32::MAX {
                *slot = mesh.vertices.len() as u32;
                let mut v = source[i as usize];
                v.uv = crate::surface::uv(name, Vec3::from(v.pos), Vec3::X, Vec3::Y);
                mesh.vertices.push(v);
            }
            mesh.indices.push(*slot);
        }
    }
    groups
}

/// 상자 면 하나의 격자.
#[derive(Clone, Copy, Debug)]
struct Face {
    n: Vec3,
    u: Vec3,
    v: Vec3,
    /// (0,0) 꼭짓점.
    origin: Vec3,
    du: f32,
    dv: f32,
    nu: usize,
    nv: usize,
}

impl Face {
    fn of(b: &Aabb, (n, u, v): &([f32; 3], [f32; 3], [f32; 3]), cell: f32) -> Self {
        let (n, u, v) = (Vec3::from(*n), Vec3::from(*u), Vec3::from(*v));
        let size = b.size();
        let extent = |axis: Vec3| axis.abs().dot(size);
        let (du, dv) = (extent(u), extent(v));
        let center = b.center() + n * (extent(n) * 0.5);
        let cells = |len: f32| ((len / cell).ceil() as usize).clamp(1, MAX_CELLS);
        Self {
            n,
            u,
            v,
            origin: center - u * (du * 0.5) - v * (dv * 0.5),
            du,
            dv,
            nu: cells(du),
            nv: cells(dv),
        }
    }

    /// 다른 상자에 완전히 묻혔나 — 가운데와 네 귀퉁이가 모두 다른 상자 안.
    fn buried(&self, bvh: &Bvh) -> bool {
        let lift = self.n * 0.01;
        let inset = |t: f32, len: f32| (t * len).clamp(0.01, (len - 0.01).max(0.01));
        [(0.5, 0.5), (0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]
            .iter()
            .all(|&(a, b)| {
                let p =
                    self.origin + self.u * inset(a, self.du) + self.v * inset(b, self.dv) + lift;
                bvh.inside(p)
            })
    }
}

/// 굽는 동안 바뀌지 않는 것.
struct Ctx<'a> {
    /// 맵의 지형 — 상자와 함께 빛을 가린다.
    ground: Option<&'a TerrainData>,
    /// 아무것도 없는 것.
    empty: &'static Bvh,
    bvh: &'a Bvh,
    /// 지형만 — 소품 상자 안에 들어간 지형 점은 이것으로 빛을 잰다 (안 그러면 새까매진다).
    terrain: &'a Bvh,
    occluders: &'a [Aabb],
    sky: Vec3,
    sun_dir: Vec3,
    sun: Vec3,
    /// (위치, 반지름, 선형 색 × 세기)
    lights: Vec<(Vec3, f32, Vec3)>,
    /// 법선이 +Z 인 반구의 코사인 분포 방향.
    hemisphere: Vec<Vec3>,
}

impl<'a> Ctx<'a> {
    fn new(
        input: &'a BakeInput,
        bvh: &'a Bvh,
        terrain: &'a Bvh,
        ground: Option<&'a TerrainData>,
    ) -> Self {
        let sun = if input.sun.intensity > 0.0 && input.sun.elevation_deg > -5.0 {
            linear(input.sun.color) * input.sun.intensity * SUN_GAIN
        } else {
            Vec3::ZERO
        };
        static EMPTY: LazyLock<Bvh> = LazyLock::new(|| Bvh::build(&[]));
        Self {
            ground,
            empty: &EMPTY,
            bvh,
            terrain,
            occluders: &input.occluders,
            sky: linear(input.ambient),
            sun_dir: Vec3::from(input.sun.direction()).normalize_or(Vec3::Z),
            sun,
            lights: input
                .lights
                .iter()
                .filter(|l| l.intensity > 0.0 && l.radius > 0.0)
                .map(|l| (Vec3::from(l.pos), l.radius, linear(l.color) * l.intensity))
                .collect(),
            hemisphere: hemisphere(input.rays),
        }
    }

    /// 상자와 지형 중 먼저 닿는 거리.
    fn nearest(&self, bvh: &Bvh, p: Vec3, dir: Vec3, far: f32) -> Option<f32> {
        let hit = bvh.nearest(p, dir, far);
        let far = hit.unwrap_or(far);
        self.ground.and_then(|g| march(g, p, dir, far)).or(hit)
    }

    fn occluded(&self, bvh: &Bvh, p: Vec3, dir: Vec3, far: f32) -> bool {
        bvh.occluded(p, dir, far) || self.ground.is_some_and(|g| march(g, p, dir, far).is_some())
    }

    fn bake_face(&self, f: &Face, color: [f32; 3], texture: &str) -> Vec<MeshVertex> {
        let albedo = linear(color);
        let mut out = Vec::with_capacity((f.nu + 1) * (f.nv + 1));
        let mut sky = Vec::with_capacity(out.capacity());
        // 가장자리 들이기는 면이 아주 좁으면 가운데까지만
        let edge_u = EDGE_EPS.min(f.du * 0.5);
        let edge_v = EDGE_EPS.min(f.dv * 0.5);
        for i in 0..=f.nu {
            for j in 0..=f.nv {
                let a = f.du * i as f32 / f.nu as f32;
                let b = f.dv * j as f32 / f.nv as f32;
                let pos = f.origin + f.u * a + f.v * b;
                let sample = f.origin
                    + f.u * a.clamp(edge_u, f.du - edge_u)
                    + f.v * b.clamp(edge_v, f.dv - edge_v)
                    + f.n * NORMAL_EPS;
                // 소품 상자가 벽을 파고든 자리 — 지형만으로 잰다
                let inside = self
                    .occluders
                    .iter()
                    .any(|o| sample.cmpge(o.min).all() && sample.cmple(o.max).all());
                let bvh = if inside { self.terrain } else { self.bvh };
                let (ambient, light) = self.light_at(bvh, sample, f.n, f.u, f.v);
                sky.push(ambient);
                out.push(MeshVertex {
                    pos: pos.to_array(),
                    normal: f.n.to_array(),
                    uv: crate::surface::uv(texture, pos, f.u, f.v),
                    color: [albedo.x, albedo.y, albedo.z, 1.0],
                    light: [light.x, light.y, light.z, 1.0],
                    ..MeshVertex::default()
                });
            }
        }
        smooth_grid(&mut sky, f.nv + 1);
        for (v, sky) in out.iter_mut().zip(sky) {
            for (l, s) in v.light.iter_mut().zip(sky.to_array()) {
                *l += s;
            }
        }
        out
    }

    /// 한 점(면에서 조금 띄운 표본)의 빛 — 선형 RGB.
    fn light_at(&self, bvh: &Bvh, p: Vec3, n: Vec3, u: Vec3, v: Vec3) -> (Vec3, Vec3) {
        // 하늘·AO — 반구 광선을 위치 해시만큼 돌려 정점마다 줄무늬가 겹치지 않게
        let spin = hash(p) * std::f32::consts::TAU;
        let (s, c) = spin.sin_cos();
        let (ru, rv) = (u * c + v * s, v * c - u * s);
        let mut ambient = Vec3::ZERO;
        for d in &self.hemisphere {
            let dir = ru * d.x + rv * d.y + n * d.z;
            ambient += match self.nearest(bvh, p, dir, FAR) {
                None => self.sky,
                Some(t) => self.sky * (BOUNCE * (t / AO_RADIUS).min(1.0)),
            };
        }
        let ambient = ambient * (SKY_GAIN / self.hemisphere.len() as f32);
        let mut light = Vec3::ZERO;

        // 해
        let ndl = n.dot(self.sun_dir);
        if ndl > 0.0 && self.sun != Vec3::ZERO && !self.occluded(bvh, p, self.sun_dir, FAR) {
            light += self.sun * ndl;
        }

        // 점광원
        for &(pos, radius, color) in &self.lights {
            let to = pos - p;
            let d = to.length();
            if d >= radius || d < 1e-4 {
                continue;
            }
            let dir = to / d;
            let wrap = ((n.dot(dir) + 0.25) / 1.25).max(0.0);
            if wrap <= 0.0 || self.occluded(bvh, p, dir, d - 0.05) {
                continue;
            }
            let t = 1.0 - d / radius;
            light += color * (t * t * wrap);
        }
        (ambient, light)
    }
}

/// 하늘빛을 이웃과 고르게 섞는다(3×3, 두 번) — 정점마다 다른 광선의 잡음이
/// 셀 명암의 경계에 걸려 얼룩이 되지 않게. 해·점광원의 그림자는 섞지 않는다.
fn smooth_grid(values: &mut Vec<Vec3>, cols: usize) {
    let rows = values.len() / cols;
    for _ in 0..2 {
        let mut out = Vec::with_capacity(values.len());
        for r in 0..rows {
            for c in 0..cols {
                let mut sum = Vec3::ZERO;
                let mut n = 0.0;
                for y in r.saturating_sub(1)..(r + 2).min(rows) {
                    for x in c.saturating_sub(1)..(c + 2).min(cols) {
                        sum += values[y * cols + x];
                        n += 1.0;
                    }
                }
                out.push(sum / n);
            }
        }
        *values = out;
    }
}

/// 지형에 가려지는 거리 — 멀수록 성기게 훑는다(빛 가림용이라 정확한 교점이 필요 없다).
fn march(ground: &TerrainData, p: Vec3, dir: Vec3, far: f32) -> Option<f32> {
    let mut t = ground.cell * 0.5;
    while t < far.min(TERRAIN_SHADOW) {
        let q = p + dir * t;
        if dir.z >= 0.0 && q.z > ground.max_height {
            return None;
        }
        // 맵 밖은 트여 있다
        ground.world_to_cell(q.x, q.y)?;
        if ground.height_at(q.x, q.y).is_some_and(|h| q.z < h) {
            return Some(t);
        }
        t += (t * 0.18).max(ground.cell * 0.5);
    }
    None
}

/// 라이트 프로브 격자 — 공중의 점마다 "여기 서 있는 캐릭터가 받는 빛"(선형 RGB).
///
/// 캐릭터는 굽지 않으므로 구운 그림자·지붕 아래·광원을 이 격자로 따라간다. 값은 **캐릭터 주변광과 같은 척도**다 —
/// 탁 트인 한낮이면 `render::character_ambient` 와 같아서, 그 비율을 틴트에 곱하면 된다.
/// 상자 안에 묻힌 점은 비워 두고(`None`), 읽을 때 이웃 중 채워진 것만 섞는다.
#[derive(Clone, Debug, Default)]
pub struct ProbeGrid {
    origin: Vec3,
    step: Vec3,
    dims: [usize; 3],
    values: Vec<Option<Vec3>>,
    /// 지형이 있으면 격자의 높이는 땅에서 잰다 — 언덕 위아래가 같은 촘촘함을 갖는다.
    ground: Option<Arc<TerrainData>>,
}

impl ProbeGrid {
    /// 프로브 수 (빈 것 포함).
    #[must_use]
    pub fn count(&self) -> usize {
        self.values.len()
    }

    fn index(&self, x: usize, y: usize, z: usize) -> usize {
        (z * self.dims[1] + y) * self.dims[0] + x
    }

    /// 점 `p` 의 빛 — 둘러싼 여덟 프로브를 삼선형으로 섞는다(빈 것은 빼고). 격자 밖은 가장자리로 붙인다.
    #[must_use]
    pub fn sample(&self, p: Vec3) -> Option<Vec3> {
        if self.values.is_empty() {
            return None;
        }
        let p = match self.ground.as_ref().and_then(|g| g.height_at(p.x, p.y)) {
            Some(h) => p - Vec3::Z * h,
            None => p,
        };
        let mut sum = Vec3::ZERO;
        let mut weight = 0.0;
        let mut base = [0usize; 3];
        let mut frac = [0.0f32; 3];
        for axis in 0..3 {
            let n = self.dims[axis];
            if n < 2 {
                continue;
            }
            let t = ((p[axis] - self.origin[axis]) / self.step[axis]).clamp(0.0, (n - 1) as f32);
            let i = (t.floor() as usize).min(n - 2);
            base[axis] = i;
            frac[axis] = t - i as f32;
        }
        for corner in 0..8 {
            let mut idx = [0usize; 3];
            let mut w = 1.0;
            for axis in 0..3 {
                let up = corner >> axis & 1 == 1;
                if self.dims[axis] < 2 {
                    if up {
                        w = 0.0;
                    }
                    continue;
                }
                idx[axis] = base[axis] + usize::from(up);
                w *= if up { frac[axis] } else { 1.0 - frac[axis] };
            }
            if w <= 0.0 {
                continue;
            }
            if let Some(v) = self.values[self.index(idx[0], idx[1], idx[2])] {
                sum += v * w;
                weight += w;
            }
        }
        (weight > 1e-4).then(|| sum / weight)
    }
}

/// 프로브 격자를 굽는다 — 레벨(상자들) 둘레 + 위로 조금.
fn bake_probes(
    ctx: &Ctx<'_>,
    boxes: &[Aabb],
    ground: Option<Arc<TerrainData>>,
    threads: usize,
    cancel: &AtomicBool,
) -> Option<ProbeGrid> {
    let (lo, hi, max_xy) = if let Some(g) = &ground {
        let half = Vec3::new(g.map_size[0], g.map_size[1], 0.0) * 0.5;
        (
            Vec3::Z * 0.8 - half,
            half + Vec3::Z * PROBE_SKY,
            PROBE_MAX_XY * 2,
        )
    } else {
        let Some(first) = boxes.first() else {
            return Some(ProbeGrid::default());
        };
        let (lo, hi) = boxes.iter().fold((first.min, first.max), |(lo, hi), b| {
            (lo.min(b.min), hi.max(b.max))
        });
        (
            lo - Vec3::new(1.0, 1.0, 0.0),
            hi + Vec3::new(1.0, 1.0, 3.0),
            PROBE_MAX_XY,
        )
    };
    let step_z = if ground.is_some() { 3.0 } else { PROBE_STEP_Z };
    let extent = hi - lo;
    let count = |len: f32, step: f32, max: usize| ((len / step).ceil() as usize + 1).clamp(2, max);
    let dims = [
        count(extent.x, PROBE_STEP_XY, max_xy),
        count(extent.y, PROBE_STEP_XY, max_xy),
        count(extent.z, step_z, PROBE_MAX_Z),
    ];
    let step = Vec3::new(
        extent.x / (dims[0] - 1) as f32,
        extent.y / (dims[1] - 1) as f32,
        extent.z / (dims[2] - 1) as f32,
    );
    let total = dims[0] * dims[1] * dims[2];
    let position = |i: usize| {
        let x = i % dims[0];
        let y = (i / dims[0]) % dims[1];
        let z = i / (dims[0] * dims[1]);
        let p = lo + Vec3::new(x as f32 * step.x, y as f32 * step.y, z as f32 * step.z);
        let floor = ground.as_ref().and_then(|g| g.height_at(p.x, p.y));
        p + Vec3::Z * floor.unwrap_or(0.0)
    };
    let chunk = total.div_ceil(threads.max(1)).max(1);
    let parts: Vec<Option<Vec<Option<Vec3>>>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..total)
            .step_by(chunk)
            .map(|start| {
                let position = &position;
                let end = (start + chunk).min(total);
                scope.spawn(move || {
                    let mut out = Vec::with_capacity(end - start);
                    for i in start..end {
                        if i % 256 == 0 && cancel.load(Ordering::Relaxed) {
                            return None;
                        }
                        let p = position(i);
                        out.push((!ctx.bvh.inside(p)).then(|| ctx.probe_light(p)));
                    }
                    Some(out)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().ok().flatten())
            .collect()
    });
    let mut values = Vec::with_capacity(total);
    for part in parts {
        values.extend(part?);
    }
    Some(ProbeGrid {
        origin: lo,
        step,
        dims,
        values,
        ground,
    })
}

impl Ctx<'_> {
    /// 공중 한 점의 빛 — 캐릭터 주변광과 같은 척도(하늘 × 0.45 × 1.4 + 해 × 0.7).
    fn probe_light(&self, p: Vec3) -> Vec3 {
        let mut sky = Vec3::ZERO;
        for d in &self.hemisphere {
            sky += match self.nearest(self.bvh, p, *d, FAR) {
                None => self.sky,
                Some(t) => self.sky * (BOUNCE * (t / AO_RADIUS).min(1.0)),
            };
        }
        let mut light = sky * (SKY_GAIN * 1.4 / self.hemisphere.len() as f32);
        if self.sun != Vec3::ZERO && !self.occluded(self.bvh, p, self.sun_dir, FAR) {
            light += self.sun * 0.7;
        }
        for &(pos, radius, color) in &self.lights {
            let to = pos - p;
            let d = to.length();
            if d >= radius || d < 1e-4 || self.occluded(self.bvh, p, to / d, d - 0.05) {
                continue;
            }
            let t = 1.0 - d / radius;
            light += color * (t * t * 0.75);
        }
        light
    }
}

/// sRGB → 선형.
pub fn linear(c: [f32; 3]) -> Vec3 {
    let f = |v: f32| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    Vec3::new(f(c[0]), f(c[1]), f(c[2]))
}

/// 0..1 — 위치 해시.
fn hash(p: Vec3) -> f32 {
    let q = (p * 97.13).as_ivec3();
    let mut h = (q.x as u32).wrapping_mul(0x8DA6_B343)
        ^ (q.y as u32).wrapping_mul(0xD816_3841)
        ^ (q.z as u32).wrapping_mul(0xCB1A_B31F);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    (h & 0xFFFF) as f32 / 65536.0
}

/// 코사인 분포 반구 방향 (+Z 가 법선) — 해머슬리 점열.
fn hemisphere(count: usize) -> Vec<Vec3> {
    (0..count)
        .map(|i| {
            let a = (i as f32 + 0.5) / count as f32;
            let b = (i as u32).reverse_bits() as f32 / 4_294_967_296.0;
            let r = a.sqrt();
            let phi = std::f32::consts::TAU * b;
            Vec3::new(r * phi.cos(), r * phi.sin(), (1.0 - a).max(0.0).sqrt())
        })
        .collect()
}

/// 상자 BVH.
#[derive(Debug)]
struct Bvh {
    nodes: Vec<Node>,
    boxes: Vec<Aabb>,
}

#[derive(Debug, Clone, Copy)]
struct Node {
    bounds: Aabb,
    /// 잎이면 `boxes` 안 시작, 아니면 왼쪽 자식 번호 (오른쪽은 +1).
    first: u32,
    /// 잎의 상자 수 (0 이면 안쪽 노드).
    count: u32,
}

impl Bvh {
    fn build(boxes: &[Aabb]) -> Self {
        let mut order: Vec<Aabb> = boxes.to_vec();
        let mut nodes = Vec::with_capacity(boxes.len() * 2);
        if order.is_empty() {
            return Self {
                nodes,
                boxes: order,
            };
        }
        nodes.push(Node {
            bounds: order[0],
            first: 0,
            count: 0,
        });
        Self::split(&mut nodes, &mut order, 0, 0, boxes.len());
        Self {
            nodes,
            boxes: order,
        }
    }

    fn split(nodes: &mut Vec<Node>, items: &mut [Aabb], node: usize, start: usize, end: usize) {
        let slice = &mut items[start..end];
        let bounds = slice.iter().skip(1).fold(slice[0], |acc, b| Aabb {
            min: acc.min.min(b.min),
            max: acc.max.max(b.max),
        });
        nodes[node].bounds = bounds;
        if slice.len() <= LEAF {
            nodes[node].first = start as u32;
            nodes[node].count = slice.len() as u32;
            return;
        }
        // 중심이 가장 넓게 퍼진 축의 가운데로 나눈다
        let (lo, hi) = slice.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), b| {
            let c = b.center();
            (lo.min(c), hi.max(c))
        });
        let spread = hi - lo;
        let axis = if spread.x >= spread.y && spread.x >= spread.z {
            0
        } else if spread.y >= spread.z {
            1
        } else {
            2
        };
        let mid = slice.len() / 2;
        slice.select_nth_unstable_by(mid, |a, b| a.center()[axis].total_cmp(&b.center()[axis]));
        let left = nodes.len();
        let empty = Node {
            bounds,
            first: 0,
            count: 0,
        };
        nodes.push(empty);
        nodes.push(empty);
        nodes[node].first = left as u32;
        nodes[node].count = 0;
        Self::split(nodes, items, left, start, start + mid);
        Self::split(nodes, items, left + 1, start + mid, end);
    }

    /// 광선이 `tmax` 안에서 무엇이든 맞나.
    fn occluded(&self, o: Vec3, d: Vec3, tmax: f32) -> bool {
        self.walk(o, d, tmax, true).is_some()
    }

    /// 가장 가까이 맞는 거리.
    fn nearest(&self, o: Vec3, d: Vec3, tmax: f32) -> Option<f32> {
        self.walk(o, d, tmax, false)
    }

    fn walk(&self, o: Vec3, d: Vec3, tmax: f32, any: bool) -> Option<f32> {
        if self.nodes.is_empty() {
            return None;
        }
        let mut best = tmax;
        let mut hit = false;
        let mut stack = [0u32; 64];
        let mut top = 1;
        while top > 0 {
            top -= 1;
            let node = self.nodes[stack[top] as usize];
            match node.bounds.ray(o, d) {
                Some(t) if t <= best => {}
                _ => continue,
            }
            if node.count > 0 {
                let range = node.first as usize..(node.first + node.count) as usize;
                for b in &self.boxes[range] {
                    if let Some(t) = b.ray(o, d)
                        && t <= best
                    {
                        if any {
                            return Some(t);
                        }
                        best = t;
                        hit = true;
                    }
                }
            } else if top + 2 <= stack.len() {
                stack[top] = node.first;
                stack[top + 1] = node.first + 1;
                top += 2;
            }
        }
        hit.then_some(best)
    }

    /// 점이 어느 상자 안에 있나.
    fn inside(&self, p: Vec3) -> bool {
        if self.nodes.is_empty() {
            return false;
        }
        let within = |b: &Aabb| p.cmpgt(b.min).all() && p.cmplt(b.max).all();
        let mut stack = vec![0u32];
        while let Some(i) = stack.pop() {
            let node = self.nodes[i as usize];
            if !within(&node.bounds) {
                continue;
            }
            if node.count > 0 {
                let range = node.first as usize..(node.first + node.count) as usize;
                if self.boxes[range].iter().any(within) {
                    return true;
                }
            } else {
                stack.push(node.first);
                stack.push(node.first + 1);
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 언덕 하나와 낮은 해 — 반대쪽 땅이 그늘지고, 캐릭터 프로브도 따라간다.
    #[test]
    fn a_hill_shades_the_ground_and_the_probes_behind_it() {
        let tspec = TerrainSpec {
            cell: 2.0,
            min_height: 0.0,
            max_height: 40.0,
            ..TerrainSpec::default()
        };
        let mut t = TerrainData::flat([128.0, 128.0], &tspec, 0.0);
        for gy in 0..t.rows {
            for gx in 0..t.cols {
                let (x, y) = t.vertex_xy(gx, gy);
                t.set_vertex_height(gx, gy, (24.0 - x.hypot(y)).max(0.0));
            }
        }
        let mut spec = GameSpec::starter();
        spec.blocks.clear();
        spec.lights.clear();
        spec.environment.sun.azimuth_deg = 0.0; // 해는 +X 쪽
        spec.environment.sun.elevation_deg = 25.0;
        spec.environment.sun.intensity = 1.0;
        let input = BakeInput::from_spec(&spec, (8, 0.75)).with_terrain(Some((Arc::new(t), tspec)));
        let baked = bake(&input, &AtomicBool::new(false)).unwrap();
        assert_eq!(baked.chunks.len(), 4);
        let light = |x: f32| {
            baked
                .chunks
                .iter()
                .flat_map(|c| &c.lods[0].0.vertices)
                .find(|v| v.pos[0] == x && v.pos[1] == 0.0 && v.pos[2] > -0.1)
                .unwrap()
                .light[0]
        };
        assert!(
            light(-30.0) < light(40.0) * 0.6,
            "{} {}",
            light(-30.0),
            light(40.0)
        );
        let probe = |x: f32| baked.probes.sample(Vec3::new(x, 0.0, 1.0)).unwrap().x;
        assert!(probe(-30.0) < probe(40.0) * 0.6);
    }
    use crate::spec::BlockSpec;

    fn block(center: [f32; 3], size: [f32; 3]) -> BlockSpec {
        BlockSpec {
            center,
            size,
            color: [0.5; 3],
            texture: String::new(),
        }
    }

    fn scene(blocks: Vec<BlockSpec>) -> GameSpec {
        let mut spec = GameSpec::starter();
        spec.blocks = blocks;
        spec.lights.clear();
        spec
    }

    /// 윗면(+Z) 정점 중 (x, y) 에 가장 가까운 것의 밝기.
    fn top_light(baked: &Baked, x: f32, y: f32, z: f32) -> f32 {
        baked
            .vertices
            .iter()
            .filter(|v| v.normal[2] > 0.5 && (v.pos[2] - z).abs() < 1e-3)
            .min_by(|a, b| {
                let d = |v: &MeshVertex| (v.pos[0] - x).powi(2) + (v.pos[1] - y).powi(2);
                d(a).total_cmp(&d(b))
            })
            .map(|v| v.light[0] + v.light[1] + v.light[2])
            .unwrap()
    }

    fn run(spec: &GameSpec) -> Baked {
        bake(
            &BakeInput::from_spec(spec, (AO_RAYS, CELL)),
            &AtomicBool::new(false),
        )
        .unwrap()
    }

    #[test]
    fn a_box_casts_a_sun_shadow_on_the_floor() {
        let mut spec = scene(vec![
            block([0.0, 0.0, -0.5], [30.0, 30.0, 1.0]),
            block([0.0, 0.0, 1.5], [2.0, 2.0, 3.0]),
        ]);
        // 해가 +X 쪽에서 비스듬히 — 그림자는 -X 쪽에
        spec.environment.sun = SunSpec {
            elevation_deg: 35.0,
            azimuth_deg: 0.0,
            ..SunSpec::day()
        };
        let baked = run(&spec);
        let shadow = top_light(&baked, -2.5, 0.0, 0.0);
        let open = top_light(&baked, 8.0, 8.0, 0.0);
        assert!(shadow < open * 0.6, "그림자 {shadow} / 양지 {open}");
    }

    #[test]
    fn corners_are_darker_than_open_floor() {
        let mut spec = scene(vec![
            block([0.0, 0.0, -0.5], [30.0, 30.0, 1.0]),
            block([0.0, 5.0, 2.0], [30.0, 1.0, 4.0]),
        ]);
        spec.environment.sun.intensity = 0.0;
        let baked = run(&spec);
        let corner = top_light(&baked, 0.0, 4.5, 0.0);
        let open = top_light(&baked, 0.0, -8.0, 0.0);
        assert!(corner < open * 0.85, "구석 {corner} / 트인 곳 {open}");
    }

    #[test]
    fn a_point_light_does_not_leak_through_a_wall() {
        let mut spec = scene(vec![
            block([0.0, 0.0, -0.5], [30.0, 30.0, 1.0]),
            block([0.0, 0.0, 2.0], [0.4, 30.0, 4.0]),
        ]);
        spec.environment.sun.intensity = 0.0;
        spec.environment.ambient = [0.0; 3];
        spec.lights.push(LightSpec {
            pos: [-2.0, 0.0, 1.5],
            color: [1.0, 0.8, 0.5],
            radius: 8.0,
            intensity: 2.0,
        });
        let baked = run(&spec);
        let lit = top_light(&baked, -2.0, 0.0, 0.0);
        let behind = top_light(&baked, 2.0, 0.0, 0.0);
        assert!(lit > 0.5, "광원 쪽은 밝다: {lit}");
        assert!(behind < 1e-4, "벽 너머는 빛이 없다: {behind}");
    }

    #[test]
    fn a_prop_occluder_shadows_the_floor_without_adding_faces() {
        let spec = scene(vec![block([0.0, 0.0, -0.5], [20.0, 20.0, 1.0])]);
        let plain = BakeInput::from_spec(&spec, (AO_RAYS, CELL));
        let cancel = AtomicBool::new(false);
        let open = bake(&plain, &cancel).unwrap();
        let prop = Aabb {
            min: Vec3::new(-1.0, -1.0, 0.0),
            max: Vec3::new(1.0, 1.0, 3.0),
        };
        let with = plain.clone().with_occluders(vec![prop]);
        assert_ne!(with.key, plain.key, "상자가 바뀌면 다시 굽는다");
        let shadowed = bake(&with, &cancel).unwrap();
        assert_eq!(shadowed.faces, open.faces, "소품은 면을 만들지 않는다");
        // 소품 바로 옆 바닥이 더 어둡다 (구석 어둠 + 그림자)
        let near = |b: &Baked| {
            b.vertices
                .iter()
                .filter(|v| v.normal[2] > 0.9 && Vec3::from(v.pos).truncate().length() < 1.6)
                .map(|v| v.light[0])
                .sum::<f32>()
        };
        assert!(near(&shadowed) < near(&open) * 0.95);
    }

    #[test]
    fn buried_faces_are_not_built() {
        // 맞붙여 쌓은 두 상자 — 아래 상자의 윗면과 위 상자의 아랫면은 묻힌다
        let spec = scene(vec![
            block([0.0, 0.0, 0.5], [2.0, 2.0, 1.0]),
            block([0.0, 0.0, 1.5], [2.0, 2.0, 1.0]),
        ]);
        let baked = run(&spec);
        assert_eq!(baked.faces, 10);
        assert!(baked.vertices.iter().all(|v| v.light[3] == 1.0));
        assert_eq!(baked.indices.len() % 3, 0);
        assert!(
            baked
                .indices
                .iter()
                .all(|&i| (i as usize) < baked.vertices.len())
        );
    }

    #[test]
    fn baking_is_deterministic_and_can_be_cancelled() {
        let spec = GameSpec::starter();
        let a = run(&spec);
        let b = run(&spec);
        assert_eq!(a.vertices, b.vertices);
        assert!(
            bake(
                &BakeInput::from_spec(&spec, (AO_RAYS, CELL)),
                &AtomicBool::new(true)
            )
            .is_none()
        );
    }

    #[test]
    fn the_key_changes_only_with_static_parts() {
        let spec = GameSpec::starter();
        let mut moved = spec.clone();
        moved.enemies[0].pos[0] += 3.0;
        moved.title = String::from("다른 제목");
        assert_eq!(
            BakeInput::from_spec(&spec, (AO_RAYS, CELL)).key,
            BakeInput::from_spec(&moved, (AO_RAYS, CELL)).key
        );
        moved.blocks[1].size[2] += 1.0;
        assert_ne!(
            BakeInput::from_spec(&spec, (AO_RAYS, CELL)).key,
            BakeInput::from_spec(&moved, (AO_RAYS, CELL)).key
        );
    }

    #[test]
    fn probes_are_darker_under_a_roof_and_skip_solid_space() {
        let spec = scene(vec![
            block([0.0, 0.0, -0.5], [40.0, 40.0, 1.0]),
            // 지붕 — 기둥 없이 떠 있는 판 (아래는 그늘)
            block([10.0, 0.0, 3.0], [10.0, 10.0, 0.4]),
            // 두꺼운 벽 — 안쪽 프로브는 빈다
            block([-10.0, 0.0, 2.0], [4.0, 4.0, 4.0]),
        ]);
        let baked = run(&spec);
        assert!(baked.probes.count() > 0);
        let open = baked.probes.sample(Vec3::new(-2.0, -12.0, 1.0)).unwrap();
        let shade = baked.probes.sample(Vec3::new(10.0, 0.0, 1.0)).unwrap();
        assert!(shade.x < open.x * 0.6, "지붕 아래 {shade} / 트인 곳 {open}");
        // 벽 바로 옆은 바깥 프로브만 섞어 값이 나오고, 두꺼운 벽 한가운데는 섞을 것이 없다
        assert!(baked.probes.sample(Vec3::new(-7.6, 0.0, 1.5)).is_some());
        assert!(baked.probes.sample(Vec3::new(-10.0, 0.0, 2.0)).is_none());
        assert!(
            baked.probes.values.iter().any(Option::is_none),
            "묻힌 프로브는 빈다"
        );
    }

    #[test]
    fn an_open_probe_matches_the_character_ambient_scale() {
        // 트인 한낮의 프로브는 캐릭터 주변광(하늘 0.45×1.4 + 해 0.8×0.7)과 거의 같아야 한다
        let spec = scene(vec![block([0.0, 0.0, -0.5], [200.0, 200.0, 1.0])]);
        let baked = run(&spec);
        let p = baked.probes.sample(Vec3::new(0.0, 0.0, 1.5)).unwrap();
        let env = &spec.environment;
        let expect = linear(env.ambient) * (SKY_GAIN * 1.4)
            + linear(env.sun.color) * (env.sun.intensity * SUN_GAIN * 0.7);
        assert!((p - expect).length() < 0.05, "{p} / {expect}");
    }

    #[test]
    fn low_quality_bakes_fewer_vertices() {
        let spec = GameSpec::starter();
        let high = run(&spec);
        let low = bake(
            &BakeInput::from_spec(&spec, (16, 0.75)),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(low.vertices.len() < high.vertices.len());
        assert_ne!(
            BakeInput::from_spec(&spec, (16, 0.75)).key,
            BakeInput::from_spec(&spec, (AO_RAYS, CELL)).key,
            "품질이 바뀌면 다시 굽는다"
        );
    }

    #[test]
    fn the_bvh_agrees_with_brute_force() {
        let boxes: Vec<Aabb> = (0..200)
            .map(|i| {
                let f = i as f32;
                Aabb::from_center(
                    Vec3::new(
                        (f * 7.3) % 40.0 - 20.0,
                        (f * 3.1) % 40.0 - 20.0,
                        (f * 1.7) % 6.0,
                    ),
                    Vec3::new(1.0 + f % 3.0, 1.0 + (f * 0.5) % 2.0, 1.0),
                )
            })
            .collect();
        let bvh = Bvh::build(&boxes);
        for k in 0..100 {
            let a = k as f32 * 0.37;
            let o = Vec3::new(a.cos() * 30.0, a.sin() * 30.0, 2.0);
            let d = (-o + Vec3::new(a.sin() * 5.0, 0.0, 1.0)).normalize();
            let brute = boxes
                .iter()
                .filter_map(|b| b.ray(o, d))
                .filter(|t| *t <= 100.0)
                .fold(None, |m: Option<f32>, t| Some(m.map_or(t, |m| m.min(t))));
            assert_eq!(bvh.nearest(o, d, 100.0), brute, "광선 {k}");
        }
    }

    /// 텍스처가 같은 면끼리 한 구간으로 모이고, 이웃 상자의 무늬가 월드 좌표로 이어진다.
    #[test]
    fn faces_are_grouped_by_texture_with_world_aligned_uvs() {
        let mut spec = GameSpec::starter();
        let textured = |x: f32, name: &str| BlockSpec {
            texture: name.to_owned(),
            ..block([x, 0.0, 0.5], [1.0, 1.0, 1.0])
        };
        spec.blocks = vec![
            textured(0.0, "brick"),
            textured(5.0, ""),
            textured(1.5, "brick"),
        ];
        let input = BakeInput::from_spec(&spec, (4, 1.0));
        let b = bake(&input, &AtomicBool::new(false)).unwrap();
        let names: Vec<_> = b
            .groups
            .iter()
            .map(|g| (g.texture.as_str(), g.count))
            .collect();
        assert_eq!(names, [("", 36), ("brick", 72)]);
        assert_eq!(b.groups[1].first, 36);
        for &i in &b.indices[36..] {
            let v = &b.vertices[i as usize];
            if v.normal == [0.0, 0.0, 1.0] {
                assert!((v.uv[0] - v.pos[0] / 2.0).abs() < 1e-5);
                assert!((v.uv[1] + v.pos[1] / 2.0).abs() < 1e-5);
            }
        }
        // 텍스처만 바꿔도 다시 굽는다
        let key = input.key;
        spec.blocks[1].texture = String::from("wood");
        assert_ne!(BakeInput::from_spec(&spec, (4, 1.0)).key, key);
    }
}
