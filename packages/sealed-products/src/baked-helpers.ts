import * as THREE from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import { fetchImageCors } from "./fetch-image-cors";
import type { SealedProductSkin } from "./product-spec";

export function clamp01(v: number): number {
  if (!Number.isFinite(v)) return 0;
  return Math.max(0, Math.min(1, v));
}

export function smoothstep(edge0: number, edge1: number, x: number): number {
  const t = clamp01((x - edge0) / Math.max(1e-6, edge1 - edge0));
  return t * t * (3 - 2 * t);
}

export function resolveSealedAssetUrl(path: string): string {
  const base =
    typeof import.meta !== "undefined" &&
    typeof (import.meta as { env?: { BASE_URL?: string } }).env?.BASE_URL ===
      "string"
      ? (import.meta as { env: { BASE_URL: string } }).env.BASE_URL
      : "/";
  return `${base.replace(/\/$/, "")}/${path.replace(/^\//, "")}`;
}

const templateCache = new Map<string, Promise<THREE.Group>>();

export function loadCachedGlbTemplate(url: string): Promise<THREE.Group> {
  const existing = templateCache.get(url);
  if (existing) return existing;
  const promise = (async () => {
    const loader = new GLTFLoader();
    const gltf = await loader.loadAsync(resolveSealedAssetUrl(url));
    gltf.scene.updateMatrixWorld(true);
    return gltf.scene;
  })().catch((err) => {
    templateCache.delete(url);
    throw err;
  });
  templateCache.set(url, promise);
  return promise;
}

export function intToRgb(hex: number): [number, number, number] {
  return [(hex >> 16) & 255, (hex >> 8) & 255, hex & 255];
}

export function hexCss(hex: number): string {
  return `#${hex.toString(16).padStart(6, "0")}`;
}

export function rgbStr(c: readonly [number, number, number], a = 1): string {
  return a >= 1
    ? `rgb(${c[0]}, ${c[1]}, ${c[2]})`
    : `rgba(${c[0]}, ${c[1]}, ${c[2]}, ${a})`;
}

export function mixRgb(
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

export function drawCoverImage(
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
  let sWidth = sw;
  let sHeight = sh;
  if (srcAr > targetAr) {
    sWidth = sh * targetAr;
    sx = (sw - sWidth) * 0.5;
  } else {
    sHeight = sw / targetAr;
    sy = (sh - sHeight) * 0.42;
  }
  ctx.drawImage(img, sx, sy, sWidth, sHeight, dx, dy, dw, dh);
}

export function renderTintedSymbol(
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

export interface PaintedPanelTexture {
  texture: THREE.CanvasTexture;
  dispose(): void;
}

/**
 * Paint a crisp retail packaging panel (box front, lid, spine, header, etc.)
 * with full-bleed Scryfall key art, set title, official set symbol, and gold trim.
 */
export function paintRetailPanelTexture(options: {
  width: number;
  height: number;
  skin: SealedProductSkin;
  artImg: ImageBitmap | HTMLImageElement | null;
  symbolImg: ImageBitmap | HTMLImageElement | null;
  badgeText?: string;
  subtitleText?: string;
  darkBackdrop?: boolean;
  borderGold?: boolean;
  insetArt?: boolean;
  flipY?: boolean;
}): PaintedPanelTexture {
  const {
    width,
    height,
    skin,
    artImg,
    symbolImg,
    badgeText,
    subtitleText,
    darkBackdrop = false,
    borderGold = true,
    insetArt = false,
    flipY = false,
  } = options;

  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext("2d");
  if (ctx) {
    const primary = intToRgb(skin.primaryColor);
    const accent = intToRgb(skin.accentColor);
    const trim = intToRgb(skin.trimColor);
    const bgTop = darkBackdrop
      ? mixRgb(trim, [10, 12, 18], 0.72)
      : mixRgb(primary, trim, 0.45);
    const bgBot = darkBackdrop
      ? [8, 9, 14] as const
      : mixRgb(trim, [6, 8, 14], 0.55);

    const grad = ctx.createLinearGradient(0, 0, 0, height);
    grad.addColorStop(0, rgbStr(bgTop));
    grad.addColorStop(1, rgbStr(bgBot));
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, width, height);

    if (artImg) {
      if (insetArt) {
        const padX = Math.round(width * 0.08);
        const padTop = Math.round(height * 0.14);
        const artW = width - padX * 2;
        const artH = Math.round(height * 0.58);
        ctx.save();
        ctx.beginPath();
        ctx.rect(padX, padTop, artW, artH);
        ctx.clip();
        drawCoverImage(ctx, artImg, padX, padTop, artW, artH);
        ctx.restore();
        if (borderGold) {
          ctx.strokeStyle = rgbStr(accent, 0.85);
          ctx.lineWidth = Math.max(2, Math.round(width * 0.004));
          ctx.strokeRect(padX, padTop, artW, artH);
        }
      } else {
        drawCoverImage(ctx, artImg, 0, 0, width, height);
        const vig = ctx.createLinearGradient(0, 0, 0, height);
        vig.addColorStop(0, "rgba(6,8,14,0.48)");
        vig.addColorStop(0.28, "rgba(6,8,14,0.06)");
        vig.addColorStop(0.68, "rgba(6,8,14,0.16)");
        vig.addColorStop(1, "rgba(6,8,14,0.82)");
        ctx.fillStyle = vig;
        ctx.fillRect(0, 0, width, height);
      }
    }

    if (borderGold) {
      const m = Math.round(Math.min(width, height) * 0.032);
      ctx.strokeStyle = rgbStr(accent, 0.72);
      ctx.lineWidth = Math.max(2, Math.round(Math.min(width, height) * 0.0045));
      ctx.strokeRect(m, m, width - m * 2, height - m * 2);
    }

    // Top badge
    if (badgeText) {
      const fs = Math.max(18, Math.round(height * 0.044));
      ctx.font = `700 ${fs}px system-ui, -apple-system, "Segoe UI", sans-serif`;
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      ctx.fillStyle = rgbStr(accent, 0.96);
      ctx.shadowColor = "rgba(0,0,0,0.85)";
      ctx.shadowBlur = 8;
      ctx.fillText(badgeText.toUpperCase(), width * 0.5, height * 0.085, width * 0.86);
      ctx.shadowBlur = 0;
    }

    // Set title near bottom
    const titleStr = (skin.title || skin.setCode).toUpperCase();
    const titleFs = Math.max(24, Math.round(height * 0.072));
    ctx.font = `800 ${titleFs}px Georgia, "Times New Roman", serif`;
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillStyle = "#f7f3e8";
    ctx.shadowColor = "rgba(0,0,0,0.92)";
    ctx.shadowBlur = 12;
    ctx.fillText(titleStr, width * 0.5, height * 0.84, width * 0.84);
    ctx.shadowBlur = 0;

    if (subtitleText) {
      const subFs = Math.max(15, Math.round(height * 0.034));
      ctx.font = `600 ${subFs}px system-ui, -apple-system, "Segoe UI", sans-serif`;
      ctx.fillStyle = rgbStr(accent, 0.9);
      ctx.fillText(subtitleText.toUpperCase(), width * 0.5, height * 0.92, width * 0.84);
    }

    const symSize = Math.round(Math.min(width, height) * 0.13);
    const tinted = renderTintedSymbol(symbolImg, symSize, rgbStr(accent, 0.95));
    if (tinted) {
      ctx.drawImage(
        tinted,
        Math.round(width * 0.5 - symSize * 0.5),
        Math.round(height * 0.69 - symSize * 0.5),
      );
    }
  }

  const texture = new THREE.CanvasTexture(canvas);
  texture.colorSpace = THREE.SRGBColorSpace;
  texture.flipY = flipY;
  texture.anisotropy = 4;
  texture.needsUpdate = true;

  return {
    texture,
    dispose() {
      texture.dispose();
    },
  };
}

/**
 * Paint a foil card face texture from a real pulled Scryfall card image URL
 * (falling back to set art + title frame if the URL is absent/offline).
 */
export async function createCardFaceMaterial(
  cardUrl: string | null | undefined,
  skin: SealedProductSkin,
  fallbackArt: ImageBitmap | HTMLImageElement | null,
  foil = true,
  flipY = false,
): Promise<{ material: THREE.MeshPhysicalMaterial; dispose(): void }> {
  const cardImg = cardUrl ? await fetchImageCors(cardUrl) : null;
  const w = 512;
  const h = 716;
  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext("2d");
  if (ctx) {
    ctx.fillStyle = "#111318";
    ctx.fillRect(0, 0, w, h);
    if (cardImg) {
      drawCoverImage(ctx, cardImg, 0, 0, w, h);
    } else {
      const accent = intToRgb(skin.accentColor);
      ctx.fillStyle = rgbStr(intToRgb(skin.primaryColor));
      ctx.fillRect(14, 14, w - 28, h - 28);
      if (fallbackArt) {
        drawCoverImage(ctx, fallbackArt, 28, 76, w - 56, 360);
      }
      ctx.strokeStyle = rgbStr(accent, 0.9);
      ctx.lineWidth = 6;
      ctx.strokeRect(18, 18, w - 36, h - 36);
      ctx.fillStyle = "#f4efe4";
      ctx.font = '700 26px Georgia, "Times New Roman", serif';
      ctx.textAlign = "center";
      ctx.fillText(skin.title.toUpperCase(), w / 2, 512, w - 72);
    }
  }
  const tex = new THREE.CanvasTexture(canvas);
  tex.colorSpace = THREE.SRGBColorSpace;
  tex.flipY = flipY;
  tex.anisotropy = 4;
  tex.needsUpdate = true;

  const material = new THREE.MeshPhysicalMaterial({
    map: tex,
    roughness: foil ? 0.22 : 0.36,
    metalness: foil ? 0.32 : 0.04,
    clearcoat: foil ? 0.72 : 0.2,
    clearcoatRoughness: 0.14,
    iridescence: foil ? 0.45 : 0,
    iridescenceIOR: 1.35,
  });

  return {
    material,
    dispose() {
      tex.dispose();
      material.dispose();
    },
  };
}
