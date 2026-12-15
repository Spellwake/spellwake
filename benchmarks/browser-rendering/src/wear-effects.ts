/**
 * Canonical 3D and 2D wear-and-tear cosmetic engine for Spellwake cards and sleeves.
 *
 * Near Mint (tier "nm") is always bypassed with zero surface or geometry distortion.
 * Higher tiers apply deterministic, seed-driven masks and 3D deformations so a whole
 * deck shares one consistent wear signature while players can reroll their pattern
 * seed in Cosmetics.
 */
import * as THREE from "three";
export {
  applyWear,
  configureWearMap,
  filmWear,
  paperWear,
  wearMapUrl,
  wearShader,
  type WearStock,
  type WearSurface,
} from "./wear-material";
import {
  CARD_CORNER_RADIUS,
  CARD_HEIGHT,
  CARD_WIDTH,
  SLEEVE_HEIGHT,
  SLEEVE_WIDTH,
} from "./card-geometry";

export type WearTierId = "nm" | "lp" | "mp" | "hp" | "dmg" | "unplayable";

export type WearEffectSelection = {
  tier: WearTierId;
  seed?: number | undefined;
};

export type CardWearTierSpec = {
  readonly id: WearTierId;
  readonly label: string;
  readonly wear: number;
  readonly bend: number;
  readonly defaultSeed: number;
};

export type SleeveWearTierSpec = {
  readonly id: WearTierId;
  readonly label: string;
  readonly cornerBend: number;
  readonly grimeHaze: number;
  readonly lipWave: number;
  readonly defaultSeed: number;
};

export const CARD_WEAR_TIERS: readonly CardWearTierSpec[] = [
  { id: "nm", label: "Near Mint", wear: 0, bend: 0, defaultSeed: 0 },
  { id: "lp", label: "Lightly Played", wear: 0.31, bend: 0, defaultSeed: 329 },
  {
    id: "mp",
    label: "Moderately Played",
    wear: 0.5,
    bend: 0,
    defaultSeed: 751,
  },
  {
    id: "hp",
    label: "Heavily Played",
    wear: 0.72,
    bend: 0.28,
    defaultSeed: 456,
  },
  { id: "dmg", label: "Damaged", wear: 0.86, bend: 0.58, defaultSeed: 895 },
  {
    id: "unplayable",
    label: "Unplayable",
    wear: 1.0,
    bend: 1.0,
    defaultSeed: 985,
  },
];

export const SLEEVE_WEAR_TIERS: readonly SleeveWearTierSpec[] = [
  {
    id: "nm",
    label: "Near Mint",
    cornerBend: 0,
    grimeHaze: 0,
    lipWave: 0,
    defaultSeed: 0,
  },
  {
    id: "lp",
    label: "Lightly Played",
    cornerBend: 0.3,
    grimeHaze: 0.12,
    lipWave: 0.2,
    defaultSeed: 141,
  },
  {
    id: "mp",
    label: "Moderately Played",
    cornerBend: 0.54,
    grimeHaze: 0.34,
    lipWave: 0.4,
    defaultSeed: 317,
  },
  {
    id: "hp",
    label: "Heavily Played",
    cornerBend: 0.74,
    grimeHaze: 0.6,
    lipWave: 0.64,
    defaultSeed: 523,
  },
  {
    id: "dmg",
    label: "Damaged",
    cornerBend: 0.86,
    grimeHaze: 0.8,
    lipWave: 0.8,
    defaultSeed: 739,
  },
  {
    id: "unplayable",
    label: "Unplayable",
    cornerBend: 1.0,
    grimeHaze: 1.0,
    lipWave: 1.0,
    defaultSeed: 947,
  },
];

export const WEAR_SEED_MIN = 1;
export const WEAR_SEED_MAX = 999;

export function normalizeWearSeed(
  seed: number | undefined,
  fallback: number,
): number {
  if (seed === undefined || !Number.isFinite(seed)) return fallback;
  const rounded = Math.round(seed);
  if (rounded < WEAR_SEED_MIN || rounded > WEAR_SEED_MAX) return fallback;
  return rounded;
}

export function cardWearTierSpec(tier: WearTierId): CardWearTierSpec {
  return (
    CARD_WEAR_TIERS.find((entry) => entry.id === tier) ?? CARD_WEAR_TIERS[0]!
  );
}

export function sleeveWearTierSpec(tier: WearTierId): SleeveWearTierSpec {
  return (
    SLEEVE_WEAR_TIERS.find((entry) => entry.id === tier) ??
    SLEEVE_WEAR_TIERS[0]!
  );
}

const CARD_OFFSET_Y = -0.028;
const WORN_SLEEVE_W = SLEEVE_WIDTH + 0.06;
const WORN_SLEEVE_H = SLEEVE_HEIGHT + 0.09;
const WORN_SLEEVE_R = 0.085;
const WORN_SLEEVE_HALF_THICK = 0.021;

function mulberry32(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a |= 0;
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function smoothstep(e0: number, e1: number, x: number): number {
  const t = Math.max(0, Math.min(1, (x - e0) / Math.max(1e-6, e1 - e0)));
  return t * t * (3 - 2 * t);
}

function clusterEdge(t: number): number {
  const cosMap = 0.5 - 0.5 * Math.cos(t * Math.PI);
  return t * 0.28 + cosMap * 0.72;
}

function mapGridToRoundedRect(
  u: number,
  v: number,
  w: number,
  h: number,
  r: number,
): [number, number] {
  const x = (u - 0.5) * w;
  const y = (v - 0.5) * h;
  const hw = w / 2 - r;
  const hh = h / 2 - r;
  const ax = Math.abs(x);
  const ay = Math.abs(y);
  if (ax <= hw || ay <= hh) return [x, y];
  const dx = ax - hw;
  const dy = ay - hh;
  const dist = Math.hypot(dx, dy);
  if (dist <= r) return [x, y];
  const maxBox = Math.max(dx, dy);
  const scale = (r * (maxBox / r)) / dist;
  return [Math.sign(x) * (hw + dx * scale), Math.sign(y) * (hh + dy * scale)];
}

// ---------------------------------------------------------------------------
// Seeded crease layout shared by paper shading and the folded mesh
// ---------------------------------------------------------------------------
export type CardWearProfile = {
  seed: number;
  creases: Array<{
    cx: number;
    cy: number;
    angle: number;
    halfLen: number;
    width: number;
    amp: number;
  }>;
  corner: { sx: -1 | 1; sy: -1 | 1 };
};

export function createCardWearProfile(seed: number): CardWearProfile {
  const rand = mulberry32(seed * 7919 + 13);
  const upperBias = rand() > 0.5 ? 0.68 : 0.3;
  const sideBias = rand() > 0.5 ? 0.72 : 0.28;
  const creases = [
    {
      cx: sideBias + (rand() - 0.5) * 0.14,
      cy: upperBias + (rand() - 0.5) * 0.08,
      angle: (sideBias > 0.5 ? 0.55 : -0.55) + (rand() - 0.5) * 0.32,
      halfLen: 0.36 + rand() * 0.12,
      width: 0.025 + rand() * 0.008,
      amp: (rand() > 0.5 ? 1 : -1) * (0.032 + rand() * 0.01),
    },
    {
      cx: 1 - sideBias + (rand() - 0.5) * 0.12,
      cy: 1 - upperBias + (rand() - 0.5) * 0.1,
      angle: (rand() - 0.5) * 0.45,
      halfLen: 0.28 + rand() * 0.1,
      width: 0.022 + rand() * 0.006,
      amp: (rand() > 0.5 ? 1 : -1) * (0.024 + rand() * 0.008),
    },
  ];
  const signs: Array<[-1 | 1, -1 | 1]> = [
    [1, 1],
    [-1, -1],
    [-1, 1],
    [1, -1],
  ];
  for (let i = signs.length - 1; i > 0; i--) {
    const j = Math.floor(rand() * (i + 1));
    const tmp = signs[i]!;
    signs[i] = signs[j]!;
    signs[j] = tmp;
  }
  const [sx, sy] = signs[0]!;
  return { seed, creases, corner: { sx, sy } };
}

export type SleeveCornerHinge = {
  sx: -1 | 1;
  sy: -1 | 1;
  nx: number;
  ny: number;
  arcX: number;
  arcY: number;
  maxFoldRad: number;
  hingeOffset: number;
  gate: number;
  weight: number;
};

export type SleeveWearProfile = {
  seed: number;
  corners: SleeveCornerHinge[];
  lipFreqA: number;
  lipFreqB: number;
  lipPhase: number;
  splitSide: -1 | 1;
  splitStartV: number;
  tearReach: number;
  tearSkew: number;
};

export function createSleeveWearProfile(seed: number): SleeveWearProfile {
  const rand = mulberry32(seed * 6133 + 29);
  const cornerOrder: Array<[-1 | 1, -1 | 1]> =
    rand() > 0.5
      ? [
          [1, 1],
          [-1, -1],
          [-1, 1],
          [1, -1],
        ]
      : [
          [-1, 1],
          [1, -1],
          [1, 1],
          [-1, -1],
        ];

  const corners: SleeveCornerHinge[] = cornerOrder.map(([sx, sy], idx) => {
    const diagAngle = Math.PI * 0.25 + (rand() - 0.5) * 0.16;
    const nx = sx * Math.cos(diagAngle);
    const ny = sy * Math.sin(diagAngle);
    const arcX = sx * (CARD_WIDTH / 2 - CARD_CORNER_RADIUS);
    const arcY = sy * (CARD_HEIGHT / 2 - CARD_CORNER_RADIUS) + CARD_OFFSET_Y;

    return {
      sx,
      sy,
      nx,
      ny,
      arcX,
      arcY,
      maxFoldRad:
        idx === 0
          ? 1.24 + rand() * 0.14
          : idx === 1
            ? 1.06 + rand() * 0.14
            : idx === 2
              ? 0.86 + rand() * 0.12
              : 0.66 + rand() * 0.12,
      // Tight corner-tip hinge placed just past the inner card corner.
      hingeOffset: 0.048 + rand() * 0.022,
      gate: idx === 0 ? 0.04 : idx === 1 ? 0.14 : idx === 2 ? 0.36 : 0.6,
      weight: idx === 0 ? 1.0 : idx === 1 ? 0.88 : idx === 2 ? 0.72 : 0.56,
    };
  });

  return {
    seed,
    corners,
    lipFreqA: 14 + rand() * 5,
    lipFreqB: 25 + rand() * 7,
    lipPhase: rand() * Math.PI * 2,
    splitSide: rand() > 0.5 ? 1 : -1,
    splitStartV: 0.46 + rand() * 0.16,
    tearReach: 0.21 + rand() * 0.05,
    tearSkew: 0.86 + rand() * 0.28,
  };
}

export function evalSleeveCornerFlapDist(
  px: number,
  py: number,
  c: SleeveCornerHinge,
): number {
  const dx = px - c.arcX;
  const dy = py - c.arcY;
  if (dx * c.sx < -0.02 || dy * c.sy < -0.02) return -1;
  return dx * c.nx + dy * c.ny - (CARD_CORNER_RADIUS + c.hingeOffset);
}

export function evalSleeveTearSignedDist(
  u: number,
  v: number,
  profile: SleeveWearProfile,
): number {
  const dx = profile.splitSide > 0 ? 1 - u : u;
  const dy = 1 - v;
  const diag = dx * profile.tearSkew + dy * (2.0 - profile.tearSkew) * 0.82;
  const jag =
    Math.sin(u * 38 + v * 29 + profile.seed) * 0.013 +
    Math.cos(u * 71 - v * 53 + profile.seed * 0.7) * 0.007;
  return profile.tearReach - (diag + jag);
}

function evalSleeveVertex(
  px: number,
  py: number,
  u: number,
  v: number,
  profile: SleeveWearProfile,
  bendStrength: number,
  lipWaveStrength: number,
  zSide: -1 | 1,
  onFaceDownDeck: boolean,
): [number, number, number] {
  let x = px;
  let y = py;
  let z = zSide * WORN_SLEEVE_HALF_THICK;

  if (bendStrength > 0.001) {
    for (const c of profile.corners) {
      const active = Math.pow(smoothstep(c.gate, 1.0, bendStrength), 0.92);
      if (active <= 0) continue;
      const dPast = evalSleeveCornerFlapDist(px, py, c);
      if (dPast <= 0) continue;
      const sharpRamp = smoothstep(0.0, 0.016, dPast);
      const theta = c.maxFoldRad * active * (onFaceDownDeck ? 0.78 : 1.0);
      const effD = dPast * (0.38 + 0.62 * sharpRamp);
      x -= c.nx * (1 - Math.cos(theta)) * effD;
      y -= c.ny * (1 - Math.cos(theta)) * effD;
      z += Math.sin(theta) * effD;
    }
  }

  if (lipWaveStrength > 0.001) {
    const topMask = Math.pow(smoothstep(0.84, 1.0, v), 1.45);
    if (topMask > 0) {
      const wave =
        Math.sin(u * profile.lipFreqA + profile.lipPhase) * 0.025 +
        Math.cos(u * profile.lipFreqB - profile.lipPhase * 0.6) * 0.012;
      if (onFaceDownDeck) {
        if (zSide < 0)
          z -= topMask * (0.012 + Math.max(-0.003, wave)) * lipWaveStrength;
        else
          z +=
            topMask * (0.003 + Math.max(-0.002, wave * 0.25)) * lipWaveStrength;
      } else {
        if (zSide > 0)
          z += topMask * (0.014 + Math.max(-0.004, wave)) * lipWaveStrength;
        else
          z +=
            topMask * (-0.006 + Math.min(0.004, wave * 0.45)) * lipWaveStrength;
      }
    }
  }

  if (bendStrength > 0.78) {
    const splitAmt = smoothstep(0.78, 1.0, bendStrength);
    const onSide = profile.splitSide > 0 ? 1 - u : u;
    const sideMask = Math.pow(
      1 - smoothstep(0.0, 0.12 + splitAmt * 0.12, onSide),
      1.45,
    );
    const splitFloor = profile.splitStartV + (1 - splitAmt) * 0.22;
    const vMask = smoothstep(splitFloor, Math.min(0.98, splitFloor + 0.16), v);
    const peel = sideMask * vMask * splitAmt;
    if (peel > 0.001) {
      if (onFaceDownDeck) {
        z += peel * (zSide < 0 ? -0.11 : 0.006);
        x += profile.splitSide * peel * (zSide < 0 ? 0.032 : 0.01);
      } else {
        z += peel * (zSide > 0 ? 0.12 : -0.065);
        x += profile.splitSide * peel * (zSide > 0 ? 0.038 : 0.018);
      }
    }
  }

  if (bendStrength > 0.92) {
    const tearAmt = smoothstep(0.92, 1.0, bendStrength);
    const td = evalSleeveTearSignedDist(u, v, profile);
    const nearTear =
      Math.exp(-Math.pow((td + 0.04) / 0.055, 2)) * smoothstep(-0.14, 0.02, td);
    if (nearTear > 0.001) {
      if (onFaceDownDeck) {
        z += nearTear * (zSide < 0 ? -0.14 : 0.008) * tearAmt;
        x -= profile.splitSide * nearTear * 0.034 * tearAmt;
        y -= nearTear * 0.034 * tearAmt;
      } else {
        z += nearTear * (zSide > 0 ? 0.14 : -0.075) * tearAmt;
        x -= profile.splitSide * nearTear * 0.038 * tearAmt;
        y -= nearTear * 0.038 * tearAmt;
      }
    }
  }

  return [x, y, z];
}

export type WornSleeveGeometries = {
  frontFilm: THREE.BufferGeometry;
  backFace: THREE.BufferGeometry;
  seam: THREE.BufferGeometry;
  dispose: () => void;
};

/** Build deformed sleeve meshes with tight inward-bent corners, lip wave, seam split, and tear. */
export function createWornSleeveGeometries(
  profile: SleeveWearProfile,
  bend: number,
  lipWave: number,
  onFaceDownDeck = false,
  segX = 44,
  segY = 58,
): WornSleeveGeometries {
  const cols = segX + 1;
  const rows = segY + 1;
  const count = cols * rows;
  const frontPos = new Float32Array(count * 3);
  const backPos = new Float32Array(count * 3);
  const frontUV = new Float32Array(count * 2);
  const backUV = new Float32Array(count * 2);

  for (let iy = 0; iy < rows; iy++) {
    const v = clusterEdge(iy / segY);
    for (let ix = 0; ix < cols; ix++) {
      const u = clusterEdge(ix / segX);
      const idx = iy * cols + ix;
      const [px, py] = mapGridToRoundedRect(
        u,
        v,
        WORN_SLEEVE_W,
        WORN_SLEEVE_H,
        WORN_SLEEVE_R,
      );
      const uPos = px / WORN_SLEEVE_W + 0.5;
      const vPos = py / WORN_SLEEVE_H + 0.5;
      const [fx, fy, fz] = evalSleeveVertex(
        px,
        py,
        uPos,
        vPos,
        profile,
        bend,
        lipWave,
        1,
        onFaceDownDeck,
      );
      const [bx, by, bz] = evalSleeveVertex(
        px,
        py,
        uPos,
        vPos,
        profile,
        bend,
        lipWave,
        -1,
        onFaceDownDeck,
      );
      frontPos[idx * 3] = fx;
      frontPos[idx * 3 + 1] = fy;
      frontPos[idx * 3 + 2] = fz;
      frontUV[idx * 2] = uPos;
      frontUV[idx * 2 + 1] = vPos;

      backPos[idx * 3] = bx;
      backPos[idx * 3 + 1] = by;
      backPos[idx * 3 + 2] = bz;
      backUV[idx * 2] = 1 - uPos;
      backUV[idx * 2 + 1] = vPos;
    }
  }

  const fIdx: number[] = [];
  const bIdx: number[] = [];
  for (let iy = 0; iy < segY; iy++) {
    for (let ix = 0; ix < segX; ix++) {
      const a = iy * cols + ix;
      fIdx.push(a, a + 1, a + cols + 1, a, a + cols + 1, a + cols);
      bIdx.push(a, a + cols + 1, a + 1, a, a + cols, a + cols + 1);
    }
  }

  const frontFilm = new THREE.BufferGeometry();
  frontFilm.setAttribute("position", new THREE.BufferAttribute(frontPos, 3));
  frontFilm.setAttribute("uv", new THREE.BufferAttribute(frontUV, 2));
  frontFilm.setIndex(fIdx);
  frontFilm.computeVertexNormals();

  const backFace = new THREE.BufferGeometry();
  backFace.setAttribute("position", new THREE.BufferAttribute(backPos, 3));
  backFace.setAttribute("uv", new THREE.BufferAttribute(backUV, 2));
  backFace.setIndex(bIdx);
  backFace.computeVertexNormals();

  const perim: Array<{ u: number; v: number }> = [];
  for (let ix = 0; ix <= segX; ix++)
    perim.push({ u: clusterEdge(ix / segX), v: 0 });
  for (let iy = 1; iy <= segY; iy++)
    perim.push({ u: 1, v: clusterEdge(iy / segY) });
  for (let ix = segX - 1; ix >= 0; ix--)
    perim.push({ u: clusterEdge(ix / segX), v: 1 });
  for (let iy = segY - 1; iy >= 0; iy--)
    perim.push({ u: 0, v: clusterEdge(iy / segY) });

  const sVerts = new Float32Array(perim.length * 6);
  for (let i = 0; i < perim.length; i++) {
    const pt = perim[i]!;
    const [px, py] = mapGridToRoundedRect(
      pt.u,
      pt.v,
      WORN_SLEEVE_W,
      WORN_SLEEVE_H,
      WORN_SLEEVE_R,
    );
    const uPos = px / WORN_SLEEVE_W + 0.5;
    const vPos = py / WORN_SLEEVE_H + 0.5;
    const [fx, fy, fz] = evalSleeveVertex(
      px,
      py,
      uPos,
      vPos,
      profile,
      bend,
      lipWave,
      1,
      onFaceDownDeck,
    );
    const [bx, by, bz] = evalSleeveVertex(
      px,
      py,
      uPos,
      vPos,
      profile,
      bend,
      lipWave,
      -1,
      onFaceDownDeck,
    );
    sVerts[i * 6] = fx;
    sVerts[i * 6 + 1] = fy;
    sVerts[i * 6 + 2] = fz;
    sVerts[i * 6 + 3] = bx;
    sVerts[i * 6 + 4] = by;
    sVerts[i * 6 + 5] = bz;
  }

  const splitAmt = smoothstep(0.78, 1.0, bend);
  const tearAmt = smoothstep(0.92, 1.0, bend);
  const splitFloor = profile.splitStartV + (1 - splitAmt) * 0.24;
  const activeIdx: number[] = [];
  for (let i = 0; i < perim.length - 1; i++) {
    const a = perim[i]!;
    const b = perim[i + 1]!;
    if (a.v > 0.995 && b.v > 0.995) continue;
    const midU = (a.u + b.u) * 0.5;
    const midV = (a.v + b.v) * 0.5;
    if (splitAmt > 0.02) {
      const onSplit = profile.splitSide > 0 ? midU > 0.985 : midU < 0.015;
      if (onSplit && midV >= splitFloor) continue;
    }
    if (tearAmt > 0.25 && evalSleeveTearSignedDist(midU, midV, profile) > 0)
      continue;
    const i0 = i * 2;
    activeIdx.push(i0, i0 + 1, i0 + 3, i0, i0 + 3, i0 + 2);
  }
  const seam = new THREE.BufferGeometry();
  seam.setAttribute("position", new THREE.BufferAttribute(sVerts, 3));
  seam.setIndex(activeIdx);
  seam.computeVertexNormals();

  return {
    frontFilm,
    backFace,
    seam,
    dispose: () => {
      frontFilm.dispose();
      backFace.dispose();
      seam.dispose();
    },
  };
}

/** Nested deformable plate for instanced 60-card library/graveyard stack layers. */
export function createNestedSleeveStackPlate(
  profile: SleeveWearProfile,
  bend: number,
  lipWave: number,
  depth = 0.017,
  segX = 20,
  segY = 26,
): THREE.BufferGeometry {
  const halfD = depth * 0.5;
  const cols = segX + 1;
  const rows = segY + 1;
  const gridCount = cols * rows;

  const perim: Array<{ u: number; v: number }> = [];
  for (let ix = 0; ix <= segX; ix++)
    perim.push({ u: clusterEdge(ix / segX), v: 0 });
  for (let iy = 1; iy <= segY; iy++)
    perim.push({ u: 1, v: clusterEdge(iy / segY) });
  for (let ix = segX - 1; ix >= 0; ix--)
    perim.push({ u: clusterEdge(ix / segX), v: 1 });
  for (let iy = segY - 1; iy >= 0; iy--)
    perim.push({ u: 0, v: clusterEdge(iy / segY) });

  const meta: Array<{
    px: number;
    py: number;
    u: number;
    v: number;
    zSign: -1 | 1;
  }> = [];
  const pushFace = (zSign: -1 | 1) => {
    for (let iy = 0; iy < rows; iy++) {
      const v = clusterEdge(iy / segY);
      for (let ix = 0; ix < cols; ix++) {
        const u = clusterEdge(ix / segX);
        const [px, py] = mapGridToRoundedRect(
          u,
          v,
          WORN_SLEEVE_W,
          WORN_SLEEVE_H,
          WORN_SLEEVE_R,
        );
        meta.push({
          px,
          py,
          u: px / WORN_SLEEVE_W + 0.5,
          v: py / WORN_SLEEVE_H + 0.5,
          zSign,
        });
      }
    }
  };
  pushFace(1);
  pushFace(-1);
  for (const pt of perim) {
    const [px, py] = mapGridToRoundedRect(
      pt.u,
      pt.v,
      WORN_SLEEVE_W,
      WORN_SLEEVE_H,
      WORN_SLEEVE_R,
    );
    const uPos = px / WORN_SLEEVE_W + 0.5;
    const vPos = py / WORN_SLEEVE_H + 0.5;
    meta.push({ px, py, u: uPos, v: vPos, zSign: 1 });
    meta.push({ px, py, u: uPos, v: vPos, zSign: -1 });
  }

  const pos = new Float32Array(meta.length * 3);
  for (let i = 0; i < meta.length; i++) {
    const m = meta[i]!;
    let x = m.px;
    let y = m.py;
    let z = m.zSign * halfD;
    if (bend > 0.001) {
      for (const c of profile.corners) {
        const active = Math.pow(smoothstep(c.gate, 1.0, bend), 0.92);
        if (active <= 0) continue;
        const dPast = evalSleeveCornerFlapDist(m.px, m.py, c);
        if (dPast <= 0) continue;
        const sharpRamp = smoothstep(0.0, 0.016, dPast);
        const theta = c.maxFoldRad * active * 0.78;
        const effD = dPast * (0.38 + 0.62 * sharpRamp);
        x -= c.nx * (1 - Math.cos(theta)) * effD;
        y -= c.ny * (1 - Math.cos(theta)) * effD;
        z += Math.sin(theta) * effD;
      }
    }
    if (lipWave > 0.001) {
      const topMask = Math.pow(smoothstep(0.84, 1.0, m.v), 1.45);
      if (topMask > 0) {
        const wave =
          Math.sin(m.u * profile.lipFreqA + profile.lipPhase) * 0.014 +
          Math.cos(m.u * profile.lipFreqB - profile.lipPhase * 0.6) * 0.007;
        z += topMask * wave * lipWave;
      }
    }
    pos[i * 3] = x;
    pos[i * 3 + 1] = y;
    pos[i * 3 + 2] = z;
  }

  const indices: number[] = [];
  for (let iy = 0; iy < segY; iy++) {
    for (let ix = 0; ix < segX; ix++) {
      const a = iy * cols + ix;
      indices.push(a, a + 1, a + cols + 1, a, a + cols + 1, a + cols);
      const b = gridCount + a;
      indices.push(b, b + cols + 1, b + 1, b, b + cols, b + cols + 1);
    }
  }
  const rimBase = gridCount * 2;
  for (let i = 0; i < perim.length - 1; i++) {
    const i0 = rimBase + i * 2;
    indices.push(i0, i0 + 1, i0 + 3, i0, i0 + 3, i0 + 2);
  }

  const geo = new THREE.BufferGeometry();
  geo.setAttribute("position", new THREE.BufferAttribute(pos, 3));
  geo.setIndex(indices);
  geo.computeVertexNormals();
  return geo;
}

/** Subdivided rounded card face with subtle physical 3D bend/warp for higher wear tiers. */
function buildSubdividedCardFace(
  width: number,
  height: number,
  radius: number,
  bend: number,
  profile: CardWearProfile,
  zOffset: number,
  flipBack: boolean,
  segX: number,
  segY: number,
): THREE.BufferGeometry {
  const cols = segX + 1;
  const rows = segY + 1;
  const pos = new Float32Array(cols * rows * 3);
  const uv = new Float32Array(cols * rows * 2);
  const halfW = width * 0.5;
  const halfH = height * 0.5;
  const primary = profile.corner;

  for (let iy = 0; iy < rows; iy++) {
    const v = iy / segY;
    for (let ix = 0; ix < cols; ix++) {
      const u = ix / segX;
      const idx = iy * cols + ix;
      let px = (u - 0.5) * width;
      let py = (v - 0.5) * height;
      const dx = Math.max(0, Math.abs(px) - (halfW - radius));
      const dy = Math.max(0, Math.abs(py) - (halfH - radius));
      const dist = Math.hypot(dx, dy);
      if (dist > radius && dist > 1e-6) {
        const pull = (dist - radius) / dist;
        px -= Math.sign(px) * dx * pull;
        py -= Math.sign(py) * dy * pull;
      }

      let warpZ = 0;
      if (bend > 0.001) {
        // Gentle center arch + folded corner lift so the wear reads clearly in 3D.
        const nx = px / halfW;
        const ny = py / halfH;
        const arch = (1 - nx * nx * 0.65) * Math.cos(ny * 1.45) * 0.045 * bend;
        const cx = nx * primary.sx;
        const cy = ny * primary.sy;
        const corner = Math.max(0, 0.154 - 0.405 * (1 - cx) - 0.56 * (1 - cy));
        const cornerLift = corner * 0.83 * bend;
        warpZ = arch + cornerLift;
        // Bend on the same seeded fold lines as the printed wear on either face.
        for (const cr of profile.creases) {
          const x = u - cr.cx;
          const y = v - cr.cy;
          const ca = Math.cos(cr.angle);
          const sa = Math.sin(cr.angle);
          const along = Math.abs(x * ca + y * sa);
          const across = Math.abs(y * ca - x * sa);
          const taper =
            1 -
            THREE.MathUtils.smoothstep(along, cr.halfLen * 0.65, cr.halfLen);
          warpZ +=
            cr.amp *
            0.76 *
            Math.exp(-across / (cr.width * 0.72)) *
            taper *
            bend;
        }
      }

      pos[idx * 3] = px;
      pos[idx * 3 + 1] = py;
      pos[idx * 3 + 2] = zOffset + warpZ;
      uv[idx * 2] = flipBack ? 1 - (px / width + 0.5) : px / width + 0.5;
      uv[idx * 2 + 1] = py / height + 0.5;
    }
  }

  const indices: number[] = [];
  for (let iy = 0; iy < segY; iy++) {
    for (let ix = 0; ix < segX; ix++) {
      const a = iy * cols + ix;
      if (flipBack) {
        indices.push(a, a + cols + 1, a + 1, a, a + cols, a + cols + 1);
      } else {
        indices.push(a, a + 1, a + cols + 1, a, a + cols + 1, a + cols);
      }
    }
  }

  const geometry = new THREE.BufferGeometry();
  geometry.setAttribute("position", new THREE.BufferAttribute(pos, 3));
  geometry.setAttribute("uv", new THREE.BufferAttribute(uv, 2));
  geometry.setIndex(indices);
  geometry.computeVertexNormals();
  return geometry;
}

/** Match both face grids along the folded perimeter so the paper core remains closed at a grazing angle. */
export function createWearCardGeometry(
  profile: CardWearProfile,
  bend: number,
  halfThickness = 0.0085,
  table = false,
) {
  const x = table ? 36 : bend ? 100 : 28;
  const y = table ? 50 : bend ? 140 : 38;
  const face = (reverse: boolean) =>
    buildSubdividedCardFace(
      CARD_WIDTH,
      CARD_HEIGHT,
      CARD_CORNER_RADIUS,
      bend,
      profile,
      reverse ? -halfThickness : halfThickness,
      reverse,
      x,
      y,
    );
  const front = face(false);
  const back = face(true);
  if (!bend) return { front, back, edge: null };
  const ring: number[] = [];
  const cols = x + 1;
  for (let i = 0; i <= x; i++) ring.push(i);
  for (let j = 1; j <= y; j++) ring.push(j * cols + x);
  for (let i = x - 1; i >= 0; i--) ring.push(y * cols + i);
  for (let j = y - 1; j > 0; j--) ring.push(j * cols);
  const vertices: number[] = [];
  const indices: number[] = [];
  const surfaces = [
    front.getAttribute("position"),
    back.getAttribute("position"),
  ];
  ring.forEach((index, i) => {
    for (const p of surfaces)
      vertices.push(p.getX(index), p.getY(index), p.getZ(index));
    const a = i * 2;
    const b = ((i + 1) % ring.length) * 2;
    indices.push(a, a + 1, b, b, a + 1, b + 1);
  });
  const edge = new THREE.BufferGeometry();
  edge.setAttribute("position", new THREE.Float32BufferAttribute(vertices, 3));
  edge.setIndex(indices);
  edge.computeVertexNormals();
  return { front, back, edge };
}
