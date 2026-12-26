//! 맵 검사기 (요구사항 8장).
//!
//! - 오류(Error): 스폰 없음 · 없는 맵/스폰 출구 · 중복 `id` · 맵 밖 좌표 · 숫자가 아닌 값 · 잘못된 모델 이름
//! - 경고(Warning): 카탈로그에 없는 적·이벤트 · 없는 모델 파일 · 벽/땅에 묻힌 스폰 ·
//!   도착하자마자 다시 나가는 출구 · 땅에서 뜬 소품 · 로비에 적 무리 · 엔진 한도 초과
//! - 성능(Perf): 삼각형 30만 · 드로우 콜 500 · 깨어 있는 적 20 · 맵 파일 10MB 예산 초과

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::WorldCatalog;
use crate::types::MapKind;
use crate::{Map, model_name_ok};

/// 검사 결과 심각도.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Error,
    Warning,
    Perf,
}

impl Severity {
    /// 한국어 표시 이름.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Error => "오류",
            Self::Warning => "경고",
            Self::Perf => "성능",
        }
    }
}

/// 검사 항목 하나.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckIssue {
    pub severity: Severity,
    /// 문제가 있는 대상의 `id` (맵 전체 항목이면 `None`).
    pub target_id: Option<String>,
    /// 누르면 카메라가 이동할 월드 위치 (있을 때).
    pub focus: Option<[f32; 3]>,
    /// 한국어 설명 문장.
    pub message: String,
}

/// 성능 예산 기준 (요구사항 8장 시작값).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PerfBudget {
    pub max_triangles: usize,
    pub max_draw_calls: usize,
    pub max_active_enemies: usize,
    pub max_file_bytes: usize,
}

impl Default for PerfBudget {
    fn default() -> Self {
        Self {
            max_triangles: 300_000,
            max_draw_calls: 500,
            max_active_enemies: 20,
            max_file_bytes: 10 * 1024 * 1024,
        }
    }
}

/// 맵의 예상 성능 수치 (뷰와 검사 결과에 함께 표시).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PerfEstimate {
    pub triangles: usize,
    pub draw_calls: usize,
    pub active_enemies: usize,
    pub file_bytes: usize,
}

/// 검사에 넘기는 외부 맥락 (다른 맵들의 스폰 목록 · 사용 가능한 모델 파일 목록 · 파일 크기).
#[derive(Clone, Debug, Default)]
pub struct CheckContext {
    /// `맵 id → 그 맵의 스폰 id 집합` (출구 검증용).
    pub map_spawns: BTreeMap<String, BTreeSet<String>>,
    /// 디스크에서 발견한 `.glb` 모델 이름 집합. `None` 이면 모델 파일 존재 검사를 건너뛴다.
    pub available_models: Option<BTreeSet<String>>,
    /// 현재 맵 파일들(`map.json` + `height.png` + `layers.png`) 의 총 바이트 수.
    pub file_bytes: Option<usize>,
    /// 성능 예산.
    pub budget: PerfBudget,
}

/// 맵의 성능 수치를 추정한다.
#[must_use]
pub fn estimate_perf(map: &Map, file_bytes: usize) -> PerfEstimate {
    // 블록 하나 = 12 삼각형, 큐브 6면(굽지 않은 뷰 기준 6 드로우 콜; 구운 뒤에는 1)
    let block_tris = map.blocks.len() * 12;
    let block_draws = map.blocks.len();
    // 소품 하나는 대략 400 삼각형, 재질 조각 평균 2개 드로우 콜로 보수적 추정
    let prop_tris = map.props.len() * 400;
    let prop_draws = map.props.len() * 2;
    // 지형 삼각형 수 (가시 구역 평균 LOD 기준 — 전체 셀의 약 40% 가 LOD0/1/2 로 보임)
    let (terrain_tris, terrain_draws) = match &map.terrain_data {
        Some(t) => {
            let cells = t.cols.saturating_sub(1) as usize * t.rows.saturating_sub(1) as usize;
            let (cx, cy) = t.chunk_counts();
            // 정점 전체를 다 그릴 때보다 거리별 LOD 를 쓰므로 대략 35% + 조각 수
            let tris = (cells * 2 * 35) / 100;
            (tris, (cx * cy) as usize)
        }
        None => (0, 0),
    };
    // 한 자리(반경 90m 안)에서 동시에 깨어 있을 수 있는 최대 적 수
    let mut max_nearby_enemies = 0usize;
    for enc in &map.encounters {
        let mut nearby = 0usize;
        for other in &map.encounters {
            let dx = enc.pos[0] - other.pos[0];
            let dy = enc.pos[1] - other.pos[1];
            if dx * dx + dy * dy <= 90.0 * 90.0 {
                nearby += other
                    .enemies
                    .iter()
                    .map(|e| e.count as usize)
                    .sum::<usize>();
            }
        }
        max_nearby_enemies = max_nearby_enemies.max(nearby);
    }
    PerfEstimate {
        triangles: block_tris + prop_tris + terrain_tris,
        draw_calls: block_draws + prop_draws + terrain_draws + map.interactables.len(),
        active_enemies: max_nearby_enemies,
        file_bytes,
    }
}

/// 맵 전체를 검사한다.
#[must_use]
pub fn check_map(map: &Map, catalog: &WorldCatalog, ctx: &CheckContext) -> Vec<CheckIssue> {
    let mut issues = Vec::new();
    let half_w = map.size[0] * 0.5;
    let half_h = map.size[1] * 0.5;
    let coord_limit = catalog.limits.coordinate;

    // ── 1. 숫자가 아닌 값(NaN/Inf) 검사 ──
    check_finite_map(map, &mut issues);

    // ── 2. 스폰 없음 (오류) ──
    if map.spawns.is_empty() {
        issues.push(CheckIssue {
            severity: Severity::Error,
            target_id: None,
            focus: Some([0.0, 0.0, 0.0]),
            message: String::from("스폰 지점이 없습니다 — 맵마다 스폰이 하나 이상 있어야 합니다"),
        });
    }

    // ── 3. 중복 id 검사 (오류) ──
    let mut seen_ids: BTreeSet<String> = BTreeSet::new();
    let mut record_id = |id: &str, focus: [f32; 3], kind_label: &str, out: &mut Vec<CheckIssue>| {
        if id.is_empty() {
            return;
        }
        if !seen_ids.insert(id.to_owned()) {
            out.push(CheckIssue {
                severity: Severity::Error,
                target_id: Some(id.to_owned()),
                focus: Some(focus),
                message: format!("{kind_label}의 id '{id}' 가 중복되었습니다"),
            });
        }
    };
    for b in &map.blocks {
        record_id(&b.id, b.center, "블록", &mut issues);
    }
    for p in &map.props {
        record_id(&p.id, p.pos, "소품", &mut issues);
    }
    for l in &map.lights {
        record_id(&l.id, l.pos, "광원", &mut issues);
    }
    for s in &map.spawns {
        record_id(&s.id, s.pos, "스폰", &mut issues);
    }
    for e in &map.encounters {
        record_id(&e.id, e.pos, "적 무리", &mut issues);
    }
    for x in &map.exits {
        record_id(&x.id, x.pos, "출구", &mut issues);
    }
    for i in &map.interactables {
        record_id(&i.id, i.pos, "상호작용", &mut issues);
    }
    for r in &map.regions {
        record_id(&r.id, r.center, "지역", &mut issues);
    }

    // ── 4. 맵 밖 좌표 검사 (오류) ──
    let check_bounds = |id: &str, pos: [f32; 3], label: &str, out: &mut Vec<CheckIssue>| {
        if !pos.iter().all(|v| v.is_finite()) {
            return;
        }
        let out_of_map = pos[0].abs() > half_w + 1e-3 || pos[1].abs() > half_h + 1e-3;
        let out_of_engine = pos.iter().any(|v| v.abs() > coord_limit);
        if out_of_map || out_of_engine {
            out.push(CheckIssue {
                    severity: Severity::Error,
                    target_id: (!id.is_empty()).then(|| id.to_owned()),
                    focus: Some(pos),
                    message: format!(
                        "{label} '{}' 좌표({:.1}, {:.1}, {:.1})가 맵 범위(±{:.0}×±{:.0}m, 한도 ±{:.0}m) 밖입니다",
                        id, pos[0], pos[1], pos[2], half_w, half_h, coord_limit
                    ),
                });
        }
    };
    for b in &map.blocks {
        check_bounds(&b.id, b.center, "블록", &mut issues);
    }
    for p in &map.props {
        check_bounds(&p.id, p.pos, "소품", &mut issues);
    }
    for l in &map.lights {
        check_bounds(&l.id, l.pos, "광원", &mut issues);
    }
    for s in &map.spawns {
        check_bounds(&s.id, s.pos, "스폰", &mut issues);
    }
    for e in &map.encounters {
        check_bounds(&e.id, e.pos, "적 무리", &mut issues);
    }
    for x in &map.exits {
        check_bounds(&x.id, x.pos, "출구", &mut issues);
    }
    for i in &map.interactables {
        check_bounds(&i.id, i.pos, "상호작용", &mut issues);
    }
    for r in &map.regions {
        check_bounds(&r.id, r.center, "지역", &mut issues);
    }

    // ── 5. 모델 이름 · 모델 파일 검사 ──
    for p in &map.props {
        if p.model.is_empty() || !model_name_ok(&p.model) {
            issues.push(CheckIssue {
                severity: Severity::Error,
                target_id: (!p.id.is_empty()).then(|| p.id.clone()),
                focus: Some(p.pos),
                message: format!(
                    "소품 '{}'의 모델 이름 '{}' 이 올바르지 않습니다 (소문자·숫자·_·- 만 허용)",
                    p.id, p.model
                ),
            });
        } else if let Some(avail) = &ctx.available_models
            && !avail.contains(&p.model)
        {
            issues.push(CheckIssue {
                severity: Severity::Warning,
                target_id: (!p.id.is_empty()).then(|| p.id.clone()),
                focus: Some(p.pos),
                message: format!(
                    "소품 '{}'의 모델 파일 '{}.glb' 을 찾을 수 없습니다",
                    p.id, p.model
                ),
            });
        }
    }
    for it in &map.interactables {
        if !it.model.is_empty() {
            if !model_name_ok(&it.model) {
                issues.push(CheckIssue {
                    severity: Severity::Error,
                    target_id: Some(it.id.clone()),
                    focus: Some(it.pos),
                    message: format!(
                        "상호작용 '{}'의 모델 이름 '{}' 이 올바르지 않습니다",
                        it.id, it.model
                    ),
                });
            } else if let Some(avail) = &ctx.available_models
                && !avail.contains(&it.model)
            {
                issues.push(CheckIssue {
                    severity: Severity::Warning,
                    target_id: Some(it.id.clone()),
                    focus: Some(it.pos),
                    message: format!(
                        "상호작용 '{}'의 모델 파일 '{}.glb' 을 찾을 수 없습니다",
                        it.id, it.model
                    ),
                });
            }
        }
        // 카탈로그에 없는 이벤트 (경고)
        if catalog.find_event(&it.event).is_none() {
            issues.push(CheckIssue {
                severity: Severity::Warning,
                target_id: Some(it.id.clone()),
                focus: Some(it.pos),
                message: format!(
                    "상호작용 '{}'의 이벤트 '{}' 이 월드 카탈로그에 없습니다",
                    it.id, it.event
                ),
            });
        }
    }

    // ── 6. 출구 대상 맵·스폰 존재 검사 (오류) ──
    for ex in &map.exits {
        match ctx.map_spawns.get(&ex.map) {
            None => {
                issues.push(CheckIssue {
                    severity: Severity::Error,
                    target_id: Some(ex.id.clone()),
                    focus: Some(ex.pos),
                    message: format!(
                        "출구 '{}' 이 존재하지 않는 맵 '{}' 을 가리킵니다",
                        ex.id, ex.map
                    ),
                });
            }
            Some(spawns) if !spawns.contains(&ex.spawn) => {
                issues.push(CheckIssue {
                    severity: Severity::Error,
                    target_id: Some(ex.id.clone()),
                    focus: Some(ex.pos),
                    message: format!(
                        "출구 '{}' 이 맵 '{}' 에 없는 스폰 '{}' 을 가리킵니다",
                        ex.id, ex.map, ex.spawn
                    ),
                });
            }
            _ => {}
        }
    }

    // ── 7. 스폰: 벽/땅 묻힘 · 도착하자마자 다시 나가는 출구 (경고) ──
    let p_half = catalog.player.half_width;
    let p_height = catalog.player.height;
    for sp in &map.spawns {
        // 지형 아래에 묻힘
        if let Some(gz) = map.height_at(sp.pos[0], sp.pos[1])
            && sp.pos[2] < gz - 0.05
        {
            issues.push(CheckIssue {
                severity: Severity::Warning,
                target_id: Some(sp.id.clone()),
                focus: Some(sp.pos),
                message: format!(
                    "스폰 '{}' 이 지형(높이 {:.2}m) 아래에 묻혀 있습니다 (현재 {:.2}m)",
                    sp.id, gz, sp.pos[2]
                ),
            });
        }
        // 블록 내부와 겹침 (발바닥에서 0.05m 위 ~ 키까지)
        let smin = [sp.pos[0] - p_half, sp.pos[1] - p_half, sp.pos[2] + 0.05];
        let smax = [sp.pos[0] + p_half, sp.pos[1] + p_half, sp.pos[2] + p_height];
        for b in &map.blocks {
            let (bmin, bmax) = b.bounds();
            if aabb_overlap(smin, smax, bmin, bmax) {
                issues.push(CheckIssue {
                    severity: Severity::Warning,
                    target_id: Some(sp.id.clone()),
                    focus: Some(sp.pos),
                    message: format!("스폰 '{}' 이 블록 '{}' 안에 묻혀 있습니다", sp.id, b.id),
                });
                break;
            }
        }
        // 도착하자마자 출구 안에 들어감
        for ex in &map.exits {
            let emin = [
                ex.pos[0] - ex.size[0] * 0.5,
                ex.pos[1] - ex.size[1] * 0.5,
                ex.pos[2] - ex.size[2] * 0.5,
            ];
            let emax = [
                ex.pos[0] + ex.size[0] * 0.5,
                ex.pos[1] + ex.size[1] * 0.5,
                ex.pos[2] + ex.size[2] * 0.5,
            ];
            let sbody_min = [sp.pos[0] - p_half, sp.pos[1] - p_half, sp.pos[2]];
            if aabb_overlap(sbody_min, smax, emin, emax) {
                issues.push(CheckIssue {
                    severity: Severity::Warning,
                    target_id: Some(sp.id.clone()),
                    focus: Some(sp.pos),
                    message: format!(
                        "스폰 '{}' 이 출구 '{}' 영역과 겹쳐 도착하자마자 다시 나가게 됩니다",
                        sp.id, ex.id
                    ),
                });
            }
        }
    }

    // ── 8. 땅에서 뜬 소품 (경고) ──
    for prop in &map.props {
        if let Some(surface_z) =
            map.support_height_below(prop.pos[0], prop.pos[1], prop.pos[2] + 0.05)
        {
            let gap = prop.pos[2] - surface_z;
            if gap > 0.15 {
                issues.push(CheckIssue {
                    severity: Severity::Warning,
                    target_id: (!prop.id.is_empty()).then(|| prop.id.clone()),
                    focus: Some(prop.pos),
                    message: format!("소품 '{}' 이 바닥보다 {:.2}m 떠 있습니다", prop.id, gap),
                });
            }
        } else {
            issues.push(CheckIssue {
                severity: Severity::Warning,
                target_id: (!prop.id.is_empty()).then(|| prop.id.clone()),
                focus: Some(prop.pos),
                message: format!("소품 '{}' 아래에 바닥(지형·블록)이 없습니다", prop.id),
            });
        }
    }

    // ── 9. 적 무리: 로비 금지 · 카탈로그에 없는 적 (경고) ──
    if map.kind == MapKind::Lobby && !map.encounters.is_empty() {
        issues.push(CheckIssue {
            severity: Severity::Warning,
            target_id: Some(map.encounters[0].id.clone()),
            focus: Some(map.encounters[0].pos),
            message: format!(
                "대기실(로비) 맵에 적 무리가 {}개 배치되어 있습니다 (로비에서는 전투가 없습니다)",
                map.encounters.len()
            ),
        });
    }
    let mut total_enemies = 0usize;
    for enc in &map.encounters {
        for entry in &enc.enemies {
            total_enemies += entry.count as usize;
            if catalog.find_enemy(&entry.kind).is_none() {
                issues.push(CheckIssue {
                    severity: Severity::Warning,
                    target_id: Some(enc.id.clone()),
                    focus: Some(enc.pos),
                    message: format!(
                        "적 무리 '{}'의 적 종류 '{}' 이 월드 카탈로그에 없습니다",
                        enc.id, entry.kind
                    ),
                });
            }
        }
    }

    // ── 10. 엔진 한도 초과 (경고 — 카탈로그에서 읽음) ──
    if map.blocks.len() > catalog.limits.blocks {
        issues.push(CheckIssue {
            severity: Severity::Warning,
            target_id: None,
            focus: None,
            message: format!(
                "블록 개수({}개)가 엔진 한도({}개)를 넘습니다",
                map.blocks.len(),
                catalog.limits.blocks
            ),
        });
    }
    if map.props.len() > catalog.limits.props {
        issues.push(CheckIssue {
            severity: Severity::Warning,
            target_id: None,
            focus: None,
            message: format!(
                "소품 개수({}개)가 엔진 한도({}개)를 넘습니다",
                map.props.len(),
                catalog.limits.props
            ),
        });
    }
    if map.lights.len() > catalog.limits.lights {
        issues.push(CheckIssue {
            severity: Severity::Warning,
            target_id: None,
            focus: None,
            message: format!(
                "광원 개수({}개)가 엔진 한도({}개)를 넘습니다",
                map.lights.len(),
                catalog.limits.lights
            ),
        });
    }
    if total_enemies > catalog.limits.enemies {
        issues.push(CheckIssue {
            severity: Severity::Warning,
            target_id: None,
            focus: None,
            message: format!(
                "적 총 수({total_enemies}마리)가 엔진 한도({}마리)를 넘습니다",
                catalog.limits.enemies
            ),
        });
    }

    // ── 11. 성능 예산 초과 (성능) ──
    let file_bytes = ctx.file_bytes.unwrap_or(0);
    let perf = estimate_perf(map, file_bytes);
    if perf.triangles > ctx.budget.max_triangles {
        issues.push(CheckIssue {
            severity: Severity::Perf,
            target_id: None,
            focus: None,
            message: format!(
                "예상 삼각형 수({}개)가 예산({}개 이하)을 넘습니다",
                perf.triangles, ctx.budget.max_triangles
            ),
        });
    }
    if perf.draw_calls > ctx.budget.max_draw_calls {
        issues.push(CheckIssue {
            severity: Severity::Perf,
            target_id: None,
            focus: None,
            message: format!(
                "예상 드로우 콜({}회)이 예산({}회 이하)을 넘습니다 — 소품 수를 줄이거나 묶어 그리기가 필요합니다",
                perf.draw_calls, ctx.budget.max_draw_calls
            ),
        });
    }
    if perf.active_enemies > ctx.budget.max_active_enemies {
        issues.push(CheckIssue {
            severity: Severity::Perf,
            target_id: None,
            focus: None,
            message: format!(
                "한 자리에서 깨어 있는 적({}마리)이 예산({}마리 이하)을 넘습니다",
                perf.active_enemies, ctx.budget.max_active_enemies
            ),
        });
    }
    if perf.file_bytes > ctx.budget.max_file_bytes {
        issues.push(CheckIssue {
            severity: Severity::Perf,
            target_id: None,
            focus: None,
            message: format!(
                "맵 파일 크기({:.2}MB)가 예산({:.1}MB 이하)을 넘습니다",
                perf.file_bytes as f64 / (1024.0 * 1024.0),
                ctx.budget.max_file_bytes as f64 / (1024.0 * 1024.0)
            ),
        });
    }

    issues
}

fn check_finite_map(map: &Map, issues: &mut Vec<CheckIssue>) {
    let check_slice = |vals: &[f32], id: Option<&str>, desc: &str, out: &mut Vec<CheckIssue>| {
        if vals.iter().any(|v| !v.is_finite()) {
            out.push(CheckIssue {
                severity: Severity::Error,
                target_id: id.filter(|s| !s.is_empty()).map(str::to_owned),
                focus: None,
                message: format!("{desc} 에 숫자가 아닌 값(NaN/무한대)이 들어 있습니다"),
            });
        }
    };
    check_slice(&map.size, None, "맵 크기", issues);
    check_slice(&map.environment.sky_color, None, "하늘 색", issues);
    check_slice(&map.environment.ambient, None, "주변광", issues);
    check_slice(
        &[
            map.environment.sun.elevation_deg,
            map.environment.sun.azimuth_deg,
            map.environment.sun.intensity,
        ],
        None,
        "해 설정",
        issues,
    );
    check_slice(&map.environment.sun.color, None, "해 색", issues);
    check_slice(&map.environment.fog.color, None, "안개 색", issues);
    check_slice(
        &[map.environment.fog.start, map.environment.fog.end],
        None,
        "안개 거리",
        issues,
    );
    for b in &map.blocks {
        check_slice(&b.center, Some(&b.id), "블록 중심", issues);
        check_slice(&b.size, Some(&b.id), "블록 크기", issues);
        check_slice(&b.color, Some(&b.id), "블록 색", issues);
        if b.size.iter().any(|&s| s <= 0.0) {
            issues.push(CheckIssue {
                severity: Severity::Error,
                target_id: (!b.id.is_empty()).then(|| b.id.clone()),
                focus: Some(b.center),
                message: format!("블록 '{}'의 크기가 0 이하입니다", b.id),
            });
        }
    }
    for p in &map.props {
        check_slice(&p.pos, Some(&p.id), "소품 위치", issues);
        check_slice(&[p.yaw_deg, p.height], Some(&p.id), "소품 각도·키", issues);
    }
    for l in &map.lights {
        check_slice(&l.pos, Some(&l.id), "광원 위치", issues);
        check_slice(&l.color, Some(&l.id), "광원 색", issues);
        check_slice(
            &[l.radius, l.intensity],
            Some(&l.id),
            "광원 반경·세기",
            issues,
        );
    }
    for s in &map.spawns {
        check_slice(&s.pos, Some(&s.id), "스폰 위치", issues);
        check_slice(&[s.yaw_deg], Some(&s.id), "스폰 방향", issues);
    }
    for e in &map.encounters {
        check_slice(&e.pos, Some(&e.id), "적 무리 위치", issues);
        check_slice(
            &[e.radius, e.respawn_seconds],
            Some(&e.id),
            "적 무리 반경·재등장",
            issues,
        );
    }
    for x in &map.exits {
        check_slice(&x.pos, Some(&x.id), "출구 위치", issues);
        check_slice(&x.size, Some(&x.id), "출구 크기", issues);
    }
    for i in &map.interactables {
        check_slice(&i.pos, Some(&i.id), "상호작용 위치", issues);
        check_slice(
            &[i.yaw_deg, i.radius],
            Some(&i.id),
            "상호작용 방향·반경",
            issues,
        );
    }
    for r in &map.regions {
        check_slice(&r.center, Some(&r.id), "지역 중심", issues);
        check_slice(&r.size, Some(&r.id), "지역 크기", issues);
    }
}

fn aabb_overlap(amin: [f32; 3], amax: [f32; 3], bmin: [f32; 3], bmax: [f32; 3]) -> bool {
    amin[0] < bmax[0]
        && amax[0] > bmin[0]
        && amin[1] < bmax[1]
        && amax[1] > bmin[1]
        && amin[2] < bmax[2]
        && amax[2] > bmin[2]
}
