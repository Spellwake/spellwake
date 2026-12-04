import * as THREE from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import {
  buildBakedPackMaps,
  createBakedPackFoilMaterial,
  loadBakedPackTemplates,
  type PackTier,
} from "@spellwake/booster-pack/three";
import type { SealedProductSkin } from "./product-spec";

/**
 * Baked 3D Multiplayer / Board-Game Box (`multiplayer_board_box.glb`) loader,
 * dynamic Scryfall runtime PBR skinner (wide telescoping board-game lid, front/side
 * skirt banners with flanking foil symbols, velvet-obsidian organizer tray, 4 color-coded
 * mini deck boxes with metallic clasps, Oversized Card, 3 foil booster packs, glossy
 * obsidian-black Spindown D20, and metallic Planar Die), and calm 2-stage unboxing motion.
 */

export const BAKED_MULTIPLAYER_BOX_MODEL_URL =
  "/models/sealed/multiplayer_board_box.glb";

const NATIVE_MB_W = 0.292;
const NATIVE_MB_H = 0.06;
const TARGET_MB_W = 1.96;

let multiplayerBoxTemplatePromise: Promise<THREE.Group> | null = null;

function resolveAssetUrl(path: string): string {
  const base =
    typeof import.meta !== "undefined" &&
    typeof (import.meta as { env?: { BASE_URL?: string } }).env?.BASE_URL ===
      "string"
      ? (import.meta as { env: { BASE_URL: string } }).env.BASE_URL
      : "/";
  return `${base.replace(/\/$/, "")}/${path.replace(/^\//, "")}`;
}

/** Load and cache the shared `multiplayer_board_box.glb` scene template. */
export function loadBakedMultiplayerBoxTemplate(): Promise<THREE.Group> {
  if (multiplayerBoxTemplatePromise) return multiplayerBoxTemplatePromise;
  multiplayerBoxTemplatePromise = (async () => {
    const loader = new GLTFLoader();
    const gltf = await loader.loadAsync(
      resolveAssetUrl(BAKED_MULTIPLAYER_BOX_MODEL_URL),
    );
    gltf.scene.updateMatrixWorld(true);
    return gltf.scene;
  })().catch((err) => {
    multiplayerBoxTemplatePromise = null;
    throw err;
  });
  return multiplayerBoxTemplatePromise;
}

function intToRgb(hex: number): [number, number, number] {
  return [(hex >> 16) & 255, (hex >> 8) & 255, hex & 255];
}

function hexCss(hex: number): string {
  return `#${hex.toString(16).padStart(6, "0")}`;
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

interface MultiplayerPanelTextures {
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

function paintMultiplayerLid(
  skin: SealedProductSkin,
  artImg: ImageBitmap | HTMLImageElement | null,
  symbolImg: ImageBitmap | HTMLImageElement | null,
): MultiplayerPanelTextures {
  const width = 1080;
  const height = 810;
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

  rCtx.fillStyle = "rgb(120, 120, 120)";
  rCtx.fillRect(0, 0, width, height);
  mCtx.fillStyle = "rgb(26, 26, 26)";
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

  const botScrim = aCtx.createLinearGradient(0, height * 0.4, 0, height);
  botScrim.addColorStop(0, "rgba(8, 10, 15, 0)");
  botScrim.addColorStop(0.55, "rgba(8, 10, 15, 0.58)");
  botScrim.addColorStop(1, "rgba(8, 10, 15, 0.9)");
  aCtx.fillStyle = botScrim;
  aCtx.fillRect(0, height * 0.4, width, height * 0.6);

  // Double metallic filigree border
  for (const [inset, lw] of [
    [22, 4],
    [34, 2],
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
  const symSize = 112;
  const symX = Math.round(cx - symSize / 2);
  const symY = Math.round(height * 0.46);

  if (symbolImg) {
    const darkStamp = renderTintedSymbol(
      symbolImg,
      symSize,
      "rgba(0, 0, 0, 0.74)",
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

  const displayName = (skin.title || "GAME NIGHT").trim().toUpperCase();
  let titlePx = 72;
  aCtx.font = `700 ${titlePx}px Georgia, "Times New Roman", serif`;
  while (titlePx > 30 && aCtx.measureText(displayName).width > width * 0.84) {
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

  const subTxt = (
    skin.contentsLineOverride ??
    "GAME NIGHT BOX  ·  4 DECKS  ·  3 PACKS  ·  D20"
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
  const pillTopY = titleBottomY + 26;
  const pillH = Math.round(subPx * 1.85);
  const pillW = Math.min(width * 0.86, subW + 48);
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

function paintMultiplayerSkirt(
  skin: SealedProductSkin,
  artImg: ImageBitmap | HTMLImageElement | null,
  symbolImg: ImageBitmap | HTMLImageElement | null,
): MultiplayerPanelTextures {
  const width = 1080;
  const height = 192;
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

  rCtx.fillStyle = "rgb(124, 124, 124)";
  rCtx.fillRect(0, 0, width, height);
  mCtx.fillStyle = "rgb(26, 26, 26)";
  mCtx.fillRect(0, 0, width, height);
  bCtx.fillStyle = "rgb(128, 128, 128)";
  bCtx.fillRect(0, 0, width, height);

  aCtx.fillStyle = rgbStr(mixRgb(primary, trim, 0.45));
  aCtx.fillRect(0, 0, width, height);

  if (artImg) {
    aCtx.save();
    aCtx.globalAlpha = 0.28;
    drawCoverImage(aCtx, artImg, 0, 0, width, height);
    aCtx.restore();
  }
  aCtx.fillStyle = "rgba(8, 10, 15, 0.56)";
  aCtx.fillRect(0, 0, width, height);

  aCtx.strokeStyle = rgbStr(accent, 0.92);
  aCtx.lineWidth = 4;
  aCtx.strokeRect(14, 14, width - 28, height - 28);

  mCtx.strokeStyle = "rgb(240, 240, 240)";
  mCtx.lineWidth = 4;
  mCtx.strokeRect(14, 14, width - 28, height - 28);

  // Flanking foil symbols with guaranteed 90px clearance from title text
  const symSize = 72;
  const leftSymX = 48;
  const rightSymX = width - 48 - symSize;
  const symY = Math.round((height - symSize) / 2);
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
    if (foilStamp) {
      aCtx.drawImage(foilStamp, leftSymX, symY);
      aCtx.drawImage(foilStamp, rightSymX, symY);
    }
    if (metalStamp) {
      mCtx.drawImage(metalStamp, leftSymX, symY);
      mCtx.drawImage(metalStamp, rightSymX, symY);
    }
  }

  const maxTitleW = rightSymX - (leftSymX + symSize) - 180;
  const bannerTxt = `${(skin.title || "GAME NIGHT").trim().toUpperCase()}  ·  ${(skin.retailBadgeOverride ?? "GAME NIGHT BOX").trim().toUpperCase()}`;
  let fontPx = 42;
  aCtx.font = `700 ${fontPx}px Georgia, "Times New Roman", serif`;
  while (fontPx > 20 && aCtx.measureText(bannerTxt).width > maxTitleW) {
    fontPx -= 2;
    aCtx.font = `700 ${fontPx}px Georgia, "Times New Roman", serif`;
  }
  aCtx.textAlign = "center";
  aCtx.textBaseline = "middle";
  aCtx.lineJoin = "round";
  aCtx.lineWidth = 5;
  aCtx.strokeStyle = "rgba(0, 0, 0, 0.9)";
  aCtx.strokeText(bannerTxt, width / 2 + 2, height / 2 + 3);
  aCtx.fillStyle = "rgb(252, 248, 240)";
  aCtx.fillText(bannerTxt, width / 2, height / 2);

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

function paintOversizedCard(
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
      `${(skin.title || "GAME NIGHT").toUpperCase()} OVERSIZED`,
      width / 2,
      height / 2,
    );
  }

  return makeCanvasTexture(c, true);
}

function makeBoardMaterial(
  maps: MultiplayerPanelTextures,
  isFoil: boolean,
): THREE.MeshPhysicalMaterial {
  return new THREE.MeshPhysicalMaterial({
    map: maps.albedo,
    roughnessMap: maps.roughness,
    metalnessMap: maps.metalness,
    bumpMap: maps.bump,
    bumpScale: 0.008,
    metalness: isFoil ? 0.88 : 0.72,
    roughness: isFoil ? 0.64 : 0.8,
    clearcoat: isFoil ? 0.44 : 0.28,
    clearcoatRoughness: 0.14,
    envMapIntensity: isFoil ? 1.35 : 1.05,
  });
}

export interface BakedMultiplayerBoxInstance {
  group: THREE.Group;
  setOpenProgress: (progress: number) => void;
  dispose: () => void;
}

/**
 * Instantiate the baked `multiplayer_board_box.glb`, skin its telescoping
 * board-game lid, skirt banners, velvet organizer tray, 4 mini deck boxes,
 * Oversized Card, 3 foil booster packs, obsidian D20, and metallic Planar Die,
 * and wire the calm 2-stage unboxing motion (zero automatic wiggle).
 */
export async function createBakedMultiplayerBoxInstance(
  skin: SealedProductSkin,
): Promise<BakedMultiplayerBoxInstance> {
  const isFoil = skin.finish === "collector_foil";
  const tier: PackTier = skin.packTier ?? "play";
  const uniformScale = TARGET_MB_W / NATIVE_MB_W;
  const oversizedUrl =
    skin.commanderCardUrl ?? skin.secondaryArtUrl ?? skin.artUrl ?? null;

  const [
    template,
    packTemplates,
    artImg,
    symbolImg,
    oversizedImg,
    innerPackMaps,
  ] = await Promise.all([
    loadBakedMultiplayerBoxTemplate(),
    loadBakedPackTemplates(),
    fetchImageCors(skin.artUrl),
    fetchImageCors(skin.symbolUrl),
    oversizedUrl && oversizedUrl !== skin.artUrl
      ? fetchImageCors(oversizedUrl)
      : Promise.resolve(null),
    buildBakedPackMaps(
      {
        setName: skin.title,
        kind:
          tier === "collector"
            ? "Collector Booster"
            : tier === "set"
              ? "Set Booster"
              : tier === "draft"
                ? "Draft Booster"
                : "Play Booster",
        tier,
        palette: {
          hue: hexCss(skin.primaryColor),
          deep: hexCss(skin.trimColor),
          glow: `${hexCss(skin.accentColor)}90`,
        },
        symbolUrl: skin.symbolUrl ?? null,
        artUrl: skin.artUrl ?? null,
        serif: 'Georgia, "Times New Roman", serif',
      },
      { anisotropy: 4, resolution: 1024 },
    ),
  ]);

  const lidMaps = paintMultiplayerLid(skin, artImg, symbolImg);
  const skirtMaps = paintMultiplayerSkirt(skin, artImg, symbolImg);
  const oversizedTex = paintOversizedCard(skin, oversizedImg ?? artImg);

  if (artImg && "close" in artImg) artImg.close();
  if (symbolImg && "close" in symbolImg) symbolImg.close();
  if (oversizedImg && "close" in oversizedImg) oversizedImg.close();

  const lidMat = makeBoardMaterial(lidMaps, isFoil);
  const skirtMat = makeBoardMaterial(skirtMaps, isFoil);
  const innerPackMat = createBakedPackFoilMaterial(
    innerPackMaps,
    packTemplates.normalMap,
    packTemplates.aoMap,
  );

  const velvetMat = new THREE.MeshPhysicalMaterial({
    color: 0x0b0a10,
    metalness: 0.02,
    roughness: 0.94,
    sheen: 0.75,
    sheenRoughness: 0.68,
    envMapIntensity: 0.35,
  });
  const trimRgb = mixRgb(intToRgb(skin.primaryColor), [130, 145, 140], 0.36);
  const trimMat = new THREE.MeshPhysicalMaterial({
    color: new THREE.Color(trimRgb[0] / 255, trimRgb[1] / 255, trimRgb[2] / 255),
    metalness: 0.14,
    roughness: 0.44,
    clearcoat: 0.22,
    envMapIntensity: 0.9,
  });
  const metalMat = new THREE.MeshPhysicalMaterial({
    color: skin.accentColor,
    metalness: 0.92,
    roughness: 0.2,
    clearcoat: 0.6,
    envMapIntensity: 1.45,
  });
  const foilCrimpMat = new THREE.MeshPhysicalMaterial({
    color: skin.accentColor,
    metalness: 0.88,
    roughness: 0.28,
    envMapIntensity: 1.35,
  });
  const miniDeckColors = [0xf2ede2, 0xa8c8e8, 0xe8a8a8, 0xa8d4b4];
  const miniDeckMats = miniDeckColors.map(
    (col) =>
      new THREE.MeshPhysicalMaterial({
        color: col,
        metalness: 0.06,
        roughness: 0.38,
        clearcoat: 0.3,
        envMapIntensity: 0.9,
      }),
  );
  const oversizedMat = new THREE.MeshPhysicalMaterial({
    map: oversizedTex,
    metalness: 0.26,
    roughness: 0.18,
    clearcoat: 0.68,
    clearcoatRoughness: 0.07,
    envMapIntensity: 1.35,
  });
  const cardBackMat = new THREE.MeshPhysicalMaterial({
    color: 0x0c0e14,
    metalness: 0.08,
    roughness: 0.46,
    envMapIntensity: 0.55,
  });
  const obsidianD20Mat = new THREE.MeshPhysicalMaterial({
    color: 0x101319,
    metalness: 0.28,
    roughness: 0.14,
    clearcoat: 1.0,
    clearcoatRoughness: 0.05,
    envMapIntensity: 1.65,
  });

  const cloned = template.clone(true);
  const group = new THREE.Group();
  group.name = "baked-multiplayer-board-box";
  cloned.scale.setScalar(uniformScale);
  cloned.position.set(0, (-NATIVE_MB_H / 2) * uniformScale, 0);
  group.add(cloned);

  let boxLid: THREE.Object3D | null = null;
  let oversizedCard: THREE.Object3D | null = null;
  let oversizedBasePos = new THREE.Vector3();
  const foilPacks: Array<{
    node: THREE.Object3D;
    basePos: THREE.Vector3;
    index: number;
  }> = [];

  const mapMaterialByName = (rawName: string): THREE.Material => {
    const n = rawName.toLowerCase();
    if (n.includes("mblid")) return lidMat;
    if (n.includes("mbskirt")) return skirtMat;
    if (n.includes("mbtrim")) return trimMat;
    if (n.includes("mbvelvet")) return velvetMat;
    if (n.includes("mbpack")) return innerPackMat;
    if (n.includes("mbfoil")) return foilCrimpMat;
    if (n.includes("mbmetal")) return metalMat;
    if (n.includes("mboversized")) return oversizedMat;
    if (n.includes("mbcardback")) return cardBackMat;
    if (n.includes("spindown") || n.includes("obsidian")) return obsidianD20Mat;
    const deckMatch = n.match(/minideckmat_.*_(\d+)/);
    if (deckMatch) {
      const idx = Number.parseInt(deckMatch[1] ?? "0", 10);
      return miniDeckMats[idx % miniDeckMats.length] ?? miniDeckMats[0]!;
    }
    return velvetMat;
  };

  cloned.traverse((node) => {
    const lower = node.name.toLowerCase();
    if (lower.startsWith("boxlid_")) boxLid = node;
    else if (lower.startsWith("oversizedcard_")) {
      oversizedCard = node;
      oversizedBasePos = node.position.clone();
    } else if (lower.startsWith("foilpack_")) {
      const match = lower.match(/foilpack_(\d+)_/);
      const idx = match ? Number.parseInt(match[1] ?? "0", 10) : 0;
      foilPacks.push({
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

  const setOpenProgress = (progress: number): void => {
    const t = Number.isFinite(progress)
      ? Math.max(0, Math.min(1, progress))
      : 0;

    // Stage 1 (0.00 -> 0.50): Telescoping lid lifts straight up & glides behind tilted +72 deg
    const lidT = Math.max(0, Math.min(1, t / 0.5));
    const liftT = Math.min(1, lidT / 0.45);
    const backT = Math.max(0, (lidT - 0.35) / 0.65);
    const sLift = liftT * liftT * (3 - 2 * liftT);
    const sBack = backT * backT * (3 - 2 * backT);
    if (boxLid) {
      boxLid.position.set(0, 0.088 * sLift + 0.024 * sBack, -0.145 * sBack);
      boxLid.rotation.set(((72 * Math.PI) / 180) * sBack, 0, 0);
    }

    // Stage 2 (0.42 -> 1.00): Oversized Card & 3 foil packs rise calmly into display pose
    const revT = Math.max(0, Math.min(1, (t - 0.42) / 0.58));
    const sRev = revT * revT * (3 - 2 * revT);

    if (oversizedCard) {
      oversizedCard.position.set(
        oversizedBasePos.x,
        oversizedBasePos.y + 0.072 * sRev,
        oversizedBasePos.z + 0.012 * sRev,
      );
      oversizedCard.rotation.set(-Math.PI / 2 + (Math.PI / 2 - 0.14) * sRev, 0, 0);
    }

    const packSpreadX = [-0.024, 0, 0.024];
    const packRollDeg = [8, 0, -8];
    for (const p of foilPacks) {
      const i = Math.max(0, Math.min(2, p.index));
      p.node.position.set(
        p.basePos.x + (packSpreadX[i] ?? 0) * sRev,
        p.basePos.y + (0.068 - i * 0.004) * sRev,
        p.basePos.z + (2 - i) * 0.006 * sRev,
      );
      p.node.rotation.set(
        -Math.PI / 2 + (Math.PI / 2 - 0.18) * sRev,
        0,
        (((packRollDeg[i] ?? 0) * Math.PI) / 180) * sRev,
      );
    }
  };

  return {
    group,
    setOpenProgress,
    dispose() {
      lidMaps.dispose();
      skirtMaps.dispose();
      innerPackMaps.dispose();
      oversizedTex.dispose();
      lidMat.dispose();
      skirtMat.dispose();
      innerPackMat.dispose();
      velvetMat.dispose();
      trimMat.dispose();
      metalMat.dispose();
      foilCrimpMat.dispose();
      for (const m of miniDeckMats) m.dispose();
      oversizedMat.dispose();
      cardBackMat.dispose();
      obsidianD20Mat.dispose();
    },
  };
}
