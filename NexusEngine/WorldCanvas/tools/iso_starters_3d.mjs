// 스타팅 종족 3종(인간 남성·트롤·용인)을 3D 모델 원본으로 옮긴다 — 커스터마이징 파츠와 장비까지.
//
//     node tools/iso_starters_3d.mjs                  # 3종 전부
//     node tools/iso_starters_3d.mjs troll            # 지정한 종족만
//     worldcanvas model models/starters/*/*.model.ron models/starter_*.model.ron   # → .glb
//
// 내보내는 것 (종족마다):
//   models/starter_<종족>.model.ron          기본 차림 한 덩어리 (NPC 용) — 뼈·대기·걷기·공격
//   models/starters/<종족>/body.model.ron    맨몸 (피부색을 곱한다 — 피부 재질이 흰색) + 애니메이션
//   models/starters/<종족>/<파츠>.model.ron   표정(face_*)·머리(hair_* — 용인은 뿔)·상의(top_*)·하의(bottom_*)·종족 특징(feature)
//                                              장비(weapon_*·hat·armor_*) — **모두 같은 뼈대**라 몸의 관절 묶음을 같이 쓴다
//   models/starters/<종족>/catalog.ron       종이 인형과 같은 형식의 템플릿 카탈로그 (파츠 분류·색 묶음·장비 자리)
//   models/starters/catalog.ron              공용 카탈로그 (템플릿 목록·색 묶음)
//
// 체형과 자세는 `tools/iso_starters.py`(8방향 스프라이트 생성기)와 **같은 값**이다 — 그쪽을 고치면 여기도 고친다.
// 쉬는 자세(대기 첫 장면)로 메쉬를 만들고, 프레임마다 **관절 위치에서 뼈의 회전·이동을 계산**해 애니메이션 키로 낸다.
//
// 좌표: 스프라이트 모형 공간(1 = 1픽셀 ÷ 1.25, Z-up, 정면 +X, 왼쪽 +Y, 원점 발밑, 32px/m)
//       → 모델 원본(미터, Y-up, 정면 +Z, 왼쪽 +X):  (x, y, z) → (y, z, x) × 1.25/32.

import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const S = 1.25 / 32;
const OUTLINE = "#120c14";

// ── 벡터·사원수 ────────────────────────────────────────────────────────────────
const add = (a, b) => [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
const sub = (a, b) => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const mul = (a, k) => [a[0] * k, a[1] * k, a[2] * k];
const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const len = (a) => Math.hypot(a[0], a[1], a[2]);
const norm = (a) => mul(a, 1 / (len(a) || 1));
const lerp3 = (a, b, t) => add(a, mul(sub(b, a), t));

const QI = [0, 0, 0, 1];
const qmul = (a, b) => [
  a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
  a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
  a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
  a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
];
const qinv = (q) => [-q[0], -q[1], -q[2], q[3]];
const qrot = (q, v) => {
  const p = qmul(qmul(q, [v[0], v[1], v[2], 0]), qinv(q));
  return [p[0], p[1], p[2]];
};
const qaxis = (axis, deg) => {
  const h = (deg * Math.PI) / 360;
  const s = Math.sin(h);
  return [axis[0] * s, axis[1] * s, axis[2] * s, Math.cos(h)];
};
// a 방향을 b 방향으로 돌리는 가장 짧은 회전
function qarc(a, b) {
  a = norm(a);
  b = norm(b);
  const d = dot(a, b);
  if (d < -0.9999) {
    const ax = norm(Math.abs(a[0]) < 0.9 ? cross(a, [1, 0, 0]) : cross(a, [0, 1, 0]));
    return [ax[0], ax[1], ax[2], 0];
  }
  const c = cross(a, b);
  const q = [c[0], c[1], c[2], 1 + d];
  const n = Math.hypot(...q);
  return q.map((x) => x / n);
}
// R = Rx(a)·Ry(b)·Rz(c) (glam EulerRot::XYZ) 의 (a, b, c) 도
function qeuler(q) {
  const [x, y, z, w] = q;
  const m00 = 1 - 2 * (y * y + z * z);
  const m01 = 2 * (x * y - z * w);
  const m02 = 2 * (x * z + y * w);
  const m12 = 2 * (y * z - x * w);
  const m22 = 1 - 2 * (x * x + y * y);
  const b = Math.asin(Math.max(-1, Math.min(1, m02)));
  const a = Math.atan2(-m12, m22);
  const c = Math.atan2(-m01, m00);
  return [a, b, c].map((r) => (r * 180) / Math.PI);
}

function rotZ(pt, deg, pivot = [0, 0, 0]) {
  if (!deg) return pt;
  const r = (deg * Math.PI) / 180;
  const c = Math.cos(r);
  const s = Math.sin(r);
  const dx = pt[0] - pivot[0];
  const dy = pt[1] - pivot[1];
  return [pivot[0] + dx * c - dy * s, pivot[1] + dx * s + dy * c, pt[2]];
}

// 모형 공간 → 모델 원본 공간 (m, Y-up, 정면 +Z)
const M = (p) => [p[1] * S, p[2] * S, p[0] * S];
const Y_UP = [0, 1, 0];

// ── 도형 ──────────────────────────────────────────────────────────────────────
function cap(mat, a, b, r0, r1, bone, smooth = false) {
  return { kind: "sweep", mat, path: [M(a), M(b)], radius: [r0 * S, r1 * S], bone, smooth };
}
const cone = cap;
function rib(mat, p0, p1, p2, r0, r1, bone, smooth = false, blend = []) {
  const pts = [];
  const rs = [];
  for (let i = 0; i < 5; i++) {
    const t = i / 4;
    const u = 1 - t;
    pts.push(M(add(add(mul(p0, u * u), mul(p1, 2 * u * t)), mul(p2, t * t))));
    rs.push((r0 + (r1 - r0) * t) * S);
  }
  return { kind: "sweep", mat, path: pts, radius: rs, bone, smooth, blend };
}
function ell(mat, c, r, bone) {
  return { kind: "ell", mat, at: M(c), scale: [r[1] * S, r[2] * S, r[0] * S], bone };
}
function sph(mat, c, r, bone) {
  return { kind: "ell", mat, at: M(c), scale: [r * S, r * S, r * S], bone };
}

// 파츠별 도형 모음
function Pieces() {
  const map = {};
  const put = (name, ...prims) => {
    (map[name] ??= []).push(...prims);
  };
  return { map, put };
}

// 오른손에 든 무기 — 팔뚝 방향에서 앞으로 기울여 쥔다 (팔을 휘두르면 따라 돈다)
function weapons(P, el, hd, grip) {
  const u = norm(sub(hd, el));
  const fwd = norm(add(u, [1.5, 0, 0]));
  const base = add(hd, mul(fwd, grip * 0.75));
  const sword = (name, length) => {
    P.put(name,
      cap("grip", sub(hd, mul(fwd, grip * 0.9)), base, 0.75, 0.75, "hand_r"),
      cap("gold", add(base, [0, 2.6, 0]), add(base, [0, -2.6, 0]), 0.7, 0.7, "hand_r"),
      cap("steel", base, add(base, mul(fwd, length)), 1.05, 0.35, "hand_r"),
      sph("gold", sub(hd, mul(fwd, grip * 1.05)), 0.95, "hand_r"),
    );
  };
  sword("weapon_sword", 18);
  sword("weapon_shortsword", 12);
  P.put("weapon_staff",
    cap("wood", add(hd, [0.4, 0, -10]), add(hd, [1.4, 0, 22]), 0.85, 0.75, "hand_r"),
    sph("gem", add(hd, [1.5, 0, 24.0]), 1.8, "hand_r"),
    cap("gold", add(hd, [1.4, 0, 21.4]), add(hd, [1.45, 0, 22.6]), 1.2, 1.2, "hand_r"),
  );
  // 1203: 나무 망치 — 긴 나무 자루 + 굵은 가로 망치 머리 + 철띠
  const mHead = add(base, mul(fwd, 13.5));
  P.put("weapon_mallet",
    cap("wood", sub(hd, mul(fwd, grip * 0.9)), mHead, 0.85, 0.85, "hand_r"),
    cap("mallet_wood", add(mHead, [0, -4.4, 0]), add(mHead, [0, 4.4, 0]), 2.8, 2.8, "hand_r"),
    cap("steel_dark", add(mHead, [0, -3.2, 0]), add(mHead, [0, -2.2, 0]), 2.95, 2.95, "hand_r"),
    cap("steel_dark", add(mHead, [0, 2.2, 0]), add(mHead, [0, 3.2, 0]), 2.95, 2.95, "hand_r"),
  );
  // 1204: 지팡이칼 — 흑단 지팡이 손잡이 + 황금 고리 + 날렵한 세검 날
  P.put("weapon_cane",
    cap("cane", sub(hd, mul(fwd, grip * 1.1)), base, 0.65, 0.65, "hand_r"),
    sph("gold", sub(hd, mul(fwd, grip * 1.25)), 1.05, "hand_r"),
    cap("gold", base, add(base, mul(fwd, 1.4)), 0.95, 0.95, "hand_r"),
    cap("steel", add(base, mul(fwd, 1.4)), add(base, mul(fwd, 17.5)), 0.65, 0.2, "hand_r"),
  );
  // 1205: 사냥꾼 활 — 휘어진 나무 활대 + 가죽 손잡이 + 흰 활시위
  const bUp = add(hd, [0.5, 0, 14.5]);
  const bDn = add(hd, [0.5, 0, -13.5]);
  const bMidUp = add(hd, [5.8, 0, 7.5]);
  const bMidDn = add(hd, [5.8, 0, -6.8]);
  const bGrip = add(hd, [6.2, 0, 0.3]);
  P.put("weapon_bow",
    { kind: "sweep", mat: "wood", path: [M(bDn), M(bMidDn), M(bGrip), M(bMidUp), M(bUp)], radius: [0.42*S, 0.72*S, 0.88*S, 0.72*S, 0.42*S], bone: "hand_r", smooth: true },
    cap("grip", add(hd, [6.2, 0, -2.0]), add(hd, [6.2, 0, 2.6]), 1.0, 1.0, "hand_r"),
    cap("bowstring", bDn, bUp, 0.22, 0.22, "hand_r"),
  );
  // 1206: 서리 지팡이 — 가문비 대 + 은색 링 + 얼음 결정 구체 + 상단 결정 조각
  P.put("weapon_frost_staff",
    cap("frost_wood", add(hd, [0.4, 0, -10.5]), add(hd, [1.4, 0, 22.0]), 0.85, 0.78, "hand_r"),
    cap("steel", add(hd, [1.3, 0, 20.5]), add(hd, [1.4, 0, 22.2]), 1.28, 1.28, "hand_r"),
    sph("frost_gem", add(hd, [1.5, 0, 24.4]), 2.1, "hand_r"),
    cap("frost_gem", add(hd, [1.5, 0, 25.8]), add(hd, [1.6, 0, 28.6]), 1.0, 0.25, "hand_r"),
    cap("steel", add(hd, [1.5, -1.9, 22.2]), add(hd, [1.5, -1.6, 25.2]), 0.38, 0.25, "hand_r"),
    cap("steel", add(hd, [1.5, 1.9, 22.2]), add(hd, [1.5, 1.6, 25.2]), 0.38, 0.25, "hand_r"),
  );
  // 1207: 철 도끼 — 긴 나무 자루 + 철 띠 + 초승달 도끼날 + 뒷스파이크
  const aHead = add(base, mul(fwd, 14.0));
  P.put("weapon_axe",
    cap("wood", sub(hd, mul(fwd, grip * 0.95)), add(aHead, mul(fwd, 1.8)), 0.88, 0.82, "hand_r"),
    cap("steel_dark", sub(aHead, mul(fwd, 1.2)), add(aHead, mul(fwd, 1.8)), 1.25, 1.2, "hand_r"),
    cap("steel", add(aHead, [0, 0, -0.5]), add(aHead, [0, 0, -5.2]), 1.6, 0.45, "hand_r"),
    cap("steel", add(aHead, [2.0, 0, -1.0]), add(aHead, [2.4, 0, -4.6]), 1.1, 0.35, "hand_r"),
    cap("steel", add(aHead, [-2.0, 0, -1.0]), add(aHead, [-2.4, 0, -4.6]), 1.1, 0.35, "hand_r"),
    cap("steel_dark", add(aHead, [0, 0, 1.0]), add(aHead, [0, 0, 3.6]), 0.75, 0.2, "hand_r"),
  );
}

// 공용 하의·신발·장갑 생성 도우미 (종족별 관절·반지름에 맞춰 자동 정합)
function legEquip(P, s, hip, knee, ankle, foot, { rThigh, rKnee, rAnkle, footR, lift, fx, y }) {
  P.put("legs_trousers",
    cap("trousers", hip, knee, rThigh + 0.35, rKnee + 0.3, `thigh_${s}`, true),
    cap("trousers", knee, ankle, rKnee + 0.3, rAnkle + 0.3, `shin_${s}`, true),
  );
  P.put("legs_travel",
    cap("travel_pants", hip, knee, rThigh + 0.35, rKnee + 0.3, `thigh_${s}`, true),
    cap("travel_pants", knee, ankle, rKnee + 0.3, rAnkle + 0.3, `shin_${s}`, true),
    sph("leather", add(knee, [0.9, 0, 0]), rKnee + 0.45, `shin_${s}`),
  );
  P.put("legs_rags",
    cap("rags", hip, lerp3(hip, knee, 0.78), rThigh + 0.4, rKnee + 0.35, `thigh_${s}`, true),
  );
  P.put("legs_plate",
    cap("steel", hip, knee, rThigh + 0.5, rKnee + 0.45, `thigh_${s}`, true),
    sph("steel", add(knee, [0.9, 0, 0]), rKnee + 0.65, `shin_${s}`),
    cap("steel_dark", knee, ankle, rKnee + 0.45, rAnkle + 0.45, `shin_${s}`, true),
  );
  // 신발 5종
  P.put("shoes_boots",
    cap("leather", lerp3(knee, ankle, 0.32), ankle, rAnkle + 0.6, rAnkle + 0.45, `shin_${s}`, true),
    ell("leather", foot, [footR[0] + 0.45, footR[1] + 0.3, footR[2] + 0.35], `foot_${s}`),
  );
  P.put("shoes_leather",
    cap("leather", lerp3(knee, ankle, 0.78), ankle, rAnkle + 0.35, rAnkle + 0.35, `shin_${s}`, true),
    ell("leather", foot, [footR[0] + 0.35, footR[1] + 0.25, footR[2] + 0.25], `foot_${s}`),
  );
  P.put("shoes_sandals",
    ell("leather", [foot[0], foot[1], foot[2] - footR[2] * 0.55], [footR[0] + 0.4, footR[1] + 0.3, 0.75], `foot_${s}`),
    cap("leather", [fx + 1.0, y - footR[1] * 0.85, foot[2] + 0.4], [fx + 1.0, y + footR[1] * 0.85, foot[2] + 0.4], 0.55, 0.55, `foot_${s}`),
    cap("leather", lerp3(knee, ankle, 0.75), ankle, rAnkle + 0.28, rAnkle + 0.28, `shin_${s}`, true),
  );
  P.put("shoes_sabatons",
    cap("steel", lerp3(knee, ankle, 0.42), ankle, rAnkle + 0.65, rAnkle + 0.55, `shin_${s}`, true),
    ell("steel", foot, [footR[0] + 0.55, footR[1] + 0.4, footR[2] + 0.45], `foot_${s}`),
  );
  P.put("shoes_wraps",
    cap("wrap_cloth", lerp3(knee, ankle, 0.52), ankle, rAnkle + 0.38, rAnkle + 0.35, `shin_${s}`, true),
    ell("wrap_cloth", foot, [footR[0] + 0.25, footR[1] + 0.2, footR[2] + 0.2], `foot_${s}`),
  );
}

function handEquip(P, s, el, hd, rFore, rHand) {
  const cuff = lerp3(el, hd, 0.62);
  P.put("gloves_white",
    cap("glove_white", cuff, hd, rFore + 0.35, rFore + 0.3, `forearm_${s}`, true),
    sph("glove_white", hd, rHand + 0.3, `hand_${s}`),
  );
  P.put("gloves_leather",
    cap("leather", lerp3(el, hd, 0.52), hd, rFore + 0.42, rFore + 0.35, `forearm_${s}`, true),
    sph("leather", hd, rHand + 0.35, `hand_${s}`),
  );
  P.put("gloves_gauntlet",
    cap("steel", lerp3(el, hd, 0.38), hd, rFore + 0.6, rFore + 0.5, `forearm_${s}`, true),
    sph("steel", hd, rHand + 0.5, `hand_${s}`),
    sph("gold", lerp3(el, hd, 0.85), rFore + 0.45, `forearm_${s}`),
  );
}

// ══════════════════════════════════════════════════════════════════════════════
// 1. 인간 남성
// ══════════════════════════════════════════════════════════════════════════════
function humanPose(o = {}) {
  const { bob = 0, lx = 0.6, rx = -0.6, ll = 0, rl = 0, lean = 0, twist = 0, head_turn = 0 } = o;
  const b = bob;
  const P = Pieces();
  const J = {};
  const ub = (pt) => rotZ([pt[0] + lean, pt[1], pt[2] + b], twist, [lean, 0, 16.5 + b]);
  J.hips = [lean * 0.2, 0, 15.6 + b];
  J.spine = [lean, 0, 16.5 + b];
  J.twist = twist;
  for (const [side, fx, lift, s] of [[1, lx, ll, "l"], [-1, rx, rl, "r"]]) {
    const y = side * 3.6;
    const hip = [lean * 0.2, y, 15.6 + b];
    const knee = [fx * 0.55 + 0.6, y, 9.0 + lift * 0.7];
    const ankle = [fx, y, 3.2 + lift];
    J[`thigh_${s}`] = hip;
    J[`shin_${s}`] = knee;
    J[`foot_${s}`] = ankle;
    P.put("body",
      cap("skin", hip, knee, 2.7, 2.35, `thigh_${s}`, true),
      cap("skin", knee, ankle, 2.35, 2.1, `shin_${s}`, true),
      ell("skin", [fx + 1.6, y, 2.0 + lift], [4.0, 2.4, 1.9], `foot_${s}`),
    );
    P.put("bottom_pants",
      cap("pants", hip, knee, 3.0, 2.55, `thigh_${s}`, true),
      cap("leather", [fx * 0.82 + 0.2, y, 8.2 + lift * 0.8], ankle, 2.75, 2.45, `shin_${s}`, true),
      ell("leather", [fx + 1.8, y, 2.1 + lift], [4.4, 2.65, 2.2], `foot_${s}`),
    );
    P.put("bottom_shorts",
      cap("pants", hip, lerp3(hip, knee, 0.5), 3.1, 2.85, `thigh_${s}`, true),
      ell("leather", [fx + 1.8, y, 0.8 + lift], [4.5, 2.7, 0.8], `foot_${s}`),
      cap("leather", [fx + 1.2, y - 2.0, 2.2 + lift], [fx + 1.2, y + 2.0, 2.2 + lift], 0.55, 0.55, `foot_${s}`),
    );
    legEquip(P, s, hip, knee, ankle, [fx + 1.6, y, 2.0 + lift], {
      rThigh: 2.7, rKnee: 2.35, rAnkle: 2.1, footR: [4.0, 2.4, 1.9], lift, fx, y,
    });
  }
  P.put("legs_trousers", ell("leather", ub([0, 0, 16.4]), [6.8, 7.2, 1.4], "hips"));
  P.put("legs_travel", ell("leather", ub([0, 0, 16.4]), [6.9, 7.3, 1.5], "hips"), sph("brass", ub([6.9, 0, 16.4]), 1.2, "hips"));
  P.put("legs_rags", ell("wrap_cloth", ub([0, 0, 16.2]), [6.6, 7.0, 1.2], "hips"));
  P.put("legs_plate", ell("steel_dark", ub([0, 0, 16.2]), [7.2, 7.6, 1.8], "hips"));
  const pelvis = ub([0, 0, 15.6]);
  const chest = ub([0.5, 0, 28.8]);
  P.put("body",
    ell("skin", ub([0, 0, 15.8]), [5.6, 6.6, 3.4], "hips"),
    cap("skin", pelvis, chest, 5.9, 7.2, "spine"),
    ell("skin", ub([0.6, 0, 27.6]), [5.2, 7.8, 4.2], "spine"),
    ell("skin", ub([0.3, 6.6, 28.4]), [4.0, 3.6, 3.2], "spine"),
    ell("skin", ub([0.3, -6.6, 28.4]), [4.0, 3.6, 3.2], "spine"),
    cap("skin", ub([0.5, 0, 30.8]), ub([0.6, 0, 34.4]), 3.3, 3.0, "spine"),
  );
  const tunic = (mat) => [
    cap(mat, pelvis, chest, 6.2, 7.6, "spine"),
    ell(mat, ub([0.8, 0, 27.6]), [5.6, 8.2, 4.6], "spine"),
    ell(mat, ub([0.3, 6.8, 28.6]), [4.4, 3.9, 3.5], "spine"),
    ell(mat, ub([0.3, -6.8, 28.6]), [4.4, 3.9, 3.5], "spine"),
    ell("linen", ub([0.7, 0, 30.8]), [5.6, 6.0, 1.8], "spine"),
  ];
  P.put("top_tunic",
    ...tunic("tunic"),
    cone("tunic", ub([0, 0, 13.8]), ub([0, 0, 17.4]), 6.7, 6.4, "hips"),
    ell("leather", ub([0, 0, 17.6]), [7.2, 7.2, 1.55], "hips"),
    sph("brass", ub([7.2, 0, 17.6]), 1.35, "hips"),
    cap("linen", ub([2.8, 0, 31.0]), ub([5.6, 0, 28.8]), 2.7, 1.4, "spine"),
  );
  P.put("top_vest",
    cap("vest", pelvis, chest, 6.3, 7.7, "spine"),
    ell("vest", ub([0.8, 0, 27.6]), [5.7, 8.3, 4.6], "spine"),
    ell("leather", ub([0, 0, 17.6]), [7.2, 7.2, 1.55], "hips"),
    sph("brass", ub([7.2, 0, 17.6]), 1.35, "hips"),
    cap("linen", ub([6.0, 1.4, 29.4]), ub([6.6, 0.4, 22.0]), 0.6, 0.6, "spine"),
    cap("linen", ub([6.0, -1.4, 29.4]), ub([6.6, -0.4, 22.0]), 0.6, 0.6, "spine"),
  );
  const robe = (piece) => {
    P.put(piece,
      ...tunic("robe"),
      cone("robe", ub([0, 0, 5.0]), ub([0, 0, 16.2]), 8.8, 6.8, "hips"),
      ell("sash", ub([0, 0, 17.6]), [7.5, 7.5, 1.7], "hips"),
      cap("sash", ub([6.8, 2.0, 17.2]), ub([7.4, 2.6, 11.2]), 0.9, 0.7, "hips"),
    );
  };
  robe("top_robe");
  robe("armor_robe");
  P.put("armor_plate",
    cap("steel", pelvis, chest, 6.6, 8.0, "spine"),
    ell("steel", ub([1.2, 0, 26.8]), [6.2, 8.6, 5.0], "spine"),
    ell("gold", ub([7.0, 0, 26.0]), [0.8, 2.0, 2.0], "spine"),
    cone("steel_dark", ub([0, 0, 12.0]), ub([0, 0, 17.4]), 7.4, 6.8, "hips"),
    ell("leather", ub([0, 0, 17.6]), [7.4, 7.4, 1.6], "hips"),
  );
  P.put("armor_coat",
    ...tunic("coat"),
    cone("coat", ub([0, 0, 9.4]), ub([0, 0, 17.4]), 8.2, 6.8, "hips"),
    ell("coat_trim", ub([0.6, 0, 31.2]), [5.8, 6.2, 1.6], "spine"),
    cap("coat_trim", ub([5.6, 2.0, 29.8]), ub([6.4, 0.8, 19.2]), 0.65, 0.65, "spine"),
    cap("coat_trim", ub([5.6, -2.0, 29.8]), ub([6.4, -0.8, 19.2]), 0.65, 0.65, "spine"),
  );
  P.put("armor_rags",
    cap("rags", pelvis, chest, 6.3, 7.6, "spine"),
    cone("rags", ub([0, 0, 13.6]), ub([0, 0, 17.4]), 7.2, 6.5, "hips"),
    ell("wrap_cloth", ub([0, 0, 17.4]), [7.1, 7.1, 1.2], "hips"),
  );
  P.put("armor_traveler",
    ...tunic("travel"),
    cone("travel", ub([0, 0, 10.6]), ub([0, 0, 17.4]), 8.0, 6.7, "hips"),
    ell("travel", ub([0.4, 0, 29.4]), [7.6, 9.6, 3.0], "spine"),
    ell("leather", ub([0, 0, 17.6]), [7.4, 7.4, 1.6], "hips"),
    sph("brass", ub([7.4, 0, 17.6]), 1.35, "hips"),
  );
  J.head = ub([0.6, 0, 34.4]);
  for (const [side, fx, hand, elbow, s] of [
    [1, -lx * 0.78, o.l_hand, o.l_elbow, "l"],
    [-1, -rx * 0.78, o.r_hand, o.r_elbow, "r"],
  ]) {
    const sh = ub([0.3, side * 9.0, 28.4]);
    const hd = hand ? ub(hand) : ub([fx + 1.2, side * 9.6, 17.2]);
    let el;
    if (elbow) el = ub(elbow);
    else {
      el = lerp3(sh, hd, 0.46);
      el = [el[0] - 0.9, el[1] + side * 0.6, el[2] + 0.5];
    }
    const cuff = lerp3(sh, el, 0.8);
    J[`upperarm_${s}`] = sh;
    J[`forearm_${s}`] = el;
    J[`hand_${s}`] = hd;
    P.put("body",
      cap("skin", sh, el, 2.55, 2.3, `upperarm_${s}`, true),
      cap("skin", el, hd, 2.25, 2.0, `forearm_${s}`, true),
      sph("skin", hd, 2.45, `hand_${s}`),
    );
    P.put("top_tunic", cap("tunic", sh, cuff, 3.0, 2.55, `upperarm_${s}`, true), sph("linen", cuff, 2.6, `upperarm_${s}`));
    for (const piece of ["top_robe", "armor_robe"]) {
      P.put(piece,
        cap("robe", sh, el, 3.2, 3.0, `upperarm_${s}`, true),
        cap("robe", el, lerp3(el, hd, 0.55), 3.1, 3.5, `forearm_${s}`, true),
      );
    }
    P.put("armor_plate",
      ell("steel", lerp3(sh, el, 0.08), [4.8, 4.6, 3.6], `upperarm_${s}`),
      cap("steel", lerp3(el, hd, 0.35), hd, 2.7, 2.6, `forearm_${s}`, true),
    );
    P.put("armor_coat",
      cap("coat", sh, el, 3.1, 2.8, `upperarm_${s}`, true),
      cap("coat", el, lerp3(el, hd, 0.72), 2.8, 2.7, `forearm_${s}`, true),
      sph("coat_trim", lerp3(el, hd, 0.75), 2.8, `forearm_${s}`),
    );
    P.put("armor_traveler",
      cap("travel", sh, el, 3.1, 2.8, `upperarm_${s}`, true),
      cap("travel", el, lerp3(el, hd, 0.65), 2.8, 2.6, `forearm_${s}`, true),
    );
    handEquip(P, s, el, hd, 2.25, 2.45);
    if (s === "r") weapons(P, el, hd, 2.6);
  }
  const hc = ub([0.8, 0, 41.2]);
  const hyaw = twist + head_turn;
  J.headYaw = hyaw;
  const hp = (dx, dy, dz) => add(hc, rotZ([dx, dy, dz], hyaw));
  const H = "head";
  P.put("body",
    ell("skin", hc, [8.4, 8.1, 8.6], H),
    ell("skin", hp(2.0, 0, -4.6), [5.0, 5.2, 3.2], H),
    ell("skin", hp(-0.2, 8.1, -0.6), [1.6, 1.4, 2.3], H),
    ell("skin", hp(-0.2, -8.1, -0.6), [1.6, 1.4, 2.3], H),
    sph("skin", hp(8.1, 0, -1.6), 0.95, H),
  );
  // 표정 — 눈·눈썹·입
  const eyes = (r, dz = -0.5) => [-2.8, 2.8].map((y) => ell("eye", hp(7.4, y, dz), r, H));
  const brows = (inner, outer) => [1, -1].map((sd) => cap("brow", hp(7.4, sd * 1.5, inner), hp(6.6, sd * 4.1, outer), 0.7, 0.52, H));
  P.put("face_calm", ...eyes([0.7, 1.15, 1.75]), ...brows(1.9, 2.1),
    cap("mouth", hp(8.0, -1.3, -3.9), hp(8.0, 1.3, -3.9), 0.42, 0.42, H));
  P.put("face_smile",
    ...[1, -1].map((sd) => rib("eye", hp(7.6, sd * 1.8, -0.8), hp(8.1, sd * 2.8, 0.5), hp(7.6, sd * 3.8, -0.8), 0.48, 0.48, H)),
    ...brows(2.4, 2.6),
    rib("mouth", hp(7.7, -1.9, -3.4), hp(8.4, 0, -4.6), hp(7.7, 1.9, -3.4), 0.5, 0.5, H));
  P.put("face_fierce", ...eyes([0.7, 1.2, 1.05], -0.6), ...brows(1.0, 2.6),
    rib("mouth", hp(7.7, -1.6, -4.3), hp(8.3, 0, -3.5), hp(7.7, 1.6, -4.3), 0.45, 0.45, H));
  // 머리 모양 (흰 재질 — 머리색을 곱한다)
  P.put("hair_short",
    ell("hair", hp(-1.3, 0, 2.5), [8.9, 8.9, 8.0], H),
    ell("hair", hp(-3.2, 0, -1.3), [7.1, 8.3, 6.2], H),
    ell("hair", hp(4.5, 0, 5.5), [4.4, 7.5, 2.8], H),
    rib("hair", hp(6.0, -3.0, 6.8), hp(7.8, -1.2, 4.8), hp(8.1, 0.5, 2.6), 1.9, 0.75, H),
    rib("hair", hp(5.6, 2.6, 6.6), hp(7.2, 4.2, 4.6), hp(7.2, 5.4, 2.4), 1.8, 0.75, H),
    cap("hair", hp(2.4, 7.6, 3.6), hp(1.9, 7.8, -0.8), 1.95, 1.05, H),
    cap("hair", hp(2.4, -7.6, 3.6), hp(1.9, -7.8, -0.8), 1.95, 1.05, H),
    rib("hair", hp(0.9, 1.0, 9.2), hp(-1.4, 2.1, 11.0), hp(-4.1, 2.4, 10.0), 1.95, 0.65, H),
    rib("hair", hp(-1.6, -1.6, 9.0), hp(-4.0, -2.3, 10.4), hp(-6.4, -2.1, 8.2), 1.8, 0.65, H),
  );
  P.put("hair_long",
    ell("hair", hp(-1.3, 0, 2.6), [8.9, 8.9, 8.1], H),
    ell("hair", hp(4.6, 0, 5.4), [4.3, 7.6, 2.9], H),
    ell("hair", hp(-4.2, 0, -4.4), [5.4, 8.8, 9.6], H),
    ...[1, -1].map((sd) => rib("hair", hp(2.8, sd * 7.8, 2.4), hp(3.4, sd * 8.6, -4.0), hp(2.2, sd * 7.4, -10.4), 2.0, 1.1, H)),
  );
  P.put("hair_buzz", ell("hair", hp(-0.7, 0, 1.6), [8.75, 8.55, 7.9], H));
  P.put("hat",
    ell("hat", hp(-0.4, 0, 6.0), [12.0, 12.0, 1.3], H),
    cap("hat", hp(-0.4, 0, 6.2), hp(-1.4, 0, 13.6), 7.4, 5.2, H),
    ell("band", hp(-0.4, 0, 7.6), [7.6, 7.6, 1.2], H),
  );
  return { P, J };
}

const HUMAN = {
  name: "인간 남성",
  title: "인간 남성 (스타팅)",
  materials: {
    skin: "#ffffff", hair: "#ffffff", brow: "#4a2c1a", eye: "#281c36", mouth: "#8a4a3c",
    tunic: "#5c7ea0", vest: "#5e7a44", robe: "#8a7aa4", sash: "#c8a048", linen: "#ddd2bc",
    pants: "#524a48", leather: "#7c4e30", brass: "#d4a448",
    steel: "#b8c4d4", steel_dark: "#6a7688", gold: "#e8b84a", grip: "#4a2c1c", wood: "#8a5a34", gem: "#5ab8f0",
    hat: "#6a4a7a", band: "#d4a448",
    coat: "#7e2a3c", coat_trim: "#e2b854", rags: "#82725a", travel: "#5e7048",
    trousers: "#524a48", travel_pants: "#7c6c4e", glove_white: "#ece8de", wrap_cloth: "#c8bca6",
    cane: "#362c3a", mallet_wood: "#9e6c3c", frost_wood: "#4f6278", frost_gem: "#7ce8ff", bowstring: "#ece6d8",
  },
  // 흰 재질에 곱할 색 — 한 덩어리(NPC) 모델에서는 이 색으로 칠한다
  tones: { skin: "#efc29e", hair: "#7e4e30" },
  dye: { skin: ["skin"], hair: ["hair"], top: ["tunic", "vest", "robe"], bottom: ["pants"] },
  palettes: {
    hair: [["밤색", "#7e4e30"], ["검정", "#2a2228"], ["금발", "#d8b060"], ["적갈색", "#9a4a2c"], ["잿빛", "#9a9aa4"]],
  },
  skinPalette: [["밝은 피부", "#f6d6bc"], ["보통 피부", "#efc29e"], ["그을린 피부", "#c89068"], ["짙은 피부", "#8a5a3c"]],
  parts: [
    ["face_calm", "담담한 얼굴", "face", "eye", false, null],
    ["face_smile", "웃는 얼굴", "face", "eye", false, null],
    ["face_fierce", "날 선 얼굴", "face", "eye", false, null],
    ["hair_short", "짧은 머리", "hair", "hair", true, "Head"],
    ["hair_long", "긴 머리", "hair", "hair", true, "Head"],
    ["hair_buzz", "짧게 깎은 머리", "hair", "hair", true, "Head"],
    ["top_tunic", "튜닉", "top", "cloth", true, "Body"],
    ["top_vest", "조끼", "top", "cloth", true, "Body"],
    ["top_robe", "로브", "top", "cloth", true, "Body"],
    ["bottom_pants", "바지와 장화", "bottom", "cloth", true, "Legs"],
    ["bottom_shorts", "반바지와 샌들", "bottom", "cloth", true, "Legs"],
  ],
  defaults: ["face_smile", "hair_short", "top_tunic", "bottom_pants"],
  pose: humanPose,
  clips: [
    ["idle", 250, true, [{}, { bob: 0.5, lean: 0.2 }, { bob: 0.8, lean: 0.3 }, { bob: 0.4, lean: 0.1 }]],
    ["walk", 145, true, [
      { lx: 5.2, rx: -5.2, lean: 0.9, twist: -6.5 },
      { bob: 1.1, lx: 0.6, rx: 0.6, rl: 2.7, lean: 1.1 },
      { lx: -5.2, rx: 5.2, lean: 0.9, twist: 6.5 },
      { bob: 1.1, lx: 0.6, rx: 0.6, ll: 2.7, lean: 1.1 },
    ]],
    ["attack", 105, false, [
      { bob: -0.6, lx: 3.2, rx: -3.4, lean: -1.5, twist: -24, head_turn: 18,
        l_elbow: [3.4, 9.4, 23.0], l_hand: [8.6, 6.6, 25.5], r_elbow: [-6.2, -10.6, 22.4], r_hand: [-3.4, -9.8, 22.0] },
      { bob: -0.8, lx: 5.4, rx: -4.4, lean: 3.8, twist: 28, head_turn: -22,
        l_elbow: [-3.0, 10.0, 22.0], l_hand: [2.6, 8.6, 23.2], r_elbow: [6.4, -8.2, 26.2], r_hand: [18.2, -3.0, 26.8] },
      { bob: -0.4, lx: 4.8, rx: -3.8, lean: 2.4, twist: 20, head_turn: -16,
        l_elbow: [-1.6, 9.8, 21.2], l_hand: [3.6, 8.8, 21.8], r_elbow: [5.4, -7.8, 24.4], r_hand: [14.4, -1.8, 23.2] },
      { lx: 2.0, rx: -1.6, lean: 0.8, twist: 6, head_turn: -4, l_hand: [2.6, 9.4, 19.2], r_hand: [5.4, -9.2, 20.6] },
    ]],
    ...reactClips(20),
  ],
};

// ══════════════════════════════════════════════════════════════════════════════
// 2. 트롤
// ══════════════════════════════════════════════════════════════════════════════
function trollPose(o = {}) {
  const { bob = 0, lx = 0.8, rx = -0.8, ll = 0, rl = 0, lean = 0, twist = 0, head_turn = 0, head_dip = 0 } = o;
  const b = bob;
  const P = Pieces();
  const J = {};
  const ub = (pt) => rotZ([pt[0] + lean, pt[1], pt[2] + b], twist, [lean, 0, 15.0 + b]);
  J.hips = [lean * 0.2 - 1.2, 0, 14.0 + b];
  J.spine = [lean - 1.2, 0, 15.0 + b];
  J.twist = twist;
  for (const [side, fx, lift, s] of [[1, lx, ll, "l"], [-1, rx, rl, "r"]]) {
    const y = side * 4.6;
    const hip = [lean * 0.2 - 1.2, y, 14.0 + b];
    const knee = [fx * 0.65 + 1.4, y * 1.06, 8.2 + lift * 0.7];
    const ankle = [fx, y, 3.0 + lift];
    J[`thigh_${s}`] = hip;
    J[`shin_${s}`] = knee;
    J[`foot_${s}`] = ankle;
    P.put("body",
      cap("skin", hip, knee, 3.7, 3.1, `thigh_${s}`, true),
      cap("skin", knee, ankle, 3.1, 2.7, `shin_${s}`, true),
      ell("skin", [fx + 2.0, y, 2.0 + lift], [5.0, 3.2, 2.1], `foot_${s}`),
    );
    P.put("bottom_loincloth", cap("wrap", [fx * 0.88 + 0.3, y, 6.4 + lift * 0.8], [fx, y, 3.2 + lift], 3.0, 2.85, `shin_${s}`));
    P.put("bottom_pants",
      cap("hide", hip, knee, 4.0, 3.4, `thigh_${s}`, true),
      cap("hide", knee, [fx, y, 4.6 + lift], 3.4, 3.1, `shin_${s}`, true),
      cap("wrap", [fx * 0.88 + 0.3, y, 6.4 + lift * 0.8], [fx, y, 3.2 + lift], 3.3, 3.1, `shin_${s}`),
    );
    legEquip(P, s, hip, knee, ankle, [fx + 2.0, y, 2.0 + lift], {
      rThigh: 3.7, rKnee: 3.1, rAnkle: 2.7, footR: [5.0, 3.2, 2.1], lift, fx, y,
    });
  }
  P.put("legs_trousers", ell("leather", ub([-0.8, 0, 15.6]), [9.4, 9.4, 1.8], "hips"));
  P.put("legs_travel", ell("leather", ub([-0.8, 0, 15.6]), [9.5, 9.5, 1.9], "hips"), sph("brass", ub([8.6, 0, 15.6]), 1.4, "hips"));
  P.put("legs_rags", ell("wrap_cloth", ub([-0.8, 0, 15.4]), [9.2, 9.2, 1.5], "hips"));
  P.put("legs_plate", ell("steel_dark", ub([-0.8, 0, 15.4]), [9.8, 9.8, 2.1], "hips"));
  const pelvis = ub([-1.4, 0, 13.8]);
  const chest = ub([1.8, 0, 29.2]);
  P.put("body",
    cap("skin", pelvis, chest, 8.2, 9.6, "spine"),
    ell("skin", ub([-1.6, 0, 32.2]), [7.2, 8.8, 6.2], "spine"),
    ell("skin", ub([1.4, 8.4, 29.5]), [5.0, 4.6, 4.4], "spine"),
    ell("skin", ub([1.4, -8.4, 29.5]), [5.0, 4.6, 4.4], "spine"),
  );
  const belt = [
    ell("wrap", ub([-0.8, 0, 16.0]), [9.5, 9.4, 1.9], "hips"),
    ell("tusk", ub([8.6, 0, 16.0]), [1.5, 2.2, 1.8], "hips"),
  ];
  P.put("bottom_loincloth", cone("hide", ub([-1.2, 0, 9.0]), ub([-0.8, 0, 15.6]), 9.6, 8.8, "hips"), ...belt);
  P.put("bottom_pants", cone("hide", ub([-1.0, 0, 11.6]), ub([-0.8, 0, 15.6]), 9.3, 8.8, "hips"), ...belt);
  P.put("top_wraps",
    cap("wrap", ub([5.2, 8.0, 28.6]), ub([7.6, -6.6, 17.4]), 1.4, 1.4, "spine"),
    cap("wrap", ub([-6.4, 8.0, 29.4]), ub([-5.0, -6.6, 18.4]), 1.4, 1.4, "spine"),
    cap("wrap", ub([3.4, 8.4, 30.8]), ub([-4.6, 8.4, 31.4]), 1.4, 1.4, "spine"),
  );
  P.put("top_vest",
    cap("hide", pelvis, chest, 8.7, 10.1, "spine"),
    ell("hide", ub([-1.8, 0, 31.8]), [7.5, 9.2, 6.2], "spine"),
    ell("fur", ub([0.6, 0, 33.0]), [6.4, 9.6, 2.6], "spine"),
  );
  P.put("top_bones",
    ...[-60, -35, -12, 12, 35, 60].map((a) => {
      const r = (a * Math.PI) / 180;
      return sph("tusk", ub([2.8 + 6.4 * Math.cos(r), 7.6 * Math.sin(r), 31.2 - Math.abs(Math.sin(r)) * 1.2]), 1.05, "spine");
    }),
    rib("tusk", ub([9.0, 0, 30.4]), ub([10.2, 0, 27.8]), ub([9.6, 0.8, 25.6]), 1.0, 0.35, "spine"),
    cap("dark", ub([3.2, 7.8, 31.6]), ub([3.2, -7.8, 31.6]), 0.4, 0.4, "spine"),
  );
  P.put("armor_plate",
    cap("steel", pelvis, chest, 8.8, 10.2, "spine"),
    ell("steel", ub([2.6, 0, 27.0]), [7.4, 10.6, 6.6], "spine"),
    ell("gold", ub([9.6, 0, 26.0]), [0.8, 2.4, 2.4], "spine"),
    cone("steel_dark", ub([-1.2, 0, 10.4]), ub([-0.8, 0, 15.8]), 10.2, 9.4, "hips"),
  );
  P.put("armor_robe",
    cap("robe", pelvis, chest, 8.7, 10.1, "spine"),
    ell("robe", ub([-1.8, 0, 31.8]), [7.5, 9.2, 6.2], "spine"),
    cone("robe", ub([-1.2, 0, 4.2]), ub([-0.8, 0, 15.4]), 11.2, 9.0, "hips"),
    ell("sash", ub([-0.8, 0, 16.2]), [9.8, 9.6, 2.0], "hips"),
  );
  P.put("armor_coat",
    cap("coat", pelvis, chest, 8.7, 10.1, "spine"),
    ell("coat", ub([-1.8, 0, 31.8]), [7.5, 9.2, 6.2], "spine"),
    cone("coat", ub([-1.2, 0, 8.6]), ub([-0.8, 0, 15.8]), 10.6, 9.2, "hips"),
    ell("coat_trim", ub([0.6, 0, 33.2]), [6.8, 9.8, 2.2], "spine"),
  );
  P.put("armor_rags",
    cap("rags", pelvis, chest, 8.6, 10.0, "spine"),
    cone("rags", ub([-1.2, 0, 12.2]), ub([-0.8, 0, 15.8]), 9.8, 9.0, "hips"),
    ell("wrap_cloth", ub([-0.8, 0, 16.0]), [9.6, 9.5, 1.6], "hips"),
  );
  P.put("armor_traveler",
    cap("travel", pelvis, chest, 8.7, 10.1, "spine"),
    ell("travel", ub([0.4, 0, 31.2]), [9.4, 11.8, 3.8], "spine"),
    cone("travel", ub([-1.2, 0, 9.6]), ub([-0.8, 0, 15.8]), 10.4, 9.1, "hips"),
    ell("leather", ub([-0.8, 0, 16.0]), [9.8, 9.6, 1.9], "hips"),
  );
  J.head = ub([3.2, 0, 33.0 - head_dip]);
  for (const [side, fx, hand, elbow, s] of [
    [1, -lx * 0.7, o.l_hand, o.l_elbow, "l"],
    [-1, -rx * 0.7, o.r_hand, o.r_elbow, "r"],
  ]) {
    const sh = ub([1.4, side * 10.6, 29.0]);
    const hd = hand ? ub(hand) : ub([fx + 3.2, side * 11.4, 13.8]);
    let el;
    if (elbow) el = ub(elbow);
    else {
      el = lerp3(sh, hd, 0.48);
      el = [el[0] - 1.2, el[1] + side * 1.2, el[2] + 0.6];
    }
    J[`upperarm_${s}`] = sh;
    J[`forearm_${s}`] = el;
    J[`hand_${s}`] = hd;
    P.put("body",
      cap("skin", sh, el, 3.4, 2.9, `upperarm_${s}`, true),
      cap("skin", el, hd, 3.0, 2.8, `forearm_${s}`, true),
      sph("skin", hd, 3.4, `hand_${s}`),
    );
    const wraps = cap("wrap", lerp3(el, hd, 0.45), lerp3(el, hd, 0.85), 3.15, 3.0, `forearm_${s}`);
    P.put("top_wraps", wraps);
    P.put("top_vest", wraps);
    P.put("armor_plate",
      ell("steel", lerp3(sh, el, 0.08), [5.8, 5.6, 4.4], `upperarm_${s}`),
      cap("steel", lerp3(el, hd, 0.35), hd, 3.4, 3.3, `forearm_${s}`, true),
    );
    P.put("armor_robe", cap("robe", sh, el, 3.8, 3.5, `upperarm_${s}`, true), cap("robe", el, lerp3(el, hd, 0.55), 3.5, 3.9, `forearm_${s}`, true));
    P.put("armor_coat",
      cap("coat", sh, el, 3.8, 3.4, `upperarm_${s}`, true),
      cap("coat", el, lerp3(el, hd, 0.72), 3.4, 3.3, `forearm_${s}`, true),
      sph("coat_trim", lerp3(el, hd, 0.75), 3.4, `forearm_${s}`),
    );
    P.put("armor_traveler",
      cap("travel", sh, el, 3.8, 3.4, `upperarm_${s}`, true),
      cap("travel", el, lerp3(el, hd, 0.65), 3.4, 3.2, `forearm_${s}`, true),
    );
    handEquip(P, s, el, hd, 3.0, 3.4);
    if (s === "r") weapons(P, el, hd, 3.4);
  }
  const hc = ub([4.8, 0, 39.2 - head_dip]);
  const hyaw = twist + head_turn;
  J.headYaw = hyaw;
  const hp = (dx, dy, dz) => add(hc, rotZ([dx, dy, dz], hyaw));
  const H = "head";
  P.put("body",
    ell("skin", hc, [8.4, 8.0, 8.2], H),
    ell("skin", hp(3.8, 0, -4.4), [5.8, 6.2, 3.6], H),
    ell("skin", hp(6.4, 0, 2.2), [3.0, 6.4, 1.8], H),
    cap("skin", hp(7.8, 0, 0.8), hp(10.8, 0, -1.6), 2.1, 1.4, H),
    rib("skin", hp(-0.2, 7.2, 0.6), hp(-2.4, 12.8, 2.2), hp(-5.8, 16.8, 3.8), 2.5, 0.7, H),
    rib("skin", hp(-0.2, -7.2, 0.6), hp(-2.4, -12.8, 2.2), hp(-5.8, -16.8, 3.8), 2.5, 0.7, H),
  );
  P.put("feature",
    rib("tusk", hp(6.8, 3.6, -5.2), hp(10.6, 4.4, -3.6), hp(11.0, 4.0, 0.8), 1.45, 0.45, H),
    rib("tusk", hp(6.8, -3.6, -5.2), hp(10.6, -4.4, -3.6), hp(11.0, -4.0, 0.8), 1.45, 0.45, H),
  );
  const eyes = (r, pupil) => [3.4, -3.4].flatMap((y) => [
    ell("eye", hp(7.6, y, 0), r, H),
    sph("dark", hp(7.6 + r[0] * 0.75, y, 0), pupil, H),
  ]);
  P.put("face_glare", ...eyes([1.35, 1.8, 1.55], 0.72),
    rib("dark", hp(9.4, -2.6, -3.0), hp(10.0, 0, -2.4), hp(9.4, 2.6, -3.0), 0.5, 0.5, H));
  P.put("face_grin", ...eyes([1.3, 1.8, 0.85], 0.55),
    rib("dark", hp(9.2, -3.0, -2.4), hp(10.1, 0, -4.2), hp(9.2, 3.0, -2.4), 0.62, 0.62, H));
  P.put("face_wide", ...eyes([1.45, 2.0, 2.0], 0.95), sph("dark", hp(9.8, 0, -3.4), 0.9, H));
  P.put("hair_mohawk",
    rib("hair", hp(3.0, 0, 7.4), hp(0, 0, 12.8), hp(-4.8, 0, 14.2), 3.6, 1.2, H),
    rib("hair", hp(-1.8, 0, 7.2), hp(-6.2, 0, 10.6), hp(-10.4, 0, 8.2), 3.8, 1.2, H),
    rib("hair", hp(-5.4, 0, 3.6), hp(-9.2, 0, 2.0), hp(-11.2, 0, -2.4), 3.2, 1.0, H),
    cap("hair", hp(4.2, 2.2, 6.8), hp(1.5, 3.6, 10.8), 1.8, 0.7, H),
    cap("hair", hp(4.2, -2.2, 6.8), hp(1.5, -3.6, 10.8), 1.8, 0.7, H),
  );
  P.put("hair_braids",
    sph("hair", hp(-2.6, 0, 8.2), 3.4, H),
    ell("hair", hp(-1.2, 0, 4.6), [7.6, 7.4, 4.4], H),
    ...[1, -1].map((sd) => rib("hair", hp(-5.4, sd * 4.2, 2.6), hp(-9.6, sd * 5.6, -2.4), hp(-7.8, sd * 5.8, -11.0), 2.2, 1.0, H)),
  );
  P.put("hair_mane",
    ell("hair", hp(-3.4, 0, 2.4), [7.6, 9.2, 9.0], H),
    ...[-6, -2, 2, 6].map((y) => rib("hair", hp(-7.0, y, 4.0), hp(-11.4, y * 1.2, 0.0), hp(-10.0, y * 1.3, -8.4), 2.2, 0.9, H)),
  );
  P.put("hat",
    ell("hat", hp(-1.0, 0, 6.4), [13.6, 13.0, 1.4], H),
    cap("hat", hp(-1.0, 0, 6.6), hp(-2.0, 0, 14.4), 8.2, 6.0, H),
    ell("band", hp(-1.0, 0, 8.0), [8.4, 8.4, 1.3], H),
  );
  return { P, J };
}

const TROLL = {
  name: "트롤",
  title: "트롤 (스타팅)",
  materials: {
    skin: "#ffffff", hair: "#ffffff", hide: "#8c6440", fur: "#c8b8a0", wrap: "#5c3e2c", tusk: "#efe4c6",
    leather: "#7c4e30", brass: "#d4a448",
    eye: "#f8bc38", dark: "#2c2430", robe: "#5a6a8a", sash: "#c8a048",
    steel: "#b8c4d4", steel_dark: "#6a7688", gold: "#e8b84a", grip: "#4a2c1c", wood: "#8a5a34", gem: "#5ab8f0",
    hat: "#6a4a7a", band: "#d4a448",
    coat: "#7e2a3c", coat_trim: "#e2b854", rags: "#82725a", travel: "#5e7048",
    trousers: "#524a48", travel_pants: "#7c6c4e", glove_white: "#ece8de", wrap_cloth: "#c8bca6",
    cane: "#362c3a", mallet_wood: "#9e6c3c", frost_wood: "#4f6278", frost_gem: "#7ce8ff", bowstring: "#ece6d8",
  },
  tones: { skin: "#569688", hair: "#a84236" },
  dye: { skin: ["skin"], hair: ["hair"], top: ["wrap", "hide"], bottom: ["hide"] },
  palettes: {
    hair: [["붉은 갈기", "#a84236"], ["검정", "#2a2228"], ["뼈빛", "#e8dcc0"], ["주황", "#d87030"], ["보라", "#7a4a9a"]],
  },
  skinPalette: [["청록", "#569688"], ["이끼", "#6a9a4c"], ["물빛", "#5878a8"], ["보랏빛", "#8a6aa0"], ["잿빛", "#7a8484"]],
  parts: [
    ["feature", "엄니", "feature", "skin", false, null],
    ["face_glare", "노려보는 얼굴", "face", "eye", false, null],
    ["face_grin", "씩 웃는 얼굴", "face", "eye", false, null],
    ["face_wide", "놀란 얼굴", "face", "eye", false, null],
    ["hair_mohawk", "모히칸", "hair", "hair", true, "Head"],
    ["hair_braids", "땋은 머리", "hair", "hair", true, "Head"],
    ["hair_mane", "갈기", "hair", "hair", true, "Head"],
    ["top_wraps", "가죽끈", "top", "cloth", true, "Body"],
    ["top_vest", "털 조끼", "top", "cloth", true, "Body"],
    ["top_bones", "뼈 목걸이", "top", "cloth", true, "Body"],
    ["bottom_loincloth", "가죽 요대", "bottom", "cloth", true, "Legs"],
    ["bottom_pants", "가죽 바지", "bottom", "cloth", true, "Legs"],
  ],
  defaults: ["feature", "face_glare", "hair_mohawk", "top_wraps", "bottom_loincloth"],
  pose: trollPose,
  clips: [
    ["idle", 270, true, [{}, { bob: 0.6, lean: 0.3, head_dip: -0.3 }, { bob: 1.0, lean: 0.5, head_dip: -0.5 }, { bob: 0.5, lean: 0.2, head_dip: -0.2 }]],
    ["walk", 160, true, [
      { lx: 5.2, rx: -5.2, lean: 1.4, twist: -7 },
      { bob: 1.3, lx: 0.6, rx: 0.6, rl: 2.8, lean: 1.6 },
      { lx: -5.2, rx: 5.2, lean: 1.4, twist: 7 },
      { bob: 1.3, lx: 0.6, rx: 0.6, ll: 2.8, lean: 1.6 },
    ]],
    ["attack", 115, false, [
      { bob: 0.8, lx: 2.5, rx: -3.0, lean: -2.2, twist: -26, head_turn: 20, head_dip: -1.2,
        l_elbow: [3.8, 12.2, 22.0], l_hand: [8.2, 10.6, 20.5], r_elbow: [-3.5, -13.2, 36.5], r_hand: [-4.5, -10.8, 47.5] },
      { bob: -2.2, lx: 5.6, rx: -4.2, lean: 4.8, twist: 30, head_turn: -22, head_dip: 2.2,
        l_elbow: [-4.2, 12.2, 23.0], l_hand: [-2.5, 11.4, 16.0], r_elbow: [7.8, -9.2, 26.2], r_hand: [17.8, -3.5, 19.5] },
      { bob: -1.8, lx: 5.2, rx: -3.8, lean: 3.6, twist: 22, head_turn: -16, head_dip: 1.6,
        l_elbow: [-2.8, 11.8, 21.5], l_hand: [-0.4, 11.2, 15.2], r_elbow: [7.0, -8.5, 22.2], r_hand: [15.4, -1.2, 14.0] },
      { bob: -0.4, lx: 2.2, rx: -1.8, lean: 1.2, twist: 8, head_turn: -6, head_dip: 0.4,
        l_hand: [2.6, 11.4, 15.0], r_hand: [7.2, -10.5, 16.5] },
    ]],
    ...reactClips(16),
  ],
};

// ══════════════════════════════════════════════════════════════════════════════
// 3. 용인
// ══════════════════════════════════════════════════════════════════════════════
function dragonkinPose(o = {}) {
  const { bob = 0, lx = 0.6, rx = -0.6, ll = 0, rl = 0, lean = 0, twist = 0, head_turn = 0,
    tail_sway = 0, tail_lift = 0 } = o;
  const b = bob;
  const P = Pieces();
  const J = {};
  const ub = (pt) => rotZ([pt[0] + lean, pt[1], pt[2] + b], twist, [lean, 0, 15.0 + b]);
  J.hips = [lean * 0.2 - 0.6, 0, 14.2 + b];
  J.spine = [lean - 0.6, 0, 15.0 + b];
  J.twist = twist;
  for (const [side, fx, lift, s] of [[1, lx, ll, "l"], [-1, rx, rl, "r"]]) {
    const y = side * 4.0;
    const hip = [lean * 0.2 - 0.6, y, 14.2 + b];
    const knee = [fx * 0.6 + 1.4, y, 8.8 + lift * 0.7];
    const ankle = [fx - 0.6, y, 3.6 + lift];
    const foot = [fx + 1.8, y, 1.9 + lift];
    J[`thigh_${s}`] = hip;
    J[`shin_${s}`] = knee;
    J[`foot_${s}`] = ankle;
    P.put("body",
      cap("skin", hip, knee, 3.5, 2.8, `thigh_${s}`, true),
      cap("skin", knee, ankle, 2.7, 2.3, `shin_${s}`, true),
      ell("skin", foot, [4.4, 2.8, 1.8], `foot_${s}`),
    );
    P.put("feature",
      cap("horn", [fx + 4.8, y + 1.0, 1.6 + lift], [fx + 6.4, y + 1.2, 1.0 + lift], 0.75, 0.35, `foot_${s}`),
      cap("horn", [fx + 4.8, y - 1.0, 1.6 + lift], [fx + 6.4, y - 1.2, 1.0 + lift], 0.75, 0.35, `foot_${s}`),
    );
    const wrap = cap("leather", [fx * 0.4 + 0.5, y, 7.0 + lift * 0.8], [fx - 0.3, y, 4.2 + lift], 2.75, 2.5, `shin_${s}`);
    P.put("bottom_waistcloth", wrap);
    P.put("bottom_kilt", wrap);
    legEquip(P, s, hip, knee, ankle, foot, {
      rThigh: 3.5, rKnee: 2.8, rAnkle: 2.3, footR: [4.4, 2.8, 1.8], lift, fx, y,
    });
  }
  P.put("legs_trousers", ell("leather", ub([-0.1, 0, 15.6]), [8.8, 8.8, 1.7], "hips"));
  P.put("legs_travel", ell("leather", ub([-0.1, 0, 15.6]), [8.9, 8.9, 1.8], "hips"), sph("brass", ub([8.6, 0, 15.6]), 1.3, "hips"));
  P.put("legs_rags", ell("wrap_cloth", ub([-0.1, 0, 15.4]), [8.6, 8.6, 1.4], "hips"));
  P.put("legs_plate", ell("steel_dark", ub([-0.1, 0, 15.4]), [9.2, 9.2, 2.0], "hips"));
  const t0 = ub([-4.2, 0, 13.0]);
  const t1 = ub([-13.2, 1.8 + tail_sway * 0.7, 9.8 + tail_lift * 0.5]);
  const t2 = ub([-21.5, 4.2 + tail_sway * 1.4, 12.6 + tail_lift]);
  const bez = (t) => add(add(mul(t0, (1 - t) ** 2), mul(t1, 2 * (1 - t) * t)), mul(t2, t * t));
  J.tail1 = t0;
  J.tail2 = bez(0.5);
  J.tail_end = t2;
  P.put("body", rib("skin", t0, t1, t2, 4.2, 1.1, "tail1", true, ["tail2"]));
  P.put("feature",
    rib("belly", add(t0, [0, 0, -1.6]), add(t1, [0, 0, -1.3]), add(t2, [0, 0, -0.5]), 2.5, 0.5, "tail1", true, ["tail2"]),
    cap("horn", lerp3(t0, t1, 0.55), add(lerp3(t0, t1, 0.55), [-1.2, 0, 3.6]), 1.15, 0.4, "tail1"),
    cap("horn", lerp3(t1, t2, 0.35), add(lerp3(t1, t2, 0.35), [-1.4, 0, 3.0]), 1.0, 0.35, "tail2"),
  );
  const pelvis = ub([-0.4, 0, 13.8]);
  const chest = ub([0.8, 0, 28.4]);
  P.put("body",
    cap("skin", pelvis, chest, 7.6, 8.4, "spine"),
    ell("skin", ub([0.6, 6.8, 27.8]), [4.4, 4.0, 3.6], "spine"),
    ell("skin", ub([0.6, -6.8, 27.8]), [4.4, 4.0, 3.6], "spine"),
    cap("skin", ub([0.8, 0, 28.2]), ub([1.6, 0, 34.4]), 4.2, 3.8, "spine"),
  );
  P.put("feature",
    cap("belly", ub([2.8, 0, 15.2]), ub([3.9, 0, 27.8]), 5.1, 5.5, "spine"),
    cap("belly", ub([3.2, 0, 28.2]), ub([3.9, 0, 34.0]), 2.5, 2.2, "spine"),
    cap("horn", ub([-6.6, 0, 28.2]), ub([-10.4, 0, 30.2]), 1.5, 0.45, "spine"),
    cap("horn", ub([-6.4, 0, 23.4]), ub([-10.2, 0, 24.8]), 1.45, 0.45, "spine"),
    cap("horn", ub([-6.0, 0, 18.8]), ub([-9.4, 0, 19.6]), 1.35, 0.4, "spine"),
  );
  const belt = [ell("leather", ub([-0.1, 0, 15.8]), [8.9, 8.9, 1.8], "hips"), ell("brass", ub([8.6, 0, 15.8]), [1.2, 1.8, 1.5], "hips")];
  P.put("bottom_waistcloth", cone("cloth", ub([-0.4, 0, 9.2]), ub([-0.2, 0, 15.2]), 9.1, 8.2, "hips"), ...belt);
  P.put("bottom_kilt", cone("kilt", ub([-0.4, 0, 4.6]), ub([-0.2, 0, 15.2]), 10.0, 8.3, "hips"), ...belt);
  P.put("top_strap",
    cap("leather", ub([3.6, 6.6, 27.8]), ub([5.6, -5.6, 16.6]), 1.25, 1.25, "spine"),
    cap("leather", ub([-6.0, 6.6, 28.0]), ub([-5.2, -5.6, 17.2]), 1.25, 1.25, "spine"),
    sph("brass", ub([6.6, 0.4, 22.4]), 1.2, "spine"),
  );
  P.put("top_cloth",
    cap("cloth", pelvis, chest, 8.0, 8.8, "spine"),
    ell("cloth", ub([0.6, 6.8, 27.8]), [4.8, 4.4, 3.9], "spine"),
    ell("cloth", ub([0.6, -6.8, 27.8]), [4.8, 4.4, 3.9], "spine"),
    ell("leather", ub([0.8, 0, 29.8]), [6.0, 6.6, 1.6], "spine"),
  );
  P.put("armor_plate",
    cap("steel", pelvis, chest, 8.2, 9.0, "spine"),
    ell("steel", ub([1.6, 0, 26.0]), [6.6, 8.8, 5.6], "spine"),
    ell("gold", ub([8.2, 0, 25.2]), [0.8, 2.2, 2.2], "spine"),
    cone("steel_dark", ub([-0.4, 0, 10.4]), ub([-0.2, 0, 15.4]), 9.6, 8.8, "hips"),
  );
  P.put("armor_robe",
    cap("robe", pelvis, chest, 8.0, 8.8, "spine"),
    cone("robe", ub([-0.4, 0, 4.2]), ub([-0.2, 0, 15.2]), 10.4, 8.4, "hips"),
    ell("sash", ub([-0.1, 0, 15.8]), [9.0, 9.0, 1.9], "hips"),
  );
  P.put("armor_coat",
    cap("coat", pelvis, chest, 8.0, 8.8, "spine"),
    cone("coat", ub([-0.4, 0, 8.6]), ub([-0.2, 0, 15.6]), 9.8, 8.6, "hips"),
    ell("coat_trim", ub([0.8, 0, 29.8]), [6.2, 6.8, 1.8], "spine"),
  );
  P.put("armor_rags",
    cap("rags", pelvis, chest, 7.9, 8.7, "spine"),
    cone("rags", ub([-0.4, 0, 12.0]), ub([-0.2, 0, 15.6]), 9.2, 8.4, "hips"),
    ell("wrap_cloth", ub([-0.1, 0, 15.6]), [8.9, 8.9, 1.5], "hips"),
  );
  P.put("armor_traveler",
    cap("travel", pelvis, chest, 8.0, 8.8, "spine"),
    ell("travel", ub([0.6, 0, 29.0]), [8.4, 10.4, 3.2], "spine"),
    cone("travel", ub([-0.4, 0, 9.4]), ub([-0.2, 0, 15.6]), 9.6, 8.5, "hips"),
    ell("leather", ub([-0.1, 0, 15.8]), [9.0, 9.0, 1.8], "hips"),
  );
  J.head = ub([1.6, 0, 34.4]);
  for (const [side, fx, hand, elbow, s] of [
    [1, -lx * 0.72, o.l_hand, o.l_elbow, "l"],
    [-1, -rx * 0.72, o.r_hand, o.r_elbow, "r"],
  ]) {
    const sh = ub([0.6, side * 9.2, 27.6]);
    const hd = hand ? ub(hand) : ub([fx + 2.0, side * 10.0, 16.8]);
    let el;
    if (elbow) el = ub(elbow);
    else {
      el = lerp3(sh, hd, 0.46);
      el = [el[0] - 1.0, el[1] + side * 0.8, el[2] + 0.5];
    }
    const u = norm(sub(hd, el));
    const tip = add(hd, mul(u, 3.0));
    J[`upperarm_${s}`] = sh;
    J[`forearm_${s}`] = el;
    J[`hand_${s}`] = hd;
    P.put("body",
      cap("skin", sh, el, 2.9, 2.5, `upperarm_${s}`, true),
      cap("skin", el, hd, 2.5, 2.3, `forearm_${s}`, true),
      sph("skin", hd, 2.6, `hand_${s}`),
    );
    P.put("feature",
      cap("horn", add(hd, [0, side * 0.8, 0.4]), add(tip, [0, side * 1.1, 0.5]), 0.7, 0.25, `hand_${s}`),
      cap("horn", add(hd, [0, -side * 0.8, -0.4]), add(tip, [0, -side * 0.9, -0.5]), 0.7, 0.25, `hand_${s}`),
    );
    const bracer = cap("leather", lerp3(el, hd, 0.38), lerp3(el, hd, 0.82), 2.65, 2.55, `forearm_${s}`);
    P.put("top_strap", bracer);
    P.put("top_cloth", bracer);
    P.put("armor_plate",
      ell("steel", lerp3(sh, el, 0.08), [5.0, 4.8, 3.8], `upperarm_${s}`),
      cap("steel", lerp3(el, hd, 0.35), hd, 2.9, 2.8, `forearm_${s}`, true),
    );
    P.put("armor_robe", cap("robe", sh, el, 3.4, 3.1, `upperarm_${s}`, true), cap("robe", el, lerp3(el, hd, 0.55), 3.1, 3.5, `forearm_${s}`, true));
    P.put("armor_coat",
      cap("coat", sh, el, 3.4, 3.0, `upperarm_${s}`, true),
      cap("coat", el, lerp3(el, hd, 0.72), 3.0, 2.9, `forearm_${s}`, true),
      sph("coat_trim", lerp3(el, hd, 0.75), 3.0, `forearm_${s}`),
    );
    P.put("armor_traveler",
      cap("travel", sh, el, 3.4, 3.0, `upperarm_${s}`, true),
      cap("travel", el, lerp3(el, hd, 0.65), 3.0, 2.8, `forearm_${s}`, true),
    );
    handEquip(P, s, el, hd, 2.5, 2.6);
    if (s === "r") weapons(P, el, hd, 2.6);
  }
  const hc = ub([2.4, 0, 40.6]);
  const hyaw = twist + head_turn;
  J.headYaw = hyaw;
  const hp = (dx, dy, dz) => add(hc, rotZ([dx, dy, dz], hyaw));
  const H = "head";
  P.put("body",
    ell("skin", hc, [8.2, 7.6, 7.4], H),
    cap("skin", hp(4.2, 0, -0.2), hp(12.2, 0, -1.2), 4.6, 3.0, H),
    ell("skin", hp(12.6, 0, -0.8), [2.4, 3.1, 2.2], H),
    cap("skin", hp(2.6, 3.2, 3.6), hp(8.6, 3.4, 2.2), 1.8, 1.2, H),
    cap("skin", hp(2.6, -3.2, 3.6), hp(8.6, -3.4, 2.2), 1.8, 1.2, H),
  );
  P.put("feature",
    cap("belly", hp(3.8, 0, -3.4), hp(11.4, 0, -3.6), 3.6, 2.2, H),
    cap("horn", hp(-4.2, 0, 5.8), hp(-8.6, 0, 8.2), 1.4, 0.45, H),
    cap("horn", hp(-5.8, 0, 2.0), hp(-9.8, 0, 3.0), 1.3, 0.45, H),
    cap("horn", hp(0.2, 6.6, -1.8), hp(-4.2, 9.8, -2.2), 1.4, 0.45, H),
    cap("horn", hp(0.2, -6.6, -1.8), hp(-4.2, -9.8, -2.2), 1.4, 0.45, H),
  );
  const eyes = (r, slit) => [4.4, -4.4].flatMap((y) => [
    ell("eye", hp(6.4, y, 1.2), r, H),
    ell("dark", hp(6.4 + r[0] * 0.55, y * 1.1, 1.2), slit, H),
  ]);
  P.put("face_calm", ...eyes([1.7, 1.3, 1.6], [0.65, 0.55, 1.2]));
  P.put("face_fierce", ...eyes([1.7, 1.3, 0.95], [0.65, 0.5, 0.8]),
    ...[1, -1].map((sd) => cap("dark", hp(7.6, sd * 3.2, 2.2), hp(6.4, sd * 5.6, 3.4), 0.45, 0.35, H)));
  P.put("face_wide", ...eyes([1.9, 1.5, 1.9], [0.8, 0.6, 1.5]));
  // 뿔 (흰 재질 — 뿔 색을 곱한다)
  P.put("horns_swept",
    rib("horn_t", hp(-0.2, 4.2, 5.6), hp(-4.2, 7.6, 11.4), hp(-8.4, 9.8, 16.0), 2.3, 0.55, H),
    rib("horn_t", hp(-0.2, -4.2, 5.6), hp(-4.2, -7.6, 11.4), hp(-8.4, -9.8, 16.0), 2.3, 0.55, H),
  );
  P.put("horns_straight",
    cap("horn_t", hp(-0.2, 4.0, 5.4), hp(-10.4, 6.4, 10.4), 2.2, 0.4, H),
    cap("horn_t", hp(-0.2, -4.0, 5.4), hp(-10.4, -6.4, 10.4), 2.2, 0.4, H),
  );
  P.put("horns_ram",
    ...[1, -1].flatMap((sd) => [
      rib("horn_t", hp(-0.4, sd * 5.0, 5.0), hp(-7.2, sd * 11.0, 9.2), hp(-4.2, sd * 11.2, 0.6), 2.6, 1.4, H),
      rib("horn_t", hp(-4.2, sd * 11.2, 0.6), hp(-1.6, sd * 10.8, -3.0), hp(0.8, sd * 9.0, -0.6), 1.4, 0.5, H),
    ]),
  );
  P.put("hat",
    ell("hat", hp(-1.0, 0, 6.0), [12.6, 12.0, 1.3], H),
    cap("hat", hp(-1.0, 0, 6.2), hp(-2.0, 0, 13.4), 7.6, 5.4, H),
    ell("band", hp(-1.0, 0, 7.6), [7.8, 7.8, 1.2], H),
  );
  return { P, J };
}

const DRAGONKIN = {
  name: "용인",
  title: "용인 (스타팅)",
  materials: {
    skin: "#ffffff", horn_t: "#ffffff", belly: "#dec490", horn: "#4c4652", cloth: "#4e5662", kilt: "#7a3a34",
    leather: "#744e32", brass: "#d4a448", eye: "#ffd448", dark: "#221620", robe: "#4a5a7a", sash: "#c8a048",
    steel: "#b8c4d4", steel_dark: "#6a7688", gold: "#e8b84a", grip: "#4a2c1c", wood: "#8a5a34", gem: "#5ab8f0",
    hat: "#6a4a7a", band: "#d4a448",
    coat: "#7e2a3c", coat_trim: "#e2b854", rags: "#82725a", travel: "#5e7048",
    trousers: "#524a48", travel_pants: "#7c6c4e", glove_white: "#ece8de", wrap_cloth: "#c8bca6",
    cane: "#362c3a", mallet_wood: "#9e6c3c", frost_wood: "#4f6278", frost_gem: "#7ce8ff", bowstring: "#ece6d8",
  },
  tones: { skin: "#b84a3c", horn_t: "#4c4652" },
  dye: { skin: ["skin"], hair: ["horn_t"], top: ["leather", "cloth"], bottom: ["cloth", "kilt"] },
  palettes: {
    horn: [["흑요석", "#4c4652"], ["상아", "#e8dcc0"], ["청동", "#a87a3a"], ["진홍", "#8a2a2a"], ["금빛", "#d8b048"]],
  },
  skinPalette: [["적갈색 비늘", "#b84a3c"], ["청동 비늘", "#a87a3a"], ["녹색 비늘", "#4a8a54"], ["청색 비늘", "#3a6aa8"], ["흑요석 비늘", "#3a3440"], ["흰 비늘", "#d8d0c4"]],
  parts: [
    ["feature", "비늘판·발톱·등가시", "feature", "skin", false, null],
    ["face_calm", "차분한 눈", "face", "eye", false, null],
    ["face_fierce", "날카로운 눈", "face", "eye", false, null],
    ["face_wide", "부릅뜬 눈", "face", "eye", false, null],
    ["horns_swept", "뒤로 휜 뿔", "hair", "horn", true, "Head"],
    ["horns_straight", "곧은 뿔", "hair", "horn", true, "Head"],
    ["horns_ram", "말린 뿔", "hair", "horn", true, "Head"],
    ["top_strap", "가죽 띠", "top", "cloth", true, "Body"],
    ["top_cloth", "민소매 웃옷", "top", "cloth", true, "Body"],
    ["bottom_waistcloth", "허리천", "bottom", "cloth", true, "Legs"],
    ["bottom_kilt", "긴 허리치마", "bottom", "cloth", true, "Legs"],
  ],
  defaults: ["feature", "face_calm", "horns_swept", "top_strap", "bottom_waistcloth"],
  pose: dragonkinPose,
  clips: [
    ["idle", 250, true, [
      { tail_sway: -1.5 }, { bob: 0.5, lean: 0.2, tail_lift: 0.6 },
      { bob: 0.8, lean: 0.4, tail_sway: 1.8, tail_lift: 1.0 }, { bob: 0.4, lean: 0.1, tail_lift: 0.4 },
    ]],
    ["walk", 145, true, [
      { lx: 5.2, rx: -5.2, lean: 1.2, twist: -7, tail_sway: 3.6 },
      { bob: 1.1, lx: 0.6, rx: 0.6, rl: 2.7, lean: 1.4, tail_sway: 0.4, tail_lift: 0.8 },
      { lx: -5.2, rx: 5.2, lean: 1.2, twist: 7, tail_sway: -3.6 },
      { bob: 1.1, lx: 0.6, rx: 0.6, ll: 2.7, lean: 1.4, tail_sway: -0.4, tail_lift: 0.8 },
    ]],
    ["attack", 105, false, [
      { bob: -1.0, lx: 2.8, rx: -3.4, lean: -1.5, twist: -26, head_turn: 20, tail_sway: -5, tail_lift: 1.5,
        l_elbow: [3.6, 10.4, 22.8], l_hand: [8.6, 8.2, 23.8], r_elbow: [-5.2, -12.0, 27.5], r_hand: [-4.2, -13.6, 33.5] },
      { bob: -0.8, lx: 5.6, rx: -4.2, lean: 4.2, twist: 30, head_turn: -22, tail_sway: 6.2, tail_lift: 2.5,
        l_elbow: [-3.4, 10.6, 22.2], l_hand: [1.8, 9.6, 19.5], r_elbow: [7.2, -8.2, 25.4], r_hand: [17.2, -2.0, 24.2] },
      { bob: -0.5, lx: 4.8, rx: -3.6, lean: 2.8, twist: 22, head_turn: -16, tail_sway: 4.5, tail_lift: 1.2,
        l_elbow: [-2.2, 10.4, 20.6], l_hand: [2.6, 9.4, 18.8], r_elbow: [5.8, -6.2, 22.4], r_hand: [12.6, 3.8, 18.2] },
      { lx: 2.0, rx: -1.6, lean: 0.9, twist: 6, head_turn: -4, tail_sway: 1.2, tail_lift: 0.4,
        l_hand: [2.8, 9.8, 17.8], r_hand: [5.4, -9.4, 18.8] },
    ]],
    ...reactClips(19),
  ],
};

// 옷 색 묶음 — 세 종족 공용 (흰 재질에 곱한다)
const CLOTH = [["남색", "#4a5a8a"], ["초록", "#5a7a4a"], ["빨강", "#a84a40"], ["갈색", "#8a6a48"], ["검정", "#3a3640"], ["흰색", "#e8e4dc"], ["보라", "#7a5a9a"]];

// 장비 — 모든 종족이 같은 키 (아이템 표시 데이터가 종족마다 이 파일을 가리킨다)
const EQUIPMENT = [
  "weapon_sword", "weapon_shortsword", "weapon_staff", "weapon_mallet", "weapon_cane",
  "weapon_bow", "weapon_frost_staff", "weapon_axe",
  "hat",
  "armor_plate", "armor_robe", "armor_coat", "armor_rags", "armor_traveler",
  "legs_trousers", "legs_travel", "legs_rags", "legs_plate",
  "shoes_boots", "shoes_leather", "shoes_sandals", "shoes_sabatons", "shoes_wraps",
  "gloves_white", "gloves_leather", "gloves_gauntlet",
];

// ══════════════════════════════════════════════════════════════════════════════
// 뼈대와 애니메이션
// ══════════════════════════════════════════════════════════════════════════════
function skeleton(J) {
  const b = [
    ["hips", null, null],
    ["spine", "hips", null],
    ["head", "spine", null],
  ];
  for (const s of ["l", "r"]) {
    b.push(
      [`thigh_${s}`, "hips", `shin_${s}`],
      [`shin_${s}`, `thigh_${s}`, `foot_${s}`],
      [`foot_${s}`, `shin_${s}`, null],
      [`upperarm_${s}`, "spine", `forearm_${s}`],
      [`forearm_${s}`, `upperarm_${s}`, `hand_${s}`],
      [`hand_${s}`, `forearm_${s}`, null],
    );
  }
  if (J.tail1) b.push(["tail1", "spine", "tail2"], ["tail2", "tail1", "tail_end"], ["tail_end", "tail2", null]);
  return b;
}

function worldPose(bones, J, rest) {
  const W = {};
  // 몸 전체가 넘어갔으면(fallen) 방향을 따로 잡는 뼈(엉덩이·몸통·머리·발)도 같이 기울인다.
  const F = J.fall ? qarc(M([0, 0, 1]), M([-Math.sin(J.fall), 0, Math.cos(J.fall)])) : QI;
  for (const [name, parent, next] of bones) {
    const pos = M(J[name]);
    let rot;
    if (name === "hips" || name === "foot_l" || name === "foot_r") rot = F;
    else if (name === "spine") rot = qmul(F, qaxis(Y_UP, J.twist));
    else if (name === "head") rot = qmul(F, qaxis(Y_UP, J.headYaw));
    else if (next) {
      const base = W[parent].rot;
      const restDir = sub(M(rest.J[next]), M(rest.J[name]));
      const nowDir = sub(M(J[next]), pos);
      rot = qmul(qarc(qrot(base, restDir), nowDir), base);
    } else rot = W[parent].rot;
    W[name] = { rot, pos };
  }
  return W;
}

function localKeys(bones, W, R) {
  const out = {};
  for (const [name, parent] of bones) {
    const pw = parent ? W[parent] : { rot: QI, pos: [0, 0, 0] };
    const pr = parent ? R[parent] : { rot: QI, pos: [0, 0, 0] };
    const local = qmul(qinv(pw.rot), W[name].rot);
    const offNow = qrot(qinv(pw.rot), sub(W[name].pos, pw.pos));
    const offRest = sub(R[name].pos, pr.pos);
    out[name] = { rot: qeuler(local), move: sub(offNow, offRest) };
  }
  return out;
}

// ── RON 쓰기 ──────────────────────────────────────────────────────────────────
const n = (x) => {
  const v = Number((Math.abs(x) < 5e-6 ? 0 : x).toFixed(4));
  const s = v.toString();
  return s.includes(".") || s.includes("e") ? s : `${s}.0`;
};
const v3 = (v) => `(${n(v[0])}, ${n(v[1])}, ${n(v[2])})`;
const q = (s) => JSON.stringify(s);

function shade(hex) {
  const c = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
  const s = [c[0] * 0.58, c[1] * 0.6, c[2] * 0.7].map((x) => Math.round(Math.min(255, x)));
  return `#${s.map((x) => x.toString(16).padStart(2, "0")).join("")}`;
}

/// 몸 전체를 발밑을 축으로 뒤로 넘어뜨린다 — `fall`(도, 양수 = 뒤로), `drop`(아래로). 사망·피격 클립용.
function fallen(J, f) {
  const a = ((f.fall ?? 0) * Math.PI) / 180;
  const d = f.drop ?? 0;
  if (!a && !d) return J;
  const c = Math.cos(a), s = Math.sin(a);
  const out = {};
  for (const [k, v] of Object.entries(J)) {
    out[k] = Array.isArray(v) ? [v[0] * c - v[2] * s, v[1], v[0] * s + v[2] * c - d] : v;
  }
  out.fall = a;
  return out;
}

/// 세 종족 공용 반응 동작 — 피격(움찔), 사망(뒤로 쓰러짐, 마지막 칸에서 멈춤), 시전(두 손을 앞으로 모아 든다).
/// `hand` 는 그 종족의 손 높이 — 시전 자세가 몸에 맞게.
function reactClips(hand) {
  const up = hand + 7;
  return [
    ["hit", 90, false, [{ lean: -2.4, bob: -0.6, fall: 6 }, { lean: -1.4, bob: -0.3, fall: 3 }, { lean: -0.4 }]],
    ["die", 130, false, [
      { lean: -2.0, bob: -0.8, fall: 10 },
      { lean: -2.6, bob: -2.0, fall: 34, ll: 1.5 },
      { lean: -2.0, bob: -3.0, fall: 62, rl: 2.0 },
      { lean: -1.0, bob: -3.4, fall: 86, drop: 1.0 },
    ]],
    ["cast", 120, false, [
      { bob: -0.4, lean: -0.6, l_elbow: [2.0, 8.6, hand + 3], l_hand: [4.0, 7.0, hand + 1], r_elbow: [2.0, -8.6, hand + 3], r_hand: [4.0, -7.0, hand + 1] },
      { bob: 0.4, lean: 1.2, l_elbow: [4.4, 7.8, up - 2], l_hand: [9.0, 4.2, up], r_elbow: [4.4, -7.8, up - 2], r_hand: [9.0, -4.2, up] },
      { bob: 0.6, lean: 1.8, l_elbow: [5.2, 7.0, up - 1], l_hand: [10.2, 3.2, up + 1], r_elbow: [5.2, -7.0, up - 1], r_hand: [10.2, -3.2, up + 1] },
      { bob: 0.2, lean: 0.8, l_hand: [5.0, 7.6, hand + 2], r_hand: [5.0, -7.6, hand + 2] },
    ]],
  ];
}
const REACT_CLIPS = true;

/// `pieces` 의 도형으로 모델 원본 하나 — 뼈대는 늘 전부(관절 번호가 파일마다 같도록), 애니메이션은 `withClips` 일 때만.
function modelRon(spec, pieces, { title, withClips, toned }) {
  const rest = spec.pose({});
  const bones = skeleton(rest.J);
  const R = worldPose(bones, rest.J, rest);
  // 물들이는 재질 — 파츠 분류(몸·머리·상의·하의)의 주 재질을 `<분류>_dye` 로 (엔진이 그 재질에만 고른 색을 곱한다)
  const slotOf = (piece) =>
    EQUIPMENT.includes(piece) ? null
      : piece === "body" ? "skin"
      : /^(hair|horns)_/.test(piece) ? "hair"
      : piece.startsWith("top_") ? "top"
      : piece.startsWith("bottom_") ? "bottom"
      : null;
  const prims = pieces.flatMap((piece) => (rest.P.map[piece] ?? []).map((p) => {
    const slot = slotOf(piece);
    return slot && (spec.dye[slot] ?? []).includes(p.mat) ? { ...p, mat: `${slot}_dye`, from: p.mat } : p;
  }));
  const colours = new Map();
  for (const p of prims) {
    if (colours.has(p.mat)) continue;
    const src = p.from ?? p.mat;
    // 조각 파일의 물들이는 재질은 흰색, 한 덩어리(NPC)는 원래 색
    colours.set(p.mat, p.from && !toned ? "#ffffff" : (spec.tones[src] ?? spec.materials[src]));
  }
  const L = [];
  L.push(`// ${title} — tools/iso_starters_3d.mjs 가 만든다. 손으로 고치지 말고 생성기를 고친다.`);
  L.push(`// 체형·자세 원본: tools/iso_starters.py. 좌표: Y-up, 미터, 정면 +Z, 왼쪽 +X.`);
  L.push("Model(");
  L.push("    materials: {");
  for (const [m, hex] of colours) {
    const small = ["eye", "dark", "brow", "mouth"].includes(m);
    const outline = small ? "" : `, outline: (width: 0.0022, color: "${OUTLINE}", screen: true)`;
    L.push(`        ${q(m)}: (color: "${hex}", shade: "${shade(hex)}", toony: 0.85, shift: -0.05${outline}),`);
  }
  L.push("    },");
  L.push("    bones: [");
  for (const [b, parent] of bones) {
    const p = parent ? `, parent: ${q(parent)}` : "";
    L.push(`        (name: ${q(b)}${p}, head: ${v3(R[b].pos)}),`);
  }
  L.push("    ],");
  L.push("    parts: [");
  prims.forEach((p, i) => {
    const pname = `${p.mat}_${i}`;
    const skin = p.smooth ? ", skin: Smooth" : "";
    const blend = p.blend && p.blend.length ? `, blend_with: [${p.blend.map(q).join(", ")}]` : "";
    if (p.kind === "sweep") {
      const steps = p.path.length > 2 ? 2 : 4;
      L.push(`        (name: ${q(pname)}, shape: Sweep(path: [${p.path.map(v3).join(", ")}], radius: [${p.radius.map(n).join(", ")}], segments: 10, steps: ${steps}), material: ${q(p.mat)}, bone: ${q(p.bone)}${skin}${blend}),`);
    } else {
      L.push(`        (name: ${q(pname)}, shape: Sphere(radius: 1.0, segments: 14), at: ${v3(p.at)}, scale: ${v3(p.scale)}, material: ${q(p.mat)}, bone: ${q(p.bone)}),`);
    }
  });
  L.push("    ],");
  if (withClips) {
    L.push("    animations: [");
    for (const [clip, ms, loop, frames] of spec.clips) {
      const keys = frames.map((f) => localKeys(bones, worldPose(bones, fallen(spec.pose(f).J, f), rest), R));
      const times = frames.map((_, i) => (i * ms) / 1000);
      // 되풀이는 첫 칸으로, 한 번 재생은 쉬는 자세로 돌아온다 — 사망만 마지막 자세에 멈춘다(시체).
      keys.push(loop ? keys[0] : clip === "die" ? keys[keys.length - 1] : localKeys(bones, R, R));
      times.push((frames.length * ms) / 1000);
      L.push(`        (name: ${q(clip)}, tracks: [`);
      for (const [b] of bones) {
        const moves = keys.map((k) => k[b].move);
        const moved = moves.some((m) => len(m) > 1e-5);
        const turned = keys.some((k) => len(k[b].rot) > 1e-3);
        if (!moved && !turned) continue;
        L.push(`            (bone: ${q(b)}, rotate: [${keys.map((k, i) => `(${n(times[i])}, ${v3(k[b].rot)})`).join(", ")}]),`);
        if (moved) L.push(`            (bone: ${q(b)}, translate: [${moves.map((m, i) => `(${n(times[i])}, ${v3(m)})`).join(", ")}]),`);
      }
      L.push("        ]),");
    }
    L.push("    ],");
  }
  L.push(")");
  return `${L.join("\n")}\n`;
}

/// 종이 인형과 같은 형식의 템플릿 카탈로그 (`WorldEditor/apps/world-editor/src/appearance.rs`).
function catalogRon(key, spec) {
  const L = [];
  L.push(`// ${spec.title} 3D 템플릿 — tools/iso_starters_3d.mjs 가 만든다. 파츠는 같은 폴더의 <키>.glb (같은 뼈대).`);
  L.push("(");
  L.push("    version: 1,");
  L.push(`    key: ${q(`starter_${key}`)},`);
  L.push(`    name: ${q(spec.name)},`);
  L.push(`    reference: "",`);
  L.push(`    body: "body.glb",`);
  L.push("    parts: [");
  for (const [k, name, cat, pal, tinted, slot] of spec.parts) {
    L.push(`        (key: ${q(k)}, name: ${q(name)}, category: ${q(cat)}, palette: ${q(pal)}, tinted: ${tinted}, slot: ${slot ? `Some(${slot})` : "None"}),`);
  }
  L.push("    ],");
  L.push("    // 이 템플릿의 피부색 묶음 (공용 카탈로그의 같은 이름 묶음보다 먼저)");
  L.push("    palettes: {");
  const pal = (name, list) => L.push(`        ${q(name)}: [${list.map(([nm, hex]) => `(${q(nm)}, ${rgb(hex)})`).join(", ")}],`);
  pal("skin", spec.skinPalette);
  for (const [name, list] of Object.entries(spec.palettes)) pal(name, list);
  pal("cloth", CLOTH);
  L.push("    },");
  L.push(")");
  return `${L.join("\n")}\n`;
}

function rgb(hex) {
  const c = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
  return `(${c.map((x) => n(x)).join(", ")})`;
}

const STARTERS = { human_m: HUMAN, troll: TROLL, dragonkin: DRAGONKIN };
const targets = process.argv.slice(2).length ? process.argv.slice(2) : Object.keys(STARTERS);
const write = (path, text) => {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, text);
  console.log(path);
};
for (const t of targets) {
  const spec = STARTERS[t];
  if (!spec) {
    console.error(`알 수 없는 종족: ${t} (가능: ${Object.keys(STARTERS).join(", ")})`);
    process.exit(1);
  }
  // 기본 차림 한 덩어리 (NPC) — 흰 재질을 기본 색으로 칠한다
  write(join(ROOT, "models", `starter_${t}.model.ron`),
    modelRon(spec, ["body", ...spec.defaults], { title: spec.title, withClips: true, toned: true }));
  const dir = join(ROOT, "models", "starters", t);
  write(join(dir, "body.model.ron"), modelRon(spec, ["body"], { title: `${spec.title} 맨몸`, withClips: true, toned: false }));
  for (const [k] of spec.parts) {
    write(join(dir, `${k}.model.ron`), modelRon(spec, [k], { title: `${spec.title} ${k}`, withClips: false, toned: false }));
  }
  for (const k of EQUIPMENT) {
    write(join(dir, `${k}.model.ron`), modelRon(spec, [k], { title: `${spec.title} 장비 ${k}`, withClips: false, toned: false }));
  }
  write(join(dir, "catalog.ron"), catalogRon(t, spec));
}
// 공용 카탈로그 — 템플릿 목록과 색 묶음
write(join(ROOT, "models", "starters", "catalog.ron"), [
  "// 스타팅 종족 3D 템플릿 공용 카탈로그 — tools/iso_starters_3d.mjs 가 만든다.",
  "(",
  "    version: 1,",
  `    templates: [${Object.keys(STARTERS).map((k) => q(`${k}/catalog.ron`)).join(", ")}],`,
  "    palettes: {",
  `        "skin": [${HUMAN.skinPalette.map(([nm, hex]) => `(${q(nm)}, ${rgb(hex)})`).join(", ")}],`,
  `        "hair": [${[["갈색", "#7e4e30"], ["검정", "#2a2228"], ["금발", "#d8b060"], ["빨강", "#a84236"], ["은색", "#c8c8d4"], ["초록", "#4a8a54"]].map(([nm, hex]) => `(${q(nm)}, ${rgb(hex)})`).join(", ")}],`,
  `        "horn": [${[["흑요석", "#4c4652"], ["상아", "#e8dcc0"], ["청동", "#a87a3a"], ["진홍", "#8a2a2a"]].map(([nm, hex]) => `(${q(nm)}, ${rgb(hex)})`).join(", ")}],`,
  `        "cloth": [${[["기본", "#ffffff"]].map(([nm, hex]) => `(${q(nm)}, ${rgb(hex)})`).join(", ")}],`,
  `        "eye": [${[["기본", "#ffffff"]].map(([nm, hex]) => `(${q(nm)}, ${rgb(hex)})`).join(", ")}],`,
  "    },",
  ")",
  "",
].join("\n"));
