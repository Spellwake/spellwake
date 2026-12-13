/**
 * Browser Canvas layer compositor for Spellwake's canonical MTG card frame masters.
 *
 * Loads normalized 1062x1482 WebP masters + PNG alpha blend masks on demand,
 * composites the declarative layer stack resolved by `resolveCardFrameSpec`,
 * and caches the resulting transparent-art-window frame as a PNG data URL so
 * live studio previews, 300-DPI exports, and 3D table textures share one exact look.
 */

import { CARD_HEIGHT, CARD_WIDTH, type CardFaceFrameInput } from "./card-frame-svg";
import { markCardFontsLoadedInDom } from "./card-font-metrics";
import {
  resolveCardFrameSpec,
  type CompositorLayer,
  type ResolvedCardFrameSpec,
} from "./card-frame-resolver";

export type FrameCompositorOptions = {
  /** Base URL serving the normalized card-frame masters (default: `"/card-frames"`). */
  baseUrl?: string;
};

const DEFAULT_BASE_URL = "/card-frames";
const DEFAULT_FONT_BASE_URL = "/fonts";

const MAX_COMPOSITED_CANVAS_CACHE = 24;
const MAX_COMPOSITED_URL_CACHE = 16;

export type EmbeddedFontRule = {
  family: string;
  style: "normal" | "italic";
  weight: string;
  rule: string;
};

const rawAssetImageCache = new Map<string, Promise<HTMLImageElement | null>>();
const compositedFrameCanvasCache = new Map<string, Promise<HTMLCanvasElement | null>>();
const compositedFrameCache = new Map<string, Promise<string | null>>();
const embeddedFontRulesCache = new Map<string, Promise<readonly EmbeddedFontRule[] | null>>();
const embeddedFontCssCache = new Map<string, Promise<string | null>>();

function encodeBytesBase64(bytes: Uint8Array): string {
  let binary = "";
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(binary);
}

type CardFontFaceSpec = {
  family: string;
  file: string;
  weight: string;
  style: "normal" | "italic";
  domWeight: string;
};

const CARD_FONT_SPECS: readonly CardFontFaceSpec[] = [
  {
    family: "SWCardDisplay",
    file: "cards/beleren-bold.woff2",
    weight: "400 700",
    style: "normal",
    domWeight: "700",
  },
  {
    family: "SWCardBody",
    file: "cards/mplantin.woff2",
    weight: "400",
    style: "normal",
    domWeight: "400",
  },
  {
    family: "SWCardBody",
    file: "cards/mplantin-bold.woff2",
    weight: "700",
    style: "normal",
    domWeight: "700",
  },
  {
    family: "SWCardBody",
    file: "cards/mplantin-italic.woff2",
    weight: "400 700",
    style: "italic",
    domWeight: "400",
  },
  {
    family: "SWCardCollector",
    file: "cards/gotham-medium.woff2",
    weight: "400 700",
    style: "normal",
    domWeight: "500",
  },
  {
    family: "SWCardSmallCaps",
    file: "cards/beleren-sc.woff2",
    weight: "400 700",
    style: "normal",
    domWeight: "700",
  },
  {
    family: "SWCardRetro",
    file: "cards/goudy-medieval.woff2",
    weight: "400 700",
    style: "normal",
    domWeight: "700",
  },
];

async function registerDomFontFace(
  spec: CardFontFaceSpec,
  buffer: ArrayBuffer,
): Promise<void> {
  if (typeof FontFace === "undefined" || typeof document === "undefined" || !document.fonts) {
    return;
  }
  try {
    const face = new FontFace(spec.family, buffer, {
      weight: spec.domWeight,
      style: spec.style,
    });
    const loaded = await face.load();
    document.fonts.add(loaded);
  } catch {
    // Non-fatal in headless or sandboxed contexts lacking FontFace registration.
  }
}

/**
 * Fetch and base64-encode Spellwake's 5-role card typography pack once into
 * individual `@font-face` rules (and register each face in `document.fonts`)
 * so callers can subset only the font faces actually referenced by a card SVG.
 */
export function loadEmbeddedFontRules(
  fontBaseUrl: string = DEFAULT_FONT_BASE_URL,
): Promise<readonly EmbeddedFontRule[] | null> {
  const base = fontBaseUrl.replace(/\/+$/, "");
  const existing = embeddedFontRulesCache.get(base);
  if (existing) return existing;

  const task = (async (): Promise<readonly EmbeddedFontRule[] | null> => {
    if (typeof fetch === "undefined" || typeof btoa === "undefined") return null;

    const loadedRules: EmbeddedFontRule[] = [];
    const domRegistrations: Promise<void>[] = [];

    const fetched = await Promise.all(
      CARD_FONT_SPECS.map(async (spec) => {
        try {
          const resp = await fetch(`${base}/${spec.file}`);
          if (!resp.ok) return null;
          const buf = await resp.arrayBuffer();
          return { spec, buf };
        } catch {
          return null;
        }
      }),
    );

    let loadedCardFaces = 0;
    for (const item of fetched) {
      if (!item) continue;
      loadedCardFaces += 1;
      const b64 = encodeBytesBase64(new Uint8Array(item.buf));
      const dataUrl = `data:font/woff2;base64,${b64}`;
      loadedRules.push({
        family: item.spec.family,
        style: item.spec.style,
        weight: item.spec.weight,
        rule: `@font-face{font-family:'${item.spec.family}';src:url('${dataUrl}') format('woff2');font-weight:${item.spec.weight};font-style:${item.spec.style};}`,
      });
      domRegistrations.push(registerDomFontFace(item.spec, item.buf.slice(0)));
    }

    if (loadedCardFaces > 0) {
      await Promise.all(domRegistrations);
      if (typeof document !== "undefined" && document.fonts) {
        await document.fonts.ready;
      }
      markCardFontsLoadedInDom(true);
      return loadedRules;
    }

    // Fallback when private card font pack is absent locally: load Lora ONLY as upright normal
    // (never map upright Lora to font-style: italic so browsers can synthesize obliques cleanly).
    const response = await fetch(`${base}/lora.woff2`);
    if (!response.ok) return null;
    const buf = await response.arrayBuffer();
    const b64 = encodeBytesBase64(new Uint8Array(buf));
    const dataUrl = `data:font/woff2;base64,${b64}`;
    return [
      {
        family: "Lora",
        style: "normal",
        weight: "400 700",
        rule: `@font-face{font-family:'Lora';src:url('${dataUrl}') format('woff2');font-weight:400 700;font-style:normal;}`,
      },
    ];
  })().catch(() => null);

  embeddedFontRulesCache.set(base, task);
  return task;
}

/**
 * Filter embedded `@font-face` rules to only the font families/styles actually
 * referenced in an SVG fragment so SVG-in-`<img>` rasterization avoids decoding
 * unused WOFF2 payloads on every render.
 */
export function selectEmbeddedFontCss(
  rules: readonly EmbeddedFontRule[] | null,
  svgMarkup: string,
): string | null {
  if (!rules || rules.length === 0) return null;
  const needsItalic = svgMarkup.includes("italic");
  let css = "";
  for (const entry of rules) {
    if (!svgMarkup.includes(entry.family)) continue;
    if (entry.style === "italic" && !needsItalic) continue;
    css += entry.rule;
  }
  return css.length > 0 ? css : null;
}

/**
 * Fetch and base64-encode Spellwake's 5-role card typography pack once into an
 * inline `@font-face` CSS block (for SVG-in-`<img>` rasterization) while also
 * registering each face via the browser `FontFace` API so `measureText()` and
 * live `<CustomCardFrame>` DOM previews share exact glyphs and true italics.
 */
export function loadEmbeddedFontCss(
  fontBaseUrl: string = DEFAULT_FONT_BASE_URL,
): Promise<string | null> {
  const base = fontBaseUrl.replace(/\/+$/, "");
  const existing = embeddedFontCssCache.get(base);
  if (existing) return existing;

  const task = loadEmbeddedFontRules(base)
    .then((rules) => (rules && rules.length > 0 ? rules.map((r) => r.rule).join("") : null))
    .catch(() => null);

  embeddedFontCssCache.set(base, task);
  return task;
}

function loadFrameImage(url: string): Promise<HTMLImageElement | null> {
  const existing = rawAssetImageCache.get(url);
  if (existing) return existing;

  const task = new Promise<HTMLImageElement | null>((resolve) => {
    if (typeof Image === "undefined") {
      resolve(null);
      return;
    }
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.decoding = "async";
    img.onload = () => resolve(img);
    img.onerror = () => resolve(null);
    img.src = url;
  });

  rawAssetImageCache.set(url, task);
  return task;
}

function createOffscreenCanvas(width: number, height: number): HTMLCanvasElement | null {
  if (typeof document === "undefined") return null;
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  return canvas;
}

function collectLayerAssetPaths(layers: readonly CompositorLayer[]): string[] {
  const paths = new Set<string>();
  for (const layer of layers) {
    if (layer.kind === "image") {
      paths.add(layer.asset);
      if (layer.regionMask) paths.add(layer.regionMask);
    } else if (layer.kind === "dual_split") {
      paths.add(layer.leftAsset);
      paths.add(layer.rightAsset);
      paths.add(layer.featherMask);
      if (layer.regionMask) paths.add(layer.regionMask);
    } else if (layer.kind === "dual_tint") {
      paths.add(layer.featherMask);
      paths.add(layer.regionMask);
    } else if (layer.kind === "split_halves") {
      paths.add(layer.leftAsset);
      paths.add(layer.rightAsset);
      if (layer.fuseLeftAsset) paths.add(layer.fuseLeftAsset);
      if (layer.fuseRightAsset) paths.add(layer.fuseRightAsset);
    } else if (layer.kind === "split_vertical") {
      paths.add(layer.topAsset);
      paths.add(layer.bottomAsset);
    } else if (layer.kind === "battle_landscape") {
      paths.add(layer.leftAsset);
      if (layer.rightAsset) paths.add(layer.rightAsset);
      if (layer.featherMask) paths.add(layer.featherMask);
    } else if (layer.kind === "watermark") {
      paths.add(layer.asset);
    }
  }
  return Array.from(paths);
}

/**
 * Composite a resolved frame spec into a cached transparent-art-window
 * `HTMLCanvasElement` (1062x1482) without running a synchronous PNG data-URL
 * encode. Canvas callers should prefer this over `composeResolvedCardFrameUrl`.
 */
export function composeResolvedCardFrameCanvas(
  spec: ResolvedCardFrameSpec,
  options: FrameCompositorOptions = {},
): Promise<HTMLCanvasElement | null> {
  const baseUrl = (options.baseUrl ?? DEFAULT_BASE_URL).replace(/\/+$/, "");
  const fullCacheKey = `${baseUrl}|${spec.cacheKey}`;
  const existing = compositedFrameCanvasCache.get(fullCacheKey);
  if (existing) {
    // Refresh LRU recency.
    compositedFrameCanvasCache.delete(fullCacheKey);
    compositedFrameCanvasCache.set(fullCacheKey, existing);
    return existing;
  }

  const task = (async (): Promise<HTMLCanvasElement | null> => {
    const assetPaths = collectLayerAssetPaths(spec.layers);
    const loadedEntries = await Promise.all(
      assetPaths.map(async (rel) => [rel, await loadFrameImage(`${baseUrl}/${rel}`)] as const),
    );
    const images = new Map<string, HTMLImageElement | null>(loadedEntries);

    // Require at least the primary base layer to avoid rendering a broken partial stack.
    const firstLayer = spec.layers[0];
    if (!firstLayer) return null;
    if (firstLayer.kind === "image" && !images.get(firstLayer.asset)) return null;
    if (
      firstLayer.kind === "dual_split" &&
      (!images.get(firstLayer.leftAsset) || !images.get(firstLayer.rightAsset))
    ) {
      return null;
    }
    if (
      firstLayer.kind === "split_halves" &&
      (!images.get(firstLayer.leftAsset) || !images.get(firstLayer.rightAsset))
    ) {
      return null;
    }
    if (
      firstLayer.kind === "split_vertical" &&
      (!images.get(firstLayer.topAsset) || !images.get(firstLayer.bottomAsset))
    ) {
      return null;
    }
    if (firstLayer.kind === "battle_landscape" && !images.get(firstLayer.leftAsset)) {
      return null;
    }

    const canvas = createOffscreenCanvas(CARD_WIDTH, CARD_HEIGHT);
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return null;

    ctx.clearRect(0, 0, CARD_WIDTH, CARD_HEIGHT);
    // Registration can push a scan's baked corners outside the card.
    if (spec.geometry.isRetroTypography) {
      ctx.beginPath();
      ctx.roundRect(0, 0, CARD_WIDTH, CARD_HEIGHT, 50);
      ctx.clip();
    }

    for (const layer of spec.layers) {
      if (layer.kind === "image") {
        const img = images.get(layer.asset);
        if (!img) continue;
        const [dx, dy, dw, dh] = layer.rect ?? [0, 0, CARD_WIDTH, CARD_HEIGHT];
        const alpha = layer.opacity ?? 1;
        const rot = layer.rotationDeg ?? 0;
        const regionImg = layer.regionMask ? images.get(layer.regionMask) : null;
        if (regionImg) {
          const maskedCanvas = createOffscreenCanvas(dw, dh);
          const mCtx = maskedCanvas?.getContext("2d");
          if (!maskedCanvas || !mCtx) continue;
          mCtx.drawImage(img, 0, 0, dw, dh);
          mCtx.globalCompositeOperation = "destination-in";
          mCtx.drawImage(regionImg, 0, 0, dw, dh);
          ctx.save();
          ctx.globalAlpha = alpha;
          ctx.drawImage(maskedCanvas, dx, dy, dw, dh);
          ctx.restore();
        } else if (rot !== 0) {
          ctx.save();
          ctx.globalAlpha = alpha;
          ctx.translate(dx + dw / 2, dy + dh / 2);
          ctx.rotate((rot * Math.PI) / 180);
          ctx.drawImage(img, -dw / 2, -dh / 2, dw, dh);
          ctx.restore();
        } else if (alpha < 1) {
          ctx.save();
          ctx.globalAlpha = alpha;
          ctx.drawImage(img, dx, dy, dw, dh);
          ctx.restore();
        } else {
          ctx.drawImage(img, dx, dy, dw, dh);
        }
        continue;
      }

      if (layer.kind === "split_vertical") {
        const topImg = images.get(layer.topAsset);
        const botImg = images.get(layer.bottomAsset);
        if (!topImg || !botImg) continue;
        const splitY = Math.max(0, Math.min(CARD_HEIGHT, layer.splitY));
        ctx.save();
        ctx.beginPath();
        ctx.rect(0, 0, CARD_WIDTH, splitY);
        ctx.clip();
        ctx.drawImage(topImg, 0, 0, CARD_WIDTH, CARD_HEIGHT);
        ctx.restore();

        ctx.save();
        ctx.beginPath();
        ctx.rect(0, splitY, CARD_WIDTH, CARD_HEIGHT - splitY);
        ctx.clip();
        ctx.drawImage(botImg, 0, 0, CARD_WIDTH, CARD_HEIGHT);
        ctx.restore();
        continue;
      }

      if (layer.kind === "dual_split") {
        const leftImg = images.get(layer.leftAsset);
        const rightImg = images.get(layer.rightAsset);
        const featherImg = images.get(layer.featherMask);
        const regionImg = layer.regionMask ? images.get(layer.regionMask) : null;
        if (!leftImg || !rightImg || !featherImg) continue;

        const [dx, dy, dw, dh] = layer.rect ?? [0, 0, CARD_WIDTH, CARD_HEIGHT];

        const blendCanvas = createOffscreenCanvas(dw, dh);
        const bCtx = blendCanvas?.getContext("2d");
        const rightCanvas = createOffscreenCanvas(dw, dh);
        const rCtx = rightCanvas?.getContext("2d");
        if (!blendCanvas || !bCtx || !rightCanvas || !rCtx) continue;

        // 1. Paint left color layer
        bCtx.drawImage(leftImg, 0, 0, dw, dh);

        // 2. Mask right color layer with horizontal smoothstep feather and draw onto left
        rCtx.drawImage(rightImg, 0, 0, dw, dh);
        rCtx.globalCompositeOperation = "destination-in";
        rCtx.drawImage(featherImg, 0, 0, dw, dh);
        bCtx.drawImage(rightCanvas, 0, 0);

        // 3. Optionally restrict the blended result to a specific region (e.g. M15 pinlines or land textbox)
        if (regionImg) {
          bCtx.globalCompositeOperation = "destination-in";
          bCtx.drawImage(regionImg, 0, 0, dw, dh);
        }

        const alpha = layer.opacity ?? 1;
        if (alpha < 1) {
          ctx.save();
          ctx.globalAlpha = alpha;
          ctx.drawImage(blendCanvas, dx, dy, dw, dh);
          ctx.restore();
        } else {
          ctx.drawImage(blendCanvas, dx, dy, dw, dh);
        }
        continue;
      }

      if (layer.kind === "dual_tint") {
        const featherImg = images.get(layer.featherMask);
        const regionImg = images.get(layer.regionMask);
        if (!featherImg || !regionImg) continue;

        const blendCanvas = createOffscreenCanvas(CARD_WIDTH, CARD_HEIGHT);
        const bCtx = blendCanvas?.getContext("2d");
        const rightCanvas = createOffscreenCanvas(CARD_WIDTH, CARD_HEIGHT);
        const rCtx = rightCanvas?.getContext("2d");
        if (!blendCanvas || !bCtx || !rightCanvas || !rCtx) continue;

        bCtx.fillStyle = layer.leftColor;
        bCtx.fillRect(0, 0, CARD_WIDTH, CARD_HEIGHT);

        rCtx.fillStyle = layer.rightColor;
        rCtx.fillRect(0, 0, CARD_WIDTH, CARD_HEIGHT);
        rCtx.globalCompositeOperation = "destination-in";
        rCtx.drawImage(featherImg, 0, 0, CARD_WIDTH, CARD_HEIGHT);

        bCtx.drawImage(rightCanvas, 0, 0);
        bCtx.globalCompositeOperation = "destination-in";
        bCtx.drawImage(regionImg, 0, 0, CARD_WIDTH, CARD_HEIGHT);

        ctx.save();
        ctx.globalAlpha = layer.opacity ?? 1;
        ctx.drawImage(blendCanvas, 0, 0, CARD_WIDTH, CARD_HEIGHT);
        ctx.restore();
        continue;
      }

      if (layer.kind === "split_halves") {
        const leftImg = images.get(layer.leftAsset);
        const rightImg = images.get(layer.rightAsset);
        if (!leftImg || !rightImg) continue;
        // Split masters are landscape (1482x1062); rotate 90 deg CCW onto portrait 1062x1482
        // or draw top/bottom split matching Spellwake's portrait Split card view.
        const landscape = createOffscreenCanvas(CARD_HEIGHT, CARD_WIDTH);
        const lCtx = landscape?.getContext("2d");
        if (!landscape || !lCtx) continue;
        const halfW = layer.splitX ?? Math.floor(CARD_HEIGHT / 2);
        lCtx.save();
        lCtx.beginPath();
        lCtx.rect(0, 0, halfW, CARD_WIDTH);
        lCtx.clip();
        lCtx.drawImage(leftImg, 0, 0, CARD_HEIGHT, CARD_WIDTH);
        lCtx.restore();

        lCtx.save();
        lCtx.beginPath();
        lCtx.rect(halfW, 0, CARD_HEIGHT - halfW, CARD_WIDTH);
        lCtx.clip();
        lCtx.drawImage(rightImg, 0, 0, CARD_HEIGHT, CARD_WIDTH);
        lCtx.restore();

        // Optional shared Fuse banner spanning both halves along the bottom of landscape space
        if (layer.fuseLeftAsset) {
          const flImg = images.get(layer.fuseLeftAsset);
          const frImg = layer.fuseRightAsset ? images.get(layer.fuseRightAsset) : flImg;
          if (flImg && frImg) {
            const barX = 132;
            const barY = 890;
            const barW = 1254;
            const barH = 104;
            const barCanvas = createOffscreenCanvas(barW, barH);
            const bCtx = barCanvas?.getContext("2d");
            if (barCanvas && bCtx) {
              bCtx.save();
              bCtx.beginPath();
              bCtx.rect(0, 0, Math.floor(barW / 2), barH);
              bCtx.clip();
              bCtx.drawImage(flImg, 0, 0, barW, barH);
              bCtx.restore();
              bCtx.save();
              bCtx.beginPath();
              bCtx.rect(Math.floor(barW / 2), 0, barW - Math.floor(barW / 2), barH);
              bCtx.clip();
              bCtx.drawImage(frImg, 0, 0, barW, barH);
              bCtx.restore();
              lCtx.drawImage(barCanvas, barX, barY, barW, barH);
            }
          }
        }

        // Split masters are landscape (1482x1062); rotate 90 deg CCW onto portrait 1062x1482
        // matching real printed MTG split cards (left half at bottom, right half at top).
        ctx.save();
        ctx.translate(0, CARD_HEIGHT);
        ctx.rotate(-Math.PI / 2);
        ctx.drawImage(landscape, 0, 0);
        ctx.restore();
        continue;
      }

      if (layer.kind === "battle_landscape") {
        const leftImg = images.get(layer.leftAsset);
        if (!leftImg) continue;
        const landscape = createOffscreenCanvas(CARD_HEIGHT, CARD_WIDTH);
        const lCtx = landscape?.getContext("2d");
        if (!landscape || !lCtx) continue;
        lCtx.drawImage(leftImg, 0, 0, CARD_HEIGHT, CARD_WIDTH);

        if (layer.rightAsset && layer.featherMask) {
          const rightImg = images.get(layer.rightAsset);
          const featherImg = images.get(layer.featherMask);
          if (rightImg && featherImg) {
            const rCanvas = createOffscreenCanvas(CARD_HEIGHT, CARD_WIDTH);
            const rCtx = rCanvas?.getContext("2d");
            if (rCanvas && rCtx) {
              rCtx.drawImage(rightImg, 0, 0, CARD_HEIGHT, CARD_WIDTH);
              rCtx.globalCompositeOperation = "destination-in";
              rCtx.drawImage(featherImg, 0, 0, CARD_HEIGHT, CARD_WIDTH);
              lCtx.drawImage(rCanvas, 0, 0);
            }
          }
        }

        // Battle masters are landscape (1482x1062); rotate 90 deg CCW onto portrait 1062x1482
        // matching printed March of the Machine Battle - Siege cards.
        ctx.save();
        ctx.translate(0, CARD_HEIGHT);
        ctx.rotate(-Math.PI / 2);
        ctx.drawImage(landscape, 0, 0);
        ctx.restore();
        continue;
      }

      if (layer.kind === "watermark") {
        const img = images.get(layer.asset);
        if (!img) continue;
        const [dx, dy, dw, dh] = layer.rect;
        const tintCanvas = createOffscreenCanvas(dw, dh);
        const tCtx = tintCanvas?.getContext("2d");
        if (!tintCanvas || !tCtx) continue;
        tCtx.drawImage(img, 0, 0, dw, dh);
        tCtx.globalCompositeOperation = "source-in";
        if (layer.tintRight) {
          const grad = tCtx.createLinearGradient(0, 0, dw, 0);
          grad.addColorStop(0, layer.tintLeft);
          grad.addColorStop(0.42, layer.tintLeft);
          grad.addColorStop(0.58, layer.tintRight);
          grad.addColorStop(1, layer.tintRight);
          tCtx.fillStyle = grad;
        } else {
          tCtx.fillStyle = layer.tintLeft;
        }
        tCtx.fillRect(0, 0, dw, dh);

        ctx.save();
        ctx.globalAlpha = layer.opacity ?? 0.36;
        if (layer.rotationDeg) {
          const cx = dx + dw / 2;
          const cy = dy + dh / 2;
          ctx.translate(cx, cy);
          ctx.rotate((layer.rotationDeg * Math.PI) / 180);
          ctx.drawImage(tintCanvas, -dw / 2, -dh / 2, dw, dh);
        } else {
          ctx.drawImage(tintCanvas, dx, dy, dw, dh);
        }
        ctx.restore();
      }
    }

    return canvas;
  })().catch(() => null);

  compositedFrameCanvasCache.set(fullCacheKey, task);
  if (compositedFrameCanvasCache.size > MAX_COMPOSITED_CANVAS_CACHE) {
    const oldestKey = compositedFrameCanvasCache.keys().next().value;
    if (oldestKey) compositedFrameCanvasCache.delete(oldestKey);
  }
  return task;
}

/**
 * Composite a resolved frame spec into a cached transparent-art-window PNG data URL.
 * Returns `null` cleanly outside browser environments or if the base frame asset is unavailable.
 */
export function composeResolvedCardFrameUrl(
  spec: ResolvedCardFrameSpec,
  options: FrameCompositorOptions = {},
): Promise<string | null> {
  const baseUrl = (options.baseUrl ?? DEFAULT_BASE_URL).replace(/\/+$/, "");
  const fullCacheKey = `${baseUrl}|${spec.cacheKey}`;
  const existing = compositedFrameCache.get(fullCacheKey);
  if (existing) {
    compositedFrameCache.delete(fullCacheKey);
    compositedFrameCache.set(fullCacheKey, existing);
    return existing;
  }

  const task = composeResolvedCardFrameCanvas(spec, options)
    .then((canvas) => (canvas ? canvas.toDataURL("image/png") : null))
    .catch(() => null);

  compositedFrameCache.set(fullCacheKey, task);
  if (compositedFrameCache.size > MAX_COMPOSITED_URL_CACHE) {
    const oldestKey = compositedFrameCache.keys().next().value;
    if (oldestKey) compositedFrameCache.delete(oldestKey);
  }
  return task;
}

/**
 * Resolve and composite the canonical MTG frame PNG data URL for any `CardFaceFrameInput`.
 */
export function composeCardFrameUrl(
  input: CardFaceFrameInput,
  options: FrameCompositorOptions = {},
): Promise<string | null> {
  const spec = resolveCardFrameSpec(input);
  return composeResolvedCardFrameUrl(spec, options);
}

/** Clear cached layer images, font CSS, and composited frame URLs (useful for tests or asset reloads). */
export function clearCardFrameCompositorCache(): void {
  rawAssetImageCache.clear();
  compositedFrameCanvasCache.clear();
  compositedFrameCache.clear();
  embeddedFontRulesCache.clear();
  embeddedFontCssCache.clear();
  markCardFontsLoadedInDom(false);
}
