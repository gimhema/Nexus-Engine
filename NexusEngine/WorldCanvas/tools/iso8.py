"""8방향 아이소메트릭 시범 — 2.5등신 검사를 3D 모형(`model` 블록)으로 찍는다.

    python3 tools/iso8.py            # sprites/study/iso_swordsman.canvas 를 쓴다 (손으로 고치지 말고 이 파일을 고친다)
    python3 tools/iso8.py --print    # 쓰지 않고 출력
    python3 tools/iso8.py --pitch=45 # 다른 시점 (30 아이소 · 45 쿼터뷰 · 25 벨트 · 0 횡스크롤 · 90 탑다운)

모형 하나를 방향마다 돌려 찍으므로 8방향 모두 같은 몸이고, 칼은 늘 오른손에 있다(좌우 뒤집기를 쓰지 않는다).
방향 k 는 화면 기준 45°×k — 엔진 `direction_index` 순서(0 오른쪽, 반시계: 오른위·위·왼위·왼쪽·왼아래·아래·오른아래).
모형 공간: 1 = 1픽셀, Z-up, 캐릭터는 +X 를 보고 왼쪽이 +Y, 원점은 발밑.
"""
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
NAME = "iso_swordsman"
OUT = ROOT / "sprites" / "study" / f"{NAME}.canvas"
PITCH = int(next((a.split("=", 1)[1] for a in sys.argv if a.startswith("--pitch=")), 30))
CELL = (80, 92)
ORIGIN = (40, 85)
SCALE = 1.25  # 모형 1 = 1.25픽셀

# 재질 램프 — 5단계, 밝은 것부터. 정면이 두 번째 색으로 찍힌다.
RAMPS = {
    "skin": ("abcde", "#f4c8a4", 0.075, 8),
    "hair": ("fghij", "#a85a30", 0.095, 10),
    "tunic": ("klmno", "#3c6cc0", 0.095, 9),
    "cloth": ("pqrst", "#c8342e", 0.10, 8),
    "leather": ("uvwxy", "#8e5a32", 0.09, 7),
    "metal": ("ABCDE", "#aebccc", 0.11, 6),
    "gold": ("FGHIJ", "#ecbc4c", 0.11, 8),
    "pants": ("KLMNO", "#5e4e48", 0.085, 7),
}
EYE = ("PQ", ["#2a1c3c", "#140c1c"])


def palette():
    lines = ["palette"]
    for name, (keys, base, step, hue) in RAMPS.items():
        lines.append(f"    ramp {name} {keys} from {base} at 1 step {step} hue {hue}")
    lines += [f"    {k} {c}" for k, c in zip(EYE[0], EYE[1])]
    lines += ["    ramp eye " + EYE[0], "    Z #120c14", "end"]
    return "\n".join(lines)


def finish():
    """빛받이 테두리(한 단계 밝게) + 재질마다 가장 어두운 색으로 외곽선."""
    rim, sel = [], []
    for keys, *_ in RAMPS.values():
        rim += [keys[i] + keys[i - 1] for i in range(1, len(keys))]
        sel += [k + keys[-1] for k in keys]
    sel += [k + "Z" for k in EYE[0]]
    return ["    outline Z", "    rim Z -1 -1 " + " ".join(rim), "    selout Z " + " ".join(sel)]


def f(v):
    return f"{v:.1f}".rstrip("0").rstrip(".")


def cap(ramp, a, b, r0, r1=None):
    return f"    capsule {ramp} {' '.join(map(f, (*a, *b, r0) + ((r1,) if r1 is not None else ())))}"


def ell(ramp, c, r):
    return f"    ellipsoid {ramp} {' '.join(map(f, (*c, *r)))}"


def sph(ramp, c, r):
    return f"    sphere {ramp} {' '.join(map(f, (*c, r)))}"


def body(pose):
    """자세 — bob 몸 오르내림, legs (왼발 x, 오른발 x), lift (왼발, 오른발) 들기."""
    b = pose["bob"]
    (lx, rx), (ll, rl) = pose["legs"], pose["lift"]
    out = []
    # 다리 · 장화 (왼쪽 +Y)
    for side, fx, lift in ((1, lx, ll), (-1, rx, rl)):
        y = side * 3.6
        out += [cap("pants", (0, y, 13 + b), (fx * 0.6, y, 8 + lift), 3.2, 2.8),
                cap("leather", (fx * 0.8, y, 8 + lift), (fx, y, 3.5 + lift), 3.1, 2.8),
                ell("leather", (fx + 1.8, y, 2.4 + lift), (4.8, 3.0, 2.6))]
    # 몸통 · 치마 · 허리띠 · 버클
    out += [cap("tunic", (0, 0, 13 + b), (0, 0, 27 + b), 8.6, 6.4),
            ell("leather", (0, 0, 17 + b), (8.8, 8.8, 2.0)),
            sph("gold", (8.6, 0, 17 + b), 1.6),
            # 가슴끈 (왼어깨 → 오른허리)
            cap("leather", (5.0, 6.0, 27 + b), (7.0, -6.5, 18 + b), 1.0)]
    # 망토 · 목도리
    # 망토 — 어깨에서 등 뒤로 늘어진 판 한 장 (아랫단이 뒤로 — 기울기 -9°)
    out += [f"    box cloth -8.4 0 {f(16.0 + b)} 0.8 8.4 12.6 0 0.8 -9"]
    # 망토 주름 — 표면에서 살짝 솟은 골 둘
    out += [cap("cloth", (-7.4, y, 27.0 + b), (-11.4, y * 1.15, 5.0 + b), 1.3) for y in (-3.6, 3.6)]
    out += [
            cap("cloth", (-5.6, 6.5, 28 + b), (-5.6, -6.5, 28 + b), 1.6),
            ell("cloth", (0.5, 0, 28.5 + b), (6.6, 6.8, 2.6))]
    # 어깨 보호대
    out += [ell("metal", (0, s * 8.4, 27.5 + b), (4.0, 3.6, 3.0)) for s in (1, -1)]
    # 팔 — 걸을 때 다리와 반대로 흔든다. 오른손(−Y)에 칼
    for side, fx in ((1, -lx * 0.7), (-1, -rx * 0.7)):
        y = side * 8.6
        hand = (fx + 1.0, side * 9.6, 17.5 + b)
        out += [cap("tunic", (0, y, 27 + b), hand, 2.8, 2.3), sph("skin", hand, 2.5)]
        if side < 0:
            hx, hy, hz = hand
            out += [cap("metal", (hx + 1.5, hy, hz - 1), (hx + 8.5, hy - 0.5, hz - 13), 1.1, 0.7),
                    cap("gold", (hx + 1.2, hy - 3.2, hz - 0.4), (hx + 1.2, hy + 3.2, hz - 0.4), 0.9),
                    cap("leather", (hx - 0.6, hy, hz + 2.6), (hx + 0.4, hy, hz), 1.0)]
    # 머리 · 머리카락 · 앞머리 · 눈
    hz = 40 + b
    out += [sph("skin", (1.0, 0, hz), 11.0),
            ell("hair", (-1.6, 0, hz + 3.2), (11.4, 11.8, 10.4)),
            ell("hair", (6.2, 0, hz + 7.0), (5.2, 9.4, 4.0)),
            ell("hair", (4.4, 9.2, hz + 1.0), (3.4, 2.4, 6.0)),
            ell("hair", (4.4, -9.2, hz + 1.0), (3.4, 2.4, 6.0)),
            ell("eye", (10.6, 3.6, hz - 1.0), (1.0, 1.4, 2.4)),
            ell("eye", (10.6, -3.6, hz - 1.0), (1.0, 1.4, 2.4)),
            # 삐친 머리 · 뒷머리 묶음
            cap("hair", (2.0, 3.0, hz + 11.5), (-2.0, 6.0, hz + 15.0), 2.6, 0.8),
            cap("hair", (-1.0, -2.5, hz + 12.0), (-5.5, -4.5, hz + 14.5), 2.4, 0.7),
            cap("hair", (-10.5, 0, hz + 1.0), (-13.5, 0, hz - 6.0), 3.0, 1.4),
            sph("cloth", (-11.4, 0, hz + 0.5), 1.8)]
    return out


CLIPS = {
    "idle": [dict(bob=0, legs=(0.6, -0.6), lift=(0, 0)), dict(bob=-0.6, legs=(0.6, -0.6), lift=(0, 0))],
    # 0 왼발 앞 · 1 오른발 들어 지나감 · 2 오른발 앞 · 3 왼발 들어 지나감
    "walk": [dict(bob=0, legs=(5.0, -5.0), lift=(0, 0)), dict(bob=1.0, legs=(0.5, 0.5), lift=(0, 2.4)),
             dict(bob=0, legs=(-5.0, 5.0), lift=(0, 0)), dict(bob=1.0, legs=(0.5, 0.5), lift=(2.4, 0))],
}


def text():
    lines = ["canvas 1", f"cell {CELL[0]} {CELL[1]}", "",
             f"// 8방향 아이소메트릭 시범 (고도 {PITCH}°) — tools/iso8.py 가 만든다. 손으로 고치지 말고 생성기를 고친다.",
             "", palette(), ""]
    for clip, frames in CLIPS.items():
        for k in range(8):
            for i, pose in enumerate(frames):
                lines.append(f"frame {clip}_{k}_{i}")
                lines.append(f"    model {45 * k} {PITCH} {ORIGIN[0]} {ORIGIN[1]} smooth 1.5 contour 3 scale {SCALE}")
                lines += ["    " + p for p in body(pose)]
                lines += ["    end", *finish(), "end", ""]
    lines += ["sheet", "    directions 8", "    tinted false", "    pixels_per_meter 32"]
    for clip, ms in (("idle", 550), ("walk", 160)):
        lines.append(f"    clip {clip.capitalize()} {ms} loop")
        for k in range(8):
            lines.append("        row " + " ".join(f"{clip}_{k}_{i}" for i in range(len(CLIPS[clip]))))
        lines.append("    end")
    lines += ["end", "", "output", f"    image {NAME}.png", f"    sheet {NAME}.sheet.ron", "end", ""]
    return "\n".join(lines)


def main():
    if "--print" in sys.argv:
        sys.stdout.write(text())
        return
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(text(), encoding="utf-8", newline="\n")
    print(OUT)


if __name__ == "__main__":
    main()
