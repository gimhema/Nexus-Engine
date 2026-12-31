//! 빌드 스크립트 — Windows(MSVC) 실행 파일에 아이콘을 넣는다 (그림은 `src/icon_art.rs`).
//! Windows SDK 의 `rc.exe` 를 쓰고, 못 찾으면 경고만 내고 아이콘 없이 빌드한다.

use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "src/icon_art.rs"]
mod icon_art;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/icon_art.rs");
    println!("cargo:rerun-if-changed={ART}");
    let var = |name: &str| std::env::var(name).unwrap_or_default();
    let out = PathBuf::from(var("OUT_DIR"));
    let art = own_art();
    std::fs::write(out.join("icon_64.rgba"), icon(art.as_deref(), 64)).expect("창 아이콘 쓰기");
    if var("CARGO_CFG_TARGET_OS") != "windows" || var("CARGO_CFG_TARGET_ENV") != "msvc" {
        return;
    }
    let Some(rc) = find_rc() else {
        println!("cargo:warning=rc.exe(Windows SDK)를 찾지 못해 실행 파일 아이콘 없이 빌드합니다");
        return;
    };
    let (ico, script, res) = (out.join("app.ico"), out.join("app.rc"), out.join("app.res"));
    std::fs::write(&ico, ico_bytes(art.as_deref())).expect("아이콘 쓰기");
    // 리소스 스크립트의 경로는 '/' 로 — '\' 는 이스케이프로 읽힌다
    let path = ico.display().to_string().replace('\\', "/");
    std::fs::write(&script, format!("1 ICON \"{path}\"\n")).expect("리소스 스크립트 쓰기");
    let ok = Command::new(rc)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res)
        .arg(&script)
        .status()
        .is_ok_and(|s| s.success());
    if ok {
        println!("cargo:rustc-link-arg-bins={}", res.display());
    } else {
        println!("cargo:warning=rc.exe 가 실패해 실행 파일 아이콘 없이 빌드합니다");
    }
}

/// 디자이너의 아이콘 — 256 × 256, 8비트 RGBA.
const ART: &str = "ui/app_icon.png";
const ART_SIZE: u32 = 256;

/// 있으면 그 픽셀. 규격이 다르면 알리고 임시 그림을 쓴다.
fn own_art() -> Option<Vec<u8>> {
    let file = std::fs::File::open(ART).ok()?;
    let mut reader = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut pixels).ok()?;
    let fits = (info.width, info.height) == (ART_SIZE, ART_SIZE)
        && info.color_type == png::ColorType::Rgba
        && info.bit_depth == png::BitDepth::Eight;
    if !fits {
        println!("cargo:warning={ART} 는 256 × 256, 8비트 RGBA 여야 합니다 — 임시 아이콘을 씁니다");
        return None;
    }
    pixels.truncate(info.buffer_size());
    Some(pixels)
}

/// 한 변 `size` 인 아이콘.
fn icon(art: Option<&[u8]>, size: u32) -> Vec<u8> {
    match art {
        Some(art) => shrink(art, size),
        None => icon_art::rgba(size),
    }
}

/// 덮는 칸의 평균으로 줄인다. 투명한 픽셀의 색은 섞지 않는다.
fn shrink(art: &[u8], size: u32) -> Vec<u8> {
    let edge = |i: u32| i * ART_SIZE / size;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (mut sum, mut n) = ([0u32; 4], 0);
            for v in edge(y)..edge(y + 1) {
                for u in edge(x)..edge(x + 1) {
                    let p = &art[((v * ART_SIZE + u) * 4) as usize..][..4];
                    let a = u32::from(p[3]);
                    for k in 0..3 {
                        sum[k] += u32::from(p[k]) * a;
                    }
                    sum[3] += a;
                    n += 1;
                }
            }
            let a = sum[3].max(1);
            out.extend([sum[0] / a, sum[1] / a, sum[2] / a, sum[3] / n].map(|c| c as u8));
        }
    }
    out
}

/// `.ico` — PNG 항목 넷.
fn ico_bytes(art: Option<&[u8]>) -> Vec<u8> {
    let sizes = [16u32, 32, 48, 256];
    let pngs = sizes.map(|s| encode(s, &icon(art, s)));
    let mut out = vec![0, 0, 1, 0]; // 예약 · 종류 1 = 아이콘
    out.extend((sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (s, png) in sizes.iter().zip(&pngs) {
        let side = u8::try_from(*s).unwrap_or(0); // 0 = 256
        out.extend([side, side, 0, 0, 1, 0, 32, 0]); // 색 평면 1 · 32비트
        out.extend((png.len() as u32).to_le_bytes());
        out.extend(offset.to_le_bytes());
        offset += png.len() as u32;
    }
    out.extend(pngs.concat());
    out
}

fn encode(size: u32, rgba: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut enc = png::Encoder::new(&mut bytes, size, size);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().expect("PNG 머리");
    w.write_image_data(rgba).expect("PNG 그림");
    w.finish().expect("PNG 끝");
    bytes
}

/// `rc.exe` — PATH, 없으면 Windows SDK 설치 폴더의 가장 새 버전.
fn find_rc() -> Option<PathBuf> {
    let on_path = std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|d| d.join("rc.exe"))
            .find(|p| p.is_file())
    });
    on_path.or_else(|| {
        std::fs::read_dir(Path::new("C:/Program Files (x86)/Windows Kits/10/bin"))
            .ok()?
            .flatten()
            .map(|e| e.path().join("x64").join("rc.exe"))
            .filter(|p| p.is_file())
            .max()
    })
}
