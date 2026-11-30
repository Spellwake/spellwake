import * as THREE from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { RoomEnvironment } from "three/addons/environments/RoomEnvironment.js";
import {
  CARD_HEIGHT,
  CARD_THICKNESS_SCALE,
  CARD_WIDTH,
  SLEEVE_CORNER_RADIUS,
  SLEEVE_HEIGHT,
  SLEEVE_WIDTH,
  createCardSilhouette,
  createCardStockGeometry,
  createMappedFaceGeometry,
  createPressedSleeveSeam,
} from "spellwake-renderer-benchmark/card-geometry";
import { createMatteSleeveMicroMaps } from "./micro-detail-maps";

export type Sleeve3DFinishKind =
  | "midnight-default-matte"
  | "midnight-default-gloss"
  | "charcoal-default-matte"
  | "charcoal-default-gloss"
  | "solid-color-matte"
  | "solid-color-gloss"
  | "ruby-mirror-gloss"
  | "emerald-dual-matte"
  | "gunmetal-brass"
  | "prismatic-holo"
  | "gilded-foil-obsidian"
  | "clear-rigid-toploader"
  | "bare-card";

export type CardBack3DStyle =
  | "spellwake-midnight-default"
  | "spellwake-gilded-store"
  | "classic-magic";

export type Sleeve3DCameraPreset = "back" | "front" | "top-edge" | "side";

export type CosmeticSleeve3DSpec = {
  id: string;
  name: string;
  category:
    | "Free Default"
    | "Classic Color Sleeve"
    | "Store Sleeve"
    | "Store Card Back"
    | "Free Default Back";
  price: string;
  finishKind: Sleeve3DFinishKind;
  solidHex?: number | undefined;
  textureUrl?: string | undefined;
  defaultBackStyle?: CardBack3DStyle | undefined;
  notes: string;
};

export type MountCosmeticSleeve3DOptions = {
  container: HTMLElement;
  spec: CosmeticSleeve3DSpec;
  cardFaceUrl: string;
  cardBackStyle: CardBack3DStyle;
  magicBackUrl: string;
  cameraPreset: Sleeve3DCameraPreset;
  autoRotate: boolean;
  height: number;
};

export type CosmeticSleeve3DHandle = {
  setCameraPreset(preset: Sleeve3DCameraPreset): void;
  setAutoRotate(enabled: boolean): void;
  dispose(): void;
};

/**
 * Shared dynamic world-light & card-tangent uniforms updated every frame in `animate()`
 * so reflections, diffraction rainbows, and metallic micro-flake sparkles genuinely sweep
 * and react to the 3D room lighting as you drag, tilt, or rotate the card/sleeve!
 */
type DynamicFoilUniforms = {
  uViewL1: { value: THREE.Vector3 };
  uViewL2: { value: THREE.Vector3 };
  uViewL3: { value: THREE.Vector3 };
  uViewT: { value: THREE.Vector3 };
  uViewB: { value: THREE.Vector3 };
};

/**
 * Exact canonical Spellwake gold logo (`logo.svg`, viewBox 0 0 60 70).
 */
const CANONICAL_UPPER_RIGHT_PATH =
  "M35.7 4.3 C32.5 9.3 30.8 12.5 31.6 17 C31.7 22.1 37.8 25.3 44 28.7 C50.4 31.9 52.8 34.3 51.8 40.1 C51.4 46.4 46.2 51.5 37.5 56.7 C41.2 51.9 43.6 46.7 41.3 41.7 C39.7 38.3 35.8 36.3 29.8 33.2 C23.9 29.7 20.2 26.2 20.3 20.8 C20.2 14.5 25.5 10 35.7 4.3 Z";
const CANONICAL_UPPER_HIGHLIGHT_A =
  "M35.7 4.3 C25.5 10 20.2 14.5 20.3 20.8 C20.2 26.2 23.9 29.7 29.8 33.2 L33.7 35.1 C26.1 29.6 21.7 26.4 21.5 21.1 C21.2 15.2 26.9 10.2 35.7 4.3 Z";
const CANONICAL_UPPER_HIGHLIGHT_B =
  "M44 28.7 C50.4 31.9 52.8 34.3 51.8 40.1 C51.4 46.4 46.2 51.5 37.5 56.7 C45.6 50.7 50.2 45.9 50.7 40.1 C51.1 34.7 48.7 32.1 44 28.7 Z";
const CANONICAL_LOWER_LEFT_PATH =
  "M18.1 16.9 C12.9 21.3 5.8 28.2 6.1 34 C6.1 40.6 13.4 43.4 20.5 46.8 C27.1 50.3 29.4 53.5 22.2 65.1 C29.7 61 36.7 55.8 36.2 48.4 C35.8 42.3 30 39.9 23.4 36 C14.7 30.9 12.4 26.8 18.1 16.9 Z";
const CANONICAL_LOWER_HIGHLIGHT =
  "M18.1 16.9 C12.7 23.2 8.5 28.4 7.7 33.5 C6.7 37.8 8.8 40.5 12.6 42.7 C7.4 40.2 5.6 37.4 6.1 34 C5.8 28.2 12.9 21.3 18.1 16.9 Z";

function drawCanonicalSpellwakeLogo(
  ctx: CanvasRenderingContext2D,
  cx: number,
  cy: number,
  scale: number,
  asMask = false,
  maskFill = "#ffffff",
): void {
  ctx.save();
  ctx.translate(cx, cy);
  ctx.scale(scale, scale);
  ctx.translate(-30, -35);

  const upperMain = new Path2D(CANONICAL_UPPER_RIGHT_PATH);
  const lowerMain = new Path2D(CANONICAL_LOWER_LEFT_PATH);

  if (asMask) {
    ctx.fillStyle = maskFill;
    ctx.fill(upperMain, "evenodd");
    ctx.fill(lowerMain, "evenodd");
    ctx.restore();
    return;
  }

  const upperGrad = ctx.createLinearGradient(23, 7, 47, 53);
  upperGrad.addColorStop(0, "#ffd686");
  upperGrad.addColorStop(0.4, "#ffbd5f");
  upperGrad.addColorStop(0.75, "#ef9c3c");
  upperGrad.addColorStop(1, "#dc973b");
  ctx.fillStyle = upperGrad;
  ctx.fill(upperMain, "evenodd");

  const upperHiGrad = ctx.createLinearGradient(24, 8, 34, 35);
  upperHiGrad.addColorStop(0, "rgba(255, 241, 188, 0.78)");
  upperHiGrad.addColorStop(1, "rgba(255, 232, 162, 0.2)");
  ctx.fillStyle = upperHiGrad;
  ctx.fill(new Path2D(CANONICAL_UPPER_HIGHLIGHT_A));

  ctx.fillStyle = "rgba(255, 212, 127, 0.5)";
  ctx.fill(new Path2D(CANONICAL_UPPER_HIGHLIGHT_B));

  const lowerGrad = ctx.createLinearGradient(10, 19, 29, 59);
  lowerGrad.addColorStop(0, "#ffd98e");
  lowerGrad.addColorStop(0.34, "#f5b256");
  lowerGrad.addColorStop(0.66, "#ef9c3e");
  lowerGrad.addColorStop(1, "#d8822a");
  ctx.fillStyle = lowerGrad;
  ctx.fill(lowerMain, "evenodd");

  ctx.fillStyle = "rgba(255, 233, 171, 0.55)";
  ctx.fill(new Path2D(CANONICAL_LOWER_HIGHLIGHT));

  ctx.restore();
}

function createSpellwakeMidnightDefaultTexture(): {
  albedo: THREE.CanvasTexture;
  metallicMask: THREE.CanvasTexture;
  roughnessMask: THREE.CanvasTexture;
} {
  const w = 1024;
  const h = 1430;
  const c = document.createElement("canvas");
  c.width = w;
  c.height = h;
  const ctx = c.getContext("2d")!;

  const m = document.createElement("canvas");
  m.width = w;
  m.height = h;
  const mctx = m.getContext("2d")!;
  mctx.fillStyle = "#080808";
  mctx.fillRect(0, 0, w, h);

  const r = document.createElement("canvas");
  r.width = w;
  r.height = h;
  const rctx = r.getContext("2d")!;
  rctx.fillStyle = "#a8a8a8";
  rctx.fillRect(0, 0, w, h);

  const bg = ctx.createRadialGradient(
    w * 0.5,
    h * 0.48,
    90,
    w * 0.5,
    h * 0.5,
    h * 0.68,
  );
  bg.addColorStop(0, "#1c2944");
  bg.addColorStop(0.62, "#131d32");
  bg.addColorStop(1, "#0d1424");
  ctx.fillStyle = bg;
  ctx.fillRect(0, 0, w, h);

  const pad = 34;
  const radius = 34;
  ctx.strokeStyle = "rgba(205, 166, 94, 0.55)";
  ctx.lineWidth = 4;
  ctx.beginPath();
  ctx.roundRect(pad, pad, w - pad * 2, h - pad * 2, radius);
  ctx.stroke();

  ctx.strokeStyle = "rgba(116, 132, 162, 0.34)";
  ctx.lineWidth = 2;
  ctx.beginPath();
  ctx.roundRect(pad + 14, pad + 14, w - (pad + 14) * 2, h - (pad + 14) * 2, 26);
  ctx.stroke();

  mctx.strokeStyle = "#808080";
  mctx.lineWidth = 5;
  mctx.beginPath();
  mctx.roundRect(pad, pad, w - pad * 2, h - pad * 2, radius);
  mctx.stroke();

  drawCanonicalSpellwakeLogo(ctx, w / 2, h / 2, 7.2, false);
  drawCanonicalSpellwakeLogo(mctx, w / 2, h / 2, 7.2, true, "#c8c8c8");
  drawCanonicalSpellwakeLogo(rctx, w / 2, h / 2, 7.2, true, "#4a4a4a");

  const albedo = new THREE.CanvasTexture(c);
  albedo.colorSpace = THREE.SRGBColorSpace;
  albedo.anisotropy = 8;
  const metallicMask = new THREE.CanvasTexture(m);
  metallicMask.colorSpace = THREE.NoColorSpace;
  const roughnessMask = new THREE.CanvasTexture(r);
  roughnessMask.colorSpace = THREE.NoColorSpace;
  return { albedo, metallicMask, roughnessMask };
}

function createSpellwakeGildedStoreBackTexture(): {
  albedo: THREE.CanvasTexture;
  metallicMask: THREE.CanvasTexture;
  roughnessMask: THREE.CanvasTexture;
} {
  const w = 1024;
  const h = 1430;
  const c = document.createElement("canvas");
  c.width = w;
  c.height = h;
  const ctx = c.getContext("2d")!;

  const m = document.createElement("canvas");
  m.width = w;
  m.height = h;
  const mctx = m.getContext("2d")!;
  mctx.fillStyle = "#060606";
  mctx.fillRect(0, 0, w, h);

  const r = document.createElement("canvas");
  r.width = w;
  r.height = h;
  const rctx = r.getContext("2d")!;
  rctx.fillStyle = "#7a7a7a";
  rctx.fillRect(0, 0, w, h);

  const bg = ctx.createRadialGradient(
    w * 0.5,
    h * 0.48,
    50,
    w * 0.5,
    h * 0.5,
    h * 0.68,
  );
  bg.addColorStop(0, "#151c2d");
  bg.addColorStop(0.55, "#0d121d");
  bg.addColorStop(1, "#07090f");
  ctx.fillStyle = bg;
  ctx.fillRect(0, 0, w, h);

  const traceChamferedFrame = (
    target: CanvasRenderingContext2D,
    inset: number,
    cut: number,
  ): void => {
    const x0 = inset;
    const y0 = inset;
    const x1 = w - inset;
    const y1 = h - inset;
    target.beginPath();
    target.moveTo(x0 + cut, y0);
    target.lineTo(x1 - cut, y0);
    target.lineTo(x1, y0 + cut);
    target.lineTo(x1, y1 - cut);
    target.lineTo(x1 - cut, y1);
    target.lineTo(x0 + cut, y1);
    target.lineTo(x0, y1 - cut);
    target.lineTo(x0, y0 + cut);
    target.closePath();
    target.stroke();
  };

  const goldGrad = ctx.createLinearGradient(0, 0, w, h);
  goldGrad.addColorStop(0, "#fff0bd");
  goldGrad.addColorStop(0.35, "#e6bc5c");
  goldGrad.addColorStop(0.68, "#ffd980");
  goldGrad.addColorStop(1, "#ba872e");

  ctx.strokeStyle = goldGrad;
  ctx.lineWidth = 6.5;
  traceChamferedFrame(ctx, 28, 34);

  ctx.lineWidth = 2.8;
  ctx.strokeStyle = "rgba(242, 206, 118, 0.85)";
  traceChamferedFrame(ctx, 46, 26);

  const corners = [
    [66, 66],
    [w - 66, 66],
    [66, h - 66],
    [w - 66, h - 66],
  ] as const;
  ctx.fillStyle = "#f2cb6f";
  for (const [cx, cy] of corners) {
    ctx.beginPath();
    ctx.moveTo(cx, cy - 9);
    ctx.lineTo(cx + 9, cy);
    ctx.lineTo(cx, cy + 9);
    ctx.lineTo(cx - 9, cy);
    ctx.closePath();
    ctx.fill();
  }

  mctx.strokeStyle = "#ffffff";
  mctx.lineWidth = 8;
  traceChamferedFrame(mctx, 28, 34);
  mctx.lineWidth = 4;
  traceChamferedFrame(mctx, 46, 26);
  mctx.fillStyle = "#ffffff";

  rctx.strokeStyle = "#1c1c1c";
  rctx.lineWidth = 8;
  traceChamferedFrame(rctx, 28, 34);
  rctx.lineWidth = 4;
  traceChamferedFrame(rctx, 46, 26);
  rctx.fillStyle = "#1c1c1c";

  for (const [cx, cy] of corners) {
    for (const target of [mctx, rctx]) {
      target.beginPath();
      target.moveTo(cx, cy - 9);
      target.lineTo(cx + 9, cy);
      target.lineTo(cx, cy + 9);
      target.lineTo(cx - 9, cy);
      target.closePath();
      target.fill();
    }
  }

  drawCanonicalSpellwakeLogo(ctx, w / 2, h / 2, 7.8, false);
  drawCanonicalSpellwakeLogo(mctx, w / 2, h / 2, 7.8, true, "#ffffff");
  drawCanonicalSpellwakeLogo(rctx, w / 2, h / 2, 7.8, true, "#1c1c1c");

  const albedo = new THREE.CanvasTexture(c);
  albedo.colorSpace = THREE.SRGBColorSpace;
  albedo.anisotropy = 8;
  const metallicMask = new THREE.CanvasTexture(m);
  metallicMask.colorSpace = THREE.NoColorSpace;
  const roughnessMask = new THREE.CanvasTexture(r);
  roughnessMask.colorSpace = THREE.NoColorSpace;
  return { albedo, metallicMask, roughnessMask };
}

function createRubyMirrorTexture(): {
  albedo: THREE.CanvasTexture;
  metallicMask: THREE.CanvasTexture;
} {
  const w = 1024;
  const h = 1430;
  const c = document.createElement("canvas");
  c.width = w;
  c.height = h;
  const ctx = c.getContext("2d")!;

  const m = document.createElement("canvas");
  m.width = w;
  m.height = h;
  const mctx = m.getContext("2d")!;
  mctx.fillStyle = "#202020";
  mctx.fillRect(0, 0, w, h);

  const bg = ctx.createRadialGradient(
    w * 0.5,
    h * 0.45,
    30,
    w * 0.5,
    h * 0.5,
    h * 0.68,
  );
  bg.addColorStop(0, "#bc122a");
  bg.addColorStop(0.32, "#83081a");
  bg.addColorStop(0.72, "#4a030e");
  bg.addColorStop(1, "#220207");
  ctx.fillStyle = bg;
  ctx.fillRect(0, 0, w, h);

  const drawChamfer = (
    target: CanvasRenderingContext2D,
    inset: number,
    cut: number,
  ): void => {
    const x0 = inset;
    const y0 = inset;
    const x1 = w - inset;
    const y1 = h - inset;
    target.beginPath();
    target.moveTo(x0 + cut, y0);
    target.lineTo(x1 - cut, y0);
    target.lineTo(x1, y0 + cut);
    target.lineTo(x1, y1 - cut);
    target.lineTo(x1 - cut, y1);
    target.lineTo(x0 + cut, y1);
    target.lineTo(x0, y1 - cut);
    target.lineTo(x0, y0 + cut);
    target.closePath();
    target.stroke();
  };

  const edgeGrad = ctx.createLinearGradient(0, 0, w, h);
  edgeGrad.addColorStop(0, "rgba(255, 184, 194, 0.72)");
  edgeGrad.addColorStop(0.5, "rgba(202, 58, 78, 0.5)");
  edgeGrad.addColorStop(1, "rgba(255, 162, 176, 0.72)");
  ctx.strokeStyle = edgeGrad;
  ctx.lineWidth = 4;
  drawChamfer(ctx, 30, 34);

  ctx.strokeStyle = "rgba(255, 198, 208, 0.36)";
  ctx.lineWidth = 2;
  drawChamfer(ctx, 48, 26);

  ctx.strokeStyle = "rgba(255, 178, 190, 0.3)";
  ctx.lineWidth = 2.4;
  drawChamfer(ctx, 210, 88);
  ctx.strokeStyle = "rgba(255, 206, 215, 0.22)";
  ctx.lineWidth = 1.8;
  drawChamfer(ctx, 246, 74);

  const outerC = [
    [210 + 88, 210],
    [w - 210 - 88, 210],
    [w - 210, 210 + 88],
    [w - 210, h - 210 - 88],
    [w - 210 - 88, h - 210],
    [210 + 88, h - 210],
    [210, h - 210 - 88],
    [210, 210 + 88],
  ] as const;
  const innerC = [
    [246 + 74, 246],
    [w - 246 - 74, 246],
    [w - 246, 246 + 74],
    [w - 246, h - 246 - 74],
    [w - 246 - 74, h - 246],
    [246 + 74, h - 246],
    [246, h - 246 - 74],
    [246, 246 + 74],
  ] as const;
  ctx.strokeStyle = "rgba(255, 190, 202, 0.24)";
  ctx.lineWidth = 2;
  for (let i = 0; i < outerC.length; i++) {
    ctx.beginPath();
    ctx.moveTo(outerC[i]![0], outerC[i]![1]);
    ctx.lineTo(innerC[i]![0], innerC[i]![1]);
    ctx.stroke();
  }

  mctx.strokeStyle = "#d6d6d6";
  mctx.lineWidth = 5;
  drawChamfer(mctx, 30, 34);
  mctx.lineWidth = 3;
  drawChamfer(mctx, 48, 26);

  const albedo = new THREE.CanvasTexture(c);
  albedo.colorSpace = THREE.SRGBColorSpace;
  albedo.anisotropy = 8;
  const metallicMask = new THREE.CanvasTexture(m);
  metallicMask.colorSpace = THREE.NoColorSpace;
  return { albedo, metallicMask };
}

/**
 * 100% Mathematically Symmetrical Prismatic Holo Film ($2.99):
 * Sleek dark silver-etched astrolabe on deep obsidian.
 * Zero static baked rainbow! Rainbow prism waves ONLY emerge dynamically from
 * live world-space studio light reflection angles!
 */
function createSymmetricalPrismaticHoloTexture(): {
  albedo: THREE.CanvasTexture;
  diffractionMask: THREE.CanvasTexture;
} {
  const w = 1024;
  const h = 1430;
  const c = document.createElement("canvas");
  c.width = w;
  c.height = h;
  const ctx = c.getContext("2d")!;

  const d = document.createElement("canvas");
  d.width = w;
  d.height = h;
  const dctx = d.getContext("2d")!;
  dctx.fillStyle = "#262626";
  dctx.fillRect(0, 0, w, h);

  const bg = ctx.createRadialGradient(
    w * 0.5,
    h * 0.5,
    40,
    w * 0.5,
    h * 0.5,
    h * 0.72,
  );
  bg.addColorStop(0, "#141822");
  bg.addColorStop(0.6, "#0b0e16");
  bg.addColorStop(1, "#06080d");
  ctx.fillStyle = bg;
  ctx.fillRect(0, 0, w, h);

  const cx = w / 2;
  const cy = h / 2;

  const drawGeometry = (
    target: CanvasRenderingContext2D,
    primary: string,
    secondary: string,
    accent: string,
  ): void => {
    target.save();
    target.lineCap = "round";
    target.lineJoin = "round";

    const pad = 30;
    const cut = 26;
    const drawOct = (
      inset: number,
      corner: number,
      lw: number,
      color: string,
    ): void => {
      target.strokeStyle = color;
      target.lineWidth = lw;
      const x0 = inset;
      const y0 = inset;
      const x1 = w - inset;
      const y1 = h - inset;
      target.beginPath();
      target.moveTo(x0 + corner, y0);
      target.lineTo(x1 - corner, y0);
      target.lineTo(x1, y0 + corner);
      target.lineTo(x1, y1 - corner);
      target.lineTo(x1 - corner, y1);
      target.lineTo(x0 + corner, y1);
      target.lineTo(x0, y1 - corner);
      target.lineTo(x0, y0 + corner);
      target.closePath();
      target.stroke();
    };

    drawOct(pad, cut, 4, primary);
    drawOct(pad + 16, cut - 6, 2, secondary);

    target.strokeStyle = secondary;
    target.lineWidth = 2;
    target.beginPath();
    target.moveTo(cx, pad + 38);
    target.lineTo(cx, cy - 365);
    target.moveTo(cx, cy + 365);
    target.lineTo(cx, h - pad - 38);
    target.stroke();

    const rings = [
      { r: 365, lw: 3.5, col: primary },
      { r: 342, lw: 1.8, col: secondary },
      { r: 292, lw: 2.5, col: primary },
      { r: 230, lw: 2.0, col: secondary },
      { r: 175, lw: 3.2, col: primary },
      { r: 86, lw: 2.0, col: secondary },
    ];
    for (const ring of rings) {
      target.strokeStyle = ring.col;
      target.lineWidth = ring.lw;
      target.beginPath();
      target.arc(cx, cy, ring.r, 0, Math.PI * 2);
      target.stroke();
    }

    target.strokeStyle = secondary;
    for (let i = 0; i < 72; i++) {
      const a = (i * Math.PI * 2) / 72;
      const isMajor = i % 6 === 0;
      const r0 = isMajor ? 330 : 344;
      const r1 = 365;
      target.lineWidth = isMajor ? 2.6 : 1.3;
      target.beginPath();
      target.moveTo(cx + Math.cos(a) * r0, cy + Math.sin(a) * r0);
      target.lineTo(cx + Math.cos(a) * r1, cy + Math.sin(a) * r1);
      target.stroke();
    }

    const drawPolygon = (
      sides: number,
      radius: number,
      rotOffset: number,
      lw: number,
      col: string,
    ): void => {
      target.strokeStyle = col;
      target.lineWidth = lw;
      target.beginPath();
      for (let i = 0; i <= sides; i++) {
        const a = rotOffset + (i * Math.PI * 2) / sides;
        const px = cx + Math.cos(a) * radius;
        const py = cy + Math.sin(a) * radius;
        if (i === 0) target.moveTo(px, py);
        else target.lineTo(px, py);
      }
      target.closePath();
      target.stroke();
    };

    for (let k = 0; k < 4; k++) {
      drawPolygon(3, 290, (k * Math.PI) / 6 - Math.PI / 2, 2.2, primary);
    }

    target.strokeStyle = accent;
    target.lineWidth = 2.4;
    target.beginPath();
    for (let i = 0; i <= 24; i++) {
      const a = (i * Math.PI) / 12 - Math.PI / 2;
      const rad = i % 2 === 0 ? 174 : 86;
      const px = cx + Math.cos(a) * rad;
      const py = cy + Math.sin(a) * rad;
      if (i === 0) target.moveTo(px, py);
      else target.lineTo(px, py);
    }
    target.closePath();
    target.stroke();

    const cardinalNodes = [
      [cx, cy - 365, 22],
      [cx, cy + 365, 22],
      [cx - 365, cy, 16],
      [cx + 365, cy, 16],
      [cx, pad + 118, 28],
      [cx, h - pad - 118, 28],
    ] as const;
    for (const [nx, ny, nr] of cardinalNodes) {
      target.fillStyle = target === ctx ? "#0b0e16" : "#303030";
      target.beginPath();
      target.arc(nx, ny, nr, 0, Math.PI * 2);
      target.fill();
      target.strokeStyle = primary;
      target.lineWidth = 3;
      target.stroke();

      target.beginPath();
      target.arc(nx, ny, nr * 0.48, 0, Math.PI * 2);
      target.strokeStyle = accent;
      target.lineWidth = 2;
      target.stroke();
    }

    const cornerSigns = [
      [-1, -1],
      [1, -1],
      [-1, 1],
      [1, 1],
    ] as const;
    for (const [sx, sy] of cornerSigns) {
      const bx = cx + sx * (w / 2 - 118);
      const by = cy + sy * (h / 2 - 118);
      target.strokeStyle = primary;
      target.lineWidth = 2.4;
      target.beginPath();
      target.moveTo(bx - sx * 38, by);
      target.lineTo(bx, by);
      target.lineTo(bx, by - sy * 38);
      target.stroke();

      target.fillStyle = accent;
      target.beginPath();
      target.arc(bx - sx * 16, by - sy * 16, 5, 0, Math.PI * 2);
      target.fill();
    }

    target.fillStyle = accent;
    target.beginPath();
    target.arc(cx, cy, 11, 0, Math.PI * 2);
    target.fill();

    target.restore();
  };

  drawGeometry(
    ctx,
    "rgba(195, 208, 228, 0.85)",
    "rgba(135, 152, 182, 0.5)",
    "rgba(232, 240, 255, 0.92)",
  );
  drawGeometry(dctx, "#ffffff", "#a8a8a8", "#ffffff");

  const albedo = new THREE.CanvasTexture(c);
  albedo.colorSpace = THREE.SRGBColorSpace;
  albedo.anisotropy = 8;
  const diffractionMask = new THREE.CanvasTexture(d);
  diffractionMask.colorSpace = THREE.NoColorSpace;
  return { albedo, diffractionMask };
}

const SHARED_FOIL_GLSL = /* glsl */ `
  uniform vec3 uViewL1;
  uniform vec3 uViewL2;
  uniform vec3 uViewL3;
  uniform vec3 uViewT;
  uniform vec3 uViewB;
  const float SW_PI = 3.14159265359;

  vec3 swHash32(vec2 p) {
    vec3 p3 = fract(vec3(p.xyx) * vec3(0.1031, 0.1030, 0.0973));
    p3 += dot(p3, p3.yxz + 33.33);
    return fract((p3.xxy + p3.yzz) * p3.zyx);
  }

  vec3 swSpectrum(float t) {
    float x = fract(t);
    vec3 c0 = vec3(0.05, 0.80, 0.46);
    vec3 c1 = vec3(0.06, 0.78, 0.96);
    vec3 c2 = vec3(0.18, 0.36, 0.96);
    vec3 c3 = vec3(0.58, 0.16, 0.92);
    vec3 c4 = vec3(0.92, 0.20, 0.52);
    vec3 c5 = vec3(0.98, 0.72, 0.16);
    if (x < 0.17)      return mix(c0, c1, smoothstep(0.00, 0.17, x));
    else if (x < 0.34) return mix(c1, c2, smoothstep(0.17, 0.34, x));
    else if (x < 0.52) return mix(c2, c3, smoothstep(0.34, 0.52, x));
    else if (x < 0.68) return mix(c3, c4, smoothstep(0.52, 0.68, x));
    else if (x < 0.84) return mix(c4, c5, smoothstep(0.68, 0.84, x));
    return mix(c5, c0, smoothstep(0.84, 1.00, x));
  }

  float swGgxSpec(vec3 N, vec3 V, vec3 L, float rough) {
    vec3 H = normalize(V + L);
    float ndh = max(dot(N, H), 0.0);
    float ndv = max(dot(N, V), 0.001);
    float ndl = max(dot(N, L), 0.001);
    float a = rough * rough;
    float a2 = a * a;
    float denom = ndh * ndh * (a2 - 1.0) + 1.0;
    float D = a2 / (SW_PI * denom * denom + 1e-5);
    float k = (rough + 1.0);
    k = (k * k) * 0.125;
    float gv = ndv / (ndv * (1.0 - k) + k);
    float gl = ndl / (ndl * (1.0 - k) + k);
    return D * gv * gl / (4.0 * ndv * ndl + 1e-4);
  }

  vec2 swCrossedGrating(vec2 aspUv, float phaseShift, float freq) {
    float dA = aspUv.x * 0.788 + aspUv.y * 0.616;
    float dB = aspUv.x * 0.788 - aspUv.y * 0.616;
    float gA = 0.5 + 0.5 * sin(dA * freq + phaseShift * 8.5);
    float gB = 0.5 + 0.5 * sin(dB * (freq * 0.91) - phaseShift * 7.2);
    float sparkle = pow(gA * 0.58 + gB * 0.42, 1.8);
    float microPerturb = (gA - 0.5) * 0.5 + (gB - 0.5) * 0.5;
    return vec2(sparkle, microPerturb);
  }
`;

/**
 * TRUE World-Light-Driven Prismatic Diffraction Shader for Prismatic Holo Film:
 * Uses live `uViewL1/2/3`, `uViewT`, and `uViewB` updated every frame from the 3D world!
 * ZERO baked rainbow: the sleeve looks sleek dark silver-obsidian until light hits it at
 * reflection angles, then vivid prismatic waves sweep smoothly across the surface as you drag!
 */
function patchDynamicPrismaticHoloShader(
  material: THREE.MeshPhysicalMaterial,
  diffractionMask: THREE.Texture,
  dynUniforms: DynamicFoilUniforms,
): void {
  material.onBeforeCompile = (shader) => {
    shader.uniforms.uDiffMask = { value: diffractionMask };
    shader.uniforms.uViewL1 = dynUniforms.uViewL1;
    shader.uniforms.uViewL2 = dynUniforms.uViewL2;
    shader.uniforms.uViewL3 = dynUniforms.uViewL3;
    shader.uniforms.uViewT = dynUniforms.uViewT;
    shader.uniforms.uViewB = dynUniforms.uViewB;
    shader.fragmentShader =
      "uniform sampler2D uDiffMask;\n" +
      SHARED_FOIL_GLSL +
      shader.fragmentShader;
    shader.fragmentShader = shader.fragmentShader.replace(
      "#include <dithering_fragment>",
      `
      vec3 swN = normalize(normal);
      vec3 swV = normalize(vViewPosition);
      vec3 swT = normalize(uViewT);
      vec3 swB = normalize(uViewB);
      vec3 swL1 = normalize(uViewL1);
      vec3 swL2 = normalize(uViewL2);
      vec3 swL3 = normalize(uViewL3);
      vec3 swH1 = normalize(swV + swL1);
      vec3 swH2 = normalize(swV + swL2);

      // True world-locked reflection angle: shifts smoothly as you rotate or orbit!
      float halfX = dot(swH1, swT);
      float halfY = dot(swH1, swB);
      float ndv = clamp(dot(swN, swV), 0.0, 1.0);
      float tiltAngle = halfX * 2.8 + halfY * 1.9 + (1.0 - ndv) * 1.4;

      // Physical diffraction grating reflection lobes tied strictly to the fixed 3D room lights
      float spec1 = swGgxSpec(swN, swV, swL1, 0.36);
      float spec2 = swGgxSpec(swN, swV, swL2, 0.40);
      float spec3 = swGgxSpec(swN, swV, swL3, 0.38);
      float reflectLobe = clamp(spec1 * 1.45 + spec2 * 1.05 + spec3 * 0.85, 0.0, 1.85);
      float graze = pow(1.0 - ndv, 2.2);

      vec2 aspUv = vec2(vMapUv.x, vMapUv.y * 1.396);
      vec2 grate = swCrossedGrating(aspUv, tiltAngle, 260.0);

      // Traveling spectral reflection waves gated by actual studio light reflection!
      float d1 = vMapUv.x * 0.85 + vMapUv.y * 0.52;
      float d2 = vMapUv.x * 0.55 - vMapUv.y * 0.82;
      float wave1 = exp(-pow(sin((d1 * 1.55 + tiltAngle * 1.55) * SW_PI), 2.0) * 4.6);
      float wave2 = exp(-pow(sin((d2 * 1.35 - tiltAngle * 1.25 + dot(swH2, swT)) * SW_PI), 2.0) * 5.4);
      vec3 rain1 = swSpectrum(d1 * 1.45 + tiltAngle * 1.35);
      vec3 rain2 = swSpectrum(d2 * 1.25 - tiltAngle * 1.15 + 0.35);

      float diffMask = texture2D(uDiffMask, vMapUv).r;
      float grateMod = 0.68 + 0.72 * grate.x;

      // Strictly driven by real 3D room light reflections + grazing angle (zero static baked rainbow!)
      float lightGate = clamp(reflectLobe * 1.15 + graze * 0.58, 0.0, 1.65);
      vec3 dynamicHolo = (rain1 * wave1 * 1.05 + rain2 * wave2 * 0.68) * grateMod * lightGate;
      gl_FragColor.rgb += dynamicHolo * (0.28 + diffMask * 1.05);
      gl_FragColor.rgb += mix(rain1, vec3(1.0), 0.28) * diffMask * (spec1 * 0.68 + spec2 * 0.42);
      #include <dithering_fragment>
      `,
    );
  };
  material.customProgramCacheKey = () => "spellwake-dynamic-prismatic-holo-v5";
}

/**
 * Dynamic Glistening & Sparkling Metallic Foil Shader (zero baked star glints, zero blocky dots!):
 * Drives true world-light micro-flake sparkle (`foil-card-stage.ts` uFinish == 2) + silky liquid
 * GGX metallic sweep strictly from live `uViewL1/2/3`, `uViewT`, and `uViewB` so BOTH the 24k
 * gold (`Spellwake Gilded Obsidian Back`, `Gilded Foil-Stamped Obsidian`) AND burnished brass
 * (`Brushed Gunmetal & Brass`) actively glisten, sweep, and twinkle as you drag & rotate!
 */
function patchDynamicMetallicSparkleShader(
  material: THREE.MeshPhysicalMaterial,
  metallicMask: THREE.Texture,
  dynUniforms: DynamicFoilUniforms,
  options: {
    warmTint: number;
    brightTint: number;
    bodyTint?: number;
    maskMin: number;
    maskMax: number;
    intensity: number;
    cacheTag: string;
  },
): void {
  const warmCol = new THREE.Color(options.warmTint);
  const brightCol = new THREE.Color(options.brightTint);
  const bodyCol = new THREE.Color(options.bodyTint ?? options.warmTint);

  material.onBeforeCompile = (shader) => {
    shader.uniforms.uMetalMask = { value: metallicMask };
    shader.uniforms.uWarmCol = { value: warmCol };
    shader.uniforms.uBrightCol = { value: brightCol };
    shader.uniforms.uBodyCol = { value: bodyCol };
    shader.uniforms.uMaskMin = { value: options.maskMin };
    shader.uniforms.uMaskMax = { value: options.maskMax };
    shader.uniforms.uIntensity = { value: options.intensity };
    shader.uniforms.uViewL1 = dynUniforms.uViewL1;
    shader.uniforms.uViewL2 = dynUniforms.uViewL2;
    shader.uniforms.uViewL3 = dynUniforms.uViewL3;
    shader.uniforms.uViewT = dynUniforms.uViewT;
    shader.uniforms.uViewB = dynUniforms.uViewB;

    shader.fragmentShader =
      `uniform sampler2D uMetalMask;
      uniform vec3 uWarmCol;
      uniform vec3 uBrightCol;
      uniform vec3 uBodyCol;
      uniform float uMaskMin;
      uniform float uMaskMax;
      uniform float uIntensity;\n` +
      SHARED_FOIL_GLSL +
      shader.fragmentShader;

    shader.fragmentShader = shader.fragmentShader.replace(
      "#include <dithering_fragment>",
      `
      float swZone = smoothstep(uMaskMin, uMaskMax, texture2D(uMetalMask, vMapUv).r);
      if (swZone > 0.01) {
        vec3 swN = normalize(normal);
        vec3 swV = normalize(vViewPosition);
        vec3 swT = normalize(uViewT);
        vec3 swB = normalize(uViewB);
        vec3 swL1 = normalize(uViewL1);
        vec3 swL2 = normalize(uViewL2);
        vec3 swL3 = normalize(uViewL3);
        vec3 swH1 = normalize(swV + swL1);
        vec3 swH2 = normalize(swV + swL2);
        vec3 swH3 = normalize(swV + swL3);

        float ndv = clamp(dot(swN, swV), 0.0, 1.0);
        float fresnel = pow(1.0 - ndv, 2.5);
        float tiltAngle = dot(swH1, swT) * 2.4 + dot(swH1, swB) * 1.6;

        // Smooth liquid-metal light sweep moving dynamically with world lights!
        float sweep = exp(-pow(sin((vMapUv.x * 1.35 + vMapUv.y * 0.78 + tiltAngle * 1.25) * SW_PI), 2.0) * 3.4);
        float spec1 = swGgxSpec(swN, swV, swL1, 0.14);
        float spec2 = swGgxSpec(swN, swV, swL2, 0.20);
        float spec3 = swGgxSpec(swN, swV, swL3, 0.18);

        // True dynamic microscopic etched crystal sparkle (ZERO static baked dots — twinkles live as you rotate!)
        vec2 aspUv = vec2(vMapUv.x, vMapUv.y * 1.396);
        vec2 g1 = aspUv * 220.0;
        vec2 id1 = floor(g1);
        vec2 f1 = fract(g1) - 0.5;
        vec3 r1 = swHash32(id1);
        vec2 g2 = aspUv * 410.0 + vec2(37.2, 19.8);
        vec2 id2 = floor(g2);
        vec3 r2 = swHash32(id2);

        vec3 nFlake1 = normalize(swN + swT * ((r1.x - 0.5) * 1.5) + swB * ((r1.y - 0.5) * 1.5));
        vec3 nFlake2 = normalize(swN + swT * ((r2.x - 0.5) * 1.6) + swB * ((r2.y - 0.5) * 1.6));
        float spk1 = (pow(max(dot(nFlake1, swH1), 0.0), 125.0) * 2.1 + pow(max(dot(nFlake1, swH2), 0.0), 105.0) * 1.35) * smoothstep(0.48, 0.96, r1.z);
        float spk2 = (pow(max(dot(nFlake2, swH1), 0.0), 155.0) * 2.5 + pow(max(dot(nFlake2, swH3), 0.0), 130.0) * 1.6) * smoothstep(0.55, 0.97, r2.z);
        float grainShape = smoothstep(0.46, 0.08, length(f1));
        float flakeEnv = 0.35 + 0.95 * clamp(sweep + spec1 * 0.65, 0.0, 1.3);

        vec3 metallic = uWarmCol * (0.08 + 0.42 * sweep + 0.24 * fresnel);
        metallic += mix(uBodyCol, uBrightCol, 0.65) * (spec1 * 0.56 + spec2 * 0.32 + spec3 * 0.24);
        metallic += mix(uWarmCol, uBrightCol, r1.x) * spk1 * grainShape * 0.95 * flakeEnv;
        metallic += mix(uBrightCol, vec3(1.0, 0.97, 0.86), r2.y) * spk2 * 1.05 * flakeEnv;

        gl_FragColor.rgb += metallic * swZone * uIntensity;
      }
      #include <dithering_fragment>
      `,
    );
  };
  material.customProgramCacheKey = () =>
    `spellwake-dyn-metal-sparkle-${options.cacheTag}`;
}

function createBrushedMetalNormalMap(): THREE.DataTexture {
  const w = 256;
  const h = 256;
  const data = new Uint8Array(w * h * 4);
  for (let y = 0; y < h; y++) {
    const seed = ((y * 1664525 + 1013904223) >>> 0) / 4294967296;
    const streak = (seed - 0.5) * 0.5;
    for (let x = 0; x < w; x++) {
      const micro = Math.sin(x * 0.09 + y * 2.1) * 0.07;
      const ny = Math.max(-1, Math.min(1, streak + micro));
      const o = (y * w + x) * 4;
      data[o] = 128;
      data[o + 1] = Math.round((ny * 0.5 + 0.5) * 255);
      data[o + 2] = 250;
      data[o + 3] = 255;
    }
  }
  const tex = new THREE.DataTexture(data, w, h, THREE.RGBAFormat);
  tex.colorSpace = THREE.NoColorSpace;
  tex.wrapS = THREE.RepeatWrapping;
  tex.wrapT = THREE.RepeatWrapping;
  tex.repeat.set(2, 4);
  tex.needsUpdate = true;
  return tex;
}

function buildFoilMasksFromImage(
  img: HTMLImageElement,
  mode: "gold-foil" | "gunmetal-brass",
): { metalnessMap: THREE.CanvasTexture; roughnessMap: THREE.CanvasTexture } {
  const size = 512;
  const src = document.createElement("canvas");
  src.width = size;
  src.height = size;
  const sctx = src.getContext("2d")!;
  sctx.drawImage(img, 0, 0, size, size);
  const pixels = sctx.getImageData(0, 0, size, size).data;

  const metalCanvas = document.createElement("canvas");
  metalCanvas.width = size;
  metalCanvas.height = size;
  const mctx = metalCanvas.getContext("2d")!;
  const mImg = mctx.createImageData(size, size);

  const roughCanvas = document.createElement("canvas");
  roughCanvas.width = size;
  roughCanvas.height = size;
  const rctx = roughCanvas.getContext("2d")!;
  const rImg = rctx.createImageData(size, size);

  for (let i = 0; i < pixels.length; i += 4) {
    const r = pixels[i]! / 255;
    const g = pixels[i + 1]! / 255;
    const b = pixels[i + 2]! / 255;
    const lum = 0.299 * r + 0.587 * g + 0.114 * b;
    const warm = Math.max(0, r - b);

    let metal: number;
    let rough: number;
    if (mode === "gold-foil") {
      const isGold = Math.min(1, Math.max(0, (lum - 0.18) * 3.4 + warm * 1.8));
      metal = 0.04 + isGold * 0.96;
      rough = 0.72 - isGold * 0.6;
    } else {
      const isBrass = Math.min(1, Math.max(0, warm * 4.4));
      metal = 0.6 + isBrass * 0.4;
      rough = 0.34 - isBrass * 0.22;
    }

    const mv = Math.round(Math.max(0, Math.min(255, metal * 255)));
    const rv = Math.round(Math.max(0, Math.min(255, rough * 255)));
    mImg.data[i] = mv;
    mImg.data[i + 1] = mv;
    mImg.data[i + 2] = mv;
    mImg.data[i + 3] = 255;
    rImg.data[i] = rv;
    rImg.data[i + 1] = rv;
    rImg.data[i + 2] = rv;
    rImg.data[i + 3] = 255;
  }

  mctx.putImageData(mImg, 0, 0);
  rctx.putImageData(rImg, 0, 0);

  const metalnessMap = new THREE.CanvasTexture(metalCanvas);
  metalnessMap.colorSpace = THREE.NoColorSpace;
  const roughnessMap = new THREE.CanvasTexture(roughCanvas);
  roughnessMap.colorSpace = THREE.NoColorSpace;
  return { metalnessMap, roughnessMap };
}

/**
 * Seamless cohesive rigid polycarbonate Toploader 3D shell:
 * - ALL FOUR outer corners are smoothly radiused (subtle rounded top corners too, not sharp 90°!)
 * - Continuous single-piece extruded U-channel casing curving around bottom & top shoulders
 * - Wide straight open top card-insertion slot cleanly cut between `-ix` and `+ix`
 */
function createSeamlessRigidToploaderGroup(
  trackGeo: <T extends THREE.BufferGeometry>(g: T) => T,
  trackMat: <T extends THREE.Material>(m: T) => T,
): THREE.Group {
  const group = new THREE.Group();
  const outerW = 2.82;
  const outerH = 3.84;
  const bottomOuterR = 0.13;
  const topOuterR = 0.085;
  const wallThick = 0.125;
  const innerW = outerW - wallThick * 2;
  const innerR = Math.max(0.05, bottomOuterR - 0.045);
  const depth = 0.068;

  const ox = outerW / 2;
  const oy = outerH / 2;
  const ix = innerW / 2;
  const bottomInnerY = -oy + wallThick;

  // Single continuous U-channel shape with radiused TOP-LEFT and TOP-RIGHT outer corners
  // AND smooth radiused bottom corners, leaving the flat center top slot open between -ix and +ix!
  const uShape = new THREE.Shape();
  uShape.moveTo(-ix, oy);
  uShape.lineTo(-ox + topOuterR, oy);
  uShape.quadraticCurveTo(-ox, oy, -ox, oy - topOuterR);
  uShape.lineTo(-ox, -oy + bottomOuterR);
  uShape.quadraticCurveTo(-ox, -oy, -ox + bottomOuterR, -oy);
  uShape.lineTo(ox - bottomOuterR, -oy);
  uShape.quadraticCurveTo(ox, -oy, ox, -oy + bottomOuterR);
  uShape.lineTo(ox, oy - topOuterR);
  uShape.quadraticCurveTo(ox, oy, ox - topOuterR, oy);
  uShape.lineTo(ix, oy);
  uShape.lineTo(ix, bottomInnerY + innerR);
  uShape.quadraticCurveTo(ix, bottomInnerY, ix - innerR, bottomInnerY);
  uShape.lineTo(-ix + innerR, bottomInnerY);
  uShape.quadraticCurveTo(-ix, bottomInnerY, -ix, bottomInnerY + innerR);
  uShape.closePath();

  const uFrameGeo = trackGeo(
    new THREE.ExtrudeGeometry(uShape, {
      depth: depth - 0.012,
      bevelEnabled: true,
      bevelThickness: 0.006,
      bevelSize: 0.006,
      bevelSegments: 3,
      curveSegments: 18,
      steps: 1,
    }),
  );
  uFrameGeo.translate(0, 0, -(depth - 0.012) / 2);

  const rimMat = trackMat(
    new THREE.MeshPhysicalMaterial({
      color: 0xd9ecff,
      roughness: 0.08,
      metalness: 0.04,
      transparent: true,
      opacity: 0.44,
      clearcoat: 1.0,
      clearcoatRoughness: 0.03,
      specularIntensity: 1.0,
      envMapIntensity: 1.9,
      side: THREE.DoubleSide,
    }),
  );

  const uFrameMesh = new THREE.Mesh(uFrameGeo, rimMat);
  uFrameMesh.renderOrder = 2;
  group.add(uFrameMesh);

  // Matching full outer silhouette with ALL FOUR outer corners smoothly radiused!
  const paneShape = new THREE.Shape();
  paneShape.moveTo(-ox + topOuterR, oy);
  paneShape.lineTo(ox - topOuterR, oy);
  paneShape.quadraticCurveTo(ox, oy, ox, oy - topOuterR);
  paneShape.lineTo(ox, -oy + bottomOuterR);
  paneShape.quadraticCurveTo(ox, -oy, ox - bottomOuterR, -oy);
  paneShape.lineTo(-ox + bottomOuterR, -oy);
  paneShape.quadraticCurveTo(-ox, -oy, -ox, -oy + bottomOuterR);
  paneShape.lineTo(-ox, oy - topOuterR);
  paneShape.quadraticCurveTo(-ox, oy, -ox + topOuterR, oy);
  paneShape.closePath();

  const paneGeo = trackGeo(
    createMappedFaceGeometry(paneShape, outerW, outerH, 18),
  );
  const crystalMat = trackMat(
    new THREE.MeshPhysicalMaterial({
      color: 0xeef6ff,
      roughness: 0.025,
      metalness: 0.0,
      transparent: true,
      opacity: 0.13,
      clearcoat: 1.0,
      clearcoatRoughness: 0.02,
      specularIntensity: 1.0,
      envMapIntensity: 1.75,
      depthWrite: false,
    }),
  );

  const frontPane = new THREE.Mesh(paneGeo, crystalMat);
  frontPane.position.z = depth / 2 + 0.001;
  frontPane.renderOrder = 3;
  group.add(frontPane);

  const backPane = new THREE.Mesh(paneGeo, crystalMat);
  backPane.rotation.y = Math.PI;
  backPane.position.z = -(depth / 2 + 0.001);
  backPane.renderOrder = 3;
  group.add(backPane);

  // Subtle top lip along ONLY the open center slot (between -ix and +ix, flush with the radiused corners)
  const topLipGeo = trackGeo(new THREE.BoxGeometry(innerW, 0.009, 0.009));
  const topFront = new THREE.Mesh(topLipGeo, rimMat);
  topFront.position.set(0, oy - 0.0045, depth / 2);
  group.add(topFront);

  const topBack = new THREE.Mesh(topLipGeo, rimMat);
  topBack.position.set(0, oy - 0.0045, -depth / 2);
  group.add(topBack);

  const innerLinePts: THREE.Vector3[] = [];
  const innerPathShape = new THREE.Shape();
  innerPathShape.moveTo(-ix, oy);
  innerPathShape.lineTo(-ix, bottomInnerY + innerR);
  innerPathShape.quadraticCurveTo(-ix, bottomInnerY, -ix + innerR, bottomInnerY);
  innerPathShape.lineTo(ix - innerR, bottomInnerY);
  innerPathShape.quadraticCurveTo(ix, bottomInnerY, ix, bottomInnerY + innerR);
  innerPathShape.lineTo(ix, oy);
  for (const pt of innerPathShape.getPoints(28)) {
    innerLinePts.push(new THREE.Vector3(pt.x, pt.y, 0));
  }
  const innerEdgeGeo = trackGeo(
    new THREE.BufferGeometry().setFromPoints(innerLinePts),
  );
  const innerEdgeMat = trackMat(
    new THREE.LineBasicMaterial({
      color: 0xe6f3ff,
      transparent: true,
      opacity: 0.48,
    }),
  );
  const innerLineFront = new THREE.Line(innerEdgeGeo, innerEdgeMat);
  innerLineFront.position.z = depth / 2 + 0.0015;
  group.add(innerLineFront);

  const innerLineBack = new THREE.Line(innerEdgeGeo, innerEdgeMat);
  innerLineBack.position.z = -(depth / 2 + 0.0015);
  group.add(innerLineBack);

  return group;
}

function cameraPoseForPreset(
  preset: Sleeve3DCameraPreset,
  aspect = 1,
): {
  pos: THREE.Vector3;
  target: THREE.Vector3;
} {
  const distScale =
    aspect < 0.95 ? Math.min(1.55, 1.0 / Math.max(0.62, aspect)) : 1.08;
  if (preset === "front") {
    return {
      pos: new THREE.Vector3(1.45 * distScale, 0.55 * distScale, 6.2 * distScale),
      target: new THREE.Vector3(0, 0, 0),
    };
  }
  if (preset === "top-edge") {
    return {
      pos: new THREE.Vector3(0.6 * distScale, 3.2 * distScale, -3.2 * distScale),
      target: new THREE.Vector3(0, 1.45, 0),
    };
  }
  if (preset === "side") {
    return {
      pos: new THREE.Vector3(4.9 * distScale, 0.45 * distScale, -2.1 * distScale),
      target: new THREE.Vector3(0, 0, 0),
    };
  }
  return {
    pos: new THREE.Vector3(-1.75 * distScale, 0.65 * distScale, -6.2 * distScale),
    target: new THREE.Vector3(0, 0, 0),
  };
}

/**
 * Darken a solid sleeve hex pigment slightly for its inner/seam substrate.
 */
function shadeHex(hex: number, factor: number): number {
  const c = new THREE.Color(hex);
  c.multiplyScalar(factor);
  return c.getHex();
}

const PROCEDURAL_2D_CACHE = new Map<string, HTMLCanvasElement>();

function getCachedProceduralCanvas(
  key: "midnight" | "gilded-store" | "ruby-mirror" | "prismatic-holo",
): HTMLCanvasElement {
  const existing = PROCEDURAL_2D_CACHE.get(key);
  if (existing) return existing;
  let canvas: HTMLCanvasElement;
  if (key === "midnight") {
    const pack = createSpellwakeMidnightDefaultTexture();
    canvas = pack.albedo.image as HTMLCanvasElement;
    pack.albedo.dispose();
    pack.metallicMask.dispose();
    pack.roughnessMask.dispose();
  } else if (key === "gilded-store") {
    const pack = createSpellwakeGildedStoreBackTexture();
    canvas = pack.albedo.image as HTMLCanvasElement;
    pack.albedo.dispose();
    pack.metallicMask.dispose();
    pack.roughnessMask.dispose();
  } else if (key === "ruby-mirror") {
    const pack = createRubyMirrorTexture();
    canvas = pack.albedo.image as HTMLCanvasElement;
    pack.albedo.dispose();
    pack.metallicMask.dispose();
  } else {
    const pack = createSymmetricalPrismaticHoloTexture();
    canvas = pack.albedo.image as HTMLCanvasElement;
    pack.albedo.dispose();
    pack.diffractionMask.dispose();
  }
  PROCEDURAL_2D_CACHE.set(key, canvas);
  return canvas;
}

function hexToCss(hex: number): string {
  return `#${hex.toString(16).padStart(6, "0")}`;
}

export type PaintCosmeticSleeve2DOptions = {
  magicBackUrl?: string | undefined;
  onReady?: (() => void) | undefined;
};

/**
 * Lightweight 2D canvas painter for any locked 3D sleeve or card back spec.
 * Used for fast zero-WebGL gallery tiles and live tabletop CanvasTexture generation.
 */
export function paintCosmeticSleeve2D(
  ctx: CanvasRenderingContext2D,
  width: number,
  height: number,
  spec: CosmeticSleeve3DSpec,
  options?: PaintCosmeticSleeve2DOptions,
): () => void {
  let cancelled = false;
  const radius = Math.max(6, Math.min(width, height) * 0.065);

  const clipCard = (): void => {
    ctx.beginPath();
    ctx.roundRect(1, 1, width - 2, height - 2, radius);
    ctx.clip();
  };

  const drawGlossOverlay = (strength: number): void => {
    const sheen = ctx.createLinearGradient(0, 0, width * 0.9, height * 0.85);
    sheen.addColorStop(0, `rgba(255, 255, 255, ${0.32 * strength})`);
    sheen.addColorStop(0.24, `rgba(255, 255, 255, ${0.09 * strength})`);
    sheen.addColorStop(0.42, "rgba(255, 255, 255, 0)");
    sheen.addColorStop(0.74, "rgba(0, 0, 0, 0)");
    sheen.addColorStop(1, `rgba(0, 0, 0, ${0.24 * strength})`);
    ctx.fillStyle = sheen;
    ctx.fillRect(0, 0, width, height);
  };

  const drawMatteOverlay = (): void => {
    const sheen = ctx.createLinearGradient(0, 0, width, height);
    sheen.addColorStop(0, "rgba(255, 255, 255, 0.08)");
    sheen.addColorStop(0.5, "rgba(255, 255, 255, 0)");
    sheen.addColorStop(1, "rgba(0, 0, 0, 0.22)");
    ctx.fillStyle = sheen;
    ctx.fillRect(0, 0, width, height);
  };

  const drawOuterBorder = (stroke: string, lw = 1.5): void => {
    ctx.save();
    ctx.strokeStyle = stroke;
    ctx.lineWidth = lw;
    ctx.beginPath();
    ctx.roundRect(1, 1, width - 2, height - 2, radius);
    ctx.stroke();
    ctx.restore();
  };

  ctx.clearRect(0, 0, width, height);
  ctx.save();
  clipCard();

  const fk = spec.finishKind;
  if (fk === "midnight-default-matte" || fk === "midnight-default-gloss") {
    ctx.drawImage(getCachedProceduralCanvas("midnight"), 0, 0, width, height);
    if (fk === "midnight-default-gloss") drawGlossOverlay(1.0);
    else drawMatteOverlay();
    ctx.restore();
    drawOuterBorder("rgba(222, 186, 114, 0.45)");
    options?.onReady?.();
    return () => {
      cancelled = true;
    };
  }

  if (fk === "charcoal-default-matte" || fk === "charcoal-default-gloss") {
    const grad = ctx.createRadialGradient(
      width * 0.45,
      height * 0.35,
      width * 0.08,
      width * 0.5,
      height * 0.5,
      height * 0.72,
    );
    grad.addColorStop(0, fk === "charcoal-default-gloss" ? "#2c3240" : "#222630");
    grad.addColorStop(1, "#11141a");
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, width, height);
    if (fk === "charcoal-default-gloss") drawGlossOverlay(1.1);
    else drawMatteOverlay();
    ctx.restore();
    drawOuterBorder("rgba(255, 255, 255, 0.22)");
    options?.onReady?.();
    return () => {
      cancelled = true;
    };
  }

  if (fk === "solid-color-matte" || fk === "solid-color-gloss") {
    const baseHex = spec.solidHex ?? 0x88101c;
    const isGloss = fk === "solid-color-gloss";
    const grad = ctx.createRadialGradient(
      width * 0.42,
      height * 0.32,
      width * 0.08,
      width * 0.5,
      height * 0.52,
      height * 0.78,
    );
    grad.addColorStop(0, hexToCss(shadeHex(baseHex, isGloss ? 1.24 : 1.08)));
    grad.addColorStop(0.6, hexToCss(baseHex));
    grad.addColorStop(1, hexToCss(shadeHex(baseHex, 0.62)));
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, width, height);
    if (isGloss) drawGlossOverlay(1.15);
    else drawMatteOverlay();
    ctx.restore();
    drawOuterBorder("rgba(255, 255, 255, 0.28)");
    options?.onReady?.();
    return () => {
      cancelled = true;
    };
  }

  if (fk === "ruby-mirror-gloss") {
    ctx.drawImage(getCachedProceduralCanvas("ruby-mirror"), 0, 0, width, height);
    drawGlossOverlay(1.25);
    ctx.restore();
    drawOuterBorder("rgba(255, 130, 152, 0.45)");
    options?.onReady?.();
    return () => {
      cancelled = true;
    };
  }

  if (fk === "prismatic-holo") {
    ctx.drawImage(
      getCachedProceduralCanvas("prismatic-holo"),
      0,
      0,
      width,
      height,
    );
    // Subtle diagonal specular rainbow hint on static 2D tile so users recognize holographic finish
    const holo = ctx.createLinearGradient(0, height * 0.15, width, height * 0.85);
    holo.addColorStop(0, "rgba(255, 90, 180, 0)");
    holo.addColorStop(0.32, "rgba(110, 220, 255, 0.18)");
    holo.addColorStop(0.5, "rgba(255, 210, 120, 0.22)");
    holo.addColorStop(0.68, "rgba(180, 120, 255, 0.18)");
    holo.addColorStop(1, "rgba(100, 255, 200, 0)");
    ctx.fillStyle = holo;
    ctx.fillRect(0, 0, width, height);
    ctx.restore();
    drawOuterBorder("rgba(195, 225, 255, 0.45)");
    options?.onReady?.();
    return () => {
      cancelled = true;
    };
  }

  if (fk === "clear-rigid-toploader") {
    // Crystal-clear beveled polycarbonate U-channel framing a recessed inner card
    const bg = ctx.createLinearGradient(0, 0, width, height);
    bg.addColorStop(0, "#1c2738");
    bg.addColorStop(1, "#0d1420");
    ctx.fillStyle = bg;
    ctx.fillRect(0, 0, width, height);

    const padX = Math.max(6, width * 0.085);
    const padBottom = Math.max(7, height * 0.075);
    const padTop = Math.max(4, height * 0.035);
    ctx.save();
    ctx.beginPath();
    ctx.roundRect(
      padX,
      padTop,
      width - padX * 2,
      height - padTop - padBottom,
      radius * 0.65,
    );
    ctx.clip();
    ctx.drawImage(
      getCachedProceduralCanvas("midnight"),
      padX,
      padTop,
      width - padX * 2,
      height - padTop - padBottom,
    );
    ctx.restore();

    // Optical glass U-channel frame & specular sweep
    ctx.strokeStyle = "rgba(216, 238, 255, 0.68)";
    ctx.lineWidth = Math.max(2, width * 0.025);
    ctx.beginPath();
    ctx.roundRect(
      padX * 0.45,
      padTop * 0.5,
      width - padX * 0.9,
      height - padTop * 0.5 - padBottom * 0.45,
      radius * 0.9,
    );
    ctx.stroke();

    drawGlossOverlay(1.3);
    ctx.restore();
    drawOuterBorder("rgba(222, 240, 255, 0.78)", 2);
    options?.onReady?.();
    return () => {
      cancelled = true;
    };
  }

  if (fk === "bare-card") {
    const backStyle = spec.defaultBackStyle ?? "spellwake-midnight-default";
    if (backStyle === "spellwake-midnight-default") {
      ctx.drawImage(getCachedProceduralCanvas("midnight"), 0, 0, width, height);
      ctx.restore();
      drawOuterBorder("rgba(218, 182, 108, 0.48)");
      options?.onReady?.();
      return () => {
        cancelled = true;
      };
    }
    if (backStyle === "spellwake-gilded-store") {
      ctx.drawImage(
        getCachedProceduralCanvas("gilded-store"),
        0,
        0,
        width,
        height,
      );
      drawGlossOverlay(0.6);
      ctx.restore();
      drawOuterBorder("rgba(255, 220, 128, 0.65)");
      options?.onReady?.();
      return () => {
        cancelled = true;
      };
    }
    // Classic Magic back image
    ctx.fillStyle = "#2b1c12";
    ctx.fillRect(0, 0, width, height);
    ctx.restore();
    drawOuterBorder("rgba(180, 140, 96, 0.45)");
    const rawUrl = options?.magicBackUrl;
    if (rawUrl) {
      const img = new Image();
      img.crossOrigin = "anonymous";
      img.onload = () => {
        if (cancelled) return;
        ctx.clearRect(0, 0, width, height);
        ctx.save();
        clipCard();
        ctx.drawImage(img, 0, 0, width, height);
        ctx.restore();
        drawOuterBorder("rgba(180, 140, 96, 0.45)");
        options?.onReady?.();
      };
      img.src = rawUrl.includes("?") ? `${rawUrl}&cors=1` : `${rawUrl}?cors=1`;
    }
    return () => {
      cancelled = true;
    };
  }

  // Flat 2D texture-backed specialty sleeves (emerald-dual-matte, gunmetal-brass, gilded-foil-obsidian)
  ctx.fillStyle =
    fk === "emerald-dual-matte"
      ? "#103524"
      : fk === "gunmetal-brass"
        ? "#2a2f36"
        : "#121318";
  ctx.fillRect(0, 0, width, height);
  ctx.restore();
  drawOuterBorder("rgba(218, 190, 126, 0.35)");

  if (spec.textureUrl) {
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.onload = () => {
      if (cancelled) return;
      ctx.clearRect(0, 0, width, height);
      ctx.save();
      clipCard();
      ctx.drawImage(img, 0, 0, width, height);
      if (fk === "gunmetal-brass" || fk === "gilded-foil-obsidian") {
        drawGlossOverlay(0.45);
      } else {
        drawMatteOverlay();
      }
      ctx.restore();
      drawOuterBorder("rgba(218, 190, 126, 0.42)");
      options?.onReady?.();
    };
    img.src = spec.textureUrl;
  } else {
    options?.onReady?.();
  }

  return () => {
    cancelled = true;
  };
}

export function mountCosmeticSleeve3D(
  options: MountCosmeticSleeve3DOptions,
): CosmeticSleeve3DHandle {
  const { container, spec, cardFaceUrl, cardBackStyle, magicBackUrl, height } =
    options;

  let autoRotate = options.autoRotate;
  let cameraGoal: { pos: THREE.Vector3; target: THREE.Vector3 } | null = null;
  let disposed = false;

  const width = Math.max(120, container.clientWidth || 320);
  let renderer: THREE.WebGLRenderer;
  try {
    renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
  } catch {
    // Graceful 2D canvas fallback for non-WebGL unit test environments.
    const fallback = document.createElement("canvas");
    const aspectW = Math.max(120, Math.round(height * (5 / 7)));
    fallback.width = aspectW;
    fallback.height = height;
    fallback.style.width = `${aspectW}px`;
    fallback.style.height = `${height}px`;
    fallback.style.display = "block";
    fallback.style.margin = "0 auto";
    container.replaceChildren(fallback);
    const ctx = fallback.getContext("2d");
    const cancelPaint = ctx
      ? paintCosmeticSleeve2D(ctx, aspectW, height, spec, { magicBackUrl })
      : () => {};
    return {
      setCameraPreset() {},
      setAutoRotate() {},
      dispose() {
        cancelPaint();
      },
    };
  }
  renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
  renderer.setSize(width, height);
  renderer.outputColorSpace = THREE.SRGBColorSpace;
  renderer.toneMapping = THREE.ACESFilmicToneMapping;
  renderer.toneMappingExposure = 1.14;
  renderer.shadowMap.enabled = true;
  renderer.shadowMap.type = THREE.PCFSoftShadowMap;
  container.replaceChildren(renderer.domElement);

  const scene = new THREE.Scene();
  const pmrem = new THREE.PMREMGenerator(renderer);
  const envTarget = pmrem.fromScene(new RoomEnvironment(), 0.04);
  scene.environment = envTarget.texture;
  scene.environmentIntensity = 0.95;
  pmrem.dispose();

  const initialPose = cameraPoseForPreset(options.cameraPreset, width / height);
  const camera = new THREE.PerspectiveCamera(34, width / height, 0.1, 40);
  camera.position.copy(initialPose.pos);

  const controls = new OrbitControls(camera, renderer.domElement);
  controls.enableDamping = true;
  controls.dampingFactor = 0.08;
  controls.minDistance = 2.4;
  controls.maxDistance = 9.5;
  controls.target.copy(initialPose.target);
  controls.update();

  const stopTween = (): void => {
    cameraGoal = null;
  };
  controls.addEventListener("start", stopTween);

  scene.add(new THREE.HemisphereLight(0xf6eedf, 0x1d2333, 0.95));
  const worldLightPos1 = new THREE.Vector3(-3.2, 4.4, -4.6);
  const worldLightPos2 = new THREE.Vector3(3.4, 3.0, 4.5);
  const worldLightPos3 = new THREE.Vector3(2.8, 3.8, -3.4);

  const keyLight = new THREE.DirectionalLight(0xfff1d6, 2.5);
  keyLight.position.copy(worldLightPos1);
  keyLight.castShadow = true;
  keyLight.shadow.mapSize.set(1024, 1024);
  scene.add(keyLight);

  const frontFill = new THREE.DirectionalLight(0xd7e7ff, 1.55);
  frontFill.position.copy(worldLightPos2);
  scene.add(frontFill);

  const rimLight = new THREE.DirectionalLight(0xffe09a, 1.55);
  rimLight.position.copy(worldLightPos3);
  scene.add(rimLight);

  const dynUniforms: DynamicFoilUniforms = {
    uViewL1: { value: worldLightPos1.clone().normalize() },
    uViewL2: { value: worldLightPos2.clone().normalize() },
    uViewL3: { value: worldLightPos3.clone().normalize() },
    uViewT: { value: new THREE.Vector3(1, 0, 0) },
    uViewB: { value: new THREE.Vector3(0, 1, 0) },
  };

  const disposableTextures: THREE.Texture[] = [];
  const disposableGeometries: THREE.BufferGeometry[] = [];
  const disposableMaterials: THREE.Material[] = [];

  const trackTex = <T extends THREE.Texture>(t: T): T => {
    disposableTextures.push(t);
    return t;
  };
  const trackGeo = <T extends THREE.BufferGeometry>(g: T): T => {
    disposableGeometries.push(g);
    return g;
  };
  const trackMat = <T extends THREE.Material>(m: T): T => {
    disposableMaterials.push(m);
    return m;
  };

  const plinth = new THREE.Mesh(
    trackGeo(new THREE.CylinderGeometry(3.2, 3.4, 0.1, 48)),
    trackMat(
      new THREE.MeshStandardMaterial({
        color: 0x05070c,
        roughness: 0.92,
        metalness: 0.04,
      }),
    ),
  );
  plinth.position.y = -2.14;
  plinth.receiveShadow = true;
  scene.add(plinth);

  const root = new THREE.Group();
  scene.add(root);

  const microMaps = createMatteSleeveMicroMaps();
  const brushedNormal = trackTex(createBrushedMetalNormalMap());
  const loader = new THREE.TextureLoader();
  loader.setCrossOrigin("anonymous");

  // 1. REAL 3D CARD INSIDE (flat smooth cardstock on BOTH front and back)
  const cardShape = createCardSilhouette(CARD_WIDTH, CARD_HEIGHT, 0.12);
  const cardStock = new THREE.Mesh(
    trackGeo(createCardStockGeometry(cardShape)),
    trackMat(new THREE.MeshStandardMaterial({ color: 0x16181f, roughness: 0.6 })),
  );
  cardStock.castShadow = true;
  root.add(cardStock);

  const cardFaceGeo = trackGeo(
    createMappedFaceGeometry(cardShape, CARD_WIDTH, CARD_HEIGHT, 14),
  );
  const cardFrontMat = trackMat(
    new THREE.MeshStandardMaterial({
      color: 0xffffff,
      roughness: 0.34,
      metalness: 0.04,
    }),
  );
  const corsCardFaceUrl = cardFaceUrl.includes("?")
    ? `${cardFaceUrl}&cors=1`
    : `${cardFaceUrl}?cors=1`;
  loader.load(corsCardFaceUrl, (tex: THREE.Texture) => {
    if (disposed) {
      tex.dispose();
      return;
    }
    tex.colorSpace = THREE.SRGBColorSpace;
    tex.anisotropy = 8;
    trackTex(tex);
    cardFrontMat.map = tex;
    cardFrontMat.needsUpdate = true;
  });
  const cardFrontMesh = new THREE.Mesh(cardFaceGeo, cardFrontMat);
  cardFrontMesh.position.z = 0.0072 * CARD_THICKNESS_SCALE + 0.002;
  root.add(cardFrontMesh);

  const cardBackMat = trackMat(
    new THREE.MeshPhysicalMaterial({
      color: 0xffffff,
      roughness: 0.34,
      metalness: 0.04,
      clearcoat: 0.16,
      clearcoatRoughness: 0.28,
      envMapIntensity: 1.1,
    }),
  );

  const effectiveBackStyle: CardBack3DStyle =
    spec.finishKind === "bare-card" && spec.defaultBackStyle
      ? spec.defaultBackStyle
      : cardBackStyle;

  if (effectiveBackStyle === "classic-magic") {
    const corsMagicUrl = magicBackUrl.includes("?")
      ? `${magicBackUrl}&cors=1`
      : `${magicBackUrl}?cors=1`;
    loader.load(corsMagicUrl, (tex: THREE.Texture) => {
      if (disposed) {
        tex.dispose();
        return;
      }
      tex.colorSpace = THREE.SRGBColorSpace;
      tex.anisotropy = 8;
      trackTex(tex);
      cardBackMat.map = tex;
      cardBackMat.needsUpdate = true;
    });
  } else if (effectiveBackStyle === "spellwake-gilded-store") {
    const { albedo, metallicMask, roughnessMask } =
      createSpellwakeGildedStoreBackTexture();
    trackTex(albedo);
    trackTex(metallicMask);
    trackTex(roughnessMask);
    cardBackMat.map = albedo;
    cardBackMat.metalnessMap = metallicMask;
    cardBackMat.roughnessMap = roughnessMask;
    cardBackMat.metalness = 0.96;
    cardBackMat.roughness = 0.65;
    cardBackMat.clearcoat = 0.45;
    cardBackMat.clearcoatRoughness = 0.14;
    cardBackMat.envMapIntensity = 2.3;
    // Dynamic world-light liquid gold + micro-flake sparkle (zero static baked dots!)
    patchDynamicMetallicSparkleShader(cardBackMat, metallicMask, dynUniforms, {
      warmTint: 0xffc64a,
      brightTint: 0xfff0b2,
      maskMin: 0.35,
      maskMax: 0.85,
      intensity: 1.15,
      cacheTag: "gilded-back",
    });
    cardBackMat.needsUpdate = true;
  } else {
    const { albedo, metallicMask, roughnessMask } =
      createSpellwakeMidnightDefaultTexture();
    trackTex(albedo);
    trackTex(metallicMask);
    trackTex(roughnessMask);
    cardBackMat.map = albedo;
    cardBackMat.metalnessMap = metallicMask;
    cardBackMat.roughnessMap = roughnessMask;
    cardBackMat.metalness = 0.42;
    cardBackMat.roughness = 0.54;
    cardBackMat.clearcoat = 0.22;
    cardBackMat.clearcoatRoughness = 0.28;
    cardBackMat.needsUpdate = true;
  }

  const cardBackMesh = new THREE.Mesh(cardFaceGeo, cardBackMat);
  cardBackMesh.rotation.y = Math.PI;
  cardBackMesh.position.z = -(0.0072 * CARD_THICKNESS_SCALE + 0.002);
  root.add(cardBackMesh);

  // 2. REAL 3D SLEEVE SHELL
  if (spec.finishKind === "clear-rigid-toploader") {
    const toploader = createSeamlessRigidToploaderGroup(trackGeo, trackMat);
    root.add(toploader);
  } else if (spec.finishKind !== "bare-card") {
    const sleeveShape = createCardSilhouette(
      SLEEVE_WIDTH,
      SLEEVE_HEIGHT,
      SLEEVE_CORNER_RADIUS,
    );
    const contour = sleeveShape.getPoints(32);
    const panelScaleX = 2.52 / SLEEVE_WIDTH;
    const panelScaleY = (3.55 + SLEEVE_HEIGHT) / 2 / SLEEVE_HEIGHT;
    const panelOffsetY = (SLEEVE_HEIGHT - 3.55) / 4;
    const backZ = -0.017;
    const frontZ = 0.015;

    const filmFaceGeo = trackGeo(
      createMappedFaceGeometry(sleeveShape, SLEEVE_WIDTH, SLEEVE_HEIGHT, 20),
    );
    filmFaceGeo.scale(panelScaleX, panelScaleY, 1);
    filmFaceGeo.translate(0, panelOffsetY, 0);

    const filmStockGeo = trackGeo(
      new THREE.ExtrudeGeometry(sleeveShape, {
        depth: 0.005,
        bevelEnabled: false,
        curveSegments: 16,
        steps: 1,
      }),
    );
    filmStockGeo.translate(0, 0, -0.0155);
    filmStockGeo.scale(panelScaleX * 0.996, panelScaleY * 0.996, 1);
    filmStockGeo.translate(0, panelOffsetY, 0);

    const pinchedSeamGeo = trackGeo(
      createPressedSleeveSeam(contour, {
        panelScaleX,
        panelScaleY,
        panelOffsetY,
        backZ,
        frontZ,
        sealThickness: 0.0018,
        openingY: SLEEVE_HEIGHT / 2 - 0.0001,
      }),
    );

    const isMatte =
      spec.finishKind === "midnight-default-matte" ||
      spec.finishKind === "charcoal-default-matte" ||
      spec.finishKind === "solid-color-matte" ||
      spec.finishKind === "emerald-dual-matte" ||
      spec.finishKind === "gilded-foil-obsidian";

    const isDualMatte = spec.finishKind === "emerald-dual-matte";
    const solidPigment = spec.solidHex ?? 0x88101c;

    const stockColor =
      spec.finishKind === "solid-color-matte" ||
      spec.finishKind === "solid-color-gloss"
        ? shadeHex(solidPigment, 0.72)
        : spec.finishKind === "ruby-mirror-gloss"
          ? 0x4b0510
          : spec.finishKind === "emerald-dual-matte"
            ? 0x0f3b24
            : spec.finishKind === "gunmetal-brass"
              ? 0x333842
              : spec.finishKind === "midnight-default-matte" ||
                  spec.finishKind === "midnight-default-gloss"
                ? 0x111a2e
                : 0x15171d;

    const sleeveStockMesh = new THREE.Mesh(
      filmStockGeo,
      trackMat(
        new THREE.MeshStandardMaterial({
          color: stockColor,
          roughness: isMatte ? 0.65 : 0.22,
          metalness: spec.finishKind === "gunmetal-brass" ? 0.55 : 0.04,
        }),
      ),
    );
    sleeveStockMesh.castShadow = true;
    root.add(sleeveStockMesh);

    const seamMesh = new THREE.Mesh(
      pinchedSeamGeo,
      trackMat(
        new THREE.MeshPhysicalMaterial({
          color: isDualMatte ? 0x0d2b1c : stockColor,
          roughness: isMatte ? 0.42 : 0.14,
          metalness: spec.finishKind === "gunmetal-brass" ? 0.48 : 0.05,
          clearcoat: isMatte ? 0.25 : 0.92,
          clearcoatRoughness: isMatte ? 0.35 : 0.06,
          specularIntensity: 0.72,
          envMapIntensity: 1.25,
          side: THREE.DoubleSide,
        }),
      ),
    );
    seamMesh.castShadow = true;
    root.add(seamMesh);

    const innerLinerGeo = trackGeo(filmFaceGeo.clone());
    const innerLinerMesh = new THREE.Mesh(
      innerLinerGeo,
      trackMat(
        new THREE.MeshStandardMaterial({
          color: isDualMatte ? 0x050608 : stockColor,
          roughness: 0.78,
        }),
      ),
    );
    innerLinerMesh.position.z = backZ + 0.004;
    root.add(innerLinerMesh);

    const frontFilmMesh = new THREE.Mesh(
      filmFaceGeo,
      trackMat(
        new THREE.MeshPhysicalMaterial({
          color: 0xffffff,
          transparent: true,
          opacity: 0.13,
          roughness: 0.07,
          metalness: 0.0,
          clearcoat: 1.0,
          clearcoatRoughness: 0.04,
          specularIntensity: 0.95,
          envMapIntensity: 1.2,
          depthWrite: false,
        }),
      ),
    );
    frontFilmMesh.position.z = frontZ;
    frontFilmMesh.renderOrder = 1;
    root.add(frontFilmMesh);

    const backMat = trackMat(
      new THREE.MeshPhysicalMaterial({
        color: 0xffffff,
        roughness: isMatte ? 0.62 : 0.14,
        metalness: 0.04,
        clearcoat: isMatte ? 0.08 : 0.92,
        clearcoatRoughness: isMatte ? 0.48 : 0.06,
        envMapIntensity: isMatte ? 0.75 : 1.5,
      }),
    );

    if (spec.finishKind === "midnight-default-matte") {
      const { albedo, metallicMask } = createSpellwakeMidnightDefaultTexture();
      trackTex(albedo);
      trackTex(metallicMask);
      backMat.map = albedo;
      backMat.metalnessMap = metallicMask;
      backMat.metalness = 0.48;
      backMat.normalMap = microMaps.normalMap;
      backMat.normalScale = new THREE.Vector2(0.55, 0.55);
      backMat.roughnessMap = microMaps.roughnessMap;
    } else if (spec.finishKind === "midnight-default-gloss") {
      const { albedo, metallicMask } = createSpellwakeMidnightDefaultTexture();
      trackTex(albedo);
      trackTex(metallicMask);
      backMat.map = albedo;
      backMat.metalnessMap = metallicMask;
      backMat.metalness = 0.42;
      backMat.roughness = 0.12;
      backMat.clearcoat = 0.98;
      backMat.clearcoatRoughness = 0.05;
      backMat.specularIntensity = 1.0;
      backMat.envMapIntensity = 1.65;
    } else if (spec.finishKind === "charcoal-default-matte") {
      backMat.color.setHex(0x1f222a);
      backMat.roughness = 0.68;
      backMat.normalMap = microMaps.normalMap;
      backMat.normalScale = new THREE.Vector2(0.62, 0.62);
      backMat.roughnessMap = microMaps.roughnessMap;
    } else if (spec.finishKind === "charcoal-default-gloss") {
      backMat.color.setHex(0x1b1e26);
      backMat.roughness = 0.11;
      backMat.clearcoat = 1.0;
      backMat.clearcoatRoughness = 0.04;
      backMat.specularIntensity = 1.0;
      backMat.envMapIntensity = 1.7;
    } else if (spec.finishKind === "solid-color-matte") {
      backMat.color.setHex(solidPigment);
      backMat.roughness = 0.66;
      backMat.normalMap = microMaps.normalMap;
      backMat.normalScale = new THREE.Vector2(0.6, 0.6);
      backMat.roughnessMap = microMaps.roughnessMap;
    } else if (spec.finishKind === "solid-color-gloss") {
      backMat.color.setHex(solidPigment);
      backMat.roughness = 0.11;
      backMat.clearcoat = 1.0;
      backMat.clearcoatRoughness = 0.045;
      backMat.specularIntensity = 1.0;
      backMat.envMapIntensity = 1.68;
    } else if (spec.finishKind === "ruby-mirror-gloss") {
      const { albedo, metallicMask } = createRubyMirrorTexture();
      trackTex(albedo);
      trackTex(metallicMask);
      backMat.map = albedo;
      backMat.metalnessMap = metallicMask;
      backMat.metalness = 0.32;
      backMat.roughness = 0.035;
      backMat.clearcoat = 1.0;
      backMat.clearcoatRoughness = 0.02;
      backMat.specularIntensity = 1.0;
      backMat.envMapIntensity = 2.25;
    } else if (spec.finishKind === "emerald-dual-matte") {
      backMat.normalMap = microMaps.normalMap;
      backMat.normalScale = new THREE.Vector2(0.52, 0.52);
      backMat.roughnessMap = microMaps.roughnessMap;
      if (spec.textureUrl) {
        loader.load(spec.textureUrl, (tex: THREE.Texture) => {
          if (disposed) {
            tex.dispose();
            return;
          }
          tex.colorSpace = THREE.SRGBColorSpace;
          tex.anisotropy = 8;
          trackTex(tex);
          backMat.map = tex;
          backMat.needsUpdate = true;
        });
      }
    } else if (spec.finishKind === "gunmetal-brass") {
      backMat.normalMap = brushedNormal;
      backMat.normalScale = new THREE.Vector2(0.38, 0.38);
      backMat.metalness = 0.94;
      backMat.roughness = 0.32;
      backMat.clearcoat = 0.52;
      backMat.clearcoatRoughness = 0.14;
      backMat.envMapIntensity = 2.45;
      if (spec.textureUrl) {
        loader.load(spec.textureUrl, (tex: THREE.Texture) => {
          if (disposed) {
            tex.dispose();
            return;
          }
          tex.colorSpace = THREE.SRGBColorSpace;
          tex.anisotropy = 8;
          trackTex(tex);
          backMat.map = tex;
          if (tex.image instanceof HTMLImageElement) {
            const { metalnessMap, roughnessMap } = buildFoilMasksFromImage(
              tex.image,
              "gunmetal-brass",
            );
            trackTex(metalnessMap);
            trackTex(roughnessMap);
            backMat.metalnessMap = metalnessMap;
            backMat.roughnessMap = roughnessMap;
            patchDynamicMetallicSparkleShader(
              backMat,
              metalnessMap,
              dynUniforms,
              {
                warmTint: 0xffbe56,
                brightTint: 0xfff0b8,
                bodyTint: 0xc2d4ed,
                maskMin: 0.65,
                maskMax: 0.92,
                intensity: 1.25,
                cacheTag: "gunmetal-brass",
              },
            );
          }
          backMat.needsUpdate = true;
        });
      }
    } else if (spec.finishKind === "prismatic-holo") {
      const { albedo, diffractionMask } =
        createSymmetricalPrismaticHoloTexture();
      trackTex(albedo);
      trackTex(diffractionMask);
      backMat.map = albedo;
      backMat.roughness = 0.12;
      backMat.metalness = 0.36;
      backMat.clearcoat = 1.0;
      backMat.clearcoatRoughness = 0.04;
      backMat.envMapIntensity = 1.75;
      patchDynamicPrismaticHoloShader(backMat, diffractionMask, dynUniforms);
    } else if (spec.finishKind === "gilded-foil-obsidian") {
      backMat.normalMap = microMaps.normalMap;
      backMat.normalScale = new THREE.Vector2(0.45, 0.45);
      backMat.metalness = 0.98;
      backMat.roughness = 0.85;
      backMat.clearcoat = 0.35;
      backMat.clearcoatRoughness = 0.16;
      backMat.envMapIntensity = 2.55;
      if (spec.textureUrl) {
        loader.load(spec.textureUrl, (tex: THREE.Texture) => {
          if (disposed) {
            tex.dispose();
            return;
          }
          tex.colorSpace = THREE.SRGBColorSpace;
          tex.anisotropy = 8;
          trackTex(tex);
          backMat.map = tex;
          if (tex.image instanceof HTMLImageElement) {
            const { metalnessMap, roughnessMap } = buildFoilMasksFromImage(
              tex.image,
              "gold-foil",
            );
            trackTex(metalnessMap);
            trackTex(roughnessMap);
            backMat.metalnessMap = metalnessMap;
            backMat.roughnessMap = roughnessMap;
            patchDynamicMetallicSparkleShader(
              backMat,
              metalnessMap,
              dynUniforms,
              {
                warmTint: 0xffc444,
                brightTint: 0xfff2ba,
                maskMin: 0.32,
                maskMax: 0.85,
                intensity: 1.35,
                cacheTag: "gilded-obsidian-sleeve",
              },
            );
          }
          backMat.needsUpdate = true;
        });
      }
    }

    const sleeveBackMesh = new THREE.Mesh(filmFaceGeo, backMat);
    sleeveBackMesh.rotation.y = Math.PI;
    sleeveBackMesh.position.z = backZ - 0.0006;
    root.add(sleeveBackMesh);
  }

  let frameId = 0;
  const clock = new THREE.Clock();
  const tmpL1 = new THREE.Vector3();
  const tmpL2 = new THREE.Vector3();
  const tmpL3 = new THREE.Vector3();
  const tmpT = new THREE.Vector3();
  const tmpB = new THREE.Vector3();
  const worldToViewMat = new THREE.Matrix3();
  const cardWorldMat = new THREE.Matrix3();

  const animate = (): void => {
    if (disposed) return;
    frameId = requestAnimationFrame(animate);
    const dt = Math.min(clock.getDelta(), 0.05);

    if (cameraGoal) {
      camera.position.lerp(cameraGoal.pos, Math.min(1, dt * 7));
      controls.target.lerp(cameraGoal.target, Math.min(1, dt * 7));
      if (
        camera.position.distanceTo(cameraGoal.pos) < 0.02 &&
        controls.target.distanceTo(cameraGoal.target) < 0.02
      ) {
        cameraGoal = null;
      }
    }

    if (autoRotate) {
      root.rotation.y += dt * 0.48;
    }

    controls.update();
    camera.updateMatrixWorld();
    root.updateMatrixWorld();

    // Transform fixed world studio lights + card local tangent axes into current camera view space every frame!
    worldToViewMat.setFromMatrix4(camera.matrixWorldInverse);
    dynUniforms.uViewL1.value
      .copy(tmpL1.copy(worldLightPos1).normalize())
      .applyMatrix3(worldToViewMat)
      .normalize();
    dynUniforms.uViewL2.value
      .copy(tmpL2.copy(worldLightPos2).normalize())
      .applyMatrix3(worldToViewMat)
      .normalize();
    dynUniforms.uViewL3.value
      .copy(tmpL3.copy(worldLightPos3).normalize())
      .applyMatrix3(worldToViewMat)
      .normalize();

    cardWorldMat.setFromMatrix4(root.matrixWorld);
    dynUniforms.uViewT.value
      .copy(tmpT.set(1, 0, 0).applyMatrix3(cardWorldMat))
      .applyMatrix3(worldToViewMat)
      .normalize();
    dynUniforms.uViewB.value
      .copy(tmpB.set(0, 1, 0).applyMatrix3(cardWorldMat))
      .applyMatrix3(worldToViewMat)
      .normalize();

    renderer.render(scene, camera);
  };
  animate();

  const onResize = (): void => {
    if (disposed) return;
    const nextW = Math.max(120, container.clientWidth || 320);
    camera.aspect = nextW / height;
    camera.updateProjectionMatrix();
    renderer.setSize(nextW, height);
  };
  const ro = new ResizeObserver(onResize);
  ro.observe(container);

  return {
    setCameraPreset(preset: Sleeve3DCameraPreset) {
      cameraGoal = cameraPoseForPreset(preset, camera.aspect);
    },
    setAutoRotate(enabled: boolean) {
      autoRotate = enabled;
    },
    dispose() {
      if (disposed) return;
      disposed = true;
      cancelAnimationFrame(frameId);
      ro.disconnect();
      controls.removeEventListener("start", stopTween);
      controls.dispose();
      microMaps.normalMap.dispose();
      microMaps.roughnessMap.dispose();
      for (const t of disposableTextures) t.dispose();
      for (const g of disposableGeometries) g.dispose();
      for (const m of disposableMaterials) m.dispose();
      envTarget.dispose();
      renderer.dispose();
    },
  };
}
