"""업그레이드된 WorldCanvas 차세대 2.5D 애니 엔진 시연:
Case 1 (플럼 헤어 아카데미 소녀) — 8방향 Idle(4f) + Walk(6f) 고퀄리티 쇼케이스.

활용한 신규 WorldCanvas 엔진 기능:
- `blend material`   : 재질별 분리 블렌딩 (머리카락·얼굴·리본·책 경계가 찰흙처럼 뭉개지지 않고 칼같이 선명!)
- `style anime`      : 맑고 밝은 서브컬처 2~3단 셀셰이딩
- `ao 0.9`           : 3D SDF 접촉 음영 + 앞머리→이마 / 턱→목 / 치마→다리 셀프 캐스트 섀도우
- `crease 1.0`       : 서로 다른 재질이 겹치는 경계의 섬세한 색선 내부 선화
- `ribbon`           : 3D 2차 베지어 테이퍼 곡선 (뾰족하게 끝나는 애니 앞머리·옆머리·뒷머리·흩날리는 1px 리본끈!)
- `gloss hair ...`   : 8방향 회전하는 3D 머리카락 엔젤링 하이라이트
- `decal skin ...`   : 40×24 고해상도 2D 서브컬처 얼굴(속눈썹·3단 보라 홍채·캐치라이트·볼터치·입)을 3D 구면에 UV 투영!
- `cyl_decal skirt..`: 16×16 체크무늬+검정 레이스 패턴을 3D 플리츠 치마에 360° 원통 매핑!
"""
import math
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from iso8 import cap, ell, f, sph
from iso_monsters import toward
from iso_objhead import cone

ROOT = Path(__file__).resolve().parent.parent
OUT_DIR = ROOT / "sprites" / "models"
WC = ROOT / "target" / "release" / "worldcanvas.exe"

PITCH = 30
SCALE = 1.4
CELL = (116, 136)
ORIGIN = (58, 118)
SMOOTH = 1.1
CONTOUR = 3.2


def ribbon(ramp, p0, p1, p2, r0, r1):
    return f"    ribbon {ramp} {' '.join(map(f, (*p0, *p1, *p2, r0, r1)))}"


def make_face_part(blink=False):
    """40×24 고해상도 2D 서브컬처 얼굴 텍스처 (3D 구면 UV 투영용).
    팔레트 문자:
      e = 진보라 윗속눈썹·동공, v = 상단 깊은 바이올렛, V = 중단 아메시스트, l = 하단 발광 라벤더
      W = 순백 흰자·캐치라이트, c = 핑크 볼터치, o = 앙증맞은 입
    """
    w, h = 40, 24
    g = [["." for _ in range(w)] for _ in range(h)]

    def px(x, y, ch):
        ix, iy = int(round(x)), int(round(y))
        if 0 <= ix < w and 0 <= iy < h:
            g[iy][ix] = ch

    def ell_fill(cx, cy, rx, ry, ch, mask=None):
        for y in range(h):
            dy = (y + 0.5 - cy) / ry
            for x in range(w):
                dx = (x + 0.5 - cx) / rx
                if dx * dx + dy * dy <= 1.0:
                    if mask is None or g[y][x] in mask:
                        g[y][x] = ch

    # 좌우 눈 중심: x=10.5 (캐릭 오른눈=화면 왼쪽), x=29.5 (캐릭 왼눈=화면 오른쪽), y=10.5
    for side, cx in ((-1, 10.5), (1, 29.5)):
        if blink:
            # 사랑스러운 곡선 감은 눈 (^ ^)
            for t in range(-5, 6):
                arch = -1.6 * (1.0 - (t / 5.5) ** 2)
                px(cx + t, 12.2 + arch, "e")
                px(cx + t, 13.0 + arch, "e")
        else:
            # 1) 깨끗한 흰자 타원
            ell_fill(cx, 11.0, 5.4, 5.0, "W")
            # 2) 크고 둥근 3단 자수정 홍채 (안쪽으로 살짝 치우쳐 바깥쪽 흰자가 깔끔히 보임!)
            ix = cx + (0.6 if side == -1 else -0.6)
            ell_fill(ix, 11.2, 4.1, 4.7, "V")
            ell_fill(ix, 9.2, 4.0, 2.7, "v", mask={"V"})
            ell_fill(ix, 14.0, 3.2, 1.9, "l", mask={"V"})
            # 3) 중앙 동공
            ell_fill(ix, 11.0, 1.7, 2.0, "e")
            # 4) 굵고 우아한 아치형 윗속눈썹 (부드럽고 큰 서브컬처 눈매!)
            for t in range(-6, 7):
                u = t / 6.0
                arch = -4.6 + 1.6 * (u * u)
                px(cx + t, 10.8 + arch, "e")
                px(cx + t, 11.7 + arch, "e")
                if abs(t) <= 4:
                    px(cx + t, 12.4 + arch, "e")
            # 바깥쪽 속눈썹 윙
            px(cx + side * 6, 8.2, "e")
            # 아래 점막 은은한 라인
            for t in range(-2, 3):
                px(ix + t, 15.8, "v")
            # 5) 크고 또렷한 듀얼 백색 캐치라이트 (좌상단 메인 + 우하단 포인트)
            ell_fill(ix - 1.8, 9.0, 1.35, 1.35, "W")
            px(ix + 1.8, 13.5, "W")

        # 양볼 뽀얀 핑크 볼터치
        ell_fill(cx + side * 2.4, 17.5, 3.2, 1.4, "c")

    # 앙증맞은 작은 입 (하단 중앙)
    px(19, 19, "o")
    px(20, 19, "o")
    px(19, 20, "c")
    px(20, 20, "c")

    return ["".join(row) for row in g]


def make_plaid_part():
    """16×16 타일 체크 스커트 + 검정 레이스 밑단 텍스처 (3D 원통 360° 래핑용)."""
    w, h = 16, 16
    g = [["." for _ in range(w)] for _ in range(h)]
    for y in range(h):
        for x in range(w):
            if y >= 14:
                # 스캘럽 검정 레이스 밑단!
                g[y][x] = "B" if (x % 2 == 0 or y == 14) else "."
            elif y == 13:
                g[y][x] = "K"
            elif (x % 8 in (0, 1)) or (y in (3, 9)):
                # 세로·가로 짙은 네이비 플리츠/체크 라인
                g[y][x] = "n"
            elif (x % 4 == 2) or (y in (6, 11)):
                # 은은한 슬레이트-틸 체크 포인트 실선!
                g[y][x] = "p"
            elif (x % 8 == 4) and (y in (4, 10)):
                # 얇은 화이트 크로스 교차점
                g[y][x] = "q"
    return ["".join(row) for row in g]


def pose_case1_hq(bob=0.0, lx=0.0, rx=0.0, ll=0.0, rl=0.0, lean=0.0, hair_sway=0.0, blink=False):
    """Case 1 차세대 2.5D 애니 모델:
    - 3.1등신 황금 치비-서브컬처 비율 (hr=9.0, leg_h=17.4, torso_h=11.8)
    - 모든 머리카락·리본이 3D 베지어 테이퍼 `ribbon`으로 뾰족하고 우아하게 휘어짐!
    - 구면 UV 얼굴 데칼 + 원통 UV 체크 스커트 데칼 + 3D 머리카락 엔젤링!
    """
    b = bob
    hr = 9.0
    leg_h, torso_h = 17.4, 11.8
    hip_z = leg_h + b
    waist_z = hip_z + 3.4
    sh_z = hip_z + torso_h
    hz = sh_z + 1.3 + hr * 0.98  # ≈ 39.3
    stride = 3.9
    lxs, rxs = lx * stride, rx * stride
    hx = lean + 0.6

    prims = []

    # 1. 다크 브라운-블랙 반투명 타이즈 + 브라운 메리제인 로퍼
    for side, fx, lift in ((1, lxs, ll), (-1, rxs, rl)):
        y = side * 2.5
        hip = (lean, y, hip_z)
        knee = (lean + fx * 0.55 + 0.4, y * 0.94, 9.0 + lift * 0.65)
        ankle = (lean + fx, y * 0.90, 2.8 + lift)
        prims += [
            cap("tights", hip, knee, 2.15, 1.62),
            cap("tights", knee, ankle, 1.62, 1.25),
            ell("shoe", (lean + fx + 1.5, y * 0.90, 1.45 + lift), (3.4, 1.95, 1.45)),
            sph("white", (lean + fx + 1.9, y * 0.90, 2.4 + lift), 0.5),
        ]

    # 2. 다크 네이비 블레이저 + 흰 칼라 · 화이트 파이핑 · 크림슨-마젠타 리본 + 체크 플리츠 스커트!
    prims += [
        cap("skin", (lean + 0.3, 0, sh_z - 0.5), (lean + 0.5, 0, hz - hr * 0.68), 1.6, 1.45),
        cone("blazer", (lean + 0.2, 0, waist_z - 1.4), (lean + 0.2, 0, sh_z - 0.8), 4.7, 3.8),
        # 흰 칼라 & 앞여밈 화이트 파이핑 + 블레이저 밑단 화이트 라인
        ell("white", (lean + 0.7, 0, sh_z - 0.9), (4.1, 4.4, 1.05)),
        ribbon("white", (lean + 4.2, 1.2, sh_z - 1.6), (lean + 4.6, 1.4, waist_z + 1.0), (lean + 4.8, 1.6, waist_z - 1.5), 0.45, 0.4),
        ribbon("white", (lean + 4.2, -1.2, sh_z - 1.6), (lean + 4.6, -1.4, waist_z + 1.0), (lean + 4.8, -1.6, waist_z - 1.5), 0.45, 0.4),
        ell("white", (lean + 0.2, 0, waist_z - 1.4), (5.0, 5.0, 0.5)),
        # 선명한 크림슨-마젠타 큰 가슴 리본 (곡선 리본 날개 + 아래 뾰족 리본끈 2가닥!)
        sph("ribbon", (lean + 4.3, 0, sh_z - 2.6), 1.15),
        cone("ribbon", (lean + 4.3, 0.5, sh_z - 2.6), (lean + 3.8, 3.3, sh_z - 2.2), 0.75, 1.55),
        cone("ribbon", (lean + 4.3, -0.5, sh_z - 2.6), (lean + 3.8, -3.3, sh_z - 2.2), 0.75, 1.55),
        ribbon("ribbon", (lean + 4.5, 0.7, sh_z - 3.2), (lean + 4.8, 1.4, sh_z - 4.8), (lean + 4.9, 1.8, sh_z - 6.6), 0.7, 0.35),
        ribbon("ribbon", (lean + 4.5, -0.7, sh_z - 3.2), (lean + 4.8, -1.4, sh_z - 4.8), (lean + 4.9, -1.8, sh_z - 6.6), 0.7, 0.35),
        # A라인 플리츠 미니스커트 (`cyl_decal` 로 체크무늬 + 검정 레이스가 360° 감김!)
        cone("skirt", (lean, 0, 11.4 + b), (lean, 0, hip_z + 1.2), 8.2, 4.9),
    ]

    # 3. 양팔 + 오른팔(-Y)에 품은 갈색 하드커버 양장본 책
    l_sh = (lean, 4.8, sh_z - 1.1)
    r_sh = (lean, -4.8, sh_z - 1.1)
    l_hand = (lean - lxs * 0.75 + 0.8, 7.0, sh_z - 8.2)
    r_el = (lean + 1.0, -6.2, sh_z - 5.4)
    r_hand = (lean + 4.4, -4.4, sh_z - 5.2)
    prims += [
        cap("blazer", l_sh, toward(l_sh, l_hand, 0.85), 1.7, 1.5),
        sph("white", toward(l_sh, l_hand, 0.88), 1.4),
        sph("skin", l_hand, 1.3),
        cap("blazer", r_sh, r_el, 1.7, 1.5),
        cap("blazer", r_el, toward(r_el, r_hand, 0.82), 1.5, 1.4),
        sph("white", toward(r_el, r_hand, 0.85), 1.3),
        sph("skin", r_hand, 1.25),
        # 갈색 양장본 책 + 크림색 책장
        cap("book", (lean + 3.2, -5.8, sh_z - 7.4), (lean + 4.4, -4.6, sh_z - 1.8), 2.1, 2.0),
        cap("white", (lean + 3.8, -5.2, sh_z - 7.0), (lean + 4.8, -4.2, sh_z - 2.0), 1.15, 1.05),
    ]

    # 4. 매끈한 애니 두상 (3D 구면 `decal` 얼굴이 완벽하게 밀착!)
    prims += [
        ell("skin", (hx, 0, hz), (hr * 0.98, hr * 1.04, hr * 0.98)),
        ell("skin", (hx + 1.0, 0, hz - 2.4), (hr * 0.86, hr * 0.92, hr * 0.68)),
    ]

    # 5. 3D 베지어 테이퍼 `ribbon`으로 빚은 찰랑이는 플럼 롱 스트레이트 헤어!
    prims += [
        # 두상 윗볼륨
        ell("hair", (hx - 1.2, 0, hz + 2.4), (hr * 1.06, hr * 1.10, hr * 1.00)),
        # 7가닥 뾰족하게 휘어 내리는 앞머리 (이마에 3D AO 그림자를 드리우고 눈 윗선을 예쁘게 감쌈!)
        ribbon("hair", (hx + 4.6, 0.0, hz + 8.6), (hx + 8.8, 0.2, hz + 6.6), (hx + 9.4, 0.3, hz + 3.4), 2.1, 0.30),
        ribbon("hair", (hx + 4.4, 2.8, hz + 8.5), (hx + 8.3, 3.2, hz + 6.4), (hx + 8.9, 3.5, hz + 3.6), 1.9, 0.30),
        ribbon("hair", (hx + 4.4, -2.8, hz + 8.5), (hx + 8.3, -3.2, hz + 6.4), (hx + 8.9, -3.5, hz + 3.6), 1.9, 0.30),
        ribbon("hair", (hx + 3.8, 5.6, hz + 8.0), (hx + 7.2, 6.4, hz + 5.8), (hx + 7.8, 6.8, hz + 2.8), 1.9, 0.35),
        ribbon("hair", (hx + 3.8, -5.6, hz + 8.0), (hx + 7.2, -6.4, hz + 5.8), (hx + 7.8, -6.8, hz + 2.8), 1.9, 0.35),
        ribbon("hair", (hx + 2.6, 7.8, hz + 6.8), (hx + 5.2, 8.8, hz + 4.0), (hx + 5.6, 9.2, hz - 1.0), 2.0, 0.45),
        ribbon("hair", (hx + 2.6, -7.8, hz + 6.8), (hx + 5.2, -8.8, hz + 4.0), (hx + 5.6, -9.2, hz - 1.0), 2.0, 0.45),
        # 양볼·어깨 앞으로 길게 찰랑이며 끝이 뾰족하게 말리는 사이드 헤어!
        ribbon("hair", (hx + 1.8, 8.8, hz + 2.4), (hx + 3.6, 9.4, hz - 5.5), (hx + 2.4, 7.6 + hair_sway * 0.25, hz - 15.2), 2.3, 0.35),
        ribbon("hair", (hx + 1.8, -8.8, hz + 2.4), (hx + 3.6, -9.4, hz - 5.5), (hx + 2.4, -7.6 + hair_sway * 0.25, hz - 15.2), 2.3, 0.35),
    ]
    # 9가닥 우아하게 휘어지는 뒷머리 `ribbon` (끝이 0.45로 뾰족하게 테이퍼 + 걸을 때 살랑거림!)
    for sy, slen, rt, rb in (
        (0.0, 26.0, 3.6, 0.55),
        (2.4, 25.4, 3.2, 0.50), (-2.4, 25.4, 3.2, 0.50),
        (4.8, 24.4, 3.0, 0.45), (-4.8, 24.4, 3.0, 0.45),
        (7.0, 22.8, 2.7, 0.40), (-7.0, 22.8, 2.7, 0.40),
        (8.6, 20.0, 2.3, 0.35), (-8.6, 20.0, 2.3, 0.35),
    ):
        p0 = (hx - 6.8 + abs(sy) * 0.24, sy, hz + 2.0)
        p1 = (hx - 9.4 + abs(sy) * 0.30, sy * 1.12 + hair_sway * 0.2, hz - slen * 0.52)
        p2 = (hx - 11.2 + abs(sy) * 0.38, sy * 1.24 + hair_sway * 0.55, hz - slen)
        prims.append(ribbon("hair", p0, p1, p2, rt, rb))

    # 6. 검정 프릴 레이스 머리띠 + 양쪽 작은 나비 리본 + 바람에 우아하게 날리는 얇은 곡선 `ribbon` 끈!
    for deg in range(-78, 80, 15):
        rad = math.radians(deg)
        py = (hr * 1.12) * math.sin(rad)
        pz = hz + 2.6 + (hr * 1.04) * math.cos(rad)
        prims.append(sph("lace", (hx + 0.5, py, pz), 1.45))
    for s in (1, -1):
        prims += [
            ell("lace", (hx + 0.0, s * 10.0, hz + 1.0), (1.3, 1.5, 1.8)),
            ribbon(
                "lace",
                (hx - 0.3, s * 10.2, hz + 0.4),
                (hx - 2.0, s * (12.8 + abs(hair_sway) * 0.25), hz - 6.8),
                (hx - 4.2, s * (15.4 + abs(hair_sway) * 0.45), hz - 14.2),
                0.85,
                0.28,
            ),
        ]

    # 7. 엔진 신규 지시어: 3D 머리카락 엔젤링 + 3D 구면 얼굴 데칼 + 3D 원통 체크 스커트 데칼!
    face_part = "face_blink" if blink else "face_open"
    directives = [
        f"    gloss hair {f(hz + 5.8)} 1.6",
        f"    decal skin {face_part} {f(hx)} 0 {f(hz)} 114 68 -8",
        f"    cyl_decal skirt plaid_tex {f(lean)} 0 {f(11.3 + b)} {f(hip_z + 1.0)} 4",
    ]
    return prims + directives


def build_hq_sheet():
    ramps = {
        "skin": ("#fde0ca", 0.048, 6, 0),   # at 0 → 가장 밝은 전면부도 따뜻한 뽀얀 피치 톤 유지!
        "hair": ("#7e4c68", 0.105, 9, 1),   # 선명한 플럼 헤어 (0단계 = 엔젤링 하이라이트!)
        "white": ("#f6f4fa", 0.065, 6, 1),
        "blazer": ("#3f435a", 0.09, 7, 1),
        "skirt": ("#3a3e52", 0.08, 7, 1),
        "lace": ("#262432", 0.075, 6, 1),
        "ribbon": ("#dc3866", 0.10, 9, 1),
        "tights": ("#463840", 0.08, 6, 1),
        "shoe": ("#564244", 0.085, 6, 1),
        "book": ("#82563e", 0.095, 8, 1),
    }

    # 팔레트 구성 (램프 5단계 × 10재질 = 50자 + 데칼 전용 색 10자 + 외곽선 Z)
    pool = [c for c in "ABCDEFGIJKLMNOPQRSTUVWXYabcdefghijkmnoqrstuvwxyz0123456789!$%&*+?@^;:<>[]{}()|_-,'\""
            if c not in ("e", "v", "V", "l", "W", "c", "o", "B", "K", "n", "p", "q", "Z")]
    keys = iter(pool)
    rk = {r: "".join(next(keys) for _ in range(5)) for r in ramps}

    decal_colors = {
        "e": "#2c1b36",  # 진보라 속눈썹·동공
        "v": "#503a82",  # 상단 깊은 바이올렛 홍채
        "V": "#866ac4",  # 중단 아메시스트 홍채
        "l": "#ccb8f8",  # 하단 발광 라벤더
        "W": "#ffffff",  # 순백 흰자·캐치라이트
        "c": "#f8a6b2",  # 핑크 볼터치
        "o": "#9e5c62",  # 앙증맞은 입
        "B": "#22202c",  # 체크 스커트 검정 레이스
        "K": "#16141e",  # 레이스 경계
        "n": "#282b3e",  # 체크 진네이비 선
        "p": "#545e76",  # 체크 슬레이트-틸 실선
        "q": "#c8cce0",  # 체크 교차점 화이트
    }

    pal = ["palette"]
    for r, k in rk.items():
        base, step, hue, at_idx = ramps[r]
        pal.append(f"    ramp {r} {k} from {base} at {at_idx} step {step} hue {hue}")
    for k, hx in decal_colors.items():
        pal.append(f"    {k} {hx}")
    pal += ["    Z #1a1220", "end"]

    # 재질별 컬러 외곽선(selout) + 라이트 림
    rim = [k[i] + k[i - 1] for r, k in rk.items() if r != "skin" for i in range(1, 5)]
    sel = [c + k[-1] for r, k in rk.items() for c in k]
    # 데칼 색에도 자연스러운 selout 매핑 추가
    sel += ["B" + "K", "K" + "K", "n" + "K", "p" + "K", "q" + "n"]

    idle = [
        pose_case1_hq(bob=0.0, hair_sway=0.0, blink=False),
        pose_case1_hq(bob=-0.45, hair_sway=1.1, blink=False),
        pose_case1_hq(bob=-0.25, hair_sway=-0.8, blink=True),
        pose_case1_hq(bob=0.25, hair_sway=-1.1, blink=False),
    ]
    walk = [
        pose_case1_hq(bob=0.0, lx=1.0, rx=-1.0, ll=0.3, rl=0.0, lean=1.0, hair_sway=1.9),
        pose_case1_hq(bob=0.95, lx=0.45, rx=-0.35, ll=0.0, rl=1.8, lean=1.35, hair_sway=3.0),
        pose_case1_hq(bob=0.45, lx=-0.25, rx=0.35, ll=0.0, rl=2.4, lean=1.25, hair_sway=2.2),
        pose_case1_hq(bob=0.0, lx=-1.0, rx=1.0, ll=0.0, rl=0.3, lean=1.0, hair_sway=-1.9),
        pose_case1_hq(bob=0.95, lx=-0.35, rx=0.45, ll=1.8, rl=0.0, lean=1.35, hair_sway=-3.0),
        pose_case1_hq(bob=0.45, lx=0.35, rx=-0.25, ll=2.4, rl=0.0, lean=1.25, hair_sway=-2.2),
    ]
    clips = [("Idle", 220, "loop", idle), ("Walk", 110, "loop", walk)]

    lines = [
        "canvas 1",
        f"cell {CELL[0]} {CELL[1]}",
        *pal,
        "part face_open 40 24",
        "    grid",
        *["        " + row for row in make_face_part(blink=False)],
        "    end",
        "end",
        "part face_blink 40 24",
        "    grid",
        *["        " + row for row in make_face_part(blink=True)],
        "    end",
        "end",
        "part plaid_tex 16 16",
        "    grid",
        *["        " + row for row in make_plaid_part()],
        "    end",
        "end",
    ]

    for clip_name, ms, mode, poses in clips:
        tag = clip_name.lower()
        for k in range(8):
            yaw = 45 * k
            for fi, body in enumerate(poses):
                lines += [
                    f"frame {tag}_{k}_{fi}",
                    f"    model {yaw} {PITCH} {ORIGIN[0]} {ORIGIN[1]} smooth {SMOOTH} contour {CONTOUR} scale {SCALE} blend material style anime ao 0.9 crease 1.0",
                    *["    " + p for p in body],
                    "    end",
                    "    outline Z",
                    "    rim Z -1 -1 " + " ".join(rim),
                    "    selout Z " + " ".join(sel),
                    "end",
                ]

    lines += [
        "sheet",
        "    directions 8",
        "    tinted false",
        "    pixels_per_meter 32",
    ]
    for clip_name, ms, mode, poses in clips:
        tag = clip_name.lower()
        lines.append(f"    clip {clip_name} {ms} {mode}")
        for k in range(8):
            lines.append("        row " + " ".join(f"{tag}_{k}_{fi}" for fi in range(len(poses))))
        lines.append("    end")
    lines += [
        "end",
        "output",
        "    image iso_case1_hq.png",
        "    sheet iso_case1_hq.sheet.ron",
        "end",
    ]

    OUT_DIR.mkdir(parents=True, exist_ok=True)
    cpath = OUT_DIR / "iso_case1_hq.canvas"
    cpath.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    subprocess.run([str(WC), "build", str(cpath)], check=True)
    print("BUILT", cpath)


if __name__ == "__main__":
    build_hq_sheet()
