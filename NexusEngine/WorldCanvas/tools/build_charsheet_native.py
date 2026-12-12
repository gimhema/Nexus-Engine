"""CharSheet 전 7종 — 100% 순수 WorldCanvas 네이티브(`model` + `vector`, PNG 미사용!) 8방향 Idle · Walk · Attack 빌더.

- `image` / `deform` 복사붙여넣기 ZERO: 모든 프레임이 WorldCanvas 네이티브 2.5D SDF(`model`, 적응형 9× MSAA `aa 3`)와
  16× MSAA 2D 벡터(`vector`, 256×160 원화 직계 페이스 데칼 · 64×64 의상 텍스처 · 8방향 공격 VFX)로 렌더링된다.
- ~5.8등신 늘씬한 서브컬처 비율 (`SCALE = 3.05`, `LEG_H = 30.0`, `TORSO_H = 14.8`, `HR = 5.4`, 셀 `224×264`).
- CharSheet 번호 매핑:
    - `charsheet_case1`: Hoodie Bunny Girl (`pop`)
    - `charsheet_case2`: Silver Hair School Uniform (`airy`)
    - `charsheet_case3`: Kitsune Ninja Warrior (`noir`)
    - `charsheet_case4`: Silver Hair Samurai Warrior (`gacha`)
    - `charsheet_case5`: Academy Student with Book (`vn`)
    - `charsheet_case6`: White Witch Archer (`watercolor`)
    - `charsheet_case7`: Silver Hair Gothic Lolita (`cel`)
- 클립 3종 (WorldEditor `SheetFile` 100% 호환):
    - `Idle` (6f, 150ms loop): 호흡·눈 깜빡임·머리카락/코트 흔들림
    - `Walk` (6f, 105ms loop): 진짜 3D 다리 교차 보폭·무릎 굽힘·팔 교차 스윙·체중 바운스·코트 펄럭임
    - `Attack` (6f, 95ms once): 실제 3D 발도·오다치 휘두르기·쌍검 교차 베기·활시위 당기기·마도서 시전 + 8방향 깊이정렬 VFX
"""
import math
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parent))
from iso8 import cap, ell, f, sph
from iso_monsters import toward
from iso_objhead import cone
from vec25d_cases_all import (
    make_case1_plaid_tex,
    make_case2_dress_tex,
    make_case3_frill_tex,
    make_case4_fishnet_tex,
    make_case4_skirt_tex,
    make_case5_skirt_tex,
    make_case6_brocade_tex,
    make_case7_coat_tex,
    make_case7_fishnet_l_tex,
    make_case7_fishnet_r_tex,
    make_face_case2 as make_face_witch,
    make_face_case6 as make_face_kitsune,
    make_face_case7 as make_face_samurai,
)

ROOT = Path(r"C:\ws_git\Nexus-Engine\NexusEngine\WorldCanvas")
OUT_DIR = ROOT / "sprites" / "charsheet"
WC = ROOT / "target" / "release" / "worldcanvas.exe"

CELL = (224, 264)
ORIGIN = (112, 236)
PITCH = 30
SCALE = 3.05

# ~5.8등신 늘씬한 원화 서브컬처 비율 (총 키 ≈ 57.5 × 3.05 = 175~205px, 셀 264px 에 완벽 비율!)
HR = 5.4
LEG_H = 30.0
TORSO_H = 14.8
NECK_H = 2.0


def n(v):
    return f"{v:.2f}"


def add_vec(a, b, s=1.0):
    return (a[0] + b[0] * s, a[1] + b[1] * s, a[2] + b[2] * s)


def lerp3(a, b, t):
    return (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t)


def ribbon(ramp, p0, p1, p2, r0, r1):
    return f"    ribbon {ramp} {' '.join(map(f, (*p0, *p1, *p2, r0, r1)))}"


# ══════════════════════════════════════════════════════════════════════════════
# 신규 256×160 원화 직계 페이스 4종 (case1 버니 / case2 에어리 / case5 아카데미 / case7 고스)
# (case3 키츠네, case4 사무라이, case6 마녀궁수는 검증된 256×160 직계 페이스 재사용!)
# ══════════════════════════════════════════════════════════════════════════════
def make_face_bunny(blink=False):
    """CharSheet case1 (256×160): Hoodie Bunny Girl — 스트릿·VTuber 고대비 팝 츠리메 + 흑적 앞머리 + X핀!"""
    cmds = []
    add = lambda s: cmds.append("        " + s)
    for side, cx in ((-1, 72.0), (1, 184.0)):
        add(f"stroke #1c0e18ee 4.2 2.0 d M {n(cx-side*20)} 46 Q {n(cx)} 40 {n(cx+side*22)} 42")
        ey = 84.0
        ew, eh = 34.0, 29.5
        if blink:
            add(f"stroke #140810ff 6.8 2.8 d M {n(cx-28)} {n(ey+4)} Q {n(cx)} {n(ey-12)} {n(cx+28)} {n(ey+2)}")
            add(f"stroke #884856aa 2.4 0.9 d M {n(cx-20)} {n(ey-14)} Q {n(cx)} {n(ey-22)} {n(cx+20)} {n(ey-14)}")
        else:
            add(f"ellipse {n(cx)} {n(ey+2)} {n(ew)} {n(eh)} 0 fill #fefafc grad #d8cee4 {n(cx)} {n(ey-eh)} {n(cx)} {n(ey-2)}")
            ix = cx + (3.2 if side == -1 else -3.2)
            irx, iry = 24.8, 26.8
            add(f"ellipse {n(ix)} {n(ey+2)} {n(irx)} {n(iry)} 0 fill #48061c grad #f21c58 {n(ix)} {n(ey-iry*0.72)} {n(ix)} {n(ey+iry*0.44)}")
            add(f"glow {n(ix)} {n(ey+iry*0.54)} {n(irx*0.92)} {n(iry*0.50)} #ff94b8ff")
            add(f"glow {n(ix)} {n(ey+iry*0.64)} {n(irx*0.62)} {n(iry*0.32)} #ffe4f0fa")
            add(f"ellipse {n(ix)} {n(ey+1.5)} {n(irx*0.38)} {n(iry*0.44)} 0 fill #24040eee")
            add(f"ellipse {n(ix)} {n(ey-iry*0.50)} {n(irx*0.88)} {n(iry*0.42)} 0 fill #48061ccc")
            inner_x = cx - side * (ew * 0.96)
            outer_x = cx + side * (ew * 1.04)
            add(f"stroke #140810ff 6.0 11.8 d M {n(inner_x)} {n(ey-eh*0.30)} Q {n(cx)} {n(ey-eh*1.32)} {n(outer_x)} {n(ey-eh*0.42)}")
            add(f"stroke #140810ff 7.8 1.6 d M {n(outer_x-side*3)} {n(ey-eh*0.48)} Q {n(outer_x+side*7)} {n(ey-eh*0.78)} {n(outer_x+side*13)} {n(ey-eh*1.16)}")
            add(f"stroke #180a14dd 3.6 1.2 d M {n(outer_x-side*4)} {n(ey+eh*0.74)} Q {n(cx+side*ew*0.4)} {n(ey+eh*1.04)} {n(cx-side*ew*0.2)} {n(ey+eh*1.02)}")
            add(f"stroke #884856aa 3.0 1.0 d M {n(cx-ew*0.64)} {n(ey-eh*1.12)} Q {n(cx)} {n(ey-eh*1.50)} {n(cx+ew*0.68)} {n(ey-eh*1.08)}")
            # 4각 다이아 별빛 캣치라이트!
            sx, sy = ix - irx * 0.42, ey - iry * 0.36
            add(f"path fill #ffffff d M {n(sx)} {n(sy-9.5)} L {n(sx+3.6)} {n(sy-3.0)} L {n(sx+9.5)} {n(sy)} L {n(sx+3.6)} {n(sy+3.0)} L {n(sx)} {n(sy+9.5)} L {n(sx-3.6)} {n(sy+3.0)} L {n(sx-9.5)} {n(sy)} L {n(sx-3.6)} {n(sy-3.0)} Z")
            add(f"ellipse {n(ix+irx*0.42)} {n(ey+iry*0.42)} {n(irx*0.22)} {n(iry*0.18)} 0 fill #ffffff")
        bx = cx + side * 9.0
        add(f"glow {n(bx)} {n(ey+eh+10.0)} 34.0 16.0 #ff6a8c68")
        add(f"stroke #f46c9099 2.6 1.2 d M {n(bx-8)} {n(ey+eh+6)} L {n(bx-4)} {n(ey+eh+14)}")
        add(f"stroke #f46c9099 2.6 1.2 d M {n(bx+4)} {n(ey+eh+6)} L {n(bx+8)} {n(ey+eh+14)}")

    add("ellipse 128 109 2.0 2.4 0 fill #d0888284")
    # 장난기 있는 고양이 웃음 입!
    add("path fill #fa92a0 grad #dc526a 128 120 128 136 stroke #843846 2.8 d M 115 123 Q 128 120 141 123 Q 138 136 128 137 Q 118 136 115 123 Z")
    add("ellipse 128 132 7.2 3.2 0 fill #ffc8cebb")

    # 흑적 투톤 뾰족한 스트릿 앞머리 + 시그니처 X 헤어핀!
    add("path fill #1c122055 d M 0 0 L 256 0 L 256 44 L 0 44 Z")
    for xm, w0, tip_y, col_t, col_b in (
        (16, 20, 64, "#1e1a28", "#c81848"),
        (46, 18, 56, "#1e1a28", "#262030"),
        (78, 16, 58, "#e21e4e", "#ff5286"),
        (110, 15, 64, "#1e1a28", "#2a2234"),
        (134, 16, 66, "#e21e4e", "#ff5286"),
        (166, 16, 56, "#1e1a28", "#262030"),
        (198, 18, 58, "#1e1a28", "#c81848"),
        (234, 20, 64, "#1e1a28", "#221c2c"),
    ):
        add(f"path fill {col_t} grad {col_b} {xm} 0 {xm} {tip_y} d M {n(xm-w0)} 0 L {n(xm+w0)} 0 Q {n(xm+w0*0.35)} {n(tip_y*0.65)} {xm} {tip_y} Q {n(xm-w0*0.35)} {n(tip_y*0.65)} {n(xm-w0)} 0 Z")
    # 붉은 X 핀 포인트
    add("stroke #ff3c6eff 5.2 5.2 d M 150 22 L 172 44")
    add("stroke #ff3c6eff 5.2 5.2 d M 172 22 L 150 44")
    return cmds


def make_face_airy(blink=False):
    """CharSheet case2 (256×160): Silver Hair School Uniform — 하이키 에어리 파스텔·라노벨 뽀샤시 페이스!"""
    cmds = []
    add = lambda s: cmds.append("        " + s)
    for side, cx in ((-1, 72.0), (1, 184.0)):
        add(f"stroke #96a0cc99 3.0 1.4 d M {n(cx-side*18)} 45 Q {n(cx)} 39 {n(cx+side*20)} 46")
        ey = 84.0
        ew, eh = 34.0, 32.0
        if blink:
            add(f"stroke #5c445cb8 5.2 2.2 d M {n(cx-28)} {n(ey+4)} Q {n(cx)} {n(ey-10)} {n(cx+28)} {n(ey+4)}")
            add(f"stroke #b4889466 2.2 0.9 d M {n(cx-20)} {n(ey-14)} Q {n(cx)} {n(ey-22)} {n(cx+20)} {n(ey-14)}")
        else:
            add(f"ellipse {n(cx)} {n(ey+2)} {n(ew)} {n(eh)} 0 fill #ffffff grad #e4e2f6 {n(cx)} {n(ey-eh)} {n(cx)} {n(ey-4)}")
            ix = cx + (3.0 if side == -1 else -3.0)
            irx, iry = 26.0, 29.5
            # 촉촉한 라벤더-자수정 파스텔 홍채
            add(f"ellipse {n(ix)} {n(ey+2)} {n(irx)} {n(iry)} 0 fill #523c62 grad #a284b4 {n(ix)} {n(ey-iry*0.72)} {n(ix)} {n(ey+iry*0.46)}")
            add(f"glow {n(ix)} {n(ey+iry*0.54)} {n(irx*0.92)} {n(iry*0.52)} #f4e8faff")
            add(f"glow {n(ix)} {n(ey+iry*0.64)} {n(irx*0.64)} {n(iry*0.34)} #fffafffa")
            add(f"ellipse {n(ix)} {n(ey+1.5)} {n(irx*0.34)} {n(iry*0.38)} 0 fill #3a2842bb")
            add(f"ellipse {n(ix)} {n(ey-iry*0.50)} {n(irx*0.86)} {n(iry*0.38)} 0 fill #523c6288")
            inner_x = cx - side * (ew * 0.94)
            outer_x = cx + side * (ew * 1.02)
            # 검정 없는 코코아-라벤더 속눈썹!
            add(f"stroke #5c445cb8 4.2 8.2 d M {n(inner_x)} {n(ey-eh*0.30)} Q {n(cx)} {n(ey-eh*1.26)} {n(outer_x)} {n(ey-eh*0.24)}")
            add(f"stroke #5c445cb8 4.0 1.2 d M {n(outer_x-side*3)} {n(ey-eh*0.28)} Q {n(outer_x+side*6)} {n(ey-eh*0.42)} {n(outer_x+side*10)} {n(ey-eh*0.60)}")
            add(f"stroke #b4889466 2.2 0.8 d M {n(cx-ew*0.45)} {n(ey+eh*0.95)} Q {n(cx)} {n(ey+eh*1.08)} {n(cx+ew*0.45)} {n(ey+eh*0.95)}")
            add(f"stroke #b4889466 2.2 0.8 d M {n(cx-ew*0.60)} {n(ey-eh*1.06)} Q {n(cx)} {n(ey-eh*1.40)} {n(cx+ew*0.60)} {n(ey-eh*1.02)}")
            # 3점 물방울 스파클 캣치라이트!
            add(f"ellipse {n(ix-irx*0.42)} {n(ey-iry*0.38)} {n(irx*0.40)} {n(iry*0.30)} -22 fill #ffffff")
            add(f"ellipse {n(ix+irx*0.38)} {n(ey+iry*0.44)} {n(irx*0.22)} {n(iry*0.20)} 0 fill #ffffffef")
            add(f"ellipse {n(ix+irx*0.44)} {n(ey-iry*0.24)} {n(irx*0.18)} {n(iry*0.18)} 0 fill #ffffffdd")
        bx = cx + side * 9.0
        add(f"glow {n(bx)} {n(ey+eh+10.0)} 42.0 20.0 #ff94ae74")

    add("ellipse 128 109 1.8 2.2 0 fill #d6989674")
    add("path fill #fca6ae grad #e47886 128 122 128 134 stroke #b8707c 2.2 d M 119 124 Q 128 122 137 124 Q 135 134 128 135 Q 121 134 119 124 Z")
    # 에어리 아이스-은발 시스루 앞머리 + 화이트 미니 헤어핀
    add("path fill #d4dcfa44 d M 0 0 L 256 0 L 256 42 L 0 42 Z")
    for xm, w0, tip_y in (
        (16, 18, 62), (42, 16, 56), (68, 14, 54), (94, 15, 58), (120, 14, 62),
        (144, 14, 60), (170, 15, 56), (196, 14, 54), (222, 16, 58), (244, 18, 64),
    ):
        add(f"path fill #f2f5ffda grad #d4e0ffbc {xm} 0 {xm} {tip_y} d M {n(xm-w0)} 0 L {n(xm+w0)} 0 Q {n(xm+w0*0.4)} {n(tip_y*0.65)} {xm} {tip_y} Q {n(xm-w0*0.4)} {n(tip_y*0.65)} {n(xm-w0)} 0 Z")
        add(f"stroke #9ca8dc77 1.4 0.6 d M {n(xm-w0*0.4)} 4 Q {n(xm-w0*0.15)} {n(tip_y*0.6)} {xm} {tip_y}")
    add("stroke #fffffffa 5.0 4.8 d M 64 36 L 94 28")
    return cmds


def make_face_vn(blink=False):
    """CharSheet case5 (256×160): Academy Student with Book — 2010s VN 글로시 바이올렛 눈 + 플럼 앞머리!"""
    cmds = []
    add = lambda s: cmds.append("        " + s)
    for side, cx in ((-1, 72.0), (1, 184.0)):
        add(f"stroke #643c54bb 3.4 1.6 d M {n(cx-side*18)} 46 Q {n(cx)} 40 {n(cx+side*20)} 47")
        ey = 84.0
        ew, eh = 33.5, 31.0
        if blink:
            add(f"stroke #341c2edd 5.8 2.4 d M {n(cx-28)} {n(ey+4)} Q {n(cx)} {n(ey-10)} {n(cx+28)} {n(ey+4)}")
            add(f"stroke #a46c7477 2.2 0.9 d M {n(cx-20)} {n(ey-14)} Q {n(cx)} {n(ey-22)} {n(cx+20)} {n(ey-14)}")
        else:
            add(f"ellipse {n(cx)} {n(ey+2)} {n(ew)} {n(eh)} 0 fill #fffcfe grad #dcd4e8 {n(cx)} {n(ey-eh)} {n(cx)} {n(ey-4)}")
            ix = cx + (3.2 if side == -1 else -3.2)
            irx, iry = 25.5, 28.5
            add(f"ellipse {n(ix)} {n(ey+2)} {n(irx)} {n(iry)} 0 fill #2c1c54 grad #7e60ba {n(ix)} {n(ey-iry*0.72)} {n(ix)} {n(ey+iry*0.46)}")
            add(f"glow {n(ix)} {n(ey+iry*0.54)} {n(irx*0.92)} {n(iry*0.50)} #e8dafcff")
            add(f"glow {n(ix)} {n(ey+iry*0.64)} {n(irx*0.62)} {n(iry*0.32)} #f8f2fffa")
            add(f"ellipse {n(ix)} {n(ey+1.5)} {n(irx*0.36)} {n(iry*0.40)} 0 fill #201238dd")
            add(f"ellipse {n(ix)} {n(ey-iry*0.50)} {n(irx*0.86)} {n(iry*0.38)} 0 fill #2c1c54aa")
            inner_x = cx - side * (ew * 0.94)
            outer_x = cx + side * (ew * 1.02)
            add(f"stroke #341c2edd 4.6 9.0 d M {n(inner_x)} {n(ey-eh*0.30)} Q {n(cx)} {n(ey-eh*1.26)} {n(outer_x)} {n(ey-eh*0.26)}")
            add(f"stroke #341c2edd 4.2 1.2 d M {n(outer_x-side*3)} {n(ey-eh*0.30)} Q {n(outer_x+side*6)} {n(ey-eh*0.46)} {n(outer_x+side*10)} {n(ey-eh*0.66)}")
            add(f"stroke #a46c7477 2.2 0.8 d M {n(cx-ew*0.45)} {n(ey+eh*0.95)} Q {n(cx)} {n(ey+eh*1.08)} {n(cx+ew*0.45)} {n(ey+eh*0.95)}")
            add(f"stroke #a46c7477 2.2 0.8 d M {n(cx-ew*0.60)} {n(ey-eh*1.06)} Q {n(cx)} {n(ey-eh*1.42)} {n(cx+ew*0.60)} {n(ey-eh*1.02)}")
            add(f"ellipse {n(ix-irx*0.42)} {n(ey-iry*0.36)} {n(irx*0.40)} {n(iry*0.30)} -22 fill #ffffff")
            add(f"ellipse {n(ix+irx*0.38)} {n(ey+iry*0.42)} {n(irx*0.22)} {n(iry*0.18)} 0 fill #ffffffef")
        bx = cx + side * 9.0
        add(f"glow {n(bx)} {n(ey+eh+10.0)} 36.0 17.0 #ff8aa25c")

    add("ellipse 128 109 1.9 2.3 0 fill #d08c8480")
    add("stroke #a8646c 3.8 2.6 d M 117 124 Q 128 132 139 124")

    # 부드러운 플럼-브라운 시스루 앞머리
    add("path fill #6e425a55 d M 0 0 L 256 0 L 256 44 L 0 44 Z")
    for xm, w0, tip_y in (
        (16, 18, 64), (42, 16, 56), (68, 15, 55), (94, 15, 60), (122, 15, 63),
        (148, 15, 61), (174, 15, 56), (200, 15, 55), (224, 16, 58), (244, 18, 64),
    ):
        add(f"path fill #8e5a76e2 grad #6a3e58cc {xm} 0 {xm} {tip_y} d M {n(xm-w0)} 0 L {n(xm+w0)} 0 Q {n(xm+w0*0.38)} {n(tip_y*0.65)} {xm} {tip_y} Q {n(xm-w0*0.38)} {n(tip_y*0.65)} {n(xm-w0)} 0 Z")
        add(f"stroke #4e2a4088 1.5 0.6 d M {n(xm-w0*0.4)} 4 Q {n(xm-w0*0.15)} {n(tip_y*0.6)} {xm} {tip_y}")
    add("glow 128 24 92 9 #f4cfe466")
    return cmds


def make_face_gothic(blink=False):
    """CharSheet case7 (256×160): Silver Hair Gothic Lolita — 플랫 셀애니 지토메 레몬옐로우 눈 + 은발 앞머리!"""
    cmds = []
    add = lambda s: cmds.append("        " + s)
    for side, cx in ((-1, 72.0), (1, 184.0)):
        add(f"stroke #928aa2aa 3.0 1.5 d M {n(cx-side*18)} 50 Q {n(cx)} 46 {n(cx+side*20)} 50")
        ey = 86.0
        if blink:
            add(f"stroke #302636ee 6.0 2.6 d M {n(cx-28)} {n(ey+4)} Q {n(cx)} {n(ey+12)} {n(cx+28)} {n(ey+4)}")
        else:
            # 직선 윗눈꺼풀 지토메 흰자
            add(f"path fill #faf7f9 grad #e0dae8 {n(cx)} {n(ey-16)} {n(cx)} {n(ey+2)} d "
                f"M {n(cx-32)} {n(ey-11)} L {n(cx+32)} {n(ey-11)} "
                f"Q {n(cx+33)} {n(ey+18)} {n(cx)} {n(ey+21)} Q {n(cx-33)} {n(ey+18)} {n(cx-32)} {n(ey-11)} Z")
            ix = cx + (2.4 if side == -1 else -2.4)
            # 2단 선명한 레몬옐로우 셀 홍채!
            add(f"ellipse {n(ix)} {n(ey+4)} 24.0 19.0 0 fill #f4d81c")
            add(f"path fill #b89006 d M {n(ix-24.5)} {n(ey-11)} L {n(ix+24.5)} {n(ey-11)} L {n(ix+23.0)} {n(ey+1.5)} L {n(ix-23.0)} {n(ey+1.5)} Z")
            add(f"ellipse {n(ix)} {n(ey+13.0)} 18.0 7.6 0 fill #ffff9aee")
            add(f"ellipse {n(ix)} {n(ey+3.5)} 8.0 8.8 0 fill #7c5c06cc")
            # 직선 극세필 지토메 아이라인
            add(f"stroke #2e2434ee 8.2 4.6 d M {n(cx-34)} {n(ey-11)} L {n(cx+34)} {n(ey-11)}")
            add(f"stroke #2e2434ee 4.2 1.2 d M {n(cx+side*31)} {n(ey-11)} L {n(cx+side*39)} {n(ey-13)}")
            add(f"stroke #b4889077 2.2 0.8 d M {n(cx-19)} {n(ey+21)} Q {n(cx)} {n(ey+23.5)} {n(cx+19)} {n(ey+21)}")
            add(f"ellipse {n(ix-10)} {n(ey-3)} 6.8 4.4 0 fill #ffffff")
            add(f"ellipse {n(ix+9.5)} {n(ey+11)} 4.0 3.2 0 fill #ffffffdd")
        bx = cx + side * 9.0
        add(f"glow {n(bx)} {n(ey+26)} 40.0 18.0 #ff7a9272")

    add("ellipse 128 111 1.8 2.2 0 fill #d0908878")
    add("stroke #b0727a 3.4 2.4 d M 122 126 Q 128 128 134 126")

    # 은발 직선적 셀 앞머리 + 작은 크림 헤어핀
    add("path fill #d4cedc44 d M 0 0 L 256 0 L 256 44 L 0 44 Z")
    for xm, w0, tip_y in (
        (16, 18, 66), (44, 16, 58), (72, 15, 56), (100, 15, 62), (128, 15, 64),
        (156, 15, 60), (184, 15, 56), (212, 16, 58), (240, 18, 66),
    ):
        add(f"path fill #f2eef6e4 grad #dcd6e4cc {xm} 0 {xm} {tip_y} d M {n(xm-w0)} 0 L {n(xm+w0)} 0 Q {n(xm+w0*0.35)} {n(tip_y*0.65)} {xm} {tip_y} Q {n(xm-w0*0.35)} {n(tip_y*0.65)} {n(xm-w0)} 0 Z")
        add(f"stroke #8c849877 1.4 0.6 d M {n(xm-w0*0.35)} 4 Q {n(xm-w0*0.1)} {n(tip_y*0.6)} {xm} {tip_y}")
    add("stroke #e8ca94ff 5.4 5.4 d M 166 36 L 196 36")
    return cmds


# ══════════════════════════════════════════════════════════════════════════════
# 공통 ~5.8등신 서브컬처 두상·헤어 헬퍼 (슬림 계란형 V라인 + 페더드 사이드락, 둥근 돔 느낌 제거!)
# ══════════════════════════════════════════════════════════════════════════════
def head_sleek(hx, hz, hr=HR, jaw_r=0.30, back_ramp="hair"):
    """늘씬한 5.8등신 원화 계란형 V턱 두상 + 자연스러운 후두부 헤어 볼륨."""
    return [
        ell("skin", (hx, 0, hz + 0.25), (hr * 0.90, hr * 0.94, hr * 0.94)),
        cone("skin", (hx + 0.50, 0, hz - hr * 0.96), (hx + 0.20, 0, hz - 0.5), hr * jaw_r, hr * 0.80),
        # 매끈한 둥근 헬멧 대신 살짝 납작하고 뒤로 뻗는 자연스러운 크라운+후두부 볼륨!
        ell(back_ramp, (hx - 1.15, 0, hz + 1.35), (hr * 1.02, hr * 1.06, hr * 0.94)),
        ell(back_ramp, (hx - 0.45, 0, hz + 2.35), (hr * 0.86, hr * 0.96, hr * 0.62)),
    ]


def back_hair_sleek(hx, hz, hair_sway, length=31.0, ramp="hair", tip_ramp=None, kick_x=0.0):
    """등 뒤로 풍성하고 가볍게 흩날리는 9가닥 테이퍼 롱헤어 (`kick_x`: 공격/질주 시 뒤로 휘날림)."""
    prims = []
    for sy, slen, rt, rb in (
        (0.0, length, 2.35, 0.36),
        (1.6, length - 0.8, 2.10, 0.32), (-1.6, length - 0.8, 2.10, 0.32),
        (3.1, length - 2.0, 1.90, 0.28), (-3.1, length - 2.0, 1.90, 0.28),
        (4.4, length - 4.0, 1.65, 0.24), (-4.4, length - 4.0, 1.65, 0.24),
        (5.3, length - 6.8, 1.35, 0.20), (-5.3, length - 6.8, 1.35, 0.20),
    ):
        p0 = (hx - 3.9 + abs(sy) * 0.22, sy, hz + 1.0)
        p1 = (hx - 6.4 - kick_x * 0.45 + abs(sy) * 0.28, sy * 1.18 + hair_sway * 0.28, hz - slen * 0.50)
        p2 = (hx - 8.6 - kick_x + abs(sy) * 0.35, sy * 1.38 + hair_sway * 0.65, hz - slen + abs(kick_x) * 0.35)
        if tip_ramp:
            pm = (0.25 * p0[0] + 0.5 * p1[0] + 0.25 * p2[0],
                  0.25 * p0[1] + 0.5 * p1[1] + 0.25 * p2[1],
                  0.25 * p0[2] + 0.5 * p1[2] + 0.25 * p2[2])
            p01 = toward(p0, p1, 0.5)
            p12 = toward(p1, p2, 0.5)
            rm = (rt + rb) * 0.5
            prims.append(ribbon(ramp, p0, p01, pm, rt, rm))
            prims.append(ribbon(tip_ramp, pm, p12, p2, rm * 0.98, rb))
        else:
            prims.append(ribbon(ramp, p0, p1, p2, rt, rb))
    return prims


def leg_kinematics(lean, side, fx, lift, hip_z):
    """5.8등신 긴 다리 3D 관절(엉덩이·무릎·발목) 계산 — 걷기/공격 시 무릎이 자연스럽게 앞쪽으로 굽음."""
    y = side * 2.05
    hip = (lean, y, hip_z)
    # 발이 들리거나 앞으로 나갈 때 무릎이 확실히 앞쪽으로 꺾임!
    knee_x = lean + fx * 0.58 + 0.6 + lift * 0.55
    knee_z = hip_z * 0.52 + lift * 0.72
    ankle_x = lean + fx - lift * 0.28
    ankle_z = 2.6 + lift
    return hip, (knee_x, y * 0.92, knee_z), (ankle_x, y * 0.86, ankle_z)


# ══════════════════════════════════════════════════════════════════════════════
# 1. CHARSHEET CASE 4: Silver Hair Samurai Warrior (`gacha` — 실제 3D 발도 & 오다치 150° 베기!)
# ══════════════════════════════════════════════════════════════════════════════
def pose_samurai(bob=0.0, lx=0.0, rx=0.0, ll=0.0, rl=0.0, lean=0.0, hair_sway=0.0, blink=False, atk=None):
    b = bob
    hip_z = LEG_H + b
    waist_z = hip_z + 4.8
    sh_z = hip_z + TORSO_H
    hz = sh_z + NECK_H + HR * 0.96
    stride = 7.2
    lxs, rxs = lx * stride, rx * stride
    hx = lean + 0.55
    kick = atk["kick"] if atk else 0.0
    prims = []

    # 1. 늘씬한 5.8등신 망사 스타킹 긴 다리 (오른다리 다이아 컷아웃 / 왼다리 검정 가터) + 힐 앵클부츠
    for side, fx, lift, mesh_ramp in ((1, lxs, ll, "mesh_l"), (-1, rxs, rl, "mesh_r")):
        hip, knee, ankle = leg_kinematics(lean, side, fx, lift, hip_z)
        boot_top = lerp3(knee, ankle, 0.54)
        prims += [
            cap(mesh_ramp, hip, knee, 1.80, 1.24),
            cap(mesh_ramp, knee, boot_top, 1.22, 1.00),
            cap("dark", boot_top, ankle, 1.08, 0.90),
            ell("dark", (ankle[0] + 1.35, ankle[1], max(1.15, ankle[2] - 1.35)), (2.85, 1.32, 1.15)),
            ell("armor", (boot_top[0], boot_top[1], boot_top[2] - 0.3), (1.16, 1.16, 0.30)),
            ell("armor", (boot_top[0] + 0.1, boot_top[1], boot_top[2] - 1.5), (1.12, 1.12, 0.28)),
        ]
        tex = "fishnet_l_tex" if side == 1 else "fishnet_r_tex"
        prims.append(f"    cyl_decal {mesh_ramp} {tex} {f(lerp3(hip, knee, 0.45)[0])} {f(hip[1] * 0.94)} {f(boot_top[2])} {f(hip_z)} 1")

    # 2. 화이트 기모노 랩 상의 + 검정 홀터넥 + 붉은 가슴끈 & 폼폼 + 검정 쇼츠 + 핫마젠타 플리츠 플랩 + 핑크 새시
    prims += [
        cap("skin", (lean + 0.2, 0, sh_z - 0.4), (lean + 0.4, 0, hz - HR * 0.65), 1.06, 0.98),
        cone("dark", (lean + 0.25, 0, sh_z - 0.2), (lean + 0.32, 0, sh_z + 1.1), 1.42, 1.26),
        cone("white", (lean + 0.1, 0, waist_z - 1.8), (lean + 0.1, 0, sh_z - 0.5), 3.25, 2.88),
        ell("skin", (lean + 2.4, 0, sh_z - 3.2), (1.05, 1.45, 1.20)),
        cap("red", (lean + 2.75, -1.9, sh_z - 1.5), (lean + 2.75, 1.9, sh_z - 1.5), 0.28, 0.28),
        sph("fur", (lean + 3.05, 0.0, sh_z - 2.4), 0.70),
        cap("red", (lean + 3.05, 0.0, sh_z - 2.9), (lean + 3.15, 0.0, sh_z - 4.2), 0.22, 0.18),
        cone("dark", (lean + 0.1, 0, hip_z - 2.8), (lean + 0.1, 0, waist_z - 0.8), 3.75, 3.15),
        # 핫마젠타 플리츠 스커트 플랩
        ribbon("magenta", (lean + 1.6, 2.3, waist_z - 0.5), (lean + 2.1 - kick * 0.2, 4.3, hip_z - 1.2), (lean + 1.9 - kick * 0.4, 5.2, hip_z - 6.2), 1.85, 2.25),
        ribbon("magenta", (lean + 1.6, -2.3, waist_z - 0.5), (lean + 2.1 - kick * 0.2, -4.3, hip_z - 1.2), (lean + 1.9 - kick * 0.4, -5.2, hip_z - 6.2), 1.85, 2.25),
        ribbon("magenta", (lean - 1.0, 2.9, waist_z - 0.5), (lean - 1.8 - kick * 0.3, 5.0, hip_z - 1.4), (lean - 2.2 - kick * 0.6, 5.8, hip_z - 6.4), 1.75, 2.15),
        ribbon("magenta", (lean - 1.0, -2.9, waist_z - 0.5), (lean - 1.8 - kick * 0.3, -5.0, hip_z - 1.4), (lean - 2.2 - kick * 0.6, -5.8, hip_z - 6.4), 1.75, 2.15),
        # 검정 오비 벨트 + 매듭
        ell("dark", (lean + 0.1, 0, waist_z - 0.7), (3.55, 3.75, 1.15)),
        sph("dark", (lean + 3.5, -1.2, waist_z - 0.9), 1.10),
        ell("dark", (lean + 3.3, -2.9, waist_z - 0.6), (0.90, 2.0, 1.30)),
        ell("dark", (lean + 3.3, 0.7, waist_z - 0.6), (0.90, 1.8, 1.20)),
        ell("white", (lean + 3.6, -2.9, waist_z - 0.6), (0.32, 1.7, 0.36)),
        ell("white", (lean + 3.6, 0.7, waist_z - 0.6), (0.32, 1.5, 0.34)),
        # 핑크 다이아몬드 새시 리본
        ribbon("pink_sash", (lean + 3.3, -2.1, waist_z - 1.5),
               (lean + 3.8 - kick * 0.4, -4.8, hip_z - 6.2),
               (lean + 2.8 - kick * 0.8, -6.4 + hair_sway * 0.35, 8.2 + b), 1.10, 0.52),
        ribbon("pink_sash", (lean + 3.3, -0.4, waist_z - 1.7),
               (lean + 3.6 - kick * 0.2, -1.2, hip_z - 4.0),
               (lean + 3.4 - kick * 0.4, -1.4, hip_z - 8.6), 0.90, 0.42),
        sph("red", (lean + 3.4 - kick * 0.5, -5.5 + hair_sway * 0.25, 13.6 + b), 0.58),
        sph("red", (lean + 3.1 - kick * 0.7, -6.0 + hair_sway * 0.3, 10.6 + b), 0.54),
    ]

    # 3. 좌우 비대칭 어깨 (왼어깨 설백 모피 숄 / 오른어깨 3단 사무라이 소데 갑옷)
    for fx_, fy_, fz_, fr_ in (
        (0.5, 4.3, sh_z + 0.4, 2.15), (-0.8, 5.0, sh_z - 0.2, 2.25),
        (1.5, 3.3, sh_z - 0.4, 1.85), (-1.9, 4.3, sh_z - 0.8, 2.05),
    ):
        prims.append(sph("fur", (lean + fx_, fy_, fz_), fr_))
    for ki, dz in enumerate((0.2, -1.3, -2.8)):
        prims.append(ell("armor", (lean + 0.1, -4.5 - ki * 0.22, sh_z + dz), (2.15, 1.00, 0.84)))
        prims.append(sph("red", (lean + 1.35, -5.0 - ki * 0.22, sh_z + dz), 0.34))

    # 4. 양팔 + 실제 3D 오다치 발도/휘두르기!
    l_sh = (lean, 3.9, sh_z - 1.1)
    r_sh = (lean, -3.9, sh_z - 1.1)
    if atk:
        l_el = add_vec(l_sh, atk["l_el"])
        l_hand = add_vec(l_sh, atk["l_hand"])
        r_el = add_vec(r_sh, atk["r_el"])
        r_hand = add_vec(r_sh, atk["r_hand"])
        drawn = atk.get("drawn", False)
    else:
        # 걷기 시 반대팔 교차 3D 스윙!
        l_el = (lean - lxs * 0.32 + 0.2, 5.8, sh_z - 6.8)
        l_hand = (lean - lxs * 0.85 + 1.0, 7.6, sh_z - 12.6)
        r_el = (lean - rxs * 0.32 + 0.2, -5.8, sh_z - 6.8)
        r_hand = (lean - rxs * 0.85 + 1.0, -7.6, sh_z - 12.6)
        drawn = False

    # 왼팔(+Y: 남색→페리윙클 와이드 후리소데 소매) + 오른팔(-Y: 설백 기모노 소매)
    l_drape = (l_el[0] - 0.6 - kick * 0.25, l_el[1] + 0.8, l_el[2] - 4.6)
    r_drape = (r_el[0] - 0.6 - kick * 0.25, r_el[1] - 0.8, r_el[2] - 4.6)
    prims += [
        cap("sleeve_l", l_sh, l_el, 1.55, 2.25),
        cap("sleeve_l", l_el, l_hand, 2.15, 1.35),
        cone("sleeve_l", l_drape, l_el, 2.6, 1.6),
        sph("dark", l_hand, 0.92),
        cap("white", r_sh, r_el, 1.55, 2.20),
        cap("white", r_el, r_hand, 2.10, 1.30),
        cone("white", r_drape, r_el, 2.5, 1.5),
        sph("dark", r_hand, 0.92),
    ]

    # 5. 앞트임 오픈 하오리 코트자락 (공격/보행 시 뒤로 힘차게 휘날림!)
    for ang_deg, rt, rb, spread_y, bot_z in (
        (180, 2.4, 3.1, 0.0, 10.0),
        (152, 2.3, 3.0, 4.8, 9.4), (-152, 2.3, 3.0, -4.8, 9.4),
        (124, 2.2, 2.9, 8.8, 8.6), (-124, 2.2, 2.9, -8.8, 8.6),
        (98,  2.0, 2.7, 11.4, 9.2), (-98,  2.0, 2.7, -11.4, 9.2),
    ):
        rad = math.radians(ang_deg)
        p0 = (lean + 3.1 * math.cos(rad) - 0.6, 3.4 * math.sin(rad), waist_z - 1.0)
        p1 = (lean + 6.2 * math.cos(rad) - 1.2 - kick * 0.5, spread_y * 0.72 + hair_sway * 0.25, 19.5 + b)
        p2 = (lean + 8.6 * math.cos(rad) - 1.6 - kick * 1.1, spread_y + hair_sway * 0.55, bot_z + b + abs(kick) * 0.45)
        prims.append(ribbon("coat", p0, p1, p2, rt, rb))

    # 6. 등 뒤 오다치 칼집 + 발도 시 오른손에 들린 진짜 3D 은빛 월광 오다치 대검!!
    s_hi = (lean - 4.0, 17.5, sh_z - 0.6)
    s_mid = (lean - 4.4, 4.8, hip_z + 0.8)
    s_lo = (lean - 4.6, -18.0, hip_z - 8.4)
    # 등 뒤 칼집은 항상 유지
    prims += [
        cap("armor", s_mid, s_lo, 0.92, 1.04),
        ell("armor", s_lo, (1.10, 1.38, 1.38)),
    ]
    if not drawn:
        # 납도 상태: 등 뒤에 자루 + 붉은 술
        prims += [
            cap("white", s_mid, s_hi, 0.68, 0.62),
            ell("dark", s_mid, (0.92, 1.20, 1.20)),
            sph("red", toward(s_mid, s_hi, 0.35), 0.44),
            sph("red", s_hi, 0.52),
            ribbon("red", s_hi, (s_hi[0] - 0.4, s_hi[1] + 0.6, s_hi[2] - 4.0), (s_hi[0] - 0.8, s_hi[1] + 0.4 + hair_sway * 0.3, s_hi[2] - 8.0), 0.36, 0.20),
        ]
    else:
        # 발도 상태: 오른손 `r_hand`에서 `blade_dir` 방향으로 24유닛 길이의 3D 월광 오다치 도신이 실제로 뻗어 베어냄!
        bx, by, bz = atk["blade_dir"]
        b_len = atk.get("blade_len", 23.0)
        pommel = (r_hand[0] - bx * 4.5, r_hand[1] - by * 4.5, r_hand[2] - bz * 4.5)
        guard = (r_hand[0] + bx * 1.4, r_hand[1] + by * 1.4, r_hand[2] + bz * 1.4)
        b_mid = (r_hand[0] + bx * (b_len * 0.55) - by * 1.2, r_hand[1] + by * (b_len * 0.55) + bx * 1.0, r_hand[2] + bz * (b_len * 0.55) + 0.8)
        b_tip = (r_hand[0] + bx * b_len, r_hand[1] + by * b_len, r_hand[2] + bz * b_len)
        prims += [
            cap("white", pommel, guard, 0.58, 0.64),
            ell("dark", guard, (1.15, 1.15, 0.85)),
            # 휘어진 날카로운 은빛-아이스블루 3D 오다치 도신!
            ribbon("blade", guard, b_mid, b_tip, 0.95, 0.24),
            sph("red", pommel, 0.50),
            ribbon("red", pommel, (pommel[0] - 1.5, pommel[1], pommel[2] - 3.6), (pommel[0] - 3.0, pommel[1], pommel[2] - 6.8), 0.34, 0.16),
        ]

    # 7. 늘씬한 5.8등신 가챠 두상 + 페더드 설백 헤어 윙 + 256×160 보석 페이스 데칼
    prims += head_sleek(hx, hz, hr=HR, jaw_r=0.28, back_ramp="hair")
    prims += [
        ribbon("hair", (hx + 0.9, HR * 0.96, hz + 1.2), (hx + 1.8, HR * 1.04, hz - 7.4), (hx + 1.3, HR * 0.92 + hair_sway * 0.25, hz - 20.0), 1.32, 0.22),
        ribbon("hair", (hx + 0.9, -HR * 0.96, hz + 1.2), (hx + 1.8, -HR * 1.04, hz - 7.4), (hx + 1.3, -HR * 0.92 + hair_sway * 0.25, hz - 20.0), 1.32, 0.22),
        # 원화 시그니처: 사선으로 퍼지는 페더드 설백 헤어 윙!
        ribbon("hair", (hx - 0.2, HR * 0.84, hz + 2.0), (hx - 1.4 - kick * 0.2, HR * 1.34, hz - 1.6), (hx - 2.6 - kick * 0.4, HR * 1.76 + hair_sway * 0.3, hz - 8.4), 1.05, 0.15),
        ribbon("hair", (hx - 0.2, -HR * 0.84, hz + 2.0), (hx - 1.4 - kick * 0.2, -HR * 1.34, hz - 1.6), (hx - 2.6 - kick * 0.4, -HR * 1.76 + hair_sway * 0.3, hz - 8.4), 1.05, 0.15),
        # 관자놀이 꽃/리본/방울 장식
        sph("magenta", (hx + 0.9, -HR * 0.96, hz + 3.6), 0.95),
        sph("sleeve_l", (hx + 0.6, -HR * 1.04, hz + 2.4), 0.84),
        ribbon("sleeve_l", (hx + 0.2, -HR * 1.06, hz + 1.8), (hx - 0.6, -HR * 1.34, hz - 4.0), (hx - 1.4, -HR * 1.54 + hair_sway * 0.2, hz - 11.2), 0.50, 0.16),
        sph("red", (hx + 0.8, HR * 1.00, hz + 2.5), 0.85),
        sph("magenta", (hx + 1.0, HR * 1.15, hz - 1.8), 0.86),
        sph("sleeve_l", (hx + 0.4, HR * 1.28, hz - 2.0), 0.86),
    ]
    prims += back_hair_sleek(hx, hz, hair_sway, length=32.0, ramp="hair", kick_x=kick)

    face_part = "face_blink" if blink else "face_open"
    prims += [
        f"    gloss hair {f(hz + 3.2)} 1.1",
        f"    tint hair {f(hz - 4.0)} {f(hz - 28.0)} #b4c8fa 0.5",
        f"    tint sleeve_l {f(sh_z - 1.0)} {f(sh_z - 11.0)} #1c1a2e 0.7",
        f"    decal skin {face_part} {f(hx)} 0 {f(hz)} 128 84 -3",
        f"    cyl_decal coat coat_tex {f(lean - 2.0)} 0 {f(8.2 + b)} {f(waist_z - 1.2)} 2",
    ]
    return prims


# ══════════════════════════════════════════════════════════════════════════════
# 2. CHARSHEET CASE 3: Kitsune Ninja Warrior (`noir` — 낮은 닌자 크라우치 + 쌍검 발도 X-슬래시!)
# ══════════════════════════════════════════════════════════════════════════════
def pose_kitsune(bob=0.0, lx=0.0, rx=0.0, ll=0.0, rl=0.0, lean=0.0, hair_sway=0.0, blink=False, atk=None):
    b = bob
    hip_z = LEG_H + b
    waist_z = hip_z + 4.8
    sh_z = hip_z + TORSO_H
    hz = sh_z + NECK_H + HR * 0.96
    stride = 7.4
    lxs, rxs = lx * stride, rx * stride
    hx = lean + 0.55
    kick = atk["kick"] if atk else 0.0
    prims = []

    # 1. 글로시 칠흑·크림슨 아머 사이하이 부츠 & 5.8등신 긴 다리
    for side, fx, lift in ((1, lxs, ll), (-1, rxs, rl)):
        hip, knee, ankle = leg_kinematics(lean, side, fx, lift, hip_z)
        prims += [
            cap("crimson", hip, toward(hip, knee, 0.34), 1.82, 1.56),
            cap("suit", toward(hip, knee, 0.30), knee, 1.58, 1.24),
            cap("suit", knee, ankle, 1.24, 0.92),
            ell("crimson", knee, (1.36, 1.32, 0.48)),
            ell("suit", (ankle[0] + 1.35, ankle[1], max(1.15, ankle[2] - 1.35)), (2.85, 1.36, 1.15)),
            ell("crimson", (ankle[0] + 1.5, ankle[1], max(1.9, ankle[2] - 0.5)), (1.24, 1.00, 0.34)),
        ]

    # 2. 크림슨 상체 홀터 + 글로시 칠흑 오프숄더 바디슈트 + 금박 벚꽃 브로케이드 스커트
    prims += [
        cap("skin", (lean + 0.2, 0, sh_z - 0.4), (lean + 0.4, 0, hz - HR * 0.65), 1.06, 0.98),
        cone("suit", (lean + 0.25, 0, sh_z + 0.0), (lean + 0.3, 0, sh_z + 1.1), 1.30, 1.20),
        cone("crimson", (lean + 0.1, 0, sh_z - 4.6), (lean + 0.1, 0, sh_z + 0.2), 3.2, 2.9),
        ell("crimson", (lean + 0.1, 2.7, sh_z - 1.1), (2.0, 2.0, 1.38)),
        ell("crimson", (lean + 0.1, -2.7, sh_z - 1.1), (2.0, 2.0, 1.38)),
        ell("skin", (lean + 2.5, 0, sh_z - 3.8), (1.15, 1.9, 0.90)),
        cap("suit", (lean + 2.5, -1.5, sh_z - 0.6), (lean + 2.7, 1.5, sh_z - 3.8), 0.26, 0.26),
        cap("suit", (lean + 2.5, 1.5, sh_z - 0.6), (lean + 2.7, -1.5, sh_z - 3.8), 0.26, 0.26),
        cone("suit", (lean + 0.1, 0, waist_z - 2.6), (lean + 0.1, 0, sh_z - 3.8), 3.25, 3.35),
        cone("suit", (lean + 0.05, 0, hip_z - 1.0), (lean + 0.1, 0, waist_z - 2.0), 3.8, 3.2),
        ell("trim", (lean + 0.2, 0, sh_z - 3.8), (3.45, 4.3, 0.40)),
        sph("trim", (lean + 3.35, 0, sh_z - 4.8), 0.54),
        ribbon("crimson", (lean + 3.3, 0.4, sh_z - 5.1), (lean + 3.7 - kick * 0.3, 1.4, waist_z - 1.2), (lean + 3.5 - kick * 0.6, 2.2 + hair_sway * 0.25, hip_z - 2.6), 0.68, 0.30),
        ribbon("crimson", (lean + 3.3, -0.4, sh_z - 5.1), (lean + 3.7 - kick * 0.3, -1.4, waist_z - 1.2), (lean + 3.5 - kick * 0.6, -2.2 + hair_sway * 0.25, hip_z - 2.6), 0.68, 0.30),
        cone("skirt", (lean, 0, hip_z - 9.0), (lean, 0, hip_z + 0.5), 6.2, 3.8),
    ]

    # 3. 허리 뒤쪽 가로 쌍검 칼집 (발도 시 빈 칼집 유지, 손에 진짜 3D 쌍검 카타나!)
    prims += [
        cap("scarlet", (lean - 3.4, -14.8, hip_z - 0.6), (lean - 3.0, 12.6, hip_z - 1.6), 0.80, 0.72),
        cap("gold", (lean - 3.4, -15.1, hip_z - 0.6), (lean - 3.35, -13.6, hip_z - 0.65), 0.85, 0.85),
        cap("scabbard", (lean - 3.6, -13.0, hip_z - 2.6), (lean - 3.2, 14.6, hip_z - 3.0), 0.74, 0.68),
        cap("gold", (lean - 3.2, 13.2, hip_z - 3.0), (lean - 3.15, 15.0, hip_z - 3.0), 0.78, 0.78),
    ]

    l_sh = (lean, 3.8, sh_z - 1.2)
    r_sh = (lean, -3.8, sh_z - 1.2)
    if atk:
        l_el = add_vec(l_sh, atk["l_el"])
        l_hand = add_vec(l_sh, atk["l_hand"])
        r_el = add_vec(r_sh, atk["r_el"])
        r_hand = add_vec(r_sh, atk["r_hand"])
        drawn = atk.get("drawn", False)
    else:
        l_el = (lean - lxs * 0.35 + 0.3, 5.0, sh_z - 6.6)
        l_hand = (lean - lxs * 0.85 + 1.0, 5.8, sh_z - 12.2)
        r_el = (lean - rxs * 0.35 + 0.3, -5.0, sh_z - 6.4)
        r_hand = (lean - rxs * 0.85 + 1.6, -5.6, sh_z - 12.0)
        drawn = False

    for side, sh, el, hand in ((1, l_sh, l_el, l_hand), (-1, r_sh, r_el, r_hand)):
        prims += [
            cap("suit", sh, el, 1.18, 1.08),
            ell("crimson", el, (1.22, 1.22, 0.60)),
            cap("suit", el, hand, 1.10, 0.90),
            sph("crimson", toward(el, hand, 0.92), 0.84),
            ribbon("crimson", el, (el[0] - 0.8 - kick * 0.3, el[1] + side * 1.4, el[2] - 3.6),
                   (el[0] - 1.4 - kick * 0.6, el[1] + side * 2.0 + hair_sway * 0.25, el[2] - 7.8), 0.32, 0.14),
        ]

    if drawn:
        # 진짜 3D 쌍검 카타나 (양손에서 날카로운 강철+크림슨 광택 도신!)
        for hand, bdir in ((r_hand, atk["r_blade"]), (l_hand, atk["l_blade"])):
            bx, by, bz = bdir
            blen = 16.2
            pom = (hand[0] - bx * 3.2, hand[1] - by * 3.2, hand[2] - bz * 3.2)
            grd = (hand[0] + bx * 1.2, hand[1] + by * 1.2, hand[2] + bz * 1.2)
            bmid = (hand[0] + bx * blen * 0.52, hand[1] + by * blen * 0.52, hand[2] + bz * blen * 0.52 + 0.6)
            btip = (hand[0] + bx * blen, hand[1] + by * blen, hand[2] + bz * blen)
            prims += [
                cap("suit", pom, grd, 0.50, 0.52),
                ell("gold", grd, (0.95, 0.95, 0.45)),
                ribbon("blade", grd, bmid, btip, 0.72, 0.18),
            ]
    else:
        prims += [
            cap("suit", (r_hand[0] + 1.6, r_hand[1] - 0.5, r_hand[2] + 3.0), (r_hand[0] - 2.4, r_hand[1] - 2.6, r_hand[2] - 4.2), 0.54, 0.48),
            ell("gold", (r_hand[0] + 1.6, r_hand[1] - 0.5, r_hand[2] + 3.0), (0.98, 0.98, 0.35)),
        ]

    # 4. 5.8등신 쿨 누아르 두상 + 칠흑·네온핑크 롱헤어 + 여우가면!
    prims += head_sleek(hx, hz, hr=HR, jaw_r=0.26, back_ramp="hair")
    prims += [
        ribbon("hair", (hx + 0.9, HR * 0.96, hz + 1.2), (hx + 1.9, HR * 1.06, hz - 7.4), (hx + 1.3, HR * 0.96 + hair_sway * 0.3, hz - 21.0), 1.36, 0.22),
        ribbon("hair", (hx + 0.9, -HR * 0.96, hz + 1.2), (hx + 1.9, -HR * 1.06, hz - 7.4), (hx + 1.3, -HR * 0.96 + hair_sway * 0.3, hz - 21.0), 1.36, 0.22),
        ell("gold", (hx + 0.4, HR * 1.04, hz + 0.9), (1.05, 0.60, 1.05)),
        ribbon("crimson", (hx + 0.2, HR * 1.08, hz + 0.2), (hx + 0.0, HR * 1.14, hz - 2.6), (hx - 0.2, HR * 1.18, hz - 5.2), 0.30, 0.14),
        ribbon("hair", (hx - 3.8, 4.2, hz - 3.5), (hx - 5.8 - kick * 0.4, 7.4 + hair_sway * 0.3, hz - 15.0), (hx - 6.8 - kick * 0.9, 9.6 + hair_sway * 0.55, hz - 26.5), 1.80, 0.26),
        ribbon("hair", (hx - 3.8, -4.2, hz - 3.5), (hx - 5.8 - kick * 0.4, -7.4 + hair_sway * 0.3, hz - 15.0), (hx - 6.8 - kick * 0.9, -9.6 + hair_sway * 0.55, hz - 26.5), 1.80, 0.26),
    ]
    prims += back_hair_sleek(hx, hz, hair_sway, length=31.0, ramp="hair", kick_x=kick)

    # 칠흑·선홍·금장 여우가면 (오른쪽 위 관자놀이)
    mc = (hx + 1.0, 4.5, hz + 5.1)
    prims += [
        ell("mask", mc, (2.0, 2.8, 2.5)),
        cone("mask", (mc[0] + 0.7, mc[1] + 0.5, mc[2] - 2.2), (mc[0] + 2.0, mc[1] + 0.9, mc[2] - 3.1), 1.55, 0.62),
        cone("mask", (mc[0] - 0.35, mc[1] - 1.35, mc[2] + 1.6), (mc[0] - 0.55, mc[1] - 2.2, mc[2] + 5.8), 1.22, 0.20),
        cone("mask", (mc[0] - 0.35, mc[1] + 1.35, mc[2] + 1.6), (mc[0] - 0.55, mc[1] + 2.4, mc[2] + 5.8), 1.22, 0.20),
        cone("crimson", (mc[0] + 0.32, mc[1] - 1.35, mc[2] + 1.9), (mc[0] + 0.12, mc[1] - 2.0, mc[2] + 4.7), 0.68, 0.12),
        cone("crimson", (mc[0] + 0.32, mc[1] + 1.35, mc[2] + 1.9), (mc[0] + 0.12, mc[1] + 2.1, mc[2] + 4.7), 0.68, 0.12),
        ell("gold", (mc[0] + 1.55, mc[1] - 0.7, mc[2] - 0.1), (0.58, 0.95, 0.38)),
        ell("gold", (mc[0] + 1.55, mc[1] + 1.1, mc[2] + 0.1), (0.58, 0.95, 0.38)),
        sph("crimson", (mc[0] + 1.75, mc[1] + 0.2, mc[2] + 1.2), 0.52),
    ]

    face_part = "face_blink" if blink else "face_open"
    prims += [
        f"    gloss hair {f(hz + 3.0)} 0.9",
        f"    tint hair {f(hz - 14.0)} {f(hz - 31.0)} #ff74c6 0.72",
        f"    decal skin {face_part} {f(hx)} 0 {f(hz)} 128 84 -3",
        f"    cyl_decal skirt brocade_tex {f(lean)} 0 {f(hip_z - 9.0)} {f(hip_z + 0.5)} 2",
    ]
    return prims


# ══════════════════════════════════════════════════════════════════════════════
# 3. CHARSHEET CASE 6: White Witch Archer (`watercolor` — 활 들기 → 풀드로우 시위 당김 → 마법 화살 발사!)
# ══════════════════════════════════════════════════════════════════════════════
def pose_witch(bob=0.0, lx=0.0, rx=0.0, ll=0.0, rl=0.0, lean=0.0, hair_sway=0.0, blink=False, atk=None):
    b = bob
    hip_z = LEG_H + b
    waist_z = hip_z + 4.8
    sh_z = hip_z + TORSO_H
    hz = sh_z + NECK_H + HR * 0.95
    stride = 6.6
    lxs, rxs = lx * stride, rx * stride
    hx = lean + 0.5
    kick = atk["kick"] if atk else 0.0
    prims = []

    # 1. 긴 맨다리 + 화이트 롱부츠
    for side, fx, lift in ((1, lxs, ll), (-1, rxs, rl)):
        hip, knee, ankle = leg_kinematics(lean, side, fx, lift, hip_z)
        prims += [
            cap("skin", hip, knee, 1.78, 1.24),
            cap("white", knee, ankle, 1.30, 0.96),
            ell("cape", (knee[0], knee[1], knee[2] - 0.2), (1.52, 1.42, 0.60)),
            ell("white", (ankle[0] + 1.3, ankle[1], max(1.15, ankle[2] - 1.35)), (2.75, 1.36, 1.15)),
        ]

    # 2. 순백 앞트임 롱드레스 + 하늘색 칼라 케이프 + 짙은 브라운 화살통/안감
    prims += [
        cap("skin", (lean + 0.2, 0, sh_z - 0.4), (lean + 0.4, 0, hz - HR * 0.65), 1.06, 0.98),
        cone("white", (lean + 0.1, 0, waist_z - 2.0), (lean + 0.1, 0, sh_z - 0.5), 3.15, 2.75),
        cone("dress", (lean, 0, 8.6 + b), (lean, 0, hip_z + 1.8), 7.8, 3.55),
        ell("cape", (lean + 0.1, 0, sh_z - 0.8), (4.0, 4.7, 1.45)),
        cone("cape", (lean + 0.2, 0, sh_z - 0.2), (lean + 0.3, 0, sh_z + 1.3), 2.4, 2.0),
        sph("cape", (lean + 3.3, 0, sh_z - 2.1), 0.74),
        ell("cape", (lean + 3.3, 1.4, sh_z - 2.2), (0.64, 1.18, 0.66)),
        ell("cape", (lean + 3.3, -1.4, sh_z - 2.2), (0.64, 1.18, 0.66)),
        ribbon("cape", (lean + 3.3, 0.4, sh_z - 2.4), (lean + 3.5, 0.9, sh_z - 4.0), (lean + 3.6, 1.1, sh_z - 5.6), 0.40, 0.20),
        ribbon("cape", (lean + 3.3, -0.4, sh_z - 2.4), (lean + 3.5, -0.9, sh_z - 4.0), (lean + 3.6, -1.1, sh_z - 5.6), 0.40, 0.20),
        cap("dark", (lean - 1.6, 3.0, sh_z - 1.6), (lean - 4.6, 7.2, 16.5 + b), 1.25, 1.35),
        cap("dark", (lean - 1.6, -3.0, sh_z - 1.6), (lean - 4.6, -7.2, 16.5 + b), 1.25, 1.35),
        # 등 뒤 화살통 + 화살 깃!
        cap("dark", (lean - 3.4, 4.2, sh_z - 4.5), (lean - 4.6, 5.8, sh_z + 2.2), 1.15, 1.35),
        sph("white", (lean - 4.8, 5.6, sh_z + 3.2), 0.62),
        sph("white", (lean - 4.5, 6.5, sh_z + 2.8), 0.62),
        sph("gold", (lean + 2.7, 1.6, sh_z - 3.6), 0.56),
    ]
    for ang_deg, rt, rb in ((0, 1.9, 2.8), (26, 1.7, 2.5), (-26, 1.7, 2.5), (52, 1.5, 2.2), (-52, 1.5, 2.2), (74, 1.2, 1.8), (-74, 1.2, 1.8)):
        rad = math.radians(ang_deg)
        p0 = (lean - 1.9 * math.cos(rad), 3.9 * math.sin(rad), sh_z - 0.9)
        p1 = (lean - 5.0 * math.cos(rad) - kick * 0.4, 7.0 * math.sin(rad) + hair_sway * 0.22, hip_z - 2.2)
        p2 = (lean - 8.2 * math.cos(rad) - kick * 0.9, 10.2 * math.sin(rad) + hair_sway * 0.52, 12.2 + b)
        prims.append(ribbon("cape", p0, p1, p2, rt, rb))

    # 3. 양팔 + 실제 3D 은백색 리커브 활 조준/시위 당기기/화살 발사!
    l_sh = (lean, 3.7, sh_z - 1.0)
    r_sh = (lean, -3.7, sh_z - 1.0)
    if atk:
        l_el = add_vec(l_sh, atk["l_el"])
        l_hand = add_vec(l_sh, atk["l_hand"])
        r_el = add_vec(r_sh, atk["r_el"])
        r_hand = add_vec(r_sh, atk["r_hand"])
        bow_aim = atk.get("bow_aim", False)
        nock_draw = atk.get("nock_draw", 0.0)
        arrow_fly = atk.get("arrow_fly", 0.0)
    else:
        l_el = (lean - lxs * 0.30 + 0.5, 5.0, sh_z - 6.0)
        l_hand = (lean - lxs * 0.72 + 1.6, 5.4, sh_z - 11.2)
        r_el = (lean - rxs * 0.25 + 0.8, -5.0, sh_z - 5.8)
        r_hand = (lean - rxs * 0.50 + 3.2, -6.0, sh_z - 9.4)
        bow_aim = False
        nock_draw = 0.0
        arrow_fly = 0.0

    for side, sh, el, hand in ((1, l_sh, l_el, l_hand), (-1, r_sh, r_el, r_hand)):
        prims += [
            cap("lilac", sh, el, 1.38, 1.62),
            ell("white", el, (1.82, 1.82, 0.98)),
            cap("white", el, toward(el, hand, 0.86), 1.08, 0.92),
            ell("white", toward(el, hand, 0.84), (1.22, 1.22, 0.60)),
            sph("skin", hand, 0.88),
        ]

    if bow_aim:
        # 왼손(r_hand 로 전방 조준!)에 수직/살짝 기울어진 은백색 리커브 활 + 실제로 뒤로 당겨지는 시위 + 3D 빛나는 마법 화살!
        bh = r_hand
        b_top = (bh[0] + 1.0, bh[1] - 0.6, bh[2] + 13.5)
        b_bot = (bh[0] + 0.6, bh[1] - 0.6, bh[2] - 12.0)
        str_mid = l_hand if nock_draw > 0.1 else (bh[0] - 1.2, bh[1], bh[2])
        prims += [
            ribbon("bow", bh, (bh[0] + 4.8, bh[1] - 0.6, bh[2] + 7.2), b_top, 0.78, 0.32),
            ribbon("bow", bh, (bh[0] + 4.4, bh[1] - 0.6, bh[2] - 6.4), b_bot, 0.78, 0.32),
            ell("lilac", (bh[0] + 0.8, bh[1], bh[2]), (1.05, 0.85, 1.35)),
            # 당겨진 활시위 (상단 → 당기는 손 → 하단!)
            cap("dark", b_top, str_mid, 0.22, 0.22),
            cap("dark", str_mid, b_bot, 0.22, 0.22),
        ]
        if nock_draw > 0.1:
            # 3D 빛나는 마법 화살 시위에 장전!
            a_tail = str_mid
            a_tip = (bh[0] + 10.5, bh[1], bh[2] + 0.4)
            prims += [
                cap("arrow", a_tail, a_tip, 0.36, 0.32),
                cone("gold", (a_tip[0] - 1.2, a_tip[1], a_tip[2]), (a_tip[0] + 2.2, a_tip[1], a_tip[2]), 0.95, 0.12),
            ]
        elif arrow_fly > 0.0:
            # 발사 직후 전방으로 날아가는 3D 마법 화살 (8방향 전 각도 셀 경계 안전 거리 유지!)
            a_tail = (bh[0] + 3.0 + arrow_fly * 5.0, bh[1], bh[2] + 0.4)
            a_tip = (a_tail[0] + 10.0, a_tail[1], a_tail[2])
            prims += [
                cap("arrow", a_tail, a_tip, 0.44, 0.36),
                cone("gold", (a_tip[0] - 1.0, a_tip[1], a_tip[2]), (a_tip[0] + 2.2, a_tip[1], a_tip[2]), 1.10, 0.14),
            ]
    else:
        bh = r_hand
        b_top = (bh[0] + 4.0, bh[1] - 3.4, bh[2] + 13.0)
        b_bot = (bh[0] + 2.0, bh[1] - 2.2, bh[2] - 10.8)
        prims += [
            ribbon("bow", bh, (bh[0] + 6.0, bh[1] - 2.2, bh[2] + 7.0), b_top, 0.78, 0.32),
            ribbon("bow", bh, (bh[0] + 4.2, bh[1] - 1.8, bh[2] - 5.4), b_bot, 0.78, 0.32),
            ell("lilac", (bh[0] + 0.9, bh[1] - 0.5, bh[2]), (1.05, 0.85, 1.35)),
            cap("dark", b_top, b_bot, 0.22, 0.22),
        ]

    # 4. 5.8등신 파스텔 수채 두상 + 연보라 롱헤어 + 뒤로 젖힌 넓은 마녀 모자 & 초승달 참!
    prims += head_sleek(hx, hz, hr=HR * 1.04, jaw_r=0.38, back_ramp="hair")
    prims += [
        ribbon("hair", (hx + 0.9, HR * 1.00, hz + 1.2), (hx + 1.8, HR * 1.08, hz - 7.4), (hx + 1.3, HR * 0.92 + hair_sway * 0.22, hz - 19.5), 1.34, 0.22),
        ribbon("hair", (hx + 0.9, -HR * 1.00, hz + 1.2), (hx + 1.8, -HR * 1.08, hz - 7.4), (hx + 1.3, -HR * 0.92 + hair_sway * 0.22, hz - 19.5), 1.34, 0.22),
        ell("white", (hx + 0.4, HR * 1.06, hz + 1.6), (0.80, 1.08, 0.68)),
    ]
    prims += back_hair_sleek(hx, hz, hair_sway, length=31.0, ramp="hair", kick_x=kick)

    tilt = math.radians(18)
    u = (-math.sin(tilt), 0.0, math.cos(tilt))
    hat_c = (hx - 1.5, 0.0, hz + 5.8)
    hs = 0.82
    tip = add_vec(add_vec(hat_c, u, 13.8 * hs), (-3.8 * hs, 5.4 * hs, -0.6))
    prims += [
        cone("hat_under", add_vec(hat_c, u, -0.9), add_vec(hat_c, u, -0.1), 15.8 * hs, 16.2 * hs),
        cone("white", add_vec(hat_c, u, -0.1), add_vec(hat_c, u, 0.9), 16.4 * hs, 15.8 * hs),
        ell("hat_under", (hat_c[0] - 0.7, 11.6 * hs, hat_c[2] + 0.4), (7.2 * hs, 5.8 * hs, 0.68)),
        ell("white", (hat_c[0] - 0.7, 11.6 * hs, hat_c[2] + 1.05), (7.4 * hs, 6.0 * hs, 0.74)),
        ell("hat_under", (hat_c[0] - 0.7, -11.6 * hs, hat_c[2] + 0.4), (7.2 * hs, 5.8 * hs, 0.68)),
        ell("white", (hat_c[0] - 0.7, -11.6 * hs, hat_c[2] + 1.05), (7.4 * hs, 6.0 * hs, 0.74)),
        cone("white", add_vec(hat_c, u, 0.7), add_vec(hat_c, u, 11.0 * hs), 8.2 * hs, 3.4 * hs),
        ribbon("white", add_vec(hat_c, u, 10.0 * hs), add_vec(hat_c, u, 13.4 * hs), tip, 3.3 * hs, 0.52 * hs),
        cone("cape", add_vec(hat_c, u, 1.5 * hs), add_vec(hat_c, u, 3.6 * hs), 8.1 * hs, 7.2 * hs),
        cone("dark", add_vec(hat_c, u, 4.8 * hs), add_vec(hat_c, u, 5.2 * hs), 6.8 * hs, 6.6 * hs),
        cone("dark", add_vec(hat_c, u, 7.1 * hs), add_vec(hat_c, u, 7.5 * hs), 5.8 * hs, 5.6 * hs),
        cap("dark", (tip[0], tip[1], tip[2] - 0.1), (tip[0] - 0.1, tip[1] + 0.7, tip[2] - 2.8), 0.22),
        ribbon("gold", (tip[0] - 0.1, tip[1] - 0.2, tip[2] - 2.6),
               (tip[0] - 0.2, tip[1] + 1.7, tip[2] - 4.0),
               (tip[0] - 0.1, tip[1] + 0.4, tip[2] - 5.2), 0.52, 0.42),
    ]

    face_part = "face_blink" if blink else "face_open"
    prims += [
        f"    gloss hair {f(hz + 3.0)} 1.1",
        f"    tint hair {f(hz - 2.0)} {f(hz - 27.0)} #eed0fa 0.5",
        f"    tint cape {f(sh_z - 2.0)} {f(12.0 + b)} #dff2ff 0.5",
        f"    tint dress {f(hip_z)} {f(8.6 + b)} #e4e6ff 0.4",
        f"    decal skin {face_part} {f(hx)} 0 {f(hz)} 128 84 -3",
        f"    cyl_decal dress dress_tex {f(lean)} 0 {f(8.6 + b)} {f(hip_z + 1.4)} 1",
    ]
    return prims


# ══════════════════════════════════════════════════════════════════════════════
# 4. CHARSHEET CASE 1: Hoodie Bunny Girl (`pop` — 스트릿 크라우치 → 점프 대시 어퍼컷 클로!)
# ══════════════════════════════════════════════════════════════════════════════
def pose_bunny(bob=0.0, lx=0.0, rx=0.0, ll=0.0, rl=0.0, lean=0.0, hair_sway=0.0, blink=False, atk=None):
    b = bob
    hip_z = LEG_H + b
    waist_z = hip_z + 4.8
    sh_z = hip_z + TORSO_H
    hz = sh_z + NECK_H + HR * 0.96
    stride = 7.4
    lxs, rxs = lx * stride, rx * stride
    hx = lean + 0.55
    kick = atk["kick"] if atk else 0.0
    prims = []

    # 1. 언밸런스 5.8등신 다리 (오른다리 망사 스타킹 / 왼다리 맨다리+하트 가터) + 플랫폼 슈즈
    r_leg_x = lean + rxs * 0.45
    r_leg_y = -2.05
    for side, fx, lift in ((1, lxs, ll), (-1, rxs, rl)):
        hip, knee, ankle = leg_kinematics(lean, side, fx, lift, hip_z)
        if side == -1:
            prims += [
                cap("skin", hip, toward(hip, knee, 0.26), 1.80, 1.58),
                cap("mesh", toward(hip, knee, 0.26), knee, 1.58, 1.24),
                cap("mesh", knee, ankle, 1.22, 0.92),
            ]
        else:
            prims += [
                cap("skin", hip, knee, 1.80, 1.24),
                cap("skin", knee, ankle, 1.22, 0.92),
                ell("dark", toward(hip, knee, 0.28), (1.72, 1.72, 0.48)),
                sph("pink", (toward(hip, knee, 0.28)[0] + 1.65, hip[1] * 0.94, toward(hip, knee, 0.28)[2]), 0.54),
                ell("dark", (ankle[0], ankle[1], ankle[2] + 1.6), (1.16, 1.16, 0.42)),
            ]
        prims += [
            ell("dark", (ankle[0] + 1.3, ankle[1], max(1.3, ankle[2] - 1.2)), (3.0, 1.58, 1.48)),
            sph("pink", (ankle[0] + 1.9, ankle[1], max(2.2, ankle[2] - 0.2)), 0.54),
        ]

    # 2. 크롭 홀터탑 + 맨허리 + 레이스업 미니스커트 + 오픈 오버사이즈 블랙 집업 후드 재킷
    prims += [
        cap("skin", (lean + 0.2, 0, sh_z - 0.4), (lean + 0.4, 0, hz - HR * 0.65), 1.06, 0.98),
        cone("skin", (lean + 0.2, 0, hip_z), (lean + 0.2, 0, sh_z - 0.4), 3.1, 2.65),
        ell("dark", (lean + 0.3, 0, sh_z - 0.3), (1.58, 1.58, 0.46)),
        ell("dark", (lean + 0.4, 0, sh_z - 4.6), (3.2, 3.1, 1.65)),
        ribbon("dark", (lean + 2.5, -1.25, sh_z - 0.8), (lean + 2.9, 0.0, sh_z - 2.4), (lean + 3.2, 1.45, sh_z - 4.0), 0.34, 0.34),
        ribbon("dark", (lean + 2.5, 1.25, sh_z - 0.8), (lean + 2.9, 0.0, sh_z - 2.4), (lean + 3.2, -1.45, sh_z - 4.0), 0.34, 0.34),
        cone("skirt", (lean, 0, hip_z - 6.8), (lean, 0, hip_z + 0.8), 5.2, 3.55),
    ]
    for ang_deg, rt, rb in ((0, 1.85, 2.7), (34, 1.75, 2.5), (-34, 1.75, 2.5), (62, 1.55, 2.3), (-62, 1.55, 2.3)):
        rad = math.radians(ang_deg)
        p0 = (lean - 1.9 * math.cos(rad), 3.9 * math.sin(rad), sh_z - 1.0)
        p1 = (lean - 4.1 * math.cos(rad) - kick * 0.35, 6.0 * math.sin(rad), waist_z)
        p2 = (lean - 5.9 * math.cos(rad) - kick * 0.8, 8.0 * math.sin(rad), hip_z - 8.4)
        prims.append(ribbon("hood", p0, p1, p2, rt, rb))
    prims += [
        ribbon("white", (lean + 1.9, 3.5, sh_z - 1.8), (lean + 1.7, 4.5, waist_z), (lean + 1.3, 5.2, hip_z - 8.0), 0.38, 0.36),
        ribbon("white", (lean + 1.9, -3.5, sh_z - 1.8), (lean + 1.7, -4.5, waist_z), (lean + 1.3, -5.2, hip_z - 8.0), 0.38, 0.36),
    ]

    # 3. 넉넉한 블랙 후드 소매 + 양손 (Walk/Attack 역동적 팔 스윙 & 펀치/클로!)
    l_sh = (lean, 4.0, sh_z - 1.1)
    r_sh = (lean, -4.0, sh_z - 1.1)
    if atk:
        l_el = add_vec(l_sh, atk["l_el"])
        l_hand = add_vec(l_sh, atk["l_hand"])
        r_el = add_vec(r_sh, atk["r_el"])
        r_hand = add_vec(r_sh, atk["r_hand"])
    else:
        l_el = (lean - lxs * 0.35 + 0.3, 5.5, sh_z - 6.4)
        l_hand = (lean - lxs * 0.85 + 0.8, 6.4, sh_z - 12.2)
        r_el = (lean - rxs * 0.35 + 0.3, -5.5, sh_z - 6.4)
        r_hand = (lean - rxs * 0.85 + 0.8, -6.4, sh_z - 12.2)

    for sh, el, hand in ((l_sh, l_el, l_hand), (r_sh, r_el, r_hand)):
        prims += [
            cap("hood", sh, el, 1.58, 1.82),
            cap("hood", el, toward(el, hand, 0.86), 1.82, 1.65),
            sph("skin", hand, 0.90),
        ]

    # 4. 5.8등신 스트릿 팝 두상 + 흑적 롱헤어 + 오픈 블랙 후드 & 붉은 X 패치 + 토끼 인형!
    prims += head_sleek(hx, hz, hr=HR, jaw_r=0.30, back_ramp="dark")
    prims += [
        ribbon("red", (hx + 1.2, HR * 0.96, hz + 1.0), (hx + 2.2, HR * 1.08, hz - 7.0), (hx + 1.6, HR * 0.94 + hair_sway * 0.25, hz - 19.0), 1.22, 0.22),
        ribbon("dark", (hx + 0.8, HR * 1.04, hz + 1.2), (hx + 1.5, HR * 1.16, hz - 7.4), (hx + 1.0, HR * 1.06 + hair_sway * 0.25, hz - 20.0), 1.02, 0.20),
        ribbon("red", (hx + 1.2, -HR * 0.96, hz + 1.0), (hx + 2.2, -HR * 1.08, hz - 7.0), (hx + 1.6, -HR * 0.94 + hair_sway * 0.25, hz - 19.0), 1.22, 0.22),
        ribbon("dark", (hx + 0.8, -HR * 1.04, hz + 1.2), (hx + 1.5, -HR * 1.16, hz - 7.4), (hx + 1.0, -HR * 1.06 + hair_sway * 0.25, hz - 20.0), 1.02, 0.20),
    ]
    prims += back_hair_sleek(hx, hz, hair_sway, length=28.5, ramp="dark", tip_ramp="red", kick_x=kick)
    prims += [
        ell("hood", (hx - 2.6, 0, hz + 1.8), (HR * 1.10, HR * 1.28, HR * 1.20)),
        ribbon("hood", (hx + 0.2, 5.4, hz + 5.8), (hx + 1.4, 6.8, hz + 1.2), (hx + 0.9, 5.9, hz - 3.6), 1.22, 0.94),
        ribbon("hood", (hx + 0.2, -5.4, hz + 5.8), (hx + 1.4, -6.8, hz + 1.2), (hx + 0.9, -5.9, hz - 3.6), 1.22, 0.94),
        cap("red", (hx - 0.6, -5.6, hz + 5.4), (hx + 1.6, -3.8, hz + 7.0), 0.46, 0.46),
        cap("red", (hx + 1.6, -5.4, hz + 5.4), (hx - 0.6, -4.0, hz + 7.0), 0.46, 0.46),
        sph("dark", (hx + 1.2, 4.8, hz + 6.0), 1.60),
        ribbon("dark", (hx + 0.9, 5.0, hz + 7.1), (hx + 0.3 - kick * 0.2, 5.6, hz + 9.4), (hx + 0.1 - kick * 0.4, 6.2, hz + 10.8), 0.64, 0.26),
        ribbon("dark", (hx + 1.1, 5.8, hz + 6.5), (hx + 0.9 - kick * 0.2, 7.2, hz + 7.5), (hx + 0.7 - kick * 0.4, 8.8, hz + 7.9), 0.60, 0.26),
        sph("white", (hx + 2.7, 5.0, hz + 6.0), 0.42),
    ]

    face_part = "face_blink" if blink else "face_open"
    prims += [
        f"    gloss dark {f(hz + 3.0)} 1.0",
        f"    tint red {f(hz - 2.0)} {f(hz - 24.0)} #ff5c8a 0.6",
        f"    decal skin {face_part} {f(hx)} 0 {f(hz)} 128 84 -3",
        f"    cyl_decal skirt skirt_tex {f(lean)} 0 {f(hip_z - 6.8)} {f(hip_z + 0.8)} 1",
        f"    cyl_decal mesh fishnet_tex {f(r_leg_x)} {f(r_leg_y)} {f(2.6 + rl)} {f(hip_z - 4.0)} 1",
    ]
    return prims


# ══════════════════════════════════════════════════════════════════════════════
# 5. CHARSHEET CASE 2: Silver Hair School Uniform (`airy` — 양손 모으기 → 스타라이트 방출!)
# ══════════════════════════════════════════════════════════════════════════════
def pose_airy_uniform(bob=0.0, lx=0.0, rx=0.0, ll=0.0, rl=0.0, lean=0.0, hair_sway=0.0, blink=False, atk=None):
    b = bob
    hip_z = LEG_H + b
    waist_z = hip_z + 4.8
    sh_z = hip_z + TORSO_H
    hz = sh_z + NECK_H + HR * 0.96
    stride = 7.0
    lxs, rxs = lx * stride, rx * stride
    hx = lean + 0.55
    kick = atk["kick"] if atk else 0.0
    prims = []

    # 1. 맨 허벅지 + 다크 니삭스 + 핑크 리본 가터 + 브라운 로퍼
    for side, fx, lift in ((1, lxs, ll), (-1, rxs, rl)):
        hip, knee, ankle = leg_kinematics(lean, side, fx, lift, hip_z)
        sock_top = toward(hip, knee, 0.42)
        prims += [
            cap("skin", hip, sock_top, 1.78, 1.50),
            cap("tights", sock_top, knee, 1.50, 1.22),
            cap("tights", knee, ankle, 1.20, 0.90),
            ell("shoe", (ankle[0] + 1.3, ankle[1], max(1.15, ankle[2] - 1.35)), (2.8, 1.38, 1.18)),
        ]
        if side == 1:
            prims += [
                ell("pink", sock_top, (1.64, 1.64, 0.40)),
                ribbon("pink", (sock_top[0], sock_top[1] + 1.5, sock_top[2]),
                       (sock_top[0] - 0.3, sock_top[1] + 3.0, sock_top[2] - 2.6),
                       (sock_top[0] - 0.8, sock_top[1] + 4.2, sock_top[2] - 5.8), 0.34, 0.18),
            ]

    # 2. 화이트 금장 더블 재킷 + 인디고 타이 & 크리스탈 브로치 + 비대칭 플리츠 스커트
    prims += [
        cap("skin", (lean + 0.2, 0, sh_z - 0.4), (lean + 0.4, 0, hz - HR * 0.65), 1.06, 0.98),
        cone("white", (lean + 0.1, 0, waist_z - 1.8), (lean + 0.1, 0, sh_z - 0.5), 3.2, 2.8),
        cone("white", (lean + 0.1, 0, hip_z - 0.4), (lean + 0.1, 0, waist_z - 1.4), 3.9, 3.1),
        ell("gold", (lean + 0.1, 0, hip_z - 0.5), (4.1, 4.1, 0.40)),
        ribbon("gold", (lean + 3.1, 0.4, sh_z - 2.4), (lean + 3.3, 0.4, waist_z + 0.4), (lean + 3.7, 0.4, hip_z - 0.4), 0.30, 0.30),
        ell("indigo", (lean + 0.5, 0, sh_z - 0.7), (2.8, 3.0, 0.76)),
        sph("indigo", (lean + 3.1, 0, sh_z - 1.5), 0.80),
        sph("gem", (lean + 3.7, 0, sh_z - 1.4), 0.68),
        ribbon("indigo", (lean + 3.3, 0.6, sh_z - 2.1), (lean + 3.5, 1.2, sh_z - 4.4), (lean + 3.6, 1.5, sh_z - 6.8), 0.45, 0.24),
        ribbon("indigo", (lean + 3.3, -0.6, sh_z - 2.1), (lean + 3.5, -1.2, sh_z - 4.4), (lean + 3.6, -1.5, sh_z - 6.8), 0.45, 0.24),
        cone("skirt", (lean, 0, hip_z - 8.2), (lean, 0, hip_z + 0.8), 7.5, 3.9),
        ribbon("peri", (lean - 3.3, 2.0, hip_z), (lean - 4.8 - kick * 0.4, 3.8, hip_z - 6.5), (lean - 6.4 - kick * 0.9, 5.4 + hair_sway * 0.4, hip_z - 12.5), 0.72, 0.26),
        ribbon("peri", (lean - 3.3, -2.0, hip_z), (lean - 4.8 - kick * 0.4, -3.8, hip_z - 6.5), (lean - 6.4 - kick * 0.9, -5.4 + hair_sway * 0.4, hip_z - 12.5), 0.72, 0.26),
    ]

    # 3. 화이트 퍼프 반팔 + 페리윙클 암밴드 + 슬림 긴팔 (Walk 교차 스윙 / Attack 우아한 캐스팅!)
    l_sh = (lean, 3.8, sh_z - 1.0)
    r_sh = (lean, -3.8, sh_z - 1.0)
    if atk:
        l_el = add_vec(l_sh, atk["l_el"])
        l_hand = add_vec(l_sh, atk["l_hand"])
        r_el = add_vec(r_sh, atk["r_el"])
        r_hand = add_vec(r_sh, atk["r_hand"])
    else:
        l_el = (lean - lxs * 0.32 + 0.4, 5.1, sh_z - 6.2)
        l_hand = (lean - lxs * 0.85 + 1.0, 5.9, sh_z - 12.2)
        r_el = (lean - rxs * 0.32 + 0.4, -5.1, sh_z - 6.2)
        r_hand = (lean - rxs * 0.85 + 1.0, -5.9, sh_z - 12.2)

    for sh, el, hand in ((l_sh, l_el, l_hand), (r_sh, r_el, r_hand)):
        prims += [
            sph("white", toward(sh, el, 0.28), 1.70),
            sph("peri", toward(sh, el, 0.65), 1.28),
            cap("white", toward(sh, el, 0.65), el, 1.05, 0.95),
            cap("white", el, toward(el, hand, 0.86), 0.98, 0.84),
            sph("skin", hand, 0.88),
        ]

    # 4. 5.8등신 에어리 두상 + 아이스블루 롱헤어 + 오른쪽 사이드번 & 웨이브 포니테일
    prims += head_sleek(hx, hz, hr=HR, jaw_r=0.30, back_ramp="hair")
    prims += [
        ribbon("hair", (hx + 0.9, HR * 0.96, hz + 1.2), (hx + 1.8, HR * 1.04, hz - 7.4), (hx + 1.3, HR * 0.92 + hair_sway * 0.22, hz - 19.0), 1.34, 0.24),
        ribbon("hair", (hx + 0.9, -HR * 0.96, hz + 1.2), (hx + 1.8, -HR * 1.04, hz - 7.4), (hx + 1.3, -HR * 0.92 + hair_sway * 0.22, hz - 19.0), 1.34, 0.24),
        sph("hair", (hx - 0.4, -5.2, hz + 4.4), 1.72),
        ell("pink", (hx + 0.1, -6.0, hz + 3.3), (0.76, 0.98, 0.84)),
        ribbon("gold", (hx - 0.1, -6.2, hz + 2.9), (hx - 0.5, -7.0, hz + 1.2), (hx - 0.9, -7.4, hz - 0.8), 0.42, 0.18),
        ribbon("hair", (hx - 0.8, -5.8, hz + 3.5), (hx - 2.2 - kick * 0.3, -8.2, hz - 6.4), (hx - 3.2 - kick * 0.8, -7.6 + hair_sway * 0.5, hz - 21.0), 1.62, 0.30),
        ribbon("hair", (hx - 1.1, -5.4, hz + 3.1), (hx - 2.6 - kick * 0.3, -7.4, hz - 7.6), (hx - 3.6 - kick * 0.8, -8.8 + hair_sway * 0.5, hz - 19.5), 1.30, 0.24),
    ]
    prims += back_hair_sleek(hx, hz, hair_sway, length=30.0, ramp="hair", kick_x=kick)

    face_part = "face_blink" if blink else "face_open"
    prims += [
        f"    gloss hair {f(hz + 3.0)} 1.2",
        f"    tint hair {f(hz - 3.0)} {f(hz - 26.0)} #becaff 0.6",
        f"    decal skin {face_part} {f(hx)} 0 {f(hz)} 128 84 -3",
        f"    cyl_decal skirt skirt_tex {f(lean)} 0 {f(hip_z - 8.2)} {f(hip_z + 0.8)} 1",
    ]
    return prims


# ══════════════════════════════════════════════════════════════════════════════
# 6. CHARSHEET CASE 5: Academy Student with Book (`vn` — 마도서 펼쳐 높이 들기 + 룬 광선 캐스팅!)
# ══════════════════════════════════════════════════════════════════════════════
def pose_academy(bob=0.0, lx=0.0, rx=0.0, ll=0.0, rl=0.0, lean=0.0, hair_sway=0.0, blink=False, atk=None):
    b = bob
    hip_z = LEG_H + b
    waist_z = hip_z + 4.8
    sh_z = hip_z + TORSO_H
    hz = sh_z + NECK_H + HR * 0.96
    stride = 7.0
    lxs, rxs = lx * stride, rx * stride
    hx = lean + 0.55
    kick = atk["kick"] if atk else 0.0
    prims = []

    # 1. 다크 브라운 타이즈 긴 다리 + 브라운 로퍼
    for side, fx, lift in ((1, lxs, ll), (-1, rxs, rl)):
        hip, knee, ankle = leg_kinematics(lean, side, fx, lift, hip_z)
        prims += [
            cap("tights", hip, knee, 1.78, 1.22),
            cap("tights", knee, ankle, 1.20, 0.88),
            ell("shoe", (ankle[0] + 1.3, ankle[1], max(1.15, ankle[2] - 1.35)), (2.8, 1.38, 1.18)),
            sph("white", (ankle[0] + 1.6, ankle[1], max(1.85, ankle[2] - 0.6)), 0.40),
        ]

    # 2. 네이비 블레이저 + 화이트 파이핑 + 선홍색 리본 + 체크 플리츠 미니스커트
    prims += [
        cap("skin", (lean + 0.2, 0, sh_z - 0.4), (lean + 0.4, 0, hz - HR * 0.65), 1.06, 0.98),
        cone("blazer", (lean + 0.1, 0, waist_z - 2.0), (lean + 0.1, 0, sh_z - 0.5), 3.3, 2.9),
        cone("blazer", (lean + 0.1, 0, hip_z - 0.6), (lean + 0.1, 0, waist_z - 1.4), 3.9, 3.2),
        ell("white", (lean + 0.5, 0, sh_z - 0.7), (3.1, 3.3, 0.85)),
        ribbon("white", (lean + 3.0, 0.9, sh_z - 1.4), (lean + 3.3, 1.0, waist_z + 0.5), (lean + 3.8, 1.3, hip_z - 0.6), 0.34, 0.30),
        ribbon("white", (lean + 3.0, -0.9, sh_z - 1.4), (lean + 3.3, -1.0, waist_z + 0.5), (lean + 3.8, -1.3, hip_z - 0.6), 0.34, 0.30),
        ell("white", (lean + 0.1, 0, hip_z - 0.6), (4.1, 4.1, 0.40)),
        sph("ribbon", (lean + 3.2, 0, sh_z - 2.5), 0.90),
        cone("ribbon", (lean + 3.2, 0.4, sh_z - 2.5), (lean + 2.8, 2.7, sh_z - 2.1), 0.62, 1.28),
        cone("ribbon", (lean + 3.2, -0.4, sh_z - 2.5), (lean + 2.8, -2.7, sh_z - 2.1), 0.62, 1.28),
        ribbon("ribbon", (lean + 3.4, 0.6, sh_z - 3.1), (lean + 3.6, 1.2, sh_z - 5.2), (lean + 3.7, 1.6, sh_z - 7.6), 0.54, 0.28),
        ribbon("ribbon", (lean + 3.4, -0.6, sh_z - 3.1), (lean + 3.6, -1.2, sh_z - 5.2), (lean + 3.7, -1.6, sh_z - 7.6), 0.54, 0.28),
        cone("skirt", (lean, 0, hip_z - 8.2), (lean, 0, hip_z + 0.8), 7.2, 3.9),
    ]

    # 3. 양팔 + 갈색 양장본 마도서 (Attack 시 마도서를 펼쳐 높이 들고 왼손으로 마법 룬 발사!)
    l_sh = (lean, 3.7, sh_z - 1.0)
    r_sh = (lean, -3.7, sh_z - 1.0)
    if atk:
        l_el = add_vec(l_sh, atk["l_el"])
        l_hand = add_vec(l_sh, atk["l_hand"])
        r_el = add_vec(r_sh, atk["r_el"])
        r_hand = add_vec(r_sh, atk["r_hand"])
        book_open = atk.get("book_open", False)
    else:
        l_el = (lean - lxs * 0.34 + 0.3, 4.9, sh_z - 6.4)
        l_hand = (lean - lxs * 0.85 + 0.9, 5.7, sh_z - 12.2)
        r_el = (lean + 0.7 - rxs * 0.15, -4.9, sh_z - 6.2)
        r_hand = (lean + 3.2 - rxs * 0.20, -3.4, sh_z - 5.6)
        book_open = False

    for sh, el, hand in ((l_sh, l_el, l_hand), (r_sh, r_el, r_hand)):
        prims += [
            cap("blazer", sh, el, 1.18, 1.02),
            cap("blazer", el, toward(el, hand, 0.84), 1.02, 0.90),
            sph("white", toward(el, hand, 0.88), 0.92),
            sph("skin", hand, 0.88),
        ]
    if book_open:
        # 오른손 위 공중/손바닥에 활짝 펼쳐 빛나는 마도서!
        bc = (r_hand[0] + 1.8, r_hand[1] - 0.2, r_hand[2] + 2.0)
        prims += [
            ell("book", (bc[0] - 0.5, bc[1], bc[2]), (1.2, 4.4, 3.0)),
            ell("white", (bc[0] + 0.2, bc[1], bc[2] + 0.2), (0.85, 3.9, 2.5)),
            sph("gold", (bc[0] + 1.0, bc[1], bc[2] + 0.5), 1.15),
        ]
    else:
        prims += [
            cap("book", (r_hand[0] - 0.8, r_hand[1] - 1.0, r_hand[2] - 2.6), (r_hand[0] + 0.5, r_hand[1] + 0.0, r_hand[2] + 3.2), 1.65, 1.55),
            cap("white", (r_hand[0] - 0.2, r_hand[1] - 0.6, r_hand[2] - 2.2), (r_hand[0] + 0.9, r_hand[1] + 0.4, r_hand[2] + 3.0), 0.90, 0.84),
        ]

    # 4. 5.8등신 VN 두상 + 플럼 롱헤어 + 레이스 머리띠 & 날리는 리본
    prims += head_sleek(hx, hz, hr=HR, jaw_r=0.30, back_ramp="hair")
    prims += [
        ribbon("hair", (hx + 0.9, HR * 0.96, hz + 1.2), (hx + 1.9, HR * 1.04, hz - 7.4), (hx + 1.4, HR * 0.92 + hair_sway * 0.25, hz - 19.5), 1.36, 0.24),
        ribbon("hair", (hx + 0.9, -HR * 0.96, hz + 1.2), (hx + 1.9, -HR * 1.04, hz - 7.4), (hx + 1.4, -HR * 0.92 + hair_sway * 0.25, hz - 19.5), 1.36, 0.24),
    ]
    prims += back_hair_sleek(hx, hz, hair_sway, length=29.5, ramp="hair", kick_x=kick)
    for deg in range(-76, 78, 15):
        rad = math.radians(deg)
        py = (HR * 1.10) * math.sin(rad)
        pz = hz + 1.4 + (HR * 1.02) * math.cos(rad)
        prims.append(sph("lace", (hx + 0.3, py, pz), 0.88))
    for s in (1, -1):
        prims += [
            ell("lace", (hx, s * 5.8, hz + 0.5), (0.80, 0.94, 1.12)),
            ribbon("lace", (hx - 0.2, s * 6.0, hz + 0.1),
                   (hx - 1.8 - kick * 0.3, s * (8.4 + abs(hair_sway) * 0.25), hz - 7.8),
                   (hx - 3.6 - kick * 0.7, s * (10.6 + abs(hair_sway) * 0.45), hz - 16.5), 0.56, 0.20),
        ]

    face_part = "face_blink" if blink else "face_open"
    prims += [
        f"    gloss hair {f(hz + 3.0)} 1.2",
        f"    tint hair {f(hz - 4.0)} {f(hz - 26.0)} #a45e80 0.5",
        f"    decal skin {face_part} {f(hx)} 0 {f(hz)} 128 84 -3",
        f"    cyl_decal skirt plaid_tex {f(lean)} 0 {f(hip_z - 8.2)} {f(hip_z + 0.8)} 4",
    ]
    return prims


# ══════════════════════════════════════════════════════════════════════════════
# 7. CHARSHEET CASE 7: Silver Hair Gothic Lolita (`cel` — 우아한 손목 플러리시 → 고딕 다크로즈 파동!)
# ══════════════════════════════════════════════════════════════════════════════
def pose_gothic(bob=0.0, lx=0.0, rx=0.0, ll=0.0, rl=0.0, lean=0.0, hair_sway=0.0, blink=False, atk=None):
    b = bob
    hip_z = LEG_H + b
    waist_z = hip_z + 4.8
    sh_z = hip_z + TORSO_H
    hz = sh_z + NECK_H + HR * 0.96
    stride = 7.0
    lxs, rxs = lx * stride, rx * stride
    hx = lean + 0.55
    kick = atk["kick"] if atk else 0.0
    prims = []

    # 1. 맨다리 + 무릎 반창고 + 흰 발목 양말 + 메리제인 슈즈
    for side, fx, lift in ((1, lxs, ll), (-1, rxs, rl)):
        hip, knee, ankle = leg_kinematics(lean, side, fx, lift, hip_z)
        prims += [
            cap("skin", hip, knee, 1.78, 1.24),
            cap("skin", knee, ankle, 1.22, 0.90),
            cap("white", (ankle[0], ankle[1], ankle[2] + 2.4), ankle, 1.06, 0.96),
            ell("dark", (ankle[0] + 1.3, ankle[1], max(1.15, ankle[2] - 1.35)), (2.8, 1.38, 1.18)),
        ]
        if side == 1:
            prims.append(ell("bandage", (knee[0] + 1.2, knee[1] + 0.15, knee[2] - 0.3), (0.48, 1.15, 0.56)))

    # 2. 오프숄더 다크 튜닉 + 흰 셔츠 & 금 단추 + 큰 보라 리본 + 2단 검정 고스 프릴 스커트
    prims += [
        cap("skin", (lean + 0.2, 0, sh_z - 0.4), (lean + 0.4, 0, hz - HR * 0.65), 1.06, 0.98),
        cone("white", (lean + 0.3, 0, hip_z - 1.2), (lean + 0.3, 0, sh_z - 0.4), 3.3, 2.7),
        sph("skin", (lean + 0.1, 3.5, sh_z - 1.0), 1.28),
        sph("skin", (lean + 0.1, -3.5, sh_z - 1.0), 1.28),
        cap("tunic", (lean - 0.3, 2.0, sh_z - 2.4), (lean - 0.2, 2.9, hip_z - 2.0), 1.82, 2.4),
        cap("tunic", (lean - 0.3, -2.0, sh_z - 2.4), (lean - 0.2, -2.9, hip_z - 2.0), 1.82, 2.4),
        cap("tunic", (lean - 1.7, 0.0, sh_z - 2.0), (lean - 2.4, 0.0, hip_z - 2.0), 2.6, 3.5),
        ell("dark", (lean + 0.1, 0, sh_z - 2.1), (3.4, 4.1, 0.52)),
        sph("gold", (lean + 3.3, 0, sh_z - 4.8), 0.54),
        sph("gold", (lean + 3.5, 0, waist_z + 0.8), 0.54),
        sph("gold", (lean + 3.7, 0, hip_z + 0.2), 0.54),
        sph("purple", (lean + 3.3, 0, sh_z - 2.3), 0.95),
        cone("purple", (lean + 3.3, 0.4, sh_z - 2.3), (lean + 2.9, 2.9, sh_z - 2.0), 0.66, 1.38),
        cone("purple", (lean + 3.3, -0.4, sh_z - 2.3), (lean + 2.9, -2.9, sh_z - 2.0), 0.66, 1.38),
        ribbon("purple", (lean + 3.5, 0.6, sh_z - 3.0), (lean + 3.8, 1.4, sh_z - 5.6), (lean + 3.9, 2.0, sh_z - 8.6), 0.58, 0.30),
        ribbon("purple", (lean + 3.5, -0.6, sh_z - 3.0), (lean + 3.8, -1.4, sh_z - 5.6), (lean + 3.9, -2.0, sh_z - 8.6), 0.58, 0.30),
        cone("skirt", (lean, 0, hip_z - 8.8), (lean, 0, hip_z + 0.6), 8.2, 4.1),
    ]

    # 3. 오프숄더 헐렁 소매 + 검정 커프스 + 흰 장갑 (Walk 교차 스윙 / Attack 우아한 암 플러리시!)
    l_sh = (lean, 3.9, sh_z - 2.0)
    r_sh = (lean, -3.9, sh_z - 2.0)
    if atk:
        l_el = add_vec(l_sh, atk["l_el"])
        l_hand = add_vec(l_sh, atk["l_hand"])
        r_el = add_vec(r_sh, atk["r_el"])
        r_hand = add_vec(r_sh, atk["r_hand"])
    else:
        l_el = (lean - lxs * 0.35 + 0.3, 5.4, sh_z - 7.0)
        l_hand = (lean - lxs * 0.85 + 0.8, 6.4, sh_z - 12.6)
        r_el = (lean - rxs * 0.35 + 0.3, -5.4, sh_z - 7.0)
        r_hand = (lean - rxs * 0.85 + 0.8, -6.4, sh_z - 12.6)

    for sh, el, hand in ((l_sh, l_el, l_hand), (r_sh, r_el, r_hand)):
        cuff = toward(el, hand, 0.68)
        prims += [
            cap("tunic", sh, el, 1.38, 1.65),
            cap("tunic", el, cuff, 1.65, 1.78),
            sph("dark", toward(el, hand, 0.80), 1.72),
            sph("white", hand, 0.88),
        ]

    # 4. 5.8등신 셀애니 두상 + 은발→로즈핑크 롱헤어 + 아호게 + 왼쪽 보라 리본
    prims += head_sleek(hx, hz, hr=HR, jaw_r=0.30, back_ramp="hair")
    prims += [
        ribbon("hair", (hx + 0.3, 0, hz + HR + 0.8), (hx - 0.4, -1.2, hz + HR + 3.2), (hx - 1.7, -2.5, hz + HR + 2.1), 0.50, 0.16),
        ribbon("hair", (hx + 1.2, HR * 0.92, hz + 1.0), (hx + 2.1, HR * 0.78, hz - 4.2), (hx + 2.5, HR * 0.68, hz - 9.4), 1.02, 0.60),
        sph("gold", (hx + 2.5, HR * 0.68, hz - 9.4), 0.50),
        ribbon("hair", (hx + 2.5, HR * 0.68, hz - 9.6), (hx + 2.8, HR * 0.62, hz - 12.6), (hx + 2.5, HR * 0.56, hz - 16.0), 0.62, 0.22),
        ribbon("hair", (hx + 1.2, -HR * 0.92, hz + 1.0), (hx + 2.1, -HR * 0.78, hz - 4.2), (hx + 2.5, -HR * 0.68, hz - 9.4), 1.02, 0.60),
        sph("gold", (hx + 2.5, -HR * 0.68, hz - 9.4), 0.50),
        ribbon("hair", (hx + 2.5, -HR * 0.68, hz - 9.6), (hx + 2.8, -HR * 0.62, hz - 12.6), (hx + 2.5, -HR * 0.56, hz - 16.0), 0.62, 0.22),
        sph("purple", (hx + 0.2, 4.5, hz + 4.4), 0.88),
        ell("purple", (hx + 0.2, 5.8, hz + 5.0), (0.88, 1.50, 1.08)),
        ell("purple", (hx + 0.2, 3.8, hz + 5.4), (0.80, 1.32, 0.98)),
        ribbon("purple", (hx - 0.3, 5.2, hz + 4.1), (hx - 1.4 - kick * 0.3, 7.2, hz + 1.6), (hx - 2.6 - kick * 0.7, 8.8 + hair_sway * 0.4, hz - 1.8), 0.66, 0.24),
    ]
    prims += back_hair_sleek(hx, hz, hair_sway, length=29.0, ramp="hair", kick_x=kick)

    face_part = "face_blink" if blink else "face_open"
    prims += [
        f"    gloss hair {f(hz + 3.0)} 1.1",
        f"    tint hair {f(hz - 4.5)} {f(hz - 25.0)} #f29eb6 0.9",
        f"    decal skin {face_part} {f(hx)} 0 {f(hz)} 128 84 -3",
        f"    cyl_decal skirt frill_tex {f(lean)} 0 {f(hip_z - 8.8)} {f(hip_z + 0.6)} 4",
    ]
    return prims


# ══════════════════════════════════════════════════════════════════════════════
# 캐릭터별 실제 3D Attack 6프레임 키프레임 시퀀스 (0:준비 → 1:풀와인드업 → 2:임팩트 → 3:팔로우스루 → 4~5:복귀)
# ══════════════════════════════════════════════════════════════════════════════
def make_attack_poses(kind: str):
    if kind == "moonlight_odachi":
        # case4 Samurai: 발도 → 우측 어깨 뒤로 오다치 높이 치켜듦 → 전방 150° 대각선 횡베기 → 팔로우스루 → 납도!
        return [
            dict(bob=-1.0, lx=0.45, rx=-0.55, ll=0.0, rl=0.0, lean=-1.5, hair_sway=-1.5,
                 atk=dict(drawn=False, kick=-1.0,
                          r_el=(-2.6, -2.4, -2.5), r_hand=(-3.2, 5.0, 1.0),
                          l_el=(1.5, 2.2, -5.0), l_hand=(3.0, 3.0, -9.0))),
            dict(bob=-2.6, lx=0.75, rx=-0.85, ll=0.0, rl=0.4, lean=-3.0, hair_sway=-3.2,
                 atk=dict(drawn=True, kick=-2.0,
                          r_el=(-4.0, -3.5, 3.5), r_hand=(-5.5, -5.2, 9.2),
                          l_el=(-1.5, -1.0, 2.5), l_hand=(-4.2, -3.6, 8.2),
                          blade_dir=(-0.72, -0.35, 0.60), blade_len=23.0)),
            dict(bob=-1.6, lx=1.05, rx=-0.95, ll=0.0, rl=0.9, lean=5.2, hair_sway=4.5,
                 atk=dict(drawn=True, kick=5.5,
                          r_el=(5.5, 0.5, -1.0), r_hand=(10.5, 4.8, -2.2),
                          l_el=(-2.0, 3.6, -3.5), l_hand=(-4.5, 6.2, -6.2),
                          blade_dir=(0.76, 0.62, -0.18), blade_len=24.0)),
            dict(bob=-0.6, lx=0.95, rx=-0.85, ll=0.0, rl=0.5, lean=4.2, hair_sway=5.2,
                 atk=dict(drawn=True, kick=4.5,
                          r_el=(3.8, 3.2, -2.2), r_hand=(7.8, 7.6, -4.0),
                          l_el=(-2.4, 3.8, -4.5), l_hand=(-4.8, 6.6, -8.0),
                          blade_dir=(0.40, 0.90, -0.16), blade_len=23.5)),
            dict(bob=-0.3, lx=0.45, rx=-0.40, ll=0.0, rl=0.2, lean=1.6, hair_sway=2.4,
                 atk=dict(drawn=True, kick=1.8,
                          r_el=(1.5, -1.6, -3.5), r_hand=(3.0, -4.2, -7.2),
                          l_el=(0.2, 2.6, -5.8), l_hand=(0.8, 4.4, -10.8),
                          blade_dir=(0.55, -0.58, -0.60), blade_len=20.0)),
            dict(bob=0.0, lx=0.10, rx=-0.10, ll=0.0, rl=0.0, lean=0.4, hair_sway=0.6,
                 atk=dict(drawn=False, kick=0.3,
                          r_el=(0.2, -2.0, -6.2), r_hand=(1.0, -3.6, -12.0),
                          l_el=(0.2, 2.0, -6.2), l_hand=(1.0, 3.6, -12.0))),
        ]

    if kind == "crimson_iaijutsu":
        # case3 Kitsune Ninja: 초저공 크라우치 쌍검 발도 → 폭발적 전진 돌진 쌍검 X-크로스 베기 → 회수!
        return [
            dict(bob=-1.8, lx=0.55, rx=-0.55, ll=0.0, rl=0.0, lean=-1.8, hair_sway=-1.8,
                 atk=dict(drawn=True, kick=-1.2,
                          r_el=(-2.2, -3.2, -4.0), r_hand=(-3.2, -5.8, -7.0),
                          l_el=(-2.2, 3.2, -4.0), l_hand=(-3.2, 5.8, -7.0),
                          r_blade=(-0.75, -0.55, -0.35), l_blade=(-0.75, 0.55, -0.35))),
            dict(bob=-3.6, lx=0.85, rx=-0.95, ll=0.0, rl=0.6, lean=-3.4, hair_sway=-3.5,
                 atk=dict(drawn=True, kick=-2.4,
                          r_el=(-4.5, -4.5, -2.5), r_hand=(-6.8, -7.6, -4.0),
                          l_el=(-4.5, 4.5, -2.5), l_hand=(-6.8, 7.6, -4.0),
                          r_blade=(-0.82, -0.52, -0.22), l_blade=(-0.82, 0.52, -0.22))),
            dict(bob=-2.2, lx=1.05, rx=-0.95, ll=0.0, rl=1.4, lean=4.8, hair_sway=5.2,
                 atk=dict(drawn=True, kick=5.8,
                          r_el=(5.4, -1.2, -1.8), r_hand=(9.8, 2.6, -2.2),
                          l_el=(5.4, 1.2, -1.8), l_hand=(9.8, -2.6, -1.0),
                          r_blade=(0.82, 0.52, 0.22), l_blade=(0.82, -0.52, -0.22))),
            dict(bob=-1.2, lx=1.00, rx=-0.90, ll=0.0, rl=0.8, lean=4.8, hair_sway=5.8,
                 atk=dict(drawn=True, kick=5.0,
                          r_el=(3.2, -5.2, -2.8), r_hand=(6.6, -9.8, -4.0),
                          l_el=(3.2, 5.2, -2.8), l_hand=(6.6, 9.8, -4.0),
                          r_blade=(0.42, -0.88, -0.20), l_blade=(0.42, 0.88, -0.20))),
            dict(bob=-0.5, lx=0.45, rx=-0.40, ll=0.0, rl=0.3, lean=1.8, hair_sway=2.4,
                 atk=dict(drawn=True, kick=2.0,
                          r_el=(1.0, -2.8, -5.0), r_hand=(2.2, -5.2, -9.5),
                          l_el=(1.0, 2.8, -5.0), l_hand=(2.2, 5.2, -9.5),
                          r_blade=(0.55, -0.50, -0.66), l_blade=(0.55, 0.50, -0.66))),
            dict(bob=0.0, lx=0.10, rx=-0.10, ll=0.0, rl=0.0, lean=0.4, hair_sway=0.6,
                 atk=dict(drawn=False, kick=0.3,
                          r_el=(0.3, -1.4, -6.2), r_hand=(1.4, -2.0, -11.8),
                          l_el=(0.3, 1.4, -6.2), l_hand=(1.0, 2.0, -12.0))),
        ]

    if kind == "arcane_arrow":
        # case6 White Witch Archer: 활 전방 조준 → 오른손/왼손 풀드로우 시위 당김 + 마법 화살 장전 → 발사 반동!
        return [
            dict(bob=-0.4, lx=0.35, rx=-0.45, ll=0.0, rl=0.0, lean=-0.8, hair_sway=-0.8,
                 atk=dict(bow_aim=True, nock_draw=0.4, arrow_fly=0.0, kick=-0.6,
                          r_el=(4.8, -1.5, -1.2), r_hand=(9.5, -0.5, 0.2),
                          l_el=(2.0, 2.8, -1.8), l_hand=(5.2, 0.8, -0.2))),
            dict(bob=-1.0, lx=0.45, rx=-0.65, ll=0.0, rl=0.0, lean=-2.2, hair_sway=-1.8,
                 atk=dict(bow_aim=True, nock_draw=1.0, arrow_fly=0.0, kick=-1.6,
                          r_el=(5.5, -1.0, -0.4), r_hand=(10.8, -0.4, 0.8),
                          l_el=(-3.2, 4.4, 0.4), l_hand=(0.2, 1.4, 1.2))),
            dict(bob=-0.2, lx=0.35, rx=-0.55, ll=0.0, rl=0.0, lean=-2.8, hair_sway=2.8,
                 atk=dict(bow_aim=True, nock_draw=0.0, arrow_fly=1.0, kick=3.8,
                          r_el=(5.4, -1.2, 0.8), r_hand=(10.4, -0.6, 2.4),
                          l_el=(-4.2, 5.2, 0.6), l_hand=(-5.5, 6.2, 1.0))),
            dict(bob=0.0, lx=0.25, rx=-0.40, ll=0.0, rl=0.0, lean=-1.6, hair_sway=3.4,
                 atk=dict(bow_aim=True, nock_draw=0.0, arrow_fly=1.2, kick=2.6,
                          r_el=(5.0, -1.6, 0.4), r_hand=(9.6, -1.2, 1.6),
                          l_el=(-3.0, 4.8, -1.2), l_hand=(-3.8, 5.8, -2.5))),
            dict(bob=0.0, lx=0.15, rx=-0.20, ll=0.0, rl=0.0, lean=-0.5, hair_sway=1.4,
                 atk=dict(bow_aim=True, nock_draw=0.0, arrow_fly=0.0, kick=1.0,
                          r_el=(3.4, -2.0, -3.0), r_hand=(6.5, -2.4, -4.6),
                          l_el=(-0.6, 2.4, -4.2), l_hand=(0.2, 2.6, -8.2))),
            dict(bob=0.0, lx=0.05, rx=-0.05, ll=0.0, rl=0.0, lean=0.0, hair_sway=0.4,
                 atk=dict(bow_aim=False, nock_draw=0.0, arrow_fly=0.0, kick=0.2,
                          r_el=(0.8, -1.4, -5.6), r_hand=(3.2, -2.3, -9.2),
                          l_el=(0.5, 1.3, -5.8), l_hand=(1.6, 1.7, -11.0))),
        ]

    if kind == "claw_dash":
        # case1 Hoodie Bunny: 낮은 스트릿 복서 크라우치 → 도약 대시 어퍼컷 클로 → 착지!
        return [
            dict(bob=-1.8, lx=0.45, rx=-0.55, ll=0.0, rl=0.0, lean=-1.8, hair_sway=-1.6,
                 atk=dict(kick=-1.2,
                          r_el=(-2.8, -2.6, -3.8), r_hand=(-1.4, -3.2, -5.2),
                          l_el=(2.6, 1.6, -3.2), l_hand=(5.2, 0.8, -1.8))),
            dict(bob=-3.4, lx=0.70, rx=-0.85, ll=0.0, rl=0.5, lean=-3.0, hair_sway=-3.0,
                 atk=dict(kick=-2.2,
                          r_el=(-4.6, -3.4, -2.8), r_hand=(-4.0, -4.2, -3.6),
                          l_el=(3.4, 1.2, -2.2), l_hand=(6.4, 0.4, -0.4))),
            dict(bob=1.8, lx=1.05, rx=-0.95, ll=1.6, rl=2.8, lean=5.5, hair_sway=4.8,
                 atk=dict(kick=5.8,
                          r_el=(5.8, -0.4, 1.2), r_hand=(11.2, 2.2, 5.2),
                          l_el=(-3.2, 3.6, -3.2), l_hand=(-5.4, 5.6, -6.0))),
            dict(bob=0.4, lx=0.90, rx=-0.80, ll=0.6, rl=1.2, lean=4.2, hair_sway=5.0,
                 atk=dict(kick=4.2,
                          r_el=(4.8, 1.4, 1.8), r_hand=(9.4, 4.6, 4.2),
                          l_el=(-2.8, 3.6, -4.2), l_hand=(-4.8, 5.4, -7.8))),
            dict(bob=-1.0, lx=0.40, rx=-0.35, ll=0.0, rl=0.2, lean=1.6, hair_sway=2.0,
                 atk=dict(kick=1.6,
                          r_el=(1.6, -1.4, -4.2), r_hand=(3.2, -2.4, -8.2),
                          l_el=(-0.4, 2.0, -5.4), l_hand=(0.2, 2.8, -10.5))),
            dict(bob=0.0, lx=0.08, rx=-0.08, ll=0.0, rl=0.0, lean=0.3, hair_sway=0.5,
                 atk=dict(kick=0.2,
                          r_el=(0.3, -1.5, -6.2), r_hand=(0.8, -2.4, -12.0),
                          l_el=(0.3, 1.5, -6.2), l_hand=(0.8, 2.4, -12.0))),
        ]

    if kind == "grimoire_cast":
        # case5 Academy Student: 오른손 마도서 활짝 펼쳐 높이 들기 + 왼손 전방 강렬한 캐스트 찌르기!
        return [
            dict(bob=-0.6, lx=0.30, rx=-0.35, ll=0.0, rl=0.0, lean=-1.0, hair_sway=-1.0,
                 atk=dict(book_open=True, kick=-0.8,
                          r_el=(2.4, -2.4, -2.0), r_hand=(5.2, -2.4, 1.2),
                          l_el=(-1.2, 2.6, -3.0), l_hand=(0.6, 3.8, -1.2))),
            dict(bob=-1.2, lx=0.40, rx=-0.50, ll=0.0, rl=0.0, lean=-2.2, hair_sway=-2.2,
                 atk=dict(book_open=True, kick=-1.6,
                          r_el=(3.0, -2.6, -0.6), r_hand=(6.0, -2.6, 3.2),
                          l_el=(-3.2, 3.8, -0.6), l_hand=(-2.6, 5.0, 2.6))),
            dict(bob=0.4, lx=0.65, rx=-0.55, ll=0.0, rl=0.4, lean=3.2, hair_sway=3.8,
                 atk=dict(book_open=True, kick=4.2,
                          r_el=(2.6, -3.0, -0.8), r_hand=(5.4, -3.4, 2.8),
                          l_el=(5.4, 1.0, -0.4), l_hand=(11.0, 0.4, 1.6))),
            dict(bob=0.2, lx=0.55, rx=-0.45, ll=0.0, rl=0.2, lean=2.4, hair_sway=4.2,
                 atk=dict(book_open=True, kick=3.2,
                          r_el=(2.4, -2.8, -1.2), r_hand=(5.0, -3.0, 2.0),
                          l_el=(5.0, 1.4, -0.2), l_hand=(10.2, 1.2, 2.2))),
            dict(bob=-0.2, lx=0.25, rx=-0.20, ll=0.0, rl=0.0, lean=0.8, hair_sway=1.6,
                 atk=dict(book_open=False, kick=1.2,
                          r_el=(1.2, -1.6, -4.8), r_hand=(3.6, -0.6, -4.4),
                          l_el=(1.8, 1.8, -4.2), l_hand=(3.6, 2.4, -8.0))),
            dict(bob=0.0, lx=0.05, rx=-0.05, ll=0.0, rl=0.0, lean=0.2, hair_sway=0.4,
                 atk=dict(book_open=False, kick=0.2,
                          r_el=(0.7, -1.2, -6.0), r_hand=(3.2, 0.3, -5.4),
                          l_el=(0.3, 1.2, -6.2), l_hand=(0.9, 2.0, -12.0))),
        ]

    if kind == "starlight_cast":
        # case2 Silver School Uniform: 양손 가슴 앞으로 모아 기도/영창 → 오른손 앞으로 우아하게 펼쳐 별빛 방출!
        return [
            dict(bob=-0.4, lx=0.25, rx=-0.30, ll=0.0, rl=0.0, lean=-0.8, hair_sway=-1.0,
                 atk=dict(kick=-0.8,
                          r_el=(2.0, -1.8, -3.0), r_hand=(4.8, -0.8, -1.0),
                          l_el=(2.0, 1.8, -3.0), l_hand=(4.8, 0.8, -1.0))),
            dict(bob=0.4, lx=0.35, rx=-0.45, ll=0.0, rl=0.3, lean=-2.0, hair_sway=-2.4,
                 atk=dict(kick=-1.8,
                          r_el=(1.8, -1.6, -0.6), r_hand=(4.6, -0.6, 3.0),
                          l_el=(1.8, 1.6, -0.6), l_hand=(4.6, 0.6, 3.0))),
            dict(bob=0.8, lx=0.65, rx=-0.55, ll=0.0, rl=0.6, lean=3.0, hair_sway=4.2,
                 atk=dict(kick=4.2,
                          r_el=(5.4, -1.0, 0.2), r_hand=(10.8, -0.2, 2.2),
                          l_el=(-2.6, 3.2, -2.6), l_hand=(-5.2, 5.4, -4.6))),
            dict(bob=0.4, lx=0.55, rx=-0.45, ll=0.0, rl=0.3, lean=2.4, hair_sway=4.6,
                 atk=dict(kick=3.2,
                          r_el=(4.8, -1.4, 0.8), r_hand=(9.8, -1.2, 3.0),
                          l_el=(-2.2, 3.2, -3.4), l_hand=(-4.4, 5.2, -6.2))),
            dict(bob=0.0, lx=0.25, rx=-0.20, ll=0.0, rl=0.0, lean=0.8, hair_sway=1.6,
                 atk=dict(kick=1.2,
                          r_el=(1.8, -1.4, -4.0), r_hand=(3.6, -2.0, -7.8),
                          l_el=(-0.4, 1.8, -5.2), l_hand=(-0.4, 2.6, -10.2))),
            dict(bob=0.0, lx=0.05, rx=-0.05, ll=0.0, rl=0.0, lean=0.2, hair_sway=0.4,
                 atk=dict(kick=0.2,
                          r_el=(0.4, -1.3, -6.0), r_hand=(1.0, -2.1, -12.0),
                          l_el=(0.4, 1.3, -6.0), l_hand=(1.0, 2.1, -12.0))),
        ]

    # case7 Gothic Lolita: 고딕 우아한 오른팔 높이 들어올리기 → 대각선 전방 스윕 마력 파동!
    return [
        dict(bob=-0.6, lx=0.30, rx=-0.40, ll=0.0, rl=0.0, lean=-1.2, hair_sway=-1.2,
             atk=dict(kick=-1.0,
                      r_el=(-1.6, -3.4, -0.6), r_hand=(-1.0, -5.0, 4.2),
                      l_el=(0.8, 2.2, -4.2), l_hand=(2.4, 3.2, -7.6))),
        dict(bob=-1.4, lx=0.45, rx=-0.60, ll=0.0, rl=0.2, lean=-2.6, hair_sway=-2.6,
             atk=dict(kick=-2.0,
                      r_el=(-2.8, -4.0, 2.0), r_hand=(-2.6, -4.8, 8.2),
                      l_el=(1.2, 2.6, -3.4), l_hand=(3.0, 3.8, -6.2))),
        dict(bob=0.2, lx=0.70, rx=-0.65, ll=0.0, rl=0.6, lean=3.6, hair_sway=4.2,
             atk=dict(kick=4.6,
                      r_el=(5.4, -0.6, -0.6), r_hand=(10.6, 1.4, 0.8),
                      l_el=(-2.4, 3.4, -3.6), l_hand=(-4.8, 5.4, -6.4))),
        dict(bob=0.0, lx=0.55, rx=-0.50, ll=0.0, rl=0.3, lean=2.8, hair_sway=4.6,
             atk=dict(kick=3.4,
                      r_el=(4.6, 1.4, -1.8), r_hand=(9.2, 4.2, -2.6),
                      l_el=(-2.0, 3.2, -4.4), l_hand=(-4.0, 5.2, -8.2))),
        dict(bob=-0.2, lx=0.25, rx=-0.20, ll=0.0, rl=0.0, lean=1.0, hair_sway=1.8,
             atk=dict(kick=1.4,
                      r_el=(1.6, -1.0, -4.6), r_hand=(3.4, -1.8, -8.8),
                      l_el=(-0.4, 2.0, -5.6), l_hand=(-0.2, 2.8, -10.8))),
        dict(bob=0.0, lx=0.05, rx=-0.05, ll=0.0, rl=0.0, lean=0.2, hair_sway=0.4,
             atk=dict(kick=0.2,
                      r_el=(0.3, -1.5, -6.6), r_hand=(0.8, -2.5, -12.4),
                      l_el=(0.3, 1.5, -6.6), l_hand=(0.8, 2.5, -12.4))),
    ]


# ══════════════════════════════════════════════════════════════════════════════
# 8방향 16× MSAA 공격 벡터 VFX (클리핑 0건 안전 클램프 + 후면 NE/N/NW 깊이정렬!)
# ══════════════════════════════════════════════════════════════════════════════
def dir_vec(k: int):
    rad = math.radians(45 * k)
    fx = math.cos(rad)
    fy = -math.sin(rad) * 0.50
    mag = math.hypot(fx, fy) or 1.0
    ux, uy = fx / mag, fy / mag
    return fx, fy, ux, uy, -uy, ux


def clamp_pt(x, y, pad=18.0):
    return max(pad, min(224.0 - pad, x)), max(pad + 2.0, min(264.0 - pad - 2.0, y))


def safe_glow(cx, cy, rx, ry, color):
    rx, ry = min(rx, 28.0), min(ry, 22.0)
    gx = max(rx + 6.0, min(218.0 - rx, cx))
    gy = max(ry + 6.0, min(258.0 - ry, cy))
    return f"        glow {gx:.1f} {gy:.1f} {rx:.1f} {ry:.1f} {color}"


def star4(cx, cy, r, color):
    r = min(r, 10.0)
    cx = max(r + 8.0, min(216.0 - r, cx))
    cy = max(r + 8.0, min(256.0 - r, cy))
    ri = r * 0.28
    return (
        f"        path fill {color} d "
        f"M {cx:.1f} {cy-r:.1f} L {cx+ri:.1f} {cy-ri:.1f} L {cx+r:.1f} {cy:.1f} "
        f"L {cx+ri:.1f} {cy+ri:.1f} L {cx:.1f} {cy+r:.1f} L {cx-ri:.1f} {cy+ri:.1f} "
        f"L {cx-r:.1f} {cy:.1f} L {cx-ri:.1f} {cy-ri:.1f} Z"
    )


def make_attack_vfx(vfx_cfg, k: int, fi: int):
    kind = vfx_cfg["kind"]
    c_out, c_mid, c_core, c_glow = vfx_cfg["c_outer"], vfx_cfg["c_mid"], vfx_cfg["c_core"], vfx_cfg["c_glow"]
    fx, fy, ux, uy, px, py = dir_vec(k)
    facing_back = k in (1, 2, 3)

    is_melee = kind in ("crimson_iaijutsu", "moonlight_odachi", "claw_dash")
    ox = 112.0 + fx * (28.0 if is_melee else 20.0)
    oy = 132.0 + fy * (18.0 if is_melee else 16.0)

    back_cmds, vfx = [], []

    def pt(fwd, side, dy=0.0):
        return clamp_pt(ox + ux * fwd + px * side, oy + uy * fwd + py * side + dy, 20.0)

    if fi in (0, 1):
        sc = 0.55 if fi == 0 else 1.0
        gx, gy = pt(-4.0, 0.0, -8.0)
        back_cmds.append(safe_glow(gx, gy, 22 * sc, 18 * sc, c_glow))
        if fi == 1:
            vfx.append(star4(gx + px * 9, gy - 8, 7.5, c_core))
            vfx.append(star4(gx - px * 10, gy + 5, 5.2, c_mid))
            if not is_melee:
                vfx.append(f"        ellipse {gx:.1f} {gy:.1f} 13.0 9.0 0 stroke {c_mid} 1.8")
    elif fi in (2, 3, 4):
        if is_melee:
            if fi == 2:
                reach = 50.0 if kind == "moonlight_odachi" else 44.0
                span = 46.0 if kind == "moonlight_odachi" else 40.0
                a0 = pt(-4.0, -span, -16.0)
                ac = pt(reach + 10.0, 0.0, -2.0)
                a1 = pt(4.0, span, 16.0)
                w_out = 13.0 if kind == "moonlight_odachi" else 10.5
                w_core = 5.2 if kind == "moonlight_odachi" else 4.2
                vfx += [
                    safe_glow(ac[0], ac[1], 28.0, 22.0, c_glow),
                    f"        stroke {c_out} 2.0 {w_out:.1f} d M {a0[0]:.1f} {a0[1]:.1f} Q {ac[0]:.1f} {ac[1]:.1f} {a1[0]:.1f} {a1[1]:.1f}",
                    f"        stroke {c_mid} 1.5 {w_out*0.65:.1f} d M {a0[0]:.1f} {a0[1]:.1f} Q {ac[0]:.1f} {ac[1]:.1f} {a1[0]:.1f} {a1[1]:.1f}",
                    f"        stroke {c_core} 1.0 {w_core:.1f} d M {a0[0]:.1f} {a0[1]:.1f} Q {ac[0]:.1f} {ac[1]:.1f} {a1[0]:.1f} {a1[1]:.1f}",
                ]
                if kind == "crimson_iaijutsu":
                    b0 = pt(6.0, span * 0.82, -16.0)
                    bc = pt(reach + 2.0, 0.0, 4.0)
                    b1 = pt(-2.0, -span * 0.82, 16.0)
                    vfx += [
                        f"        stroke #ff72c4dd 1.4 6.2 d M {b0[0]:.1f} {b0[1]:.1f} Q {bc[0]:.1f} {bc[1]:.1f} {b1[0]:.1f} {b1[1]:.1f}",
                        f"        stroke #fff4e8f2 0.8 2.5 d M {b0[0]:.1f} {b0[1]:.1f} Q {bc[0]:.1f} {bc[1]:.1f} {b1[0]:.1f} {b1[1]:.1f}",
                    ]
                elif kind == "claw_dash":
                    for off in (-9.5, 9.5):
                        c0 = pt(4.0, -span * 0.65, off - 6.0)
                        cc = pt(reach + 2.0, 0.0, off)
                        c1 = pt(10.0, span * 0.65, off + 8.0)
                        vfx.append(f"        stroke {c_mid} 1.2 4.0 d M {c0[0]:.1f} {c0[1]:.1f} Q {cc[0]:.1f} {cc[1]:.1f} {c1[0]:.1f} {c1[1]:.1f}")
                vfx.append(star4(ac[0], ac[1], 9.5, c_core))
                vfx.append(star4(a1[0], a1[1], 6.8, c_mid))
            elif fi == 3:
                reach = 54.0 if kind == "moonlight_odachi" else 48.0
                span = 46.0
                a0 = pt(6.0, -span * 0.82, -12.0)
                ac = pt(reach + 8.0, 4.0, -2.0)
                a1 = pt(8.0, span * 0.86, 14.0)
                vfx += [
                    safe_glow(ac[0], ac[1], 24.0, 18.0, c_glow),
                    f"        stroke {c_mid} 1.0 5.0 d M {a0[0]:.1f} {a0[1]:.1f} Q {ac[0]:.1f} {ac[1]:.1f} {a1[0]:.1f} {a1[1]:.1f}",
                    f"        stroke {c_core} 0.6 2.2 d M {a0[0]:.1f} {a0[1]:.1f} Q {ac[0]:.1f} {ac[1]:.1f} {a1[0]:.1f} {a1[1]:.1f}",
                    star4(ac[0] + px * 10, ac[1] - 8, 8.0, c_core),
                    star4(ac[0] - px * 12, ac[1] + 9, 5.5, c_mid),
                ]
            else:
                s1 = pt(46.0, 14.0, -6.0)
                s2 = pt(38.0, -16.0, 8.0)
                vfx += [star4(s1[0], s1[1], 5.8, c_core), star4(s2[0], s2[1], 4.4, c_mid)]
        elif kind == "arcane_arrow":
            if fi == 2:
                p_ring = pt(18.0, 0.0, -10.0)
                p_tail = pt(14.0, 0.0, -10.0)
                p_tip = pt(64.0, 0.0, -10.0)
                p_hl = pt(52.0, -7.2, -10.0)
                p_hr = pt(52.0, 7.2, -10.0)
                vfx += [
                    safe_glow(p_ring[0], p_ring[1], 24.0, 20.0, c_glow),
                    f"        ellipse {p_ring[0]:.1f} {p_ring[1]:.1f} 11.0 15.0 0 stroke {c_mid} 2.4",
                    f"        stroke {c_out} 6.2 2.0 d M {p_tail[0]:.1f} {p_tail[1]:.1f} L {p_tip[0]:.1f} {p_tip[1]:.1f}",
                    f"        stroke {c_core} 3.0 1.2 d M {p_tail[0]:.1f} {p_tail[1]:.1f} L {p_tip[0]:.1f} {p_tip[1]:.1f}",
                    f"        path fill {c_core} stroke {c_out} 1.4 d M {p_tip[0]:.1f} {p_tip[1]:.1f} L {p_hl[0]:.1f} {p_hl[1]:.1f} L {p_hr[0]:.1f} {p_hr[1]:.1f} Z",
                    star4(p_tip[0], p_tip[1], 9.2, "#fff6ccff"),
                ]
            elif fi == 3:
                p_ring = pt(22.0, 0.0, -10.0)
                p_tail = pt(26.0, 0.0, -10.0)
                p_tip = pt(72.0, 0.0, -10.0)
                vfx += [
                    f"        ellipse {p_ring[0]:.1f} {p_ring[1]:.1f} 15.0 20.0 0 stroke {c_out} 1.6",
                    f"        stroke {c_mid} 4.0 0.8 d M {p_tail[0]:.1f} {p_tail[1]:.1f} L {p_tip[0]:.1f} {p_tip[1]:.1f}",
                    f"        stroke {c_core} 2.0 0.5 d M {p_tail[0]:.1f} {p_tail[1]:.1f} L {p_tip[0]:.1f} {p_tip[1]:.1f}",
                    star4(p_tip[0], p_tip[1], 7.8, "#fff8d8ff"),
                    star4(p_ring[0] + px * 12, p_ring[1] - 10, 5.2, c_core),
                ]
            else:
                p_end = pt(56.0, 0.0, -10.0)
                vfx += [star4(p_end[0], p_end[1] - 6, 5.4, "#fff4c8dd"), star4(p_end[0] - px * 10, p_end[1] + 6, 4.0, c_mid)]
        else:
            if fi == 2:
                pc = pt(36.0, 0.0, -8.0)
                p_far = pt(64.0, 0.0, -8.0)
                p_l = pt(46.0, -24.0, -10.0)
                p_r = pt(46.0, 24.0, 6.0)
                vfx += [
                    safe_glow(pc[0], pc[1], 28.0, 22.0, c_glow),
                    f"        ellipse {pc[0]:.1f} {pc[1]:.1f} 20.0 16.0 0 stroke {c_out} 3.2",
                    f"        ellipse {pc[0]:.1f} {pc[1]:.1f} 13.0 10.5 0 stroke {c_core} 1.8",
                    f"        stroke {c_mid} 7.2 1.5 d M {ox:.1f} {oy-8:.1f} L {p_far[0]:.1f} {p_far[1]:.1f}",
                    f"        stroke {c_core} 3.0 0.8 d M {ox:.1f} {oy-8:.1f} L {p_far[0]:.1f} {p_far[1]:.1f}",
                    star4(p_far[0], p_far[1], 10.0, c_core),
                    star4(p_l[0], p_l[1], 7.2, c_mid),
                    star4(p_r[0], p_r[1], 7.2, c_mid),
                ]
            elif fi == 3:
                pc = pt(44.0, 0.0, -8.0)
                p_l = pt(54.0, -26.0, -12.0)
                p_r = pt(54.0, 26.0, 8.0)
                vfx += [
                    safe_glow(pc[0], pc[1], 24.0, 18.0, c_glow),
                    f"        ellipse {pc[0]:.1f} {pc[1]:.1f} 25.0 19.0 0 stroke {c_mid} 2.0",
                    star4(pc[0], pc[1], 8.8, c_core),
                    star4(p_l[0], p_l[1], 6.4, c_core),
                    star4(p_r[0], p_r[1], 6.4, c_mid),
                ]
            else:
                p1 = pt(50.0, -14.0, -10.0)
                p2 = pt(46.0, 16.0, 4.0)
                vfx += [star4(p1[0], p1[1], 5.6, c_core), star4(p2[0], p2[1], 4.4, c_mid)]

    if facing_back:
        return back_cmds + vfx, []
    return back_cmds, vfx


# ══════════════════════════════════════════════════════════════════════════════
# 전 7종 스펙 (`charsheet_case1`..`charsheet_case7`)
# ══════════════════════════════════════════════════════════════════════════════
SPECS = {
    "case1": dict(
        title="Hoodie Bunny Girl",
        pose=pose_bunny,
        face=make_face_bunny,
        render=dict(style="pop", ao="0.92", crease="0.42", ink="1.45", shadow="#10081466"),
        parts={"skirt_tex": (64, 64, make_case4_skirt_tex()), "fishnet_tex": (64, 64, make_case4_fishnet_tex())},
        vfx=dict(kind="claw_dash", c_outer="#e81458dd", c_mid="#ff4c94ee", c_core="#fff0f8ff", c_glow="#ff1c6866"),
        ramps={
            "skin": ("#ffe8dc", 0.046, 6, 0),
            "mesh": ("#f8d8ce", 0.052, 6, 0),
            "white": ("#f8f6fc", 0.068, 6, 1),
            "dark": ("#201c2a", 0.082, 6, 1),
            "skirt": ("#201c2a", 0.082, 6, 1),
            "hood": ("#2c2a38", 0.090, 6, 1),
            "red": ("#e41e4e", 0.105, 9, 1),
            "pink": ("#eeaac2", 0.082, 7, 1),
        },
    ),
    "case2": dict(
        title="Silver Hair School Uniform",
        pose=pose_airy_uniform,
        face=make_face_airy,
        render=dict(style="airy", ao="0.54", crease="0.68", ink="0.90", shadow="#7a78aa34"),
        parts={"skirt_tex": (64, 64, make_case5_skirt_tex())},
        vfx=dict(kind="starlight_cast", c_outer="#7880e8cc", c_mid="#b8d0ffee", c_core="#fffffffa", c_glow="#9eb8ff66"),
        ramps={
            "skin": ("#ffeae0", 0.040, 6, 0),
            "hair": ("#e4ecff", 0.068, 7, 1),
            "white": ("#fafaff", 0.055, 6, 1),
            "skirt": ("#f6f6ff", 0.058, 6, 1),
            "peri": ("#b2b4e4", 0.078, 8, 1),
            "indigo": ("#564c8e", 0.088, 8, 1),
            "gold": ("#e4c264", 0.088, 8, 1),
            "pink": ("#f8b0c0", 0.072, 7, 1),
            "gem": ("#c4e2ff", 0.065, 6, 1),
            "tights": ("#464058", 0.075, 6, 1),
            "shoe": ("#785e56", 0.078, 7, 1),
        },
    ),
    "case3": dict(
        title="Kitsune Ninja Warrior",
        pose=pose_kitsune,
        face=make_face_kitsune,
        render=dict(style="noir", ao="0.90", crease="0.42", ink="1.38", shadow="#0e061472"),
        parts={"brocade_tex": (64, 64, make_case6_brocade_tex())},
        vfx=dict(kind="crimson_iaijutsu", c_outer="#c81028ee", c_mid="#ff3c78f2", c_core="#fff4e4ff", c_glow="#ff1e4c66"),
        ramps={
            "skin": ("#fff2ec", 0.044, 6, 0),
            "hair": ("#241c2c", 0.075, 7, 1),
            "suit": ("#282436", 0.086, 6, 1),
            "mask": ("#1e1a28", 0.082, 6, 1),
            "skirt": ("#1e1a2a", 0.080, 6, 1),
            "crimson": ("#dc1c2c", 0.110, 9, 1),
            "scarlet": ("#e64028", 0.105, 8, 1),
            "scabbard": ("#3a2842", 0.082, 7, 1),
            "trim": ("#5c566e", 0.085, 6, 1),
            "gold": ("#e8be52", 0.095, 8, 1),
            "blade": ("#e8ecff", 0.060, 6, 0),
        },
    ),
    "case4": dict(
        title="Silver Hair Samurai Warrior",
        pose=pose_samurai,
        face=make_face_samurai,
        render=dict(style="gacha", ao="0.70", crease="0.48", ink="0.95", shadow="#4442783e"),
        parts={
            "coat_tex": (64, 64, make_case7_coat_tex()),
            "fishnet_r_tex": (64, 64, make_case7_fishnet_r_tex()),
            "fishnet_l_tex": (64, 64, make_case7_fishnet_l_tex()),
        },
        vfx=dict(kind="moonlight_odachi", c_outer="#5840d8ee", c_mid="#38c4fff2", c_core="#f4fffffa", c_glow="#68a8ff66"),
        ramps={
            "skin": ("#fff4f0", 0.038, 6, 0),
            "mesh_r": ("#f8e4dc", 0.048, 6, 0),
            "mesh_l": ("#f8e4dc", 0.048, 6, 0),
            "hair": ("#f2f5ff", 0.064, 7, 1),
            "fur": ("#ffffff", 0.050, 6, 1),
            "white": ("#fafaff", 0.058, 6, 1),
            "dark": ("#262234", 0.082, 6, 1),
            "armor": ("#4e424a", 0.085, 6, 1),
            "magenta": ("#e8246a", 0.105, 9, 1),
            "red": ("#d81e36", 0.100, 9, 1),
            "pink_sash": ("#ffa8ca", 0.072, 7, 1),
            "sleeve_l": ("#7474e6", 0.090, 8, 1),
            "coat": ("#e6dcf8", 0.075, 8, 1),
            "blade": ("#d8f6ff", 0.055, 6, 0),
        },
    ),
    "case5": dict(
        title="Academy Student with Book",
        pose=pose_academy,
        face=make_face_vn,
        render=dict(style="vn", ao="0.82", crease="0.52", ink="1.12", shadow="#24142848"),
        parts={"plaid_tex": (64, 64, make_case1_plaid_tex())},
        vfx=dict(kind="grimoire_cast", c_outer="#c82858dd", c_mid="#f4b848ee", c_core="#fff8e0ff", c_glow="#ff547862"),
        ramps={
            "skin": ("#fde4ce", 0.048, 6, 0),
            "hair": ("#84526e", 0.102, 9, 1),
            "white": ("#f6f4fa", 0.065, 6, 1),
            "blazer": ("#40455e", 0.09, 7, 1),
            "skirt": ("#3c4156", 0.08, 7, 1),
            "lace": ("#282534", 0.075, 6, 1),
            "ribbon": ("#e03c6c", 0.10, 9, 1),
            "tights": ("#4a3c44", 0.08, 6, 1),
            "shoe": ("#584244", 0.085, 6, 1),
            "book": ("#885a40", 0.095, 8, 1),
            "gold": ("#f6cf66", 0.085, 8, 0),
        },
    ),
    "case6": dict(
        title="White Witch Archer",
        pose=pose_witch,
        face=make_face_witch,
        render=dict(style="watercolor", ao="0.56", crease="0.52", ink="1.00", shadow="#7a70a836"),
        parts={"dress_tex": (64, 64, make_case2_dress_tex())},
        vfx=dict(kind="arcane_arrow", c_outer="#48b4f8dd", c_mid="#a6ecfff2", c_core="#fffce8ff", c_glow="#7ce0ff66"),
        ramps={
            "skin": ("#fff0dc", 0.038, 6, 0),
            "hair": ("#d8c6f2", 0.075, 8, 1),
            "white": ("#f8f8ff", 0.056, 6, 1),
            "dress": ("#fafaff", 0.054, 6, 1),
            "hat_under": ("#c8b2ec", 0.056, 7, 1),
            "cape": ("#a6defa", 0.076, 7, 1),
            "lilac": ("#e2daf8", 0.070, 7, 1),
            "bow": ("#e4eaf8", 0.074, 6, 1),
            "gold": ("#f4c254", 0.09, 8, 1),
            "dark": ("#4a3a46", 0.075, 6, 1),
            "arrow": ("#8ef0ff", 0.055, 6, 0),
        },
    ),
    "case7": dict(
        title="Silver Hair Gothic Lolita",
        pose=pose_gothic,
        face=make_face_gothic,
        render=dict(style="cel", ao="0.78", crease="0.48", ink="0.88", shadow="#201c2c42"),
        parts={"frill_tex": (64, 64, make_case3_frill_tex())},
        vfx=dict(kind="gothic_wave", c_outer="#6a30a8dd", c_mid="#e87cb4ee", c_core="#fff0f8ff", c_glow="#9c54d862"),
        ramps={
            "skin": ("#ffece0", 0.044, 6, 0),
            "hair": ("#ece8f0", 0.072, 7, 1),
            "hair_tip": ("#eea6be", 0.082, 8, 1),
            "white": ("#f8f6fc", 0.062, 6, 1),
            "tunic": ("#524a64", 0.088, 8, 1),
            "purple": ("#6e3e8a", 0.095, 9, 1),
            "dark": ("#262230", 0.072, 6, 1),
            "skirt": ("#262230", 0.072, 6, 1),
            "gold": ("#e4c03c", 0.095, 8, 1),
            "bandage": ("#e4c696", 0.072, 6, 1),
        },
    ),
}


def build_one(case_id: str) -> str:
    spec = SPECS[case_id]
    pose_fn = spec["pose"]
    out_name = f"charsheet_{case_id}"

    # 1. 팔레트 램프 키 자동 할당
    pool = [c for c in "ABCDEFGIJKLMNOPQRSTUVWXYabcdefghijkmnoqrstuvwxyz0123456789!$%&*+?@^;:<>[]{}()|_-,'\""]
    keys = iter(pool)
    rk = {r: "".join(next(keys) for _ in range(5)) for r in spec["ramps"]}

    pal = ["palette"]
    for r, k in rk.items():
        base, step, hue, at_idx = spec["ramps"][r]
        pal.append(f"    ramp {r} {k} from {base} at {at_idx} step {step} hue {hue}")
    pal += ["    Z #1a1220", "end"]

    # 2. 3클립 × 6프레임 3D 포즈 생성 (Idle · Walk · Attack)
    idle_poses = [
        pose_fn(bob=0.0, hair_sway=0.0, blink=False),
        pose_fn(bob=-0.35, hair_sway=0.9, blink=False),
        pose_fn(bob=-0.55, hair_sway=1.3, blink=False),
        pose_fn(bob=-0.25, hair_sway=0.3, blink=True),
        pose_fn(bob=0.15, hair_sway=-1.0, blink=False),
        pose_fn(bob=0.25, hair_sway=-0.8, blink=False),
    ]
    # 진짜 3D 걷기 6프레임 (왼발 앞 접지 → 통과·오른발 들림 → 오른발 스윙 → 오른발 앞 접지 → 통과·왼발 들림 → 왼발 스윙!)
    walk_poses = [
        pose_fn(bob=0.0,  lx=1.00, rx=-1.00, ll=0.2, rl=0.0, lean=1.6, hair_sway=2.4),
        pose_fn(bob=1.15, lx=0.35, rx=-0.30, ll=0.0, rl=3.2, lean=2.1, hair_sway=3.6),
        pose_fn(bob=0.55, lx=-0.35, rx=0.45, ll=0.0, rl=3.6, lean=1.9, hair_sway=2.6),
        pose_fn(bob=0.0,  lx=-1.00, rx=1.00, ll=0.0, rl=0.2, lean=1.6, hair_sway=-2.4),
        pose_fn(bob=1.15, lx=-0.30, rx=0.35, ll=3.2, rl=0.0, lean=2.1, hair_sway=-3.6),
        pose_fn(bob=0.55, lx=0.45, rx=-0.35, ll=3.6, rl=0.0, lean=1.9, hair_sway=-2.6),
    ]
    atk_dicts = make_attack_poses(spec["vfx"]["kind"])
    attack_poses = [pose_fn(**kw) for kw in atk_dicts]

    clips = [
        ("Idle", 150, "loop", idle_poses, False),
        ("Walk", 105, "loop", walk_poses, False),
        ("Attack", 95, "once", attack_poses, True),
    ]

    lines = [
        f"// CharSheet {case_id} ({spec['title']}) — 100% 순수 WorldCanvas 네이티브(model + vector) 8방향 Idle · Walk · Attack",
        "canvas 1",
        f"cell {CELL[0]} {CELL[1]}",
        *pal,
        "part face_open 256 160",
        "    vector",
        *spec["face"](blink=False),
        "    end",
        "end",
        "part face_blink 256 160",
        "    vector",
        *spec["face"](blink=True),
        "    end",
        "end",
    ]
    for pname, (pw, ph, pcmds) in spec["parts"].items():
        lines += [f"part {pname} {pw} {ph}", "    vector", *pcmds, "    end", "end"]

    rcfg = spec["render"]
    for clip_name, ms, mode, poses, is_atk in clips:
        tag = clip_name.lower()
        for k in range(8):
            yaw = 45 * k
            for fi, body in enumerate(poses):
                back_vfx, front_vfx = make_attack_vfx(spec["vfx"], k, fi) if is_atk else ([], [])
                lines += [
                    f"frame {tag}_{k}_{fi}",
                    "    vector",
                    f"        glow {ORIGIN[0]} {ORIGIN[1] + 2} 32 10.5 {rcfg['shadow']}",
                    *back_vfx,
                    "    end",
                    f"    model {yaw} {PITCH} {ORIGIN[0]} {ORIGIN[1]} smooth 0.72 contour 2.5 scale {SCALE} blend material style {rcfg['style']} ao {rcfg['ao']} crease {rcfg['crease']} aa 3 ink {rcfg['ink']}",
                    *["    " + p for p in body],
                    "    end",
                ]
                if front_vfx:
                    lines += ["    vector", *front_vfx, "    end"]
                lines.append("end")

    lines += [
        "sheet",
        "    directions 8",
        "    tinted false",
        "    pixels_per_meter 64",
    ]
    for clip_name, ms, mode, poses, _ in clips:
        tag = clip_name.lower()
        lines.append(f"    clip {clip_name} {ms} {mode}")
        for k in range(8):
            lines.append("        row " + " ".join(f"{tag}_{k}_{fi}" for fi in range(len(poses))))
        lines.append("    end")
    lines += [
        "end",
        "output",
        f"    image {out_name}.png",
        f"    sheet {out_name}.sheet.ron",
        "end",
    ]

    OUT_DIR.mkdir(parents=True, exist_ok=True)
    cpath = OUT_DIR / f"{out_name}.canvas"
    cpath.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    subprocess.run([str(WC), "build", str(cpath)], check=True)
    return out_name


def verify_and_make_previews(names):
    cw, ch = CELL
    dirs_order = [6, 7, 0, 1, 2, 3, 4, 5]
    sheets = {}
    total_clipped = 0

    for name in names:
        im = Image.open(OUT_DIR / f"{name}.png").convert("RGBA")
        sheets[name] = im
        px = im.load()
        clipped = 0
        for r in range(24):
            for c in range(6):
                x0, y0 = c * cw, r * ch
                hit = any(px[x0 + x, y0][3] > 0 or px[x0 + x, y0 + ch - 1][3] > 0 for x in range(cw))
                if not hit:
                    hit = any(px[x0, y0 + y][3] > 0 or px[x0 + cw - 1, y0 + y][3] > 0 for y in range(ch))
                if hit:
                    clipped += 1
                    print(f"  CLIP {name}: row={r} col={c}")
        total_clipped += clipped
        print(f"CLIP CHECK {name}: {clipped} / 144 ({im.width}x{im.height})")

    # 단일 프로토타입 검수 시트 (3행: Idle 6f SE / Walk 6f SE / Attack 6f SE)
    if len(names) == 1:
        name = names[0]
        im = sheets[name]
        proto = Image.new("RGBA", (cw * 6, ch * 4), (44, 52, 68, 255))
        # 행 0: Idle S/SE/E/NE/N/W 6방향
        for ci, k in enumerate((6, 7, 0, 1, 2, 4)):
            proto.alpha_composite(im.crop((0, k * ch, cw, (k + 1) * ch)), (ci * cw, 0))
        # 행 1: Walk SE 6프레임
        proto.alpha_composite(im.crop((0, (8 + 7) * ch, cw * 6, (8 + 8) * ch)), (0, ch))
        # 행 2: Attack SE 6프레임
        proto.alpha_composite(im.crop((0, (16 + 7) * ch, cw * 6, (16 + 8) * ch)), (0, ch * 2))
        # 행 3: Attack E(측면) 6프레임
        proto.alpha_composite(im.crop((0, (16 + 0) * ch, cw * 6, (16 + 1) * ch)), (0, ch * 3))
        ppath = ROOT / "preview" / f"native_proto_{name}.png"
        proto.save(ppath)
        print(f"PROTO SHEET -> {ppath} (total_clipped={total_clipped})")
        return

    # 1. 전 7종 8방향 Idle + Attack 임팩트 리뷰 시트
    rev_idle = Image.new("RGBA", (cw * 9, ch * len(names)), (44, 52, 68, 255))
    rev_atk = Image.new("RGBA", (cw * 9, ch * len(names)), (44, 52, 68, 255))
    for ri, name in enumerate(names):
        im = sheets[name]
        for ci, k in enumerate(dirs_order):
            rev_idle.alpha_composite(im.crop((0, k * ch, cw, (k + 1) * ch)), (ci * cw, ri * ch))
            rev_atk.alpha_composite(im.crop((2 * cw, (16 + k) * ch, 3 * cw, (16 + k + 1) * ch)), (ci * cw, ri * ch))
        # 마지막 열: 정면 얼굴 2배 클로즈업(Idle) / Walk 통과 포즈(Attack)
        face_crop = im.crop((64, 6 * ch + 28, 160, 6 * ch + 132)).resize((192, 208), Image.NEAREST)
        rev_idle.alpha_composite(face_crop, (8 * cw + 16, ri * ch + 28))
        rev_atk.alpha_composite(im.crop((1 * cw, (8 + 7) * ch, 2 * cw, (8 + 8) * ch)), (8 * cw, ri * ch))

    rev_idle.save(ROOT / "preview" / "charsheet_all7_review.png")
    rev_atk.save(ROOT / "preview" / "charsheet_all7_attack_review.png")

    # 2. Walk 6프레임 스트립 (case1, case4, case6 SE 방향)
    wstrip = Image.new("RGBA", (cw * 6, ch * 3), (44, 52, 68, 255))
    for ri, cname in enumerate(("charsheet_case1", "charsheet_case4", "charsheet_case6")):
        if cname in sheets:
            wstrip.alpha_composite(sheets[cname].crop((0, (8 + 7) * ch, cw * 6, (8 + 8) * ch)), (0, ri * ch))
    wstrip.save(ROOT / "preview" / "charsheet_walk_strip.png")

    # 3. Attack 6프레임 스트립 (case3 쌍검, case4 오다치, case6 활, case5 마도서 SE 방향)
    astrip = Image.new("RGBA", (cw * 6, ch * 4), (44, 52, 68, 255))
    for ri, cname in enumerate(("charsheet_case3", "charsheet_case4", "charsheet_case6", "charsheet_case5")):
        if cname in sheets:
            astrip.alpha_composite(sheets[cname].crop((0, (16 + 7) * ch, cw * 6, (16 + 8) * ch)), (0, ri * ch))
    astrip.save(ROOT / "preview" / "charsheet_attack_strip.png")

    # 4. 전 7종 GIF 3종 (Idle / Walk / Attack — S + SE)
    for clip_tag, base_row, dur in (("idle", 0, 150), ("walk", 8, 105), ("attack", 16, 95)):
        gif_frames = []
        for fi in range(6):
            fr = Image.new("RGBA", (cw * len(names), ch * 2), (44, 52, 68, 255))
            for ci, name in enumerate(names):
                im = sheets[name]
                fr.alpha_composite(im.crop((fi * cw, (base_row + 6) * ch, (fi + 1) * cw, (base_row + 7) * ch)), (ci * cw, 0))
                fr.alpha_composite(im.crop((fi * cw, (base_row + 7) * ch, (fi + 1) * cw, (base_row + 8) * ch)), (ci * cw, ch))
            gif_frames.append(fr.convert("RGB"))
        if clip_tag == "attack":
            gif_frames += [gif_frames[-1], gif_frames[-1]]
        gif_path = ROOT / "preview" / f"charsheet_all7_{clip_tag}.gif"
        gif_frames[0].save(gif_path, save_all=True, append_images=gif_frames[1:], duration=dur, loop=0)
    print(f"ALL 7 NATIVE PREVIEWS SAVED (total_clipped={total_clipped})")


def main():
    args = sys.argv[1:]
    skip_built = "--skip-case4" in args
    only_rebuild = [a[10:] for a in args if a.startswith("--rebuild=")]
    args = [a for a in args if a != "--skip-case4" and not a.startswith("--rebuild=")]
    targets = args or [f"case{i}" for i in range(1, 8)]
    if only_rebuild:
        to_build = only_rebuild
    else:
        to_build = [t for t in targets if not (skip_built and t == "case4")]
    # worldcanvas.exe 내부가 이미 전체 CPU 코어를 병렬 사용하므로 동시 프로세스는 2개로 제한해 스래싱 방지
    with ThreadPoolExecutor(max_workers=min(2, max(1, len(to_build)))) as ex:
        list(ex.map(build_one, to_build))
    verify_and_make_previews([f"charsheet_{t}" for t in targets])


if __name__ == "__main__":
    main()
