import * as THREE from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import type { SealedProductSkin } from "./product-spec";

/**
 * Baked 3D Secret Lair Drop Sleeve (`secret_lair_sleeve.glb`) loader,
 * dynamic Scryfall runtime PBR skinner (velvet-matte obsidian outer envelope
 * with double hot-foil filigree border & debossed set symbol, satin-holographic
 * full-bleed inner folio with metallic pull-rails, and 5 individual beveled foil
 * drop cards), and calm 2-stage unboxing motion (zero automatic wiggle).
 */

export const BAKED_SECRET_LAIR_MODEL_URL =
  "/models/sealed/secret_lair_sleeve.glb";

const NATIVE_SL_W = 0.174;
const NATIVE_SL_H = 0.114;
const TARGET_SL_W = 1.64;

let secretLairTemplatePromise: Promise<THREE.Group> | null = null;

function resolveAssetUrl(path: string): string {
  const base =
    typeof import.meta !== "undefined" &&
    typeof (import.meta as { env?: { BASE_URL?: string } }).env?.BASE_URL ===
      "string"
      ? (import.meta as { env: { BASE_URL: string } }).env.BASE_URL
      : "/";
  return `${base.replace(/\/$/, "")}/${path.replace(/^\//, "")}`;
}

/** Load and cache the shared `secret_lair_sleeve.glb` scene template. */
export function loadBakedSecretLairTemplate(): Promise<THREE.Group> {
  if (secretLairTemplatePromise) return secretLairTemplatePromise;
  secretLairTemplatePromise = (async () => {
    const loader = new GLTFLoader();
    const gltf = await loader.loadAsync(
      resolveAssetUrl(BAKED_SECRET_LAIR_MODEL_URL),
    );
    gltf.scene.updateMatrixWorld(true);
    return gltf.scene;
  })().catch((err) => {
    secretLairTemplatePromise = null;
    throw err;
  });
  return secretLairTemplatePromise;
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

interface SecretLairPanelTextures {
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

function paintSecretLairEnvelope(
  skin: SealedProductSkin,
  artImg: ImageBitmap | HTMLImageElement | null,
  symbolImg: ImageBitmap | HTMLImageElement | null,
): SecretLairPanelTextures {
  const width = 1024;
  const height = 676;
  const primary = intToRgb(skin.primaryColor);
  const accent = intToRgb(skin.accentColor);
  const foilTint = mixRgb(accent, [255, 250, 236], 0.36);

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

  // Genuinely velvet-matte obsidian paper stock (roughness ~0.85, metalness ~0)
  // so only the hot-foil filigree border, set symbol, and title gleam.
  rCtx.fillStyle = "rgb(218, 218, 218)";
  rCtx.fillRect(0, 0, width, height);
  mCtx.fillStyle = "rgb(4, 4, 4)";
  mCtx.fillRect(0, 0, width, height);
  bCtx.fillStyle = "rgb(128, 128, 128)";
  bCtx.fillRect(0, 0, width, height);

  const obsidian = mixRgb(primary, [11, 12, 16], 0.82);
  aCtx.fillStyle = rgbStr(obsidian);
  aCtx.fillRect(0, 0, width, height);

  // Subtle tonal Scryfall watermark under matte obsidian wash
  if (artImg) {
    aCtx.save();
    aCtx.globalAlpha = 0.22;
    drawCoverImage(aCtx, artImg, 0, 0, width, height);
    aCtx.restore();
  }
  const vignette = aCtx.createRadialGradient(
    width * 0.5,
    height * 0.48,
    width * 0.08,
    width * 0.5,
    height * 0.5,
    width * 0.62,
  );
  vignette.addColorStop(0, "rgba(10, 11, 15, 0.35)");
  vignette.addColorStop(1, "rgba(8, 9, 13, 0.86)");
  aCtx.fillStyle = vignette;
  aCtx.fillRect(0, 0, width, height);

  // Double metallic hot-foil filigree border
  for (const [inset, lw] of [
    [22, 4],
    [34, 2],
  ] as const) {
    aCtx.strokeStyle = rgbStr(accent, 0.94);
    aCtx.lineWidth = lw;
    aCtx.strokeRect(inset, inset, width - inset * 2, height - inset * 2);

    mCtx.strokeStyle = "rgb(248, 248, 248)";
    mCtx.lineWidth = lw;
    mCtx.strokeRect(inset, inset, width - inset * 2, height - inset * 2);

    rCtx.strokeStyle = "rgb(34, 34, 34)";
    rCtx.lineWidth = lw;
    rCtx.strokeRect(inset, inset, width - inset * 2, height - inset * 2);

    bCtx.strokeStyle = "rgb(196, 196, 196)";
    bCtx.lineWidth = lw;
    bCtx.strokeRect(inset, inset, width - inset * 2, height - inset * 2);
  }

  const cx = width / 2;

  // Pressed-in debossed hot-foil set symbol (NO circle medallion)
  const symSize = 112;
  const symX = Math.round(cx - symSize / 2);
  const symY = Math.round(height * 0.22);

  if (symbolImg) {
    const darkStamp = renderTintedSymbol(
      symbolImg,
      symSize,
      "rgba(0, 0, 0, 0.78)",
    );
    const foilStamp = renderTintedSymbol(
      symbolImg,
      symSize,
      rgbStr(foilTint, 0.98),
    );
    const metalStamp = renderTintedSymbol(
      symbolImg,
      symSize,
      "rgb(250, 250, 250)",
    );
    const roughStamp = renderTintedSymbol(
      symbolImg,
      symSize,
      "rgb(26, 26, 26)",
    );
    const debossStamp = renderTintedSymbol(
      symbolImg,
      symSize,
      "rgb(28, 28, 28)",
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

  // Embossed set title
  const displayName = (skin.title || "SECRET LAIR").trim().toUpperCase();
  let titlePx = 68;
  aCtx.font = `700 ${titlePx}px Georgia, "Times New Roman", serif`;
  while (titlePx > 28 && aCtx.measureText(displayName).width > width * 0.82) {
    titlePx -= 2;
    aCtx.font = `700 ${titlePx}px Georgia, "Times New Roman", serif`;
  }
  aCtx.textAlign = "center";
  aCtx.textBaseline = "alphabetic";
  const tm = aCtx.measureText(displayName);
  const tAscent = tm.actualBoundingBoxAscent || titlePx * 0.74;
  const tDescent = tm.actualBoundingBoxDescent || titlePx * 0.12;
  const titleTopY = symY + symSize + 28;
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
  mCtx.fillStyle = "rgb(225, 225, 225)";
  mCtx.fillText(displayName, cx, titleBaselineY);

  rCtx.font = aCtx.font;
  rCtx.textAlign = "center";
  rCtx.textBaseline = "alphabetic";
  rCtx.fillStyle = "rgb(42, 42, 42)";
  rCtx.fillText(displayName, cx, titleBaselineY);

  bCtx.font = aCtx.font;
  bCtx.textAlign = "center";
  bCtx.textBaseline = "alphabetic";
  bCtx.fillStyle = "rgb(212, 212, 212)";
  bCtx.fillText(displayName, cx, titleBaselineY);

  // Dark pill badge
  const subTxt = (
    skin.contentsLineOverride ??
    "SECRET LAIR DROP  ·  LIMITED FOIL EDITION"
  )
    .trim()
    .toUpperCase();
  let subPx = 22;
  aCtx.font = `700 ${subPx}px system-ui, -apple-system, "Segoe UI", sans-serif`;
  while (subPx > 12 && aCtx.measureText(subTxt).width > width * 0.8) {
    subPx -= 1;
    aCtx.font = `700 ${subPx}px system-ui, -apple-system, "Segoe UI", sans-serif`;
  }
  const subW = aCtx.measureText(subTxt).width;
  const pillTopY = titleBottomY + 28;
  const pillH = Math.round(subPx * 1.85);
  const pillW = Math.min(width * 0.86, subW + 52);
  const pillX = cx - pillW / 2;

  aCtx.beginPath();
  aCtx.roundRect(pillX, pillTopY, pillW, pillH, Math.round(pillH * 0.48));
  aCtx.fillStyle = "rgba(8, 10, 16, 0.94)";
  aCtx.fill();
  aCtx.lineWidth = 3;
  aCtx.strokeStyle = rgbStr(accent, 0.94);
  aCtx.stroke();

  mCtx.beginPath();
  mCtx.roundRect(pillX, pillTopY, pillW, pillH, Math.round(pillH * 0.48));
  mCtx.lineWidth = 3;
  mCtx.strokeStyle = "rgb(240, 240, 240)";
  mCtx.stroke();

  rCtx.beginPath();
  rCtx.roundRect(pillX, pillTopY, pillW, pillH, Math.round(pillH * 0.48));
  rCtx.lineWidth = 3;
  rCtx.strokeStyle = "rgb(36, 36, 36)";
  rCtx.stroke();

  aCtx.textBaseline = "middle";
  const pillCenterY = pillTopY + pillH / 2 + 1;
  aCtx.fillStyle = rgbStr(foilTint, 0.98);
  aCtx.fillText(subTxt, cx, pillCenterY);

  mCtx.font = aCtx.font;
  mCtx.textAlign = "center";
  mCtx.textBaseline = "middle";
  mCtx.fillStyle = "rgb(220, 220, 220)";
  mCtx.fillText(subTxt, cx, pillCenterY);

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

function paintSecretLairFolio(
  skin: SealedProductSkin,
  artImg: ImageBitmap | HTMLImageElement | null,
  symbolImg: ImageBitmap | HTMLImageElement | null,
): SecretLairPanelTextures {
  const width = 1024;
  const height = 640;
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

  rCtx.fillStyle = "rgb(104, 104, 104)";
  rCtx.fillRect(0, 0, width, height);
  mCtx.fillStyle = "rgb(48, 48, 48)";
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
  const botScrim = aCtx.createLinearGradient(0, height * 0.42, 0, height);
  botScrim.addColorStop(0, "rgba(8, 10, 15, 0)");
  botScrim.addColorStop(0.55, "rgba(8, 10, 15, 0.58)");
  botScrim.addColorStop(1, "rgba(8, 10, 15, 0.9)");
  aCtx.fillStyle = botScrim;
  aCtx.fillRect(0, height * 0.42, width, height * 0.58);

  const cx = width / 2;
  const symSize = 86;
  const symX = Math.round(cx - symSize / 2);
  const symY = Math.round(height * 0.46);

  if (symbolImg) {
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
    const debossStamp = renderTintedSymbol(
      symbolImg,
      symSize,
      "rgb(32, 32, 32)",
    );
    if (foilStamp) aCtx.drawImage(foilStamp, symX, symY);
    if (metalStamp) mCtx.drawImage(metalStamp, symX, symY);
    if (debossStamp) bCtx.drawImage(debossStamp, symX, symY);
  }

  const displayName = (skin.title || "SECRET LAIR").trim().toUpperCase();
  let titlePx = 58;
  aCtx.font = `700 ${titlePx}px Georgia, "Times New Roman", serif`;
  while (titlePx > 26 && aCtx.measureText(displayName).width > width * 0.84) {
    titlePx -= 2;
    aCtx.font = `700 ${titlePx}px Georgia, "Times New Roman", serif`;
  }
  aCtx.textAlign = "center";
  aCtx.textBaseline = "alphabetic";
  const tm = aCtx.measureText(displayName);
  const tAscent = tm.actualBoundingBoxAscent || titlePx * 0.74;
  const tDescent = tm.actualBoundingBoxDescent || titlePx * 0.12;
  const titleTopY = symY + symSize + 18;
  const titleBaselineY = titleTopY + tAscent;
  const titleBottomY = titleBaselineY + tDescent;

  aCtx.lineJoin = "round";
  aCtx.lineWidth = 7;
  aCtx.strokeStyle = "rgba(0, 0, 0, 0.9)";
  aCtx.strokeText(displayName, cx + 2, titleBaselineY + 3);
  aCtx.fillStyle = "rgb(252, 248, 240)";
  aCtx.fillText(displayName, cx, titleBaselineY);

  const subTxt = "FOIL DROP FOLIO  ·  COLLECTOR EDITION";
  const subPx = 20;
  aCtx.font = `700 ${subPx}px system-ui, -apple-system, "Segoe UI", sans-serif`;
  const subW = aCtx.measureText(subTxt).width;
  const pillTopY = titleBottomY + 20;
  const pillH = Math.round(subPx * 1.8);
  const pillW = Math.min(width * 0.86, subW + 44);
  const pillX = cx - pillW / 2;

  aCtx.beginPath();
  aCtx.roundRect(pillX, pillTopY, pillW, pillH, Math.round(pillH * 0.48));
  aCtx.fillStyle = "rgba(8, 10, 16, 0.9)";
  aCtx.fill();
  aCtx.lineWidth = 2.5;
  aCtx.strokeStyle = rgbStr(accent, 0.92);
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

function paintDropCardTexture(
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
      `${(skin.title || "SECRET LAIR").toUpperCase()} #${idx + 1}`,
      width / 2,
      height / 2,
    );
  }

  return makeCanvasTexture(c, true);
}

export interface BakedSecretLairInstance {
  group: THREE.Group;
  setOpenProgress: (progress: number) => void;
  dispose: () => void;
}

/**
 * Instantiate the baked `secret_lair_sleeve.glb`, skin its velvet-matte
 * obsidian outer envelope, satin-holographic inner folio, metallic pull-rails,
 * and 5 beveled foil drop cards, and wire the calm 2-stage slide + 5-card fan
 * (zero automatic shaking/wiggling).
 */
export async function createBakedSecretLairInstance(
  skin: SealedProductSkin,
): Promise<BakedSecretLairInstance> {
  const uniformScale = TARGET_SL_W / NATIVE_SL_W;
  const fallbackPool = [
    skin.commanderCardUrl,
    skin.secondaryArtUrl,
    skin.artUrl,
  ].filter((u): u is string => Boolean(u));

  const cardUrls: (string | null)[] = Array.from({ length: 5 }, (_, i) => {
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
    loadBakedSecretLairTemplate(),
    fetchImageCors(skin.artUrl),
    fetchImageCors(skin.symbolUrl),
    ...uniqueCardUrls.map((u) => fetchImageCors(u)),
  ]);

  const cardImgMap = new Map<string, ImageBitmap | HTMLImageElement | null>();
  uniqueCardUrls.forEach((u, i) => cardImgMap.set(u, fetchedCards[i] ?? null));

  const envMaps = paintSecretLairEnvelope(skin, artImg, symbolImg);
  const folioMaps = paintSecretLairFolio(skin, artImg, symbolImg);
  const cardTextures = cardUrls.map((u, i) =>
    paintDropCardTexture(skin, (u ? cardImgMap.get(u) : null) ?? artImg, i),
  );

  if (artImg && "close" in artImg) artImg.close();
  if (symbolImg && "close" in symbolImg) symbolImg.close();
  for (const img of fetchedCards) {
    if (img && "close" in img) img.close();
  }

  // Velvet-matte obsidian stock (clearcoat 0.0) so only foil filigree/symbol gleam!
  const envMat = new THREE.MeshPhysicalMaterial({
    map: envMaps.albedo,
    roughnessMap: envMaps.roughness,
    metalnessMap: envMaps.metalness,
    bumpMap: envMaps.bump,
    bumpScale: 0.0085,
    metalness: 0.92,
    roughness: 0.96,
    clearcoat: 0.0,
    envMapIntensity: 1.25,
  });
  const folioMat = new THREE.MeshPhysicalMaterial({
    map: folioMaps.albedo,
    roughnessMap: folioMaps.roughness,
    metalnessMap: folioMaps.metalness,
    bumpMap: folioMaps.bump,
    bumpScale: 0.0075,
    metalness: 0.84,
    roughness: 0.62,
    clearcoat: 0.48,
    clearcoatRoughness: 0.14,
    envMapIntensity: 1.35,
  });
  const obsidianMat = new THREE.MeshPhysicalMaterial({
    color: 0x0c0d12,
    metalness: 0.02,
    roughness: 0.88,
    clearcoat: 0.0,
    envMapIntensity: 0.35,
  });
  const metalMat = new THREE.MeshPhysicalMaterial({
    color: skin.accentColor,
    metalness: 0.94,
    roughness: 0.18,
    clearcoat: 0.6,
    envMapIntensity: 1.45,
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
        metalness: 0.32,
        roughness: 0.16,
        clearcoat: 0.78,
        clearcoatRoughness: 0.06,
        envMapIntensity: 1.4,
      }),
  );

  const cloned = template.clone(true);
  const group = new THREE.Group();
  group.name = "baked-secret-lair-sleeve";
  cloned.scale.setScalar(uniformScale);
  cloned.position.set(0, (-NATIVE_SL_H / 2) * uniformScale, 0);
  group.add(cloned);

  let innerFolio: THREE.Object3D | null = null;
  let innerFolioBaseX = 0;
  const dropCards: Array<{
    node: THREE.Object3D;
    basePos: THREE.Vector3;
    index: number;
  }> = [];

  const mapMaterialByName = (rawName: string): THREE.Material => {
    const n = rawName.toLowerCase();
    if (n.includes("slenv")) return envMat;
    if (n.includes("slfolio")) return folioMat;
    if (n.includes("slmetal")) return metalMat;
    if (n.includes("slobsidian")) return obsidianMat;
    if (n.includes("slcardback")) return cardBackMat;
    const cardMatch = n.match(/sldropcardmat_.*_(\d+)/);
    if (cardMatch) {
      const idx = Number.parseInt(cardMatch[1] ?? "0", 10);
      return cardMats[idx % cardMats.length] ?? cardMats[0]!;
    }
    return obsidianMat;
  };

  cloned.traverse((node) => {
    const lower = node.name.toLowerCase();
    if (lower.startsWith("innerfolio_")) {
      innerFolio = node;
      innerFolioBaseX = node.position.x;
    } else if (lower.startsWith("dropcard_")) {
      const match = lower.match(/dropcard_(\d+)_/);
      const idx = match ? Number.parseInt(match[1] ?? "0", 10) : 0;
      dropCards.push({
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

  // Symmetrical 5-card collector arc: -17°, -8.5°, 0°, +8.5°, +17° (calm, zero wiggle)
  const fanAnglesDeg = [17, 8.5, 0, -8.5, -17];
  const fanOffsetsX = [-0.046, -0.023, 0, 0.023, 0.046];
  const fanArchY = [-0.008, -0.002, 0.002, -0.002, -0.008];

  const setOpenProgress = (progress: number): void => {
    const t = Number.isFinite(progress)
      ? Math.max(0, Math.min(1, progress))
      : 0;
    // Stage 1 (0.0 -> 0.48): InnerFolio slides cleanly out to +X (+0.145m)
    const slideT = Math.max(0, Math.min(1, t / 0.48));
    const ss = slideT * slideT * (3 - 2 * slideT);
    if (innerFolio) {
      innerFolio.position.x = innerFolioBaseX + 0.145 * ss;
    }

    // Stage 2 (0.40 -> 1.0): 5 beveled foil cards glide straight UP & fan into calm collector arc
    const fanT = Math.max(0, Math.min(1, (t - 0.4) / 0.6));
    const sf = fanT * fanT * (3 - 2 * fanT);
    for (const c of dropCards) {
      const i = Math.max(0, Math.min(4, c.index));
      const rollRad = ((fanAnglesDeg[i] ?? 0) * Math.PI) / 180;
      c.node.position.set(
        c.basePos.x + (fanOffsetsX[i] ?? 0) * sf,
        c.basePos.y + (0.08 + (fanArchY[i] ?? 0)) * sf,
        c.basePos.z + (2 - i) * 0.0005 * sf,
      );
      c.node.rotation.set(0, 0, rollRad * sf);
    }
  };

  return {
    group,
    setOpenProgress,
    dispose() {
      envMaps.dispose();
      folioMaps.dispose();
      for (const tex of cardTextures) tex.dispose();
      envMat.dispose();
      folioMat.dispose();
      obsidianMat.dispose();
      metalMat.dispose();
      cardBackMat.dispose();
      for (const m of cardMats) m.dispose();
    },
  };
}
