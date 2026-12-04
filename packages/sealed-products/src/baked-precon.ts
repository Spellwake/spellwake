import * as THREE from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import type { SealedProductSkin } from "./product-spec";

/**
 * Baked 3D Commander Precon Deck Box (`commander_precon_box.glb`) loader,
 * dynamic Scryfall runtime PBR skinner (true recessed die-cut glossy acetate
 * display window with metallic bezel, real Foil Commander Face Card, 100-card
 * deck brick, tall side spines, and top tuck-flap with retail hang-tab), and
 * physical 2-stage unboxing motion.
 */

export const BAKED_PRECON_MODEL_URL = "/models/sealed/commander_precon_box.glb";

const NATIVE_PRECON_H = 0.174;
const TARGET_PRECON_H = 1.62;

let preconTemplatePromise: Promise<THREE.Group> | null = null;

function resolveAssetUrl(path: string): string {
  const base =
    typeof import.meta !== "undefined" &&
    typeof (import.meta as { env?: { BASE_URL?: string } }).env?.BASE_URL ===
      "string"
      ? (import.meta as { env: { BASE_URL: string } }).env.BASE_URL
      : "/";
  return `${base.replace(/\/$/, "")}/${path.replace(/^\//, "")}`;
}

/** Load and cache the shared `commander_precon_box.glb` scene template. */
export function loadBakedPreconTemplate(): Promise<THREE.Group> {
  if (preconTemplatePromise) return preconTemplatePromise;
  preconTemplatePromise = (async () => {
    const loader = new GLTFLoader();
    const gltf = await loader.loadAsync(
      resolveAssetUrl(BAKED_PRECON_MODEL_URL),
    );
    gltf.scene.updateMatrixWorld(true);
    return gltf.scene;
  })().catch((err) => {
    preconTemplatePromise = null;
    throw err;
  });
  return preconTemplatePromise;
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

interface PreconPanelTextures {
  albedo: THREE.CanvasTexture;
  roughness: THREE.CanvasTexture;
  metalness: THREE.CanvasTexture;
  bump: THREE.CanvasTexture;
  dispose: () => void;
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

function paintPreconFrontWrap(
  skin: SealedProductSkin,
  artImg: ImageBitmap | HTMLImageElement | null,
  symbolImg: ImageBitmap | HTMLImageElement | null,
): PreconPanelTextures {
  const width = 1024;
  const height = 1510;
  const primary = intToRgb(skin.primaryColor);
  const accent = intToRgb(skin.accentColor);
  const trim = intToRgb(skin.trimColor);
  const foilTint = mixRgb(accent, [255, 250, 236], 0.34);

  const albedoC = document.createElement("canvas");
  albedoC.width = width;
  albedoC.height = height;
  const aCtx = albedoC.getContext("2d")!;

  const roughC = document.createElement("canvas");
  roughC.width = width;
  roughC.height = height;
  const rCtx = roughC.getContext("2d")!;

  const metalC = document.createElement("canvas");
  metalC.width = width;
  metalC.height = height;
  const mCtx = metalC.getContext("2d")!;

  const bumpC = document.createElement("canvas");
  bumpC.width = width;
  bumpC.height = height;
  const bCtx = bumpC.getContext("2d")!;

  rCtx.fillStyle = "rgb(122, 122, 122)";
  rCtx.fillRect(0, 0, width, height);
  mCtx.fillStyle = "rgb(26, 26, 26)";
  mCtx.fillRect(0, 0, width, height);
  bCtx.fillStyle = "rgb(128, 128, 128)";
  bCtx.fillRect(0, 0, width, height);

  // Background key art + cohesive primary color wash
  const bgGrad = aCtx.createLinearGradient(0, 0, 0, height);
  bgGrad.addColorStop(0, rgbStr(mixRgb(primary, trim, 0.25)));
  bgGrad.addColorStop(1, rgbStr(mixRgb(trim, [8, 10, 14], 0.55)));
  aCtx.fillStyle = bgGrad;
  aCtx.fillRect(0, 0, width, height);

  if (artImg) {
    drawCoverImage(aCtx, artImg, 0, 0, width, height);
  }
  aCtx.fillStyle = rgbStr(primary, 0.32);
  aCtx.fillRect(0, 0, width, height);

  // Top header scrim (above die-cut window)
  const topScrim = aCtx.createLinearGradient(0, 0, 0, height * 0.14);
  topScrim.addColorStop(0, rgbStr(trim, 0.72));
  topScrim.addColorStop(1, "rgba(0, 0, 0, 0)");
  aCtx.fillStyle = topScrim;
  aCtx.fillRect(0, 0, width, height * 0.14);

  // Deep bottom footer scrim behind debossed symbol, title & pill badge
  const botScrim = aCtx.createLinearGradient(0, height * 0.6, 0, height);
  botScrim.addColorStop(0, "rgba(8, 10, 15, 0)");
  botScrim.addColorStop(0.35, "rgba(8, 10, 15, 0.72)");
  botScrim.addColorStop(1, "rgba(8, 10, 15, 0.92)");
  aCtx.fillStyle = botScrim;
  aCtx.fillRect(0, height * 0.6, width, height * 0.4);

  // Outer metallic foil border
  const pad = 28;
  aCtx.strokeStyle = rgbStr(accent, 0.92);
  aCtx.lineWidth = 6;
  aCtx.strokeRect(pad, pad, width - pad * 2, height - pad * 2);

  mCtx.strokeStyle = "rgb(240, 240, 240)";
  mCtx.lineWidth = 6;
  mCtx.strokeRect(pad, pad, width - pad * 2, height - pad * 2);

  rCtx.strokeStyle = "rgb(42, 42, 42)";
  rCtx.lineWidth = 6;
  rCtx.strokeRect(pad, pad, width - pad * 2, height - pad * 2);

  bCtx.strokeStyle = "rgb(188, 188, 188)";
  bCtx.lineWidth = 6;
  bCtx.strokeRect(pad, pad, width - pad * 2, height - pad * 2);

  const cx = width / 2;

  // Top header micro-label (centered above the die-cut display window)
  aCtx.font = '700 28px system-ui, -apple-system, "Segoe UI", sans-serif';
  aCtx.textAlign = "center";
  aCtx.textBaseline = "middle";
  const headerTxt = "READY-TO-PLAY 100-CARD DECK";
  aCtx.fillStyle = "rgba(0, 0, 0, 0.85)";
  aCtx.fillText(headerTxt, cx + 2, 74);
  aCtx.fillStyle = rgbStr(foilTint, 0.96);
  aCtx.fillText(headerTxt, cx, 72);

  // Pressed-in debossed hot-foil set symbol centered in footer banner
  const symSize = 114;
  const symX = Math.round(cx - symSize / 2);
  const symY = Math.round(height * 0.655);

  if (symbolImg) {
    const darkStamp = renderTintedSymbol(
      symbolImg,
      symSize,
      "rgba(0, 0, 0, 0.72)",
    );
    const foilStamp = renderTintedSymbol(
      symbolImg,
      symSize,
      rgbStr(foilTint, 0.96),
    );
    const metalStamp = renderTintedSymbol(
      symbolImg,
      symSize,
      "rgb(248, 248, 248)",
    );
    const roughStamp = renderTintedSymbol(
      symbolImg,
      symSize,
      "rgb(30, 30, 30)",
    );
    const debossStamp = renderTintedSymbol(
      symbolImg,
      symSize,
      "rgb(32, 32, 32)",
    );
    if (darkStamp) {
      aCtx.save();
      aCtx.filter = "blur(4px)";
      aCtx.drawImage(darkStamp, symX + 3, symY + 5);
      aCtx.restore();
    }
    if (foilStamp) aCtx.drawImage(foilStamp, symX, symY);
    if (metalStamp) mCtx.drawImage(metalStamp, symX, symY);
    if (roughStamp) rCtx.drawImage(roughStamp, symX, symY);
    if (debossStamp) {
      bCtx.save();
      bCtx.filter = "blur(1.5px)";
      bCtx.drawImage(debossStamp, symX, symY);
      bCtx.restore();
    }
  }

  // Embossed set title with true optical spacing below set symbol
  const displayName = (skin.title || "COMMANDER").trim().toUpperCase();
  let titlePx = 80;
  aCtx.font = `700 ${titlePx}px Georgia, "Times New Roman", serif`;
  while (titlePx > 34 && aCtx.measureText(displayName).width > width * 0.84) {
    titlePx -= 2;
    aCtx.font = `700 ${titlePx}px Georgia, "Times New Roman", serif`;
  }
  aCtx.textAlign = "center";
  aCtx.textBaseline = "alphabetic";
  const tMetrics = aCtx.measureText(displayName);
  const tAscent = tMetrics.actualBoundingBoxAscent || titlePx * 0.74;
  const tDescent = tMetrics.actualBoundingBoxDescent || titlePx * 0.12;
  const titleTopY = symY + symSize + 30;
  const titleBaselineY = titleTopY + tAscent;
  const titleBottomY = titleBaselineY + tDescent;

  aCtx.lineJoin = "round";
  aCtx.lineWidth = 10;
  aCtx.strokeStyle = "rgba(0, 0, 0, 0.9)";
  aCtx.strokeText(displayName, cx + 3, titleBaselineY + 5);
  aCtx.lineWidth = 5;
  aCtx.strokeStyle = "rgba(10, 12, 18, 0.95)";
  aCtx.strokeText(displayName, cx, titleBaselineY);
  aCtx.fillStyle = "rgb(252, 248, 240)";
  aCtx.fillText(displayName, cx, titleBaselineY);

  mCtx.font = aCtx.font;
  mCtx.textAlign = "center";
  mCtx.textBaseline = "alphabetic";
  mCtx.fillStyle = "rgb(215, 215, 215)";
  mCtx.fillText(displayName, cx, titleBaselineY);

  rCtx.font = aCtx.font;
  rCtx.textAlign = "center";
  rCtx.textBaseline = "alphabetic";
  rCtx.fillStyle = "rgb(48, 48, 48)";
  rCtx.fillText(displayName, cx, titleBaselineY);

  bCtx.font = aCtx.font;
  bCtx.textAlign = "center";
  bCtx.textBaseline = "alphabetic";
  bCtx.fillStyle = "rgb(212, 212, 212)";
  bCtx.fillText(displayName, cx, titleBaselineY);

  // Dark pill badge with true 36px visual gap below title
  const subTxt = (
    skin.contentsLineOverride ?? "COMMANDER DECK  ·  100 CARDS"
  )
    .trim()
    .toUpperCase();
  let subPx = 32;
  aCtx.font = `700 ${subPx}px system-ui, -apple-system, "Segoe UI", sans-serif`;
  while (subPx > 16 && aCtx.measureText(subTxt).width > width * 0.78) {
    subPx -= 1;
    aCtx.font = `700 ${subPx}px system-ui, -apple-system, "Segoe UI", sans-serif`;
  }
  const subW = aCtx.measureText(subTxt).width;
  const pillTopY = titleBottomY + 36;
  const pillH = Math.round(subPx * 1.85);
  const pillW = Math.min(width * 0.86, subW + 76);
  const pillX = cx - pillW / 2;

  aCtx.beginPath();
  aCtx.roundRect(pillX, pillTopY, pillW, pillH, Math.round(pillH * 0.46));
  aCtx.fillStyle = "rgba(8, 10, 16, 0.9)";
  aCtx.fill();
  aCtx.lineWidth = 4;
  aCtx.strokeStyle = rgbStr(accent, 0.92);
  aCtx.stroke();

  mCtx.beginPath();
  mCtx.roundRect(pillX, pillTopY, pillW, pillH, Math.round(pillH * 0.46));
  mCtx.lineWidth = 4;
  mCtx.strokeStyle = "rgb(230, 230, 230)";
  mCtx.stroke();

  aCtx.textBaseline = "middle";
  const pillCenterY = pillTopY + pillH / 2 + 1;
  aCtx.fillStyle = "rgba(0, 0, 0, 0.85)";
  aCtx.fillText(subTxt, cx + 2, pillCenterY + 2);
  aCtx.fillStyle = rgbStr(foilTint, 0.98);
  aCtx.fillText(subTxt, cx, pillCenterY);

  mCtx.font = aCtx.font;
  mCtx.textAlign = "center";
  mCtx.textBaseline = "middle";
  mCtx.fillStyle = "rgb(210, 210, 210)";
  mCtx.fillText(subTxt, cx, pillCenterY);

  bCtx.font = aCtx.font;
  bCtx.textAlign = "center";
  bCtx.textBaseline = "middle";
  bCtx.fillStyle = "rgb(190, 190, 190)";
  bCtx.fillText(subTxt, cx, pillCenterY);

  const albedo = makeCanvasTexture(albedoC, true);
  const roughness = makeCanvasTexture(roughC, false);
  const metalness = makeCanvasTexture(metalC, false);
  const bump = makeCanvasTexture(bumpC, false);

  return {
    albedo,
    roughness,
    metalness,
    bump,
    dispose() {
      albedo.dispose();
      roughness.dispose();
      metalness.dispose();
      bump.dispose();
    },
  };
}

function paintPreconSpineWrap(
  skin: SealedProductSkin,
  artImg: ImageBitmap | HTMLImageElement | null,
  symbolImg: ImageBitmap | HTMLImageElement | null,
): PreconPanelTextures {
  const width = 512;
  const height = 1510;
  const primary = intToRgb(skin.primaryColor);
  const accent = intToRgb(skin.accentColor);
  const trim = intToRgb(skin.trimColor);
  const foilTint = mixRgb(accent, [255, 250, 236], 0.34);

  const albedoC = document.createElement("canvas");
  albedoC.width = width;
  albedoC.height = height;
  const aCtx = albedoC.getContext("2d")!;

  const roughC = document.createElement("canvas");
  roughC.width = width;
  roughC.height = height;
  const rCtx = roughC.getContext("2d")!;

  const metalC = document.createElement("canvas");
  metalC.width = width;
  metalC.height = height;
  const mCtx = metalC.getContext("2d")!;

  const bumpC = document.createElement("canvas");
  bumpC.width = width;
  bumpC.height = height;
  const bCtx = bumpC.getContext("2d")!;

  rCtx.fillStyle = "rgb(126, 126, 126)";
  rCtx.fillRect(0, 0, width, height);
  mCtx.fillStyle = "rgb(26, 26, 26)";
  mCtx.fillRect(0, 0, width, height);
  bCtx.fillStyle = "rgb(128, 128, 128)";
  bCtx.fillRect(0, 0, width, height);

  aCtx.fillStyle = rgbStr(primary);
  aCtx.fillRect(0, 0, width, height);

  if (artImg) {
    aCtx.save();
    aCtx.globalAlpha = 0.3;
    drawCoverImage(aCtx, artImg, 0, 0, width, height);
    aCtx.restore();
  }

  const vGrad = aCtx.createLinearGradient(0, 0, 0, height);
  vGrad.addColorStop(0, rgbStr(trim, 0.85));
  vGrad.addColorStop(0.5, rgbStr(trim, 0.45));
  vGrad.addColorStop(1, rgbStr(trim, 0.88));
  aCtx.fillStyle = vGrad;
  aCtx.fillRect(0, 0, width, height);

  aCtx.strokeStyle = rgbStr(accent, 0.92);
  aCtx.lineWidth = 5;
  aCtx.strokeRect(22, 28, width - 44, height - 56);

  mCtx.strokeStyle = "rgb(240, 240, 240)";
  mCtx.lineWidth = 5;
  mCtx.strokeRect(22, 28, width - 44, height - 56);

  const cx = width / 2;
  const symSize = 150;
  const symX = Math.round(cx - symSize / 2);
  const symY = Math.round(height * 0.4);

  if (symbolImg) {
    const foilStamp = renderTintedSymbol(
      symbolImg,
      symSize,
      rgbStr(foilTint, 0.95),
    );
    const metalStamp = renderTintedSymbol(
      symbolImg,
      symSize,
      "rgb(248, 248, 248)",
    );
    const debossStamp = renderTintedSymbol(
      symbolImg,
      symSize,
      "rgb(34, 34, 34)",
    );
    if (foilStamp) aCtx.drawImage(foilStamp, symX, symY);
    if (metalStamp) mCtx.drawImage(metalStamp, symX, symY);
    if (debossStamp) bCtx.drawImage(debossStamp, symX, symY);
  }

  const displayName = (skin.title || "COMMANDER").trim().toUpperCase();
  let titlePx = 56;
  aCtx.font = `700 ${titlePx}px Georgia, "Times New Roman", serif`;
  while (titlePx > 24 && aCtx.measureText(displayName).width > width * 0.8) {
    titlePx -= 2;
    aCtx.font = `700 ${titlePx}px Georgia, "Times New Roman", serif`;
  }
  aCtx.textAlign = "center";
  aCtx.textBaseline = "middle";
  const ty = symY + symSize + 64;
  aCtx.fillStyle = "rgba(0, 0, 0, 0.85)";
  aCtx.fillText(displayName, cx + 2, ty + 4);
  aCtx.fillStyle = "rgb(252, 248, 240)";
  aCtx.fillText(displayName, cx, ty);

  const albedo = makeCanvasTexture(albedoC, true);
  const roughness = makeCanvasTexture(roughC, false);
  const metalness = makeCanvasTexture(metalC, false);
  const bump = makeCanvasTexture(bumpC, false);

  return {
    albedo,
    roughness,
    metalness,
    bump,
    dispose() {
      albedo.dispose();
      roughness.dispose();
      metalness.dispose();
      bump.dispose();
    },
  };
}

function paintFallbackCommanderCard(
  skin: SealedProductSkin,
  cardImg: ImageBitmap | HTMLImageElement | null,
): THREE.CanvasTexture {
  const width = 744;
  const height = 1040;
  const c = document.createElement("canvas");
  c.width = width;
  c.height = height;
  const ctx = c.getContext("2d")!;

  if (cardImg) {
    drawCoverImage(ctx, cardImg, 0, 0, width, height);
  } else {
    const primary = intToRgb(skin.primaryColor);
    const accent = intToRgb(skin.accentColor);
    const grad = ctx.createLinearGradient(0, 0, 0, height);
    grad.addColorStop(0, rgbStr(primary));
    grad.addColorStop(1, "rgb(12, 14, 20)");
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, width, height);
    ctx.strokeStyle = rgbStr(accent, 0.9);
    ctx.lineWidth = 22;
    ctx.strokeRect(24, 24, width - 48, height - 48);
    ctx.fillStyle = "rgb(248, 244, 236)";
    ctx.font = '700 54px Georgia, "Times New Roman", serif';
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillText((skin.title || "COMMANDER").toUpperCase(), width / 2, height / 2);
  }

  return makeCanvasTexture(c, true);
}

function makeBoardMaterial(
  maps: PreconPanelTextures,
  isFoil: boolean,
): THREE.MeshPhysicalMaterial {
  return new THREE.MeshPhysicalMaterial({
    map: maps.albedo,
    roughnessMap: maps.roughness,
    metalnessMap: maps.metalness,
    bumpMap: maps.bump,
    bumpScale: 0.0085,
    metalness: isFoil ? 0.9 : 0.72,
    roughness: isFoil ? 0.65 : 0.8,
    clearcoat: isFoil ? 0.45 : 0.28,
    clearcoatRoughness: 0.14,
    envMapIntensity: isFoil ? 1.35 : 1.05,
  });
}

export interface BakedPreconInstance {
  group: THREE.Group;
  setOpenProgress: (progress: number) => void;
  dispose: () => void;
}

/**
 * Instantiate the baked `commander_precon_box.glb`, skin its outer shell, tall
 * spines, recessed glossy acetate display window, metallic bezel, 100-card deck
 * brick, and real Scryfall Foil Commander Face Card, and wire the 2-stage
 * physical unboxing motion (top flap folds back 165 deg -> deck tray rises).
 */
export async function createBakedPreconInstance(
  skin: SealedProductSkin,
): Promise<BakedPreconInstance> {
  const isFoil = skin.finish === "collector_foil";
  const uniformScale = TARGET_PRECON_H / NATIVE_PRECON_H;
  const commanderUrl =
    skin.commanderCardUrl ?? skin.secondaryArtUrl ?? skin.artUrl ?? null;

  const [template, artImg, symbolImg, commanderImg] = await Promise.all([
    loadBakedPreconTemplate(),
    fetchImageCors(skin.artUrl),
    fetchImageCors(skin.symbolUrl),
    commanderUrl && commanderUrl !== skin.artUrl
      ? fetchImageCors(commanderUrl)
      : Promise.resolve(null),
  ]);

  const frontMaps = paintPreconFrontWrap(skin, artImg, symbolImg);
  const spineMaps = paintPreconSpineWrap(skin, artImg, symbolImg);
  const commanderTex = paintFallbackCommanderCard(
    skin,
    commanderImg ?? artImg,
  );

  if (artImg && "close" in artImg) artImg.close();
  if (symbolImg && "close" in symbolImg) symbolImg.close();
  if (commanderImg && "close" in commanderImg) commanderImg.close();

  const frontMat = makeBoardMaterial(frontMaps, isFoil);
  const spineMat = makeBoardMaterial(spineMaps, isFoil);

  const darkBoardMat = new THREE.MeshPhysicalMaterial({
    color: 0x0b0c10,
    metalness: 0.04,
    roughness: 0.78,
    envMapIntensity: 0.45,
  });
  const trimRgb = mixRgb(intToRgb(skin.primaryColor), [12, 16, 20], 0.48);
  const trimMat = new THREE.MeshPhysicalMaterial({
    color: new THREE.Color(trimRgb[0] / 255, trimRgb[1] / 255, trimRgb[2] / 255),
    metalness: 0.14,
    roughness: 0.42,
    clearcoat: 0.24,
    clearcoatRoughness: 0.34,
    envMapIntensity: 0.9,
  });
  const accentMetalMat = new THREE.MeshPhysicalMaterial({
    color: skin.accentColor,
    metalness: 0.9,
    roughness: 0.18,
    clearcoat: 0.55,
    envMapIntensity: 1.4,
  });
  const acetateMat = new THREE.MeshPhysicalMaterial({
    color: 0xffffff,
    transparent: true,
    opacity: 0.2,
    roughness: 0.04,
    metalness: 0.05,
    clearcoat: 1.0,
    clearcoatRoughness: 0.03,
    depthWrite: false,
    envMapIntensity: 1.8,
  });
  const cardStackMat = new THREE.MeshPhysicalMaterial({
    color: 0x08090c,
    metalness: 0.05,
    roughness: 0.48,
    clearcoat: 0.15,
    envMapIntensity: 0.65,
  });
  const commanderCardMat = new THREE.MeshPhysicalMaterial({
    map: commanderTex,
    metalness: 0.28,
    roughness: 0.18,
    clearcoat: 0.72,
    clearcoatRoughness: 0.07,
    envMapIntensity: 1.35,
  });

  const cloned = template.clone(true);
  const group = new THREE.Group();
  group.name = "baked-commander-precon-box";
  cloned.scale.setScalar(uniformScale);
  cloned.position.set(0, (-NATIVE_PRECON_H / 2) * uniformScale, 0);
  group.add(cloned);

  let topFlapPivot: THREE.Object3D | null = null;
  let deckTray: THREE.Object3D | null = null;
  let deckTrayBaseY = 0;

  const mapMaterialByName = (rawName: string): THREE.Material => {
    const n = rawName.toLowerCase();
    if (n.includes("preconfront")) return frontMat;
    if (n.includes("preconspine")) return spineMat;
    if (n.includes("precondark")) return darkBoardMat;
    if (n.includes("precontrim")) return trimMat;
    if (n.includes("preconaccent")) return accentMetalMat;
    if (n.includes("preconacetate")) return acetateMat;
    if (n.includes("cardstack")) return cardStackMat;
    if (n.includes("cardmat_commander")) return commanderCardMat;
    return darkBoardMat;
  };

  cloned.traverse((node) => {
    const lower = node.name.toLowerCase();
    if (lower.startsWith("topflappivot_")) topFlapPivot = node;
    else if (lower.startsWith("decktray_")) {
      deckTray = node;
      deckTrayBaseY = node.position.y;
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
    const flapT = Math.max(0, Math.min(1, t / 0.45));
    const slideT = Math.max(0, Math.min(1, (t - 0.35) / 0.65));
    const sf = flapT * flapT * (3 - 2 * flapT);
    const ss = slideT * slideT * (3 - 2 * slideT);

    if (topFlapPivot) {
      // Fold top tuck-flap cleanly backward 165 degrees around rear hinge
      topFlapPivot.rotation.x = -((165 * Math.PI) / 180) * sf;
    }
    if (deckTray) {
      // Pure vertical slide straight UP out of open top (zero window frame clipping)
      deckTray.position.y = deckTrayBaseY + 0.105 * ss;
    }
  };

  return {
    group,
    setOpenProgress,
    dispose() {
      frontMaps.dispose();
      spineMaps.dispose();
      commanderTex.dispose();
      frontMat.dispose();
      spineMat.dispose();
      darkBoardMat.dispose();
      trimMat.dispose();
      accentMetalMat.dispose();
      acetateMat.dispose();
      cardStackMat.dispose();
      commanderCardMat.dispose();
    },
  };
}
