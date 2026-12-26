//! 프로시저럴 사운드 합성기 — HyperTrigger 코믹 SF 효과음(SFX) `.wav` 생성.
//!
//! | | |
//! |---|---|
//! | 규격 | 44.1 kHz · 16-bit PCM WAV · 0ms 어택 · 피크 `-1.5 dB` 정규화 |
//! | 구성 | 무기 8종·재장전 4종·전투/속성 반응·이동/파쿠르·적 봇·전리품/UI (총 72종) |
//! | 사용 | `assets/audio/sfx/` 로 내보내거나([`export_all`]), 파일이 없을 때 메모리에서 바로 합성([`synthesize`]) |
//!
//! 외부 오디오 파일(`assets/audio/`)을 덮어쓰면 그 파일이 우선한다.

use std::f32::consts::{PI, TAU};
#[cfg(test)]
use std::path::Path;

/// 샘플링 속도 (Hz).
pub const SAMPLE_RATE: u32 = 44_100;
const SR: f32 = SAMPLE_RATE as f32;
/// 정규화 목표 피크 (`-1.5 dB` 안팎).
const TARGET_PEAK: f32 = 0.84;

/// 내장 프로시저럴 효과음 항목.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub key: &'static str,
    pub subdir: &'static str,
}

/// 생성·내보내기 대상 전체 목록 (72종).
#[cfg(test)]
pub const ALL: &[Entry] = &[
    // ── 무기 (17) ────────────────────────────────────────────────────────────
    Entry {
        key: "wpn_pistol_fire",
        subdir: "weapons",
    },
    Entry {
        key: "wpn_smg_fire",
        subdir: "weapons",
    },
    Entry {
        key: "wpn_assault_rifle_fire",
        subdir: "weapons",
    },
    Entry {
        key: "wpn_shotgun_fire",
        subdir: "weapons",
    },
    Entry {
        key: "wpn_sniper_rifle_fire",
        subdir: "weapons",
    },
    Entry {
        key: "wpn_plasma_rifle_fire",
        subdir: "weapons",
    },
    Entry {
        key: "wpn_grenade_launcher_fire",
        subdir: "weapons",
    },
    Entry {
        key: "wpn_rocket_launcher_fire",
        subdir: "weapons",
    },
    Entry {
        key: "wpn_reload_mag",
        subdir: "weapons",
    },
    Entry {
        key: "wpn_reload_pistol",
        subdir: "weapons",
    },
    Entry {
        key: "wpn_reload_pump_insert",
        subdir: "weapons",
    },
    Entry {
        key: "wpn_reload_pump_rack",
        subdir: "weapons",
    },
    Entry {
        key: "wpn_reload_bolt",
        subdir: "weapons",
    },
    Entry {
        key: "wpn_bolt_cycle",
        subdir: "weapons",
    },
    Entry {
        key: "wpn_dry_fire",
        subdir: "weapons",
    },
    Entry {
        key: "wpn_equip",
        subdir: "weapons",
    },
    Entry {
        key: "wpn_ads_in",
        subdir: "weapons",
    },
    // ── 전투·탄착·속성·반응 (16) ─────────────────────────────────────────────
    Entry {
        key: "hit_body",
        subdir: "combat",
    },
    Entry {
        key: "hit_headshot",
        subdir: "combat",
    },
    Entry {
        key: "hit_shield",
        subdir: "combat",
    },
    Entry {
        key: "shield_break",
        subdir: "combat",
    },
    Entry {
        key: "hit_guard_block",
        subdir: "combat",
    },
    Entry {
        key: "kill_confirm",
        subdir: "combat",
    },
    Entry {
        key: "impact_wall",
        subdir: "combat",
    },
    Entry {
        key: "grenade_bounce",
        subdir: "combat",
    },
    Entry {
        key: "explosion_heavy",
        subdir: "combat",
    },
    Entry {
        key: "status_burn",
        subdir: "combat",
    },
    Entry {
        key: "status_cold",
        subdir: "combat",
    },
    Entry {
        key: "status_shock",
        subdir: "combat",
    },
    Entry {
        key: "status_virus",
        subdir: "combat",
    },
    Entry {
        key: "reaction_explosion",
        subdir: "combat",
    },
    Entry {
        key: "reaction_emp",
        subdir: "combat",
    },
    Entry {
        key: "reaction_radiation",
        subdir: "combat",
    },
    // ── 이동·파쿠르·피격 (14) ────────────────────────────────────────────────
    Entry {
        key: "move_jump",
        subdir: "movement",
    },
    Entry {
        key: "move_air_jump",
        subdir: "movement",
    },
    Entry {
        key: "move_dodge",
        subdir: "movement",
    },
    Entry {
        key: "move_land_soft",
        subdir: "movement",
    },
    Entry {
        key: "move_land_heavy",
        subdir: "movement",
    },
    Entry {
        key: "grapple_fire",
        subdir: "movement",
    },
    Entry {
        key: "grapple_hook",
        subdir: "movement",
    },
    Entry {
        key: "grapple_release",
        subdir: "movement",
    },
    Entry {
        key: "parkour_vault",
        subdir: "movement",
    },
    Entry {
        key: "parkour_mantle",
        subdir: "movement",
    },
    Entry {
        key: "parkour_wall_climb",
        subdir: "movement",
    },
    Entry {
        key: "parkour_wall_kick",
        subdir: "movement",
    },
    Entry {
        key: "player_hurt",
        subdir: "movement",
    },
    Entry {
        key: "player_death",
        subdir: "movement",
    },
    // ── 적 봇 (8) ────────────────────────────────────────────────────────────
    Entry {
        key: "enemy_alert",
        subdir: "enemies",
    },
    Entry {
        key: "enemy_fire_trooper",
        subdir: "enemies",
    },
    Entry {
        key: "enemy_fire_heavy",
        subdir: "enemies",
    },
    Entry {
        key: "enemy_attack_assassin",
        subdir: "enemies",
    },
    Entry {
        key: "enemy_fire_sniper",
        subdir: "enemies",
    },
    Entry {
        key: "enemy_fire_boss",
        subdir: "enemies",
    },
    Entry {
        key: "enemy_die_bot",
        subdir: "enemies",
    },
    Entry {
        key: "enemy_die_boss",
        subdir: "enemies",
    },
    // ── 전리품·성장·UI·정비 (17) ─────────────────────────────────────────────
    Entry {
        key: "loot_drop_common",
        subdir: "ui_loot",
    },
    Entry {
        key: "loot_drop_rare",
        subdir: "ui_loot",
    },
    Entry {
        key: "loot_drop_legendary",
        subdir: "ui_loot",
    },
    Entry {
        key: "loot_pickup",
        subdir: "ui_loot",
    },
    Entry {
        key: "level_up",
        subdir: "ui_loot",
    },
    Entry {
        key: "camp_clear",
        subdir: "ui_loot",
    },
    Entry {
        key: "result_victory",
        subdir: "ui_loot",
    },
    Entry {
        key: "result_defeat",
        subdir: "ui_loot",
    },
    Entry {
        key: "travel_warp",
        subdir: "ui_loot",
    },
    Entry {
        key: "ui_click",
        subdir: "ui_loot",
    },
    Entry {
        key: "ui_back",
        subdir: "ui_loot",
    },
    Entry {
        key: "ui_error",
        subdir: "ui_loot",
    },
    Entry {
        key: "ui_lock",
        subdir: "ui_loot",
    },
    Entry {
        key: "mod_attach",
        subdir: "ui_loot",
    },
    Entry {
        key: "mod_detach",
        subdir: "ui_loot",
    },
    Entry {
        key: "mod_fuse",
        subdir: "ui_loot",
    },
    Entry {
        key: "weapon_dismantle",
        subdir: "ui_loot",
    },
];

/// 전체 효과음을 `<audio_root>/sfx/<subdir>/<key>.wav` 로 저장한다.
///
/// # Errors
/// 폴더 생성이나 파일 쓰기에 실패하면.
#[cfg(test)]
pub fn export_all(audio_root: &Path) -> Result<usize, String> {
    let mut count = 0;
    for entry in ALL {
        let dir = audio_root.join("sfx").join(entry.subdir);
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let path = dir.join(format!("{}.wav", entry.key));
        let bytes =
            synthesize(entry.key).ok_or_else(|| format!("합성 규칙 없음: {}", entry.key))?;
        std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        count += 1;
    }
    Ok(count)
}

/// 키 이름에 맞는 16-bit PCM WAV 바이트를 합성한다.
#[must_use]
pub fn synthesize(key: &str) -> Option<Vec<u8>> {
    let bytes = match key {
        // ── 무기 발사 ──
        "wpn_pistol_fire" => sfx_gunshot(0.24, 190.0, 55.0, 2600.0, 1.3, 2.2, 0.042, 11),
        "wpn_smg_fire" => sfx_gunshot(0.16, 260.0, 82.0, 3400.0, 1.4, 2.0, 0.028, 12),
        "wpn_assault_rifle_fire" => sfx_gunshot(0.25, 165.0, 48.0, 2100.0, 1.1, 2.6, 0.050, 13),
        "wpn_shotgun_fire" => sfx_shotgun(),
        "wpn_sniper_rifle_fire" => sfx_sniper(),
        "wpn_plasma_rifle_fire" => sfx_plasma(),
        "wpn_grenade_launcher_fire" => sfx_grenade_launcher(),
        "wpn_rocket_launcher_fire" => sfx_rocket_launcher(),
        // ── 재장전·조작 ──
        "wpn_reload_mag" => sfx_reload_mag(),
        "wpn_reload_pistol" => sfx_reload_pistol(),
        "wpn_reload_pump_insert" => sfx_click_burst(0.18, &[0.0, 0.055], &[1800.0, 2900.0], 21),
        "wpn_reload_pump_rack" => sfx_pump_rack(),
        "wpn_reload_bolt" => sfx_reload_bolt(),
        "wpn_bolt_cycle" => sfx_bolt_cycle(),
        "wpn_dry_fire" => sfx_click_burst(0.09, &[0.0], &[3600.0], 22),
        "wpn_equip" => sfx_equip(),
        "wpn_ads_in" => sfx_ads_in(),
        // ── 전투·피격·폭발 ──
        "hit_body" => sfx_hit_body(),
        "hit_headshot" => sfx_hit_headshot(),
        "hit_shield" => sfx_hit_shield(),
        "shield_break" => sfx_shield_break(),
        "hit_guard_block" => sfx_guard_block(),
        "kill_confirm" => sfx_kill_confirm(),
        "impact_wall" => sfx_impact_wall(),
        "grenade_bounce" => sfx_grenade_bounce(),
        "explosion_heavy" => sfx_explosion(1.05, 135.0, 26.0, 950.0, 3.2, 31),
        // ── 속성 상태·반응 ──
        "status_burn" => sfx_status_burn(),
        "status_cold" => sfx_status_cold(),
        "status_shock" => sfx_status_shock(),
        "status_virus" => sfx_status_virus(),
        "reaction_explosion" => sfx_reaction_explosion(),
        "reaction_emp" => sfx_reaction_emp(),
        "reaction_radiation" => sfx_reaction_radiation(),
        // ── 이동·파쿠르·피격 ──
        "move_jump" => sfx_whoosh(0.18, 220.0, 780.0, 1.4, 0.06, 41),
        "move_air_jump" => sfx_air_jump(),
        "move_dodge" => sfx_dodge(),
        "move_land_soft" => sfx_thud(0.14, 120.0, 42.0, 600.0, 43),
        "move_land_heavy" => sfx_thud(0.32, 145.0, 30.0, 950.0, 44),
        "grapple_fire" => sfx_grapple_fire(),
        "grapple_hook" => sfx_grapple_hook(),
        "grapple_release" => sfx_whoosh(0.16, 1500.0, 420.0, 2.2, 0.05, 47),
        "parkour_vault" => sfx_whoosh(0.22, 340.0, 1100.0, 1.8, 0.07, 48),
        "parkour_mantle" => sfx_parkour_mantle(),
        "parkour_wall_climb" => sfx_whoosh(0.24, 280.0, 900.0, 1.5, 0.08, 49),
        "parkour_wall_kick" => sfx_wall_kick(),
        "player_hurt" => sfx_player_hurt(),
        "player_death" => sfx_player_death(),
        // ── 적 봇 ──
        "enemy_alert" => sfx_enemy_alert(),
        "enemy_fire_trooper" => sfx_enemy_trooper(),
        "enemy_fire_heavy" => sfx_enemy_heavy(),
        "enemy_attack_assassin" => sfx_assassin_slash(),
        "enemy_fire_sniper" => sfx_enemy_sniper(),
        "enemy_fire_boss" => sfx_explosion(0.60, 160.0, 34.0, 1250.0, 2.8, 55),
        "enemy_die_bot" => sfx_enemy_die_bot(),
        "enemy_die_boss" => sfx_enemy_die_boss(),
        // ── 전리품·성장·UI ──
        "loot_drop_common" => sfx_loot_common(),
        "loot_drop_rare" => sfx_loot_rare(),
        "loot_drop_legendary" => sfx_loot_legendary(),
        "loot_pickup" => sfx_loot_pickup(),
        "level_up" => sfx_level_up(),
        "camp_clear" => sfx_camp_clear(),
        "result_victory" => sfx_result_victory(),
        "result_defeat" => sfx_result_defeat(),
        "travel_warp" => sfx_travel_warp(),
        "ui_click" => sfx_ui_click(),
        "ui_back" => sfx_ui_back(),
        "ui_error" => sfx_ui_error(),
        "ui_lock" => sfx_click_burst(0.14, &[0.0, 0.045], &[2400.0, 3400.0], 71),
        "mod_attach" => sfx_mod_attach(),
        "mod_detach" => sfx_click_burst(0.16, &[0.0, 0.05], &[2800.0, 1400.0], 72),
        "mod_fuse" => sfx_mod_fuse(),
        "weapon_dismantle" => sfx_weapon_dismantle(),
        _ => return None,
    };
    Some(bytes)
}

// ── DSP 기초 도구 ────────────────────────────────────────────────────────────

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xA076_1D64_78BD_642F)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// `-1.0..=1.0` 백색 잡음.
    fn noise(&mut self) -> f32 {
        let u = (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32;
        u * 2.0 - 1.0
    }
}

/// 상태 변수 필터 (LP / BP / HP).
struct Svf {
    low: f32,
    band: f32,
}

impl Svf {
    fn new() -> Self {
        Self {
            low: 0.0,
            band: 0.0,
        }
    }

    fn step(&mut self, input: f32, cutoff_hz: f32, q: f32) -> (f32, f32, f32) {
        let f = (2.0 * (PI * cutoff_hz.clamp(25.0, SR * 0.42) / SR).sin()).min(0.92);
        let damp = (1.0 / q.max(0.55)).clamp(0.15, 1.8);
        let high = input - self.low - damp * self.band;
        self.band += f * high;
        self.low += f * self.band;
        (self.low, self.band, high)
    }
}

fn env_exp(t: f32, attack: f32, tau: f32) -> f32 {
    if t < 0.0 {
        return 0.0;
    }
    let a = if attack > 1e-5 && t < attack {
        t / attack
    } else {
        1.0
    };
    a * (-t / tau.max(1e-4)).exp()
}

fn soft_clip(x: f32, drive: f32) -> f32 {
    let d = drive.max(0.1);
    (x * d).tanh() / d.tanh().max(1e-4)
}

fn lerp(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k.clamp(0.0, 1.0)
}

/// 모노 샘플을 정규화해 16-bit PCM WAV 바이트로 만든다.
fn render_mono(secs: f32, mut synth: impl FnMut(f32, f32) -> f32) -> Vec<u8> {
    let len = (secs * SR).round().max(1.0) as usize;
    let dt = 1.0 / SR;
    let mut buf = Vec::with_capacity(len);
    let fade = (0.004 * SR) as usize;
    for i in 0..len {
        let t = i as f32 * dt;
        let mut s = synth(t, dt);
        if i + fade >= len {
            let k = (len - 1 - i) as f32 / fade.max(1) as f32;
            s *= k;
        }
        buf.push(if s.is_finite() { s } else { 0.0 });
    }
    normalize(&mut buf);
    encode_wav(&buf, 1)
}

/// 스테레오 샘플을 정규화해 16-bit PCM WAV 바이트로 만든다.
fn render_stereo(secs: f32, mut synth: impl FnMut(f32, f32) -> (f32, f32)) -> Vec<u8> {
    let len = (secs * SR).round().max(1.0) as usize;
    let dt = 1.0 / SR;
    let mut buf = Vec::with_capacity(len * 2);
    let fade = (0.006 * SR) as usize;
    for i in 0..len {
        let t = i as f32 * dt;
        let (mut l, mut r) = synth(t, dt);
        if i + fade >= len {
            let k = (len - 1 - i) as f32 / fade.max(1) as f32;
            l *= k;
            r *= k;
        }
        buf.push(if l.is_finite() { l } else { 0.0 });
        buf.push(if r.is_finite() { r } else { 0.0 });
    }
    normalize(&mut buf);
    encode_wav(&buf, 2)
}

fn normalize(buf: &mut [f32]) {
    let peak = buf.iter().fold(0.0_f32, |m, &x| m.max(x.abs()));
    if peak > 1e-6 {
        let gain = TARGET_PEAK / peak;
        for x in buf {
            *x = (*x * gain).clamp(-0.98, 0.98);
        }
    }
}

fn encode_wav(samples: &[f32], channels: u16) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let byte_rate = SAMPLE_RATE * u32::from(channels) * 2;
    let block_align = channels * 2;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

// ── 무기 사운드 ──────────────────────────────────────────────────────────────

#[allow(clippy::too_many_arguments)]
fn sfx_gunshot(
    secs: f32,
    f_start: f32,
    f_end: f32,
    cutoff: f32,
    q: f32,
    drive: f32,
    tail: f32,
    seed: u64,
) -> Vec<u8> {
    let mut rng = Rng::new(seed);
    let mut f_crack = Svf::new();
    let mut f_body = Svf::new();
    let mut phase = 0.0_f32;
    render_mono(secs, |t, dt| {
        let freq = f_end + (f_start - f_end) * (-t / 0.028).exp();
        phase += TAU * freq * dt;
        let punch = phase.sin() * env_exp(t, 0.0, 0.055) * 1.1;
        let n = rng.noise();
        let (_, crack, hp) = f_crack.step(n, cutoff * (-t * 4.0).exp().max(0.28), q);
        let (body, _, _) = f_body.step(n, 720.0, 0.9);
        let snap = hp * env_exp(t, 0.0, 0.009) * 1.1;
        let mid = crack * env_exp(t, 0.0, tail) * 0.95;
        let low = body * env_exp(t, 0.0, tail * 1.3) * 0.75;
        // 짧은 기계 볼트 찰칵
        let mech = ((t - 0.022) * TAU * 2200.0).sin() * env_exp(t - 0.022, 0.0, 0.012) * 0.22;
        soft_clip(punch + snap + mid + low + mech, drive)
    })
}

fn sfx_shotgun() -> Vec<u8> {
    let mut rng = Rng::new(14);
    let mut f_low = Svf::new();
    let mut f_mid = Svf::new();
    let mut ph1 = 0.0_f32;
    let mut ph2 = 0.0_f32;
    render_stereo(0.55, |t, dt| {
        let f = 36.0 + 130.0 * (-t / 0.045).exp();
        ph1 += TAU * f * dt;
        ph2 += TAU * (f * 1.52) * dt;
        let boom = (ph1.sin() + 0.45 * ph2.sin()) * env_exp(t, 0.0, 0.13) * 1.3;
        let n1 = rng.noise();
        let n2 = rng.noise();
        let (lp, _, _) = f_low.step(n1, 520.0 * (-t * 2.5).exp().max(0.25), 0.9);
        let (_, bp, hp) = f_mid.step(n2, 2200.0 * (-t * 3.0).exp().max(0.2), 1.0);
        let blast = lp * env_exp(t, 0.0, 0.16) * 1.2 + hp * env_exp(t, 0.0, 0.025) * 1.1;
        let spread = bp * env_exp(t, 0.0, 0.11) * 0.85;
        let l = soft_clip(boom + blast + spread, 3.0);
        let r = soft_clip(boom + blast - spread * 0.6 + lp * 0.3, 3.0);
        (l, r)
    })
}

fn sfx_sniper() -> Vec<u8> {
    let mut rng = Rng::new(15);
    let mut f1 = Svf::new();
    let mut f2 = Svf::new();
    let mut ph = 0.0_f32;
    render_stereo(0.68, |t, dt| {
        let freq = 42.0 + 240.0 * (-t / 0.032).exp();
        ph += TAU * freq * dt;
        let sub = ph.sin() * env_exp(t, 0.0, 0.16) * 1.25;
        let n = rng.noise();
        let (_, crack, hp) = f1.step(n, 3800.0 * (-t * 2.8).exp().max(0.15), 1.3);
        let (tail_lp, _, _) = f2.step(rng.noise(), 900.0 * (-t * 1.8).exp().max(0.2), 0.8);
        // 초음속 채찍 크랙
        let whip = hp * env_exp(t, 0.0, 0.022) * 1.45 + crack * env_exp(t, 0.0, 0.09) * 1.0;
        let ring = (t * TAU * 1420.0).sin() * env_exp(t, 0.0, 0.08) * 0.25;
        let tail = tail_lp * env_exp(t - 0.04, 0.02, 0.22) * 0.65;
        let l = soft_clip(sub + whip + ring + tail, 3.2);
        let r = soft_clip(sub + whip * 0.92 - ring + tail * 1.08, 3.2);
        (l, r)
    })
}

fn sfx_plasma() -> Vec<u8> {
    let mut rng = Rng::new(16);
    let mut filt = Svf::new();
    let mut ph_c = 0.0_f32;
    let mut ph_m = 0.0_f32;
    render_mono(0.30, |t, dt| {
        let f = 140.0 + 1350.0 * (-t / 0.055).exp();
        ph_c += TAU * f * dt;
        ph_m += TAU * (f * 2.35) * dt;
        let fm = (ph_c + 2.4 * env_exp(t, 0.0, 0.08) * ph_m.sin()).sin();
        let (_, zap, _) = filt.step(rng.noise(), 2600.0 * (-t * 5.0).exp().max(0.3), 2.5);
        let core = fm * env_exp(t, 0.001, 0.085) * 1.1;
        let thump = (t * TAU * (90.0 + 140.0 * (-t / 0.025).exp())).sin() * env_exp(t, 0.0, 0.045);
        soft_clip(core + zap * env_exp(t, 0.0, 0.06) * 0.65 + thump * 0.6, 2.2)
    })
}

fn sfx_grenade_launcher() -> Vec<u8> {
    let mut rng = Rng::new(17);
    let mut filt = Svf::new();
    let mut ph = 0.0_f32;
    render_mono(0.42, |t, dt| {
        // 유탄 발사관 특유의 통통 울리는 "뻥!(Thoomp)"
        let f = 68.0 + 175.0 * (-t / 0.055).exp();
        ph += TAU * f * dt;
        let tube = (ph.sin() + 0.35 * (ph * 2.02).sin()) * env_exp(t, 0.002, 0.12) * 1.3;
        let (_, air, _) = filt.step(rng.noise(), 680.0 + 600.0 * (-t * 6.0).exp(), 2.2);
        let pop = air * env_exp(t, 0.0, 0.07) * 0.9;
        let latch = (t * TAU * 1650.0).sin() * env_exp(t, 0.0, 0.015) * 0.3;
        soft_clip(tube + pop + latch, 2.0)
    })
}

fn sfx_rocket_launcher() -> Vec<u8> {
    let mut rng = Rng::new(18);
    let mut f_roar = Svf::new();
    let mut f_hiss = Svf::new();
    let mut ph = 0.0_f32;
    render_stereo(0.78, |t, dt| {
        let f = 45.0 + 135.0 * (-t / 0.07).exp();
        ph += TAU * f * dt;
        let ignite = ph.sin() * env_exp(t, 0.002, 0.14) * 1.1;
        let n1 = rng.noise();
        let n2 = rng.noise();
        let (roar, _, _) = f_roar.step(n1, 650.0 + 900.0 * (-t * 2.2).exp(), 1.1);
        let (_, hiss, _) = f_hiss.step(n2, 2200.0 + 1600.0 * (-t * 1.5).exp(), 1.4);
        let whoosh = roar * env_exp(t, 0.015, 0.28) * 1.15 + hiss * env_exp(t, 0.03, 0.30) * 0.75;
        let l = soft_clip(ignite + whoosh, 2.5);
        let r = soft_clip(
            ignite + whoosh * 0.9 + hiss * env_exp(t, 0.04, 0.25) * 0.3,
            2.5,
        );
        (l, r)
    })
}

fn sfx_click_burst(secs: f32, times: &[f32], freqs: &[f32], seed: u64) -> Vec<u8> {
    let mut rng = Rng::new(seed);
    let mut filt = Svf::new();
    render_mono(secs, |t, _| {
        let n = rng.noise();
        let mut sum = 0.0_f32;
        for (&at, &freq) in times.iter().zip(freqs) {
            let dt = t - at;
            if dt >= 0.0 {
                let (_, bp, _) = filt.step(n, freq, 2.5);
                let tone = (dt * TAU * freq).sin() * 0.45 + (dt * TAU * freq * 1.67).sin() * 0.25;
                sum += (tone + bp * 0.9) * env_exp(dt, 0.0, 0.016);
            }
        }
        soft_clip(sum, 1.8)
    })
}

fn sfx_reload_mag() -> Vec<u8> {
    // 0.05 탄창 분리 → 0.75 탄창 삽입 → 1.25 노리쇠 당김
    let mut rng = Rng::new(23);
    let mut filt = Svf::new();
    render_mono(1.55, |t, _| {
        let n = rng.noise();
        let mut s = 0.0;
        // 분리 슬라이드
        let (_, bp1, _) = filt.step(n, 1600.0, 2.0);
        s += bp1 * env_exp(t - 0.03, 0.005, 0.045) * 0.7;
        s += ((t - 0.03) * TAU * 1900.0).sin() * env_exp(t - 0.03, 0.0, 0.015) * 0.45;
        // 탄창 삽입 철컥
        let t2 = t - 0.72;
        if t2 >= 0.0 {
            s += ((t2 * TAU * 280.0).sin() * 0.7 + (t2 * TAU * 2350.0).sin() * 0.5)
                * env_exp(t2, 0.0, 0.025);
            s += bp1 * env_exp(t2, 0.0, 0.035) * 0.9;
        }
        // 노리쇠 당김-전진
        let t3 = t - 1.16;
        if t3 >= 0.0 {
            s += ((t3 * TAU * 1850.0).sin() * 0.5 + bp1 * 0.7) * env_exp(t3, 0.0, 0.032);
        }
        let t4 = t - 1.30;
        if t4 >= 0.0 {
            s += ((t4 * TAU * 2900.0).sin() * 0.6 + (t4 * TAU * 540.0).sin() * 0.5 + bp1 * 0.8)
                * env_exp(t4, 0.0, 0.025);
        }
        soft_clip(s, 1.9)
    })
}

fn sfx_reload_pistol() -> Vec<u8> {
    let mut rng = Rng::new(24);
    let mut filt = Svf::new();
    render_mono(1.12, |t, _| {
        let (_, bp, _) = filt.step(rng.noise(), 2400.0, 2.4);
        let mut s = 0.0;
        for &(at, f1, f2, tau) in &[
            (0.02_f32, 2600.0, 1200.0, 0.020),
            (0.54, 620.0, 2900.0, 0.024),
            (0.86, 3300.0, 1950.0, 0.022),
        ] {
            let dt = t - at;
            if dt >= 0.0 {
                s += ((dt * TAU * f1).sin() * 0.55 + (dt * TAU * f2).sin() * 0.4 + bp * 0.85)
                    * env_exp(dt, 0.0, tau);
            }
        }
        soft_clip(s, 1.9)
    })
}

fn sfx_pump_rack() -> Vec<u8> {
    let mut rng = Rng::new(25);
    let mut filt = Svf::new();
    render_mono(0.42, |t, _| {
        let (_, bp, _) = filt.step(rng.noise(), 1950.0, 2.2);
        let mut s = 0.0;
        // 철컥 (뒤로)
        let t1 = t;
        s += ((t1 * TAU * 1550.0).sin() * 0.45 + (t1 * TAU * 420.0).sin() * 0.5 + bp * 1.1)
            * env_exp(t1, 0.002, 0.045);
        // 철컥 (앞으로)
        let t2 = t - 0.16;
        if t2 >= 0.0 {
            s += ((t2 * TAU * 2350.0).sin() * 0.55 + (t2 * TAU * 560.0).sin() * 0.55 + bp * 1.1)
                * env_exp(t2, 0.001, 0.042);
        }
        soft_clip(s, 2.2)
    })
}

fn sfx_bolt_cycle() -> Vec<u8> {
    let mut rng = Rng::new(26);
    let mut filt = Svf::new();
    render_mono(0.52, |t, _| {
        let (_, bp, _) = filt.step(rng.noise(), 2700.0, 2.8);
        let mut s = 0.0;
        for &(at, freq, tau) in &[
            (0.01_f32, 2400.0, 0.022),
            (0.11, 1650.0, 0.038),
            (0.27, 2100.0, 0.032),
            (0.37, 3200.0, 0.022),
        ] {
            let dt = t - at;
            if dt >= 0.0 {
                s += ((dt * TAU * freq).sin() * 0.55
                    + (dt * TAU * freq * 0.48).sin() * 0.35
                    + bp * 0.85)
                    * env_exp(dt, 0.0, tau);
            }
        }
        soft_clip(s, 2.0)
    })
}

fn sfx_reload_bolt() -> Vec<u8> {
    let mut rng = Rng::new(27);
    let mut filt = Svf::new();
    render_mono(1.9, |t, _| {
        let (_, bp, _) = filt.step(rng.noise(), 2100.0, 2.4);
        let mut s = 0.0;
        for &(at, freq, tau) in &[
            (0.04_f32, 1800.0, 0.035),
            (0.55, 1300.0, 0.04),
            (1.10, 480.0, 0.045),
            (1.45, 2200.0, 0.035),
            (1.64, 3100.0, 0.028),
        ] {
            let dt = t - at;
            if dt >= 0.0 {
                s += ((dt * TAU * freq).sin() * 0.55 + bp * 0.9) * env_exp(dt, 0.0, tau);
            }
        }
        soft_clip(s, 2.0)
    })
}

fn sfx_equip() -> Vec<u8> {
    let mut rng = Rng::new(28);
    let mut filt = Svf::new();
    render_mono(0.24, |t, _| {
        let (_, bp, _) = filt.step(rng.noise(), lerp(900.0, 2600.0, t / 0.2), 1.8);
        let rustle = bp * env_exp(t, 0.015, 0.07) * 0.8;
        let snap_t = t - 0.095;
        let snap = if snap_t >= 0.0 {
            ((snap_t * TAU * 2400.0).sin() * 0.55 + (snap_t * TAU * 1100.0).sin() * 0.35)
                * env_exp(snap_t, 0.0, 0.018)
        } else {
            0.0
        };
        soft_clip(rustle + snap, 1.8)
    })
}

fn sfx_ads_in() -> Vec<u8> {
    let mut rng = Rng::new(29);
    let mut filt = Svf::new();
    let mut ph = 0.0_f32;
    render_mono(0.14, |t, dt| {
        let f = lerp(680.0, 1240.0, t / 0.12);
        ph += TAU * f * dt;
        let (_, bp, _) = filt.step(rng.noise(), 1500.0, 1.5);
        let chirp = ph.sin() * env_exp(t, 0.005, 0.045) * 0.45;
        let cloth = bp * env_exp(t, 0.005, 0.04) * 0.5;
        soft_clip(chirp + cloth, 1.5)
    })
}

// ── 전투·피격·속성·반응 ──────────────────────────────────────────────────────

fn sfx_hit_body() -> Vec<u8> {
    let mut rng = Rng::new(30);
    let mut filt = Svf::new();
    render_mono(0.095, |t, _| {
        let (_, bp, _) = filt.step(rng.noise(), 2200.0, 2.2);
        let tick = (t * TAU * 1550.0).sin() * env_exp(t, 0.0, 0.018) * 0.7;
        let thump = (t * TAU * 280.0).sin() * env_exp(t, 0.0, 0.022) * 0.6;
        soft_clip(tick + thump + bp * env_exp(t, 0.0, 0.02) * 0.8, 2.0)
    })
}

fn sfx_hit_headshot() -> Vec<u8> {
    // 1.5배 헤드샷 — 쾌감 극대화 금속 딩 + 날카로운 크랙
    let mut rng = Rng::new(32);
    let mut filt = Svf::new();
    render_stereo(0.24, |t, _| {
        let (_, _, hp) = filt.step(rng.noise(), 3600.0, 1.6);
        let crack = hp * env_exp(t, 0.0, 0.014) * 0.9;
        let bell_l = (t * TAU * 1760.0).sin() * 0.65
            + (t * TAU * 2637.0).sin() * 0.45
            + (t * TAU * 3520.0).sin() * 0.30;
        let bell_r = (t * TAU * 1768.0).sin() * 0.65
            + (t * TAU * 2645.0).sin() * 0.45
            + (t * TAU * 3510.0).sin() * 0.30;
        let env = env_exp(t, 0.0, 0.075);
        let punch = (t * TAU * 220.0).sin() * env_exp(t, 0.0, 0.025) * 0.55;
        (
            soft_clip(bell_l * env + crack + punch, 1.8),
            soft_clip(bell_r * env + crack + punch, 1.8),
        )
    })
}

fn sfx_hit_shield() -> Vec<u8> {
    let mut ph1 = 0.0_f32;
    let mut ph2 = 0.0_f32;
    render_mono(0.18, |t, dt| {
        let f = 920.0 + 750.0 * (-t / 0.04).exp();
        ph1 += TAU * f * dt;
        ph2 += TAU * (f * 1.414) * dt;
        let ripple = (ph1 + 1.8 * ph2.sin()).sin() * env_exp(t, 0.0, 0.055);
        soft_clip(ripple, 1.8)
    })
}

fn sfx_shield_break() -> Vec<u8> {
    let mut rng = Rng::new(33);
    let mut filt = Svf::new();
    let mut ph = 0.0_f32;
    render_stereo(0.48, |t, dt| {
        let f = 1400.0 * (-t * 4.5).exp() + 120.0;
        ph += TAU * f * dt;
        let down = ph.sin() * env_exp(t, 0.0, 0.16) * 0.85;
        let (_, _, hp) = filt.step(rng.noise(), 4200.0, 1.8);
        // 산산조각 크리스탈 스파크
        let shards =
            ((t * TAU * 3100.0).sin() + (t * TAU * 4680.0).sin() + (t * TAU * 5920.0).sin())
                * env_exp(t, 0.0, 0.09)
                * 0.38;
        let burst = hp * env_exp(t, 0.0, 0.07) * 0.9;
        (
            soft_clip(down + shards + burst, 2.2),
            soft_clip(down - shards * 0.8 + burst, 2.2),
        )
    })
}

fn sfx_guard_block() -> Vec<u8> {
    // 방패 봇 정면 방어 — 둔탁하고 단단한 "깡!"
    let mut rng = Rng::new(34);
    let mut filt = Svf::new();
    render_mono(0.22, |t, _| {
        let (_, bp, _) = filt.step(rng.noise(), 1300.0, 3.0);
        let clang = (t * TAU * 490.0).sin() * 0.7
            + (t * TAU * 782.0).sin() * 0.55
            + (t * TAU * 1240.0).sin() * 0.35;
        soft_clip((clang + bp * 0.6) * env_exp(t, 0.0, 0.065), 2.4)
    })
}

fn sfx_kill_confirm() -> Vec<u8> {
    render_stereo(0.26, |t, _| {
        let punch =
            (t * TAU * (110.0 + 90.0 * (-t / 0.025).exp())).sin() * env_exp(t, 0.0, 0.045) * 0.7;
        let n1 = (t * TAU * 880.0).sin() * env_exp(t, 0.0, 0.055) * 0.55;
        let t2 = t - 0.055;
        let n2 = if t2 >= 0.0 {
            ((t2 * TAU * 1318.5).sin() * 0.6 + (t2 * TAU * 2637.0).sin() * 0.25)
                * env_exp(t2, 0.0, 0.085)
        } else {
            0.0
        };
        (
            soft_clip(punch + n1 + n2, 1.5),
            soft_clip(punch + n1 * 0.9 + n2 * 1.1, 1.5),
        )
    })
}

fn sfx_impact_wall() -> Vec<u8> {
    let mut rng = Rng::new(35);
    let mut filt = Svf::new();
    render_mono(0.14, |t, _| {
        let (lp, bp, _) = filt.step(rng.noise(), 1800.0 * (-t * 7.0).exp().max(0.25), 1.4);
        soft_clip((lp * 0.7 + bp * 1.0) * env_exp(t, 0.0, 0.032), 2.0)
    })
}

fn sfx_grenade_bounce() -> Vec<u8> {
    let mut rng = Rng::new(36);
    let mut filt = Svf::new();
    render_mono(0.18, |t, _| {
        let (_, bp, _) = filt.step(rng.noise(), 2200.0, 3.0);
        let hollow = (t * TAU * 620.0).sin() * 0.7 + (t * TAU * 1490.0).sin() * 0.45;
        soft_clip((hollow + bp * 0.4) * env_exp(t, 0.0, 0.048), 1.8)
    })
}

fn sfx_explosion(
    secs: f32,
    f_start: f32,
    f_end: f32,
    cutoff: f32,
    drive: f32,
    seed: u64,
) -> Vec<u8> {
    let mut rng = Rng::new(seed);
    let mut fl = Svf::new();
    let mut fr = Svf::new();
    let mut ph = 0.0_f32;
    render_stereo(secs, |t, dt| {
        let f = f_end + (f_start - f_end) * (-t / 0.09).exp();
        ph += TAU * f * dt;
        let sub = ph.sin() * env_exp(t, 0.0, 0.28) * 1.4;
        let cut = cutoff * (-t * 2.2).exp().max(0.14);
        let (ll, _, hl) = fl.step(rng.noise(), cut, 0.9);
        let (lr, _, hr) = fr.step(rng.noise(), cut * 1.08, 0.9);
        let roar_l = ll * env_exp(t, 0.003, 0.34) * 1.3 + hl * env_exp(t, 0.0, 0.035) * 1.1;
        let roar_r = lr * env_exp(t, 0.003, 0.34) * 1.3 + hr * env_exp(t, 0.0, 0.035) * 1.1;
        (
            soft_clip(sub + roar_l, drive),
            soft_clip(sub + roar_r, drive),
        )
    })
}

fn sfx_status_burn() -> Vec<u8> {
    let mut rng = Rng::new(37);
    let mut filt = Svf::new();
    render_mono(0.42, |t, _| {
        let (_, bp, hp) = filt.step(rng.noise(), 950.0 + 1800.0 * (-t * 4.0).exp(), 1.3);
        let crackle = if rng.noise() > 0.88 { hp * 1.4 } else { 0.0 };
        let whoosh = bp * env_exp(t, 0.015, 0.14) * 1.1;
        soft_clip(whoosh + crackle * env_exp(t, 0.0, 0.2), 1.9)
    })
}

fn sfx_status_cold() -> Vec<u8> {
    let mut rng = Rng::new(38);
    let mut filt = Svf::new();
    render_stereo(0.45, |t, _| {
        let (_, _, hp) = filt.step(rng.noise(), 5200.0, 2.2);
        let ice = ((t * TAU * 2793.0).sin() * 0.45
            + (t * TAU * 3729.0).sin() * 0.40
            + (t * TAU * 4978.0).sin() * 0.35)
            * env_exp(t, 0.005, 0.15);
        let frost = hp * env_exp(t, 0.01, 0.11) * 0.6;
        (
            soft_clip(ice + frost, 1.5),
            soft_clip(ice * 0.9 - frost * 0.7, 1.5),
        )
    })
}

fn sfx_status_shock() -> Vec<u8> {
    let mut rng = Rng::new(39);
    let mut filt = Svf::new();
    let mut ph = 0.0_f32;
    render_mono(0.38, |t, dt| {
        let jitter = 1.0 + 0.35 * (t * TAU * 52.0).sin();
        ph += TAU * 540.0 * jitter * dt;
        let (_, bp, _) = filt.step(rng.noise(), 3800.0, 2.5);
        let arc = ((ph.sin() * 3.0).tanh() * 0.65 + bp * 0.9) * env_exp(t, 0.0, 0.12);
        soft_clip(arc, 2.4)
    })
}

fn sfx_status_virus() -> Vec<u8> {
    let mut ph = 0.0_f32;
    render_mono(0.42, |t, dt| {
        let wobble = 260.0 + 180.0 * (t * TAU * 19.0).sin() + 120.0 * (t * TAU * 31.0).cos();
        ph += TAU * wobble * dt;
        let acid = (ph.sin() + 0.45 * (ph * 2.7).sin()) * env_exp(t, 0.01, 0.15);
        soft_clip(acid, 2.2)
    })
}

fn sfx_reaction_explosion() -> Vec<u8> {
    // 화상 + 물리 — 일반 폭발보다 선명하고 강렬한 기폭 충격파
    let mut rng = Rng::new(40);
    let mut fl = Svf::new();
    let mut fr = Svf::new();
    let mut ph = 0.0_f32;
    render_stereo(0.88, |t, dt| {
        let f = 28.0 + 210.0 * (-t / 0.065).exp();
        ph += TAU * f * dt;
        let sub = ph.sin() * env_exp(t, 0.0, 0.28) * 1.5;
        let cut = 2400.0 * (-t * 2.5).exp().max(0.15);
        let (ll, bl, hl) = fl.step(rng.noise(), cut, 1.2);
        let (lr, br, hr) = fr.step(rng.noise(), cut * 1.1, 1.2);
        let pop = (hl + bl) * env_exp(t, 0.0, 0.045) * 1.3;
        let fire = ll * env_exp(t, 0.005, 0.30) * 1.2;
        let chime = (t * TAU * 1046.5).sin() * env_exp(t, 0.0, 0.08) * 0.4;
        (
            soft_clip(sub + pop + fire + chime, 3.2),
            soft_clip(
                sub + (hr + br) * env_exp(t, 0.0, 0.045) * 1.3 + lr * env_exp(t, 0.005, 0.30) * 1.2
                    - chime * 0.5,
                3.2,
            ),
        )
    })
}

fn sfx_reaction_emp() -> Vec<u8> {
    // 감전 + 바이러스 — 6m 자기장 베이스 드롭 + 전기 방전 + 글리치
    let mut rng = Rng::new(41);
    let mut filt = Svf::new();
    let mut ph = 0.0_f32;
    render_stereo(0.92, |t, dt| {
        let f = 32.0 + 460.0 * (-t / 0.14).exp();
        ph += TAU * f * dt;
        let drop = ph.sin() * env_exp(t, 0.0, 0.34) * 1.35;
        let glitch = if ((t * 48.0) as u32).is_multiple_of(3) {
            (t * TAU * 1920.0).sin() * 0.45
        } else {
            (t * TAU * 860.0).sin() * 0.35
        } * env_exp(t, 0.0, 0.25);
        let (_, zap, _) = filt.step(rng.noise(), 3200.0 * (-t * 2.0).exp().max(0.2), 2.5);
        let spark = zap * env_exp(t, 0.0, 0.18) * 0.9;
        (
            soft_clip(drop + glitch + spark, 2.6),
            soft_clip(drop - glitch * 0.8 + spark * 1.1, 2.6),
        )
    })
}

fn sfx_reaction_radiation() -> Vec<u8> {
    // 감전 + 불 — 플라즈마 파동 + 가이거 카운터 틱
    let mut rng = Rng::new(42);
    let mut filt = Svf::new();
    let mut ph1 = 0.0_f32;
    let mut ph2 = 0.0_f32;
    render_stereo(0.88, |t, dt| {
        let f = 85.0 + 380.0 * (-t / 0.18).exp();
        ph1 += TAU * f * dt;
        ph2 += TAU * (f * 1.618) * dt;
        let wave = (ph1 + 2.8 * env_exp(t, 0.0, 0.3) * ph2.sin()).sin() * env_exp(t, 0.003, 0.32);
        // 가이거 카운터 랜덤 틱
        let geiger = if rng.noise() > 0.965 {
            rng.noise() * 1.5 * env_exp(t, 0.0, 0.45)
        } else {
            0.0
        };
        let (_, sizzle, _) = filt.step(rng.noise(), 4000.0, 1.5);
        let s = wave * 1.1 + sizzle * env_exp(t, 0.0, 0.24) * 0.65;
        (
            soft_clip(s + geiger, 2.4),
            soft_clip(s * 0.95 - geiger, 2.4),
        )
    })
}

// ── 이동·파쿠르·피격 ─────────────────────────────────────────────────────────

fn sfx_whoosh(secs: f32, f0: f32, f1: f32, q: f32, tau: f32, seed: u64) -> Vec<u8> {
    let mut rng = Rng::new(seed);
    let mut filt = Svf::new();
    render_mono(secs, |t, _| {
        let k = (t / secs).clamp(0.0, 1.0);
        let (_, bp, _) = filt.step(rng.noise(), lerp(f0, f1, k), q);
        soft_clip(bp * env_exp(t, 0.012, tau), 1.6)
    })
}

fn sfx_air_jump() -> Vec<u8> {
    let mut rng = Rng::new(45);
    let mut filt = Svf::new();
    let mut ph = 0.0_f32;
    render_mono(0.28, |t, dt| {
        let f = lerp(180.0, 620.0, (t / 0.16).min(1.0));
        ph += TAU * f * dt;
        let (_, air, _) = filt.step(rng.noise(), lerp(600.0, 2400.0, t / 0.24), 1.8);
        let boost =
            ph.sin() * env_exp(t, 0.004, 0.085) * 0.8 + air * env_exp(t, 0.005, 0.095) * 0.95;
        soft_clip(boost, 1.9)
    })
}

fn sfx_dodge() -> Vec<u8> {
    // 0.22초 무적 대시
    let mut rng = Rng::new(46);
    let mut filt = Svf::new();
    let mut ph = 0.0_f32;
    render_stereo(0.24, |t, dt| {
        let f = 140.0 + 420.0 * (-t / 0.07).exp();
        ph += TAU * f * dt;
        let (_, bp, _) = filt.step(rng.noise(), lerp(2600.0, 520.0, t / 0.22), 1.6);
        let dash = bp * env_exp(t, 0.005, 0.08) * 1.15 + ph.sin() * env_exp(t, 0.0, 0.06) * 0.65;
        let pan = lerp(0.85, 1.15, t / 0.22);
        (
            soft_clip(dash * pan, 2.0),
            soft_clip(dash * (2.0 - pan), 2.0),
        )
    })
}

fn sfx_thud(secs: f32, f0: f32, f1: f32, cutoff: f32, seed: u64) -> Vec<u8> {
    let mut rng = Rng::new(seed);
    let mut filt = Svf::new();
    let mut ph = 0.0_f32;
    render_mono(secs, |t, dt| {
        let f = f1 + (f0 - f1) * (-t / 0.04).exp();
        ph += TAU * f * dt;
        let (lp, _, _) = filt.step(rng.noise(), cutoff, 0.9);
        let s =
            ph.sin() * env_exp(t, 0.0, secs * 0.35) * 1.1 + lp * env_exp(t, 0.0, secs * 0.28) * 0.8;
        soft_clip(s, 2.0)
    })
}

fn sfx_grapple_fire() -> Vec<u8> {
    let mut rng = Rng::new(50);
    let mut filt = Svf::new();
    let mut ph = 0.0_f32;
    render_mono(0.26, |t, dt| {
        let f = lerp(420.0, 1750.0, (t / 0.14).min(1.0));
        ph += TAU * f * dt;
        let (_, zip, _) = filt.step(rng.noise(), lerp(1200.0, 4200.0, t / 0.24), 2.4);
        let piston = (t * TAU * 240.0).sin() * env_exp(t, 0.0, 0.028) * 0.9;
        let cable = (ph.sin() * 0.45 + zip * 1.0) * env_exp(t, 0.005, 0.095);
        soft_clip(piston + cable, 2.0)
    })
}

fn sfx_grapple_hook() -> Vec<u8> {
    let mut rng = Rng::new(51);
    let mut filt = Svf::new();
    render_mono(0.20, |t, _| {
        let (_, bp, _) = filt.step(rng.noise(), 3200.0, 3.0);
        let bite = (t * TAU * 1240.0).sin() * 0.65
            + (t * TAU * 2410.0).sin() * 0.55
            + (t * TAU * 3750.0).sin() * 0.35;
        soft_clip((bite + bp * 0.7) * env_exp(t, 0.0, 0.055), 2.2)
    })
}

fn sfx_parkour_mantle() -> Vec<u8> {
    let mut rng = Rng::new(52);
    let mut filt = Svf::new();
    render_mono(0.32, |t, _| {
        let (_, bp, _) = filt.step(rng.noise(), lerp(520.0, 1400.0, t / 0.3), 1.4);
        let grab = (t * TAU * 180.0).sin() * env_exp(t, 0.0, 0.03) * 0.65;
        let hoist = bp * env_exp(t - 0.04, 0.02, 0.10) * 0.9;
        soft_clip(grab + hoist, 1.7)
    })
}

fn sfx_wall_kick() -> Vec<u8> {
    let mut rng = Rng::new(53);
    let mut filt = Svf::new();
    let mut ph = 0.0_f32;
    render_mono(0.24, |t, dt| {
        let f = 75.0 + 180.0 * (-t / 0.035).exp();
        ph += TAU * f * dt;
        let (_, air, _) = filt.step(rng.noise(), lerp(700.0, 2100.0, t / 0.22), 1.6);
        let kick = ph.sin() * env_exp(t, 0.0, 0.055) * 1.0 + air * env_exp(t, 0.008, 0.08) * 0.85;
        soft_clip(kick, 2.0)
    })
}

fn sfx_player_hurt() -> Vec<u8> {
    let mut rng = Rng::new(54);
    let mut filt = Svf::new();
    let mut ph = 0.0_f32;
    render_mono(0.24, |t, dt| {
        let f = 55.0 + 140.0 * (-t / 0.045).exp();
        ph += TAU * f * dt;
        let (lp, _, _) = filt.step(rng.noise(), 720.0, 1.1);
        let thud = ph.sin() * env_exp(t, 0.0, 0.085) * 1.2 + lp * env_exp(t, 0.0, 0.06) * 0.8;
        let glitch = (t * TAU * 420.0).sin() * env_exp(t, 0.0, 0.045) * 0.35;
        soft_clip(thud + glitch, 2.4)
    })
}

fn sfx_player_death() -> Vec<u8> {
    let mut rng = Rng::new(56);
    let mut filt = Svf::new();
    let mut ph = 0.0_f32;
    render_stereo(0.85, |t, dt| {
        let f = 38.0 + 360.0 * (-t / 0.26).exp();
        ph += TAU * f * dt;
        let down = ph.sin() * env_exp(t, 0.0, 0.36) * 1.1;
        let (lp, _, _) = filt.step(rng.noise(), 460.0, 0.9);
        let fall = lp * env_exp(t - 0.18, 0.01, 0.18) * 0.85;
        (
            soft_clip(down + fall, 2.2),
            soft_clip(down * 0.95 + fall, 2.2),
        )
    })
}

// ── 적 봇 사운드 ─────────────────────────────────────────────────────────────

fn sfx_enemy_alert() -> Vec<u8> {
    render_mono(0.32, |t, _| {
        let b1 = (t * TAU * 980.0).sin() * env_exp(t, 0.002, 0.045);
        let t2 = t - 0.09;
        let b2 = if t2 >= 0.0 {
            (t2 * TAU * 1470.0).sin() * env_exp(t2, 0.002, 0.075)
        } else {
            0.0
        };
        soft_clip(b1 * 0.7 + b2 * 0.9, 1.8)
    })
}

fn sfx_enemy_trooper() -> Vec<u8> {
    let mut rng = Rng::new(60);
    let mut filt = Svf::new();
    let mut ph = 0.0_f32;
    render_mono(0.20, |t, dt| {
        let f = 190.0 + 620.0 * (-t / 0.032).exp();
        ph += TAU * f * dt;
        let (_, bp, _) = filt.step(rng.noise(), 2400.0, 1.8);
        soft_clip(
            ph.sin() * env_exp(t, 0.0, 0.045) * 0.85 + bp * env_exp(t, 0.0, 0.04) * 0.8,
            2.2,
        )
    })
}

fn sfx_enemy_heavy() -> Vec<u8> {
    let mut rng = Rng::new(61);
    let mut filt = Svf::new();
    let mut ph = 0.0_f32;
    render_mono(0.38, |t, dt| {
        let f = 70.0 + 340.0 * (-t / 0.065).exp();
        ph += TAU * f * dt;
        let (lp, _, _) = filt.step(rng.noise(), 920.0, 1.4);
        soft_clip(
            ph.sin() * env_exp(t, 0.0, 0.12) * 1.15 + lp * env_exp(t, 0.0, 0.11) * 0.8,
            2.5,
        )
    })
}

fn sfx_assassin_slash() -> Vec<u8> {
    let mut rng = Rng::new(62);
    let mut filt = Svf::new();
    let mut ph = 0.0_f32;
    render_mono(0.26, |t, dt| {
        let f = lerp(2400.0, 520.0, (t / 0.18).min(1.0));
        ph += TAU * f * dt;
        let (_, bp, hp) = filt.step(rng.noise(), lerp(4200.0, 900.0, t / 0.24), 2.0);
        let blade = (ph.sin() * 0.55 + bp * 0.9 + hp * 0.5) * env_exp(t, 0.005, 0.075);
        soft_clip(blade, 2.2)
    })
}

fn sfx_enemy_sniper() -> Vec<u8> {
    let mut rng = Rng::new(63);
    let mut filt = Svf::new();
    let mut ph = 0.0_f32;
    render_mono(0.55, |t, dt| {
        let f = if t < 0.12 {
            lerp(600.0, 2200.0, t / 0.12)
        } else {
            95.0 + 1800.0 * (-(t - 0.12) / 0.04).exp()
        };
        ph += TAU * f * dt;
        let (_, bp, _) = filt.step(rng.noise(), 3200.0, 1.5);
        let charge = if t < 0.12 {
            ph.sin() * (t / 0.12) * 0.5
        } else {
            0.0
        };
        let shot = if t >= 0.12 {
            let s = t - 0.12;
            (ph.sin() * 1.1 + bp * 0.95) * env_exp(s, 0.0, 0.11)
        } else {
            0.0
        };
        soft_clip(charge + shot, 2.4)
    })
}

fn sfx_enemy_die_bot() -> Vec<u8> {
    let mut rng = Rng::new(64);
    let mut filt = Svf::new();
    let mut ph = 0.0_f32;
    render_stereo(0.62, |t, dt| {
        let f = 55.0 + 480.0 * (-t / 0.18).exp();
        ph += TAU * f * dt;
        let down = ph.sin() * env_exp(t, 0.0, 0.22) * 0.85;
        let (lp, bp, _) = filt.step(rng.noise(), 1400.0 * (-t * 2.5).exp().max(0.2), 1.3);
        let pop = (lp * 0.9 + bp * 0.8) * env_exp(t, 0.0, 0.16);
        let crash = bp * env_exp(t - 0.14, 0.005, 0.12) * 0.7;
        (
            soft_clip(down + pop + crash, 2.4),
            soft_clip(down + pop * 0.9 - crash * 0.8, 2.4),
        )
    })
}

fn sfx_enemy_die_boss() -> Vec<u8> {
    let mut rng = Rng::new(65);
    let mut fl = Svf::new();
    let mut fr = Svf::new();
    let mut ph = 0.0_f32;
    render_stereo(1.45, |t, dt| {
        let f = 26.0 + 240.0 * (-t / 0.35).exp();
        ph += TAU * f * dt;
        let core = ph.sin() * env_exp(t, 0.0, 0.6) * 1.1;
        let (ll, _, _) = fl.step(rng.noise(), 900.0 * (-t * 1.2).exp().max(0.15), 0.9);
        let (lr, _, _) = fr.step(rng.noise(), 1050.0 * (-t * 1.2).exp().max(0.15), 0.9);
        // 3단 연쇄 폭발
        let mut chain = 0.0;
        for &at in &[0.0_f32, 0.24, 0.52] {
            let s = t - at;
            if s >= 0.0 {
                chain += env_exp(s, 0.005, 0.22) * (1.0 + 0.3 * at);
            }
        }
        (
            soft_clip(core + ll * chain * 0.95, 2.8),
            soft_clip(core + lr * chain * 0.95, 2.8),
        )
    })
}

// ── 전리품·성장·UI ───────────────────────────────────────────────────────────

fn sfx_loot_common() -> Vec<u8> {
    let mut rng = Rng::new(70);
    let mut filt = Svf::new();
    render_mono(0.28, |t, _| {
        let (_, bp, _) = filt.step(rng.noise(), 2100.0, 2.2);
        let clink = (t * TAU * 880.0).sin() * env_exp(t, 0.0, 0.04) * 0.55
            + ((t - 0.05) * TAU * 1320.0).sin() * env_exp(t - 0.05, 0.0, 0.06) * 0.5;
        soft_clip(clink + bp * env_exp(t, 0.0, 0.03) * 0.65, 1.6)
    })
}

fn sfx_loot_rare() -> Vec<u8> {
    render_stereo(0.52, |t, _| {
        let notes = [523.25_f32, 659.25, 783.99, 1046.5];
        let mut l = 0.0;
        let mut r = 0.0;
        for (i, &f) in notes.iter().enumerate() {
            let s = t - i as f32 * 0.055;
            if s >= 0.0 {
                let e = env_exp(s, 0.004, 0.18);
                l += ((s * TAU * f).sin() + 0.3 * (s * TAU * f * 2.0).sin()) * e * 0.4;
                r += ((s * TAU * (f * 1.003)).sin() + 0.3 * (s * TAU * f * 2.0).sin()) * e * 0.4;
            }
        }
        (soft_clip(l, 1.4), soft_clip(r, 1.4))
    })
}

fn sfx_loot_legendary() -> Vec<u8> {
    // 보더랜드풍 전설 드랍 — 강렬한 금속 벨 띵!! + 황금 하모닉 쉬머
    render_stereo(1.15, |t, _| {
        let impact = (t * TAU * 110.0).sin() * env_exp(t, 0.0, 0.09) * 0.7;
        // 강렬한 벨 (A5 + E6 + C#6 + A6)
        let bell_l = (t * TAU * 880.0).sin() * 0.65
            + (t * TAU * 1318.5).sin() * 0.50
            + (t * TAU * 1760.0).sin() * 0.45
            + (t * TAU * 2217.5).sin() * 0.35;
        let bell_r = (t * TAU * 882.5).sin() * 0.65
            + (t * TAU * 1322.0).sin() * 0.50
            + (t * TAU * 1756.0).sin() * 0.45
            + (t * TAU * 2222.0).sin() * 0.35;
        let env = env_exp(t, 0.001, 0.38);
        // 2단 황금빛 아르페지오 쉬머
        let mut shimmer_l = 0.0;
        let mut shimmer_r = 0.0;
        for (i, &f) in [1108.7_f32, 1318.5, 1760.0, 2637.0].iter().enumerate() {
            let s = t - 0.08 - i as f32 * 0.055;
            if s >= 0.0 {
                let e = env_exp(s, 0.006, 0.28);
                shimmer_l += (s * TAU * f).sin() * e * 0.32;
                shimmer_r += (s * TAU * (f * 1.004)).sin() * e * 0.32;
            }
        }
        (
            soft_clip(impact + bell_l * env + shimmer_l, 1.5),
            soft_clip(impact + bell_r * env + shimmer_r, 1.5),
        )
    })
}

fn sfx_loot_pickup() -> Vec<u8> {
    render_mono(0.22, |t, _| {
        let n1 = (t * TAU * 740.0).sin() * env_exp(t, 0.0, 0.045) * 0.6;
        let s = t - 0.05;
        let n2 = if s >= 0.0 {
            ((s * TAU * 1108.7).sin() * 0.7 + (s * TAU * 2217.5).sin() * 0.25)
                * env_exp(s, 0.0, 0.075)
        } else {
            0.0
        };
        soft_clip(n1 + n2, 1.5)
    })
}

fn sfx_level_up() -> Vec<u8> {
    render_stereo(1.15, |t, _| {
        let chord = [440.0_f32, 554.37, 659.25, 880.0];
        let mut l = 0.0;
        let mut r = 0.0;
        for (i, &f) in chord.iter().enumerate() {
            let s = t - i as f32 * 0.075;
            if s >= 0.0 {
                let e = env_exp(s, 0.008, 0.35);
                let wave_l = (s * TAU * f).sin() * 0.6
                    + (s * TAU * f * 2.0).sin() * 0.25
                    + (s * TAU * f * 0.5).sin() * 0.25;
                let wave_r = (s * TAU * (f * 1.004)).sin() * 0.6
                    + (s * TAU * f * 2.0).sin() * 0.25
                    + (s * TAU * f * 0.5).sin() * 0.25;
                l += wave_l * e * 0.45;
                r += wave_r * e * 0.45;
            }
        }
        (soft_clip(l, 1.5), soft_clip(r, 1.5))
    })
}

fn sfx_camp_clear() -> Vec<u8> {
    render_stereo(0.95, |t, _| {
        let notes = [523.25_f32, 659.25, 783.99];
        let mut l = 0.0;
        let mut r = 0.0;
        for (i, &f) in notes.iter().enumerate() {
            let s = t - i as f32 * 0.09;
            if s >= 0.0 {
                let e = env_exp(s, 0.006, 0.28);
                l += (s * TAU * f).sin() * e * 0.5;
                r += (s * TAU * (f * 1.003)).sin() * e * 0.5;
            }
        }
        (soft_clip(l, 1.4), soft_clip(r, 1.4))
    })
}

fn sfx_result_victory() -> Vec<u8> {
    render_stereo(1.4, |t, _| {
        let notes = [392.0_f32, 493.88, 587.33, 783.99];
        let mut l = 0.0;
        let mut r = 0.0;
        for (i, &f) in notes.iter().enumerate() {
            let s = t - i as f32 * 0.11;
            if s >= 0.0 {
                let e = env_exp(s, 0.01, 0.42);
                let body = (s * TAU * f).sin() * 0.6 + (s * TAU * f * 1.5).sin() * 0.25;
                l += body * e * 0.5;
                r += ((s * TAU * (f * 1.005)).sin() * 0.6 + (s * TAU * f * 1.5).sin() * 0.25)
                    * e
                    * 0.5;
            }
        }
        (soft_clip(l, 1.5), soft_clip(r, 1.5))
    })
}

fn sfx_result_defeat() -> Vec<u8> {
    render_stereo(1.2, |t, _| {
        let notes = [311.13_f32, 277.18, 233.08];
        let mut l = 0.0;
        let mut r = 0.0;
        for (i, &f) in notes.iter().enumerate() {
            let s = t - i as f32 * 0.22;
            if s >= 0.0 {
                let e = env_exp(s, 0.015, 0.36);
                l += ((s * TAU * f).sin() + 0.35 * (s * TAU * f * 0.5).sin()) * e * 0.5;
                r += ((s * TAU * (f * 0.996)).sin() + 0.35 * (s * TAU * f * 0.5).sin()) * e * 0.5;
            }
        }
        (soft_clip(l, 1.5), soft_clip(r, 1.5))
    })
}

fn sfx_travel_warp() -> Vec<u8> {
    let mut rng = Rng::new(73);
    let mut filt = Svf::new();
    let mut ph = 0.0_f32;
    render_stereo(0.85, |t, dt| {
        let bell = (t / 0.85 * PI).sin();
        let f = 140.0 + 780.0 * bell;
        ph += TAU * f * dt;
        let (_, bp, _) = filt.step(rng.noise(), 400.0 + 2600.0 * bell, 2.0);
        let s = (ph.sin() * 0.7 + bp * 0.8) * bell;
        (
            soft_clip(s, 1.6),
            soft_clip(s * 0.92 + (ph * 1.01).sin() * 0.2 * bell, 1.6),
        )
    })
}

fn sfx_ui_click() -> Vec<u8> {
    render_mono(0.085, |t, _| {
        let s = ((t * TAU * 1450.0).sin() * 0.65 + (t * TAU * 2900.0).sin() * 0.35)
            * env_exp(t, 0.0, 0.016);
        soft_clip(s, 1.5)
    })
}

fn sfx_ui_back() -> Vec<u8> {
    let mut ph = 0.0_f32;
    render_mono(0.095, |t, dt| {
        let f = lerp(1120.0, 620.0, (t / 0.08).min(1.0));
        ph += TAU * f * dt;
        soft_clip(ph.sin() * env_exp(t, 0.0, 0.024), 1.4)
    })
}

fn sfx_ui_error() -> Vec<u8> {
    render_mono(0.22, |t, _| {
        let b1 = ((t * TAU * 240.0).sin() + 0.5 * (t * TAU * 360.0).sin()) * env_exp(t, 0.0, 0.04);
        let s = t - 0.085;
        let b2 = if s >= 0.0 {
            ((s * TAU * 195.0).sin() + 0.5 * (s * TAU * 292.0).sin()) * env_exp(s, 0.0, 0.055)
        } else {
            0.0
        };
        soft_clip(b1 + b2, 2.0)
    })
}

fn sfx_mod_attach() -> Vec<u8> {
    let mut rng = Rng::new(74);
    let mut filt = Svf::new();
    render_mono(0.24, |t, _| {
        let (_, bp, _) = filt.step(rng.noise(), 2400.0, 2.5);
        let c1 = (t * TAU * 1200.0).sin() * env_exp(t, 0.0, 0.022) * 0.65;
        let s = t - 0.06;
        let c2 = if s >= 0.0 {
            ((s * TAU * 2100.0).sin() * 0.65 + (s * TAU * 840.0).sin() * 0.45 + bp * 0.6)
                * env_exp(s, 0.0, 0.035)
        } else {
            0.0
        };
        soft_clip(c1 + c2, 1.8)
    })
}

fn sfx_mod_fuse() -> Vec<u8> {
    let mut ph = 0.0_f32;
    render_stereo(0.68, |t, dt| {
        let charge = if t < 0.28 {
            let k = t / 0.28;
            ph += TAU * lerp(320.0, 1280.0, k) * dt;
            ph.sin() * k * 0.7
        } else {
            0.0
        };
        let done = if t >= 0.28 {
            let s = t - 0.28;
            ((s * TAU * 1046.5).sin() * 0.6
                + (s * TAU * 1567.98).sin() * 0.45
                + (s * TAU * 2093.0).sin() * 0.35)
                * env_exp(s, 0.002, 0.16)
        } else {
            0.0
        };
        (
            soft_clip(charge + done, 1.5),
            soft_clip(charge + done * 1.05, 1.5),
        )
    })
}

fn sfx_weapon_dismantle() -> Vec<u8> {
    let mut rng = Rng::new(75);
    let mut filt = Svf::new();
    let mut ph = 0.0_f32;
    render_mono(0.42, |t, dt| {
        let f = lerp(1800.0, 420.0, (t / 0.22).min(1.0));
        ph += TAU * f * dt;
        let (_, bp, _) = filt.step(rng.noise(), 2600.0, 2.2);
        let zip = (ph.sin() * 0.5 + bp * 0.8) * env_exp(t, 0.0, 0.10);
        let scrap = if t >= 0.15 {
            let s = t - 0.15;
            ((s * TAU * 1650.0).sin() * 0.45 + (s * TAU * 2840.0).sin() * 0.35 + bp * 0.7)
                * env_exp(s, 0.0, 0.075)
        } else {
            0.0
        };
        soft_clip(zip + scrap, 2.0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_catalog_sfx_synthesizes_valid_wav() {
        for entry in ALL {
            let bytes = synthesize(entry.key).expect(entry.key);
            assert!(bytes.len() > 44, "{} 가 너무 짧음", entry.key);
            assert_eq!(&bytes[0..4], b"RIFF", "{}", entry.key);
            assert_eq!(&bytes[8..12], b"WAVE", "{}", entry.key);
        }
    }

    #[test]
    #[ignore = "assets/audio/sfx/ 에 기본 효과음 팩을 내보낸다"]
    fn export_default_audio_pack() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("워크스페이스 루트")
            .join("assets")
            .join("audio");
        let n = export_all(&root).expect("오디오 팩 내보내기");
        println!("효과음 {n}개 내보냄 → {}", root.display());
    }
}
