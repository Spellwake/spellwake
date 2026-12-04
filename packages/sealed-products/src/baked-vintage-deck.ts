import * as THREE from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import type { SealedProductSkin } from "./product-spec";

/**
 * Baked 3D Vintage Starter Deck / Tournament Pack Tuck Box (`vintage_deck_box.glb`)
 * loader, dynamic Scryfall runtime PBR skinner (full-bleed vertical wrap with double
 * gilded border & debossed set symbol, narrow side spines, top lid, inner dust flaps,
 * 60/75-card deck brick, vintage rulebook, and 3 Scryfall reveal cards), and zero-clip
 * 3-stage opening choreography (zero automatic wiggle).
 */

export const BAKED_VINTAGE_DECK_MODEL_URL =
  "/models/sealed/vintage_deck_box.glb";

const NATIVE_VD_H = 0.1;
const TARGET_VD_H = 1.38;

let vintageDeckTemplatePromise: Promise<THREE.Group> | null = null;

function resolveAssetUrl(path: string): string {
  const base =
    typeof import.meta !== "undefined" &&
    typeof (import.meta as { env?: { BASE_URL?: string } }).env?.BASE_URL ===
      "string"
      ? (import.meta as { env: { BASE_URL: string } }).env.BASE_URL
      : "/";
  return `${base.replace(/\/$/, "")}/${path.replace(/^\//, "")}`;
}

/** Load and cache the shared `vintage_deck_box.glb` scene template. */
export function loadBakedVintageDeckTemplate(): Promise<THREE.Group> {
  if (vintageDeckTemplatePromise) return vintageDeckTemplatePromise;
  vintageDeckTemplatePromise = (async () => {
    const loader = new GLTFLoader();
    const gltf = await loader.loadAsync(
      resolveAssetUrl(BAKED_VINTAGE_DECK_MODEL_URL),
    );
    gltf.scene.updateMatrixWorld(true);
    return gltf.scene;
  })().catch((err) => {
    vintageDeckTemplatePromise = null;
    throw err;
  });
  return vintageDeckTemplatePromise;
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

interface VintagePanelTextures {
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

function paintVintageFront(
  skin: SealedProductSkin,
  artImg: ImageBitmap | HTMLImageElement | null,
  symbolImg: ImageBitmap | HTMLImageElement | null,
): VintagePanelTextures {
  const width = 740;
  const height = 1000;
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

  rCtx.fillStyle = "rgb(132, 132, 132)";
  rCtx.fillRect(0, 0, width, height);
  mCtx.fillStyle = "rgb(20, 20, 20)";
  mCtx.fillRect(0, 0, width, height);
  bCtx.fillStyle = "rgb(128, 128, 128)";
  bCtx.fillRect(0, 0, width, height);

  const bgGrad = aCtx.createLinearGradient(0, 0, 0, height);
  bgGrad.addColorStop(0, rgbStr(primary));
  bgGrad.addColorStop(1, rgbStr(trim));
  aCtx.fillStyle = bgGrad;
  aCtx.fillRect(0, 0, width, height);

  if (artImg) {
    drawCoverImage(aCtx, artImg, 0, 0, width, height);
  }
  aCtx.fillStyle = rgbStr(primary, 0.22);
  aCtx.fillRect(0, 0, width, height);

  const botScrim = aCtx.createLinearGradient(0, height * 0.45, 0, height);
  botScrim.addColorStop(0, "rgba(8, 10, 15, 0)");
  botScrim.addColorStop(0.55, "rgba(8, 10, 15, 0.65)");
  botScrim.addColorStop(1, "rgba(8, 10, 15, 0.92)");
  aCtx.fillStyle = botScrim;
  aCtx.fillRect(0, height * 0.45, width, height * 0.55);

  // Double gilded collector border
  for (const [inset, lw] of [
    [20, 4],
    [32, 2],
  ] as const) {
    aCtx.strokeStyle = rgbStr(accent, 0.94);
    aCtx.lineWidth = lw;
    aCtx.strokeRect(inset, inset, width - inset * 2, height - inset * 2);

    mCtx.strokeStyle = "rgb(245, 245, 245)";
    mCtx.lineWidth = lw;
    mCtx.strokeRect(inset, inset, width - inset * 2, height - inset * 2);

    rCtx.strokeStyle = "rgb(36, 36, 36)";
    rCtx.lineWidth = lw;
    rCtx.strokeRect(inset, inset, width - inset * 2, height - inset * 2);

    bCtx.strokeStyle = "rgb(192, 192, 192)";
    bCtx.lineWidth = lw;
    bCtx.strokeRect(inset, inset, width - inset * 2, height - inset * 2);
  }

  const cx = width / 2;
  const symSize = 104;
  const symX = Math.round(cx - symSize / 2);
  const symY = Math.round(height * 0.54);

  if (symbolImg) {
    const darkStamp = renderTintedSymbol(
      symbolImg,
      symSize,
      "rgba(0, 0, 0, 0.75)",
    );
    const foilStamp = renderTintedSymbol(
      symbolImg,
      symSize,
      rgbStr(foilTint, 0.98),
    );
    const metalStamp = renderTintedSymbol(
      symbolImg,
      symSize,
      "rgb(248, 248, 248)",
    );
    const roughStamp = renderTintedSymbol(
      symbolImg,
      symSize,
      "rgb(28, 28, 28)",
    );
    const debossStamp = renderTintedSymbol(
      symbolImg,
      symSize,
      "rgb(30, 30, 30)",
    );
    if (darkStamp) {
      aCtx.save();
      aCtx.filter = "blur(3px)";
      aCtx.drawImage(darkStamp, symX + 2, symY + 4);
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

  const displayName = (skin.title || "STARTER DECK").trim().toUpperCase();
  let titlePx = 60;
  aCtx.font = `700 ${titlePx}px Georgia, "Times New Roman", serif`;
  while (titlePx > 26 && aCtx.measureText(displayName).width > width * 0.82) {
    titlePx -= 2;
    aCtx.font = `700 ${titlePx}px Georgia, "Times New Roman", serif`;
  }
  aCtx.textAlign = "center";
  aCtx.textBaseline = "alphabetic";
  const tm = aCtx.measureText(displayName);
  const tAscent = tm.actualBoundingBoxAscent || titlePx * 0.74;
  const tDescent = tm.actualBoundingBoxDescent || titlePx * 0.12;
  const titleTopY = symY + symSize + 24;
  const titleBaselineY = titleTopY + tAscent;
  const titleBottomY = titleBaselineY + tDescent;

  aCtx.lineJoin = "round";
  aCtx.lineWidth = 8;
  aCtx.strokeStyle = "rgba(0, 0, 0, 0.92)";
  aCtx.strokeText(displayName, cx + 2, titleBaselineY + 4);
  aCtx.fillStyle = "rgb(252, 248, 240)";
  aCtx.fillText(displayName, cx, titleBaselineY);

  mCtx.font = aCtx.font;
  mCtx.textAlign = "center";
  mCtx.textBaseline = "alphabetic";
  mCtx.fillStyle = "rgb(218, 218, 218)";
  mCtx.fillText(displayName, cx, titleBaselineY);

  bCtx.font = aCtx.font;
  bCtx.textAlign = "center";
  bCtx.textBaseline = "alphabetic";
  bCtx.fillStyle = "rgb(212, 212, 212)";
  bCtx.fillText(displayName, cx, titleBaselineY);

  const subTxt = (skin.contentsLineOverride ?? "STARTER DECK  ·  60 CARDS")
    .trim()
    .toUpperCase();
  let subPx = 22;
  aCtx.font = `700 ${subPx}px system-ui, -apple-system, "Segoe UI", sans-serif`;
  while (subPx > 12 && aCtx.measureText(subTxt).width > width * 0.78) {
    subPx -= 1;
    aCtx.font = `700 ${subPx}px system-ui, -apple-system, "Segoe UI", sans-serif`;
  }
  const subW = aCtx.measureText(subTxt).width;
  const pillTopY = titleBottomY + 26;
  const pillH = Math.round(subPx * 1.85);
  const pillW = Math.min(width * 0.84, subW + 44);
  const pillX = cx - pillW / 2;

  aCtx.beginPath();
  aCtx.roundRect(pillX, pillTopY, pillW, pillH, Math.round(pillH * 0.48));
  aCtx.fillStyle = "rgba(8, 10, 16, 0.92)";
  aCtx.fill();
  aCtx.lineWidth = 3;
  aCtx.strokeStyle = rgbStr(accent, 0.94);
  aCtx.stroke();

  aCtx.textBaseline = "middle";
  aCtx.fillStyle = rgbStr(foilTint, 0.98);
  aCtx.fillText(subTxt, cx, pillTopY + pillH / 2 + 1);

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

function paintVintageSide(
  skin: SealedProductSkin,
  symbolImg: ImageBitmap | HTMLImageElement | null,
): VintagePanelTextures {
  const width = 320;
  const height = 1000;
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

  rCtx.fillStyle = "rgb(138, 138, 138)";
  rCtx.fillRect(0, 0, width, height);
  mCtx.fillStyle = "rgb(20, 20, 20)";
  mCtx.fillRect(0, 0, width, height);
  bCtx.fillStyle = "rgb(128, 128, 128)";
  bCtx.fillRect(0, 0, width, height);

  const grad = aCtx.createLinearGradient(0, 0, 0, height);
  grad.addColorStop(0, rgbStr(primary));
  grad.addColorStop(1, rgbStr(trim));
  aCtx.fillStyle = grad;
  aCtx.fillRect(0, 0, width, height);

  aCtx.strokeStyle = rgbStr(accent, 0.92);
  aCtx.lineWidth = 4;
  aCtx.strokeRect(18, 22, width - 36, height - 44);

  mCtx.strokeStyle = "rgb(240, 240, 240)";
  mCtx.lineWidth = 4;
  mCtx.strokeRect(18, 22, width - 36, height - 44);

  if (symbolImg) {
    const symSize = 86;
    const foilStamp = renderTintedSymbol(
      symbolImg,
      symSize,
      rgbStr(foilTint, 0.96),
    );
    if (foilStamp) {
      aCtx.drawImage(foilStamp, Math.round((width - symSize) / 2), 92);
    }
  }

  // Vertical spine lettering
  aCtx.save();
  aCtx.translate(width / 2, height * 0.58);
  aCtx.rotate(-Math.PI / 2);
  aCtx.font = '700 42px Georgia, "Times New Roman", serif';
  aCtx.textAlign = "center";
  aCtx.textBaseline = "middle";
  aCtx.fillStyle = "rgb(252, 248, 240)";
  aCtx.fillText((skin.title || "STARTER DECK").trim().toUpperCase(), 0, 0);
  aCtx.restore();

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

function paintVintageTop(skin: SealedProductSkin): VintagePanelTextures {
  const width = 740;
  const height = 320;
  const primary = intToRgb(skin.primaryColor);
  const accent = intToRgb(skin.accentColor);
  const trim = intToRgb(skin.trimColor);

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

  rCtx.fillStyle = "rgb(138, 138, 138)";
  rCtx.fillRect(0, 0, width, height);
  mCtx.fillStyle = "rgb(20, 20, 20)";
  mCtx.fillRect(0, 0, width, height);
  bCtx.fillStyle = "rgb(128, 128, 128)";
  bCtx.fillRect(0, 0, width, height);

  const grad = aCtx.createLinearGradient(0, 0, 0, height);
  grad.addColorStop(0, rgbStr(mixRgb(primary, [200, 210, 205], 0.28)));
  grad.addColorStop(1, rgbStr(mixRgb(trim, primary, 0.55)));
  aCtx.fillStyle = grad;
  aCtx.fillRect(0, 0, width, height);

  aCtx.strokeStyle = rgbStr(accent, 0.92);
  aCtx.lineWidth = 4;
  aCtx.strokeRect(20, 20, width - 40, height - 40);

  aCtx.font = '700 44px Georgia, "Times New Roman", serif';
  aCtx.textAlign = "center";
  aCtx.textBaseline = "middle";
  aCtx.fillStyle = "rgb(252, 248, 240)";
  aCtx.fillText(
    (skin.title || "STARTER DECK").trim().toUpperCase(),
    width / 2,
    height / 2,
  );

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

function paintRevealCardTexture(
  skin: SealedProductSkin,
  cardImg: ImageBitmap | HTMLImageElement | null,
  idx: number,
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
    grad.addColorStop(1, "rgb(10, 12, 18)");
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, width, height);
    ctx.strokeStyle = rgbStr(accent, 0.92);
    ctx.lineWidth = 22;
    ctx.strokeRect(24, 24, width - 48, height - 48);
    ctx.fillStyle = "rgb(248, 244, 236)";
    ctx.font = '700 44px Georgia, "Times New Roman", serif';
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillText(
      `${(skin.title || "STARTER DECK").toUpperCase()} #${idx + 1}`,
      width / 2,
      height / 2,
    );
  }

  return makeCanvasTexture(c, true);
}

function makeBoardMaterial(
  maps: VintagePanelTextures,
  isFoil: boolean,
): THREE.MeshPhysicalMaterial {
  return new THREE.MeshPhysicalMaterial({
    map: maps.albedo,
    roughnessMap: maps.roughness,
    metalnessMap: maps.metalness,
    bumpMap: maps.bump,
    bumpScale: 0.008,
    metalness: isFoil ? 0.88 : 0.68,
    roughness: isFoil ? 0.65 : 0.82,
    clearcoat: isFoil ? 0.42 : 0.24,
    clearcoatRoughness: 0.16,
    envMapIntensity: isFoil ? 1.3 : 1.0,
  });
}

export interface BakedVintageDeckInstance {
  group: THREE.Group;
  setOpenProgress: (progress: number) => void;
  dispose: () => void;
}

/**
 * Instantiate the baked `vintage_deck_box.glb`, skin its outer tuck box,
 * narrow spines, top lid, inner dust flaps, deck brick, vintage rulebook, and
 * 3 reveal cards, and wire the zero-clip 3-stage opening choreography.
 */
export async function createBakedVintageDeckInstance(
  skin: SealedProductSkin,
): Promise<BakedVintageDeckInstance> {
  const isFoil = skin.finish === "collector_foil";
  const uniformScale = TARGET_VD_H / NATIVE_VD_H;
  const fallbackPool = [
    skin.commanderCardUrl,
    skin.secondaryArtUrl,
    skin.artUrl,
  ].filter((u): u is string => Boolean(u));

  const cardUrls: (string | null)[] = Array.from({ length: 3 }, (_, i) => {
    const explicit = skin.dropCardUrls?.[i];
    if (explicit) return explicit;
    return fallbackPool.length > 0
      ? (fallbackPool[i % fallbackPool.length] ?? null)
      : null;
  });
  const uniqueCardUrls = Array.from(
    new Set(cardUrls.filter((u): u is string => Boolean(u))),
  );

  const [template, artImg, symbolImg, ...fetchedCards] = await Promise.all([
    loadBakedVintageDeckTemplate(),
    fetchImageCors(skin.artUrl),
    fetchImageCors(skin.symbolUrl),
    ...uniqueCardUrls.map((u) => fetchImageCors(u)),
  ]);

  const cardImgMap = new Map<string, ImageBitmap | HTMLImageElement | null>();
  uniqueCardUrls.forEach((u, i) => cardImgMap.set(u, fetchedCards[i] ?? null));

  const frontMaps = paintVintageFront(skin, artImg, symbolImg);
  const sideMaps = paintVintageSide(skin, symbolImg);
  const topMaps = paintVintageTop(skin);
  const cardTextures = cardUrls.map((u, i) =>
    paintRevealCardTexture(skin, (u ? cardImgMap.get(u) : null) ?? artImg, i),
  );

  if (artImg && "close" in artImg) artImg.close();
  if (symbolImg && "close" in symbolImg) symbolImg.close();
  for (const img of fetchedCards) {
    if (img && "close" in img) img.close();
  }

  const frontMat = makeBoardMaterial(frontMaps, isFoil);
  const sideMat = makeBoardMaterial(sideMaps, isFoil);
  const topMat = makeBoardMaterial(topMaps, isFoil);

  const trimRgb = mixRgb(intToRgb(skin.primaryColor), [150, 165, 160], 0.35);
  const trimMat = new THREE.MeshPhysicalMaterial({
    color: new THREE.Color(trimRgb[0] / 255, trimRgb[1] / 255, trimRgb[2] / 255),
    metalness: 0.12,
    roughness: 0.48,
    clearcoat: 0.18,
    envMapIntensity: 0.85,
  });
  const innerCardboardMat = new THREE.MeshPhysicalMaterial({
    color: 0xd8d3c8,
    metalness: 0.02,
    roughness: 0.86,
    envMapIntensity: 0.45,
  });
  const deckBrickMat = new THREE.MeshPhysicalMaterial({
    color: 0x0b0c10,
    metalness: 0.05,
    roughness: 0.52,
    clearcoat: 0.12,
    envMapIntensity: 0.55,
  });
  const rulebookMat = new THREE.MeshPhysicalMaterial({
    color: 0xebe4d4,
    metalness: 0.04,
    roughness: 0.72,
    envMapIntensity: 0.55,
  });
  const cardBackMat = new THREE.MeshPhysicalMaterial({
    color: 0x0c0e14,
    metalness: 0.08,
    roughness: 0.46,
    envMapIntensity: 0.55,
  });
  const cardMats = cardTextures.map(
    (tex) =>
      new THREE.MeshPhysicalMaterial({
        map: tex,
        metalness: 0.24,
        roughness: 0.2,
        clearcoat: 0.65,
        clearcoatRoughness: 0.08,
        envMapIntensity: 1.3,
      }),
  );

  const cloned = template.clone(true);
  const group = new THREE.Group();
  group.name = "baked-vintage-deck-box";
  cloned.scale.setScalar(uniformScale);
  cloned.position.set(0, (-NATIVE_VD_H / 2) * uniformScale, 0);
  group.add(cloned);

  let topLid: THREE.Object3D | null = null;
  let leftDustFlap: THREE.Object3D | null = null;
  let rightDustFlap: THREE.Object3D | null = null;
  let deckBrick: THREE.Object3D | null = null;
  let deckBrickBaseY = 0;
  let rulebook: THREE.Object3D | null = null;
  let rulebookBaseY = 0;
  const revealCards: Array<{
    node: THREE.Object3D;
    basePos: THREE.Vector3;
    index: number;
  }> = [];

  const mapMaterialByName = (rawName: string): THREE.Material => {
    const n = rawName.toLowerCase();
    if (n.includes("vdfront")) return frontMat;
    if (n.includes("vdside")) return sideMat;
    if (n.includes("vdtop")) return topMat;
    if (n.includes("vdtrim")) return trimMat;
    if (n.includes("vdinner")) return innerCardboardMat;
    if (n.includes("vddeckbrick")) return deckBrickMat;
    if (n.includes("vdrulebook")) return rulebookMat;
    if (n.includes("vdcardback")) return cardBackMat;
    const match = n.match(/vdcardmat_.*_(\d+)/);
    if (match) {
      const idx = Number.parseInt(match[1] ?? "0", 10);
      return cardMats[idx % cardMats.length] ?? cardMats[0]!;
    }
    return innerCardboardMat;
  };

  cloned.traverse((node) => {
    const lower = node.name.toLowerCase();
    if (lower.startsWith("toplid_")) topLid = node;
    else if (lower.startsWith("leftdustflap_")) leftDustFlap = node;
    else if (lower.startsWith("rightdustflap_")) rightDustFlap = node;
    else if (lower.startsWith("deckbrick_")) {
      deckBrick = node;
      deckBrickBaseY = node.position.y;
    } else if (lower.startsWith("vintagerulebook_")) {
      rulebook = node;
      rulebookBaseY = node.position.y;
    } else if (lower.startsWith("revealcard_")) {
      const match = lower.match(/revealcard_(\d+)_/);
      const idx = match ? Number.parseInt(match[1] ?? "0", 10) : 0;
      revealCards.push({
        node,
        basePos: node.position.clone(),
        index: idx,
      });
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

  // Calm symmetrical 3-card collector fan (-10.5°, 0°, +10.5° roll)
  const fanAnglesDeg = [10.5, 0, -10.5];
  const fanOffsetsX = [-0.026, 0, 0.026];
  const fanArchY = [-0.004, 0.002, -0.004];

  const setOpenProgress = (progress: number): void => {
    const t = Number.isFinite(progress)
      ? Math.max(0, Math.min(1, progress))
      : 0;

    // Stage 1 (0.00 -> 0.34): Top lid swings cleanly back -155 deg
    const lidT = Math.max(0, Math.min(1, t / 0.34));
    const sLid = lidT * lidT * (3 - 2 * lidT);
    if (topLid) {
      topLid.rotation.x = -((155 * Math.PI) / 180) * sLid;
    }

    // Dust flaps unfold AFTER lid clears (0.18 -> 0.42) to 45 deg downward outward
    const flapT = Math.max(0, Math.min(1, (t - 0.18) / 0.24));
    const sFlap = flapT * flapT * (3 - 2 * flapT);
    if (leftDustFlap) {
      leftDustFlap.rotation.z = ((225 * Math.PI) / 180) * sFlap;
    }
    if (rightDustFlap) {
      rightDustFlap.rotation.z = -((225 * Math.PI) / 180) * sFlap;
    }

    // Stage 2 (0.38 -> 0.74): Strictly vertical extraction until card bottoms clear rim
    const liftT = Math.max(0, Math.min(1, (t - 0.38) / 0.36));
    const sLift = liftT * liftT * (3 - 2 * liftT);
    if (deckBrick) {
      deckBrick.position.y = deckBrickBaseY + 0.022 * sLift;
    }
    if (rulebook) {
      rulebook.position.y = rulebookBaseY + 0.014 * sLift;
    }

    // Stage 3 (0.70 -> 1.00): Calm 3-card fan once clear of box rim (zero clipping/wiggle)
    const fanT = Math.max(0, Math.min(1, (t - 0.7) / 0.3));
    const sFan = fanT * fanT * (3 - 2 * fanT);
    for (const c of revealCards) {
      const i = Math.max(0, Math.min(2, c.index));
      const rollRad = ((fanAnglesDeg[i] ?? 0) * Math.PI) / 180;
      c.node.position.set(
        c.basePos.x + (fanOffsetsX[i] ?? 0) * sFan,
        c.basePos.y + 0.095 * sLift + (fanArchY[i] ?? 0) * sFan,
        c.basePos.z + (1 - i) * 0.0006 * sFan,
      );
      c.node.rotation.set(0, 0, rollRad * sFan);
    }
  };

  return {
    group,
    setOpenProgress,
    dispose() {
      frontMaps.dispose();
      sideMaps.dispose();
      topMaps.dispose();
      for (const tex of cardTextures) tex.dispose();
      frontMat.dispose();
      sideMat.dispose();
      topMat.dispose();
      trimMat.dispose();
      innerCardboardMat.dispose();
      deckBrickMat.dispose();
      rulebookMat.dispose();
      cardBackMat.dispose();
      for (const m of cardMats) m.dispose();
    },
  };
}
