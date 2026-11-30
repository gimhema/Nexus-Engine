"""8방향 오브젝트헤드 시범 — 머리 자리에 사물(등불·새장·종·촛대)을 얹은 캐릭터를 3D 모형으로 찍는다.

    python3 tools/iso_objhead.py            # sprites/study/iso_obj_<이름>.canvas 넷을 쓴다
    python3 tools/iso_objhead.py --pitch=45 # 다른 시점

몸·자세·마무리 규칙은 tools/iso8.py 와 같다 (모형 공간 1 = 1픽셀, Z-up, +X 를 봄, 왼쪽 +Y, 원점 발밑).
게임 시트(grim_obj_*)와 같은 조합이지만 게임에 넣지 않는 시범이다.
"""
import sys
from math import cos, sin, radians
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from iso8 import CLIPS, cap, ell, f, sph  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
PITCH = int(next((a.split("=", 1)[1] for a in sys.argv if a.startswith("--pitch=")), 30))
CELL = (80, 100)
ORIGIN = (40, 93)
SCALE = 1.25

# 재질 램프 — (밑색, 단계 폭, 색조 회전). 원본마다 쓰는 것만 팔레트에 넣는다.
RAMPS = {
    "skin": ("#f4c8a4", 0.075, 8), "metal": ("#aebccc", 0.11, 6), "leather": ("#8e5a32", 0.09, 7),
    "gold": ("#ecbc4c", 0.11, 8), "pants": ("#5e4e48", 0.085, 7), "green": ("#5e9450", 0.095, 9),
    "wine": ("#a8365e", 0.095, 9), "rags": ("#9a8c74", 0.085, 6), "robe": ("#86604a", 0.09, 8),
    "cloth": ("#c8342e", 0.10, 8), "wood": ("#a87444", 0.09, 7), "white": ("#eee6d6", 0.07, 6),
    "bronze": ("#d8982e", 0.10, 10), "wax": ("#f4ead2", 0.06, 6), "glass": ("#ffb050", 0.09, 8),
    "flame": ("#fff2a8", 0.07, 10), "spirit": ("#90d4ff", 0.09, 6), "dark": ("#3c3444", 0.08, 6),
}
GLOW = ("glass", "flame", "spirit")
# 팔레트 문자 — 예약(. ~ / # =)과 외곽선 Z 를 뺀다.
POOL = [c for c in "ABCDEFGHIJKLMNOPQRSTUVWXYabcdefghijklmnopqrstuvwxyz0123456789!$%&*+?@^;:<>[]{}()|_-,'\""]


def cone(ramp, a, b, r0, r1):
    return f"    cone {ramp} {' '.join(map(f, (*a, *b, r0, r1)))}"


def figure(p, coat, sleeve=None, hand="skin", hem=12.0, hem_r=9.2, wide=0.0):
    """사람 몸 — 다리·장화, 몸통, 옷자락(hem 높이까지), 팔·손. (도형들, 오른손 자리) 를 돌려준다."""
    b = p["bob"]
    (lx, rx), (ll, rl) = p["legs"], p["lift"]
    sleeve = sleeve or coat
    out = []
    for side, fx, lift in ((1, lx, ll), (-1, rx, rl)):
        y = side * 3.6
        out += [cap("pants", (0, y, 13 + b), (fx * 0.6, y, 8 + lift), 3.2, 2.8),
                cap("leather", (fx * 0.8, y, 8 + lift), (fx, y, 3.5 + lift), 3.1, 2.8),
                ell("leather", (fx + 1.8, y, 2.4 + lift), (4.8, 3.0, 2.6))]
    out += [cap(coat, (0, 0, 13 + b), (0, 0, 27 + b), 8.6, 6.4)]
    if hem < 13:
        # 밑단이 평평한 원뿔대 — 캡슐이면 밑이 달걀처럼 부풀어 땅 아래로 나간다
        out += [cone(coat, (0, 0, max(hem + b, 0.5)), (0, 0, 17 + b), hem_r, 8.2)]
    right = None
    for side, fx in ((1, -lx * 0.7), (-1, -rx * 0.7)):
        hand_at = (fx + 1.0, side * (9.6 + wide * 0.5), 17.5 + b)
        out += [cap(sleeve, (0, side * 8.6, 27 + b), hand_at, 2.8, 2.3 + wide), sph(hand, hand_at, 2.5)]
        if side < 0:
            right = hand_at
    out += [ell(coat, (0.3, 0, 28.8 + b), (6.4, 6.6, 2.4))]
    return out, right


# ── 머리 사물 (h = 깃 위 높이) ──

def head_lantern(h, i):
    flick = 0.4 * (i % 2)
    out = [f"    box metal 0 0 {f(h + 1.2)} 8.6 8.6 1.2 0 0.6",
           f"    box glass 0 0 {f(h + 8.5)} 7 7 6.3 0 0.6",
           ell("flame", (0, 0, h + 8 + flick), (7.3, 7.3, 3.4 + flick))]
    out += [cap("metal", (x, y, h + 2), (x, y, h + 15), 1.1) for x in (-7.4, 7.4) for y in (-7.4, 7.4)]
    out += [f"    box metal 0 0 {f(h + 16)} 8.6 8.6 1.2 0 0.6",
            cone("metal", (0, 0, h + 17), (0, 0, h + 22.5), 8.2, 1.6),
            sph("metal", (0, 0, h + 23.6), 1.8)]
    return out


def head_cage(h, i):
    out = [ell("gold", (0, 0, h + 1), (8.8, 8.8, 1.5))]
    for k in range(8):
        a = radians(45 * k + 22.5)
        x, y = 7.6 * cos(a), 7.6 * sin(a)
        out += [cap("gold", (x, y, h + 1), (x, y, h + 12), 0.7),
                cap("gold", (x, y, h + 12), (0, 0, h + 18), 0.7)]
    out += [ell("gold", (0, 0, h + 12), (7.8, 7.8, 0.7)),
            sph("spirit", (0, 0, h + 7.5), 4.4 + 0.4 * (i % 2)),
            ell("spirit", (0, 0, h + 11.5 + 0.5 * (i % 2)), (2.4, 2.4, 3.4)),
            sph("gold", (0, 0, h + 19.6), 1.6)]
    return out


def head_bell(h, i):
    swing = (0.0, 1.2, 0.0, -1.2)[i % 4]
    return [ell("bronze", (0, 0, h + 2.2), (11.4, 11.4, 1.6)),
            cone("bronze", (0, 0, h + 2), (0, 0, h + 6), 11.0, 8.6),
            cone("bronze", (0, 0, h + 6), (0, 0, h + 12), 8.6, 8.0),
            ell("bronze", (0, 0, h + 12), (8.0, 8.0, 5.4)),
            ell("bronze", (0, 0, h + 5.2), (9.0, 9.0, 0.7)),
            cap("bronze", (0, -1.6, h + 17.2), (0, 1.6, h + 17.2), 1.2),
            sph("dark", (swing, 0, h - 0.2), 2.2)]


def head_candle(h, i):
    flick = 0.5 * (i % 2)
    return [ell("gold", (0, 0, h + 1), (9.6, 9.6, 1.6)),
            cap("gold", (0, -9.4, h + 1.6), (0, -12.4, h + 2.2), 1.2),
            sph("gold", (0, -13, h + 2.4), 1.7),
            cone("wax", (0, 0, h + 2), (0, 0, h + 16), 6.0, 5.8),
            cap("wax", (5.6, 3.4, h + 15), (6.1, 3.7, h + 9.5), 1.1, 0.8),
            cap("wax", (-4.0, -5.4, h + 15), (-4.4, -5.9, h + 7.5), 1.0, 0.7),
            cap("wax", (2.0, -5.9, h + 15), (2.2, -6.2, h + 11.5), 0.9, 0.7),
            cap("dark", (0, 0, h + 15.5), (0, 0, h + 18), 0.5),
            ell("flame", (0, 0, h + 21 + flick), (2.4, 2.4, 3.8 + flick))]


# ── 몸 ──

def body_traveler(p, i):
    b = p["bob"]
    out, (hx, hy, hz) = figure(p, "green", hand="leather", hem=3.0, hem_r=10.2)
    out += [ell("cloth", (0.5, 0, 29.4 + b), (6.9, 7.1, 2.6)),
            cap("cloth", (5.2, 3.2, 28 + b), (6.8, 4.3, 19.5 + b), 1.7, 1.2),
            ell("leather", (0, 0, 17 + b), (8.8, 8.8, 1.8)),
            sph("gold", (8.6, 0, 17 + b), 1.4),
            cap("leather", (5.0, 6.0, 27 + b), (7.0, -6.5, 18 + b), 1.0),
            f"    box leather 1.5 -8.8 {f(14.5 + b)} 2.6 1.4 2.6 0 0.8",
            cap("wood", (hx + 0.5, hy, 1), (hx + 0.5, hy, 46 + b), 1.1),
            sph("wood", (hx + 0.5, hy, 47 + b), 1.9)]
    return out, head_lantern(30 + b, i)


def body_noble(p, i):
    b = p["bob"]
    out, (hx, hy, hz) = figure(p, "wine", hand="white", hem=13.0)
    out += [f"    box wine -7.2 0 {f(11 + b)} 0.8 6.6 6.5 0 0.8 -12",
            ell("white", (6.9, 0, 24.5 + b), (1.9, 2.7, 3.4)),
            ell("gold", (0, 0, 13.2 + b), (8.7, 8.7, 0.9))]
    out += [sph("gold", (8.0, y, z + b), 1.0) for y in (-3.2, 3.2) for z in (17, 21)]
    out += [cap("dark", (hx + 1, hy, hz), (hx + 5, hy, 1), 0.8), sph("gold", (hx + 0.6, hy, hz + 1.6), 1.6)]
    return out, head_cage(30 + b, i)


def body_rags(p, i):
    b = p["bob"]
    out, (hx, hy, hz) = figure(p, "rags", sleeve="skin", hand="skin", hem=9.0, hem_r=9.8)
    out += [cap("white", (0, s * 8.9, 23 + b), (0, s * 9.2, 21.5 + b), 2.9) for s in (1, -1)]
    out += [cap("white", (0, s * 9.2, 20.4 + b), (0, s * 9.4, 19.4 + b), 2.7) for s in (1, -1)]
    out += [f"    box cloth 8.2 -3 {f(22 + b)} 0.7 2.2 2.2 0 0.4",
            f"    box green -8.2 2.5 {f(19 + b)} 0.7 2.4 2.0 0 0.4",
            ell("leather", (0, 0, 16.5 + b), (8.8, 8.8, 1.2)),
            cap("wood", (hx + 0.5, hy, hz), (hx + 8, hy, hz - 6), 0.9),
            f"    box wood {f(hx + 9)} {f(hy)} {f(hz - 7)} 2.4 2.2 3.4 0 0.8"]
    return out, head_bell(30 + b, i)


def body_monk(p, i):
    b = p["bob"]
    out, _ = figure(p, "robe", hand="skin", hem=0.5, hem_r=11.2, wide=1.4)
    out += [ell("robe", (-5.0, 0, 27.5 + b), (3.2, 7.2, 3.0)),
            ell("gold", (0, 0, 17 + b), (8.9, 8.9, 0.9)),
            cap("gold", (7.4, 2.0, 17 + b), (8.6, 2.4, 9 + b), 0.8),
            sph("gold", (8.8, 2.4, 8.4 + b), 1.3)]
    return out, head_candle(30 + b, i)


SAMPLES = {"lantern_traveler": body_traveler, "cage_noble": body_noble,
           "bell_rags": body_rags, "candle_monk": body_monk}


def text(name, build):
    frames = {clip: [[build(pose, i) for i, pose in enumerate(poses)]] for clip, poses in CLIPS.items()}
    used = []
    for clip in frames.values():
        for body, head in clip[0]:
            for line in body + head:
                r = line.split()[1]
                if r not in used:
                    used.append(r)
    keys = iter(POOL)
    ramp_keys = {r: "".join(next(keys) for _ in range(5)) for r in used}
    pal = ["palette"]
    for r, k in ramp_keys.items():
        base, step, hue = RAMPS[r]
        pal.append(f"    ramp {r} {k} from {base} at 1 step {step} hue {hue}")
    glow = "".join(ramp_keys[r] for r in GLOW if r in ramp_keys)
    pal += ["    Z #120c14", *([f"    glow {glow}"] if glow else []), "end"]
    rim = [k[i] + k[i - 1] for r, k in ramp_keys.items() if r not in GLOW for i in range(1, 5)]
    sel = [c + k[-1] for r, k in ramp_keys.items() for c in k]
    lines = ["canvas 1", f"cell {CELL[0]} {CELL[1]}", "",
             f"// 8방향 오브젝트헤드 시범 {name} (고도 {PITCH}°) — tools/iso_objhead.py 가 만든다. 손으로 고치지 말고 생성기를 고친다.",
             "", *pal, ""]
    for clip, (built,) in frames.items():
        for k in range(8):
            for i, (body, head) in enumerate(built):
                lines += [f"frame {clip}_{k}_{i}",
                          f"    model {45 * k} {PITCH} {ORIGIN[0]} {ORIGIN[1]} smooth 1.5 contour 3 scale {SCALE}",
                          *["    " + x for x in body + head], "    end",
                          "    outline Z", "    rim Z -1 -1 " + " ".join(rim), "    selout Z " + " ".join(sel),
                          "end", ""]
    lines += ["sheet", "    directions 8", "    tinted false", "    pixels_per_meter 32"]
    for clip, ms in (("idle", 550), ("walk", 160)):
        lines.append(f"    clip {clip.capitalize()} {ms} loop")
        for k in range(8):
            lines.append("        row " + " ".join(f"{clip}_{k}_{i}" for i in range(len(CLIPS[clip]))))
        lines.append("    end")
    lines += ["end", "", "output", f"    image iso_obj_{name}.png", f"    sheet iso_obj_{name}.sheet.ron", "end", ""]
    return "\n".join(lines)


def main():
    for name, build in SAMPLES.items():
        out = ROOT / "sprites" / "study" / f"iso_obj_{name}.canvas"
        out.write_text(text(name, build), encoding="utf-8", newline="\n")
        print(out)


if __name__ == "__main__":
    main()
