//! 이미지 생성기 — 사용자가 정한 명령을 실행해 레퍼런스 그림을 만든다.
//!
//! 특정 생성 서비스를 코드에 넣지 않는다. `WORLDCANVAS_IMAGEGEN_CMD` 에 아무 명령이나 적으면
//! (생성 서비스 CLI, 직접 만든 스크립트 등) 그것을 셸로 돌린다. API 키는 그 명령이 환경 변수에서 읽는다 —
//! 뷰어는 키를 받지도, 디스크에 쓰지도 않는다.
//!
//! 명령에 넘기는 것 (자리표시자 또는 환경 변수, 둘 다):
//!
//! | 자리표시자 | 환경 변수 | 뜻 |
//! |---|---|---|
//! | `{prompt_file}` | `WC_PROMPT_FILE` | 프롬프트가 든 UTF-8 텍스트 파일 |
//! | — | `WC_PROMPT` | 프롬프트 본문 |
//! | `{out}` | `WC_OUT` | 결과를 써야 할 PNG 경로 |
//! | `{input}` | `WC_INPUT` | 참고 그림 PNG (없으면 빈 문자열) |
//!
//! 명령이 0 으로 끝나고 `{out}` 에 읽을 수 있는 그림이 있으면 성공이다. 결과는 `reference/generated/` 에 쌓이고
//! 바로 레퍼런스 겹쳐 보기 대상으로 잡힌다.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// 8방향 캐릭터 시트 양식 — 레퍼런스 겹쳐 보기가 칸을 찾을 수 있게 맞춘다.
pub const SHEET_TEMPLATE: &str = "8-direction isometric idle character reference sheet, isometric 30° elevation, \
orthographic, plain white background, same character in 8 views laid out in 2 rows × 4 columns: \
top row S (front), SE, E, NE; bottom row N (back), NW, W, SW. Full body, feet on the same ground line, \
consistent proportions in every view, anime cel shading, clean outlines. Character: ";

/// 설정된 명령.
pub fn command() -> Option<String> {
    std::env::var("WORLDCANVAS_IMAGEGEN_CMD")
        .ok()
        .filter(|c| !c.trim().is_empty())
}

/// 실행 중인 생성.
pub struct Job {
    rx: Receiver<Result<PathBuf, String>>,
    stop: Arc<Mutex<bool>>,
    pub started: Instant,
    pub out: PathBuf,
}

impl std::fmt::Debug for Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Job").field("out", &self.out).finish()
    }
}

impl Job {
    /// 끝났으면 결과.
    pub fn poll(&self) -> Option<Result<PathBuf, String>> {
        self.rx.try_recv().ok()
    }

    pub fn stop(&self) {
        if let Ok(mut s) = self.stop.lock() {
            *s = true;
        }
    }
}

/// 프롬프트 첫 단어들로 파일 이름 조각 (영문·숫자만, 없으면 "image").
fn slug(prompt: &str) -> String {
    let s: String = prompt
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect();
    let s: Vec<&str> = s.split('-').filter(|w| !w.is_empty()).take(5).collect();
    if s.is_empty() { "image".to_owned() } else { s.join("-") }
}

/// 생성 결과 경로 — `reference/generated/<시각>-<조각>.png`.
pub fn out_path(ref_root: &Path, prompt: &str) -> PathBuf {
    let stamp = crate::history::now();
    ref_root
        .join("generated")
        .join(format!("{stamp}-{}.png", slug(prompt)))
}

/// 명령을 백그라운드에서 돌린다.
pub fn start(cmd: &str, workdir: &Path, prompt: &str, input: Option<&Path>, out: &Path) -> Result<Job, String> {
    let gen_dir = workdir.join(".session").join("imagegen");
    std::fs::create_dir_all(&gen_dir).map_err(|e| e.to_string())?;
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let stamp = crate::history::now();
    let prompt_file = gen_dir.join(format!("{stamp}.prompt.txt"));
    std::fs::write(&prompt_file, prompt).map_err(|e| e.to_string())?;
    let show = |p: &Path| p.display().to_string();
    let input_s = input.map(show).unwrap_or_default();
    let line = cmd
        .replace("{prompt_file}", &show(&prompt_file))
        .replace("{out}", &show(out))
        .replace("{input}", &input_s);
    let mut c = crate::agent::shell(&line);
    c.current_dir(workdir)
        .env("WC_PROMPT_FILE", &prompt_file)
        .env("WC_PROMPT", prompt)
        .env("WC_OUT", out)
        .env("WC_INPUT", &input_s)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = c.spawn().map_err(|e| format!("실행 실패 — {e}"))?;
    let (tx, rx) = channel();
    let stop = Arc::new(Mutex::new(false));
    let stop2 = stop.clone();
    let out2 = out.to_owned();
    // 출력은 따로 읽어야 파이프가 막히지 않는다.
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    let out_t = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(o) = stdout.as_mut() {
            let _ = o.read_to_string(&mut s);
        }
        s
    });
    let err_t = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(e) = stderr.as_mut() {
            let _ = e.read_to_string(&mut s);
        }
        s
    });
    std::thread::spawn(move || {
        let status = loop {
            if stop2.lock().is_ok_and(|s| *s) {
                let _ = child.kill();
                let _ = child.wait();
                let _ = tx.send(Err("중지함".to_owned()));
                return;
            }
            match child.try_wait() {
                Ok(Some(s)) => break s,
                Ok(None) => std::thread::sleep(std::time::Duration::from_millis(150)),
                Err(e) => {
                    let _ = tx.send(Err(e.to_string()));
                    return;
                }
            }
        };
        let log = format!(
            "{}{}",
            out_t.join().unwrap_or_default(),
            err_t.join().unwrap_or_default()
        );
        let tail: String = {
            let lines: Vec<&str> = log.lines().filter(|l| !l.trim().is_empty()).collect();
            lines[lines.len().saturating_sub(6)..].join("\n")
        };
        let result = if !status.success() {
            Err(format!("명령이 실패로 끝남 ({status})\n{tail}"))
        } else if image::open(&out2).is_err() {
            Err(format!("결과 그림이 없거나 읽을 수 없음 — {}\n{tail}", out2.display()))
        } else {
            Ok(out2)
        };
        let _ = tx.send(result);
    });
    Ok(Job {
        rx,
        stop,
        started: Instant::now(),
        out: out.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_keeps_ascii_words() {
        assert_eq!(slug("Hoodie bunny girl, black & red!"), "hoodie-bunny-girl-black-red");
        assert_eq!(slug("후디 소녀"), "image");
    }

    #[test]
    fn runs_command_with_placeholders_and_checks_output() {
        let dir = std::env::temp_dir().join(format!("wc_imagegen_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // 아주 작은 PNG 를 미리 만들어 두고, 명령은 그것을 {out} 으로 복사한다.
        let src = dir.join("src.png");
        image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]))
            .save(&src)
            .unwrap();
        let out = dir.join("gen").join("out.png");
        let cmd = if cfg!(windows) {
            format!("copy /Y \"{}\" \"{{out}}\" >NUL", src.display())
        } else {
            format!("cp '{}' '{{out}}'", src.display())
        };
        let job = start(&cmd, &dir, "test prompt", None, &out).unwrap();
        let r = loop {
            if let Some(r) = job.poll() {
                break r;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        };
        assert_eq!(r.unwrap(), out);
        // 그림을 만들지 않는 명령은 실패로 알린다.
        let bad_out = dir.join("gen").join("none.png");
        let job = start("echo nothing", &dir, "x", None, &bad_out).unwrap();
        let r = loop {
            if let Some(r) = job.poll() {
                break r;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        };
        assert!(r.is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
