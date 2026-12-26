//! 백엔드 중립 렌더 계약.
//!
//! 이 크레이트는 GPU API 를 전혀 알지 못한다. 구현은 `nexus-render-wgpu` 같은
//! 별도 크레이트가 제공한다. 앱은 가능하면 이 트레이트만 보고 작성한다.
//!
//! **이 크레이트는 네트워크 계층(`nexus-protocol` / `nexus-net`)에 절대 의존하지 않는다.**
//! CI 의 `boundary` 잡이 이를 검증한다.

#![forbid(unsafe_code)]

use nexus_core::{Mat4, Vec2, Vec3};

/// 실제로 동작 중인 그래픽 백엔드.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RenderBackend {
    Vulkan,
    Dx12,
    Metal,
    Gl,
    /// 위 어디에도 해당하지 않음 (WebGPU 등).
    Other,
}

/// 선택된 물리 디바이스 정보. 초기화 시 실측값으로 채워진다.
#[derive(Clone, Debug)]
pub struct RenderDeviceInfo {
    /// 드라이버가 보고하는 어댑터 이름.
    pub name: String,
    pub backend: RenderBackend,
    /// 통합 GPU 인가. 전력/성능 프로파일 결정에 쓴다.
    pub is_integrated: bool,
}

/// 렌더러가 발급하는 불투명 텍스처 핸들.
///
/// 백엔드 타입(`wgpu::Texture` 등)은 이 계약 밖으로 나가지 않는다 — 앱은 핸들만 들고 다닌다.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct TextureId(u32);

impl TextureId {
    /// 1×1 흰색 텍스처. 렌더러가 초기화 때 항상 만들어 둔다.
    ///
    /// [`RenderCommand::DrawRect`] 가 이것을 쓴다 — 덕분에 단색 쿼드와 스프라이트가
    /// 같은 파이프라인·같은 셰이더를 지난다.
    pub const WHITE: Self = Self(0);

    /// 렌더러 구현 전용 — 올린 순서대로 핸들을 만든다.
    #[must_use]
    pub fn from_index(index: u32) -> Self {
        Self(index)
    }

    #[must_use]
    pub fn index(self) -> u32 {
        self.0
    }
}

/// GPU 에 올릴 이미지 한 장.
///
/// 이미지 **디코딩은 이 계층의 일이 아니다** — `nexus-assets` 가 디코딩해서 이것을 만든다.
#[derive(Clone, Copy, Debug)]
pub struct TextureDesc<'a> {
    /// 디버거·프로파일러에 표시될 이름.
    pub label: &'a str,
    pub width: u32,
    pub height: u32,
    /// 8bit RGBA, **sRGB 인코딩**, 좌상단부터 행 우선. 길이는 정확히 `width * height * 4`.
    pub rgba: &'a [u8],
}

/// 아틀라스 안의 사각 영역. 정규화 UV(`0.0`~`1.0`), **좌상단 원점**.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UvRect {
    pub min: Vec2,
    pub max: Vec2,
}

impl UvRect {
    /// 텍스처 전체.
    pub const FULL: Self = Self {
        min: Vec2::ZERO,
        max: Vec2::ONE,
    };

    /// 그림의 **픽셀 사각형**을 UV 로 바꾼다 (좌상단 원점).
    ///
    /// 경계값을 그대로 쓰고 여유(인셋)를 두지 않는다 — 샘플러가 `Nearest` 라 프래그먼트
    /// 중심이 옆 텍셀로 넘어가지 않는다. 그림 크기가 0 이면 전체를 돌려준다.
    #[must_use]
    pub fn from_pixels(x: u32, y: u32, width: u32, height: u32, image: (u32, u32)) -> Self {
        if image.0 == 0 || image.1 == 0 {
            return Self::FULL;
        }
        let (iw, ih) = (image.0 as f32, image.1 as f32);
        let min = Vec2::new(x as f32 / iw, y as f32 / ih);
        Self {
            min,
            max: min + Vec2::new(width as f32 / iw, height as f32 / ih),
        }
    }
}

impl Default for UvRect {
    fn default() -> Self {
        Self::FULL
    }
}

/// 렌더러가 발급하는 불투명 메쉬 핸들 — [`Renderer::load_mesh`].
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct MeshId(u32);

impl MeshId {
    /// 렌더러 구현 전용 — 올린 순서대로 핸들을 만든다.
    #[must_use]
    pub fn from_index(index: u32) -> Self {
        Self(index)
    }

    #[must_use]
    pub fn index(self) -> u32 {
        self.0
    }
}

/// 메쉬 정점 하나 — **모델 공간**(m, Z-up, 정면 +X). 법선은 단위 벡터.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    /// 좌상단 원점 UV (glTF 와 같다).
    pub uv: [f32; 2],
    /// 스킨 — 영향을 주는 관절 넷(메쉬 관절 번호)과 가중치. 가중치 합이 0 이면 스킨 없음(모델 공간 그대로).
    pub joints: [u16; 4],
    pub weights: [f32; 4],
    /// **선형** 알베도 — 재질 색에 더 곱한다. 기본 `[1; 4]` (정적 지형을 메쉬 하나로 합칠 때 블록마다 색을 싣는다).
    pub color: [f32; 4],
    /// **구운 빛** (선형 RGB) — `w` 가 1 이면 이 정점은 툰·장면 주변광 대신 이 빛을 쓴다(그림자·AO 를 미리 계산한 값).
    /// 구워지지 않은 점광원([`PointLight::baked`] 가 아닌 것)만 그 위에 더한다. 기본 `[0; 4]` = 굽지 않음.
    pub light: [f32; 4],
}

impl Default for MeshVertex {
    fn default() -> Self {
        Self {
            pos: [0.0; 3],
            normal: [0.0, 0.0, 1.0],
            uv: [0.0; 2],
            joints: [0; 4],
            weights: [0.0; 4],
            color: [1.0; 4],
            light: [0.0; 4],
        }
    }
}

/// 재질의 알파 처리.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum MeshAlpha {
    /// 불투명 — 알파를 보지 않는다.
    #[default]
    Opaque,
    /// 이 값 미만은 버린다 (눈·입 그림).
    Cutout(f32),
    /// 반투명 — 그 메쉬의 불투명 부분 **뒤에**, `order` 순으로 그린다. 깊이는 쓰지 않는다 (볼터치·얼굴 그림).
    Blend { order: i32 },
}

/// 메쉬의 한 조각 — 인덱스 구간 하나와 그 재질.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshPart {
    /// 인덱스 버퍼 안의 시작과 개수.
    pub first: u32,
    pub count: u32,
    /// [`TextureId::WHITE`] 면 단색.
    pub texture: TextureId,
    /// 텍스처에 곱하는 sRGB 색.
    pub color: [f32; 4],
    /// 툰 그늘색 (sRGB). 빛을 등진 면이 이 색이 된다.
    pub shade: [f32; 3],
    pub alpha: MeshAlpha,
    /// 조명을 받지 않는다 — 색 그대로 (눈·입 그림).
    pub unlit: bool,
    /// 뒷면도 그린다 (치마·머리카락 판). 양면 조각은 외곽선을 그리지 않는다.
    pub double_sided: bool,
    /// 외곽선 색 (sRGB). `None` 이면 외곽선 없음. 두께는 화면 픽셀 기준이라 렌더러가 정한다.
    pub outline: Option<[f32; 3]>,
    /// 물들이는 재질 — [`RenderCommand::DrawMesh`] 의 `dye` 색을 더 곱한다 (피부·머리·옷 색 고르기). 장식은 `false`.
    pub dyed: bool,
}

/// GPU 에 올릴 메쉬 하나 — `nexus-assets` 가 모델 파일에서 만든다.
#[derive(Clone, Copy, Debug)]
pub struct MeshDesc<'a> {
    pub label: &'a str,
    pub vertices: &'a [MeshVertex],
    /// 삼각형 목록 (반시계가 앞면).
    pub indices: &'a [u32],
    pub parts: &'a [MeshPart],
}

/// 점광원 하나 — [`RenderCommand::AddLight`].
///
/// 빛은 월드 공간(m)에서 거리로 줄어든다: `반지름` 밖은 0, 안쪽은 `(1 - d/r)²`.
/// 높이(`pos.z`)가 있으므로 바닥은 광원 바로 아래가 가장 밝고, 서 있는 스프라이트는 광원 높이 근처가 밝다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointLight {
    pub pos: Vec3,
    /// sRGB 색 (0~1). 셰이더는 선형으로 바꿔 곱한다.
    pub color: [f32; 3],
    /// 빛이 닿는 거리 (m).
    pub radius: f32,
    /// 세기 배수 — 1 이면 광원 바로 옆이 `color` 만큼 밝아진다.
    pub intensity: f32,
    /// 이미 구운 빛 — 구운 정점([`MeshVertex::light`])은 이 빛을 다시 더하지 않는다. 굽지 않은 메쉬(캐릭터)는 받는다.
    pub baked: bool,
}

/// 장면 조명 — [`RenderCommand::SetLighting`]. 내지 않은 프레임은 조명이 꺼져 그림 색 그대로다.
///
/// 픽셀아트와 섞기 위한 규칙 두 가지를 렌더러가 지킨다:
/// - 빛은 **스프라이트 텍셀 중심**에서 계산한다 — 빛의 경계도 그림 1픽셀 단위로 끊긴다.
/// - 밝기는 `steps` 단계로 끊는다 (지각 명도 기준). `dither` 면 경계를 4×4 베이어로 섞는다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lighting {
    /// 주변광 — sRGB 색 (0~1). 밤이면 짙은 남색, 낮이면 `[1.0; 3]`.
    pub ambient: [f32; 3],
    /// 밝기 단계 수. 0 이면 끊지 않는다.
    pub steps: u32,
    pub dither: bool,
    /// 반구 주변광의 땅 쪽 색 (sRGB). `Some` 이면 `ambient` 가 하늘 쪽이 되고, 위를 보는 면일수록 하늘 색을 받는다.
    pub ground: Option<[f32; 3]>,
    /// 거리 안개 — 메쉬에만 (쿼드는 받지 않는다).
    pub fog: Option<Fog>,
    /// 셀 셰이딩 — 메쉬에만. `None` 이면 빛을 끊지 않는다.
    pub cel: Option<Cel>,
}

/// 셀 셰이딩 (코믹 화풍) — 메쉬의 빛을 몇 단계로 끊고, 가장 어두운 단계에 그늘색과 빗금을 얹는다.
///
/// 구운 빛(정점)은 지각 명도로 `bands` 단계, 굽지 않은 메쉬(캐릭터)는 원래의 툰 두 단계 그대로이고
/// 그늘 쪽에만 빗금이 든다. 빗금은 **월드 공간** 대각선이라 카메라가 움직여도 미끄러지지 않고,
/// 화면에서 촘촘해지는 먼 곳은 저절로 옅어진다(무아레 방지). 비용은 픽셀당 연산 몇 개.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cel {
    /// 밝기 단계 수 (2~5).
    pub bands: u32,
    /// 그늘의 빗금 진하기 (0 = 없음, 1 = 진함).
    pub hatch: f32,
    /// 빗금 간격 (m).
    pub hatch_spacing: f32,
    /// 가장 어두운 단계에 곱하는 그늘색 — sRGB. `[1; 3]` 이면 색을 틀지 않는다.
    pub shade: [f32; 3],
}

/// 잉크 외곽선 (코믹 화풍) — [`RenderCommand::SetInk`].
///
/// 장면을 다 그린 뒤 화면 전체에 한 번, **깊이만으로** 선을 찾는다(법선 버퍼 없음):
/// - 실루엣 — 역깊이(1/거리)의 2차 차분. 평면에서는 기울기와 상관없이 0 이라 비스듬한 바닥에 헛선이 생기지 않는다.
/// - 꺾인 모서리 — 깊이로 되살린 뷰 공간 점들의 양쪽 기울기가 `crease_deg` 넘게 꺾이면.
///
/// 표본은 픽셀당 깊이 다섯 개. 렌더 배율이 적용된 해상도에서 계산하므로 저사양에서 함께 싸진다.
/// 이 패스를 위해 장면은 화면 밖 텍스처에 그려진다(배율 1 이어도) — 비용은 화면 크기 복사 한 번.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ink {
    /// 선 색 — sRGB.
    pub color: [f32; 3],
    /// 선 굵기 (화면 픽셀). 렌더러가 렌더 배율만큼 줄여 표본 간격으로 쓴다(최소 1).
    pub width: f32,
    /// 실루엣 민감도 — 역깊이 2차 차분의 상대값. 작을수록 얕은 단차에도 선 (0.02 안팎).
    pub silhouette: f32,
    /// 이 각도(도)보다 크게 꺾인 모서리에 선 (30~45).
    pub crease_deg: f32,
    /// 이 거리(m)부터 선이 옅어져 `fade_end` 에서 사라진다 — 먼 곳의 깊이 잡음을 숨긴다.
    pub fade_start: f32,
    pub fade_end: f32,
    /// 장면 채도 배수 (1 = 그대로). 코믹 화풍은 살짝 올린다.
    pub saturation: f32,
    /// 카메라 투영 — 깊이를 거리로 되돌릴 때 쓴다. [`SetCamera`](RenderCommand::SetCamera) 와 같은 값이어야 한다.
    pub near: f32,
    pub far: f32,
    /// 세로 시야각의 절반 (라디안).
    pub half_fov_y: f32,
    /// 카메라 자리와 축 (월드) — 선 굵기 흔들림을 월드에 붙여 카메라가 움직여도 미끄러지지 않게.
    pub eye: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    /// 손그림 흔들림 (0 = 고른 선, 1 = 굵어졌다 가늘어졌다). 표본 넷이 더 든다.
    pub wobble: f32,
    /// 모델 안쪽 선 진하기 (0 = 없음) — 색이 크게 바뀌는 경계(바이저·장갑 띠)에. 구운 지형에는 긋지 않는다.
    pub inner: f32,
}

/// 번짐 (블룸) — [`RenderCommand::SetBloom`]. 스스로 빛나는 메쉬(조명 없는 조각 — 총구 섬광·궤적·바이저)만
/// 번진다: 메쉬 셰이더가 화면 밖 색의 알파에 "빛남" 표시를 남기고, 4분의 1 해상도에서 흐린 뒤 더한다.
/// 하늘·밝은 벽은 번지지 않는다(8비트 장면이라 밝기 문턱으로 고르면 흰 벽이 번진다).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bloom {
    /// 더하는 세기 (0.5~1.5).
    pub strength: f32,
}

/// 거리 안개 — 눈에서 `start` m 부터 `end` m 까지 `color` 로 덮인다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fog {
    /// sRGB 색 — 보통 하늘 색과 같게.
    pub color: [f32; 3],
    pub start: f32,
    pub end: f32,
}

/// 한 프레임에 제출하는 그리기 명령.
///
/// 인스턴스 버퍼에 누적되며, **파이프라인과 텍스처가 바뀌는 지점에서만** 드로우 콜이 나뉜다.
/// 따라서 같은 아틀라스를 쓰는 스프라이트는 연속으로 제출할수록 싸다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RenderCommand {
    /// 프레임 배경색. 렌더 패스의 load 연산으로 처리되므로 프레임당 한 번만 유효하다.
    Clear { color: [f32; 4] },

    /// 씬을 그릴 화면 영역 (물리 픽셀, 좌상단 원점).
    ///
    /// 에디터처럼 패널이 화면을 나눠 쓸 때, 씬은 이 사각형 안에만 그려진다.
    /// 제출하지 않으면 화면 전체를 쓴다. 화면 밖으로 나간 부분은 잘린다.
    SetViewport {
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    },

    /// 이후 그리기 명령의 **좌표 공간**을 정한다. 프레임 시작값은 [`Space::World`] 다 (P5).
    ///
    /// HUD 는 카메라를 따라가면 안 되므로 화면 좌표로 그린다. 카메라 유니폼은 프레임당
    /// 한 번만 쓰이므로 `SetCamera` 를 두 번 내는 방식으로는 안 된다 — 그래서 상태 명령을 둔다.
    SetSpace(Space),

    /// 이후 그리기 명령이 속할 층을 정한다. 프레임 시작값은 [`DrawLayer::Object`] 다.
    ///
    /// **층으로 묶어서 제출하면 드로우 콜도 줄어든다** — 배치가 파이프라인·텍스처가
    /// 바뀌는 지점에서만 끊기기 때문이다.
    SetLayer(DrawLayer),

    /// 이후 쿼드([`DrawRect`](Self::DrawRect)·[`DrawSprite`](Self::DrawSprite))를 섞는 방식 — 이펙트용.
    /// 프레임 시작값은 [`QuadBlend::Normal`] 이다. 메쉬에는 영향이 없다.
    SetBlend(QuadBlend),

    /// 이번 프레임의 장면 조명을 켠다. 지면·오브젝트 층의 월드 그림만 받는다 —
    /// 표시 층(편집 표시·머리 위 막대)과 화면 좌표(HUD)는 늘 그림 색 그대로다.
    SetLighting(Lighting),

    /// 이번 프레임 장면에 잉크 외곽선을 긋는다 — 원근 카메라 전용. 내지 않은 프레임은 선이 없다.
    SetInk(Ink),

    /// 이번 프레임에 번짐을 켠다 — 내지 않은 프레임은 없다.
    SetBloom(Bloom),

    /// 점광원 하나를 더한다 (프레임당 최대 [`MAX_LIGHTS`] 개, 넘치면 버린다).
    /// 조명이 꺼진 프레임에는 무시된다.
    AddLight(PointLight),

    /// 카메라 설정. 드로우 명령보다 먼저 제출해야 한다.
    ///
    /// `right` / `up` 은 **빌보드 축**이다 — [`DrawSprite`](Self::DrawSprite) 가 이 두 축으로
    /// 쿼드를 세운다. 행렬만으로는 뽑아낼 수 없어 따로 받는다.
    /// `nexus_core::Camera2d::basis()` 가 그대로 준다.
    SetCamera {
        view_proj: Mat4,
        right: Vec3,
        up: Vec3,
    },

    /// 월드 공간 사각형. `center` / `size` 는 미터.
    ///
    /// `rotation` 은 Z 축 기준 라디안 (`0` = 축 정렬, 위에서 볼 때 반시계가 +) —
    /// `nexus_core::units` 의 방향 규약과 같다. `size.x` 가 회전 후 방향 쪽 길이다.
    ///
    /// `z` 는 **월드 높이(m)** 다. 카메라가 기울어져 있으면(쿼터뷰) 화면 세로 위치를
    /// 밀어 올린다 — 키 큰 것이 위로 솟아 보이는, 의도된 동작이다.
    ///
    /// 따라서 **단순히 그리는 순서를 정하려고 `z` 를 쓰면 안 된다.** 같은 높이에 있는
    /// 것들의 앞뒤를 정할 때는 `depth_bias` 를 쓴다 — 화면 위치는 건드리지 않고
    /// 깊이만 민다. 단위는 NDC 깊이([`DEPTH_LAYER`] 참고)이고 **양수가 앞**이다.
    ///
    /// 층(지면/오브젝트/표시)이 다르면 `depth_bias` 가 아니라
    /// [`SetLayer`](Self::SetLayer) 로 나눈다.
    ///
    /// # 텍스처
    ///
    /// `texture` / `uv` 로 **지면에 깔리는 그림**(타일 아트·데칼)을 그린다.
    /// 단색이면 [`TextureId::WHITE`] + [`UvRect::FULL`] 을 넘긴다 — 그때 `color` 가
    /// 그대로 나오고, 셰이더는 텍스처 유무로 갈리지 않는다.
    ///
    /// 그림을 넣을 때 `color` 는 **곱해지는 색**이다 (`[1.0; 4]` = 원래 색).
    ///
    /// 스프라이트([`DrawSprite`](Self::DrawSprite))와 달리 알파는 **컷아웃이 아니라
    /// 블렌딩**이다 — 지면 쿼드는 반투명 편집 표시(그리드·박스 선택)와 같은
    /// 파이프라인을 쓴다. 타일 아트는 보통 불투명하므로 차이가 없지만, 알파가 있는
    /// 그림을 지면에 깔면 **겹치는 순서가 깊이 버퍼로만 정해진다**는 점을 기억할 것.
    DrawRect {
        center: Vec2,
        size: Vec2,
        rotation: f32,
        z: f32,
        depth_bias: f32,
        /// 텍스처 색에 곱해지는 sRGB 색. 단색 쿼드에서는 이것이 곧 쿼드 색이다.
        color: [f32; 4],
        uv: UvRect,
        texture: TextureId,
    },

    /// 카메라를 향해 **서 있는** 텍스처 쿼드 — 캐릭터·몬스터·오브젝트.
    ///
    /// [`DrawRect`](Self::DrawRect) 가 지면에 눕는 것과 달리, 이것은
    /// [`SetCamera`](Self::SetCamera) 의 `right`/`up` 축으로 세워진다.
    ///
    /// # 왜 눕지 않고 서는가
    ///
    /// 지면 쿼드는 카메라가 기울어지면 `sin(pitch)` 만큼 눌린다. 빌보드는 화면 축으로
    /// 세우므로 **어느 pitch 에서도 `size` 그대로의 크기로 보인다.** 픽셀아트가
    /// 화면에서 원래 비율을 유지하려면 이래야 한다.
    ///
    /// # 깊이
    ///
    /// 빌보드 축은 시선과 직교하므로 **쿼드 전체의 깊이가 `pos` 하나로 정해진다.**
    /// 즉 발밑 위치로만 정렬된다 — 스프라이트 게임이 원하는 Y-정렬이 공짜로 나온다.
    /// 대신 같은 자리의 지면 쿼드와 깊이가 같아지므로, 지면 위에 얹으려면
    /// `depth_bias` 를 한 칸 이상 줘야 한다.
    ///
    /// `size` 는 미터이고 회전은 없다 — 화면에 대해 항상 똑바로 선다.
    /// `tint` 는 sRGB 이며 텍스처 색에 **곱해진다**. 알파는 블렌딩이 아니라
    /// **컷아웃**이다([`ALPHA_CUTOFF`] 미만은 버려진다).
    DrawSprite {
        /// [`anchor`](SpriteAnchor) 가 가리키는 월드 위치 (m). 보통 발밑이므로 `z = 0`.
        pos: Vec3,
        /// 화면에서 차지할 크기 (m). 기울여도 눌리지 않는다.
        size: Vec2,
        anchor: SpriteAnchor,
        depth_bias: f32,
        uv: UvRect,
        texture: TextureId,
        tint: [f32; 4],
    },

    /// 3D 메쉬 — [`Renderer::load_mesh`] 로 올린 것을 `transform`(모델 → 월드) 자리에 그린다.
    ///
    /// 지금 층([`SetLayer`](Self::SetLayer))의 깊이 구간에 눌러 넣는다 — 스프라이트와 **같은 층이면
    /// 실제 깊이로 서로 가린다.** 그래서 캐릭터 메쉬는 오브젝트 층에 낸다(지면은 메쉬를 가리지 않는다).
    /// 툰 셰이딩(고정 햇빛, 두 단계) + 장면 조명(주변광·점광원)을 받고, 외곽선은 1 화면 픽셀 남짓이다.
    ///
    /// **화면 좌표**([`Space::Screen`])에서도 그린다 — UI 미리보기(캐릭터 만들기). 그때 `transform` 은 모델을
    /// 뷰포트 픽셀로 옮긴다(x 오른쪽·y 아래, **z 는 보는 쪽이 +** 이고 픽셀 단위 ±1000 안). 조명은 받지 않고,
    /// 화면 공간 구간(HUD 보다 앞)에서 자기 깊이로 가린다.
    DrawMesh {
        mesh: MeshId,
        transform: Mat4,
        /// 재질 색에 곱하는 sRGB 색 (피격·시체 색). `[1.0; 4]` 이면 그대로.
        tint: [f32; 4],
        /// 스킨 자세 — 이번 프레임 관절 묶음([`Renderer::set_joints`])에서 이 메쉬의 관절 0번이 놓인 자리.
        /// 정점의 관절 번호는 여기서부터 센다. `None` 이면 묶기 자세 그대로.
        joints: Option<u32>,
        /// 물감 색 (sRGB) — 메쉬의 물들이는 재질(`MeshPart::dyed`)에만 곱한다. `[1.0; 4]` 이면 그대로.
        dye: [f32; 4],
    },
}

/// 쿼드를 섞는 방식 — [`RenderCommand::SetBlend`].
///
/// 이펙트(빛·불꽃·연기)는 반투명이라 컷아웃으로는 그릴 수 없다. 이펙트 방식은 **깊이를 읽기만 하고
/// 쓰지 않는다** — 앞의 벽·캐릭터에는 가리지만 이펙트끼리·뒤의 것을 가리지 않는다. 그래서 그 층의
/// 다른 그림(유닛·지형)을 **다 낸 뒤에** 이펙트를 낼 것. 장면 조명도 받지 않는다(스스로 빛나는 것).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum QuadBlend {
    /// 지금까지와 같다 — 지면 쿼드는 알파 블렌딩, 스프라이트는 컷아웃(깊이 씀).
    #[default]
    Normal,
    /// 알파 블렌딩, 깊이 안 씀 — 연기·먼지·어두운 이펙트.
    Alpha,
    /// 더하기(색 × 알파 를 더함), 깊이 안 씀 — 빛·불꽃·섬광. 어두운 바탕일수록 밝게 빛난다.
    Additive,
}

/// 한 프레임에 쓸 수 있는 점광원 수.
pub const MAX_LIGHTS: usize = 64;

/// [`RenderCommand::DrawSprite`] 의 `pos` 가 스프라이트의 어디를 가리키는가.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SpriteAnchor {
    /// 발밑 — 가로 중앙, 세로 아래끝. **캐릭터·오브젝트의 기본값.**
    ///
    /// 중앙 기준으로 두면 키가 다른 스프라이트의 접지 위치가 제각각 어긋난다.
    #[default]
    BottomCenter,
    /// 정중앙. 접지 개념이 없는 이펙트·아이콘에 쓴다.
    Center,
}

impl SpriteAnchor {
    /// 쿼드를 위로 밀어 올리는 양 (높이 배수). 셰이더에 넘기는 값이다.
    #[must_use]
    pub fn offset(self) -> f32 {
        match self {
            Self::BottomCenter => 0.5,
            Self::Center => 0.0,
        }
    }
}

/// 그리기 명령의 좌표 공간 (P5).
///
/// | | 좌표 | 쓰는 곳 |
/// |---|---|---|
/// | [`World`](Self::World) | 월드 미터, 카메라가 옮긴다 | 지형·유닛·에디터 표시 |
/// | [`Screen`](Self::Screen) | **뷰포트 픽셀, 좌상단 원점, y 아래로 증가** | HUD |
///
/// 화면 공간의 투영은 위아래가 뒤집혀 있다(좌상단 원점). 렌더러가 **UV 의 위아래를 맞춰 주므로**
/// 부르는 쪽은 월드와 똑같이 "위 = `min.y`" 로 주면 된다.
///
/// 화면 공간의 기준은 창 전체가 아니라 [`SetViewport`](RenderCommand::SetViewport) 로 정한
/// 영역이다 — 에디터에서는 패널 사이의 게임 화면이 곧 HUD 의 화면이 된다.
/// 화면 공간은 층과 무관하게 **모든 월드 층보다 앞**의 자기 깊이 구간을 쓴다
/// ([`SCREEN_DEPTH`]) — HUD 위로 월드의 HP 막대가 비치지 않게. 안에서의 겹침 순서는 `depth_bias`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Space {
    /// 월드 미터. **기본값.**
    #[default]
    World,
    /// 뷰포트 픽셀, 좌상단 원점.
    Screen,
}

impl Space {
    /// 화면 공간인가.
    #[must_use]
    pub fn is_screen(self) -> bool {
        matches!(self, Self::Screen)
    }
}

/// 그리기 층. **깊이 범위를 나눠 써서** 층 사이 순서를 보장한다.
///
/// # 왜 필요한가
///
/// 지면 쿼드는 월드 Y 로 퍼져 있어서 **먼 쪽 절반이 같은 자리에 선 빌보드보다 앞선다**
/// (빌보드 깊이는 발밑 한 점으로 정해지므로). 타일 위에 선 캐릭터의 발이 타일에 가려진다는 뜻이고,
/// 그 차이는 `depth_bias` 로 덮을 수 있는 양이 아니다.
///
/// 층마다 NDC 깊이의 서로 다른 구간을 쓰면 **패스를 나누지 않고** 이 문제가 사라진다.
/// 층 안에서는 실제 깊이 정렬이 그대로 살아 있다 — 스프라이트끼리는 여전히 발밑 Y 로 정렬된다.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DrawLayer {
    /// 지면 — 타일·그리드·데칼·그림자. **[`Object`](Self::Object) 를 절대 가리지 않는다.**
    Ground,
    /// 월드 오브젝트 — 빌보드 스프라이트. 서로는 실제 깊이로 정렬된다. **기본값.**
    #[default]
    Object,
    /// 표시 — 선택 테두리·핸들·조준선. **모든 것 위에** 그린다.
    Overlay,
    /// 배경 — 하늘·먼 풍경. **지면보다도 뒤**이고 **조명을 받지 않는다** — 밤에 플레이어 둘레의 빛이
    /// 하늘에 둥글게 비치면 안 되므로, 밤하늘의 색은 그리는 쪽이 정한다.
    Backdrop,
}

impl DrawLayer {
    /// 이 층이 쓰는 NDC 깊이 구간 `(시작, 크기)`.
    ///
    /// 층 사이에 틈을 둔다 — 경계에서 깊이가 같아지면 `LessEqual` 비교가 어느 쪽 손을
    /// 들어줄지 애매해진다.
    #[must_use]
    pub fn depth_range(self) -> (f32, f32) {
        match self {
            // 표시 층은 월드 깊이를 쓸 일이 적어(겹침은 depth_bias 로 정한다) 좁게 두고,
            // 그 앞 [0, SCREEN_DEPTH] 를 화면 공간(HUD)에 내준다.
            Self::Overlay => (0.25, 0.08),
            Self::Object => (0.34, 0.32),
            Self::Ground => (0.68, 0.30),
            Self::Backdrop => (0.985, 0.012),
        }
    }
}

impl Space {
    /// 이 공간·층의 쿼드가 쓰는 NDC 깊이 구간 `(시작, 크기)`.
    /// 화면 공간은 층을 보지 않는다 — 늘 [`SCREEN_DEPTH`] 에서 `depth_bias` 만큼 앞으로 온다.
    #[must_use]
    pub fn depth_span(self, layer: DrawLayer) -> (f32, f32) {
        match self {
            Self::World => layer.depth_range(),
            Self::Screen => (SCREEN_DEPTH, 0.0),
        }
    }
}

/// 화면 공간(HUD)의 기준 깊이. 여기서 `depth_bias` 만큼 앞으로 쌓인다 — 2400 칸까지 0 위에 남는다.
/// 월드의 가장 앞 층([`DrawLayer::Overlay`])보다 앞이다.
pub const SCREEN_DEPTH: f32 = 0.24;

/// 겹침 순서를 한 칸 옮기는 [`depth_bias`](RenderCommand::DrawRect) 단위.
///
/// 깊이 버퍼 해상도(NDC 에서 약 `1e-7`)보다 세 자릿수 크고, 전체 깊이 범위에 비하면
/// 무시할 만큼 작다. 몇 십 칸을 쌓아도 문제가 없다.
pub const DEPTH_LAYER: f32 = 1e-4;

/// 스프라이트 알파 컷아웃 기준. 이 값 미만의 알파는 그리지 않는다.
///
/// 반투명 블렌딩이 아니라 컷아웃을 쓰는 이유: 블렌딩은 뒤→앞 정렬을 요구하는데,
/// 깊이 버퍼로 정렬하는 이 렌더러에서는 그 순서를 보장할 수 없다.
/// 진짜 반투명(그림자·이펙트)은 나중에 별도 패스로 분리한다.
pub const ALPHA_CUTOFF: f32 = 0.5;

/// 렌더 계층 오류.
#[derive(Debug)]
pub enum RenderError {
    /// 어댑터·디바이스·서피스를 얻지 못함.
    InitializationFailed(String),
    /// 프레임 획득/제출 실패.
    FrameFailed(String),
    /// 프레임 생명주기 위반 (`begin_frame` 없이 `submit` 등).
    InvalidFrameState(&'static str),
    /// 텍스처를 올리지 못함 (크기 0, 바이트 길이 불일치, 디바이스 한계 초과).
    TextureFailed(String),
    /// 메쉬를 올리지 못함 (빈 메쉬, 범위를 벗어난 인덱스).
    MeshFailed(String),
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InitializationFailed(m) => write!(f, "렌더러 초기화 실패: {m}"),
            Self::FrameFailed(m) => write!(f, "프레임 처리 실패: {m}"),
            Self::InvalidFrameState(m) => write!(f, "프레임 상태 오류: {m}"),
            Self::TextureFailed(m) => write!(f, "텍스처 업로드 실패: {m}"),
            Self::MeshFailed(m) => write!(f, "메쉬 업로드 실패: {m}"),
        }
    }
}

impl std::error::Error for RenderError {}

/// [`Renderer::begin_frame`] 의 결과.
///
/// 창이 최소화되었거나 다른 창에 완전히 가려진 경우처럼 **오류가 아니면서
/// 그릴 필요도 없는** 상황이 존재한다. 이를 오류로 다루면 로그가 쏟아지므로
/// 정상 경로로 분리한다.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[must_use]
pub enum FrameStatus {
    /// 스왑체인 이미지를 획득했다. `submit` → `end_frame` 으로 진행한다.
    Acquired,
    /// 이번 프레임은 건너뛴다. `submit` / `end_frame` 을 호출하면 안 된다.
    Skipped,
}

/// 화면 캡처 결과. 8bit RGBA, sRGB 인코딩, 좌상단부터 행 우선.
#[derive(Clone)]
pub struct Capture {
    pub width: u32,
    pub height: u32,
    /// `width * height * 4` 바이트.
    pub rgba: Vec<u8>,
}

impl std::fmt::Debug for Capture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Capture")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("bytes", &self.rgba.len())
            .finish()
    }
}

/// 프레임 단위 렌더러.
///
/// 호출 순서는 `begin_frame` → `submit`* → `end_frame` 이다.
/// M3 에서 `begin_frame` 이 `Frame<'_>` 을 반환하는 typestate 로 바꿔
/// 이 순서를 컴파일 타임에 강제하는 것을 검토한다.
pub trait Renderer {
    fn backend(&self) -> RenderBackend;

    fn device_info(&self) -> &RenderDeviceInfo;

    /// 서피스 크기 변경. 스왑체인을 재생성한다.
    ///
    /// 최소화 시 `0` 이 들어올 수 있으며, 구현은 이를 무시해야 한다.
    fn resize(&mut self, width: u32, height: u32);

    /// 이미지를 GPU 에 올리고 핸들을 받는다. **프레임 바깥에서** 호출한다.
    ///
    /// 올린 텍스처는 [`unload_texture`](Self::unload_texture) 로 풀기 전까지 유지된다.
    ///
    /// # Errors
    /// 크기가 0 이거나 `rgba` 길이가 `width * height * 4` 와 다르면
    /// [`RenderError::TextureFailed`].
    fn load_texture(&mut self, desc: &TextureDesc<'_>) -> Result<TextureId, RenderError>;

    /// 되풀이해 까는 텍스처 (지형 표면) — UV 가 0..1 밖으로 나가면 이어지고, 멀리서 자글거리지 않게 부드럽게 줄인다.
    ///
    /// 기본 구현은 [`load_texture`](Self::load_texture) 와 같다.
    ///
    /// # Errors
    /// [`load_texture`](Self::load_texture) 와 같다.
    fn load_tiled_texture(&mut self, desc: &TextureDesc<'_>) -> Result<TextureId, RenderError> {
        self.load_texture(desc)
    }

    /// 3D 모델에 입히는 텍스처 — 되풀이하지 않고, 가까이서는 부드럽게 멀리서는 밉맵으로 줄인다.
    ///
    /// 기본 구현은 [`load_texture`](Self::load_texture) 와 같다.
    ///
    /// # Errors
    /// [`load_texture`](Self::load_texture) 와 같다.
    fn load_smooth_texture(&mut self, desc: &TextureDesc<'_>) -> Result<TextureId, RenderError> {
        self.load_texture(desc)
    }

    /// [`load_texture`](Self::load_texture) + **발광 마스크** — 같은 크기의 sRGB RGBA.
    /// 조명이 켜진 장면에서 마스크의 불투명 픽셀은 어둠과 상관없이 그 색으로 빛난다 (등불 유리·불씨 눈).
    ///
    /// 기본 구현은 마스크를 버린다 — 조명을 모르는 백엔드는 그대로 둬도 된다.
    ///
    /// # Errors
    /// [`load_texture`](Self::load_texture) 와 같다.
    fn load_texture_emissive(
        &mut self,
        desc: &TextureDesc<'_>,
        emissive: &[u8],
    ) -> Result<TextureId, RenderError> {
        let _ = emissive;
        self.load_texture(desc)
    }

    /// 올린 텍스처를 푼다 — 그림을 갈아끼울 때 옛 것이 GPU 에 쌓이지 않게. **프레임 바깥에서** 호출한다.
    ///
    /// 푼 핸들의 번호는 **다시 쓰지 않는다** — 남아 있는 옛 핸들로 그리면 다른 그림이 아니라
    /// 흰색이 나온다 (눈에 띄게). [`TextureId::WHITE`]·모르는 핸들·이미 푼 핸들은 아무 일도 없다.
    ///
    /// # Errors
    /// 프레임 도중이면 [`RenderError::TextureFailed`] — 그 프레임의 배치가 아직 텍스처를 쓴다.
    fn unload_texture(&mut self, texture: TextureId) -> Result<(), RenderError>;

    /// 메쉬를 GPU 에 올린다. **프레임 바깥에서** 호출한다. 조각이 가리키는 텍스처는 먼저 올려 둔다.
    ///
    /// 기본 구현은 거절한다 — 메쉬를 모르는 백엔드.
    ///
    /// # Errors
    /// 정점·인덱스가 비었거나, 인덱스·조각 구간이 범위를 벗어나면 [`RenderError::MeshFailed`].
    fn load_mesh(&mut self, desc: &MeshDesc<'_>) -> Result<MeshId, RenderError> {
        Err(RenderError::MeshFailed(format!(
            "'{}': 이 렌더러는 메쉬를 그리지 않는다",
            desc.label
        )))
    }

    /// 올린 메쉬를 푼다. 푼 핸들로 그리면 아무것도 나오지 않는다. **프레임 바깥에서** 호출한다.
    ///
    /// # Errors
    /// 프레임 도중이면 [`RenderError::MeshFailed`].
    fn unload_mesh(&mut self, mesh: MeshId) -> Result<(), RenderError> {
        let _ = mesh;
        Ok(())
    }

    /// 이번 프레임의 **관절 묶음** — 스킨 메쉬의 관절 행렬(모델 공간, 묶기 자세 → 지금 자세)을 이어 붙인 것.
    /// `begin_frame` 과 `end_frame` 사이에 한 번 부른다. [`RenderCommand::DrawMesh`] 의 `joints` 가 이 안을 가리킨다.
    ///
    /// 기본 구현은 버린다 — 스킨 메쉬가 묶기 자세로 그려진다.
    ///
    /// # Errors
    /// 프레임이 열려 있지 않으면.
    fn set_joints(&mut self, joints: &[Mat4]) -> Result<(), RenderError> {
        let _ = joints;
        Ok(())
    }

    /// 프레임 시작 — 스왑체인 이미지를 획득한다.
    ///
    /// [`FrameStatus::Skipped`] 를 반환하면 이번 프레임은 그리지 않고 넘어간다.
    ///
    /// # Errors
    /// 서피스가 복구 불가능한 상태이면 오류를 반환한다.
    fn begin_frame(&mut self) -> Result<FrameStatus, RenderError>;

    /// 그리기 명령 제출.
    ///
    /// # Errors
    /// `begin_frame` 이 선행되지 않았으면 오류를 반환한다.
    fn submit(&mut self, command: RenderCommand) -> Result<(), RenderError>;

    /// 프레임 종료 — 커맨드를 제출하고 화면에 표시한다.
    ///
    /// # Errors
    /// `begin_frame` 이 선행되지 않았거나 제출에 실패하면 오류를 반환한다.
    fn end_frame(&mut self) -> Result<(), RenderError>;

    /// 다음으로 표시되는 프레임을 캡처하도록 예약한다.
    ///
    /// 결과는 그 프레임의 `end_frame` 이후 [`take_capture`](Self::take_capture) 로 꺼낸다.
    /// 자동화 검증(스크린샷 비교, 사람 없이 UI 확인)에 쓴다.
    ///
    /// # Errors
    /// 백엔드나 서피스가 화면 읽기를 지원하지 않으면 오류를 반환한다.
    fn request_capture(&mut self) -> Result<(), RenderError>;

    /// 완료된 캡처를 꺼낸다. 아직 없으면 `None`.
    ///
    /// # Errors
    /// 캡처는 수행됐지만 읽기에 실패했으면 오류를 반환한다.
    fn take_capture(&mut self) -> Option<Result<Capture, RenderError>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layers_do_not_overlap_and_the_screen_is_in_front_of_all_of_them() {
        let layers = [
            DrawLayer::Overlay,
            DrawLayer::Object,
            DrawLayer::Ground,
            DrawLayer::Backdrop,
        ];
        let (o, s) = DrawLayer::Backdrop.depth_range();
        assert!(o + s <= 1.0, "배경도 깊이 범위 안");
        // 앞 층의 끝이 뒤 층의 시작보다 앞이다 (틈이 있다).
        for pair in layers.windows(2) {
            let (o, s) = pair[0].depth_range();
            assert!(o + s < pair[1].depth_range().0, "{pair:?}");
        }
        let (front, _) = layers
            .iter()
            .map(|l| l.depth_range())
            .fold((1.0, 0.0), |a, b| if b.0 < a.0 { b } else { a });
        // 화면 공간은 층과 무관하게 같은 기준에서, 어느 월드 층보다 앞.
        for l in layers {
            assert_eq!(Space::Screen.depth_span(l), (SCREEN_DEPTH, 0.0));
            assert_eq!(Space::World.depth_span(l), l.depth_range());
        }
        assert!(SCREEN_DEPTH < front);
        // HUD 의 겹침 칸을 다 써도 0 아래로(잘림) 내려가지 않는다.
        const { assert!(SCREEN_DEPTH - 2400.0 * DEPTH_LAYER >= -1e-6) };
    }
}
