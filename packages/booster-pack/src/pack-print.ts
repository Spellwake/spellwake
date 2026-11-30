import * as THREE from "three";

/**
 * Pack Architecture v3: Full-bleed Scryfall-driven metallic foil booster packs
 * supporting all five approved product tiers (Draft, Play, Set, Collector,
 * Jumpstart). Every wrapper carries official Scryfall set key art (when
 * provided) blended directly into brushed metallic foil, an embossed official
 * set emblem, tier-authentic corrugated crimps, and floating bottom typography
 * with zero boxed frames.
 *
 * Layout is authored in the 2D wrapper's own units (238 x 420), so shelf stills
 * and the 3D opening tear stage render the exact same object.
 */
export type PackTier =
  | "draft"
  | "play"
  | "set"
  | "collector"
  | "jumpstart"
  | "vintage";

export type PackPalette = { hue: string; deep: string; glow: string };

export type PackPrint = {
  setName: string;
  /** The product kind under the set's name, such as "Play Booster". Empty for none. */
  kind: string;
  palette: PackPalette;
  /** The set's official symbol as an SVG, or null where none is known. */
  symbolUrl: string | null;
  /** Typeface for the printed words. */
  serif: string;
  /** Full-bleed official Scryfall key artwork for this set, or null for foil-only fallback. */
  artUrl?: string | null;
  /** Product tier controlling crimps, foil roughness/metalness, and shader sheen. */
  tier?: PackTier;
  /** Micro-caption under the product type, e.g. "14 MAGIC CARDS". */
  cardCountText?: string;
};

/** Colour, relief and finish for one side of the wrapper. */
export type SidePrint = {
  color: THREE.CanvasTexture;
  normal: THREE.CanvasTexture;
  /** R: iridescence, G: roughness, B: metalness, as three's maps read them. */
  finish: THREE.CanvasTexture;
};

/** Infers the approved Pack Architecture v3 product tier from the product label. */
export function inferPackTier(kind: string): PackTier {
  const lower = kind.toLowerCase();
  if (lower.includes("collector")) return "collector";
  if (lower.includes("draft")) return "draft";
  if (lower.includes("set")) return "set";
  if (lower.includes("jumpstart")) return "jumpstart";
  if (
    lower.includes("vintage") ||
    lower.includes("alpha") ||
    lower.includes("beta") ||
    lower.includes("unlimited") ||
    lower.includes("revised") ||
    lower.includes("arabian") ||
    lower.includes("antiquities") ||
    lower.includes("legends")
  )
    return "vintage";
  return "play";
}

type TierVisualSpec = {
  artOverscan: number;
  artFilter: string;
  baseFoilColor: string;
  crimpColor: string;
  crimpHighlight: string;
  crimpShadow: string;
  topMistColor: string;
  bottomMistColor: string;
  bottomSolidColor: string;
  backTopColor: string;
  backMidColor: string;
  baseRoughness: number;
  baseMetalness: number;
  crimpRoughness: number;
  crimpMetalness: number;
  iridescence: number;
  emblemFill: string;
  emblemStroke: string;
  emblemHalo: string;
  titleTopColor: string;
  titleMidColor: string;
  titleBotColor: string;
  typeTextColor: string;
  defaultCountText: string;
};

const TIER_SPECS: Record<PackTier, TierVisualSpec> = {
  draft: {
    artOverscan: 1.05,
    artFilter: "brightness(0.84) contrast(1.18) saturate(1.18)",
    baseFoilColor: "#1b2230",
    crimpColor: "#8c96a8",
    crimpHighlight: "#cfd7e6",
    crimpShadow: "#4a5262",
    topMistColor: "rgba(24, 32, 48, 0.78)",
    bottomMistColor: "rgba(18, 23, 34, 0.72)",
    bottomSolidColor: "rgba(15, 20, 30, 0.94)",
    backTopColor: "#252d3c",
    backMidColor: "#404b60",
    baseRoughness: 0.4,
    baseMetalness: 0.48,
    crimpRoughness: 0.26,
    crimpMetalness: 0.86,
    iridescence: 0.12,
    emblemFill: "#eef3fc",
    emblemStroke: "#253042",
    emblemHalo: "rgba(14, 20, 34, 0.62)",
    titleTopColor: "#ffffff",
    titleMidColor: "#dde6f5",
    titleBotColor: "#9eaec9",
    typeTextColor: "#c8d8f2",
    defaultCountText: "15 MAGIC CARDS",
  },
  play: {
    artOverscan: 1.04,
    artFilter: "contrast(1.08) saturate(1.14)",
    baseFoilColor: "#0e172a",
    crimpColor: "#7485a0",
    crimpHighlight: "#c4d4ec",
    crimpShadow: "#354055",
    topMistColor: "rgba(16, 26, 48, 0.76)",
    bottomMistColor: "rgba(11, 18, 38, 0.74)",
    bottomSolidColor: "rgba(9, 15, 32, 0.95)",
    backTopColor: "#162038",
    backMidColor: "#2b3e62",
    baseRoughness: 0.28,
    baseMetalness: 0.68,
    crimpRoughness: 0.22,
    crimpMetalness: 0.9,
    iridescence: 0.34,
    emblemFill: "#e4f4ff",
    emblemStroke: "#152645",
    emblemHalo: "rgba(20, 48, 92, 0.58)",
    titleTopColor: "#f4fbff",
    titleMidColor: "#c4e4ff",
    titleBotColor: "#7fb2e4",
    typeTextColor: "#a6d8ff",
    defaultCountText: "14 MAGIC CARDS",
  },
  set: {
    artOverscan: 1.04,
    artFilter: "contrast(1.1) saturate(1.16)",
    baseFoilColor: "#24122e",
    crimpColor: "#9c7c48",
    crimpHighlight: "#dfc289",
    crimpShadow: "#523d1e",
    topMistColor: "rgba(40, 20, 52, 0.76)",
    bottomMistColor: "rgba(28, 14, 38, 0.72)",
    bottomSolidColor: "rgba(22, 11, 32, 0.94)",
    backTopColor: "#2d1a38",
    backMidColor: "#543458",
    baseRoughness: 0.28,
    baseMetalness: 0.58,
    crimpRoughness: 0.24,
    crimpMetalness: 0.9,
    iridescence: 0.42,
    emblemFill: "#f5d38c",
    emblemStroke: "#2c1830",
    emblemHalo: "rgba(38, 16, 48, 0.64)",
    titleTopColor: "#fff4d9",
    titleMidColor: "#f2cd86",
    titleBotColor: "#c49445",
    typeTextColor: "#f4d08c",
    defaultCountText: "12 MAGIC CARDS",
  },
  collector: {
    artOverscan: 1.03,
    artFilter: "contrast(1.12) saturate(1.15) brightness(1.04)",
    baseFoilColor: "#0c0d11",
    crimpColor: "#b8903c",
    crimpHighlight: "#f5da8c",
    crimpShadow: "#5c4314",
    topMistColor: "rgba(14, 14, 18, 0.8)",
    bottomMistColor: "rgba(10, 11, 15, 0.76)",
    bottomSolidColor: "rgba(9, 10, 14, 0.96)",
    backTopColor: "#14151b",
    backMidColor: "#2a2722",
    baseRoughness: 0.26,
    baseMetalness: 0.72,
    crimpRoughness: 0.2,
    crimpMetalness: 0.94,
    iridescence: 0.82,
    emblemFill: "#f4cf72",
    emblemStroke: "#1a1408",
    emblemHalo: "rgba(12, 11, 14, 0.76)",
    titleTopColor: "#fff5d2",
    titleMidColor: "#f1c869",
    titleBotColor: "#b5842a",
    typeTextColor: "#f0cc75",
    defaultCountText: "15 FOIL & ALT-ART CARDS",
  },
  jumpstart: {
    artOverscan: 1.05,
    artFilter: "contrast(1.09) saturate(1.16) brightness(1.04)",
    baseFoilColor: "#0e291c",
    crimpColor: "#2c5442",
    crimpHighlight: "#5c8c72",
    crimpShadow: "#142a20",
    topMistColor: "rgba(14, 41, 28, 0.86)",
    bottomMistColor: "rgba(10, 34, 22, 0.76)",
    bottomSolidColor: "rgba(8, 26, 17, 0.95)",
    backTopColor: "#11281d",
    backMidColor: "#214635",
    baseRoughness: 0.42,
    baseMetalness: 0.52,
    crimpRoughness: 0.34,
    crimpMetalness: 0.78,
    iridescence: 0.22,
    emblemFill: "#ecd18c",
    emblemStroke: "#0d2417",
    emblemHalo: "rgba(8, 28, 18, 0.62)",
    titleTopColor: "#fff6dc",
    titleMidColor: "#e6ca82",
    titleBotColor: "#a88740",
    typeTextColor: "#9ee2b0",
    defaultCountText: "20 READY-TO-PLAY CARDS",
  },
  vintage: {
    artOverscan: 1.05,
    artFilter: "brightness(0.86) contrast(1.16) sepia(0.16) saturate(0.95)",
    baseFoilColor: "#1d1812",
    crimpColor: "#8a785c",
    crimpHighlight: "#ccb894",
    crimpShadow: "#3d3326",
    topMistColor: "rgba(28, 22, 16, 0.84)",
    bottomMistColor: "rgba(22, 18, 12, 0.78)",
    bottomSolidColor: "rgba(18, 14, 10, 0.96)",
    backTopColor: "#241e16",
    backMidColor: "#3c3224",
    baseRoughness: 0.46,
    baseMetalness: 0.44,
    crimpRoughness: 0.32,
    crimpMetalness: 0.8,
    iridescence: 0.08,
    emblemFill: "#efe0bd",
    emblemStroke: "#241c12",
    emblemHalo: "rgba(20, 15, 10, 0.7)",
    titleTopColor: "#fbf1da",
    titleMidColor: "#dec592",
    titleBotColor: "#9e824c",
    typeTextColor: "#d9c39a",
    defaultCountText: "15 COLLECTIBLE CARDS",
  },
};

const UNITS_WIDE = 238;
const UNITS_TALL = 420;
const CRIMP = UNITS_TALL * 0.052;
const EMBLEM = { x: 119, y: UNITS_TALL * 0.635, size: 70 };
const BACK_EMBLEM = { x: 119, y: UNITS_TALL * 0.36, size: 52 };

/** A repeatable random stream, so a set always crinkles the same way. */
function stream(seedText: string): () => number {
  let seed = 0x811c9dc5;
  for (let index = 0; index < seedText.length; index += 1) {
    seed ^= seedText.charCodeAt(index);
    seed = Math.imul(seed, 0x01000193) >>> 0;
  }
  return () => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return seed / 2 ** 32;
  };
}

function canvas(width: number): {
  element: HTMLCanvasElement;
  context: CanvasRenderingContext2D;
  scale: number;
} {
  const element = document.createElement("canvas");
  element.width = width;
  element.height = Math.round((width * UNITS_TALL) / UNITS_WIDE);
  const context = element.getContext("2d", { willReadFrequently: false });
  if (!context) throw new Error("A 2D canvas is needed to print the pack.");
  const scale = width / UNITS_WIDE;
  context.setTransform(scale, 0, 0, scale, 0, 0);
  return { element, context, scale };
}

/** An official set symbol, ready to stamp. */
type SetSymbol = {
  image: HTMLImageElement;
  mask: HTMLImageElement;
  aspect: number;
};

const MAX_ART_IMAGE_CACHE = 96;
const artImageCache = new Map<string, Promise<HTMLImageElement | null>>();

function loadArtImage(url: string): Promise<HTMLImageElement | null> {
  const cached = artImageCache.get(url);
  if (cached) return cached;
  const promise = new Promise<HTMLImageElement | null>((resolve) => {
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.decoding = "async";
    img.onload = () => resolve(img);
    img.onerror = () => {
      artImageCache.delete(url);
      resolve(null);
    };
    img.src = url;
  });
  if (artImageCache.size >= MAX_ART_IMAGE_CACHE) {
    const oldest = artImageCache.keys().next().value;
    if (oldest !== undefined) artImageCache.delete(oldest);
  }
  artImageCache.set(url, promise);
  return promise;
}

/**
 * Load a set symbol SVG at a known size, tinted with the tier's metallic fill
 * and dark outline stroke, plus a clean white silhouette mask for embossing.
 */
async function loadSymbol(
  url: string,
  spec: TierVisualSpec,
  signal?: AbortSignal,
): Promise<SetSymbol> {
  const response = await fetch(url, signal ? { signal } : {});
  if (!response.ok) throw new Error(`Could not load ${url}.`);
  const raw = await response.text();
  const buildSvgImage = async (
    fill: string,
    stroke: string | null,
  ): Promise<{ image: HTMLImageElement; aspect: number }> => {
    const doc = new DOMParser().parseFromString(raw, "image/svg+xml");
    const svg = doc.documentElement;
    const box = (svg.getAttribute("viewBox") ?? "").split(/[\s,]+/).map(Number);
    const width = box[2] ?? Number(svg.getAttribute("width"));
    const height = box[3] ?? Number(svg.getAttribute("height"));
    if (!(width > 0 && height > 0)) throw new Error(`${url} has no size.`);
    const shapes = svg.querySelectorAll("path, circle, polygon, rect, g");
    const strokeW = Math.max(width, height) * 0.028;
    shapes.forEach((el) => {
      if (el.tagName.toLowerCase() !== "g" || el.hasAttribute("fill")) {
        el.setAttribute("fill", fill);
      }
      if (stroke && el.tagName.toLowerCase() !== "g") {
        el.setAttribute("stroke", stroke);
        el.setAttribute("stroke-width", String(strokeW));
        el.setAttribute("stroke-linejoin", "round");
        el.setAttribute("paint-order", "stroke fill");
      }
    });
    svg.setAttribute("width", String(Math.round(width * 8)));
    svg.setAttribute("height", String(Math.round(height * 8)));
    const blob = new Blob([new XMLSerializer().serializeToString(svg)], {
      type: "image/svg+xml",
    });
    const source = URL.createObjectURL(blob);
    try {
      const img = new Image();
      img.decoding = "async";
      img.src = source;
      await img.decode();
      return { image: img, aspect: width / height };
    } finally {
      URL.revokeObjectURL(source);
    }
  };
  const [colored, masked] = await Promise.all([
    buildSvgImage(spec.emblemFill, spec.emblemStroke),
    buildSvgImage("#ffffff", null),
  ]);
  return { image: colored.image, mask: masked.image, aspect: colored.aspect };
}

function stampEmblem(
  c: CanvasRenderingContext2D,
  symbol: SetSymbol,
  place: { x: number; y: number; size: number },
  scale: number,
  haloColor: string,
): void {
  const width = symbol.aspect >= 1 ? place.size : place.size * symbol.aspect;
  const height = symbol.aspect >= 1 ? place.size / symbol.aspect : place.size;
  const pw = Math.max(1, Math.round(width * scale));
  const ph = Math.max(1, Math.round(height * scale));

  // Pre-shade emblem on offscreen canvas with metallic bevel gradient + upper specular rim.
  const emb = document.createElement("canvas");
  emb.width = pw;
  emb.height = ph;
  const eCtx = emb.getContext("2d");
  if (!eCtx) return;
  eCtx.drawImage(symbol.image, 0, 0, pw, ph);
  eCtx.globalCompositeOperation = "source-atop";
  const bevel = eCtx.createLinearGradient(0, 0, 0, ph);
  bevel.addColorStop(0.0, "rgba(255, 255, 255, 0.44)");
  bevel.addColorStop(0.28, "rgba(255, 255, 255, 0.16)");
  bevel.addColorStop(0.55, "rgba(255, 255, 255, 0)");
  bevel.addColorStop(0.84, "rgba(0, 0, 0, 0.18)");
  bevel.addColorStop(1.0, "rgba(0, 0, 0, 0.34)");
  eCtx.fillStyle = bevel;
  eCtx.fillRect(0, 0, pw, ph);
  eCtx.globalCompositeOperation = "lighter";
  eCtx.globalAlpha = 0.2;
  eCtx.drawImage(symbol.mask, 0, -Math.max(1, scale * 0.6), pw, ph);

  const left = place.x - width / 2;
  const top = place.y - height / 2;
  c.save();
  // Atmospheric radial halo behind emblem so it pops crisply over full-bleed art.
  const halo = c.createRadialGradient(
    place.x,
    place.y,
    place.size * 0.15,
    place.x,
    place.y,
    place.size * 0.85,
  );
  halo.addColorStop(0, haloColor);
  halo.addColorStop(1, "rgba(0, 0, 0, 0)");
  c.fillStyle = halo;
  c.fillRect(
    place.x - place.size,
    place.y - place.size,
    place.size * 2,
    place.size * 2,
  );

  // Double embossed shadow matching Pack Architecture v3.
  c.shadowColor = "rgba(0, 0, 0, 0.92)";
  c.shadowBlur = 5.5 * scale;
  c.shadowOffsetY = 2.1 * scale;
  c.drawImage(emb, left, top, width, height);

  c.shadowColor = "rgba(0, 0, 0, 0.72)";
  c.shadowBlur = 1.6 * scale;
  c.shadowOffsetY = 0.7 * scale;
  c.drawImage(emb, left, top, width, height);
  c.restore();
}

function stampMask(
  c: CanvasRenderingContext2D,
  symbol: SetSymbol,
  fill: string,
  place: { x: number; y: number; size: number },
  scale: number,
): void {
  const width = symbol.aspect >= 1 ? place.size : place.size * symbol.aspect;
  const height = symbol.aspect >= 1 ? place.size / symbol.aspect : place.size;
  const ink = document.createElement("canvas");
  ink.width = Math.max(1, Math.round(width * scale));
  ink.height = Math.max(1, Math.round(height * scale));
  const context = ink.getContext("2d");
  if (!context) return;
  context.drawImage(symbol.mask, 0, 0, ink.width, ink.height);
  context.globalCompositeOperation = "source-in";
  context.fillStyle = fill;
  context.fillRect(0, 0, ink.width, ink.height);
  c.drawImage(ink, place.x - width / 2, place.y - height / 2, width, height);
}

// ─── Shared typography & geometry helpers ────────────────────────────────────

function fitTitle(
  c: CanvasRenderingContext2D,
  text: string,
  serif: string,
  limit: number,
): { lines: string[]; size: number } {
  const words = text.toUpperCase().split(/\s+/).filter(Boolean);
  const candidates: string[][] = [[words.join(" ")]];
  for (let split = 1; split < words.length; split += 1) {
    candidates.push([
      words.slice(0, split).join(" "),
      words.slice(split).join(" "),
    ]);
  }
  let best = { lines: [words.join(" ")], size: 0 };
  for (const lines of candidates) {
    let size = 16.5;
    c.font = `700 ${size}px ${serif}`;
    const widest = Math.max(...lines.map((line) => c.measureText(line).width));
    if (widest > limit) size *= limit / widest;
    const score = lines.length === 1 ? size : size * 0.88;
    if (score > (best.lines.length === 1 ? best.size : best.size * 0.88)) {
      best = { lines, size };
    }
  }
  return best;
}

function spaced(
  c: CanvasRenderingContext2D,
  text: string,
  x: number,
  y: number,
  tracking: number,
): void {
  const glyphs = [...text];
  const widths = glyphs.map((glyph) => c.measureText(glyph).width);
  const total =
    widths.reduce((sum, width) => sum + width, 0) +
    tracking * Math.max(0, glyphs.length - 1);
  let cursor = x - total / 2;
  c.textAlign = "left";
  glyphs.forEach((glyph, index) => {
    c.fillText(glyph, cursor, y);
    cursor += (widths[index] ?? 0) + tracking;
  });
}

/** Pinked edges at both crimps, cut through the alpha. */
function cutSerration(c: CanvasRenderingContext2D): void {
  const teeth = 36;
  const depth = 2.4;
  c.save();
  c.globalCompositeOperation = "destination-out";
  c.fillStyle = "#000";
  for (const edge of [0, UNITS_TALL]) {
    const inward = edge === 0 ? 1 : -1;
    c.beginPath();
    c.moveTo(-1, edge - inward);
    for (let tooth = 0; tooth <= teeth; tooth += 1) {
      const x = (tooth / teeth) * UNITS_WIDE;
      c.lineTo(x, edge - inward);
      if (tooth < teeth) {
        c.lineTo(x + UNITS_WIDE / teeth / 2, edge + inward * depth);
      }
    }
    c.lineTo(UNITS_WIDE + 1, edge - inward);
    c.closePath();
    c.fill();
  }
  c.restore();
}

function paintTierCrimps(
  c: CanvasRenderingContext2D,
  spec: TierVisualSpec,
): void {
  for (const isTop of [true, false]) {
    const cy0 = isTop ? 0 : UNITS_TALL - CRIMP;
    const cg = c.createLinearGradient(0, cy0, 0, cy0 + CRIMP);
    if (isTop) {
      cg.addColorStop(0, spec.crimpHighlight);
      cg.addColorStop(0.55, spec.crimpColor);
      cg.addColorStop(0.92, spec.crimpShadow);
      cg.addColorStop(1, "rgba(0,0,0,0.42)");
    } else {
      cg.addColorStop(0, "rgba(0,0,0,0.42)");
      cg.addColorStop(0.08, spec.crimpShadow);
      cg.addColorStop(0.45, spec.crimpColor);
      cg.addColorStop(1, spec.crimpHighlight);
    }
    c.fillStyle = cg;
    c.fillRect(0, cy0, UNITS_WIDE, CRIMP);

    // Fine vertical corrugated crimp ribs.
    const ribCount = 52;
    const ribW = UNITS_WIDE / ribCount;
    for (let r = 0; r < ribCount; r += 1) {
      c.fillStyle =
        r % 2 === 0 ? "rgba(255,255,255,0.15)" : "rgba(0,0,0,0.24)";
      c.fillRect(r * ribW, cy0, ribW * 0.48, CRIMP);
    }

    // Subtle heat-seal seam separating crimp from pillow body.
    const seamY = isTop ? CRIMP - 0.7 : cy0;
    c.fillStyle = "rgba(0,0,0,0.36)";
    c.fillRect(0, seamY, UNITS_WIDE, 0.8);
    c.fillStyle = "rgba(255,255,255,0.16)";
    c.fillRect(0, isTop ? seamY + 0.8 : seamY - 0.6, UNITS_WIDE, 0.6);
  }
}

// ─── Front & Back Colour Painting (Pack Architecture v3) ─────────────────────

function paintFront(
  c: CanvasRenderingContext2D,
  print: PackPrint,
  tier: PackTier,
  spec: TierVisualSpec,
  symbol: SetSymbol | null,
  art: HTMLImageElement | null,
  scale: number,
): void {
  const random = stream(`${print.setName}:${tier}:front`);

  // 1. Base metallic foil substrate.
  c.fillStyle = spec.baseFoilColor;
  c.fillRect(0, 0, UNITS_WIDE, UNITS_TALL);

  // 2. Full-bleed Scryfall key artwork (or rich metallic gradient fallback when art is absent).
  if (art && art.naturalWidth > 0 && art.naturalHeight > 0) {
    const targetY = UNITS_TALL * 0.035;
    const targetH = UNITS_TALL * 0.93;
    const srcRatio = art.naturalWidth / art.naturalHeight;
    const dstRatio = UNITS_WIDE / targetH;
    let sx: number;
    let sy: number;
    let sw: number;
    let sh: number;
    if (srcRatio > dstRatio) {
      sh = art.naturalHeight / spec.artOverscan;
      sw = sh * dstRatio;
      sx = (art.naturalWidth - sw) * 0.5;
      sy = (art.naturalHeight - sh) * 0.36;
    } else {
      sw = art.naturalWidth / spec.artOverscan;
      sh = sw / dstRatio;
      sx = (art.naturalWidth - sw) * 0.5;
      sy = (art.naturalHeight - sh) * 0.36;
    }
    c.save();
    c.filter = spec.artFilter;
    c.drawImage(art, sx, sy, sw, sh, 0, targetY, UNITS_WIDE, targetH);
    c.restore();
  } else {
    const fallback = c.createLinearGradient(0, 0, UNITS_WIDE, UNITS_TALL);
    fallback.addColorStop(0, print.palette.hue);
    fallback.addColorStop(0.65, print.palette.deep);
    fallback.addColorStop(1, spec.baseFoilColor);
    c.fillStyle = fallback;
    c.fillRect(0, 0, UNITS_WIDE, UNITS_TALL);
    const orb = c.createRadialGradient(119, 175, 0, 119, 175, 130);
    orb.addColorStop(0, print.palette.glow);
    orb.addColorStop(1, "rgba(0,0,0,0)");
    c.fillStyle = orb;
    c.fillRect(0, 0, UNITS_WIDE, UNITS_TALL);
  }

  // 3. Continuous metallic foil sheen + vertical brushed foil micro-grain right over the artwork.
  c.save();
  c.globalCompositeOperation = "soft-light";
  const foilSheen = c.createLinearGradient(0, 0, UNITS_WIDE, UNITS_TALL * 0.9);
  foilSheen.addColorStop(0, "rgba(255,255,255,0.22)");
  foilSheen.addColorStop(0.28, "rgba(255,255,255,0.03)");
  foilSheen.addColorStop(0.52, "rgba(255,255,255,0.25)");
  foilSheen.addColorStop(0.76, "rgba(0,0,0,0.14)");
  foilSheen.addColorStop(1, "rgba(255,255,255,0.18)");
  c.fillStyle = foilSheen;
  c.fillRect(0, 0, UNITS_WIDE, UNITS_TALL);
  c.restore();

  c.save();
  c.globalCompositeOperation = "overlay";
  for (let i = 0; i < 120; i += 1) {
    const lx = random() * UNITS_WIDE;
    c.fillStyle =
      i % 2 === 0 ? "rgba(255,255,255,0.035)" : "rgba(0,0,0,0.035)";
    c.fillRect(lx, 0, 0.7, UNITS_TALL);
  }
  c.restore();

  // 4. Organic top & bottom atmospheric foil mists melting into crimps + curved-pouch side vignette.
  const topMeltH = UNITS_TALL * 0.135;
  const topMelt = c.createLinearGradient(0, 0, 0, topMeltH);
  topMelt.addColorStop(0, spec.crimpColor);
  topMelt.addColorStop(0.36, spec.crimpColor);
  topMelt.addColorStop(0.62, spec.topMistColor);
  topMelt.addColorStop(1, "rgba(0,0,0,0)");
  c.fillStyle = topMelt;
  c.fillRect(0, 0, UNITS_WIDE, topMeltH);

  const botStart = UNITS_TALL * 0.64;
  const botMelt = c.createLinearGradient(0, botStart, 0, UNITS_TALL);
  botMelt.addColorStop(0, "rgba(0,0,0,0)");
  botMelt.addColorStop(0.38, spec.bottomMistColor);
  botMelt.addColorStop(0.78, spec.bottomSolidColor);
  botMelt.addColorStop(0.87, spec.crimpColor);
  botMelt.addColorStop(1, spec.crimpColor);
  c.fillStyle = botMelt;
  c.fillRect(0, botStart, UNITS_WIDE, UNITS_TALL - botStart);

  const sideVig = c.createLinearGradient(0, 0, UNITS_WIDE, 0);
  sideVig.addColorStop(0, "rgba(6,8,14,0.48)");
  sideVig.addColorStop(0.06, "rgba(6,8,14,0.12)");
  sideVig.addColorStop(0.14, "rgba(6,8,14,0)");
  sideVig.addColorStop(0.86, "rgba(6,8,14,0)");
  sideVig.addColorStop(0.94, "rgba(6,8,14,0.12)");
  sideVig.addColorStop(1, "rgba(6,8,14,0.48)");
  c.fillStyle = sideVig;
  c.fillRect(0, 0, UNITS_WIDE, UNITS_TALL);

  // 5. Tier-specific optical accents (zero boxes or frames).
  if (tier === "play") {
    c.save();
    c.globalCompositeOperation = "screen";
    const rays = 24;
    for (let r = 0; r < rays; r += 1) {
      const ang = (r / rays) * Math.PI * 2;
      const rg = c.createLinearGradient(
        EMBLEM.x,
        EMBLEM.y,
        EMBLEM.x + Math.cos(ang) * 84,
        EMBLEM.y + Math.sin(ang) * 84,
      );
      rg.addColorStop(0, "rgba(130, 212, 255, 0.18)");
      rg.addColorStop(0.45, "rgba(96, 152, 238, 0.05)");
      rg.addColorStop(1, "rgba(96, 152, 238, 0)");
      c.strokeStyle = rg;
      c.lineWidth = r % 2 === 0 ? 3 : 1.3;
      c.beginPath();
      c.moveTo(EMBLEM.x, EMBLEM.y);
      c.lineTo(
        EMBLEM.x + Math.cos(ang) * 84,
        EMBLEM.y + Math.sin(ang) * 84,
      );
      c.stroke();
    }
    c.restore();
  } else if (tier === "set") {
    c.save();
    c.globalCompositeOperation = "screen";
    const dg = c.createLinearGradient(0, UNITS_TALL * 0.15, UNITS_WIDE, UNITS_TALL * 0.72);
    dg.addColorStop(0, "rgba(255,214,152,0)");
    dg.addColorStop(0.44, "rgba(255,214,152,0)");
    dg.addColorStop(0.5, "rgba(255,226,178,0.16)");
    dg.addColorStop(0.56, "rgba(255,214,152,0)");
    dg.addColorStop(1, "rgba(255,214,152,0)");
    c.fillStyle = dg;
    c.fillRect(0, 0, UNITS_WIDE, UNITS_TALL);
    c.restore();
  } else if (tier === "collector") {
    c.save();
    c.globalCompositeOperation = "screen";
    const hg = c.createLinearGradient(0, UNITS_TALL * 0.1, UNITS_WIDE, UNITS_TALL * 0.85);
    hg.addColorStop(0, "rgba(42, 214, 158, 0.1)");
    hg.addColorStop(0.35, "rgba(164, 96, 255, 0.11)");
    hg.addColorStop(0.68, "rgba(246, 200, 96, 0.14)");
    hg.addColorStop(1, "rgba(42, 214, 158, 0.06)");
    c.fillStyle = hg;
    c.fillRect(0, 0, UNITS_WIDE, UNITS_TALL);
    c.restore();
  } else if (tier === "jumpstart") {
    c.save();
    c.globalCompositeOperation = "soft-light";
    const eg = c.createRadialGradient(
      UNITS_WIDE * 0.5,
      UNITS_TALL * 0.45,
      20,
      UNITS_WIDE * 0.5,
      UNITS_TALL * 0.45,
      UNITS_WIDE * 0.78,
    );
    eg.addColorStop(0, "rgba(134, 240, 152, 0.22)");
    eg.addColorStop(0.6, "rgba(22, 92, 54, 0.24)");
    eg.addColorStop(1, "rgba(8, 30, 20, 0.52)");
    c.fillStyle = eg;
    c.fillRect(0, 0, UNITS_WIDE, UNITS_TALL);
    c.restore();
  }

  // 6. Tier metallic corrugated crimps.
  paintTierCrimps(c, spec);

  // 7. Floating embossed Scryfall set emblem.
  if (symbol) {
    stampEmblem(c, symbol, EMBLEM, scale, spec.emblemHalo);
  }

  // 8. Floating metallic typography over the bottom atmospheric mist.
  c.save();
  c.textBaseline = "middle";
  c.shadowColor = "rgba(0, 0, 0, 0.9)";
  c.shadowBlur = 4 * scale;
  c.shadowOffsetY = 1.2 * scale;

  const title = fitTitle(c, print.setName, print.serif, UNITS_WIDE * 0.84);
  const titleCenterY =
    title.lines.length > 1 ? UNITS_TALL * 0.785 : UNITS_TALL * 0.806;
  const titleGrad = c.createLinearGradient(
    0,
    titleCenterY - title.size,
    0,
    titleCenterY + title.size,
  );
  titleGrad.addColorStop(0, spec.titleTopColor);
  titleGrad.addColorStop(0.55, spec.titleMidColor);
  titleGrad.addColorStop(1, spec.titleBotColor);
  c.fillStyle = titleGrad;
  c.font = `700 ${title.size}px ${print.serif}`;
  title.lines.forEach((line, index) => {
    const offset =
      (index - (title.lines.length - 1) / 2) * (title.size * 1.12);
    spaced(c, line, 119, titleCenterY + offset, 1.35);
  });

  const productLabel = (print.kind || `${tier} booster`).toUpperCase();
  c.shadowBlur = 2.6 * scale;
  c.font = '700 8px "Inter", system-ui, sans-serif';
  c.fillStyle = spec.typeTextColor;
  spaced(c, productLabel, 119, UNITS_TALL * 0.864, 2.2);

  const countText = (print.cardCountText ?? spec.defaultCountText).toUpperCase();
  c.shadowBlur = 1.6 * scale;
  c.font = '600 5.4px "Inter", system-ui, sans-serif';
  c.fillStyle = "rgba(235, 240, 248, 0.76)";
  spaced(c, countText, 119, UNITS_TALL * 0.902, 1.0);
  c.restore();

  cutSerration(c);
}

function paintBack(
  c: CanvasRenderingContext2D,
  print: PackPrint,
  tier: PackTier,
  spec: TierVisualSpec,
  symbol: SetSymbol | null,
  scale: number,
): void {
  const random = stream(`${print.setName}:${tier}:back`);
  const bg = c.createLinearGradient(0, 0, UNITS_WIDE, UNITS_TALL);
  bg.addColorStop(0, spec.backTopColor);
  bg.addColorStop(0.5, spec.backMidColor);
  bg.addColorStop(1, spec.backTopColor);
  c.fillStyle = bg;
  c.fillRect(0, 0, UNITS_WIDE, UNITS_TALL);

  // Center vertical fin seal shading.
  const fin = c.createLinearGradient(104, 0, 134, 0);
  fin.addColorStop(0, "rgba(0,0,0,0)");
  fin.addColorStop(0.35, "rgba(0,0,0,0.34)");
  fin.addColorStop(0.5, "rgba(255,255,255,0.16)");
  fin.addColorStop(0.65, "rgba(0,0,0,0.34)");
  fin.addColorStop(1, "rgba(0,0,0,0)");
  c.fillStyle = fin;
  c.fillRect(104, CRIMP, 30, UNITS_TALL - CRIMP * 2);

  // Subtle watermark emblem.
  if (symbol) {
    c.save();
    c.globalAlpha = 0.22;
    stampMask(c, symbol, spec.emblemFill, BACK_EMBLEM, scale);
    c.restore();
  }

  // Minimal retail barcode panel at lower-right back.
  const bx = UNITS_WIDE * 0.58;
  const by = UNITS_TALL * 0.72;
  const bw = UNITS_WIDE * 0.28;
  const bh = UNITS_TALL * 0.11;
  c.fillStyle = "rgba(244, 246, 250, 0.82)";
  c.fillRect(bx, by, bw, bh);
  c.fillStyle = "#111318";
  for (let i = 0; i < 30; i += 1) {
    const wBar = random() > 0.52 ? 1.15 : 0.55;
    c.fillRect(bx + 4 + i * 1.9, by + 4, wBar, bh - 10);
  }

  paintTierCrimps(c, spec);
  cutSerration(c);
}

// ─── Relief & Normal Map ────────────────────────────────────────────────────

function paintRelief(
  c: CanvasRenderingContext2D,
  print: PackPrint,
  side: "front" | "back",
  symbol: SetSymbol | null,
  scale: number,
): void {
  const random = stream(`${print.setName}:${side}`);
  c.fillStyle = "#808080";
  c.fillRect(0, 0, UNITS_WIDE, UNITS_TALL);

  // Broad foil handling dents so reflections wander organically like real Mylar.
  for (let dent = 0; dent < 20; dent += 1) {
    const x = random() * UNITS_WIDE;
    const y = CRIMP + random() * (UNITS_TALL - CRIMP * 2);
    const radius = 26 + random() * 58;
    const lift = random() < 0.5 ? "255,255,255" : "0,0,0";
    const dentGradient = c.createRadialGradient(x, y, 0, x, y, radius);
    dentGradient.addColorStop(0, `rgba(${lift},0.12)`);
    dentGradient.addColorStop(1, `rgba(${lift},0)`);
    c.fillStyle = dentGradient;
    c.fillRect(x - radius, y - radius, radius * 2, radius * 2);
  }

  // Soft folds gathering into top & bottom crimps.
  for (const [from, direction] of [
    [CRIMP, 1],
    [UNITS_TALL - CRIMP, -1],
  ] as const) {
    for (let fold = 0; fold < 9; fold += 1) {
      const x = 14 + (fold / 8) * (UNITS_WIDE - 28) + (random() - 0.5) * 10;
      const reach = 20 + random() * 24;
      const lean = ((x - 119) / 119) * 0.35;
      c.save();
      c.translate(x, from + direction * reach * 0.5);
      c.rotate(lean * direction);
      c.scale(1, reach / 7);
      const swell = c.createRadialGradient(0, 0, 0, 0, 0, 7);
      const lift = fold % 2 === 0 ? "255,255,255" : "0,0,0";
      swell.addColorStop(0, `rgba(${lift},0.14)`);
      swell.addColorStop(1, `rgba(${lift},0)`);
      c.fillStyle = swell;
      c.fillRect(-7, -7, 14, 14);
      c.restore();
    }
  }

  // Embossed Scryfall set emblem stands proud of the foil.
  const raised = "rgba(255,255,255,0.72)";
  if (side === "front") {
    if (symbol) stampMask(c, symbol, raised, EMBLEM, scale);
  } else {
    if (symbol) stampMask(c, symbol, "rgba(255,255,255,0.45)", BACK_EMBLEM, scale);
    c.fillStyle = "rgba(255,255,255,0.4)";
    c.fillRect(110, CRIMP, 18, UNITS_TALL - CRIMP * 2);
  }

  // Deep vertical corrugated heat-seal crimp flutes.
  for (const top of [0, UNITS_TALL - CRIMP]) {
    const period = UNITS_WIDE / 52;
    for (let x = 0; x < UNITS_WIDE; x += 0.5) {
      const ridge = 0.5 + 0.5 * Math.cos((x / period) * Math.PI * 2);
      const level = Math.round(40 + ridge * 175);
      c.fillStyle = `rgb(${level},${level},${level})`;
      c.fillRect(x, top, 0.5, CRIMP);
    }
  }
}

function blur(
  heights: Float32Array,
  width: number,
  height: number,
  radius: number,
): void {
  const scratch = new Float32Array(heights.length);
  const span = radius * 2 + 1;
  for (let y = 0; y < height; y += 1) {
    let sum = 0;
    for (let x = -radius; x <= radius; x += 1) {
      sum += heights[y * width + Math.min(width - 1, Math.max(0, x))] ?? 0;
    }
    for (let x = 0; x < width; x += 1) {
      scratch[y * width + x] = sum / span;
      const out = heights[y * width + Math.max(0, x - radius)] ?? 0;
      const into =
        heights[y * width + Math.min(width - 1, x + radius + 1)] ?? 0;
      sum += into - out;
    }
  }
  for (let x = 0; x < width; x += 1) {
    let sum = 0;
    for (let y = -radius; y <= radius; y += 1) {
      sum += scratch[Math.min(height - 1, Math.max(0, y)) * width + x] ?? 0;
    }
    for (let y = 0; y < height; y += 1) {
      heights[y * width + x] = sum / span;
      const out = scratch[Math.max(0, y - radius) * width + x] ?? 0;
      const into =
        scratch[Math.min(height - 1, y + radius + 1) * width + x] ?? 0;
      sum += into - out;
    }
  }
}

function reliefToNormals(
  element: HTMLCanvasElement,
  strength: number,
  grain: number,
  seed: string,
): void {
  const context = element.getContext("2d");
  if (!context) return;
  const { width, height } = element;
  const image = context.getImageData(0, 0, width, height);
  const heights = new Float32Array(width * height);
  for (let index = 0; index < heights.length; index += 1) {
    heights[index] = (image.data[index * 4] ?? 128) / 255;
  }
  blur(heights, width, height, Math.max(1, Math.round(width / 700)));
  if (grain > 0) {
    const random = stream(seed);
    for (let index = 0; index < heights.length; index += 1) {
      heights[index] = (heights[index] ?? 0) + (random() - 0.5) * grain;
    }
  }
  const scale = strength * (width / 1024);
  const at = (x: number, y: number): number =>
    heights[
      Math.min(height - 1, Math.max(0, y)) * width +
        Math.min(width - 1, Math.max(0, x))
    ] ?? 0;
  for (let y = 0; y < height; y += 1) {
    for (let x = 0; x < width; x += 1) {
      const nx = -(at(x + 1, y) - at(x - 1, y)) * scale;
      const ny = (at(x, y + 1) - at(x, y - 1)) * scale;
      const length = Math.hypot(nx, ny, 1);
      const index = (y * width + x) * 4;
      image.data[index] = ((nx / length) * 0.5 + 0.5) * 255;
      image.data[index + 1] = ((ny / length) * 0.5 + 0.5) * 255;
      image.data[index + 2] = ((1 / length) * 0.5 + 0.5) * 255;
      image.data[index + 3] = 255;
    }
  }
  context.putImageData(image, 0, 0);
}

// ─── Finish (R iridescence, G roughness, B metalness) ────────────────────────

function paintFinish(
  c: CanvasRenderingContext2D,
  print: PackPrint,
  tier: PackTier,
  spec: TierVisualSpec,
  side: "front" | "back",
  symbol: SetSymbol | null,
  scale: number,
): void {
  const random = stream(`${print.setName}:${side}:finish`);
  const irid = Math.round(spec.iridescence * 255);
  const rough = Math.round(spec.baseRoughness * 255);
  const metal = Math.round(spec.baseMetalness * 255);

  c.fillStyle = `rgb(${irid},${rough},${metal})`;
  c.fillRect(0, 0, UNITS_WIDE, UNITS_TALL);

  // Subtle vertical brushed metallic streaks.
  for (let i = 0; i < 160; i += 1) {
    const x = random() * UNITS_WIDE;
    const w = 0.5 + random() * 1.4;
    const delta = i % 2 === 0 ? 12 : -12;
    const rVal = Math.max(20, Math.min(240, rough + delta));
    c.fillStyle = `rgba(${irid},${rVal},${metal},0.26)`;
    c.fillRect(x, 0, w, UNITS_TALL);
  }

  if (side === "front") {
    // Spot-UV gloss + metallic boost around the floating set emblem.
    const embGlow = c.createRadialGradient(
      EMBLEM.x,
      EMBLEM.y,
      4,
      EMBLEM.x,
      EMBLEM.y,
      EMBLEM.size * 0.9,
    );
    const embIrid = tier === "collector" ? 255 : Math.min(255, irid + 80);
    embGlow.addColorStop(0, `rgba(${embIrid},34,242,0.85)`);
    embGlow.addColorStop(1, `rgba(${irid},${rough},${metal},0)`);
    c.fillStyle = embGlow;
    c.fillRect(0, 0, UNITS_WIDE, UNITS_TALL);

    if (symbol) {
      stampMask(c, symbol, `rgb(${embIrid},28,255)`, EMBLEM, scale);
    }
  } else if (symbol) {
    stampMask(c, symbol, "rgb(40,48,240)", BACK_EMBLEM, scale);
  }

  // Crisp metallic crimps.
  const cRough = Math.round(spec.crimpRoughness * 255);
  const cMetal = Math.round(spec.crimpMetalness * 255);
  c.fillStyle = `rgb(${Math.round(irid * 0.4)},${cRough},${cMetal})`;
  c.fillRect(0, 0, UNITS_WIDE, CRIMP);
  c.fillRect(0, UNITS_TALL - CRIMP, UNITS_WIDE, CRIMP);
}

function texture(
  element: HTMLCanvasElement,
  colorSpace: THREE.ColorSpace,
  anisotropy: number,
): THREE.CanvasTexture {
  const map = new THREE.CanvasTexture(element);
  map.colorSpace = colorSpace;
  map.anisotropy = anisotropy;
  map.wrapS = THREE.ClampToEdgeWrapping;
  map.wrapT = THREE.ClampToEdgeWrapping;
  map.needsUpdate = true;
  return map;
}

/**
 * Print both sides of the Pack Architecture v3 wrapper.
 */
export async function printPack(
  print: PackPrint,
  options: {
    anisotropy: number;
    detail: "full" | "reduced";
    back?: boolean;
    signal?: AbortSignal;
  },
): Promise<{
  front: SidePrint;
  back: SidePrint;
  tier: PackTier;
  dispose: () => void;
}> {
  const tier = print.tier ?? inferPackTier(print.kind);
  const spec = TIER_SPECS[tier];

  const [symbol, art] = await Promise.all([
    print.symbolUrl
      ? loadSymbol(print.symbolUrl, spec, options.signal).catch(
          (error: unknown) => {
            options.signal?.throwIfAborted();
            console.warn("Printing the pack without its set symbol.", error);
            return null;
          },
        )
      : Promise.resolve(null),
    print.artUrl ? loadArtImage(print.artUrl) : Promise.resolve(null),
  ]);
  options.signal?.throwIfAborted();

  const large = options.detail === "full" ? 1024 : 640;
  const small = options.detail === "full" ? 512 : 384;
  const make = (side: "front" | "back"): SidePrint => {
    const colorWidth = side === "front" ? large : small;
    const color = canvas(colorWidth);
    if (side === "front") {
      paintFront(color.context, print, tier, spec, symbol, art, color.scale);
    } else {
      paintBack(color.context, print, tier, spec, symbol, color.scale);
    }
    const relief = canvas(small);
    paintRelief(relief.context, print, side, symbol, relief.scale);
    reliefToNormals(
      relief.element,
      3.0,
      0.01,
      `${print.setName}:${side}:grain`,
    );
    const finish = canvas(small);
    paintFinish(
      finish.context,
      print,
      tier,
      spec,
      side,
      symbol,
      finish.scale,
    );
    return {
      color: texture(color.element, THREE.SRGBColorSpace, options.anisotropy),
      normal: texture(relief.element, THREE.NoColorSpace, options.anisotropy),
      finish: texture(finish.element, THREE.NoColorSpace, options.anisotropy),
    };
  };
  const front = make("front");
  const back = options.back === false ? front : make("back");
  return {
    front,
    back,
    tier,
    dispose: () => {
      for (const side of new Set([front, back])) {
        side.color.dispose();
        side.normal.dispose();
        side.finish.dispose();
      }
    },
  };
}

/** A soft round sprite for glows, light and shadow. */
export function softSprite(
  inner: string,
  outer: string,
  size = 128,
): THREE.CanvasTexture {
  const element = document.createElement("canvas");
  element.width = size;
  element.height = size;
  const context = element.getContext("2d");
  if (!context) throw new Error("A 2D canvas is needed for the pack's light.");
  const gradient = context.createRadialGradient(
    size / 2,
    size / 2,
    0,
    size / 2,
    size / 2,
    size / 2,
  );
  gradient.addColorStop(0, inner);
  gradient.addColorStop(1, outer);
  context.fillStyle = gradient;
  context.fillRect(0, 0, size, size);
  const map = new THREE.CanvasTexture(element);
  map.colorSpace = THREE.SRGBColorSpace;
  return map;
}

/** A tall soft ray, brightest at its base, for light leaving the pack. */
export function raySprite(): THREE.CanvasTexture {
  const element = document.createElement("canvas");
  element.width = 64;
  element.height = 256;
  const context = element.getContext("2d");
  if (!context) throw new Error("A 2D canvas is needed for the pack's light.");
  const across = context.createLinearGradient(0, 0, 64, 0);
  across.addColorStop(0, "rgba(255,255,255,0)");
  across.addColorStop(0.5, "rgba(255,255,255,1)");
  across.addColorStop(1, "rgba(255,255,255,0)");
  context.fillStyle = across;
  context.fillRect(0, 0, 64, 256);
  context.globalCompositeOperation = "destination-in";
  const along = context.createLinearGradient(0, 256, 0, 0);
  along.addColorStop(0, "rgba(0,0,0,1)");
  along.addColorStop(0.15, "rgba(0,0,0,0.85)");
  along.addColorStop(1, "rgba(0,0,0,0)");
  context.fillStyle = along;
  context.fillRect(0, 0, 64, 256);
  const map = new THREE.CanvasTexture(element);
  map.colorSpace = THREE.SRGBColorSpace;
  return map;
}
