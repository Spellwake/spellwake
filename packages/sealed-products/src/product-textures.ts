import * as THREE from "three";
import {
  SEALED_MODEL_CATALOG,
  type SealedProductModelKind,
  type SealedProductSkin,
} from "./product-spec";

export interface PackagingPbrMaps {
  readonly color: THREE.CanvasTexture;
  readonly normal: THREE.CanvasTexture;
  readonly finish: THREE.CanvasTexture;
  dispose(): void;
}

export type PackagingFaceMode =
  | "hero_face"
  | "wrap_side"
  | "window_footer"
  | "inner_marquee"
  | "secret_lair_outer"
  | "secret_lair_folio"
  | "master_carton_face";

export interface PackagingMapOptions {
  readonly width?: number;
  readonly height?: number;
}

const MAX_IMAGE_CACHE = 96;
const imageCache = new Map<string, Promise<HTMLImageElement | null>>();

function loadCorsImage(url: string | null | undefined): Promise<HTMLImageElement | null> {
  if (!url || typeof Image === "undefined") return Promise.resolve(null);
  const existing = imageCache.get(url);
  if (existing) return existing;
  const promise = new Promise<HTMLImageElement | null>((resolve) => {
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.onload = () => resolve(img);
    img.onerror = () => {
      imageCache.delete(url);
      resolve(null);
    };
    img.src = url;
  });
  if (imageCache.size >= MAX_IMAGE_CACHE) {
    const oldest = imageCache.keys().next().value;
    if (oldest !== undefined) imageCache.delete(oldest);
  }
  imageCache.set(url, promise);
  return promise;
}

function hexToCss(hex: number): string {
  return `#${hex.toString(16).padStart(6, "0")}`;
}

function mixHexCss(hex: number, factor: number): string {
  const r = Math.min(255, Math.max(0, Math.round(((hex >> 16) & 0xff) * factor)));
  const g = Math.min(255, Math.max(0, Math.round(((hex >> 8) & 0xff) * factor)));
  const b = Math.min(255, Math.max(0, Math.round((hex & 0xff) * factor)));
  return `rgb(${r}, ${g}, ${b})`;
}

/** Deterministic paperboard/linen micro-grain + embossed logo/type heightfield -> normal map. */
function buildNormalFromEmbossCanvas(
  embossCanvas: HTMLCanvasElement,
  grainStrength: number,
  embossStrength: number,
): HTMLCanvasElement {
  const w = embossCanvas.width;
  const h = embossCanvas.height;
  const srcCtx = embossCanvas.getContext("2d")!;
  const src = srcCtx.getImageData(0, 0, w, h).data;

  const outCanvas = document.createElement("canvas");
  outCanvas.width = w;
  outCanvas.height = h;
  const outCtx = outCanvas.getContext("2d")!;
  const outImg = outCtx.createImageData(w, h);
  const dst = outImg.data;

  const height = new Float32Array(w * h);
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const idx = (y * w + x) * 4;
      const emb = (src[idx]! / 255) * embossStrength;
      const grain =
        (Math.sin(x * 1.15) * Math.cos(y * 1.15) * 0.5 +
          Math.sin((x + y) * 0.45) * 0.5) *
        grainStrength;
      height[y * w + x] = emb + grain;
    }
  }

  for (let y = 0; y < h; y++) {
    const ym = y > 0 ? y - 1 : 0;
    const yp = y < h - 1 ? y + 1 : h - 1;
    for (let x = 0; x < w; x++) {
      const xm = x > 0 ? x - 1 : 0;
      const xp = x < w - 1 ? x + 1 : w - 1;
      const dx = height[y * w + xp]! - height[y * w + xm]!;
      const dy = height[yp * w + x]! - height[ym * w + x]!;
      const inv = 1 / Math.hypot(dx, dy, 1);
      const o = (y * w + x) * 4;
      dst[o] = Math.round((-dx * inv * 0.5 + 0.5) * 255);
      dst[o + 1] = Math.round((-dy * inv * 0.5 + 0.5) * 255);
      dst[o + 2] = Math.round((inv * 0.5 + 0.5) * 255);
      dst[o + 3] = 255;
    }
  }
  outCtx.putImageData(outImg, 0, 0);
  return outCanvas;
}

function drawCoverImage(
  ctx: CanvasRenderingContext2D,
  img: HTMLImageElement,
  x: number,
  y: number,
  w: number,
  h: number,
  overscan = 1.05,
): void {
  const scale = Math.max(w / img.naturalWidth, h / img.naturalHeight) * overscan;
  const dw = img.naturalWidth * scale;
  const dh = img.naturalHeight * scale;
  const dx = x + (w - dw) / 2;
  const dy = y + (h - dh) / 2;
  ctx.save();
  ctx.beginPath();
  ctx.rect(x, y, w, h);
  ctx.clip();
  ctx.drawImage(img, dx, dy, dw, dh);
  ctx.restore();
}

function stampGoldSymbol(
  ctx: CanvasRenderingContext2D,
  eCtx: CanvasRenderingContext2D,
  fCtx: CanvasRenderingContext2D,
  symbolImg: HTMLImageElement,
  cx: number,
  cy: number,
  symSize: number,
  accentColor: number,
): void {
  const sx = Math.round(cx - symSize / 2);
  const sy = Math.round(cy - symSize / 2);

  const tint = document.createElement("canvas");
  tint.width = symSize;
  tint.height = symSize;
  const tCtx = tint.getContext("2d")!;
  tCtx.drawImage(symbolImg, 0, 0, symSize, symSize);
  tCtx.globalCompositeOperation = "source-in";
  const symGrad = tCtx.createLinearGradient(0, 0, 0, symSize);
  symGrad.addColorStop(0, "#fff8e0");
  symGrad.addColorStop(0.45, hexToCss(accentColor));
  symGrad.addColorStop(1, mixHexCss(accentColor, 0.58));
  tCtx.fillStyle = symGrad;
  tCtx.fillRect(0, 0, symSize, symSize);

  ctx.save();
  ctx.shadowColor = "rgba(0, 0, 0, 0.88)";
  ctx.shadowBlur = Math.max(6, Math.round(symSize * 0.22));
  ctx.drawImage(tint, sx, sy);
  ctx.restore();

  eCtx.drawImage(tint, sx, sy);

  const fSym = document.createElement("canvas");
  fSym.width = symSize;
  fSym.height = symSize;
  const fsCtx = fSym.getContext("2d")!;
  fsCtx.drawImage(symbolImg, 0, 0, symSize, symSize);
  fsCtx.globalCompositeOperation = "source-in";
  fsCtx.fillStyle = "rgb(250, 30, 250)";
  fsCtx.fillRect(0, 0, symSize, symSize);
  fCtx.drawImage(fSym, sx, sy);
}

/**
 * Draw aspect-ratio-accurate retail Magic packaging print + embossed foil typography +
 * paperboard normal & finish maps (`R: iridescence, G: roughness, B: metalness`) matching
 * Pack Architecture v3 so zero text or emblems ever stretch across non-square box faces.
 */
export async function createPackagingMaps(
  kind: SealedProductModelKind,
  skin: SealedProductSkin,
  variant: PackagingFaceMode = "hero_face",
  options: PackagingMapOptions = {},
): Promise<PackagingPbrMaps | null> {
  if (typeof document === "undefined") return null;

  const w = options.width ?? (variant === "wrap_side" ? 448 : 896);
  const h = options.height ?? (variant === "wrap_side" ? 448 : 576);
  const minDim = Math.min(w, h);

  const [artImg, secArtImg, symbolImg] = await Promise.all([
    loadCorsImage(skin.artUrl),
    loadCorsImage(skin.secondaryArtUrl),
    loadCorsImage(skin.symbolUrl),
  ]);

  const colorCanvas = document.createElement("canvas");
  colorCanvas.width = w;
  colorCanvas.height = h;
  const ctx = colorCanvas.getContext("2d")!;

  const embossCanvas = document.createElement("canvas");
  embossCanvas.width = w;
  embossCanvas.height = h;
  const eCtx = embossCanvas.getContext("2d")!;
  eCtx.fillStyle = "#000000";
  eCtx.fillRect(0, 0, w, h);

  const finishCanvas = document.createElement("canvas");
  finishCanvas.width = w;
  finishCanvas.height = h;
  const fCtx = finishCanvas.getContext("2d")!;

  const isFoil =
    skin.finish === "collector_foil" ||
    variant === "secret_lair_folio" ||
    variant === "inner_marquee";
  const isSatin = skin.finish === "satin" || variant === "secret_lair_outer";
  const baseIrid = isFoil ? 215 : isSatin ? 55 : 14;
  const baseRough = isFoil ? 54 : isSatin ? 98 : 152;
  const baseMetal = isFoil ? 205 : isSatin ? 55 : 18;
  fCtx.fillStyle = `rgb(${baseIrid}, ${baseRough}, ${baseMetal})`;
  fCtx.fillRect(0, 0, w, h);

  // Base gradient background
  const bg = ctx.createLinearGradient(0, 0, w, h);
  if (variant === "secret_lair_outer") {
    bg.addColorStop(0, "#14161f");
    bg.addColorStop(0.5, "#0c0e15");
    bg.addColorStop(1, "#18141c");
  } else {
    bg.addColorStop(0, mixHexCss(skin.primaryColor, 1.15));
    bg.addColorStop(0.55, hexToCss(skin.primaryColor));
    bg.addColorStop(1, hexToCss(skin.trimColor));
  }
  ctx.fillStyle = bg;
  ctx.fillRect(0, 0, w, h);

  const meta = SEALED_MODEL_CATALOG.find((m) => m.kind === kind)!;
  const cleanTitle = skin.title.toUpperCase();
  const retailBadge = (skin.retailBadgeOverride ?? meta.retailBadge).toUpperCase();
  const contentsLine = (
    skin.contentsLineOverride ??
    (kind === "booster_box" && skin.packCount
      ? `${skin.packCount} BOOSTERS · FACTORY SEALED DISPLAY`
      : meta.contentsLine)
  ).toUpperCase();
  const pad = Math.round(minDim * 0.045);

  if (variant === "master_carton_face") {
    // Authentic kraft corrugated wholesale shipping carton with factory stencil & security tape
    const kraftGrad = ctx.createLinearGradient(0, 0, w, h);
    kraftGrad.addColorStop(0, "#7c5e3c");
    kraftGrad.addColorStop(0.5, "#6b4f31");
    kraftGrad.addColorStop(1, "#573f26");
    ctx.fillStyle = kraftGrad;
    ctx.fillRect(0, 0, w, h);
    fCtx.fillStyle = "rgb(6, 224, 4)";
    fCtx.fillRect(0, 0, w, h);

    // Subtle horizontal corrugated cardboard flute lines
    ctx.fillStyle = "rgba(32, 20, 10, 0.14)";
    for (let y = 0; y < h; y += 9) {
      ctx.fillRect(0, y, w, 3);
      eCtx.fillStyle = "#363636";
      eCtx.fillRect(0, y, w, 3);
    }

    // Center obsidian & gold security tape band
    const tapeH = Math.round(h * 0.12);
    const tapeY = Math.round((h - tapeH) / 2);
    ctx.fillStyle = "#12151d";
    ctx.fillRect(0, tapeY, w, tapeH);
    ctx.fillStyle = hexToCss(skin.accentColor);
    ctx.fillRect(0, tapeY, w, 4);
    ctx.fillRect(0, tapeY + tapeH - 4, w, 4);
    fCtx.fillStyle = "rgb(40, 88, 95)";
    fCtx.fillRect(0, tapeY, w, tapeH);

    // Bold black factory shipping stencil
    ctx.fillStyle = "rgba(18, 12, 8, 0.86)";
    ctx.strokeStyle = "rgba(18, 12, 8, 0.72)";
    ctx.lineWidth = 4;
    ctx.strokeRect(pad * 1.4, pad * 1.4, w - pad * 2.8, h * 0.3);
    ctx.font = `700 ${Math.round(minDim * 0.11)}px "JetBrains Mono", monospace`;
    ctx.textAlign = "left";
    ctx.textBaseline = "middle";
    ctx.fillText(`SET: ${skin.setCode.toUpperCase()}`, pad * 2.2, h * 0.16);
    ctx.font = `700 ${Math.round(minDim * 0.068)}px "JetBrains Mono", monospace`;
    ctx.fillText(cleanTitle, pad * 2.2, h * 0.27, w * 0.62);

    ctx.fillStyle = "#f2deb0";
    ctx.font = `700 ${Math.round(minDim * 0.056)}px Inter, system-ui, sans-serif`;
    ctx.textAlign = "center";
    ctx.fillText("FACTORY SEALED MASTER CASE · DO NOT CUT", w / 2, tapeY + tapeH / 2);

    ctx.fillStyle = "rgba(18, 12, 8, 0.84)";
    ctx.font = `700 ${Math.round(minDim * 0.052)}px "JetBrains Mono", monospace`;
    ctx.textAlign = "left";
    ctx.fillText(contentsLine, pad * 2.2, h * 0.76, w * 0.56);

    // Stenciled shipping barcode on lower-right
    const bx = Math.round(w * 0.68);
    const by = Math.round(h * 0.68);
    const bw = Math.round(w * 0.22);
    const bh = Math.round(h * 0.18);
    ctx.fillStyle = "#ebe3d2";
    ctx.fillRect(bx, by, bw, bh);
    ctx.fillStyle = "#161412";
    for (let i = 0; i < 24; i++) {
      const barW = i % 3 === 0 ? 4 : i % 2 === 0 ? 2 : 3;
      ctx.fillRect(bx + 10 + i * Math.floor((bw - 20) / 24), by + 10, barW, bh - 20);
    }

    if (symbolImg && symbolImg.naturalWidth > 0) {
      stampGoldSymbol(
        ctx,
        eCtx,
        fCtx,
        symbolImg,
        w * 0.84,
        h * 0.21,
        Math.round(minDim * 0.2),
        skin.accentColor,
      );
    }
  } else if (variant === "secret_lair_outer") {
    // Luxury Secret Lair envelope: obsidian velvet surround + framed luminous art cameo
    const cameoW = Math.round(w * 0.78);
    const cameoH = Math.round(h * 0.46);
    const cameoX = Math.round((w - cameoW) / 2);
    const cameoY = Math.round(h * 0.11);

    if (artImg && artImg.naturalWidth > 0) {
      drawCoverImage(ctx, artImg, cameoX, cameoY, cameoW, cameoH, 1.06);
      const cameoGrad = ctx.createLinearGradient(0, cameoY, 0, cameoY + cameoH);
      cameoGrad.addColorStop(0, "rgba(10, 12, 18, 0.18)");
      cameoGrad.addColorStop(1, "rgba(10, 12, 18, 0.58)");
      ctx.fillStyle = cameoGrad;
      ctx.fillRect(cameoX, cameoY, cameoW, cameoH);
    }

    // Gilded metallic bezel around the cameo art window
    ctx.strokeStyle = hexToCss(skin.accentColor);
    ctx.lineWidth = Math.max(3, Math.round(minDim * 0.008));
    ctx.strokeRect(cameoX, cameoY, cameoW, cameoH);
    eCtx.strokeStyle = "#ffffff";
    eCtx.lineWidth = Math.max(4, Math.round(minDim * 0.01));
    eCtx.strokeRect(cameoX, cameoY, cameoW, cameoH);
    fCtx.strokeStyle = "rgb(250, 28, 250)";
    fCtx.lineWidth = Math.max(5, Math.round(minDim * 0.012));
    fCtx.strokeRect(cameoX, cameoY, cameoW, cameoH);

    // Embossed gold set emblem overlapping bottom center of cameo
    if (symbolImg && symbolImg.naturalWidth > 0) {
      stampGoldSymbol(
        ctx,
        eCtx,
        fCtx,
        symbolImg,
        w / 2,
        cameoY + cameoH,
        Math.round(minDim * 0.17),
        skin.accentColor,
      );
    }

    // Crisp foil title below cameo
    const titleY = Math.round(h * 0.77);
    const titleFont = `700 ${Math.round(minDim * 0.11)}px Georgia, "Times New Roman", serif`;
    ctx.font = titleFont;
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    const tg = ctx.createLinearGradient(0, titleY - minDim * 0.06, 0, titleY + minDim * 0.06);
    tg.addColorStop(0, "#fffdf5");
    tg.addColorStop(0.5, "#f7dc94");
    tg.addColorStop(1, hexToCss(skin.accentColor));
    ctx.fillStyle = tg;
    ctx.fillText(cleanTitle, w / 2, titleY, w * 0.84);
    eCtx.font = titleFont;
    eCtx.textAlign = "center";
    eCtx.textBaseline = "middle";
    eCtx.fillStyle = "#ffffff";
    eCtx.fillText(cleanTitle, w / 2, titleY, w * 0.84);
    fCtx.font = titleFont;
    fCtx.textAlign = "center";
    fCtx.textBaseline = "middle";
    fCtx.fillStyle = "rgb(245, 30, 250)";
    fCtx.fillText(cleanTitle, w / 2, titleY, w * 0.84);

    ctx.font = `700 ${Math.round(minDim * 0.044)}px Inter, system-ui, sans-serif`;
    ctx.fillStyle = "#e8eefb";
    ctx.fillText("SECRET LAIR DROP SERIES", w / 2, Math.round(h * 0.875), w * 0.84);
  } else if (variant === "secret_lair_folio") {
    // Sliding inner collector folio: vivid full-bleed holographic Scryfall artwork!
    const chosenArt = secArtImg && secArtImg.naturalWidth > 0 ? secArtImg : artImg;
    if (chosenArt && chosenArt.naturalWidth > 0) {
      drawCoverImage(ctx, chosenArt, 0, 0, w, h, 1.06);
    }
    const botVig = ctx.createLinearGradient(0, h * 0.55, 0, h);
    botVig.addColorStop(0, "rgba(7, 10, 18, 0)");
    botVig.addColorStop(1, "rgba(7, 10, 18, 0.88)");
    ctx.fillStyle = botVig;
    ctx.fillRect(0, h * 0.55, w, h * 0.45);

    if (symbolImg && symbolImg.naturalWidth > 0) {
      stampGoldSymbol(
        ctx,
        eCtx,
        fCtx,
        symbolImg,
        w * 0.82,
        h * 0.24,
        Math.round(minDim * 0.19),
        skin.accentColor,
      );
    }
    ctx.font = `700 ${Math.round(minDim * 0.075)}px Georgia, serif`;
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillStyle = "#fce7ab";
    ctx.fillText("LIMITED EDITION FOIL DROP", w / 2, Math.round(h * 0.84), w * 0.82);
  } else if (variant === "wrap_side") {
    // Crisp side/spine wrap with subtle atmospheric art + embossed set emblem & code
    if (artImg && artImg.naturalWidth > 0) {
      ctx.save();
      ctx.globalAlpha = 0.44;
      drawCoverImage(ctx, artImg, 0, 0, w, h, 1.08);
      ctx.restore();
    }
    const sideVig = ctx.createLinearGradient(0, 0, 0, h);
    sideVig.addColorStop(0, "rgba(8, 11, 20, 0.6)");
    sideVig.addColorStop(0.5, "rgba(8, 11, 20, 0.28)");
    sideVig.addColorStop(1, "rgba(8, 11, 20, 0.72)");
    ctx.fillStyle = sideVig;
    ctx.fillRect(0, 0, w, h);

    if (symbolImg && symbolImg.naturalWidth > 0) {
      stampGoldSymbol(
        ctx,
        eCtx,
        fCtx,
        symbolImg,
        w / 2,
        h * 0.42,
        Math.round(minDim * 0.28),
        skin.accentColor,
      );
    }
    ctx.font = `700 ${Math.round(minDim * 0.12)}px Georgia, serif`;
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillStyle = "#f7dc94";
    ctx.fillText(skin.setCode.toUpperCase(), w / 2, Math.round(h * 0.74), w * 0.8);
  } else {
    // Full-bleed Scryfall key artwork (hero_face, window_footer, inner_marquee)
    if (artImg && artImg.naturalWidth > 0) {
      ctx.save();
      ctx.globalAlpha = variant === "inner_marquee" ? 0.96 : 0.94;
      drawCoverImage(ctx, artImg, 0, 0, w, h, 1.06);
      ctx.restore();
    }

    // Top & bottom atmospheric vignettes
    const topVig = ctx.createLinearGradient(0, 0, 0, h * 0.34);
    topVig.addColorStop(0, "rgba(7, 10, 18, 0.78)");
    topVig.addColorStop(1, "rgba(7, 10, 18, 0)");
    ctx.fillStyle = topVig;
    ctx.fillRect(0, 0, w, h * 0.34);

    const botStart = variant === "window_footer" ? h * 0.72 : h * 0.48;
    const botVig = ctx.createLinearGradient(0, botStart, 0, h);
    botVig.addColorStop(0, "rgba(7, 10, 18, 0)");
    botVig.addColorStop(0.45, "rgba(7, 10, 18, 0.82)");
    botVig.addColorStop(1, "rgba(5, 7, 13, 0.97)");
    ctx.fillStyle = botVig;
    ctx.fillRect(0, botStart, w, h - botStart);

    if (variant === "window_footer") {
      // Dedicated lower footer band strictly beneath the clear acetate card windows
      const titleY = Math.round(h * 0.865);
      const titleFont = `700 ${Math.round(minDim * 0.088)}px Georgia, "Times New Roman", serif`;
      ctx.font = titleFont;
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      const tg = ctx.createLinearGradient(0, titleY - minDim * 0.04, 0, titleY + minDim * 0.04);
      tg.addColorStop(0, "#fffdf5");
      tg.addColorStop(0.5, "#f7dc94");
      tg.addColorStop(1, hexToCss(skin.accentColor));
      ctx.save();
      ctx.shadowColor = "rgba(0, 0, 0, 0.95)";
      ctx.shadowBlur = Math.round(minDim * 0.025);
      ctx.fillStyle = tg;
      ctx.fillText(cleanTitle, w / 2, titleY, w * 0.84);
      ctx.restore();

      eCtx.font = titleFont;
      eCtx.textAlign = "center";
      eCtx.textBaseline = "middle";
      eCtx.fillStyle = "#ffffff";
      eCtx.fillText(cleanTitle, w / 2, titleY, w * 0.84);

      fCtx.font = titleFont;
      fCtx.textAlign = "center";
      fCtx.textBaseline = "middle";
      fCtx.fillStyle = "rgb(240, 32, 245)";
      fCtx.fillText(cleanTitle, w / 2, titleY, w * 0.84);

      ctx.font = `700 ${Math.round(minDim * 0.036)}px Inter, system-ui, sans-serif`;
      ctx.fillStyle = "#dce6f8";
      ctx.fillText(retailBadge, w / 2, Math.round(h * 0.945), w * 0.84);
    } else {
      // Hero face & opened inner display marquee
      if (symbolImg && symbolImg.naturalWidth > 0) {
        stampGoldSymbol(
          ctx,
          eCtx,
          fCtx,
          symbolImg,
          w / 2,
          variant === "inner_marquee" ? h * 0.28 : h * 0.2,
          Math.round(minDim * (variant === "inner_marquee" ? 0.24 : 0.22)),
          skin.accentColor,
        );
      }

      const titleY = Math.round(h * (variant === "inner_marquee" ? 0.68 : 0.72));
      const titleFont = `700 ${Math.round(minDim * 0.135)}px Georgia, "Times New Roman", serif`;
      ctx.font = titleFont;
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";

      const titleGrad = ctx.createLinearGradient(
        0,
        titleY - minDim * 0.07,
        0,
        titleY + minDim * 0.07,
      );
      titleGrad.addColorStop(0, "#fffdf5");
      titleGrad.addColorStop(0.48, "#f7dc94");
      titleGrad.addColorStop(1, hexToCss(skin.accentColor));

      ctx.save();
      ctx.shadowColor = "rgba(0, 0, 0, 0.94)";
      ctx.shadowBlur = Math.round(minDim * 0.03);
      ctx.fillStyle = titleGrad;
      ctx.fillText(cleanTitle, w / 2, titleY, w * 0.86);
      ctx.restore();

      eCtx.font = titleFont;
      eCtx.textAlign = "center";
      eCtx.textBaseline = "middle";
      eCtx.fillStyle = "#ffffff";
      eCtx.fillText(cleanTitle, w / 2, titleY, w * 0.86);

      fCtx.font = titleFont;
      fCtx.textAlign = "center";
      fCtx.textBaseline = "middle";
      fCtx.fillStyle = "rgb(240, 34, 245)";
      fCtx.fillText(cleanTitle, w / 2, titleY, w * 0.86);

      ctx.font = `700 ${Math.round(minDim * 0.056)}px Inter, system-ui, sans-serif`;
      ctx.fillStyle = "#e8effb";
      ctx.fillText(retailBadge, w / 2, Math.round(h * 0.835), w * 0.84);

      ctx.font = `500 ${Math.round(minDim * 0.036)}px Inter, system-ui, sans-serif`;
      ctx.fillStyle = "rgba(215, 228, 248, 0.84)";
      ctx.fillText(contentsLine, w / 2, Math.round(h * 0.91), w * 0.86);
    }
  }

  // Embossed perimeter gold hairline border on every packaging face
  ctx.strokeStyle = hexToCss(skin.accentColor);
  ctx.globalAlpha = 0.78;
  ctx.lineWidth = Math.max(2, Math.round(minDim * 0.006));
  ctx.strokeRect(pad, pad, w - pad * 2, h - pad * 2);
  ctx.globalAlpha = 1;

  eCtx.strokeStyle = "#b8b8b8";
  eCtx.lineWidth = Math.max(3, Math.round(minDim * 0.008));
  eCtx.strokeRect(pad, pad, w - pad * 2, h - pad * 2);

  fCtx.strokeStyle = "rgb(235, 38, 245)";
  fCtx.lineWidth = Math.max(4, Math.round(minDim * 0.01));
  fCtx.strokeRect(pad, pad, w - pad * 2, h - pad * 2);

  const normalCanvas = buildNormalFromEmbossCanvas(embossCanvas, 0.12, 1.35);

  const color = new THREE.CanvasTexture(colorCanvas);
  color.colorSpace = THREE.SRGBColorSpace;
  color.anisotropy = 8;
  color.needsUpdate = true;

  const normal = new THREE.CanvasTexture(normalCanvas);
  normal.anisotropy = 8;
  normal.needsUpdate = true;

  const finish = new THREE.CanvasTexture(finishCanvas);
  finish.anisotropy = 8;
  finish.needsUpdate = true;

  return {
    color,
    normal,
    finish,
    dispose() {
      color.dispose();
      normal.dispose();
      finish.dispose();
    },
  };
}

/**
 * Render an authentic full-bleed Scryfall Magic card face texture (for Commander Precon
 * windows, Starter Kit windows, and the foil date-stamped Prerelease promo card!).
 */
export async function createPrintedCardTexture(
  skin: SealedProductSkin,
  options: {
    useSecondaryArt?: boolean;
    dateStamped?: boolean;
    releaseYear?: number | string;
    label?: string;
    typeLine?: string;
    rulesLines?: readonly string[];
    ptText?: string | null;
  } = {},
): Promise<THREE.CanvasTexture | null> {
  if (typeof document === "undefined") return null;

  const w = 360;
  const h = 504;
  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext("2d")!;

  const artUrl = options.useSecondaryArt
    ? (skin.secondaryArtUrl ?? skin.artUrl)
    : skin.artUrl;
  const [artImg, symbolImg] = await Promise.all([
    loadCorsImage(artUrl),
    loadCorsImage(skin.symbolUrl),
  ]);

  // Authentic black Magic card border
  ctx.fillStyle = "#0a0b0f";
  ctx.fillRect(0, 0, w, h);

  // Inner metallic mythic frame
  const pad = 16;
  const frameGrad = ctx.createLinearGradient(pad, pad, w - pad, h - pad);
  frameGrad.addColorStop(0, mixHexCss(skin.accentColor, 1.18));
  frameGrad.addColorStop(0.5, hexToCss(skin.primaryColor));
  frameGrad.addColorStop(1, mixHexCss(skin.accentColor, 0.85));
  ctx.fillStyle = frameGrad;
  ctx.fillRect(pad, pad, w - pad * 2, h - pad * 2);

  // Artwork window
  const ax = 26;
  const ay = 64;
  const aw = w - 52;
  const ah = 238;
  if (artImg && artImg.naturalWidth > 0) {
    drawCoverImage(ctx, artImg, ax, ay, aw, ah, 1.03);
  } else {
    ctx.fillStyle = hexToCss(skin.primaryColor);
    ctx.fillRect(ax, ay, aw, ah);
  }
  ctx.strokeStyle = "rgba(255, 240, 190, 0.85)";
  ctx.lineWidth = 2;
  ctx.strokeRect(ax, ay, aw, ah);

  // Title bar, type bar, and oracle text box
  ctx.fillStyle = "rgba(18, 22, 32, 0.92)";
  ctx.fillRect(24, 24, w - 48, 32);
  ctx.fillRect(24, 308, w - 48, 28);
  ctx.fillStyle = "rgba(22, 26, 36, 0.88)";
  ctx.fillRect(24, 342, w - 48, 126);

  // Mana pips on top right
  const pipColors = ["#f3e5ab", "#7ec8ff", "#ff8d6e"];
  for (let i = 0; i < 3; i++) {
    ctx.fillStyle = pipColors[i]!;
    ctx.beginPath();
    ctx.arc(w - 42 - i * 20, 40, 7, 0, Math.PI * 2);
    ctx.fill();
  }

  ctx.fillStyle = "#f7f1e3";
  ctx.font = "700 16px Georgia, serif";
  ctx.textAlign = "left";
  ctx.textBaseline = "middle";
  ctx.fillText(options.label ?? `${skin.title} Showcase`, 34, 40, w - 122);

  ctx.fillStyle = "rgba(228, 234, 245, 0.9)";
  ctx.font = "600 12.5px Inter, system-ui, sans-serif";
  ctx.fillText(options.typeLine ?? `${skin.title} Featured Card`, 34, 322, w - 96);

  if (symbolImg && symbolImg.naturalWidth > 0) {
    ctx.drawImage(symbolImg, w - 54, 311, 20, 20);
  }

  // Subtle crisp oracle rules lines
  ctx.fillStyle = "rgba(218, 224, 236, 0.72)";
  ctx.font = "400 12px Georgia, serif";
  const rulesLines =
    options.rulesLines && options.rulesLines.length > 0
      ? options.rulesLines.slice(0, 3)
      : [`Official ${skin.setCode.toUpperCase()} release`, skin.title];
  rulesLines.forEach((line, idx) => {
    ctx.fillText(line, 34, 366 + idx * 22, w - 68);
  });

  // Power/Toughness badge (only drawn when provided)
  if (options.ptText) {
    ctx.fillStyle = "rgba(18, 22, 32, 0.96)";
    ctx.fillRect(w - 86, 444, 58, 26);
    ctx.strokeStyle = hexToCss(skin.accentColor);
    ctx.lineWidth = 1.5;
    ctx.strokeRect(w - 86, 444, 58, 26);
    ctx.fillStyle = "#f7f1e3";
    ctx.font = "700 14px Georgia, serif";
    ctx.textAlign = "center";
    ctx.fillText(options.ptText, w - 57, 457);
  }

  // Authentic gold foil Prerelease date stamp in lower-right of art box
  if (options.dateStamped) {
    const stampYear = String(options.releaseYear ?? new Date().getUTCFullYear());
    ctx.fillStyle = "#ffe680";
    ctx.font = "700 16px Georgia, serif";
    ctx.textAlign = "right";
    ctx.fillText(stampYear, ax + aw - 10, ay + ah - 14);
  }

  // Holofoil oval stamp at bottom center
  ctx.fillStyle = "#f6d884";
  ctx.beginPath();
  ctx.ellipse(w / 2, h - 22, 16, 8, 0, 0, Math.PI * 2);
  ctx.fill();

  const tex = new THREE.CanvasTexture(canvas);
  tex.colorSpace = THREE.SRGBColorSpace;
  tex.anisotropy = 8;
  tex.needsUpdate = true;
  return tex;
}
