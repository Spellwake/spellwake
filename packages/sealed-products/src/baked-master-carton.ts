import * as THREE from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import type { SealedProductSkin } from "./product-spec";

/**
 * Baked 3D Wholesale 6-Box Master Case Carton (`master_carton.glb`) loader,
 * dynamic Scryfall runtime PBR skinner (ribbed corrugated kraft shipping carton,
 * set-branded industrial stencil, white thermal FACTORY SEALED wholesale manifest
 * barcode sticker, 4 articulated RSC flaps + packing tape, and 6 authentic flat
 * landscape inner Booster Display Boxes), and calm zero-clip opening choreography.
 */

export const BAKED_MASTER_CARTON_MODEL_URL =
  "/models/sealed/master_carton.glb";

const NATIVE_MC_W = 0.42;
const NATIVE_MC_H = 0.214;
const TARGET_MC_W = 1.92;

let masterCartonTemplatePromise: Promise<THREE.Group> | null = null;

function resolveAssetUrl(path: string): string {
  const base =
    typeof import.meta !== "undefined" &&
    typeof (import.meta as { env?: { BASE_URL?: string } }).env?.BASE_URL ===
      "string"
      ? (import.meta as { env: { BASE_URL: string } }).env.BASE_URL
      : "/";
  return `${base.replace(/\/$/, "")}/${path.replace(/^\//, "")}`;
}

/** Load and cache the shared `master_carton.glb` scene template. */
export function loadBakedMasterCartonTemplate(): Promise<THREE.Group> {
  if (masterCartonTemplatePromise) return masterCartonTemplatePromise;
  masterCartonTemplatePromise = (async () => {
    const loader = new GLTFLoader();
    const gltf = await loader.loadAsync(
      resolveAssetUrl(BAKED_MASTER_CARTON_MODEL_URL),
    );
    gltf.scene.updateMatrixWorld(true);
    return gltf.scene;
  })().catch((err) => {
    masterCartonTemplatePromise = null;
    throw err;
  });
  return masterCartonTemplatePromise;
}

function intToRgb(hex: number): [number, number, number] {
  return [(hex >> 16) & 255, (hex >> 8) & 255, hex & 255];
}

function rgbStr(c: readonly [number, number, number], a = 1): string {
  return a >= 1
    ? `rgb(${c[0]}, ${c[1]}, ${c[2]})`
    : `rgba(${c[0]}, ${c[1]}, ${c[2]}, ${a})`;
}

function mixRgb(
  a: readonly [number, number, number],
  b: readonly [number, number, number],
  t: number,
): [number, number, number] {
  return [
    Math.min(255, Math.round(a[0] * (1 - t) + b[0] * t)),
    Math.min(255, Math.round(a[1] * (1 - t) + b[1] * t)),
    Math.min(255, Math.round(a[2] * (1 - t) + b[2] * t)),
  ];
}

async function fetchImageCors(
  url: string | null | undefined,
): Promise<ImageBitmap | HTMLImageElement | null> {
  if (!url) return null;
  try {
    const res = await fetch(url, { mode: "cors", credentials: "omit" });
    if (!res.ok) return null;
    const blob = await res.blob();
    if (typeof createImageBitmap === "function") {
      try {
        return await createImageBitmap(blob);
      } catch {
        // Fallback for SVG blobs.
      }
    }
    const objectUrl = URL.createObjectURL(blob);
    try {
      return await new Promise<HTMLImageElement | null>((resolve) => {
        const img = new Image();
        img.onload = () => resolve(img);
        img.onerror = () => resolve(null);
        img.src = objectUrl;
      });
    } finally {
      URL.revokeObjectURL(objectUrl);
    }
  } catch {
    return null;
  }
}

function renderTintedSymbol(
  symbolImg: ImageBitmap | HTMLImageElement | null,
  size: number,
  color: string,
): HTMLCanvasElement | null {
  if (!symbolImg) return null;
  const sc = document.createElement("canvas");
  sc.width = size;
  sc.height = size;
  const sctx = sc.getContext("2d");
  if (!sctx) return null;
  const sw =
    "naturalWidth" in symbolImg ? symbolImg.naturalWidth : symbolImg.width;
  const sh =
    "naturalHeight" in symbolImg ? symbolImg.naturalHeight : symbolImg.height;
  const ratio = sw > 0 && sh > 0 ? Math.min(size / sw, size / sh) : 1;
  const dw = sw * ratio;
  const dh = sh * ratio;
  sctx.drawImage(symbolImg, (size - dw) / 2, (size - dh) / 2, dw, dh);
  sctx.globalCompositeOperation = "source-in";
  sctx.fillStyle = color;
  sctx.fillRect(0, 0, size, size);
  return sc;
}

function drawCoverImage(
  ctx: CanvasRenderingContext2D,
  img: ImageBitmap | HTMLImageElement,
  dx: number,
  dy: number,
  dw: number,
  dh: number,
): void {
  const sw = "naturalWidth" in img ? img.naturalWidth : img.width;
  const sh = "naturalHeight" in img ? img.naturalHeight : img.height;
  if (sw <= 0 || sh <= 0) return;
  const targetAr = dw / dh;
  const srcAr = sw / sh;
  let sx = 0;
  let sy = 0;
  let cw = sw;
  let ch = sh;
  if (srcAr > targetAr) {
    cw = sh * targetAr;
    sx = (sw - cw) / 2;
  } else {
    ch = sw / targetAr;
    sy = (sh - ch) / 2;
  }
  ctx.drawImage(img, sx, sy, cw, ch, dx, dy, dw, dh);
}

function makeCanvasTexture(
  canvas: HTMLCanvasElement,
  srgb: boolean,
): THREE.CanvasTexture {
  const tex = new THREE.CanvasTexture(canvas);
  tex.flipY = false;
  tex.colorSpace = srgb ? THREE.SRGBColorSpace : THREE.NoColorSpace;
  tex.anisotropy = 4;
  tex.wrapS = THREE.ClampToEdgeWrapping;
  tex.wrapT = THREE.ClampToEdgeWrapping;
  tex.needsUpdate = true;
  return tex;
}

function fillRibbedKraft(
  ctx: CanvasRenderingContext2D,
  bumpCtx: CanvasRenderingContext2D,
  width: number,
  height: number,
): void {
  const grad = ctx.createLinearGradient(0, 0, 0, height);
  grad.addColorStop(0, "#d7b48b");
  grad.addColorStop(0.5, "#ccaa80");
  grad.addColorStop(1, "#be9a70");
  ctx.fillStyle = grad;
  ctx.fillRect(0, 0, width, height);

  bumpCtx.fillStyle = "rgb(128, 128, 128)";
  bumpCtx.fillRect(0, 0, width, height);

  // Subtle horizontal corrugated cardboard ribs
  for (let y = 0; y < height; y += 7) {
    ctx.fillStyle = "rgba(88, 60, 32, 0.08)";
    ctx.fillRect(0, y, width, 2);
    ctx.fillStyle = "rgba(255, 240, 215, 0.06)";
    ctx.fillRect(0, y + 3, width, 2);

    bumpCtx.fillStyle = "rgb(104, 104, 104)";
    bumpCtx.fillRect(0, y, width, 2);
    bumpCtx.fillStyle = "rgb(152, 152, 152)";
    bumpCtx.fillRect(0, y + 3, width, 2);
  }
}

function drawHandlingArrows(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  size: number,
  ink: string,
): void {
  ctx.save();
  ctx.strokeStyle = ink;
  ctx.fillStyle = ink;
  ctx.lineWidth = 2.5;
  ctx.strokeRect(x, y, size, size);
  for (const ax of [x + size * 0.34, x + size * 0.66]) {
    ctx.beginPath();
    ctx.moveTo(ax, y + size * 0.76);
    ctx.lineTo(ax, y + size * 0.28);
    ctx.stroke();
    ctx.beginPath();
    ctx.moveTo(ax, y + size * 0.2);
    ctx.lineTo(ax - size * 0.1, y + size * 0.36);
    ctx.lineTo(ax + size * 0.1, y + size * 0.36);
    ctx.closePath();
    ctx.fill();
  }
  ctx.fillRect(x + size * 0.2, y + size * 0.82, size * 0.6, 2.5);
  ctx.restore();
}

interface CartonPanelTextures {
  albedo: THREE.CanvasTexture;
  bump: THREE.CanvasTexture;
  dispose: () => void;
}

function paintMasterCartonFront(
  skin: SealedProductSkin,
  symbolImg: ImageBitmap | HTMLImageElement | null,
): CartonPanelTextures {
  const width = 1024;
  const height = 520;
  const primary = intToRgb(skin.primaryColor);
  const stencilRgb = mixRgb(primary, [20, 24, 22], 0.45);
  const stencilCss = rgbStr(stencilRgb, 0.94);

  const albedoC = document.createElement("canvas");
  albedoC.width = width;
  albedoC.height = height;
  const ctx = albedoC.getContext("2d")!;

  const bumpC = document.createElement("canvas");
  bumpC.width = width;
  bumpC.height = height;
  const bCtx = bumpC.getContext("2d")!;

  fillRibbedKraft(ctx, bCtx, width, height);

  // Double industrial stencil border
  ctx.strokeStyle = stencilCss;
  ctx.lineWidth = 3;
  ctx.strokeRect(20, 20, width - 40, height - 40);
  ctx.lineWidth = 1.5;
  ctx.strokeRect(30, 30, width - 60, height - 60);

  // Left-center stencil zone (leaving right 28% for thermal manifest label)
  const leftCx = width * 0.36;
  const symSize = 86;
  const symY = 92;
  if (symbolImg) {
    const stamp = renderTintedSymbol(symbolImg, symSize, stencilCss);
    if (stamp) ctx.drawImage(stamp, Math.round(leftCx - symSize / 2), symY);
  }

  const displayName = (skin.title || "MASTER CASE").trim().toUpperCase();
  let titlePx = 56;
  ctx.font = `700 ${titlePx}px Georgia, "Times New Roman", serif`;
  while (titlePx > 26 && ctx.measureText(displayName).width > width * 0.52) {
    titlePx -= 2;
    ctx.font = `700 ${titlePx}px Georgia, "Times New Roman", serif`;
  }
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillStyle = stencilCss;
  ctx.fillText(displayName, leftCx, symY + symSize + 44);

  // Dark stencil pill bar: handle callers passing either box count (6) or total boosters (216)
  const rawCount = skin.packCount ?? 6;
  const boxCount =
    rawCount >= 24 ? Math.max(1, Math.round(rawCount / 36)) : Math.max(1, Math.round(rawCount));
  const totalPacks = rawCount >= 24 ? rawCount : boxCount * 36;
  const pillTxt = (
    skin.contentsLineOverride ??
    `MASTER CASE  ·  ${boxCount} BOOSTER DISPLAY BOXES`
  )
    .trim()
    .toUpperCase();
  ctx.font = '700 18px system-ui, -apple-system, "Segoe UI", sans-serif';
  const pillW = Math.min(width * 0.56, ctx.measureText(pillTxt).width + 36);
  const pillH = 34;
  const pillY = symY + symSize + 86;
  ctx.beginPath();
  ctx.roundRect(leftCx - pillW / 2, pillY, pillW, pillH, 6);
  ctx.fillStyle = stencilCss;
  ctx.fill();
  ctx.fillStyle = "#f4e6c6";
  ctx.fillText(pillTxt, leftCx, pillY + pillH / 2 + 1);

  drawHandlingArrows(ctx, 52, height - 102, 54, stencilCss);

  // White thermal FACTORY SEALED wholesale manifest sticker on the right
  const lx = Math.round(width * 0.72);
  const ly = 56;
  const lw = Math.round(width * 0.23);
  const lh = height - 112;
  ctx.save();
  ctx.fillStyle = "#f6f5f0";
  ctx.strokeStyle = "rgba(30, 32, 36, 0.45)";
  ctx.lineWidth = 2;
  ctx.beginPath();
  ctx.roundRect(lx, ly, lw, lh, 10);
  ctx.fill();
  ctx.stroke();

  // Header strip on thermal sticker
  ctx.fillStyle = stencilCss;
  ctx.beginPath();
  ctx.roundRect(lx + 10, ly + 10, lw - 20, 42, 4);
  ctx.fill();
  ctx.fillStyle = "#f8f4ea";
  ctx.font = '700 19px system-ui, -apple-system, "Segoe UI", sans-serif';
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillText("FACTORY SEALED", lx + lw / 2, ly + 32);

  // Manifest metadata lines
  const code = (skin.setCode || "MTG").toUpperCase();
  const caseCode = String(boxCount).padStart(2, "0");
  const rows: readonly [string, string][] = [
    ["SET:", displayName.slice(0, 14)],
    ["SKU:", `SW-${code}-CASE${caseCode}`],
    ["QTY:", `${boxCount} DISPLAY BOXES`],
    ["PACKS:", `${totalPacks} BOOSTERS`],
    ["WT:", "6.4 KG / 14.1 LB"],
  ];
  ctx.textAlign = "left";
  ctx.font = '600 13px ui-monospace, SFMono-Regular, Menlo, monospace';
  rows.forEach(([k, v], i) => {
    const ry = ly + 78 + i * 32;
    ctx.fillStyle = "#48505a";
    ctx.fillText(k, lx + 16, ry);
    ctx.fillStyle = "#181c22";
    ctx.fillText(v, lx + 74, ry);
  });

  // Crisp barcode at bottom of thermal sticker
  const bx0 = lx + 16;
  const bw = lw - 32;
  const by = ly + lh - 98;
  const bh = 62;
  ctx.fillStyle = "#12151a";
  let bx = bx0;
  let seed = code.charCodeAt(0) * 31 + 17;
  while (bx < bx0 + bw - 4) {
    seed = (seed * 1103515245 + 12345) & 0x7fffffff;
    const barW = (seed % 3) + 1.5;
    const gapW = ((seed >> 4) % 3) + 1.5;
    ctx.fillRect(bx, by, barW, bh);
    bx += barW + gapW;
  }
  ctx.font = '600 11px ui-monospace, SFMono-Regular, Menlo, monospace';
  ctx.textAlign = "center";
  ctx.fillStyle = "#3a404a";
  ctx.fillText(`* SW-${code}-CASE${caseCode}-0001 *`, lx + lw / 2, by + bh + 16);
  ctx.restore();

  const albedo = makeCanvasTexture(albedoC, true);
  const bump = makeCanvasTexture(bumpC, false);
  return {
    albedo,
    bump,
    dispose() {
      albedo.dispose();
      bump.dispose();
    },
  };
}

function paintMasterCartonSide(
  skin: SealedProductSkin,
  symbolImg: ImageBitmap | HTMLImageElement | null,
): CartonPanelTextures {
  const width = 512;
  const height = 520;
  const primary = intToRgb(skin.primaryColor);
  const stencilCss = rgbStr(mixRgb(primary, [20, 24, 22], 0.45), 0.94);

  const albedoC = document.createElement("canvas");
  albedoC.width = width;
  albedoC.height = height;
  const ctx = albedoC.getContext("2d")!;

  const bumpC = document.createElement("canvas");
  bumpC.width = width;
  bumpC.height = height;
  const bCtx = bumpC.getContext("2d")!;

  fillRibbedKraft(ctx, bCtx, width, height);

  ctx.strokeStyle = stencilCss;
  ctx.lineWidth = 3;
  ctx.strokeRect(20, 20, width - 40, height - 40);

  const cx = width / 2;
  if (symbolImg) {
    const symSize = 86;
    const stamp = renderTintedSymbol(symbolImg, symSize, stencilCss);
    if (stamp) ctx.drawImage(stamp, Math.round(cx - symSize / 2), 110);
  }
  ctx.font = '700 40px Georgia, "Times New Roman", serif';
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillStyle = stencilCss;
  ctx.fillText((skin.title || "MASTER CASE").trim().toUpperCase(), cx, 250);

  ctx.font = '700 20px system-ui, -apple-system, "Segoe UI", sans-serif';
  ctx.fillText(`${skin.packCount ?? 6} DISPLAY BOXES`, cx, 300);

  drawHandlingArrows(ctx, 44, height - 98, 52, stencilCss);

  const albedo = makeCanvasTexture(albedoC, true);
  const bump = makeCanvasTexture(bumpC, false);
  return {
    albedo,
    bump,
    dispose() {
      albedo.dispose();
      bump.dispose();
    },
  };
}

function paintPlainKraft(): CartonPanelTextures {
  const width = 512;
  const height = 512;
  const albedoC = document.createElement("canvas");
  albedoC.width = width;
  albedoC.height = height;
  const ctx = albedoC.getContext("2d")!;

  const bumpC = document.createElement("canvas");
  bumpC.width = width;
  bumpC.height = height;
  const bCtx = bumpC.getContext("2d")!;

  fillRibbedKraft(ctx, bCtx, width, height);
  const albedo = makeCanvasTexture(albedoC, true);
  const bump = makeCanvasTexture(bumpC, false);
  return {
    albedo,
    bump,
    dispose() {
      albedo.dispose();
      bump.dispose();
    },
  };
}

function paintInnerDisplayFace(
  width: number,
  height: number,
  skin: SealedProductSkin,
  artImg: ImageBitmap | HTMLImageElement | null,
  symbolImg: ImageBitmap | HTMLImageElement | null,
): THREE.CanvasTexture {
  const primary = intToRgb(skin.primaryColor);
  const accent = intToRgb(skin.accentColor);
  const trim = intToRgb(skin.trimColor);
  const foilTint = mixRgb(accent, [255, 250, 236], 0.34);

  const c = document.createElement("canvas");
  c.width = width;
  c.height = height;
  const ctx = c.getContext("2d")!;

  const bgGrad = ctx.createLinearGradient(0, 0, 0, height);
  bgGrad.addColorStop(0, rgbStr(primary));
  bgGrad.addColorStop(1, rgbStr(trim));
  ctx.fillStyle = bgGrad;
  ctx.fillRect(0, 0, width, height);

  if (artImg) {
    drawCoverImage(ctx, artImg, 0, 0, width, height);
  }
  const scrim = ctx.createLinearGradient(0, height * 0.25, 0, height);
  scrim.addColorStop(0, "rgba(8, 10, 15, 0.1)");
  scrim.addColorStop(0.6, "rgba(8, 10, 15, 0.58)");
  scrim.addColorStop(1, "rgba(8, 10, 15, 0.88)");
  ctx.fillStyle = scrim;
  ctx.fillRect(0, height * 0.25, width, height * 0.75);

  ctx.strokeStyle = rgbStr(accent, 0.92);
  ctx.lineWidth = 4;
  ctx.strokeRect(16, 16, width - 32, height - 32);

  const cx = width / 2;
  const isFrontStrip = height < width * 0.45;
  const symSize = isFrontStrip ? 54 : 88;
  const symY = isFrontStrip ? Math.round(height * 0.12) : Math.round(height * 0.3);
  if (symbolImg) {
    const stamp = renderTintedSymbol(symbolImg, symSize, rgbStr(foilTint, 0.98));
    if (stamp) ctx.drawImage(stamp, Math.round(cx - symSize / 2), symY);
  }

  const displayName = (skin.title || "BOOSTER DISPLAY").trim().toUpperCase();
  let titlePx = isFrontStrip ? 46 : 68;
  ctx.font = `700 ${titlePx}px Georgia, "Times New Roman", serif`;
  while (titlePx > 22 && ctx.measureText(displayName).width > width * 0.84) {
    titlePx -= 2;
    ctx.font = `700 ${titlePx}px Georgia, "Times New Roman", serif`;
  }
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.lineJoin = "round";
  ctx.lineWidth = 7;
  ctx.strokeStyle = "rgba(0, 0, 0, 0.92)";
  const titleY = isFrontStrip ? height * 0.54 : height * 0.6;
  ctx.strokeText(displayName, cx + 2, titleY + 3);
  ctx.fillStyle = "rgb(252, 248, 240)";
  ctx.fillText(displayName, cx, titleY);

  const subTxt = "PLAY BOOSTER DISPLAY  ·  36 PACKS";
  const subPx = isFrontStrip ? 18 : 22;
  ctx.font = `700 ${subPx}px system-ui, -apple-system, "Segoe UI", sans-serif`;
  const pillW = Math.min(width * 0.84, ctx.measureText(subTxt).width + 38);
  const pillH = Math.round(subPx * 1.75);
  const pillY = isFrontStrip ? height * 0.74 : height * 0.75;
  ctx.beginPath();
  ctx.roundRect(cx - pillW / 2, pillY, pillW, pillH, Math.round(pillH * 0.48));
  ctx.fillStyle = "rgba(8, 10, 16, 0.9)";
  ctx.fill();
  ctx.lineWidth = 2.5;
  ctx.strokeStyle = rgbStr(accent, 0.92);
  ctx.stroke();
  ctx.fillStyle = rgbStr(foilTint, 0.98);
  ctx.fillText(subTxt, cx, pillY + pillH / 2 + 1);

  return makeCanvasTexture(c, true);
}

export interface BakedMasterCartonInstance {
  group: THREE.Group;
  setOpenProgress: (progress: number) => void;
  dispose: () => void;
}

/**
 * Instantiate the baked `master_carton.glb`, skin its ribbed corrugated kraft
 * shipping carton, industrial set stencil, white thermal FACTORY SEALED manifest
 * sticker, packing tape, and 6 flat landscape inner Booster Display Boxes, and
 * wire the calm 3-stage RSC flap + hero display box choreography.
 */
export async function createBakedMasterCartonInstance(
  skin: SealedProductSkin,
): Promise<BakedMasterCartonInstance> {
  const uniformScale = TARGET_MC_W / NATIVE_MC_W;

  const [template, artImg, symbolImg] = await Promise.all([
    loadBakedMasterCartonTemplate(),
    fetchImageCors(skin.artUrl),
    fetchImageCors(skin.symbolUrl),
  ]);

  const frontMaps = paintMasterCartonFront(skin, symbolImg);
  const sideMaps = paintMasterCartonSide(skin, symbolImg);
  const kraftMaps = paintPlainKraft();
  const innerTopTex = paintInnerDisplayFace(1024, 660, skin, artImg, symbolImg);
  const innerFrontTex = paintInnerDisplayFace(
    1024,
    330,
    skin,
    artImg,
    symbolImg,
  );

  if (artImg && "close" in artImg) artImg.close();
  if (symbolImg && "close" in symbolImg) symbolImg.close();

  const frontMat = new THREE.MeshPhysicalMaterial({
    map: frontMaps.albedo,
    bumpMap: frontMaps.bump,
    bumpScale: 0.006,
    metalness: 0.02,
    roughness: 0.88,
    envMapIntensity: 0.55,
  });
  const sideMat = new THREE.MeshPhysicalMaterial({
    map: sideMaps.albedo,
    bumpMap: sideMaps.bump,
    bumpScale: 0.006,
    metalness: 0.02,
    roughness: 0.88,
    envMapIntensity: 0.55,
  });
  const kraftMat = new THREE.MeshPhysicalMaterial({
    map: kraftMaps.albedo,
    bumpMap: kraftMaps.bump,
    bumpScale: 0.006,
    metalness: 0.02,
    roughness: 0.88,
    envMapIntensity: 0.55,
  });
  const kraftEdgeMat = new THREE.MeshPhysicalMaterial({
    color: 0xa47d54,
    metalness: 0.02,
    roughness: 0.92,
    envMapIntensity: 0.4,
  });
  const tapeMat = new THREE.MeshPhysicalMaterial({
    color: 0xe8d9be,
    metalness: 0.04,
    roughness: 0.24,
    clearcoat: 0.65,
    clearcoatRoughness: 0.14,
    transparent: true,
    opacity: 0.78,
    envMapIntensity: 1.1,
  });
  const innerTopMat = new THREE.MeshPhysicalMaterial({
    map: innerTopTex,
    metalness: 0.25,
    roughness: 0.34,
    clearcoat: 0.42,
    clearcoatRoughness: 0.14,
    envMapIntensity: 1.15,
  });
  const innerFrontMat = new THREE.MeshPhysicalMaterial({
    map: innerFrontTex,
    metalness: 0.25,
    roughness: 0.34,
    clearcoat: 0.42,
    clearcoatRoughness: 0.14,
    envMapIntensity: 1.15,
  });
  const bodyRgb = mixRgb(intToRgb(skin.primaryColor), [12, 16, 20], 0.45);
  const innerBodyMat = new THREE.MeshPhysicalMaterial({
    color: new THREE.Color(bodyRgb[0] / 255, bodyRgb[1] / 255, bodyRgb[2] / 255),
    metalness: 0.16,
    roughness: 0.42,
    clearcoat: 0.25,
    envMapIntensity: 0.9,
  });

  const cloned = template.clone(true);
  const group = new THREE.Group();
  group.name = "baked-master-carton";
  cloned.scale.setScalar(uniformScale);
  cloned.position.set(0, (-NATIVE_MC_H / 2) * uniformScale, 0);
  group.add(cloned);

  let frontFlap: THREE.Object3D | null = null;
  let backFlap: THREE.Object3D | null = null;
  let leftInnerFlap: THREE.Object3D | null = null;
  let rightInnerFlap: THREE.Object3D | null = null;
  let heroInnerBox: THREE.Object3D | null = null;
  let heroBasePos = new THREE.Vector3();

  const mapMaterialByName = (rawName: string): THREE.Material => {
    const n = rawName.toLowerCase();
    if (n.includes("mcfront")) return frontMat;
    if (n.includes("mcside")) return sideMat;
    if (n.includes("mckraftedge")) return kraftEdgeMat;
    if (n.includes("mckraft")) return kraftMat;
    if (n.includes("mcpackingtape")) return tapeMat;
    if (n.includes("mcinnertop")) return innerTopMat;
    if (n.includes("mcinnerfront")) return innerFrontMat;
    if (n.includes("mcinnerbody")) return innerBodyMat;
    return kraftMat;
  };

  cloned.traverse((node) => {
    const lower = node.name.toLowerCase();
    if (lower.startsWith("frontflap_")) frontFlap = node;
    else if (lower.startsWith("backflap_")) backFlap = node;
    else if (lower.startsWith("leftinnerflap_")) leftInnerFlap = node;
    else if (lower.startsWith("rightinnerflap_")) rightInnerFlap = node;
    else if (lower.startsWith("innerbox_5_")) {
      heroInnerBox = node;
      heroBasePos = node.position.clone();
    }
    if (node instanceof THREE.Mesh) {
      if (Array.isArray(node.material)) {
        node.material = node.material.map((m) =>
          mapMaterialByName(m?.name ?? ""),
        );
      } else {
        node.material = mapMaterialByName(node.material?.name ?? "");
      }
    }
  });

  const setOpenProgress = (progress: number): void => {
    const t = Number.isFinite(progress)
      ? Math.max(0, Math.min(1, progress))
      : 0;

    // Stage 1 (0.00 -> 0.40): Outer RSC flaps open cleanly (+175 deg front, -140 deg back)
    const outerT = Math.max(0, Math.min(1, t / 0.4));
    const sOuter = outerT * outerT * (3 - 2 * outerT);
    if (frontFlap) {
      frontFlap.rotation.x = ((175 * Math.PI) / 180) * sOuter;
    }
    if (backFlap) {
      backFlap.rotation.x = -((140 * Math.PI) / 180) * sOuter;
    }

    // Inner side flaps unfold cleanly outward & downward (0.18 -> 0.46)
    const innerT = Math.max(0, Math.min(1, (t - 0.18) / 0.28));
    const sInner = innerT * innerT * (3 - 2 * innerT);
    if (leftInnerFlap) {
      leftInnerFlap.rotation.z = ((215 * Math.PI) / 180) * sInner;
    }
    if (rightInnerFlap) {
      rightInnerFlap.rotation.z = -((215 * Math.PI) / 180) * sInner;
    }

    // Stage 2 (0.44 -> 0.78): Top-right hero Booster Display Box rises strictly vertically clear of rim
    const liftT = Math.max(0, Math.min(1, (t - 0.44) / 0.34));
    const sLift = liftT * liftT * (3 - 2 * liftT);

    // Stage 3 (0.72 -> 1.00): Glides calmly to center (X=0) & pitches +42 deg forward toward camera
    const poseT = Math.max(0, Math.min(1, (t - 0.72) / 0.28));
    const sPose = poseT * poseT * (3 - 2 * poseT);

    if (heroInnerBox) {
      heroInnerBox.position.set(
        heroBasePos.x * (1 - sPose),
        heroBasePos.y + 0.125 * sLift + 0.015 * sPose,
        heroBasePos.z + 0.02 * sPose,
      );
      heroInnerBox.rotation.set(((42 * Math.PI) / 180) * sPose, 0, 0);
    }
  };

  return {
    group,
    setOpenProgress,
    dispose() {
      frontMaps.dispose();
      sideMaps.dispose();
      kraftMaps.dispose();
      innerTopTex.dispose();
      innerFrontTex.dispose();
      frontMat.dispose();
      sideMat.dispose();
      kraftMat.dispose();
      kraftEdgeMat.dispose();
      tapeMat.dispose();
      innerTopMat.dispose();
      innerFrontMat.dispose();
      innerBodyMat.dispose();
    },
  };
}
