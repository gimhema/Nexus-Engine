//! 배치물 선택·변형·복제·정렬·묶음·방 만들기 연산.

use std::collections::BTreeSet;

use nexus_core::Vec3;
use nexus_world::{BlockSpec, EditorMeta, ExtraFields, Map};

use crate::models::ModelLibrary;

/// 배치물 종류 (필터·표시용).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EntityKind {
    Block,
    Prop,
    Light,
    Spawn,
    Encounter,
    Exit,
    Interactable,
    Region,
}

impl EntityKind {
    pub const ALL: [Self; 8] = [
        Self::Block,
        Self::Prop,
        Self::Light,
        Self::Spawn,
        Self::Interactable,
        Self::Exit,
        Self::Encounter,
        Self::Region,
    ];

    /// 한국어 이름.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Block => "블록",
            Self::Prop => "소품",
            Self::Light => "광원",
            Self::Spawn => "스폰",
            Self::Encounter => "적 무리",
            Self::Exit => "출구",
            Self::Interactable => "상호작용",
            Self::Region => "지역",
        }
    }
}

/// 목록 표시용 요약 항목.
#[derive(Clone, Debug)]
pub struct EntitySummary {
    pub id: String,
    pub kind: EntityKind,
    pub detail: String,
    pub locked: bool,
    pub hidden: bool,
    pub group: Option<String>,
}

/// 정렬 연산 종류.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlignOp {
    MinX,
    CenterX,
    MaxX,
    MinY,
    CenterY,
    MaxY,
    GroundZ,
}

/// 방 만들기(상자 6면) 매개변수.
#[derive(Clone, Debug)]
pub struct RoomSpec {
    pub center: [f32; 3],
    pub width: f32,
    pub depth: f32,
    pub height: f32,
    pub wall_thickness: f32,
    pub has_ceiling: bool,
    pub south_doorway: bool,
    pub floor_color: [f32; 3],
    pub wall_color: [f32; 3],
    pub ceiling_color: [f32; 3],
}

impl Default for RoomSpec {
    fn default() -> Self {
        Self {
            center: [0.0, 0.0, 0.0],
            width: 12.0,
            depth: 10.0,
            height: 4.5,
            wall_thickness: 0.5,
            has_ceiling: true,
            south_doorway: true,
            floor_color: [0.28, 0.31, 0.36],
            wall_color: [0.48, 0.52, 0.58],
            ceiling_color: [0.26, 0.29, 0.34],
        }
    }
}

/// 값을 격자에 맞춘다 (`grid <= 0` 이면 그대로).
#[must_use]
pub fn snap(value: f32, grid: f32) -> f32 {
    if grid > 1e-5 {
        (value / grid).round() * grid
    } else {
        value
    }
}

/// 맵 안의 모든 배치물 요약을 모은다.
#[must_use]
pub fn list_entities(map: &Map, editor: &EditorMeta) -> Vec<EntitySummary> {
    let group_of = |id: &str| -> Option<String> {
        editor
            .groups
            .iter()
            .find(|(_, members)| members.iter().any(|m| m == id))
            .map(|(name, _)| name.clone())
    };
    let locked = |id: &str| editor.locked.iter().any(|x| x == id);
    let hidden = |id: &str| editor.hidden.iter().any(|x| x == id);

    let mut out = Vec::new();
    for b in &map.blocks {
        out.push(EntitySummary {
            id: b.id.clone(),
            kind: EntityKind::Block,
            detail: format!("{:.1}×{:.1}×{:.1}m", b.size[0], b.size[1], b.size[2]),
            locked: locked(&b.id),
            hidden: hidden(&b.id),
            group: group_of(&b.id),
        });
    }
    for p in &map.props {
        out.push(EntitySummary {
            id: p.id.clone(),
            kind: EntityKind::Prop,
            detail: p.model.clone(),
            locked: locked(&p.id),
            hidden: hidden(&p.id),
            group: group_of(&p.id),
        });
    }
    for l in &map.lights {
        out.push(EntitySummary {
            id: l.id.clone(),
            kind: EntityKind::Light,
            detail: format!("r={:.1}m · {:.1}", l.radius, l.intensity),
            locked: locked(&l.id),
            hidden: hidden(&l.id),
            group: group_of(&l.id),
        });
    }
    for s in &map.spawns {
        out.push(EntitySummary {
            id: s.id.clone(),
            kind: EntityKind::Spawn,
            detail: format!("{:.0}°", s.yaw_deg),
            locked: locked(&s.id),
            hidden: hidden(&s.id),
            group: group_of(&s.id),
        });
    }
    for it in &map.interactables {
        out.push(EntitySummary {
            id: it.id.clone(),
            kind: EntityKind::Interactable,
            detail: format!("{} ({})", it.label, it.event),
            locked: locked(&it.id),
            hidden: hidden(&it.id),
            group: group_of(&it.id),
        });
    }
    for ex in &map.exits {
        out.push(EntitySummary {
            id: ex.id.clone(),
            kind: EntityKind::Exit,
            detail: format!("→ {}:{}", ex.map, ex.spawn),
            locked: locked(&ex.id),
            hidden: hidden(&ex.id),
            group: group_of(&ex.id),
        });
    }
    for enc in &map.encounters {
        let count: u32 = enc.enemies.iter().map(|e| e.count).sum();
        out.push(EntitySummary {
            id: enc.id.clone(),
            kind: EntityKind::Encounter,
            detail: format!("{count}마리 · r={:.0}m", enc.radius),
            locked: locked(&enc.id),
            hidden: hidden(&enc.id),
            group: group_of(&enc.id),
        });
    }
    for r in &map.regions {
        out.push(EntitySummary {
            id: r.id.clone(),
            kind: EntityKind::Region,
            detail: r.name.clone(),
            locked: locked(&r.id),
            hidden: hidden(&r.id),
            group: group_of(&r.id),
        });
    }
    out
}

/// 대상 id 의 기준 위치 (기즈모·포커스 중심).
#[must_use]
pub fn entity_position(map: &Map, id: &str) -> Option<Vec3> {
    if let Some(v) = map.blocks.iter().find(|v| v.id == id) {
        return Some(Vec3::from(v.center));
    }
    if let Some(v) = map.props.iter().find(|v| v.id == id) {
        return Some(Vec3::from(v.pos));
    }
    if let Some(v) = map.lights.iter().find(|v| v.id == id) {
        return Some(Vec3::from(v.pos));
    }
    if let Some(v) = map.spawns.iter().find(|v| v.id == id) {
        return Some(Vec3::from(v.pos) + Vec3::Z * 0.9);
    }
    if let Some(v) = map.interactables.iter().find(|v| v.id == id) {
        return Some(Vec3::from(v.pos));
    }
    if let Some(v) = map.exits.iter().find(|v| v.id == id) {
        return Some(Vec3::from(v.pos));
    }
    if let Some(v) = map.encounters.iter().find(|v| v.id == id) {
        return Some(Vec3::from(v.pos));
    }
    if let Some(v) = map.regions.iter().find(|v| v.id == id) {
        return Some(Vec3::from(v.center));
    }
    None
}

/// 대상 id 의 월드 경계 상자 `(min, max)`.
#[must_use]
pub fn entity_bounds(map: &Map, models: &ModelLibrary, id: &str) -> Option<(Vec3, Vec3)> {
    if let Some(b) = map.blocks.iter().find(|v| v.id == id) {
        let (lo, hi) = b.bounds();
        return Some((Vec3::from(lo), Vec3::from(hi)));
    }
    if let Some(p) = map.props.iter().find(|v| v.id == id) {
        let feet = Vec3::from(p.pos);
        if let Some(m) = models.get(&p.model) {
            return Some(m.world_bounds(feet, p.yaw_deg.to_radians(), p.height));
        }
        let h = if p.height > 0.0 { p.height } else { 1.2 };
        let r = (h * 0.35).max(0.35);
        return Some((feet - Vec3::new(r, r, 0.0), feet + Vec3::new(r, r, h)));
    }
    if let Some(l) = map.lights.iter().find(|v| v.id == id) {
        let p = Vec3::from(l.pos);
        return Some((p - Vec3::splat(0.35), p + Vec3::splat(0.35)));
    }
    if let Some(s) = map.spawns.iter().find(|v| v.id == id) {
        let p = Vec3::from(s.pos);
        return Some((
            p - Vec3::new(0.35, 0.35, 0.0),
            p + Vec3::new(0.35, 0.35, 1.8),
        ));
    }
    if let Some(it) = map.interactables.iter().find(|v| v.id == id) {
        let p = Vec3::from(it.pos);
        return Some((p - Vec3::new(0.6, 0.6, 0.0), p + Vec3::new(0.6, 0.6, 1.5)));
    }
    if let Some(ex) = map.exits.iter().find(|v| v.id == id) {
        let c = Vec3::from(ex.pos);
        let h = Vec3::from(ex.size) * 0.5;
        return Some((c - h, c + h));
    }
    if let Some(enc) = map.encounters.iter().find(|v| v.id == id) {
        let c = Vec3::from(enc.pos);
        return Some((c - Vec3::new(0.8, 0.8, 0.0), c + Vec3::new(0.8, 0.8, 1.8)));
    }
    if let Some(r) = map.regions.iter().find(|v| v.id == id) {
        let c = Vec3::from(r.center);
        let h = Vec3::from(r.size) * 0.5;
        return Some((c - h, c + h));
    }
    None
}

/// 대상 id 를 `delta` 만큼 이동한다.
pub fn translate_entity(map: &mut Map, id: &str, delta: Vec3) {
    let add = |p: &mut [f32; 3]| {
        p[0] += delta.x;
        p[1] += delta.y;
        p[2] += delta.z;
    };
    if let Some(v) = map.blocks.iter_mut().find(|v| v.id == id) {
        add(&mut v.center);
    } else if let Some(v) = map.props.iter_mut().find(|v| v.id == id) {
        add(&mut v.pos);
    } else if let Some(v) = map.lights.iter_mut().find(|v| v.id == id) {
        add(&mut v.pos);
    } else if let Some(v) = map.spawns.iter_mut().find(|v| v.id == id) {
        add(&mut v.pos);
    } else if let Some(v) = map.interactables.iter_mut().find(|v| v.id == id) {
        add(&mut v.pos);
    } else if let Some(v) = map.exits.iter_mut().find(|v| v.id == id) {
        add(&mut v.pos);
    } else if let Some(v) = map.encounters.iter_mut().find(|v| v.id == id) {
        add(&mut v.pos);
    } else if let Some(v) = map.regions.iter_mut().find(|v| v.id == id) {
        add(&mut v.center);
    }
}

/// 대상 id 의 `yaw_deg` 를 돌린다.
pub fn rotate_entity_yaw(map: &mut Map, id: &str, delta_deg: f32) {
    let wrap = |deg: &mut f32| {
        *deg = (*deg + delta_deg).rem_euclid(360.0);
    };
    if let Some(v) = map.props.iter_mut().find(|v| v.id == id) {
        wrap(&mut v.yaw_deg);
    } else if let Some(v) = map.spawns.iter_mut().find(|v| v.id == id) {
        wrap(&mut v.yaw_deg);
    } else if let Some(v) = map.interactables.iter_mut().find(|v| v.id == id) {
        wrap(&mut v.yaw_deg);
    }
}

/// 대상 id 의 크기를 축별로 늘이거나 줄인다.
pub fn scale_entity(map: &mut Map, id: &str, axis: Vec3, delta: f32) {
    if let Some(v) = map.blocks.iter_mut().find(|v| v.id == id) {
        for i in 0..3 {
            if axis[i].abs() > 0.5 {
                v.size[i] = (v.size[i] + delta).max(0.1);
            }
        }
    } else if let Some(v) = map.props.iter_mut().find(|v| v.id == id) {
        let base = if v.height > 0.0 { v.height } else { 1.5 };
        v.height = (base + delta).clamp(0.1, 30.0);
    } else if let Some(v) = map.lights.iter_mut().find(|v| v.id == id) {
        v.radius = (v.radius + delta).clamp(0.5, 200.0);
    } else if let Some(v) = map.exits.iter_mut().find(|v| v.id == id) {
        for i in 0..3 {
            if axis[i].abs() > 0.5 {
                v.size[i] = (v.size[i] + delta).max(0.5);
            }
        }
    } else if let Some(v) = map.regions.iter_mut().find(|v| v.id == id) {
        for i in 0..3 {
            if axis[i].abs() > 0.5 {
                v.size[i] = (v.size[i] + delta).max(1.0);
            }
        }
    }
}

/// 블록의 한 면을 법선 방향으로 `delta` 만큼 끌어 크기를 바꾼다 (반대쪽 면은 고정).
pub fn resize_block_face(map: &mut Map, id: &str, normal: Vec3, delta: f32) {
    let Some(b) = map.blocks.iter_mut().find(|v| v.id == id) else {
        return;
    };
    for axis in 0..3 {
        let sign = normal[axis];
        if sign.abs() < 0.5 {
            continue;
        }
        let old_size = b.size[axis];
        let new_size = (old_size + delta).max(0.1);
        let actual_delta = new_size - old_size;
        b.size[axis] = new_size;
        b.center[axis] += sign.signum() * actual_delta * 0.5;
    }
}

/// 선택한 배치물들을 복제한다 (새 id 발급, `offset` 만큼 띄움).
pub fn duplicate_entities(map: &mut Map, ids: &BTreeSet<String>, offset: Vec3) -> Vec<String> {
    let mut created = Vec::new();
    for id in ids {
        if let Some(mut b) = map.blocks.iter().find(|v| v.id == *id).cloned() {
            b.id = map.fresh_id("block");
            b.center = [
                b.center[0] + offset.x,
                b.center[1] + offset.y,
                b.center[2] + offset.z,
            ];
            created.push(b.id.clone());
            map.blocks.push(b);
        } else if let Some(mut p) = map.props.iter().find(|v| v.id == *id).cloned() {
            p.id = map.fresh_id("prop");
            p.pos = [
                p.pos[0] + offset.x,
                p.pos[1] + offset.y,
                p.pos[2] + offset.z,
            ];
            created.push(p.id.clone());
            map.props.push(p);
        } else if let Some(mut l) = map.lights.iter().find(|v| v.id == *id).cloned() {
            l.id = map.fresh_id("light");
            l.pos = [
                l.pos[0] + offset.x,
                l.pos[1] + offset.y,
                l.pos[2] + offset.z,
            ];
            created.push(l.id.clone());
            map.lights.push(l);
        } else if let Some(mut s) = map.spawns.iter().find(|v| v.id == *id).cloned() {
            s.id = map.fresh_id("spawn");
            s.pos = [
                s.pos[0] + offset.x,
                s.pos[1] + offset.y,
                s.pos[2] + offset.z,
            ];
            created.push(s.id.clone());
            map.spawns.push(s);
        } else if let Some(mut it) = map.interactables.iter().find(|v| v.id == *id).cloned() {
            it.id = map.fresh_id("interact");
            it.pos = [
                it.pos[0] + offset.x,
                it.pos[1] + offset.y,
                it.pos[2] + offset.z,
            ];
            created.push(it.id.clone());
            map.interactables.push(it);
        } else if let Some(mut ex) = map.exits.iter().find(|v| v.id == *id).cloned() {
            ex.id = map.fresh_id("exit");
            ex.pos = [
                ex.pos[0] + offset.x,
                ex.pos[1] + offset.y,
                ex.pos[2] + offset.z,
            ];
            created.push(ex.id.clone());
            map.exits.push(ex);
        } else if let Some(mut enc) = map.encounters.iter().find(|v| v.id == *id).cloned() {
            enc.id = map.fresh_id("encounter");
            enc.pos = [
                enc.pos[0] + offset.x,
                enc.pos[1] + offset.y,
                enc.pos[2] + offset.z,
            ];
            created.push(enc.id.clone());
            map.encounters.push(enc);
        } else if let Some(mut r) = map.regions.iter().find(|v| v.id == *id).cloned() {
            r.id = map.fresh_id("region");
            r.center = [
                r.center[0] + offset.x,
                r.center[1] + offset.y,
                r.center[2] + offset.z,
            ];
            created.push(r.id.clone());
            map.regions.push(r);
        }
    }
    created
}

/// 선택한 배치물들을 삭제한다 (잠금된 항목은 제외).
pub fn delete_entities(map: &mut Map, editor: &mut EditorMeta, ids: &BTreeSet<String>) {
    let del: BTreeSet<&str> = ids
        .iter()
        .map(String::as_str)
        .filter(|id| !editor.locked.iter().any(|l| l == id))
        .collect();
    if del.is_empty() {
        return;
    }
    map.blocks.retain(|v| !del.contains(v.id.as_str()));
    map.props.retain(|v| !del.contains(v.id.as_str()));
    map.lights.retain(|v| !del.contains(v.id.as_str()));
    map.spawns.retain(|v| !del.contains(v.id.as_str()));
    map.interactables.retain(|v| !del.contains(v.id.as_str()));
    map.exits.retain(|v| !del.contains(v.id.as_str()));
    map.encounters.retain(|v| !del.contains(v.id.as_str()));
    map.regions.retain(|v| !del.contains(v.id.as_str()));

    editor.hidden.retain(|id| !del.contains(id.as_str()));
    for members in editor.groups.values_mut() {
        members.retain(|id| !del.contains(id.as_str()));
    }
    editor.groups.retain(|_, members| !members.is_empty());
}

/// 선택한 여러 배치물을 정렬한다 (또는 바닥에 붙인다).
pub fn align_entities(map: &mut Map, ids: &BTreeSet<String>, op: AlignOp) {
    if ids.is_empty() {
        return;
    }
    if op == AlignOp::GroundZ {
        for id in ids {
            if let Some(p) = entity_position(map, id) {
                let target_z = map.support_height_below(p.x, p.y, p.z + 0.5).unwrap_or(0.0);
                if let Some(b) = map.blocks.iter_mut().find(|v| v.id == *id) {
                    b.center[2] = target_z + b.size[2] * 0.5;
                } else if let Some(pr) = map.props.iter_mut().find(|v| v.id == *id) {
                    pr.pos[2] = target_z;
                } else if let Some(sp) = map.spawns.iter_mut().find(|v| v.id == *id) {
                    sp.pos[2] = target_z;
                } else if let Some(it) = map.interactables.iter_mut().find(|v| v.id == *id) {
                    it.pos[2] = target_z;
                }
            }
        }
        return;
    }

    let positions: Vec<(String, Vec3)> = ids
        .iter()
        .filter_map(|id| entity_position(map, id).map(|p| (id.clone(), p)))
        .collect();
    if positions.len() < 2 {
        return;
    }
    let min_x = positions
        .iter()
        .map(|(_, p)| p.x)
        .fold(f32::INFINITY, f32::min);
    let max_x = positions
        .iter()
        .map(|(_, p)| p.x)
        .fold(f32::NEG_INFINITY, f32::max);
    let min_y = positions
        .iter()
        .map(|(_, p)| p.y)
        .fold(f32::INFINITY, f32::min);
    let max_y = positions
        .iter()
        .map(|(_, p)| p.y)
        .fold(f32::NEG_INFINITY, f32::max);

    for (id, p) in positions {
        let delta = match op {
            AlignOp::MinX => Vec3::new(min_x - p.x, 0.0, 0.0),
            AlignOp::CenterX => Vec3::new((min_x + max_x) * 0.5 - p.x, 0.0, 0.0),
            AlignOp::MaxX => Vec3::new(max_x - p.x, 0.0, 0.0),
            AlignOp::MinY => Vec3::new(0.0, min_y - p.y, 0.0),
            AlignOp::CenterY => Vec3::new(0.0, (min_y + max_y) * 0.5 - p.y, 0.0),
            AlignOp::MaxY => Vec3::new(0.0, max_y - p.y, 0.0),
            AlignOp::GroundZ => Vec3::ZERO,
        };
        translate_entity(map, &id, delta);
    }
}

/// 상자 여섯 면(바닥 · 천장 · 벽 넷, 필요 시 남쪽 출입구 포함)으로 방 하나를 만든다 (요구사항 7.3).
pub fn create_room(map: &mut Map, spec: &RoomSpec) -> Vec<String> {
    let w = spec.width.max(2.0);
    let d = spec.depth.max(2.0);
    let h = spec.height.max(2.2);
    let t = spec.wall_thickness.clamp(0.1, 2.0);
    let [cx, cy, cz] = spec.center;

    let mut created = Vec::new();
    let mut add =
        |map: &mut Map, prefix: &str, center: [f32; 3], size: [f32; 3], color: [f32; 3]| {
            let id = map.fresh_id(prefix);
            created.push(id.clone());
            map.blocks.push(BlockSpec {
                id,
                center,
                size,
                color,
                extra: ExtraFields::new(),
            });
        };

    // 바닥 (윗면이 cz)
    add(
        map,
        "room_floor",
        [cx, cy, cz - t * 0.5],
        [w, d, t],
        spec.floor_color,
    );
    // 천장
    if spec.has_ceiling {
        add(
            map,
            "room_ceiling",
            [cx, cy, cz + h + t * 0.5],
            [w + t * 2.0, d + t * 2.0, t],
            spec.ceiling_color,
        );
    }
    // 북쪽·동쪽·서쪽 벽
    add(
        map,
        "room_wall_n",
        [cx, cy + d * 0.5 + t * 0.5, cz + h * 0.5],
        [w + t * 2.0, t, h],
        spec.wall_color,
    );
    add(
        map,
        "room_wall_w",
        [cx - w * 0.5 - t * 0.5, cy, cz + h * 0.5],
        [t, d, h],
        spec.wall_color,
    );
    add(
        map,
        "room_wall_e",
        [cx + w * 0.5 + t * 0.5, cy, cz + h * 0.5],
        [t, d, h],
        spec.wall_color,
    );
    // 남쪽 벽 (출입구 옵션)
    let sy = cy - d * 0.5 - t * 0.5;
    if spec.south_doorway && w >= 4.0 && h >= 2.8 {
        let door_w = (w * 0.28).clamp(2.2, 4.0);
        let door_h = 2.6_f32.min(h - 0.4);
        let side_w = ((w + t * 2.0) - door_w) * 0.5;
        add(
            map,
            "room_wall_s_l",
            [cx - (door_w + side_w) * 0.5, sy, cz + h * 0.5],
            [side_w, t, h],
            spec.wall_color,
        );
        add(
            map,
            "room_wall_s_r",
            [cx + (door_w + side_w) * 0.5, sy, cz + h * 0.5],
            [side_w, t, h],
            spec.wall_color,
        );
        let lintel_h = h - door_h;
        if lintel_h > 0.1 {
            add(
                map,
                "room_wall_s_top",
                [cx, sy, cz + door_h + lintel_h * 0.5],
                [door_w, t, lintel_h],
                spec.wall_color,
            );
        }
    } else {
        add(
            map,
            "room_wall_s",
            [cx, sy, cz + h * 0.5],
            [w + t * 2.0, t, h],
            spec.wall_color,
        );
    }
    created
}
