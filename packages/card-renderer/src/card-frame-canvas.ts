/**
 * Browser Canvas rasterizer for Spellwake's unified 1062x1482 300-DPI card frame renderer.
 *
 * Used for:
 * - 300-DPI PNG card export (1062x1482) with lossless embedded iTXt metadata
 * - 3D table Three.js CanvasTexture generation for in-match custom cards
 * - 3D DeckBox face card canvas textures
 * - Interactive gallery WebP preview tiles
 */

import {
  CARD_HEIGHT,
  CARD_WIDTH,
  renderCardFrameSvg,
  type CardFaceFrameInput,
  type CardFrameRenderInput,
} from "./card-frame-svg";
import {
  composeResolvedCardFrameUrl,
  loadEmbeddedFontCss,
} from "./card-frame-compositor";
import { resolveCardFrameSpec } from "./card-frame-resolver";

export interface CardCanvasRenderOptions {
  width?: number;
  height?: number;
  /** Optional base URL override for canonical raster frame masters (default: `"/card-frames"`). */
  frameAssetBaseUrl?: string;
  /** Optional base URL override for bundled webfonts embedded into SVG exports (default: `"/fonts"`). */
  fontBaseUrl?: string;
}

const INLINED_STATIC_ASSET_CACHE = new Map<string, Promise<string | null>>();

function inlineStaticAssetUrl(url: string | null | undefined): Promise<string | null> {
  if (!url) return Promise.resolve(null);
  if (url.startsWith("data:")) return Promise.resolve(url);
  const cached = INLINED_STATIC_ASSET_CACHE.get(url);
  if (cached) return cached;
  const task = (async () => {
    try {
      const response = await fetch(url);
      if (!response.ok) return null;
      const blob = await response.blob();
      return await new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => {
          if (typeof reader.result === "string") resolve(reader.result);
          else reject(new Error("Failed to inline static asset URL"));
        };
        reader.onerror = () => reject(new Error("Failed to read static asset URL"));
        reader.readAsDataURL(blob);
      });
    } catch {
      return null;
    }
  })();
  INLINED_STATIC_ASSET_CACHE.set(url, task);
  return task;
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

async function resolveCompositedLayer(
  input: CardFaceFrameInput,
  frameAssetBaseUrl?: string,
): Promise<{
  compositedFrameUrl: string | null;
  compositedFrameGeometry: ReturnType<typeof resolveCardFrameSpec>["geometry"] | null;
}> {
  if (input.compositedFrameUrl !== undefined) {
    return {
      compositedFrameUrl: input.compositedFrameUrl,
      compositedFrameGeometry: input.compositedFrameGeometry ?? resolveCardFrameSpec(input).geometry,
    };
  }
  const spec = resolveCardFrameSpec(input);
  const compositedFrameUrl = await composeResolvedCardFrameUrl(
    spec,
    frameAssetBaseUrl ? { baseUrl: frameAssetBaseUrl } : undefined,
  );
  return {
    compositedFrameUrl,
    compositedFrameGeometry: compositedFrameUrl ? spec.geometry : null,
  };
}

async function resolveInlineArtInput(
  input: CardFrameRenderInput,
  frameAssetBaseUrl?: string,
  fontBaseUrl?: string,
): Promise<CardFrameRenderInput> {
  if (input.kind === "stack_trigger") {
    const [artUrl, embeddedFontCss] = await Promise.all([
      inlineArtUrl(input.artUrl),
      input.embeddedFontCss !== undefined
        ? Promise.resolve(input.embeddedFontCss)
        : loadEmbeddedFontCss(fontBaseUrl),
    ]);
    return { ...input, artUrl, embeddedFontCss };
  }
  const [faceArt, secondaryArt, composited, embeddedFontCss, copyrightIconUrl] = await Promise.all([
    inlineArtUrl(input.face.artUrl),
    input.secondaryFace ? inlineArtUrl(input.secondaryFace.artUrl) : Promise.resolve(null),
    resolveCompositedLayer(input, frameAssetBaseUrl),
    input.embeddedFontCss !== undefined
      ? Promise.resolve(input.embeddedFontCss)
      : loadEmbeddedFontCss(fontBaseUrl),
    inlineStaticAssetUrl(input.collector?.copyrightIconUrl),
  ]);
  return {
    ...input,
    compositedFrameUrl: composited.compositedFrameUrl,
    compositedFrameGeometry: composited.compositedFrameGeometry,
    embeddedFontCss,
    ...(input.collector
      ? {
          collector: {
            ...input.collector,
            copyrightIconUrl,
          },
        }
      : {}),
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
  // Browsers block external <image href="blob:..."> fetches and host @font-face rules inside SVG-in-<img>.
  const resolvedInput = await resolveInlineArtInput(
    input,
    options.frameAssetBaseUrl,
    options.fontBaseUrl,
  );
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

/**
 * Render a card frame to a fast WebP preview Blob (falling back to PNG when unsupported).
 * Much faster than lossless PNG encoding for interactive gallery tiles and live previews.
 */
export async function renderCardFrameToPreviewBlob(
  input: CardFrameRenderInput,
  options: CardCanvasRenderOptions = {},
): Promise<Blob> {
  const canvas = await renderCardFrameToCanvas(input, options);
  return new Promise<Blob>((resolve, reject) => {
    canvas.toBlob(
      (result) => {
        if (result) {
          resolve(result);
          return;
        }
        canvas.toBlob(
          (fallback) => {
            if (fallback) resolve(fallback);
            else reject(new Error("Canvas preview encoding failed"));
          },
          "image/png",
          1,
        );
      },
      "image/webp",
      0.9,
    );
  });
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
