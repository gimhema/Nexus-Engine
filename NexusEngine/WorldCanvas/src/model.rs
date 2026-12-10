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
    pub prims: Vec<Prim>,
    pub gloss: Vec<Gloss>,
    pub decals: Vec<Decal>,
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
        if self.style == ShadeStyle::Anime {
            write!(f, " style anime")?;
        }
        if self.ao != 0 {
            write!(f, " ao {}", show(self.ao))?;
        }
        if self.crease != 0 {
            write!(f, " crease {}", show(self.crease))?;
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
    render_with_decals(bm, m, ramps, &[]);
}

/// 모형을 그린다 — 2D `part` 비트맵을 3D 표면에 투영하는 `decal_maps` 를 함께 받는다.
pub fn render_with_decals(bm: &mut Bitmap, m: &Model, ramps: &[Vec<u8>], decal_maps: &[Bitmap]) {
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
                ShadeStyle::Anime => {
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
                        (u >= 0.0 && u < 1.0 && vv >= 0.0 && vv < 1.0).then_some((u, vv))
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
            prims,
            gloss: Vec::new(),
            decals: Vec::new(),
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
        assert_ne!(b.get(12, 4), Some(b'.'), "가림막 밖으로 나온 뒤쪽 구는 그린다");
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
        assert!(top_w > bot_w, "리본은 끝으로 갈수록 가늘어진다: {top_w} vs {bot_w}");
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
        render_with_decals(&mut b, &m, &[b"abcde".to_vec()], &[decal_bm]);
        assert_eq!(b.get(12, 12), Some(b'X'), "구면 정중앙에 데칼 색 X 가 투영된다");
    }
}
