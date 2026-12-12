//! `worldcanvas` 명령줄.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use worldcanvas::analyze;
use worldcanvas::doc::{Document, ImageKind};
use worldcanvas::error::{Error, Result};
use worldcanvas::export::{self, Rgba8};
use worldcanvas::import::{self, ClipSpec};
use worldcanvas::lint;
use worldcanvas::parse::{parse, parse_file};
use worldcanvas::preview;
use worldcanvas::profile;
use worldcanvas::resolve::Resolver;
use worldcanvas::world;

const USAGE: &str = "\
worldcanvas — 텍스트 원본(.canvas)으로 픽셀 스프라이트 시트를 만든다

  check   <원본.canvas>                         문법·참조·순환 검사
  list    <원본.canvas>                         팔레트·그림·시트 배치 요약
  show    <원본.canvas> <이름>                   계산된 그림을 텍스트로 출력
  preview <원본.canvas> [-o 파일.png] [--scale N] [--grid] [--all | --frames a,b,c]
          [--value | --silhouette] [--actual] [--onion]
                                                확대 미리보기 (기본: 시트 배치, ./preview/<이름>.png)
                                                명도·실루엣 보기, 1·2배 덧붙임, 이전 프레임 잔상
          [--map 이름]                          맵 조각을 타일 그림으로 (tiles 가 있는 원본은 첫 맵이 기본)
  lint    <원본.canvas> [--frames a,b] [--detail] [--limit N] [-o 표시.png] [--scale N]
                                                도트 품질 검사 — 계단·밴딩·줄무늬·고립 픽셀·명도·팔레트·움직임
  lineup  <원본.canvas>… [--views s,e,n] [--clip Idle] [--frame 0] [--scale N] [-o 파일.png]
                                                여러 원본의 같은 프레임을 발 높이 맞춰 한 장에 + 디테일 밀도
  build   <원본.canvas> [--out 폴더]             시트 PNG + .sheet.ron 출력 (경로는 output 블록)
                                                월드 원본이면 타일셋 PNG + 맵마다 <이름>.map.ron
  verify  <원본.canvas | 폴더>…                    원본을 다시 그려 결과물(output 의 PNG·발광 마스크)과 대조
                                                폴더는 그 안의 *.canvas. 하나라도 다르면 실패로 끝난다
  analyze <그림.png> [--crop x,y,w,h] [--colors N]
                                                참고 그림의 색 수·재질별 램프·단계 폭·색상 회전, 팔레트 초안
  profile <원본.canvas[:프레임] | 그림.png[@x,y,w,h]>… [--downscale N] [--colors N]
                                                화풍 지표를 나란히 — 명도 폭·하이라이트·채도·검은 외곽선·평평한 면·명도 경계·색상 회전
                                                참고 PNG 는 줄이고(--downscale)·색을 묶어(--colors) 잰다
  import  <시트.png> --cell WxH -o <원본.canvas> [--directions N] [--clip 상태:프레임:ms:loop|once]...
                                                기존 PNG 를 원본 형식으로 가져오기

3D 모델 (glTF 2.0 .glb — 블렌더·3ds Max 에서 열 수 있다. 형식은 MODEL_GUIDE.md)
  model   <원본.model.ron>… [-o 파일.glb]       텍스트 원본(도형·뼈·키프레임)을 .glb 로 (기본: 같은 폴더 <이름>.glb)
          [--anchors]                           만들지 않고 몸통(Torso) 소켓 위치만 출력 — 어깨·골반 관절, 목 (뼈 놓을 자리)
  blender <스크립트.py> [-o 파일.glb]           블렌더를 백그라운드로 돌려 스크립트가 만든 장면을 .glb 로
                                                스크립트는 sys.argv 의 '--' 뒤 첫 인자를 출력 경로로 받는다
                                                (tools/blender/template_model.py). 블렌더 위치: WORLDCANVAS_BLENDER
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("오류: {e}");
            ExitCode::FAILURE
        }
    }
}

/// 위치 인자와 `--플래그 값` 을 나눈다. 값 없는 플래그는 `BOOL_FLAGS` 에 적는다.
#[derive(Debug, Default)]
struct Args {
    positional: Vec<String>,
    flags: Vec<(String, String)>,
}

const BOOL_FLAGS: &[&str] = &[
    "--grid",
    "--all",
    "--detail",
    "--value",
    "--silhouette",
    "--actual",
    "--onion",
    "--anchors",
];

impl Args {
    fn parse(raw: &[String]) -> Result<Self> {
        let mut out = Self::default();
        let mut it = raw.iter();
        while let Some(a) = it.next() {
            if a.starts_with('-') && a.len() > 1 {
                if BOOL_FLAGS.contains(&a.as_str()) {
                    out.flags.push((a.clone(), String::new()));
                } else {
                    let v = it
                        .next()
                        .ok_or_else(|| Error::new(format!("{a} 뒤에 값이 없음")))?;
                    out.flags.push((a.clone(), v.clone()));
                }
            } else {
                out.positional.push(a.clone());
            }
        }
        Ok(out)
    }

    fn flag(&self, names: &[&str]) -> Option<&str> {
        self.flags
            .iter()
            .rev()
            .find(|(k, _)| names.contains(&k.as_str()))
            .map(|(_, v)| v.as_str())
    }

    fn all(&self, name: &str) -> Vec<&str> {
        self.flags
            .iter()
            .filter(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
            .collect()
    }

    fn has(&self, name: &str) -> bool {
        self.flags.iter().any(|(k, _)| k == name)
    }

    fn pos(&self, i: usize, what: &str) -> Result<&str> {
        self.positional
            .get(i)
            .map(String::as_str)
            .ok_or_else(|| Error::new(format!("{what} 가 필요함\n\n{USAGE}")))
    }
}

fn run(raw: &[String]) -> Result<()> {
    let Some((cmd, rest)) = raw.split_first() else {
        print!("{USAGE}");
        return Ok(());
    };
    let args = Args::parse(rest)?;
    match cmd.as_str() {
        "check" => cmd_check(&args),
        "list" => cmd_list(&args),
        "show" => cmd_show(&args),
        "preview" => cmd_preview(&args),
        "lineup" => cmd_lineup(&args),
        "lint" => cmd_lint(&args),
        "build" => cmd_build(&args),
        "verify" => cmd_verify(&args),
        "import" => cmd_import(&args),
        "analyze" => cmd_analyze(&args),
        "profile" => cmd_profile(&args),
        "model" => cmd_model(&args),
        "blender" => cmd_blender(&args),
        "help" | "-h" | "--help" => {
            print!("{USAGE}");
            Ok(())
        }
        other => Err(Error::new(format!("알 수 없는 명령: {other}\n\n{USAGE}"))),
    }
}

fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| Error::new(format!("{}: {e}", dir.display())))?;
    }
    std::fs::write(path, bytes).map_err(|e| Error::new(format!("{}: {e}", path.display())))
}

/// 원본을 읽고 모든 그림을 한 번 계산해 본다. 오류에 파일 이름을 붙인다.
fn load(path: &str) -> Result<Document> {
    let tag = |e: Error| Error::new(format!("{path}:{e}"));
    let doc = parse_file(Path::new(path)).map_err(tag)?;
    export::resolve_all(&doc).map_err(tag)?;
    Ok(doc)
}

fn cmd_check(a: &Args) -> Result<()> {
    let path = a.pos(0, "원본 파일")?;
    let doc = load(path)?;
    let frames = doc
        .images
        .iter()
        .filter(|i| i.kind == ImageKind::Frame)
        .count();
    println!(
        "{path}: 문제 없음 — 칸 {}x{}, 색 {}, 프레임 {frames}, 부품 {}",
        doc.cell.0,
        doc.cell.1,
        doc.palette.len(),
        doc.images.len() - frames
    );
    Ok(())
}

fn cmd_list(a: &Args) -> Result<()> {
    let path = a.pos(0, "원본 파일")?;
    let doc = load(path)?;
    println!("칸 {}x{}", doc.cell.0, doc.cell.1);
    println!("\n팔레트 ({}색)", doc.palette.len());
    for (k, c) in doc.palette.iter() {
        println!("  {} {c}", k as char);
    }
    println!("\n그림 ({})", doc.images.len());
    for img in &doc.images {
        let kind = match img.kind {
            ImageKind::Frame => "frame",
            ImageKind::Part => "part ",
        };
        let base = img
            .base
            .as_ref()
            .map(|b| format!(" = {b}"))
            .unwrap_or_default();
        println!(
            "  {kind} {}{base}  ({}x{}, 연산 {}, {}줄)",
            img.name,
            img.size.0,
            img.size.1,
            img.ops.len(),
            img.line
        );
    }
    if let Some(sheet) = &doc.sheet {
        println!(
            "\n시트 {}열 × {}행, 방향 {}, tinted {}",
            sheet.columns(),
            sheet.rows(),
            sheet.directions,
            sheet.tinted
        );
        for (k, c) in sheet.clips.iter().enumerate() {
            let mode = if c.looping { "loop" } else { "once" };
            println!(
                "  {} — {}행부터, {}프레임, {}ms {mode}",
                c.state,
                sheet.clip_row(k),
                c.frames(),
                c.frame_ms
            );
            for (d, row) in c.rows.iter().enumerate() {
                println!("    방향 {d}: {}", row.join(" "));
            }
        }
    }
    if let Some(tiles) = &doc.tiles {
        let pics = world::tileset_pictures(tiles);
        println!(
            "\n타일 ({}종, 타일셋 그림 {}장)",
            tiles.keys.len(),
            pics.len()
        );
        for k in &tiles.keys {
            let pic = k.picture.as_deref().unwrap_or("-");
            let block = if k.block == 0 {
                String::new()
            } else {
                format!(" block {}", k.block)
            };
            println!("  {} {pic} {}{block}", k.key as char, k.collision.name());
        }
        for m in &doc.maps {
            let (w, h) = m.size();
            println!("\n맵 {} — {w}x{h}칸 ({}줄)", m.name, m.line);
        }
    }
    Ok(())
}

fn cmd_show(a: &Args) -> Result<()> {
    let path = a.pos(0, "원본 파일")?;
    let name = a.pos(1, "그림 이름")?;
    let doc = load(path)?;
    let bm = Resolver::new(&doc).get(name)?;
    // 열 번호 눈금 — 좌표를 세기 쉽게 10 단위로.
    let w = bm.width() as usize;
    let tens: String = (0..w)
        .map(|x| {
            if x % 10 == 0 {
                char::from(b'0' + (x / 10 % 10) as u8)
            } else {
                ' '
            }
        })
        .collect();
    let ones: String = (0..w).map(|x| char::from(b'0' + (x % 10) as u8)).collect();
    println!("    {tens}\n    {ones}");
    for (y, row) in bm.rows().iter().enumerate() {
        println!("{y:>3} {row}");
    }
    Ok(())
}

fn cmd_preview(a: &Args) -> Result<()> {
    let path = a.pos(0, "원본 파일")?;
    let tag = |e: Error| Error::new(format!("{path}:{e}"));
    let doc = parse_file(Path::new(path)).map_err(tag)?;
    let scale = match a.flag(&["--scale"]) {
        Some(s) => s
            .parse()
            .map_err(|_| Error::new(format!("--scale 은 정수: {s}")))?,
        None => 4,
    };
    let stem = Path::new(path)
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();

    // 맵 조각 — `--map` 이 있거나, 프레임을 고르지 않은 월드 원본이면 첫 맵
    let map = match a.flag(&["--map"]) {
        Some(name) => Some(
            doc.maps
                .iter()
                .find(|m| m.name == name)
                .ok_or_else(|| Error::new(format!("{path}: 맵 `{name}` 이(가) 없음")))?,
        ),
        None if a.flag(&["--frames"]).is_none() && !a.has("--all") => doc.maps.first(),
        None => None,
    };
    if let Some(map) = map {
        let img = world::render_map(&doc, map, scale, a.has("--grid"))?;
        let out = match a.flag(&["-o", "--out"]) {
            Some(o) => PathBuf::from(o),
            None => PathBuf::from("preview").join(format!("{stem}.{}.png", map.name)),
        };
        write(&out, &export::encode_png(&img)?)?;
        println!("{} ({}x{})", out.display(), img.width, img.height);
        return Ok(());
    }

    let layout = if let Some(list) = a.flag(&["--frames"]) {
        vec![list.split(',').map(|s| Some(s.trim().to_owned())).collect()]
    } else if a.has("--all") {
        preview::all_layout(&doc, 8)
    } else if let Some(atlas) = &doc.atlas {
        atlas
            .rows
            .iter()
            .map(|r| r.iter().cloned().map(Some).collect())
            .collect()
    } else if let Some(tiles) = &doc.tiles {
        world::tileset_pictures(tiles)
            .chunks(world::TILESET_COLUMNS as usize)
            .map(|r| r.iter().map(|n| Some((*n).to_owned())).collect())
            .collect()
    } else {
        preview::sheet_layout(&doc).unwrap_or_else(|| preview::all_layout(&doc, 8))
    };
    let opt = preview::Options {
        scale,
        grid: a.has("--grid"),
        mode: if a.has("--value") {
            preview::Mode::Value
        } else if a.has("--silhouette") {
            preview::Mode::Silhouette
        } else {
            preview::Mode::Color
        },
        onion: a.has("--onion"),
    };
    let mut img = preview::render(&doc, &layout, opt)?;
    if a.has("--actual") {
        img = preview::with_actual(img, &doc, &layout, opt)?;
    }
    let out = match a.flag(&["-o", "--out"]) {
        Some(o) => PathBuf::from(o),
        None => PathBuf::from("preview").join(format!("{stem}.png")),
    };
    write(&out, &export::encode_png(&img)?)?;
    println!("{} ({}x{})", out.display(), img.width, img.height);
    Ok(())
}

fn cmd_lint(a: &Args) -> Result<()> {
    let path = a.pos(0, "원본 파일")?;
    let doc = load(path)?;
    let names: Vec<String> = match a.flag(&["--frames"]) {
        Some(list) => list.split(',').map(|s| s.trim().to_owned()).collect(),
        None => lint::targets(&doc),
    };
    let limit = match a.flag(&["--limit"]) {
        Some(n) => n
            .parse()
            .map_err(|_| Error::new(format!("--limit 은 정수: {n}")))?,
        None => 6,
    };
    let report = lint::lint(&doc, &names).map_err(|e| Error::new(format!("{path}:{e}")))?;
    // 좌표는 그림을 좁혔을 때(--frames)나 --detail 일 때만 — 시트 전체는 개수만.
    let detail = a.has("--frames") || a.has("--detail");
    print!("{}", lint::format(&report, &doc.palette, limit, detail));

    // 표시 그림 — 걸린 픽셀에 종류별 색 테두리. 시트 배치(없으면 검사한 순서 8개씩).
    if let Some(out) = a.flag(&["-o", "--out"]) {
        let mut marks = preview::Marks::new();
        for (name, found) in &report.images {
            let list = marks.entry(name.clone()).or_default();
            for f in found {
                list.extend(f.pixels().map(|(x, y)| (x, y, f.kind.mark())));
            }
        }
        let layout = if a.has("--frames") {
            names
                .chunks(8)
                .map(|c| c.iter().cloned().map(Some).collect())
                .collect()
        } else if let Some(atlas) = &doc.atlas {
            atlas
                .rows
                .iter()
                .map(|r| r.iter().cloned().map(Some).collect())
                .collect()
        } else {
            preview::sheet_layout(&doc).unwrap_or_else(|| {
                names
                    .chunks(8)
                    .map(|c| c.iter().cloned().map(Some).collect())
                    .collect()
            })
        };
        let scale = match a.flag(&["--scale"]) {
            Some(s) => s
                .parse()
                .map_err(|_| Error::new(format!("--scale 은 정수: {s}")))?,
            None => 6,
        };
        let img = preview::render_marked(&doc, &layout, preview::Options::new(scale), &marks)?;
        write(Path::new(out), &export::encode_png(&img)?)?;
        println!("\n표시: {out} (청록 계단 · 노랑 밴딩 · 초록 줄무늬 · 자홍 고립)");
    }
    Ok(())
}

fn cmd_lineup(a: &Args) -> Result<()> {
    if a.positional.is_empty() {
        return Err(Error::new(format!("원본 파일이 필요함\n\n{USAGE}")));
    }
    // 엔진 방향 순서(동·북·서·남)에서 방향 글자 → 행
    let views: Vec<usize> = a
        .flag(&["--views"])
        .unwrap_or("s,e,n")
        .split(',')
        .map(|v| match v.trim() {
            "e" => Ok(0),
            "n" => Ok(1),
            "w" => Ok(2),
            "s" => Ok(3),
            other => Err(Error::new(format!("--views 는 e·n·w·s: {other}"))),
        })
        .collect::<Result<_>>()?;
    let clip = a.flag(&["--clip"]).unwrap_or("Idle");
    let frame: usize = match a.flag(&["--frame"]) {
        Some(f) => f
            .parse()
            .map_err(|_| Error::new(format!("--frame 은 정수: {f}")))?,
        None => 0,
    };
    let scale = match a.flag(&["--scale"]) {
        Some(s) => s
            .parse()
            .map_err(|_| Error::new(format!("--scale 은 정수: {s}")))?,
        None => 4,
    };
    let mut images = Vec::new();
    for path in &a.positional {
        let doc = load(path)?;
        let sheet = doc
            .sheet
            .as_ref()
            .ok_or_else(|| Error::new(format!("{path}: sheet 가 없음")))?;
        let c = sheet
            .clips
            .iter()
            .find(|c| c.state == clip)
            .ok_or_else(|| Error::new(format!("{path}: 클립 {clip} 이(가) 없음")))?;
        let mut r = Resolver::new(&doc);
        for &d in &views {
            let Some(name) = c.rows.get(d).and_then(|row| row.get(frame)) else {
                continue;
            };
            images.push(export::bitmap_rgba(&r.get(name)?, &doc.palette));
        }
        let report = lint::lint(&doc, &lint::targets(&doc))?;
        let d = report.density;
        println!(
            "{path}: 덩어리 평균 {:.1}px · 20px+ {:.1}개/프레임 · 색 {:.0}/프레임",
            d.mean, d.large, d.colors
        );
    }
    let img = preview::lineup(&images, scale);
    let out = a.flag(&["-o", "--out"]).unwrap_or("preview/lineup.png");
    write(Path::new(out), &export::encode_png(&img)?)?;
    println!("{out} ({}x{})", img.width, img.height);
    Ok(())
}

fn cmd_verify(a: &Args) -> Result<()> {
    if a.positional.is_empty() {
        return Err(Error::new("verify: 원본 파일이나 폴더를 하나 이상 줄 것"));
    }
    let paths: Vec<PathBuf> = a.positional.iter().map(PathBuf::from).collect();
    let report = worldcanvas::verify::verify(&paths);
    for (source, reason) in &report.mismatches {
        eprintln!("✗ {}: {reason}", source.display());
    }
    println!(
        "대조 {}개 · 어긋남 {}개 · 결과물 없는 원본 {}개",
        report.checked,
        report.mismatches.len(),
        report.skipped.len()
    );
    if report.ok() {
        Ok(())
    } else {
        Err(Error::new(format!(
            "결과물이 원본과 어긋난 원본 {}개",
            report.mismatches.len()
        )))
    }
}

fn cmd_build(a: &Args) -> Result<()> {
    let path = a.pos(0, "원본 파일")?;
    let tag = |e: Error| Error::new(format!("{path}:{e}"));
    let doc = parse_file(Path::new(path)).map_err(tag)?;
    let output = doc
        .output
        .as_ref()
        .ok_or_else(|| Error::new(format!("{path}: output 블록이 없어 어디에 쓸지 모름")))?;

    // `--out` 은 시험 출력 — 파일 이름만 따와 다른 폴더에 쓴다.
    let dir = Path::new(path).parent().unwrap_or(Path::new(""));
    let place = |p: &str| match a.flag(&["--out"]) {
        Some(out) => Path::new(out).join(Path::new(p).file_name().unwrap_or_default()),
        None => dir.join(p),
    };
    let image_path = place(&output.image);

    if doc.tiles.is_some() {
        let img = world::build_tileset(&doc).map_err(tag)?;
        write(&image_path, &export::encode_png(&img)?)?;
        println!("{} ({}x{})", image_path.display(), img.width, img.height);
        let source = Path::new(path)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        if let Some(maps) = &output.maps {
            let map_dir = match a.flag(&["--out"]) {
                Some(out) => PathBuf::from(out),
                None => dir.join(maps),
            };
            let tileset_ref = export::relative(&image_path, &map_dir);
            for map in &doc.maps {
                let file = map_dir.join(format!("{}.map.ron", map.name));
                let ron = world::map_ron(&doc, map, &tileset_ref, &source).map_err(tag)?;
                write(&file, ron.as_bytes())?;
                let (w, h) = map.size();
                println!("{} ({w}x{h}칸)", file.display());
            }
        }
        return Ok(());
    }

    if let Some(atlas) = &doc.atlas {
        let (img, placed) = export::build_atlas(&doc, atlas).map_err(tag)?;
        write(&image_path, &export::encode_png(&img)?)?;
        println!("{} ({}x{})", image_path.display(), img.width, img.height);
        println!("\n// 그림 안 픽셀 사각형 (x, y, 폭, 높이) — terrain.ron 의 px 에 쓴다");
        for p in placed {
            println!("{}: ({}, {}, {}, {})", p.name, p.x, p.y, p.w, p.h);
        }
        return Ok(());
    }

    let (Some(sheet_def), Some(sheet_out)) = (&doc.sheet, &output.sheet) else {
        return Err(Error::new(format!("{path}: sheet 블록이 없음")));
    };
    let sheet_path = place(sheet_out);
    let image_ref = match &output.image_ref {
        Some(r) => r.clone(),
        None => export::relative(&image_path, sheet_path.parent().unwrap_or(Path::new(""))),
    };
    let resolved = Resolver::resolve_all_parallel(&doc).map_err(tag)?;
    let img: Rgba8 = export::build_sheet_from_map(&doc, &resolved, |_| true).map_err(tag)?;
    let source = Path::new(path)
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    write(&image_path, &export::encode_png(&img)?)?;
    // 발광 마스크 — 팔레트에 glow 가 있으면 `<그림>.emissive.png` 를 옆에
    let emissive_ref = if !doc.palette.glow().is_empty() {
        let glow =
            export::build_sheet_from_map(&doc, &resolved, |k| doc.palette.is_glow(k)).map_err(tag)?;
        let glow_path = export::emissive_path(&image_path);
        write(&glow_path, &export::encode_png(&glow)?)?;
        println!("{}", glow_path.display());
        Some(export::relative(
            &glow_path,
            sheet_path.parent().unwrap_or(Path::new("")),
        ))
    } else {
        None
    };
    write(
        &sheet_path,
        export::sheet_ron(
            &doc,
            sheet_def,
            &image_ref,
            emissive_ref.as_deref(),
            &source,
        )
        .as_bytes(),
    )?;
    println!("{} ({}x{})", image_path.display(), img.width, img.height);
    println!("{}", sheet_path.display());
    Ok(())
}

fn cmd_analyze(a: &Args) -> Result<()> {
    let png = a.pos(0, "PNG 파일")?;
    let bytes = std::fs::read(png).map_err(|e| Error::new(format!("{png}: {e}")))?;
    let img = export::decode_png(&bytes).map_err(|e| Error::new(format!("{png}: {e}")))?;
    let crop = match a.flag(&["--crop"]) {
        Some(c) => {
            let v: Vec<u32> = c.split(',').filter_map(|s| s.trim().parse().ok()).collect();
            match v.as_slice() {
                [x, y, w, h] => Some((*x, *y, *w, *h)),
                _ => return Err(Error::new(format!("--crop 은 x,y,w,h: {c}"))),
            }
        }
        None => None,
    };
    let colors = match a.flag(&["--colors"]) {
        Some(n) => n
            .parse()
            .map_err(|_| Error::new(format!("--colors 는 정수: {n}")))?,
        None => 24,
    };
    let result = analyze::analyze(&img, &analyze::Options { crop, colors });
    print!("{}", analyze::format(&result));
    Ok(())
}

fn cmd_profile(a: &Args) -> Result<()> {
    if a.positional.is_empty() {
        return Err(Error::new(format!("원본이나 PNG 가 필요함\n\n{USAGE}")));
    }
    let number = |flag: &str| -> Result<u32> {
        a.flag(&[flag]).map_or(Ok(0), |v| {
            v.parse()
                .map_err(|_| Error::new(format!("{flag} 는 정수: {v}")))
        })
    };
    let downscale = number("--downscale")?;
    let colors = number("--colors")? as usize;
    let mut rows = Vec::new();
    for input in &a.positional {
        if let Some(i) = input.find(".canvas") {
            let (path, rest) = input.split_at(i + ".canvas".len());
            let doc = load(path)?;
            let frame = match rest.strip_prefix(':') {
                Some(f) => f.to_string(),
                None => default_frame(&doc)
                    .ok_or_else(|| Error::new(format!("{path}: 프레임이 없음")))?,
            };
            let bm = Resolver::new(&doc).get(&frame)?;
            let img = export::bitmap_rgba(&bm, &doc.palette);
            rows.push((format!("{path}:{frame}"), profile::measure(&img)));
        } else {
            let (path, crop) = match input.rsplit_once('@') {
                Some((p, c)) => {
                    let v: Vec<u32> = c.split(',').filter_map(|s| s.trim().parse().ok()).collect();
                    match v.as_slice() {
                        [x, y, w, h] => (p, Some((*x, *y, *w, *h))),
                        _ => return Err(Error::new(format!("@ 뒤는 x,y,w,h: {input}"))),
                    }
                }
                None => (input.as_str(), None),
            };
            let bytes = std::fs::read(path).map_err(|e| Error::new(format!("{path}: {e}")))?;
            let img = export::decode_png(&bytes).map_err(|e| Error::new(format!("{path}: {e}")))?;
            let img = profile::prepare(
                &img,
                profile::Prep {
                    crop,
                    downscale,
                    colors,
                },
            );
            rows.push((input.clone(), profile::measure(&img)));
        }
    }
    print!("{}", profile::format(&rows));
    Ok(())
}

/// 대표 프레임 — Idle 의 남쪽(정면) 첫 칸, 없으면 첫 프레임.
fn default_frame(doc: &Document) -> Option<String> {
    let from_sheet = doc.sheet.as_ref().and_then(|s| {
        let clip = s.clips.iter().find(|c| c.state == "Idle")?;
        let row = clip.rows.get(3).or_else(|| clip.rows.first())?;
        row.first().cloned()
    });
    from_sheet.or_else(|| {
        doc.images
            .iter()
            .find(|i| i.kind == ImageKind::Frame)
            .map(|i| i.name.clone())
    })
}

fn cmd_import(a: &Args) -> Result<()> {
    let png = a.pos(0, "PNG 파일")?;
    let out = a
        .flag(&["-o", "--out"])
        .ok_or_else(|| Error::new("-o <원본.canvas> 가 필요함"))?;
    let cell = a
        .flag(&["--cell"])
        .ok_or_else(|| Error::new("--cell WxH 가 필요함"))?;
    let cell = cell
        .split_once('x')
        .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        .ok_or_else(|| Error::new(format!("--cell 은 WxH: {cell}")))?;
    let directions = match a.flag(&["--directions"]) {
        Some(d) => d
            .parse()
            .map_err(|_| Error::new(format!("--directions 는 정수: {d}")))?,
        None => 1,
    };
    let clips = a
        .all("--clip")
        .into_iter()
        .map(ClipSpec::parse)
        .collect::<Result<_>>()?;

    let bytes = std::fs::read(png).map_err(|e| Error::new(format!("{png}: {e}")))?;
    let img = export::decode_png(&bytes).map_err(|e| Error::new(format!("{png}: {e}")))?;
    let text = import::import(
        &img,
        &import::Options {
            cell,
            directions,
            clips,
            source: png.to_owned(),
        },
    )?;
    // 만든 원본이 바로 읽혀야 한다.
    parse(&text).map_err(|e| Error::new(format!("가져온 원본이 읽히지 않음 (버그): {e}")))?;
    if Path::new(out).exists() {
        return Err(Error::new(format!(
            "{out} 이(가) 이미 있음 — 덮어쓰지 않는다"
        )));
    }
    write(Path::new(out), text.as_bytes())?;
    println!("{out}");
    Ok(())
}

/// `x.model.ron` → `x.glb` (같은 폴더).
fn glb_path_for(src: &Path) -> PathBuf {
    let name = src.file_name().unwrap_or_default().to_string_lossy();
    let stem = name
        .strip_suffix(".model.ron")
        .or_else(|| name.strip_suffix(".ron"))
        .unwrap_or(&name);
    src.with_file_name(format!("{stem}.glb"))
}

fn cmd_model(a: &Args) -> Result<()> {
    let srcs: Vec<&str> = a.positional.iter().map(String::as_str).collect();
    if srcs.is_empty() {
        return Err(Error::new("원본(.model.ron)을 하나 이상 적는다"));
    }
    let out_flag = a.flag(&["-o", "--out"]);
    if out_flag.is_some() && srcs.len() > 1 {
        return Err(Error::new("-o 는 원본이 하나일 때만"));
    }
    for src in srcs {
        let text = std::fs::read_to_string(src).map_err(|e| Error::new(format!("{src}: {e}")))?;
        if a.has("--anchors") {
            let list = worldcanvas::mesh3d::anchors(&text).map_err(|e| Error::new(format!("{src}:{e}")))?;
            if list.is_empty() {
                println!("{src}: Torso 부품이 없음");
            }
            for (name, p) in list {
                println!("{name:<24} ({:.3}, {:.3}, {:.3})", p[0], p[1], p[2]);
            }
            continue;
        }
        let dir = Path::new(src).parent().unwrap_or(Path::new("."));
        let built = worldcanvas::mesh3d::build_at(&text, dir)
            .map_err(|e| Error::new(format!("{src}:{e}")))?;
        let out = out_flag.map_or_else(|| glb_path_for(Path::new(src)), PathBuf::from);
        write(&out, &built.glb)?;
        println!(
            "{} — 삼각형 {} · 뼈 {} · 표정 {} · 애니메이션 {} · {} 바이트",
            out.display(),
            built.triangles,
            built.bones,
            built.expressions,
            built.animations,
            built.glb.len()
        );
    }
    Ok(())
}

/// 블렌더 실행 파일 — `WORLDCANVAS_BLENDER`, PATH, 흔한 설치 위치 순.
fn find_blender() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("WORLDCANVAS_BLENDER") {
        return Some(PathBuf::from(p));
    }
    let exe = if cfg!(windows) { "blender.exe" } else { "blender" };
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let p = dir.join(exe);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let roots = [
        "C:/Program Files/Blender Foundation",
        "/Applications/Blender.app/Contents/MacOS",
        "/usr/bin",
        "/snap/bin",
    ];
    let mut found: Vec<PathBuf> = roots
        .iter()
        .flat_map(|r| {
            let r = Path::new(r);
            let direct = std::iter::once(r.join(exe));
            let versions = std::fs::read_dir(r)
                .into_iter()
                .flatten()
                .flatten()
                .map(move |e| e.path().join(exe));
            direct.chain(versions)
        })
        .filter(|p| p.is_file())
        .collect();
    // 이름순 마지막 = 대개 최신 버전.
    found.sort();
    found.pop()
}

fn cmd_blender(a: &Args) -> Result<()> {
    let script = a.pos(0, "블렌더 스크립트(.py)")?;
    let out = a.flag(&["-o", "--out"]).map_or_else(
        || Path::new(script).with_extension("glb"),
        PathBuf::from,
    );
    let blender = find_blender().ok_or_else(|| {
        Error::new("블렌더를 찾지 못함 — 설치하거나 WORLDCANVAS_BLENDER=블렌더 실행 파일 경로 로 지정")
    })?;
    if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| Error::new(format!("{}: {e}", dir.display())))?;
    }
    let out_abs = std::path::absolute(&out).unwrap_or_else(|_| out.clone());
    let status = std::process::Command::new(&blender)
        .args(["--background", "--factory-startup", "--python-exit-code", "1", "--python"])
        .arg(script)
        .arg("--")
        .arg(&out_abs)
        .status()
        .map_err(|e| Error::new(format!("{} 실행 실패: {e}", blender.display())))?;
    if !status.success() {
        return Err(Error::new(format!("블렌더 스크립트 실패 ({status})")));
    }
    if !out_abs.is_file() {
        return Err(Error::new(format!(
            "스크립트가 {} 를 만들지 않음 — '--' 뒤 첫 인자로 내보냈는지 확인",
            out_abs.display()
        )));
    }
    println!("{}", out.display());
    Ok(())
}
