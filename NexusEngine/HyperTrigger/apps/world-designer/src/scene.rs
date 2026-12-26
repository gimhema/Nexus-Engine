//! 3D 뷰포트 렌더링 · 카메라(자유 원근 / 위에서 보기 정사영) · 피킹 · 기즈모.
//!
//! HyperTrigger 본체(`hyper_trigger/src/render.rs`)와 동일한 하늘·안개·화풍(코믹 잉크)·
//! 해 방향을 사용해 디자이너에서 보는 모습이 게임과 같게 한다.

use std::collections::{BTreeMap, BTreeSet};

use nexus_core::{Camera2d, Camera3d, Mat4, Quat, Vec2, Vec3};
use nexus_render::{
    Bloom, Cel, DrawLayer, Fog, Ink, Lighting, MeshAlpha, MeshDesc, MeshId, MeshPart, MeshVertex,
    PointLight, RenderCommand, Renderer, TextureDesc, TextureId,
};
use nexus_world::{ChunkCoord, EditorMeta, Environment, Map, srgb_to_linear};

use crate::models::ModelLibrary;
use crate::ops;
use crate::sky;

/// 굽지 않은 뷰에서 보낼 최대 실시간 점광원 수.
const MAX_LIVE_LIGHTS: usize = 56;

/// 기즈모 편집 모드.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GizmoMode {
    #[default]
    Move,
    Rotate,
    Scale,
    /// 블록 면 끌어 크기 바꾸기.
    FaceResize,
}

impl GizmoMode {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Move => "이동 (G/W)",
            Self::Rotate => "회전 (R)",
            Self::Scale => "크기 (S)",
            Self::FaceResize => "면 끌기 (B)",
        }
    }
}

/// 3D 기즈모 손잡이 종류.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GizmoHandle {
    AxisX,
    AxisY,
    AxisZ,
    RotateZ,
    FacePosX,
    FaceNegX,
    FacePosY,
    FaceNegY,
    FacePosZ,
    FaceNegZ,
}

impl GizmoHandle {
    /// 이동·크기·면 끌기의 월드 방향 벡터.
    #[must_use]
    pub const fn axis_dir(self) -> Vec3 {
        match self {
            Self::AxisX | Self::FacePosX => Vec3::X,
            Self::FaceNegX => Vec3::NEG_X,
            Self::AxisY | Self::FacePosY => Vec3::Y,
            Self::FaceNegY => Vec3::NEG_Y,
            Self::AxisZ | Self::FacePosZ | Self::RotateZ => Vec3::Z,
            Self::FaceNegZ => Vec3::NEG_Z,
        }
    }
}

/// 종류별 오버레이 표시 토글 (요구사항 7.2).
#[derive(Clone, Copy, Debug)]
pub struct OverlayVisibility {
    pub grid: bool,
    pub human_scale: bool,
    pub comic_style: bool,
    pub spawns: bool,
    pub lights: bool,
    pub exits: bool,
    pub interactables: bool,
    pub encounters: bool,
    pub regions: bool,
}

impl Default for OverlayVisibility {
    fn default() -> Self {
        Self {
            grid: true,
            human_scale: true,
            comic_style: true,
            spawns: true,
            lights: true,
            exits: true,
            interactables: true,
            encounters: true,
            regions: true,
        }
    }
}

/// 뷰포트 위에 egui 로 그릴 2D 이름표.
#[derive(Clone, Debug)]
pub struct SceneLabel {
    pub screen_px: Vec2,
    pub text: String,
    pub color: [u8; 3],
}

/// 뷰 카메라 — 자유 3D 원근(`Camera3d`)과 위에서 보기 정사영(`Camera2d`) 전환.
#[derive(Clone, Copy, Debug)]
pub struct ViewCamera {
    pub top_down: bool,
    pub persp: Camera3d,
    pub ortho: Camera2d,
}

impl Default for ViewCamera {
    fn default() -> Self {
        Self {
            top_down: false,
            persp: Camera3d {
                pos: Vec3::new(-14.0, -14.0, 8.0),
                yaw: 0.78,
                pitch: -0.34,
                fov_y: 65f32.to_radians(),
                near: 0.08,
                far: 1200.0,
                viewport: (1280, 720),
            },
            ortho: Camera2d {
                center: Vec2::ZERO,
                view_height: 50.0,
                viewport: (1280, 720),
                pitch: Camera2d::PITCH_TOPDOWN,
                yaw: 0.0,
            },
        }
    }
}

impl ViewCamera {
    pub fn set_viewport(&mut self, w: u32, h: u32) {
        let vp = (w.max(1), h.max(1));
        self.persp.viewport = vp;
        self.ortho.viewport = vp;
    }

    #[must_use]
    pub fn view_proj(&self) -> Mat4 {
        if self.top_down {
            self.ortho.view_proj()
        } else {
            self.persp.view_proj()
        }
    }

    #[must_use]
    pub fn eye_pos(&self) -> Vec3 {
        if self.top_down {
            Vec3::new(self.ortho.center.x, self.ortho.center.y, 120.0)
        } else {
            self.persp.pos
        }
    }

    /// 뷰포트 기준 픽셀 좌표 → `(광선 원점, 단위 방향)`.
    #[must_use]
    pub fn screen_ray(&self, px: Vec2) -> (Vec3, Vec3) {
        if self.top_down {
            let w = self.ortho.screen_to_world(px);
            (Vec3::new(w.x, w.y, 200.0), Vec3::NEG_Z)
        } else {
            (self.persp.pos, self.persp.screen_ray(px))
        }
    }

    /// 월드 점 → 뷰포트 기준 픽셀 좌표.
    #[must_use]
    pub fn world_to_screen(&self, p: Vec3) -> Option<Vec2> {
        if self.top_down {
            Some(self.ortho.world_to_screen(Vec2::new(p.x, p.y)))
        } else {
            self.persp.world_to_screen(p)
        }
    }

    /// 지정 월드 지점을 화면 가운데로 맞춘다 (`F` 키).
    pub fn focus_on(&mut self, target: Vec3, radius: f32) {
        let dist = (radius * 2.6).clamp(5.0, 80.0);
        if self.top_down {
            self.ortho.center = Vec2::new(target.x, target.y);
            self.ortho.view_height = (radius * 4.0).clamp(12.0, 200.0);
        } else {
            let dir = self.persp.forward();
            self.persp.pos = target - dir * dist;
        }
    }

    /// 탑다운 ↔ 자유 시점 전환 시 바라보는 중심을 이어 준다.
    pub fn toggle_top_down(&mut self) {
        if self.top_down {
            self.top_down = false;
            self.persp.pos = Vec3::new(
                self.ortho.center.x - 10.0,
                self.ortho.center.y - 10.0,
                (self.ortho.view_height * 0.3).clamp(4.0, 50.0),
            );
            self.persp.yaw = 0.78;
            self.persp.pitch = -0.45;
        } else {
            // 자유 시선이 바닥 z=0 을 만나는 곳을 중심으로
            let fwd = self.persp.forward();
            let focus = if fwd.z < -0.05 {
                let t = ((0.0 - self.persp.pos.z) / fwd.z).clamp(2.0, 120.0);
                self.persp.pos + fwd * t
            } else {
                self.persp.pos + fwd * 12.0
            };
            self.ortho.center = Vec2::new(focus.x, focus.y);
            self.ortho.view_height = (self.persp.pos.z.abs() * 2.4).clamp(18.0, 180.0);
            self.top_down = true;
        }
    }
}

/// GPU 에 올려 둔 공용 메쉬 묶음.
#[derive(Debug)]
pub struct SceneMeshes {
    pub lit_cube: MeshId,
    pub glow_cube: MeshId,
    pub ball_glow: MeshId,
    pub shadow: MeshId,
    pub sky: Option<(MeshId, String)>,
    /// 지형 조각 메쉬 캐시 (`ChunkCoord → (lod, MeshId)`).
    pub terrain_chunks: BTreeMap<ChunkCoord, (u8, MeshId)>,
}

impl SceneMeshes {
    /// 기본 큐브·공·그림자 메쉬를 GPU 에 올린다.
    ///
    /// # Errors
    /// 렌더러 업로드 실패 시.
    pub fn init(renderer: &mut dyn Renderer) -> Result<Self, String> {
        let (cv, ci) = cube_geometry();
        let lit_parts = cube_parts(false);
        let glow_parts = cube_parts(true);
        let lit_cube = renderer
            .load_mesh(&MeshDesc {
                label: "designer_cube_lit",
                vertices: &cv,
                indices: &ci,
                parts: &lit_parts,
            })
            .map_err(|e| e.to_string())?;
        let glow_cube = renderer
            .load_mesh(&MeshDesc {
                label: "designer_cube_glow",
                vertices: &cv,
                indices: &ci,
                parts: &glow_parts,
            })
            .map_err(|e| e.to_string())?;

        let (bv, bi) = ball_geometry();
        let bpart = [ball_part(bi.len() as u32, true)];
        let ball_glow = renderer
            .load_mesh(&MeshDesc {
                label: "designer_ball_glow",
                vertices: &bv,
                indices: &bi,
                parts: &bpart,
            })
            .map_err(|e| e.to_string())?;

        let sh_rgba = shadow_texture(32);
        let sh_tex = renderer
            .load_texture(&TextureDesc {
                label: "designer_blob_shadow",
                width: 32,
                height: 32,
                rgba: &sh_rgba,
            })
            .map_err(|e| e.to_string())?;
        let (sv, si) = shadow_geometry();
        let spart = [shadow_part(sh_tex)];
        let shadow = renderer
            .load_mesh(&MeshDesc {
                label: "designer_shadow",
                vertices: &sv,
                indices: &si,
                parts: &spart,
            })
            .map_err(|e| e.to_string())?;

        Ok(Self {
            lit_cube,
            glow_cube,
            ball_glow,
            shadow,
            sky: None,
            terrain_chunks: BTreeMap::new(),
        })
    }

    /// 환경이 바뀌었으면 하늘 돔 메쉬를 갱신한다.
    pub fn ensure_sky(&mut self, renderer: &mut dyn Renderer, env: &Environment, name: &str) {
        let k = sky::key(env, name);
        if self.sky.as_ref().is_some_and(|(_, old)| old == &k) {
            return;
        }
        if let Some((old_id, _)) = self.sky.take() {
            let _ = renderer.unload_mesh(old_id);
        }
        let (verts, idx) = sky::geometry(env, name);
        let part = [sky::part(idx.len() as u32)];
        if let Ok(mesh) = renderer.load_mesh(&MeshDesc {
            label: "designer_sky",
            vertices: &verts,
            indices: &idx,
            parts: &part,
        }) {
            self.sky = Some((mesh, k));
        }
    }

    /// 지형 조각 캐시를 모두 비운다 (맵 전환 시).
    pub fn clear_terrain(&mut self, renderer: &mut dyn Renderer) {
        for (_, (_, id)) in std::mem::take(&mut self.terrain_chunks) {
            let _ = renderer.unload_mesh(id);
        }
    }

    /// 지형이 있는 맵의 조각 메쉬들을 카메라 거리에 맞는 LOD 로 동기화한다.
    pub fn sync_terrain(&mut self, renderer: &mut dyn Renderer, map: &Map, eye: Vec3) {
        let Some(td) = &map.terrain_data else {
            if !self.terrain_chunks.is_empty() {
                self.clear_terrain(renderer);
            }
            return;
        };
        let (cx_n, cy_n) = td.chunk_counts();
        let half_w = map.size[0] * 0.5;
        let half_h = map.size[1] * 0.5;
        for cy in 0..cy_n {
            for cx in 0..cx_n {
                let coord = ChunkCoord { x: cx, y: cy };
                let center = Vec3::new(
                    -half_w + (cx as f32 + 0.5) * nexus_world::CHUNK_METERS,
                    half_h - (cy as f32 + 0.5) * nexus_world::CHUNK_METERS,
                    0.0,
                );
                let dist = center.distance(eye);
                let lod = if dist < 120.0 {
                    0
                } else if dist < 240.0 {
                    1
                } else {
                    2
                };
                if self
                    .terrain_chunks
                    .get(&coord)
                    .is_some_and(|&(l, _)| l == lod)
                {
                    continue;
                }
                if let Some((_, old)) = self.terrain_chunks.remove(&coord) {
                    let _ = renderer.unload_mesh(old);
                }
                let mesh_data = map.terrain_chunk(coord, lod);
                if mesh_data.vertices.is_empty() || mesh_data.indices.is_empty() {
                    continue;
                }
                let part = [MeshPart {
                    first: 0,
                    count: mesh_data.indices.len() as u32,
                    texture: TextureId::WHITE,
                    color: [1.0; 4],
                    shade: [0.62, 0.64, 0.72],
                    alpha: MeshAlpha::Opaque,
                    unlit: false,
                    double_sided: false,
                    outline: None,
                    dyed: false,
                }];
                if let Ok(id) = renderer.load_mesh(&MeshDesc {
                    label: "terrain_chunk",
                    vertices: &mesh_data.vertices,
                    indices: &mesh_data.indices,
                    parts: &part,
                }) {
                    self.terrain_chunks.insert(coord, (lod, id));
                }
            }
        }
    }
}

/// 3D 뷰 한 프레임의 렌더 명령과 2D 이름표를 쌓는다.
#[allow(clippy::too_many_arguments)]
pub fn build_scene(
    map: &Map,
    editor: &EditorMeta,
    models: &ModelLibrary,
    meshes: &SceneMeshes,
    cam: &ViewCamera,
    viewport: [u32; 4],
    overlays: &OverlayVisibility,
    selected: &BTreeSet<String>,
    primary: Option<&str>,
    gizmo_mode: GizmoMode,
    hovered_handle: Option<GizmoHandle>,
    out: &mut Vec<RenderCommand>,
    labels: &mut Vec<SceneLabel>,
) {
    let [vx, vy, vw, vh] = viewport;
    if vw == 0 || vh == 0 {
        return;
    }
    let env = &map.environment;
    out.push(RenderCommand::SetViewport {
        x: vx,
        y: vy,
        width: vw,
        height: vh,
    });

    let (right, up) = sun_basis(Vec3::from(env.sun.direction()));
    out.push(RenderCommand::SetCamera {
        view_proj: cam.view_proj(),
        right,
        up,
    });

    // 하늘 돔 (원근 모드에서만 — 탑다운에서는 깔끔한 배경)
    if !cam.top_down
        && let Some((sky_mesh, _)) = meshes.sky
    {
        out.push(RenderCommand::SetLayer(DrawLayer::Backdrop));
        out.push(draw_tinted(
            sky_mesh,
            Mat4::from_translation(cam.persp.pos),
            [1.0; 4],
        ));
    }

    // 조명 · 안개 · 코믹 화풍 (HyperTrigger 와 동일)
    let amb_lin = character_ambient(env);
    let fog = (!cam.top_down && env.fog.enabled()).then_some(Fog {
        color: env.fog.color,
        start: env.fog.start,
        end: env.fog.end,
    });
    let comic = overlays.comic_style && env.style.comic_on() && !cam.top_down;
    out.push(RenderCommand::SetLighting(Lighting {
        ambient: encode_srgb_clamped(amb_lin),
        steps: 0,
        dither: false,
        ground: Some(encode_srgb_clamped(amb_lin * 0.45)),
        fog,
        cel: comic.then_some(Cel {
            bands: env.style.bands,
            hatch: env.style.hatching,
            hatch_spacing: 0.45,
            shade: env.style.shade_tint,
        }),
    }));
    if comic {
        let (cr, cu, _) = cam.persp.basis();
        let end = if env.fog.enabled() {
            env.fog.end
        } else {
            120.0
        };
        out.push(RenderCommand::SetInk(Ink {
            color: env.style.ink_color,
            width: env.style.ink_width * vh as f32 / 1080.0,
            silhouette: 0.02,
            crease_deg: 38.0,
            fade_start: (end * 0.45).min(40.0),
            fade_end: end,
            saturation: env.style.saturation,
            near: cam.persp.near,
            far: cam.persp.far,
            half_fov_y: cam.persp.fov_y * 0.5,
            eye: cam.persp.pos,
            right: cr,
            up: cu,
            wobble: 0.0,
            inner: 0.8,
        }));
    }
    out.push(RenderCommand::SetBloom(Bloom { strength: 0.65 }));

    // 실시간 근사 점광원 (가까운 56개)
    let eye = cam.eye_pos();
    let mut near_lights: Vec<_> = map
        .lights
        .iter()
        .filter(|l| !is_hidden(editor, &l.id))
        .collect();
    near_lights.sort_by(|a, b| {
        let da = Vec3::from(a.pos).distance_squared(eye);
        let db = Vec3::from(b.pos).distance_squared(eye);
        da.total_cmp(&db)
    });
    near_lights.truncate(MAX_LIVE_LIGHTS);
    for l in near_lights {
        out.push(RenderCommand::AddLight(PointLight {
            pos: Vec3::from(l.pos),
            color: l.color,
            radius: l.radius,
            intensity: l.intensity,
            baked: false,
        }));
    }

    // ── Object 층: 지형 · 블록 · 소품 ──
    out.push(RenderCommand::SetLayer(DrawLayer::Object));

    // 지형 조각
    for &(_, mesh) in meshes.terrain_chunks.values() {
        out.push(draw_tinted(mesh, Mat4::IDENTITY, [1.0; 4]));
    }

    // 블록
    for b in &map.blocks {
        if is_hidden(editor, &b.id) {
            continue;
        }
        out.push(draw(
            meshes.lit_cube,
            boxed(Vec3::from(b.center), Vec3::from(b.size)),
            b.color,
        ));
    }

    // 소품 + 블롭 그림자
    for p in &map.props {
        if is_hidden(editor, &p.id) {
            continue;
        }
        let feet = Vec3::from(p.pos);
        if let Some(m) = models.get(&p.model) {
            out.push(draw_tinted(
                m.mesh,
                m.transform(feet, p.yaw_deg.to_radians(), p.height),
                [1.0; 4],
            ));
            let d = m.shadow_diameter(p.height);
            out.push(draw_tinted(
                meshes.shadow,
                boxed(feet + Vec3::Z * 0.015, Vec3::new(d, d, 1.0)),
                [1.0; 4],
            ));
        } else {
            // 없는 모델은 자홍색 상자로 눈에 띄게 표시
            let h = if p.height > 0.0 { p.height } else { 1.2 };
            out.push(draw(
                meshes.lit_cube,
                Mat4::from_scale_rotation_translation(
                    Vec3::new(h * 0.5, h * 0.5, h),
                    Quat::from_rotation_z(p.yaw_deg.to_radians()),
                    feet + Vec3::Z * (h * 0.5),
                ),
                [0.85, 0.2, 0.75],
            ));
        }
    }

    // 상호작용 모델 (모델이 지정되어 있으면 표시)
    for it in &map.interactables {
        if is_hidden(editor, &it.id) || it.model.is_empty() {
            continue;
        }
        if let Some(m) = models.get(&it.model) {
            out.push(draw_tinted(
                m.mesh,
                m.transform(Vec3::from(it.pos), it.yaw_deg.to_radians(), 0.0),
                [1.0; 4],
            ));
        }
    }

    // ── 기준 격자 + 1.8m 사람 모형 (요구사항 7.2) ──
    if overlays.grid {
        draw_grid(meshes.glow_cube, map.size, out);
    }
    if overlays.human_scale {
        let ref_pos = map.spawns.first().map_or(Vec3::ZERO, |s| Vec3::from(s.pos));
        // 스폰 옆 1.2m 에 반투명 느낌의 1.8m 기준 인체 모형
        draw_human_figure(
            meshes.lit_cube,
            meshes.glow_cube,
            ref_pos + Vec3::new(1.5, 0.0, 0.0),
            0.0,
            [0.82, 0.84, 0.88],
            out,
        );
    }

    // ── Overlay 표시 (스폰 · 광원 · 출구 · 상호작용 · 적 무리 · 지역 · 선택 테두리 · 기즈모) ──
    out.push(RenderCommand::SetLayer(DrawLayer::Overlay));

    if overlays.spawns {
        for s in &map.spawns {
            if is_hidden(editor, &s.id) {
                continue;
            }
            let pos = Vec3::from(s.pos);
            draw_human_figure(
                meshes.glow_cube,
                meshes.glow_cube,
                pos,
                s.yaw_deg.to_radians(),
                [0.2, 0.88, 1.0],
                out,
            );
            push_label(
                cam,
                pos + Vec3::Z * 2.05,
                format!("스폰: {}", s.id),
                [120, 235, 255],
                labels,
            );
        }
    }

    if overlays.lights {
        for l in &map.lights {
            if is_hidden(editor, &l.id) {
                continue;
            }
            let pos = Vec3::from(l.pos);
            out.push(draw(
                meshes.ball_glow,
                boxed(pos, Vec3::splat(0.32)),
                l.color,
            ));
            if selected.contains(&l.id) {
                draw_ring(meshes.glow_cube, pos, l.radius, 28, 0.03, l.color, out);
            }
            push_label(
                cam,
                pos + Vec3::Z * 0.45,
                format!("광원: {}", l.id),
                [255, 230, 140],
                labels,
            );
        }
    }

    if overlays.interactables {
        for it in &map.interactables {
            if is_hidden(editor, &it.id) {
                continue;
            }
            let pos = Vec3::from(it.pos);
            draw_ring(
                meshes.glow_cube,
                pos + Vec3::Z * 0.05,
                it.radius,
                24,
                0.04,
                [1.0, 0.84, 0.25],
                out,
            );
            push_label(
                cam,
                pos + Vec3::Z * 1.65,
                format!("[상호작용] {} ({})", it.label, it.event),
                [255, 224, 96],
                labels,
            );
        }
    }

    if overlays.exits {
        for ex in &map.exits {
            if is_hidden(editor, &ex.id) {
                continue;
            }
            let c = Vec3::from(ex.pos);
            let h = Vec3::from(ex.size) * 0.5;
            draw_wire_box(meshes.glow_cube, c - h, c + h, 0.05, [0.3, 0.95, 0.45], out);
            push_label(
                cam,
                c + Vec3::Z * (h.z + 0.3),
                format!("출구 → {}:{}", ex.map, ex.spawn),
                [110, 245, 140],
                labels,
            );
        }
    }

    if overlays.encounters {
        for enc in &map.encounters {
            if is_hidden(editor, &enc.id) {
                continue;
            }
            let pos = Vec3::from(enc.pos);
            draw_ring(
                meshes.glow_cube,
                pos + Vec3::Z * 0.06,
                enc.radius,
                28,
                0.05,
                [1.0, 0.32, 0.28],
                out,
            );
            let total: u32 = enc.enemies.iter().map(|e| e.count).sum();
            push_label(
                cam,
                pos + Vec3::Z * 1.4,
                format!("적 무리: {} ({total}마리)", enc.id),
                [255, 130, 120],
                labels,
            );
        }
    }

    if overlays.regions {
        for r in &map.regions {
            if is_hidden(editor, &r.id) {
                continue;
            }
            let c = Vec3::from(r.center);
            let h = Vec3::from(r.size) * 0.5;
            draw_wire_box(meshes.glow_cube, c - h, c + h, 0.08, [0.75, 0.45, 1.0], out);
            push_label(
                cam,
                c + Vec3::Z * (h.z + 0.4),
                format!("지역: {}", r.name),
                [210, 165, 255],
                labels,
            );
        }
    }

    // 선택된 배치물 테두리
    for id in selected {
        if let Some((lo, hi)) = ops::entity_bounds(map, models, id) {
            let color = if primary == Some(id.as_str()) {
                [1.0, 0.85, 0.2]
            } else {
                [0.45, 0.85, 1.0]
            };
            draw_wire_box(
                meshes.glow_cube,
                lo - Vec3::splat(0.03),
                hi + Vec3::splat(0.03),
                0.04,
                color,
                out,
            );
        }
    }

    // 주 선택 대상의 3D 기즈모
    if let Some(pid) = primary
        && !editor.locked.iter().any(|l| l == pid)
    {
        draw_gizmo(
            meshes,
            map,
            models,
            pid,
            gizmo_mode,
            hovered_handle,
            eye,
            out,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_gizmo(
    meshes: &SceneMeshes,
    map: &Map,
    models: &ModelLibrary,
    id: &str,
    mode: GizmoMode,
    hovered: Option<GizmoHandle>,
    eye: Vec3,
    out: &mut Vec<RenderCommand>,
) {
    let Some(origin) = ops::entity_position(map, id) else {
        return;
    };
    let scale = (origin.distance(eye) * 0.14).clamp(1.2, 12.0);
    let hi = |h: GizmoHandle, base: [f32; 3]| {
        if hovered == Some(h) {
            [1.0, 0.96, 0.45]
        } else {
            base
        }
    };

    match mode {
        GizmoMode::Move | GizmoMode::Scale => {
            let axes = [
                (GizmoHandle::AxisX, Vec3::X, [0.95, 0.25, 0.25]),
                (GizmoHandle::AxisY, Vec3::Y, [0.25, 0.92, 0.35]),
                (GizmoHandle::AxisZ, Vec3::Z, [0.30, 0.58, 1.0]),
            ];
            for (handle, dir, base) in axes {
                let col = hi(handle, base);
                let tip = origin + dir * scale;
                if let Some(m) = beam(origin, tip, scale * 0.045) {
                    out.push(draw(meshes.glow_cube, m, col));
                }
                let tip_mesh = if mode == GizmoMode::Scale {
                    meshes.glow_cube
                } else {
                    meshes.ball_glow
                };
                out.push(draw(tip_mesh, boxed(tip, Vec3::splat(scale * 0.16)), col));
            }
        }
        GizmoMode::Rotate => {
            let col = hi(GizmoHandle::RotateZ, [0.35, 0.85, 1.0]);
            draw_ring(
                meshes.glow_cube,
                origin,
                scale * 0.85,
                32,
                scale * 0.04,
                col,
                out,
            );
        }
        GizmoMode::FaceResize => {
            if let Some((lo, hi_b)) = ops::entity_bounds(map, models, id) {
                let mid = (lo + hi_b) * 0.5;
                let faces = [
                    (
                        GizmoHandle::FacePosX,
                        Vec3::new(hi_b.x, mid.y, mid.z),
                        [0.95, 0.3, 0.3],
                    ),
                    (
                        GizmoHandle::FaceNegX,
                        Vec3::new(lo.x, mid.y, mid.z),
                        [0.85, 0.4, 0.4],
                    ),
                    (
                        GizmoHandle::FacePosY,
                        Vec3::new(mid.x, hi_b.y, mid.z),
                        [0.3, 0.92, 0.35],
                    ),
                    (
                        GizmoHandle::FaceNegY,
                        Vec3::new(mid.x, lo.y, mid.z),
                        [0.4, 0.82, 0.45],
                    ),
                    (
                        GizmoHandle::FacePosZ,
                        Vec3::new(mid.x, mid.y, hi_b.z),
                        [0.35, 0.62, 1.0],
                    ),
                    (
                        GizmoHandle::FaceNegZ,
                        Vec3::new(mid.x, mid.y, lo.z),
                        [0.45, 0.68, 0.95],
                    ),
                ];
                let knob = (scale * 0.14).clamp(0.18, 0.9);
                for (handle, pos, base) in faces {
                    out.push(draw(
                        meshes.glow_cube,
                        boxed(pos, Vec3::splat(knob)),
                        hi(handle, base),
                    ));
                }
            }
        }
    }
}

/// 마우스 위치에서 기즈모 손잡이를 집는다.
#[must_use]
pub fn pick_gizmo(
    cam: &ViewCamera,
    cursor_in_vp: Vec2,
    map: &Map,
    models: &ModelLibrary,
    primary_id: &str,
    mode: GizmoMode,
) -> Option<GizmoHandle> {
    let origin = ops::entity_position(map, primary_id)?;
    let (ray_o, ray_d) = cam.screen_ray(cursor_in_vp);
    let scale = (origin.distance(cam.eye_pos()) * 0.14).clamp(1.2, 12.0);
    let tol = scale * 0.18;

    match mode {
        GizmoMode::Move | GizmoMode::Scale => {
            let mut best: Option<(f32, GizmoHandle)> = None;
            for (h, dir) in [
                (GizmoHandle::AxisX, Vec3::X),
                (GizmoHandle::AxisY, Vec3::Y),
                (GizmoHandle::AxisZ, Vec3::Z),
            ] {
                if let Some((dist, ray_t)) =
                    ray_segment_distance(ray_o, ray_d, origin, origin + dir * scale)
                    && dist <= tol
                    && best.is_none_or(|(bt, _)| ray_t < bt)
                {
                    best = Some((ray_t, h));
                }
            }
            best.map(|(_, h)| h)
        }
        GizmoMode::Rotate => {
            // z = origin.z 평면 교차 반경이 고리 근처면 집힘
            let t = intersect_plane_z(ray_o, ray_d, origin.z)?;
            let hit = ray_o + ray_d * t;
            let r = (hit.truncate() - origin.truncate()).length();
            let ring_r = scale * 0.85;
            ((r - ring_r).abs() <= tol * 1.4).then_some(GizmoHandle::RotateZ)
        }
        GizmoMode::FaceResize => {
            let (lo, hi) = ops::entity_bounds(map, models, primary_id)?;
            let mid = (lo + hi) * 0.5;
            let knob = (scale * 0.14).clamp(0.18, 0.9) * 0.8;
            let mut best: Option<(f32, GizmoHandle)> = None;
            for (h, pos) in [
                (GizmoHandle::FacePosX, Vec3::new(hi.x, mid.y, mid.z)),
                (GizmoHandle::FaceNegX, Vec3::new(lo.x, mid.y, mid.z)),
                (GizmoHandle::FacePosY, Vec3::new(mid.x, hi.y, mid.z)),
                (GizmoHandle::FaceNegY, Vec3::new(mid.x, lo.y, mid.z)),
                (GizmoHandle::FacePosZ, Vec3::new(mid.x, mid.y, hi.z)),
                (GizmoHandle::FaceNegZ, Vec3::new(mid.x, mid.y, lo.z)),
            ] {
                if let Some(t) = ray_aabb(
                    ray_o,
                    ray_d,
                    pos - Vec3::splat(knob),
                    pos + Vec3::splat(knob),
                ) && best.is_none_or(|(bt, _)| t < bt)
                {
                    best = Some((t, h));
                }
            }
            best.map(|(_, h)| h)
        }
    }
}

/// 마우스 위치에서 가장 가까운 배치물 id 를 집는다.
#[must_use]
pub fn pick_entity(
    cam: &ViewCamera,
    cursor_in_vp: Vec2,
    map: &Map,
    editor: &EditorMeta,
    models: &ModelLibrary,
    overlays: &OverlayVisibility,
) -> Option<String> {
    let (ray_o, ray_d) = cam.screen_ray(cursor_in_vp);
    let mut best: Option<(f32, String)> = None;
    let mut test = |id: &str, lo: Vec3, hi: Vec3| {
        if is_hidden(editor, id) || is_locked(editor, id) {
            return;
        }
        if let Some(t) = ray_aabb(ray_o, ray_d, lo, hi)
            && best.as_ref().is_none_or(|(bt, _)| t < *bt)
        {
            best = Some((t, id.to_owned()));
        }
    };

    for b in &map.blocks {
        let (lo, hi) = b.bounds();
        test(&b.id, Vec3::from(lo), Vec3::from(hi));
    }
    for p in &map.props {
        if let Some((lo, hi)) = ops::entity_bounds(map, models, &p.id) {
            test(&p.id, lo, hi);
        }
    }
    if overlays.lights {
        for l in &map.lights {
            let p = Vec3::from(l.pos);
            test(&l.id, p - Vec3::splat(0.35), p + Vec3::splat(0.35));
        }
    }
    if overlays.spawns {
        for s in &map.spawns {
            let p = Vec3::from(s.pos);
            test(
                &s.id,
                p - Vec3::new(0.4, 0.4, 0.0),
                p + Vec3::new(0.4, 0.4, 1.8),
            );
        }
    }
    if overlays.interactables {
        for it in &map.interactables {
            let p = Vec3::from(it.pos);
            test(
                &it.id,
                p - Vec3::new(0.6, 0.6, 0.0),
                p + Vec3::new(0.6, 0.6, 1.5),
            );
        }
    }
    if overlays.exits {
        for ex in &map.exits {
            let c = Vec3::from(ex.pos);
            let h = Vec3::from(ex.size) * 0.5;
            test(&ex.id, c - h, c + h);
        }
    }
    if overlays.encounters {
        for enc in &map.encounters {
            let p = Vec3::from(enc.pos);
            test(
                &enc.id,
                p - Vec3::new(0.8, 0.8, 0.0),
                p + Vec3::new(0.8, 0.8, 1.8),
            );
        }
    }
    best.map(|(_, id)| id)
}

/// 마우스 광선이 지형·블록 윗면(없으면 `z = 0` 바닥 평면)에 닿는 배치 위치를 구한다.
#[must_use]
pub fn pick_placement_point(cam: &ViewCamera, cursor_in_vp: Vec2, map: &Map) -> Option<Vec3> {
    let (ray_o, ray_d) = cam.screen_ray(cursor_in_vp);
    let mut best_t = f32::INFINITY;
    let mut best_p: Option<Vec3> = None;

    if let Some((t, hit, _)) = map.raycast_terrain(ray_o, ray_d, 800.0) {
        best_t = t;
        best_p = Some(hit);
    }
    for b in &map.blocks {
        let (lo, hi) = b.bounds();
        if let Some(t) = ray_aabb(ray_o, ray_d, Vec3::from(lo), Vec3::from(hi))
            && t < best_t
        {
            best_t = t;
            best_p = Some(ray_o + ray_d * t);
        }
    }
    if best_p.is_some() {
        return best_p;
    }
    let t = intersect_plane_z(ray_o, ray_d, 0.0)?;
    (0.0..600.0).contains(&t).then_some(ray_o + ray_d * t)
}

/// 광선과 축 직선 `(origin + axis * s)` 사이의 가장 가까운 축 매개변수 `s` 를 구한다.
#[must_use]
pub fn closest_axis_param(ray_o: Vec3, ray_d: Vec3, axis_o: Vec3, axis_d: Vec3) -> f32 {
    let w0 = ray_o - axis_o;
    let a = ray_d.dot(ray_d);
    let b = ray_d.dot(axis_d);
    let c = axis_d.dot(axis_d);
    let d = ray_d.dot(w0);
    let e = axis_d.dot(w0);
    let denom = a * c - b * b;
    if denom.abs() < 1e-6 {
        return 0.0;
    }
    (a * e - b * d) / denom
}

/// 광선과 수평 평면 `z = plane_z` 의 교차 거리 `t`.
#[must_use]
pub fn intersect_plane_z(ray_o: Vec3, ray_d: Vec3, plane_z: f32) -> Option<f32> {
    if ray_d.z.abs() < 1e-5 {
        return None;
    }
    let t = (plane_z - ray_o.z) / ray_d.z;
    (t > 0.0).then_some(t)
}

fn ray_aabb(origin: Vec3, dir: Vec3, lo: Vec3, hi: Vec3) -> Option<f32> {
    let mut tmin = f32::NEG_INFINITY;
    let mut tmax = f32::INFINITY;
    for i in 0..3 {
        let o = origin[i];
        let d = dir[i];
        if d.abs() < 1e-7 {
            if o < lo[i] || o > hi[i] {
                return None;
            }
        } else {
            let inv = 1.0 / d;
            let mut t1 = (lo[i] - o) * inv;
            let mut t2 = (hi[i] - o) * inv;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return None;
            }
        }
    }
    if tmax < 0.0 {
        return None;
    }
    Some(tmin.max(0.0))
}

fn ray_segment_distance(ray_o: Vec3, ray_d: Vec3, a: Vec3, b: Vec3) -> Option<(f32, f32)> {
    let seg = b - a;
    let len = seg.length();
    if len < 1e-5 {
        return None;
    }
    let seg_d = seg / len;
    let s = closest_axis_param(ray_o, ray_d, a, seg_d).clamp(0.0, len);
    let p_seg = a + seg_d * s;
    let t = (p_seg - ray_o).dot(ray_d).max(0.0);
    let p_ray = ray_o + ray_d * t;
    Some((p_ray.distance(p_seg), t))
}

fn push_label(
    cam: &ViewCamera,
    world: Vec3,
    text: String,
    color: [u8; 3],
    labels: &mut Vec<SceneLabel>,
) {
    if let Some(px) = cam.world_to_screen(world) {
        let (w, h) = if cam.top_down {
            cam.ortho.viewport
        } else {
            cam.persp.viewport
        };
        if px.x >= 0.0 && px.y >= 0.0 && px.x <= w as f32 && px.y <= h as f32 {
            labels.push(SceneLabel {
                screen_px: px,
                text,
                color,
            });
        }
    }
}

fn is_hidden(editor: &EditorMeta, id: &str) -> bool {
    !id.is_empty() && editor.hidden.iter().any(|h| h == id)
}

fn is_locked(editor: &EditorMeta, id: &str) -> bool {
    !id.is_empty() && editor.locked.iter().any(|l| l == id)
}

fn draw_grid(glow: MeshId, size: [f32; 2], out: &mut Vec<RenderCommand>) {
    let half_x = (size[0] * 0.5).min(60.0);
    let half_y = (size[1] * 0.5).min(60.0);
    let step = if size[0] > 120.0 { 10.0 } else { 2.0 };
    let nx = (half_x / step).floor() as i32;
    let ny = (half_y / step).floor() as i32;

    for i in -nx..=nx {
        let x = i as f32 * step;
        let major = i == 0 || i % 5 == 0;
        let color = if i == 0 {
            [0.25, 0.72, 0.35]
        } else if major {
            [0.36, 0.40, 0.48]
        } else {
            [0.22, 0.25, 0.30]
        };
        let thick = if major { 0.035 } else { 0.018 };
        out.push(draw(
            glow,
            boxed(
                Vec3::new(x, 0.0, 0.004),
                Vec3::new(thick, half_y * 2.0, 0.008),
            ),
            color,
        ));
    }
    for j in -ny..=ny {
        let y = j as f32 * step;
        let major = j == 0 || j % 5 == 0;
        let color = if j == 0 {
            [0.82, 0.28, 0.28]
        } else if major {
            [0.36, 0.40, 0.48]
        } else {
            [0.22, 0.25, 0.30]
        };
        let thick = if major { 0.035 } else { 0.018 };
        out.push(draw(
            glow,
            boxed(
                Vec3::new(0.0, y, 0.004),
                Vec3::new(half_x * 2.0, thick, 0.008),
            ),
            color,
        ));
    }
}

/// 1.8m 사람 크기 기준 모형 (발밑 = `pos`, `yaw` 방향 화살표).
fn draw_human_figure(
    body_mesh: MeshId,
    arrow_mesh: MeshId,
    pos: Vec3,
    yaw: f32,
    color: [f32; 3],
    out: &mut Vec<RenderCommand>,
) {
    let rot = Quat::from_rotation_z(yaw);
    // 다리+몸통 (1.42m)
    out.push(draw(
        body_mesh,
        Mat4::from_scale_rotation_translation(
            Vec3::new(0.36, 0.56, 1.42),
            rot,
            pos + Vec3::Z * 0.71,
        ),
        color,
    ));
    // 머리 (0.38m → 총 1.80m)
    out.push(draw(
        body_mesh,
        Mat4::from_scale_rotation_translation(
            Vec3::new(0.30, 0.30, 0.36),
            rot,
            pos + Vec3::Z * 1.62,
        ),
        color.map(|c| (c * 1.12).min(1.0)),
    ));
    let (s, c) = yaw.sin_cos();
    let eye = pos + Vec3::Z * 1.62;
    if let Some(m) = beam(eye, eye + Vec3::new(c, s, 0.0) * 1.1, 0.06) {
        out.push(draw(arrow_mesh, m, color));
    }
}

fn draw_ring(
    mesh: MeshId,
    center: Vec3,
    radius: f32,
    segs: u32,
    thick: f32,
    color: [f32; 3],
    out: &mut Vec<RenderCommand>,
) {
    if radius <= 0.05 || segs < 6 {
        return;
    }
    for i in 0..segs {
        let a0 = i as f32 / segs as f32 * std::f32::consts::TAU;
        let a1 = (i + 1) as f32 / segs as f32 * std::f32::consts::TAU;
        let p0 = center + Vec3::new(a0.cos() * radius, a0.sin() * radius, 0.0);
        let p1 = center + Vec3::new(a1.cos() * radius, a1.sin() * radius, 0.0);
        if let Some(m) = beam(p0, p1, thick) {
            out.push(draw(mesh, m, color));
        }
    }
}

fn draw_wire_box(
    mesh: MeshId,
    lo: Vec3,
    hi: Vec3,
    thick: f32,
    color: [f32; 3],
    out: &mut Vec<RenderCommand>,
) {
    let corners = [
        Vec3::new(lo.x, lo.y, lo.z),
        Vec3::new(hi.x, lo.y, lo.z),
        Vec3::new(hi.x, hi.y, lo.z),
        Vec3::new(lo.x, hi.y, lo.z),
        Vec3::new(lo.x, lo.y, hi.z),
        Vec3::new(hi.x, lo.y, hi.z),
        Vec3::new(hi.x, hi.y, hi.z),
        Vec3::new(lo.x, hi.y, hi.z),
    ];
    let edges = [
        (0, 1),
        (1, 2),
        (2, 3),
        (3, 0),
        (4, 5),
        (5, 6),
        (6, 7),
        (7, 4),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ];
    for (a, b) in edges {
        if let Some(m) = beam(corners[a], corners[b], thick) {
            out.push(draw(mesh, m, color));
        }
    }
}

fn draw(mesh: MeshId, transform: Mat4, color: [f32; 3]) -> RenderCommand {
    draw_tinted(mesh, transform, [color[0], color[1], color[2], 1.0])
}

fn draw_tinted(mesh: MeshId, transform: Mat4, tint: [f32; 4]) -> RenderCommand {
    RenderCommand::DrawMesh {
        mesh,
        transform,
        tint,
        joints: None,
        dye: [1.0; 4],
    }
}

fn boxed(center: Vec3, size: Vec3) -> Mat4 {
    Mat4::from_scale_rotation_translation(size, Quat::IDENTITY, center)
}

fn beam(from: Vec3, to: Vec3, width: f32) -> Option<Mat4> {
    let d = to - from;
    let len = d.length();
    if len < 1e-4 {
        return None;
    }
    let rot = Quat::from_rotation_arc(Vec3::X, d / len);
    Some(Mat4::from_scale_rotation_translation(
        Vec3::new(len, width, width),
        rot,
        (from + to) * 0.5,
    ))
}

fn sun_basis(sun: Vec3) -> (Vec3, Vec3) {
    let local = Vec3::new(-0.45, 0.65, 0.55).normalize();
    let rot = Quat::from_rotation_arc(local, sun.normalize_or(Vec3::Z));
    (rot * Vec3::X, rot * Vec3::Y)
}

fn character_ambient(env: &Environment) -> Vec3 {
    let mut light = Vec3::from(srgb_to_linear(env.ambient)) * 0.62;
    if env.sun.intensity > 0.0 && env.sun.elevation_deg > 0.0 {
        light += Vec3::from(srgb_to_linear(env.sun.color)) * (env.sun.intensity * 0.52);
    }
    light
}

fn encode_srgb_clamped(l: Vec3) -> [f32; 3] {
    let c = l.clamp(Vec3::ZERO, Vec3::ONE);
    let f = |v: f32| {
        if v <= 0.003_130_8 {
            v * 12.92
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        }
    };
    [f(c.x), f(c.y), f(c.z)]
}

fn cube_geometry() -> (Vec<MeshVertex>, Vec<u32>) {
    let faces: [([f32; 3], [f32; 3], [f32; 3]); 6] = [
        ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        ([-1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ];
    let mut vertices = Vec::with_capacity(24);
    let mut indices = Vec::with_capacity(36);
    for (n, u, v) in faces {
        let (n, u, v) = (Vec3::from(n), Vec3::from(u), Vec3::from(v));
        let base = vertices.len() as u32;
        for (su, sv) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let p = (n + u * su + v * sv) * 0.5;
            vertices.push(MeshVertex {
                pos: p.to_array(),
                normal: n.to_array(),
                uv: [(su + 1.0) * 0.5, (1.0 - sv) * 0.5],
                ..MeshVertex::default()
            });
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    (vertices, indices)
}

const FACE_SHADE: [f32; 6] = [0.84, 0.78, 0.90, 0.72, 1.0, 0.55];

fn cube_parts(glow: bool) -> [MeshPart; 6] {
    std::array::from_fn(|face| {
        let k = if glow { 1.0 } else { FACE_SHADE[face] };
        MeshPart {
            first: face as u32 * 6,
            count: 6,
            texture: TextureId::WHITE,
            color: [k, k, k, 1.0],
            shade: [0.6 * k, 0.62 * k, 0.72 * k],
            alpha: MeshAlpha::Opaque,
            unlit: glow,
            double_sided: false,
            outline: None,
            dyed: false,
        }
    })
}

fn ball_geometry() -> (Vec<MeshVertex>, Vec<u32>) {
    const RINGS: u32 = 6;
    const SEGMENTS: u32 = 10;
    let mut vertices = Vec::new();
    for ring in 0..=RINGS {
        let (sin, cos) = (std::f32::consts::PI * ring as f32 / RINGS as f32).sin_cos();
        for seg in 0..=SEGMENTS {
            let (sa, ca) = (std::f32::consts::TAU * seg as f32 / SEGMENTS as f32).sin_cos();
            let n = Vec3::new(sin * ca, sin * sa, cos);
            vertices.push(MeshVertex {
                pos: (n * 0.5).to_array(),
                normal: n.to_array(),
                ..MeshVertex::default()
            });
        }
    }
    let mut indices = Vec::new();
    for ring in 0..RINGS {
        for seg in 0..SEGMENTS {
            let a = ring * (SEGMENTS + 1) + seg;
            let b = a + SEGMENTS + 1;
            indices.extend([a, b, b + 1, a, b + 1, a + 1]);
        }
    }
    (vertices, indices)
}

fn ball_part(count: u32, glow: bool) -> MeshPart {
    MeshPart {
        first: 0,
        count,
        texture: TextureId::WHITE,
        color: [1.0; 4],
        shade: [0.6, 0.62, 0.72],
        alpha: MeshAlpha::Opaque,
        unlit: glow,
        double_sided: false,
        outline: None,
        dyed: false,
    }
}

fn shadow_geometry() -> (Vec<MeshVertex>, Vec<u32>) {
    let vertices = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)]
        .iter()
        .map(|&(x, y)| MeshVertex {
            pos: [x, y, 0.0],
            normal: [0.0, 0.0, 1.0],
            uv: [x + 0.5, 0.5 - y],
            ..MeshVertex::default()
        })
        .collect();
    (vertices, vec![0, 1, 2, 0, 2, 3])
}

fn shadow_part(texture: TextureId) -> MeshPart {
    MeshPart {
        first: 0,
        count: 6,
        texture,
        color: [0.0, 0.0, 0.0, 1.0],
        shade: [0.0; 3],
        alpha: MeshAlpha::Blend { order: 0 },
        unlit: true,
        double_sided: false,
        outline: None,
        dyed: false,
    }
}

fn shadow_texture(size: u32) -> Vec<u8> {
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    let c = (size as f32 - 1.0) * 0.5;
    for y in 0..size {
        for x in 0..size {
            let d = ((x as f32 - c).hypot(y as f32 - c) / c).min(1.0);
            let t = ((1.0 - d) / 0.55).clamp(0.0, 1.0);
            let a = (t * t * (3.0 - 2.0 * t) * 0.55 * 255.0).round() as u8;
            rgba.extend_from_slice(&[0, 0, 0, a]);
        }
    }
    rgba
}
