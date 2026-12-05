/**
 * Browser Canvas rasterizer for the unified 1062x1482 300-DPI SVG card frame renderer.
 *
 * Used for:
 * - 300-DPI PNG card export (1062x1482) with lossless embedded iTXt metadata
 * - 3D table Three.js CanvasTexture generation for in-match custom cards
 * - 3D DeckBox face card canvas textures
 */

import {
  CARD_HEIGHT,
  CARD_WIDTH,
  renderCardFrameSvg,
  resolveFramePalette,
  type CardFaceFrameInput,
  type CardFrameRenderInput,
} from "./card-frame-svg";

export interface CardCanvasRenderOptions {
  width?: number;
  height?: number;
}

const FRAME_TEXTURE_KEYS = new Set([
  "W",
  "U",
  "B",
  "R",
  "G",
  "gold",
  "artifact",
  "colorless",
  "land",
  "nyx",
]);

const rawPlateImageCache = new Map<string, Promise<HTMLImageElement | null>>();
const compositedTextureUrlCache = new Map<string, Promise<string | null>>();

function loadPlateImage(key: string): Promise<HTMLImageElement | null> {
  if (!FRAME_TEXTURE_KEYS.has(key)) return Promise.resolve(null);
  const existing = rawPlateImageCache.get(key);
  if (existing) return existing;
  const task = loadImage(`/materials/frames/frame-${key}.jpg`).catch(() => null);
  rawPlateImageCache.set(key, task);
  return task;
}

function drawCover(
  ctx: CanvasRenderingContext2D,
  img: HTMLImageElement,
  w: number,
  h: number,
): void {
  const scale = Math.max(w / Math.max(1, img.naturalWidth), h / Math.max(1, img.naturalHeight));
  const dw = img.naturalWidth * scale;
  const dh = img.naturalHeight * scale;
  ctx.drawImage(img, (w - dw) / 2, (h - dh) / 2, dw, dh);
}

/**
 * Loads and composites modular material texture plates (mono, 2-color guild blend,
 * Nyx enchantment starfield, or showcase obsidian-nyx) into a cached JPEG data URL
 * so SVG-in-<img> and Canvas exports have zero external fetch latency or CORS issues.
 */
function resolveCompositedFrameTexture(
  cacheKey: string,
  leftKey: string,
  rightKey: string | null,
  withNyx: boolean,
  isShowcase: boolean,
): Promise<string | null> {
  const existing = compositedTextureUrlCache.get(cacheKey);
  if (existing) return existing;

  const task = (async (): Promise<string | null> => {
    const [leftImg, rightImg, nyxImg] = await Promise.all([
      loadPlateImage(leftKey),
      rightKey ? loadPlateImage(rightKey) : Promise.resolve(null),
      withNyx || isShowcase ? loadPlateImage("nyx") : Promise.resolve(null),
    ]);
    if (!leftImg && !nyxImg) return null;

    const w = 531;
    const h = 741;
    const canvas = document.createElement("canvas");
    canvas.width = w;
    canvas.height = h;
    const ctx = canvas.getContext("2d");
    if (!ctx) return null;

    if (isShowcase && nyxImg) {
      drawCover(ctx, nyxImg, w, h);
      if (leftImg) {
        ctx.save();
        ctx.globalAlpha = 0.24;
        drawCover(ctx, leftImg, w, h);
        ctx.restore();
      }
    } else if (leftImg) {
      drawCover(ctx, leftImg, w, h);
      if (rightImg) {
        // Smooth horizontal alpha-feathered 2-color guild blend across center seam.
        const rightCanvas = document.createElement("canvas");
        rightCanvas.width = w;
        rightCanvas.height = h;
        const rCtx = rightCanvas.getContext("2d");
        if (rCtx) {
          drawCover(rCtx, rightImg, w, h);
          rCtx.globalCompositeOperation = "destination-in";
          const maskGrad = rCtx.createLinearGradient(w * 0.42, 0, w * 0.58, 0);
          maskGrad.addColorStop(0, "rgba(0,0,0,0)");
          maskGrad.addColorStop(1, "rgba(0,0,0,1)");
          rCtx.fillStyle = maskGrad;
          rCtx.fillRect(0, 0, w, h);
          ctx.drawImage(rightCanvas, 0, 0);
        }
      }
      if (withNyx && nyxImg) {
        // Blend Nyx starry cosmos cleanly into the upper frame & enchantment crown.
        const nyxCanvas = document.createElement("canvas");
        nyxCanvas.width = w;
        nyxCanvas.height = h;
        const nCtx = nyxCanvas.getContext("2d");
        if (nCtx) {
          drawCover(nCtx, nyxImg, w, h);
          nCtx.globalCompositeOperation = "destination-in";
          const nyxGrad = nCtx.createLinearGradient(0, 0, 0, h * 0.56);
          nyxGrad.addColorStop(0, "rgba(0,0,0,0.92)");
          nyxGrad.addColorStop(0.55, "rgba(0,0,0,0.45)");
          nyxGrad.addColorStop(1, "rgba(0,0,0,0)");
          nCtx.fillStyle = nyxGrad;
          nCtx.fillRect(0, 0, w, h);
          ctx.drawImage(nyxCanvas, 0, 0);
        }
      }
    }

    return canvas.toDataURL("image/jpeg", 0.86);
  })().catch(() => null);

  compositedTextureUrlCache.set(cacheKey, task);
  return task;
}

async function resolveFrameTextures(
  input: CardFaceFrameInput,
): Promise<{ frameTextureUrl: string | null; rulesTextureUrl: string | null }> {
  const frameStyle = input.frameStyle ?? "modern";
  if (frameStyle === "borderless" || frameStyle === "full_art") {
    return { frameTextureUrl: null, rulesTextureUrl: null };
  }
  const palette = resolveFramePalette(input.face, input.frameAccent ?? "auto");
  const isTwoColor = palette.key.length === 2;
  const leftKey = isTwoColor ? palette.key[0]! : palette.key;
  const rightKey = isTwoColor ? palette.key[1]! : null;
  const withNyx = input.face.typeLine.toLowerCase().includes("enchantment");
  const isShowcase = frameStyle === "showcase";
  const cacheKey = `${leftKey}:${rightKey ?? ""}:${withNyx ? "nyx" : ""}:${isShowcase ? "sc" : ""}`;

  const [frameTextureUrl, rulesTextureUrl] = await Promise.all([
    resolveCompositedFrameTexture(cacheKey, leftKey, rightKey, withNyx, isShowcase),
    isShowcase
      ? Promise.resolve(null)
      : resolveCompositedFrameTexture("rules:W", "W", null, false, false),
  ]);
  return { frameTextureUrl, rulesTextureUrl };
}

async function inlineArtUrl(url: string | null | undefined): Promise<string | null> {
  if (!url) return null;
  if (!url.startsWith("blob:")) return url;
  const response = await fetch(url);
  if (!response.ok) return null;
  const blob = await response.blob();
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      if (typeof reader.result === "string") resolve(reader.result);
      else reject(new Error("Failed to inline blob art URL"));
    };
    reader.onerror = () => reject(new Error("Failed to read blob art URL"));
    reader.readAsDataURL(blob);
  });
}

async function resolveInlineArtInput(
  input: CardFrameRenderInput,
): Promise<CardFrameRenderInput> {
  if (input.kind === "stack_trigger") {
    const artUrl = await inlineArtUrl(input.artUrl);
    return { ...input, artUrl };
  }
  const [faceArt, secondaryArt, textures] = await Promise.all([
    inlineArtUrl(input.face.artUrl),
    input.secondaryFace ? inlineArtUrl(input.secondaryFace.artUrl) : Promise.resolve(null),
    input.frameTextureUrl !== undefined
      ? Promise.resolve({
          frameTextureUrl: input.frameTextureUrl,
          rulesTextureUrl: input.rulesTextureUrl ?? null,
        })
      : resolveFrameTextures(input),
  ]);
  return {
    ...input,
    frameTextureUrl: textures.frameTextureUrl,
    rulesTextureUrl: textures.rulesTextureUrl,
    face: { ...input.face, artUrl: faceArt },
    ...(input.secondaryFace
      ? { secondaryFace: { ...input.secondaryFace, artUrl: secondaryArt } }
      : {}),
  };
}

/** Render a card frame SVG onto an HTMLCanvasElement at the requested pixel resolution. */
export async function renderCardFrameToCanvas(
  input: CardFrameRenderInput,
  options: CardCanvasRenderOptions = {},
): Promise<HTMLCanvasElement> {
  const width =
    options.width ??
    (options.height
      ? Math.round(options.height * (CARD_WIDTH / CARD_HEIGHT))
      : CARD_WIDTH);
  const height =
    options.height ??
    (options.width
      ? Math.round(options.width * (CARD_HEIGHT / CARD_WIDTH))
      : CARD_HEIGHT);
  // Browsers block external <image href="blob:..."> fetches inside SVG-in-<img>; inline data: URIs first.
  const resolvedInput = await resolveInlineArtInput(input);
  const svgMarkup = renderCardFrameSvg(resolvedInput);

  const blob = new Blob([svgMarkup], { type: "image/svg+xml;charset=utf-8" });
  const objectUrl = URL.createObjectURL(blob);

  try {
    const img = await loadImage(objectUrl);
    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = height;
    const ctx = canvas.getContext("2d");
    if (!ctx) {
      throw new Error("2D canvas context unavailable for card frame export");
    }
    ctx.clearRect(0, 0, width, height);
    ctx.drawImage(img, 0, 0, width, height);
    return canvas;
  } finally {
    URL.revokeObjectURL(objectUrl);
  }
}

/** Render a card frame to raw PNG bytes (`Uint8Array`) at 300-DPI (`1062x1482` by default). */
export async function renderCardFrameToPngBytes(
  input: CardFrameRenderInput,
  options: CardCanvasRenderOptions = {},
): Promise<Uint8Array> {
  const canvas = await renderCardFrameToCanvas(input, options);
  const blob = await new Promise<Blob>((resolve, reject) => {
    canvas.toBlob(
      (result) => {
        if (result) resolve(result);
        else reject(new Error("Canvas PNG encoding failed"));
      },
      "image/png",
      1,
    );
  });
  const buf = await blob.arrayBuffer();
  return new Uint8Array(buf);
}

function loadImage(src: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.decoding = "async";
    img.onload = () => resolve(img);
    img.onerror = () => reject(new Error("Failed to decode card frame SVG image"));
    img.src = src;
  });
}
