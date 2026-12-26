//! 편집 상태 — 고른 소리의 초안, 견줄 것들, 재생.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use nexus_audio::Audio;
use nexus_sound::{
    Clip, Issue, Library, Report, Sound, check, check_set, library, measure, mutate, render, wav,
};

use crate::Dirs;

/// 저장하지 않고 닫은 초안의 확장자 — 원본 옆에 둔다.
const DRAFT_EXT: &str = "unsaved";
const UNDO_LIMIT: usize = 200;

/// 듣고 견줄 것 하나.
#[derive(Clone, Debug)]
pub struct Take {
    pub label: String,
    /// 게임에 있던 소리는 원본이 없다.
    pub sound: Option<Sound>,
    pub clip: Clip,
    pub report: Report,
}

impl Take {
    fn new(label: String, sound: Option<Sound>, clip: Clip) -> Self {
        let report = measure(&clip);
        Self {
            label,
            sound,
            clip,
            report,
        }
    }
}

/// 연사로 들어 보기.
#[derive(Clone, Copy, Debug)]
pub struct Burst {
    /// 초당 몇 번.
    pub rate: f32,
    /// 이전 게임 소리로 연사하는가.
    pub original: bool,
    next: Instant,
    left: u32,
    last: u32,
}

/// 새 소리 만들기 창.
#[derive(Clone, Debug, Default)]
pub struct NewSound {
    pub name: String,
    pub folder: String,
    pub base: String,
    pub error: Option<String>,
}

pub struct State {
    pub dirs: Dirs,
    pub lib: Library,
    /// 고른 소리의 저장된 이름.
    pub selected: String,
    /// 지금 고치는 것.
    pub draft: Sound,
    /// 마지막으로 되돌리기에 적은 모습.
    settled: Sound,
    undo: Vec<Sound>,
    redo: Vec<Sound>,
    /// 다른 소리로 옮겨 갔을 때 두고 온 초안들.
    parked: BTreeMap<String, Sound>,
    /// 지금 초안을 계산한 것.
    pub current: Option<Take>,
    /// `current` 를 만든 (초안, 변주, 혼자 듣는 레이어).
    rendered: Option<(Sound, u32, Option<usize>)>,
    pub original: Option<Take>,
    /// 후보와 보관한 것.
    pub takes: Vec<Take>,
    pub issues: Vec<Issue>,
    pub variant: u32,
    pub solo: Option<usize>,
    /// 견줄 때 크기를 맞춘다 — 큰 소리가 늘 좋게 들리는 것을 막는다.
    pub matched: bool,
    pub auto_play: bool,
    pub spread: f32,
    pub search: String,
    pub burst_rate: f32,
    pub burst: Option<Burst>,
    pub new_sound: Option<NewSound>,
    pub status: Option<(bool, String)>,
    /// 게임에 있는 파일이 원본과 같은가 (소리마다 한 번씩 천천히 확인한다).
    pub exported: BTreeMap<String, bool>,
    audio: Option<Audio>,
    seed: u64,
    stamp: Option<SystemTime>,
    polled: Instant,
    /// 그림을 다시 그려야 하는 때를 알리는 번호.
    pub revision: u64,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("State")
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}

impl State {
    #[must_use]
    pub fn new(dirs: Dirs, open: Option<&str>, silent: bool) -> Self {
        let lib = Library::open(&dirs.sounds);
        let audio = if silent {
            None
        } else {
            Audio::open()
                .inspect_err(|e| eprintln!("소리 장치를 열지 못했습니다 — {e}"))
                .ok()
        };
        let no_device = audio.is_none() && !silent;
        let mut parked = BTreeMap::new();
        for sound in lib.sounds.values() {
            let path = lib.path_of(sound).with_extension(DRAFT_EXT);
            if let Ok(draft) = library::read_sound(&path) {
                parked.insert(sound.name.clone(), draft);
            }
        }
        let stamp = Library::stamp(&dirs.sounds);
        let mut state = Self {
            dirs,
            selected: String::new(),
            draft: Sound::default(),
            settled: Sound::default(),
            undo: Vec::new(),
            redo: Vec::new(),
            parked,
            current: None,
            rendered: None,
            original: None,
            takes: Vec::new(),
            issues: Vec::new(),
            variant: 0,
            solo: None,
            matched: true,
            auto_play: true,
            spread: 0.4,
            search: String::new(),
            burst_rate: 8.0,
            burst: None,
            new_sound: None,
            status: None,
            exported: BTreeMap::new(),
            audio,
            seed: SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_or(1, |d| d.as_millis() as u64),
            stamp,
            polled: Instant::now(),
            revision: 0,
            lib,
        };
        let first = open
            .filter(|n| state.lib.sounds.contains_key(*n))
            .map(str::to_owned)
            .or_else(|| state.lib.sounds.keys().next().cloned());
        if let Some(name) = first {
            state.select(&name);
        }
        if no_device {
            state.status = Some((true, "소리 장치를 열지 못해 들을 수 없습니다".into()));
        } else if state.lib.sounds.is_empty() {
            state.status = Some((
                true,
                format!("원본이 없습니다 — {}", state.dirs.sounds.display()),
            ));
        } else if !state.parked.is_empty() {
            state.status = Some((false, "저장하지 않은 초안을 이어서 엽니다".into()));
        }
        state
    }

    #[must_use]
    pub fn is_dirty(&self) -> bool {
        self.lib
            .sounds
            .get(&self.selected)
            .is_some_and(|s| *s != self.draft)
    }

    #[must_use]
    pub fn has_draft(&self, name: &str) -> bool {
        if name == self.selected {
            self.is_dirty()
        } else {
            self.parked.contains_key(name)
        }
    }

    pub fn select(&mut self, name: &str) {
        if name == self.selected {
            return;
        }
        let Some(saved) = self.lib.sounds.get(name).cloned() else {
            return;
        };
        self.park();
        self.draft = self.parked.remove(name).unwrap_or(saved);
        self.settled = self.draft.clone();
        name.clone_into(&mut self.selected);
        self.undo.clear();
        self.redo.clear();
        self.takes.clear();
        self.solo = None;
        self.variant = 0;
        self.burst = None;
        self.load_original();
        self.refresh();
    }

    fn park(&mut self) {
        if self.is_dirty() {
            self.parked
                .insert(self.selected.clone(), self.draft.clone());
        }
    }

    fn load_original(&mut self) {
        self.original = self
            .lib
            .original(&self.draft, &self.dirs.audio)
            .map(|c| Take::new("이전 게임 소리".into(), None, c));
        self.revision += 1;
    }

    /// 초안이 바뀌었으면 다시 계산한다. 바뀌어서 다시 만들었으면 참.
    pub fn refresh(&mut self) -> bool {
        self.variant = self.variant.min(self.draft.variants.saturating_sub(1));
        self.solo = self.solo.filter(|i| *i < self.draft.layers.len());
        let now = (self.draft.clone(), self.variant, self.solo);
        if self.rendered.as_ref() == Some(&now) {
            return false;
        }
        let mut sound = self.draft.clone();
        if let Some(solo) = self.solo {
            for (i, layer) in sound.layers.iter_mut().enumerate() {
                layer.mute = i != solo;
            }
        }
        self.issues = check_set(&self.draft);
        match render(&sound, self.variant, &self.lib.samples) {
            Ok(clip) => {
                let take = Take::new("지금".into(), Some(self.draft.clone()), clip);
                if self.solo.is_none() {
                    self.issues.extend(check(&self.draft, &take.report));
                }
                self.current = Some(take);
            }
            Err(text) => {
                self.issues.push(Issue { error: true, text });
                self.current = None;
            }
        }
        self.rendered = Some(now);
        self.revision += 1;
        true
    }

    /// 손을 뗀 순간의 모습을 되돌리기에 적는다.
    pub fn settle(&mut self) {
        if self.draft != self.settled {
            let before = std::mem::replace(&mut self.settled, self.draft.clone());
            self.undo.push(before);
            if self.undo.len() > UNDO_LIMIT {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
    }

    /// 되돌리기에 아직 적지 않은 변화가 있는가.
    #[must_use]
    pub fn unsettled(&self) -> bool {
        self.draft != self.settled
    }

    pub fn undo(&mut self) {
        self.settle();
        if let Some(before) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.draft, before));
            self.settled = self.draft.clone();
        }
    }

    pub fn redo(&mut self) {
        if let Some(after) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.draft, after));
            self.settled = self.draft.clone();
        }
    }

    pub fn can_undo(&self) -> (bool, bool) {
        (
            !self.undo.is_empty() || self.draft != self.settled,
            !self.redo.is_empty(),
        )
    }

    // ── 저장·내보내기 ────────────────────────────────────────────────────────

    pub fn save(&mut self) -> bool {
        self.settle();
        let draft = self.draft.clone();
        match self.lib.save(&draft) {
            Ok(path) => {
                let _ = std::fs::remove_file(path.with_extension(DRAFT_EXT));
                self.exported.remove(&draft.name);
                self.stamp = Library::stamp(&self.dirs.sounds);
                self.status = Some((false, format!("저장 — {}", path.display())));
                true
            }
            Err(e) => {
                self.status = Some((true, e));
                false
            }
        }
    }

    pub fn export(&mut self) {
        if !self.save() {
            return;
        }
        let result = self.lib.export(&self.draft, &self.dirs.audio);
        self.exported.remove(&self.selected);
        self.status = Some(match result {
            Ok(n) => (
                false,
                format!("게임에 넣음 — 파일 {n}개. 게임을 다시 켜면 들립니다"),
            ),
            Err(e) => (true, e),
        });
        self.load_original();
    }

    pub fn restore(&mut self) {
        let result = self.lib.restore(&self.draft, &self.dirs.audio);
        self.exported.remove(&self.selected);
        self.status = Some(match result {
            Ok(()) => (false, "게임의 소리를 이전 것으로 되돌렸습니다".into()),
            Err(e) => (true, e),
        });
    }

    /// 닫기 전에 저장하지 않은 초안을 남긴다.
    pub fn keep_drafts(&mut self) {
        self.park();
        for (name, draft) in &self.parked {
            let Some(saved) = self.lib.sounds.get(name) else {
                continue;
            };
            let path: PathBuf = self.lib.path_of(saved).with_extension(DRAFT_EXT);
            let result = draft
                .to_text()
                .and_then(|t| library::write(&path, t.as_bytes()));
            if let Err(e) = result {
                eprintln!("초안을 남기지 못했습니다 — {e}");
            }
        }
    }

    pub fn create(&mut self) {
        let Some(new) = self.new_sound.as_mut() else {
            return;
        };
        let base = self
            .lib
            .templates
            .get(&new.base)
            .or_else(|| self.lib.sounds.get(&new.base))
            .cloned()
            .unwrap_or_default();
        let sound = Sound {
            name: new.name.trim().to_owned(),
            folder: new.folder.trim().to_owned(),
            ..base
        };
        if self.lib.sounds.contains_key(&sound.name) {
            new.error = Some("같은 이름이 이미 있습니다".into());
            return;
        }
        match self.lib.save(&sound) {
            Ok(_) => {
                self.new_sound = None;
                self.stamp = Library::stamp(&self.dirs.sounds);
                self.select(&sound.name);
            }
            Err(e) => new.error = Some(e),
        }
    }

    /// 밖에서 고친 파일을 다시 읽고, 게임 반영 상태를 하나씩 확인한다.
    pub fn tick(&mut self) {
        if self.polled.elapsed() > Duration::from_secs(1) {
            self.polled = Instant::now();
            let stamp = Library::stamp(&self.dirs.sounds);
            if stamp != self.stamp {
                self.stamp = stamp;
                let clean = !self.is_dirty();
                self.lib = Library::open(&self.dirs.sounds);
                self.exported.clear();
                self.rendered = None;
                if clean && let Some(s) = self.lib.sounds.get(&self.selected) {
                    self.draft = s.clone();
                    self.settle();
                }
                self.status = Some((false, "밖에서 바뀐 원본을 다시 읽었습니다".into()));
            }
        }
        let next = self
            .lib
            .sounds
            .values()
            .find(|s| !self.exported.contains_key(&s.name));
        if let Some(s) = next {
            let same = self.lib.is_exported(s, &self.dirs.audio);
            self.exported.insert(s.name.clone(), same);
        }
        self.tick_burst();
    }

    // ── 후보 ─────────────────────────────────────────────────────────────────

    /// 지금 소리에서 갈라져 나온 후보 셋을 만든다.
    pub fn suggest(&mut self) {
        self.takes.retain(|t| !t.label.starts_with("후보"));
        for label in ["후보 A", "후보 B", "후보 C"] {
            self.seed = self.seed.wrapping_add(7919);
            let sound = mutate(&self.draft, self.seed, self.spread);
            if let Ok(clip) = render(&sound, 0, &self.lib.samples) {
                self.takes.push(Take::new(label.into(), Some(sound), clip));
            }
        }
        self.revision += 1;
    }

    pub fn keep_current(&mut self) {
        let n = self
            .takes
            .iter()
            .filter(|t| t.label.starts_with("보관"))
            .count();
        if let Some(mut take) = self.current.clone() {
            take.label = format!("보관 {}", n + 1);
            self.takes.push(take);
            self.revision += 1;
        }
    }

    pub fn adopt(&mut self, index: usize) {
        if let Some(sound) = self.takes.get(index).and_then(|t| t.sound.clone()) {
            self.settle();
            self.draft = sound;
            self.settle();
        }
    }

    // ── 재생 ─────────────────────────────────────────────────────────────────

    /// 견주는 것들 가운데 가장 작은 것에 맞춘 크기.
    fn gain_for(&self, report: &Report) -> f32 {
        if !self.matched {
            return 1.0;
        }
        let quietest = self
            .original
            .iter()
            .chain(&self.current)
            .chain(&self.takes)
            .map(|t| t.report.loud)
            .fold(report.loud, f32::min);
        10.0_f32.powf((quietest - report.loud).max(-24.0) / 20.0)
    }

    fn play(&mut self, clip: &Clip, gain: f32, looped: bool, overlap: bool) {
        let Some(audio) = self.audio.as_mut() else {
            return;
        };
        if let Err(e) = audio.load("take", wav::encode(&clip.scaled(gain))) {
            self.status = Some((true, e));
            return;
        }
        audio.play_music(None);
        if looped {
            audio.stop_voice();
            audio.play_music(Some("take"));
        } else if overlap {
            audio.play("take", (1.0, 1.0));
        } else {
            audio.play_voice("take", (1.0, 1.0));
        }
    }

    pub fn play_current(&mut self) {
        self.burst = None;
        if let Some(t) = self.current.take() {
            self.play(&t.clip, self.gain_for(&t.report), self.draft.looped, false);
            self.current = Some(t);
        }
    }

    pub fn play_original(&mut self) {
        self.burst = None;
        if let Some(t) = self.original.take() {
            self.play(&t.clip, self.gain_for(&t.report), false, false);
            self.original = Some(t);
        }
    }

    pub fn play_take(&mut self, index: usize) {
        self.burst = None;
        if let Some(t) = self.takes.get(index).cloned() {
            let looped = t.sound.as_ref().is_some_and(|s| s.looped);
            self.play(&t.clip, self.gain_for(&t.report), looped, false);
        }
    }

    pub fn stop(&mut self) {
        self.burst = None;
        if let Some(audio) = self.audio.as_mut() {
            audio.stop_voice();
            audio.play_music(None);
        }
    }

    /// 게임에서처럼 변주를 바꿔 가며 잇달아 낸다.
    pub fn start_burst(&mut self, original: bool) {
        self.stop();
        self.burst = Some(Burst {
            rate: self.burst_rate.max(0.5),
            original,
            next: Instant::now(),
            left: (self.burst_rate * 2.0).ceil().max(6.0) as u32,
            last: u32::MAX,
        });
    }

    fn tick_burst(&mut self) {
        let Some(mut b) = self.burst else { return };
        if Instant::now() < b.next {
            return;
        }
        b.next += Duration::from_secs_f32(1.0 / b.rate);
        b.left -= 1;
        self.burst = (b.left > 0).then_some(b);
        if b.original {
            if let Some(t) = self.original.take() {
                self.play(&t.clip, self.gain_for(&t.report), false, true);
                self.original = Some(t);
            }
            return;
        }
        // 게임과 같은 규칙 — 바로 앞과 같은 변주는 피한다
        self.seed = self
            .seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        let n = self.draft.variants.max(1);
        let mut pick = (self.seed >> 33) as u32 % n;
        if pick == b.last {
            pick = (pick + 1) % n;
        }
        if let Some(live) = self.burst.as_mut() {
            live.last = pick;
        }
        if let Ok(clip) = render(&self.draft, pick, &self.lib.samples) {
            let gain = self.gain_for(&measure(&clip));
            self.play(&clip, gain, false, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_sound::spec::Layer;

    fn open(root: &std::path::Path) -> State {
        State::new(
            Dirs {
                sounds: root.join("sounds"),
                audio: root.join("audio"),
            },
            None,
            true,
        )
    }

    #[test]
    fn edits_survive_switching_undo_and_closing() {
        let root = std::env::temp_dir().join(format!("sound-designer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut lib = Library::open(&root.join("sounds"));
        for name in ["one", "two"] {
            lib.save(&Sound {
                name: name.into(),
                folder: "combat".into(),
                layers: vec![Layer::default()],
                ..Sound::default()
            })
            .unwrap();
        }

        let mut s = open(&root);
        assert_eq!(s.selected, "one");
        s.draft.seconds = 0.7;
        s.refresh();
        s.settle();
        assert!((s.current.as_ref().unwrap().clip.seconds() - 0.7).abs() < 1e-3);
        s.undo();
        assert!(!s.is_dirty());
        s.redo();
        assert!(s.is_dirty());

        // 다른 소리에 다녀와도, 저장 없이 닫았다 열어도 초안이 남는다
        s.select("two");
        assert!(s.has_draft("one"));
        s.keep_drafts();
        let mut s = open(&root);
        assert_eq!(s.draft.seconds, 0.7);

        // 후보는 듣기만 하는 동안 초안을 바꾸지 않는다
        s.suggest();
        assert_eq!(s.takes.len(), 3);
        assert_eq!(s.draft.seconds, 0.7);
        s.adopt(1);
        assert_eq!(Some(&s.draft), s.takes[1].sound.as_ref());

        s.export();
        assert!(!s.is_dirty());
        assert!(root.join("audio/sfx/combat/one.wav").is_file());
        assert_eq!(open(&root).draft, s.draft);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
