"""여행하는 은발 마녀(샘플 이미지 단일 기준) — SD(2등신)부터 8등신까지 5가지 스타일·비율 변형 생성기.

    python3 tools/iso_witch_styles.py                 # 5종 .canvas 전부 생성 (sprites/study/)
    python3 tools/iso_witch_styles.py s1_sd2 s5_real8 # 지정한 스타일만 생성
    worldcanvas build sprites/study/iso_witch_s1_sd2.canvas

샘플 이미지(여행하는 은발 마녀) 핵심 디테일:
- 넓은 챙 마녀 모자 (라벤더 안감 · 연보라 이중 띠 · 꺾인 끝의 황금 별 장식)
- 긴 은발/백발 (앞머리 · 양볼 옆머리 · 한쪽 땋은 머리 + 보라 리본 · 풍성한 뒷머리)
- 흰 프릴 블라우스 · 검은 목 리본 · 투버클 다크 코르셋 · 브라운 가죽 크로스백
- 하이로우(High-Low) 실루엣: 앞쪽은 허벅지 중간의 플레어 스커트(진보라 안감), 뒤·양옆은 발목 쪽으로 우아하게 퍼지는
  A라인 라벤더 안감 롱코트 + 바깥으로 퍼지는 넓은 소매(보라 포인트 + 흰 프릴 커프스)
- 다크 타이즈(허벅지 가터 스트랩) · 라벤더 안감 접힌 앵클부츠 + 금빛 마름모 장식

스타일 5종:
1. s1_sd2    — 2.0등신 초미니 치비 SD (동글동글 마스코트풍 · 큰 반짝 눈)
2. s2_chibi3 — 3.0등신 클래식 RO/ToS SD (황금 쿼터뷰 비율 · 수채화·인형 눈)
3. s3_mid45  — 4.5등신 미들 JRPG (테일즈위버/전략RPG풍 · 늘씬한 다리와 허리선)
4. s4_tall6  — 6.0등신 하이엔드 서브컬처 액션 (던파/고밀도 도트 · 가터·코르셋·하이로우 코트)
5. s5_real8  — 8.0등신 장신 일러스트 도트 (원화 그대로의 8등신 모델 체형 · 작은 두상 · 긴 다리)
"""
import math
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from iso8 import cap, ell, f, sph  # noqa: E402
from iso_monsters import box, toward  # noqa: E402
from iso_objhead import POOL, cone  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
OUT_DIR = ROOT / "sprites" / "study"
PITCH = 30
SCALE = 1.25
OUTLINE = "Z"


def project_point(p, yaw_deg, ox, oy):
    ry = math.radians(yaw_deg)
    rp = math.radians(PITCH)
    cy, sy = math.cos(ry), math.sin(ry)
    sx = p[0] * cy - p[1] * sy
    sz = (p[0] * sy + p[1] * cy) * math.sin(rp) + p[2] * math.cos(rp)
    return round(ox + sx * SCALE - 0.5), round(oy - sz * SCALE - 0.5)


# ══════════════════════════════════════════════════════════════════════════════
# 스타일별 눈 패턴 (등신과 두상 크기에 맞춰 6×6 대형 SD눈 → 4×4 장신 소두 눈까지)
# ══════════════════════════════════════════════════════════════════════════════

EYE_SETS = {
    # 1) 2등신 초미니 치비: 얼굴을 꽉 채우는 크고 반짝이는 6×6 치비 애니 눈
    "chibi_sparkle": {
        "front": (
            "~LLLL~~~~LLLL~",
            "LLDDDL~~LDDDLL",
            "SWDDDS~~SWDDDS",
            "SDMMDS~~SDMMDS",
            "SMBBMS~~SMBBMS",
            "C~MBM~~~~MBM~C",
        ),
        "se": (
            "~LLL~~~LL~~",
            "LLDDL~LDDL~",
            "SWDDS~WDDS~",
            "SDMMS~DMMS~",
            "SMBBS~MBB~~",
            "C~MB~~~M~~C",
        ),
        "sw": (
            "~~LL~~~LLL~",
            "~LDDL~LDDLL",
            "~SWDD~SWDDS",
            "~SMMD~SMMDS",
            "~~BBM~SBBMS",
            "C~~M~~~BM~C",
        ),
        "e": ("~LLL", "LDDL", "SWDL", "SMMD", "SBBM", "C~M~"),
        "w": ("LLL~", "LDDL", "LDWS", "DMMS", "MBBS", "~M~C"),
        "front_blink": ("~~~~~~~~~~~~~~", "~~~~~~~~~~~~~~", "L~~~~L~~L~~~~L", "~LLLL~~~~LLLL~", "~~~~~~~~~~~~~~", "C~~~~~~~~~~~~C"),
        "se_blink": ("~~~~~~~~~~~", "~~~~~~~~~~~", "L~~~L~L~~L~", "~LLL~~~LL~~", "~~~~~~~~~~~", "C~~~~~~~~~C"),
        "sw_blink": ("~~~~~~~~~~~", "~~~~~~~~~~~", "~L~~L~L~~~L", "~~LL~~~LLL~", "~~~~~~~~~~~", "C~~~~~~~~~C"),
        "e_blink": ("~~~~", "~~~~", "L~~L", "~LL~", "~~~~", "C~~~"),
        "w_blink": ("~~~~", "~~~~", "L~~L", "~LL~", "~~~~", "~~~C"),
        "nudge": {6: 0, 7: -2, 5: 2, 0: -2, 4: 2},
        "z_off": 0.2,
    },
    # 2) 3등신 클래식 SD: 트리오브세이비어풍 수채화·인형 눈 (눈꺼풀 그림자 + 바깥 크림 흰자)
    "tos_doll": {
        "front": (
            "~EEE~~~~~EEE~",
            "LLLL~~~~~LLLL",
            "SLWDD~~~DWDLS",
            "SDDMD~~~DMDDS",
            "SMBME~~~EMBMS",
            "~EME~~~~~EME~",
            "C~~~~~~~~~~~C",
        ),
        "se": (
            "~EEE~~~EE~~",
            "LLLL~~~LLL~",
            "SLWDD~DWDL~",
            "SDDMD~DMDS~",
            "SMBME~MBMS~",
            "~EME~~~EE~~",
            "C~~~~~~~~~C",
        ),
        "sw": (
            "~~EE~~~EEE~",
            "~LLL~~~LLLL",
            "~LDWD~DDWLS",
            "~SDMD~DMDDS",
            "~SMBM~EMBMS",
            "~~EE~~~EME~",
            "C~~~~~~~~~C",
        ),
        "e": ("~EE~", "LLLL", "SWDL", "SDMD", "SMBM", "~EME", "C~~~"),
        "w": ("~EE~", "LLLL", "LDWS", "DMDS", "MBMS", "EME~", "~~~C"),
        "front_blink": ("~~~~~~~~~~~~~", "~~~~~~~~~~~~~", "~EEE~~~~~EEE~", "L~~~L~~~L~~~L", "~LLL~~~~~LLL~", "~~~~~~~~~~~~~", "C~~~~~~~~~~~C"),
        "se_blink": ("~~~~~~~~~~~", "~~~~~~~~~~~", "~EEE~~~EE~~", "L~~L~~L~~L~", "~LL~~~~LL~~", "~~~~~~~~~~~", "C~~~~~~~~~C"),
        "sw_blink": ("~~~~~~~~~~~", "~~~~~~~~~~~", "~~EE~~~EEE~", "~L~~L~~L~~L", "~~LL~~~~LL~", "~~~~~~~~~~~", "C~~~~~~~~~C"),
        "e_blink": ("~~~~", "~~~~", "~EE~", "L~~L", "~LL~", "~~~~", "C~~~"),
        "w_blink": ("~~~~", "~~~~", "~EE~", "L~~L", "~LL~", "~~~~", "~~~C"),
        "nudge": {6: 0, 7: -2, 5: 2, 0: -2, 4: 2},
        "z_off": 0.1,
    },
    # 3) 4.5등신 미들 JRPG: 또렷하고 부드러운 4×5 서브컬처 눈
    "mid_jrpg": {
        "front": (
            "~EEE~~~~EEE~",
            "LLLL~~~~LLLL",
            "SWDD~~~~DWDL",
            "SDMD~~~~DMDS",
            "~MBM~~~~MBM~",
            "C~~~~~~~~~~C",
        ),
        "se": (
            "~EE~~~EE~",
            "LLLL~LLL~",
            "SWDD~WDL~",
            "SDMD~MDS~",
            "~MBM~BM~~",
            "C~~~~~~~C",
        ),
        "sw": (
            "~EE~~~EE~",
            "~LLL~LLLL",
            "~LDW~DDWS",
            "~SDM~DMDS",
            "~~MB~MBM~",
            "C~~~~~~~C",
        ),
        "e": ("~EE", "LLL", "WDL", "SMD", "~BM", "C~~"),
        "w": ("EE~", "LLL", "LDW", "DMS", "MB~", "~~C"),
        "front_blink": ("~~~~~~~~~~~~", "~~~~~~~~~~~~", "LLLL~~~~LLLL", "~~~~~~~~~~~~", "C~~~~~~~~~~C"),
        "se_blink": ("~~~~~~~~~", "~~~~~~~~~", "LLL~~~LL~", "~~~~~~~~~", "C~~~~~~~C"),
        "sw_blink": ("~~~~~~~~~", "~~~~~~~~~", "~LL~~~LLL", "~~~~~~~~~", "C~~~~~~~C"),
        "e_blink": ("~~~", "~~~", "LLL", "~~~", "C~~"),
        "w_blink": ("~~~", "~~~", "LLL", "~~~", "~~C"),
        "nudge": {6: 0, 7: -2, 5: 2, 0: -1, 4: 1},
        "z_off": -0.2,
    },
    # 4) 6등신 하이엔드 서브컬처: 갸름한 소두에 맞춘 선명한 4×4 눈
    "tall_anime": {
        "front": (
            "LLL~~~~LLL",
            "LWDD~~DWDL",
            "SDMD~~DMDS",
            "~MB~~~~BM~",
            "C~~~~~~~~C",
        ),
        "se": (
            "LLL~~LL~",
            "LWDD~WDL",
            "SDMD~MDS",
            "~MB~~BM~",
            "C~~~~~~C",
        ),
        "sw": (
            "~LL~~LLL",
            "LDW~DDWL",
            "SDM~DMDS",
            "~MB~~BM~",
            "C~~~~~~C",
        ),
        "e": ("LLL", "WDL", "SMD", "~BM", "C~~"),
        "w": ("LLL", "LDW", "DMS", "MB~", "~~C"),
        "front_blink": ("~~~~~~~~~~", "~~~~~~~~~~", "LLL~~~~LLL", "~~~~~~~~~~", "C~~~~~~~~C"),
        "se_blink": ("~~~~~~~~", "~~~~~~~~", "LLL~~LL~", "~~~~~~~~", "C~~~~~~C"),
        "sw_blink": ("~~~~~~~~", "~~~~~~~~", "~LL~~LLL", "~~~~~~~~", "C~~~~~~C"),
        "e_blink": ("~~~", "~~~", "LLL", "~~~", "C~~"),
        "w_blink": ("~~~", "~~~", "LLL", "~~~", "~~C"),
        "nudge": {6: 0, 7: -1, 5: 1, 0: -1, 4: 1},
        "z_off": -0.2,
    },
    # 5) 8등신 장신 리얼: 작은 두상에 맞춘 섬세한 3×3 일러스트 눈
    "real8_fine": {
        "front": (
            "LLL~~~LLL",
            "WDM~~~MDW",
            "~BM~~~MB~",
            "C~~~~~~~C",
        ),
        "se": (
            "LLL~LL~",
            "WDM~MDW",
            "~BM~MB~",
            "C~~~~~C",
        ),
        "sw": (
            "~LL~LLL",
            "WDM~MDW",
            "~BM~MB~",
            "C~~~~~C",
        ),
        "e": ("LL", "WD", "BM", "C~"),
        "w": ("LL", "DW", "MB", "~C"),
        "front_blink": ("~~~~~~~~~", "LLL~~~LLL", "~~~~~~~~~", "C~~~~~~~C"),
        "se_blink": ("~~~~~~~", "LLL~LL~", "~~~~~~~", "C~~~~~C"),
        "sw_blink": ("~~~~~~~", "~LL~LLL", "~~~~~~~", "C~~~~~C"),
        "e_blink": ("~~", "LL", "~~", "C~"),
        "w_blink": ("~~", "LL", "~~", "~C"),
        "nudge": {6: 0, 7: -1, 5: 1, 0: -1, 4: 1},
        "z_off": -0.2,
    },
}


# ══════════════════════════════════════════════════════════════════════════════
# 공통 파라미터화 마녀 바디 빌더 (우아한 A라인 롱코트 + 하이로우 스커트 + 2~8등신 연동)
# ══════════════════════════════════════════════════════════════════════════════

def build_witch_pose(cfg, bob=0.0, lx=0.0, rx=0.0, ll=0.0, rl=0.0, lean=0.0,
                     cast=0.0, hair_sway=0.0, blink=False):
    hr = cfg["head_r"]          # 머리 반지름 (머리 높이 ≈ 2*hr)
    leg_h = cfg["leg_h"]        # 발바닥(0) → 골반(hip_z)
    torso_h = cfg["torso_h"]    # 골반(hip_z) → 어깨(sh_z)
    neck_h = cfg["neck_h"]      # 어깨 → 턱 아래 간격
    bw = cfg["body_w"]          # 상체 폭 스케일
    lw = cfg["leg_w"]           # 다리 굵기 스케일
    coat_hem = cfg["coat_hem"]  # 뒤 롱코트 밑단 z (낮게 발목/종아리까지)
    skirt_hem = cfg["skirt_hem"]  # 앞 스커트 밑단 z (허벅지 중간 — 긴 다리 강조!)
    hat_s = cfg["hat_s"]        # 모자 크기 배율
    stride = cfg["stride"]      # 걷기 보폭 배율

    b = bob
    hip_z = leg_h + b
    waist_z = hip_z + torso_h * 0.30
    sh_z = hip_z + torso_h
    hz = sh_z + neck_h + hr * 1.02

    lx_s, rx_s = lx * stride, rx * stride
    out = []

    # 1. 다리 (다크 타이즈 + 허벅지 가터 스트랩 + 라벤더 안감 접힌 앵클부츠 + 금 마름모)
    hip_y = 2.5 * bw
    boot_top = min(leg_h * 0.26, 8.8)
    knee_z_base = leg_h * 0.50
    garter_z = leg_h * 0.72
    for side, fx, lift in ((1, lx_s, ll), (-1, rx_s, rl)):
        y = side * hip_y
        hip = (lean, y, hip_z)
        knee = (lean + fx * 0.55 + 0.5, y * 0.94, knee_z_base + lift * 0.7)
        ankle = (lean + fx, y * 0.90, max(2.2, boot_top * 0.48) + lift)
        out += [
            cap("tights", hip, knee, 2.25 * lw, 1.70 * lw),
            cap("tights", knee, ankle, 1.70 * lw, 1.38 * lw),
            cap("robe", (lean + fx * 0.85, y * 0.91, boot_top + lift), ankle, 1.95 * lw, 1.75 * lw),
            ell("violet", (lean + fx * 0.85, y * 0.91, boot_top + 0.5 + lift), (2.25 * lw, 2.15 * lw, 0.9)),
            ell("robe", (lean + fx + 1.4 * lw, y * 0.90, 1.6 + lift), (3.4 * lw, 2.0 * lw, 1.5)),
            sph("gold", (lean + fx + 2.4 * lw, y * 0.90, boot_top * 0.65 + lift), 0.7),
        ]
        # 샘플 이미지의 왼쪽 허벅지 가터 스트랩
        if side == 1 and leg_h >= 24:
            gx = lean + fx * 0.25
            out.append(ell("dark", (gx, y * 0.96, garter_z + lift * 0.3), (2.2 * lw, 2.2 * lw, 0.7)))

    # 2. 가녀린 목 + 흰 블라우스 + 검은 목 리본 + 더블 버클 코르셋
    if neck_h >= 1.8:
        out.append(cap("skin", (lean + 0.4, 0, sh_z - 0.5), (lean + 0.7, 0, hz - hr * 0.72), 1.85 * bw, 1.6 * bw))

    out += [
        # 슬림하게 좁아지는 어깨선 + 흰 블라우스 (평평한 윗면 원뿔대라 턱 아래를 가리지 않음!)
        cone("white", (lean + 0.3, 0, waist_z), (lean + 0.3, 0, sh_z - 1.2), 4.6 * bw, 3.6 * bw),
        # 검은 목 리본 보우
        ell("dark", (lean + 3.8 * bw, 0, sh_z - 1.6), (1.1, 2.2 * bw, 1.2)),
        cap("dark", (lean + 4.0 * bw, 0.7, sh_z - 2.2), (lean + 4.3 * bw, 1.4, sh_z - 5.0), 0.65, 0.45),
        cap("dark", (lean + 4.0 * bw, -0.7, sh_z - 2.2), (lean + 4.3 * bw, -1.4, sh_z - 5.0), 0.65, 0.45),
        # 잘록한 다크 코르셋 허리 + 실버 버클 2개
        cap("robe", (lean + 0.1, 0, hip_z - 0.6), (lean + 0.2, 0, waist_z + torso_h * 0.16), 4.9 * bw, 4.1 * bw),
        sph("silver", (lean + 4.4 * bw, 0, waist_z + 1.0), 0.75),
        sph("silver", (lean + 4.6 * bw, 0, waist_z - 0.9), 0.75),
    ]

    # 3. 하이로우(High-Low) 스커트: 앞쪽은 허벅지가 보이는 플레어 다크 스커트 + 진보라 안감
    sk_r = cfg["skirt_r"]
    out += [
        cone("robe", (lean, 0, skirt_hem + b), (lean, 0, hip_z + 0.8), sk_r, 4.9 * bw),
        cone("indigo", (lean, 0, skirt_hem - 1.4 + b), (lean, 0, skirt_hem + 2.0 + b), sk_r * 1.09, sk_r * 0.90),
    ]

    # 4. 우아한 A라인 롱코트 (어깨는 좁고 매끈하게 맞고, 허리 아래부터 뒤·양옆으로 물결치듯 퍼짐!)
    #    box 대신 어깨에서 부채꼴로 퍼지는 5겹 주름(바깥 다크 robe + 안쪽 라벤더 violet)으로 구성!
    sh_y = 4.6 * bw
    hem_z = coat_hem + b
    flare_r = sk_r * 1.38
    back_sweep = cfg["coat_sweep"] + hair_sway * 0.6
    # 등 중앙 + 좌우 대각 + 양옆 5가닥 A라인 코트 주름 (각도: 180° ± 0°, ±34°, ±64°)
    for ang_deg, r_top, r_bot in ((0, 2.2, 3.6), (34, 2.0, 3.3), (-34, 2.0, 3.3), (62, 1.8, 3.0), (-62, 1.8, 3.0)):
        rad = math.radians(ang_deg)
        tx = lean - 3.6 * bw * math.cos(rad)
        ty = sh_y * math.sin(rad)
        bx = lean - (back_sweep + flare_r * 0.45) * math.cos(rad)
        by = flare_r * math.sin(rad)
        # 바깥쪽 다크 로브 주름
        out.append(cap("robe", (tx, ty, sh_z - 1.5), (bx, by, hem_z), r_top * bw, r_bot * bw))
        # 안쪽 라벤더 안감(살짝 앞·아래로 드러나게 — 샘플 이미지의 물결치는 보라 안감!)
        out.append(cap("violet", (tx + 1.1, ty * 0.94, waist_z), (bx + 1.5, by * 0.96, hem_z - 0.8), r_top * 0.72 * bw, r_bot * 0.82 * bw))

    # 어깨를 감싸는 짧은 코트 깃(어깨선 매끈하게 정리)
    out += [
        ell("robe", (lean - 1.4 * bw, 0, sh_z - 1.4), (4.6 * bw, 5.8 * bw, 1.8)),
        # 브라운 가죽 메신저 백 + 어깨끈
        box("bag", (lean + 4.1 * bw, 3.1 * bw, hip_z - 1.2), (1.8 * bw, 3.5 * bw, 2.9 * bw), 14.0, 0.8),
        sph("dark", (lean + 5.4 * bw, 3.3 * bw, hip_z - 1.3), 0.8),
        cap("bag", (lean + 3.5 * bw, -3.0 * bw, sh_z - 1.4), (lean + 4.8 * bw, 3.1 * bw, hip_z + 0.4), 0.7),
    ]

    # 5. 바깥으로 우아하게 퍼지는 넓은 마녀 소매 + 보라 뾰족 소매단 + 흰 프릴 커프스 + 손
    arm_len = cfg["arm_len"]
    arm_out = cfg["arm_out"]
    l_sh = (lean, 4.8 * bw, sh_z - 1.5)
    r_sh = (lean, -4.8 * bw, sh_z - 1.5)
    if cast > 0.0:
        l_hand = (lean + 6.5 * bw + cast * 2.0, 4.4 * bw, waist_z + torso_h * 0.42)
        r_hand = (lean + 6.5 * bw + cast * 2.0, -4.4 * bw, waist_z + torso_h * 0.42)
    else:
        l_hand = (lean - lx_s * 0.45 + 2.2 * bw, arm_out * bw, sh_z - 1.5 - arm_len)
        r_hand = (lean - rx_s * 0.45 + 2.2 * bw, -arm_out * bw, sh_z - 1.5 - arm_len)

    for sh, hand in ((l_sh, l_hand), (r_sh, r_hand)):
        cuff = toward(sh, hand, 0.76)
        out += [
            cap("robe", sh, cuff, 1.9 * bw, 3.4 * bw),
            sph("violet", toward(sh, hand, 0.83), 2.9 * bw),
            sph("white", toward(sh, hand, 0.90), 2.4 * bw),
            sph("skin", hand, 1.55 * bw),
        ]

    # 6. 은발 머리 (앞머리 + 양볼 옆머리 + 한쪽 땋은 머리 + 풍성한 뒷머리)
    hx = lean + 0.8
    hair_len = hr * cfg["hair_len_k"]
    out += [
        ell("skin", (hx, 0, hz), (hr * 1.0, hr * 0.98, hr * 1.02)),
        ell("hair", (hx - hr * 0.14, 0, hz + hr * 0.25), (hr * 1.07, hr * 1.09, hr * 1.0)),
        # 이마 위 앞머리 (눈이 깨끗이 보이도록)
        ell("hair", (hx + hr * 0.50, 0, hz + hr * 0.76), (hr * 0.50, hr * 0.88, hr * 0.28)),
        cap("hair", (hx + hr * 0.80, 0.2, hz + hr * 0.74), (hx + hr * 0.94, 0.3, hz + hr * 0.36), hr * 0.16, hr * 0.08),
        cap("hair", (hx + hr * 0.68, hr * 0.48, hz + hr * 0.70), (hx + hr * 0.78, hr * 0.60, hz + hr * 0.26), hr * 0.19, hr * 0.09),
        cap("hair", (hx + hr * 0.68, -hr * 0.48, hz + hr * 0.70), (hx + hr * 0.78, -hr * 0.60, hz + hr * 0.26), hr * 0.19, hr * 0.09),
        # 양볼 옆머리
        cap("hair", (hx + hr * 0.32, hr * 0.92, hz + hr * 0.22), (hx + hr * 0.44, hr * 0.96, hz - hr * 1.25), hr * 0.26, hr * 0.11),
        cap("hair", (hx + hr * 0.32, -hr * 0.92, hz + hr * 0.22), (hx + hr * 0.44, -hr * 0.96, hz - hr * 1.25), hr * 0.26, hr * 0.11),
        # 샘플 이미지의 가느다란 땋은 머리 + 보라 리본
        cap("hair", (hx - hr * 0.2, -hr * 0.96, hz - hr * 0.2), (hx - hr * 0.4, -hr * 1.48, hz - hr * 1.55), hr * 0.15, hr * 0.11),
        sph("violet", (hx - hr * 0.4, -hr * 1.48, hz - hr * 1.55), hr * 0.16),
        # 빈틈없이 풍성한 뒷머리
        box("hair", (hx - hr * 0.88 - hair_sway * 0.15, hair_sway * 0.2, hz - hair_len * 0.42),
            (hr * 0.20, hr * 0.88, hair_len * 0.50), 0.0, hr * 0.15, -10.0 - hair_sway * 1.2),
        cap("hair", (hx - hr * 0.82, 0.0, hz + hr * 0.16),
            (hx - hr * 1.32 - hair_sway * 0.4, hair_sway * 0.5, hz - hair_len), hr * 0.46, hr * 0.22),
        cap("hair", (hx - hr * 0.70, hr * 0.54, hz + hr * 0.12),
            (hx - hr * 1.18 - hair_sway * 0.3, hr * 0.78 + hair_sway * 0.4, hz - hair_len * 0.9), hr * 0.40, hr * 0.18),
        cap("hair", (hx - hr * 0.70, -hr * 0.54, hz + hr * 0.12),
            (hx - hr * 1.18 - hair_sway * 0.3, -hr * 0.78 + hair_sway * 0.4, hz - hair_len * 0.9), hr * 0.40, hr * 0.18),
    ]

    # 7. 거대 마녀 모자 (넓은 챙 · 라벤더 안감 · 이중 연보라 띠 · 꺾인 끝의 황금 별 장식)
    hat_z = hz + hr * 1.04
    out += [
        ell("robe", (hx - 0.5, 0, hat_z + 0.6), (17.0 * hat_s, 17.6 * hat_s, 1.3)),
        ell("violet", (hx - 0.5, 0, hat_z - 0.3), (16.5 * hat_s, 17.1 * hat_s, 1.0)),
        cone("robe", (hx - 0.6, 0, hat_z + 0.9), (hx - 1.8, 0, hat_z + 11.6 * hat_s), 9.2 * hat_s, 4.0 * hat_s),
        cap("robe", (hx - 1.8, 0, hat_z + 11.2 * hat_s), (hx - 7.8 * hat_s, 3.6 * hat_s, hat_z + 15.4 * hat_s), 3.8 * hat_s, 0.9 * hat_s),
        ell("lilac", (hx - 0.8, 0, hat_z + 3.0 * hat_s), (9.1 * hat_s, 9.1 * hat_s, 1.2)),
        ell("lilac", (hx - 1.2, 0, hat_z + 6.2 * hat_s), (7.4 * hat_s, 7.4 * hat_s, 1.0)),
        cap("gold", (hx - 7.8 * hat_s, 3.6 * hat_s, hat_z + 14.8 * hat_s),
            (hx - 8.2 * hat_s, 4.2 * hat_s, hat_z + 10.2 * hat_s), 0.45),
        sph("gold", (hx - 8.2 * hat_s, 4.2 * hat_s, hat_z + 8.8 * hat_s), 1.8 * hat_s),
    ]

    # 8. Cast 시전 별빛 마법 구체
    if cast > 0.0:
        ox_m = lean + 11.5 * bw + cast * 2.5
        oz_m = waist_z + torso_h * 0.48
        r_orb = 2.6 + cast * 2.4
        out += [
            sph("magic", (ox_m, 0, oz_m), r_orb),
            sph("gold", (ox_m + 0.5, 0, oz_m + 0.3), r_orb * 0.52),
            ell("magic", (ox_m, 0, oz_m), (r_orb * 1.5, r_orb * 1.5, 0.7)),
        ]

    meta = dict(lean=lean, hz=hz, hr=hr, blink=blink)
    return out, meta


def eye_ops(k, meta, ox, oy, skin_keys, eye_chars, eye_set_name):
    if k in (1, 2, 3):
        return []
    eset = EYE_SETS[eye_set_name]
    dir_key = {6: "front", 7: "se", 5: "sw", 0: "e", 4: "w"}[k]
    rows = eset[f"{dir_key}_blink" if meta["blink"] else dir_key]

    hx = meta["lean"] + 0.8
    hz = meta["hz"]
    hr = meta["hr"]
    z_off = eset["z_off"]
    if k == 0:
        anchor = (hx + hr * 0.88, -hr * 0.25, hz + z_off)
    elif k == 4:
        anchor = (hx + hr * 0.88, hr * 0.25, hz + z_off)
    elif k == 7:
        anchor = (hx + hr * 0.94, -hr * 0.04, hz + z_off)
    elif k == 5:
        anchor = (hx + hr * 0.94, hr * 0.04, hz + z_off)
    else:
        anchor = (hx + hr * 0.98, 0.0, hz + z_off)

    cx, cy = project_point(anchor, 45 * k, ox, oy)
    pw, ph = len(rows[0]), len(rows)
    x0 = cx - pw // 2 + eset["nudge"][k]
    y0 = cy - ph // 2

    ops = [f"    mask {skin_keys}"]
    for dy, row in enumerate(rows):
        for dx, ch in enumerate(row):
            if ch != "~":
                ops.append(f"        px {x0 + dx} {y0 + dy} {eye_chars[ch]}")
    ops.append("    end")
    return ops


# ══════════════════════════════════════════════════════════════════════════════
# 5가지 등신·화풍 정의 (2등신 SD → 3등신 → 4.5등신 → 6등신 → 8등신)
# ══════════════════════════════════════════════════════════════════════════════

BASE_RAMPS = {
    "skin": ("#f8d6c2", 0.075, 8),
    "hair": ("#dedaf0", 0.09, 8),
    "white": ("#f0eef8", 0.08, 6),
    "robe": ("#584e68", 0.095, 9),
    "tights": ("#645e72", 0.085, 7),
    "violet": ("#987ede", 0.10, 9),
    "indigo": ("#6e64be", 0.10, 9),
    "lilac": ("#c8b6ee", 0.085, 8),
    "bag": ("#90785a", 0.09, 7),
    "silver": ("#c8cedc", 0.09, 6),
    "gold": ("#f0c44e", 0.10, 8),
    "dark": ("#362e44", 0.075, 6),
    "magic": ("#c896ff", 0.07, 8),
}
GLOW = ("magic", "gold")

EYES_SPARKLE = {
    "E": "#d8a48e", "L": "#2a1e42", "D": "#3e309a", "M": "#806af4",
    "B": "#d8c4ff", "S": "#f2eff8", "W": "#ffffff", "C": "#f49eb0",
}
EYES_TOS = {
    "E": "#d4a08c", "L": "#3c2a38", "D": "#3e2f5c", "M": "#6d5c9e",
    "B": "#a898cc", "S": "#f4ecf0", "W": "#fffaf6", "C": "#eca0a6",
}
EYES_CRISP = {
    "E": "#d6a28e", "L": "#2c1e3c", "D": "#3c3288", "M": "#7664df",
    "B": "#c6b2fa", "S": "#f4f0f8", "W": "#ffffff", "C": "#f29eae",
}


def make_clips(cfg):
    return [
        ("Idle", 300, "loop", [
            build_witch_pose(cfg, bob=0.0, hair_sway=0.0),
            build_witch_pose(cfg, bob=-0.5, hair_sway=1.6),
            build_witch_pose(cfg, bob=-0.2, hair_sway=-1.4, blink=True),
        ]),
        ("Walk", 145, "loop", [
            build_witch_pose(cfg, bob=0.0, lx=1.0, rx=-1.0, lean=1.0, hair_sway=2.4),
            build_witch_pose(cfg, bob=1.1, lx=0.1, rx=0.1, rl=2.4, lean=1.4, hair_sway=3.6),
            build_witch_pose(cfg, bob=0.0, lx=-1.0, rx=1.0, lean=1.0, hair_sway=2.0),
            build_witch_pose(cfg, bob=1.1, lx=0.1, rx=0.1, ll=2.4, lean=1.4, hair_sway=3.4),
        ]),
        ("Cast", 140, "once", [
            build_witch_pose(cfg, bob=0.2, cast=0.4, hair_sway=1.5),
            build_witch_pose(cfg, bob=0.8, cast=0.9, hair_sway=3.2),
            build_witch_pose(cfg, bob=1.0, cast=1.2, hair_sway=4.2),
        ]),
    ]


STYLES = {
    # 1. 2.0등신 초미니 치비 SD
    "s1_sd2": dict(
        label="2등신 초미니 치비 SD",
        cell=(92, 96),
        origin=(46, 80),
        smooth=1.4,
        contour=3,
        eye_set="chibi_sparkle",
        eyes=EYES_SPARKLE,
        ramps=BASE_RAMPS,
        cfg=dict(
            head_r=8.8, leg_h=8.2, torso_h=9.2, neck_h=0.6,
            body_w=0.92, leg_w=0.95, skirt_hem=4.8, skirt_r=8.6, coat_hem=2.6, coat_sweep=5.2,
            arm_len=6.2, arm_out=8.4, hair_len_k=1.9, hat_s=0.96, stride=3.0,
        ),
    ),
    # 2. 3.0등신 클래식 RO/ToS SD
    "s2_chibi3": dict(
        label="3등신 클래식 SD (RO/ToS풍)",
        cell=(100, 116),
        origin=(50, 96),
        smooth=1.3,
        contour=3,
        eye_set="tos_doll",
        eyes=EYES_TOS,
        ramps=BASE_RAMPS,
        cfg=dict(
            head_r=8.2, leg_h=17.5, torso_h=14.2, neck_h=1.4,
            body_w=0.96, leg_w=0.96, skirt_hem=11.4, skirt_r=9.8, coat_hem=5.8, coat_sweep=7.2,
            arm_len=9.2, arm_out=9.4, hair_len_k=2.35, hat_s=0.96, stride=4.6,
        ),
    ),
    # 3. 4.5등신 미들 JRPG
    "s3_mid45": dict(
        label="4.5등신 미들 JRPG",
        cell=(112, 136),
        origin=(56, 114),
        smooth=1.2,
        contour=3,
        eye_set="mid_jrpg",
        eyes=EYES_CRISP,
        ramps=BASE_RAMPS,
        cfg=dict(
            head_r=7.2, leg_h=28.5, torso_h=19.2, neck_h=2.2,
            body_w=0.94, leg_w=0.95, skirt_hem=20.0, skirt_r=10.4, coat_hem=9.8, coat_sweep=9.2,
            arm_len=12.6, arm_out=10.6, hair_len_k=2.85, hat_s=0.94, stride=6.2,
        ),
    ),
    # 4. 6.0등신 하이엔드 서브컬처 액션
    "s4_tall6": dict(
        label="6등신 하이엔드 서브컬처",
        cell=(120, 156),
        origin=(60, 132),
        smooth=1.1,
        contour=3,
        eye_set="tall_anime",
        eyes=EYES_CRISP,
        ramps=BASE_RAMPS,
        cfg=dict(
            head_r=6.5, leg_h=39.5, torso_h=23.5, neck_h=2.8,
            body_w=0.92, leg_w=0.94, skirt_hem=28.5, skirt_r=11.2, coat_hem=12.8, coat_sweep=11.2,
            arm_len=15.8, arm_out=11.6, hair_len_k=3.35, hat_s=0.92, stride=7.6,
        ),
    ),
    # 5. 8.0등신 장신 리얼 일러스트
    "s5_real8": dict(
        label="8등신 장신 일러스트 도트",
        cell=(132, 180),
        origin=(66, 154),
        smooth=1.0,
        contour=3,
        eye_set="real8_fine",
        eyes=EYES_CRISP,
        ramps=BASE_RAMPS,
        cfg=dict(
            head_r=6.0, leg_h=53.0, torso_h=27.5, neck_h=3.4,
            body_w=0.90, leg_w=0.93, skirt_hem=39.5, skirt_r=11.8, coat_hem=16.5, coat_sweep=13.5,
            arm_len=19.2, arm_out=12.8, hair_len_k=3.9, hat_s=0.90, stride=9.2,
        ),
    ),
}


def build_canvas_text(name, spec):
    clips = make_clips(spec["cfg"])
    used = []
    for _, _, _, frames in clips:
        for prims, _ in frames:
            for line in prims:
                r = line.split()[1]
                if r not in used:
                    used.append(r)

    keys = iter(POOL)
    ramp_keys = {r: "".join(next(keys) for _ in range(5)) for r in used}
    eye_chars = {slot: next(keys) for slot in ("E", "L", "D", "M", "B", "S", "W", "C")}

    pal = ["palette"]
    for r, k in ramp_keys.items():
        base, step, hue = spec["ramps"][r]
        pal.append(f"    ramp {r} {k} from {base} at 1 step {step} hue {hue}")
    for slot, ch in eye_chars.items():
        pal.append(f"    {ch} {spec['eyes'][slot]}")
    glow_chars = "".join(ramp_keys[r] for r in GLOW if r in ramp_keys)
    pal.append(f"    {OUTLINE} #120c14")
    if glow_chars:
        pal.append(f"    glow {glow_chars}")
    pal.append("end")

    rim = [k[i] + k[i - 1] for r, k in ramp_keys.items() if r not in GLOW for i in range(1, 5)]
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
        f"// 여행하는 은발 마녀 — {spec['label']} (고도 {PITCH}°) — tools/iso_witch_styles.py 가 만든다.",
        "",
        *pal,
        "",
    ]

    for state, _, _, frames in clips:
        for k in range(8):
            for i, (prims, meta) in enumerate(frames):
                eyes = eye_ops(k, meta, ox, oy, skin_keys, eye_chars, spec["eye_set"])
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
    for state, ms, mode, frames in clips:
        lines.append(f"    clip {state} {ms} {mode}")
        for k in range(8):
            lines.append("        row " + " ".join(f"{state.lower()}_{k}_{i}" for i in range(len(frames))))
        lines.append("    end")
    lines += [
        "end",
        "",
        "output",
        f"    image iso_witch_{name}.png",
        f"    sheet iso_witch_{name}.sheet.ron",
        "end",
        "",
    ]
    return "\n".join(lines)


def main():
    targets = sys.argv[1:] or list(STYLES.keys())
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    for name in targets:
        if name not in STYLES:
            sys.exit(f"알 수 없는 스타일: {name} (가능: {', '.join(STYLES)})")
        out = OUT_DIR / f"iso_witch_{name}.canvas"
        out.write_text(build_canvas_text(name, STYLES[name]), encoding="utf-8", newline="\n")
        print(out)


if __name__ == "__main__":
    main()
