"""WorldCanvas/reference/models/case1~case5 8방향 아이소메트릭 스프라이트 생성기.
- 방식 C (3d_flush: 순수 3D 밀착 눈동자) + 3.2등신 클래식 치비 SD 비율
- 클립 구성: Idle (4프레임, 호흡·머리카락 흔들림·눈깜빡임) + Walk (6프레임, 8방향 걷기)
- 생성 위치: WorldCanvas/sprites/models/iso_case{1..5}.{canvas,png,sheet.ron}
"""
import math
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from iso8 import cap, ell, sph
from iso_monsters import toward
from iso_objhead import POOL, cone

ROOT = Path(__file__).resolve().parent.parent
OUT_DIR = ROOT / "sprites" / "models"
WC = ROOT / "target" / "release" / "worldcanvas.exe"

PITCH = 30
SCALE = 1.25
CELL = (104, 124)
ORIGIN = (52, 106)
SMOOTH = 1.3
CONTOUR = 3


def add_vec(a, b, s=1.0):
    return (a[0] + b[0] * s, a[1] + b[1] * s, a[2] + b[2] * s)


def flush_eyes(hx, hz, hr, blink=False, lash_ramp=None, z_off=-0.08, ang_deg=24):
    """방식 C (3d_flush) — 얼굴 곡면에 밀착된 순수 3D 타원 눈동자 + 3D 광택."""
    out = []
    for s in (1, -1):
        ang = math.radians(s * ang_deg)
        ex = hx + hr * 0.94 * math.cos(ang)
        ey = hr * 0.94 * math.sin(ang)
        ez = hz + hr * z_off
        if blink:
            out.append(ell("eye3d", (ex + 0.1, ey, ez - 0.35), (0.75, hr * 0.18, 0.38)))
        else:
            out.append(ell("eye3d", (ex, ey, ez), (0.85, hr * 0.175, hr * 0.27)))
            out.append(sph("white", (ex + 0.52, ey + s * 0.22, ez + hr * 0.10), hr * 0.068))
            if lash_ramp:
                out.append(ell(lash_ramp, (ex + 0.2, ey, ez + hr * 0.24), (0.72, hr * 0.19, 0.48)))
    return out


def silky_back_hair(hx, hz, hair_sway, length=21.5, ramp="hair", tip_ramp=None, width_k=1.0):
    """7가닥 겹침 캡슐로 뒤에서 봐도 끊김 없이 실크처럼 이어지는 긴 생머리."""
    out = []
    strands = (
        (0.0, length, 3.8, 2.3),
        (2.8, length - 0.8, 3.4, 2.0), (-2.8, length - 0.8, 3.4, 2.0),
        (5.4, length - 2.2, 3.1, 1.8), (-5.4, length - 2.2, 3.1, 1.8),
        (7.4, length - 4.4, 2.7, 1.5), (-7.4, length - 4.4, 2.7, 1.5),
    )
    for sy, slen, rt, rb in strands:
        sy_w = sy * width_k
        bx0 = hx - 6.6 + abs(sy_w) * 0.24
        bx1 = hx - 9.8 + abs(sy_w) * 0.32
        p0 = (bx0, sy_w, hz + 1.6)
        p1 = (bx1, sy_w * 1.15 + hair_sway * 0.45, hz - slen)
        if tip_ramp:
            mid = toward(p0, p1, 0.72)
            rm = rt * 0.28 + rb * 0.72
            out.append(cap(ramp, p0, mid, rt, rm))
            out.append(cap(tip_ramp, mid, p1, rm * 0.98, rb))
        else:
            out.append(cap(ramp, p0, p1, rt, rb))
    return out


def standard_head_base(hx, hz, hr):
    return [
        ell("skin", (hx, 0, hz), (hr * 0.96, hr * 1.04, hr * 0.98)),
        ell("skin", (hx + 1.0, 0, hz - 2.2), (hr * 0.86, hr * 0.94, hr * 0.68)),
    ]


# ══════════════════════════════════════════════════════════════════════════════
# CASE 1: 플럼 헤어 아카데미 소녀 (검정 레이스 머리띠 · 붉은 리본 · 갈색 책)
# ══════════════════════════════════════════════════════════════════════════════
def pose_case1(bob=0.0, lx=0.0, rx=0.0, ll=0.0, rl=0.0, lean=0.0, hair_sway=0.0, blink=False):
    b = bob
    hr = 8.4
    leg_h, torso_h = 16.5, 11.4
    hip_z = leg_h + b
    waist_z = hip_z + 3.2
    sh_z = hip_z + torso_h
    hz = sh_z + 1.1 + hr * 0.98
    stride = 3.8
    lxs, rxs = lx * stride, rx * stride
    out = []

    # 1. 다크 브라운-블랙 타이즈 + 브라운 로퍼
    for side, fx, lift in ((1, lxs, ll), (-1, rxs, rl)):
        y = side * 2.55
        hip = (lean, y, hip_z)
        knee = (lean + fx * 0.55 + 0.4, y * 0.95, 8.6 + lift * 0.65)
        ankle = (lean + fx, y * 0.92, 2.8 + lift)
        out += [
            cap("tights", hip, knee, 2.2, 1.7),
            cap("tights", knee, ankle, 1.7, 1.35),
            ell("shoe", (lean + fx + 1.4, y * 0.92, 1.5 + lift), (3.4, 2.0, 1.5)),
            sph("white", (lean + fx + 1.8, y * 0.92, 2.5 + lift), 0.55),
        ]

    # 2. 다크 네이비 아카데미 블레이저 + 흰 칼라·화이트 파이핑 + 선홍색 리본 + 체크 플리츠 스커트 + 검정 레이스 단
    out += [
        cap("skin", (lean + 0.3, 0, sh_z - 0.5), (lean + 0.5, 0, hz - hr * 0.68), 1.65, 1.5),
        cone("blazer", (lean + 0.2, 0, waist_z - 1.2), (lean + 0.2, 0, sh_z - 0.8), 4.7, 3.8),
        # 흰 세일러/칼라 + 앞쪽 화이트 파이핑 라인
        ell("white", (lean + 0.6, 0, sh_z - 0.9), (4.1, 4.4, 1.1)),
        cap("white", (lean + 4.3, 1.2, sh_z - 1.5), (lean + 4.8, 1.6, waist_z - 1.4), 0.48, 0.45),
        cap("white", (lean + 4.3, -1.2, sh_z - 1.5), (lean + 4.8, -1.6, waist_z - 1.4), 0.48, 0.45),
        ell("white", (lean + 0.2, 0, waist_z - 1.3), (5.0, 5.0, 0.55)),
        # 선명한 크림슨-마젠타 가슴 리본 (매듭 + 좌우 날개 + 리본끈)
        sph("ribbon", (lean + 4.3, 0, sh_z - 2.6), 1.1),
        cone("ribbon", (lean + 4.3, 0.5, sh_z - 2.6), (lean + 3.9, 3.1, sh_z - 2.3), 0.75, 1.45),
        cone("ribbon", (lean + 4.3, -0.5, sh_z - 2.6), (lean + 3.9, -3.1, sh_z - 2.3), 0.75, 1.45),
        cap("ribbon", (lean + 4.5, 0.7, sh_z - 3.3), (lean + 4.7, 1.5, sh_z - 6.0), 0.65, 0.45),
        cap("ribbon", (lean + 4.5, -0.7, sh_z - 3.3), (lean + 4.7, -1.5, sh_z - 6.0), 0.65, 0.45),
        # 다크 체크 플리츠 미니스커트 + 검정 레이스 밑단
        cone("skirt", (lean, 0, 11.4 + b), (lean, 0, hip_z + 1.0), 7.8, 4.8),
        ell("lace", (lean, 0, 10.8 + b), (8.2, 8.2, 1.05)),
    ]

    # 3. 양팔 — 왼팔은 자연스레 걷기 스윙, 오른팔(-Y)은 갈색 하드커버 책을 품에 안음!
    l_sh = (lean, 4.8, sh_z - 1.1)
    r_sh = (lean, -4.8, sh_z - 1.1)
    l_hand = (lean - lxs * 0.75 + 0.8, 6.8, sh_z - 7.8)
    r_hand = (lean + 4.2, -4.4, sh_z - 5.2)
    r_el = (lean + 1.0, -6.2, sh_z - 5.2)
    # 왼팔
    out += [
        cap("blazer", l_sh, toward(l_sh, l_hand, 0.85), 1.75, 1.55),
        sph("white", toward(l_sh, l_hand, 0.88), 1.45),
        sph("skin", l_hand, 1.35),
    ]
    # 오른팔 + 갈색 양장본 책 (크림색 책장 포함)
    out += [
        cap("blazer", r_sh, r_el, 1.75, 1.55),
        cap("blazer", r_el, toward(r_el, r_hand, 0.82), 1.55, 1.45),
        sph("white", toward(r_el, r_hand, 0.85), 1.35),
        sph("skin", r_hand, 1.3),
        # 품에 안은 갈색 책
        cap("book", (lean + 3.2, -5.8, sh_z - 7.2), (lean + 4.4, -4.6, sh_z - 1.8), 2.1, 2.0),
        cap("white", (lean + 3.8, -5.2, sh_z - 6.8), (lean + 4.8, -4.2, sh_z - 2.0), 1.2, 1.1),
    ]

    # 4. 두상 + 3d_flush 보라 눈 + 플럼 긴 생머리 + 검정 프릴 레이스 머리띠 & 양쪽 리본끈!
    hx = lean + 0.6
    out += standard_head_base(hx, hz, hr)
    out += flush_eyes(hx, hz, hr, blink=blink)
    out += [
        ell("hair", (hx - 1.2, 0, hz + 2.2), (hr * 1.06, hr * 1.12, hr * 1.00)),
        # 일자 풀뱅 앞머리 (눈 윗선을 깔끔하게 열어 3d_flush 눈이 선명히 보임!)
        ell("hair", (hx + 3.8, 0, hz + 6.4), (4.8, 7.6, 2.3)),
        cap("hair", (hx + 6.8, 0.0, hz + 6.2), (hx + 7.8, 0.2, hz + 3.0), 1.7, 0.8),
        cap("hair", (hx + 6.2, 3.4, hz + 6.0), (hx + 7.2, 4.0, hz + 2.8), 1.7, 0.85),
        cap("hair", (hx + 6.2, -3.4, hz + 6.0), (hx + 7.2, -4.0, hz + 2.8), 1.7, 0.85),
        # 얼굴 양옆으로 길게 떨어지는 사이드 헤어
        cap("hair", (hx + 2.4, 8.2, hz + 1.8), (hx + 3.0, 7.8 + hair_sway * 0.2, hz - 12.0), 2.2, 1.35),
        cap("hair", (hx + 2.4, -8.2, hz + 1.8), (hx + 3.0, -7.8 + hair_sway * 0.2, hz - 12.0), 2.2, 1.35),
    ]
    out += silky_back_hair(hx, hz, hair_sway, length=24.0, ramp="hair")

    # 검정 프릴 레이스 머리띠 (머리 위 아치 + 7개 프릴 물결 + 양옆 리본 + 흩날리는 리본끈 2가닥)
    for deg in (-78, -52, -26, 0, 26, 52, 78):
        rad = math.radians(deg)
        py = (hr * 1.13) * math.sin(rad)
        pz = hz + 2.4 + (hr * 1.04) * math.cos(rad)
        out.append(sph("lace", (hx + 0.6, py, pz), 1.55))
    for s in (1, -1):
        out += [
            ell("lace", (hx + 0.2, s * 9.4, hz + 1.0), (1.3, 1.4, 1.8)),
            cap("lace", (hx - 0.2, s * 9.6, hz + 0.4),
                (hx - 2.6, s * (12.0 + abs(hair_sway) * 0.35), hz - 11.8), 0.9, 0.55),
        ]
    return out


# ══════════════════════════════════════════════════════════════════════════════
# CASE 2: 아이스블루·라벤더 마녀 궁수 (흰색 물결 모자 · 하늘색 케이프 · 은백색 활)
# ══════════════════════════════════════════════════════════════════════════════
def pose_case2(bob=0.0, lx=0.0, rx=0.0, ll=0.0, rl=0.0, lean=0.0, hair_sway=0.0, blink=False):
    b = bob
    hr = 8.4
    leg_h, torso_h = 16.5, 11.4
    hip_z = leg_h + b
    waist_z = hip_z + 3.2
    sh_z = hip_z + torso_h
    hz = sh_z + 1.1 + hr * 0.98
    stride = 3.8
    lxs, rxs = lx * stride, rx * stride
    out = []

    # 1. 높은 슬릿 사이로 드러나는 맨다리 + 화이트/하늘 롱부츠
    for side, fx, lift in ((1, lxs, ll), (-1, rxs, rl)):
        y = side * 2.55
        hip = (lean, y, hip_z)
        knee = (lean + fx * 0.55 + 0.4, y * 0.95, 8.6 + lift * 0.65)
        ankle = (lean + fx, y * 0.92, 2.8 + lift)
        out += [
            cap("skin", hip, knee, 2.2, 1.75),
            cap("white", knee, ankle, 1.85, 1.55),
            ell("cape", (lean + fx * 0.55 + 0.4, y * 0.95, 8.4 + lift * 0.65), (2.1, 2.0, 0.85)),
            ell("white", (lean + fx + 1.4, y * 0.92, 1.5 + lift), (3.4, 2.0, 1.5)),
        ]

    # 2. 화이트 피팅 롱 로브 드레스 (앞트임 슬릿!) + 하늘색 케이프 망토 + 금빛 꽃 자수
    out += [
        cap("skin", (lean + 0.3, 0, sh_z - 0.5), (lean + 0.5, 0, hz - hr * 0.68), 1.65, 1.5),
        cone("white", (lean + 0.2, 0, waist_z - 1.2), (lean + 0.2, 0, sh_z - 0.8), 4.6, 3.7),
        # 좌우로 갈라진 앞트임 화이트 롱 드레스 치맛자락 (정면 중앙 슬릿으로 맨다리 살짝 노출!)
        cap("white", (lean + 0.5, 3.2, hip_z + 0.8), (lean + 1.6, 5.4, 5.2 + b), 3.4, 3.8),
        cap("white", (lean + 0.5, -3.2, hip_z + 0.8), (lean + 1.6, -5.4, 5.2 + b), 3.4, 3.8),
        cap("white", (lean - 2.2, 0.0, hip_z + 0.6), (lean - 5.2, hair_sway * 0.3, 4.6 + b), 4.2, 4.8),
        # 하늘색 케이프 칼라 + 목 리본 + 등 뒤로 흐르는 파스텔 블루 망토 + 금꽃 포인트
        ell("cape", (lean + 0.2, 0, sh_z - 1.0), (5.0, 5.8, 1.7)),
        sph("cape", (lean + 4.3, 0, sh_z - 2.0), 1.0),
        ell("cape", (lean + 4.3, 1.6, sh_z - 2.1), (0.8, 1.4, 0.9)),
        ell("cape", (lean + 4.3, -1.6, sh_z - 2.1), (0.8, 1.4, 0.9)),
    ]
    for ang_deg, rt, rb in ((0, 2.3, 3.6), (32, 2.1, 3.2), (-32, 2.1, 3.2), (58, 1.8, 2.7), (-58, 1.8, 2.7)):
        rad = math.radians(ang_deg)
        tx = lean - 2.8 * math.cos(rad)
        ty = 4.6 * math.sin(rad)
        bx = lean - 8.2 * math.cos(rad)
        by = 10.6 * math.sin(rad) + hair_sway * 0.4
        out.append(cap("cape", (tx, ty, sh_z - 1.2), (bx, by, 6.8 + b), rt, rb))
    # 등 뒤 대각선 화살통 스트랩 + 금빛 꽃 자수 포인트
    out += [
        cap("dark", (lean - 2.6, 3.8, sh_z - 1.2), (lean - 4.4, -3.6, hip_z - 1.0), 0.75, 0.7),
        sph("gold", (lean + 3.2, 2.2, sh_z - 4.0), 0.75),
        sph("gold", (lean - 5.6, 5.8, 8.8 + b), 0.85),
    ]

    # 3. 양팔 (연보라빛 퍼프+화이트 커프스 소매) + 오른손(-Y) 은백색 리커브 활!
    l_sh = (lean, 4.8, sh_z - 1.1)
    r_sh = (lean, -4.8, sh_z - 1.1)
    l_hand = (lean - lxs * 0.7 + 1.0, 6.8, sh_z - 7.4)
    r_hand = (lean + 3.6 - rxs * 0.45, -7.2, sh_z - 6.2)
    for sh, hand in ((l_sh, l_hand), (r_sh, r_hand)):
        el = toward(sh, hand, 0.48)
        out += [
            cap("lilac", sh, el, 1.9, 2.2),
            sph("white", el, 2.15),
            cap("white", el, toward(sh, hand, 0.86), 1.65, 1.5),
            sph("skin", hand, 1.35),
        ]
    # 은백색 리커브 활 (오른손 -Y, 시위 포함)
    bh = r_hand
    b_top = (bh[0] + 4.8, bh[1] - 2.6, bh[2] + 10.2)
    b_bot = (bh[0] + 2.4, bh[1] - 1.6, bh[2] - 8.6)
    b_mid_t = (bh[0] + 4.6, bh[1] - 2.2, bh[2] + 5.2)
    b_mid_b = (bh[0] + 3.4, bh[1] - 1.8, bh[2] - 4.4)
    out += [
        cap("bow", bh, b_mid_t, 0.9, 0.85),
        cap("bow", b_mid_t, b_top, 0.85, 0.55),
        cap("bow", bh, b_mid_b, 0.9, 0.85),
        cap("bow", b_mid_b, b_bot, 0.85, 0.55),
        cap("dark", b_top, b_bot, 0.35, 0.35),
    ]

    # 4. 두상 + 선명한 하늘색 3d_flush 눈 + 연보라 긴 생머리 + 흰색 물결 마녀모자 & 초승달 참!
    hx = lean + 0.6
    out += standard_head_base(hx, hz, hr)
    out += flush_eyes(hx, hz, hr, blink=blink)
    out += [
        ell("hair", (hx - 1.2, 0, hz + 2.0), (hr * 1.06, hr * 1.12, hr * 0.98)),
        # 일자 연보라 앞머리
        ell("hair", (hx + 3.8, 0, hz + 6.2), (4.6, 7.6, 2.1)),
        cap("hair", (hx + 6.8, 0.0, hz + 6.0), (hx + 7.8, 0.2, hz + 3.2), 1.6, 0.75),
        cap("hair", (hx + 6.2, 3.6, hz + 5.8), (hx + 7.2, 4.2, hz + 3.0), 1.6, 0.8),
        cap("hair", (hx + 6.2, -3.6, hz + 5.8), (hx + 7.2, -4.2, hz + 3.0), 1.6, 0.8),
        # 양볼 옆머리 + 왼쪽(+Y) 화이트 리본 머리장식
        cap("hair", (hx + 2.2, 8.2, hz + 1.6), (hx + 2.8, 8.0, hz - 9.0), 2.1, 1.25),
        cap("hair", (hx + 2.2, -8.2, hz + 1.6), (hx + 2.8, -8.0, hz - 9.0), 2.1, 1.25),
        ell("white", (hx + 1.2, 8.8, hz + 3.2), (1.3, 1.5, 1.1)),
    ]
    out += silky_back_hair(hx, hz, hair_sway, length=24.5, ramp="hair")

    # 뒤로 12도 젖혀진 흰색 물결 마녀모자 (연보라 안감 + 하늘색 띠 + 얇은 검정 끈 + 끝의 초승달 골드 참!)
    tilt = math.radians(12)
    u = (-math.sin(tilt), 0.0, math.cos(tilt))
    hat_c = (hx - 1.4, 0.0, hz + 8.0)
    hs = 1.02
    out += [
        cone("hat_under", add_vec(hat_c, u, -1.1), add_vec(hat_c, u, -0.1), 16.2 * hs, 16.5 * hs),
        cone("white", add_vec(hat_c, u, -0.1), add_vec(hat_c, u, 1.2), 16.8 * hs, 16.4 * hs),
        cone("white", add_vec(hat_c, u, 1.0), add_vec(hat_c, u, 11.4 * hs), 8.6 * hs, 3.7 * hs),
        cap("white", add_vec(hat_c, u, 11.0 * hs),
            add_vec(add_vec(hat_c, u, 14.2 * hs), (-4.6 * hs, 4.4 * hs, -0.6)), 3.5 * hs, 0.9 * hs),
        cone("cape", add_vec(hat_c, u, 1.8 * hs), add_vec(hat_c, u, 3.6 * hs), 8.5 * hs, 7.8 * hs),
        cone("dark", add_vec(hat_c, u, 5.2 * hs), add_vec(hat_c, u, 5.8 * hs), 6.8 * hs, 6.5 * hs),
    ]
    tip = add_vec(add_vec(hat_c, u, 14.2 * hs), (-4.6 * hs, 4.4 * hs, -0.6))
    out += [
        cap("dark", (tip[0], tip[1], tip[2] - 0.3), (tip[0] - 0.2, tip[1] + 0.6, tip[2] - 4.0), 0.4),
        ell("gold", (tip[0] - 0.2, tip[1] + 0.6, tip[2] - 5.2), (1.5, 1.9, 1.9)),
    ]
    return out


# ══════════════════════════════════════════════════════════════════════════════
# CASE 3: 은발-핑크 그라데이션 고스 소녀 (보라 리본 · 노란 눈 · 무릎 반창고)
# ══════════════════════════════════════════════════════════════════════════════
def pose_case3(bob=0.0, lx=0.0, rx=0.0, ll=0.0, rl=0.0, lean=0.0, hair_sway=0.0, blink=False):
    b = bob
    hr = 8.4
    leg_h, torso_h = 16.5, 11.2
    hip_z = leg_h + b
    waist_z = hip_z + 3.2
    sh_z = hip_z + torso_h
    hz = sh_z + 1.1 + hr * 0.98
    stride = 3.8
    lxs, rxs = lx * stride, rx * stride
    out = []

    # 1. 뽀얀 맨다리 + 왼쪽 무릎(+Y) 시그니처 베이지 반창고 + 흰 발목 양말 + 검정 메리제인 슈즈
    for side, fx, lift in ((1, lxs, ll), (-1, rxs, rl)):
        y = side * 2.55
        hip = (lean, y, hip_z)
        knee = (lean + fx * 0.55 + 0.4, y * 0.95, 8.6 + lift * 0.65)
        ankle = (lean + fx, y * 0.92, 3.0 + lift)
        out += [
            cap("skin", hip, knee, 2.2, 1.75),
            cap("skin", knee, ankle, 1.75, 1.4),
            cap("white", (lean + fx * 0.85, y * 0.93, 4.6 + lift), ankle, 1.55, 1.45),
            ell("dark", (lean + fx + 1.4, y * 0.92, 1.5 + lift), (3.4, 2.0, 1.5)),
        ]
        if side == 1:
            # 왼쪽 무릎 베이지 반창고!
            out.append(ell("bandage", (knee[0] + 1.6, knee[1] + 0.2, knee[2] - 0.3), (0.65, 1.45, 0.72)))

    # 2. 오프숄더 다크 바이올렛-그레이 튜닉 + 흰 셔츠 앞트임 & 금 마름모 단추 + 큰 보라 리본 + 풍성한 검정 프릴 스커트!
    out += [
        cap("skin", (lean + 0.3, 0, sh_z - 0.5), (lean + 0.5, 0, hz - hr * 0.68), 1.65, 1.5),
        # 흰 셔츠 속옷 + 오프숄더 맨어깨 노출!
        cone("white", (lean + 0.5, 0, waist_z - 2.4), (lean + 0.4, 0, sh_z - 0.6), 4.6, 3.6),
        sph("skin", (lean + 0.2, 4.6, sh_z - 1.2), 1.75),
        sph("skin", (lean + 0.2, -4.6, sh_z - 1.2), 1.75),
        # 튜닉 상의 좌우 몸판 (가운데 흰 셔츠 마름모가 드러나게 좌우로 감쌈!)
        cap("tunic", (lean - 0.4, 2.7, sh_z - 2.6), (lean - 0.2, 3.8, hip_z - 1.8), 2.5, 3.2),
        cap("tunic", (lean - 0.4, -2.7, sh_z - 2.6), (lean - 0.2, -3.8, hip_z - 1.8), 2.5, 3.2),
        cap("tunic", (lean - 2.2, 0.0, sh_z - 2.2), (lean - 3.0, 0.0, hip_z - 2.0), 3.4, 4.4),
        # 오프숄더 검정 테두리 + 금 마름모 단추 3개
        ell("dark", (lean + 0.2, 0, sh_z - 2.3), (4.5, 5.2, 0.65)),
        sph("gold", (lean + 4.4, 0, sh_z - 4.8), 0.72),
        sph("gold", (lean + 4.7, 0, waist_z + 0.4), 0.72),
        sph("gold", (lean + 4.8, 0, hip_z - 0.4), 0.72),
        # 큰 진보라 목 리본 (매듭 + 좌우 큰 날개 + 긴 보라 리본끈 2가닥!)
        sph("purple", (lean + 4.2, 0, sh_z - 2.4), 1.2),
        cone("purple", (lean + 4.2, 0.5, sh_z - 2.4), (lean + 3.8, 3.6, sh_z - 2.1), 0.85, 1.65),
        cone("purple", (lean + 4.2, -0.5, sh_z - 2.4), (lean + 3.8, -3.6, sh_z - 2.1), 0.85, 1.65),
        cap("purple", (lean + 4.4, 0.8, sh_z - 3.2), (lean + 4.7, 2.0, sh_z - 7.4), 0.75, 0.55),
        cap("purple", (lean + 4.4, -0.8, sh_z - 3.2), (lean + 4.7, -2.0, sh_z - 7.4), 0.75, 0.55),
        # 풍성한 2단 검정 프릴 스커트!
        cone("dark", (lean, 0, 11.2 + b), (lean, 0, hip_z + 0.4), 9.0, 5.2),
        ell("dark", (lean, 0, 10.6 + b), (9.5, 9.5, 1.35)),
    ]

    # 3. 양팔 — 살짝 길고 헐렁한 다크 튜닉 소매 + 검정 넓은 접힌 커프스 + 흰 장갑/손
    l_sh = (lean, 5.0, sh_z - 2.2)
    r_sh = (lean, -5.0, sh_z - 2.2)
    l_hand = (lean - lxs * 0.75 + 0.8, 7.6, sh_z - 8.2)
    r_hand = (lean - rxs * 0.75 + 0.8, -7.6, sh_z - 8.2)
    for sh, hand in ((l_sh, l_hand), (r_sh, r_hand)):
        cuff = toward(sh, hand, 0.74)
        out += [
            cap("tunic", sh, cuff, 1.9, 2.3),
            sph("dark", toward(sh, hand, 0.84), 2.35),
            sph("white", hand, 1.3),
        ]

    # 4. 두상 + 선명한 노란색 3d_flush 눈(어두운 윗속눈썹 라인 포함!) + 은발-핑크 투톤 헤어 + 왼쪽 보라 리본 & 크림 핀!
    hx = lean + 0.6
    out += standard_head_base(hx, hz, hr)
    out += flush_eyes(hx, hz, hr, blink=blink, lash_ramp="dark", z_off=-0.10)
    out += [
        ell("hair", (hx - 1.2, 0, hz + 2.4), (hr * 1.08, hr * 1.14, hr * 1.02)),
        # 정수리 아호게(삐침머리)
        cap("hair", (hx + 0.4, 0, hz + hr + 1.8), (hx - 1.2, -2.0, hz + hr + 4.4), 0.75, 0.35),
        # 부드럽게 갈라지는 풍성한 은발 앞머리 + 왼쪽 크림색 헤어핀
        cap("hair", (hx + 4.8, 0.0, hz + 7.2), (hx + 8.0, 0.4, hz + 2.2), 2.1, 0.75),
        cap("hair", (hx + 4.4, 3.6, hz + 7.0), (hx + 7.4, 4.4, hz + 2.8), 2.0, 0.8),
        cap("hair", (hx + 4.4, -3.6, hz + 7.0), (hx + 7.4, -4.4, hz + 2.8), 2.0, 0.8),
        ell("bandage", (hx + 6.4, 4.6, hz + 4.8), (0.65, 1.5, 0.55)),
        # 양옆 볼 감싸는 은발 + 앞쪽 2가닥 얇은 머리(금 머리끈 + 로즈핑크 끝!)
        cap("hair", (hx + 2.4, 8.4, hz + 2.0), (hx + 3.6, 5.2, hz - 7.4), 1.8, 1.0),
        sph("gold", (hx + 3.6, 5.2, hz - 7.4), 0.75),
        cap("hair_tip", (hx + 3.6, 5.2, hz - 7.6), (hx + 3.8, 4.8, hz - 12.2), 1.0, 0.7),
        cap("hair", (hx + 2.4, -8.4, hz + 2.0), (hx + 3.6, -5.2, hz - 7.4), 1.8, 1.0),
        sph("gold", (hx + 3.6, -5.2, hz - 7.4), 0.75),
        cap("hair_tip", (hx + 3.6, -5.2, hz - 7.6), (hx + 3.8, -4.8, hz - 12.2), 1.0, 0.7),
        # 왼쪽(+Y) 시그니처 보라 헤어 리본 + 흩날리는 리본끈
        sph("purple", (hx + 0.4, 7.4, hz + 7.2), 1.35),
        ell("purple", (hx + 0.4, 9.2, hz + 8.0), (1.3, 2.0, 1.6)),
        ell("purple", (hx + 0.4, 6.2, hz + 8.6), (1.2, 1.8, 1.5)),
        cap("purple", (hx - 0.4, 8.6, hz + 6.6), (hx - 2.6, 11.4 + hair_sway * 0.3, hz + 1.2), 0.9, 0.5),
    ]
    # 7가닥 은발→로즈핑크 그라데이션 뒷머리!
    out += silky_back_hair(hx, hz, hair_sway, length=22.5, ramp="hair", tip_ramp="hair_tip")
    return out


# ══════════════════════════════════════════════════════════════════════════════
# CASE 4: 흑적 스트릿 펑크 후드 소녀 (후드+토끼인형 · 빨간 브릿지 · 언밸런스 망사스타킹)
# ══════════════════════════════════════════════════════════════════════════════
def pose_case4(bob=0.0, lx=0.0, rx=0.0, ll=0.0, rl=0.0, lean=0.0, hair_sway=0.0, blink=False):
    b = bob
    hr = 8.4
    leg_h, torso_h = 16.5, 11.2
    hip_z = leg_h + b
    waist_z = hip_z + 3.2
    sh_z = hip_z + torso_h
    hz = sh_z + 1.1 + hr * 0.98
    stride = 3.8
    lxs, rxs = lx * stride, rx * stride
    out = []

    # 1. 언밸런스 다리: 오른다리(-Y) 다크 망사 스타킹 vs 왼다리(+Y) 맨다리 + 하트 가터 + 발목 스트랩 + 통굽 플랫폼 슈즈!
    for side, fx, lift in ((1, lxs, ll), (-1, rxs, rl)):
        y = side * 2.55
        hip = (lean, y, hip_z)
        knee = (lean + fx * 0.55 + 0.4, y * 0.95, 8.6 + lift * 0.65)
        ankle = (lean + fx, y * 0.92, 3.0 + lift)
        if side == -1:
            # 오른다리(-Y): 상단 검정 밴드 + 망사 스타킹 톤
            out += [
                cap("skin", hip, toward(hip, knee, 0.30), 2.2, 2.05),
                ell("dark", toward(hip, knee, 0.30), (2.25, 2.25, 0.75)),
                cap("mesh", toward(hip, knee, 0.30), knee, 2.0, 1.75),
                cap("mesh", knee, ankle, 1.75, 1.4),
            ]
        else:
            # 왼다리(+Y): 뽀얀 맨다리 + 허벅지 가터+핑크 하트 버클 + 발목 검정 스트랩
            out += [
                cap("skin", hip, knee, 2.2, 1.75),
                cap("skin", knee, ankle, 1.75, 1.4),
                ell("dark", toward(hip, knee, 0.28), (2.25, 2.25, 0.62)),
                sph("pink", (lean + fx * 0.16 + 2.2, y * 0.98, toward(hip, knee, 0.28)[2]), 0.72),
                ell("dark", (lean + fx * 0.92, y * 0.93, 4.2 + lift), (1.65, 1.65, 0.55)),
            ]
        # 통굽 블랙 플랫폼 메리제인 슈즈 + 연핑크/실버 사각 버클
        out += [
            ell("dark", (lean + fx + 1.4, y * 0.92, 1.6 + lift), (3.6, 2.15, 1.75)),
            sph("pink", (lean + fx + 2.3, y * 0.92, 2.8 + lift), 0.72),
        ]

    # 2. 크롭 홀터탑 + 맨허리 노출 + 흰 끈 레이스업 블랙 미니스커트 + 오버사이즈 오픈 블랙 집업 후드 재킷!
    out += [
        cap("skin", (lean + 0.3, 0, sh_z - 0.5), (lean + 0.5, 0, hz - hr * 0.68), 1.65, 1.5),
        # 맨 쇄골·복부 피부 + 블랙 크롭 탱크탑 + 목 X자 스트랩 + 초커
        cone("skin", (lean + 0.3, 0, waist_z - 1.2), (lean + 0.3, 0, sh_z - 0.6), 4.2, 3.4),
        ell("dark", (lean + 0.5, 0, sh_z - 0.5), (2.2, 2.2, 0.6)),
        ell("dark", (lean + 0.6, 0, sh_z - 4.4), (4.2, 4.1, 1.85)),
        cap("dark", (lean + 3.4, -1.6, sh_z - 0.9), (lean + 4.1, 1.8, sh_z - 3.6), 0.42, 0.42),
        cap("dark", (lean + 3.4, 1.6, sh_z - 0.9), (lean + 4.1, -1.8, sh_z - 3.6), 0.42, 0.42),
        # 블랙 레이스업 미니스커트 + 오른쪽 앞(-Y) 화이트 X자 레이스업 디테일
        cone("dark", (lean, 0, 12.2 + b), (lean, 0, hip_z + 0.8), 6.2, 4.5),
        cap("white", (lean + 4.6, -2.0, hip_z + 0.2), (lean + 5.8, -2.3, 12.6 + b), 0.55, 0.55),
    ]
    # 오버사이즈 오픈 블랙 집업 후드 재킷 (어깨에서 넉넉히 퍼지며 흰 지퍼 파이핑!)
    for ang_deg, rt, rb in ((0, 2.4, 3.6), (34, 2.2, 3.4), (-34, 2.2, 3.4), (62, 2.0, 3.2), (-62, 2.0, 3.2)):
        rad = math.radians(ang_deg)
        tx = lean - 2.6 * math.cos(rad)
        ty = 5.0 * math.sin(rad)
        bx = lean - 6.8 * math.cos(rad)
        by = 9.4 * math.sin(rad)
        out.append(cap("hood", (tx, ty, sh_z - 1.2), (bx, by, 10.2 + b), rt, rb))
    # 앞쪽 열린 재킷 화이트 지퍼 파이핑 2줄
    out += [
        cap("white", (lean + 2.4, 4.4, sh_z - 2.0), (lean + 1.8, 6.4, 10.6 + b), 0.5, 0.5),
        cap("white", (lean + 2.4, -4.4, sh_z - 2.0), (lean + 1.8, -6.4, 10.6 + b), 0.5, 0.5),
    ]

    # 3. 넉넉한 블랙 후드 소매 + 양손 (걸을 때 스윙)
    l_sh = (lean, 5.2, sh_z - 1.4)
    r_sh = (lean, -5.2, sh_z - 1.4)
    l_hand = (lean - lxs * 0.7 + 0.4, 7.6, sh_z - 7.6)
    r_hand = (lean - rxs * 0.7 + 0.4, -7.6, sh_z - 7.6)
    for sh, hand in ((l_sh, l_hand), (r_sh, r_hand)):
        out += [
            cap("hood", sh, toward(sh, hand, 0.85), 2.1, 2.4),
            sph("skin", hand, 1.3),
        ]

    # 4. 두상 + 루비 레드 3d_flush 눈 + 흑적 투톤 헤어 + 오버사이즈 블랙 후드 & 빨간 X 패치 + 검정 토끼 인형!
    hx = lean + 0.6
    out += standard_head_base(hx, hz, hr)
    out += flush_eyes(hx, hz, hr, blink=blink)
    out += [
        # 검정 겉머리 + 안쪽·앞머리 크림슨 레드 브릿지 포인트! (눈 윗선을 가리지 않게 앞머리 높이 정리)
        ell("dark", (hx - 0.8, 0, hz + 2.4), (hr * 1.04, hr * 1.09, hr * 0.98)),
        cap("dark", (hx + 5.2, -1.8, hz + 7.4), (hx + 7.8, -2.0, hz + 3.4), 1.85, 0.75),
        cap("red", (hx + 5.4, 1.2, hz + 7.4), (hx + 8.0, 1.0, hz + 3.3), 1.85, 0.7),
        cap("dark", (hx + 4.8, 4.4, hz + 6.8), (hx + 7.2, 5.2, hz + 3.4), 1.75, 0.75),
        cap("red", (hx + 4.8, -4.4, hz + 6.8), (hx + 7.2, -5.2, hz + 3.4), 1.75, 0.75),
        # 길게 흩날리는 흑적 투톤 옆머리!
        cap("red", (hx + 2.6, 8.2, hz + 1.8), (hx + 3.4, 8.6 + hair_sway * 0.25, hz - 11.4), 2.0, 1.15),
        cap("dark", (hx + 1.8, 8.8, hz + 2.2), (hx + 2.2, 9.6 + hair_sway * 0.25, hz - 12.2), 1.7, 0.95),
        cap("red", (hx + 2.6, -8.2, hz + 1.8), (hx + 3.4, -8.6 + hair_sway * 0.25, hz - 11.4), 2.0, 1.15),
        cap("dark", (hx + 1.8, -8.8, hz + 2.2), (hx + 2.2, -9.6 + hair_sway * 0.25, hz - 12.2), 1.7, 0.95),
    ]
    # 뒷머리: 검정 겉머리 아래로 진홍색 이너헤어 끝자락이 자연스럽게 물들어 흐름!
    out += silky_back_hair(hx, hz, hair_sway, length=21.5, ramp="dark", tip_ramp="red")

    # 오버사이즈 블랙 후드 (뒤·위·양옆을 감싸는 큰 후드 + 오른쪽 -Y 크림슨 X 패치 + 왼쪽 위 +Y 검정 토끼 인형!)
    out += [
        ell("hood", (hx - 2.0, 0, hz + 2.6), (hr * 1.24, hr * 1.32, hr * 1.24)),
        # 후드 오른쪽(-Y) 크림슨 X 마크
        cap("red", (hx + 0.8, -8.8, hz + 9.2), (hx + 4.4, -6.2, hz + 11.4), 0.72, 0.72),
        cap("red", (hx + 4.4, -8.6, hz + 9.2), (hx + 0.8, -6.4, hz + 11.4), 0.72, 0.72),
        # 후드 왼쪽 위(+Y) 시그니처 검정 토끼 인형 (머리 + 쫑긋 2귀 + 흰 X 표정!)
        sph("dark", (hx + 3.2, 7.6, hz + 9.8), 2.35),
        cap("dark", (hx + 2.6, 7.8, hz + 11.4), (hx + 1.8, 9.2, hz + 16.0), 0.95, 0.55),
        cap("dark", (hx + 2.8, 9.0, hz + 10.6), (hx + 2.6, 12.8, hz + 12.2), 0.9, 0.5),
        sph("white", (hx + 5.2, 7.8, hz + 9.8), 0.62),
    ]
    return out


# ══════════════════════════════════════════════════════════════════════════════
# CASE 5: 아이스블루 사이드번 아카데미 소녀 (흰금 더블재킷 · 보라-흰 비대칭 치마 · 니삭스)
# ══════════════════════════════════════════════════════════════════════════════
def pose_case5(bob=0.0, lx=0.0, rx=0.0, ll=0.0, rl=0.0, lean=0.0, hair_sway=0.0, blink=False):
    b = bob
    hr = 8.4
    leg_h, torso_h = 16.5, 11.4
    hip_z = leg_h + b
    waist_z = hip_z + 3.2
    sh_z = hip_z + torso_h
    hz = sh_z + 1.1 + hr * 0.98
    stride = 3.8
    lxs, rxs = lx * stride, rx * stride
    out = []

    # 1. 맨 허벅지 노출 + 다크 차콜-네이비 니삭스 + 왼쪽(+Y) 핑크 리본 가터 끈 + 브라운 로퍼!
    for side, fx, lift in ((1, lxs, ll), (-1, rxs, rl)):
        y = side * 2.55
        hip = (lean, y, hip_z)
        knee = (lean + fx * 0.55 + 0.4, y * 0.95, 8.6 + lift * 0.65)
        ankle = (lean + fx, y * 0.92, 2.8 + lift)
        sock_top = toward(hip, knee, 0.36)
        out += [
            cap("skin", hip, sock_top, 2.2, 2.02),
            cap("tights", sock_top, knee, 2.02, 1.7),
            cap("tights", knee, ankle, 1.7, 1.38),
            ell("shoe", (lean + fx + 1.4, y * 0.92, 1.5 + lift), (3.4, 2.0, 1.5)),
        ]
        if side == 1:
            # 왼쪽 니삭스 위 핑크 리본 띠 + 옆으로 흩날리는 핑크 리본끈
            out += [
                ell("pink", sock_top, (2.18, 2.18, 0.52)),
                cap("pink", (sock_top[0], sock_top[1] + 2.0, sock_top[2]),
                    (sock_top[0] - 0.6, sock_top[1] + 4.4, sock_top[2] - 4.2), 0.45, 0.35),
            ]

    # 2. 흰색 금장 더블 재킷 + 남보라 목 리본·아이스 보석 브로치 + 비대칭 보라/흰/인디고 플리츠 스커트!
    out += [
        cap("skin", (lean + 0.3, 0, sh_z - 0.5), (lean + 0.5, 0, hz - hr * 0.68), 1.65, 1.5),
        cone("white", (lean + 0.2, 0, waist_z - 1.4), (lean + 0.2, 0, sh_z - 0.8), 4.6, 3.8),
        # 금빛 트리밍 파이핑 (재킷 밑단 & 앞 여밈) + 은은한 단추
        ell("gold", (lean + 0.2, 0, waist_z - 1.5), (4.9, 4.9, 0.55)),
        cap("gold", (lean + 4.2, 0.5, sh_z - 2.6), (lean + 4.6, 0.5, waist_z - 1.4), 0.42, 0.42),
        # 다크 인디고 칼라 리본 + 두 가닥 긴 타이 + 중앙 크리스탈 브로치!
        ell("indigo", (lean + 0.6, 0, sh_z - 0.9), (3.6, 3.8, 0.95)),
        sph("indigo", (lean + 4.1, 0, sh_z - 1.6), 1.05),
        sph("gem", (lean + 4.8, 0, sh_z - 1.5), 0.85),
        cap("indigo", (lean + 4.3, 0.8, sh_z - 2.2), (lean + 4.6, 1.7, sh_z - 6.0), 0.6, 0.45),
        cap("indigo", (lean + 4.3, -0.8, sh_z - 2.2), (lean + 4.6, -1.7, sh_z - 6.0), 0.6, 0.45),
        # 비대칭 레이어드 스커트: 흰색 기본 플리츠 + 금띠 + 흰 레이스 단 + 오른쪽(-Y) 페리윙클 겹치마 + 왼쪽(+Y) 인디고 패널!
        cone("white", (lean, 0, 11.4 + b), (lean, 0, hip_z + 1.0), 8.2, 4.8),
        ell("gold", (lean, 0, 11.5 + b), (8.4, 8.4, 0.55)),
        ell("white", (lean, 0, 10.6 + b), (8.6, 8.6, 0.9)),
        # 오른쪽(-Y) 페리윙클-라벤더 상단 겹치마 (플리츠 라인에 매끈하게 밀착!)
        cap("peri", (lean + 1.2, -2.4, hip_z + 0.5), (lean + 2.8, -4.8, 12.6 + b), 2.6, 3.0),
        cap("peri", (lean - 1.4, -2.8, hip_z + 0.5), (lean - 3.2, -5.4, 12.4 + b), 2.6, 3.0),
        # 왼쪽(+Y) 딥 인디고 포인트 패널
        cap("indigo", (lean + 0.6, 3.0, hip_z + 0.5), (lean + 2.0, 5.4, 12.0 + b), 2.1, 2.5),
        # 뒤로 흩날리는 연보라-화이트 허리 리본끈 2가닥
        cap("peri", (lean - 4.2, 2.4, hip_z), (lean - 6.4, 5.2 + hair_sway * 0.35, 8.2 + b), 0.95, 0.65),
        cap("peri", (lean - 4.2, -2.4, hip_z), (lean - 6.4, -5.2 + hair_sway * 0.35, 8.2 + b), 0.95, 0.65),
    ]

    # 3. 양팔 — 화이트 퍼프 반팔 + 페리윙클 암밴드 링 + 슬림 흰 긴팔 소매!
    l_sh = (lean, 4.9, sh_z - 1.1)
    r_sh = (lean, -4.9, sh_z - 1.1)
    l_hand = (lean - lxs * 0.75 + 0.8, 7.0, sh_z - 7.8)
    r_hand = (lean - rxs * 0.75 + 0.8, -7.0, sh_z - 7.8)
    for sh, hand in ((l_sh, l_hand), (r_sh, r_hand)):
        mid = toward(sh, hand, 0.38)
        out += [
            sph("white", toward(sh, hand, 0.16), 2.3),
            sph("peri", mid, 1.75),
            cap("white", mid, toward(sh, hand, 0.88), 1.45, 1.25),
            sph("skin", hand, 1.3),
        ]

    # 4. 두상 + 부드러운 라벤더-브라운 3d_flush 눈 + 아이스블루 롱 웨이브 헤어 + 오른쪽(-Y) 사이드번 & 핑크·골드 리본!
    hx = lean + 0.6
    out += standard_head_base(hx, hz, hr)
    out += flush_eyes(hx, hz, hr, blink=blink)
    out += [
        ell("hair", (hx - 1.2, 0, hz + 2.2), (hr * 1.07, hr * 1.13, hr * 1.01)),
        # 여리여리하게 갈라진 아이스블루 앞머리 + 오른쪽(-Y) 흰색 헤어핀
        cap("hair", (hx + 5.0, 0.0, hz + 7.0), (hx + 8.0, 0.3, hz + 2.6), 1.9, 0.75),
        cap("hair", (hx + 4.6, 3.6, hz + 6.8), (hx + 7.4, 4.4, hz + 2.8), 1.9, 0.8),
        cap("hair", (hx + 4.6, -3.6, hz + 6.8), (hx + 7.4, -4.4, hz + 2.8), 1.9, 0.8),
        ell("white", (hx + 6.0, -4.8, hz + 5.2), (0.65, 1.5, 0.55)),
        # 양볼 옆머리
        cap("hair", (hx + 2.2, 8.2, hz + 1.8), (hx + 2.8, 8.2 + hair_sway * 0.2, hz - 10.6), 2.2, 1.3),
        cap("hair", (hx + 2.2, -8.2, hz + 1.8), (hx + 2.8, -8.2 + hair_sway * 0.2, hz - 10.6), 2.2, 1.3),
        # 오른쪽 위(-Y, 화면 왼쪽) 시그니처 사이드번 + 핑크·골드 리본 + 길게 흐르는 사이드 포니테일!
        sph("hair", (hx - 0.6, -8.2, hz + 7.2), 2.6),
        ell("pink", (hx + 0.2, -9.2, hz + 5.6), (1.1, 1.4, 1.2)),
        cap("gold", (hx - 0.2, -9.6, hz + 5.0), (hx - 0.8, -10.8, hz + 1.4), 0.6, 0.4),
        cap("hair", (hx - 1.4, -9.2, hz + 5.6),
            (hx - 3.6, -12.4 + hair_sway * 0.45, hz - 15.8), 2.5, 1.4),
    ]
    out += silky_back_hair(hx, hz, hair_sway, length=23.5, ramp="hair")
    return out


# ══════════════════════════════════════════════════════════════════════════════
# 5종 캐릭터 스펙 & 팔레트 (모두 3d_flush 순수 3D 밀착 눈 + Idle 4f / Walk 6f)
# ══════════════════════════════════════════════════════════════════════════════
CASES = {
    "iso_case1": dict(
        label="Case 1 — 플럼 헤어 아카데미 소녀",
        fn=pose_case1,
        ramps={
            "skin": ("#fae0cc", 0.06, 7),
            "hair": ("#764a64", 0.095, 9),
            "eye3d": ("#52407c", 0.11, 8),
            "white": ("#f4f2f8", 0.07, 6),
            "blazer": ("#3e4258", 0.09, 7),
            "skirt": ("#36384a", 0.085, 7),
            "lace": ("#262432", 0.075, 6),
            "ribbon": ("#d83a66", 0.10, 9),
            "tights": ("#463a40", 0.08, 6),
            "shoe": ("#544446", 0.085, 6),
            "book": ("#805640", 0.095, 8),
        },
    ),
    "iso_case2": dict(
        label="Case 2 — 아이스블루·라벤더 마녀 궁수",
        fn=pose_case2,
        ramps={
            "skin": ("#fbe0cc", 0.06, 7),
            "hair": ("#d2c2ea", 0.085, 8),
            "eye3d": ("#1e68c4", 0.11, 8),
            "white": ("#f2f4fc", 0.07, 6),
            "hat_under": ("#cbb8ec", 0.055, 7),
            "cape": ("#a6daf2", 0.085, 7),
            "lilac": ("#dcd4f0", 0.08, 7),
            "bow": ("#dce2f2", 0.085, 6),
            "gold": ("#f0bc56", 0.10, 9),
            "dark": ("#363042", 0.08, 6),
        },
    ),
    "iso_case3": dict(
        label="Case 3 — 은발-핑크 고스 소녀",
        fn=pose_case3,
        ramps={
            "skin": ("#fce4d4", 0.055, 6),
            "hair": ("#e6e2e8", 0.08, 7),
            "hair_tip": ("#e0a2b4", 0.085, 8),
            "eye3d": ("#e8c41c", 0.095, 8),
            "white": ("#f6f4fa", 0.07, 6),
            "tunic": ("#544c66", 0.09, 8),
            "purple": ("#6c3e86", 0.10, 9),
            "dark": ("#282430", 0.075, 6),
            "gold": ("#dcb838", 0.10, 8),
            "bandage": ("#dec090", 0.075, 6),
        },
    ),
    "iso_case4": dict(
        label="Case 4 — 흑적 스트릿 펑크 후드 소녀",
        fn=pose_case4,
        ramps={
            "skin": ("#fce2d6", 0.055, 6),
            "eye3d": ("#d82652", 0.11, 9),
            "white": ("#f4f2f8", 0.07, 6),
            "dark": ("#24202c", 0.075, 6),
            "hood": ("#302e3a", 0.085, 6),
            "red": ("#ce244a", 0.10, 9),
            "mesh": ("#5e4e58", 0.085, 6),
            "pink": ("#e6a6bc", 0.08, 7),
        },
    ),
    "iso_case5": dict(
        label="Case 5 — 아이스블루 사이드번 아카데미 소녀",
        fn=pose_case5,
        ramps={
            "skin": ("#fce2d2", 0.055, 6),
            "hair": ("#dce4f8", 0.08, 7),
            "eye3d": ("#6c5472", 0.11, 8),
            "white": ("#f4f4fa", 0.07, 6),
            "peri": ("#a8aad8", 0.09, 8),
            "indigo": ("#4e4480", 0.095, 8),
            "gold": ("#dab858", 0.10, 8),
            "pink": ("#f2a8b8", 0.08, 7),
            "gem": ("#b8d8ff", 0.07, 6),
            "tights": ("#3c3648", 0.08, 6),
            "shoe": ("#6e544c", 0.085, 7),
        },
    ),
}


def make_idle_walk_clips(pose_fn):
    """대기(Idle 4f) + 걷기(Walk 6f) — 부드러운 호흡·눈깜빡임·자연스러운 6프레임 보행 사이클."""
    idle = [
        pose_fn(bob=0.0, hair_sway=0.0, blink=False),
        pose_fn(bob=-0.45, hair_sway=1.1, blink=False),
        pose_fn(bob=-0.25, hair_sway=-0.8, blink=True),
        pose_fn(bob=0.25, hair_sway=-1.1, blink=False),
    ]
    walk = [
        pose_fn(bob=0.0, lx=1.0, rx=-1.0, ll=0.3, rl=0.0, lean=1.0, hair_sway=1.8),
        pose_fn(bob=0.95, lx=0.45, rx=-0.35, ll=0.0, rl=1.7, lean=1.35, hair_sway=2.8),
        pose_fn(bob=0.45, lx=-0.25, rx=0.35, ll=0.0, rl=2.3, lean=1.25, hair_sway=2.0),
        pose_fn(bob=0.0, lx=-1.0, rx=1.0, ll=0.0, rl=0.3, lean=1.0, hair_sway=-1.8),
        pose_fn(bob=0.95, lx=-0.35, rx=0.45, ll=1.7, rl=0.0, lean=1.35, hair_sway=-2.8),
        pose_fn(bob=0.45, lx=0.35, rx=-0.25, ll=2.3, rl=0.0, lean=1.25, hair_sway=-2.0),
    ]
    return [
        ("Idle", 220, "loop", idle),
        ("Walk", 110, "loop", walk),
    ]


def build_case(name, spec):
    clips = make_idle_walk_clips(spec["fn"])

    used = []
    for _, _, _, poses in clips:
        for prims in poses:
            for line in prims:
                r = line.split()[1]
                if r not in used:
                    used.append(r)

    keys = iter(POOL)
    ramp_keys = {r: "".join(next(keys) for _ in range(5)) for r in used}

    pal = ["palette"]
    for r, k in ramp_keys.items():
        base, step, hue = spec["ramps"][r]
        pal.append(f"    ramp {r} {k} from {base} at 1 step {step} hue {hue}")
    pal += ["    Z #14101c", "end"]

    # eye3d 는 림라이트를 꺼서 3D 눈동자 테두리가 맑고 자연스럽게 유지되게 함
    rim = [k[i] + k[i - 1] for r, k in ramp_keys.items() if r != "eye3d" for i in range(1, 5)]
    sel = [c + k[-1] for r, k in ramp_keys.items() for c in k]

    lines = [
        "canvas 1",
        f"cell {CELL[0]} {CELL[1]}",
        *pal,
    ]

    for clip_name, ms, mode, poses in clips:
        tag = clip_name.lower()
        for k in range(8):
            yaw = 45 * k
            for fi, prims in enumerate(poses):
                lines += [
                    f"frame {tag}_{k}_{fi}",
                    f"    model {yaw} {PITCH} {ORIGIN[0]} {ORIGIN[1]} smooth {SMOOTH} contour {CONTOUR} scale {SCALE}",
                    *["    " + p for p in prims],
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
        f"    image {name}.png",
        f"    sheet {name}.sheet.ron",
        "end",
    ]

    OUT_DIR.mkdir(parents=True, exist_ok=True)
    cpath = OUT_DIR / f"{name}.canvas"
    cpath.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    subprocess.run([str(WC), "build", str(cpath)], check=True)
    return cpath


def main():
    targets = sys.argv[1:] or list(CASES.keys())
    for name in targets:
        cpath = build_case(name, CASES[name])
        print(f"BUILT {cpath}")


if __name__ == "__main__":
    main()
