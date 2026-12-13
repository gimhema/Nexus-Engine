"""아이소 8방향 스타팅 종족 3종 — 3D 모형(`model` 블록)으로 찍는 스프라이트 시트 생성기.

    python3.11 tools/iso_starters.py                        # 3종 .canvas 전부 생성
    python3.11 tools/iso_starters.py human_m troll dragonkin # 지정한 종족만 생성
    worldcanvas build sprites/iso_human_m.canvas            # → WorldEditor/assets/worldcanvas/iso_human_m.{png,sheet.ron}

규칙은 tools/iso_objhead.py · tools/iso_monsters.py 와 같다:
- 모형 공간: 1 = 1픽셀(÷ SCALE), Z-up, 캐릭터는 +X 를 보고 왼쪽이 +Y, 원점은 발밑.
- 방향 k 는 화면 기준 45°×k (엔진 `direction_index` 순서: 동·북동·북·북서·서·남서·남·남동).
- 고도(pitch) 30° 아이소메트릭, `SCALE = 1.25`, `pixels_per_meter 32`.
- 퀄리티 기준: 오브젝트헤드 캐릭터(`iso_obj_*`)와 동일한 5단계 램프·색 외곽선(`selout`)·빛받이 테두리(`rim`)·`blend material`.

스타팅 종족 3종 (노멀 기본 복장, 대기·걷기·공격):
1. human_m   — 인간 (남성): 단정한 갈색 짧은 머리, 담백한 슬레이트 튜닉·가죽 허리띠·바지·장화, 정권 지르기
2. troll     — 트롤: 다부지고 구부정한 청록 피부, 엄니·긴 뾰족귀·붉은 모히칸, 소박한 가죽 요대·붕대, 묵직한 주먹 내려치기
3. dragonkin — 용인: 적갈색 비늘·모래금빛 복부 판·굽은 검은 뿔·균형 잡는 긴 꼬리, 간소한 허리천·가죽 띠, 날카로운 발톱 베기
"""
import math
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from iso8 import cap, ell, f, sph  # noqa: E402
from iso_monsters import box  # noqa: E402
from iso_objhead import POOL, cone  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
PITCH = 30
SCALE = 1.25
OUTLINE = "Z"


def rib(ramp, p0, p1, p2, r0, r1):
    """3D 2차 베지어 테이퍼 곡선 (뿔·엄니·꼬리·머리카락 가닥)."""
    return f"    ribbon {ramp} {' '.join(map(f, (*p0, *p1, *p2, r0, r1)))}"


def rot_z(pt, deg, pivot=(0.0, 0.0, 0.0)):
    """Z축(수직 축) 중심 회전 — 몸통 비틀기와 공격 스윙용."""
    if not deg:
        return pt
    rad = math.radians(deg)
    c, s = math.cos(rad), math.sin(rad)
    dx, dy = pt[0] - pivot[0], pt[1] - pivot[1]
    return (pivot[0] + dx * c - dy * s, pivot[1] + dx * s + dy * c, pt[2])


def add3(a, b):
    return (a[0] + b[0], a[1] + b[1], a[2] + b[2])


def lerp3(a, b, t):
    return (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t)


# ══════════════════════════════════════════════════════════════════════════════
# 1. 인간 남성 (iso_human_m) — 노멀 스타팅 복장
# ══════════════════════════════════════════════════════════════════════════════

HUMAN_RAMPS = {
    "skin":    ("#efc29e", 0.075, 8),   # 따뜻한 자연 피부
    "hair":    ("#7e4e30", 0.095, 9),   # 단정한 밤색 머리
    "tunic":   ("#5c7ea0", 0.095, 8),   # 담백한 슬레이트 블루 스타팅 튜닉
    "linen":   ("#ddd2bc", 0.075, 6),   # 소박한 린넨 깃·소매 끝
    "pants":   ("#524a48", 0.085, 7),   # 어두운 회갈색 바지
    "leather": ("#7c4e30", 0.090, 7),   # 가죽 허리띠·장화
    "brass":   ("#d4a448", 0.100, 8),   # 작은 놋쇠 버클
}
HUMAN_EYE = ("#281c36", "#140c1c")


def human_pose(
    bob=0.0,
    lx=0.6,
    rx=-0.6,
    ll=0.0,
    rl=0.0,
    lean=0.0,
    twist=0.0,
    l_hand=None,
    r_hand=None,
    l_elbow=None,
    r_elbow=None,
    head_turn=0.0,
):
    """인간 남성 체형 (~52유닛, 넓은 어깨·슬림한 허리 V라인의 건장한 성인 비례)."""
    b = bob
    out = []

    def ub(pt):
        """상체 좌표에 전경(lean)과 몸통 비틀기(twist) 적용."""
        p = (pt[0] + lean, pt[1], pt[2] + b)
        return rot_z(p, twist, (lean, 0.0, 16.5 + b))

    # ── 다리 · 장화 (살짝 길고 탄탄한 다리, 왼발 +Y, 오른발 -Y)
    for side, fx, lift in ((1, lx, ll), (-1, rx, rl)):
        y = side * 3.6
        hip = (lean * 0.2, y, 15.6 + b)
        knee = (fx * 0.55 + 0.6, y, 9.0 + lift * 0.7)
        ankle = (fx, y, 3.2 + lift)
        out += [
            cap("pants", hip, knee, 3.0, 2.55),
            cap("leather", (fx * 0.82 + 0.2, y, 8.2 + lift * 0.8), ankle, 2.75, 2.45),
            ell("leather", (fx + 1.8, y, 2.1 + lift), (4.4, 2.65, 2.2)),
        ]

    # ── 몸통 (넓은 가슴·어깨에서 슬림하게 떨어지는 V라인 튜닉 + 단정한 허리띠 + 린넨 깃)
    pelvis = ub((0.0, 0.0, 15.6))
    chest = ub((0.5, 0.0, 28.8))
    hem_bot = ub((0.0, 0.0, 13.8))
    hem_top = ub((0.0, 0.0, 17.4))
    out += [
        # 아래(허리 6.2)는 슬림하고 위(흉곽 7.6)는 건장한 역삼각 몸통
        cap("tunic", pelvis, chest, 6.2, 7.6),
        # 흉곽 좌우 폭을 살리는 건장한 가슴판
        ell("tunic", ub((0.8, 0.0, 27.6)), (5.6, 8.2, 4.6)),
        # 퍼지지 않고 깔끔하게 떨어지는 튜닉 밑단
        cone("tunic", hem_bot, hem_top, 6.7, 6.4),
        # 각 잡힌 건장한 남성 어깨
        ell("tunic", ub((0.3, 6.8, 28.6)), (4.4, 3.9, 3.5)),
        ell("tunic", ub((0.3, -6.8, 28.6)), (4.4, 3.9, 3.5)),
        # 슬림한 허리에 꼭 맞는 가죽 벨트 + 작은 버클
        ell("leather", ub((0.0, 0.0, 17.6)), (7.2, 7.2, 1.55)),
        sph("brass", ub((7.2, 0.0, 17.6)), 1.35),
        # 목 깃 (소박한 린넨 셔츠 깃) + 튼튼한 목
        ell("linen", ub((0.7, 0.0, 30.8)), (5.6, 6.0, 1.8)),
        cap("linen", ub((2.8, 0.0, 31.0)), ub((5.6, 0.0, 28.8)), 2.7, 1.4),
        cap("skin", ub((0.5, 0.0, 30.8)), ub((0.6, 0.0, 34.4)), 3.3, 3.0),
    ]

    # ── 팔 (넓은 어깨에서 떨어지는 탄탄한 팔뚝 + 걷은 소매 + 주먹)
    for side, fx, hand_ov, elbow_ov in (
        (1, -lx * 0.78, l_hand, l_elbow),
        (-1, -rx * 0.78, r_hand, r_elbow),
    ):
        sh = ub((0.3, side * 9.0, 28.4))
        if hand_ov is not None:
            hd = ub(hand_ov)
        else:
            hd = ub((fx + 1.2, side * 9.6, 17.2))
        if elbow_ov is not None:
            el = ub(elbow_ov)
        else:
            el = lerp3(sh, hd, 0.46)
            el = (el[0] - 0.9, el[1] + side * 0.6, el[2] + 0.5)
        cuff = lerp3(sh, el, 0.80)
        out += [
            cap("tunic", sh, cuff, 3.0, 2.55),
            sph("linen", cuff, 2.6),
            cap("skin", cuff, el, 2.35, 2.25),
            cap("skin", el, hd, 2.25, 2.0),
            sph("skin", hd, 2.45),
        ]

    # ── 머리 (기존보다 살짝 작고 다부진 턱선으로 건장한 성인 등신 구현)
    hc = ub((0.8, 0.0, 41.2))
    hyaw = twist + head_turn

    def hp(dx, dy, dz):
        return add3(hc, rot_z((dx, dy, dz), hyaw))

    out += [
        # 두상 + 살짝 각진 남성 턱선
        ell("skin", hc, (8.4, 8.1, 8.6)),
        ell("skin", hp(2.0, 0.0, -4.6), (5.0, 5.2, 3.2)),
        # 양귀 + 단정한 코
        ell("skin", hp(-0.2, 8.1, -0.6), (1.6, 1.4, 2.3)),
        ell("skin", hp(-0.2, -8.1, -0.6), (1.6, 1.4, 2.3)),
        sph("skin", hp(8.1, 0.0, -1.6), 0.95),
        # 단정한 짧은 남성 헤어 (정수리·뒷머리 + 앞머리 + 구레나룻)
        ell("hair", hp(-1.3, 0.0, 2.5), (8.9, 8.9, 8.0)),
        ell("hair", hp(-3.2, 0.0, -1.3), (7.1, 8.3, 6.2)),
        ell("hair", hp(4.5, 0.0, 5.5), (4.4, 7.5, 2.8)),
        rib("hair", hp(6.0, -3.0, 6.8), hp(7.8, -1.2, 4.8), hp(8.1, 0.5, 2.6), 1.9, 0.75),
        rib("hair", hp(5.6, 2.6, 6.6), hp(7.2, 4.2, 4.6), hp(7.2, 5.4, 2.4), 1.8, 0.75),
        # 구레나룻·옆머리
        cap("hair", hp(2.4, 7.6, 3.6), hp(1.9, 7.8, -0.8), 1.95, 1.05),
        cap("hair", hp(2.4, -7.6, 3.6), hp(1.9, -7.8, -0.8), 1.95, 1.05),
        # 정수리 머릿결 가닥
        rib("hair", hp(0.9, 1.0, 9.2), hp(-1.4, 2.1, 11.0), hp(-4.1, 2.4, 10.0), 1.95, 0.65),
        rib("hair", hp(-1.6, -1.6, 9.0), hp(-4.0, -2.3, 10.4), hp(-6.4, -2.1, 8.2), 1.8, 0.65),
        # 눈썹 (또렷한 남성 인상)
        cap("hair", hp(7.4, 1.5, 1.9), hp(6.6, 4.1, 2.1), 0.68, 0.52),
        cap("hair", hp(7.4, -1.5, 1.9), hp(6.6, -4.1, 2.1), 0.68, 0.52),
        # 눈 (측면 돌출 없이 또렷하게)
        ell("eye", hp(7.4, 2.8, -0.5), (0.7, 1.15, 1.75)),
        ell("eye", hp(7.4, -2.8, -0.5), (0.7, 1.15, 1.75)),
    ]
    return out


HUMAN_CLIPS = [
    ("Idle", 250, "loop", [
        human_pose(bob=0.0, lx=0.6, rx=-0.6),
        human_pose(bob=0.5, lx=0.6, rx=-0.6, lean=0.2),
        human_pose(bob=0.8, lx=0.6, rx=-0.6, lean=0.3),
        human_pose(bob=0.4, lx=0.6, rx=-0.6, lean=0.1),
    ]),
    ("Walk", 145, "loop", [
        human_pose(bob=0.0, lx=5.2, rx=-5.2, lean=0.9, twist=-6.5),
        human_pose(bob=1.1, lx=0.6, rx=0.6, rl=2.7, lean=1.1, twist=0.0),
        human_pose(bob=0.0, lx=-5.2, rx=5.2, lean=0.9, twist=6.5),
        human_pose(bob=1.1, lx=0.6, rx=0.6, ll=2.7, lean=1.1, twist=0.0),
    ]),
    ("Attack", 105, "once", [
        # 0: 예비 동작 (몸 뒤로 비틀며 오른 주먹 모음, 왼손 가드)
        human_pose(
            bob=-0.6, lx=3.2, rx=-3.4, lean=-1.5, twist=-24.0, head_turn=18.0,
            l_elbow=(3.4, 9.4, 23.0), l_hand=(8.6, 6.6, 25.5),
            r_elbow=(-6.2, -10.6, 22.4), r_hand=(-3.4, -9.8, 22.0),
        ),
        # 1: 타격 정점 (왼발 내딛으며 오른 주먹 강하게 전방 스트레이트!)
        human_pose(
            bob=-0.8, lx=5.4, rx=-4.4, lean=3.8, twist=28.0, head_turn=-22.0,
            l_elbow=(-3.0, 10.0, 22.0), l_hand=(2.6, 8.6, 23.2),
            r_elbow=(6.4, -8.2, 26.2), r_hand=(18.2, -3.0, 26.8),
        ),
        # 2: 팔로우 스루 (주먹 약간 안쪽·아래로 감속)
        human_pose(
            bob=-0.4, lx=4.8, rx=-3.8, lean=2.4, twist=20.0, head_turn=-16.0,
            l_elbow=(-1.6, 9.8, 21.2), l_hand=(3.6, 8.8, 21.8),
            r_elbow=(5.4, -7.8, 24.4), r_hand=(14.4, -1.8, 23.2),
        ),
        # 3: 회수
        human_pose(
            bob=0.0, lx=2.0, rx=-1.6, lean=0.8, twist=6.0, head_turn=-4.0,
            l_hand=(2.6, 9.4, 19.2),
            r_hand=(5.4, -9.2, 20.6),
        ),
    ]),
]


# ══════════════════════════════════════════════════════════════════════════════
# 2. 트롤 (iso_troll) — 노멀 스타팅 트롤
# ══════════════════════════════════════════════════════════════════════════════

TROLL_RAMPS = {
    "skin":    ("#569688", 0.095, 9),   # 청록빛 야성 트롤 피부
    "hair":    ("#a84236", 0.095, 8),   # 붉은 갈기·모히칸
    "hide":    ("#8c6440", 0.090, 7),   # 소박한 가죽 요대·허리천
    "wrap":    ("#5c3e2c", 0.085, 6),   # 짙은 가죽 손목·발목 붕대
    "tusk":    ("#efe4c6", 0.065, 6),   # 상아빛 엄니·뼈 장식
    "eye":     ("#f8bc38", 0.060, 8),   # 강렬한 호박색 눈
    "dark":    ("#2c2430", 0.070, 6),   # 눈동자·어두운 끈
}


def troll_pose(
    bob=0.0,
    lx=0.8,
    rx=-0.8,
    ll=0.0,
    rl=0.0,
    lean=0.0,
    twist=0.0,
    l_hand=None,
    r_hand=None,
    l_elbow=None,
    r_elbow=None,
    head_turn=0.0,
    head_dip=0.0,
):
    """트롤 체형 (~54유닛, 넓은 어깨·구부정한 상체·긴 팔·엄니·긴 뾰족귀)."""
    b = bob
    out = []

    def ub(pt):
        p = (pt[0] + lean, pt[1], pt[2] + b)
        return rot_z(p, twist, (lean, 0.0, 15.0 + b))

    # ── 다리 (넓은 보폭, 살짝 굽힌 야성적 자세, 가죽 발목 붕대, 맨발)
    for side, fx, lift in ((1, lx, ll), (-1, rx, rl)):
        y = side * 4.6
        hip = (lean * 0.2 - 1.2, y, 14.0 + b)
        knee = (fx * 0.65 + 1.4, y * 1.06, 8.2 + lift * 0.7)
        ankle = (fx, y, 3.0 + lift)
        out += [
            cap("skin", hip, knee, 3.7, 3.1),
            cap("skin", knee, ankle, 3.1, 2.7),
            # 발목 가죽 붕대
            cap("wrap", (fx * 0.88 + 0.3, y, 6.4 + lift * 0.8), (fx, y, 3.2 + lift), 3.0, 2.85),
            # 큼직한 트롤 발
            ell("skin", (fx + 2.0, y, 2.0 + lift), (5.0, 3.2, 2.1)),
        ]

    # ── 구부정하고 넓은 근육질 몸통 + 가죽 요대 + 대각선 가죽끈
    pelvis = ub((-1.4, 0.0, 13.8))
    chest = ub((1.8, 0.0, 29.2))
    out += [
        cap("skin", pelvis, chest, 8.2, 9.6),
        # 등 위쪽 듬직한 승모근·굽은 등 볼륨
        ell("skin", ub((-1.6, 0.0, 32.2)), (7.2, 8.8, 6.2)),
        # 넓은 근육 어깨
        ell("skin", ub((1.4, 8.4, 29.5)), (5.0, 4.6, 4.4)),
        ell("skin", ub((1.4, -8.4, 29.5)), (5.0, 4.6, 4.4)),
        # 소박한 가죽 요대·허리천 (끊김 없이 감싸는 벨트 + 뼈 버클)
        cone("hide", ub((-1.2, 0.0, 9.0)), ub((-0.8, 0.0, 15.6)), 9.6, 8.8),
        ell("wrap", ub((-0.8, 0.0, 16.0)), (9.5, 9.4, 1.9)),
        ell("tusk", ub((8.6, 0.0, 16.0)), (1.5, 2.2, 1.8)),
    ]

    # ── 긴 근육질 팔 + 가죽 손목 붕대 + 큰 주먹
    for side, fx, hand_ov, elbow_ov in (
        (1, -lx * 0.7, l_hand, l_elbow),
        (-1, -rx * 0.7, r_hand, r_elbow),
    ):
        sh = ub((1.4, side * 10.6, 29.0))
        if hand_ov is not None:
            hd = ub(hand_ov)
        else:
            # 트롤 특유의 길게 내려온 팔
            hd = ub((fx + 3.2, side * 11.4, 13.8))
        if elbow_ov is not None:
            el = ub(elbow_ov)
        else:
            el = lerp3(sh, hd, 0.48)
            el = (el[0] - 1.2, el[1] + side * 1.2, el[2] + 0.6)
        wrist_top = lerp3(el, hd, 0.45)
        wrist_bot = lerp3(el, hd, 0.85)
        out += [
            cap("skin", sh, el, 3.4, 2.9),
            cap("skin", el, hd, 3.0, 2.8),
            cap("wrap", wrist_top, wrist_bot, 3.15, 3.0),
            sph("skin", hd, 3.4),
        ]

    # ── 트롤 머리 (앞으로 나온 위치, 강한 턱·눈썹뼈, 위로 휜 엄니, 긴 뾰족귀, 붉은 모히칸)
    hc = ub((4.8, 0.0, 39.2 - head_dip))
    hyaw = twist + head_turn

    def hp(dx, dy, dz):
        return add3(hc, rot_z((dx, dy, dz), hyaw))

    out += [
        # 두상 + 튼튼한 하악 + 굵은 눈썹뼈 + 큰 트롤 코
        ell("skin", hc, (8.4, 8.0, 8.2)),
        ell("skin", hp(3.8, 0.0, -4.4), (5.8, 6.2, 3.6)),
        ell("skin", hp(6.4, 0.0, 2.2), (3.0, 6.4, 1.8)),
        cap("skin", hp(7.8, 0.0, 0.8), hp(10.8, 0.0, -1.6), 2.1, 1.4),
        # 위로 굽어 솟은 쌍 엄니 (정면·측면·대각선 모두 뚜렷!)
        rib("tusk", hp(6.8, 3.6, -5.2), hp(10.6, 4.4, -3.6), hp(11.0, 4.0, 0.8), 1.45, 0.45),
        rib("tusk", hp(6.8, -3.6, -5.2), hp(10.6, -4.4, -3.6), hp(11.0, -4.0, 0.8), 1.45, 0.45),
        # 길게 뒤옆으로 뻗은 뾰족귀 (8방향 실루엣 핵심!)
        rib("skin", hp(-0.2, 7.2, 0.6), hp(-2.4, 12.8, 2.2), hp(-5.8, 16.8, 3.8), 2.5, 0.7),
        rib("skin", hp(-0.2, -7.2, 0.6), hp(-2.4, -12.8, 2.2), hp(-5.8, -16.8, 3.8), 2.5, 0.7),
        # 붉은 야성 모히칸·갈기
        rib("hair", hp(3.0, 0.0, 7.4), hp(0.0, 0.0, 12.8), hp(-4.8, 0.0, 14.2), 3.6, 1.2),
        rib("hair", hp(-1.8, 0.0, 7.2), hp(-6.2, 0.0, 10.6), hp(-10.4, 0.0, 8.2), 3.8, 1.2),
        rib("hair", hp(-5.4, 0.0, 3.6), hp(-9.2, 0.0, 2.0), hp(-11.2, 0.0, -2.4), 3.2, 1.0),
        cap("hair", hp(4.2, 2.2, 6.8), hp(1.5, 3.6, 10.8), 1.8, 0.7),
        cap("hair", hp(4.2, -2.2, 6.8), hp(1.5, -3.6, 10.8), 1.8, 0.7),
        # 눈썹 아래 빛나는 호박색 눈 + 동공 (정면에서도 또렷하게)
        ell("eye", hp(7.6, 3.4, 0.0), (1.35, 1.8, 1.55)),
        ell("eye", hp(7.6, -3.4, 0.0), (1.35, 1.8, 1.55)),
        sph("dark", hp(8.6, 3.4, 0.0), 0.72),
        sph("dark", hp(8.6, -3.4, 0.0), 0.72),
    ]
    return out


TROLL_CLIPS = [
    ("Idle", 270, "loop", [
        troll_pose(bob=0.0, lx=0.8, rx=-0.8),
        troll_pose(bob=0.6, lx=0.8, rx=-0.8, lean=0.3, head_dip=-0.3),
        troll_pose(bob=1.0, lx=0.8, rx=-0.8, lean=0.5, head_dip=-0.5),
        troll_pose(bob=0.5, lx=0.8, rx=-0.8, lean=0.2, head_dip=-0.2),
    ]),
    ("Walk", 160, "loop", [
        troll_pose(bob=0.0, lx=5.2, rx=-5.2, lean=1.4, twist=-7.0),
        troll_pose(bob=1.3, lx=0.6, rx=0.6, rl=2.8, lean=1.6, twist=0.0),
        troll_pose(bob=0.0, lx=-5.2, rx=5.2, lean=1.4, twist=7.0),
        troll_pose(bob=1.3, lx=0.6, rx=0.6, ll=2.8, lean=1.6, twist=0.0),
    ]),
    ("Attack", 115, "once", [
        # 0: 묵직하게 몸 젖히며 오른 주먹을 머리 위로 치켜듦
        troll_pose(
            bob=0.8, lx=2.5, rx=-3.0, lean=-2.2, twist=-26.0, head_turn=20.0, head_dip=-1.2,
            l_elbow=(3.8, 12.2, 22.0), l_hand=(8.2, 10.6, 20.5),
            r_elbow=(-3.5, -13.2, 36.5), r_hand=(-4.5, -10.8, 47.5),
        ),
        # 1: 폭발적인 전방 묵직한 강타 (오른 주먹 전방 스매시!)
        troll_pose(
            bob=-2.2, lx=5.6, rx=-4.2, lean=4.8, twist=30.0, head_turn=-22.0, head_dip=2.2,
            l_elbow=(-4.2, 12.2, 23.0), l_hand=(-2.5, 11.4, 16.0),
            r_elbow=(7.8, -9.2, 26.2), r_hand=(17.8, -3.5, 19.5),
        ),
        # 2: 충격 팔로우 스루 (낮게 짓누르며 감속)
        troll_pose(
            bob=-1.8, lx=5.2, rx=-3.8, lean=3.6, twist=22.0, head_turn=-16.0, head_dip=1.6,
            l_elbow=(-2.8, 11.8, 21.5), l_hand=(-0.4, 11.2, 15.2),
            r_elbow=(7.0, -8.5, 22.2), r_hand=(15.4, -1.2, 14.0),
        ),
        # 3: 자세 회복
        troll_pose(
            bob=-0.4, lx=2.2, rx=-1.8, lean=1.2, twist=8.0, head_turn=-6.0, head_dip=0.4,
            l_hand=(2.6, 11.4, 15.0),
            r_hand=(7.2, -10.5, 16.5),
        ),
    ]),
]


# ══════════════════════════════════════════════════════════════════════════════
# 3. 용인 (iso_dragonkin) — 노멀 스타팅 용인 (드래곤본)
# ══════════════════════════════════════════════════════════════════════════════

DRAGONKIN_RAMPS = {
    "scale":   ("#b84a3c", 0.095, 9),   # 적갈색 용 비늘 피부
    "belly":   ("#dec490", 0.075, 7),   # 모래금빛 복부·턱 비늘 판
    "horn":    ("#4c4652", 0.085, 6),   # 흑요석빛 뿔·등가시·발톱
    "cloth":   ("#4e5662", 0.085, 7),   # 소박한 짙은 회청 스타팅 허리천
    "leather": ("#744e32", 0.090, 7),   # 가죽 벨트·팔목 보호대·가슴끈
    "eye":     ("#ffd448", 0.060, 8),   # 선명한 황금빛 용안
    "dark":    ("#221620", 0.070, 6),   # 세로 동공
}


def dragonkin_pose(
    bob=0.0,
    lx=0.6,
    rx=-0.6,
    ll=0.0,
    rl=0.0,
    lean=0.0,
    twist=0.0,
    l_hand=None,
    r_hand=None,
    l_elbow=None,
    r_elbow=None,
    head_turn=0.0,
    tail_sway=0.0,
    tail_lift=0.0,
):
    """용인 체형 (~54유닛, 용 주둥이·굽은 쌍뿔·등가시·복부 비늘판·균형 잡는 꼬리)."""
    b = bob
    out = []

    def ub(pt):
        p = (pt[0] + lean, pt[1], pt[2] + b)
        return rot_z(p, twist, (lean, 0.0, 15.0 + b))

    # ── 다리 (민첩한 파충류형 다리 + 가죽 정강이 붕대 + 발톱 발)
    for side, fx, lift in ((1, lx, ll), (-1, rx, rl)):
        y = side * 4.0
        hip = (lean * 0.2 - 0.6, y, 14.2 + b)
        knee = (fx * 0.6 + 1.4, y, 8.8 + lift * 0.7)
        ankle = (fx - 0.6, y, 3.6 + lift)
        foot = (fx + 1.8, y, 1.9 + lift)
        out += [
            cap("scale", hip, knee, 3.5, 2.8),
            cap("scale", knee, ankle, 2.7, 2.3),
            cap("leather", (fx * 0.4 + 0.5, y, 7.0 + lift * 0.8), (fx - 0.3, y, 4.2 + lift), 2.75, 2.5),
            ell("scale", foot, (4.4, 2.8, 1.8)),
            # 앞발톱 (작지만 측면·정면에서 용인 느낌 강조)
            cap("horn", (fx + 4.8, y + 1.0, 1.6 + lift), (fx + 6.4, y + 1.2, 1.0 + lift), 0.75, 0.35),
            cap("horn", (fx + 4.8, y - 1.0, 1.6 + lift), (fx + 6.4, y - 1.2, 1.0 + lift), 0.75, 0.35),
        ]

    # ── 강력한 용 꼬리 (등/측면/대각선 8방향 실루엣의 핵심! 평시에도 살짝 휘어 정면·후면에서 즉시 인식)
    t0 = ub((-4.2, 0.0, 13.0))
    t1 = ub((-13.2, 1.8 + tail_sway * 0.7, 9.8 + tail_lift * 0.5))
    t2 = ub((-21.5, 4.2 + tail_sway * 1.4, 12.6 + tail_lift))
    out += [
        rib("scale", t0, t1, t2, 4.2, 1.1),
        # 꼬리 아랫면 연한 복부 비늘 강조
        rib("belly", add3(t0, (0.0, 0.0, -1.6)), add3(t1, (0.0, 0.0, -1.3)), add3(t2, (0.0, 0.0, -0.5)), 2.5, 0.5),
        # 꼬리 등가시 2개
        cap("horn", lerp3(t0, t1, 0.55), add3(lerp3(t0, t1, 0.55), (-1.2, 0.0, 3.6)), 1.15, 0.4),
        cap("horn", lerp3(t1, t2, 0.35), add3(lerp3(t1, t2, 0.35), (-1.4, 0.0, 3.0)), 1.0, 0.35),
    ]

    # ── 탄탄한 V자 용인 몸통 + 모래금빛 복부 판 + 등가시 + 소박한 스타팅 허리천
    pelvis = ub((-0.4, 0.0, 13.8))
    chest = ub((0.8, 0.0, 28.4))
    out += [
        cap("scale", pelvis, chest, 7.6, 8.4),
        # 어깨 근육
        ell("scale", ub((0.6, 6.8, 27.8)), (4.4, 4.0, 3.6)),
        ell("scale", ub((0.6, -6.8, 27.8)), (4.4, 4.0, 3.6)),
        # 앞면 복부·가슴 비늘 판 (밝은 포인트)
        cap("belly", ub((2.8, 0.0, 15.2)), ub((3.9, 0.0, 27.8)), 5.1, 5.5),
        # 굵은 파충류 목 + 앞 목 비늘
        cap("scale", ub((0.8, 0.0, 28.2)), ub((1.6, 0.0, 34.4)), 4.2, 3.8),
        cap("belly", ub((3.2, 0.0, 28.2)), ub((3.9, 0.0, 34.0)), 2.5, 2.2),
        # 등척추 용 등가시 줄 (뒷모습에서도 끊기지 않고 또렷한 능선)
        cap("horn", ub((-6.6, 0.0, 28.2)), ub((-10.4, 0.0, 30.2)), 1.5, 0.45),
        cap("horn", ub((-6.4, 0.0, 23.4)), ub((-10.2, 0.0, 24.8)), 1.45, 0.45),
        cap("horn", ub((-6.0, 0.0, 18.8)), ub((-9.4, 0.0, 19.6)), 1.35, 0.4),
        # 소박한 스타팅 허리천·가죽 벨트·버클 (깔끔한 8방향 연결)
        cone("cloth", ub((-0.4, 0.0, 9.2)), ub((-0.2, 0.0, 15.2)), 9.1, 8.2),
        ell("leather", ub((-0.1, 0.0, 15.8)), (8.9, 8.9, 1.8)),
        ell("belly", ub((8.6, 0.0, 15.8)), (1.2, 1.8, 1.5)),
    ]

    # ── 팔 + 가죽 팔목 보호대 + 발톱 손
    for side, fx, hand_ov, elbow_ov in (
        (1, -lx * 0.72, l_hand, l_elbow),
        (-1, -rx * 0.72, r_hand, r_elbow),
    ):
        sh = ub((0.6, side * 9.2, 27.6))
        if hand_ov is not None:
            hd = ub(hand_ov)
        else:
            hd = ub((fx + 2.0, side * 10.0, 16.8))
        if elbow_ov is not None:
            el = ub(elbow_ov)
        else:
            el = lerp3(sh, hd, 0.46)
            el = (el[0] - 1.0, el[1] + side * 0.8, el[2] + 0.5)
        bracer_a = lerp3(el, hd, 0.38)
        bracer_b = lerp3(el, hd, 0.82)
        # 발톱 방향 (팔뚝 방향 연장)
        dx = hd[0] - el[0]
        dy = hd[1] - el[1]
        dz = hd[2] - el[2]
        dlen = math.hypot(dx, dy, dz) or 1.0
        ux, uy, uz = dx / dlen, dy / dlen, dz / dlen
        c_tip = (hd[0] + ux * 3.0, hd[1] + uy * 3.0, hd[2] + uz * 3.0)
        out += [
            cap("scale", sh, el, 2.9, 2.5),
            cap("scale", el, hd, 2.5, 2.3),
            cap("leather", bracer_a, bracer_b, 2.65, 2.55),
            sph("scale", hd, 2.6),
            # 날카로운 손발톱 2갈래
            cap("horn", add3(hd, (0.0, side * 0.8, 0.4)), add3(c_tip, (0.0, side * 1.1, 0.5)), 0.7, 0.25),
            cap("horn", add3(hd, (0.0, -side * 0.8, -0.4)), add3(c_tip, (0.0, -side * 0.9, -0.5)), 0.7, 0.25),
        ]

    # ── 용인 머리 (조각된 용 주둥이·하악·눈썹능선·뒤로 굽은 쌍뿔·뺨 뿔·황금 용안)
    hc = ub((2.4, 0.0, 40.6))
    hyaw = twist + head_turn

    def hp(dx, dy, dz):
        return add3(hc, rot_z((dx, dy, dz), hyaw))

    out += [
        # 두개골 바탕
        ell("scale", hc, (8.2, 7.6, 7.4)),
        # 앞으로 길게 뻗은 용 주둥이 (윗주둥이 + 밝은 아래턱)
        cap("scale", hp(4.2, 0.0, -0.2), hp(12.2, 0.0, -1.2), 4.6, 3.0),
        ell("scale", hp(12.6, 0.0, -0.8), (2.4, 3.1, 2.2)),
        cap("belly", hp(3.8, 0.0, -3.4), hp(11.4, 0.0, -3.6), 3.6, 2.2),
        # 강한 용 눈썹 능선
        cap("scale", hp(2.6, 3.2, 3.6), hp(8.6, 3.4, 2.2), 1.8, 1.2),
        cap("scale", hp(2.6, -3.2, 3.6), hp(8.6, -3.4, 2.2), 1.8, 1.2),
        # 위·바깥·뒤로 우아하게 솟아 굽은 검은 쌍뿔 (후면에서도 V자 뿔 실루엣이 뚜렷!)
        rib("horn", hp(-0.2, 4.2, 5.6), hp(-4.2, 7.6, 11.4), hp(-8.4, 9.8, 16.0), 2.3, 0.55),
        rib("horn", hp(-0.2, -4.2, 5.6), hp(-4.2, -7.6, 11.4), hp(-8.4, -9.8, 16.0), 2.3, 0.55),
        # 정수리·뒷목 용 볏 가시 + 뺨 옆 작은 뿔
        cap("horn", hp(-4.2, 0.0, 5.8), hp(-8.6, 0.0, 8.2), 1.4, 0.45),
        cap("horn", hp(-5.8, 0.0, 2.0), hp(-9.8, 0.0, 3.0), 1.3, 0.45),
        cap("horn", hp(0.2, 6.6, -1.8), hp(-4.2, 9.8, -2.2), 1.4, 0.45),
        cap("horn", hp(0.2, -6.6, -1.8), hp(-4.2, -9.8, -2.2), 1.4, 0.45),
        # 황금빛 용안 (정면·3/4·측면 모두 또렷하게)
        ell("eye", hp(6.4, 4.4, 1.2), (1.7, 1.3, 1.6)),
        ell("eye", hp(6.4, -4.4, 1.2), (1.7, 1.3, 1.6)),
        ell("dark", hp(7.3, 4.9, 1.2), (0.65, 0.55, 1.2)),
        ell("dark", hp(7.3, -4.9, 1.2), (0.65, 0.55, 1.2)),
    ]
    return out


DRAGONKIN_CLIPS = [
    ("Idle", 250, "loop", [
        dragonkin_pose(bob=0.0, lx=0.6, rx=-0.6, tail_sway=-1.5, tail_lift=0.0),
        dragonkin_pose(bob=0.5, lx=0.6, rx=-0.6, lean=0.2, tail_sway=0.0, tail_lift=0.6),
        dragonkin_pose(bob=0.8, lx=0.6, rx=-0.6, lean=0.4, tail_sway=1.8, tail_lift=1.0),
        dragonkin_pose(bob=0.4, lx=0.6, rx=-0.6, lean=0.1, tail_sway=0.0, tail_lift=0.4),
    ]),
    ("Walk", 145, "loop", [
        dragonkin_pose(bob=0.0, lx=5.2, rx=-5.2, lean=1.2, twist=-7.0, tail_sway=3.6),
        dragonkin_pose(bob=1.1, lx=0.6, rx=0.6, rl=2.7, lean=1.4, twist=0.0, tail_sway=0.4, tail_lift=0.8),
        dragonkin_pose(bob=0.0, lx=-5.2, rx=5.2, lean=1.2, twist=7.0, tail_sway=-3.6),
        dragonkin_pose(bob=1.1, lx=0.6, rx=0.6, ll=2.7, lean=1.4, twist=0.0, tail_sway=-0.4, tail_lift=0.8),
    ]),
    ("Attack", 105, "once", [
        # 0: 웅크리며 오른 발톱을 바깥 뒤로 당겨 웅축 (꼬리 반대편 감아 균형)
        dragonkin_pose(
            bob=-1.0, lx=2.8, rx=-3.4, lean=-1.5, twist=-26.0, head_turn=20.0, tail_sway=-5.0, tail_lift=1.5,
            l_elbow=(3.6, 10.4, 22.8), l_hand=(8.6, 8.2, 23.8),
            r_elbow=(-5.2, -12.0, 27.5), r_hand=(-4.2, -13.6, 33.5),
        ),
        # 1: 날카로운 전방 대각선 발톱 할퀴기! (몸 뻗으며 오른팔 크게 전방 스와이프)
        dragonkin_pose(
            bob=-0.8, lx=5.6, rx=-4.2, lean=4.2, twist=30.0, head_turn=-22.0, tail_sway=6.2, tail_lift=2.5,
            l_elbow=(-3.4, 10.6, 22.2), l_hand=(1.8, 9.6, 19.5),
            r_elbow=(7.2, -8.2, 25.4), r_hand=(17.2, -2.0, 24.2),
        ),
        # 2: 할퀴기 팔로우 스루 (안쪽으로 크게 가로지름)
        dragonkin_pose(
            bob=-0.5, lx=4.8, rx=-3.6, lean=2.8, twist=22.0, head_turn=-16.0, tail_sway=4.5, tail_lift=1.2,
            l_elbow=(-2.2, 10.4, 20.6), l_hand=(2.6, 9.4, 18.8),
            r_elbow=(5.8, -6.2, 22.4), r_hand=(12.6, 3.8, 18.2),
        ),
        # 3: 자세 회복
        dragonkin_pose(
            bob=0.0, lx=2.0, rx=-1.6, lean=0.9, twist=6.0, head_turn=-4.0, tail_sway=1.2, tail_lift=0.4,
            l_hand=(2.8, 9.8, 17.8),
            r_hand=(5.4, -9.4, 18.8),
        ),
    ]),
]


# ══════════════════════════════════════════════════════════════════════════════
# 공통 문서 빌더
# ══════════════════════════════════════════════════════════════════════════════

STARTERS = {
    "human_m": dict(
        label="인간 남성 (스타팅)",
        cell=(88, 100),
        origin=(44, 84),
        smooth=1.4,
        contour=3,
        ramps=HUMAN_RAMPS,
        eye=HUMAN_EYE,
        clips=HUMAN_CLIPS,
    ),
    "troll": dict(
        label="트롤 (스타팅)",
        cell=(96, 108),
        origin=(48, 88),
        smooth=1.4,
        contour=3,
        ramps=TROLL_RAMPS,
        eye=None,
        clips=TROLL_CLIPS,
    ),
    "dragonkin": dict(
        label="용인 (스타팅)",
        cell=(104, 108),
        origin=(52, 88),
        smooth=1.3,
        contour=3,
        ramps=DRAGONKIN_RAMPS,
        eye=None,
        clips=DRAGONKIN_CLIPS,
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
    ramp_keys = {}
    pal = ["palette"]
    for r in used:
        if r == "eye" and spec["eye"] is not None:
            ek = "".join(next(keys) for _ in range(2))
            ramp_keys[r] = ek
            pal.append(f"    {ek[0]} {spec['eye'][0]}")
            pal.append(f"    {ek[1]} {spec['eye'][1]}")
            pal.append(f"    ramp eye {ek}")
        else:
            k = "".join(next(keys) for _ in range(5))
            ramp_keys[r] = k
            base, step, hue = spec["ramps"][r]
            pal.append(f"    ramp {r} {k} from {base} at 1 step {step} hue {hue}")
    pal.append(f"    {OUTLINE} #120c14")
    pal.append("end")

    no_rim = {"eye", "dark"}
    rim = [
        k[i] + k[i - 1]
        for r, k in ramp_keys.items()
        if r not in no_rim and len(k) >= 5
        for i in range(1, len(k))
    ]
    sel = []
    for r, k in ramp_keys.items():
        if r == "eye" and spec["eye"] is not None:
            sel += [c + OUTLINE for c in k]
        else:
            sel += [c + k[-1] for c in k]

    cw, ch = spec["cell"]
    ox, oy = spec["origin"]
    smooth = spec["smooth"]
    contour = spec["contour"]

    lines = [
        "canvas 1",
        f"cell {cw} {ch}",
        "",
        f"// 아이소 8방향 {spec['label']} (고도 {PITCH}°) — tools/iso_starters.py 가 만든다. 손으로 고치지 말고 생성기를 고친다.",
        "",
        *pal,
        "",
    ]

    for state, _, _, frames in spec["clips"]:
        for k in range(8):
            for i, prims in enumerate(frames):
                lines += [
                    f"frame {state.lower()}_{k}_{i}",
                    f"    model {45 * k} {PITCH} {ox} {oy} smooth {smooth} contour {contour} blend material scale {SCALE}",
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
        f"    image ../../WorldEditor/assets/worldcanvas/iso_{name}.png",
        f"    sheet ../../WorldEditor/assets/worldcanvas/iso_{name}.sheet.ron",
        "end",
        "",
    ]
    return "\n".join(lines)


def main():
    targets = sys.argv[1:] or list(STARTERS.keys())
    for name in targets:
        if name not in STARTERS:
            sys.exit(f"알 수 없는 종족: {name} (가능: {', '.join(STARTERS)})")
        out = ROOT / "sprites" / f"iso_{name}.canvas"
        out.write_text(build_canvas_text(name, STARTERS[name]), encoding="utf-8", newline="\n")
        print(out)


if __name__ == "__main__":
    main()
