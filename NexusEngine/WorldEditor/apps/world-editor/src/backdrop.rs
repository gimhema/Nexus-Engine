//! 맵 밖 배경 — 레벨의 `backdrop` (바다·산·숲·안개). 고정 크기 맵의 가장자리 너머가 검게 보이지 않게 한다.
//!
//! 매 프레임 **화면 안의 맵 밖 칸만** 만든다 — 맵이 끝없이 이어진 듯 보이지만 비용은 화면 크기에 비례한다.
//! 맵 밖이라 걸을 수 없고(시뮬레이션 맵은 그대로) 저장할 것도 없다. 그림은 칸 좌표의 해시로 고르므로
//! 카메라가 움직여도 같은 칸은 늘 같은 그림이다.
//!
//! 순서: 지면·오브젝트는 맵 그림과 같은 함수(`terrain::build_ground`·`build_props`)로 그리고, 안개는 그 위에
//! 칸마다 반투명 사각형으로 — 맵 가장자리에서 `near` 짙기로 시작해 `depth` m 에서 꽉 찬다.

use nexus_core::{Camera2d, Vec2};
use nexus_render::{RenderCommand, TextureId, UvRect};
use nexus_sim::{TileCoord, TileMap};

use crate::level::BackdropFile;
use crate::scene::ArtId;
use crate::terrain::ArtLayer;

/// 한 프레임에 만들 맵 밖 칸 상한 — 아주 멀리 줌아웃해도 멈추지 않게.
const MAX_CELLS: i64 = 40_000;

/// 화면 안의 맵 밖 칸들 (칸 좌표, 맵에서 떨어진 거리 m). 너무 많으면 빈다.
fn outside_cells(map: &TileMap, camera: &Camera2d) -> Vec<(TileCoord, f32)> {
    let (lo, hi) = camera.visible_bounds();
    let (a, b) = (map.world_to_tile(lo), map.world_to_tile(hi));
    // 서 있는 오브젝트(나무)는 칸보다 위로 솟으니 한 칸씩 더.
    let (x0, x1, y0, y1) = (a.x - 2, b.x + 2, a.y - 2, b.y + 4);
    if i64::from(x1 - x0 + 1) * i64::from(y1 - y0 + 1) > MAX_CELLS {
        return Vec::new();
    }
    let (w, h) = (map.width() as i32, map.height() as i32);
    let size = map.tile_size();
    let mut out = Vec::new();
    for y in y0..=y1 {
        for x in x0..=x1 {
            if (0..w).contains(&x) && (0..h).contains(&y) {
                continue;
            }
            let dx = (-x).max(x - (w - 1)).max(0);
            let dy = (-y).max(y - (h - 1)).max(0);
            let dist = ((dx * dx + dy * dy) as f32).sqrt() * size;
            out.push((TileCoord::new(x, y), dist));
        }
    }
    out
}

/// 칸 좌표의 해시 (0~1) — `salt` 로 지면·오브젝트·밀도를 따로 굴린다.
fn hash(c: TileCoord, salt: u32) -> f32 {
    let mut z = (c.x as u32 as u64) << 32 | u64::from(c.y as u32);
    z ^= u64::from(salt).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 40) as f32 / (1u64 << 24) as f32
}

fn pick(list: &[u16], c: TileCoord, salt: u32) -> Option<ArtId> {
    if list.is_empty() {
        return None;
    }
    let i = ((hash(c, salt) * list.len() as f32) as usize).min(list.len() - 1);
    Some(ArtId::new(list[i]))
}

/// 화면 안의 맵 밖 칸에 깔 지면·오브젝트 층. 맵 바로 옆 한 칸에는 오브젝트를 세우지 않는다(맵 끝을 가리지 않게).
pub(crate) fn layers(map: &TileMap, camera: &Camera2d, b: &BackdropFile) -> (ArtLayer, ArtLayer) {
    let (mut ground, mut props) = (ArtLayer::new(), ArtLayer::new());
    let near = map.tile_size() * 1.5;
    for (c, dist) in outside_cells(map, camera) {
        if let Some(id) = pick(&b.ground, c, 1) {
            ground.insert(c, id);
        }
        if dist > near
            && hash(c, 2) < b.density
            && let Some(id) = pick(&b.props, c, 3)
        {
            props.insert(c, id);
        }
    }
    (ground, props)
}

/// 안개 — 맵 밖 칸마다 반투명 사각형. 지면·오브젝트를 그린 **뒤에** 부른다.
pub(crate) fn fog(
    map: &TileMap,
    camera: &Camera2d,
    b: &BackdropFile,
    depth_bias: f32,
    out: &mut Vec<RenderCommand>,
) {
    let Some(f) = &b.fog else {
        return;
    };
    let size = map.tile_size();
    // 오브젝트가 솟은 높이까지 덮도록 칸 위로 조금 띄운다.
    for (c, dist) in outside_cells(map, camera) {
        let t = (dist / f.depth).clamp(0.0, 1.0);
        let a = f.near + (1.0 - f.near) * t;
        if a <= 0.0 {
            continue;
        }
        out.push(RenderCommand::DrawRect {
            center: map.tile_center(c),
            // 딱 칸 크기 — 겹치면 반투명이 두 번 칠해져 겹친 띠가 줄무늬로 보인다.
            size: Vec2::splat(size),
            rotation: 0.0,
            z: 0.05,
            depth_bias,
            color: [f.color.0, f.color.1, f.color.2, a],
            uv: UvRect::FULL,
            texture: TextureId::WHITE,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_sim::Tile;

    fn map() -> TileMap {
        TileMap::new(10, 10, 1.0, Vec2::ZERO, Tile::default())
    }

    fn camera() -> Camera2d {
        Camera2d {
            center: Vec2::new(10.0, 5.0),
            view_height: 12.0,
            viewport: (800, 600),
            pitch: Camera2d::PITCH_QUARTER,
            yaw: 0.0,
        }
    }

    #[test]
    fn only_cells_outside_the_map_and_on_screen_get_backdrop() {
        let b = BackdropFile {
            ground: vec![27, 28],
            props: vec![121],
            density: 1.0,
            fog: None,
        };
        let (ground, props) = layers(&map(), &camera(), &b);
        assert!(!ground.is_empty());
        for c in ground.keys() {
            assert!(
                !(0..10).contains(&c.x) || !(0..10).contains(&c.y),
                "맵 안 {c:?}"
            );
        }
        // 맵 바로 옆 칸에는 오브젝트가 없다.
        assert!(
            props
                .keys()
                .all(|c| c.x >= 11 || c.x <= -2 || c.y >= 11 || c.y <= -2)
        );
        assert!(!props.is_empty(), "밀도 1 이면 바깥 칸에 다 선다");
        // 같은 칸은 늘 같은 그림 — 카메라가 움직여도.
        let mut moved = camera();
        moved.center.x += 3.0;
        let (again, _) = layers(&map(), &moved, &b);
        for (c, id) in &again {
            if let Some(before) = ground.get(c) {
                assert_eq!(before, id);
            }
        }
    }

    #[test]
    fn fog_thickens_away_from_the_map() {
        let b = BackdropFile {
            fog: Some(crate::level::FogFile {
                color: (0.8, 0.8, 0.8),
                near: 0.2,
                depth: 4.0,
            }),
            ..BackdropFile::default()
        };
        let mut out = Vec::new();
        fog(&map(), &camera(), &b, 0.0, &mut out);
        let alpha_at = |x: f32| {
            out.iter()
                .find_map(|c| match c {
                    RenderCommand::DrawRect { center, color, .. }
                        if (center.x - x).abs() < 0.01 && (center.y - 5.5).abs() < 0.01 =>
                    {
                        Some(color[3])
                    }
                    _ => None,
                })
                .unwrap()
        };
        assert!(alpha_at(10.5) < alpha_at(12.5));
        assert!((alpha_at(15.5) - 1.0).abs() < 1e-6, "depth 너머는 꽉 찬다");
        assert!(out.len() > 10);
    }

    #[test]
    fn a_huge_view_makes_nothing_instead_of_stalling() {
        let mut far = camera();
        far.view_height = 5000.0;
        assert!(outside_cells(&map(), &far).is_empty());
    }
}
