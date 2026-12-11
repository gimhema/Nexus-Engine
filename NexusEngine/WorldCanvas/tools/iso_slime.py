"""아이소 8방향 슬라임 — 3D 모형으로 찍은 몬스터 시트 (WorldEditor 액터 100 슬라임·101 늪 슬라임의 Iso 시트).

    python3 tools/iso_slime.py              # sprites/iso_slime.canvas 를 쓴다 (생성기를 고친다)
    worldcanvas build sprites/iso_slime.canvas   # → WorldEditor/projects/demo/assets/worldcanvas/iso_slime.png · .sheet.ron

규칙은 tools/iso_objhead.py 와 같다 — 모형 공간 1 = 1픽셀(× SCALE), Z-up, +X 를 봄(눈이 +X 쪽), 원점 발밑,
방향 k 는 45°·k 로 돌려 찍는다. 늪 슬라임은 같은 시트에 색을 곱한다(display.ron tint).

동작: Idle 숨쉬기 · Walk 통통 뛰기 · Attack 앞으로 몸통 박치기 · Hit 뒤로 찌그러짐 · Die 녹아 퍼짐(한 번).
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from iso8 import ell, sph  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
PITCH = 30
CELL = (56, 56)
ORIGIN = (28, 42)
SCALE = 1.25

# 재질 램프 — (문자 다섯, 밑색, 단계 폭, 색조 회전)
RAMPS = {
    "jelly": ("ABCDE", "#72c450", 0.10, 9),
    "core": ("FGHIJ", "#4c9a3c", 0.10, 8),
    "eye": ("KLMNO", "#2a1c30", 0.06, 4),
    "shine": ("PQRST", "#f2ffe4", 0.05, 4),
}
OUTLINE = "Z"


def slime(sx=1.0, sy=1.0, sz=1.0, lift=0.0, lean=0.0, eyes=True, open_eyes=True):
    """몸 하나 — 반지름 10×10×8 젤리를 (sx, sy, sz) 로 늘이고 lift 만큼 띄운다. lean 은 +X 로 쏠림."""
    rx, ry, rz = 10.0 * sx, 10.0 * sy, 8.0 * sz
    z = rz + lift
    out = [ell("jelly", (lean, 0, z), (rx, ry, rz)),
           # 바닥에 고인 테두리 — 땅에 붙은 느낌 (뜬 동안은 작아진다)
           ell("jelly", (lean * 0.6, 0, max(lift, 0) + 1.2), (rx * (1.08 if lift < 1 else 0.8), ry * (1.08 if lift < 1 else 0.8), 1.4)),
           # 안쪽 씨앗 — 젤리 속에 비치는 짙은 덩어리
           sph("core", (lean - 2.0, -1.5, z - rz * 0.25), 2.6 * min(sx, sz)),
           # 빛 반사
           ell("shine", (lean - rx * 0.25, ry * 0.3, z + rz * 0.55), (2.6 * sx, 2.0 * sy, 1.4 * sz))]
    if eyes:
        h = 2.4 if open_eyes else 0.6
        for y in (-3.8, 3.8):
            out.append(ell("eye", (lean + rx * 0.84, y * sy, z + rz * 0.18), (1.6, 1.9, h)))
            if open_eyes:
                out.append(sph("shine", (lean + rx * 0.84 + 1.2, y * sy + 0.5, z + rz * 0.18 + 1.0), 0.6))
    return out


# 클립 — (상태, 프레임 ms, 반복, 프레임마다 도형)
CLIPS = [
    ("Idle", 260, "loop", [slime(1.0, 1.0, 1.0), slime(1.05, 1.05, 0.92), slime(1.08, 1.08, 0.86, open_eyes=False)]),
    ("Walk", 110, "loop", [slime(1.12, 1.12, 0.8), slime(0.9, 0.9, 1.18, lift=3.0, lean=1.0),
                           slime(0.94, 0.94, 1.08, lift=7.0, lean=2.0), slime(1.0, 1.0, 1.0, lift=3.0, lean=1.0)]),
    ("Attack", 110, "once", [slime(1.15, 1.15, 0.78, lean=-2.0), slime(1.25, 0.9, 0.85, lift=2.0, lean=7.0),
                             slime(1.05, 1.05, 0.95, lean=3.0)]),
    ("Hit", 120, "once", [slime(1.18, 1.18, 0.75, lean=-3.0, open_eyes=False), slime(1.05, 1.05, 0.92, lean=-1.0)]),
    ("Die", 160, "once", [slime(1.2, 1.2, 0.7, open_eyes=False), slime(1.32, 1.32, 0.42, open_eyes=False),
                          slime(1.45, 1.45, 0.2, eyes=False)]),
]


def text():
    pal = ["palette"]
    for name, (keys, base, step, hue) in RAMPS.items():
        pal.append(f"    ramp {name} {keys} from {base} at 1 step {step} hue {hue}")
    pal += [f"    {OUTLINE} #10180c", "end"]
    rim, sel = [], []
    for keys, *_ in RAMPS.values():
        rim += [keys[i] + keys[i - 1] for i in range(1, len(keys))]
        sel += [k + keys[-1] for k in keys]
    lines = ["canvas 1", f"cell {CELL[0]} {CELL[1]}", "",
             "// 아이소 8방향 슬라임 — tools/iso_slime.py 가 만든다. 손으로 고치지 말고 생성기를 고친다.", "", *pal, ""]
    for state, _, _, frames in CLIPS:
        for k in range(8):
            for i, prims in enumerate(frames):
                lines += [f"frame {state.lower()}_{k}_{i}",
                          f"    model {45 * k} {PITCH} {ORIGIN[0]} {ORIGIN[1]} smooth 1.8 contour 3 scale {SCALE}",
                          *["    " + p for p in prims], "    end",
                          f"    outline {OUTLINE}", f"    rim {OUTLINE} -1 -1 " + " ".join(rim),
                          f"    selout {OUTLINE} " + " ".join(sel), "end", ""]
    lines += ["sheet", "    directions 8", "    tinted false", "    pixels_per_meter 32"]
    for state, ms, mode, frames in CLIPS:
        lines.append(f"    clip {state} {ms} {mode}")
        for k in range(8):
            lines.append("        row " + " ".join(f"{state.lower()}_{k}_{i}" for i in range(len(frames))))
        lines.append("    end")
    lines += ["end", "", "output", "    image ../../WorldEditor/projects/demo/assets/worldcanvas/iso_slime.png",
              "    sheet ../../WorldEditor/projects/demo/assets/worldcanvas/iso_slime.sheet.ron", "end", ""]
    return "\n".join(lines)


def main():
    out = ROOT / "sprites" / "iso_slime.canvas"
    out.write_text(text(), encoding="utf-8", newline="\n")
    print(out)


if __name__ == "__main__":
    main()
