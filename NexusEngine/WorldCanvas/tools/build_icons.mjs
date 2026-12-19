// 게임 아이콘 생성기 — rules.ron / display.ron 의 스킬(16)·특성(4)·아이템(33) 아이콘을
// WorldCanvas 16× MSAA 벡터(.canvas)로 생성한다.
//
// 실행:
//   node tools/build_icons.mjs
//   target/release/worldcanvas.exe build sprites/icons/skills.canvas
//   target/release/worldcanvas.exe build sprites/icons/traits.canvas
//   target/release/worldcanvas.exe build sprites/icons/items.canvas

import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");

const f = (n) => Number(n.toFixed(2));

// ── 공통 벡터 도우미 ──────────────────────────────────────────────────────────
const glow = (cx, cy, rx, ry, col) =>
  `        glow ${f(cx)} ${f(cy)} ${f(rx)} ${f(ry)} ${col}`;

const ellipse = (cx, cy, rx, ry, { rot = 0, fill, grad, rgrad, stroke } = {}) => {
  const parts = [`        ellipse ${f(cx)} ${f(cy)} ${f(rx)} ${f(ry)}`];
  if (rot) parts.push(`${f(rot)}`);
  if (fill) parts.push(`fill ${fill}`);
  if (grad) parts.push(`grad ${grad[0]} ${f(grad[1])} ${f(grad[2])} ${f(grad[3])} ${f(grad[4])}`);
  if (rgrad) parts.push(`rgrad ${rgrad}`);
  if (stroke) parts.push(`stroke ${stroke[0]} ${f(stroke[1])}`);
  return parts.join(" ");
};

const path = (d, { fill, grad, stroke } = {}) => {
  const parts = ["        path"];
  if (fill) parts.push(`fill ${fill}`);
  if (grad) parts.push(`grad ${grad[0]} ${f(grad[1])} ${f(grad[2])} ${f(grad[3])} ${f(grad[4])}`);
  if (stroke) parts.push(`stroke ${stroke[0]} ${f(stroke[1])}`);
  parts.push(`d ${d}`);
  return parts.join(" ");
};

const tstroke = (col, w0, w1, d) =>
  `        stroke ${col} ${f(w0)} ${f(w1)} d ${d}`;

const rrect = (x, y, w, h, r) => {
  const x2 = x + w;
  const y2 = y + h;
  return [
    `M ${f(x + r)} ${f(y)}`,
    `L ${f(x2 - r)} ${f(y)}`,
    `Q ${f(x2)} ${f(y)} ${f(x2)} ${f(y + r)}`,
    `L ${f(x2)} ${f(y2 - r)}`,
    `Q ${f(x2)} ${f(y2)} ${f(x2 - r)} ${f(y2)}`,
    `L ${f(x + r)} ${f(y2)}`,
    `Q ${f(x)} ${f(y2)} ${f(x)} ${f(y2 - r)}`,
    `L ${f(x)} ${f(y + r)}`,
    `Q ${f(x)} ${f(y)} ${f(x + r)} ${f(y)}`,
    "Z",
  ].join(" ");
};

const poly = (pts) =>
  pts.map(([x, y], i) => `${i === 0 ? "M" : "L"} ${f(x)} ${f(y)}`).join(" ") + " Z";

const star4 = (cx, cy, rOuter, rInner) => {
  const pts = [];
  for (let i = 0; i < 8; i++) {
    const a = (i * Math.PI) / 4;
    const r = i % 2 === 0 ? rOuter : rInner;
    pts.push([cx + Math.cos(a) * r, cy + Math.sin(a) * r]);
  }
  return poly(pts);
};

// 공통 RPG 아이콘 프레임 (어두운 보석 타일 + 테마 글로우 + 금속 테두리)
function frameBg(topCol, botCol, glowCol, borderCol = "#6b6578") {
  return [
    path(rrect(2, 2, 60, 60, 8), { fill: "#0e0c14" }),
    path(rrect(3.5, 3.5, 57, 57, 7), {
      fill: topCol,
      grad: [botCol, 32, 4, 32, 60],
      stroke: [borderCol, 1.4],
    }),
    glow(32, 32, 24, 24, glowCol),
    // 상단 미세 하이라이트
    path(`M 10 5.5 L 54 5.5`, { stroke: ["#ffffff28", 1.1] }),
  ];
}

// 특성용 문장(크레스트) 프레임
function traitBg(topCol, botCol, glowCol) {
  return [
    path(rrect(2, 2, 60, 60, 10), { fill: "#100d14" }),
    path(rrect(3.5, 3.5, 57, 57, 8.5), {
      fill: topCol,
      grad: [botCol, 32, 4, 32, 60],
      stroke: ["#c9a452", 1.8],
    }),
    ellipse(32, 32, 23, 23, { fill: "#00000038", stroke: ["#e4c67866", 1.2] }),
    glow(32, 32, 22, 22, glowCol),
    path(star4(10, 10, 2.5, 0.8), { fill: "#f6e09a88" }),
    path(star4(54, 10, 2.5, 0.8), { fill: "#f6e09a88" }),
  ];
}

const INK = "#14101a";

// ══════════════════════════════════════════════════════════════════════════════
// 1. 스킬 아이콘 (16종 — rules.ron skills 1..16)
// ══════════════════════════════════════════════════════════════════════════════
const SKILLS = [
  // 1: 베기
  ["skill_1", [
    ...frameBg("#2d2430", "#16121c", "#d8c8b030", "#8a7c70"),
    // 검기 궤적
    path("M 13 47 Q 22 20 51 13 Q 36 28 24 49 Z", {
      fill: "#f4f8ff", grad: ["#8fa8c8", 50, 13, 14, 48], stroke: [INK, 1.4],
    }),
    tstroke("#ffffffdd", 3.6, 0.6, "M 17 44 Q 26 23 50 15"),
    // 검 자루 & 코등이
    path("M 13 51 L 24 40 L 27 43 L 16 54 Z", { fill: "#7a4e2c", stroke: [INK, 1.3] }),
    path("M 19 36 L 31 48 L 28 50 L 17 39 Z", { fill: "#e0b858", stroke: [INK, 1.3] }),
    path(star4(47, 17, 5, 1.4), { fill: "#ffffff" }),
  ]],

  // 2: 물기
  ["skill_2", [
    ...frameBg("#3b1c24", "#1b0e16", "#ff4a4a38", "#9e5058"),
    glow(32, 32, 18, 16, "#ff3b3b55"),
    // 윗니
    path("M 12 19 L 20 32 L 26 21 L 32 34 L 38 21 L 44 32 L 52 19 Q 32 13 12 19 Z", {
      fill: "#fff8f0", grad: ["#d0c4bc", 32, 16, 32, 34], stroke: [INK, 1.5],
    }),
    // 아랫니
    path("M 14 45 L 22 33 L 28 43 L 32 33 L 36 43 L 42 33 L 50 45 Q 32 51 14 45 Z", {
      fill: "#fff8f0", grad: ["#c8bcb4", 32, 48, 32, 33], stroke: [INK, 1.5],
    }),
    // 충격 선
    tstroke("#ff7070cc", 2.2, 0.5, "M 10 32 L 19 32"),
    tstroke("#ff7070cc", 2.2, 0.5, "M 54 32 L 45 32"),
  ]],

  // 3: 일격
  ["skill_3", [
    ...frameBg("#2d2a3a", "#171522", "#ffd87a34", "#9c8a5c"),
    // 찌르기 충격파
    tstroke("#ffe49e99", 2.5, 0.4, "M 10 46 L 40 16"),
    tstroke("#ffe49e99", 2.0, 0.4, "M 16 52 L 46 22"),
    // 창대
    path("M 11 53 L 38 26 L 41 29 L 14 56 Z", { fill: "#8c5c34", stroke: [INK, 1.4] }),
    // 황금 장식
    ellipse(38, 26, 4.2, 4.2, { fill: "#e8be5a", stroke: [INK, 1.3] }),
    // 창날
    path("M 37 22 L 54 10 L 42 27 Z", {
      fill: "#eef4fc", grad: ["#8ca0b8", 54, 10, 38, 26], stroke: [INK, 1.5],
    }),
    path(star4(50, 14, 6, 1.6), { fill: "#fff4c0" }),
  ]],

  // 4: 강타
  ["skill_4", [
    ...frameBg("#3d221c", "#1c1012", "#ff703840", "#b86848"),
    // 충격파 링
    ellipse(34, 42, 20, 9, { fill: "#ff662238", stroke: ["#ffaa55aa", 1.8] }),
    // 곤봉 자루
    path("M 14 50 L 32 32 L 36 36 L 18 54 Z", { fill: "#6e4424", stroke: [INK, 1.4] }),
    // 곤봉 머리
    path("M 26 24 L 40 12 Q 49 14 52 24 L 38 38 Q 28 34 26 24 Z", {
      fill: "#9e683e", grad: ["#56341c", 44, 14, 30, 36], stroke: [INK, 1.6],
    }),
    // 철띠 & 징
    path("M 33 18 L 46 31", { stroke: ["#b8c2d0", 3.2] }),
    path("M 43 13 L 49 9 L 47 16 Z", { fill: "#dce4f0", stroke: [INK, 1.1] }),
    path("M 50 21 L 56 20 L 51 25 Z", { fill: "#dce4f0", stroke: [INK, 1.1] }),
    tstroke("#ffd278", 3.0, 0.5, "M 48 42 Q 53 38 56 44"),
  ]],

  // 5: 강베기
  ["skill_5", [
    ...frameBg("#421d1a", "#1c0e12", "#ff6a2848", "#c86c40"),
    glow(34, 30, 22, 22, "#ff552050"),
    // 불타는 대검 호
    path("M 10 46 Q 16 14 52 11 Q 44 26 32 38 Q 22 48 13 52 Z", {
      fill: "#ffdf78", grad: ["#e84020", 50, 12, 12, 50], stroke: [INK, 1.5],
    }),
    path("M 15 44 Q 22 20 50 14 Q 36 28 22 46 Z", {
      fill: "#fff8d8", grad: ["#ff9038", 50, 14, 16, 46],
    }),
    tstroke("#ffffff", 3.5, 0.5, "M 18 42 Q 28 22 50 15"),
    path(star4(48, 16, 6.5, 1.6), { fill: "#fff6cc" }),
  ]],

  // 6: 돌 던지기
  ["skill_6", [
    ...frameBg("#272b34", "#151820", "#a8b4c830", "#7c8696"),
    // 포물선 궤적
    tstroke("#cfd8e499", 1.2, 4.5, "M 10 48 Q 22 38 35 28"),
    tstroke("#ffffffaa", 0.6, 2.2, "M 12 41 Q 22 32 33 24"),
    // 돌덩이
    path("M 31 20 L 42 15 L 52 22 L 50 35 L 38 40 L 28 32 Z", {
      fill: "#a4aebc", grad: ["#565e6c", 34, 16, 48, 38], stroke: [INK, 1.6],
    }),
    // 돌 면 하이라이트
    path("M 32 21 L 42 17 L 46 24 L 36 27 Z", { fill: "#d0dae6" }),
    path("M 36 28 L 46 25 L 48 34 L 38 38 Z", { fill: "#6e7888" }),
  ]],

  // 7: 회오리 베기
  ["skill_7", [
    ...frameBg("#1b2e3d", "#0f1824", "#54d4ff40", "#589ec0"),
    glow(32, 32, 22, 22, "#40c8ff44"),
    // 소용돌이 쌍검 호
    tstroke("#b8f2ff", 6.5, 1.0, "M 12 28 Q 20 8 44 16 Q 56 26 48 44"),
    tstroke("#70d8ff", 5.5, 0.8, "M 52 36 Q 44 56 20 48 Q 8 38 16 20"),
    tstroke("#ffffff", 2.8, 0.4, "M 15 26 Q 24 12 43 18"),
    tstroke("#ffffff", 2.8, 0.4, "M 49 38 Q 40 52 21 46"),
    ellipse(32, 32, 6, 6, { fill: "#e8fbff", rgrad: "#38a8e0", stroke: [INK, 1.2] }),
  ]],

  // 8: 치유
  ["skill_8", [
    ...frameBg("#173628", "#0e1f18", "#50f09844", "#5cb880"),
    glow(32, 32, 24, 24, "#48f09052"),
    // 빛나는 치유 십자
    path("M 26 13 L 38 13 L 38 26 L 51 26 L 51 38 L 38 38 L 38 51 L 26 51 L 26 38 L 13 38 L 13 26 L 26 26 Z", {
      fill: "#a8ffca", grad: ["#32c874", 32, 13, 32, 51], stroke: [INK, 1.6],
    }),
    path("M 29 17 L 35 17 L 35 29 L 47 29 L 47 35 L 35 35 L 35 47 L 29 47 L 29 35 L 17 35 L 17 29 L 29 29 Z", {
      fill: "#e8fff0cc",
    }),
    path(star4(16, 16, 5, 1.3), { fill: "#fff8b8" }),
    path(star4(49, 48, 4.5, 1.2), { fill: "#fff8b8" }),
  ]],

  // 9: 화염구
  ["skill_9", [
    ...frameBg("#3f1b16", "#1c0b0e", "#ff681850", "#d46838"),
    glow(36, 28, 22, 22, "#ff501060"),
    // 불꽃 꼬리
    path("M 10 52 Q 18 32 30 20 Q 44 10 52 20 Q 56 32 42 42 Q 26 52 10 52 Z", {
      fill: "#ff4810", grad: ["#ffaa20", 12, 50, 44, 20], stroke: [INK, 1.5],
    }),
    // 중간 화염
    ellipse(37, 27, 13, 13, { fill: "#ffe258", rgrad: "#ff5c18" }),
    // 중심 코어
    ellipse(39, 25, 7, 7, { fill: "#ffffff", rgrad: "#fff080" }),
    // 불티
    ellipse(18, 22, 2.3, 2.3, { fill: "#ffd458" }),
    ellipse(48, 46, 2.0, 2.0, { fill: "#ff9030" }),
  ]],

  // 10: 독 물기
  ["skill_10", [
    ...frameBg("#1e301c", "#101a12", "#68e83844", "#68a848"),
    glow(32, 34, 20, 18, "#60e03050"),
    // 독 이빨
    path("M 13 17 L 21 31 L 27 20 L 32 33 L 37 20 L 43 31 L 51 17 Q 32 12 13 17 Z", {
      fill: "#e8ffd8", grad: ["#88c860", 32, 16, 32, 33], stroke: [INK, 1.5],
    }),
    // 독방울
    path("M 21 35 Q 26 44 21 48 Q 16 44 21 35 Z", { fill: "#7ef038", stroke: [INK, 1.2] }),
    path("M 32 37 Q 38 48 32 53 Q 26 48 32 37 Z", { fill: "#9eff58", stroke: [INK, 1.2] }),
    path("M 43 35 Q 48 44 43 48 Q 38 44 43 35 Z", { fill: "#7ef038", stroke: [INK, 1.2] }),
    ellipse(31, 46, 1.5, 2.2, { fill: "#ffffffaa" }),
  ]],

  // 11: 돌풍 베기
  ["skill_11", [
    ...frameBg("#183234", "#0d1a20", "#48f0d844", "#58b8a8"),
    glow(32, 32, 23, 23, "#38e8c848"),
    // 회오리 기류
    tstroke("#58f0d8bb", 4.5, 0.6, "M 10 46 Q 28 54 48 40 Q 56 26 42 14"),
    // 강철 바람 칼날
    path("M 14 44 Q 18 16 50 12 Q 40 28 24 46 Z", {
      fill: "#d8fff8", grad: ["#32b8a8", 50, 12, 14, 46], stroke: [INK, 1.5],
    }),
    tstroke("#ffffff", 3.2, 0.5, "M 18 41 Q 24 21 48 15"),
    path(star4(48, 16, 5.5, 1.4), { fill: "#e0fff8" }),
  ]],

  // 12: 불꽃 탄
  ["skill_12", [
    ...frameBg("#3c1a24", "#1a0c14", "#ff503044", "#c05450"),
    glow(32, 32, 20, 20, "#ff482048"),
    // 쌍 불꽃 탄
    path("M 10 40 L 34 16 Q 40 16 38 22 L 16 44 Z", {
      fill: "#ffdf68", grad: ["#ff3820", 36, 18, 12, 42], stroke: [INK, 1.3],
    }),
    path("M 22 50 L 48 24 Q 54 24 52 30 L 28 54 Z", {
      fill: "#ffdf68", grad: ["#ff3820", 50, 26, 24, 52], stroke: [INK, 1.3],
    }),
    ellipse(36, 19, 4.5, 4.5, { fill: "#ffffff", rgrad: "#ffaa30" }),
    ellipse(49, 27, 4.5, 4.5, { fill: "#ffffff", rgrad: "#ffaa30" }),
  ]],

  // 13: 내려찍기
  ["skill_13", [
    ...frameBg("#2d2c26", "#181714", "#b8a06038", "#8c8468"),
    // 갈라진 땅
    path("M 8 46 L 22 42 L 32 48 L 44 41 L 56 46 L 52 54 L 12 54 Z", {
      fill: "#6a5e4e", grad: ["#3a3228", 32, 41, 32, 54], stroke: [INK, 1.4],
    }),
    // 거대 돌주먹
    path("M 20 12 L 44 12 L 48 28 L 42 38 L 22 38 L 16 28 Z", {
      fill: "#9aa09a", grad: ["#5a625a", 32, 12, 32, 38], stroke: [INK, 1.6],
    }),
    // 이끼 패치
    ellipse(26, 18, 6, 3.5, { fill: "#5a9a48" }),
    // 충격파
    tstroke("#ffe090cc", 2.8, 0.5, "M 18 42 L 10 34"),
    tstroke("#ffe090cc", 2.8, 0.5, "M 46 42 L 54 34"),
  ]],

  // 14: 바람 칼날
  ["skill_14", [
    ...frameBg("#17323b", "#0d1a22", "#60f0ff44", "#5aa8c4"),
    glow(34, 32, 22, 20, "#48e8ff50"),
    // 직선 비행 궤적
    tstroke("#88f4ff88", 1.0, 3.0, "M 8 24 L 30 24"),
    tstroke("#88f4ffaa", 1.2, 3.5, "M 6 32 L 34 32"),
    tstroke("#88f4ff88", 1.0, 3.0, "M 8 40 L 30 40"),
    // 초승달 바람 칼날
    path("M 28 11 Q 56 32 28 53 Q 44 32 28 11 Z", {
      fill: "#e8ffff", grad: ["#38d0e8", 48, 32, 28, 32], stroke: [INK, 1.5],
    }),
    tstroke("#ffffff", 2.5, 0.5, "M 34 16 Q 48 32 34 48"),
  ]],

  // 15: 대지 균열
  ["skill_15", [
    ...frameBg("#2e1e36", "#16101e", "#b868ff44", "#8e62b0"),
    glow(32, 38, 22, 14, "#b858ff55"),
    // 지면 장판 원
    ellipse(32, 42, 22, 11, { fill: "#5a327888", stroke: ["#d088ff", 1.8] }),
    // 번개 같은 균열
    path("M 15 44 L 26 39 L 31 46 L 38 38 L 49 43 L 38 43 L 31 50 L 25 43 Z", {
      fill: "#f0c8ff", stroke: [INK, 1.0],
    }),
    // 솟아오르는 바위 파편
    path("M 22 36 L 28 14 L 35 34 Z", { fill: "#8c7e98", grad: ["#483e54", 28, 14, 28, 36], stroke: [INK, 1.5] }),
    path("M 34 36 L 44 19 L 47 36 Z", { fill: "#a494b0", grad: ["#524660", 44, 19, 44, 36], stroke: [INK, 1.4] }),
    path("M 14 36 L 18 23 L 23 36 Z", { fill: "#7a6e86", stroke: [INK, 1.3] }),
  ]],

  // 16: 수호의 외침
  ["skill_16", [
    ...frameBg("#1b2a44", "#0f1728", "#58a8ff48", "#6298d4"),
    glow(32, 32, 23, 23, "#4898ff50"),
    // 외침 파동 링
    ellipse(32, 32, 24, 24, { stroke: ["#ffe08888", 1.8] }),
    // 방패 문장
    path("M 32 12 L 49 19 L 47 36 Q 44 47 32 53 Q 20 47 17 36 L 15 19 Z", {
      fill: "#62b0ff", grad: ["#28569c", 32, 12, 32, 53], stroke: [INK, 1.6],
    }),
    // 방패 테두리 & 십자 장식
    path("M 32 16 L 45 21 L 43 35 Q 41 44 32 49 Q 23 44 21 35 L 19 21 Z", {
      fill: "#88c8ff44", stroke: ["#f0d278", 1.8],
    }),
    path("M 32 20 L 32 44 M 23 30 L 41 30", { stroke: ["#fff2b8", 2.6] }),
  ]],
];

// ══════════════════════════════════════════════════════════════════════════════
// 2. 특성 아이콘 (4종 — rules.ron traits 1..4)
// ══════════════════════════════════════════════════════════════════════════════
const TRAITS = [
  // 1: 사냥꾼
  ["trait_1", [
    ...traitBg("#3c1e24", "#1b0e14", "#ff685040"),
    // 교차 사냥 단검
    path("M 16 48 L 46 16 L 49 19 L 19 51 Z", { fill: "#e6eef8", grad: ["#8a98b0", 48, 17, 17, 49], stroke: [INK, 1.4] }),
    path("M 48 48 L 18 16 L 15 19 L 45 51 Z", { fill: "#e6eef8", grad: ["#8a98b0", 16, 17, 47, 49], stroke: [INK, 1.4] }),
    // 손잡이
    path("M 14 43 L 22 51", { stroke: ["#e0b454", 3.2] }),
    path("M 50 43 L 42 51", { stroke: ["#e0b454", 3.2] }),
    // 붉은 발톱 흉터
    tstroke("#ff5a48", 3.2, 0.6, "M 22 22 L 42 42"),
    tstroke("#ff9070", 2.2, 0.5, "M 28 19 L 45 36"),
  ]],

  // 2: 광부
  ["trait_2", [
    ...traitBg("#262b38", "#131620", "#68c8ff38"),
    // 광석 결정
    path("M 36 48 L 42 32 L 50 38 L 46 50 Z", { fill: "#6ce0ff", grad: ["#2878a8", 42, 32, 46, 50], stroke: [INK, 1.3] }),
    // 곡괭이 자루
    path("M 15 49 L 39 25 L 42 28 L 18 52 Z", { fill: "#9a6638", stroke: [INK, 1.5] }),
    // 곡괭이 강철 머리
    path("M 19 19 Q 32 14 47 26 L 43 31 Q 32 22 23 24 Z", {
      fill: "#dce6f2", grad: ["#6e7c90", 20, 18, 46, 28], stroke: [INK, 1.6],
    }),
    path(star4(44, 34, 4.5, 1.2), { fill: "#ffffff" }),
  ]],

  // 3: 건축가
  ["trait_3", [
    ...traitBg("#342a20", "#1a1410", "#f0b85838"),
    // 벽돌 벽
    path(rrect(14, 36, 17, 11, 2), { fill: "#b87848", stroke: [INK, 1.3] }),
    path(rrect(33, 36, 17, 11, 2), { fill: "#a06438", stroke: [INK, 1.3] }),
    path(rrect(22, 24, 19, 11, 2), { fill: "#d09058", stroke: [INK, 1.3] }),
    // 망치
    path("M 32 28 L 48 14 L 51 17 L 35 31 Z", { fill: "#8c5830", stroke: [INK, 1.3] }),
    path("M 40 12 L 50 22 L 45 27 L 35 17 Z", { fill: "#cfd8e4", stroke: [INK, 1.4] }),
  ]],

  // 4: 거인 사냥꾼
  ["trait_4", [
    ...traitBg("#361c42", "#180d22", "#e880ff48"),
    glow(32, 34, 20, 18, "#d058ff55"),
    // 거대 보스 슬라임 실루엣
    path("M 14 48 Q 14 26 32 24 Q 50 26 50 48 Z", {
      fill: "#a458c8", grad: ["#562472", 32, 24, 32, 48], stroke: [INK, 1.5],
    }),
    // 황금 왕관
    path("M 22 25 L 24 15 L 29 21 L 32 13 L 35 21 L 40 15 L 42 25 Z", {
      fill: "#ffe066", grad: ["#c88e24", 32, 13, 32, 25], stroke: [INK, 1.3],
    }),
    // 관통하는 황금 대검
    path("M 30 14 L 34 14 L 33 52 L 32 55 L 31 52 Z", { fill: "#fff4c0", stroke: [INK, 1.3] }),
    path("M 23 21 L 41 21", { stroke: ["#f0c048", 2.8] }),
    path(star4(32, 34, 6, 1.5), { fill: "#ffffff" }),
  ]],
];

// ══════════════════════════════════════════════════════════════════════════════
// 3. 아이템 아이콘 (33종 — rules.ron items)
// ══════════════════════════════════════════════════════════════════════════════
function potion(topBg, botBg, glowCol, liqTop, liqBot, shape = "round") {
  const cmds = [...frameBg(topBg, botBg, glowCol, "#7a7488")];
  // 코르크
  cmds.push(path(rrect(27, 10, 10, 7, 2), { fill: "#c89058", grad: ["#7e502a", 27, 10, 37, 17], stroke: [INK, 1.3] }));
  // 병목
  cmds.push(path(rrect(25, 16, 14, 7, 2), { fill: "#d8e6f488", stroke: [INK, 1.4] }));
  if (shape === "round") {
    cmds.push(ellipse(32, 39, 16, 15, { fill: liqTop, grad: [liqBot, 26, 26, 38, 52], stroke: [INK, 1.6] }));
    cmds.push(path("M 18 33 Q 32 29 46 33 Q 45 26 32 25 Q 19 26 18 33 Z", { fill: "#d8ecff44" }));
    cmds.push(ellipse(24, 34, 3.2, 5.5, { rot: -20, fill: "#ffffffaa" }));
  } else if (shape === "tall") {
    cmds.push(path("M 26 22 L 38 22 L 45 48 Q 45 53 32 53 Q 19 53 19 48 Z", {
      fill: liqTop, grad: [liqBot, 24, 24, 42, 52], stroke: [INK, 1.6],
    }));
    cmds.push(path("M 23 30 L 20 46 L 24 46 L 26 30 Z", { fill: "#ffffff88" }));
  } else {
    // 방패형 수호 물약
    cmds.push(path("M 18 24 L 46 24 L 44 41 Q 40 50 32 54 Q 24 50 20 41 Z", {
      fill: liqTop, grad: [liqBot, 24, 24, 40, 52], stroke: [INK, 1.6],
    }));
    cmds.push(path("M 32 29 L 32 45 M 25 36 L 39 36", { stroke: ["#ffe890cc", 2.4] }));
    cmds.push(ellipse(24, 32, 2.2, 5.0, { fill: "#ffffff99" }));
  }
  return cmds;
}

const ITEMS = [
  // 501: 빨간 포션
  ["item_501", potion("#381d22", "#1a0e12", "#ff484838", "#ff5c5c", "#a81822", "round")],
  // 502: 파란 포션
  ["item_502", potion("#1a263e", "#0e1422", "#4888ff38", "#5ca8ff", "#1e429c", "tall")],
  // 504: 수호 물약
  ["item_504", potion("#1e2d42", "#101826", "#60b0ff3c", "#68b8f8", "#264e8c", "shield")],
  // 909: 젤리
  ["item_909", [
    ...frameBg("#1a3238", "#0e1b20", "#68e8ff38", "#609ca8"),
    path("M 14 45 Q 14 22 32 18 Q 50 22 50 45 Q 50 52 32 52 Q 14 52 14 45 Z", {
      fill: "#98f0ff", grad: ["#3298b8", 28, 18, 36, 52], stroke: [INK, 1.6],
    }),
    ellipse(25, 30, 5.5, 3.2, { rot: -25, fill: "#ffffffcc" }),
    ellipse(40, 40, 2.8, 2.2, { fill: "#ffffff55" }),
  ]],

  // 1101: 숏소드
  ["item_1101", [
    ...frameBg("#2d2a34", "#16141c", "#e8d0802e", "#888090"),
    // 짧은 칼날
    path("M 26 36 L 47 15 L 51 13 L 49 17 L 28 38 Z", {
      fill: "#eef4fc", grad: ["#8a98ae", 50, 14, 27, 37], stroke: [INK, 1.5],
    }),
    // 금 코등이
    path("M 20 31 L 33 44 L 30 47 L 17 34 Z", { fill: "#e8be54", stroke: [INK, 1.4] }),
    // 손잡이 & 폼멜
    path("M 13 48 L 23 38 L 26 41 L 16 51 Z", { fill: "#7a4a2a", stroke: [INK, 1.4] }),
    ellipse(14, 50, 3.2, 3.2, { fill: "#e8be54", stroke: [INK, 1.3] }),
  ]],

  // 1201: 장검
  ["item_1201", [
    ...frameBg("#282c38", "#14161e", "#b8d0f030", "#7e8a9c"),
    // 긴 대검 칼날
    path("M 22 38 L 51 9 L 54 10 L 53 13 L 26 42 Z", {
      fill: "#f2f6fc", grad: ["#7e8ea6", 52, 10, 24, 40], stroke: [INK, 1.5],
    }),
    path("M 25 39 L 51 13", { stroke: ["#ffffffaa", 1.1] }),
    // 넓은 코등이
    path("M 15 32 L 32 49 L 29 51 L 13 35 Z", { fill: "#d8ac48", stroke: [INK, 1.4] }),
    // 자루
    path("M 10 51 L 21 40 L 24 43 L 13 54 Z", { fill: "#5a3220", stroke: [INK, 1.4] }),
    ellipse(11, 53, 3.2, 3.2, { fill: "#d8ac48", stroke: [INK, 1.3] }),
  ]],

  // 1202: 지팡이
  ["item_1202", [
    ...frameBg("#1f283c", "#111622", "#58c0ff40", "#6888b0"),
    glow(45, 19, 14, 14, "#58c8ff66"),
    // 나무 지팡이 대
    path("M 12 52 L 42 22 L 45 25 L 15 55 Z", { fill: "#96643a", grad: ["#5c3a1e", 12, 52, 44, 24], stroke: [INK, 1.5] }),
    // 금받침
    path("M 38 20 L 46 28 L 43 31 L 35 23 Z", { fill: "#e8be52", stroke: [INK, 1.3] }),
    // 푸른 보석
    path("M 45 11 L 53 19 L 45 27 L 37 19 Z", {
      fill: "#a8ecff", grad: ["#2880d0", 45, 11, 45, 27], stroke: [INK, 1.5],
    }),
    path(star4(45, 17, 4.5, 1.2), { fill: "#ffffff" }),
  ]],

  // 1203: 나무 망치
  ["item_1203", [
    ...frameBg("#32261e", "#18120e", "#d4985430", "#8e7054"),
    // 자루
    path("M 13 50 L 38 25 L 41 28 L 16 53 Z", { fill: "#9a683a", stroke: [INK, 1.5] }),
    // 큰 나무 망치 머리
    path("M 26 17 L 36 10 L 53 27 L 44 36 Z", {
      fill: "#b67e4a", grad: ["#6c4422", 34, 12, 46, 34], stroke: [INK, 1.6],
    }),
    // 철제 보강띠
    path("M 31 14 L 48 31", { stroke: ["#8894a6", 3.2] }),
    path("M 39 20 L 42 23", { stroke: ["#dce4f0", 1.5] }),
  ]],

  // 1204: 지팡이칼
  ["item_1204", [
    ...frameBg("#262230", "#13111a", "#c8b8e030", "#7e7694"),
    // 검집 (지팡이 하단)
    path("M 11 52 L 30 33 L 33 36 L 14 55 Z", { fill: "#3e3242", stroke: [INK, 1.4] }),
    // 드러난 세검 날
    path("M 29 33 L 45 17 L 47 19 L 31 35 Z", { fill: "#eef4fc", stroke: [INK, 1.3] }),
    // 황금 손잡이
    path("M 43 16 L 51 11 Q 55 12 53 16 L 46 21 Z", { fill: "#e8be54", stroke: [INK, 1.4] }),
    ellipse(31, 34, 3.0, 3.0, { fill: "#e8be54", stroke: [INK, 1.2] }),
  ]],

  // 2101: 모자
  ["item_2101", [
    ...frameBg("#2e203a", "#16101e", "#b078e834", "#846aa0"),
    // 챙
    ellipse(32, 44, 23, 7.5, { fill: "#7a5492", grad: ["#422a54", 32, 37, 32, 51], stroke: [INK, 1.6] }),
    // 모자 원뿔
    path("M 17 42 L 26 14 Q 32 10 38 14 L 47 42 Q 32 47 17 42 Z", {
      fill: "#8c62a8", grad: ["#4c3064", 24, 14, 42, 44], stroke: [INK, 1.6],
    }),
    // 금 띠
    path("M 18 37 Q 32 42 46 37 L 47 41 Q 32 46 17 41 Z", { fill: "#e8be54", stroke: [INK, 1.3] }),
  ]],

  // 2201: 수도복
  ["item_2201", [
    ...frameBg("#202838", "#101520", "#7090c830", "#6c7c98"),
    path("M 22 14 L 42 14 L 52 26 L 46 31 L 41 25 L 44 52 L 20 52 L 23 25 L 18 31 L 12 26 Z", {
      fill: "#64789c", grad: ["#384664", 32, 14, 32, 52], stroke: [INK, 1.6],
    }),
    // V자 목선
    path("M 26 14 L 32 23 L 38 14 Z", { fill: "#202430", stroke: [INK, 1.2] }),
    // 황금 허리띠
    path(rrect(21, 33, 22, 5, 1.5), { fill: "#dcb24c", stroke: [INK, 1.3] }),
    path("M 36 38 L 38 49 L 33 49 L 33 38 Z", { fill: "#c89c3c", stroke: [INK, 1.1] }),
  ]],

  // 2202: 귀족 외투
  ["item_2202", [
    ...frameBg("#361c28", "#1a0e16", "#d8688834", "#9c5e74"),
    path("M 21 13 L 43 13 L 52 27 L 46 32 L 42 26 L 45 52 L 34 52 L 32 40 L 30 52 L 19 52 L 22 26 L 18 32 L 12 27 Z", {
      fill: "#8e2c44", grad: ["#4e1424", 32, 13, 32, 52], stroke: [INK, 1.6],
    }),
    // 흰 셔츠 & 금 라펠
    path("M 26 13 L 32 28 L 38 13 Z", { fill: "#efe8dc", stroke: [INK, 1.2] }),
    path("M 23 14 L 30 28 L 26 29 L 21 17 Z", { fill: "#e8be54", stroke: [INK, 1.1] }),
    path("M 41 14 L 34 28 L 38 29 L 43 17 Z", { fill: "#e8be54", stroke: [INK, 1.1] }),
    ellipse(32, 33, 1.8, 1.8, { fill: "#ffe078" }),
  ]],

  // 2203: 넝마
  ["item_2203", [
    ...frameBg("#2c2620", "#161310", "#a8947428", "#7a6e5c"),
    path("M 22 15 L 42 15 L 48 26 L 43 30 L 42 49 L 36 45 L 32 51 L 27 46 L 21 50 L 21 30 L 16 26 Z", {
      fill: "#8c7a60", grad: ["#544838", 32, 15, 32, 50], stroke: [INK, 1.6],
    }),
    // 기운 패치
    path(rrect(25, 29, 9, 8, 1), { fill: "#6e5c44", stroke: [INK, 1.1] }),
    path("M 22 38 L 42 38", { stroke: ["#b89c68", 2.4] }),
  ]],

  // 2204: 여행 외투
  ["item_2204", [
    ...frameBg("#242e24", "#121812", "#88b87430", "#6e8666"),
    // 망토 외투 본체
    path("M 21 15 L 43 15 L 52 29 L 46 33 L 43 27 L 46 52 L 18 52 L 21 27 L 18 33 L 12 29 Z", {
      fill: "#6a7c52", grad: ["#3c4a2e", 32, 15, 32, 52], stroke: [INK, 1.6],
    }),
    // 어깨 케이프
    path("M 18 17 Q 32 13 46 17 L 50 28 Q 32 33 14 28 Z", {
      fill: "#7c8e60", grad: ["#4c5a3a", 32, 15, 32, 30], stroke: [INK, 1.4],
    }),
    // 가죽 띠
    path(rrect(20, 35, 24, 4.5, 1), { fill: "#7a4c2a", stroke: [INK, 1.3] }),
    path(rrect(30, 35, 4, 4.5, 1), { fill: "#e0b44c", stroke: [INK, 1.1] }),
  ]],

  // 2205: 판금 갑옷
  ["item_2205", [
    ...frameBg("#262d3a", "#131720", "#c0d8f838", "#889cb8"),
    // 어깨 견갑
    ellipse(18, 22, 8.5, 6.5, { rot: -20, fill: "#cfdbe8", grad: ["#6c7a8e", 14, 16, 22, 28], stroke: [INK, 1.5] }),
    ellipse(46, 22, 8.5, 6.5, { rot: 20, fill: "#cfdbe8", grad: ["#6c7a8e", 42, 16, 50, 28], stroke: [INK, 1.5] }),
    // 흉갑
    path("M 20 17 L 44 17 L 42 40 L 32 51 L 22 40 Z", {
      fill: "#dce6f2", grad: ["#68788e", 24, 17, 42, 50], stroke: [INK, 1.6],
    }),
    // 황금 가슴 문장
    path("M 32 23 L 37 30 L 32 37 L 27 30 Z", { fill: "#f0c858", stroke: [INK, 1.2] }),
    path("M 22 38 L 42 38", { stroke: ["#546072", 2.2] }),
  ]],

  // 2301: 바지
  ["item_2301", [
    ...frameBg("#2a2624", "#151312", "#a8948028", "#7c7268"),
    path("M 20 14 L 44 14 L 47 52 L 35 52 L 32 28 L 29 52 L 17 52 Z", {
      fill: "#6e645e", grad: ["#3e3834", 32, 14, 32, 52], stroke: [INK, 1.6],
    }),
    path(rrect(19, 14, 26, 5, 1), { fill: "#7a4e2c", stroke: [INK, 1.3] }),
    path(rrect(30, 14, 4, 5, 1), { fill: "#e0b44c", stroke: [INK, 1.1] }),
  ]],

  // 2302: 여행 바지
  ["item_2302", [
    ...frameBg("#2d2920", "#161410", "#c0a47028", "#887c60"),
    path("M 20 14 L 44 14 L 47 52 L 35 52 L 32 28 L 29 52 L 17 52 Z", {
      fill: "#8a7856", grad: ["#544832", 32, 14, 32, 52], stroke: [INK, 1.6],
    }),
    // 무릎 가죽 패드
    path(rrect(19, 34, 9, 8, 2), { fill: "#6e4628", stroke: [INK, 1.2] }),
    path(rrect(36, 34, 9, 8, 2), { fill: "#6e4628", stroke: [INK, 1.2] }),
    path(rrect(19, 14, 26, 5, 1), { fill: "#6c4224", stroke: [INK, 1.3] }),
  ]],

  // 2303: 해진 바지
  ["item_2303", [
    ...frameBg("#282522", "#141210", "#9c8e7824", "#726a5e"),
    path("M 20 15 L 44 15 L 45 45 L 41 42 L 37 48 L 34 44 L 32 28 L 29 47 L 24 43 L 19 46 Z", {
      fill: "#7c705e", grad: ["#484034", 32, 15, 32, 48], stroke: [INK, 1.6],
    }),
    path("M 20 17 L 44 17", { stroke: ["#b89c68", 2.4] }),
  ]],

  // 2304: 정강이받이
  ["item_2304", [
    ...frameBg("#242b38", "#12161e", "#b0c8e834", "#7c90ac"),
    // 좌/우 강철 각반
    path("M 15 16 L 28 16 L 29 51 L 17 51 Z", {
      fill: "#d4e0ee", grad: ["#66768c", 16, 16, 28, 51], stroke: [INK, 1.6],
    }),
    path("M 36 16 L 49 16 L 47 51 L 35 51 Z", {
      fill: "#d4e0ee", grad: ["#66768c", 36, 16, 48, 51], stroke: [INK, 1.6],
    }),
    // 무릎 보호대
    ellipse(22, 27, 6.5, 5.5, { fill: "#eef4fc", grad: ["#7a8ca4", 22, 22, 22, 32], stroke: [INK, 1.4] }),
    ellipse(42, 27, 6.5, 5.5, { fill: "#eef4fc", grad: ["#7a8ca4", 42, 22, 42, 32], stroke: [INK, 1.4] }),
  ]],

  // 2401: 장화
  ["item_2401", [
    ...frameBg("#2e221c", "#16110e", "#b882542e", "#846850"),
    path("M 22 14 L 38 14 L 38 38 L 49 42 Q 52 46 48 50 L 20 50 L 20 38 Z", {
      fill: "#8c5634", grad: ["#4a2a16", 24, 14, 46, 50], stroke: [INK, 1.6],
    }),
    // 접힌 윗단 커프
    path(rrect(20, 14, 20, 7, 2), { fill: "#a66c44", stroke: [INK, 1.4] }),
    path("M 20 47 L 50 47", { stroke: ["#2c1c14", 2.8] }),
  ]],

  // 2402: 가죽 신
  ["item_2402", [
    ...frameBg("#2c231c", "#16110e", "#c090602c", "#866c54"),
    path("M 18 28 L 34 28 L 40 37 L 50 40 Q 53 45 48 49 L 16 49 Z", {
      fill: "#a46a3e", grad: ["#5e381e", 22, 28, 48, 49], stroke: [INK, 1.6],
    }),
    path("M 31 31 L 37 37", { stroke: ["#e8d4b0", 1.8] }),
    path("M 29 34 L 35 40", { stroke: ["#e8d4b0", 1.8] }),
  ]],

  // 2403: 샌들
  ["item_2403", [
    ...frameBg("#2e261e", "#17130f", "#c8a0682c", "#8a765c"),
    // 밑창
    path("M 14 44 L 50 44 Q 52 48 48 50 L 16 50 Q 12 48 14 44 Z", {
      fill: "#9c6c42", stroke: [INK, 1.5],
    }),
    // 발등·발목 끈
    path("M 22 44 L 22 25 L 30 25 L 30 44", { stroke: ["#b8824e", 3.4] }),
    path("M 20 28 L 32 28", { stroke: ["#d4a064", 2.6] }),
    path("M 29 36 L 44 44", { stroke: ["#b8824e", 3.2] }),
    path("M 36 39 L 47 44", { stroke: ["#9c6838", 2.6] }),
  ]],

  // 2404: 철화
  ["item_2404", [
    ...frameBg("#242c38", "#12161e", "#b8d0ee34", "#7e92ac"),
    path("M 20 18 L 36 18 L 38 37 L 50 41 Q 53 46 48 50 L 18 50 Z", {
      fill: "#d8e4f2", grad: ["#66768c", 22, 18, 48, 50], stroke: [INK, 1.6],
    }),
    // 관절 판금선
    path("M 21 28 L 37 28", { stroke: [INK, 1.5] }),
    path("M 34 39 L 44 49", { stroke: [INK, 1.4] }),
    ellipse(28, 23, 3.5, 2.5, { fill: "#ffffff88" }),
  ]],

  // 2405: 감은 천
  ["item_2405", [
    ...frameBg("#2a2824", "#151412", "#c0b49828", "#7e786c"),
    path("M 20 22 L 35 22 L 37 38 L 48 41 Q 50 46 46 49 L 18 49 Z", {
      fill: "#cfc4ae", grad: ["#8a7e68", 22, 22, 46, 49], stroke: [INK, 1.6],
    }),
    // 붕대 감긴 줄
    path("M 20 28 L 35 26 M 20 34 L 36 32 M 19 41 L 41 39 M 26 48 L 44 43", {
      stroke: ["#6e6250", 1.8],
    }),
  ]],

  // 2501: 흰 장갑
  ["item_2501", [
    ...frameBg("#282c36", "#14161c", "#e8ecf834", "#8a92a4"),
    path("M 22 49 L 22 36 L 16 28 Q 16 24 20 25 L 24 30 L 24 16 Q 27 14 29 17 L 29 27 L 31 14 Q 34 12 36 15 L 36 27 L 39 16 Q 42 15 43 18 L 42 30 L 45 21 Q 48 21 48 24 L 44 38 L 42 49 Z", {
      fill: "#f6f4ee", grad: ["#c2c0bc", 32, 14, 32, 49], stroke: [INK, 1.6],
    }),
    path(rrect(21, 45, 22, 5, 1.5), { fill: "#e4be58", stroke: [INK, 1.2] }),
  ]],

  // 2502: 가죽 장갑
  ["item_2502", [
    ...frameBg("#2e241c", "#16110e", "#c088542e", "#886c52"),
    path("M 22 49 L 22 36 L 16 28 Q 16 24 20 25 L 24 30 L 24 17 Q 27 15 29 18 L 29 27 L 31 15 Q 34 13 36 16 L 36 27 L 39 17 Q 42 16 43 19 L 42 30 L 45 22 Q 48 22 48 25 L 44 38 L 42 49 Z", {
      fill: "#a46a3e", grad: ["#5e381e", 32, 14, 32, 49], stroke: [INK, 1.6],
    }),
    path(rrect(21, 43, 22, 6, 1.5), { fill: "#7a4a28", stroke: [INK, 1.3] }),
  ]],

  // 2503: 건틀릿
  ["item_2503", [
    ...frameBg("#242c38", "#12161e", "#b8d4f438", "#8094b0"),
    path("M 20 51 L 21 36 L 16 28 Q 16 24 20 25 L 24 30 L 24 16 Q 27 14 29 17 L 29 27 L 31 14 Q 34 12 36 15 L 36 27 L 39 16 Q 42 15 43 18 L 42 30 L 45 21 Q 48 21 48 24 L 44 38 L 44 51 Z", {
      fill: "#dce6f2", grad: ["#68788e", 24, 14, 42, 51], stroke: [INK, 1.6],
    }),
    // 너클 가드 & 소매 테두리
    path(rrect(23, 27, 20, 5, 2), { fill: "#f0c858", stroke: [INK, 1.3] }),
    path(rrect(19, 44, 26, 6, 1.5), { fill: "#94a4b8", stroke: [INK, 1.3] }),
  ]],

  // 3001: 회오리 베기 비급
  ["item_3001", [
    ...frameBg("#36261a", "#1a120d", "#f0a04838", "#a87e4c"),
    // 두루마리 본체
    path("M 15 43 L 40 18 L 51 29 L 26 54 Z", {
      fill: "#f2e2be", grad: ["#c4a874", 40, 18, 26, 54], stroke: [INK, 1.6],
    }),
    // 양끝 축
    ellipse(45, 23, 8, 4.5, { rot: 45, fill: "#d4a460", stroke: [INK, 1.4] }),
    ellipse(20, 48, 8, 4.5, { rot: 45, fill: "#b88848", stroke: [INK, 1.4] }),
    // 주황 리본 & 회오리 문양
    path("M 27 31 L 38 42", { stroke: ["#e8622c", 4.5] }),
    tstroke("#38b8e0", 2.2, 0.8, "M 28 38 Q 33 28 38 34"),
  ]],

  // 3002: 화염구 마도서
  ["item_3002", [
    ...frameBg("#3c1a18", "#1c0b0c", "#ff582848", "#c06444"),
    glow(32, 32, 20, 20, "#ff481844"),
    // 책 표지
    path(rrect(15, 11, 34, 42, 3), {
      fill: "#a82c24", grad: ["#5e1414", 16, 11, 48, 53], stroke: [INK, 1.6],
    }),
    // 책등 & 금 장식
    path(rrect(15, 11, 7, 42, 2), { fill: "#7a1c18", stroke: [INK, 1.4] }),
    path(rrect(24, 15, 21, 34, 2), { stroke: ["#e8be54", 1.5] }),
    // 표지 불꽃 문양
    path("M 34 22 Q 41 30 37 39 Q 34 42 31 39 Q 27 32 34 22 Z", {
      fill: "#ffe058", grad: ["#ff5018", 34, 22, 34, 41], stroke: [INK, 1.2],
    }),
  ]],

  // 4001: 흙 블록
  ["item_4001", [
    ...frameBg("#26221c", "#14110e", "#9870482e", "#7c6a54"),
    // 윗면 (잔디)
    path("M 32 13 L 52 24 L 32 35 L 12 24 Z", { fill: "#6aa848", grad: ["#4c8032", 32, 13, 32, 35], stroke: [INK, 1.5] }),
    // 좌면 (흙)
    path("M 12 24 L 32 35 L 32 53 L 12 42 Z", { fill: "#8c623c", grad: ["#664428", 12, 24, 32, 53], stroke: [INK, 1.5] }),
    // 우면 (어두운 흙)
    path("M 52 24 L 32 35 L 32 53 L 52 42 Z", { fill: "#6e4a2c", grad: ["#4c321c", 52, 24, 32, 53], stroke: [INK, 1.5] }),
    // 돌 알갱이 디테일
    ellipse(20, 38, 2.2, 1.8, { fill: "#5a3c22" }),
    ellipse(42, 41, 2.5, 1.8, { fill: "#402816" }),
  ]],

  // 4002: 나무 판자
  ["item_4002", [
    ...frameBg("#2c241a", "#16120d", "#c898582e", "#8c7454"),
    // 윗면
    path("M 32 13 L 52 24 L 32 35 L 12 24 Z", { fill: "#d4a468", grad: ["#b48248", 32, 13, 32, 35], stroke: [INK, 1.5] }),
    // 좌면
    path("M 12 24 L 32 35 L 32 53 L 12 42 Z", { fill: "#b8864c", grad: ["#8e6232", 12, 24, 32, 53], stroke: [INK, 1.5] }),
    // 우면
    path("M 52 24 L 32 35 L 32 53 L 52 42 Z", { fill: "#966838", grad: ["#6e4a24", 52, 24, 32, 53], stroke: [INK, 1.5] }),
    // 판자 이음선
    path("M 12 33 L 32 44 L 52 33", { stroke: [INK, 1.2] }),
    path("M 22 18 L 42 29", { stroke: [INK, 1.1] }),
  ]],

  // 910: 돌 조각
  ["item_910", [
    ...frameBg("#252830", "#13151a", "#a4b0c02c", "#747c8a"),
    path("M 14 42 L 24 22 L 40 26 L 38 46 L 20 49 Z", {
      fill: "#9ca4b0", grad: ["#565e6a", 22, 22, 38, 48], stroke: [INK, 1.6],
    }),
    path("M 34 36 L 45 24 L 53 35 L 48 48 L 36 47 Z", {
      fill: "#b8c0cc", grad: ["#6a7280", 44, 24, 48, 48], stroke: [INK, 1.5],
    }),
    path("M 24 24 L 38 27 L 31 35 L 18 35 Z", { fill: "#ccd4e0" }),
  ]],

  // 920: 통나무
  ["item_920", [
    ...frameBg("#2c221a", "#16110d", "#b882482e", "#84684c"),
    // 통나무 몸통
    path("M 14 38 L 40 16 L 52 28 L 26 50 Z", {
      fill: "#8c5c34", grad: ["#523218", 40, 16, 26, 50], stroke: [INK, 1.6],
    }),
    // 나이테 단면
    ellipse(20, 44, 9, 6.5, { rot: 42, fill: "#e0be88", rgrad: "#b88a50", stroke: [INK, 1.5] }),
    ellipse(20, 44, 4.5, 3.2, { rot: 42, stroke: ["#8c5e30", 1.2] }),
    // 나무껍질 줄
    path("M 31 28 L 42 19 M 34 36 L 46 26", { stroke: ["#462812", 1.5] }),
  ]],

  // 921: 풀
  ["item_921", [
    ...frameBg("#1a2e1e", "#0e1810", "#68d86034", "#5c9460"),
    path("M 28 49 Q 20 30 12 18 Q 25 22 33 44 Z", { fill: "#52b846", stroke: [INK, 1.3] }),
    path("M 36 49 Q 44 30 52 18 Q 39 22 31 44 Z", { fill: "#46a23c", stroke: [INK, 1.3] }),
    path("M 27 49 Q 27 25 32 12 Q 38 25 37 49 Z", { fill: "#82e464", grad: ["#48a83e", 32, 12, 32, 49], stroke: [INK, 1.3] }),
    path("M 29 49 Q 19 38 13 33 Q 24 33 32 48 Z", { fill: "#6cd454", stroke: [INK, 1.2] }),
    path("M 35 49 Q 45 38 51 33 Q 40 33 32 48 Z", { fill: "#60c44a", stroke: [INK, 1.2] }),
    // 묶음 끈
    path("M 24 46 L 40 46", { stroke: ["#e0bc68", 3.2] }),
  ]],

  // 922: 가문비 통나무
  ["item_922", [
    ...frameBg("#222830", "#11151c", "#98b8d830", "#6e8298"),
    path("M 14 38 L 40 16 L 52 28 L 26 50 Z", {
      fill: "#685444", grad: ["#3e3026", 40, 16, 26, 50], stroke: [INK, 1.6],
    }),
    ellipse(20, 44, 9, 6.5, { rot: 42, fill: "#d8c4a4", rgrad: "#a48c68", stroke: [INK, 1.5] }),
    // 위에 쌓인 눈
    path("M 24 29 Q 32 20 42 16 Q 46 18 44 22 Q 34 26 26 33 Z", {
      fill: "#eef6ff", grad: ["#c0d8f0", 34, 16, 34, 33], stroke: [INK, 1.2],
    }),
  ]],

  // 923: 얼음 결정
  ["item_923", [
    ...frameBg("#182c3e", "#0c1622", "#78e0ff48", "#68b0d8"),
    glow(32, 32, 22, 22, "#60d8ff50"),
    // 중앙 큰 결정
    path("M 32 10 L 41 26 L 37 51 L 27 51 L 23 26 Z", {
      fill: "#d8f8ff", grad: ["#48a8e0", 28, 12, 38, 51], stroke: [INK, 1.5],
    }),
    // 왼쪽 결정
    path("M 18 22 L 26 32 L 25 49 L 17 47 L 14 33 Z", {
      fill: "#b8ecff", grad: ["#3890cc", 18, 22, 24, 49], stroke: [INK, 1.4],
    }),
    // 오른쪽 결정
    path("M 46 20 L 51 34 L 46 49 L 38 48 L 40 31 Z", {
      fill: "#c8f2ff", grad: ["#4098d4", 46, 20, 44, 49], stroke: [INK, 1.4],
    }),
    path(star4(32, 20, 5, 1.3), { fill: "#ffffff" }),
  ]],
];

// ── 주문서/물약 도우미 ────────────────────────────────────────────────────────
function scrollIcon(topCol, botCol, glowCol, sealCol, ribbonCol) {
  return [
    ...frameBg(topCol, botCol, glowCol, sealCol),
    // 두루마리 몸통
    path("M 17 16 L 45 16 Q 49 32 45 48 L 17 48 Q 21 32 17 16 Z", {
      fill: "#f2e2be", grad: ["#cbb07c", 20, 16, 46, 48], stroke: [INK, 1.5],
    }),
    // 위아래 말린 봉
    path(rrect(13, 12, 36, 7, 3.5), { fill: "#d8be88", grad: ["#9c7e4c", 31, 12, 31, 19], stroke: [INK, 1.4] }),
    path(rrect(13, 45, 36, 7, 3.5), { fill: "#d8be88", grad: ["#9c7e4c", 31, 45, 31, 52], stroke: [INK, 1.4] }),
    // 띠 & 룬 글씨
    path("M 18 32 L 46 32", { stroke: [ribbonCol, 3.2] }),
    path("M 23 24 L 40 24 M 25 28 L 38 28 M 23 39 L 39 39", { stroke: ["#785c3888", 1.3] }),
    // 밀랍 인장
    glow(32, 32, 11, 11, glowCol),
    ellipse(32, 32, 6.2, 6.2, { fill: sealCol, stroke: [INK, 1.3] }),
    path(star4(32, 32, 3.6, 1.1), { fill: "#ffffffdd" }),
  ];
}

// ══════════════════════════════════════════════════════════════════════════════
// 4. 제작·재료·강화·장비 아이콘 아틀라스 (17종 — 6×3, 64×64)
// ══════════════════════════════════════════════════════════════════════════════
const ITEMS_CRAFT = [
  // (0,0) 924: 철광석
  ["item_924", [
    ...frameBg("#252830", "#12141a", "#a8c0e038", "#748498"),
    path("M 14 42 L 18 22 L 34 14 L 49 23 L 50 42 L 36 51 L 20 49 Z", {
      fill: "#686e78", grad: ["#32363e", 22, 16, 46, 50], stroke: [INK, 1.6],
    }),
    path("M 22 26 L 34 19 L 41 28 L 30 34 Z", { fill: "#d4e2f4", grad: ["#8ca0b8", 24, 20, 38, 34], stroke: [INK, 1.2] }),
    path("M 35 34 L 46 29 L 45 40 L 36 45 Z", { fill: "#c2d4ea", grad: ["#7a8ea8", 36, 30, 45, 44], stroke: [INK, 1.2] }),
    path("M 18 35 L 27 36 L 26 45 L 18 42 Z", { fill: "#b0c4dc", stroke: [INK, 1.1] }),
    path(star4(31, 24, 3.5, 1.0), { fill: "#ffffff" }),
  ]],
  // (64,0) 925: 야생 열매
  ["item_925", [
    ...frameBg("#2d1828", "#160c14", "#ff488838", "#a8527a"),
    path("M 32 14 Q 20 12 15 22 Q 26 24 32 18 Z", { fill: "#52b846", stroke: [INK, 1.3] }),
    path("M 32 14 Q 44 12 49 22 Q 38 24 32 18 Z", { fill: "#429e3a", stroke: [INK, 1.3] }),
    ellipse(23, 36, 10, 10.5, { fill: "#e8346a", rgrad: "#7a1236", stroke: [INK, 1.5] }),
    ellipse(41, 36, 10, 10.5, { fill: "#d82860", rgrad: "#6c0e30", stroke: [INK, 1.5] }),
    ellipse(32, 31, 10.5, 11, { fill: "#ff487e", rgrad: "#8c143c", stroke: [INK, 1.6] }),
    ellipse(28, 27, 3.2, 2.0, { rot: -30, fill: "#ffffff99" }),
    ellipse(20, 33, 2.4, 1.5, { rot: -30, fill: "#ffffff77" }),
  ]],
  // (128,0) 926: 송진
  ["item_926", [
    ...frameBg("#302212", "#181008", "#ffb83848", "#c88a32"),
    glow(32, 35, 20, 20, "#ffaa2248"),
    path("M 32 11 Q 49 30 47 41 Q 45 53 32 53 Q 19 53 17 41 Q 15 30 32 11 Z", {
      fill: "#ffd25a", grad: ["#b85810", 26, 16, 40, 52], stroke: [INK, 1.6],
    }),
    ellipse(26, 36, 4.2, 8.5, { rot: 14, fill: "#fff4b8aa" }),
    ellipse(38, 43, 2.6, 2.6, { fill: "#ffe89088" }),
  ]],
  // (192,0) 927: 철 주괴
  ["item_927", [
    ...frameBg("#242a34", "#12161e", "#c4d8f03c", "#8c9eb4"),
    path("M 10 38 L 28 24 L 54 24 L 38 38 Z", { fill: "#eef4fc", grad: ["#b4c4d8", 18, 24, 48, 38], stroke: [INK, 1.5] }),
    path("M 10 38 L 38 38 L 36 48 L 14 48 Z", { fill: "#9aaac0", grad: ["#5e6c80", 24, 38, 24, 48], stroke: [INK, 1.5] }),
    path("M 38 38 L 54 24 L 50 35 L 36 48 Z", { fill: "#7a8aa0", grad: ["#485466", 44, 24, 44, 48], stroke: [INK, 1.5] }),
    path("M 22 33 L 34 27", { stroke: ["#ffffffbb", 2.0] }),
  ]],
  // (256,0) 510: 열매 주스
  ["item_510", [
    ...frameBg("#2a162c", "#140a16", "#c848ff40", "#9c54b8"),
    path(rrect(26, 10, 12, 6, 2), { fill: "#b8844c", stroke: [INK, 1.3] }),
    path("M 25 16 L 39 16 L 39 24 L 47 38 Q 49 51 32 51 Q 15 51 17 38 L 25 24 Z", {
      fill: "#dce8f444", stroke: [INK, 1.6],
    }),
    path("M 20 34 L 44 34 L 46 39 Q 47 49 32 49 Q 17 49 18 39 Z", {
      fill: "#e04498", grad: ["#6c24a8", 32, 34, 32, 49], stroke: [INK, 1.2],
    }),
    ellipse(26, 40, 2.8, 6.0, { rot: 12, fill: "#ffffff88" }),
  ]],
  // (320,0) 511: 집중의 비약
  ["item_511", [
    ...frameBg("#142838", "#0a141e", "#48e0ff48", "#4ca8c8"),
    glow(32, 36, 20, 20, "#40d8ff48"),
    path(rrect(27, 10, 10, 6, 2), { fill: "#d8b464", stroke: [INK, 1.3] }),
    path("M 26 16 L 38 16 L 37 25 L 48 40 L 42 51 L 22 51 L 16 40 L 27 25 Z", {
      fill: "#72f0ff", grad: ["#1c78b8", 24, 24, 42, 51], stroke: [INK, 1.6],
    }),
    path(star4(32, 38, 6.5, 1.8), { fill: "#ffffffdd" }),
  ]],
  // (0,64) 1205: 사냥꾼 활
  ["item_1205", [
    ...frameBg("#222b1e", "#10160e", "#a8d87038", "#74945c"),
    path("M 20 12 L 20 52", { stroke: ["#ece6d8", 1.8] }),
    path("M 20 12 Q 48 16 48 32 Q 48 48 20 52", { stroke: ["#8c5830", 5.2] }),
    path("M 20 12 Q 48 16 48 32 Q 48 48 20 52", { stroke: ["#c0844c", 2.0] }),
    path(rrect(44.5, 27, 6.5, 10, 2), { fill: "#4a2c1c", stroke: [INK, 1.2] }),
    // 화살
    path("M 13 32 L 52 32", { stroke: ["#d8c4a0", 2.2] }),
    path("M 55 32 L 47 28 L 49 32 L 47 36 Z", { fill: "#e4eef8", stroke: [INK, 1.1] }),
  ]],
  // (64,64) 1206: 서리 지팡이
  ["item_1206", [
    ...frameBg("#142638", "#0a121c", "#70e4ff4c", "#5ca8d4"),
    glow(44, 19, 16, 16, "#7ce8ff60"),
    path("M 14 52 L 40 24", { stroke: [INK, 6.4] }),
    path("M 14 52 L 40 24", { stroke: ["#586e86", 4.0] }),
    path("M 37 21 L 45 29", { stroke: ["#dce6f2", 3.6] }),
    path("M 45 8 L 52 19 L 44 27 L 36 18 Z", { fill: "#e0fbff", grad: ["#48b8f0", 40, 10, 48, 26], stroke: [INK, 1.4] }),
    path(star4(44, 17, 4.5, 1.2), { fill: "#ffffff" }),
  ]],
  // (128,64) 1207: 철 도끼
  ["item_1207", [
    ...frameBg("#2c2220", "#16100e", "#d8c4b038", "#947c70"),
    path("M 14 52 L 46 16", { stroke: [INK, 6.4] }),
    path("M 14 52 L 46 16", { stroke: ["#8a5832", 4.0] }),
    path("M 36 18 Q 52 14 53 32 Q 45 40 34 30 L 32 23 Z", {
      fill: "#e4ecf6", grad: ["#76869c", 48, 16, 34, 34], stroke: [INK, 1.5],
    }),
    path("M 38 16 L 31 12 L 33 21 Z", { fill: "#6e7c90", stroke: [INK, 1.3] }),
    path("M 48 20 Q 51 26 49 32", { stroke: ["#ffffffcc", 1.8] }),
  ]],
  // (192,64) 930: 강화석
  ["item_930", [
    ...frameBg("#18243c", "#0c1220", "#68a8ff4c", "#5c8ed8"),
    glow(32, 32, 22, 22, "#58a0ff58"),
    path("M 32 9 L 49 24 L 44 49 L 20 49 L 15 24 Z", {
      fill: "#a8d8ff", grad: ["#2c64c4", 24, 10, 40, 49], stroke: [INK, 1.6],
    }),
    path("M 32 9 L 40 28 L 32 49 L 24 28 Z", { fill: "#e4f4ffaa" }),
    path(star4(32, 26, 6, 1.6), { fill: "#ffffff" }),
  ]],
  // (256,64) 931: 불꽃 주문서
  ["item_931", scrollIcon("#321a14", "#180c08", "#ff682850", "#ff5220", "#b82c12")],
  // (320,64) 932: 서리 주문서
  ["item_932", scrollIcon("#142638", "#0a121c", "#58d4ff50", "#3cb8f0", "#1c6ca8")],
  // (0,128) 933: 생명 주문서
  ["item_933", scrollIcon("#162c1c", "#0a160e", "#58e86850", "#42c852", "#1e7a2c")],
  // (64,128) 911: 늑대 송곳니
  ["item_911", [
    ...frameBg("#1e2630", "#0e141a", "#c8e0f838", "#7c94aa"),
    path("M 19 14 Q 20 38 35 50 Q 29 34 30 14 Z", {
      fill: "#f8f4e8", grad: ["#b8b09c", 20, 14, 34, 48], stroke: [INK, 1.5],
    }),
    path("M 36 16 Q 38 34 49 44 Q 44 31 45 16 Z", {
      fill: "#f0ece0", grad: ["#a8a08c", 36, 16, 48, 42], stroke: [INK, 1.4],
    }),
  ]],
  // (128,128) 912: 불꽃 잔재
  ["item_912", [
    ...frameBg("#321610", "#180a06", "#ff642050", "#c84c20"),
    glow(32, 34, 22, 22, "#ff581858"),
    path("M 16 44 L 22 28 L 40 26 L 48 42 L 34 51 Z", { fill: "#3c2620", stroke: [INK, 1.5] }),
    path("M 32 10 Q 44 26 40 39 Q 36 46 28 42 Q 18 34 26 22 Q 28 28 32 10 Z", {
      fill: "#ffe468", grad: ["#ff4810", 32, 12, 32, 44], stroke: [INK, 1.3],
    }),
  ]],
  // (192,128) 913: 낡은 뼈
  ["item_913", [
    ...frameBg("#282420", "#141210", "#d8ccb430", "#8a7e6e"),
    path("M 18 46 L 46 18", { stroke: [INK, 10] }),
    path("M 18 46 L 46 18", { stroke: ["#e4dac4", 7] }),
    ellipse(15, 42, 5.2, 5.2, { fill: "#e4dac4", stroke: [INK, 1.3] }),
    ellipse(21, 49, 5.2, 5.2, { fill: "#d4c8ae", stroke: [INK, 1.3] }),
    ellipse(43, 15, 5.2, 5.2, { fill: "#ece4d0", stroke: [INK, 1.3] }),
    ellipse(49, 21, 5.2, 5.2, { fill: "#dcd0b8", stroke: [INK, 1.3] }),
  ]],
  // (256,128) 914: 이끼 핵
  ["item_914", [
    ...frameBg("#18281c", "#0c140e", "#60e8684c", "#508858"),
    glow(32, 32, 22, 22, "#48dc5850"),
    ellipse(32, 32, 19, 18, { fill: "#5a6654", rgrad: "#2e362c", stroke: [INK, 1.6] }),
    path("M 16 26 Q 24 14 38 17 Q 30 24 22 29 Z", { fill: "#4ea844", stroke: [INK, 1.1] }),
    ellipse(32, 34, 8.5, 8.5, { fill: "#b8ff70", rgrad: "#2ea836", stroke: [INK, 1.3] }),
    path(star4(32, 34, 4.5, 1.2), { fill: "#ffffffdd" }),
  ]],
];

// ══════════════════════════════════════════════════════════════════════════════
// 5. 추가 스킬 아이콘 (17~34 — 6×3, 64×64)
// ══════════════════════════════════════════════════════════════════════════════
const arrow = (x0, y0, x1, y1, shaft, head) => {
  const dx = x1 - x0, dy = y1 - y0, L = Math.hypot(dx, dy), ux = dx / L, uy = dy / L, nx = -uy, ny = ux;
  const hx = x1 - ux * 9, hy = y1 - uy * 9;
  return [
    path(`M ${f(x0)} ${f(y0)} L ${f(hx)} ${f(hy)}`, { stroke: [INK, 4.2] }),
    path(`M ${f(x0)} ${f(y0)} L ${f(hx)} ${f(hy)}`, { stroke: [shaft, 2.2] }),
    path(poly([[x1, y1], [hx + nx * 5, hy + ny * 5], [hx - nx * 5, hy - ny * 5]]), { fill: head, stroke: [INK, 1.3] }),
    path(poly([[x0, y0], [x0 - ux * 5 + nx * 4, y0 - uy * 5 + ny * 4], [x0 + ux * 3, y0 + uy * 3], [x0 - ux * 5 - nx * 4, y0 - uy * 5 - ny * 4]]), { fill: "#e8e0d0", stroke: [INK, 1.0] }),
  ];
};
const bolt = (col) => path("M 36 10 L 20 34 L 30 34 L 24 54 L 44 26 L 33 26 L 40 10 Z", { fill: "#fff6b0", grad: [col, 32, 10, 32, 54], stroke: [INK, 1.5] });
const flame = (cx, cy, s, top, bot) => path(
  `M ${f(cx)} ${f(cy - 20 * s)} Q ${f(cx + 14 * s)} ${f(cy - 4 * s)} ${f(cx + 11 * s)} ${f(cy + 8 * s)} Q ${f(cx + 7 * s)} ${f(cy + 17 * s)} ${f(cx)} ${f(cy + 17 * s)} Q ${f(cx - 7 * s)} ${f(cy + 17 * s)} ${f(cx - 11 * s)} ${f(cy + 8 * s)} Q ${f(cx - 13 * s)} ${f(cy - 2 * s)} ${f(cx - 4 * s)} ${f(cy - 9 * s)} Q ${f(cx - 2 * s)} ${f(cy - 2 * s)} ${f(cx + 2 * s)} ${f(cy - 4 * s)} Q ${f(cx + 3 * s)} ${f(cy - 12 * s)} ${f(cx)} ${f(cy - 20 * s)} Z`,
  { fill: top, grad: [bot, cx, cy - 20 * s, cx, cy + 17 * s], stroke: [INK, 1.4] });
const flake = (cx, cy, r, col) => {
  let d = "";
  for (let i = 0; i < 3; i++) {
    const a = (i * Math.PI) / 3;
    d += `M ${f(cx - Math.cos(a) * r)} ${f(cy - Math.sin(a) * r)} L ${f(cx + Math.cos(a) * r)} ${f(cy + Math.sin(a) * r)} `;
  }
  return path(d, { stroke: [col, 2.2] });
};
const rune = (cx, cy, r, col) => [
  ellipse(cx, cy, r, r * 0.55, { stroke: [col, 2.0] }),
  ellipse(cx, cy, r * 0.66, r * 0.36, { stroke: [col + "aa", 1.3] }),
  path(`M ${f(cx - r * 0.7)} ${f(cy)} L ${f(cx + r * 0.7)} ${f(cy)} M ${f(cx)} ${f(cy - r * 0.4)} L ${f(cx)} ${f(cy + r * 0.4)}`, { stroke: [col + "88", 1.2] }),
];
const blade = (rot) => {
  const c = Math.cos(rot), s = Math.sin(rot), P = (x, y) => [32 + x * c - y * s, 32 + x * s + y * c];
  return [
    path(poly([P(-20, -2), P(16, -3), P(22, 0), P(16, 3), P(-20, 2)]), { fill: "#eef4fc", grad: ["#8a98ae", 20, 20, 44, 44], stroke: [INK, 1.4] }),
    path(poly([P(-21, -6), P(-18, -6), P(-18, 6), P(-21, 6)]), { fill: "#e0b858", stroke: [INK, 1.2] }),
    path(poly([P(-28, -1.8), P(-21, -1.8), P(-21, 1.8), P(-28, 1.8)]), { fill: "#7a4e2c", stroke: [INK, 1.1] }),
  ];
};

const SKILLS_EXTRA = [
  // 17 서리 화살
  ["skill_17", [...frameBg("#16283a", "#0b1420", "#68c8ff40", "#5c8cb4"),
    path("M 10 54 L 40 24", { stroke: ["#a8e4ff55", 7] }),
    ...arrow(12, 52, 50, 14, "#b8e8ff", "#e8f8ff"), flake(46, 42, 7, "#d8f4ff"), flake(20, 20, 5, "#a8dcff")]],
  // 18 화염 폭발
  ["skill_18", [...frameBg("#3a1a10", "#1c0c08", "#ff782c48", "#b06a3c"),
    glow(32, 38, 22, 14, "#ff6a2066"), ellipse(32, 46, 20, 6, { fill: "#ff9a3c55", stroke: ["#ffb85888", 1.4] }),
    flame(32, 32, 1.1, "#ffe070", "#e0381c"), flame(32, 36, 0.55, "#fffbe0", "#ffb040"),
    path(star4(14, 20, 4, 1.2), { fill: "#ffd070" }), path(star4(50, 22, 3, 1), { fill: "#ffd070" })]],
  // 19 명상
  ["skill_19", [...frameBg("#1c1a38", "#0e0d1e", "#9c88ff40", "#7a6cb4"),
    ellipse(32, 30, 20, 20, { stroke: ["#b8a8ff66", 1.6] }),
    ellipse(32, 22, 6, 6, { fill: "#d8d0ff", stroke: [INK, 1.4] }),
    path("M 22 44 Q 32 26 42 44 Q 32 50 22 44 Z", { fill: "#7a6cd8", grad: ["#3c3080", 32, 28, 32, 48], stroke: [INK, 1.4] }),
    path("M 14 48 Q 32 40 50 48 Q 32 54 14 48 Z", { fill: "#5c50b0", stroke: [INK, 1.4] }),
    path(star4(32, 10, 3.5, 1), { fill: "#ffffff" })]],
  // 20 부채꼴 사격
  ["skill_20", [...frameBg("#24301a", "#11180c", "#b8e05838", "#7c9c4c"),
    path("M 12 52 L 22 12 Q 42 8 52 42 Z", { fill: "#d8f08822" }),
    ...arrow(12, 52, 24, 12, "#c89c5c", "#e8e8e8"), ...arrow(12, 52, 40, 16, "#c89c5c", "#e8e8e8"), ...arrow(12, 52, 52, 32, "#c89c5c", "#e8e8e8")]],
  // 21 독화살
  ["skill_21", [...frameBg("#1e2e18", "#0e170c", "#7cff4c40", "#68a050"),
    ...arrow(12, 52, 50, 14, "#c89c5c", "#9cff6c"),
    ellipse(44, 36, 4, 5, { fill: "#8cf060", stroke: [INK, 1.2] }), ellipse(36, 44, 3, 3.6, { fill: "#6cd040", stroke: [INK, 1.1] }),
    ellipse(52, 26, 2.4, 2.8, { fill: "#a8ff7c" })]],
  // 22 질풍 걸음
  ["skill_22", [...frameBg("#18302e", "#0b1817", "#68ffd440", "#5ca098"),
    path("M 24 46 L 30 22 Q 34 16 40 20 L 44 30 L 38 32 L 36 26 L 32 44 Q 31 50 24 46 Z", { fill: "#e8f4f0", grad: ["#7ca8a0", 30, 18, 34, 48], stroke: [INK, 1.4] }),
    tstroke("#a8ffeccc", 2.6, 0.4, "M 8 26 Q 16 22 24 26"), tstroke("#a8ffeccc", 2.6, 0.4, "M 6 36 Q 14 32 22 36"), tstroke("#a8ffeccc", 2.2, 0.4, "M 10 46 Q 16 43 22 46")]],
  // 23 충격 강타
  ["skill_23", [...frameBg("#342416", "#1a120b", "#ffc84c40", "#a8844c"),
    path(star4(36, 38, 16, 5), { fill: "#ffe07888" }),
    path("M 12 20 L 30 38 L 34 34 L 16 16 Z", { fill: "#8a5a30", stroke: [INK, 1.3] }),
    path(rrect(28, 26, 18, 14, 2), { fill: "#c4ccd8", grad: ["#5c6474", 30, 26, 44, 40], stroke: [INK, 1.5] }),
    path(star4(50, 48, 4, 1.2), { fill: "#fff0b0" }), path(star4(22, 48, 3, 1), { fill: "#fff0b0" })]],
  // 24 전투 함성
  ["skill_24", [...frameBg("#3a1818", "#1c0b0b", "#ff584840", "#b05858"),
    path("M 14 26 L 26 26 L 40 14 L 40 50 L 26 38 L 14 38 Z", { fill: "#e8c070", grad: ["#9c6a28", 20, 16, 40, 50], stroke: [INK, 1.5] }),
    path("M 45 22 Q 52 32 45 42", { stroke: ["#ffb0a0", 2.4] }), path("M 49 16 Q 60 32 49 48", { stroke: ["#ff8a7c", 2.0] })]],
  // 25 서리 폭풍
  ["skill_25", [...frameBg("#18243c", "#0b1220", "#88b8ff48", "#6688c0"),
    ...rune(32, 44, 20, "#b8dcff"), path("M 18 14 Q 32 6 46 14 Q 40 24 32 20 Q 24 30 20 22 Z", { fill: "#d8ecff", grad: ["#6088c0", 32, 8, 32, 30], stroke: [INK, 1.4] }),
    flake(22, 36, 5, "#ffffff"), flake(42, 34, 6, "#e0f4ff"), flake(32, 46, 4, "#c8ecff")]],
  // 26 맹독 돌풍
  ["skill_26", [...frameBg("#20301a", "#10180c", "#98ff5c40", "#6c9c48"),
    path("M 10 40 Q 22 20 44 22 Q 54 24 52 32 Q 40 26 30 34 Q 22 42 10 40 Z", { fill: "#b8f088", grad: ["#4c8c30", 20, 22, 50, 40], stroke: [INK, 1.4] }),
    path("M 14 50 Q 28 36 48 40 Q 40 46 30 46 Q 22 50 14 50 Z", { fill: "#8cd060", stroke: [INK, 1.3] }),
    ellipse(46, 48, 3, 3.5, { fill: "#a8ff70", stroke: [INK, 1.1] }), ellipse(20, 22, 2.4, 2.8, { fill: "#a8ff70" })]],
  // 27 마력 탄
  ["skill_27", [...frameBg("#241a3a", "#110c1e", "#b878ff48", "#8a6cc0"),
    tstroke("#c8a0ff88", 7, 0.5, "M 46 18 L 16 48"), glow(44, 20, 12, 12, "#c890ff88"),
    ellipse(44, 20, 9, 9, { fill: "#f0e0ff", rgrad: "#8848e0", stroke: [INK, 1.4] }), path(star4(44, 20, 4, 1.2), { fill: "#ffffff" })]],
  // 28 화살 (궁수 기본 공격)
  ["skill_28", [...frameBg("#2e2618", "#17130c", "#e8c87838", "#9c8458"), ...arrow(12, 52, 52, 12, "#c89c5c", "#eef0f4")]],
  // 29 십자 베기
  ["skill_29", [...frameBg("#2d2430", "#16121c", "#ff606038", "#9c6870"),
    tstroke("#ffffffdd", 4.5, 0.5, "M 12 14 L 52 50"), tstroke("#ffffffdd", 4.5, 0.5, "M 52 14 L 12 50"),
    tstroke("#ff8080aa", 2.0, 0.4, "M 14 18 L 48 50"), tstroke("#ff8080aa", 2.0, 0.4, "M 50 18 L 16 50"),
    path(star4(32, 32, 7, 2), { fill: "#fff4e0" })]],
  // 30 여명의 등불
  ["skill_30", [...frameBg("#3a2c14", "#1c150a", "#ffd86858", "#b8964c"),
    glow(32, 34, 24, 24, "#ffe08880"),
    path("M 26 14 L 38 14 L 36 20 L 28 20 Z", { fill: "#c89c48", stroke: [INK, 1.3] }),
    path("M 24 20 L 40 20 L 42 44 L 22 44 Z", { fill: "#fff0b0", grad: ["#e8a838", 32, 20, 32, 44], stroke: [INK, 1.5] }),
    flame(32, 34, 0.45, "#ffffff", "#ffc040"), path(rrect(20, 44, 24, 6, 2), { fill: "#c89c48", stroke: [INK, 1.3] }),
    path("M 8 32 L 16 32 M 48 32 L 56 32 M 32 4 L 32 10", { stroke: ["#fff0b0aa", 2] })]],
  // 31 낙뢰
  ["skill_31", [...frameBg("#1e1e38", "#0e0e1c", "#e8e86848", "#8888c0"),
    path("M 8 14 Q 20 4 32 10 Q 44 4 56 14 Q 50 20 32 18 Q 14 20 8 14 Z", { fill: "#6c6c94", stroke: [INK, 1.3] }),
    glow(32, 46, 16, 8, "#ffff8866"), bolt("#e8c020"), ellipse(28, 52, 12, 3, { stroke: ["#fff08888", 1.4] })]],
  // 32 침묵의 낙인
  ["skill_32", [...frameBg("#2a1838", "#150c1c", "#c058ff48", "#9058b8"),
    ...rune(32, 40, 22, "#d090ff"), ellipse(32, 26, 11, 11, { fill: "#3c1c58", stroke: ["#d090ff", 2] }),
    path("M 26 26 L 38 26", { stroke: ["#f0d0ff", 3] }), path("M 24 18 L 40 34", { stroke: ["#ff70b0", 2.4] })]],
  // 33 별빛 관통
  ["skill_33", [...frameBg("#1c2440", "#0e1220", "#fff0a048", "#8890c0"),
    tstroke("#fff4c0cc", 8, 0.6, "M 8 52 L 52 12"), ...arrow(10, 50, 52, 12, "#fff0c0", "#ffffff"),
    path(star4(52, 12, 8, 2), { fill: "#ffffff" }), path(star4(20, 22, 3, 1), { fill: "#fff0b0" }), path(star4(42, 46, 3, 1), { fill: "#fff0b0" })]],
  // 34 서리 화살비
  ["skill_34", [...frameBg("#16283a", "#0b1420", "#68c8ff40", "#5c8cb4"),
    ellipse(32, 50, 20, 5, { stroke: ["#a8dcff99", 1.6] }),
    ...arrow(18, 10, 22, 44, "#b8e8ff", "#e8f8ff"), ...arrow(32, 6, 32, 42, "#b8e8ff", "#e8f8ff"), ...arrow(46, 10, 42, 44, "#b8e8ff", "#e8f8ff"),
    flake(14, 48, 4, "#ffffff"), flake(50, 48, 4, "#ffffff")]],
];

// ══════════════════════════════════════════════════════════════════════════════
// 6. 추가 아이템 아이콘 (상급 물약·장신구·비급 — 6×4, 64×64)
// ══════════════════════════════════════════════════════════════════════════════
function necklace(top, bot, glowCol, chain, gem, gemDark) {
  return [...frameBg(top, bot, glowCol, "#887c90"),
    path("M 14 12 Q 14 40 32 44 Q 50 40 50 12", { stroke: [INK, 3.6] }),
    path("M 14 12 Q 14 40 32 44 Q 50 40 50 12", { stroke: [chain, 2.0] }),
    path("M 32 40 L 40 48 L 32 58 L 24 48 Z", { fill: gem, grad: [gemDark, 32, 40, 32, 58], stroke: [INK, 1.5] }),
    path(star4(29, 46, 2.5, 0.8), { fill: "#ffffff" })];
}
function ring(top, bot, glowCol, band, gem, gemDark) {
  return [...frameBg(top, bot, glowCol, "#887c90"),
    ellipse(32, 38, 15, 13, { stroke: [INK, 7] }), ellipse(32, 38, 15, 13, { stroke: [band, 4.4] }),
    ellipse(28, 34, 13, 11, { stroke: ["#ffffff44", 1.2] }),
    path("M 32 14 L 41 22 L 32 30 L 23 22 Z", { fill: gem, grad: [gemDark, 32, 14, 32, 30], stroke: [INK, 1.5] }),
    path(star4(29, 20, 2.5, 0.8), { fill: "#ffffff" })];
}
function earring(top, bot, glowCol, metal, gem, gemDark) {
  return [...frameBg(top, bot, glowCol, "#887c90"),
    ellipse(32, 16, 6, 6, { stroke: [INK, 3.6] }), ellipse(32, 16, 6, 6, { stroke: [metal, 2.0] }),
    path("M 32 22 L 32 30", { stroke: [metal, 2.2] }),
    path("M 32 28 Q 44 38 32 54 Q 20 38 32 28 Z", { fill: gem, grad: [gemDark, 32, 28, 32, 54], stroke: [INK, 1.5] }),
    ellipse(28, 38, 2, 4, { rot: -15, fill: "#ffffffaa" })];
}
// 비급·교본·마도서: 책 표지 + 스킬 색 문장
function tome(top, bot, glowCol, cover, coverDark, sigil, kind = "book") {
  const c = [...frameBg(top, bot, glowCol, "#887c90"),
    path("M 14 14 L 46 10 L 50 48 L 18 54 Z", { fill: cover, grad: [coverDark, 20, 12, 46, 52], stroke: [INK, 1.6] }),
    path("M 18 54 L 50 48 L 50 51 L 19 57 Z", { fill: "#efe4c8", stroke: [INK, 1.2] }),
    path("M 14 14 L 18 54", { stroke: ["#00000066", 3] }),
    glow(33, 31, 11, 11, sigil + "88")];
  if (kind === "grimoire") c.push(...rune(33, 31, 10, sigil));
  else if (kind === "manual") c.push(path(star4(33, 31, 9, 3), { fill: sigil, stroke: [INK, 1.1] }));
  else c.push(path("M 26 24 L 40 38 M 40 24 L 26 38", { stroke: [sigil, 2.8] }));
  c.push(path("M 20 15 L 44 12", { stroke: ["#e8c87088", 1.4] }));
  return c;
}

const ITEMS_EXTRA = [
  ["item_505", potion("#1a263e", "#0e1422", "#4888ff48", "#8cc8ff", "#1e3c9c", "round")],
  ["item_506", potion("#183230", "#0c1918", "#58ffd040", "#7cffe0", "#18907c", "tall")],
  ["item_507", potion("#3a2410", "#1c1208", "#ffa04840", "#ffb860", "#b0501c", "round")],
  ["item_508", potion("#1e3418", "#0f1a0c", "#78f06040", "#98f07c", "#2e8c2c", "shield")],
  ["item_509", potion("#3c1418", "#1c0a0c", "#ff304850", "#ff4050", "#80101c", "tall")],
  ["item_2601", necklace("#2c2418", "#16120c", "#d8a86030", "#a8784c", "#c8935c", "#6c4422")],
  ["item_2602", necklace("#18263a", "#0c131e", "#78c8ff40", "#c8d4e4", "#b0e8ff", "#3a88c8")],
  ["item_2603", ring("#2c2420", "#161210", "#e8d8c030", "#a89880", "#f4ecd8", "#a8987c")],
  ["item_2604", ring("#3a1a10", "#1c0d08", "#ff784840", "#e0b048", "#ff6a30", "#a02010")],
  ["item_2605", earring("#183030", "#0c1818", "#78ffe040", "#c8d4e4", "#a8fff0", "#30a090")],
  ["item_2606", earring("#1c2c18", "#0e160c", "#88e05840", "#c8a858", "#98d868", "#3c7c2c")],
  ["item_3003", tome("#3a1a10", "#1c0c08", "#ff784838", "#8c2c1c", "#4a140c", "#ffa040", "grimoire")],
  ["item_3004", tome("#1e2e18", "#0e170c", "#7cff4c38", "#3c6c2c", "#1c3814", "#9cff6c", "book")],
  ["item_3005", tome("#342416", "#1a120b", "#ffc84c38", "#7c5a30", "#3e2c16", "#ffd060", "book")],
  ["item_3006", tome("#3a1818", "#1c0b0b", "#ff584838", "#8c2c2c", "#461414", "#ff8a7c", "manual")],
  ["item_3007", tome("#18302e", "#0b1817", "#68ffd438", "#2c6c64", "#143832", "#a8ffec", "book")],
  ["item_3008", tome("#2d2430", "#16121c", "#ff606038", "#5c4c60", "#2c2430", "#ffffff", "book")],
  ["item_3009", tome("#3a2c14", "#1c150a", "#ffd86848", "#a07c30", "#4c3a14", "#fff0b0", "manual")],
  ["item_3010", tome("#1e1e38", "#0e0e1c", "#e8e86838", "#3c3c6c", "#1c1c38", "#ffff88", "grimoire")],
  ["item_3011", tome("#2a1838", "#150c1c", "#c058ff38", "#5c2c7c", "#2c143c", "#d090ff", "grimoire")],
  ["item_3012", tome("#1c2440", "#0e1220", "#fff0a038", "#3c4c80", "#1c2440", "#fff4c0", "book")],
  ["item_3013", tome("#16283a", "#0b1420", "#68c8ff38", "#2c5c80", "#142c40", "#b8e8ff", "book")],
  // 934 보호 주문서 — 강화 실패에서 장비를 지킨다
  ["item_934", scrollIcon("#2c2a3a", "#15141e", "#f8f0c048", "#e8d070", "#f4f0e0")],
];

// ── .canvas 파일 생성 ─────────────────────────────────────────────────────────
function buildAtlasCanvas(name, title, entries, cols) {
  const rows = Math.ceil(entries.length / cols);
  const L = [];
  L.push("canvas 1");
  L.push("cell 64 64");
  L.push("");
  L.push(`// ${title} — tools/build_icons.mjs 가 만든다. 손으로 고치지 말고 생성기를 고친다.`);
  L.push("palette");
  L.push("    o #14101a");
  L.push("end");
  L.push("");
  // 빈 칸이 필요할 때 쓸 투명 프레임
  if (entries.length < rows * cols) {
    L.push("frame _empty");
    L.push("    vector");
    L.push("    end");
    L.push("end");
    L.push("");
  }
  for (const [id, cmds] of entries) {
    L.push(`frame ${id}`);
    L.push("    vector");
    L.push(...cmds);
    L.push("    end");
    L.push("end");
    L.push("");
  }
  L.push("sheet");
  L.push(`    directions ${rows}`);
  L.push("    tinted false");
  L.push("    pixels_per_meter 64");
  L.push("    clip Idle 1000 loop");
  for (let r = 0; r < rows; r++) {
    const rowIds = [];
    for (let c = 0; c < cols; c++) {
      const idx = r * cols + c;
      rowIds.push(idx < entries.length ? entries[idx][0] : "_empty");
    }
    L.push(`        row ${rowIds.join(" ")}`);
  }
  L.push("    end");
  L.push("end");
  L.push("");
  L.push("output");
  L.push(`    image ../../../WorldEditor/projects/demo/assets/icons/${name}.png`);
  L.push(`    sheet ../../../WorldEditor/projects/demo/assets/icons/${name}.sheet.ron`);
  L.push("end");
  L.push("");
  return L.join("\n");
}

const outDir = join(ROOT, "sprites", "icons");
mkdirSync(outDir, { recursive: true });
mkdirSync(join(ROOT, "..", "WorldEditor", "projects", "demo", "assets", "icons"), { recursive: true });

const atlases = [
  ["skills", "스킬 아이콘 아틀라스 (4×4, 64×64)", SKILLS, 4],
  ["traits", "특성 아이콘 아틀라스 (4×1, 64×64)", TRAITS, 4],
  ["items", "아이템 아이콘 아틀라스 (6×6, 64×64)", ITEMS, 6],
  ["items_craft", "제작·재료·장비 아이콘 아틀라스 (6×3, 64×64)", ITEMS_CRAFT, 6],
  ["skills_extra", "추가 스킬 아이콘 아틀라스 (6×3, 64×64 — 스킬 17~34)", SKILLS_EXTRA, 6],
  ["items_extra", "추가 아이템 아이콘 아틀라스 (6×4, 64×64 — 상급 물약·장신구·비급)", ITEMS_EXTRA, 6],
];

for (const [name, title, entries, cols] of atlases) {
  const pathOut = join(outDir, `${name}.canvas`);
  writeFileSync(pathOut, buildAtlasCanvas(name, title, entries, cols));
  console.log(`wrote ${pathOut} (${entries.length} icons, ${cols}x${Math.ceil(entries.length / cols)})`);
}
