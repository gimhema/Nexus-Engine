"""아이소메트릭 지형 그림 — 2:1 마름모 바닥(`iso_ground`) + 3D 모형 소품(`iso_props`) 두 장 (WorldEditor terrain.ron 의 타일셋).

    python3 tools/iso_terrain.py            # sprites/iso_ground.canvas · iso_props.canvas 를 쓴다 (생성기를 고친다)
    python3 tools/iso_terrain.py --print    # 쓰지 않고 출력
    worldcanvas build sprites/iso_ground.canvas   # → WorldEditor/projects/demo/assets/worldcanvas/iso_ground.png, 그림마다 px 출력

바닥: 풀·흙길·돌바닥·물 / 눈·눈 발자국·눈길·벽돌 / 가장자리 45장 — 흙길·눈길의 변을 풀·눈이 들쭉날쭉 덮고(`edged`),
벽돌은 연석을 두른다. 마스크 비트 1 = -X · 2 = +X · 4 = -Y · 8 = +Y 쪽 이웃이 다른 바닥. 들쭉날쭉함(`wave`)은 칸 경계에서
같은 값이라 이웃 칸과 이어진다. 칠할 때 이웃을 보고 마스크를 고른다(시범 존 생성기가 그렇게 한다).

규약 (WorldEditor terrain.rs 「아이소메트릭 그림」):
- 아이소 존은 칸 크기 √2 m, 그림은 32px/m — 칸 하나가 **64×32px 마름모**로 빈틈 없이 맞물린다.
  마름모는 픽셀 중심이 |dx|/32 + |dy|/16 < 1 인 칸만 칠한다 — 이웃 타일과 겹치지도 비지도 않는다.
- 바닥 무늬는 3px 이하 작은 것만 — 큰 무늬는 타일마다 반복되어 격자가 드러난다. 변형 여럿을 섞어 칠한다.
- 소품은 3D 모형(`model`)을 방향 315°(모형 +X = 월드 +X = 화면 오른쪽 아래)·고도 30° 로 찍는다.
  모형 1 = 1픽셀, 원점 = 발 위치. terrain.ron 의 `foot` 은 그림 아래끝에서 원점까지의 픽셀이다 (이 생성기가 출력한다).
  칸 하나는 모형 45.25 (= √2 m × 32px/m).
"""
import math
import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from iso8 import cap, ell, f, sph  # noqa: E402
from iso_objhead import cone  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
TW, TH = 64, 32
TILE = 45.25  # 칸 하나의 모형 길이

# ── 바닥 팔레트 (밝은 것부터 아님 — 이름으로 쓴다) ──
GROUND = {
    "a": "#2c5428", "b": "#3a6d31", "c": "#4b8538", "d": "#62a043", "e": "#84bc52", "f": "#b2d66e",
    "1": "#f4f0e2", "2": "#f2d25a", "3": "#d878a8",
    "h": "#46301f", "i": "#664730", "j": "#835f3b", "k": "#a0794c", "l": "#bc9562",
    "m": "#6e6c76", "n": "#9a98a2", "o": "#c6c4cc",
    "p": "#46444e", "q": "#76747e", "r": "#8c8a94", "s": "#a6a4ae", "t": "#c6c4cc",
    "u": "#1c3768", "v": "#264b86", "w": "#3062a0", "x": "#4a82bc", "y": "#8cc2e6", "z": "#dcf2ff",
    # 눈 — 흰 A · B 바탕 · C · D 그늘 · E 깊은 그늘 · F 반짝임 · U 발자국 그늘
    "A": "#f6f9ff", "B": "#e4ecf7", "C": "#ccd8ea", "D": "#a8b8d2", "E": "#8496b6", "F": "#ffffff", "U": "#b4c2da",
    # 눈길 (밟힌 진창)
    "G": "#8a8478", "H": "#a29c90", "I": "#6e675c", "J": "#bcb8b0",
    # 벽돌 — K 그늘 · L · M 바탕 · N 밝음 · O 빛받이 · P/Q 줄눈
    "K": "#6e2a22", "L": "#94402e", "M": "#b45a3e", "N": "#cc7650", "O": "#e09a70", "P": "#5a5048", "Q": "#8a7e70",
    # 연석 — R 윗면 · S 옆면 · T 바깥선
    "R": "#c2c0c8", "S": "#9a98a2", "T": "#6a6870",
    # 동굴 — 4 가장 어두움 · 5 바탕 · 6 · 7 밝은 돌 · 8 이끼 · 9 빛나는 결정
    "4": "#211d27", "5": "#332e3b", "6": "#463f50", "7": "#5e5668", "8": "#3e5c3a", "9": "#8ad0e8",
}


def inside(x, y):
    return abs(x + 0.5 - TW / 2) / (TW / 2) + abs(y + 0.5 - TH / 2) / (TH / 2) < 1


def iso_uv(x, y):
    """마름모 안 좌표 → 월드 축 좌표 (0~1, 0~1). 월드 +X 는 화면 오른쪽 아래, +Y 는 오른쪽 위."""
    a = (x + 0.5 - TW / 2) / (TW / 2)
    b = (y + 0.5 - TH / 2) / (TH / 2)
    return (a + b + 1) / 2, (a - b + 1) / 2


def blank():
    return [[None] * TW for _ in range(TH)]


def fill(g, key):
    for y in range(TH):
        for x in range(TW):
            if inside(x, y):
                g[y][x] = key


def put(g, x, y, key):
    if 0 <= x < TW and 0 <= y < TH and inside(x, y):
        g[y][x] = key


def speckle(g, rng, frm, to, share):
    for y in range(TH):
        for x in range(TW):
            if g[y][x] == frm and rng.random() < share:
                g[y][x] = to


def clumps(g, rng, base, key, n, rmin=1.5, rmax=3.2):
    """작은 무더기 — 납작한(2:1) 타원. 점 잡음 대신 덩어리로 결을 낸다."""
    for _ in range(n):
        cx, cy = rng.uniform(4, TW - 4), rng.uniform(3, TH - 3)
        r = rng.uniform(rmin, rmax)
        for y in range(TH):
            for x in range(TW):
                if g[y][x] == base and ((x - cx) / r) ** 2 + ((y - cy) / (r * 0.55)) ** 2 < 1:
                    g[y][x] = key


def grass(seed, flowers=0):
    rng = random.Random(seed)
    g = blank()
    fill(g, "c")
    clumps(g, rng, "c", "b", 7)
    clumps(g, rng, "c", "d", 9)
    speckle(g, rng, "c", "d", 0.03)
    speckle(g, rng, "c", "b", 0.02)
    # 풀포기 — 가운데가 밝고 아래에 그늘
    for _ in range(12):
        x, y = rng.randrange(4, TW - 4), rng.randrange(3, TH - 3)
        if not inside(x, y):
            continue
        put(g, x, y, "f" if rng.random() < 0.35 else "e")
        put(g, x - 1, y + 1, "d")
        put(g, x + 1, y + 1, "d")
        put(g, x, y + 1, "a")
    for _ in range(flowers):
        x, y = rng.randrange(6, TW - 6), rng.randrange(4, TH - 4)
        if inside(x, y):
            put(g, x, y, rng.choice("123"))
            put(g, x, y + 1, "a")
    return g


def dirt(seed):
    rng = random.Random(seed)
    g = blank()
    fill(g, "j")
    clumps(g, rng, "j", "i", 6)
    clumps(g, rng, "j", "k", 6)
    speckle(g, rng, "j", "i", 0.03)
    speckle(g, rng, "j", "k", 0.03)
    for _ in range(6):  # 자갈 — 왼쪽 위가 밝고 오른쪽 아래에 그늘
        x, y = rng.randrange(6, TW - 6), rng.randrange(4, TH - 4)
        if inside(x, y) and inside(x + 1, y + 1):
            put(g, x, y, "o")
            put(g, x + 1, y, "n")
            put(g, x + 1, y + 1, "h")
            put(g, x, y + 1, "m")
    return g


def stone(seed):
    """2×2 돌 판 — 월드 축을 따라 줄눈, 판마다 왼쪽 위 테두리가 밝다."""
    rng = random.Random(seed)
    g = blank()
    shade = {}
    for y in range(TH):
        for x in range(TW):
            if not inside(x, y):
                continue
            u, v = iso_uv(x, y)
            cu, cv = int(u * 2), int(v * 2)
            fu, fv = u * 2 - cu, v * 2 - cv
            key = shade.setdefault((cu, cv), rng.choice("rrs"))
            if fu < 0.07 or fv < 0.07:
                key = "p"                       # 줄눈 (위쪽·왼쪽 변만 — 이웃 타일이 나머지를 그린다)
            elif fu < 0.16 or fv > 0.86:
                key = "t" if fu < 0.16 and fv > 0.5 else ("s" if fu < 0.16 else "q")
            elif fv < 0.16:
                key = "s"
            elif fu > 0.86:
                key = "q"
            g[y][x] = key
    speckle(g, rng, "r", "q", 0.05)
    speckle(g, rng, "s", "r", 0.05)
    return g


def water(seed):
    rng = random.Random(seed)
    g = blank()
    fill(g, "w")
    speckle(g, rng, "w", "v", 0.10)
    for _ in range(6):  # 물결 — 가로 짧은 선
        x, y = rng.randrange(8, TW - 12), rng.randrange(5, TH - 5)
        n = rng.choice((3, 4, 5))
        for k in range(n):
            put(g, x + k, y, "y" if 0 < k < n - 1 else "x")
        put(g, x + 1, y + 1, "v")
        if rng.random() < 0.3:
            put(g, x + n // 2, y, "z")
    return g


GROUNDS = [("grass1", "풀", grass(11)), ("grass2", "풀 2", grass(23)), ("grass3", "풀 3", grass(37)),
           ("grass_flower", "꽃밭", grass(51, flowers=9)), ("dirt1", "흙길", dirt(5)), ("dirt2", "흙길 2", dirt(9)),
           ("stone", "돌바닥", stone(3)), ("water", "물", water(7))]


# ── 설원 · 도심 ──

def snow(seed, prints=False):
    rng = random.Random(seed)
    g = blank()
    fill(g, "B")
    clumps(g, rng, "B", "A", 9, 1.8, 3.6)
    clumps(g, rng, "B", "C", 6, 1.4, 2.8)
    speckle(g, rng, "B", "C", 0.02)
    for _ in range(10):                      # 반짝임 — 흰 점 아래에 옅은 그늘
        x, y = rng.randrange(4, TW - 4), rng.randrange(3, TH - 3)
        if inside(x, y):
            put(g, x, y, "F")
            put(g, x, y + 1, "C")
    if prints:                                # 발자국 — 월드 X 를 따라 비스듬히
        for k in range(5):
            u, v = 0.12 + k * 0.18, 0.42 + (0.08 if k % 2 else -0.08)
            a, b = (u + v) - 1, (u - v)
            x, y = int(TW / 2 + a * TW / 2), int(TH / 2 + b * TH / 2)
            for dx in (0, 1):
                put(g, x + dx, y, "D")
            put(g, x, y + 1, "U")
    return g


def slush(seed):
    rng = random.Random(seed)
    g = blank()
    fill(g, "H")
    clumps(g, rng, "H", "G", 7)
    clumps(g, rng, "H", "J", 5, 1.2, 2.4)
    speckle(g, rng, "H", "I", 0.04)
    return g


def brick(seed, mossy=False):
    """월드 X 를 따라 엇갈려 쌓은 벽돌 — 줄눈은 한쪽 변만, 빛 쪽(왼쪽 위) 모서리가 밝다."""
    rng = random.Random(seed)
    g = blank()
    tone = {}
    for y in range(TH):
        for x in range(TW):
            if not inside(x, y):
                continue
            u, v = iso_uv(x, y)
            row = int(v * 6)
            uu = u * 3 + (0.5 if row % 2 else 0.0)
            col = int(uu)
            fu, fv = uu - col, v * 6 - row
            base = tone.setdefault((row, col % 3), rng.choice("MMLN"))
            if fu < 0.09 or fv < 0.14:
                key = "P"
            elif fu < 0.2:
                key = "O" if base == "N" else "N"
            elif fv > 0.84:
                key = "N" if base != "L" else "M"
            elif fv < 0.26 or fu > 0.9:
                key = "K" if base == "L" else "L"
            else:
                key = base
            g[y][x] = key
    speckle(g, rng, "P", "Q", 0.25)
    if mossy:
        speckle(g, rng, "P", "b", 0.18)
        speckle(g, rng, "M", "K", 0.03)
    return g


def cave(seed, moss=False, crystals=False):
    """동굴 바닥 — 어두운 바위에 금 간 결, 자갈. `moss` 이끼 무더기, `crystals` 빛나는 결정 조각."""
    rng = random.Random(seed)
    g = blank()
    fill(g, "5")
    clumps(g, rng, "5", "4", 6, 1.6, 3.4)
    clumps(g, rng, "5", "6", 7, 1.4, 3.0)
    speckle(g, rng, "5", "6", 0.04)
    for _ in range(3):  # 금 — 월드 X·Y 를 따라 짧게 꺾인다
        x, y = rng.randrange(10, TW - 14), rng.randrange(6, TH - 8)
        for k in range(rng.choice((4, 5, 6))):
            put(g, x + 2 * k, y + k // 2, "4")
            put(g, x + 2 * k + 1, y + k // 2, "4")
    for _ in range(5):  # 자갈 — 왼쪽 위가 밝고 오른쪽 아래에 그늘
        x, y = rng.randrange(6, TW - 6), rng.randrange(4, TH - 4)
        if inside(x, y) and inside(x + 1, y + 1):
            put(g, x, y, "7")
            put(g, x + 1, y, "6")
            put(g, x + 1, y + 1, "4")
    if moss:
        clumps(g, rng, "5", "8", 6, 1.8, 3.6)
        clumps(g, rng, "6", "8", 3, 1.4, 2.6)
    if crystals:
        for _ in range(3):
            x, y = rng.randrange(8, TW - 8), rng.randrange(5, TH - 6)
            if inside(x, y) and inside(x, y + 2):
                put(g, x, y, "9")
                put(g, x, y + 1, "9")
                put(g, x + 1, y + 1, "y")
                put(g, x, y + 2, "6")
    return g


SIDES = (1, 2, 4, 8)  # -X · +X · -Y · +Y 쪽 이웃이 다른 바닥


def wave(t, side):
    """변을 따라 들쭉날쭉한 정도 — 칸 경계(0·1)에서 같은 값이라 이웃 칸과 이어진다."""
    ph = {1: 0.3, 2: 1.7, 4: 2.9, 8: 4.1}[side]
    return 0.6 * math.sin(2 * math.pi * 2 * t + ph) + 0.4 * math.sin(2 * math.pi * 3 * t + ph * 1.7)


def edged(base, over, mask, depth, rim=None, curb=None):
    """`base` 바닥의 `mask` 쪽 변을 `over` 그림이 들쭉날쭉 덮는다(풀·눈). `rim` 은 경계 바로 안쪽의 그늘 색.
    `curb` 가 있으면 들쭉날쭉 대신 곧은 연석 (밝은 윗면 · 어두운 바깥선)."""
    g = [row[:] for row in base]
    for y in range(TH):
        for x in range(TW):
            if not inside(x, y):
                continue
            u, v = iso_uv(x, y)
            for side in SIDES:
                if not mask & side:
                    continue
                d, t = {1: (u, v), 2: (1 - u, v), 4: (v, u), 8: (1 - v, u)}[side]
                if curb:
                    if d < depth * 0.35:
                        g[y][x] = curb[2]
                    elif d < depth:
                        g[y][x] = curb[0] if side in (1, 8) else curb[1]
                    elif d < depth + 0.05 and rim:
                        g[y][x] = rim
                    continue
                edge = depth + 0.05 * wave(t, side)
                if d < edge:
                    g[y][x] = over[y][x]
                elif d < edge + 0.045 and rim and g[y][x] != over[y][x]:
                    g[y][x] = rim
    return g


EDGE_SETS = [  # (키 접두, 이름, 바탕, 덮는 그림, 깊이, 그늘, 연석)
    ("dirt_e", "흙길 가장자리", dirt(5), grass(23), 0.2, "i", None),
    ("slush_e", "눈길 가장자리", slush(13), snow(17), 0.22, "I", None),
    ("brick_e", "벽돌 연석", brick(19), None, 0.13, "K", ("R", "S", "T")),
    # 월드 생성 — 초원 슬롯과 설원 슬롯이 맞닿은 변. 풀 칸의 그 변을 눈이 덮는다 (79~93, WorldEditor worldgen.ron seams).
    ("grass_snow_e", "풀 눈 경계", grass(23), snow(17), 0.32, None, None),
]
GROUNDS += [("snow1", "눈", snow(17)), ("snow2", "눈 2", snow(29)), ("snow3", "눈 발자국", snow(41, prints=True)),
            ("brick1", "벽돌", brick(19)), ("brick2", "벽돌 (이끼)", brick(31, mossy=True)), ("slush", "눈길", slush(13))]
for key, name, base, over, depth, rim, curb in EDGE_SETS:
    for mask in range(1, 16):
        GROUNDS.append((f"{key}{mask}", f"{name} {mask}", edged(base, over, mask, depth, rim, curb)))
# 번호 — 20~27 은 처음 판 그대로, 28~33 설원·도심, 34~93 가장자리 (마스크 1~15 순)
GROUND_IDS = {k: 20 + i for i, (k, *_) in enumerate(GROUNDS)}
# 1000~ — 넓힌 지면 번호 구간 (WorldEditor terrain.rs GROUND_IDS). 새 지형은 여기에 붙인다.
WIDE_GROUNDS = [("cave1", "동굴 바닥", cave(61)), ("cave2", "동굴 바닥 2", cave(67)),
                ("cave_moss", "동굴 이끼", cave(71, moss=True)), ("cave_crystal", "동굴 결정", cave(79, crystals=True))]
GROUND_IDS.update({k: 1000 + i for i, (k, *_) in enumerate(WIDE_GROUNDS)})
GROUNDS += WIDE_GROUNDS


def grid_text(name, g):
    rows = ["".join(c or "." for c in row) for row in g]
    return [f"part {name} {TW} {TH}", "    grid", *["        " + r for r in rows], "    end", "end", ""]


# ── 소품 (3D 모형) ──

PROP_RAMPS = {
    "bark": ("#7a5434", 0.09, 7), "leaf": ("#4e9040", 0.10, 10), "pine": ("#2f7448", 0.09, 10),
    "rock": ("#8c8a92", 0.10, 6), "plaster": ("#e6dac0", 0.07, 6), "timber": ("#6a4630", 0.09, 7),
    "roof": ("#b4483a", 0.09, 9), "wood": ("#a87c4c", 0.09, 7), "metal": ("#8e98a8", 0.10, 6),
    "glass": ("#ffc060", 0.08, 8), "dark": ("#3a3036", 0.07, 6), "snow": ("#eef4fc", 0.06, 6),
    "brickw": ("#a8503a", 0.09, 8), "slate": ("#4e5668", 0.09, 7), "stone": ("#aaa8b2", 0.09, 6),
    "water": ("#5a8cc4", 0.09, 8), "cliff": ("#8c7c68", 0.10, 7),
}
GLOW = ("glass",)
OUTLINE = "_"
POOL = [chr(c) for c in range(33, 127) if chr(c) not in ".~/#=" + OUTLINE]
YAW, PITCH = 315, 30
H = TILE / 2  # 칸 반 길이


def box(ramp, c, h, rot=0, rnd=0, tilt=0):
    return f"    box {ramp} {' '.join(map(f, (*c, *h, rot, rnd, tilt)))}"


def oak():
    return [cone("bark", (0, 0, 0), (0, 0, 46), 6.5, 4.2),
            cap("bark", (0, 0, 34), (8, -4, 50), 2.4), cap("bark", (0, 0, 36), (-7, 5, 52), 2.2),
            ell("leaf", (0, 0, 66), (27, 27, 21)), ell("leaf", (-9, 10, 80), (17, 17, 14)),
            ell("leaf", (10, -8, 78), (16, 16, 13)), ell("leaf", (3, 2, 92), (13, 13, 10)),
            ell("leaf", (14, 10, 64), (12, 12, 10))]


TIERS = ((16, 46, 22, 9), (38, 66, 17, 6), (58, 86, 12, 2))


def pine(snowy=False):
    out = [cone("bark", (0, 0, 0), (0, 0, 22), 5.0, 3.6)]
    for z0, z1, r0, r1 in TIERS:
        out.append(cone("pine", (0, 0, z0), (0, 0, z1), r0, r1))
        if snowy:  # 단마다 위쪽 절반을 눈이 덮는다
            zm = (z0 + z1) / 2
            rm = r0 + (r1 - r0) * 0.5
            out.append(cone("snow", (0, 0, zm), (0, 0, z1 + 0.6), rm + 0.8, max(r1 - 0.4, 0.8)))
    out.append(sph("snow" if snowy else "pine", (0, 0, 88), 2.5))
    return out


def roof_panels(ramp, w, ridge_z, hz, snowcap=False):
    out = [box(ramp, (0, -26, ridge_z - 24), (2.2, w + 6, hz), 90, 0.6, -55),
           box(ramp, (0, 26, ridge_z - 24), (2.2, w + 6, hz), 90, 0.6, 55),
           cap(ramp, (-(w + 6), 0, ridge_z - 6), (w + 6, 0, ridge_z - 6), 2.6)]
    if snowcap:  # 슬레이트 위에 눈 — 처마 쪽은 슬레이트가 드러난다
        out += [box("snow", (0, -21, ridge_z - 19.5), (2.4, w + 5, hz - 7), 90, 0.8, -55),
                box("snow", (0, 21, ridge_z - 19.5), (2.4, w + 5, hz - 7), 90, 0.8, 55),
                cap("snow", (-(w + 5), 0, ridge_z - 4.8), (w + 5, 0, ridge_z - 4.8), 3.0)]
    return out


def house(roof="roof", snowy=False):
    w = TILE  # 2×2 칸
    out = [box("plaster", (0, 0, 28), (w - 2, w - 2, 28), rnd=1)]
    for x in (-(w - 2), w - 2):
        for y in (-(w - 2), w - 2):
            out.append(box("timber", (x, y, 28), (2.2, 2.2, 28)))
    out += [box("timber", (0, -(w - 1.6), 54), (w, 1.6, 2)), box("timber", (w - 1.6, 0, 54), (1.6, w, 2)),
            box("timber", (0, -(w - 1.6), 2), (w, 1.6, 2)), box("timber", (w - 1.6, 0, 2), (1.6, w, 2))]
    out += [box("wood", (w - 1.2, 8, 16), (1.6, 8, 16)), sph("metal", (w + 0.6, 2.5, 16), 1.2),
            box("glass" if snowy else "dark", (14, -(w - 1.2), 34), (7, 1.6, 7)),
            box("timber", (14, -(w - 0.6), 26), (8.5, 1.8, 1.2)),
            box("dark", (-16, -(w - 1.2), 34), (7, 1.6, 7))]
    out += [box("plaster", (0, 0, 64), (w - 2, 22, 8)), box("plaster", (0, 0, 74), (w - 2, 11, 6))]
    out += roof_panels(roof, w, 96, 34, snowcap=snowy)
    out += [box("rock", (-20, 18, 92), (5, 5, 16), rnd=0.8)]
    if snowy:
        out.append(ell("snow", (-20, 18, 108.5), (5.6, 5.6, 1.6)))
    return out


def townhouse():
    """벽돌 2층 집 — 슬레이트 지붕에 눈, 창 둘씩 두 줄 (밤에 불이 켜진다)."""
    w = TILE
    out = [box("brickw", (0, 0, 40), (w - 2, w - 2, 40), rnd=0.8),
           box("stone", (0, 0, 2), (w, w, 2), rnd=0.6), box("stone", (0, 0, 41), (w - 1, w - 1, 1.4))]
    for zc in (22, 58):
        for yy in (-14, 14):
            out += [box("glass", (w - 1.2, yy, zc), (1.6, 5.5, 7)), box("stone", (w - 0.4, yy, zc - 8), (2.2, 6.5, 1.2))]
        for xx in (-16, 16):
            out += [box("glass", (xx, -(w - 1.2), zc), (5.5, 1.6, 7)), box("stone", (xx, -(w - 0.4), zc - 8), (6.5, 2.2, 1.2))]
    out += [box("wood", (w - 1.0, 0, 12), (1.8, 6.5, 12)), box("stone", (w + 1.5, 0, 1.5), (3, 8, 1.5))]
    out += [box("brickw", (0, 0, 86), (w - 2, 22, 8)), box("brickw", (0, 0, 96), (w - 2, 11, 6))]
    out += roof_panels("slate", w, 118, 34, snowcap=True)
    out += [box("brickw", (18, 20, 118), (5, 5, 18), rnd=0.6), ell("snow", (18, 20, 136.5), (5.6, 5.6, 1.6))]
    return out


def fence(axis):
    out = []
    for k in (-H + 3, 3):
        p = (k, 0) if axis == "x" else (0, k)
        out += [box("wood", (*p, 14), (2.4, 2.4, 14), rnd=0.6), sph("wood", (*p, 29), 2.4)]
    half = (H, 1.2, 1.6) if axis == "x" else (1.2, H, 1.6)
    out += [box("wood", (0, 0, 21), half, rnd=0.4), box("wood", (0, 0, 10), half, rnd=0.4)]
    return out


def rock(snowy=False):
    out = [ell("rock", (0, 0, 7), (16, 13, 10)), ell("rock", (8, 6, 4), (9, 8, 6)), ell("rock", (-6, -7, 5), (8, 7, 6))]
    if snowy:
        out += [ell("snow", (-1, 1, 13.5), (12, 9.5, 4)), ell("snow", (8, 6, 8.5), (6, 5, 2.2))]
    return out


def bush():
    return [ell("leaf", (0, 0, 10), (16, 15, 12)), ell("leaf", (-6, 6, 15), (10, 10, 9)),
            ell("leaf", (7, -5, 14), (9, 9, 8)), sph("roof", (9, -9, 16), 1.6), sph("roof", (-3, -12, 12), 1.5)]


LAMP_GLASS = (11, 0, 56.5)


def lamp():
    return [cone("dark", (0, 0, 0), (0, 0, 4), 6, 5), cap("metal", (0, 0, 2), (0, 0, 70), 1.6),
            cap("metal", (0, 0, 66), (9, 0, 70), 1.2),
            box("metal", (11, 0, 63), (4.6, 4.6, 1.2)), box("glass", LAMP_GLASS, (3.8, 3.8, 5.6)),
            cone("metal", (11, 0, 63), (11, 0, 68), 5.2, 1.0)]


def crate():
    return [box("wood", (0, 0, 11), (11, 11, 11), rnd=0.8),
            box("timber", (11, 0, 11), (0.8, 11.4, 11.4)), box("timber", (0, -11, 11), (11.4, 0.8, 11.4))]


def barrel():
    return [cone("wood", (0, 0, 0), (0, 0, 12), 9, 10.5), cone("wood", (0, 0, 12), (0, 0, 24), 10.5, 9),
            ell("metal", (0, 0, 4), (9.6, 9.6, 1.0)), ell("metal", (0, 0, 20), (9.6, 9.6, 1.0)),
            ell("dark", (0, 0, 24), (8, 8, 0.6))]


def snowman():
    return [sph("snow", (0, 0, 10), 11), sph("snow", (0, 0, 25), 8), sph("snow", (0, 0, 37.5), 6),
            ell("roof", (0, 0, 31.5), (6.6, 6.6, 1.6)), cap("roof", (4, 4, 31), (6, 7, 24), 1.4, 1.0),
            cone("glass", (5.5, 0, 37.5), (11.5, 0, 36.5), 1.3, 0.2),
            sph("dark", (5.0, 2.3, 39.5), 0.9), sph("dark", (5.0, -2.3, 39.5), 0.9),
            sph("dark", (7.6, 0, 26), 0.9), sph("dark", (7.8, 0, 22), 0.9),
            cap("bark", (0, 7, 26), (2, 15, 31), 0.8), cap("bark", (0, -7, 26), (1, -14, 32), 0.8),
            cone("dark", (0, 0, 42.5), (0, 0, 49), 5.2, 4.4), ell("dark", (0, 0, 42.8), (7.2, 7.2, 0.8))]


def fountain():
    return [cone("stone", (0, 0, 0), (0, 0, 9), 31, 29), ell("water", (0, 0, 8.4), (25.5, 25.5, 1.4)),
            cone("stone", (0, 0, 8), (0, 0, 27), 4.2, 3.2), cone("stone", (0, 0, 26), (0, 0, 31), 10, 12.5),
            ell("water", (0, 0, 30.6), (10, 10, 1.0)), sph("stone", (0, 0, 33), 2.4),
            cap("water", (0, 0, 33), (0, 0, 40), 1.0, 0.4)]


def bench():
    return [box("wood", (0, 0, 9), (7, 18, 1.2), rnd=0.4), box("wood", (-6.5, 0, 16), (1.0, 18, 4.5), rnd=0.4, tilt=12),
            box("metal", (0, 15, 4.5), (6, 1.0, 4.5)), box("metal", (0, -15, 4.5), (6, 1.0, 4.5))]


# ── 절벽·계단 (WorldEditor terrain.rs 「높이」) ──
# 한 레벨 = 2/√3 m = 모형 36.95 (아이소에서 32px). 절벽 조각은 원점이 높은 칸 변의 가운데 바닥이고, 화면 쪽을 보는 면만 있다 —
# 면 0 은 +X 를 본다(높은 칸이 -X 쪽, 월드 +X = 화면 오른쪽 아래), 면 1 은 -Y 를 본다(높은 칸이 +Y 쪽).
LEVEL = 36.95


def _swap(lines, face):
    """도형은 -X 를 보는 벽으로 짓는다. 면 0(+X)은 X 를 뒤집고, 면 1(-Y)은 X↔Y 를 바꾼다."""
    out = []
    for line in lines:
        w = line.split()
        kind, ramp, n = w[0], w[1], [float(v) for v in w[2:]]
        if face == 0:
            for k in {"sphere": [0], "ellipsoid": [0], "capsule": [0, 3], "cone": [0, 3], "box": [0]}[kind]:
                n[k] = -n[k]
            out.append(f"    {kind} {ramp} {' '.join(map(f, n))}")
            continue
        for k in {"sphere": [0], "ellipsoid": [0, 3], "capsule": [0, 3], "cone": [0, 3], "box": [0, 3]}[kind]:
            n[k], n[k + 1] = n[k + 1], n[k]
        if kind == "box" and len(n) > 8 and n[8]:
            n[6] = (n[6] or 0) + 90          # 기울인 상자는 회전으로 (지금 절벽에는 없다)
        out.append(f"    {kind} {ramp} {' '.join(map(f, n))}")
    return out


def cliff(face, lip=None):
    """바위벽 한 레벨 — 면 0 은 +X, 면 1 은 -Y 를 본다. `lip` 이면 맨 위를 풀/눈이 덮는다."""
    rng = random.Random(70 + face)
    out = [box("cliff", (4, 0, LEVEL / 2), (4, H, LEVEL / 2), rnd=1.5)]
    for _ in range(9):  # 울퉁불퉁한 바위 덩이 — 화면 쪽(-X)으로 조금 튀어나온다
        y, z = rng.uniform(-H + 4, H - 4), rng.uniform(5, LEVEL - 6)
        out.append(ell("cliff", (1.2, y, z), (3.2, rng.uniform(4, 7), rng.uniform(3.5, 6))))
    for _ in range(3):  # 갈라진 틈
        y = rng.uniform(-H + 6, H - 6)
        out.append(cap("dark", (-0.6, y, rng.uniform(4, 12)), (-0.6, y + rng.uniform(-3, 3), rng.uniform(20, 30)), 0.7))
    if lip:
        out += [cap(lip, (-1.0, -H, LEVEL - 0.5), (-1.0, H, LEVEL - 0.5), 3.2),
                cap(lip, (3.0, -H, LEVEL + 0.8), (3.0, H, LEVEL + 0.8), 3.0)]
        for _ in range(5):  # 늘어진 풀·눈 덩이
            y = rng.uniform(-H + 3, H - 3)
            out.append(ell(lip, (-1.6, y, LEVEL - 4), (2.4, rng.uniform(2.5, 4), rng.uniform(2.5, 4.5))))
    return _swap(out, face)


def stairs(direction):
    """경사로 칸 하나를 덮는 돌계단 — 원점은 칸 가운데 바닥. 방향 0 +X · 1 +Y · 2 -X · 3 -Y 로 오른다."""
    out = []
    n = 4
    for k in range(n):
        x = -H + (k + 0.5) * (2 * H / n)
        top = (k + 1) * LEVEL / n
        out += [box("stone", (x, 0, top / 2), (H / n, H - 1, top / 2), rnd=0.6),
                box("cliff", (x, 0, top - 1.2), (H / n - 0.6, H - 0.4, 1.2), rnd=0.4)]
    if direction in (1, 3):
        out = _swap(out, 1)
    if direction in (2, 3):  # 반대 방향 — 오르는 축을 뒤집는다
        flipped = []
        for line in out:
            w = line.split()
            kind, ramp, v = w[0], w[1], [float(x) for x in w[2:]]
            axis = 0 if direction == 2 else 1
            for k in {"sphere": [0], "ellipsoid": [0], "capsule": [0, 3], "cone": [0, 3], "box": [0]}[kind]:
                v[k + axis] = -v[k + axis]
            flipped.append(f"    {kind} {ramp} {' '.join(map(f, v))}")
        out = flipped
    return out


CLIFF_PROPS = [("cliff_top_x", "절벽 위 (+X)", cliff(0, "leaf"), []), ("cliff_top_y", "절벽 위 (-Y)", cliff(1, "leaf"), []),
               ("cliff_x", "절벽 (+X)", cliff(0), []), ("cliff_y", "절벽 (-Y)", cliff(1), []),
               ("stairs_px", "계단 (+X)", stairs(0), []), ("stairs_py", "계단 (+Y)", stairs(1), []),
               ("stairs_nx", "계단 (-X)", stairs(2), []), ("stairs_ny", "계단 (-Y)", stairs(3), []),
               ("cliff_top_x_snow", "눈 절벽 위 (+X)", cliff(0, "snow"), []),
               ("cliff_top_y_snow", "눈 절벽 위 (-Y)", cliff(1, "snow"), [])]
# 절벽 묶음 (terrain.ron 의 cliffs) — 면 (+X, -Y), 계단 (+X, +Y, -X, -Y)
CLIFF_SETS = {"default": (("cliff_top_x", "cliff_top_y"), ("cliff_x", "cliff_y"),
                          ("stairs_px", "stairs_py", "stairs_nx", "stairs_ny")),
              "snow": (("cliff_top_x_snow", "cliff_top_y_snow"), ("cliff_x", "cliff_y"),
                       ("stairs_px", "stairs_py", "stairs_nx", "stairs_ny")),
              # 동굴 — 위 칸도 맨 바위 (덮개 없음)
              "cave": (("cliff_x", "cliff_y"), ("cliff_x", "cliff_y"),
                       ("stairs_px", "stairs_py", "stairs_nx", "stairs_ny"))}
SNOW_GROUND = ("snow", "slush")   # 이 접두의 바닥은 눈 절벽
CAVE_GROUND = ("cave",)           # 이 접두의 바닥은 동굴 절벽


# (키, 이름, 도형, 광원 [(모형 자리, 색, 반지름 m, 세기)])
WARM = (1.0, 0.78, 0.45)
WINDOW = (1.0, 0.72, 0.42)
PROPS = [("oak", "참나무", oak(), []), ("pine", "소나무", pine(), []), ("house", "목조 집", house(), []),
         ("fence_x", "울타리 (X)", fence("x"), []), ("fence_y", "울타리 (Y)", fence("y"), []),
         ("rock", "바위", rock(), []), ("bush", "덤불", bush(), []),
         ("lamp", "가로등", lamp(), [(LAMP_GLASS, WARM, 4.8, 1.5)]),
         ("crate", "나무 상자", crate(), []), ("barrel", "통", barrel(), []),
         ("pine_snow", "눈 소나무", pine(snowy=True), []), ("rock_snow", "눈 바위", rock(snowy=True), []),
         ("house_snow", "눈 덮인 집", house(snowy=True), [((14, -(TILE - 1.2), 34), WINDOW, 2.6, 0.9)]),
         ("townhouse", "벽돌 집", townhouse(),
          [((TILE - 1.2, 0, 40), WINDOW, 3.4, 1.0), ((0, -(TILE - 1.2), 40), WINDOW, 3.4, 1.0)]),
         ("snowman", "눈사람", snowman(), []), ("fountain", "분수", fountain(), []), ("bench", "벤치", bench(), [])]
PROPS += CLIFF_PROPS
PROP_BASE_ID = 120


def axes():
    y, p = math.radians(YAW), math.radians(PITCH)
    c, s = math.cos(y), math.sin(y)
    right = (c, -s, 0.0)                       # model.rs 의 r_m (지면 틀 → 모형 틀, -yaw)
    up = (s * math.sin(p), c * math.sin(p), math.cos(p))
    return right, up


def project(pt):
    """모형 자리 → 원점 기준 화면 (x 오른쪽, y 아래) 픽셀."""
    r, u = axes()
    return (sum(a * b for a, b in zip(pt, r)), -sum(a * b for a, b in zip(pt, u)))


def bound(line):
    w = line.split()
    kind, n = w[0], [float(v) for v in w[2:]]
    if kind == "sphere":
        return n[:3], n[3]
    if kind == "ellipsoid":
        return n[:3], max(n[3:6])
    if kind in ("capsule", "cone"):
        a, b = n[:3], n[3:6]
        half = math.dist(a, b) / 2
        return [(x + y) / 2 for x, y in zip(a, b)], half + max(n[6:8] if len(n) > 7 else n[6:7])
    return n[:3], math.dist((0, 0, 0), n[3:6]) + (n[7] if len(n) > 7 else 0)


def frame_of(prims):
    """그림 크기와 원점 — 도형 경계 구를 화면에 투영한 범위 + 여백."""
    xs, ys = [], []
    for line in prims:
        c, rad = bound(line)
        x, y = project(c)
        xs += [x - rad, x + rad]
        ys += [y - rad, y + rad]
    x0, x1 = math.floor(min(xs)) - 3, math.ceil(max(xs)) + 3
    y0, y1 = math.floor(min(ys)) - 3, math.ceil(max(ys)) + 3
    return (x1 - x0, y1 - y0), (-x0, -y0)


def ground_canvas():
    lines = ["canvas 1", f"cell {TW} {TH}", "",
             "// 아이소 바닥 마름모 — tools/iso_terrain.py 가 만든다. 손으로 고치지 말고 생성기를 고친다.", "", "palette"]
    lines += [f"    {k} {c}" for k, c in GROUND.items()] + ["end", ""]
    for key, _, g in GROUNDS:
        lines += grid_text(key, g)
    lines.append("atlas")
    keys = [k for k, *_ in GROUNDS]
    for i in range(0, len(keys), 8):
        lines.append("    row " + " ".join(keys[i:i + 8]))
    lines += ["end", "", "output", "    image ../../WorldEditor/projects/demo/assets/worldcanvas/iso_ground.png", "end", ""]
    return "\n".join(lines)


def props_canvas():
    pool = iter(POOL)
    ramp_keys = {n: "".join(next(pool) for _ in range(5)) for n in PROP_RAMPS}
    lines = ["canvas 1", f"cell {TW} {TH}", "",
             "// 아이소 소품 (3D 모형) — tools/iso_terrain.py 가 만든다. 손으로 고치지 말고 생성기를 고친다.", "", "palette"]
    lines += [f"    ramp {n} {ramp_keys[n]} from {b} at 1 step {s} hue {h}" for n, (b, s, h) in PROP_RAMPS.items()]
    lines += [f"    {OUTLINE} #160e10", "    glow " + "".join(ramp_keys[g] for g in GLOW), "end", ""]
    rim = [k[i] + k[i - 1] for n, k in ramp_keys.items() if n not in GLOW for i in range(1, 5)]
    sel = [c + k[-1] for k in ramp_keys.values() for c in k]
    for key, _, prims, _ in PROPS:
        (w, h), (ox, oy) = frame_of(prims)
        lines += [f"part {key} {w} {h}", f"    model {YAW} {PITCH} {ox} {oy} smooth 1.2 contour 4",
                  *["    " + p for p in prims], "    end",
                  f"    outline {OUTLINE}", f"    rim {OUTLINE} -1 -1 " + " ".join(rim),
                  f"    selout {OUTLINE} " + " ".join(sel), "end", ""]
    keys = [k for k, *_ in PROPS]
    lines += ["atlas", *["    row " + " ".join(keys[i:i + 6]) for i in range(0, len(keys), 6)], "end", "",
              "output", "    image ../../WorldEditor/projects/demo/assets/worldcanvas/iso_props.png", "end", ""]
    return "\n".join(lines)


def terrain_entries(ground_placed, prop_placed):
    """`worldcanvas build` 가 출력한 자리 → terrain.ron 의 지면 줄 · 오브젝트 줄."""
    def cliff_of(k):
        if k.startswith(SNOW_GROUND):
            return ', cliff: Some("snow")'
        return ', cliff: Some("cave")' if k.startswith(CAVE_GROUND) else ""
    ground = [f'        {GROUND_IDS[k]}: (name: "{n}", tileset: "iso_ground", px: {ground_placed[k]}, diamond: true{cliff_of(k)}),'
              for k, n, _ in GROUNDS]
    props = []
    for i, (k, n, prims, lights) in enumerate(PROPS):
        x, y, w, h = prop_placed[k]
        (_, _), (ox, oy) = frame_of(prims)
        extra = ""
        if lights:
            pt, col, rad, inten = lights[0]
            sx, sy = project(pt)
            extra = (f", light: Some((at: ({round(ox + sx)}, {round(oy + sy)}), color: {col}, "
                     f"radius: {rad}, intensity: {inten}))")
        props.append(f'        {PROP_BASE_ID + i}: (name: "{n}", tileset: "iso_props", px: ({x}, {y}, {w}, {h}), '
                     f'foot: {h - oy}{extra}),')
    ids = {k: PROP_BASE_ID + i for i, (k, *_) in enumerate(PROPS)}
    cliffs = [f'        "{name}": (top: ({ids[t[0]]}, {ids[t[1]]}), rock: ({ids[r[0]]}, {ids[r[1]]}), '
              f'stairs: ({", ".join(str(ids[x]) for x in st)})),' for name, (t, r, st) in CLIFF_SETS.items()]
    return ground, props, cliffs


def main():
    if "--print" in sys.argv:
        sys.stdout.write(ground_canvas() + "\n\n" + props_canvas())
        return
    (ROOT / "sprites" / "iso_ground.canvas").write_text(ground_canvas(), encoding="utf-8", newline="\n")
    (ROOT / "sprites" / "iso_props.canvas").write_text(props_canvas(), encoding="utf-8", newline="\n")
    print("sprites/iso_ground.canvas · sprites/iso_props.canvas")


if __name__ == "__main__":
    main()
