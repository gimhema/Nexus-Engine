"""CharSheet 전 7종 (`reference/CharSheet/case1..7.webp`) → WorldCanvas 8방향 Idle · Walk · Attack 시트 빌더.

- 입력: `sprites/charsheet/case{1..7}/dir_{0..7}.png` (`tools/extract_charsheet.py` 로 추출된 8방향 투명 PNG)
- 출력: `sprites/charsheet/charsheet_case{1..7}.{canvas,png,sheet.ron}`
    - 셀: 224×264, 방향: 8 (엔진 direction_index: 0=E → 반시계 → 7=SE), `pixels_per_meter: 64.0`
    - 클립 3종: `Idle` (6f, 150ms loop) · `Walk` (6f, 105ms loop) · `Attack` (6f, 95ms once)
    - WorldEditor `SheetFile` 100% 호환
- 검수:
    - 전 7종 × 144프레임 = 1,008프레임 가장자리 클리핑 0건 검사
    - `preview/charsheet_all7_review.png` (7종 × 8방향 + 클로즈업)
    - `preview/charsheet_all7_idle.gif` · `charsheet_all7_walk.gif` · `charsheet_all7_attack.gif`
"""
import math
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from PIL import Image

ROOT = Path(r"C:\ws_git\Nexus-Engine\NexusEngine\WorldCanvas")
WC = ROOT / "target" / "release" / "worldcanvas.exe"
OUT_DIR = ROOT / "sprites" / "charsheet"

# 캐릭터별 맞춤 Idle · Walk · Attack 파라미터 (224×264 셀 기준, 발밑 피벗 112, 235)
CHAR_SPECS = {
    "case1": dict(
        title="Hoodie Bunny Girl",
        shadow="#160c1c58",
        breath_dy=-2.35, breath_sx=1.70,
        head_y=66, head_deg=1.60, head_dy=-0.80,
        hip_y=160, stride_max_x=22.0, stride_scale=1.0,
        sways=[
            (78, 174, 2.40, 0.85, 0.0, 14.0, 9.0),
            (62, 138, 1.55, 0.45, 0.8, 12.0, 8.0),
        ],
        wave=(112, 46, 30, 18, 1.35, -0.75, 0.4),
        attack=dict(
            kind="claw_dash",
            lunge=9.5, wind=-5.0, lean_wind=-8.0, lean_hit=10.0,
            c_outer="#e81458dd", c_mid="#ff4c94ee", c_core="#fff0f8ff", c_glow="#ff1c6866",
        ),
    ),
    "case2": dict(
        title="Silver Hair School Uniform",
        shadow="#5a588a3a",
        breath_dy=-2.10, breath_sx=1.45,
        head_y=68, head_deg=1.45, head_dy=-0.70,
        hip_y=164, stride_max_x=20.0, stride_scale=0.95,
        sways=[
            (68, 192, 2.75, 0.90, 0.0, 15.0, 9.0),
            (126, 210, 2.15, 0.65, 0.7, 14.0, 8.0),
        ],
        wave=None,
        attack=dict(
            kind="starlight_cast",
            lunge=6.0, wind=-4.5, lean_wind=-6.5, lean_hit=6.0,
            c_outer="#7880e8cc", c_mid="#b8d0ffee", c_core="#fffffffa", c_glow="#9eb8ff66",
        ),
    ),
    "case3": dict(
        title="Kitsune Ninja Warrior",
        shadow="#12081664",
        breath_dy=-2.25, breath_sx=1.60,
        head_y=66, head_deg=1.10, head_dy=-0.65,
        hip_y=160, stride_max_x=21.0, stride_scale=1.0,
        sways=[
            (84, 196, 2.20, 0.75, 0.0, 18.0, 11.0),
            (64, 148, 1.75, 0.50, 0.85, 14.0, 9.0),
        ],
        wave=(112, 48, 28, 16, 0.90, -0.55, 0.5),
        attack=dict(
            kind="crimson_iaijutsu",
            lunge=10.5, wind=-5.5, lean_wind=-9.0, lean_hit=11.0,
            c_outer="#c81028ee", c_mid="#ff3c78f2", c_core="#fff4e4ff", c_glow="#ff1e4c66",
        ),
    ),
    "case4": dict(
        title="Silver Hair Samurai Warrior",
        shadow="#24224646",
        breath_dy=-2.35, breath_sx=1.65,
        head_y=68, head_deg=1.35, head_dy=-0.75,
        hip_y=160, stride_max_x=16.5, stride_scale=0.95,
        sways=[
            (96, 224, 3.40, 1.15, 0.0, 20.0, 10.0),
            (62, 152, 1.85, 0.55, 0.8, 15.0, 8.0),
        ],
        wave=None,
        attack=dict(
            kind="moonlight_odachi",
            lunge=9.5, wind=-5.5, lean_wind=-8.5, lean_hit=10.0,
            c_outer="#5840d8ee", c_mid="#38c4fff2", c_core="#f4fffffa", c_glow="#68a8ff66",
        ),
    ),
    "case5": dict(
        title="Academy Student with Book",
        shadow="#24162a48",
        breath_dy=-2.05, breath_sx=1.45,
        head_y=68, head_deg=1.20, head_dy=-0.65,
        hip_y=164, stride_max_x=20.0, stride_scale=0.95,
        sways=[
            (68, 180, 2.20, 0.70, 0.0, 14.0, 9.0),
            (128, 186, 1.35, 0.45, 0.75, 13.0, 8.0),
        ],
        wave=None,
        attack=dict(
            kind="grimoire_cast",
            lunge=5.5, wind=-4.5, lean_wind=-6.0, lean_hit=5.5,
            c_outer="#c82858dd", c_mid="#f4b848ee", c_core="#fff8e0ff", c_glow="#ff547862",
        ),
    ),
    "case6": dict(
        title="White Witch Archer",
        shadow="#66669c38",
        breath_dy=-2.15, breath_sx=1.50,
        head_y=76, head_deg=1.20, head_dy=-0.65,
        hip_y=174, stride_max_x=18.0, stride_scale=0.42,
        sways=[
            (88, 226, 2.90, 0.95, 0.0, 15.0, 9.0),
            (72, 154, 1.65, 0.45, 0.8, 14.0, 9.0),
        ],
        wave=(112, 46, 48, 22, 1.65, -0.80, 0.6),
        attack=dict(
            kind="arcane_arrow",
            lunge=-4.5, wind=-5.5, lean_wind=-7.0, lean_hit=-3.0,
            c_outer="#48b4f8dd", c_mid="#a6ecfff2", c_core="#fffce8ff", c_glow="#7ce0ff66",
        ),
    ),
    "case7": dict(
        title="Silver Hair Gothic Lolita",
        shadow="#241e3046",
        breath_dy=-2.00, breath_sx=1.40,
        head_y=68, head_deg=1.40, head_dy=-0.65,
        hip_y=166, stride_max_x=20.0, stride_scale=0.90,
        sways=[
            (64, 178, 2.45, 0.75, 0.0, 14.0, 9.0),
            (126, 198, 1.65, 0.55, 0.75, 14.0, 9.0),
        ],
        wave=None,
        attack=dict(
            kind="gothic_wave",
            lunge=7.0, wind=-4.8, lean_wind=-6.8, lean_hit=7.0,
            c_outer="#6a30a8dd", c_mid="#e87cb4ee", c_core="#fff0f8ff", c_glow="#9c54d862",
        ),
    ),
}


def clamp_pt(x, y, pad=18.0):
    """VFX 점이 224×264 셀 가장자리(클리핑 방지 안전 여백) 안에 머물도록 안전 클램프."""
    return max(pad, min(224.0 - pad, x)), max(pad + 2.0, min(264.0 - pad - 2.0, y))


def safe_glow(cx, cy, rx, ry, color, pad=4.0):
    """glow 타원이 224×264 셀 경계를 절대 넘지 않도록 중심을 반지름만큼 안전 클램프."""
    rx = min(rx, 28.0)
    ry = min(ry, 22.0)
    gx = max(rx + pad, min(224.0 - rx - pad, cx))
    gy = max(ry + pad, min(264.0 - ry - pad, cy))
    return f"        glow {gx:.1f} {gy:.1f} {rx:.1f} {ry:.1f} {color}"


def dir_vec(k: int):
    """엔진 direction_index k (0=E, 반시계 45°×k) → 아이소 30° 화면 전방 단위 벡터 (fx, fy) 및 측면 법선 (px, py)."""
    rad = math.radians(45 * k)
    fx = math.cos(rad)
    fy = -math.sin(rad) * 0.50
    mag = math.hypot(fx, fy) or 1.0
    ux, uy = fx / mag, fy / mag
    # 화면상 직교 벡터 (참격 호의 좌우 폭)
    px, py = -uy, ux
    return fx, fy, ux, uy, px, py


def star4(cx, cy, r, color, pad=6.0):
    """4각 애니 별빛 스파클 벡터 패스."""
    r = min(r, 10.0)
    cx = max(r + pad, min(224.0 - r - pad, cx))
    cy = max(r + pad, min(264.0 - r - pad, cy))
    ri = r * 0.28
    return (
        f"        path fill {color} d "
        f"M {cx:.1f} {cy-r:.1f} L {cx+ri:.1f} {cy-ri:.1f} L {cx+r:.1f} {cy:.1f} "
        f"L {cx+ri:.1f} {cy+ri:.1f} L {cx:.1f} {cy+r:.1f} L {cx-ri:.1f} {cy+ri:.1f} "
        f"L {cx-r:.1f} {cy:.1f} L {cx-ri:.1f} {cy-ri:.1f} Z"
    )


def make_attack_vfx(spec, k: int, fi: int):
    """캐릭터 고유 공격 스타일에 맞는 8방향 16× MSAA 벡터 VFX (back_cmds, front_cmds)."""
    atk = spec["attack"]
    kind = atk["kind"]
    fx, fy, ux, uy, px, py = dir_vec(k)
    facing_back = k in (1, 2, 3)

    # 캐릭터 손/가슴 기준 중심 (근접 참격은 캐릭터 전방으로 깔끔하게 돌출)
    is_melee = kind in ("crimson_iaijutsu", "moonlight_odachi", "claw_dash")
    ox = 112.0 + fx * (25.0 if is_melee else 18.0)
    oy = 132.0 + fy * (18.0 if is_melee else 16.0)
    c_out, c_mid, c_core, c_glow = atk["c_outer"], atk["c_mid"], atk["c_core"], atk["c_glow"]

    back_cmds = []
    vfx = []
    # 후면 방향(NE/N/NW) VFX는 deform 전에 그려지므로 body 돌진+기울기 이동량(~32px)만큼 여유 패딩 확보
    pt_pad = 50.0 if facing_back else 18.0
    gl_pad = 42.0 if facing_back else 4.0
    st_pad = 42.0 if facing_back else 6.0

    def pt(fwd, side, dy=0.0):
        return clamp_pt(ox + ux * fwd + px * side, oy + uy * fwd + py * side + dy, pt_pad)

    def sg(cx, cy, rx, ry, col):
        return safe_glow(cx, cy, rx, ry, col, gl_pad)

    def st(cx, cy, r, col):
        return star4(cx, cy, r, col, st_pad)

    # ── 1. 차징 / 와인드업 (fi = 0, 1) ──
    if fi in (0, 1):
        sc = 0.55 if fi == 0 else 1.0
        gx, gy = pt(-4.0 if kind == "arcane_arrow" else -8.0, 0.0, -4.0)
        back_cmds.append(sg(gx, gy, 22 * sc, 18 * sc, c_glow))
        if fi == 1:
            vfx.append(st(gx + px * 8, gy - 8, 7.5, c_core))
            vfx.append(st(gx - px * 10, gy + 5, 5.2, c_mid))
            if kind in ("starlight_cast", "grimoire_cast", "gothic_wave", "arcane_arrow"):
                vfx.append(f"        ellipse {gx:.1f} {gy:.1f} 13.0 9.0 0 stroke {c_mid} 1.8")

    # ── 2. 임팩트 & 팔로우스루 (fi = 2, 3, 4) ──
    elif fi in (2, 3, 4):
        if is_melee:
            # 근접 검기/클로 초승달 참격 호! (캐릭터 전방으로 크게 호를 그림)
            if fi == 2:
                reach = 50.0 if kind == "moonlight_odachi" else 44.0
                span = 44.0 if kind == "moonlight_odachi" else 38.0
                a0 = pt(-2.0, -span, -15.0)
                ac = pt(reach + 10.0, 0.0, -2.0)
                a1 = pt(4.0, span, 15.0)
                w_out = 13.0 if kind == "moonlight_odachi" else 10.5
                w_core = 5.2 if kind == "moonlight_odachi" else 4.2
                vfx += [
                    sg(ac[0], ac[1], 28.0, 22.0, c_glow),
                    f"        stroke {c_out} 2.0 {w_out:.1f} d M {a0[0]:.1f} {a0[1]:.1f} Q {ac[0]:.1f} {ac[1]:.1f} {a1[0]:.1f} {a1[1]:.1f}",
                    f"        stroke {c_mid} 1.5 {w_out*0.65:.1f} d M {a0[0]:.1f} {a0[1]:.1f} Q {ac[0]:.1f} {ac[1]:.1f} {a1[0]:.1f} {a1[1]:.1f}",
                    f"        stroke {c_core} 1.0 {w_core:.1f} d M {a0[0]:.1f} {a0[1]:.1f} Q {ac[0]:.1f} {ac[1]:.1f} {a1[0]:.1f} {a1[1]:.1f}",
                ]
                if kind == "crimson_iaijutsu":
                    # 쌍검 교차 2번째 역방향 슬래시!
                    b0 = pt(6.0, span * 0.82, -16.0)
                    bc = pt(reach + 2.0, 0.0, 4.0)
                    b1 = pt(-2.0, -span * 0.82, 16.0)
                    vfx += [
                        f"        stroke #ff72c4dd 1.4 6.2 d M {b0[0]:.1f} {b0[1]:.1f} Q {bc[0]:.1f} {bc[1]:.1f} {b1[0]:.1f} {b1[1]:.1f}",
                        f"        stroke #fff4e8f2 0.8 2.5 d M {b0[0]:.1f} {b0[1]:.1f} Q {bc[0]:.1f} {bc[1]:.1f} {b1[0]:.1f} {b1[1]:.1f}",
                    ]
                elif kind == "claw_dash":
                    # 3중 네온 스트릿 클로 선!
                    for off in (-9.5, 9.5):
                        c0 = pt(4.0, -span * 0.65, off - 6.0)
                        cc = pt(reach + 2.0, 0.0, off)
                        c1 = pt(10.0, span * 0.65, off + 8.0)
                        vfx.append(f"        stroke {c_mid} 1.2 4.0 d M {c0[0]:.1f} {c0[1]:.1f} Q {cc[0]:.1f} {cc[1]:.1f} {c1[0]:.1f} {c1[1]:.1f}")
                vfx.append(st(ac[0], ac[1], 9.5, c_core))
                vfx.append(st(a1[0], a1[1], 6.8, c_mid))
            elif fi == 3:
                # 확장되며 가늘어지는 잔상 호 + 스파크
                reach = 54.0 if kind == "moonlight_odachi" else 48.0
                span = 46.0
                a0 = pt(8.0, -span * 0.82, -12.0)
                ac = pt(reach + 8.0, 4.0, -2.0)
                a1 = pt(10.0, span * 0.86, 14.0)
                vfx += [
                    sg(ac[0], ac[1], 24.0, 18.0, c_glow),
                    f"        stroke {c_mid} 1.0 5.2 d M {a0[0]:.1f} {a0[1]:.1f} Q {ac[0]:.1f} {ac[1]:.1f} {a1[0]:.1f} {a1[1]:.1f}",
                    f"        stroke {c_core} 0.6 2.2 d M {a0[0]:.1f} {a0[1]:.1f} Q {ac[0]:.1f} {ac[1]:.1f} {a1[0]:.1f} {a1[1]:.1f}",
                    st(ac[0] + px * 10, ac[1] - 8, 8.2, c_core),
                    st(ac[0] - px * 12, ac[1] + 9, 5.8, c_mid),
                ]
            else:  # fi == 4
                s1 = pt(48.0, 14.0, -6.0)
                s2 = pt(40.0, -16.0, 8.0)
                vfx += [
                    st(s1[0], s1[1], 6.0, c_core),
                    st(s2[0], s2[1], 4.5, c_mid),
                ]

        elif kind == "arcane_arrow":
            # case6 White Witch Archer: 8방향 마법 화살 + 성광 충격파 링 + 별빛 스파크!
            if fi == 2:
                p_ring = pt(16.0, 0.0, -4.0)
                p_tail = pt(12.0, 0.0, -4.0)
                p_tip = pt(64.0, 0.0, -4.0)
                p_hl = pt(52.0, -7.5, -4.0)
                p_hr = pt(52.0, 7.5, -4.0)
                vfx += [
                    sg(p_ring[0], p_ring[1], 24.0, 20.0, c_glow),
                    f"        ellipse {p_ring[0]:.1f} {p_ring[1]:.1f} 11.0 15.0 0 stroke {c_mid} 2.4",
                    f"        stroke {c_out} 6.5 2.0 d M {p_tail[0]:.1f} {p_tail[1]:.1f} L {p_tip[0]:.1f} {p_tip[1]:.1f}",
                    f"        stroke {c_core} 3.2 1.2 d M {p_tail[0]:.1f} {p_tail[1]:.1f} L {p_tip[0]:.1f} {p_tip[1]:.1f}",
                    f"        path fill {c_core} stroke {c_out} 1.4 d M {p_tip[0]:.1f} {p_tip[1]:.1f} L {p_hl[0]:.1f} {p_hl[1]:.1f} L {p_hr[0]:.1f} {p_hr[1]:.1f} Z",
                    st(p_tip[0], p_tip[1], 9.5, "#fff6ccff"),
                ]
            elif fi == 3:
                p_ring = pt(20.0, 0.0, -4.0)
                p_tail = pt(24.0, 0.0, -4.0)
                p_tip = pt(72.0, 0.0, -4.0)
                vfx += [
                    f"        ellipse {p_ring[0]:.1f} {p_ring[1]:.1f} 15.0 20.0 0 stroke {c_out} 1.6",
                    f"        stroke {c_mid} 4.2 0.8 d M {p_tail[0]:.1f} {p_tail[1]:.1f} L {p_tip[0]:.1f} {p_tip[1]:.1f}",
                    f"        stroke {c_core} 2.2 0.5 d M {p_tail[0]:.1f} {p_tail[1]:.1f} L {p_tip[0]:.1f} {p_tip[1]:.1f}",
                    st(p_tip[0], p_tip[1], 8.0, "#fff8d8ff"),
                    st(p_ring[0] + px * 12, p_ring[1] - 10, 5.5, c_core),
                ]
            else:
                p_end = pt(56.0, 0.0, -4.0)
                vfx += [
                    st(p_end[0], p_end[1] - 6, 5.5, "#fff4c8dd"),
                    st(p_end[0] - px * 10, p_end[1] + 6, 4.2, c_mid),
                ]

        else:
            # 마법 캐스터 3종 (starlight_cast / grimoire_cast / gothic_wave): 마법진 링 + 방사형 마력 파동 + 별빛!
            if fi == 2:
                pc = pt(36.0, 0.0, -4.0)
                p_far = pt(64.0, 0.0, -4.0)
                p_l = pt(46.0, -24.0, -8.0)
                p_r = pt(46.0, 24.0, 8.0)
                vfx += [
                    sg(pc[0], pc[1], 28.0, 22.0, c_glow),
                    f"        ellipse {pc[0]:.1f} {pc[1]:.1f} 20.0 16.0 0 stroke {c_out} 3.2",
                    f"        ellipse {pc[0]:.1f} {pc[1]:.1f} 13.0 10.5 0 stroke {c_core} 1.8",
                    f"        stroke {c_mid} 7.5 1.5 d M {ox:.1f} {oy-4:.1f} L {p_far[0]:.1f} {p_far[1]:.1f}",
                    f"        stroke {c_core} 3.2 0.8 d M {ox:.1f} {oy-4:.1f} L {p_far[0]:.1f} {p_far[1]:.1f}",
                    st(p_far[0], p_far[1], 10.5, c_core),
                    st(p_l[0], p_l[1], 7.5, c_mid),
                    st(p_r[0], p_r[1], 7.5, c_mid),
                ]
            elif fi == 3:
                pc = pt(44.0, 0.0, -4.0)
                p_l = pt(54.0, -28.0, -10.0)
                p_r = pt(54.0, 28.0, 10.0)
                vfx += [
                    sg(pc[0], pc[1], 24.0, 18.0, c_glow),
                    f"        ellipse {pc[0]:.1f} {pc[1]:.1f} 26.0 20.0 0 stroke {c_mid} 2.0",
                    st(pc[0], pc[1], 9.0, c_core),
                    st(p_l[0], p_l[1], 6.5, c_core),
                    st(p_r[0], p_r[1], 6.5, c_mid),
                ]
            else:
                p1 = pt(52.0, -14.0, -8.0)
                p2 = pt(48.0, 16.0, 6.0)
                vfx += [
                    st(p1[0], p1[1], 5.8, c_core),
                    st(p2[0], p2[1], 4.5, c_mid),
                ]

    if facing_back:
        return back_cmds + vfx, []
    return back_cmds, vfx


def build_one(case_id: str) -> str:
    spec = CHAR_SPECS[case_id]
    n_frames = 6
    out_name = f"charsheet_{case_id}"
    lines = [
        f"// CharSheet {case_id} ({spec['title']}) — WorldCanvas 8방향 Idle · Walk · Attack 시트",
        "canvas 1",
        "cell 224 264",
        "palette",
        "    Z #1a1220",
        "end",
    ]

    # ══════════════════════════════════════════════════════════════════════════
    # 1. IDLE (8방향 × 6프레임, 150ms loop)
    # ══════════════════════════════════════════════════════════════════════════
    for k in range(8):
        for fi in range(n_frames):
            theta = 2.0 * math.pi * fi / n_frames
            breath = 0.5 - 0.5 * math.cos(theta)
            dy_b = spec["breath_dy"] * breath
            sx_b = spec["breath_sx"] * breath
            h_deg = spec["head_deg"] * math.sin(theta - 0.55)
            h_dy = spec["head_dy"] * (0.5 - 0.5 * math.cos(theta - 0.65))
            sh_rx = 31.0 - 1.3 * breath

            deform_lines = [
                "        pivot 112 235",
                f"        breathe 50 214 {dy_b:.2f} {sx_b:.2f}",
                f"        head 112 {spec['head_y']} 34 36 {h_deg:.2f} 0 {h_dy:.2f}",
            ]
            for y0, y1, ax, ay, ph_off, s_min, s_ew in spec["sways"]:
                sdx = s_ew if k in (0, 4) else s_min
                deform_lines.append(f"        sway {y0} {y1} {ax:.2f} {ay:.2f} {theta + ph_off:.2f} {sdx:.2f}")
            if spec["wave"]:
                wcx, wcy, wrx, wry, wax, way, wph = spec["wave"]
                wdx = wax * math.sin(theta + wph)
                wdy = way * (0.5 - 0.5 * math.cos(theta + wph))
                deform_lines.append(f"        wave {wcx} {wcy} {wrx} {wry} {wdx:.2f} {wdy:.2f}")

            lines += [
                f"frame idle_{k}_{fi}",
                "    vector",
                f"        glow 112 236 {sh_rx:.2f} 10.0 {spec['shadow']}",
                "    end",
                f"    image {case_id}/dir_{k}.png 0 0 224 264",
                "    deform",
                *deform_lines,
                "    end",
                "end",
            ]

    # ══════════════════════════════════════════════════════════════════════════
    # 2. WALK (8방향 × 6프레임, 105ms loop — 2스텝 리듬 바운스 + 좌/우 분리 다리 보폭 + 팔 교차 스윙!)
    # ══════════════════════════════════════════════════════════════════════════
    for k in range(8):
        fx, fy, ux, uy, px, py = dir_vec(k)
        side_mode = abs(fx) > 0.30
        for fi in range(n_frames):
            theta = 2.0 * math.pi * fi / n_frames
            s = math.sin(theta)       # +1 = 왼발 스텝, -1 = 오른발 스텝
            c = math.cos(theta)
            abs_s = abs(s)            # 0(접지) -> 1(공중 통과) -> 0(접지)

            # 발걸음 바운스 + 진행 방향 전경 기울기 + 미세 스쿼시/스트레치
            ss = spec["stride_scale"]
            bounce_y = -4.6 * abs_s
            lean_deg = 3.8 * fx + (1.7 * s if not side_mode else 1.3 * abs_s * (1 if fx > 0 else -1))
            sq_x = 2.3 * (1.0 - abs_s) - 1.5 * abs_s
            sq_y = -2.1 * (1.0 - abs_s) + 1.9 * abs_s

            # 좌/우 다리 교차 보폭! (단조성 r_dx - l_dx < 5.6px 엄수 → 신발 겹침·고스트 원천 차단!)
            l_lift = -7.2 * ss * max(0.0, s)
            r_lift = -7.2 * ss * max(0.0, -s)
            if side_mode:
                step_x = 2.6 * ss * (1.0 if fx > 0 else -1.0)
                l_dx = step_x * s
                r_dx = -step_x * s
            else:
                # 정면/후면(S/N): 좌우 흔들림은 작게, 무릎 들어올림(l_lift/r_lift)은 확실하게!
                l_dx = -1.2 * ss * s
                r_dx = -1.2 * ss * s

            # 팔 교차 스윙 (왼발이 들릴 때 왼팔은 뒤로, 오른팔은 앞으로)
            arm_deg = 9.5 * s
            arm_dy = 3.2 * s
            head_deg = -2.2 * s if not side_mode else -1.6 * abs_s * (1 if fx > 0 else -1)
            sh_rx = 32.5 - 3.2 * abs_s

            deform_lines = [
                "        pivot 112 235",
                f"        stride {spec['hip_y']} 232 {l_dx:.2f} {l_lift:.2f} {r_dx:.2f} {r_lift:.2f} 112 {spec['stride_max_x']:.1f}",
                f"        limb 90 128 22 34 {-arm_deg:.2f} {(-2.4*s if side_mode else 0.0):.2f} {arm_dy:.2f}",
                f"        limb 134 128 22 34 {arm_deg:.2f} {(2.4*s if side_mode else 0.0):.2f} {-arm_dy:.2f}",
                f"        body {(1.4*fx*abs_s):.2f} {bounce_y:.2f} {lean_deg:.2f} {sq_x:.2f} {sq_y:.2f}",
                f"        head 112 {spec['head_y']} 34 36 {head_deg:.2f} 0 {(-0.8*abs_s):.2f}",
            ]
            # 걷는 동안 머리카락·코트·스커트가 뒤로 펄럭이는 팔로우스루
            for y0, y1, ax, ay, ph_off, s_min, s_ew in spec["sways"]:
                sdx = s_ew if k in (0, 4) else s_min
                deform_lines.append(f"        sway {y0} {y1} {ax*1.55:.2f} {ay*1.45:.2f} {theta + ph_off:.2f} {sdx:.2f}")
            if spec["wave"]:
                wcx, wcy, wrx, wry, wax, way, wph = spec["wave"]
                deform_lines.append(f"        wave {wcx} {wcy} {wrx} {wry} {(wax*1.4*s - 1.2*fx):.2f} {(way*1.5*abs_s):.2f}")

            lines += [
                f"frame walk_{k}_{fi}",
                "    vector",
                f"        glow 112 236 {sh_rx:.2f} 9.8 {spec['shadow']}",
                "    end",
                f"    image {case_id}/dir_{k}.png 0 0 224 264",
                "    deform",
                *deform_lines,
                "    end",
                "end",
            ]

    # ══════════════════════════════════════════════════════════════════════════
    # 3. ATTACK (8방향 × 6프레임, 95ms once — 코일링 → 차징 → 돌진/임팩트 VFX → 팔로우스루 → 회수!)
    # ══════════════════════════════════════════════════════════════════════════
    atk = spec["attack"]
    # 프레임별 모션 키 (progress: lunge_t, dy_body, lean_t, arm_t, sq_x, sq_y, hair_blast)
    ATK_KEYS = [
        (-0.55,  2.2, -0.60, -0.65,  3.2, -3.4, -0.6),  # 0: 코일 시작
        (-1.00,  3.8, -1.00, -1.00,  5.0, -5.2, -1.0),  # 1: 최대 와인드업 / 차징!
        ( 1.00, -3.5,  1.00,  1.00, -3.5,  4.2,  1.6),  # 2: 폭발적 임팩트 / 돌진!
        ( 0.78, -1.5,  0.75,  0.85, -1.2,  1.6,  1.2),  # 3: 팔로우스루 피크
        ( 0.32,  0.6,  0.30,  0.35,  1.2, -1.2,  0.5),  # 4: 착지·여운
        ( 0.06,  0.2,  0.05,  0.08,  0.3, -0.3,  0.1),  # 5: 기본 자세 복귀
    ]
    for k in range(8):
        fx, fy, ux, uy, px, py = dir_vec(k)
        s_dir = 1.0 if fx >= -0.05 else -1.0
        for fi, (lt, dy_b, ln_t, arm_t, sq_x, sq_y, h_bl) in enumerate(ATK_KEYS):
            if lt < 0:
                disp = atk["wind"] * (-lt)
                lean = atk["lean_wind"] * (-ln_t) * s_dir
            else:
                disp = atk["lunge"] * lt
                lean = atk["lean_hit"] * ln_t * s_dir

            bdx = fx * disp
            bdy = fy * disp * 0.65 + dy_b
            # 공격 시 앞발은 딛고 뒷발은 버티는 역동적 스탠스 (단조성 엄수로 발끝 깔끔 유지)
            st_fwd = 2.4 * spec["stride_scale"] * lt * (1.0 if fx >= 0 else -1.0)
            # 주 공격 팔·무기 회전 스윙!
            arm_deg = 22.0 * arm_t * s_dir
            arm_dx = 6.5 * fx * arm_t
            arm_dy = -7.5 * arm_t + 3.0 * fy * arm_t
            head_deg = -lean * 0.35

            deform_lines = [
                "        pivot 112 235",
                f"        stride {spec['hip_y']} 232 {st_fwd:.2f} 0.0 {-st_fwd*0.7:.2f} 0.0 112 {spec['stride_max_x']:.1f}",
                f"        limb {112 + fx*16:.1f} 126 30 38 {arm_deg:.2f} {arm_dx:.2f} {arm_dy:.2f}",
                f"        body {bdx:.2f} {bdy:.2f} {lean:.2f} {sq_x:.2f} {sq_y:.2f}",
                f"        head 112 {spec['head_y']} 34 36 {head_deg:.2f} 0 {(dy_b*0.25):.2f}",
            ]
            # 임팩트 순간 머리카락·코트가 강풍에 휘날리는 반동!
            for y0, y1, ax, ay, ph_off, s_min, s_ew in spec["sways"]:
                sdx = s_ew if k in (0, 4) else s_min
                deform_lines.append(f"        sway {y0} {y1} {ax*1.8*abs(h_bl):.2f} {ay*1.5:.2f} {(1.4 if h_bl > 0 else -1.1):.2f} {sdx:.2f}")
            if spec["wave"]:
                wcx, wcy, wrx, wry, wax, way, wph = spec["wave"]
                deform_lines.append(f"        wave {wcx} {wcy} {wrx} {wry} {(-fx*3.2*h_bl):.2f} {(-1.8*h_bl):.2f}")

            back_vfx, front_vfx = make_attack_vfx(spec, k, fi)
            sh_x = max(54.0, min(170.0, 112.0 + bdx * 0.85))
            sh_y = max(224.0, min(244.0, 236.0 + fy * disp * 0.55))
            sh_rx = 32.0 + (3.5 if fi == 2 else 0.0)

            lines += [
                f"frame attack_{k}_{fi}",
                "    vector",
                f"        glow {sh_x:.1f} {sh_y:.1f} {sh_rx:.1f} 10.2 {spec['shadow']}",
                *back_vfx,
                "    end",
                f"    image {case_id}/dir_{k}.png 0 0 224 264",
                "    deform",
                *deform_lines,
                "    end",
            ]
            if front_vfx:
                lines += [
                    "    vector",
                    *front_vfx,
                    "    end",
                ]
            lines.append("end")

    # ══════════════════════════════════════════════════════════════════════════
    # SHEET & OUTPUT (Idle · Walk · Attack — WorldEditor AnimState 규격 100% 준수)
    # ══════════════════════════════════════════════════════════════════════════
    lines += [
        "sheet",
        "    directions 8",
        "    tinted false",
        "    pixels_per_meter 64",
    ]
    for clip_name, tag, ms, mode in (
        ("Idle", "idle", 150, "loop"),
        ("Walk", "walk", 105, "loop"),
        ("Attack", "attack", 95, "once"),
    ):
        lines.append(f"    clip {clip_name} {ms} {mode}")
        for k in range(8):
            lines.append("        row " + " ".join(f"{tag}_{k}_{fi}" for fi in range(n_frames)))
        lines.append("    end")
    lines += [
        "end",
        "output",
        f"    image {out_name}.png",
        f"    sheet {out_name}.sheet.ron",
        "end",
    ]

    cpath = OUT_DIR / f"{out_name}.canvas"
    cpath.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    subprocess.run([str(WC), "build", str(cpath)], check=True)
    return out_name


def verify_and_make_previews(names):
    cw, ch = 224, 264
    dirs_order = [6, 7, 0, 1, 2, 3, 4, 5]
    sheets = {}
    total_clipped = 0

    for name in names:
        im = Image.open(OUT_DIR / f"{name}.png").convert("RGBA")
        sheets[name] = im
        px = im.load()
        clipped = 0
        for r in range(24):  # 3 clips × 8 dirs = 24 rows
            for c in range(6):
                x0, y0 = c * cw, r * ch
                hit = any(px[x0 + x, y0][3] > 0 or px[x0 + x, y0 + ch - 1][3] > 0 for x in range(cw))
                if not hit:
                    hit = any(px[x0, y0 + y][3] > 0 or px[x0 + cw - 1, y0 + y][3] > 0 for y in range(ch))
                if hit:
                    clipped += 1
                    print(f"  CLIP {name}: row={r} col={c}")
        total_clipped += clipped
        print(f"CLIP CHECK {name}: {clipped} / 144 ({im.width}x{im.height})")

    # 1. 전 7종 공격 임팩트(fi=2) 8방향 + 정면 클로즈업 리뷰 시트!
    rev = Image.new("RGBA", (cw * 9, ch * len(names)), (44, 52, 68, 255))
    for ri, name in enumerate(names):
        im = sheets[name]
        for ci, k in enumerate(dirs_order):
            row = 16 + k  # Attack clip starts at row 16
            rev.alpha_composite(im.crop((2 * cw, row * ch, 3 * cw, (row + 1) * ch)), (ci * cw, ri * ch))
        # 마지막 열: Walk 통과 포즈(row 8+7=SE, fi=1)
        rev.alpha_composite(im.crop((1 * cw, (8 + 7) * ch, 2 * cw, (8 + 8) * ch)), (8 * cw, ri * ch))
    rev_path = ROOT / "preview" / "charsheet_all7_attack_review.png"
    rev.save(rev_path)
    print(f"ATTACK REVIEW -> {rev_path}")

    # 2. 전 7종 애니메이션 GIF 3종 (Idle / Walk / Attack — 정면 S + 남동 SE)
    for clip_tag, base_row, dur in (
        ("idle", 0, 150),
        ("walk", 8, 105),
        ("attack", 16, 95),
    ):
        gif_frames = []
        for fi in range(6):
            fr = Image.new("RGBA", (cw * len(names), ch * 2), (44, 52, 68, 255))
            for ci, name in enumerate(names):
                im = sheets[name]
                fr.alpha_composite(im.crop((fi * cw, (base_row + 6) * ch, (fi + 1) * cw, (base_row + 7) * ch)), (ci * cw, 0))
                fr.alpha_composite(im.crop((fi * cw, (base_row + 7) * ch, (fi + 1) * cw, (base_row + 8) * ch)), (ci * cw, ch))
            gif_frames.append(fr.convert("RGB"))
        # Attack 은 끝난 뒤 2프레임 잠깐 멈춰 루프 리듬 자연스럽게
        if clip_tag == "attack":
            gif_frames += [gif_frames[-1], gif_frames[-1]]
        gif_path = ROOT / "preview" / f"charsheet_all7_{clip_tag}.gif"
        gif_frames[0].save(gif_path, save_all=True, append_images=gif_frames[1:], duration=dur, loop=0)
        print(f"GIF -> {gif_path}")

    # 3. Walk 6프레임 스트립 (case1, case4, case6 SE 방향 걷기 프레임 분해 육안 검수용)
    wstrip = Image.new("RGBA", (cw * 6, ch * 3), (44, 52, 68, 255))
    for ri, cname in enumerate(("charsheet_case1", "charsheet_case4", "charsheet_case6")):
        if cname in sheets:
            im = sheets[cname]
            wstrip.alpha_composite(im.crop((0, (8 + 7) * ch, cw * 6, (8 + 8) * ch)), (0, ri * ch))
    wstrip_path = ROOT / "preview" / "charsheet_walk_strip.png"
    wstrip.save(wstrip_path)
    print(f"WALK STRIP -> {wstrip_path} (total_clipped={total_clipped})")

    # 4. Attack 6프레임 스트립 (case3 검기, case4 오다치, case6 마법활, case7 마법파동 SE 방향 6프레임 검수용)
    astrip = Image.new("RGBA", (cw * 6, ch * 4), (44, 52, 68, 255))
    for ri, cname in enumerate(("charsheet_case3", "charsheet_case4", "charsheet_case6", "charsheet_case7")):
        if cname in sheets:
            im = sheets[cname]
            astrip.alpha_composite(im.crop((0, (16 + 7) * ch, cw * 6, (16 + 8) * ch)), (0, ri * ch))
    astrip_path = ROOT / "preview" / "charsheet_attack_strip.png"
    astrip.save(astrip_path)
    print(f"ATTACK STRIP -> {astrip_path}")


def main():
    targets = sys.argv[1:] or [f"case{i}" for i in range(1, 8)]
    with ThreadPoolExecutor(max_workers=7) as ex:
        built = list(ex.map(build_one, targets))
    verify_and_make_previews(built)


if __name__ == "__main__":
    main()
