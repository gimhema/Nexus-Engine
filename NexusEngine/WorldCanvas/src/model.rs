//! 3D 모형 → 도트 — `model` 블록.
//!
//! 방향이 많은 시트(8방향 아이소메트릭 등)는 방향마다 손으로 그리면 형태·명암·좌우 손이 어긋난다.
//! 모형을 한 번 만들고 원하는 방향(`yaw`)·고도(`pitch`)에서 찍으면 모든 방향이 같은 몸이 된다.
//! 결과는 팔레트 문자 픽셀이라 뒤이어 `outline`·`rim`·`selout`·`px` 로 손질한다 — 밑그림이지 완성본이 아니다.
//!
//! - 도형: 구·타원체·캡슐(양 끝 반지름이 다를 수 있음)·둥근 상자(Z축 회전). 부드럽게 합친다(`smooth`).
//! - 좌표: 모형 공간, 1 = 1픽셀(배율 1일 때), **Z-up, 모형은 +X 를 본다**, 원점은 발밑.
//! - 카메라: 정사영. `yaw` 는 화면 기준 방향(0 = 화면 오른쪽, 반시계 — 엔진 `direction_index` 와 같다),
//!   `pitch` 는 지면에서 올려본 고도(90 = 탑다운, 30 = 아이소, 0 = 횡스크롤). 원점이 칸의 `(ox, oy)` 에 온다.
//! - 명암: 화면 왼쪽 위·앞에서 오는 빛, half-Lambert 를 램프 단계 수로 나눈다. 5단계 램프면 정면이 두 번째 색.
//! - 윤곽(`contour`): 이웃 픽셀이 이만큼 더 가까우면(겹친 팔·다리 뒤) 그 픽셀을 램프의 가장 어두운 색으로.
//! - 정리: 같은 재질 안의 외톨이 명암 점(단계 경계의 잡티)은 이웃 다수 단계로 바꾼다.
//! - 가림막: 램프 이름이 `-` 인 도형은 그리지 않고 앞을 가리기만 한다 — 종이 인형 파츠를 찍을 때 몸을
//!   가림막으로 넣으면 몸 뒤로 간 칼·망토가 방향마다 저절로 가려진다.
//!
//! 수는 문서에 소수 한 자리까지 적고 `i32`(×10)로 들고 있다 — 문서 모델이 결정적이고 `Eq` 를 지킨다.

use std::fmt;

use crate::bitmap::Bitmap;
use crate::color::Palette;

/// 그리지 않고 가리기만 하는 도형의 램프 이름.
pub const OCCLUDER: &str = "-";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `x y z r`
    Sphere,
    /// `x y z rx ry rz`
    Ellipsoid,
    /// `x0 y0 z0 x1 y1 z1 r0 [r1]`
    Capsule,
    /// `x0 y0 z0 x1 y1 z1 r0 r1` — 양 끝이 평평한 원뿔대 (치맛단·로브·종·초·나무 줄기).
    Cone,
    /// `x y z hx hy hz [rot] [round] [tilt]` — 반 크기, Z축 회전(도), 모서리 반지름,
    /// 기울기(도, 양수 = 윗변이 상자의 -X 쪽으로 눕는다 — 등 뒤로 늘어진 망토).
    Box,
    /// `x0 y0 z0 x1 y1 z1 x2 y2 z2 r0 r1` — 3D 2차 베지어 테이퍼 리본 (뾰족한 애니 머리카락·흩날리는 리본).
    Ribbon,
}

impl Kind {
    pub const NAMES: [&str; 6] = ["sphere", "ellipsoid", "capsule", "cone", "box", "ribbon"];

    #[must_use]
    pub fn from_name(s: &str) -> Option<Self> {
        Some(match s {
            "sphere" => Self::Sphere,
            "ellipsoid" => Self::Ellipsoid,
            "capsule" => Self::Capsule,
            "cone" => Self::Cone,
            "box" => Self::Box,
            "ribbon" => Self::Ribbon,
            _ => return None,
        })
    }

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Sphere => "sphere",
            Self::Ellipsoid => "ellipsoid",
            Self::Capsule => "capsule",
            Self::Cone => "cone",
            Self::Box => "box",
            Self::Ribbon => "ribbon",
        }
    }

    /// 받을 수 있는 수의 개수 (최소, 최대).
    #[must_use]
    pub fn arity(self) -> (usize, usize) {
        match self {
            Self::Sphere => (4, 4),
            Self::Ellipsoid => (6, 6),
            Self::Capsule => (7, 8),
            Self::Cone => (8, 8),
            Self::Box => (6, 9),
            Self::Ribbon => (11, 11),
        }
    }
}

/// 3D 도형끼리의 블렌딩 모드.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BlendMode {
    /// 기본: 모든 도형을 전역 `smin` 으로 합침 (기존 에셋과 100% 동일).
    #[default]
    All,
    /// 재질별 분리: 같은 램프끼리만 부드럽게 합치고, 다른 재질 경계는 칼같이 선명하게 유지.
    Material,
}

/// 3D 셰이딩 화풍.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShadeStyle {
    /// 기본: 선형 half-Lambert 5단 양자화 (기존 에셋과 100% 동일).
    #[default]
    Classic,
    /// 서브컬처 애니 셀셰이딩: 밝고 맑은 전면부 + 선명한 음영 단절.
    Anime,
    /// 2010년대 미연시·비주얼노벨 소프트 에어브러시 그라데이션 + 따뜻한 반사광 + 세필 색선.
    Vn,
    /// 파스텔 수채·색연필 일러스트: 라벤더/하늘 틴트 투명 음영 + 수채 종이 입자감 + 옅은 색연필 선.
    Watercolor,
    /// 모던 플랫 2단 셀애니: 칼같이 떨어지는 평면 음영 단절 + 맑은 역광 림 + 극세필 미니멀 선화.
    Cel,
    /// 스트릿·VTuber 고대비 그래픽 팝: 깊은 명암 대비 + 예리한 스페큘러 + 실버 림 + 굵직한 잉크선.
    Pop,
    /// 하이키 에어리 파스텔 글로우: 빛을 머금은 밝은 노출 + 연보라 음영 + 역광 헤일로 블룸 + 옅은 파스텔 선화.
    Airy,
    /// 그래픽 누아르·사이버 쿠노이치 잉크 셀: 굵고 깊은 칠흑 그림자 블록 + 네온 핑크/마젠타 역광 림 + 글로시 라텍스 스페큘러.
    Noir,
    /// 모던 하이디테일 가챠·네오와후: 초극세 컬러 슬레이트 선화 + 청명한 셀-페인팅 하이브리드 + 아이스 페리윙클 음영 + 보석 하이라이트.
    Gacha,
}

impl ShadeStyle {
    pub const NAMES: [&str; 9] = [
        "classic",
        "anime",
        "vn",
        "watercolor",
        "cel",
        "pop",
        "airy",
        "noir",
        "gacha",
    ];

    #[must_use]
    pub fn from_name(s: &str) -> Option<Self> {
        Some(match s {
            "classic" => Self::Classic,
            "anime" => Self::Anime,
            "vn" => Self::Vn,
            "watercolor" => Self::Watercolor,
            "cel" => Self::Cel,
            "pop" => Self::Pop,
            "airy" => Self::Airy,
            "noir" => Self::Noir,
            "gacha" => Self::Gacha,
            _ => return None,
        })
    }

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Anime => "anime",
            Self::Vn => "vn",
            Self::Watercolor => "watercolor",
            Self::Cel => "cel",
            Self::Pop => "pop",
            Self::Airy => "airy",
            Self::Noir => "noir",
            Self::Gacha => "gacha",
        }
    }
}

/// 머리카락·의상 높이별 그라데이션 틴트 (예: 백발 끝부분 벚꽃 핑크 그라데이션).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tint {
    pub ramp: String,
    /// ×10 — 틴트 시작 높이 z0 (t = 0).
    pub z0: i32,
    /// ×10 — 틴트 최대 높이 z1 (t = 1). z0 > z1 이면 아래쪽으로 갈수록 물든다.
    pub z1: i32,
    pub color: [u8; 4],
    /// ×10 — 강도 (0..=10 → 0.0..=1.0).
    pub strength: i32,
    pub line: usize,
}

/// 머리카락 엔젤링(이방성 가로 광택 띠) 설정.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gloss {
    pub ramp: String,
    /// ×10 — 광택 띠 중심 높이 z.
    pub z_center: i32,
    /// ×10 — 광택 띠 반폭.
    pub z_half: i32,
    pub line: usize,
}

/// 3D 표면 투영 데칼 (2D `part` 픽셀아트를 3D 구면 또는 원통 곡면에 UV 투영).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DecalKind {
    /// 구면 투영 (`decal <ramp> <part> cx cy cz lon_deg lat_deg [lat_off_deg]`).
    Spherical {
        cx: i32,
        cy: i32,
        cz: i32,
        lon_span: i32,
        lat_span: i32,
        lat_off: i32,
    },
    /// 원통 360° 래핑 (`cyl_decal <ramp> <part> cx cy z0 z1 [repeats]`).
    Cylindrical {
        cx: i32,
        cy: i32,
        z0: i32,
        z1: i32,
        repeats: i32,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decal {
    pub ramp: String,
    pub part: String,
    pub kind: DecalKind,
    pub line: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prim {
    pub kind: Kind,
    pub ramp: String,
    /// ×10 정수.
    pub args: Vec<i32>,
    pub line: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    /// 도.
    pub yaw: i32,
    /// 도.
    pub pitch: i32,
    pub ox: i32,
    pub oy: i32,
    /// ×10 — 10 이면 모형 1 = 1픽셀.
    pub scale: i32,
    /// ×10 — 도형끼리 부드럽게 합치는 폭. 0 이면 딱 붙인다.
    pub smooth: i32,
    /// ×10 — 겹침 윤곽 깊이 차. 0 이면 긋지 않는다.
    pub contour: i32,
    /// 블렌딩 모드 (기본 `All`).
    pub blend: BlendMode,
    /// 셰이딩 화풍 (기본 `Classic`).
    pub style: ShadeStyle,
    /// ×10 — SDF 접촉 음영·셀프 섀도우 강도 (0 이면 끔).
    pub ao: i32,
    /// ×10 — 재질 경계 내부 선화(크리즈) 깊이 차 (0 이면 끔).
    pub crease: i32,
    /// 안티에일리어싱 32비트 RGBA 벡터-2.5D 모드 (0 = 기존 도트 팔레트, 2~4 = 적응형 N×N 서브픽셀 MSAA!).
    pub aa: u8,
    /// ×10 — RGBA 모드에서 부드러운 재질별 컬러 잉크 외곽선 두께 (0 이면 끔).
    pub ink: i32,
    pub prims: Vec<Prim>,
    pub gloss: Vec<Gloss>,
    pub decals: Vec<Decal>,
    pub tints: Vec<Tint>,
}

/// `12.5` → 125. 소수 둘째 자리부터는 반올림.
pub fn tenths(s: &str) -> Option<i32> {
    let v: f32 = s.parse().ok()?;
    v.is_finite().then(|| (v * 10.0).round() as i32)
}

fn show(v: i32) -> String {
    if v % 10 == 0 {
        (v / 10).to_string()
    } else {
        format!(
            "{}{}.{}",
            if v < 0 { "-" } else { "" },
            (v / 10).abs(),
            (v % 10).abs()
        )
    }
}

impl fmt::Display for Model {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "model {} {} {} {}",
            self.yaw, self.pitch, self.ox, self.oy
        )?;
        if self.scale != 10 {
            write!(f, " scale {}", show(self.scale))?;
        }
        if self.smooth != 0 {
            write!(f, " smooth {}", show(self.smooth))?;
        }
        if self.contour != 0 {
            write!(f, " contour {}", show(self.contour))?;
        }
        if self.blend == BlendMode::Material {
            write!(f, " blend material")?;
        }
        if self.style != ShadeStyle::Classic {
            write!(f, " style {}", self.style.name())?;
        }
        if self.ao != 0 {
            write!(f, " ao {}", show(self.ao))?;
        }
        if self.crease != 0 {
            write!(f, " crease {}", show(self.crease))?;
        }
        if self.aa != 0 {
            write!(f, " aa {}", self.aa)?;
        }
        if self.ink != 0 {
            write!(f, " ink {}", show(self.ink))?;
        }
        writeln!(f)?;
        for p in &self.prims {
            let args: Vec<String> = p.args.iter().map(|&v| show(v)).collect();
            writeln!(f, "    {} {} {}", p.kind.name(), p.ramp, args.join(" "))?;
        }
        for g in &self.gloss {
            writeln!(
                f,
                "    gloss {} {} {}",
                g.ramp,
                show(g.z_center),
                show(g.z_half)
            )?;
        }
        for t in &self.tints {
            writeln!(
                f,
                "    tint {} {} {} #{:02x}{:02x}{:02x} {}",
                t.ramp,
                show(t.z0),
                show(t.z1),
                t.color[0],
                t.color[1],
                t.color[2],
                show(t.strength)
            )?;
        }
        for d in &self.decals {
            match d.kind {
                DecalKind::Spherical {
                    cx,
                    cy,
                    cz,
                    lon_span,
                    lat_span,
                    lat_off,
                } => writeln!(
                    f,
                    "    decal {} {} {} {} {} {} {} {}",
                    d.ramp,
                    d.part,
                    show(cx),
                    show(cy),
                    show(cz),
                    show(lon_span),
                    show(lat_span),
                    show(lat_off)
                )?,
                DecalKind::Cylindrical {
                    cx,
                    cy,
                    z0,
                    z1,
                    repeats,
                } => writeln!(
                    f,
                    "    cyl_decal {} {} {} {} {} {} {}",
                    d.ramp,
                    d.part,
                    show(cx),
                    show(cy),
                    show(z0),
                    show(z1),
                    show(repeats)
                )?,
            }
        }
        write!(f, "end")
    }
}

type V3 = [f32; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn len(a: V3) -> f32 {
    dot(a, a).sqrt()
}
fn scale(a: V3, k: f32) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn norm(a: V3) -> V3 {
    let l = len(a);
    if l > 0.0 { scale(a, 1.0 / l) } else { a }
}

/// 계산용 도형 — 수를 f32 로 풀어 둔 것.
#[derive(Clone)]
enum Sdf {
    Sphere(V3, f32),
    Ellipsoid(V3, V3),
    Cone(V3, V3, f32, f32),
    Capped(V3, V3, f32, f32),
    Box {
        c: V3,
        h: V3,
        cos: f32,
        sin: f32,
        round: f32,
        tcos: f32,
        tsin: f32,
    },
    Ribbon {
        pts: [V3; 7],
        rads: [f32; 7],
        bc: V3,
        br: f32,
    },
}

impl Sdf {
    fn of(p: &Prim) -> Self {
        let a: Vec<f32> = p.args.iter().map(|&v| v as f32 / 10.0).collect();
        let at = |i: usize| a.get(i).copied().unwrap_or(0.0);
        match p.kind {
            Kind::Sphere => Self::Sphere([at(0), at(1), at(2)], at(3)),
            Kind::Ellipsoid => Self::Ellipsoid(
                [at(0), at(1), at(2)],
                [at(3).max(0.01), at(4).max(0.01), at(5).max(0.01)],
            ),
            Kind::Capsule => Self::Cone(
                [at(0), at(1), at(2)],
                [at(3), at(4), at(5)],
                at(6),
                if a.len() > 7 { at(7) } else { at(6) },
            ),
            Kind::Cone => Self::Capped(
                [at(0), at(1), at(2)],
                [at(3), at(4), at(5)],
                at(6).max(0.0),
                at(7).max(0.0),
            ),
            Kind::Box => {
                let (r, t) = (at(6).to_radians(), at(8).to_radians());
                Self::Box {
                    c: [at(0), at(1), at(2)],
                    h: [at(3), at(4), at(5)],
                    cos: r.cos(),
                    sin: r.sin(),
                    round: at(7),
                    tcos: t.cos(),
                    tsin: t.sin(),
                }
            }
            Kind::Ribbon => {
                let p0 = [at(0), at(1), at(2)];
                let p1 = [at(3), at(4), at(5)];
                let p2 = [at(6), at(7), at(8)];
                let r0 = at(9).max(0.05);
                let r1 = at(10).max(0.05);
                let mut pts = [[0.0; 3]; 7];
                let mut rads = [0.0; 7];
                for i in 0..7 {
                    let t = i as f32 / 6.0;
                    let mt = 1.0 - t;
                    pts[i] = [
                        mt * mt * p0[0] + 2.0 * mt * t * p1[0] + t * t * p2[0],
                        mt * mt * p0[1] + 2.0 * mt * t * p1[1] + t * t * p2[1],
                        mt * mt * p0[2] + 2.0 * mt * t * p1[2] + t * t * p2[2],
                    ];
                    rads[i] = r0 * mt + r1 * t;
                }
                let mut bc = [0.0; 3];
                for pt in &pts {
                    bc = add(bc, scale(*pt, 1.0 / 7.0));
                }
                let mut br = 0.0_f32;
                for (pt, &rd) in pts.iter().zip(&rads) {
                    br = br.max(len(sub(*pt, bc)) + rd);
                }
                Self::Ribbon { pts, rads, bc, br }
            }
        }
    }

    fn dist(&self, p: V3) -> f32 {
        match *self {
            Self::Sphere(c, r) => len(sub(p, c)) - r,
            Self::Ellipsoid(c, r) => {
                let q = sub(p, c);
                let k0 = len([q[0] / r[0], q[1] / r[1], q[2] / r[2]]);
                let k1 = len([
                    q[0] / (r[0] * r[0]),
                    q[1] / (r[1] * r[1]),
                    q[2] / (r[2] * r[2]),
                ]);
                if k1 <= f32::EPSILON {
                    -r[0].min(r[1]).min(r[2])
                } else {
                    k0 * (k0 - 1.0) / k1
                }
            }
            Self::Cone(a, b, r1, r2) => round_cone(p, a, b, r1, r2),
            Self::Capped(a, b, ra, rb) => capped_cone(p, a, b, ra, rb),
            Self::Box {
                c,
                h,
                cos,
                sin,
                round,
                tcos,
                tsin,
            } => {
                let d = sub(p, c);
                // 상자 쪽으로 되돌린다 (-rot), 그다음 기울기를 편다.
                let r = [cos * d[0] + sin * d[1], -sin * d[0] + cos * d[1], d[2]];
                let q = [tcos * r[0] + tsin * r[2], r[1], -tsin * r[0] + tcos * r[2]];
                let e = [
                    q[0].abs() - h[0] + round,
                    q[1].abs() - h[1] + round,
                    q[2].abs() - h[2] + round,
                ];
                len([e[0].max(0.0), e[1].max(0.0), e[2].max(0.0)])
                    + e[0].max(e[1]).max(e[2]).min(0.0)
                    - round
            }
            Self::Ribbon { pts, rads, bc, br } => {
                let bd = len(sub(p, bc)) - br;
                if bd > 3.0 {
                    return bd;
                }
                let mut d = f32::MAX;
                for i in 0..6 {
                    d = d.min(round_cone(p, pts[i], pts[i + 1], rads[i], rads[i + 1]));
                }
                d
            }
        }
    }

    /// 경계 구 (중심, 반지름).
    fn bound(&self) -> (V3, f32) {
        match *self {
            Self::Sphere(c, r) => (c, r),
            Self::Ellipsoid(c, r) => (c, r[0].max(r[1]).max(r[2])),
            Self::Cone(a, b, r1, r2) | Self::Capped(a, b, r1, r2) => {
                (scale(add(a, b), 0.5), len(sub(b, a)) * 0.5 + r1.max(r2))
            }
            Self::Box { c, h, .. } => (c, len(h)),
            Self::Ribbon { bc, br, .. } => (bc, br),
        }
    }
}

/// 양 끝 반지름이 다른 캡슐 (Inigo Quilez, round cone).
fn round_cone(p: V3, a: V3, b: V3, r1: f32, r2: f32) -> f32 {
    let ba = sub(b, a);
    let l2 = dot(ba, ba);
    if l2 < 1e-6 {
        return len(sub(p, a)) - r1.max(r2);
    }
    let rr = r1 - r2;
    let a2 = l2 - rr * rr;
    let il2 = 1.0 / l2;
    let pa = sub(p, a);
    let y = dot(pa, ba);
    let z = y - l2;
    let xv = sub(scale(pa, l2), scale(ba, y));
    let x2 = dot(xv, xv);
    let y2 = y * y * l2;
    let z2 = z * z * l2;
    let k = rr.signum() * rr * rr * x2;
    if z.signum() * a2 * z2 > k {
        return (x2 + z2).sqrt() * il2 - r2;
    }
    if y.signum() * a2 * y2 < k {
        return (x2 + y2).sqrt() * il2 - r1;
    }
    ((x2 * a2 * il2).sqrt() + y * rr) * il2 - r1
}

/// 양 끝이 평평한 원뿔대 (Inigo Quilez, capped cone).
fn capped_cone(p: V3, a: V3, b: V3, ra: f32, rb: f32) -> f32 {
    let ba = sub(b, a);
    let baba = dot(ba, ba);
    if baba < 1e-6 {
        return len(sub(p, a)) - ra.max(rb);
    }
    let pa = sub(p, a);
    let papa = dot(pa, pa);
    let paba = dot(pa, ba) / baba;
    let x = (papa - paba * paba * baba).max(0.0).sqrt();
    let rba = rb - ra;
    let cax = (x - if paba < 0.5 { ra } else { rb }).max(0.0);
    let cay = (paba - 0.5).abs() - 0.5;
    let k = rba * rba + baba;
    let f = ((rba * (x - ra) + paba * baba) / k).clamp(0.0, 1.0);
    let cbx = x - ra - f * rba;
    let cby = paba - f;
    let s = if cbx < 0.0 && cay < 0.0 { -1.0 } else { 1.0 };
    s * (cax * cax + cay * cay * baba)
        .min(cbx * cbx + cby * cby * baba)
        .sqrt()
}

fn smin(a: f32, b: f32, k: f32) -> f32 {
    if k <= 0.0 {
        return a.min(b);
    }
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

struct Scene {
    sdfs: Vec<Sdf>,
    /// 같은 재질(램프)끼리 묶은 그룹. `BlendMode::Material` 에서 그룹 내부만 `smin` 으로 합친다.
    groups: Vec<Vec<usize>>,
    /// 각 도형의 재질 ID.
    mat_ids: Vec<usize>,
    smooth: f32,
    blend: BlendMode,
}

impl Scene {
    fn dist(&self, p: V3) -> f32 {
        match self.blend {
            BlendMode::All => self
                .sdfs
                .iter()
                .fold(f32::MAX, |acc, s| smin(acc, s.dist(p), self.smooth)),
            BlendMode::Material => {
                let mut best = f32::MAX;
                for grp in &self.groups {
                    let mut gd = f32::MAX;
                    for &idx in grp {
                        gd = smin(gd, self.sdfs[idx].dist(p), self.smooth);
                    }
                    if gd < best {
                        best = gd;
                    }
                }
                best
            }
        }
    }

    /// 그 자리에서 가장 가까운 도형 — 재질.
    fn nearest(&self, p: V3) -> usize {
        match self.blend {
            BlendMode::All => self
                .sdfs
                .iter()
                .enumerate()
                .min_by(|a, b| a.1.dist(p).total_cmp(&b.1.dist(p)))
                .map_or(0, |(i, _)| i),
            BlendMode::Material => {
                let mut best_d = f32::MAX;
                let mut best_idx = 0;
                for grp in &self.groups {
                    let mut gd = f32::MAX;
                    let mut rep = grp[0];
                    let mut rep_d = f32::MAX;
                    for &idx in grp {
                        let d = self.sdfs[idx].dist(p);
                        if d < rep_d {
                            rep_d = d;
                            rep = idx;
                        }
                        gd = smin(gd, d, self.smooth);
                    }
                    if gd < best_d {
                        best_d = gd;
                        best_idx = rep;
                    }
                }
                best_idx
            }
        }
    }

    fn normal(&self, p: V3) -> V3 {
        let e = 0.05;
        norm([
            self.dist([p[0] + e, p[1], p[2]]) - self.dist([p[0] - e, p[1], p[2]]),
            self.dist([p[0], p[1] + e, p[2]]) - self.dist([p[0], p[1] - e, p[2]]),
            self.dist([p[0], p[1], p[2] + e]) - self.dist([p[0], p[1], p[2] - e]),
        ])
    }

    /// SDF 접촉 음영(AO) + 광원 방향 셀프 섀도우(앞머리 그림자·턱 아래 그림자 등).
    fn occlusion(&self, p: V3, n: V3, light: V3) -> f32 {
        let mut ao = 0.0_f32;
        for &(d, w) in &[(0.8, 0.35), (1.8, 0.35), (3.2, 0.20), (5.0, 0.10)] {
            let sd = self.dist(add(p, scale(n, d)));
            ao += ((d - sd) / d).clamp(0.0, 1.0) * w;
        }
        // 광원 방향 짧은 캐스트 섀도우 (앞머리→이마, 치마→다리, 턱→목)
        let mut cast = 0.0_f32;
        for &(d, w) in &[(1.4, 0.45), (2.8, 0.35), (4.6, 0.20)] {
            let sd = self.dist(add(p, scale(light, d)));
            if sd < 0.35 {
                cast += ((0.35 - sd) / 0.9).clamp(0.0, 1.0) * w;
            }
        }
        (ao * 0.65 + cast * 0.75).clamp(0.0, 1.0)
    }
}

/// 화면 기준 빛 (오른쪽·위·보는 사람 쪽 성분) — 왼쪽 위 앞에서.
const LIGHT: V3 = [-1.0, 1.0, 0.9];

/// 모형을 그린다 (기존 호출부 호환용 래퍼).
pub fn render(bm: &mut Bitmap, m: &Model, ramps: &[Vec<u8>]) {
    let pal = Palette::default();
    render_with_decals(bm, &pal, m, ramps, &[]);
}

/// 모형을 그린다 — 2D `part` 비트맵(도트 또는 32비트 벡터 RGBA)을 3D 표면에 투영하는 `decal_maps` 를 함께 받는다.
pub fn render_with_decals(
    bm: &mut Bitmap,
    pal: &Palette,
    m: &Model,
    ramps: &[Vec<u8>],
    decal_maps: &[Bitmap],
) {
    if m.prims.is_empty() {
        return;
    }
    let mut mat_names: Vec<&str> = Vec::new();
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut mat_ids: Vec<usize> = Vec::with_capacity(m.prims.len());
    for (idx, p) in m.prims.iter().enumerate() {
        let mid = match mat_names.iter().position(|&n| n == p.ramp) {
            Some(id) => id,
            None => {
                let id = mat_names.len();
                mat_names.push(&p.ramp);
                groups.push(Vec::new());
                id
            }
        };
        groups[mid].push(idx);
        mat_ids.push(mid);
    }

    let scene = Scene {
        sdfs: m.prims.iter().map(Sdf::of).collect(),
        groups,
        mat_ids,
        smooth: m.smooth as f32 / 10.0,
        blend: m.blend,
    };
    let px_per_unit = (m.scale as f32 / 10.0).max(0.01);
    let (yaw, pitch) = ((m.yaw as f32).to_radians(), (m.pitch as f32).to_radians());

    // 지면 틀(gx = 화면 오른쪽, gy = 화면 안쪽, z = 위)에서의 카메라 축.
    let right: V3 = [1.0, 0.0, 0.0];
    let up: V3 = [0.0, pitch.sin(), pitch.cos()];
    let fwd: V3 = [0.0, pitch.cos(), -pitch.sin()];
    // 지면 틀 → 모형 틀: 모형은 +X 를 보고, yaw 만큼 돌아가 있다. 되돌린다 (-yaw).
    let (c, s) = (yaw.cos(), yaw.sin());
    let to_model = |v: V3| [c * v[0] + s * v[1], -s * v[0] + c * v[1], v[2]];
    let (r_m, u_m, f_m) = (to_model(right), to_model(up), to_model(fwd));
    let view_dir = scale(f_m, -1.0);
    let light = norm(add(
        add(scale(r_m, LIGHT[0]), scale(u_m, LIGHT[1])),
        scale(f_m, -LIGHT[2]),
    ));

    // 경계 구 — 광선이 이 안에서만 걷는다.
    let (bc, br) = {
        let bounds: Vec<(V3, f32)> = scene.sdfs.iter().map(Sdf::bound).collect();
        let n = bounds.len() as f32;
        let c = bounds
            .iter()
            .fold([0.0; 3], |acc, (p, _)| add(acc, scale(*p, 1.0 / n)));
        let r = bounds
            .iter()
            .map(|(p, r)| len(sub(*p, c)) + r)
            .fold(0.0_f32, f32::max)
            + scene.smooth;
        (c, r)
    };

    if m.aa >= 2 {
        render_rgba_aa(
            bm,
            pal,
            m,
            &scene,
            ramps,
            decal_maps,
            (r_m, u_m, f_m, view_dir, light, bc, br, px_per_unit),
        );
        return;
    }

    let ao_strength = m.ao as f32 / 10.0;
    let (w, h) = (bm.width() as i32, bm.height() as i32);
    // 픽셀마다 (깊이, 도형, 램프 단계, 데칼 덮어쓰기 색)
    #[derive(Clone, Copy)]
    struct Hit {
        t: f32,
        i: usize,
        step: usize,
        decal: Option<u8>,
    }
    let mut hits: Vec<Option<Hit>> = vec![None; (w * h).max(0) as usize];

    for py in 0..h {
        for px in 0..w {
            let sx = (px as f32 + 0.5 - m.ox as f32) / px_per_unit;
            let sy = (m.oy as f32 - (py as f32 + 0.5)) / px_per_unit;
            let base = add(scale(r_m, sx), scale(u_m, sy));
            // 경계 구와 만나는 구간
            let oc = sub(base, bc);
            let b = dot(oc, f_m);
            let disc = b * b - (dot(oc, oc) - br * br);
            if disc < 0.0 {
                continue;
            }
            let (mut t, t1) = (-b - disc.sqrt(), -b + disc.sqrt());
            let mut hit = None;
            for _ in 0..160 {
                let p = add(base, scale(f_m, t));
                let d = scene.dist(p);
                if d < 0.01 {
                    hit = Some((t, p));
                    break;
                }
                t += d.max(0.01);
                if t > t1 {
                    break;
                }
            }
            let Some((t, p)) = hit else { continue };
            let i = scene.nearest(p);
            let n_steps = ramps[i].len().max(1);
            let normal = scene.normal(p);
            let lambert = dot(normal, light);
            let mut step = match m.style {
                ShadeStyle::Classic => {
                    let half = 0.5 + 0.5 * lambert;
                    (((1.0 - half) * n_steps as f32).floor() as usize).min(n_steps - 1)
                }
                ShadeStyle::Anime
                | ShadeStyle::Vn
                | ShadeStyle::Watercolor
                | ShadeStyle::Cel
                | ShadeStyle::Pop
                | ShadeStyle::Airy
                | ShadeStyle::Noir
                | ShadeStyle::Gacha => {
                    let occ = if ao_strength > 0.0 {
                        scene.occlusion(p, normal, light) * ao_strength
                    } else {
                        0.0
                    };
                    // 맑고 밝은 전면부 + 선명한 2~3단 셀 음영 커브
                    let lit = (0.60 + 0.40 * lambert - occ * 0.44).clamp(0.0, 1.0);
                    if n_steps >= 5 {
                        if lit > 0.78 {
                            0
                        } else if lit > 0.46 {
                            1
                        } else if lit > 0.27 {
                            2
                        } else if lit > 0.13 {
                            3
                        } else {
                            4
                        }
                    } else {
                        (((1.0 - lit) * n_steps as f32).floor() as usize).min(n_steps - 1)
                    }
                }
            };

            // 머리카락 엔젤링(이방성 가로 광택 띠)
            let prim_ramp = m.prims[i].ramp.as_str();
            for g in &m.gloss {
                if g.ramp == prim_ramp {
                    let zc = g.z_center as f32 / 10.0;
                    let zh = (g.z_half as f32 / 10.0).max(0.1);
                    let dz = (p[2] - zc).abs();
                    let nv = dot(normal, view_dir);
                    if dz <= zh && nv > 0.25 && normal[2] > -0.15 && normal[2] < 0.78 {
                        let ang = p[1].atan2(p[0]);
                        // 자연스럽게 끊어지는 서브컬처 엔젤링 마디
                        if (ang * 3.0).cos() > -0.25 {
                            step = 0;
                        }
                    }
                }
            }

            // 3D 구면·원통 표면 UV 투영 데칼 (2D part 를 3D 표면에 직접 매핑!)
            let mut decal_key = None;
            for (di, d) in m.decals.iter().enumerate() {
                if d.ramp != prim_ramp {
                    continue;
                }
                let Some(dmap) = decal_maps.get(di) else {
                    continue;
                };
                let (dw, dh) = (dmap.width() as f32, dmap.height() as f32);
                if dw <= 0.0 || dh <= 0.0 {
                    continue;
                }
                let uv = match d.kind {
                    DecalKind::Spherical {
                        cx,
                        cy,
                        cz,
                        lon_span,
                        lat_span,
                        lat_off,
                    } => {
                        let v = [
                            p[0] - cx as f32 / 10.0,
                            p[1] - cy as f32 / 10.0,
                            p[2] - cz as f32 / 10.0,
                        ];
                        let lon = v[1].atan2(v[0]).to_degrees();
                        let lat = v[2].atan2(v[0].hypot(v[1])).to_degrees();
                        let ls = (lon_span as f32 / 10.0).max(1.0);
                        let ts = (lat_span as f32 / 10.0).max(1.0);
                        let lo = lat_off as f32 / 10.0;
                        let u = 0.5 + lon / ls;
                        let vv = 0.5 - (lat - lo) / ts;
                        ((0.0..1.0).contains(&u) && (0.0..1.0).contains(&vv)).then_some((u, vv))
                    }
                    DecalKind::Cylindrical {
                        cx,
                        cy,
                        z0,
                        z1,
                        repeats,
                    } => {
                        let vx = p[0] - cx as f32 / 10.0;
                        let vy = p[1] - cy as f32 / 10.0;
                        let za = z0 as f32 / 10.0;
                        let zb = z1 as f32 / 10.0;
                        if p[2] >= za && p[2] <= zb && zb > za {
                            let rep = (repeats as f32 / 10.0).max(1.0);
                            let ang = (vy.atan2(vx) / std::f32::consts::TAU + 1.0) % 1.0;
                            let u = (ang * rep) % 1.0;
                            let vv = ((zb - p[2]) / (zb - za)).clamp(0.0, 0.9999);
                            Some((u, vv))
                        } else {
                            None
                        }
                    }
                };
                if let Some((u, vv)) = uv {
                    let tx = ((u * dw).floor() as i32).clamp(0, dmap.width() as i32 - 1);
                    let ty = ((vv * dh).floor() as i32).clamp(0, dmap.height() as i32 - 1);
                    if let Some(k) = dmap.get(tx, ty)
                        && k != b'.'
                        && k != b'~'
                    {
                        decal_key = Some(k);
                    }
                }
            }

            hits[(py * w + px) as usize] = Some(Hit {
                t,
                i,
                step,
                decal: decal_key,
            });
        }
    }

    let contour = m.contour as f32 / 10.0;
    let crease = m.crease as f32 / 10.0;
    let at = |x: i32, y: i32, hits: &[Option<Hit>]| {
        (x >= 0 && y >= 0 && x < w && y < h)
            .then(|| hits[(y * w + x) as usize])
            .flatten()
    };
    if contour > 0.0 || crease > 0.0 {
        let src = hits.clone();
        for py in 0..h {
            for px in 0..w {
                let Some(mut cur) = src[(py * w + px) as usize] else {
                    continue;
                };
                if cur.decal.is_some() {
                    continue;
                }
                let mut hit_contour = false;
                let mut hit_crease = false;
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    if let Some(nb) = at(px + dx, py + dy, &src) {
                        if contour > 0.0 && nb.t < cur.t - contour {
                            hit_contour = true;
                        } else if crease > 0.0
                            && scene.mat_ids[nb.i] != scene.mat_ids[cur.i]
                            && nb.t < cur.t - crease
                        {
                            hit_crease = true;
                        }
                    }
                }
                if hit_contour {
                    cur.step = ramps[cur.i].len().saturating_sub(1);
                    hits[(py * w + px) as usize] = Some(cur);
                } else if hit_crease {
                    let max_s = ramps[cur.i].len().saturating_sub(1);
                    cur.step = (cur.step + 2).min(max_s);
                    hits[(py * w + px) as usize] = Some(cur);
                }
            }
        }
    }
    // 외톨이 명암 점 정리 — 8방향 이웃에 같은 재질·같은 단계가 없고 같은 재질 이웃은 있으면, 그 이웃들의
    // 가장 흔한 단계로. 데칼 픽셀(눈동자·속눈썹·체크무늬)은 그대로 보존한다.
    let src = hits.clone();
    for py in 0..h {
        for px in 0..w {
            let Some(mut cur) = src[(py * w + px) as usize] else {
                continue;
            };
            if cur.decal.is_some() {
                continue;
            }
            let mut counts = vec![0u32; ramps[cur.i].len().max(1)];
            let mut alone = true;
            for (dx, dy) in [
                (-1, -1),
                (0, -1),
                (1, -1),
                (-1, 0),
                (1, 0),
                (-1, 1),
                (0, 1),
                (1, 1),
            ] {
                if let Some(nb) = at(px + dx, py + dy, &src)
                    && nb.i == cur.i
                    && nb.decal.is_none()
                {
                    alone &= nb.step != cur.step;
                    let last = counts.len() - 1;
                    counts[nb.step.min(last)] += 1;
                }
            }
            let best = (0..counts.len()).max_by_key(|&k| (counts[k], std::cmp::Reverse(k)));
            if alone && let Some(k) = best.filter(|&k| counts[k] > 0) {
                cur.step = k;
                hits[(py * w + px) as usize] = Some(cur);
            }
        }
    }
    for py in 0..h {
        for px in 0..w {
            if let Some(cur) = hits[(py * w + px) as usize] {
                if let Some(dk) = cur.decal {
                    bm.set(px, py, dk);
                } else if let Some(&key) = ramps[cur.i].get(cur.step) {
                    bm.set(px, py, key);
                }
            }
        }
    }
}

fn lerp_rgb(a: [u8; 4], b: [u8; 4], t: f32) -> [u8; 4] {
    let t = t.clamp(0.0, 1.0);
    let mt = 1.0 - t;
    [
        (a[0] as f32 * mt + b[0] as f32 * t).round() as u8,
        (a[1] as f32 * mt + b[1] as f32 * t).round() as u8,
        (a[2] as f32 * mt + b[2] as f32 * t).round() as u8,
        255,
    ]
}

fn over_rgba(dst: [u8; 4], src: [u8; 4]) -> [u8; 4] {
    let sa = src[3] as f32 / 255.0;
    if sa <= 0.0 {
        return dst;
    }
    if sa >= 1.0 {
        return src;
    }
    let da = dst[3] as f32 / 255.0;
    let oa = sa + da * (1.0 - sa);
    if oa <= 1e-6 {
        return [0, 0, 0, 0];
    }
    let mix = |sc: u8, dc: u8| -> u8 {
        ((sc as f32 * sa + dc as f32 * da * (1.0 - sa)) / oa)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    [
        mix(src[0], dst[0]),
        mix(src[1], dst[1]),
        mix(src[2], dst[2]),
        (oa * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

fn sample_bilerp(dmap: &Bitmap, pal: &Palette, u: f32, v: f32) -> [u8; 4] {
    let (dw, dh) = (dmap.width() as f32, dmap.height() as f32);
    let fx = (u * dw - 0.5).clamp(0.0, (dw - 1.0).max(0.0));
    let fy = (v * dh - 0.5).clamp(0.0, (dh - 1.0).max(0.0));
    let x0 = fx.floor() as u32;
    let y0 = fy.floor() as u32;
    let x1 = (x0 + 1).min(dmap.width().saturating_sub(1));
    let y1 = (y0 + 1).min(dmap.height().saturating_sub(1));
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;
    let get = |x, y| dmap.pixel_rgba(x, y, pal).unwrap_or([0, 0, 0, 0]);
    let c00 = get(x0, y0);
    let c10 = get(x1, y0);
    let c01 = get(x0, y1);
    let c11 = get(x1, y1);
    let w00 = (1.0 - tx) * (1.0 - ty);
    let w10 = tx * (1.0 - ty);
    let w01 = (1.0 - tx) * ty;
    let w11 = tx * ty;
    let a = c00[3] as f32 * w00 + c10[3] as f32 * w10 + c01[3] as f32 * w01 + c11[3] as f32 * w11;
    if a <= 0.5 {
        return [0, 0, 0, 0];
    }
    let ch = |k: usize| -> u8 {
        let num = c00[k] as f32 * c00[3] as f32 * w00
            + c10[k] as f32 * c10[3] as f32 * w10
            + c01[k] as f32 * c01[3] as f32 * w01
            + c11[k] as f32 * c11[3] as f32 * w11;
        (num / a).round().clamp(0.0, 255.0) as u8
    };
    [ch(0), ch(1), ch(2), a.round().clamp(0.0, 255.0) as u8]
}

/// 벡터 + 2.5D 하이브리드 렌더링: 적응형 서브픽셀 MSAA + 32비트 RGBA 벡터 데칼 + 컬러 벡터 잉크선!
#[allow(clippy::too_many_arguments)]
fn render_rgba_aa(
    bm: &mut Bitmap,
    pal: &Palette,
    m: &Model,
    scene: &Scene,
    ramps: &[Vec<u8>],
    decal_maps: &[Bitmap],
    cam: (V3, V3, V3, V3, V3, V3, f32, f32),
) {
    let (r_m, u_m, f_m, view_dir, light, bc, br, px_per_unit) = cam;
    let (w, h) = (bm.width() as i32, bm.height() as i32);
    let ao_strength = m.ao as f32 / 10.0;
    let aa_n = m.aa.clamp(2, 4) as i32;

    // 램프별 RGBA 테이블 미리 풀어두기
    let ramp_rgbas: Vec<Vec<[u8; 4]>> = ramps
        .iter()
        .map(|rk| {
            rk.iter()
                .map(|&k| pal.get(k).map_or([0, 0, 0, 0], |c| c.normalized().0))
                .collect()
        })
        .collect();

    // 화풍별 재질 컬러 잉크 색 & 선화 강도 (수채/에어리는 옅은 파스텔 색선, 팝/누아르는 굵고 짙은 잉크, 가챠는 초극세 컬러선!)
    let (ink_alpha_max, contour_alpha, crease_alpha) = match m.style {
        ShadeStyle::Watercolor => (205.0_f32, 0.56_f32, 0.34_f32),
        ShadeStyle::Airy => (162.0_f32, 0.44_f32, 0.22_f32),
        ShadeStyle::Cel => (228.0_f32, 0.66_f32, 0.38_f32),
        ShadeStyle::Vn => (222.0_f32, 0.62_f32, 0.36_f32),
        ShadeStyle::Pop => (255.0_f32, 0.88_f32, 0.60_f32),
        ShadeStyle::Noir => (255.0_f32, 0.94_f32, 0.68_f32),
        ShadeStyle::Gacha => (234.0_f32, 0.72_f32, 0.44_f32),
        ShadeStyle::Classic | ShadeStyle::Anime => (245.0_f32, 0.72_f32, 0.42_f32),
    };
    let ink_rgbas: Vec<[u8; 4]> = ramp_rgbas
        .iter()
        .map(|cols| {
            let base = cols.last().copied().unwrap_or([24, 16, 30, 255]);
            match m.style {
                ShadeStyle::Watercolor => {
                    // 따뜻한 세피아-라벤더 색연필·수채 색선 (윤곽이 뭉개지지 않되 부드럽고 따뜻한 톤)
                    let dark = [
                        (base[0] as f32 * 0.62).round() as u8,
                        (base[1] as f32 * 0.52).round() as u8,
                        (base[2] as f32 * 0.62).round() as u8,
                        255,
                    ];
                    lerp_rgb(dark, [132, 94, 120, 255], 0.34)
                }
                ShadeStyle::Airy => {
                    // 투명하게 녹아드는 연보라-라벤더 파스텔 색선
                    let soft = [
                        (base[0] as f32 * 0.76).round() as u8,
                        (base[1] as f32 * 0.74).round() as u8,
                        (base[2] as f32 * 0.86).round() as u8,
                        255,
                    ];
                    lerp_rgb(soft, [162, 160, 208, 255], 0.38)
                }
                ShadeStyle::Vn => {
                    // 2010년대 미연시 따뜻한 다크 플럼-브라운 세필 선화
                    [
                        (base[0] as f32 * 0.56).round() as u8,
                        (base[1] as f32 * 0.46).round() as u8,
                        (base[2] as f32 * 0.52).round() as u8,
                        255,
                    ]
                }
                ShadeStyle::Cel => {
                    // 모던 미니멀 쿨 차콜-퍼플 극세필 선화
                    [
                        (base[0] as f32 * 0.48).round() as u8,
                        (base[1] as f32 * 0.46).round() as u8,
                        (base[2] as f32 * 0.54).round() as u8,
                        255,
                    ]
                }
                ShadeStyle::Pop => {
                    // 고대비 스트릿/VTuber 딥 옵시디언 잉크선
                    [
                        (base[0] as f32 * 0.30).round() as u8,
                        (base[1] as f32 * 0.24).round() as u8,
                        (base[2] as f32 * 0.34).round() as u8,
                        255,
                    ]
                }
                ShadeStyle::Noir => {
                    // 그래픽 누아르 칠흑 코믹 잉크선
                    [
                        (base[0] as f32 * 0.16).round() as u8,
                        (base[1] as f32 * 0.12).round() as u8,
                        (base[2] as f32 * 0.20).round() as u8,
                        255,
                    ]
                }
                ShadeStyle::Gacha => {
                    // 모던 하이디테일 가챠 초극세 슬레이트-인디고 컬러 선화
                    let fine = [
                        (base[0] as f32 * 0.46).round() as u8,
                        (base[1] as f32 * 0.44).round() as u8,
                        (base[2] as f32 * 0.58).round() as u8,
                        255,
                    ];
                    lerp_rgb(fine, [66, 62, 108, 255], 0.22)
                }
                ShadeStyle::Classic | ShadeStyle::Anime => [
                    (base[0] as f32 * 0.56).round() as u8,
                    (base[1] as f32 * 0.52).round() as u8,
                    (base[2] as f32 * 0.60).round() as u8,
                    255,
                ],
            }
        })
        .collect();
    let half_vec = norm(add(light, view_dir));

    #[derive(Clone, Copy)]
    struct Sample {
        t: f32,
        i: usize,
        mat: usize,
        rgba: [u8; 4],
        has_decal: bool,
    }

    let trace = |fx: f32, fy: f32| -> Option<Sample> {
        let sx = (fx - m.ox as f32) / px_per_unit;
        let sy = (m.oy as f32 - fy) / px_per_unit;
        let base = add(scale(r_m, sx), scale(u_m, sy));
        let oc = sub(base, bc);
        let b = dot(oc, f_m);
        let disc = b * b - (dot(oc, oc) - br * br);
        if disc < 0.0 {
            return None;
        }
        let (mut t, t1) = (-b - disc.sqrt(), -b + disc.sqrt());
        let mut hit = None;
        for _ in 0..160 {
            let p = add(base, scale(f_m, t));
            let d = scene.dist(p);
            if d < 0.01 {
                hit = Some((t, p));
                break;
            }
            t += d.max(0.01);
            if t > t1 {
                break;
            }
        }
        let (t, p) = hit?;
        let i = scene.nearest(p);
        let cols = &ramp_rgbas[i];
        if cols.is_empty() {
            return None;
        }
        let normal = scene.normal(p);
        let lambert = dot(normal, light);
        let occ = if ao_strength > 0.0 {
            scene.occlusion(p, normal, light) * ao_strength
        } else {
            0.0
        };
        let nv = dot(normal, view_dir).clamp(0.0, 1.0);
        // 화풍별 셰이딩 커브 + 표면 질감 + 역광 림·스페큘러!
        let sample_smooth_ramp = |lit: f32| -> [u8; 4] {
            let pos = (1.0 - lit.clamp(0.0, 1.0)) * (cols.len() - 1) as f32;
            let i0 = (pos.floor() as usize).min(cols.len() - 1);
            let i1 = (i0 + 1).min(cols.len() - 1);
            lerp_rgb(cols[i0], cols[i1], pos - i0 as f32)
        };
        let mut col = match m.style {
            ShadeStyle::Vn => {
                // 2010년대 미연시/비주얼노벨: 부드러운 에어브러시 연속 그라데이션 + 실크 결 + 따뜻한 반사광
                let fiber = ((p[1].atan2(p[0]) * 26.0 + p[2] * 0.35).sin()) * 0.032;
                let lit = (0.58 + 0.42 * lambert - occ * 0.42 + fiber).clamp(0.0, 1.0);
                let mut c = sample_smooth_ramp(lit);
                // 중간 음영에 따뜻한 피치-로즈 반사광(에로게 채색의 은은한 혈색감)
                let mid_shadow = 1.0 - ((lit - 0.35).abs() / 0.28).clamp(0.0, 1.0);
                if mid_shadow > 0.0 {
                    c = lerp_rgb(c, [242, 204, 214, 255], mid_shadow * 0.13);
                }
                // 부드러운 상단 로즈-크림 림라이트
                if nv < 0.38 && normal[2] > 0.05 {
                    let rim = ((0.38 - nv) / 0.38).clamp(0.0, 1.0);
                    c = lerp_rgb(c, [255, 242, 246, 255], rim * rim * 0.28);
                }
                c
            }
            ShadeStyle::Watercolor => {
                // 판타지 파스텔 수채·색연필: 하이키 투명 워시 + 젖은 경계(Wet-edge) 안료 고임 + 라벤더 투명 그늘 + 따뜻한 크림 햇살 림
                let grain = (p[0] * 7.3 + p[1] * 5.7).sin() * (p[2] * 8.1 - p[0] * 4.3).cos();
                let lit = (0.66 + 0.36 * lambert - occ * 0.36 + grain * 0.042).clamp(0.0, 1.0);
                let mut c = sample_smooth_ramp(lit);
                // 수채화 터미네이터 젖은 경계(안료가 가장자리에 은은히 고임)
                let wet = 1.0 - ((lit - 0.48).abs() / 0.11).clamp(0.0, 1.0);
                if wet > 0.0 {
                    c = lerp_rgb(c, [186, 168, 224, 255], wet * 0.18);
                }
                // 어두운 그림자를 칙칙한 검정 대신 맑은 라벤더-퍼플 수채 워시로 틴트!
                if lit < 0.54 {
                    let sh = ((0.54 - lit) / 0.54).clamp(0.0, 1.0);
                    c = lerp_rgb(c, [196, 178, 234, 255], sh * 0.34);
                }
                // 따뜻한 햇살 크림 역광 림
                if nv <= 0.28 {
                    let rim = ((0.28 - nv) / 0.28).clamp(0.0, 1.0);
                    c = lerp_rgb(c, [255, 250, 238, 255], rim * 0.44);
                }
                c
            }
            ShadeStyle::Cel => {
                // 모던 플랫 2단 셀애니: 번짐 없는 칼같은 평면 음영 단절 + 맑은 화이트-크림 역광 림 컷!
                let lit = (0.60 + 0.40 * lambert - occ * 0.46).clamp(0.0, 1.0);
                let mut c = if cols.len() >= 5 {
                    if lit > 0.84 {
                        let u = ((lit - 0.84) / 0.015).clamp(0.0, 1.0);
                        lerp_rgb(cols[1], cols[0], u)
                    } else if lit > 0.42 {
                        cols[1]
                    } else if lit > 0.21 {
                        let u = ((0.42 - lit) / 0.015).clamp(0.0, 1.0);
                        lerp_rgb(cols[1], cols[2], u)
                    } else {
                        let u = ((0.21 - lit) / 0.015).clamp(0.0, 1.0);
                        lerp_rgb(cols[2], cols[3], u)
                    }
                } else {
                    sample_smooth_ramp(lit)
                };
                // 칼같이 잘리는 백라이트 림 컷
                if nv < 0.31 && normal[2] > -0.10 {
                    c = lerp_rgb(c, [255, 250, 252, 255], 0.40);
                }
                c
            }
            ShadeStyle::Pop => {
                // 스트릿·VTuber 고대비 그래픽 팝: 깊은 대비 + 날카로운 스페큘러 + 실버/아이스 엣지 림!
                let lit = (0.55 + 0.47 * lambert - occ * 0.54).clamp(0.0, 1.0);
                let mut c = if cols.len() >= 5 {
                    if lit > 0.78 {
                        let u = ((lit - 0.78) / 0.025).clamp(0.0, 1.0);
                        lerp_rgb(cols[1], cols[0], u)
                    } else if lit > 0.44 {
                        let u = ((0.78 - lit) / 0.34).clamp(0.0, 1.0);
                        lerp_rgb(cols[1], cols[2], u * 0.16)
                    } else if lit > 0.25 {
                        let u = ((0.44 - lit) / 0.025).clamp(0.0, 1.0);
                        lerp_rgb(cols[1], cols[2], u)
                    } else if lit > 0.13 {
                        let u = ((0.25 - lit) / 0.025).clamp(0.0, 1.0);
                        lerp_rgb(cols[2], cols[3], u)
                    } else {
                        let u = ((0.13 - lit) / 0.025).clamp(0.0, 1.0);
                        lerp_rgb(cols[3], cols[4], u)
                    }
                } else {
                    sample_smooth_ramp(lit)
                };
                // 날카로운 Blinn-Phong 그래픽 스페큘러 팝!
                let nh = dot(normal, half_vec).clamp(0.0, 1.0);
                if nh > 0.89 {
                    let sp = ((nh - 0.89) / 0.05).clamp(0.0, 1.0);
                    c = lerp_rgb(c, lerp_rgb(cols[0], [255, 255, 255, 255], 0.45), sp * 0.62);
                }
                // 검정 스트릿 의상을 또렷이 띄워주는 날카로운 실버 엣지 림라이트!
                if nv < 0.33 {
                    let rim = ((0.33 - nv) / 0.14).clamp(0.0, 1.0);
                    c = lerp_rgb(c, [230, 238, 255, 255], rim * 0.50);
                }
                c
            }
            ShadeStyle::Airy => {
                // 하이키 에어리 파스텔·라노벨 글로우: 환한 노출 + 투명한 연보라 그림자 + 강한 역광 헤일로!
                let lit = (0.72 + 0.32 * lambert - occ * 0.28).clamp(0.0, 1.0);
                let mut c = sample_smooth_ramp(lit);
                // 그림자마저 투명한 연보라-하늘빛으로 띄우기
                if lit < 0.62 {
                    let sh = ((0.62 - lit) / 0.62).clamp(0.0, 1.0);
                    c = lerp_rgb(c, [212, 218, 252, 255], sh * 0.24);
                }
                // 넓고 몽환적인 역광 프레넬 화이트-아이스 헤일로!
                if nv < 0.46 {
                    let rim = ((0.46 - nv) / 0.46).clamp(0.0, 1.0);
                    c = lerp_rgb(c, [248, 251, 255, 255], rim * rim * 0.60);
                }
                c
            }
            ShadeStyle::Noir => {
                // 그래픽 누아르·사이버 쿠노이치 잉크 셀: 날카로운 명암 단절 + 칠흑 잉크 그림자 블록 + 글로시 라텍스 스페큘러 + 네온 핑크/마젠타 역광 림!
                let base_mid = cols[cols.len().min(2) - 1];
                let base_lum = 0.299 * base_mid[0] as f32
                    + 0.587 * base_mid[1] as f32
                    + 0.114 * base_mid[2] as f32;
                let lit = (0.52 + 0.52 * lambert - occ * 0.58).clamp(0.0, 1.0);
                let mut c = if cols.len() >= 5 {
                    if lit > 0.80 {
                        let u = ((lit - 0.80) / 0.025).clamp(0.0, 1.0);
                        lerp_rgb(cols[1], cols[0], u)
                    } else if lit > 0.46 {
                        cols[1]
                    } else if lit > 0.26 {
                        let u = ((0.46 - lit) / 0.025).clamp(0.0, 1.0);
                        lerp_rgb(cols[1], cols[2], u)
                    } else {
                        let u = ((0.26 - lit) / 0.03).clamp(0.0, 1.0);
                        let deep = if base_lum < 155.0 {
                            [13, 9, 18, 255]
                        } else {
                            cols[3]
                        };
                        lerp_rgb(cols[2], deep, u)
                    }
                } else {
                    sample_smooth_ramp(lit)
                };
                // 글로시 라텍스/아머/칠기 Blinn-Phong 샤프 스페큘러 (어둡거나 붉은 재질에서 가장 또렷하게 번쩍!)
                let nh = dot(normal, half_vec).clamp(0.0, 1.0);
                if nh > 0.85 && base_lum < 170.0 {
                    let sp = ((nh - 0.85) / 0.045).clamp(0.0, 1.0);
                    c = lerp_rgb(c, [244, 234, 252, 255], sp * 0.68);
                }
                // 시그니처 일렉트릭 핫핑크/마젠타 역광 림라이트 (흑발·검정 슈트·크림슨 의상 가장자리를 네온 핑크로 가름!)
                if nv < 0.36 {
                    let rim = ((0.36 - nv) / 0.14).clamp(0.0, 1.0);
                    if base_lum < 145.0 {
                        c = lerp_rgb(c, [255, 118, 204, 255], rim * 0.66);
                    } else {
                        c = lerp_rgb(c, [255, 224, 240, 255], rim * 0.34);
                    }
                }
                c
            }
            ShadeStyle::Gacha => {
                // 모던 하이디테일 가챠·네오와후: 투명한 전면부 + 칼같되 벨벳 같은 셀-페인팅 터미네이터 + 아이스 페리윙클 음영 + 보석 하이라이트!
                let base_mid = cols[cols.len().min(2) - 1];
                let base_lum = 0.299 * base_mid[0] as f32
                    + 0.587 * base_mid[1] as f32
                    + 0.114 * base_mid[2] as f32;
                let lit = (0.64 + 0.38 * lambert - occ * 0.40).clamp(0.0, 1.0);
                let mut c = if cols.len() >= 5 {
                    if lit > 0.80 {
                        let u = ((lit - 0.80) / 0.06).clamp(0.0, 1.0);
                        lerp_rgb(cols[1], cols[0], u)
                    } else if lit > 0.46 {
                        let u = ((0.80 - lit) / 0.34).clamp(0.0, 1.0);
                        lerp_rgb(cols[1], cols[2], u * 0.18)
                    } else if lit > 0.24 {
                        let u = ((0.46 - lit) / 0.05).clamp(0.0, 1.0);
                        lerp_rgb(cols[1], cols[2], u)
                    } else {
                        let u = ((0.24 - lit) / 0.06).clamp(0.0, 1.0);
                        lerp_rgb(cols[2], cols[3], u)
                    }
                } else {
                    sample_smooth_ramp(lit)
                };
                // 청명한 아이스 페리윙클/코발트 그림자 바운스 (흰 머리·흰 기모노가 칙칙한 회색이 아니라 맑은 청보라빛으로 음영!)
                if lit < 0.48 {
                    let sh = ((0.48 - lit) / 0.48).clamp(0.0, 1.0);
                    let bounce = if base_lum > 180.0 {
                        [168, 182, 242, 255]
                    } else {
                        [98, 102, 182, 255]
                    };
                    c = lerp_rgb(c, bounce, sh * 0.24);
                }
                // 선명한 보석/실크 스페큘러 글린트
                let nh = dot(normal, half_vec).clamp(0.0, 1.0);
                if nh > 0.89 {
                    let sp = ((nh - 0.89) / 0.05).clamp(0.0, 1.0);
                    c = lerp_rgb(c, [246, 252, 255, 255], sp * 0.44);
                }
                // 맑은 스카이-화이트 역광 림라이트
                if nv < 0.32 && normal[2] > -0.15 {
                    let rim = ((0.32 - nv) / 0.16).clamp(0.0, 1.0);
                    c = lerp_rgb(c, [238, 246, 255, 255], rim * 0.42);
                }
                c
            }
            ShadeStyle::Classic | ShadeStyle::Anime => {
                // 기존 벡터 애니 셀-그라데이션 셰이딩 (하위 호환 100% 유지)
                let lit = (0.62 + 0.38 * lambert - occ * 0.44).clamp(0.0, 1.0);
                if cols.len() >= 5 {
                    if lit > 0.78 {
                        let u = ((lit - 0.78) / 0.08).clamp(0.0, 1.0);
                        lerp_rgb(cols[1], cols[0], u)
                    } else if lit > 0.46 {
                        let u = ((0.78 - lit) / 0.32).clamp(0.0, 1.0);
                        lerp_rgb(cols[1], cols[2], u * 0.28)
                    } else if lit > 0.27 {
                        let u = ((0.46 - lit) / 0.08).clamp(0.0, 1.0);
                        lerp_rgb(cols[1], cols[2], u)
                    } else if lit > 0.14 {
                        let u = ((0.27 - lit) / 0.08).clamp(0.0, 1.0);
                        lerp_rgb(cols[2], cols[3], u)
                    } else {
                        let u = ((0.14 - lit) / 0.08).clamp(0.0, 1.0);
                        lerp_rgb(cols[3], cols[4], u)
                    }
                } else {
                    let pos = (1.0 - lit) * (cols.len() - 1) as f32;
                    let idx = (pos.floor() as usize).min(cols.len() - 1);
                    cols[idx]
                }
            }
        };

        // 3D 높이별 그라데이션 틴트 (예: 백발 끝부분 벚꽃 핑크 그라데이션, 파스텔 끝물 틴트!)
        let prim_ramp = m.prims[i].ramp.as_str();
        for ti in &m.tints {
            if ti.ramp == prim_ramp {
                let za = ti.z0 as f32 / 10.0;
                let zb = ti.z1 as f32 / 10.0;
                let span = zb - za;
                if span.abs() > 1e-4 {
                    let t_raw = ((p[2] - za) / span).clamp(0.0, 1.0);
                    let s = t_raw * t_raw * (3.0 - 2.0 * t_raw);
                    let str_f = (ti.strength as f32 / 10.0).clamp(0.0, 1.0);
                    col = lerp_rgb(col, ti.color, s * str_f);
                }
            }
        }

        // 화풍별 3D 머리카락 엔젤링(이방성 가로 광택 띠!)
        for g in &m.gloss {
            if g.ramp == prim_ramp {
                let zc = g.z_center as f32 / 10.0;
                let zh = (g.z_half as f32 / 10.0).max(0.1);
                let dz = (p[2] - zc).abs();
                if dz <= zh && nv > 0.22 && normal[2] > -0.15 && normal[2] < 0.78 {
                    let ang = p[1].atan2(p[0]);
                    let fall = (1.0 - dz / zh).clamp(0.0, 1.0);
                    let (target, strength) = match m.style {
                        ShadeStyle::Cel => {
                            let seg = if (ang * 3.5).cos() > -0.15 { 1.0 } else { 0.0 };
                            let step = if fall > 0.35 { 1.0 } else { 0.0 };
                            (cols[0], seg * step * 0.90)
                        }
                        ShadeStyle::Pop => {
                            let seg = if (ang * 4.5).cos() > 0.05 { 1.0 } else { 0.0 };
                            let sharp = ((fall - 0.25) / 0.25).clamp(0.0, 1.0);
                            (
                                lerp_rgb(cols[0], [255, 255, 255, 255], 0.35),
                                seg * sharp * 0.95,
                            )
                        }
                        ShadeStyle::Watercolor => {
                            let seg = ((ang * 2.5).cos() + 0.5).clamp(0.0, 1.0);
                            (
                                lerp_rgb(cols[0], [255, 252, 255, 255], 0.40),
                                seg * fall * 0.65,
                            )
                        }
                        ShadeStyle::Airy => {
                            let seg = ((ang * 3.0).cos() + 0.45).clamp(0.0, 1.0);
                            let double_ring = (fall * 1.3).clamp(0.0, 1.0);
                            (
                                lerp_rgb(cols[0], [255, 255, 255, 255], 0.55),
                                seg * double_ring * 0.88,
                            )
                        }
                        ShadeStyle::Noir => {
                            let seg = if (ang * 4.0).cos() > -0.20 { 1.0 } else { 0.0 };
                            let sharp = ((fall - 0.20) / 0.22).clamp(0.0, 1.0);
                            (
                                lerp_rgb(cols[0], [255, 138, 214, 255], 0.72),
                                seg * sharp * 0.96,
                            )
                        }
                        ShadeStyle::Gacha => {
                            let seg = ((ang * 3.5).cos() + 0.40).clamp(0.0, 1.0);
                            let crisp = (fall * 1.25).clamp(0.0, 1.0);
                            (
                                lerp_rgb(cols[0], [238, 250, 255, 255], 0.65),
                                seg * crisp * 0.86,
                            )
                        }
                        ShadeStyle::Vn | ShadeStyle::Classic | ShadeStyle::Anime => {
                            let seg = ((ang * 3.0).cos() + 0.35).clamp(0.0, 1.0);
                            (cols[0], (seg * fall * 1.4).clamp(0.0, 0.92))
                        }
                    };
                    if strength > 0.01 {
                        col = lerp_rgb(col, target, strength);
                    }
                }
            }
        }

        // 32비트 RGBA 벡터 데칼 바이리니어 알파 합성 (눈·볼터치·체크치마!)
        let mut has_decal = false;
        for (di, d) in m.decals.iter().enumerate() {
            if d.ramp != prim_ramp {
                continue;
            }
            let Some(dmap) = decal_maps.get(di) else {
                continue;
            };
            if dmap.width() == 0 || dmap.height() == 0 {
                continue;
            }
            let uv = match d.kind {
                DecalKind::Spherical {
                    cx,
                    cy,
                    cz,
                    lon_span,
                    lat_span,
                    lat_off,
                } => {
                    let v = [
                        p[0] - cx as f32 / 10.0,
                        p[1] - cy as f32 / 10.0,
                        p[2] - cz as f32 / 10.0,
                    ];
                    let lon = v[1].atan2(v[0]).to_degrees();
                    let lat = v[2].atan2(v[0].hypot(v[1])).to_degrees();
                    let ls = (lon_span as f32 / 10.0).max(1.0);
                    let ts = (lat_span as f32 / 10.0).max(1.0);
                    let lo = lat_off as f32 / 10.0;
                    let u = 0.5 + lon / ls;
                    let vv = 0.5 - (lat - lo) / ts;
                    ((0.0..1.0).contains(&u) && (0.0..1.0).contains(&vv)).then_some((u, vv))
                }
                DecalKind::Cylindrical {
                    cx,
                    cy,
                    z0,
                    z1,
                    repeats,
                } => {
                    let vx = p[0] - cx as f32 / 10.0;
                    let vy = p[1] - cy as f32 / 10.0;
                    let za = z0 as f32 / 10.0;
                    let zb = z1 as f32 / 10.0;
                    if p[2] >= za && p[2] <= zb && zb > za {
                        let rep = (repeats as f32 / 10.0).max(1.0);
                        let ang = (vy.atan2(vx) / std::f32::consts::TAU + 1.0) % 1.0;
                        let u = (ang * rep) % 1.0;
                        let vv = ((zb - p[2]) / (zb - za)).clamp(0.0, 0.9999);
                        Some((u, vv))
                    } else {
                        None
                    }
                }
            };
            if let Some((u, vv)) = uv {
                let dc = sample_bilerp(dmap, pal, u, vv);
                if dc[3] > 0 {
                    col = over_rgba(col, dc);
                    has_decal = true;
                }
            }
        }

        Some(Sample {
            t,
            i,
            mat: scene.mat_ids[i],
            rgba: col,
            has_decal,
        })
    };

    // Pass 1: 픽셀 중앙 1차 레이마칭
    let mut center: Vec<Option<Sample>> = vec![None; (w * h).max(0) as usize];
    for py in 0..h {
        for px in 0..w {
            center[(py * w + px) as usize] = trace(px as f32 + 0.5, py as f32 + 0.5);
        }
    }

    let at_c = |x: i32, y: i32| -> Option<Sample> {
        (x >= 0 && y >= 0 && x < w && y < h)
            .then(|| center[(y * w + x) as usize])
            .flatten()
    };

    // Pass 2: 실루엣·재질경계·깊이점프·데칼 영역만 적응형 N×N MSAA 서브픽셀 샘플링!
    let contour = m.contour as f32 / 10.0;
    let crease = m.crease as f32 / 10.0;
    let ink_w = m.ink as f32 / 10.0;
    let mut out_rgba: Vec<[u8; 4]> = vec![[0, 0, 0, 0]; (w * h).max(0) as usize];

    for py in 0..h {
        for px in 0..w {
            let cur = at_c(px, py);
            let mut need_aa = cur.is_some_and(|s| s.has_decal);
            if !need_aa {
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1)] {
                    let nb = at_c(px + dx, py + dy);
                    match (cur, nb) {
                        (None, Some(_)) | (Some(_), None) => {
                            need_aa = true;
                            break;
                        }
                        (Some(a), Some(b))
                            if a.mat != b.mat || (a.t - b.t).abs() > 1.2 || b.has_decal =>
                        {
                            need_aa = true;
                            break;
                        }
                        _ => {}
                    }
                }
            }
            let idx = (py * w + px) as usize;
            if !need_aa {
                if let Some(s) = cur {
                    out_rgba[idx] = s.rgba;
                }
                continue;
            }
            let mut sr = 0.0_f32;
            let mut sg = 0.0_f32;
            let mut sb = 0.0_f32;
            let mut hits = 0u32;
            let total = (aa_n * aa_n) as f32;
            for sy in 0..aa_n {
                let fy = py as f32 + (sy as f32 + 0.5) / aa_n as f32;
                for sx in 0..aa_n {
                    let fx = px as f32 + (sx as f32 + 0.5) / aa_n as f32;
                    if let Some(s) = trace(fx, fy) {
                        sr += s.rgba[0] as f32;
                        sg += s.rgba[1] as f32;
                        sb += s.rgba[2] as f32;
                        hits += 1;
                    }
                }
            }
            if hits > 0 {
                let hf = hits as f32;
                out_rgba[idx] = [
                    (sr / hf).round() as u8,
                    (sg / hf).round() as u8,
                    (sb / hf).round() as u8,
                    ((hf / total) * 255.0).round() as u8,
                ];
            }
        }
    }

    // Pass 3: 부드러운 재질별 컬러 벡터 잉크 외곽선 & 내부 3D 크리즈 선화!
    if ink_w > 0.0 {
        let base_rgba = out_rgba.clone();
        let rad = ink_w.ceil().max(1.0) as i32;
        for py in 0..h {
            for px in 0..w {
                let idx = (py * w + px) as usize;
                let cur = at_c(px, py);
                // (a) 외부 실루엣 안티에일리어싱 컬러 잉크선
                if base_rgba[idx][3] < 245 {
                    let mut best_cov = 0.0_f32;
                    let mut best_ink = [24, 16, 30, 255];
                    for dy in -rad..=rad {
                        for dx in -rad..=rad {
                            if dx == 0 && dy == 0 {
                                continue;
                            }
                            let dist = ((dx * dx + dy * dy) as f32).sqrt();
                            if dist > ink_w + 0.65 {
                                continue;
                            }
                            let nx = px + dx;
                            let ny = py + dy;
                            if nx < 0 || ny < 0 || nx >= w || ny >= h {
                                continue;
                            }
                            let na = base_rgba[(ny * w + nx) as usize][3] as f32 / 255.0;
                            if na > 0.05 {
                                let cov = ((ink_w + 0.55 - dist) / 1.1).clamp(0.0, 1.0) * na;
                                if cov > best_cov {
                                    best_cov = cov;
                                    if let Some(ns) = at_c(nx, ny) {
                                        best_ink = ink_rgbas[ns.i];
                                    }
                                }
                            }
                        }
                    }
                    if best_cov > 0.02 {
                        let mut ink_c = best_ink;
                        ink_c[3] = (best_cov * ink_alpha_max).round().clamp(0.0, 255.0) as u8;
                        // 실루엣 픽셀은 잉크선 위에 본체 색을 얹어 부드럽게 연결!
                        out_rgba[idx] = over_rgba(ink_c, base_rgba[idx]);
                    }
                }
                // (b) 내부 3D 겹침 경계(앞머리·옷깃·팔·리본) 부드러운 색선 크리즈!
                if let Some(s) = cur
                    && !s.has_decal
                {
                    let mut line_alpha = 0.0_f32;
                    for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                        if let Some(nb) = at_c(px + dx, py + dy) {
                            if contour > 0.0 && nb.t < s.t - contour {
                                line_alpha = line_alpha.max(contour_alpha);
                            } else if crease > 0.0 && nb.mat != s.mat && nb.t < s.t - crease {
                                line_alpha = line_alpha.max(crease_alpha);
                            }
                        }
                    }
                    if line_alpha > 0.0 {
                        let mut ic = ink_rgbas[s.i];
                        ic[3] = (line_alpha * 255.0).round() as u8;
                        out_rgba[idx] = over_rgba(out_rgba[idx], ic);
                    }
                }
            }
        }
    }

    // Pass 4: Airy / Gacha 화풍 하이라이트 블룸 (Airy 는 뽀샤시 0.22, Gacha 는 초극세 디테일을 지키는 은은한 광채 0.10!)
    if matches!(m.style, ShadeStyle::Airy | ShadeStyle::Gacha) {
        let (lum_th, max_str) = if m.style == ShadeStyle::Airy {
            (205.0_f32, 0.22_f32)
        } else {
            (222.0_f32, 0.10_f32)
        };
        let src = out_rgba.clone();
        for py in 1..(h - 1) {
            for px in 1..(w - 1) {
                let idx = (py * w + px) as usize;
                if src[idx][3] < 20 {
                    continue;
                }
                let mut br = 0.0_f32;
                let mut bg = 0.0_f32;
                let mut bb = 0.0_f32;
                let mut bw = 0.0_f32;
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        let nb = src[((py + dy) * w + (px + dx)) as usize];
                        if nb[3] < 40 {
                            continue;
                        }
                        let lum =
                            0.299 * nb[0] as f32 + 0.587 * nb[1] as f32 + 0.114 * nb[2] as f32;
                        if lum > lum_th {
                            let w_k = if dx == 0 && dy == 0 {
                                0.35
                            } else if dx == 0 || dy == 0 {
                                0.14
                            } else {
                                0.08
                            } * ((lum - lum_th) / (255.0 - lum_th)).clamp(0.0, 1.0);
                            br += nb[0] as f32 * w_k;
                            bg += nb[1] as f32 * w_k;
                            bb += nb[2] as f32 * w_k;
                            bw += w_k;
                        }
                    }
                }
                if bw > 0.01 {
                    let s = (bw * max_str).clamp(0.0, max_str);
                    let glow_c = [
                        (br / bw).round().clamp(0.0, 255.0) as u8,
                        (bg / bw).round().clamp(0.0, 255.0) as u8,
                        (bb / bw).round().clamp(0.0, 255.0) as u8,
                        255,
                    ];
                    let mixed = lerp_rgb(src[idx], glow_c, s);
                    out_rgba[idx] = [mixed[0], mixed[1], mixed[2], src[idx][3]];
                }
            }
        }
    }

    // 최종 32비트 RGBA 레이어에 알파 합성 (아래에 그린 vector 배경/그림자 위에 깔끔하게 얹힘!)
    let dst = bm.ensure_rgba(pal);
    for i in 0..out_rgba.len() {
        if out_rgba[i][3] > 0 {
            dst[i] = over_rgba(dst[i], out_rgba[i]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(yaw: i32, pitch: i32, prims: Vec<Prim>) -> Model {
        Model {
            yaw,
            pitch,
            ox: 8,
            oy: 8,
            scale: 10,
            smooth: 0,
            contour: 0,
            blend: BlendMode::All,
            style: ShadeStyle::Classic,
            ao: 0,
            crease: 0,
            aa: 0,
            ink: 0,
            prims,
            gloss: Vec::new(),
            decals: Vec::new(),
            tints: Vec::new(),
        }
    }

    fn prim(kind: Kind, args: &[f32]) -> Prim {
        Prim {
            kind,
            ramp: "r".into(),
            args: args.iter().map(|v| (v * 10.0).round() as i32).collect(),
            line: 0,
        }
    }

    #[test]
    fn a_sphere_is_a_disc_lit_from_the_upper_left() {
        let mut b = Bitmap::new(16, 16);
        let m = model(0, 90, vec![prim(Kind::Sphere, &[0.0, 0.0, 0.0, 6.0])]);
        render(&mut b, &m, &[b"abcde".to_vec()]);
        assert_eq!(b.get(8, 8).map(char::from), Some('b'), "정면은 두 번째 색");
        assert_eq!(b.get(0, 0), Some(b'.'), "원 밖은 그대로");
        let lit = b.get(4, 5).unwrap();
        let dark = b.get(12, 11).unwrap();
        assert!(
            lit < dark,
            "왼쪽 위가 밝다: {} {}",
            lit as char,
            dark as char
        );
    }

    #[test]
    fn yaw_turns_the_model_on_screen() {
        // +X 로 뻗은 막대 — yaw 0 이면 화면 오른쪽, 180 이면 왼쪽으로 뻗는다 (탑다운).
        let stick = vec![prim(Kind::Capsule, &[0.0, 0.0, 0.0, 6.0, 0.0, 0.0, 1.0])];
        let mut east = Bitmap::new(16, 16);
        render(&mut east, &model(0, 90, stick.clone()), &[b"ab".to_vec()]);
        let mut west = Bitmap::new(16, 16);
        render(&mut west, &model(180, 90, stick.clone()), &[b"ab".to_vec()]);
        assert_ne!(east.get(13, 8), Some(b'.'));
        assert_eq!(east.get(2, 8), Some(b'.'));
        assert_ne!(west.get(2, 8), Some(b'.'));
        assert_eq!(west.get(13, 8), Some(b'.'));
        // 90 이면 화면 위(안쪽)로.
        let mut north = Bitmap::new(16, 16);
        render(&mut north, &model(90, 90, stick), &[b"ab".to_vec()]);
        assert_ne!(north.get(8, 3), Some(b'.'));
    }

    #[test]
    fn pitch_foreshortens_height() {
        // 키 10 기둥 — 횡스크롤(0°)이면 10픽셀, 탑다운(90°)이면 점.
        let pole = vec![prim(Kind::Capsule, &[0.0, 0.0, 0.0, 0.0, 0.0, 10.0, 1.0])];
        let rows = |pitch| {
            let mut b = Bitmap::new(16, 24);
            let mut m = model(0, pitch, pole.clone());
            m.oy = 20;
            render(&mut b, &m, &[b"ab".to_vec()]);
            (0..24).filter(|&y| b.get(8, y) != Some(b'.')).count()
        };
        assert!(rows(0) >= 11, "옆에서 본 기둥: {}", rows(0));
        assert!(rows(90) <= 3, "위에서 본 기둥: {}", rows(90));
    }

    #[test]
    fn contour_darkens_what_lies_behind_a_nearer_shape() {
        // 큰 구 앞(카메라 쪽)에 작은 구 — 작은 구 둘레의 큰 구 픽셀이 가장 어두운 색이 된다.
        let mut b = Bitmap::new(24, 24);
        let mut m = model(
            0,
            0,
            vec![
                prim(Kind::Sphere, &[0.0, 0.0, 0.0, 9.0]),
                prim(Kind::Sphere, &[0.0, -14.0, 0.0, 3.0]),
            ],
        );
        m.ox = 12;
        m.oy = 12;
        m.contour = 20;
        render(&mut b, &m, &[b"abcd".to_vec(), b"xyz".to_vec()]);
        let ring = (0..24)
            .flat_map(|y| (0..24).map(move |x| (x, y)))
            .filter(|&(x, y)| b.get(x, y) == Some(b'd'))
            .count();
        assert!(ring >= 8, "윤곽 픽셀 {ring}");
        assert!(
            matches!(b.get(12, 11), Some(b'x' | b'y')),
            "앞의 작은 구는 자기 램프"
        );
    }

    #[test]
    fn lone_shade_specks_merge_but_lone_materials_stay() {
        // 큰 구(재질 0) 정면에 아주 작은 구(재질 1, 눈) — 작은 구 1px 은 남고, 큰 구 안에 외톨이 단계가 없다.
        let mut b = Bitmap::new(32, 32);
        let mut m = model(
            0,
            90,
            vec![
                prim(Kind::Sphere, &[0.0, 0.0, 0.0, 13.0]),
                prim(Kind::Sphere, &[0.0, 0.0, 13.2, 0.9]),
            ],
        );
        m.ox = 16;
        m.oy = 16;
        render(&mut b, &m, &[b"abcde".to_vec(), b"z".to_vec()]);
        assert!(
            (0..32)
                .flat_map(|y| (0..32).map(move |x| (x, y)))
                .any(|(x, y)| b.get(x, y) == Some(b'z'))
        );
        for y in 1..31 {
            for x in 1..31 {
                let c = b.get(x, y).unwrap();
                if c == b'.' || c == b'z' {
                    continue;
                }
                let same = (-1..=1)
                    .flat_map(|dy| (-1..=1).map(move |dx| (dx, dy)))
                    .filter(|&d| d != (0, 0))
                    .any(|(dx, dy)| b.get(x + dx, y + dy) == Some(c));
                assert!(same, "({x},{y}) '{}' 외톨이", c as char);
            }
        }
    }

    #[test]
    fn a_tilted_box_leans_its_top_backwards() {
        // 옆에서(고도 0) 본 키 큰 판 — 기울이면 윗부분이 화면 왼쪽(모형 -X, yaw 0)으로 간다.
        let plate = |tilt: f32| {
            let mut b = Bitmap::new(24, 24);
            let mut m = model(
                0,
                0,
                vec![prim(
                    Kind::Box,
                    &[0.0, 0.0, 8.0, 1.0, 3.0, 8.0, 0.0, 0.0, tilt],
                )],
            );
            m.ox = 12;
            m.oy = 22;
            render(&mut b, &m, &[b"ab".to_vec()]);
            (0..24).find(|&x| b.get(x, 7) != Some(b'.'))
        };
        let (upright, leaning) = (plate(0.0).unwrap(), plate(20.0).unwrap());
        assert!(leaning < upright, "윗부분 왼쪽 끝 {leaning} < {upright}");
    }

    #[test]
    fn an_occluder_hides_what_is_behind_it_but_is_not_drawn() {
        // 앞(카메라 쪽)의 큰 가림막 구 뒤에 작은 구 — 가려진 가운데는 비고, 밖으로 나온 곳만 그린다.
        let mut b = Bitmap::new(24, 24);
        let mut m = model(
            0,
            0,
            vec![
                prim(Kind::Sphere, &[0.0, -6.0, 0.0, 5.0]),
                prim(Kind::Sphere, &[0.0, 6.0, 0.0, 9.0]),
            ],
        );
        m.ox = 12;
        m.oy = 12;
        render(&mut b, &m, &[Vec::new(), b"abcde".to_vec()]);
        assert_eq!(b.get(12, 11), Some(b'.'), "가림막 자리는 비어 있다");
        assert_ne!(
            b.get(12, 4),
            Some(b'.'),
            "가림막 밖으로 나온 뒤쪽 구는 그린다"
        );
    }

    #[test]
    fn a_cone_has_a_flat_bottom_unlike_a_capsule() {
        // 옆에서 본 바닥 높이 — 캡슐은 반지름만큼 바닥 아래로 내려가고, 원뿔대는 끝점에서 끝난다.
        let lowest = |kind: Kind, args: &[f32]| {
            let mut b = Bitmap::new(32, 32);
            let mut m = model(0, 0, vec![prim(kind, args)]);
            m.ox = 16;
            m.oy = 24;
            render(&mut b, &m, &[b"ab".to_vec()]);
            (0..32).rev().find(|&y| b.get(16, y) != Some(b'.')).unwrap()
        };
        let skirt = [0.0, 0.0, 0.0, 0.0, 0.0, 10.0, 8.0, 4.0];
        assert_eq!(lowest(Kind::Cone, &skirt), 23, "원점 바로 위 줄에서 끝난다");
        assert!(lowest(Kind::Capsule, &skirt) >= 30, "캡슐은 아래로 부푼다");
    }

    #[test]
    fn tenths_round_trip_through_display() {
        assert_eq!(tenths("12.5"), Some(125));
        assert_eq!(tenths("-0.3"), Some(-3));
        assert_eq!(show(-3), "-0.3");
        assert_eq!(show(125), "12.5");
        assert_eq!(show(-20), "-2");
    }

    #[test]
    fn ribbon_curves_and_tapers_to_sharp_tip() {
        let mut b = Bitmap::new(32, 32);
        let r = prim(
            Kind::Ribbon,
            &[0.0, 0.0, 12.0, 0.0, 5.0, 6.0, 0.0, 0.0, 0.0, 3.0, 0.4],
        );
        let mut m = model(270, 0, vec![r]);
        m.ox = 16;
        m.oy = 26;
        render(&mut b, &m, &[b"abcde".to_vec()]);
        let top_w = (0..32).filter(|&x| b.get(x, 14) != Some(b'.')).count();
        let bot_w = (0..32).filter(|&x| b.get(x, 26) != Some(b'.')).count();
        assert!(
            top_w > bot_w,
            "리본은 끝으로 갈수록 가늘어진다: {top_w} vs {bot_w}"
        );
    }

    #[test]
    fn spherical_decal_paints_front_of_sphere() {
        let mut b = Bitmap::new(24, 24);
        let mut m = model(270, 0, vec![prim(Kind::Sphere, &[0.0, 0.0, 0.0, 8.0])]);
        m.ox = 12;
        m.oy = 12;
        m.blend = BlendMode::Material;
        m.style = ShadeStyle::Anime;
        m.decals.push(Decal {
            ramp: "r".into(),
            part: "face".into(),
            kind: DecalKind::Spherical {
                cx: 0,
                cy: 0,
                cz: 0,
                lon_span: 900,
                lat_span: 900,
                lat_off: 0,
            },
            line: 0,
        });
        let mut decal_bm = Bitmap::new(4, 4);
        decal_bm.rect(1, 1, 2, 2, b'X');
        let pal = Palette::default();
        render_with_decals(&mut b, &pal, &m, &[b"abcde".to_vec()], &[decal_bm]);
        assert_eq!(
            b.get(12, 12),
            Some(b'X'),
            "구면 정중앙에 데칼 색 X 가 투영된다"
        );
    }

    #[test]
    fn art_styles_and_height_tint_render_distinctly() {
        use crate::color::Rgba;
        let mut pal = Palette::default();
        for (k, hex) in [
            (b'a', "#f4f4fa"),
            (b'b', "#dcdce6"),
            (b'c', "#b4b4c4"),
            (b'd', "#848498"),
            (b'e', "#525268"),
        ] {
            pal.insert(k, Rgba::parse_hex(hex).unwrap()).unwrap();
        }
        let make = |style: ShadeStyle| {
            let mut b = Bitmap::new(28, 28);
            let mut m = model(270, 0, vec![prim(Kind::Sphere, &[0.0, 0.0, 0.0, 9.0])]);
            m.ox = 14;
            m.oy = 14;
            m.style = style;
            m.aa = 2;
            m.ink = 12;
            m.tints.push(Tint {
                ramp: "r".into(),
                z0: 40,
                z1: -60,
                color: [240, 160, 190, 255],
                strength: 9,
                line: 0,
            });
            render_with_decals(&mut b, &pal, &m, &[b"abcde".to_vec()], &[]);
            b
        };
        let b_cel = make(ShadeStyle::Cel);
        let b_air = make(ShadeStyle::Airy);
        let b_pop = make(ShadeStyle::Pop);
        let b_noir = make(ShadeStyle::Noir);
        let b_gacha = make(ShadeStyle::Gacha);
        // 아래쪽(y=19)은 핑크 틴트가 섞여 R > B 가 된다
        let bot = b_cel.pixel_rgba(14, 19, &pal).unwrap();
        assert!(bot[0] > bot[2], "하단 핑크 틴트가 적용되어야 함: {bot:?}");
        // Airy·Pop·Noir·Gacha 는 외곽선·밝기·음영에서 뚜렷이 달라야 한다
        assert_ne!(
            b_air.pixel_rgba(14, 14, &pal),
            b_pop.pixel_rgba(14, 14, &pal)
        );
        assert_ne!(
            b_noir.pixel_rgba(18, 18, &pal),
            b_gacha.pixel_rgba(18, 18, &pal)
        );
    }
}
