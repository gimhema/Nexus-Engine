//! `sounds/` 폴더 — 원본·녹음·내보내기.
//!
//! ```text
//! sounds/
//!   weapons/ combat/ …   <이름>.sound.ron   원본
//!   templates/           새 소리의 출발점 (내보내지 않는다)
//!   samples/             녹음 파일 (.wav)
//!   backup/              내보내기로 덮기 전의 게임 소리
//! ```

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::spec::{Sound, Source};
use crate::synth::{Clip, render};
use crate::wav;

pub const TEMPLATES: &str = "templates";
const SAMPLES: &str = "samples";
const BACKUP: &str = "backup";
const EXT: &str = ".sound.ron";
/// 변주의 가장 큰 번호.
const MAX_VARIANTS: u32 = 8;

/// 읽어 둔 녹음 파일들.
#[derive(Clone, Debug, Default)]
pub struct Samples(BTreeMap<String, Clip>);

impl Samples {
    #[must_use]
    pub fn get(&self, file: &str) -> Option<&Clip> {
        self.0.get(file)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }
}

/// 원본 폴더 하나.
#[derive(Clone, Debug, Default)]
pub struct Library {
    pub dir: PathBuf,
    /// 이름 → 원본. 템플릿은 [`Library::templates`] 에.
    pub sounds: BTreeMap<String, Sound>,
    pub templates: BTreeMap<String, Sound>,
    pub samples: Samples,
    /// 읽지 못한 파일들.
    pub errors: Vec<String>,
}

/// `이름_02` 처럼 변주로 읽히는 이름인가.
#[must_use]
pub fn is_variant_name(name: &str) -> bool {
    name.len() > 3 && (2..=MAX_VARIANTS).any(|n| name.ends_with(&format!("_{n:02}")))
}

/// 변주의 파일 이름 (확장자 없이). 첫 변주는 이름 그대로.
#[must_use]
pub fn variant_name(name: &str, variant: u32) -> String {
    if variant == 0 {
        name.to_owned()
    } else {
        format!("{name}_{:02}", variant + 1)
    }
}

fn files(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    for path in read.flatten().map(|e| e.path()) {
        if path.is_dir() {
            if depth > 0 {
                files(&path, depth - 1, out);
            }
        } else {
            out.push(path);
        }
    }
    out.sort();
}

impl Library {
    /// 폴더를 읽는다. 잘못된 파일은 건너뛰고 [`Library::errors`] 에 적는다.
    #[must_use]
    pub fn open(dir: &Path) -> Self {
        let mut lib = Self {
            dir: dir.to_path_buf(),
            ..Self::default()
        };
        let mut paths = Vec::new();
        files(&dir.join(SAMPLES), 3, &mut paths);
        for path in paths {
            let name = path
                .strip_prefix(dir.join(SAMPLES))
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            if !name.to_ascii_lowercase().ends_with(".wav") {
                continue;
            }
            match read_clip(&path) {
                Ok(clip) => {
                    lib.samples.0.insert(name, clip);
                }
                Err(e) => lib.errors.push(e),
            }
        }
        let mut paths = Vec::new();
        files(dir, 1, &mut paths);
        for path in paths {
            let Some(stem) = path
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_suffix(EXT))
            else {
                continue;
            };
            let parent = path
                .parent()
                .and_then(Path::file_name)
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            match read_sound(&path) {
                Ok(s) if s.name != stem => lib.errors.push(format!(
                    "{}: 안의 이름 「{}」 이 파일 이름과 다릅니다",
                    path.display(),
                    s.name
                )),
                Ok(s) if parent == TEMPLATES => {
                    lib.templates.insert(s.name.clone(), s);
                }
                Ok(s) if parent != s.folder => lib.errors.push(format!(
                    "{}: 안의 폴더 「{}」 가 실제 폴더와 다릅니다",
                    path.display(),
                    s.folder
                )),
                Ok(s) => {
                    lib.sounds.insert(s.name.clone(), s);
                }
                Err(e) => lib.errors.push(e),
            }
        }
        lib
    }

    /// 폴더 안 원본·녹음의 가장 늦은 수정 시각 — 밖에서 바뀌었는지 보는 데 쓴다.
    #[must_use]
    pub fn stamp(dir: &Path) -> Option<std::time::SystemTime> {
        let mut paths = Vec::new();
        files(dir, 1, &mut paths);
        files(&dir.join(SAMPLES), 3, &mut paths);
        paths
            .iter()
            .filter(|p| {
                let name = p.to_string_lossy();
                name.ends_with(EXT) || (name.contains(SAMPLES) && name.ends_with(".wav"))
            })
            .filter_map(|p| p.metadata().ok()?.modified().ok())
            .max()
    }

    #[must_use]
    pub fn path_of(&self, sound: &Sound) -> PathBuf {
        self.dir
            .join(&sound.folder)
            .join(format!("{}{EXT}", sound.name))
    }

    /// 원본을 파일로 적는다.
    ///
    /// # Errors
    /// 이름이 잘못됐거나 쓰지 못하면.
    pub fn save(&mut self, sound: &Sound) -> Result<PathBuf, String> {
        reject_bad_names(sound)?;
        let path = self.path_of(sound);
        write(&path, sound.to_text()?.as_bytes())?;
        self.sounds.insert(sound.name.clone(), sound.clone());
        Ok(path)
    }

    /// 게임 폴더(`assets/audio`)로 내보낸다. 처음 덮는 게임 소리는 `backup/` 에 남긴다.
    /// 돌려주는 것은 쓴 파일 수.
    ///
    /// # Errors
    /// 소리를 만들 수 없거나 쓰지 못하면. 만들기는 모두 끝낸 뒤 쓴다 — 반만 바뀌지 않는다.
    pub fn export(&self, sound: &Sound, audio: &Path) -> Result<usize, String> {
        reject_bad_names(sound)?;
        let clips = (0..sound.variants)
            .map(|v| render(sound, v, &self.samples).map(|c| wav::encode(&c)))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("{}: {e}", sound.name))?;
        let dir = audio.join("sfx").join(&sound.folder);
        self.back_up(sound, &dir)?;
        for (v, bytes) in clips.iter().enumerate() {
            let name = variant_name(&sound.name, v as u32);
            write(&dir.join(format!("{name}.wav")), bytes)?;
        }
        // 변주를 줄였으면 남은 번호를 치운다 — 두면 게임이 계속 낸다
        for v in sound.variants..MAX_VARIANTS {
            let old = dir.join(format!("{}.wav", variant_name(&sound.name, v)));
            if old.is_file() {
                std::fs::remove_file(&old).map_err(|e| format!("{}: {e}", old.display()))?;
            }
        }
        Ok(clips.len())
    }

    /// 툴이 손대기 전의 파일들을 한 번만 옮겨 둔다.
    fn back_up(&self, sound: &Sound, dir: &Path) -> Result<(), String> {
        if self.backup_path(&sound.name).is_file() {
            return Ok(());
        }
        for v in 0..MAX_VARIANTS {
            let name = variant_name(&sound.name, v);
            let now = dir.join(format!("{name}.wav"));
            if now.is_file() {
                let bytes = std::fs::read(&now).map_err(|e| format!("{}: {e}", now.display()))?;
                write(&self.backup_path(&name), &bytes)?;
            }
        }
        Ok(())
    }

    fn backup_path(&self, name: &str) -> PathBuf {
        self.dir.join(BACKUP).join(format!("{name}.wav"))
    }

    /// 툴이 덮기 전의 게임 소리로 되돌린다. 원본(`.sound.ron`)은 그대로 둔다.
    ///
    /// # Errors
    /// 남겨 둔 소리가 없거나 쓰지 못하면.
    pub fn restore(&self, sound: &Sound, audio: &Path) -> Result<(), String> {
        reject_bad_names(sound)?;
        if !self.backup_path(&sound.name).is_file() {
            return Err(format!("{}: 되돌릴 이전 소리가 없습니다", sound.name));
        }
        let dir = audio.join("sfx").join(&sound.folder);
        for v in 0..MAX_VARIANTS {
            let name = variant_name(&sound.name, v);
            let now = dir.join(format!("{name}.wav"));
            if let Ok(bytes) = std::fs::read(self.backup_path(&name)) {
                write(&now, &bytes)?;
            } else if now.is_file() {
                std::fs::remove_file(&now).map_err(|e| format!("{}: {e}", now.display()))?;
            }
        }
        Ok(())
    }

    /// 견줄 상대 — 툴이 덮기 전의 소리, 없으면 지금 게임에 있는 소리.
    #[must_use]
    pub fn original(&self, sound: &Sound, audio: &Path) -> Option<Clip> {
        read_clip(&self.backup_path(&sound.name))
            .or_else(|_| {
                read_clip(
                    &audio
                        .join("sfx")
                        .join(&sound.folder)
                        .join(format!("{}.wav", sound.name)),
                )
            })
            .ok()
    }

    /// 게임에 있는 파일이 이 원본에서 나온 것과 같은가.
    #[must_use]
    pub fn is_exported(&self, sound: &Sound, audio: &Path) -> bool {
        let dir = audio.join("sfx").join(&sound.folder);
        (0..MAX_VARIANTS).all(|v| {
            let path = dir.join(format!("{}.wav", variant_name(&sound.name, v)));
            if v >= sound.variants {
                return !path.is_file();
            }
            let made = render(sound, v, &self.samples).map(|c| wav::encode(&c));
            made.is_ok_and(|m| std::fs::read(&path).is_ok_and(|f| f == m))
        })
    }

    /// 원본이 쓰는 녹음 파일 가운데 없는 것.
    #[must_use]
    pub fn missing_samples(&self, sound: &Sound) -> Vec<String> {
        sound
            .layers
            .iter()
            .filter_map(|l| match &l.source {
                Source::Sample(s) if self.samples.get(&s.file).is_none() => Some(s.file.clone()),
                _ => None,
            })
            .collect()
    }
}

fn reject_bad_names(sound: &Sound) -> Result<(), String> {
    crate::check_set(sound)
        .into_iter()
        .find(|i| i.error)
        .map_or(Ok(()), |i| Err(format!("{}: {}", sound.name, i.text)))
}

/// 원본 파일 하나를 읽는다.
///
/// # Errors
/// 읽지 못하거나 형식이 틀리면.
pub fn read_sound(path: &Path) -> Result<Sound, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Sound::parse(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// `.wav` 하나를 읽는다.
///
/// # Errors
/// 읽지 못하거나 다루지 않는 형식이면.
pub fn read_clip(path: &Path) -> Result<Clip, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    wav::decode(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// 폴더를 만들고, 옆에 다 쓴 뒤 바꿔 끼운다 — 쓰다 끊겨도 옛 파일이 남는다.
///
/// # Errors
/// 쓰지 못하면.
pub fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("{}: {e}", path.display());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(fail)?;
    }
    let mut temp = path.as_os_str().to_owned();
    temp.push(".tmp");
    let temp = PathBuf::from(temp);
    std::fs::write(&temp, bytes).map_err(fail)?;
    std::fs::rename(&temp, path).map_err(fail)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::{Layer, Vary};

    fn sound(variants: u32) -> Sound {
        Sound {
            name: "wpn_test".into(),
            folder: "weapons".into(),
            seconds: 0.05,
            variants,
            vary: Vary {
                pitch: 1.0,
                ..Vary::default()
            },
            layers: vec![Layer::default()],
            ..Sound::default()
        }
    }

    #[test]
    fn exporting_keeps_the_first_original_and_clears_stale_variants() {
        let root = std::env::temp_dir().join(format!("nexus-sound-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let audio = root.join("audio");
        let game = audio.join("sfx/weapons");
        write(&game.join("wpn_test.wav"), b"before").unwrap();

        let mut lib = Library::open(&root.join("sounds"));
        lib.save(&sound(3)).unwrap();
        assert_eq!(lib.export(&sound(3), &audio).unwrap(), 3);
        assert!(game.join("wpn_test_03.wav").is_file());
        assert!(lib.is_exported(&sound(3), &audio));

        assert_eq!(lib.export(&sound(1), &audio).unwrap(), 1);
        assert!(!game.join("wpn_test_02.wav").exists());
        let kept = std::fs::read(root.join("sounds/backup/wpn_test.wav")).unwrap();
        assert_eq!(kept, b"before");
        lib.restore(&sound(1), &audio).unwrap();
        assert_eq!(std::fs::read(game.join("wpn_test.wav")).unwrap(), b"before");

        let again = Library::open(&root.join("sounds"));
        assert!(again.errors.is_empty(), "{:?}", again.errors);
        assert_eq!(again.sounds["wpn_test"], sound(3));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn names_that_look_like_variants_are_rejected() {
        assert!(is_variant_name("a_02") && !is_variant_name("a_2") && !is_variant_name("a_01"));
        let mut s = sound(1);
        s.name = "../x".into();
        assert!(Library::default().export(&s, Path::new("x")).is_err());
    }
}
