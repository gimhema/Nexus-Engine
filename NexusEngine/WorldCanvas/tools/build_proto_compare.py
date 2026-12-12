"""Prototype A vs Prototype B 비교 빌더 (CharSheet/case4: Silver Hair Samurai Warrior).

- Prototype A (`sprites/charsheet/proto_a_case4`):
    CharSheet/case4.webp 에서 추출한 8방향 투명 PNG + WorldCanvas 신규 `image` / `deform` / `vector` 연산으로
    8방향 × 6프레임 Idle 애니메이션(호흡·머리 끄덕임·하오리/머리카락/태슬 바람 물결) 빌드.
- Prototype B (`sprites/charsheet/proto_b_case4`):
    CharSheet 픽셀을 직접 쓰지 않고 WorldCanvas 순수 프로시저럴 2.5D/벡터(`model` + `vector`)로
    CharSheet/case4 턴어라운드(8방향 × 6프레임 Idle)를 최대한 근접하게 재구성해 빌드.
"""
import math
import subprocess
import sys
from pathlib import Path
from PIL import Image, ImageDraw

ROOT = Path(r"C:\ws_git\Nexus-Engine\NexusEngine\WorldCanvas")
WC = ROOT / "target" / "release" / "worldcanvas.exe"
OUT_DIR = ROOT / "sprites" / "charsheet"

sys.path.insert(0, str(ROOT / "tools"))
import vec25d_cases_all as v25


def build_proto_a():
    """Prototype A: CharSheet 추출 PNG + WorldCanvas 2D deform 8방향 × 6프레임 Idle."""
    n_frames = 6
    lines = [
        "canvas 1",
        "cell 224 264",
        "palette",
        "    Z #1a1220",
        "end",
    ]
    for k in range(8):
        for fi in range(n_frames):
            theta = 2.0 * math.pi * fi / n_frames
            breath = 0.5 - 0.5 * math.cos(theta)  # 0 -> 1 -> 0
            dy_breath = -2.35 * breath
            sx_breath = 1.65 * breath
            head_deg = 1.35 * math.sin(theta - 0.55)
            head_dy = -0.75 * (0.5 - 0.5 * math.cos(theta - 0.65))
            shadow_rx = 32.0 - 1.4 * breath
            # 옆모습(E=0, W=4)은 좌우 폭이 좁으므로 side_min_dx 를 줄여 코트자락/머리가 자연스럽게 흔들리게
            side_dx = 10.0 if k in (0, 4) else 20.0
            hair_dx = 8.0 if k in (0, 4) else 15.0
            lines += [
                f"frame idle_{k}_{fi}",
                "    vector",
                f"        glow 112 236 {shadow_rx:.2f} 10.0 #24224646",
                "    end",
                f"    image case4/dir_{k}.png 0 0 224 264",
                "    deform",
                "        pivot 112 235",
                f"        breathe 52 214 {dy_breath:.2f} {sx_breath:.2f}",
                f"        head 112 68 34 36 {head_deg:.2f} 0 {head_dy:.2f}",
                f"        sway 96 224 3.40 1.15 {theta:.2f} {side_dx:.2f}",
                f"        sway 62 152 1.85 0.55 {theta + 0.8:.2f} {hair_dx:.2f}",
                "    end",
                "end",
            ]

    lines += [
        "sheet",
        "    directions 8",
        "    tinted false",
        "    pixels_per_meter 64",
        "    clip Idle 150 loop",
    ]
    for k in range(8):
        lines.append("        row " + " ".join(f"idle_{k}_{fi}" for fi in range(n_frames)))
    lines += [
        "    end",
        "end",
        "output",
        "    image proto_a_case4.png",
        "    sheet proto_a_case4.sheet.ron",
        "end",
    ]

    OUT_DIR.mkdir(parents=True, exist_ok=True)
    cpath = OUT_DIR / "proto_a_case4.canvas"
    cpath.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    subprocess.run([str(WC), "build", str(cpath)], check=True)
    print(f"BUILT Prototype A -> {cpath}")


def build_proto_b():
    """Prototype B: 순수 프로시저럴 2.5D/벡터(vec25d_case7 업그레이드) 8방향 × 6프레임 Idle."""
    n_frames = 6
    spec = v25.SPECS["vec25d_case7"]
    pose_fn = spec["pose"]
    pool = [c for c in "ABCDEFGIJKLMNOPQRSTUVWXYabcdefghijkmnoqrstuvwxyz0123456789!$%&*+?@^;:<>[]{}()|_-,'\""]
    keys = iter(pool)
    rk = {r: "".join(next(keys) for _ in range(5)) for r in spec["ramps"]}

    pal = ["palette"]
    for r, k in rk.items():
        base, step, hue, at_idx = spec["ramps"][r]
        pal.append(f"    ramp {r} {k} from {base} at {at_idx} step {step} hue {hue}")
    pal += ["    Z #1a1220", "end"]

    # 6프레임 부드러운 호흡 + 머리카락/하오리 흔들림 + 3번 프레임 깜빡임
    poses = []
    for fi in range(n_frames):
        theta = 2.0 * math.pi * fi / n_frames
        bob = 0.45 * (0.5 - 0.5 * math.cos(theta))
        sway = 1.6 * math.sin(theta)
        blink = (fi == 3)
        poses.append(pose_fn(bob=bob, hair_sway=sway, blink=blink))

    fw, fh = spec.get("face_size", (256, 160))
    lines = [
        "canvas 1",
        f"cell {v25.CELL[0]} {v25.CELL[1]}",
        *pal,
        f"part face_open {fw} {fh}",
        "    vector",
        *v25.make_vector_face("vec25d_case7", blink=False),
        "    end",
        "end",
        f"part face_blink {fw} {fh}",
        "    vector",
        *v25.make_vector_face("vec25d_case7", blink=True),
        "    end",
        "end",
    ]
    for pname, (pw, ph, pcmds) in spec["parts"].items():
        lines += [f"part {pname} {pw} {ph}", "    vector", *pcmds, "    end", "end"]

    rcfg = spec["render"]
    for k in range(8):
        yaw = 45 * k
        for fi, body in enumerate(poses):
            lines += [
                f"frame idle_{k}_{fi}",
                "    vector",
                f"        glow {v25.ORIGIN[0]} {v25.ORIGIN[1] + 2} 32 11 {rcfg['shadow']}",
                "    end",
                f"    model {yaw} {v25.PITCH} {v25.ORIGIN[0]} {v25.ORIGIN[1]} smooth 0.75 contour 2.6 scale {v25.SCALE} blend material style {rcfg['style']} ao {rcfg['ao']} crease {rcfg['crease']} aa 3 ink {rcfg['ink']}",
                *["    " + p for p in body],
                "    end",
                "end",
            ]

    lines += [
        "sheet",
        "    directions 8",
        "    tinted false",
        "    pixels_per_meter 64",
        "    clip Idle 150 loop",
    ]
    for k in range(8):
        lines.append("        row " + " ".join(f"idle_{k}_{fi}" for fi in range(n_frames)))
    lines += [
        "    end",
        "end",
        "output",
        "    image proto_b_case4.png",
        "    sheet proto_b_case4.sheet.ron",
        "end",
    ]

    cpath = OUT_DIR / "proto_b_case4.canvas"
    cpath.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    subprocess.run([str(WC), "build", str(cpath)], check=True)
    print(f"BUILT Prototype B -> {cpath}")


def make_comparison():
    """Prototype A vs Prototype B 나란히 비교 이미지(8방향 + 2배 클로즈업) & 애니메이션 GIF 생성."""
    im_a = Image.open(OUT_DIR / "proto_a_case4.png").convert("RGBA")
    im_b = Image.open(OUT_DIR / "proto_b_case4.png").convert("RGBA")
    cw, ch = 224, 264

    # 1. 클리핑 검사
    for tag, im in (("proto_a_case4", im_a), ("proto_b_case4", im_b)):
        clipped = 0
        px = im.load()
        for r in range(8):
            for c in range(6):
                x0, y0 = c * cw, r * ch
                hit = any(px[x0 + x, y0][3] > 0 or px[x0 + x, y0 + ch - 1][3] > 0 for x in range(cw))
                if not hit:
                    hit = any(px[x0, y0 + y][3] > 0 or px[x0 + cw - 1, y0 + y][3] > 0 for y in range(ch))
                if hit:
                    clipped += 1
        print(f"CLIP CHECK {tag}: {clipped} / 48")

    # 2. 정적 비교 시트: 8방향 전체(S, SE, E, NE, N, NW, W, SW) + 정면 2배 클로즈업
    #    Row 0 = Prototype A (CharSheet + WorldCanvas 2D deform)
    #    Row 1 = Prototype B (Procedural 2.5D + Vector)
    dirs_order = [6, 7, 0, 1, 2, 3, 4, 5]
    W = cw * 9
    H = ch * 2
    comp = Image.new("RGBA", (W, H), (44, 52, 68, 255))
    for row_i, im in enumerate((im_a, im_b)):
        for ci, k in enumerate(dirs_order):
            cell = im.crop((0, k * ch, cw, (k + 1) * ch))
            comp.alpha_composite(cell, (ci * cw, row_i * ch))
        # 마지막 열: 정면(S=6) 2배 클로즈업 (상체·얼굴 중심)
        front = im.crop((0, 6 * ch, cw, 7 * ch))
        crop_z = front.crop((56, 36, 168, 168)).resize((cw, ch), Image.Resampling.NEAREST)
        comp.alpha_composite(crop_z, (8 * cw, row_i * ch))
    out_png = ROOT / "preview" / "proto_a_vs_b_case4.png"
    comp.save(out_png)
    print(f"COMPARE PNG -> {out_png}")

    # 3. 6프레임 Idle 애니메이션 비교 GIF (위=Prototype A, 아래=Prototype B; S·SE·N·2x정면)
    gif_frames = []
    pick_dirs = [6, 7, 2]
    gw, gh = cw * 4, ch * 2
    for fi in range(6):
        fr = Image.new("RGBA", (gw, gh), (44, 52, 68, 255))
        for ri, im in enumerate((im_a, im_b)):
            for ci, k in enumerate(pick_dirs):
                cell = im.crop((fi * cw, k * ch, (fi + 1) * cw, (k + 1) * ch))
                fr.alpha_composite(cell, (ci * cw, ri * ch))
            front = im.crop((fi * cw, 6 * ch, (fi + 1) * cw, 7 * ch))
            crop_z = front.crop((56, 36, 168, 168)).resize((cw, ch), Image.Resampling.NEAREST)
            fr.alpha_composite(crop_z, (3 * cw, ri * ch))
        gif_frames.append(fr.convert("RGB"))
    out_gif = ROOT / "preview" / "proto_a_vs_b_idle.gif"
    gif_frames[0].save(out_gif, save_all=True, append_images=gif_frames[1:], duration=150, loop=0)
    print(f"COMPARE GIF -> {out_gif}")


if __name__ == "__main__":
    mode = sys.argv[1] if len(sys.argv) > 1 else "all"
    if mode in ("a", "all"):
        build_proto_a()
    if mode in ("b", "all"):
        build_proto_b()
    if mode in ("cmp", "all"):
        make_comparison()
