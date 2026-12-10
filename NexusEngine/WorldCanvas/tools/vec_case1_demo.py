"""WorldCanvas 네이티브 2D 벡터 드로잉 엔진(`vector` 블록) 시연:
Case 1 (플럼 헤어 아카데미 소녀) — 256×320 안티에일리어싱 벡터 애니메이션 스프라이트 (Idle 4f + Walk 6f, S & SE).

- 4×4(16표본) MSAA 베지어 곡선 + 선형/방사형 그라데이션 + 알파 블렌딩(반투명 앞머리·볼터치·나일론 타이즈 광택)
- 가변 굵기 캘리그라피 `stroke` (윙 속눈썹 · 쌍꺼풀 · 잔머리 · 교복 파이핑)
- `worldcanvas build` 및 `worldcanvas-view.exe` 로 바로 빌드·재생 가능!
"""
import math
import subprocess
from pathlib import Path

ROOT = Path(r"C:\ws_git\Nexus-Engine\NexusEngine\WorldCanvas")
OUT_DIR = ROOT / "sprites" / "models"
WC = ROOT / "target" / "release" / "worldcanvas.exe"

W, H = 256, 320


def n(v):
    return f"{v:.2f}"


def draw_vec_case1(view="s", bob=0.0, stride=0.0, sway=0.0, blink=False):
    """256×320 고해상도 2D 벡터 일러스트 치비(2.4등신, case1.jpg 공식 치비 & 전신 디테일 결합)."""
    cmds = []
    cx = 128.0
    sh = 0.0 if view == "s" else 8.5  # 3/4 사선(SE)일 때 얼굴·상체 시프트
    by = bob * 4.5
    sw = sway * 7.5

    def add(s):
        cmds.append("        " + s)

    # ── 1. 발밑 부드러운 접지 그림자 ─────────────────────────────────────────────
    add(f"glow {n(cx)} {n(286)} {n(46)} {n(13)} #18142255")

    # ── 2. 풍성하게 흩날리는 뒷머리 (부드러운 큐빅 베지어 + 플럼 그라데이션 + 깃털 끝!) ──
    bcx = cx - (6.0 if view == "se" else 0.0)
    hy = 104.0 + by
    # 뒤쪽 흩날리는 검정 머리띠 리본끈 2가닥
    add(
        f"path fill #2a2638 grad #161420 {n(cx-52)} {n(hy+24)} {n(cx-92)} {n(hy+110)} stroke #14111c 2.2 d "
        f"M {n(cx-44)} {n(hy+26)} Q {n(cx-70+sw*0.4)} {n(hy+68)} {n(cx-88+sw)} {n(hy+108)} "
        f"L {n(cx-80+sw)} {n(hy+114)} Q {n(cx-62+sw*0.4)} {n(hy+74)} {n(cx-38)} {n(hy+34)} Z"
    )
    add(
        f"path fill #2a2638 grad #161420 {n(cx+44)} {n(hy+24)} {n(cx+88)} {n(hy+110)} stroke #14111c 2.2 d "
        f"M {n(cx+44)} {n(hy+26)} Q {n(cx+70+sw*0.4)} {n(hy+68)} {n(cx+88+sw)} {n(hy+108)} "
        f"L {n(cx+80+sw)} {n(hy+114)} Q {n(cx+62+sw*0.4)} {n(hy+74)} {n(cx+38)} {n(hy+34)} Z"
    )
    # 리본 위 은은한 실크 하이라이트
    add(f"stroke #58527088 1.6 0.4 d M {n(cx-44)} {n(hy+32)} Q {n(cx-66+sw*0.4)} {n(hy+70)} {n(cx-82+sw*0.9)} {n(hy+104)}")
    add(f"stroke #58527088 1.6 0.4 d M {n(cx+44)} {n(hy+32)} Q {n(cx+66+sw*0.4)} {n(hy+70)} {n(cx+82+sw*0.9)} {n(hy+104)}")

    # 풍성한 플럼 뒷머리 메인 실루엣 (정수리 돔 아래에서 매끈하게 이어져 뾰족한 깃털 끝으로!)
    add(
        f"path fill #784866 grad #3c2038 {n(bcx)} {n(hy-20)} {n(bcx)} {n(hy+155)} stroke #2c162a 2.6 d "
        f"M {n(bcx-45)} {n(hy+8)} "
        f"C {n(bcx-64)} {n(hy+46)} {n(bcx-72+sw*0.3)} {n(hy+102)} {n(bcx-60+sw*0.8)} {n(hy+148)} "
        f"Q {n(bcx-44+sw*0.6)} {n(hy+135)} {n(bcx-34+sw*0.7)} {n(hy+154)} "
        f"Q {n(bcx-18+sw*0.5)} {n(hy+139)} {n(bcx+sw*0.6)} {n(hy+156)} "
        f"Q {n(bcx+18+sw*0.5)} {n(hy+139)} {n(bcx+34+sw*0.7)} {n(hy+154)} "
        f"Q {n(bcx+44+sw*0.6)} {n(hy+135)} {n(bcx+60+sw*0.8)} {n(hy+148)} "
        f"C {n(bcx+72+sw*0.3)} {n(hy+102)} {n(bcx+64)} {n(hy+46)} {n(bcx+45)} {n(hy+8)} "
        f"C {n(bcx+36)} {n(hy-38)} {n(bcx-36)} {n(hy-38)} {n(bcx-45)} {n(hy+8)} Z"
    )
    # 뒷머리 안쪽 부드러운 가닥 음영 & 날리는 잔머리
    add(f"stroke #44244099 3.0 0.6 d M {n(bcx-34)} {n(hy+60)} Q {n(bcx-38+sw*0.5)} {n(hy+108)} {n(bcx-36+sw*0.7)} {n(hy+146)}")
    add(f"stroke #44244099 3.0 0.6 d M {n(bcx+34)} {n(hy+60)} Q {n(bcx+38+sw*0.5)} {n(hy+108)} {n(bcx+36+sw*0.7)} {n(hy+146)}")
    add(f"stroke #8e5a78cc 2.0 0.4 d M {n(bcx+54)} {n(hy+50)} Q {n(bcx+76+sw*0.5)} {n(hy+74)} {n(bcx+84+sw)} {n(hy+98)}")
    add(f"stroke #8e5a78cc 1.8 0.4 d M {n(bcx-54)} {n(hy+58)} Q {n(bcx-74+sw*0.5)} {n(hy+82)} {n(bcx-80+sw)} {n(hy+104)}")

    # ── 3. 다리 (반투명 다크 브라운 나일론 타이즈 + 윤기 하이라이트 + 메리제인 로퍼) ──
    leg_l_dx = stride * 12.0
    leg_r_dx = -stride * 12.0
    leg_l_up = max(0.0, stride) * 8.0
    leg_r_up = max(0.0, -stride) * 8.0

    legs = [
        (cx - 14.0 + leg_r_dx * 0.45, 224.0 + by, cx - 13.0 + leg_r_dx, 276.0 - leg_r_up),
        (cx + 14.0 + leg_l_dx * 0.45, 224.0 + by, cx + 13.0 + leg_l_dx, 276.0 - leg_l_up),
    ]
    for lx0, ly0, lx1, ly1 in legs:
        # 타이즈 실루엣
        add(
            f"path fill #504048 grad #2c2228 {n(lx0-8)} {n(ly0)} {n(lx1+8)} {n(ly1)} stroke #241a20 2.4 d "
            f"M {n(lx0-10.5)} {n(ly0)} Q {n(lx0-9.5)} {n((ly0+ly1)*0.5)} {n(lx1-6.5)} {n(ly1)} "
            f"L {n(lx1+6.5)} {n(ly1)} Q {n(lx0+9.5)} {n((ly0+ly1)*0.5)} {n(lx0+10.5)} {n(ly0)} Z"
        )
        # 반투명 나일론 타이즈 앞쪽 광택(피부 비침 느낌!)
        add(f"stroke #846a7266 4.4 2.0 d M {n(lx0-2.5)} {n(ly0+8)} Q {n((lx0+lx1)*0.5-2.0)} {n((ly0+ly1)*0.5)} {n(lx1-1.5)} {n(ly1-8)}")
        # 광택 브라운 메리제인 로퍼 + 스트랩 + 하이라이트
        fx = lx1 + (4.0 if view == "se" else 0.0)
        add(f"ellipse {n(fx)} {n(ly1+5)} 10.5 6.8 0 fill #664c4e grad #38262a {n(fx)} {n(ly1-2)} {n(fx)} {n(ly1+12)} stroke #22161a 2.2")
        add(f"stroke #2c1e22 2.4 2.2 d M {n(fx-7.5)} {n(ly1+2)} Q {n(fx)} {n(ly1+5.5)} {n(fx+7.5)} {n(ly1+2)}")
        add(f"ellipse {n(fx-3.2)} {n(ly1+5.2)} 3.2 1.6 -14 fill #a4868888")

    # ── 4. 아카데미 체크 플리츠 미니스커트 + 스캘럽 검정 레이스 밑단! ────────────────
    sy = 204.0 + by
    sk_sw = sw * 0.35
    # 검정 레이스 프릴 밑단 (스커트 바로 아래로 뾰족뾰족 보임)
    for i in range(-5, 6):
        rx_l = cx + i * 7.8 + sk_sw
        ry_l = sy + 32.5 - abs(i) * 0.45
        add(f"ellipse {n(rx_l)} {n(ry_l)} 5.2 4.2 0 fill #242230 stroke #14121c 1.6")
    # 플리츠 체크 스커트 본체
    add(
        f"path fill #444962 grad #282c3e {n(cx)} {n(sy)} {n(cx)} {n(sy+34)} stroke #1c1e2c 2.6 d "
        f"M {n(cx-26)} {n(sy)} L {n(cx+26)} {n(sy)} "
        f"Q {n(cx+38+sk_sw)} {n(sy+18)} {n(cx+44+sk_sw)} {n(sy+30)} "
        f"Q {n(cx+sk_sw)} {n(sy+36)} {n(cx-44+sk_sw)} {n(sy+30)} "
        f"Q {n(cx-38+sk_sw)} {n(sy+18)} {n(cx-26)} {n(sy)} Z"
    )
    # 체크무늬 가로·세로 반투명 띠 + 플리츠 그림자선!
    add(f"stroke #64728c68 3.2 3.2 d M {n(cx-36+sk_sw*0.5)} {n(sy+14)} Q {n(cx+sk_sw*0.5)} {n(sy+18)} {n(cx+36+sk_sw*0.5)} {n(sy+14)}")
    add(f"stroke #64728c68 3.2 3.2 d M {n(cx-41+sk_sw*0.8)} {n(sy+24)} Q {n(cx+sk_sw*0.8)} {n(sy+28)} {n(cx+41+sk_sw*0.8)} {n(sy+24)}")
    add(f"stroke #dce2f448 1.1 1.1 d M {n(cx-38+sk_sw*0.6)} {n(sy+19)} Q {n(cx+sk_sw*0.6)} {n(sy+23)} {n(cx+38+sk_sw*0.6)} {n(sy+19)}")
    for px_off in (-24, -14, -4, 6, 16, 26):
        add(f"stroke #1c2030aa 2.0 1.4 d M {n(cx+px_off*0.7)} {n(sy+1)} L {n(cx+px_off*1.32+sk_sw)} {n(sy+31)}")
        add(f"stroke #68769044 1.6 1.2 d M {n(cx+px_off*0.7+3)} {n(sy+2)} L {n(cx+px_off*1.32+4+sk_sw)} {n(sy+30)}")

    # ── 5. 네이비 아카데미 블레이저 + 흰 파이핑 + 흰 칼라 + 선홍색 큰 나비 리본! ────────
    ty = 160.0 + by
    # 왼팔 (화면 오른쪽, 걸을 때 자연스럽게 스윙)
    arm_r_sw = -stride * 9.0
    add(
        f"path fill #464b64 grad #2d3146 {n(cx+22)} {n(ty+6)} {n(cx+38)} {n(ty+44)} stroke #1c1e2c 2.4 d "
        f"M {n(cx+18)} {n(ty+6)} Q {n(cx+33)} {n(ty+22)} {n(cx+37+arm_r_sw)} {n(ty+42)} "
        f"L {n(cx+27+arm_r_sw)} {n(ty+44)} Q {n(cx+23)} {n(ty+26)} {n(cx+13)} {n(ty+16)} Z"
    )
    add(f"stroke #f4f2fa 2.2 2.2 d M {n(cx+27+arm_r_sw)} {n(ty+42)} L {n(cx+36+arm_r_sw)} {n(ty+40)}")
    add(f"ellipse {n(cx+33+arm_r_sw)} {n(ty+47)} 5.6 5.2 0 fill #fde4d0 stroke #945c60 1.8")

    # 블레이저 몸통 (허리 아래 V트임 + 화이트 파이핑!)
    add(
        f"path fill #484d68 grad #2c3044 {n(cx-20)} {n(ty)} {n(cx+24)} {n(ty+50)} stroke #1c1e2c 2.6 d "
        f"M {n(cx-22)} {n(ty+2)} L {n(cx+22)} {n(ty+2)} "
        f"Q {n(cx+24)} {n(ty+26)} {n(cx+29)} {n(ty+46)} "
        f"L {n(cx+9+sh*0.3)} {n(ty+52)} L {n(cx+sh*0.3)} {n(ty+42)} L {n(cx-9+sh*0.3)} {n(ty+52)} "
        f"L {n(cx-29)} {n(ty+46)} Q {n(cx-24)} {n(ty+26)} {n(cx-22)} {n(ty+2)} Z"
    )
    # 화이트 파이핑 (깔끔한 더블 라인 + 엣지 트림)
    add(f"stroke #f4f2fa 2.0 2.0 d M {n(cx-28)} {n(ty+45)} L {n(cx-9+sh*0.3)} {n(ty+51)} L {n(cx+sh*0.3)} {n(ty+41)} L {n(cx+9+sh*0.3)} {n(ty+51)} L {n(cx+28)} {n(ty+45)}")
    add(f"stroke #f4f2fa 1.8 1.8 d M {n(cx+sh*0.35)} {n(ty+18)} L {n(cx+sh*0.3)} {n(ty+41)}")
    # 금빛 단추 2쌍
    for dy_b in (26, 36):
        add(f"ellipse {n(cx-7+sh*0.3)} {n(ty+dy_b)} 1.8 1.8 0 fill #ecd89a")
        add(f"ellipse {n(cx+7+sh*0.3)} {n(ty+dy_b)} 1.8 1.8 0 fill #ecd89a")
    # 흰 셔츠 칼라 + 목
    add(f"path fill #fde2cc stroke #945c60 1.8 d M {n(cx-7+sh*0.3)} {n(ty-8)} L {n(cx+7+sh*0.3)} {n(ty-8)} L {n(cx+8+sh*0.3)} {n(ty+6)} L {n(cx-8+sh*0.3)} {n(ty+6)} Z")
    add(f"glow {n(cx+sh*0.3)} {n(ty-2)} 8.5 4.5 #c6887888")
    add(
        f"path fill #ffffff grad #e0deec {n(cx)} {n(ty)} {n(cx)} {n(ty+18)} stroke #50546e 2.0 d "
        f"M {n(cx-19+sh*0.3)} {n(ty+2)} L {n(cx-7+sh*0.3)} {n(ty+1)} L {n(cx+sh*0.3)} {n(ty+17)} L {n(cx+7+sh*0.3)} {n(ty+1)} L {n(cx+19+sh*0.3)} {n(ty+2)} "
        f"L {n(cx+13+sh*0.3)} {n(ty+14)} L {n(cx+sh*0.3)} {n(ty+19)} L {n(cx-13+sh*0.3)} {n(ty+14)} Z"
    )
    # 크림슨-마젠타 큰 나비 리본 (좌우 그라데이션 날개 + 매듭 + 2가닥 곡선 리본끈!)
    rcx = cx + sh * 0.45
    rcy = ty + 17.5
    add(
        f"path fill #ee5480 grad #b82250 {n(rcx-4)} {n(rcy)} {n(rcx-12)} {n(rcy+20)} stroke #7e1638 1.8 d "
        f"M {n(rcx-2)} {n(rcy+2)} Q {n(rcx-10)} {n(rcy+12)} {n(rcx-13)} {n(rcy+23)} L {n(rcx-6)} {n(rcy+21)} Q {n(rcx-3)} {n(rcy+12)} {n(rcx+1)} {n(rcy+3)} Z"
    )
    add(
        f"path fill #ee5480 grad #b82250 {n(rcx+4)} {n(rcy)} {n(rcx+12)} {n(rcy+20)} stroke #7e1638 1.8 d "
        f"M {n(rcx+2)} {n(rcy+2)} Q {n(rcx+10)} {n(rcy+12)} {n(rcx+13)} {n(rcy+23)} L {n(rcx+6)} {n(rcy+21)} Q {n(rcx+3)} {n(rcy+12)} {n(rcx-1)} {n(rcy+3)} Z"
    )
    add(
        f"path fill #f66a94 grad #c42856 {n(rcx-16)} {n(rcy-8)} {n(rcx-2)} {n(rcy+8)} stroke #7e1638 2.0 d "
        f"M {n(rcx-2)} {n(rcy)} C {n(rcx-10)} {n(rcy-11)} {n(rcx-22)} {n(rcy-9)} {n(rcx-21)} {n(rcy+1)} "
        f"C {n(rcx-20)} {n(rcy+10)} {n(rcx-9)} {n(rcy+9)} {n(rcx-2)} {n(rcy+2)} Z"
    )
    add(
        f"path fill #f66a94 grad #c42856 {n(rcx+2)} {n(rcy-8)} {n(rcx+16)} {n(rcy+8)} stroke #7e1638 2.0 d "
        f"M {n(rcx+2)} {n(rcy)} C {n(rcx+10)} {n(rcy-11)} {n(rcx+22)} {n(rcy-9)} {n(rcx+21)} {n(rcy+1)} "
        f"C {n(rcx+20)} {n(rcy+10)} {n(rcx+9)} {n(rcy+9)} {n(rcx+2)} {n(rcy+2)} Z"
    )
    add(f"ellipse {n(rcx)} {n(rcy+1)} 4.6 4.0 0 fill #e84474 stroke #7e1638 1.8")

    # 오른팔 + 품에 안은 갈색 양장본 하드커버 책 (크림색 책장 + 금장 등!)
    bk_x = cx - 26.0 + sh * 0.65
    bk_y = ty + 24.0 + stride * 2.5
    add(
        f"path fill #464b64 grad #2d3146 {n(cx-26)} {n(ty+6)} {n(cx-34)} {n(ty+38)} stroke #1c1e2c 2.4 d "
        f"M {n(cx-19)} {n(ty+6)} Q {n(cx-35)} {n(ty+20)} {n(bk_x+4)} {n(bk_y+12)} "
        f"L {n(bk_x+8)} {n(bk_y+4)} Q {n(cx-23)} {n(ty+18)} {n(cx-15)} {n(ty+16)} Z"
    )
    add(
        f"path fill #9c6c4e grad #5e3a28 {n(bk_x-10)} {n(bk_y-16)} {n(bk_x+10)} {n(bk_y+16)} stroke #3c2218 2.2 d "
        f"M {n(bk_x-11)} {n(bk_y-15)} L {n(bk_x+5)} {n(bk_y-18)} L {n(bk_x+9)} {n(bk_y+13)} L {n(bk_x-7)} {n(bk_y+16)} Z"
    )
    add(f"path fill #f4e8ce stroke #8a6c4c 1.2 d M {n(bk_x+4)} {n(bk_y-16)} L {n(bk_x+8)} {n(bk_y-15)} L {n(bk_x+11)} {n(bk_y+12)} L {n(bk_x+7)} {n(bk_y+13)} Z")
    add(f"stroke #e4c268 1.8 1.8 d M {n(bk_x-9)} {n(bk_y-6)} L {n(bk_x-5)} {n(bk_y-7)}")
    add(f"stroke #e4c268 1.8 1.8 d M {n(bk_x-7)} {n(bk_y+5)} L {n(bk_x-3)} {n(bk_y+4)}")
    add(f"ellipse {n(bk_x+5)} {n(bk_y+6)} 5.6 5.0 0 fill #fde4d0 stroke #945c60 1.8")

    # ── 6. 뽀얗고 우아한 애니 얼굴 (매끈한 곡선 턱 + 볼터치 + 초고화질 벡터 자수정 눈!) ──
    fcx = cx + sh * 0.75
    fcy = hy + 18.0
    # 귀
    add(f"ellipse {n(fcx-44)} {n(fcy+4)} 6.5 8.5 -10 fill #fde0ca stroke #9c6268 2.0")
    add(f"ellipse {n(fcx+44)} {n(fcy+4)} 6.5 8.5 10 fill #fde0ca stroke #9c6268 2.0")
    # 매끈한 애니 두상·뺨·턱 (위에서 아래로 은은한 피치 그라데이션 + 웜브라운 색선!)
    add(
        f"path fill #fff2e6 grad #f9d8c2 {n(fcx)} {n(fcy-36)} {n(fcx)} {n(fcy+42)} stroke #965c62 2.4 d "
        f"M {n(fcx-44)} {n(fcy-10)} "
        f"C {n(fcx-45)} {n(fcy-44)} {n(fcx+45)} {n(fcy-44)} {n(fcx+44)} {n(fcy-10)} "
        f"C {n(fcx+43)} {n(fcy+18)} {n(fcx+27)} {n(fcy+36)} {n(fcx+4)} {n(fcy+40.5)} "
        f"Q {n(fcx)} {n(fcy+41.5)} {n(fcx-4)} {n(fcy+40.5)} "
        f"C {n(fcx-27)} {n(fcy+36)} {n(fcx-43)} {n(fcy+18)} {n(fcx-44)} {n(fcy-10)} Z"
    )
    # 부드러운 가우시안 핑크 볼터치 (glow!)
    add(f"glow {n(fcx-26)} {n(fcy+22)} 13.5 6.8 #ff8aa070")
    add(f"glow {n(fcx+26)} {n(fcy+22)} 13.5 6.8 #ff8aa070")
    add(f"stroke #f4869c99 1.3 0.7 d M {n(fcx-29)} {n(fcy+20)} L {n(fcx-27)} {n(fcy+23)}")
    add(f"stroke #f4869c99 1.3 0.7 d M {n(fcx-25)} {n(fcy+20)} L {n(fcx-23)} {n(fcy+23)}")
    add(f"stroke #f4869c99 1.3 0.7 d M {n(fcx+23)} {n(fcy+20)} L {n(fcx+25)} {n(fcy+23)}")
    add(f"stroke #f4869c99 1.3 0.7 d M {n(fcx+27)} {n(fcy+20)} L {n(fcx+29)} {n(fcy+23)}")

    # 초고화질 벡터 서브컬처 자수정 눈!
    if view == "s":
        eyes = [(fcx - 19.5, fcy + 6.5, -1, 1.0), (fcx + 19.5, fcy + 6.5, 1, 1.0)]
    else:
        eyes = [(fcx - 15.0, fcy + 6.5, -1, 1.0), (fcx + 21.5, fcy + 6.5, 1, 0.80)]
    for ex, ey, side, sx in eyes:
        if blink:
            add(f"stroke #341e3c 3.2 1.6 d M {n(ex-12*sx)} {n(ey+2)} Q {n(ex)} {n(ey-6)} {n(ex+12*sx)} {n(ey+2)}")
            add(f"stroke #9c626888 1.2 0.5 d M {n(ex-9*sx)} {n(ey-7)} Q {n(ex)} {n(ey-11)} {n(ex+9*sx)} {n(ey-7)}")
        else:
            # 1) 깨끗한 흰자 + 위쪽 눈꺼풀 그림자
            add(f"ellipse {n(ex)} {n(ey+1)} {n(12.2*sx)} 11.4 0 fill #ffffff grad #e6deee {n(ex)} {n(ey-11)} {n(ex)} {n(ey-1)}")
            # 2) 크고 영롱한 자수정 그라데이션 홍채
            ix = ex + (1.2 if side == -1 else -1.2)
            add(f"ellipse {n(ix)} {n(ey+1.2)} {n(8.8*sx)} 10.6 0 fill #382468 grad #9c7ce4 {n(ix)} {n(ey-8)} {n(ix)} {n(ey+11)} stroke #2c1a48 1.4")
            # 3) 하단 발광 라벤더 초승달 글로우!
            add(f"glow {n(ix)} {n(ey+6.8)} {n(6.8*sx)} 4.4 #e6dcffee")
            # 4) 깊은 중앙 동공 + 홍채 상단 그림자
            add(f"ellipse {n(ix)} {n(ey+0.5)} {n(3.8*sx)} 4.8 0 fill #241438")
            add(f"ellipse {n(ix)} {n(ey-4.5)} {n(7.8*sx)} 4.0 0 fill #2c1a4c66")
            # 5) 캘리그라피 아치형 윗속눈썹 + 바깥 윙 + 아래 속눈썹 + 쌍꺼풀선!
            add(f"stroke #2a1834 4.2 2.2 d M {n(ex-13.2*sx)} {n(ey-3.5)} Q {n(ex)} {n(ey-14.2)} {n(ex+13.2*sx)} {n(ey-3.5)}")
            add(f"stroke #2a1834 2.4 0.6 d M {n(ex+side*11.5*sx)} {n(ey-4.8)} Q {n(ex+side*14.5*sx)} {n(ey-6.5)} {n(ex+side*16.2*sx)} {n(ey-8.8)}")
            add(f"stroke #64446899 1.5 0.6 d M {n(ex-7.5*sx)} {n(ey+11.2)} Q {n(ex)} {n(ey+13.0)} {n(ex+7.5*sx)} {n(ey+11.2)}")
            add(f"stroke #9c626899 1.3 0.5 d M {n(ex-9.5*sx)} {n(ey-12.5)} Q {n(ex)} {n(ey-16.5)} {n(ex+9.5*sx)} {n(ey-12.5)}")
            # 6) 영롱한 듀얼 백색 캐치라이트 (메인 틸트 타원 + 우하단 작은 별빛!)
            add(f"ellipse {n(ix-4.0*sx)} {n(ey-4.2)} {n(3.1*sx)} 2.5 -22 fill #ffffff")
            add(f"ellipse {n(ix+3.6*sx)} {n(ey+4.4)} {n(1.5*sx)} 1.5 0 fill #ffffffdd")
            add(f"ellipse {n(ix+4.5*sx)} {n(ey-2.5)} {n(1.1*sx)} 1.1 0 fill #ffffff99")

    # 섬세한 코 점 + 사랑스러운 작은 미소
    mx = fcx + (2.5 if view == "se" else 0.0)
    add(f"ellipse {n(mx)} {n(fcy+17.5)} 1.0 1.2 0 fill #c8867c99")
    add(f"stroke #a65c64 2.0 1.4 d M {n(mx-4.5)} {n(fcy+26.5)} Q {n(mx)} {n(fcy+29.5)} {n(mx+4.5)} {n(fcy+26.5)}")

    # ── 7. 실크 플럼 헤어 (정수리 + 시스루 반투명 앞머리 + 이중 엔젤링 + 양옆 긴 옆머리!) ──
    # 이마 위 부드러운 앞머리 캐스트 섀도우 (얼굴 위 투명 그림자!)
    add(f"glow {n(fcx)} {n(fcy-10)} 38 12 #8e566238")
    # 두상 윗머리 볼륨
    add(
        f"path fill #965e7e grad #5c3450 {n(cx)} {n(hy-38)} {n(cx)} {n(hy+24)} stroke #32182e 2.6 d "
        f"M {n(cx-52)} {n(hy+16)} "
        f"C {n(cx-56)} {n(hy-48)} {n(cx+56)} {n(hy-48)} {n(cx+52)} {n(hy+16)} "
        f"Q {n(cx)} {n(hy-6)} {n(cx-52)} {n(hy+16)} Z"
    )
    # 뾰족뾰족 7가닥 시스루 애니 앞머리 (위쪽 이음선 없이 정수리에서 매끈하게 흘러내림 + 끝쪽만 섬세한 색선!)
    bang_defs = [
        (-36, -40, 21, 13), (-23, -26, 16, 11), (-11, -12, 20, 12),
        (0, 1, 22, 12), (12, 13, 20, 12), (24, 26, 16, 11), (36, 40, 21, 13),
    ]
    for x0, x1, tip_y, wid in bang_defs:
        bx0, bx1 = fcx + x0, fcx + x1
        add(
            f"path fill #925a7a grad #764464da {n(bx0)} {n(hy-16)} {n(bx1)} {n(hy+tip_y)} d "
            f"M {n(bx0-wid*0.68)} {n(hy-18)} Q {n((bx0+bx1)*0.5-wid*0.42)} {n(hy+3)} {n(bx1)} {n(hy+tip_y)} "
            f"Q {n((bx0+bx1)*0.5+wid*0.42)} {n(hy+3)} {n(bx0+wid*0.68)} {n(hy-18)} Z"
        )
        # 앞머리 끝부분만 뾰족하게 살리는 가변 굵기 색선 스트로크!
        add(f"stroke #3a1e36bb 0.6 1.5 d M {n(bx0-wid*0.42)} {n(hy-1)} Q {n((bx0+bx1)*0.5-wid*0.32)} {n(hy+9)} {n(bx1)} {n(hy+tip_y)}")
        add(f"stroke #3a1e36bb 0.6 1.5 d M {n(bx0+wid*0.42)} {n(hy-1)} Q {n((bx0+bx1)*0.5+wid*0.32)} {n(hy+9)} {n(bx1)} {n(hy+tip_y)}")
    # ★ 시그니처 글로시 이중 엔젤링 하이라이트! (곡선 벡터 광택 띠!)
    add(f"stroke #dda8c8cc 5.2 2.2 d M {n(fcx-32)} {n(hy-6)} Q {n(fcx-16)} {n(hy-14)} {n(fcx-4)} {n(hy-11)}")
    add(f"stroke #dda8c8cc 5.2 2.2 d M {n(fcx+6)} {n(hy-11)} Q {n(fcx+18)} {n(hy-14)} {n(fcx+32)} {n(hy-6)}")
    add(f"stroke #f4d4e6bb 2.4 0.8 d M {n(fcx-26)} {n(hy-8)} Q {n(fcx-14)} {n(hy-13)} {n(fcx-7)} {n(hy-11)}")
    add(f"stroke #f4d4e6bb 2.4 0.8 d M {n(fcx+9)} {n(hy-11)} Q {n(fcx+19)} {n(hy-13)} {n(fcx+27)} {n(hy-8)}")

    # 양볼을 감싸고 어깨 앞으로 길게 흐르는 뾰족 사이드 헤어
    for s in (-1, 1):
        sx0 = cx + s * 46.0
        add(
            f"path fill #905878 grad #5a324e {n(sx0)} {n(hy)} {n(sx0)} {n(hy+124)} stroke #32182e 2.4 d "
            f"M {n(sx0-s*6)} {n(hy-6)} "
            f"C {n(sx0+s*14)} {n(hy+34)} {n(sx0+s*12+sw*0.3)} {n(hy+84)} {n(sx0-s*6+sw*0.6)} {n(hy+126)} "
            f"C {n(sx0-s*2+sw*0.3)} {n(hy+86)} {n(sx0-s*8)} {n(hy+42)} {n(sx0-s*12)} {n(hy+4)} Z"
        )
        add(f"stroke #cfa0bc88 2.2 0.5 d M {n(sx0+s*2)} {n(hy+14)} Q {n(sx0+s*6)} {n(hy+48)} {n(sx0+s*2+sw*0.3)} {n(hy+82)}")

    # ── 8. 검정 프릴 레이스 머리띠 (스캘럽 프릴 + 곡선 아치 + 양옆 작은 나비 리본!) ──
    for deg in range(-74, 76, 10):
        rad = math.radians(deg)
        px_h = cx + 52.5 * math.sin(rad)
        py_h = hy + 6.0 - 47.5 * math.cos(rad)
        add(f"ellipse {n(px_h)} {n(py_h)} 5.6 5.0 {n(deg)} fill #2a2638 stroke #14121c 1.6")
        add(f"ellipse {n(px_h)} {n(py_h-1.2)} 2.4 1.6 {n(deg)} fill #524c6866")
    # 머리띠 본체 띠
    add(f"stroke #1c1a26 7.5 7.5 d M {n(cx-49)} {n(hy-6)} Q {n(cx)} {n(hy-56)} {n(cx+49)} {n(hy-6)}")
    add(f"stroke #46425a88 2.2 1.8 d M {n(cx-44)} {n(hy-11)} Q {n(cx)} {n(hy-53)} {n(cx+44)} {n(hy-11)}")
    # 양옆 작은 검정 나비 리본
    for s in (-1, 1):
        bx_r = cx + s * 49.0
        by_r = hy + 18.0
        add(f"ellipse {n(bx_r+s*4)} {n(by_r-4)} 6.5 4.2 {n(s*25)} fill #282436 stroke #14121c 1.8")
        add(f"ellipse {n(bx_r+s*4)} {n(by_r+4)} 6.0 4.0 {n(-s*25)} fill #282436 stroke #14121c 1.8")
        add(f"ellipse {n(bx_r)} {n(by_r)} 3.6 3.6 0 fill #3a344c stroke #14121c 1.6")

    return cmds


def main():
    idle_params = [
        dict(bob=0.0, stride=0.0, sway=0.0, blink=False),
        dict(bob=-0.55, stride=0.0, sway=0.55, blink=False),
        dict(bob=-0.25, stride=0.0, sway=-0.45, blink=True),
        dict(bob=0.35, stride=0.0, sway=-0.65, blink=False),
    ]
    walk_params = [
        dict(bob=0.0, stride=1.0, sway=0.8),
        dict(bob=-0.85, stride=0.45, sway=1.2),
        dict(bob=-0.35, stride=-0.25, sway=0.7),
        dict(bob=0.0, stride=-1.0, sway=-0.8),
        dict(bob=-0.85, stride=-0.45, sway=-1.2),
        dict(bob=-0.35, stride=0.25, sway=-0.7),
    ]

    lines = [
        "canvas 1",
        f"cell {W} {H}",
        "palette",
        "    Z #14101c",
        "end",
    ]

    for vtag in ("s", "se"):
        for i, p in enumerate(idle_params):
            lines += [f"frame idle_{vtag}_{i}", "    vector", *draw_vec_case1(view=vtag, **p), "    end", "end"]
        for i, p in enumerate(walk_params):
            lines += [f"frame walk_{vtag}_{i}", "    vector", *draw_vec_case1(view=vtag, **p), "    end", "end"]
    # SW = SE 좌우 반전! (FlipH 가 RGBA 레이어도 자동 반전!)
    for i in range(len(idle_params)):
        lines += [f"frame idle_sw_{i} = idle_se_{i}", "    flip_h", "end"]
    for i in range(len(walk_params)):
        lines += [f"frame walk_sw_{i} = walk_se_{i}", "    flip_h", "end"]

    # 시트 (3방향 S / SE / SW × Idle 4f + Walk 6f → worldcanvas-view 에서 바로 재생!)
    lines += [
        "sheet",
        "    directions 4",
        "    tinted false",
        "    pixels_per_meter 128",
        "    clip Idle 220 loop",
        "        row idle_se_0 idle_se_1 idle_se_2 idle_se_3",
        "        row idle_s_0 idle_s_1 idle_s_2 idle_s_3",
        "        row idle_sw_0 idle_sw_1 idle_sw_2 idle_sw_3",
        "        row idle_s_0 idle_s_1 idle_s_2 idle_s_3",
        "    end",
        "    clip Walk 110 loop",
        "        row walk_se_0 walk_se_1 walk_se_2 walk_se_3 walk_se_4 walk_se_5",
        "        row walk_s_0 walk_s_1 walk_s_2 walk_s_3 walk_s_4 walk_s_5",
        "        row walk_sw_0 walk_sw_1 walk_sw_2 walk_sw_3 walk_sw_4 walk_sw_5",
        "        row walk_s_0 walk_s_1 walk_s_2 walk_s_3 walk_s_4 walk_s_5",
        "    end",
        "end",
        "output",
        "    image vec_case1.png",
        "    sheet vec_case1.sheet.ron",
        "end",
    ]

    OUT_DIR.mkdir(parents=True, exist_ok=True)
    cpath = OUT_DIR / "vec_case1.canvas"
    cpath.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    subprocess.run([str(WC), "build", str(cpath)], check=True)
    print("BUILT VECTOR SHEET", cpath)


if __name__ == "__main__":
    main()
