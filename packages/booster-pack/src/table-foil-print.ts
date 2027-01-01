import { acquireFoil } from "./foil-fields";
import { SERIAL_TOP } from "./foil-material";
import * as THREE from "three";
import { cleanCardCornerWedges } from "@spellwake/stage-3d/card-corner-cleanup";

export type FoilFinishId =
  | "nonfoil"
  | "traditional"
  | "etched"
  | "galaxy"
  | "surge"
  | "fractured"
  | "halo"
  | "gilded"
  | "neon_ink"
  | "pattern_foil"
  | "double_rainbow"
  | "confetti"
  | "oil_slick"
  | "textured"
  | "raised_foil"
  | "ripple"
  | "first_place"
  | "silver_scroll";

export type NeonInkColor =
  | "blue"
  | "green"
  | "pink"
  | "purple"
  | "red"
  | "yellow"
  | "rainbow"
  | "multicolor";

export type PatternFoilKind =
  | "step_and_compleat"
  | "mana_foil"
  | "dragonscale"
  | "chocobo_track"
  | "singularity"
  | "vault";

export type CardBorderColor =
  "black" | "white" | "silver" | "gold" | "borderless";

export type CardWearTierId =
  | "nm"
  | "lp"
  | "mp"
  | "hp"
  | "dmg"
  | "unplayable";

export const CARD_WEAR_LEVEL: Readonly<Record<CardWearTierId, number>> = {
  nm: 0,
  lp: 0.22,
  mp: 0.48,
  hp: 0.74,
  dmg: 0.92,
  unplayable: 1.0,
};

export function wearTierLevel(tier: CardWearTierId | null | undefined): number {
  if (!tier) return 0;
  return CARD_WEAR_LEVEL[tier] ?? 0;
}

export const STOCK_EDGE_HEX: Readonly<Record<CardBorderColor, number>> = {
  black: 0x181b22,
  white: 0xe5e0d3,
  silver: 0xb2bac6,
  gold: 0xc49c45,
  borderless: 0x181b22,
};

const SHADER_INDEX: Readonly<Record<FoilFinishId, number>> = {
  nonfoil: 0,
  traditional: 1,
  etched: 2,
  galaxy: 3,
  surge: 4,
  fractured: 5,
  halo: 6,
  gilded: 7,
  neon_ink: 8,
  pattern_foil: 9,
  double_rainbow: 10,
  confetti: 11,
  oil_slick: 12,
  textured: 13,
  raised_foil: 14,
  ripple: 15,
  first_place: 16,
  silver_scroll: 17,
};

const PATTERN_INDEX: Readonly<Record<PatternFoilKind, number>> = {
  step_and_compleat: 0,
  mana_foil: 1,
  dragonscale: 2,
  chocobo_track: 3,
  singularity: 4,
  vault: 5,
};

const NEON_RGB: Readonly<Record<NeonInkColor, [number, number, number]>> = {
  blue: [0.06, 0.72, 1.0],
  green: [0.16, 1.0, 0.36],
  pink: [1.0, 0.14, 0.68],
  purple: [0.76, 0.24, 1.0],
  red: [1.0, 0.18, 0.14],
  yellow: [1.0, 0.92, 0.14],
  rainbow: [1.0, 1.0, 1.0],
  multicolor: [1.0, 0.65, 0.25],
};

const BORDER_FILL_HEX: Readonly<Record<CardBorderColor, string>> = {
  black: "#0a0a0c",
  white: "#ede9de",
  silver: "#b8bec8",
  gold: "#c9a24b",
  borderless: "#0a0a0c",
};

const CARD_W = 1.0;
export const CARD_H = 1040 / 745;
const CORNER_R = 0.047;
export const CARD_THICKNESS = 0.011;
export const CARD_BEVEL_THICKNESS = 0.0018;
export const CARD_FACE_Z_OFFSET = CARD_THICKNESS * 0.5 + CARD_BEVEL_THICKNESS + 0.0005;

export const FOIL_VERTEX_SHADER = /* glsl */ `
  varying vec2 vUv;
  varying vec3 vWorldPos;
  varying vec3 vWorldNormal;
  varying vec3 vWorldTangent;
  varying vec3 vWorldBitangent;

  void main() {
    vUv = uv;
    vec4 worldPos = modelMatrix * vec4(position, 1.0);
    vWorldPos = worldPos.xyz;
    mat3 nMat = mat3(modelMatrix);
    vWorldNormal = normalize(nMat * normal);
    vWorldTangent = normalize(nMat * vec3(1.0, 0.0, 0.0));
    vWorldBitangent = normalize(nMat * vec3(0.0, 1.0, 0.0));
    gl_Position = projectionMatrix * viewMatrix * worldPos;
  }
`;

function smoothstep(e0: number, e1: number, x: number): number {
  const t = Math.max(0, Math.min(1, (x - e0) / (e1 - e0)));
  return t * t * (3 - 2 * t);
}

function createCardSilhouetteShape(squareCorners = false, inset = 0): THREE.Shape {
  const hw = CARD_W * 0.5 - inset;
  const hh = CARD_H * 0.5 - inset;
  const shape = new THREE.Shape();
  if (squareCorners) {
    shape.moveTo(-hw, -hh);
    shape.lineTo(hw, -hh);
    shape.lineTo(hw, hh);
    shape.lineTo(-hw, hh);
    shape.closePath();
  } else {
    const r = Math.max(0.004, CORNER_R - inset);
    shape.moveTo(-hw + r, -hh);
    shape.lineTo(hw - r, -hh);
    shape.quadraticCurveTo(hw, -hh, hw, -hh + r);
    shape.lineTo(hw, hh - r);
    shape.quadraticCurveTo(hw, hh, hw - r, hh);
    shape.lineTo(-hw + r, hh);
    shape.quadraticCurveTo(-hw, hh, -hw, hh - r);
    shape.lineTo(-hw, -hh + r);
    shape.quadraticCurveTo(-hw, -hh, -hw + r, -hh);
  }
  return shape;
}

export function createCardGeometry(squareCorners = false): THREE.ShapeGeometry {
  const hw = CARD_W * 0.5;
  const hh = CARD_H * 0.5;
  const shape = createCardSilhouetteShape(squareCorners, 0);

  const geo = new THREE.ShapeGeometry(shape, squareCorners ? 1 : 10);
  const pos = geo.attributes.position;
  if (pos) {
    const uvs = new Float32Array(pos.count * 2);
    for (let i = 0; i < pos.count; i += 1) {
      uvs[i * 2] = (pos.getX(i) + hw) / CARD_W;
      uvs[i * 2 + 1] = (pos.getY(i) + hh) / CARD_H;
    }
    geo.setAttribute("uv", new THREE.BufferAttribute(uvs, 2));
  }
  return geo;
}

/**
 * Physical cardstock core with beveled edges so tilted cards and 180° DFC flips
 * reveal real 3D thickness and corner geometry matching the match renderer.
 */
export function createCardStockGeometry(squareCorners = false): THREE.ExtrudeGeometry {
  const bevelSize = 0.0014;
  const shape = createCardSilhouetteShape(squareCorners, bevelSize);
  const geo = new THREE.ExtrudeGeometry(shape, {
    depth: CARD_THICKNESS,
    bevelEnabled: true,
    bevelThickness: CARD_BEVEL_THICKNESS,
    bevelSize,
    bevelSegments: 2,
    curveSegments: squareCorners ? 1 : 10,
  });
  geo.translate(0, 0, -CARD_THICKNESS * 0.5);
  geo.computeVertexNormals();
  return geo;
}

export type BakedCardMaps = {
  frameConfidence: THREE.Vector2;
  focalPoint: THREE.Vector2;
  cardTex: THREE.CanvasTexture;
  maskTex: THREE.DataTexture;
  normalTex: THREE.DataTexture;
};

function drawSerialPlaque(
  ctx: CanvasRenderingContext2D,
  w: number,
  h: number,
  serialNumber: string,
): void {
  const pw = Math.round(w * 0.32);
  const ph = Math.round(h * 0.064);
  const px = Math.round(w * 0.09);
  const py = Math.round(h * SERIAL_TOP);
  const r = Math.round(ph * 0.16);

  ctx.save();
  // Drop shadow behind plaque for crisp elevation
  ctx.shadowColor = "rgba(0, 0, 0, 0.85)";
  ctx.shadowBlur = Math.round(w * 0.018);
  ctx.beginPath();
  ctx.roundRect(px, py, pw, ph, r);
  ctx.fillStyle = "#06070a";
  ctx.fill();
  ctx.shadowBlur = 0;

  // Metallic 24k gold double-bevel rim
  const rimGrad = ctx.createLinearGradient(px, py, px + pw, py + ph);
  rimGrad.addColorStop(0, "#fff6cf");
  rimGrad.addColorStop(0.45, "#f0bf4c");
  rimGrad.addColorStop(1, "#9f6c18");
  ctx.strokeStyle = rimGrad;
  ctx.lineWidth = Math.max(3, Math.round(w * 0.007));
  ctx.stroke();

  ctx.fillStyle = "#ffe9a8";
  ctx.font = `800 ${Math.round(ph * 0.58)}px "JetBrains Mono", ui-monospace, monospace`;
  ctx.textAlign = "center";
  ctx.textBaseline = "alphabetic";
  const bounds = ctx.measureText(serialNumber);
  const baseline =
    py +
    (ph + bounds.actualBoundingBoxAscent - bounds.actualBoundingBoxDescent) / 2;
  ctx.fillText(serialNumber, px + pw / 2, baseline, pw - 14);
  ctx.restore();
}

/** Stamps other than the approved WUBRG tile use procedural height masks. */
function createPatternFoilTexture(
  kind: Exclude<PatternFoilKind, "mana_foil">,
): THREE.CanvasTexture {
  const size = 512;
  const canvas = document.createElement("canvas");
  canvas.width = size;
  canvas.height = size;
  const ctx = canvas.getContext("2d");
  if (ctx) {
    ctx.clearRect(0, 0, size, size);

    if (kind === "step_and_compleat") {
      // Authentic Phyrexia: All Will Be One diagonal-staggered Phyrexian Phi lattice
      const cols = 4;
      const rows = 4;
      const stepX = size / cols;
      const stepY = size / rows;
      ctx.strokeStyle = "#ffffff";
      ctx.fillStyle = "#ffffff";
      ctx.lineCap = "round";
      for (let r = -1; r <= rows; r += 1) {
        for (let c = -1; c <= cols; c += 1) {
          const cx = (c + (r % 2 === 0 ? 0.25 : 0.75)) * stepX;
          const cy = (r + 0.5) * stepY;
          const rad = stepX * 0.22;
          ctx.save();
          ctx.translate(cx, cy);
          // Outer Phyrexian ring
          ctx.lineWidth = stepX * 0.055;
          ctx.beginPath();
          ctx.arc(0, 0, rad, 0, Math.PI * 2);
          ctx.stroke();
          // Vertical Phyrexian tapered spine cutting cleanly through the ring
          ctx.beginPath();
          ctx.moveTo(0, -rad * 1.72);
          ctx.lineTo(rad * 0.22, -rad * 1.25);
          ctx.lineTo(rad * 0.17, rad * 1.25);
          ctx.lineTo(0, rad * 1.72);
          ctx.lineTo(-rad * 0.17, rad * 1.25);
          ctx.lineTo(-rad * 0.22, -rad * 1.25);
          ctx.closePath();
          ctx.fill();
          ctx.restore();
        }
      }
    } else if (kind === "dragonscale") {
      // Tarkir: Dragonstorm overlapping scalloped dragon scales
      const cols = 6;
      const rows = 8;
      const stepX = size / cols;
      const stepY = size / rows;
      for (let r = -1; r <= rows + 1; r += 1) {
        for (let c = -1; c <= cols + 1; c += 1) {
          const cx = (c + (r % 2 === 0 ? 0 : 0.5)) * stepX;
          const cy = r * stepY;
          const rad = stepX * 0.54;
          const g = ctx.createRadialGradient(
            cx,
            cy - rad * 0.2,
            rad * 0.1,
            cx,
            cy,
            rad,
          );
          g.addColorStop(0, "rgba(255, 224, 150, 0.25)");
          g.addColorStop(0.75, "rgba(255, 238, 190, 0.85)");
          g.addColorStop(1, "rgba(255, 255, 255, 1.0)");
          ctx.strokeStyle = g;
          ctx.lineWidth = stepX * 0.09;
          ctx.beginPath();
          ctx.arc(cx, cy, rad, Math.PI * 0.08, Math.PI * 0.92);
          ctx.stroke();
        }
      }
    } else if (kind === "chocobo_track") {
      // Final Fantasy diagonal alternating 3-toed Chocobo tracks
      const drawFoot = (
        x: number,
        y: number,
        angle: number,
        scale: number,
      ): void => {
        ctx.save();
        ctx.translate(x, y);
        ctx.rotate(angle);
        ctx.fillStyle = "#ffe580";
        ctx.strokeStyle = "#ffe580";
        ctx.lineCap = "round";
        ctx.lineWidth = scale * 0.18;
        // Center toe + angled left/right toes + heel spur
        for (const [tx, ty] of [
          [0, -scale],
          [-scale * 0.72, -scale * 0.62],
          [scale * 0.72, -scale * 0.62],
          [0, scale * 0.58],
        ] as const) {
          ctx.beginPath();
          ctx.moveTo(0, 0);
          ctx.lineTo(tx, ty);
          ctx.stroke();
        }
        ctx.beginPath();
        ctx.arc(0, 0, scale * 0.22, 0, Math.PI * 2);
        ctx.fill();
        ctx.restore();
      };
      for (let i = 0; i < 6; i += 1) {
        const t = i / 6;
        const side = i % 2 === 0 ? -24 : 24;
        const x = (((t * size + side) % size) + size) % size;
        const y = (((t * size - side * 0.7) % size) + size) % size;
        drawFoot(x, y, -Math.PI * 0.25 + (i % 2 === 0 ? -0.14 : 0.14), 24);
        drawFoot(
          (x + size * 0.5) % size,
          (y + size * 0.15) % size,
          -Math.PI * 0.25 + (i % 2 === 0 ? 0.14 : -0.14),
          22,
        );
      }
    } else if (kind === "singularity") {
      // Edge of Eternities gravitational-lens black-hole rings
      const cx = size * 0.5;
      const cy = size * 0.34;
      for (let i = 1; i <= 18; i += 1) {
        const rad = i * 16;
        const mix = Math.min(1, i / 18);
        ctx.strokeStyle = `rgba(${Math.round(mix * 255)}, ${Math.round(140 + mix * 80)}, ${Math.round(255 - mix * 180)}, ${0.22 + (1 - mix) * 0.72})`;
        ctx.lineWidth = i === 6 ? 7 : 3;
        ctx.beginPath();
        ctx.ellipse(cx, cy, rad * 1.12, rad * 0.82, -0.35, 0, Math.PI * 2);
        ctx.stroke();
      }
    } else {
      // Shattered Gold Vault filigree prism diamonds
      const step = size / 4;
      ctx.strokeStyle = "#ffe89a";
      for (let r = -1; r <= 4; r += 1) {
        for (let c = -1; c <= 4; c += 1) {
          const cx = c * step + step * 0.5;
          const cy = r * step + step * 0.5;
          ctx.lineWidth = 4;
          ctx.beginPath();
          ctx.moveTo(cx, cy - step * 0.46);
          ctx.lineTo(cx + step * 0.46, cy);
          ctx.lineTo(cx, cy + step * 0.46);
          ctx.lineTo(cx - step * 0.46, cy);
          ctx.closePath();
          ctx.stroke();
          ctx.lineWidth = 2;
          ctx.beginPath();
          ctx.moveTo(cx, cy - step * 0.22);
          ctx.lineTo(cx + step * 0.22, cy);
          ctx.lineTo(cx, cy + step * 0.22);
          ctx.lineTo(cx - step * 0.22, cy);
          ctx.closePath();
          ctx.stroke();
        }
      }
    }
  }

  const tex = new THREE.CanvasTexture(canvas);
  tex.wrapS =
    kind === "singularity" ? THREE.ClampToEdgeWrapping : THREE.RepeatWrapping;
  tex.wrapT =
    kind === "singularity" ? THREE.ClampToEdgeWrapping : THREE.RepeatWrapping;
  tex.minFilter = THREE.LinearMipmapLinearFilter;
  tex.magFilter = THREE.LinearFilter;
  tex.needsUpdate = true;
  return tex;
}

interface BakedCpuMaps {
  frameConfidence: THREE.Vector2;
  focalPoint: THREE.Vector2;
  albedoCanvas: HTMLCanvasElement;
  maskBytes: Uint8Array;
  normalBytes: Uint8Array;
  w: number;
  h: number;
}

const MAX_BAKED_CPU_CACHE = 32;
export const bakedCpuCache = new Map<string, BakedCpuMaps>();

export function buildTexturesFromCpuMaps(
  cpu: BakedCpuMaps,
  maxAnisotropy: number,
): BakedCardMaps {
  const cardTex = new THREE.CanvasTexture(cpu.albedoCanvas);
  // Keep raw sRGB bytes and linearize explicitly in FOIL_FRAGMENT_SHADER.
  cardTex.colorSpace = THREE.NoColorSpace;
  cardTex.anisotropy = Math.min(8, maxAnisotropy);
  cardTex.minFilter = THREE.LinearMipmapLinearFilter;
  cardTex.magFilter = THREE.LinearFilter;
  cardTex.needsUpdate = true;

  const maskTex = new THREE.DataTexture(
    cpu.maskBytes,
    cpu.w,
    cpu.h,
    THREE.RGBAFormat,
  );
  maskTex.minFilter = THREE.LinearFilter;
  maskTex.magFilter = THREE.LinearFilter;
  maskTex.needsUpdate = true;

  const normalTex = new THREE.DataTexture(
    cpu.normalBytes,
    cpu.w,
    cpu.h,
    THREE.RGBAFormat,
  );
  normalTex.minFilter = THREE.LinearFilter;
  normalTex.magFilter = THREE.LinearFilter;
  normalTex.needsUpdate = true;

  return {
    cardTex,
    maskTex,
    normalTex,
    frameConfidence: cpu.frameConfidence,
    focalPoint: cpu.focalPoint,
  };
}

export function buildCardTextures(
  img: HTMLImageElement | HTMLCanvasElement,
  maxAnisotropy: number,
  borderColor: CardBorderColor,
  serialNumber: string | null | undefined,
  cacheKey?: string,
): BakedCardMaps {
  if (cacheKey) {
    const cached = bakedCpuCache.get(cacheKey);
    if (cached) {
      bakedCpuCache.delete(cacheKey);
      bakedCpuCache.set(cacheKey, cached);
      return buildTexturesFromCpuMaps(cached, maxAnisotropy);
    }
  }
  const srcW = ("naturalWidth" in img && img.naturalWidth) || img.width;
  const srcH = ("naturalHeight" in img && img.naturalHeight) || img.height;
  const scale = Math.min(1, 520 / Math.max(1, srcH));
  const w = Math.max(64, Math.round(srcW * scale));
  const h = Math.max(90, Math.round(srcH * scale));
  const borderFill = BORDER_FILL_HEX[borderColor];

  const albedoCanvas = document.createElement("canvas");
  albedoCanvas.width = srcW;
  albedoCanvas.height = srcH;
  const aCtx = albedoCanvas.getContext("2d", { willReadFrequently: true });
  if (aCtx) {
    aCtx.fillStyle = borderFill;
    aCtx.fillRect(0, 0, srcW, srcH);
    aCtx.drawImage(img, 0, 0, srcW, srcH);
    cleanCardCornerWedges(aCtx, srcW, srcH);
    if (borderColor !== "black" && borderColor !== "borderless") {
      // Paint a crisp printed outer frame in the requested border pigment (white/silver/gold)
      // so special borders remain visibly distinct even on standard black-bordered Scryfall scans.
      const strokeW = Math.max(8, Math.round(srcW * 0.036));
      aCtx.save();
      aCtx.strokeStyle = borderFill;
      aCtx.lineWidth = strokeW * 2;
      aCtx.strokeRect(0, 0, srcW, srcH);
      aCtx.restore();
    }
    if (serialNumber) {
      drawSerialPlaque(aCtx, srcW, srcH, serialNumber);
    }
  }
  const work = document.createElement("canvas");
  work.width = w;
  work.height = h;
  const wCtx = work.getContext("2d", { willReadFrequently: true });
  if (!wCtx) throw new Error("2d context unavailable");
  wCtx.fillStyle = borderFill;
  wCtx.fillRect(0, 0, w, h);
  wCtx.drawImage(albedoCanvas, 0, 0, w, h);
  const src = wCtx.getImageData(0, 0, w, h).data;

  const lumaArr = new Float32Array(w * h);
  for (let i = 0; i < w * h; i += 1) {
    const idx = i * 4;
    lumaArr[i] =
      (0.2126 * (src[idx] ?? 0) +
        0.7152 * (src[idx + 1] ?? 0) +
        0.0722 * (src[idx + 2] ?? 0)) /
      255;
  }

  // Detect an actual printed M15+/UB holographic security stamp at bottom-center
  // by comparing the tight stamp band (v = 0.927..0.937) against its immediate
  // left and right flanking border segments on the same scanlines.
  // Plain commons/uncommons, pre-M15 borders, and light full-art bottoms have
  // uniform luma across center & flanks (diff ~0.00-0.03), whereas real printed
  // foil stamps form a bright metallic island centered between darker flanks
  // (center ~0.60, diff ~0.45-0.58).
  const boxMeanLuma = (
    u0: number,
    u1: number,
    v0: number,
    v1: number,
  ): number => {
    const x0 = Math.max(0, Math.floor(u0 * w));
    const x1 = Math.min(w - 1, Math.floor(u1 * w));
    const y0 = Math.max(0, Math.floor(v0 * h));
    const y1 = Math.min(h - 1, Math.floor(v1 * h));
    let sum = 0;
    let count = 0;
    for (let y = y0; y <= y1; y += 1) {
      for (let x = x0; x <= x1; x += 1) {
        sum += lumaArr[y * w + x] ?? 0;
        count += 1;
      }
    }
    return sum / Math.max(1, count);
  };
  const stampCenterLuma = boxMeanLuma(0.478, 0.522, 0.927, 0.937);
  const stampLeftFlankLuma = boxMeanLuma(0.39, 0.43, 0.927, 0.937);
  const stampRightFlankLuma = boxMeanLuma(0.57, 0.61, 0.927, 0.937);
  const hasHoloStamp =
    stampCenterLuma > 0.24 &&
    stampCenterLuma - stampLeftFlankLuma > 0.14 &&
    stampCenterLuma - stampRightFlankLuma > 0.14;

  // Estimate the focal point from strong artwork contours, and look for
  // coherent horizontal keylines above and below a standard type bar.
  let focusX = 0,
    focusY = 0,
    weight = 0;
  let upperEdge = 0,
    lowerEdge = 0,
    landUpper = 0,
    landLower = 0;
  const maskBytes = new Uint8Array(w * h * 4);
  const normalBytes = new Uint8Array(w * h * 4);

  for (let y = 0; y < h; y += 1) {
    let rowContrast = 0;
    const vTop = (y + 0.5) / h;
    const dstY = h - 1 - y;
    const ym1 = Math.max(0, y - 1);
    const yp1 = Math.min(h - 1, y + 1);

    for (let x = 0; x < w; x += 1) {
      const u = (x + 0.5) / w;
      const xm1 = Math.max(0, x - 1);
      const xp1 = Math.min(w - 1, x + 1);

      const tl = lumaArr[ym1 * w + xm1] ?? 0;
      const tc = lumaArr[ym1 * w + x] ?? 0;
      const tr = lumaArr[ym1 * w + xp1] ?? 0;
      const ml = lumaArr[y * w + xm1] ?? 0;
      const mc = lumaArr[y * w + x] ?? 0;
      const mr = lumaArr[y * w + xp1] ?? 0;
      const bl = lumaArr[yp1 * w + xm1] ?? 0;
      const bc = lumaArr[yp1 * w + x] ?? 0;
      const br = lumaArr[yp1 * w + xp1] ?? 0;

      const gx = -tl + tr - 2 * ml + 2 * mr - bl + br;
      const gy = -tl - 2 * tc - tr + bl + 2 * bc + br;
      const mag = Math.min(1, Math.sqrt(gx * gx + gy * gy) * 1.45);
      if (u > 0.1 && u < 0.9) {
        rowContrast += gy;
        if (vTop > 0.15 && vTop < 0.34) {
          const edgeWeight = mag * mag;
          focusX += u * edgeWeight;
          focusY += vTop * edgeWeight;
          weight += edgeWeight;
        }
      }
      const nx = Math.max(-1, Math.min(1, gx * 1.65));
      const ny = Math.max(-1, Math.min(1, -gy * 1.65));
      const grain =
        (((x * 374761393 + y * 668265263) ^ (x * y)) >>> 0) / 4294967295;

      const darkStroke = 1 - smoothstep(0.06, 0.24, mc);
      const sharpStroke = smoothstep(0.16, 0.42, mag);
      const textProtectM = darkStroke * sharpStroke;

      let holoM = 0;
      if (hasHoloStamp) {
        const dx = (u - 0.5) / 0.047;
        const dy = (vTop - 0.93) / 0.0185;
        holoM = 1 - smoothstep(0.76, 1.04, dx * dx + dy * dy);
      }

      const dstIdx = (dstY * w + x) * 4;
      maskBytes[dstIdx + 2] = Math.round(textProtectM * 255);
      maskBytes[dstIdx + 3] = Math.round(holoM * 255);

      normalBytes[dstIdx] = Math.round((nx * 0.5 + 0.5) * 255);
      normalBytes[dstIdx + 1] = Math.round((ny * 0.5 + 0.5) * 255);
      normalBytes[dstIdx + 2] = Math.round(mag * 255);
      normalBytes[dstIdx + 3] = Math.round(grain * 255);
    }
    const contrast = Math.abs(rowContrast) / (4 * w * 0.8);
    if (vTop > 0.535 && vTop < 0.58) upperEdge = Math.max(upperEdge, contrast);
    if (vTop > 0.596 && vTop < 0.647) lowerEdge = Math.max(lowerEdge, contrast);
    if (vTop > 0.795 && vTop < 0.842) landUpper = Math.max(landUpper, contrast);
    if (vTop > 0.855 && vTop < 0.902) landLower = Math.max(landLower, contrast);
  }
  const standard = smoothstep(0.05, 0.18, Math.min(upperEdge, lowerEdge));
  // A full-art land moves the type bar to the bottom of the illustration.
  const land =
    (1 - standard) * smoothstep(0.1, 0.24, Math.min(landUpper, landLower));
  const frameConfidence = new THREE.Vector2(standard, land);
  const focalPoint =
    weight > 0
      ? new THREE.Vector2(focusX / weight, focusY / weight)
      : new THREE.Vector2(0.5, 0.245);

  const cpu: BakedCpuMaps = {
    albedoCanvas,
    maskBytes,
    normalBytes,
    w,
    h,
    frameConfidence,
    focalPoint,
  };
  if (cacheKey) {
    if (bakedCpuCache.size >= MAX_BAKED_CPU_CACHE) {
      const oldest = bakedCpuCache.keys().next().value;
      // A live texture may still reference the canvas when its cache entry expires.
      if (oldest !== undefined) bakedCpuCache.delete(oldest);
    }
    bakedCpuCache.set(cacheKey, cpu);
  }
  return buildTexturesFromCpuMaps(cpu, maxAnisotropy);
}

export type FoilCardHandle = {
  setUrl: (url: string) => void;
  setFinish: (
    finish: FoilFinishId,
    extra?: { neonColor?: NeonInkColor; patternKind?: PatternFoilKind },
  ) => void;
  setPointer: (x: number, y: number, hovering: boolean) => void;
  dispose: () => void;
};

export type PhysicalMenuCardHandle = FoilCardHandle & {
  /** Update the optional back-face printing URL for double-faced cards. */
  setBackUrl: (backUrl: string | null) => void;
  /** Apply a physical 3D Y-axis flip angle (rad) and clearance lift (`liftZ`). */
  setFlipPose: (angleRad: number, liftZ?: number) => void;
  /** Update reduced-motion state live without remounting the pooled stage. */
  setReducedMotion: (reducedMotion: boolean) => void;
  /** Update physical cardstock wear tier/seed live without remounting. */
  setWear: (wearTier?: CardWearTierId | null, wearSeed?: number) => void;
};

const BORDER_TINT_VEC: Readonly<
  Record<CardBorderColor, [number, number, number]>
> = {
  black: [0.85, 0.9, 1.0],
  white: [1.0, 0.98, 0.92],
  silver: [0.88, 0.93, 1.0],
  gold: [1.0, 0.84, 0.42],
  borderless: [0.92, 0.95, 1.0],
};

export type OriginalFoilFrame = "add-star" | "printed-star" | "custom-star" | null;

export function frameIndex(frame: OriginalFoilFrame | undefined) {
  if (frame === "custom-star") return 3;
  return frame === "add-star" ? 1 : frame === "printed-star" ? 2 : 0;
}

export function createUniforms() {
  return {
    uCardTex: { value: null as THREE.Texture | null },
    uMaskTex: { value: null as THREE.Texture | null },
    uNormalTex: { value: null as THREE.Texture | null },
    uField: { value: null as THREE.Texture | null },
    uSpectrum: { value: null as THREE.Texture | null },
    uPatternTex: { value: null as THREE.Texture | null },
    uFinish: { value: 0 },
    uTiltX: { value: 0 },
    uTiltY: { value: 0 },
    uLight1: { value: new THREE.Vector3(1.5, 2.2, 2.8) },
    uLight2: { value: new THREE.Vector3(-2.1, 1.4, 2.2) },
    uNeonColor: { value: new THREE.Vector3() },
    uNeonRainbow: { value: 0 },
    uPatternKind: { value: 0 },
    uBorderTint: { value: new THREE.Vector3() },
    uHasSerial: { value: 0 },
    uOriginalFrame: { value: 0 },
    uFrameConfidence: { value: new THREE.Vector2() },
    uFocalPoint: { value: new THREE.Vector2() },
    uWearLevel: { value: 0 },
    uWearSeed: { value: 0 },
  };
}

export type Uniforms = ReturnType<typeof createUniforms>;
export type FoilMaps = Awaited<ReturnType<typeof acquireFoil>>;
const patterns = new Map<PatternFoilKind, THREE.Texture>();

export function bindCard(
  uniforms: Uniforms,
  baked: BakedCardMaps,
  border: CardBorderColor,
  serial?: string | null,
) {
  uniforms.uCardTex.value = baked.cardTex;
  uniforms.uMaskTex.value = baked.maskTex;
  uniforms.uNormalTex.value = baked.normalTex;
  uniforms.uFrameConfidence.value.copy(baked.frameConfidence);
  uniforms.uFocalPoint.value.copy(baked.focalPoint);
  uniforms.uBorderTint.value.set(...BORDER_TINT_VEC[border]);
  uniforms.uHasSerial.value = serial ? 1 : 0;
}

export function bindFinish(
  uniforms: Uniforms,
  maps: FoilMaps | null,
  finish: FoilFinishId,
  neon: NeonInkColor,
  pattern: PatternFoilKind,
) {
  uniforms.uFinish.value = maps ? SHADER_INDEX[finish] : 0;
  uniforms.uField.value = maps?.plate ?? null;
  uniforms.uSpectrum.value = maps?.lut ?? null;
  uniforms.uNeonColor.value.set(...NEON_RGB[neon]);
  uniforms.uNeonRainbow.value =
    neon === "rainbow" || neon === "multicolor" ? 1 : 0;
  uniforms.uPatternKind.value = PATTERN_INDEX[pattern];
  uniforms.uPatternTex.value = maps?.tile ?? null;
  if (maps && finish === "pattern_foil" && pattern !== "mana_foil") {
    let tile = patterns.get(pattern);
    if (!tile) {
      tile = createPatternFoilTexture(pattern);
      patterns.set(pattern, tile);
    }
    uniforms.uPatternTex.value = tile;
  }
}

export function loadFinish(finish: FoilFinishId, pattern: PatternFoilKind, acquire = acquireFoil) {
  if (finish === "nonfoil") return null;
  return acquire(
    finish,
    finish === "pattern_foil" && pattern === "mana_foil",
  );
}

/** Match print metadata uses the same treatment vocabulary as the card inspector. */
export type TablePrint = {
  finish: FoilFinishId;
  neonColor?: NeonInkColor;
  patternKind?: PatternFoilKind;
  borderColor?: CardBorderColor;
  originalFrame?: OriginalFoilFrame;
  squareCorners?: boolean | undefined;
  serialNumber?: string | null | undefined;
};

// Cards with the same front share the CPU mask calculation and GPU textures
// while visible. A foil field belongs to the finish, not the face image.
type TableMaps = { users: number; baked: BakedCardMaps };
const tablePrints = new WeakMap<THREE.Texture, Map<string, TableMaps>>();

export async function acquireTablePrint(
  texture: THREE.Texture,
  print: TablePrint,
  signal: AbortSignal,
  { acquire = acquireFoil, lighting = "table" }: {
    acquire?: typeof acquireFoil;
    lighting?: "table" | "stage";
  } = {},
) {
  const pattern = print.patternKind ?? "mana_foil";
  const maps = await loadFinish(print.finish, pattern, acquire);
  if (!maps) throw new Error("Expected a foil printing");
  try {
    // The pile may already have changed while the finish was loading.
    signal.throwIfAborted();
    const uniforms = createUniforms();
    uniforms.uOriginalFrame.value = frameIndex(print.originalFrame);
    bindFinish(uniforms, maps, print.finish, print.neonColor ?? "pink", pattern);
    // The stage faces +Z. Table cards lie flat with their fronts facing +Y.
    if (lighting === "table") {
      uniforms.uLight1.value.set(1.5, 2.8, -2.2);
      uniforms.uLight2.value.set(-2.1, 2.2, -1.4);
    }
    const border = print.borderColor ?? "black";
    const serial = print.serialNumber ?? null;
    const variantKey = `${border}|${serial ?? ""}`;
    const variants = tablePrints.get(texture) ?? new Map<string, TableMaps>();
    let entry = variants.get(variantKey);
    if (!entry) {
      const image: unknown = texture.image;
      if (!(image instanceof HTMLImageElement || image instanceof HTMLCanvasElement)) {
        throw new Error("Expected a decoded printing image");
      }
      entry = {
        users: 0,
        baked: buildCardTextures(image, texture.anisotropy, border, serial),
      };
      variants.set(variantKey, entry);
      tablePrints.set(texture, variants);
    }
    entry.users++;
    bindCard(uniforms, entry.baked, border, serial);
    return {
      uniforms,
      release() {
        maps.release();
        if (--entry.users > 0) return;
        variants.delete(variantKey);
        entry.baked.cardTex.dispose();
        entry.baked.maskTex.dispose();
        entry.baked.normalTex.dispose();
      },
    };
  } catch (error) {
    maps.release();
    throw error;
  }
}

