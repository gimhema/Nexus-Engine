"""아이소 8방향 판타지 몬스터 5종 — 3D 모형(`model` 블록)으로 찍는 스프라이트 시트 생성기.

    python3 tools/iso_monsters.py                  # 5종 .canvas 전부 생성
    python3 tools/iso_monsters.py goblin skeleton  # 지정한 몬스터만 생성
    worldcanvas build sprites/iso_goblin.canvas    # → WorldEditor/projects/demo/assets/worldcanvas/iso_goblin.png · .sheet.ron

규칙은 tools/iso_slime.py · tools/iso8.py 와 같다:
- 모형 공간: 1 = 1픽셀(× SCALE), Z-up, 몬스터는 +X 를 보고 왼쪽이 +Y, 원점은 발밑.
- 방향 k 는 화면 기준 45°×k (엔진 `direction_index` 순서: 동·북동·북·북서·서·남서·남·남동).
- 고도(pitch) 30° 아이소메트릭, `pixels_per_meter 32`.

몬스터 5종:
1. goblin   — 고블린 정찰병 (소형 이족, 뾰족귀·가죽 투구·조끼·손도끼/단검·나무 방패)
2. skeleton — 해골 전사 (중형 언데드, 해골·갈비뼈·찢어진 망토·녹슨 검·방패, 영혼 눈 발광)
3. wolf     — 서리 늑대 (사족 맹수, 청회색 털·서리 갈기·송곳니 주둥이·풍성한 꼬리, 눈 발광)
4. imp      — 화염 임프 (비행 악마, 박쥐 날개·굽은 뿔·화살 꼬리·화염구 시전, 불꽃·눈 발광)
5. golem    — 이끼 바위 골렘 (대형 정령, 울퉁불퉁한 고대 바위·이끼·가슴 룬 코어 발광·내려찍기)
"""
import math
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from iso8 import cap, ell, f, sph  # noqa: E402
from iso_objhead import POOL, cone  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
PITCH = 30
SCALE = 1.25
OUTLINE = "Z"


def box(ramp, c, h, rot=0.0, rnd=0.6, tilt=0.0):
    vals = (*c, *h)
    if tilt != 0.0:
        vals = (*vals, rot, rnd, tilt)
    elif rnd != 0.0 or rot != 0.0:
        vals = (*vals, rot, rnd)
    return f"    box {ramp} {' '.join(map(f, vals))}"


def transform_prims(lines, deg_y=0.0, deg_x=0.0, dx=0.0, dy=0.0, dz=0.0, pivot_z=0.0):
    """모형 도형들을 X축(옆으로 구르기)·Y축(앞뒤 눕기) 회전 + 이동."""
    if not deg_y and not deg_x and not dx and not dy and not dz:
        return lines
    ay = math.radians(deg_y)
    cy, sy = math.cos(ay), math.sin(ay)
    ax = math.radians(deg_x)
    cx, sx = math.cos(ax), math.sin(ax)

    def rot(x, y, z):
        z0 = z - pivot_z
        if deg_x:
            y, z0 = y * cx - z0 * sx, y * sx + z0 * cx
        if deg_y:
            x, z0 = x * cy - z0 * sy, x * sy + z0 * cy
        return x + dx, y + dy, z0 + pivot_z + dz

    out = []
    for line in lines:
        w = line.split()
        kind, ramp, v = w[0], w[1], [float(x) for x in w[2:]]
        pts = {"sphere": [0], "ellipsoid": [0], "capsule": [0, 3], "cone": [0, 3], "box": [0]}[kind]
        for k in pts:
            v[k], v[k + 1], v[k + 2] = rot(v[k], v[k + 1], v[k + 2])
        if kind == "ellipsoid":
            if deg_x:
                ry, rz = v[4], v[5]
                v[4], v[5] = math.hypot(ry * cx, rz * sx), math.hypot(ry * sx, rz * cx)
            if deg_y:
                rx, rz = v[3], v[5]
                v[3], v[5] = math.hypot(rx * cy, rz * sy), math.hypot(rx * sy, rz * cy)
        if kind == "box" and deg_y:
            v += [0.0] * (9 - len(v))
            v[8] += deg_y
        out.append(f"    {kind} {ramp} {' '.join(map(f, v))}")
    return out


def toward(a, b, t):
    return tuple(x + (y - x) * t for x, y in zip(a, b))


# ══════════════════════════════════════════════════════════════════════════════
# 1. 고블린 정찰병 (iso_goblin)
# ══════════════════════════════════════════════════════════════════════════════

GOBLIN_RAMPS = {
    "skin": ("#6ca844", 0.095, 9),
    "ear": ("#80b452", 0.09, 10),
    "tunic": ("#8a4a32", 0.095, 8),
    "rag": ("#baa074", 0.085, 7),
    "wood": ("#a06838", 0.095, 8),
    "iron": ("#a6b4c4", 0.11, 6),
    "eye": ("#ffe058", 0.06, 8),
    "dark": ("#3a2c3e", 0.07, 6),
}


def goblin_pose(bob=0.0, lx=0.6, rx=-0.6, ll=0.0, rl=0.0, lean=0.0,
                ear_droop=0.0, rh=None, lh=None, wa=35.0, shield_out=0.0, fall=0.0):
    b = bob
    out = []
    # 짧은 다리 + 발 (약간 벌린 구부정 자세)
    for side, fx, lift in ((1, lx, ll), (-1, rx, rl)):
        y = side * 3.4
        hip = (lean - 0.8, y, 10.5 + b)
        knee = (lean + fx * 0.7 + 1.2, y * 1.08, 6.2 + lift)
        ankle = (lean + fx, y, 2.6 + lift)
        out += [
            cap("skin", hip, knee, 2.4, 2.0),
            cap("rag", knee, ankle, 2.2, 1.9),
            ell("skin", (lean + fx + 1.8, y, 1.8 + lift), (3.8, 2.3, 1.7)),
        ]

    # 구부정한 몸통 + 누더기 허리천 + 가죽 조끼 + 등 배낭
    out += [
        cap("tunic", (lean - 1.2, 0, 10.5 + b), (lean + 1.4, 0, 20.5 + b), 6.6, 5.4),
        cone("rag", (lean - 0.8, 0, 7.2 + b), (lean - 0.4, 0, 12.2 + b), 7.2, 6.4),
        ell("dark", (lean - 0.2, 0, 12.0 + b), (6.8, 6.8, 1.2)),
        sph("iron", (lean + 6.4, 0, 12.0 + b), 1.3),
        ell("wood", (lean - 6.2, 0, 16.5 + b), (2.4, 4.2, 4.6)),
        cap("rag", (lean + 3.5, 4.5, 20.0 + b), (lean + 4.8, -4.8, 13.0 + b), 0.9),
    ]

    # 왼팔 + 둥근 나무 방패 (side = +1)
    l_sh = (lean + 1.0, 6.6, 19.8 + b)
    l_hand = lh if lh is not None else (lean - lx * 0.6 + 2.5 + shield_out, 7.6, 13.2 + b)
    out += [
        cap("skin", l_sh, l_hand, 2.1, 1.8),
        sph("skin", l_hand, 2.0),
        cone("wood", (l_hand[0] + 0.5, l_hand[1] + 1.0, l_hand[2]),
             (l_hand[0] + 0.5, l_hand[1] + 2.6, l_hand[2]), 5.4, 5.0),
        ell("iron", (l_hand[0] + 0.5, l_hand[1] + 2.8, l_hand[2]), (2.0, 0.9, 2.0)),
    ]

    # 오른팔 + 철제 클리버/단검 (side = -1)
    r_sh = (lean + 1.0, -6.6, 19.8 + b)
    r_hand = rh if rh is not None else (lean - rx * 0.6 + 2.5, -7.8, 13.0 + b)
    out += [
        cap("skin", r_sh, r_hand, 2.1, 1.8),
        sph("skin", r_hand, 2.0),
    ]
    rad = math.radians(wa)
    dx, dz = math.sin(rad), -math.cos(rad)
    nx, nz = math.cos(rad), math.sin(rad)

    def wp(k, nk=0.0):
        return (r_hand[0] + dx * k + nx * nk, r_hand[1], r_hand[2] + dz * k + nz * nk)

    out += [
        cap("wood", wp(-2.2), wp(3.5), 0.9),
        cap("iron", wp(3.2), wp(12.2), 1.4, 0.7),
        cap("iron", wp(5.5, 1.3), wp(10.5, 1.6), 1.5, 0.8),
        sph("dark", wp(2.8), 1.3),
    ]

    # 큰 고블린 머리 + 뾰족 가죽 모자/투구 + 긴 뾰족귀 + 매부리코 + 노란 눈
    hx, hz = lean + 3.2, 26.8 + b
    out += [
        ell("skin", (hx, 0, hz), (7.6, 7.2, 6.8)),
        ell("skin", (hx + 5.8, 0, hz + 1.8), (2.4, 5.2, 1.6)),
        cap("ear", (hx + 6.8, 0, hz - 0.2), (hx + 10.2, 0, hz - 2.0), 1.8, 0.7),
        ell("skin", (hx + 3.5, 0, hz - 4.4), (4.6, 4.6, 2.2)),
        # 양옆 긴 뾰족귀 + 왼귀 금속 귀걸이
        cap("ear", (hx - 0.5, 6.5, hz + 1.0), (hx - 5.2, 14.5, hz + 4.4 - ear_droop), 2.5, 0.7),
        cap("ear", (hx - 0.5, -6.5, hz + 1.0), (hx - 5.2, -14.5, hz + 4.4 - ear_droop), 2.5, 0.7),
        sph("iron", (hx - 3.6, 11.4, hz + 1.4 - ear_droop * 0.6), 1.0),
        # 빛나는 노란 눈 + 눈동자
        ell("eye", (hx + 6.5, 2.8, hz + 0.3), (1.3, 1.6, 1.5)),
        ell("eye", (hx + 6.5, -2.8, hz + 0.3), (1.3, 1.6, 1.5)),
        sph("dark", (hx + 7.5, 2.8, hz + 0.3), 0.7),
        sph("dark", (hx + 7.5, -2.8, hz + 0.3), 0.7),
        # 낡은 가죽 투구 + 정수리 금속 징 + 뒤로 늘어진 모자 끝
        ell("tunic", (hx - 0.8, 0, hz + 4.4), (7.0, 6.8, 3.6)),
        ell("iron", (hx - 0.5, 0, hz + 3.2), (7.3, 7.1, 1.1)),
        cap("tunic", (hx - 3.0, 0, hz + 6.6), (hx - 8.2, 0, hz + 3.8), 2.8, 1.2),
        sph("iron", (hx - 0.6, 0, hz + 7.8), 1.4),
    ]

    if fall:
        out = transform_prims(out, deg_y=fall, dx=fall * 0.16, dz=fall * 0.05)
    return out


GOBLIN_CLIPS = [
    ("Idle", 270, "loop", [
        goblin_pose(bob=0.0, ear_droop=0.0, wa=35),
        goblin_pose(bob=-0.8, ear_droop=1.0, wa=42),
        goblin_pose(bob=-0.3, ear_droop=0.3, wa=30),
    ]),
    ("Walk", 125, "loop", [
        goblin_pose(bob=0.0, lx=4.5, rx=-4.2, lean=1.2, wa=40),
        goblin_pose(bob=1.4, lx=0.5, rx=0.5, rl=2.8, lean=1.8, ear_droop=1.0, wa=50),
        goblin_pose(bob=0.0, lx=-4.2, rx=4.5, lean=1.2, wa=30),
        goblin_pose(bob=1.4, lx=0.5, rx=0.5, ll=2.8, lean=1.8, ear_droop=1.0, wa=38),
    ]),
    ("Attack", 105, "once", [
        goblin_pose(bob=-1.0, lean=-2.5, rh=(-3.5, -8.2, 26.0), wa=195, shield_out=-1.0),
        goblin_pose(bob=1.5, lx=4.0, rx=-3.0, lean=4.0, rh=(9.5, -7.0, 20.0), wa=105, shield_out=2.0),
        goblin_pose(bob=-0.5, lx=4.5, rx=-3.0, lean=5.0, rh=(11.0, -5.0, 12.0), wa=60, shield_out=1.5),
        goblin_pose(bob=0.0, lean=1.5, wa=45),
    ]),
    ("Hit", 120, "once", [
        goblin_pose(bob=0.5, lean=-3.0, ear_droop=2.5, wa=10, fall=15),
        goblin_pose(bob=0.0, lean=-1.0, ear_droop=1.0, wa=25, fall=6),
    ]),
    ("Die", 160, "once", [
        goblin_pose(bob=-1.0, ear_droop=2.0, wa=20, fall=22),
        goblin_pose(bob=-2.0, ear_droop=3.0, wa=5, fall=55),
        goblin_pose(bob=-2.5, ear_droop=3.5, wa=-10, fall=82),
        goblin_pose(bob=-2.5, ear_droop=4.0, wa=-15, fall=90),
    ]),
]


# ══════════════════════════════════════════════════════════════════════════════
# 2. 해골 전사 (iso_skeleton)
# ══════════════════════════════════════════════════════════════════════════════

SKELETON_RAMPS = {
    "bone": ("#d8c8a2", 0.095, 9),
    "dark": ("#30243a", 0.07, 6),
    "cloak": ("#9c2c42", 0.10, 9),
    "rust": ("#9a5a36", 0.095, 8),
    "steel": ("#9eb0c6", 0.11, 7),
    "soul": ("#5af4d8", 0.07, 6),
}
SKELETON_GLOW = ("soul",)


def skeleton_pose(bob=0.0, lx=0.8, rx=-0.8, ll=0.0, rl=0.0, lean=0.0,
                  rh=None, lh=None, wa=35.0, jaw=0.0, fall=0.0, collapse=0.0):
    if collapse > 0.0:
        # 뼈 무더기 + 찢어진 망토 + 떨어진 방패·검이 넓게 흩어진 붕괴 연출
        t = collapse
        s = 0.85 + 0.15 * t
        out = [
            # 바닥에 넓게 깔린 망토
            ell("cloak", (-3.5, -1.0, 2.2), (14.0 * s, 12.5 * s, 2.2)),
            # 흩어진 뼈들 (척추·갈비뼈·팔다리 뼈)
            cap("bone", (-9.0, -5.0, 3.8), (1.0, 2.5, 4.4), 1.8, 1.5),
            cap("bone", (-6.0, 5.5, 3.6), (5.0, -3.0, 4.0), 1.7, 1.4),
            cap("bone", (-10.5, 1.5, 4.2), (-2.0, 8.0, 3.4), 1.6, 1.3),
            cap("bone", (-1.0, -7.0, 3.2), (8.5, -4.0, 3.2), 1.5, 1.3),
            # 구른 두개골 + 어두운 안와 + 서클릿
            sph("bone", (6.5, 2.5, 6.2 - 1.0 * t), 5.6),
            ell("steel", (6.0, 2.5, 9.6 - 1.0 * t), (5.2, 5.2, 1.1)),
            ell("dark", (10.8, 4.2, 5.8 - 1.0 * t), (1.4, 1.7, 1.8)),
            ell("dark", (10.8, 0.8, 5.8 - 1.0 * t), (1.4, 1.7, 1.8)),
            # 옆에 떨어진 큰 라운드 실드 + 견갑 + 검
            cone("steel", (-6.5, 8.8, 2.2), (-6.5, 8.8, 4.4), 7.2, 6.8),
            cone("rust", (-6.5, 8.8, 2.6), (-6.5, 8.8, 4.8), 5.2, 5.0),
            ell("steel", (-9.0, -5.5, 4.8), (4.2, 3.8, 3.0)),
            cap("steel", (2.0, -9.8, 3.0), (16.5, -6.5, 3.0), 1.4, 0.8),
            cap("rust", (1.2, -12.4, 3.1), (2.8, -7.2, 3.1), 1.0),
        ]
        return out

    b = bob
    out = []
    # 뼈 다리
    for side, fx, lift in ((1, lx, ll), (-1, rx, rl)):
        y = side * 3.5
        hip = (lean, y, 15.5 + b)
        knee = (lean + fx * 0.6 + 0.6, y, 9.0 + lift)
        ankle = (lean + fx, y, 2.8 + lift)
        out += [
            cap("bone", hip, knee, 1.7, 1.4),
            sph("bone", knee, 2.0),
            cap("bone", knee, ankle, 1.5, 1.3),
            ell("rust", (lean + fx + 1.5, y, 1.8 + lift), (3.8, 2.2, 1.6)),
        ]

    # 골반 + 척추 + 갈비뼈 3쌍 + 어두운 흉강
    out += [
        ell("bone", (lean, 0, 15.5 + b), (4.6, 6.2, 2.3)),
        ell("rust", (lean, 0, 16.5 + b), (5.0, 6.6, 1.2)),
        cap("bone", (lean - 1.4, 0, 16.0 + b), (lean - 0.8, 0, 30.5 + b), 1.8, 1.6),
        ell("dark", (lean + 0.4, 0, 24.5 + b), (4.2, 5.2, 5.8)),
    ]
    for rz, rw in ((20.8, 5.4), (24.0, 6.2), (27.2, 6.0)):
        out.append(ell("bone", (lean + 0.6, 0, rz + b), (5.2, rw, 1.0)))

    # 쇄골 + 비대칭 견갑 + 찢어진 진홍 망토
    out += [
        cap("bone", (lean, 6.8, 29.8 + b), (lean, -6.8, 29.8 + b), 1.5),
        ell("steel", (lean, 7.6, 30.0 + b), (4.4, 3.8, 3.2)),
        ell("rust", (lean, -7.4, 29.8 + b), (3.8, 3.4, 2.8)),
        box("cloak", (lean - 6.4, 0, 18.5 + b), (0.8, 7.4, 11.2), 0.0, 0.7, -11.0),
        cap("cloak", (lean - 5.4, 3.2, 29.0 + b), (lean - 9.0, 4.0, 7.5 + b), 1.2),
        cap("cloak", (lean - 5.4, -3.2, 29.0 + b), (lean - 9.0, -4.0, 8.5 + b), 1.2),
        ell("cloak", (lean - 1.2, 0, 30.5 + b), (5.8, 6.6, 1.8)),
    ]

    # 왼팔 + 철제 라운드 실드
    l_sh = (lean, 7.6, 29.0 + b)
    l_hand = lh if lh is not None else (lean - lx * 0.6 + 2.5, 8.6, 19.0 + b)
    l_el = toward(l_sh, l_hand, 0.5)
    out += [
        cap("bone", l_sh, l_el, 1.5, 1.3),
        sph("bone", l_el, 1.7),
        cap("bone", l_el, l_hand, 1.4, 1.2),
        sph("bone", l_hand, 1.8),
        cone("steel", (l_hand[0] + 1.2, l_hand[1] + 0.8, l_hand[2]),
             (l_hand[0] + 1.2, l_hand[1] + 2.8, l_hand[2]), 6.8, 6.4),
        cone("rust", (l_hand[0] + 1.2, l_hand[1] + 1.6, l_hand[2]),
             (l_hand[0] + 1.2, l_hand[1] + 3.1, l_hand[2]), 4.8, 4.5),
        sph("steel", (l_hand[0] + 1.2, l_hand[1] + 3.4, l_hand[2]), 1.6),
    ]

    # 오른팔 + 녹슨 브로드소드
    r_sh = (lean, -7.6, 29.0 + b)
    r_hand = rh if rh is not None else (lean - rx * 0.6 + 2.2, -8.8, 19.0 + b)
    r_el = toward(r_sh, r_hand, 0.5)
    out += [
        cap("bone", r_sh, r_el, 1.5, 1.3),
        sph("bone", r_el, 1.7),
        cap("bone", r_el, r_hand, 1.4, 1.2),
        sph("bone", r_hand, 1.8),
    ]
    rad = math.radians(wa)
    dx, dz = math.sin(rad), -math.cos(rad)

    def wp(k, side=0.0):
        return (r_hand[0] + dx * k, r_hand[1] + side, r_hand[2] + dz * k)

    out += [
        cap("rust", wp(-2.6), wp(0.6), 0.9),
        cap("rust", wp(1.2, -3.4), wp(1.2, 3.4), 0.9),
        cap("steel", wp(1.6), wp(16.8), 1.4, 0.7),
    ]

    # 두개골 + 턱 + 깊은 안와 + 청록 영혼 눈 + 서클릿
    hx, hz = lean + 1.2, 37.8 + b
    out += [
        ell("bone", (hx, 0, hz + 1.0), (6.6, 6.4, 6.2)),
        ell("bone", (hx + 3.6, 0, hz - 2.6), (4.2, 4.8, 2.8)),
        ell("bone", (hx + 3.0, 0, hz - 5.2 - jaw), (3.4, 3.6, 1.6)),
        ell("dark", (hx + 5.6, 2.5, hz + 0.4), (1.6, 1.9, 2.0)),
        ell("dark", (hx + 5.6, -2.5, hz + 0.4), (1.6, 1.9, 2.0)),
        sph("soul", (hx + 6.7, 2.5, hz + 0.5), 1.0),
        sph("soul", (hx + 6.7, -2.5, hz + 0.5), 1.0),
        ell("dark", (hx + 6.6, 0, hz - 1.6), (1.0, 0.9, 1.1)),
        ell("steel", (hx - 0.2, 0, hz + 4.4), (6.4, 6.3, 1.3)),
    ]

    if fall:
        out = transform_prims(out, deg_y=fall, dx=fall * 0.2, dz=fall * 0.06)
    return out


SKELETON_CLIPS = [
    ("Idle", 310, "loop", [
        skeleton_pose(bob=0.0, jaw=0.0, wa=35),
        skeleton_pose(bob=-0.7, jaw=0.7, wa=40),
        skeleton_pose(bob=-0.2, jaw=0.2, wa=32),
    ]),
    ("Walk", 150, "loop", [
        skeleton_pose(bob=0.0, lx=4.8, rx=-4.8, lean=1.0, wa=40),
        skeleton_pose(bob=1.1, lx=0.5, rx=0.5, rl=2.6, lean=1.2, wa=48),
        skeleton_pose(bob=0.0, lx=-4.8, rx=4.8, lean=1.0, wa=30),
        skeleton_pose(bob=1.1, lx=0.5, rx=0.5, ll=2.6, lean=1.2, wa=36),
    ]),
    ("Attack", 110, "once", [
        skeleton_pose(bob=-0.8, lean=-2.0, rh=(-3.0, -9.0, 34.0), wa=195),
        skeleton_pose(bob=0.4, lx=3.5, rx=-2.5, lean=2.5, rh=(8.5, -8.0, 27.0), wa=115),
        skeleton_pose(bob=-0.6, lx=4.0, rx=-2.5, lean=3.5, rh=(11.0, -6.5, 17.5), wa=65),
        skeleton_pose(bob=0.0, lean=1.0, wa=42),
    ]),
    ("Hit", 125, "once", [
        skeleton_pose(bob=0.4, jaw=1.0, wa=15, fall=15),
        skeleton_pose(bob=0.0, jaw=0.4, wa=28, fall=6),
    ]),
    ("Die", 170, "once", [
        skeleton_pose(bob=-1.5, jaw=1.2, wa=10, fall=28),
        skeleton_pose(bob=-2.5, jaw=1.5, wa=-5, fall=62),
        skeleton_pose(collapse=0.7),
        skeleton_pose(collapse=1.0),
    ]),
]


# ══════════════════════════════════════════════════════════════════════════════
# 3. 서리 늑대 (iso_wolf)
# ══════════════════════════════════════════════════════════════════════════════

WOLF_RAMPS = {
    "fur": ("#4d72a0", 0.095, 10),
    "mane": ("#c4def4", 0.085, 8),
    "paw": ("#425c82", 0.085, 9),
    "nose": ("#322c44", 0.06, 5),
    "fang": ("#f6f4ee", 0.05, 4),
    "eye": ("#7aeaff", 0.06, 6),
}
WOLF_GLOW = ("eye",)


def wolf_pose(bob=0.0, fl=1.0, fr=-1.0, bl=-1.0, br=1.0, fl_l=0.0, fr_l=0.0, bl_l=0.0, br_l=0.0,
              head_x=0.0, head_z=0.0, mouth=0.0, tail_z=0.0, tail_y=0.0, pitch_body=0.0, roll_side=0.0):
    b = bob
    out = []

    # 앞다리 (+Y 왼앞, -Y 오른앞)
    for side, fx, lift in ((1, fl, fl_l), (-1, fr, fr_l)):
        y = side * 4.2
        sh = (6.5, y, 12.2 + b)
        knee = (6.8 + fx * 0.6, y, 6.8 + lift * 0.8)
        paw = (7.2 + fx, y, 2.0 + lift)
        out += [
            cap("fur", sh, knee, 2.4, 1.9),
            cap("paw", knee, paw, 1.8, 1.5),
            ell("paw", (paw[0] + 1.4, y, paw[2] - 0.3), (2.8, 1.9, 1.4)),
        ]

    # 뒷다리 (+Y 왼뒤, -Y 오른뒤)
    for side, bx, lift in ((1, bl, bl_l), (-1, br, br_l)):
        y = side * 4.4
        hip = (-7.5, y, 13.0 + b)
        hock = (-9.2 + bx * 0.6, y, 7.2 + lift * 0.8)
        paw = (-7.6 + bx, y, 2.0 + lift)
        out += [
            cap("fur", hip, hock, 2.9, 2.0),
            cap("paw", hock, paw, 1.8, 1.5),
            ell("paw", (paw[0] + 1.4, y, paw[2] - 0.3), (2.8, 1.9, 1.4)),
        ]

    # 몸통 + 서리 갈기 + 꼬리
    out += [
        cap("fur", (-8.0, 0, 13.0 + b), (6.5, 0, 14.2 + b), 5.0, 5.8),
        ell("mane", (0.0, 0, 10.2 + b), (9.5, 4.2, 2.4)),
        cap("paw", (-8.5, 0, 17.6 + b), (5.5, 0, 19.2 + b), 2.0, 2.4),
        ell("mane", (7.8, 0, 15.8 + b), (5.6, 6.8, 5.8)),
        cap("mane", (6.5, 4.2, 18.0 + b), (3.5, 6.4, 13.5 + b), 2.4, 1.4),
        cap("mane", (6.5, -4.2, 18.0 + b), (3.5, -6.4, 13.5 + b), 2.4, 1.4),
        cap("fur", (-11.2, 0, 14.5 + b), (-16.2, tail_y * 0.5, 16.5 + b + tail_z * 0.5), 2.8, 3.0),
        cap("mane", (-16.0, tail_y * 0.5, 16.5 + b + tail_z * 0.5),
            (-20.2, tail_y, 19.2 + b + tail_z), 2.8, 1.2),
    ]

    # 머리 + 귀 + 주둥이 + 송곳니 + 빛나는 눈
    hx, hz = 12.0 + head_x, 19.5 + b + head_z
    out += [
        ell("fur", (hx, 0, hz), (5.6, 5.2, 4.8)),
        ell("mane", (hx - 0.5, 4.6, hz - 1.2), (3.2, 1.8, 2.4)),
        ell("mane", (hx - 0.5, -4.6, hz - 1.2), (3.2, 1.8, 2.4)),
        cap("fur", (hx - 1.5, 3.4, hz + 3.4), (hx - 2.6, 5.2, hz + 8.6), 2.1, 0.7),
        cap("fur", (hx - 1.5, -3.4, hz + 3.4), (hx - 2.6, -5.2, hz + 8.6), 2.1, 0.7),
        cap("fur", (hx + 3.6, 0, hz - 0.5), (hx + 9.4, 0, hz - 1.0), 3.0, 2.0),
        sph("nose", (hx + 10.6, 0, hz - 0.7), 1.4),
        cap("mane", (hx + 2.8, 0, hz - 2.8 - mouth * 0.4),
            (hx + 8.2, 0, hz - 3.4 - mouth), 2.0, 1.3),
        cap("fang", (hx + 7.6, 1.3, hz - 1.8), (hx + 7.8, 1.3, hz - 3.2 - mouth * 0.2), 0.7, 0.4),
        cap("fang", (hx + 7.6, -1.3, hz - 1.8), (hx + 7.8, -1.3, hz - 3.2 - mouth * 0.2), 0.7, 0.4),
        ell("eye", (hx + 3.8, 3.0, hz + 1.2), (1.3, 1.3, 1.1)),
        ell("eye", (hx + 3.8, -3.0, hz + 1.2), (1.3, 1.3, 1.1)),
    ]

    if pitch_body:
        out = transform_prims(out, deg_y=pitch_body, pivot_z=12.0)
    if roll_side:
        # 사족 동물은 옆(X축)으로 굴러 바닥에 쓰러진다
        frac = roll_side / 90.0
        out = transform_prims(out, deg_x=roll_side, dy=frac * 4.5, dz=-frac * 5.0, pivot_z=10.0)
    return out


WOLF_CLIPS = [
    ("Idle", 280, "loop", [
        wolf_pose(bob=0.0, tail_y=0.0, tail_z=0.0),
        wolf_pose(bob=-0.6, head_z=-0.5, tail_y=2.2, tail_z=1.0),
        wolf_pose(bob=-0.2, head_z=-0.2, tail_y=-2.2, tail_z=0.5),
    ]),
    ("Walk", 115, "loop", [
        wolf_pose(bob=1.5, fl=5.5, fr=3.5, bl=-5.0, br=-3.5, fl_l=2.5, bl_l=2.0, head_x=1.2, tail_z=-1.5),
        wolf_pose(bob=2.4, fl=1.5, fr=-2.5, bl=-1.0, br=3.0, fr_l=3.0, br_l=2.5, head_x=1.5, tail_z=0.5),
        wolf_pose(bob=0.0, fl=-4.2, fr=-2.5, bl=4.5, br=2.5, head_x=0.4, tail_z=1.5),
        wolf_pose(bob=1.0, fl=2.0, fr=4.8, bl=-2.5, br=-4.5, fr_l=2.5, br_l=2.0, head_x=1.0, tail_z=-0.5),
    ]),
    ("Attack", 100, "once", [
        wolf_pose(bob=-3.0, fl=-2.0, fr=-2.0, bl=-3.5, br=-3.5, head_x=-1.5, head_z=-2.5, mouth=0.8, pitch_body=-8),
        wolf_pose(bob=5.5, fl=7.5, fr=7.5, bl=-6.5, br=-6.5, fl_l=3.5, fr_l=3.5, bl_l=2.5, br_l=2.5,
                  head_x=4.5, head_z=1.0, mouth=3.0, tail_z=-2.5, pitch_body=6),
        wolf_pose(bob=-0.5, fl=4.0, fr=3.0, bl=-2.0, br=-2.0, head_x=3.0, head_z=-1.0, mouth=1.2),
        wolf_pose(bob=0.0, head_x=0.8, mouth=0.2),
    ]),
    ("Hit", 120, "once", [
        wolf_pose(bob=1.0, head_x=-2.5, head_z=1.5, mouth=1.2, pitch_body=15),
        wolf_pose(bob=0.2, head_x=-1.0, head_z=0.5, pitch_body=5),
    ]),
    ("Die", 160, "once", [
        wolf_pose(bob=-1.5, head_z=-1.5, roll_side=25),
        wolf_pose(bob=-2.5, fl=2.5, fr=1.5, bl=-2.0, br=-1.0, head_z=-2.5, roll_side=58),
        wolf_pose(bob=-3.0, fl=3.5, fr=2.5, bl=-2.5, br=-2.0, head_z=-3.5, tail_z=-3.0, roll_side=82),
        wolf_pose(bob=-3.5, fl=4.0, fr=3.0, bl=-3.0, br=-2.5, head_z=-4.0, tail_z=-4.0, roll_side=90),
    ]),
]


# ══════════════════════════════════════════════════════════════════════════════
# 4. 화염 임프 (iso_imp) — 비행 + 마법 시전(Cast) + 발광(emissive)
# ══════════════════════════════════════════════════════════════════════════════

IMP_RAMPS = {
    "skin": ("#d24838", 0.10, 9),
    "wing": ("#86385e", 0.095, 9),
    "horn": ("#dec89c", 0.09, 8),
    "cloth": ("#564672", 0.085, 8),
    "fire": ("#ff9c30", 0.08, 9),
    "core": ("#fff29a", 0.05, 8),
}
IMP_GLOW = ("fire", "core")


def imp_pose(hover=10.0, wing_ang=15.0, wing_sweep=-5.0, lean=0.0,
             tail_wag=0.0, lh=None, rh=None, claw_fire=False, fireball=0.0, fire_x=0.0, fall=0.0):
    z0 = hover
    out = []

    # 공중에 굽혀 띄운 작은 악마 다리 + 발굽
    for side in (1, -1):
        y = side * 3.0
        hip = (lean - 0.5, y, z0 + 6.5)
        knee = (lean + 2.2, y * 1.1, z0 + 2.8)
        foot = (lean - 0.8, y, z0 - 0.8)
        out += [
            cap("skin", hip, knee, 2.0, 1.6),
            cap("skin", knee, foot, 1.6, 1.3),
            ell("horn", (foot[0] + 1.0, y, foot[2] - 0.4), (2.2, 1.5, 1.3)),
        ]

    # 날렵한 몸통 + 허리천 + S자 화살 꼬리
    out += [
        cap("skin", (lean - 0.5, 0, z0 + 6.8), (lean + 0.8, 0, z0 + 18.0), 5.6, 4.6),
        cone("cloth", (lean - 0.5, 0, z0 + 4.2), (lean - 0.3, 0, z0 + 9.0), 6.2, 5.6),
        ell("horn", (lean, 0, z0 + 9.0), (5.9, 5.9, 0.9)),
        cap("skin", (lean - 4.8, 0, z0 + 7.5), (lean - 10.5, tail_wag * 0.5, z0 + 5.5), 1.5, 1.1),
        cap("skin", (lean - 10.5, tail_wag * 0.5, z0 + 5.5), (lean - 14.2, tail_wag, z0 + 11.2), 1.1, 0.9),
        cone("skin", (lean - 13.8, tail_wag, z0 + 10.8), (lean - 16.5, tail_wag * 1.1, z0 + 14.5), 2.4, 0.3),
    ]

    # 양쪽 박쥐 날개 (뼈대 + 빈틈 없는 날개막)
    wa_rad = math.radians(wing_ang)
    ws_rad = math.radians(wing_sweep)
    for side in (1, -1):
        root = (lean - 3.6, side * 3.8, z0 + 16.5)
        mid = (
            root[0] - 4.0 + math.sin(ws_rad) * 3.0,
            root[1] + side * (9.8 * math.cos(wa_rad * 0.5)),
            root[2] + 6.0 + math.sin(wa_rad) * 8.0,
        )
        tip = (
            mid[0] - 2.8,
            mid[1] + side * (7.8 * math.cos(wa_rad * 0.4)),
            mid[2] - 2.4 + math.sin(wa_rad) * 5.2,
        )
        low1 = (
            mid[0] - 2.0,
            mid[1] - side * 1.0,
            mid[2] - 8.2 + math.sin(wa_rad) * 2.8,
        )
        low2 = (
            root[0] - 2.4,
            root[1] + side * 4.4,
            root[2] - 6.6 + math.sin(wa_rad) * 2.0,
        )
        out += [
            cap("skin", root, mid, 1.4, 1.1),
            cap("skin", mid, tip, 1.1, 0.9),
            cap("skin", mid, low1, 1.0, 0.7),
            cap("wing", toward(root, low2, 0.45), toward(mid, low1, 0.45), 3.6, 3.2),
            cap("wing", toward(mid, low1, 0.4), toward(tip, low1, 0.25), 3.1, 1.9),
            cap("wing", low2, low1, 2.0, 1.5),
        ]

    # 양팔 + 날카로운 발톱 (+ 근접 할퀴기 화염)
    l_sh = (lean + 0.5, 5.4, z0 + 16.8)
    r_sh = (lean + 0.5, -5.4, z0 + 16.8)
    l_hand = lh if lh is not None else (lean + 4.5, 6.8, z0 + 11.2)
    r_hand = rh if rh is not None else (lean + 4.5, -6.8, z0 + 11.2)
    for sh, hand in ((l_sh, l_hand), (r_sh, r_hand)):
        out += [
            cap("skin", sh, hand, 1.8, 1.5),
            sph("skin", hand, 1.8),
            cap("horn", hand, (hand[0] + 2.6, hand[1], hand[2] - 1.2), 0.8, 0.3),
        ]
        if claw_fire:
            out.append(sph("fire", (hand[0] + 2.2, hand[1], hand[2] - 0.8), 2.1))

    # 머리 + 굽은 쌍뿔 + 뾰족귀 + 빛나는 불꽃 눈 + 송곳니
    hx, hz = lean + 1.8, z0 + 23.8
    out += [
        ell("skin", (hx, 0, hz), (6.4, 6.2, 6.0)),
        cap("skin", (hx - 0.8, 5.8, hz + 0.5), (hx - 4.2, 10.6, hz + 3.2), 1.8, 0.6),
        cap("skin", (hx - 0.8, -5.8, hz + 0.5), (hx - 4.2, -10.6, hz + 3.2), 1.8, 0.6),
        cap("horn", (hx + 0.5, 3.8, hz + 4.6), (hx + 1.5, 6.8, hz + 10.2), 2.2, 1.4),
        cap("horn", (hx + 1.5, 6.8, hz + 10.2), (hx - 2.2, 7.6, hz + 13.8), 1.4, 0.5),
        cap("horn", (hx + 0.5, -3.8, hz + 4.6), (hx + 1.5, -6.8, hz + 10.2), 2.2, 1.4),
        cap("horn", (hx + 1.5, -6.8, hz + 10.2), (hx - 2.2, -7.6, hz + 13.8), 1.4, 0.5),
        ell("core", (hx + 5.6, 2.4, hz + 0.4), (1.3, 1.6, 1.4)),
        ell("core", (hx + 5.6, -2.4, hz + 0.4), (1.3, 1.6, 1.4)),
        cap("horn", (hx + 5.8, 1.6, hz - 2.4), (hx + 5.8, 1.6, hz - 3.6), 0.6, 0.3),
        cap("horn", (hx + 5.8, -1.6, hz - 2.4), (hx + 5.8, -1.6, hz - 3.6), 0.6, 0.3),
    ]

    if fireball > 0.0:
        fx = lean + 9.5 + fire_x
        fz = z0 + 13.5
        out += [
            sph("fire", (fx, 0, fz), fireball),
            sph("core", (fx + 0.5, 0, fz + 0.4), fireball * 0.62),
            ell("fire", (fx - 1.0, 0, fz + fireball * 0.7), (fireball * 0.5, fireball * 0.5, fireball * 0.7)),
        ]

    if fall:
        # 추락 시 바닥(z≈5) 위에 안정적으로 안착해 칸 밖으로 잘리지 않게 한다
        frac = fall / 90.0
        out = transform_prims(out, deg_y=fall, dx=frac * 14.0, dz=frac * 5.0, pivot_z=12.0)
    return out


IMP_CLIPS = [
    ("Idle", 165, "loop", [
        imp_pose(hover=10.0, wing_ang=28, tail_wag=0.0),
        imp_pose(hover=12.0, wing_ang=-18, tail_wag=2.5),
        imp_pose(hover=11.0, wing_ang=-5, tail_wag=0.0),
        imp_pose(hover=9.5, wing_ang=18, tail_wag=-2.5),
    ]),
    ("Walk", 125, "loop", [
        imp_pose(hover=11.0, wing_ang=35, wing_sweep=-10, lean=3.0, tail_wag=1.5),
        imp_pose(hover=13.5, wing_ang=-24, wing_sweep=15, lean=4.2, tail_wag=0.0),
        imp_pose(hover=12.0, wing_ang=-8, wing_sweep=5, lean=3.6, tail_wag=-1.5),
        imp_pose(hover=10.5, wing_ang=22, wing_sweep=-8, lean=2.8, tail_wag=0.0),
    ]),
    ("Attack", 105, "once", [
        imp_pose(hover=12.0, wing_ang=38, lean=-3.0, lh=(-2.0, 9.5, 25.0), rh=(-2.0, -9.5, 25.0)),
        imp_pose(hover=10.0, wing_ang=-25, lean=6.0, lh=(12.5, 6.2, 20.5), rh=(12.5, -6.2, 20.5), claw_fire=True),
        imp_pose(hover=9.0, wing_ang=-10, lean=6.8, lh=(13.5, 4.8, 14.0), rh=(13.5, -4.8, 14.0), claw_fire=True),
        imp_pose(hover=10.0, wing_ang=15, lean=2.0),
    ]),
    ("Cast", 130, "once", [
        imp_pose(hover=11.0, wing_ang=22, lh=(6.5, 4.2, 23.5), rh=(6.5, -4.2, 23.5), fireball=2.2),
        imp_pose(hover=12.5, wing_ang=-15, lh=(7.5, 3.8, 25.0), rh=(7.5, -3.8, 25.0), fireball=4.0),
        imp_pose(hover=11.5, wing_ang=-22, lean=3.0, lh=(9.5, 5.5, 24.5), rh=(9.5, -5.5, 24.5), fireball=4.8, fire_x=4.5),
        imp_pose(hover=10.5, wing_ang=12, lean=1.0, fireball=2.0, fire_x=7.5),
    ]),
    ("Hit", 120, "once", [
        imp_pose(hover=11.0, wing_ang=42, lean=-3.5, fall=18),
        imp_pose(hover=10.0, wing_ang=25, lean=-1.5, fall=7),
    ]),
    ("Die", 160, "once", [
        imp_pose(hover=9.5, wing_ang=35, fall=24),
        imp_pose(hover=8.0, wing_ang=12, fall=52),
        imp_pose(hover=7.0, wing_ang=-10, fall=76),
        imp_pose(hover=6.5, wing_ang=-20, fall=86),
    ]),
]


# ══════════════════════════════════════════════════════════════════════════════
# 5. 이끼 바위 골렘 (iso_golem) — 울퉁불퉁한 고대 바위 + 이끼 + 룬 코어 발광
# ══════════════════════════════════════════════════════════════════════════════

GOLEM_RAMPS = {
    "stone": ("#74869c", 0.11, 9),
    "trim": ("#b8bfa8", 0.10, 8),
    "darkrock": ("#465064", 0.095, 8),
    "moss": ("#52a43c", 0.105, 11),
    "rune": ("#42d4ff", 0.08, 6),
    "glowcore": ("#e4fcff", 0.05, 5),
}
GOLEM_GLOW = ("rune", "glowcore")


def golem_pose(bob=0.0, lx=0.8, rx=-0.8, ll=0.0, rl=0.0, lean=0.0,
               lh=None, rh=None, core_pulse=0.0, rubble=0.0, fall=0.0):
    if rubble > 0.0:
        # 묵직한 대형 바위 무더기 + 이끼 + 꺼져가는 룬 코어
        t = rubble
        out = [
            ell("darkrock", (0.0, 0.0, 4.0), (18.5, 17.5, 4.2)),
            ell("stone", (-6.0, -7.0, 7.2), (8.5, 7.8, 6.2)),
            ell("stone", (6.5, 7.2, 7.8), (8.8, 8.0, 6.5)),
            ell("stone", (-7.0, 8.2, 6.5), (7.5, 7.0, 5.4)),
            ell("stone", (7.5, -7.8, 6.0), (7.6, 7.0, 5.0)),
            ell("stone", (0.0, 0.0, 12.2 - 1.8 * t), (10.5, 10.0, 6.8)),
            ell("trim", (2.0, -1.5, 14.8 - 1.8 * t), (6.5, 5.8, 3.2)),
            ell("moss", (-2.0, 2.0, 17.0 - 2.0 * t), (8.0, 7.2, 2.8)),
            ell("moss", (6.5, 7.5, 13.5), (5.8, 5.4, 2.2)),
            ell("moss", (-6.2, -6.5, 12.6), (5.2, 4.8, 2.0)),
            sph("darkrock", (7.8, 0.0, 10.2 - 1.5 * t), 3.4),
        ]
        if t < 0.9:
            out.append(sph("rune", (9.6, 0.0, 10.2 - 1.5 * t), 2.0))
        return out

    b = bob
    out = []

    # 거칠고 육중한 바위 다리 (타원체·캡슐·조각 바위 조합으로 각진 자연암 표현)
    for side, fx, lift in ((1, lx, ll), (-1, rx, rl)):
        y = side * 6.4
        out += [
            cap("darkrock", (lean, y, 15.5 + b), (lean + fx * 0.5, y, 9.0 + lift * 0.5), 4.6, 4.2),
            ell("stone", (lean + fx + 0.5, y, 5.2 + lift), (5.8, 5.2, 4.8)),
            ell("trim", (lean + fx + 2.8, y, 3.6 + lift), (3.4, 3.8, 2.6)),
        ]

    # 어두운 허리 관절 + 울퉁불퉁한 고대 화강암 상체 + 깎인 석판 장식
    out += [
        cone("darkrock", (lean, 0, 14.0 + b), (lean + 0.5, 0, 22.0 + b), 9.4, 11.4),
        ell("stone", (lean + 0.5, 0, 30.2 + b), (11.2, 13.6, 10.2)),
        # 가슴 위쪽 고대 석판 테두리(밝은 화강암 대비)
        ell("trim", (lean + 3.2, 0, 36.8 + b), (9.2, 11.2, 3.4)),
        # 등쪽 거대 돌출 암봉 2개
        cap("stone", (lean - 6.5, 4.5, 28.0 + b), (lean - 10.5, 6.2, 40.5 + b), 5.6, 3.4),
        cap("stone", (lean - 6.5, -4.5, 28.0 + b), (lean - 9.8, -5.8, 38.5 + b), 5.2, 3.2),
        # 양쪽 거대 울퉁불퉁 어깨 바위 + 석판 테두리
        ell("stone", (lean, 14.5, 36.2 + b), (7.2, 6.8, 6.6)),
        ell("stone", (lean, -14.5, 36.2 + b), (7.2, 6.8, 6.6)),
        ell("trim", (lean + 2.0, 15.2, 33.8 + b), (5.2, 5.0, 2.4)),
        ell("trim", (lean + 2.0, -15.2, 33.8 + b), (5.2, 5.0, 2.4)),
        # 풍성한 이끼 + 늘어진 덩굴 (채도·명도 경계 강화!)
        ell("moss", (lean - 1.2, 14.2, 41.6 + b), (6.2, 5.8, 2.6)),
        ell("moss", (lean - 1.2, -14.2, 41.6 + b), (5.8, 5.5, 2.5)),
        ell("moss", (lean - 8.8, 5.2, 41.2 + b), (4.6, 4.4, 2.2)),
        cap("moss", (lean + 2.0, 16.5, 40.5 + b), (lean + 3.8, 17.5, 31.5 + b), 1.6, 0.9),
        cap("moss", (lean - 5.0, -15.5, 40.0 + b), (lean - 6.2, -16.2, 32.0 + b), 1.5, 0.8),
        # 가슴 룬 크리스탈 코어 (어두운 바위 홈 + 밝은 룬 + 백청 핵심)
        ell("darkrock", (lean + 9.6, 0, 29.8 + b), (2.6, 5.2, 5.8)),
        ell("rune", (lean + 11.0, 0, 29.8 + b), (2.2 + core_pulse * 0.4, 3.8 + core_pulse * 0.3, 4.6 + core_pulse * 0.3)),
        ell("glowcore", (lean + 12.2, 0, 29.8 + b), (1.4, 2.0, 2.6)),
        # 어깨 옆 룬 균열
        sph("rune", (lean + 1.5, 20.4, 36.2 + b), 1.5),
        sph("rune", (lean + 1.5, -20.4, 36.2 + b), 1.5),
    ]

    # 거대한 양팔 + 암석 주먹 + 주먹 룬
    l_sh = (lean, 14.5, 32.8 + b)
    r_sh = (lean, -14.5, 32.8 + b)
    l_hand = lh if lh is not None else (lean - lx * 0.7 + 3.0, 16.0, 13.5 + b)
    r_hand = rh if rh is not None else (lean - rx * 0.7 + 3.0, -16.0, 13.5 + b)
    for side, sh, hand in ((1, l_sh, l_hand), (-1, r_sh, r_hand)):
        elbow = toward(sh, hand, 0.46)
        out += [
            cap("darkrock", sh, elbow, 4.2, 3.8),
            cap("stone", elbow, hand, 4.8, 5.8),
            ell("stone", (hand[0] + 1.2, hand[1], hand[2] - 1.0), (6.0, 5.6, 5.8)),
            ell("trim", (hand[0] + 3.2, hand[1] + side * 1.4, hand[2] + 1.8), (3.4, 3.2, 2.6)),
            sph("rune", (hand[0] + 5.6, hand[1] + side * 1.0, hand[2] - 0.5), 1.5),
        ]

    # 고대 석상 머리 + 밝은 이마 석판 + 룬 눈 + 이끼 왕관
    hx, hz = lean + 3.2, 43.4 + b
    out += [
        ell("stone", (hx, 0, hz), (6.8, 7.2, 5.6)),
        ell("trim", (hx + 2.4, 0, hz + 2.2), (5.2, 6.4, 2.0)),
        ell("darkrock", (hx + 4.4, 0, hz + 0.6), (2.6, 5.6, 1.5)),
        ell("moss", (hx - 1.2, 0.8, hz + 5.0), (5.8, 6.0, 2.2)),
        ell("rune", (hx + 6.4, 2.6, hz - 0.4), (1.3, 1.7, 1.2)),
        ell("rune", (hx + 6.4, -2.6, hz - 0.4), (1.3, 1.7, 1.2)),
        sph("glowcore", (hx + 7.2, 2.6, hz - 0.4), 0.7),
        sph("glowcore", (hx + 7.2, -2.6, hz - 0.4), 0.7),
    ]

    if fall:
        out = transform_prims(out, deg_y=fall, dx=fall * 0.18, dz=fall * 0.04, pivot_z=10.0)
    return out


GOLEM_CLIPS = [
    ("Idle", 340, "loop", [
        golem_pose(bob=0.0, core_pulse=0.0),
        golem_pose(bob=-1.0, core_pulse=1.0),
        golem_pose(bob=-0.4, core_pulse=0.4),
    ]),
    ("Walk", 200, "loop", [
        golem_pose(bob=0.0, lx=4.5, rx=-4.5, lean=1.5),
        golem_pose(bob=1.8, lx=0.5, rx=0.5, rl=3.2, lean=2.0),
        golem_pose(bob=0.0, lx=-4.5, rx=4.5, lean=1.5),
        golem_pose(bob=1.8, lx=0.5, rx=0.5, ll=3.2, lean=2.0),
    ]),
    ("Attack", 130, "once", [
        golem_pose(bob=1.5, lean=-3.0, lh=(-2.0, 15.0, 48.0), rh=(-2.0, -15.0, 48.0), core_pulse=1.2),
        golem_pose(bob=0.5, lx=3.0, rx=-2.0, lean=4.0, lh=(14.0, 12.0, 30.0), rh=(14.0, -12.0, 30.0), core_pulse=1.5),
        golem_pose(bob=-3.5, lx=4.0, rx=-2.5, lean=6.5, lh=(17.0, 9.5, 6.5), rh=(17.0, -9.5, 6.5), core_pulse=1.5),
        golem_pose(bob=-1.0, lean=2.0, lh=(8.0, 14.0, 12.0), rh=(8.0, -14.0, 12.0), core_pulse=0.5),
    ]),
    ("Hit", 130, "once", [
        golem_pose(bob=0.5, lean=-3.0, core_pulse=1.0, fall=12),
        golem_pose(bob=0.0, lean=-1.0, core_pulse=0.3, fall=5),
    ]),
    ("Die", 190, "once", [
        golem_pose(bob=-2.0, core_pulse=-0.5, fall=18),
        golem_pose(bob=-4.5, core_pulse=-0.8, fall=48),
        golem_pose(rubble=0.7),
        golem_pose(rubble=1.0),
    ]),
]


# ══════════════════════════════════════════════════════════════════════════════
# 공통 문서 빌더
# ══════════════════════════════════════════════════════════════════════════════

MONSTERS = {
    "goblin": dict(
        label="고블린 정찰병",
        cell=(76, 76),
        origin=(38, 62),
        smooth=1.4,
        contour=3,
        ramps=GOBLIN_RAMPS,
        glow=(),
        clips=GOBLIN_CLIPS,
    ),
    "skeleton": dict(
        label="해골 전사",
        cell=(84, 92),
        origin=(42, 76),
        smooth=1.1,
        contour=3,
        ramps=SKELETON_RAMPS,
        glow=SKELETON_GLOW,
        clips=SKELETON_CLIPS,
    ),
    "wolf": dict(
        label="서리 늑대",
        cell=(84, 72),
        origin=(42, 54),
        smooth=1.5,
        contour=3,
        ramps=WOLF_RAMPS,
        glow=WOLF_GLOW,
        clips=WOLF_CLIPS,
    ),
    "imp": dict(
        label="화염 임프",
        cell=(88, 92),
        origin=(44, 78),
        smooth=1.3,
        contour=3,
        ramps=IMP_RAMPS,
        glow=IMP_GLOW,
        clips=IMP_CLIPS,
    ),
    "golem": dict(
        label="이끼 바위 골렘",
        cell=(104, 108),
        origin=(52, 88),
        smooth=1.2,
        contour=3,
        ramps=GOLEM_RAMPS,
        glow=GOLEM_GLOW,
        clips=GOLEM_CLIPS,
    ),
}


def build_canvas_text(name, spec):
    used = []
    for _, _, _, frames in spec["clips"]:
        for prims in frames:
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
    glow_chars = "".join(ramp_keys[r] for r in spec["glow"] if r in ramp_keys)
    pal.append(f"    {OUTLINE} #120c14")
    if glow_chars:
        pal.append(f"    glow {glow_chars}")
    pal.append("end")

    rim = [k[i] + k[i - 1] for r, k in ramp_keys.items() if r not in spec["glow"] for i in range(1, 5)]
    sel = [c + k[-1] for r, k in ramp_keys.items() for c in k]

    cw, ch = spec["cell"]
    ox, oy = spec["origin"]
    smooth = spec["smooth"]
    contour = spec["contour"]

    lines = [
        "canvas 1",
        f"cell {cw} {ch}",
        "",
        f"// 아이소 8방향 {spec['label']} (고도 {PITCH}°) — tools/iso_monsters.py 가 만든다. 손으로 고치지 말고 생성기를 고친다.",
        "",
        *pal,
        "",
    ]

    for state, _, _, frames in spec["clips"]:
        for k in range(8):
            for i, prims in enumerate(frames):
                lines += [
                    f"frame {state.lower()}_{k}_{i}",
                    f"    model {45 * k} {PITCH} {ox} {oy} smooth {smooth} contour {contour} scale {SCALE}",
                    *["    " + p for p in prims],
                    "    end",
                    f"    outline {OUTLINE}",
                    f"    rim {OUTLINE} -1 -1 " + " ".join(rim),
                    f"    selout {OUTLINE} " + " ".join(sel),
                    "end",
                    "",
                ]

    lines += [
        "sheet",
        "    directions 8",
        "    tinted false",
        "    pixels_per_meter 32",
    ]
    for state, ms, mode, frames in spec["clips"]:
        lines.append(f"    clip {state} {ms} {mode}")
        for k in range(8):
            lines.append("        row " + " ".join(f"{state.lower()}_{k}_{i}" for i in range(len(frames))))
        lines.append("    end")
    lines += [
        "end",
        "",
        "output",
        f"    image ../../WorldEditor/projects/demo/assets/worldcanvas/iso_{name}.png",
        f"    sheet ../../WorldEditor/projects/demo/assets/worldcanvas/iso_{name}.sheet.ron",
        "end",
        "",
    ]
    return "\n".join(lines)


def main():
    targets = sys.argv[1:] or list(MONSTERS.keys())
    for name in targets:
        if name not in MONSTERS:
            sys.exit(f"알 수 없는 몬스터: {name} (가능: {', '.join(MONSTERS)})")
        out = ROOT / "sprites" / f"iso_{name}.canvas"
        out.write_text(build_canvas_text(name, MONSTERS[name]), encoding="utf-8", newline="\n")
        print(out)


if __name__ == "__main__":
    main()
