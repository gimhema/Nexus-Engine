//! 오디오 매니저 — `nexus-audio` 를 감싸고 디스크 파일과 프로시저럴 합성을 잇는다.
//!
//! | | |
//! |---|---|
//! | 찾는 순서 | ① `<프로젝트>/assets/audio/` → ② 엔진 `assets/audio/`(`HT_AUDIO` 또는 실행 파일 위쪽) → ③ 내장 합성([`crate::sfx_gen`]) |
//! | 변주 | `이름_02.wav` ~ `이름_08.wav` 가 옆에 있으면 돌려 가며 낸다 — 연사가 기계음처럼 들리지 않게. 사운드 디자이너(`apps/sound-designer`)가 만든다 |
//! | 덮어쓰기 | 외부 도구(ElevenLabs·Suno 등)로 만든 `.wav`/`.ogg` 를 같은 이름으로 두면 코드 변경 없이 즉시 교체된다 |
//! | 크기 | 소리마다의 크기는 [`level`], 자리에 따른 크기와 좌우는 [`hear`]. 음량은 보기 메뉴(설정 파일) |
//! | 음소거 | 소리 장치가 없거나 `HT_MUTE=1` 또는 스크린샷 자동 실행이면 조용히 넘긴다 |

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use nexus_audio::Audio;
use nexus_core::Vec3;

use crate::sfx_gen;
use crate::sim::element::Reaction;
use crate::sim::sound::{EnemyFireKind, Heard, SoundEvent, hear};
use crate::spec::{Element, Rarity, ReloadStyle};

/// SFX 하위 폴더 검색 순서.
const SFX_SUBDIRS: [&str; 6] = ["", "weapons", "combat", "movement", "enemies", "ui_loot"];

/// 변주의 가장 큰 번호 (`이름_08`).
const MAX_VARIANTS: u32 = 8;

/// 앱이 들고 있는 오디오 재생기.
#[derive(Debug, Default)]
pub struct SoundBank {
    audio: Option<Audio>,
    project: Option<PathBuf>,
    /// 이미 디스크/합성 탐색을 끝낸 키 (없는 BGM 을 매 프레임 찾지 않게).
    tried: HashSet<String>,
    /// 같은 소리가 한 tick 에 여러 번 겹쳐 찢어지는 것을 막는다 (산탄 8펠릿 등).
    last_played: HashMap<String, Instant>,
    /// 변주가 있는 소리 — 재생할 이름들과 방금 낸 차례.
    variants: HashMap<String, (Vec<String>, usize)>,
    /// 함선 소리 파일이 와 있나.
    there: HashMap<&'static str, bool>,
    /// 변주 고르기의 난수. 게임 결과와는 상관없다.
    dice: u32,
    /// 낸 소리를 적는다 (`HT_SOUND_LOG=1` — 소리 없이 확인용).
    log: bool,
}

impl SoundBank {
    /// 기본 오디오 장치를 연다. `muted` 이거나 장치가 없으면 조용히 빈 상태로 돌려준다.
    #[must_use]
    pub fn open(muted: bool, volumes: (f32, f32)) -> Self {
        let log = std::env::var_os("HT_SOUND_LOG").is_some();
        let silent = Self {
            log,
            ..Self::default()
        };
        if muted {
            return silent;
        }
        match Audio::open() {
            Ok(mut audio) => {
                audio.set_volumes(volumes.0, volumes.1);
                Self {
                    audio: Some(audio),
                    ..silent
                }
            }
            Err(e) => {
                eprintln!("오디오 장치를 열지 못해 소리 없이 진행 — {e}");
                silent
            }
        }
    }

    /// 프로젝트가 바뀌면 프로젝트 전용 오디오 덮어쓰기를 다시 읽을 수 있게 비운다.
    pub fn set_project(&mut self, dir: Option<PathBuf>) {
        if self.project == dir {
            return;
        }
        self.project = dir;
        self.tried.clear();
        self.variants.clear();
        self.there.clear();
        // 싸우다가 파일을 읽느라 끊기지 않게 미리 다 읽는다
        if self.audio.is_some() {
            for key in sfx_on_disk(self.project.as_deref()) {
                self.ensure_sfx(&key);
            }
        }
    }

    /// 효과음·배경음악 음량 (0~1).
    pub fn set_volumes(&mut self, effect: f32, music: f32) {
        if let Some(audio) = self.audio.as_mut() {
            audio.set_volumes(effect, music);
        }
    }

    /// 효과음 하나를 재생한다.
    pub fn play(&mut self, key: &str) {
        self.play_at(key, (1.0, 1.0));
    }

    /// 낼 소리들 — 파일이 아직 없으면 대신 내는 것 ([`stand_ins`]). 대신할 것도 없으면 비어 있다.
    fn resolve(&mut self, key: &'static str) -> Vec<&'static str> {
        let Some(others) = stand_ins(key) else {
            return vec![key];
        };
        let project = self.project.as_deref();
        let there = *self
            .there
            .entry(key)
            .or_insert_with(|| find_on_disk(project, "sfx", &SFX_SUBDIRS, key).is_some());
        if there {
            return vec![key];
        }
        others.into_iter().flat_map(|k| self.resolve(k)).collect()
    }

    pub fn play_nest(&mut self, key: &'static str) {
        for key in self.resolve(key) {
            self.play(key);
        }
    }

    /// 왼쪽·오른쪽 크기를 정해 낸다.
    fn play_at(&mut self, key: &str, (left, right): (f32, f32)) {
        let level = level(key);
        let gain = (left * level, right * level);
        let now = Instant::now();
        let min_gap = min_interval(key);
        if min_gap > Duration::ZERO
            && self
                .last_played
                .get(key)
                .is_some_and(|at| now.saturating_duration_since(*at) < min_gap)
        {
            return;
        }
        self.last_played.insert(key.to_owned(), now);
        self.ensure_sfx(key);
        let voice = self.next_variant(key);
        if self.log {
            println!("소리 {voice} {:.2} {:.2}", gain.0, gain.1);
        }
        if let Some(audio) = self.audio.as_mut() {
            // 재장전은 무기를 바꾸면 끊긴다
            if key.starts_with("wpn_reload_") {
                audio.play_voice(&voice, gain);
            } else {
                audio.play(&voice, gain);
            }
        }
    }

    /// 이어지는 소리들의 크기 — `None` 이면 멈춘다. 매 프레임 불러도 된다.
    pub fn set_loops(&mut self, want: &[(&'static str, Option<(f32, f32)>)]) {
        for (key, gain) in want {
            if gain.is_some() {
                self.ensure_sfx(key);
            }
            let level = level(key);
            if let Some(audio) = self.audio.as_mut() {
                audio.set_loop(key, gain.map(|(l, r)| (l * level, r * level)));
            }
        }
    }

    /// 배경음악을 바꾼다. `None` 이거나 파일이 없으면 조용히 멈춘다.
    pub fn play_music(&mut self, key: Option<&str>) {
        if self.audio.is_none() {
            return;
        }
        if let Some(k) = key {
            self.ensure_bgm(k);
        }
        if let Some(audio) = self.audio.as_mut() {
            let loaded = key.filter(|k| audio.is_loaded(k));
            audio.play_music(loaded);
        }
    }

    /// 시뮬레이션 이벤트 하나를 효과음으로 재생한다. `eye`·`yaw` 는 듣는 사람.
    pub fn play_event(&mut self, (event, at): &Heard, eye: Vec3, yaw: f32) {
        let gain = match at {
            None => (1.0, 1.0),
            Some(at) => match hear(eye, yaw, *at) {
                Some(gain) => gain,
                None => return,
            },
        };
        if matches!(event, SoundEvent::WeaponEquip | SoundEvent::PlayerDeath)
            && let Some(audio) = self.audio.as_mut()
        {
            audio.stop_voice();
        }
        if let Some(key) = event_key(event) {
            for key in self.resolve(key) {
                self.play_at(key, gain);
            }
        }
    }

    /// 이번에 낼 변주 — 바로 앞과 같은 것은 피한다.
    fn next_variant(&mut self, key: &str) -> String {
        let Some((names, last)) = self.variants.get_mut(key) else {
            return key.to_owned();
        };
        self.dice = self
            .dice
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        // 앞의 것을 뺀 나머지에서 고른다
        let step = 1 + (self.dice >> 16) as usize % (names.len() - 1);
        *last = (*last + step) % names.len();
        names[*last].clone()
    }

    fn ensure_sfx(&mut self, key: &str) {
        if self.tried.contains(key) {
            return;
        }
        self.tried.insert(key.to_owned());
        let Some(audio) = self.audio.as_mut() else {
            return;
        };
        if let Some(path) = find_on_disk(self.project.as_deref(), "sfx", &SFX_SUBDIRS, key)
            && let Ok(bytes) = std::fs::read(&path)
        {
            if let Err(e) = audio.load(key, bytes) {
                eprintln!("오디오 {key} 디코드 실패 — {e}");
            } else {
                let mut names = vec![key.to_owned()];
                for (name, path) in variants_beside(&path, key) {
                    let loaded = std::fs::read(&path)
                        .map_err(|e| e.to_string())
                        .and_then(|bytes| audio.load(&name, bytes));
                    match loaded {
                        Ok(()) => names.push(name),
                        Err(e) => eprintln!("오디오 {name} 디코드 실패 — {e}"),
                    }
                }
                if names.len() > 1 {
                    self.variants.insert(key.to_owned(), (names, 0));
                }
                return;
            }
        }
        if let Some(bytes) = sfx_gen::synthesize(key)
            && let Err(e) = audio.load(key, bytes)
        {
            eprintln!("합성 오디오 {key} 등록 실패 — {e}");
        }
    }

    fn ensure_bgm(&mut self, key: &str) {
        if self.tried.contains(key) {
            return;
        }
        self.tried.insert(key.to_owned());
        let Some(audio) = self.audio.as_mut() else {
            return;
        };
        if let Some(path) = find_on_disk(self.project.as_deref(), "bgm", &[""], key)
            && let Ok(bytes) = std::fs::read(&path)
            && let Err(e) = audio.load(key, bytes)
        {
            eprintln!("배경음악 {key} 디코드 실패 — {e}");
        }
    }
}

/// 전용 파일을 기다리는 소리 — `(이름, 그때까지 대신 내는 것들)`. 빈 목록이면 올 때까지 조용하다.
/// 파일이 오면 저절로 바뀐다 (RESOURCE_REQUIREMENTS 4장). 이어지는 소리(`_loop`)는 `app.rs` 의 `sync_loops`.
const WAITING: &[(&str, &[&str])] = &[
    ("dungeon_door", &["node_found"]),
    ("dungeon_clear", &[]),
    ("gadget_throw", &["wpn_grenade_launcher_fire"]),
    ("gadget_place", &["module_deploy"]),
    ("gadget_recall", &["module_deploy"]),
    ("trap_trip", &["turret_spot"]),
    ("trap_bind", &[]),
    ("sticky_stick", &["grenade_bounce"]),
    ("skill_cast", &["companion_buff"]),
    ("skill_end", &[]),
    ("skill_ready", &[]),
    ("skill_blink", &["move_dodge"]),
    ("skill_rewind", &["move_dodge"]),
    ("skill_hack", &["companion_buff"]),
    ("skill_taunt", &[]),
    ("skill_staff", &["wpn_rocket_launcher_fire"]),
    ("skill_napalm", &["support_incoming"]),
    ("skill_smoke", &["move_dodge"]),
    (
        "skill_cutting_wind",
        &["move_dodge", "enemy_attack_assassin"],
    ),
    ("status_bleed", &["enemy_attack_assassin"]),
    ("support_incoming", &[]),
    ("player_shield_break", &["shield_break"]),
    ("stomp", &["move_jump"]),
    ("junk_gain", &[]),
    ("move_slide", &["move_dodge"]),
    ("enemy_attack_gnawer", &["enemy_attack_assassin"]),
    ("enemy_attack_brute", &["enemy_attack_assassin"]),
    ("enemy_hit_gnawer", &[]),
    ("enemy_hit_brute", &[]),
    ("enemy_die_gnawer", &["enemy_die_bot"]),
    ("enemy_die_brute", &["enemy_die_bot"]),
];

/// 파일이 없을 때 대신 내는 것들. 기다리는 소리가 아니면 `None`.
fn stand_ins(key: &str) -> Option<Vec<&'static str>> {
    let nest = crate::nest::SOUNDS.iter().find(|(k, _)| *k == key);
    let waiting = WAITING.iter().find(|(k, _)| *k == key);
    nest.map(|(_, old)| vec![*old])
        .or_else(|| waiting.map(|(_, old)| old.to_vec()))
}

/// 이벤트에 맞는 효과음의 이름.
fn event_key(event: &SoundEvent) -> Option<&'static str> {
    Some(match event {
        SoundEvent::WeaponFire(model) => weapon_fire_key(model),
        SoundEvent::Reload(style) => match style {
            ReloadStyle::Mag => "wpn_reload_mag",
            ReloadStyle::Pistol => "wpn_reload_pistol",
            ReloadStyle::Pump => "wpn_reload_pump_rack",
            ReloadStyle::Bolt => "wpn_reload_bolt",
        },
        SoundEvent::ReloadShell => "wpn_reload_pump_insert",
        SoundEvent::BoltCycle => "wpn_bolt_cycle",
        SoundEvent::DryFire => "wpn_dry_fire",
        SoundEvent::AimIn => "wpn_ads_in",
        SoundEvent::WeaponEquip => "wpn_equip",
        SoundEvent::HitBody => "hit_body",
        SoundEvent::HitHeadshot => "hit_headshot",
        SoundEvent::HitShield => "hit_shield",
        SoundEvent::ShieldBreak => "shield_break",
        SoundEvent::HitGuardBlock => "hit_guard_block",
        SoundEvent::KillConfirm => "kill_confirm",
        SoundEvent::ImpactWall => "impact_wall",
        SoundEvent::GrenadeBounce => "grenade_bounce",
        SoundEvent::ExplosionHeavy => "explosion_heavy",
        SoundEvent::StatusApplied(el) => match el {
            Element::Physical => return None,
            Element::Fire => "status_burn",
            Element::Cold => "status_cold",
            Element::Shock => "status_shock",
            Element::Virus => "status_virus",
        },
        SoundEvent::Reaction(r) => match r {
            Reaction::Explosion => "reaction_explosion",
            Reaction::Emp => "reaction_emp",
            Reaction::Radiation => "reaction_radiation",
        },
        SoundEvent::Jump => "move_jump",
        SoundEvent::AirJump => "move_air_jump",
        SoundEvent::Dodge => "move_dodge",
        SoundEvent::Land { heavy: true } => "move_land_heavy",
        SoundEvent::Land { heavy: false } => "move_land_soft",
        SoundEvent::GrappleFire => "grapple_fire",
        SoundEvent::GrappleHook => "grapple_hook",
        SoundEvent::GrappleRelease => "grapple_release",
        SoundEvent::Slide => "move_slide",
        SoundEvent::ParkourVault => "parkour_vault",
        SoundEvent::ParkourMantle => "parkour_mantle",
        SoundEvent::ParkourWallClimb => "parkour_wall_climb",
        SoundEvent::ParkourWallKick => "parkour_wall_kick",
        SoundEvent::PlayerHurt => "player_hurt",
        SoundEvent::PlayerDeath => "player_death",
        SoundEvent::EnemyAlert => "enemy_alert",
        SoundEvent::EnemyFire(kind) => match kind {
            EnemyFireKind::Trooper => "enemy_fire_trooper",
            EnemyFireKind::Heavy => "enemy_fire_heavy",
            EnemyFireKind::Assassin => "enemy_attack_assassin",
            EnemyFireKind::Sniper => "enemy_fire_sniper",
            EnemyFireKind::Boss => "enemy_fire_boss",
        },
        SoundEvent::EnemyDie { boss: true } => "enemy_die_boss",
        SoundEvent::EnemyDie { boss: false } => "enemy_die_bot",
        SoundEvent::LootDrop(rarity) => match rarity {
            Rarity::Common | Rarity::Uncommon => "loot_drop_common",
            Rarity::Rare | Rarity::Epic => "loot_drop_rare",
            Rarity::Legendary => "loot_drop_legendary",
        },
        SoundEvent::LevelUp => "level_up",
        SoundEvent::Nest(key) => key,
        SoundEvent::CampClear => "camp_clear",
        SoundEvent::Victory => "result_victory",
        SoundEvent::Defeat => "result_defeat",
    })
}

/// 소리마다의 크기 — 파일은 모두 같은 크기로 만들어져 있어, 여기서 앞뒤를 가른다.
/// 자주 나는 것은 작게, 놓치면 안 되는 것은 크게. 여럿이 겹쳐도 깨지지 않을 만큼 낮춘다.
fn level(key: &str) -> f32 {
    match key {
        "wpn_ads_in" | "wpn_equip" | "wpn_dry_fire" | "wpn_bolt_cycle" => 0.4,
        "hit_headshot" | "kill_confirm" | "shield_break" => 0.55,
        "impact_wall" | "grenade_bounce" => 0.3,
        "explosion_heavy" | "player_hurt" | "player_death" | "level_up" | "camp_clear" => 0.75,
        "loot_drop_legendary" | "result_victory" | "result_defeat" | "enemy_die_boss" => 0.8,
        "player_shield_break" | "last_stand_loop" => 0.7,
        "skill_ready" | "junk_gain" => 0.18,
        "sticky_stick" => 0.3,
        "harvest_gain" | "ship_hum_loop" | "move_hover_loop" => 0.22,
        _ if key.ends_with("_loop") => 0.32,
        "turret_fire" | "module_hit" => 0.4,
        "companion_fire" => 0.25,
        _ if key.starts_with("wpn_reload_") => 0.6,
        _ if key.starts_with("wpn_") => 0.5,
        _ if key.starts_with("reaction_") => 0.65,
        _ if key.starts_with("hit_") || key.starts_with("status_") => 0.35,
        _ if key.starts_with("move_") || key.starts_with("parkour_") => 0.35,
        _ if key.starts_with("ui_") || key.starts_with("mod_") => 0.4,
        _ if key.starts_with("gadget_") => 0.45,
        _ if key.starts_with("enemy_hit_") => 0.35,
        _ => 0.55,
    }
}

/// `이름_02` 처럼 다른 소리의 변주인 이름인가.
fn is_variant(name: &str) -> bool {
    (2..=MAX_VARIANTS).any(|n| name.ends_with(&format!("_{n:02}")))
}

/// 원래 파일과 **같은 폴더**의 변주들 — 프로젝트가 소리를 바꿨는데 엔진 쪽 변주가 섞이면 안 된다.
fn variants_beside(path: &Path, key: &str) -> Vec<(String, PathBuf)> {
    (2..=MAX_VARIANTS)
        .filter_map(|n| {
            let name = format!("{key}_{n:02}");
            ["wav", "ogg"]
                .map(|ext| path.with_file_name(format!("{name}.{ext}")))
                .into_iter()
                .find(|p| p.is_file())
                .map(|p| (name, p))
        })
        .collect()
}

/// 디스크에 있는 효과음의 이름 모두 (변주는 빼고).
fn sfx_on_disk(project: Option<&Path>) -> Vec<String> {
    let mut keys: Vec<String> = roots(project)
        .iter()
        .flat_map(|r| SFX_SUBDIRS.map(|sub| r.join("sfx").join(sub)))
        .filter_map(|dir| std::fs::read_dir(dir).ok())
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "wav" || e == "ogg"))
        .filter_map(|p| Some(p.file_stem()?.to_str()?.to_owned()))
        .filter(|name| !is_variant(name))
        .collect();
    keys.sort();
    keys.dedup();
    keys
}

/// 소리를 찾는 폴더 — 프로젝트가 먼저.
fn roots(project: Option<&Path>) -> Vec<PathBuf> {
    let own = project.map(|p| p.join("assets").join("audio"));
    own.into_iter().chain(engine_audio_dir()).collect()
}

/// 무기 모델 이름을 발사 효과음 키로 바꾼다.
#[must_use]
pub fn weapon_fire_key(model: &str) -> &'static str {
    match model {
        "weapon_pistol" => "wpn_pistol_fire",
        "weapon_smg" => "wpn_smg_fire",
        "weapon_shotgun" => "wpn_shotgun_fire",
        "weapon_sniper_rifle" => "wpn_sniper_rifle_fire",
        "weapon_plasma_rifle" => "wpn_plasma_rifle_fire",
        "weapon_grenade_launcher" => "wpn_grenade_launcher_fire",
        "weapon_rocket_launcher" => "wpn_rocket_launcher_fire",
        _ => "wpn_assault_rifle_fire",
    }
}

/// 같은 키의 최소 재생 간격 (산탄·연사·다중 폭발 시 귀 피로 방지).
fn min_interval(key: &str) -> Duration {
    match key {
        "hit_body" | "hit_headshot" | "hit_shield" | "hit_guard_block" | "impact_wall" => {
            Duration::from_millis(35)
        }
        "enemy_fire_trooper" | "enemy_fire_heavy" | "enemy_alert" => Duration::from_millis(55),
        "explosion_heavy" | "reaction_explosion" | "reaction_emp" | "reaction_radiation" => {
            Duration::from_millis(45)
        }
        // 짐승의 비명 — 연사에 맞아도 겹치지 않게
        _ if key.starts_with("enemy_hit_") => Duration::from_millis(140),
        "junk_gain" => Duration::from_millis(90),
        _ => Duration::from_millis(15),
    }
}

/// 프로젝트 폴더 → 엔진 오디오 폴더 순으로 `.wav`/`.ogg` 파일을 찾는다.
fn find_on_disk(
    project: Option<&Path>,
    group: &str,
    subdirs: &[&str],
    key: &str,
) -> Option<PathBuf> {
    for root in roots(project) {
        let base = root.join(group);
        for sub in subdirs {
            let dir = if sub.is_empty() {
                base.clone()
            } else {
                base.join(sub)
            };
            for ext in ["wav", "ogg"] {
                let path = dir.join(format!("{key}.{ext}"));
                if path.is_file() {
                    return Some(path);
                }
            }
        }
    }
    None
}

/// 엔진 오디오 폴더 — `HT_AUDIO`, 아니면 실행 파일·현재 작업 폴더에서 위로 올라가며 `assets/audio` 를 찾는다.
fn engine_audio_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("HT_AUDIO") {
        let path = PathBuf::from(dir);
        if path.is_dir() {
            return Some(path);
        }
    }
    for start in [
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf)),
        std::env::current_dir().ok(),
    ]
    .into_iter()
    .flatten()
    {
        for ancestor in start.ancestors().take(6) {
            let candidate = ancestor.join("assets").join("audio");
            if candidate.is_dir() {
                return Some(candidate);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 저장소의 효과음이 모두 이벤트나 화면에 이어져 있고, 재생할 수 있는 형식이다.
    #[test]
    fn every_shipped_sound_is_used_and_in_range() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let keys = sfx_on_disk(Some(&dir));
        assert!(keys.len() >= 72, "{}", keys.len());
        let code = [include_str!("audio.rs"), include_str!("app.rs")].concat();
        // 함선 쪽은 기능보다 소리가 먼저 올 수 있다 — 요청서에 있는 이름이면 된다
        let asked = include_str!("../../NEST_SOUND_REQUESTS.md");
        for key in &keys {
            assert!(
                code.contains(&format!("\"{key}\"")) || asked.contains(&format!("`{key}`")),
                "{key} 를 쓰지 않는다"
            );
            assert!((0.1..=1.0).contains(&level(key)));
        }
    }

    /// 기다리는 소리는 파일이 없으면 지금 소리를, 있으면 그것만 낸다.
    /// 저장소에는 이미 온 소리가 있으니, 있고 없음을 정해 두고 본다.
    #[test]
    fn a_waiting_sound_uses_its_file_when_it_arrives() {
        let dir = std::env::temp_dir().join(format!("ht-waiting-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("assets/audio/sfx")).unwrap();
        let mut bank = SoundBank {
            project: Some(dir.clone()),
            ..SoundBank::default()
        };
        for (name, _) in WAITING {
            bank.there.insert(name, false);
        }
        assert_eq!(bank.resolve("gadget_throw"), ["wpn_grenade_launcher_fire"]);
        assert_eq!(
            bank.resolve("skill_cutting_wind"),
            ["move_dodge", "enemy_attack_assassin"]
        );
        assert!(bank.resolve("junk_gain").is_empty());
        std::fs::write(dir.join("assets/audio/sfx/gadget_throw.wav"), b"x").unwrap();
        let mut bank = SoundBank {
            project: Some(dir.clone()),
            ..SoundBank::default()
        };
        let there = bank.resolve("gadget_throw");
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(there, ["gadget_throw"]);
        // 대신 내는 것은 모두 실제로 있는 소리다
        let shipped = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let keys = sfx_on_disk(Some(&shipped));
        for (name, others) in WAITING {
            for other in *others {
                let known = keys.iter().any(|k| k == other) || sfx_gen::synthesize(other).is_some();
                assert!(known, "{name} → {other}");
            }
        }
    }

    /// 실제 장치를 열어 모두 풀어 본다 — 소리는 내지 않는다.
    #[test]
    #[ignore = "소리 장치가 있어야 한다"]
    fn the_device_opens_and_every_sound_decodes() {
        let mut audio = Audio::open().unwrap();
        audio.set_volumes(0.0, 0.0);
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        for key in sfx_on_disk(Some(&dir)) {
            let path = find_on_disk(Some(&dir), "sfx", &SFX_SUBDIRS, &key).unwrap();
            let mut files = variants_beside(&path, &key);
            files.push((key, path));
            for (name, path) in files {
                audio.load(&name, std::fs::read(path).unwrap()).unwrap();
                audio.play(&name, (1.0, 1.0));
                audio.play(&name, (0.2, 1.0));
                if name.ends_with("_loop") {
                    audio.set_loop(&name, Some((0.5, 0.2)));
                    audio.set_loop(&name, Some((0.1, 0.9)));
                    audio.set_loop(&name, None);
                }
            }
        }
    }

    /// 변주는 같은 폴더에서만 찾고, 잇달아 같은 것이 나오지 않으면서 모두 쓰인다.
    #[test]
    fn variants_rotate_without_repeating() {
        let dir = std::env::temp_dir().join(format!("ht-variants-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["shot.wav", "shot_02.wav", "shot_03.wav", "other_02.wav"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let found = variants_beside(&dir.join("shot.wav"), "shot");
        std::fs::remove_dir_all(&dir).unwrap();
        let mut names = vec!["shot".to_owned()];
        names.extend(found.into_iter().map(|(n, _)| n));
        assert_eq!(names, ["shot", "shot_02", "shot_03"]);
        assert!(is_variant("shot_02") && !is_variant("shot") && !is_variant("shot_01"));

        let mut bank = SoundBank::default();
        bank.variants.insert("shot".into(), (names, 0));
        let mut before = String::new();
        let mut seen = HashSet::new();
        for _ in 0..60 {
            let now = bank.next_variant("shot");
            assert_ne!(now, before);
            seen.insert(now.clone());
            before = now;
        }
        assert_eq!(seen.len(), 3);
        assert_eq!(bank.next_variant("alone"), "alone");
    }
}
