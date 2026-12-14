/**
 * Unified 300-DPI (1062x1482) procedural SVG card frame renderer for Spellwake.
 *
 * Supports both full custom cards (`kind: "card_face"`) across all Spellwake layouts
 * (normal, transform, modal_dfc, adventure, split, planeswalker, saga) and compact
 * stack ability cards (`kind: "stack_trigger"`) using the exact same 1062x1482
 * M15-proportioned geometry and bundled 84 Scryfall vector mana/game symbols.
 */

import {
  CARD_FONT_FAMILIES,
  fitSingleLineFontSize,
  measureCardTextWidth,
  type CardFontRole,
} from "./card-font-metrics";
import { MEASURED_FRAME_GEOMETRY } from "./card-frame-geometry.generated";
import { lookupManaSymbolSvg } from "./mana-symbols";

export const CARD_WIDTH = 1062;
export const CARD_HEIGHT = 1482;

/**
 * Unified, layout-role-based MTG typography scale policy (zero per-card overrides).
 * Every layout selects a profile by its rules-box geometry class and shrinks cleanly
 * in 1px steps strictly when measured text overflows the measured frame cavity.
 */
const MTG_RULES_TYPOGRAPHY_PROFILES = {
  standard: { maxFontSize: 53, minFontSize: 22, padX: 3, padY: 14, lineHeightScale: 1.08 },
  retro: { maxFontSize: 54, minFontSize: 22, padX: 22, padY: 18, lineHeightScale: 1.08 },
  verticalColumn: { maxFontSize: 48, minFontSize: 23, padX: 12, padY: 14, lineHeightScale: 1.07 },
  compactBand: { maxFontSize: 48, minFontSize: 22, padX: 14, padY: 10, lineHeightScale: 1.06 },
  compactStrip: { maxFontSize: 46, minFontSize: 22, padX: 10, padY: 6, lineHeightScale: 1.05 },
  centeredDisplay: { maxFontSize: 56, minFontSize: 22, padX: 22, padY: 12, lineHeightScale: 1.12 },
  reminderBanner: { maxFontSize: 36, minFontSize: 26, lineHeightScale: 1.12 },
} as const;

/** Compute optical SVG baseline Y inside a vertically centered stat cavity. */
function opticalBaselineFromCenter(centerY: number, fontSize: number): number {
  return centerY + fontSize * 0.34;
}

export type CardFrameAccent =
  | "auto"
  | "W"
  | "U"
  | "B"
  | "R"
  | "G"
  | "gold"
  | "artifact"
  | "colorless"
  | "land";

export type CardLayoutKind =
  | "normal"
  | "transform"
  | "modal_dfc"
  | "adventure"
  | "omen"
  | "split"
  | "room"
  | "aftermath"
  | "flip"
  | "planeswalker"
  | "saga"
  | "class"
  | "case"
  | "mutate"
  | "prototype"
  | "leveler"
  | "station"
  | "token"
  | "emblem"
  | "meld"
  | "dungeon"
  | "plane"
  | "phenomenon"
  | "scheme"
  | "conspiracy";

/**
 * Resolve the effective visual face layout for a single face.
 * Allows mixed-layout Transform and Modal DFC cards (e.g. Saga // Creature,
 * Creature // Planeswalker, or double-faced Tokens) plus subtype/mechanic-driven
 * layouts (Class, Case, Room, Omen, Mutate, Prototype, Leveler, Aftermath, Flip,
 * Station/Spacecraft, Emblem, Token, Meld, Dungeon, Plane, Phenomenon, Scheme,
 * Conspiracy) to render each face with its authentic frame.
 */
export function resolveEffectiveFaceLayout(
  layout: CardLayoutKind,
  face: Pick<CardFaceRenderData, "typeLine"> &
    Partial<Pick<CardFaceRenderData, "oracleText" | "prototypeManaCost">>,
  secondaryFace?:
    | (Pick<CardFaceRenderData, "typeLine"> & Partial<Pick<CardFaceRenderData, "oracleText">>)
    | null,
): CardLayoutKind {
  const typeLower = face.typeLine.toLowerCase();
  const oracle = face.oracleText ?? "";
  const secTypeLower = secondaryFace?.typeLine.toLowerCase() ?? "";
  const secOracle = secondaryFace?.oracleText ?? "";
  if (layout === "split") {
    if (/\broom\b/.test(typeLower) || /\broom\b/.test(secTypeLower)) return "room";
    if (/^Aftermath\b/im.test(secOracle)) return "aftermath";
  }
  if (layout === "adventure" && /\bomen\b/.test(secTypeLower)) {
    return "omen";
  }
  if (layout === "transform" || layout === "modal_dfc") {
    if (/\bplaneswalker\b/.test(typeLower)) return "planeswalker";
    if (/\bsaga\b/.test(typeLower)) return "saga";
    if (/\bclass\b/.test(typeLower)) return "class";
    if (/\bcase\b/.test(typeLower)) return "case";
    if (/\bspacecraft\b/.test(typeLower)) return "station";
    if (/\bemblem\b/.test(typeLower)) return "emblem";
    if (/\btoken\b/.test(typeLower)) return "token";
  } else if (layout === "normal") {
    if (/\bdungeon\b/.test(typeLower)) return "dungeon";
    if (/^plane\b/.test(typeLower)) return "plane";
    if (/\bphenomenon\b/.test(typeLower)) return "phenomenon";
    if (/\bscheme\b/.test(typeLower)) return "scheme";
    if (/\bconspiracy\b/.test(typeLower)) return "conspiracy";
    if (/\bclass\b/.test(typeLower)) return "class";
    if (/\bcase\b/.test(typeLower)) return "case";
    if (/\bemblem\b/.test(typeLower)) return "emblem";
    if (/\btoken\b/.test(typeLower)) return "token";
    if (/\bspacecraft\b/.test(typeLower) || (/^Station\b/im.test(oracle) && /^\d+\+\s*\|/m.test(oracle))) {
      return "station";
    }
    if (/^LEVEL\s+\d+/im.test(oracle)) return "leveler";
    if (Boolean(face.prototypeManaCost?.trim()) || /^Prototype\s+\{/im.test(oracle)) {
      return "prototype";
    }
    if (/^Mutate\s+\{/im.test(oracle)) return "mutate";
  }
  return layout;
}

export type CardFrameStyle =
  | "modern"
  | "modern_2003"
  | "future_sight"
  | "textless"
  | "borderless"
  | "extended"
  | "retro"
  | "showcase"
  | "full_art";

export type CardFrameEffect =
  | "snow"
  | "miracle"
  | "devoid"
  | "companion"
  | "lesson"
  | "tombstone"
  | "universesbeyond"
  | "nyxtouched";

export type CardSecurityStamp = "auto" | "oval" | "triangle" | "acorn" | "heart" | "none";

export interface CardReverseFaceHint {
  typeLine: string;
  manaHint?: string | null | undefined;
  color?: string | null | undefined;
}

export type CardFrameBorder = "black" | "white" | "silver" | "gold";

export type CardRarityKind = "common" | "uncommon" | "rare" | "mythic";

export const DRAGONFIRE_PATH =
  "M12.4 1.6C14.8 5.2 19.2 8.4 19.2 13.8A7.2 7.2 0 1 1 4.8 13.8C4.8 10.2 6.9 7.3 8.8 5.4C8.9 7.5 9.9 8.7 11.1 9.2C10.5 6.4 11.2 3.8 12.4 1.6ZM12 11.8C10.4 13.4 9.5 14.9 9.5 16.4A2.5 2.5 0 0 0 14.5 16.4C14.5 14.8 13.4 13.3 12 11.8Z";

export const CARD_SHOWCASE_FAMILIES = [
  "memory", "fable", "ring", "dragon", "stronghold", "elemental", "panel", "archive", "invocation",
] as const;
export type CardShowcaseFamily = (typeof CARD_SHOWCASE_FAMILIES)[number];

export const CARD_WATERMARK_IDS = [
  "azorius",
  "bolt",
  "boros",
  "colorpie",
  "crest",
  "dimir",
  "dragon",
  "dungeons",
  "flame",
  "golgari",
  "gruul",
  "izzet",
  "mirran",
  "orzhov",
  "palm",
  "phyrexian",
  "planeswalker",
  "rakdos",
  "selesnya",
  "simic",
  "firenation",
  "kolaghan",
  "snowflake",
  "sphere",
] as const;

export type CardWatermarkId = (typeof CARD_WATERMARK_IDS)[number];

export interface CardCollectorMetadata {
  number?: string | null;
  total?: string | null;
  setCode?: string | null;
  language?: string | null;
  copyright?: string | null;
  copyrightIconUrl?: string | null;
}

export interface CardFaceRenderData {
  name: string;
  /** Optional Godzilla / Universes Beyond nickname printed in the main title bar with real `name` below. */
  flavorName?: string | null;
  manaCost?: string | null;
  typeLine: string;
  oracleText: string;
  flavorText?: string | null;
  power?: string | null;
  toughness?: string | null;
  loyalty?: string | null;
  defense?: string | null;
  prototypeManaCost?: string | null;
  prototypePower?: string | null;
  prototypeToughness?: string | null;
  /** Optional Transform front-face reverse P/T peek (e.g. "3/2" on Delver of Secrets). */
  backPowerToughness?: string | null;
  /** Optional MDFC bottom-left reverse-face hint pill (e.g. Land + "{T}: Add {W}."). */
  reverseFaceHint?: CardReverseFaceHint | null;
  colorIndicator?: string[] | null;
  artist?: string | null;
  artUrl?: string | null;
  /** Intrinsic width / height. The browser renderer measures uploads automatically. */
  artAspectRatio?: number;
  cropX?: number;
  cropY?: number;
  zoom?: number;
}

export type RectTuple = readonly [x: number, y: number, w: number, h: number];

/** Calibrated 1062x1482 coordinates & ink polarity for a composited raster MTG frame. */
export type CompositedFrameGeometry = {
  showcaseFamily?: CardShowcaseFamily;
  artRect: RectTuple;
  /** Printed illustration inside a larger transparent opening. */
  illustrationRect?: RectTuple;
  /** Frosted paper behind the translucent colorless M15 plate. */
  colorlessUnderlay?: boolean;
  artClipRadius: number;
  titleX: number;
  titleBaselineY: number;
  manaRightX: number;
  manaCenterY: number;
  manaSymbolSize: number;
  typeX: number;
  typeBaselineY: number;
  rarityCenterX: number;
  rarityCenterY: number;
  indicatorCenterX: number;
  indicatorCenterY: number;
  rulesRect: RectTuple;
  ptRect: RectTuple;
  ptTextCenter: readonly [x: number, y: number];
  loyaltyCenter: readonly [x: number, y: number];
  holoCenter: readonly [x: number, y: number];
  titleInk: string;
  typeInk: string;
  boxInk: string;
  flavorInk: string;
  ptInk: string;
  footerInk: string;
  footerMuted: string;
  isDarkBox: boolean;
  hasHeaderShadow: boolean;
  showHoloStamp: boolean;
  isRetroTypography: boolean;
};

export interface CardFaceFrameInput {
  kind: "card_face";
  layout: CardLayoutKind;
  rarity: CardRarityKind;
  frameAccent?: CardFrameAccent;
  /** Manual color of the other half on a single-sided, two-part card. */
  secondaryFrameAccent?: CardFrameAccent;
  frameStyle?: CardFrameStyle;
  showcaseFamily?: CardShowcaseFamily | null;
  borderColor?: CardFrameBorder;
  /** Optional authentic MTG frame treatments & overlays (Snow, Miracle, Devoid, Companion, Lesson, Tombstone, UB). */
  frameEffects?: readonly (CardFrameEffect | "enchantment")[] | null;
  /** Optional security stamp override ("auto" | "oval" | "triangle" | "acorn" | "heart" | "none"). */
  securityStamp?: CardSecurityStamp | null;
  face: CardFaceRenderData;
  secondaryFace?: CardFaceRenderData | null;
  faceIndex?: 0 | 1;
  collectorNote?: string | null;
  /** Structured MTG M15/Retro collector metadata (auto-parsed from `collectorNote` if omitted). */
  collector?: CardCollectorMetadata | null;
  /** Optional subtle monochrome rules-box watermark ID from `CARD_WATERMARK_IDS`. */
  watermark?: CardWatermarkId | string | null;
  /** Optional 24x24 SVG path for a custom set symbol (tinted by card rarity). */
  setSymbolPath?: string | null;
  /** Optional uploaded custom set icon data URL rendered on the type bar. */
  setSymbolUrl?: string | null;
  /** Optional pre-composited raster material texture data URL for the card frame body. */
  frameTextureUrl?: string | null;
  /** Optional subtle parchment/linen texture data URL layered onto light rules boxes. */
  rulesTextureUrl?: string | null;
  /** Optional pre-composited 1062x1482 transparent-art raster MTG frame PNG data URL. */
  compositedFrameUrl?: string | null;
  /** Calibrated geometry matching `compositedFrameUrl` (produced by `resolveCardFrameSpec`). */
  compositedFrameGeometry?: CompositedFrameGeometry | null;
  /** Optional inline `@font-face` CSS injected into `<defs><style>` for SVG-in-`<img>` rasterization. */
  embeddedFontCss?: string | null;
  /** Optional suffix for unique SVG `<defs>` IDs when multiple cards render in one DOM. */
  idPrefix?: string;
}

export interface StackTriggerFrameInput {
  kind: "stack_trigger";
  name: string;
  typeLabel: string;
  effect: string;
  artUrl?: string | null;
  /**
   * Whether `artUrl` is already cropped artwork (`"art"`, default) or a full
   * 5:7 printed card face scan (`"full_card"`) that should be cropped into the
   * standard Magic artwork window.
   */
  artSourceKind?: "art" | "full_card";
  illustrated?: boolean;
  frameAccent?: CardFrameAccent;
  /** Optional inline `@font-face` CSS injected into `<defs><style>` for SVG-in-`<img>` rasterization. */
  embeddedFontCss?: string | null;
  idPrefix?: string;
}

export type CardFrameRenderInput = CardFaceFrameInput | StackTriggerFrameInput;

export interface FramePalette {
  key: string;
  frameTop: string;
  frameBottom: string;
  pinlineStart: string;
  pinlineEnd: string;
  titleFill: string;
  titleStroke: string;
  titleInk: string;
  boxFill: string;
  boxAltFill: string;
  boxInk: string;
  ptFill: string;
  ptInk: string;
  accentGlow: string;
}

const PALETTES: Record<Exclude<CardFrameAccent, "auto">, FramePalette> = {
  W: {
    key: "W",
    frameTop: "#d6ccb4",
    frameBottom: "#b8a885",
    pinlineStart: "#e0d7c1",
    pinlineEnd: "#b39d70",
    titleFill: "#dfd8c8",
    titleStroke: "#a48f67",
    titleInk: "#171410",
    boxFill: "#e3dccd",
    boxAltFill: "#d5ccb8",
    boxInk: "#161411",
    ptFill: "#d7ccb4",
    ptInk: "#15130f",
    accentGlow: "#dfd0a4",
  },
  U: {
    key: "U",
    frameTop: "#1c466b",
    frameBottom: "#10263d",
    pinlineStart: "#4b8ec2",
    pinlineEnd: "#205988",
    titleFill: "#b9cde0",
    titleStroke: "#3f79ab",
    titleInk: "#0e1720",
    boxFill: "#c8d7e4",
    boxAltFill: "#b8cad9",
    boxInk: "#0f1720",
    ptFill: "#b4c8da",
    ptInk: "#0e1720",
    accentGlow: "#5ea1d4",
  },
  B: {
    key: "B",
    frameTop: "#2d2832",
    frameBottom: "#16131a",
    pinlineStart: "#776b82",
    pinlineEnd: "#423a4a",
    titleFill: "#bcb6c2",
    titleStroke: "#5e5469",
    titleInk: "#141118",
    boxFill: "#c8c3ce",
    boxAltFill: "#b8b2be",
    boxInk: "#151218",
    ptFill: "#b5aebc",
    ptInk: "#141118",
    accentGlow: "#8f809e",
  },
  R: {
    key: "R",
    frameTop: "#6e2619",
    frameBottom: "#3a120c",
    pinlineStart: "#c85d3f",
    pinlineEnd: "#872d1a",
    titleFill: "#d8bfb5",
    titleStroke: "#aa4e34",
    titleInk: "#1b0d09",
    boxFill: "#dec9c0",
    boxAltFill: "#d0b8ae",
    boxInk: "#1a0e0a",
    ptFill: "#d2b8ad",
    ptInk: "#1b0d09",
    accentGlow: "#d4714e",
  },
  G: {
    key: "G",
    frameTop: "#1d4a2d",
    frameBottom: "#0f2918",
    pinlineStart: "#4d9462",
    pinlineEnd: "#225e36",
    titleFill: "#bccfc1",
    titleStroke: "#3b7a50",
    titleInk: "#0d1a11",
    boxFill: "#c8d8cc",
    boxAltFill: "#b8cbbd",
    boxInk: "#0e1911",
    ptFill: "#b5cab9",
    ptInk: "#0d1a11",
    accentGlow: "#63ab78",
  },
  gold: {
    key: "gold",
    frameTop: "#7d612d",
    frameBottom: "#423011",
    pinlineStart: "#cfb065",
    pinlineEnd: "#96722f",
    titleFill: "#d7c9a6",
    titleStroke: "#b29048",
    titleInk: "#1b1509",
    boxFill: "#ded2b6",
    boxAltFill: "#d1c2a0",
    boxInk: "#19140a",
    ptFill: "#d1bf96",
    ptInk: "#1b1509",
    accentGlow: "#dbc07a",
  },
  artifact: {
    key: "artifact",
    frameTop: "#55616b",
    frameBottom: "#2e363d",
    pinlineStart: "#9faeb9",
    pinlineEnd: "#60707c",
    titleFill: "#c4cdd4",
    titleStroke: "#7d8d9a",
    titleInk: "#12171b",
    boxFill: "#cfd6dc",
    boxAltFill: "#c0c9d0",
    boxInk: "#13171b",
    ptFill: "#bdc7cf",
    ptInk: "#12171b",
    accentGlow: "#abbdca",
  },
  colorless: {
    key: "colorless",
    frameTop: "#30353e",
    frameBottom: "#181c23",
    pinlineStart: "#8893a2",
    pinlineEnd: "#515967",
    titleFill: "#c4cad3",
    titleStroke: "#737d8c",
    titleInk: "#11151b",
    boxFill: "#cfd4dc",
    boxAltFill: "#c0c6d0",
    boxInk: "#12161c",
    ptFill: "#bcc3ce",
    ptInk: "#11151b",
    accentGlow: "#9faabb",
  },
  land: {
    key: "land",
    frameTop: "#5e503e",
    frameBottom: "#332a1f",
    pinlineStart: "#ae997b",
    pinlineEnd: "#6e5b43",
    titleFill: "#d2c8b8",
    titleStroke: "#927e62",
    titleInk: "#1a150f",
    boxFill: "#dad1c4",
    boxAltFill: "#ccc1b1",
    boxInk: "#1a150f",
    ptFill: "#ccc0ad",
    ptInk: "#1a150f",
    accentGlow: "#c0ab89",
  },
};

const COLOR_HEX: Record<string, string> = {
  W: "#f2e7c9",
  U: "#4795d1",
  B: "#6e617c",
  R: "#d65d3f",
  G: "#43945f",
};

const RARITY_STYLES: Record<CardRarityKind, { fill: string; stroke: string; glint: string }> = {
  common: { fill: "#1b1d22", stroke: "#d9dde4", glint: "#525864" },
  uncommon: { fill: "#8b9db0", stroke: "#181d22", glint: "#dde7f0" },
  rare: { fill: "#c99f3c", stroke: "#1c1506", glint: "#f8e29b" },
  mythic: { fill: "#d45420", stroke: "#220a03", glint: "#f7a44a" },
};

export function extractColorsFromFace(face: CardFaceRenderData): Array<"W" | "U" | "B" | "R" | "G"> {
  const found = new Set<"W" | "U" | "B" | "R" | "G">();
  if (face.colorIndicator && face.colorIndicator.length > 0) {
    for (const c of face.colorIndicator) {
      if (c === "W" || c === "U" || c === "B" || c === "R" || c === "G") {
        found.add(c);
      }
    }
  }
  const mana = face.manaCost ?? "";
  const regex = /\{([^}]+)\}/g;
  let match: RegExpExecArray | null;
  while ((match = regex.exec(mana)) !== null) {
    const token = (match[1] ?? "").toUpperCase();
    for (const part of token.split("/")) {
      if (part === "W" || part === "U" || part === "B" || part === "R" || part === "G") {
        found.add(part);
      }
    }
  }
  return (["W", "U", "B", "R", "G"] as const).filter((c) => found.has(c));
}

export function resolveFramePalette(
  face: CardFaceRenderData,
  frameAccent: CardFrameAccent = "auto",
): FramePalette {
  if (frameAccent !== "auto") {
    return PALETTES[frameAccent];
  }
  const typeLower = face.typeLine.toLowerCase();
  if (typeLower.includes("land")) {
    return PALETTES.land;
  }
  const colors = extractColorsFromFace(face);
  const c0 = colors[0];
  const c1 = colors[1];
  if (colors.length === 1 && c0) {
    return PALETTES[c0];
  }
  if (colors.length === 2 && c0 && c1) {
    const base = PALETTES.gold;
    return {
      ...base,
      key: `${c0}${c1}`,
      frameTop: PALETTES[c0].frameTop,
      frameBottom: PALETTES[c1].frameBottom,
      pinlineStart: COLOR_HEX[c0] ?? base.pinlineStart,
      pinlineEnd: COLOR_HEX[c1] ?? base.pinlineEnd,
    };
  }
  if (colors.length >= 3) {
    return PALETTES.gold;
  }
  if (typeLower.includes("artifact")) {
    return PALETTES.artifact;
  }
  return PALETTES.colorless;
}

export function escapeXml(raw: string): string {
  return raw
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&apos;");
}

/** Parse a mana cost string like `{2}{U}{R}` into an array of canonical tokens. */
export function parseManaTokens(manaCost: string | null | undefined): string[] {
  if (!manaCost) return [];
  const tokens: string[] = [];
  const regex = /\{([^}]+)\}/g;
  let match: RegExpExecArray | null;
  while ((match = regex.exec(manaCost)) !== null) {
    tokens.push(`{${(match[1] ?? "").trim().toUpperCase()}}`);
  }
  return tokens;
}

/** Embed a Scryfall symbol SVG scaled cleanly to `size` px at `(x, y)`. */
function renderInlineSymbol(token: string, x: number, y: number, size: number, shadow = false): string {
  const rawSvg = lookupManaSymbolSvg(token);
  if (!rawSvg) {
    const label = escapeXml(token.replace(/[{}]/g, ""));
    return `<g transform="translate(${x.toFixed(1)},${y.toFixed(1)})">
      <circle cx="${(size / 2).toFixed(1)}" cy="${(size / 2).toFixed(1)}" r="${(size / 2).toFixed(1)}" fill="#cac5c0" stroke="#181512" stroke-width="1.8"/>
      <text x="${(size / 2).toFixed(1)}" y="${(size * 0.72).toFixed(1)}" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${(size * 0.62).toFixed(1)}" fill="#14110f">${label}</text>
    </g>`;
  }
  const inner = rawSvg
    .replace(/^<svg[^>]*>/i, "")
    .replace(/<\/svg>\s*$/i, "");
  const viewBoxMatch = /viewBox=["']([^"']+)["']/i.exec(rawSvg);
  const viewBox = viewBoxMatch?.[1] ?? "0 0 100 100";
  const vbParts = viewBox.trim().split(/\s+/).map(Number);
  const isSquareCircle =
    vbParts.length === 4 &&
    Number.isFinite(vbParts[2]) &&
    Number.isFinite(vbParts[3]) &&
    Math.abs((vbParts[2] ?? 0) - (vbParts[3] ?? 0)) < 1;
  const shadowCircle = shadow
    ? `<circle cx="${(x + size / 2 - 2).toFixed(1)}" cy="${(y + size / 2 + 3).toFixed(1)}" r="${(size / 2).toFixed(1)}" fill="rgba(0,0,0,0.75)"/>`
    : "";
  // Subtle crisp rim on inline rules-text symbols so light gray generic/colorless circles
  // ({15}, {C}, {T}) remain clearly defined against light gray Artifact & Colorless text boxes.
  const inlineRim =
    !shadow && isSquareCircle
      ? `<circle cx="${(x + size / 2).toFixed(1)}" cy="${(y + size / 2).toFixed(1)}" r="${(size / 2 - 0.5).toFixed(1)}" fill="none" stroke="rgba(13,15,15,0.28)" stroke-width="1.2"/>`
      : "";
  return `${shadowCircle}<svg x="${x.toFixed(1)}" y="${y.toFixed(1)}" width="${size.toFixed(1)}" height="${size.toFixed(1)}" viewBox="${viewBox}">${inner}</svg>${inlineRim}`;
}

/** Render right-aligned mana cost symbols inside the header bar. */
function renderManaCostBar(
  manaCost: string | null | undefined,
  rightX: number,
  centerY: number,
  symbolSize = 49,
  gap = 4,
): { svg: string; totalWidth: number } {
  const tokens = parseManaTokens(manaCost);
  if (tokens.length === 0) return { svg: "", totalWidth: 0 };
  const totalWidth = tokens.length * symbolSize + Math.max(0, tokens.length - 1) * gap;
  let cursor = rightX - totalWidth;
  const parts: string[] = [];
  for (const tok of tokens) {
    parts.push(renderInlineSymbol(tok, cursor, centerY - symbolSize / 2, symbolSize, true));
    cursor += symbolSize + gap;
  }
  return { svg: parts.join(""), totalWidth };
}

interface TextSegment {
  kind: "text" | "symbol";
  value: string;
  bold?: boolean;
  italic?: boolean;
}

function splitSymbols(
  text: string,
  bold: boolean,
  italic: boolean,
): TextSegment[] {
  const out: TextSegment[] = [];
  const regex = /(\{[^}]+\})/g;
  let lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = regex.exec(text)) !== null) {
    if (match.index > lastIndex) {
      out.push({
        kind: "text",
        value: text.slice(lastIndex, match.index),
        ...(bold ? { bold: true } : {}),
        ...(italic ? { italic: true } : {}),
      });
    }
    out.push({ kind: "symbol", value: match[1] ?? "" });
    lastIndex = match.index + match[0].length;
  }
  if (lastIndex < text.length) {
    out.push({
      kind: "text",
      value: text.slice(lastIndex),
      ...(bold ? { bold: true } : {}),
      ...(italic ? { italic: true } : {}),
    });
  }
  return out;
}

/** Split plain text segments to auto-italicize MTG parenthetical reminder text `(...)`. */
function splitReminderAndSymbols(
  text: string,
  bold: boolean,
  italic: boolean,
): TextSegment[] {
  if (italic) {
    return splitSymbols(text, bold, true);
  }
  const out: TextSegment[] = [];
  const parenRe = /(\([^()\n]+\))/g;
  let lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = parenRe.exec(text)) !== null) {
    if (match.index > lastIndex) {
      out.push(...splitSymbols(text.slice(lastIndex, match.index), bold, false));
    }
    out.push(...splitSymbols(match[1] ?? "", bold, true));
    lastIndex = match.index + match[0].length;
  }
  if (lastIndex < text.length) {
    out.push(...splitSymbols(text.slice(lastIndex), bold, false));
  }
  return out;
}

function tokenizeRichLine(line: string): TextSegment[] {
  const segments: TextSegment[] = [];
  // Supports ***bold italic***, **bold**, *italic*, auto-italic (...) reminder text,
  // and {SYMBOL} tokens while leaving literal P/T notation like */* untouched.
  const regex =
    /\*\*\*([^*\n]+?)\*\*\*|\*\*([^*\n]+?)\*\*|\*(?!\/)([^*\n]+?)(?<!\/)\*/g;
  let lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = regex.exec(line)) !== null) {
    if (match.index > lastIndex) {
      segments.push(
        ...splitReminderAndSymbols(line.slice(lastIndex, match.index), false, false),
      );
    }
    if (match[1] !== undefined) {
      segments.push(...splitSymbols(match[1], true, true));
    } else if (match[2] !== undefined) {
      segments.push(...splitSymbols(match[2], true, false));
    } else if (match[3] !== undefined) {
      segments.push(...splitSymbols(match[3], false, true));
    }
    lastIndex = match.index + match[0].length;
  }
  if (lastIndex < line.length) {
    segments.push(...splitReminderAndSymbols(line.slice(lastIndex), false, false));
  }
  return segments;
}

interface WrappedLine {
  segments: TextSegment[];
  italic?: boolean;
}

function segmentFontRole(seg: TextSegment, lineItalic: boolean): CardFontRole {
  if (lineItalic || seg.italic) return "bodyItalic";
  if (seg.bold) return "bodyBold";
  return "body";
}

function measureLineWidth(
  segments: readonly TextSegment[],
  fontSize: number,
  lineItalic: boolean,
): number {
  const symbolAdvance = fontSize * 0.86 + 3.5;
  let total = 0;
  for (let i = 0; i < segments.length; i += 1) {
    const seg = segments[i]!;
    if (seg.kind === "symbol") {
      const prev = segments[i - 1];
      if (prev && prev.kind === "text" && !prev.value.endsWith(" ") && !prev.value.endsWith("(")) {
        total += 2.5;
      }
      total += symbolAdvance;
    } else {
      total += measureCardTextWidth(seg.value, fontSize, segmentFontRole(seg, lineItalic));
    }
  }
  return total;
}

function wrapParagraph(text: string, maxWidth: number, fontSize: number, italic = false): WrappedLine[] {
  const symbolW = fontSize * 0.86 + 4.5;
  const tokens: TextSegment[] = [];
  for (const seg of tokenizeRichLine(text)) {
    if (seg.kind === "symbol") {
      tokens.push(seg);
    } else {
      // Keep short keyword actions and their count on the same line.
      const words = seg.value.match(/(?:scry|surveil|discover) \d+\S*|\S+|\s+/gi) ?? [];
      for (const w of words) {
        if (w.length > 0) {
          tokens.push({
            kind: "text",
            value: w,
            ...(seg.bold ? { bold: true } : {}),
            ...(seg.italic ? { italic: true } : {}),
          });
        }
      }
    }
  }

  const lines: WrappedLine[] = [];
  let current: TextSegment[] = [];
  let width = 0;

  for (const tok of tokens) {
    const isSpace = tok.kind === "text" && /^\s+$/.test(tok.value);
    const tokW =
      tok.kind === "symbol"
        ? symbolW
        : measureCardTextWidth(tok.value, fontSize, segmentFontRole(tok, italic));
    if (current.length > 0 && width + tokW > maxWidth && !isSpace) {
      // Trim trailing whitespace token before flushing wrapped line
      while (
        current.length > 0 &&
        current[current.length - 1]?.kind === "text" &&
        /^\s+$/.test(current[current.length - 1]!.value)
      ) {
        current.pop();
      }
      lines.push({ segments: current, italic });
      current = [];
      width = 0;
    }
    if (current.length === 0 && isSpace) {
      continue;
    }
    current.push(tok);
    width += tokW;
  }
  if (current.length > 0) {
    while (
      current.length > 0 &&
      current[current.length - 1]?.kind === "text" &&
      /^\s+$/.test(current[current.length - 1]!.value)
    ) {
      current.pop();
    }
    if (current.length > 0) {
      lines.push({ segments: current, italic });
    }
  }
  return lines;
}

function coalesceLineSegments(segments: TextSegment[]): TextSegment[] {
  const merged: TextSegment[] = [];
  for (const seg of segments) {
    const prev = merged[merged.length - 1];
    if (
      seg.kind === "text" &&
      prev?.kind === "text" &&
      Boolean(seg.bold) === Boolean(prev.bold) &&
      Boolean(seg.italic) === Boolean(prev.italic)
    ) {
      prev.value += seg.value;
    } else {
      merged.push({ ...seg });
    }
  }
  return merged;
}

function renderWrappedRichLines(
  lines: WrappedLine[],
  startX: number,
  startY: number,
  fontSize: number,
  lineHeight: number,
  fill: string,
  centerX?: number,
): string {
  const symbolSize = fontSize * 0.84;
  const out: string[] = [];

  lines.forEach((line, idx) => {
    const baselineY = startY + idx * lineHeight;
    const merged = coalesceLineSegments(line.segments);
    const lineItalic = Boolean(line.italic);
    let cursorX = startX;
    if (centerX !== undefined) {
      let lineW = 0;
      for (let k = 0; k < merged.length; k += 1) {
        const seg = merged[k]!;
        if (seg.kind === "symbol") {
          const prev = merged[k - 1];
          if (
            prev &&
            prev.kind === "text" &&
            !prev.value.endsWith(" ") &&
            !prev.value.endsWith("(") &&
            !prev.value.endsWith("{")
          ) {
            lineW += 2.5;
          }
          lineW += symbolSize + 3.5;
        } else {
          lineW += measureCardTextWidth(
            seg.value,
            fontSize,
            segmentFontRole(seg, lineItalic),
          );
        }
      }
      cursorX = centerX - lineW / 2;
    }

    // Batch contiguous text segments into a single <text> with <tspan> children
    // so the browser preserves real kerning and ligatures; split only across inline {SYMBOL} embeds.
    let i = 0;
    while (i < merged.length) {
      const seg = merged[i]!;
      if (seg.kind === "symbol") {
        const prev = merged[i - 1];
        if (
          prev &&
          prev.kind === "text" &&
          !prev.value.endsWith(" ") &&
          !prev.value.endsWith("(") &&
          !prev.value.endsWith("{")
        ) {
          cursorX += 2.5;
        }
        out.push(
          renderInlineSymbol(
            seg.value,
            cursorX,
            baselineY - symbolSize * 0.78,
            symbolSize,
            false,
          ),
        );
        cursorX += symbolSize + 3.5;
        i += 1;
      } else {
        const tspans: string[] = [];
        let runWidth = 0;
        while (i < merged.length && merged[i]!.kind === "text") {
          const tseg = merged[i]!;
          const isItal = lineItalic || Boolean(tseg.italic);
          const fontStyle = isItal ? ' font-style="italic"' : "";
          const fontWeight = tseg.bold ? ' font-weight="700"' : "";
          tspans.push(`<tspan${fontStyle}${fontWeight}>${escapeXml(tseg.value)}</tspan>`);
          runWidth += measureCardTextWidth(
            tseg.value,
            fontSize,
            segmentFontRole(tseg, lineItalic),
          );
          i += 1;
        }
        out.push(
          `<text x="${cursorX.toFixed(1)}" y="${baselineY.toFixed(1)}" font-family="${CARD_FONT_FAMILIES.body}" font-size="${fontSize.toFixed(1)}" fill="${fill}" xml:space="preserve">${tspans.join("")}</text>`,
        );
        cursorX += runWidth;
      }
    }
  });
  return out.join("");
}

function renderColorIndicatorDot(colors: string[] | null | undefined, cx: number, cy: number, r: number): string {
  if (!colors || colors.length === 0) return "";
  const valid = colors.filter((c) => c in COLOR_HEX);
  if (valid.length === 0) return "";
  const firstColor = valid[0];
  if (valid.length === 1 && firstColor) {
    return `<circle cx="${cx}" cy="${cy}" r="${r}" fill="${COLOR_HEX[firstColor] ?? "#888"}" stroke="#1a1714" stroke-width="2.5"/>`;
  }
  const slices: string[] = [];
  const step = (Math.PI * 2) / valid.length;
  valid.forEach((c, idx) => {
    const a0 = -Math.PI / 2 + idx * step;
    const a1 = a0 + step;
    const x0 = cx + r * Math.cos(a0);
    const y0 = cy + r * Math.sin(a0);
    const x1 = cx + r * Math.cos(a1);
    const y1 = cy + r * Math.sin(a1);
    const largeArc = step > Math.PI ? 1 : 0;
    slices.push(
      `<path d="M ${cx} ${cy} L ${x0.toFixed(2)} ${y0.toFixed(2)} A ${r} ${r} 0 ${largeArc} 1 ${x1.toFixed(2)} ${y1.toFixed(2)} Z" fill="${COLOR_HEX[c]}"/>`,
    );
  });
  return `<g>${slices.join("")}<circle cx="${cx}" cy="${cy}" r="${r}" fill="none" stroke="#1a1714" stroke-width="2.5"/></g>`;
}

function renderRarityEmblem(
  rarity: CardRarityKind,
  cx: number,
  cy: number,
  setSymbolPath?: string | null,
  setSymbolUrl?: string | null,
  idPrefix = "swcard",
  scale = 1,
): string {
  const st = RARITY_STYLES[rarity];
  const gradId = `${idPrefix}-rarity-grad`;
  const size = 50 * scale;
  const half = size / 2;
  const rarityGrad = `<linearGradient id="${gradId}" x1="0%" y1="0%" x2="100%" y2="100%">
    <stop offset="0%" stop-color="${st.glint}"/>
    <stop offset="52%" stop-color="${st.fill}"/>
    <stop offset="100%" stop-color="${rarity === "common" ? "#0e1014" : st.fill}"/>
  </linearGradient>`;
  if (setSymbolUrl) {
    const maskId = `${idPrefix}-set-mask`;
    // Set symbols are often wider than they are tall. Keep the type
    // line height fixed and let the source viewBox determine the width.
    const width = 76 * scale;
    const x = cx - width / 2;
    const y = cy - half;
    return `<g>
      <defs>
        ${rarityGrad}
        <filter id="${maskId}-keyline" x="-15%" y="-15%" width="130%" height="130%">
          <feMorphology in="SourceAlpha" operator="dilate" radius="2" result="outline"/>
          <feFlood flood-color="${st.stroke}"/>
          <feComposite in2="outline" operator="in"/>
          <feMerge><feMergeNode/><feMergeNode in="SourceGraphic"/></feMerge>
        </filter>
        <mask id="${maskId}" mask-type="alpha" maskUnits="userSpaceOnUse" x="${x.toFixed(1)}" y="${y.toFixed(1)}" width="${width.toFixed(1)}" height="${size.toFixed(1)}">
          <image href="${escapeXml(setSymbolUrl)}" x="${x.toFixed(1)}" y="${y.toFixed(1)}" width="${width.toFixed(1)}" height="${size.toFixed(1)}" preserveAspectRatio="xMidYMid meet"/>
        </mask>
      </defs>
      <g filter="url(#${maskId}-keyline)"><rect x="${x.toFixed(1)}" y="${y.toFixed(1)}" width="${width.toFixed(1)}" height="${size.toFixed(1)}" fill="url(#${gradId})" mask="url(#${maskId})"/></g>
    </g>`;
  }
  if (setSymbolPath) {
    const pathScale = size / 24;
    return `<g>
      <defs>${rarityGrad}</defs>
      <g transform="translate(${(cx - half).toFixed(1)},${(cy - half).toFixed(1)}) scale(${pathScale.toFixed(4)})">
        <path d="${setSymbolPath}" fill="url(#${gradId})" fill-rule="evenodd" stroke="${st.stroke}" stroke-width="1.35" stroke-linejoin="round"/>
      </g>
    </g>`;
  }
  return `<g transform="translate(${cx.toFixed(1)},${cy.toFixed(1)}) scale(${scale.toFixed(3)})">
    <path d="M 0 -25 L 19 -7 L 13 23 L 0 15 L -13 23 L -19 -7 Z" fill="${st.fill}" stroke="${st.stroke}" stroke-width="3.2" stroke-linejoin="round"/>
    <path d="M 0 -16 L 9 -5 L 0 10 L -9 -5 Z" fill="${st.glint}" opacity="0.65"/>
  </g>`;
}

/**
 * Align the actual illustration first. For a landscape crop, continue only
 * its edges under translucent bars instead of zooming away the composition.
 * A portrait upload on a full-bleed plate fills the canvas in one pass.
 */
function renderBleedArt(
  face: CardFaceRenderData,
  palette: FramePalette,
  clipId: string,
  walker: boolean,
  extended: boolean,
): string {
  const aspect = face.artAspectRatio ?? (walker || extended ? 1.6 : 1.37);
  if (!extended && aspect <= 1) {
    return renderArtWindow(face.artUrl, 0, 0, CARD_WIDTH, CARD_HEIGHT, face.cropX ?? 0, face.cropY ?? 0, face.zoom ?? 1, palette, clipId);
  }

  const wide = walker || aspect >= 1.5;
  const x = wide ? 0 : 85;
  const y = walker ? 151 : extended && wide ? 173 : 170;
  const w = CARD_WIDTH - 2 * x;
  const h = walker ? 666 : wide ? 656 : 651;
  return renderRegisteredArt(face, palette, clipId, [x, y, w, h], "soft");
}

/** Keep the printed crop at its measured scale. The plate can also expose
 * narrow strips of art outside that crop, behind the title or rules. */
function renderRegisteredArt(
  face: CardFaceRenderData,
  palette: FramePalette,
  clipId: string,
  [x, y, w, h]: RectTuple,
  edge: "reflect" | "soft" | "extend" = "reflect",
): string {
  const softenBleed = edge === "soft";
  const source = `${clipId}-source`;
  const tiles = `${clipId}-strip`;
  const windowId = `${clipId}-center`;
  // Land openings extend below the center medallion on both sides.
  // Continue the bottom eighth of the image through those notches.
  const footY = Math.round(y + h * 7 / 8);
  const bottomEdge = edge === "extend"
    ? `<clipPath id="${clipId}-foot"><rect y="${footY}" width="${CARD_WIDTH}" height="${h / 4}"/></clipPath>
       <g clip-path="url(#${clipId}-foot)"><use href="#${tiles}" transform="translate(0,${footY}) scale(1,1.6) translate(0,${-footY})"/></g>`
    : `<use href="#${tiles}" transform="translate(0,${3 * (y + h)}) scale(1,-2)"/>`;
  // Reflect a narrow strip on each side. Reuse the same clipped image so
  // uploaded art, zoom and pan are identical across every seam.
  return `<g clip-path="url(#${clipId})">
    <clipPath id="${windowId}"><rect x="${x}" y="${y}" width="${w}" height="${h}"/></clipPath>
    ${softenBleed ? `<filter id="${clipId}-bleed" x="0" y="0" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" filterUnits="userSpaceOnUse">
      <feGaussianBlur stdDeviation="6"/>
    </filter>
    <g filter="url(#${clipId}-bleed)">` : ""}
    <g id="${tiles}">
      <g id="${source}">${renderArtWindow(face.artUrl, x, y, w, h, face.cropX ?? 0, face.cropY ?? 0, face.zoom ?? 1, palette, windowId)}</g>
      ${x ? `<use href="#${source}" transform="translate(${3*x},0) scale(-2,1)"/>
             <use href="#${source}" transform="translate(${3*(x+w)},0) scale(-2,1)"/>` : ""}
    </g>
    <use href="#${tiles}" transform="translate(0,${3*y}) scale(1,-2)"/>
    ${bottomEdge}
    ${softenBleed ? `</g><use href="#${source}"/>` : ""}
  </g>`;
}

function renderArtWindow(
  artUrl: string | null | undefined,
  x: number,
  y: number,
  w: number,
  h: number,
  cropX: number,
  cropY: number,
  zoom: number,
  palette: FramePalette,
  clipId: string,
  splitHalf?: "left" | "right",
): string {
  const safeZoom = Math.max(0.5, Math.min(4, Number.isFinite(zoom) ? zoom : 1));
  const safeCx = Math.max(-1, Math.min(1, Number.isFinite(cropX) ? cropX : 0));
  const safeCy = Math.max(-1, Math.min(1, Number.isFinite(cropY) ? cropY : 0));

  if (artUrl && artUrl.trim().length > 0) {
    // Allow smooth drag-to-pan even at default zoom = 1 by giving panned images a subtle bleed margin.
    const isPanned = Math.abs(safeCx) > 0.001 || Math.abs(safeCy) > 0.001;
    const effectiveZoom = isPanned ? Math.max(safeZoom, 1.2) : safeZoom;
    if (splitHalf) {
      const scaledW = w * 2 * effectiveZoom;
      const scaledH = h * effectiveZoom;
      const halfW = scaledW / 2;
      const imgX =
        splitHalf === "left"
          ? x + (w - halfW) * ((safeCx + 1) / 2)
          : x - halfW + (w - halfW) * ((safeCx + 1) / 2);
      const imgY = y + (h - scaledH) * ((safeCy + 1) / 2);
      return `<g clip-path="url(#${clipId})">
        <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="#0d1117"/>
        <image href="${escapeXml(artUrl)}" x="${imgX.toFixed(1)}" y="${imgY.toFixed(1)}" width="${scaledW.toFixed(1)}" height="${scaledH.toFixed(1)}" preserveAspectRatio="xMidYMid slice"/>
      </g>`;
    }
    const scaledW = w * effectiveZoom;
    const scaledH = h * effectiveZoom;
    const imgX = x + (w - scaledW) * ((safeCx + 1) / 2);
    const imgY = y + (h - scaledH) * ((safeCy + 1) / 2);
    return `<g clip-path="url(#${clipId})">
      <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="#0d1117"/>
      <image href="${escapeXml(artUrl)}" x="${imgX.toFixed(1)}" y="${imgY.toFixed(1)}" width="${scaledW.toFixed(1)}" height="${scaledH.toFixed(1)}" preserveAspectRatio="xMidYMid slice"/>
    </g>`;
  }

  // Quiet obsidian placeholder crest when no artwork has been uploaded yet.
  const midX = x + w / 2;
  const midY = y + h / 2;
  return `<g clip-path="url(#${clipId})">
    <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="#10151e"/>
    <radialGradient id="${clipId}-bg" cx="50%" cy="42%" r="65%">
      <stop offset="0%" stop-color="${palette.pinlineStart}" stop-opacity="0.28"/>
      <stop offset="62%" stop-color="${palette.frameTop}" stop-opacity="0.16"/>
      <stop offset="100%" stop-color="#0b0e14" stop-opacity="0.96"/>
    </radialGradient>
    <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="url(#${clipId}-bg)"/>
    <circle cx="${midX}" cy="${midY}" r="${Math.min(w, h) * 0.31}" fill="none" stroke="${palette.accentGlow}" stroke-opacity="0.22" stroke-width="2"/>
    <circle cx="${midX}" cy="${midY}" r="${Math.min(w, h) * 0.22}" fill="none" stroke="${palette.accentGlow}" stroke-opacity="0.14" stroke-width="1.5" stroke-dasharray="8 8"/>
    <path d="M ${midX} ${midY - 88} L ${midX + 62} ${midY} L ${midX} ${midY + 88} L ${midX - 62} ${midY} Z" fill="none" stroke="${palette.accentGlow}" stroke-opacity="0.3" stroke-width="2.5"/>
  </g>`;
}

function renderDfcBadge(layout: CardLayoutKind, faceIndex: 0 | 1, cy = 113): string {
  if (layout !== "transform" && layout !== "modal_dfc") return "";
  const dy = cy - 113;
  const icon =
    layout === "transform"
      ? faceIndex === 0
        ? `<circle cx="106" cy="113" r="13.5" fill="#f5d98e" stroke="#22190b" stroke-width="2.2"/>`
        : `<path d="M 111 100 A 13.5 13.5 0 1 0 111 126 A 9.5 9.5 0 1 1 111 100 Z" fill="#eef4fc" stroke="#151b26" stroke-width="1.8"/>`
      : faceIndex === 0
        ? `<polygon points="106,99 118,124 94,124" fill="#f5d98e" stroke="#1e170a" stroke-width="2.2"/>`
        : `<polygon points="106,126 118,101 94,101" fill="#e6f0fc" stroke="#141a24" stroke-width="2.2"/>`;
  return `<g${dy !== 0 ? ` transform="translate(0,${dy.toFixed(1)})"` : ""}>
    <circle cx="106" cy="113" r="22" fill="#181b21" stroke="#c8b07b" stroke-width="2.4"/>
    ${icon}
  </g>`;
}

function renderCardCutDivider(
  x: number,
  y: number,
  width: number,
  ink: string,
  idSuffix: string,
  opacity = 0.20,
): string {
  const gradId = `cc-cut-${idSuffix}`;
  const inset = Math.min(28, width * 0.05);
  const x1 = x + inset;
  const x2 = x + width - inset;
  const op = opacity.toFixed(2);
  return `<defs><linearGradient id="${gradId}" x1="0%" y1="0%" x2="100%" y2="0%"><stop offset="0%" stop-color="${ink}" stop-opacity="0"/><stop offset="18%" stop-color="${ink}" stop-opacity="${op}"/><stop offset="82%" stop-color="${ink}" stop-opacity="${op}"/><stop offset="100%" stop-color="${ink}" stop-opacity="0"/></linearGradient></defs><rect x="${x1.toFixed(1)}" y="${(y - 0.9).toFixed(1)}" width="${Math.max(10, x2 - x1).toFixed(1)}" height="1.8" fill="url(#${gradId})"/>`;
}

function formatCardTypography(text: string): string {
  // Replace straight ASCII apostrophes, double quotes, and spaced separator dashes
  // (` - `, ` -- `, ` – `, or line-ending ` -`) with authentic printed MTG
  // typographic punctuation while preserving `-1/-1`, `-2:`, `LEVEL 3-7`, and
  // hyphenated words like `non-Elf`.
  return text
    .replace(/([ \t]+)(?:--|[\u2012\u2013\u2015\u2212-])([ \t]+)/g, " \u2014 ")
    .replace(/([ \t]+)(?:--|[\u2012\u2013\u2015\u2212-])$/gm, " \u2014")
    .replace(/([A-Za-z0-9])'([A-Za-z])/g, "$1\u2019$2")
    .replace(/([A-Za-z])'(?=\s|[.,;:!?)]|$)/g, "$1\u2019")
    .replace(/(^|[\s(\u2014])"(?=\S)/g, "$1\u201c")
    .replace(/"/g, "\u201d");
}

type RulesBoxRenderOptions = {
  maxFontSize?: number;
  minFontSize?: number;
  padX?: number;
  padY?: number;
  lineHeightScale?: number;
  paraGapScale?: number;
  flavorGapScale?: number;
  ptAvoid?: { x: number; y: number };
  leftAlignShort?: boolean;
  idPrefix?: string;
};

function renderRulesBoxContent(
  face: CardFaceRenderData,
  boxX: number,
  boxY: number,
  boxW: number,
  boxH: number,
  ink: string,
  flavorInk = "#25221e",
  options: RulesBoxRenderOptions = {},
): string {
  const padX = options.padX ?? 12;
  const padY = options.padY ?? 14;
  const lineHeightScale = options.lineHeightScale ?? 1.07;
  const paraGapScale = options.paraGapScale ?? 0.40;
  const flavorGapScale = options.flavorGapScale ?? 0.88;
  const divIdPrefix = options.idPrefix ? `${options.idPrefix}-` : "";
  const innerW = Math.max(80, boxW - padX * 2);
  const paragraphs = formatCardTypography(face.oracleText)
    .replace(/\r\n/g, "\n")
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l.length > 0);
  const flavorParagraphs = formatCardTypography(face.flavorText ?? "")
    .replace(/\r\n/g, "\n")
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l.length > 0);

  if (paragraphs.length === 0 && flavorParagraphs.length === 0) return "";

  let fontSize = options.maxFontSize ?? 53;
  const minFontSize = options.minFontSize ?? 20;

  // Height-driven deterministic font solver: start at the frame archetype's base
  // size and step down only until the exact visual ink block fits inside the box
  // and clears any bottom-right P/T plate.
  for (let attempt = 0; attempt < 40; attempt += 1) {
    const lineHeight = fontSize * lineHeightScale;
    const paraGap = fontSize * paraGapScale;
    const dividerStep = 24;
    const blocks: Array<
      | { kind: "lines"; lines: WrappedLine[] }
      | { kind: "divider" }
    > = [];
    for (let i = 0; i < paragraphs.length; i += 1) {
      const p = paragraphs[i]!;
      if (p === "---") {
        blocks.push({ kind: "divider" });
      } else {
        blocks.push({ kind: "lines", lines: wrapParagraph(p, innerW, fontSize, false) });
      }
    }

    const fSize = fontSize * 0.96;
    const fLineHeight = fSize * Math.max(1.06, lineHeightScale + 0.01);
    const fParaGap = fSize * 0.34;
    const flavorBlocks: Array<
      | { kind: "lines"; lines: WrappedLine[] }
      | { kind: "divider" }
    > = [];
    for (let i = 0; i < flavorParagraphs.length; i += 1) {
      const fp = flavorParagraphs[i]!;
      if (fp === "---") {
        flavorBlocks.push({ kind: "divider" });
      } else {
        flavorBlocks.push({ kind: "lines", lines: wrapParagraph(fp, innerW, fSize, true) });
      }
    }

    const hasFlavorDivider = flavorBlocks.length > 0 && blocks.length > 0;
    const flavorDividerGap = hasFlavorDivider ? Math.max(30, fontSize * flavorGapScale) : 0;

    // Pre-layout exact relative Y positions (0 = cap-top of very first line) so
    // vertical centering uses true visual ink height with zero trailing slack.
    const firstCapH = (blocks.length > 0 ? fontSize : fSize) * 0.68;
    const singleShortRule =
      blocks.length === 1 &&
      blocks[0]?.kind === "lines" &&
      blocks[0].lines.length === 1 &&
      flavorBlocks.length === 0;
    const singleShortFlavor =
      blocks.length === 0 &&
      flavorBlocks.length === 1 &&
      flavorBlocks[0]?.kind === "lines" &&
      flavorBlocks[0].lines.length === 1;

    type PlacedItem =
      | { kind: "divider"; y: number; inkColor: string; suffix: string }
      | {
          kind: "lines";
          lines: WrappedLine[];
          x: number;
          y: number;
          size: number;
          lh: number;
          inkColor: string;
          isFlavor: boolean;
        };

    const placed: PlacedItem[] = [];
    let relCursorY = firstCapH;
    let lastBaselineY = relCursorY;
    let lastInkBottom = relCursorY;
    let divIdx = 0;

    for (let bi = 0; bi < blocks.length; bi += 1) {
      const block = blocks[bi]!;
      if (block.kind === "divider") {
        const ruleY = relCursorY - fontSize * 0.35;
        placed.push({
          kind: "divider",
          y: ruleY,
          inkColor: ink,
          suffix: `${divIdPrefix}r${divIdx++}`,
        });
        lastInkBottom = ruleY + 2;
        relCursorY += dividerStep;
      } else {
        let blockStartX = boxX + padX;
        if (singleShortRule && !options.leftAlignShort && block.lines[0]) {
          const lineW = measureLineWidth(block.lines[0].segments, fontSize, false);
          if (lineW < innerW * 0.74) {
            blockStartX = boxX + (boxW - lineW) / 2;
          }
        }
        placed.push({
          kind: "lines",
          lines: block.lines,
          x: blockStartX,
          y: relCursorY,
          size: fontSize,
          lh: lineHeight,
          inkColor: ink,
          isFlavor: false,
        });
        lastBaselineY = relCursorY + (block.lines.length - 1) * lineHeight;
        lastInkBottom = lastBaselineY + fontSize * 0.22;
        relCursorY = lastBaselineY + lineHeight + (bi < blocks.length - 1 ? paraGap : 0);
      }
    }

    if (flavorBlocks.length > 0) {
      if (hasFlavorDivider) {
        const rulesBottomY = lastBaselineY + fontSize * 0.24;
        const ruleY = rulesBottomY + flavorDividerGap * 0.44;
        placed.push({
          kind: "divider",
          y: ruleY,
          inkColor: ink,
          suffix: `${divIdPrefix}f${divIdx++}`,
        });
        relCursorY = ruleY + flavorDividerGap * 0.56 + fSize * 0.68;
      }
      for (let fi = 0; fi < flavorBlocks.length; fi += 1) {
        const fBlock = flavorBlocks[fi]!;
        if (fBlock.kind === "divider") {
          const ruleY = relCursorY - fSize * 0.35;
          placed.push({
            kind: "divider",
            y: ruleY,
            inkColor: flavorInk,
            suffix: `${divIdPrefix}fd${divIdx++}`,
          });
          lastInkBottom = ruleY + 2;
          relCursorY += dividerStep;
        } else {
          let fStartX = boxX + padX;
          if (singleShortFlavor && fBlock.lines[0]) {
            const lineW = measureLineWidth(fBlock.lines[0].segments, fSize, true);
            if (lineW < innerW * 0.74) {
              fStartX = boxX + (boxW - lineW) / 2;
            }
          }
          placed.push({
            kind: "lines",
            lines: fBlock.lines,
            x: fStartX,
            y: relCursorY,
            size: fSize,
            lh: fLineHeight,
            inkColor: flavorInk,
            isFlavor: true,
          });
          const fLastBaseline = relCursorY + (fBlock.lines.length - 1) * fLineHeight;
          lastInkBottom = fLastBaseline + fSize * 0.22;
          relCursorY = fLastBaseline + fLineHeight + (fi < flavorBlocks.length - 1 ? fParaGap : 0);
        }
      }
    }

    const visualHeight = lastInkBottom;
    const fitsHeight = visualHeight <= boxH - padY * 2;
    const topOffset = Math.max(boxY + padY, boxY + (boxH - visualHeight) / 2);

    // Check P/T box clearance: only shrink if a line descending into the P/T
    // zone actually reaches horizontally into the P/T plate.
    let collidesPt = false;
    if (options.ptAvoid && fitsHeight) {
      for (const item of placed) {
        if (item.kind !== "lines") continue;
        for (let li = 0; li < item.lines.length; li += 1) {
          const absBottom = topOffset + item.y + li * item.lh + item.size * 0.22;
          if (absBottom > options.ptAvoid.y) {
            const lineW = measureLineWidth(item.lines[li]!.segments, item.size, item.isFlavor);
            if (item.x + lineW > options.ptAvoid.x) {
              collidesPt = true;
              break;
            }
          }
        }
        if (collidesPt) break;
      }
    }

    if ((fitsHeight && !collidesPt) || fontSize <= minFontSize) {
      const parts: string[] = [];
      for (const item of placed) {
        if (item.kind === "divider") {
          parts.push(
            renderCardCutDivider(
              boxX + padX,
              topOffset + item.y,
              innerW,
              item.inkColor,
              item.suffix,
            ),
          );
        } else {
          parts.push(
            renderWrappedRichLines(
              item.lines,
              item.x,
              topOffset + item.y,
              item.size,
              item.lh,
              item.inkColor,
            ),
          );
        }
      }
      return parts.join("");
    }
    fontSize -= 1;
  }
  return "";
}

function renderPlaneswalkerRules(
  face: CardFaceRenderData,
  boxX: number,
  boxY: number,
  boxW: number,
  boxH: number,
  palette: FramePalette,
): string {
  const lines = face.oracleText
    .replace(/\r\n/g, "\n")
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l.length > 0);
  if (lines.length === 0) return "";
  const rowH = Math.min(130, Math.floor(boxH / lines.length));
  const parts: string[] = [];
  lines.forEach((line, idx) => {
    const y = boxY + idx * rowH;
    const fill = idx % 2 === 0 ? palette.boxFill : palette.boxAltFill;
    parts.push(
      `<rect x="${boxX}" y="${y}" width="${boxW}" height="${rowH}" fill="${fill}" fill-opacity="0.93"/>`,
    );
    const loyaltyMatch = /^([+−-]?\d+|[+−-]?X|0):\s*(.*)$/i.exec(line);
    if (loyaltyMatch) {
      const badge = (loyaltyMatch[1] ?? "0").replace("-", "\u2212");
      const body = loyaltyMatch[2] ?? "";
      const badgeCy = y + rowH / 2;
      const isPlus = badge.startsWith("+");
      const isMinus = badge.startsWith("\u2212");
      const badgePath = isPlus
        ? `M ${boxX + 44} ${badgeCy - 30} L ${boxX + 88} ${badgeCy - 8} L ${boxX + 82} ${badgeCy + 28} L ${boxX + 6} ${badgeCy + 28} L ${boxX} ${badgeCy - 8} Z`
        : isMinus
          ? `M ${boxX + 6} ${badgeCy - 28} L ${boxX + 82} ${badgeCy - 28} L ${boxX + 88} ${badgeCy + 6} L ${boxX + 44} ${badgeCy + 30} L ${boxX} ${badgeCy + 6} Z`
          : `M ${boxX + 6} ${badgeCy - 24} L ${boxX + 82} ${badgeCy - 24} L ${boxX + 82} ${badgeCy + 24} L ${boxX + 6} ${badgeCy + 24} Z`;
      parts.push(`<path d="${badgePath}" fill="#181a1f" stroke="#d8caa8" stroke-width="3"/>`);
      parts.push(
        `<text x="${boxX + 44}" y="${(badgeCy + 10).toFixed(1)}" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="29" fill="#f8f2e4">${escapeXml(badge)}</text>`,
      );
      const wrapped = wrapParagraph(body, boxW - 122, 26);
      parts.push(renderWrappedRichLines(wrapped, boxX + 104, y + 40, 26, 32, palette.boxInk));
    } else {
      const wrapped = wrapParagraph(line, boxW - 44, 26);
      parts.push(renderWrappedRichLines(wrapped, boxX + 22, y + 40, 26, 32, palette.boxInk));
    }
  });
  return parts.join("");
}

function parseSagaText(oracleText: string) {
  const rawLines = formatCardTypography(oracleText)
    .replace(/\r\n/g, "\n")
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l.length > 0);
  // A Saga can open with Read ahead or a separate static ability. Only
  // numeral-prefixed lines begin a new chapter in a labeled Saga.
  const chapter = /^([IVX]+(?:\s*,\s*[IVX]+)*)\s*[—–-]\s*(.*)$/;
  const first = rawLines.findIndex((line) => chapter.test(line));
  const introCount = first > 0 ? first : first < 0 && rawLines[0]?.startsWith("(") ? 1 : 0;
  const lines = rawLines.slice(introCount);
  const parsedChapters: { chapLabel: string; body: string }[] = [];
  for (const [idx, line] of lines.entries()) {
    const match = chapter.exec(line);
    const previous = parsedChapters.at(-1);
    if (first >= 0 && !match && previous) {
      previous.body += ` ${line}`;
    } else {
      parsedChapters.push({
        chapLabel: match?.[1] ?? ["I", "II", "III", "IV", "V", "VI"][idx] ?? String(idx + 1),
        body: match?.[2] ?? line,
      });
    }
  }
  const lastChapter = parsedChapters.at(-1)?.chapLabel.split(",").at(-1)?.trim() || "III";
  const reminderText = rawLines.slice(0, introCount).join(" ") ||
    `(As this Saga enters and after your draw step, add a lore counter. Sacrifice after ${lastChapter}.)`;

  return { parsedChapters, reminderText };
}

function renderSagaBody(
  face: CardFaceRenderData,
  palette: FramePalette,
  clipId: string,
): string {
  const leftX = 84;
  const topY = 168;
  const totalH = 1094;
  const leftW = 434;
  const rightX = leftX + leftW + 14;
  const rightW = 894 - leftW - 14;

  const { parsedChapters: lines, reminderText } = parseSagaText(face.oracleText);
  const reminder = wrapParagraph(reminderText, leftW - 44, 22, true);

  const chapterParts: string[] = [];
  chapterParts.push(
    `<rect x="${leftX}" y="${topY}" width="${leftW}" height="${totalH}" rx="10" fill="${palette.boxFill}" stroke="${palette.pinlineStart}" stroke-width="4"/>`,
  );
  chapterParts.push(renderWrappedRichLines(reminder, leftX + 22, topY + 35, 22, 26, palette.boxInk));

  const rowStart = topY + 38 + reminder.length * 26;
  const usableH = totalH - (rowStart - topY) - 16;
  const rowH = lines.length > 0 ? Math.min(260, Math.floor(usableH / lines.length)) : usableH;
  lines.forEach(({ chapLabel, body }, idx) => {
    const y = rowStart + idx * rowH;
    if (idx > 0) {
      chapterParts.push(
        `<line x1="${leftX + 18}" y1="${y}" x2="${leftX + leftW - 18}" y2="${y}" stroke="${palette.pinlineEnd}" stroke-opacity="0.45" stroke-width="2"/>`,
      );
    }
    const hexCy = y + 54;
    chapterParts.push(
      `<polygon points="${leftX + 42},${hexCy - 28} ${leftX + 68},${hexCy - 14} ${leftX + 68},${hexCy + 14} ${leftX + 42},${hexCy + 28} ${leftX + 16},${hexCy + 14} ${leftX + 16},${hexCy - 14}" fill="#24201a" stroke="#d8c08a" stroke-width="2.6"/>`,
    );
    chapterParts.push(
      `<text x="${leftX + 42}" y="${hexCy + 9}" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="22" fill="#f7edd6">${escapeXml(chapLabel)}</text>`,
    );
    const wrapped = wrapParagraph(body, leftW - 100, 25);
    chapterParts.push(renderWrappedRichLines(wrapped, leftX + 84, y + 48, 25, 31, palette.boxInk));
  });

  const art = renderArtWindow(
    face.artUrl,
    rightX,
    topY,
    rightW,
    totalH,
    face.cropX ?? 0,
    face.cropY ?? 0,
    face.zoom ?? 1,
    palette,
    clipId,
  );
  return `${chapterParts.join("")}${art}<rect x="${rightX}" y="${topY}" width="${rightW}" height="${totalH}" fill="none" stroke="${palette.pinlineEnd}" stroke-width="4"/>`;
}

const BORDER_COLORS: Record<CardFrameBorder, { fill: string; edge: string; footerInk: string; footerMuted: string }> = {
  black: { fill: "#0b0c0e", edge: "#16181d", footerInk: "#cbc5bb", footerMuted: "#878178" },
  white: { fill: "#ece7dc", edge: "#c7c0b3", footerInk: "#221f1a", footerMuted: "#575148" },
  silver: { fill: "#b8bec8", edge: "#dde2ea", footerInk: "#181b21", footerMuted: "#3b4049" },
  gold: { fill: "#c6a355", edge: "#ebd18c", footerInk: "#1d1608", footerMuted: "#473717" },
};

const RETRO_FRAME_COLORS: Record<string, { outer: string; inner: string; box: string; bevelLight: string; bevelDark: string }> = {
  W: { outer: "#ddd3bc", inner: "#c7b999", box: "#f3ecd8", bevelLight: "#f6f0e1", bevelDark: "#8f8164" },
  U: { outer: "#1b4a78", inner: "#13365a", box: "#dce6ef", bevelLight: "#5998cf", bevelDark: "#0c2036" },
  B: { outer: "#2d2a2e", inner: "#1e1c20", box: "#dbd6d0", bevelLight: "#655f68", bevelDark: "#121013" },
  R: { outer: "#8e3a25", inner: "#6d2918", box: "#efe0d1", bevelLight: "#c86c4d", bevelDark: "#45170c" },
  G: { outer: "#225333", inner: "#173b23", box: "#dfe9dc", bevelLight: "#559467", bevelDark: "#0d2415" },
  gold: { outer: "#9b7b3c", inner: "#7a5e28", box: "#f1e7cd", bevelLight: "#dec078", bevelDark: "#4e3a15" },
  artifact: { outer: "#8b6d52", inner: "#6e543d", box: "#e7ddd1", bevelLight: "#bda186", bevelDark: "#433122" },
  colorless: { outer: "#6a6e75", inner: "#4e5259", box: "#e5e7ea", bevelLight: "#a3a8b0", bevelDark: "#2f3238" },
  land: { outer: "#7a664b", inner: "#5d4c36", box: "#ebe2d2", bevelLight: "#b49f80", bevelDark: "#3a2e1f" },
};

function renderLegendaryCrown(pinGradId: string): string {
  return `<g>
    <path d="M 48 136 L 48 68 Q 48 44 74 44 L 166 44 Q 184 44 196 58 L 866 58 Q 878 44 896 44 L 988 44 Q 1014 44 1014 68 L 1014 136 L 988 118 L 988 76 Q 988 64 974 64 L 88 64 Q 74 64 74 76 L 74 118 Z" fill="url(#${pinGradId})" stroke="#0b0c0e" stroke-width="3.5"/>
    <path d="M 74 64 L 178 64 L 198 76 L 864 76 L 884 64 L 988 64" fill="none" stroke="#ffffff" stroke-opacity="0.32" stroke-width="2.2"/>
  </g>`;
}

const ARTIST_BRUSH_SVG_PATH =
  "M1103,94.603C1199.9,91.031 1217.31,101.898 1245,105C1265.54,107.3 1341.66,116.595 1376,108C1371.57,116.125 1362.53,121.368 1353,127C1358.52,129.223 1369.1,124.608 1375,125C1257.63,242.796 1219.03,270.208 1063,274C1009.63,275.297 957.293,261.377 920,264C769.892,274.56 154,361 154,361C99.963,367.643 96.931,303.599 141,292.966C141,292.966 761.498,200.591 903,174C920.471,170.717 947.889,153.811 962,143C986.391,124.314 1048.43,96.615 1103,94.603ZM912,194C891.833,194.333 815,212.373 796,218C792.736,218.967 794.596,226.818 798,226.762C818.167,226.429 897,216.627 916,211C923.147,208.883 919.453,193.877 912,194ZM981,164C964.483,178.044 991.255,197.119 1003,186C1052.66,138.988 1116.49,141.224 1170,116C1044.01,124.649 1029.83,122.481 981,164Z";

function formatCollectorNumber(raw: string): string {
  const clean = raw.trim().replace(/^#/, "");
  if (/^\d{1,3}$/.test(clean)) {
    return clean.padStart(3, "0");
  }
  return clean;
}

// Keep standalone SVG and embedded canvas exports on the same brand default.
// Explicit null suppresses the mark, including when the asset failed to inline.
export function resolveCollectorIcon(collector?: CardCollectorMetadata | null): string | null {
  if (collector?.copyrightIconUrl !== undefined) {
    return collector.copyrightIconUrl?.trim() || null;
  }
  const credit = collector?.copyright?.trim();
  return !credit || credit === "Spellwake" ? "/logo.svg" : null;
}

function resolveCollectorFields(input: CardFaceFrameInput): {
  number: string;
  total: string | null;
  setCode: string;
  language: string;
  rarityCode: string;
  artist: string;
  copyright: string;
  copyrightIconUrl: string | null;
} {
  const explicit = input.collector ?? null;
  let parsedSetCode: string | null = null;
  let parsedNumber: string | null = null;
  let parsedTotal: string | null = null;

  const note = input.collectorNote?.trim() ?? "";
  if (note) {
    // Handles patterns like "M21 6", "MH2 267", "2X2 117", "CST · #001", "M21 006/274"
    const m = /^([A-Za-z0-9]{2,5})\s*(?:[\u00b7\u2022\-:|/]\s*)?#?([0-9]+[A-Za-z]?)(?:\/([0-9]+))?$/.exec(note);
    if (m) {
      parsedSetCode = (m[1] ?? "").toUpperCase();
      parsedNumber = m[2] ?? null;
      parsedTotal = m[3] ?? null;
    } else if (/^#?[0-9]+[A-Za-z]?(?:\/[0-9]+)?$/.test(note)) {
      const [numPart, totPart] = note.replace(/^#/, "").split("/");
      parsedNumber = numPart ?? null;
      parsedTotal = totPart ?? null;
    } else {
      parsedSetCode = note.slice(0, 6).toUpperCase();
    }
  }

  const number = formatCollectorNumber(explicit?.number?.trim() || parsedNumber || "001");
  const total = explicit?.total?.trim()
    ? formatCollectorNumber(explicit.total)
    : parsedTotal
      ? formatCollectorNumber(parsedTotal)
      : null;
  const setCode = (explicit?.setCode?.trim() || parsedSetCode || "SWK").toUpperCase();
  const language = (explicit?.language?.trim() || "EN").toUpperCase();
  const rarityCode = (input.rarity[0] ?? "C").toUpperCase();
  const artist = input.face.artist?.trim() || "";
  const copyright = explicit?.copyright?.trim() || "Spellwake";
  const copyrightIconUrl = resolveCollectorIcon(explicit);

  return { number, total, setCode, language, rarityCode, artist, copyright, copyrightIconUrl };
}

function renderArtistBrush(x: number, y: number, width: number, height: number, ink: string): string {
  return `<svg x="${x.toFixed(1)}" y="${y}" width="${width}" height="${height}" viewBox="0 0 1266 268" preserveAspectRatio="xMidYMid meet">
      <g transform="matrix(1,0,0,1,-110.464,-93.8908)">
        <path d="${ARTIST_BRUSH_SVG_PATH}" fill="${ink}"/>
      </g>
    </svg>`;
}

function renderCollectorFooter(
  input: CardFaceFrameInput,
  g: Pick<CompositedFrameGeometry, "footerInk" | "footerMuted" | "isRetroTypography" | "hasHeaderShadow">,
  hasBottomRightBadge: boolean,
  prefix = "cf",
): string {
  const c = resolveCollectorFields(input);

  const classicWalker = input.frameStyle === "modern_2003" &&
    resolveEffectiveFaceLayout(input.layout, input.face, input.secondaryFace) === "planeswalker";
  if (g.isRetroTypography || classicWalker) {
    const artistLine = classicWalker ? c.artist : c.artist ? `Illus. ${c.artist}` : "";
    const creditLine = `${c.copyright}  ${c.number}`;
    const creditFontSize = 25;
    const creditW = measureCardTextWidth(creditLine, creditFontSize, "body");
    const iconH = 25;
    const iconW = 21;
    const iconGap = 6;
    const totalCreditW = c.copyrightIconUrl ? iconW + iconGap + creditW : creditW;
    const iconX = 531 - totalCreditW / 2;
    const textCenterX = c.copyrightIconUrl ? 531 + (iconW + iconGap) / 2 : 531;
    const retroFilterId = `${prefix}-copy-tint-retro`;
    const retroIcon = c.copyrightIconUrl
      ? `<defs><filter id="${retroFilterId}" color-interpolation-filters="sRGB"><feFlood flood-color="${g.footerInk}" result="flood"/><feComposite in="flood" in2="SourceAlpha" operator="in"/></filter></defs><image href="${escapeXml(c.copyrightIconUrl)}" x="${iconX.toFixed(1)}" y="${(1403 - 20.5).toFixed(1)}" width="${iconW}" height="${iconH}" preserveAspectRatio="xMidYMid meet" filter="url(#${retroFilterId})" opacity="0.92"/>`
      : "";
    const shadowArtist =
      artistLine && g.hasHeaderShadow
        ? `<text x="533.5" y="1374.5" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.body}" font-size="41" fill="rgba(0,0,0,0.82)">${escapeXml(artistLine)}</text>`
        : "";
    const artistSvg = artistLine
      ? `${shadowArtist}
      <text x="531" y="1372" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.body}" font-size="${classicWalker ? 32 : 41}" fill="${g.footerInk}">${escapeXml(artistLine)}</text>`
      : "";
    const shadowCredit = g.hasHeaderShadow
      ? `<text x="${(textCenterX + 1.5).toFixed(1)}" y="1405" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.body}" font-size="${creditFontSize}" fill="rgba(0,0,0,0.8)">${escapeXml(creditLine)}</text>`
      : "";
    return `<g${classicWalker ? ' transform="translate(0,37)"' : ""}>
      ${artistSvg}
      ${retroIcon}
      ${shadowCredit}
      <text x="${textCenterX.toFixed(1)}" y="1403" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.body}" font-size="${creditFontSize}" fill="${g.footerInk}" opacity="0.92">${escapeXml(creditLine)}</text>
    </g>`;
  }

  const line1Number = c.total ? `${c.number}/${c.total}` : c.number;
  if (input.frameStyle === "modern_2003") {
    // The pre-M15 footer sits on the textured frame below the rules box.
    const artist = c.artist;
    const icon = c.copyrightIconUrl
      ? `<image href="${escapeXml(c.copyrightIconUrl)}" x="98" y="1397" width="22" height="22" preserveAspectRatio="xMidYMid meet"/>`
      : "";
    const credit = [c.copyright, c.setCode, c.language, line1Number, c.rarityCode].filter(Boolean).join("   ");
    const artistSize = fitSingleLineFontSize(artist, 600, 33, 18, "bodyBold");
    const creditSize = fitSingleLineFontSize(credit, 710, 23, 15, "body");
    return `<g font-family="${CARD_FONT_FAMILIES.body}" fill="${g.footerInk}">
      ${artist ? `${renderArtistBrush(80, 1367, 73, 17, g.footerInk)}
      <text x="157" y="1388" font-weight="700" font-size="${artistSize}">${escapeXml(artist)}</text>` : ""}
      ${icon}<text x="${icon ? 126 : 98}" y="1418" font-size="${creditSize}">${escapeXml(credit)}</text>
    </g>`;
  }
  const line1Text = `${line1Number}   ${c.rarityCode}`;
  const setLangText = `${c.setCode} \u2022 ${c.language}`;
  const setLangWidth = measureCardTextWidth(setLangText, 24.5, "collector");
  const brushX = 67 + setLangWidth + 10;
  const brushW = 28;
  const brushH = 14;
  const artistX = brushX + brushW + 8;
  const line1Y = 1408;
  const line2Y = 1434;
  const brushY = 1420;
  const rightY = (hasBottomRightBadge ? 1434 : 1408);
  const copyrightFontSize = 25.5;
  const copyrightW = measureCardTextWidth(c.copyright, copyrightFontSize, "body");
  const copyIconH = 25;
  const copyIconW = 21;
  const copyIconX = 992 - copyrightW - 6 - copyIconW;
  const copyIconY = rightY - 20.5;
  const copyFilterId = `${prefix}-copy-tint`;
  const copyrightIconSvg = c.copyrightIconUrl
    ? `<defs><filter id="${copyFilterId}" color-interpolation-filters="sRGB"><feFlood flood-color="${g.footerMuted}" result="flood"/><feComposite in="flood" in2="SourceAlpha" operator="in"/></filter></defs><image href="${escapeXml(c.copyrightIconUrl)}" x="${copyIconX.toFixed(1)}" y="${copyIconY.toFixed(1)}" width="${copyIconW}" height="${copyIconH}" preserveAspectRatio="xMidYMid meet" filter="url(#${copyFilterId})" opacity="0.92"/>`
    : "";
  const artistCreditSvg = c.artist
    ? `${renderArtistBrush(brushX, brushY, brushW, brushH, g.footerInk)}
    <text x="${artistX.toFixed(1)}" y="${line2Y}" font-family="${CARD_FONT_FAMILIES.smallCaps}" font-size="26" font-weight="700" letter-spacing="0.3" fill="${g.footerInk}">${escapeXml(c.artist)}</text>`
    : "";

  return `<g>
    <text x="67" y="${line1Y}" font-family="${CARD_FONT_FAMILIES.collector}" font-size="26" font-weight="500" letter-spacing="0.45" fill="${g.footerInk}">${escapeXml(line1Text)}</text>
    <text x="67" y="${line2Y}" font-family="${CARD_FONT_FAMILIES.collector}" font-size="24.5" font-weight="500" letter-spacing="0.4" fill="${g.footerInk}">${escapeXml(setLangText)}</text>
    ${artistCreditSvg}
    ${copyrightIconSvg}
    <text x="992" y="${rightY}" text-anchor="end" font-family="${CARD_FONT_FAMILIES.body}" font-size="${copyrightFontSize}" fill="${g.footerMuted}" opacity="0.92">${escapeXml(c.copyright)}</text>
  </g>`;
}

function renderSecurityStamp(
  stamp: Exclude<CardSecurityStamp, "auto">,
  cx: number,
  cy: number,
  prefix: string,
): string {
  if (stamp === "none") return "";
  if (stamp === "oval") return renderMetallicHoloStamp(cx, cy, prefix);

  const gradId = `${prefix}-stamp-grad`;
  const sheenId = `${prefix}-stamp-sheen`;
  const defs = `<defs>
      <linearGradient id="${gradId}" x1="4%" y1="12%" x2="96%" y2="88%">
        <stop offset="0%" stop-color="#f6f3ea"/>
        <stop offset="24%" stop-color="#9ec5e3"/>
        <stop offset="48%" stop-color="#f1d799"/>
        <stop offset="72%" stop-color="#c3b4de"/>
        <stop offset="100%" stop-color="#eceff5"/>
      </linearGradient>
      <radialGradient id="${sheenId}" cx="38%" cy="28%" r="65%">
        <stop offset="0%" stop-color="#ffffff" stop-opacity="0.62"/>
        <stop offset="50%" stop-color="#ffffff" stop-opacity="0.14"/>
        <stop offset="100%" stop-color="#1c222b" stop-opacity="0.24"/>
      </radialGradient>
    </defs>`;

  if (stamp === "triangle") {
    // Authentic Universes Beyond inverted metallic triangle security stamp
    const outer = `M ${cx} ${cy + 26} L ${cx - 48} ${cy - 20} Q ${cx} ${cy - 27} ${cx + 48} ${cy - 20} Z`;
    const inner = `M ${cx} ${cy + 22} L ${cx - 42} ${cy - 17} Q ${cx} ${cy - 23} ${cx + 42} ${cy - 17} Z`;
    return `<g>${defs}
      <path d="${outer}" fill="#11100e" stroke="#11100e" stroke-width="3" stroke-linejoin="round"/>
      <path d="${inner}" fill="url(#${gradId})" stroke="#4c453a" stroke-width="1.4" stroke-linejoin="round"/>
      <path d="${inner}" fill="url(#${sheenId})"/>
      <path d="M ${cx} ${cy + 11} L ${cx - 18} ${cy - 8} L ${cx + 18} ${cy - 8} Z" fill="#232a33" opacity="0.34"/>
    </g>`;
  }

  if (stamp === "acorn") {
    // Authentic Unfinity metallic acorn security stamp
    return `<g>${defs}
      <path d="M ${cx} ${cy - 27} C ${cx + 28} ${cy - 27} ${cx + 38} ${cy - 12} ${cx + 36} ${cy - 2} C ${cx + 33} ${cy + 14} ${cx + 16} ${cy + 27} ${cx} ${cy + 29} C ${cx - 16} ${cy + 27} ${cx - 33} ${cy + 14} ${cx - 36} ${cy - 2} C ${cx - 38} ${cy - 12} ${cx - 28} ${cy - 27} ${cx} ${cy - 27} Z" fill="#11100e"/>
      <path d="M ${cx - 27} ${cy - 1} C ${cx - 25} ${cy + 13} ${cx - 12} ${cy + 23} ${cx} ${cy + 25} C ${cx + 12} ${cy + 23} ${cx + 25} ${cy + 13} ${cx + 27} ${cy - 1} Z" fill="url(#${gradId})" stroke="#4c453a" stroke-width="1.2"/>
      <path d="M ${cx - 32} ${cy - 3} C ${cx - 31} ${cy - 18} ${cx - 16} ${cy - 23} ${cx} ${cy - 23} C ${cx + 16} ${cy - 23} ${cx + 31} ${cy - 18} ${cx + 32} ${cy - 3} Q ${cx} ${cy + 3} ${cx - 32} ${cy - 3} Z" fill="url(#${gradId})" stroke="#3f3a32" stroke-width="1.5"/>
      <path d="M ${cx - 3} ${cy - 23} L ${cx + 2} ${cy - 30} L ${cx + 6} ${cy - 28} L ${cx + 2} ${cy - 22} Z" fill="#d8d2c5" stroke="#1c1917" stroke-width="1"/>
      <path d="M ${cx - 22} ${cy - 11} L ${cx + 22} ${cy - 11} M ${cx - 16} ${cy - 17} L ${cx + 16} ${cy - 17}" stroke="#2b313a" stroke-width="1.2" opacity="0.45"/>
    </g>`;
  }

  // Heart security stamp
  return `<g>${defs}
    <path d="M ${cx} ${cy + 26} C ${cx - 34} ${cy + 6} ${cx - 42} ${cy - 22} ${cx - 16} ${cy - 24} C ${cx - 4} ${cy - 25} ${cx} ${cy - 14} ${cx} ${cy - 14} C ${cx} ${cy - 14} ${cx + 4} ${cy - 25} ${cx + 16} ${cy - 24} C ${cx + 42} ${cy - 22} ${cx + 34} ${cy + 6} ${cx} ${cy + 26} Z" fill="#11100e"/>
    <path d="M ${cx} ${cy + 21} C ${cx - 29} ${cy + 4} ${cx - 36} ${cy - 18} ${cx - 14} ${cy - 20} C ${cx - 4} ${cy - 21} ${cx} ${cy - 11} ${cx} ${cy - 11} C ${cx} ${cy - 11} ${cx + 4} ${cy - 21} ${cx + 14} ${cy - 20} C ${cx + 36} ${cy - 18} ${cx + 29} ${cy + 4} ${cx} ${cy + 21} Z" fill="url(#${gradId})" stroke="#4c453a" stroke-width="1.3"/>
    <path d="M ${cx} ${cy + 21} C ${cx - 29} ${cy + 4} ${cx - 36} ${cy - 18} ${cx - 14} ${cy - 20} C ${cx - 4} ${cy - 21} ${cx} ${cy - 11} ${cx} ${cy - 11} C ${cx} ${cy - 11} ${cx + 4} ${cy - 21} ${cx + 14} ${cy - 20} C ${cx + 36} ${cy - 18} ${cx + 29} ${cy + 4} ${cx} ${cy + 21} Z" fill="url(#${sheenId})"/>
  </g>`;
}

export function resolveEffectiveSecurityStamp(
  input: CardFaceFrameInput,
  showHoloStamp: boolean,
): Exclude<CardSecurityStamp, "auto"> {
  if (input.securityStamp && input.securityStamp !== "auto") {
    return input.securityStamp;
  }
  if (!showHoloStamp) return "none";
  const effects = new Set(input.frameEffects ?? []);
  if (effects.has("universesbeyond")) {
    return input.rarity === "rare" || input.rarity === "mythic" ? "triangle" : "none";
  }
  return input.rarity === "rare" || input.rarity === "mythic" ? "oval" : "none";
}

function renderTitlePrefixIcon(
  kind: "lesson" | "tombstone",
  cx: number,
  cy: number,
  retro = false,
): string {
  if (kind === "lesson") {
    // Strixhaven silver-beveled open-book Lesson badge
    return `<g>
      <circle cx="${cx}" cy="${cy}" r="22" fill="#181b21" stroke="#c8c5bc" stroke-width="2.4"/>
      <path d="M ${cx - 13} ${cy - 7} Q ${cx - 6} ${cy - 11} ${cx} ${cy - 6} Q ${cx + 6} ${cy - 11} ${cx + 13} ${cy - 7} L ${cx + 13} ${cy + 9} Q ${cx + 6} ${cy + 5} ${cx} ${cy + 10} Q ${cx - 6} ${cy + 5} ${cx - 13} ${cy + 9} Z" fill="#f0eee6" stroke="#1c1f24" stroke-width="1.4" stroke-linejoin="round"/>
      <line x1="${cx}" y1="${cy - 6}" x2="${cx}" y2="${cy + 10}" stroke="#22262c" stroke-width="1.6"/>
    </g>`;
  }
  if (retro) {
    return `<g transform="translate(${cx} ${cy})">
      <path d="M-15 19V-9a15 15 0 0 1 30 0v28Z" fill="#b7b3ae" stroke="#f4efe8" stroke-width="3"/>
      <path d="M-10 16V-8a10 10 0 0 1 20 0v24M-7-5H7M-7 0H7M-7 5H7" fill="none" stroke="#736c69" stroke-width="2"/>
      <path d="M-19 19H19" stroke="#f4efe8" stroke-width="5"/>
    </g>`;
  }
  // Graveyard / Odyssey Tombstone badge
  return `<g>
    <circle cx="${cx}" cy="${cy}" r="22" fill="#181b21" stroke="#c8c5bc" stroke-width="2.4"/>
    <path d="M ${cx - 10} ${cy + 11} L ${cx - 10} ${cy - 3} A 10 10 0 0 1 ${cx + 10} ${cy - 3} L ${cx + 10} ${cy + 11} Z" fill="#e8e5dc" stroke="#1b1e24" stroke-width="1.4"/>
    <line x1="${cx - 13}" y1="${cy + 11}" x2="${cx + 13}" y2="${cy + 11}" stroke="#e8e5dc" stroke-width="2.6" stroke-linecap="round"/>
  </g>`;
}

function renderFlavorNameAliasBar(realName: string): string {
  const aliasSize = fitSingleLineFontSize(realName, 740, 31, 19, "bodyItalic");
  return `<g>
    <path d="M 118 158 L 944 158 L 930 202 Q 531 206 132 202 Z" fill="#181a1f" fill-opacity="0.92" stroke="#c6c1b4" stroke-width="2.4" stroke-linejoin="round"/>
    <text x="531" y="189" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.body}" font-style="italic" font-size="${aliasSize.toFixed(1)}" fill="#f3f0e8">${escapeXml(realName)}</text>
  </g>`;
}

const MDFC_HINT_COLORS: Readonly<Record<string, { bg: string; border: string; ink: string }>> = {
  W: { bg: "#3a352a", border: "#d8cdb4", ink: "#f7f3e6" },
  U: { bg: "#1c334a", border: "#7db2dc", ink: "#edf5fc" },
  B: { bg: "#262229", border: "#9a91a4", ink: "#f0ecf5" },
  R: { bg: "#49231b", border: "#df7f62", ink: "#fdf1ec" },
  G: { bg: "#1d3828", border: "#76b88e", ink: "#ecf8f0" },
  gold: { bg: "#3d331d", border: "#d4b76e", ink: "#faf3df" },
  land: { bg: "#342d26", border: "#b9aa96", ink: "#f5efe6" },
  colorless: { bg: "#2b2f36", border: "#aeb5bf", ink: "#f2f4f7" },
};

function deriveReverseHint(other: CardFaceRenderData): CardReverseFaceHint | null {
  const typeLine = other.typeLine.split("—")[0]?.trim();
  if (!typeLine) return null;
  const land = /\bland\b/i.test(typeLine);
  const manaHint = land
    ? other.oracleText.match(/\{T\}:\s*Add\s+\{[WUBRGC]\}\./i)?.[0]
    : other.manaCost;
  const colors = extractColorsFromFace(other);
  const color = colors.length > 1 ? "gold" : colors[0] ?? manaHint?.match(/\{([WUBRG])\}/)?.[1];
  return { typeLine, manaHint: manaHint ?? null, color: color ?? (land ? "land" : "colorless") };
}

function renderMdfcReverseHintPill(hint: CardReverseFaceHint): string {
  const cKey = hint.color && hint.color in MDFC_HINT_COLORS ? hint.color : "land";
  const theme = MDFC_HINT_COLORS[cKey] ?? MDFC_HINT_COLORS.land!;
  const pillX = 64;
  const pillY = 1322;
  const pillW = 390;
  const pillH = 60;
  const typeMaxW = 158;
  const typeSize = fitSingleLineFontSize(hint.typeLine, typeMaxW, 29, 18, "display");
  const typeActualW = Math.min(typeMaxW, measureCardTextWidth(hint.typeLine, typeSize, "display"));
  const manaMinX = pillX + 18 + typeActualW + 12;
  const manaAvailW = Math.max(80, pillX + pillW - 20 - manaMinX);
  let manaSvg = "";
  if (hint.manaHint?.trim()) {
    const cleanHint = formatCardTypography(hint.manaHint.trim());
    let manaSize = 25;
    let wrapped = wrapParagraph(cleanHint, manaAvailW, manaSize);
    while (wrapped.length > 1 && manaSize > 15) {
      manaSize -= 1;
      wrapped = wrapParagraph(cleanHint, manaAvailW, manaSize);
    }
    const singleLine: WrappedLine | null =
      wrapped.length > 0
        ? {
            segments: wrapped.flatMap((l, li) =>
              li > 0 ? [{ kind: "text" as const, value: " " }, ...l.segments] : l.segments,
            ),
            italic: false,
          }
        : null;
    if (singleLine) {
      const lineW = measureLineWidth(singleLine.segments, manaSize, false);
      const startX = Math.max(manaMinX, pillX + pillW - 20 - lineW);
      manaSvg = renderWrappedRichLines([singleLine], startX, pillY + 39, manaSize, manaSize * 1.1, theme.ink);
    }
  }
  return `<g>
    <path d="M ${pillX} ${pillY + 8} Q ${pillX} ${pillY} ${pillX + 12} ${pillY} L ${pillX + pillW - 22} ${pillY} L ${pillX + pillW} ${pillY + pillH / 2} L ${pillX + pillW - 22} ${pillY + pillH} L ${pillX + 12} ${pillY + pillH} Q ${pillX} ${pillY + pillH} ${pillX} ${pillY + pillH - 8} Z" fill="${theme.bg}" fill-opacity="0.95" stroke="${theme.border}" stroke-width="3.2" stroke-linejoin="round"/>
    <text x="${pillX + 18}" y="${pillY + 40}" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${typeSize.toFixed(1)}" fill="${theme.ink}">${escapeXml(hint.typeLine)}</text>
    ${manaSvg}
  </g>`;
}

function renderFutureSightManaArc(
  manaCost: string | null | undefined,
  typeLine = "",
): string {
  const parts: string[] = [];
  // Iconic Future Sight top-left circular card-type emblem at (92, 98)
  const tl = typeLine.toLowerCase();
  const iconCx = 92;
  const iconCy = 98;
  if (tl.includes("creature")) {
    // 3 diagonal Future Sight creature claw marks
    parts.push(
      `<g stroke="#f0eee6" stroke-width="4" stroke-linecap="round" opacity="0.92">
        <path d="M ${iconCx - 16} ${iconCy - 4} Q ${iconCx - 6} ${iconCy - 12} ${iconCx + 4} ${iconCy - 16}"/>
        <path d="M ${iconCx - 12} ${iconCy + 6} Q ${iconCx} ${iconCy - 4} ${iconCx + 14} ${iconCy - 10}"/>
        <path d="M ${iconCx - 4} ${iconCy + 14} Q ${iconCx + 6} ${iconCy + 6} ${iconCx + 16} ${iconCy}"/>
      </g>`,
    );
  } else if (tl.includes("instant")) {
    parts.push(
      `<polygon points="${iconCx + 3},${iconCy - 17} ${iconCx - 11},${iconCy + 2} ${iconCx - 1},${iconCy + 2} ${iconCx - 5},${iconCy + 17} ${iconCx + 12},${iconCy - 3} ${iconCx + 1},${iconCy - 3}" fill="#f0eee6" opacity="0.92"/>`,
    );
  } else if (tl.includes("sorcery")) {
    parts.push(
      `<path d="M ${iconCx} ${iconCy - 17} C ${iconCx + 12} ${iconCy - 5} ${iconCx + 14} ${iconCy + 11} ${iconCx} ${iconCy + 16} C ${iconCx - 14} ${iconCy + 11} ${iconCx - 12} ${iconCy - 5} ${iconCx} ${iconCy - 17} Z" fill="#f0eee6" opacity="0.92"/>`,
    );
  } else if (tl.includes("artifact")) {
    parts.push(
      `<path d="M ${iconCx - 12} ${iconCy - 13} L ${iconCx + 12} ${iconCy - 13} L ${iconCx + 6} ${iconCy + 2} L ${iconCx + 4} ${iconCy + 13} L ${iconCx + 11} ${iconCy + 16} L ${iconCx - 11} ${iconCy + 16} L ${iconCx - 4} ${iconCy + 13} L ${iconCx - 6} ${iconCy + 2} Z" fill="#f0eee6" opacity="0.92"/>`,
    );
  } else if (tl.includes("enchantment")) {
    parts.push(
      `<polygon points="${iconCx},${iconCy - 16} ${iconCx + 5},${iconCy - 5} ${iconCx + 16},${iconCy} ${iconCx + 5},${iconCy + 5} ${iconCx},${iconCy + 16} ${iconCx - 5},${iconCy + 5} ${iconCx - 16},${iconCy} ${iconCx - 5},${iconCy - 5}" fill="#f0eee6" opacity="0.92"/>`,
    );
  } else if (tl.includes("land")) {
    parts.push(
      `<polygon points="${iconCx - 16},${iconCy + 13} ${iconCx - 4},${iconCy - 12} ${iconCx + 3},${iconCy + 2} ${iconCx + 9},${iconCy - 6} ${iconCx + 17},${iconCy + 13}" fill="#f0eee6" opacity="0.92"/>`,
    );
  }

  const tokens = parseManaTokens(manaCost);
  if (tokens.length === 0) return parts.join("");
  const symSize = 56;
  // Authentic Future Sight curved left-arc mana socket centers (calibrated against FUT Tarmogoyf)
  const slots: ReadonlyArray<readonly [number, number]> = [
    [156, 224],
    [122, 304],
    [104, 388],
    [106, 474],
    [122, 558],
    [148, 636],
  ];
  tokens.slice(0, slots.length).forEach((tok, idx) => {
    const [cx, cy] = slots[idx]!;
    parts.push(
      `<circle cx="${cx}" cy="${cy}" r="${symSize / 2 + 6}" fill="#222824" stroke="#b9c4b8" stroke-width="3.2"/>`,
    );
    parts.push(renderInlineSymbol(tok, cx - symSize / 2, cy - symSize / 2, symSize, false));
  });
  return parts.join("");
}

function renderMetallicHoloStamp(cx: number, cy: number, prefix: string): string {
  const gradId = `${prefix}-holo-grad`;
  const sheenId = `${prefix}-holo-sheen`;
  return `<g>
    <defs>
      <linearGradient id="${gradId}" x1="4%" y1="12%" x2="96%" y2="88%">
        <stop offset="0%" stop-color="#f6f3ea"/>
        <stop offset="22%" stop-color="#9ec5e3"/>
        <stop offset="44%" stop-color="#f1d799"/>
        <stop offset="65%" stop-color="#c3b4de"/>
        <stop offset="82%" stop-color="#a5d2c5"/>
        <stop offset="100%" stop-color="#eceff5"/>
      </linearGradient>
      <radialGradient id="${sheenId}" cx="36%" cy="28%" r="64%">
        <stop offset="0%" stop-color="#ffffff" stop-opacity="0.62"/>
        <stop offset="45%" stop-color="#ffffff" stop-opacity="0.14"/>
        <stop offset="100%" stop-color="#1c222b" stop-opacity="0.22"/>
      </radialGradient>
    </defs>
    <ellipse cx="${cx}" cy="${cy}" rx="49" ry="25.5" fill="#11100e"/>
    <ellipse cx="${cx}" cy="${cy}" rx="46" ry="23" fill="url(#${gradId})" stroke="#4c453a" stroke-width="1.3"/>
    <ellipse cx="${cx}" cy="${cy}" rx="45.2" ry="22.2" fill="url(#${sheenId})"/>
    <ellipse cx="${cx}" cy="${cy - 4.5}" rx="34" ry="8.5" fill="#ffffff" opacity="0.26"/>
    <path d="M ${cx} ${cy - 14} L ${cx + 3.6} ${cy - 3.2} L ${cx + 14} ${cy} L ${cx + 3.6} ${cy + 3.2} L ${cx} ${cy + 14} L ${cx - 3.6} ${cy + 3.2} L ${cx - 14} ${cy} L ${cx - 3.6} ${cy - 3.2} Z" fill="#232a33" opacity="0.48"/>
    <circle cx="${cx}" cy="${cy}" r="3.4" fill="#f7f4ec" opacity="0.82"/>
  </g>`;
}

export interface SagaChapterLayoutRow {
  chapLabel: string;
  /** First medallion, retained for single-chapter layout consumers. */
  badgeAsset: string;
  usesBlankBadge: boolean;
  badges: { asset: string; label: string; cy: number; height: number }[];
  y: number;
  rowH: number;
  hexCx: number;
  hexCy: number;
  wrapped: WrappedLine[];
}

export interface SagaChapterLayoutPlan {
  introWrapped: WrappedLine[];
  introSize: number;
  introLh: number;
  textX: number;
  bodySize: number;
  lh: number;
  rows: SagaChapterLayoutRow[];
}

const SAGA_ROMAN_TO_NUM: Readonly<Record<string, string>> = {
  I: "1",
  II: "2",
  III: "3",
  IV: "4",
  V: "5",
  VI: "6",
};

/**
 * Shared deterministic layout solver for Saga reminder text and proportional chapter rows.
 * Used by both `resolveCardFrameSpec` (to composite 3D chapter hex PNGs) and
 * `renderCompositedSagaText` (to align divider lines and chapter typography with 0px drift).
 */
export function computeSagaChapterLayout(
  oracleText: string,
  rulesRect: RectTuple,
): SagaChapterLayoutPlan {
  const [boxX, boxY, boxW, boxH] = rulesRect;
  const { parsedChapters, reminderText } = parseSagaText(oracleText);
  const introSize = 43;
  const introLh = 46;
  const introWrapped = wrapParagraph(reminderText, boxW - 18, introSize, true);

  const rowStart = boxY + Math.max(204, introWrapped.length * introLh + 44);
  const usableH = Math.max(180, boxH - (rowStart - boxY) - 10);
  const textX = 136;
  const textMaxW = Math.max(200, boxX + boxW - textX - 6);

  // Solve ONE unified font size across all chapters, then allocate each chapter
  // row's height proportionally to its actual wrapped line count (matching printed Sagas).
  let bodySize = 42;
  let wrappedChapters = parsedChapters.map((c) => wrapParagraph(c.body, textMaxW, bodySize));
  const minPadPerChapter = 44;
  while (bodySize > 24) {
    const lh = bodySize * 1.08;
    const neededH = wrappedChapters.reduce(
      (sum, w) => sum + Math.max(104, w.length * lh + minPadPerChapter),
      0,
    );
    if (neededH <= usableH) break;
    bodySize -= 1;
    wrappedChapters = parsedChapters.map((c) => wrapParagraph(c.body, textMaxW, bodySize));
  }

  const lh = bodySize * 1.08;
  const minHeights = wrappedChapters.map((w) => Math.max(104, w.length * lh + minPadPerChapter));
  const totalMinH = minHeights.reduce((a, b) => a + b, 0);
  const extraSlack = Math.max(0, usableH - totalMinH);
  const weights = wrappedChapters.map((w) => w.length + 1.2);
  const totalWeight = weights.reduce((a, b) => a + b, 0) || 1;
  const rowHeights = minHeights.map(
    (mh, i) => mh + extraSlack * ((weights[i] ?? 1) / totalWeight),
  );

  let cursorTop = rowStart;
  const rows: SagaChapterLayoutRow[] = parsedChapters.map((chap, idx) => {
    const y = cursorTop;
    const rowH = rowHeights[idx] ?? usableH;
    cursorTop += rowH;
    const labels = chap.chapLabel.split(",").map((label) => label.trim());
    const pitch = Math.min(94, rowH / labels.length);
    const badges = labels.map((label, i) => {
      const num = SAGA_ROMAN_TO_NUM[label];
      return {
        asset: `saga/chapters/${num ?? "blank"}.webp`,
        label: num ? "" : label,
        cy: y + rowH / 2 + (i - (labels.length - 1) / 2) * pitch,
        height: Math.min(82, Math.floor(pitch * 0.92)),
      };
    });
    return {
      chapLabel: chap.chapLabel,
      badgeAsset: badges[0]!.asset,
      usesBlankBadge: Boolean(badges[0]!.label),
      badges,
      y,
      rowH,
      hexCx: 86,
      hexCy: y + rowH / 2,
      wrapped: wrappedChapters[idx] ?? [],
    };
  });

  return {
    introWrapped,
    introSize,
    introLh,
    textX,
    bodySize,
    lh,
    rows,
  };
}

function renderCompositedSagaText(face: CardFaceRenderData, g: CompositedFrameGeometry): string {
  const [boxX, boxY, boxW] = g.rulesRect;
  const plan = computeSagaChapterLayout(face.oracleText, g.rulesRect);
  const parts: string[] = [];

  parts.push(
    renderWrappedRichLines(
      plan.introWrapped,
      boxX + 14,
      boxY + 50,
      plan.introSize,
      plan.introLh,
      g.boxInk,
    ),
  );

  for (const row of plan.rows) {
    parts.push(
      `<line x1="${boxX + 26}" y1="${row.y.toFixed(1)}" x2="${boxX + boxW - 14}" y2="${row.y.toFixed(1)}" stroke="#6c5f4c" stroke-opacity="0.32" stroke-width="1.8"/>`,
    );

    // The frame supplies one medallion per numeral, including grouped chapters.
    for (const badge of row.badges) {
      if (!badge.label) continue;
      const numeralSize = Math.min(badge.height * 0.44, badge.label.length > 2 ? 24 : 34);
      parts.push(
        `<text x="${row.hexCx}" y="${(badge.cy + numeralSize * 0.34).toFixed(1)}" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${numeralSize}" fill="#1a1612">${escapeXml(badge.label)}</text>`,
      );
    }

    const visualH = (row.wrapped.length - 1) * plan.lh + plan.bodySize * 0.9;
    const textY = row.y + (row.rowH - visualH) / 2 + plan.bodySize * 0.68;
    parts.push(renderWrappedRichLines(row.wrapped, plan.textX, textY, plan.bodySize, plan.lh, g.boxInk));
  }
  return parts.join("");
}

/**
 * Render Power/Toughness text cleanly, replacing `*` with an authentic full-size
 * 5-pointed MTG star SVG glyph (e.g. Tarmogoyf's `★/1+★`) instead of a tiny keyboard asterisk.
 */
function renderPtText(
  ptText: string,
  x: number,
  baselineY: number,
  fontSize: number,
  fill: string,
  options: {
    anchor?: "middle" | "end";
    fontFamily?: string;
    shadow?: { dx: number; dy: number; color: string };
  } = {},
): string {
  const anchor = options.anchor ?? "middle";
  const fontFamily = options.fontFamily ?? CARD_FONT_FAMILIES.display;
  const fontRole: CardFontRole = fontFamily === CARD_FONT_FAMILIES.body ? "bodyBold" : "display";

  const fmtCoord = (v: number) => (Number.isInteger(v) ? String(v) : v.toFixed(1));

  if (!ptText.includes("*")) {
    const sh = options.shadow
      ? `<text x="${fmtCoord(x + options.shadow.dx)}" y="${fmtCoord(baselineY + options.shadow.dy)}" text-anchor="${anchor}" font-family="${fontFamily}" font-weight="700" font-size="${fontSize}" fill="${options.shadow.color}">${escapeXml(ptText)}</text>`
      : "";
    return `${sh}<text x="${fmtCoord(x)}" y="${fmtCoord(baselineY)}" text-anchor="${anchor}" font-family="${fontFamily}" font-weight="700" font-size="${fontSize}" fill="${fill}">${escapeXml(ptText)}</text>`;
  }

  const starW = fontSize * 0.60;
  const starR = fontSize * 0.285;
  const starInner = starR * 0.41;
  const starCy = baselineY - fontSize * 0.33;
  const parts = ptText.split(/(\*)/g).filter((p) => p.length > 0);
  const widths = parts.map((p) => (p === "*" ? starW : measureCardTextWidth(p, fontSize, fontRole)));
  const totalW = widths.reduce((a, b) => a + b, 0);
  const startX = anchor === "end" ? x - totalW : x - totalW / 2;

  const starPoints = (cx: number, cy: number): string => {
    const pts: string[] = [];
    for (let i = 0; i < 10; i += 1) {
      const ang = -Math.PI / 2 + (i * Math.PI) / 5;
      const r = i % 2 === 0 ? starR : starInner;
      pts.push(`${(cx + r * Math.cos(ang)).toFixed(1)},${(cy + r * Math.sin(ang)).toFixed(1)}`);
    }
    return pts.join(" ");
  };

  const renderPass = (dx: number, dy: number, passFill: string): string => {
    let curX = startX + dx;
    return parts
      .map((part, idx) => {
        const w = widths[idx]!;
        let el: string;
        if (part === "*") {
          el = `<polygon points="${starPoints(curX + w / 2, starCy + dy)}" fill="${passFill}"/>`;
        } else {
          el = `<text x="${curX.toFixed(1)}" y="${(baselineY + dy).toFixed(1)}" font-family="${fontFamily}" font-weight="700" font-size="${fontSize}" fill="${passFill}">${escapeXml(part)}</text>`;
        }
        curX += w;
        return el;
      })
      .join("");
  };

  const sh = options.shadow
    ? renderPass(options.shadow.dx, options.shadow.dy, options.shadow.color)
    : "";
  return `<g>${sh}${renderPass(0, 0, fill)}</g>`;
}

function renderCompositedClassText(
  face: CardFaceRenderData,
  g: CompositedFrameGeometry,
  prefix: string,
): string {
  const [boxX, boxY, boxW, boxH] = g.rulesRect;
  const rawLines = formatCardTypography(face.oracleText)
    .replace(/\r\n/g, "\n")
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l.length > 0);
  if (rawLines.length === 0) return "";

  let reminderLine = "";
  let idx = 0;
  if (rawLines[0] && rawLines[0].startsWith("(") && rawLines[0].endsWith(")")) {
    reminderLine = rawLines[0];
    idx = 1;
  }

  type ClassSection = {
    cost: string | null;
    levelLabel: string | null;
    paragraphs: string[];
  };
  const sections: ClassSection[] = [{ cost: null, levelLabel: null, paragraphs: [] }];
  for (; idx < rawLines.length; idx += 1) {
    const line = rawLines[idx]!;
    const lvlMatch = /^(.+?):\s*(Level\s+\d+)\s*$/i.exec(line);
    if (lvlMatch) {
      sections.push({
        cost: (lvlMatch[1] ?? "").trim(),
        levelLabel: (lvlMatch[2] ?? "Level 2").trim(),
        paragraphs: [],
      });
    } else {
      sections[sections.length - 1]!.paragraphs.push(line);
    }
  }

  const profile = MTG_RULES_TYPOGRAPHY_PROFILES.verticalColumn;
  const padX = profile.padX;
  const innerW = boxW - padX * 2;
  const headerH = 48;
  const parts: string[] = [];

  // Fit font size so reminder + all level headers + body paragraphs fit comfortably inside boxH.
  let fontSize: number = profile.maxFontSize;
  let remSize = fontSize - 3;
  let layout: {
    remWrapped: WrappedLine[];
    secWrapped: WrappedLine[][][];
    totalH: number;
  } = { remWrapped: [], secWrapped: [], totalH: 0 };

  while (fontSize >= profile.minFontSize) {
    remSize = Math.max(24, fontSize - 3);
    const remWrapped = reminderLine ? wrapParagraph(reminderLine, innerW, remSize) : [];
    const secWrapped = sections.map((sec) =>
      sec.paragraphs.map((p) => wrapParagraph(p, innerW, fontSize)),
    );
    const lh = fontSize * profile.lineHeightScale;
    const remH = remWrapped.length > 0 ? remWrapped.length * (remSize * 1.06) + 18 : 0;
    let h = 12 + remH;
    sections.forEach((sec, si) => {
      if (sec.levelLabel) h += headerH + 10;
      const pBlocks = secWrapped[si] ?? [];
      pBlocks.forEach((lines, pi) => {
        h += lines.length * lh + (pi > 0 ? fontSize * 0.28 : 0);
      });
      h += 12;
    });
    layout = { remWrapped, secWrapped, totalH: h };
    if (h <= boxH - 6) break;
    fontSize -= 1.0;
  }

  const lh = fontSize * profile.lineHeightScale;
  let curY = boxY + 12;
  if (layout.remWrapped.length > 0) {
    const rlh = remSize * 1.06;
    parts.push(
      renderWrappedRichLines(layout.remWrapped, boxX + padX, curY + remSize * 0.85, remSize, rlh, g.boxInk),
    );
    curY += layout.remWrapped.length * rlh + 8;
    parts.push(renderCardCutDivider(boxX + 12, curY, boxW - 24, g.boxInk, `${prefix}-cls-rem`, 0.44));
    curY += 10;
  }

  const midX = boxX + boxW / 2;
  sections.forEach((sec, si) => {
    if (sec.levelLabel) {
      // Authentic Class tinted header bar with centered downward chevron notch
      const barY = curY;
      parts.push(
        `<rect x="${boxX}" y="${barY.toFixed(1)}" width="${boxW}" height="${headerH}" fill="rgba(48,54,50,0.12)"/>`,
      );
      parts.push(
        `<path d="M ${boxX} ${barY.toFixed(1)} L ${(midX - 18).toFixed(1)} ${barY.toFixed(1)} L ${midX.toFixed(1)} ${(barY + 16).toFixed(1)} L ${(midX + 18).toFixed(1)} ${barY.toFixed(1)} L ${(boxX + boxW).toFixed(1)} ${barY.toFixed(1)}" fill="none" stroke="rgba(25,28,26,0.78)" stroke-width="3.2" stroke-linejoin="round"/>`,
      );
      parts.push(
        `<line x1="${boxX}" y1="${(barY + headerH).toFixed(1)}" x2="${boxX + boxW}" y2="${(barY + headerH).toFixed(1)}" stroke="rgba(25,28,26,0.34)" stroke-width="1.8"/>`,
      );
      // Left-aligned activation cost + colon (supports pure mana, mixed mana+text, and non-mana costs)
      const rawCost = formatCardTypography((sec.cost ?? "").trim());
      const levelW = measureCardTextWidth(sec.levelLabel, 34, "display") + 14;
      const costMaxW = Math.max(96, boxW - padX * 2 - levelW);
      let costSize = 33;
      const costText = rawCost ? `${rawCost}:` : ":";
      let costLines = wrapParagraph(costText, costMaxW, costSize);
      while (costLines.length > 1 && costSize > 19) {
        costSize -= 1.5;
        costLines = wrapParagraph(costText, costMaxW, costSize);
      }
      if (costLines.length > 0) {
        const singleCostLine: WrappedLine = {
          segments: costLines.flatMap((l, li) =>
            li > 0 ? [{ kind: "text" as const, value: " " }, ...l.segments] : l.segments,
          ),
          italic: false,
        };
        parts.push(
          renderWrappedRichLines(
            [singleCostLine],
            boxX + padX,
            barY + headerH * 0.69,
            costSize,
            costSize * 1.05,
            g.boxInk,
          ),
        );
      }
      // Right-aligned bold "Level N"
      parts.push(
        `<text x="${(boxX + boxW - padX).toFixed(1)}" y="${(barY + headerH * 0.69).toFixed(1)}" text-anchor="end" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="34" fill="${g.boxInk}">${escapeXml(sec.levelLabel)}</text>`,
      );
      curY += headerH + 10;
    }

    const pBlocks = layout.secWrapped[si] ?? [];
    pBlocks.forEach((lines, pi) => {
      if (pi > 0) curY += fontSize * 0.28;
      parts.push(
        renderWrappedRichLines(lines, boxX + padX, curY + fontSize * 0.85, fontSize, lh, g.boxInk),
      );
      curY += lines.length * lh;
    });
    curY += 12;
  });

  return parts.join("");
}

function renderCompositedCaseText(
  face: CardFaceRenderData,
  g: CompositedFrameGeometry,
  prefix: string,
): string {
  const [boxX, boxY, boxW, boxH] = g.rulesRect;
  const rawLines = formatCardTypography(face.oracleText)
    .replace(/\r\n/g, "\n")
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l.length > 0);
  if (rawLines.length === 0) return "";

  // Group paragraphs into MKM Case bands: Initial / To solve / Solved
  const bands: string[][] = [[]];
  for (const line of rawLines) {
    if (/^(To solve|Solved)\s*[—–-]/i.test(line) && bands[bands.length - 1]!.length > 0) {
      bands.push([line]);
    } else {
      bands[bands.length - 1]!.push(line);
    }
  }

  const profile = MTG_RULES_TYPOGRAPHY_PROFILES.verticalColumn;
  const padX = profile.padX;
  const innerW = boxW - padX * 2;
  let fontSize: number = profile.maxFontSize;
  let wrappedBands: WrappedLine[][][] = [];
  let totalH = 0;

  while (fontSize >= profile.minFontSize) {
    const lh = fontSize * profile.lineHeightScale;
    wrappedBands = bands.map((b) => b.map((p) => wrapParagraph(p, innerW, fontSize)));
    totalH = 0;
    wrappedBands.forEach((pBlocks, bi) => {
      if (bi > 0) totalH += 30;
      pBlocks.forEach((lines, pi) => {
        if (pi > 0) totalH += fontSize * 0.30;
        totalH += lines.length * lh;
      });
    });
    if (totalH <= boxH - profile.padY * 2) break;
    fontSize -= 1.0;
  }

  const lh = fontSize * profile.lineHeightScale;
  const extraGap = Math.max(0, Math.min(28, (boxH - profile.padY * 2 - totalH) / Math.max(1, bands.length + 1)));
  let curY = boxY + profile.padY + extraGap * 0.5;
  const parts: string[] = [];

  wrappedBands.forEach((pBlocks, bi) => {
    if (bi > 0) {
      curY += 14 + extraGap * 0.5;
      parts.push(renderCardCutDivider(boxX + 18, curY, boxW - 36, g.boxInk, `${prefix}-case-${bi}`, 0.44));
      curY += 16 + extraGap * 0.5;
    }
    pBlocks.forEach((lines, pi) => {
      if (pi > 0) curY += fontSize * 0.30;
      parts.push(
        renderWrappedRichLines(lines, boxX + padX, curY + fontSize * 0.85, fontSize, lh, g.boxInk),
      );
      curY += lines.length * lh;
    });
  });

  return parts.join("");
}

function renderCompositedMutateText(
  face: CardFaceRenderData,
  g: CompositedFrameGeometry,
  ptPresent: boolean,
  prefix: string,
): string {
  const [boxX, boxY, boxW, boxH] = g.rulesRect;
  const rawLines = formatCardTypography(face.oracleText)
    .replace(/\r\n/g, "\n")
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l.length > 0);
  const mutateIdx = rawLines.findIndex((l) => /^Mutate\b/i.test(l));
  if (mutateIdx < 0) {
    return renderRulesBoxContent(face, boxX, boxY, boxW, boxH, g.boxInk, g.flavorInk, {
      maxFontSize: 48,
      padX: 12,
      padY: 14,
      ...(ptPresent ? { ptAvoid: { x: 782, y: 1308 } } : {}),
    });
  }

  const mutateLine = rawLines[mutateIdx]!;
  const restLines = rawLines.filter((_, idx) => idx !== mutateIdx);
  const padX = 16;
  const innerW = boxW - padX * 2;
  let mutFontSize = 42;
  let mutWrapped = wrapParagraph(mutateLine, innerW, mutFontSize);
  while (mutWrapped.length * (mutFontSize * 1.07) > boxH * 0.44 && mutFontSize > 24) {
    mutFontSize -= 1.5;
    mutWrapped = wrapParagraph(mutateLine, innerW, mutFontSize);
  }
  const mutLh = mutFontSize * 1.07;
  const mutBandY = boxY - 8;
  const visibleBandH = Math.max(110, Math.min(boxH * 0.48, Math.round(mutWrapped.length * mutLh + 30)));
  const mutBandH = visibleBandH + 8;
  const mutTextStartY = boxY + (visibleBandH - mutWrapped.length * mutLh) / 2 + mutFontSize * 0.85;
  const splitY = mutBandY + mutBandH;
  const restFace: CardFaceRenderData = {
    ...face,
    oracleText: restLines.join("\n"),
  };
  const restH = Math.max(80, boxY + boxH - splitY - 4);
  const flushX = boxX - 8;
  const flushW = boxW + 16;

  return `<g>
    <rect x="${flushX}" y="${mutBandY}" width="${flushW}" height="${mutBandH}" fill="rgba(68,78,96,0.24)"/>
    <line x1="${flushX}" y1="${splitY.toFixed(1)}" x2="${flushX + flushW}" y2="${splitY.toFixed(1)}" stroke="rgba(26,28,32,0.62)" stroke-width="2.2"/>
    <line x1="${flushX}" y1="${(splitY + 2.2).toFixed(1)}" x2="${flushX + flushW}" y2="${(splitY + 2.2).toFixed(1)}" stroke="rgba(255,255,255,0.52)" stroke-width="1.2"/>
    ${renderWrappedRichLines(mutWrapped, boxX + padX, mutTextStartY, mutFontSize, mutLh, g.boxInk)}
    ${renderRulesBoxContent(restFace, boxX, splitY + 4, boxW, restH, g.boxInk, g.flavorInk, {
      maxFontSize: 44,
      padX: 16,
      padY: 14,
      lineHeightScale: 1.07,
      idPrefix: `${prefix}-mut`,
      ...(ptPresent ? { ptAvoid: { x: 782, y: 1308 } } : {}),
    })}
  </g>`;
}

function renderCompositedPrototypeText(
  face: CardFaceRenderData,
  g: CompositedFrameGeometry,
  ptPresent: boolean,
  prefix: string,
): string {
  const [boxX, boxY, boxW, boxH] = g.rulesRect;
  const rawLines = formatCardTypography(face.oracleText)
    .replace(/\r\n/g, "\n")
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l.length > 0);
  const protoIdx = rawLines.findIndex((l) => /^Prototype\b/i.test(l));
  const protoLine = protoIdx >= 0 ? rawLines[protoIdx]! : "";
  const parsed = /^Prototype\s+((?:\{[^}]+\})+)\s*[—–-]\s*([0-9*X+]+)\/([0-9*X+]+)\s*(.*)$/i.exec(
    protoLine,
  );
  const protoCost = (face.prototypeManaCost?.trim() || parsed?.[1] || "").trim();
  const protoPower = (face.prototypePower?.trim() || parsed?.[2] || "").trim();
  const protoToughness = (face.prototypeToughness?.trim() || parsed?.[3] || "").trim();
  const protoPt = protoPower || protoToughness ? `${protoPower || "0"}/${protoToughness || "0"}` : "";
  const protoRem =
    parsed?.[4]?.trim() ||
    "(You may cast this spell with different mana cost, color, and size. It keeps its abilities and types.)";

  const costColors = new Set<string>();
  for (const c of ["W", "U", "B", "R", "G"]) {
    if (protoCost.toUpperCase().includes(`{${c}`) || protoCost.toUpperCase().includes(`/${c}`)) {
      costColors.add(c);
    }
  }
  const colorKey =
    costColors.size > 1 ? "gold" : costColors.size === 1 ? Array.from(costColors)[0]! : "B";
  const protoPtInk = colorKey === "W" ? "#141210" : "#ffffff";

  const protoGeom = MEASURED_FRAME_GEOMETRY.prototype;
  const insetProfile = MTG_RULES_TYPOGRAPHY_PROFILES.compactStrip;
  const bodyProfile = MTG_RULES_TYPOGRAPHY_PROFILES.compactBand;
  const [leftTextX, bandY, leftTextW, bandH] = protoGeom.textRect;
  const [manaCx, manaCy] = protoGeom.manaCenter;
  const [ptCx, ptCy] = protoGeom.ptCenter;

  const headerRich = `Prototype ${protoRem}`;
  let protoFontSize: number = insetProfile.maxFontSize;
  let protoWrapped = wrapParagraph(headerRich, leftTextW, protoFontSize);
  while (
    protoWrapped.length * (protoFontSize * insetProfile.lineHeightScale) > bandH - insetProfile.padY * 2 &&
    protoFontSize > insetProfile.minFontSize
  ) {
    protoFontSize -= 1.0;
    protoWrapped = wrapParagraph(headerRich, leftTextW, protoFontSize);
  }
  const protoLh = protoFontSize * insetProfile.lineHeightScale;
  const protoStartY = bandY + (bandH - protoWrapped.length * protoLh) / 2 + protoFontSize * 0.84;

  // Center Prototype mana symbols cleanly inside the measured BRO mana capsule cavity
  const manaTokens = parseManaTokens(protoCost);
  const manaSymSize = manaTokens.length > 4 ? 32 : 41;
  const manaGap = 4;
  const manaTotalW =
    manaTokens.length * manaSymSize + Math.max(0, manaTokens.length - 1) * manaGap;
  let mx = manaCx - manaTotalW / 2;
  const manaTopY = manaCy - manaSymSize / 2;
  const manaParts: string[] = [];
  for (const tok of manaTokens) {
    manaParts.push(renderInlineSymbol(tok, mx, manaTopY, manaSymSize, true));
    mx += manaSymSize + manaGap;
  }

  const restLines = rawLines.filter((_, idx) => idx !== protoIdx);
  const restFace: CardFaceRenderData = { ...face, oracleText: restLines.join("\n") };
  const restY = protoGeom.bandBottomY + 5;
  const restH = Math.max(80, boxY + boxH - restY);
  const protoPtSize = 58;

  return `<g>
    ${renderWrappedRichLines(protoWrapped, leftTextX, protoStartY, protoFontSize, protoLh, g.boxInk)}
    ${protoCost ? manaParts.join("") : ""}
    ${protoPt ? renderPtText(protoPt, ptCx, opticalBaselineFromCenter(ptCy, protoPtSize), protoPtSize, protoPtInk) : ""}
    ${renderRulesBoxContent(restFace, boxX, restY, boxW, restH, g.boxInk, g.flavorInk, {
      maxFontSize: bodyProfile.maxFontSize + 2,
      minFontSize: bodyProfile.minFontSize,
      padX: bodyProfile.padX,
      padY: bodyProfile.padY + 2,
      lineHeightScale: bodyProfile.lineHeightScale,
      idPrefix: `${prefix}-proto`,
      ...(ptPresent ? { ptAvoid: { x: 782, y: 1308 } } : {}),
    })}
  </g>`;
}

function renderCompositedLevelerText(
  face: CardFaceRenderData,
  g: CompositedFrameGeometry,
): string {
  const rawLines = formatCardTypography(face.oracleText)
    .replace(/\r\n/g, "\n")
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l.length > 0);

  // Parse into [band1, band2, band3] following standard Scryfall LEVEL format:
  //   Level up {1} (...)
  //   LEVEL 3-7
  //   4/4
  //   Protection from instants
  //   LEVEL 8+
  //   6/6
  //   Protection from everything
  const band1Lines: string[] = [];
  const levelBands: Array<{ label: string; pt: string; abilities: string[] }> = [];
  let curBand: { label: string; pt: string; abilities: string[] } | null = null;
  for (const line of rawLines) {
    const lm = /^LEVEL\s+(\d+[\s\u2013-]\d+|\d+\+)\s*$/i.exec(line);
    if (lm) {
      curBand = { label: (lm[1] ?? "").trim().replace(/-/g, "\u2013"), pt: "", abilities: [] };
      levelBands.push(curBand);
    } else if (curBand) {
      if (!curBand.pt && /^[0-9*X+]+\/[0-9*X+]+$/i.test(line)) {
        curBand.pt = line;
      } else {
        curBand.abilities.push(line);
      }
    } else {
      band1Lines.push(line);
    }
  }

  const parts: string[] = [];
  const basePt =
    face.power?.trim() || face.toughness?.trim()
      ? `${face.power?.trim() || "0"}/${face.toughness?.trim() || "0"}`
      : "";
  const levGeom = MEASURED_FRAME_GEOMETRY.leveler;
  const band1Profile = MTG_RULES_TYPOGRAPHY_PROFILES.compactBand;
  const stripProfile = MTG_RULES_TYPOGRAPHY_PROFILES.compactStrip;
  const levelPtSize = 58;

  // Band 1: measured rules band + baked P/T cavity center
  if (band1Lines.length > 0) {
    const [b1x, b1y, b1w, b1h] = levGeom.band1RulesRect;
    parts.push(
      renderRulesBoxContent(
        { ...face, oracleText: band1Lines.join("\n"), flavorText: null },
        b1x,
        b1y,
        b1w,
        b1h,
        g.boxInk,
        g.flavorInk,
        {
          maxFontSize: band1Profile.maxFontSize + 4,
          minFontSize: band1Profile.minFontSize,
          padX: stripProfile.padX,
          padY: stripProfile.padY,
          lineHeightScale: stripProfile.lineHeightScale,
          leftAlignShort: true,
        },
      ),
    );
  }
  if (basePt) {
    const [pt1x, pt1y] = levGeom.band1PtCenter;
    parts.push(renderPtText(basePt, pt1x, opticalBaselineFromCenter(pt1y, levelPtSize), levelPtSize, g.ptInk));
  }

  // Band 2 & Band 3: measured left arrow chevrons, ability bands, and right P/T cavities
  levGeom.bands.forEach((spec, idx) => {
    const b = levelBands[idx];
    if (!b) return;
    const [chevX, chevY] = spec.chevronCenter;
    parts.push(
      `<text x="${chevX.toFixed(1)}" y="${(chevY - 14).toFixed(1)}" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="18" letter-spacing="1.0" fill="${g.boxInk}">LEVEL</text>`,
    );
    const rangeSize = b.label.length >= 5 ? 30 : 37;
    parts.push(
      `<text x="${chevX.toFixed(1)}" y="${(chevY + 22).toFixed(1)}" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${rangeSize}" fill="${g.boxInk}">${escapeXml(b.label)}</text>`,
    );
    if (b.abilities.length > 0) {
      const [rx, ry, rw, rh] = spec.rulesRect;
      parts.push(
        renderRulesBoxContent(
          { ...face, oracleText: b.abilities.join("\n"), flavorText: null },
          rx,
          ry,
          rw,
          rh,
          g.boxInk,
          g.flavorInk,
          {
            maxFontSize: stripProfile.maxFontSize,
            minFontSize: stripProfile.minFontSize,
            padX: stripProfile.padX - 2,
            padY: stripProfile.padY,
            lineHeightScale: stripProfile.lineHeightScale,
            leftAlignShort: true,
          },
        ),
      );
    }
    if (b.pt) {
      const [ptx, pty] = spec.ptCenter;
      parts.push(renderPtText(b.pt, ptx, opticalBaselineFromCenter(pty, levelPtSize), levelPtSize, g.ptInk));
    }
  });

  return parts.join("");
}

function renderCompositedStationText(
  face: CardFaceRenderData,
  g: CompositedFrameGeometry,
  ptPresent: boolean,
  palette: FramePalette,
  prefix: string,
): string {
  const [boxX, boxY, boxW, boxH] = g.rulesRect;
  const rawLines = formatCardTypography(face.oracleText)
    .replace(/\r\n/g, "\n")
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l.length > 0);

  const baseLines: string[] = [];
  const tiers: Array<{ threshold: string; text: string }> = [];
  for (const line of rawLines) {
    const m = /^(\d+\+)\s*\|\s*(.*)$/.exec(line);
    if (m) {
      tiers.push({ threshold: m[1] ?? "8+", text: (m[2] ?? "").trim() });
    } else {
      baseLines.push(line);
    }
  }

  const tierH = tiers.length >= 2 ? 96 : 108;
  const tiersTotalH = tiers.length * tierH;
  const baseH = Math.max(96, boxH - tiersTotalH - (tiers.length > 0 ? 8 : 0));
  const parts: string[] = [];

  if (baseLines.length > 0) {
    parts.push(
      renderRulesBoxContent(
        { ...face, oracleText: baseLines.join("\n") },
        boxX,
        boxY,
        boxW,
        baseH,
        g.boxInk,
        g.flavorInk,
        {
          maxFontSize: 45,
          minFontSize: 22,
          padX: 16,
          padY: 12,
          lineHeightScale: 1.06,
          idPrefix: `${prefix}-stn`,
        },
      ),
    );
  }

  const ptText = ptPresent
    ? `${face.power?.trim() || "0"}/${face.toughness?.trim() || "0"}`
    : "";
  const rimColor = palette.pinlineStart;

  tiers.forEach((tier, ti) => {
    const rowY = boxY + boxH - tiersTotalH + ti * tierH;
    const midY = rowY + tierH / 2;
    const isLast = ti === tiers.length - 1;
    parts.push(
      `<rect x="${boxX}" y="${rowY.toFixed(1)}" width="${boxW}" height="${tierH}" fill="rgba(16,22,26,0.12)"/>`,
    );
    parts.push(
      `<line x1="${boxX}" y1="${rowY.toFixed(1)}" x2="${boxX + boxW}" y2="${rowY.toFixed(1)}" stroke="rgba(22,28,32,0.42)" stroke-width="2"/>`,
    );
    // Left dark octagonal/rounded charge-threshold badge straddling the left rules-box edge
    const cx = 74;
    const badgeR = 36;
    parts.push(
      `<circle cx="${cx}" cy="${midY.toFixed(1)}" r="${badgeR}" fill="#1a1f24" stroke="${rimColor}" stroke-width="5.5"/>`,
    );
    parts.push(
      `<circle cx="${cx}" cy="${midY.toFixed(1)}" r="${badgeR - 4}" fill="none" stroke="rgba(12,15,18,0.75)" stroke-width="2"/>`,
    );
    const thFont = tier.threshold.length >= 3 ? 31 : 36;
    parts.push(
      `<text x="${cx}" y="${(midY + thFont * 0.36).toFixed(1)}" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${thFont}" fill="#f6f4ee">${escapeXml(tier.threshold)}</text>`,
    );

    const textRight = isLast && ptText ? 786 : boxX + boxW - 18;
    const textX = 128;
    const textW = Math.max(160, textRight - textX);
    if (tier.text) {
      parts.push(
        renderRulesBoxContent(
          { ...face, oracleText: tier.text, flavorText: null },
          textX,
          rowY + 4,
          textW,
          tierH - 8,
          g.boxInk,
          g.flavorInk,
          { maxFontSize: 44, minFontSize: 22, padX: 8, padY: 6, lineHeightScale: 1.06, leftAlignShort: true },
        ),
      );
    }

    if (isLast && ptText) {
      const pillW = 186;
      const pillH = 74;
      const pillX = 798;
      const pillY = midY - pillH / 2;
      parts.push(
        `<rect x="${pillX}" y="${pillY.toFixed(1)}" width="${pillW}" height="${pillH}" rx="20" fill="#1a1f24" stroke="${rimColor}" stroke-width="5.5"/>`,
      );
      parts.push(
        `<rect x="${pillX + 4}" y="${(pillY + 4).toFixed(1)}" width="${pillW - 8}" height="${pillH - 8}" rx="16" fill="none" stroke="rgba(12,15,18,0.75)" stroke-width="2.2"/>`,
      );
      parts.push(renderPtText(ptText, pillX + pillW / 2, midY + 18, 52, "#f7f5f0"));
    }
  });

  return parts.join("");
}

/** Align the raster shields, ability text and translucent bands in card space. */
export function planeswalkerBands(text: string, borderless: boolean) {
  const lines = formatCardTypography(text).split(/\r?\n/).map((s) => s.trim()).filter(Boolean);
  // Bordered masters have printed separators. The borderless master leaves
  // the panel open, so its bands can adapt to differences in ability length.
  const edges = !borderless && lines.length === 4 ? [823, 961, 1084, 1207, 1346]
    : !borderless && lines.length === 3 ? [922, 1051, 1181, 1346]
    : null;
  const rows = lines.map((line, index) => {
    const match = /^([+\u2212-]?(?:\d+|X)):\s*(.*)$/i.exec(line);
    const badge = match?.[1]?.replace("-", "−");
    const body = match?.[2] ?? line;
    const x = badge ? 172 : borderless ? 149 : 111;
    const width = (index === lines.length - 1 ? 862 : 966) - x;
    const weight = borderless ? Math.max(2, wrapParagraph(body, width, 43).length) : 1;
    return { badge, body, x, width, weight };
  });
  const total = rows.reduce((sum, row) => sum + row.weight, 0);
  // Reserve space for every shield before allocating the remaining height by line count.
  const start = rows.length > 3 ? 826 : 926;
  const height = 1350 - start;
  const minimum = Math.min(92, height / Math.max(1, rows.length));
  const extra = height - minimum * rows.length;
  const boundary = (i: number, used: number) =>
    edges?.[i] ?? Math.round(start + minimum * i + extra * used / total);
  let used = 0;
  return rows.map((row, i) => {
    const top = boundary(i, used);
    used += row.weight;
    const bottom = boundary(i + 1, used);
    return { ...row, top, bottom, cy: Math.round((top + bottom) / 2) };
  });
}

function renderCompositedPlaneswalkerRules(
  face: CardFaceRenderData,
  g: CompositedFrameGeometry,
  borderless: boolean,
): string {
  const bands = planeswalkerBands(face.oracleText, borderless);
  return bands.map(({ badge, x, width, top, bottom, cy, body }) => {
    let size = bands.length > 3 ? 41 : 44;
    let lines = wrapParagraph(body, width, size);
    while (lines.length * size * 1.04 > bottom - top - 3 && size > 22) {
      size--;
      lines = wrapParagraph(body, width, size);
    }
    const lh = size * 1.04;
    const y = cy - (lines.length - 1) * lh / 2 + size * 0.34;
    const label = badge
      ? `<text x="94" y="${cy + (badge.startsWith("+") ? 10 : 7)}" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${badge.length > 2 ? 32 : 38}" fill="#fbf7ee">${escapeXml(badge)}</text>
        <text x="155" y="${cy + size * 0.28}" font-family="${CARD_FONT_FAMILIES.body}" font-size="${size}" fill="${g.boxInk}">:</text>`
      : "";
    return label + renderWrappedRichLines(lines, x, y, size, lh, g.boxInk);
  }).join("");
}

function renderMeldBadge(cx: number, cy: number): string {
  // Authentic Eldritch Moon / Brothers' War circular Meld pair emblem
  return `<g>
    <circle cx="${cx}" cy="${cy}" r="36" fill="#18191d" stroke="#d5d1c8" stroke-width="3.2"/>
    <path d="M ${cx} ${cy - 22} L ${cx + 18} ${cy - 4} L ${cx + 9} ${cy + 2} L ${cx + 12} ${cy + 20} L ${cx + 4} ${cy + 13} L ${cx} ${cy + 22} L ${cx - 4} ${cy + 13} L ${cx - 12} ${cy + 20} L ${cx - 9} ${cy + 2} L ${cx - 18} ${cy - 4} Z" fill="#f3efe6" stroke="#18191d" stroke-width="1.2" stroke-linejoin="round"/>
  </g>`;
}

function renderCompositedDungeonMap(
  face: CardFaceRenderData,
  g: CompositedFrameGeometry,
): string {
  const [boxX, boxY, boxW, boxH] = g.rulesRect;
  const rawLines = formatCardTypography(face.oracleText)
    .replace(/\r\n/g, "\n")
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l.length > 0);
  if (rawLines.length === 0) return "";

  type DungeonRoom = { title: string; effect: string };
  const tiers: DungeonRoom[][] = rawLines.map((line) =>
    line
      .split("|")
      .map((cell) => cell.trim())
      .filter((cell) => cell.length > 0)
      .map((cell) => {
        const m = /^([^—–:]+?)\s*(?:[—–:]|\s-\s)\s*(.+)$/.exec(cell);
        if (m) {
          return { title: (m[1] ?? "").trim(), effect: (m[2] ?? "").trim() };
        }
        return { title: cell, effect: "" };
      }),
  );

  const tierCount = tiers.length;
  // Weight each tier height slightly by max text length so dense middle tiers get room
  const weights = tiers.map((row) => {
    const maxLen = Math.max(...row.map((r) => r.title.length + r.effect.length));
    return row.length >= 3 ? Math.max(1.32, 0.9 + maxLen / 80) : Math.max(0.82, 0.72 + maxLen / 110);
  });
  const totalW = weights.reduce((a, b) => a + b, 0);
  const tierHeights = weights.map((w) => (boxH * w) / totalW);

  const wallW = 14;
  const parts: string[] = [];
  // Outer beveled stone wall around entire dungeon map
  parts.push(
    `<rect x="${boxX}" y="${boxY}" width="${boxW}" height="${boxH}" fill="none" stroke="#26231e" stroke-width="${wallW}" stroke-linejoin="miter"/>`,
    `<rect x="${boxX + 3}" y="${boxY + 3}" width="${boxW - 6}" height="${boxH - 6}" fill="none" stroke="#6d685f" stroke-width="2.4"/>`,
  );

  let curY = boxY;
  const tierGeoms: Array<{ y: number; h: number; rooms: Array<{ x: number; w: number }> }> = [];

  tiers.forEach((rooms, ti) => {
    const th = tierHeights[ti]!;
    const roomW = boxW / rooms.length;
    const roomGeoms: Array<{ x: number; w: number }> = [];

    rooms.forEach((room, ri) => {
      const rx = boxX + ri * roomW;
      roomGeoms.push({ x: rx, w: roomW });
      const shade = (ti + ri) % 2 === 0 ? "rgba(232,226,214,0.34)" : "rgba(182,175,165,0.40)";
      parts.push(
        `<rect x="${(rx + wallW / 2).toFixed(1)}" y="${(curY + wallW / 2).toFixed(1)}" width="${Math.max(20, roomW - wallW).toFixed(1)}" height="${Math.max(20, th - wallW).toFixed(1)}" fill="${shade}"/>`,
      );
      // Inner vertical stone wall between side-by-side rooms
      if (ri > 0) {
        parts.push(
          `<line x1="${rx.toFixed(1)}" y1="${curY.toFixed(1)}" x2="${rx.toFixed(1)}" y2="${(curY + th).toFixed(1)}" stroke="#26231e" stroke-width="${wallW}"/>`,
          `<line x1="${rx.toFixed(1)}" y1="${curY.toFixed(1)}" x2="${rx.toFixed(1)}" y2="${(curY + th).toFixed(1)}" stroke="#6b655c" stroke-width="2.2"/>`,
        );
      }

      // Fit room title + room effect centered vertically inside the chamber
      const padX = rooms.length >= 3 ? 16 : 26;
      const innerW = Math.max(80, roomW - wallW - padX * 2);
      const innerH = Math.max(60, th - wallW - 26);
      const cx = rx + roomW / 2;

      let titleFont = rooms.length >= 3 ? 35 : 40;
      let effFont = rooms.length >= 3 ? 30 : 35;
      let titleLines = wrapParagraph(room.title, innerW, titleFont);
      let effLines = room.effect ? wrapParagraph(room.effect, innerW, effFont) : [];
      while (titleFont > 22) {
        const blockH =
          titleLines.length * (titleFont * 1.05) +
          (effLines.length > 0 ? 8 + effLines.length * (effFont * 1.08) : 0);
        if (blockH <= innerH) break;
        titleFont -= 2;
        effFont = Math.max(20, effFont - 2);
        titleLines = wrapParagraph(room.title, innerW, titleFont);
        effLines = room.effect ? wrapParagraph(room.effect, innerW, effFont) : [];
      }

      const tLh = titleFont * 1.05;
      const eLh = effFont * 1.08;
      const gap = effLines.length > 0 ? 8 : 0;
      const blockH = titleLines.length * tLh + gap + effLines.length * eLh;
      let yCursor = curY + (th - blockH) / 2 + titleFont * 0.78;

      for (const tl of titleLines) {
        const txt = tl.segments.map((s) => (s.kind === "text" ? s.value : "")).join("");
        parts.push(
          `<text x="${cx.toFixed(1)}" y="${yCursor.toFixed(1)}" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${titleFont.toFixed(1)}" fill="#141210">${escapeXml(txt)}</text>`,
        );
        yCursor += tLh;
      }
      if (effLines.length > 0) {
        yCursor += gap - titleFont * 0.78 + effFont * 0.78;
        parts.push(
          renderWrappedRichLines(effLines, rx + padX, yCursor, effFont, eLh, "#1a1714", cx),
        );
      }
    });

    // Horizontal stone wall below this tier
    if (ti < tierCount - 1) {
      const wy = curY + th;
      parts.push(
        `<line x1="${boxX}" y1="${wy.toFixed(1)}" x2="${boxX + boxW}" y2="${wy.toFixed(1)}" stroke="#26231e" stroke-width="${wallW}"/>`,
        `<line x1="${boxX}" y1="${wy.toFixed(1)}" x2="${boxX + boxW}" y2="${wy.toFixed(1)}" stroke="#6b655c" stroke-width="2.2"/>`,
      );
    }

    tierGeoms.push({ y: curY, h: th, rooms: roomGeoms });
    curY += th;
  });

  // Render authentic white-filled dark-outlined downward doorway triangles between adjacent tiers
  for (let ti = 0; ti < tierGeoms.length - 1; ti += 1) {
    const upper = tierGeoms[ti]!;
    const lower = tierGeoms[ti + 1]!;
    const wallY = upper.y + upper.h;
    const doorXs: number[] = [];
    if (upper.rooms.length === 1 && lower.rooms.length > 1) {
      lower.rooms.forEach((lr) => doorXs.push(lr.x + lr.w / 2));
    } else if (lower.rooms.length === 1 && upper.rooms.length > 1) {
      upper.rooms.forEach((ur) => doorXs.push(ur.x + ur.w / 2));
    } else {
      // Connect overlapping rooms between tiers
      for (const ur of upper.rooms) {
        for (const lr of lower.rooms) {
          const ovLeft = Math.max(ur.x, lr.x);
          const ovRight = Math.min(ur.x + ur.w, lr.x + lr.w);
          if (ovRight - ovLeft >= 40) {
            doorXs.push((ovLeft + ovRight) / 2);
          }
        }
      }
    }
    for (const dx of doorXs) {
      parts.push(
        `<polygon points="${(dx - 20).toFixed(1)},${(wallY - 7).toFixed(1)} ${(dx + 20).toFixed(1)},${(wallY - 7).toFixed(1)} ${dx.toFixed(1)},${(wallY + 15).toFixed(1)}" fill="#f6f3ec" stroke="#1c1915" stroke-width="3.6" stroke-linejoin="round"/>`,
      );
    }
  }

  return parts.join("");
}

function renderCompositedCardFaceSvg(
  input: CardFaceFrameInput,
  compositedFrameUrl: string,
  g: CompositedFrameGeometry,
): string {
  const { layout, rarity } = input;
  const caps = g.showcaseFamily === "memory" || g.showcaseFamily === "panel";
  const face = caps
    ? { ...input.face, name: input.face.name.toUpperCase(), typeLine: input.face.typeLine.toUpperCase() }
    : input.face;
  const palette = resolveFramePalette(face, input.frameAccent ?? "auto");
  const prefix = input.idPrefix ?? "swcard";
  const clipId = `${prefix}-art-clip`;
  const faceIndex = input.faceIndex ?? 0;

  const reverseHint = face.reverseFaceHint ?? (layout === "modal_dfc" && input.secondaryFace
    ? deriveReverseHint(input.secondaryFace)
    : null);
  const effectiveLayout = resolveEffectiveFaceLayout(layout, face, input.secondaryFace);
  const isPlaneswalker = effectiveLayout === "planeswalker";
  const isSaga = effectiveLayout === "saga";
  const isClass = effectiveLayout === "class";
  const isCase = effectiveLayout === "case";
  const isAdventure = effectiveLayout === "adventure" && Boolean(input.secondaryFace);
  const isOmen = effectiveLayout === "omen" && Boolean(input.secondaryFace);
  const isRoom = effectiveLayout === "room" && Boolean(input.secondaryFace);
  const isSplit = effectiveLayout === "split" && Boolean(input.secondaryFace);
  const isAftermath = effectiveLayout === "aftermath" && Boolean(input.secondaryFace);
  const isFlip = effectiveLayout === "flip" && Boolean(input.secondaryFace);
  const isMutate = effectiveLayout === "mutate";
  const isPrototype = effectiveLayout === "prototype";
  const isLeveler = effectiveLayout === "leveler";
  const isStation = effectiveLayout === "station";
  const isEmblem = effectiveLayout === "emblem";
  const isMeld = effectiveLayout === "meld";
  const isDungeon = effectiveLayout === "dungeon";
  const isPlane = effectiveLayout === "plane";
  const isPhenomenon = effectiveLayout === "phenomenon";
  const isScheme = effectiveLayout === "scheme";
  const isConspiracy = effectiveLayout === "conspiracy";
  const typeLower = face.typeLine.toLowerCase();
  const isBattle = /\bbattle\b/.test(typeLower) || Boolean(face.defense?.trim());
  const isFullArtBasic =
    input.frameStyle === "full_art" && typeLower.includes("basic") && typeLower.includes("land");
  const isTokenFrame =
    effectiveLayout === "token" && input.frameStyle !== "retro" && input.frameStyle !== "borderless";

  const [artX, artY, artW, artH] = g.artRect;
  // Pad only the <clipPath> slightly to avoid anti-aliased hairline gaps under frame bevels,
  // while keeping the rendered <image> strictly at the calibrated printed artRect.
  const clipPad = g.artClipRadius > 0 ? 0 : 2;
  const clipX = Math.max(0, artX - clipPad);
  const clipY = Math.max(0, artY - clipPad);
  const clipW = Math.min(CARD_WIDTH - clipX, artW + clipPad * 2);
  const clipH = Math.min(CARD_HEIGHT - clipY, artH + clipPad * 2);
  const embeddedStyleSvg = input.embeddedFontCss
    ? `<style>${input.embeddedFontCss}</style>`
    : "";

  const isNonCreaturePw =
    isPlaneswalker && !face.typeLine.toLowerCase().includes("creature");
  const ptPresent =
    !isNonCreaturePw && Boolean(face.power?.trim() || face.toughness?.trim());
  const loyaltyPresent = Boolean(face.loyalty?.trim());
  const defensePresent = Boolean(face.defense?.trim());
  const hasBottomRightBadge = ptPresent || loyaltyPresent || defensePresent;

  // Landscape Battle - Siege cards render rotated 90 deg CCW inside 1482x1062 landscape space
  // matching printed March of the Machine Battles, with upright holo stamp & collector footer.
  if (isBattle) {
    const battleMana = renderManaCostBar(face.manaCost, g.manaRightX, g.manaCenterY, g.manaSymbolSize, 5);
    const battleTitleSize = fitSingleLineFontSize(
      face.name || "Untitled Battle",
      Math.max(240, g.manaRightX - g.titleX - battleMana.totalWidth - 18),
      52,
      28,
      "display",
    );
    const battleTypeSize = fitSingleLineFontSize(face.typeLine, 1140, 44, 24, "display");
    const [bx, by, bw, bh] = g.rulesRect;
    const [dx, dy] = g.loyaltyCenter;
    const battleStamp = resolveEffectiveSecurityStamp(input, true);
    const battleHoloSvg =
      battleStamp !== "none" ? renderSecurityStamp(battleStamp, 531, 1380, prefix) : "";
    const battleFooterSvg = renderCollectorFooter(input, g, false);

    return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${CARD_WIDTH} ${CARD_HEIGHT}" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" style="display:block;width:100%;height:100%">
  <defs>
    ${embeddedStyleSvg}
    <clipPath id="${clipId}"><rect x="${artX}" y="${artY}" width="${artW}" height="${artH}"/></clipPath>
  </defs>
  <rect x="0" y="0" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" rx="50" fill="#14120e"/>
  <g transform="translate(0,${CARD_HEIGHT}) rotate(-90)">
    ${face.artUrl && g.illustrationRect
      ? renderRegisteredArt(face, palette, clipId, g.illustrationRect)
      : renderArtWindow(face.artUrl, artX, artY, artW, artH, face.cropX ?? 0, face.cropY ?? 0, face.zoom ?? 1, palette, clipId)}
  </g>
  <image href="${escapeXml(compositedFrameUrl)}" x="0" y="0" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" preserveAspectRatio="none"/>
  <g transform="translate(0,${CARD_HEIGHT}) rotate(-90)">
    <text x="${g.titleX}" y="${g.titleBaselineY}" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${battleTitleSize}" fill="#110f0d">${escapeXml(face.name || "Untitled Battle")}</text>
    ${battleMana.svg}
    <text x="${g.typeX}" y="${g.typeBaselineY}" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${battleTypeSize}" fill="#110f0d">${escapeXml(face.typeLine)}</text>
    ${renderRarityEmblem(rarity, g.rarityCenterX, g.rarityCenterY, input.setSymbolPath, input.setSymbolUrl, `${prefix}-btl`, 0.92)}
    ${renderRulesBoxContent(face, bx, by, bw, bh, g.boxInk, g.flavorInk, { maxFontSize: 44, padX: 16, padY: 12, lineHeightScale: 1.06, ptAvoid: { x: 1320, y: 905 }, idPrefix: `${prefix}-btl` })}
    ${defensePresent ? `<text x="${dx}" y="${dy + 19}" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="56" fill="#faf5eb">${escapeXml(face.defense!.trim())}</text>` : ""}
  </g>
  ${battleHoloSvg}
  ${battleFooterSvg}
</svg>`;
  }

  // Landscape Planechase Plane & Phenomenon cards render rotated -90 deg CCW inside 1482x1062
  // landscape space matching printed Planechase & Scryfall orientation.
  if (isPlane || isPhenomenon) {
    const planeTitleSize = fitSingleLineFontSize(
      face.name || (isPhenomenon ? "Untitled Phenomenon" : "Untitled Plane"),
      1120,
      54,
      28,
      "display",
    );
    const planeTypeSize = fitSingleLineFontSize(face.typeLine, 680, 38, 22, "display");
    const c = resolveCollectorFields(input);
    const numStr = c.total ? `${c.number}/${c.total}` : c.number;
    const planeCredit = `${numStr} ${c.setCode} \u2022 ${c.language}   ${c.copyright}`;

    const rawLines = formatCardTypography(face.oracleText)
      .replace(/\r\n/g, "\n")
      .split("\n")
      .map((l) => l.trim())
      .filter((l) => l.length > 0);
    const chaosIdx = isPlane
      ? rawLines.findIndex((l) => /\bwhenever you roll \{chaos\}|\bwhenever chaos ensues/i.test(l))
      : -1;

    let planeRulesSvg = "";
    if (isPlane && chaosIdx >= 0) {
      const topLines = rawLines.slice(0, chaosIdx).join("\n");
      const chaosLines = rawLines.slice(chaosIdx).join("\n");
      const topFace = { ...face, oracleText: topLines, flavorText: null };
      const botFace = { ...face, oracleText: chaosLines, flavorText: null };
      const hasTop = topLines.length > 0;
      const splitY = hasTop ? 866 : 764;
      const botH = 994 - splitY;
      const chaosMidY = splitY + botH / 2;
      planeRulesSvg = `
        ${hasTop ? renderRulesBoxContent(topFace, 152, 764, 1178, splitY - 766, g.boxInk, g.flavorInk, { maxFontSize: 38, minFontSize: 22, padX: 16, padY: 10, lineHeightScale: 1.07, leftAlignShort: true, idPrefix: `${prefix}-pl-t` }) : ""}
        <rect x="136" y="${splitY}" width="1210" height="${botH}" fill="rgba(128,118,104,0.18)"/>
        <line x1="140" y1="${splitY}" x2="1342" y2="${splitY}" stroke="rgba(40,34,26,0.34)" stroke-width="2"/>
        ${renderInlineSymbol("{CHAOS}", 164, chaosMidY - 34, 68, false)}
        ${renderRulesBoxContent(botFace, 246, splitY + 4, 1084, botH - 8, g.boxInk, g.flavorInk, { maxFontSize: 38, minFontSize: 22, padX: 10, padY: 8, lineHeightScale: 1.07, leftAlignShort: true, idPrefix: `${prefix}-pl-c` })}
      `;
    } else {
      planeRulesSvg = renderRulesBoxContent(face, 152, 764, 1178, 228, g.boxInk, g.flavorInk, {
        maxFontSize: 38,
        minFontSize: 21,
        padX: 16,
        padY: 10,
        lineHeightScale: 1.06,
        leftAlignShort: true,
        idPrefix: `${prefix}-pl-all`,
      });
    }

    return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${CARD_WIDTH} ${CARD_HEIGHT}" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" style="display:block;width:100%;height:100%">
  <defs>
    ${embeddedStyleSvg}
    <clipPath id="${clipId}"><rect x="${artX}" y="${artY}" width="${artW}" height="${artH}" rx="22"/></clipPath>
  </defs>
  <rect x="0" y="0" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" rx="50" fill="#14120e"/>
  <g transform="translate(0,${CARD_HEIGHT}) rotate(-90)">
    ${renderArtWindow(face.artUrl, artX, artY, artW, artH, face.cropX ?? 0, face.cropY ?? 0, face.zoom ?? 1, palette, clipId)}
  </g>
  <image href="${escapeXml(compositedFrameUrl)}" x="0" y="0" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" preserveAspectRatio="none"/>
  <g transform="translate(0,${CARD_HEIGHT}) rotate(-90)">
    <text x="741" y="109" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${planeTitleSize}" fill="#141210">${escapeXml(face.name || "Untitled Plane")}</text>
    <text x="741" y="741" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${planeTypeSize}" fill="#141210">${escapeXml(face.typeLine)}</text>
    ${renderRarityEmblem(rarity, 1118, 729, input.setSymbolPath, input.setSymbolUrl, `${prefix}-pl`, 0.72)}
    ${planeRulesSvg}
    ${c.artist ? `<text x="741" y="1020" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.smallCaps}" font-size="22" font-weight="700" fill="#f3efe6">${escapeXml(c.artist)}</text>` : ""}
    <text x="741" y="1044" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.collector}" font-size="20" fill="#d8d3c8">${escapeXml(planeCredit)}</text>
  </g>
</svg>`;
  }

  // Duskmourn Room split permanent: landscape 1482x1062 rotated -90deg CCW onto portrait 1062x1482
  // with two door headers, wide shared art window, dark shared "Enchantment — Room" type bar +
  // unlock reminder banner, and two separate door rules boxes.
  if (isRoom && input.secondaryFace) {
    const left = face;
    const right = input.secondaryFace;
    const stripRoomReminder = (txt: string) =>
      txt
        .replace(/\r\n/g, "\n")
        .split("\n")
        .filter((l) => !/^\(You may cast either half\./i.test(l.trim()))
        .join("\n")
        .trim();
    const reminderMatch =
      /\(You may cast either half\.[^)]*\)/i.exec(left.oracleText) ??
      /\(You may cast either half\.[^)]*\)/i.exec(right.oracleText);
    const roomReminder = formatCardTypography(
      reminderMatch?.[0] ??
        "(You may cast either half. That door unlocks on the battlefield. As a sorcery, you may pay the mana cost of a locked door to unlock it.)",
    );
    const leftDoor = { ...left, oracleText: stripRoomReminder(left.oracleText) };
    const rightDoor = { ...right, oracleText: stripRoomReminder(right.oracleText) };

    const leftPal = resolveFramePalette(left, input.frameAccent ?? "auto");
    const rightPal = resolveFramePalette(right, input.secondaryFrameAccent ?? "auto");
    const sharedArt = Boolean(left.artUrl) && (!right.artUrl || right.artUrl === left.artUrl);

    const leftMana = renderManaCostBar(left.manaCost, 720, 90, 44, 4);
    const rightMana = renderManaCostBar(right.manaCost, 1398, 90, 44, 4);
    const leftTitleSize = fitSingleLineFontSize(
      left.name,
      Math.max(160, 720 - 154 - leftMana.totalWidth - 14),
      49,
      26,
      "display",
    );
    const rightTitleSize = fitSingleLineFontSize(
      right.name,
      Math.max(160, 1398 - 832 - rightMana.totalWidth - 14),
      49,
      26,
      "display",
    );
    const roomTypeLine = left.typeLine || "Enchantment \u2014 Room";
    const roomTypeSize = fitSingleLineFontSize(roomTypeLine, 1140, 36, 22, "display");
    const roomGeom = MEASURED_FRAME_GEOMETRY.room;
    const remProfile = MTG_RULES_TYPOGRAPHY_PROFILES.reminderBanner;
    const doorProfile = MTG_RULES_TYPOGRAPHY_PROFILES.compactBand;
    let remSize: number = remProfile.maxFontSize;
    let remWrapped = wrapParagraph(roomReminder, roomGeom.reminderMaxW, remSize);
    while (remWrapped.length > 2 && remSize > remProfile.minFontSize) {
      remSize -= 1;
      remWrapped = wrapParagraph(roomReminder, roomGeom.reminderMaxW, remSize);
    }
    const remLh = remSize * remProfile.lineHeightScale;
    const remStartY = roomGeom.reminderCenterY - ((remWrapped.length - 1) * remLh) / 2 + remSize * 0.34;
    const [rlx, rly, rlw, rlh] = roomGeom.leftDoorRect;
    const [rrx, rry, rrw, rrh] = roomGeom.rightDoorRect;
    const roomStamp = resolveEffectiveSecurityStamp(input, true);
    const roomHoloSvg =
      roomStamp !== "none" ? renderSecurityStamp(roomStamp, 531, 1380, prefix) : "";
    const roomFooterSvg = renderCollectorFooter(input, g, false);

    return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${CARD_WIDTH} ${CARD_HEIGHT}" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" style="display:block;width:100%;height:100%">
  <defs>
    ${embeddedStyleSvg}
    <clipPath id="${clipId}-rm-all"><rect x="148" y="146" width="1252" height="432"/></clipPath>
    <clipPath id="${clipId}-rm-l"><rect x="148" y="146" width="628" height="432"/></clipPath>
    <clipPath id="${clipId}-rm-r"><rect x="776" y="146" width="624" height="432"/></clipPath>
  </defs>
  <rect x="0" y="0" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" rx="50" fill="#14120e"/>
  <g transform="translate(0,${CARD_HEIGHT}) rotate(-90)">
    <rect x="144" y="572" width="1260" height="162" fill="#232022"/>
    ${sharedArt
      ? renderArtWindow(left.artUrl, 148, 146, 1252, 432, left.cropX ?? 0, left.cropY ?? 0, left.zoom ?? 1, leftPal, `${clipId}-rm-all`)
      : `${renderArtWindow(left.artUrl, 148, 146, 628, 432, left.cropX ?? 0, left.cropY ?? 0, left.zoom ?? 1, leftPal, `${clipId}-rm-l`)}
         ${renderArtWindow(right.artUrl, 776, 146, 624, 432, right.cropX ?? 0, right.cropY ?? 0, right.zoom ?? 1, rightPal, `${clipId}-rm-r`)}`}
  </g>
  <image href="${escapeXml(compositedFrameUrl)}" x="0" y="0" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" preserveAspectRatio="none"/>
  <g transform="translate(0,${CARD_HEIGHT}) rotate(-90)">
    <text x="154" y="108" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${leftTitleSize}" fill="#110f0d">${escapeXml(left.name)}</text>
    ${leftMana.svg}
    <text x="832" y="108" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${rightTitleSize}" fill="#110f0d">${escapeXml(right.name)}</text>
    ${rightMana.svg}
    <text x="158" y="616" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${roomTypeSize}" fill="#f5f3ee">${escapeXml(roomTypeLine)}</text>
    ${renderRarityEmblem(rarity, 1374, 603, input.setSymbolPath, input.setSymbolUrl, `${prefix}-rm`, 0.78)}
    ${remWrapped
      .map((line, li) => {
        const ly = remStartY + li * remLh;
        const txt = line.segments.map((seg) => (seg.kind === "text" ? seg.value : "")).join("");
        return `<text x="774" y="${ly.toFixed(1)}" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.body}" font-style="italic" font-size="${remSize}" fill="#f0eee8">${escapeXml(txt)}</text>`;
      })
      .join("")}
    ${renderRulesBoxContent(leftDoor, rlx, rly, rlw, rlh, g.boxInk, g.flavorInk, { maxFontSize: doorProfile.maxFontSize, minFontSize: doorProfile.minFontSize, padX: doorProfile.padX, padY: doorProfile.padY, lineHeightScale: doorProfile.lineHeightScale, idPrefix: `${prefix}-rm-l` })}
    ${renderRulesBoxContent(rightDoor, rrx, rry, rrw, rrh, g.boxInk, g.flavorInk, { maxFontSize: doorProfile.maxFontSize, minFontSize: doorProfile.minFontSize, padX: doorProfile.padX, padY: doorProfile.padY, lineHeightScale: doorProfile.lineHeightScale, idPrefix: `${prefix}-rm-r` })}
  </g>
  ${roomHoloSvg}
  ${roomFooterSvg}
</svg>`;
  }

  // Split cards (including Fuse Split) render both faces inside the authentic landscape 1482x1062
  // CCW-rotated space matching printed MTG Split cards (first/left half at bottom, second/right at top).
  if (isSplit && input.secondaryFace) {
    const left = face;
    const right = input.secondaryFace;
    const fuseRegex = /^Fuse\b.*$/im;
    const fuseMatch = fuseRegex.exec(left.oracleText) ?? fuseRegex.exec(right.oracleText);
    const isFuseSplit = Boolean(fuseMatch);
    const fuseText = fuseMatch
      ? formatCardTypography(fuseMatch[0].trim())
      : "";
    const stripFuseLine = (txt: string) =>
      txt
        .replace(/\r\n/g, "\n")
        .split("\n")
        .filter((l) => !/^Fuse\b/i.test(l.trim()))
        .join("\n")
        .trim();
    const leftFace = isFuseSplit ? { ...left, oracleText: stripFuseLine(left.oracleText) } : left;
    const rightFace = isFuseSplit ? { ...right, oracleText: stripFuseLine(right.oracleText) } : right;
    const splitRulesH = isFuseSplit ? 244 : 368;

    const leftPal = resolveFramePalette(left, input.frameAccent ?? "auto");
    const rightPal = resolveFramePalette(right, input.secondaryFrameAccent ?? "auto");
    const sharedArt = Boolean(left.artUrl) && (!right.artUrl || right.artUrl === left.artUrl);
    const leftMana = renderManaCostBar(left.manaCost, 718, 115, 45, 4);
    const rightMana = renderManaCostBar(right.manaCost, 1398, 115, 45, 4);
    const leftTitleSize = fitSingleLineFontSize(
      left.name,
      Math.max(160, 718 - 134 - leftMana.totalWidth - 14),
      52,
      28,
      "display",
    );
    const rightTitleSize = fitSingleLineFontSize(
      right.name,
      Math.max(160, 1398 - 818 - rightMana.totalWidth - 14),
      52,
      28,
      "display",
    );
    const leftTypeSize = fitSingleLineFontSize(left.typeLine, 510, 42, 24, "display");
    const rightTypeSize = fitSingleLineFontSize(right.typeLine, 510, 42, 24, "display");
    const splitStamp = resolveEffectiveSecurityStamp(input, true);
    const splitHoloSvg =
      splitStamp !== "none" ? renderSecurityStamp(splitStamp, 531, 1380, prefix) : "";
    const splitFooterSvg = renderCollectorFooter(input, g, false);

    let fuseBannerSvg = "";
    if (isFuseSplit && fuseText) {
      const fuseFontSize = 31;
      const fy = 942 + fuseFontSize * 0.34;
      const fuseParts = /^(Fuse)\s*(\(.*\))?$/i.exec(fuseText);
      if (fuseParts) {
        const kw = escapeXml(fuseParts[1] ?? "Fuse");
        const rem = fuseParts[2] ? " " + escapeXml(fuseParts[2]) : "";
        fuseBannerSvg = `<text x="759" y="${fy.toFixed(1)}" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.body}" font-size="${fuseFontSize}" fill="${g.boxInk}">${kw}${rem ? `<tspan font-style="italic">${rem}</tspan>` : ""}</text>`;
      } else {
        fuseBannerSvg = `<text x="759" y="${fy.toFixed(1)}" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.body}" font-size="${fuseFontSize}" fill="${g.boxInk}">${escapeXml(fuseText)}</text>`;
      }
    }

    return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${CARD_WIDTH} ${CARD_HEIGHT}" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" style="display:block;width:100%;height:100%">
  <defs>
    ${embeddedStyleSvg}
    <clipPath id="${clipId}-l"><rect x="142" y="167" width="577" height="398"/></clipPath>
    <clipPath id="${clipId}-r"><rect x="824" y="167" width="577" height="398"/></clipPath>
  </defs>
  <rect x="0" y="0" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" rx="50" fill="#14120e"/>
  <g transform="translate(0,${CARD_HEIGHT}) rotate(-90)">
    ${renderArtWindow(left.artUrl, 144, 169, 573, 394, left.cropX ?? 0, left.cropY ?? 0, left.zoom ?? 1, leftPal, `${clipId}-l`, sharedArt ? "left" : undefined)}
    ${renderArtWindow(right.artUrl ?? left.artUrl, 826, 169, 573, 394, right.cropX ?? 0, right.cropY ?? 0, right.zoom ?? 1, rightPal, `${clipId}-r`, sharedArt ? "right" : undefined)}
  </g>
  <image href="${escapeXml(compositedFrameUrl)}" x="0" y="0" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" preserveAspectRatio="none"/>
  <g transform="translate(0,${CARD_HEIGHT}) rotate(-90)">
    <text x="142" y="134" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${leftTitleSize}" fill="#110f0d">${escapeXml(left.name)}</text>
    ${leftMana.svg}
    <text x="142" y="617" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${leftTypeSize}" fill="#110f0d">${escapeXml(left.typeLine)}</text>
    ${renderRarityEmblem(rarity, 698, 603, input.setSymbolPath, input.setSymbolUrl, `${prefix}-l`, 0.82)}
    ${renderRulesBoxContent(leftFace, 134, 644, 576, splitRulesH, g.boxInk, g.flavorInk, { maxFontSize: 53, padX: 18, padY: 14, lineHeightScale: 1.07, idPrefix: `${prefix}-sp-l` })}

    <text x="824" y="134" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${rightTitleSize}" fill="#110f0d">${escapeXml(right.name)}</text>
    ${rightMana.svg}
    <text x="824" y="617" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${rightTypeSize}" fill="#110f0d">${escapeXml(right.typeLine)}</text>
    ${renderRarityEmblem(rarity, 1380, 603, input.setSymbolPath, input.setSymbolUrl, `${prefix}-r`, 0.82)}
    ${renderRulesBoxContent(rightFace, 818, 644, 576, splitRulesH, g.boxInk, g.flavorInk, { maxFontSize: 53, padX: 18, padY: 14, lineHeightScale: 1.07, idPrefix: `${prefix}-sp-r` })}
    ${fuseBannerSvg}
  </g>
  ${splitHoloSvg}
  ${splitFooterSvg}
</svg>`;
  }

  // Amonkhet Aftermath Split cards: upright top spell + 90 deg CW rotated bottom Aftermath half.
  if (isAftermath && input.secondaryFace) {
    const top = face;
    const bot = input.secondaryFace;
    const topPal = resolveFramePalette(top, input.frameAccent ?? "auto");
    const botPal = resolveFramePalette(bot, input.secondaryFrameAccent ?? "auto");
    const topMana = renderManaCostBar(top.manaCost, 983, 110.5, 48, 5);
    const topTitleSize = fitSingleLineFontSize(
      top.name,
      Math.max(200, 983 - 90 - topMana.totalWidth - 16),
      54,
      28,
      "display",
    );
    const topTypeSize = fitSingleLineFontSize(top.typeLine, 780, 45, 24, "display");

    // Bottom rotated +90deg CW space: translate(1062, 770) rotate(90)
    // Local x spans 42..600 (screen y 812..1370), local y spans 78..982 (screen x 984..80)
    const botMana = renderManaCostBar(bot.manaCost, 586, 117, 42, 4.5);
    const botTitleSize = fitSingleLineFontSize(
      bot.name,
      Math.max(140, 586 - 64 - botMana.totalWidth - 14),
      47,
      25,
      "display",
    );
    const botTypeSize = fitSingleLineFontSize(bot.typeLine, 480, 42, 22, "display");
    const aftSharedArt = Boolean(top.artUrl) && (!bot.artUrl || bot.artUrl === top.artUrl);
    const aftStamp = resolveEffectiveSecurityStamp(input, true);
    const aftHoloSvg =
      aftStamp !== "none" ? renderSecurityStamp(aftStamp, 531, 1380, prefix) : "";
    const aftFooterSvg = renderCollectorFooter(input, g, false);

    // Scryfall Aftermath panoramic art crops place the upright spell on the left (~0..61%)
    // and the sideways Aftermath spell on the right (~61..100%). Anchor left/right edges so
    // neither half bleeds across the seam when sharing one panoramic artUrl.
    const topArtSvg =
      aftSharedArt && top.artUrl
        ? `<g clip-path="url(#${clipId}-aft-t)">
            <rect x="82" y="168" width="898" height="328" fill="#0d1117"/>
            <image href="${escapeXml(top.artUrl)}" x="82" y="168" width="898" height="328" preserveAspectRatio="xMinYMid slice"/>
          </g>`
        : renderArtWindow(top.artUrl, 82, 168, 898, 328, top.cropX ?? 0, top.cropY ?? 0, top.zoom ?? 1, topPal, `${clipId}-aft-t`);
    const botArtSvg =
      aftSharedArt && top.artUrl
        ? `<g clip-path="url(#${clipId}-aft-b)">
            <rect x="0" y="0" width="522" height="304" fill="#0d1117"/>
            <image href="${escapeXml(top.artUrl)}" x="0" y="0" width="522" height="304" preserveAspectRatio="xMaxYMid slice"/>
          </g>`
        : renderArtWindow(bot.artUrl ?? top.artUrl, 0, 0, 522, 304, bot.cropX ?? 0, bot.cropY ?? 0, bot.zoom ?? 1, botPal, `${clipId}-aft-b`);

    const aftGeom = MEASURED_FRAME_GEOMETRY.aftermath;
    const aftProfile = MTG_RULES_TYPOGRAPHY_PROFILES.compactBand;
    const [atx, aty, atw, ath] = aftGeom.topRulesRect;
    const [abx, aby, abw, abh] = aftGeom.bottomRulesRect;

    return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${CARD_WIDTH} ${CARD_HEIGHT}" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" style="display:block;width:100%;height:100%">
  <defs>
    ${embeddedStyleSvg}
    <clipPath id="${clipId}-aft-t"><rect x="82" y="168" width="898" height="328"/></clipPath>
    <clipPath id="${clipId}-aft-b"><rect x="0" y="0" width="522" height="304"/></clipPath>
  </defs>
  <rect x="0" y="0" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" rx="50" fill="#14120e"/>
  ${topArtSvg}
  <g transform="translate(886,832) rotate(90)">
    ${botArtSvg}
  </g>
  <image href="${escapeXml(compositedFrameUrl)}" x="0" y="0" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" preserveAspectRatio="none"/>
  <text x="90" y="129" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${topTitleSize}" fill="#110f0d">${escapeXml(top.name)}</text>
  ${topMana.svg}
  <text x="90" y="562" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${topTypeSize}" fill="#110f0d">${escapeXml(top.typeLine)}</text>
  ${renderRarityEmblem(rarity, 948, 546, input.setSymbolPath, input.setSymbolUrl, `${prefix}-aft-t`, 0.90)}
  ${renderRulesBoxContent(top, atx, aty, atw, ath, g.boxInk, g.flavorInk, { maxFontSize: aftProfile.maxFontSize, minFontSize: aftProfile.minFontSize, padX: aftProfile.padX, padY: aftProfile.padY + 2, lineHeightScale: aftProfile.lineHeightScale, idPrefix: `${prefix}-aft-t` })}
  <g transform="translate(1062,770) rotate(90)">
    <text x="64" y="132" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${botTitleSize}" fill="#110f0d">${escapeXml(bot.name)}</text>
    ${botMana.svg}
    <text x="64" y="544" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${botTypeSize}" fill="#110f0d">${escapeXml(bot.typeLine)}</text>
    ${renderRulesBoxContent(bot, abx, aby, abw, abh, g.boxInk, g.flavorInk, { maxFontSize: aftProfile.maxFontSize, minFontSize: aftProfile.minFontSize, padX: aftProfile.padX + 2, padY: aftProfile.padY + 2, lineHeightScale: aftProfile.lineHeightScale, idPrefix: `${prefix}-aft-b` })}
  </g>
  ${aftHoloSvg}
  ${aftFooterSvg}
</svg>`;
  }

  // Kamigawa Flip cards: upright top face + shared center art + 180deg inverted bottom face.
  if (isFlip && input.secondaryFace) {
    const top = face;
    const bot = input.secondaryFace;
    const topMana = renderManaCostBar(top.manaCost, 983, 93, 44, 4.5);
    const topTitleSize = fitSingleLineFontSize(
      top.name,
      Math.max(200, 983 - 90 - topMana.totalWidth - 16),
      50,
      26,
      "display",
    );
    const topPtPresent = Boolean(top.power?.trim() || top.toughness?.trim());
    const topTypeMaxW = topPtPresent ? 680 : 860;
    const topTypeSize = fitSingleLineFontSize(top.typeLine, topTypeMaxW, 44, 24, "display");
    const topPt = topPtPresent ? `${top.power?.trim() || "0"}/${top.toughness?.trim() || "0"}` : "";

    const botMana = renderManaCostBar(bot.manaCost, 983, 93, 44, 4.5);
    const botTitleSize = fitSingleLineFontSize(
      bot.name,
      Math.max(200, 983 - 90 - botMana.totalWidth - 16),
      50,
      26,
      "display",
    );
    const botPtPresent = Boolean(bot.power?.trim() || bot.toughness?.trim());
    const botTypeMaxW = botPtPresent ? 680 : 860;
    const botTypeSize = fitSingleLineFontSize(bot.typeLine, botTypeMaxW, 44, 24, "display");
    const botPt = botPtPresent ? `${bot.power?.trim() || "0"}/${bot.toughness?.trim() || "0"}` : "";
    const flipFooterSvg = renderCollectorFooter(input, g, true);
    const flipGeom = MEASURED_FRAME_GEOMETRY.flip;
    const flipProfile = MTG_RULES_TYPOGRAPHY_PROFILES.compactBand;
    const [flx, fly, flw, flh] = flipGeom.rulesRect;
    const [fax, fay, faw, fah] = flipGeom.artRect;

    return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${CARD_WIDTH} ${CARD_HEIGHT}" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" style="display:block;width:100%;height:100%">
  <defs>
    ${embeddedStyleSvg}
    <clipPath id="${clipId}-flp"><rect x="${fax}" y="${fay}" width="${faw}" height="${fah}"/></clipPath>
  </defs>
  <rect x="0" y="0" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" rx="50" fill="#14120e"/>
  ${renderArtWindow(top.artUrl, fax, fay, faw, fah, top.cropX ?? 0, top.cropY ?? 0, top.zoom ?? 1, palette, `${clipId}-flp`)}
  <image href="${escapeXml(compositedFrameUrl)}" x="0" y="0" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" preserveAspectRatio="none"/>
  <text x="90" y="109" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${topTitleSize}" fill="#110f0d">${escapeXml(top.name)}</text>
  ${topMana.svg}
  ${renderRulesBoxContent(top, flx, fly, flw, flh, g.boxInk, g.flavorInk, { maxFontSize: flipProfile.maxFontSize, minFontSize: flipProfile.minFontSize, padX: flipProfile.padX - 2, padY: flipProfile.padY, lineHeightScale: flipProfile.lineHeightScale, idPrefix: `${prefix}-flp-t` })}
  <text x="90" y="400" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${topTypeSize}" fill="#110f0d">${escapeXml(top.typeLine)}</text>
  ${topPt ? renderPtText(topPt, 908, 401, 52, g.ptInk) : ""}
  <g transform="rotate(180 531 684)">
    <text x="90" y="109" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${botTitleSize}" fill="#110f0d">${escapeXml(bot.name)}</text>
    ${botMana.svg}
    ${renderRulesBoxContent(bot, flx, fly, flw, flh, g.boxInk, g.flavorInk, { maxFontSize: flipProfile.maxFontSize, minFontSize: flipProfile.minFontSize, padX: flipProfile.padX - 2, padY: flipProfile.padY, lineHeightScale: flipProfile.lineHeightScale, idPrefix: `${prefix}-flp-b` })}
    <text x="90" y="400" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${botTypeSize}" fill="#110f0d">${escapeXml(bot.typeLine)}</text>
    ${botPt ? renderPtText(botPt, 908, 401, 52, g.ptInk) : ""}
  </g>
  ${renderRarityEmblem(rarity, 954, 1396, input.setSymbolPath, input.setSymbolUrl, `${prefix}-flp`, 0.66)}
  ${flipFooterSvg}
</svg>`;
  }

  const isFutureSight = input.frameStyle === "future_sight";
  const isTextless = input.frameStyle === "textless";
  const isDevoid =
    (input.frameEffects ?? []).includes("devoid") || /^Devoid\b/im.test(face.oracleText);
  const manaBar = isFutureSight
    ? { svg: renderFutureSightManaArc(face.manaCost, face.typeLine), totalWidth: 0 }
    : renderManaCostBar(
        face.manaCost,
        g.manaRightX,
        g.manaCenterY,
        g.manaSymbolSize,
        isPlaneswalker ? 6.5 : 5.5,
      );
  const headerFontRole = g.isRetroTypography ? "retro" : "display";
  const headerFontFamily = g.isRetroTypography
    ? CARD_FONT_FAMILIES.retro
    : CARD_FONT_FAMILIES.display;

  const hasDfcBadge = layout === "transform" || layout === "modal_dfc";
  const hasMeldBadge = isMeld && !hasDfcBadge;
  const hasLessonIcon =
    !hasDfcBadge &&
    !hasMeldBadge &&
    (/\blesson\b/.test(typeLower) || (input.frameEffects ?? []).includes("lesson"));
  const hasTombstoneIcon =
    !hasDfcBadge &&
    !hasMeldBadge &&
    !hasLessonIcon &&
    (input.frameEffects ?? []).includes("tombstone");
  const headerPrefixIconSvg = hasDfcBadge
    ? renderDfcBadge(layout, faceIndex, g.manaCenterY)
    : hasMeldBadge
      ? renderMeldBadge(96, 108)
      : hasLessonIcon
        ? renderTitlePrefixIcon("lesson", g.titleX + 18, g.manaCenterY)
        : hasTombstoneIcon
          ? g.isRetroTypography
            ? renderTitlePrefixIcon("tombstone", g.titleX - 23, g.manaCenterY, true)
            : renderTitlePrefixIcon("tombstone", g.titleX + 18, g.manaCenterY)
          : "";
  const titleX = hasMeldBadge
    ? g.titleX + 60
    : hasDfcBadge || hasLessonIcon || (hasTombstoneIcon && !g.isRetroTypography)
      ? g.titleX + 52
      : hasTombstoneIcon ? g.titleX + 6 : g.titleX;
  const displayTitle = face.flavorName?.trim() || face.name || "Untitled Card";
  const maxTitleW = Math.max(240, g.manaRightX - titleX - manaBar.totalWidth - 18);
  const titleSize = fitSingleLineFontSize(
    displayTitle,
    maxTitleW,
    g.isRetroTypography ? 59 : 56,
    30,
    headerFontRole,
  );

  const hasIndicator = Boolean(face.colorIndicator && face.colorIndicator.length > 0);
  const typeX = hasIndicator ? g.typeX + 38 : g.typeX;
  const maxTypeW = Math.max(220, g.rarityCenterX - typeX - 42);
  const typeFont = g.isRetroTypography ? CARD_FONT_FAMILIES.body : headerFontFamily;
  const typeWeight = g.isRetroTypography ? 400 : 700;
  const typeSize = fitSingleLineFontSize(
    face.typeLine,
    maxTypeW,
    g.isRetroTypography ? 48 : 47.5,
    24,
    g.isRetroTypography ? "body" : headerFontRole,
  );

  const titleNeedsShadow = g.hasHeaderShadow || g.titleInk.toLowerCase().startsWith("#f");
  const typeNeedsShadow = g.hasHeaderShadow || g.typeInk.toLowerCase().startsWith("#f");
  const isCenteredTitle = isDungeon || isScheme;
  const centeredTitleSize = isCenteredTitle
    ? fitSingleLineFontSize(displayTitle, isDungeon ? 820 : 740, isDungeon ? 54 : 52, 28, "display")
    : titleSize;

  const titleTextSvg = isEmblem
    ? `<text x="531" y="${g.titleBaselineY}" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.smallCaps}" font-weight="700" font-size="56" letter-spacing="1.8" fill="${g.titleInk}">Emblem</text>`
    : isDungeon
      ? `<text x="531" y="${g.titleBaselineY}" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.smallCaps}" font-weight="700" font-size="${centeredTitleSize}" letter-spacing="1.4" fill="${g.titleInk}">${escapeXml(displayTitle)}</text>`
      : isScheme
        ? `<text x="531" y="${g.titleBaselineY}" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${centeredTitleSize}" fill="${g.titleInk}">${escapeXml(displayTitle)}</text>`
        : isTokenFrame
          ? `<text x="531" y="${g.titleBaselineY}" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${Math.min(54, titleSize)}" letter-spacing="2.2" fill="${g.titleInk}">${escapeXml((displayTitle || "TOKEN").toUpperCase())}</text>`
          : titleNeedsShadow
            ? `<text x="${titleX + 3}" y="${g.titleBaselineY + 3}" font-family="${headerFontFamily}" font-weight="700" font-size="${titleSize}" fill="rgba(0,0,0,0.85)">${escapeXml(displayTitle)}</text>
               <text x="${titleX}" y="${g.titleBaselineY}" font-family="${headerFontFamily}" font-weight="700" font-size="${titleSize}" fill="${g.titleInk}">${escapeXml(displayTitle)}</text>`
            : `<text x="${titleX}" y="${g.titleBaselineY}" font-family="${headerFontFamily}" font-weight="700" font-size="${titleSize}" fill="${g.titleInk}">${escapeXml(displayTitle)}</text>`;

  const flavorAliasSvg =
    face.flavorName?.trim() && face.name.trim()
      ? renderFlavorNameAliasBar(face.name.trim())
      : "";

  let typeTextSvg = "";
  if (isTextless || isDungeon) {
    typeTextSvg = "";
  } else if (isFullArtBasic) {
    const typeParts = face.typeLine.split(/\s*[—–-]\s*/);
    const leftType = typeParts[0] || "Basic Land";
    const rightType = typeParts[1] || "";
    typeTextSvg = `
      <text x="${typeX}" y="${g.typeBaselineY}" font-family="${headerFontFamily}" font-weight="700" font-size="45" fill="${g.typeInk}">${escapeXml(leftType)}</text>
      ${rightType ? `<text x="865" y="${g.typeBaselineY}" text-anchor="end" font-family="${headerFontFamily}" font-weight="700" font-size="45" fill="${g.typeInk}">${escapeXml(rightType)}</text>` : ""}
    `;
  } else {
    typeTextSvg = typeNeedsShadow
      ? `<text x="${typeX + 2.5}" y="${g.typeBaselineY + 2.5}" font-family="${typeFont}" font-weight="${typeWeight}" font-size="${typeSize}" fill="rgba(0,0,0,0.85)">${escapeXml(face.typeLine)}</text>
         <text x="${typeX}" y="${g.typeBaselineY}" font-family="${typeFont}" font-weight="${typeWeight}" font-size="${typeSize}" fill="${g.typeInk}">${escapeXml(face.typeLine)}</text>`
      : `<text x="${typeX}" y="${g.typeBaselineY}" font-family="${typeFont}" font-weight="${typeWeight}" font-size="${typeSize}" fill="${g.typeInk}">${escapeXml(face.typeLine)}</text>`;
  }

  let bodyTextSvg = "";
  if (isTextless) {
    bodyTextSvg = "";
  } else if (isFullArtBasic) {
    const basicManaToken = typeLower.includes("plains")
      ? "{W}"
      : typeLower.includes("island")
        ? "{U}"
        : typeLower.includes("swamp")
          ? "{B}"
          : typeLower.includes("mountain")
            ? "{R}"
            : typeLower.includes("forest")
              ? "{G}"
              : "{C}";
    const basicManaTint: Record<string, string> = {
      "{W}": "#d2bc6e",
      "{U}": "#1a61bc",
      "{B}": "#262328",
      "{R}": "#d6452a",
      "{G}": "#1d7a46",
      "{C}": "#787c82",
    };
    const rawSym = lookupManaSymbolSvg(basicManaToken);
    const glyphSize = 164;
    const gx = 531 - glyphSize / 2;
    const gy = 1246 - glyphSize / 2;
    if (rawSym) {
      // Strip the outer Scryfall mana circle fill so ONLY the crisp colored mana glyph sits
      // inside the authentic round stone medallion on Full-Art Basic Lands (matching ZNR/BFZ).
      // Match both double- and single-quoted fill attributes (mana-symbols.ts emits single quotes)
      // while preserving fill='none' on wrapper groups.
      const tint = basicManaTint[basicManaToken] ?? "#1b1d22";
      const inner = rawSym
        .replace(/^<svg[^>]*>/i, "")
        .replace(/<\/svg>\s*$/i, "")
        .replace(/<circle[^>]*>/gi, "")
        .replace(/fill=["'](?!none\b)[^"']+["']/gi, `fill="${tint}"`)
        .replace(/<path\b(?![^>]*\bfill=)/gi, `<path fill="${tint}" `);
      const vbMatch = /viewBox=["']([^"']+)["']/i.exec(rawSym);
      const vb = vbMatch?.[1] ?? "0 0 100 100";
      bodyTextSvg = `<svg x="${gx.toFixed(1)}" y="${gy.toFixed(1)}" width="${glyphSize}" height="${glyphSize}" viewBox="${vb}">${inner}</svg>`;
    } else {
      bodyTextSvg = renderInlineSymbol(basicManaToken, gx, gy, glyphSize, false);
    }
  } else if (isDungeon) {
    bodyTextSvg = renderCompositedDungeonMap(face, g);
  } else if (isSaga) {
    bodyTextSvg = renderCompositedSagaText(face, g);
  } else if (isClass) {
    bodyTextSvg = renderCompositedClassText(face, g, prefix);
  } else if (isCase) {
    bodyTextSvg = renderCompositedCaseText(face, g, prefix);
  } else if (isMutate) {
    bodyTextSvg = renderCompositedMutateText(face, g, ptPresent, prefix);
  } else if (isPrototype) {
    bodyTextSvg = renderCompositedPrototypeText(face, g, ptPresent, prefix);
  } else if (isLeveler) {
    bodyTextSvg = renderCompositedLevelerText(face, g);
  } else if (isStation) {
    bodyTextSvg = renderCompositedStationText(face, g, ptPresent, palette, prefix);
  } else if (isPlaneswalker) {
    const borderless = input.frameStyle === "borderless" || input.frameStyle === "full_art";
    bodyTextSvg = renderCompositedPlaneswalkerRules(face, g, borderless);
  } else if ((isAdventure || isOmen) && input.secondaryFace) {
    const adv = input.secondaryFace;
    const advManaY = isOmen ? 970 : 963;
    const advNameY = isOmen ? 985 : 978;
    const advTypeY = isOmen ? 1053 : 1044;
    const advMana = renderManaCostBar(adv.manaCost, 508, advManaY, 42, 4.5);
    const advNameMaxW = Math.max(140, 508 - 89 - advMana.totalWidth - 10);
    const advNameSize = fitSingleLineFontSize(adv.name, advNameMaxW, 44.5, 24, "display");
    const advTypeSize = fitSingleLineFontSize(adv.typeLine, 424, 44, 22, "display");
    const rightPaneH = ptPresent ? 386 : 424;
    bodyTextSvg = `
      <text x="89" y="${advNameY}" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${advNameSize}" fill="#ffffff">${escapeXml(adv.name)}</text>
      ${advMana.svg}
      <text x="90" y="${advTypeY}" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${advTypeSize}" fill="#ffffff">${escapeXml(adv.typeLine)}</text>
      ${renderRulesBoxContent(adv, isOmen ? 82 : 76, isOmen ? 1088 : 1090, isOmen ? 434 : 444, isOmen ? 262 : 278, g.boxInk, g.flavorInk, { maxFontSize: 44, padX: 13, padY: 12, lineHeightScale: 1.07, idPrefix: `${prefix}-adv-l` })}
      ${renderRulesBoxContent(face, 555, 936, 420, rightPaneH, g.boxInk, g.flavorInk, { maxFontSize: 43, padX: 12, padY: 14, lineHeightScale: 1.05, flavorGapScale: 1.04, idPrefix: `${prefix}-adv-r` })}
    `;
  } else if (isEmblem) {
    const [rx, ry, rw, rh] = g.rulesRect;
    const embProfile = MTG_RULES_TYPOGRAPHY_PROFILES.centeredDisplay;
    const padX = embProfile.padX;
    const padY = embProfile.padY;
    const innerW = rw - padX * 2;
    const paragraphs = formatCardTypography(face.oracleText)
      .replace(/\r\n/g, "\n")
      .split("\n")
      .map((l) => l.trim())
      .filter((l) => l.length > 0);
    if (paragraphs.length > 0) {
      let embSize: number = embProfile.maxFontSize;
      let wrappedParas: WrappedLine[][] = [];
      let totalH = 0;
      while (embSize >= embProfile.minFontSize) {
        const lh = embSize * embProfile.lineHeightScale;
        const paraGap = embSize * 0.34;
        wrappedParas = paragraphs.map((p) => wrapParagraph(p, innerW, embSize));
        totalH = 0;
        wrappedParas.forEach((lines, pi) => {
          if (pi > 0) totalH += paraGap;
          totalH += lines.length * lh;
        });
        if (totalH <= rh - padY * 2) break;
        embSize -= 1.0;
      }
      const lh = embSize * embProfile.lineHeightScale;
      const paraGap = embSize * 0.34;
      const centerX = rx + rw / 2;
      let curY = ry + Math.max(padY, (rh - totalH) / 2) + embSize * 0.85;
      const embParts: string[] = [];
      wrappedParas.forEach((lines, pi) => {
        if (pi > 0) curY += paraGap;
        embParts.push(
          renderWrappedRichLines(lines, rx + padX, curY, embSize, lh, g.boxInk, centerX),
        );
        curY += lines.length * lh;
      });
      bodyTextSvg = embParts.join("");
    }
  } else if (isTokenFrame && !face.flavorText?.trim() && face.oracleText.trim().length > 0 && face.oracleText.trim().length <= 42 && !face.oracleText.includes("{") && !face.oracleText.includes("\n")) {
    const [rx, ry, rw, rh] = g.rulesRect;
    const tokText = formatCardTypography(face.oracleText.trim());
    const tokFontSize = fitSingleLineFontSize(tokText, rw - 60, 52, 34, "body");
    const cy = ry + rh / 2 + tokFontSize * 0.34;
    bodyTextSvg = `<text x="${(rx + rw / 2).toFixed(1)}" y="${cy.toFixed(1)}" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.body}" font-size="${tokFontSize.toFixed(1)}" fill="${g.boxInk}">${escapeXml(tokText)}</text>`;
  } else {
    const [rx, ry, rw, rh] = g.rulesRect;
    const hintShrink = reverseHint ? 46 : 0;
    // Retro power/toughness is entirely below the printed text panel.
    const effectiveH = rh - hintShrink;
    const boxProfile = g.isRetroTypography
      ? MTG_RULES_TYPOGRAPHY_PROFILES.retro
      : MTG_RULES_TYPOGRAPHY_PROFILES.standard;
    bodyTextSvg = renderRulesBoxContent(face, rx, ry, rw, effectiveH, g.boxInk, g.flavorInk, {
      maxFontSize: boxProfile.maxFontSize,
      minFontSize: boxProfile.minFontSize,
      padX: input.frameStyle === "modern_2003" ? 24 : boxProfile.padX,
      padY: boxProfile.padY,
      ...(ptPresent && !g.isRetroTypography ? { ptAvoid: { x: 782, y: 1308 } } : {}),
    });
  }

  let statBadgeTextSvg = "";
  if (isPlaneswalker && loyaltyPresent) {
    const [lx, ly] = g.loyaltyCenter;
    statBadgeTextSvg = `<text x="${lx}" y="${ly + 18}" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="54" fill="#faf5eb">${escapeXml(face.loyalty!.trim())}</text>`;
  } else if (ptPresent && !isLeveler && !isStation) {
    const ptText = `${face.power?.trim() || "0"}/${face.toughness?.trim() || "0"}`;
    const [px, py] = g.ptTextCenter;
    if (g.showcaseFamily === "invocation") {
      statBadgeTextSvg = renderPtText(face.power?.trim() || "0", px, py, 50, g.ptInk) +
        renderPtText(face.toughness?.trim() || "0", px, py + 79, 50, g.ptInk);
    } else if (g.isRetroTypography) {
      statBadgeTextSvg = renderPtText(ptText, px, py, 62, g.ptInk, {
        anchor: "end",
        fontFamily: CARD_FONT_FAMILIES.body,
        ...(g.hasHeaderShadow ? { shadow: { dx: 3, dy: 3, color: "rgba(0,0,0,0.85)" } } : {}),
      });
    } else if (input.frameStyle === "borderless") {
      // Translucent color-matched beveled P/T pill centered on ptTextCenter (e.g. Ragavan MH2)
      const pillW = 192;
      const pillH = 84;
      const pillX = px - pillW / 2;
      const pillY = py - 58;
      statBadgeTextSvg = `<g>
        <rect x="${pillX}" y="${pillY}" width="${pillW}" height="${pillH}" rx="20" fill="${palette.frameTop}" fill-opacity="0.86" stroke="${palette.pinlineStart}" stroke-width="5.5"/>
        <rect x="${pillX + 4}" y="${pillY + 4}" width="${pillW - 8}" height="${pillH - 8}" rx="16" fill="none" stroke="rgba(16,12,10,0.65)" stroke-width="2.4"/>
        ${renderPtText(ptText, px, py, 54, g.ptInk, {
          shadow: { dx: 2, dy: 2, color: "rgba(0,0,0,0.75)" },
        })}
      </g>`;
    } else {
      statBadgeTextSvg = renderPtText(ptText, px, py, ptText.includes("*") ? 56 : 54, g.ptInk);
    }
  } else if (loyaltyPresent) {
    const [lx, ly] = g.loyaltyCenter;
    statBadgeTextSvg = isPlaneswalker
      ? `<text x="${lx}" y="${ly + 18}" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="54" fill="#faf5eb">${escapeXml(face.loyalty!.trim())}</text>`
      : `<g>
          <path d="M ${lx - 65} ${ly - 54} L ${lx + 65} ${ly - 54} L ${lx + 77} ${ly - 4} L ${lx} ${ly + 50} L ${lx - 77} ${ly - 4} Z" fill="#17191f" stroke="#d8c394" stroke-width="4.5"/>
          <text x="${lx}" y="${ly + 14}" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="50" fill="#f8f2e4">${escapeXml(face.loyalty!.trim())}</text>
        </g>`;
  } else if (defensePresent) {
    const [lx, ly] = g.loyaltyCenter;
    statBadgeTextSvg = `<g>
      <polygon points="${lx},${ly - 60} ${lx + 77},${ly - 32} ${lx + 59},${ly + 44} ${lx - 59},${ly + 44} ${lx - 77},${ly - 32}" fill="#1c2028" stroke="#d8c394" stroke-width="4.5"/>
      <text x="${lx}" y="${ly + 15}" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="48" fill="#f8f2e4">${escapeXml(face.defense!.trim())}</text>
    </g>`;
  }

  const effectiveStamp = resolveEffectiveSecurityStamp(input, g.showHoloStamp);
  const holoStampSvg =
    effectiveStamp !== "none"
      ? renderSecurityStamp(effectiveStamp, g.holoCenter[0], g.holoCenter[1], prefix)
      : "";
  const mdfcHintSvg = reverseHint ? renderMdfcReverseHintPill(reverseHint) : "";
  const backPtPeekSvg =
    layout === "transform" && faceIndex === 0 && face.backPowerToughness?.trim()
      ? `<g>
          <text x="900" y="1310" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="30" fill="rgba(255,255,255,0.68)">${escapeXml(face.backPowerToughness.trim())}</text>
          <text x="899" y="1309" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="30" fill="#4f545c">${escapeXml(face.backPowerToughness.trim())}</text>
        </g>`
      : "";

  const isBlurredGlassFrame =
    (isStation && g.artRect[1] === 42) ||
    (isDevoid &&
      input.frameStyle !== "retro" &&
      input.frameStyle !== "future_sight" &&
      input.frameStyle !== "textless" &&
      input.frameStyle !== "modern_2003");
  const artClipSvg = isBlurredGlassFrame
    ? `<clipPath id="${clipId}"><rect x="42" y="42" width="978" height="1332" rx="20"/></clipPath>`
    : g.artClipRadius > 0
      ? `<clipPath id="${clipId}"><rect x="${clipX}" y="${clipY}" width="${clipW}" height="${clipH}" rx="${g.artClipRadius}"/></clipPath>`
      : `<clipPath id="${clipId}"><rect x="${clipX}" y="${clipY}" width="${clipW}" height="${clipH}"/></clipPath>`;

  const isBorderedPwUnderlay =
    isPlaneswalker && input.frameStyle !== "borderless" && input.frameStyle !== "full_art";
  const pwBoxClipId = `${prefix}-pw-box-clip`;
  const pwUnderlayTop = g.rulesRect[1] >= 900 ? 918 : 812;
  const pwUnderlayH = 1364 - pwUnderlayTop;
  const pwUnderlayDef = isBorderedPwUnderlay
    ? `<clipPath id="${pwBoxClipId}"><rect x="78" y="${pwUnderlayTop}" width="906" height="${pwUnderlayH}" rx="8"/></clipPath>`
    : "";
  // Bordered Planeswalker frame masters have semi-translucent ability bands (~81-85% alpha).
  // Place a translucent parchment base + subtle art echo behind the rules box so the
  // bands composite into bright frosted MTG Planeswalker bands instead of pitch-black backing.
  const pwUnderlaySvg = isBorderedPwUnderlay
    ? `<g clip-path="url(#${pwBoxClipId})">
        <rect x="78" y="${pwUnderlayTop}" width="906" height="${pwUnderlayH}" fill="${input.frameStyle === "modern_2003" ? "#e9dcc6" : "#dde0ea"}"/>
        ${face.artUrl ? `<image href="${escapeXml(face.artUrl)}" x="77" y="${pwUnderlayTop - 22}" width="901" height="${pwUnderlayH + 34}" preserveAspectRatio="xMidYMax slice" opacity="${input.frameStyle === "modern_2003" ? 0.56 : 0.28}"/>` : ""}
      </g>`
    : isEmblem
      ? `<rect x="72" y="1006" width="918" height="358" rx="14" fill="#e5e7ec"/>`
      : isScheme
        ? `<rect x="128" y="1018" width="806" height="340" rx="8" fill="#e6e5ea"/>`
        : "";

  const isFullBleed = artX === 0 && artY === 0 && artW === CARD_WIDTH && artH === CARD_HEIGHT;
  const isExtendedWindow = input.frameStyle === "extended" && artX === 0 && artW === CARD_WIDTH;
  const glassArt = (x: number, w: number, suffix: string) =>
    renderArtWindow(face.artUrl, x, 166, w, 658, face.cropX ?? 0, face.cropY ?? 0, face.zoom ?? 1, palette, clipId + suffix);
  const usePrintedCrop = g.illustrationRect && face.artUrl &&
    (face.artAspectRatio ?? 1) >= (isFullArtBasic ? 0.86 : 1);
  const fullBleedArtSvg = isBlurredGlassFrame && face.artUrl
    ? `<g clip-path="url(#${clipId})">
        <rect width="${CARD_WIDTH}" height="${CARD_HEIGHT}" fill="#121418"/>
        <g filter="url(#${prefix}-stn-blur)">
          <g id="${clipId}-glass">${glassArt(0, CARD_WIDTH, "-hero-wide")}</g>
          <use href="#${clipId}-glass" transform="translate(0,332) scale(1,-1)"/>
          <use href="#${clipId}-glass" transform="translate(0,1648) scale(1,-1)"/>
        </g>
        ${glassArt(80, 902, "-hero")}
        <rect x="78" y="920" width="906" height="444" fill="${isDevoid ? "#d8dde4" : "#dce6e2"}" fill-opacity="${isDevoid ? "0.48" : "0.28"}"/>
      </g>`
    : usePrintedCrop && g.illustrationRect
      ? renderRegisteredArt(face, palette, clipId, g.illustrationRect, isFullArtBasic ? "extend" : "reflect")
      : face.artUrl && (isFullBleed || isExtendedWindow)
        ? renderBleedArt(face, palette, clipId, isPlaneswalker, isExtendedWindow)
        : renderArtWindow(face.artUrl, artX, artY, artW, artH, face.cropX ?? 0, face.cropY ?? 0, face.zoom ?? 1, palette, clipId);
  const fullBleedClipsDef = isBlurredGlassFrame
    ? `<filter id="${prefix}-stn-blur" x="-10%" y="-10%" width="120%" height="120%"><feGaussianBlur stdDeviation="15"/></filter>
    <clipPath id="${clipId}-hero-wide"><rect y="166" width="${CARD_WIDTH}" height="658"/></clipPath>
    <clipPath id="${clipId}-hero"><rect x="80" y="166" width="902" height="658"/></clipPath>`
    : "";

  const walkerPanel = isPlaneswalker && !isBorderedPwUnderlay
    ? planeswalkerBands(face.oracleText, true).map(({ top, bottom }, i, bands) => {
        const end = i === bands.length - 1 ? 1360 : bottom;
        return `<rect x="83" y="${top}" width="896" height="${end - top}" fill="${i % 2 ? "#ddd7d4" : "#fffaf4"}" opacity="0.88"/>`;
      }).join("")
    : "";
  const cFooter = resolveCollectorFields(input);
  const portraitFooterSvg = isScheme
    ? `<g>
        ${cFooter.artist ? `<text x="531" y="1394" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.smallCaps}" font-size="28" font-weight="700" fill="#f5f3ee">${escapeXml(cFooter.artist)}</text>` : ""}
        <text x="531" y="1420" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.collector}" font-size="24" fill="#d8d3c8">${escapeXml(`${cFooter.number} ${cFooter.setCode} \u2022 ${cFooter.language}   ${cFooter.copyright}`)}</text>
      </g>`
    : renderCollectorFooter(input, g, hasBottomRightBadge);

  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${CARD_WIDTH} ${CARD_HEIGHT}" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" style="display:block;width:100%;height:100%">
  <defs>
    ${embeddedStyleSvg}
    ${artClipSvg}
    ${fullBleedClipsDef}
    ${pwUnderlayDef}
  </defs>

  <!-- Underlying card silhouette + cropped artwork -->
  <rect x="0" y="0" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" rx="50" fill="#14120e"/>
  ${pwUnderlaySvg}
  ${fullBleedArtSvg}
  ${g.showcaseFamily ? '<path d="M0 1374H1062V1432Q1062 1482 1012 1482H50Q0 1482 0 1432Z" fill="#100f0e"/>' : ""}
  ${isTokenFrame ? '<rect x="75" y="1090" width="912" height="277" fill="#f3f1fb" opacity="0.75"/>' : ""}
  ${g.colorlessUnderlay ? '<path d="M42 42H1020V1374H42Z M85 170V821H977V170Z" fill-rule="evenodd" fill="#fffcf8" opacity="0.68"/>' : ""}
  ${walkerPanel}

  <!-- Composited authentic MTG raster frame, overlays, crown, border, and PT box -->
  <image href="${escapeXml(compositedFrameUrl)}" x="0" y="0" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" preserveAspectRatio="none"/>

  <!-- Header: DFC/Meld/Lesson/Tombstone badge, title, optional Godzilla alias bar, and Scryfall mana cost -->
  ${headerPrefixIconSvg}
  ${titleTextSvg}
  ${flavorAliasSvg}
  ${manaBar.svg}

  <!-- Type line: optional color indicator, type text, and set/rarity emblem -->
  ${!isTextless && !isDungeon && hasIndicator ? renderColorIndicatorDot(face.colorIndicator, g.indicatorCenterX, g.indicatorCenterY, 16) : ""}
  ${typeTextSvg}
  ${!isTextless && !isDungeon ? renderRarityEmblem(rarity, g.rarityCenterX, g.rarityCenterY, input.setSymbolPath, input.setSymbolUrl, prefix, isConspiracy ? 0.86 : 1) : ""}

  <!-- Rules, Saga chapters, Planeswalker loyalty rows, Dungeon map, or Adventure panes -->
  ${bodyTextSvg}

  <!-- Security stamp + MDFC reverse hint + Transform back P/T peek + P/T / Loyalty / Defense numbers -->
  ${holoStampSvg}
  ${mdfcHintSvg}
  ${backPtPeekSvg}
  ${statBadgeTextSvg}

  <!-- Collector footer -->
  ${portraitFooterSvg}
</svg>`;
}

function renderCardFaceSvg(input: CardFaceFrameInput): string {
  if (input.compositedFrameUrl && input.compositedFrameGeometry) {
    return renderCompositedCardFaceSvg(
      input,
      input.compositedFrameUrl,
      input.compositedFrameGeometry,
    );
  }
  const { face, layout, rarity } = input;
  const frameStyle: CardFrameStyle = input.frameStyle ?? "modern";
  const borderColor: CardFrameBorder = input.borderColor ?? "black";
  const palette = resolveFramePalette(face, input.frameAccent ?? "auto");
  const prefix = input.idPrefix ?? "swcard";
  const clipId = `${prefix}-art-clip`;
  const frameClipId = `${prefix}-frame-clip`;
  const rulesClipId = `${prefix}-rules-clip`;
  const frameGradId = `${prefix}-frame-grad`;
  const pinGradId = `${prefix}-pin-grad`;
  const barGradId = `${prefix}-bar-grad`;
  const boxGradId = `${prefix}-box-grad`;
  const scrimGradId = `${prefix}-scrim-grad`;
  const faceIndex = input.faceIndex ?? 0;

  const effectiveLayout = resolveEffectiveFaceLayout(layout, face, input.secondaryFace);
  const isPlaneswalker = effectiveLayout === "planeswalker";
  const isSaga = effectiveLayout === "saga";
  const isAdventure = effectiveLayout === "adventure" && Boolean(input.secondaryFace);
  const isSplit = effectiveLayout === "split" && Boolean(input.secondaryFace);
  const isLegendary = face.typeLine.toLowerCase().includes("legendary");

  const isFullBleed = frameStyle === "borderless" || frameStyle === "full_art";
  const isExtended = frameStyle === "extended";
  const isRetro = frameStyle === "retro";
  const isShowcase = frameStyle === "showcase";
  const isDarkTextBox = isFullBleed || isShowcase;

  const manaBar = renderManaCostBar(face.manaCost, 962, 113, 42, 6);
  const hasDfcBadge = layout === "transform" || layout === "modal_dfc";
  const titleX = hasDfcBadge ? 142 : 102;
  const maxTitleW = Math.max(260, 956 - titleX - manaBar.totalWidth - 20);
  const titleSize = face.name.length * 23 > maxTitleW ? 36 : 44;

  const hasIndicator = Boolean(face.colorIndicator && face.colorIndicator.length > 0);
  const typeX = hasIndicator ? 142 : 102;
  const typeSize = face.typeLine.length > 36 ? 29 : 34;

  const artY = isFullBleed ? 0 : 168;
  const artH = isFullBleed
    ? CARD_HEIGHT
    : isPlaneswalker
      ? 604
      : 654;
  const typeY = isSaga
    ? 1272
    : frameStyle === "full_art"
      ? 964
      : isPlaneswalker
        ? 784
        : 834;
  const rulesY = typeY + 84;
  const rulesH = isPlaneswalker
    ? 492
    : frameStyle === "full_art"
      ? 304
      : 434;

  const ptPresent = Boolean(face.power?.trim() || face.toughness?.trim());
  const loyaltyPresent = Boolean(face.loyalty?.trim());
  const defensePresent = Boolean(face.defense?.trim());

  const retroKey =
    palette.key.length === 2
      ? "gold"
      : palette.key in RETRO_FRAME_COLORS
        ? palette.key
        : "colorless";
  const retro = RETRO_FRAME_COLORS[retroKey] ?? RETRO_FRAME_COLORS.colorless!;

  const barFill = isDarkTextBox
    ? "rgba(13, 17, 25, 0.84)"
    : isRetro
      ? "transparent"
      : `url(#${barGradId})`;
  const barInk = isDarkTextBox
    ? "#f6f1e6"
    : isRetro
      ? palette.key === "W"
        ? "#181410"
        : "#f7f1e3"
      : palette.titleInk;
  const boxFill = isDarkTextBox
    ? isShowcase
      ? "rgba(13, 17, 25, 0.92)"
      : "rgba(12, 16, 24, 0.80)"
    : isRetro
      ? retro.box
      : `url(#${boxGradId})`;
  const boxInk = isDarkTextBox ? "#f3ede2" : palette.boxInk;
  const flavorInk = isDarkTextBox ? "#c7bfb0" : "#3a352f";

  const borderSpec = BORDER_COLORS[borderColor];

  let mainBodySvg = "";
  const fallbackHeaderFont = isRetro ? CARD_FONT_FAMILIES.retro : CARD_FONT_FAMILIES.display;
  if (isSaga) {
    mainBodySvg = `
      ${renderSagaBody(face, palette, clipId)}
      <rect x="76" y="${typeY}" width="910" height="74" rx="18" fill="${barFill}" stroke="url(#${pinGradId})" stroke-width="5"/>
      ${hasIndicator ? renderColorIndicatorDot(face.colorIndicator, 114, typeY + 37, 17) : ""}
      <text x="${typeX}" y="${typeY + 49}" font-family="${fallbackHeaderFont}" font-weight="700" font-size="${typeSize}" fill="${barInk}">${escapeXml(face.typeLine)}</text>
      ${renderRarityEmblem(rarity, 946, typeY + 37, input.setSymbolPath, input.setSymbolUrl, prefix)}
    `;
  } else if (isSplit && input.secondaryFace) {
    const left = face;
    const right = input.secondaryFace;
    const leftPal = resolveFramePalette(left, input.frameAccent ?? "auto");
    const rightPal = resolveFramePalette(right, input.secondaryFrameAccent ?? "auto");
    mainBodySvg = `
      <g>
        <rect x="76" y="168" width="445" height="1182" rx="16" fill="${leftPal.frameTop}" stroke="${leftPal.pinlineStart}" stroke-width="5"/>
        <rect x="92" y="186" width="413" height="68" rx="14" fill="${leftPal.titleFill}" stroke="${leftPal.titleStroke}" stroke-width="3"/>
        <text x="108" y="231" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="30" fill="${leftPal.titleInk}">${escapeXml(left.name)}</text>
        ${renderManaCostBar(left.manaCost, 492, 220, 30, 4).svg}
        ${renderArtWindow(left.artUrl, 96, 266, 405, 420, left.cropX ?? 0, left.cropY ?? 0, left.zoom ?? 1, leftPal, `${clipId}-l`)}
        <rect x="92" y="698" width="413" height="58" rx="12" fill="${leftPal.titleFill}" stroke="${leftPal.titleStroke}" stroke-width="3"/>
        <text x="108" y="736" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="25" fill="${leftPal.titleInk}">${escapeXml(left.typeLine)}</text>
        <rect x="96" y="766" width="405" height="564" rx="8" fill="${leftPal.boxFill}" stroke="${leftPal.pinlineEnd}" stroke-width="3"/>
        ${renderRulesBoxContent(left, 96, 766, 405, 564, leftPal.boxInk)}
      </g>
      <g>
        <rect x="541" y="168" width="445" height="1182" rx="16" fill="${rightPal.frameTop}" stroke="${rightPal.pinlineStart}" stroke-width="5"/>
        <rect x="557" y="186" width="413" height="68" rx="14" fill="${rightPal.titleFill}" stroke="${rightPal.titleStroke}" stroke-width="3"/>
        <text x="573" y="231" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="30" fill="${rightPal.titleInk}">${escapeXml(right.name)}</text>
        ${renderManaCostBar(right.manaCost, 957, 220, 30, 4).svg}
        ${renderArtWindow(right.artUrl ?? left.artUrl, 561, 266, 405, 420, right.cropX ?? 0, right.cropY ?? 0, right.zoom ?? 1, rightPal, `${clipId}-r`)}
        <rect x="557" y="698" width="413" height="58" rx="12" fill="${rightPal.titleFill}" stroke="${rightPal.titleStroke}" stroke-width="3"/>
        <text x="573" y="736" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="25" fill="${rightPal.titleInk}">${escapeXml(right.typeLine)}</text>
        <rect x="561" y="766" width="405" height="564" rx="8" fill="${rightPal.boxFill}" stroke="${rightPal.pinlineEnd}" stroke-width="3"/>
        ${renderRulesBoxContent(right, 561, 766, 405, 564, rightPal.boxInk)}
      </g>
    `;
  } else {
    let rulesAreaSvg = "";
    if (isPlaneswalker) {
      rulesAreaSvg = `
        <rect x="84" y="${rulesY}" width="894" height="${rulesH}" rx="10" fill="${boxFill}" stroke="url(#${pinGradId})" stroke-width="5"/>
        ${renderPlaneswalkerRules(face, 88, rulesY + 4, 886, rulesH - 8, palette)}
      `;
    } else if (isAdventure && input.secondaryFace) {
      const adv = input.secondaryFace;
      const advMana = renderManaCostBar(adv.manaCost, 514, rulesY + 34, 28, 4);
      rulesAreaSvg = `
        <rect x="84" y="${rulesY}" width="440" height="${rulesH}" rx="8" fill="${isDarkTextBox ? "rgba(18, 22, 32, 0.85)" : palette.boxAltFill}" stroke="url(#${pinGradId})" stroke-width="4.5"/>
        <rect x="88" y="${rulesY + 4}" width="432" height="58" fill="${palette.frameTop}" fill-opacity="0.92"/>
        <text x="104" y="${rulesY + 42}" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="27" fill="#f7f0e2">${escapeXml(adv.name)}</text>
        ${advMana.svg}
        <text x="104" y="${rulesY + 92}" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="23" fill="${boxInk}">${escapeXml(adv.typeLine)}</text>
        <line x1="98" y1="${rulesY + 104}" x2="510" y2="${rulesY + 104}" stroke="${palette.pinlineEnd}" stroke-width="2"/>
        ${renderRulesBoxContent(adv, 88, rulesY + 108, 432, rulesH - 114, boxInk, flavorInk)}
        <rect x="534" y="${rulesY}" width="444" height="${rulesH}" rx="8" fill="${boxFill}" stroke="url(#${pinGradId})" stroke-width="4.5"/>
        ${renderRulesBoxContent(face, 534, rulesY, 444, rulesH, boxInk, flavorInk)}
      `;
    } else if (isRetro) {
      const retroRulesH = ptPresent ? rulesH - 34 : rulesH;
      rulesAreaSvg = `
        <rect x="92" y="${rulesY}" width="878" height="${retroRulesH}" rx="4" fill="${retro.box}" stroke="${retro.bevelDark}" stroke-width="5"/>
        <rect x="98" y="${rulesY + 6}" width="866" height="${retroRulesH - 12}" rx="2" fill="none" stroke="${retro.bevelLight}" stroke-opacity="0.7" stroke-width="2.5"/>
        ${renderRulesBoxContent(face, 96, rulesY + 4, 870, retroRulesH - 8, "#181410", "#3d352a")}
      `;
    } else {
      const rulesTex =
        !isDarkTextBox && input.rulesTextureUrl
          ? `<image href="${escapeXml(input.rulesTextureUrl)}" x="84" y="${rulesY}" width="894" height="${rulesH}" preserveAspectRatio="xMidYMid slice" clip-path="url(#${rulesClipId})" opacity="0.24"/>`
          : "";
      rulesAreaSvg = `
        <rect x="84" y="${rulesY}" width="894" height="${rulesH}" rx="${isShowcase ? 10 : 6}" fill="${boxFill}" stroke="url(#${pinGradId})" stroke-width="${isShowcase ? 3.2 : 3.5}"/>
        ${rulesTex}
        <rect x="87" y="${rulesY + 3}" width="888" height="${rulesH - 6}" rx="${isShowcase ? 8 : 4}" fill="none" stroke="${isDarkTextBox ? palette.accentGlow : "#15120e"}" stroke-opacity="${isDarkTextBox ? "0.24" : "0.18"}" stroke-width="1.5"/>
        ${renderRulesBoxContent(face, 84, rulesY, 894, rulesH, boxInk, flavorInk)}
      `;
    }

    const artSvg = isFullBleed
      ? ""
      : isExtended
        ? `${renderArtWindow(face.artUrl, 0, artY, CARD_WIDTH, artH + 24, face.cropX ?? 0, face.cropY ?? 0, face.zoom ?? 1, palette, clipId)}
           <rect x="0" y="${artY + artH - 40}" width="${CARD_WIDTH}" height="64" fill="url(#${scrimGradId})"/>`
        : isRetro
          ? `${renderArtWindow(face.artUrl, 96, artY + 6, 870, artH - 12, face.cropX ?? 0, face.cropY ?? 0, face.zoom ?? 1, palette, clipId)}
             <rect x="92" y="${artY + 2}" width="878" height="${artH - 4}" fill="none" stroke="${retro.bevelDark}" stroke-width="6"/>
             <rect x="98" y="${artY + 8}" width="866" height="${artH - 16}" fill="none" stroke="${retro.bevelLight}" stroke-opacity="0.65" stroke-width="2.5"/>`
          : `${renderArtWindow(face.artUrl, 84, artY, 894, artH, face.cropX ?? 0, face.cropY ?? 0, face.zoom ?? 1, palette, clipId)}
             <rect x="84" y="${artY}" width="894" height="${artH}" fill="none" stroke="url(#${pinGradId})" stroke-width="${isShowcase ? 3.2 : 3.5}"/>
             <rect x="86" y="${artY + 2}" width="890" height="${artH - 4}" fill="none" stroke="rgba(0,0,0,0.45)" stroke-width="1.5"/>`;

    const typeBarSvg = isRetro
      ? `${hasIndicator ? renderColorIndicatorDot(face.colorIndicator, 114, typeY + 37, 17) : ""}
         <text x="${typeX + 2}" y="${typeY + 51}" font-family="${fallbackHeaderFont}" font-weight="700" font-size="${typeSize}" fill="rgba(0,0,0,0.45)">${escapeXml(face.typeLine)}</text>
         <text x="${typeX}" y="${typeY + 49}" font-family="${fallbackHeaderFont}" font-weight="700" font-size="${typeSize}" fill="${barInk}">${escapeXml(face.typeLine)}</text>
         ${renderRarityEmblem(rarity, 946, typeY + 37, input.setSymbolPath, input.setSymbolUrl, prefix)}`
      : `<rect x="76" y="${typeY + 3}" width="910" height="74" rx="${isShowcase ? 10 : 12}" fill="rgba(0,0,0,0.34)"/>
         <rect x="76" y="${typeY}" width="910" height="74" rx="${isShowcase ? 10 : 12}" fill="${barFill}" stroke="url(#${pinGradId})" stroke-width="${isShowcase ? 3.2 : 3.5}"/>
         <rect x="79" y="${typeY + 3}" width="904" height="68" rx="${isShowcase ? 8 : 9}" fill="none" stroke="rgba(255,255,255,0.28)" stroke-width="1.2"/>
         ${hasIndicator ? renderColorIndicatorDot(face.colorIndicator, 114, typeY + 37, 17) : ""}
         <text x="${typeX}" y="${typeY + 49}" font-family="${fallbackHeaderFont}" font-weight="700" font-size="${typeSize}" fill="${barInk}">${escapeXml(face.typeLine)}</text>
         ${renderRarityEmblem(rarity, 946, typeY + 37, input.setSymbolPath, input.setSymbolUrl, prefix)}`;

    mainBodySvg = `
      ${artSvg}
      ${typeBarSvg}
      ${rulesAreaSvg}
    `;
  }

  let badgeSvg = "";
  if (ptPresent) {
    const ptText = `${face.power?.trim() || "0"}/${face.toughness?.trim() || "0"}`;
    if (isRetro) {
      badgeSvg = `<g>
        <text x="958" y="1364" text-anchor="end" font-family="${CARD_FONT_FAMILIES.retro}" font-weight="700" font-size="52" fill="rgba(0,0,0,0.5)">${escapeXml(ptText)}</text>
        <text x="956" y="1361" text-anchor="end" font-family="${CARD_FONT_FAMILIES.retro}" font-weight="700" font-size="52" fill="${barInk}">${escapeXml(ptText)}</text>
      </g>`;
    } else {
      const ptBg = isDarkTextBox ? "rgba(13, 17, 25, 0.88)" : palette.ptFill;
      const ptColor = isDarkTextBox ? "#f6f1e6" : palette.ptInk;
      badgeSvg = `<g>
        <rect x="790" y="1302" width="198" height="90" rx="${isShowcase ? 12 : 18}" fill="${ptBg}" stroke="url(#${pinGradId})" stroke-width="5.5"/>
        <rect x="798" y="1310" width="182" height="74" rx="10" fill="none" stroke="${isDarkTextBox ? palette.accentGlow : "#181512"}" stroke-opacity="0.24" stroke-width="2"/>
        <text x="889" y="1364" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="50" fill="${ptColor}">${escapeXml(ptText)}</text>
      </g>`;
    }
  } else if (loyaltyPresent) {
    badgeSvg = `<g>
      <path d="M 834 1300 L 964 1300 L 976 1350 L 899 1404 L 822 1350 Z" fill="#17191f" stroke="#d8c394" stroke-width="5"/>
      <text x="899" y="1366" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="48" fill="#f8f2e4">${escapeXml(face.loyalty!.trim())}</text>
    </g>`;
  } else if (defensePresent) {
    badgeSvg = `<g>
      <polygon points="899,1294 976,1322 958,1398 840,1398 822,1322" fill="#1c2028" stroke="#d8c394" stroke-width="5"/>
      <text x="899" y="1368" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="46" fill="#f8f2e4">${escapeXml(face.defense!.trim())}</text>
    </g>`;
  }

  const holoStamp =
    !isRetro && (rarity === "rare" || rarity === "mythic")
      ? renderMetallicHoloStamp(531, 1380, prefix)
      : "";

  const frameTexLayer = input.frameTextureUrl
    ? `<image href="${escapeXml(input.frameTextureUrl)}" x="48" y="46" width="966" height="${isRetro ? 1340 : 1320}" preserveAspectRatio="xMidYMid slice" clip-path="url(#${frameClipId})" opacity="${isRetro ? "0.42" : isShowcase ? "0.94" : "0.92"}"/>`
    : "";

  const extraClips = `
    <clipPath id="${frameClipId}"><rect x="48" y="46" width="966" height="${isRetro ? 1340 : 1320}" rx="${isRetro ? 14 : isShowcase ? 26 : 28}"/></clipPath>
    <clipPath id="${rulesClipId}"><rect x="84" y="${rulesY}" width="894" height="${rulesH}" rx="${isShowcase ? 10 : 6}"/></clipPath>
  `;

  const clipDefs = (isSplit
    ? `<clipPath id="${clipId}-l"><rect x="96" y="266" width="405" height="420"/></clipPath>
       <clipPath id="${clipId}-r"><rect x="561" y="266" width="405" height="420"/></clipPath>`
    : isSaga
      ? `<clipPath id="${clipId}"><rect x="532" y="168" width="446" height="1094"/></clipPath>`
      : isFullBleed
        ? `<clipPath id="${clipId}"><rect x="0" y="0" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" rx="50"/></clipPath>`
        : isExtended
          ? `<clipPath id="${clipId}"><rect x="0" y="${artY}" width="${CARD_WIDTH}" height="${artH + 24}"/></clipPath>`
          : isRetro
            ? `<clipPath id="${clipId}"><rect x="96" y="${artY + 6}" width="870" height="${artH - 12}"/></clipPath>`
            : `<clipPath id="${clipId}"><rect x="84" y="${artY}" width="894" height="${artH}"/></clipPath>`) + extraClips;

  const footerInk = isFullBleed ? "#e5dfd4" : borderSpec.footerInk;
  const footerMuted = isFullBleed ? "#b5aea2" : borderSpec.footerMuted;

  const frameBackgroundSvg = isFullBleed
    ? `<!-- Borderless / Full-Art full-bleed artwork -->
  <rect x="0" y="0" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" rx="50" fill="#0d0f14"/>
  ${renderArtWindow(face.artUrl, 0, 0, CARD_WIDTH, CARD_HEIGHT, face.cropX ?? 0, face.cropY ?? 0, face.zoom ?? 1, palette, clipId)}
  <rect x="0" y="1240" width="${CARD_WIDTH}" height="242" rx="0" fill="url(#${scrimGradId})" clip-path="url(#${clipId})"/>
  <rect x="4" y="4" width="${CARD_WIDTH - 8}" height="${CARD_HEIGHT - 8}" rx="46" fill="none" stroke="rgba(255,255,255,0.14)" stroke-width="2.5"/>`
    : isRetro
      ? `<!-- Classic Retro Frame -->
  <rect x="0" y="0" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" rx="50" fill="${borderSpec.fill}"/>
  <rect x="4" y="4" width="${CARD_WIDTH - 8}" height="${CARD_HEIGHT - 8}" rx="46" fill="none" stroke="${borderSpec.edge}" stroke-width="2.5"/>
  <rect x="48" y="46" width="966" height="1340" rx="14" fill="${retro.outer}" stroke="#0b0c0e" stroke-width="3"/>
  ${frameTexLayer}
  <rect x="60" y="58" width="942" height="1316" rx="8" fill="${retro.inner}" fill-opacity="0.52" stroke="${retro.bevelLight}" stroke-opacity="0.55" stroke-width="3"/>
  <rect x="64" y="62" width="934" height="1308" rx="6" fill="none" stroke="${retro.bevelDark}" stroke-width="2.5"/>`
      : isShowcase
        ? `<!-- Showcase Dark Obsidian + Nyx + Gold Frame -->
  <rect x="0" y="0" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" rx="50" fill="${borderSpec.fill}"/>
  <rect x="4" y="4" width="${CARD_WIDTH - 8}" height="${CARD_HEIGHT - 8}" rx="46" fill="none" stroke="${borderSpec.edge}" stroke-width="2.5"/>
  <rect x="48" y="46" width="966" height="1320" rx="26" fill="url(#${frameGradId})" stroke="#0b0c0e" stroke-width="3"/>
  ${frameTexLayer}
  <rect x="58" y="56" width="946" height="1300" rx="20" fill="none" stroke="url(#${pinGradId})" stroke-width="3"/>
  <rect x="67" y="65" width="928" height="1282" rx="15" fill="none" stroke="${palette.accentGlow}" stroke-opacity="0.32" stroke-width="1.5"/>`
        : `<!-- Outer Magic card border -->
  <rect x="0" y="0" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" rx="50" fill="${borderSpec.fill}"/>
  <rect x="4" y="4" width="${CARD_WIDTH - 8}" height="${CARD_HEIGHT - 8}" rx="46" fill="none" stroke="${borderSpec.edge}" stroke-width="2.5"/>
  <!-- Main card frame body with physical material texture -->
  <rect x="48" y="46" width="966" height="1320" rx="28" fill="url(#${frameGradId})" stroke="#0b0c0e" stroke-width="3"/>
  ${frameTexLayer}
  <rect x="48" y="46" width="966" height="1320" rx="28" fill="url(#${frameGradId})" fill-opacity="0.18" stroke="#0b0c0e" stroke-width="3"/>
  <rect x="58" y="56" width="946" height="1300" rx="22" fill="none" stroke="url(#${pinGradId})" stroke-opacity="0.62" stroke-width="2.5"/>`;

  const crownSvg =
    isLegendary && !isRetro && !isSplit ? renderLegendaryCrown(pinGradId) : "";

  const headerSvg = isSplit
    ? `<!-- Split Card Top Banner -->
  <rect x="76" y="70" width="910" height="82" rx="18" fill="${barFill}" stroke="url(#${pinGradId})" stroke-width="5"/>
  <text x="531" y="124" text-anchor="middle" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="38" fill="${barInk}">${escapeXml(face.name)} // ${escapeXml(input.secondaryFace?.name ?? "")}</text>`
    : isRetro
      ? `<!-- Retro Header -->
  ${renderDfcBadge(layout, faceIndex)}
  <text x="${titleX + 2}" y="130" font-family="${CARD_FONT_FAMILIES.retro}" font-weight="700" font-size="${titleSize}" fill="rgba(0,0,0,0.45)">${escapeXml(face.name || "Untitled Card")}</text>
  <text x="${titleX}" y="128" font-family="${CARD_FONT_FAMILIES.retro}" font-weight="700" font-size="${titleSize}" fill="${barInk}">${escapeXml(face.name || "Untitled Card")}</text>
  ${manaBar.svg}`
      : `<!-- Header Name + Mana Cost Bar -->
  <rect x="76" y="73" width="910" height="86" rx="${isShowcase ? 10 : 12}" fill="rgba(0,0,0,0.34)"/>
  <rect x="76" y="70" width="910" height="86" rx="${isShowcase ? 10 : 12}" fill="${barFill}" stroke="url(#${pinGradId})" stroke-width="${isShowcase ? 3.2 : 3.5}"/>
  <rect x="79" y="73" width="904" height="80" rx="${isShowcase ? 8 : 9}" fill="none" stroke="rgba(255,255,255,0.30)" stroke-width="1.2"/>
  ${renderDfcBadge(layout, faceIndex)}
  <text x="${titleX}" y="128" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${titleSize}" fill="${barInk}">${escapeXml(face.name || "Untitled Card")}</text>
  ${manaBar.svg}`;

  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${CARD_WIDTH} ${CARD_HEIGHT}" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" style="display:block;width:100%;height:100%">
  <defs>
    ${input.embeddedFontCss ? `<style>${input.embeddedFontCss}</style>` : ""}
    <linearGradient id="${frameGradId}" x1="0%" y1="0%" x2="0%" y2="100%">
      <stop offset="0%" stop-color="${isShowcase ? "#191d27" : palette.frameTop}"/>
      <stop offset="100%" stop-color="${isShowcase ? "#0b0e14" : palette.frameBottom}"/>
    </linearGradient>
    <linearGradient id="${pinGradId}" x1="0%" y1="0%" x2="100%" y2="0%">
      <stop offset="0%" stop-color="${palette.pinlineStart}"/>
      <stop offset="100%" stop-color="${palette.pinlineEnd}"/>
    </linearGradient>
    <linearGradient id="${barGradId}" x1="0%" y1="0%" x2="0%" y2="100%">
      <stop offset="0%" stop-color="${palette.boxFill}"/>
      <stop offset="100%" stop-color="${palette.titleFill}"/>
    </linearGradient>
    <linearGradient id="${boxGradId}" x1="0%" y1="0%" x2="0%" y2="100%">
      <stop offset="0%" stop-color="${palette.boxFill}"/>
      <stop offset="100%" stop-color="${palette.boxAltFill}"/>
    </linearGradient>
    <linearGradient id="${scrimGradId}" x1="0%" y1="0%" x2="0%" y2="100%">
      <stop offset="0%" stop-color="#0b0d12" stop-opacity="0"/>
      <stop offset="45%" stop-color="#0b0d12" stop-opacity="0.72"/>
      <stop offset="100%" stop-color="#0b0d12" stop-opacity="0.96"/>
    </linearGradient>
    ${clipDefs}
  </defs>

  ${frameBackgroundSvg}
  ${crownSvg}
  ${headerSvg}

  ${mainBodySvg}
  ${holoStamp}
  ${badgeSvg}

  <!-- Collector Footer -->
  ${renderCollectorFooter(
    input,
    {
      footerInk,
      footerMuted,
      isRetroTypography: isRetro,
      hasHeaderShadow: isRetro && barInk === "#f7f1e3",
    },
    ptPresent || loyaltyPresent || defensePresent,
  )}
</svg>`;
}

/**
 * Render a unified 1062x1482 stack triggered/activated ability card sharing the exact
 * outer bevels, pinlines, and typography system of full custom cards.
 */
function renderStackTriggerSvg(input: StackTriggerFrameInput): string {
  const palette = PALETTES[input.frameAccent && input.frameAccent !== "auto" ? input.frameAccent : "gold"];
  const prefix = input.idPrefix ?? "swtrig";
  const clipId = `${prefix}-art-clip`;
  const frameGradId = `${prefix}-frame-grad`;
  const pinGradId = `${prefix}-pin-grad`;
  const trimmedEffect = input.effect.trim();
  const illustrated = Boolean(input.illustrated && input.artUrl && trimmedEffect.length <= 100);
  const titleSize =
    input.name.length > 32
      ? 38
      : input.name.length > 26
        ? 44
        : input.name.length > 20
          ? 50
          : 56;

  const typeY = illustrated ? 912 : 196;
  const rulesY = typeY + 104;
  const rulesH = 1408 - rulesY;

  const padX = 36;
  const padY = 34;
  const innerW = 934 - padX * 2;
  const paragraphs = trimmedEffect
    .replace(/\r\n/g, "\n")
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => line.length > 0);
  let triggerFontSize = trimmedEffect.length <= 60 ? 74 : trimmedEffect.length <= 140 ? 66 : 62;
  let triggerTextSvg = "";
  for (let attempt = 0; attempt < 16; attempt += 1) {
    const lh = triggerFontSize * 1.24;
    const paraGap = triggerFontSize * 0.42;
    const blocks: WrappedLine[][] = [];
    let totalH = 0;
    for (let idx = 0; idx < paragraphs.length; idx += 1) {
      const wrapped = wrapParagraph(paragraphs[idx] ?? "", innerW, triggerFontSize, false);
      blocks.push(wrapped);
      totalH += wrapped.length * lh + (idx > 0 ? paraGap : 0);
    }
    if (totalH <= rulesH - padY * 2 || triggerFontSize <= 24) {
      let cursorY =
        illustrated && totalH < (rulesH - padY * 2) * 0.55
          ? rulesY + (rulesH - totalH) / 2 + triggerFontSize * 0.85
          : rulesY + padY + triggerFontSize * 0.88;
      const renderedBlocks: string[] = [];
      for (const block of blocks) {
        renderedBlocks.push(
          renderWrappedRichLines(
            block,
            64 + padX,
            cursorY,
            triggerFontSize,
            lh,
            "#f7f2e8",
          ),
        );
        cursorY += block.length * lh + paraGap;
      }
      triggerTextSvg = renderedBlocks.join("");
      break;
    }
    triggerFontSize -= 3;
  }

  let artSvg = "";
  if (illustrated) {
    if (input.artSourceKind === "full_card" && input.artUrl && input.artUrl.trim().length > 0) {
      // Crop a full 5:7 printed card face cleanly onto its upper artwork window.
      const fullW = 934 * 1.24;
      const fullH = fullW * 1.4;
      const fullX = 64 + (934 - fullW) / 2;
      const fullY = 182 - fullH * 0.116;
      artSvg = `<g clip-path="url(#${clipId})">
        <rect x="64" y="182" width="934" height="718" fill="#0d1117"/>
        <image href="${escapeXml(input.artUrl)}" x="${fullX.toFixed(1)}" y="${fullY.toFixed(1)}" width="${fullW.toFixed(1)}" height="${fullH.toFixed(1)}" preserveAspectRatio="xMidYMid slice"/>
      </g>
      <rect x="64" y="182" width="934" height="718" rx="12" fill="none" stroke="url(#${pinGradId})" stroke-width="4"/>`;
    } else {
      artSvg = `${renderArtWindow(input.artUrl, 64, 182, 934, 718, 0, 0, 1, palette, clipId)}
         <rect x="64" y="182" width="934" height="718" rx="12" fill="none" stroke="url(#${pinGradId})" stroke-width="4"/>`;
    }
  }

  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${CARD_WIDTH} ${CARD_HEIGHT}" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" style="display:block;width:100%;height:100%">
  <defs>
    ${input.embeddedFontCss ? `<style>${input.embeddedFontCss}</style>` : ""}
    <linearGradient id="${frameGradId}" x1="0%" y1="0%" x2="0%" y2="100%">
      <stop offset="0%" stop-color="#222630"/>
      <stop offset="100%" stop-color="#11141a"/>
    </linearGradient>
    <linearGradient id="${pinGradId}" x1="0%" y1="0%" x2="100%" y2="0%">
      <stop offset="0%" stop-color="${palette.pinlineStart}"/>
      <stop offset="100%" stop-color="${palette.pinlineEnd}"/>
    </linearGradient>
    <clipPath id="${clipId}"><rect x="64" y="182" width="934" height="718" rx="12"/></clipPath>
  </defs>

  <rect x="0" y="0" width="${CARD_WIDTH}" height="${CARD_HEIGHT}" rx="50" fill="#0d0f13"/>
  <rect x="44" y="44" width="974" height="1394" rx="28" fill="url(#${frameGradId})" stroke="url(#${pinGradId})" stroke-width="5"/>

  <!-- Name Band -->
  <rect x="64" y="66" width="934" height="106" rx="18" fill="#181c24" stroke="url(#${pinGradId})" stroke-width="4.5"/>
  <text x="102" y="138" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="${titleSize}" fill="#faf5ec">${escapeXml(input.name)}</text>

  ${artSvg}

  <!-- Type Label Band -->
  <rect x="64" y="${typeY}" width="934" height="90" rx="16" fill="#1e2430" stroke="url(#${pinGradId})" stroke-width="4"/>
  <text x="102" y="${typeY + 60}" font-family="${CARD_FONT_FAMILIES.display}" font-weight="700" font-size="46" fill="#f7f1e5">${escapeXml(input.typeLabel)}</text>

  <!-- Effect Rules Band -->
  <rect x="64" y="${rulesY}" width="934" height="${rulesH}" rx="14" fill="#141820" stroke="url(#${pinGradId})" stroke-opacity="0.78" stroke-width="4"/>
  ${triggerTextSvg}
</svg>`;
}

/** Generate a complete self-contained 1062x1482 SVG document for a card face or stack trigger. */
export function renderCardFrameSvg(input: CardFrameRenderInput): string {
  if (input.kind === "stack_trigger") {
    return renderStackTriggerSvg(input);
  }
  return renderCardFaceSvg(input);
}
