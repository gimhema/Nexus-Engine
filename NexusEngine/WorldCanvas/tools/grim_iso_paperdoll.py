"""grim 종이 인형 8방향판 — 아이소메트릭 레벨용. grim_paperdoll.py 와 같은 파츠 키를 3D 모형으로 찍는다.

    cargo build --release --no-default-features        # target/release/worldcanvas 를 쓴다
    python3 tools/grim_iso_paperdoll.py                # → WorldEditor/projects/demo/assets/worldcanvas/paperdoll/grim_iso/
    python3 tools/grim_iso_paperdoll.py --print=top_robe   # 파츠 하나의 원본 텍스트
    python3 tools/grim_iso_paperdoll.py --pitch=45     # 다른 시점 (폴더는 그대로 — 시험용)

- 템플릿(`grim/catalog.ron`)의 `views: {"Iso": "grim_iso"}` 가 이 폴더를 가리킨다 — 외형은 그대로 두고 아이소 레벨에서만
  몸·파츠 시트를 이 폴더에서 읽는다. 장비 외형은 아이템 `parts` 에 두 폴더 시트를 함께 적는다(몸과 맞는 쪽이 그려진다).
- **모든 파츠가 같은 몸·같은 자세**를 쓰고, 파츠를 찍을 때 몸 전체를 가림막(`-`)으로 넣는다 — 몸 뒤로 간 칼·망토는
  방향마다 저절로 가려진다. 층(`layer`)은 겹친 외곽선 순서만 정한다.
- 방향 k 는 화면 기준 45°×k (엔진 `direction_index` 순서). 좌우 뒤집기를 쓰지 않는다 — 무기는 늘 오른손.
- 모형 규약은 tools/iso8.py 와 같다 (1 = 1픽셀, Z-up, +X 를 봄, 왼쪽 +Y, 원점 발밑).
"""
import math
import os
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from iso8 import cap, ell, f, sph  # noqa: E402
from iso_objhead import (POOL, RAMPS as OBJ_RAMPS, cone, head_bell, head_cage,  # noqa: E402
                         head_candle, head_lantern)

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT.parent / "WorldEditor" / "projects" / "demo" / "assets" / "worldcanvas" / "paperdoll" / "grim_iso"
WC = Path(os.environ.get("WORLDCANVAS_BIN") or ROOT / "target" / "release" / ("worldcanvas.exe" if os.name == "nt" else "worldcanvas"))
PITCH = int(next((a.split("=", 1)[1] for a in sys.argv if a.startswith("--pitch=")), 30))
CELL = (80, 100)
ORIGIN = (40, 93)
SCALE = 1.25
OCC = "-"

RAMPS = dict(OBJ_RAMPS)
RAMPS.update({
    "under": ("#5a5468", 0.085, 8), "hood": ("#564a74", 0.095, 9), "trousers": ("#4c5a7a", 0.09, 8),
    "travel": ("#7a5a3c", 0.09, 7),
})
GLOW = ("glass", "flame", "spirit")

# ── 자세 ──
# bob 몸 오르내림 · legs (왼발 x, 오른발 x) · lift (왼발, 오른발) · lh/rh 손 자리(없으면 기본) · wa 무기 각도(도, 0 = 아래,
# 90 = 앞, 180 = 위) · fall 뒤로 눕는 각도(도)
_ST = dict(bob=0, legs=(0.6, -0.6), lift=(0, 0), wa=30, fall=0)
CLIPS = {
    "idle": [dict(_ST), dict(_ST, bob=-0.6)],
    "walk": [dict(_ST, legs=(5.0, -5.0)), dict(_ST, bob=1.0, legs=(0.5, 0.5), lift=(0, 2.4)),
             dict(_ST, legs=(-5.0, 5.0)), dict(_ST, bob=1.0, legs=(0.5, 0.5), lift=(2.4, 0))],
    "attack": [dict(_ST, bob=-1, rh=(-3, -9, 33), wa=200), dict(_ST, legs=(2.5, -2.5), rh=(7, -9, 27), wa=120),
               dict(_ST, legs=(2.5, -2.5), rh=(10, -8, 19), wa=70), dict(_ST, wa=40)],
    "cast": [dict(_ST, lh=(5, 8, 21), rh=(5, -8, 21), wa=60), dict(_ST, bob=-0.6, lh=(8, 6.5, 27), rh=(8, -6.5, 27), wa=80),
             dict(_ST, bob=-0.6, lh=(9, 6, 29), rh=(9, -6, 29), wa=90), dict(_ST, lh=(6, 7.5, 23), rh=(6, -7.5, 23), wa=70)],
    "hit": [dict(_ST, bob=0.5, fall=12, wa=10), dict(_ST, fall=5, wa=20)],
    "die": [dict(_ST, bob=-2, fall=12), dict(_ST, bob=-3, fall=38), dict(_ST, bob=-3, fall=66), dict(_ST, bob=-3, fall=90)],
}
CLIP_MS = {"idle": 550, "walk": 160, "attack": 110, "cast": 140, "hit": 130, "die": 180}
LOOPING = {"idle", "walk"}


def hands(p):
    """(왼손, 오른손) — 걸을 때 다리와 반대로 흔든다."""
    b = p["bob"]
    lx, rx = p["legs"]
    left = p.get("lh") or (-lx * 0.7 + 1.0, 9.6, 17.5)
    right = p.get("rh") or (-rx * 0.7 + 1.0, -9.6, 17.5)
    return (left[0], left[1], left[2] + b), (right[0], right[1], right[2] + b)


def toward(a, b, t):
    return tuple(x + (y - x) * t for x, y in zip(a, b))


def shoulders(b):
    return (0, 8.4, 27 + b), (0, -8.4, 27 + b)


def legs(p):
    """다리마다 (엉덩이, 무릎, 발목, 발 중심)."""
    b = p["bob"]
    (lx, rx), (ll, rl) = p["legs"], p["lift"]
    out = []
    for side, fx, lift in ((1, lx, ll), (-1, rx, rl)):
        y = side * 3.6
        out.append(((0, y, 13 + b), (fx * 0.6, y, 8 + lift), (fx, y, 3.5 + lift), (fx + 1.6, y, 2.3 + lift)))
    return out


# ── 몸 (밑옷) — 파츠를 찍을 때는 가림막이 된다 ──

def body(p, ramp_under="under", ramp_skin="skin"):
    b = p["bob"]
    out = []
    for hip, knee, ankle, foot in legs(p):
        out += [cap(ramp_under, hip, knee, 2.9, 2.6), cap(ramp_under, knee, ankle, 2.6, 2.4),
                ell(ramp_under, foot, (4.2, 2.6, 2.2))]
    out += [cap(ramp_under, (0, 0, 13 + b), (0, 0, 27 + b), 8.0, 6.0),
            ell(ramp_under, (0.3, 0, 28.6 + b), (6.0, 6.2, 2.2))]
    for sh, hand in zip(shoulders(b), hands(p)):
        out += [cap(ramp_under, sh, toward(sh, hand, 0.82), 2.5, 2.1), sph(ramp_skin, hand, 2.4)]
    return out


def sleeves(p, ramp, wide=0.0, until=0.8):
    b = p["bob"]
    return [cap(ramp, sh, toward(sh, hand, until), 2.8, 2.4 + wide) for sh, hand in zip(shoulders(b), hands(p))]


def collar(p, ramp):
    return [ell(ramp, (0.3, 0, 28.8 + p["bob"]), (6.4, 6.6, 2.4))]


# ── 상의 ──

def top_robe(p, i):
    b = p["bob"]
    return [cap("robe", (0, 0, 13 + b), (0, 0, 27 + b), 8.6, 6.4),
            cone("robe", (0, 0, 0.5), (0, 0, 17 + b), 11.2, 8.2),
            *sleeves(p, "robe", wide=1.3), *collar(p, "robe"),
            ell("robe", (-5.0, 0, 27.5 + b), (3.2, 7.2, 3.0)),
            ell("gold", (0, 0, 17 + b), (8.9, 8.9, 0.9)),
            cap("gold", (7.4, 2.0, 17 + b), (8.6, 2.4, 9 + b), 0.8)]


def top_coat(p, i):
    b = p["bob"]
    out = [cap("wine", (0, 0, 13 + b), (0, 0, 27 + b), 8.6, 6.4),
           f"    box wine -7.2 0 {f(11 + b)} 0.8 6.6 6.5 0 0.8 -12",
           *sleeves(p, "wine"), *collar(p, "wine"),
           ell("white", (6.9, 0, 24.5 + b), (1.9, 2.7, 3.4)),
           ell("gold", (0, 0, 13.2 + b), (8.7, 8.7, 0.9))]
    out += [sph("gold", (8.0, y, z + b), 1.0) for y in (-3.2, 3.2) for z in (17, 21)]
    for sh, hand in zip(shoulders(b), hands(p)):
        out.append(cap("white", toward(sh, hand, 0.74), toward(sh, hand, 0.82), 2.9))
    return out


def top_rags(p, i):
    b = p["bob"]
    out = [cap("rags", (0, 0, 13 + b), (0, 0, 27 + b), 8.6, 6.4),
           cone("rags", (0, 0, 9 + b), (0, 0, 17 + b), 9.8, 8.2),
           *sleeves(p, "rags", until=0.45), *collar(p, "rags"),
           f"    box cloth 8.2 -3 {f(22 + b)} 0.7 2.2 2.2 0 0.4",
           f"    box green -8.2 2.5 {f(19 + b)} 0.7 2.4 2.0 0 0.4",
           ell("leather", (0, 0, 16.5 + b), (8.8, 8.8, 1.2))]
    for sh, hand in zip(shoulders(b), hands(p)):
        out += [cap("white", toward(sh, hand, t), toward(sh, hand, t + 0.08), 2.7) for t in (0.55, 0.7)]
    return out


def top_traveler(p, i):
    b = p["bob"]
    return [cap("green", (0, 0, 13 + b), (0, 0, 27 + b), 8.6, 6.4),
            cone("green", (0, 0, 3), (0, 0, 17 + b), 10.2, 8.2),
            *sleeves(p, "green"),
            ell("cloth", (0.5, 0, 29.4 + b), (6.9, 7.1, 2.6)),
            cap("cloth", (5.2, 3.2, 28 + b), (6.8, 4.3, 19.5 + b), 1.7, 1.2),
            ell("leather", (0, 0, 17 + b), (8.8, 8.8, 1.8)),
            sph("gold", (8.6, 0, 17 + b), 1.4),
            cap("leather", (5.0, 6.0, 27 + b), (7.0, -6.5, 18 + b), 1.0),
            f"    box leather 1.5 -8.8 {f(14.5 + b)} 2.6 1.4 2.6 0 0.8"]


def top_plate(p, i):
    b = p["bob"]
    return [cap("metal", (0, 0, 13 + b), (0, 0, 27 + b), 8.8, 6.6),
            cap("metal", (8.4, 0, 25 + b), (8.8, 0, 15 + b), 1.0),
            cone("metal", (0, 0, 10 + b), (0, 0, 15 + b), 9.8, 9.0),
            *sleeves(p, "metal"), *collar(p, "metal"),
            *[ell("metal", (0, s * 8.4, 27.5 + b), (4.2, 3.8, 3.2)) for s in (1, -1)],
            ell("leather", (0, 0, 15.6 + b), (9.1, 9.1, 1.2)),
            sph("gold", (9.0, 0, 15.6 + b), 1.3)]


def cape_plate(p, i):
    b = p["bob"]
    return [f"    box hood -8.6 0 {f(16.0 + b)} 0.8 8.6 12.6 0 0.8 -9",
            *[cap("hood", (-7.6, y, 27.0 + b), (-11.6, y * 1.15, 5.0 + b), 1.3) for y in (-3.6, 3.6)],
            cap("hood", (-5.6, 6.6, 28 + b), (-5.6, -6.6, 28 + b), 1.6),
            sph("gold", (3.0, 6.4, 28.4 + b), 1.4)]


# ── 하의 · 신발 · 장갑 ──

def legs_part(ramp, knee=None, wraps=None):
    def draw(p, i):
        out = []
        for hip, kn, ankle, _ in legs(p):
            out += [cap(ramp, hip, kn, 3.3, 3.0), cap(ramp, kn, ankle, 3.0, 2.8)]
            if knee:
                out.append(sph(knee, (kn[0] + 2.4, kn[1], kn[2] + 0.4), 2.2))
            if wraps:
                out += [cap(wraps, toward(kn, ankle, t), toward(kn, ankle, t + 0.12), 3.2) for t in (0.3, 0.6)]
        return out
    return draw


def shoes_part(ramp, kind="low"):
    def draw(p, i):
        out = []
        for _, kn, ankle, foot in legs(p):
            if kind == "boots":
                out += [cap(ramp, toward(kn, ankle, 0.15), ankle, 3.3, 3.1), ell(ramp, foot, (4.8, 3.0, 2.6))]
            elif kind == "sandals":
                out += [ell(ramp, (foot[0], foot[1], foot[2] - 1.5), (4.8, 3.0, 0.9)),
                        cap(ramp, (foot[0] + 1.5, foot[1] - 2.7, foot[2] - 0.4), (foot[0] + 1.5, foot[1] + 2.7, foot[2] - 0.4), 0.7),
                        cap(ramp, toward(kn, ankle, 0.8), ankle, 2.9)]
            elif kind == "sabatons":
                out += [cone(ramp, (foot[0] - 3.4, foot[1], foot[2]), (foot[0] + 4.6, foot[1], foot[2] - 0.6), 3.1, 1.2),
                        cap(ramp, toward(kn, ankle, 0.5), ankle, 3.2, 3.1)]
            elif kind == "wraps":
                out += [ell(ramp, foot, (4.6, 2.9, 2.6)), cap(ramp, toward(kn, ankle, 0.55), ankle, 3.0)]
            else:
                out += [ell(ramp, foot, (4.8, 3.1, 2.7)), cap(ramp, toward(kn, ankle, 0.75), ankle, 3.0)]
        return out
    return draw


def gloves_part(ramp, cuff=2.9):
    def draw(p, i):
        out = []
        for sh, hand in zip(shoulders(p["bob"]), hands(p)):
            out += [sph(ramp, hand, 2.6), cap(ramp, toward(sh, hand, 0.78), toward(sh, hand, 0.88), cuff)]
        return out
    return draw


# ── 무기 (오른손) ──

def weapon_part(kind):
    offset = {"staff": 150}.get(kind, 0)

    def draw(p, i):
        h = hands(p)[1]
        t = math.radians(p["wa"] + offset)
        d = (math.sin(t), 0.0, -math.cos(t))
        n = (math.cos(t), 0.0, math.sin(t))

        def at(k, side=0.0, nk=0.0):
            return (h[0] + d[0] * k + n[0] * nk, h[1] + side, h[2] + d[2] * k + n[2] * nk)
        if kind == "sword":
            return [cap("leather", at(-2.5), at(0.5), 1.0), cap("gold", at(1.2, -3.2), at(1.2, 3.2), 0.9),
                    cap("metal", at(1.8), at(16), 1.1, 0.6)]
        if kind == "staff":
            return [cap("wood", at(-12), at(14), 1.1), sph("wood", at(15.5), 2.0)]
        if kind == "mallet":
            return [cap("wood", at(-2), at(10), 0.9), cap("wood", at(11, nk=-3.5), at(11, nk=3.5), 3.0)]
        return [cap("dark", at(0), at(17), 0.8), sph("gold", at(-1.2), 1.6)]
    return draw


# ── 뒤로 눕기 (사망·피격) — 발밑을 축으로 Y축 회전 ──

def fall(lines, deg):
    if not deg:
        return lines
    a = math.radians(deg)
    ca, sa = math.cos(a), math.sin(a)
    dx, dz = 22 * sa, 8.5 * sa

    def rot(x, z):
        return x * ca - z * sa + dx, x * sa + z * ca + dz
    out = []
    for line in lines:
        w = line.split()
        kind, ramp, v = w[0], w[1], [float(x) for x in w[2:]]
        pts = {"sphere": [0], "ellipsoid": [0], "capsule": [0, 3], "cone": [0, 3], "box": [0]}[kind]
        for k in pts:
            v[k], v[k + 2] = rot(v[k], v[k + 2])
        if kind == "ellipsoid":
            rx, rz = v[3], v[5]
            v[3], v[5] = math.hypot(rx * ca, rz * sa), math.hypot(rx * sa, rz * ca)
        if kind == "box":
            v += [0.0] * (9 - len(v))
            v[8] += deg
        out.append(f"    {kind} {ramp} {' '.join(map(f, v))}")
    return out


# ── 파츠 표 ──

def L(n):
    return [n] * 8


BACK = (1, 2, 3)  # 등이 보이는 방향 (화면 오른위·위·왼위)
PARTS = [
    ("body", "몸", "body", None, L(0)),
    ("head_lantern", "등불", "head", lambda p, i: head_lantern(30 + p["bob"], i), L(6)),
    ("head_cage", "새장", "head", lambda p, i: head_cage(30 + p["bob"], i), L(6)),
    ("head_bell", "종", "head", lambda p, i: head_bell(30 + p["bob"], i), L(6)),
    ("head_candle", "촛대", "head", lambda p, i: head_candle(30 + p["bob"], i), L(6)),
    ("top_robe", "수도복", "Body", top_robe, L(4)),
    ("top_coat", "귀족 외투", "Body", top_coat, L(4)),
    ("top_rags", "넝마", "Body", top_rags, L(4)),
    ("top_traveler", "여행 외투", "Body", top_traveler, L(4)),
    ("top_plate", "판금", "Body", top_plate, L(4)),
    ("cape_plate", "판금 망토", "Body", cape_plate, [8 if k in BACK else -1 for k in range(8)]),
    ("legs_trousers", "바지", "Legs", legs_part("trousers"), L(2)),
    ("legs_travel", "여행 바지", "Legs", legs_part("travel"), L(2)),
    ("legs_rags", "해진 바지", "Legs", legs_part("rags", wraps="white"), L(2)),
    ("legs_plate", "정강이받이", "Legs", legs_part("metal", knee="metal"), L(2)),
    ("shoes_boots", "장화", "Shoes", shoes_part("dark", "boots"), L(3)),
    ("shoes_leather", "가죽 신", "Shoes", shoes_part("leather"), L(3)),
    ("shoes_sandals", "샌들", "Shoes", shoes_part("leather", "sandals"), L(3)),
    ("shoes_sabatons", "철화", "Shoes", shoes_part("metal", "sabatons"), L(3)),
    ("shoes_wraps", "감은 천", "Shoes", shoes_part("white", "wraps"), L(3)),
    ("gloves_white", "흰 장갑", "Hand", gloves_part("white"), L(5)),
    ("gloves_leather", "가죽 장갑", "Hand", gloves_part("leather"), L(5)),
    ("gloves_gauntlet", "건틀릿", "Hand", gloves_part("metal", cuff=3.3), L(5)),
    ("weapon_sword", "장검", "Weapon", weapon_part("sword"), L(7)),
    ("weapon_staff", "지팡이", "Weapon", weapon_part("staff"), L(7)),
    ("weapon_mallet", "나무 망치", "Weapon", weapon_part("mallet"), L(7)),
    ("weapon_cane", "지팡이칼", "Weapon", weapon_part("cane"), L(7)),
]
# 머리 사물의 시트 광원 — (원점에서 위로 모형 높이, 색, 반지름 m, 세기, 깜빡임)
LIGHTS = {"head_lantern": (38, "#ffb45a", 5.5, 1.5, 0.25), "head_candle": (51, "#ffc070", 4.5, 1.3, 0.3),
          "head_cage": (37.5, "#8fc8ff", 3.5, 1.1, 0.15)}


def part_canvas(key, draw, layer):
    frames = {}
    used = []
    for clip, poses in CLIPS.items():
        built = []
        for i, p in enumerate(poses):
            own = body(p) if draw is None else draw(p, i)
            occ = [] if draw is None else [ln.replace(f" {ln.split()[1]} ", f" {OCC} ", 1) for ln in body(p)]
            built.append((fall(occ, p["fall"]), fall(own, p["fall"])))
            for ln in own:
                r = ln.split()[1]
                if r not in used:
                    used.append(r)
        frames[clip] = built
    keys = iter(POOL)
    ramp_keys = {r: "".join(next(keys) for _ in range(5)) for r in used}
    pal = ["palette"]
    for r, k in ramp_keys.items():
        base, step, hue = RAMPS[r]
        pal.append(f"    ramp {r} {k} from {base} at 1 step {step} hue {hue}")
    glow = "".join(ramp_keys[r] for r in GLOW if r in ramp_keys)
    pal += ["    Z #120c14", *([f"    glow {glow}"] if glow else []), "end"]
    rim = [k[j] + k[j - 1] for r, k in ramp_keys.items() if r not in GLOW for j in range(1, 5)]
    sel = [c + k[-1] for k in ramp_keys.values() for c in k]
    lines = ["canvas 1", f"cell {CELL[0]} {CELL[1]}", "",
             f"// grim 종이 인형 8방향 파츠 {key} (고도 {PITCH}°) — tools/grim_iso_paperdoll.py 가 만든다.", "", *pal, ""]
    for clip, built in frames.items():
        for k in range(8):
            for i, (occ, own) in enumerate(built):
                lines += [f"frame {clip}_{k}_{i}",
                          f"    model {45 * k} {PITCH} {ORIGIN[0]} {ORIGIN[1]} smooth 1.5 contour 3 scale {SCALE}",
                          *["    " + x for x in occ + own], "    end",
                          "    outline Z", "    rim Z -1 -1 " + " ".join(rim), "    selout Z " + " ".join(sel),
                          "end", ""]
    lines += ["sheet", "    directions 8", "    tinted false", "    pixels_per_meter 32",
              "    layer " + " ".join(map(str, layer))]
    if key in LIGHTS:
        z, colour, radius, intensity, flicker = LIGHTS[key]
        y = ORIGIN[1] - z * math.cos(math.radians(PITCH)) * SCALE
        lines.append(f"    light {ORIGIN[0]} {f(y)} {colour} {radius} {intensity} {flicker}")
    for clip, poses in CLIPS.items():
        mode = "loop" if clip in LOOPING else "once"
        lines.append(f"    clip {clip.capitalize()} {CLIP_MS[clip]} {mode}")
        for k in range(8):
            lines.append("        row " + " ".join(f"{clip}_{k}_{i}" for i in range(len(poses))))
        lines.append("    end")
    lines += ["end", "", "output", f"    image {key}.png", f"    sheet {key}.sheet.ron", "end", ""]
    return "\n".join(lines)


def main():
    want = next((a.split("=", 1)[1] for a in sys.argv if a.startswith("--print=")), None)
    if want:
        part = next(p for p in PARTS if p[0] == want)
        sys.stdout.write(part_canvas(part[0], part[3], part[4]))
        return
    if not WC.exists():
        sys.exit(f"{WC} 가 없다 — 먼저 `cargo build --release --no-default-features`")
    OUT.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        for key, _, _, draw, layer in PARTS:
            src = Path(tmp) / f"{key}.canvas"
            src.write_text(part_canvas(key, draw, layer), encoding="utf-8", newline="\n")
            r = subprocess.run([str(WC), "build", str(src), "--out", str(OUT)], capture_output=True, text=True)
            if r.returncode:
                sys.exit(f"{key}: {r.stderr}")
    print(f"{OUT} — 파츠 {len(PARTS)}장")


if __name__ == "__main__":
    if not sys.flags.utf8_mode:
        os.environ["PYTHONUTF8"] = "1"
        sys.exit(subprocess.run([sys.executable, "-X", "utf8", *sys.argv]).returncode)
    main()
