//! 변경 기록 — `.model.ron` 이 바뀔 때마다 버전을 남긴다.
//!
//! `.session/history/<모델 파일 이름>/` 아래:
//! - `v0007.model.ron` — 그 버전 원본 그대로
//! - `v0007.png` — 뷰어가 찍은 썸네일 (뷰어에서 본 버전만)
//! - `log.jsonl` — 버전마다 한 줄: 시각, 내용 해시, 실루엣 점수, 직전 프롬프트, 출처
//! - `ref.txt` — 이 모델을 비교하는 레퍼런스 그림 경로
//!
//! 같은 내용이 연달아 오면(해시가 같으면) 새 버전을 만들지 않는다. 뷰어와 `--ref-score` 가 같은 기록을 쓴다.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// 버전 하나.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    pub v: u32,
    /// UNIX 초.
    pub time: u64,
    /// 원본 내용 해시 (16진수).
    pub hash: String,
    /// 방향별 실루엣 일치 (0..1) — 채점 전이면 비어 있다.
    #[serde(default)]
    pub scores: Vec<(String, f32)>,
    /// 채점에 쓴 레퍼런스.
    #[serde(default)]
    pub reference: Option<String>,
    /// 이 버전을 만든 요청 — 직전 기록 이후 대화창에 보낸 마지막 프롬프트.
    #[serde(default)]
    pub prompt: String,
    /// "뷰어" · "ref-score" · "되돌림 v3" 등.
    #[serde(default)]
    pub source: String,
}

impl Entry {
    /// 평균 실루엣 일치.
    pub fn average(&self) -> Option<f32> {
        (!self.scores.is_empty())
            .then(|| self.scores.iter().map(|(_, s)| s).sum::<f32>() / self.scores.len() as f32)
    }
}

/// 모델 하나의 기록 폴더.
pub fn dir_for(workdir: &Path, model: &Path) -> PathBuf {
    let name = model
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    workdir.join(".session").join("history").join(name)
}

pub fn snapshot_path(dir: &Path, v: u32) -> PathBuf {
    dir.join(format!("v{v:04}.model.ron"))
}

pub fn thumb_path(dir: &Path, v: u32) -> PathBuf {
    dir.join(format!("v{v:04}.png"))
}

/// FNV-1a 64 — 같은 내용인지만 가린다.
pub fn hash(text: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

pub fn load(dir: &Path) -> Vec<Entry> {
    std::fs::read_to_string(dir.join("log.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

fn save(dir: &Path, entries: &[Entry]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut out = String::new();
    for e in entries {
        out.push_str(&serde_json::to_string(e).map_err(std::io::Error::other)?);
        out.push('\n');
    }
    std::fs::write(dir.join("log.jsonl"), out)
}

/// 레퍼런스 경로 (`ref.txt`).
pub fn reference(dir: &Path) -> Option<String> {
    std::fs::read_to_string(dir.join("ref.txt"))
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

pub fn set_reference(dir: &Path, path: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join("ref.txt"), path)
}

/// 원본이 마지막 버전과 다르면 새 버전을 남긴다. 새로 만들었으면 그 항목을 돌려준다.
pub fn record(dir: &Path, text: &str, prompt: &str, source: &str) -> std::io::Result<Option<Entry>> {
    let mut entries = load(dir);
    let h = hash(text);
    if entries.last().is_some_and(|e| e.hash == h) {
        return Ok(None);
    }
    std::fs::create_dir_all(dir)?;
    let v = entries.last().map_or(1, |e| e.v + 1);
    std::fs::write(snapshot_path(dir, v), text)?;
    let e = Entry {
        v,
        time: now(),
        hash: h,
        scores: Vec::new(),
        reference: None,
        prompt: prompt.to_owned(),
        source: source.to_owned(),
    };
    entries.push(e.clone());
    save(dir, &entries)?;
    Ok(Some(e))
}

/// 내용 해시가 같은 마지막 버전에 점수를 단다 (점수만 새로 계산한 경우도 여기로).
/// 다른 레퍼런스로 매긴 점수는 `replace` 일 때만 덮어쓴다 — 레퍼런스가 다르면 점수끼리 비교할 수 없다.
pub fn set_scores(
    dir: &Path,
    hash_of: &str,
    reference: &str,
    scores: Vec<(String, f32)>,
    replace: bool,
) -> std::io::Result<Option<u32>> {
    let mut entries = load(dir);
    let Some(e) = entries.iter_mut().rev().find(|e| e.hash == hash_of) else {
        return Ok(None);
    };
    if !replace && e.reference.as_deref().is_some_and(|r| r != reference) && !e.scores.is_empty() {
        return Ok(None);
    }
    e.scores = scores;
    e.reference = Some(reference.to_owned());
    let v = e.v;
    save(dir, &entries)?;
    Ok(Some(v))
}

/// `v` 버전 원본을 `model` 파일에 다시 쓴다. 지금 내용은 이미 기록에 있으니 잃지 않는다
/// (다음에 읽힐 때 "되돌림 vN" 새 버전으로 남는다).
pub fn restore(dir: &Path, v: u32, model: &Path) -> std::io::Result<()> {
    let text = std::fs::read_to_string(snapshot_path(dir, v))?;
    std::fs::write(model, text)
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// "방금" · "5분 전" · "3시간 전" · "2일 전".
pub fn ago(time: u64, now: u64) -> String {
    let d = now.saturating_sub(time);
    match d {
        0..60 => "방금".to_owned(),
        60..3600 => format!("{}분 전", d / 60),
        3600..86400 => format!("{}시간 전", d / 3600),
        _ => format!("{}일 전", d / 86400),
    }
}

/// 표 한 줄 요약 — `v7 · 5분 전 · 79.8% (−1.6) · 뷰어 · 프롬프트 첫 줄`.
pub fn line(e: &Entry, prev: Option<&Entry>, now: u64) -> String {
    let mut s = format!("v{} · {}", e.v, ago(e.time, now));
    match e.average() {
        Some(a) => {
            s.push_str(&format!(" · {:.1}%", a * 100.0));
            if let Some(p) = prev.and_then(Entry::average) {
                let d = (a - p) * 100.0;
                s.push_str(&format!(" ({}{:.1})", if d >= 0.0 { "+" } else { "−" }, d.abs()));
            }
        }
        None => s.push_str(" · 점수 없음"),
    }
    if !e.source.is_empty() {
        s.push_str(&format!(" · {}", e.source));
    }
    if let Some(first) = e.prompt.lines().find(|l| !l.trim().is_empty()) {
        let short: String = first.chars().take(60).collect();
        s.push_str(&format!(" · {short}"));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_versions_dedupes_and_scores() {
        let dir = std::env::temp_dir().join(format!("wc_history_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let a = record(&dir, "Model(a)", "처음", "뷰어").unwrap().unwrap();
        assert_eq!(a.v, 1);
        // 같은 내용은 새 버전이 아니다.
        assert!(record(&dir, "Model(a)", "", "ref-score").unwrap().is_none());
        let b = record(&dir, "Model(b)", "팔을 길게", "뷰어").unwrap().unwrap();
        assert_eq!(b.v, 2);
        assert_eq!(std::fs::read_to_string(snapshot_path(&dir, 1)).unwrap(), "Model(a)");
        let v = set_scores(&dir, &b.hash, "ref.webp", vec![("S".into(), 0.8), ("N".into(), 0.6)], false)
            .unwrap();
        // 다른 레퍼런스 점수는 덮어쓰지 않는다 (명시적으로 바꿀 때만).
        assert_eq!(set_scores(&dir, &b.hash, "other.png", vec![("S".into(), 0.1)], false).unwrap(), None);
        assert_eq!(v, Some(2));
        let all = load(&dir);
        assert_eq!(all.len(), 2);
        assert!((all[1].average().unwrap() - 0.7).abs() < 1e-6);
        assert!(line(&all[1], Some(&all[0]), all[1].time).contains("70.0%"));
        // 되돌리기 — 파일 내용이 그 버전으로, 다시 기록하면(예전과 같은 해시라도 마지막과 다르면) 새 버전.
        let model = dir.join("m.model.ron");
        std::fs::write(&model, "Model(b)").unwrap();
        restore(&dir, 1, &model).unwrap();
        let back = std::fs::read_to_string(&model).unwrap();
        assert_eq!(back, "Model(a)");
        assert_eq!(record(&dir, &back, "", "되돌림 v1").unwrap().unwrap().v, 3);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
