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
  resolveCollectorIcon,
  type CardFaceFrameInput,
  type CardFaceRenderData,
  type CardFrameRenderInput,
} from "./card-frame-svg";
import { extractManaSymbolTokens, preloadManaSymbols } from "./mana-symbols";
import {
  composeResolvedCardFrameCanvas,
  composeResolvedCardFrameUrl,
  loadEmbeddedFontCss,
  loadEmbeddedFontRules,
  selectEmbeddedFontCss,
  type EmbeddedFontRule,
} from "./card-frame-compositor";
import { resolveCardFrameSpec } from "./card-frame-resolver";

const FRAME_LAYER_SENTINEL = "__SPELLWAKE_FRAME_LAYER__";
const FRAME_LAYER_MARKER = `<image href="${FRAME_LAYER_SENTINEL}" x="0" y="0" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" preserveAspectRatio="none"/>`;
const MAX_UNDERLAY_CANVAS_CACHE = 12;
const underlayCanvasCache = new Map<string, HTMLCanvasElement>();

function hashStringFast(text: string): string {
  let h1 = 0x811c9dc5;
  let h2 = 0x9e3779b9;
  for (let i = 0; i < text.length; i += 1) {
    const ch = text.charCodeAt(i);
    h1 = Math.imul(h1 ^ ch, 0x01000193);
    h2 = Math.imul(h2 ^ (ch + i), 0x85ebca6b);
  }
  return `${text.length}:${(h1 >>> 0).toString(36)}:${(h2 >>> 0).toString(36)}`;
}

async function rasterizeSvgToImage(svgMarkup: string): Promise<HTMLImageElement> {
  const blob = new Blob([svgMarkup], { type: "image/svg+xml;charset=utf-8" });
  const objectUrl = URL.createObjectURL(blob);
  try {
    return await loadImage(objectUrl);
  } finally {
    URL.revokeObjectURL(objectUrl);
  }
}

async function getCachedUnderlayCanvas(
  underlaySvg: string,
  width: number,
  height: number,
): Promise<HTMLCanvasElement> {
  const key = `${width}x${height}:${hashStringFast(underlaySvg)}`;
  const cached = underlayCanvasCache.get(key);
  if (cached) {
    underlayCanvasCache.delete(key);
    underlayCanvasCache.set(key, cached);
    return cached;
  }
  const img = await rasterizeSvgToImage(underlaySvg);
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext("2d");
  if (!ctx) {
    throw new Error("2D canvas context unavailable for card underlay");
  }
  ctx.clearRect(0, 0, width, height);
  ctx.drawImage(img, 0, 0, width, height);
  underlayCanvasCache.set(key, canvas);
  if (underlayCanvasCache.size > MAX_UNDERLAY_CANVAS_CACHE) {
    const oldestKey = underlayCanvasCache.keys().next().value;
    if (oldestKey) underlayCanvasCache.delete(oldestKey);
  }
  return canvas;
}

/**
 * Splits a composited card SVG into a font-free art/backing underlay SVG and a
 * frame/art-free text/symbol overlay SVG so `renderCardFrameToCanvas` can draw
 * the cached 1062x1482 raster frame canvas directly with zero PNG encode/decode.
 */
function splitCompositedSvgLayers(
  svgMarkup: string,
  explicitFontCss: string | null | undefined,
  fontRules: readonly EmbeddedFontRule[] | null,
): { underlaySvg: string; overlaySvg: string } | null {
  const markerIdx = svgMarkup.indexOf(FRAME_LAYER_MARKER);
  if (markerIdx < 0) return null;
  const defsStartTag = "<defs>";
  const defsEndTag = "</defs>";
  const defsStartIdx = svgMarkup.indexOf(defsStartTag);
  const defsEndIdx = svgMarkup.indexOf(defsEndTag);
  if (
    defsStartIdx < 0 ||
    defsEndIdx < 0 ||
    defsEndIdx > markerIdx ||
    defsStartIdx > defsEndIdx
  ) {
    return null;
  }

  const openAndDefs = svgMarkup.slice(0, defsEndIdx + defsEndTag.length);
  const defsInner = svgMarkup.slice(defsStartIdx + defsStartTag.length, defsEndIdx);
  const underlayBody = svgMarkup.slice(defsEndIdx + defsEndTag.length, markerIdx);
  const overlayBody = svgMarkup.slice(markerIdx + FRAME_LAYER_MARKER.length);

  const svgOpenEnd = openAndDefs.indexOf(">");
  if (svgOpenEnd < 0) return null;
  const svgOpenTag = openAndDefs.slice(0, svgOpenEnd + 1);

  const subsetCss =
    explicitFontCss !== undefined
      ? explicitFontCss
      : selectEmbeddedFontCss(fontRules, overlayBody);
  const overlayDefs =
    defsInner.trim().length > 0 || subsetCss
      ? `<defs>${subsetCss ? `<style>${subsetCss}</style>` : ""}${defsInner}</defs>`
      : "";

  const underlaySvg = `${openAndDefs}${underlayBody}</svg>`;
  const overlaySvg = `${svgOpenTag}${overlayDefs}${overlayBody}`;
  return { underlaySvg, overlaySvg };
}

export interface CardCanvasRenderOptions {
  width?: number;
  height?: number;
  /** Optional base URL override for canonical raster frame masters (default: `"/card-frames"`). */
  frameAssetBaseUrl?: string;
  /** Optional base URL override for bundled webfonts embedded into SVG exports (default: `"/fonts"`). */
  fontBaseUrl?: string;
  /**
   * When true, abort rendering with an error if a supplied `face.artUrl` fails
   * to inline (prevents replacing an already-loaded Scryfall scan with an
   * empty placeholder box on transient network failure).
   */
  requireInlinedArt?: boolean;
}

const MAX_INLINED_STATIC_ASSET_CACHE = 128;
const INLINED_STATIC_ASSET_CACHE = new Map<string, Promise<string | null>>();

export function inlineStaticAssetUrl(url: string | null | undefined): Promise<string | null> {
  if (!url) return Promise.resolve(null);
  if (url.startsWith("data:")) return Promise.resolve(url);
  const cached = INLINED_STATIC_ASSET_CACHE.get(url);
  if (cached) {
    // Refresh LRU recency.
    INLINED_STATIC_ASSET_CACHE.delete(url);
    INLINED_STATIC_ASSET_CACHE.set(url, cached);
    return cached;
  }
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
  })().then((result) => {
    // Never cache transient fetch failures permanently across the session.
    if (result === null && INLINED_STATIC_ASSET_CACHE.get(url) === task) {
      INLINED_STATIC_ASSET_CACHE.delete(url);
    }
    return result;
  });
  INLINED_STATIC_ASSET_CACHE.set(url, task);
  while (INLINED_STATIC_ASSET_CACHE.size > MAX_INLINED_STATIC_ASSET_CACHE) {
    const oldestKey = INLINED_STATIC_ASSET_CACHE.keys().next().value;
    if (oldestKey === undefined) break;
    INLINED_STATIC_ASSET_CACHE.delete(oldestKey);
  }
  return task;
}

async function inlineArtUrl(url: string | null | undefined): Promise<string | null> {
  if (!url) return null;
  if (url.startsWith("data:")) return url;
  if (url.startsWith("blob:")) {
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
  // SVG-in-<img> rasterization blocks external http(s)/relative <image href="...">
  // requests. Inline remote/static artwork URLs (e.g. Scryfall art_crop) as cached data URLs.
  return inlineStaticAssetUrl(url);
}

/** Portrait uploads may already include the bleed, unlike landscape art crops. */
async function inlinePrimaryArt(input: CardFaceFrameInput) {
  const artUrl = await inlineArtUrl(input.face.artUrl);
  const style = input.frameStyle;
  if (artUrl?.startsWith("data:") && input.face.artAspectRatio == null &&
      (style === "borderless" || style === "extended" || style === "full_art" || input.layout === "token")) {
    const art = await loadImage(artUrl);
    return { ...input.face, artUrl, artAspectRatio: art.naturalWidth / art.naturalHeight };
  }
  return { ...input.face, artUrl };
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

function collectFaceManaTokens(face: CardFaceRenderData, tokens: Set<string>): void {
  for (const field of [
    face.manaCost,
    face.oracleText,
    face.prototypeManaCost,
    face.reverseFaceHint?.manaHint,
  ]) {
    for (const tok of extractManaSymbolTokens(field)) {
      tokens.add(tok);
    }
  }
}

/** Preloads every Scryfall symbol SVG referenced by a card render input into the runtime cache. */
export async function preloadManaSymbolsForCardInput(
  input: CardFrameRenderInput,
): Promise<boolean> {
  const tokens = new Set<string>();
  if (input.kind === "stack_trigger") {
    for (const tok of extractManaSymbolTokens(input.effect)) {
      tokens.add(tok);
    }
  } else {
    collectFaceManaTokens(input.face, tokens);
    if (input.secondaryFace) {
      collectFaceManaTokens(input.secondaryFace, tokens);
    }
    if (input.frameStyle === "full_art" && /\bbasic\b/i.test(input.face.typeLine) && /\bland\b/i.test(input.face.typeLine)) {
      const typeLower = input.face.typeLine.toLowerCase();
      tokens.add(
        typeLower.includes("plains")
          ? "{W}"
          : typeLower.includes("island")
            ? "{U}"
            : typeLower.includes("swamp")
              ? "{B}"
              : typeLower.includes("mountain")
                ? "{R}"
                : typeLower.includes("forest")
                  ? "{G}"
                  : "{C}",
      );
    }
  }
  return preloadManaSymbols(tokens);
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
      preloadManaSymbolsForCardInput(input),
    ]);
    return { ...input, artUrl, embeddedFontCss };
  }
  const [faceArt, secondaryArt, composited, embeddedFontCss, copyrightIconUrl, setSymbolUrl] = await Promise.all([
    inlinePrimaryArt(input),
    input.secondaryFace ? inlineArtUrl(input.secondaryFace.artUrl) : Promise.resolve(null),
    resolveCompositedLayer(input, frameAssetBaseUrl),
    input.embeddedFontCss !== undefined
      ? Promise.resolve(input.embeddedFontCss)
      : loadEmbeddedFontCss(fontBaseUrl),
    inlineStaticAssetUrl(resolveCollectorIcon(input.collector)),
    input.setSymbolUrl ? inlineStaticAssetUrl(input.setSymbolUrl) : Promise.resolve(null),
    preloadManaSymbolsForCardInput(input),
  ]);
  return {
    ...input,
    compositedFrameUrl: composited.compositedFrameUrl,
    compositedFrameGeometry: composited.compositedFrameGeometry,
    embeddedFontCss,
    // Never pass an un-inlined external http(s) URL into SVG-in-<img>; if inlining
    // failed, pass null so renderRarityEmblem falls back to its built-in vector gem.
    setSymbolUrl: setSymbolUrl ?? null,
    collector: { ...input.collector, copyrightIconUrl },
    face: faceArt,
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

  // Fast direct-canvas composite path for raster-framed cards: draws the cached
  // 1062x1482 frame canvas directly onto the 2D output canvas and caches the
  // art underlay across text edits, completely skipping synchronous PNG
  // data-URL encoding and multi-megabyte SVG decoding.
  if (input.kind !== "stack_trigger" && input.compositedFrameUrl === undefined) {
    const spec = resolveCardFrameSpec(input);
    const [faceArt, secondaryArt, frameCanvas, fontRules, copyrightIconUrl, setSymbolUrl] =
      await Promise.all([
        inlinePrimaryArt(input),
        input.secondaryFace
          ? inlineArtUrl(input.secondaryFace.artUrl)
          : Promise.resolve(null),
        composeResolvedCardFrameCanvas(
          spec,
          options.frameAssetBaseUrl
            ? { baseUrl: options.frameAssetBaseUrl }
            : undefined,
        ),
        input.embeddedFontCss !== undefined
          ? Promise.resolve(null)
          : loadEmbeddedFontRules(options.fontBaseUrl),
        inlineStaticAssetUrl(resolveCollectorIcon(input.collector)),
        input.setSymbolUrl ? inlineStaticAssetUrl(input.setSymbolUrl) : Promise.resolve(null),
        preloadManaSymbolsForCardInput(input),
      ]);

    if (options.requireInlinedArt && input.face.artUrl && !faceArt.artUrl) {
      throw new Error("Required card artwork failed to inline");
    }

    if (frameCanvas) {
      const sentinelInput: CardFaceFrameInput = {
        ...input,
        compositedFrameUrl: FRAME_LAYER_SENTINEL,
        compositedFrameGeometry: spec.geometry,
        embeddedFontCss: null,
        setSymbolUrl: setSymbolUrl ?? null,
        collector: { ...input.collector, copyrightIconUrl },
        face: faceArt,
        ...(input.secondaryFace
          ? { secondaryFace: { ...input.secondaryFace, artUrl: secondaryArt } }
          : {}),
      };
      const fullSvg = renderCardFrameSvg(sentinelInput);
      const layers = splitCompositedSvgLayers(
        fullSvg,
        input.embeddedFontCss,
        fontRules,
      );
      if (layers) {
        const [underlayCanvas, overlayImg] = await Promise.all([
          getCachedUnderlayCanvas(layers.underlaySvg, width, height),
          rasterizeSvgToImage(layers.overlaySvg),
        ]);
        const canvas = document.createElement("canvas");
        canvas.width = width;
        canvas.height = height;
        const ctx = canvas.getContext("2d");
        if (!ctx) {
          throw new Error("2D canvas context unavailable for card frame export");
        }
        ctx.clearRect(0, 0, width, height);
        ctx.drawImage(underlayCanvas, 0, 0, width, height);
        ctx.drawImage(frameCanvas, 0, 0, width, height);
        ctx.drawImage(overlayImg, 0, 0, width, height);
        return canvas;
      }
    }
  }

  // Browsers block external <image href="blob:..."> fetches and host @font-face rules inside SVG-in-<img>.
  const resolvedInput = await resolveInlineArtInput(
    input,
    options.frameAssetBaseUrl,
    options.fontBaseUrl,
  );
  if (
    options.requireInlinedArt &&
    input.kind !== "stack_trigger" &&
    resolvedInput.kind !== "stack_trigger" &&
    input.face.artUrl &&
    !resolvedInput.face.artUrl
  ) {
    throw new Error("Required card artwork failed to inline");
  }
  const svgMarkup = renderCardFrameSvg(resolvedInput);
  const img = await rasterizeSvgToImage(svgMarkup);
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
