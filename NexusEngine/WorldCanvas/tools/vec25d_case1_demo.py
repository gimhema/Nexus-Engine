"""WorldCanvas '벡터 + 2.5D' 하이브리드 시연:
Case 1 (플럼 헤어 아카데미 소녀) — 224×264 HD 안티에일리어싱 8방향 Idle(4f) + Walk(6f) 애니메이션 시트!

- `vector` 로 그린 초고화질 160×96 벡터 얼굴(그라데이션 보라 눈·윙 속눈썹·가우시안 볼터치·입)을 3D 구면에 바이리니어 투영(`decal`)
- `vector` 로 그린 64×64 벡터 체크무늬+검정 레이스 스커트 패턴을 3D 치마에 360° 원통 매핑(`cyl_decal`)
- `model ... aa 3 ink 1.6 blend material style anime ao 0.9 crease 0.9` 로 적응형 9× MSAA 32비트 RGBA 렌더링 + 부드러운 컬러 벡터 잉크선!
- `vector` 바닥 소프트 그림자(`glow`)와 자연스럽게 합성!
- 8방향(S/SE/E/NE/N/NW/W/SW) 전부 자동 회전, `worldcanvas-view.exe` 에서 바로 재생 가능!
"""
import math
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from iso_case1_hq import pose_case1_hq

ROOT = Path(r"C:\ws_git\Nexus-Engine\NexusEngine\WorldCanvas")
OUT_DIR = ROOT / "sprites" / "models"
WC = ROOT / "target" / "release" / "worldcanvas.exe"

CELL = (224, 264)
ORIGIN = (112, 230)
PITCH = 30
SCALE = 2.8


def n(v):
    return f"{v:.2f}"


def make_vector_face_part(blink=False):
    """160×96 초고화질 2D 벡터 얼굴 텍스처 (3D 구면에 바이리니어 알파 합성!)."""
    cmds = []

    def add(s):
        cmds.append("        " + s)

    # 좌우 눈 중심: x=42 (캐릭 오른눈=화면 왼쪽), x=118 (캐릭 왼눈=화면 오른쪽), y=44
    for side, cx in ((-1, 42.0), (1, 118.0)):
        ey = 44.0
        if blink:
            add(f"stroke #2c1836 5.2 2.4 d M {n(cx-22)} {n(ey+4)} Q {n(cx)} {n(ey-10)} {n(cx+22)} {n(ey+4)}")
            add(f"stroke #9c606899 2.0 0.8 d M {n(cx-16)} {n(ey-12)} Q {n(cx)} {n(ey-19)} {n(cx+16)} {n(ey-12)}")
        else:
            # 1) 깨끗한 흰자 + 위쪽 눈꺼풀 은은한 그림자
            add(f"ellipse {n(cx)} {n(ey+1)} 23.0 21.0 0 fill #ffffff grad #e6deee {n(cx)} {n(ey-20)} {n(cx)} {n(ey-2)}")
            # 2) 크고 영롱한 자수정 그라데이션 홍채 (안쪽으로 살짝 모이게)
            ix = cx + (2.5 if side == -1 else -2.5)
            add(f"ellipse {n(ix)} {n(ey+1.5)} 17.2 19.8 0 fill #362266 grad #9c7ae6 {n(ix)} {n(ey-16)} {n(ix)} {n(ey+20)} stroke #2a1844 2.4")
            # 3) 하단 발광 라벤더 초승달 글로우
            add(f"glow {n(ix)} {n(ey+12.5)} 13.0 8.5 #e6dcffee")
            # 4) 깊은 중앙 동공 + 상단 그림자
            add(f"ellipse {n(ix)} {n(ey+0.5)} 7.2 9.0 0 fill #221236")
            add(f"ellipse {n(ix)} {n(ey-8.5)} 15.0 7.5 0 fill #2a184a66")
            # 5) 캘리그라피 아치형 윗속눈썹 + 바깥 윙 + 아래 속눈썹 + 쌍꺼풀선!
            add(f"stroke #281632 7.2 3.8 d M {n(cx-24.5)} {n(ey-6.5)} Q {n(cx)} {n(ey-26.0)} {n(cx+24.5)} {n(ey-6.5)}")
            add(f"stroke #281632 4.4 1.0 d M {n(cx+side*21.0)} {n(ey-9.0)} Q {n(cx+side*26.5)} {n(ey-12.5)} {n(cx+side*29.5)} {n(ey-16.5)}")
            add(f"stroke #60426a99 2.6 1.0 d M {n(cx-13.5)} {n(ey+20.5)} Q {n(cx)} {n(ey+23.8)} {n(cx+13.5)} {n(ey+20.5)}")
            add(f"stroke #9c606899 2.2 0.8 d M {n(cx-17.0)} {n(ey-23.0)} Q {n(cx)} {n(ey-30.0)} {n(cx+17.0)} {n(ey-23.0)}")
            # 6) 영롱한 멀티 캐치라이트
            add(f"ellipse {n(ix-7.2)} {n(ey-7.5)} 5.8 4.6 -22 fill #ffffff")
            add(f"ellipse {n(ix+6.8)} {n(ey+8.0)} 2.8 2.8 0 fill #ffffffdd")
            add(f"ellipse {n(ix+8.0)} {n(ey-4.5)} 2.0 2.0 0 fill #ffffff99")

        # 가우시안 핑크 볼터치 + 귀여운 사선 홍조
        bx = cx + side * 8.0
        add(f"glow {n(bx)} 71.0 20.0 10.0 #ff869e74")
        add(f"stroke #f4809899 2.0 1.0 d M {n(bx-5)} 68 L {n(bx-2)} 73")
        add(f"stroke #f4809899 2.0 1.0 d M {n(bx+2)} 68 L {n(bx+5)} 73")

    # 사랑스러운 작은 미소 + 입술 아래 은은한 혈색
    add("glow 80 79 8.0 4.5 #ff96a444")
    add("stroke #9e545e 3.2 2.2 d M 73 77 Q 80 82.5 87 77")
    return cmds


def make_vector_plaid_part():
    """64×64 초고화질 2D 벡터 체크 스커트 + 스캘럽 검정 레이스 밑단 텍스처 (3D 360° 래핑!)."""
    cmds = []

    def add(s):
        cmds.append("        " + s)

    # 세로·가로 짙은 네이비 플리츠 및 체크 밴드 (반투명 알파라 3D 음영과 자연스럽게 어우러짐!)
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
    # 하단 스캘럽 검정 레이스 프릴!
    add("path fill #1e1c28ee d M 0 53 L 64 53 L 64 64 L 0 64 Z")
    for x in range(4, 64, 8):
        add(f"ellipse {x} 57 3.8 4.2 0 fill #322e42 stroke #12101a 1.4")
        add(f"ellipse {x} 56 1.4 1.4 0 fill #58526e88")
    return cmds


def main():
    ramps = {
        "skin": ("#fde2cc", 0.048, 6, 0),
        "hair": ("#804e6a", 0.105, 9, 1),
        "white": ("#f6f4fa", 0.065, 6, 1),
        "blazer": ("#40455e", 0.09, 7, 1),
        "skirt": ("#3c4156", 0.08, 7, 1),
        "lace": ("#282534", 0.075, 6, 1),
        "ribbon": ("#e03c6c", 0.10, 9, 1),
        "tights": ("#483a42", 0.08, 6, 1),
        "shoe": ("#584244", 0.085, 6, 1),
        "book": ("#885a40", 0.095, 8, 1),
    }

    pool = [c for c in "ABCDEFGIJKLMNOPQRSTUVWXYabcdefghijkmnoqrstuvwxyz0123456789!$%&*+?@^;:<>[]{}()|_-,'\""]
    keys = iter(pool)
    rk = {r: "".join(next(keys) for _ in range(5)) for r in ramps}

    pal = ["palette"]
    for r, k in rk.items():
        base, step, hue, at_idx = ramps[r]
        pal.append(f"    ramp {r} {k} from {base} at {at_idx} step {step} hue {hue}")
    pal += ["    Z #1a1220", "end"]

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
        "part face_open 160 96",
        "    vector",
        *make_vector_face_part(blink=False),
        "    end",
        "end",
        "part face_blink 160 96",
        "    vector",
        *make_vector_face_part(blink=True),
        "    end",
        "end",
        "part plaid_tex 64 64",
        "    vector",
        *make_vector_plaid_part(),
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
                    "    vector",
                    f"        glow {ORIGIN[0]} {ORIGIN[1] + 2} 36 13 #14101e56",
                    "    end",
                    f"    model {yaw} {PITCH} {ORIGIN[0]} {ORIGIN[1]} smooth 1.1 contour 3.0 scale {SCALE} blend material style anime ao 0.9 crease 0.9 aa 3 ink 1.7",
                    *["    " + p for p in body],
                    "    end",
                    "end",
                ]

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
        "    image vec25d_case1.png",
        "    sheet vec25d_case1.sheet.ron",
        "end",
    ]

    OUT_DIR.mkdir(parents=True, exist_ok=True)
    cpath = OUT_DIR / "vec25d_case1.canvas"
    cpath.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    subprocess.run([str(WC), "build", str(cpath)], check=True)
    print("BUILT VEC+2.5D SHEET", cpath)


if __name__ == "__main__":
    main()
