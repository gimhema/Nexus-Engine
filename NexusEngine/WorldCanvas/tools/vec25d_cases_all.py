"""WorldCanvas '벡터 + 2.5D' 하이브리드 — 원화 기반 ~4.9등신(서브컬처 전신 비율) 마스터 생성기 (case1 ~ case5).
- 전체 화면 크기(224×264, SCALE=2.8, ORIGIN=(112, 234))는 기존 SD 버전과 거의 동일하게 유지!
- 신체 비율만 원화 일러스트에 맞춰 조정:
    hr = 5.4 (머리 높이 ≈ 10.8), leg_h = 25.6 (늘씬한 긴 다리!), torso_h = 13.4, neck = 2.0 → 총 키 ≈ 51.7 (~4.8~5.0등신!)
- 섬세한 `smooth 0.75`, `ink 1.3`, 적응형 9× MSAA (`aa 3`), 캐릭터별 160×96 순수 벡터 얼굴 + 64×64 순수 벡터 의상/치마/망사 텍스처!
- 5종 전체(8방향 × Idle 4f + Walk 6f = 400프레임) 병렬 빌드.
"""
import math
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from iso8 import cap, ell, f, sph
from iso_monsters import toward
from iso_objhead import cone

ROOT = Path(r"C:\ws_git\Nexus-Engine\NexusEngine\WorldCanvas")
OUT_DIR = ROOT / "sprites" / "models"
WC = ROOT / "target" / "release" / "worldcanvas.exe"

CELL = (224, 264)
ORIGIN = (112, 234)
PITCH = 30
SCALE = 2.8

# 공통 ~4.9등신 서브컬처 원화 비율 상수 (전체 키 ≈ 51.7, 기존 SD 48.3 과 거의 같은 화면 크기!)
HR = 5.4
LEG_H = 25.6
TORSO_H = 13.4
NECK_H = 2.0


def n(v):
    return f"{v:.2f}"


def add_vec(a, b, s=1.0):
    return (a[0] + b[0] * s, a[1] + b[1] * s, a[2] + b[2] * s)


def ribbon(ramp, p0, p1, p2, r0, r1):
    return f"    ribbon {ramp} {' '.join(map(f, (*p0, *p1, *p2, r0, r1)))}"


# ══════════════════════════════════════════════════════════════════════════════
# 원화 일러스트(case1~case5)별 화풍 맞춤 128×80 순수 벡터 얼굴
# - case1: 2010s 미연시·VN 소프트 브러시 글로시 아이 (부드러운 에어브러시 그라데이션 + 대각 진주 하이라이트)
# - case2: 판타지 파스텔 수채·색연필 아이 (옅은 감청-갈색 색연필 속눈썹 + 투명 수채 하늘빛 홍채 + 폭신한 살구 홍조)
# - case3: 모던 플랫 셀애니 지토메 아이 (직선 윗눈꺼풀 + 칼같은 2단 형광 레몬옐로우 셀 홍채 + 넓은 에어브러시 홍조)
# - case4: 스트릿·VTuber 고대비 팝 츠리메 (굵은 제트블랙 윙 아이라인 + 네온 루비 발광 + 4각 다이아 별빛 반짝임!)
# - case5: 에어리 파스텔·라노벨 뽀샤시 아이 (검정 없는 옅은 코코아-라벤더 속눈썹 + 촉촉한 자수정 물방울 하이라이트!)
# ══════════════════════════════════════════════════════════════════════════════
FACE_CFGS = {
    "vec25d_case1": dict(
        art="vn_soft",
        brow="#683e58bb", lash="#341c2ecc", lid="#a46c7477",
        iris_top="#2e1e54", iris_mid="#7c60b8", iris_bot="#e8dafc",
        pupil="#201238", glow="#f6f0fffa", blush="#ff8aa258",
        eye_h=17.8, eye_w=17.6, droop=1.4, mouth="gentle_smile",
    ),
    "vec25d_case2": dict(
        art="watercolor_pastel",
        brow="#8e7aa8bb", lash="#343e72cc", lid="#9a80a077",
        iris_top="#164ea8", iris_mid="#38b2f8", iris_bot="#c8f6ff",
        pupil="#12306e", glow="#f0fefffa", blush="#ff969c78",
        eye_h=17.6, eye_w=18.2, droop=0.7, mouth="tiny_dot",
    ),
    "vec25d_case3": dict(
        art="cel_sleepy",
        brow="#9890a499", lash="#342a38dd", lid="#94747c66",
        iris_top="#b89006", iris_mid="#f4d81c", iris_bot="#ffff9a",
        pupil="#7c5c06", glow="#ffffe0f0", blush="#ff7a9276",
        eye_h=11.8, eye_w=18.0, droop=0.0, mouth="serene_dot",
    ),
    "vec25d_case4": dict(
        art="pop_tsurime",
        brow="#22101aee", lash="#160a12ff", lid="#884856aa",
        iris_top="#4c061c", iris_mid="#f01c58", iris_bot="#ff96b8",
        pupil="#26040e", glow="#ffe0ecfa", blush="#ff6e9068",
        eye_h=16.8, eye_w=18.2, droop=-1.8, mouth="happy_cat",
    ),
    "vec25d_case5": dict(
        art="airy_pastel",
        brow="#9aa4cc99", lash="#5c445ca8", lid="#b4889466",
        iris_top="#523c56", iris_mid="#9c7e9e", iris_bot="#f4eaf4",
        pupil="#3a283e", glow="#fffafffa", blush="#ff92aa74",
        eye_h=18.2, eye_w=18.4, droop=1.4, mouth="cute_open",
    ),
    "vec25d_case6": dict(
        art="noir_crimson",
        brow="#241826ee", lash="#0c0810ff", lid="#5c384499",
        iris_top="#4a0814", iris_mid="#e2263c", iris_bot="#ffa65c",
        pupil="#1c040a", glow="#ffeed0f8", blush="#ec648046",
        eye_h=15.6, eye_w=17.6, droop=-0.6, mouth="stoic_line",
    ),
    "vec25d_case7": dict(
        art="gacha_jewel",
        brow="#8692b8aa", lash="#242856e0", lid="#8c7ca080",
        iris_top="#0e2678", iris_mid="#1a88f2", iris_bot="#8ef8ff",
        pupil="#0c1848", glow="#ecfffffa", blush="#ff8aa264",
        eye_h=17.6, eye_w=18.2, droop=0.8, mouth="sweet_smile",
    ),
}


def make_face_case2(blink=False):
    """Case 2 (256×160): case2.jpg 원화 직계 — 2000s 파스텔 수채·색연필 화풍!
    - 크고 세로로 둥근 사파이어-하늘빛 수채 눈(큰 동공 광채·여린 남색 색연필 속눈썹)
    - 부드러운 일자 시스루 연보라 앞머리 & 옅은 수채 그림자
    - 눈 바로 아래 폭신한 살구-복숭아빛 수채 볼터치 + 작고 앙증맞은 'o' 입!
    """
    cmds = []
    add = lambda s: cmds.append("        " + s)
    # 1. 눈썹 (연보라-브라운 여린 색연필 선 — 앞머리 사이로 은은히 비침)
    for side, cx in ((-1, 72.0), (1, 184.0)):
        add(f"stroke #8e7aa6aa 3.0 1.4 d M {n(cx-side*18)} 46 Q {n(cx)} 40 {n(cx+side*20)} 47")

    # 2. 크고 맑은 수채 사파이어 눈
    for side, cx in ((-1, 72.0), (1, 184.0)):
        ey = 84.0
        ew, eh = 33.5, 33.5
        if blink:
            add(f"stroke #364072cc 5.6 2.2 d M {n(cx-28)} {n(ey+4)} Q {n(cx)} {n(ey-10)} {n(cx+28)} {n(ey+4)}")
            add(f"stroke #9c86a877 2.2 0.9 d M {n(cx-20)} {n(ey-14)} Q {n(cx)} {n(ey-22)} {n(cx+20)} {n(ey-14)}")
        else:
            # 맑은 흰자 + 연보라 윗눈꺼풀 수채 그림자
            add(f"ellipse {n(cx)} {n(ey+2)} {n(ew)} {n(eh)} 0 fill #fefcff grad #d8d0ec {n(cx)} {n(ey-eh)} {n(cx)} {n(ey-4)}")
            ix = cx + (3.2 if side == -1 else -3.2)
            irx, iry = 26.5, 31.5
            # 깊은 코발트 상단 → 맑은 하늘빛 중단 → 투명 아쿠아 수채 하단!
            add(f"ellipse {n(ix)} {n(ey+2.5)} {n(irx)} {n(iry)} 0 fill #12449c grad #34aef8 {n(ix)} {n(ey-iry*0.72)} {n(ix)} {n(ey+iry*0.52)}")
            add(f"glow {n(ix)} {n(ey+iry*0.54)} {n(irx*0.92)} {n(iry*0.52)} #c2f6fff4")
            add(f"glow {n(ix)} {n(ey+iry*0.64)} {n(irx*0.64)} {n(iry*0.34)} #f2fefffa")
            # 투명한 남색 동공 + 상단 수채 음영
            add(f"ellipse {n(ix)} {n(ey+1.5)} {n(irx*0.34)} {n(iry*0.40)} 0 fill #102e6cbb")
            add(f"ellipse {n(ix)} {n(ey-iry*0.50)} {n(irx*0.86)} {n(iry*0.38)} 0 fill #16449877")
            # 여리고 부드러운 남색-라벤더 색연필 속눈썹 (검정 절대 금지!)
            inner_x = cx - side * (ew * 0.94)
            outer_x = cx + side * (ew * 1.02)
            add(f"stroke #303a6ecc 4.2 8.2 d M {n(inner_x)} {n(ey-eh*0.32)} Q {n(cx)} {n(ey-eh*1.26)} {n(outer_x)} {n(ey-eh*0.24)}")
            add(f"stroke #303a6ecc 4.4 1.2 d M {n(outer_x-side*3)} {n(ey-eh*0.30)} Q {n(outer_x+side*6)} {n(ey-eh*0.44)} {n(outer_x+side*10)} {n(ey-eh*0.62)}")
            add(f"stroke #b48ca070 2.2 0.9 d M {n(cx-ew*0.45)} {n(ey+eh*0.95)} Q {n(cx)} {n(ey+eh*1.08)} {n(cx+ew*0.45)} {n(ey+eh*0.95)}")
            add(f"stroke #9c82a470 2.2 0.8 d M {n(cx-ew*0.60)} {n(ey-eh*1.06)} Q {n(cx)} {n(ey-eh*1.40)} {n(cx+ew*0.60)} {n(ey-eh*1.02)}")
            # 크고 몽환적인 수채 물방울 캣치라이트!
            add(f"ellipse {n(ix-irx*0.42)} {n(ey-iry*0.36)} {n(irx*0.40)} {n(iry*0.32)} -20 fill #ffffff")
            add(f"ellipse {n(ix+irx*0.36)} {n(ey+iry*0.42)} {n(irx*0.22)} {n(iry*0.20)} 0 fill #ffffffef")
            add(f"ellipse {n(ix+irx*0.42)} {n(ey-iry*0.22)} {n(irx*0.16)} {n(iry*0.16)} 0 fill #ffffffcc")

        # 눈 바로 아래 폭신한 살구-복숭아빛 수채 볼터치!
        bx = cx + side * 8.0
        add(f"glow {n(bx)} {n(ey+eh+10.0)} 42.0 20.0 #ff8e9694")

    # 3. 작고 앙증맞은 코 & 수줍은 'o' 점 입
    add("ellipse 128 109 2.0 2.4 0 fill #d8948c84")
    add("ellipse 128 126 5.2 4.2 0 fill #f88e9c stroke #b06072 2.2")

    # 4. 원화 시그니처: 이마를 부드럽게 덮는 일자 시스루 연보라 수채 앞머리 (투명한 틈새 + 부드러운 세로 결!)
    add("path fill #d6c4eeaa grad #b8a0d855 128 42 128 58 d M 0 40 L 256 40 L 256 56 L 0 56 Z")
    for x0, x1, tip_y in (
        (0, 24, 58), (22, 46, 52), (44, 70, 50), (68, 94, 48), (92, 116, 50),
        (114, 142, 52), (140, 164, 50), (162, 188, 48), (186, 212, 50), (210, 234, 52), (232, 256, 58),
    ):
        xm = (x0 + x1) * 0.5
        add(f"path fill #e4d8f8 grad #cab6ea 128 0 128 {tip_y} d M {x0} 0 L {x1} 0 L {n(x1-1)} {n(tip_y-12)} Q {n(xm)} {tip_y} {n(x0+1)} {n(tip_y-12)} Z")
        add(f"stroke #987ec2cc 2.0 0.8 d M {n(xm+2)} 6 L {n(xm)} {n(tip_y-1)}")
    # 앞머리 가로 수채 광택 띠
    add("glow 128 24 96 10 #ffffff78")
    return cmds


def make_face_case6(blink=False):
    """Case 6 (256×160): case6.webp 원화 직계 — 그래픽 누아르·고대비 사이버 쿠노이치!
    - 날카롭고 세련된 가로 아몬드형 붉은-호박빛 눈 + 굵직한 칠흑 아이라인
    - 칼같이 일자로 자른 칠흑 히메컷 앞머리 + 네온 핫핑크 광택 띠 + 눈 윗부분 강렬한 셀 캐스트 그림자!
    - 깨끗한 도자기 피부(볼터치 최소화) + 차가운 무표정 일자 입!
    """
    cmds = []
    add = lambda s: cmds.append("        " + s)
    # 1. 칼같은 턱선 하단 미세 쿨그레이 그림자
    add("glow 128 156 54 12 #52426242")

    # 2. 날카롭고 쿨한 가로 아몬드형 크림슨-호박빛 눈
    for side, cx in ((-1, 73.0), (1, 183.0)):
        ey = 84.0
        ew, eh = 34.0, 22.5
        if blink:
            add(f"stroke #0a060eff 7.2 3.4 d M {n(cx-30)} {n(ey+4)} Q {n(cx)} {n(ey+10)} {n(cx+30)} {n(ey+2)}")
        else:
            # 선명한 흰자 + 앞머리 아래 차가운 상단 셀 그림자
            add(f"ellipse {n(cx)} {n(ey+2)} {n(ew)} {n(eh)} 0 fill #fcf9fc grad #c2b6cc {n(cx)} {n(ey-eh)} {n(cx)} {n(ey-2)}")
            ix = cx + (2.5 if side == -1 else -2.5)
            irx, iry = 22.5, 21.5
            # 딥 크림슨 상단 → 선홍색 중단 → 불타는 앰버-골드 하단 발광!
            add(f"ellipse {n(ix)} {n(ey+2)} {n(irx)} {n(iry)} 0 fill #460612 grad #e82238 {n(ix)} {n(ey-iry*0.72)} {n(ix)} {n(ey+iry*0.42)}")
            add(f"glow {n(ix)} {n(ey+iry*0.52)} {n(irx*0.92)} {n(iry*0.48)} #ffb052ff")
            add(f"glow {n(ix)} {n(ey+iry*0.64)} {n(irx*0.58)} {n(iry*0.28)} #fff0c8f8")
            # 예리한 흑색 동공 + 진한 상단 그림자
            add(f"ellipse {n(ix)} {n(ey+1)} {n(irx*0.36)} {n(iry*0.42)} 0 fill #160408f5")
            add(f"ellipse {n(ix)} {n(ey-iry*0.50)} {n(irx*0.90)} {n(iry*0.42)} 0 fill #3c0610e0")
            # 굵직하고 예리한 제트블랙 코믹 잉크 아이라인 + 올라간 쿨 눈꼬리!
            inner_x = cx - side * (ew * 0.98)
            outer_x = cx + side * (ew * 1.06)
            add(f"stroke #09050dff 5.8 11.8 d M {n(inner_x)} {n(ey-eh*0.26)} Q {n(cx)} {n(ey-eh*1.22)} {n(outer_x)} {n(ey-eh*0.44)}")
            add(f"stroke #09050dff 7.2 1.4 d M {n(outer_x-side*3)} {n(ey-eh*0.50)} Q {n(outer_x+side*6)} {n(ey-eh*0.76)} {n(outer_x+side*12)} {n(ey-eh*1.06)}")
            # 바깥쪽 언더 아이라인
            add(f"stroke #140c18cc 3.2 1.0 d M {n(outer_x-side*4)} {n(ey+eh*0.70)} Q {n(cx+side*ew*0.35)} {n(ey+eh*1.04)} {n(cx-side*ew*0.25)} {n(ey+eh*1.00)}")
            # 날카로운 그래픽 화이트 캣치라이트 2점
            add(f"ellipse {n(ix-irx*0.42)} {n(ey-iry*0.34)} {n(irx*0.34)} {n(iry*0.28)} -16 fill #ffffff")
            add(f"ellipse {n(ix+irx*0.40)} {n(ey+iry*0.44)} {n(irx*0.18)} {n(iry*0.16)} 0 fill #fff6e8")

        # 극도로 절제된 쿨로즈 그림자 (귀여운 분홍 볼터치 대신 차가운 도자기 피부 유지!)
        add(f"glow {n(cx+side*12)} {n(ey+eh+10)} 26.0 11.0 #e0688026")

    # 3. 쿨하고 무표정한 작은 코·일자 입
    add("ellipse 128 109 1.8 2.2 0 fill #a8889078")
    add("stroke #663846 3.8 3.2 d M 119 127 L 137 127")

    # 4. 원화 핵심 시그니처: 칼같은 칠흑 일자 히메컷 앞머리 + 네온 핫핑크 광택 띠 + 강렬한 앞머리 캐스트 섀도우!
    # 앞머리 밑 강렬한 셀 캐스트 섀도우 (눈 바로 위를 누르는 그래픽 누아르 인상!)
    add("path fill #3c2e4858 d M 0 46 L 256 46 L 256 68 L 222 65 L 188 67 L 128 62 L 68 67 L 34 65 L 0 68 Z")
    # 칠흑-차콜 일자 히메 앞머리 블록 (중앙에 미세한 V트임 2곳!)
    add("path fill #2a2232 grad #120d18 128 0 128 58 d "
        "M 0 0 L 256 0 L 256 58 L 226 55 L 214 48 L 204 56 L 146 54 L 134 45 L 124 55 L 112 45 L 100 54 L 50 56 L 40 48 L 28 55 L 0 58 Z")
    # 앞머리 위 강렬한 네온 핫핑크/마젠타 광택 아크 (case6.webp 왼쪽·오른쪽 공통 시그니처!)
    add("path fill #ff78c8dd grad #ffaadcaa 128 16 128 32 d "
        "M 18 22 Q 72 14 128 18 Q 184 14 238 22 L 234 32 Q 184 24 128 28 Q 72 24 22 32 Z")
    # 날카로운 칠흑 앞머리 가닥 선 & 외곽 잉크선
    for sx in (36, 76, 108, 128, 148, 180, 220):
        add(f"stroke #0a060eff 2.6 1.2 d M {sx} 4 L {sx} 52")
    add("stroke #08040cff 3.2 3.2 d M 0 58 L 28 55 L 40 48 L 50 56 L 100 54 L 112 45 L 124 55 L 134 45 L 146 54 L 204 56 L 214 48 L 226 55 L 256 58")
    return cmds


def make_face_case7(blink=False):
    """Case 7 (256×160): case7.png 원화 직계 — 모던 하이디테일 가챠 보석 일러스트!
    - 맑고 넓은 사파이어→일렉트릭 시안→발광 아쿠아 보석 눈 + 시그니처 눈꼬리 코랄-핑크 포인트!
    - 얇은 페리윙클 눈썹 위로 투명하게 비치는 극세 설백 시스루 앞머리 + 왼이마(+Y) 교차 네이비·핑크 헤어핀!
    - 화사한 복숭아-로즈 홍조 + 사랑스럽고 섬세한 작은 미소!
    """
    cmds = []
    add = lambda s: cmds.append("        " + s)
    # 1. 투명한 설백 앞머리 사이로 비치는 섬세한 연인디고 눈썹!
    for side, cx in ((-1, 70.0), (1, 186.0)):
        add(f"stroke #7684b4cc 3.2 1.4 d M {n(cx-side*18)} 50 Q {n(cx)} 43 {n(cx+side*20)} 51")

    # 2. 보석처럼 투명하고 찬란한 사파이어-아쿠아 가챠 아이!
    for side, cx in ((-1, 70.0), (1, 186.0)):
        ey = 84.0
        ew, eh = 33.5, 29.0
        if blink:
            add(f"stroke #222858e0 5.6 2.2 d M {n(cx-28)} {n(ey+4)} Q {n(cx)} {n(ey-10)} {n(cx+28)} {n(ey+4)}")
            add(f"stroke #8e7ca477 2.2 0.9 d M {n(cx-20)} {n(ey-14)} Q {n(cx)} {n(ey-22)} {n(cx+20)} {n(ey-14)}")
        else:
            # 크리스탈 흰자 + 맑은 페리윙클 윗눈꺼풀 음영
            add(f"ellipse {n(cx)} {n(ey+2)} {n(ew)} {n(eh)} 0 fill #fefeff grad #d6dcf4 {n(cx)} {n(ey-eh)} {n(cx)} {n(ey-3)}")
            ix = cx + (3.2 if side == -1 else -3.2)
            irx, iry = 25.0, 26.8
            # 깊은 로열 네이비 → 일렉트릭 세룰리안 → 눈부신 아쿠아 발광 초승달!
            add(f"ellipse {n(ix)} {n(ey+2)} {n(irx)} {n(iry)} 0 fill #0c2278 grad #168cf8 {n(ix)} {n(ey-iry*0.70)} {n(ix)} {n(ey+iry*0.44)}")
            add(f"glow {n(ix)} {n(ey+iry*0.52)} {n(irx*0.95)} {n(iry*0.52)} #8cf8fff8")
            add(f"glow {n(ix)} {n(ey+iry*0.64)} {n(irx*0.62)} {n(iry*0.32)} #eafffffa")
            # 깊은 사파이어 동공 & 상단 그림자
            add(f"ellipse {n(ix)} {n(ey+1)} {n(irx*0.36)} {n(iry*0.40)} 0 fill #0a1648e6")
            add(f"ellipse {n(ix)} {n(ey-iry*0.50)} {n(irx*0.88)} {n(iry*0.38)} 0 fill #0e2478bb")
            inner_x = cx - side * (ew * 0.96)
            outer_x = cx + side * (ew * 1.04)
            # 원화 핵심 포인트: 눈꼬리 선명한 코랄-핑크 아이라인 블러시!
            add(f"stroke #ff5c84dd 6.0 2.0 d M {n(outer_x-side*7)} {n(ey-eh*0.24)} Q {n(outer_x+side*5)} {n(ey-eh*0.40)} {n(outer_x+side*12)} {n(ey-eh*0.56)}")
            # 초극세 딥인디고 곡선 속눈썹 + 날렵한 끝단!
            add(f"stroke #1c2458ee 4.4 9.2 d M {n(inner_x)} {n(ey-eh*0.34)} Q {n(cx)} {n(ey-eh*1.28)} {n(outer_x)} {n(ey-eh*0.28)}")
            add(f"stroke #1c2458ee 5.0 1.2 d M {n(outer_x-side*3)} {n(ey-eh*0.38)} Q {n(outer_x+side*6)} {n(ey-eh*0.56)} {n(outer_x+side*10)} {n(ey-eh*0.82)}")
            add(f"stroke #9c88b077 2.2 0.8 d M {n(cx-ew*0.48)} {n(ey+eh*0.95)} Q {n(cx)} {n(ey+eh*1.08)} {n(cx+ew*0.48)} {n(ey+eh*0.95)}")
            add(f"stroke #8c7ca080 2.4 0.9 d M {n(cx-ew*0.64)} {n(ey-eh*1.10)} Q {n(cx)} {n(ey-eh*1.46)} {n(cx+ew*0.64)} {n(ey-eh*1.06)}")
            # 4점 크리스탈 보석 캣치라이트!
            add(f"ellipse {n(ix-irx*0.40)} {n(ey-iry*0.36)} {n(irx*0.38)} {n(iry*0.30)} -22 fill #ffffff")
            add(f"ellipse {n(ix+irx*0.42)} {n(ey+iry*0.40)} {n(irx*0.22)} {n(iry*0.20)} 0 fill #e8fffffa")
            add(f"ellipse {n(ix+irx*0.44)} {n(ey-iry*0.22)} {n(irx*0.16)} {n(iry*0.16)} 0 fill #ffffffdd")
            add(f"ellipse {n(ix-irx*0.18)} {n(ey+iry*0.56)} {n(irx*0.14)} {n(iry*0.12)} 0 fill #ffffffcc")

        # 화사한 로즈-피치 홍조
        bx = cx + side * 9.0
        add(f"glow {n(bx)} {n(ey+eh+11.0)} 38.0 18.0 #ff8ca864")

    # 3. 섬세한 작은 코 & 사랑스러운 가챠 미소!
    add("ellipse 128 109 1.8 2.2 0 fill #d4949278")
    add("stroke #b85c74 3.6 2.6 d M 117 124 Q 128 133 139 124")

    # 4. 원화 핵심 시그니처: 눈썹이 투명하게 비치는 설백 극세 시스루 앞머리 + 왼이마(+Y) 교차 네이비·핑크 헤어핀!
    # 이마 상단 은은한 아이스블루 그림자
    add("path fill #b4c4f044 d M 0 0 L 256 0 L 256 42 L 0 42 Z")
    # 뾰족하고 가녀린 반투명 설백 앞머리 가닥들 (사이사이 눈썹이 비침!)
    for xm, w0, tip_y in (
        (14, 18, 66), (38, 15, 58), (62, 13, 55), (86, 14, 60), (108, 12, 62),
        (128, 14, 65), (148, 12, 61), (170, 14, 59), (194, 13, 55), (218, 15, 58), (242, 18, 66),
    ):
        add(f"path fill #fafcffd8 grad #dce6ffba {xm} 0 {xm} {tip_y} d M {n(xm-w0)} 0 L {n(xm+w0)} 0 Q {n(xm+w0*0.4)} {n(tip_y*0.65)} {xm} {tip_y} Q {n(xm-w0*0.4)} {n(tip_y*0.65)} {n(xm-w0)} 0 Z")
        add(f"stroke #8e9cd688 1.5 0.6 d M {n(xm-w0*0.45)} 2 Q {n(xm-w0*0.2)} {n(tip_y*0.6)} {xm} {tip_y}")
    # 원화 왼쪽 이마(뷰어 우측 x=156..196) 시그니처 네이비 & 핑크 평행 헤어핀 2개!
    add("stroke #242854ff 4.8 4.4 d M 158 31 L 194 46")
    add("stroke #ff4c7eff 4.4 4.0 d M 154 40 L 190 55")
    return cmds


def make_vector_face(case_id, blink=False):
    if case_id == "vec25d_case2":
        return make_face_case2(blink=blink)
    if case_id == "vec25d_case6":
        return make_face_case6(blink=blink)
    if case_id == "vec25d_case7":
        return make_face_case7(blink=blink)
    cmds = []
    add = lambda s: cmds.append("        " + s)
    c = FACE_CFGS[case_id]
    art = c["art"]
    sleepy = (art == "cel_sleepy")

    for side, cx in ((-1, 35.0), (1, 93.0)):
        ey = 39.0
        ew, eh = c["eye_w"], c["eye_h"]
        dr = c["droop"]

        # 화풍별 눈썹 두께·질감
        by = ey - eh - 6.5
        bw0, bw1 = (1.8, 0.9) if art in ("watercolor_pastel", "airy_pastel") else (2.4, 1.2)
        add(f"stroke {c['brow']} {bw0} {bw1} d M {n(cx-side*11)} {n(by-0.5)} Q {n(cx)} {n(by-2.8)} {n(cx+side*12)} {n(by+dr*0.4)}")

        if blink:
            if sleepy:
                add(f"stroke {c['lash']} 3.6 1.8 d M {n(cx-15)} {n(ey+2)} Q {n(cx)} {n(ey+6.2)} {n(cx+15)} {n(ey+2)}")
            elif art == "pop_tsurime":
                add(f"stroke {c['lash']} 5.2 2.4 d M {n(cx-15)} {n(ey+2.5)} Q {n(cx)} {n(ey-6.8)} {n(cx+15)} {n(ey+2.0)}")
            else:
                lw0 = 3.2 if art in ("watercolor_pastel", "airy_pastel") else 3.8
                add(f"stroke {c['lash']} {lw0} 1.5 d M {n(cx-15)} {n(ey+2.5)} Q {n(cx)} {n(ey-5.8)} {n(cx+15)} {n(ey+2.5)}")
            add(f"stroke {c['lid']} 1.3 0.5 d M {n(cx-10)} {n(ey-8)} Q {n(cx)} {n(ey-12)} {n(cx+10)} {n(ey-8)}")
        elif art == "cel_sleepy":
            # Case 3: 모던 플랫 셀애니 지토메 (직선 윗눈꺼풀 + 깔끔한 2단 레몬옐로우 셀 홍채!)
            add(f"path fill #faf7f9 grad #e2dce8 {n(cx)} {n(ey-8)} {n(cx)} {n(ey+1)} d "
                f"M {n(cx-16.5)} {n(ey-5.5)} L {n(cx+16.5)} {n(ey-5.5)} "
                f"Q {n(cx+17)} {n(ey+8.5)} {n(cx)} {n(ey+10.5)} Q {n(cx-17)} {n(ey+8.5)} {n(cx-16.5)} {n(ey-5.5)} Z")
            ix = cx + (1.2 if side == -1 else -1.2)
            add(f"ellipse {n(ix)} {n(ey+1.8)} 12.2 9.4 0 fill {c['iris_mid']}")
            add(f"path fill {c['iris_top']} d M {n(ix-12.5)} {n(ey-5.5)} L {n(ix+12.5)} {n(ey-5.5)} L {n(ix+11.5)} {n(ey+0.5)} L {n(ix-11.5)} {n(ey+0.5)} Z")
            add(f"ellipse {n(ix)} {n(ey+6.4)} 9.2 3.8 0 fill {c['iris_bot']}ee")
            add(f"ellipse {n(ix)} {n(ey+1.6)} 4.0 4.4 0 fill {c['pupil']}cc")
            # 직선적 극세필 지토메 아이라인
            add(f"stroke {c['lash']} 4.4 2.4 d M {n(cx-17.5)} {n(ey-5.5)} L {n(cx+17.5)} {n(ey-5.5)}")
            add(f"stroke {c['lash']} 2.2 0.7 d M {n(cx+side*16.0)} {n(ey-5.5)} L {n(cx+side*20.0)} {n(ey-6.5)}")
            add(f"stroke #b4889077 1.3 0.5 d M {n(cx-10)} {n(ey+10.5)} Q {n(cx)} {n(ey+11.8)} {n(cx+10)} {n(ey+10.5)}")
            # 깔끔한 셀 하이라이트 2점
            add(f"ellipse {n(ix-5.0)} {n(ey-1.6)} 3.4 2.2 0 fill #ffffff")
            add(f"ellipse {n(ix+4.8)} {n(ey+5.6)} 2.0 1.6 0 fill #ffffffdd")
        elif art == "pop_tsurime":
            # Case 4: 스트릿·VTuber 고대비 츠리메 + 굵은 제트블랙 윙 아이라인 + 4각 다이아 별빛 하이라이트!
            add(f"ellipse {n(cx)} {n(ey+1.0)} {n(ew)} {n(eh)} 0 fill #fdfafc grad #dad0e4 {n(cx)} {n(ey-eh)} {n(cx)} {n(ey-2)}")
            ix = cx + (1.8 if side == -1 else -1.8)
            irx, iry = ew * 0.72, eh * 0.90
            add(f"ellipse {n(ix)} {n(ey+1.0)} {n(irx)} {n(iry)} 0 fill {c['iris_top']} grad {c['iris_mid']} {n(ix)} {n(ey-iry*0.7)} {n(ix)} {n(ey+iry*0.45)}")
            add(f"glow {n(ix)} {n(ey+iry*0.56)} {n(irx*0.92)} {n(iry*0.50)} {c['iris_bot']}ff")
            add(f"glow {n(ix)} {n(ey+iry*0.66)} {n(irx*0.64)} {n(iry*0.32)} {c['glow']}")
            add(f"ellipse {n(ix)} {n(ey+0.8)} {n(irx*0.38)} {n(iry*0.44)} 0 fill {c['pupil']}ee")
            add(f"ellipse {n(ix)} {n(ey-iry*0.52)} {n(irx*0.88)} {n(iry*0.42)} 0 fill {c['iris_top']}cc")
            inner_x = cx - side * (ew * 0.96)
            outer_x = cx + side * (ew * 1.04)
            # 굵고 날카로운 제트블랙 고양이 눈매 윙 아이라인!
            add(f"stroke {c['lash']} 3.4 6.8 d M {n(inner_x)} {n(ey-eh*0.30)} Q {n(cx)} {n(ey-eh*1.32)} {n(outer_x)} {n(ey-eh*0.38+dr)}")
            add(f"stroke {c['lash']} 4.8 1.0 d M {n(outer_x-side*1.5)} {n(ey-eh*0.44+dr)} Q {n(outer_x+side*3.8)} {n(ey-eh*0.72+dr*0.6)} {n(outer_x+side*6.8)} {n(ey-eh*1.12+dr*0.4)}")
            # 바깥쪽 언더 아이라인 액센트
            add(f"stroke {c['lash']} 2.2 0.8 d M {n(outer_x-side*2.0)} {n(ey+eh*0.72+dr*0.4)} Q {n(cx+side*ew*0.4)} {n(ey+eh*1.04)} {n(cx-side*ew*0.2)} {n(ey+eh*1.02)}")
            add(f"stroke {c['lid']} 1.9 0.7 d M {n(cx-ew*0.65)} {n(ey-eh*1.12)} Q {n(cx)} {n(ey-eh*1.52)} {n(cx+ew*0.68)} {n(ey-eh*1.08+dr*0.4)}")
            # VTuber 4각 다이아 별빛 하이라이트 + 강렬한 캣치라이트!
            sx, sy = ix - irx * 0.42, ey - iry * 0.36
            add(f"path fill #ffffff d M {n(sx)} {n(sy-5.2)} L {n(sx+2.0)} {n(sy-1.6)} L {n(sx+5.2)} {n(sy)} L {n(sx+2.0)} {n(sy+1.6)} L {n(sx)} {n(sy+5.2)} L {n(sx-2.0)} {n(sy+1.6)} L {n(sx-5.2)} {n(sy)} L {n(sx-2.0)} {n(sy-1.6)} Z")
            add(f"ellipse {n(ix+irx*0.42)} {n(ey+iry*0.42)} {n(irx*0.22)} {n(iry*0.18)} 0 fill #ffffff")
        elif art == "noir_crimson":
            # Case 6: 그래픽 누아르 쿠노이치 — 굵은 칠흑 상단 아이라인 + 붉은-호박빛 발광 홍채 + 쿨한 무표정!
            add(f"ellipse {n(cx)} {n(ey+1.2)} {n(ew)} {n(eh)} 0 fill #fbf8fa grad #cdc2d4 {n(cx)} {n(ey-eh)} {n(cx)} {n(ey-1)}")
            ix = cx + (1.6 if side == -1 else -1.6)
            irx, iry = ew * 0.68, eh * 0.90
            add(f"ellipse {n(ix)} {n(ey+1.4)} {n(irx)} {n(iry)} 0 fill {c['iris_top']} grad {c['iris_mid']} {n(ix)} {n(ey-iry*0.75)} {n(ix)} {n(ey+iry*0.45)}")
            add(f"glow {n(ix)} {n(ey+iry*0.54)} {n(irx*0.92)} {n(iry*0.48)} {c['iris_bot']}ff")
            add(f"glow {n(ix)} {n(ey+iry*0.64)} {n(irx*0.60)} {n(iry*0.30)} {c['glow']}")
            add(f"ellipse {n(ix)} {n(ey+1.0)} {n(irx*0.38)} {n(iry*0.42)} 0 fill {c['pupil']}f0")
            add(f"ellipse {n(ix)} {n(ey-iry*0.52)} {n(irx*0.90)} {n(iry*0.42)} 0 fill {c['iris_top']}dd")
            inner_x = cx - side * (ew * 0.98)
            outer_x = cx + side * (ew * 1.04)
            # 굵고 강렬한 제트블랙 누아르 아이라인 + 날카로운 눈꼬리
            add(f"stroke {c['lash']} 3.2 6.4 d M {n(inner_x)} {n(ey-eh*0.32)} Q {n(cx)} {n(ey-eh*1.26)} {n(outer_x)} {n(ey-eh*0.34+dr)}")
            add(f"stroke {c['lash']} 4.2 0.8 d M {n(outer_x-side*1.5)} {n(ey-eh*0.40+dr)} Q {n(outer_x+side*3.2)} {n(ey-eh*0.56+dr)} {n(outer_x+side*5.6)} {n(ey-eh*0.78+dr)}")
            add(f"stroke #1c121caa 1.8 0.7 d M {n(outer_x-side*2.2)} {n(ey+eh*0.78)} Q {n(cx+side*ew*0.35)} {n(ey+eh*1.04)} {n(cx-side*ew*0.25)} {n(ey+eh*1.02)}")
            add(f"stroke {c['lid']} 1.6 0.6 d M {n(cx-ew*0.62)} {n(ey-eh*1.08)} Q {n(cx)} {n(ey-eh*1.44)} {n(cx+ew*0.64)} {n(ey-eh*1.06)}")
            # 강렬한 그래픽 캣치라이트 2점
            add(f"ellipse {n(ix-irx*0.40)} {n(ey-iry*0.36)} {n(irx*0.36)} {n(iry*0.28)} -18 fill #ffffff")
            add(f"ellipse {n(ix+irx*0.40)} {n(ey+iry*0.46)} {n(irx*0.18)} {n(iry*0.16)} 0 fill #fff6ee")
        elif art == "gacha_jewel":
            # Case 7: 모던 하이디테일 가챠 보석 아이 — 깊은 사파이어→일렉트릭 시안→발광 아쿠아 + 눈꼬리 코랄 핑크 + 다중 보석 스파클!
            add(f"ellipse {n(cx)} {n(ey+1.0)} {n(ew)} {n(eh)} 0 fill #fefeff grad #d8ddf0 {n(cx)} {n(ey-eh)} {n(cx)} {n(ey-1.5)}")
            ix = cx + (1.8 if side == -1 else -1.8)
            irx, iry = ew * 0.72, eh * 0.92
            add(f"ellipse {n(ix)} {n(ey+1.2)} {n(irx)} {n(iry)} 0 fill {c['iris_top']} grad {c['iris_mid']} {n(ix)} {n(ey-iry*0.72)} {n(ix)} {n(ey+iry*0.48)}")
            add(f"glow {n(ix)} {n(ey+iry*0.54)} {n(irx*0.95)} {n(iry*0.52)} {c['iris_bot']}f8")
            add(f"glow {n(ix)} {n(ey+iry*0.66)} {n(irx*0.64)} {n(iry*0.32)} {c['glow']}")
            # 보석 링 & 깊은 네이비 동공
            add(f"ellipse {n(ix)} {n(ey+0.6)} {n(irx*0.38)} {n(iry*0.42)} 0 fill {c['pupil']}dd")
            add(f"ellipse {n(ix)} {n(ey-iry*0.52)} {n(irx*0.88)} {n(iry*0.38)} 0 fill {c['iris_top']}bb")
            inner_x = cx - side * (ew * 0.96)
            outer_x = cx + side * (ew * 1.02)
            # 정교한 인디고 속눈썹 + 눈꼬리 코랄-핑크 포인트(원화 특징!)
            add(f"stroke #ff6c88bb 2.6 1.0 d M {n(outer_x-side*3.2)} {n(ey-eh*0.26+dr)} Q {n(outer_x+side*2.2)} {n(ey-eh*0.44+dr)} {n(outer_x+side*5.2)} {n(ey-eh*0.62+dr)}")
            add(f"stroke {c['lash']} 2.4 5.0 d M {n(inner_x)} {n(ey-eh*0.36)} Q {n(cx)} {n(ey-eh*1.30)} {n(outer_x)} {n(ey-eh*0.32+dr)}")
            add(f"stroke {c['lash']} 2.8 0.7 d M {n(outer_x-side*1.5)} {n(ey-eh*0.42+dr)} Q {n(outer_x+side*3.0)} {n(ey-eh*0.58+dr)} {n(outer_x+side*5.0)} {n(ey-eh*0.82+dr)}")
            add(f"stroke #9c88a877 1.3 0.5 d M {n(cx-ew*0.50)} {n(ey+eh*0.95)} Q {n(cx)} {n(ey+eh*1.08)} {n(cx+ew*0.50)} {n(ey+eh*0.95)}")
            add(f"stroke {c['lid']} 1.4 0.5 d M {n(cx-ew*0.64)} {n(ey-eh*1.12)} Q {n(cx)} {n(ey-eh*1.48)} {n(cx+ew*0.64)} {n(ey-eh*1.08+dr*0.4)}")
            # 다중 보석 스파클 캣치라이트!
            add(f"ellipse {n(ix-irx*0.40)} {n(ey-iry*0.36)} {n(irx*0.38)} {n(iry*0.30)} -22 fill #ffffff")
            add(f"ellipse {n(ix+irx*0.42)} {n(ey+iry*0.42)} {n(irx*0.22)} {n(iry*0.20)} 0 fill #e8fffffa")
            add(f"ellipse {n(ix+irx*0.44)} {n(ey-iry*0.24)} {n(irx*0.16)} {n(iry*0.16)} 0 fill #ffffffdd")
            add(f"ellipse {n(ix-irx*0.18)} {n(ey+iry*0.56)} {n(irx*0.14)} {n(iry*0.12)} 0 fill #ffffffcc")
        else:
            # vn_soft / watercolor_pastel / airy_pastel — 각 화풍별 선 굵기·홍채 투명도·하이라이트 차별화!
            sclera_sh = "#e6dff0" if art == "airy_pastel" else "#dcd4e8"
            add(f"ellipse {n(cx)} {n(ey+1.0)} {n(ew)} {n(eh)} 0 fill #fdfafc grad {sclera_sh} {n(cx)} {n(ey-eh)} {n(cx)} {n(ey-2)}")
            ix = cx + (1.8 if side == -1 else -1.8)
            irx, iry = ew * 0.72, eh * 0.90
            add(f"ellipse {n(ix)} {n(ey+1.2)} {n(irx)} {n(iry)} 0 fill {c['iris_top']} grad {c['iris_mid']} {n(ix)} {n(ey-iry*0.75)} {n(ix)} {n(ey+iry*0.58)}")
            add(f"glow {n(ix)} {n(ey+iry*0.56)} {n(irx*0.92)} {n(iry*0.50)} {c['iris_bot']}f2")
            add(f"glow {n(ix)} {n(ey+iry*0.66)} {n(irx*0.64)} {n(iry*0.32)} {c['glow']}")
            # 에어리/수채화는 동공을 투명하게, VN은 깊은 보석 그라데이션!
            pup_a = "99" if art == "airy_pastel" else ("bb" if art == "watercolor_pastel" else "dd")
            add(f"ellipse {n(ix)} {n(ey+0.8)} {n(irx*0.36)} {n(iry*0.40)} 0 fill {c['pupil']}{pup_a}")
            top_sh_a = "66" if art == "airy_pastel" else ("77" if art == "watercolor_pastel" else "aa")
            add(f"ellipse {n(ix)} {n(ey-iry*0.52)} {n(irx*0.86)} {n(iry*0.38)} 0 fill {c['iris_top']}{top_sh_a}")
            inner_x = cx - side * (ew * 0.96)
            outer_x = cx + side * (ew * 1.02)
            # 수채/에어리는 가볍고 옅은 색선 속눈썹, VN은 섬세하고 깊은 속눈썹
            if art == "airy_pastel":
                lw0, lw1 = 2.0, 4.0
            elif art == "watercolor_pastel":
                lw0, lw1 = 2.2, 4.4
            else:
                lw0, lw1 = 2.4, 5.0
            add(f"stroke {c['lash']} {lw0} {lw1} d M {n(inner_x)} {n(ey-eh*0.35)} Q {n(cx)} {n(ey-eh*1.28)} {n(outer_x)} {n(ey-eh*0.32+dr)}")
            add(f"stroke {c['lash']} {lw1*0.6} 0.7 d M {n(outer_x-side*1.5)} {n(ey-eh*0.42+dr)} Q {n(outer_x+side*3.0)} {n(ey-eh*0.56+dr*0.5)} {n(outer_x+side*4.8)} {n(ey-eh*0.80+dr*0.4)}")
            if art != "airy_pastel":
                add(f"stroke #be8c9680 1.4 0.6 d M {n(cx-ew*0.48)} {n(ey+eh*0.95)} Q {n(cx)} {n(ey+eh*1.10)} {n(cx+ew*0.48)} {n(ey+eh*0.95)}")
            add(f"stroke {c['lid']} 1.4 0.5 d M {n(cx-ew*0.62)} {n(ey-eh*1.10)} Q {n(cx)} {n(ey-eh*1.46)} {n(cx+ew*0.62)} {n(ey-eh*1.05+dr*0.4)}")
            # 화풍별 캣치라이트 (VN=진주 대각선, 수채=물방울, 에어리=3점 버블 스파클!)
            add(f"ellipse {n(ix-irx*0.42)} {n(ey-iry*0.38)} {n(irx*0.38)} {n(iry*0.28)} -22 fill #ffffff")
            add(f"ellipse {n(ix+irx*0.38)} {n(ey+iry*0.44)} {n(irx*0.20)} {n(iry*0.18)} 0 fill #ffffffef")
            if art == "airy_pastel":
                add(f"ellipse {n(ix+irx*0.44)} {n(ey-iry*0.26)} {n(irx*0.18)} {n(iry*0.18)} 0 fill #ffffffdd")
                add(f"ellipse {n(ix-irx*0.16)} {n(ey+iry*0.56)} {n(irx*0.14)} {n(iry*0.12)} 0 fill #ffffffcc")
            elif art == "watercolor_pastel":
                add(f"ellipse {n(ix+irx*0.46)} {n(ey-iry*0.20)} {n(irx*0.16)} {n(iry*0.16)} 0 fill #ffffffcc")
            else:
                add(f"ellipse {n(ix+irx*0.46)} {n(ey-iry*0.22)} {n(irx*0.12)} {n(iry*0.12)} 0 fill #ffffffaa")

        # 화풍별 볼터치 (수채/VN/에어리/가챠는 폭신한 에어브러시 워시, 누아르는 절제된 쿨로즈, 팝은 샤프 빗금!)
        bx = cx + side * 5.0
        if art in ("watercolor_pastel", "airy_pastel", "cel_sleepy", "gacha_jewel"):
            add(f"glow {n(bx)} {n(ey+eh+5.0)} 21.0 10.5 {c['blush']}")
        elif art in ("vn_soft", "noir_crimson"):
            add(f"glow {n(bx)} {n(ey+eh+5.5)} 17.5 8.5 {c['blush']}")
        else:
            add(f"glow {n(bx)} {n(ey+eh+5.5)} 16.5 8.0 {c['blush']}")
            add(f"stroke #f4729299 1.6 0.8 d M {n(bx-4)} {n(ey+eh+3.5)} L {n(bx-2)} {n(ey+eh+7.5)}")
            add(f"stroke #f4729299 1.6 0.8 d M {n(bx+2)} {n(ey+eh+3.5)} L {n(bx+4)} {n(ey+eh+7.5)}")

    # Case 4 시그니처 앞머리 X 헤어핀 포인트!
    if art == "pop_tsurime":
        add("stroke #1a1018ee 2.6 2.6 d M 72.0 8.5 L 82.0 18.5")
        add("stroke #1a1018ee 2.6 2.6 d M 82.0 8.5 L 72.0 18.5")

    add("ellipse 64 53.5 1.1 1.4 0 fill #d0908880")
    m = c["mouth"]
    if m == "gentle_smile":
        add("stroke #a8646c 2.2 1.4 d M 59.0 62.5 Q 64.0 66.0 69.0 62.5")
    elif m == "sweet_smile":
        add("stroke #bc6e7c 2.0 1.4 d M 59.2 62.2 Q 64.0 65.8 68.8 62.2")
    elif m == "stoic_line":
        add("stroke #884e58 2.0 1.6 d M 60.5 63.6 Q 64.0 63.2 67.5 63.6")
    elif m == "tiny_dot":
        add("ellipse 64 63.0 2.4 1.9 0 fill #f8a2a8 stroke #b87480 1.0")
    elif m == "serene_dot":
        add("stroke #b0727a 2.0 1.6 d M 61.5 63.5 Q 64.0 64.4 66.5 63.5")
    elif m == "happy_cat":
        add("path fill #fa96a2 grad #dc5c70 64 60 64 69 stroke #8a404c 2.0 d M 57.5 61.5 Q 64.0 60.4 70.5 61.5 Q 68.8 68.8 64.0 69.4 Q 59.2 68.8 57.5 61.5 Z")
        add("ellipse 64 66.4 3.8 1.8 0 fill #ffc8ccbb")
    elif m == "cute_open":
        add("path fill #fca6ae grad #e47886 64 60 64 68 stroke #b8707c 1.4 d M 59.0 62.0 Q 64.0 60.9 69.0 62.0 Q 67.8 68.0 64.0 68.4 Q 60.2 68.0 59.0 62.0 Z")
        add("ellipse 64 66.0 3.4 1.7 0 fill #ffd6dacc")
    return cmds


# ══════════════════════════════════════════════════════════════════════════════
# 5종 전용 64×64 순수 벡터 텍스처
# ══════════════════════════════════════════════════════════════════════════════
def make_case1_plaid_tex():
    cmds = []
    add = lambda s: cmds.append("        " + s)
    for x in (0, 32):
        add(f"path fill #1c203299 d M {x} 0 L {x+8} 0 L {x+8} 54 L {x} 54 Z")
    for x in (16, 48):
        add(f"path fill #606e8866 d M {x} 0 L {x+6} 0 L {x+6} 54 L {x} 54 Z")
        add(f"stroke #dce2f455 1.4 1.4 d M {x+3} 0 L {x+3} 54")
    for y in (12, 34):
        add(f"path fill #1c203288 d M 0 {y} L 64 {y} L 64 {y+6} L 0 {y+6} Z")
    for y in (23, 44):
        add(f"path fill #62728e66 d M 0 {y} L 64 {y} L 64 {y+5} L 0 {y+5} Z")
        add(f"stroke #e4e8f858 1.4 1.4 d M 0 {y+2.5} L 64 {y+2.5}")
    add("path fill #1e1c28ee d M 0 53 L 64 53 L 64 64 L 0 64 Z")
    for x in range(4, 64, 8):
        add(f"ellipse {x} 57 3.8 4.2 0 fill #322e42 stroke #12101a 1.4")
        add(f"ellipse {x} 56 1.4 1.4 0 fill #58526e88")
    return cmds


def make_case2_dress_tex():
    """Case 2 원화: 순백 롱드레스 정면(u=0 → x=0/64) 늘씬한 V자 허벅지 트임(피부+화이트 레이스 가터) + 은은한 라벤더 수채 주름 + 금빛 6잎 꽃 자수!"""
    cmds = []
    add = lambda s: cmds.append("        " + s)
    # 은은한 라벤더 수채 세로 주름 워시
    for x in (14, 24, 32, 40, 50):
        add(f"path fill #c8c0ea40 d M {x} 0 L {x+3} 0 L {x+5} 64 L {x-1} 64 Z")
    # 정면 늘씬한 V자 높은 슬릿(u=0 은 x=0 과 x=64 양끝에서 만남!) — 안쪽 드러나는 피부 다리 + 레이스 가터!
    add("path fill #ffead6f5 d M 0 20 L 5.4 64 L 0 64 Z")
    add("path fill #ffead6f5 d M 64 20 L 58.6 64 L 64 64 Z")
    # 슬릿 안쪽 부드러운 수채 피치-라벤더 그림자 & 다리 입체감
    add("path fill #d8b2c652 d M 0 20 L 2.2 20 L 5.4 64 L 3.4 64 Z")
    add("path fill #d8b2c652 d M 64 20 L 61.8 20 L 58.6 64 L 60.6 64 Z")
    # 허벅지 흰색 레이스 가터띠(원화 시그니처!)
    add("stroke #fffffffa 2.4 2.4 d M 0 43 L 3.4 44.2")
    add("stroke #b8b0d8aa 1.2 1.2 d M 0 45.2 L 3.6 46.4")
    add("stroke #fffffffa 2.4 2.4 d M 64 43 L 60.6 44.2")
    add("stroke #b8b0d8aa 1.2 1.2 d M 64 45.2 L 60.4 46.4")
    # 슬릿 가장자리 따뜻한 색연필 라인
    add("stroke #8a7ea8cc 1.7 1.4 d M 0.3 19.5 L 5.6 64")
    add("stroke #8a7ea8cc 1.7 1.4 d M 63.7 19.5 L 58.4 64")
    # 원화의 금빛 6잎 꽃 자수(치마 좌우 측면)
    for fx in (16, 48):
        for ang in (0, 60, 120):
            add(f"ellipse {fx} 48 4.4 1.4 {ang} fill #f0c050dd")
        add(f"ellipse {fx} 48 1.8 1.8 0 fill #fff6cc")
    # 치맛단 은은한 연보라-하늘 수채 테두리
    add("path fill #c6d4f844 d M 6 56 L 58 56 L 58 64 L 6 64 Z")
    add("stroke #a4a2d288 1.5 1.5 d M 6 57 L 58 57")
    return cmds


def make_case6_brocade_tex():
    """Case 6 원화: 칠흑-다크네이비 치맛단에 새겨진 앤티크 골드 벚꽃/모란 브로케이드 문양 + 크림슨 안감 슬릿!"""
    cmds = []
    add = lambda s: cmds.append("        " + s)
    # 깊은 칠흑-남색 바탕과 세로 주름 명암
    add("path fill #120e1acc d M 0 0 L 64 0 L 64 64 L 0 64 Z")
    for x in (6, 22, 38, 54):
        add(f"path fill #2e264066 d M {x} 0 L {x+5} 0 L {x+6} 64 L {x} 64 Z")
    # 앤티크 골드 벚꽃/모란 브로케이드 꽃무늬 (원화 오른쪽 하단 시그니처!)
    for fx, fy, sc in ((14, 38, 1.0), (36, 44, 1.15), (52, 32, 0.9), (24, 54, 0.85), (46, 54, 0.95)):
        for k in range(5):
            a = math.radians(k * 72)
            px = fx + math.cos(a) * 4.2 * sc
            py = fy + math.sin(a) * 4.2 * sc
            add(f"ellipse {n(px)} {n(py)} {n(2.8*sc)} {n(2.2*sc)} {k*72} fill #b88c42bb stroke #6e4e1e99 0.9")
        add(f"ellipse {fx} {fy} {n(1.8*sc)} {n(1.8*sc)} 0 fill #f0cc6edd")
    # 가는 금빛 덩굴·회로선 악센트
    add("stroke #c89e4888 1.2 0.8 d M 4 46 Q 16 26 30 42 Q 44 54 60 36")
    # 측면 슬릿 안쪽 선홍색 크림슨 안감 살짝 비침
    add("path fill #c81c2eee d M 15 44 L 20 64 L 12 64 Z")
    add("path fill #c81c2eee d M 49 44 L 52 64 L 44 64 Z")
    # 핫핑크/크림슨 밑단 에지 글로우
    add("stroke #ff78c499 1.6 1.6 d M 0 62.5 L 64 62.5")
    return cmds


def make_case7_coat_tex():
    """Case 7 원화: 흰색→연보라핑크→깊은 로열 인디고-바이올렛 하오리 코트자락 + 황금 유선 + 은방울꽃(스즈란) + 남색 벚꽃 안감!"""
    cmds = []
    add = lambda s: cmds.append("        " + s)
    # 상단 순백 → 중단 라벤더-핑크 → 하단 로열 바이올렛-블루 그라데이션!
    add("path fill #f6f4ff grad #d4a6ea 32 0 32 34 d M 0 0 L 64 0 L 64 36 L 0 36 Z")
    add("path fill #b87ee2 grad #382ea8 32 28 32 64 d M 0 28 L 64 28 L 64 64 L 0 64 Z")
    # 황금빛 유려한 곡선 스트라이프 (원화 치맛자락 금선 패턴!)
    for sx in (6, 14, 22, 30, 38, 46, 54, 62):
        add(f"stroke #f0ce68cc 1.1 0.9 d M {sx} 18 Q {sx-3} 40 {sx-1} 64")
    # 은방울꽃(흰 종꽃 + 연두 줄기) — 원화 코트자락 양쪽 시그니처!
    for fx in (16, 48):
        add(f"stroke #a8dc82dd 1.8 1.2 d M {fx} 58 Q {fx-5} 36 {fx+3} 20")
        add(f"stroke #a8dc82cc 1.4 0.8 d M {fx-2} 44 Q {fx+5} 38 {fx+7} 32")
        for bx, by in ((fx + 2, 24), (fx - 3, 34), (fx + 5, 36)):
            add(f"ellipse {bx} {by} 3.6 4.2 15 fill #ffffff stroke #b4b8e6 0.9")
            add(f"ellipse {bx} {by+2.5} 2.2 1.4 0 fill #e8ecff")
    # 하단 골드 테두리
    add("stroke #e8c45cee 2.0 2.0 d M 0 62 L 64 62")
    return cmds


def make_case7_fishnet_r_tex():
    """Case 7 원화 오른다리(-Y): 검정 망사 스타킹 + 정면(u=0 → x=0/64) 허벅지 화이트 다이아몬드 컷아웃 격자!"""
    cmds = []
    add = lambda s: cmds.append("        " + s)
    add("path fill #26202c32 d M 0 0 L 64 0 L 64 64 L 0 64 Z")
    # 촘촘하고 선명한 검정 망사
    for k in range(-64, 128, 7):
        add(f"stroke #181420dd 1.6 1.6 d M {k} 0 L {k+64} 64")
        add(f"stroke #181420dd 1.6 1.6 d M {k+64} 0 L {k} 64")
    # 정면 허벅지(u=0: x=0..11 및 x=53..64) 아이코닉 다이아몬드 컷아웃 (맨살이 밝게 드러남!)
    for dx, dy in ((0, 12), (64, 12), (7, 23), (57, 23), (0, 34), (64, 34)):
        add(f"path fill #fff2e8fa stroke #1c1624ee 1.6 d M {dx} {dy-6.5} L {dx+4.8} {dy} L {dx} {dy+6.5} L {dx-4.8} {dy} Z")
    return cmds


def make_case7_fishnet_l_tex():
    """Case 7 원화 왼다리(+Y): 검정 망사 스타킹 + 허벅지 상단 검정 가터 스트랩!"""
    cmds = []
    add = lambda s: cmds.append("        " + s)
    add("path fill #26202c32 d M 0 0 L 64 0 L 64 64 L 0 64 Z")
    for k in range(-64, 128, 7):
        add(f"stroke #181420dd 1.6 1.6 d M {k} 0 L {k+64} 64")
        add(f"stroke #181420dd 1.6 1.6 d M {k+64} 0 L {k} 64")
    # 허벅지 검정 가터 밴드(원화 왼다리!)
    add("path fill #1a1624f5 d M 0 11 L 64 11 L 64 18 L 0 18 Z")
    add("stroke #4c4866bb 1.2 1.2 d M 0 12 L 64 12")
    return cmds


def make_case3_frill_tex():
    cmds = []
    add = lambda s: cmds.append("        " + s)
    for x in range(0, 64, 8):
        add(f"path fill #12101a88 d M {x} 0 L {x+3} 0 L {x+4} 64 L {x} 64 Z")
        add(f"path fill #463e5855 d M {x+4} 0 L {x+6} 0 L {x+6} 64 L {x+4} 64 Z")
    add("stroke #100e16cc 2.6 2.6 d M 0 36 L 64 36")
    for x in range(4, 64, 8):
        add(f"ellipse {x} 39 4.0 4.2 0 fill #2a2636 stroke #100e18 1.4")
        add(f"ellipse {x} 58 4.0 4.6 0 fill #262230 stroke #100e18 1.4")
        add(f"ellipse {x} 56 1.5 1.5 0 fill #524a6866")
    return cmds


def make_case4_fishnet_tex():
    cmds = []
    add = lambda s: cmds.append("        " + s)
    add("path fill #2a202824 d M 0 0 L 64 0 L 64 64 L 0 64 Z")
    for k in range(-64, 128, 9):
        add(f"stroke #1c1620cc 1.5 1.5 d M {k} 0 L {k+64} 64")
        add(f"stroke #1c1620cc 1.5 1.5 d M {k+64} 0 L {k} 64")
    add("path fill #18141eee d M 0 0 L 64 0 L 64 5 L 0 5 Z")
    return cmds


def make_case4_skirt_tex():
    cmds = []
    add = lambda s: cmds.append("        " + s)
    add("stroke #3c384a88 1.8 1.8 d M 0 56 L 64 56")
    # cyl_decal 은 +X(정면)가 u=0(x=0/64)이므로 정면 우측 허벅지 슬릿(x=51..61)에 화이트 코르셋 레이스업 배치!
    for y in (10, 24, 38):
        add(f"stroke #f6f4fcee 2.8 2.8 d M 50 {y} L 61 {y+11}")
        add(f"stroke #f6f4fcee 2.8 2.8 d M 61 {y} L 50 {y+11}")
        add(f"ellipse 50 {y} 2.0 2.0 0 fill #d0ccd8")
        add(f"ellipse 61 {y} 2.0 2.0 0 fill #d0ccd8")
    return cmds


def make_case5_skirt_tex():
    cmds = []
    add = lambda s: cmds.append("        " + s)
    add("path fill #f4f4faee d M 0 0 L 64 0 L 64 54 L 0 54 Z")
    add("path fill #a8aadce8 d M 36 0 L 62 0 L 62 46 Q 49 52 36 44 Z")
    add("stroke #eef0ffaa 2.0 2.0 d M 36 44 Q 49 52 62 46")
    add("path fill #463e78ee d M 10 0 L 22 0 L 22 52 L 10 52 Z")
    add("stroke #f4f4faee 2.2 2.2 d M 16 0 L 16 52")
    add("stroke #f4f4faee 2.2 2.2 d M 10 42 L 22 42")
    for x in range(0, 64, 6):
        add(f"stroke #7c7ca655 1.4 1.4 d M {x} 0 L {x} 53")
    add("stroke #dcb852ee 3.0 3.0 d M 0 49 L 64 49")
    for x in range(3, 64, 6):
        add(f"ellipse {x} 57 3.2 4.2 0 fill #ffffff stroke #b8b8d6 1.2")
    return cmds


# ══════════════════════════════════════════════════════════════════════════════
# ~4.9등신 공통 헤어·두상·다리 헬퍼 (섬세한 비율!)
# ══════════════════════════════════════════════════════════════════════════════
def head_base_5h(hx, hz):
    """부드러운 V라인 계란형 서브컬처 두상 (갸름한 턱선!)."""
    return [
        ell("skin", (hx, 0, hz + 0.3), (HR * 0.94, HR * 0.98, HR * 0.92)),
        cone("skin", (hx + 0.5, 0, hz - HR * 0.94), (hx + 0.2, 0, hz - 0.5), HR * 0.34, HR * 0.85),
    ]


def ribbon_bangs_5h(hx, hz, ramp="hair", tip_z=2.3):
    """원화처럼 가볍고 섬세하게 이마를 감싸는 7가닥 시스루 앞머리."""
    return [
        ribbon(ramp, (hx + 2.6, 0.0, hz + 5.1), (hx + 5.0, 0.1, hz + 4.0), (hx + 5.3, 0.1, hz + tip_z), 1.00, 0.16),
        ribbon(ramp, (hx + 2.5, 1.5, hz + 5.1), (hx + 4.8, 1.7, hz + 4.0), (hx + 5.1, 1.9, hz + tip_z + 0.2), 0.92, 0.16),
        ribbon(ramp, (hx + 2.5, -1.5, hz + 5.1), (hx + 4.8, -1.7, hz + 4.0), (hx + 5.1, -1.9, hz + tip_z + 0.2), 0.92, 0.16),
        ribbon(ramp, (hx + 2.2, 3.0, hz + 4.9), (hx + 4.3, 3.4, hz + 3.7), (hx + 4.6, 3.8, hz + tip_z - 0.1), 0.95, 0.18),
        ribbon(ramp, (hx + 2.2, -3.0, hz + 4.9), (hx + 4.3, -3.4, hz + 3.7), (hx + 4.6, -3.8, hz + tip_z - 0.1), 0.95, 0.18),
        ribbon(ramp, (hx + 1.6, 4.4, hz + 4.3), (hx + 3.3, 4.9, hz + 2.8), (hx + 3.7, 5.2, hz + 0.4), 1.00, 0.22),
        ribbon(ramp, (hx + 1.6, -4.4, hz + 4.3), (hx + 3.3, -4.9, hz + 2.8), (hx + 3.7, -5.2, hz + 0.4), 1.00, 0.22),
    ]


def ribbon_back_hair_5h(hx, hz, hair_sway, length=26.5, ramp="hair", tip_ramp=None):
    prims = []
    for sy, slen, rt, rb in (
        (0.0, length, 2.5, 0.45),
        (1.6, length - 0.6, 2.2, 0.40), (-1.6, length - 0.6, 2.2, 0.40),
        (3.2, length - 1.5, 2.0, 0.36), (-3.2, length - 1.5, 2.0, 0.36),
        (4.6, length - 3.0, 1.8, 0.32), (-4.6, length - 3.0, 1.8, 0.32),
        (5.6, length - 5.2, 1.5, 0.28), (-5.6, length - 5.2, 1.5, 0.28),
    ):
        p0 = (hx - 4.2 + abs(sy) * 0.24, sy, hz + 1.2)
        p1 = (hx - 6.6 + abs(sy) * 0.30, sy * 1.18 + hair_sway * 0.25, hz - slen * 0.50)
        p2 = (hx - 8.6 + abs(sy) * 0.38, sy * 1.36 + hair_sway * 0.60, hz - slen)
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


# ══════════════════════════════════════════════════════════════════════════════
# CASE 1 (4.9등신): 플럼 헤어 아카데미 소녀 (원화 오른쪽 전신 비율!)
# ══════════════════════════════════════════════════════════════════════════════
def pose_case1_5h(bob=0.0, lx=0.0, rx=0.0, ll=0.0, rl=0.0, lean=0.0, hair_sway=0.0, blink=False):
    b = bob
    hip_z = LEG_H + b
    waist_z = hip_z + 4.2
    sh_z = hip_z + TORSO_H
    hz = sh_z + NECK_H + HR * 0.98
    stride = 5.4
    lxs, rxs = lx * stride, rx * stride
    hx = lean + 0.5
    prims = []

    # 1. 늘씬한 다크 브라운 타이즈 긴 다리 + 브라운 로퍼
    for side, fx, lift in ((1, lxs, ll), (-1, rxs, rl)):
        y = side * 2.05
        hip = (lean, y, hip_z)
        knee = (lean + fx * 0.55 + 0.5, y * 0.92, 13.4 + lift * 0.65)
        ankle = (lean + fx, y * 0.86, 2.4 + lift)
        prims += [
            cap("tights", hip, knee, 1.85, 1.28),
            cap("tights", knee, ankle, 1.25, 0.92),
            ell("shoe", (lean + fx + 1.3, y * 0.86, 1.25 + lift), (2.9, 1.45, 1.25)),
            sph("white", (lean + fx + 1.6, y * 0.86, 2.0 + lift), 0.42),
        ]

    # 2. 가녀린 목 + 슬림 네이비 아카데미 블레이저 + 화이트 파이핑 + 선홍색 리본 + 체크 플리츠 미니스커트!
    prims += [
        cap("skin", (lean + 0.2, 0, sh_z - 0.5), (lean + 0.4, 0, hz - HR * 0.68), 1.15, 1.05),
        cone("blazer", (lean + 0.1, 0, waist_z - 2.0), (lean + 0.1, 0, sh_z - 0.6), 3.4, 3.0),
        cone("blazer", (lean + 0.1, 0, hip_z - 0.6), (lean + 0.1, 0, waist_z - 1.4), 4.0, 3.3),
        ell("white", (lean + 0.5, 0, sh_z - 0.7), (3.2, 3.4, 0.9)),
        ribbon("white", (lean + 3.1, 0.9, sh_z - 1.4), (lean + 3.4, 1.0, waist_z + 0.5), (lean + 3.9, 1.3, hip_z - 0.6), 0.35, 0.32),
        ribbon("white", (lean + 3.1, -0.9, sh_z - 1.4), (lean + 3.4, -1.0, waist_z + 0.5), (lean + 3.9, -1.3, hip_z - 0.6), 0.35, 0.32),
        ell("white", (lean + 0.1, 0, hip_z - 0.6), (4.2, 4.2, 0.42)),
        # 선명한 크림슨-마젠타 리본
        sph("ribbon", (lean + 3.3, 0, sh_z - 2.5), 0.95),
        cone("ribbon", (lean + 3.3, 0.4, sh_z - 2.5), (lean + 2.9, 2.8, sh_z - 2.1), 0.65, 1.35),
        cone("ribbon", (lean + 3.3, -0.4, sh_z - 2.5), (lean + 2.9, -2.8, sh_z - 2.1), 0.65, 1.35),
        ribbon("ribbon", (lean + 3.5, 0.6, sh_z - 3.1), (lean + 3.7, 1.2, sh_z - 5.2), (lean + 3.8, 1.6, sh_z - 7.4), 0.58, 0.30),
        ribbon("ribbon", (lean + 3.5, -0.6, sh_z - 3.1), (lean + 3.7, -1.2, sh_z - 5.2), (lean + 3.8, -1.6, sh_z - 7.4), 0.58, 0.30),
        # 짧은 체크 플리츠 미니스커트 (늘씬한 긴 다리가 시원하게 드러남!)
        cone("skirt", (lean, 0, 18.8 + b), (lean, 0, hip_z + 0.8), 7.2, 4.0),
    ]

    # 3. 가녀린 양팔 + 오른팔(-Y)에 품은 갈색 양장본 책
    l_sh = (lean, 3.8, sh_z - 1.0)
    r_sh = (lean, -3.8, sh_z - 1.0)
    l_el = (lean - lxs * 0.3 + 0.3, 4.9, sh_z - 6.4)
    l_hand = (lean - lxs * 0.75 + 0.8, 5.8, sh_z - 11.8)
    r_el = (lean + 0.8, -5.0, sh_z - 6.2)
    r_hand = (lean + 3.4, -3.4, sh_z - 5.6)
    prims += [
        cap("blazer", l_sh, l_el, 1.22, 1.05),
        cap("blazer", l_el, toward(l_el, l_hand, 0.84), 1.05, 0.95),
        sph("white", toward(l_el, l_hand, 0.88), 0.98),
        sph("skin", l_hand, 0.95),
        cap("blazer", r_sh, r_el, 1.22, 1.05),
        cap("blazer", r_el, toward(r_el, r_hand, 0.82), 1.05, 0.95),
        sph("white", toward(r_el, r_hand, 0.86), 0.95),
        sph("skin", r_hand, 0.92),
        cap("book", (lean + 2.4, -4.6, sh_z - 8.2), (lean + 3.6, -3.6, sh_z - 2.0), 1.75, 1.65),
        cap("white", (lean + 3.0, -4.1, sh_z - 7.8), (lean + 4.0, -3.2, sh_z - 2.2), 0.95, 0.88),
    ]

    # 4. 섬세한 5등신 두상 + 찰랑이는 플럼 롱 스트레이트 헤어 + 검정 레이스 머리띠 & 날리는 리본끈!
    prims += head_base_5h(hx, hz)
    prims += [ell("hair", (hx - 0.8, 0, hz + 1.5), (HR * 1.06, HR * 1.10, HR * 1.00))]
    prims += ribbon_bangs_5h(hx, hz, ramp="hair", tip_z=2.1)
    prims += [
        ribbon("hair", (hx + 1.1, 5.4, hz + 1.4), (hx + 2.2, 5.8, hz - 7.0), (hx + 1.6, 5.0 + hair_sway * 0.25, hz - 18.0), 1.45, 0.28),
        ribbon("hair", (hx + 1.1, -5.4, hz + 1.4), (hx + 2.2, -5.8, hz - 7.0), (hx + 1.6, -5.0 + hair_sway * 0.25, hz - 18.0), 1.45, 0.28),
    ]
    prims += ribbon_back_hair_5h(hx, hz, hair_sway, length=26.5, ramp="hair")

    for deg in range(-76, 78, 15):
        rad = math.radians(deg)
        py = (HR * 1.13) * math.sin(rad)
        pz = hz + 1.6 + (HR * 1.05) * math.cos(rad)
        prims.append(sph("lace", (hx + 0.3, py, pz), 0.95))
    for s in (1, -1):
        prims += [
            ell("lace", (hx, s * 6.2, hz + 0.6), (0.85, 1.0, 1.2)),
            ribbon("lace", (hx - 0.2, s * 6.4, hz + 0.2),
                   (hx - 1.8, s * (8.8 + abs(hair_sway) * 0.25), hz - 7.5),
                   (hx - 3.6, s * (11.2 + abs(hair_sway) * 0.45), hz - 16.0), 0.62, 0.22),
        ]

    face_part = "face_blink" if blink else "face_open"
    prims += [
        f"    gloss hair {f(hz + 3.5)} 1.2",
        f"    tint hair {f(hz - 4.0)} {f(hz - 24.0)} #a45e80 0.5",
        f"    decal skin {face_part} {f(hx)} 0 {f(hz)} 108 64 -6",
        f"    cyl_decal skirt plaid_tex {f(lean)} 0 {f(18.7 + b)} {f(hip_z + 0.8)} 4",
    ]
    return prims


# ══════════════════════════════════════════════════════════════════════════════
# CASE 2 (4.9등신): 파스텔 수채·색연필 마녀 궁수 (case2.jpg 원화 충실 반영!)
# ══════════════════════════════════════════════════════════════════════════════
def pose_case2_5h(bob=0.0, lx=0.0, rx=0.0, ll=0.0, rl=0.0, lean=0.0, hair_sway=0.0, blink=False):
    b = bob
    hip_z = LEG_H + b
    waist_z = hip_z + 4.2
    sh_z = hip_z + TORSO_H
    hz = sh_z + NECK_H + HR * 0.98
    stride = 5.2
    lxs, rxs = lx * stride, rx * stride
    hx = lean + 0.5
    prims = []

    # 1. 높은 앞트임 아래 드러나는 맨다리 + 화이트 롱부츠
    for side, fx, lift in ((1, lxs, ll), (-1, rxs, rl)):
        y = side * 2.0
        hip = (lean, y, hip_z)
        knee = (lean + fx * 0.55 + 0.5, y * 0.92, 13.4 + lift * 0.65)
        ankle = (lean + fx, y * 0.86, 2.4 + lift)
        prims += [
            cap("skin", hip, knee, 1.82, 1.30),
            cap("white", knee, ankle, 1.36, 1.02),
            ell("cape", (lean + fx * 0.55 + 0.5, y * 0.92, 13.2 + lift * 0.65), (1.60, 1.50, 0.65)),
            ell("white", (lean + fx + 1.3, y * 0.86, 1.25 + lift), (2.85, 1.42, 1.22)),
        ]

    # 2. 순백 앞트임 롱드레스(cyl_decal 로 정면 V슬릿+가터+금빛 6잎 꽃 자수!) + 하늘색 칼라 케이프 + 짙은 브라운 망토 안감!
    prims += [
        cap("skin", (lean + 0.2, 0, sh_z - 0.5), (lean + 0.4, 0, hz - HR * 0.68), 1.12, 1.04),
        cone("white", (lean + 0.1, 0, waist_z - 2.0), (lean + 0.1, 0, sh_z - 0.6), 3.25, 2.85),
        # 부드러운 바스트·허리 실루엣과 앞트임 롱드레스
        cone("dress", (lean, 0, 7.6 + b), (lean, 0, hip_z + 1.6), 7.9, 3.65),
        # 하늘색 칼라 숄더 케이플릿 + 깃 + 가슴 리본 + 금빛 작은 꽃 자수
        ell("cape", (lean + 0.1, 0, sh_z - 0.8), (4.1, 4.9, 1.5)),
        cone("cape", (lean + 0.2, 0, sh_z - 0.2), (lean + 0.3, 0, sh_z + 1.4), 2.5, 2.1),
        sph("cape", (lean + 3.4, 0, sh_z - 2.1), 0.78),
        ell("cape", (lean + 3.4, 1.45, sh_z - 2.2), (0.68, 1.25, 0.70)),
        ell("cape", (lean + 3.4, -1.45, sh_z - 2.2), (0.68, 1.25, 0.70)),
        ribbon("cape", (lean + 3.4, 0.4, sh_z - 2.4), (lean + 3.6, 0.9, sh_z - 4.0), (lean + 3.7, 1.1, sh_z - 5.4), 0.42, 0.22),
        ribbon("cape", (lean + 3.4, -0.4, sh_z - 2.4), (lean + 3.6, -0.9, sh_z - 4.0), (lean + 3.7, -1.1, sh_z - 5.4), 0.42, 0.22),
        # 짙은 코코아 브라운 망토 안감/화살통 스트랩 (원화의 파스텔을 살려주는 깊은 대비!)
        cap("dark", (lean - 1.6, 3.2, sh_z - 1.6), (lean - 4.8, 7.6, 14.5 + b), 1.35, 1.45),
        cap("dark", (lean - 1.6, -3.2, sh_z - 1.6), (lean - 4.8, -7.6, 14.5 + b), 1.35, 1.45),
        cap("dark", (lean - 2.2, 2.8, sh_z - 1.0), (lean - 3.8, -2.6, hip_z - 1.5), 0.58, 0.54),
        # 케이프 앞모서리·왼팔 상단 금빛 6잎 꽃 자수
        sph("gold", (lean + 2.8, 1.7, sh_z - 3.6), 0.62),
        sph("gold", (lean - 4.4, 9.2 + hair_sway * 0.3, 13.8 + b), 0.78),
    ]
    # 하늘색 펄럭이는 케이프(등~양옆으로 넓게 감쌈)
    for ang_deg, rt, rb in ((0, 2.0, 3.0), (26, 1.8, 2.7), (-26, 1.8, 2.7), (52, 1.6, 2.4), (-52, 1.6, 2.4), (74, 1.3, 1.9), (-74, 1.3, 1.9)):
        rad = math.radians(ang_deg)
        p0 = (lean - 2.0 * math.cos(rad), 4.0 * math.sin(rad), sh_z - 0.9)
        p1 = (lean - 5.2 * math.cos(rad), 7.2 * math.sin(rad) + hair_sway * 0.2, hip_z - 2.8)
        p2 = (lean - 8.4 * math.cos(rad), 10.6 * math.sin(rad) + hair_sway * 0.5, 10.6 + b)
        prims.append(ribbon("cape", p0, p1, p2, rt, rb))

    # 3. 양팔 (연보라 퍼프 + 프릴 팔꿈치 커프스 + 화이트 슬림 소매 + 손목 레이스) + 오른손(-Y) 은백색 곡선 활 + 삼중 현!
    l_sh = (lean, 3.8, sh_z - 1.0)
    r_sh = (lean, -3.8, sh_z - 1.0)
    l_el = (lean + 0.6, 5.2, sh_z - 5.8)
    l_hand = (lean + 1.8 - lxs * 0.5, 5.4, sh_z - 10.4)
    r_el = (lean + 0.8, -5.2, sh_z - 5.6)
    r_hand = (lean + 3.4 - rxs * 0.4, -6.2, sh_z - 8.8)
    for side, sh, el, hand in ((1, l_sh, l_el, l_hand), (-1, r_sh, r_el, r_hand)):
        prims += [
            cap("lilac", sh, el, 1.45, 1.72),
            # 원화의 폭신한 팔꿈치 레이스 프릴 커프스
            ell("white", el, (1.95, 1.95, 1.05)),
            cap("white", el, toward(el, hand, 0.86), 1.15, 0.96),
            ell("white", toward(el, hand, 0.84), (1.30, 1.30, 0.65)),
            sph("skin", hand, 0.92),
        ]
        if side == 1:
            # 왼팔(+Y) 상단 원화 금빛 6잎 꽃 자수
            m_arm = toward(sh, el, 0.45)
            prims.append(sph("gold", (m_arm[0] + 1.1, m_arm[1] + 0.8, m_arm[2] + 0.2), 0.58))
    # 원화의 유려한 S자 은백색 리커브 활 + 섬세한 삼중 시위!
    bh = r_hand
    b_top = (bh[0] + 4.4, bh[1] - 3.6, bh[2] + 13.8)
    b_bot = (bh[0] + 2.2, bh[1] - 2.4, bh[2] - 11.2)
    prims += [
        ribbon("bow", bh, (bh[0] + 6.4, bh[1] - 2.4, bh[2] + 7.4), b_top, 0.82, 0.34),
        ribbon("bow", bh, (bh[0] + 4.6, bh[1] - 1.9, bh[2] - 5.8), b_bot, 0.82, 0.34),
        ell("lilac", (bh[0] + 1.0, bh[1] - 0.5, bh[2]), (1.1, 0.9, 1.4)),
        cap("dark", b_top, b_bot, 0.22, 0.22),
        cap("dark", (b_top[0] - 0.3, b_top[1] + 0.4, b_top[2] - 0.8), (b_bot[0] - 0.2, b_bot[1] + 0.3, b_bot[2] + 0.8), 0.18, 0.18),
    ]

    # 4. case2.jpg 전용 부드럽고 둥근 미소녀 두상 (HR2=6.3, 둥근 볼·작은 턱!) + 일자 앞머리는 256×160 수채 데칼로!
    hr2 = 6.3
    hz = sh_z + NECK_H + hr2 * 0.94
    prims += [
        ell("skin", (hx, 0, hz + 0.35), (hr2 * 0.94, hr2 * 1.04, hr2 * 0.92)),
        cone("skin", (hx + 0.45, 0, hz - hr2 * 0.90), (hx + 0.2, 0, hz - 0.5), hr2 * 0.42, hr2 * 0.88),
        # 상단·후두부 풍성한 연보라 헤어 볼륨 (앞이마 두꺼운 3D 튜브 제거 → 데칼 수채 앞머리가 깔끔하게 밀착!)
        ell("hair", (hx - 1.15, 0, hz + 1.55), (hr2 * 1.04, hr2 * 1.12, hr2 * 0.98)),
        ribbon("hair", (hx + 1.0, hr2 * 1.00, hz + 1.3), (hx + 2.0, hr2 * 1.08, hz - 7.0), (hx + 1.5, hr2 * 0.92 + hair_sway * 0.2, hz - 17.8), 1.42, 0.26),
        ribbon("hair", (hx + 1.0, -hr2 * 1.00, hz + 1.3), (hx + 2.0, -hr2 * 1.08, hz - 7.0), (hx + 1.5, -hr2 * 0.92 + hair_sway * 0.2, hz - 17.8), 1.42, 0.26),
        # 원화 왼쪽 관자놀이(+Y) 흰 미니 리본 3가닥 장식
        ell("white", (hx + 0.5, hr2 * 1.06, hz + 1.8), (0.85, 1.15, 0.72)),
        ribbon("white", (hx + 0.1, hr2 * 1.12, hz + 1.6), (hx - 0.5, hr2 * 1.24, hz + 0.6), (hx - 0.9, hr2 * 1.28, hz - 0.6), 0.48, 0.18),
    ]
    prims += ribbon_back_hair_5h(hx, hz, hair_sway, length=29.5, ramp="hair")

    # 5. 부드럽게 휘어진 파스텔 마녀 모자(눈을 가리지 않게 뒤로 18° 젖히고, 매끄러운 넓은 챙 + 좌우 살짝 들린 곡선 + 라벤더 밑면 + 2줄 끈 + 초승달 참!)
    tilt = math.radians(18)
    u = (-math.sin(tilt), 0.0, math.cos(tilt))
    hat_c = (hx - 1.7, 0.0, hz + 6.7)
    hs = 0.86
    tip = add_vec(add_vec(hat_c, u, 14.2 * hs), (-4.0 * hs, 5.8 * hs, -0.6))
    # 매끄럽고 우아한 넓은 챙 + 양옆 끝이 살짝 들려 원화의 부드러운 물결 실루엣 구현!
    prims += [
        cone("hat_under", add_vec(hat_c, u, -1.0), add_vec(hat_c, u, -0.1), 16.4 * hs, 16.8 * hs),
        cone("white", add_vec(hat_c, u, -0.1), add_vec(hat_c, u, 1.0), 17.0 * hs, 16.4 * hs),
        # 좌우 끝이 부드럽게 위로 말려 올라가는 챙 곡선 (꽃잎 돌기 없이 매끈하게!)
        ell("hat_under", (hat_c[0] - 0.8, 12.2 * hs, hat_c[2] + 0.45), (7.6 * hs, 6.2 * hs, 0.72)),
        ell("white", (hat_c[0] - 0.8, 12.2 * hs, hat_c[2] + 1.15), (7.8 * hs, 6.4 * hs, 0.78)),
        ell("hat_under", (hat_c[0] - 0.8, -12.2 * hs, hat_c[2] + 0.45), (7.6 * hs, 6.2 * hs, 0.72)),
        ell("white", (hat_c[0] - 0.8, -12.2 * hs, hat_c[2] + 1.15), (7.8 * hs, 6.4 * hs, 0.78)),
    ]
    # 구겨진 고깔 크라운 + 하늘색 띠 + 느슨하게 두 번 감긴 검은 끈 + 진짜 초승달 참!
    prims += [
        cone("white", add_vec(hat_c, u, 0.8), add_vec(hat_c, u, 11.4 * hs), 8.6 * hs, 3.6 * hs),
        ribbon("white", add_vec(hat_c, u, 10.4 * hs), add_vec(hat_c, u, 14.0 * hs), tip, 3.5 * hs, 0.55 * hs),
        cone("cape", add_vec(hat_c, u, 1.6 * hs), add_vec(hat_c, u, 3.8 * hs), 8.5 * hs, 7.6 * hs),
        # 원화처럼 크라운을 느슨하게 감는 2줄 검은 끈
        cone("dark", add_vec(hat_c, u, 5.0 * hs), add_vec(hat_c, u, 5.4 * hs), 7.1 * hs, 6.9 * hs),
        cone("dark", add_vec(hat_c, u, 7.4 * hs), add_vec(hat_c, u, 7.8 * hs), 6.1 * hs, 5.9 * hs),
        # 매달린 끈 + 곡선 초승달 참!
        cap("dark", (tip[0], tip[1], tip[2] - 0.1), (tip[0] - 0.1, tip[1] + 0.7, tip[2] - 3.0), 0.24),
        ribbon("gold", (tip[0] - 0.1, tip[1] - 0.2, tip[2] - 2.8),
               (tip[0] - 0.2, tip[1] + 1.8, tip[2] - 4.2),
               (tip[0] - 0.1, tip[1] + 0.4, tip[2] - 5.6), 0.55, 0.45),
    ]

    face_part = "face_blink" if blink else "face_open"
    prims += [
        f"    gloss hair {f(hz + 3.4)} 1.1",
        f"    tint hair {f(hz - 2.0)} {f(hz - 26.0)} #eed0fa 0.5",
        f"    tint cape {f(sh_z - 2.0)} {f(11.0 + b)} #dff2ff 0.5",
        f"    tint dress {f(hip_z)} {f(8.0 + b)} #e4e6ff 0.4",
        f"    decal skin {face_part} {f(hx)} 0 {f(hz)} 128 84 -3",
        f"    cyl_decal dress dress_tex {f(lean)} 0 {f(7.6 + b)} {f(hip_z + 1.2)} 1",
    ]
    return prims


# ══════════════════════════════════════════════════════════════════════════════
# CASE 3 (4.9등신): 은발-핑크 그라데이션 고스 소녀 (원화 비율!)
# ══════════════════════════════════════════════════════════════════════════════
def pose_case3_5h(bob=0.0, lx=0.0, rx=0.0, ll=0.0, rl=0.0, lean=0.0, hair_sway=0.0, blink=False):
    b = bob
    hip_z = LEG_H + b
    waist_z = hip_z + 4.2
    sh_z = hip_z + TORSO_H
    hz = sh_z + NECK_H + HR * 0.98
    stride = 5.4
    lxs, rxs = lx * stride, rx * stride
    hx = lean + 0.5
    prims = []

    # 1. 늘씬한 뽀얀 맨다리 + 왼쪽 무릎(+Y) 반창고 + 흰 발목 양말 + 검정 메리제인 슈즈
    for side, fx, lift in ((1, lxs, ll), (-1, rxs, rl)):
        y = side * 2.05
        hip = (lean, y, hip_z)
        knee = (lean + fx * 0.55 + 0.5, y * 0.92, 13.4 + lift * 0.65)
        ankle = (lean + fx, y * 0.86, 2.6 + lift)
        prims += [
            cap("skin", hip, knee, 1.85, 1.32),
            cap("skin", knee, ankle, 1.30, 0.95),
            cap("white", (lean + fx * 0.88, y * 0.88, 4.8 + lift), ankle, 1.12, 1.02),
            ell("dark", (lean + fx + 1.3, y * 0.86, 1.25 + lift), (2.9, 1.45, 1.25)),
        ]
        if side == 1:
            prims.append(ell("bandage", (knee[0] + 1.25, knee[1] + 0.15, knee[2] - 0.3), (0.5, 1.2, 0.6)))

    # 2. 오프숄더 다크 튜닉 + 흰 셔츠 마름모 & 금 단추 + 큰 보라 리본 + 2단 검정 고스 프릴 스커트!
    prims += [
        cap("skin", (lean + 0.2, 0, sh_z - 0.5), (lean + 0.4, 0, hz - HR * 0.68), 1.15, 1.05),
        cone("white", (lean + 0.3, 0, hip_z - 1.2), (lean + 0.3, 0, sh_z - 0.5), 3.4, 2.8),
        sph("skin", (lean + 0.1, 3.6, sh_z - 1.0), 1.35),
        sph("skin", (lean + 0.1, -3.6, sh_z - 1.0), 1.35),
        cap("tunic", (lean - 0.3, 2.1, sh_z - 2.4), (lean - 0.2, 3.0, hip_z - 2.0), 1.9, 2.5),
        cap("tunic", (lean - 0.3, -2.1, sh_z - 2.4), (lean - 0.2, -3.0, hip_z - 2.0), 1.9, 2.5),
        cap("tunic", (lean - 1.8, 0.0, sh_z - 2.0), (lean - 2.5, 0.0, hip_z - 2.0), 2.7, 3.6),
        ell("dark", (lean + 0.1, 0, sh_z - 2.1), (3.5, 4.2, 0.55)),
        sph("gold", (lean + 3.4, 0, sh_z - 4.8), 0.58),
        sph("gold", (lean + 3.6, 0, waist_z + 0.8), 0.58),
        sph("gold", (lean + 3.8, 0, hip_z + 0.2), 0.58),
        sph("purple", (lean + 3.4, 0, sh_z - 2.3), 1.0),
        cone("purple", (lean + 3.4, 0.4, sh_z - 2.3), (lean + 3.0, 3.0, sh_z - 2.0), 0.7, 1.45),
        cone("purple", (lean + 3.4, -0.4, sh_z - 2.3), (lean + 3.0, -3.0, sh_z - 2.0), 0.7, 1.45),
        ribbon("purple", (lean + 3.6, 0.6, sh_z - 3.0), (lean + 3.9, 1.4, sh_z - 5.6), (lean + 4.0, 2.0, sh_z - 8.4), 0.62, 0.32),
        ribbon("purple", (lean + 3.6, -0.6, sh_z - 3.0), (lean + 3.9, -1.4, sh_z - 5.6), (lean + 4.0, -2.0, sh_z - 8.4), 0.62, 0.32),
        cone("skirt", (lean, 0, 18.2 + b), (lean, 0, hip_z + 0.6), 8.2, 4.2),
    ]

    # 3. 헐렁한 오프숄더 튜닉 소매 + 넓은 검정 커프스 + 흰 장갑
    l_sh = (lean, 4.0, sh_z - 2.0)
    r_sh = (lean, -4.0, sh_z - 2.0)
    l_hand = (lean - lxs * 0.75 + 0.6, 6.4, sh_z - 12.0)
    r_hand = (lean - rxs * 0.75 + 0.6, -6.4, sh_z - 12.0)
    for sh, hand in ((l_sh, l_hand), (r_sh, r_hand)):
        cuff = toward(sh, hand, 0.76)
        prims += [
            cap("tunic", sh, cuff, 1.45, 1.85),
            sph("dark", toward(sh, hand, 0.85), 1.85),
            sph("white", hand, 0.95),
        ]

    # 4. 두상 + 은발→로즈핑크 투톤 `ribbon` 헤어 + 아호게 + 왼쪽 보라 리본 & 크림 핀!
    prims += head_base_5h(hx, hz)
    prims += [
        ell("hair", (hx - 0.8, 0, hz + 1.5), (HR * 1.08, HR * 1.12, HR * 1.02)),
        ribbon("hair", (hx + 0.3, 0, hz + HR + 1.1), (hx - 0.4, -1.2, hz + HR + 3.6), (hx - 1.8, -2.6, hz + HR + 2.4), 0.55, 0.18),
    ]
    prims += ribbon_bangs_5h(hx, hz, ramp="hair", tip_z=1.9)
    prims += [
        ell("bandage", (hx + 4.0, 3.2, hz + 3.1), (0.45, 1.1, 0.38)),
        # 양옆 앞쪽 2가닥 얇은 머리 (금 머리끈 + 부드러운 벚꽃 핑크 그라데이션 끝!)
        ribbon("hair", (hx + 1.4, 5.2, hz + 1.2), (hx + 2.4, 4.2, hz - 4.0), (hx + 2.8, 3.6, hz - 9.2), 1.1, 0.65),
        sph("gold", (hx + 2.8, 3.6, hz - 9.2), 0.55),
        ribbon("hair", (hx + 2.8, 3.6, hz - 9.4), (hx + 3.1, 3.3, hz - 12.2), (hx + 2.8, 3.0, hz - 15.2), 0.68, 0.25),
        ribbon("hair", (hx + 1.4, -5.2, hz + 1.2), (hx + 2.4, -4.2, hz - 4.0), (hx + 2.8, -3.6, hz - 9.2), 1.1, 0.65),
        sph("gold", (hx + 2.8, -3.6, hz - 9.2), 0.55),
        ribbon("hair", (hx + 2.8, -3.6, hz - 9.4), (hx + 3.1, -3.3, hz - 12.2), (hx + 2.8, -3.0, hz - 15.2), 0.68, 0.25),
        # 왼쪽(+Y) 시그니처 보라 헤어 리본 + 흩날리는 `ribbon` 끈
        sph("purple", (hx + 0.2, 4.8, hz + 4.8), 0.95),
        ell("purple", (hx + 0.2, 6.2, hz + 5.4), (0.95, 1.6, 1.15)),
        ell("purple", (hx + 0.2, 4.0, hz + 5.8), (0.85, 1.4, 1.05)),
        ribbon("purple", (hx - 0.3, 5.6, hz + 4.4), (hx - 1.4, 7.6, hz + 1.8), (hx - 2.6, 9.2 + hair_sway * 0.4, hz - 1.6), 0.72, 0.28),
    ]
    prims += ribbon_back_hair_5h(hx, hz, hair_sway, length=26.0, ramp="hair")

    face_part = "face_blink" if blink else "face_open"
    prims += [
        f"    gloss hair {f(hz + 3.5)} 1.1",
        f"    tint hair {f(hz - 4.5)} {f(hz - 23.0)} #f29eb6 0.9",
        f"    decal skin {face_part} {f(hx)} 0 {f(hz)} 108 64 -6",
        f"    cyl_decal skirt frill_tex {f(lean)} 0 {f(18.1 + b)} {f(hip_z + 0.6)} 4",
    ]
    return prims


# ══════════════════════════════════════════════════════════════════════════════
# CASE 4 (4.9등신): 흑적 스트릿 펑크 후드 소녀 (원화 비율 + 리얼 3D 망사 스타킹!)
# ══════════════════════════════════════════════════════════════════════════════
def pose_case4_5h(bob=0.0, lx=0.0, rx=0.0, ll=0.0, rl=0.0, lean=0.0, hair_sway=0.0, blink=False):
    b = bob
    hip_z = LEG_H + b
    waist_z = hip_z + 4.2
    sh_z = hip_z + TORSO_H
    hz = sh_z + NECK_H + HR * 0.98
    stride = 5.4
    lxs, rxs = lx * stride, rx * stride
    hx = lean + 0.5
    prims = []

    # 1. 늘씬한 언밸런스 다리: 오른다리(-Y) 리얼 3D 벡터 망사 스타킹 vs 왼다리(+Y) 맨다리 + 하트 가터 + 통굽 플랫폼 슈즈!
    r_leg_x = lean + rxs * 0.4
    r_leg_y = -2.05
    for side, fx, lift in ((1, lxs, ll), (-1, rxs, rl)):
        y = side * 2.05
        hip = (lean, y, hip_z)
        knee = (lean + fx * 0.55 + 0.5, y * 0.92, 13.4 + lift * 0.65)
        ankle = (lean + fx, y * 0.86, 2.8 + lift)
        if side == -1:
            prims += [
                cap("skin", hip, toward(hip, knee, 0.28), 1.85, 1.65),
                cap("mesh", toward(hip, knee, 0.28), knee, 1.65, 1.32),
                cap("mesh", knee, ankle, 1.30, 0.98),
            ]
        else:
            prims += [
                cap("skin", hip, knee, 1.85, 1.32),
                cap("skin", knee, ankle, 1.30, 0.98),
                ell("dark", toward(hip, knee, 0.30), (1.78, 1.78, 0.52)),
                sph("pink", (lean + fx * 0.16 + 1.75, y * 0.94, toward(hip, knee, 0.30)[2]), 0.58),
                ell("dark", (lean + fx * 0.92, y * 0.88, 4.2 + lift), (1.22, 1.22, 0.45)),
            ]
        prims += [
            ell("dark", (lean + fx + 1.3, y * 0.86, 1.45 + lift), (3.1, 1.65, 1.55)),
            sph("pink", (lean + fx + 2.0, y * 0.86, 2.5 + lift), 0.58),
        ]

    # 2. 크롭 홀터탑 + 맨허리 + 블랙 레이스업 미니스커트 + 오버사이즈 오픈 블랙 집업 후드 재킷!
    prims += [
        cap("skin", (lean + 0.2, 0, sh_z - 0.5), (lean + 0.4, 0, hz - HR * 0.68), 1.15, 1.05),
        cone("skin", (lean + 0.2, 0, hip_z), (lean + 0.2, 0, sh_z - 0.5), 3.2, 2.7),
        ell("dark", (lean + 0.3, 0, sh_z - 0.4), (1.65, 1.65, 0.48)),
        ell("dark", (lean + 0.4, 0, sh_z - 4.4), (3.3, 3.2, 1.7)),
        ribbon("dark", (lean + 2.6, -1.3, sh_z - 0.8), (lean + 3.0, 0.0, sh_z - 2.4), (lean + 3.3, 1.5, sh_z - 3.8), 0.35, 0.35),
        ribbon("dark", (lean + 2.6, 1.3, sh_z - 0.8), (lean + 3.0, 0.0, sh_z - 2.4), (lean + 3.3, -1.5, sh_z - 3.8), 0.35, 0.35),
        cone("skirt", (lean, 0, 19.6 + b), (lean, 0, hip_z + 0.8), 5.2, 3.6),
    ]
    for ang_deg, rt, rb in ((0, 1.9, 2.8), (34, 1.8, 2.6), (-34, 1.8, 2.6), (62, 1.6, 2.4), (-62, 1.6, 2.4)):
        rad = math.radians(ang_deg)
        p0 = (lean - 2.0 * math.cos(rad), 4.0 * math.sin(rad), sh_z - 1.0)
        p1 = (lean - 4.2 * math.cos(rad), 6.2 * math.sin(rad), waist_z)
        p2 = (lean - 6.0 * math.cos(rad), 8.2 * math.sin(rad), 17.6 + b)
        prims.append(ribbon("hood", p0, p1, p2, rt, rb))
    prims += [
        ribbon("white", (lean + 2.0, 3.6, sh_z - 1.8), (lean + 1.8, 4.6, waist_z), (lean + 1.4, 5.4, 18.0 + b), 0.40, 0.38),
        ribbon("white", (lean + 2.0, -3.6, sh_z - 1.8), (lean + 1.8, -4.6, waist_z), (lean + 1.4, -5.4, 18.0 + b), 0.40, 0.38),
    ]

    # 3. 넉넉한 블랙 후드 소매 + 양손
    l_sh = (lean, 4.2, sh_z - 1.2)
    r_sh = (lean, -4.2, sh_z - 1.2)
    l_hand = (lean - lxs * 0.7 + 0.4, 6.4, sh_z - 11.4)
    r_hand = (lean - rxs * 0.7 + 0.4, -6.4, sh_z - 11.4)
    for sh, hand in ((l_sh, l_hand), (r_sh, r_hand)):
        prims += [cap("hood", sh, toward(sh, hand, 0.85), 1.65, 1.95), sph("skin", hand, 0.95)]

    # 4. 두상 + 흑적 투톤 `ribbon` 헤어 (이마·루비 눈 100% 개방!) + 오픈 블랙 후드 & 크림슨 X 패치 + 검정 토끼 인형!
    prims += head_base_5h(hx, hz)
    prims += [
        ell("dark", (hx - 1.4, 0, hz + 1.8), (HR * 1.00, HR * 1.08, HR * 0.98)),
        ribbon("dark", (hx + 2.6, -0.4, hz + 5.1), (hx + 5.0, -0.4, hz + 4.0), (hx + 5.3, -0.5, hz + 2.5), 0.95, 0.18),
        ribbon("red", (hx + 2.6, 1.3, hz + 5.1), (hx + 5.0, 1.4, hz + 4.0), (hx + 5.3, 1.5, hz + 2.4), 0.90, 0.18),
        ribbon("red", (hx + 2.5, -2.0, hz + 5.0), (hx + 4.8, -2.2, hz + 3.9), (hx + 5.1, -2.4, hz + 2.5), 0.90, 0.18),
        ribbon("dark", (hx + 2.2, 3.0, hz + 4.8), (hx + 4.3, 3.4, hz + 3.6), (hx + 4.7, 3.8, hz + 2.2), 0.95, 0.20),
        ribbon("dark", (hx + 2.2, -3.4, hz + 4.8), (hx + 4.3, -3.8, hz + 3.6), (hx + 4.7, -4.1, hz + 2.2), 0.95, 0.20),
        ribbon("red", (hx + 1.4, 5.3, hz + 1.2), (hx + 2.5, 6.0, hz - 6.8), (hx + 1.9, 5.2 + hair_sway * 0.25, hz - 17.5), 1.3, 0.26),
        ribbon("dark", (hx + 0.9, 5.8, hz + 1.4), (hx + 1.7, 6.6, hz - 7.2), (hx + 1.2, 6.0 + hair_sway * 0.25, hz - 18.5), 1.1, 0.24),
        ribbon("red", (hx + 1.4, -5.3, hz + 1.2), (hx + 2.5, -6.0, hz - 6.8), (hx + 1.9, -5.2 + hair_sway * 0.25, hz - 17.5), 1.3, 0.26),
        ribbon("dark", (hx + 0.9, -5.8, hz + 1.4), (hx + 1.7, -6.6, hz - 7.2), (hx + 1.2, -6.0 + hair_sway * 0.25, hz - 18.5), 1.1, 0.24),
    ]
    prims += ribbon_back_hair_5h(hx, hz, hair_sway, length=25.5, ramp="dark", tip_ramp="red")

    prims += [
        ell("hood", (hx - 2.9, 0, hz + 2.0), (HR * 1.12, HR * 1.32, HR * 1.24)),
        ribbon("hood", (hx + 0.2, 5.6, hz + 6.4), (hx + 1.6, 7.1, hz + 1.4), (hx + 1.0, 6.2, hz - 3.8), 1.3, 1.0),
        ribbon("hood", (hx + 0.2, -5.6, hz + 6.4), (hx + 1.6, -7.1, hz + 1.4), (hx + 1.0, -6.2, hz - 3.8), 1.3, 1.0),
        cap("red", (hx - 0.6, -5.8, hz + 5.8), (hx + 1.8, -4.0, hz + 7.4), 0.50, 0.50),
        cap("red", (hx + 1.8, -5.6, hz + 5.8), (hx - 0.6, -4.2, hz + 7.4), 0.50, 0.50),
        sph("dark", (hx + 1.4, 5.0, hz + 6.4), 1.70),
        ribbon("dark", (hx + 1.0, 5.2, hz + 7.6), (hx + 0.4, 5.8, hz + 9.8), (hx + 0.2, 6.4, hz + 11.4), 0.68, 0.28),
        ribbon("dark", (hx + 1.2, 6.0, hz + 7.0), (hx + 1.0, 7.6, hz + 8.0), (hx + 0.8, 9.2, hz + 8.4), 0.64, 0.28),
        sph("white", (hx + 3.0, 5.2, hz + 6.4), 0.46),
    ]

    face_part = "face_blink" if blink else "face_open"
    prims += [
        f"    gloss dark {f(hz + 3.3)} 1.0",
        f"    tint red {f(hz - 2.0)} {f(hz - 22.0)} #ff5c8a 0.6",
        f"    decal skin {face_part} {f(hx)} 0 {f(hz)} 108 64 -6",
        f"    cyl_decal skirt skirt_tex {f(lean)} 0 {f(19.5 + b)} {f(hip_z + 0.8)} 1",
        f"    cyl_decal mesh fishnet_tex {f(r_leg_x)} {f(r_leg_y)} {f(2.8 + rl)} {f(22.0 + b)} 1",
    ]
    return prims


# ══════════════════════════════════════════════════════════════════════════════
# CASE 5 (4.9등신): 아이스블루 사이드번 아카데미 소녀 (원화 비율!)
# ══════════════════════════════════════════════════════════════════════════════
def pose_case5_5h(bob=0.0, lx=0.0, rx=0.0, ll=0.0, rl=0.0, lean=0.0, hair_sway=0.0, blink=False):
    b = bob
    hip_z = LEG_H + b
    waist_z = hip_z + 4.2
    sh_z = hip_z + TORSO_H
    hz = sh_z + NECK_H + HR * 0.98
    stride = 5.4
    lxs, rxs = lx * stride, rx * stride
    hx = lean + 0.5
    prims = []

    # 1. 늘씬한 맨 허벅지 + 다크 니삭스 + 왼쪽(+Y) 핑크 리본 가터 + 브라운 로퍼
    for side, fx, lift in ((1, lxs, ll), (-1, rxs, rl)):
        y = side * 2.05
        hip = (lean, y, hip_z)
        knee = (lean + fx * 0.55 + 0.5, y * 0.92, 13.4 + lift * 0.65)
        ankle = (lean + fx, y * 0.86, 2.4 + lift)
        sock_top = toward(hip, knee, 0.42)
        prims += [
            cap("skin", hip, sock_top, 1.85, 1.58),
            cap("tights", sock_top, knee, 1.58, 1.28),
            cap("tights", knee, ankle, 1.26, 0.94),
            ell("shoe", (lean + fx + 1.3, y * 0.86, 1.25 + lift), (2.9, 1.45, 1.25)),
        ]
        if side == 1:
            prims += [
                ell("pink", sock_top, (1.72, 1.72, 0.42)),
                ribbon("pink", (sock_top[0], sock_top[1] + 1.6, sock_top[2]),
                       (sock_top[0] - 0.3, sock_top[1] + 3.2, sock_top[2] - 2.6),
                       (sock_top[0] - 0.8, sock_top[1] + 4.4, sock_top[2] - 5.8), 0.36, 0.20),
            ]

    # 2. 화이트 금장 더블 재킷 + 인디고 타이 & 크리스탈 브로치 + 360° 벡터 비대칭 플리츠 스커트!
    prims += [
        cap("skin", (lean + 0.2, 0, sh_z - 0.5), (lean + 0.4, 0, hz - HR * 0.68), 1.15, 1.05),
        cone("white", (lean + 0.1, 0, waist_z - 1.8), (lean + 0.1, 0, sh_z - 0.6), 3.3, 2.9),
        cone("white", (lean + 0.1, 0, hip_z - 0.4), (lean + 0.1, 0, waist_z - 1.4), 4.0, 3.2),
        ell("gold", (lean + 0.1, 0, hip_z - 0.5), (4.2, 4.2, 0.42)),
        ribbon("gold", (lean + 3.2, 0.4, sh_z - 2.4), (lean + 3.4, 0.4, waist_z + 0.4), (lean + 3.8, 0.4, hip_z - 0.4), 0.32, 0.32),
        ell("indigo", (lean + 0.5, 0, sh_z - 0.7), (2.9, 3.1, 0.8)),
        sph("indigo", (lean + 3.2, 0, sh_z - 1.5), 0.85),
        sph("gem", (lean + 3.8, 0, sh_z - 1.4), 0.72),
        ribbon("indigo", (lean + 3.4, 0.6, sh_z - 2.1), (lean + 3.6, 1.2, sh_z - 4.4), (lean + 3.7, 1.5, sh_z - 6.8), 0.48, 0.26),
        ribbon("indigo", (lean + 3.4, -0.6, sh_z - 2.1), (lean + 3.6, -1.2, sh_z - 4.4), (lean + 3.7, -1.5, sh_z - 6.8), 0.48, 0.26),
        cone("skirt", (lean, 0, 18.6 + b), (lean, 0, hip_z + 0.8), 7.6, 4.0),
        ribbon("peri", (lean - 3.4, 2.0, hip_z), (lean - 5.0, 3.8, 20.0 + b), (lean - 6.6, 5.4 + hair_sway * 0.4, 14.0 + b), 0.75, 0.28),
        ribbon("peri", (lean - 3.4, -2.0, hip_z), (lean - 5.0, -3.8, 20.0 + b), (lean - 6.6, -5.4 + hair_sway * 0.4, 14.0 + b), 0.75, 0.28),
    ]

    # 3. 양팔 — 화이트 퍼프 반팔 + 페리윙클 암밴드 링 + 슬림 흰 긴팔
    l_sh = (lean, 3.9, sh_z - 1.0)
    r_sh = (lean, -3.9, sh_z - 1.0)
    l_hand = (lean - lxs * 0.75 + 0.8, 6.0, sh_z - 11.8)
    r_hand = (lean - rxs * 0.75 + 0.8, -6.0, sh_z - 11.8)
    for sh, hand in ((l_sh, l_hand), (r_sh, r_hand)):
        mid = toward(sh, hand, 0.34)
        prims += [
            sph("white", toward(sh, hand, 0.14), 1.8),
            sph("peri", mid, 1.35),
            cap("white", mid, toward(sh, hand, 0.88), 1.08, 0.88),
            sph("skin", hand, 0.95),
        ]

    # 4. 두상 + 아이스블루 롱 웨이브 헤어 + 오른쪽(-Y) 사이드번·포니테일·핑크골드 리본!
    prims += head_base_5h(hx, hz)
    prims += [ell("hair", (hx - 0.8, 0, hz + 1.5), (HR * 1.07, HR * 1.11, HR * 1.01))]
    prims += ribbon_bangs_5h(hx, hz, ramp="hair", tip_z=2.1)
    prims += [
        ell("white", (hx + 3.9, -3.2, hz + 3.3), (0.45, 1.1, 0.38)),
        ribbon("hair", (hx + 1.1, 5.4, hz + 1.4), (hx + 2.2, 5.8, hz - 7.0), (hx + 1.6, 5.0 + hair_sway * 0.2, hz - 17.5), 1.45, 0.28),
        ribbon("hair", (hx + 1.1, -5.4, hz + 1.4), (hx + 2.2, -5.8, hz - 7.0), (hx + 1.6, -5.0 + hair_sway * 0.2, hz - 17.5), 1.45, 0.28),
        # 오른쪽 위(-Y) 사이드번 + 핑크·골드 리본 + 웨이브 사이드 포니테일
        sph("hair", (hx - 0.4, -5.6, hz + 4.8), 1.85),
        ell("pink", (hx + 0.1, -6.4, hz + 3.6), (0.8, 1.05, 0.9)),
        ribbon("gold", (hx - 0.1, -6.6, hz + 3.2), (hx - 0.5, -7.4, hz + 1.4), (hx - 0.9, -7.8, hz - 0.6), 0.45, 0.20),
        ribbon("hair", (hx - 0.8, -6.2, hz + 3.8), (hx - 2.2, -8.8, hz - 6.0), (hx - 3.2, -8.0 + hair_sway * 0.5, hz - 19.5), 1.75, 0.35),
        ribbon("hair", (hx - 1.2, -5.8, hz + 3.4), (hx - 2.8, -7.8, hz - 7.2), (hx - 3.8, -9.4 + hair_sway * 0.5, hz - 18.0), 1.4, 0.28),
    ]
    prims += ribbon_back_hair_5h(hx, hz, hair_sway, length=27.5, ramp="hair")

    face_part = "face_blink" if blink else "face_open"
    prims += [
        f"    gloss hair {f(hz + 3.5)} 1.2",
        f"    tint hair {f(hz - 3.0)} {f(hz - 24.0)} #becaff 0.6",
        f"    decal skin {face_part} {f(hx)} 0 {f(hz)} 108 64 -6",
        f"    cyl_decal skirt skirt_tex {f(lean)} 0 {f(18.5 + b)} {f(hip_z + 0.8)} 1",
    ]
    return prims


# ══════════════════════════════════════════════════════════════════════════════
# CASE 6 (4.9등신): 그래픽 누아르·여우가면 사이버 쿠노이치 (case6.webp 오른쪽 전투폼!)
# ══════════════════════════════════════════════════════════════════════════════
def pose_case6_5h(bob=0.0, lx=0.0, rx=0.0, ll=0.0, rl=0.0, lean=0.0, hair_sway=0.0, blink=False):
    b = bob
    hip_z = LEG_H + b
    waist_z = hip_z + 4.2
    sh_z = hip_z + TORSO_H
    hz = sh_z + NECK_H + HR * 0.98
    stride = 5.6
    lxs, rxs = lx * stride, rx * stride
    hx = lean + 0.5
    prims = []

    # 1. 글로시 칠흑·크림슨 아머 사이하이 부츠 & 늘씬한 다리
    for side, fx, lift in ((1, lxs, ll), (-1, rxs, rl)):
        y = side * 2.05
        hip = (lean, y, hip_z)
        knee = (lean + fx * 0.55 + 0.5, y * 0.92, 13.4 + lift * 0.65)
        ankle = (lean + fx, y * 0.86, 2.5 + lift)
        prims += [
            # 허벅지 크림슨 포인트 + 글로시 블랙 바디슈트 다리
            cap("crimson", hip, toward(hip, knee, 0.36), 1.88, 1.62),
            cap("suit", toward(hip, knee, 0.32), knee, 1.65, 1.30),
            cap("suit", knee, ankle, 1.32, 0.98),
            # 무릎/발목 크림슨 아머 링
            ell("crimson", knee, (1.42, 1.38, 0.52)),
            ell("suit", (lean + fx + 1.3, y * 0.86, 1.25 + lift), (2.95, 1.42, 1.22)),
            ell("crimson", (lean + fx + 1.5, y * 0.86, 2.1 + lift), (1.3, 1.05, 0.36)),
        ]

    # 2. 크림슨 상체 홀터 + 글로시 칠흑 오프숄더 바디슈트 + 크림슨 가슴 리본 + 금박 벚꽃 브로케이드 스커트!
    prims += [
        # 목 + 검정 초커
        cap("skin", (lean + 0.2, 0, sh_z - 0.4), (lean + 0.4, 0, hz - HR * 0.68), 1.12, 1.04),
        cone("suit", (lean + 0.25, 0, sh_z + 0.0), (lean + 0.3, 0, sh_z + 1.1), 1.35, 1.25),
        # 원화의 강렬한 선홍색(크림슨) 어깨·가슴 홀터 슈트 + X자 검정 스트랩
        cone("crimson", (lean + 0.1, 0, sh_z - 4.4), (lean + 0.1, 0, sh_z + 0.2), 3.3, 3.0),
        ell("crimson", (lean + 0.1, 2.8, sh_z - 1.1), (2.1, 2.1, 1.45)),
        ell("crimson", (lean + 0.1, -2.8, sh_z - 1.1), (2.1, 2.1, 1.45)),
        # 가슴 중앙 작은 피부 컷아웃 + 글로시 블랙 오프숄더 뷔스티에
        ell("skin", (lean + 2.6, 0, sh_z - 3.6), (1.2, 2.0, 0.95)),
        cap("suit", (lean + 2.6, -1.6, sh_z - 0.6), (lean + 2.8, 1.6, sh_z - 3.8), 0.28, 0.28),
        cap("suit", (lean + 2.6, 1.6, sh_z - 0.6), (lean + 2.8, -1.6, sh_z - 3.8), 0.28, 0.28),
        # 오프숄더 글로시 블랙 아머 바디 + 은색 장식
        cone("suit", (lean + 0.1, 0, waist_z - 2.6), (lean + 0.1, 0, sh_z - 3.8), 3.35, 3.45),
        cone("suit", (lean + 0.05, 0, hip_z - 1.0), (lean + 0.1, 0, waist_z - 2.0), 3.9, 3.3),
        # 오프숄더 접힌 깃 테두리(다크 건메탈-실버 라인!)
        ell("trim", (lean + 0.2, 0, sh_z - 3.8), (3.55, 4.4, 0.42)),
        sph("trim", (lean + 3.45, 0, sh_z - 4.8), 0.56),
        # 가슴 중앙에서 펄럭이는 두 가닥 선홍색 크림슨 리본!
        ribbon("crimson", (lean + 3.4, 0.4, sh_z - 5.1), (lean + 3.8, 1.4, waist_z - 1.2), (lean + 3.6, 2.2 + hair_sway * 0.2, hip_z - 2.2), 0.72, 0.34),
        ribbon("crimson", (lean + 3.4, -0.4, sh_z - 5.1), (lean + 3.8, -1.4, waist_z - 1.2), (lean + 3.6, -2.2 + hair_sway * 0.2, hip_z - 2.2), 0.72, 0.34),
        # 금박 벚꽃 브로케이드 스커트(cyl_decal)
        cone("skirt", (lean, 0, 17.6 + b), (lean, 0, hip_z + 0.4), 6.2, 3.9),
    ]

    # 3. 허리 뒤쪽 가로 쌍검(위: 주홍 칠기 칼집, 아래: 흑자색+금장 칼집!) + 양팔 글로시 블랙 건틀릿 + 오른손(-Y) 검 자루!
    # 가로 쌍검 (|y| <= 16.5 로 8방향 전 각도 클리핑 0건!)
    prims += [
        # 주홍빛(버밀리온) 상단 카타나 칼집
        cap("scarlet", (lean - 3.6, -15.5, hip_z - 0.6), (lean - 3.2, 13.0, hip_z - 1.6), 0.85, 0.75),
        cap("gold", (lean - 3.6, -15.8, hip_z - 0.6), (lean - 3.55, -14.2, hip_z - 0.65), 0.90, 0.90),
        cap("suit", (lean - 3.4, -6.5, hip_z - 0.9), (lean - 3.3, -3.5, hip_z - 1.0), 0.98, 0.98),
        # 흑자색+금장 하단 카타나 칼집
        cap("scabbard", (lean - 3.8, -13.5, hip_z - 2.6), (lean - 3.4, 15.2, hip_z - 3.0), 0.78, 0.72),
        cap("gold", (lean - 3.4, 13.8, hip_z - 3.0), (lean - 3.35, 15.6, hip_z - 3.0), 0.82, 0.82),
    ]
    # 양팔: 글로시 블랙 슬림 건틀릿 + 붉은 팔뚝 끈 + 오른손(-Y) 검 손잡이
    l_sh = (lean, 3.9, sh_z - 1.2)
    r_sh = (lean, -3.9, sh_z - 1.2)
    l_el = (lean - lxs * 0.25 + 0.4, 5.2, sh_z - 6.2)
    l_hand = (lean - lxs * 0.65 + 1.0, 5.9, sh_z - 11.4)
    r_el = (lean + 0.4, -5.2, sh_z - 6.0)
    r_hand = (lean + 2.2 - rxs * 0.35, -5.8, sh_z - 11.2)
    for side, sh, el, hand in ((1, l_sh, l_el, l_hand), (-1, r_sh, r_el, r_hand)):
        prims += [
            cap("suit", sh, el, 1.22, 1.12),
            ell("crimson", el, (1.28, 1.28, 0.65)),
            cap("suit", el, hand, 1.15, 0.95),
            sph("crimson", toward(el, hand, 0.92), 0.88),
        ]
        # 붉은 끈 장식
        prims.append(ribbon("crimson", el, (el[0] - 0.8, el[1] + side * 1.4, el[2] - 3.6),
                            (el[0] - 1.4, el[1] + side * 2.0 + hair_sway * 0.25, el[2] - 7.8), 0.34, 0.16))
    # 오른손(-Y)에 쥔 검은-크림슨 다이아몬드 자루 카타나!
    prims += [
        cap("suit", (r_hand[0] + 1.8, r_hand[1] - 0.6, r_hand[2] + 3.4), (r_hand[0] - 2.6, r_hand[1] - 2.8, r_hand[2] - 4.4), 0.58, 0.52),
        ell("gold", (r_hand[0] + 1.8, r_hand[1] - 0.6, r_hand[2] + 3.4), (1.05, 1.05, 0.38)),
        sph("crimson", (r_hand[0] + 0.4, r_hand[1] - 1.2, r_hand[2] + 1.0), 0.42),
        sph("crimson", (r_hand[0] - 0.8, r_hand[1] - 1.8, r_hand[2] - 1.2), 0.42),
    ]

    # 4. case6.webp 전용 날렵한 쿨 누아르 두상 (HR6=6.0, 갸름하고 예리한 V턱!) + 칼같은 일자 히메 앞머리는 256×160 누아르 데칼로!
    hr6 = 6.0
    hz = sh_z + NECK_H + hr6 * 0.96
    prims += [
        ell("skin", (hx, 0, hz + 0.3), (hr6 * 0.93, hr6 * 0.96, hr6 * 0.95)),
        cone("skin", (hx + 0.55, 0, hz - hr6 * 0.96), (hx + 0.2, 0, hz - 0.5), hr6 * 0.28, hr6 * 0.82),
        # 매끈한 칠흑 상단·후두부 돔 (앞이마 두꺼운 3D 튜브 대신 256×160 칼같은 일자 앞머리+네온핑크 광택+캐스트 그림자!)
        ell("hair", (hx - 1.15, 0, hz + 1.65), (hr6 * 1.05, hr6 * 1.10, hr6 * 1.00)),
        # 뾰족한 좌우 히메 사이드 록 + 길게 휘날리는 칠흑 롱헤어
        ribbon("hair", (hx + 1.0, hr6 * 0.98, hz + 1.4), (hx + 2.1, hr6 * 1.08, hz - 7.0), (hx + 1.4, hr6 * 0.98 + hair_sway * 0.3, hz - 19.5), 1.48, 0.26),
        ribbon("hair", (hx + 1.0, -hr6 * 0.98, hz + 1.4), (hx + 2.1, -hr6 * 1.08, hz - 7.0), (hx + 1.4, -hr6 * 0.98 + hair_sway * 0.3, hz - 19.5), 1.48, 0.26),
        # 원화 왼쪽 관자놀이(+Y) 금빛 원형 장식 + 붉은 매듭 술
        ell("gold", (hx + 0.5, hr6 * 1.06, hz + 1.0), (1.15, 0.65, 1.15)),
        ribbon("crimson", (hx + 0.3, hr6 * 1.10, hz + 0.2), (hx + 0.1, hr6 * 1.16, hz - 2.6), (hx - 0.1, hr6 * 1.20, hz - 5.2), 0.34, 0.16),
    ]
    prims += ribbon_back_hair_5h(hx, hz, hair_sway, length=29.0, ramp="hair")
    # 원화 시그니처: 등 뒤 머릿결에서 자연스럽게 우아하게 갈라져 나가는 칠흑+핫핑크 헤어 커튼!
    prims += [
        ribbon("hair", (hx - 4.0, 4.4, hz - 3.5), (hx - 6.0, 7.6 + hair_sway * 0.3, hz - 14.5), (hx - 7.0, 9.8 + hair_sway * 0.5, hz - 25.0), 1.95, 0.30),
        ribbon("hair", (hx - 4.0, -4.4, hz - 3.5), (hx - 6.0, -7.6 + hair_sway * 0.3, hz - 14.5), (hx - 7.0, -9.8 + hair_sway * 0.5, hz - 25.0), 1.95, 0.30),
    ]

    # 5. 아이코닉 3D 칠흑·선홍·금장 여우가면(키츠네 마스크) — 원화 오른쪽(+Y 상단 관자놀이)에 비스듬히 착용!
    mc = (hx + 1.1, 4.9, hz + 5.7)
    prims += [
        # 매끈한 칠흑 여우가면 얼굴 & 주둥이
        ell("mask", mc, (2.2, 3.1, 2.8)),
        cone("mask", (mc[0] + 0.8, mc[1] + 0.6, mc[2] - 2.4), (mc[0] + 2.2, mc[1] + 1.0, mc[2] - 3.4), 1.7, 0.7),
        # 뾰족하게 솟은 두 여우 귀 (칠흑 외곽 + 선홍 안쪽 + 금빛 포인트!)
        cone("mask", (mc[0] - 0.4, mc[1] - 1.5, mc[2] + 1.8), (mc[0] - 0.6, mc[1] - 2.4, mc[2] + 6.4), 1.35, 0.22),
        cone("mask", (mc[0] - 0.4, mc[1] + 1.5, mc[2] + 1.8), (mc[0] - 0.6, mc[1] + 2.6, mc[2] + 6.4), 1.35, 0.22),
        cone("crimson", (mc[0] + 0.35, mc[1] - 1.5, mc[2] + 2.1), (mc[0] + 0.15, mc[1] - 2.2, mc[2] + 5.2), 0.75, 0.14),
        cone("crimson", (mc[0] + 0.35, mc[1] + 1.5, mc[2] + 2.1), (mc[0] + 0.15, mc[1] + 2.3, mc[2] + 5.2), 0.75, 0.14),
        # 여우가면 금빛 눈매 & 이마 크림슨 문양!
        ell("gold", (mc[0] + 1.7, mc[1] - 0.8, mc[2] - 0.1), (0.65, 1.05, 0.42)),
        ell("gold", (mc[0] + 1.7, mc[1] + 1.2, mc[2] + 0.1), (0.65, 1.05, 0.42)),
        sph("crimson", (mc[0] + 1.9, mc[1] + 0.2, mc[2] + 1.3), 0.58),
        ell("crimson", (mc[0] + 1.5, mc[1] + 2.3, mc[2] - 1.1), (0.6, 0.8, 0.45)),
    ]

    face_part = "face_blink" if blink else "face_open"
    prims += [
        f"    gloss hair {f(hz + 3.2)} 0.9",
        f"    tint hair {f(hz - 14.0)} {f(hz - 29.0)} #ff74c6 0.7",
        f"    decal skin {face_part} {f(hx)} 0 {f(hz)} 128 84 -3",
        f"    cyl_decal skirt brocade_tex {f(lean)} 0 {f(17.5 + b)} {f(hip_z + 0.4)} 2",
    ]
    return prims


# ══════════════════════════════════════════════════════════════════════════════
# CASE 7 (4.9등신): 모던 하이디테일 가챠·네오와후 설백 검희 (case7.png 원화 충실 반영!)
# ══════════════════════════════════════════════════════════════════════════════
def pose_case7_5h(bob=0.0, lx=0.0, rx=0.0, ll=0.0, rl=0.0, lean=0.0, hair_sway=0.0, blink=False):
    b = bob
    hip_z = LEG_H + b
    waist_z = hip_z + 4.2
    sh_z = hip_z + TORSO_H
    hz = sh_z + NECK_H + HR * 0.98
    stride = 5.4
    lxs, rxs = lx * stride, rx * stride
    hx = lean + 0.5
    prims = []

    # 1. 좌우 비대칭 망사 스타킹(오른다리 -Y: 다이아 컷아웃, 왼다리 +Y: 검정 가터밴드!) + 검정 스트랩 힐 부츠!
    for side, fx, lift, mesh_ramp in ((1, lxs, ll, "mesh_l"), (-1, rxs, rl, "mesh_r")):
        y = side * 2.0
        hip = (lean, y, hip_z)
        knee = (lean + fx * 0.55 + 0.5, y * 0.92, 13.4 + lift * 0.65)
        ankle = (lean + fx, y * 0.86, 2.8 + lift)
        boot_top = (lean + fx * 0.82 + 0.15, y * 0.88, 7.6 + lift * 0.85)
        prims += [
            cap(mesh_ramp, hip, knee, 1.86, 1.30),
            cap(mesh_ramp, knee, boot_top, 1.28, 1.06),
            # 검정 하이힐 앵클부츠 + 발목 이중 스트랩
            cap("dark", boot_top, ankle, 1.14, 0.96),
            ell("dark", (lean + fx + 1.3, y * 0.86, 1.25 + lift), (2.95, 1.38, 1.20)),
            ell("armor", (boot_top[0], boot_top[1], boot_top[2] - 0.3), (1.22, 1.22, 0.32)),
            ell("armor", (boot_top[0] + 0.1, boot_top[1], boot_top[2] - 1.5), (1.18, 1.18, 0.30)),
        ]
        # 좌우 각 다리 전용 cyl_decal (오른다리 다이아 컷아웃 / 왼다리 검정 가터!)
        tex = "fishnet_l_tex" if side == 1 else "fishnet_r_tex"
        prims.append(f"    cyl_decal {mesh_ramp} {tex} {f(lean + fx * 0.45)} {f(y * 0.94)} {f(7.5 + lift)} {f(hip_z)} 1")

    # 2. 화이트 기모노 랩 상의 + 검정 홀터넥 + 붉은 가슴 끈 & 흰 폼폼 + 검정 하이웨스트 쇼츠 + 핫마젠타 플리츠 스커트 플랩!
    prims += [
        cap("skin", (lean + 0.2, 0, sh_z - 0.4), (lean + 0.4, 0, hz - HR * 0.68), 1.12, 1.04),
        # 검정 홀터넥 칼라
        cone("dark", (lean + 0.25, 0, sh_z - 0.3), (lean + 0.32, 0, sh_z + 1.1), 1.48, 1.32),
        # 화이트 기모노 랩 상의 + 가슴 붉은 끈 + 흰 폼폼 장식
        cone("white", (lean + 0.1, 0, waist_z - 1.6), (lean + 0.1, 0, sh_z - 0.6), 3.35, 2.95),
        ell("skin", (lean + 2.5, 0, sh_z - 3.0), (1.1, 1.5, 1.25)),
        cap("red", (lean + 2.8, -2.0, sh_z - 1.4), (lean + 2.8, 2.0, sh_z - 1.4), 0.30, 0.30),
        sph("fur", (lean + 3.1, 0.0, sh_z - 2.3), 0.72),
        cap("red", (lean + 3.1, 0.0, sh_z - 2.8), (lean + 3.2, 0.0, sh_z - 4.0), 0.24, 0.20),
        # 검정 하이웨스트 쇼츠
        cone("dark", (lean + 0.1, 0, hip_z - 2.8), (lean + 0.1, 0, waist_z - 0.8), 3.85, 3.25),
        # 시그니처 선명한 핫마젠타-크림슨 플리츠 스커트 플랩 (좌우 허리에서 강렬하게!)
        ribbon("magenta", (lean + 1.6, 2.4, waist_z - 0.4), (lean + 2.2, 4.4, hip_z - 1.0), (lean + 2.0, 5.4, hip_z - 5.6), 1.9, 2.3),
        ribbon("magenta", (lean + 1.6, -2.4, waist_z - 0.4), (lean + 2.2, -4.4, hip_z - 1.0), (lean + 2.0, -5.4, hip_z - 5.6), 1.9, 2.3),
        ribbon("magenta", (lean - 1.0, 3.0, waist_z - 0.4), (lean - 1.8, 5.2, hip_z - 1.2), (lean - 2.2, 6.0, hip_z - 5.8), 1.8, 2.2),
        ribbon("magenta", (lean - 1.0, -3.0, waist_z - 0.4), (lean - 1.8, -5.2, hip_z - 1.2), (lean - 2.2, -6.0, hip_z - 5.8), 1.8, 2.2),
        # 허리 검정 오비 벨트 & 정면 우측(-Y) 큰 검정-흰줄 오비 리본 매듭!
        ell("dark", (lean + 0.1, 0, waist_z - 0.6), (3.65, 3.85, 1.15)),
        sph("dark", (lean + 3.6, -1.2, waist_z - 0.8), 1.15),
        ell("dark", (lean + 3.4, -3.0, waist_z - 0.5), (0.95, 2.1, 1.35)),
        ell("dark", (lean + 3.4, 0.7, waist_z - 0.5), (0.95, 1.9, 1.25)),
        ell("white", (lean + 3.7, -3.0, waist_z - 0.5), (0.35, 1.8, 0.38)),
        ell("white", (lean + 3.7, 0.7, waist_z - 0.5), (0.35, 1.6, 0.35)),
        # 원화 시그니처: 우측 앞(-Y)으로 길게 늘어지는 파스텔 핑크 다이아몬드 새시 리본 + 붉은 매듭!
        ribbon("pink_sash", (lean + 3.4, -2.2, waist_z - 1.4),
               (lean + 4.0, -5.0, hip_z - 5.5),
               (lean + 3.2, -6.6 + hair_sway * 0.3, 6.2 + b), 1.15, 0.55),
        ribbon("pink_sash", (lean + 3.4, -0.4, waist_z - 1.6),
               (lean + 3.8, -1.2, hip_z - 3.6),
               (lean + 3.6, -1.4, hip_z - 7.8), 0.95, 0.45),
        sph("red", (lean + 3.6, -5.6 + hair_sway * 0.2, 11.4 + b), 0.62),
        sph("red", (lean + 3.4, -6.2 + hair_sway * 0.25, 8.6 + b), 0.58),
        sph("red", (lean + 3.7, -1.3, hip_z - 6.0), 0.55),
    ]

    # 3. 좌우 비대칭 어깨 장식 — 왼어깨(+Y): 폭신한 설백 모피 숄! / 오른어깨(-Y): 다크 브론즈 사무라이 소데 갑옷!
    # 왼어깨(+Y) 폭신한 흰 모피 숄 (부드러운 솜뭉치 클러스터)
    for fx, fy, fz, fr in (
        (0.6, 4.4, sh_z + 0.5, 2.25),
        (-0.8, 5.2, sh_z - 0.2, 2.35),
        (1.6, 3.4, sh_z - 0.4, 1.95),
        (-2.0, 4.4, sh_z - 0.8, 2.15),
        (-0.4, 3.0, sh_z + 0.8, 1.90),
    ):
        prims.append(sph("fur", (lean + fx, fy, fz), fr))
    # 오른어깨(-Y) 3단 다크 브론즈 사무라이 소데 갑옷 + 붉은 끈
    for ki, dz in enumerate((0.2, -1.3, -2.8)):
        prims.append(ell("armor", (lean + 0.1, -4.6 - ki * 0.25, sh_z + dz), (2.25, 1.05, 0.88)))
        prims.append(sph("red", (lean + 1.4, -5.1 - ki * 0.25, sh_z + dz), 0.36))

    # 4. 좌우 비대칭 와이드 후리소데 소매 + 검정 반장갑 + 뒤로 활짝 펼쳐지는 보라-금빛 은방울꽃 하오리 코트자락!
    l_sh = (lean, 4.0, sh_z - 1.2)
    r_sh = (lean, -4.0, sh_z - 1.2)
    l_el = (lean - lxs * 0.25 + 0.2, 6.2, sh_z - 6.4)
    l_hand = (lean - lxs * 0.6 + 1.0, 8.4, sh_z - 11.4)
    r_el = (lean - rxs * 0.25 + 0.2, -6.2, sh_z - 6.4)
    r_hand = (lean - rxs * 0.6 + 1.0, -8.4, sh_z - 11.4)
    prims += [
        # 왼팔(+Y): 검정→페리윙클 블루 그라데이션 와이드 소매!
        cap("sleeve_l", l_sh, l_el, 1.65, 2.55),
        cone("sleeve_l", (l_el[0] - 0.4, l_el[1] + 0.8, l_el[2] - 5.2), (l_sh[0], l_sh[1] + 0.4, l_sh[2] - 0.8), 3.4, 1.8),
        sph("dark", l_hand, 0.95),
        # 오른팔(-Y): 화이트→연보라 와이드 기모노 소매!
        cap("white", r_sh, r_el, 1.65, 2.45),
        cone("white", (r_el[0] - 0.4, r_el[1] - 0.8, r_el[2] - 5.0), (r_sh[0], r_sh[1] - 0.4, r_sh[2] - 0.8), 3.2, 1.8),
        sph("dark", r_hand, 0.95),
    ]
    # 시그니처 앞트임 오픈 하오리 코트자락!! (정면이 활짝 열려 망사 스타킹+다이아컷아웃+가터+핑크새시가 100% 드러나고,
    # 뒤와 양옆으로 보라-금빛 은방울꽃 코트자락이 날개처럼 장대하게 펼쳐짐 — cyl_decal 이 모든 coat 리본에 매핑!)
    for ang_deg, rt, rb, spread_y, bot_z in (
        (180, 2.5, 3.2, 0.0, 8.2),
        (152, 2.4, 3.2, 4.6, 7.6), (-152, 2.4, 3.2, -4.6, 7.6),
        (124, 2.3, 3.1, 8.6, 6.8), (-124, 2.3, 3.1, -8.6, 6.8),
        (98,  2.1, 2.9, 11.4, 7.4), (-98,  2.1, 2.9, -11.4, 7.4),
    ):
        rad = math.radians(ang_deg)
        p0 = (lean + 3.2 * math.cos(rad) - 0.6, 3.4 * math.sin(rad), waist_z - 1.0)
        p1 = (lean + 6.4 * math.cos(rad) - 1.2, spread_y * 0.72 + hair_sway * 0.2, 16.5 + b)
        p2 = (lean + 8.8 * math.cos(rad) - 1.6, spread_y + hair_sway * 0.45, bot_z + b)
        prims.append(ribbon("coat", p0, p1, p2, rt, rb))

    # 5. 등 뒤 대각선 하이테크 오다치 대검! (왼위 +Y: 은백 자루+붉은 술 / 오른아래 -Y: 다크 건메탈 칼집!)
    # |y| <= 19.5 로 8방향 전 각도 클리핑 0건!
    s_hi = (lean - 4.2, 18.8, sh_z - 0.8)
    s_mid = (lean - 4.6, 5.2, hip_z + 0.4)
    s_lo = (lean - 4.8, -19.2, hip_z - 8.2)
    prims += [
        cap("white", s_mid, s_hi, 0.72, 0.65),
        ell("dark", s_mid, (0.95, 1.25, 1.25)),
        sph("red", toward(s_mid, s_hi, 0.35), 0.46),
        sph("red", s_hi, 0.55),
        # 자루 끝 붉은 태슬!
        ribbon("red", s_hi, (s_hi[0] - 0.4, s_hi[1] + 0.6, s_hi[2] - 4.2), (s_hi[0] - 0.8, s_hi[1] + 0.4 + hair_sway * 0.3, s_hi[2] - 8.4), 0.38, 0.22),
        # 다크 건메탈 테크 칼집
        cap("armor", s_mid, s_lo, 0.96, 1.08),
        ell("armor", s_lo, (1.15, 1.45, 1.45)),
    ]

    # 6. case7.png 전용 세련된 가챠 V라인 두상 (HR7=6.0) + 극세 투명 설백 앞머리 & 교차 헤어핀은 256×160 가챠 데칼로!
    hr7 = 6.0
    hz = sh_z + NECK_H + hr7 * 0.96
    prims += [
        ell("skin", (hx, 0, hz + 0.3), (hr7 * 0.93, hr7 * 0.98, hr7 * 0.95)),
        cone("skin", (hx + 0.52, 0, hz - hr7 * 0.95), (hx + 0.2, 0, hz - 0.5), hr7 * 0.30, hr7 * 0.84),
        ell("hair", (hx - 1.15, 0, hz + 1.65), (hr7 * 1.05, hr7 * 1.11, hr7 * 1.00)),
        # 좌우 땋은 옆머리 + 원화 시그니처: 우아하게 사선 아래로 날리는 설백 헤어 윙!
        ribbon("hair", (hx + 1.0, hr7 * 0.98, hz + 1.4), (hx + 2.0, hr7 * 1.06, hz - 7.0), (hx + 1.6, hr7 * 0.95 + hair_sway * 0.2, hz - 18.5), 1.42, 0.26),
        ribbon("hair", (hx + 1.0, -hr7 * 0.98, hz + 1.4), (hx + 2.0, -hr7 * 1.06, hz - 7.0), (hx + 1.6, -hr7 * 0.95 + hair_sway * 0.2, hz - 18.5), 1.42, 0.26),
        ribbon("hair", (hx - 0.3, hr7 * 0.88, hz + 2.2), (hx - 1.4, hr7 * 1.32, hz - 1.4), (hx - 2.6, hr7 * 1.68 + hair_sway * 0.3, hz - 7.6), 1.08, 0.16),
        ribbon("hair", (hx - 0.3, -hr7 * 0.88, hz + 2.2), (hx - 1.4, -hr7 * 1.32, hz - 1.4), (hx - 2.6, -hr7 * 1.68 + hair_sway * 0.3, hz - 7.6), 1.08, 0.16),
        # 오른관자놀이(-Y): 핑크 & 블루 꽃 장식 + 푸른 리본 끈!
        sph("magenta", (hx + 1.0, -hr7 * 0.98, hz + 4.0), 1.05),
        sph("sleeve_l", (hx + 0.7, -hr7 * 1.06, hz + 2.7), 0.92),
        ribbon("sleeve_l", (hx + 0.3, -hr7 * 1.08, hz + 2.1), (hx - 0.6, -hr7 * 1.36, hz - 4.0), (hx - 1.4, -hr7 * 1.56 + hair_sway * 0.2, hz - 11.0), 0.55, 0.18),
        # 왼관자놀이(+Y): 붉은 매듭 리본 + 핑크 & 코발트블루 구슬 방울 태슬!
        sph("red", (hx + 0.9, hr7 * 1.02, hz + 2.8), 0.92),
        ribbon("red", (hx + 1.1, hr7 * 1.06, hz + 2.4), (hx + 1.3, hr7 * 1.16, hz - 0.5), (hx + 1.1, hr7 * 1.22, hz - 3.2), 0.30, 0.18),
        ribbon("red", (hx + 0.5, hr7 * 1.08, hz + 2.4), (hx + 0.5, hr7 * 1.28, hz - 0.5), (hx + 0.3, hr7 * 1.34, hz - 3.2), 0.30, 0.18),
        sph("magenta", (hx + 1.1, hr7 * 1.18, hz - 2.0), 0.95),
        sph("sleeve_l", (hx + 0.4, hr7 * 1.32, hz - 2.2), 0.95),
    ]
    prims += ribbon_back_hair_5h(hx, hz, hair_sway, length=29.5, ramp="hair")

    face_part = "face_blink" if blink else "face_open"
    prims += [
        f"    gloss hair {f(hz + 3.6)} 1.2",
        f"    tint hair {f(hz - 4.0)} {f(hz - 27.0)} #b4c8fa 0.5",
        f"    tint sleeve_l {f(sh_z - 1.0)} {f(sh_z - 10.5)} #1c1a2e 0.7",
        f"    decal skin {face_part} {f(hx)} 0 {f(hz)} 128 84 -3",
        f"    cyl_decal coat coat_tex {f(lean - 2.0)} 0 {f(6.6 + b)} {f(waist_z - 1.2)} 2",
    ]
    return prims


# ══════════════════════════════════════════════════════════════════════════════
# 5종 통합 스펙 & 병렬 빌드
# ══════════════════════════════════════════════════════════════════════════════
SPECS = {
    "vec25d_case1": dict(
        pose=pose_case1_5h,
        render=dict(style="vn", ao="0.85", crease="0.55", ink="1.15", shadow="#24142848"),
        parts={"plaid_tex": (64, 64, make_case1_plaid_tex())},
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
        },
    ),
    "vec25d_case2": dict(
        pose=pose_case2_5h,
        face_size=(256, 160),
        render=dict(style="watercolor", ao="0.58", crease="0.55", ink="1.05", shadow="#7a70a836"),
        parts={"dress_tex": (64, 64, make_case2_dress_tex())},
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
        },
    ),
    "vec25d_case3": dict(
        pose=pose_case3_5h,
        render=dict(style="cel", ao="0.80", crease="0.50", ink="0.85", shadow="#201c2c42"),
        parts={"frill_tex": (64, 64, make_case3_frill_tex())},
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
    "vec25d_case4": dict(
        pose=pose_case4_5h,
        render=dict(style="pop", ao="0.95", crease="0.42", ink="1.55", shadow="#10081466"),
        parts={
            "skirt_tex": (64, 64, make_case4_skirt_tex()),
            "fishnet_tex": (64, 64, make_case4_fishnet_tex()),
        },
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
    "vec25d_case5": dict(
        pose=pose_case5_5h,
        render=dict(style="airy", ao="0.55", crease="0.72", ink="0.90", shadow="#7a78aa34"),
        parts={"skirt_tex": (64, 64, make_case5_skirt_tex())},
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
    "vec25d_case6": dict(
        pose=pose_case6_5h,
        face_size=(256, 160),
        render=dict(style="noir", ao="0.92", crease="0.42", ink="1.45", shadow="#0e061472"),
        parts={"brocade_tex": (64, 64, make_case6_brocade_tex())},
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
        },
    ),
    "vec25d_case7": dict(
        pose=pose_case7_5h,
        face_size=(256, 160),
        render=dict(style="gacha", ao="0.72", crease="0.50", ink="0.95", shadow="#4442783e"),
        parts={
            "coat_tex": (64, 64, make_case7_coat_tex()),
            "fishnet_r_tex": (64, 64, make_case7_fishnet_r_tex()),
            "fishnet_l_tex": (64, 64, make_case7_fishnet_l_tex()),
        },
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
        },
    ),
}


def build_one(name, smoke=False):
    spec = SPECS[name]
    pose_fn = spec["pose"]
    pool = [c for c in "ABCDEFGIJKLMNOPQRSTUVWXYabcdefghijkmnoqrstuvwxyz0123456789!$%&*+?@^;:<>[]{}()|_-,'\""]
    keys = iter(pool)
    rk = {r: "".join(next(keys) for _ in range(5)) for r in spec["ramps"]}

    pal = ["palette"]
    for r, k in rk.items():
        base, step, hue, at_idx = spec["ramps"][r]
        pal.append(f"    ramp {r} {k} from {base} at {at_idx} step {step} hue {hue}")
    pal += ["    Z #1a1220", "end"]

    if smoke:
        # 빠른 4방향(남·남서·남동·동) 스모크 프리뷰용
        idle = [pose_fn(bob=0.0, hair_sway=0.0, blink=False)]
        clips = [("Idle", 220, "loop", idle)]
        dirs = [6, 5, 7, 0]
    else:
        idle = [
            pose_fn(bob=0.0, hair_sway=0.0, blink=False),
            pose_fn(bob=-0.45, hair_sway=1.1, blink=False),
            pose_fn(bob=-0.25, hair_sway=-0.8, blink=True),
            pose_fn(bob=0.25, hair_sway=-1.1, blink=False),
        ]
        walk = [
            pose_fn(bob=0.0, lx=1.0, rx=-1.0, ll=0.3, rl=0.0, lean=1.0, hair_sway=1.9),
            pose_fn(bob=0.95, lx=0.45, rx=-0.35, ll=0.0, rl=2.0, lean=1.35, hair_sway=3.0),
            pose_fn(bob=0.45, lx=-0.25, rx=0.35, ll=0.0, rl=2.6, lean=1.25, hair_sway=2.2),
            pose_fn(bob=0.0, lx=-1.0, rx=1.0, ll=0.0, rl=0.3, lean=1.0, hair_sway=-1.9),
            pose_fn(bob=0.95, lx=-0.35, rx=0.45, ll=2.0, rl=0.0, lean=1.35, hair_sway=-3.0),
            pose_fn(bob=0.45, lx=0.35, rx=-0.25, ll=2.6, rl=0.0, lean=1.25, hair_sway=-2.2),
        ]
        clips = [("Idle", 220, "loop", idle), ("Walk", 110, "loop", walk)]
        dirs = list(range(8))

    fw, fh = spec.get("face_size", (128, 80))
    lines = [
        "canvas 1",
        f"cell {CELL[0]} {CELL[1]}",
        *pal,
        f"part face_open {fw} {fh}",
        "    vector",
        *make_vector_face(name, blink=False),
        "    end",
        "end",
        f"part face_blink {fw} {fh}",
        "    vector",
        *make_vector_face(name, blink=True),
        "    end",
        "end",
    ]
    for pname, (pw, ph, pcmds) in spec["parts"].items():
        lines += [f"part {pname} {pw} {ph}", "    vector", *pcmds, "    end", "end"]

    rcfg = spec["render"]
    for clip_name, ms, mode, poses in clips:
        tag = clip_name.lower()
        for k in dirs:
            yaw = 45 * k
            for fi, body in enumerate(poses):
                lines += [
                    f"frame {tag}_{k}_{fi}",
                    "    vector",
                    f"        glow {ORIGIN[0]} {ORIGIN[1] + 2} 32 11 {rcfg['shadow']}",
                    "    end",
                    f"    model {yaw} {PITCH} {ORIGIN[0]} {ORIGIN[1]} smooth 0.75 contour 2.6 scale {SCALE} blend material style {rcfg['style']} ao {rcfg['ao']} crease {rcfg['crease']} aa 3 ink {rcfg['ink']}",
                    *["    " + p for p in body],
                    "    end",
                    "end",
                ]

    if smoke:
        smoke_dir = ROOT / "preview"
        smoke_dir.mkdir(parents=True, exist_ok=True)
        cpath = smoke_dir / f"smoke_{name}.canvas"
        out_png = smoke_dir / f"smoke_{name}.png"
        cpath.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
        frames_arg = ",".join(f"idle_{k}_0" for k in dirs)
        subprocess.run([str(WC), "preview", str(cpath), "--frames", frames_arg, "--scale", "2", "-o", str(out_png)], check=True)
        return f"SMOKE {out_png}"

    lines += [
        "sheet",
        "    directions 8",
        "    tinted false",
        "    pixels_per_meter 64",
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
    return f"BUILT {cpath}"


def main():
    args = sys.argv[1:]
    smoke = "--smoke" in args
    targets = [a for a in args if a != "--smoke"] or list(SPECS.keys())
    with ThreadPoolExecutor(max_workers=5) as ex:
        for res in ex.map(lambda t: build_one(t, smoke=smoke), targets):
            print(res, flush=True)


if __name__ == "__main__":
    main()
