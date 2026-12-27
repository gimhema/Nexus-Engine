//! 소리 재생 — 효과음과 반복 배경음악 (T8).
//!
//! **파일 시스템도 게임 규칙도 모른다.** 입력은 바이트이고, 무엇을 언제 낼지는 앱이 정한다
//! (`nexus-assets` 와 같은 원칙). 재생만 `rodio` 에 맡기므로 크로스플랫폼 분기가 이 크레이트에 없다 —
//! Windows 는 WASAPI, 리눅스는 ALSA.
//!
//! 소리 장치가 없는 머신에서도 게임은 돌아야 한다 — [`Audio::open`] 의 실패는 앱이 "소리 없음" 으로 넘긴다.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use rodio::source::ChannelVolume;
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source};

/// 도는 소리의 왼쪽·오른쪽 크기 — 재생 스레드가 조금마다 읽는다.
type LiveGain = Arc<[AtomicU32; 2]>;

/// 디코더가 읽는 바이트 — 효과음을 낼 때마다 복사하지 않게 공유한다.
#[derive(Clone)]
struct Clip(Arc<[u8]>);

impl AsRef<[u8]> for Clip {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

/// 소리 장치 하나와 읽어 둔 소리들.
pub struct Audio {
    sink: MixerDeviceSink,
    clips: HashMap<String, Clip>,
    /// 지금 도는 배경음악. 버리면 멈춘다.
    music: Option<(String, Player)>,
    /// 중간에 끊을 수 있는 소리 하나 (재장전). 버리면 멈춘다.
    voice: Option<Player>,
    /// 되풀이되는 소리들 (채취기, 워프 지원기). 버리면 멈춘다.
    loops: HashMap<String, (Player, LiveGain)>,
    effect_volume: f32,
    music_volume: f32,
}

impl std::fmt::Debug for Audio {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Audio")
            .field("clips", &self.clips.len())
            .field("music", &self.music.as_ref().map(|(key, _)| key))
            .finish_non_exhaustive()
    }
}

impl Audio {
    /// 기본 소리 장치를 연다.
    pub fn open() -> Result<Self, String> {
        let mut sink = DeviceSinkBuilder::open_default_sink().map_err(|e| e.to_string())?;
        // 끝날 때 표준 오류에 안내를 찍지 않게 한다 — 정상 종료다.
        sink.log_on_drop(false);
        Ok(Self {
            sink,
            clips: HashMap::new(),
            music: None,
            voice: None,
            loops: HashMap::new(),
            effect_volume: 1.0,
            music_volume: 1.0,
        })
    }

    /// 음량 (0~1). 도는 배경음악에도 바로 적용한다.
    pub fn set_volumes(&mut self, effect: f32, music: f32) {
        self.effect_volume = effect.clamp(0.0, 1.0);
        self.music_volume = music.clamp(0.0, 1.0);
        if let Some((_, player)) = &self.music {
            player.set_volume(self.music_volume);
        }
    }

    #[must_use]
    pub fn is_loaded(&self, key: &str) -> bool {
        self.clips.contains_key(key)
    }

    /// 소리를 읽어 둔다. 재생할 수 없는 바이트면 이유를 돌려주고 등록하지 않는다.
    pub fn load(&mut self, key: &str, bytes: Vec<u8>) -> Result<(), String> {
        let clip = Clip(bytes.into());
        Decoder::new(Cursor::new(clip.clone())).map_err(|e| e.to_string())?;
        self.clips.insert(key.to_owned(), clip);
        Ok(())
    }

    /// 효과음을 한 번 낸다 — 겹쳐도 된다. `gain` 은 왼쪽·오른쪽 크기이고, 둘이 다르면 모노로 합쳐 그쪽에서 들리게 한다.
    /// 읽어 두지 않은 이름이면 아무 일도 없다.
    pub fn play(&self, key: &str, gain: (f32, f32)) {
        if let Some(player) = self.start(key, gain) {
            player.detach();
        }
    }

    /// [`stop_voice`](Self::stop_voice) 로 끊을 수 있는 소리를 낸다. 앞의 것은 끊긴다.
    pub fn play_voice(&mut self, key: &str, gain: (f32, f32)) {
        self.voice = self.start(key, gain);
    }

    pub fn stop_voice(&mut self) {
        self.voice = None;
    }

    /// 되풀이되는 소리의 왼쪽·오른쪽 크기를 정한다 — 안 돌고 있으면 켜고, `None` 이면 멈춘다.
    /// 다가가고 돌아서는 데 따라 매 프레임 불러도 된다.
    pub fn set_loop(&mut self, key: &str, gain: Option<(f32, f32)>) {
        let Some((left, right)) = gain else {
            self.loops.remove(key);
            return;
        };
        if let Some((player, live)) = self.loops.get(key) {
            player.set_volume(self.effect_volume);
            live[0].store(left.to_bits(), Ordering::Relaxed);
            live[1].store(right.to_bits(), Ordering::Relaxed);
            return;
        }
        let Some(clip) = self.clips.get(key) else {
            return;
        };
        let Ok(source) = Decoder::new_looped(Cursor::new(clip.clone())) else {
            return;
        };
        let live: LiveGain = Arc::new([left, right].map(|v| AtomicU32::new(v.to_bits())));
        let read = Arc::clone(&live);
        let source = ChannelVolume::new(source, vec![left, right]).periodic_access(
            Duration::from_millis(20),
            move |s| {
                for (i, v) in read.iter().enumerate() {
                    s.set_volume(i, f32::from_bits(v.load(Ordering::Relaxed)));
                }
            },
        );
        let player = Player::connect_new(self.sink.mixer());
        player.set_volume(self.effect_volume);
        player.append(source);
        self.loops.insert(key.to_owned(), (player, live));
    }

    fn start(&self, key: &str, (left, right): (f32, f32)) -> Option<Player> {
        let source = Decoder::new(Cursor::new(self.clips.get(key)?.clone())).ok()?;
        let player = Player::connect_new(self.sink.mixer());
        if (left - right).abs() < 1e-3 {
            player.set_volume(self.effect_volume * left);
            player.append(source);
        } else {
            player.set_volume(self.effect_volume);
            player.append(ChannelVolume::new(source, vec![left, right]));
        }
        Some(player)
    }

    /// 배경음악을 바꾼다. 같은 곡이면 처음으로 돌리지 않고, `None` 이면 멈춘다.
    pub fn play_music(&mut self, key: Option<&str>) {
        if self.music.as_ref().map(|(k, _)| k.as_str()) == key {
            return;
        }
        self.music = None;
        let Some(key) = key else { return };
        let Some(clip) = self.clips.get(key) else {
            return;
        };
        let Ok(source) = Decoder::new_looped(Cursor::new(clip.clone())) else {
            return;
        };
        let player = Player::connect_new(self.sink.mixer());
        player.set_volume(self.music_volume);
        player.append(source);
        self.music = Some((key.to_owned(), player));
    }
}
