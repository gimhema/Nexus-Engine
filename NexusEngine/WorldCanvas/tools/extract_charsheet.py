"""CharSheet (2720x1530, 8방향 아이소 30° 규격 시트) → 깔끔한 투명 PNG 8장 추출기 (v2 누수 방지).

핵심 알고리즘:
1. 순백 배경(`lum >= 242, sat <= 8`)에서 외부 플러드필 시작.
2. 얇은 회색 가이드라인·발밑 타원(`lum >= 120, sat <= 26`)은 반대편 ±4px 안에 다시 순백 배경이
   있는 '얇은 선'일 때만 점프(bridge-jump)한다 → 흰 부츠·흰 양말·흰 드레스·은발 외곽선으로 절대 누수되지 않음!
3. 외부 배경이 타원·가이드라인 양쪽을 감싸고 나면, 양옆/상하/대각이 배경인 1~3px 중성 회색 선(가이드라인·발밑 타원·십자선)만
   반복적으로 깔끔하게 제거한다.
4. 캐릭터 내부에 갇힌 배경 포켓(다리 사이·팔 사이·활시위 안쪽)은 경계 픽셀의 60% 이상이 어두운 선화(`lum < 160`)로
   둘러싸인 순백 영역만 제거 → 흰 드레스·흰 교복·흰 은방울꽃·은발 내부의 순백 하이라이트는 100% 보존!
5. 1px 화이트 프린지 제거 + 8방향 동일 배율 + 발밑 중심 `(224, 468)` 정렬.
"""
import sys
from collections import deque
from pathlib import Path
from PIL import Image

ROOT = Path(r"C:\ws_git\Nexus-Engine\NexusEngine\WorldCanvas")

# CharSheet 2행 × 4열 → WorldCanvas direction_index (0=E, 1=NE, 2=N, 3=NW, 4=W, 5=SW, 6=S, 7=SE)
GRID_TO_DIR = [
    (0, 0, 6, "S"),
    (0, 1, 7, "SE"),
    (0, 2, 0, "E"),
    (0, 3, 1, "NE"),
    (1, 0, 2, "N"),
    (1, 1, 3, "NW"),
    (1, 2, 4, "W"),
    (1, 3, 5, "SW"),
]


def px_lum_sat(r, g, b):
    mx = max(r, g, b)
    mn = min(r, g, b)
    return 0.299 * r + 0.587 * g + 0.114 * b, mx - mn


def is_pure_bg(r, g, b):
    mx = max(r, g, b)
    mn = min(r, g, b)
    return mn >= 246 and (mx - mn) <= 4


def is_thin_gray_line(r, g, b, foot_zone=False):
    lum, sat = px_lum_sat(r, g, b)
    if lum >= 178.0 and sat <= 16:
        return True
    if foot_zone and lum >= 112.0 and sat <= 28:
        return True
    return False


def extract_cell(im, x0, y0, x1, y1):
    crop = im.crop((x0, y0, x1, y1)).convert("RGBA")
    w, h = crop.size
    px = crop.load()

    # 픽셀별 순백 배경 여부 미리 캐시
    pure = bytearray(w * h)
    for y in range(h):
        for x in range(w):
            r, g, b, _ = px[x, y]
            if is_pure_bg(r, g, b):
                pure[y * w + x] = 1

    # 발밑 높이 추정 — 캐릭터 하단 영역(하단 25% ~ 5%)에서 수평 중앙부 비-순백/비-가이드라인 픽셀
    # (회색 타원은 두께가 2~3px 이고 가로 전체 폭에 걸쳐 얇게 존재)
    foot_y = int(h * 0.94)
    for y in range(h - 1, int(h * 0.65), -1):
        solid_cnt = 0
        for x in range(int(w * 0.30), int(w * 0.70)):
            r, g, b, _ = px[x, y]
            lum, sat = px_lum_sat(r, g, b)
            # 캐릭터 신발 외곽선이나 유채색/어두운 신발 픽셀
            if lum < 110.0 or (lum < 210.0 and sat > 18):
                solid_cnt += 1
        if solid_cnt >= 6:
            foot_y = y
            break
    foot_zone_top = max(0, foot_y - 115)

    # 1. 외부 순백 플러드필 + 얇은 회색 가이드라인/발밑 타원 브리지 점프!
    #    선 반대편 ±4px 안에 순백 배경이 있을 때만 회색 선을 넘는다 → 흰 옷/부츠/은발로 절대 침투 불가!
    bg = bytearray(w * h)
    q = deque()

    def seed(x, y):
        idx = y * w + x
        if not bg[idx] and pure[idx]:
            bg[idx] = 1
            q.append((x, y))

    for x in range(w):
        seed(x, 0)
        seed(x, h - 1)
    for y in range(h):
        seed(0, y)
        seed(w - 1, y)

    # 외곽 테두리에 닿은 가이드라인도 시드
    for x in range(w):
        for y in (0, h - 1):
            idx = y * w + x
            if not bg[idx] and is_thin_gray_line(*px[x, y][:3], foot_zone=(y >= foot_zone_top)):
                bg[idx] = 1
                q.append((x, y))
    for y in range(h):
        for x in (0, w - 1):
            idx = y * w + x
            if not bg[idx] and is_thin_gray_line(*px[x, y][:3], foot_zone=(y >= foot_zone_top)):
                bg[idx] = 1
                q.append((x, y))

    DIRS4 = ((-1, 0), (1, 0), (0, -1), (0, 1))
    while q:
        cx, cy = q.popleft()
        for dx, dy in DIRS4:
            nx, ny = cx + dx, cy + dy
            if not (0 <= nx < w and 0 <= ny < h):
                continue
            nidx = ny * w + nx
            if bg[nidx]:
                continue
            if pure[nidx]:
                bg[nidx] = 1
                q.append((nx, ny))
                continue
            # 얇은 회색 가이드라인/타원 브리지 점프 검사 (발밑 타원은 최대 8px, 일반 가이드라인은 5px)
            r, g, b, _ = px[nx, ny]
            fz = ny >= foot_zone_top
            if is_thin_gray_line(r, g, b, foot_zone=fz):
                max_jump = 9 if fz else 6
                for step in range(2, max_jump):
                    jx, jy = cx + dx * step, cy + dy * step
                    if not (0 <= jx < w and 0 <= jy < h):
                        break
                    jidx = jy * w + jx
                    if pure[jidx]:
                        # 중간 픽셀들이 모두 얇은 회색 선인지 확인
                        ok = True
                        for s in range(1, step):
                            mx, my = cx + dx * s, cy + dy * s
                            if not is_thin_gray_line(*px[mx, my][:3], foot_zone=(my >= foot_zone_top)):
                                ok = False
                                break
                        if ok:
                            for s in range(1, step + 1):
                                mx, my = cx + dx * s, cy + dy * s
                                midx = my * w + mx
                                if not bg[midx]:
                                    bg[midx] = 1
                                    q.append((mx, my))
                        break
                    elif not is_thin_gray_line(*px[jx, jy][:3], foot_zone=(jy >= foot_zone_top)):
                        break

    # 2. 외부 배경이 양옆/상하/대각을 감싼 1~4px 중성 회색 가이드라인·발밑 타원·십자선 깔끔하게 제거!
    for _ in range(7):
        to_cut = []
        for y in range(2, h - 2):
            fz = y >= foot_zone_top
            for x in range(2, w - 2):
                idx = y * w + x
                if bg[idx]:
                    continue
                r, g, b, _ = px[x, y]
                lum, sat = px_lum_sat(r, g, b)
                is_guide = (lum >= 166.0 and sat <= 18) or (fz and lum >= 105.0 and sat <= 28)
                if not is_guide:
                    continue
                v_open = (bg[(y - 2) * w + x] or bg[(y - 1) * w + x]) and (bg[(y + 1) * w + x] or bg[(y + 2) * w + x])
                h_open = (bg[y * w + (x - 2)] or bg[y * w + (x - 1)]) and (bg[y * w + (x + 1)] or bg[y * w + (x + 2)])
                d1_open = bg[(y - 2) * w + (x - 2)] and bg[(y + 2) * w + (x + 2)]
                d2_open = bg[(y - 2) * w + (x + 2)] and bg[(y + 2) * w + (x - 2)]
                if v_open or h_open or d1_open or d2_open:
                    to_cut.append(idx)
        if not to_cut:
            break
        for idx in to_cut:
            bg[idx] = 1

    # 3. 발밑 타원 잔여 끝점(발밑 구역에서 3방향 이상 배경에 노출된 중성 회색 픽셀) 마무리 정리
    for _ in range(10):
        to_cut = []
        for y in range(max(1, foot_zone_top), h - 1):
            for x in range(1, w - 1):
                idx = y * w + x
                if bg[idx]:
                    continue
                r, g, b, _ = px[x, y]
                lum, sat = px_lum_sat(r, g, b)
                if lum >= 112.0 and sat <= 26:
                    bg_nb = sum(1 for dx, dy in DIRS4 if bg[(y + dy) * w + (x + dx)])
                    if bg_nb >= 3:
                        to_cut.append(idx)
        if not to_cut:
            break
        for idx in to_cut:
            bg[idx] = 1

    # 3b. Step 2/3 에서 타원 선이 지워지며 새로 외부와 연결된 순백 포켓 자동 배수 +
    #     case6 발밑 연청회색 그림자 원반(y >= foot_y - 46)은 외부 bg 에서만 플러드필(부츠 외곽선 안쪽 100% 보호!)
    disc_top = max(0, foot_y - 46)
    dq = deque()
    for y in range(h):
        for x in range(w):
            if bg[y * w + x]:
                dq.append((x, y))
    while dq:
        cx, cy = dq.popleft()
        for dx, dy in DIRS4:
            nx, ny = cx + dx, cy + dy
            if not (0 <= nx < w and 0 <= ny < h):
                continue
            nidx = ny * w + nx
            if bg[nidx]:
                continue
            if pure[nidx]:
                bg[nidx] = 1
                dq.append((nx, ny))
            elif ny >= disc_top:
                r, g, b, _ = px[nx, ny]
                lum, sat = px_lum_sat(r, g, b)
                if lum >= 186.0 and sat <= 34 and (g - r) >= 3 and (b - g) >= 2:
                    bg[nidx] = 1
                    dq.append((nx, ny))

    # 3c. 원반 제거 뒤 남은 얇은 원반 외곽선/십자선 잔여물(발밑 구역에서 배경에 2면 이상 노출된 회색) 정리
    for _ in range(8):
        to_cut = []
        for y in range(max(1, disc_top), h - 1):
            for x in range(1, w - 1):
                idx = y * w + x
                if bg[idx]:
                    continue
                r, g, b, _ = px[x, y]
                lum, sat = px_lum_sat(r, g, b)
                if (lum >= 115.0 and sat <= 30 and (g - r) >= 2) or (lum >= 165.0 and sat <= 22):
                    bg_nb = sum(1 for dx, dy in DIRS4 if bg[(y + dy) * w + (x + dx)])
                    if bg_nb >= 3 or (bg_nb >= 2 and (g - r) >= 3):
                        to_cut.append(idx)
        if not to_cut:
            break
        for idx in to_cut:
            bg[idx] = 1

    # 4. 캐릭터 내부에 완전히 갇힌 배경 포켓(다리 사이·활시위 안쪽 등) 제거:
    #    초순백(min>=249, sat<=3) 비중이 높고(>=68%) 경계가 어두운 선화(lum < 158, >=62%)로 둘러싸인 포켓만 제거!
    #    → 흰 드레스(case6, RGB~230,234,243)·흰 교복·은발·흰 은방울꽃은 100% 보호!
    visited = bytearray(w * h)
    for y in range(1, h - 1):
        for x in range(1, w - 1):
            idx = y * w + x
            if bg[idx] or visited[idx]:
                continue
            r0, g0, b0, _ = px[x, y]
            if not (min(r0, g0, b0) >= 249 and (max(r0, g0, b0) - min(r0, g0, b0)) <= 3):
                continue
            comp = []
            border = []
            ultra_white = 0
            pq = deque([(x, y)])
            visited[idx] = 1
            while pq:
                cx, cy = pq.popleft()
                comp.append((cx, cy))
                cr, cg, cb, _ = px[cx, cy]
                if min(cr, cg, cb) >= 248 and (max(cr, cg, cb) - min(cr, cg, cb)) <= 4:
                    ultra_white += 1
                for dx, dy in DIRS4:
                    nx, ny = cx + dx, cy + dy
                    if not (0 <= nx < w and 0 <= ny < h):
                        continue
                    nidx = ny * w + nx
                    if bg[nidx] or visited[nidx]:
                        continue
                    nr, ng, nb, _ = px[nx, ny]
                    nlum, nsat = px_lum_sat(nr, ng, nb)
                    if (min(nr, ng, nb) >= 245 and nsat <= 5) or (nlum >= 192.0 and nsat <= 12):
                        visited[nidx] = 1
                        pq.append((nx, ny))
                    else:
                        border.append((nlum, nsat))
            if len(comp) >= 18 and ultra_white >= len(comp) * 0.72 and border:
                # 경계가 어두운 선화(lum < 168)이고 라벤더-흰 옷 음영(lum > 208)이 적을 때 제거 (활시위 안쪽·다리 사이!)
                dark_border = sum(1 for l, _ in border if l < 170.0)
                pale_cloth = sum(1 for l, _ in border if l > 208.0)
                if dark_border >= len(border) * 0.62 and pale_cloth <= len(border) * 0.16:
                    for cx, cy in comp:
                        bg[cy * w + cx] = 1

    # 5. 고립된 소형 회색 잡티 컴포넌트 제거 (메인 캐릭터 0.8% 미만 & 중성 회색 70% 이상)
    comp_id = [-1] * (w * h)
    comps = []
    for y in range(h):
        for x in range(w):
            idx = y * w + x
            if bg[idx] or comp_id[idx] != -1:
                continue
            cid = len(comps)
            cells = []
            cq = deque([(x, y)])
            comp_id[idx] = cid
            while cq:
                cx, cy = cq.popleft()
                cells.append((cx, cy))
                for dx in (-1, 0, 1):
                    for dy in (-1, 0, 1):
                        if dx == 0 and dy == 0:
                            continue
                        nx, ny = cx + dx, cy + dy
                        if 0 <= nx < w and 0 <= ny < h:
                            nidx = ny * w + nx
                            if not bg[nidx] and comp_id[nidx] == -1:
                                comp_id[nidx] = cid
                                cq.append((nx, ny))
            comps.append(cells)

    if comps:
        main_len = max(len(c) for c in comps)
        for cells in comps:
            if len(cells) < max(120, int(main_len * 0.008)):
                neutral = sum(1 for cx, cy in cells if px_lum_sat(*px[cx, cy][:3])[1] <= 26)
                if neutral >= len(cells) * 0.72:
                    for cx, cy in cells:
                        bg[cy * w + cx] = 1

    # 6. 알파 적용 + 1px 외곽 화이트 프린지 제거 (un-premultiply against white)
    out = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    opx = out.load()
    for y in range(h):
        for x in range(w):
            idx = y * w + x
            if bg[idx]:
                continue
            r, g, b, _ = px[x, y]
            touches_bg = False
            for dx, dy in DIRS4:
                nx, ny = x + dx, y + dy
                if 0 <= nx < w and 0 <= ny < h and bg[ny * w + nx]:
                    touches_bg = True
                    break
            if touches_bg:
                lum, sat = px_lum_sat(r, g, b)
                if lum > 180.0 and sat < 26:
                    alpha = max(0.0, min(1.0, (250.0 - lum) / 88.0))
                    if alpha < 0.08:
                        continue
                    nr = int(max(0, min(255, (r - 255.0 * (1.0 - alpha)) / alpha)))
                    ng = int(max(0, min(255, (g - 255.0 * (1.0 - alpha)) / alpha)))
                    nb = int(max(0, min(255, (b - 255.0 * (1.0 - alpha)) / alpha)))
                    opx[x, y] = (nr, ng, nb, int(round(alpha * 255)))
                else:
                    opx[x, y] = (r, g, b, 255)
            else:
                opx[x, y] = (r, g, b, 255)

    # 7. 최종 bbox 및 발밑 중심(feet_cx, feet_bot) 측정
    bbox = out.getbbox()
    if not bbox:
        return out, w * 0.5, h * 0.9, (0, 0, w, h)
    bx0, by0, bx1, by1 = bbox
    foot_xs = []
    foot_band = max(by0, by1 - max(18, int((by1 - by0) * 0.09)))
    for y in range(foot_band, by1):
        for x in range(bx0, bx1):
            if opx[x, y][3] > 160:
                foot_xs.append(x)
    feet_cx = (min(foot_xs) + max(foot_xs)) * 0.5 if foot_xs else (bx0 + bx1) * 0.5
    return out, feet_cx, float(by1), bbox


def extract_sheet(case_name: str, out_subdir: str | None = None, canvas_w=448, canvas_h=528, target_char_h=376, foot_y_dst=468):
    src = ROOT / "reference" / "CharSheet" / f"{case_name}.webp"
    out_dir = ROOT / "sprites" / "charsheet" / (out_subdir or case_name)
    out_dir.mkdir(parents=True, exist_ok=True)
    im = Image.open(src).convert("RGBA")

    row_ys = [(196, 792), (852, 1446)]
    col_xs = [(80, 745), (745, 1380), (1380, 2005), (2005, 2660)]

    extracted = {}
    heights = []
    for r, c, dir_k, label in GRID_TO_DIR:
        x0, x1 = col_xs[c]
        y0, y1 = row_ys[r]
        cut, fcx, fbot, bbox = extract_cell(im, x0, y0, x1, y1)
        ch = bbox[3] - bbox[1]
        heights.append(ch)
        extracted[dir_k] = (cut, fcx, fbot, bbox, label)

    avg_h = sum(heights) / len(heights)
    scale = target_char_h / avg_h

    for dir_k in range(8):
        cut, fcx, fbot, bbox, label = extracted[dir_k]
        nw = max(1, int(round(cut.width * scale)))
        nh = max(1, int(round(cut.height * scale)))
        resized = cut.resize((nw, nh), Image.Resampling.LANCZOS)

        dx = int(round(canvas_w * 0.5 - fcx * scale))
        dy = int(round(foot_y_dst - fbot * scale))

        canvas = Image.new("RGBA", (canvas_w, canvas_h), (0, 0, 0, 0))
        canvas.alpha_composite(resized, (dx, dy))
        out_path = out_dir / f"dir_{dir_k}.png"
        canvas.save(out_path)
        cb = canvas.getbbox()
        print(f"dir_{dir_k} ({label}): scale={scale:.3f}, placed_bbox={cb} -> {out_path.name}")

    chk = Image.new("RGBA", (canvas_w * 4, canvas_h * 2), (44, 52, 68, 255))
    order = [6, 7, 0, 1, 2, 3, 4, 5]
    for i, k in enumerate(order):
        p = Image.open(out_dir / f"dir_{k}.png")
        chk.alpha_composite(p, ((i % 4) * canvas_w, (i // 4) * canvas_h))
    chk_path = ROOT / "preview" / f"extract_check_{case_name}.png"
    chk_path.parent.mkdir(parents=True, exist_ok=True)
    chk.save(chk_path)
    print(f"CHECK SHEET -> {chk_path}")


if __name__ == "__main__":
    targets = sys.argv[1:] or [f"case{i}" for i in range(1, 8)]
    for name in targets:
        print(f"=== {name} ===", flush=True)
        extract_sheet(name)
