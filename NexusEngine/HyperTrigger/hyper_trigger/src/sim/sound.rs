//! 시뮬레이션 사운드 이벤트 — `sim` 이 내보내고 `app` 이 [`crate::audio::SoundBank`] 로 재생한다.
//!
//! `sim` 은 오디오 장치·파일을 모른다. 규칙이 일어난 순간 여기에 이벤트만 쌓고,
//! 앱이 매 tick 꺼내서 재생한다.

use crate::spec::{Element, Rarity, ReloadStyle};

use super::element::Reaction;
use nexus_core::Vec3;

/// 적 공격 소리의 성격.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnemyFireKind {
    Trooper,
    Heavy,
    Assassin,
    Sniper,
    Boss,
}

/// 이벤트와 난 자리. 자리가 없으면 플레이어의 것 — 늘 가운데서 제 크기로 들린다.
pub type Heard = (SoundEvent, Option<Vec3>);

/// 눈 `eye` 에서 `yaw` 를 보고 들을 때 왼쪽·오른쪽의 크기. 너무 멀면 `None`.
#[must_use]
pub fn hear(eye: Vec3, yaw: f32, at: Vec3) -> Option<(f32, f32)> {
    /// 이 안에서는 제 크기 (m).
    const NEAR: f32 = 8.0;
    /// 이보다 멀면 들리지 않는다 (m).
    const FAR: f32 = 120.0;
    let to = at - eye;
    let dist = to.length();
    if dist > FAR {
        return None;
    }
    let gain = NEAR / dist.max(NEAR);
    let right = Vec3::new(yaw.sin(), -yaw.cos(), 0.0);
    // 바로 옆에서도 반대쪽 귀에 조금은 들리게, 코앞에서는 좌우를 나누지 않는다
    let pan = right.dot(to / dist.max(1e-3)) * (dist / 2.0).min(1.0) * 0.75;
    Some((gain * (1.0 - pan.max(0.0)), gain * (1.0 + pan.min(0.0))))
}

/// 시뮬레이션에서 발생한 사운드 이벤트 하나.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SoundEvent {
    /// 플레이어 무기 발사 — 무기 모델 이름 (`weapon_assault_rifle` 등).
    WeaponFire(String),
    /// 플레이어 재장전 시작.
    Reload(ReloadStyle),
    /// 펌프식 — 한 발 넣기. 당기기는 `Reload(Pump)`.
    ReloadShell,
    /// 볼트식 — 쏜 뒤 볼트 당기기.
    BoltCycle,
    /// 빈 탄창으로 쏘려 했다.
    DryFire,
    /// 정조준 시작.
    AimIn,
    /// 무기 교체.
    WeaponEquip,
    /// 일반 적 피격.
    HitBody,
    /// 머리 치명타(1.5배).
    HitHeadshot,
    /// 적 에너지 실드 피격.
    HitShield,
    /// 적 에너지 실드 파괴.
    ShieldBreak,
    /// 방패 봇 정면 방어.
    HitGuardBlock,
    /// 적 처치 확인.
    KillConfirm,
    /// 지형/벽 탄착.
    ImpactWall,
    /// 유탄 지형 튕김.
    GrenadeBounce,
    /// 투사체 폭발 (로켓·유탄).
    ExplosionHeavy,
    /// 속성 상태이상 새로 부여.
    StatusApplied(Element),
    /// 3대 속성 반응 발동.
    Reaction(Reaction),
    /// 지상 점프.
    Jump,
    /// 공중 점프 (더블 점프).
    AirJump,
    /// 회피 대시.
    Dodge,
    /// 착지 (`heavy` = 높은 곳 강한 착지).
    Land { heavy: bool },
    /// 그래플 발사.
    GrappleFire,
    /// 그래플 갈고리 박힘.
    GrappleHook,
    /// 그래플 해제.
    GrappleRelease,
    /// 슬라이딩.
    Slide,
    /// 파쿠르 뛰어넘기.
    ParkourVault,
    /// 파쿠르 난간 오르기.
    ParkourMantle,
    /// 파쿠르 벽 오르기.
    ParkourWallClimb,
    /// 파쿠르 벽 차기.
    ParkourWallKick,
    /// 플레이어 피격.
    PlayerHurt,
    /// 플레이어 사망.
    PlayerDeath,
    /// 적이 플레이어를 처음 발견.
    EnemyAlert,
    /// 적 공격.
    EnemyFire(EnemyFireKind),
    /// 적 파괴 (`boss` = 거대 보스).
    EnemyDie { boss: bool },
    /// 전리품 드랍.
    LootDrop(Rarity),
    /// 플레이어 레벨업.
    LevelUp,
    /// 이름으로 내는 것 — 함선 모듈은 `nest::SOUNDS`, 도구·액티브·짐승은 `audio.rs` 의 `WAITING`.
    Nest(&'static str),
    /// 황무지 거점 제압 완료.
    CampClear,
    /// 미션 승리.
    Victory,
    /// 미션 실패.
    Defeat,
}

/// 짐승이 내는 소리들의 이름.
#[derive(Clone, Copy, Debug)]
pub(super) struct Voice {
    pub attack: &'static str,
    pub hit: &'static str,
    pub die: &'static str,
}

impl super::Enemy {
    /// 봇과 다른 소리를 내는 적.
    pub(super) fn beast_voice(&self) -> Option<Voice> {
        let (attack, hit, die) = match self.model.as_str() {
            "beast_gnawer" => (
                "enemy_attack_gnawer",
                "enemy_hit_gnawer",
                "enemy_die_gnawer",
            ),
            "beast_brute" => ("enemy_attack_brute", "enemy_hit_brute", "enemy_die_brute"),
            _ => return None,
        };
        Some(Voice { attack, hit, die })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_come_from_their_side_and_fade_with_distance() {
        // 북(+Y)을 보면 동(+X)이 오른쪽이다
        let north = std::f32::consts::FRAC_PI_2;
        let at = |x: f32, y: f32| hear(Vec3::ZERO, north, Vec3::new(x, y, 0.0));
        let (l, r) = at(6.0, 0.0).unwrap();
        assert!(r > 0.99 && l < 0.3 && l > 0.0, "{l} {r}");
        let (l, r) = at(-6.0, 0.0).unwrap();
        assert!(l > 0.99 && r < 0.3, "{l} {r}");
        let (l, r) = at(0.0, 16.0).unwrap();
        assert!((l - 0.5).abs() < 1e-3 && (r - 0.5).abs() < 1e-3);
        assert!(at(0.0, 200.0).is_none());
        assert!(at(0.0, 0.0).unwrap().0 > 0.99);
    }
}
