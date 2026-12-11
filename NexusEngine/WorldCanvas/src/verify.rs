//! 원본과 결과물 대조 — `.canvas` 를 다시 그려 `output` 이 가리키는 PNG 와 같은지 본다 (`worldcanvas verify`).
//!
//! 원본만 고치고 `build` 를 잊으면 에디터는 옛 그림을 보여 준다. 반대로 PNG 를 다른 툴로 고치면 원본이 낡는다.
//! 어느 쪽이든 여기서 잡는다. 결과물은 생성물이라 버전 추적을 하지 않으므로 **원본이 정답**이다.
//!
//! 예전에는 엔진 시험(`tests/assets_in_sync.rs`)이 `sprites/` 를 직접 훑었다 — 그러면 엔진 시험이 특정 게임의
//! 그림에 묶인다. 이제 검사 로직은 엔진에 하나만 두고, **무엇을 검사할지는 쓰는 쪽(프로젝트)이 정한다.**
//!
//! - 시트·아틀라스·월드 타일셋 원본 모두 본다. 시트는 발광 마스크(`<그림>.emissive.png`)까지.
//! - 알파 0 픽셀은 RGB 와 무관하게 같은 투명으로 본다(편집기마다 투명 픽셀의 RGB 를 다르게 쓴다).
//! - `output` 블록이 없는 원본(조각·시험 샘플)은 건너뛴다.
//! - 결과물 경로는 `build` 와 같이 원본 파일 기준이다.

use std::path::{Path, PathBuf};

use crate::export::{self, Rgba8};
use crate::parse::parse_file;
use crate::world;

/// 대조 결과.
#[derive(Debug, Default)]
pub struct Report {
    /// 결과물과 대조한 원본 수.
    pub checked: usize,
    /// `output` 이 없어 건너뛴 원본.
    pub skipped: Vec<PathBuf>,
    /// 어긋난 원본과 이유 — 비어 있으면 통과.
    pub mismatches: Vec<(PathBuf, String)>,
}

impl Report {
    pub fn ok(&self) -> bool {
        self.mismatches.is_empty()
    }
}

/// 경로들을 대조한다 — 폴더면 그 안의 `*.canvas`(하위 폴더는 보지 않는다), 파일이면 그 원본.
/// 이름 순으로 본다(실행마다 같은 순서).
pub fn verify(paths: &[PathBuf]) -> Report {
    let mut report = Report::default();
    for path in paths {
        if path.is_dir() {
            let mut sources: Vec<PathBuf> = match std::fs::read_dir(path) {
                Ok(entries) => entries
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|e| e == "canvas"))
                    .collect(),
                Err(e) => {
                    report
                        .mismatches
                        .push((path.clone(), format!("폴더를 읽을 수 없음 — {e}")));
                    continue;
                }
            };
            sources.sort();
            for source in sources {
                verify_one(&source, &mut report);
            }
        } else {
            verify_one(path, &mut report);
        }
    }
    report
}

fn verify_one(source: &Path, report: &mut Report) {
    match check(source) {
        Ok(true) => report.checked += 1,
        Ok(false) => report.skipped.push(source.to_path_buf()),
        Err(reason) => report.mismatches.push((source.to_path_buf(), reason)),
    }
}

/// 원본 하나 — `Ok(false)` 면 결과물이 없는 원본(건너뜀).
fn check(source: &Path) -> Result<bool, String> {
    let doc = parse_file(source).map_err(|e| e.to_string())?;
    let Some(output) = &doc.output else {
        return Ok(false);
    };
    let dir = source.parent().unwrap_or(Path::new(""));
    let built = if doc.tiles.is_some() {
        world::build_tileset(&doc)
    } else if let Some(atlas) = &doc.atlas {
        export::build_atlas(&doc, atlas).map(|(img, _)| img)
    } else {
        export::build_image(&doc)
    }
    .map_err(|e| e.to_string())?;
    let image = dir.join(&output.image);
    compare(&built, &image)?;
    // 발광 마스크 (팔레트 glow) — 시트 그림 옆 `<그림>.emissive.png`.
    if doc.tiles.is_none()
        && doc.atlas.is_none()
        && let Some(glow) = export::build_emissive(&doc).map_err(|e| e.to_string())?
    {
        compare(&glow, &export::emissive_path(&image))?;
    }
    Ok(true)
}

/// 다시 그린 그림과 디스크의 결과물이 같은가.
fn compare(built: &Rgba8, file: &Path) -> Result<(), String> {
    let bytes = std::fs::read(file).map_err(|e| {
        format!(
            "결과물을 읽을 수 없음 ({}) — {e}. `worldcanvas build` 를 돌릴 것",
            file.display()
        )
    })?;
    let shipped = export::decode_png(&bytes).map_err(|e| format!("{}: {e}", file.display()))?;
    if (built.width, built.height) != (shipped.width, shipped.height) {
        return Err(format!(
            "{}: 크기가 다름 — 원본 {}x{}, 결과물 {}x{}. `worldcanvas build` 를 다시 돌릴 것",
            file.display(),
            built.width,
            built.height,
            shipped.width,
            shipped.height
        ));
    }
    let (a, b) = (normalized(&built.data), normalized(&shipped.data));
    if let Some(i) = a.iter().zip(&b).position(|(x, y)| x != y) {
        let (x, y) = (i as u32 % built.width, i as u32 / built.width);
        return Err(format!(
            "{}: ({x}, {y}) 픽셀이 다름 — 원본 {:?}, 결과물 {:?}. `worldcanvas build` 를 다시 돌릴 것",
            file.display(),
            a[i],
            b[i]
        ));
    }
    Ok(())
}

/// 알파 0 픽셀은 모두 같은 투명으로.
fn normalized(data: &[u8]) -> Vec<[u8; 4]> {
    data.chunks_exact(4)
        .map(|p| {
            if p[3] == 0 {
                [0; 4]
            } else {
                [p[0], p[1], p[2], p[3]]
            }
        })
        .collect()
}
