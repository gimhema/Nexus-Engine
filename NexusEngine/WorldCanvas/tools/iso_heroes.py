"""아이소 8방향 인간 캐릭터 3종 — reference/ 샘플 이미지 분위기 기반 3D 모형 + 서브컬처풍 픽셀 눈 생성기.

    python3 tools/iso_heroes.py                     # 3종 .canvas 전부 생성
    python3 tools/iso_heroes.py blade witch crimson # 지정한 캐릭터만 생성
    worldcanvas build sprites/iso_hero_blade.canvas # → WorldEditor/projects/demo/assets/worldcanvas/iso_hero_blade.png · .sheet.ron

참고(WorldCanvas/reference/) 공통 분위기:
- 흐르는 은발/백발 긴 머리카락(앞머리 + 양볼 옆머리 + 빈틈없이 풍성한 뒷머리)
- 우아한 2.5~2.7등신 판타지 SD 비율, 퍼지는 치마/외투, 선명한 포인트 색과 발광 장식
- 서브컬처풍 픽셀 눈: 3D 얼굴 위에 `mask <피부색>` + `patch` 로 윗속눈썹·3단 그라데이션 홍채·캐치라이트·볼터치를
  각도별(정면·45°·측면) 및 표정별(기본·눈깜빡·피격·사망)로 정밀하게 찍는다(앞머리가 자연스럽게 눈 위를 가림).

캐릭터 3종:
1. blade   — 은발 검희 (reference/229_EV201AAAA.jpg 모티브: 금안·흰청 기모노·벚꽃 핀·시안 발광 링·카타나)
2. witch   — 여행하는 은발 마녀 (reference/2JSMBM... 모티브: 자안·라벤더 안감 큰 마녀 모자·밤보라 로브·가죽 가방·별빛 마법)
3. crimson — 진홍 수정 마도사 (reference/8CEabo... 모티브: 보라-청록 투톤안·흰 드레스·진홍 볼레로·리본 화관·부유 수정)
"""
import math
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from iso8 import cap, ell, f, sph  # noqa: E402
from iso_monsters import box, toward, transform_prims  # noqa: E402
from iso_objhead import POOL, cone  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
PITCH = 30
SCALE = 1.25
OUTLINE = "Z"


# ══════════════════════════════════════════════════════════════════════════════
# 공통 머리(3D) + 서브컬처풍 픽셀 눈(2D mask patch)
# ══════════════════════════════════════════════════════════════════════════════

def anime_head(hz, lean, hair_ramp, hair_sway=0.0):
    """공통 은발 미소녀 3D 머리 — 눈은 3D로 튀어나오지 않게 비워 두고 렌더 뒤 mask+patch로 찍는다."""
    hx = lean + 1.0
    return [
        # 갸름하고 매끈한 얼굴 바탕
        ell("skin", (hx, 0, hz), (9.6, 9.5, 9.6)),
        # 정수리·뒷통수 볼륨
        ell(hair_ramp, (hx - 1.4, 0, hz + 2.6), (10.3, 10.5, 9.5)),
        # 이마 위 부드러운 앞머리 (눈과 볼을 가리지 않도록 이마선 위로 정리)
        ell(hair_ramp, (hx + 4.8, 0, hz + 7.2), (5.0, 8.6, 3.0)),
        cap(hair_ramp, (hx + 7.8, 0.2, hz + 7.0), (hx + 9.2, 0.3, hz + 3.4), 1.6, 0.7),
        cap(hair_ramp, (hx + 6.6, 4.6, hz + 6.6), (hx + 7.6, 5.8, hz + 2.4), 2.0, 0.8),
        cap(hair_ramp, (hx + 6.6, -4.6, hz + 6.6), (hx + 7.6, -5.8, hz + 2.4), 2.0, 0.8),
        # 양볼을 감싸며 어깨 아래로 흐르는 옆머리
        cap(hair_ramp, (hx + 3.2, 8.8, hz + 2.2), (hx + 4.2, 9.2, hz - 11.5), 2.7, 1.1),
        cap(hair_ramp, (hx + 3.2, -8.8, hz + 2.2), (hx + 4.2, -9.2, hz - 11.5), 2.7, 1.1),
        # 빈틈없이 풍성한 뒷머리 바탕 + 결을 살리는 3가닥 레이어
        box(hair_ramp, (hx - 8.4 - hair_sway * 0.15, hair_sway * 0.2, hz - 9.6),
            (1.9, 8.4, 12.0), 0.0, 1.5, -10.0 - hair_sway * 1.2),
        cap(hair_ramp, (hx - 7.8, 0.0, hz + 1.6), (hx - 12.6 - hair_sway * 0.4, hair_sway * 0.5, hz - 24.5), 4.6, 2.2),
        cap(hair_ramp, (hx - 6.8, 5.2, hz + 1.1), (hx - 11.4 - hair_sway * 0.3, 7.6 + hair_sway * 0.4, hz - 22.0), 4.0, 1.9),
        cap(hair_ramp, (hx - 6.8, -5.2, hz + 1.1), (hx - 11.4 - hair_sway * 0.3, -7.6 + hair_sway * 0.4, hz - 22.0), 4.0, 1.9),
    ]


def project_point(p, yaw_deg, ox, oy):
    """model.rs 와 동일한 정사영 투영 — 모형 3D 좌표 → 2D 픽셀 좌표."""
    ry = math.radians(yaw_deg)
    rp = math.radians(PITCH)
    cy, sy = math.cos(ry), math.sin(ry)
    sx = p[0] * cy - p[1] * sy
    sz = (p[0] * sy + p[1] * cy) * math.sin(rp) + p[2] * math.cos(rp)
    return round(ox + sx * SCALE - 0.5), round(oy - sz * SCALE - 0.5)


def fall_point(p, deg_y, dx_mul, dz_mul):
    if not deg_y:
        return p
    a = math.radians(deg_y)
    ca, sa = math.cos(a), math.sin(a)
    x, y, z = p
    return (x * ca - z * sa + dx_mul * sa, y, x * sa + z * ca + dz_mul * sa)


# 트리오브세이비어풍 수채화·인형 눈 패턴 (정면 5×6 + 윗눈꺼풀 그림자, 눈 간격 3px) — 문자 자리표시자:
#   E: 윗·아랫눈꺼풀 부드러운 피부 음영 · L: 따뜻한 다크 엄버 윗속눈썹
#   D: 깊고 짙은 벨벳 동공/상단 홍채 · M: 차분한 회화풍 중단 홍채 · B: 은은한 하단 색감
#   S: 따뜻한 아이보리 흰자(바깥쪽에만 배치해 놀란 눈 방지) · W: 작은 크림빛 캐치라이트 · C: 은은한 볼터치
EYE_PATTERNS = {
    # 정면 (k = 6, 남쪽): 짙고 그윽한 동공 + 바깥쪽 아이보리 흰자 + 부드러운 눈꺼풀 그림자
    "front_open": (
        "~EEE~~~~~EEE~",
        "LLLL~~~~~LLLL",
        "SLWDD~~~DWDLS",
        "SDDMD~~~DMDD" + "S",
        "SMBME~~~EMBMS",
        "~EME~~~~~EME~",
        "C~~~~~~~~~~~C",
    ),
    # 쿨한 아치형 눈매 (은발 검희 정면)
    "front_cool": (
        "~EEE~~~~~EEE~",
        "LLLL~~~~~LLLL",
        "SLWDD~~~DWDLS",
        "SDDMD~~~DMDD" + "S",
        "SMBME~~~EMBMS",
        "~EME~~~~~EME~",
        "C~~~~~~~~~~~C",
    ),
    # 남동 3/4 (k = 7): 가까운 왼쪽 눈 5px + 2px 간격 + 먼 오른쪽 눈 4px
    "se_open": (
        "~EEE~~~EE~~",
        "LLLL~~~LLL~",
        "SLWDD~DWDL~",
        "SDDMD~DMDS~",
        "SMBME~MBMS~",
        "~EME~~~EE~~",
        "C~~~~~~~~~C",
    ),
    # 남서 3/4 (k = 5): 먼 왼쪽 눈 4px + 2px 간격 + 가까운 오른쪽 눈 5px
    "sw_open": (
        "~~EE~~~EEE~",
        "~LLL~~~LLLL",
        "~LDWD~DDWLS",
        "~SDMD~DMDDS",
        "~SMBM~EMBMS",
        "~~EE~~~EME~",
        "C~~~~~~~~~C",
    ),
    # 동쪽 측면 (k = 0, 오른쪽 봄): 4×6 그윽한 측면 눈
    "e_open": (
        "~EE~",
        "LLLL",
        "SWDL",
        "SDMD",
        "SMBM",
        "~EME",
        "C~~~",
    ),
    # 서쪽 측면 (k = 4, 왼쪽 봄): 4×6 그윽한 측면 눈
    "w_open": (
        "~EE~",
        "LLLL",
        "LDWS",
        "DMDS",
        "MBMS",
        "EME~",
        "~~~C",
    ),
    # 눈 감기 / 평온한 깜빡임 / 사망
    "front_blink": (
        "~~~~~~~~~~~~~",
        "~~~~~~~~~~~~~",
        "~EEE~~~~~EEE~",
        "L~~~L~~~L~~~L",
        "~LLL~~~~~LLL~",
        "~~~~~~~~~~~~~",
        "C~~~~~~~~~~~C",
    ),
    "se_blink": (
        "~~~~~~~~~~~",
        "~~~~~~~~~~~",
        "~EEE~~~EE~~",
        "L~~L~~L~~L~",
        "~LL~~~~LL~~",
        "~~~~~~~~~~~",
        "C~~~~~~~~~C",
    ),
    "sw_blink": (
        "~~~~~~~~~~~",
        "~~~~~~~~~~~",
        "~~EE~~~EEE~",
        "~L~~L~~L~~L",
        "~~LL~~~~LL~",
        "~~~~~~~~~~~",
        "C~~~~~~~~~C",
    ),
    "e_blink": (
        "~~~~",
        "~~~~",
        "~EE~",
        "L~~L",
        "~LL~",
        "~~~~",
        "C~~~",
    ),
    "w_blink": (
        "~~~~",
        "~~~~",
        "~EE~",
        "L~~L",
        "~LL~",
        "~~~~",
        "~~~C",
    ),
    # 피격 (> < 표정)
    "front_hit": (
        "~~~~~~~~~~~~~",
        "~L~~~~~~~~~L~",
        "~~LL~~~~~LL~~",
        "~~~L~~~~~L~~~",
        "~~LL~~~~~LL~~",
        "~L~~~~~~~~~L~",
        "C~~~~~~~~~~~C",
    ),
    "se_hit": (
        "~~~~~~~~~~~",
        "~L~~~~~~~L~",
        "~~LL~~~LL~~",
        "~~~L~~~L~~~",
        "~~LL~~~LL~~",
        "~~~~~~~~~~~",
        "C~~~~~~~~~C",
    ),
    "sw_hit": (
        "~~~~~~~~~~~",
        "~L~~~~~~~L~",
        "~~LL~~~LL~~",
        "~~~L~~~L~~~",
        "~~LL~~~LL~~",
        "~~~~~~~~~~~",
        "C~~~~~~~~~C",
    ),
    "e_hit": (
        "~~~~",
        "~L~~",
        "~~LL",
        "~L~~",
        "~~~~",
        "~~~~",
        "C~~~",
    ),
    "w_hit": (
        "~~~~",
        "~~L~",
        "LL~~",
        "~~L~",
        "~~~~",
        "~~~~",
        "~~~C",
    ),
}


def eye_patch_ops(k, meta, ox, oy, skin_keys, eye_chars, style="open"):
    """방향 k 와 표정에 맞춰 피부 마스크 안쪽에 큰 서브컬처풍 픽셀 눈을 찍는 연산 목록을 돌려준다."""
    if k in (1, 2, 3):
        return []

    expr = meta.get("expr", "open")
    fall = meta.get("fall", 0.0)
    if fall >= 45:
        expr = "blink"

    dir_key = {6: "front", 7: "se", 5: "sw", 0: "e", 4: "w"}[k]
    if expr == "open" and dir_key == "front" and style == "cool":
        pat_name = "front_cool"
    else:
        pat_name = f"{dir_key}_{expr}"
    rows = EYE_PATTERNS[pat_name]

    hx = meta["lean"] + 1.0
    hz = meta["hz"]
    # 얼굴 중앙 눈 위치 (큰 6×6 눈이 이마 바로 아래부터 턱 위까지 꽉 차게 배치)
    if k == 0:
        anchor = (hx + 8.4, -2.4, hz + 0.2)
    elif k == 4:
        anchor = (hx + 8.4, 2.4, hz + 0.2)
    elif k == 7:
        anchor = (hx + 9.0, -0.4, hz + 0.2)
    elif k == 5:
        anchor = (hx + 9.0, 0.4, hz + 0.2)
    else:
        anchor = (hx + 9.4, 0.0, hz + 0.2)

    if fall:
        anchor = fall_point(anchor, fall, meta["fall_dx"], meta["fall_dz"])

    cx, cy = project_point(anchor, 45 * k, ox, oy)
    pw, ph = len(rows[0]), len(rows)
    # 3/4·측면은 옆머리 안쪽 피부 중앙에 정확히 들어오도록 가로 미세 보정
    dx_nudge = {6: 0, 7: -2, 5: 2, 0: -2, 4: 2}[k]
    x0 = cx - pw // 2 + dx_nudge
    y0 = cy - ph // 2

    ops = [f"    mask {skin_keys}"]
    for dy, row in enumerate(rows):
        for dx, ch in enumerate(row):
            if ch != "~":
                ops.append(f"        px {x0 + dx} {y0 + dy} {eye_chars[ch]}")
    ops.append("    end")
    return ops


# ══════════════════════════════════════════════════════════════════════════════
# 1. 은발 검희 (iso_hero_blade) — reference/229_EV201AAAA.jpg
# ══════════════════════════════════════════════════════════════════════════════

BLADE_RAMPS = {
    "skin": ("#f8d4bc", 0.075, 8),
    "hair": ("#c4d8f6", 0.095, 9),
    "white": ("#e8eef8", 0.085, 7),
    "blue": ("#3a80c8", 0.10, 9),
    "navy": ("#3c4e78", 0.09, 8),
    "gold": ("#eec04c", 0.10, 8),
    "pink": ("#ec6a9a", 0.095, 9),
    "steel": ("#c0d0e0", 0.11, 6),
    "dark": ("#342c44", 0.07, 6),
    "cyan": ("#4ceeff", 0.07, 6),
}
BLADE_GLOW = ("cyan",)
BLADE_EYES = {
    "E": "#d8a48a",  # 부드러운 눈꺼풀 그림자 (피부와 자연스럽게 이어짐)
    "L": "#422c24",  # 따뜻한 다크 엄버 윗속눈썹
    "D": "#4c321c",  # 깊고 그윽한 밤색-호박 동공/상단 홍채
    "M": "#9e7234",  # 차분한 회화풍 앤틱 골드 중단 홍채
    "B": "#d8b468",  # 은은한 따뜻한 꿀빛 하단 반사
    "S": "#f4ebe2",  # 따뜻한 크림 흰자
    "W": "#fffaf2",  # 은은한 크림 캐치라이트
    "C": "#eba09c",  # 동화풍 복숭아 볼터치
}


def blade_pose(bob=0.0, lx=0.6, rx=-0.6, ll=0.0, rl=0.0, lean=0.0,
               lh=None, rh=None, wa=55.0, sword_aura=0.0, hair_sway=0.0, expr="open", fall=0.0):
    b = bob
    out = []

    for side, fx, lift in ((1, lx, ll), (-1, rx, rl)):
        y = side * 3.0
        hip = (lean, y, 13.5 + b)
        knee = (lean + fx * 0.6, y, 7.6 + lift)
        ankle = (lean + fx, y, 2.6 + lift)
        out += [
            cap("white", hip, knee, 2.2, 1.9),
            cap("navy", knee, ankle, 2.1, 1.8),
            ell("navy", (lean + fx + 1.5, y, 1.8 + lift), (3.8, 2.2, 1.6)),
        ]

    out += [
        cap("white", (lean, 0, 14.5 + b), (lean + 0.4, 0, 27.5 + b), 6.2, 5.2),
        cap("gold", (lean + 4.8, 2.2, 26.8 + b), (lean + 5.6, 0.0, 21.5 + b), 0.9),
        cap("gold", (lean + 4.8, -2.2, 26.8 + b), (lean + 5.6, 0.0, 21.5 + b), 0.9),
        sph("navy", (lean + 5.4, 2.4, 23.2 + b), 1.3),
        ell("navy", (lean, 0, 16.5 + b), (6.8, 6.8, 2.6)),
        ell("gold", (lean, 0, 18.6 + b), (6.5, 6.5, 0.7)),
        cap("blue", (lean + 6.4, 1.2, 15.6 + b), (lean + 7.2, 2.2, 9.5 + b), 1.1, 0.8),
        cap("blue", (lean + 6.4, -1.2, 15.6 + b), (lean + 7.2, -2.2, 9.5 + b), 1.1, 0.8),
        cone("blue", (lean - 0.2, 0, 4.8 + b), (lean, 0, 15.8 + b), 10.8, 6.6),
        box("white", (lean + 5.2, 0, 10.6 + b), (1.0, 3.6, 5.4), 0.0, 0.5, -18.0),
        ell("gold", (lean - 0.2, 0, 6.2 + b), (10.6, 10.6, 0.7)),
        ell("white", (lean - 7.8, 4.2, 17.5 + b), (2.4, 4.2, 3.6)),
        ell("white", (lean - 7.8, -4.2, 17.5 + b), (2.4, 4.2, 3.6)),
        ell("gold", (lean - 9.2, 4.4, 17.5 + b), (1.2, 4.4, 3.8)),
        ell("gold", (lean - 9.2, -4.4, 17.5 + b), (1.2, 4.4, 3.8)),
        sph("navy", (lean - 7.0, 0, 17.5 + b), 2.0),
        cap("dark", (lean - 12.0, 5.8, 16.5 + b), (lean + 6.5, 6.8, 14.0 + b), 1.3, 1.1),
        cap("cyan", (lean - 8.5, 6.6, 16.2 + b), (lean - 2.0, 6.9, 15.4 + b), 0.65),
    ]

    l_sh = (lean, 6.4, 26.2 + b)
    r_sh = (lean, -6.4, 26.2 + b)
    l_hand = lh if lh is not None else (lean - lx * 0.6 + 2.5, 7.6, 17.2 + b)
    r_hand = rh if rh is not None else (lean - rx * 0.6 + 2.8, -7.8, 17.5 + b)

    out += [
        cap("white", l_sh, toward(l_sh, l_hand, 0.78), 2.6, 3.4),
        sph("skin", l_hand, 2.0),
    ]
    r_mid1 = toward(r_sh, r_hand, 0.30)
    r_mid2 = toward(r_sh, r_hand, 0.52)
    out += [
        cap("skin", r_sh, r_hand, 2.0, 1.7),
        sph("dark", r_mid1, 2.3),
        sph("cyan", (r_mid1[0] + 0.5, r_mid1[1] - 0.6, r_mid1[2]), 1.6),
        sph("dark", r_mid2, 2.1),
        sph("cyan", (r_mid2[0] + 0.5, r_mid2[1] - 0.6, r_mid2[2]), 1.4),
        sph("skin", r_hand, 2.0),
    ]

    rad = math.radians(wa)
    dx, dz = math.sin(rad), -math.cos(rad)

    def wp(k):
        return (r_hand[0] + dx * k, r_hand[1], r_hand[2] + dz * k)

    out += [
        cap("dark", wp(-4.2), wp(0.5), 0.9),
        sph("cyan", wp(-1.8), 0.75),
        ell("gold", wp(1.0), (1.8, 1.8, 0.7)),
        cap("steel", wp(1.4), wp(21.5), 1.0, 0.5),
    ]
    if sword_aura > 0.0:
        out += [
            cap("cyan", wp(2.5), wp(22.5), 1.2 + sword_aura * 0.6, 0.6 + sword_aura * 0.4),
            sph("cyan", wp(22.0), 1.6 * sword_aura),
        ]

    hz = 39.2 + b
    out += anime_head(hz, lean, "hair", hair_sway=hair_sway)
    hx = lean + 1.0
    out += [
        sph("pink", (hx + 1.5, -7.8, hz + 8.8), 2.4),
        sph("pink", (hx - 1.2, -8.8, hz + 7.2), 2.0),
        sph("gold", (hx + 2.2, -8.4, hz + 9.0), 0.9),
        cap("navy", (hx - 2.0, -9.2, hz + 6.4), (hx - 4.0, -10.4, hz - 3.5), 1.2, 0.9),
    ]

    if fall:
        a = math.radians(fall)
        out = transform_prims(out, deg_y=fall, dx=22.0 * math.sin(a), dz=8.5 * math.sin(a))
    meta = dict(lean=lean, hz=hz, expr=expr, fall=fall, fall_dx=22.0, fall_dz=8.5)
    return out, meta


BLADE_CLIPS = [
    ("Idle", 290, "loop", [
        blade_pose(bob=0.0, wa=55, hair_sway=0.0),
        blade_pose(bob=-0.6, wa=58, hair_sway=1.8),
        blade_pose(bob=-0.2, wa=52, hair_sway=-1.5, expr="blink"),
    ]),
    ("Walk", 145, "loop", [
        blade_pose(bob=0.0, lx=4.5, rx=-4.5, lean=1.2, wa=60, hair_sway=2.5),
        blade_pose(bob=1.1, lx=0.5, rx=0.5, rl=2.4, lean=1.6, wa=68, hair_sway=4.0),
        blade_pose(bob=0.0, lx=-4.5, rx=4.5, lean=1.2, wa=50, hair_sway=2.0),
        blade_pose(bob=1.1, lx=0.5, rx=0.5, ll=2.4, lean=1.6, wa=56, hair_sway=3.8),
    ]),
    ("Attack", 100, "once", [
        blade_pose(bob=-1.0, lean=-2.5, rh=(-3.5, -8.5, 31.0), lh=(5.0, 5.5, 19.0), wa=205, sword_aura=0.5, hair_sway=-3.0),
        blade_pose(bob=0.5, lx=4.5, rx=-3.0, lean=4.0, rh=(10.5, -6.5, 24.5), lh=(3.0, 7.5, 18.0), wa=110, sword_aura=1.3, hair_sway=5.0),
        blade_pose(bob=-0.6, lx=5.0, rx=-3.0, lean=4.8, rh=(11.5, -2.5, 15.0), wa=65, sword_aura=1.0, hair_sway=6.0),
        blade_pose(bob=0.0, lean=1.2, wa=55, hair_sway=2.0),
    ]),
    ("Cast", 130, "once", [
        blade_pose(bob=0.0, lh=(6.5, 4.0, 21.5), rh=(8.5, -4.5, 21.5), wa=140, sword_aura=0.8),
        blade_pose(bob=-0.5, lh=(7.5, 3.5, 23.5), rh=(9.5, -5.0, 23.5), wa=145, sword_aura=1.5, hair_sway=3.0),
        blade_pose(bob=-0.5, lh=(8.5, 4.5, 24.5), rh=(10.5, -5.5, 24.5), wa=130, sword_aura=1.8, hair_sway=4.5),
        blade_pose(bob=0.0, wa=70, sword_aura=0.6, hair_sway=2.0),
    ]),
    ("Hit", 120, "once", [
        blade_pose(bob=0.5, lean=-2.5, wa=25, expr="hit", fall=14),
        blade_pose(bob=0.0, lean=-0.8, wa=42, expr="hit", fall=5),
    ]),
    ("Die", 165, "once", [
        blade_pose(bob=-1.0, wa=30, expr="hit", fall=22),
        blade_pose(bob=-2.0, wa=15, expr="blink", fall=54),
        blade_pose(bob=-2.5, wa=5, expr="blink", fall=80),
        blade_pose(bob=-2.5, wa=0, expr="blink", fall=90),
    ]),
]


# ══════════════════════════════════════════════════════════════════════════════
# 2. 여행하는 은발 마녀 (iso_hero_witch) — reference/2JSMBM...webp
# ══════════════════════════════════════════════════════════════════════════════

WITCH_RAMPS = {
    "skin": ("#f8d6c2", 0.075, 8),
    "hair": ("#d8d2ee", 0.09, 8),
    "white": ("#eceaf6", 0.08, 6),
    "robe": ("#5c5070", 0.09, 9),
    "violet": ("#987cd8", 0.10, 9),
    "bag": ("#947858", 0.09, 7),
    "gold": ("#f2c852", 0.10, 8),
    "dark": ("#362c44", 0.07, 6),
    "magic": ("#c896ff", 0.07, 8),
}
WITCH_GLOW = ("magic", "gold")
WITCH_EYES = {
    "E": "#d4a08c",  # 부드러운 눈꺼풀 그림자
    "L": "#3c2a38",  # 따뜻한 다크 플럼-세피아 윗속눈썹
    "D": "#3e2f5c",  # 깊고 그윽한 짙은 인디고-플럼 동공/상단 홍채
    "M": "#6d5c9e",  # 차분한 회화풍 스모키 라벤더 중단 홍채
    "B": "#a898cc",  # 은은한 파스텔 라일락 하단 반사
    "S": "#f4ecf0",  # 따뜻한 크림 흰자
    "W": "#fffaf6",  # 은은한 크림 캐치라이트
    "C": "#eca0a6",  # 은은한 볼터치
}


def witch_pose(bob=0.0, lx=0.6, rx=-0.6, ll=0.0, rl=0.0, lean=0.0,
               lh=None, rh=None, orb=0.0, orb_x=0.0, hair_sway=0.0, expr="open", fall=0.0):
    b = bob
    out = []

    for side, fx, lift in ((1, lx, ll), (-1, rx, rl)):
        y = side * 2.9
        hip = (lean, y, 13.5 + b)
        knee = (lean + fx * 0.6, y, 7.6 + lift)
        ankle = (lean + fx, y, 2.8 + lift)
        out += [
            cap("robe", hip, knee, 2.0, 1.7),
            cap("robe", knee, ankle, 1.9, 1.8),
            ell("violet", (lean + fx, y, 4.6 + lift), (2.4, 2.3, 0.8)),
            ell("robe", (lean + fx + 1.4, y, 1.9 + lift), (3.6, 2.2, 1.7)),
        ]

    out += [
        cap("white", (lean + 0.4, 0, 18.0 + b), (lean + 0.4, 0, 27.5 + b), 5.6, 4.8),
        ell("dark", (lean + 4.8, 0, 26.2 + b), (1.4, 2.8, 1.5)),
        ell("robe", (lean + 0.2, 0, 17.5 + b), (6.0, 6.2, 2.4)),
        cone("robe", (lean, 0, 9.2 + b), (lean, 0, 16.5 + b), 9.4, 6.2),
        cone("violet", (lean, 0, 7.8 + b), (lean, 0, 10.6 + b), 10.4, 9.0),
        box("robe", (lean - 6.8, 0, 15.8 + b), (1.0, 9.2, 11.4), 0.0, 0.8, -16.0),
        box("violet", (lean - 5.6, 0, 14.5 + b), (0.8, 8.6, 10.2), 0.0, 0.7, -16.0),
        cap("robe", (lean - 1.5, 6.5, 25.5 + b), (lean - 5.5, 11.2, 7.2 + b), 2.4, 3.2),
        cap("robe", (lean - 1.5, -6.5, 25.5 + b), (lean - 5.5, -11.2, 7.2 + b), 2.4, 3.2),
        box("bag", (lean + 4.6, 4.2, 15.0 + b), (2.2, 4.0, 3.4), 15.0, 0.9),
        cap("bag", (lean + 4.2, -3.5, 26.2 + b), (lean + 5.6, 4.2, 16.5 + b), 0.8),
    ]

    l_sh = (lean, 6.4, 26.0 + b)
    r_sh = (lean, -6.4, 26.0 + b)
    l_hand = lh if lh is not None else (lean - lx * 0.6 + 2.8, 8.4, 17.0 + b)
    r_hand = rh if rh is not None else (lean - rx * 0.6 + 2.8, -8.4, 17.0 + b)
    for sh, hand in ((l_sh, l_hand), (r_sh, r_hand)):
        cuff = toward(sh, hand, 0.78)
        out += [
            cap("robe", sh, cuff, 2.5, 3.6),
            sph("violet", toward(sh, hand, 0.84), 3.2),
            sph("white", toward(sh, hand, 0.90), 2.7),
            sph("skin", hand, 1.9),
        ]

    hz = 39.0 + b
    out += anime_head(hz, lean, "hair", hair_sway=hair_sway)
    hx = lean + 1.0

    # 거대 마녀 모자 (큰 눈이 가리지 않도록 챙 높이를 이마선 위로 쾌적하게 배치)
    hat_z = hz + 9.2
    out += [
        ell("robe", (hx - 0.6, 0, hat_z + 0.6), (17.5, 18.0, 1.4)),
        ell("violet", (hx - 0.6, 0, hat_z - 0.3), (17.0, 17.5, 1.1)),
        cone("robe", (hx - 0.6, 0, hat_z + 1.0), (hx - 1.8, 0, hat_z + 12.0), 9.6, 4.2),
        cap("robe", (hx - 1.8, 0, hat_z + 11.5), (hx - 8.2, -3.5, hat_z + 15.8), 4.0, 1.0),
        ell("violet", (hx - 0.8, 0, hat_z + 3.2), (9.4, 9.4, 1.3)),
        ell("violet", (hx - 1.2, 0, hat_z + 6.4), (7.6, 7.6, 1.1)),
        cap("gold", (hx - 8.2, -3.5, hat_z + 15.2), (hx - 8.8, -4.0, hat_z + 10.6), 0.45),
        sph("gold", (hx - 8.8, -4.0, hat_z + 9.2), 1.9),
    ]

    if orb > 0.0:
        ox = lean + 12.0 + orb_x
        oz = 23.0 + b
        out += [
            sph("magic", (ox, 0, oz), orb),
            sph("gold", (ox + 0.5, 0, oz + 0.3), orb * 0.54),
            ell("magic", (ox, 0, oz), (orb * 1.55, orb * 1.55, 0.8)),
            sph("gold", (ox + orb * 1.3, orb * 0.8, oz + 1.2), 1.0),
            sph("gold", (ox - orb * 0.8, -orb * 1.1, oz - 1.0), 0.9),
        ]

    if fall:
        a = math.radians(fall)
        out = transform_prims(out, deg_y=fall, dx=26.0 * math.sin(a), dz=10.0 * math.sin(a))
    meta = dict(lean=lean, hz=hz, expr=expr, fall=fall, fall_dx=26.0, fall_dz=10.0)
    return out, meta


WITCH_CLIPS = [
    ("Idle", 300, "loop", [
        witch_pose(bob=0.0, hair_sway=0.0),
        witch_pose(bob=-0.6, hair_sway=1.8),
        witch_pose(bob=-0.2, hair_sway=-1.5, expr="blink"),
    ]),
    ("Walk", 150, "loop", [
        witch_pose(bob=0.0, lx=4.4, rx=-4.4, lean=1.0, hair_sway=2.5),
        witch_pose(bob=1.1, lx=0.5, rx=0.5, rl=2.4, lean=1.4, hair_sway=3.8),
        witch_pose(bob=0.0, lx=-4.4, rx=4.4, lean=1.0, hair_sway=2.0),
        witch_pose(bob=1.1, lx=0.5, rx=0.5, ll=2.4, lean=1.4, hair_sway=3.5),
    ]),
    ("Attack", 110, "once", [
        witch_pose(bob=-0.5, lean=-1.5, rh=(3.5, -9.0, 26.0), orb=2.2, orb_x=-1.5),
        witch_pose(bob=0.4, lean=2.5, rh=(11.5, -5.5, 23.5), orb=4.0, orb_x=3.5, hair_sway=3.5),
        witch_pose(bob=0.0, lean=3.0, rh=(12.0, -4.5, 22.0), orb=3.2, orb_x=7.5, hair_sway=4.0),
        witch_pose(bob=0.0, lean=0.8, hair_sway=1.5),
    ]),
    ("Cast", 135, "once", [
        witch_pose(bob=0.2, lh=(7.0, 5.2, 23.0), rh=(7.0, -5.2, 23.0), orb=2.6),
        witch_pose(bob=0.8, lh=(8.2, 4.5, 25.5), rh=(8.2, -4.5, 25.5), orb=4.4, hair_sway=3.0),
        witch_pose(bob=1.0, lh=(9.0, 6.0, 26.5), rh=(9.0, -6.0, 26.5), orb=5.4, orb_x=2.5, hair_sway=4.5),
        witch_pose(bob=0.2, lh=(6.5, 6.5, 22.0), rh=(6.5, -6.5, 22.0), orb=2.4, orb_x=4.5, hair_sway=2.0),
    ]),
    ("Hit", 120, "once", [
        witch_pose(bob=0.5, lean=-2.5, expr="hit", fall=14),
        witch_pose(bob=0.0, lean=-0.8, expr="hit", fall=5),
    ]),
    ("Die", 165, "once", [
        witch_pose(bob=-1.0, expr="hit", fall=22),
        witch_pose(bob=-2.0, expr="blink", fall=52),
        witch_pose(bob=-2.5, expr="blink", fall=78),
        witch_pose(bob=-2.5, expr="blink", fall=88),
    ]),
]


# ══════════════════════════════════════════════════════════════════════════════
# 3. 진홍 수정 마도사 (iso_hero_crimson) — reference/8CEabo...webp
# ══════════════════════════════════════════════════════════════════════════════

CRIMSON_RAMPS = {
    "skin": ("#f8d4be", 0.075, 8),
    "hair": ("#ccdcdc", 0.095, 8),
    "white": ("#eceef4", 0.085, 6),
    "crimson": ("#dc2c6a", 0.10, 9),
    "teal": ("#268a9e", 0.095, 8),
    "gold": ("#eec252", 0.10, 8),
    "dark": ("#42344a", 0.08, 7),
    "ruby": ("#ff3e64", 0.08, 8),
    "shard": ("#ffe2ee", 0.06, 6),
}
CRIMSON_GLOW = ("ruby", "shard")
CRIMSON_EYES = {
    "E": "#d6a08a",  # 부드러운 눈꺼풀 그림자
    "L": "#442830",  # 따뜻한 다크 버건디-세피아 윗속눈썹
    "D": "#3e345c",  # 깊고 그윽한 플럼-인디고 동공/상단 홍채
    "M": "#6a72a8",  # 차분한 회화풍 페리윙클 중단 홍채
    "B": "#84b8be",  # 은은한 앤틱 청록 하단 반사
    "S": "#f4ecec",  # 따뜻한 크림 흰자
    "W": "#fffaf6",  # 은은한 크림 캐치라이트
    "C": "#ee9ea4",  # 장밋빛 볼터치
}


def crimson_pose(bob=0.0, lx=0.6, rx=-0.6, ll=0.0, rl=0.0, lean=0.0,
                 lh=None, rh=None, crys_scale=1.0, crys_off=(0.0, 0.0, 0.0),
                 shard_ang=0.0, hair_sway=0.0, expr="open", fall=0.0):
    b = bob
    out = []

    for side, fx, lift in ((1, lx, ll), (-1, rx, rl)):
        y = side * 2.9
        hip = (lean, y, 13.5 + b)
        knee = (lean + fx * 0.6, y, 7.6 + lift)
        ankle = (lean + fx, y, 2.8 + lift)
        out += [
            cap("skin", hip, knee, 2.0, 1.7),
            cap("white", knee, ankle, 1.9, 1.7),
            ell("dark", (lean + fx + 1.4, y, 1.9 + lift), (3.5, 2.1, 1.6)),
            sph("crimson", (lean + fx + 1.0, y, 3.6 + lift), 1.2),
        ]

    out += [
        cap("white", (lean + 0.2, 0, 15.0 + b), (lean + 0.4, 0, 27.0 + b), 6.0, 5.0),
        cone("white", (lean, 0, 6.2 + b), (lean, 0, 16.0 + b), 10.6, 6.0),
        ell("crimson", (lean + 0.4, 0, 28.4 + b), (4.6, 4.8, 1.4)),
        ell("white", (lean + 4.8, 0, 27.2 + b), (1.3, 2.6, 1.2)),
        cap("gold", (lean + 5.2, 0, 26.8 + b), (lean + 5.8, 0, 21.8 + b), 0.7),
        ell("dark", (lean + 6.0, 0, 19.6 + b), (1.4, 1.8, 2.6)),
        ell("crimson", (lean, 0, 17.6 + b), (6.4, 6.6, 1.6)),
        ell("crimson", (lean - 1.2, 0, 26.4 + b), (5.8, 7.6, 3.2)),
        box("crimson", (lean - 6.6, 0, 17.5 + b), (0.9, 7.4, 9.2), 0.0, 0.7, -14.0),
        box("teal", (lean - 5.6, 0, 16.5 + b), (0.7, 6.8, 8.2), 0.0, 0.6, -14.0),
    ]

    l_sh = (lean, 6.5, 26.2 + b)
    r_sh = (lean, -6.5, 26.2 + b)
    l_hand = lh if lh is not None else (lean + 5.8, 9.2, 22.8 + b)
    r_hand = rh if rh is not None else (lean - rx * 0.6 + 1.8, -7.8, 16.5 + b)

    out += [
        cap("crimson", l_sh, toward(l_sh, l_hand, 0.45), 2.3, 2.8),
        cap("teal", toward(l_sh, l_hand, 0.35), toward(l_sh, l_hand, 0.55), 2.2, 2.4),
        cap("skin", toward(l_sh, l_hand, 0.40), toward(l_sh, l_hand, 0.78), 1.8, 1.5),
        cap("dark", toward(l_sh, l_hand, 0.75), l_hand, 1.6, 1.5),
        sph("dark", l_hand, 1.8),
    ]
    out += [
        cap("crimson", r_sh, toward(r_sh, r_hand, 0.62), 2.4, 3.4),
        cap("teal", toward(r_sh, r_hand, 0.50), toward(r_sh, r_hand, 0.72), 2.2, 2.8),
        cap("skin", toward(r_sh, r_hand, 0.55), r_hand, 1.7, 1.5),
        sph("teal", toward(r_sh, r_hand, 0.88), 1.7),
        sph("skin", r_hand, 1.8),
    ]

    if crys_scale > 0.0:
        cx = l_hand[0] + 1.6 + crys_off[0]
        cy = l_hand[1] + 2.2 + crys_off[1]
        cz = l_hand[2] + 8.4 + crys_off[2]
        out += [
            cone("ruby", (cx, cy, cz), (cx, cy, cz + 4.6 * crys_scale), 2.3 * crys_scale, 0.2),
            cone("ruby", (cx, cy, cz), (cx, cy, cz - 4.6 * crys_scale), 2.3 * crys_scale, 0.2),
            sph("shard", (cx + 0.5, cy, cz + 0.5), 1.2 * crys_scale),
        ]
        for j in range(4):
            ang = math.radians(shard_ang + 90 * j)
            r_orb = 4.8 * crys_scale
            sx = cx + math.cos(ang) * r_orb
            sy = cy + math.sin(ang) * r_orb
            sz = cz + math.sin(ang * 2.0) * 1.4
            out.append(sph("shard", (sx, sy, sz), 0.85 * crys_scale))

    hz = 39.2 + b
    out += anime_head(hz, lean, "hair", hair_sway=hair_sway)
    hx = lean + 1.0
    out += [
        ell("crimson", (hx + 0.2, 0, hz + 7.2), (9.0, 10.0, 1.4)),
        sph("teal", (hx + 4.8, 5.2, hz + 8.4), 1.7),
        sph("teal", (hx + 6.0, 0.0, hz + 9.2), 1.7),
        sph("teal", (hx + 4.8, -5.2, hz + 8.4), 1.7),
        sph("crimson", (hx - 8.8, 0.0, hz + 5.4), 2.6),
        ell("crimson", (hx - 9.2, 5.4, hz + 5.6), (2.4, 4.8, 3.2)),
        ell("crimson", (hx - 9.2, -5.4, hz + 5.6), (2.4, 4.8, 3.2)),
        sph("ruby", (hx + 1.8, 8.8, hz - 4.2), 1.0),
        sph("ruby", (hx + 1.8, -8.8, hz - 4.2), 1.0),
    ]

    if fall:
        a = math.radians(fall)
        out = transform_prims(out, deg_y=fall, dx=26.0 * math.sin(a), dz=10.0 * math.sin(a))
    meta = dict(lean=lean, hz=hz, expr=expr, fall=fall, fall_dx=26.0, fall_dz=10.0)
    return out, meta


CRIMSON_CLIPS = [
    ("Idle", 280, "loop", [
        crimson_pose(bob=0.0, crys_off=(0, 0, 0.0), shard_ang=0, hair_sway=0.0),
        crimson_pose(bob=-0.5, crys_off=(0, 0, 1.4), shard_ang=30, hair_sway=1.8),
        crimson_pose(bob=-0.2, crys_off=(0, 0, 0.6), shard_ang=60, hair_sway=-1.5, expr="blink"),
    ]),
    ("Walk", 150, "loop", [
        crimson_pose(bob=0.0, lx=4.4, rx=-4.4, lean=1.0, shard_ang=0, hair_sway=2.5),
        crimson_pose(bob=1.1, lx=0.5, rx=0.5, rl=2.4, lean=1.4, crys_off=(0, 0, 1.0), shard_ang=45, hair_sway=3.8),
        crimson_pose(bob=0.0, lx=-4.4, rx=4.4, lean=1.0, shard_ang=90, hair_sway=2.0),
        crimson_pose(bob=1.1, lx=0.5, rx=0.5, ll=2.4, lean=1.4, crys_off=(0, 0, 1.0), shard_ang=135, hair_sway=3.5),
    ]),
    ("Attack", 105, "once", [
        crimson_pose(bob=-0.4, lean=-1.5, lh=(2.0, 9.0, 25.0), crys_scale=1.2, shard_ang=20),
        crimson_pose(bob=0.5, lean=2.8, lh=(10.5, 4.5, 24.0), crys_scale=1.5, crys_off=(5.5, -2.5, -2.0), shard_ang=70, hair_sway=4.0),
        crimson_pose(bob=0.0, lean=3.0, lh=(11.0, 4.0, 22.5), crys_scale=1.2, crys_off=(8.5, -3.5, -2.5), shard_ang=120, hair_sway=4.5),
        crimson_pose(bob=0.0, lean=0.8, crys_scale=1.0, shard_ang=160, hair_sway=1.5),
    ]),
    ("Cast", 130, "once", [
        crimson_pose(bob=0.2, lh=(6.5, 5.2, 24.5), rh=(6.5, -5.2, 24.5), crys_scale=1.2, crys_off=(2.5, -5.0, 1.5), shard_ang=0),
        crimson_pose(bob=0.8, lh=(7.5, 4.5, 26.5), rh=(7.5, -4.5, 26.5), crys_scale=1.6, crys_off=(3.5, -4.5, 3.0), shard_ang=45, hair_sway=3.0),
        crimson_pose(bob=1.0, lh=(8.5, 5.8, 27.5), rh=(8.5, -5.8, 27.5), crys_scale=1.9, crys_off=(4.0, -5.5, 3.5), shard_ang=90, hair_sway=4.5),
        crimson_pose(bob=0.2, lh=(6.5, 7.0, 24.0), crys_scale=1.2, crys_off=(2.0, -2.0, 1.5), shard_ang=135, hair_sway=2.0),
    ]),
    ("Hit", 120, "once", [
        crimson_pose(bob=0.5, lean=-2.5, crys_scale=0.8, expr="hit", fall=14),
        crimson_pose(bob=0.0, lean=-0.8, crys_scale=0.9, expr="hit", fall=5),
    ]),
    ("Die", 165, "once", [
        crimson_pose(bob=-1.0, crys_scale=0.7, expr="hit", fall=22),
        crimson_pose(bob=-2.0, crys_scale=0.4, expr="blink", fall=52),
        crimson_pose(bob=-2.5, crys_scale=0.0, expr="blink", fall=78),
        crimson_pose(bob=-2.5, crys_scale=0.0, expr="blink", fall=88),
    ]),
]


# ══════════════════════════════════════════════════════════════════════════════
# 공통 문서 빌더
# ══════════════════════════════════════════════════════════════════════════════

HEROES = {
    "blade": dict(
        label="은발 검희",
        cell=(104, 116),
        origin=(52, 94),
        smooth=1.3,
        contour=3,
        ramps=BLADE_RAMPS,
        glow=BLADE_GLOW,
        eyes=BLADE_EYES,
        eye_style="cool",
        clips=BLADE_CLIPS,
    ),
    "witch": dict(
        label="여행하는 은발 마녀",
        cell=(112, 124),
        origin=(56, 100),
        smooth=1.3,
        contour=3,
        ramps=WITCH_RAMPS,
        glow=WITCH_GLOW,
        eyes=WITCH_EYES,
        eye_style="open",
        clips=WITCH_CLIPS,
    ),
    "crimson": dict(
        label="진홍 수정 마도사",
        cell=(104, 116),
        origin=(52, 94),
        smooth=1.3,
        contour=3,
        ramps=CRIMSON_RAMPS,
        glow=CRIMSON_GLOW,
        eyes=CRIMSON_EYES,
        eye_style="open",
        clips=CRIMSON_CLIPS,
    ),
}


def build_canvas_text(name, spec):
    used = []
    for _, _, _, frames in spec["clips"]:
        for prims, _ in frames:
            for line in prims:
                r = line.split()[1]
                if r not in used:
                    used.append(r)

    keys = iter(POOL)
    ramp_keys = {r: "".join(next(keys) for _ in range(5)) for r in used}
    # 눈·눈꺼풀·볼터치 전용 팔레트 문자 8개 할당
    eye_chars = {slot: next(keys) for slot in ("E", "L", "D", "M", "B", "S", "W", "C")}

    pal = ["palette"]
    for r, k in ramp_keys.items():
        base, step, hue = spec["ramps"][r]
        pal.append(f"    ramp {r} {k} from {base} at 1 step {step} hue {hue}")
    for slot, ch in eye_chars.items():
        pal.append(f"    {ch} {spec['eyes'][slot]}")
    glow_chars = "".join(ramp_keys[r] for r in spec["glow"] if r in ramp_keys)
    pal.append(f"    {OUTLINE} #120c14")
    if glow_chars:
        pal.append(f"    glow {glow_chars}")
    pal.append("end")

    rim = [k[i] + k[i - 1] for r, k in ramp_keys.items() if r not in spec["glow"] for i in range(1, 5)]
    sel = [c + k[-1] for r, k in ramp_keys.items() for c in k]
    skin_keys = ramp_keys["skin"]

    cw, ch = spec["cell"]
    ox, oy = spec["origin"]
    smooth = spec["smooth"]
    contour = spec["contour"]

    lines = [
        "canvas 1",
        f"cell {cw} {ch}",
        "",
        f"// 아이소 8방향 {spec['label']} (고도 {PITCH}°) — tools/iso_heroes.py 가 만든다. 손으로 고치지 말고 생성기를 고친다.",
        "",
        *pal,
        "",
    ]

    for state, _, _, frames in spec["clips"]:
        for k in range(8):
            for i, (prims, meta) in enumerate(frames):
                eyes = eye_patch_ops(k, meta, ox, oy, skin_keys, eye_chars, style=spec["eye_style"])
                lines += [
                    f"frame {state.lower()}_{k}_{i}",
                    f"    model {45 * k} {PITCH} {ox} {oy} smooth {smooth} contour {contour} scale {SCALE}",
                    *["    " + p for p in prims],
                    "    end",
                    f"    outline {OUTLINE}",
                    f"    rim {OUTLINE} -1 -1 " + " ".join(rim),
                    f"    selout {OUTLINE} " + " ".join(sel),
                    *eyes,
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
        f"    image ../../WorldEditor/projects/demo/assets/worldcanvas/iso_hero_{name}.png",
        f"    sheet ../../WorldEditor/projects/demo/assets/worldcanvas/iso_hero_{name}.sheet.ron",
        "end",
        "",
    ]
    return "\n".join(lines)


def main():
    targets = sys.argv[1:] or list(HEROES.keys())
    for name in targets:
        if name not in HEROES:
            sys.exit(f"알 수 없는 캐릭터: {name} (가능: {', '.join(HEROES)})")
        out = ROOT / "sprites" / f"iso_hero_{name}.canvas"
        out.write_text(build_canvas_text(name, HEROES[name]), encoding="utf-8", newline="\n")
        print(out)


if __name__ == "__main__":
    main()
