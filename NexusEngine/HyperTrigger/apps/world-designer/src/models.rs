//! 3D `.glb` 모델 로더·목록·미리보기 썸네일.
//!
//! 탐색 순서(요구사항 5장):
//! 1. 프로젝트 폴더 `assets/models/<이름>.glb`
//! 2. 엔진 공용 모델 폴더 (`HT_MODELS` → 실행 파일 상위 `assets/models` → 저장소 `assets/models`)

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use nexus_assets::Model;
use nexus_core::{Mat4, Quat, Vec3};
use nexus_render::{MeshDesc, MeshId, Renderer, TextureId};
use nexus_render_wgpu::egui;
use nexus_world::is_prop_model_name;

/// GPU 에 올라간 모델 정보.
#[derive(Debug)]
pub struct LoadedModel {
    pub mesh: MeshId,
    /// 원래 키 (m).
    pub natural_height: f32,
    pub min_z: f32,
    pub min: Vec3,
    pub max: Vec3,
    pub triangle_count: usize,
    pub part_count: usize,
}

impl LoadedModel {
    /// 지정 키(`height <= 0` 이면 원래 키)에 대한 배율.
    #[must_use]
    pub fn scale_for(&self, height: f32) -> f32 {
        let target = if height > 0.0 {
            height
        } else {
            self.natural_height
        };
        if self.natural_height > 1e-4 {
            target / self.natural_height
        } else {
            1.0
        }
    }

    /// 발밑 `feet` 에 `yaw_rad` · `height` 로 세웠을 때의 모델→월드 행렬.
    #[must_use]
    pub fn transform(&self, feet: Vec3, yaw_rad: f32, height: f32) -> Mat4 {
        let scale = self.scale_for(height);
        Mat4::from_scale_rotation_translation(
            Vec3::splat(scale),
            Quat::from_rotation_z(yaw_rad),
            feet - Vec3::Z * (self.min_z * scale),
        )
    }

    /// 발밑 `feet` 에 세웠을 때의 월드 AABB `(min, max)`.
    #[must_use]
    pub fn world_bounds(&self, feet: Vec3, yaw_rad: f32, height: f32) -> (Vec3, Vec3) {
        let m = self.transform(feet, yaw_rad, height);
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

    /// 발밑 그림자 지름 추정.
    #[must_use]
    pub fn shadow_diameter(&self, height: f32) -> f32 {
        let scale = self.scale_for(height);
        let size = self.max - self.min;
        ((size.x + size.y) * 0.5 * scale).clamp(0.4, 24.0)
    }
}

/// 모델 서랍 한 항목.
#[derive(Clone, Debug)]
pub struct ModelCatalogEntry {
    pub name: String,
    pub path: PathBuf,
    pub is_prop: bool,
}

/// 모델 라이브러리 + egui 미리보기 썸네일 캐시.
#[derive(Default)]
pub struct ModelLibrary {
    loaded: HashMap<String, Option<LoadedModel>>,
    pub catalog: Vec<ModelCatalogEntry>,
    pub available_names: BTreeSet<String>,
    thumbnails: BTreeMap<String, Option<egui::TextureHandle>>,
}

impl std::fmt::Debug for ModelLibrary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModelLibrary")
            .field("loaded", &self.loaded.len())
            .field("catalog", &self.catalog.len())
            .finish()
    }
}

impl ModelLibrary {
    /// 프로젝트·엔진 모델 폴더를 다시 스캔해 소품 목록을 갱신한다.
    pub fn scan(&mut self, project_root: Option<&Path>) {
        let mut by_name: BTreeMap<String, PathBuf> = BTreeMap::new();
        // 엔진 공용 모델 폴더 먼저
        if let Some(dir) = engine_models_dir() {
            collect_glb(&dir, &mut by_name);
        }
        // 프로젝트 모델 폴더가 우선 덮어씀
        if let Some(root) = project_root {
            let own = root.join("assets").join("models");
            if own.is_dir() {
                collect_glb(&own, &mut by_name);
            }
        }
        self.available_names = by_name.keys().cloned().collect();
        self.catalog = by_name
            .into_iter()
            .map(|(name, path)| {
                let is_prop = is_prop_model_name(&name);
                ModelCatalogEntry {
                    name,
                    path,
                    is_prop,
                }
            })
            .collect();
    }

    /// 모델을 GPU 에 올린다 (이미 시도한 이름은 건너뜀).
    pub fn ensure(
        &mut self,
        renderer: &mut dyn Renderer,
        project_root: Option<&Path>,
        name: &str,
    ) -> Option<String> {
        if name.is_empty() || self.loaded.contains_key(name) {
            return None;
        }
        let path = resolve_model_path(project_root, name);
        let res = path.as_deref().map_or_else(
            || Err(format!("모델 파일 '{name}.glb' 을 찾을 수 없습니다")),
            |p| upload_glb(renderer, p),
        );
        let note = res
            .as_ref()
            .err()
            .map(|e| format!("모델 '{name}' 로드 실패 — {e}"));
        self.loaded.insert(name.to_owned(), res.ok());
        note
    }

    #[must_use]
    pub fn get(&self, name: &str) -> Option<&LoadedModel> {
        self.loaded.get(name).and_then(Option::as_ref)
    }

    /// 모델 서랍용 56×56 미리보기 썸네일을 지연 생성한다 (프레임당 최대 `budget` 개).
    pub fn ensure_thumbnails(
        &mut self,
        ctx: &egui::Context,
        visible_names: &[String],
        budget: usize,
    ) {
        let mut built = 0usize;
        for name in visible_names {
            if built >= budget {
                break;
            }
            if self.thumbnails.contains_key(name) {
                continue;
            }
            let path = self
                .catalog
                .iter()
                .find(|e| &e.name == name)
                .map(|e| e.path.clone());
            let handle = path.and_then(|p| render_glb_thumbnail(&p, 56)).map(|img| {
                ctx.load_texture(format!("thumb_{name}"), img, egui::TextureOptions::LINEAR)
            });
            self.thumbnails.insert(name.clone(), handle);
            built += 1;
        }
    }

    #[must_use]
    pub fn thumbnail(&self, name: &str) -> Option<&egui::TextureHandle> {
        self.thumbnails.get(name).and_then(Option::as_ref)
    }
}

fn collect_glb(dir: &Path, out: &mut BTreeMap<String, PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if let Some(stem) = fname.strip_suffix(".glb")
            && nexus_world::model_name_ok(stem)
        {
            out.insert(stem.to_owned(), path);
        }
    }
}

fn resolve_model_path(project_root: Option<&Path>, name: &str) -> Option<PathBuf> {
    let file = format!("{name}.glb");
    if let Some(root) = project_root {
        let own = root.join("assets").join("models").join(&file);
        if own.is_file() {
            return Some(own);
        }
    }
    engine_models_dir()
        .map(|d| d.join(&file))
        .filter(|p| p.is_file())
}

/// 엔진 공용 모델 폴더 탐색 (`HT_MODELS` → 실행 파일 상위 `assets/models` → 저장소 `assets/models`).
#[must_use]
pub fn engine_models_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("HT_MODELS") {
        let p = PathBuf::from(dir);
        if p.is_dir() {
            return Some(p);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        for anc in exe.ancestors() {
            let cand = anc.join("assets").join("models");
            if cand.is_dir() {
                return Some(cand);
            }
        }
    }
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/models");
    repo.is_dir().then_some(repo)
}

fn upload_glb(renderer: &mut dyn Renderer, path: &Path) -> Result<LoadedModel, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let model = Model::from_glb(&bytes).map_err(|e| e.to_string())?;
    let label = path.display().to_string();
    let mut textures: Vec<TextureId> = Vec::with_capacity(model.images.len());
    for (i, image) in model.images.iter().enumerate() {
        let tex_name = format!("{label}#{i}");
        textures.push(
            renderer
                .load_texture(&image.desc(&tex_name))
                .map_err(|e| e.to_string())?,
        );
    }
    let parts = model.mesh_parts(&textures);
    let mesh = renderer
        .load_mesh(&MeshDesc {
            label: &label,
            vertices: &model.vertices,
            indices: &model.indices,
            parts: &parts,
        })
        .map_err(|e| e.to_string())?;
    Ok(LoadedModel {
        mesh,
        natural_height: model.height().max(0.05),
        min_z: model.min.z,
        min: model.min,
        max: model.max,
        triangle_count: model.indices.len() / 3,
        part_count: parts.len().max(1),
    })
}

/// `.glb` 모델을 56×56 등각 투영 소프트웨어 래스터로 그려 미리보기 썸네일을 만든다.
fn render_glb_thumbnail(path: &Path, size: usize) -> Option<egui::ColorImage> {
    let bytes = std::fs::read(path).ok()?;
    let model = Model::from_glb(&bytes).ok()?;
    if model.vertices.is_empty() || model.indices.len() < 3 {
        return None;
    }

    let center = (model.min + model.max) * 0.5;
    let extent = (model.max - model.min).max(Vec3::splat(0.05));
    let radius = extent.length() * 0.55;

    // 등각 투영 카메라 축 (오른쪽 위 앞에서 바라봄)
    let fwd = Vec3::new(-0.7, -0.7, -0.55).normalize();
    let right = fwd.cross(Vec3::Z).normalize_or(Vec3::X);
    let up = right.cross(fwd).normalize();
    let light_dir = Vec3::new(0.45, 0.35, 0.82).normalize();

    let mut rgba = vec![0u8; size * size * 4];
    let mut zbuf = vec![f32::INFINITY; size * size];

    // 배경 그라데이션
    for y in 0..size {
        let t = y as f32 / size as f32;
        let bg = [
            (32.0 + t * 14.0) as u8,
            (36.0 + t * 16.0) as u8,
            (46.0 + t * 20.0) as u8,
            255u8,
        ];
        for x in 0..size {
            let off = (y * size + x) * 4;
            rgba[off..off + 4].copy_from_slice(&bg);
        }
    }

    let scale = (size as f32 * 0.44) / radius.max(1e-4);
    let half = size as f32 * 0.5;

    for part in &model.parts {
        let base_c = part.color;
        let start = part.first as usize;
        let end = (start + part.count as usize).min(model.indices.len());
        let tex_avg = part.image.and_then(|idx| model.images.get(idx)).map(|img| {
            // 텍스처 대표색 샘플 (평균)
            let data = img.pixels();
            if data.len() < 4 {
                return [1.0f32; 3];
            }
            let step = (data.len() / 4 / 64).max(1);
            let mut sum = [0.0f32; 3];
            let mut n = 0.0f32;
            for px in data.chunks_exact(4).step_by(step) {
                sum[0] += f32::from(px[0]) / 255.0;
                sum[1] += f32::from(px[1]) / 255.0;
                sum[2] += f32::from(px[2]) / 255.0;
                n += 1.0;
            }
            if n > 0.0 {
                [sum[0] / n, sum[1] / n, sum[2] / n]
            } else {
                [1.0; 3]
            }
        });
        let albedo = match tex_avg {
            Some(t) => [base_c[0] * t[0], base_c[1] * t[1], base_c[2] * t[2]],
            None => [base_c[0], base_c[1], base_c[2]],
        };

        for tri in model.indices[start..end].chunks_exact(3) {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if i0 >= model.vertices.len()
                || i1 >= model.vertices.len()
                || i2 >= model.vertices.len()
            {
                continue;
            }
            let p0 = Vec3::from(model.vertices[i0].pos) - center;
            let p1 = Vec3::from(model.vertices[i1].pos) - center;
            let p2 = Vec3::from(model.vertices[i2].pos) - center;
            let n = (p1 - p0).cross(p2 - p0).normalize_or(Vec3::Z);
            let ndl = n.dot(light_dir).max(0.0);
            let shade = 0.42 + 0.58 * ndl;
            let col = [
                (albedo[0] * shade * 255.0).clamp(0.0, 255.0) as u8,
                (albedo[1] * shade * 255.0).clamp(0.0, 255.0) as u8,
                (albedo[2] * shade * 255.0).clamp(0.0, 255.0) as u8,
                255u8,
            ];

            let proj = |p: Vec3| -> [f32; 3] {
                [
                    half + p.dot(right) * scale,
                    half - p.dot(up) * scale,
                    p.dot(fwd),
                ]
            };
            let s0 = proj(p0);
            let s1 = proj(p1);
            let s2 = proj(p2);

            let min_x = s0[0].min(s1[0]).min(s2[0]).floor().max(0.0) as usize;
            let max_x = s0[0].max(s1[0]).max(s2[0]).ceil().min((size - 1) as f32) as usize;
            let min_y = s0[1].min(s1[1]).min(s2[1]).floor().max(0.0) as usize;
            let max_y = s0[1].max(s1[1]).max(s2[1]).ceil().min((size - 1) as f32) as usize;

            let area = edge_fn(s0, s1, s2[0], s2[1]);
            if area.abs() < 1e-4 {
                continue;
            }
            let inv_area = 1.0 / area;

            for py in min_y..=max_y {
                for px in min_x..=max_x {
                    let fx = px as f32 + 0.5;
                    let fy = py as f32 + 0.5;
                    let w0 = edge_fn(s1, s2, fx, fy) * inv_area;
                    let w1 = edge_fn(s2, s0, fx, fy) * inv_area;
                    let w2 = edge_fn(s0, s1, fx, fy) * inv_area;
                    if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                        let z = w0 * s0[2] + w1 * s1[2] + w2 * s2[2];
                        let idx = py * size + px;
                        if z < zbuf[idx] {
                            zbuf[idx] = z;
                            let off = idx * 4;
                            rgba[off..off + 4].copy_from_slice(&col);
                        }
                    }
                }
            }
        }
    }

    Some(egui::ColorImage::from_rgba_unmultiplied(
        [size, size],
        &rgba,
    ))
}

#[inline]
fn edge_fn(a: [f32; 3], b: [f32; 3], px: f32, py: f32) -> f32 {
    (px - a[0]) * (b[1] - a[1]) - (py - a[1]) * (b[0] - a[0])
}
