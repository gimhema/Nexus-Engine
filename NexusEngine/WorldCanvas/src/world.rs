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
//!     image ../../WorldEditor/assets/worldcanvas/world/meadow.png   // 타일셋
//!     maps  ../../WorldEditor/assets/worldcanvas/world               // <맵 이름>.map.ron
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

use crate::doc::{Collision, Document, MapDef, TilesDef};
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
    s.push_str("// y = 0 이 맨 아래 행이다.\n");
    s.push_str("(\n    version: 1,\n");
    s.push_str(&format!("    name: {},\n", ron_string(&map.name)));
    s.push_str(&format!("    tileset: {},\n", ron_string(tileset_ref)));
    s.push_str(&format!("    cell: ({}, {}),\n", doc.cell.0, doc.cell.1));
    s.push_str(&format!("    tileset_columns: {cols},\n"));
    s.push_str(&format!("    width: {w},\n    height: {h},\n"));

    let mut rule_lines = String::new();
    let mut art_lines = String::new();
    for y in 0..h {
        // y = 0 이 맨 아래 → 텍스트의 마지막 행
        let row = &map.rows[(h - 1 - y) as usize];
        let keys: Vec<_> = row
            .iter()
            .map(|&c| tiles.get(c))
            .collect::<Option<_>>()
            .ok_or_else(|| Error::new(format!("맵 `{}` 에 tiles 에 없는 문자가 있음", map.name)))?;
        let rules: Vec<Option<(bool, u8, bool, u16)>> = keys
            .iter()
            .map(|k| {
                let (walk, level, ramp) = rule(k.collision);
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
    s.push_str("    ],\n)\n");
    Ok(s)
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
    for (ty, row) in map.rows.iter().enumerate() {
        for (tx, &c) in row.iter().enumerate() {
            let Some(name) = tiles.get(c).and_then(|k| k.picture.as_deref()) else {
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

    #[test]
    fn maps_need_an_output_folder() {
        let src = format!("{WORLD}output\n  image t.png\nend\n");
        assert!(err(&src).contains("maps"));
        let ok = format!("{WORLD}output\n  image t.png\n  maps out\nend\n");
        assert!(parse(&ok).is_ok());
    }
}
