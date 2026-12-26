//! 3D 원본(`.model.ron`) → glTF 2.0 바이너리(`.glb`).
//!
//! 에이전트가 손으로 쓰는 텍스트 원본에서 캐릭터 모델을 만든다. 형식 전체는 `MODEL_GUIDE.md`.
//!
//! - 도형: 상자·구·원기둥·원뿔·캡슐·회전체(Lathe)·스윕(Sweep, 경로를 따라 굵기가 변하는 관)·직접 적은 다면체.
//! - 부품: 위치·회전·크기, 좌우 대칭 복제(`mirror`), 루프 서브디비전(`subdivide`), UV 투영(`uv`).
//! - 뼈: 부품을 뼈 하나에 단단히(`Rigid`) 또는 이웃 뼈와 부드럽게(`Smooth`) 묶는다.
//! - 재질: 기본색·툰(그늘색·명암 경계·림·외곽선, VRM MToon 확장으로 기록)·알파·양면·텍스처(PNG 또는 `.canvas` 그림).
//! - 표정: 부품을 옮기고·돌리고·키운 모양을 모프 타깃으로. 애니메이션에서 표정 가중치도 키로 건다.
//!
//! 좌표: Y-up, 미터, 정면은 +Z. 각도는 도(°), 오일러 XYZ 순서.
//! 색은 sRGB 16진수(`"#rrggbb"` / `"#rrggbbaa"`)이고 glTF 의 선형 값으로 바꿔 넣는다.

use std::collections::{BTreeMap, HashMap};
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::path::{Path, PathBuf};

use glam::{EulerRot, Mat3, Mat4, Quat, Vec2, Vec3};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::{Error, Result};

type V3 = (f32, f32, f32);

fn v(t: V3) -> Vec3 {
    Vec3::new(t.0, t.1, t.2)
}

fn one() -> V3 {
    (1.0, 1.0, 1.0)
}

fn yes() -> bool {
    true
}

fn euler(r: V3) -> Quat {
    Quat::from_euler(
        EulerRot::XYZ,
        r.0.to_radians(),
        r.1.to_radians(),
        r.2.to_radians(),
    )
}

// ------------------------------------------------------------------ 원본 형식

#[derive(Debug, Deserialize)]
#[serde(rename = "Model", deny_unknown_fields)]
struct ModelSrc {
    #[serde(default)]
    materials: BTreeMap<String, MaterialSrc>,
    #[serde(default)]
    bones: Vec<BoneSrc>,
    parts: Vec<PartSrc>,
    #[serde(default)]
    expressions: Vec<ExprSrc>,
    #[serde(default)]
    animations: Vec<AnimSrc>,
    #[serde(default)]
    colliders: Vec<ColliderSrc>,
    #[serde(default)]
    springs: Vec<SpringSrc>,
    #[serde(default)]
    points: Vec<PointSrc>,
}

/// 이름 붙은 소켓 점 — glTF 빈 노드(empty node)로 내보낸다.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PointSrc {
    name: String,
    /// 모델 좌표 위치.
    at: V3,
    /// 앞(+Z) 방향 (선택).
    #[serde(default)]
    facing: Option<V3>,
    /// 위(+Y) 방향 (선택).
    #[serde(default)]
    up: Option<V3>,
    /// 붙일 뼈 이름 (선택 — 없으면 씬 루트).
    #[serde(default)]
    bone: Option<String>,
}

/// 구 충돌체 — 스프링 본(머리카락 등)이 파고들지 않게.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ColliderSrc {
    name: String,
    bone: String,
    /// 모델 좌표 중심.
    at: V3,
    radius: f32,
    /// 거울 복제 (`_l`↔`_r`).
    #[serde(default)]
    mirror: bool,
}

/// 스프링 본 — 뿌리 뼈부터 자손 뼈들이 관성·중력으로 흔들린다 (뷰어가 시뮬레이션).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SpringSrc {
    #[serde(default)]
    name: String,
    /// 뿌리 뼈들 — 각 뿌리와 그 자손 전부가 흔들린다. 끝 뼈는 꼬리 끝 위치로만 쓰인다.
    bones: Vec<String>,
    /// 원래 모양으로 돌아가려는 힘 (0..4, 기본 1).
    #[serde(default = "default_stiffness")]
    stiffness: f32,
    /// 감쇠 (0..1, 기본 0.4 — 클수록 빨리 멈춤).
    #[serde(default = "default_drag")]
    drag: f32,
    /// 중력 세기 (기본 0).
    #[serde(default)]
    gravity: f32,
    /// 뼈 끝 충돌 반지름.
    #[serde(default = "default_hit")]
    radius: f32,
    #[serde(default)]
    colliders: Vec<String>,
    #[serde(default)]
    mirror: bool,
}

fn default_stiffness() -> f32 {
    1.0
}
fn default_drag() -> f32 {
    0.4
}
fn default_hit() -> f32 {
    0.02
}

/// 소프트 변형 — `at` 반경 `radius` 안의 정점을 매끄러운 감쇠로 옮기고(`move`) 키운다(`scale`, `at` 중심).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DeformSrc {
    at: V3,
    radius: f32,
    #[serde(default, rename = "move")]
    offset: V3,
    #[serde(default = "one")]
    scale: V3,
    /// (표정 전용) 영향받을 부품 이름. 비면 전부.
    #[serde(default)]
    parts: Vec<String>,
    /// (표정 전용) X 반대쪽에도 거울로 (기본 예).
    #[serde(default = "yes")]
    mirror: bool,
}

impl DeformSrc {
    /// 감쇠 무게 (smoothstep).
    fn weight(&self, p: Vec3) -> f32 {
        let d = p.distance(v(self.at)) / self.radius.max(1e-6);
        if d >= 1.0 {
            return 0.0;
        }
        let t = 1.0 - d;
        t * t * (3.0 - 2.0 * t)
    }

    fn displace(&self, p: Vec3) -> Vec3 {
        let w = self.weight(p);
        if w == 0.0 {
            return Vec3::ZERO;
        }
        let c = v(self.at);
        (v(self.offset) + (p - c) * (v(self.scale) - Vec3::ONE)) * w
    }

    fn mirrored(&self) -> Self {
        let mut d = self.clone();
        d.at.0 = -d.at.0;
        d.offset.0 = -d.offset.0;
        d
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
enum NormalsSrc {
    /// 도형 법선.
    #[default]
    Auto,
    /// 부품 원점에서 바깥으로 — 애니풍 얼굴·머리카락의 깔끔한 툰 그늘.
    Sphere,
    /// 모델 좌표 한 점에서 바깥으로 (머리 중심 등).
    SphereAt(V3),
}

/// 반복 배치 — k 번째 복제본은 `pivot` 둘레로 `rotate`×k 돌리고 `at`×k 옮긴다 (모델 좌표).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RepeatSrc {
    count: u32,
    #[serde(default)]
    at: V3,
    #[serde(default)]
    rotate: V3,
    #[serde(default)]
    pivot: V3,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
enum AlphaSrc {
    #[default]
    Opaque,
    /// 알파가 기준값 미만이면 버린다.
    Mask(f32),
    Blend,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
enum Filter {
    /// 텍스처 기본 — PNG 는 Linear, `.canvas` 는 Nearest.
    #[default]
    Auto,
    Linear,
    Nearest,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct OutlineSrc {
    /// 두께 — 기본은 월드(미터), `screen: true` 이면 화면 높이 비율(예: 0.0025).
    width: f32,
    #[serde(default)]
    color: Option<String>,
    /// true 면 화면 높이 비율(`screenCoordinates`) — 확대·축소해도 선 굵기가 일정하다.
    #[serde(default)]
    screen: bool,
    /// 뿌리(UV v=0) 외곽선을 없애고 `fade` 지점부터 끝자락(v=1)까지 서서히 나타낸다 (0 = 전체 균일, 예: 0.45 앞머리 뿌리 선 제거).
    #[serde(default)]
    fade: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GradientSrc {
    /// UV 세로 시작(v=0, 위/뿌리) 색 (`"#rrggbb"` / `"#rrggbbaa"`).
    from: String,
    /// UV 세로 끝(v=1, 아래/끝자락) 색.
    to: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MaterialSrc {
    color: String,
    #[serde(default)]
    metallic: f32,
    #[serde(default = "default_rough")]
    roughness: f32,
    /// 툰 그늘색. `shade`·`toony`·`rim`·`outline` 중 하나라도 있으면 툰 재질이 된다.
    #[serde(default)]
    shade: Option<String>,
    #[serde(default)]
    toony: Option<f32>,
    #[serde(default)]
    shift: Option<f32>,
    #[serde(default)]
    rim: Option<String>,
    #[serde(default)]
    rim_power: Option<f32>,
    #[serde(default)]
    outline: Option<OutlineSrc>,
    #[serde(default)]
    emissive: Option<String>,
    #[serde(default)]
    unlit: bool,
    #[serde(default)]
    alpha: AlphaSrc,
    #[serde(default)]
    double_sided: bool,
    /// `"그림.png"` 또는 `"원본.canvas#그림이름"` — 원본 파일 기준 경로.
    #[serde(default)]
    texture: Option<String>,
    /// 애니풍 눈 그림을 만들어 텍스처로 (`texture` 대신). 설정은 [`crate::eye::EyeSpec`].
    #[serde(default)]
    eye: Option<crate::eye::EyeSpec>,
    /// 애니풍 입 그림을 만들어 텍스처로. 설정은 [`crate::mouth::MouthSpec`].
    #[serde(default)]
    mouth: Option<crate::mouth::MouthSpec>,
    #[serde(default)]
    filter: Filter,
    /// 반투명(`Blend`) 그리기 순서 (작을수록 먼저 — 예: 볼터치 1 → 앞머리 그림자 2 → 눈 3 → 입 4).
    #[serde(default)]
    render_order: i32,
    /// 앞머리 뒤에 가려진 눈썹·속눈썹이 은은하게 비치는 투명도 (0 끔 .. 1, 예: 0.45).
    #[serde(default)]
    over_hair: f32,
    /// 머리카락 이방성 엔젤링 광택 색 (툰 모드).
    #[serde(default)]
    hair_shine: Option<String>,
    /// 엔젤링 띠 날카로움 (기본 18).
    #[serde(default)]
    hair_shine_power: Option<f32>,
    /// 이 재질(앞머리·애교머리)이 얼굴에 실시간 2D 스텐실 그림자를 드리운다.
    #[serde(default)]
    cast_hair_shadow: bool,
    /// 이 재질(얼굴 피부)이 앞머리 그림자를 받는다 (`"#rrggbb"` 또는 `"#rrggbbaa"`).
    #[serde(default)]
    receive_hair_shadow: Option<String>,
    /// 애니풍 2D SDF 얼굴 그림자 맵 사용 — 구면 음영 대신 볼·콧대·턱에 깔끔한 일러스트 그림자를 만든다.
    #[serde(default)]
    face_sdf: bool,
}

fn default_rough() -> f32 {
    0.8
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct BoneSrc {
    name: String,
    #[serde(default)]
    parent: Option<String>,
    head: V3,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
enum SkinSrc {
    /// 뼈 하나에 통째로 (가중치 1).
    #[default]
    Rigid,
    /// 자기 뼈·부모·자식 뼈 선분까지의 거리로 가중치를 나눈다 — 관절에서 부드럽게 휜다.
    Smooth,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
enum UvSrc {
    /// 도형 고유 UV (구·회전체·스윕은 둘레×길이, 상자는 면마다).
    #[default]
    Auto,
    /// 부품 공간 XY 평면 투영 — 정면(+Z)에서 그림을 붙인다 (얼굴).
    Front,
    /// ZY 평면 투영.
    Side,
    /// XZ 평면 투영.
    Top,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PartSrc {
    #[serde(default)]
    name: String,
    shape: Shape,
    #[serde(default)]
    at: V3,
    #[serde(default)]
    rotate: V3,
    #[serde(default = "one")]
    scale: V3,
    material: String,
    #[serde(default)]
    bone: Option<String>,
    #[serde(default)]
    skin: SkinSrc,
    /// `Smooth` 일 때 후보 뼈를 더한다 (기본 후보: 자기 뼈·부모·자식).
    #[serde(default)]
    blend_with: Vec<String>,
    /// X=0 평면에 거울로 복제한다. 이름·뼈의 `_l`↔`_r`(`.L`↔`.R`, `Left`↔`Right`)를 바꿔 붙인다.
    #[serde(default)]
    mirror: bool,
    /// 루프 서브디비전 횟수 (0~3). 각진 다면체를 매끄럽게.
    #[serde(default)]
    subdivide: u32,
    #[serde(default)]
    uv: UvSrc,
    /// 소프트 변형 (부품을 놓은 뒤 모델 좌표에서) — 턱 끝·볼살·허리선 다듬기.
    #[serde(default)]
    deform: Vec<DeformSrc>,
    #[serde(default)]
    repeat: Option<RepeatSrc>,
    #[serde(default)]
    normals: NormalsSrc,
    /// 앞서 놓은 부품 표면에 붙이기.
    #[serde(default)]
    stick: Option<StickSrc>,
    /// 팔다리를 몸통 소켓에 잇기 (스윕 전용).
    #[serde(default)]
    attach: Option<AttachSrc>,
    /// 평소 숨김 — `pivot` 한 점으로 접혀 머리 속(−Z 3cm)에 있다가, 표정의 `show: true` 가 꺼낸다.
    /// 입 모양 바꾸기·감은 눈처럼 그림을 갈아 끼울 때.
    #[serde(default)]
    hidden: bool,
    /// 숨김 접는 점 (부품 공간 — Shell 은 모델 좌표).
    #[serde(default)]
    pivot: V3,
    /// 평면 투영 UV 의 범위 ((최소 u축, 최소 v축), (최대, 최대)) — 부품 공간. 없으면 경계 상자.
    /// 그림 좌표를 미리 정해 두려고 (얼굴판 텍스처).
    #[serde(default)]
    uv_box: Option<((f32, f32), (f32, f32))>,
    /// 부품의 UV 0..1 을 텍스처 아틀라스의 사각형 `((u0, v0), (u1, v1))` (왼쪽 위 원점)으로 옮긴다.
    #[serde(default)]
    uv_rect: Option<((f32, f32), (f32, f32))>,
    /// 정점색 그라데이션 (UV 세로 v=0→1: 머리카락 뿌리→끝, 앞머리 그림자 페이드 등).
    #[serde(default)]
    gradient: Option<GradientSrc>,
}

/// 스윕 단면 형태 — 머리카락 가닥의 날카로운 능선·오목한 커브·리본 날을 조각한다.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
enum SweepProfile {
    /// 기본 타원(원형) 단면.
    #[default]
    Round,
    /// 마름모 능선 단면 — 가운데가 또렷하게 서고 양 끝이 날카로운 애니 헤어 블레이드.
    Diamond,
    /// 초승달 단면 — 앞면은 볼록하고 뒷면이 오목하게 감싸는 애니 헤어 카드.
    Crescent,
    /// 칼날 리본 단면 — 앞면이 평평하고 가장자리가 날렵하게 빠지는 가닥·리본.
    Ribbon,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
enum Shape {
    Box {
        size: V3,
    },
    Sphere {
        radius: f32,
        #[serde(default)]
        segments: Option<u32>,
    },
    Cylinder {
        radius: f32,
        height: f32,
        #[serde(default)]
        segments: Option<u32>,
        /// 높이 방향 칸 수 — 부드러운 스키닝으로 휘려면 늘린다.
        #[serde(default)]
        rings: Option<u32>,
    },
    Cone {
        radius: f32,
        height: f32,
        #[serde(default)]
        segments: Option<u32>,
    },
    Capsule {
        radius: f32,
        height: f32,
        #[serde(default)]
        segments: Option<u32>,
        #[serde(default)]
        rings: Option<u32>,
    },
    /// 회전체 — (반지름, 높이) 단면을 Y 축으로 돌린다. 몸통·치마·모자·병.
    Lathe {
        profile: Vec<(f32, f32)>,
        #[serde(default)]
        segments: Option<u32>,
        /// 1 보다 크면 단면을 캣멀롬 곡선으로 매끄럽게 (점 사이 칸 수).
        #[serde(default)]
        steps: Option<u32>,
    },
    /// 스윕 — 경로를 따라 굵기가 변하는 관. 팔다리·머리카락 다발·꼬리·리본.
    Sweep {
        path: Vec<V3>,
        /// 경로 점마다 반지름 (하나면 전체 같음, 점 수와 같으면 점마다).
        radius: Vec<f32>,
        #[serde(default)]
        segments: Option<u32>,
        /// 점 사이 칸 수 (곡선 보간). 기본 6.
        #[serde(default)]
        steps: Option<u32>,
        /// 단면 납작함 — 1 원형, 0.3 이면 리본처럼 납작.
        #[serde(default)]
        flat: Option<f32>,
        /// 단면 회전(°) — 납작한 단면의 방향.
        #[serde(default)]
        twist: f32,
        /// 경로 점마다 단면 회전(°) — 비어 있으면 `twist` 를 전체에 쓴다.
        #[serde(default)]
        twists: Vec<f32>,
        /// 단면 모양 (기본 Round · Diamond · Crescent · Ribbon).
        #[serde(default)]
        profile: SweepProfile,
        /// 레이스·프릴 물결 진폭(0 없음)과 파동 횟수 — 경로를 따라 반지름이 물결친다.
        #[serde(default)]
        wave: Option<(f32, f32)>,
        #[serde(default = "yes")]
        cap: bool,
    },
    /// 단면 적층 — 높이마다 단면(반폭·앞 깊이·뒤 깊이·앞뒤 치우침·둥글기)을 적으면 매끄럽게 잇는다.
    /// 정면 윤곽과 옆 실루엣을 따로 정할 수 있다 (얼굴·몸통·허벅지). 단면은 아래에서 위로.
    Loft {
        sections: Vec<SectionSrc>,
        #[serde(default)]
        segments: Option<u32>,
        /// 단면 사이 칸 수 (곡선 보간). 기본 4.
        #[serde(default)]
        steps: Option<u32>,
    },
    /// 애니풍 머리 — 정면 윤곽(볼 → 턱 끝으로 좁아짐)과 옆 실루엣(평평한 얼굴·튀어나온 뒤통수)을 몇 개 값으로.
    /// 원점 = 머리 가운데 (정수리 +height/2, 턱 끝 ≈ -height/2). 눈높이는 대략 y = -0.12 × height.
    Head {
        /// 가장 넓은 곳의 전체 폭.
        width: f32,
        /// 정수리 ~ 턱 끝.
        height: f32,
        /// 앞뒤 전체 깊이.
        depth: f32,
        /// 0 둥근 턱 .. 1 뾰족한 V 라인.
        #[serde(default = "half")]
        jaw: f32,
        /// 턱 끝이 아래·앞으로 나온 정도 (0..1).
        #[serde(default = "default_chin")]
        chin: f32,
        /// 볼살 (0 홀쭉 .. 1 통통).
        #[serde(default = "half")]
        cheek: f32,
        /// 뒤통수 크기 배율.
        #[serde(default = "default_back")]
        back: f32,
        #[serde(default)]
        segments: Option<u32>,
    },
    /// 서브컬처 3D 애니 헤드 — 턱 끝에서 귀 아래(턱각)·뒤목으로 사선 상승하는 입체 하악선(Sloped Mandible),
    /// 사각 쿼드 턱 끝(핀칭 없음), 3/4 볼곡선(볼살), 미세 눈두덩 함몰, 측면 코·입술·턱 E-라인을 직접 조각한다.
    AnimeHead {
        /// 가장 넓은 곳(관자놀이) 전체 폭.
        width: f32,
        /// 정수리 ~ 턱 끝 높이.
        height: f32,
        /// 앞뒤 전체 깊이.
        depth: f32,
        /// 0 통통한 치비/블루아카형 .. 0.5 표준 미소녀 .. 1 날렵한 샤프 V턱.
        #[serde(default = "half")]
        jaw: f32,
        /// 턱 끝 앞뒤 깊이 (0 부드럽게 뒤로 빠짐 .. 1 또렷함).
        #[serde(default = "half")]
        chin: f32,
        /// 3/4 시점 볼록한 볼곡선(볼살) 강도 (0..1).
        #[serde(default = "half")]
        cheek: f32,
        /// 측면·3/4 오똑한 코·입술 실루엣 강도 (0..1).
        #[serde(default = "half")]
        nose: f32,
        /// 눈두덩 미세 함몰 깊이 (0..1).
        #[serde(default = "half")]
        eye_depth: f32,
        /// 귀 아래→턱 끝 하악선 경사 각도 (0 완만 .. 1 샤프).
        #[serde(default = "half")]
        jaw_angle: f32,
        /// 가로 세그먼트 수 (기본 40).
        #[serde(default)]
        segments: Option<u32>,
        /// 세로 링 수 (기본 28).
        #[serde(default)]
        rings: Option<u32>,
    },
    /// 몸통 — 어깨·가슴·허리·엉덩이 폭과 가슴·엉덩이 볼륨으로 체형을 만든다 (단면 적층).
    /// 원점 = 가랑이 높이 가운데, 위로 `height` 에서 목 밑동. 폭은 전체 폭, 깊이는 가슴 높이 앞뒤 전체.
    Torso {
        height: f32,
        shoulders: f32,
        chest: f32,
        waist: f32,
        hips: f32,
        depth: f32,
        /// 가슴 앞 볼륨 (0..1).
        #[serde(default)]
        bust: f32,
        /// 엉덩이 뒤 볼륨 (0..1).
        #[serde(default = "default_butt")]
        butt: f32,
        /// 목 폭 (기본 가슴 폭 × 0.3).
        #[serde(default)]
        neck: Option<f32>,
        /// 목 길이 — 0 보다 크면 목을 몸통과 한 표면으로 이어 올린다 (따로 만든 원기둥의 이음매가 없다).
        #[serde(default)]
        neck_length: f32,
        /// 어깨 경사 (0 수평 .. 1 많이 처짐) — 목에서 어깨로 내려가는 승모근 선.
        #[serde(default = "half")]
        slope: f32,
        #[serde(default)]
        segments: Option<u32>,
    },
    /// 주름치마·페티코트·프릴·테일러드 자락 — 원점 = 밑단(y=0), 위로 `height` 에서 허리.
    /// `pleats`·`pleat_depth`·`pleat_sharp` 으로 주름(0 물결 레이스 .. 1 나이프 플리츠)을 만들고,
    /// `hem_profile` 로 방위각(°, 0=+Z 정면, +90=+X 좌, 180=-Z 뒤, 270=-X 우)별 밑단 높이 변화를 주어
    /// 사선 치마·V자 블레이저 자락을 만든다. `thickness` > 0 이면 닫힌 입체(외곽선 지원).
    Skirt {
        height: f32,
        waist: (f32, f32),
        hem: (f32, f32),
        #[serde(default)]
        pleats: u32,
        #[serde(default)]
        pleat_depth: f32,
        #[serde(default)]
        pleat_sharp: f32,
        #[serde(default)]
        flare: f32,
        #[serde(default)]
        hem_profile: Vec<(f32, f32)>,
        #[serde(default)]
        thickness: f32,
        #[serde(default)]
        segments: Option<u32>,
        #[serde(default)]
        rings: Option<u32>,
    },
    /// 껍질 — 앞서 놓은 부품(`of`)의 표면을 법선 방향으로 `offset` 띄워 복제한다. 얼굴판·머리 덮개·옷.
    /// 이 부품의 at·rotate·scale 은 쓰지 않는다 (모델 좌표 그대로). 걸러내기는 삼각형 중심 기준.
    Shell {
        of: String,
        #[serde(default)]
        offset: f32,
        /// 이 방향을 바라보는 면만 (`min` 이상: 법선·방향 내적).
        #[serde(default)]
        facing: Option<V3>,
        #[serde(default = "minus_one")]
        min: f32,
        /// 이 높이보다 위만 / 아래만.
        #[serde(default)]
        above: Option<f32>,
        #[serde(default)]
        below: Option<f32>,
        /// 정면 XY 사각형 ((x최소, y최소), (x최대, y최대)) 안만 — 눈·입 조각. `uv_box` 를 같게 주면 그림이 그 사각형에 꼭 맞는다.
        #[serde(default)]
        region: Option<((f32, f32), (f32, f32))>,
    },
    /// 직접 적은 다면체 — 면은 정점 번호 목록(반시계가 바깥), 3각 이상이면 부채꼴로 나눈다.
    Mesh {
        vertices: Vec<V3>,
        faces: Vec<Vec<u32>>,
    },
}

fn half() -> f32 {
    0.5
}
fn default_chin() -> f32 {
    0.3
}
fn default_back() -> f32 {
    1.05
}
fn default_butt() -> f32 {
    0.3
}
fn minus_one() -> f32 {
    -1.0
}
fn two() -> f32 {
    2.0
}

/// Loft 단면 하나.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SectionSrc {
    y: f32,
    /// 반폭 (X).
    width: f32,
    /// 앞(+Z) 깊이.
    front: f32,
    /// 뒤(-Z) 깊이.
    back: f32,
    /// 단면 중심의 Z 치우침.
    #[serde(default)]
    shift: f32,
    /// 둥글기 지수 — 2 타원, 클수록 네모, 1 이면 마름모.
    #[serde(default = "two")]
    power: f32,
}

/// 몸통 소켓 — 팔다리가 몸통에 붙는 자리.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
enum Socket {
    /// 어깨 — 몸통 안쪽 시작점 + 삼각근 점을 경로 앞에 넣는다.
    Shoulder,
    /// 골반 — 골반 안쪽 시작점을 넣고 시작 뚜껑을 연다 (골반 속이라 안 보인다).
    Hip,
}

/// 팔다리 연결 — 스윕 경로 앞에 몸통(`Torso`) 체형 값으로 계산한 시작점을 넣는다.
/// 경로는 팔꿈치·무릎부터 적는다. X 부호로 좌우를 고른다 (`mirror` 와 함께 쓴다).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AttachSrc {
    part: String,
    socket: Socket,
    /// 소켓 쪽 굵기 (위팔·허벅지 반지름). 기본: 경로 첫 반지름 × 1.25.
    #[serde(default)]
    radius: Option<f32>,
}

/// 표면 부착 — 정면(+Z)에서 쏜 선이 `part` 표면에 닿는 곳에 놓는다 (at 의 X·Y 사용, Z 는 무시).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct StickSrc {
    part: String,
    /// 표면에서 법선 방향으로 띄우는 거리 (음수면 파묻힘).
    #[serde(default)]
    offset: f32,
    /// 부품 +Z 를 표면 법선에 맞춘다 (눈·입이 곡면을 따라 돌아간다).
    #[serde(default)]
    align: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExprSrc {
    name: String,
    #[serde(default)]
    parts: Vec<ExprPartSrc>,
    /// 정점 단위 변형 — 입꼬리 올리기·볼 부풀리기.
    #[serde(default)]
    deform: Vec<DeformSrc>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExprPartSrc {
    part: String,
    /// 부품 자기 공간에서의 이동.
    #[serde(default)]
    at: V3,
    #[serde(default)]
    rotate: V3,
    #[serde(default = "one")]
    scale: V3,
    /// 거울 복제본에도 거울로 적용 (기본 예). 한쪽 윙크는 `false`.
    #[serde(default = "yes")]
    mirror: bool,
    /// 회전·크기 기준점 (부품 자기 공간 — Shell 은 모델 좌표). 눈 조각을 눈꺼풀 선으로 접을 때.
    #[serde(default)]
    pivot: V3,
    /// `hidden` 부품을 꺼낸다 (at·rotate·scale 은 꺼낸 모양에 더해진다).
    #[serde(default)]
    show: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimSrc {
    name: String,
    tracks: Vec<TrackSrc>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TrackSrc {
    /// 뼈 트랙.
    #[serde(default)]
    bone: Option<String>,
    /// 표정 트랙 — `weight` 키.
    #[serde(default)]
    expression: Option<String>,
    /// (초, 오일러 각 °) — 기본 자세 기준.
    #[serde(default)]
    rotate: Vec<(f32, V3)>,
    /// (초, 이동량) — 기본 자세 위치에 더한다.
    #[serde(default)]
    translate: Vec<(f32, V3)>,
    #[serde(default)]
    scale: Vec<(f32, V3)>,
    /// (초, 0..1) — 표정 가중치.
    #[serde(default)]
    weight: Vec<(f32, f32)>,
}

/// 만든 결과 요약.
#[derive(Debug)]
pub struct Built {
    pub glb: Vec<u8>,
    pub triangles: usize,
    pub bones: usize,
    pub animations: usize,
    pub expressions: usize,
}

/// 원본 텍스트를 `.glb` 바이트로. 텍스처 경로는 현재 폴더 기준.
pub fn build(text: &str) -> Result<Built> {
    build_at(text, Path::new("."))
}

/// 원본 텍스트를 `.glb` 바이트로. 텍스처 경로는 `dir` 기준 (보통 원본 파일이 있는 폴더).
pub fn build_at(text: &str, dir: &Path) -> Result<Built> {
    let src = parse(text)?;
    Builder::new(&src, dir)?.finish(&src)
}

/// 원본이 읽는 파일들 (텍스처·`.canvas` 와 그 팔레트) — 뷰어가 바뀌었는지 볼 때.
pub fn dependencies(text: &str, dir: &Path) -> Vec<PathBuf> {
    let Ok(src) = parse(text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for m in src.materials.values() {
        if let Some(t) = &m.texture {
            let file = dir.join(t.split('#').next().unwrap_or(t));
            if file.extension().is_some_and(|e| e == "canvas") {
                out.extend(crate::parse::dependencies(&file));
            }
            out.push(file);
        }
    }
    out
}

fn parse(text: &str) -> Result<ModelSrc> {
    ron::Options::default()
        .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
        .from_str(text)
        .map_err(|e| Error::at(e.position.line, e.code.to_string()))
}

// ------------------------------------------------------------------ 도형

#[derive(Clone, Copy, Debug)]
struct Vtx {
    pos: Vec3,
    normal: Vec3,
    uv: Vec2,
}

#[derive(Debug, Default)]
struct Geo {
    v: Vec<Vtx>,
    i: Vec<u32>,
}

impl Geo {
    fn push(&mut self, pos: Vec3, normal: Vec3, uv: Vec2) -> u32 {
        self.v.push(Vtx { pos, normal, uv });
        (self.v.len() - 1) as u32
    }

    /// 평면 다각형 (정점을 따로 둔다 — 각진 면). UV 는 다각형 자기 평면 투영.
    fn flat(&mut self, pts: &[Vec3], uvs: Option<&[Vec2]>) {
        if pts.len() < 3 {
            return;
        }
        let n = (pts[1] - pts[0])
            .cross(pts[2] - pts[0])
            .normalize_or(Vec3::Y);
        let base = self.v.len() as u32;
        for (k, &p) in pts.iter().enumerate() {
            let uv = uvs.map_or_else(
                || {
                    // 법선이 가장 작은 축을 빼고 투영.
                    let a = n.abs();
                    if a.z >= a.x && a.z >= a.y {
                        Vec2::new(p.x, -p.y)
                    } else if a.x >= a.y {
                        Vec2::new(p.z, -p.y)
                    } else {
                        Vec2::new(p.x, p.z)
                    }
                },
                |u| u[k],
            );
            self.push(p, n, uv);
        }
        for k in 1..pts.len() as u32 - 1 {
            self.i.extend([base, base + k, base + k + 1]);
        }
    }
}

fn segs(s: Option<u32>, default: u32) -> u32 {
    s.unwrap_or(default).clamp(3, 128)
}

/// 단면 점 (반지름, 높이, 단면 평면의 바깥 법선 (r, y)).
type ProfilePt = (f32, f32, Vec2);

fn shape_geo(shape: &Shape) -> Result<Geo> {
    let mut g = Geo::default();
    match shape {
        Shape::Box { size } => {
            let h = v(*size) * 0.5;
            for (n, u, w) in [
                (Vec3::X, Vec3::Y, Vec3::Z),
                (Vec3::NEG_X, Vec3::Z, Vec3::Y),
                (Vec3::Y, Vec3::Z, Vec3::X),
                (Vec3::NEG_Y, Vec3::X, Vec3::Z),
                (Vec3::Z, Vec3::X, Vec3::Y),
                (Vec3::NEG_Z, Vec3::Y, Vec3::X),
            ] {
                let p = |a: f32, b: f32| (n + u * a + w * b) * h;
                let quad = [p(-1.0, -1.0), p(1.0, -1.0), p(1.0, 1.0), p(-1.0, 1.0)];
                let uvs = [
                    Vec2::new(0.0, 1.0),
                    Vec2::new(1.0, 1.0),
                    Vec2::new(1.0, 0.0),
                    Vec2::new(0.0, 0.0),
                ];
                g.flat(&quad, Some(&uvs));
            }
        }
        Shape::Sphere { radius, segments } => {
            let s = segs(*segments, 24);
            let rings = (s / 2).max(2);
            let prof: Vec<ProfilePt> = (0..=rings)
                .map(|k| {
                    let a = PI * k as f32 / rings as f32 - PI / 2.0;
                    (
                        radius * a.cos(),
                        radius * a.sin(),
                        Vec2::new(a.cos(), a.sin()),
                    )
                })
                .collect();
            lathe(&mut g, s, &prof);
        }
        Shape::Capsule {
            radius,
            height,
            segments,
            rings,
        } => {
            let s = segs(*segments, 16);
            let half = (height * 0.5 - radius).max(0.0);
            let cap = (s / 4).max(2);
            let body = rings.unwrap_or(6).clamp(1, 64);
            let mut prof: Vec<ProfilePt> = Vec::new();
            for k in 0..=cap {
                let a = -PI / 2.0 + PI / 2.0 * k as f32 / cap as f32;
                prof.push((
                    radius * a.cos(),
                    radius * a.sin() - half,
                    Vec2::new(a.cos(), a.sin()),
                ));
            }
            for k in 1..body {
                let y = -half + 2.0 * half * k as f32 / body as f32;
                prof.push((*radius, y, Vec2::X));
            }
            for k in 0..=cap {
                let a = PI / 2.0 * k as f32 / cap as f32;
                prof.push((
                    radius * a.cos(),
                    radius * a.sin() + half,
                    Vec2::new(a.cos(), a.sin()),
                ));
            }
            lathe(&mut g, s, &prof);
        }
        Shape::Cylinder {
            radius,
            height,
            segments,
            rings,
        } => {
            let s = segs(*segments, 16);
            let h = height * 0.5;
            let body = rings.unwrap_or(1).clamp(1, 64);
            let prof: Vec<ProfilePt> = (0..=body)
                .map(|k| (*radius, -h + height * k as f32 / body as f32, Vec2::X))
                .collect();
            lathe(&mut g, s, &prof);
            cap(&mut g, s, *radius, h, true);
            cap(&mut g, s, *radius, -h, false);
        }
        Shape::Cone {
            radius,
            height,
            segments,
        } => {
            let s = segs(*segments, 16);
            let h = height * 0.5;
            let n = Vec2::new(*height, *radius).normalize_or(Vec2::X);
            lathe(&mut g, s, &[(*radius, -h, n), (0.0, h, n)]);
            cap(&mut g, s, *radius, -h, false);
        }
        Shape::Lathe {
            profile,
            segments,
            steps,
        } => {
            if profile.len() < 2 {
                return Err(Error::new("Lathe 단면은 점 2개 이상"));
            }
            let pts: Vec<Vec2> = profile.iter().map(|&(r, y)| Vec2::new(r, y)).collect();
            let pts = catmull_rom_2d(&pts, steps.unwrap_or(1).clamp(1, 32));
            let prof: Vec<ProfilePt> = (0..pts.len())
                .map(|k| {
                    let a = pts[k.saturating_sub(1)];
                    let b = pts[(k + 1).min(pts.len() - 1)];
                    let t = (b - a).normalize_or(Vec2::Y);
                    // 단면을 아래→위로 적으면 바깥 법선은 (dy, -dr).
                    (pts[k].x.max(0.0), pts[k].y, Vec2::new(t.y, -t.x))
                })
                .collect();
            lathe(&mut g, segs(*segments, 24), &prof);
        }
        Shape::Sweep {
            path,
            radius,
            segments,
            steps,
            flat,
            twist,
            twists,
            profile,
            wave,
            cap,
        } => {
            sweep(
                &mut g,
                path,
                radius,
                segs(*segments, 12),
                steps.unwrap_or(6).clamp(1, 32),
                flat.unwrap_or(1.0).max(0.01),
                *twist,
                twists,
                *profile,
                *wave,
                (*cap, *cap),
            )?;
        }
        Shape::Loft {
            sections,
            segments,
            steps,
        } => {
            loft(
                &mut g,
                sections,
                segs(*segments, 32),
                steps.unwrap_or(4).clamp(1, 16),
            )?;
        }
        Shape::Head {
            width,
            height,
            depth,
            jaw,
            chin,
            cheek,
            back,
            segments,
        } => {
            let secs = head_sections(*width, *height, *depth, *jaw, *chin, *cheek, *back);
            loft(&mut g, &secs, segs(*segments, 40), 4)?;
        }
        Shape::AnimeHead {
            width,
            height,
            depth,
            jaw,
            chin,
            cheek,
            nose,
            eye_depth,
            jaw_angle,
            segments,
            rings,
        } => {
            anime_head(
                &mut g,
                *width,
                *height,
                *depth,
                *jaw,
                *chin,
                *cheek,
                *nose,
                *eye_depth,
                *jaw_angle,
                segs(*segments, 40),
                rings.unwrap_or(28).clamp(12, 64),
            );
        }
        Shape::Torso {
            height,
            shoulders,
            chest,
            waist,
            hips,
            depth,
            bust,
            butt,
            neck,
            neck_length,
            slope,
            segments,
        } => {
            let secs = torso_sections(
                *height,
                *shoulders,
                *chest,
                *waist,
                *hips,
                *depth,
                *bust,
                *butt,
                neck.unwrap_or(chest * 0.3),
                *neck_length,
                *slope,
            );
            loft(&mut g, &secs, segs(*segments, 32), 4)?;
        }
        Shape::Skirt {
            height,
            waist,
            hem,
            pleats,
            pleat_depth,
            pleat_sharp,
            flare,
            hem_profile,
            thickness,
            segments,
            rings,
        } => {
            skirt(
                &mut g,
                *height,
                *waist,
                *hem,
                *pleats,
                *pleat_depth,
                *pleat_sharp,
                *flare,
                hem_profile,
                *thickness,
                *segments,
                *rings,
            )?;
        }
        Shape::Shell { .. } => {
            return Err(Error::new("Shell 은 부품 배치 단계에서 만든다"));
        }
        Shape::Mesh { vertices, faces } => {
            for (k, f) in faces.iter().enumerate() {
                let pts = f
                    .iter()
                    .map(|&i| vertices.get(i as usize).map(|&p| v(p)))
                    .collect::<Option<Vec<_>>>()
                    .ok_or_else(|| Error::new(format!("Mesh 면 {k}: 없는 정점 번호")))?;
                if pts.len() < 3 {
                    return Err(Error::new(format!("Mesh 면 {k}: 정점이 3개 미만")));
                }
                g.flat(&pts, None);
            }
        }
    }
    Ok(g)
}

/// 단면 적층 — 단면 값을 캣멀롬으로 보간해 고리를 쌓고, 법선은 위치 용접으로 모은다.
fn loft(g: &mut Geo, sections: &[SectionSrc], s: u32, steps: u32) -> Result<()> {
    if sections.len() < 2 {
        return Err(Error::new("Loft 단면은 2개 이상"));
    }
    if sections.windows(2).any(|w| w[1].y <= w[0].y) {
        return Err(Error::new("Loft 단면은 아래에서 위로 (y 가 점점 커지게)"));
    }
    let at = |i: isize| sections[i.clamp(0, sections.len() as isize - 1) as usize];
    let lerp = |f: &dyn Fn(&SectionSrc) -> f32, i: usize, t: f32| -> f32 {
        let p = |k: isize| Vec3::splat(f(&at(k)));
        cr(
            p(i as isize - 1),
            p(i as isize),
            p(i as isize + 1),
            p(i as isize + 2),
            t,
        )
        .x
    };
    let mut rows: Vec<SectionSrc> = Vec::new();
    for i in 0..sections.len() - 1 {
        for k in 0..steps {
            let t = k as f32 / steps as f32;
            rows.push(SectionSrc {
                y: lerp(&|s| s.y, i, t),
                width: lerp(&|s| s.width, i, t).max(0.0),
                front: lerp(&|s| s.front, i, t).max(0.0),
                back: lerp(&|s| s.back, i, t).max(0.0),
                shift: lerp(&|s| s.shift, i, t),
                power: lerp(&|s| s.power, i, t).max(0.5),
            });
        }
    }
    rows.push(sections[sections.len() - 1]);
    let (ymin, ymax) = (rows[0].y, rows[rows.len() - 1].y);
    let span = (ymax - ymin).max(1e-6);
    let base = g.v.len() as u32;
    let mut pos = Vec::new();
    for r in &rows {
        let e = 2.0 / r.power;
        for k in 0..=s {
            let a = TAU * k as f32 / s as f32;
            let (sa, ca) = a.sin_cos();
            let x = r.width * sa.signum() * sa.abs().powf(e);
            let depth = if ca >= 0.0 { r.front } else { r.back };
            let z = r.shift + depth * ca.signum() * ca.abs().powf(e);
            let p = Vec3::new(x, r.y, z);
            pos.push(p);
            g.push(
                p,
                Vec3::Y,
                Vec2::new(k as f32 / s as f32, (ymax - r.y) / span),
            );
        }
    }
    let row = s + 1;
    let mut idx = Vec::new();
    for r in 0..rows.len() as u32 - 1 {
        for k in 0..s {
            let a = r * row + k;
            let b = a + row;
            idx.extend([a, a + 1, b + 1, a, b + 1, b]);
        }
    }
    let normals = welded_normals(&pos, &idx, false);
    for (k, n) in normals.into_iter().enumerate() {
        g.v[base as usize + k].normal = n;
    }
    g.i.extend(idx.into_iter().map(|i| i + base));
    // 끝 단면이 열려 있으면 뚜껑.
    for (ri, up) in [(0usize, false), (rows.len() - 1, true)] {
        let r = rows[ri];
        if r.width < 1e-4 || (r.front + r.back) < 1e-4 {
            continue;
        }
        let mut ring: Vec<Vec3> = (0..s)
            .map(|k| pos[ri * row as usize + k as usize])
            .collect();
        if !up {
            ring.reverse();
        }
        g.flat(&ring, None);
    }
    Ok(())
}

/// 방위각 `deg` (0..360) 에서 주기 선형 보간으로 밑단 높이 오프셋을 구한다.
fn eval_hem_profile(profile: &[(f32, f32)], deg: f32) -> f32 {
    if profile.is_empty() {
        return 0.0;
    }
    if profile.len() == 1 {
        return profile[0].1;
    }
    let mut pts: Vec<(f32, f32)> = profile
        .iter()
        .map(|&(a, y)| (a.rem_euclid(360.0), y))
        .collect();
    pts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let d = deg.rem_euclid(360.0);
    for w in pts.windows(2) {
        if d >= w[0].0 && d <= w[1].0 {
            let span = (w[1].0 - w[0].0).max(1e-5);
            let t = (d - w[0].0) / span;
            return w[0].1 + (w[1].1 - w[0].1) * t;
        }
    }
    // 마지막 점 → 첫 점 + 360 구간.
    let (a0, y0) = pts[pts.len() - 1];
    let (a1, y1) = (pts[0].0 + 360.0, pts[0].1);
    let dd = if d < pts[0].0 { d + 360.0 } else { d };
    let span = (a1 - a0).max(1e-5);
    let t = ((dd - a0) / span).clamp(0.0, 1.0);
    y0 + (y1 - y0) * t
}

/// 주름치마·페티코트·테일러드 자락 메쉬 생성기.
/// 원점 = 밑단(y=0), 위로 `height` 에서 허리. UV: u=방위각(0=+Z→+X→-Z→-X), v=0(허리)..1(밑단).
#[allow(clippy::too_many_arguments)]
fn skirt(
    g: &mut Geo,
    height: f32,
    waist: (f32, f32),
    hem: (f32, f32),
    pleats: u32,
    pleat_depth: f32,
    pleat_sharp: f32,
    flare: f32,
    hem_profile: &[(f32, f32)],
    thickness: f32,
    segments: Option<u32>,
    rings: Option<u32>,
) -> Result<()> {
    if height <= 1e-4 {
        return Err(Error::new("Skirt height 는 0 보다 커야 함"));
    }
    let default_segs = if pleats > 0 {
        (pleats * 6).clamp(48, 240)
    } else {
        48
    };
    let s = segments.unwrap_or(default_segs).clamp(12, 256);
    let r_count = rings.unwrap_or(10).clamp(2, 48);
    let sharp = pleat_sharp.clamp(0.0, 1.0);
    let flare_exp = (1.0 - flare.clamp(-0.6, 0.7)).max(0.25);

    let eval_pt = |ri: u32, k: u32, inset: f32| -> Vec3 {
        let t = ri as f32 / r_count as f32; // 0 = 밑단, 1 = 허리
        let a = TAU * k as f32 / s as f32;
        let (sa, ca) = a.sin_cos();
        let s_t = 1.0 - t;
        let blend = s_t.powf(flare_exp);
        let mut rx = waist.0 + (hem.0 - waist.0) * blend;
        let mut rz = waist.1 + (hem.1 - waist.1) * blend;
        if pleats > 0 && pleat_depth.abs() > 1e-6 {
            let phase = a * pleats as f32;
            let w_sin = phase.sin();
            let f = (phase / TAU).rem_euclid(1.0);
            let w_knife = if f < 0.72 {
                -1.0 + 2.0 * (f / 0.72)
            } else {
                1.0 - 2.0 * ((f - 0.72) / 0.28)
            };
            let w = w_sin * (1.0 - sharp) + w_knife * sharp;
            let env = s_t.powf(0.82);
            let dr = pleat_depth * w * env;
            rx = (rx + dr).max(0.004);
            rz = (rz + dr).max(0.004);
        }
        rx = (rx - inset).max(0.002);
        rz = (rz - inset).max(0.002);
        let dy_hem = eval_hem_profile(hem_profile, a.to_degrees());
        let y = dy_hem * (1.0 - t) + height * t;
        Vec3::new(rx * sa, y, rz * ca)
    };

    let row = s + 1;
    let build_wall = |g: &mut Geo, inset: f32, flip: bool| -> Vec<Vec3> {
        let base = g.v.len() as u32;
        let mut pos = Vec::with_capacity(((r_count + 1) * row) as usize);
        for ri in 0..=r_count {
            let t = ri as f32 / r_count as f32;
            for k in 0..=s {
                let p = eval_pt(ri, k, inset);
                pos.push(p);
                g.push(p, Vec3::Y, Vec2::new(k as f32 / s as f32, 1.0 - t));
            }
        }
        let mut idx = Vec::with_capacity((r_count * s * 6) as usize);
        for ri in 0..r_count {
            for k in 0..s {
                let a = ri * row + k;
                let b = a + row;
                if flip {
                    idx.extend([a, b + 1, a + 1, a, b, b + 1]);
                } else {
                    idx.extend([a, a + 1, b + 1, a, b + 1, b]);
                }
            }
        }
        let normals = welded_normals(&pos, &idx, false);
        for (k, n) in normals.into_iter().enumerate() {
            g.v[base as usize + k].normal = n;
        }
        g.i.extend(idx.into_iter().map(|i| i + base));
        pos
    };

    let outer = build_wall(g, 0.0, false);
    if thickness > 1e-5 {
        let inner = build_wall(g, thickness, true);
        // 밑단(ri=0)과 허리(ri=r_count) 테두리 닫기.
        let mut bridge = |ri: u32, flip: bool| {
            let off = (ri * row) as usize;
            let v_uv = 1.0 - ri as f32 / r_count as f32;
            for k in 0..s as usize {
                let o0 = outer[off + k];
                let o1 = outer[off + k + 1];
                let i1 = inner[off + k + 1];
                let i0 = inner[off + k];
                let quad = if flip {
                    [o0, i0, i1, o1]
                } else {
                    [o0, o1, i1, i0]
                };
                let n = (quad[1] - quad[0])
                    .cross(quad[2] - quad[0])
                    .normalize_or(Vec3::Y);
                let b = g.v.len() as u32;
                let u0 = k as f32 / s as f32;
                let u1 = (k + 1) as f32 / s as f32;
                let uvs = if flip {
                    [
                        Vec2::new(u0, v_uv),
                        Vec2::new(u0, v_uv),
                        Vec2::new(u1, v_uv),
                        Vec2::new(u1, v_uv),
                    ]
                } else {
                    [
                        Vec2::new(u0, v_uv),
                        Vec2::new(u1, v_uv),
                        Vec2::new(u1, v_uv),
                        Vec2::new(u0, v_uv),
                    ]
                };
                for (p, uv) in quad.into_iter().zip(uvs) {
                    g.push(p, n, uv);
                }
                g.i.extend([b, b + 1, b + 2, b, b + 2, b + 3]);
            }
        };
        bridge(0, true);
        bridge(r_count, false);
    }
    Ok(())
}

/// 서브컬처 3D 애니 헤드 메쉬 생성기.
/// 수평 단면 `Loft` 와 달리 하악선(턱 끝 → 턱각 → 귀 아래 → 뒤목)이 3D 공간에서 사선으로 자연스럽게 올라가며,
/// 턱 끝은 사각 쿼드로 닫고 바닥 극점을 목 안쪽으로 숨겨 턱 핀칭·오리부리 왜곡을 원천 제거한다.
#[allow(clippy::too_many_arguments)]
fn anime_head(
    g: &mut Geo,
    width: f32,
    height: f32,
    depth: f32,
    jaw: f32,
    chin: f32,
    cheek: f32,
    nose: f32,
    eye_depth: f32,
    jaw_angle: f32,
    s: u32,
    rings: u32,
) {
    let (w, h, d) = (width * 0.5, height * 0.5, depth * 0.5);
    let jaw = jaw.clamp(0.0, 1.0);
    let chin = chin.clamp(0.0, 1.0);
    let cheek = cheek.clamp(0.0, 1.0);
    let nose = nose.clamp(0.0, 1.0);
    let eye_depth = eye_depth.clamp(0.0, 1.0);
    let jaw_angle = jaw_angle.clamp(0.0, 1.0);

    // 목 소켓(바닥 극점) 위치 — 턱 끝보다 살짝만 위(완만한 8~11° 턱밑선)에 두어
    // 측면에서 턱 끝이 뾰족한 부리처럼 꺾이지 않고 매끄럽고 귀여운 애니 턱선으로 이어진다.
    let neck_pole = Vec3::new(0.0, -(0.90 - 0.06 * jaw_angle) * h, -0.06 * d);
    let base = g.v.len() as u32;
    let mut pos = Vec::with_capacity(((rings + 1) * (s + 1)) as usize);

    // 턱선 림(u = RIM) 위의 한 점 계산 (방위각 a).
    let rim_pt = |sa: f32, ca: f32| -> Vec3 {
        // 앞 턱(ca=1) → 턱각(ca≈0.05)까지는 완만하게, 귀 뒤(ca<0)부터 후두골로 자연스럽게 상승!
        let front_f = ((ca + 0.25) / 1.25).clamp(0.0, 1.0);
        let y_back = -(0.56 - 0.08 * jaw_angle) * h;
        let y_rim = y_back + (-h - y_back) * front_f.powf(1.05);
        // 정면 윤곽: 볼에서 턱 끝으로 부드럽게 모이는 자연스러운 V곡선
        let rx_scale = 0.80 - (0.14 + 0.14 * jaw) * front_f.powf(1.25);
        let x = sa * rx_scale * w;
        // 측면 턱 끝은 코·입술보다 자연스럽게 뒤로(0.56~0.66 d) 배치해 부리 없이 부드러운 애니 측면 윤곽 형성!
        let z_front = (0.56 + 0.09 * chin) * d;
        let z_back = 0.62 * d;
        let z = if ca >= 0.0 {
            ca * z_front
        } else {
            ca * z_back
        };
        Vec3::new(x, y_rim, z)
    };

    // 얼굴 하반부(턱~눈썹)에 수직 링의 58%를 집중 배치하고, 정면 중심선(a=0)에 방위각 밀도를 1.5배 집중해
    // 측면·3/4 시점에서 코끝·콧대·인중·윗입술·아랫입술의 섬세한 애니 E-라인이 뭉개지지 않고 선명하게 살아난다!
    const RIM: f32 = 0.14;
    const EQ: f32 = 0.72; // 눈·관자놀이 적도선
    for ri in 0..=rings {
        let u = ri as f32 / rings as f32;
        for j in 0..=s {
            let t_az = j as f32 / s as f32;
            let raw_a = TAU * t_az;
            let a = raw_a - 0.34 * raw_a.sin();
            let (sa, ca) = a.sin_cos();
            let mut p = if u < RIM {
                // 턱밑면: 목 소켓 극점(u=0) → 턱선 림(u=RIM) — 턱 끝에서 수평 접선으로 부드럽게 회전
                let su = u / RIM;
                let rp = rim_pt(sa, ca);
                let ease_xz = su.powf(0.72);
                let ease_y = (su * FRAC_PI_2).sin();
                Vec3::new(
                    neck_pole.x + (rp.x - neck_pole.x) * ease_xz,
                    neck_pole.y + (rp.y - neck_pole.y) * ease_y,
                    neck_pole.z + (rp.z - neck_pole.z) * ease_xz,
                )
            } else if u <= EQ {
                // 얼굴 하반부: 턱선 림(u=RIM) → 눈/관자놀이 적도(u=EQ)
                let vf = (EQ - u) / (EQ - RIM); // 0 적도 .. 1 턱선 림
                let rp = rim_pt(sa, ca);
                let eq_x = sa * w;
                let eq_z = if ca >= 0.0 {
                    ca * 0.82 * d
                } else {
                    ca * 1.08 * d
                } - 0.03 * d;
                // 적도에서 볼·입까지는 볼륨을 유지하다가 턱 끝으로 부드럽게 뒤로 감기는 애니 측면 곡선
                let blend_x = vf.powf(1.50);
                let blend_y = vf.powf(0.90);
                let blend_z = vf.powf(1.75);
                let mut x = eq_x + (rp.x - eq_x) * blend_x;
                let y = rp.y * blend_y;
                let mut z = eq_z + (rp.z - eq_z) * blend_z;

                // 3/4 시점 볼록한 볼살(Cheek Bulge / Puchi — 옆으로 통통하되 측면 코 실루엣을 가리지 않게 Z 절제)
                let yn = y / h;
                if ca > 0.25 {
                    let cb = (-((sa.abs() - 0.54) / 0.28).powi(2)
                        - ((yn + 0.48) / 0.21).powi(2))
                    .exp()
                        * ((ca - 0.25) / 0.75).clamp(0.0, 1.0);
                    x += sa.signum() * cb * cheek * 0.048 * w;
                    z += cb * cheek * 0.024 * d;
                }
                // 눈두덩 완만한 함몰 (측면에서 이마→눈→코끝 곡선이 뚜렷이 읽히도록!)
                if ca > 0.50 {
                    let es = (-((sa.abs() - 0.34) / 0.22).powi(2)
                        - ((yn + 0.30) / 0.14).powi(2))
                    .exp()
                        * ((ca - 0.50) / 0.50).clamp(0.0, 1.0);
                    z -= es * eye_depth * 0.032 * d;
                }
                // 측면·3/4 시그니처 애니 코(비대칭 오똑한 코끝 yn=-0.49) + 오목한 콧대(-0.33) + 인중(-0.62) + 윗/아랫입술 E-라인!
                if ca > 0.72 && sa.abs() < 0.34 {
                    let nx_sharp = (-((sa / 0.110).powi(2))).exp();
                    let nx_soft = (-((sa / 0.200).powi(2))).exp();
                    let nx_lip = (-((sa / 0.165).powi(2))).exp();
                    // 콧대(눈높이)는 살짝 오목하게 들어가 코끝과의 대비를 선명하게
                    let bridge = (-((yn + 0.32) / 0.105).powi(2)).exp();
                    // 비대칭 애니 코끝: 위쪽(콧등)은 매끈하게 올라오고 아래쪽(코밑)은 깔끔하게 꺾임!
                    let dy_nose = yn + 0.49;
                    let sig_nose = if dy_nose >= 0.0 { 0.095 } else { 0.046 };
                    let tip = (-((dy_nose / sig_nose).powi(2))).exp();
                    // 코밑 인중 오목 + 귀여운 윗입술·입틈·아랫입술 곡선
                    let philtrum = (-((yn + 0.62) / 0.052).powi(2)).exp();
                    let upper_lip = (-((yn + 0.705) / 0.046).powi(2)).exp();
                    let mouth_seam = (-((yn + 0.755) / 0.030).powi(2)).exp();
                    let lower_lip = (-((yn + 0.815) / 0.052).powi(2)).exp();
                    let chin_dip = (-((yn + 0.885) / 0.055).powi(2)).exp();
                    z += nose
                        * (nx_soft * (-0.044 * bridge)
                            + (0.78 * nx_sharp + 0.22 * nx_soft) * (0.148 * tip)
                            + nx_lip
                                * (-0.024 * philtrum
                                    + 0.038 * upper_lip
                                    - 0.014 * mouth_seam
                                    + 0.026 * lower_lip
                                    - 0.016 * chin_dip))
                        * d;
                }
                Vec3::new(x, y, z)
            } else {
                // 두개골 상반부: 적도(u=EQ) → 정수리 극점(u=1)
                let vc = (u - EQ) / (1.0 - EQ);
                let ang = vc * FRAC_PI_2;
                let c = ang.cos();
                let x = sa * c * w;
                let y = ang.sin() * h;
                let z = (if ca >= 0.0 {
                    ca * 0.83 * d
                } else {
                    ca * 1.08 * d
                } - 0.03 * d)
                    * c;
                Vec3::new(x, y, z)
            };
            // 정수리 극점 미세 정합
            if ri == rings {
                p = Vec3::new(0.0, h, -0.02 * d);
            }
            pos.push(p);
            g.push(
                p,
                Vec3::Y,
                Vec2::new(j as f32 / s as f32, (h - p.y) / (2.0 * h).max(1e-5)),
            );
        }
    }
    let row = s + 1;
    let mut idx = Vec::new();
    for ri in 0..rings {
        for j in 0..s {
            let a = ri * row + j;
            let b = a + row;
            idx.extend([a, a + 1, b + 1, a, b + 1, b]);
        }
    }
    let normals = welded_normals(&pos, &idx, false);
    for (k, n) in normals.into_iter().enumerate() {
        g.v[base as usize + k].normal = n;
    }
    g.i.extend(idx.into_iter().map(|i| i + base));
}

/// 애니풍 머리 단면 — 부드러운 볼·턱선과 자연스러운 옆 실루엣.
/// 정규화 표(높이 t: +1 정수리 .. -1 턱 끝)에 폭·깊이 비율을 두고 값으로 조절한다.
fn head_sections(
    width: f32,
    height: f32,
    depth: f32,
    jaw: f32,
    chin: f32,
    cheek: f32,
    back: f32,
) -> Vec<SectionSrc> {
    let (jaw, chin, cheek) = (
        jaw.clamp(0.0, 1.0),
        chin.clamp(0.0, 1.0),
        cheek.clamp(0.0, 1.0),
    );
    let (hw, hy, hd) = (width * 0.5, height * 0.5, depth * 0.5);
    // 아래 얼굴 폭 — 눈높이(1.0)에서 볼 → 턱 모서리 → 턱 끝으로 부드럽게 좁아진다 (각진 광대 제거).
    let wc = 0.90 + 0.06 * cheek - 0.04 * jaw;
    let wm = 0.78 + 0.08 * cheek - 0.16 * jaw;
    let wj = 0.58 + 0.06 * cheek - 0.24 * jaw;
    let wn = 0.26 - 0.10 * jaw;
    let fc = 0.62 + 0.16 * chin;
    let tip = -1.0 - 0.05 * chin;
    // (t, 폭, 앞, 뒤, 뒤통수 배율 적용?, 둥글기, Z 치우침 배율)
    let table: [(f32, f32, f32, f32, bool, f32, f32); 12] = [
        (tip, 0.0, 0.0, 0.0, false, 2.0, 0.18 + 0.10 * chin),
        (tip + 0.06, wn * 0.85, fc * 0.84, 0.28, false, 2.0, 0.14 + 0.06 * chin),
        (-0.84, wn * 1.45, fc * 0.98, 0.48, false, 2.02, 0.08),
        (-0.68, wj, 0.86, 0.68, true, 2.08, 0.04),
        (-0.50, wm, 0.93, 0.84, true, 2.10, 0.01),
        (-0.30, wc, 0.97, 0.94, true, 2.12, 0.0),
        (-0.05, 1.0, 0.98, 1.00, true, 2.12, 0.0),
        (0.20, 0.99, 0.95, 1.02, true, 2.08, -0.01),
        (0.50, 0.90, 0.85, 0.95, true, 2.0, -0.02),
        (0.75, 0.70, 0.65, 0.76, true, 2.0, -0.02),
        (0.92, 0.40, 0.37, 0.44, true, 2.0, -0.02),
        (1.00, 0.0, 0.0, 0.0, false, 2.0, -0.02),
    ];
    table
        .iter()
        .map(|&(t, w, f, b, scale_back, p, sh)| SectionSrc {
            y: t * hy,
            width: w * hw,
            front: f * hd,
            back: b * hd * if scale_back { back } else { 1.0 },
            shift: sh * hd,
            power: p,
        })
        .collect()
}

/// 몸통 단면 — 높이 비율 t (0 가랑이 .. 1 목 밑동) 마다 폭·깊이를 체형 값에서 정한다.
/// 어깨선 → 승모근 → 목 밑동은 둥글게 이어지고, `neck_length` 가 있으면 목을 같은 표면으로 올린다.
#[allow(clippy::too_many_arguments)]
fn torso_sections(
    height: f32,
    shoulders: f32,
    chest: f32,
    waist: f32,
    hips: f32,
    depth: f32,
    bust: f32,
    butt: f32,
    neck: f32,
    neck_length: f32,
    slope: f32,
) -> Vec<SectionSrc> {
    let (bust, butt, slope) = (
        bust.clamp(0.0, 1.0),
        butt.clamp(0.0, 1.0),
        slope.clamp(0.0, 1.0),
    );
    let d = depth * 0.5;
    let rn = neck * 0.5;
    // 허리 깊이는 폭 비율을 따라 줄인다.
    let wd = (waist / chest.max(1e-3)).clamp(0.5, 1.2);
    let (sh, nw) = (shoulders * 0.5, rn * 1.12);
    // 승모근 중간 폭 — 처질수록 목 쪽으로 붙는다.
    let trap = nw + (sh - nw) * (0.5 - 0.2 * slope);
    // (t, 반폭, 앞, 뒤, Z 치우침, 둥글기)
    let rows: [(f32, f32, f32, f32, f32, f32); 11] = [
        (0.0, hips * 0.22, d * 0.55, d * 0.6, 0.0, 2.0),
        (
            0.08,
            hips * 0.42,
            d * 0.78,
            d * (0.85 + 0.35 * butt),
            0.0,
            2.1,
        ),
        (0.2, hips * 0.5, d * 0.82, d * (0.9 + 0.4 * butt), 0.0, 2.2),
        (
            0.32,
            (hips + waist) * 0.25,
            d * 0.8,
            d * (0.8 + 0.2 * butt),
            0.0,
            2.2,
        ),
        (0.45, waist * 0.5, d * 0.78 * wd, d * 0.72 * wd, 0.0, 2.1),
        (0.58, (waist + chest) * 0.25, d * 0.86, d * 0.8, 0.0, 2.1),
        (
            0.7,
            chest * 0.5,
            d * (0.95 + 0.45 * bust),
            d * 0.92,
            0.0,
            2.2,
        ),
        (
            0.8,
            chest * 0.5,
            d * (0.92 + 0.25 * bust),
            d * 0.95,
            0.0,
            2.3,
        ),
        // 어깨선 — 둥글게 (네모나면 견장처럼 보인다). 처질수록 낮다.
        (0.9 - 0.05 * slope, sh, d * 0.72, d * 0.82, 0.0, 2.3),
        // 승모근 — 뒤가 두툼하다.
        (0.955, trap, d * 0.45, d * 0.58, -0.08 * d, 2.1),
        // 목 밑동 — 목 둘레로 둥글게.
        (1.0, nw, rn * 1.05, rn * 1.15, -0.12 * rn, 2.0),
    ];
    let mut out: Vec<SectionSrc> = rows
        .iter()
        .map(|&(t, w, f, b, z, p)| SectionSrc {
            y: t * height,
            width: w,
            front: f,
            back: b,
            shift: z,
            power: p,
        })
        .collect();
    if neck_length > 0.0 {
        for (k, scale) in [(0.5f32, 1.0f32), (1.0, 0.96)] {
            out.push(SectionSrc {
                y: height + neck_length * k,
                width: rn * scale,
                front: rn * 0.95 * scale,
                back: rn * scale,
                shift: -0.15 * rn,
                power: 2.0,
            });
        }
    }
    out
}

/// 몸통 값 → 소켓 점 (몸통 자기 공간, 왼쪽 +X). (점, 반지름 배율) 목록 — 반지름은 첫 경로 반지름 r 기준.
/// 어깨: 안쪽 시작점(몸통 속) → 삼각근(꼭대기가 어깨선을 살짝 넘는다). 골반: 골반 안쪽 한 점.
fn torso_socket(shape: &Shape, socket: Socket, r: f32) -> Option<Vec<(Vec3, f32)>> {
    let Shape::Torso {
        height,
        shoulders,
        hips,
        depth,
        slope,
        ..
    } = *shape
    else {
        return None;
    };
    let slope = slope.clamp(0.0, 1.0);
    Some(match socket {
        Socket::Shoulder => {
            let line = height * (0.9 - 0.05 * slope);
            let sh = shoulders * 0.5;
            let zc = -0.05 * depth * 0.5;
            let rd = r * 1.15;
            let delt = Vec3::new(sh - rd * 0.2, line - rd * 0.78, zc);
            vec![
                (Vec3::new(sh * 0.55, delt.y + rd * 0.3, zc), 1.0),
                (delt, 1.15),
            ]
        }
        Socket::Hip => vec![(Vec3::new(hips * 0.5 * 0.45, height * 0.23, 0.0), 1.0)],
    })
}

/// 원본의 몸통 소켓 위치 (모델 좌표) — `worldcanvas model --anchors`. 뼈를 놓을 자리.
/// 어깨는 삼각근 점(팔 관절), 골반은 시작점 바로 아래(다리 관절)를 낸다. 반지름은 대표값 0.05.
pub fn anchors(text: &str) -> Result<Vec<(String, [f32; 3])>> {
    let src = parse(text)?;
    let mut out = Vec::new();
    for p in &src.parts {
        if !matches!(p.shape, Shape::Torso { .. }) {
            continue;
        }
        let m = Mat4::from_scale_rotation_translation(v(p.scale), euler(p.rotate), v(p.at));
        let name = if p.name.is_empty() { "torso" } else { &p.name };
        let Shape::Torso {
            height,
            neck_length,
            ..
        } = p.shape
        else {
            continue;
        };
        for (label, socket) in [("shoulder", Socket::Shoulder), ("hip", Socket::Hip)] {
            let Some(pts) = torso_socket(&p.shape, socket, 0.05) else {
                continue;
            };
            let mut q = pts[pts.len() - 1].0;
            if socket == Socket::Hip {
                q.y -= 0.05;
            }
            for (side, sx) in [("_l", 1.0f32), ("_r", -1.0)] {
                let w = m.transform_point3(Vec3::new(q.x * sx, q.y, q.z));
                out.push((format!("{name}.{label}{side}"), w.to_array()));
            }
        }
        let top = m.transform_point3(Vec3::new(0.0, height + neck_length, 0.0));
        let base = m.transform_point3(Vec3::new(0.0, height, 0.0));
        out.push((format!("{name}.neck_base"), base.to_array()));
        out.push((format!("{name}.neck_top"), top.to_array()));
    }
    Ok(out)
}

/// 정면(+Z)에서 X·Y 로 쏜 선이 삼각형들에 닿는 가장 앞의 점과 그 법선.
fn ray_front(x: f32, y: f32, pos: &[Vec3], nrm: &[Vec3], tris: &[u32]) -> Option<(Vec3, Vec3)> {
    let mut best: Option<(f32, Vec3, Vec3)> = None;
    for t in tris.chunks_exact(3) {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        let (pa, pb, pc) = (pos[a], pos[b], pos[c]);
        // XY 평면 무게중심 좌표.
        let d = (pb.y - pc.y) * (pa.x - pc.x) + (pc.x - pb.x) * (pa.y - pc.y);
        if d.abs() < 1e-12 {
            continue;
        }
        let l1 = ((pb.y - pc.y) * (x - pc.x) + (pc.x - pb.x) * (y - pc.y)) / d;
        let l2 = ((pc.y - pa.y) * (x - pc.x) + (pa.x - pc.x) * (y - pc.y)) / d;
        let l3 = 1.0 - l1 - l2;
        if l1 < -1e-5 || l2 < -1e-5 || l3 < -1e-5 {
            continue;
        }
        let z = pa.z * l1 + pb.z * l2 + pc.z * l3;
        if best.is_none_or(|(bz, _, _)| z > bz) {
            let n = (nrm[a] * l1 + nrm[b] * l2 + nrm[c] * l3).normalize_or(Vec3::Z);
            best = Some((z, Vec3::new(x, y, z), n));
        }
    }
    best.map(|(_, p, n)| (p, n))
}

/// 회전체 — 단면 점을 Y 축으로 돌린다. UV: u 둘레, v 위(0)→아래(1).
fn lathe(g: &mut Geo, s: u32, prof: &[ProfilePt]) {
    let base = g.v.len() as u32;
    let (ymin, ymax) = prof
        .iter()
        .fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.1), b.max(p.1)));
    let span = (ymax - ymin).max(1e-6);
    for &(rad, y, n) in prof {
        for k in 0..=s {
            let a = TAU * k as f32 / s as f32;
            let (sa, ca) = a.sin_cos();
            // 정면(+Z)이 u=0.5 에 오도록 각도를 둔다.
            g.push(
                Vec3::new(rad * sa, y, rad * ca),
                Vec3::new(n.x * sa, n.y, n.x * ca).normalize_or(Vec3::Y),
                Vec2::new(k as f32 / s as f32, (ymax - y) / span),
            );
        }
    }
    let row = s + 1;
    for r in 0..prof.len() as u32 - 1 {
        for k in 0..s {
            let a = base + r * row + k;
            let b = a + row;
            g.i.extend([a, a + 1, b + 1, a, b + 1, b]);
        }
    }
}

fn cap(g: &mut Geo, s: u32, r: f32, y: f32, up: bool) {
    let mut pts: Vec<Vec3> = (0..s)
        .map(|k| {
            let a = TAU * k as f32 / s as f32;
            Vec3::new(r * a.sin(), y, r * a.cos())
        })
        .collect();
    // 각도가 커지는 순서는 위에서 봐서 반시계 — 아래 뚜껑만 뒤집는다.
    if !up {
        pts.reverse();
    }
    let uvs: Vec<Vec2> = pts
        .iter()
        .map(|p| {
            Vec2::new(
                p.x / (2.0 * r.max(1e-6)) + 0.5,
                p.z / (2.0 * r.max(1e-6)) + 0.5,
            )
        })
        .collect();
    g.flat(&pts, Some(&uvs));
}

/// 캣멀롬 보간 — 점 사이를 `steps` 칸으로. 1 이면 그대로.
fn catmull_rom_2d(p: &[Vec2], steps: u32) -> Vec<Vec2> {
    if steps <= 1 || p.len() < 3 {
        return p.to_vec();
    }
    let at = |i: isize| p[i.clamp(0, p.len() as isize - 1) as usize];
    let mut out = Vec::new();
    for i in 0..p.len() - 1 {
        let (p0, p1, p2, p3) = (
            at(i as isize - 1),
            at(i as isize),
            at(i as isize + 1),
            at(i as isize + 2),
        );
        for s in 0..steps {
            let t = s as f32 / steps as f32;
            out.push(
                cr(
                    p0.extend(0.0),
                    p1.extend(0.0),
                    p2.extend(0.0),
                    p3.extend(0.0),
                    t,
                )
                .truncate(),
            );
        }
    }
    out.push(p[p.len() - 1]);
    out
}

fn cr(p0: Vec3, p1: Vec3, p2: Vec3, p3: Vec3, t: f32) -> Vec3 {
    let (t2, t3) = (t * t, t * t * t);
    0.5 * (2.0 * p1
        + (p2 - p0) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (3.0 * p1 - p0 - 3.0 * p2 + p3) * t3)
}

/// 스윕 — 경로를 캣멀롬으로 잇고, 평행 이동 프레임으로 단면을 세운다.
#[allow(clippy::too_many_arguments)]
fn sweep_section(profile: SweepProfile, a: f32, flat: f32) -> (f32, f32, f32, f32) {
    let (sa, ca) = a.sin_cos();
    match profile {
        SweepProfile::Round => (ca, sa * flat, ca, sa / flat),
        SweepProfile::Diamond => {
            // x = ca (가로), y = 능선이 뾰족한 마름모 단면 (양끝 ca=±1 에서 두께 0 으로 수렴).
            let x = ca;
            let t = (1.0 - ca.abs()).max(0.0);
            let y = sa.signum() * t.powf(0.88) * flat;
            let ny = sa.signum().max(-1.0);
            let nx = ca.signum() * 0.88 * t.max(0.05).powf(-0.12) * flat;
            (x, y, nx, ny)
        }
        SweepProfile::Crescent => {
            // 앞면(sa >= 0)은 매끈한 아치, 뒷면(sa < 0)은 살짝 오목하게 감싸는 애니 헤어 카드.
            let x = ca;
            let arch = (1.0 - ca * ca).max(0.0);
            let y = if sa >= 0.0 {
                arch.powf(0.72) * flat
            } else {
                (0.18 * arch - 0.34 * (1.0 - ca.abs())) * flat
            };
            let (nx, ny) = if sa >= 0.0 {
                (ca * 1.44 * flat, 1.0)
            } else {
                (ca * 0.4 * flat, -1.0)
            };
            (x, y, nx, ny)
        }
        SweepProfile::Ribbon => {
            // 앞뒤가 평탄하고 양 옆 가장자리가 날카로운 리본·헤어 가닥.
            let x = ca;
            let y = sa * (1.0 - ca * ca * 0.82).max(0.05) * flat;
            let nx = ca * 1.64 * sa.abs() * flat;
            let ny = sa / flat;
            (x, y, nx, ny)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn sweep(
    g: &mut Geo,
    path: &[V3],
    radius: &[f32],
    s: u32,
    steps: u32,
    flat: f32,
    twist: f32,
    twists: &[f32],
    profile: SweepProfile,
    wave: Option<(f32, f32)>,
    caps: (bool, bool),
) -> Result<()> {
    if path.len() < 2 {
        return Err(Error::new("Sweep 경로는 점 2개 이상"));
    }
    if radius.is_empty() || (radius.len() != 1 && radius.len() != path.len()) {
        return Err(Error::new(format!(
            "Sweep 반지름은 1개 또는 경로 점 수({})만큼",
            path.len()
        )));
    }
    if !twists.is_empty() && twists.len() != path.len() {
        return Err(Error::new(format!(
            "Sweep twists 는 비우거나 경로 점 수({})만큼",
            path.len()
        )));
    }
    let p: Vec<Vec3> = path.iter().map(|&q| v(q)).collect();
    let rad_at = |i: usize| {
        if radius.len() == 1 {
            radius[0]
        } else {
            radius[i]
        }
    };
    let tw_at = |i: usize| {
        if twists.is_empty() {
            twist
        } else {
            twists[i]
        }
    };
    let at = |i: isize| p[i.clamp(0, p.len() as isize - 1) as usize];
    // 곡선 점·반지름·비틀림 보간.
    let mut pts = Vec::new();
    let mut rads = Vec::new();
    let mut tws = Vec::new();
    for i in 0..p.len() - 1 {
        for k in 0..steps {
            let t = k as f32 / steps as f32;
            pts.push(cr(
                at(i as isize - 1),
                at(i as isize),
                at(i as isize + 1),
                at(i as isize + 2),
                t,
            ));
            rads.push(rad_at(i) + (rad_at(i + 1) - rad_at(i)) * t);
            tws.push(tw_at(i) + (tw_at(i + 1) - tw_at(i)) * t);
        }
    }
    pts.push(p[p.len() - 1]);
    rads.push(rad_at(p.len() - 1));
    tws.push(tw_at(p.len() - 1));

    let n = pts.len();
    let tangent =
        |k: usize| (pts[(k + 1).min(n - 1)] - pts[k.saturating_sub(1)]).normalize_or(Vec3::Y);
    // 첫 프레임: 접선에 수직인 기준 — 위(Y)와 거의 평행하면 Z 를 쓴다.
    let t0 = tangent(0);
    let up = if t0.dot(Vec3::Y).abs() > 0.95 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    let mut base_nrm = t0.cross(up).normalize();
    let mut prev_t = t0;
    // 길이 비율 (v 좌표).
    let mut len = vec![0.0f32; n];
    for k in 1..n {
        len[k] = len[k - 1] + pts[k].distance(pts[k - 1]);
    }
    let total = len[n - 1].max(1e-6);
    let base = g.v.len() as u32;
    for k in 0..n {
        let t = tangent(k);
        // 평행 이동: 이전 접선→지금 접선 회전을 법선에 적용.
        let q = Quat::from_rotation_arc(prev_t, t);
        base_nrm = (q * base_nrm).normalize_or(base_nrm);
        prev_t = t;
        let nrm = (Quat::from_axis_angle(t, tws[k].to_radians()) * base_nrm).normalize_or(base_nrm);
        let bin = t.cross(nrm).normalize_or(Vec3::Z);
        let v_frac = len[k] / total;
        let rk = if let Some((amp, freq)) = wave {
            rads[k] * (1.0 + amp * (v_frac * TAU * freq).sin().abs())
        } else {
            rads[k]
        };
        for j in 0..=s {
            let a = TAU * j as f32 / s as f32;
            let (px, py, nx, ny) = sweep_section(profile, a, flat);
            let off = nrm * (px * rk) + bin * (py * rk);
            let normal = (nrm * nx + bin * ny).normalize_or(nrm);
            g.push(pts[k] + off, normal, Vec2::new(j as f32 / s as f32, v_frac));
        }
    }
    let row = s + 1;
    for k in 0..n as u32 - 1 {
        for j in 0..s {
            let a = base + k * row + j;
            let b = a + row;
            g.i.extend([a, a + 1, b + 1, a, b + 1, b]);
        }
    }
    {
        for (k, outward, on) in [(0usize, -1.0f32, caps.0), (n - 1, 1.0, caps.1)] {
            if !on || rads[k] < 1e-5 {
                continue;
            }
            let t = tangent(k) * outward;
            let ring: Vec<Vec3> = (0..s)
                .map(|j| g.v[(base + k as u32 * row + j) as usize].pos)
                .collect();
            let mut pts_cap = ring.clone();
            // 바깥에서 봐서 반시계가 되도록.
            let nn = (pts_cap[1] - pts_cap[0]).cross(pts_cap[2] - pts_cap[0]);
            if nn.dot(t) < 0.0 {
                pts_cap.reverse();
            }
            g.flat(&pts_cap, None);
        }
    }
    Ok(())
}

/// 루프 서브디비전 — 위치가 같은 정점을 합친 뒤 한 번 나눈다. 법선은 다시 모은다.
fn subdivide(g: &Geo) -> Geo {
    // 위치로 용접.
    let mut key_of: HashMap<(i64, i64, i64), u32> = HashMap::new();
    let mut pos: Vec<Vec3> = Vec::new();
    let mut uv: Vec<Vec2> = Vec::new();
    let mut remap = Vec::with_capacity(g.v.len());
    for vt in &g.v {
        let q = |x: f32| (x * 1e5).round() as i64;
        let k = (q(vt.pos.x), q(vt.pos.y), q(vt.pos.z));
        let id = *key_of.entry(k).or_insert_with(|| {
            pos.push(vt.pos);
            uv.push(vt.uv);
            (pos.len() - 1) as u32
        });
        remap.push(id);
    }
    let tris: Vec<[u32; 3]> =
        g.i.chunks_exact(3)
            .map(|t| {
                [
                    remap[t[0] as usize],
                    remap[t[1] as usize],
                    remap[t[2] as usize],
                ]
            })
            .filter(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2])
            .collect();

    // 모서리 → 마주보는 정점들.
    let ek = |a: u32, b: u32| (a.min(b), a.max(b));
    let mut opp: HashMap<(u32, u32), Vec<u32>> = HashMap::new();
    for t in &tris {
        for (a, b, c) in [(t[0], t[1], t[2]), (t[1], t[2], t[0]), (t[2], t[0], t[1])] {
            opp.entry(ek(a, b)).or_default().push(c);
        }
    }
    let mut new_pos = pos.clone();
    let mut new_uv = uv.clone();
    let mut edge_vert: HashMap<(u32, u32), u32> = HashMap::new();
    for (&(a, b), cs) in &opp {
        let (pa, pb) = (pos[a as usize], pos[b as usize]);
        let p = if cs.len() == 2 {
            (pa + pb) * 0.375 + (pos[cs[0] as usize] + pos[cs[1] as usize]) * 0.125
        } else {
            (pa + pb) * 0.5
        };
        new_pos.push(p);
        new_uv.push((uv[a as usize] + uv[b as usize]) * 0.5);
        edge_vert.insert((a, b), (new_pos.len() - 1) as u32);
    }
    // 원래 정점 옮기기.
    let mut nbr: Vec<Vec<u32>> = vec![Vec::new(); pos.len()];
    let mut boundary: Vec<Vec<u32>> = vec![Vec::new(); pos.len()];
    for (&(a, b), cs) in &opp {
        nbr[a as usize].push(b);
        nbr[b as usize].push(a);
        if cs.len() == 1 {
            boundary[a as usize].push(b);
            boundary[b as usize].push(a);
        }
    }
    for i in 0..pos.len() {
        let p = pos[i];
        new_pos[i] = if boundary[i].len() == 2 {
            p * 0.75 + (pos[boundary[i][0] as usize] + pos[boundary[i][1] as usize]) * 0.125
        } else if boundary[i].is_empty() && !nbr[i].is_empty() {
            let n = nbr[i].len() as f32;
            let beta = if nbr[i].len() == 3 {
                3.0 / 16.0
            } else {
                3.0 / (8.0 * n)
            };
            let sum: Vec3 = nbr[i].iter().map(|&j| pos[j as usize]).sum();
            p * (1.0 - n * beta) + sum * beta
        } else {
            p
        };
    }
    let mut out_i = Vec::with_capacity(tris.len() * 12);
    for t in &tris {
        let ab = edge_vert[&ek(t[0], t[1])];
        let bc = edge_vert[&ek(t[1], t[2])];
        let ca = edge_vert[&ek(t[2], t[0])];
        out_i.extend([t[0], ab, ca, t[1], bc, ab, t[2], ca, bc, ab, bc, ca]);
    }
    // 면적 가중 법선.
    let mut nrm = vec![Vec3::ZERO; new_pos.len()];
    for t in out_i.chunks_exact(3) {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        let f = (new_pos[b] - new_pos[a]).cross(new_pos[c] - new_pos[a]);
        nrm[a] += f;
        nrm[b] += f;
        nrm[c] += f;
    }
    Geo {
        v: new_pos
            .into_iter()
            .zip(new_uv)
            .zip(nrm)
            .map(|((p, u), n)| Vtx {
                pos: p,
                normal: n.normalize_or(Vec3::Y),
                uv: u,
            })
            .collect(),
        i: out_i,
    }
}

/// 위치가 같은 정점끼리 모아 면적 가중 법선 (변형 뒤 다시 계산할 때).
fn welded_normals(pos: &[Vec3], idx: &[u32], flip: bool) -> Vec<Vec3> {
    let q = |x: f32| (x * 1e5).round() as i64;
    let mut key_of: HashMap<(i64, i64, i64), usize> = HashMap::new();
    let ids: Vec<usize> = pos
        .iter()
        .map(|p| {
            let n = key_of.len();
            *key_of.entry((q(p.x), q(p.y), q(p.z))).or_insert(n)
        })
        .collect();
    let mut acc = vec![Vec3::ZERO; key_of.len()];
    for t in idx.chunks_exact(3) {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        let mut f = (pos[b] - pos[a]).cross(pos[c] - pos[a]);
        if flip {
            f = -f;
        }
        for i in [a, b, c] {
            acc[ids[i]] += f;
        }
    }
    ids.iter().map(|&i| acc[i].normalize_or(Vec3::Y)).collect()
}

/// 부품 공간 평면 투영 UV — 부품 경계 상자를 0..1 로.
fn project_uv(g: &mut Geo, mode: UvSrc, range: Option<((f32, f32), (f32, f32))>) {
    let pick = |p: Vec3| match mode {
        UvSrc::Front => Vec2::new(p.x, p.y),
        UvSrc::Side => Vec2::new(-p.z, p.y),
        _ => Vec2::new(p.x, -p.z),
    };
    let (lo, hi) = match range {
        Some((a, b)) => (Vec2::new(a.0, a.1), Vec2::new(b.0, b.1)),
        None => g.v.iter().fold(
            (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
            |(lo, hi), vt| (lo.min(pick(vt.pos)), hi.max(pick(vt.pos))),
        ),
    };
    let span = (hi - lo).max(Vec2::splat(1e-6));
    for vt in &mut g.v {
        // 범위를 정했으면 밖은 가장자리에 붙인다 — 그림이 반복되어 턱·이마에 또 찍히지 않게.
        let q = ((pick(vt.pos) - lo) / span).clamp(Vec2::ZERO, Vec2::ONE);
        vt.uv = Vec2::new(q.x, 1.0 - q.y);
    }
}

// ------------------------------------------------------------------ 조립

/// 애니풍 2D 얼굴 그림자 SDF 맵 (128×128).
/// u=0(빛 방향 쪽) → u=1(반대쪽 볼)로 갈수록 임계값이 부드럽게 낮아지며,
/// 볼 곡선·콧대 옆 그림자·턱선 굴곡을 깔끔한 일러스트 형태로 고정한다.
fn render_face_sdf() -> crate::export::Rgba8 {
    let size = 128u32;
    let mut img = crate::export::Rgba8::new(size, size);
    for y in 0..size {
        let v = (y as f32 + 0.5) / size as f32;
        for x in 0..size {
            let u = (x as f32 + 0.5) / size as f32;
            // 기본 좌→우 램프 (빛쪽 0.96 .. 반대쪽 0.04)
            let mut d = 0.96 - u * 0.92;
            // 볼 중앙을 넓게 밝게 유지해 측면광에서 반대쪽 볼 외곽에만 깔끔한 초승달 그늘이 지도록
            let cheek = (-((v - 0.70) / 0.16).powi(2) - ((u - 0.56) / 0.24).powi(2)).exp();
            d += cheek * 0.11;
            // 콧대 반대쪽 작은 삼각 그림자 포켓 (측면광이 강할 때 콧대 옆에 애니풍 코 그림자 출현)
            let nose_shadow = (-((v - 0.72) / 0.08).powi(2) - ((u - 0.56) / 0.07).powi(2)).exp();
            d -= nose_shadow * 0.14;
            // 반대쪽 아래 턱선 음영 강조
            let jaw = (-((v - 0.88) / 0.11).powi(2) - ((u - 0.76) / 0.22).powi(2)).exp();
            d -= jaw * 0.10;
            // 턱 끝 작은 반사광 보호
            let chin_hi = (-((v - 0.94) / 0.05).powi(2) - ((u - 0.48) / 0.12).powi(2)).exp();
            d += chin_hi * 0.06;
            let val = (d.clamp(0.0, 1.0) * 255.0).round() as u8;
            img.put(x, y, [val, val, val, 255]);
        }
    }
    img
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn parse_color(s: &str) -> Option<[f32; 4]> {
    let h = s.strip_prefix('#')?;
    let byte = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    let (r, g, b) = (byte(0)?, byte(2)?, byte(4)?);
    let a = match h.len() {
        6 => 255,
        8 => byte(6)?,
        _ => return None,
    };
    let lin = |x: u8| srgb_to_linear(f32::from(x) / 255.0);
    Some([lin(r), lin(g), lin(b), f32::from(a) / 255.0])
}

fn color3(s: &Option<String>, what: &str, name: &str) -> Result<Option<[f32; 3]>> {
    match s {
        None => Ok(None),
        Some(c) => parse_color(c)
            .map(|c| Some([c[0], c[1], c[2]]))
            .ok_or_else(|| Error::new(format!("재질 {name}: {what} 색은 \"#rrggbb\" ({c})"))),
    }
}

/// `_l`↔`_r`, `.L`↔`.R`, `Left`↔`Right` — 거울 복제 이름.
fn swap_side(name: &str) -> Option<String> {
    for (a, b) in [
        ("_l", "_r"),
        ("_L", "_R"),
        (".l", ".r"),
        (".L", ".R"),
        ("Left", "Right"),
        ("left", "right"),
    ] {
        if let Some(stem) = name.strip_suffix(a) {
            return Some(format!("{stem}{b}"));
        }
        if let Some(stem) = name.strip_suffix(b) {
            return Some(format!("{stem}{a}"));
        }
    }
    None
}

/// 재질별로 모은 삼각형.
#[derive(Debug, Default)]
struct Prim {
    pos: Vec<Vec3>,
    normal: Vec<Vec3>,
    uv: Vec<Vec2>,
    colors: Vec<[f32; 4]>,
    joints: Vec<[u16; 4]>,
    weights: Vec<[f32; 4]>,
    idx: Vec<u32>,
}

/// 부품 하나가 놓인 곳 — 표정 모프 계산용.
#[derive(Debug)]
struct Placed {
    /// 원본 부품 이름 (거울 복제본도 원본 이름).
    source: String,
    /// 보이는 이름 — 거울 복제본은 반대쪽 이름(`arm_l` → `arm_r`), 이름 없는 부품은 `부품 3`.
    display: String,
    /// 묶인 뼈 이름 (거울 복제본은 반대쪽 뼈).
    bone_name: Option<String>,
    mirrored: bool,
    prim: usize,
    start: usize,
    geo: Geo,
    /// 부품 행렬 (거울이면 반사 포함).
    m: Mat4,
    /// 그려지는 감기 그대로의 삼각형 (부품 안 번호) — 껍질·표면 부착용.
    tris: Vec<u32>,
    /// `hidden` 부품의 펼친 위치 (기본 위치는 한 점으로 접혀 있다).
    full: Option<Vec<Vec3>>,
}

#[derive(Debug)]
struct Builder {
    dir: PathBuf,
    mat_index: HashMap<String, usize>,
    bone_index: HashMap<String, usize>,
    prims: Vec<Prim>,
    placed: Vec<Placed>,
}

/// 뼈 선분 (머리 → 꼬리). 꼬리는 자식 머리 평균, 자식이 없으면 부모 방향으로 조금 연장.
fn bone_segments(src: &ModelSrc, index: &HashMap<String, usize>) -> Vec<(Vec3, Vec3)> {
    let heads: Vec<Vec3> = src.bones.iter().map(|b| v(b.head)).collect();
    (0..src.bones.len())
        .map(|i| {
            let kids: Vec<Vec3> = src
                .bones
                .iter()
                .enumerate()
                .filter(|(_, b)| b.parent.as_ref().is_some_and(|p| index[p] == i))
                .map(|(k, _)| heads[k])
                .collect();
            let tail = if kids.is_empty() {
                match src.bones[i].parent.as_ref().map(|p| heads[index[p]]) {
                    Some(ph) => heads[i] + (heads[i] - ph) * 0.5,
                    None => heads[i] + Vec3::Y * 0.1,
                }
            } else {
                kids.iter().copied().sum::<Vec3>() / kids.len() as f32
            };
            (heads[i], tail)
        })
        .collect()
}

fn seg_dist(p: Vec3, a: Vec3, b: Vec3) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

impl Builder {
    fn new(src: &ModelSrc, dir: &Path) -> Result<Self> {
        let mat_index: HashMap<String, usize> = src
            .materials
            .keys()
            .enumerate()
            .map(|(i, k)| (k.clone(), i))
            .collect();
        let mut bone_index = HashMap::new();
        for (i, b) in src.bones.iter().enumerate() {
            if bone_index.insert(b.name.clone(), i).is_some() {
                return Err(Error::new(format!("뼈 이름이 겹침: {}", b.name)));
            }
        }
        for b in &src.bones {
            if let Some(p) = &b.parent {
                if !bone_index.contains_key(p) {
                    return Err(Error::new(format!("뼈 {}: 없는 부모 {p}", b.name)));
                }
                if p == &b.name {
                    return Err(Error::new(format!("뼈 {}: 자기 자신이 부모", b.name)));
                }
            }
        }
        // 순환 검사 — 부모를 따라가다 뼈 수를 넘으면 순환.
        for b in &src.bones {
            let mut cur = b.parent.as_deref();
            let mut steps = 0;
            while let Some(p) = cur {
                steps += 1;
                if steps > src.bones.len() {
                    return Err(Error::new(format!("뼈 {}: 부모가 순환함", b.name)));
                }
                cur = src.bones[bone_index[p]].parent.as_deref();
            }
        }
        for (name, m) in &src.materials {
            if parse_color(&m.color).is_none() {
                return Err(Error::new(format!(
                    "재질 {name}: 색은 \"#rrggbb\" 또는 \"#rrggbbaa\" ({})",
                    m.color
                )));
            }
            color3(&m.shade, "shade", name)?;
            if let Some(e) = &m.eye {
                e.validate()
                    .map_err(|err| Error::new(format!("재질 {name}: {err}")))?;
            }
            if let Some(mo) = &m.mouth {
                mo.validate()
                    .map_err(|err| Error::new(format!("재질 {name}: {err}")))?;
            }
            if usize::from(m.texture.is_some())
                + usize::from(m.eye.is_some())
                + usize::from(m.mouth.is_some())
                > 1
            {
                return Err(Error::new(format!(
                    "재질 {name}: texture·eye·mouth 는 하나만"
                )));
            }
            color3(&m.rim, "rim", name)?;
            color3(&m.emissive, "emissive", name)?;
            color3(&m.hair_shine, "hair_shine", name)?;
            if let Some(o) = &m.outline {
                color3(&o.color, "outline", name)?;
            }
        }
        let segments = bone_segments(src, &bone_index);
        let parent_of = |i: usize| src.bones[i].parent.as_ref().map(|p| bone_index[p]);

        let mut prims: Vec<Prim> = (0..mat_index.len()).map(|_| Prim::default()).collect();
        let mut placed = Vec::new();
        let mut names: HashMap<String, usize> = HashMap::new();
        for (k, part) in src.parts.iter().enumerate() {
            let label = if part.name.is_empty() {
                format!("부품 {k}")
            } else {
                format!("부품 {}", part.name)
            };
            if !part.name.is_empty() && names.insert(part.name.clone(), k).is_some() {
                return Err(Error::new(format!("{label}: 이름이 겹침")));
            }
            let mi = *mat_index
                .get(&part.material)
                .ok_or_else(|| Error::new(format!("{label}: 없는 재질 {}", part.material)))?;
            if part.bone.is_none() && !src.bones.is_empty() {
                return Err(Error::new(format!(
                    "{label}: 뼈가 있는 모델은 부품마다 bone 을 적는다"
                )));
            }
            if part.subdivide > 3 {
                return Err(Error::new(format!("{label}: subdivide 는 0~3")));
            }
            // 앞서 놓은 부품의 첫 복제본 — (위치, 법선, 삼각형).
            let surface_of = |name: &str| -> Result<(Vec<Vec3>, Vec<Vec3>, Vec<u32>)> {
                let pl = placed
                    .iter()
                    .find(|pl: &&Placed| pl.source == name && !pl.mirrored)
                    .ok_or_else(|| {
                        Error::new(format!(
                            "{label}: {name} 은(는) 이 부품보다 앞에 있어야 한다"
                        ))
                    })?;
                let pr: &Prim = &prims[pl.prim];
                let n = pl.geo.v.len();
                Ok((
                    pr.pos[pl.start..pl.start + n].to_vec(),
                    pr.normal[pl.start..pl.start + n].to_vec(),
                    pl.tris.clone(),
                ))
            };
            let is_shell = matches!(part.shape, Shape::Shell { .. });
            let mut geo = match &part.shape {
                Shape::Shell {
                    of,
                    offset,
                    facing,
                    min,
                    above,
                    below,
                    region,
                } => {
                    let (pos, nrm, tris) = surface_of(of)?;
                    let face = facing.map(|f| v(f).normalize_or(Vec3::Z));
                    let mut g = Geo::default();
                    let mut map: HashMap<u32, u32> = HashMap::new();
                    for t in tris.chunks_exact(3) {
                        let c =
                            (pos[t[0] as usize] + pos[t[1] as usize] + pos[t[2] as usize]) / 3.0;
                        let n = (nrm[t[0] as usize] + nrm[t[1] as usize] + nrm[t[2] as usize])
                            .normalize_or(Vec3::Y);
                        let outside_region = region.is_some_and(|((x0, y0), (x1, y1))| {
                            // 삼각형 한 점이라도 사각형 안이면 남긴다 (가장자리 그림이 잘리지 않게).
                            !t.iter().any(|&i| {
                                let p = pos[i as usize];
                                p.x >= x0 && p.x <= x1 && p.y >= y0 && p.y <= y1
                            })
                        });
                        if face.is_some_and(|f| n.dot(f) < *min)
                            || above.is_some_and(|y| c.y < y)
                            || below.is_some_and(|y| c.y > y)
                            || outside_region
                        {
                            continue;
                        }
                        for &i in t {
                            let id = *map.entry(i).or_insert_with(|| {
                                let (p, n) = (pos[i as usize], nrm[i as usize]);
                                g.push(p + n * *offset, n, Vec2::ZERO)
                            });
                            g.i.push(id);
                        }
                    }
                    if g.i.is_empty() {
                        return Err(Error::new(format!("{label}: Shell 조건에 맞는 면이 없음")));
                    }
                    if part.uv == UvSrc::Auto {
                        project_uv(&mut g, UvSrc::Front, part.uv_box);
                    }
                    g
                }
                Shape::Sweep {
                    path,
                    radius,
                    segments,
                    steps,
                    flat,
                    twist,
                    twists,
                    profile,
                    wave,
                    cap,
                } if part.attach.is_some() => {
                    let at = part
                        .attach
                        .as_ref()
                        .map(|a| (a.part.as_str(), a.socket, a.radius));
                    let (target, socket, socket_r) = at.unwrap_or(("", Socket::Shoulder, None));
                    let tsrc = src
                        .parts
                        .iter()
                        .take(k)
                        .find(|p| p.name == target)
                        .ok_or_else(|| {
                            Error::new(format!("{label}: attach 대상 {target} 이(가) 앞에 없음"))
                        })?;
                    let first_r = radius.first().copied().unwrap_or(0.03);
                    let r0 = socket_r.unwrap_or(first_r * 1.25);
                    let pts = torso_socket(&tsrc.shape, socket, r0).ok_or_else(|| {
                        Error::new(format!(
                            "{label}: attach 대상 {target} 은(는) Torso 여야 한다"
                        ))
                    })?;
                    let tm = placed
                        .iter()
                        .find(|pl| pl.source == target && !pl.mirrored)
                        .map_or(Mat4::IDENTITY, |pl| pl.m);
                    // 경로 첫 점의 X 부호로 좌우.
                    let side = if path.first().is_some_and(|p| p.0 < 0.0) {
                        -1.0
                    } else {
                        1.0
                    };
                    let mut full_path: Vec<V3> = Vec::new();
                    let mut full_rad: Vec<f32> = Vec::new();
                    let per_point = radius.len() == path.len();
                    for (q, rs) in &pts {
                        let w = tm.transform_point3(Vec3::new(q.x * side, q.y, q.z));
                        full_path.push((w.x, w.y, w.z));
                        full_rad.push(r0 * rs);
                    }
                    full_path.extend(path.iter().copied());
                    if per_point {
                        full_rad.extend(radius.iter().copied());
                    } else {
                        full_rad.extend(std::iter::repeat_n(first_r, path.len()));
                    }
                    let mut full_twists: Vec<f32> = Vec::new();
                    if !twists.is_empty() {
                        let first_tw = twists.first().copied().unwrap_or(*twist);
                        full_twists.extend(std::iter::repeat_n(first_tw, pts.len()));
                        full_twists.extend(twists.iter().copied());
                    }
                    let mut g = Geo::default();
                    sweep(
                        &mut g,
                        &full_path,
                        &full_rad,
                        segs(*segments, 12),
                        steps.unwrap_or(6).clamp(1, 32),
                        flat.unwrap_or(1.0).max(0.01),
                        *twist,
                        &full_twists,
                        *profile,
                        *wave,
                        (*cap && socket == Socket::Shoulder, *cap),
                    )
                    .map_err(|e| Error::new(format!("{label}: {e}")))?;
                    g
                }
                _ => {
                    if part.attach.is_some() {
                        return Err(Error::new(format!("{label}: attach 는 Sweep 에만")));
                    }
                    shape_geo(&part.shape).map_err(|e| Error::new(format!("{label}: {e}")))?
                }
            };
            for _ in 0..part.subdivide {
                geo = subdivide(&geo);
            }
            if part.uv != UvSrc::Auto {
                project_uv(&mut geo, part.uv, part.uv_box);
            }
            if let Some(((u0, v0), (u1, v1))) = part.uv_rect {
                let du = u1 - u0;
                let dv = v1 - v0;
                for vt in &mut geo.v {
                    vt.uv.x = u0 + vt.uv.x * du;
                    vt.uv.y = v0 + vt.uv.y * dv;
                }
            }
            let (mut at, mut rot) = (v(part.at), euler(part.rotate));
            if let Some(st) = &part.stick {
                let (pos, nrm, tris) = surface_of(&st.part)?;
                let (hit, n) = ray_front(at.x, at.y, &pos, &nrm, &tris).ok_or_else(|| {
                    Error::new(format!(
                        "{label}: ({}, {}) 정면에 {} 표면이 없음",
                        at.x, at.y, st.part
                    ))
                })?;
                at = hit + n * st.offset;
                if st.align {
                    rot = Quat::from_rotation_arc(Vec3::Z, n) * rot;
                }
            }
            let m = if is_shell {
                Mat4::IDENTITY
            } else {
                Mat4::from_scale_rotation_translation(v(part.scale), rot, at)
            };
            let mirrors: &[bool] = if part.mirror {
                &[false, true]
            } else {
                &[false]
            };
            let reps = part.repeat.as_ref().map_or(1, |r| r.count.clamp(1, 256));
            let copies: Vec<(bool, u32)> = mirrors
                .iter()
                .flat_map(|&mi| (0..reps).map(move |k| (mi, k)))
                .collect();
            let smooth_shape =
                !matches!(part.shape, Shape::Box { .. } | Shape::Mesh { .. }) || part.subdivide > 0;
            let reflect = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
            let base_name = if part.name.is_empty() {
                format!("부품 {k}")
            } else {
                part.name.clone()
            };
            for (mirrored, k) in copies {
                let mk = match &part.repeat {
                    Some(r) => {
                        let kf = k as f32;
                        let rot = euler((r.rotate.0 * kf, r.rotate.1 * kf, r.rotate.2 * kf));
                        Mat4::from_translation(v(r.pivot))
                            * Mat4::from_quat(rot)
                            * Mat4::from_translation(-v(r.pivot) + v(r.at) * kf)
                            * m
                    }
                    None => m,
                };
                let mm = if mirrored { reflect * mk } else { mk };
                // 뼈: 거울 복제본은 반대쪽 뼈가 있으면 그쪽으로.
                let bone_name = part.bone.as_ref().map(|b| {
                    if mirrored {
                        swap_side(b)
                            .filter(|s| bone_index.contains_key(s))
                            .unwrap_or_else(|| b.clone())
                    } else {
                        b.clone()
                    }
                });
                let bone = match &bone_name {
                    Some(b) => Some(
                        *bone_index
                            .get(b)
                            .ok_or_else(|| Error::new(format!("{label}: 없는 뼈 {b}")))?,
                    ),
                    None => None,
                };
                let mut candidates: Vec<usize> = Vec::new();
                if let (Some(b), SkinSrc::Smooth) = (bone, part.skin) {
                    candidates.push(b);
                    candidates.extend(parent_of(b));
                    candidates.extend((0..src.bones.len()).filter(|&c| parent_of(c) == Some(b)));
                    for extra in &part.blend_with {
                        let e = if mirrored {
                            swap_side(extra)
                                .filter(|s| bone_index.contains_key(s))
                                .unwrap_or_else(|| extra.clone())
                        } else {
                            extra.clone()
                        };
                        candidates.push(*bone_index.get(&e).ok_or_else(|| {
                            Error::new(format!("{label}: blend_with 에 없는 뼈 {e}"))
                        })?);
                    }
                    candidates.sort_unstable();
                    candidates.dedup();
                }

                let nm = mm.inverse().transpose();
                let flip = mm.determinant() < 0.0;
                // 위치: 부품 행렬 → 소프트 변형 (거울 전 좌표) → 거울.
                let positions: Vec<Vec3> = geo
                    .v
                    .iter()
                    .map(|vt| {
                        let mut q = mk.transform_point3(vt.pos);
                        for d in &part.deform {
                            q += d.displace(q);
                        }
                        if mirrored {
                            reflect.transform_point3(q)
                        } else {
                            q
                        }
                    })
                    .collect();
                let normals: Vec<Vec3> = match part.normals {
                    NormalsSrc::Sphere | NormalsSrc::SphereAt(_) => {
                        let mut c = match part.normals {
                            NormalsSrc::SphereAt(c) => v(c),
                            _ => mk.transform_point3(Vec3::ZERO),
                        };
                        if mirrored {
                            c.x = -c.x;
                        }
                        positions
                            .iter()
                            .map(|q| (*q - c).normalize_or(Vec3::Y))
                            .collect()
                    }
                    NormalsSrc::Auto if !part.deform.is_empty() && smooth_shape => {
                        welded_normals(&positions, &geo.i, flip)
                    }
                    NormalsSrc::Auto => geo
                        .v
                        .iter()
                        .map(|vt| nm.transform_vector3(vt.normal).normalize_or(Vec3::Y))
                        .collect(),
                };
                // 숨김: 기본 위치를 접는 점 하나로 (머리 속으로 3cm), 펼친 위치는 표정용으로 남긴다.
                let (positions, full) = if part.hidden {
                    let mut c = mk.transform_point3(v(part.pivot)) - Vec3::Z * 0.03;
                    if mirrored {
                        c.x = -c.x;
                    }
                    (vec![c; positions.len()], Some(positions))
                } else {
                    (positions, None)
                };
                let grad = match &part.gradient {
                    Some(gr) => {
                        let a = parse_color(&gr.from).ok_or_else(|| {
                            Error::new(format!(
                                "{label}: gradient.from 색은 \"#rrggbb\"/\"#rrggbbaa\" ({})",
                                gr.from
                            ))
                        })?;
                        let b = parse_color(&gr.to).ok_or_else(|| {
                            Error::new(format!(
                                "{label}: gradient.to 색은 \"#rrggbb\"/\"#rrggbbaa\" ({})",
                                gr.to
                            ))
                        })?;
                        Some((a, b))
                    }
                    None => None,
                };
                let p = &mut prims[mi];
                let start = p.pos.len();
                for (vt, (&wp, &wn)) in geo.v.iter().zip(positions.iter().zip(&normals)) {
                    p.pos.push(wp);
                    p.normal.push(wn);
                    p.uv.push(vt.uv);
                    let col = match grad {
                        Some((a, b)) => {
                            let t = vt.uv.y.clamp(0.0, 1.0);
                            [
                                a[0] + (b[0] - a[0]) * t,
                                a[1] + (b[1] - a[1]) * t,
                                a[2] + (b[2] - a[2]) * t,
                                a[3] + (b[3] - a[3]) * t,
                            ]
                        }
                        None => [1.0; 4],
                    };
                    p.colors.push(col);
                    let (j, w) = skin_weights(wp, bone, &candidates, &segments);
                    p.joints.push(j);
                    p.weights.push(w);
                }
                for t in geo.i.chunks_exact(3) {
                    let b = start as u32;
                    if flip {
                        p.idx.extend([b + t[0], b + t[2], b + t[1]]);
                    } else {
                        p.idx.extend([b + t[0], b + t[1], b + t[2]]);
                    }
                }
                let display = if mirrored {
                    swap_side(&base_name).unwrap_or_else(|| format!("{base_name} (거울)"))
                } else {
                    base_name.clone()
                };
                placed.push(Placed {
                    source: part.name.clone(),
                    display,
                    bone_name: bone_name.clone(),
                    mirrored,
                    prim: mi,
                    start,
                    geo: Geo {
                        v: geo.v.clone(),
                        i: Vec::new(),
                    },
                    m: mm,
                    full,
                    tris: geo
                        .i
                        .chunks_exact(3)
                        .flat_map(|t| {
                            if flip {
                                [t[0], t[2], t[1]]
                            } else {
                                [t[0], t[1], t[2]]
                            }
                        })
                        .collect(),
                });
            }
        }
        if prims.iter().all(|p| p.idx.is_empty()) {
            return Err(Error::new("부품이 없음"));
        }
        for e in &src.expressions {
            for d in &e.deform {
                if let Some(bad) = d.parts.iter().find(|p| !names.contains_key(*p)) {
                    return Err(Error::new(format!(
                        "표정 {}: deform 에 없는 부품 {bad}",
                        e.name
                    )));
                }
            }
            for ep in &e.parts {
                if !names.contains_key(&ep.part) {
                    return Err(Error::new(format!(
                        "표정 {}: 없는 부품 {} (부품에 name 을 적어야 표정에 쓸 수 있다)",
                        e.name, ep.part
                    )));
                }
            }
        }
        Ok(Self {
            dir: dir.to_owned(),
            mat_index,
            bone_index,
            prims,
            placed,
        })
    }

    /// 스프링 본 → `VRMC_springBone` 확장 (노드 번호 = 뼈 번호 + 1).
    fn springs_ext(&self, src: &ModelSrc) -> Result<Option<Value>> {
        if src.springs.is_empty() {
            return Ok(None);
        }
        let side = |name: &str, mirrored: bool, exists: &dyn Fn(&str) -> bool| -> String {
            if mirrored {
                swap_side(name)
                    .filter(|s| exists(s))
                    .unwrap_or_else(|| name.to_owned())
            } else {
                name.to_owned()
            }
        };
        let bone_exists = |n: &str| self.bone_index.contains_key(n);
        let heads: Vec<Vec3> = src.bones.iter().map(|b| v(b.head)).collect();
        // 충돌체 (거울 복제 포함).
        let mut colliders = Vec::new();
        let mut collider_names: Vec<String> = Vec::new();
        for c in &src.colliders {
            let copies: &[bool] = if c.mirror { &[false, true] } else { &[false] };
            for &m in copies {
                let bone = side(&c.bone, m, &bone_exists);
                let bi = *self
                    .bone_index
                    .get(&bone)
                    .ok_or_else(|| Error::new(format!("충돌체 {}: 없는 뼈 {bone}", c.name)))?;
                let mut at = v(c.at);
                if m {
                    at.x = -at.x;
                }
                let name = if m {
                    swap_side(&c.name).unwrap_or_else(|| format!("{}_mirror", c.name))
                } else {
                    c.name.clone()
                };
                colliders.push(json!({
                    "node": bi + 1,
                    "shape": { "sphere": { "offset": (at - heads[bi]).to_array(), "radius": c.radius } },
                }));
                collider_names.push(name);
            }
        }
        let children = |b: usize| -> Vec<usize> {
            (0..src.bones.len())
                .filter(|&c| {
                    src.bones[c]
                        .parent
                        .as_ref()
                        .is_some_and(|p| self.bone_index[p] == b)
                })
                .collect()
        };
        let mut groups = Vec::new();
        let mut springs = Vec::new();
        for (k, sp) in src.springs.iter().enumerate() {
            let label = if sp.name.is_empty() {
                format!("스프링 {k}")
            } else {
                format!("스프링 {}", sp.name)
            };
            let copies: &[bool] = if sp.mirror { &[false, true] } else { &[false] };
            for &m in copies {
                let col_exists = |n: &str| collider_names.iter().any(|c| c == n);
                let group: Vec<usize> = sp
                    .colliders
                    .iter()
                    .map(|c| {
                        let n = side(c, m, &col_exists);
                        collider_names
                            .iter()
                            .position(|x| *x == n)
                            .ok_or_else(|| Error::new(format!("{label}: 없는 충돌체 {n}")))
                    })
                    .collect::<Result<_>>()?;
                let group_idx = (!group.is_empty()).then(|| {
                    groups.push(json!({ "colliders": group }));
                    groups.len() - 1
                });
                for root in &sp.bones {
                    let name = side(root, m, &bone_exists);
                    let bi = *self
                        .bone_index
                        .get(&name)
                        .ok_or_else(|| Error::new(format!("{label}: 없는 뼈 {name}")))?;
                    // 뿌리부터 첫 자식을 따라 사슬 (갈래가 있으면 첫 갈래).
                    let mut chain = vec![bi];
                    while let Some(&c) = children(*chain.last().unwrap_or(&bi)).first() {
                        chain.push(c);
                    }
                    let joints: Vec<Value> = chain
                        .iter()
                        .map(|&j| {
                            json!({
                                "node": j + 1,
                                "hitRadius": sp.radius,
                                "stiffness": sp.stiffness,
                                "gravityPower": sp.gravity,
                                "gravityDir": [0.0, -1.0, 0.0],
                                "dragForce": sp.drag.clamp(0.0, 1.0),
                            })
                        })
                        .collect();
                    let mut entry = json!({ "name": name, "joints": joints });
                    if let Some(g) = group_idx {
                        entry["colliderGroups"] = json!([g]);
                    }
                    springs.push(entry);
                }
            }
        }
        Ok(Some(json!({
            "specVersion": "1.0",
            "colliders": colliders,
            "colliderGroups": groups,
            "springs": springs,
        })))
    }

    /// 표정마다, 프리미티브마다 위치·법선 변위.
    fn morphs(&self, src: &ModelSrc) -> Vec<Vec<(Vec<Vec3>, Vec<Vec3>)>> {
        src.expressions
            .iter()
            .map(|e| {
                let mut per_prim: Vec<(Vec<Vec3>, Vec<Vec3>)> = self
                    .prims
                    .iter()
                    .map(|p| (vec![Vec3::ZERO; p.pos.len()], vec![Vec3::ZERO; p.pos.len()]))
                    .collect();
                for ep in &e.parts {
                    let ex = Mat4::from_translation(v(ep.pivot))
                        * Mat4::from_scale_rotation_translation(
                            v(ep.scale),
                            euler(ep.rotate),
                            v(ep.at),
                        )
                        * Mat4::from_translation(-v(ep.pivot));
                    for pl in self.placed.iter().filter(|pl| pl.source == ep.part) {
                        if pl.mirrored && !ep.mirror {
                            continue;
                        }
                        let moved = pl.m * ex;
                        let nm0 = pl.m.inverse().transpose();
                        let nm1 = moved.inverse().transpose();
                        let (dp, dn) = &mut per_prim[pl.prim];
                        // 숨김 부품: show 면 접힌 점 → 펼친 위치(+변형), 아니면 그대로 숨김.
                        if let Some(full) = &pl.full {
                            if !ep.show {
                                continue;
                            }
                            let base = &self.prims[pl.prim].pos;
                            for (k, vt) in pl.geo.v.iter().enumerate() {
                                let i = pl.start + k;
                                let extra =
                                    moved.transform_point3(vt.pos) - pl.m.transform_point3(vt.pos);
                                dp[i] = full[k] + extra - base[i];
                            }
                            continue;
                        }
                        for (k, vt) in pl.geo.v.iter().enumerate() {
                            let i = pl.start + k;
                            dp[i] = moved.transform_point3(vt.pos) - pl.m.transform_point3(vt.pos);
                            dn[i] = nm1.transform_vector3(vt.normal).normalize_or(Vec3::Y)
                                - nm0.transform_vector3(vt.normal).normalize_or(Vec3::Y);
                        }
                    }
                }
                for d in &e.deform {
                    let mut ds = vec![d.clone()];
                    if d.mirror && d.at.0.abs() > 1e-6 {
                        ds.push(d.mirrored());
                    }
                    for pl in &self.placed {
                        if !d.parts.is_empty() && !d.parts.contains(&pl.source) {
                            continue;
                        }
                        let (dp, _) = &mut per_prim[pl.prim];
                        let prim = &self.prims[pl.prim];
                        for k in 0..pl.geo.v.len() {
                            let i = pl.start + k;
                            let q = prim.pos[i] + dp[i];
                            for dd in &ds {
                                dp[i] += dd.displace(q);
                            }
                        }
                    }
                }
                per_prim
            })
            .collect()
    }

    fn texture(&self, spec: &str) -> Result<(Vec<u8>, bool)> {
        let (file, frame) = match spec.split_once('#') {
            Some((f, n)) => (f, Some(n)),
            None => (spec, None),
        };
        let path = self.dir.join(file);
        if path.extension().is_some_and(|e| e == "canvas") {
            let name = frame.ok_or_else(|| {
                Error::new(format!(
                    "텍스처 {spec}: .canvas 는 \"파일.canvas#그림이름\" 으로"
                ))
            })?;
            let doc = crate::parse::parse_file(&path)
                .map_err(|e| Error::new(format!("텍스처 {}: {e}", path.display())))?;
            let bm = crate::resolve::Resolver::new(&doc)
                .get(name)
                .map_err(|e| Error::new(format!("텍스처 {spec}: {e}")))?;
            let img = crate::export::bitmap_rgba(&bm, &doc.palette);
            return Ok((crate::export::encode_png(&img)?, true));
        }
        let bytes = std::fs::read(&path)
            .map_err(|e| Error::new(format!("텍스처 {}: {e}", path.display())))?;
        if !bytes.starts_with(b"\x89PNG") {
            return Err(Error::new(format!("텍스처 {spec}: PNG 만 된다")));
        }
        Ok((bytes, false))
    }

    fn finish(self, src: &ModelSrc) -> Result<Built> {
        let mut bin = Bin::default();
        let skinned = !src.bones.is_empty();
        let mut ext_used: Vec<&str> = Vec::new();

        // 재질 (BTreeMap 순서 = 번호 순서) · 텍스처.
        let mut images = Vec::new();
        let mut image_cache: std::collections::HashMap<String, (usize, bool)> =
            std::collections::HashMap::new();
        let mut textures = Vec::new();
        let mut samplers = vec![json!({ "magFilter": 9729, "minFilter": 9987 })];
        let mut nearest_sampler: Option<usize> = None;
        let mut materials = Vec::new();
        for (name, m) in &src.materials {
            let c = parse_color(&m.color).unwrap_or([1.0; 4]);
            let mut mat = json!({
                "name": name,
                "pbrMetallicRoughness": {
                    "baseColorFactor": c,
                    "metallicFactor": m.metallic,
                    "roughnessFactor": m.roughness,
                }
            });
            match m.alpha {
                AlphaSrc::Opaque if c[3] < 1.0 => mat["alphaMode"] = json!("BLEND"),
                AlphaSrc::Opaque => {}
                AlphaSrc::Mask(cut) => {
                    mat["alphaMode"] = json!("MASK");
                    mat["alphaCutoff"] = json!(cut);
                }
                AlphaSrc::Blend => mat["alphaMode"] = json!("BLEND"),
            }
            if m.double_sided {
                mat["doubleSided"] = json!(true);
            }
            if let Some(e) = color3(&m.emissive, "emissive", name)? {
                mat["emissiveFactor"] = json!(e);
            }
            let generated = match (&m.eye, &m.mouth) {
                (Some(e), _) => Some((crate::export::encode_png(&e.render())?, false)),
                (None, Some(mo)) => Some((crate::export::encode_png(&mo.render())?, false)),
                (None, None) => None,
            };
            let tex_src = if let Some(spec) = &m.texture {
                if let Some(&(img_idx, from_canvas)) = image_cache.get(spec) {
                    Some((img_idx, from_canvas))
                } else {
                    let (png, from_canvas) = self.texture(spec)?;
                    let view = bin.view(&png, None);
                    let img_idx = images.len();
                    images.push(json!({ "bufferView": view, "mimeType": "image/png" }));
                    image_cache.insert(spec.clone(), (img_idx, from_canvas));
                    Some((img_idx, from_canvas))
                }
            } else if let Some((png, from_canvas)) = generated {
                let view = bin.view(&png, None);
                let img_idx = images.len();
                images.push(json!({ "bufferView": view, "mimeType": "image/png" }));
                Some((img_idx, from_canvas))
            } else {
                None
            };
            if let Some((img_idx, from_canvas)) = tex_src {
                let nearest = match m.filter {
                    Filter::Nearest => true,
                    Filter::Linear => false,
                    Filter::Auto => from_canvas,
                };
                let sampler = if nearest {
                    *nearest_sampler.get_or_insert_with(|| {
                        samplers.push(json!({ "magFilter": 9728, "minFilter": 9984 }));
                        samplers.len() - 1
                    })
                } else {
                    0
                };
                textures.push(json!({ "source": img_idx, "sampler": sampler }));
                mat["pbrMetallicRoughness"]["baseColorTexture"] =
                    json!({ "index": textures.len() - 1 });
            }
            let mut exts = serde_json::Map::new();
            if m.unlit {
                exts.insert("KHR_materials_unlit".into(), json!({}));
                if !ext_used.contains(&"KHR_materials_unlit") {
                    ext_used.push("KHR_materials_unlit");
                }
            }
            let toon = m.shade.is_some()
                || m.toony.is_some()
                || m.rim.is_some()
                || m.outline.is_some()
                || m.hair_shine.is_some()
                || m.face_sdf;
            if toon {
                let shade = color3(&m.shade, "shade", name)?.unwrap_or([
                    c[0] * 0.55,
                    c[1] * 0.5,
                    c[2] * 0.62,
                ]);
                let mut mt = json!({
                    "specVersion": "1.0",
                    "shadeColorFactor": shade,
                    "shadingToonyFactor": m.toony.unwrap_or(0.9),
                    "shadingShiftFactor": m.shift.unwrap_or(0.0),
                    "parametricRimColorFactor": color3(&m.rim, "rim", name)?.unwrap_or([0.0; 3]),
                    "parametricRimFresnelPowerFactor": m.rim_power.unwrap_or(5.0),
                    "outlineWidthMode": "none",
                });
                if let Some(o) = &m.outline {
                    mt["outlineWidthMode"] = json!(if o.screen {
                        "screenCoordinates"
                    } else {
                        "worldCoordinates"
                    });
                    mt["outlineWidthFactor"] = json!(o.width);
                    mt["outlineColorFactor"] =
                        json!(color3(&o.color, "outline", name)?.unwrap_or([
                            shade[0] * 0.3,
                            shade[1] * 0.3,
                            shade[2] * 0.3
                        ]));
                }
                if m.render_order != 0 {
                    mt["renderQueueOffsetNumber"] = json!(m.render_order);
                }
                if m.face_sdf {
                    let png = crate::export::encode_png(&render_face_sdf())?;
                    let view = bin.view(&png, None);
                    images.push(json!({ "bufferView": view, "mimeType": "image/png" }));
                    textures.push(json!({ "source": images.len() - 1, "sampler": 0 }));
                    mt["shadeMultiplyTexture"] = json!({ "index": textures.len() - 1 });
                } else if mat["pbrMetallicRoughness"]
                    .get("baseColorTexture")
                    .is_some()
                {
                    mt["shadeMultiplyTexture"] =
                        mat["pbrMetallicRoughness"]["baseColorTexture"].clone();
                }
                exts.insert("VRMC_materials_mtoon".into(), mt);
                if !ext_used.contains(&"VRMC_materials_mtoon") {
                    ext_used.push("VRMC_materials_mtoon");
                }
            }
            if !exts.is_empty() {
                mat["extensions"] = Value::Object(exts);
            }
            let mut wc = serde_json::Map::new();
            if m.render_order != 0 {
                wc.insert("renderOrder".into(), json!(m.render_order));
            }
            if m.over_hair > 0.0 {
                wc.insert("overHair".into(), json!(m.over_hair.clamp(0.0, 1.0)));
            }
            if let Some(hs) = color3(&m.hair_shine, "hair_shine", name)? {
                wc.insert(
                    "hairShine".into(),
                    json!([hs[0], hs[1], hs[2], m.hair_shine_power.unwrap_or(18.0)]),
                );
            }
            if let Some(o) = &m.outline
                && o.fade > 0.0
            {
                wc.insert("outlineFade".into(), json!(o.fade.clamp(0.0, 0.99)));
            }
            if m.cast_hair_shadow {
                wc.insert("castHairShadow".into(), json!(true));
            }
            if let Some(s) = &m.receive_hair_shadow {
                let mut hc = parse_color(s).ok_or_else(|| {
                    Error::new(format!(
                        "재질 {name}: receive_hair_shadow 색은 \"#rrggbb\" 또는 \"#rrggbbaa\" ({s})"
                    ))
                })?;
                if s.len() == 7 {
                    hc[3] = 0.36;
                }
                wc.insert("hairShadowColor".into(), json!(hc));
            }
            if m.face_sdf {
                wc.insert("faceSdf".into(), json!(true));
            }
            if !wc.is_empty() {
                mat["extras"] = json!({ "worldcanvas": Value::Object(wc) });
            }
            materials.push(mat);
        }
        debug_assert_eq!(materials.len(), self.mat_index.len());

        let morphs = self.morphs(src);
        let mut primitives = Vec::new();
        for (mi, p) in self.prims.iter().enumerate() {
            if p.idx.is_empty() {
                continue;
            }
            let (lo, hi) = p.pos.iter().fold(
                (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
                |(lo, hi), &q| (lo.min(q), hi.max(q)),
            );
            let flat3 = |vs: &[Vec3]| vs.iter().flat_map(|q| q.to_array()).collect::<Vec<_>>();
            let pos = bin.accessor(
                &flat3(&p.pos),
                "VEC3",
                Some(34962),
                Some((lo.to_array().to_vec(), hi.to_array().to_vec())),
            );
            let nrm = bin.accessor(&flat3(&p.normal), "VEC3", Some(34962), None);
            let uv = bin.accessor(
                &p.uv.iter().flat_map(|q| q.to_array()).collect::<Vec<_>>(),
                "VEC2",
                Some(34962),
                None,
            );
            let idx = bin.accessor_u32(&p.idx);
            let mut attrs = json!({ "POSITION": pos, "NORMAL": nrm, "TEXCOORD_0": uv });
            if p.colors.iter().any(|&c| c != [1.0; 4]) {
                let cols: Vec<f32> = p.colors.iter().flatten().copied().collect();
                attrs["COLOR_0"] = json!(bin.accessor(&cols, "VEC4", Some(34962), None));
            }
            if skinned {
                let joints: Vec<u16> = p.joints.iter().flatten().copied().collect();
                let weights: Vec<f32> = p.weights.iter().flatten().copied().collect();
                attrs["JOINTS_0"] = json!(bin.accessor_u16x4(&joints));
                attrs["WEIGHTS_0"] = json!(bin.accessor(&weights, "VEC4", Some(34962), None));
            }
            let mut prim = json!({ "attributes": attrs, "indices": idx, "material": mi });
            // 부품 정점 범위 — 뷰어 주석이 클릭한 곳의 부품 이름을 찾는다.
            let parts: Vec<Value> = self
                .placed
                .iter()
                .filter(|pl| pl.prim == mi && !pl.geo.v.is_empty())
                .map(|pl| {
                    json!({
                        "name": pl.display,
                        "start": pl.start,
                        "count": pl.geo.v.len(),
                        "bone": pl.bone_name,
                    })
                })
                .collect();
            if !parts.is_empty() {
                prim["extras"] = json!({ "worldcanvas": { "parts": parts } });
            }
            if !morphs.is_empty() {
                let targets: Vec<Value> = morphs
                    .iter()
                    .map(|per_prim| {
                        let (dp, dn) = &per_prim[mi];
                        let (lo, hi) = dp.iter().fold(
                            (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
                            |(lo, hi), &q| (lo.min(q), hi.max(q)),
                        );
                        let pa = bin.accessor(
                            &flat3(dp),
                            "VEC3",
                            None,
                            Some((lo.to_array().to_vec(), hi.to_array().to_vec())),
                        );
                        let na = bin.accessor(&flat3(dn), "VEC3", None, None);
                        json!({ "POSITION": pa, "NORMAL": na })
                    })
                    .collect();
                prim["targets"] = json!(targets);
            }
            primitives.push(prim);
        }

        // 노드: 0 = 메시, 1.. = 뼈.
        let mut mesh = json!({ "name": "model", "primitives": primitives });
        let expr_names: Vec<&str> = src.expressions.iter().map(|e| e.name.as_str()).collect();
        if !expr_names.is_empty() {
            mesh["weights"] = json!(vec![0.0f32; expr_names.len()]);
            mesh["extras"] = json!({ "targetNames": expr_names });
        }
        let mut nodes = vec![json!({ "name": "mesh", "mesh": 0 })];
        let heads: Vec<Vec3> = src.bones.iter().map(|b| v(b.head)).collect();
        let parent_of = |i: usize| src.bones[i].parent.as_ref().map(|p| self.bone_index[p]);
        let rest_local = |i: usize| heads[i] - parent_of(i).map_or(Vec3::ZERO, |p| heads[p]);
        for (i, b) in src.bones.iter().enumerate() {
            let children: Vec<usize> = (0..src.bones.len())
                .filter(|&c| parent_of(c) == Some(i))
                .map(|c| c + 1)
                .collect();
            let mut n = json!({ "name": b.name, "translation": rest_local(i).to_array() });
            if !children.is_empty() {
                n["children"] = json!(children);
            }
            nodes.push(n);
        }
        let mut scene_nodes = vec![0];
        let mut skins = Vec::new();
        if skinned {
            nodes[0]["skin"] = json!(0);
            scene_nodes.extend(
                (0..src.bones.len())
                    .filter(|&i| parent_of(i).is_none())
                    .map(|i| i + 1),
            );
            let ibm: Vec<f32> = heads
                .iter()
                .flat_map(|h| Mat4::from_translation(-*h).to_cols_array())
                .collect();
            let ibm_acc = bin.accessor(&ibm, "MAT4", None, None);
            skins.push(json!({
                "joints": (1..=src.bones.len()).collect::<Vec<_>>(),
                "inverseBindMatrices": ibm_acc,
            }));
        }

        // 이름 붙은 소켓 점 — 메쉬 없는 빈 노드로 남긴다.
        for p in &src.points {
            let (local_pos, parent_node) = if let Some(bname) = &p.bone {
                let &bi = self.bone_index.get(bname).ok_or_else(|| {
                    Error::new(format!("소켓 점 {}: 없는 뼈 {bname}", p.name))
                })?;
                (v(p.at) - heads[bi], Some(bi + 1))
            } else {
                (v(p.at), None)
            };
            let mut n = json!({
                "name": p.name,
                "translation": local_pos.to_array(),
            });
            if p.facing.is_some() || p.up.is_some() {
                let z = p.facing.map_or(Vec3::Z, v).normalize_or(Vec3::Z);
                let up_hint = p.up.map_or(Vec3::Y, v).normalize_or(Vec3::Y);
                let up_hint = if z.dot(up_hint).abs() > 0.999 {
                    Vec3::X
                } else {
                    up_hint
                };
                let x = up_hint.cross(z).normalize_or(Vec3::X);
                let y = z.cross(x).normalize_or(Vec3::Y);
                let q = Quat::from_mat3(&Mat3::from_cols(x, y, z));
                n["rotation"] = json!([q.x, q.y, q.z, q.w]);
            }
            let idx = nodes.len();
            nodes.push(n);
            if let Some(pnode) = parent_node {
                let arr = nodes[pnode]
                    .as_object_mut()
                    .unwrap()
                    .entry("children")
                    .or_insert_with(|| json!([]));
                arr.as_array_mut().unwrap().push(json!(idx));
            } else {
                scene_nodes.push(idx);
            }
        }

        let mut animations = Vec::new();
        for a in &src.animations {
            let mut channels = Vec::new();
            let mut samplers_a = Vec::new();
            let mut add = |bin: &mut Bin,
                           node: usize,
                           path: &str,
                           times: Vec<f32>,
                           vals: Vec<f32>,
                           ty: &str|
             -> Result<()> {
                if times.windows(2).any(|w| w[1] <= w[0]) {
                    return Err(Error::new(format!(
                        "애니메이션 {} / {path}: 시각은 점점 커져야 함",
                        a.name
                    )));
                }
                let (tmin, tmax) = (times[0], times[times.len() - 1]);
                let input = bin.accessor(&times, "SCALAR", None, Some((vec![tmin], vec![tmax])));
                let output = bin.accessor(&vals, ty, None, None);
                samplers_a
                    .push(json!({ "input": input, "output": output, "interpolation": "LINEAR" }));
                channels.push(json!({
                    "sampler": samplers_a.len() - 1,
                    "target": { "node": node, "path": path },
                }));
                Ok(())
            };
            // 표정 트랙 — 모든 표정 가중치를 시각 합집합에서 한 채널로.
            let expr_tracks: Vec<(usize, &Vec<(f32, f32)>)> = a
                .tracks
                .iter()
                .filter_map(|t| t.expression.as_ref().map(|e| (e, &t.weight)))
                .map(|(e, w)| {
                    expr_names
                        .iter()
                        .position(|n| n == e)
                        .map(|i| (i, w))
                        .ok_or_else(|| Error::new(format!("애니메이션 {}: 없는 표정 {e}", a.name)))
                })
                .collect::<Result<_>>()?;
            if !expr_tracks.is_empty() {
                let mut times: Vec<f32> = expr_tracks
                    .iter()
                    .flat_map(|(_, w)| w.iter().map(|k| k.0))
                    .collect();
                times.sort_by(f32::total_cmp);
                times.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
                let sample = |keys: &[(f32, f32)], t: f32| -> f32 {
                    if keys.is_empty() {
                        return 0.0;
                    }
                    let k = keys.partition_point(|x| x.0 <= t);
                    if k == 0 {
                        return keys[0].1;
                    }
                    if k >= keys.len() {
                        return keys[keys.len() - 1].1;
                    }
                    let (a, b) = (keys[k - 1], keys[k]);
                    a.1 + (b.1 - a.1) * (t - a.0) / (b.0 - a.0).max(1e-6)
                };
                let mut vals = Vec::new();
                for &t in &times {
                    for i in 0..expr_names.len() {
                        let w = expr_tracks
                            .iter()
                            .filter(|(e, _)| *e == i)
                            .map(|(_, keys)| sample(keys, t))
                            .sum::<f32>();
                        vals.push(w.clamp(0.0, 1.0));
                    }
                }
                add(&mut bin, 0, "weights", times, vals, "SCALAR")?;
            }
            for t in &a.tracks {
                let Some(bone) = &t.bone else {
                    if t.expression.is_none() {
                        return Err(Error::new(format!(
                            "애니메이션 {}: 트랙마다 bone 또는 expression 을 적는다",
                            a.name
                        )));
                    }
                    continue;
                };
                let bi = *self
                    .bone_index
                    .get(bone)
                    .ok_or_else(|| Error::new(format!("애니메이션 {}: 없는 뼈 {bone}", a.name)))?;
                let rest = rest_local(bi);
                if !t.rotate.is_empty() {
                    add(
                        &mut bin,
                        bi + 1,
                        "rotation",
                        t.rotate.iter().map(|k| k.0).collect(),
                        t.rotate
                            .iter()
                            .flat_map(|&(_, e)| euler(e).to_array())
                            .collect(),
                        "VEC4",
                    )?;
                }
                if !t.translate.is_empty() {
                    add(
                        &mut bin,
                        bi + 1,
                        "translation",
                        t.translate.iter().map(|k| k.0).collect(),
                        t.translate
                            .iter()
                            .flat_map(|&(_, d)| (rest + v(d)).to_array())
                            .collect(),
                        "VEC3",
                    )?;
                }
                if !t.scale.is_empty() {
                    add(
                        &mut bin,
                        bi + 1,
                        "scale",
                        t.scale.iter().map(|k| k.0).collect(),
                        t.scale.iter().flat_map(|&(_, d)| v(d).to_array()).collect(),
                        "VEC3",
                    )?;
                }
            }
            if !channels.is_empty() {
                animations
                    .push(json!({ "name": a.name, "channels": channels, "samplers": samplers_a }));
            }
        }

        let springs = self.springs_ext(src)?;
        if springs.is_some() {
            ext_used.push("VRMC_springBone");
        }
        let triangles = self.prims.iter().map(|p| p.idx.len() / 3).sum();
        let mut root = json!({
            "asset": { "version": "2.0", "generator": "worldcanvas model" },
            "scene": 0,
            "scenes": [{ "nodes": scene_nodes }],
            "nodes": nodes,
            "meshes": [mesh],
            "materials": materials,
            "accessors": bin.accessors,
            "bufferViews": bin.views,
            "buffers": [{ "byteLength": bin.data.len() }],
        });
        if !images.is_empty() {
            root["images"] = json!(images);
            root["textures"] = json!(textures);
            root["samplers"] = json!(samplers);
        }
        if !ext_used.is_empty() {
            root["extensionsUsed"] = json!(ext_used);
        }
        if !skins.is_empty() {
            root["skins"] = json!(skins);
        }
        if !animations.is_empty() {
            root["animations"] = json!(animations);
        }
        if let Some(sp) = springs {
            root["extensions"] = json!({ "VRMC_springBone": sp });
        }
        // 뷰어가 모프 타깃을 "표정" 으로 보여 주도록 이름을 남긴다.
        if !expr_names.is_empty() {
            root["extras"] = json!({ "worldcanvas": { "expressions": expr_names } });
        }
        Ok(Built {
            glb: glb(&root, &bin.data),
            triangles,
            bones: src.bones.len(),
            animations: animations.len(),
            expressions: expr_names.len(),
        })
    }
}

/// 정점 가중치 — 단단히(후보 없음)면 자기 뼈 1, 부드럽게면 후보 뼈 선분 거리의 4제곱 역수로 상위 4개.
fn skin_weights(
    p: Vec3,
    bone: Option<usize>,
    candidates: &[usize],
    segments: &[(Vec3, Vec3)],
) -> ([u16; 4], [f32; 4]) {
    let Some(b) = bone else {
        return ([0; 4], [1.0, 0.0, 0.0, 0.0]);
    };
    if candidates.len() < 2 {
        return ([b as u16, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]);
    }
    let mut ws: Vec<(f32, usize)> = candidates
        .iter()
        .map(|&c| {
            let (a, t) = segments[c];
            let d = seg_dist(p, a, t).max(1e-4);
            (1.0 / (d * d * d * d), c)
        })
        .collect();
    ws.sort_by(|a, b| b.0.total_cmp(&a.0));
    ws.truncate(4);
    let sum: f32 = ws.iter().map(|w| w.0).sum();
    let mut j = [0u16; 4];
    let mut w = [0f32; 4];
    for (k, (wt, c)) in ws.into_iter().enumerate() {
        j[k] = c as u16;
        w[k] = wt / sum;
    }
    (j, w)
}

/// glTF 바이너리 버퍼 + bufferView/accessor 목록.
#[derive(Debug, Default)]
struct Bin {
    data: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Bin {
    fn view(&mut self, bytes: &[u8], target: Option<u32>) -> usize {
        while !self.data.len().is_multiple_of(4) {
            self.data.push(0);
        }
        let mut view =
            json!({ "buffer": 0, "byteOffset": self.data.len(), "byteLength": bytes.len() });
        if let Some(t) = target {
            view["target"] = json!(t);
        }
        self.data.extend_from_slice(bytes);
        self.views.push(view);
        self.views.len() - 1
    }

    fn components(ty: &str) -> usize {
        match ty {
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            "MAT4" => 16,
            _ => 1,
        }
    }

    fn accessor(
        &mut self,
        vals: &[f32],
        ty: &str,
        target: Option<u32>,
        minmax: Option<(Vec<f32>, Vec<f32>)>,
    ) -> usize {
        let bytes: Vec<u8> = vals.iter().flat_map(|x| x.to_le_bytes()).collect();
        let view = self.view(&bytes, target);
        let mut a = json!({
            "bufferView": view, "componentType": 5126,
            "count": vals.len() / Self::components(ty), "type": ty,
        });
        if let Some((lo, hi)) = minmax {
            a["min"] = json!(lo);
            a["max"] = json!(hi);
        }
        self.accessors.push(a);
        self.accessors.len() - 1
    }

    fn accessor_u32(&mut self, idx: &[u32]) -> usize {
        let bytes: Vec<u8> = idx.iter().flat_map(|x| x.to_le_bytes()).collect();
        let view = self.view(&bytes, Some(34963));
        self.accessors.push(json!({
            "bufferView": view, "componentType": 5125, "count": idx.len(), "type": "SCALAR",
        }));
        self.accessors.len() - 1
    }

    fn accessor_u16x4(&mut self, vals: &[u16]) -> usize {
        let bytes: Vec<u8> = vals.iter().flat_map(|x| x.to_le_bytes()).collect();
        let view = self.view(&bytes, Some(34962));
        self.accessors.push(json!({
            "bufferView": view, "componentType": 5123, "count": vals.len() / 4, "type": "VEC4",
        }));
        self.accessors.len() - 1
    }
}

/// GLB 컨테이너: 머리 12바이트 + JSON 조각(공백 채움) + BIN 조각(0 채움).
fn glb(root: &Value, bin: &[u8]) -> Vec<u8> {
    let mut js = root.to_string().into_bytes();
    while !js.len().is_multiple_of(4) {
        js.push(b' ');
    }
    let mut data = bin.to_vec();
    while !data.len().is_multiple_of(4) {
        data.push(0);
    }
    let total = 12 + 8 + js.len() + 8 + data.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(js.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&js);
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&data);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r##"
Model(
    materials: { "skin": (color: "#e8b48a"), "cloth": (color: "#3a5f9e") },
    bones: [
        (name: "root", head: (0, 0, 0)),
        (name: "head", parent: "root", head: (0, 1.2, 0)),
    ],
    parts: [
        (name: "body", shape: Box(size: (0.6, 1.0, 0.4)), at: (0, 0.6, 0), material: "cloth", bone: "root"),
        (name: "head", shape: Sphere(radius: 0.3), at: (0, 1.5, 0), material: "skin", bone: "head"),
        (shape: Capsule(radius: 0.1, height: 0.6), at: (0.4, 0.7, 0), material: "skin", bone: "root"),
        (shape: Cone(radius: 0.2, height: 0.3), at: (0, 1.9, 0), material: "cloth", bone: "head"),
        (shape: Cylinder(radius: 0.1, height: 0.2, segments: 8), material: "cloth", bone: "root"),
        (shape: Mesh(vertices: [(0,0,0), (1,0,0), (0,1,0)], faces: [[0, 1, 2]]), material: "skin", bone: "root"),
    ],
    animations: [
        (name: "nod", tracks: [
            (bone: "head", rotate: [(0.0, (0, 0, 0)), (0.5, (20, 0, 0)), (1.0, (0, 0, 0))]),
        ]),
    ],
)
"##;

    fn json_of(glb: &[u8]) -> Value {
        let len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        serde_json::from_slice(&glb[20..20 + len]).unwrap()
    }

    #[test]
    fn builds_sample() {
        let b = build(SAMPLE).unwrap();
        assert_eq!(&b.glb[0..4], b"glTF");
        assert_eq!(b.bones, 2);
        assert_eq!(b.animations, 1);
        assert!(b.triangles > 100);
        let len = u32::from_le_bytes(b.glb[8..12].try_into().unwrap()) as usize;
        assert_eq!(len, b.glb.len());
    }

    #[test]
    fn reports_line_and_names() {
        let e =
            build("Model(\n  parts: [\n    (shape: Box(size: (1,1,1)), materal: \"x\"),\n  ],\n)")
                .unwrap_err();
        assert_eq!(e.line, Some(3), "{e}");
        let e =
            build(r#"Model(parts: [(shape: Box(size: (1,1,1)), material: "nope")])"#).unwrap_err();
        assert!(e.msg.contains("nope"), "{e}");
        let e = build(
            r##"Model(materials: {"a": (color: "#fff")}, parts: [(shape: Box(size: (1,1,1)), material: "a")])"##,
        )
        .unwrap_err();
        assert!(e.msg.contains("#rrggbb"), "{e}");
    }

    #[test]
    fn colors_are_linear() {
        let c = parse_color("#808080").unwrap();
        assert!((c[0] - 0.2158).abs() < 1e-3);
        assert!((parse_color("#ffffff80").unwrap()[3] - 0.502).abs() < 1e-2);
    }

    const CHARACTER: &str = r##"
Model(
    materials: {
        "skin": (color: "#ffe0cc", shade: "#e8a8a0", toony: 0.95, outline: (width: 0.004, color: "#603030")),
        "hair": (color: "#6a4ab0", shade: "#3a2a70", double_sided: true, alpha: Mask(0.5)),
    },
    bones: [
        (name: "hips", head: (0, 0.5, 0)),
        (name: "arm_l", parent: "hips", head: (0.2, 0.9, 0)),
        (name: "hand_l", parent: "arm_l", head: (0.5, 0.9, 0)),
        (name: "arm_r", parent: "hips", head: (-0.2, 0.9, 0)),
        (name: "hand_r", parent: "arm_r", head: (-0.5, 0.9, 0)),
    ],
    parts: [
        (name: "body", shape: Lathe(profile: [(0.0, 0.4), (0.2, 0.45), (0.18, 0.8), (0.1, 1.0), (0.0, 1.0)], steps: 3), material: "skin", bone: "hips"),
        (name: "arm_l", shape: Sweep(path: [(0.2, 0.9, 0), (0.5, 0.9, 0), (0.7, 0.9, 0)], radius: [0.06, 0.05, 0.04]), material: "skin", bone: "arm_l", skin: Smooth, mirror: true),
        (name: "eye_l", shape: Sphere(radius: 0.03), at: (0.05, 1.1, 0.1), material: "hair", bone: "hips", mirror: true),
        (name: "lump", shape: Box(size: (0.1, 0.1, 0.1)), at: (0, 0.2, 0), subdivide: 2, uv: Front, material: "skin", bone: "hips"),
    ],
    expressions: [
        (name: "blink", parts: [(part: "eye_l", scale: (1, 0.1, 1))]),
        (name: "wink", parts: [(part: "eye_l", scale: (1, 0.1, 1), mirror: false)]),
    ],
    animations: [
        (name: "idle", tracks: [
            (expression: "blink", weight: [(0.0, 0.0), (0.1, 1.0), (0.2, 0.0)]),
            (bone: "arm_l", rotate: [(0.0, (0, 0, 0)), (0.5, (0, 0, 30))]),
        ]),
    ],
)
"##;

    #[test]
    fn character_features() {
        let b = build(CHARACTER).unwrap();
        assert_eq!(b.expressions, 2);
        let j = json_of(&b.glb);
        // 툰 재질 → MToon 확장, 외곽선은 월드 두께.
        let skin = &j["materials"][1];
        assert_eq!(skin["name"], "skin");
        let mt = &skin["extensions"]["VRMC_materials_mtoon"];
        assert_eq!(mt["outlineWidthMode"], "worldCoordinates");
        assert_eq!(j["materials"][0]["alphaMode"], "MASK");
        assert_eq!(j["materials"][0]["doubleSided"], true);
        // 모프 타깃 2개, 표정 이름 기록.
        let prims = j["meshes"][0]["primitives"].as_array().unwrap();
        assert!(
            prims
                .iter()
                .all(|p| p["targets"].as_array().unwrap().len() == 2)
        );
        assert_eq!(j["extras"]["worldcanvas"]["expressions"][1], "wink");
        // 표정 애니메이션 = weights 채널.
        let chans = j["animations"][0]["channels"].as_array().unwrap();
        assert!(chans.iter().any(|c| c["target"]["path"] == "weights"));
    }

    #[test]
    fn mirror_swaps_bone_and_smooth_skin_blends() {
        let src = parse(CHARACTER).unwrap();
        let b = Builder::new(&src, Path::new(".")).unwrap();
        // 팔 2개 (거울 복제), 눈 2개.
        assert_eq!(b.placed.iter().filter(|p| p.source == "arm_l").count(), 2);
        let arm_r = b.bone_index["arm_r"] as u16;
        let skin = &b.prims[b.mat_index["skin"]];
        // 오른쪽(x<0) 팔 정점은 arm_r 계열 뼈에 묶인다.
        let right = skin
            .pos
            .iter()
            .zip(&skin.joints)
            .filter(|(p, _)| p.x < -0.3 && p.y > 0.85)
            .collect::<Vec<_>>();
        assert!(!right.is_empty());
        assert!(
            right
                .iter()
                .all(|(_, j)| j.contains(&arm_r) || j.contains(&(b.bone_index["hand_r"] as u16)))
        );
        // 팔꿈치(0.5) 근처는 두 뼈가 반반쯤 — 부드러운 스키닝.
        let elbow = skin
            .pos
            .iter()
            .zip(&skin.weights)
            .filter(|(p, _)| (p.x - 0.5).abs() < 0.02 && p.y > 0.85)
            .map(|(_, w)| w[0])
            .collect::<Vec<_>>();
        assert!(!elbow.is_empty());
        assert!(elbow.iter().all(|&w| w < 0.8), "{elbow:?}");
        // 윙크는 한쪽 눈만 움직인다.
        let m = b.morphs(&src);
        let moved = |e: usize| {
            m[e].iter()
                .flat_map(|(dp, _)| dp.iter())
                .filter(|d| d.length() > 1e-4)
                .count()
        };
        assert!(moved(0) > 0 && moved(1) > 0 && moved(1) < moved(0));
    }

    /// 모든 도형: 삼각형 감기(반시계)가 바깥 법선과 같은 쪽 — 뒤집히면 앞면이 컬링되고 외곽선이 덮는다.
    #[test]
    fn shapes_wind_outward() {
        let shapes = [
            Shape::Box {
                size: (1.0, 2.0, 0.5),
            },
            Shape::Sphere {
                radius: 0.5,
                segments: None,
            },
            Shape::Cylinder {
                radius: 0.3,
                height: 1.0,
                segments: None,
                rings: Some(3),
            },
            Shape::Cone {
                radius: 0.3,
                height: 1.0,
                segments: None,
            },
            Shape::Capsule {
                radius: 0.2,
                height: 1.0,
                segments: None,
                rings: None,
            },
            Shape::Lathe {
                profile: vec![(0.1, 0.0), (0.3, 0.3), (0.2, 0.6), (0.0, 0.7)],
                segments: None,
                steps: Some(3),
            },
            Shape::Sweep {
                path: vec![(0.0, 0.0, 0.0), (0.2, 0.5, 0.1), (0.0, 1.0, 0.3)],
                radius: vec![0.1, 0.08, 0.05],
                segments: None,
                steps: None,
                flat: Some(0.5),
                twist: 30.0,
                twists: Vec::new(),
                profile: SweepProfile::Round,
                wave: None,
                cap: true,
            },
            Shape::Loft {
                sections: vec![
                    SectionSrc {
                        y: 0.0,
                        width: 0.0,
                        front: 0.0,
                        back: 0.0,
                        shift: 0.0,
                        power: 2.0,
                    },
                    SectionSrc {
                        y: 0.2,
                        width: 0.3,
                        front: 0.2,
                        back: 0.35,
                        shift: 0.0,
                        power: 2.5,
                    },
                    SectionSrc {
                        y: 0.6,
                        width: 0.25,
                        front: 0.25,
                        back: 0.2,
                        shift: 0.05,
                        power: 2.0,
                    },
                    SectionSrc {
                        y: 0.8,
                        width: 0.2,
                        front: 0.1,
                        back: 0.1,
                        shift: 0.0,
                        power: 1.5,
                    },
                ],
                segments: None,
                steps: None,
            },
            Shape::Head {
                width: 0.5,
                height: 0.5,
                depth: 0.48,
                jaw: 0.7,
                chin: 0.4,
                cheek: 0.5,
                back: 1.1,
                segments: None,
            },
            Shape::Torso {
                height: 0.6,
                shoulders: 0.4,
                chest: 0.32,
                waist: 0.24,
                hips: 0.34,
                depth: 0.22,
                bust: 0.6,
                butt: 0.5,
                neck: None,
                neck_length: 0.1,
                slope: 0.6,
                segments: None,
            },
        ];
        for shape in &shapes {
            let g = shape_geo(shape).unwrap();
            for (k, geo) in [g, subdivide(&shape_geo(shape).unwrap())]
                .iter()
                .enumerate()
            {
                let mut bad = 0;
                let mut total = 0;
                for t in geo.i.chunks_exact(3) {
                    let (a, b, c) = (
                        geo.v[t[0] as usize],
                        geo.v[t[1] as usize],
                        geo.v[t[2] as usize],
                    );
                    let f = (b.pos - a.pos).cross(c.pos - a.pos);
                    if f.length() < 1e-9 {
                        continue;
                    }
                    total += 1;
                    if f.dot(a.normal + b.normal + c.normal) < 0.0 {
                        bad += 1;
                    }
                }
                assert!(
                    bad * 50 < total,
                    "{shape:?} (subdiv {k}): {bad}/{total} 뒤집힘"
                );
            }
        }
    }

    const QUALITY: &str = r##"
Model(
    materials: { "a": (color: "#ffffff") },
    bones: [
        (name: "root", head: (0, 0, 0)),
        (name: "tail_l", parent: "root", head: (0.2, 1, 0)),
        (name: "tail_l2", parent: "tail_l", head: (0.3, 0.6, 0)),
        (name: "tail_r", parent: "root", head: (-0.2, 1, 0)),
        (name: "tail_r2", parent: "tail_r", head: (-0.3, 0.6, 0)),
    ],
    parts: [
        (name: "ball", shape: Sphere(radius: 0.5), at: (0, 1, 0), material: "a", bone: "root",
         deform: [(at: (0, 1, 0.5), radius: 0.3, move: (0, 0, 0.2))]),
        (name: "frill", shape: Box(size: (0.1, 0.1, 0.1)), at: (0, 0, 1), material: "a", bone: "root",
         repeat: (count: 8, rotate: (0, 45, 0))),
        (name: "plate", shape: Box(size: (0.2, 0.2, 0.02)), at: (0, 1, 0.6), material: "a", bone: "root", normals: SphereAt((0, 1, 0))),
    ],
    expressions: [
        (name: "puff", deform: [(at: (0.4, 1, 0), radius: 0.2, move: (0.1, 0, 0), parts: ["ball"])]),
    ],
    colliders: [(name: "body", bone: "root", at: (0, 1, 0), radius: 0.5)],
    springs: [(bones: ["tail_l"], gravity: 0.5, colliders: ["body"], mirror: true)],
)
"##;

    #[test]
    fn deform_repeat_normals_and_springs() {
        let src = parse(QUALITY).unwrap();
        let b = Builder::new(&src, Path::new(".")).unwrap();
        let p = &b.prims[0];
        // 변형: 구 앞쪽이 0.2 만큼 튀어나온다.
        let ball = b.placed.iter().find(|pl| pl.source == "ball").unwrap();
        let front = p.pos[ball.start..ball.start + ball.geo.v.len()]
            .iter()
            .map(|q| q.z)
            .fold(f32::MIN, f32::max);
        assert!((front - 0.7).abs() < 0.02, "{front}");
        // 반복: 프릴 8개.
        assert_eq!(b.placed.iter().filter(|pl| pl.source == "frill").count(), 8);
        // 구형 법선: 판 정점 법선이 머리 중심에서 바깥으로.
        let plate = b.placed.iter().find(|pl| pl.source == "plate").unwrap();
        for k in 0..plate.geo.v.len() {
            let i = plate.start + k;
            let want = (p.pos[i] - Vec3::new(0.0, 1.0, 0.0)).normalize();
            assert!(p.normal[i].dot(want) > 0.999);
        }
        // 표정 변형: 대칭으로 양쪽 볼이 움직인다.
        let m = b.morphs(&src);
        let (dp, _) = &m[0][0];
        assert!(dp.iter().any(|d| d.x > 0.02) && dp.iter().any(|d| d.x < -0.02));
        // 스프링: 거울 포함 사슬 2개, 충돌체 1개.
        let j = json_of(&build(QUALITY).unwrap().glb);
        let sb = &j["extensions"]["VRMC_springBone"];
        assert_eq!(sb["springs"].as_array().unwrap().len(), 2);
        assert_eq!(sb["springs"][1]["joints"][0]["node"], 4);
        assert_eq!(sb["colliders"].as_array().unwrap().len(), 1);
        assert!(
            j["extensionsUsed"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e == "VRMC_springBone")
        );
    }

    #[test]
    fn head_shell_and_stick() {
        let text = r##"Model(
            materials: { "a": (color: "#ffffff") },
            parts: [
                (name: "head", shape: Head(width: 0.5, height: 0.52, depth: 0.48, jaw: 0.8), at: (0, 1, 0), material: "a"),
                (name: "face", shape: Shell(of: "head", offset: 0.003, facing: (0, 0, 1), min: 0.3), material: "a",
                 uv_box: ((-0.25, 0.74), (0.25, 1.26))),
                (name: "eye", shape: Sphere(radius: 0.03), at: (0.09, 0.95, 0), material: "a",
                 stick: (part: "head", offset: -0.005, align: true), mirror: true),
            ],
        )"##;
        let src = parse(text).unwrap();
        let b = Builder::new(&src, Path::new(".")).unwrap();
        let p = &b.prims[0];
        let range = |name: &str| {
            let pl = b.placed.iter().find(|pl| pl.source == name).unwrap();
            pl.start..pl.start + pl.geo.v.len()
        };
        let head: Vec<Vec3> = p.pos[range("head")].to_vec();
        // 정면 윤곽: 턱 쪽(아래 1/4)이 볼 높이보다 확실히 좁다 — 공이 아니다.
        let width_at = |y: f32| {
            head.iter()
                .filter(|q| (q.y - y).abs() < 0.02)
                .map(|q| q.x.abs())
                .fold(0.0, f32::max)
        };
        assert!(
            width_at(0.83) < width_at(1.0) * 0.72,
            "{} {}",
            width_at(0.83),
            width_at(1.0)
        );
        // 껍질: 앞을 보는 면만, 머리 표면에서 3mm 앞 — UV 는 지정 범위 안.
        let face = &p.pos[range("face")];
        assert!(face.iter().all(|q| q.z > 0.0));
        assert!(
            p.uv[range("face")]
                .iter()
                .all(|u| (0.0..=1.0).contains(&u.x) && (0.0..=1.0).contains(&u.y))
        );
        // 표면 부착: 눈 중심이 (0.09, 0.95) 정면의 머리 표면 근처.
        let eye = b
            .placed
            .iter()
            .find(|pl| pl.source == "eye" && !pl.mirrored)
            .unwrap();
        let c = eye.m.transform_point3(Vec3::ZERO);
        let surf = head
            .iter()
            .filter(|q| (q.x - 0.09).abs() < 0.02 && (q.y - 0.95).abs() < 0.02)
            .map(|q| q.z)
            .fold(f32::MIN, f32::max);
        assert!((c.z - surf).abs() < 0.015, "{} vs {surf}", c.z);
        // 정면에 표면이 없으면 오류.
        let bad = text.replace("at: (0.09, 0.95, 0)", "at: (0.9, 0.95, 0)");
        assert!(build(&bad).unwrap_err().msg.contains("표면이 없음"));
    }

    #[test]
    fn torso_has_waist_and_bust() {
        let g = shape_geo(&Shape::Torso {
            height: 0.6,
            shoulders: 0.42,
            chest: 0.32,
            waist: 0.24,
            hips: 0.34,
            depth: 0.22,
            bust: 0.8,
            butt: 0.5,
            neck: None,
            neck_length: 0.1,
            slope: 0.5,
            segments: None,
        })
        .unwrap();
        let at = |y: f32, f: &dyn Fn(&Vtx) -> f32| {
            g.v.iter()
                .filter(|v| (v.pos.y - y).abs() < 0.012)
                .map(f)
                .fold(0.0, f32::max)
        };
        let width = |y: f32| at(y, &|v| v.pos.x.abs());
        // 허리(0.27)가 엉덩이(0.12)·가슴(0.42)보다 좁고, 어깨(0.54)가 가장 넓다.
        assert!(width(0.27) < width(0.12) * 0.85 && width(0.27) < width(0.42) * 0.85);
        assert!(width(0.54) > width(0.42));
        // 가슴 앞이 허리 앞보다 튀어나온다.
        assert!(at(0.42, &|v| v.pos.z) > at(0.27, &|v| v.pos.z) * 1.3);
        // 목: 몸통 위로 이어 올라가고(0.68), 목 폭은 어깨보다 훨씬 좁다. 승모근은 그 사이.
        assert!(g.v.iter().any(|v| v.pos.y > 0.69));
        assert!(
            width(0.66) < width(0.54) * 0.4,
            "{} {}",
            width(0.66),
            width(0.54)
        );
        let trap = width(0.573);
        assert!(trap < width(0.54) && trap > width(0.66), "{trap}");
    }

    #[test]
    fn attach_starts_limbs_inside_torso() {
        let text = r##"Model(
            materials: { "a": (color: "#ffffff") },
            parts: [
                (name: "torso", shape: Torso(height: 0.56, shoulders: 0.36, chest: 0.29, waist: 0.21, hips: 0.32, depth: 0.19, neck_length: 0.1),
                 at: (0, 0.79, 0), material: "a"),
                (name: "arm", shape: Sweep(path: [(0.27, 1.04, 0), (0.32, 0.8, 0)], radius: [0.033, 0.025]),
                 attach: (part: "torso", socket: Shoulder, radius: 0.044), material: "a", mirror: true),
                (name: "leg", shape: Sweep(path: [(0.095, 0.46, 0), (0.1, 0.08, 0)], radius: [0.045, 0.03]),
                 attach: (part: "torso", socket: Hip, radius: 0.07), material: "a", mirror: true),
            ],
        )"##;
        let src = parse(text).unwrap();
        let b = Builder::new(&src, Path::new(".")).unwrap();
        let p = &b.prims[0];
        let range = |name: &str, mirrored: bool| {
            let pl = b
                .placed
                .iter()
                .find(|pl| pl.source == name && pl.mirrored == mirrored)
                .unwrap();
            &p.pos[pl.start..pl.start + pl.geo.v.len()]
        };
        // 어깨선 = 0.79 + 0.56 × (0.9 − 0.025) = 1.28. 팔 꼭대기는 그보다 조금만 높다 (혹이 없다).
        let top = range("arm", false)
            .iter()
            .map(|q| q.y)
            .fold(f32::MIN, f32::max);
        assert!(top > 1.27 && top < 1.31, "{top}");
        // 팔 시작은 몸통 안쪽 (어깨 반폭 0.18 보다 안).
        let inner = range("arm", false)
            .iter()
            .map(|q| q.x)
            .fold(f32::MAX, f32::min);
        assert!(inner < 0.12, "{inner}");
        // 거울 복제본은 반대쪽.
        assert!(range("arm", true).iter().all(|q| q.x < 0.0));
        // 다리 위쪽은 골반 안 (엉덩이 반폭 0.16 안, 가랑이 위).
        let leg_top = range("leg", false)
            .iter()
            .map(|q| q.y)
            .fold(f32::MIN, f32::max);
        assert!(leg_top > 0.85 && leg_top < 1.0, "{leg_top}");
        // 앵커: 어깨 관절 = 삼각근 점.
        let a = anchors(text).unwrap();
        let sh = a.iter().find(|(n, _)| n == "torso.shoulder_l").unwrap().1;
        assert!(
            (sh[0] - 0.17).abs() < 0.02 && (sh[1] - 1.24).abs() < 0.03,
            "{sh:?}"
        );
        assert!(
            a.iter()
                .any(|(n, p)| n == "torso.neck_top" && (p[1] - 1.45).abs() < 1e-4)
        );
        // 대상이 Torso 가 아니면 오류.
        let bad = text.replace("(name: \"torso\", shape: Torso(height: 0.56, shoulders: 0.36, chest: 0.29, waist: 0.21, hips: 0.32, depth: 0.19, neck_length: 0.1)",
                               "(name: \"torso\", shape: Sphere(radius: 0.3)");
        assert!(build(&bad).unwrap_err().msg.contains("Torso"));
    }

    #[test]
    fn eye_material_region_shell_and_pivot() {
        let text = r##"Model(
            materials: {
                "skin": (color: "#ffe0d0"),
                "eye": (color: "#ffffff", unlit: true, alpha: Mask(0.4), double_sided: true, eye: (iris: "#5a3ac8", size: 64)),
            },
            parts: [
                (name: "head", shape: Head(width: 0.5, height: 0.52, depth: 0.48), at: (0, 1, 0), material: "skin"),
                (name: "eye_l", shape: Shell(of: "head", offset: 0.004, facing: (0, 0, 1), min: 0.2, region: ((0.02, 0.88), (0.16, 1.02))),
                 uv_box: ((0.02, 0.88), (0.16, 1.02)), material: "eye", mirror: true),
            ],
            expressions: [
                (name: "blink", parts: [(part: "eye_l", pivot: (0.09, 0.93, 0), scale: (1, 0, 1))]),
            ],
        )"##;
        let j = json_of(&build(text).unwrap().glb);
        // 눈 재질이 그림을 만들어 붙였다.
        assert_eq!(j["images"].as_array().unwrap().len(), 1);
        let src = parse(text).unwrap();
        let b = Builder::new(&src, Path::new(".")).unwrap();
        let pl = b
            .placed
            .iter()
            .find(|pl| pl.source == "eye_l" && !pl.mirrored)
            .unwrap();
        let p = &b.prims[b.mat_index["eye"]];
        let pos = &p.pos[pl.start..pl.start + pl.geo.v.len()];
        // 영역 근처만 (삼각형 하나 크기 여유).
        assert!(
            pos.iter()
                .all(|q| q.x > -0.05 && q.x < 0.23 && q.y > 0.8 && q.y < 1.1),
            "{pos:?}"
        );
        // 깜빡임: 기준점 높이로 모두 모인다.
        let m = b.morphs(&src);
        let (dp, _) = &m[0][b.mat_index["eye"]];
        for (k, q) in pos.iter().enumerate() {
            let moved = *q + dp[pl.start + k];
            assert!((moved.y - 0.93).abs() < 1e-4, "{moved}");
        }
    }

    #[test]
    fn hidden_part_shows_only_in_expression() {
        let text = r##"Model(
            materials: {
                "skin": (color: "#ffe0d0"),
                "m1": (color: "#ffffff", unlit: true, alpha: Mask(0.4), double_sided: true, mouth: (kind: Line, size: 32)),
                "m2": (color: "#ffffff", unlit: true, alpha: Mask(0.4), double_sided: true, mouth: (kind: Shout, size: 32)),
            },
            parts: [
                (name: "head", shape: Head(width: 0.5, height: 0.52, depth: 0.48), at: (0, 1, 0), material: "skin"),
                (name: "mouth", shape: Shell(of: "head", offset: 0.004, facing: (0, 0, 1), min: 0.2, region: ((-0.05, 0.84), (0.05, 0.9))),
                 uv_box: ((-0.05, 0.84), (0.05, 0.9)), material: "m1"),
                (name: "mouth_a", shape: Shell(of: "head", offset: 0.004, facing: (0, 0, 1), min: 0.2, region: ((-0.05, 0.82), (0.05, 0.9))),
                 uv_box: ((-0.05, 0.82), (0.05, 0.9)), material: "m2", hidden: true, pivot: (0, 0.86, 0.2)),
            ],
            expressions: [
                (name: "a", parts: [(part: "mouth", pivot: (0, 0.87, 0), at: (0, 0, -0.03), scale: (1, 0, 1)), (part: "mouth_a", show: true)]),
            ],
        )"##;
        let j = json_of(&build(text).unwrap().glb);
        assert_eq!(j["images"].as_array().unwrap().len(), 2);
        let src = parse(text).unwrap();
        let b = Builder::new(&src, Path::new(".")).unwrap();
        let pl = b.placed.iter().find(|pl| pl.source == "mouth_a").unwrap();
        let p = &b.prims[b.mat_index["m2"]];
        let n = pl.geo.v.len();
        // 평소: 모든 정점이 한 점 (보이지 않음), 머리 속.
        let first = p.pos[pl.start];
        assert!(p.pos[pl.start..pl.start + n].iter().all(|q| *q == first));
        assert!((first.z - 0.17).abs() < 1e-4);
        // 표정 a: 펼친 위치로.
        let m = b.morphs(&src);
        let (dp, _) = &m[0][b.mat_index["m2"]];
        let full = pl.full.as_ref().unwrap();
        for k in 0..n {
            let got = p.pos[pl.start + k] + dp[pl.start + k];
            assert!((got - full[k]).length() < 1e-5);
        }
        assert!(build(&text.replace("kind: Line", "kind: Line, line: \"#q\"")).is_err());
    }

    #[test]
    fn subdivision_smooths_box() {
        let g = shape_geo(&Shape::Box {
            size: (1.0, 1.0, 1.0),
        })
        .unwrap();
        let s = subdivide(&g);
        assert_eq!(s.i.len(), g.i.len() * 4);
        // 모서리가 안쪽으로 당겨진다.
        let max = s.v.iter().map(|v| v.pos.length()).fold(0.0, f32::max);
        assert!(max < 0.866 - 0.05, "{max}");
    }

    #[test]
    fn sweep_and_lathe_validate() {
        assert!(build(r##"Model(materials: {"a": (color: "#ffffff")}, parts: [(shape: Sweep(path: [(0,0,0)], radius: [0.1]), material: "a")])"##).is_err());
        assert!(build(r##"Model(materials: {"a": (color: "#ffffff")}, parts: [(shape: Sweep(path: [(0,0,0), (0,1,0)], radius: [0.1, 0.2, 0.3]), material: "a")])"##).is_err());
        assert!(build(r##"Model(materials: {"a": (color: "#ffffff")}, parts: [(shape: Sweep(path: [(0,0,0), (0,1,0), (0.5,1.5,0)], radius: [0.1, 0.05, 0.0]), material: "a")])"##).is_ok());
    }

    #[test]
    fn texture_from_png_and_canvas() {
        let dir = std::env::temp_dir().join(format!("wc-tex-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut img = crate::export::Rgba8::new(2, 2);
        img.put(0, 0, [255, 0, 0, 255]);
        std::fs::write(dir.join("t.png"), crate::export::encode_png(&img).unwrap()).unwrap();
        std::fs::write(
            dir.join("f.canvas"),
            "canvas 1\ncell 4 4\npalette\n  a #ff0000\nend\nframe face\n  rect 0 0 4 4 a\nend\n",
        )
        .unwrap();
        let text = r##"Model(
            materials: { "a": (color: "#ffffff", texture: "t.png"), "b": (color: "#ffffff", texture: "f.canvas#face") },
            parts: [
                (shape: Box(size: (1,1,1)), material: "a"),
                (shape: Sphere(radius: 0.5), at: (2, 0, 0), material: "b", uv: Front),
            ],
        )"##;
        let b = build_at(text, &dir).unwrap();
        let j = json_of(&b.glb);
        assert_eq!(j["images"].as_array().unwrap().len(), 2);
        // .canvas 텍스처는 도트라 Nearest 샘플러.
        let tex_b = &j["textures"][1];
        let samp = &j["samplers"][tex_b["sampler"].as_u64().unwrap() as usize];
        assert_eq!(samp["magFilter"], 9728);
        assert_eq!(dependencies(text, &dir).len(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn screen_outline_render_order_over_hair_shine_and_gradient() {
        let text = r##"Model(
            materials: {
                "hair": (color: "#8c566c", shade: "#5c3448", hair_shine: "#d09ab2", hair_shine_power: 20.0,
                         outline: (width: 0.0022, color: "#341c2a", screen: true, fade: 0.52)),
                "brow": (color: "#522e3e", unlit: true, alpha: Blend, render_order: 5, over_hair: 0.45),
                "eye":  (color: "#ffffff", unlit: true, alpha: Blend, render_order: 3, double_sided: true,
                         eye: (iris: "#744e88", lash_tip: "#8c566c", crease: 0.7, detail: 1.0, size: 64)),
            },
            parts: [
                (name: "strand", shape: Sweep(path: [(0, 1.2, 0), (0, 1.0, 0.1)], radius: [0.04, 0.01]),
                 gradient: (from: "#ffffff", to: "#ffccd8"), material: "hair"),
                (name: "brow", shape: Box(size: (0.04, 0.01, 0.01)), at: (0.05, 1.08, 0.12), material: "brow"),
                (name: "eye", shape: Box(size: (0.06, 0.08, 0.01)), at: (0.05, 1.02, 0.12), material: "eye"),
            ],
        )"##;
        let j = json_of(&build(text).unwrap().glb);
        let mats = j["materials"].as_array().unwrap();
        let find = |n: &str| mats.iter().find(|m| m["name"] == n).unwrap();
        let hair = find("hair");
        assert_eq!(
            hair["extensions"]["VRMC_materials_mtoon"]["outlineWidthMode"],
            "screenCoordinates"
        );
        assert_eq!(
            hair["extras"]["worldcanvas"]["hairShine"][3].as_f64().unwrap(),
            20.0
        );
        assert!((hair["extras"]["worldcanvas"]["outlineFade"].as_f64().unwrap() - 0.52).abs() < 1e-4);
        let brow = find("brow");
        assert_eq!(brow["extras"]["worldcanvas"]["renderOrder"], 5);
        assert!((brow["extras"]["worldcanvas"]["overHair"].as_f64().unwrap() - 0.45).abs() < 1e-4);
        // gradient 부품이 있는 프리미티브에는 COLOR_0 속성이 들어간다.
        let prims = j["meshes"][0]["primitives"].as_array().unwrap();
        assert!(prims.iter().any(|p| p["attributes"].get("COLOR_0").is_some()));
    }

    #[test]
    fn sweep_profiles_twists_hair_shadow_and_face_sdf() {
        let text = r##"Model(
            materials: {
                "face": (color: "#fff0e6", shade: "#edc2ba", face_sdf: true, receive_hair_shadow: "#c8889460"),
                "bang": (color: "#9c647a", shade: "#683c52", cast_hair_shadow: true),
            },
            parts: [
                (name: "head", shape: Sphere(radius: 0.12), uv: Front, material: "face"),
                (name: "b1", shape: Sweep(path: [(0, 0.12, 0.08), (0, 0.06, 0.13), (0, 0.0, 0.12)],
                 radius: [0.02, 0.015, 0.002], flat: 0.25, twists: [0.0, 10.0, 22.0], profile: Diamond), material: "bang"),
                (name: "b2", shape: Sweep(path: [(0.03, 0.12, 0.08), (0.03, 0.0, 0.12)],
                 radius: [0.02, 0.002], flat: 0.25, profile: Crescent), material: "bang"),
                (name: "b3", shape: Sweep(path: [(-0.03, 0.12, 0.08), (-0.03, 0.0, 0.12)],
                 radius: [0.02, 0.002], flat: 0.25, profile: Ribbon, wave: (0.4, 8.0)), material: "bang"),
            ],
        )"##;
        let j = json_of(&build(text).unwrap().glb);
        let mats = j["materials"].as_array().unwrap();
        let find = |n: &str| mats.iter().find(|m| m["name"] == n).unwrap();
        let face = find("face");
        assert_eq!(face["extras"]["worldcanvas"]["faceSdf"], true);
        assert!(face["extras"]["worldcanvas"]["hairShadowColor"].is_array());
        assert!(face["extensions"]["VRMC_materials_mtoon"]["shadeMultiplyTexture"].is_object());
        let bang = find("bang");
        assert_eq!(bang["extras"]["worldcanvas"]["castHairShadow"], true);
        // twists 길이 불일치는 오류.
        assert!(build(r##"Model(materials: {"a": (color: "#ffffff")}, parts: [(shape: Sweep(path: [(0,0,0), (0,1,0)], radius: [0.1], twists: [0, 10, 20]), material: "a")])"##).is_err());
    }

    #[test]
    fn anime_head_has_sloped_mandible_and_outward_winding() {
        let g = shape_geo(&Shape::AnimeHead {
            width: 0.22,
            height: 0.27,
            depth: 0.21,
            jaw: 0.5,
            chin: 0.5,
            cheek: 0.5,
            nose: 0.5,
            eye_depth: 0.5,
            jaw_angle: 0.5,
            segments: Some(32),
            rings: Some(24),
        })
        .unwrap();
        assert!(!g.i.is_empty());
        // 부피가 양수(바깥 감기).
        let vol: f32 = g
            .i
            .chunks_exact(3)
            .map(|t| {
                let (a, b, c) = (
                    g.v[t[0] as usize].pos,
                    g.v[t[1] as usize].pos,
                    g.v[t[2] as usize].pos,
                );
                a.dot(b.cross(c)) / 6.0
            })
            .sum();
        assert!(vol > 0.002, "volume={vol}");
        // 앞 턱 끝(z > 0.04)의 최저점이 뒤통수(z < -0.03)의 최저점보다 확연히 낮아야 사선 하악선이다.
        let min_front = g
            .v
            .iter()
            .filter(|v| v.pos.z > 0.04)
            .map(|v| v.pos.y)
            .fold(f32::MAX, f32::min);
        let min_back = g
            .v
            .iter()
            .filter(|v| v.pos.z < -0.03)
            .map(|v| v.pos.y)
            .fold(f32::MAX, f32::min);
        assert!(
            min_front < min_back - 0.025,
            "front={min_front} back={min_back}"
        );
    }

    #[test]
    fn skirt_has_pleats_hem_profile_and_outward_winding() {
        let g = shape_geo(&Shape::Skirt {
            height: 0.24,
            waist: (0.08, 0.06),
            hem: (0.18, 0.16),
            pleats: 16,
            pleat_depth: 0.014,
            pleat_sharp: 0.65,
            flare: 0.15,
            hem_profile: vec![(0.0, 0.0), (45.0, 0.06), (90.0, 0.0), (270.0, 0.0)],
            thickness: 0.004,
            segments: None,
            rings: Some(8),
        })
        .unwrap();
        assert!(!g.i.is_empty());
        // 닫힌 입체 부피가 양수(바깥 감기).
        let vol: f32 = g
            .i
            .chunks_exact(3)
            .map(|t| {
                let (a, b, c) = (
                    g.v[t[0] as usize].pos,
                    g.v[t[1] as usize].pos,
                    g.v[t[2] as usize].pos,
                );
                a.dot(b.cross(c)) / 6.0
            })
            .sum();
        assert!(vol > 1e-4, "skirt volume={vol}");
        // 45°(+X,+Z) 방향 밑단이 270°(-X) 방향 밑단보다 높아야 함.
        let min_pos_xz = g
            .v
            .iter()
            .filter(|v| v.pos.x > 0.06 && v.pos.z > 0.06)
            .map(|v| v.pos.y)
            .fold(f32::MAX, f32::min);
        let min_neg_x = g
            .v
            .iter()
            .filter(|v| v.pos.x < -0.10)
            .map(|v| v.pos.y)
            .fold(f32::MAX, f32::min);
        assert!(min_pos_xz > min_neg_x + 0.02, "pos={min_pos_xz} neg={min_neg_x}");
    }

    #[test]
    fn uv_rect_maps_part_uvs_into_atlas_subrect_and_deduplicates_texture() {
        let dir = std::env::temp_dir().join(format!("wc-uv-rect-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let img = crate::export::Rgba8::new(4, 4);
        let png = crate::export::encode_png(&img).unwrap();
        std::fs::write(dir.join("atlas.png"), &png).unwrap();

        let ron = r##"Model(
            materials: {
                "a": (color: "#ffffff", texture: "atlas.png"),
                "b": (color: "#ffffff", texture: "atlas.png"),
            },
            parts: [
                (name: "p1", shape: Box(size: (0.2, 0.2, 0.2)), material: "a", uv_rect: ((0.25, 0.5), (0.5, 0.75))),
                (name: "p2", shape: Box(size: (0.2, 0.2, 0.2)), at: (0.4, 0, 0), material: "b", uv_rect: ((0.5, 0.0), (1.0, 0.5))),
            ],
        )"##;
        let built = build_at(ron, &dir).unwrap();
        let j = json_of(&built.glb);
        // 같은 경로의 텍스처는 이미지 버퍼에 한 번만 들어간다.
        assert_eq!(j["images"].as_array().unwrap().len(), 1);
        assert_eq!(j["textures"].as_array().unwrap().len(), 2);
        assert_eq!(j["textures"][0]["source"], 0);
        assert_eq!(j["textures"][1]["source"], 0);
        // p1 UV 버퍼 범위가 (0.25, 0.5)..(0.5, 0.75) 안에 있다.
        let uv_acc_idx = j["meshes"][0]["primitives"][0]["attributes"]["TEXCOORD_0"]
            .as_u64()
            .unwrap() as usize;
        let uv_acc = &j["accessors"][uv_acc_idx];
        let bv_idx = uv_acc["bufferView"].as_u64().unwrap() as usize;
        let bv = &j["bufferViews"][bv_idx];
        let offset = bv["byteOffset"].as_u64().unwrap_or(0) as usize;
        let count = uv_acc["count"].as_u64().unwrap() as usize;
        let json_len = u32::from_le_bytes(built.glb[12..16].try_into().unwrap()) as usize;
        let bin_start = 20 + json_len + 8;
        let mut min_u = f32::MAX;
        let mut max_u = f32::MIN;
        let mut min_v = f32::MAX;
        let mut max_v = f32::MIN;
        for i in 0..count {
            let p = bin_start + offset + i * 8;
            let u = f32::from_le_bytes(built.glb[p..p + 4].try_into().unwrap());
            let v = f32::from_le_bytes(built.glb[p + 4..p + 8].try_into().unwrap());
            min_u = min_u.min(u);
            max_u = max_u.max(u);
            min_v = min_v.min(v);
            max_v = max_v.max(v);
        }
        assert!((min_u - 0.25).abs() < 1e-4 && (max_u - 0.50).abs() < 1e-4, "u: {min_u}..{max_u}");
        assert!((min_v - 0.50).abs() < 1e-4 && (max_v - 0.75).abs() < 1e-4, "v: {min_v}..{max_v}");
    }
}
