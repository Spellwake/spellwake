/**
 * Browser Canvas layer compositor for Spellwake's canonical MTG card frame masters.
 *
 * Loads normalized 1062x1482 WebP masters + PNG alpha blend masks on demand,
 * composites the declarative layer stack resolved by `resolveCardFrameSpec`,
 * and caches the resulting transparent-art-window frame as a PNG data URL so
 * live studio previews, 300-DPI exports, and 3D table textures share one exact look.
 */

import { CARD_HEIGHT, CARD_WIDTH, DRAGONFIRE_PATH, type CardFaceFrameInput } from "./card-frame-svg";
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

function builtinWatermark(id: string): HTMLCanvasElement | null {
  const plate = createOffscreenCanvas(360, 360);
  const ctx = plate?.getContext("2d");
  if (!ctx || !plate) return null;
  ctx.scale(15, 15);
  if (id === "builtin:flame") {
    ctx.fill(new Path2D(DRAGONFIRE_PATH), "evenodd");
  } else {
    // Arcane Sphere, with a solid core and three intersecting orbits.
    ctx.translate(12, 12);
    ctx.beginPath();
    ctx.arc(0, 0, 2.6, 0, Math.PI * 2);
    ctx.fill();
    ctx.lineWidth = 1.3;
    for (let i = 0; i < 3; i++) {
      ctx.beginPath();
      ctx.ellipse(0, 0, 10, 4.4, i * Math.PI / 3, 0, Math.PI * 2);
      ctx.stroke();
    }
  }
  return plate;
}

// Legacy packs have no dedicated Saga-side or neutral Adventure plates.
function legacyPlate(rel: string): string | null {
  if (rel.startsWith("nyx/sides/")) return rel.replace("nyx/sides/", "nyx/");
  if (rel === "corrections/adventure-W.webp") return "adventure/base/W.webp";
  const saga = /^corrections\/saga-(?:nyx-)?([WUBRG]|gold)\.webp$/.exec(rel);
  return saga ? `saga/base/${saga[1]}.webp` : null;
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
 * The original border calibration stops short of the curved feet of
 * portrait frames and misses the footer on rotated battle plates. Work
 * only on the cached frame, before adding illustration or lettering.
 */
function matchBorderInk(ctx: CanvasRenderingContext2D, spec: ResolvedCardFrameSpec): void {
  const battle = spec.layers[0]?.kind === "battle_landscape";
  const legacy = spec.geometry.isRetroTypography;
  // A single readback per cached stack. Leave all interior black bevels,
  // translucent layers and the illustration opening untouched.
  const y0 = legacy ? 0 : 1240;
  const image = ctx.getImageData(0, y0, CARD_WIDTH, CARD_HEIGHT - y0);
  const data = image.data;
  let changed = false;
  const tint = (y: number, x0: number, x1: number) => {
    const row = (y - y0) * CARD_WIDTH;
    for (let i = (row + x0) * 4; i < (row + x1) * 4; i += 4) {
      if (data[i + 3]! < 240 || data[i]! > 12 || data[i + 1]! > 12 || data[i + 2]! > 12) continue;
      data[i] = 20;
      data[i + 1] = 18;
      data[i + 2] = 14;
      changed = true;
    }
  };
  for (let y = y0; y < CARD_HEIGHT; y++) {
    if (battle || (legacy ? y < 58 || y >= 1417 : y >= 1366)) {
      tint(y, 0, CARD_WIDTH);
    } else {
      const side = legacy ? 58 : 72;
      tint(y, 0, side);
      tint(y, CARD_WIDTH - side, CARD_WIDTH);
    }
  }
  if (changed) ctx.putImageData(image, 0, y0);
}

/** Older frames have square inner corners. Use the textured straight
 * strips of the border instead of exposing a flat fill under an M15 rim. */
function drawClassicBorder(
  ctx: CanvasRenderingContext2D,
  img: HTMLImageElement | HTMLCanvasElement,
  inset: number,
): void {
  ctx.save();
  ctx.beginPath();
  ctx.roundRect(0, 0, CARD_WIDTH, CARD_HEIGHT, 50);
  ctx.clip();
  for (const right of [false, true]) {
    const x = right ? CARD_WIDTH - inset : 0;
    const y = right ? CARD_HEIGHT - inset : 0;
    ctx.drawImage(img, right ? CARD_WIDTH - 32 : 2, 80, 30, CARD_HEIGHT - 160, x, 0, inset, CARD_HEIGHT);
    ctx.drawImage(img, 80, right ? CARD_HEIGHT - 32 : 2, CARD_WIDTH - 160, 30, 0, y, CARD_WIDTH, inset);
  }
  ctx.strokeStyle = "#26201d";
  ctx.lineWidth = 3;
  ctx.strokeRect(inset + 1, inset + 1, CARD_WIDTH - 2 * inset - 2, CARD_HEIGHT - 2 * inset - 2);
  ctx.restore();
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
      assetPaths.map(async (rel) => {
        if (rel.startsWith("builtin:")) return [rel, builtinWatermark(rel)] as const;
        let image = await loadFrameImage(`${baseUrl}/${rel}`);
        const fallback = !image && legacyPlate(rel);
        if (fallback) {
          image = await loadFrameImage(`${baseUrl}/${fallback}`);
          if (image && fallback === "saga/base/R.webp") {
            // The old red master has a transform disk baked into its name.
            // Mirror the blank end of that same name bar over the disk.
            const plate = createOffscreenCanvas(CARD_WIDTH, CARD_HEIGHT);
            const target = plate?.getContext("2d");
            if (target && plate) {
              target.drawImage(image, 0, 0, CARD_WIDTH, CARD_HEIGHT);
              target.translate(CARD_WIDTH, 0);
              target.scale(-1, 1);
              target.drawImage(image, 870, 46, 152, 132, 870, 46, 152, 132);
              return [rel, plate] as const;
            }
          }
        }
        return [rel, image] as const;
      }),
    );
    const images = new Map<string, HTMLImageElement | HTMLCanvasElement | null>(loadedEntries);
    for (const layer of spec.layers) {
      if (layer.kind !== "image" || !layer.fallback || images.get(layer.asset)) continue;
      const img = await loadFrameImage(`${baseUrl}/${layer.fallback.asset}`);
      if (!img) continue;
      const plate = createOffscreenCanvas(CARD_WIDTH, CARD_HEIGHT);
      const target = plate?.getContext("2d");
      if (!target || !plate) return null;
      target.drawImage(img, ...layer.fallback.rect);
      images.set(layer.asset, plate);
    }
    // Early walker frames had a continuous bottom rail. Extend a short
    // straight section through the modern plate's empty stamp socket.
    if (spec.layout === "planeswalker" && spec.style === "modern_2003") {
      for (const [asset, img] of loadedEntries) {
        if (!img || !asset.startsWith("planeswalker/base")) continue;
        const plate = createOffscreenCanvas(CARD_WIDTH, CARD_HEIGHT);
        const target = plate?.getContext("2d");
        if (!target || !plate) return null;
        target.drawImage(img, 0, 0, CARD_WIDTH, CARD_HEIGHT);
        target.clearRect(455, 1332, 152, 94);
        target.drawImage(img, 303, 1332, 152, 94, 455, 1332, 152, 94);
        images.set(asset, plate);
      }
    }
    // Only a three-ability borderless master is available. Move its type
    // bar up and extend the straight rails for a four-ability panel.
    if (spec.layout === "planeswalker" && (spec.style === "borderless" || spec.style === "full_art")) {
      const lift = 926 - spec.geometry.rulesRect[1];
      for (const [asset, img] of loadedEntries) {
        if (!lift || !img || !asset.startsWith("planeswalker/borderless/")) continue;
        const plate = createOffscreenCanvas(CARD_WIDTH, CARD_HEIGHT);
        const target = plate?.getContext("2d");
        if (!target || !plate) return null;
        const strip = (y: number, h: number, destY: number, destH: number) =>
          target.drawImage(img, 0, y, CARD_WIDTH, h, 0, destY, CARD_WIDTH, destH);
        strip(0, 200, 0, 200);
        strip(800, 200, 800 - lift, 200);
        strip(1000, 200, 1000 - lift, 200 + lift);
        strip(1200, CARD_HEIGHT - 1200, 1200, CARD_HEIGHT - 1200);
        images.set(asset, plate);
      }
    }

    // Require at least the primary base layer to avoid rendering a broken partial stack.
    const firstLayer = spec.layers[0];
    if (!firstLayer) return null;
    // A missing top bar or stat layer would leave text floating on art.
    if (spec.geometry.showcaseFamily &&
        loadedEntries.some(([path, image]) => path.startsWith("showcase/") && !image)) {
      return null;
    }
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
    if (spec.geometry.isRetroTypography || spec.geometry.showcaseFamily) {
      ctx.beginPath();
      ctx.roundRect(0, 0, CARD_WIDTH, CARD_HEIGHT, 50);
      ctx.clip();
    }

    for (const layer of spec.layers) {
      if (layer.kind === "image") {
        const img = images.get(layer.asset);
        if (!img) continue;
        if ((spec.geometry.isRetroTypography || spec.style === "modern_2003") && layer.asset.startsWith("borders/")) {
          drawClassicBorder(ctx, img, spec.style === "modern_2003" ? 50 : 59);
          continue;
        }
        const [dx, dy, dw, dh] = layer.rect ?? [0, 0, CARD_WIDTH, CARD_HEIGHT];
        const alpha = layer.opacity ?? 1;
        const rot = layer.rotationDeg ?? 0;
        const regionImg = layer.regionMask ? images.get(layer.regionMask) : null;
        if (layer.regions) {
          ctx.save();
          ctx.beginPath();
          for (const [x, y, w, h] of layer.regions) ctx.roundRect(x, y, w, h, 22);
          ctx.clip();
          ctx.drawImage(img, 0, 0, CARD_WIDTH, CARD_HEIGHT);
          ctx.restore();
        } else if (regionImg) {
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
        if (layer.tints && "naturalWidth" in img) {
          ctx.save();
          ctx.globalCompositeOperation = "source-atop";
          for (const tint of layer.tints) {
            ctx.fillStyle = tint.fill;
            ctx.fillRect(...tint.rect);
          }
          ctx.restore();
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

    // Borderless and white-border M15 frames still have a black collector
    // strip. Only a classic nonblack rim replaces the entire footer.
    const classicRim = spec.geometry.isRetroTypography || spec.style === "modern_2003";
    if (!classicRim || spec.borderColor === "black") {
      matchBorderInk(ctx, spec);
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
