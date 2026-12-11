//! 월드 타일과 맵 조각 — 그림과 칸 규칙을 **한 원본에서** 만든다.
//!
//! ```text
//! cell 16 16                       // 타일 한 칸 = 16px = 1m
//! frame dirt … end                 // 칸 크기 그림들
//!
//! tiles                            // 맵 문자 → 그림 · 충돌 · 블록
//!     . -        empty
//!     # dirt     solid    block 1
//!     = plank    platform block 2
//!     H ladder   ladder
//!     b bush     back
//! end
//!
//! map meadow_a                     // 한 글자가 한 칸, 첫 줄이 맨 위
//!     ....H.....
//!     ##########
//! end
//!
//! output
//!     image ../../WorldEditor/projects/demo/assets/worldcanvas/world/meadow.png   // 타일셋
//!     maps  ../../WorldEditor/projects/demo/assets/worldcanvas/world               // <맵 이름>.map.ron
//! end
//! ```
//!
//! # 결과물
//!
//! - **타일셋 PNG** — `tiles` 에 나온 그림을 나온 순서대로(같은 그림은 한 번) [`TILESET_COLUMNS`] 열 격자에.
//! - **`<맵 이름>.map.ron`** — WorldEditor 가 읽는 맵 조각. `runs` 는 존 파일 `tiles.runs` 와 **같은 모양**
//!   (기본 칸은 적지 않고, 한 행에서 이어지는 같은 칸을 한 줄로)이고, `art` 는 칸마다 타일셋 그림 번호다.
//!   **`y = 0` 이 맨 아래 행**이다 — WorldEditor 횡스크롤 단면은 Y 가 높이라서. 맵 텍스트는 보이는 대로
//!   위에서 아래로 적고, 내보낼 때 뒤집는다.
//!
//! # 충돌 → WorldEditor 횡스크롤 타일 뜻
//!
//! | 충돌 | walkable | level | ramp | 화면 |
//! |---|---|---|---|---|
//! | `solid` | false | 0 | false | 막힌 칸 |
//! | `platform` | true | 1 | false | 위에서만 밟힘 |
//! | `ladder` | true | 0 | true | 사다리 |
//! | `back` | true | 0 | false | 지나감 — 그림만 |
//! | `empty` | true | 0 | false | 빈 칸 |
//!
//! 블록 번호(`block N`)는 WorldEditor `rules.ron` 의 `blocks` — 부술 수 있는 재료다. 사다리·빈 칸에는 못 둔다
//! (WorldEditor 에서도 부술 수 없는 칸).

use crate::doc::{Collision, Document, MapDef, MarkerDef, TileKey, TilesDef};
use crate::error::{Error, Result};
use crate::export::Rgba8;
use crate::resolve::Resolver;

/// 타일셋 PNG 의 열 수. 그림이 이보다 적으면 그 수만큼.
pub const TILESET_COLUMNS: u32 = 16;

/// 미리보기 바탕 — 빈 칸·투명 자리. 하늘 대신 눈에 띄는 어두운 남색.
const SKY: [u8; 4] = [0x2c, 0x34, 0x48, 0xff];
const GRID: [u8; 4] = [0x00, 0x00, 0x00, 0x40];

/// 타일셋에 들어가는 그림 이름 — `tiles` 에 처음 나온 순서, 중복 없이. 번호 = 이 순서.
#[must_use]
pub fn tileset_pictures(tiles: &TilesDef) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    for k in &tiles.keys {
        if let Some(p) = &k.picture
            && !out.contains(&p.as_str())
        {
            out.push(p);
        }
    }
    out
}

fn tiles_of(doc: &Document) -> Result<&TilesDef> {
    doc.tiles
        .as_ref()
        .ok_or_else(|| Error::new("tiles 블록이 없음"))
}

/// 타일셋 열·행 수.
#[must_use]
pub fn tileset_grid(count: usize) -> (u32, u32) {
    let n = count as u32;
    let cols = n.clamp(1, TILESET_COLUMNS);
    (cols, n.div_ceil(cols).max(1))
}

/// 타일셋 PNG.
pub fn build_tileset(doc: &Document) -> Result<Rgba8> {
    let pics = tileset_pictures(tiles_of(doc)?);
    let (cw, ch) = doc.cell;
    let (cols, rows) = tileset_grid(pics.len());
    let mut out = Rgba8::new(cols * cw, rows * ch);
    let mut r = Resolver::new(doc);
    for (i, name) in pics.iter().enumerate() {
        let i = i as u32;
        out.draw(&r.get(name)?, &doc.palette, i % cols * cw, i / cols * ch);
    }
    Ok(out)
}

/// 칸 규칙 `(walkable, level, ramp)`.
#[must_use]
pub fn rule(c: Collision) -> (bool, u8, bool) {
    match c {
        Collision::Solid => (false, 0, false),
        Collision::Platform => (true, 1, false),
        Collision::Ladder => (true, 0, true),
        Collision::Back | Collision::Empty => (true, 0, false),
    }
}

/// 타일 문자의 칸 규칙 — `level N` 이 있으면 그 높이 (아이소 언덕·계단).
#[must_use]
pub fn key_rule(k: &TileKey) -> (bool, u8, bool) {
    let (walk, level, ramp) = rule(k.collision);
    (walk, if k.level > 0 { k.level } else { level }, ramp)
}

/// 칸 `(tx, ty)`(텍스트 좌표, ty = 0 이 맨 위)의 지면 그림 번호 — `edge` 가 있으면 이웃 바닥이 다른 변의
/// 마스크(1 = -X · 2 = +X · 4 = -Y · 8 = +Y)로 가장자리 그림을 고른다. 맵 밖은 같은 바닥으로 본다.
fn ground_at(tiles: &TilesDef, map: &MapDef, tx: usize, ty: usize) -> u16 {
    let Some(k) = tiles.get(map.rows[ty][tx]) else {
        return 0;
    };
    if k.edge == 0 {
        return k.ground;
    }
    let differs = |x: Option<usize>, y: Option<usize>| {
        let c = y
            .and_then(|y| map.rows.get(y))
            .and_then(|row| x.and_then(|x| row.get(x)));
        c.and_then(|&c| tiles.get(c))
            .is_some_and(|n| n.ground != k.ground)
    };
    // 텍스트의 위쪽 행이 +Y (내보낼 때 뒤집는다).
    let mask = u16::from(differs(tx.checked_sub(1), Some(ty)))
        | u16::from(differs(Some(tx + 1), Some(ty))) << 1
        | u16::from(differs(Some(tx), Some(ty + 1))) << 2
        | u16::from(differs(Some(tx), ty.checked_sub(1))) << 3;
    if mask == 0 {
        k.ground
    } else {
        k.edge + mask - 1
    }
}

/// 존 파일과 같은 행 묶음 — 기본 칸(`None`)은 빼고, 같은 값이 이어지면 한 줄.
fn runs<T: PartialEq + Copy>(row: &[Option<T>]) -> Vec<(u32, u32, T)> {
    let mut out = Vec::new();
    let mut x = 0;
    while x < row.len() {
        let Some(v) = row[x] else {
            x += 1;
            continue;
        };
        let start = x;
        while x < row.len() && row[x] == Some(v) {
            x += 1;
        }
        out.push((start as u32, (x - start) as u32, v));
    }
    out
}

/// `<맵 이름>.map.ron` 본문. `tileset_ref` 는 이 파일 폴더 기준 타일셋 PNG 경로.
pub fn map_ron(doc: &Document, map: &MapDef, tileset_ref: &str, source: &str) -> Result<String> {
    let tiles = tiles_of(doc)?;
    let pics = tileset_pictures(tiles);
    let (cols, _) = tileset_grid(pics.len());
    let (w, h) = map.size();

    let mut s = String::new();
    s.push_str(&format!(
        "// WorldCanvas 가 {source} 에서 만든 맵 조각 — 직접 고치지 말고 원본을 고친 뒤 다시 빌드한다.\n"
    ));
    s.push_str("//\n");
    s.push_str(
        "// runs = 칸 규칙 (WorldEditor 존 파일 tiles.runs 와 같은 모양, 기본 칸은 적지 않는다).\n",
    );
    s.push_str("// art  = 칸 그림 — 타일셋 그림 번호 (행 우선, 0 부터). 빈 칸은 적지 않는다.\n");
    s.push_str("// ground·props = WorldEditor terrain.ron 의 지면·오브젝트 번호 (아이소 조각 — 존 파일 art·props 와 같은 모양).\n");
    s.push_str("// markers = 칸에 세울 NPC·몬스터·포털 (actor = WorldEditor 액터 번호).\n");
    s.push_str("// y = 0 이 맨 아래 행이다.\n");
    s.push_str("(\n    version: 1,\n");
    s.push_str(&format!("    name: {},\n", ron_string(&map.name)));
    s.push_str(&format!("    tileset: {},\n", ron_string(tileset_ref)));
    s.push_str(&format!("    cell: ({}, {}),\n", doc.cell.0, doc.cell.1));
    s.push_str(&format!("    tileset_columns: {cols},\n"));
    s.push_str(&format!("    width: {w},\n    height: {h},\n"));

    let mut rule_lines = String::new();
    let mut art_lines = String::new();
    let mut ground_lines = String::new();
    let mut prop_lines = String::new();
    let mut marker_lines = String::new();
    for y in 0..h {
        // y = 0 이 맨 아래 → 텍스트의 마지막 행
        let ty = (h - 1 - y) as usize;
        let row = &map.rows[ty];
        let ground: Vec<Option<u16>> = (0..row.len())
            .map(|tx| Some(ground_at(tiles, map, tx, ty)).filter(|g| *g != 0))
            .collect();
        for (x, len, id) in runs(&ground) {
            ground_lines.push_str(&format!(
                "        (y: {y}, x: {x}, len: {len}, id: {id}),\n"
            ));
        }
        let props: Vec<Option<u16>> = row
            .iter()
            .map(|&c| tiles.get(c).map(|k| k.prop).filter(|p| *p != 0))
            .collect();
        for (x, len, id) in runs(&props) {
            prop_lines.push_str(&format!(
                "        (y: {y}, x: {x}, len: {len}, id: {id}),\n"
            ));
        }
        let keys: Vec<_> = row
            .iter()
            .map(|&c| tiles.get(c))
            .collect::<Option<_>>()
            .ok_or_else(|| Error::new(format!("맵 `{}` 에 tiles 에 없는 문자가 있음", map.name)))?;
        for (x, k) in keys.iter().enumerate() {
            let body = match &k.marker {
                None => continue,
                Some(MarkerDef::Npc(actor)) => format!("kind: Npc, actor: {actor}"),
                Some(MarkerDef::Monster { actor, count }) => {
                    format!("kind: Monster, actor: {actor}, count: {count}")
                }
                Some(MarkerDef::Portal { level, to }) => format!(
                    "kind: Portal, level: {}, to: ({:?}, {:?})",
                    ron_string(level),
                    to.0,
                    to.1
                ),
            };
            marker_lines.push_str(&format!("        (x: {x}, y: {y}, {body}),\n"));
        }
        let rules: Vec<Option<(bool, u8, bool, u16)>> = keys
            .iter()
            .map(|k| {
                let (walk, level, ramp) = key_rule(k);
                let v = (walk, level, ramp, k.block);
                (v != (true, 0, false, 0)).then_some(v)
            })
            .collect();
        for (x, len, (walk, level, ramp, block)) in runs(&rules) {
            let block = if block == 0 {
                String::new()
            } else {
                format!(", block: {block}")
            };
            rule_lines.push_str(&format!(
                "        (y: {y}, x: {x}, len: {len}, walkable: {walk}, level: {level}, ramp: {ramp}{block}),\n"
            ));
        }
        let art: Vec<Option<usize>> = keys
            .iter()
            .map(|k| {
                k.picture
                    .as_deref()
                    .and_then(|p| pics.iter().position(|q| *q == p))
            })
            .collect();
        for (x, len, tile) in runs(&art) {
            art_lines.push_str(&format!(
                "        (y: {y}, x: {x}, len: {len}, tile: {tile}),\n"
            ));
        }
    }
    s.push_str("    runs: [\n");
    s.push_str(&rule_lines);
    s.push_str("    ],\n    art: [\n");
    s.push_str(&art_lines);
    s.push_str("    ],\n    ground: [\n");
    s.push_str(&ground_lines);
    s.push_str("    ],\n    props: [\n");
    s.push_str(&prop_lines);
    s.push_str("    ],\n    markers: [\n");
    s.push_str(&marker_lines);
    s.push_str("    ],\n)\n");
    Ok(s)
}

/// 그림이 없는 칸(아이소 조각처럼 WorldEditor 그림 번호만 가진 칸)의 미리보기 색 — 충돌·높이·바닥으로.
fn debug_color(k: &TileKey) -> Option<[u8; 4]> {
    let (walk, level, ramp) = key_rule(k);
    let base: [u8; 3] = if !walk {
        [0x55, 0x58, 0x60]
    } else if ramp {
        [0xd8, 0xb0, 0x50]
    } else if k.ground != 0 {
        // 바닥 번호마다 다른 초록·갈색 계열 — 같은 번호는 같은 색.
        let g = u32::from(k.ground).wrapping_mul(2_654_435_761);
        [
            0x40 + (g >> 8 & 0x3f) as u8,
            0x70 + (g >> 16 & 0x3f) as u8,
            0x30 + (g >> 24 & 0x3f) as u8,
        ]
    } else if level > 0 {
        [0x70, 0x60, 0x48]
    } else {
        return None;
    };
    let lift = level.saturating_mul(18);
    Some([
        base[0].saturating_add(lift),
        base[1].saturating_add(lift),
        base[2].saturating_add(lift),
        0xff,
    ])
}

/// 맵 미리보기 — 칸마다 그림을 놓고 빈 자리는 어두운 하늘색. `grid` 면 칸 경계를 옅게 긋는다.
pub fn render_map(doc: &Document, map: &MapDef, scale: u32, grid: bool) -> Result<Rgba8> {
    let tiles = tiles_of(doc)?;
    let s = scale.max(1);
    let (cw, ch) = doc.cell;
    let (w, h) = map.size();
    let mut img = Rgba8::new(w * cw * s, h * ch * s);
    img.data
        .chunks_exact_mut(4)
        .for_each(|p| p.copy_from_slice(&SKY));

    let mut r = Resolver::new(doc);
    let (cell_w, cell_h) = (cw * s, ch * s);
    let fill = |img: &mut Rgba8, tx: usize, ty: usize, x0: u32, y0: u32, w: u32, h: u32, c| {
        for y in 0..h {
            for x in 0..w {
                img.put(tx as u32 * cell_w + x0 + x, ty as u32 * cell_h + y0 + y, c);
            }
        }
    };
    for (ty, row) in map.rows.iter().enumerate() {
        for (tx, &c) in row.iter().enumerate() {
            let Some(k) = tiles.get(c) else { continue };
            // 그림이 없는 칸 — WorldEditor 그림 번호만 가진 아이소 조각. 충돌·높이·바닥 색, 오브젝트는 가운데 점.
            if k.picture.is_none() {
                if let Some(color) = debug_color(k) {
                    fill(&mut img, tx, ty, 0, 0, cell_w, cell_h, color);
                }
                if k.prop != 0 {
                    let (dw, dh) = (cell_w / 3, cell_h / 3);
                    fill(&mut img, tx, ty, dw, dh, dw, dh, [0x1e, 0x3a, 0x1e, 0xff]);
                }
            }
            // 마커 — 왼쪽 위 작은 점 (NPC 파랑 · 몬스터 빨강 · 포털 보라).
            if let Some(m) = &k.marker {
                let color = match m {
                    MarkerDef::Npc(_) => [0x3c, 0x8c, 0xff, 0xff],
                    MarkerDef::Monster { .. } => [0xe0, 0x3c, 0x3c, 0xff],
                    MarkerDef::Portal { .. } => [0xb4, 0x50, 0xff, 0xff],
                };
                let (dw, dh) = ((cell_w / 3).max(1), (cell_h / 3).max(1));
                fill(&mut img, tx, ty, 0, 0, dw, dh, color);
            }
            let Some(name) = k.picture.as_deref() else {
                continue;
            };
            let bm = r.get(name)?;
            let (ox, oy) = (tx as u32 * cw * s, ty as u32 * ch * s);
            for py in 0..bm.height() {
                for px in 0..bm.width() {
                    let Some(color) = bm
                        .get(px as i32, py as i32)
                        .and_then(|k| doc.palette.get(k))
                    else {
                        continue;
                    };
                    let c = color.normalized().0;
                    for dy in 0..s {
                        for dx in 0..s {
                            let (x, y) = (ox + px * s + dx, oy + py * s + dy);
                            let under = img.at(x, y);
                            img.put(x, y, over(c, under));
                        }
                    }
                }
            }
        }
    }
    if grid {
        for y in 0..img.height {
            for x in 0..img.width {
                if x % (cw * s) == 0 || y % (ch * s) == 0 {
                    let under = img.at(x, y);
                    img.put(x, y, over(GRID, under));
                }
            }
        }
    }
    Ok(img)
}

/// 알파 합성 (`top` 을 불투명한 `under` 위에).
fn over(top: [u8; 4], under: [u8; 4]) -> [u8; 4] {
    let a = u32::from(top[3]);
    let mix = |t: u8, u: u8| ((u32::from(t) * a + u32::from(u) * (255 - a) + 127) / 255) as u8;
    [
        mix(top[0], under[0]),
        mix(top[1], under[1]),
        mix(top[2], under[2]),
        0xff,
    ]
}

fn ron_string(s: &str) -> String {
    let escaped = s.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse;

    const WORLD: &str = "
canvas 1
cell 2 2
palette
  G #33aa33
  D #885522
  W #ccaa66
end
frame dirt
  grid
    DD
    DD
  end
end
frame grass = dirt
  px 0 0 G
  px 1 0 G
end
frame plank
  grid
    WW
    ..
  end
end
tiles
  . -     empty
  # dirt  solid    block 1
  g grass solid    block 1
  = plank platform block 2
  H -     ladder
  b dirt  back
end
map a
  ..H.=
  b.H..
  gggg#
  #####
end
";

    #[test]
    fn tileset_keeps_first_appearance_and_skips_repeats() {
        let doc = parse(WORLD).unwrap();
        assert_eq!(
            tileset_pictures(doc.tiles.as_ref().unwrap()),
            ["dirt", "grass", "plank"]
        );
        let img = build_tileset(&doc).unwrap();
        assert_eq!((img.width, img.height), (6, 2));
    }

    #[test]
    fn map_rows_are_flipped_so_the_bottom_row_is_y_zero() {
        let doc = parse(WORLD).unwrap();
        let ron = map_ron(&doc, &doc.maps[0], "t.png", "t.canvas").unwrap();
        // 맨 아래 행 `#####` = y 0, 한 줄로 묶임
        assert!(
            ron.contains("(y: 0, x: 0, len: 5, walkable: false, level: 0, ramp: false, block: 1),"),
            "{ron}"
        );
        // y 1: 잔디 4칸 + 흙 1칸 — 규칙은 같으니(블록 1) 한 줄, 그림은 둘
        assert!(
            ron.contains("(y: 1, x: 0, len: 5, walkable: false, level: 0, ramp: false, block: 1),")
        );
        assert!(ron.contains("(y: 1, x: 0, len: 4, tile: 1),"));
        assert!(ron.contains("(y: 1, x: 4, len: 1, tile: 0),"));
        // y 2: 배경(그림만, 기본 규칙이라 runs 에 없음) + 사다리
        assert!(ron.contains("(y: 2, x: 0, len: 1, tile: 0),"));
        assert!(ron.contains("(y: 2, x: 2, len: 1, walkable: true, level: 0, ramp: true),"));
        assert!(!ron.contains("(y: 2, x: 0, len: 1, walkable"));
        // y 3: 발판, 블록 2
        assert!(
            ron.contains("(y: 3, x: 4, len: 1, walkable: true, level: 1, ramp: false, block: 2),")
        );
        assert!(ron.contains("width: 5,\n    height: 4,"));
    }

    #[test]
    fn map_preview_is_the_map_size_times_cell_and_scale() {
        let doc = parse(WORLD).unwrap();
        let img = render_map(&doc, &doc.maps[0], 3, true).unwrap();
        assert_eq!((img.width, img.height), (5 * 2 * 3, 4 * 2 * 3));
        // 왼쪽 아래 칸은 흙
        let c = img.at(1, img.height - 1);
        assert_eq!(c, [0x88, 0x55, 0x22, 0xff]);
    }

    fn err(src: &str) -> String {
        parse(src).unwrap_err().to_string()
    }

    #[test]
    fn bad_worlds_are_rejected_with_reasons() {
        let undeclared = WORLD.replace("..H.=", "..H.?");
        assert!(err(&undeclared).contains("'?'"), "{}", err(&undeclared));

        let twice = WORLD.replace("  H -     ladder", "  H -     ladder\n  H -     empty");
        assert!(err(&twice).contains("두 번"));

        let ladder_block = WORLD.replace("  H -     ladder", "  H -     ladder block 3");
        assert!(err(&ladder_block).contains("block"));

        let empty_pic = WORLD.replace("  . -     empty", "  . dirt  empty");
        assert!(err(&empty_pic).contains("empty"));

        let ragged = WORLD.replace("  #####\n", "  ####\n");
        assert!(err(&ragged).contains("길이"));

        let no_tiles = "canvas 1\ncell 2 2\nmap a\n  ..\nend\n";
        assert!(err(no_tiles).contains("tiles"));

        let bad_kind = WORLD.replace("b dirt  back", "b dirt  water");
        assert!(err(&bad_kind).contains("solid"));
    }

    #[test]
    fn tile_pictures_must_be_cell_sized() {
        let src = WORLD.replace(
            "tiles\n",
            "part big 3 3\n  rect 0 0 3 3 D\nend\ntiles\n  x big solid\n",
        );
        assert!(err(&src).contains("칸 크기"), "{}", err(&src));
    }

    /// 아이소 조각 — 그림 없이 WorldEditor 지면·오브젝트 번호와 높이만. 흙길(24)은 풀(20)과 맞닿은 변에서
    /// 가장자리(34 + 마스크 - 1)를 고른다.
    #[test]
    fn iso_pieces_write_ground_edges_props_and_levels() {
        let src = "
canvas 1
cell 2 2
tiles
  , -  back  ground 20
  : -  back  ground 24 edge 34
  T -  solid ground 20 prop 120
  ^ -  back  ground 20 level 2
  / -  ramp  ground 20 level 1
end
map iso
  ,,,
  ,:,
  ::T
  ^/,
end
";
        let doc = parse(src).unwrap();
        let ron = map_ron(&doc, &doc.maps[0], "t.png", "t.canvas").unwrap();
        // y 0 (맨 아래 텍스트 행 `^/,`): 높이 2 · 계단(레벨 1)
        assert!(
            ron.contains("(y: 0, x: 0, len: 1, walkable: true, level: 2, ramp: false),"),
            "{ron}"
        );
        assert!(ron.contains("(y: 0, x: 1, len: 1, walkable: true, level: 1, ramp: true),"));
        // y 1 (`::T`): 흙길 (0,1) — 아래(-Y) 풀·위(+Y) 풀 → 마스크 4|8 = 12 → 34+11 = 45.
        // (1,1) — 위(+Y)가 흙길(:)이라 같음, 아래(-Y) 계단 풀, 오른쪽(+X) 나무 칸 풀 → 2|4 = 6 → 39.
        assert!(ron.contains("(y: 1, x: 0, len: 1, id: 45),"), "{ron}");
        assert!(ron.contains("(y: 1, x: 1, len: 1, id: 39),"), "{ron}");
        // 나무 칸: 막힘 + 오브젝트 120
        assert!(ron.contains("(y: 1, x: 2, len: 1, walkable: false, level: 0, ramp: false),"));
        assert!(ron.contains("props: [\n        (y: 1, x: 2, len: 1, id: 120),\n    ],"));
        // y 3 (`,,,`): 풀 한 줄
        assert!(ron.contains("(y: 3, x: 0, len: 3, id: 20),"));
        // 미리보기는 그림이 없어도 그린다
        let img = render_map(&doc, &doc.maps[0], 1, false).unwrap();
        assert_ne!(img.at(0, 7), SKY, "높은 칸은 색으로 보인다");
    }

    #[test]
    fn empty_cells_carry_nothing_and_edges_need_a_ground() {
        let base = "canvas 1\ncell 2 2\ntiles\n  {}\nend\n";
        let e = |line: &str| err(&base.replace("{}", line));
        assert!(e(". - empty ground 20").contains("empty"));
        assert!(e(". - empty level 1").contains("empty"));
        assert!(e(", - back edge 34").contains("edge"));
        assert!(e(", - back level 9").contains("level"));
        assert!(e(", - back ground 0").contains("1 부터"));
        assert!(e(", - back ground").contains("tiles"));
    }

    /// 마커 — NPC·몬스터 무리·포털이 칸 좌표(y 0 = 맨 아래)로 적힌다.
    #[test]
    fn markers_are_written_per_cell() {
        let src = "
canvas 1
cell 2 2
tiles
  , -  back  ground 20
  n -  back  ground 20 npc 11
  m -  back  ground 20 monster 100 count 3
  p -  back  ground 24 portal dungeon -15 0.5
end
map iso
  n,p
  ,m,
end
";
        let doc = parse(src).unwrap();
        let ron = map_ron(&doc, &doc.maps[0], "t.png", "t.canvas").unwrap();
        assert!(ron.contains("(x: 0, y: 1, kind: Npc, actor: 11),"), "{ron}");
        assert!(ron.contains("(x: 2, y: 1, kind: Portal, level: \"dungeon\", to: (-15.0, 0.5)),"));
        assert!(ron.contains("(x: 1, y: 0, kind: Monster, actor: 100, count: 3),"));
        let img = render_map(&doc, &doc.maps[0], 3, false).unwrap();
        assert_ne!(img.at(0, 0), img.at(5, 5), "마커 점이 보인다");
    }

    #[test]
    fn markers_need_a_place_to_stand() {
        let base = "canvas 1\ncell 2 2\ntiles\n  {}\nend\n";
        let e = |line: &str| err(&base.replace("{}", line));
        assert!(e("x - solid npc 3").contains("마커"));
        assert!(e(", - back count 3").contains("count"));
        assert!(e(", - back portal dungeon 1").contains("tiles"));
        assert!(e(", - back portal dungeon a 1").contains("수가 아님"));
        assert!(e(", - back npc 0").contains("1 부터"));
    }

    #[test]
    fn maps_need_an_output_folder() {
        let src = format!("{WORLD}output\n  image t.png\nend\n");
        assert!(err(&src).contains("maps"));
        let ok = format!("{WORLD}output\n  image t.png\n  maps out\nend\n");
        assert!(parse(&ok).is_ok());
    }
}
