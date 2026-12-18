// 이펙트 생성기 (FX) — 사양 파일(fx/<이름>.fx.json)을 플립북 시트로 굽는다.
//
// 이펙트는 **실행 중에 계산하지 않는다**. 빛·번짐·불티·연기를 여기서 프레임마다 벡터로 그려
// 시트(.png + .sheet.ron)로 구워 두고, 엔진(WorldEditor)은 그 칸을 재생만 한다 — 저사양 목표.
// 문법·작업 기준은 FX_GUIDE.md 가 원본이다.
//
// 실행:
//   node tools/build_effects.mjs                 # fx/ 의 모든 사양 → sprites/fx/*.canvas + 빌드
//   node tools/build_effects.mjs slash hit_spark # 이름만 골라
//   node tools/build_effects.mjs --no-build      # .canvas 만 쓰고 빌드는 하지 않음
//   node tools/build_effects.mjs --list          # 층 종류와 매개변수 표
//
// 결과: sprites/fx/<이름>.canvas (손으로 고치지 말 것 — 사양을 고친다)
//       → <out>/<이름>.png + .sheet.ron (기본 out = ../WorldEditor/projects/demo/assets/fx)
// 빌드는 target/release/worldcanvas(.exe) 를 부른다 — 없으면 `cargo build --release` 먼저.

import { readFileSync, writeFileSync, readdirSync, mkdirSync, existsSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { spawnSync } from "node:child_process";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const SPEC_DIR = join(ROOT, "fx");
const CANVAS_DIR = join(ROOT, "sprites", "fx");
const DEFAULT_OUT = resolve(ROOT, "..", "WorldEditor", "projects", "demo", "assets", "fx");

// ── 숫자·색·시간 곡선 ─────────────────────────────────────────────────────────

/** 캔버스 수 — 소수 둘째 자리까지 (파일이 쓸데없이 길어지지 않게). */
const n = (v) => {
  const r = Math.round(v * 100) / 100;
  return Object.is(r, -0) ? "0" : String(r);
};

/** 결정적 난수 (mulberry32) — 같은 seed 면 같은 그림. */
function rng(seed) {
  let a = (seed >>> 0) || 1;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const EASE = {
  linear: (t) => t,
  in: (t) => t * t,
  out: (t) => 1 - (1 - t) * (1 - t),
  inout: (t) => (t < 0.5 ? 2 * t * t : 1 - 2 * (1 - t) * (1 - t)),
};

/** [from, to] 또는 수 하나를 시각 t(0~1)의 값으로. */
function at(v, t, ease = "linear") {
  if (Array.isArray(v)) {
    const e = (EASE[ease] ?? EASE.linear)(t);
    return v[0] + (v[1] - v[0]) * e;
  }
  return v;
}

/** "#rrggbb" 에 알파(0~1)를 붙인 "#rrggbbaa". 이미 aa 가 있으면 곱한다. */
function rgba(hex, alpha = 1) {
  const h = hex.replace("#", "");
  const base = h.length === 8 ? parseInt(h.slice(6, 8), 16) / 255 : 1;
  const a = Math.max(0, Math.min(1, base * alpha));
  return `#${h.slice(0, 6)}${Math.round(a * 255).toString(16).padStart(2, "0")}`;
}

// ── 좌표 — 방향 회전 ───────────────────────────────────────────────────────────
// 그림은 늘 **동쪽(오른쪽)을 보는** 모양으로 적는다. 방향 d 는 화면에서 반시계로 d·360/N 도 돌린다
// (엔진 direction_index 규약: 0 = 동, 반시계로 증가 — 그림 좌표는 y 가 아래라 부호가 뒤집힌다).

function frameCtx(cell, angle) {
  const c = cell / 2;
  const cos = Math.cos(angle);
  const sin = Math.sin(angle);
  return {
    c,
    /** 가운데 기준 (dx, dy) → 그림 좌표 (돌린 뒤). */
    p(dx, dy) {
      return [c + dx * cos + dy * sin, c - dx * sin + dy * cos];
    },
    /** 회전 각 (도) — ellipse rot 에 더한다. 그림 좌표는 y 가 아래라 시계 방향이 +. */
    rotDeg: (-angle * 180) / Math.PI,
  };
}

const pt = (xy) => `${n(xy[0])} ${n(xy[1])}`;

// ── 층 종류 ───────────────────────────────────────────────────────────────────
// 모든 층 공통: color, alpha([from,to]), ease, start·end (그 층이 보이는 시각 구간 0~1),
// x·y (가운데에서 옮김, px — 동쪽을 보는 그림 기준).
// 각 함수는 (층, 그 층의 시각 u 0~1, ctx) → vector 줄들.

const LAYERS = {
  glow: {
    doc: "부드러운 빛 덩어리 — radius, squash(세로÷가로)",
    draw(L, u, x) {
      const r = at(L.radius ?? 20, u, L.ease);
      const s = L.squash ?? 1;
      const [cx, cy] = x.p(L.x ?? 0, L.y ?? 0);
      return [`glow ${n(cx)} ${n(cy)} ${n(r)} ${n(r * s)} ${rgba(L.color, at(L.alpha ?? 1, u, L.ease))}`];
    },
  },
  ring: {
    doc: "퍼지는 고리 — radius, width, squash",
    draw(L, u, x) {
      const r = at(L.radius ?? [4, 30], u, L.ease);
      const w = at(L.width ?? [4, 1], u, L.ease);
      const s = L.squash ?? 1;
      const [cx, cy] = x.p(L.x ?? 0, L.y ?? 0);
      return [
        `ellipse ${n(cx)} ${n(cy)} ${n(r)} ${n(r * s)} ${n(x.rotDeg)} stroke ${rgba(L.color, at(L.alpha ?? 1, u, L.ease))} ${n(Math.max(0.3, w))}`,
      ];
    },
  },
  burst: {
    doc: "방사형 빛살 — count, inner, outer(길이 끝), width, seed, jitter(0~1)",
    draw(L, u, x) {
      const r = rng(L.seed ?? 1);
      const out = [];
      const count = L.count ?? 8;
      const col = rgba(L.color, at(L.alpha ?? 1, u, L.ease));
      for (let i = 0; i < count; i++) {
        const a = (i / count) * Math.PI * 2 + (r() - 0.5) * (L.jitter ?? 0.4);
        const k = 1 - (L.jitter ?? 0.4) * 0.5 * r();
        const r0 = at(L.inner ?? [2, 10], u, L.ease) * k;
        const r1 = at(L.outer ?? [8, 30], u, L.ease) * k;
        const w = at(L.width ?? [3, 0.5], u, L.ease);
        const ox = (L.x ?? 0) + (L.spawn_w ? (r() - 0.5) * L.spawn_w : 0);
        const oy = (L.y ?? 0) + (L.spawn_h ? (r() - 0.5) * L.spawn_h : 0);
        const a0 = x.p(ox + Math.cos(a) * r0, oy + Math.sin(a) * r0);
        const a1 = x.p(ox + Math.cos(a) * r1, oy + Math.sin(a) * r1);
        out.push(`stroke ${col} ${n(Math.max(0.2, w))} ${n(0.2)} d M ${pt(a0)} L ${pt(a1)}`);
      }
      return out;
    },
  },
  sparks: {
    doc: "구워 둔 입자 — count, seed, speed([최소,최대] px/클립), angle(도, 0 = 동), spread(도), gravity(px, + 아래), size, streak(꼬리 길이 비율)",
    draw(L, u, x) {
      const r = rng(L.seed ?? 7);
      const out = [];
      const count = L.count ?? 12;
      const [s0, s1] = L.speed ?? [20, 40];
      const spread = ((L.spread ?? 360) * Math.PI) / 180;
      const center = ((L.angle ?? 0) * Math.PI) / 180;
      const g = L.gravity ?? 0;
      for (let i = 0; i < count; i++) {
        // 그림 좌표의 각 (y 아래) — 0 = 동, 반시계 + 를 맞추려 sin 을 뒤집는다
        const a = center + (r() - 0.5) * spread;
        const sp = s0 + (s1 - s0) * r();
        const life = 0.6 + 0.4 * r(); // 입자마다 수명이 조금씩 다르다
        const v = Math.min(1, u / life);
        if (u > life) continue;
        const e = EASE.out(v);
        const dx = Math.cos(a) * sp * e;
        const dy = -Math.sin(a) * sp * e + g * v * v;
        const size = at(L.size ?? [2.5, 0.6], v);
        const col = rgba(L.color, at(L.alpha ?? [1, 0], v));
        const ox = (L.x ?? 0) + (L.spawn_w ? (r() - 0.5) * L.spawn_w : 0);
        const oy = (L.y ?? 0) + (L.spawn_h ? (r() - 0.5) * L.spawn_h : 0);
        const head = x.p(ox + dx, oy + dy);
        if (L.streak) {
          const back = 1 - L.streak;
          const tail = x.p(ox + dx * back, oy + dy * back - g * v * v * L.streak * 0.5);
          out.push(`stroke ${col} ${n(0.2)} ${n(Math.max(0.3, size))} d M ${pt(tail)} L ${pt(head)}`);
        } else {
          out.push(`ellipse ${n(head[0])} ${n(head[1])} ${n(size)} ${n(size)} fill ${col}`);
        }
      }
      return out;
    },
  },
  slash: {
    doc: "베기 궤적 — radius, arc([시작,끝] 도, 0 = 동, 반시계 +), width, tail(꼬리 비율 0~1), squash",
    draw(L, u, x) {
      const [d0, d1] = L.arc ?? [120, -60];
      const reveal = EASE.out(Math.min(1, u / (L.reveal ?? 0.45)));
      const head = d0 + (d1 - d0) * reveal;
      const tailFrac = L.tail ?? 0.7;
      const tail = d0 + (d1 - d0) * Math.max(0, reveal - tailFrac);
      const r = at(L.radius ?? 28, u, L.ease);
      const s = L.squash ?? 0.75;
      const w = at(L.width ?? [7, 2], u, L.ease);
      const col = rgba(L.color, at(L.alpha ?? [1, 0], u, "in"));
      const steps = L.steps ?? 10;
      const pts = [];
      for (let i = 0; i <= steps; i++) {
        const deg = tail + ((head - tail) * i) / steps;
        const a = (deg * Math.PI) / 180;
        pts.push(x.p((L.x ?? 0) + Math.cos(a) * r, (L.y ?? 0) - Math.sin(a) * r * s));
      }
      if (Math.abs(head - tail) < 1) return [];
      const d = `M ${pt(pts[0])} ` + pts.slice(1).map((q) => `L ${pt(q)}`).join(" ");
      const lines = [`stroke ${col} ${n(0.3)} ${n(Math.max(0.4, w))} d ${d}`];
      if (L.edge) {
        lines.push(`stroke ${rgba(L.edge, at(L.alpha ?? [1, 0], u, "in"))} ${n(0.2)} ${n(Math.max(0.3, w * 0.35))} d ${d}`);
      }
      return lines;
    },
  },
  orb: {
    doc: "투사체 구슬 — radius, pulse(크기 흔들림 비율), core(가운데 색), trail(꼬리 길이 px, 서쪽으로)",
    draw(L, u, x) {
      const pulse = 1 + (L.pulse ?? 0.15) * Math.sin(u * Math.PI * 2);
      const r = (L.radius ?? 6) * pulse;
      const ox = L.x ?? 0;
      const oy = L.y ?? 0;
      const [cx, cy] = x.p(ox, oy);
      const out = [];
      const a = at(L.alpha ?? 1, u);
      if (L.trail) {
        const tail = x.p(ox - L.trail, oy);
        out.push(`stroke ${rgba(L.color, a * 0.7)} ${n(0.3)} ${n(r * 1.6)} d M ${pt(tail)} L ${n(cx)} ${n(cy)}`);
      }
      out.push(`glow ${n(cx)} ${n(cy)} ${n(r * 2.4)} ${n(r * 2.4)} ${rgba(L.color, a * 0.8)}`);
      out.push(`ellipse ${n(cx)} ${n(cy)} ${n(r)} ${n(r)} fill ${rgba(L.core ?? "#ffffff", a)} rgrad ${rgba(L.color, a)}`);
      return out;
    },
  },
  smoke: {
    doc: "연기·먼지 뭉치 (알파 섞기와 어울림) — count, seed, radius([처음,끝]), drift(px 위로), spread(px)",
    draw(L, u, x) {
      const r = rng(L.seed ?? 3);
      const out = [];
      const count = L.count ?? 6;
      for (let i = 0; i < count; i++) {
        const a = r() * Math.PI * 2;
        const dist = (L.spread ?? 14) * (0.4 + 0.6 * r()) * EASE.out(u);
        const rise = (L.drift ?? 10) * u * (0.6 + 0.4 * r());
        const rad = at(L.radius ?? [4, 12], u, "out") * (0.7 + 0.5 * r());
        const [cx, cy] = x.p((L.x ?? 0) + Math.cos(a) * dist, (L.y ?? 0) + Math.sin(a) * dist * 0.6 - rise);
        const col = rgba(L.color, at(L.alpha ?? [0.7, 0], u));
        out.push(`ellipse ${n(cx)} ${n(cy)} ${n(rad)} ${n(rad * 0.85)} fill ${col} rgrad ${rgba(L.color, 0)}`);
      }
      return out;
    },
  },
  circle: {
    doc: "바닥 마법진 (위에서 본 모양 — place: Ground) — radius, spokes(살 수), marks(둘레 눈금 수), spin(도/클립), width",
    draw(L, u, x) {
      const r = at(L.radius ?? 40, u, L.ease);
      const col = rgba(L.color, at(L.alpha ?? 1, u, L.ease));
      const w = L.width ?? 1.6;
      const turn = ((L.spin ?? 90) * u * Math.PI) / 180;
      const [cx, cy] = x.p(L.x ?? 0, L.y ?? 0);
      const out = [
        `ellipse ${n(cx)} ${n(cy)} ${n(r)} ${n(r)} stroke ${col} ${n(w)}`,
        `ellipse ${n(cx)} ${n(cy)} ${n(r * 0.78)} ${n(r * 0.78)} stroke ${col} ${n(w * 0.7)}`,
      ];
      const spokes = L.spokes ?? 6;
      // 안쪽 다각형 + 가운데로 모이는 살
      if (spokes >= 3) {
        const pts = [];
        for (let i = 0; i < spokes; i++) {
          const a = turn + (i / spokes) * Math.PI * 2;
          pts.push([cx + Math.cos(a) * r * 0.78, cy + Math.sin(a) * r * 0.78]);
        }
        out.push(`path stroke ${col} ${n(w * 0.8)} d M ${pt(pts[0])} ` + pts.slice(1).map((q) => `L ${pt(q)}`).join(" ") + " Z");
        for (const q of pts) {
          const inner = [cx + (q[0] - cx) * 0.4, cy + (q[1] - cy) * 0.4];
          out.push(`stroke ${col} ${n(w * 0.8)} ${n(w * 0.3)} d M ${pt(q)} L ${pt(inner)}`);
        }
      }
      const marks = L.marks ?? 16;
      for (let i = 0; i < marks; i++) {
        const a = -turn + (i / marks) * Math.PI * 2;
        const p0 = [cx + Math.cos(a) * r * 0.84, cy + Math.sin(a) * r * 0.84];
        const p1 = [cx + Math.cos(a) * r * 0.95, cy + Math.sin(a) * r * 0.95];
        out.push(`stroke ${col} ${n(w)} ${n(w * 0.4)} d M ${pt(p0)} L ${pt(p1)}`);
      }
      return out;
    },
  },
  shards: {
    doc: "튀어 오르는 조각 (돌·얼음) — count, seed, height(px), spread(px), size, edge(테두리 색)",
    draw(L, u, x) {
      const r = rng(L.seed ?? 5);
      const out = [];
      const count = L.count ?? 6;
      for (let i = 0; i < count; i++) {
        const a = r() * Math.PI * 2;
        const dist = (L.spread ?? 20) * (0.3 + 0.7 * r()) * u;
        const hop = (L.height ?? 24) * (0.6 + 0.4 * r()) * 4 * u * (1 - u);
        const sz = (L.size ?? 5) * (0.6 + 0.6 * r()) * (1 - 0.4 * u);
        const spin = r() * Math.PI + u * 4 * (r() - 0.5);
        const ox = (L.x ?? 0) + Math.cos(a) * dist;
        const oy = (L.y ?? 0) + Math.sin(a) * dist * 0.5 - hop;
        const pts = [0, 1, 2, 3].map((k) => {
          const b = spin + (k / 4) * Math.PI * 2 + (k % 2 ? 0.3 : 0);
          const rr = sz * (k % 2 ? 0.6 : 1);
          return x.p(ox + Math.cos(b) * rr, oy + Math.sin(b) * rr);
        });
        const col = rgba(L.color, at(L.alpha ?? 1, u, L.ease));
        const edge = L.edge ? ` stroke ${rgba(L.edge, at(L.alpha ?? 1, u, L.ease))} 1` : "";
        out.push(`path fill ${col}${edge} d M ${pt(pts[0])} L ${pt(pts[1])} L ${pt(pts[2])} L ${pt(pts[3])} Z`);
      }
      return out;
    },
  },
  cracks: {
    doc: "바닥 균열 (위에서 본 모양) — count, seed, length([처음,끝] px), width, kinks(꺾임 수)",
    draw(L, u, x) {
      const r = rng(L.seed ?? 9);
      const out = [];
      const count = L.count ?? 5;
      const kinks = L.kinks ?? 3;
      const len = at(L.length ?? [4, 40], u, "out");
      const col = rgba(L.color, at(L.alpha ?? 1, u, L.ease));
      for (let i = 0; i < count; i++) {
        let a = (i / count) * Math.PI * 2 + (r() - 0.5) * 0.6;
        let px = L.x ?? 0;
        let py = L.y ?? 0;
        let d = `M ${pt(x.p(px, py))}`;
        for (let k = 0; k < kinks; k++) {
          a += (r() - 0.5) * 0.9;
          px += (Math.cos(a) * len) / kinks;
          py += (Math.sin(a) * len) / kinks;
          d += ` L ${pt(x.p(px, py))}`;
        }
        out.push(`stroke ${col} ${n(L.width ?? 2.2)} ${n(0.3)} d ${d}`);
      }
      return out;
    },
  },
  fangs: {
    doc: "물기 이빨 자국 — count(위아래 각 송곳니 수), width(폭), length(이빨 길이), gap([벌림,다묾]), edge(테두리 색)",
    draw(L, u, x) {
      const count = L.count ?? 4;
      const span = L.width ?? 34;
      const len = L.length ?? 11;
      const gap = at(L.gap ?? [14, 1.5], Math.min(1, u / (L.snap ?? 0.45)), "in");
      const alpha = at(L.alpha ?? [1, 0], u, L.ease ?? "in");
      const col = rgba(L.color, alpha);
      const edge = L.edge ? ` stroke ${rgba(L.edge, alpha)} 1.1` : "";
      const ox = L.x ?? 0;
      const oy = L.y ?? 0;
      const out = [];
      for (const dir of [-1, 1]) {
        const baseY = oy + dir * gap;
        for (let i = 0; i < count; i++) {
          const frac = count === 1 ? 0 : (i / (count - 1)) * 2 - 1;
          const cx = ox + frac * (span * 0.5);
          // 바깥쪽 송곳니가 더 크고 날카롭게
          const outer = 0.72 + 0.38 * Math.abs(frac);
          const arch = (1 - frac * frac) * 3.5;
          const by = baseY + dir * arch;
          const halfW = (span / (count * 2.15)) * (0.85 + 0.2 * Math.abs(frac));
          const tipY = by - dir * len * outer;
          const pL = x.p(cx - halfW, by);
          const pR = x.p(cx + halfW, by);
          const pT = x.p(cx, tipY);
          out.push(`path fill ${col}${edge} d M ${pt(pL)} L ${pt(pT)} L ${pt(pR)} Z`);
        }
      }
      return out;
    },
  },
  rock: {
    doc: "회전하는 돌덩이 투사체 (되풀이용) — radius, seed, sides(각 수), spin(도/클립), edge, highlight, trail(꼬리 px, 서쪽)",
    draw(L, u, x) {
      const r = rng(L.seed ?? 17);
      const rad = L.radius ?? 9;
      const sides = L.sides ?? 7;
      const radii = [];
      for (let i = 0; i < sides; i++) radii.push(rad * (0.72 + 0.42 * r()));
      const spin = ((L.spin ?? 360) * u * Math.PI) / 180;
      const ox = L.x ?? 0;
      const oy = L.y ?? 0;
      const a = at(L.alpha ?? 1, u, L.ease);
      const out = [];
      if (L.trail) {
        const tail = x.p(ox - L.trail, oy);
        const head = x.p(ox, oy);
        const tCol = rgba(L.trail_color ?? L.highlight ?? L.color, a * 0.45);
        out.push(`stroke ${tCol} ${n(0.4)} ${n(rad * 1.1)} d M ${pt(tail)} L ${pt(head)}`);
      }
      const pts = [];
      for (let i = 0; i < sides; i++) {
        const ang = spin + (i / sides) * Math.PI * 2;
        pts.push(x.p(ox + Math.cos(ang) * radii[i], oy + Math.sin(ang) * radii[i]));
      }
      const col = rgba(L.color, a);
      const edge = L.edge ? ` stroke ${rgba(L.edge, a)} 1.3` : "";
      out.push(`path fill ${col}${edge} d M ${pt(pts[0])} ` + pts.slice(1).map((q) => `L ${pt(q)}`).join(" ") + " Z");
      if (L.highlight) {
        const hPts = [0, 1, 2].map((k) => {
          const ang = spin + (k / sides) * Math.PI * 2 - 0.8;
          return x.p(ox - rad * 0.2 + Math.cos(ang) * rad * 0.42, oy - rad * 0.2 + Math.sin(ang) * rad * 0.35);
        });
        out.push(`path fill ${rgba(L.highlight, a * 0.75)} d M ${pt(hPts[0])} L ${pt(hPts[1])} L ${pt(hPts[2])} Z`);
      }
      return out;
    },
  },
  bubbles: {
    doc: "끊김 없이 떠오르는 거품 (되풀이용) — count, seed, radius([최소,최대]), spread(가로 px), rise(위로 px), rim(테두리 색)",
    draw(L, u, x) {
      const r = rng(L.seed ?? 13);
      const count = L.count ?? 8;
      const spread = L.spread ?? 24;
      const rise = L.rise ?? 36;
      const [r0, r1] = Array.isArray(L.radius) ? L.radius : [L.radius ?? 3, (L.radius ?? 3) * 1.4];
      const ox = L.x ?? 0;
      const oy = L.y ?? 0;
      const baseA = typeof L.alpha === "number" ? L.alpha : 0.9;
      const out = [];
      for (let i = 0; i < count; i++) {
        const phase = r();
        const bx = (r() - 0.5) * 2 * spread;
        const wobbleAmp = 2 + r() * 4;
        const wobbleFreq = 1 + Math.floor(r() * 2);
        const rad = r0 + (r1 - r0) * r();
        const v = (u + phase) % 1;
        const fade = Math.sin(v * Math.PI);
        if (fade < 0.05) continue;
        const dx = bx + Math.sin((v * wobbleFreq + phase) * Math.PI * 2) * wobbleAmp;
        const dy = (0.5 - v) * rise;
        const [cx, cy] = x.p(ox + dx, oy + dy);
        const a = baseA * fade;
        const curR = rad * (0.75 + 0.35 * v);
        out.push(`ellipse ${n(cx)} ${n(cy)} ${n(curR)} ${n(curR)} fill ${rgba(L.color, a * 0.55)}`);
        out.push(`ellipse ${n(cx)} ${n(cy)} ${n(curR)} ${n(curR)} stroke ${rgba(L.rim ?? L.color, a)} 1`);
      }
      return out;
    },
  },
  bolt: {
    doc: "지그재그 번개 줄기 — from([x,y]), to([x,y]), segments, jitter(px), width, branches(곁가지 수), core(중심 선 색), seed",
    draw(L, u, x) {
      const steps = L.flicker_steps ?? 4;
      const r = rng((L.seed ?? 11) + Math.floor(u * steps) * 97);
      const [x0, y0] = L.from ?? [0, -44];
      const [x1, y1] = L.to ?? [0, 38];
      const segs = L.segments ?? 7;
      const jit = L.jitter ?? 10;
      const ox = L.x ?? 0;
      const oy = L.y ?? 0;
      const dx = x1 - x0;
      const dy = y1 - y0;
      const len = Math.hypot(dx, dy) || 1;
      const nx = -dy / len;
      const ny = dx / len;
      const raw = [];
      for (let i = 0; i <= segs; i++) {
        const f = i / segs;
        const off = i === 0 || i === segs ? 0 : (r() - 0.5) * 2 * jit;
        raw.push([ox + x0 + dx * f + nx * off, oy + y0 + dy * f + ny * off]);
      }
      const pts = raw.map((q) => x.p(q[0], q[1]));
      const d = `M ${pt(pts[0])} ` + pts.slice(1).map((q) => `L ${pt(q)}`).join(" ");
      const a = at(L.alpha ?? [1, 0], u, L.ease ?? "in");
      const w = at(L.width ?? [5, 1.2], u, L.ease ?? "out");
      const out = [`stroke ${rgba(L.color, a)} ${n(Math.max(0.4, w))} ${n(Math.max(0.3, w * 0.55))} d ${d}`];
      if (L.core) {
        out.push(`stroke ${rgba(L.core, a)} ${n(Math.max(0.3, w * 0.42))} ${n(Math.max(0.2, w * 0.25))} d ${d}`);
      }
      const branches = L.branches ?? 2;
      for (let b = 0; b < branches; b++) {
        const idx = 1 + Math.floor(r() * Math.max(1, segs - 2));
        const start = raw[idx];
        const side = r() < 0.5 ? -1 : 1;
        const bLen = len * (0.2 + 0.22 * r());
        const mid = [
          start[0] + (dx / len) * bLen * 0.55 + nx * side * bLen * 0.45,
          start[1] + (dy / len) * bLen * 0.55 + ny * side * bLen * 0.45,
        ];
        const end = [
          mid[0] + (dx / len) * bLen * 0.5 + nx * side * bLen * 0.35 + (r() - 0.5) * 6,
          mid[1] + (dy / len) * bLen * 0.5 + ny * side * bLen * 0.35 + (r() - 0.5) * 6,
        ];
        const bd = `M ${pt(x.p(start[0], start[1]))} L ${pt(x.p(mid[0], mid[1]))} L ${pt(x.p(end[0], end[1]))}`;
        out.push(`stroke ${rgba(L.color, a * 0.85)} ${n(Math.max(0.3, w * 0.45))} 0.2 d ${bd}`);
      }
      return out;
    },
  },
  dart: {
    doc: "화살·창 투사체 (동쪽 향함) — length, width, head(촉 크기), head_color, fletch(깃털 색), trail(꼬리 px), trail_color, edge",
    draw(L, u, x) {
      const len = L.length ?? 26;
      const w = L.width ?? 2.2;
      const head = L.head ?? 7;
      const ox = L.x ?? 0;
      const oy = L.y ?? 0;
      const a = at(L.alpha ?? 1, u, L.ease);
      const half = len * 0.5;
      const out = [];
      if (L.trail) {
        const t0 = x.p(ox - half - L.trail, oy);
        const t1 = x.p(ox - half + 4, oy);
        const tCol = rgba(L.trail_color ?? L.fletch ?? "#ffffff", a * 0.5);
        out.push(`stroke ${tCol} 0.3 ${n(w * 1.9)} d M ${pt(t0)} L ${pt(t1)}`);
      }
      if (L.fletch) {
        const fCol = rgba(L.fletch, a);
        const e = L.edge ? ` stroke ${rgba(L.edge, a)} 0.8` : "";
        for (const s of [-1, 1]) {
          const p0 = x.p(ox - half + 6, oy);
          const p1 = x.p(ox - half - 2, oy + s * (w + 3.2));
          const p2 = x.p(ox - half - 4, oy + s * (w + 1.2));
          const p3 = x.p(ox - half + 1, oy);
          out.push(`path fill ${fCol}${e} d M ${pt(p0)} L ${pt(p1)} L ${pt(p2)} L ${pt(p3)} Z`);
        }
      }
      const s0 = x.p(ox - half, oy);
      const s1 = x.p(ox + half - head * 0.6, oy);
      out.push(`stroke ${rgba(L.color, a)} ${n(w)} ${n(w)} d M ${pt(s0)} L ${pt(s1)}`);
      const tip = x.p(ox + half, oy);
      const hL = x.p(ox + half - head, oy - head * 0.52);
      const hR = x.p(ox + half - head, oy + head * 0.52);
      const hCol = rgba(L.head_color ?? "#e6eef8", a);
      const edge = L.edge ? ` stroke ${rgba(L.edge, a)} 0.9` : "";
      out.push(`path fill ${hCol}${edge} d M ${pt(tip)} L ${pt(hL)} L ${pt(hR)} Z`);
      return out;
    },
  },
};

// ── 사양 → .canvas ────────────────────────────────────────────────────────────

/** 사양 하나를 검사한다 — 틀린 곳을 한국어로 알려 준다. */
function check(name, s) {
  const errs = [];
  if (!Number.isInteger(s.cell) || s.cell < 16 || s.cell > 256) errs.push("cell 은 16~256 정수 (칸 한 변 px)");
  if (!Number.isInteger(s.frames) || s.frames < 1 || s.frames > 24) errs.push("frames 는 1~24");
  if (!(s.frame_ms > 0)) errs.push("frame_ms 는 0 보다 커야 함");
  const dirs = s.directions ?? 1;
  if (![1, 4, 8].includes(dirs)) errs.push("directions 는 1·4·8");
  if (!Array.isArray(s.layers) || s.layers.length === 0) errs.push("layers 가 비었음");
  for (const [i, L] of (s.layers ?? []).entries()) {
    if (!LAYERS[L.type]) errs.push(`layers[${i}]: 모르는 type "${L.type}" (가능: ${Object.keys(LAYERS).join(", ")})`);
    if (!/^#[0-9a-fA-F]{6}([0-9a-fA-F]{2})?$/.test(L.color ?? "")) errs.push(`layers[${i}]: color 는 #rrggbb[aa]`);
  }
  if (errs.length) throw new Error(`fx/${name}.fx.json:\n  - ` + errs.join("\n  - "));
}

function toCanvas(name, s, outDir) {
  const dirs = s.directions ?? 1;
  const lines = [
    "canvas 1",
    `cell ${s.cell} ${s.cell}`,
    "",
    `// 이펙트 "${name}" — tools/build_effects.mjs 가 fx/${name}.fx.json 에서 만든다. 손으로 고치지 말고 사양을 고친다.`,
    "palette",
    "    o #000000",
    "end",
    "",
  ];
  const rows = [];
  for (let d = 0; d < dirs; d++) {
    const ctx = frameCtx(s.cell, (d / dirs) * Math.PI * 2);
    const row = [];
    for (let f = 0; f < s.frames; f++) {
      // 시각 t (0~1): 되풀이는 칸 시작, 한 번 재생은 칸 가운데 — 첫 칸(아직 없음)·끝 칸(다 사라짐)이 비지 않게
      const t = s.loop ? f / s.frames : (f + 0.5) / s.frames;
      const frame = `${name}_d${d}_f${f}`;
      row.push(frame);
      lines.push(`frame ${frame}`, "    vector");
      for (const L of s.layers) {
        const t0 = L.start ?? 0;
        const t1 = L.end ?? 1;
        if (t < t0 || t > t1) continue;
        const u = t1 > t0 ? (t - t0) / (t1 - t0) : 0;
        for (const v of LAYERS[L.type].draw(L, u, ctx)) lines.push(`        ${v}`);
      }
      lines.push("    end", "end", "");
    }
    rows.push(row);
  }
  const rel = relative(CANVAS_DIR, outDir).replaceAll("\\", "/");
  lines.push(
    "sheet",
    `    directions ${dirs}`,
    "    tinted false",
    `    pixels_per_meter ${s.cell}`,
    `    clip Idle ${s.frame_ms} ${s.loop ? "loop" : "once"}`,
    ...rows.map((r) => `        row ${r.join(" ")}`),
    "    end",
    "end",
    "",
    "output",
    `    image ${rel}/${name}.png`,
    `    sheet ${rel}/${name}.sheet.ron`,
    "end",
    "",
  );
  return lines.join("\n");
}

/** 엔진 display.ron 에 붙일 \`effects\` 항목 예 — 사양의 engine 블록에서. */
function displaySnippet(name, s) {
  const e = s.engine ?? {};
  const parts = [`sheet: "assets/fx/${name}.sheet.ron"`, `size: ${e.size ?? 1.0}`];
  for (const k of ["place", "blend", "mount"]) if (e[k]) parts.push(`${k}: ${e[k]}`);
  for (const k of ["follow", "fit_area", "spin"]) if (e[k]) parts.push(`${k}: true`);
  if (e.lift) parts.push(`lift: ${e.lift}`);
  if (e.light) {
    const l = e.light;
    const c = l.color.map((v) => Number(v).toFixed(2)).join(", ");
    let s = `color: (${c}), radius: ${l.radius}`;
    if (l.intensity !== undefined) s += `, intensity: ${l.intensity}`;
    if (l.flicker) s += `, flicker: ${l.flicker}`;
    parts.push(`light: Some((${s}))`);
  }
  return `(${parts.join(", ")}),   // ${name}`;
}

// ── 실행 ───────────────────────────────────────────────────────────────────────

function main() {
  const args = process.argv.slice(2);
  if (args.includes("--list")) {
    console.log("층 종류 — 공통: color, alpha, ease(linear|in|out|inout), start, end, x, y\n");
    for (const [k, v] of Object.entries(LAYERS)) console.log(`  ${k.padEnd(8)} ${v.doc}`);
    return;
  }
  const build = !args.includes("--no-build");
  const outArg = args.find((a) => a.startsWith("--out="));
  const outDir = outArg ? resolve(outArg.slice(6)) : DEFAULT_OUT;
  const only = args.filter((a) => !a.startsWith("--"));
  const names = readdirSync(SPEC_DIR)
    .filter((f) => f.endsWith(".fx.json"))
    .map((f) => f.slice(0, -".fx.json".length))
    .filter((nm) => only.length === 0 || only.includes(nm));
  if (names.length === 0) throw new Error("만들 사양이 없음 — fx/<이름>.fx.json");
  mkdirSync(CANVAS_DIR, { recursive: true });
  mkdirSync(outDir, { recursive: true });
  const exe = join(ROOT, "target", "release", process.platform === "win32" ? "worldcanvas.exe" : "worldcanvas");
  const snippets = [];
  for (const name of names) {
    const spec = JSON.parse(readFileSync(join(SPEC_DIR, `${name}.fx.json`), "utf8"));
    check(name, spec);
    const file = join(CANVAS_DIR, `${name}.canvas`);
    writeFileSync(file, toCanvas(name, spec, outDir));
    console.log(`쓰기  sprites/fx/${name}.canvas  (${spec.directions ?? 1}방향 × ${spec.frames}프레임, ${spec.cell}px)`);
    snippets.push(displaySnippet(name, spec));
    if (build) {
      if (!existsSync(exe)) throw new Error(`빌드할 worldcanvas 가 없음: ${exe} — cargo build --release`);
      const r = spawnSync(exe, ["build", file], { encoding: "utf8" });
      if (r.status !== 0) throw new Error(`빌드 실패 ${name}:\n${r.stdout}${r.stderr}`);
    }
  }
  if (build) console.log(`\n시트 → ${outDir}`);
  console.log("\ndisplay.ron effects 항목 예 (번호는 직접 정한다):");
  for (const s of snippets) console.log(`    N: ${s}`);
}

main();
